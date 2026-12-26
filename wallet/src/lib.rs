//!
//!

pub mod account;
pub mod deposit;
pub mod scan;
pub mod seed;
pub mod send;

use thiserror::Error;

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

pub type Result<T> = std::result::Result<T, Error>;
