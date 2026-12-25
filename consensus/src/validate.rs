//! Правила валидации (SPEC §7). Структурные проверки — здесь; проверка
//! подписей CLSAG подключается в Fase 3 (cryptographic verify в wallet/crypto).

use std::collections::HashSet;

use crate::block::{Block, BlockHeader};
use crate::constants::*;
use crate::emission;
use crate::error::{Error, Result};
use crate::extra;
use crate::merkle::merkle_root;
use crate::pow;
use crate::tx::{check_balance, check_ring_canonical, Transaction};

/// Структурная валидация обычной tx (SPEC §7.1, без ключей/прошивки):
/// версия, непустые inputs/outputs, кольца, extra с R, баланс, дубли KI.
pub fn validate_tx(tx: &Transaction, height: u64, now: u64) -> Result<()> {
    if tx.version != TX_VERSION {
        return Err(Error::BadVersion(tx.version));
    }
    if tx.inputs.is_empty() || tx.outputs.is_empty() {
        return Err(Error::EmptyInputsOutputs);
    }
    if tx.unlock_time != 0 && tx.unlock_time <= height && tx.unlock_time > now {
        // unlock_time: если это высота — уже прошла; если время — не в будущем.
        // Простое правило v1: unlock_time ≤ max(height, now) либо 0.
        if tx.unlock_time > height.max(now) {
            return Err(Error::FutureTimestamp(tx.unlock_time - now));
        }
    }
    let mut seen_ki: HashSet<&[u8; 32]> = HashSet::new();
    for i in &tx.inputs {
        if i.ring.len() != RING_SIZE {
            return Err(Error::BadRingSize(i.ring.len(), RING_SIZE));
        }
        check_ring_canonical(&i.ring)?;
        if i.clsag.len() != CLSAG_LEN {
            return Err(Error::BadClsagLen(i.clsag.len(), CLSAG_LEN));
        }
        if !seen_ki.insert(&i.key_image) {
            return Err(Error::DuplicateKeyImage);
        }
    }
    if !extra::has_ephemeral_pubkey(&tx.extra)? {
        return Err(Error::MissingEphemeralKey);
    }
    check_balance(tx)
}

/// Валидация miner_tx (SPEC §7.2): нет inputs, ровно одна группа выходов,
/// сумма = emission(height) + Σfees остальных tx (height 0 → 0).
pub fn validate_miner_tx(tx: &Transaction, height: u64, total_fees: u64) -> Result<()> {
    if tx.version != TX_VERSION {
        return Err(Error::BadVersion(tx.version));
    }
    if !tx.inputs.is_empty() {
        return Err(Error::BadMinerTx);
    }
    if tx.outputs.is_empty() {
        return Err(Error::EmptyInputsOutputs);
    }
    if !extra::has_ephemeral_pubkey(&tx.extra)? {
        return Err(Error::MissingEphemeralKey);
    }
    let expected = emission::block_reward(height, total_fees);
    let sum = tx.outputs.iter().map(|o| o.amount).try_fold(0u64, |a, b| a.checked_add(b));
    match sum {
        Some(s) if s == expected => Ok(()),
        _ => Err(Error::BadMinerReward(sum.unwrap_or(u64::MAX), expected)),
    }
}

/// Контекст для валидации блока (из состояния цепи).
pub struct BlockContext<'a> {
    pub height: u64,
    /// block_id головы, к которой цепляется новый блок.
    pub head_id: &'a [u8; 32],
    /// Unix time головы (для проверки будущего).
    pub head_time: u64,
    /// Теперь (для unlock_time).
    pub now: u64,
    /// Known key images вне блока (для double-spend).
    /// Пока storage не подключён — вызывающий передаёт пустой набор.
    pub known_key_images: &'a HashSet<[u8; 32]>,
}

/// Полная валидация блока без PoW-хэша long_hash (он приходит от PoW-модуля).
pub fn validate_block(block: &Block, ctx: &BlockContext) -> Result<()> {
    // 1. Версия.
    if block.header.version != BLOCK_VERSION {
        return Err(Error::BadVersion(block.header.version));
    }
    // 2. prev_hash == голова.
    if &block.header.prev_hash != ctx.head_id {
        return Err(Error::BadPrevHash);
    }
    // 3. Timestamp не в будущем.
    if block.header.timestamp > ctx.head_time.saturating_add(MAX_FUTURE_TIME_SEC) {
        return Err(Error::FutureTimestamp(
            block.header.timestamp.saturating_sub(ctx.head_time),
        ));
    }
    // 4. Лимиты.
    if block.txs.len() > MAX_BLOCK_TXS {
        return Err(Error::BlockLimitExceeded);
    }
    if block.to_bytes().len() > MAX_BLOCK_BYTES {
        return Err(Error::BlockLimitExceeded);
    }
    // 5. Меркл-рут.
    let leaves = block.leaf_txids();
    if merkle_root(&leaves) != block.header.merkle_root {
        return Err(Error::BadMerkleRoot);
    }
    // 6. miner_tx: награда.
    validate_miner_tx(&block.miner_tx, ctx.height, block.total_fees())?;
    // 7. Все tx: структура + баланс; нет пересечений txid и key images.
    let mut seen_txid: HashSet<[u8; 32]> = HashSet::new();
    let mut seen_ki: HashSet<[u8; 32]> = HashSet::new();
    let mut all = vec![&block.miner_tx];
    all.extend(block.txs.iter());
    for (idx, tx) in all.iter().enumerate() {
        if idx > 0 {
            validate_tx(tx, ctx.height, ctx.now)?;
        } else if !tx.inputs.is_empty() {
            return Err(Error::BadMinerTx);
        }
        let txid = tx.txid();
        if !seen_txid.insert(txid) {
            return Err(Error::Parse("дубль txid в блоке"));
        }
        for i in &tx.inputs {
            if ctx.known_key_images.contains(&i.key_image) || !seen_ki.insert(i.key_image) {
                return Err(Error::DuplicateKeyImage);
            }
        }
    }
    Ok(())
}

/// Проверка PoW по long_hash (32 байта) и сложности заголовка.
pub fn check_pow(header: &BlockHeader, long_hash: &[u8; 32]) -> Result<()> {
    let target = pow::target_from_difficulty(header.difficulty).ok_or(Error::BadPow)?;
    if pow::check_pow(long_hash, &target) {
        Ok(())
    } else {
        Err(Error::BadPow)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::block::BlockHeader;
    use crate::constants::{BLOCK_VERSION, CLSAG_LEN, RING_SIZE, TX_VERSION};
    use crate::extra::{self, TAG_EPHEMERAL_PUBKEY};
    use crate::tx::{Input, Output};

    fn ring() -> Vec<[u8; 32]> {
        (0..RING_SIZE).map(|i| [i as u8; 32]).collect()
    }

    fn good_tx() -> Transaction {
        Transaction {
            version: TX_VERSION,
            unlock_time: 0,
            inputs: vec![Input {
                key_image: [9; 32],
                public_key: [8; 32],
                amount: 1_000,
                ring: ring(),
                clsag: vec![0; CLSAG_LEN],
            }],
            outputs: vec![Output { public_key: [1; 32], view_tag: 0, amount: 900 }],
            fee: 100,
            extra: extra::tlv(TAG_EPHEMERAL_PUBKEY, &[2; 32]),
        }
    }

    fn miner_tx(reward: u64) -> Transaction {
        Transaction {
            version: TX_VERSION,
            unlock_time: 0,
            inputs: vec![],
            outputs: vec![Output { public_key: [5; 32], view_tag: 3, amount: reward }],
            fee: 0,
            extra: extra::tlv(TAG_EPHEMERAL_PUBKEY, &[6; 32]),
        }
    }

    fn test_block(_height: u64, reward: u64, txs: Vec<Transaction>) -> Block {
        let miner = miner_tx(reward);
        let leaves: Vec<[u8; 32]> = std::iter::once(miner.txid())
            .chain(txs.iter().map(|t| t.txid()))
            .collect();
        Block {
            header: BlockHeader {
                version: BLOCK_VERSION,
                prev_hash: [0; 32],
                merkle_root: merkle_root(&leaves),
                timestamp: 1_700_000_000,
                difficulty: 1,
                nonce: [0; 8],
            },
            miner_tx: miner,
            txs,
        }
    }

    fn ctx<'a>(head_id: &'a [u8; 32], ki: &'a HashSet<[u8; 32]>) -> BlockContext<'a> {
        BlockContext {
            height: 1,
            head_id,
            head_time: 1_699_999_990,
            now: 1_700_000_000,
            known_key_images: ki,
        }
    }

    #[test]
    fn valid_tx_passes() {
        assert!(validate_tx(&good_tx(), 10, 1_700_000_000).is_ok());
    }

    #[test]
    fn tx_without_r_rejected() {
        let mut tx = good_tx();
        tx.extra = vec![];
        assert!(matches!(validate_tx(&tx, 10, 0), Err(Error::MissingEphemeralKey)));
    }

    #[test]
    fn tx_balance_violation_rejected() {
        let mut tx = good_tx();
        tx.fee = 0; // 1000 != 900 + 0
        assert!(matches!(validate_tx(&tx, 10, 0), Err(Error::BadBalance { .. })));
    }

    #[test]
    fn duplicate_key_image_within_tx_rejected() {
        let mut tx = good_tx();
        tx.inputs.push(Input {
            key_image: [9; 32], // дубль
            public_key: [8; 32],
            amount: 1_000,
            ring: ring(),
            clsag: vec![0; CLSAG_LEN],
        });
        // Баланс тоже сломается, но KI-дубль ловится раньше.
        assert!(validate_tx(&tx, 10, 0).is_err());
    }

    #[test]
    fn block_wrong_merkle_rejected() {
        let head = [0u8; 32];
        let ki = HashSet::new();
        let b = test_block(1, 3_600, vec![good_tx()]);
        let mut b2 = b.clone();
        b2.header.merkle_root = [0xFF; 32];
        assert!(matches!(validate_block(&b2, &ctx(&head, &ki)), Err(Error::BadMerkleRoot)));
    }

    #[test]
    fn block_wrong_reward_rejected() {
        let head = [0u8; 32];
        let ki = HashSet::new();
        let b = test_block(1, 3_599, vec![good_tx()]); // на 1 атом меньше
        assert!(matches!(validate_block(&b, &ctx(&head, &ki)), Err(Error::BadMinerReward(..))));
    }

    #[test]
    fn block_prev_hash_mismatch_rejected() {
        let head = [1u8; 32];
        let ki = HashSet::new();
        let b = test_block(1, 3_600, vec![good_tx()]);
        assert!(matches!(validate_block(&b, &ctx(&head, &ki)), Err(Error::BadPrevHash)));
    }

    #[test]
    fn block_future_timestamp_rejected() {
        let head = [0u8; 32];
        let ki = HashSet::new();
        let mut b = test_block(1, 3_600, vec![good_tx()]);
        b.header.timestamp = 1_699_999_990 + MAX_FUTURE_TIME_SEC + 1;
        // Меркл не зависит от timestamp, prev_hash валиден → ловим future.
        assert!(matches!(
            validate_block(&b, &ctx(&head, &ki)),
            Err(Error::FutureTimestamp(_))
        ));
    }

    #[test]
    fn valid_block_passes_and_pow_check_works() {
        let head = [0u8; 32];
        let ki = HashSet::new();
        let b = test_block(1, 3_600, vec![good_tx()]);
        assert!(validate_block(&b, &ctx(&head, &ki)).is_ok());
        // difficulty=1 → target max → любой hash проходит.
        assert!(check_pow(&b.header, &[0xFF; 32]).is_ok());
        let mut h = b.header.clone();
        h.difficulty = 1u64 << 40;
        assert!(check_pow(&h, &[0xFF; 32]).is_err());
        assert!(check_pow(&h, &[0u8; 32]).is_ok());
    }

    /// Регресс (Этап 4, безопасность): две разные tx в одном блоке с одним
    /// key image — классическая двойная трата до включения в цепь.
    #[test]
    fn block_double_spend_within_block_rejected() {
        let mut tx2 = good_tx();
        tx2.outputs[0].public_key = [3; 32]; // другой txid, тот же key image
        let head = [0u8; 32];
        let ki = HashSet::new();
        let b = test_block(1, 3_700, vec![good_tx(), tx2]);
        assert!(matches!(
            validate_block(&b, &ctx(&head, &ki)),
            Err(Error::DuplicateKeyImage)
        ));
    }

    /// Регресс (Этап 4, безопасность): key image уже уздан в цепи —
    /// двойная трата против состояния chain'а (known_key_images из storage).
    #[test]
    fn block_double_spend_known_key_image_rejected() {
        let head = [0u8; 32];
        let mut ki = HashSet::new();
        ki.insert([9; 32]);
        let b = test_block(1, 3_600, vec![good_tx()]);
        assert!(matches!(
            validate_block(&b, &ctx(&head, &ki)),
            Err(Error::DuplicateKeyImage)
        ));
    }
}