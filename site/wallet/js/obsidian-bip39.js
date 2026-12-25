"use strict";
// BIP39 mnemonic support for the OBSD web wallet.
// Mirrors wallet/src/seed.rs byte-for-byte:
//   - entropy -> mnemonic: checksum = first ENT/32 bits of SHA-256(entropy), MSB-first;
//   - seed: PBKDF2-HMAC-SHA512(normalize(mnemonic), "mnemonic" + normalize(passphrase),
//     2048 iterations, 64 bytes).
// Account derivation reuses ObsdCrypto.createAccount (64 seed bytes -> view/spend),
// identical to Rust account_from_mnemonic (account index 0, direct mapping).
// PBKDF2/SHA-256 use WebCrypto (native, fast). Requires a secure context
// (https or localhost) for crypto.subtle.
// Requires bip39-wordlist.js and obsidian-crypto.js to be loaded first.
// Browser: classic script -> globalThis.ObsdBip39. Node: module.exports.

(function () {
  const WORDLIST = globalThis.ObsdBip39Wordlist;
  const Crypto = globalThis.ObsdCrypto;
  if (!Array.isArray(WORDLIST) || WORDLIST.length !== 2048) {
    throw new Error("obsidian-bip39: load bip39-wordlist.js first (2048 words expected)");
  }
  if (!Crypto) throw new Error("obsidian-bip39: load obsidian-crypto.js first");
  const subtle = globalThis.crypto && globalThis.crypto.subtle;
  if (!subtle) throw new Error("obsidian-bip39: WebCrypto (crypto.subtle) unavailable; need https/localhost");

  const INDEX = new Map();
  for (let i = 0; i < WORDLIST.length; i++) INDEX.set(WORDLIST[i], i);

  const VALID_WORD_COUNTS = [12, 15, 18, 21, 24];
  const ENT_BYTES_BY_WORDS = { 12: 16, 15: 20, 18: 24, 21: 28, 24: 32 };

  // Same normalization as Rust seed::normalize: trim + collapse whitespace runs.
  // Case-sensitive, like the Rust implementation (wordlist is lowercase).
  function normalize(s) {
    return String(s == null ? "" : s).split(/\s+/).filter((w) => w.length > 0).join(" ");
  }

  async function sha256(bytes) {
    return new Uint8Array(await subtle.digest("SHA-256", bytes));
  }

  // entropy (16/20/24/28/32 bytes) -> "word word ..." (12/15/18/21/24 words).
  async function entropyToMnemonic(entropy) {
    const len = entropy.length;
    if (![16, 20, 24, 28, 32].includes(len)) {
      throw new Error("bip39: entropy must be 16/20/24/28/32 bytes, got " + len);
    }
    const entBits = len * 8;
    const csBits = len / 4; // 4/5/6/7/8 bits
    const check = (await sha256(entropy))[0];
    const totalBits = entBits + csBits;
    const words = [];
    for (let w = 0; w * 11 < totalBits; w++) {
      let idx = 0;
      for (let b = 0; b < 11; b++) {
        const i = w * 11 + b;
        // entropy bits MSB-first, then checksum bits MSB-first (high-order bits of check[0])
        const bit = i < entBits
          ? (entropy[i >> 3] >> (7 - (i & 7))) & 1
          : (check >> (7 - (i - entBits))) & 1;
        idx = (idx << 1) | bit;
      }
      words.push(WORDLIST[idx]);
    }
    return words.join(" ");
  }

  // "word word ..." -> entropy bytes. Validates word count, membership and checksum.
  async function mnemonicToEntropy(mnemonic) {
    const words = normalize(mnemonic).split(" ");
    const n = words.length;
    if (!VALID_WORD_COUNTS.includes(n)) {
      throw new Error("bip39: word count must be 12/15/18/21/24, got " + n);
    }
    const entLen = ENT_BYTES_BY_WORDS[n];
    const bits = new Uint8Array(n * 11);
    for (let w = 0; w < n; w++) {
      const idx = INDEX.get(words[w]);
      if (idx === undefined) {
        throw new Error("bip39: word not in list: \u00ab" + words[w] + "\u00bb");
      }
      for (let b = 0; b < 11; b++) bits[w * 11 + b] = (idx >> (10 - b)) & 1;
    }
    const entBits = entLen * 8;
    const csBits = n * 11 - entBits;
    const entropy = new Uint8Array(entLen);
    for (let i = 0; i < entBits; i++) {
      if (bits[i]) entropy[i >> 3] |= 1 << (7 - (i & 7));
    }
    const check = (await sha256(entropy))[0];
    let givenCs = 0;
    for (let i = entBits; i < n * 11; i++) givenCs = (givenCs << 1) | bits[i];
    if (givenCs !== check >> (8 - csBits)) {
      throw new Error("bip39: checksum mismatch — mnemonic looks incorrect");
    }
    return entropy;
  }

  // mnemonic (+ optional passphrase) -> 64-byte seed. Validates first (like Rust).
  async function mnemonicToSeed(mnemonic, passphrase) {
    await mnemonicToEntropy(mnemonic); // validation only
    const enc = new TextEncoder();
    const password = enc.encode(normalize(mnemonic));
    const salt = enc.encode("mnemonic" + normalize(passphrase));
    const key = await subtle.importKey("raw", password, "PBKDF2", false, ["deriveBits"]);
    const buf = await subtle.deriveBits(
      { name: "PBKDF2", hash: "SHA-512", iterations: 2048, salt },
      key,
      512
    );
    return new Uint8Array(buf);
  }

  // Fresh entropy -> mnemonic of the requested length (12/15/18/21/24).
  async function generateMnemonic(wordCount) {
    if (!VALID_WORD_COUNTS.includes(wordCount)) {
      throw new Error("bip39: word count must be 12/15/18/21/24, got " + wordCount);
    }
    const entropy = new Uint8Array(ENT_BYTES_BY_WORDS[wordCount]);
    globalThis.crypto.getRandomValues(entropy);
    return entropyToMnemonic(entropy);
  }

  // mnemonic -> full wallet object, same shape as ObsdCrypto.newWallet + mnemonic.
  async function walletFromMnemonic(mnemonic, passphrase) {
    const seed = await mnemonicToSeed(mnemonic, passphrase);
    const account = Crypto.createAccount(seed);
    return {
      mnemonic: normalize(mnemonic),
      seed: Crypto.toHex(seed),
      secret: Crypto.secretHexOf(account),
      address: Crypto.addressHexOf(account),
      viewScalar: account.viewScalar,
      spendScalar: account.spendScalar,
    };
  }

  const api = {
    VALID_WORD_COUNTS,
    normalize,
    sha256,
    entropyToMnemonic,
    mnemonicToEntropy,
    mnemonicToSeed,
    generateMnemonic,
    walletFromMnemonic,
  };
  if (typeof module !== "undefined" && module.exports) module.exports = api;
  if (typeof globalThis !== "undefined") globalThis.ObsdBip39 = api;
})();