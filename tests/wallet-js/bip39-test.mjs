// Node.js validation of the browser BIP39 module against Rust vectors.
// Vectors come from `cargo test -p wallet --lib print_cross_vectors -- --nocapture`.
// Run: node D:\newcoin\tests\wallet-js\bip39-test.mjs
import { createRequire } from "node:module";
import { pbkdf2Sync } from "node:crypto";

const require = createRequire(import.meta.url);
const js = "D:/newcoin/site/wallet/js/";
const blake = require(js + "blake2b.js");
const ed = require(js + "ed25519.js");
const cryptoApi = require(js + "obsidian-crypto.js");
require(js + "bip39-wordlist.js"); // sets globalThis.ObsdBip39Wordlist
const bip39 = require(js + "obsidian-bip39.js");

const bytesToHex = (b) => Array.from(b, (x) => x.toString(16).padStart(2, "0")).join("");

// Official BIP39 zero-entropy mnemonic (16 x 0x00 -> 12 words).
const ZERO = "abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon about";
// Rust wallet/src/seed.rs print_cross_vectors (verified against Node pbkdf2Sync earlier).
const RUST = {
  trezor: {
    seed: "c55257c360c07c72029aebc1b53c05ed0362ada38ead3e3e9efa3708e53495531f09a6987599d18264c1e1c92f2cf141630c7a3c4ab7c81b2f001698e7463b04",
    secret: "b67f3dab0b58194c94c9d5a1bf9202af8502d9aa4441796ada6048c441d2620f90cffb804bab84258d2a2eb395b484287f0b85ce85aaaa48a69ba66fa99ea50a",
    address: "07b663674545928b5a97ae5137ef160e7e2c64b4052d18486310a60f6e05792beae237abc5eebe015640e4859ded98f7445426dd4e021b8e76f8176728e51672",
  },
  empty: {
    seed: "5eb00bbddcf069084889a8ab9155568165f5c453ccb85e70811aaed6f6da5fc19a5ac40b389cd370d086206dec8aa6c43daea6690f20ad3d8d48b2d2ce9e38e4",
    secret: "ef53f7448877492331b680317ea257755f023fd6aa35688541d5e3dd458aaf0ca1fc69620d0b7326ebebed1b953993747e220054dd2ff8de30dfcd0cd13be10d",
    address: "5533a59f30ba96fd08b1919ac4eb2f648155d93eb4dea6c8b654dc73daf8eaf04cad5cf6e4801a2439f13aa285b7597435c297d553a034c007a7412212fd6376",
  },
};

let pass = 0, fail = 0;
const check = (name, got, want) => {
  if (got === want) { pass++; console.log(`  ok  ${name}`); }
  else { fail++; console.log(`  FAIL ${name}\n       got  ${got}\n       want ${want}`); }
};
const checkThrows = async (name, fn, substr) => {
  try {
    await fn();
    fail++; console.log(`  FAIL ${name} (expected throw, got success)`);
  } catch (e) {
    if (String(e.message).includes(substr)) { pass++; console.log(`  ok  ${name}`); }
    else { fail++; console.log(`  FAIL ${name}\n       got  ${e.message}\n       want to include: ${substr}`); }
  }
};

async function main() {
  console.log("wordlist:");
  check("2048 words", globalThis.ObsdBip39Wordlist.length, 2048);
  check("first word", globalThis.ObsdBip39Wordlist[0], "abandon");
  check("last word", globalThis.ObsdBip39Wordlist[2047], "zoo");

  console.log("entropy -> mnemonic:");
  const zeroEntropy = new Uint8Array(16);
  check("16x0x00 -> zero mnemonic", await bip39.entropyToMnemonic(zeroEntropy), ZERO);

  console.log("roundtrip all word counts:");
  for (const [words, bytes] of [[12, 16], [15, 20], [18, 24], [21, 28], [24, 32]]) {
    const ent = new Uint8Array(bytes);
    for (let i = 0; i < bytes; i++) ent[i] = (i * 7 + 3) & 0xff;
    const m = await bip39.entropyToMnemonic(ent);
    const back = await bip39.mnemonicToEntropy(m);
    check(`${words} words roundtrip`, bytesToHex(back), bytesToHex(ent));
    check(`${words} words -> ${words} tokens`, m.split(" ").length, words);
  }

  console.log("seed vectors (Rust print_cross_vectors):");
  check("seed(TREZOR)", bytesToHex(await bip39.mnemonicToSeed(ZERO, "TREZOR")), RUST.trezor.seed);
  check("seed(EMPTY)", bytesToHex(await bip39.mnemonicToSeed(ZERO, "")), RUST.empty.seed);

  console.log("PBKDF2 cross-check vs node:crypto.pbkdf2Sync:");
  for (const p of ["", "TREZOR", "Satoshi", "Мой якорь 42"]) {
    const jsSeed = bytesToHex(await bip39.mnemonicToSeed(ZERO, p));
    const nodeSeed = pbkdf2Sync(Buffer.from(ZERO, "utf8"), Buffer.from("mnemonic" + p, "utf8"), 2048, 64, "sha512").toString("hex");
    check(`pbkdf2(pass=${JSON.stringify(p)})`, jsSeed, nodeSeed);
  }

  console.log("account derivation (Rust account_from_mnemonic):");
  const t = await bip39.walletFromMnemonic(ZERO, "TREZOR");
  check("TREZOR secret", t.secret, RUST.trezor.secret);
  check("TREZOR address", t.address, RUST.trezor.address);
  const e = await bip39.walletFromMnemonic(ZERO, "");
  check("EMPTY secret", e.secret, RUST.empty.secret);
  check("EMPTY address", e.address, RUST.empty.address);

  console.log("normalization:");
  const messy = "  " + ZERO.split(" ").join("   ") + "\n\t";
  check("messy whitespace == clean seed", bytesToHex(await bip39.mnemonicToSeed(messy, "  TREZOR ")), RUST.trezor.seed);

  console.log("rejections:");
  await checkThrows("unknown word", () => bip39.mnemonicToSeed(ZERO.replace("about", "notaword"), ""), "not in list");
  await checkThrows("bad checksum", () => bip39.mnemonicToSeed(ZERO.replace("about", "abandon"), ""), "checksum");
  await checkThrows("13 words", () => bip39.mnemonicToEntropy(ZERO + " zoo"), "word count");
  await checkThrows("empty mnemonic", () => bip39.mnemonicToSeed("", ""), "word count");
  await checkThrows("bad entropy length", () => bip39.entropyToMnemonic(new Uint8Array(15)), "16/20/24/28/32");

  console.log("generateMnemonic:");
  for (const n of [12, 15, 18, 21, 24]) {
    const m = await bip39.generateMnemonic(n);
    const words = m.split(" ");
    const inList = words.every((w) => globalThis.ObsdBip39Wordlist.includes(w));
    const entOk = (await bip39.mnemonicToEntropy(m)).length === { 12: 16, 15: 20, 18: 24, 21: 28, 24: 32 }[n];
    check(`generate(${n}) valid`, inList && words.length === n && entOk, true);
  }
  await checkThrows("generate(13) rejects", () => bip39.generateMnemonic(13), "word count");

  console.log(`\n${pass} passed, ${fail} failed`);
  process.exit(fail === 0 ? 0 : 1);
}

main().catch((err) => { console.error(err); process.exit(1); });