"use strict";
// One-shot BLAKE2b-512 (RFC 7693), pure JS with BigInt.
// Byte-identical to the Rust `blake2::Blake2b512` used in crypto-core.
// Browser: classic script -> globalThis.UmbraBlake2b. Node: module.exports.

(function () {
  const M = (1n << 64n) - 1n;

  const IV = [
    0x6a09e667f3bcc908n, 0xbb67ae8584caa73bn, 0x3c6ef372fe94f82bn, 0xa54ff53a5f1d36f1n,
    0x510e527fade682d1n, 0x9b05688c2b3e6c1fn, 0x1f83d9abfb41bd6bn, 0x5be0cd19137e2179n,
  ];

  const SIGMA = [
    [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15],
    [14, 10, 4, 8, 9, 15, 13, 6, 1, 12, 0, 2, 11, 7, 5, 3],
    [11, 8, 12, 0, 5, 2, 15, 13, 10, 14, 3, 6, 7, 1, 9, 4],
    [7, 9, 3, 1, 13, 12, 11, 14, 2, 6, 5, 10, 4, 0, 15, 8],
    [9, 0, 5, 7, 2, 4, 10, 15, 14, 1, 11, 12, 6, 8, 3, 13],
    [2, 12, 6, 10, 0, 11, 8, 3, 4, 13, 7, 5, 15, 14, 1, 9],
    [12, 5, 1, 15, 14, 13, 4, 10, 0, 7, 6, 3, 9, 2, 8, 11],
    [13, 11, 7, 14, 12, 1, 3, 9, 5, 0, 15, 4, 8, 6, 2, 10],
    [6, 15, 14, 9, 11, 3, 0, 8, 12, 2, 13, 7, 1, 4, 10, 5],
    [10, 2, 8, 4, 7, 6, 1, 5, 15, 11, 9, 14, 3, 12, 13, 0],
  ];

  function rotl(x, n) {
    const bn = BigInt(n);
    return ((x << bn) | (x >> (64n - bn))) & M;
  }

  function g(v, a, b, c, d, x, y) {
    // BLAKE2b G mixes with RIGHT rotations: rotr(x,n) == rotl(x,64-n).
    v[a] = (v[a] + v[b] + x) & M;
    v[d] = rotl(v[d] ^ v[a], 32); // rotr 32 == rotl 32
    v[c] = (v[c] + v[d]) & M;
    v[b] = rotl(v[b] ^ v[c], 40); // rotr 24
    v[a] = (v[a] + v[b] + y) & M;
    v[d] = rotl(v[d] ^ v[a], 48); // rotr 16
    v[c] = (v[c] + v[d]) & M;
    v[b] = rotl(v[b] ^ v[c], 1); // rotr 63
  }

  function compress(h, block, t, last) {
    const m = new Array(16);
    for (let i = 0; i < 16; i++) {
      let x = 0n;
      for (let j = 7; j >= 0; j--) x = (x << 8n) | BigInt(block[i * 8 + j]);
      m[i] = x;
    }
    const v = new Array(16);
    for (let i = 0; i < 8; i++) v[i] = h[i];
    for (let i = 0; i < 8; i++) v[8 + i] = IV[i];
    v[12] ^= t & M;
    v[13] ^= (t >> 64n) & M;
    if (last) v[14] = (~v[14]) & M;
    for (let r = 0; r < 12; r++) {
      const s = SIGMA[r % 10];
      g(v, 0, 4, 8, 12, m[s[0]], m[s[1]]);
      g(v, 1, 5, 9, 13, m[s[2]], m[s[3]]);
      g(v, 2, 6, 10, 14, m[s[4]], m[s[5]]);
      g(v, 3, 7, 11, 15, m[s[6]], m[s[7]]);
      g(v, 0, 5, 10, 15, m[s[8]], m[s[9]]);
      g(v, 1, 6, 11, 12, m[s[10]], m[s[11]]);
      g(v, 2, 7, 8, 13, m[s[12]], m[s[13]]);
      g(v, 3, 4, 9, 14, m[s[14]], m[s[15]]);
    }
    for (let i = 0; i < 8; i++) h[i] ^= v[i] ^ v[i + 8];
  }

  // msg: Uint8Array (or array-like of bytes). Returns Uint8Array(64).
  function blake2b512(msg) {
    const len = msg.length;
    const h = IV.slice();
    h[0] ^= 0x01010040n; // unkeyed, 64-byte digest, fanout 1, depth 1
    const blocks = Math.max(1, Math.ceil(len / 128));
    for (let b = 0; b < blocks; b++) {
      const block = new Uint8Array(128);
      const start = b * 128;
      const end = Math.min(start + 128, len);
      for (let i = start; i < end; i++) block[i - start] = msg[i];
      const last = b === blocks - 1;
      const t = BigInt(last ? len : (b + 1) * 128);
      compress(h, block, t, last);
    }
    const out = new Uint8Array(64);
    for (let i = 0; i < 8; i++) {
      let x = h[i];
      for (let j = 0; j < 8; j++) {
        out[i * 8 + j] = Number(x & 0xffn);
        x >>= 8n;
      }
    }
    return out;
  }

  const api = { blake2b512 };
  if (typeof module !== "undefined" && module.exports) module.exports = api;
  if (typeof globalThis !== "undefined") globalThis.UmbraBlake2b = api;
})();