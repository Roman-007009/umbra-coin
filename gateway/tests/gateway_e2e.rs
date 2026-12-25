//! Интеграционные тесты шлюза: аутентификация, лимиты, whitelist, CORS,
//! проксирование на заглушку ноды и подпись вебхуков.

use std::sync::Arc;

use axum::routing::post;
use serde_json::{json, Value};

use gateway::config::Config;
use gateway::proxy::{self, GwState};
use gateway::ratelimit::RateLimiter;

const KEY: &str = "test-key-0123456789abcdef";

/// Заглушка ноды: get_info с головой, get_block по высоте, всё остальное — ошибка метода.
fn node_router() -> axum::Router {
    axum::Router::new().route(
        "/",
        post(|body: String| async move {
            let v: Value = serde_json::from_str(&body).unwrap();
            let method = v["method"].as_str().unwrap_or("");
            let resp = match method {
                "get_info" => json!({
                    "jsonrpc": "2.0", "id": v["id"],
                    "result": { "version": "0.1.0", "head": { "id": "aa", "height": 42, "timestamp": 1, "difficulty": 1 }, "utxo_count": 100 }
                }),
                "get_block" => json!({
                    "jsonrpc": "2.0", "id": v["id"],
                    "result": { "height": v["params"]["height"], "header": { "nonce": "00" } }
                }),
                "get_deposits_address" => json!({
                    "jsonrpc": "2.0", "id": v["id"],
                    "result": { "label": v["params"]["label"], "view": "VIEWPUB", "spend": "SPPUB", "address": "OADDR" }
                }),
                "get_deposits_payments" => json!({
                    "jsonrpc": "2.0", "id": v["id"],
                    "result": {
                        "label": v["params"]["label"], "address": "OADDR", "head_height": 42,
                        "received_atoms": 500,
                        "outputs": [
                            { "height": 40, "txid": "ff00", "out_idx": 0, "amount": 500, "spent": false }
                        ]
                    }
                }),
                _ => json!({
                    "jsonrpc": "2.0", "id": v["id"],
                    "error": { "code": -32601, "message": "unknown method" }
                }),
            };
            axum::Json(resp)
        }),
    )
}

async fn start_node() -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, node_router()).await.unwrap();
    });
    format!("http://{addr}/")
}

fn gateway_cfg(upstream: String) -> Config {
    serde_json::from_str(&format!(
        r#"{{
            "upstream": "{upstream}",
            "api_keys": [{{ "key": "{KEY}", "name": "tester" }}],
            "methods": ["get_info", "get_block", "get_recent_blocks"]
        }}"#
    ))
    .unwrap()
}

fn state(cfg: Config) -> GwState {
    GwState {
        cfg: Arc::new(cfg),
        http: gateway::upstream::client(),
        limiter: Arc::new(RateLimiter::new()),
        tx_tracker: Arc::new(gateway::txwatch::TxTracker::new()),
        invoices: gateway::invoices::InvoiceStore::new(),
    }
}

async fn serve_gateway(cfg: Config) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let app = proxy::router(state(cfg));
    tokio::spawn(async move {
        axum::serve(
            listener,
            app.into_make_service_with_connect_info::<std::net::SocketAddr>(),
        )
        .await
        .unwrap();
    });
    format!("http://{addr}/")
}

async fn rpc_call(gw: &str, key: Option<&str>, body: Value) -> (u16, Value) {
    let http = reqwest::Client::new();
    let mut req = http.post(gw).json(&body);
    if let Some(k) = key {
        req = req.header("x-api-key", k);
    }
    let resp = req.send().await.unwrap();
    let status = resp.status().as_u16();
    let v = resp.json().await.unwrap();
    (status, v)
}

#[tokio::test]
async fn proxies_allowed_method_with_key() {
    let node = start_node().await;
    let gw = serve_gateway(gateway_cfg(node)).await;
    let (status, v) = rpc_call(
        &gw,
        Some(KEY),
        json!({"jsonrpc":"2.0","id":1,"method":"get_info","params":[]}),
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(v["result"]["head"]["height"], 42);
}

#[tokio::test]
async fn rejects_missing_and_wrong_key() {
    let node = start_node().await;
    let gw = serve_gateway(gateway_cfg(node)).await;

    let (status, v) = rpc_call(
        &gw,
        None,
        json!({"jsonrpc":"2.0","id":1,"method":"get_info","params":[]}),
    )
    .await;
    assert_eq!(status, 401);
    assert_eq!(v["error"]["code"], -32001);

    let (status, _) = rpc_call(
        &gw,
        Some("wrong-key-wrong-key-wrong"),
        json!({"jsonrpc":"2.0","id":1,"method":"get_info","params":[]}),
    )
    .await;
    assert_eq!(status, 401);
}

#[tokio::test]
async fn blocks_method_not_in_whitelist() {
    let node = start_node().await;
    let gw = serve_gateway(gateway_cfg(node)).await;
    let (status, v) = rpc_call(
        &gw,
        Some(KEY),
        json!({"jsonrpc":"2.0","id":1,"method":"mine_block","params":[]}),
    )
    .await;
    assert_eq!(status, 200); // JSON-RPC ошибки — транспорт 200
    assert_eq!(v["error"]["code"], -32601);
}

#[tokio::test]
async fn rate_limit_returns_429_with_retry_after() {
    let node = start_node().await;
    let mut cfg = gateway_cfg(node);
    cfg.rate_limit_per_minute = 2;
    let gw = serve_gateway(cfg).await;
    let body = json!({"jsonrpc":"2.0","id":1,"method":"get_info","params":[]});

    let (s1, _) = rpc_call(&gw, Some(KEY), body.clone()).await;
    let (s2, _) = rpc_call(&gw, Some(KEY), body.clone()).await;
    let (s3, v) = rpc_call(&gw, Some(KEY), body).await;
    assert_eq!((s1, s2, s3), (200, 200, 429));
    assert_eq!(v["error"]["code"], -32002);
}

#[tokio::test]
async fn health_ok_when_node_up() {
    let node = start_node().await;
    let gw = serve_gateway(gateway_cfg(node)).await;
    let http = reqwest::Client::new();
    let resp = http.get(format!("{gw}health")).send().await.unwrap();
    assert_eq!(resp.status(), 200);
    let v: Value = resp.json().await.unwrap();
    assert_eq!(v["status"], "ok");
    assert_eq!(v["height"], 42);
}

#[tokio::test]
async fn health_degraded_when_node_down() {
    let cfg: Config = serde_json::from_str(&format!(
        r#"{{"upstream":"http://127.0.0.1:1/","api_keys":[{{"key":"{KEY}"}}]}}"#
    ))
    .unwrap();
    let gw = serve_gateway(cfg).await;
    let http = reqwest::Client::new();
    let resp = http.get(format!("{gw}health")).send().await.unwrap();
    assert_eq!(resp.status(), 503);
}

#[tokio::test]
async fn cors_preflight_and_headers() {
    let node = start_node().await;
    let mut cfg = gateway_cfg(node);
    cfg.allowed_origins = vec!["https://obsidian.example".into()];
    let gw = serve_gateway(cfg).await;

    // Preflight для разрешённого origin.
    let http = reqwest::Client::new();
    let resp = http
        .request(reqwest::Method::OPTIONS, &gw)
        .header("origin", "https://obsidian.example")
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), 204);
    assert_eq!(
        resp.headers()["access-control-allow-origin"],
        "https://obsidian.example"
    );

    // Обычный запрос с разрешённым origin получает CORS-заголовки.
    let http2 = reqwest::Client::new();
    let resp = http2
        .post(&gw)
        .header("x-api-key", KEY)
        .header("origin", "https://obsidian.example")
        .json(&json!({"jsonrpc":"2.0","id":1,"method":"get_info","params":[]}))
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), 200);
    assert_eq!(
        resp.headers()["access-control-allow-origin"],
        "https://obsidian.example"
    );

    // Чужой origin — без CORS-заголовков.
    let resp = http
        .post(&gw)
        .header("x-api-key", KEY)
        .header("origin", "https://evil.example")
        .json(&json!({"jsonrpc":"2.0","id":1,"method":"get_info","params":[]}))
        .send()
        .await
        .unwrap();
    assert!(resp.headers().get("access-control-allow-origin").is_none());
}

#[tokio::test]
async fn webhook_signature_dispatch() {
    // Заглушка приёмника вебхуков + ноды с головой height=1.
    use std::sync::Mutex;

    let received: Arc<Mutex<Vec<(String, String)>>> = Arc::new(Mutex::new(Vec::new()));
    let recv_log = received.clone();

    let recv_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let recv_addr = recv_listener.local_addr().unwrap();
    let log = recv_log.clone();
    tokio::spawn(async move {
        axum::serve(
            recv_listener,
            post(move |headers: axum::http::HeaderMap, body: String| {
                let log = log.clone();
                async move {
                    log.lock().unwrap().push((
                        headers
                            .get("x-obsidian-signature")
                            .and_then(|v| v.to_str().ok())
                            .unwrap_or("")
                            .to_string(),
                        body,
                    ));
                    axum::http::StatusCode::OK
                }
            }),
        )
        .await
        .unwrap();
    });

    // Нода-заглушка, у которой высота головы растёт с каждым опросом,
    // чтобы диспетчер увидел новое событие.
    use std::sync::atomic::{AtomicU64, Ordering};
    let height = Arc::new(AtomicU64::new(0));
    let h2 = height.clone();
    let grow_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let grow_addr = grow_listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(
            grow_listener,
            post(move |body: String| {
                let h2 = h2.clone();
                async move {
                    let v: Value = serde_json::from_str(&body).unwrap();
                    let resp = match v["method"].as_str() {
                        Some("get_info") => json!({
                            "jsonrpc": "2.0", "id": v["id"],
                            "result": { "head": { "height": h2.fetch_add(1, Ordering::SeqCst) + 1 } }
                        }),
                        Some("get_block") => json!({
                            "jsonrpc": "2.0", "id": v["id"],
                            "result": { "height": v["params"]["height"] }
                        }),
                        _ => json!({ "jsonrpc": "2.0", "id": v["id"], "error": { "code": -32601, "message": "no" } }),
                    };
                    axum::Json(resp)
                }
            }),
        )
        .await
        .unwrap();
    });
    let node = format!("http://{grow_addr}/");
    let mut cfg: Config = serde_json::from_str(&format!(
        r#"{{
            "upstream": "{node}",
            "api_keys": [{{ "key": "{KEY}" }}],
            "webhook_poll_sec": 0,
            "webhooks": [{{
                "url": "http://{recv_addr}/hook",
                "secret": "webhook-secret-0123456789",
                "events": ["new_block"]
            }}]
        }}"#
    ))
    .unwrap();
    cfg.webhook_poll_sec = 0;

    // Запускаем диспетчер и ждём доставку.
    let http = gateway::upstream::client();
    let wcfg = cfg.clone();
    let tracker = Arc::new(gateway::txwatch::TxTracker::new());
    tokio::spawn(async move { gateway::webhooks::run(wcfg, http, tracker).await });

    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    loop {
        if !received.lock().unwrap().is_empty() {
            break;
        }
        assert!(std::time::Instant::now() < deadline, "вебхук не доставлен вовремя");
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }

    let (sig, body) = &received.lock().unwrap()[0];
    assert!(sig.starts_with("sha256="));
    let hex_sig = sig.trim_start_matches("sha256=");
    assert!(gateway::webhooks::verify(
        "webhook-secret-0123456789",
        body.as_bytes(),
        hex_sig
    ));
    let payload: Value = serde_json::from_str(body).unwrap();
    assert_eq!(payload["event"], "new_block");
}

/// tx_confirmed: txid, записанный в трекер, попадает в блок — подписчик
/// получает событие с подписью; повторного подтверждения не происходит.
#[tokio::test]
async fn webhook_tx_confirmed() {
    use std::sync::Mutex;

    let received: Arc<Mutex<Vec<(String, String)>>> = Arc::new(Mutex::new(Vec::new()));
    let recv_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let recv_addr = recv_listener.local_addr().unwrap();
    let log = received.clone();
    tokio::spawn(async move {
        axum::serve(
            recv_listener,
            post(move |headers: axum::http::HeaderMap, body: String| {
                let log = log.clone();
                async move {
                    log.lock().unwrap().push((
                        headers
                            .get("x-obsidian-signature")
                            .and_then(|v| v.to_str().ok())
                            .unwrap_or("")
                            .to_string(),
                        body,
                    ));
                    axum::http::StatusCode::OK
                }
            }),
        )
        .await
        .unwrap();
    });

    // Нода: голова растёт с каждым опросом; get_block возвращает блок с txid.
    use std::sync::atomic::{AtomicU64, Ordering};
    let height = Arc::new(AtomicU64::new(0));
    let h2 = height.clone();
    let grow_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let grow_addr = grow_listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(
            grow_listener,
            post(move |body: String| {
                let h2 = h2.clone();
                async move {
                    let v: Value = serde_json::from_str(&body).unwrap();
                    let resp = match v["method"].as_str() {
                        Some("get_info") => json!({
                            "jsonrpc": "2.0", "id": v["id"],
                            "result": { "head": { "height": h2.fetch_add(1, Ordering::SeqCst) + 1 } }
                        }),
                        Some("get_block") => json!({
                            "jsonrpc": "2.0", "id": v["id"],
                            "result": { "height": v["params"]["height"], "txs": [ { "txid": "deadbeef-tx" } ] }
                        }),
                        _ => json!({ "jsonrpc": "2.0", "id": v["id"], "error": { "code": -32601, "message": "no" } }),
                    };
                    axum::Json(resp)
                }
            }),
        )
        .await
        .unwrap();
    });
    let node = format!("http://{grow_addr}/");
    let cfg: Config = serde_json::from_str(&format!(
        r#"{{
            "upstream": "{node}",
            "api_keys": [{{ "key": "{KEY}" }}],
            "webhook_poll_sec": 0,
            "webhooks": [{{
                "url": "http://{recv_addr}/hook",
                "secret": "webhook-secret-0123456789",
                "events": ["tx_confirmed"]
            }}]
        }}"#
    ))
    .unwrap();

    // Предзаписываем txid в трекер — так, будто прокси прошёл submit_tx.
    let tracker = Arc::new(gateway::txwatch::TxTracker::new());
    tracker.record("deadbeef-tx");

    let http = gateway::upstream::client();
    let wcfg = cfg.clone();
    let tracker_for_run = tracker.clone();
    tokio::spawn(async move { gateway::webhooks::run(wcfg, http, tracker_for_run).await });

    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    loop {
        let found = received
            .lock()
            .unwrap()
            .iter()
            .any(|(_, b)| serde_json::from_str::<Value>(b).map(|v| v["event"] == "tx_confirmed").unwrap_or(false));
        if found {
            break;
        }
        assert!(std::time::Instant::now() < deadline, "tx_confirmed не доставлен вовремя");
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }

    let entries = received.lock().unwrap().clone();
    let (sig, body) = entries
        .iter()
        .find(|(_, b)| serde_json::from_str::<Value>(b).map(|v| v["event"] == "tx_confirmed").unwrap_or(false))
        .expect("событие tx_confirmed не найдено");
    let payload: Value = serde_json::from_str(body).unwrap();
    assert_eq!(payload["txid"], "deadbeef-tx");
    assert!(payload["confirmations"].as_u64().unwrap_or(0) >= 1);
    assert!(sig.starts_with("sha256="));
    assert!(gateway::webhooks::verify(
        "webhook-secret-0123456789",
        body.as_bytes(),
        sig.trim_start_matches("sha256=")
    ));
    // Подтверждённый txid удалён из трекера: повторного события не будет.
    assert_eq!(tracker.len(), 0);
}

/// Инвойсы end-to-end: создание → опрос → callback с валидной HMAC-подписью → paid.
#[tokio::test]
async fn invoice_create_poll_and_callback() {
    use std::sync::Mutex;

    let node = start_node().await;
    let mut cfg: Config = serde_json::from_str(&format!(
        r#"{{
            "upstream": "{node}",
            "api_keys": [{{ "key": "{KEY}", "name": "tester" }}],
            "allowed_origins": ["https://shop.example"],
            "methods": ["get_info"]
        }}"#
    ))
    .unwrap();
    cfg.invoice_allow_private_callbacks = true;

    // Приёмник callback'ов: сохраняем (заголовок подписи, тело).
    let received: Arc<Mutex<Vec<(String, String)>>> = Arc::new(Mutex::new(Vec::new()));
    let rx = received.clone();
    let cb_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let cb_addr = cb_listener.local_addr().unwrap();
    tokio::spawn(async move {
        let app = axum::Router::new().route(
            "/",
            post(|headers: axum::http::HeaderMap, body: String| async move {
                let sig = headers
                    .get("x-obsidian-signature")
                    .and_then(|v| v.to_str().ok())
                    .unwrap_or("")
                    .to_string();
                rx.lock().unwrap().push((sig, body));
                axum::http::StatusCode::OK
            }),
        );
        axum::serve(cb_listener, app).await.unwrap();
    });
    let callback_url = format!("http://{cb_addr}/");

    // Шлюз с общим доступом к state (чтобы дёрнуть poll_once вручную).
    let st = state(cfg.clone());
    let app = proxy::router(st.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let gw_addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(
            listener,
            app.into_make_service_with_connect_info::<std::net::SocketAddr>(),
        )
        .await
        .unwrap();
    });
    let gw = format!("http://{gw_addr}/");
    let http = reqwest::Client::new();

    // 1. Создание инвойса.
    let resp = http
        .post(format!("{gw}invoice"))
        .header("x-api-key", KEY)
        .json(&json!({ "amount_atoms": 500, "callback_url": callback_url }))
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status().as_u16(), 201);
    let created: Value = resp.json().await.unwrap();
    let id = created["id"].as_str().unwrap().to_string();
    assert!(id.starts_with("inv_"));
    assert_eq!(created["address"], "OADDR");
    assert_eq!(created["view_key"], "VIEWPUB");
    let secret = created["callback_secret"].as_str().unwrap().to_string();
    assert_eq!(secret.len(), 32);

    // 2. SSRF: приватный URL при выключенном флаге — 400.
    let mut cfg2 = cfg.clone();
    cfg2.invoice_allow_private_callbacks = false;
    let st2 = state(cfg2);
    let app2 = proxy::router(st2);
    let l2 = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let gw2 = format!("http://{}/", l2.local_addr().unwrap());
    tokio::spawn(async move {
        axum::serve(
            l2,
            app2.into_make_service_with_connect_info::<std::net::SocketAddr>(),
        )
        .await
        .unwrap();
    });
    let resp = http
        .post(format!("{gw2}invoice"))
        .header("x-api-key", KEY)
        .json(&json!({ "callback_url": "http://169.254.169.254/latest/meta-data" }))
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status().as_u16(), 400);

    // 3. Публичный эндпоинт для виджетов: GET без ключа доступен анонимно.
    let resp = http.get(format!("{gw}invoice/{id}")).send().await.unwrap();
    assert_eq!(resp.status().as_u16(), 200, "GET /invoice/{{id}} должен работать без ключа");

    // 3b. CORS: разрешённому origin выдаётся заголовок, чужому — нет.
    let resp = http
        .get(format!("{gw}invoice/{id}"))
        .header("origin", "https://shop.example")
        .send()
        .await
        .unwrap();
    assert_eq!(
        resp.headers()
            .get("access-control-allow-origin")
            .and_then(|v| v.to_str().ok()),
        Some("https://shop.example")
    );

    let resp = http
        .get(format!("{gw}invoice/{id}"))
        .header("origin", "https://evil.example")
        .send()
        .await
        .unwrap();
    assert!(
        resp.headers()
            .get("access-control-allow-origin")
            .is_none(),
        "чужой origin не должен получать CORS-заголовки"
    );

    // 3c. Неверный ключ → 401 даже на публичном эндпоинте.
    let resp = http
        .get(format!("{gw}invoice/{id}"))
        .header("x-api-key", "wrong-key")
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status().as_u16(), 401);

    // 3d. Анонимное создание инвойса без ключа (сценарий браузерного виджета).
    let resp = http
        .post(format!("{gw}invoice"))
        .header("origin", "https://shop.example")
        .json(&json!({ "amount_atoms": 7 }))
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status().as_u16(), 201, "POST /invoice должен работать без ключа");
    assert_eq!(
        resp.headers()
            .get("access-control-allow-origin")
            .and_then(|v| v.to_str().ok()),
        Some("https://shop.example")
    );

    // 4. GET со статусом pending.
    let resp = http
        .get(format!("{gw}invoice/{id}"))
        .header("x-api-key", KEY)
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status().as_u16(), 200);
    let before: Value = resp.json().await.unwrap();
    assert_eq!(before["state"], "pending");
    assert!(before.get("view_key").is_none(), "GET не должен раскрывать ключи");

    // 5. Опрос: платёж 500 аттомов на высоте 40, голова 42, confirmations=1 → paid.
    gateway::invoices::poll_once(&st.cfg, &st.http, &st.invoices).await;

    let after: Value = http
        .get(format!("{gw}invoice/{id}"))
        .header("x-api-key", KEY)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(after["state"], "paid");
    assert_eq!(after["received_atoms"], 500);

    // 6. Callback доставлен и подпись валидна.
    let entries = received.lock().unwrap().clone();
    assert_eq!(entries.len(), 1, "ожидался ровно один callback");
    let (sig, body) = &entries[0];
    assert!(sig.starts_with("sha256="));
    assert!(gateway::webhooks::verify(&secret, body.as_bytes(), sig.trim_start_matches("sha256=")));
    let payload: Value = serde_json::from_str(body).unwrap();
    assert_eq!(payload["event"], "invoice_paid");
    assert_eq!(payload["id"], id);
    assert_eq!(payload["amount_atoms"], 500);

    // 7. Повторный poll — без дублей callback'ов.
    gateway::invoices::poll_once(&st.cfg, &st.http, &st.invoices).await;
    assert_eq!(received.lock().unwrap().len(), 1);
}