//! BIP39-совместимые seed-фразы (этап 6.1d).
//!
//! Схема:
//! - мнемоника ↔ энтропия по стандартному BIP39 (английский список 2048 слов,
//!   контрольная сумма = первые CS-бит SHA-256 от энтропии);
//! - seed = PBKDF2-HMAC-SHA512(мнемоника, соль "mnemonic"+passphrase,
//!   2048 итераций, 64 байта) — ровно как в BIP39;
//! - аккаунт = `PrivateAddress::from_seed(seed)`: view = Hs(seed[0..32]),
//!   spend = Hs(seed[32..64]) — та же деривация, что в web-кошельке
//!   (`createAccount` в site/wallet/js/obsidian-crypto.js), поэтому 64-байтный
//!   PBKDF2-seed используется напрямую, без дополнительных тегов.
//!
//! Нормализация: BIP39 требует NFKD; английский список — только ASCII,
//! поэтому достаточной нормализацией является свёртка пробелов
//! (trim + одинарные пробелы), как в эталонных реализациях.
//!
//! Мультиаккаунты (account_i = Hs(seed||i)) — отложены: сейчас один аккаунт
//! на фразу, что согласовано с web-кошельком.

use rand::rngs::OsRng;
use rand::RngCore;
use sha2::{Digest, Sha256, Sha512};
use std::sync::OnceLock;

use crate::account::Account;
use crate::{Error, Result};

/// Официальный английский список BIP39 (2048 слов, abandon..zoo).
const WORDLIST_RAW: &str = include_str!("bip39_english.txt");

fn wordlist() -> &'static Vec<&'static str> {
    static WORDS: OnceLock<Vec<&'static str>> = OnceLock::new();
    WORDS.get_or_init(|| WORDLIST_RAW.lines().collect())
}

fn word_index(word: &str) -> Option<usize> {
    wordlist().iter().position(|&w| w == word)
}

fn seed_err(msg: impl Into<String>) -> Error {
    Error::Seed(msg.into())
}

/// Допустимые длины фразы (в словах).
pub const VALID_WORD_COUNTS: [usize; 5] = [12, 15, 18, 21, 24];

/// NFKD-эквивалент для ASCII-списка: trim + свёртка пробелов.
fn normalize(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Сколько бит энтропии соответствует фразе из `word_count` слов.
fn entropy_bytes_for(word_count: usize) -> Result<usize> {
    match word_count {
        12 => Ok(16),
        15 => Ok(20),
        18 => Ok(24),
        21 => Ok(28),
        24 => Ok(32),
        _ => Err(seed_err(format!(
            "число слов должно быть одним из {:?}, получено {word_count}",
            VALID_WORD_COUNTS
        ))),
    }
}

/// Сгенерировать новую фразу: (`mnemonic`, энтропия) из криптостойкого ГСЧ.
pub fn generate_mnemonic(word_count: usize) -> Result<(String, Vec<u8>)> {
    let len = entropy_bytes_for(word_count)?;
    let mut entropy = vec![0u8; len];
    OsRng.fill_bytes(&mut entropy);
    let mnemonic = entropy_to_mnemonic(&entropy)?;
    Ok((mnemonic, entropy))
}

/// Энтропия → мнемоника (BIP39: энтропия || первые CS-бит SHA-256, по 11 бит на слово).
pub fn entropy_to_mnemonic(entropy: &[u8]) -> Result<String> {
    let len = entropy.len();
    if !matches!(len, 16 | 20 | 24 | 28 | 32) {
        return Err(seed_err(format!(
            "длина энтропии должна быть 16/20/24/28/32 байт, получено {len}"
        )));
    }
    let cs_bits = len / 4; // 4/5/6/7/8 бит
    let mut bits: Vec<bool> = Vec::with_capacity(len * 8 + cs_bits);
    for &b in entropy {
        for i in (0..8).rev() {
            bits.push((b >> i) & 1 == 1);
        }
    }
    let check = Sha256::digest(entropy);
    // Контрольная сумма — ПЕРВЫЕ (старшие) cs_bits хеша, в порядке MSB-first.
    for i in (0..cs_bits).rev() {
        bits.push((check[0] >> (8 - cs_bits + i)) & 1 == 1);
    }
    let words = bits
        .chunks(11)
        .map(|chunk| {
            let mut idx = 0u16;
            for &b in chunk {
                idx = (idx << 1) | b as u16;
            }
            wordlist()[idx as usize]
        })
        .collect::<Vec<_>>()
        .join(" ");
    Ok(words)
}

/// Мнемоника → энтропия; проверяет слова, число слов и контрольную сумму.
pub fn mnemonic_to_entropy(mnemonic: &str) -> Result<Vec<u8>> {
    let normalized = normalize(mnemonic);
    let words: Vec<&str> = normalized.split(' ').collect();
    let word_count = words.len();
    let ent_len = entropy_bytes_for(word_count)?;

    let mut bits: Vec<bool> = Vec::with_capacity(word_count * 11);
    for w in &words {
        let idx = word_index(w)
            .ok_or_else(|| seed_err(format!("слова нет в списке BIP39: «{w}»")))?;
        for i in (0..11).rev() {
            bits.push((idx >> i) & 1 == 1);
        }
    }

    let ent_bits = ent_len * 8;
    let cs_bits = word_count * 11 - ent_bits;

    let entropy: Vec<u8> = bits[..ent_bits]
        .chunks(8)
        .map(|chunk| {
            let mut b = 0u8;
            for &bit in chunk {
                b = (b << 1) | bit as u8;
            }
            b
        })
        .collect();

    let check = Sha256::digest(&entropy)[0];
    let mut given_cs = 0u8;
    for &bit in &bits[ent_bits..] {
        given_cs = (given_cs << 1) | bit as u8;
    }
    // given_cs собран из последних cs_bits бит (MSB-first) — сравниваем со
    // старшими cs_bits байта хеша, сдвинув хеш вправо.
    if given_cs != (check >> (8 - cs_bits)) {
        return Err(seed_err(
            "контрольная сумма не совпадает — фраза набрана с ошибкой",
        ));
    }
    Ok(entropy)
}

/// PBKDF2-HMAC-SHA512 (BIP39: 2048 итераций, dkLen = 64).
fn pbkdf2_sha512(password: &[u8], salt: &[u8], iterations: u32, out_len: usize) -> Vec<u8> {
    use hmac::{Hmac, Mac};
    type HmacSha512 = Hmac<Sha512>;

    let mut okm = vec![0u8; out_len];
    let mut block: u32 = 1;
    let mut offset = 0usize;
    while offset < out_len {
        // U_1 = PRF(P, S || INT(block)) — ключ HMAC = пароль, сообщение = salt||INT(i)
        let mut mac = HmacSha512::new_from_slice(password).expect("HMAC: любая длина ключа");
        mac.update(salt);
        mac.update(&block.to_be_bytes());
        let mut u: Vec<u8> = mac.finalize().into_bytes().to_vec();
        let mut t = u.clone();
        for _ in 1..iterations {
            // U_i = PRF(password, U_{i-1})
            let mut mac = HmacSha512::new_from_slice(password).expect("HMAC: любая длина ключа");
            mac.update(&u);
            u = mac.finalize().into_bytes().to_vec();
            for (ti, &ui) in t.iter_mut().zip(u.iter()) {
                *ti ^= ui;
            }
        }
        let n = std::cmp::min(u.len(), out_len - offset);
        okm[offset..offset + n].copy_from_slice(&t[..n]);
        offset += n;
        block += 1;
    }
    okm
}

/// Мнемоника (+ passphrase) → 64-байтный seed (PBKDF2-HMAC-SHA512, 2048 iter).
/// Сначала валидирует фразу (слова + контрольная сумма).
pub fn mnemonic_to_seed(mnemonic: &str, passphrase: &str) -> Result<[u8; 64]> {
    mnemonic_to_entropy(mnemonic)?; // валидация до деривации
    let normalized = normalize(mnemonic);
    let salt = format!("mnemonic{}", normalize(passphrase));
    let seed = pbkdf2_sha512(normalized.as_bytes(), salt.as_bytes(), 2048, 64);
    seed.try_into().map_err(|_| seed_err("внутренняя ошибка PBKDF2"))
}

/// Мнемоника → аккаунт OBSD: seed → PrivateAddress::from_seed.
/// Секрет фразы эквивалентен секрету аккаунта — храни только одно из двух.
pub fn account_from_mnemonic(mnemonic: &str, passphrase: &str) -> Result<Account> {
    let seed = mnemonic_to_seed(mnemonic, passphrase)?;
    Ok(Account::from_private(crypto_core::stealth::PrivateAddress::from_seed(&seed)))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Официальный вектор BIP39 (bitcoin/bips, bip-0039, english):
    /// энтропия 16 нулевых байт → 12 слов, passphrase "TREZOR" → seed.
    const ZERO_ENTROPY_MNEMONIC: &str =
        "abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon about";
    const TREZOR_SEED_HEX: &str = "c55257c360c07c72029aebc1b53c05ed0362ada38ead3e3e9efa3708e53495531f09a6987599d18264c1e1c92f2cf141630c7a3c4ab7c81b2f001698e7463b04";

    fn hex(bytes: &[u8]) -> String {
        bytes.iter().map(|b| format!("{b:02x}")).collect()
    }

    #[test]
    fn entropy_to_mnemonic_zero_vector() {
        let m = entropy_to_mnemonic(&[0u8; 16]).unwrap();
        assert_eq!(m, ZERO_ENTROPY_MNEMONIC);
    }

    #[test]
    fn bip39_official_seed_vector() {
        let seed = mnemonic_to_seed(ZERO_ENTROPY_MNEMONIC, "TREZOR").unwrap();
        assert_eq!(hex(&seed), TREZOR_SEED_HEX);
    }

    #[test]
    fn roundtrip_all_word_counts() {
        use rand::rngs::StdRng;
        use rand::SeedableRng;
        let mut rng = StdRng::seed_from_u64(42);
        for &wc in VALID_WORD_COUNTS.iter() {
            let len = entropy_bytes_for(wc).unwrap();
            let mut entropy = vec![0u8; len];
            rng.fill_bytes(&mut entropy);
            let m = entropy_to_mnemonic(&entropy).unwrap();
            assert_eq!(m.split(' ').count(), wc, "число слов для {wc}");
            let back = mnemonic_to_entropy(&m).unwrap();
            assert_eq!(back, entropy, "roundtrip для {wc} слов");
        }
    }

    #[test]
    fn rejects_unknown_word() {
        let m = ZERO_ENTROPY_MNEMONIC.replace("about", "notaword");
        assert!(mnemonic_to_entropy(&m).is_err());
    }

    #[test]
    fn rejects_wrong_word_count() {
        assert!(mnemonic_to_entropy("abandon abandon").is_err());
        assert!(entropy_to_mnemonic(&[0u8; 15]).is_err());
        assert!(generate_mnemonic(13).is_err());
    }

    #[test]
    fn rejects_bad_checksum() {
        // Валидное слово вместо последнего → биты контрольной суммы не сходятся.
        let m = ZERO_ENTROPY_MNEMONIC.replace("about", "zebra");
        let err = mnemonic_to_entropy(&m).unwrap_err();
        assert!(
            format!("{err}").contains("контрольная сумма"),
            "ожидали ошибку контрольной суммы, получили: {err}"
        );
    }

    #[test]
    fn whitespace_normalized() {
        let m1 = "  abandon   abandon abandon abandon abandon abandon abandon abandon abandon \
                  abandon abandon about  ";
        assert_eq!(mnemonic_to_seed(m1, "").unwrap(), mnemonic_to_seed(ZERO_ENTROPY_MNEMONIC, "").unwrap());
    }

    #[test]
    fn account_from_mnemonic_deterministic_and_passphrase_sensitive() {
        let a1 = account_from_mnemonic(ZERO_ENTROPY_MNEMONIC, "TREZOR").unwrap();
        let a2 = account_from_mnemonic(ZERO_ENTROPY_MNEMONIC, "TREZOR").unwrap();
        assert_eq!(a1.private().to_secret_bytes(), a2.private().to_secret_bytes());

        let a3 = account_from_mnemonic(ZERO_ENTROPY_MNEMONIC, "").unwrap();
        assert_ne!(a1.address(), a3.address(), "разная passphrase → разный адрес");

        // Аккаунт из seed-фразы == аккаунт из тех же 64 байт семя.
        let seed = mnemonic_to_seed(ZERO_ENTROPY_MNEMONIC, "TREZOR").unwrap();
        let direct = Account::from_private(crypto_core::stealth::PrivateAddress::from_seed(&seed));
        assert_eq!(a1.private().to_secret_bytes(), direct.private().to_secret_bytes());
    }

    /// Печатает векторы для кросс-проверки с JS (node tests/wallet-js/bip39-cross.mjs).
    #[test]
    fn print_cross_vectors() {
        for pass in ["TREZOR", ""] {
            let seed = mnemonic_to_seed(ZERO_ENTROPY_MNEMONIC, pass).unwrap();
            let acc = account_from_mnemonic(ZERO_ENTROPY_MNEMONIC, pass).unwrap();
            println!(
                "CROSS pass={pass:?}\nseed={}\nsecret={}\naddress={}",
                hex(&seed),
                hex(&acc.private().to_secret_bytes()),
                {
                    let a = acc.address();
                    format!("{}{}", hex(&a.view), hex(&a.spend))
                }
            );
        }
    }
}