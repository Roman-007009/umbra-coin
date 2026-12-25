use std::sync::Arc;

use axum::body::Bytes;
use axum::extract::State;
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::Json;
use serde_json::{json, Value};

use crate::auth;
use crate::config::{ApiKey, Config};
use crate::invoices::InvoiceStore;
use crate::ratelimit::RateLimiter;
use crate::txwatch::TxTracker;
use crate::upstream;

#[derive(Clone)]
pub struct GwState {
    pub cfg: Arc<Config>,
    pub http: reqwest::Client,
    pub limiter: Arc<RateLimiter>,
    pub tx_tracker: Arc<TxTracker>,
    pub invoices: Arc<InvoiceStore>,
}

/// Собрать роутер шлюза (используется и в main, и в тестах).
pub fn router(state: GwState) -> axum::Router {
    axum::Router::new()
        .route("/", post(rpc).options(preflight))
        .route("/health", get(health))
        .route(
            "/invoice",
            post(crate::invoices::create_invoice).options(preflight),
        )
        .route("/invoice/{id}", get(crate::invoices::get_invoice))
        .with_state(state)
}

#[allow(dead_code)]
fn add_cors(builder: axum::http::response::Builder, cfg: &Config, origin: Option<&str>) -> Response {
    let Some(origin) = origin else {
        return builder
            .body(axum::body::Body::empty())
            .expect("сборка пустого ответа");
    };
    if !cfg.cors_allowed(origin) {
        return builder.body(axum::body::Body::empty()).expect("сборка пустого ответа");
    }
    builder
        .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, origin)
        .header(header::VARY, "Origin")
        .body(axum::body::Body::empty())
        .expect("сборка пустого ответа")
}

/// JSON-RPC ошибка с HTTP-статусом 200 (стандартный транспорт JSON-RPC).
pub(crate) fn jsonrpc_error(status: StatusCode, code: i64, message: String, extra_headers: HeaderMap) -> Response {
    let body = json!({
        "jsonrpc": "2.0",
        "id": null,
        "error": { "code": code, "message": message }
    });
    let mut builder = Response::builder().status(status).header(header::CONTENT_TYPE, "application/json");
    for (name, val) in extra_headers.iter() {
        builder = builder.header(name.clone(), val.clone());
    }
    builder
        .body(axum::body::Body::from(serde_json::to_string(&body).unwrap()))
        .expect("сборка JSON-RPC ошибки")
}

/// CORS preflight: OPTIONS /.
pub async fn preflight(State(st): State<GwState>, headers: HeaderMap) -> Response {
    let origin = headers
        .get(header::ORIGIN)
        .and_then(|v| v.to_str().ok())
        .map(str::to_string);
    let builder = Response::builder().status(StatusCode::NO_CONTENT);
    match origin.as_deref() {
        Some(o) if st.cfg.cors_allowed(o) => builder
            .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, o)
            .header(header::ACCESS_CONTROL_ALLOW_METHODS, "POST, OPTIONS")
            .header(header::ACCESS_CONTROL_ALLOW_HEADERS, "Content-Type, X-API-Key")
            .header(header::ACCESS_CONTROL_MAX_AGE, "86400")
            .header(header::VARY, "Origin")
            .body(axum::body::Body::empty())
            .expect("сборка preflight"),
        _ => builder.body(axum::body::Body::empty()).expect("сборка preflight"),
    }
}

/// POST / — проксирование JSON-RPC.
pub async fn rpc(
    State(st): State<GwState>,
    peer: axum::extract::ConnectInfo<std::net::SocketAddr>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let cfg = &st.cfg;
    let origin = headers
        .get(header::ORIGIN)
        .and_then(|v| v.to_str().ok())
        .map(str::to_string);
    let mut cors = HeaderMap::new();
    if let Some(o) = origin.as_deref() {
        if cfg.cors_allowed(o) {
            cors.insert(header::ACCESS_CONTROL_ALLOW_ORIGIN, o.parse().unwrap());
            cors.insert(header::VARY, "Origin".parse().unwrap());
        }
    }

    // 1. Аутентификация по API-ключу.
    let mut matched: Option<ApiKey> = None;
    if cfg.require_api_key() {
        let presented = match headers
            .get("x-api-key")
            .and_then(|v| v.to_str().ok())
        {
            Some(p) => p,
            None => {
                let mut h = HeaderMap::new();
                if let Some(o) = cors.get(header::ACCESS_CONTROL_ALLOW_ORIGIN) {
                    h.insert(header::ACCESS_CONTROL_ALLOW_ORIGIN, o.clone());
                }
                return jsonrpc_error(
                    StatusCode::UNAUTHORIZED,
                    -32001,
                    "нужен API-ключ: заголовок X-API-Key".into(),
                    h,
                );
            }
        };
        match auth::find_key(&cfg.api_keys, presented) {
            Some(k) => matched = Some(k.clone()),
            None => {
                return jsonrpc_error(StatusCode::UNAUTHORIZED, -32001, "неверный API-ключ".into(), HeaderMap::new());
            }
        }
    }

    // 2. Rate limit: по ключу (если задан), иначе по IP.
    // За реверс-прокси (Caddy) на localhost доверяем X-Forwarded-For / X-Real-IP:
    // иначе все клиенты попадают в общий бакет "ip:127.0.0.1" и один атакующий
    // может исчерпать лимит для всех (или, наоборот, спамить безнаказанно).
    let client_ip = if peer.0.ip().is_loopback() {
        headers
            .get("x-forwarded-for")
            .and_then(|v| v.to_str().ok())
            .and_then(|s| s.split(',').next())
            .and_then(|s| s.trim().parse::<std::net::IpAddr>().ok())
            .or_else(|| {
                headers
                    .get("x-real-ip")
                    .and_then(|v| v.to_str().ok())
                    .and_then(|s| s.trim().parse::<std::net::IpAddr>().ok())
            })
            .unwrap_or(peer.0.ip())
    } else {
        peer.0.ip()
    };
    let identity = match &matched {
        Some(k) => format!("key:{}", if k.name.is_empty() { k.key.clone() } else { k.name.clone() }),
        None => format!("ip:{}", client_ip),
    };
    let limit = matched
        .as_ref()
        .and_then(|k| k.rate_limit_per_minute)
        .unwrap_or(cfg.rate_limit_per_minute);
    let now = RateLimiter::now_secs();
    if !st.limiter.check(&identity, limit, now) {
        let mut h = HeaderMap::new();
        h.insert(
            header::RETRY_AFTER,
            RateLimiter::retry_after_secs(now).to_string().parse().unwrap(),
        );
        if let Some(o) = cors.get(header::ACCESS_CONTROL_ALLOW_ORIGIN) {
            h.insert(header::ACCESS_CONTROL_ALLOW_ORIGIN, o.clone());
        }
        return jsonrpc_error(
            StatusCode::TOO_MANY_REQUESTS,
            -32002,
            format!("превышен лимит запросов: {limit} в минуту"),
            h,
        );
    }

    // 3. Разбор запроса (без батчей — проще контролировать лимиты).
    let req: Value = match serde_json::from_slice(&body) {
        Ok(v) => v,
        Err(_) => {
            return jsonrpc_error(StatusCode::BAD_REQUEST, -32700, "не удалось разобрать JSON".into(), HeaderMap::new())
        }
    };
    if req.is_array() {
        return jsonrpc_error(StatusCode::BAD_REQUEST, -32600, "батч-запросы не поддерживаются".into(), HeaderMap::new());
    }
    let method = req.get("method").and_then(Value::as_str).unwrap_or("");
    if method.is_empty() {
        return jsonrpc_error(StatusCode::BAD_REQUEST, -32600, "отсутствует поле method".into(), HeaderMap::new());
    }

    // 4. Whitelist методов.
    if !cfg.methods.iter().any(|m| m == method) {
        return jsonrpc_error(
            StatusCode::OK,
            -32601,
            format!("метод '{method}' недоступен через публичный шлюз"),
            cors,
        );
    }

    // 5. Проксирование на ноду.
    let params = req.get("params").cloned().unwrap_or(json!([]));
    let fwd = json!({
        "jsonrpc": "2.0",
        "id": req.get("id").cloned().unwrap_or(json!(1)),
        "method": method,
        "params": params,
    });
    match st.http.post(&cfg.upstream).json(&fwd).send().await {
        Ok(resp) => {
            let status = resp.status();
            let text = resp.text().await.unwrap_or_default();
            // Для submit_tx/send запоминаем txid: диспетчер вебхуков пришлёт
            // событие tx_confirmed, когда транзакция попадёт в блок.
            if method == "submit_tx" || method == "send" {
                if let Ok(parsed) = serde_json::from_str::<Value>(&text) {
                    if let Some(txid) = parsed.pointer("/result/txid").and_then(Value::as_str) {
                        st.tx_tracker.record(txid);
                    }
                }
            }
            let mut builder = Response::builder()
                .status(status)
                .header(header::CONTENT_TYPE, "application/json");
            if let Some(o) = cors.get(header::ACCESS_CONTROL_ALLOW_ORIGIN) {
                builder = builder.header(header::ACCESS_CONTROL_ALLOW_ORIGIN, o.clone());
                builder = builder.header(header::VARY, "Origin");
            }
            builder
                .body(axum::body::Body::from(text))
                .expect("сборка проксированного ответа")
        }
        Err(e) => jsonrpc_error(
            StatusCode::BAD_GATEWAY,
            -32603,
            format!("нода недоступна: {e}"),
            cors,
        ),
    }
}

/// GET /health — жив ли шлюз и нода.
pub async fn health(State(st): State<GwState>) -> Response {
    match upstream::call(&st.http, &st.cfg.upstream, "get_info", json!([])).await {
        Ok(v) => {
            let height = v
                .pointer("/result/head/height")
                .and_then(Value::as_u64)
                .unwrap_or(0);
            Json(json!({ "status": "ok", "height": height })).into_response()
        }
        Err(e) => (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(json!({ "status": "degraded", "error": e })),
        )
            .into_response(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn add_cors_only_when_allowed() {
        let cfg: Config = serde_json::from_str(r#"{"allowed_origins":["https://ok.example"]}"#).unwrap();
        let ok = add_cors(
            Response::builder(),
            &cfg,
            Some("https://ok.example"),
        );
        assert_eq!(
            ok.headers().get(header::ACCESS_CONTROL_ALLOW_ORIGIN).unwrap(),
            "https://ok.example"
        );
        let bad = add_cors(Response::builder(), &cfg, Some("https://evil.example"));
        assert!(bad.headers().get(header::ACCESS_CONTROL_ALLOW_ORIGIN).is_none());
    }
}