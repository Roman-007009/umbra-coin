//! CLI-кошелёк OBSD (Fase 4): генерация аккаунта, адрес, скан, баланс, отправка.
//!
//! Работа с цепью — напрямую через локальную базу redb (`--db`).
//! ВАЖНО: redb однопоточная (file lock), поэтому CLI и нода не могут
//! одновременно держать одну и ту же базу.
//!
//! `send` в текущем dev-режиме: собирает tx (send::build_transaction),
//! валидирует её и упаковывает в блок вместе с miner_tx, применяя локально.
//! Полноценный relay (mempool → майнер → сеть) появится на этапе RPC/майнинга.

use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use consensus::block::{Block, BlockHeader};
use consensus::constants::{BLOCK_VERSION, TX_VERSION};
use consensus::extra::{tlv, TAG_EPHEMERAL_PUBKEY};
use consensus::merkle::merkle_root;
use consensus::tx::{Output, Transaction};
use consensus::validate::validate_tx;
use crypto_core::stealth::PublicAddress;
use rand::rngs::OsRng;
use storage::Db;
use wallet::account::Account;
use wallet::scan;
use wallet::seed;
use wallet::send::{self, DEFAULT_FEE_ATOMS};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(cmd) = args.first().cloned() else {
        usage();
    };
    let rest = &args[1..];
    match cmd.as_str() {
        "generate" => cmd_generate(rest),
        "address" => cmd_address(rest),
        "scan" => cmd_scan(rest),
        "balance" => cmd_balance(rest),
        "send" => cmd_send(rest),
        "seed" => cmd_seed(rest),
        "viewkey" => cmd_viewkey(rest),
        other => {
            eprintln!("неизвестная команда: {other}");
            usage();
        }
    }
}

// ---------------------------------------------------------------------------
// Команды
// ---------------------------------------------------------------------------

/// Создать новый аккаунт и сохранить секреты в файл.
fn cmd_generate(args: &[String]) {
    let wallet_path = PathBuf::from(require_flag(args, "--wallet"));
    if account_file_exists(&wallet_path) {
        eprintln!("файл уже существует: {} (удалите его вручную, если действительно нужно)", wallet_path.display());
        std::process::exit(1);
    }
    let account = Account::generate();
    if let Err(e) = account.save(&wallet_path) {
        fail(&format!("не удалось сохранить {}: {e}", wallet_path.display()));
    }
    println!("аккаунт сохранён: {}", wallet_path.display());
    print_address(account.address());
}

/// Показать публичный адрес аккаунта.
fn cmd_address(args: &[String]) {
    let wallet_path = PathBuf::from(require_flag(args, "--wallet"));
    let account = load_account(&wallet_path);
    print_address(account.address());
}

/// Скан цепи: выходы, принадлежащие аккаунту.
fn cmd_scan(args: &[String]) {
    let (db, account, from_height) = open_chain(args);
    let outputs = match scan::scan_account(&db, account.private(), from_height) {
        Ok(outputs) => outputs,
        Err(e) => fail(&format!("скан не удался: {e}")),
    };
    if outputs.is_empty() {
        println!("выходов не найдено (высота от {from_height})");
        return;
    }
    println!("выходы аккаунта ({}):", outputs.len());
    for o in &outputs {
        let spent = db
            .get_utxo(&o.txid, o.out_idx)
            .ok()
            .flatten()
            .map(|u| u.spent_at.is_some())
            .unwrap_or(false);
        println!(
            "  h={} txid={} out={} сумма={} ат. [{}]",
            o.height,
            hex_encode(&o.txid),
            o.out_idx,
            o.amount,
            if spent { "уздан" } else { "не уздан" }
        );
    }
}

/// Баланс аккаунта (сумма неузданных выходов).
fn cmd_balance(args: &[String]) {
    let (db, account, from_height) = open_chain(args);
    let outputs = match scan::scan_account(&db, account.private(), from_height) {
        Ok(outputs) => outputs,
        Err(e) => fail(&format!("скан не удался: {e}")),
    };
    let atoms = match scan::balance(&db, &outputs) {
        Ok(atoms) => atoms,
        Err(e) => fail(&format!("баланс не удался: {e}")),
    };
    println!("баланс: {} ат. = {} OBSD", atoms, format_obsd(atoms));
}

/// Собрать tx (аккаунт → получатель) и применить локально в dev-блоке.
fn cmd_send(args: &[String]) {
    let (db, account, from_height) = open_chain(args);
    let _ = from_height; // send сканирует всю цепь сам.
    let to_hex = require_flag(args, "--to");
    let amount = parse_u64(&require_flag(args, "--amount"), "--amount");
    let fee = match flag_value(args, "--fee") {
        Some(v) => parse_u64(&v, "--fee"),
        None => DEFAULT_FEE_ATOMS,
    };
    let recipient = parse_address(&to_hex);

    // Текущая голова цепи.
    let head = match db.head() {
        Ok(Some(head)) => head,
        Ok(None) => fail("цепь пуста: сначала создайте genesis (obsidian-tools genesis)"),
        Err(e) => fail(&format!("head: {e}")),
    };
    let now = unix_now();

    // Сборка транзакции (подбор входов, кольца, скрытые выходы).
    let tx = match send::build_transaction(&db, &account, &recipient, amount, fee, &mut OsRng) {
        Ok(tx) => tx,
        Err(e) => fail(&format!("сборка не удалась: {e}")),
    };

    // Валидация правил consensus (до упаковки в блок).
    if let Err(e) = validate_tx(&tx, head.height + 1, now) {
        fail(&format!("validate_tx: {e}"));
    }

    // Dev-упаковка: miner_tx (нулевой выход, как в genesis) + наша tx.
    let miner_tx = Transaction {
        version: TX_VERSION,
        unlock_time: 0,
        inputs: Vec::new(),
        outputs: vec![Output {
            public_key: [0u8; 32],
            view_tag: 0,
            amount: 0,
        }],
        fee: 0,
        extra: tlv(TAG_EPHEMERAL_PUBKEY, &[0u8; 32]),
    };
    let block = Block {
        header: BlockHeader {
            version: BLOCK_VERSION,
            prev_hash: head.id,
            merkle_root: merkle_root(&[miner_tx.txid(), tx.txid()]),
            timestamp: now,
            difficulty: head.difficulty,
            nonce: [0u8; 8],
        },
        miner_tx,
        txs: vec![tx.clone()],
    };

    if let Err(e) = db.apply_block(&block) {
        fail(&format!("применение блока: {e}"));
    }

    println!("отправлено (dev-режим, локально):");
    println!("  высота:   {}", head.height + 1);
    println!("  блок:     {}", hex_encode(&block.block_id()));
    println!("  txid:     {}", hex_encode(&tx.txid()));
    println!("  сумма:    {amount} ат. + комиссия {fee} ат.");
    println!("  выходов:  {}", tx.outputs.len());
    for (i, out) in tx.outputs.iter().enumerate() {
        println!("    выход {i}: {} ат.", out.amount);
    }
    eprintln!("ВНИМАНИЕ: dev-режим — блок применён локально без PoW и без relay в сеть.");
}

/// BIP39-фраза: `seed new` / `seed import` (этап 6.1d).
fn cmd_seed(args: &[String]) {
    let Some(sub) = args.first() else {
        usage();
    };
    match sub.as_str() {
        "new" => cmd_seed_new(&args[1..]),
        "import" => cmd_seed_import(&args[1..]),
        other => fail(&format!("неизвестная подкоманда seed: {other} (ожидалось new|import)")),
    }
}

/// Создать новую seed-фразу; при `--wallet` — сразу аккаунт из неё.
fn cmd_seed_new(args: &[String]) {
    let words = match flag_value(args, "--words") {
        Some(v) => parse_u64(&v, "--words") as usize,
        None => 12,
    };
    let (mnemonic, _entropy) = match seed::generate_mnemonic(words) {
        Ok(v) => v,
        Err(e) => fail(&format!("{e}")),
    };
    println!("ВНИМАНИЕ: seed-фраза ({words} слов). Кто знает её — владеет средствами.");
    println!("Запишите на бумаге и уберите; никогда не отправляйте её третьим лицам.");
    println!("{mnemonic}");
    if let Some(wallet) = flag_value(args, "--wallet") {
        let wallet_path = PathBuf::from(wallet);
        if account_file_exists(&wallet_path) {
            fail(&format!("файл уже существует: {}", wallet_path.display()));
        }
        let account = match seed::account_from_mnemonic(&mnemonic, &passphrase_of(args)) {
            Ok(a) => a,
            Err(e) => fail(&format!("{e}")),
        };
        if let Err(e) = account.save(&wallet_path) {
            fail(&format!("не удалось сохранить {}: {e}", wallet_path.display()));
        }
        println!("аккаунт сохранён из фразы: {}", wallet_path.display());
        print_address(account.address());
    }
}

/// Импорт аккаунта из существующей seed-фразы.
fn cmd_seed_import(args: &[String]) {
    let wallet_path = PathBuf::from(require_flag(args, "--wallet"));
    if account_file_exists(&wallet_path) {
        fail(&format!("файл уже существует: {} (удалите его вручную, если действительно нужно)", wallet_path.display()));
    }
    let mnemonic = require_flag(args, "--mnemonic");
    let account = match seed::account_from_mnemonic(&mnemonic, &passphrase_of(args)) {
        Ok(a) => a,
        Err(e) => fail(&format!("{e}")),
    };
    if let Err(e) = account.save(&wallet_path) {
        fail(&format!("не удалось сохранить {}: {e}", wallet_path.display()));
    }
    println!("аккаунт импортирован из фразы: {}", wallet_path.display());
    print_address(account.address());
}

fn passphrase_of(args: &[String]) -> String {
    flag_value(args, "--passphrase").unwrap_or_default()
}

/// Экспорт view-ключа (32 байта, hex) — для watch-кошельков. Секретно!
fn cmd_viewkey(args: &[String]) {
    let wallet_path = PathBuf::from(require_flag(args, "--wallet"));
    let account = load_account(&wallet_path);
    let view = account.private().view_secret().to_bytes();
    println!("ВНИМАНИЕ: view-ключ секретный — позволяет отслеживать баланс (но не тратить).");
    println!("view: {}", hex_encode(&view));
}

// ---------------------------------------------------------------------------
// Вспомогательные функции
// ---------------------------------------------------------------------------

/// Открыть `--db` + `--wallet` (и необязательный `--from`) для команд, читающих цепь.
fn open_chain(args: &[String]) -> (Db, Account, u64) {
    let db_path = PathBuf::from(require_flag(args, "--db"));
    let wallet_path = PathBuf::from(require_flag(args, "--wallet"));
    let from_height = match flag_value(args, "--from") {
        Some(v) => parse_u64(&v, "--from"),
        None => 0,
    };
    let db = match Db::open(&db_path) {
        Ok(db) => db,
        Err(e) => fail(&format!("не удалось открыть {}: {e}", db_path.display())),
    };
    let account = load_account(&wallet_path);
    (db, account, from_height)
}

fn load_account(path: &std::path::Path) -> Account {
    match Account::load(path) {
        Ok(account) => account,
        Err(e) => fail(&format!("не удалось загрузить {}: {e}", path.display())),
    }
}

fn account_file_exists(path: &std::path::Path) -> bool {
    path.exists()
}

/// Обязательно-required флаг: значение следующего аргумента (строкой).
fn require_flag(args: &[String], name: &str) -> String {
    flag_value(args, name).unwrap_or_else(|| fail(&format!("не задан {name}")))
}

/// Необязательный флаг: значение следующего аргумента или None.
fn flag_value(args: &[String], name: &str) -> Option<String> {
    args.iter()
        .position(|a| a == name)
        .and_then(|i| args.get(i + 1).cloned())
}

fn parse_u64(value: &str, name: &str) -> u64 {
    match value.parse::<u64>() {
        Ok(v) => v,
        Err(_) => fail(&format!("{name}: '{}' не число", value)),
    }
}

/// Публичный адрес: 128 hex-символов, view (64) || spend (64).
fn parse_address(s: &str) -> PublicAddress {
    let bytes = hex_decode_any(s).unwrap_or_else(|e| fail(&format!("--to: {e}")));
    if bytes.len() != 64 {
        fail("--to: ожидалось 128 hex-символов (view||spend)");
    }
    let mut view = [0u8; 32];
    let mut spend = [0u8; 32];
    view.copy_from_slice(&bytes[..32]);
    spend.copy_from_slice(&bytes[32..]);
    PublicAddress { view, spend }
}

fn print_address(addr: PublicAddress) {
    let view = hex_encode(&addr.view);
    let spend = hex_encode(&addr.spend);
    println!("view:  {view}");
    println!("spend: {spend}");
    println!("адрес (view||spend): {view}{spend}");
}

/// Атомы → «X.YZ OBSD» (1 OBSD = 100 ат.).
fn format_obsd(atoms: u64) -> String {
    format!("{}.{:02}", atoms / 100, atoms % 100)
}

fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn hex_encode(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// hex → байты (нечётная длина или не-hex → ошибка).
fn hex_decode_any(s: &str) -> Result<Vec<u8>, String> {
    if s.len() % 2 != 0 {
        return Err(format!("нечётная длина: {}", s.len()));
    }
    let mut out = Vec::with_capacity(s.len() / 2);
    let mut iter = s.bytes();
    while let Some(hi) = iter.next() {
        let Some(lo) = iter.next() else { break };
        let hi = (hi as char).to_digit(16).ok_or_else(|| format!("не hex: {}", hi as char))?;
        let lo = (lo as char).to_digit(16).ok_or_else(|| format!("не hex: {}", lo as char))?;
        out.push((hi * 16 + lo) as u8);
    }
    Ok(out)
}

fn fail(msg: &str) -> ! {
    eprintln!("ошибка: {msg}");
    std::process::exit(1);
}

fn usage() -> ! {
    eprintln!(
        "obsidian-wallet — CLI-кошелёк OBSD\n\
         \n\
         Команды:\n\
         \x20 generate --wallet <файл>                создать новый аккаунт\n\
         \x20 address --wallet <файл>                 показать публичный адрес\n\
         \x20 scan --db <цепь.redb> --wallet <файл> [--from <высота>]\n\
         \x20                                          выходы, принадлежащие аккаунту\n\
         \x20 balance --db <цепь.redb> --wallet <файл> баланс аккаунта\n\
         \x20 send --db <цепь.redb> --wallet <файл> --to <адрес> --amount <атомы> [--fee <атомы>]\n\
         \x20                                          собрать tx и применить локально (dev-режим)\n\
         \x20 seed new [--words 12|15|18|21|24] [--wallet <файл>] [--passphrase <фраза>]\n\
         \x20                                          создать BIP39-фразу (опц. аккаунт из неё)\n\
         \x20 seed import --mnemonic \"<фраза>\" --wallet <файл> [--passphrase <фраза>]\n\
         \x20                                          импортировать аккаунт из seed-фразы\n\
         \x20 viewkey --wallet <файл>                  экспорт view-ключа (секретно)\n\
         \n\
         Единица: 1 OBSD = 100 ат.\n\
         Адрес = 128 hex-символов: view (64) || spend (64)."
    );
    std::process::exit(2);
}