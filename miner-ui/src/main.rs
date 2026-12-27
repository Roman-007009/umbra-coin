//!
//!

use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};

use consensus::block::Block;
use consensus::pow::{check_pow, target_from_difficulty};
use crypto_core::hash::hash32x2;
use eframe::egui;
use serde_json::{json, Value};
use wallet::account::Account;
use wallet::seed;

const DEFAULT_RPC: &str = "http://127.0.0.1:18089";
const WALLET_FILE: &str = "miner-wallet.obsdb";
const MNEMONIC_FILE: &str = "miner-wallet-mnemonic.txt";

// ---------------------------------------------------------------------------
// ---------------------------------------------------------------------------

enum Event {
    Info(Result<Value, String>),
    Mine(Result<Value, String>),
    Scan(Result<Value, String>),
    Log(String),
    Solving(bool),
}

fn spawn_rpc(tx: Sender<Event>, url: String, method: String, params: Value, kind: u8) {
    std::thread::spawn(move || {
        let result = rpc_call(&url, &method, params);
        let event = match kind {
            0 => Event::Info(result),
            1 => Event::Mine(result),
            _ => Event::Scan(result),
        };
        let _ = tx.send(event);
    });
}

fn rpc_call(url: &str, method: &str, params: Value) -> Result<Value, String> {
    let body = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": method,
        "params": params,
    });
    let client = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(120))
        .build()
        .map_err(|e| format!("клиент: {e}"))?;
    let resp: Value = client
        .post(url)
        .json(&body)
        .send()
        .map_err(|e| format!("узел недоступен ({url}): {e}"))?
        .json()
        .map_err(|e| format!("некорректный ответ: {e}"))?;
    if let Some(err) = resp.get("error") {
        let msg = err.get("message").and_then(Value::as_str).unwrap_or("rpc-ошибка");
        return Err(msg.to_string());
    }
    resp.get("result").cloned().ok_or_else(|| "пустой ответ узла".to_string())
}

/// Модель майнинга как в Monero: узел отдаёт шаблон блока (nonce=0),
/// майнер решает PoW локально и отправляет готовый блок обратно.
fn mine_and_submit(url: &str, address: &str, tx: &Sender<Event>) -> Result<Value, String> {
    let tpl = rpc_call(url, "get_block_template", json!({ "address": address }))?;
    let block_hex = tpl
        .get("block_hex")
        .and_then(Value::as_str)
        .ok_or_else(|| "шаблон: узел не прислал block_hex")?;
    let bytes = hex_decode(block_hex).ok_or_else(|| "шаблон: некорректный hex")?;
    let mut block = Block::from_bytes(&bytes).map_err(|e| format!("шаблон: {e}"))?;
    let height = tpl.get("height").and_then(Value::as_u64).unwrap_or(0);
    let reward = tpl.get("reward_atoms").and_then(Value::as_u64).unwrap_or(0);
    let _ = tx.send(Event::Log(format!(
        "получен шаблон блока #{height} (сложность {}, награда {}, tx {})",
        block.header.difficulty,
        format_umb(reward),
        tpl.get("txs_packed").and_then(Value::as_u64).unwrap_or(0),
    )));
    let _ = tx.send(Event::Solving(true));
    match target_from_difficulty(block.header.difficulty) {
        None => {}
        Some(target) => {
            let start = Instant::now();
            let mut nonce: u64 = 0;
            loop {
                block.header.nonce = nonce.to_le_bytes();
                if check_pow(&hash32x2(&block.header.to_bytes()), &target) {
                    break;
                }
                nonce = nonce.wrapping_add(1);
                if nonce % 5_000_000 == 0 {
                    let _ = tx.send(Event::Log(format!("исканно {nonce} хэшей, продолжаем…")));
                }
            }
            let _ = tx.send(Event::Log(format!(
                "PoW решён за {:?}: nonce {nonce}",
                start.elapsed()
            )));
        }
    }
    let _ = tx.send(Event::Solving(false));
    rpc_call(url, "submit_block", json!({ "block_hex": hex_encode(&block.to_bytes()) }))
}

// ---------------------------------------------------------------------------
// ---------------------------------------------------------------------------

fn hex_encode(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn hex_decode(s: &str) -> Option<Vec<u8>> {
    if s.len() % 2 != 0 {
        return None;
    }
    (0..s.len() / 2)
        .map(|i| u8::from_str_radix(s.get(i * 2..i * 2 + 2)?, 16).ok())
        .collect()
}

fn format_umb(atoms: u64) -> String {
    format!("{}.{:02} UMB", atoms / 100, atoms % 100)
}

// ---------------------------------------------------------------------------
// ---------------------------------------------------------------------------

struct MinerApp {
    rpc_url: String,
    /// Адрес узла задан вручную (аргументом)? Если нет — используем локальную ноду.
    explicit_url: bool,
    tx: Sender<Event>,
    rx: Receiver<Event>,

    account: Option<Account>,
    address_hex: String,
    secret_hex: String,
    mnemonic: String,
    show_mnemonic: bool,

    wallet_path: PathBuf,
    wallet_error: Option<String>,

    busy: bool,
    solving: bool,
    auto_mine: bool,
    log: Vec<String>,

    height: Option<u64>,
    difficulty: Option<u64>,
    blocks_mined: u64,
    total_reward_atoms: u64,
    balance_atoms: Option<u64>,
    last_error: Option<String>,
}

impl MinerApp {
    fn new(_cc: &eframe::CreationContext<'_>) -> Self {
        let (tx, rx) = mpsc::channel();
        let wallet_path = PathBuf::from(WALLET_FILE);

        let url_arg = std::env::args()
            .nth(1)
            .filter(|a| a.starts_with("http"));
        let mut app = Self {
            explicit_url: url_arg.is_some(),
            rpc_url: url_arg.unwrap_or_else(|| DEFAULT_RPC.to_string()),
            tx,
            rx,
            account: None,
            address_hex: String::new(),
            secret_hex: String::new(),
            mnemonic: String::new(),
            show_mnemonic: false,
            wallet_path,
            wallet_error: None,
            busy: false,
            solving: false,
            auto_mine: false,
            log: Vec::new(),
            height: None,
            difficulty: None,
            blocks_mined: 0,
            total_reward_atoms: 0,
            balance_atoms: None,
            last_error: None,
        };
        app.load_or_create_wallet();
        app.push_log(&format!(
            "приложение запущено; узел по умолчанию: {} — нажмите «Подключиться»",
            app.rpc_url
        ));
        app.refresh_info();
        app
    }

    fn push_log(&mut self, msg: &str) {
        self.log.push(msg.to_string());
        if self.log.len() > 300 {
            self.log.remove(0);
        }
    }

    fn load_or_create_wallet(&mut self) {
        if self.wallet_path.exists() {
            match Account::load(&self.wallet_path) {
                Ok(account) => {
                    self.mnemonic = std::fs::read_to_string(MNEMONIC_FILE)
                        .unwrap_or_default()
                        .trim()
                        .to_string();
                    self.set_account(account);
                    self.push_log(&format!("кошелёк загружен: {}", self.wallet_path.display()));
                    return;
                }
                Err(e) => {
                    self.wallet_error = Some(format!("не удалось открыть {}: {e}", self.wallet_path.display()));
                    return;
                }
            }
        }
        match seed::generate_mnemonic(12) {
            Ok((mnemonic, _entropy)) => {
                match seed::account_from_mnemonic(&mnemonic, "") {
                    Ok(account) => {
                        if let Err(e) = account.save(&self.wallet_path) {
                            self.wallet_error = Some(format!("не удалось сохранить {}: {e}", self.wallet_path.display()));
                            return;
                        }
                        let _ = std::fs::write(MNEMONIC_FILE, format!("{mnemonic}\n"));
                        self.mnemonic = mnemonic.clone();
                        self.set_account(account);
                        self.show_mnemonic = true;
                        self.push_log("создан новый кошелёк майнера — запишите seed-фразу!");
                    }
                    Err(e) => self.wallet_error = Some(format!("аккаунт из фразы: {e}")),
                }
            }
            Err(e) => self.wallet_error = Some(format!("seed-фраза: {e}")),
        }
    }

    fn set_account(&mut self, account: Account) {
        let addr = account.address();
        self.address_hex = format!("{}{}", hex_encode(&addr.view), hex_encode(&addr.spend));
        self.secret_hex = hex_encode(&account.private().to_secret_bytes());
        self.account = Some(account);
    }

    fn refresh_info(&mut self) {
        let url = self.rpc_url.clone();
        let tx = self.tx.clone();
        spawn_rpc(tx, url, "get_info".into(), json!({}), 0);
        self.busy = true;
    }

    fn refresh_balance(&mut self) {
        let Some(account) = &self.account else { return };
        let secret = hex_encode(&account.private().to_secret_bytes());
        let url = self.rpc_url.clone();
        let tx = self.tx.clone();
        spawn_rpc(tx, url, "scan".into(), json!({ "secret": secret, "from": 0 }), 2);
    }

    fn request_mine(&mut self) {
        if self.busy || self.account.is_none() {
            return;
        }
        let address = self.address_hex.clone();
        let url = self.rpc_url.clone();
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let result = mine_and_submit(&url, &address, &tx);
            let _ = tx.send(Event::Mine(result));
            let _ = tx.send(Event::Solving(false));
        });
        self.busy = true;
        self.push_log("запрошен шаблон блока, дальше PoW считается локально…");
    }

    fn poll_events(&mut self) {
        let mut events = Vec::new();
        while let Ok(ev) = self.rx.try_recv() {
            events.push(ev);
        }
        for ev in events {
            if !matches!(ev, Event::Log(_) | Event::Solving(_)) {
                self.busy = false;
            }
            match ev {
                Event::Log(s) => self.push_log(&s),
                Event::Solving(s) => self.solving = s,
                Event::Info(Ok(v)) => {
                    if let Some(head) = v.get("head") {
                        self.height = head.get("height").and_then(Value::as_u64);
                        self.difficulty = head.get("difficulty").and_then(Value::as_u64);
                    }
                    self.last_error = None;
                    self.refresh_balance();
                }
                Event::Info(Err(e)) => {
                    let local_hint = !self.explicit_url
                        && e.contains("узел недоступен")
                        && self.height.is_none();
                    self.last_error = Some(e.clone());
                    self.push_log(&format!("ошибка подключения: {e}"));
                    if local_hint {
                        self.push_log(
                            "подсказка: локальная нода не найдена. Сначала запустите \
                             umbra-node.exe (двойной клик) и подождите пару секунд, затем \
                             нажмите «Подключиться». Если хотите майнить через сервер — \
                             укажите его адрес при запуске: umbra-miner.exe https://сервер/umbra/api/rpc",
                        );
                    }
                }
                Event::Mine(Ok(v)) => {
                    let height = v.get("height").and_then(Value::as_u64).unwrap_or(0);
                    let reward = v.get("reward_atoms").and_then(Value::as_u64).unwrap_or(0);
                    let fees = v.get("fees_atoms").and_then(Value::as_u64).unwrap_or(0);
                    let packed = v.get("txs_packed").and_then(Value::as_u64).unwrap_or(0);
                    self.blocks_mined += 1;
                    self.total_reward_atoms += reward + fees;
                    self.last_error = None;
                    self.push_log(&format!(
                        "блок #{height}: награда {}, комиссии {}, tx в блоке {packed}",
                        format_umb(reward),
                        format_umb(fees),
                    ));
                    self.refresh_info();
                }
                Event::Mine(Err(e)) => {
                    let rate_limited = e.contains("лимит");
                    self.last_error = Some(e.clone());
                    self.push_log(&format!("майнинг не удался: {e}"));
                    if self.auto_mine {
                        // после ошибки делаем паузу: при лимите — долгую,
                        // чтобы не забивать публичный шлюз повторами
                        std::thread::sleep(Duration::from_millis(if rate_limited { 15_000 } else { 2_000 }));
                    }
                }
                Event::Scan(Ok(v)) => {
                    let mut balance = 0u64;
                    if let Some(outs) = v.get("outputs").and_then(Value::as_array) {
                        for o in outs {
                            if o.get("spent").and_then(Value::as_bool) == Some(false) {
                                balance += o.get("amount").and_then(Value::as_u64).unwrap_or(0);
                            }
                        }
                    }
                    self.balance_atoms = Some(balance);
                }
                Event::Scan(Err(_)) => {
                }
            }
        }
    }
}

impl eframe::App for MinerApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll_events();

        if self.auto_mine && !self.busy && self.account.is_some() {
            self.request_mine();
        }

        egui::TopBottomPanel::top("status").show(ctx, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    ui.colored_label(
                        if self.last_error.is_some() { egui::Color32::RED } else { egui::Color32::DARK_GREEN },
                        if self.last_error.is_some() { "● нет связи" } else { "● онлайн" },
                    );
                    ui.separator();
                    match self.height {
                        Some(h) => { ui.label(format!("высота: {h}")); }
                        None => { ui.label("высота: —"); }
                    }
                    if let Some(d) = self.difficulty {
                        ui.separator();
                        ui.label(format!("сложность: {d}"));
                    }
                    ui.separator();
                    ui.label(format!("добыто блоков: {}", self.blocks_mined));
                    ui.separator();
                    ui.label(format!("заработано: {}", format_umb(self.total_reward_atoms)));
                    if let Some(b) = self.balance_atoms {
                        ui.separator();
                        ui.label(format!("баланс: {}", format_umb(b)));
                    }
                });
            });
        });

        egui::SidePanel::left("wallet").resizable(true).default_width(380.0).show(ctx, |ui| {
            ui.heading("Кошелёк майнера");
            ui.add_space(4.0);

            if let Some(err) = &self.wallet_error {
                ui.colored_label(egui::Color32::RED, err);
            }

            if self.account.is_some() {
                ui.label("Ваш адрес (получатель наград):");
                let mut addr = self.address_hex.clone();
                ui.add(
                    egui::TextEdit::multiline(&mut addr)
                        .font(egui::FontId::monospace(13.0))
                        .desired_rows(4)
                        .interactive(false),
                );
                if ui.button("Скопировать адрес").clicked() {
                    ctx.copy_text(self.address_hex.clone());
                    self.push_log("адрес скопирован в буфер");
                }
                ui.add_space(6.0);
                if ui.small_button(if self.show_mnemonic { "скрыть seed-фразу" } else { "показать seed-фразу" }).clicked() {
                    self.show_mnemonic = !self.show_mnemonic;
                }
                if self.show_mnemonic {
                    ui.colored_label(egui::Color32::GOLD, "Секретно! Никому не показывайте:");
                    let mut m = self.mnemonic.clone();
                    ui.add(
                        egui::TextEdit::multiline(&mut m)
                            .font(egui::FontId::monospace(13.0))
                            .desired_rows(3)
                            .interactive(false),
                    );
                    if ui.button("Скопировать фразу").clicked() {
                        ctx.copy_text(self.mnemonic.clone());
                    }
                }
            }

            ui.add_space(10.0);
            ui.separator();
            ui.add_space(6.0);
            ui.heading("Майнинг");
            ui.add_space(4.0);

            ui.horizontal(|ui| {
                ui.label("RPC узла:");
                ui.add(egui::TextEdit::singleline(&mut self.rpc_url).desired_width(200.0));
            });
            if ui.button(self.busy.then_some("⏳ занят…").unwrap_or("Подключиться")).clicked() && !self.busy {
                self.refresh_info();
            }
            ui.add_space(6.0);

            let mine_enabled = self.account.is_some() && !self.busy;
            let btn_label = if self.solving {
                "⏳ Ищем nonce (PoW)…".to_string()
            } else if self.busy {
                "⏳ Майнинг…".to_string()
            } else {
                "⛏  Мајнировать блок".to_string()
            };
            let btn = egui::Button::new(egui::RichText::new(btn_label).size(18.0))
            .min_size(egui::vec2(220.0, 44.0));
            if ui.add_enabled(mine_enabled, btn).clicked() {
                self.request_mine();
            }
            ui.add_space(4.0);
            let changed = ui.checkbox(&mut self.auto_mine, "Авто-майнинг (непрерывно)").changed();
            if changed && self.auto_mine && !self.busy && self.account.is_some() {
                self.push_log("авто-майнинг включён");
            }

            if let Some(err) = &self.last_error {
                ui.add_space(6.0);
                ui.colored_label(egui::Color32::RED, format!("Ошибка: {err}"));
                ui.label("Проверьте, что узел запущен: umbra-node --db chain.redb");
            }
        });

        egui::CentralPanel::default().show(ctx, |ui| {
            ui.heading("Журнал");
            ui.separator();
            egui::ScrollArea::vertical()
                .stick_to_bottom(true)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    for line in &self.log {
                        ui.label(line);
                    }
                });
        });

        ctx.request_repaint_after(Duration::from_millis(200));
    }
}

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([960.0, 620.0])
            .with_title("UMB Miner — майнинг UmbraCoin"),
        ..Default::default()
    };
    eframe::run_native(
        "UMB Miner",
        options,
        Box::new(|cc| Ok(Box::new(MinerApp::new(cc)))),
    )
}