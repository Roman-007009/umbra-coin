//!

use crate::constants::{BLOCK_TIME, EWMA_WINDOW};

pub fn ewma_update(ewma_num: u64, actual_interval: u64, window: u64) -> u64 {
    debug_assert!(window > 0);
    (ewma_num / window) * (window - 1) + actual_interval.min(u64::MAX / window * window)
}

pub fn ewma_initial() -> u64 {
    BLOCK_TIME * EWMA_WINDOW
}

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
        let ewma_num = BLOCK_TIME * EWMA_WINDOW;
        assert_eq!(next_difficulty(d, ewma_num), d);
    }

    #[test]
    fn double_time_doubles_difficulty() {
        let d = 1000;
        let ewma_num = 2 * BLOCK_TIME * EWMA_WINDOW;
        assert_eq!(next_difficulty(d, ewma_num), 2000);
    }

    #[test]
    fn fast_blocks_halve_difficulty() {
        let d = 1000;
        let ewma_num = BLOCK_TIME / 2 * EWMA_WINDOW;
        assert_eq!(next_difficulty(d, ewma_num), 500);
    }

    #[test]
    fn clamp_bounds() {
        let d = 100;
        assert_eq!(next_difficulty(d, u64::MAX), 200);
        assert_eq!(next_difficulty(1, 0), 1);
    }

    #[test]
    fn ewma_converges_to_actual() {
        let mut ewma = ewma_initial();
        let actual = 60;
        for _ in 0..5 * EWMA_WINDOW as usize {
            ewma = ewma_update(ewma, actual, EWMA_WINDOW);
        }
        assert!((ewma / EWMA_WINDOW).abs_diff(60) <= 1);
    }
}