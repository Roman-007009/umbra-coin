//! obsidian-node — демон Obsidian: хранение, валидация, RPC, P2P (Fase 3).
//!
//! Usage:
//!   obsidian-node --db <chain.redb> [--rpc <addr>] [--p2p <addr>]
//!                 [--peer <multiaddr>]... [--no-p2p] [--identity <path>]
//!
//! База должна содержать genesis (создать: obsidian-tools genesis …).
//! P2P: ed25519-идентичность хранится в файле рядом с базой (<db>.identity).
//! Каждый --peer — bootstrap-адрес вида /ip4/1.2.3.4/tcp/19001.

use std::{net::SocketAddr, path::PathBuf, sync::{Arc, Mutex}};

use node::rpc;

use consensus::mempool::Mempool;

const DEFAULT_RPC: &str = "127.0.0.1:18089";
const DEFAULT_P2P: &str = "127.0.0.1:19001";

struct Args {
    db_path: PathBuf,
    rpc_addr: SocketAddr,
    p2p_addr: SocketAddr,
    peers: Vec<String>,
    no_p2p: bool,
    identity_path: PathBuf,
    /// Авто-майнинг: адрес для наград (32 hex raw spend-pubkey или 64 hex view||spend).
    mine_address: Option<String>,
    /// Интервал авто-майнинга в секундах.
    mine_interval: u64,
}

fn parse_args() -> Args {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut db_path: Option<PathBuf> = None;
    let mut rpc_addr: Option<SocketAddr> = None;
    let mut p2p_addr: Option<SocketAddr> = None;
    let mut peers: Vec<String> = Vec::new();
    let mut no_p2p = false;
    let mut identity_path: Option<PathBuf> = None;
    let mut mine_address: Option<String> = None;
    let mut mine_interval: u64 = 60;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--db" => {
                db_path = args.get(i + 1).map(PathBuf::from);
                i += 2;
            }
            "--rpc" => {
                let v = args.get(i + 1).map(String::as_str).unwrap_or("");
                rpc_addr = Some(parse_addr(v)
                    .unwrap_or_else(|| fail(&format!("--rpc: неверный адрес «{v}» (ожидается ip:port или порт)"))));
                i += 2;
            }
            "--p2p" => {
                let v = args.get(i + 1).map(String::as_str).unwrap_or("");
                p2p_addr = Some(parse_addr(v)
                    .unwrap_or_else(|| fail(&format!("--p2p: неверный адрес «{v}» (ожидается ip:port или порт)"))));
                i += 2;
            }
            "--peer" => {
                if let Some(p) = args.get(i + 1) {
                    peers.push(p.clone());
                }
                i += 2;
            }
            "--identity" => {
                identity_path = args.get(i + 1).map(PathBuf::from);
                i += 2;
            }
            "--no-p2p" => {
                no_p2p = true;
                i += 1;
            }
            "--mine" => {
                mine_address = args.get(i + 1).cloned();
                i += 2;
            }
            "--mine-interval" => {
                mine_interval = args
                    .get(i + 1)
                    .and_then(|s| s.parse().ok())
                    .unwrap_or_else(|| fail("--mine-interval: нужно число секунд"));
                i += 2;
            }
            other => {
                eprintln!("node: неизвестный аргумент: {}", other);
                std::process::exit(2);
            }
        }
    }

    let db_path = db_path.expect("--db обязателен");
    // Идентичность по умолчанию рядом с базой: chain.redb -> chain.identity
    let identity_path = identity_path.unwrap_or_else(|| {
        let mut p = db_path.clone();
        p.set_extension("identity");
        p
    });

    Args {
        db_path,
        rpc_addr: rpc_addr.unwrap_or_else(default_rpc),
        p2p_addr: p2p_addr.unwrap_or_else(default_p2p),
        peers,
        no_p2p,
        identity_path,
        mine_address,
        mine_interval,
    }
}

fn default_rpc() -> SocketAddr {
    DEFAULT_RPC.parse().expect("валиный addr")
}

fn default_p2p() -> SocketAddr {
    DEFAULT_P2P.parse().expect("валиный addr")
}

/// Разбор адреса: полная форма «ip:port» или только порт («18090» → 127.0.0.1:18090).
fn parse_addr(s: &str) -> Option<SocketAddr> {
    if let Ok(addr) = s.parse::<SocketAddr>() {
        return Some(addr);
    }
    if let Ok(port) = s.parse::<u16>() {
        return format!("127.0.0.1:{port}").parse().ok();
    }
    None
}

#[tokio::main]
async fn main() {
    let args = parse_args();
    let db = Arc::new(
        storage::Db::open(&args.db_path)
            .unwrap_or_else(|e| fail(&format!("база {}: {}", args.db_path.display(), e))),
    );

    if db.head().ok().flatten().is_none() {
        eprintln!(
            "предупреждение: genesis отсутствует. База пуста — запустите \
             `obsidian-tools genesis --db {} --to <spend_key_hex64>`",
            args.db_path.display()
        );
    }

    // Mempool: общие транзакции для RPC и P2P (Fase 5).
    let mempool = Arc::new(Mutex::new(Mempool::new()));

    // Мастер-секрет депозитных адресов: создаётся при первом запуске, лежит
    // рядом с базой в <db>.deposit_master; используется методом get_deposits_address.
    let deposit_master =
        wallet::deposit::load_or_create_master(&wallet::deposit::master_path(&args.db_path))
            .unwrap_or_else(|e| fail(&format!("deposit_master: {e}")));
    // P2P-сервис (libp2p): идентичность + слушающий адрес + bootstrap-пиры.
    let p2p_handle = if args.no_p2p {
        eprintln!("P2P выключен (--no-p2p)");
        None
    } else {
        let keypair = net::load_or_create_identity(&args.identity_path)
            .unwrap_or_else(|e| fail(&format!("идентичность: {}", e)));
        let mut bootstrap = Vec::new();
        for p in &args.peers {
            bootstrap.push(
                net::parse_multiaddr(p)
                    .unwrap_or_else(|e| fail(&format!("--peer {}: {}", p, e))),
            );
        }
        let (handle, fut) = net::spawn(
            Arc::clone(&db),
            Arc::clone(&mempool),
            keypair,
            args.p2p_addr,
            bootstrap,
        )
        .unwrap_or_else(|e| fail(&format!("P2P: {}", e)));
        eprintln!("P2P: слушаю на {}, peer_id {}", args.p2p_addr, handle.local_peer_id);
        tokio::spawn(fut);
        Some(handle)
    };

    let app_state = rpc::AppState {
        db: Arc::clone(&db),
        mempool: Arc::clone(&mempool),
        p2p: p2p_handle,
        deposit_master,
    };

    // Авто-майнинг (--mine): фоновая задача майнит блок с наградой на указанный
    // адрес через заданный интервал. Это наполняет цепь выходами, необходимыми
    // для транзакций (ring size 16), и выдаёт награды владельцу узла.
    if let Some(addr) = args.mine_address {
        let interval = args.mine_interval.max(1);
        eprintln!("авто-майнинг: адрес {addr}, интервал {interval}s");
        let st = app_state.clone();
        tokio::spawn(async move {
            let mut ticker = tokio::time::interval(std::time::Duration::from_secs(interval));
            loop {
                ticker.tick().await;
                match rpc::mine_block_local(&st, &addr) {
                    Ok(h) => eprintln!("авто-майнинг: блок, высота {h}"),
                    Err(e) => eprintln!("авто-майнинг: {e}"),
                }
            }
        });
    }

    let app = rpc::router(app_state);
    let listener = tokio::net::TcpListener::bind(args.rpc_addr)
        .await
        .unwrap_or_else(|e| fail(&format!("RPC bind {}: {}", args.rpc_addr, e)));
    eprintln!("RPC: http://{}", args.rpc_addr);
    axum::serve(listener, app)
        .await
        .unwrap_or_else(|e| fail(&format!("RPC serve: {}", e)));
}

fn fail(msg: &str) -> ! {
    eprintln!("node: {}", msg);
    std::process::exit(1);
}