"use strict";

/* ============================== i18n ============================== */

const I18N = {
  ru: {
    page_title: "OBSIDIAN — кошелёк",
    nav_wallet: "кошелёк",
    landing_title: "Кошелёк Obsidian",
    landing_sub: "Ключи генерируются в вашем браузере и не покидают его, кроме как в запросах к вашему узлу. Баланс и история — через scan, отправка — через send.",
    warn_title: "⚠ Удалённый кошелёк — читайте перед использованием",
    warn_1: "Секретный ключ отправляется узлу при каждом запросе (scan / send). Владелец узла технически может его получить.",
    warn_2: "Используйте только доверенные узлы. Для крупных сумм — локальный узел и свой RPC-адрес.",
    warn_3: "Секрет хранится в localStorage этого браузера. На чужих машинах нажимайте «Заблокировать».",
    create_title: "Создать кошелёк",
    create_desc: "Случайная сид-фраза (12 слов, BIP39) генерируется в браузере. Запишите её — это единственный способ восстановления.",
    create_btn: "Создать",
    import_title: "Импортировать",
    import_desc: "Вставьте секретный ключ (128 hex-символов) или сид-фразу (12/15/18/21/24 слова, BIP39).",
    import_ph: "128 hex или сид-фраза…",
    import_full: "полный кошелёк",
    import_watch: "только чтение",
    import_btn: "Импортировать",
    err_bad_secret: "Неверный ключ: 128 hex-символов с каноничными скалярами (< L) либо корректная сид-фраза (12/15/18/21/24 слова с верной контрольной суммой).",
    settings_title: "Подключение к узлу",
    rpc_label: "RPC-адрес узла (JSON-RPC 2.0)",
    rpc_save: "Сохранить",
    rpc_reset: "По умолчанию",
    rpc_saved: "Сохранено",
    rpc_default: "Адрес узла сброшен на значение по умолчанию.",
    backup_title: "Сохраните сид-фразу",
    backup_desc: "Это единственная копия ключей. Запишите её офлайн и никому не отправляйте. Кошелёк не сохраняется, пока вы не подтвердите, что записали сид.",
    backup_seed_label: "Сид в hex (запасной вариант)",
    backup_mnemonic_label: "Сид-фраза (12 слов BIP39)",
    passphrase_label: "Семейная фраза (опционально)",
    backup_addr_label: "Адрес кошелька (128 hex: view || spend)",
    backup_confirm: "Я записал(а) сид-фразу и понимаю, что без неё доступ к средствам восстановить невозможно.",
    backup_save: "Сохранить кошелёк",
    backup_leave: "Отмена",
    wallet_title: "Кошелёк",
    watch_tag: "режим: только чтение",
    warn_inline: "Узел видит ваш секретный ключ при каждом запросе. Используйте доверенный узел.",
    wallet_addr_title: "Ваш адрес",
    copy: "Копировать",
    copied: "Скопировано",
    wallet_balance_title: "Баланс",
    atoms_hint: "атомы — делимое монеты",
    wallet_refresh: "Обновить",
    send_title: "Отправить",
    send_addr_label: "Адрес получателя (128 hex)",
    send_addr_ph: "view||spend, 128 hex…",
    send_amount_label: "Сумма, атомы",
    send_fee_label: "Комиссия",
    send_btn: "Отправить",
    send_sending: "Отправка…",
    send_ok: "Транзакция принята: ",
    err_bad_addr: "Адрес получателя: нужно 128 hex-символов.",
    err_bad_amount: "Сумма: целое число атомов, больше нуля.",
    watch_title: "Режим только чтения",
    watch_desc: "Отправка отключена интерфейсом. Секрет всё равно хранится в этом браузере — настоящий view-only требует поддержки на стороне узла.",
    history_title: "История выходов",
    col_height: "Высота",
    col_tx: "Транзакция",
    col_idx: "Вых.",
    col_amount: "Сумма",
    col_status: "Статус",
    st_spent: "потрачен",
    st_unspent: "доступен",
    empty_history: "Выходов не найдено. Баланс: 0.",
    loading: "Загрузка…",
    lock_btn: "Заблокировать кошелёк",
    http_err: "Ошибка сети",
    rpc_err: "Ошибка узла",
    foot_home: "Главная",
    foot_explorer: "Обозреватель",
    foot_docs: "API",
    foot_testnet: "тестовая сеть",
    dash: "—"
  },
  en: {
    page_title: "OBSIDIAN — wallet",
    nav_wallet: "wallet",
    landing_title: "Obsidian Wallet",
    landing_sub: "Keys are generated in your browser and leave it only as requests to your node. Balance and history via scan, sending via send.",
    warn_title: "⚠ Remote wallet — read before use",
    warn_1: "The secret key is sent to the node on every request (scan / send). The node operator could technically obtain it.",
    warn_2: "Use trusted nodes only. For meaningful amounts, run a local node and set your own RPC address.",
    warn_3: "The secret is stored in this browser's localStorage. On shared machines, always press “Lock”.",
    create_title: "Create wallet",
    create_desc: "A random 12-word seed phrase (BIP39) is generated in the browser. Write it down — it is the only way to recover funds.",
    create_btn: "Create",
    import_title: "Import",
    import_desc: "Paste the secret key (128 hex chars) or a seed phrase (12/15/18/21/24 BIP39 words).",
    import_ph: "128 hex chars or seed phrase…",
    import_full: "full wallet",
    import_watch: "read-only",
    import_btn: "Import",
    err_bad_secret: "Invalid key: 128 hex chars with canonical scalars (< L), or a valid seed phrase (12/15/18/21/24 words with a correct checksum).",
    settings_title: "Node connection",
    rpc_label: "Node RPC address (JSON-RPC 2.0)",
    rpc_save: "Save",
    rpc_reset: "Default",
    rpc_saved: "Saved",
    rpc_default: "Node address reset to default.",
    backup_title: "Write down the seed phrase",
    backup_desc: "This is the only copy of your keys. Write it offline and never share it. The wallet is not saved until you confirm you stored the seed.",
    backup_seed_label: "Seed in hex (fallback)",
    backup_mnemonic_label: "Seed phrase (12 BIP39 words)",
    passphrase_label: "Passphrase (optional)",
    backup_addr_label: "Wallet address (128 hex: view || spend)",
    backup_confirm: "I wrote the seed phrase down and understand that without it the funds cannot be recovered.",
    backup_save: "Save wallet",
    backup_leave: "Cancel",
    wallet_title: "Wallet",
    watch_tag: "mode: read-only",
    warn_inline: "The node sees your secret key on every request. Use a trusted node.",
    wallet_addr_title: "Your address",
    copy: "Copy",
    copied: "Copied",
    wallet_balance_title: "Balance",
    atoms_hint: "atoms — smallest unit",
    wallet_refresh: "Refresh",
    send_title: "Send",
    send_addr_label: "Recipient address (128 hex)",
    send_addr_ph: "view||spend, 128 hex…",
    send_amount_label: "Amount, atoms",
    send_fee_label: "Fee",
    send_btn: "Send",
    send_sending: "Sending…",
    send_ok: "Transaction accepted: ",
    err_bad_addr: "Recipient address: 128 hex chars required.",
    err_bad_amount: "Amount: a positive integer number of atoms.",
    watch_title: "Read-only mode",
    watch_desc: "Sending is disabled in the UI. The secret is still stored in this browser — true view-only requires node-side support.",
    history_title: "Output history",
    col_height: "Height",
    col_tx: "Transaction",
    col_idx: "Out",
    col_amount: "Amount",
    col_status: "Status",
    st_spent: "spent",
    st_unspent: "available",
    empty_history: "No outputs found. Balance: 0.",
    loading: "Loading…",
    lock_btn: "Lock wallet",
    http_err: "Network error",
    rpc_err: "Node error",
    foot_home: "Home",
    foot_explorer: "Explorer",
    foot_docs: "API",
    foot_testnet: "testnet",
    dash: "—"
  }
};

const $ = (s) => document.querySelector(s);
let lang = "ru";
let booted = false;
const t = (k) => (I18N[lang] && I18N[lang][k]) || I18N.en[k] || k;
const loc = () => (lang === "ru" ? "ru-RU" : "en-US");

function detectLang() {
  try {
    const saved = localStorage.getItem("obsidian-lang");
    if (saved === "ru" || saved === "en") return saved;
  } catch (e) { /* ignore */ }
  return (navigator.language || "ru").toLowerCase().startsWith("ru") ? "ru" : "en";
}

function applyLang(l) {
  lang = l === "en" ? "en" : "ru";
  try { localStorage.setItem("obsidian-lang", lang); } catch (e) { /* ignore */ }
  document.documentElement.lang = lang;
  document.title = t("page_title");
  document.querySelectorAll("[data-i18n]").forEach((el) => { el.textContent = t(el.getAttribute("data-i18n")); });
  document.querySelectorAll("[data-i18n-ph]").forEach((el) => { el.placeholder = t(el.getAttribute("data-i18n-ph")); });
  $("#btn-ru").classList.toggle("on", lang === "ru");
  $("#btn-en").classList.toggle("on", lang === "en");
  if (booted) route();
}

/* ============================== storage ============================== */

const LS_WALLET = "obsidian-wallet";
const LS_RPC = "obsidian-rpc-url";
const HEX128 = /^[0-9a-fA-F]{128}$/;

let pendingWallet = null; // { seed, secret, address } — только в памяти, до подтверждения

function loadWallet() {
  try {
    const w = JSON.parse(localStorage.getItem(LS_WALLET));
    if (w && typeof w.secret === "string" && HEX128.test(w.secret)) return w;
  } catch (e) { /* ignore */ }
  return null;
}
function saveWallet(w) { localStorage.setItem(LS_WALLET, JSON.stringify(w)); }
function clearWallet() { try { localStorage.removeItem(LS_WALLET); } catch (e) { /* ignore */ } }

function defaultRpcUrl() {
  return ((window.OBSIDIAN_GATEWAY || "/obsidian/api").replace(/\/+$/, "")) + "/rpc";
}
function rpcUrl() {
  try {
    const u = localStorage.getItem(LS_RPC);
    if (u && /^https?:\/\//i.test(u)) return u;
  } catch (e) { /* ignore */ }
  return defaultRpcUrl();
}

/* ============================== RPC ============================== */

let rpcId = 0;
async function rpc(method, params) {
  const ctl = new AbortController();
  const to = setTimeout(() => ctl.abort(), 20000);
  try {
    const res = await fetch(rpcUrl(), {
      method: "POST",
      signal: ctl.signal,
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ jsonrpc: "2.0", id: ++rpcId, method, params: params || {} })
    });
    if (!res.ok) throw new Error(t("http_err") + " (" + res.status + ")");
    const j = await res.json();
    if (j.error) throw new Error((j.error && j.error.message) || (t("rpc_err") + " " + (j.error && j.error.code)));
    return j.result;
  } finally {
    clearTimeout(to);
  }
}

/* ============================== helpers ============================== */

function esc(s) {
  return String(s == null ? "" : s).replace(/[&<>"']/g, (c) => (
    { "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" }[c]
  ));
}

function fmtNum(n) {
  try { return Number(n).toLocaleString(loc()); } catch (e) { return String(n); }
}

async function copyText(text, statusEl) {
  try {
    await navigator.clipboard.writeText(text);
  } catch (e) {
    const ta = document.createElement("textarea");
    ta.value = text; document.body.appendChild(ta); ta.select();
    try { document.execCommand("copy"); } catch (e2) { /* ignore */ }
    document.body.removeChild(ta);
  }
  if (statusEl) {
    statusEl.textContent = t("copied");
    setTimeout(() => { statusEl.textContent = ""; }, 1800);
  }
}

function explorerTxUrl(txid) { return "../explorer/#/tx/" + encodeURIComponent(txid); }

/* QR: kazuhikoarase qrcode-generator -> own SVG renderer */
function qrSvg(text) {
  const qr = qrcode(0, "M");
  qr.addData(text);
  qr.make();
  const n = qr.getModuleCount();
  const m = 2; // quiet zone в модулях
  const size = n + m * 2;
  let d = "";
  for (let r = 0; r < n; r++) {
    for (let c = 0; c < n; c++) {
      if (qr.isDark(r, c)) d += "M" + (c + m) + " " + (r + m) + "h1v1h-1z";
    }
  }
  return '<svg viewBox="0 0 ' + size + " " + size + '" xmlns="http://www.w3.org/2000/svg" shape-rendering="crispEdges">' +
    '<rect width="' + size + '" height="' + size + '" fill="#ffffff"/>' +
    '<path d="' + d + '" fill="#0A0B0F"/></svg>';
}

/* ============================== views / routing ============================== */

function showView(id) {
  ["view-landing", "view-backup", "view-wallet"].forEach((v) => {
    $("#" + v).classList.toggle("hide", v !== id);
  });
}

function route() {
  const h = (location.hash || "#/").replace(/^#\/?/, "");
  const w = loadWallet();
  if (h === "backup") {
    if (!pendingWallet) { location.hash = "#/"; return; }
    showView("view-backup");
    renderBackup();
  } else if (h === "wallet") {
    if (!w) { location.hash = "#/"; return; }
    showView("view-wallet");
    renderWallet(w);
  } else {
    showView("view-landing");
    renderLanding();
  }
}

function renderLanding() {
  $("#rpc-url").value = rpcUrl();
}

function renderBackup() {
  $("#backup-mnemonic").textContent = pendingWallet.mnemonic || "";
  $("#backup-seed").textContent = pendingWallet.seed;
  $("#backup-address").textContent = pendingWallet.address;
  $("#backup-confirm").checked = false;
  $("#btn-backup-save").disabled = true;
  $("#backup-msg").textContent = "";
}

let walletRenderedFor = null;
function renderWallet(w) {
  const watch = w.mode === "watch";
  $("#wallet-mode-tag").classList.toggle("hide", !watch);
  $("#send-card").classList.toggle("hide", watch);
  $("#watch-note-card").classList.toggle("hide", !watch);

  const changed = walletRenderedFor !== w.secret;
  walletRenderedFor = w.secret;
  $("#wallet-address").textContent = w.address;
  if (changed) {
    try { $("#wallet-qr").innerHTML = qrSvg(w.address); } catch (e) { $("#wallet-qr").innerHTML = ""; }
    $("#send-address").value = "";
    $("#send-amount").value = "";
    $("#send-fee").value = "";
    $("#send-msg").textContent = "";
    $("#send-msg").className = "msg";
  }
  if (changed) refreshWallet(w);
}

/* ============================== wallet actions ============================== */

async function refreshWallet(w) {
  $("#balance-status").textContent = t("loading");
  $("#history-body").innerHTML = '<tr><td colspan="5" class="muted">' + esc(t("loading")) + "</td></tr>";
  $("#history-msg").textContent = "";
  try {
    const [bal, scan] = await Promise.all([
      rpc("get_balance", { secret: w.secret }),
      rpc("scan", { secret: w.secret })
    ]);
    $("#wallet-balance").textContent = fmtNum(bal.balance);
    $("#balance-status").textContent = "";
    renderHistory(scan.outputs || []);
  } catch (e) {
    $("#balance-status").textContent = "";
    $("#wallet-balance").textContent = t("dash");
    $("#history-body").innerHTML = "";
    $("#history-msg").textContent = e.message || String(e);
  }
}

function renderHistory(outputs) {
  const body = $("#history-body");
  if (!outputs.length) {
    body.innerHTML = '<tr><td colspan="5" class="muted">' + esc(t("empty_history")) + "</td></tr>";
    return;
  }
  const sorted = outputs.slice().sort((a, b) => (b.height - a.height) || (b.out_idx - a.out_idx));
  body.innerHTML = sorted.map((o) => {
    const badge = o.spent
      ? '<span class="badge spent">' + esc(t("st_spent")) + "</span>"
      : '<span class="badge unspent">' + esc(t("st_unspent")) + "</span>";
    const short = o.txid.slice(0, 16) + "…";
    return "<tr>" +
      "<td>" + esc(o.height) + "</td>" +
      '<td><a href="' + esc(explorerTxUrl(o.txid)) + '" title="' + esc(o.txid) + '">' + esc(short) + "</a></td>" +
      "<td>" + esc(o.out_idx) + "</td>" +
      "<td>" + fmtNum(o.amount) + "</td>" +
      "<td>" + badge + "</td>" +
      "</tr>";
  }).join("");
}

async function doSend(w) {
  const msg = $("#send-msg");
  msg.className = "msg";
  const address = $("#send-address").value.trim().toLowerCase();
  const amount = Number($("#send-amount").value);
  const feeRaw = $("#send-fee").value.trim();
  const fee = feeRaw === "" ? 10 : Number(feeRaw);

  if (!HEX128.test(address)) { msg.className = "msg err"; msg.textContent = t("err_bad_addr"); return; }
  if (!Number.isInteger(amount) || amount <= 0) { msg.className = "msg err"; msg.textContent = t("err_bad_amount"); return; }
  if (!Number.isInteger(fee) || fee < 0) { msg.className = "msg err"; msg.textContent = t("err_bad_amount"); return; }

  const btn = $("#btn-send");
  btn.disabled = true;
  msg.textContent = t("send_sending");
  try {
    const res = await rpc("send", { secret: w.secret, address, amount, fee });
    msg.className = "msg ok";
    msg.innerHTML = esc(t("send_ok")) + '<a href="' + esc(explorerTxUrl(res.txid)) + '">' + esc(String(res.txid).slice(0, 24)) + "…</a>";
    $("#send-address").value = "";
    $("#send-amount").value = "";
    refreshWallet(w);
  } catch (e) {
    msg.className = "msg err";
    msg.textContent = (e && e.message) || String(e);
  } finally {
    btn.disabled = false;
  }
}

/* ============================== events ============================== */

function bindEvents() {
  $("#btn-ru").addEventListener("click", () => applyLang("ru"));
  $("#btn-en").addEventListener("click", () => applyLang("en"));

  // create
  $("#btn-create").addEventListener("click", async () => {
    try {
      const mnemonic = ObsdBip39.generateMnemonic(12);
      const w = await ObsdBip39.walletFromMnemonic(mnemonic, "");
      pendingWallet = { seed: w.seed, mnemonic: w.mnemonic, secret: w.secret, address: w.address, mode: "full" };
      location.hash = "#/backup";
    } catch (e) {
      alert(e.message);
    }
  });

  // backup confirm / save
  $("#backup-confirm").addEventListener("change", (ev) => {
    $("#btn-backup-save").disabled = !ev.target.checked;
  });
  $("#btn-copy-seed").addEventListener("click", () => {
    if (pendingWallet) copyText(pendingWallet.seed);
  });
  $("#btn-copy-mnemonic").addEventListener("click", () => {
    if (pendingWallet && pendingWallet.mnemonic) copyText(pendingWallet.mnemonic);
  });
  $("#btn-backup-save").addEventListener("click", () => {
    if (!pendingWallet || !$("#backup-confirm").checked) return;
    try {
      const toSave = { secret: pendingWallet.secret, mode: "full" };
      if (pendingWallet.mnemonic) toSave.mnemonic = pendingWallet.mnemonic;
      saveWallet(toSave);
      pendingWallet = null;
      walletRenderedFor = null;
      location.hash = "#/wallet";
    } catch (e) {
      $("#backup-msg").textContent = e.message || String(e);
    }
  });

  // import
  $("#btn-import").addEventListener("click", async () => {
    const msg = $("#import-msg");
    msg.textContent = "";
    const raw = $("#import-secret").value.trim();
    const mode = document.querySelector('input[name="imode"]:checked').value;
    const passphrase = $("#import-passphrase").value || "";
    let secret = null, mnemonic = null;
    const candidate = raw.toLowerCase();
    if (HEX128.test(candidate)) {
      try { secret = ObsdCrypto.importWallet(candidate).secret; } catch (e) { msg.textContent = t("err_bad_secret"); return; }
    } else {
      try {
        const w = await ObsdBip39.walletFromMnemonic(raw, passphrase);
        secret = w.secret;
        mnemonic = w.mnemonic;
      } catch (e) { msg.textContent = t("err_bad_secret"); return; }
    }
    try {
      const toSave = { secret, mode };
      if (mnemonic) toSave.mnemonic = mnemonic;
      saveWallet(toSave);
      walletRenderedFor = null;
      $("#import-secret").value = "";
      $("#import-passphrase").value = "";
      location.hash = "#/wallet";
    } catch (e) {
      msg.textContent = e.message || String(e);
    }
  });

  // rpc settings
  $("#btn-rpc-save").addEventListener("click", () => {
    const u = $("#rpc-url").value.trim();
    if (!/^https?:\/\//i.test(u)) { $("#rpc-msg").textContent = "https://…"; return; }
    try { localStorage.setItem(LS_RPC, u); } catch (e) { /* ignore */ }
    $("#rpc-msg").textContent = t("rpc_saved");
    setTimeout(() => { $("#rpc-msg").textContent = ""; }, 1800);
  });
  $("#btn-rpc-reset").addEventListener("click", () => {
    try { localStorage.removeItem(LS_RPC); } catch (e) { /* ignore */ }
    $("#rpc-url").value = defaultRpcUrl();
    $("#rpc-msg").textContent = t("rpc_default");
    setTimeout(() => { $("#rpc-msg").textContent = ""; }, 1800);
  });

  // wallet actions
  $("#btn-copy-addr").addEventListener("click", () => {
    copyText($("#wallet-address").textContent, $("#copy-status"));
  });
  $("#btn-refresh").addEventListener("click", () => {
    const w = loadWallet();
    if (w) refreshWallet(w);
  });
  $("#btn-send").addEventListener("click", () => {
    const w = loadWallet();
    if (w && w.mode !== "watch") doSend(w);
  });
  $("#btn-lock").addEventListener("click", () => {
    clearWallet();
    walletRenderedFor = null;
    location.hash = "#/";
  });

  window.addEventListener("hashchange", route);
}

/* ============================== boot ============================== */

booted = true;
applyLang(detectLang());
bindEvents();
if (!loadWallet() && (location.hash || "").indexOf("#/wallet") === 0) location.hash = "#/";
route();
