//! Трекер транзакций, отправленных через шлюз.
//!
//! Прокси запоминает txid из успешных ответов `submit_tx`/`send`, а диспетчер
//! вебхуков при появлении нового блока проверяет, попала ли одна из отслеживаемых
//! транзакций в блок, и при совпадении рассылает событие `tx_confirmed`
//! подписчикам (кастодианам/биржам — для зачёта депозитов).

use std::collections::HashMap;
use std::sync::Mutex;

use serde_json::Value;

/// По умолчанию отслеживаем не более 10 000 txid (вытесняем самые старые).
pub const DEFAULT_CAPACITY: usize = 10_000;

#[derive(Default)]
struct Inner {
    map: HashMap<String, u64>,
    seq: u64,
}

/// txid -> порядковый номер регистрации. При переполнении ёмкости
/// вытесняется самая старая запись.
#[derive(Default)]
pub struct TxTracker {
    inner: Mutex<Inner>,
    capacity: usize,
}

impl TxTracker {
    pub fn new() -> Self {
        TxTracker {
            inner: Mutex::new(Inner::default()),
            capacity: DEFAULT_CAPACITY,
        }
    }

    pub fn with_capacity(capacity: usize) -> Self {
        TxTracker {
            inner: Mutex::new(Inner::default()),
            capacity: capacity.max(1),
        }
    }

    /// Запомнить txid, отправленный через шлюз.
    pub fn record(&self, txid: &str) {
        let mut inner = self.inner.lock().expect("mutex трекера tx");
        inner.seq += 1;
        let seq = inner.seq;
        inner.map.insert(txid.to_string(), seq);
        if inner.map.len() > self.capacity {
            if let Some((oldest, _)) = inner.map.iter().min_by_key(|(_, s)| **s) {
                let oldest = oldest.clone();
                inner.map.remove(&oldest);
            }
        }
    }

    /// Удалить из трекера подтверждённые txid и вернуть их (в переданном порядке).
    pub fn confirm(&self, txids: &[String]) -> Vec<String> {
        let mut inner = self.inner.lock().expect("mutex трекера tx");
        txids
            .iter()
            .filter(|t| inner.map.remove(t.as_str()).is_some())
            .cloned()
            .collect()
    }

    pub fn len(&self) -> usize {
        self.inner.lock().expect("mutex трекера tx").map.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// Извлечь txid из результата `get_block` (`result.txs[].txid`).
pub fn block_txids(result: &Value) -> Vec<String> {
    result
        .get("txs")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|tx| tx.get("txid").and_then(Value::as_str))
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn record_and_confirm() {
        let t = TxTracker::new();
        t.record("aa");
        t.record("bb");
        assert_eq!(t.len(), 2);
        let confirmed = t.confirm(&["bb".to_string(), "cc".to_string()]);
        assert_eq!(confirmed, vec!["bb".to_string()]);
        // Повторное подтверждение ничего не находит.
        assert!(t.confirm(&["bb".to_string()]).is_empty());
        assert_eq!(t.len(), 1);
    }

    #[test]
    fn eviction_removes_oldest() {
        let t = TxTracker::with_capacity(2);
        t.record("a");
        t.record("b");
        t.record("c"); // вытесняет "a"
        assert_eq!(t.len(), 2);
        assert!(t.confirm(&["a".to_string()]).is_empty());
        assert_eq!(t.confirm(&["c".to_string()]), vec!["c".to_string()]);
    }

    #[test]
    fn extract_txids_from_block() {
        let block = json!({
            "height": 7,
            "txs": [
                { "txid": "tx-one" },
                { "txid": "tx-two" },
                { "amount": 5 },
                { "txid": 123 }
            ]
        });
        assert_eq!(block_txids(&block), vec!["tx-one".to_string(), "tx-two".to_string()]);
        // Блок без транзакций и мусор — пустой список.
        assert!(block_txids(&json!({ "height": 1 })).is_empty());
        assert!(block_txids(&json!({ "txs": "not-an-array" })).is_empty());
    }
}