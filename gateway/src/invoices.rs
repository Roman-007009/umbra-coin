//! Инвойс-сервис: приём платежей на персональные deposit-адреса ноды.
//!
//! Поток:
//! 1. Мерчант: `POST /invoice` → узел выдаёт deposit-адрес (view/spend ключи),
//!    шлюз создаёт инвойс (pending) и возвращает адрес + callback_secret (один раз).
//! 2. Плательщик переводит OBSD на адрес (через любой кошелёк/интерфейс).
//! 3. Монитор опрашивает `get_deposits_payments`, ведёт dedupe по (txid, out_idx),
//!    считает подтверждения от головы цепи и переводит инвойс в `paid`.
//! 4. При `callback_url` — HMAC-SHA256 POST на URL мерчанта (3 попытки, backoff 2с/10с),
//!    заголовок `X-Obsidian-Signature: sha256=<hex>`.
//!
//! Безопасность:
//! - `/invoice` и `/invoice/{id}` — публичные эндпоинты для браузерных виджетов:
//!   API-ключ необязателен; если передан, проверяется (неверный ключ → 401),
//!   иначе доступ по per-IP rate-limit. CORS-заголовки добавляются согласно
//!   `allowed_origins`. Прочие эндпоинты требуют API-ключ (если require_api_key).
//! - SSRF-фильтр для callback_url: приватные/loopback/link-local/CGNAT/multicast
//!    адреса и внутренние зоны DNS запрещены (опин `invoice_allow_private_callbacks`
//!    только для тестов).
//! - view/spend-ключи отдаются ТОЛЬКО в ответе на создание; GET не раскрывает ключи.
//! - callback_secret возвращается один раз при создании.

use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use axum::body::Bytes;
use axum::extract::{ConnectInfo, Path, State};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use rand::RngCore;
use serde::Serialize;
use serde_json::{json, Value};
use tokio::sync::Semaphore;

use crate::auth;
use crate::ratelimit::RateLimiter;
use crate::upstream;
use crate::{config::Config, proxy::GwState, webhooks};

const DEFAULT_CAPACITY: usize = 50_000;

pub fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum InvoiceState {
    Pending,
    Paid,
    Expired,
}

#[derive(Debug, Clone, Serialize)]
pub struct Invoice {
    pub id: String,
    pub label: String,
    pub address: String,
    /// Приватный view-ключ депозита — только в ответе создания, в GET не отдаётся.
    #[serde(skip)]
    pub view_key: String,
    /// Приватный spend-ключ депозита — только в ответе создания, в GET не отдаётся.
    #[serde(skip)]
    pub spend_key: String,
    pub amount_atoms: Option<u64>,
    pub confirmations: u32,
    pub scan_height: u64,
    pub created_at: u64,
    pub expires_at: u64,
    pub state: InvoiceState,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub callback_url: Option<String>,
    /// Секрет HMAC для callback'ов — возвращается один раз при создании.
    #[serde(skip)]
    pub callback_secret: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub paid_at: Option<u64>,
    /// Сколько аттомов уже принято (незатраченные unique-выходы).
    pub received_atoms: u64,
    /// Сколько unique платежей учтено.
    pub payments_count: u64,
    /// Увиденные payments: (txid_hex, out_idx) -> высота блока. Dedupe + подтверждения.
    #[serde(skip)]
    pub seen: HashMap<(String, u32), u64>,
}

impl Invoice {
    /// Публичное представление для GET /invoice/{id} — без ключей и секретов.
    pub fn public_json(&self) -> Value {
        json!({
            "id": self.id,
            "label": self.label,
            "address": self.address,
            "amount_atoms": self.amount_atoms,
            "received_atoms": self.received_atoms,
            "payments_count": self.payments_count,
            "confirmations": self.confirmations,
            "state": self.state,
            "created_at": self.created_at,
            "expires_at": self.expires_at,
            "paid_at": self.paid_at,
        })
    }
}

fn random_hex(bytes: usize) -> String {
    let mut buf = vec![0u8; bytes];
    rand::thread_rng().fill_bytes(&mut buf);
    buf.iter().map(|b| format!("{b:02x}")).collect()
}

/// Валидность метки deposit-адреса (та же, что на узле): 1..=64 [A-Za-z0-9-_.:].
pub fn valid_label(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 64
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | ':'))
}

/// SSRF-фильтр для callback_url. Разрешаем только http(s) на публичные адреса.
pub fn callback_allowed(url: &str, allow_private: bool) -> bool {
    let rest = if let Some(r) = url.strip_prefix("https://") {
        r
    } else if let Some(r) = url.strip_prefix("http://") {
        r
    } else {
        return false;
    };
    let hostport = rest.split(['/', '?', '#']).next().unwrap_or("");
    if hostport.is_empty() {
        return false;
    }
    // Хост: либо [ipv6], либо host[:port]
    let host = if let Some(inner) = hostport.strip_prefix('[') {
        match inner.find(']') {
            Some(i) => &inner[..i],
            None => return false,
        }
    } else {
        // host[:port] — отрезаем порт, если вторая часть числовая
        let (h, p) = hostport.split_once(':').unwrap_or((hostport, ""));
        if !p.is_empty() && !p.chars().all(|c| c.is_ascii_digit()) {
            return false;
        }
        h
    };
    if host.is_empty() {
        return false;
    }
    if allow_private {
        return true;
    }
    if let Ok(ip) = host.parse::<IpAddr>() {
        return !is_private_ip(ip);
    }
    let h = host.to_ascii_lowercase();
    if h == "localhost" || h.ends_with(".localhost") {
        return false;
    }
    if h.ends_with(".local") || h.ends_with(".internal") || h.ends_with(".onion") {
        return false;
    }
    true
}

fn is_private_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            let o = v4.octets();
            o[0] == 0 // "this" network
                || o[0] == 10
                || (o[0] == 127) // loopback
                || (o[0] == 100 && (64..=127).contains(&o[1])) // CGNAT 100.64/10
                || (o[0] == 169 && o[1] == 254) // link-local (вкл. 169.254.169.254 metadata)
                || (o[0] == 172 && (16..=31).contains(&o[1]))
                || (o[0] == 192 && o[1] == 168)
                || o[0] >= 224 // multicast + reserved
        }
        IpAddr::V6(v6) => {
            let seg = v6.segments();
            if seg[0] == 0 && seg[1..].iter().all(|&s| s == 0) {
                return true; // ::
            }
            if seg[0] == 0 && seg[1..6].iter().all(|&s| s == 0) && seg[6] == 0 && seg[7] == 1 {
                return true; // ::1
            }
            let b = v6.octets();
            b[0] == 0xfc || b[0] == 0xfd // unique local fc00::/7
                || (b[0] & 0xfe) == 0xfe // link-local fe80::/10
                || b[0] == 0xff // multicast ff00::/8
        }
    }
}

// ---------------------------------------------------------------------------
// Хранилище
// ---------------------------------------------------------------------------

#[derive(Debug, Default)]
struct Inner {
    map: HashMap<String, Invoice>,
    capacity: usize,
}

#[derive(Debug, Default)]
pub struct InvoiceStore {
    inner: Mutex<Inner>,
}

impl InvoiceStore {
    pub fn new() -> Arc<Self> {
        Arc::new(InvoiceStore {
            inner: Mutex::new(Inner {
                map: HashMap::new(),
                capacity: DEFAULT_CAPACITY,
            }),
        })
    }

    pub fn with_capacity(capacity: usize) -> Arc<Self> {
        Arc::new(InvoiceStore {
            inner: Mutex::new(Inner {
                map: HashMap::new(),
                capacity: capacity.max(1),
            }),
        })
    }

    pub fn insert(&self, inv: Invoice) {
        let mut inner = self.inner.lock().unwrap();
        inner.map.insert(inv.id.clone(), inv);
        while inner.map.len() > inner.capacity {
            // Сначала вытесняем самый старый ЗАВЕРШЁННЫЙ, затем самый старый вообще.
            let victim = inner
                .map
                .iter()
                .filter(|(_, i)| i.state != InvoiceState::Pending)
                .min_by_key(|(_, i)| i.created_at)
                .or_else(|| inner.map.iter().min_by_key(|(_, i)| i.created_at))
                .map(|(k, _)| k.clone());
            match victim {
                Some(v) => {
                    inner.map.remove(&v);
                }
                None => break,
            }
        }
    }

    pub fn get(&self, id: &str) -> Option<Invoice> {
        self.inner.lock().unwrap().map.get(id).cloned()
    }

    pub fn len(&self) -> usize {
        self.inner.lock().unwrap().map.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Лениво переводит pending-инвойс в expired, если TTL истёк.
    /// Возвращает true, если состояние изменилось.
    pub fn refresh_expiry(&self, id: &str, now: u64) -> bool {
        let mut inner = self.inner.lock().unwrap();
        if let Some(inv) = inner.map.get_mut(id) {
            if inv.state == InvoiceState::Pending && now >= inv.expires_at {
                inv.state = InvoiceState::Expired;
                return true;
            }
        }
        false
    }

    /// Переводит все просроченные pending в expired; возвращает их id.
    pub fn expire_overdue(&self, now: u64) -> Vec<String> {
        let mut inner = self.inner.lock().unwrap();
        let mut out = Vec::new();
        for inv in inner.map.values_mut() {
            if inv.state == InvoiceState::Pending && now >= inv.expires_at {
                inv.state = InvoiceState::Expired;
                out.push(inv.id.clone());
            }
        }
        out
    }

    /// Снимок pending-инвойсов для монитора: (id, label, scan_height).
    pub fn list_pending(&self) -> Vec<(String, String, u64)> {
        self.inner
            .lock()
            .unwrap()
            .map
            .values()
            .filter(|i| i.state == InvoiceState::Pending)
            .map(|i| (i.id.clone(), i.label.clone(), i.scan_height))
            .collect()
    }

    pub fn set_scan_height(&self, id: &str, height: u64) {
        let mut inner = self.inner.lock().unwrap();
        if let Some(inv) = inner.map.get_mut(id) {
            inv.scan_height = height;
        }
    }

    /// Применить результат `get_deposits_payments` к инвойсу.
    /// Возвращает Some(инвойс), если он только что стал paid (для callback'а).
    pub fn apply_payments(
        &self,
        id: &str,
        result: &Value,
        head_height: u64,
        now: u64,
    ) -> Option<Invoice> {
        let mut inner = self.inner.lock().unwrap();
        let inv = inner.map.get_mut(id)?;
        if inv.state != InvoiceState::Pending {
            return None;
        }
        let newly_paid = apply_payments_to(inv, result, head_height, now);
        if newly_paid {
            Some(inv.clone())
        } else {
            None
        }
    }
}

/// Чистое ядро apply_payments: разбирает outputs, dedupe, порог суммы, подтверждения.
/// Возвращает true, если инвойс только что оплачен.
pub fn apply_payments_to(inv: &mut Invoice, result: &Value, head_height: u64, now: u64) -> bool {
    if inv.state != InvoiceState::Pending {
        return false;
    }
    let outputs = match result.pointer("/outputs").and_then(Value::as_array) {
        Some(a) => a.clone(),
        None => return false,
    };
    for o in outputs {
        let spent = o.pointer("/spent").and_then(Value::as_bool).unwrap_or(false);
        let height = match o.pointer("/height").and_then(Value::as_u64) {
            Some(h) => h,
            None => continue,
        };
        let txid = match o.pointer("/txid").and_then(Value::as_str) {
            Some(t) => t.to_string(),
            None => continue,
        };
        let out_idx = match o.pointer("/out_idx").and_then(Value::as_u64) {
            Some(i) if i <= u32::MAX as u64 => i as u32,
            _ => continue,
        };
        let amount = match o.pointer("/amount").and_then(Value::as_u64) {
            Some(a) => a,
            None => continue,
        };
        if spent || height > head_height {
            continue; // ещё не подтверждён / уже потрачен — не учитываем
        }
        if inv.seen.insert((txid, out_idx), height).is_some() {
            continue; // дубликат — уже учтён
        }
        inv.received_atoms = inv.received_atoms.saturating_add(amount);
        inv.payments_count += 1;
    }
    let target = inv.amount_atoms.unwrap_or(1);
    if inv.received_atoms < target {
        return false;
    }
    // Подтверждения считаем от самого последнего учтённого платежа:
    // закрывающая сумма именно он, и он должен набрать нужную глубину.
    let max_height = match inv.seen.values().max() {
        Some(h) => *h,
        None => return false,
    };
    if head_height >= max_height && head_height - max_height + 1 >= u64::from(inv.confirmations) {
        inv.state = InvoiceState::Paid;
        inv.paid_at = Some(now);
        return true;
    }
    false
}

// ---------------------------------------------------------------------------
// HTTP-хэндлеры
// ---------------------------------------------------------------------------

fn rest_error(status: StatusCode, code: i64, message: &str) -> Response {
    (status, Json(json!({ "error": { "code": code, "message": message } }))).into_response()
}

/// Добавить CORS-заголовки к ответу, если Origin разрешён в allowed_origins.
/// Используется браузерными виджетами (donate/checkout), работающими без ключа.
fn with_cors(cfg: &Config, headers: &HeaderMap, resp: Response) -> Response {
    let Some(origin) = headers.get(header::ORIGIN).and_then(|v| v.to_str().ok()) else {
        return resp;
    };
    if !cfg.cors_allowed(origin) {
        return resp;
    }
    let (mut parts, body) = resp.into_parts();
    if let Ok(v) = HeaderValue::from_str(origin) {
        parts.headers.insert(header::ACCESS_CONTROL_ALLOW_ORIGIN, v);
    }
    parts.headers.insert(header::VARY, HeaderValue::from_static("Origin"));
    Response::from_parts(parts, body)
}

/// Аутентификация + rate-limit для REST-эндпоинтов (та же модель, что и в rpc-прокси).
/// `key_required` — требует ли эндпоинт API-ключ. На публичных эндпоинтах
/// (инвойсы для браузерных виджетов) ключ необязателен: передан, но неверен → 401;
/// отсутствует → анонимный доступ с per-IP rate-limit.
fn authorize(
    st: &GwState,
    peer: SocketAddr,
    headers: &HeaderMap,
    key_required: bool,
) -> Result<(), Response> {
    let cfg = &st.cfg;
    let mut limit = cfg.rate_limit_per_minute;
    let identity;

    let mut found_key = None;
    if let Some(v) = headers.get("x-api-key").and_then(|h| h.to_str().ok()) {
        found_key = auth::find_key(&cfg.api_keys, v);
        if found_key.is_none() {
            return Err(rest_error(
                StatusCode::UNAUTHORIZED,
                -32001,
                "недействительный API-ключ (X-API-Key)",
            ));
        }
    }
    if key_required && cfg.require_api_key() && found_key.is_none() {
        return Err(rest_error(
            StatusCode::UNAUTHORIZED,
            -32001,
            "отсутствует API-ключ (X-API-Key)",
        ));
    }
    if let Some(k) = found_key {
        let short = &k.key[..k.key.len().min(8)];
        let id = if k.name.is_empty() {
            format!("key:{short}")
        } else {
            format!("key:{}", k.name)
        };
        identity = id;
        if let Some(l) = k.rate_limit_per_minute {
            limit = l;
        }
    } else {
        let remote = peer.ip();
        let shown = if remote.is_loopback() {
            // За Caddy: доверяем XFF только когда соединение пришло с loopback.
            headers
                .get("x-forwarded-for")
                .and_then(|h| h.to_str().ok())
                .and_then(|s| s.split(',').next().map(str::trim))
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .unwrap_or_else(|| remote.to_string())
        } else {
            remote.to_string()
        };
        identity = format!("ip:{shown}");
    }

    let now = RateLimiter::now_secs();
    if limit > 0 && !st.limiter.check(&identity, limit, now) {
        let retry = RateLimiter::retry_after_secs(now);
        return Err((
            StatusCode::TOO_MANY_REQUESTS,
            [(header::RETRY_AFTER, retry.to_string())],
            Json(json!({ "error": { "code": -32002, "message": format!("слишком много запросов, повторите через {retry}с") } })),
        )
            .into_response());
    }
    Ok(())
}

/// POST /invoice — создать инвойс (публичный эндпоинт с CORS — для виджетов).
pub async fn create_invoice(
    State(st): State<GwState>,
    peer: ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let resp = create_invoice_inner(st.clone(), peer.0, headers.clone(), body).await;
    with_cors(&st.cfg, &headers, resp)
}

async fn create_invoice_inner(
    st: GwState,
    peer: SocketAddr,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    if let Err(r) = authorize(&st, peer, &headers, false) {
        return r;
    }
    let req: Value = match serde_json::from_slice(&body) {
        Ok(v) => v,
        Err(_) => {
            return rest_error(
                StatusCode::BAD_REQUEST,
                -32600,
                "тело запроса должно быть валидным JSON-объектом",
            )
        }
    };
    let req = match req.as_object() {
        Some(o) => o.clone(),
        None => {
            return rest_error(
                StatusCode::BAD_REQUEST,
                -32600,
                "ожидается JSON-объект",
            )
        }
    };

    // amount_atoms: необязательный, положительный.
    let amount_atoms = match req.get("amount_atoms") {
        None | Some(Value::Null) => None,
        Some(v) => match v.as_u64() {
            Some(a) if a > 0 => Some(a),
            _ => {
                return rest_error(
                    StatusCode::BAD_REQUEST,
                    -32602,
                    "amount_atoms должен быть целым положительным числом",
                )
            }
        },
    };

    // label: необязательный, генерируем автоматически.
    let label = match req.get("label").and_then(Value::as_str) {
        Some(l) => {
            if !valid_label(l) {
                return rest_error(
                    StatusCode::BAD_REQUEST,
                    -32602,
                    "label: 1..64 символа [A-Za-z0-9-_.:]",
                );
            }
            l.to_string()
        }
        None => format!("inv-{}", random_hex(8)),
    };

    // callback_url: необязательный, SSRF-фильтр.
    let callback_url = match req.get("callback_url").and_then(Value::as_str) {
        Some(u) => {
            if !callback_allowed(u, st.cfg.invoice_allow_private_callbacks) {
                return rest_error(
                    StatusCode::BAD_REQUEST,
                    -32602,
                    "callback_url: разрешены только http(s)-адреса публичных узлов",
                );
            }
            Some(u.to_string())
        }
        None => None,
    };

    // confirmations: 1..=100_000, по умолчанию из конфига.
    let confirmations = match req.get("confirmations") {
        None | Some(Value::Null) => st.cfg.invoice_default_confirmations.max(1),
        Some(v) => match v.as_u64() {
            Some(c) if (1..=100_000).contains(&c) => c as u32,
            _ => {
                return rest_error(
                    StatusCode::BAD_REQUEST,
                    -32602,
                    "confirmations должен быть целым от 1 до 100000",
                )
            }
        },
    };

    // ttl_sec: 60..=604_800, по умолчанию из конфига.
    let ttl_sec = match req.get("ttl_sec") {
        None | Some(Value::Null) => st.cfg.invoice_ttl_sec,
        Some(v) => match v.as_u64() {
            Some(t) if (60..=604_800).contains(&t) => t,
            _ => {
                return rest_error(
                    StatusCode::BAD_REQUEST,
                    -32602,
                    "ttl_sec должен быть целым от 60 до 604800",
                )
            }
        },
    };

    // Депозитный адрес на узле.
    let addr_res =
        upstream::call(&st.http, &st.cfg.upstream, "get_deposits_address", json!({ "label": label }))
            .await;
    let addr_res = match addr_res {
        Ok(v) => v,
        Err(e) => {
            return (
                StatusCode::BAD_GATEWAY,
                Json(json!({ "error": { "code": -32603, "message": format!("нода недоступна: {e}") } })),
            )
                .into_response()
        }
    };
    let address = match addr_res.pointer("/result/address").and_then(Value::as_str) {
        Some(a) => a.to_string(),
        None => {
            return (
                StatusCode::BAD_GATEWAY,
                Json(json!({ "error": { "code": -32603, "message": "нода вернула некорректный ответ get_deposits_address" } })),
            )
                .into_response()
        }
    };
    let view_key = addr_res
        .pointer("/result/view")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let spend_key = addr_res
        .pointer("/result/spend")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();

    // Стартовая высота сканирования: голова + 1 (fallback 0).
    let scan_height = upstream::call(&st.http, &st.cfg.upstream, "get_info", json!([]))
        .await
        .ok()
        .and_then(|v| {
            v.pointer("/result/head/height")
                .and_then(Value::as_u64)
                .map(|h| h + 1)
        })
        .unwrap_or(0);

    let now = unix_now();
    let callback_secret = callback_url.as_ref().map(|_| random_hex(16));
    let id = format!("inv_{}", random_hex(12));

    let inv = Invoice {
        id: id.clone(),
        label: label.clone(),
        address: address.clone(),
        view_key,
        spend_key,
        amount_atoms,
        confirmations,
        scan_height,
        created_at: now,
        expires_at: now + ttl_sec,
        state: InvoiceState::Pending,
        callback_url: callback_url.clone(),
        callback_secret: callback_secret.clone(),
        paid_at: None,
        received_atoms: 0,
        payments_count: 0,
        seen: HashMap::new(),
    };
    st.invoices.insert(inv.clone());

    let mut out = inv.public_json();
    // Ключи и secret — только здесь, один раз.
    out["view_key"] = Value::String(inv.view_key.clone());
    out["spend_key"] = Value::String(inv.spend_key.clone());
    out["check_url"] = Value::String(format!("/invoice/{id}"));
    if let Some(sec) = callback_secret {
        out["callback_secret"] = Value::String(sec);
    }
    if let Some(u) = callback_url {
        out["callback_url"] = Value::String(u);
    }
    (StatusCode::CREATED, Json(out)).into_response()
}

/// GET /invoice/{id} — статус инвойса (без ключей). Публичный эндпоинт с CORS.
pub async fn get_invoice(
    State(st): State<GwState>,
    peer: ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Response {
    let resp = get_invoice_inner(st.clone(), peer.0, headers.clone(), id).await;
    with_cors(&st.cfg, &headers, resp)
}

async fn get_invoice_inner(
    st: GwState,
    peer: SocketAddr,
    headers: HeaderMap,
    id: String,
) -> Response {
    if let Err(r) = authorize(&st, peer, &headers, false) {
        return r;
    }
    let now = unix_now();
    st.invoices.refresh_expiry(&id, now);
    match st.invoices.get(&id) {
        Some(inv) => Json(inv.public_json()).into_response(),
        None => rest_error(
            StatusCode::NOT_FOUND,
            -32004,
            "инвойс не найден или вытеснен из хранилища",
        ),
    }
}

// ---------------------------------------------------------------------------
// Монитор
// ---------------------------------------------------------------------------

pub async fn run_monitor(cfg: Config, http: reqwest::Client, store: Arc<InvoiceStore>) {
    loop {
        tokio::time::sleep(Duration::from_secs(cfg.invoice_poll_sec.max(1))).await;
        poll_once(&cfg, &http, &store).await;
    }
}

pub async fn poll_once(cfg: &Config, http: &reqwest::Client, store: &InvoiceStore) {
    let now = unix_now();
    store.expire_overdue(now);

    let pending = store.list_pending();
    if pending.is_empty() {
        return;
    }
    let head = match upstream::call(http, &cfg.upstream, "get_info", json!([])).await {
        Ok(v) => v
            .pointer("/result/head/height")
            .and_then(Value::as_u64)
            .unwrap_or(0),
        Err(_) => return, // нода недоступна — повторим на следующем тике
    };

    let sem = Arc::new(Semaphore::new(8));
    for (id, label, from_height) in pending {
        let params = json!({ "label": label, "from_height": from_height });
        let res = match upstream::call(http, &cfg.upstream, "get_deposits_payments", params).await {
            Ok(v) => v,
            Err(_) => continue, // повторим на следующем тике
        };
        let head_height = res
            .pointer("/result/head_height")
            .and_then(Value::as_u64)
            .unwrap_or(head);
        let result = res.pointer("/result").cloned().unwrap_or(Value::Null);
        let newly_paid = store.apply_payments(&id, &result, head_height, now);
        store.set_scan_height(&id, head_height + 1);

        if let Some(inv) = newly_paid {
            if let (Some(url), Some(secret)) = (inv.callback_url.clone(), inv.callback_secret.clone()) {
                let http2 = http.clone();
                let sem2 = sem.clone();
                tokio::spawn(async move {
                    let _permit = sem2.acquire().await;
                    deliver_callback(&http2, &url, &secret, &inv, unix_now()).await;
                });
            }
        }
    }
}

/// Доставка callback'а: 3 попытки, backoff 2с и 10с, HMAC-SHA256 подпись.
async fn deliver_callback(http: &reqwest::Client, url: &str, secret: &str, inv: &Invoice, now: u64) {
    let payload = json!({
        "event": "invoice_paid",
        "id": inv.id,
        "label": inv.label,
        "address": inv.address,
        "amount_atoms": inv.amount_atoms,
        "received_atoms": inv.received_atoms,
        "payments_count": inv.payments_count,
        "confirmations": inv.confirmations,
        "paid_at": inv.paid_at,
        "timestamp": now,
    });
    let body = match serde_json::to_vec(&payload) {
        Ok(b) => b,
        Err(_) => return,
    };
    let sig = webhooks::sign(secret, &body);
    let backoffs = [2u64, 10u64];
    for attempt in 0..3u32 {
        if attempt > 0 {
            tokio::time::sleep(Duration::from_secs(backoffs[attempt as usize - 1])).await;
        }
        let res = http
            .post(url)
            .header("Content-Type", "application/json")
            .header("X-Obsidian-Event", "invoice_paid")
            .header("X-Obsidian-Timestamp", now.to_string())
            .header("X-Obsidian-Signature", format!("sha256={sig}"))
            .body(body.clone())
            .timeout(Duration::from_secs(10))
            .send()
            .await;
        if let Ok(r) = res {
            if r.status().is_success() {
                return;
            }
        }
    }
    // Все попытки исчерпаны — молча теряем (статус всё равно доступен через GET /invoice/{id}).
}

// ---------------------------------------------------------------------------
// Тесты
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    fn make_invoice(id: &str, amount: Option<u64>, confirmations: u32, created_at: u64) -> Invoice {
        Invoice {
            id: id.into(),
            label: format!("lbl-{id}"),
            address: "Oaddr...".into(),
            view_key: "vk".into(),
            spend_key: "sk".into(),
            amount_atoms: amount,
            confirmations,
            scan_height: 0,
            created_at,
            expires_at: created_at + 3600,
            state: InvoiceState::Pending,
            callback_url: None,
            callback_secret: None,
            paid_at: None,
            received_atoms: 0,
            payments_count: 0,
            seen: HashMap::new(),
        }
    }

    fn payments_json(outputs: Vec<(u64, &str, u32, u64, bool)>, head: u64) -> Value {
        let outs: Vec<Value> = outputs
            .into_iter()
            .map(|(h, txid, idx, amt, spent)| {
                json!({ "height": h, "txid": txid, "out_idx": idx, "amount": amt, "spent": spent })
            })
            .collect();
        json!({ "label": "l", "head_height": head, "outputs": outs })
    }

    #[test]
    fn ids_and_labels_unique() {
        let a = format!("inv_{}", random_hex(12));
        let b = format!("inv_{}", random_hex(12));
        assert_ne!(a, b);
        assert!(a.starts_with("inv_"));
        assert_eq!(a.len(), 4 + 24);
        let secret = random_hex(16);
        assert_eq!(secret.len(), 32);
        assert!(secret.chars().all(|c| c.is_ascii_hexdigit()));
    }

    #[test]
    fn label_validation() {
        assert!(valid_label("merchant-1"));
        assert!(valid_label("a:b.c_d"));
        assert!(!valid_label(""));
        assert!(!valid_label(&"a".repeat(65)));
        assert!(!valid_label("has space"));
        assert!(!valid_label("русские"));
        assert!(!valid_label("semi;colon"));
    }

    #[test]
    fn callback_url_ssrf_matrix() {
        // Запрещено по умолчанию
        for bad in [
            "http://127.0.0.1:8080/hook",
            "http://10.0.0.5/",
            "http://192.168.1.1/",
            "http://172.16.0.1/",
            "http://169.254.169.254/latest/meta-data",
            "http://100.64.1.1/",
            "http://0.0.0.0/",
            "http://224.0.0.1/",
            "http://[::1]/",
            "http://[::]/",
            "http://[fd00::1]/",
            "http://[fe80::1]/",
            "http://[ff02::1]/",
            "http://localhost/hook",
            "http://api.localhost/hook",
            "http://printer.local/",
            "http://svc.internal/",
            "http://abc.onion/",
            "ftp://example.com/",
            "not-a-url",
            "https://",
            "http:///path",
            "http://host:notaport/",
        ] {
            assert!(!callback_allowed(bad, false), "должен быть запрещён: {bad}");
        }
        // Разрешено
        for ok in [
            "https://example.com/hook",
            "https://api.shop.io:8443/pay?x=1",
            "http://93.184.216.34/",
            "https://sub.domain.co.uk/path",
        ] {
            assert!(callback_allowed(ok, false), "должен быть разрешён: {ok}");
        }
        // Тестовый режим
        assert!(callback_allowed("http://127.0.0.1:9/hook", true));
        assert!(callback_allowed("http://localhost/", true));
        assert!(!callback_allowed("ftp://127.0.0.1/", true), "схема всё равно обязательна");
    }

    #[test]
    fn store_crud_and_len() {
        let store = InvoiceStore::with_capacity(10);
        assert!(store.is_empty());
        store.insert(make_invoice("i1", Some(100), 1, 1000));
        assert_eq!(store.len(), 1);
        let got = store.get("i1").unwrap();
        assert_eq!(got.id, "i1");
        assert!(store.get("nope").is_none());
    }

    #[test]
    fn store_evicts_finished_first_then_oldest() {
        let store = InvoiceStore::with_capacity(3);
        let mut old_paid = make_invoice("paid", Some(1), 1, 100);
        old_paid.state = InvoiceState::Paid;
        store.insert(old_paid);
        store.insert(make_invoice("p1", None, 1, 200));
        store.insert(make_invoice("p2", None, 1, 300));
        store.insert(make_invoice("p3", None, 1, 400)); // переполнение → вытесняем paid
        assert_eq!(store.len(), 3);
        assert!(store.get("paid").is_none());
        assert!(store.get("p1").is_some());
        // Ещё один — вытеснит самый старый pending (p1)
        store.insert(make_invoice("p4", None, 1, 500));
        assert!(store.get("p1").is_none());
        assert!(store.get("p4").is_some());
    }

    #[test]
    fn apply_payments_basic_dedupe_and_confirmations() {
        let mut inv = make_invoice("i1", Some(100), 2, 1000);

        // Платёж на 60 аттомов на высоте 10: меньше суммы — не оплачен.
        let r = payments_json(vec![(10, "aa", 0, 60, false)], 10);
        assert!(!apply_payments_to(&mut inv, &r, 10, 1100));
        assert_eq!(inv.received_atoms, 60);
        assert_eq!(inv.payments_count, 1);

        // Повторный тот же ответ — дедупликация.
        assert!(!apply_payments_to(&mut inv, &r, 10, 1100));
        assert_eq!(inv.received_atoms, 60);
        assert_eq!(inv.payments_count, 1);

        // spent-выход игнорируется.
        let r2 = payments_json(vec![(11, "bb", 0, 50, true)], 11);
        assert!(!apply_payments_to(&mut inv, &r2, 11, 1100));
        assert_eq!(inv.received_atoms, 60);

        // Второй платёж закрывает сумму (60+50=110 >= 100), но подтверждений ещё нет (1 < 2).
        let r3 = payments_json(vec![(12, "cc", 1, 50, false)], 12);
        assert!(!apply_payments_to(&mut inv, &r3, 12, 1100));
        assert_eq!(inv.received_atoms, 110);
        assert_eq!(inv.payments_count, 2);

        // Голова продвинулась: от самого раннего платежа (10) прошло 12-10+1=3 >= 2 → paid.
        let r4 = payments_json(vec![], 13);
        assert!(apply_payments_to(&mut inv, &r4, 13, 1300));
        assert_eq!(inv.state, InvoiceState::Paid);
        assert_eq!(inv.paid_at, Some(1300));

        // После оплаты новые платежи не меняют состояние.
        let r5 = payments_json(vec![(14, "dd", 0, 10, false)], 14);
        assert!(!apply_payments_to(&mut inv, &r5, 14, 1400));
        assert_eq!(inv.received_atoms, 110);
    }

    #[test]
    fn apply_payments_any_amount_invoice() {
        // amount_atoms = None → «любая сумма» (порог 1 аттом).
        let mut inv = make_invoice("i2", None, 1, 1000);
        let r = payments_json(vec![(5, "ee", 0, 1, false)], 5);
        assert!(apply_payments_to(&mut inv, &r, 5, 1001));
        assert_eq!(inv.state, InvoiceState::Paid);
    }

    #[test]
    fn expire_overdue_and_lazy_refresh() {
        let store = InvoiceStore::with_capacity(10);
        let mut inv = make_invoice("e1", None, 1, 1000);
        inv.expires_at = 2000;
        store.insert(inv);
        store.insert(make_invoice("e2", None, 1, 1000)); // expires_at 4600

        let expired = store.expire_overdue(2500);
        assert_eq!(expired, vec!["e1".to_string()]);
        assert_eq!(store.get("e1").unwrap().state, InvoiceState::Expired);
        assert_eq!(store.get("e2").unwrap().state, InvoiceState::Pending);

        // Ленивое истечение через GET.
        store.refresh_expiry("e2", 5000);
        assert_eq!(store.get("e2").unwrap().state, InvoiceState::Expired);
        // Повторно — no-op.
        assert!(!store.refresh_expiry("e2", 6000));
    }

    #[test]
    fn list_pending_and_scan_height() {
        let store = InvoiceStore::with_capacity(10);
        store.insert(make_invoice("s1", None, 1, 1000));
        let mut paid = make_invoice("s2", None, 1, 1000);
        paid.state = InvoiceState::Paid;
        store.insert(paid);
        let pending = store.list_pending();
        assert_eq!(pending.len(), 1);
        assert_eq!(pending[0].0, "s1");
        store.set_scan_height("s1", 42);
        assert_eq!(store.get("s1").unwrap().scan_height, 42);
    }

    #[test]
    fn public_json_hides_secrets() {
        let inv = make_invoice("i9", Some(5), 1, 1000);
        let j = inv.public_json();
        assert!(j.get("view_key").is_none());
        assert!(j.get("spend_key").is_none());
        assert!(j.get("callback_secret").is_none());
        assert_eq!(j["id"], "i9");
        assert_eq!(j["state"], "pending");
    }
}