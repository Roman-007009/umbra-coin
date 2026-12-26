# OBSD

OBSD is a privacy-focused cryptocurrency in the CryptoNote tradition —
stealth addresses for receiver anonymity and ring signatures (ring size 16)
for sender anonymity — implemented from scratch in Rust. No forks of existing
codebases; cryptographic primitives come from well-audited Rust crates.

**License:** MIT
**Live network:** mainnet is running — site, wallet, explorer and public RPC
at [ceet.fun](https://ceet.fun)
**Public RPC:** `https://ceet.fun:9443/obsidian/api/rpc`
**Guide:** [docs/USAGE.md](docs/USAGE.md) — how to get a wallet, send coins
and run a node

## Features

- **Full node** — consensus, PoW, mempool, block validation, embedded
  `redb` storage, P2P networking over libp2p (Noise + Yamux)
- **JSON-RPC API** — balance, transfers, block/tx inspection, node info
- **Payment gateway** — API keys, per-key rate limits, invoices with
  confirmations tracking and webhooks; sits in front of the node RPC
- **Wallets** — BIP39 12-word mnemonics, browser wallet, CLI wallet,
  key generation tool
- **SDK & widgets** — typed Rust SDK and embeddable donate/checkout
  widgets (plain JavaScript, one script tag)
- **Explorer & docs** — block explorer and documentation served on the
  project site

## Workspace layout

| Crate | Purpose |
|---|---|
| `crypto-core` | Key derivation, stealth addresses, ring signatures |
| `consensus` | Block/transaction rules, PoW, emission, mempool |
| `storage` | Embedded database layer (redb) |
| `net` | libp2p P2P service |
| `node` | Full node binary + JSON-RPC |
| `gateway` | Payment gateway (invoices, API keys, webhooks) |
| `wallet` | CLI wallet |
| `miner` | Miner with GUI |
| `sdk` | Rust client SDK |
| `e2e` | End-to-end tests and key generation tool |
| `site` | Website: wallet, explorer, docs, widgets |

## Building

Requires a stable Rust toolchain.

```sh
cargo build --release
```

Run the node (see `--help` for options, including `--mine <address>` for
auto-mining):

```sh
./target/release/node --help
```

Run the test suite:

```sh
cargo test --workspace
```

## Security notes

This software is provided as-is for research and educational purposes.
The repository contains no private keys or credentials. Always verify
cryptocurrency code independently before handling real funds.

## Contributing

Issues and pull requests are welcome. Please keep changes focused and
include tests where applicable.

## Disclaimer

OBSD is an experimental project. Nothing in this repository is financial
advice, and no token sale or ICO is associated with it.