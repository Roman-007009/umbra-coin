//! Подстройка сложности (SPEC §6.2): EWMA + clamp ×0.5/×2.
//!
//! target = floor((2^256−1)/difficulty); ewma_срвремя блоков за W=720.
//! Новый difficulty = clamp(difficulty · ewma / BLOCK_TIME, diff/2, diff·2).

use crate::constants::{BLOCK_TIME, EWMA_WINDOW};

/// Обновить ewma времени блока (в секундах), в Units: ewma*W = Σtime_diffs.
/// Возвращает новый ewma_num (числитель ewma со знаменателем W).
pub fn ewma_update(ewma_num: u64, actual_interval: u64, window: u64) -> u64 {
    debug_assert!(window > 0);
    // ewma_num = ewma * W; сдвигаем на 1 блок и добавляем интервал.
    (ewma_num / window) * (window - 1) + actual_interval.min(u64::MAX / window * window)
}

/// Начальный ewma: BLOCK_TIME * W.
pub fn ewma_initial() -> u64 {
    BLOCK_TIME * EWMA_WINDOW
}

/// Следующий difficulty по ewma_num (ewma = ewma_num / W).
/// Целочисленно: diff · ewma / (W · BLOCK_TIME), clamp ×0.5/×2.
pub fn next_difficulty(difficulty: u64, ewma_num: u64) -> u64 {
    let denom = EWMA_WINDOW * BLOCK_TIME;
    let ideal = ((difficulty as u128) * (ewma_num as u128) / (denom as u128)) as u64;
    let min_d = difficulty / 2;
    let max_d = difficulty.saturating_mul(2);
    ideal.clamp(min_d.max(1), max_d)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ideal_case_unchanged() {
        let d = 1000;
        // ewma = BLOCK_TIME → сложность не меняется.
        let ewma_num = BLOCK_TIME * EWMA_WINDOW;
        assert_eq!(next_difficulty(d, ewma_num), d);
    }

    #[test]
    fn double_time_doubles_difficulty() {
        let d = 1000;
        // Блоки вдвое медленнее → сложность вверх, ровно ×2 (clamp не мешает).
        let ewma_num = 2 * BLOCK_TIME * EWMA_WINDOW;
        assert_eq!(next_difficulty(d, ewma_num), 2000);
    }

    #[test]
    fn fast_blocks_halve_difficulty() {
        let d = 1000;
        // Блоки вдвое быстрее → сложность вниз, ровно ×0.5.
        let ewma_num = BLOCK_TIME / 2 * EWMA_WINDOW;
        assert_eq!(next_difficulty(d, ewma_num), 500);
    }

    #[test]
    fn clamp_bounds() {
        // Экстремум: очень медленные блоки — рост не более ×2.
        let d = 100;
        assert_eq!(next_difficulty(d, u64::MAX), 200);
        // Очень быстрые — падение не более ×0.5, минимум 1.
        assert_eq!(next_difficulty(1, 0), 1);
    }

    #[test]
    fn ewma_converges_to_actual() {
        let mut ewma = ewma_initial();
        let actual = 60; // блоки в 2 раза быстрее
        for _ in 0..5 * EWMA_WINDOW as usize {
            ewma = ewma_update(ewma, actual, EWMA_WINDOW);
        }
        // ewma_num / W → должно стремиться к 60.
        assert!((ewma / EWMA_WINDOW).abs_diff(60) <= 1);
    }
}