// One-shot patcher: wires BIP39 mnemonic into site/wallet/index.html.
// Verifies every replacement anchor before writing; aborts (file untouched) on any miss.
import { readFileSync, writeFileSync } from "node:fs";
import { execFileSync } from "node:child_process";

const path = "D:/newcoin/site/wallet/index.html";
let t = readFileSync(path, "utf8");
const nl = t.includes("\r\n") ? "\r\n" : "\n";
console.log("line endings:", nl === "\r\n" ? "CRLF" : "LF");

const L = (lines) => lines.join(nl);
const pairs = [];
function add(expect, oldLines, newLines) {
  pairs.push({ o: L(oldLines), n: L(newLines), expect });
}

// ---------- P1: script tags ----------
add(1,
  [`<script src="js/umbra-crypto.js"></script>`],
  [
    `<script src="js/umbra-crypto.js"></script>`,
    `<script src="js/bip39-wordlist.js"></script>`,
    `<script src="js/umbra-bip39.js"></script>`,
  ]);

// ---------- P2: HTML create_desc default ----------
add(1,
  [`<p data-i18n="create_desc">Случайный сид (64 байта) генерируется в браузере. Запишите его — это единственный способ восстановления.</p>`],
  [`<p data-i18n="create_desc">Случайная сид-фраза (12 слов, BIP39) генерируется в браузере. Запишите её — это единственный способ восстановления.</p>`]);

// ---------- P3: HTML import_desc default ----------
add(1,
  [`<p data-i18n="import_desc">Вставьте секретный ключ (128 hex-символов: view || spend).</p>`],
  [`<p data-i18n="import_desc">Вставьте секретный ключ (128 hex-символов) или сид-фразу (12/15/18/21/24 слова, BIP39).</p>`]);

// ---------- P4: textarea placeholder + passphrase input ----------
add(1,
  [`<textarea id="import-secret" class="mono" spellcheck="false" data-i18n-ph="import_ph" placeholder="128 hex-символов…"></textarea>`],
  [
    `<textarea id="import-secret" class="mono" spellcheck="false" data-i18n-ph="import_ph" placeholder="128 hex или сид-фраза…"></textarea>`,
    `          <label class="f" style="margin-top:12px" data-i18n="passphrase_label">Семейная фраза (опционально)</label>`,
    `          <input type="password" id="import-passphrase" class="mono" autocomplete="off" spellcheck="false">`,
  ]);

// ---------- P5: backup view — mnemonic block above hex seed ----------
add(1,
  [`<label class="f" data-i18n="backup_seed_label">Сид (64 байта, hex)</label>`],
  [
    `<label class="f" data-i18n="backup_mnemonic_label">Сид-фраза (12 слов BIP39)</label>`,
    `        <div class="hex" id="backup-mnemonic"></div>`,
    `        <div class="row" style="margin-top:10px">`,
    `          <button class="btn-ghost btn-sm" id="btn-copy-mnemonic" data-i18n="copy">Копировать</button>`,
    `        </div>`,
    `        <label class="f" style="margin-top:18px" data-i18n="backup_seed_label">Сид в hex (запасной вариант)</label>`,
  ]);

// ---------- P6: HTML backup_confirm default ----------
add(1,
  [`<span data-i18n="backup_confirm">Я записал(а) сид и понимаю, что без него доступ к средствам восстановить невозможно.</span>`],
  [`<span data-i18n="backup_confirm">Я записал(а) сид-фразу и понимаю, что без неё доступ к средствам восстановить невозможно.</span>`]);

// ---------- P7: RU dict create_desc ----------
add(1,
  [`    create_desc: "Случайный сид (64 байта) генерируется в браузере. Запишите его — это единственный способ восстановления.",`],
  [`    create_desc: "Случайная сид-фраза (12 слов, BIP39) генерируется в браузере. Запишите её — это единственный способ восстановления.",`]);

// ---------- P8: RU dict import_desc ----------
add(1,
  [`    import_desc: "Вставьте секретный ключ (128 hex-символов: view || spend).",`],
  [`    import_desc: "Вставьте секретный ключ (128 hex-символов) или сид-фразу (12/15/18/21/24 слова, BIP39).",`]);

// ---------- P9: RU dict import_ph ----------
add(1,
  [`    import_ph: "128 hex-символов…",`],
  [`    import_ph: "128 hex или сид-фраза…",`]);

// ---------- P10: RU dict err_bad_secret ----------
add(1,
  [`    err_bad_secret: "Неверный секрет: нужно ровно 128 hex-символов и каноничные скаляры (< L).",`],
  [`    err_bad_secret: "Неверный ключ: 128 hex-символов с каноничными скалярами (< L) либо корректная сид-фраза (12/15/18/21/24 слова с верной контрольной суммой).",`]);

// ---------- P11: RU dict backup_title ----------
add(1,
  [`    backup_title: "Сохраните сид",`],
  [`    backup_title: "Сохраните сид-фразу",`]);

// ---------- P12: RU dict backup_seed_label + new keys ----------
add(1,
  [`    backup_seed_label: "Сид (64 байта, hex)",`],
  [
    `    backup_seed_label: "Сид в hex (запасной вариант)",`,
    `    backup_mnemonic_label: "Сид-фраза (12 слов BIP39)",`,
    `    passphrase_label: "Семейная фраза (опционально)",`,
  ]);

// ---------- P13: RU dict backup_confirm ----------
add(1,
  [`    backup_confirm: "Я записал(а) сид и понимаю, что без него доступ к средствам восстановить невозможно.",`],
  [`    backup_confirm: "Я записал(а) сид-фразу и понимаю, что без неё доступ к средствам восстановить невозможно.",`]);

// ---------- P14: EN dict create_desc ----------
add(1,
  [`    create_desc: "A random 64-byte seed is generated in the browser. Write it down — it is the only way to recover funds.",`],
  [`    create_desc: "A random 12-word seed phrase (BIP39) is generated in the browser. Write it down — it is the only way to recover funds.",`]);

// ---------- P15: EN dict import_desc ----------
add(1,
  [`    import_desc: "Paste the secret key (128 hex chars: view || spend).",`],
  [`    import_desc: "Paste the secret key (128 hex chars) or a seed phrase (12/15/18/21/24 BIP39 words).",`]);

// ---------- P16: EN dict import_ph ----------
add(1,
  [`    import_ph: "128 hex chars…",`],
  [`    import_ph: "128 hex chars or seed phrase…",`]);

// ---------- P17: EN dict err_bad_secret ----------
add(1,
  [`    err_bad_secret: "Invalid secret: exactly 128 hex chars and canonical scalars (< L) required.",`],
  [`    err_bad_secret: "Invalid key: 128 hex chars with canonical scalars (< L), or a valid seed phrase (12/15/18/21/24 words with a correct checksum).",`]);

// ---------- P18: EN dict backup_title ----------
add(1,
  [`    backup_title: "Write down the seed",`],
  [`    backup_title: "Write down the seed phrase",`]);

// ---------- P19: EN dict backup_seed_label + new keys ----------
add(1,
  [`    backup_seed_label: "Seed (64 bytes, hex)",`],
  [
    `    backup_seed_label: "Seed in hex (fallback)",`,
    `    backup_mnemonic_label: "Seed phrase (12 BIP39 words)",`,
    `    passphrase_label: "Passphrase (optional)",`,
  ]);

// ---------- P20: EN dict backup_confirm ----------
add(1,
  [`    backup_confirm: "I wrote the seed down and understand that without it the funds cannot be recovered.",`],
  [`    backup_confirm: "I wrote the seed phrase down and understand that without it the funds cannot be recovered.",`]);

// ---------- P21: renderBackup shows mnemonic ----------
add(1,
  [`  $("#backup-seed").textContent = pendingWallet.seed;`],
  [
    `  $("#backup-mnemonic").textContent = pendingWallet.mnemonic || "";`,
    `  $("#backup-seed").textContent = pendingWallet.seed;`,
  ]);

// ---------- P22: copy-mnemonic handler ----------
add(1,
  [
    `  $("#btn-copy-seed").addEventListener("click", () => {`,
    `    if (pendingWallet) copyText(pendingWallet.seed);`,
    `  });`,
  ],
  [
    `  $("#btn-copy-seed").addEventListener("click", () => {`,
    `    if (pendingWallet) copyText(pendingWallet.seed);`,
    `  });`,
    `  $("#btn-copy-mnemonic").addEventListener("click", () => {`,
    `    if (pendingWallet && pendingWallet.mnemonic) copyText(pendingWallet.mnemonic);`,
    `  });`,
  ]);

// ---------- P23: create handler -> BIP39 mnemonic ----------
add(1,
  [
    `  $("#btn-create").addEventListener("click", () => {`,
    `    const seedBytes = new Uint8Array(64);`,
    `    crypto.getRandomValues(seedBytes);`,
    `    const seedHex = UmbraCrypto.toHex(seedBytes);`,
    `    try {`,
    `      const w = UmbraCrypto.newWallet(seedHex);`,
    `      pendingWallet = { seed: seedHex, secret: w.secret, address: w.address, mode: "full" };`,
    `      location.hash = "#/backup";`,
    `    } catch (e) {`,
    `      alert(e.message);`,
    `    }`,
    `  });`,
  ],
  [
    `  $("#btn-create").addEventListener("click", async () => {`,
    `    try {`,
    `      const mnemonic = UmbraBip39.generateMnemonic(12);`,
    `      const w = await UmbraBip39.walletFromMnemonic(mnemonic, "");`,
    `      pendingWallet = { seed: w.seed, mnemonic: w.mnemonic, secret: w.secret, address: w.address, mode: "full" };`,
    `      location.hash = "#/backup";`,
    `    } catch (e) {`,
    `      alert(e.message);`,
    `    }`,
    `  });`,
  ]);

// ---------- P24: backup-save persists mnemonic ----------
add(1,
  [`      saveWallet({ secret: pendingWallet.secret, mode: "full" });`],
  [
    `      const toSave = { secret: pendingWallet.secret, mode: "full" };`,
    `      if (pendingWallet.mnemonic) toSave.mnemonic = pendingWallet.mnemonic;`,
    `      saveWallet(toSave);`,
  ]);

// ---------- P25: import handler -> hex secret OR mnemonic (+passphrase) ----------
add(1,
  [
    `  $("#btn-import").addEventListener("click", () => {`,
    `    const msg = $("#import-msg");`,
    `    msg.textContent = "";`,
    `    const secret = $("#import-secret").value.trim().toLowerCase();`,
    `    if (!HEX128.test(secret)) { msg.textContent = t("err_bad_secret"); return; }`,
    `    let w;`,
    `    try { w = UmbraCrypto.importWallet(secret); } catch (e) { msg.textContent = t("err_bad_secret"); return; }`,
    `    const mode = document.querySelector('input[name="imode"]:checked').value;`,
    `    try {`,
    `      saveWallet({ secret: w.secret, mode });`,
    `      walletRenderedFor = null;`,
    `      $("#import-secret").value = "";`,
    `      location.hash = "#/wallet";`,
    `    } catch (e) {`,
    `      msg.textContent = e.message || String(e);`,
    `    }`,
    `  });`,
  ],
  [
    `  $("#btn-import").addEventListener("click", async () => {`,
    `    const msg = $("#import-msg");`,
    `    msg.textContent = "";`,
    `    const raw = $("#import-secret").value.trim();`,
    `    const mode = document.querySelector('input[name="imode"]:checked').value;`,
    `    const passphrase = $("#import-passphrase").value || "";`,
    `    let secret = null, mnemonic = null;`,
    `    const candidate = raw.toLowerCase();`,
    `    if (HEX128.test(candidate)) {`,
    `      try { secret = UmbraCrypto.importWallet(candidate).secret; } catch (e) { msg.textContent = t("err_bad_secret"); return; }`,
    `    } else {`,
    `      try {`,
    `        const w = await UmbraBip39.walletFromMnemonic(raw, passphrase);`,
    `        secret = w.secret;`,
    `        mnemonic = w.mnemonic;`,
    `      } catch (e) { msg.textContent = t("err_bad_secret"); return; }`,
    `    }`,
    `    try {`,
    `      const toSave = { secret, mode };`,
    `      if (mnemonic) toSave.mnemonic = mnemonic;`,
    `      saveWallet(toSave);`,
    `      walletRenderedFor = null;`,
    `      $("#import-secret").value = "";`,
    `      $("#import-passphrase").value = "";`,
    `      location.hash = "#/wallet";`,
    `    } catch (e) {`,
    `      msg.textContent = e.message || String(e);`,
    `    }`,
    `  });`,
  ]);

// ---------- P26: latent bug — applyLang called undefined render() ----------
add(1,
  [`if (booted) render();`],
  [`if (booted) route();`]);

// ---------- verify all anchors ----------
let bad = 0;
for (const p of pairs) {
  const found = t.split(p.o).length - 1;
  if (found < p.expect) {
    console.error(`MISS found=${found} expect>=${p.expect}: ${p.o.slice(0, 90).replace(nl, " | ")}`);
    bad++;
  }
}
if (bad > 0) {
  console.error(`ABORTED: ${bad} anchor(s) not found, file untouched.`);
  process.exit(1);
}

// ---------- apply ----------
for (const p of pairs) t = t.split(p.o).join(p.n);

// ---------- post-checks ----------
const count = (s) => t.split(s).length - 1;
const checks = [
  ["passphrase_label", 3],            // 2 dicts + 1 HTML data-i18n
  ["backup_mnemonic_label", 3],       // 2 dicts + 1 HTML data-i18n
  ["btn-copy-mnemonic", 2],           // handler + button
  ["backup-mnemonic", 2],             // div id + renderBackup JS ref
  ["UmbraBip39.generateMnemonic", 1],
  ["UmbraBip39.walletFromMnemonic", 2],
  ["if (booted) render();", 0],
];
let cbad = 0;
for (const [needle, want] of checks) {
  const got = count(needle);
  if (got !== want) { console.error(`POSTCHECK FAIL "${needle}": got ${got}, want ${want}`); cbad++; }
}
if (cbad > 0) { console.error("ABORTED: post-checks failed, file untouched."); process.exit(1); }

// dict key parity RU vs EN (quick heuristic: every key line pattern appears in both dicts)
const ruKeys = (t.match(/^\s{4}[a-z_]+:/gm) || []).length;

writeFileSync(path, t, "utf8");
console.log(`OK: ${pairs.length} replacements applied, post-checks passed, dict key-lines=${ruKeys}`);

// ---------- syntax-check the inline <script> ----------
const m = t.match(/<script>\s*\n"use strict";([\s\S]*?)<\/script>/);
if (!m) { console.error("inline script not found for syntax check"); process.exit(1); }
const jsFile = "D:/newcoin/tests/wallet-js/_inline-check.js";
writeFileSync(jsFile, `"use strict";${m[1]}`, "utf8");
try {
  execFileSync(process.execPath, ["--check", jsFile], { stdio: "inherit" });
  console.log("inline JS syntax: OK");
} catch {
  console.error("inline JS syntax: FAILED");
  process.exit(1);
}