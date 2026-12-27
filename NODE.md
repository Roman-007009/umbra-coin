# Как запустить свою ноду UmbraCoin (как у Monero)

Архитектура — как у Monero: каждый может запустить полную ноду, она сама
находит другие ноды через seed-ноду, кошелёк отдельный, майнинг локальный.

## 1. Полная нода

Нужен Rust (`rustup`, версия 1.101+) и доступ в интернет.

```bash
git clone https://github.com/yakubin1roman-blip/umbra-coin.git
cd umbra-coin
cargo build --release
```

Запуск (нода сама подключится к seed-ноде, ничего прописывать не нужно):

```bash
./target/release/umbra-node --db chain.redb --rpc 127.0.0.1:18089 --p2p 0.0.0.0:19001
```

Опции:
- `--peer /ip4/<IP>/tcp/19001` — подключиться к конкретной ноде (можно несколько).
  Если указан хоть один `--peer`, seed-нода игнорируется.
- `--no-seeds` — не подключаться к seed-нодам вообще (только явные `--peer`).
- `--mine <адрес> --mine-interval 60` — майнить блоки на самой ноде (не обязательно).

Открыть порт 19001/tcp в роутере/фаерволе не обязательно — ноды соединяются
исходящими связями, как в Monero.

## 2. Кошелёк

```bash
# новый кошелёк (создаст seed-фразу — НИКОМУ её не показывайте)
./target/release/umbra-wallet seed --data wallet.redb

# баланс и скан поступлений
./target/release/umbra-wallet balance --data wallet.redb
./target/release/umbra-wallet scan --data wallet.redb

# отправка (получатель — stealth-адрес из 64 hex-символов)
./target/release/umbra-wallet send --data wallet.redb --to <адрес> --atoms <сумма>
```

Кошелёк работает независимо от ноды: можно держать кошелёк на одном
компьютере, а ноду — на другом.

## 3. Майнинг (модель Monero: нода даёт шаблон, майнер решает PoW)

Нода не майнит «в себе» по умолчанию — внешний майнер получает шаблон блока
и сам подбирает nonce:

```bash
# GUI-майнер (Windows): просто запустить
umbra-miner.exe
# укажите URL ноды (свой или https://ceet.fun:9443/umbra/api/rpc),
# адрес для наград и нажмите «Mine»
```

Или через API в два шага (так же делает и GUI):
1. `get_block_template {address}` — получить `block_hex` и сложность;
2. подобрать nonce так, чтобы `hash32x2(header)` был не выше цели;
3. `submit_block {block_hex}` — нода проверит PoW и включит блок в цепь.

## 4. Проверка, что всё работает

```bash
curl -s -X POST http://127.0.0.1:18089/ -H 'Content-Type: application/json' \
  -d '{"jsonrpc":"2.0","id":1,"method":"get_info","params":{}}'
```

В ответе — высота цепи и число подключённых пиров. Высота должна расти.

Публичные точки (для кошельков/майнеров без своей ноды):
- RPC: `https://ceet.fun:9443/umbra/api/rpc`
- P2P seed: `/ip4/188.120.234.84/tcp/19001`