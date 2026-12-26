# UmbraCoin (UMB)

UmbraCoin is a privacy-focused cryptocurrency in the CryptoNote tradition —
stealth addresses for receiver anonymity and ring signatures (ring size 16)
for sender anonymity — implemented from scratch in Rust. No forks of existing
codebases; cryptographic primitives come from well-audited Rust crates.

**License:** MIT
**Live network:** mainnet is running — site, wallet, explorer and public RPC
at [ceet.fun](https://ceet.fun)
**Public RPC:** `https://ceet.fun:9443/obsidian/api/rpc`
**Guide:** [docs/USAGE.md](docs/USAGE.md) — how to get a wallet, send coins
and run a node
**Source:** [github.com/yakubin1roman-blip/umbra-coin](https://github.com/yakubin1roman-blip/umbra-coin)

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
| `wallet-ui` | Desktop wallet (GUI) |
| `miner` | Miner with GUI |
| `miner-ui` | Standalone miner (GUI) |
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
./target/release/umbra-node --help
```

## Wallet & miner

- **Web wallet** — <https://ceet.fun/wallet/> (runs in the browser, no
  install needed).
- **Desktop wallet** — `cargo build -p wallet-ui --release`, then run
  `target/release/umbra-wallet`. On first launch it creates `wallet.obsdb`
  and shows the 12-word recovery seed once — write it down. Details:
  [wallet-ui/README.md](wallet-ui/README.md).
- **Miner** — build with `cargo build -p miner-ui --release`, then start a
  local node first and run the miner against it:

  ```sh
  ./target/release/umbra-node --db chain.redb --rpc 127.0.0.1:18089 --no-p2p
  cargo run -p miner-ui --release   # or target/release/umbra-miner
  ```

  The miner creates its own wallet (`miner-wallet.obsdb` +
  `miner-wallet-mnemonic.txt`) and mines blocks to it. Details:
  [miner-ui/README.md](miner-ui/README.md).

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

UMB is an experimental project. Nothing in this repository is financial
advice, and no token sale or ICO is associated with it.