// Проверка BIP39 PBKDF2 через Node crypto (OpenSSL) — эталон для сравнения с Rust.
import crypto from "node:crypto";

const MNEMONIC =
  "abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon about";

console.log("words:", MNEMONIC.split(" ").length);
console.log(
  "sha256(16x00):",
  crypto.createHash("sha256").update(Buffer.alloc(16)).digest("hex")
);
console.log(
  "seed TREZOR:",
  crypto
    .pbkdf2Sync(MNEMONIC, "mnemonicTREZOR", 2048, 64, "sha512")
    .toString("hex")
);
console.log(
  "seed EMPTY :",
  crypto.pbkdf2Sync(MNEMONIC, "mnemonic", 2048, 64, "sha512").toString("hex")
);