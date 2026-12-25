//! Майнинг: упаковка блока из mempool + miner_tx с наградой + поиск PoW.
//!
//! Пайплайн `mine_block`:
//! 1. Голова цепи → высота нового блока.
//! 2. Отбор tx из mempool: пропускаем уже узданные key images, дубли,
//!    невалидные tx; лимиты MAX_BLOCK_TXS / MAX_BLOCK_BYTES.
//! 3. miner_tx: один выход на адрес получателя награды (stealth-адрес
//!    view||spend → одноразовый P + view_tag + настоящий r·G в extra),
//!    сумма = emission(height) + Σfees (height 0 → 0).
//! 4. Заголовок: prev_hash = голова, difficulty = EWMA-пересчёт по интервалам
//!    последних блоков (окно EWMA_WINDOW), timestamp = max(now, время головы).
//! 5. Перебор nonce: hash32x2(header) ≤ target(difficulty).
//! 6. Самопроверка собранного блока через consensus::validate.

use std::collections::HashSet;
use std::fmt;

use consensus::block::{Block, BlockHeader};
use consensus::constants::{
    BLOCK_TIME, BLOCK_VERSION, EWMA_WINDOW, MAX_BLOCK_BYTES, MAX_BLOCK_TXS, TX_VERSION,
};
use consensus::difficulty;
use consensus::emission;
use consensus::extra::{self, TAG_EPHEMERAL_PUBKEY};
use consensus::merkle::merkle_root;
use consensus::mempool::Mempool;
use consensus::pow;
use consensus::tx::{Output, Transaction};
use consensus::validate::{self, BlockContext};
use crypto_core::hash::hash32x2;
use crypto_core::stealth::{create_stealth, PublicAddress};
use rand::rngs::OsRng;
use storage::Db;

/// Максимум попыток PoW на один блок (при difficulty=1 проходит сразу).
const MAX_NONCE_ATTEMPTS: u64 = 10_000_000;

/// Ошибка майнинга (человекочитаемое сообщение для RPC).
#[derive(Debug)]
pub struct MineError(pub String);

impl fmt::Display for MineError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for MineError {}

/// Получатель награды за блок.
#[derive(Debug, Clone, Copy)]
pub enum RewardTarget {
    /// Raw spend-pubkey (32 байта): выход = ключ как есть, TLV-заглушка.
    /// Легаси-ветка для тестов/совместимости; кошелёк такой выход
    /// через scan не найдёт.
    Raw([u8; 32]),
    /// Stealth-адрес (view||spend): miner_tx строит настоящий одноразовый
    /// адрес — выход видит скан кошелька (scan_account).
    Stealth(PublicAddress),
}

/// Результат майнинга: блок + какие tx из mempool в него упакованы.
#[derive(Debug)]
pub struct MinedBlock {
    pub block: Block,
    pub packed_txs: Vec<Transaction>,
    pub total_fees: u64,
}

fn err<T>(msg: impl Into<String>) -> std::result::Result<T, MineError> {
    Err(MineError(msg.into()))
}

/// Собрать и просчитать PoW для блока; возвращает готовый Block.
fn solve_pow(mut header: BlockHeader) -> std::result::Result<BlockHeader, MineError> {
    let target = pow::target_from_difficulty(header.difficulty)
        .ok_or_else(|| MineError(format!("некорректная сложность {}", header.difficulty)))?;
    for nonce in 0..MAX_NONCE_ATTEMPTS {
        header.nonce = nonce.to_le_bytes();
        let long_hash = hash32x2(&header.to_bytes());
        if pow::check_pow(&long_hash, &target) {
            return Ok(header);
        }
    }
    err(format!(
        "PoW не найден за {} попыток (diff={})",
        MAX_NONCE_ATTEMPTS, header.difficulty
    ))
}

/// Отбор tx из mempool для упаковки в блок.
/// Пропускаем: узданные key images, дубли KI внутри отбора, невалидные tx.
fn select_txs(
    db: &Db,
    mempool: &Mempool,
    height: u64,
    now: u64,
    base_size: usize,
) -> (Vec<Transaction>, usize) {
    let mut selected = Vec::new();
    let mut used_ki: HashSet<[u8; 32]> = HashSet::new();
    let mut size = base_size;
    for tx in mempool.all() {
        if selected.len() >= MAX_BLOCK_TXS {
            break;
        }
        // Key image уже уздан в цепи — tx невалидна, пропускаем.
        let spent = tx
            .inputs
            .iter()
            .any(|i| db.is_key_image_spent(&i.key_image).unwrap_or(true));
        if spent {
            continue;
        }
        // Дубль key image внутри отбора.
        if tx.inputs.iter().any(|i| !used_ki.insert(i.key_image)) {
            continue;
        }
        // Структурная валидация на будущую высоту.
        if validate::validate_tx(&tx, height, now).is_err() {
            continue;
        }
        let tx_size = 4 + tx.to_bytes().len(); // длина + тело (как в сериализации блока)
        if size + tx_size > MAX_BLOCK_BYTES {
            break;
        }
        size += tx_size;
        selected.push(tx);
    }
    (selected, size)
}

/// Собрать miner_tx для raw-ключа: один выход на `recipient`, сумма = amount.
/// TLV ephemeral — заглушка [0;32] (как в genesis): валидация требует только
/// наличия тега; кошелёк такой выход через scan не увидит (нет общего секрета).
fn build_miner_tx(recipient: [u8; 32], amount: u64) -> Transaction {
    Transaction {
        version: TX_VERSION,
        unlock_time: 0,
        inputs: Vec::new(),
        outputs: vec![Output {
            public_key: recipient,
            view_tag: 0,
            amount,
        }],
        fee: 0,
        extra: extra::tlv(TAG_EPHEMERAL_PUBKEY, &[0u8; 32]),
    }
}

/// Собрать miner_tx на stealth-адрес: настоящий одноразовый выход
/// P = Hs(r·A)·G + B, view_tag = first8(Hs(r·A)), в extra — r·G.
/// Такой выход находит scan_account тем же приватным адресом.
fn build_miner_tx_stealth(addr: &PublicAddress, amount: u64) -> std::result::Result<Transaction, MineError> {
    let out = create_stealth(addr, &mut OsRng)
        .ok_or_else(|| MineError("некорректный stealth-адрес: точка вне кривой".to_string()))?;
    Ok(Transaction {
        version: TX_VERSION,
        unlock_time: 0,
        inputs: Vec::new(),
        outputs: vec![Output {
            public_key: out.stealth_public,
            view_tag: out.view_tag,
            amount,
        }],
        fee: 0,
        extra: extra::tlv(TAG_EPHEMERAL_PUBKEY, &out.r_public),
    })
}

/// Числитель EWMA интервалов по «окну» последних блоков (SPEC §6.2).
///
/// Хранится как сумма за окно (ewma * EWMA_WINDOW, целые): берём фактические
/// интервалы последних min(высота, EWMA_WINDOW) блоков, а «недополученные»
/// слоты окна считаем равными BLOCK_TIME (состояние до начала майнинга).
/// Состояние в БД не копим — считаем по истории на каждом майне.
fn ewma_num_for(db: &Db, head_height: u64) -> u64 {
    let n = head_height.min(EWMA_WINDOW);
    if n == 0 {
        return difficulty::ewma_initial();
    }
    let mut sum = 0u64;
    for h in (head_height - n + 1)..=head_height {
        if let (Ok(Some(b)), Ok(Some(prev))) = (db.block_at(h), db.block_at(h - 1)) {
            sum += b.header.timestamp.saturating_sub(prev.header.timestamp);
        }
    }
    sum.saturating_add(BLOCK_TIME * (EWMA_WINDOW - n))
}

/// Utama: упаковать следующий блок из mempool и найти PoW.
///
/// `target` — получатель награды: stealth-адрес (рекомендуется, выход
/// видит скан кошелька) или raw spend-pubkey (легаси).
/// Блок ещё НЕ применён к цепи — это делает вызывающий (apply_block +
/// remove_txs из mempool + broadcast).
pub fn mine_block(
    db: &Db,
    mempool: &Mempool,
    target: RewardTarget,
    now: u64,
) -> std::result::Result<MinedBlock, MineError> {
    let head = db
        .head()
        .map_err(|e| MineError(format!("head: {e}")))?
        .ok_or_else(|| MineError("цепь пуста: сначала genesis".to_string()))?;
    let height = head.height + 1;
    // Timestamp не старше головы и не в будущем относительно неё.
    let ts = now.max(head.timestamp);
    // Сложность следующего блока: EWMA-пересчёт (clamp ×0.5/×2 от головы).
    let difficulty = difficulty::next_difficulty(head.difficulty, ewma_num_for(db, head.height));

    // 1. Отбор tx из mempool.
    let header_size = BlockHeader {
        version: BLOCK_VERSION,
        prev_hash: [0; 32],
        merkle_root: [0; 32],
        timestamp: 0,
        difficulty: 0,
        nonce: [0; 8],
    }
    .to_bytes()
    .len();
    let (packed, _) = select_txs(db, mempool, height, ts, header_size);

    // 2. Награда: emission(height) + Σfees упакованных tx.
    let total_fees = packed.iter().try_fold(0u64, |a, t| a.checked_add(t.fee))
        .ok_or_else(|| MineError("переполнение суммы комиссий".to_string()))?;
    let reward = emission::block_reward(height, total_fees);

    // 3. miner_tx учитывает свой размер при проверке лимита блока.
    let miner_tx = match target {
        RewardTarget::Raw(pk) => build_miner_tx(pk, reward),
        RewardTarget::Stealth(addr) => build_miner_tx_stealth(&addr, reward)?,
    };
    let mut block = Block {
        header: BlockHeader {
            version: BLOCK_VERSION,
            prev_hash: [0; 32],
            merkle_root: [0; 32],
            timestamp: ts,
            difficulty,
            nonce: [0; 8],
        },
        miner_tx: miner_tx.clone(),
        txs: packed.clone(),
    };
    let total_size = block.to_bytes().len();
    if total_size > MAX_BLOCK_BYTES {
        return err(format!("блок {} байт превышает лимит {}", total_size, MAX_BLOCK_BYTES));
    }

    // 4. Меркл-рут и заголовок.
    block.header.prev_hash = head.id;
    block.header.merkle_root = merkle_root(&block.leaf_txids());

    // 5. PoW.
    block.header = solve_pow(block.header)?;

    // 6. Самопроверка consensus-валидатором (защита от багов упаковки).
    let known_ki = HashSet::new();
    let ctx = BlockContext {
        height,
        head_id: &head.id,
        head_time: head.timestamp,
        now: ts,
        known_key_images: &known_ki,
    };
    validate::validate_block(&block, &ctx)
        .map_err(|e| MineError(format!("внутренняя валидация блока: {e}")))?;
    let long_hash = hash32x2(&block.header.to_bytes());
    validate::check_pow(&block.header, &long_hash)
        .map_err(|e| MineError(format!("внутренняя проверка PoW: {e}")))?;

    Ok(MinedBlock {
        block,
        packed_txs: packed,
        total_fees,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use consensus::constants::{CLSAG_LEN, GENESIS_DIFFICULTY, GENESIS_TIMESTAMP, RING_SIZE};
    use consensus::tx::Input;

    fn miner_tx_zero() -> Transaction {
        Transaction {
            version: TX_VERSION,
            unlock_time: 0,
            inputs: Vec::new(),
            outputs: vec![Output { public_key: [0xEE; 32], view_tag: 0, amount: 0 }],
            fee: 0,
            extra: extra::tlv(TAG_EPHEMERAL_PUBKEY, &[0; 32]),
        }
    }

    fn genesis_block() -> Block {
        let miner = miner_tx_zero();
        Block {
            header: BlockHeader {
                version: BLOCK_VERSION,
                prev_hash: [0; 32],
                merkle_root: merkle_root(&[miner.txid()]),
                timestamp: GENESIS_TIMESTAMP,
                difficulty: GENESIS_DIFFICULTY,
                nonce: [0; 8],
            },
            miner_tx: miner,
            txs: vec![],
        }
    }

    /// Структурно валидная tx (подписи не проверяются до Fase 3).
    fn good_tx(ki: u8) -> Transaction {
        Transaction {
            version: TX_VERSION,
            unlock_time: 0,
            inputs: vec![Input {
                key_image: [ki; 32],
                public_key: [8; 32],
                amount: 1_000,
                ring: (0..RING_SIZE).map(|i| [i as u8; 32]).collect(),
                clsag: vec![0; CLSAG_LEN],
            }],
            outputs: vec![Output { public_key: [1; 32], view_tag: 0, amount: 900 }],
            fee: 100,
            extra: extra::tlv(TAG_EPHEMERAL_PUBKEY, &[2; 32]),
        }
    }

    fn open_db(dir: &tempfile::TempDir) -> Db {
        Db::open(dir.path().join("miner.redb")).unwrap()
    }

    fn apply_genesis(db: &Db) {
        let g = genesis_block();
        db.apply_block(&g).unwrap();
    }

    #[test]
    fn mine_empty_block_on_genesis() {
        let dir = tempfile::tempdir().unwrap();
        let db = open_db(&dir);
        apply_genesis(&db);
        let mp = Mempool::new();

        let res = mine_block(&db, &mp, RewardTarget::Raw([0xAA; 32]), GENESIS_TIMESTAMP + 60).unwrap();
        assert_eq!(res.block.header.prev_hash, db.head().unwrap().unwrap().id);
        // Награда высоты 1 = INITIAL_REWARD (3500 ат.), комиссий нет.
        assert_eq!(res.block.miner_tx.outputs[0].amount, 3_500);
        assert_eq!(res.block.miner_tx.outputs[0].public_key, [0xAA; 32]);
        assert!(res.packed_txs.is_empty());
        assert_eq!(res.total_fees, 0);

        // Блок проходит консенсус-валидацию и применяется.
        db.apply_block(&res.block).unwrap();
        assert_eq!(db.head().unwrap().unwrap().height, 1);
    }

    #[test]
    fn mine_packs_tx_from_mempool() {
        let dir = tempfile::tempdir().unwrap();
        let db = open_db(&dir);
        apply_genesis(&db);
        let mut mp = Mempool::new();
        let tx = good_tx(9);
        mp.insert(&tx).unwrap();

        let res = mine_block(&db, &mp, RewardTarget::Raw([0xBB; 32]), GENESIS_TIMESTAMP + 60).unwrap();
        assert_eq!(res.packed_txs.len(), 1);
        assert_eq!(res.block.txs.len(), 1);
        assert_eq!(res.total_fees, 100);
        // Награда = emission + fees.
        assert_eq!(res.block.miner_tx.outputs[0].amount, 3_500 + 100);

        // Упакованные tx удаляются из mempool, блок применяется.
        assert_eq!(mp.remove_txs(&res.packed_txs), 1);
        assert!(mp.all().is_empty());
        db.apply_block(&res.block).unwrap();
    }

    #[test]
    fn mine_skips_spent_key_image() {
        let dir = tempfile::tempdir().unwrap();
        let db = open_db(&dir);
        apply_genesis(&db);

        // Блок 1: tx, тратящая key image [7;32] (кладём её в UTXO-логику через apply_block).
        let spender = good_tx(7);
        let head = db.head().unwrap().unwrap();
        let miner = miner_tx_zero();
        let block1 = Block {
            header: BlockHeader {
                version: BLOCK_VERSION,
                prev_hash: head.id,
                merkle_root: merkle_root(&[miner.txid(), spender.txid()]),
                timestamp: head.timestamp + 60,
                difficulty: GENESIS_DIFFICULTY,
                nonce: [0; 8],
            },
            miner_tx: miner,
            txs: vec![spender.clone()],
        };
        db.apply_block(&block1).unwrap();

        // В mempool tx с тем же key image — должна быть пропущена.
        let mut mp = Mempool::new();
        mp.insert(&good_tx(7)).unwrap();
        // И валидная tx с другим KI — должна попасть в блок.
        mp.insert(&good_tx(11)).unwrap();

        let res = mine_block(&db, &mp, RewardTarget::Raw([0xCC; 32]), GENESIS_TIMESTAMP + 120).unwrap();
        assert_eq!(res.packed_txs.len(), 1);
        assert_eq!(res.packed_txs[0].inputs[0].key_image, [11; 32]);
    }

    #[test]
    fn mine_fails_on_empty_chain() {
        let dir = tempfile::tempdir().unwrap();
        let db = open_db(&dir);
        let mp = Mempool::new();
        let e = mine_block(&db, &mp, RewardTarget::Raw([0; 32]), GENESIS_TIMESTAMP).unwrap_err();
        assert!(e.to_string().contains("цепь пуста"));
    }

    #[test]
    fn mined_block_passes_pow_check() {
        let dir = tempfile::tempdir().unwrap();
        let db = open_db(&dir);
        apply_genesis(&db);
        let mp = Mempool::new();
        let res = mine_block(&db, &mp, RewardTarget::Raw([0xDD; 32]), GENESIS_TIMESTAMP + 60).unwrap();
        let target = pow::target_from_difficulty(res.block.header.difficulty).unwrap();
        assert!(pow::check_pow(&hash32x2(&res.block.header.to_bytes()), &target));
    }

    #[test]
    fn ewma_num_counts_intervals_plus_initial_window() {
        let dir = tempfile::tempdir().unwrap();
        let db = open_db(&dir);
        apply_genesis(&db);

        // Только genesis (высота 0): окно полностью «недобранные» слоты.
        assert_eq!(ewma_num_for(&db, 0), difficulty::ewma_initial());

        // Один блок с интервалом 240с: сумма = 240 + BLOCK_TIME*(W-1).
        let mp = Mempool::new();
        let res = mine_block(&db, &mp, RewardTarget::Raw([0xAA; 32]), GENESIS_TIMESTAMP + 240).unwrap();
        db.apply_block(&res.block).unwrap();
        let expected = 240 + BLOCK_TIME * (EWMA_WINDOW - 1);
        assert_eq!(ewma_num_for(&db, 1), expected);
    }

    #[test]
    fn difficulty_starts_stable_on_genesis_chain() {
        let dir = tempfile::tempdir().unwrap();
        let db = open_db(&dir);
        apply_genesis(&db);
        let mp = Mempool::new();
        // Ранние блоки (интервал ~BLOCK_TIME) не должны менять difficulty=1.
        let res = mine_block(&db, &mp, RewardTarget::Raw([0xAA; 32]), GENESIS_TIMESTAMP + 60).unwrap();
        assert_eq!(res.block.header.difficulty, 1);
        db.apply_block(&res.block).unwrap();
        let res2 = mine_block(&db, &mp, RewardTarget::Raw([0xAA; 32]), GENESIS_TIMESTAMP + 180).unwrap();
        assert_eq!(res2.block.header.difficulty, 1);
    }

    #[test]
    fn mine_to_stealth_address_is_detected_by_wallet_scan() {
        let dir = tempfile::tempdir().unwrap();
        let db = open_db(&dir);
        apply_genesis(&db);
        let mp = Mempool::new();

        // Депозитный адрес (view||spend) — реальный получатель награды.
        let priv_addr = wallet::deposit::derive_deposit(&[0x42; 64], "mine-e2e");
        let res = mine_block(
            &db,
            &mp,
            RewardTarget::Stealth(priv_addr.public()),
            GENESIS_TIMESTAMP + 60,
        )
        .unwrap();
        db.apply_block(&res.block).unwrap();

        // Скан кошелька находит награду на высоте 1, баланс = emission.
        let outputs = wallet::scan::scan_account(&db, &priv_addr, 1).unwrap();
        assert_eq!(outputs.len(), 1);
        assert_eq!(outputs[0].height, 1);
        assert_eq!(outputs[0].amount, 3_500);
        assert_eq!(wallet::scan::balance(&db, &outputs).unwrap(), 3_500);
    }

    #[test]
    fn mine_to_stealth_address_rejects_invalid_point() {
        let dir = tempfile::tempdir().unwrap();
        let db = open_db(&dir);
        apply_genesis(&db);
        let mp = Mempool::new();

        // spend y=2: x² = 3/(1+4d) — не квадрат по mod p, точки на кривой нет
        // → decompress = None → create_stealth = None.
        let mut spend_bad = [0u8; 32];
        spend_bad[0] = 2;
        let bad = PublicAddress { view: [0xFF; 32], spend: spend_bad };
        let e = mine_block(
            &db,
            &mp,
            RewardTarget::Stealth(bad),
            GENESIS_TIMESTAMP + 60,
        )
        .unwrap_err();
        assert!(e.to_string().contains("stealth-адрес"), "ошибка: {e}");
    }
}