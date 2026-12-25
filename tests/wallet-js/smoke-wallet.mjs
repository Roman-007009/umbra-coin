// Smoke-тест логики кошелька: keygen -> адрес -> QR (то же, что делает index.html)
import { createRequire } from "node:module";
const require = createRequire(import.meta.url);

require("D:/newcoin/site/wallet/js/blake2b.js");
require("D:/newcoin/site/wallet/js/ed25519.js");
const ObsdCrypto = require("D:/newcoin/site/wallet/js/obsidian-crypto.js");
const qrcode = require("D:/newcoin/site/wallet/qrcode.js");

let pass = 0, fail = 0;
function check(name, cond, extra) {
  if (cond) { pass++; console.log("PASS", name); }
  else { fail++; console.log("FAIL", name, extra !== undefined ? JSON.stringify(extra) : ""); }
}

const HEX128 = /^[0-9a-fA-F]{128}$/;

// 1. Детерминированный seed -> newWallet
const seedHex = "a".repeat(128); // фиксированный тестовый сид
const w = ObsdCrypto.newWallet(seedHex);
check("newWallet.secret 128 hex", HEX128.test(w.secret));
check("newWallet.address 128 hex", HEX128.test(w.address));

// 2. importWallet round-trip даёт тот же адрес
const w2 = ObsdCrypto.importWallet(w.secret);
check("import roundtrip address", w2.address === w.address);
check("secretHexOf/import match", ObsdCrypto.secretHexOf(ObsdCrypto.importWallet(w.secret)) === w.secret);

// 3. QR для адреса (128 символов) строится и не пустой
function qrSvg(text) {
  const qr = qrcode(0, "M");
  qr.addData(text);
  qr.make();
  const n = qr.getModuleCount();
  const m = 2;
  const size = n + m * 2;
  let d = "", dark = 0;
  for (let r = 0; r < n; r++)
    for (let c = 0; c < n; c++)
      if (qr.isDark(r, c)) { d += "M" + (c + m) + " " + (r + m) + "h1v1h-1z"; dark++; }
  return { svg: '<svg viewBox="0 0 ' + size + " " + size + '"><path d="' + d + '" fill="#000"/></svg>', n, dark };
}
const q = qrSvg(w.address);
// 128 байт при уровне M — это версия 8 (8*4+17 = 49 модулей)
check("qr moduleCount version 8", q.n === 49, q.n);
check("qr has dark modules", q.dark > 500, q.dark);
check("qr svg well-formed", q.svg.startsWith("<svg") && q.svg.endsWith("</svg>"));

// 4. QR для короткой строки тоже работает (адрес другой аккаунт)
const seedHex2 = "b".repeat(128);
const w3 = ObsdCrypto.newWallet(seedHex2);
const q2 = qrSvg(w3.address);
check("qr second address", q2.dark > 500 && w3.address !== w.address);

// 5. Невалидный секрет отклоняется (как в UI)
let threw = false;
try { ObsdCrypto.importWallet("zz".repeat(64)); } catch (e) { threw = true; }
check("import rejects bad hex", threw);

console.log(`\n${pass} passed, ${fail} failed`);
process.exit(fail ? 1 : 0);