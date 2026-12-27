//!
//! Usage:
//!   umbra-node                        (всё само: каталог данных, seed-ноды, RPC/P2P)
//!   umbra-node --db <chain.redb> [--rpc <addr>] [--p2p <addr>]
//!                 [--peer <multiaddr>]... [--no-p2p] [--no-seeds] [--identity <path>]
//!

use std::{net::SocketAddr, path::PathBuf, sync::{Arc, Mutex}};

use node::rpc;

use consensus::mempool::Mempool;

const DEFAULT_RPC: &str = "127.0.0.1:18089";
/// P2P слушаем на всех интерфейсах, чтобы другие узлы могли подключаться к нашей ноде.
const DEFAULT_P2P: &str = "0.0.0.0:19001";

/// Seed-ноды сети (как seed-ноды в Monero): если пользователь не задал
/// ни одного `--peer`, узел подключается к ним автоматически.
const DEFAULT_SEEDS: &[&str] = &[
    "/ip4/188.120.234.84/tcp/19001",  // сервер A
    "/ip4/212.22.74.114/tcp/19001",   // сервер B
];

/// Каталог данных по умолчанию (как у Monero: ~/.bitmonero).
/// Windows: %APPDATA%\UmbraCoin, остальные: ~/.umbra
fn default_data_dir() -> PathBuf {
    #[cfg(windows)]
    let base = std::env::var("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("."));
    #[cfg(not(windows))]
    let base = std::env::var("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("."));
    #[cfg(windows)]
    return base.join("UmbraCoin");
    #[cfg(not(windows))]
    return base.join(".umbra");
}

struct Args {
    db_path: PathBuf,
    rpc_addr: SocketAddr,
    p2p_addr: SocketAddr,
    peers: Vec<String>,
    no_p2p: bool,
    no_seeds: bool,
    identity_path: PathBuf,
    mine_address: Option<String>,
    mine_interval: u64,
}

fn parse_args() -> Args {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut db_path: Option<PathBuf> = None;
    let mut rpc_addr: Option<SocketAddr> = None;
    let mut p2p_addr: Option<SocketAddr> = None;
    let mut peers: Vec<String> = Vec::new();
    let mut no_p2p = false;
    let mut no_seeds = false;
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
            "--no-seeds" => {
                no_seeds = true;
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

    // Как у Monero: без --db нода сама создаёт каталог данных и кладёт туда chain.redb.
    let db_path = db_path.unwrap_or_else(|| default_data_dir().join("chain.redb"));
    if let Some(dir) = db_path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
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
        no_seeds,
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
    eprintln!("UmbraCoin node: данные хранятся в {}", args.db_path.display());
    let db = Arc::new(
        storage::Db::open(&args.db_path)
            .unwrap_or_else(|e| fail(&format!("база {}: {}", args.db_path.display(), e))),
    );

    if db.head().ok().flatten().is_none() {
        eprintln!(
            "Сеть: локальных блоков нет — синхронизируюсь с seed-нодами. \
             Если синхронизация не идёт, создайте genesis: \
             `umbra-tools genesis --db {} --to <spend_key_hex64>`",
            args.db_path.display()
        );
    }

    let mempool = Arc::new(Mutex::new(Mempool::new()));

    let deposit_master =
        wallet::deposit::load_or_create_master(&wallet::deposit::master_path(&args.db_path))
            .unwrap_or_else(|e| fail(&format!("deposit_master: {e}")));
    let p2p_handle = if args.no_p2p {
        eprintln!("P2P выключен (--no-p2p)");
        None
    } else {
        let keypair = net::load_or_create_identity(&args.identity_path)
            .unwrap_or_else(|e| fail(&format!("идентичность: {}", e)));
        let mut bootstrap = Vec::new();
        if args.peers.is_empty() && !args.no_seeds {
            eprintln!("P2P: peer'ы не заданы, подключаюсь к seed-нодам: {}", DEFAULT_SEEDS.join(", "));
            for p in DEFAULT_SEEDS {
                bootstrap.push(
                    net::parse_multiaddr(p)
                        .unwrap_or_else(|e| fail(&format!("seed {}: {}", p, e))),
                );
            }
        } else {
            for p in &args.peers {
                bootstrap.push(
                    net::parse_multiaddr(p)
                        .unwrap_or_else(|e| fail(&format!("--peer {}: {}", p, e))),
                );
            }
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