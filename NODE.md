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

Единица измерения: 1 UMB = 100 ат. (атомов). Публичный адрес — 128
hex-символов (view-ключ 64 + spend-ключ 64).

```bash
# новый аккаунт (создаст файл кошелька и покажет адрес)
./target/release/umbra-wallet generate --wallet wallet.obsdb

# адрес для приёма платежей (повторный вызов просто показывает адрес)
./target/release/umbra-wallet address --wallet wallet.obsdb

# или создать BIP39-фразу и аккаунт по ней (НИКОМУ не показывайте фразу)
./target/release/umbra-wallet seed new --wallet wallet.obsdb
# восстановление аккаунта из фразы:
./target/release/umbra-wallet seed import --mnemonic "<12 слов>" --wallet wallet.obsdb

# баланс и скан поступлений — нужен файл цепи (копия chain.redb с вашей ноды)
./target/release/umbra-wallet scan --db chain.redb --wallet wallet.obsdb
./target/release/umbra-wallet balance --db chain.redb --wallet wallet.obsdb
# --from <высота> — сканировать только с указанной высоты (ускоряет поиск)

# отправка: получатель — публичный адрес (128 hex), сумма в атомах
./target/release/umbra-wallet send --db chain.redb --wallet wallet.obsdb \
  --to <адрес> --amount <атомы> [--fee <атомы>]

# экспорт view-ключа (только для доверенных лиц; это секрет)
./target/release/umbra-wallet viewkey --wallet wallet.obsdb
```

Важно про режим работы: команды `scan`/`balance`/`send` читают **локальную
копию цепи** (`chain.redb` с вашей ноды) и применяют транзакцию локально —
это dev-режим. Сетевой отправки через RPC в CLI-кошельке пока нет, поэтому
ноду и кошелёк держите на одном компьютере (или копируйте файл цепи к
кошельку). В Monero кошелёк всегда работает через RPC демона — это
известное расхождение, RPC-режим кошелька в планах разработки.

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
Пример ответа:

```json
{"jsonrpc":"2.0","id":1,"result":{"height":2500,"peers":2,"difficulty":16}}
```

Публичные точки (для кошельков/майнеров без своей ноды):
- RPC: `https://ceet.fun:9443/umbra/api/rpc`
- P2P seed: `/ip4/188.120.234.84/tcp/19001`
- Веб-кошелёк: `https://ceet.fun/wallet` (и десктопный wallet-ui в репозитории)

## 5. Решение проблем

- **Нода не стартует «address already in use»** — порты 18089 (RPC) или
  19001 (P2P) заняты. Проверьте: `ss -tlnp | grep -E '18089|19001'` и
  остановите конфликтующий процесс, либо поменяйте порт через `--rpc`/`--p2p`.
- **«узел недоступен» в майнере/кошельке** — проверьте, что нода запущена и
  RPC отвечает: выполните curl из §4. Если используете публичный RPC —
  убедитесь, что он доступен (и помните: удалённый узел видит ваш IP и
  запросы, хотя не видит ключи — как и в Monero с remote node).
- **«выходов не найдено» при scan** — кошелёк сканирует цепь с начала по
  умолчанию; для быстрого поиска укажите `--from <высота>` (высота, примерно
  когда вы получили платежи). Убедитесь, что `--db` указывает на свежую
  копию цепи (нода должна быть синхронизирована — следите за высотой).
- **seed-недоступен** — добавьте свою ноду явно: `--peer /ip4/<IP>/tcp/19001`
  (можно несколько `--peer`). В планах — поддержка нескольких
  seed-нод в конфиге; сейчас 188.120.234.84 — единая точка входа.
- **Потеря файла кошелька без seed-фразы** — восстановление невозможно:
  все ключи хранились только в файле. Сохраняйте seed-фразу (`seed new`)
  офлайн.
- **Баланс не растёт после транзакции** — нода должна получить блок с
  транзакцией (высота растёт в get_info) и кошелёк должен сканировать по
  свежей копии цепи.

### Нода как служба (автозапуск)

Linux (systemd), пример юнита `/etc/systemd/system/umbra-node.service`:

```ini
[Unit]
Description=UmbraCoin node
After=network-online.target

[Service]
ExecStart=/opt/umbra/target/release/umbra-node --db /var/lib/umbra/chain.redb --rpc 127.0.0.1:18089 --p2p 0.0.0.0:19001
Restart=on-failure
RestartSec=10

[Install]
WantedBy=multi-user.target
```

Затем: `systemctl daemon-reload && systemctl enable --now umbra-node`.
Windows: зарегистрируйте запуск через Task Scheduler (триггер «При входе
в систему» → запуск umbra-node.exe) или как службу через srvany/nssm.