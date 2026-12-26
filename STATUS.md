# OBSD (Obsidian) — STATUS

Дата: 2026-12-26. Версия: **0.1.0**. Статус: **все этапы ROADMAP (1–7) закрыты; P2P-пиринг двух серверов выполнен;
прод smoke-тесты пройдены, invoice-роуты починены, распространение блоков между узлами проверено вживую (высота 4);
добавлены десктопные GUI — кошелёк (`wallet-ui`) и майнер (`miner-ui`), release-сборки готовы**.

Блокчейн OBSD: приватные платёжи (stealth-адреса, view tags), PoS-консенсус с EWMA-сложностью,
JSON-RPC узел, публичный шлюз с rate-limit и whitelist'ом, вебхуки с HMAC-подписью,
кошельки, SDK (Rust + JS), веб-виджеты (донат/checkout), обозреватель и сайт.

---

## Обновление 2026-12-26 (подготовка к публичному релизу)

- **Авто-майнинг в узле**: флаги `--mine <адрес>` и `--mine-interval <сек>` (по умолчанию 60). Фоновая задача майнит блок с наградой на адрес; адрес — 32 hex (raw spend-pubkey) или 64 hex (view||spend, stealth). Новые helper'ы `rpc::parse_mine_target` / `rpc::mine_block_local` (майнинг + apply_block + удаление из mempool + broadcast). Проверено локально на копии базы (высота 19→24 за ~16 с) и на проде (в журнале «авто-майнинг: блок, высота 22»).
- **keygen**: бинарь `e2e/src/bin/keygen.rs` — генерирует 12-слов мнемонику и JSON `{mnemonic, secret, address}` для создания bootstrap-кошелька.
- **Прод (188.120.234.84)**: bootstrap-кошелёк создан и пополнен (адрес `9ba2ffe8…c4d5`, файл `/opt/obsidian/bootstrap-wallet.json`, chmod 600); send через публичный шлюз 18090 проверен живьём (txid `00de5b71…83fc4`); весь workspace пересобран на сервере, новые obsidian-node/obsidian-gateway задеплоены (бэкапы `.bak-mine`), в юнит узла добавлен `--mine <bootstrap> --mine-interval 60` — сеть майнит сама.
- **Безопасность**: аудит прав на проде — `bootstrap-wallet.json`, `chain.deposit_master`, `chain.identity` = 600; исправлен код `net::load_or_create_identity` — новый identity-файл теперь создаётся сразу с 0600 (содержит приватный ключ). Whitelist шлюза остаётся узким (13 методов, `mine_block` и админ-методы наружу не торчат); RPC узла только на 127.0.0.1.
- **Тесты**: `cargo test --workspace` — все ~170 тестов зелёные; E2E-смоук `obsidian-e2e` — все проверки пройдены («вывод средств работает»), включая негативные кейсы (битый secret, нулевой баланс, битый адрес майнинга).
- **Финальная верификация прода (2026-12-26)**: публичный RPC `https://ceet.fun:9443/obsidian/api/rpc` отвечает снаружи (get_info, высота растёт благодаря авто-майнингу); все страницы (/, /explorer/, /docs/, /wallet/, widget.js) — HTTP 200; **живой тест вывода**: keygen сгенерировал новый кошелёк, `send` 100 atoms с bootstrap-кошелька через публичный шлюз (txid `58ca0989…fbb8`) попал в блок, баланс нового кошелька = 100 atoms. Монеты выводятся end-to-end через публичный интерфейс. ✅

---

## Редизайн сайта (2026-12-26)
- index.html полностью переписан: тёмная премиальная тема, Cormorant Garamond (display) + Manrope (body) + JetBrains Mono, все шрифты self-hosted (67 woff2, latin+cyrillic, @font-face + unicode-range).
- Анимации: GSAP 3.12.5 + ScrollTrigger (self-hosted vendor/gsap.min.js, vendor/ScrollTrigger.min.js — CDN запрещён CSP). Hero-таймлайн, ScrollTrigger.batch для .reveal, выезд h2, road-fill scrub на дорожной карте, SVG ring-art с вращением. Reduced-motion fallback: класс .no-motion, всё видно без JS.
- Исправлен баг путей в assets/fonts/fonts.css (url('../assets/fonts/...') давал /assets/assets/... — заменено на './').
- Проверено: локально (8791) и прод (https://ceet.fun:9443/obsidian/) — 0 ошибок консоли, высота сети из /health (4), EN/RU переключение, мобильный 390px без overflow, impeccable detect — замечаний нет.
- Задеплоено scp в /opt/freedom-entry/public/obsidian/ (index.html, vendor/, assets/fonts/).

## Что готово

### Протокол и ядро
- **crypto-core** — крипто-примитивы на audited-библиотеках (curve25519-dalek, ed25519-dalek, blake2, sha2, merlin): stealth-адреса `P = Hs(r·A)·G + B`, view tag, ring-подписи (CLSAG-совместимый скелет).
- **consensus** — PoS-консенсус, EWMA-сложность, эмиссия ~3500 atoms/блок (h ≥ 1), genesis-награда 0.
- **storage** — хранилище на redb (блоки, UTXO, mempool, индексы).
- **net** — P2P на libp2p (gossip, request-response, noise/yamux).
- **node** — узел: JSON-RPC (18 методов, в т.ч. `mine_block`, `get_deposits_address`, `get_deposits_payments`, `build_transaction`, `submit_tx`, `scan_account`), майнер с наградой на stealth-адрес, депозитный мастер-ключ (тег, не конфликтует с кошельковым).
- **wallet** — кошельки: stealth-сканирование (`scan_account`), мультисиг-аккаунты, учёт депозитов.

### Интеграционный слой
- **gateway** — публичный шлюз (axum): прокси RPC с whitelist'ом и rate-limit, REST-инвойсы
  (`POST /invoice`, `GET /invoice/{id}`) с анонимным доступом для виджетов, монитор платежей
  (poll → dedup → callback с HMAC `sha256=<hex>`, 3 попытки с backoff), SSRF-фильтр callback-URL,
  CORS по `allowed_origins`.
- **sdk** — Rust-крейт `obsidian-sdk` (JSON-RPC + инвойсы, 7 юнит-тестов + doctest) и JS UMD
  `site/sdk/js/obsidian-sdk.js` (getBalance/send/scan/createInvoice/checkPayment/waitForPayment/
  verifyWebhook). Демо `site/sdk/index.html`, пример webhook `site/sdk/js/webhook-node-example.js`.

### Виджеты и сайт (`site/`, деплой в `/opt/freedom-entry/public/`)
- **Эксплорер** `/obsidian/explorer/` — блоки, tx, UTXO, mempool, хеш-роутинг, RU/EN, живой RPC.
- **Виджеты** `site/widgets/` — `obsidian-donate` (кнопка + QR + polling) и `obsidian-checkout`
  (сумма, заказ, диалог оплаты, webhook). Демо-страница с переопределением gateway через `?gateway=`.
- **Listing kit** `site/listing/` — spec-таблица констант сети, модель приватности, живые метрики,
  RPC-раздел, депозитные адреса, вебхуки, чек-лист листинга для бирж. i18n RU/EN (75/75 ключей).
- **Сайт и документация** — landing, SPEC, GTM, примеры интеграций.

### Десктопные GUI-приложения (2026-12-26)
- **wallet-ui** → `obsidian-wallet.exe` — десктопный кошелёк (Rust + egui/eframe 0.31,
  Windows/Linux/macOS): создание кошелька/импорт seed-фразы, баланс, история (scan),
  отправка (send, сумма в OBSD + комиссия), копирование адреса/сида, журнал.
  Все RPC в фоновых потоках (mpsc) — окно не зависает. Работает и с локальным узлом
  (127.0.0.1:18089), и через публичный шлюз `https://ceet.fun:9443/obsidian/api/rpc`
  (get_balance/scan/send входят в whitelist шлюза).
- **miner-ui** → `obsidian-miner.exe` — майнер «скачал → открыл → майнишь»:
  автосоздание кошелька майнера (miner-wallet.obsdb + mnemonic), кнопки
  «Мајнировать блок» / «Авто-майнинг», панель статуса (высота, сложность,
  намайнено блоков, заработано, баланс), журнал. Требует узел с прямым RPC
  (`mine_block` не входит в whitelist шлюза). Аргумент `--rpc http://адрес:порт`.
- Release-сборки: `target/release/obsidian-wallet.exe` и `obsidian-miner.exe`
  (~20 МБ каждый, проверено `cargo build --release`). README — в папках крейтов.
- Файлы кошельков создаются в папке запуска программы; seed показывается при создании.

### Инфраструктура (сервер 188.120.234.84)
- Node `/opt/obsidian/bin/obsidian-node` → RPC `127.0.0.1:18089` (systemd, Restart=on-failure).
- Gateway `/opt/obsidian/bin/obsidian-gateway` → `127.0.0.1:18090` (systemd).
- Публичный вход: `https://ceet.fun:9443/obsidian/api/rpc`, `/obsidian/api/health`,
  `/obsidian/api/invoice*` (blocks `@obs_rpc`/`@obs_health` в Caddyfile, контейнер
  `freedom-entry-gateway`).
- Auth-модель: публичный read-only (`require_api_key: false` — ключ в браузере скрыть нельзя),
  write-методы закрыты whitelist'ом шлюза; `X-API-Key` реализован и покрыт e2e — готов к
  партнёрским лимитам. Rate limit 120 req/мин (проверено нагрузкой: 23×429 из 140).
- Проверки прода: health `{"height":4,"status":"ok"}`, `submit_block` снаружи → -32601,
  invoice POST → 201, VPN-подписка `sub.ceet.fun` не затронута (14 профилей).

### P2P-пиринг двух серверов (2026-12-26) — ✅ выполнено

Цель: главный сервер 188.120.234.84 и seed-сервер 212.22.74.114 работают в одной P2P-сети.

- **Пересборка release-бинарников** из актуального исходника на главном сервере
  (`/opt/obsidian/src-new`, cargo 1.101.0, ~4 мин). Старые бинарники от 25.12 были устаревшими
  (не было `get_block`/`get_deposits_payments`).
- **Главный сервер:** бинарники node/gateway/tools заменены в `/opt/obsidian/bin/`
  (бэкапы `*.bak-1226`), в юните `--no-p2p` заменён на
  `--p2p 0.0.0.0:19001 --peer /ip4/212.22.74.114/tcp/19001`. Цепочка не пострадала:
  высота 3, head `c90300f7…`, utxo_count 2 — как до обновления. Gateway перезапущен,
  health `{"height":3,"status":"ok"}`.
- **Seed-сервер:** скопирован новый бинарник (бэкап `obsidian-node.bak-old`), база
  `/var/lib/obsidian/chain.redb` заменена копией главной (старая — `chain.redb.bak-testnet`;
  у сидов genesis не совпадал с главным, цепи были несовместимы). В юнит добавлен
  `--peer /ip4/188.120.234.84/tcp/19001`.
- **Проверки:** оба узла отдают идентичный head (height=3, id `c90300f78eb35f8c…`, utxo_count 2);
  TCP-соединение `212.22.74.114 ↔ 188.120.234.84:19001` ESTAB с обеих сторон; в логе сида
  `[p2p] голова height=3 c90300f78eb35f8c (наша 3)` — синхронизация подтверждена.
  Peer-id: главный `12D3KooWMJBP…`, сид `12D3KooWREtp…`.
- ufw на сиде: 19001/tcp и 18089/tcp уже разрешены из Anywhere. На главном uFW не включался
  (решение владельца, см. бэклог п.7).
- Диск сида: 417 МБ свободно (96% занято) — временные файлы удалены; большие артефакты на сид
  не копировать.

### Прод smoke-тесты, фикс invoice-роутов и тест распространения (2026-12-26) — ✅ выполнено

**Smoke-тесты прода** (`https://ceet.fun:9443/obsidian/api/*`, с Windows, вне сервера):
- **CORS**: запрос с `Origin: https://example.com` → 200 + эхо `Access-Control-Allow-Origin` —
  wildcard `"*"` в `gateway.json` работает как allow-all (виджеты с любого домена).
- **health** → `{"height":4,"status":"ok"}`; **get_info** → head, id блока, utxo_count, peer_id — ок.
- **Whitelist**: `submit_block` снаружи → -32601 «метод недоступен через публичный шлюз» — write-методы закрыты.
- **Эксплорер** `/obsidian/explorer/` → 200; корень ceet.fun → 200.
- **Invoice**: `POST /obsidian/api/invoice` → **HTTP 201** с JSON (id `inv_1514be38b95730c6bc8632ad`,
  stealth-адрес, spend/view-ключи, state pending, expires_at) — тестовый инвойс безвреден.

**Фикс invoice-роутов в Caddyfile** (бэклог-пункт, раньше числился сделанным ошибочно):
- Причина 404: в `Caddyfile.entry` вообще не было роутов для `/obsidian/api/invoice*` — только
  `@obs_rpc` и `@obs_health`. Прежняя запись в STATUS.md была неверной.
- Попутно выяснилось: в этой сборке Caddy нет поддирективы `uri replace_regex` (первый патч уронил
  контейнер в crash-loop). Рабочий вариант — `path_regexp` + `rewrite`:
  ```
  @obs_invoice_bare path /obsidian/api/invoice
  handle @obs_invoice_bare { rewrite * /invoice; reverse_proxy 127.0.0.1:18090 }
  @obs_invoice_get path_regexp obs_invoice_id ^/obsidian/api/invoice/(?P<id>[^/]+)$
  handle @obs_invoice_get { rewrite * /invoice/{re.obs_invoice_id.id}; reverse_proxy 127.0.0.1:18090 }
  ```
  Блок добавлен в сниппет `(entry_public)` и в сайт `https://ceet.fun:9443`; `caddy validate` зелёный,
  контейнер `freedom-entry-gateway` Up.

**Целостность VPN-подписки** (после рестарта Caddy):
- `sub.ceet.fun:9443/api/sub/sYhoxDJjDaNSQja-` → 200, декодируется base64, **14 vless-профилей** —
  как и ожидалось; блок в Caddyfile не тронут.
- 502 на старых префиксах (`/sq2kkU2…` → апстримы 11080/11082/11084/11086/11088) — **существовавшее
  состояние до правок**: на эти порты нет листенеров (проверено `ss -ltnp`), это legacy-маршруты.
  Не регрессия, не чинить (решение: не трогать VPN-инфраструктуру).

**Тест распространения блока между узлами (живой P2P)**:
- Бэкап главной БД до теста: `/opt/obsidian/data/chain.redb.bak-pre-proptest` (2 662 400 байт).
- На сиде: `get_deposits_address {label: "propagation-test"}` → адрес `9dc41a5c…`;
  `mine_block` → блок **height 4**, id `e8e53cba58520e8b485225828bf38e37d86419aac7bd15fae05231b48e0cde93`,
  награда 3500 atoms, prev_hash `c90300f7…` (цепь непрерывна), utxo_count 2 → 3.
- Главный узел **сам подхватил блок по P2P** (без каких-либо ручных действий): head height 4,
  тот же id, utxo_count 3; `get_recent_blocks` отдаёт всю цепь 0–4. Публичный health → `{"height":4}`.
- Вывод: gossip-распространение блоков между серверами работает вживую, а не только на бумаге.

---

## Тесты (2026-12-25)

`cargo test --workspace` — **171 passed, 0 failed** (26 наборов, включая доктесты). Лог:
`.local-demo/testrun.log`.

| Крейт | Тесты | Примечание |
|---|---|---|
| crypto-core | 15 | крипто-примитивы, stealth |
| consensus | 51 | консенсус, сложность, эмиссия |
| storage | 1 | redb |
| net | 8 | libp2p, два роя |
| node | 27 | RPC, майнинг, два узла (e2e) |
| wallet | 17 | кошельки, депозиты, e2e CLI |
| tools | 2 | утилиты |
| gateway | 42 | unit + e2e `gateway_e2e` (10) + `e2e_real_chain` (1) |
| sdk | 7 + 1 доктест | Rust SDK |

Ключевые e2e:
- `gateway/tests/e2e_real_chain.rs` — genesis → 20 блоков финансирования → анонимный инвойс →
  stealth-транзакция → submit → майн → poll_once → paid → webhook с валидной HMAC, без дублей.
- `gateway/tests/gateway_e2e.rs` — CORS, анонимный доступ, инвойсы, rate-limit, 401.
- Smoke-скрипты: `node sdk/tests/smoke.mjs.cjs` → «SDK SMOKE OK»; webhook-пример — 3/3 кейса
  (валидная подпись 200, неверная 401, устаревший timestamp 400).
- Виджеты и демо SDK проверены в браузере против локального узла+шлюза — 0 ошибок консоли.

---

## Бэклог (после 0.1.0)

1. ~~**Прод-шлюз: `allowed_origins` + передеплой**~~ — **сделано**: в `/opt/obsidian/gateway.json`
   `allowed_origins` = `"*"` + варианты ceet.fun (wildcard = allow-all), gateway перезапущен;
   CORS с чужого Origin проверен снаружи (200 + эхо заголовка).
2. ~~**Smoke-скрипты на боевом сервере**~~ — **сделано**: health/get_info/whitelist/explorer/invoice
   прогнаны против прода с Windows (см. раздел «Прод smoke-тесты… (2026-12-26)» выше); попутно
   починены отсутствовавшие invoice-роуты в Caddyfile.
3. ~~**crypto-core**: убрать неиспользуемые `serde`/`thiserror`~~ — **сделано**: в `crypto-core/Cargo.toml`
   остались только audited-примитивы (curve25519-dalek, ed25519-dalek, blake2, sha2, rand) + proptest
   в dev-зависимостях; `serde`/`thiserror` удалены, сборка и 15 тестов зелёные.
4. ~~**Эксплорер**: Lighthouse mobile ≥ 80~~ — **сделано**: Lighthouse 13.9 (mobile, 127.0.0.1):
   performance 99, accessibility 100, best-practices 100, SEO 100. Автообновление polling'ом —
   сделано (30s + мгновенное обновление при возврате на вкладку). Попутно dev-сервер сайта теперь
   проксирует `/obsidian/api/*` → локальный шлюз (как nginx на проде), иначе виджеты/эксплорер
   локально получали 404 и падали в консоль.
5. ~~**Мульти-аккаунт**: задержки при переключении seed в кошельке~~ — **сделано**: инкрементальный
   скан с кэшем в localStorage (`obsidian-scan-cache`, до 4 аккаунтов): `get_info` → при совпадении
   head `scan {from: head+1}` + merge дедупом по `txid:out_idx` + `get_utxo` для флага траты;
   баланс считается клиентски. Проверено в браузере против локального стенда (2 блока, from=1/from=2,
   блокировка чистит кэш). Попутно исправлен баг: `generateMnemonic` вызывался без `await`
   (создание кошелька падало с «word count must be … got 2»).
6. **Партнёрские API-ключи** — механизм готов, **намеренно выключен** (решение 2026-12-26):
   `require_api_key: true` закрывает ключом ВСЕ RPC-методы, включая публичные read
   (эксплорер и сайт работают через них) — включение сломает публичную часть. Инвойсы/виджеты
   ключом не защищены по замыслу (аноним + per-IP rate limit). Включать, только если появится
   write-потребитель, либо сначала добавить исключение для read-методов из whitelist.
   Активация: `require_api_key: true` + `api_keys` в `/opt/obsidian/gateway.json` + рестарт.
7. UFW на сервере намеренно не включался (инфраструктура FirstVDS; не трогать без решения владельца).
8. ~~**Git remote (резервная копия)**~~ — **сделано 2026-12-26**: bare-репозиторий
   `/opt/obsidian/backups/newcoin.git` на главном сервере (188.120.234.84), remote `backup`,
   запушены `main` + тег `v0.1.0` (HEAD `0bf73ee`). Обновление: `git -C D:\newcoin push backup main --tags`.
   При появлении внешнего хоста (GitHub/Gitea) добавить ещё один remote и запушить туда же.

---

## Как запустить локально

```powershell
# узел
D:\newcoin\target\debug\obsidian-node.exe --db D:\newcoin\.local-demo\chain.redb --rpc 127.0.0.1:18089 --no-p2p
# шлюз (конфиг .local-demo\gateway.json: 127.0.0.1:18099, upstream 18089)
D:\newcoin\target\debug\obsidian-gateway.exe --config D:\newcoin\.local-demo\gateway.json
# сайт (раздаёт site/ и проксирует /obsidian/api/* на шлюз 18099)
node D:\newcoin\site\widgets\.dev-server.cjs   # http://127.0.0.1:8791
```

Инвойсы для виджетов: `http://127.0.0.1:8791/widgets/?gateway=http://127.0.0.1:18099`.