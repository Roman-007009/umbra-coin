# Using OBSD — a practical guide

This is the short version of "what is this thing and how do I actually use
it". No marketing, just the steps.

## What OBSD is

OBSD is a cryptocurrency built in the CryptoNote style (same family as
Monero): every payment goes to a one-time *stealth address*, and every
transaction is signed with a *ring signature* (ring of 16) so nobody can
tell which input you spent. The whole thing — node, wallet, gateway,
explorer — is written in Rust from scratch, MIT licensed.

Denomination: **1 OBSD = 100 atoms**. An address is 128 hex characters:
`view key (64) || spend key (64)`.

## Easiest way: the browser wallet

If you just want to hold or send OBSD without touching a terminal, open
the wallet at [ceet.fun](https://ceet.fun):

1. Create a wallet — it generates a BIP39 12-word mnemonic.
2. **Write the 12 words down on paper.** They are the only way to restore
   the wallet. Anyone with those words owns your funds.
3. Receive: share your address from the wallet screen.
4. Send: paste a recipient address, enter an amount, confirm.

The browser wallet talks to the public JSON-RPC endpoint, so you don't
need to run anything yourself.

## Running the CLI wallet

Build first (`cargo build --release`), then:

```sh
# create a new account (random keys)
./target/release/obsidian-wallet generate --wallet my.wallet

# create a BIP39 seed instead (12/15/18/21/24 words)
./target/release/obsidian-wallet seed new --words 12 --wallet my.wallet

# restore from a seed
./target/release/obsidian-wallet seed import --mnemonic "word1 word2 ..." --wallet my.wallet

# show your public address
./target/release/obsidian-wallet address --wallet my.wallet

# check balance against a synced chain database
./target/release/obsidian-wallet balance --db chain.redb --wallet my.wallet

# send (amount and fee in atoms; 1 OBSD = 100 atoms)
./target/release/obsidian-wallet send --db chain.redb --wallet my.wallet \
    --to <recipient-address> --amount 50000 --fee 100

# export your view key (secret — for read-only monitoring elsewhere)
./target/release/obsidian-wallet viewkey --wallet my.wallet
```

## Running your own node

```sh
git clone https://github.com/yakubin1roman-blip/obsidian-coin
cd obsidian-coin
cargo build --release
./target/release/node --help
```

The node does consensus, PoW, mempool validation, stores everything in an
embedded `redb` database, and dials peers over libp2p. There is also a
miner with a GUI in `miner/`, and the node can auto-mine to an address
with `--mine <address>`.

## Accepting payments as a site owner

Two options:

- **Widget** — drop a single script tag (`site/widgets/`) on your page and
  you get a donate/checkout button that creates invoices through the
  payment gateway.
- **Gateway API** — request an API key, then create invoices, poll their
  confirmation status, or receive webhooks when a payment is confirmed.
  The gateway sits in front of the node RPC and handles keys, rate limits
  and confirmations for you.

## Public endpoints

- Site (wallet, explorer, docs): https://ceet.fun
- Public JSON-RPC: `https://ceet.fun:9443/obsidian/api/rpc`

## A word on safety

This is an experimental project. Audit anything before moving real money,
never share your mnemonic or private keys, and treat `viewkey` exports as
secrets — they let someone watch your balance.