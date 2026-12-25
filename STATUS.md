# OBSD (Obsidian) — STATUS

Дата: 2026-12-25. Версия: **0.1.0**. Статус: **все этапы ROADMAP (1–7) закрыты**.

Блокчейн OBSD: приватные платёжи (stealth-адреса, view tags), PoS-консенсус с EWMA-сложностью,
JSON-RPC узел, публичный шлюз с rate-limit и whitelist'ом, вебхуки с HMAC-подписью,
кошельки, SDK (Rust + JS), веб-виджеты (донат/checkout), обозреватель и сайт.

---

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

### Инфраструктура (сервер 188.120.234.84)
- Node `/opt/obsidian/bin/obsidian-node` → RPC `127.0.0.1:18089` (systemd, Restart=on-failure).
- Gateway `/opt/obsidian/bin/obsidian-gateway` → `127.0.0.1:18090` (systemd).
- Публичный вход: `https://ceet.fun:9443/obsidian/api/rpc`, `/obsidian/api/health`,
  `/obsidian/api/invoice*` (blocks `@obs_rpc`/`@obs_health` в Caddyfile, контейнер
  `freedom-entry-gateway`).
- Auth-модель: публичный read-only (`require_api_key: false` — ключ в браузере скрыть нельзя),
  write-методы закрыты whitelist'ом шлюза; `X-API-Key` реализован и покрыт e2e — готов к
  партнёрским лимитам. Rate limit 120 req/мин (проверено нагрузкой: 23×429 из 140).
- Проверки прода: health `{"height":3,"status":"ok"}`, `submit_block` снаружи → -32601,
  VPN-подписка `sub.ceet.fun` не затронута (14 профилей).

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

1. **Прод-шлюз: `allowed_origins` + передеплой** — для боевой работы виджетов из браузера
   нужен CORS-список доменов в `gateway.json` на сервере и перезапуск (сейчас пустой = CORS off).
2. **Smoke-скрипты на боевом сервере** — после передеплоя прогнать health/invoice/explorer против прода.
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
6. **Партнёрские API-ключи**: включить `require_api_key` для write-потребителей при необходимости.
7. UFW на сервере намеренно не включался (инфраструктура FirstVDS; не трогать без решения владельца).
8. **Git remote (резервная копия)** — репозиторий локальный, remote не настроен. Когда появится
   хост (GitHub/Gitea/свой), выполнить:
   ```powershell
   git -C D:\newcoin remote add origin <URL>
   git -C D:\newcoin push -u origin main --tags
   ```
   Теги: `v0.1.0` (релиз этапа), актуальный HEAD — `70bee99`.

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