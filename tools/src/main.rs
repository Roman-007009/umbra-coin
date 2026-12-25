//! obsidian-tools — genesis-генератор (SPEC §10).
//!
//! Usage:
//!   obsidian-tools genesis --db <chain.redb> --to <spend_pubkey_hex64> [--timestamp <ts>]
//!
//! Генезис: reward = 0 (fair launch, нет премина), miner_tx — одна tx с одним
//! выходом amount = 0 на адрес получателя (маркерный; UTXO с нулём не тратится).
//! Блок применяется к redb-базе; при повторном запуске — ошибка AlreadyExists.

use consensus::block::{Block, BlockHeader};
use consensus::constants::{
    BLOCK_VERSION, GENESIS_DIFFICULTY, GENESIS_TIMESTAMP, TX_VERSION,
};
use consensus::extra;
use consensus::merkle::merkle_root;
use consensus::tx::{Output, Transaction};
use storage::Db;

/// Собрать genesis-блок (детерминированно: без nonce/PoW-поиска, difficulty=1).
pub fn build_genesis(recipient: [u8; 32], timestamp: u64) -> Block {
    let miner = Transaction {
        version: TX_VERSION,
        unlock_time: 0,
        inputs: vec![],
        outputs: vec![Output {
            public_key: recipient,
            view_tag: 0,
            amount: 0, // reward = 0 на height 0 (SPEC §10)
        }],
        fee: 0,
        // Эфемерный ключ — ноль; валидация требует наличия тега (SPEC §7.2).
        extra: extra::tlv(extra::TAG_EPHEMERAL_PUBKEY, &[0u8; 32]),
    };
    Block {
        header: BlockHeader {
            version: BLOCK_VERSION,
            prev_hash: [0u8; 32],
            merkle_root: merkle_root(&[miner.txid()]),
            timestamp,
            difficulty: GENESIS_DIFFICULTY,
            nonce: [0; 8],
        },
        miner_tx: miner,
        txs: vec![],
    }
}

fn hex_encode(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{:02x}", b)).collect()
}

fn hex_decode(s: &str) -> Result<[u8; 32], String> {
    if s.len() != 64 {
        return Err(format!("ожидалось 64 hex-символа, получено {}", s.len()));
    }
    let mut out = [0u8; 32];
    for i in 0..32 {
        out[i] = u8::from_str_radix(&s[i * 2..i * 2 + 2], 16)
            .map_err(|_| format!("не hex: {}", &s[i * 2..i * 2 + 2]))?;
    }
    Ok(out)
}

fn usage() -> ! {
    eprintln!(
        "obsidian-tools — утилиты Obsidian\n\
         \n\
         commands:\n\
         \x20 genesis --db <chain.redb> --to <spend_pubkey_hex64> [--timestamp <ts>]\n\
         \x20   создать genesis-блок и применить его к базе"
    );
    std::process::exit(2);
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let cmd = args.first().map(|s| s.as_str()).unwrap_or("");
    match cmd {
        "genesis" => cmd_genesis(&args[1..]),
        _ => usage(),
    }
}

fn cmd_genesis(args: &[String]) {
    let mut db_path: Option<String> = None;
    let mut to: Option<String> = None;
    let mut timestamp: Option<u64> = None;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--db" => {
                db_path = args.get(i + 1).cloned();
                i += 2;
            }
            "--to" => {
                to = args.get(i + 1).cloned();
                i += 2;
            }
            "--timestamp" => {
                timestamp = args.get(i + 1).and_then(|s| s.parse().ok());
                i += 2;
            }
            other => {
                eprintln!("genesis: неизвестный аргумент: {}", other);
                std::process::exit(2);
            }
        }
    }

    let db_path = db_path.expect("--db обязателен");
    let to = to.expect("--to обязателен (spend public key, 64 hex)");
    let recipient = hex_decode(&to).unwrap_or_else(|e| {
        eprintln!("genesis: {}: {}", to, e);
        std::process::exit(2);
    });
    let ts = timestamp.unwrap_or(GENESIS_TIMESTAMP);

    let db = Db::open(std::path::Path::new(&db_path)).expect("не удалось открыть базу");
    let block = build_genesis(recipient, ts);
    match db.apply_block(&block) {
        Ok(()) => {
            println!("genesis применён:");
            println!("  block_id:   {}", hex_encode(&block.block_id()));
            println!("  timestamp:  {}", ts);
            println!("  db:         {}", db_path);
        }
        Err(e) => {
            eprintln!("genesis: {}", e);
            std::process::exit(1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn genesis_block_is_deterministic_and_valid() {
        let recipient = [0xAB; 32];
        let b1 = build_genesis(recipient, GENESIS_TIMESTAMP);
        let b2 = build_genesis(recipient, GENESIS_TIMESTAMP);
        assert_eq!(b1.block_id(), b2.block_id());
        // Сериализация roundtrip.
        let bytes = b1.to_bytes();
        let parsed = Block::from_bytes(&bytes).unwrap();
        assert_eq!(parsed.block_id(), b1.block_id());
        // Height 0 → награда 0 (emission(0, 0) == 0).
        assert_eq!(b1.miner_tx.outputs[0].amount, 0);
        assert_eq!(b1.total_fees(), 0);
    }

    #[test]
    fn genesis_applies_to_fresh_db_and_rejects_double() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("genesis.redb");
        let db = Db::open(&path).unwrap();
        let block = build_genesis([0xCD; 32], GENESIS_TIMESTAMP);
        db.apply_block(&block).unwrap();
        // Повторный запуск — AlreadyExists.
        assert!(matches!(
            db.apply_block(&block),
            Err(storage::Error::AlreadyExists(_))
        ));
        let head = db.head().unwrap().unwrap();
        assert_eq!(head.height, 0);
        assert_eq!(head.id, block.block_id());
    }
}