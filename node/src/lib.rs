//! obsidian-node — библиотека: модули майнинга и RPC.
//!
//! Бинарник `obsidian-node` (main.rs) использует эти модули; lib-таргет
//! нужен интеграционным тестам (node/tests/), которые майнят блоки и
//! гоняют их по P2P между двумя swarm'ами.

pub mod miner;
pub mod rpc;