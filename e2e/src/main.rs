//! obsidian-e2e — сквозной смоук-тест вывода средств OBSD.
//!
//! Проверяет полный путь, которым пользуется wallet-ui:
//!   get_info → mine_block (награда кошельку A) → get_balance →
//!   send (A → B) → mine_block (упаковка tx) → get_tx →
//!   get_balance (A и B) → scan → негативные тесты (битый secret,
//!   нехватка средств, битый адрес майнинга).
//!
//! Usage: obsidian-e2e [--rpc http://127.0.0.1:18089]
//! Exit code: 0 — все проверки пройдены, 1 — провал (печатается какая).

use serde_json::{json, Value};
use std::process::ExitCode;
use wallet::account::Account;

const ATOMS_PER_OBSD: u64 = 100;
const SEND_AMOUNT: u64 = 5 * ATOMS_PER_OBSD; // 5 OBSD
const SEND_FEE: u64 = 10; // atoms

fn hex_encode(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Минимальный JSON-RPC клиент (blocking, как в wallet-ui).
struct Rpc {
    client: reqwest::blocking::Client,
    url: String,
    id: u64,
}

impl Rpc {
    fn new(url: &str) -> Self {
        let client = reqwest::blocking::Client::builder()
            .timeout(std::time::Duration::from_secs(120))
            .build()
            .expect("http client");
        Self { client, url: url.to_string(), id: 0 }
    }

    /// Вызов метода; Err — транспортная ошибка или JSON-RPC error.
    fn call(&mut self, method: &str, params: Value) -> Result<Value, String> {
        self.id += 1;
        let body = json!({"jsonrpc": "2.0", "id": self.id, "method": method, "params": params});
        let resp: Value = self
            .client
            .post(&self.url)
            .json(&body)
            .send()
            .map_err(|e| format!("{method}: транспорт: {e}"))?
            .error_for_status()
            .map_err(|e| format!("{method}: http: {e}"))?
            .json()
            .map_err(|e| format!("{method}: не JSON: {e}"))?;
        if let Some(err) = resp.get("error") {
            return Err(format!("{method}: {err}"));
        }
        resp.get("result")
            .cloned()
            .ok_or_else(|| format!("{method}: в ответе нет result"))
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut rpc_url = "http://127.0.0.1:18089".to_string();
    let mut i = 0;
    while i < args.len() {
        if args[i] == "--rpc" && i + 1 < args.len() {
            rpc_url = args[i + 1].clone();
            i += 2;
        } else {
            eprintln!("неизвестный аргумент: {}", args[i]);
            return ExitCode::FAILURE;
        }
    }

    match run(&rpc_url) {
        Ok(()) => {
            println!("\nE2E: ВСЕ ПРОВЕРКИ ПРОЙДЕНЫ ✅ (вывод средств работает)");
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("\nE2E: ПРОВАЛ — {e}");
            ExitCode::FAILURE
        }
    }
}

fn run(rpc_url: &str) -> Result<(), String> {
    let mut rpc = Rpc::new(rpc_url);
    let mut step = 0u32;
    macro_rules! ok {
        ($msg:expr) => {{
            step += 1;
            println!("[{step:02}] OK  {}", $msg);
        }};
    }

    // 1. Узел жив.
    let info = rpc.call("get_info", json!({}))?;
    let height0 = info
        .get("head")
        .and_then(|h| h.get("height"))
        .and_then(Value::as_u64)
        .ok_or("get_info: нет head.height")?;
    ok!(format!("узел доступен: {rpc_url}, высота цепи = {height0}"));

    // 2. Два свежих аккаунта (как создаёт wallet-ui).
    let a = Account::generate();
    let b = Account::generate();
    let secret_a = hex_encode(&a.private().to_secret_bytes());
    let secret_b = hex_encode(&b.private().to_secret_bytes());
    let addr_a = {
        let p = a.address();
        hex_encode(&p.view) + &hex_encode(&p.spend)
    };
    let addr_b = {
        let p = b.address();
        hex_encode(&p.view) + &hex_encode(&p.spend)
    };
    ok!(format!("сгенерированы кошельки A и B (A: {}…)", &addr_a[..16]));

    // 3. Майнинг блока с наградой кошельку A.
    let mined = rpc.call("mine_block", json!({ "address": addr_a }))?;
    let h1 = mined.get("height").and_then(Value::as_u64).unwrap_or(0);
    if h1 != height0 + 1 {
        return Err(format!("mine_block: ожидалась высота {}, получена {h1}", height0 + 1));
    }
    ok!(format!("блок #{} отмайнен с наградой на адрес A", h1));

    // 4. Баланс A > 0.
    let bal_a1 = rpc
        .call("get_balance", json!({ "secret": secret_a }))?
        .get("balance")
        .and_then(Value::as_u64)
        .ok_or("get_balance(A): нет balance")?;
    if bal_a1 == 0 {
        return Err("get_balance(A): баланс нулевой после майнинга".into());
    }
    ok!(format!("баланс A = {bal_a1} atoms ({:.2} OBSD)", bal_a1 as f64 / ATOMS_PER_OBSD as f64));

    // 5. Вывод: A → B. На молодой цепи выходов в пул колец может быть < RING_SIZE(16);
    //    в этом случае майним filler-блоки (каждый добавляет выход в пул) и повторяем.
    let mut sent: Option<Value> = None;
    for attempt in 0..30 {
        match rpc.call(
            "send",
            json!({ "secret": secret_a, "address": addr_b, "amount": SEND_AMOUNT, "fee": SEND_FEE }),
        ) {
            Ok(v) => {
                sent = Some(v);
                break;
            }
            Err(e) if e.contains("мало выходов") => {
                let filler = Account::generate();
                let addr_f = {
                    let p = filler.address();
                    hex_encode(&p.view) + &hex_encode(&p.spend)
                };
                rpc.call("mine_block", json!({ "address": addr_f }))?;
                step += 1;
                println!("[{step:02}] … пул колец пополнен filler-блоком (попытка вывода {})", attempt + 1);
            }
            Err(e) => return Err(format!("send: {e}")),
        }
    }
    let sent = sent.ok_or("send: не удалось отправить после 30 попыток")?;
    let txid = sent
        .get("txid")
        .and_then(Value::as_str)
        .ok_or("send: нет txid")?
        .to_string();
    if sent.get("accepted").and_then(Value::as_bool) != Some(true) {
        return Err("send: tx не принята".into());
    }
    ok!(format!("вывод принят: txid = {txid} ({} OBSD + fee {SEND_FEE})", SEND_AMOUNT as f64 / ATOMS_PER_OBSD as f64));

    // 6. Майнинг блока B — упаковка tx из mempool.
    let mined2 = rpc.call("mine_block", json!({ "address": addr_b }))?;
    let packed = mined2.get("txs_packed").and_then(Value::as_u64).unwrap_or(0);
    if packed < 1 {
        return Err(format!("mine_block #2: не упаковал ни одной tx (txs_packed={packed})"));
    }
    ok!(format!("блок #{} упаковал tx в mempool (txs_packed={packed})", mined2.get("height").and_then(Value::as_u64).unwrap_or(0)));

    // 7. Tx видна в ноде.
    let tx = rpc.call("get_tx", json!({ "txid": txid }))?;
    if tx.get("txid").and_then(Value::as_str) != Some(txid.as_str()) {
        return Err("get_tx: tx не найдена по txid".into());
    }
    ok!("get_tx: транзакция найдена в цепи");

    // 8. Балансы после вывода: B получил деньги, A списал amount+fee.
    let bal_b = rpc
        .call("get_balance", json!({ "secret": secret_b }))?
        .get("balance")
        .and_then(Value::as_u64)
        .ok_or("get_balance(B): нет balance")?;
    if bal_b < SEND_AMOUNT {
        return Err(format!("get_balance(B): {bal_b} < {SEND_AMOUNT} — вывод не дошёл"));
    }
    let bal_a2 = rpc
        .call("get_balance", json!({ "secret": secret_a }))?
        .get("balance")
        .and_then(Value::as_u64)
        .ok_or("get_balance(A): нет balance")?;
    if bal_a2 != bal_a1 - SEND_AMOUNT - SEND_FEE {
        return Err(format!(
            "get_balance(A): ожидалось {}, получено {} (списание amount+fee неверно)",
            bal_a1 - SEND_AMOUNT - SEND_FEE,
            bal_a2
        ));
    }
    ok!(format!("баланс B = {bal_b} atoms, баланс A = {bal_a2} atoms (списано ровно amount+fee)"));

    // 9. Scan A видит свои выходы (в т.ч. потраченный).
    let scan = rpc.call("scan", json!({ "secret": secret_a }))?;
    let outputs = scan.get("outputs").and_then(Value::as_array).cloned().unwrap_or_default();
    if outputs.is_empty() {
        return Err("scan(A): пусто — кошелёк не видит свои выходы".into());
    }
    let spent_count = outputs.iter().filter(|o| o.get("spent").and_then(Value::as_bool) == Some(true)).count();
    ok!(format!("scan(A): выходов = {}, потраченных = {spent_count}", outputs.len()));

    // 10. Негативные тесты (безопасность): узел должен отказать.
    let bad_secret = rpc.call("get_balance", json!({ "secret": "zz".repeat(64) }));
    if bad_secret.is_ok() {
        return Err("безопасность: get_balance принял некорректный secret".into());
    }
    ok!("битый secret отклонён (get_balance)");

    let broke = Account::generate(); // пустой кошелёк
    let broke_secret = hex_encode(&broke.private().to_secret_bytes());
    let overspend = rpc.call(
        "send",
        json!({ "secret": broke_secret, "address": addr_b, "amount": 1_000_000, "fee": 0 }),
    );
    if overspend.is_ok() {
        return Err("безопасность: send принял tx при нулевом балансе".into());
    }
    ok!("send при нулевом балансе отклонён");

    let bad_mine = rpc.call("mine_block", json!({ "address": "00" }));
    if bad_mine.is_ok() {
        return Err("безопасность: mine_block принял некорректный адрес".into());
    }
    ok!("mine_block с битым адресом отклонён");

    let _ = secret_b;
    Ok(())
}