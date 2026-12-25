//! Константы цепи (SPEC §1). Эмиссионные — предложения §11.1, замораживаются
//! после mainnet-запуска.

/// Версия блока/транзакции (SPEC §4.1, §3).
pub const BLOCK_VERSION: u8 = 1;
pub const TX_VERSION: u8 = 1;

/// Целевой интервал блоков, секунды (SPEC §6.2).
pub const BLOCK_TIME: u64 = 120;

/// Кольцевых ключей на вход (SPEC §1).
pub const RING_SIZE: usize = 16;

/// Coinbase-выходы заморожены на 60 блоков (~2 ч) (SPEC §4.2).
pub const COINBASE_MATURITY: u64 = 60;

/// Окно EWMA для подстройки сложности (~720 блоков ≈ сутки) (SPEC §6.2).
pub const EWMA_WINDOW: u64 = 720;

// ── Эмиссия (SPEC §5, предложения §11.1) ─────────────────────────────────

/// Начальная блока-награда: 35 OBSD = 3 500 атомов.
pub const INITIAL_REWARD_ATOMS: u64 = 3_500;
/// Интервал halving: ≈1 год при 120 с.
pub const HALVING_INTERVAL: u64 = 262_800;
/// Высота перехода на tail emission: ≈6 лет.
pub const TAIL_START_HEIGHT: u64 = 1_576_800;
/// Tail emission: 0.6 OBSD = 60 атомов/блок, постоянно.
pub const TAIL_EMISSION_ATOMS: u64 = 60;

/// Атомов в 1 OBSD (SPEC, «Все суммы в атомах, u64»).
pub const ATOMS_PER_OBSD: u64 = 100;

// ── Лимиты (SPEC §11.3 — временные решения Fase 2, финализируются до mainnet) ──

/// CLSAG-прошивка для ring 16 — размер как у Monero, финализируется в Fase 3 (SPEC §11.4).
pub const CLSAG_LEN: usize = 384;

/// Лимит канонического размера блока, байт (временно).
pub const MAX_BLOCK_BYTES: usize = 1_000_000;
/// Лимит числа tx в блоке (временно).
pub const MAX_BLOCK_TXS: usize = 1_000;
/// Минимальная комиссия, атомов на 1 КБ веса блока (временно).
pub const MIN_FEE_PER_KB: u64 = 100;
/// Максимальный уход timestamp в будущее относительно головы, сек (SPEC §7.2.5, временно).
pub const MAX_FUTURE_TIME_SEC: u64 = 3_600;

// ── Genesis (SPEC §10) ────────────────────────────────────────────────────

/// Timestamp genesis-блока: плановый запуск mainnet 2027-01-01 00:00 UTC.
/// Фиксируется до запуска; переопределяется только через tools --timestamp.
pub const GENESIS_TIMESTAMP: u64 = 1_798_761_600;
/// Сложность genesis (SPEC §6 — константа; PoW на genesis trivial).
pub const GENESIS_DIFFICULTY: u64 = 1;