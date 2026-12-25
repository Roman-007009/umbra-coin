//! E2E-тест на реальной цепи (ROADMAP 6.5):
//! реальная транзакция → майнинг блока → видимость в explorer-вызовках RPC
//! → webhook-колбэк с корректной HMAC-подписью.
//!
//! В отличие от gateway_e2e.rs (там нодmock), здесь поднимается НСТОЯЩАЯ нода:
//! genesis + 20 блоков финансирования аккаунта-отправителя, затем реальный
//! invoice через gateway, реальная подпись stealth-транзакции кошельком,
//! submit_tx → mine_block → poll_once → колбэк.

use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use axum::body::Bytes;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::routing::post;
use axum::Router;

use consensus::block::{Block, BlockHeader};
use consensus::constants::{BLOCK_VERSION, GENESIS_TIMESTAMP, TX_VERSION};
use consensus::extra::{self, TAG_EPHEMERAL_PUBKEY};
use consensus::merkle::merkle_root;
use consensus::mempool::Mempool;
use consensus::tx::{Output, Transaction};
use crypto_core::stealth::PublicAddress;
use gateway::config::Config;
use gateway::proxy::{self, GwState};
use gateway::ratelimit::RateLimiter;
use node::miner::{mine_block, RewardTarget};
use node::rpc::{router as node_router, AppState};
use rand::rngs::OsRng;
use serde_json::{json, Value};
use storage::Db;
use wallet::account::Account;

const KEY: &str = "e2e-key-0123456789abcdef";
/// Сколько блоков майнить, чтобы набить баланс отправителю.
const FUND_BLOCKS: u64 = 20;
/// Сумма invoice в атомах.
const PAY_AMOUNT: u64 = 7;
/// Комиссия, которую платит отправитель.
const TX_FEE: u64 = 10;

// ---------------------------------------------------------------------------
// hex-хелперы (в workspace публичных нет)
// ---------------------------------------------------------------------------

fn to_hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn from_hex(s: &str) -> Vec<u8> {
    (0..s.len() / 2)
        .map(|i| u8::from_str_radix(&s[2 * i..2 * i + 2], 16).expect("valid hex"))
        .collect()
}

// ---------------------------------------------------------------------------
// Генезис-блок (тот же паттерн, что в node/tests/two_nodes_mine_relay.rs)
// ---------------------------------------------------------------------------

fn genesis_block() -> Block {
    let miner = Transaction {
        version: TX_VERSION,
        unlock_time: 0,
        inputs: vec![],
        outputs: vec![Output {
            public_key: [0x11; 32],
            view_tag: 0,
            amount: 0,
        }],
        fee: 0,
        extra: extra::tlv(TAG_EPHEMERAL_PUBKEY, &[0u8; 32]),
    };
    Block {
        header: BlockHeader {
            version: BLOCK_VERSION,
            prev_hash: [0; 32],
            merkle_root: merkle_root(&[miner.txid()]),
            timestamp: GENESIS_TIMESTAMP,
            difficulty: 1,
            nonce: [0; 8],
        },
        miner_tx: miner,
        txs: vec![],
    }
}

// ---------------------------------------------------------------------------
// Нода: реальный RPC поверх общей БД и mempula
// ---------------------------------------------------------------------------

async fn start_node(db: Arc<Db>, mempool: Arc<Mutex<Mempool>>) -> String {
    let state = AppState {
        db,
        mempool,
        p2p: None,
        deposit_master: [0x5E; 64],
    };
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr: SocketAddr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, node_router(state)).await.unwrap();
    });
    format!("http://{addr}/")
}

// ---------------------------------------------------------------------------
// Приёмник колбэков: складывает заголовки и тело в общий sink
// ---------------------------------------------------------------------------

type Sink = Arc<Mutex<Vec<(HeaderMap, String)>>>;

async fn handle_callback(State(sink): State<Sink>, headers: HeaderMap, body: Bytes) -> StatusCode {
    sink.lock()
        .unwrap()
        .push((headers, String::from_utf8_lossy(&body).into_owned()));
    StatusCode::OK
}

async fn start_callback_receiver() -> (String, Sink) {
    let sink: Sink = Arc::new(Mutex::new(Vec::new()));
    let app = Router::new()
        .route("/callback", post(handle_callback))
        .with_state(Arc::clone(&sink));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr: SocketAddr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    (format!("http://{addr}/callback"), sink)
}

// ---------------------------------------------------------------------------
// Gateway: конфиг с разрешёнными методами и локальными колбэками
// ---------------------------------------------------------------------------

fn gateway_cfg(upstream: String) -> Config {
    serde_json::from_str(&format!(
        r#"{{
            "upstream": "{upstream}",
            "api_keys": [{{ "key": "{KEY}", "name": "e2e" }}],
            "methods": [
                "get_info", "get_block", "get_recent_blocks", "get_tx",
                "get_txpool", "get_utxo", "get_balance", "scan",
                "get_deposits_address", "get_deposits_payments",
                "submit_tx", "mine_block"
            ],
            "rate_limit_per_minute": 0,
            "invoice_allow_private_callbacks": true
        }}"#
    ))
    .expect("valid gateway config")
}

async fn serve_gateway(cfg: Config) -> (String, GwState) {
    let st = GwState {
        cfg: Arc::new(cfg),
        http: gateway::upstream::client(),
        limiter: Arc::new(RateLimiter::new()),
        tx_tracker: Arc::new(gateway::txwatch::TxTracker::new()),
        invoices: gateway::invoices::InvoiceStore::new(),
    };
    let server_st = st.clone();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr: SocketAddr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(
            listener,
            proxy::router(server_st)
                .into_make_service_with_connect_info::<std::net::SocketAddr>(),
        )
        .await
        .unwrap();
    });
    (format!("http://{addr}/"), st)
}

async fn rpc_call(gw: &str, body: Value) -> Value {
    let resp = reqwest::Client::new()
        .post(gw)
        .header("x-api-key", KEY)
        .json(&body)
        .send()
        .await
        .expect("gateway reachable");
    let status = resp.status();
    let v: Value = resp.json().await.expect("json-rpc response");
    assert!(status.is_success(), "gateway status {status}: {v}");
    assert!(v["error"].is_null(), "rpc error: {v}");
    v["result"].clone()
}

// ---------------------------------------------------------------------------
// Сам тест
// ---------------------------------------------------------------------------

#[tokio::test]
async fn real_tx_appears_in_explorer_and_fires_webhook() {
    // --- 1. Настоящая цепь: genesis + FUND_BLOCKS блоков на аккаунт A --------
    let dir = tempfile::tempdir().unwrap();
    let db = Arc::new(Db::open(dir.path().join("chain.redb")).unwrap());
    db.apply_block(&genesis_block()).unwrap();
    let mempool = Arc::new(Mutex::new(Mempool::new()));

    let a = Account::generate();
    for h in 1..=FUND_BLOCKS {
        let mined = mine_block(
            &db,
            &mempool.lock().unwrap(),
            RewardTarget::Stealth(a.address()),
            GENESIS_TIMESTAMP + 120 * h,
        )
        .expect("mine funding block");
        db.apply_block(&mined.block).expect("apply funding block");
        mempool
            .lock()
            .unwrap()
            .remove_txs(&mined.packed_txs);
    }

    // Баланс отправителя покрывает сумму + комиссию.
    let outputs = wallet::scan::scan_account(&db, a.private(), 0).unwrap();
    let balance = wallet::scan::balance(&db, &outputs).unwrap();
    assert!(
        balance >= PAY_AMOUNT + TX_FEE,
        "баланс отправителя {balance} < {PAY_AMOUNT}+{TX_FEE}"
    );

    // --- 2. Поднимаем ноду, gateway и приёмник колбэков ---------------------
    let node_url = start_node(Arc::clone(&db), Arc::clone(&mempool)).await;
    let (callback_url, sink) = start_callback_receiver().await;
    let (gw, st) = serve_gateway(gateway_cfg(node_url)).await;

    // --- 3. Анонимный invoice через gateway ---------------------------------
    let http = reqwest::Client::new();
    let resp = http
        .post(format!("{gw}invoice"))
        .json(&json!({
            "amount_atoms": PAY_AMOUNT,
            "label": "e2e-order-001",
            "callback_url": callback_url,
            "confirmations": 1,
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::CREATED);
    let inv: Value = resp.json().await.unwrap();
    let invoice_id = inv["id"].as_str().expect("id").to_string();
    let address_hex = inv["address"].as_str().expect("address").to_string();
    let secret = inv["callback_secret"]
        .as_str()
        .expect("callback_secret")
        .to_string();

    // --- 4. Реальная транзакция: строим кошельком и отправляем --------------
    let addr_bytes = from_hex(&address_hex);
    assert_eq!(addr_bytes.len(), 64, "адрес депозита = view||spend");
    let recipient = PublicAddress {
        view: addr_bytes[..32].try_into().unwrap(),
        spend: addr_bytes[32..].try_into().unwrap(),
    };
    let tx = wallet::send::build_transaction(
        &db,
        &a,
        &recipient,
        PAY_AMOUNT,
        TX_FEE,
        &mut OsRng,
    )
    .expect("build tx");
    let tx_hex = to_hex(&tx.to_bytes());

    let result = rpc_call(&gw, json!({
        "jsonrpc": "2.0", "id": 1, "method": "submit_tx",
        "params": { "tx": tx_hex }
    }))
    .await;
    assert_eq!(result["accepted"], true, "submit_tx отклонён");
    let txid = result["txid"].as_str().expect("txid").to_string();

    // --- 5. Транзакция видна в mempool ноды (через gateway) -----------------
    let pool = rpc_call(&gw, json!({
        "jsonrpc": "2.0", "id": 2, "method": "get_txpool", "params": {}
    }))
    .await;
    let txs = pool["txs"].as_array().expect("txs array");
    assert!(
        txs.iter().any(|t| t.as_str() == Some(txid.as_str())),
        "tx не в mempool: {pool}"
    );

    // --- 6. Майнинг блока через RPC: транзакция упакована -------------------
    // Майним на адрес отправителя (иначе награда блока тоже упадёт на депозит
    // и засчитается как «оплата» invoice).
    let miner_hex = to_hex(&[a.address().view, a.address().spend].concat());
    let mined = rpc_call(&gw, json!({
        "jsonrpc": "2.0", "id": 3, "method": "mine_block",
        "params": { "address": miner_hex }
    }))
    .await;
    assert_eq!(mined["height"], FUND_BLOCKS + 1, "высота блока");
    assert_eq!(mined["txs_packed"], 1, "в блоке должна быть наша tx");

    // --- 7. Explorer-видимость: get_tx и get_recent_blocks ------------------
    let tx_view = rpc_call(&gw, json!({
        "jsonrpc": "2.0", "id": 4, "method": "get_tx",
        "params": { "txid": txid }
    }))
    .await;
    assert_eq!(
        tx_view["txid"].as_str(),
        Some(txid.as_str()),
        "get_tx: {tx_view}"
    );
    let outs = tx_view["outputs"].as_array().expect("outputs");
    assert!(
        outs.iter().any(|o| o["amount"].as_u64() == Some(PAY_AMOUNT)),
        "сумма {PAY_AMOUNT} не найдена в выводах: {tx_view}"
    );

    let recent = rpc_call(&gw, json!({
        "jsonrpc": "2.0", "id": 5, "method": "get_recent_blocks",
        "params": { "limit": 5 }
    }))
    .await;
    let blocks = recent["blocks"].as_array().expect("blocks");
    assert!(
        !blocks.is_empty()
            && blocks[0]["height"].as_u64() == Some(FUND_BLOCKS + 1),
        "свежий блок не виден: {recent}"
    );

    // --- 8. Детерминированный poll_once: invoice становится paid -----------
    gateway::invoices::poll_once(&st.cfg, &st.http, &st.invoices).await;

    let paid: Value = http
        .get(format!("{gw}invoice/{invoice_id}"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(paid["state"], "paid", "invoice не paid: {paid}");
    assert_eq!(paid["received_atoms"], PAY_AMOUNT);

    // --- 9. Webhook-колбэк приходит с валидной HMAC-подписью ----------------
    let deadline = Instant::now() + Duration::from_secs(10);
    let captured = loop {
        let snap = sink.lock().unwrap().clone();
        if !snap.is_empty() {
            break snap;
        }
        assert!(
            Instant::now() < deadline,
            "webhook не пришёл за 10 секунд"
        );
        tokio::time::sleep(Duration::from_millis(100)).await;
    };
    let (headers, body) = captured.into_iter().next().unwrap();
    let sig = headers
        .get("x-obsidian-signature")
        .expect("заголовок подписи")
        .to_str()
        .unwrap()
        .to_string();
    assert!(sig.starts_with("sha256="), "формат подписи: {sig}");
    assert!(
        gateway::webhooks::verify(&secret, body.as_bytes(), sig.trim_start_matches("sha256=")),
        "HMAC-подпись не verifies"
    );
    let payload: Value = serde_json::from_str(&body).expect("json payload");
    assert_eq!(payload["event"], "invoice_paid");
    assert_eq!(payload["id"], invoice_id);
    assert_eq!(payload["received_atoms"], PAY_AMOUNT);

    // --- 10. Повторный poll_once не плодит дублей ---------------------------
    gateway::invoices::poll_once(&st.cfg, &st.http, &st.invoices).await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(
        sink.lock().unwrap().len(),
        1,
        "дублирующийся колбэк после повторного poll_once"
    );
}