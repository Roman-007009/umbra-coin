//! CLI-level end-to-end: реальный бинарник obsidian-wallet.
//!
//! Сценарий (критерий Fase 4, PLAN.md):
//! 1. CLI `generate` создаёт аккаунты A и B;
//! 2. тест строит genesis + блок-выплату A (через библиотеку);
//! 3. CLI `scan`/`balance` видят 2000 ат. у A;
//! 4. CLI `send` переводит 500 ат. B (dev-режим: блок применяется локально);
//! 5. CLI `balance` у B показывает 500, у A — сдачу 1490.

use std::process::Command;

use consensus::block::{Block, BlockHeader};
use consensus::constants::*;
use consensus::extra::{self, TAG_EPHEMERAL_PUBKEY};
use consensus::merkle::merkle_root;
use consensus::tx::{Output, Transaction};
use crypto_core::stealth::{create_stealth, PublicAddress};
use rand::rngs::OsRng;
use storage::Db;

/// Путь к собранному бинарнику (cargo подставляет автоматически).
const BIN: &str = env!("CARGO_BIN_EXE_obsidian-wallet");

/// Запустить CLI; при ненулевом коде выхода — паника с текстом ошибки.
fn run(args: &[&str]) -> String {
    let out = Command::new(BIN).args(args)
        .output()
        .expect("не удалось запустить obsidian-wallet");
    let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    assert!(
        out.status.success(),
        "CLI упал (код {:?})\nstdout: {stdout}\nstderr: {stderr}",
        out.status.code()
    );
    stdout
}

/// Запустить CLI, ожидая ненулевой код выхода; вернуть stderr.
fn run_fail(args: &[&str]) -> String {
    let out = Command::new(BIN).args(args)
        .output()
        .expect("не удалось запустить obsidian-wallet");
    assert!(
        !out.status.success(),
        "CLI должен был упасть, но завершился успехом"
    );
    String::from_utf8_lossy(&out.stderr).into_owned()
}

/// Разобрать вывод `generate`/`address` и собрать PublicAddress.
fn parse_address(out: &str) -> PublicAddress {
    let mut view = None;
    let mut spend = None;
    for line in out.lines() {
        if let Some(rest) = line.strip_prefix("view:") {
            view = Some(hex32(rest.trim()));
        }
        if let Some(rest) = line.strip_prefix("spend:") {
            spend = Some(hex32(rest.trim()));
        }
    }
    PublicAddress {
        view: view.expect("в выводе нет view"),
        spend: spend.expect("в выводе нет spend"),
    }
}

fn hex32(s: &str) -> [u8; 32] {
    assert_eq!(s.len(), 64, "ожидалось 64 hex-символа: {s}");
    let mut out = [0u8; 32];
    for (i, chunk) in s.as_bytes().chunks(2).enumerate() {
        out[i] = u8::from_str_radix(std::str::from_utf8(chunk).unwrap(), 16).unwrap();
    }
    out
}

fn hex_full(addr: &PublicAddress) -> String {
    let mut v = Vec::new();
    v.extend_from_slice(&addr.view);
    v.extend_from_slice(&addr.spend);
    v.iter().map(|b| format!("{b:02x}")).collect()
}

fn miner_tx(outputs: Vec<Output>, rs: &[[u8; 32]]) -> Transaction {
    let mut extra = Vec::new();
    for r in rs {
        extra.extend_from_slice(&extra::tlv(TAG_EPHEMERAL_PUBKEY, r));
    }
    Transaction {
        version: TX_VERSION,
        unlock_time: 0,
        inputs: vec![],
        outputs,
        fee: 0,
        extra,
    }
}

fn block(prev: [u8; 32], timestamp: u64, miner: Transaction, txs: Vec<Transaction>) -> Block {
    let mut leaves = vec![miner.txid()];
    leaves.extend(txs.iter().map(|t| t.txid()));
    Block {
        header: BlockHeader {
            version: BLOCK_VERSION,
            prev_hash: prev,
            merkle_root: merkle_root(&leaves),
            timestamp,
            difficulty: 1,
            nonce: [0; 8],
        },
        miner_tx: miner,
        txs,
    }
}

#[test]
fn cli_end_to_end_a_pays_b() {
    let dir = tempfile::tempdir().unwrap();
    let db_path = dir.path().join("chain.redb");
    let a_key = dir.path().join("a.key");
    let b_key = dir.path().join("b.key");
    let dbp = db_path.to_str().unwrap().to_string();
    let ak = a_key.to_str().unwrap().to_string();
    let bk = b_key.to_str().unwrap().to_string();

    // -- 1. аккаунты A и B через CLI -----------------------------------------
    let a_out = run(&["generate", "--wallet", &ak]);
    let b_out = run(&["generate", "--wallet", &bk]);
    let a_addr = parse_address(&a_out);
    let b_addr = parse_address(&b_out);
    assert_ne!(a_addr.spend, b_addr.spend);
    // Повторный generate поверх существующего файла отказывает.
    let err = run_fail(&["generate", "--wallet", &ak]);
    assert!(err.contains("уже существует"), "duplicate generate: {err}");
    // address() повторяет адрес из generate.
    let a_addr2 = parse_address(&run(&["address", "--wallet", &ak]));
    assert_eq!(a_addr2.spend, a_addr.spend);

    // -- 2. genesis + выплата A (через библиотеку, затем закрыть db) ---------
    {
        let db = Db::open(&db_path).unwrap();
        let g_miner = miner_tx(
            vec![Output { public_key: [0xEE; 32], view_tag: 0, amount: 0 }],
            &[[0u8; 32]],
        );
        let genesis = block([0u8; 32], GENESIS_TIMESTAMP, g_miner, vec![]);
        db.apply_block(&genesis).unwrap();

        let so_a = create_stealth(&a_addr, &mut OsRng).unwrap();
        let mut outputs = vec![Output {
            public_key: so_a.stealth_public,
            view_tag: so_a.view_tag,
            amount: 2000,
        }];
        let mut rs: Vec<[u8; 32]> = vec![so_a.r_public];
        for _ in 0..15 {
            // filler-выходы для пула колец (>= RING_SIZE).
            outputs.push(Output { public_key: [rand::random::<u8>(); 32], view_tag: 0, amount: 100 });
            rs.push([0u8; 32]);
        }
        // Уникальные публичные ключи filler'ов: пересчёт через generate не нужен —
        // валидация apply_block ключи не проверяет, а ring-пул дедуплицируется.
        let fund_miner = miner_tx(outputs, &rs);
        let fund = block(genesis.block_id(), GENESIS_TIMESTAMP + 1, fund_miner, vec![]);
        db.apply_block(&fund).unwrap();
    } // db закрыт — CLI может открыть файл.

    // -- 3. CLI scan/balance видят выплату A ----------------------------------
    let scan_out = run(&["scan", "--db", &dbp, "--wallet", &ak]);
    assert!(scan_out.contains("2000"), "scan должен показывать 2000 ат.: {scan_out}");
    let bal_out = run(&["balance", "--db", &dbp, "--wallet", &ak]);
    assert!(bal_out.contains("2000 ат."), "balance A: {bal_out}");

    // -- 4. CLI send: A → B, 500 ат. ------------------------------------------
    let b_hex = hex_full(&b_addr);
    let send_out = run(&[
        "send", "--db", &dbp, "--wallet", &ak,
        "--to", &b_hex, "--amount", "500", "--fee", "10",
    ]);
    assert!(send_out.contains("txid:"), "send должен напечатать txid: {send_out}");

    // -- 5. B видит зачисление, A — сдачу --------------------------------------
    let b_bal = run(&["balance", "--db", &dbp, "--wallet", &bk]);
    assert!(b_bal.contains("500 ат."), "balance B после перевода: {b_bal}");
    let a_bal = run(&["balance", "--db", &dbp, "--wallet", &ak]);
    assert!(a_bal.contains("1490 ат."), "balance A (сдача) после перевода: {a_bal}");

    // -- отказ: больше, чем есть ------------------------------------------------
    let err = run_fail(&[
        "send", "--db", &dbp, "--wallet", &ak,
        "--to", &b_hex, "--amount", "100000",
    ]);
    assert!(err.contains("нет средств"), "ожидался отказ по средствам: {err}");
}