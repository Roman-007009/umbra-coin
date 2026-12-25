//! End-to-end: A получает выплату → сканит → отправляет B приватно →
//! блок с tx применяется → B сканит и видит зачисление.
//!
//! Схема блоков (apply_block валидацию НЕ делает, но держим tx валидными):
//! - h=0 genesis: miner-выход [0xEE;32] amount=0;
//! - h=1: miner платит A 2000 + 15 filler-выходов по 100 (emission(1)=3500);
//! - h=2: tx от A к B (500 + fee 10), miner-выход 3510.

use consensus::emission::emission_atoms;
use consensus::block::{Block, BlockHeader};
use consensus::constants::*;
use consensus::extra::{self, TAG_EPHEMERAL_PUBKEY};
use consensus::merkle::merkle_root;
use consensus::tx::{Output, Transaction};
use crypto_core::stealth::{create_stealth, PublicAddress};
use rand::rngs::OsRng;
use storage::Db;
use wallet::account::Account;
use wallet::scan;
use wallet::send;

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
fn end_to_end_a_pays_b() {
    let dir = tempfile::tempdir().unwrap();
    let db = Db::open(dir.path().join("wallet.redb")).unwrap();

    // -- h=0: genesis -------------------------------------------------------
    let g_miner = miner_tx(
        vec![Output { public_key: [0xEE; 32], view_tag: 0, amount: 0 }],
        &[[0u8; 32]],
    );
    let genesis = block([0u8; 32], GENESIS_TIMESTAMP, g_miner, vec![]);
    db.apply_block(&genesis).unwrap();

    // -- аккаунты -----------------------------------------------------------
    let a = Account::generate();
    let b = Account::generate();

    // save/load roundtrip: секреты переживают файл.
    let path = dir.path().join("a.key");
    a.save(&path).unwrap();
    let a2 = Account::load(&path).unwrap();
    assert_eq!(a2.address(), a.address(), "save/load сохраняет адрес");
    assert_eq!(
        a2.private().to_secret_bytes(),
        a.private().to_secret_bytes()
    );

    // -- h=1: выплата A + filler-выходы для пула колец ----------------------
    let so_a = create_stealth(&a.address(), &mut OsRng).unwrap();
    let filler_pubs: Vec<[u8; 32]> = (0..15)
        .map(|_| {
            let addr = Account::generate().address();
            addr.spend
        })
        .collect();
    let mut outputs = vec![Output {
        public_key: so_a.stealth_public,
        view_tag: so_a.view_tag,
        amount: 2000,
    }];
    let mut rs: Vec<[u8; 32]> = vec![so_a.r_public];
    for p in &filler_pubs {
        outputs.push(Output { public_key: *p, view_tag: 0, amount: 100 });
        rs.push([0u8; 32]); // dummy R: чужие выходы при скане просто отсеиваются
    }
    let fund_miner = miner_tx(outputs, &rs);
    let fund = block(genesis.block_id(), GENESIS_TIMESTAMP + 1, fund_miner, vec![]);
    db.apply_block(&fund).unwrap();

    // -- скан A: видит 2000 аттомов ------------------------------------------
    let a_outputs = scan::scan_account(&db, a.private(), 0).unwrap();
    assert_eq!(a_outputs.len(), 1, "A видит ровно один выход");
    assert_eq!(a_outputs[0].amount, 2000);
    assert_eq!(scan::balance(&db, &a_outputs).unwrap(), 2000);

    // -- A → B: 500 + fee 10, сдача 1490 назад A -----------------------------
    let tx = send::build_transaction(&db, &a, &b.address(), 500, 10, &mut OsRng).unwrap();
    assert_eq!(tx.inputs.len(), 1);
    assert_eq!(tx.outputs.len(), 2, "выход получателю + сдача");
    assert_eq!(tx.outputs[0].amount, 500);
    assert_eq!(tx.outputs[1].amount, 1490);
    assert_eq!(tx.fee, 10);
    assert_eq!(tx.output_sum() + tx.fee, tx.input_sum(), "баланс tx сходится");
    // Кольцо: RING_SIZE ключей, отсортировано, содержит настоящий.
    assert_eq!(tx.inputs[0].ring.len(), RING_SIZE);
    assert!(tx.inputs[0].ring.windows(2).all(|w| w[0] < w[1]));
    assert!(tx.inputs[0].ring.contains(&tx.inputs[0].public_key));

    // Недостаточно средств.
    assert!(matches!(
        send::build_transaction(&db, &a, &b.address(), 100_000, 10, &mut OsRng),
        Err(wallet::Error::InsufficientFunds { .. })
    ));

    // -- h=2: блок с tx от A -------------------------------------------------
    let ki = tx.inputs[0].key_image;
    let miner2 = miner_tx(
        vec![Output { public_key: [0xDD; 32], view_tag: 0, amount: emission_atoms(2) + 10 }],
        &[[0u8; 32]],
    );
    let b2 = block(fund.block_id(), GENESIS_TIMESTAMP + 2, miner2, vec![tx]);
    db.apply_block(&b2).unwrap();

    // -- B сканит и видит зачисление -----------------------------------------
    let b_outputs = scan::scan_account(&db, b.private(), 0).unwrap();
    assert_eq!(b_outputs.len(), 1, "B видит ровно одно зачисление");
    assert_eq!(b_outputs[0].amount, 500);
    assert_eq!(scan::balance(&db, &b_outputs).unwrap(), 500);

    // -- A: исходная монета потрачена, сдача видна ---------------------------
    let a_outputs2 = scan::scan_account(&db, a.private(), 0).unwrap();
    assert_eq!(a_outputs2.len(), 2, "A видит исходную монету + сдачу");
    assert_eq!(scan::balance(&db, &a_outputs2).unwrap(), 1490);

    // Ключевые образцы помечены потраченными.
    assert!(db.is_key_image_spent(&ki).unwrap());

    // Публичные адреса A и B различны и не совпадают с filler-ключами.
    assert_ne!(a.address().spend, b.address().spend);
    let _: &PublicAddress = &a.address();
}

#[test]
fn account_load_rejects_garbage() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("bad.key");
    std::fs::write(&path, [7u8; 10]).unwrap(); // не 64 байта
    assert!(Account::load(&path).is_err());
    std::fs::write(&path, [0u8; 64]).unwrap(); // каноничны, но проверим roundtrip
    let acc = Account::load(&path).unwrap();
    assert_eq!(acc.private().to_secret_bytes(), [0u8; 64]);
}