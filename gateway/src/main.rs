use std::net::SocketAddr;

use gateway::config::Config;
use gateway::proxy::{self, GwState};
use gateway::ratelimit::RateLimiter;

fn arg_value(args: &[String], name: &str) -> Option<String> {
    args.iter()
        .position(|a| a == name)
        .and_then(|i| args.get(i + 1).cloned())
}

#[tokio::main]
async fn main() {
    let args: Vec<String> = std::env::args().collect();
    let config_path = arg_value(&args, "--config")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::PathBuf::from("gateway.json"));

    let cfg = match Config::load(&config_path) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("ошибка конфига: {e}");
            std::process::exit(2);
        }
    };

    let state = GwState {
        cfg: std::sync::Arc::new(cfg.clone()),
        http: gateway::upstream::client(),
        limiter: std::sync::Arc::new(RateLimiter::new()),
        tx_tracker: std::sync::Arc::new(gateway::txwatch::TxTracker::new()),
        invoices: gateway::invoices::InvoiceStore::new(),
    };
    let app = proxy::router(state.clone());

    // Периодическая очистка устаревших записей rate-limit.
    let limiter = state.limiter.clone();
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(std::time::Duration::from_secs(300)).await;
            limiter.cleanup(RateLimiter::now_secs());
        }
    });

    // Диспетчер вебхуков — только если подписчики настроены.
    if !cfg.webhooks.is_empty() {
        let wcfg = cfg.clone();
        let http = state.http.clone();
        let tracker = state.tx_tracker.clone();
        tokio::spawn(async move { gateway::webhooks::run(wcfg, http, tracker).await });
    }

    // Монитор инвойсов: опрос pending-платежей, callback'и, истечение TTL.
    {
        let icfg = cfg.clone();
        let http = state.http.clone();
        let store = state.invoices.clone();
        tokio::spawn(async move { gateway::invoices::run_monitor(icfg, http, store).await });
    }

    let addr: SocketAddr = match cfg.listen.parse() {
        Ok(a) => a,
        Err(e) => {
            eprintln!("некорректный адрес listen '{}': {e}", cfg.listen);
            std::process::exit(2);
        }
    };
    let listener = match tokio::net::TcpListener::bind(addr).await {
        Ok(l) => l,
        Err(e) => {
            eprintln!("не удалось занять адрес {addr}: {e}");
            std::process::exit(1);
        }
    };
    println!("obsidian-gateway слушает http://{addr} (нода: {})", cfg.upstream);
    axum::serve(listener, app.into_make_service_with_connect_info::<SocketAddr>())
        .await
        .expect("сервер остановился с ошибкой");
}