//! Транзакция v1 (SPEC §3): структуры, каноническая сериализация, txid.
//!
//! Каноничность (SPEC §0): все целые LE; переменные последовательности префиксуются
//! `count: u64 LE`; один value → один байтовый поток.

use crypto_core::hash::hash32x2;

use crate::constants::{CLSAG_LEN, RING_SIZE, TX_VERSION};
use crate::error::{Error, Result};

/// Вход (SPEC §3.1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Input {
    pub key_image: [u8; 32],
    /// Одноразовый выходной ключ P, который тратим.
    pub public_key: [u8; 32],
    /// Видим в v1 (transparent).
    pub amount: u64,
    /// Ровно RING_SIZE pubkey, отсортированы по байтам.
    pub ring: Vec<[u8; 32]>,
    /// Кольцевая прошивка, ровно CLSAG_LEN байт.
    pub clsag: Vec<u8>,
}

/// Выход (SPEC §3.2).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Output {
    /// Одноразовый ключ P = Hs(K)·G + B.
    pub public_key: [u8; 32],
    /// first_byte(Hs(K)); оптимизация скана (SPEC §2.2).
    pub view_tag: u8,
    /// Видим в v1; в v2 → commitment.
    pub amount: u64,
}

impl Output {
    /// Фиксированный вид: public_key[32] + view_tag u8 + amount u64 LE (41 байт).
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(41);
        out.extend_from_slice(&self.public_key);
        out.push(self.view_tag);
        out.extend_from_slice(&self.amount.to_le_bytes());
        out
    }

    /// Парсер фиксированного вида; «хвост» — ошибка (каноничность).
    pub fn from_bytes(bytes: &[u8]) -> Result<Output> {
        if bytes.len() != 41 {
            return Err(Error::Parse("Output: ожидается 41 байт"));
        }
        let mut public_key = [0u8; 32];
        public_key.copy_from_slice(&bytes[0..32]);
        let view_tag = bytes[32];
        let amount = u64::from_le_bytes(bytes[33..41].try_into().unwrap());
        Ok(Output { public_key, view_tag, amount })
    }
}

/// Транзакция (SPEC §3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Transaction {
    pub version: u8,
    /// Высота/время, до которых tx нельзя включать (0 = сразу).
    pub unlock_time: u64,
    pub inputs: Vec<Input>,
    pub outputs: Vec<Output>,
    /// В атомах.
    pub fee: u64,
    /// TLV (SPEC §3.4); содержит R.
    pub extra: Vec<u8>,
}

impl Transaction {
    /// txid = hash32x2(canonical_bytes) (SPEC §3.5).
    pub fn txid(&self) -> [u8; 32] {
        hash32x2(&self.to_bytes())
    }

    /// Σ выходов (атомы).
    pub fn output_sum(&self) -> u64 {
        self.outputs.iter().map(|o| o.amount).sum()
    }

    /// Σ входов (атомы); для coinbase (нет inputs) = 0.
    pub fn input_sum(&self) -> u64 {
        self.inputs.iter().map(|i| i.amount).sum()
    }

    /// Каноническая сериализация (SPEC §3).
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = Vec::new();
        out.push(self.version);
        out.extend_from_slice(&self.unlock_time.to_le_bytes());

        out.extend_from_slice(&(self.inputs.len() as u64).to_le_bytes());
        for i in &self.inputs {
            out.extend_from_slice(&i.key_image);
            out.extend_from_slice(&i.public_key);
            out.extend_from_slice(&i.amount.to_le_bytes());
            out.extend_from_slice(&(i.ring.len() as u64).to_le_bytes());
            for r in &i.ring {
                out.extend_from_slice(r);
            }
            out.extend_from_slice(&(i.clsag.len() as u64).to_le_bytes());
            out.extend_from_slice(&i.clsag);
        }

        out.extend_from_slice(&(self.outputs.len() as u64).to_le_bytes());
        for o in &self.outputs {
            out.extend_from_slice(&o.public_key);
            out.push(o.view_tag);
            out.extend_from_slice(&o.amount.to_le_bytes());
        }

        out.extend_from_slice(&self.fee.to_le_bytes());
        out.extend_from_slice(&(self.extra.len() as u64).to_le_bytes());
        out.extend_from_slice(&self.extra);
        out
    }

    /// Канонический парсер. Любой «хвост» — ошибка (каноничность).
    pub fn from_bytes(bytes: &[u8]) -> Result<Transaction> {
        struct R<'a> {
            b: &'a [u8],
            i: usize,
        }
        impl<'a> R<'a> {
            fn take(&mut self, n: usize) -> Result<&'a [u8]> {
                if self.i + n > self.b.len() {
                    return Err(Error::Parse("недостаточно байт"));
                }
                let s = &self.b[self.i..self.i + n];
                self.i += n;
                Ok(s)
            }
            fn u8(&mut self) -> Result<u8> {
                Ok(self.take(1)?[0])
            }
            fn u64(&mut self) -> Result<u64> {
                let s = self.take(8)?;
                Ok(u64::from_le_bytes(s.try_into().unwrap()))
            }
            fn arr32(&mut self) -> Result<[u8; 32]> {
                Ok(self.take(32)?.try_into().unwrap())
            }
            fn bytes(&mut self) -> Result<Vec<u8>> {
                let n = self.usize_len()?;
                Ok(self.take(n)?.to_vec())
            }
            fn usize_len(&mut self) -> Result<usize> {
                let n = self.u64()?;
                usize::try_from(n).map_err(|_| Error::Parse("длина не влезает в usize"))
            }
        }

        let mut r = R { b: bytes, i: 0 };
        let version = r.u8()?;
        if version != TX_VERSION {
            return Err(Error::BadVersion(version));
        }
        let unlock_time = r.u64()?;

        let n_in = r.usize_len()?;
        let mut inputs = Vec::with_capacity(n_in.min(64));
        for _ in 0..n_in {
            let key_image = r.arr32()?;
            let public_key = r.arr32()?;
            let amount = r.u64()?;
            let n_ring = r.usize_len()?;
            if n_ring != RING_SIZE {
                return Err(Error::BadRingSize(n_ring, RING_SIZE));
            }
            let mut ring = Vec::with_capacity(RING_SIZE);
            for _ in 0..RING_SIZE {
                ring.push(r.arr32()?);
            }
            let clsag = r.bytes()?;
            if clsag.len() != CLSAG_LEN {
                return Err(Error::BadClsagLen(clsag.len(), CLSAG_LEN));
            }
            inputs.push(Input { key_image, public_key, amount, ring, clsag });
        }

        let n_out = r.usize_len()?;
        let mut outputs = Vec::with_capacity(n_out.min(64));
        for _ in 0..n_out {
            let public_key = r.arr32()?;
            let view_tag = r.u8()?;
            let amount = r.u64()?;
            outputs.push(Output { public_key, view_tag, amount });
        }

        let fee = r.u64()?;
        let extra = r.bytes()?;

        if r.i != bytes.len() {
            return Err(Error::Parse("лишние байты в хвосте"));
        }

        Ok(Transaction { version, unlock_time, inputs, outputs, fee, extra })
    }
}

/// Суммы с переполнением → ошибка (защита от integer overflow в балансе).
pub fn checked_add(a: u64, b: u64) -> Option<u64> {
    a.checked_add(b)
}

/// Баланс нетривиальной tx: Σ input == Σ output + fee (SPEC §3.3).
pub fn check_balance(tx: &Transaction) -> Result<()> {
    let out_sum = tx.outputs.iter().map(|o| o.amount).try_fold(0u64, |a, b| a.checked_add(b));
    let expected = out_sum.and_then(|o| o.checked_add(tx.fee));
    let in_sum = tx.inputs.iter().map(|i| i.amount).try_fold(0u64, |a, b| a.checked_add(b));
    match (in_sum, expected) {
        (Some(i), Some(e)) if i == e => Ok(()),
        _ => Err(Error::BadBalance {
            r#in: in_sum.unwrap_or(u64::MAX),
            out: out_sum.unwrap_or(u64::MAX),
            fee: tx.fee,
        }),
    }
}

/// Каноничность кольца: длина RING_SIZE, строго отсортировано (SPEC §3.3).
pub fn check_ring_canonical(ring: &[[u8; 32]]) -> Result<()> {
    if ring.len() != RING_SIZE {
        return Err(Error::BadRingSize(ring.len(), RING_SIZE));
    }
    for w in ring.windows(2) {
        if w[0] >= w[1] {
            return Err(Error::RingNotSorted);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::extra;

    fn dummy_input(ki: u8) -> Input {
        Input {
            key_image: [ki; 32],
            public_key: [ki.wrapping_add(1); 32],
            amount: 1_000,
            ring: (0..RING_SIZE).map(|i| [i as u8; 32]).collect(),
            clsag: vec![0xAB; CLSAG_LEN],
        }
    }

    fn dummy_tx() -> Transaction {
        Transaction {
            version: TX_VERSION,
            unlock_time: 0,
            inputs: vec![dummy_input(1)],
            outputs: vec![Output { public_key: [2; 32], view_tag: 7, amount: 950 }],
            fee: 50,
            extra: extra::tlv(extra::TAG_EPHEMERAL_PUBKEY, &[3; 32]),
        }
    }

    #[test]
    fn roundtrip_bytes() {
        let tx = dummy_tx();
        let bytes = tx.to_bytes();
        let parsed = Transaction::from_bytes(&bytes).unwrap();
        assert_eq!(parsed, tx);
    }

    #[test]
    fn output_roundtrip() {
        let out = Output { public_key: [7; 32], view_tag: 0xFF, amount: u64::MAX };
        let bytes = out.to_bytes();
        assert_eq!(bytes.len(), 41); // 32 pubkey + 1 tag + 8 amount
        assert_eq!(Output::from_bytes(&bytes).unwrap(), out);
    }

    #[test]
    fn txid_deterministic_and_differs() {
        let tx = dummy_tx();
        assert_eq!(tx.txid(), tx.txid());
        let mut tx2 = dummy_tx();
        tx2.fee = 51;
        assert_ne!(tx.txid(), tx2.txid());
    }

    #[test]
    fn trailing_bytes_rejected() {
        let mut bytes = dummy_tx().to_bytes();
        bytes.push(0);
        assert!(Transaction::from_bytes(&bytes).is_err());
    }

    #[test]
    fn bad_version_rejected() {
        let mut bytes = dummy_tx().to_bytes();
        bytes[0] = 2;
        assert!(matches!(Transaction::from_bytes(&bytes), Err(Error::BadVersion(2))));
    }

    #[test]
    fn balance_ok_and_bad() {
        assert!(check_balance(&dummy_tx()).is_ok());
        let mut tx = dummy_tx();
        tx.fee = 51; // 1000 != 950 + 51
        assert!(matches!(check_balance(&tx), Err(Error::BadBalance { .. })));
    }

    #[test]
    fn ring_must_be_sorted_and_full() {
        let mut ring: Vec<[u8; 32]> = (0..RING_SIZE).map(|i| [i as u8; 32]).collect();
        assert!(check_ring_canonical(&ring).is_ok());
        ring.swap(0, 1);
        assert!(matches!(check_ring_canonical(&ring), Err(Error::RingNotSorted)));
        ring.pop();
        assert!(matches!(check_ring_canonical(&ring), Err(Error::BadRingSize(_, 16))));
    }

    #[test]
    fn clsag_len_enforced_on_parse() {
        let mut tx = dummy_tx();
        tx.inputs[0].clsag = vec![0; 10];
        let bytes = tx.to_bytes();
        assert!(matches!(Transaction::from_bytes(&bytes), Err(Error::BadClsagLen(10, _))));
    }
}