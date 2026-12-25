//! Хэширование. Используем BLAKE2 (из PLAN.md §2), не legacy CryptoNote-хэш.

use blake2::{Blake2b512, Digest};

/// Полный BLAKE2b-хэш (64 байта).
pub fn blake2b(data: &[u8]) -> [u8; 64] {
    let mut h = Blake2b512::new();
    h.update(data);
    h.finalize().into()
}

/// 32-байтовый хэш (первая половина BLAKE2b-512).
/// Основной хэш для key images, transcript-нот и прочего в цепи.
pub fn hash32(data: &[u8]) -> [u8; 32] {
    let full = blake2b(data);
    let mut out = [0u8; 32];
    out.copy_from_slice(&full[..32]);
    out
}

/// Двойной хэш (как в Bitcoin/CryptoNote) — защита от length-extension/второго прообраза.
pub fn hash32x2(data: &[u8]) -> [u8; 32] {
    hash32(&hash32(data))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hash32_is_deterministic() {
        let a = hash32(b"newcoin");
        let b = hash32(b"newcoin");
        assert_eq!(a, b);
    }

    #[test]
    fn hash32_differs_on_different_input() {
        let a = hash32(b"newcoin");
        let b = hash32(b"newcoin!");
        assert_ne!(a, b);
    }

    #[test]
    fn hash32x2_differs_from_hash32() {
        // Убеждаемся, что двойной хэш — не тождество.
        let single = hash32(b"data");
        let double = hash32x2(b"data");
        assert_ne!(single, double);
    }

    #[test]
    fn hash32_length() {
        assert_eq!(hash32(b"").len(), 32);
        assert_eq!(blake2b(b"").len(), 64);
    }
}