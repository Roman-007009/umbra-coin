//! crypto-core — криптографические примитивы Obsidian.
//!
//! Инвариант: этот крейт НЕ зависит от consensus/storage/net/node/wallet.
//! Вся «математика» — из audited-крейтов (curve25519-dalek, ed25519-dalek,
//! blake2, sha2). Свой код — только обвязка и доменные типы.
//!
//! Fase 1: хэши, spend/view ключи, подпись/верификация, stealth-адреса,
//! key images. Позже: CLSAG, selective disclosure, RingCT.

pub mod hash;
pub mod keys;
pub mod stealth;

/// Удобный алиас: 32-байтовый хэш/публичный ключ.
pub type Hash32 = [u8; 32];