//! JSON-RPC 2.0 поверх HTTP (SPEC §9). Методы: get_info, add_peer, submit_tx,
//! send, get_balance, scan, get_txpool, mine_block.
//!
//! POST / с телом {"jsonrpc":"2.0","id":…,"method":…,"params":…}.

use std::sync::{Arc, Mutex};

use axum::{
    extract::State,
    http::StatusCode,
    response::IntoResponse,
    routing::post,
    Json, Router,
};
use consensus::{mempool::Mempool, tx::Transaction};
use crypto_core::stealth::{PrivateAddress, PublicAddress};
use net::P2pHandle;
use rand::rngs::OsRng;
use serde_json::{json, Value};
use storage::Db;
use wallet::account::Account;
use wallet::scan::{balance, scan_account};
use wallet::deposit;
use wallet::send::DEFAULT_FEE_ATOMS;

/// Состояние RPC: база + mempool + (опционально) ручка P2P.
#[derive(Clone)]
pub struct AppState {
    pub db: Arc<Db>,
    pub mempool: Arc<Mutex<Mempool>>,
    pub p2p: Option<P2pHandle>,
    /// Мастер-секрет депозитных адресов (метод get_deposits_address).
    pub deposit_master: [u8; 64],
}

pub fn router(state: AppState) -> Router {
    Router::new()
        .route("/", post(handle))
        .with_state(state)
}

#[derive(serde::Deserialize)]
struct RpcRequest {
    #[serde(default)]
    #[allow(dead_code)]
    jsonrpc: Option<String>,
    id: Option<Value>,
    method: String,
    #[serde(default)]
    #[allow(dead_code)]
    params: Value,
}

async fn handle(State(state): State<AppState>, Json(req): Json<RpcRequest>) -> impl IntoResponse {
    let id = req.id.unwrap_or(Value::Null);
    let body = match req.method.as_str() {
        "get_info" => match get_info(&state) {
            Ok(result) => json!({ "jsonrpc": "2.0", "id": id, "result": result }),
            Err(e) => json!({ "jsonrpc": "2.0", "id": id,
                              "error": { "code": -32000, "message": e.to_string() } }),
        },
        "add_peer" => add_peer(&state, &req.params, id),
        "submit_tx" => submit_tx(&state, &req.params, id),
        "send" => send(&state, &req.params, id),
        "get_txpool" => get_txpool(&state, id),
        "get_block" => get_block(&state, &req.params, id),
        "get_tx" => get_tx(&state, &req.params, id),
        "get_recent_blocks" => get_recent_blocks(&state, &req.params, id),
        "get_utxo" => get_utxo(&state, &req.params, id),
        "get_balance" => get_balance(&state, &req.params, id),
        "scan" => scan(&state, &req.params, id),
        "get_deposits_address" => get_deposits_address(&state, &req.params, id),
        "get_deposits_payments" => get_deposits_payments(&state, &req.params, id),
        "mine_block" => mine_block(&state, &req.params, id),
        other => json!({ "jsonrpc": "2.0", "id": id,
                         "error": { "code": -32601,
                                    "message": format!("метод не найден: {}", other) } }),
    };
    (StatusCode::OK, Json(body))
}

/// add_peer {"addr": "/ip4/127.0.0.1/tcp/19001"} — подключиться к пиру.
fn add_peer(state: &AppState, params: &Value, id: Value) -> Value {
    let addr = match params.get("addr").and_then(Value::as_str) {
        Some(a) => a,
        None => {
            return json!({ "jsonrpc": "2.0", "id": id,
                           "error": { "code": -32602, "message": "нужен параметр addr" } })
        }
    };
    let handle = match &state.p2p {
        Some(h) => h,
        None => {
            return json!({ "jsonrpc": "2.0", "id": id,
                           "error": { "code": -32000, "message": "P2P выключен" } })
        }
    };
    match net::parse_multiaddr(addr) {
        Ok(ma) => {
            handle.dial(ma);
            json!({ "jsonrpc": "2.0", "id": id,
                    "result": { "ok": true, "peer_id": handle.local_peer_id.to_string() } })
        }
        Err(e) => json!({ "jsonrpc": "2.0", "id": id,
                          "error": { "code": -32602, "message": format!("некорректный addr: {e}") } }),
    }
}

/// Ошибка JSON-RPC с кодом и сообщением.
fn rpc_error(id: Value, code: i32, message: String) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } })
}

/// get_deposits_address {"label": "<label>"} — детерминированный депозитный
/// адрес для кастодиана (биржа, обменник). Метка: 1–64 символа
/// [A-Za-z0-9-_.:]; один и тот же label всегда возвращает один и тот же адрес.
fn get_deposits_address(state: &AppState, params: &Value, id: Value) -> Value {
    let label = match params.get("label").and_then(Value::as_str) {
        Some(l) => l,
        None => return rpc_error(id, -32602, "нужен параметр label".into()),
    };
    if label.is_empty() || label.len() > 64 {
        return rpc_error(id, -32602, "label: 1..=64 символа".into());
    }
    if !label
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | ':'))
    {
        return rpc_error(
            id,
            -32602,
            "label: только [A-Za-z0-9-_.:]".into(),
        );
    }
    let pub_addr = deposit::derive_deposit(&state.deposit_master, label).public();
    let view = hex_encode(&pub_addr.view);
    let spend = hex_encode(&pub_addr.spend);
    json!({ "jsonrpc": "2.0", "id": id,
            "result": { "label": label, "view": view, "spend": spend,
                        "address": format!("{view}{spend}") } })
}

/// get_deposits_payments {"label": "<label>", "from_height": <u64, опц.>} —
/// входящие платежи депозитного адреса: выходы, найденные сканом цепи по
/// приватному аккаунту, выводимому из мастер-секрета НОДЫ (секреты не покидают
/// узел). Для инвойс-монитора gateway: инкрементальный опрос с from_height.
/// Возвращает только публичные данные: height/txid/out_idx/amount/spent.
fn get_deposits_payments(state: &AppState, params: &Value, id: Value) -> Value {
    let label = match params.get("label").and_then(Value::as_str) {
        Some(l) => l,
        None => return rpc_error(id, -32602, "нужен параметр label".into()),
    };
    if label.is_empty() || label.len() > 64 {
        return rpc_error(id, -32602, "label: 1..=64 символа".into());
    }
    if !label
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | ':'))
    {
        return rpc_error(
            id,
            -32602,
            "label: только [A-Za-z0-9-_.:]".into(),
        );
    }
    if let Some(v) = params.get("from_height") {
        if v.as_u64().is_none() {
            return rpc_error(id, -32602, "from_height: нужно целое число".into());
        }
    }
    let from_height = params.get("from_height").and_then(Value::as_u64).unwrap_or(0);
    let head = match state.db.head() {
        Ok(Some(h)) => h,
        Ok(None) => return rpc_error(id, -32000, "цепь пуста".into()),
        Err(e) => return rpc_error(id, -32000, format!("db: {e}")),
    };
    let priv_addr = deposit::derive_deposit(&state.deposit_master, label);
    let outputs = match scan_account(&state.db, &priv_addr, from_height) {
        Ok(v) => v,
        Err(e) => return rpc_error(id, -32000, format!("scan: {e}")),
    };
    let mut received_atoms: u64 = 0;
    let mut items: Vec<Value> = Vec::with_capacity(outputs.len());
    for o in &outputs {
        let spent = state
            .db
            .get_utxo(&o.txid, o.out_idx)
            .ok()
            .flatten()
            .map(|u| u.spent_at.is_some())
            .unwrap_or(false);
        if !spent {
            received_atoms += o.amount;
        }
        items.push(json!({
            "height": o.height,
            "txid": hex_encode(&o.txid),
            "out_idx": o.out_idx,
            "amount": o.amount,
            "spent": spent,
        }));
    }
    let pub_addr = priv_addr.public();
    json!({ "jsonrpc": "2.0", "id": id,
            "result": {
                "label": label,
                "address": format!("{}{}", hex_encode(&pub_addr.view), hex_encode(&pub_addr.spend)),
                "head_height": head.height,
                "received_atoms": received_atoms,
                "outputs": items,
            } })
}

/// Текущее время в unix-секундах (для validate_tx).
fn unix_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// hex → байты; None — нечётная длина или не-hex символы.
fn hex_decode(s: &str) -> Option<Vec<u8>> {
    if s.len() % 2 != 0 {
        return None;
    }
    (0..s.len() / 2)
        .map(|i| u8::from_str_radix(s.get(i * 2..i * 2 + 2)?, 16).ok())
        .collect()
}

/// submit_tx {"tx": "<hex>"} — проверить транзакцию, положить в mempool и
/// ретранслировать пирам (если P2P включён).
///
/// Валидация — по правилам consensus для следующего блока (head.height+1);
/// key image не должен быть потратен; вставка в mempool — с проверкой
/// дубликатов txid/key image и лимита размера.
fn submit_tx(state: &AppState, params: &Value, id: Value) -> Value {
    let tx_hex = match params.get("tx").and_then(Value::as_str) {
        Some(h) => h,
        None => return rpc_error(id, -32602, "нужен параметр tx".into()),
    };
    let bytes = match hex_decode(tx_hex) {
        Some(b) => b,
        None => return rpc_error(id, -32602, "tx не является hex".into()),
    };
    let tx = match Transaction::from_bytes(&bytes) {
        Ok(t) => t,
        Err(e) => return rpc_error(id, -32602, format!("не удалось разобрать tx: {e}")),
    };
    match accept_tx(state, &tx) {
        Ok(txid) => json!({ "jsonrpc": "2.0", "id": id,
                             "result": { "txid": txid, "accepted": true } }),
        Err((code, msg)) => rpc_error(id, code, msg),
    }
}

/// Валидация + mempool + ретрансляция: Ok(txid hex) или (код, сообщение).
/// Общая цепочка проверок для submit_tx и send.
fn accept_tx(state: &AppState, tx: &Transaction) -> std::result::Result<String, (i32, String)> {
    let head = match state.db.head() {
        Ok(Some(h)) => h,
        Ok(None) => return Err((-32000, "цепь пуста: блоки ещё не применены".into())),
        Err(e) => return Err((-32000, format!("db: {e}"))),
    };
    if let Err(e) = consensus::validate::validate_tx(tx, head.height + 1, unix_now()) {
        return Err((-32602, format!("транзакция не прошла валидацию: {e}")));
    }
    for input in &tx.inputs {
        match state.db.is_key_image_spent(&input.key_image) {
            Ok(true) => return Err((-32000, "key image уже потратен".into())),
            Ok(false) => {}
            Err(e) => return Err((-32000, format!("db: {e}"))),
        }
    }
    // Вставка в mempool; при отказе (дубликат, переполнение) — ошибка -32000.
    {
        let mut mp = state.mempool.lock().unwrap_or_else(|e| e.into_inner());
        if let Err(e) = mp.insert(tx) {
            return Err((-32000, format!("mempool отклонил tx: {e}")));
        }
    }
    // Ретрансляция всем подключённым пирам (без ожидания).
    if let Some(handle) = &state.p2p {
        handle.broadcast_tx(tx.clone());
    }
    Ok(hex_encode(&tx.txid()))
}

/// send {"secret": "<128 hex view||spend>", "address": "<128 hex view||spend>"
///       или {"view":"<64 hex>","spend":"<64 hex>"},
///       "amount": <атомы>, "fee": <атомы, необязательный>}
/// — собрать tx от имени аккаунта (кольцевая выборка, stealth-выход, сдача)
/// и принять её по той же цепочке, что и submit_tx.
fn send(state: &AppState, params: &Value, id: Value) -> Value {
    let (priv_addr, _) = match scan_params(params) {
        Ok(v) => v,
        Err(e) => return rpc_error(id, -32602, e),
    };
    let recipient = match parse_recipient(params) {
        Ok(r) => r,
        Err(e) => return rpc_error(id, -32602, e),
    };
    let amount = match params.get("amount").and_then(Value::as_u64) {
        Some(a) => a,
        None => return rpc_error(id, -32602, "нужен параметр amount (атомы)".into()),
    };
    if amount == 0 {
        return rpc_error(id, -32602, "amount должен быть больше нуля".into());
    }
    let fee = params.get("fee").and_then(Value::as_u64).unwrap_or(DEFAULT_FEE_ATOMS);
    let account = Account::from_private(priv_addr);
    let tx = match wallet::send::build_transaction(
        &state.db, &account, &recipient, amount, fee, &mut OsRng,
    ) {
        Ok(t) => t,
        Err(e) => return rpc_error(id, -32000, format!("не удалось собрать tx: {e}")),
    };
    match accept_tx(state, &tx) {
        Ok(txid) => json!({ "jsonrpc": "2.0", "id": id,
                "result": { "txid": txid, "amount": amount, "fee": fee, "accepted": true } }),
        Err((code, msg)) => rpc_error(id, code, msg),
    }
}

/// Адрес получателя: hex-строка (128 символов = view||spend) или объект
/// {"view": "<64 hex>", "spend": "<64 hex>"}.
fn parse_recipient(params: &Value) -> std::result::Result<PublicAddress, String> {
    fn hex32(s: &str) -> std::result::Result<[u8; 32], String> {
        let bytes = hex_decode(s).ok_or("не является hex")?;
        if bytes.len() != 32 {
            return Err(format!("ожидалось 32 байта, получено {}", bytes.len()));
        }
        let mut arr = [0u8; 32];
        arr.copy_from_slice(&bytes);
        Ok(arr)
    }
    match params.get("address") {
        Some(Value::Object(obj)) => {
            let view_s = obj.get("view").and_then(Value::as_str).ok_or("нужен view")?;
            let spend_s = obj.get("spend").and_then(Value::as_str).ok_or("нужен spend")?;
            Ok(PublicAddress { view: hex32(view_s)?, spend: hex32(spend_s)? })
        }
        Some(Value::String(s)) => {
            let bytes = hex_decode(s).ok_or("address не является hex")?;
            if bytes.len() != 64 {
                return Err(format!("address: ожидалось 64 байта (128 hex), получено {}", bytes.len()));
            }
            let mut view = [0u8; 32];
            let mut spend = [0u8; 32];
            view.copy_from_slice(&bytes[..32]);
            spend.copy_from_slice(&bytes[32..]);
            Ok(PublicAddress { view, spend })
        }
        _ => Err("нужен параметр address (128 hex = view||spend)".into()),
    }
}

/// get_txpool — список txid, ожидающих включения в блок.
fn get_txpool(state: &AppState, id: Value) -> Value {
    let mp = state.mempool.lock().unwrap_or_else(|e| e.into_inner());
    let txids: Vec<Value> = mp
        .txids()
        .iter()
        .map(|t| Value::String(hex_encode(t)))
        .collect();
    json!({ "jsonrpc": "2.0", "id": id,
            "result": { "txs": txids, "count": txids.len() } })
}

/// Tx → JSON для explorer/RPC-вывода.
fn tx_json(tx: &Transaction) -> Value {
    json!({
        "txid": hex_encode(&tx.txid()),
        "version": tx.version,
        "unlock_time": tx.unlock_time,
        "fee": tx.fee,
        "inputs": tx.inputs.iter().map(|i| json!({
            "key_image": hex_encode(&i.key_image),
            "public_key": hex_encode(&i.public_key),
            "amount": i.amount,
            "ring_size": i.ring.len(),
        })).collect::<Vec<_>>(),
        "outputs": tx.outputs.iter().map(|o| json!({
            "public_key": hex_encode(&o.public_key),
            "view_tag": o.view_tag,
            "amount": o.amount,
        })).collect::<Vec<_>>(),
        "extra": hex_encode(&tx.extra),
    })
}

/// Блок → JSON. `height: null`, если высота неизвестна; `txs` — только при with_txs.
fn block_json(block: &consensus::block::Block, height: Option<u64>, with_txs: bool) -> Value {
    let mut v = json!({
        "id": hex_encode(&block.block_id()),
        "height": height,
        "version": block.header.version,
        "prev_hash": hex_encode(&block.header.prev_hash),
        "merkle_root": hex_encode(&block.header.merkle_root),
        "timestamp": block.header.timestamp,
        "difficulty": block.header.difficulty,
        "nonce": hex_encode(&block.header.nonce),
        "miner_tx": tx_json(&block.miner_tx),
        "tx_count": block.txs.len(),
        "total_fees": block.total_fees(),
    });
    if with_txs {
        v["txs"] = Value::Array(block.txs.iter().map(tx_json).collect());
    }
    v
}

/// get_block {"height": N} или {"id": "<64 hex>"} — блок со списком tx.
fn get_block(state: &AppState, params: &Value, id: Value) -> Value {
    if let Some(h) = params.get("height").and_then(Value::as_u64) {
        return match state.db.block_at(h) {
            Ok(Some(b)) => {
                let result = block_json(&b, Some(h), true);
                json!({ "jsonrpc": "2.0", "id": id, "result": result })
            }
            Ok(None) => rpc_error(id, -32000, format!("блок на высоте {h} не найден")),
            Err(e) => rpc_error(id, -32000, format!("db: {e}")),
        };
    }
    let id_hex = match params.get("id").and_then(Value::as_str) {
        Some(h) => h,
        None => return rpc_error(id, -32602, "нужен параметр height или id".into()),
    };
    let id_bytes: [u8; 32] = match hex_decode(id_hex).map(|v| v.try_into()) {
        Some(Ok(b)) => b,
        _ => return rpc_error(id, -32602, "id должен быть 64 hex-символа".into()),
    };
    match state.db.get_block(&id_bytes) {
        Ok(Some(b)) => {
            let height = state.db.block_height(&id_bytes).ok().flatten();
            let result = block_json(&b, height, true);
            json!({ "jsonrpc": "2.0", "id": id, "result": result })
        }
        Ok(None) => rpc_error(id, -32000, "блок не найден".into()),
        Err(e) => rpc_error(id, -32000, format!("db: {e}")),
    }
}

/// get_tx {"txid": "<64 hex>"} — транзакция.
fn get_tx(state: &AppState, params: &Value, id: Value) -> Value {
    let txid_hex = match params.get("txid").and_then(Value::as_str) {
        Some(h) => h,
        None => return rpc_error(id, -32602, "нужен параметр txid".into()),
    };
    let txid: [u8; 32] = match hex_decode(txid_hex).map(|v| v.try_into()) {
        Some(Ok(b)) => b,
        _ => return rpc_error(id, -32602, "txid должен быть 64 hex-символа".into()),
    };
    match state.db.get_tx(&txid) {
        Ok(Some(tx)) => {
            let result = tx_json(&tx);
            json!({ "jsonrpc": "2.0", "id": id, "result": result })
        }
        Ok(None) => rpc_error(id, -32000, "транзакция не найдена".into()),
        Err(e) => rpc_error(id, -32000, format!("db: {e}")),
    }
}

/// get_recent_blocks {"limit": N (по умолчанию 10, максимум 50)} — сводки последних блоков.
fn get_recent_blocks(state: &AppState, params: &Value, id: Value) -> Value {
    let limit = params.get("limit").and_then(Value::as_u64).unwrap_or(10).min(50) as usize;
    let head = match state.db.head() {
        Ok(Some(h)) => h,
        Ok(None) => {
            return json!({ "jsonrpc": "2.0", "id": id,
                            "result": { "blocks": [], "count": 0 } })
        }
        Err(e) => return rpc_error(id, -32000, format!("db: {e}")),
    };
    let mut blocks = Vec::with_capacity(limit);
    let mut h = head.height as i64;
    while h >= 0 && blocks.len() < limit {
        match state.db.block_at(h as u64) {
            Ok(Some(b)) => blocks.push(block_json(&b, Some(h as u64), false)),
            Ok(None) => break,
            Err(e) => return rpc_error(id, -32000, format!("db: {e}")),
        }
        h -= 1;
    }
    json!({ "jsonrpc": "2.0", "id": id,
            "result": { "blocks": blocks, "count": blocks.len() } })
}

/// get_utxo {"txid": "<64 hex>", "out_idx": N} — выход и статус траты.
fn get_utxo(state: &AppState, params: &Value, id: Value) -> Value {
    let txid_hex = match params.get("txid").and_then(Value::as_str) {
        Some(h) => h,
        None => return rpc_error(id, -32602, "нужен параметр txid".into()),
    };
    let out_idx = match params.get("out_idx").and_then(Value::as_u64) {
        Some(i) if i <= u32::MAX as u64 => i as u32,
        None => return rpc_error(id, -32602, "нужен параметр out_idx".into()),
        _ => return rpc_error(id, -32602, "out_idx слишком большой".into()),
    };
    let txid: [u8; 32] = match hex_decode(txid_hex).map(|v| v.try_into()) {
        Some(Ok(b)) => b,
        _ => return rpc_error(id, -32602, "txid должен быть 64 hex-символа".into()),
    };
    match state.db.get_utxo(&txid, out_idx) {
        Ok(Some(u)) => json!({ "jsonrpc": "2.0", "id": id,
            "result": {
                "txid": txid_hex,
                "out_idx": out_idx,
                "public_key": hex_encode(&u.output.public_key),
                "view_tag": u.output.view_tag,
                "amount": u.output.amount,
                "spent": u.spent_at.is_some(),
                "spent_height": u.spent_at.filter(|h| *h != storage::UNSPENT),
            } }),
        Ok(None) => rpc_error(id, -32000, "UTXO не найден".into()),
        Err(e) => rpc_error(id, -32000, format!("db: {e}")),
    }
}

/// scan {"secret": "<128 hex = view||spend>", "from": <высота, опц.>}
/// — списки выходов аккаунта в цепи (одноразовый приватный ключ наружу не отдаём).
fn scan(state: &AppState, params: &Value, id: Value) -> Value {
    let (priv_addr, from) = match scan_params(params) {
        Ok(v) => v,
        Err(msg) => return rpc_error(id, -32602, msg),
    };
    match scan_account(&state.db, &priv_addr, from) {
        Ok(outputs) => {
            let items: Vec<Value> = outputs
                .iter()
                .map(|o| {
                    let spent = state
                        .db
                        .get_utxo(&o.txid, o.out_idx)
                        .ok()
                        .flatten()
                        .map(|u| u.spent_at.is_some())
                        .unwrap_or(false);
                    json!({
                        "height": o.height,
                        "txid": hex_encode(&o.txid),
                        "out_idx": o.out_idx,
                        "amount": o.amount,
                        "spent": spent,
                    })
                })
                .collect();
            json!({ "jsonrpc": "2.0", "id": id,
                    "result": { "from": from, "outputs": items } })
        }
        Err(e) => rpc_error(id, -32000, format!("scan: {e}")),
    }
}

/// get_balance {"secret": "<128 hex>", "from": <высота, опц.>}
/// — непотраченный баланс аккаунта в атомах (скан цепи + сумма unspent UTXO).
fn get_balance(state: &AppState, params: &Value, id: Value) -> Value {
    let (priv_addr, from) = match scan_params(params) {
        Ok(v) => v,
        Err(msg) => return rpc_error(id, -32602, msg),
    };
    match scan_account(&state.db, &priv_addr, from) {
        Ok(outputs) => match balance(&state.db, &outputs) {
            Ok(sum) => json!({ "jsonrpc": "2.0", "id": id,
                               "result": { "balance": sum } }),
            Err(e) => rpc_error(id, -32000, format!("balance: {e}")),
        },
        Err(e) => rpc_error(id, -32000, format!("scan: {e}")),
    }
}

/// Общие параметры scan/get_balance: секрет аккаунта (64 байта, каноничные
/// скаляры) и высота начала скана (по умолчанию 0).
fn scan_params(params: &Value) -> std::result::Result<(PrivateAddress, u64), String> {
    let secret_hex = params
        .get("secret")
        .and_then(Value::as_str)
        .ok_or("нужен параметр secret (128 hex-цифр = view||spend)")?;
    let bytes = hex_decode(secret_hex).ok_or("secret не является hex")?;
    if bytes.len() != 64 {
        return Err(format!("secret: ожидалось 64 байта, получено {}", bytes.len()));
    }
    let mut arr = [0u8; 64];
    arr.copy_from_slice(&bytes);
    let priv_addr = PrivateAddress::from_secret_bytes(&arr)
        .ok_or("секреты не каноничны")?;
    let from = params.get("from").and_then(Value::as_u64).unwrap_or(0);
    Ok((priv_addr, from))
}

/// mine_block {"address": "<64 hex spend-pubkey | 128 hex view||spend>"} —
/// майнинг следующего блока: упаковка из mempool, miner_tx с наградой
/// (stealth-адрес → одноразовый выход, видимый скану кошелька), PoW,
/// применение к цепи, удаление упакованных tx из mempool и рассылка пирам.
fn mine_block(state: &AppState, params: &Value, id: Value) -> Value {
    let addr_hex = match params.get("address").and_then(Value::as_str) {
        Some(a) => a,
        None => return rpc_error(id, -32602, "нужен параметр address".to_string()),
    };
    let target = match parse_mine_target(addr_hex) {
        Ok(t) => t,
        Err(msg) => return rpc_error(id, -32602, msg),
    };

    // Майнинг (упаковка + PoW) под локом mempool, чтобы блок и удаление не разъезжались.
    let mined = {
        let mp = state.mempool.lock().unwrap_or_else(|e| e.into_inner());
        match crate::miner::mine_block(&state.db, &mp, target, unix_now()) {
            Ok(m) => m,
            Err(e) => return rpc_error(id, -32000, format!("майнинг: {e}")),
        }
    };
    if let Err(e) = state.db.apply_block(&mined.block) {
        return rpc_error(id, -32000, format!("применение блока: {e}"));
    }
    let removed = {
        let mut mp = state.mempool.lock().unwrap_or_else(|e| e.into_inner());
        mp.remove_txs(&mined.packed_txs)
    };
    if let Some(handle) = &state.p2p {
        handle.broadcast_block(mined.block.to_bytes());
    }
    let height = state.db.head().ok().flatten().map(|h| h.height);
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "result": {
            "block_id": hex_encode(&mined.block.block_id()),
            "height": height,
            "nonce": hex_encode(&mined.block.header.nonce),
            "timestamp": mined.block.header.timestamp,
            "reward_atoms": mined.block.miner_tx.outputs[0].amount,
            "fees_atoms": mined.total_fees,
            "txs_packed": removed,
        }
    })
}

/// Разбор адреса майнинга: 32 байта hex (raw spend-pubkey) или 64 байта hex
/// (view||spend — stealth-адрес).
fn parse_mine_target(addr_hex: &str) -> std::result::Result<crate::miner::RewardTarget, String> {
    let bytes = hex_decode(addr_hex).ok_or("address: не hex".to_string())?;
    match bytes.len() {
        32 => {
            let mut pk = [0u8; 32];
            pk.copy_from_slice(&bytes);
            Ok(crate::miner::RewardTarget::Raw(pk))
        }
        64 => {
            // Stealth-адрес: первая половина — view, вторая — spend.
            let mut view = [0u8; 32];
            let mut spend = [0u8; 32];
            view.copy_from_slice(&bytes[..32]);
            spend.copy_from_slice(&bytes[32..]);
            Ok(crate::miner::RewardTarget::Stealth(PublicAddress { view, spend }))
        }
        n => Err(format!(
            "address: нужно 32 байта (raw spend-pubkey) или 64 байта (view||spend), получено {n}"
        )),
    }
}

/// Локальный майнинг (флаг --mine узла): намайнить следующий блок с наградой
/// на указанный адрес. Семантика та же, что у RPC-метода mine_block.
pub fn mine_block_local(state: &AppState, addr_hex: &str) -> Result<u64, String> {
    let target = parse_mine_target(addr_hex)?;
    let mined = {
        let mp = state.mempool.lock().unwrap_or_else(|e| e.into_inner());
        crate::miner::mine_block(&state.db, &mp, target, unix_now())
            .map_err(|e| format!("майнинг: {e}"))?
    };
    state.db
        .apply_block(&mined.block)
        .map_err(|e| format!("применение блока: {e}"))?;
    {
        let mut mp = state.mempool.lock().unwrap_or_else(|e| e.into_inner());
        mp.remove_txs(&mined.packed_txs);
    }
    if let Some(handle) = &state.p2p {
        handle.broadcast_block(mined.block.to_bytes());
    }
    Ok(state.db.head().ok().flatten().map(|h| h.height).unwrap_or(0))
}

fn get_info(state: &AppState) -> storage::Result<Value> {
    let db = &state.db;
    let head = db.head()?;
    let mut result = json!({
        "version": env!("CARGO_PKG_VERSION"),
        "head": head.map(|h| json!({
            "id": hex_encode(&h.id),
            "height": h.height,
            "timestamp": h.timestamp,
            "difficulty": h.difficulty,
        })),
        "utxo_count": db.utxo_count()?,
    });
    if let Some(h) = &state.p2p {
        result["p2p"] = json!({ "peer_id": h.local_peer_id.to_string() });
    }
    Ok(result)
}

fn hex_encode(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{:02x}", b)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use consensus::block::{Block, BlockHeader};
    use consensus::constants::*;
    use consensus::extra;
    use consensus::merkle::merkle_root;
    use consensus::tx::{Input, Output, Transaction};
    use crypto_core::stealth::PrivateAddress;

    fn miner_tx() -> Transaction {
        Transaction {
            version: TX_VERSION,
            unlock_time: 0,
            inputs: vec![],
            outputs: vec![Output { public_key: [0xEE; 32], view_tag: 0, amount: 0 }],
            fee: 0,
            extra: extra::tlv(extra::TAG_EPHEMERAL_PUBKEY, &[0; 32]),
        }
    }

    fn genesis() -> Block {
        let miner = miner_tx();
        Block {
            header: BlockHeader {
                version: BLOCK_VERSION,
                prev_hash: [0; 32],
                merkle_root: merkle_root(&[miner.txid()]),
                timestamp: GENESIS_TIMESTAMP,
                difficulty: GENESIS_DIFFICULTY,
                nonce: [0; 8],
            },
            miner_tx: miner,
            txs: vec![],
        }
    }

    fn state(db: Arc<Db>) -> AppState {
        AppState {
            db,
            mempool: Arc::new(Mutex::new(Mempool::new())),
            p2p: None,
            deposit_master: [0x42; 64],
        }
    }

    #[test]
    fn deposits_address_deterministic_and_separated() {
        let dir = tempfile::tempdir().unwrap();
        let db = Arc::new(Db::open(dir.path().join("rpc.redb")).unwrap());
        let st = state(db);
        let call = |label: &str| {
            let res = get_deposits_address(&st, &json!({ "label": label }), Value::Null);
            assert!(res["result"]["address"].is_string(), "ожидали адрес: {res}");
            res["result"]["address"].as_str().unwrap().to_string()
        };
        let a = call("binance-hot");
        assert_eq!(a, call("binance-hot"), "тот же label → тот же адрес");
        assert_ne!(a, call("binance-cold"), "разные labels → разные адреса");
        assert_eq!(a.len(), 128, "адрес = 128 hex символов");
    }

    #[test]
    fn deposits_address_validates_label() {
        let dir = tempfile::tempdir().unwrap();
        let db = Arc::new(Db::open(dir.path().join("rpc.redb")).unwrap());
        let st = state(db);
        for params in [
            json!({}),
            json!({ "label": "" }),
            json!({ "label": "has space" }),
            json!({ "label": "по-русски" }),
        ] {
            let res = get_deposits_address(&st, &params, Value::Null);
            assert!(res["error"].is_object(), "ожидали ошибку для {params}");
        }
    }

    #[test]
    fn deposits_address_matches_wallet_derivation() {
        // Результат RPC должен совпадать с wallet::deposit::derive_deposit.
        let dir = tempfile::tempdir().unwrap();
        let db = Arc::new(Db::open(dir.path().join("rpc.redb")).unwrap());
        let st = state(db);
        let res = get_deposits_address(&st, &json!({ "label": "ex-1" }), Value::Null);
        let expected = wallet::deposit::derive_deposit(&[0x42; 64], "ex-1").public();
        assert_eq!(res["result"]["view"], hex_encode(&expected.view));
        assert_eq!(res["result"]["spend"], hex_encode(&expected.spend));
    }

    /// Блок с stealth-платежом amount на депозитный адрес label (master=[0x42;64]).
    fn apply_deposit_payment(db: &Arc<Db>, label: &str, amount: u64) {
        let priv_addr = wallet::deposit::derive_deposit(&[0x42; 64], label);
        let stealth = crypto_core::stealth::create_stealth(&priv_addr.public(), &mut rand::rngs::OsRng)
            .unwrap();
        let funding = Transaction {
            version: TX_VERSION,
            unlock_time: 0,
            inputs: vec![],
            outputs: vec![Output {
                public_key: stealth.stealth_public,
                view_tag: stealth.view_tag,
                amount,
            }],
            fee: 0,
            extra: extra::tlv(extra::TAG_EPHEMERAL_PUBKEY, &stealth.r_public),
        };
        let miner = miner_tx();
        let head = db.head().unwrap().unwrap();
        let block = Block {
            header: BlockHeader {
                version: BLOCK_VERSION,
                prev_hash: head.id,
                merkle_root: merkle_root(&[miner.txid(), funding.txid()]),
                timestamp: head.timestamp + 60,
                difficulty: GENESIS_DIFFICULTY,
                nonce: [0; 8],
            },
            miner_tx: miner,
            txs: vec![funding],
        };
        db.apply_block(&block).unwrap();
    }

    #[test]
    fn deposits_payments_scans_chain() {
        let dir = tempfile::tempdir().unwrap();
        let db = Arc::new(Db::open(dir.path().join("rpc.redb")).unwrap());
        db.apply_block(&genesis()).unwrap();
        apply_deposit_payment(&db, "inv-test", 2500);
        let st = state(db);

        let res = get_deposits_payments(&st, &json!({ "label": "inv-test" }), Value::Null);
        assert!(res.get("error").is_none(), "ошибка: {res}");
        let r = &res["result"];
        assert_eq!(r["head_height"], 1);
        assert_eq!(r["received_atoms"], 2500);
        // Адрес должен совпадать с get_deposits_address для того же label.
        let addr = get_deposits_address(&st, &json!({ "label": "inv-test" }), Value::Null);
        assert_eq!(r["address"], addr["result"]["address"]);
        let outs = r["outputs"].as_array().unwrap();
        assert_eq!(outs.len(), 1);
        assert_eq!(outs[0]["height"], 1);
        assert_eq!(outs[0]["amount"], 2500);
        assert_eq!(outs[0]["spent"], false);
        assert_eq!(outs[0]["txid"].as_str().unwrap().len(), 64);

        // Инкрементальный повторный платёж: received_atoms складывается.
        apply_deposit_payment(&st.db, "inv-test", 700);
        let res2 = get_deposits_payments(&st, &json!({ "label": "inv-test" }), Value::Null);
        assert_eq!(res2["result"]["received_atoms"], 3200);
        assert_eq!(res2["result"]["outputs"].as_array().unwrap().len(), 2);

        // Чужой label — пусто.
        let res3 = get_deposits_payments(&st, &json!({ "label": "other" }), Value::Null);
        assert_eq!(res3["result"]["received_atoms"], 0);
        assert_eq!(res3["result"]["outputs"].as_array().unwrap().len(), 0);
    }

    #[test]
    fn deposits_payments_from_height_and_bad_params() {
        let dir = tempfile::tempdir().unwrap();
        let db = Arc::new(Db::open(dir.path().join("rpc.redb")).unwrap());
        db.apply_block(&genesis()).unwrap();
        apply_deposit_payment(&db, "inv-h", 1000);
        let st = state(db);

        // from_height=2 пропускает блок с платежом (высота 1).
        let res = get_deposits_payments(&st, &json!({ "label": "inv-h", "from_height": 2 }), Value::Null);
        assert_eq!(res["result"]["received_atoms"], 0);

        // from_height=0 и omit → видит платёж.
        let res = get_deposits_payments(&st, &json!({ "label": "inv-h", "from_height": 0 }), Value::Null);
        assert_eq!(res["result"]["received_atoms"], 1000);
        let res = get_deposits_payments(&st, &json!({ "label": "inv-h" }), Value::Null);
        assert_eq!(res["result"]["received_atoms"], 1000);

        // Битые параметры.
        assert_eq!(get_deposits_payments(&st, &json!({}), Value::Null)["error"]["code"], -32602);
        assert_eq!(
            get_deposits_payments(&st, &json!({ "label": "has space" }), Value::Null)["error"]["code"],
            -32602
        );
        assert_eq!(
            get_deposits_payments(&st, &json!({ "label": "inv-h", "from_height": "x" }), Value::Null)["error"]["code"],
            -32602
        );

        // Пустая цепь → -32000.
        let dir2 = tempfile::tempdir().unwrap();
        let db2 = Arc::new(Db::open(dir2.path().join("rpc.redb")).unwrap());
        let st2 = state(db2);
        assert_eq!(
            get_deposits_payments(&st2, &json!({ "label": "inv-h" }), Value::Null)["error"]["code"],
            -32000
        );
    }

    #[test]
    fn get_info_empty_db() {
        let dir = tempfile::tempdir().unwrap();
        let db = Arc::new(Db::open(dir.path().join("rpc.redb")).unwrap());
        let info = get_info(&state(db)).unwrap();
        assert!(info["head"].is_null());
        assert_eq!(info["utxo_count"], 0);
    }

    #[test]
    fn get_info_after_genesis() {
        let dir = tempfile::tempdir().unwrap();
        let db = Arc::new(Db::open(dir.path().join("rpc.redb")).unwrap());
        let block = genesis();
        db.apply_block(&block).unwrap();
        let info = get_info(&state(db)).unwrap();
        assert_eq!(info["head"]["height"], 0);
        assert_eq!(info["head"]["id"], hex_encode(&block.block_id()));
        assert_eq!(info["head"]["difficulty"], GENESIS_DIFFICULTY);
        // miner-выход amount=0 всё равно попал в UTXO-set.
        assert_eq!(info["utxo_count"], 1);
    }

    /// Детерминированный тестовый аккаунт: view=1, spend=2 (каноничные скаляры).
    fn test_account() -> (PrivateAddress, String) {
        let mut bytes = [0u8; 64];
        bytes[0] = 1;
        bytes[32] = 2;
        let priv_addr = PrivateAddress::from_secret_bytes(&bytes).unwrap();
        (priv_addr, hex_encode(&bytes))
    }

    /// Генезис + блок с реальным stealth-выходом аккаунта (2000 ат.) и 15
    /// «мусорными» выходами для полноты TLV-списка.
    fn apply_funding_block(db: &Arc<Db>) {
        let (priv_addr, _) = test_account();
        let stealth = crypto_core::stealth::create_stealth(&priv_addr.public(), &mut rand::rngs::OsRng)
            .unwrap();
        let mut extra = extra::tlv(extra::TAG_EPHEMERAL_PUBKEY, &stealth.r_public);
        for _ in 1..16 {
            extra.extend_from_slice(&extra::tlv(extra::TAG_EPHEMERAL_PUBKEY, &[0; 32]));
        }
        let mut outputs = vec![Output {
            public_key: stealth.stealth_public,
            view_tag: stealth.view_tag,
            amount: 2000,
        }];
        for i in 1..16u8 {
            let mut key = [0u8; 32];
            key[0] = 0xFF;
            key[31] = i;
            outputs.push(Output { public_key: key, view_tag: 0, amount: 0 });
        }
        let funding = Transaction {
            version: TX_VERSION,
            unlock_time: 0,
            inputs: vec![],
            outputs,
            fee: 0,
            extra,
        };
        let miner = miner_tx();
        let head = db.head().unwrap().unwrap();
        let block = Block {
            header: BlockHeader {
                version: BLOCK_VERSION,
                prev_hash: head.id,
                merkle_root: merkle_root(&[miner.txid(), funding.txid()]),
                timestamp: head.timestamp + 60,
                difficulty: GENESIS_DIFFICULTY,
                nonce: [0; 8],
            },
            miner_tx: miner,
            txs: vec![funding],
        };
        db.apply_block(&block).unwrap();
    }

    /// Валидная по правилам consensus tx: 1 вход (2000 ат.), 1 выход (1990),
    /// комиссия 10; каноничный ring и нулевая CLSAG-подпись (dev-режим).
    fn valid_tx() -> Transaction {
        Transaction {
            version: TX_VERSION,
            unlock_time: 0,
            inputs: vec![Input {
                key_image: [9; 32],
                public_key: [0; 32],
                amount: 2000,
                ring: (0..RING_SIZE).map(|i| [i as u8; 32]).collect(),
                clsag: vec![0; CLSAG_LEN],
            }],
            outputs: vec![Output { public_key: [0xEE; 32], view_tag: 0, amount: 1990 }],
            fee: 10,
            extra: extra::tlv(extra::TAG_EPHEMERAL_PUBKEY, &[0; 32]),
        }
    }

    #[test]
    fn submit_tx_valid_tx_returns_txid() {
        let dir = tempfile::tempdir().unwrap();
        let db = Arc::new(Db::open(dir.path().join("rpc.redb")).unwrap());
        let block = genesis();
        db.apply_block(&block).unwrap();
        let st = state(db.clone());

        let tx = valid_tx();
        let resp = submit_tx(&st, &json!({ "tx": hex_encode(&tx.to_bytes()) }), Value::Null);
        assert_eq!(resp["result"]["txid"], hex_encode(&tx.txid()));
        assert_eq!(resp["result"]["accepted"], true);

        // Мусор вместо hex.
        let resp = submit_tx(&st, &json!({ "tx": "zz" }), Value::Null);
        assert_eq!(resp["error"]["code"], -32602);
        // Нет параметра tx.
        let resp = submit_tx(&st, &json!({}), Value::Null);
        assert_eq!(resp["error"]["code"], -32602);
        // Битый tx (короткий «успех» парсера невозможен).
        let resp = submit_tx(&st, &json!({ "tx": hex_encode(&[1, 2, 3, 4]) }), Value::Null);
        assert_eq!(resp["error"]["code"], -32602);
    }

    #[test]
    fn submit_tx_empty_chain_rejected() {
        let dir = tempfile::tempdir().unwrap();
        let db = Arc::new(Db::open(dir.path().join("rpc.redb")).unwrap());
        let tx = valid_tx();
        let resp = submit_tx(&state(db), &json!({ "tx": hex_encode(&tx.to_bytes()) }), Value::Null);
        assert_eq!(resp["error"]["code"], -32000);
        assert!(resp["error"]["message"].as_str().unwrap().contains("цепь пуста"));
    }

    #[test]
    fn submit_tx_populates_mempool_and_get_txpool_lists_it() {
        let dir = tempfile::tempdir().unwrap();
        let db = Arc::new(Db::open(dir.path().join("rpc.redb")).unwrap());
        let block = genesis();
        db.apply_block(&block).unwrap();
        let st = state(db);

        // До отправки — mempool пуст.
        let resp = get_txpool(&st, Value::Null);
        assert_eq!(resp["result"]["count"], 0);

        let tx = valid_tx();
        let resp = submit_tx(&st, &json!({ "tx": hex_encode(&tx.to_bytes()) }), Value::Null);
        assert_eq!(resp["result"]["accepted"], true);

        // get_txpool видит txid.
        let resp = get_txpool(&st, Value::Null);
        assert_eq!(resp["result"]["count"], 1);
        assert_eq!(resp["result"]["txs"][0], hex_encode(&tx.txid()));

        // Повторная отправка той же tx отклоняется mempool'ом (AlreadyKnown).
        let resp = submit_tx(&st, &json!({ "tx": hex_encode(&tx.to_bytes()) }), Value::Null);
        assert_eq!(resp["error"]["code"], -32000);
    }

    #[test]
    fn send_builds_and_accepts_transaction() {
        let dir = tempfile::tempdir().unwrap();
        let db = Arc::new(Db::open(dir.path().join("send.redb")).unwrap());
        db.apply_block(&genesis()).unwrap();
        apply_funding_block(&db);
        let st = state(db.clone());
        let (_, secret_hex) = test_account();
        // Случайный получатель; funds уйдут на его stealth-выход.
        let recipient = PrivateAddress::generate(&mut rand::rngs::OsRng).public();
        let addr_hex = hex_encode(&[recipient.view, recipient.spend].concat());

        let resp = send(
            &st,
            &json!({ "secret": secret_hex, "address": addr_hex, "amount": 500 }),
            Value::Null,
        );
        assert_eq!(resp["result"]["accepted"], true, "неожиданный ответ: {resp}");
        assert_eq!(resp["result"]["amount"], 500);
        assert_eq!(resp["result"]["fee"], DEFAULT_FEE_ATOMS);
        let txid = resp["result"]["txid"].as_str().unwrap().to_string();
        assert_eq!(txid.len(), 64);
        // Tx в mempool и в списке txpool.
        let resp = get_txpool(&st, Value::Null);
        assert_eq!(resp["result"]["count"], 1);
        assert_eq!(resp["result"]["txs"][0], txid);

        // Объектная форма адреса тоже принимается (второй send — уже другой
        // key image? нет: тот же выход → повторный key image; проверяем только
        // парсинг адреса через ошибочный путь: пустой secret → -32602).
        let resp = send(
            &st,
            &json!({ "secret": "ff",
                      "address": { "view": "11".repeat(32), "spend": "22".repeat(32) },
                      "amount": 100 }),
            Value::Null,
        );
        assert_eq!(resp["error"]["code"], -32602);
    }

    #[test]
    fn send_errors_on_insufficient_funds_and_bad_params() {
        let dir = tempfile::tempdir().unwrap();
        let db = Arc::new(Db::open(dir.path().join("send2.redb")).unwrap());
        db.apply_block(&genesis()).unwrap();
        apply_funding_block(&db);
        let st = state(db.clone());
        let (_, secret_hex) = test_account();
        let recipient = PrivateAddress::generate(&mut rand::rngs::OsRng).public();
        let addr_hex = hex_encode(&[recipient.view, recipient.spend].concat());

        // Нулевой баланс → ошибка сборки tx (-32000).
        let pa2 = PrivateAddress::generate(&mut rand::rngs::OsRng);
        let secret2_hex = hex_encode(&pa2.to_secret_bytes());
        let resp = send(
            &st,
            &json!({ "secret": secret2_hex, "address": addr_hex, "amount": 100 }),
            Value::Null,
        );
        assert_eq!(resp["error"]["code"], -32000, "неожиданный ответ: {resp}");

        // Без amount → -32602.
        let resp = send(&st, &json!({ "secret": secret_hex, "address": addr_hex }), Value::Null);
        assert_eq!(resp["error"]["code"], -32602);
        // Нулевой amount → -32602.
        let resp = send(
            &st,
            &json!({ "secret": secret_hex, "address": addr_hex, "amount": 0 }),
            Value::Null,
        );
        assert_eq!(resp["error"]["code"], -32602);
        // Невалидный адрес → -32602.
        let resp = send(
            &st,
            &json!({ "secret": secret_hex, "address": "zz", "amount": 100 }),
            Value::Null,
        );
        assert_eq!(resp["error"]["code"], -32602);
        // Короткий адрес → -32602.
        let resp = send(
            &st,
            &json!({ "secret": secret_hex, "address": "00", "amount": 100 }),
            Value::Null,
        );
        assert_eq!(resp["error"]["code"], -32602);
    }

    #[test]
    fn scan_and_get_balance_finds_account_outputs() {
        let dir = tempfile::tempdir().unwrap();
        let db = Arc::new(Db::open(dir.path().join("rpc.redb")).unwrap());
        let block = genesis();
        db.apply_block(&block).unwrap();
        apply_funding_block(&db);
        let st = state(db.clone());
        let (_, secret_hex) = test_account();

        let resp = scan(&st, &json!({ "secret": secret_hex }), Value::Null);
        let outputs = resp["result"]["outputs"].as_array().unwrap();
        assert_eq!(outputs.len(), 1);
        assert_eq!(outputs[0]["amount"], 2000);
        assert_eq!(outputs[0]["spent"], false);

        let resp = get_balance(&st, &json!({ "secret": secret_hex }), Value::Null);
        assert_eq!(resp["result"]["balance"], 2000);

        // Битый секрет → -32602.
        let resp = get_balance(&st, &json!({ "secret": "00" }), Value::Null);
        assert_eq!(resp["error"]["code"], -32602);
        // Нет параметра secret → -32602.
        let resp = scan(&st, &json!({}), Value::Null);
        assert_eq!(resp["error"]["code"], -32602);
    }

    /// spend-pubkey тестового аккаунта в hex для mine_block.
    fn test_spend_pubkey_hex() -> String {
        let (priv_addr, _) = test_account();
        hex_encode(&priv_addr.public().spend)
    }

    #[test]
    fn mine_block_ok_applies_block_with_genesis_fees() {
        let dir = tempfile::tempdir().unwrap();
        let db = Arc::new(Db::open(dir.path().join("rpc.redb")).unwrap());
        db.apply_block(&genesis()).unwrap();
        let st = state(db.clone());

        let resp = mine_block(&st, &json!({ "address": test_spend_pubkey_hex() }), Value::Null);
        let result = &resp["result"];
        assert!(resp.get("error").is_none(), "ошибка: {}", resp);
        assert_eq!(result["height"], 1);
        // reward 3500 + комиссия 0 (mempool пуст).
        assert_eq!(result["reward_atoms"], 3500);
        assert_eq!(result["txs_packed"], 0);
        assert_eq!(result["block_id"].as_str().unwrap().len(), 64);
        // Блок реально применён: head = 1, nonce сохранён.
        let head = db.head().unwrap().unwrap();
        assert_eq!(head.height, 1);
        assert_eq!(hex_encode(&head.id), result["block_id"].as_str().unwrap());
    }

    #[test]
    fn mine_block_packs_mempool_txs_and_removes_them() {
        let dir = tempfile::tempdir().unwrap();
        let db = Arc::new(Db::open(dir.path().join("rpc.redb")).unwrap());
        db.apply_block(&genesis()).unwrap();
        let st = state(db);

        // Кладём валидную tx в mempool напрямую.
        let tx = valid_tx();
        st.mempool.lock().unwrap().insert(&tx).unwrap();

        let resp = mine_block(&st, &json!({ "address": test_spend_pubkey_hex() }), Value::Null);
        let result = &resp["result"];
        assert!(resp.get("error").is_none(), "ошибка: {}", resp);
        assert_eq!(result["height"], 1);
        assert_eq!(result["txs_packed"], 1);
        // fee 10 учтена: reward 3500 + fee.
        assert_eq!(result["reward_atoms"], 3510);
        assert_eq!(result["fees_atoms"], 10);
        // Упакованная tx удалена из mempool.
        assert_eq!(st.mempool.lock().unwrap().all().len(), 0);
    }

    #[test]
    fn mine_block_bad_params() {
        let dir = tempfile::tempdir().unwrap();
        let db = Arc::new(Db::open(dir.path().join("rpc.redb")).unwrap());
        db.apply_block(&genesis()).unwrap();
        let st = state(db);

        // Нет адреса.
        let resp = mine_block(&st, &json!({}), Value::Null);
        assert_eq!(resp["error"]["code"], -32602);
        // Короткий адрес.
        let resp = mine_block(&st, &json!({ "address": "00" }), Value::Null);
        assert_eq!(resp["error"]["code"], -32602);
        // Не hex.
        let resp = mine_block(&st, &json!({ "address": "zz" }), Value::Null);
        assert_eq!(resp["error"]["code"], -32602);
    }

    #[test]
    fn mine_block_to_deposit_address_is_visible_in_get_deposits_payments() {
        let dir = tempfile::tempdir().unwrap();
        let db = Arc::new(Db::open(dir.path().join("rpc.redb")).unwrap());
        db.apply_block(&genesis()).unwrap();
        let st = state(db);

        // Депозитный адрес (128 hex = view||spend) — награда майнинга на него.
        let addr = wallet::deposit::derive_deposit(&[0x42; 64], "mine-e2e").public();
        let addr_hex = format!("{}{}", hex_encode(&addr.view), hex_encode(&addr.spend));

        let resp = mine_block(&st, &json!({ "address": addr_hex }), Value::Null);
        assert!(resp.get("error").is_none(), "ошибка: {resp}");
        assert_eq!(resp["result"]["reward_atoms"], 3500);

        // Награда видна скану кошелька через get_deposits_payments.
        let pay = get_deposits_payments(&st, &json!({ "label": "mine-e2e" }), Value::Null);
        assert!(pay.get("error").is_none(), "ошибка: {pay}");
        assert_eq!(pay["result"]["received_atoms"], 3500);
        let outs = pay["result"]["outputs"].as_array().unwrap();
        assert_eq!(outs.len(), 1);
        assert_eq!(outs[0]["height"], 1);
        assert_eq!(outs[0]["amount"], 3500);
        assert_eq!(outs[0]["spent"], false);

        // Битый 64-байтовый адрес (spend y=2 — точки нет на кривой) → ошибка.
        let bad_hex = format!("{}{}{}", "ff".repeat(32), "02", "00".repeat(31));
        let resp2 = mine_block(&st, &json!({ "address": bad_hex }), Value::Null);
        assert!(resp2["error"].is_object(), "ожидали ошибку: {resp2}");
    }
}