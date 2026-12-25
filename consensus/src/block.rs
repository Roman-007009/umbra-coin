//! Блок v1 (SPEC §4): header, miner_tx, каноническая сериализация, block_id.

use crypto_core::hash::hash32x2;

use crate::constants::BLOCK_VERSION;
use crate::error::{Error, Result};
use crate::tx::Transaction;

/// Заголовок блока (SPEC §4.1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlockHeader {
    pub version: u8,
    /// hash32x2 заголовка предыдущего блока (genesis → 32 нуля).
    pub prev_hash: [u8; 32],
    /// Меркл-рут txid (miner_tx — лист 0).
    pub merkle_root: [u8; 32],
    /// Unix time, секунды.
    pub timestamp: u64,
    /// Сложность (SPEC §6).
    pub difficulty: u64,
    /// Nonce RandomX (8 байт).
    pub nonce: [u8; 8],
}

impl BlockHeader {
    /// Каноническая сериализация: 1 + 32 + 32 + 8 + 8 + 8 = 89 байт.
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(89);
        out.push(self.version);
        out.extend_from_slice(&self.prev_hash);
        out.extend_from_slice(&self.merkle_root);
        out.extend_from_slice(&self.timestamp.to_le_bytes());
        out.extend_from_slice(&self.difficulty.to_le_bytes());
        out.extend_from_slice(&self.nonce);
        out
    }

    pub fn from_bytes(bytes: &[u8]) -> Result<BlockHeader> {
        if bytes.len() < 89 {
            return Err(Error::Parse("header: слишком короткий"));
        }
        let version = bytes[0];
        if version != BLOCK_VERSION {
            return Err(Error::BadVersion(version));
        }
        let mut prev_hash = [0u8; 32];
        prev_hash.copy_from_slice(&bytes[1..33]);
        let mut merkle_root = [0u8; 32];
        merkle_root.copy_from_slice(&bytes[33..65]);
        let timestamp = u64::from_le_bytes(bytes[65..73].try_into().unwrap());
        let difficulty = u64::from_le_bytes(bytes[73..81].try_into().unwrap());
        let mut nonce = [0u8; 8];
        nonce.copy_from_slice(&bytes[81..89]);
        Ok(BlockHeader { version, prev_hash, merkle_root, timestamp, difficulty, nonce })
    }
}

/// Полный блок (SPEC §4).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Block {
    pub header: BlockHeader,
    /// Первая tx — miner (coinbase), SPEC §4.2.
    pub miner_tx: Transaction,
    pub txs: Vec<Transaction>,
}

impl Block {
    /// block_id = hash32x2(header bytes) (SPEC §4.1).
    pub fn block_id(&self) -> [u8; 32] {
        hash32x2(&self.header.to_bytes())
    }

    /// Все txid в порядке для меркл-дерева: miner_tx + txs.
    pub fn leaf_txids(&self) -> Vec<[u8; 32]> {
        let mut v = vec![self.miner_tx.txid()];
        v.extend(self.txs.iter().map(|t| t.txid()));
        v
    }

    /// Σ комиссий всех tx кроме miner.
    pub fn total_fees(&self) -> u64 {
        self.txs.iter().map(|t| t.fee).try_fold(0u64, |a, f| a.checked_add(f)).unwrap_or(u64::MAX)
    }

    /// Каноническая сериализация: header || miner_tx || count txs || txs.
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = self.header.to_bytes();
        out.extend_from_slice(&self.miner_tx.to_bytes().len().to_le_bytes());
        out.extend_from_slice(&self.miner_tx.to_bytes());
        out.extend_from_slice(&(self.txs.len() as u64).to_le_bytes());
        for t in &self.txs {
            let b = t.to_bytes();
            out.extend_from_slice(&b.len().to_le_bytes());
            out.extend_from_slice(&b);
        }
        out
    }

    pub fn from_bytes(bytes: &[u8]) -> Result<Block> {
        struct R<'a> {
            b: &'a [u8],
            i: usize,
        }
        impl<'a> R<'a> {
            fn tx(&mut self) -> Result<Transaction> {
                if self.i + 8 > self.b.len() {
                    return Err(Error::Parse("block: обрезан tx"));
                }
                let len = u64::from_le_bytes(self.b[self.i..self.i + 8].try_into().unwrap()) as usize;
                self.i += 8;
                if self.i + len > self.b.len() {
                    return Err(Error::Parse("block: обрезан tx body"));
                }
                let t = Transaction::from_bytes(&self.b[self.i..self.i + len])?;
                self.i += len;
                Ok(t)
            }
        }

        if bytes.len() < 89 + 8 {
            return Err(Error::Parse("block: слишком короткий"));
        }
        let header = BlockHeader::from_bytes(&bytes[..89])?;
        let mut r = R { b: bytes, i: 89 };
        let miner_tx = r.tx()?;

        if r.i + 8 > bytes.len() {
            return Err(Error::Parse("block: нет counts txs"));
        }
        let n = u64::from_le_bytes(bytes[r.i..r.i + 8].try_into().unwrap()) as usize;
        r.i += 8;
        let mut txs = Vec::with_capacity(n.min(64));
        for _ in 0..n {
            txs.push(r.tx()?);
        }
        if r.i != bytes.len() {
            return Err(Error::Parse("block: лишние байты в хвосте"));
        }
        Ok(Block { header, miner_tx, txs })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::constants::{CLSAG_LEN, RING_SIZE};
    use crate::extra::{self, TAG_EPHEMERAL_PUBKEY};
    use crate::tx::{Input, Output};

    fn miner_tx() -> Transaction {
        Transaction {
            version: crate::constants::TX_VERSION,
            unlock_time: 0,
            inputs: vec![],
            outputs: vec![Output { public_key: [5; 32], view_tag: 3, amount: 3_500 }],
            fee: 0,
            extra: extra::tlv(TAG_EPHEMERAL_PUBKEY, &[6; 32]),
        }
    }

    fn header() -> BlockHeader {
        BlockHeader {
            version: BLOCK_VERSION,
            prev_hash: [0; 32],
            merkle_root: [0; 32],
            timestamp: 1_700_000_000,
            difficulty: 1,
            nonce: [0; 8],
        }
    }

    #[test]
    fn header_roundtrip_and_size() {
        let h = header();
        assert_eq!(h.to_bytes().len(), 89);
        assert_eq!(BlockHeader::from_bytes(&h.to_bytes()).unwrap(), h);
    }

    #[test]
    fn block_roundtrip() {
        let b = Block { header: header(), miner_tx: miner_tx(), txs: vec![] };
        let bytes = b.to_bytes();
        assert_eq!(Block::from_bytes(&bytes).unwrap(), b);
    }

    #[test]
    fn block_id_deterministic() {
        let b = Block { header: header(), miner_tx: miner_tx(), txs: vec![] };
        assert_eq!(b.block_id(), b.block_id());
    }

    #[test]
    fn leaf_txids_miner_first() {
        let t = Transaction {
            version: crate::constants::TX_VERSION,
            unlock_time: 0,
            inputs: vec![Input {
                key_image: [9; 32],
                public_key: [8; 32],
                amount: 100,
                ring: vec![[7; 32]; RING_SIZE],
                clsag: vec![0; CLSAG_LEN],
            }],
            outputs: vec![Output { public_key: [1; 32], view_tag: 0, amount: 50 }],
            fee: 10,
            extra: extra::tlv(TAG_EPHEMERAL_PUBKEY, &[2; 32]),
        };
        let b = Block { header: header(), miner_tx: miner_tx(), txs: vec![t.clone()] };
        let leaves = b.leaf_txids();
        assert_eq!(leaves[0], b.miner_tx.txid());
        assert_eq!(leaves[1], t.txid());
    }

    #[test]
    fn truncated_block_rejected() {
        let b = Block { header: header(), miner_tx: miner_tx(), txs: vec![] };
        let bytes = b.to_bytes();
        assert!(Block::from_bytes(&bytes[..bytes.len() - 5]).is_err());
    }
}