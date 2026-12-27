
pub const BLOCK_VERSION: u8 = 1;
pub const TX_VERSION: u8 = 1;

pub const BLOCK_TIME: u64 = 120;

pub const RING_SIZE: usize = 16;

pub const COINBASE_MATURITY: u64 = 60;

pub const EWMA_WINDOW: u64 = 720;


pub const INITIAL_REWARD_ATOMS: u64 = 3_500;
pub const HALVING_INTERVAL: u64 = 262_800;
pub const TAIL_START_HEIGHT: u64 = 1_576_800;
pub const TAIL_EMISSION_ATOMS: u64 = 60;

pub const ATOMS_PER_UMB: u64 = 100;


pub const CLSAG_LEN: usize = 384;

pub const MAX_BLOCK_BYTES: usize = 1_000_000;
pub const MAX_BLOCK_TXS: usize = 1_000;
pub const MIN_FEE_PER_KB: u64 = 100;

/// Минимальная комиссия сети на транзакцию (0.1 UMB).
/// Собранные комиссии получает майнер, создавший блок, — то есть тот,
/// кто держит ноду и майнит (аналог «процента за ноду» в Monero).
pub const MIN_FEE_ATOMS: u64 = 10;
pub const MAX_FUTURE_TIME_SEC: u64 = 3_600;

// ── Genesis (SPEC §10) ────────────────────────────────────────────────────

pub const GENESIS_TIMESTAMP: u64 = 1_798_761_600;
pub const GENESIS_DIFFICULTY: u64 = 1;