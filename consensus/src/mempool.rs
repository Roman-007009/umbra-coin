//! Mempool — чистый in-memory пул невошедших в цепь транзакций.
//!
//! Хранит tx по txid и индексирует key images (защита от двойных трат до
//! включения блока майнером). Структура намеренно не знает про базу:
//! проверки против UTXO-set'а (is_key_image_spent, валидация входов) делает
//! вызывающая сторона (node/net) перед `insert`.

use std::{collections::HashMap, fmt};

use crate::tx::Transaction;

/// Максимум транзакций в пуле по умолчанию.
pub const DEFAULT_MAX_TXS: usize = 10_000;

/// Короткий hex-ключ для сообщений об ошибках (первые 8 байт).
fn short_hex(bytes: &[u8; 32]) -> String {
    bytes[..8].iter().map(|b| format!("{b:02x}")).collect()
}

/// Ошибки mempool.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MempoolError {
    /// Пул заполнен (лимит max_txs).
    Full { max: usize },
    /// Транзакция уже есть в пуле (тот же txid).
    AlreadyKnown([u8; 32]),
    /// Key image уже занят другой транзакцией в пуле.
    KeyImageKnown([u8; 32]),
}

impl fmt::Display for MempoolError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            MempoolError::Full { max } => write!(f, "mempool полон: лимит {max} транзакций"),
            MempoolError::AlreadyKnown(txid) => {
                write!(f, "транзакция уже в mempool: {}", short_hex(txid))
            }
            MempoolError::KeyImageKnown(ki) => {
                write!(f, "key image уже в mempool: {}", short_hex(ki))
            }
        }
    }
}

impl std::error::Error for MempoolError {}

/// Пул ожидающих транзакций (потоко-безопасность обеспечивает вызывающая
/// сторона, например Arc<Mutex<Mempool>>).
#[derive(Debug, Clone)]
pub struct Mempool {
    txs: HashMap<[u8; 32], Transaction>,
    /// key image -> txid owning its.
    key_images: HashMap<[u8; 32], [u8; 32]>,
    max_txs: usize,
}

impl Mempool {
    /// Пустой пул с лимитом по умолчанию.
    pub fn new() -> Self {
        Self::with_max(DEFAULT_MAX_TXS)
    }

    /// Пустой пул с заданным лимитом.
    pub fn with_max(max_txs: usize) -> Self {
        Self {
            txs: HashMap::new(),
            key_images: HashMap::new(),
            max_txs,
        }
    }

    /// Лимит числа транзакций.
    pub fn max_txs(&self) -> usize {
        self.max_txs
    }

    /// Количество транзакций.
    pub fn len(&self) -> usize {
        self.txs.len()
    }

    /// Пул пуст?
    pub fn is_empty(&self) -> bool {
        self.txs.is_empty()
    }

    /// Положить tx в пул. Ошибки: Full, AlreadyKnown, KeyImageKnown.
    pub fn insert(&mut self, tx: &Transaction) -> Result<(), MempoolError> {
        let txid = tx.txid();
        if self.txs.contains_key(&txid) {
            return Err(MempoolError::AlreadyKnown(txid));
        }
        // Key image не должен конфликтовать ни с одной tx в пуле.
        for input in &tx.inputs {
            if let Some(owner) = self.key_images.get(&input.key_image) {
                if *owner != txid {
                    return Err(MempoolError::KeyImageKnown(input.key_image));
                }
            }
        }
        if self.txs.len() >= self.max_txs {
            return Err(MempoolError::Full { max: self.max_txs });
        }
        for input in &tx.inputs {
            self.key_images.insert(input.key_image, txid);
        }
        self.txs.insert(txid, tx.clone());
        Ok(())
    }

    /// Транзакция по txid.
    pub fn get(&self, txid: &[u8; 32]) -> Option<&Transaction> {
        self.txs.get(txid)
    }

    /// Есть ли tx в пуле.
    pub fn contains(&self, txid: &[u8; 32]) -> bool {
        self.txs.contains_key(txid)
    }

    /// Занят ли key image транзакцией из пула.
    pub fn has_key_image(&self, ki: &[u8; 32]) -> bool {
        self.key_images.contains_key(ki)
    }

    /// Убрать tx по txid; возвращает true, если удалили.
    pub fn remove_txid(&mut self, txid: &[u8; 32]) -> bool {
        match self.txs.remove(txid) {
            Some(tx) => {
                for input in &tx.inputs {
                    // Удаляем запись только если она ведёт на эту tx.
                    if self.key_images.get(&input.key_image) == Some(txid) {
                        self.key_images.remove(&input.key_image);
                    }
                }
                true
            }
            None => false,
        }
    }

    /// Убрать список tx (например, вошедших в применённый блок); возвращает
    /// число реально удалённых.
    pub fn remove_txs(&mut self, txs: &[Transaction]) -> usize {
        txs.iter()
            .filter(|tx| self.remove_txid(&tx.txid()))
            .count()
    }

    /// Копии всех tx пула.
    pub fn all(&self) -> Vec<Transaction> {
        self.txs.values().cloned().collect()
    }

    /// Все txid пула.
    pub fn txids(&self) -> Vec<[u8; 32]> {
        self.txs.keys().copied().collect()
    }
}

impl Default for Mempool {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::constants::{CLSAG_LEN, RING_SIZE, TX_VERSION};
    use crate::extra::{tlv, TAG_EPHEMERAL_PUBKEY};
    use crate::tx::{Input, Output};

    fn tx(key_image: u8, amount: u64) -> Transaction {
        Transaction {
            version: TX_VERSION,
            unlock_time: 0,
            inputs: vec![Input {
                key_image: [key_image; 32],
                public_key: [0; 32],
                amount,
                ring: (0..RING_SIZE).map(|i| [i as u8; 32]).collect(),
                clsag: vec![0; CLSAG_LEN],
            }],
            outputs: vec![Output { public_key: [0xEE; 32], view_tag: 0, amount: amount - 10 }],
            fee: 10,
            extra: tlv(TAG_EPHEMERAL_PUBKEY, &[0; 32]),
        }
    }

    #[test]
    fn insert_and_get() {
        let mut mp = Mempool::new();
        let t = tx(1, 1000);
        let txid = t.txid();
        assert!(mp.is_empty());
        mp.insert(&t).unwrap();
        assert_eq!(mp.len(), 1);
        assert!(mp.contains(&txid));
        assert_eq!(mp.get(&txid).unwrap().txid(), txid);
        assert!(mp.has_key_image(&[1; 32]));
    }

    #[test]
    fn duplicate_txid_rejected() {
        let mut mp = Mempool::new();
        let t = tx(1, 1000);
        mp.insert(&t).unwrap();
        assert_eq!(mp.insert(&t), Err(MempoolError::AlreadyKnown(t.txid())));
        assert_eq!(mp.len(), 1);
    }

    #[test]
    fn conflicting_key_image_rejected() {
        let mut mp = Mempool::new();
        mp.insert(&tx(1, 1000)).unwrap();
        // Другая tx (иной amount → иной txid), но тот же key image.
        let t2 = tx(1, 2000);
        assert_eq!(mp.insert(&t2), Err(MempoolError::KeyImageKnown([1; 32])));
        // Незанятый key image — ок.
        assert!(mp.insert(&tx(2, 1000)).is_ok());
    }

    #[test]
    fn full_pool_rejected() {
        let mut mp = Mempool::with_max(2);
        mp.insert(&tx(1, 1000)).unwrap();
        mp.insert(&tx(2, 2000)).unwrap();
        assert_eq!(mp.insert(&tx(3, 3000)), Err(MempoolError::Full { max: 2 }));
        // Заполненный пул: удаление освобождает место.
        assert!(mp.remove_txid(&tx(1, 1000).txid()));
        assert!(mp.insert(&tx(3, 3000)).is_ok());
    }

    #[test]
    fn remove_txs_clears_both_maps() {
        let mut mp = Mempool::new();
        let a = tx(1, 1000);
        let b = tx(2, 2000);
        mp.insert(&a).unwrap();
        mp.insert(&b).unwrap();
        // Удаление по tx из блока (в т.ч. чужой — не считается).
        let removed = mp.remove_txs(&[a, tx(3, 3000)]);
        assert_eq!(removed, 1);
        assert_eq!(mp.len(), 1);
        assert!(!mp.has_key_image(&[1; 32]));
        assert!(mp.has_key_image(&[2; 32]));
        assert_eq!(mp.txids().len(), 1);
        assert_eq!(mp.all().len(), 1);
    }
}