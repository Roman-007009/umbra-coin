//! Интеграционный тест: два P2P-сервиса (swarm) в одном процессе.
//!
//! Сценарий: у узла A цепь из 3 блоков (genesis + 2), у узла B — только
//! genesis. B запускается с bootstrap-адресом A. Ожидаем: B подключается,
//! получает Info (высота 2 > нашей 0), запрашивает и применяет блоки 1–2,
//! его голова совпадает с головой A.

use std::net::{SocketAddr, TcpListener};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use consensus::block::{Block, BlockHeader};
use consensus::constants::{BLOCK_VERSION, CLSAG_LEN, RING_SIZE, TX_VERSION};
use consensus::extra::{self, TAG_EPHEMERAL_PUBKEY};
use consensus::merkle::merkle_root;
use consensus::mempool::Mempool;
use consensus::tx::{Input, Output, Transaction};
use libp2p::identity;
use storage::Db;

/// Свободный TCP-порт на localhost (bind :0, читаем порт, освобождаем).
fn free_port() -> u16 {
    let l = TcpListener::bind("127.0.0.1:0").expect("bind :0");
    l.local_addr().expect("local_addr").port()
}

/// Простая miner_tx с одним выходом amount (валидация на Storage не влияет).
fn miner_tx(amount: u64) -> Transaction {
    Transaction {
        version: TX_VERSION,
        unlock_time: 0,
        inputs: vec![],
        outputs: vec![Output {
            public_key: [0x11; 32],
            view_tag: 0,
            amount,
        }],
        fee: 0,
        extra: extra::tlv(TAG_EPHEMERAL_PUBKEY, &[0u8; 32]),
    }
}

/// Собрать блок: miner_tx один, обычные tx отсутствуют.
fn make_block(prev: [u8; 32], timestamp: u64, amount: u64) -> Block {
    let miner = miner_tx(amount);
    let leaves = vec![miner.txid()];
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
        txs: vec![],
    }
}

/// Запустить событийный цикл в своём потоке с собственным рантаймом.
/// Возвращает ручку P2p (JoinHandle потока детачится; после теста процесс завершится).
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

/// «Валидная» tx для dev-проверок consensus (как в rpc.rs): 1 вход (2000 ат.),
/// 1 выход (1990), комиссия 10, каноничный ring, нулевая CLSAG.
fn relay_tx() -> Transaction {
    Transaction {
        version: TX_VERSION,
        unlock_time: 0,
        inputs: vec![Input {
            key_image: [9; 32],
            public_key: [0; 32],
            amount: 2000,
            ring: (0..RING_SIZE).map(|i| [i as u8; 32]).collect(),
            clsag: vec![0; CLSAG_LEN],
        }],
        outputs: vec![Output { public_key: [0xEE; 32], view_tag: 0, amount: 1990 }],
        fee: 10,
        extra: extra::tlv(TAG_EPHEMERAL_PUBKEY, &[0; 32]),
    }
}

#[test]
fn two_swarms_bootstrap_and_sync() {
    // --- Две базы во временных каталогах. ---
    let dir_a = tempfile::tempdir().expect("tempdir a");
    let dir_b = tempfile::tempdir().expect("tempdir b");
    let db_a = Arc::new(Db::open(dir_a.path().join("chain.redb")).expect("db a"));
    let db_b = Arc::new(Db::open(dir_b.path().join("chain.redb")).expect("db b"));

    // --- Цепь A: genesis + 2 блока. Цепь B: только genesis. ---
    let genesis = make_block([0u8; 32], 1_000, 0);
    let b1 = make_block(genesis.block_id(), 1_060, 500);
    let b2 = make_block(b1.block_id(), 1_120, 600);
    for blk in [&genesis, &b1, &b2] {
        db_a.apply_block(blk).expect("apply A");
    }
    db_b.apply_block(&genesis).expect("apply B");

    assert_eq!(db_a.head().unwrap().unwrap().height, 2);
    assert_eq!(db_b.head().unwrap().unwrap().height, 0);

    // --- Два сервиса на свободных портах; B бутстрапится к A. ---
    let port_a = free_port();
    let port_b = free_port();
    let listen_a: SocketAddr = ([127, 0, 0, 1], port_a).into();
    let listen_b: SocketAddr = ([127, 0, 0, 1], port_b).into();

    let kp_a = identity::Keypair::generate_ed25519();
    let kp_b = identity::Keypair::generate_ed25519();

    let addr_a = net::parse_multiaddr(&format!("/ip4/127.0.0.1/tcp/{port_a}")).expect("multiaddr");

    let mempool_a = Arc::new(Mutex::new(Mempool::new()));
    let mempool_b = Arc::new(Mutex::new(Mempool::new()));
    let _handle_a = spawn_service_thread(Arc::clone(&db_a), mempool_a, kp_a, listen_a, vec![]);
    let _handle_b = spawn_service_thread(Arc::clone(&db_b), mempool_b, kp_b, listen_b, vec![addr_a]);

    // --- Ожидаем синхронизацию B: голова height=2 и тот же block_id. ---
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        let head_b = db_b.head().expect("head b").expect("голова B должна появиться");
        if head_b.height == 2 {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "B не синхронизировался за 30 с (высота {})",
            head_b.height
        );
        std::thread::sleep(Duration::from_millis(100));
    }

    let head_a = db_a.head().unwrap().unwrap();
    let head_b = db_b.head().unwrap().unwrap();
    assert_eq!(head_b.id, head_a.id, "головы A и B должны совпадать");

    // Блоки 1 и 2 реально лежат в базе B.
    assert_eq!(db_b.block_at(1).unwrap().unwrap().block_id(), b1.block_id());
    assert_eq!(db_b.block_at(2).unwrap().unwrap().block_id(), b2.block_id());

    println!("тест пройден: B синхронизирован с A до высоты {}", head_b.height);
    // TempDir и потоки останутся до выхода из процесса — этого достаточно.
}

#[test]
fn two_swarms_genesis_sync_from_empty_db() {
    // Регрессия: узел с ПУСТОЙ базой (genesis ещё не применён) должен
    // получить genesis-блок от сида по P2P, а не зависать с head=None.
    let dir_a = tempfile::tempdir().expect("tempdir a");
    let dir_b = tempfile::tempdir().expect("tempdir b");
    let db_a = Arc::new(Db::open(dir_a.path().join("chain.redb")).expect("db a"));
    let db_b = Arc::new(Db::open(dir_b.path().join("chain.redb")).expect("db b"));

    // У A только genesis (высота 0), у B — ничего.
    let genesis = make_block([0u8; 32], 1_000, 0);
    db_a.apply_block(&genesis).expect("apply A");
    assert!(db_b.head().expect("head b").is_none(), "B должен быть пуст до старта");

    let port_a = free_port();
    let port_b = free_port();
    let listen_a: SocketAddr = ([127, 0, 0, 1], port_a).into();
    let listen_b: SocketAddr = ([127, 0, 0, 1], port_b).into();

    let kp_a = identity::Keypair::generate_ed25519();
    let kp_b = identity::Keypair::generate_ed25519();
    let addr_a = net::parse_multiaddr(&format!("/ip4/127.0.0.1/tcp/{port_a}")).expect("multiaddr");

    let mempool_a = Arc::new(Mutex::new(Mempool::new()));
    let mempool_b = Arc::new(Mutex::new(Mempool::new()));
    let _handle_a = spawn_service_thread(Arc::clone(&db_a), mempool_a, kp_a, listen_a, vec![]);
    let _handle_b = spawn_service_thread(Arc::clone(&db_b), mempool_b, kp_b, listen_b, vec![addr_a]);

    // Ожидаем: B применяет genesis и его голова совпадает с A.
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        if db_b.head().expect("head b").is_some() {
            break;
        }
        assert!(Instant::now() < deadline, "B не получил genesis от A за 30 с");
        std::thread::sleep(Duration::from_millis(100));
    }

    let head_a = db_a.head().unwrap().unwrap();
    let head_b = db_b.head().unwrap().unwrap();
    assert_eq!(head_b.height, 0, "у B должен появиться genesis на высоте 0");
    assert_eq!(head_b.id, head_a.id, "головы A и B должны совпадать");
    assert_eq!(db_b.block_at(0).unwrap().unwrap().block_id(), genesis.block_id());

    println!("тест пройден: пустая база B получила genesis от A по P2P");
}

#[test]
fn two_swarms_tx_relay() {
    // --- Обе цепи: только genesis. B бутстрапится к A. ---
    let dir_a = tempfile::tempdir().expect("tempdir a");
    let dir_b = tempfile::tempdir().expect("tempdir b");
    let db_a = Arc::new(Db::open(dir_a.path().join("chain.redb")).expect("db a"));
    let db_b = Arc::new(Db::open(dir_b.path().join("chain.redb")).expect("db b"));
    let genesis = make_block([0u8; 32], 1_000, 0);
    db_a.apply_block(&genesis).expect("apply A");
    db_b.apply_block(&genesis).expect("apply B");

    let port_a = free_port();
    let port_b = free_port();
    let listen_a: SocketAddr = ([127, 0, 0, 1], port_a).into();
    let listen_b: SocketAddr = ([127, 0, 0, 1], port_b).into();
    let kp_a = identity::Keypair::generate_ed25519();
    let kp_b = identity::Keypair::generate_ed25519();
    let addr_a = net::parse_multiaddr(&format!("/ip4/127.0.0.1/tcp/{port_a}")).expect("multiaddr");

    let mempool_a = Arc::new(Mutex::new(Mempool::new()));
    let mempool_b = Arc::new(Mutex::new(Mempool::new()));
    let handle_a = spawn_service_thread(Arc::clone(&db_a), Arc::clone(&mempool_a), kp_a, listen_a, vec![]);
    let _handle_b = spawn_service_thread(Arc::clone(&db_b), Arc::clone(&mempool_b), kp_b, listen_b, vec![addr_a]);

    // --- A рассылает tx; B должен принять её в свой mempool по NewTx. ---
    // Повторяем broadcast, т.к. соединение Establishment ещё может строиться.
    let tx = relay_tx();
    let deadline = Instant::now() + Duration::from_secs(30);
    while Instant::now() < deadline {
        handle_a.broadcast_tx(tx.clone());
        if mempool_b.lock().expect("mempool b").contains(&tx.txid()) {
            break;
        }
        std::thread::sleep(Duration::from_millis(300));
    }
    assert!(
        mempool_b.lock().expect("mempool b").contains(&tx.txid()),
        "B не принял tx за 30 с"
    );

    // Повторный BroadcastTx не должен приводить к дублям: mempool B по-прежнему в 1 tx.
    handle_a.broadcast_tx(tx.clone());
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(mempool_b.lock().expect("mempool b").len(), 1, "дубликат tx попал в mempool B");

    println!("тест пройден: tx от A ретранслирована в mempool B");
}