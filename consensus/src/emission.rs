//!
//! - height < TAIL_START_HEIGHT: 3500 >> floor(height / 262800)

use crate::constants::{
    HALVING_INTERVAL, INITIAL_REWARD_ATOMS, TAIL_EMISSION_ATOMS, TAIL_START_HEIGHT,
};

pub fn emission_atoms(height: u64) -> u64 {
    if height >= TAIL_START_HEIGHT {
        return TAIL_EMISSION_ATOMS;
    }
    INITIAL_REWARD_ATOMS >> (height / HALVING_INTERVAL)
}

pub fn block_reward(height: u64, total_fees: u64) -> u64 {
    if height == 0 {
        return 0;
    }
    emission_atoms(height) + total_fees
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn initial_reward() {
        assert_eq!(emission_atoms(0), 3_500);
        assert_eq!(emission_atoms(262_799), 3_500);
    }

    #[test]
    fn halving_boundaries() {
        assert_eq!(emission_atoms(262_800), 1_750);
        assert_eq!(emission_atoms(525_600), 875);
        assert_eq!(emission_atoms(788_400), 437);
    }

    #[test]
    fn tail_emission() {
        assert_eq!(emission_atoms(1_576_799), 109);
        assert_eq!(emission_atoms(1_576_800), 60);
        assert_eq!(emission_atoms(u64::MAX), 60);
    }

    #[test]
    fn reward_includes_fees() {
        assert_eq!(block_reward(0, 0), 0);
        assert_eq!(block_reward(10, 25), 3_500 + 25);
        assert_eq!(block_reward(2_000_000, 7), 60 + 7);
    }
}