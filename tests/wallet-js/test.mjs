// Node.js validation of the browser wallet crypto against Rust test vectors.
// Run: node D:\newcoin\tests\wallet-js\test.mjs
import { readFileSync } from "node:fs";
import { createRequire } from "node:module";
import { pathToFileURL } from "node:url";

const require = createRequire(import.meta.url);
const js = "D:/newcoin/site/wallet/js/";
// The modules use a dual export guard; load them via CJS to get module.exports.
const blake = require(js + "blake2b.js");
const ed = require(js + "ed25519.js");
const cryptoApi = require(js + "obsidian-crypto.js");

const raw = readFileSync("D:/newcoin/tests/wallet-js/vectors.json", "utf8").replace(/^\uFEFF/, "");
const V = JSON.parse(raw);

const hexToBytes = (hex) => {
  const out = new Uint8Array(hex.length / 2);
  for (let i = 0; i < out.length; i++) out[i] = parseInt(hex.substr(i * 2, 2), 16);
  return out;
};
const bytesToHex = (b) => Array.from(b, (x) => x.toString(16).padStart(2, "0")).join("");

let pass = 0, fail = 0;
const check = (name, got, want) => {
  if (got === want) { pass++; console.log(`  ok  ${name}`); }
  else { fail++; console.log(`  FAIL ${name}\n       got  ${got}\n       want ${want}`); }
};

console.log("blake2b-512 vectors:");
for (const v of V.blake2b) {
  const got = bytesToHex(blake.blake2b512(hexToBytes(v.input)));
  check(`blake2b(len=${v.len})`, got, v.hex);
}

console.log("hash32 vectors:");
for (const v of V.hash32) {
  const got = bytesToHex(cryptoApi.hash32(hexToBytes(v.input)));
  check(`hash32(len=${v.len})`, got, v.hex);
}

console.log("ed25519 base point:");
{
  const g = hexToBytes(V.basepoint);
  const pt = ed.decompress(g);
  check("decompress(basepoint) != null", pt !== null, true);
  check("recompress(basepoint)", pt ? bytesToHex(ed.compress(pt)) : "null", V.basepoint);
  // pdouble must agree with the unified addition formula: 2*G == G+G
  const g2a = bytesToHex(ed.compress(ed.pdouble(pt)));
  const g2b = bytesToHex(ed.compress(ed.padd(pt, pt)));
  check("2*G: pdouble == padd(G,G)", g2a, g2b);
  // scalarmul(G, 2) must equal the same point
  const g2c = bytesToHex(ed.compress(ed.scalarmul(pt, 2n)));
  check("2*G: scalarmul agrees", g2c, g2a);
}

console.log("account vectors:");
for (let i = 0; i < V.accounts.length; i++) {
  const a = V.accounts[i];
  const w = cryptoApi.newWallet(a.seed);
  check(`account[${i}] secret`, w.secret, a.secret);
  check(`account[${i}] address`, w.address, a.address);
  const imp = cryptoApi.importWallet(a.secret);
  check(`account[${i}] import->address`, imp.address, a.address);
}

console.log(`\n${pass} passed, ${fail} failed`);
process.exit(fail === 0 ? 0 : 1);