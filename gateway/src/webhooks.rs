use std::sync::Arc;

use hmac::{Hmac, Mac};
use serde_json::{json, Value};
use sha2::Sha256;

use crate::config::Config;
use crate::txwatch::{self, TxTracker};
use crate::upstream;

type HmacSha256 = Hmac<Sha256>;

/// HMAC-SHA256-подпись тела события (hex).
pub fn sign(secret: &str, body: &[u8]) -> String {
    let mut mac =
        HmacSha256::new_from_slice(secret.as_bytes()).expect("HMAC принимает любой длины ключ");
    mac.update(body);
    mac.finalize()
        .into_bytes()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// Подтвердить подпись (для верификаторов на стороне получателя).
/// Сравнение в постоянном времени — защита от timing-атак.
pub fn verify(secret: &str, body: &[u8], signature_hex: &str) -> bool {
    crate::auth::ct_eq(sign(secret, body).as_bytes(), signature_hex.as_bytes())
}

/// Доставить payload всем подписчикам, у кого `event` есть в списке events.
/// Тело подписывается HMAC-SHA256.
async fn dispatch(cfg: &Config, http: &reqwest::Client, event: &str, payload: &Value) {
    let body = serde_json::to_vec(payload).unwrap_or_default();
    let ts = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    for w in &cfg.webhooks {
        if !w.events.iter().any(|e| e == event) {
            continue;
        }
        let sig = sign(&w.secret, &body);
        match http
            .post(&w.url)
            .header("Content-Type", "application/json")
            .header("X-Obsidian-Event", event)
            .header("X-Obsidian-Timestamp", ts.to_string())
            .header("X-Obsidian-Signature", format!("sha256={sig}"))
            .body(body.clone())
            .send()
            .await
        {
            Ok(r) if r.status().is_success() => {}
            Ok(r) => eprintln!("[webhooks] {} ответил {}", w.url, r.status()),
            Err(e) => eprintln!("[webhooks] доставка на {} не удалась: {e}", w.url),
        }
    }
}

/// Фоновый диспетчер: опрашивает высоту головы ноды и рассылает подписчикам
/// вебхуков (HMAC-подпись в заголовке `X-Obsidian-Signature`) события:
/// - `new_block` — каждый новый блок;
/// - `tx_confirmed` — транзакция, отправленная через шлюз (`submit_tx`/`send`),
///   попала в блок; трекер `tracker` хранит txid, ждущие подтверждения.
pub async fn run(cfg: Config, http: reqwest::Client, tracker: Arc<TxTracker>) {
    let poll = std::time::Duration::from_secs(cfg.webhook_poll_sec.max(1));
    let mut last_height: Option<u64> = None;
    loop {
        tokio::time::sleep(poll).await;
        let info = match upstream::call(&http, &cfg.upstream, "get_info", json!([])).await {
            Ok(v) => v,
            Err(e) => {
                eprintln!("[webhooks] ошибка ноды: {e}");
                continue;
            }
        };
        // Нода может быть без блоков: head == null.
        let Some(h) = info
            .pointer("/result/head/height")
            .and_then(Value::as_u64)
        else {
            continue;
        };
        let prev = match last_height.replace(h) {
            Some(p) => p,
            None => continue, // первый опрос — только запоминаем высоту
        };
        if h <= prev {
            continue;
        }
        for height_new in (prev + 1)..=h {
            let blk = match upstream::call(
                &http,
                &cfg.upstream,
                "get_block",
                json!({ "height": height_new }),
            )
            .await
            {
                Ok(v) => v,
                Err(e) => {
                    eprintln!("[webhooks] не удалось получить блок {height_new}: {e}");
                    continue;
                }
            };
            let result = blk.get("result").cloned().unwrap_or(Value::Null);
            dispatch(
                &cfg,
                &http,
                "new_block",
                &json!({
                    "event": "new_block",
                    "height": height_new,
                    "block": result.clone(),
                }),
            )
            .await;
            // tx_confirmed: если в блоке оказалась транзакция, отправленная
            // через шлюз (её txid записал прокси в трекер).
            let txids = txwatch::block_txids(&result);
            if !txids.is_empty() {
                let confirmations = h.saturating_sub(height_new) + 1;
                for txid in tracker.confirm(&txids) {
                    dispatch(
                        &cfg,
                        &http,
                        "tx_confirmed",
                        &json!({
                            "event": "tx_confirmed",
                            "txid": txid,
                            "height": height_new,
                            "confirmations": confirmations,
                        }),
                    )
                    .await;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hmac_rfc4231_case1() {
        // Тестовый вектор из RFC 4231 (key = 0x0b * 20, data = "Hi There").
        let key: String = (0..20).map(|_| '\u{000b}').collect();
        let sig = sign(&key, b"Hi There");
        assert_eq!(
            sig,
            "b0344c61d8db38535ca8afceaf0bf12b881dc200c9833da726e9376c2e32cff7"
        );
    }

    #[test]
    fn verify_roundtrip() {
        let s = sign("topsecret-secret", b"{\"a\":1}");
        assert!(verify("topsecret-secret", b"{\"a\":1}", &s));
        assert!(!verify("wrong-secret", b"{\"a\":1}", &s));
        assert!(!verify("topsecret-secret", b"{\"a\":2}", &s));
    }
}