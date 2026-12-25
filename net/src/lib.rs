//! net — P2P-протокол Obsidian (SPEC §8).
//!
//! Фрейминг: длина (u32 LE) + payload. Payload: u8-тег сообщения + поля
//! каноничным little-endian (тот же стиль, что у блоков/tx).
//!
//! Сообщения:
//!   GetInfo          → Info
//!   GetBlocks(start, count) → Blocks
//!   NewBlock         (сериализованный блок)
//!   GetTx(txid)      → Tx
//!   NewTx            (сериализованная tx)

pub mod protocol;
pub mod service;

pub use protocol::{Message, MAX_MSG_BYTES};
pub use service::{load_or_create_identity, parse_multiaddr, spawn, Command, P2p, P2pHandle};

/// Ошибки нет-слоя.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("некорректное сообщение протокола: {0}")]
    Invalid(&'static str),
    #[error("сообщение больше {0} байт")]
    TooLarge(usize),
    #[error("I/O: {0}")]
    Io(String),
}

pub type Result<T> = std::result::Result<T, Error>;