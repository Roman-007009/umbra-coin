//!

use consensus::constants::{CLSAG_LEN, RING_SIZE, TX_VERSION};
use consensus::extra::{tlv, TAG_EPHEMERAL_PUBKEY};
use consensus::tx::{Input, Output, Transaction};
use crypto_core::stealth::{create_stealth, key_image, PublicAddress};
use rand::RngCore;
use storage::Db;

use crate::account::Account;
use crate::scan::{self, OwnedOutput};
use crate::{Error, Result};

/// Минимальная комиссия сети: ниже неё новые транзакции не принимаются.
pub use consensus::constants::MIN_FEE_ATOMS;

/// Комиссия по умолчанию (совпадает с минимальной).
pub const DEFAULT_FEE_ATOMS: u64 = MIN_FEE_ATOMS;

///
pub fn build_transaction(
    db: &Db,
    account: &Account,
    recipient: &PublicAddress,
    amount: u64,
    fee: u64,
    rng: &mut impl RngCore,
) -> Result<Transaction> {
    let need = amount.checked_add(fee).ok_or(Error::Wallet("переполнение суммы"))?;
    if fee < MIN_FEE_ATOMS {
        return Err(Error::Wallet("комиссия ниже минимальной комиссии сети (0.1 UMB)"));
    }

    let all = scan::scan_account(db, account.private(), 0)?;
    let mut coins: Vec<OwnedOutput> = Vec::new();
    for o in all {
        if let Some(utxo) = db.get_utxo(&o.txid, o.out_idx)? {
            if utxo.spent_at.is_none() {
                coins.push(o);
            }
        }
    }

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

    let pool = ring_pool(db)?;

    let mut inputs = Vec::with_capacity(selected.len());
    for c in &selected {
        let ki = key_image(&c.one_time_private, &c.stealth_public).ok_or(Error::Crypto)?;
        inputs.push(Input {
            key_image: ki,
            public_key: c.stealth_public,
            amount: c.amount,
            ring: make_ring(&pool, &c.stealth_public, rng),
            clsag: vec![0u8; CLSAG_LEN],
        });
    }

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
    ring.sort();
    ring
}