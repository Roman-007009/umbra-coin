//! Скан цепи: поиск выходов, принадлежащих аккаунту (view key + view_tag).
//!
//! Соглашение wallet↔tx: i-й TAG_EPHEMERAL_PUBKEY в extra соответствует
//! i-му выходу (порядок совпадает). Битый/пустой TLV → выходы не сканируются.

use crypto_core::stealth::{expected_view_tag, scan_output, PrivateAddress};
use consensus::extra::{parse as parse_tlv, TAG_EPHEMERAL_PUBKEY};
use consensus::tx::Transaction;
use curve25519_dalek::Scalar;
use storage::Db;

use crate::{Error, Result};

/// Выход, принадлежащий аккаунту.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OwnedOutput {
    pub height: u64,
    pub txid: [u8; 32],
    pub out_idx: u32,
    /// Сумма в атомах.
    pub amount: u64,
    /// Одноразовый публичный ключ P выхода.
    pub stealth_public: [u8; 32],
    /// Одноразовый приватный секрет x (x·G = P) — для траты.
    pub one_time_private: Scalar,
}

/// Сканить блоки height in [from_height..=head] и вернуть все выходы аккаунта.
///
/// Порядок обхода: по высоте, внутри блока — miner_tx первым, затем txs.
pub fn scan_account(
    db: &Db,
    priv_addr: &PrivateAddress,
    from_height: u64,
) -> Result<Vec<OwnedOutput>> {
    let head = db.head()?.ok_or(Error::EmptyChain)?;
    let view_secret = priv_addr.view_secret();
    let spend_secret = priv_addr.spend_secret();

    let mut hits = Vec::new();
    for height in from_height..=head.height {
        let block = db.block_at(height)?.ok_or(Error::EmptyChain)?;
        for tx in std::iter::once(&block.miner_tx).chain(block.txs.iter()) {
            let txid = tx.txid();
            let rs = ephemeral_keys(tx);
            for (idx, out) in tx.outputs.iter().enumerate() {
                // Быстрый фильтр: чужие view_tag отсекаются без EC-арифметики.
                let Some(expected) = rs.get(idx).and_then(|r| expected_view_tag(&view_secret, r))
                else {
                    continue;
                };
                if expected != out.view_tag {
                    continue;
                }
                let r = rs[idx];
                let Some(hit) = scan_output(
                    out.view_tag,
                    expected,
                    &view_secret,
                    &spend_secret,
                    &out.public_key,
                    &r,
                ) else {
                    continue;
                };
                hits.push(OwnedOutput {
                    height,
                    txid,
                    out_idx: idx as u32,
                    amount: out.amount,
                    stealth_public: out.public_key,
                    one_time_private: hit.one_time_private,
                });
            }
        }
    }
    Ok(hits)
}

/// Баланс: сумма неузданных выходов (по UTXO-таблице).
pub fn balance(db: &Db, outputs: &[OwnedOutput]) -> Result<u64> {
    let mut sum = 0u64;
    for o in outputs {
        if let Some(utxo) = db.get_utxo(&o.txid, o.out_idx)? {
            if utxo.spent_at.is_none() {
                sum += o.amount;
            }
        }
    }
    Ok(sum)
}

/// Эфемерные ключи R из extra в порядке следования.
/// Пустой vec — нет TLV, битые записи или не-32-байтные значения.
fn ephemeral_keys(tx: &Transaction) -> Vec<[u8; 32]> {
    let Ok(entries) = parse_tlv(&tx.extra) else {
        return Vec::new();
    };
    entries
        .into_iter()
        .filter(|(tag, p)| *tag == TAG_EPHEMERAL_PUBKEY && p.len() == 32)
        .filter_map(|(_, p)| {
            let mut a = [0u8; 32];
            a.copy_from_slice(&p);
            Some(a)
        })
        .collect()
}