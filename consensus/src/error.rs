//! Ошибки consensus (парсинг + валидация).

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("parse: {0}")]
    Parse(&'static str),

    #[error("неизвестная версия {0}")]
    BadVersion(u8),

    #[error("пустые inputs/outputs")]
    EmptyInputsOutputs,

    #[error("баланс не сходится: входы={r#in} выходы={out} fee={fee}")]
    BadBalance { r#in: u64, out: u64, fee: u64 },

    #[error("дубль key image")]
    DuplicateKeyImage,

    #[error("кольцо длиной {0}, ожидалось {1}")]
    BadRingSize(usize, usize),

    #[error("кольцо не отсортировано (каноничность)")]
    RingNotSorted,

    #[error("clsag длиной {0}, ожидалось {1}")]
    BadClsagLen(usize, usize),

    #[error("в extra нет эфемерного публичного ключа R")]
    MissingEphemeralKey,

    #[error("невалидный публичный ключ в кольце/выходе")]
    BadPublicKey,

    #[error("меркл-рут не совпадает")]
    BadMerkleRoot,

    #[error("награда майнера {0} не совпадает с ожидаемой {1}")]
    BadMinerReward(u64, u64),

    #[error("miner_tx не первая или имеет inputs")]
    BadMinerTx,

    #[error("timestamp слишком в будущем: +{0} с")]
    FutureTimestamp(u64),

    #[error("prev_hash не совпадает с головой")]
    BadPrevHash,

    #[error("PoW не пройден: hash превышает target")]
    BadPow,

    #[error("превышен лимит блока")]
    BlockLimitExceeded,
}

pub type Result<T> = std::result::Result<T, Error>;