//! obsidian-wallet — быстрый нативный GUI-кошелёк OBSD.
//!
//! Кроссплатформенно (Windows/Linux/macOS), один exe без зависимостей.
//! Возможности:
//! - создать новый кошелёк (BIP39-фраза показывается один раз) или открыть файл;
//! - импорт по seed-фразе (+ козырьку);
//! - баланс, история выходов (scan), отправка через узел (RPC `send`);
//! - подключение к любому узлу по URL (по умолчанию локальный 127.0.0.1:18089).
//!
//! Запуск: `obsidian-wallet [rpc-url]`

use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::Duration;

use eframe::egui;
use serde_json::{json, Value};
use wallet::account::Account;
use wallet::seed;

const DEFAULT_RPC: &str = "http://127.0.0.1:18089";
const DEFAULT_WALLET_FILE: &str = "wallet.obsdb";

// ---------------------------------------------------------------------------
// Фоновые RPC-вызовы (UI не блокируется)
// ---------------------------------------------------------------------------

enum Event {
    Info(Result<Value, String>),
    Balance(Result<u64, String>),
    Scan(Result<Vec<OutputRow>, String>),
    Send(Result<String, String>),
}

struct OutputRow {
    height: u64,
    txid: String,
    amount: u64,
    spent: bool,
}

fn spawn_rpc(tx: Sender<Event>, url: String, method: String, params: Value, kind: u8) {
    std::thread::spawn(move || {
        let result = rpc_call(&url, &method, params);
        let event = match kind {
            0 => Event::Info(result),
            1 => Event::Balance(
                result
                    .map(|v| {
                        v.get("balance_atoms")
                            .or_else(|| v.get("balance"))
                            .and_then(Value::as_u64)
                            .ok_or_else(|| "нет поля баланса в ответе".to_string())
                    })
                    .flatten(),
            ),
            2 => result
                .map(|v| {
                    let mut rows = Vec::new();
                    if let Some(outs) = v.get("outputs").and_then(Value::as_array) {
                        for o in outs {
                            rows.push(OutputRow {
                                height: o.get("height").and_then(Value::as_u64).unwrap_or(0),
                                txid: o.get("txid").and_then(Value::as_str).unwrap_or("").to_string(),
                                amount: o.get("amount").and_then(Value::as_u64).unwrap_or(0),
                                spent: o.get("spent").and_then(Value::as_bool).unwrap_or(false),
                            });
                        }
                    }
                    Event::Scan(Ok(rows))
                })
                .unwrap_or_else(|e| Event::Scan(Err(e))),
            _ => Event::Send(
                result.map(|v| {
                    v.get("txid").and_then(Value::as_str).unwrap_or("?").to_string()
                }),
            ),
        };
        let _ = tx.send(event);
    });
}

fn rpc_call(url: &str, method: &str, params: Value) -> Result<Value, String> {
    let body = json!({ "jsonrpc": "2.0", "id": 1, "method": method, "params": params });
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

// ---------------------------------------------------------------------------
// Утилиты
// ---------------------------------------------------------------------------

fn hex_encode(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn format_obsd(atoms: u64) -> String {
    format!("{}.{:02} OBSD", atoms / 100, atoms % 100)
}

/// Парсит «12.34» / «12» в атомы (1 OBSD = 100 атомов).
fn parse_obsd(s: &str) -> Option<u64> {
    let s = s.trim();
    if s.is_empty() {
        return None;
    }
    let (whole, frac) = match s.split_once('.') {
        Some((w, f)) => (w, f),
        None => (s, ""),
    };
    if whole.is_empty() && frac.is_empty() {
        return None;
    }
    if frac.len() > 2 || !frac.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let whole: u64 = whole.parse().ok()?;
    let mut frac_v: u64 = 0;
    for (i, c) in frac.chars().enumerate() {
        let d = (c as u8 - b'0') as u64;
        frac_v += d * 10u64.pow(1 - i as u32);
    }
    whole.checked_mul(100)?.checked_add(frac_v)
}

// ---------------------------------------------------------------------------
// Приложение
// ---------------------------------------------------------------------------

#[derive(PartialEq, Clone, Copy)]
enum Tab {
    Wallet,
    Send,
    History,
}

struct WalletApp {
    rpc_url: String,
    tx: Sender<Event>,
    rx: Receiver<Event>,

    tab: Tab,
    account: Option<Account>,
    wallet_path: PathBuf,
    wallet_error: Option<String>,
    address_hex: String,
    mnemonic: String,
    show_mnemonic: bool,

    // Импорт по фразе
    import_text: String,
    import_pass: String,

    // Отправка
    to_address: String,
    amount_text: String,
    fee_text: String,

    busy: bool,
    height: Option<u64>,
    balance_atoms: Option<u64>,
    outputs: Vec<OutputRow>,
    log: Vec<String>,
    last_error: Option<String>,
    last_txid: Option<String>,
}

impl WalletApp {
    fn new(_cc: &eframe::CreationContext<'_>) -> Self {
        let (tx, rx) = mpsc::channel();
        let mut app = Self {
            rpc_url: std::env::args()
                .nth(1)
                .filter(|a| a.starts_with("http"))
                .unwrap_or_else(|| DEFAULT_RPC.to_string()),
            tx,
            rx,
            tab: Tab::Wallet,
            account: None,
            wallet_path: PathBuf::from(DEFAULT_WALLET_FILE),
            wallet_error: None,
            address_hex: String::new(),
            mnemonic: String::new(),
            show_mnemonic: false,
            import_text: String::new(),
            import_pass: String::new(),
            to_address: String::new(),
            amount_text: String::new(),
            fee_text: String::new(),
            busy: false,
            height: None,
            balance_atoms: None,
            outputs: Vec::new(),
            log: Vec::new(),
            last_error: None,
            last_txid: None,
        };
        // Автоматически открываем существующий кошелёк, если он есть рядом.
        if app.wallet_path.exists() {
            match Account::load(&app.wallet_path) {
                Ok(a) => app.set_account(a),
                Err(e) => app.wallet_error = Some(format!("{}. {e}", app.wallet_path.display())),
            }
        }
        app.push_log("кошелёк запущен");
        app.refresh();
        app
    }

    fn push_log(&mut self, msg: &str) {
        self.log.push(msg.to_string());
        if self.log.len() > 300 {
            self.log.remove(0);
        }
    }

    fn set_account(&mut self, account: Account) {
        let addr = account.address();
        self.address_hex = format!("{}{}", hex_encode(&addr.view), hex_encode(&addr.spend));
        self.account = Some(account);
    }

    fn secret_hex(&self) -> Option<String> {
        self.account.as_ref().map(|a| hex_encode(&a.private().to_secret_bytes()))
    }

    fn refresh(&mut self) {
        let Some(secret) = self.secret_hex() else { return };
        let url = self.rpc_url.clone();
        let tx = self.tx.clone();
        spawn_rpc(tx.clone(), url.clone(), "get_info".into(), json!({}), 0);
        spawn_rpc(tx.clone(), url, "get_balance".into(), json!({ "secret": secret }), 1);
        self.busy = true;
    }

    fn refresh_history(&mut self) {
        let Some(secret) = self.secret_hex() else { return };
        let url = self.rpc_url.clone();
        let tx = self.tx.clone();
        spawn_rpc(tx, url, "scan".into(), json!({ "secret": secret, "from": 0 }), 2);
        self.busy = true;
    }

    fn create_wallet(&mut self) {
        match seed::generate_mnemonic(12) {
            Ok((mnemonic, _)) => match seed::account_from_mnemonic(&mnemonic, "") {
                Ok(account) => {
                    if let Err(e) = account.save(&self.wallet_path) {
                        self.wallet_error = Some(format!("не удалось сохранить кошелёк: {e}"));
                        return;
                    }
                    self.mnemonic = mnemonic;
                    self.show_mnemonic = true;
                    self.wallet_error = None;
                    self.set_account(account);
                    self.push_log(&format!("создан новый кошелёк (файл {})", self.wallet_path.display()));
                    self.push_log("ЗАПИШИТЕ seed-фразу — это единственный способ восстановления!");
                }
                Err(e) => self.wallet_error = Some(format!("аккаунт: {e}")),
            },
            Err(e) => self.wallet_error = Some(format!("seed: {e}")),
        }
    }

    fn open_wallet(&mut self) {
        match Account::load(&self.wallet_path) {
            Ok(a) => {
                self.wallet_error = None;
                self.set_account(a);
                self.push_log(&format!("кошелёк открыт: {}", self.wallet_path.display()));
                self.refresh();
            }
            Err(e) => self.wallet_error = Some(format!("{}. {e}", self.wallet_path.display())),
        }
    }

    fn import_wallet(&mut self) {
        let text = self.import_text.trim().to_lowercase();
        if text.is_empty() {
            self.wallet_error = Some("введите seed-фразу".into());
            return;
        }
        match seed::account_from_mnemonic(&text, self.import_pass.trim()) {
            Ok(account) => {
                if let Err(e) = account.save(&self.wallet_path) {
                    self.wallet_error = Some(format!("импорт ок, но сохранить не вышло: {e}"));
                }
                self.wallet_error = None;
                self.mnemonic = text;
                self.show_mnemonic = true;
                self.set_account(account);
                self.import_text.clear();
                self.import_pass.clear();
                self.push_log("кошелёк импортирован из seed-фразы");
                self.refresh();
            }
            Err(e) => self.wallet_error = Some(format!("импорт: {e}")),
        }
    }

    fn send_tx(&mut self) {
        let (Some(secret), Some(account)) = (self.secret_hex(), self.account) else {
            self.last_error = Some("сначала создайте или откройте кошелёк".into());
            return;
        };
        let to = self.to_address.trim().to_lowercase();
        if to.len() != 128 || !to.chars().all(|c| c.is_ascii_hexdigit()) {
            self.last_error = Some("адрес получателя: нужно 128 hex-символов".into());
            return;
        }
        let Some(amount) = parse_obsd(&self.amount_text) else {
            self.last_error = Some("сумма: формат вроде 12.34 (максимум 2 знака после точки)".into());
            return;
        };
        if amount == 0 {
            self.last_error = Some("сумма должна быть больше нуля".into());
            return;
        }
        let fee = if self.fee_text.trim().is_empty() {
            0u64
        } else {
            match parse_obsd(&self.fee_text) {
                Some(f) => f,
                None => {
                    self.last_error = Some("комиссия: формат вроде 0.01".into());
                    return;
                }
            }
        };
        let _ = account;
        let url = self.rpc_url.clone();
        let tx = self.tx.clone();
        let params = json!({ "secret": secret, "address": to, "amount": amount, "fee": fee });
        spawn_rpc(tx, url, "send".into(), params, 3);
        self.busy = true;
        self.push_log(&format!("отправка {} …", format_obsd(amount)));
    }

    fn poll_events(&mut self) {
        let mut events = Vec::new();
        while let Ok(ev) = self.rx.try_recv() {
            events.push(ev);
        }
        for ev in events {
            self.busy = false;
            match ev {
                Event::Info(Ok(v)) => {
                    if let Some(head) = v.get("head") {
                        self.height = head.get("height").and_then(Value::as_u64);
                    }
                    self.last_error = None;
                    let url = self.rpc_url.clone();
                    if let Some(secret) = self.secret_hex() {
                        let tx = self.tx.clone();
                        spawn_rpc(tx, url, "get_balance".into(), json!({ "secret": secret }), 1);
                        self.refresh_history();
                    }
                }
                Event::Info(Err(e)) => {
                    self.last_error = Some(e);
                }
                Event::Balance(Ok(b)) => {
                    self.balance_atoms = Some(b);
                }
                Event::Balance(Err(e)) => {
                    self.last_error = Some(e);
                }
                Event::Scan(Ok(rows)) => {
                    self.outputs = rows;
                }
                Event::Scan(Err(_)) => {}
                Event::Send(Ok(txid)) => {
                    self.last_txid = Some(txid.clone());
                    self.last_error = None;
                    self.push_log(&format!("транзакция принята: {txid}"));
                    self.amount_text.clear();
                    self.refresh();
                }
                Event::Send(Err(e)) => {
                    self.push_log(&format!("отправка не удалась: {e}"));
                    self.last_error = Some(e);
                }
            }
        }
    }
}

impl eframe::App for WalletApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll_events();

        // --- Верхняя панель ---
        egui::TopBottomPanel::top("top").show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.colored_label(
                    if self.last_error.is_some() { egui::Color32::RED } else { egui::Color32::DARK_GREEN },
                    if self.last_error.is_some() { "● ошибка" } else { "● онлайн" },
                );
                ui.separator();
                ui.add(egui::Label::new("RPC:").sense(egui::Sense::hover()));
                ui.add(egui::TextEdit::singleline(&mut self.rpc_url).desired_width(220.0));
                if ui.button("Обновить").clicked() {
                    self.refresh();
                    if self.tab == Tab::History {
                        self.refresh_history();
                    }
                }
                ui.separator();
                if let Some(h) = self.height {
                    ui.label(format!("блок #{h}"));
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if let Some(b) = self.balance_atoms {
                        ui.colored_label(egui::Color32::LIGHT_GREEN, egui::RichText::new(format_obsd(b)).size(18.0));
                    }
                });
            });
        });

        // --- Вкладки ---
        egui::TopBottomPanel::top("tabs").show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.selectable_value(&mut self.tab, Tab::Wallet, "💼 Кошелёк");
                ui.selectable_value(&mut self.tab, Tab::Send, "📤 Отправить");
                ui.selectable_value(&mut self.tab, Tab::History, "📜 История");
            });
        });

        // --- Центр ---
        egui::CentralPanel::default().show(ctx, |ui| {
            match self.tab {
                Tab::Wallet => self.tab_wallet(ui),
                Tab::Send => self.tab_send(ui),
                Tab::History => self.tab_history(ui),
            }
        });

        ctx.request_repaint_after(Duration::from_millis(250));
    }
}

impl WalletApp {
    fn tab_wallet(&mut self, ui: &mut egui::Ui) {
        ui.heading("Кошелёк");
        ui.add_space(6.0);

        if let Some(err) = &self.wallet_error {
            ui.colored_label(egui::Color32::RED, err);
            ui.add_space(4.0);
        }

        ui.horizontal(|ui| {
            if ui.button("➕ Создать новый").clicked() {
                self.create_wallet();
            }
            ui.label("Файл:");
            let mut path = self.wallet_path.to_string_lossy().to_string();
            if ui.add(egui::TextEdit::singleline(&mut path).desired_width(200.0)).changed() {
                self.wallet_path = PathBuf::from(path);
            }
            if ui.button("📂 Открыть").clicked() {
                self.open_wallet();
            }
        });
        ui.add_space(8.0);
        ui.separator();
        ui.add_space(6.0);

        if let Some(_) = self.account {
            ui.label("Ваш публичный адрес (отправляйте его отправителям):");
            let mut addr = self.address_hex.clone();
            ui.add(
                egui::TextEdit::multiline(&mut addr)
                    .font(egui::FontId::monospace(13.0))
                    .desired_rows(4)
                    .interactive(false),
            );
            if ui.button("Скопировать адрес").clicked() {
                ui.ctx().copy_text(self.address_hex.clone());
                self.push_log("адрес скопирован");
            }
            ui.add_space(6.0);
            if ui.small_button(if self.show_mnemonic { "скрыть seed-фразу" } else { "показать seed-фразу" }).clicked() {
                self.show_mnemonic = !self.show_mnemonic;
            }
            if self.show_mnemonic && !self.mnemonic.is_empty() {
                ui.colored_label(egui::Color32::GOLD, "Секретно! Seed-фраза восстанавливает кошелёк:");
                let mut m = self.mnemonic.clone();
                ui.add(
                    egui::TextEdit::multiline(&mut m)
                        .font(egui::FontId::monospace(13.0))
                        .desired_rows(3)
                        .interactive(false),
                );
                if ui.button("Скопировать фразу").clicked() {
                    ui.ctx().copy_text(self.mnemonic.clone());
                }
            }
        } else {
            ui.label("Кошелёк не открыт. Создайте новый или укажите файл и нажмите «Открыть».");
            ui.add_space(8.0);
            ui.separator();
            ui.add_space(6.0);
            ui.label("Импорт по seed-фразе:");
            let mut imp = self.import_text.clone();
            if ui.add(
                egui::TextEdit::multiline(&mut imp)
                    .hint_text("12 слов через пробел…")
                    .desired_rows(3),
            ).changed() {
                self.import_text = imp;
            }
            ui.horizontal(|ui| {
                ui.label("Козырёк (необязательно):");
                let mut pass = self.import_pass.clone();
                if ui.add(egui::TextEdit::singleline(&mut pass).password(true).desired_width(160.0)).changed() {
                    self.import_pass = pass;
                }
            });
            if ui.button("Импортировать").clicked() {
                self.import_wallet();
            }
        }

        ui.add_space(10.0);
        ui.separator();
        ui.add_space(4.0);
        ui.colored_label(egui::Color32::GRAY, "Файл кошелька не зашифрован — храните его в тайне.");
    }

    fn tab_send(&mut self, ui: &mut egui::Ui) {
        ui.heading("Отправить OBSD");
        ui.add_space(6.0);

        if self.account.is_none() {
            ui.colored_label(egui::Color32::GOLD, "Сначала создайте или откройте кошелёк (вкладка «Кошелёк»).");
            return;
        }
        if let Some(b) = self.balance_atoms {
            ui.label(format!("Доступно: {}", format_obsd(b)));
        }
        ui.add_space(4.0);

        ui.label("Адрес получателя (128 hex):");
        let mut to = self.to_address.clone();
        if ui.add(
            egui::TextEdit::multiline(&mut to)
                .font(egui::FontId::monospace(13.0))
                .desired_rows(3)
                .hint_text("view||spend публичного адреса…"),
        ).changed() {
            self.to_address = to;
        }
        ui.add_space(6.0);

        ui.horizontal(|ui| {
            ui.label("Сумма (OBSD):");
            if ui.add(egui::TextEdit::singleline(&mut self.amount_text).desired_width(120.0).hint_text("0.00")).changed() {}
            ui.label("Комиссия (необяз.):");
            if ui.add(egui::TextEdit::singleline(&mut self.fee_text).desired_width(100.0).hint_text("авто")).changed() {}
        });
        ui.add_space(8.0);

        if ui.add_enabled(!self.busy, egui::Button::new("📤 Отправить").min_size(egui::vec2(180.0, 36.0))).clicked() {
            self.send_tx();
        }
        if self.busy {
            ui.spinner();
            ui.label("отправка…");
        }
        if let Some(err) = &self.last_error {
            ui.colored_label(egui::Color32::RED, err);
        }
        if let Some(txid) = &self.last_txid {
            ui.colored_label(egui::Color32::DARK_GREEN, format!("✅ Принято, txid: {txid}"));
        }
    }

    fn tab_history(&mut self, ui: &mut egui::Ui) {
        ui.heading("История");
        ui.add_space(4.0);
        if self.account.is_none() {
            ui.colored_label(egui::Color32::GOLD, "Сначала создайте или откройте кошелёк.");
            return;
        }
        if ui.button("🔄 Обновить историю").clicked() {
            self.refresh_history();
        }
        ui.add_space(6.0);
        if self.outputs.is_empty() {
            ui.label("Выходов пока нет (или история ещё не загружена).");
            return;
        }
        egui::ScrollArea::vertical().show(ui, |ui| {
            egui::Grid::new("outputs").striped(true).min_row_height(20.0).show(ui, |ui| {
                ui.strong("Высота");
                ui.strong("Tx");
                ui.strong("Сумма");
                ui.strong("Статус");
                ui.end_row();
                for row in &self.outputs {
                    ui.label(row.height.to_string());
                    ui.label(egui::RichText::new(short_tx(&row.txid)).monospace());
                    ui.label(format_obsd(row.amount));
                    ui.colored_label(
                        if row.spent { egui::Color32::GRAY } else { egui::Color32::DARK_GREEN },
                        if row.spent { "потрачен" } else { "доступен" },
                    );
                    ui.end_row();
                }
            });
        });
    }
}

fn short_tx(txid: &str) -> String {
    if txid.len() <= 16 {
        txid.to_string()
    } else {
        format!("{}…{}", &txid[..8], &txid[txid.len() - 4..])
    }
}

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([900.0, 640.0])
            .with_title("OBSD Wallet — кошелёк Obsidian"),
        ..Default::default()
    };
    eframe::run_native("OBSD Wallet", options, Box::new(|cc| Ok(Box::new(WalletApp::new(cc)))))
}