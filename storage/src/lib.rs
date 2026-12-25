//! Хранилище цепочки на redb (SPEC §8).
//!
//! Таблицы:
//! - `blocks`:      block_id → сериализованный блок;
//! - `block_index`: высота → block_id;
//! - `block_height`: block_id → высота — обратный индекс для RPC/explorer;
//! - `txs`:         txid → сериализованная tx;
//! - `utxo`:        (txid, out_idx) → (Output bytes, высота траты | UNSPENT);
//! - `utxo_by_pk`:  one-time public key → (txid, out_idx) — индекс для пометки трат;
//! - `key_images`:  key_image → (txid, in_idx);
//! - `meta`:        голова цепочки (head_id, height, timestamp, difficulty).
//!
//! Применение блока — одна атомарная write-транзакция redb.
//! Валидацию здесь НЕ делаем: это работа consensus; storage только хранит.

pub mod error;

use std::path::Path;

use consensus::block::Block;
use consensus::tx::{Output, Transaction};
use redb::{Database, ReadableTable, ReadableTableMetadata, TableDefinition};

pub use error::{Error, Result};

const BLOCKS: TableDefinition<'static, [u8; 32], Vec<u8>> = TableDefinition::new("blocks");
const BLOCK_INDEX: TableDefinition<'static, u64, [u8; 32]> = TableDefinition::new("block_index");
/// Обратный индекс: block_id → высота (удобно для RPC/explorer).
const BLOCK_HEIGHT: TableDefinition<'static, [u8; 32], u64> = TableDefinition::new("block_height");
const TXS: TableDefinition<'static, [u8; 32], Vec<u8>> = TableDefinition::new("txs");
/// (txid, out_idx) → (41 байт Output, spent_height).
const UTXO: TableDefinition<'static, ([u8; 32], u32), (Vec<u8>, u64)> =
    TableDefinition::new("utxo");
/// one-time public key → (txid, out_idx) — источник UTXO для пометки трат.
const UTXO_BY_PK: TableDefinition<'static, [u8; 32], ([u8; 32], u32)> =
    TableDefinition::new("utxo_by_pk");
/// key_image → (txid, in_idx) — источник key image.
const KEY_IMAGES: TableDefinition<'static, [u8; 32], ([u8; 32], u32)> =
    TableDefinition::new("key_images");
const META: TableDefinition<'static, &str, Vec<u8>> = TableDefinition::new("meta");

const META_HEAD_ID: &str = "head_id";
const META_HEIGHT: &str = "height";
const META_TIMESTAMP: &str = "timestamp";
const META_DIFFICULTY: &str = "difficulty";

/// Значение «не потрачен» в таблице utxo.
pub const UNSPENT: u64 = u64::MAX;

/// Голова цепочки (снимок meta).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HeadInfo {
    pub id: [u8; 32],
    pub height: u64,
    pub timestamp: u64,
    pub difficulty: u64,
}

/// Unspent/spent запись UTXO для чтения.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Utxo {
    pub output: Output,
    /// Высота блока, в котором выход потрачен; None = не потрачен.
    pub spent_at: Option<u64>,
}

/// База данных цепочки.
pub struct Db {
    inner: Database,
}

impl Db {
    /// Открыть (или создать) базу по пути.
    pub fn open(path: impl AsRef<Path>) -> Result<Db> {
        let inner = Database::create(path).map_err(error::db)?;
        // redb не создаёт таблицы автоматически — создаём их в первой write-транзакции.
        let txn = inner.begin_write().map_err(error::db)?;
        txn.open_table(BLOCKS).map_err(error::db)?;
        txn.open_table(BLOCK_INDEX).map_err(error::db)?;
        txn.open_table(BLOCK_HEIGHT).map_err(error::db)?;
        txn.open_table(TXS).map_err(error::db)?;
        txn.open_table(UTXO).map_err(error::db)?;
        txn.open_table(UTXO_BY_PK).map_err(error::db)?;
        txn.open_table(KEY_IMAGES).map_err(error::db)?;
        txn.open_table(META).map_err(error::db)?;
        txn.commit().map_err(|e| Error::Commit(e.to_string()))?;
        Ok(Db { inner })
    }

    /// Голова цепочки; None если база пуста (генезис ещё не применён).
    pub fn head(&self) -> Result<Option<HeadInfo>> {
        let txn = self.inner.begin_read().map_err(error::db)?;
        let meta = txn.open_table(META).map_err(error::db)?;
        read_head(&meta)
    }

    /// Применить блок атомарно: blocks + block_index + txs + utxo + key_images + meta
    /// в одной write-транзакции (SPEC §8). Потраченные инпутами UTXO помечаются
    /// spent в той же транзакции. Валидацию здесь НЕ делаем: это работа consensus.
    pub fn apply_block(&self, block: &Block) -> Result<()> {
        let id = block.block_id();
        let txn = self.inner.begin_write().map_err(error::db)?;
        {
            let mut blocks = txn.open_table(BLOCKS).map_err(error::db)?;
            if blocks.get(&id).map_err(error::db)?.is_some() {
                return Err(Error::AlreadyExists(id));
            }
            let mut block_index = txn.open_table(BLOCK_INDEX).map_err(error::db)?;
            let mut block_height = txn.open_table(BLOCK_HEIGHT).map_err(error::db)?;
            let mut txs_tbl = txn.open_table(TXS).map_err(error::db)?;
            let mut utxo_tbl = txn.open_table(UTXO).map_err(error::db)?;
            let mut pk_tbl = txn.open_table(UTXO_BY_PK).map_err(error::db)?;
            let mut ki_tbl = txn.open_table(KEY_IMAGES).map_err(error::db)?;
            let mut meta = txn.open_table(META).map_err(error::db)?;

            // Высота и связность с головой.
            let height = match meta.get(META_HEAD_ID).map_err(error::db)? {
                Some(head_id) => {
                    let mut head = [0u8; 32];
                    head.copy_from_slice(&head_id.value());
                    if block.header.prev_hash != head {
                        return Err(Error::BadPrevHash);
                    }
                    let h = meta
                        .get(META_HEIGHT)
                        .map_err(error::db)?
                        .expect("meta: height есть при существующей голове");
                    u64::from_le_bytes(h.value().try_into().expect("meta: u64 LE")) + 1
                }
                None => 0,
            };

            // Все tx блока: miner_tx первым (leaf 0), затем обычные.
            let mut all: Vec<&Transaction> = Vec::with_capacity(block.txs.len() + 1);
            all.push(&block.miner_tx);
            all.extend(block.txs.iter());
            for tx in &all {
                let txid = tx.txid();
                txs_tbl.insert(&txid, tx.to_bytes()).map_err(error::db)?;
                for (idx, input) in tx.inputs.iter().enumerate() {
                    if ki_tbl.get(&input.key_image).map_err(error::db)?.is_some() {
                        return Err(Error::DuplicateKeyImage(input.key_image));
                    }
                    ki_tbl.insert(&input.key_image, &(txid, idx as u32)).map_err(error::db)?;
                }
                for (idx, out) in tx.outputs.iter().enumerate() {
                    utxo_tbl
                        .insert(&(txid, idx as u32), &(out.to_bytes(), UNSPENT))
                        .map_err(error::db)?;
                    // Индекс one-time key → UTXO: нужен, чтобы инпуты других tx
                    // могли найти и пометить потраченный выход.
                    pk_tbl
                        .insert(&out.public_key, &(txid, idx as u32))
                        .map_err(error::db)?;
                }
            }

            // Второй проход: помечаем UTXO, потраченные инпутами этого блока.
            // Best-effort: источник не найден (тестовый/пустой блок) — пропускаем;
            // проверка ссылок на существующие UTXO — работа consensus.
            for tx in &all {
                for input in &tx.inputs {
                    // Координаты источника через индекс one-time key.
                    let key: ([u8; 32], u32) =
                        match pk_tbl.get(&input.public_key).map_err(error::db)? {
                            Some(g) => g.value(),
                            None => continue,
                        };
                    // Значение забираем как owned: guard должен умереть до insert.
                    let entry: Option<(Vec<u8>, u64)> =
                        utxo_tbl.get(&key).map_err(error::db)?.map(|g| g.value());
                    if let Some((bytes, spent_at)) = entry {
                        if spent_at == UNSPENT {
                            utxo_tbl
                                .insert(&key, &(bytes, height))
                                .map_err(error::db)?;
                        }
                    }
                }
            }

            blocks.insert(&id, block.to_bytes()).map_err(error::db)?;
            block_index.insert(height, &id).map_err(error::db)?;
            block_height.insert(&id, height).map_err(error::db)?;

            meta.insert(META_HEAD_ID, id.to_vec()).map_err(error::db)?;
            meta.insert(META_HEIGHT, height.to_le_bytes().to_vec()).map_err(error::db)?;
            meta.insert(META_TIMESTAMP, block.header.timestamp.to_le_bytes().to_vec())
                .map_err(error::db)?;
            meta.insert(META_DIFFICULTY, block.header.difficulty.to_le_bytes().to_vec())
                .map_err(error::db)?;
        }
        txn.commit().map_err(|e| Error::Commit(e.to_string()))?;
        Ok(())
    }

    /// Block по id.
    pub fn get_block(&self, id: &[u8; 32]) -> Result<Option<Block>> {
        let txn = self.inner.begin_read().map_err(error::db)?;
        let blocks = txn.open_table(BLOCKS).map_err(error::db)?;
        match blocks.get(id).map_err(error::db)? {
            Some(v) => {
                let block = Block::from_bytes(&v.value()).map_err(|e| Error::Parse(e.to_string()))?;
                Ok(Some(block))
            }
            None => Ok(None),
        }
    }

    /// Block по высоте (через block_index).
    pub fn block_at(&self, height: u64) -> Result<Option<Block>> {
        let txn = self.inner.begin_read().map_err(error::db)?;
        let index = txn.open_table(BLOCK_INDEX).map_err(error::db)?;
        let blocks = txn.open_table(BLOCKS).map_err(error::db)?;
        let Some(id) = index.get(&height).map_err(error::db)? else {
            return Ok(None);
        };
        match blocks.get(id.value()).map_err(error::db)? {
            Some(v) => {
                let block = Block::from_bytes(&v.value()).map_err(|e| Error::Parse(e.to_string()))?;
                Ok(Some(block))
            }
            None => Ok(None),
        }
    }

    /// Высота блока по block_id (обратный индекс); None — блок неизвестен.
    pub fn block_height(&self, id: &[u8; 32]) -> Result<Option<u64>> {
        let txn = self.inner.begin_read().map_err(error::db)?;
        let heights = txn.open_table(BLOCK_HEIGHT).map_err(error::db)?;
        match heights.get(id).map_err(error::db)? {
            Some(v) => Ok(Some(v.value())),
            None => Ok(None),
        }
    }

    /// Tx по txid.
    pub fn get_tx(&self, txid: &[u8; 32]) -> Result<Option<Transaction>> {
        let txn = self.inner.begin_read().map_err(error::db)?;
        let txs = txn.open_table(TXS).map_err(error::db)?;
        match txs.get(txid).map_err(error::db)? {
            Some(v) => {
                let tx = Transaction::from_bytes(&v.value()).map_err(|e| Error::Parse(e.to_string()))?;
                Ok(Some(tx))
            }
            None => Ok(None),
        }
    }

    /// Источник key image: (txid, in_idx), если уже встречался.
    pub fn key_image_origin(&self, ki: &[u8; 32]) -> Result<Option<([u8; 32], u32)>> {
        let txn = self.inner.begin_read().map_err(error::db)?;
        let ki_tbl = txn.open_table(KEY_IMAGES).map_err(error::db)?;
        match ki_tbl.get(ki).map_err(error::db)? {
            Some(v) => Ok(Some(v.value())),
            None => Ok(None),
        }
    }

    /// Потрачен ли key image (двойная трата).
    pub fn is_key_image_spent(&self, ki: &[u8; 32]) -> Result<bool> {
        Ok(self.key_image_origin(ki)?.is_some())
    }

    /// UTXO-запись.
    pub fn get_utxo(&self, txid: &[u8; 32], out_idx: u32) -> Result<Option<Utxo>> {
        let txn = self.inner.begin_read().map_err(error::db)?;
        let utxo_tbl = txn.open_table(UTXO).map_err(error::db)?;
        parse_utxo(utxo_tbl.get(&(*txid, out_idx)).map_err(error::db)?)
    }

    /// Отметить выход потраченным (высота блока-траты).
    pub fn mark_spent(&self, txid: &[u8; 32], out_idx: u32, height: u64) -> Result<()> {
        let txn = self.inner.begin_write().map_err(error::db)?;
        {
            let mut utxo_tbl = txn.open_table(UTXO).map_err(error::db)?;
            let new_value = {
                let existing = utxo_tbl.get(&(*txid, out_idx)).map_err(error::db)?;
                match existing {
                    Some(g) => {
                        let (bytes, _) = g.value();
                        (bytes.clone(), height)
                    }
                    None => return Err(Error::UtxoNotFound(*txid, out_idx)),
                }
            };
            utxo_tbl
                .insert(&(*txid, out_idx), &new_value)
                .map_err(error::db)?;
        }
        txn.commit().map_err(|e| Error::Commit(e.to_string()))?;
        Ok(())
    }

    /// Сколько UTXO сейчас в базе (для отладки/метрики).
    pub fn utxo_count(&self) -> Result<u64> {
        let txn = self.inner.begin_read().map_err(error::db)?;
        let utxo_tbl = txn.open_table(UTXO).map_err(error::db)?;
        Ok(utxo_tbl.len().map_err(error::db)?)
    }
}

fn read_head(meta: &redb::ReadOnlyTable<&'static str, Vec<u8>>) -> Result<Option<HeadInfo>> {
    let Some(id) = meta.get(META_HEAD_ID).map_err(error::db)? else {
        return Ok(None);
    };
    let mut head = [0u8; 32];
    head.copy_from_slice(&id.value());
    Ok(Some(HeadInfo {
        id: head,
        height: meta_u64(meta, META_HEIGHT)?,
        timestamp: meta_u64(meta, META_TIMESTAMP)?,
        difficulty: meta_u64(meta, META_DIFFICULTY)?,
    }))
}

fn meta_u64(meta: &redb::ReadOnlyTable<&'static str, Vec<u8>>, key: &str) -> Result<u64> {
    let v = meta.get(key).map_err(error::db)?.expect("meta: ключ должен быть");
    Ok(u64::from_le_bytes(v.value().try_into().expect("meta: u64 LE")))
}

fn parse_utxo(guard: Option<redb::AccessGuard<'_, (Vec<u8>, u64)>>) -> Result<Option<Utxo>> {
    let Some(v) = guard else { return Ok(None) };
    let (bytes, spent) = v.value();
    let output = Output::from_bytes(&bytes).map_err(|e| Error::Parse(e.to_string()))?;
    Ok(Some(Utxo {
        output,
        spent_at: if spent == UNSPENT { None } else { Some(spent) },
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use consensus::block::BlockHeader;
    use consensus::constants::*;
    use consensus::extra;
    use consensus::tx::Input;

    fn miner_tx(reward: u64) -> Transaction {
        Transaction {
            version: TX_VERSION,
            unlock_time: 0,
            inputs: vec![],
            outputs: vec![Output {
                public_key: [0xEE; 32],
                view_tag: 3,
                amount: reward,
            }],
            fee: 0,
            extra: extra::tlv(extra::TAG_EPHEMERAL_PUBKEY, &[0x11; 32]),
        }
    }

    fn regular_tx(ki: u8, amount: u64) -> Transaction {
        Transaction {
            version: TX_VERSION,
            unlock_time: 0,
            inputs: vec![Input {
                key_image: [ki; 32],
                public_key: [ki.wrapping_add(1); 32],
                amount: amount + 100,
                ring: (0..RING_SIZE).map(|i| [i as u8; 32]).collect(),
                clsag: vec![0xAB; CLSAG_LEN],
            }],
            outputs: vec![Output {
                public_key: [0xAA; 32],
                view_tag: 5,
                amount,
            }],
            fee: 100,
            extra: extra::tlv(extra::TAG_EPHEMERAL_PUBKEY, &[0x22; 32]),
        }
    }

    fn make_block(prev: [u8; 32], timestamp: u64, miner: Transaction, txs: Vec<Transaction>) -> Block {
        let leaves: Vec<[u8; 32]> = std::iter::once(miner.txid())
            .chain(txs.iter().map(|t| t.txid()))
            .collect();
        Block {
            header: BlockHeader {
                version: BLOCK_VERSION,
                prev_hash: prev,
                merkle_root: consensus::merkle::merkle_root(&leaves),
                timestamp,
                difficulty: 1,
                nonce: [0; 8],
            },
            miner_tx: miner,
            txs,
        }
    }

    #[test]
    fn genesis_then_block_roundtrip_and_queries() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("chain.redb");
        let db = Db::open(&path).unwrap();
        assert!(db.head().unwrap().is_none());

        // Генезис: height 0, награда 0.
        let genesis = make_block([0; 32], 1_000, miner_tx(0), vec![]);
        db.apply_block(&genesis).unwrap();

        // Повторное применение — ошибка.
        assert!(matches!(db.apply_block(&genesis), Err(Error::AlreadyExists(_))));

        let head = db.head().unwrap().unwrap();
        assert_eq!(head.id, genesis.block_id());
        assert_eq!(head.height, 0);

        // Не по связке с головой — ошибка.
        let orphan = make_block([0xFF; 32], 1_120, miner_tx(100), vec![]);
        assert!(matches!(db.apply_block(&orphan), Err(Error::BadPrevHash)));

        // Блок 1 с обычной tx.
        let tx = regular_tx(9, 900);
        let b1 = make_block(genesis.block_id(), 1_120, miner_tx(3_600), vec![tx.clone()]);
        db.apply_block(&b1).unwrap();

        let head = db.head().unwrap().unwrap();
        assert_eq!(head.height, 1);
        assert_eq!(head.id, b1.block_id());

        // Чтение блоков.
        let got = db.get_block(&b1.block_id()).unwrap().unwrap();
        assert_eq!(got.block_id(), b1.block_id());
        let at = db.block_at(1).unwrap().unwrap();
        assert_eq!(at.block_id(), b1.block_id());
        assert!(db.block_at(2).unwrap().is_none());

        // Чтение tx и key image.
        let got_tx = db.get_tx(&tx.txid()).unwrap().unwrap();
        assert_eq!(got_tx.txid(), tx.txid());
        assert!(db.is_key_image_spent(&[9; 32]).unwrap());
        assert_eq!(db.key_image_origin(&[9; 32]).unwrap(), Some((tx.txid(), 0)));
        assert!(!db.is_key_image_spent(&[7; 32]).unwrap());

        // UTXO: выход regular tx (idx 0) и выход miner_tx (idx 0).
        let u = db.get_utxo(&tx.txid(), 0).unwrap().unwrap();
        assert_eq!(u.output, tx.outputs[0]);
        assert_eq!(u.spent_at, None);
        assert!(db.get_utxo(&tx.txid(), 1).unwrap().is_none());

        // Дубликат key image во второй tx — отказ.
        let dupe_tx = regular_tx(9, 800);
        let dupe_block = make_block(b1.block_id(), 1_240, miner_tx(100), vec![dupe_tx]);
        assert!(matches!(db.apply_block(&dupe_block), Err(Error::DuplicateKeyImage(_))));

        // mark_spent.
        db.mark_spent(&tx.txid(), 0, 5).unwrap();
        let u = db.get_utxo(&tx.txid(), 0).unwrap().unwrap();
        assert_eq!(u.spent_at, Some(5));
        assert!(matches!(
            db.mark_spent(&[0x42; 32], 0, 5),
            Err(Error::UtxoNotFound(..))
        ));

        // utxo_count: miner генезиса + miner b1 + выход regular tx.
        assert_eq!(db.utxo_count().unwrap(), 3);

        // Переоткрытие — состояние сохраняется.
        drop(db);
        let db2 = Db::open(&path).unwrap();
        let head = db2.head().unwrap().unwrap();
        assert_eq!(head.height, 1);
        assert!(db2.is_key_image_spent(&[9; 32]).unwrap());
    }
}