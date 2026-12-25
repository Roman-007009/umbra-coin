//! Интеграционный тест end-to-end: два узла (два swarm + две базы) в одном процессе.
//!
//! Сценарий: обе цепи начинаются с genesis. Узел A майнит настоящий блок
//! через `node::miner::mine_block()` (реальный PoW-поиск), применяет его
//! к своей базе и ретранслирует по P2P (`broadcast_block`). Узел B должен
//! получить блок, пройти валидацию в `handle_request` и применить его:
//! высота 1, тот же block_id, блок лежит в базе B.

use std::net::{SocketAddr, TcpListener};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use consensus::block::{Block, BlockHeader};
use consensus::constants::BLOCK_VERSION;
use consensus::extra::{self, TAG_EPHEMERAL_PUBKEY};
use consensus::merkle::merkle_root;
use consensus::mempool::Mempool;
use consensus::tx::{Output, Transaction};
use libp2p::identity;
use node::miner::{mine_block, RewardTarget};
use storage::Db;

/// Свободный TCP-порт на localhost (bind :0, читаем порт, освобождаем).
fn free_port() -> u16 {
    let l = TcpListener::bind("127.0.0.1:0").expect("bind :0");
    l.local_addr().expect("local_addr").port()
}

/// Детерминированный genesis-блок (difficulty=1, PoW-тривиален).
fn genesis_block() -> Block {
    let miner = Transaction {
        version: consensus::constants::TX_VERSION,
        unlock_time: 0,
        inputs: vec![],
        outputs: vec![Output {
            public_key: [0x11; 32],
            view_tag: 0,
            amount: 0,
        }],
        fee: 0,
        extra: extra::tlv(TAG_EPHEMERAL_PUBKEY, &[0u8; 32]),
    };
    Block {
        header: BlockHeader {
            version: BLOCK_VERSION,
            prev_hash: [0; 32],
            merkle_root: merkle_root(&[miner.txid()]),
            timestamp: 1_000,
            difficulty: 1,
            nonce: [0; 8],
        },
        miner_tx: miner,
        txs: vec![],
    }
}

/// Запустить событийный цикл P2P в своём потоке с собственным рантаймом.
fn spawn_service_thread(
    db: Arc<Db>,
    mempool: Arc<Mutex<Mempool>>,
    keypair: identity::Keypair,
    listen: SocketAddr,
    bootstrap: Vec<libp2p::Multiaddr>,
) -> net::P2pHandle {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::Builder::new()
        .name("p2p-swarm".into())
        .spawn(move || {
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .expect("runtime");
            let (handle, fut) = net::spawn(db, mempool, keypair, listen, bootstrap).expect("spawn");
            let _ = tx.send(handle);
            rt.block_on(fut);
        })
        .expect("thread");
    rx.recv().expect("P2pHandle должен вернуться из потока")
}

#[test]
fn mined_block_relayed_and_applied_on_peer() {
    // --- Две базы с одинаковым genesis. ---
    let dir_a = tempfile::tempdir().expect("tempdir a");
    let dir_b = tempfile::tempdir().expect("tempdir b");
    let db_a = Arc::new(Db::open(dir_a.path().join("chain.redb")).expect("db a"));
    let db_b = Arc::new(Db::open(dir_b.path().join("chain.redb")).expect("db b"));

    let genesis = genesis_block();
    db_a.apply_block(&genesis).expect("apply genesis A");
    db_b.apply_block(&genesis).expect("apply genesis B");

    // --- Два сервиса; B бутстрапится к A. ---
    let port_a = free_port();
    let port_b = free_port();
    let listen_a: SocketAddr = ([127, 0, 0, 1], port_a).into();
    let listen_b: SocketAddr = ([127, 0, 0, 1], port_b).into();
    let kp_a = identity::Keypair::generate_ed25519();
    let kp_b = identity::Keypair::generate_ed25519();
    let addr_a = net::parse_multiaddr(&format!("/ip4/127.0.0.1/tcp/{port_a}")).expect("multiaddr");

    let mempool_a = Arc::new(Mutex::new(Mempool::new()));
    let mempool_b = Arc::new(Mutex::new(Mempool::new()));
    let handle_a = spawn_service_thread(
        Arc::clone(&db_a),
        Arc::clone(&mempool_a),
        kp_a,
        listen_a,
        vec![],
    );
    let _handle_b = spawn_service_thread(
        Arc::clone(&db_b),
        Arc::clone(&mempool_b),
        kp_b,
        listen_b,
        vec![addr_a],
    );

    // --- A майнит настоящий блок (PoW-поиск, difficulty=1 — быстро). ---
    let mined = mine_block(
        &db_a,
        &mempool_a.lock().expect("mempool a"),
        RewardTarget::Raw([0xAA; 32]),
        1_060,
    )
        .expect("майнинг блока на A");
    let block_id = mined.block.block_id();
    db_a.apply_block(&mined.block).expect("apply mined block на A");
    mempool_a
        .lock()
        .expect("mempool a")
        .remove_txs(&mined.packed_txs);
    assert_eq!(db_a.head().unwrap().unwrap().height, 1);

    // --- Ретрансляция: повторяем broadcast, пока соединение ещё строится. ---
    let bytes = mined.block.to_bytes();
    let deadline = Instant::now() + Duration::from_secs(30);
    while Instant::now() < deadline {
        handle_a.broadcast_block(bytes.clone());
        let head_b = db_b.head().expect("head b");
        if head_b.map(|h| h.height >= 1).unwrap_or(false) {
            break;
        }
        std::thread::sleep(Duration::from_millis(300));
    }

    // --- B применил блок: высота 1, тот же id, блок в базе. ---
    let head_a = db_a.head().unwrap().unwrap();
    let head_b = db_b.head().expect("голова B").expect("B должен синхронизироваться за 30 с");
    assert_eq!(head_b.height, 1, "высота B должна стать 1 (получено {})", head_b.height);
    assert_eq!(head_b.id, head_a.id, "головы A и B должны совпадать");
    assert_eq!(db_b.block_at(1).unwrap().unwrap().block_id(), block_id);

    println!("тест пройден: майнутый блок A ретранслирован и применён на B (id {block_id:x?})");
}