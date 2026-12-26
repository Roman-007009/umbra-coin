"use strict";
// Ed25519 curve arithmetic (twisted Edwards, a = -1), pure JS with BigInt.
// Enough for public-key derivation: scalarmul + compress (+ decompress for G).
// Browser: classic script -> globalThis.UmbraEd25519. Node: module.exports.

(function () {
  const P = (1n << 255n) - 19n; // field prime
  const L = (1n << 252n) + 27742317777372353535851937790883648493n; // group order

  function modpow(base, exp, mod) {
    mod = mod === undefined ? P : mod;
    let result = 1n;
    base %= mod;
    if (base < 0n) base += mod;
    let e = exp;
    while (e > 0n) {
      if (e & 1n) result = (result * base) % mod;
      base = (base * base) % mod;
      e >>= 1n;
    }
    return result;
  }

  function modinv(x) {
    return modpow(x, P - 2n);
  }

  // d = -121665 / 121666 mod P
  const D = ((P - 121665n) * modinv(121666n)) % P;

  function norm(X, Y, Z, T) {
    const r = (x) => ((x % P) + P) % P;
    return { X: r(X), Y: r(Y), Z: r(Z), T: r(T) };
  }

  const IDENTITY = { X: 0n, Y: 1n, Z: 1n, T: 0n };

  // Unified extended addition (complete for a = -1), RFC 8032 style.
  function padd(p1, p2) {
    const X1 = p1.X, Y1 = p1.Y, Z1 = p1.Z, T1 = p1.T;
    const X2 = p2.X, Y2 = p2.Y, Z2 = p2.Z, T2 = p2.T;
    const A = ((Y1 - X1) * (Y2 - X2)) % P;
    const B = ((Y1 + X1) * (Y2 + X2)) % P;
    const C = (T1 * 2n * D % P) * T2 % P;
    const Zz = (Z1 * 2n % P) * Z2 % P;
    const E = (B - A) % P;
    const F = (Zz - C) % P;
    const G = (Zz + C) % P;
    const H = (B + A) % P;
    return norm(E * F, G * H, F * G, E * H);
  }

  // Doubling (a = -1): A=X^2, B=Y^2, C=2Z^2, H=A+B, E=H-(X+Y)^2, G=A-B, F=C+G.
  function pdouble(p) {
    const X = p.X, Y = p.Y, Z = p.Z;
    const A = X * X % P;
    const B = Y * Y % P;
    const C = 2n * Z % P * Z % P;
    const H = (A + B) % P;
    const E = (H - (X + Y) * (X + Y) % P) % P;
    const G = (A - B) % P;
    const F = (C + G) % P;
    return norm(E * F, G * H, F * G, E * H);
  }

  // Left-to-right double-and-add; k is a non-negative BigInt.
  function scalarmul(point, k) {
    let result = IDENTITY;
    let temp = point;
    let e = k;
    while (e > 0n) {
      if (e & 1n) result = padd(result, temp);
      temp = pdouble(temp);
      e >>= 1n;
    }
    return result;
  }

  function toAffine(p) {
    const zi = modinv(p.Z);
    return { x: p.X * zi % P, y: p.Y * zi % P };
  }

  // Compressed Edwards y: 32 bytes little-endian y | (x&1) << 255.
  function compress(point) {
    const { x, y } = toAffine(point);
    const bytes = new Uint8Array(32);
    let v = y;
    for (let i = 0; i < 32; i++) {
      bytes[i] = Number(v & 0xffn);
      v >>= 8n;
    }
    if (x & 1n) bytes[31] |= 0x80;
    return bytes;
  }

  // RFC 8032 §5.1.3 decompression. Returns point or null on failure.
  function decompress(bytes) {
    const b = new Uint8Array(bytes);
    const x0 = (b[31] & 0x80) !== 0;
    b[31] &= 0x7f;
    let y = 0n;
    for (let i = 31; i >= 0; i--) y = (y << 8n) | BigInt(b[i]);
    if (y >= P) return null;
    const u = ((y * y - 1n) % P + P) % P;
    const v = (D * y % P * y % P + 1n) % P;
    // x = (u/v)^((p+3)/8) = u*v^3 * (u*v^7)^((p-5)/8)
    let x = u * modpow(v, 3n) % P;
    const candidate = u * modpow(v, 7n) % P;
    x = x * modpow(candidate, (P - 5n) / 8n) % P;
    const vx2 = v * x % P * x % P;
    if (((vx2 - u) % P + P) % P !== 0n) {
      if (((vx2 + u) % P + P) % P !== 0n) return null;
      x = x * modpow(2n, (P - 1n) / 4n) % P;
    }
    if (x === 0n && x0) return null;
    if ((x & 1n) !== (x0 ? 1n : 0n)) x = P - x;
    return { X: x, Y: y, Z: 1n, T: x * y % P };
  }

  // Base point G from the canonical compressed encoding (verified against vectors).
  function fromHex(hex) {
    const bytes = new Uint8Array(hex.length / 2);
    for (let i = 0; i < bytes.length; i++) {
      bytes[i] = parseInt(hex.substr(i * 2, 2), 16);
    }
    return bytes;
  }

  const G_HEX = "5866666666666666666666666666666666666666666666666666666666666666";
  const G = decompress(fromHex(G_HEX));
  if (G === null) throw new Error("ed25519: base point decompression failed");

  const api = {
    P, L, D,
    IDENTITY, G, G_HEX,
    modpow, modinv, norm, padd, pdouble, scalarmul, compress, decompress, toAffine, fromHex,
  };
  if (typeof module !== "undefined" && module.exports) module.exports = api;
  if (typeof globalThis !== "undefined") globalThis.UmbraEd25519 = api;
})();