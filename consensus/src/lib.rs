//! consensus — правила цепи: tx/block v1, эмиссия, difficulty, валидация (SPEC §3–§7).

pub mod block;
pub mod constants;
pub mod difficulty;
pub mod emission;
pub mod error;
pub mod extra;
pub mod merkle;
pub mod mempool;
pub mod pow;
pub mod tx;
pub mod validate;