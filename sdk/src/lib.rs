//! Obsidian SDK — типизированный клиент для узлов и шлюзов Obsidian.
//!
//! # Что даёт
//! - [`Client`] — JSON-RPC 2.0 клиент узла (`get_info`, `scan`, `get_balance`,
//!   `send`, `submit_tx`, `get_deposits_address`, …) с опциональным API-ключом.
//! - Инвойсы шлюза: [`Client::create_invoice`] (`POST /invoice`) и
//!   [`Client::get_invoice`] (`GET /invoice/{id}`).
//!
//! # Пример
//! ```no_run
//! # async fn example() -> Result<(), obsidian_sdk::Error> {
//! let client = obsidian_sdk::Client::new("https://gateway.example")
//!     .with_api_key("секретный-ключ");
//! let info = client.get_info().await?;
//! println!("высота цепи: {}", info.height());
//! # Ok(()) }
//! ```
//!
//! Все суммы — в атомах (u64). Секреты аккаунтов — hex-строки; SDK не генерирует
//! ключи (это делает нодовый/десктопный кошелёк), только передаёт их в RPC.

use serde::de::DeserializeOwned;
use serde::Deserialize;

/// Ошибки SDK: транспорт, HTTP-статус, разбор JSON и JSON-RPC ошибки узла.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// Сетевая ошибка или ошибка TLS/сборки запроса.
    #[error("сеть: {0}")]
    Transport(#[from] reqwest::Error),
    /// Нода/шлюз вернули JSON-RPC ошибку.
    #[error("RPC-ошибка {code}: {message}")]
    Rpc { code: i64, message: String },
    /// unexpected HTTP-статус (не 2xx).
    #[error("HTTP {status}: {body}")]
    Http { status: u16, body: String },
    /// ответ не распознан (не JSON или не та структура).
    #[error("некорректный ответ: {0}")]
    BadResponse(String),
}

impl Error {
    fn bad_response(msg: impl Into<String>) -> Self {
        Error::BadResponse(msg.into())
    }
}

pub type Result<T> = std::result::Result<T, Error>;

/// Параметры [`Client::create_invoice`].
#[derive(Debug, Default, Clone)]
pub struct CreateInvoice<'a> {
    /// Сумма в атомах; None — инвойс «на любую сумму».
    pub amount_atoms: Option<u64>,
    /// Метка 1..=64 [A-Za-z0-9-_.:]; по умолчанию случайная.
    pub label: Option<&'a str>,
    /// HTTPS-адрес для webhook-уведомления (публичный, проходит SSRF-фильтр).
    pub callback_url: Option<&'a str>,
    /// Число подтверждений до статуса Paid (по умолчанию — конфиг шлюза).
    pub confirmations: Option<u32>,
    /// Время жизни инвойса, секунд (60..=604800; по умолчанию — конфиг).
    pub ttl_sec: Option<u64>,
}

/// Клиент Obsidian (узел напрямую или через шлюз).
#[derive(Clone)]
pub struct Client {
    http: reqwest::Client,
    base_url: String,
    api_key: Option<String>,
}

impl Client {
    /// Клиент к узлу/шлюзу по базовому URL (без завершающего `/`).
    pub fn new(base_url: impl Into<String>) -> Self {
        let mut url = base_url.into();
        while url.ends_with('/') {
            url.pop();
        }
        Self {
            http: reqwest::Client::new(),
            base_url: url,
            api_key: None,
        }
    }

    /// Добавить API-ключ (заголовок `X-API-Key`, требуется шлюзом).
    pub fn with_api_key(mut self, key: impl Into<String>) -> Self {
        self.api_key = Some(key.into());
        self
    }

    /// Базовый URL клиента.
    pub fn base_url(&self) -> &str {
        &self.base_url
    }

    /// Низкоуровневый JSON-RPC вызов любого метода. Возвращает сырой `result`.
    pub async fn call_raw(&self, method: &str, params: serde_json::Value) -> Result<serde_json::Value> {
        let body = serde_json::json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": method,
            "params": params,
        });
        let mut req = self.http.post(&self.base_url).json(&body);
        if let Some(k) = &self.api_key {
            req = req.header("X-API-Key", k);
        }
        let resp = req.send().await?;
        let status = resp.status();
        let text = resp.text().await?;
        if !status.is_success() {
            return Err(Error::Http {
                status: status.as_u16(),
                body: text,
            });
        }
        let v: serde_json::Value =
            serde_json::from_str(&text).map_err(|e| Error::bad_response(format!("не JSON: {e}")))?;
        if let Some(err) = v.get("error") {
            let code = err.get("code").and_then(|c| c.as_i64()).unwrap_or(-1);
            let message = err
                .get("message")
                .and_then(|m| m.as_str())
                .unwrap_or("без сообщения")
                .to_string();
            return Err(Error::Rpc { code, message });
        }
        v.get("result")
            .cloned()
            .ok_or_else(|| Error::bad_response("в ответе нет поля result"))
    }

    /// Вызов с разбором `result` в типизированную структуру.
    async fn call<T: DeserializeOwned>(&self, method: &str, params: serde_json::Value) -> Result<T> {
        let result = self.call_raw(method, params).await?;
        serde_json::from_value(result).map_err(|e| Error::bad_response(format!("{method}: {e}")))
    }

    // -------------------------------------------------------------------------
    // Состояние сети
    // -------------------------------------------------------------------------

    /// Информация о состоянии узла: высота, сложность, число UTXO, пир.
    pub async fn get_info(&self) -> Result<NodeInfo> {
        self.call("get_info", serde_json::json!([])).await
    }

    /// Последние блоки (сводки). `limit` ≤ 50.
    pub async fn get_recent_blocks(&self, limit: u64) -> Result<RecentBlocks> {
        self.call(
            "get_recent_blocks",
            serde_json::json!({ "limit": limit }),
        )
        .await
    }

    /// Блок по высоте (со списком транзакций).
    pub async fn get_block(&self, height: u64) -> Result<serde_json::Value> {
        self.call("get_block", serde_json::json!({ "height": height }))
            .await
    }

    /// Транзакция по txid (64 hex).
    pub async fn get_tx(&self, txid: &str) -> Result<serde_json::Value> {
        self.call("get_tx", serde_json::json!({ "txid": txid })).await
    }

    /// Один выход (UTXO): сумма, статус траты.
    pub async fn get_utxo(&self, txid: &str, out_idx: u32) -> Result<Utxo> {
        self.call(
            "get_utxo",
            serde_json::json!({ "txid": txid, "out_idx": out_idx }),
        )
        .await
    }

    // -------------------------------------------------------------------------
    // Аккаунт: баланс, скан, отправка
    // -------------------------------------------------------------------------

    /// Баланс аккаунта в атомах. `secret` — 128 hex (view||spend), `from` — высота.
    pub async fn get_balance(&self, secret: &str, from: Option<u64>) -> Result<u64> {
        #[derive(Deserialize)]
        struct R {
            balance: u64,
        }
        let r: R = self
            .call(
                "get_balance",
                serde_json::json!({ "secret": secret, "from": from.unwrap_or(0) }),
            )
            .await?;
        Ok(r.balance)
    }

    /// Сканирование выходов аккаунта в цепи.
    pub async fn scan(&self, secret: &str, from: Option<u64>) -> Result<ScanResult> {
        self.call(
            "scan",
            serde_json::json!({ "secret": secret, "from": from.unwrap_or(0) }),
        )
        .await
    }

    /// Отправка средств: узел сам собирает транзакцию (кольца, stealth, сдача).
    /// `secret` — 128 hex отправителя, `address` — 128 hex получателя, `fee` — опц.
    pub async fn send(
        &self,
        secret: &str,
        address: &str,
        amount: u64,
        fee: Option<u64>,
    ) -> Result<TxHash> {
        let mut params = serde_json::json!({
            "secret": secret,
            "address": address,
            "amount": amount,
        });
        if let Some(f) = fee {
            params["fee"] = serde_json::json!(f);
        }
        let r: TxHash = self.call("send", params).await?;
        Ok(r)
    }

    /// Отправить уже собранную транзакцию (hex) в сеть.
    pub async fn submit_tx(&self, tx_hex: &str) -> Result<TxHash> {
        let r: TxHash = self
            .call("submit_tx", serde_json::json!({ "tx": tx_hex }))
            .await?;
        Ok(r)
    }

    // -------------------------------------------------------------------------
    // Депозитные адреса (для бирж/обменников)
    // -------------------------------------------------------------------------

    /// Детерминированный депозитный адрес по метке (1..=64 [A-Za-z0-9-_.:]).
    pub async fn get_deposits_address(&self, label: &str) -> Result<DepositAddress> {
        self.call(
            "get_deposits_address",
            serde_json::json!({ "label": label }),
        )
        .await
    }

    /// Входящие платежи депозитного адреса (публичная часть; секреты на узле).
    pub async fn get_deposits_payments(
        &self,
        label: &str,
        from_height: Option<u64>,
    ) -> Result<serde_json::Value> {
        let mut params = serde_json::json!({ "label": label });
        if let Some(h) = from_height {
            params["from_height"] = serde_json::json!(h);
        }
        self.call("get_deposits_payments", params).await
    }

    // -------------------------------------------------------------------------
    // Инвойсы шлюза (REST /invoice)
    // -------------------------------------------------------------------------

    /// Создать инвойс: `POST /invoice` → 201 с адресом и ключами (один раз).
    pub async fn create_invoice(&self, p: CreateInvoice<'_>) -> Result<Invoice> {
        let mut body = serde_json::Map::new();
        if let Some(a) = p.amount_atoms {
            body.insert("amount_atoms".into(), serde_json::json!(a));
        }
        if let Some(l) = p.label {
            body.insert("label".into(), serde_json::json!(l));
        }
        if let Some(u) = p.callback_url {
            body.insert("callback_url".into(), serde_json::json!(u));
        }
        if let Some(c) = p.confirmations {
            body.insert("confirmations".into(), serde_json::json!(c));
        }
        if let Some(t) = p.ttl_sec {
            body.insert("ttl_sec".into(), serde_json::json!(t));
        }
        let resp = self.post_rest("/invoice", serde_json::Value::Object(body)).await?;
        serde_json::from_value(resp).map_err(|e| Error::bad_response(format!("invoice: {e}")))
    }

    /// Статус инвойса: `GET /invoice/{id}` (без ключей).
    pub async fn get_invoice(&self, id: &str) -> Result<Invoice> {
        let url = format!("{}/invoice/{id}", self.base_url);
        let mut req = self.http.get(&url);
        if let Some(k) = &self.api_key {
            req = req.header("X-API-Key", k);
        }
        let resp = req.send().await?;
        let status = resp.status();
        let text = resp.text().await?;
        if !status.is_success() {
            return Err(Error::Http {
                status: status.as_u16(),
                body: text,
            });
        }
        serde_json::from_str(&text)
            .map_err(|e| Error::bad_response(format!("invoice {id}: {e}")))
    }

    /// POST с JSON-телом и разбором ответа (общий helper REST-эндпоинтов).
    async fn post_rest(&self, path: &str, body: serde_json::Value) -> Result<serde_json::Value> {
        let url = format!("{}{path}", self.base_url);
        let mut req = self.http.post(&url).json(&body);
        if let Some(k) = &self.api_key {
            req = req.header("X-API-Key", k);
        }
        let resp = req.send().await?;
        let status = resp.status();
        let text = resp.text().await?;
        if !status.is_success() {
            return Err(Error::Http {
                status: status.as_u16(),
                body: text,
            });
        }
        serde_json::from_str(&text)
            .map_err(|e| Error::bad_response(format!("{path}: не JSON: {e}")))
    }
}

// ---------------------------------------------------------------------------
// Типизированные ответы
// ---------------------------------------------------------------------------

/// [`Client::get_info`]: состояние узла.
#[derive(Debug, Clone, Deserialize)]
pub struct NodeInfo {
    /// Голова цепи: высота/время/сложность (None — цепь пуста).
    pub head: Option<HeadInfo>,
    /// Число непротраченных выходов в базе узла.
    pub utxo_count: u64,
    /// P2P-идентификатор локального пира (если узел в сети).
    pub p2p: Option<serde_json::Value>,
}

impl NodeInfo {
    /// Высота головы (0, если цепь пуста).
    pub fn height(&self) -> u64 {
        self.head.as_ref().map(|h| h.height).unwrap_or(0)
    }
}

/// Голова цепи.
#[derive(Debug, Clone, Deserialize)]
pub struct HeadInfo {
    pub id: String,
    pub height: u64,
    pub timestamp: u64,
    pub difficulty: u64,
}

/// [`Client::get_recent_blocks`].
#[derive(Debug, Clone, Deserialize)]
pub struct RecentBlocks {
    pub blocks: Vec<serde_json::Value>,
    pub count: usize,
}

/// [`Client::get_utxo`]: выход и статус траты.
#[derive(Debug, Clone, Deserialize)]
pub struct Utxo {
    pub txid: String,
    pub out_idx: u32,
    pub public_key: String,
    pub view_tag: Option<u8>,
    pub amount: u64,
    pub spent: bool,
    pub spent_height: Option<u64>,
}

/// Результат [`Client::scan`].
#[derive(Debug, Clone, Deserialize)]
pub struct ScanResult {
    pub from: u64,
    pub outputs: Vec<ScanOutput>,
}

impl ScanResult {
    /// Сумма непотраченных выходов, атомы.
    pub fn unspent_total(&self) -> u64 {
        self.outputs.iter().filter(|o| !o.spent).map(|o| o.amount).sum()
    }
}

/// Выход из скана аккаунта.
#[derive(Debug, Clone, Deserialize)]
pub struct ScanOutput {
    pub height: u64,
    pub txid: String,
    pub out_idx: u32,
    pub amount: u64,
    pub spent: bool,
}

/// Ответ `send`/`submit_tx`: txid + эхо суммы/комиссии (у submit_tx нет полей).
#[derive(Debug, Clone, Deserialize)]
pub struct TxHash {
    pub txid: String,
    #[serde(default)]
    pub amount: Option<u64>,
    #[serde(default)]
    pub fee: Option<u64>,
    #[serde(default)]
    pub accepted: Option<bool>,
}

/// [`Client::get_deposits_address`].
#[derive(Debug, Clone, Deserialize)]
pub struct DepositAddress {
    pub label: String,
    pub view: String,
    pub spend: String,
    /// Склейка view||spend — адрес для приёма платежей.
    pub address: String,
}

/// Инвойс шлюза (создание — с ключами; [`Client::get_invoice`] — без них).
#[derive(Debug, Clone, Deserialize)]
pub struct Invoice {
    pub id: String,
    pub label: String,
    pub address: String,
    /// None — «инвойс на любую сумму».
    #[serde(default)]
    pub amount_atoms: Option<u64>,
    pub confirmations: u32,
    pub created_at: u64,
    pub expires_at: u64,
    /// pending | paid | expired
    pub state: String,
    #[serde(default)]
    pub received_atoms: u64,
    #[serde(default)]
    pub payments_count: u64,
    // Только при создании (один раз):
    #[serde(default)]
    pub view_key: Option<String>,
    #[serde(default)]
    pub spend_key: Option<String>,
    #[serde(default)]
    pub check_url: Option<String>,
    #[serde(default)]
    pub callback_url: Option<String>,
    #[serde(default)]
    pub callback_secret: Option<String>,
}

impl Invoice {
    /// Оплачен ли инвойс (state == "paid").
    pub fn is_paid(&self) -> bool {
        self.state == "paid"
    }
}

// ---------------------------------------------------------------------------
// Тесты: mock-сервер на std::net (без внешних зависимостей)
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::mpsc;

    /// Поднять mock-HTTP-сервер в потоке: на каждый запрос — заготовленный ответ.
    /// Возвращает (base_url, приёмник тел запросов).
    fn mock_server(responses: Vec<(u16, String)>) -> (String, mpsc::Receiver<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let addr = listener.local_addr().unwrap();
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            for (status, body) in responses {
                let (mut stream, _) = match listener.accept() {
                    Ok(v) => v,
                    Err(_) => break,
                };
                let mut buf = Vec::new();
                let mut tmp = [0u8; 4096];
                // Читаем заголовки + тело (по Content-Length).
                loop {
                    let n = match stream.read(&mut tmp) {
                        Ok(0) => break,
                        Ok(n) => n,
                        Err(_) => break,
                    };
                    buf.extend_from_slice(&tmp[..n]);
                    if let Some(pos) = find_headers_end(&buf) {
                        let head = String::from_utf8_lossy(&buf[..pos]).into_owned();
                        let clen: usize = head
                            .lines()
                            .find_map(|l| {
                                let (k, v) = l.split_once(':')?;
                                k.trim().eq_ignore_ascii_case("content-length")
                                    .then(|| v.trim().parse().ok())?
                            })
                            .unwrap_or(0);
                        if buf.len() >= pos + 4 + clen {
                            break;
                        }
                    }
                }
                let req = String::from_utf8_lossy(&buf).into_owned();
                let _ = tx.send(req);
                let resp = format!(
                    "HTTP/1.1 {status} OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let mut s = stream;
                let _ = s.write_all(resp.as_bytes());
                let _ = s.flush();
            }
        });
        (format!("http://{addr}"), rx)
    }

    fn find_headers_end(buf: &[u8]) -> Option<usize> {
        buf.windows(4).position(|w| w == b"\r\n\r\n")
    }

    fn ok_result(result: serde_json::Value) -> String {
        serde_json::json!({ "jsonrpc": "2.0", "id": 1, "result": result }).to_string()
    }

    #[tokio::test]
    async fn get_info_parses_head() {
        let body = ok_result(serde_json::json!({
            "head": { "id": "aa".repeat(32), "height": 123, "timestamp": 42, "difficulty": 7 },
            "utxo_count": 9,
        }));
        let (url, rx) = mock_server(vec![(200, body)]);
        let client = Client::new(url);
        let info = client.get_info().await.expect("get_info");
        assert_eq!(info.height(), 123);
        assert_eq!(info.utxo_count, 9);
        let req = rx.recv().unwrap();
        assert!(req.contains("\"method\":\"get_info\""), "тело запроса: {req}");
    }

    #[tokio::test]
    async fn api_key_header_sent() {
        let (url, rx) = mock_server(vec![(200, ok_result(serde_json::json!({
            "head": null, "utxo_count": 0,
        })))]);
        let client = Client::new(url).with_api_key("k0123456789abcdef");
        client.get_info().await.expect("get_info");
        let req = rx.recv().unwrap();
        assert!(
            req.to_ascii_lowercase().contains("x-api-key: k0123456789abcdef"),
            "заголовки: {req}"
        );
    }

    #[tokio::test]
    async fn rpc_error_maps_to_sdk_error() {
        let body = serde_json::json!({
            "jsonrpc": "2.0", "id": 1,
            "error": { "code": -32602, "message": "нужен параметр amount (атомы)" }
        })
        .to_string();
        let (url, _rx) = mock_server(vec![(200, body)]);
        let client = Client::new(url);
        let err = client
            .send(&"00".repeat(64), &"11".repeat(64), 0, None)
            .await
            .expect_err("ожидали ошибку");
        match err {
            Error::Rpc { code, message } => {
                assert_eq!(code, -32602);
                assert!(message.contains("amount"), "{message}");
            }
            other => panic!("ожидали Rpc, получили {other:?}"),
        }
    }

    #[tokio::test]
    async fn balance_and_scan() {
        let scan_body = ok_result(serde_json::json!({
            "from": 0,
            "outputs": [
                { "height": 5, "txid": "ab".repeat(32), "out_idx": 0, "amount": 1000, "spent": false },
                { "height": 6, "txid": "cd".repeat(32), "out_idx": 0, "amount": 500, "spent": true },
            ]
        }));
        let bal_body = ok_result(serde_json::json!({ "balance": 1000 }));
        let (url, _rx) = mock_server(vec![(200, bal_body), (200, scan_body)]);
        let client = Client::new(url);
        assert_eq!(client.get_balance(&"00".repeat(64), None).await.unwrap(), 1000);
        let scan = client.scan(&"00".repeat(64), None).await.unwrap();
        assert_eq!(scan.outputs.len(), 2);
        assert_eq!(scan.unspent_total(), 1000);
    }

    #[tokio::test]
    async fn send_and_submit_tx() {
        let send_body = ok_result(serde_json::json!({
            "txid": "ef".repeat(32), "amount": 700, "fee": 1
        }));
        let submit_body = ok_result(serde_json::json!({ "txid": "12".repeat(32), "accepted": true }));
        let (url, rx) = mock_server(vec![(200, send_body), (200, submit_body)]);
        let client = Client::new(url);
        let r = client
            .send(&"00".repeat(64), &"11".repeat(64), 700, Some(1))
            .await
            .unwrap();
        assert_eq!(r.txid, "ef".repeat(32));
        assert_eq!(r.amount, Some(700));
        let r2 = client.submit_tx("deadbeef").await.unwrap();
        assert_eq!(r2.txid, "12".repeat(32));
        assert_eq!(r2.accepted, Some(true));
        let reqs: Vec<String> = rx.try_iter().collect();
        assert!(reqs[0].contains("\"method\":\"send\""));
        assert!(reqs[1].contains("\"method\":\"submit_tx\""));
    }

    #[tokio::test]
    async fn deposits_address_and_invoice() {
        let dep_body = ok_result(serde_json::json!({
            "label": "shop-1", "view": "11".repeat(32), "spend": "22".repeat(32),
            "address": format!("{}{}", "11".repeat(32), "22".repeat(32)),
        }));
        let inv_body = serde_json::json!({
            "id": "inv_deadbeef", "label": "shop-1",
            "address": "aa".repeat(64), "amount_atoms": 1500,
            "confirmations": 3, "created_at": 100, "expires_at": 4600,
            "state": "pending", "received_atoms": 0, "payments_count": 0,
            "view_key": "11".repeat(32), "spend_key": "22".repeat(32),
            "check_url": "/invoice/inv_deadbeef",
        })
        .to_string();
        let status_body = serde_json::json!({
            "id": "inv_deadbeef", "label": "shop-1",
            "address": "aa".repeat(64), "amount_atoms": 1500,
            "confirmations": 3, "created_at": 100, "expires_at": 4600,
            "state": "paid", "received_atoms": 1500, "payments_count": 1,
        })
        .to_string();
        let (url, rx) = mock_server(vec![
            (200, dep_body),
            (201, inv_body),
            (200, status_body),
        ]);
        let client = Client::new(url).with_api_key("k0123456789abcdef");

        let dep = client.get_deposits_address("shop-1").await.unwrap();
        assert_eq!(dep.address.len(), 128);

        let inv = client
            .create_invoice(CreateInvoice {
                amount_atoms: Some(1500),
                label: Some("shop-1"),
                callback_url: Some("https://merchant.example/cb"),
                confirmations: Some(3),
                ttl_sec: None,
            })
            .await
            .unwrap();
        assert_eq!(inv.id, "inv_deadbeef");
        assert!(!inv.is_paid());
        assert!(inv.view_key.is_some());

        let inv2 = client.get_invoice("inv_deadbeef").await.unwrap();
        assert!(inv2.is_paid());
        assert_eq!(inv2.received_atoms, 1500);
        assert!(inv2.view_key.is_none(), "статус-запрос не должен отдавать ключи");

        let reqs: Vec<String> = rx.try_iter().collect();
        assert!(reqs[0].contains("\"method\":\"get_deposits_address\""));
        assert!(reqs[1].contains("POST /invoice"));
        assert!(reqs[2].contains("GET /invoice/inv_deadbeef"));
    }

    #[tokio::test]
    async fn http_error_surface() {
        let body = serde_json::json!({ "error": { "code": -32004, "message": "инвойс не найден" } })
            .to_string();
        let (url, _rx) = mock_server(vec![(404, body)]);
        let client = Client::new(url);
        let err = client.get_invoice("inv_x").await.expect_err("ожидали 404");
        match err {
            Error::Http { status, .. } => assert_eq!(status, 404),
            other => panic!("ожидали Http, получили {other:?}"),
        }
    }
}