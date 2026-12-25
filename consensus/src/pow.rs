//! Target из difficulty и проверка PoW (SPEC §6): target = floor((2^256−1)/difficulty).
//!
//! 256-битная арифметика на [u64; 4] (little-endian limbs). Реальная RandomX-
//! проверка подключается в Fase 3; здесь — консенсусная логика target.

/// 2^256 − 1.
pub const MAX_U256: [u64; 4] = [u64::MAX; 4];

/// target = floor((2^256 − 1) / difficulty). difficulty == 0 → None.
/// difficulty == 1 → все единицы.
pub fn target_from_difficulty(difficulty: u64) -> Option<[u64; 4]> {
    if difficulty == 0 {
        return None;
    }
    if difficulty == 1 {
        return Some(MAX_U256);
    }
    let d = difficulty as u128;
    let mut out = [0u64; 4];
    let mut rem: u128 = 0;
    // Деление столбиком от старшего лиmbа. rem < d < 2^64 → rem<<64 не переполняет u128.
    for i in (0..4).rev() {
        let cur = (rem << 64) | MAX_U256[i] as u128;
        out[i] = (cur / d) as u64;
        rem = cur % d;
    }
    Some(out)
}

/// hash (32 байта, LE-интерпретация) ≤ target?
pub fn check_pow(long_hash: &[u8; 32], target: &[u64; 4]) -> bool {
    let mut h = [0u64; 4];
    for (i, limb) in h.iter_mut().enumerate() {
        *limb = u64::from_le_bytes(long_hash[i * 8..i * 8 + 8].try_into().unwrap());
    }
    // Сравнение от старшего лиmbа.
    for i in (0..4).rev() {
        if h[i] != target[i] {
            return h[i] < target[i];
        }
    }
    true // hash == target → тоже валидно (≤)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn difficulty_one_target_max() {
        assert_eq!(target_from_difficulty(1), Some(MAX_U256));
        // Любой hash проходит при max target.
        assert!(check_pow(&[0xFF; 32], &target_from_difficulty(1).unwrap()));
    }

    #[test]
    fn zero_difficulty_invalid() {
        assert!(target_from_difficulty(0).is_none());
    }

    #[test]
    fn target_exact_for_power_of_two() {
        // d = 2 → target = 2^255 − 1 (все младшие биты 1, старший 0... точно: (2^256-1)/2 = 2^255 - 1 (floor)).
        let t = target_from_difficulty(2).unwrap();
        assert_eq!(t, [u64::MAX, u64::MAX, u64::MAX, u64::MAX / 2]);
    }

    #[test]
    fn target_exact_for_power_of_two_shift() {
        // (2^256-1)/2^32 = 2^224 - 1 → limbs: [MAX, MAX, MAX, MAX>>32].
        let t = target_from_difficulty(1u64 << 32).unwrap();
        assert_eq!(t, [u64::MAX, u64::MAX, u64::MAX, u64::MAX >> 32]);
    }

    #[test]
    fn pow_boundary() {
        let d = 4u64;
        let t = target_from_difficulty(d).unwrap();
        // Все единицы ниже target ([...] < target): target ≈ 2^254, все 1 = 2^256-1 > target.
        assert!(!check_pow(&[0xFF; 32], &t));
        // Нулевой hash точно проходит.
        assert!(check_pow(&[0u8; 32], &t));
    }

    #[test]
    fn pow_comparison_le_is_inclusive() {
        let t = target_from_difficulty(1).unwrap();
        assert!(check_pow(&[0xFF; 32], &t)); // == target → true
    }
}