import { createRequire } from "node:module";
const require = createRequire(import.meta.url);

require("D:/newcoin/site/wallet/js/blake2b.js");
require("D:/newcoin/site/wallet/js/ed25519.js");
const UmbraCrypto = require("D:/newcoin/site/wallet/js/umbra-crypto.js");
const qrcode = require("D:/newcoin/site/wallet/qrcode.js");

let pass = 0, fail = 0;
function check(name, cond, extra) {
  if (cond) { pass++; console.log("PASS", name); }
  else { fail++; console.log("FAIL", name, extra !== undefined ? JSON.stringify(extra) : ""); }
}

const HEX128 = /^[0-9a-fA-F]{128}$/;

const seedHex = "a".repeat(128);
const w = UmbraCrypto.newWallet(seedHex);
check("newWallet.secret 128 hex", HEX128.test(w.secret));
check("newWallet.address 128 hex", HEX128.test(w.address));

const w2 = UmbraCrypto.importWallet(w.secret);
check("import roundtrip address", w2.address === w.address);
check("secretHexOf/import match", UmbraCrypto.secretHexOf(UmbraCrypto.importWallet(w.secret)) === w.secret);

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
check("qr moduleCount version 8", q.n === 49, q.n);
check("qr has dark modules", q.dark > 500, q.dark);
check("qr svg well-formed", q.svg.startsWith("<svg") && q.svg.endsWith("</svg>"));

const seedHex2 = "b".repeat(128);
const w3 = UmbraCrypto.newWallet(seedHex2);
const q2 = qrSvg(w3.address);
check("qr second address", q2.dark > 500 && w3.address !== w.address);

let threw = false;
try { UmbraCrypto.importWallet("zz".repeat(64)); } catch (e) { threw = true; }
check("import rejects bad hex", threw);

console.log(`\n${pass} passed, ${fail} failed`);
process.exit(fail ? 1 : 0);