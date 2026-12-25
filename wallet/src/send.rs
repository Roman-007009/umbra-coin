//! Построение tx: выбор монет, кольца RING_SIZE, скрытые выходы, fee.
//!
//! CLSAG-подпись пока заглушка (`[0u8; CLSAG_LEN]`): validate_tx v1 проверяет
//! только длину; настоящая криптографическая проверка появится в Fase 5.

use consensus::constants::{CLSAG_LEN, RING_SIZE, TX_VERSION};
use consensus::extra::{tlv, TAG_EPHEMERAL_PUBKEY};
use consensus::tx::{Input, Output, Transaction};
use crypto_core::stealth::{create_stealth, key_image, PublicAddress};
use rand::RngCore;
use storage::Db;

use crate::account::Account;
use crate::scan::{self, OwnedOutput};
use crate::{Error, Result};

/// Комиссия по умолчанию (атомы).
pub const DEFAULT_FEE_ATOMS: u64 = 10;

/// Собрать tx: `amount` получателю + `fee`, сдача — обратно на адрес отправителя.
///
/// Порядок: скан своих неузданных выходов → жадный выбор (крупные первыми) →
/// кольца из пула всех выходов цепи → скрытые выходы (получатель + сдача).
pub fn build_transaction(
    db: &Db,
    account: &Account,
    recipient: &PublicAddress,
    amount: u64,
    fee: u64,
    rng: &mut impl RngCore,
) -> Result<Transaction> {
    let need = amount.checked_add(fee).ok_or(Error::Wallet("переполнение суммы"))?;

    // 1. Монеты аккаунта: скан + фильтр по UTXO (неузданные).
    let all = scan::scan_account(db, account.private(), 0)?;
    let mut coins: Vec<OwnedOutput> = Vec::new();
    for o in all {
        if let Some(utxo) = db.get_utxo(&o.txid, o.out_idx)? {
            if utxo.spent_at.is_none() {
                coins.push(o);
            }
        }
    }

    // 2. Жадный выбор: крупные монеты первыми, до covers >= need.
    coins.sort_by_key(|c| std::cmp::Reverse(c.amount));
    let mut selected: Vec<OwnedOutput> = Vec::new();
    let mut sum = 0u64;
    for c in coins {
        sum += c.amount;
        selected.push(c);
        if sum >= need {
            break;
        }
    }
    if sum < need {
        return Err(Error::InsufficientFunds { have: sum, need });
    }

    // 3. Пул публичных ключей для колец.
    let pool = ring_pool(db)?;

    // 4. Входы: key image + кольцо из RING_SIZE отсортированных ключей.
    let mut inputs = Vec::with_capacity(selected.len());
    for c in &selected {
        let ki = key_image(&c.one_time_private, &c.stealth_public).ok_or(Error::Crypto)?;
        inputs.push(Input {
            key_image: ki,
            public_key: c.stealth_public,
            amount: c.amount,
            ring: make_ring(&pool, &c.stealth_public, rng),
            clsag: vec![0u8; CLSAG_LEN], // заглушка до реализации CLSAG (Fase 5)
        });
    }

    // 5. Выходы: скрытый адрес получателя + сдача на свой адрес.
    //    Соглашение: i-й TLV TAG_EPHEMERAL_PUBKEY ↔ i-й выход.
    let so = create_stealth(recipient, rng).ok_or(Error::Crypto)?;
    let mut outputs = vec![Output {
        public_key: so.stealth_public,
        view_tag: so.view_tag,
        amount,
    }];
    let mut extra: Vec<u8> = Vec::new();
    extra.extend_from_slice(&tlv(TAG_EPHEMERAL_PUBKEY, &so.r_public));

    let change = sum - need;
    if change > 0 {
        let co = create_stealth(&account.address(), rng).ok_or(Error::Crypto)?;
        outputs.push(Output {
            public_key: co.stealth_public,
            view_tag: co.view_tag,
            amount: change,
        });
        extra.extend_from_slice(&tlv(TAG_EPHEMERAL_PUBKEY, &co.r_public));
    }

    Ok(Transaction {
        version: TX_VERSION,
        unlock_time: 0,
        inputs,
        outputs,
        fee,
        extra,
    })
}

/// Пул для колец: все публичные ключи выходов цепи (без повторов).
fn ring_pool(db: &Db) -> Result<Vec<[u8; 32]>> {
    let head = db.head()?.ok_or(Error::EmptyChain)?;
    let mut pool: Vec<[u8; 32]> = Vec::new();
    for height in 0..=head.height {
        let block = db.block_at(height)?.ok_or(Error::EmptyChain)?;
        for tx in std::iter::once(&block.miner_tx).chain(block.txs.iter()) {
            for out in &tx.outputs {
                if !pool.contains(&out.public_key) {
                    pool.push(out.public_key);
                }
            }
        }
    }
    if pool.len() < RING_SIZE {
        return Err(Error::Wallet("мало выходов в цепи для кольца RING_SIZE"));
    }
    Ok(pool)
}

/// Кольцо: настоящий ключ + RING_SIZE-1 деекоев, отсортированных по байтам.
/// Деекеи — уникальные ключи из пула, выбор детерминированно-случайный.
fn make_ring(pool: &[[u8; 32]], real: &[u8; 32], rng: &mut impl RngCore) -> Vec<[u8; 32]> {
    let mut decoys: Vec<[u8; 32]> = pool.iter().copied().filter(|k| k != real).collect();
    // Fisher–Yates.
    for i in (1..decoys.len()).rev() {
        let j = (rng.next_u64() % (i as u64 + 1)) as usize;
        decoys.swap(i, j);
    }
    decoys.truncate(RING_SIZE - 1);
    let mut ring = decoys;
    ring.push(*real);
    ring.sort(); // канонический порядок по байтам (требование validate_tx)
    ring
}