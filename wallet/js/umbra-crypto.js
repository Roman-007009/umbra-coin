"use strict";
// UMB wallet crypto bindings: hash32, tagged Hs, account keygen/import.
// Mirrors crypto-core/src/{hash.rs, stealth.rs} byte-for-byte (see vectors.json).
// Requires blake2b.js and ed25519.js to be loaded first.
// Browser: classic script -> globalThis.UmbraCrypto. Node: module.exports.

(function () {
  const blake = globalThis.UmbraBlake2b;
  const ed = globalThis.UmbraEd25519;
  if (!blake || !ed) throw new Error("umbra-crypto: load blake2b.js and ed25519.js first");

  const HS_TAG = "OBSD/stealth/Hs/v1:";

  function toBytes(hex) {
    if (hex.length % 2 !== 0) throw new Error("hex: odd length");
    const out = new Uint8Array(hex.length / 2);
    for (let i = 0; i < out.length; i++) {
      const v = parseInt(hex.substr(i * 2, 2), 16);
      if (isNaN(v)) throw new Error("hex: invalid character at position " + i * 2);
      out[i] = v;
    }
    return out;
  }

  function toHex(bytes) {
    let s = "";
    for (let i = 0; i < bytes.length; i++) s += bytes[i].toString(16).padStart(2, "0");
    return s;
  }

  function concatBytes(a, b) {
    const out = new Uint8Array(a.length + b.length);
    out.set(a, 0);
    out.set(b, a.length);
    return out;
  }

  function utf8(str) {
    return new TextEncoder().encode(str);
  }

  // BLAKE2b-512 truncated to 32 bytes (== crypto-core hash32).
  function hash32(bytes) {
    return blake.blake2b512(bytes).slice(0, 32);
  }

  // Scalar from 32 little-endian bytes, reduced mod L (== Scalar::from_bytes_mod_order).
  function leBytesToScalar(bytes) {
    let v = 0n;
    for (let i = bytes.length - 1; i >= 0; i--) v = (v << 8n) | BigInt(bytes[i]);
    return v % ed.L;
  }

  function hashToScalar(bytes) {
    return leBytesToScalar(hash32(bytes));
  }

  function taggedHashToScalar(tag, data) {
    return hashToScalar(concatBytes(utf8(tag), data));
  }

  // 32-byte little-endian encoding of a scalar (canonical form).
  function scalarToLE(s) {
    const out = new Uint8Array(32);
    let v = s;
    for (let i = 0; i < 32; i++) {
      out[i] = Number(v & 0xffn);
      v >>= 8n;
    }
    return out;
  }

  // Canonical (== Scalar::from_canonical_bytes): LE value must be < L.
  function isCanonicalScalarLE(bytes) {
    let v = 0n;
    for (let i = bytes.length - 1; i >= 0; i--) v = (v << 8n) | BigInt(bytes[i]);
    return v < ed.L;
  }

  function publicFromScalar(s) {
    return ed.compress(ed.scalarmul(ed.G, s));
  }

  // Account = { viewScalar, spendScalar } (BigInts, 0 <= s < L).
  // create: 64 seed bytes; view = Hs(seed[0..32]), spend = Hs(seed[32..64]).
  function createAccount(seedBytes) {
    if (seedBytes.length !== 64) throw new Error("seed must be 64 bytes");
    return {
      viewScalar: taggedHashToScalar(HS_TAG, seedBytes.slice(0, 32)),
      spendScalar: taggedHashToScalar(HS_TAG, seedBytes.slice(32)),
    };
  }

  // import: 128-hex secret (LE view || LE spend), both canonical (< L).
  function importAccount(secretHex) {
    const bytes = toBytes(secretHex);
    if (bytes.length !== 64) throw new Error("secret must be 64 bytes (128 hex chars)");
    const viewBytes = bytes.slice(0, 32);
    const spendBytes = bytes.slice(32);
    if (!isCanonicalScalarLE(viewBytes) || !isCanonicalScalarLE(spendBytes)) {
      throw new Error("secret scalar not canonical (>= L)");
    }
    return {
      viewScalar: leBytesToScalar(viewBytes),
      spendScalar: leBytesToScalar(spendBytes),
    };
  }

  function secretHexOf(account) {
    return toHex(scalarToLE(account.viewScalar)) + toHex(scalarToLE(account.spendScalar));
  }

  function addressHexOf(account) {
    return toHex(publicFromScalar(account.viewScalar)) + toHex(publicFromScalar(account.spendScalar));
  }

  // Convenience: create an account object with all representations.
  function newWallet(seedHex) {
    const seed = toBytes(seedHex);
    const account = createAccount(seed);
    return {
      seed: toHex(seed),
      secret: secretHexOf(account),
      address: addressHexOf(account),
      viewScalar: account.viewScalar,
      spendScalar: account.spendScalar,
    };
  }

  function importWallet(secretHex) {
    const account = importAccount(secretHex);
    return {
      secret: secretHexOf(account),
      address: addressHexOf(account),
      viewScalar: account.viewScalar,
      spendScalar: account.spendScalar,
    };
  }

  const api = {
    HS_TAG,
    toBytes, toHex, concatBytes, utf8,
    hash32, leBytesToScalar, hashToScalar, taggedHashToScalar,
    scalarToLE, isCanonicalScalarLE, publicFromScalar,
    createAccount, importAccount, secretHexOf, addressHexOf,
    newWallet, importWallet,
  };
  if (typeof module !== "undefined" && module.exports) module.exports = api;
  if (typeof globalThis !== "undefined") globalThis.UmbraCrypto = api;
})();