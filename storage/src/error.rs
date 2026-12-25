//! Ошибки хранилища.

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("db: {0}")]
    Db(String),
    #[error("commit: {0}")]
    Commit(String),
    #[error("блок {0:x?} уже есть в базе")]
    AlreadyExists([u8; 32]),
    #[error("prev_hash блока не совпадает с головой")]
    BadPrevHash,
    #[error("key image {0:x?} уже был использован")]
    DuplicateKeyImage([u8; 32]),
    #[error("utxo {0:x?}:{1} не найден")]
    UtxoNotFound([u8; 32], u32),
    #[error("parse: {0}")]
    Parse(String),
}

/// Хелпер: любую внешнюю ошибку превращаем в Db(String) (у redb ошибки с лайфтаймами).
pub(crate) fn db<E: std::fmt::Display>(e: E) -> Error {
    Error::Db(e.to_string())
}

pub type Result<T> = std::result::Result<T, Error>;