//! wallet — кошелёк OBSD (Fase 4): аккаунт, скан цепи, построение tx.
//!
//! Слой поверх crypto-core / consensus / storage:
//! - `account` — приватный адрес (view/spend) и его персистентность;
//! - `scan` — поиск выходов, принадлежащих аккаунту (view key + view_tag);
//! - `send` — выбор монет, кольца RING_SIZE, скрытые выходы, fee.
//!
//! Соглашение wallet↔consensus: i-й TAG_EPHEMERAL_PUBKEY в extra
//! соответствует i-му выходу (порядок совпадает).

pub mod account;
pub mod deposit;
pub mod scan;
pub mod seed;
pub mod send;

use thiserror::Error;

/// Ошибки кошелька.
#[derive(Debug, Error)]
pub enum Error {
    #[error("хранилище: {0}")]
    Storage(#[from] storage::Error),

    #[error("консенсус: {0}")]
    Consensus(#[from] consensus::error::Error),

    #[error("нет средств: доступно {have} атомов, нужно {need}")]
    InsufficientFunds { have: u64, need: u64 },

    #[error("цепь пуста: нет ни одного блока")]
    EmptyChain,

    #[error("крипто: невалидная точка, ключ или арифметика")]
    Crypto,

    #[error("кошелёк: {0}")]
    Wallet(&'static str),

    #[error("seed-фраза: {0}")]
    Seed(String),
}

/// Результат операций кошелька.
pub type Result<T> = std::result::Result<T, Error>;
