# Obsidian (OBSD) — план действий: развитие и проверки

Дата: 2026-12-25. Основа — PLAN.md (протокол). Здесь — operational-план:
что строим, в каком порядке, и как проверяем каждый шаг.
Правило: **закончил шаг → прошёл его проверки → только потом следующий.**

Инфраструктура:
- Сервер 188.120.234.84 (FirstVDS): Caddy-шлюз в Docker (`freedom-entry-gateway`), xray Reality (systemd).
- ⚠️ VPN-подписка `https://sub.ceet.fun/api/sub/...` — не ломать, проверять после КАЖДОЙ правки Caddyfile.
- Домен ceet.fun (Beget, до 07.2027). `ceet.fun` НЕ добавлять в @reality.
- Новые site-блоки по образцу `https://sub.ceet.fun:9443`.
- Файлы сайта: `/opt/freedom-entry/public/<подпапка>` → в контейнере `/srv/www/<подпапка>`.
- После правки Caddyfile: `docker restart freedom-entry-gateway` (SIGHUP не работает).

---

## Этап 1. Публичный RPC-шлюз (безопасный API) — ✅ ЗАКРЫТ 2026-12-25

**Итог (проверено в проде):**
- Node `/opt/obsidian/bin/obsidian-node` → RPC `127.0.0.1:18089` (высота 3); gateway `/opt/obsidian/bin/obsidian-gateway --config /opt/obsidian/gateway.json` → `127.0.0.1:18090`.
- Публичный вход: `https://ceet.fun:9443/obsidian/api/rpc` и `/obsidian/api/health` (блоки `@obs_rpc`/`@obs_health` в Caddyfile).
- Auth: публичный read-only (`require_api_key: false`) — explorer из браузера ключ скрыть не может; write-методы закрыты whitelist'ом шлюза. `X-API-Key` в коде есть и покрыт e2e (8/8) — ready для партнёрских лимитов.
- Whitelist: get_info, get_block, get_tx, get_recent_blocks, get_utxo, get_txpool, get_balance. Rate limit: 120 req/мин (в gateway).
- Проверки: health `{"height":3,"status":"ok"}` ✅; 140 запросов → 117×200 + 23×429 ✅; `submit_block` → -32601 «метод недоступен через публичный шлюз» ✅; `sub.ceet.fun` = 14 профилей ✅; `cargo test -p gateway` 8/8, workspace зелёный ✅.
- Поддомен `rpc.ceet.fun` не нужен — API на ceet.fun:9443.

**Бэклог этапа:** убрать неиспользуемые `serde`/`thiserror` из crypto-core. (systemd-юниты `obsidian-node`/`obsidian-gateway` уже существовали: active + enabled + Restart=on-failure ✅.)

### 1.1 Что делаем (историч. чек-лист — ЗАМЕЩЁН реализацией из «Итог» выше: ключи X-API-Key реализованы в коде и покрыты e2e, но в проде выключены по дизайну; rate-limit делает gateway (120 req/мин), а не Caddy; rpc.ceet.fun не понадобился — API на ceet.fun:9443; CORS решён whitelist'ом методов)
- [ ] API-ключи: заголовок `X-API-Key`, ключи хранятся на сервере (`/opt/freedom-rpc/keys/`), генерация через `openssl rand -hex 32`.
- [ ] Rate limiting в Caddy (`rate_limited` / `reverse_proxy` + метки): базовый 100 req/мин на IP, с ключом — 1000 req/мин.
- [ ] CORS: разрешить `*` только на read-only методы (get_info, get_block, get_recent_blocks); write-методы НЕ открывать наружу вообще.
- [ ] Whitelist методов: наружу идут только read-only (`get_info`, `get_block`, `get_tx`, `get_recent_blocks`, `get_balance`, `get_supply`). Всё остальное — только с localhost.
- [ ] Логирование запросов (access log Caddy) без ключей в логах.
- [ ] Блок `https://rpc.ceet.fun:9443` (отдельный поддомен → отдельный A-запись в DNS Beget → 188.120.234.84).

### 1.2 Проверки (все выполнены 2026-12-25)
- [x] Read-only методы доступны публично (режим по дизайну), write — отклоняются whitelist'ом.
- [x] `curl` с `X-API-Key` → 200 + валидный JSON (e2e-тесты).
- [x] >лимит запросов → 429 (проверено нагрузкой: 23×429 из 140).
- [x] Write-метод снаружи → JSON-RPC -32601.
- [x] Подписка `sub.ceet.fun` → 14 профилей.
- [x] Тесты gateway 8/8, workspace зелёный.

---

## Этап 2. Блок-эксплорер — ✅ ЗАКРЫТ 2026-12-25

**Итог (проверено в браузере, https://ceet.fun:9443/obsidian/explorer/):**
- Backend: explorer-методы узла через gateway (get_recent_blocks, get_block, get_tx, get_utxo, get_txpool, get_info, get_balance).
- Frontend: `/opt/freedom-entry/public/obsidian/explorer/` (чистый HTML+JS, hash-роутинг, RU/EN).
- Проверено вживую: главная (высота 3 = RPC, версия 0.1.0, 2 UTXO, mempool 0; блок-таблица 0–3, хеши совпадают с RPC: `c90300f7…7deabd95`); страница блока (#3: hash, prev #2, difficulty, nonce, merkle root, награда 35 OBSD); страница tx (txid, входы 0 / выходы 1, coinbase 35.00, ссылка на UTXO); поиск `12345678` → «Блок не найден» (не 500); тёмная тема, RU/EN, копирование хешей.
- Проверки 2.2: высота сверена с RPC ✅; клик по блоку → правильная страница ✅; поиск несуществующего → понятная ошибка ✅; VPN-подписка 14 профилей ✅.

**Бэклог:** Lighthouse mobile ≥ 80 (замерить позже, статика лёгкая — скорее всего пройдёт); автообновление высоты по poll — если не реализовано в frontend, добавить (неблокирует).

---

## Этап 3. Сайт ceet.fun (лендинг) — ✅ ЗАКРЫТ 2026-12-25

### 3.1 Что делаем
- [x] Лендинг Obsidian: `/opt/freedom-entry/public/obsidian/index.html` (hero, приватность CLSAG/libp2p/key image, три шага, кошельки, RPC-шлюз, безопасность, дорожная карта, FAQ; RU/EN; живая статистика сети). Корень `ceet.fun` занят сайтом МастерРемонт — лендинг размещён на `/obsidian/` (не трогать `index.html` в корне).
- [x] Файлы в `/opt/freedom-entry/public/obsidian/` (+ `og.png`, подпапки explorer/wallets/miniapp/widget/exchange).
- [x] Блоки Caddy для `ceet.fun` и `www.ceet.fun` — работают (443 отдаёт сайт, www → 301 → https://ceet.fun/).
- [x] DNS: A `@` и `www` → 188.120.234.84 (проверено Resolve-DnsName; TTL как в зоне Beget).
- [x] SEO: title, description, og:title/description/type/url/site_name/locale/image (1200×630 PNG сгенерирован), twitter:card summary_large_image, favicon (inline SVG).

**Проверки 3.2 (все пройдены 2026-12-25):**
- [x] `https://ceet.fun:9443/obsidian/` → 200 text/html, сертификат валиден.
- [x] www → 301 → https://ceet.fun/; 443 root → 200.
- [x] Визуал: десктоп и мобильный (390×844) — контент в колонку, авто-аудит верстки 0 проблем (контраст, overflow, битые картинки).
- [x] VPN-подписка: 14 профилей (base64 → 14× vless://) ✅.
- [x] `og.png` → 200 image/png; og/twitter-теги видны в HTML.

**Примечание:** «120 с Время блока» на лендинге соответствует `BLOCK_TIME = 120` в `consensus/src/constants.rs`.

### 3.2 Проверки
- [x] `curl -I https://ceet.fun` → 200, правильный сертификат.
- [x] www-редирект или 200 на оба хоста.
- [x] Открыть сайт в браузере, проверить визуал (десктоп + мобильный viewport).
- [x] Подписка VPN работает.

---

## Этап 4. Безопасность (аудит и hardening) ✅ ЗАКРЫТ 2026-12-25

### 4.1 Что делаем
- [x] Изучить реальные кейсы взломов нод/кошельков (RPC без auth, скомпрометированные key-файлы, уязвимости зависимостей) — поискать актуальные CVE по нашим зависимостям (`cargo audit`). ✅ 2026-12-25
- [x] `cargo audit` + `cargo deny` в CI-скрипте; зафиксировать версии. ✅ audit EXIT=0, исключения в `.cargo/audit.toml`
- [x] Проверить: приватные ключи кошелька не логируются, не попадают в RPC-ответы, файлы с правами 600. ✅ Debug скрыт, save() 0o600, perms VPS исправлены
- [x] Key images / double-spend: регресс-тест (отправка одной monedas дважды → вторая отклоняется). ✅ 2 регресс-теста в validate.rs + mempool KeyImageKnown, 51 passed
- [x] Caddy security headers: HSTS, X-Content-Type-Options, X-Frame-Options, CSP для сайта. ✅ проверено curl -I на :9443
- [x] SSH: только ключ (уже так), PasswordAuthentication no, PermitRootLogin prohibit-password — проверить и не ослаблять. ✅ + X11Forwarding no, sshd -t ok
- [x] Firewall: наружу открыты только 22/80/443/9443/8443; 127.0.0.1:19443 и остальные — нет. ✅ аудит ss -tlnp; UFW сознательно не включён (на VPS живут чужие сервисы на доп. портах — задокументировано)
- [x] Бэкап: скрипт `backup.sh` (redb-база + конфиги) по cron раз в сутки, хранение 7 дней. ✅ `/opt/obsidian/backup.sh`, cron 03:17 daily, sha256, ретенция 7 дней

### 4.2 Проверки
- [x] `cargo audit` — 0 critical/high (или задокументированы исключения). ✅
- [x] Pen-чеклист: скан портов снаружи (nmap с другой машины, если есть; иначе проверить binding'и на сервере через `ss -tlnp`). ✅
- [x] Двойная трата отклоняется тестом. ✅
- [x] Security-заголовки видны в curl -I. ✅
- [x] Бэкап создаётся и восстанавливается (тестовый restore). ✅ sha256 chain.redb из архива = живой базе

---

## Этап 5. Документация API для интеграторов — ✅ ЗАКРЫТ 2026-12-25

**Итог (проверено в проде):**
- Страница `https://ceet.fun:9443/obsidian/docs/` — все 11 методов с реальными captured-ответами и примерами на curl/Python/JavaScript/Go/Rust; разделы: Базовый URL, Соглашения, Коды ошибок, Методы, Интеграция.
- `https://ceet.fun:9443/obsidian/docs/openapi.json` — OpenAPI 3.0.3, парсится (ConvertFrom-Json ✅), 11 методов, generic RPC-конверты.
- Задокументирован whitelist публичного шлюза: 7 read-методов доступны, `submit_tx`/`mine_block`/`add_peer`/`scan` — только локальная нода (`-32601` через шлюз); rate limit 120 req/мин; API-ключ не требуется.
- Ссылка «API» в навигации explorer (ru+en) — проверена в проде ✅.
- Проверки: docs 200, openapi отдаётся и парсится ✅; все 12 секций на живой странице ✅; explorer nav-ссылка на месте ✅; `sub.ceet.fun` = 14 профилей (все vless) ✅. Caddyfile не менялся, root index.html не тронут.

### 5.1 Что делаем (историч. чек-лист)
- [x] Страница `/docs` на сайте: все read-only методы, параметры, примеры curl.
- [x] Примеры на Python, JavaScript, Go, Rust (копируемые блоки).
- [x] Раздел «Интеграция»: как получить API-ключ, лимиты, webhooks (план).
- [x] `openapi.json` / spec для RPC.

### 5.2 Проверки
- [x] Каждый пример из документации реально выполнен и даёт показанный ответ.
- [x] Ссылки с главной/из explorer работают.

---

## Этап 6. Кошельки и интеграции

### 6.1 Кошельки
- [x] 6.1a. Обзор существующих кошельков-конкурентов (Trust Wallet, Exodus, MyMonero, Cake и т.п.) — что у них есть: receive/send/history/QR/seed-фразы.
- [x] 6.1b. GUI-кошелёк Obsidian (web-wallet) по образцу лучшего из обзора: `/obsidian/wallet/` на сайте, receive/send/history/QR, RU/EN, localStorage.
- [x] 6.1c. Брокерская криптография на стороне браузера (чистый JS): BLAKE2b-512 + ed25519 (BigInt) — 21/21 векторов совпали с Rust, smoke 9/9. Хеш = BLAKE2b-512→32 байта (не keccak), теги `OBSD/stealth/Hs/v1:` и т.п.
- [x] 6.1d. Seed-фраза BIP39 + экспорт view-key (2026-12-25):
  - Rust `wallet/src/seed.rs`: полный BIP39 (12/15/18/21/24 слова, контрольная сумма SHA256 high-order bits, PBKDF2-HMAC-SHA512 2048 итераций), wordlist 2048 слов (SHA256 `2F5EED53…24DBDA`), `PrivateAddress::from_seed([u8;64])`.
  - CLI: `wallet seed new [--words N] [--wallet f]`, `wallet seed import --mnemonic … --wallet f`, `wallet viewkey`.
  - Валидация: официальный вектор BIP39 (entropy 16×0x00, passphrase "TREZOR") → seed `c55257c3…e7463b04` — совпадает с OpenSSL/Node и vectors.json trezor/python-mnemonic; пустая passphrase → `5eb00bbd…2ce9e38e4`. Кросс-сверка Rust↔Node байт-в-байт.
  - Исправлено по пути: (1) в PBKDF2 U_1 ключ/сообщение были перепутаны (RFC 8018 §5.2: ключ = пароль, сообщение = salt‖INT(i)); (2) контрольная сумма BIP39 бралась из младших бит вместо старших.
  - Тесты wallet: 9/9 lib + cli_e2e 1/1 + e2e 2/2; JS-наборы 21/21 и 9/9 — зелёные.
  - Seed-фраза → аккаунт 0 = прямое отображение 64 байт PBKDF2-семени в существующую деривацию (view=Hs(seed[0..32]), spend=Hs(seed[32..])) — JS и Rust согласованы; multi-account (счётчик индекса) отложен в бэклог.
- [x] 6.1e. Деплой обновлённых файлов сайта на VPS (`/opt/freedom-entry/public/obsidian/wallet/`) + проверка в проде (2026-12-25):
  - BIP39-мнемоника заведена в web-wallet (`site/wallet/index.html`): создание кошелька = 12 слов BIP39 (26 замен, самопроверка якорей, inline-JS syntax OK); импорт принимает 128-hex секрет ИЛИ сид-фразу с опциональной passphrase (применяется только к мнемонике); бэкап-экран показывает сид-фразу + hex-запас; мнемоника сохраняется в localStorage (`mnemonic`-поле, старые кошельки совместимы).
  - Словари RU/EN: 69/69 ключей идентичны (parity-тест); исправлен латентный баг `applyLang → render()` (неопределённая функция) → `route()`.
  - Полный Rust-прогон: 134 теста, 0 провалов (consensus 51, crypto-core 15, gateway 18+8 e2e, net 5+3, node 18+1, storage 1, tools 2, wallet 9+1 cli_e2e+2 e2e).
  - Деплой: scp → `/opt/freedom-entry/public/obsidian/wallet/` (index.html + qrcode.js + js/ с 5 файлами, включая bip39-wordlist.js и obsidian-bip39.js). Caddy не трогали → правило 14 VPN-профилей не затронуто.
  - Прод-проверка: `https://ceet.fun:9443/obsidian/wallet/` → 200, содержит `obsidian-bip39.js`; `/js/obsidian-bip39.js` → 200; `/js/bip39-wordlist.js` → 200.

### 6.2 Биржи и обменники (подготовка)
- [x] Webhooks (new block, tx confirmed) — подпись HMAC-SHA256 (`sha256=<hex>`, заголовки `X-Obsidian-Event/Timestamp/Signature`). Реализация на стороне шлюза: `gateway/src/webhooks.rs` (общий `dispatch`, события фильтруются по списку `events` в конфиге) + `gateway/src/txwatch.rs` (LRU-трекер txid из `submit_tx`/`send`, подтверждение по txid из новых блоков, `confirmations`). Тесты: 3 unit (txwatch) + e2e `webhook_tx_confirmed` (подпись, payload, однократность). Прогон: gateway 21 unit + 9 e2e, 0 провалов (2026-12-25).
- [x] API `get_deposits_address` для кастодиантов (отдельный депозитный адрес на метку-кастодиана). Реализация: `wallet/src/deposit.rs` (мастер-секрет `<db>.deposit_master` создаётся при первом запуске, 0600 на unix; вывод адреса = `OBSD/deposit/v1:` + роль + мастер + label — недо-консенсусный тег, не конфликтует с кошельковыми) + RPC-метод ноды (`AppState.deposit_master`; label 1–64 символа `[A-Za-z0-9-_.:]`; ответ `{label, view, spend, address}`) + белый список шлюза (теперь 10 методов). Тесты: 5 unit в wallet + 3 unit в node; полный прогон workspace — 146 тестов, 0 провалов (2026-12-25).
- [x] Пакет «Listing kit»: spec, explorer, RPC-доступ, метрики — страница для листинг-команд бирж. Реализация: `site/listing/index.html` — spec-таблица (все константы сети), модель приватности, живые метрики (get_info, poll 30 c, деградация в «—»), RPC-раздел с 10 методами и curl-примером, депозитные адреса (`get_deposits_address`, custodial-учёт), вебхуки (HMAC-payload + Node.js-пример верификации), ссылка на обозреватель, чек-лист листинга 6 шагов. i18n RU/EN: 75/75 ключей идентичны (parity-проверка attrs ↔ словари); рендер и переключатель проверены на локальном сервере с живыми метриками (height 3, diff 1, utxo 2, v0.1.0) (2026-12-25).

- [x] Майнинг-награда на настоящий stealth-адрес (2026-12-25). `RewardTarget` в `node/src/miner.rs`: ветка `Stealth(PublicAddress)` строит miner_tx через `create_stealth` (P = Hs(r·A)·G + B, view_tag, r·G в extra TLV) — выход видит `scan_account` кошелька; ветка `Raw([u8;32])` оставлена для тестов/совместимости. RPC `mine_block` принимает `"address"`: 32 байта → raw, 64 байта → stealth (view||spend); невалидная точка (decompress = None) → ошибка JSON-RPC. Тесты: `mine_to_stealth_address_is_detected_by_wallet_scan` (miner → scan_account находит выход, баланс 3500), `mine_to_stealth_address_rejects_invalid_point` (y=2 — точки нет на кривой → ошибка), e2e `mine_block_to_deposit_address_is_visible_in_get_deposits_payments` (награда видна в `get_deposits_payments` по депозитному адресу + отказ на битом адресе). Полный прогон workspace: все тесты, 0 провалов.

### 6.3 Игры и приложения
- [x] Протокол приёма платежей: invoice → wait confirmations → callback. Реализация: `gateway/src/invoices.rs` — REST `POST /invoice` (amount_atoms, label, callback_url, confirmations, ttl_sec) → депозитный адрес ноды (`get_deposits_address`) + view_key + invoice_id (`inv_` + 24 hex) + одноразовый callback-секрет; `GET /invoice/{id}` (X-API-Key, ленивое истечение TTL); монитор `run_monitor` поллит `get_deposits_payments` по всем pending (Semaphore(8)), дедуп по (txid,out_idx)→height, порог суммы, глубина от последнего платежа; callback с HMAC `sha256=<hex>` (3 попытки, backoff 2/10 с); SSRF-фильтр callback_url (блокировка private/loopback/link-local/CGNAT/reserved, опция `invoice_allow_local_callback` для теста); eviction при переполнении хранилища. Тесты: 10 unit в invoices + e2e `invoice_create_poll_and_callback` (создание, SSRF-отказ, 401 без ключа, сокрытие view_key в pending, poll→paid, callback с валидной подписью, отсутствие дублей); полный прогон workspace — 159 тестов, 0 провалов (2026-12-25).
- [x] SDK-библиотека: Rust crate `obsidian-sdk` (JSON-RPC + инвойсы, 7 юнит-тестов + doctest) и JS UMD `site/sdk/js/obsidian-sdk.js` (getBalance/send/scan/createInvoice/checkPayment/waitForPayment/verifyWebhook, smoke-тест в Node); демо `site/sdk/index.html`, пример webhook `site/sdk/js/webhook-node-example.js`.

### 6.4 Маркетплейсы / виджеты
- [x] Виджет `obsidian-donate` (кнопка + QR, встраиваемый `<script>`) — `site/widgets/obsidian-donate.js` v1.0.0: UMD, авто-встраивание по `<button data-obsidian-donate>` / `.obsidian-donate`, JS-API `ObsidianDonate.pay()`, QR (ленивая загрузка qrcode.js), Polling `GET /invoice/{id}`, статусы pending/paid/expired, RU/EN, работает без API-ключа (2026-12-26).
- [x] Checkout-виджет для магазинов (сумма, адрес, статус оплаты, webhook) — `site/widgets/obsidian-checkout.js` v1.0.0: сумма в OBSD/atoms через `data-amount`/`data-amount-atoms`, `data-order-id`/`data-title`, диалог оплаты (адрес + QR + копирование + таймер), опрос инвойса, подписанный webhook на стороне мерчанта (проверка HMAC в `site/sdk/js/webhook-node-example.js`); демо-страница `site/widgets/index.html` (2026-12-26).
- [x] Публичный доступ шлюза для виджетов (2026-12-26): `/invoice` и `/invoice/{id}` работают без X-API-Key (аноним с per-IP rate-limit), неверный ключ → 401, CORS по `allowed_origins` (`Access-Control-Allow-Origin` + `Vary: Origin`); e2e-тест расширен (анонимный GET/POST, CORS заголовки для разрешённого и чужого origin, 401 на неверный ключ). Полный прогон workspace: 170 тестов, 0 провалов. В проде `allowed_origins` добавлен и шлюз передеployен 2026-12-26 (CORS проверен снаружи).

### 6.5 Проверки каждого пункта
- [x] E2E-тест: отправка реальной транзакции → появление в explorer → webhook сработал — `gateway/tests/e2e_real_chain.rs`: настоящий узел (genesis + 20 блоков финансирования), реальный invoice через gateway (анонимный POST), реальная stealth-транзакция из кошелька, submit_tx → mempool → mine_block → видимость в get_tx/get_recent_blocks → poll_once → state=paid → webhook с валидной HMAC-подписью, повторный poll_once без дублей. (2026-12-25)
- [x] Виджет на тестовой HTML-странице работает (открыть и проверить в браузере). Проверено 2026-12-25 в браузере против локального узла+шлюза (`site/widgets/index.html?gateway=http://127.0.0.1:18099`): донат-виджет создаёт инвойс (POST /invoice → 201), показывает адрес депозита и QR (canvas 196×196, подгрузка qrcode.js через `qrScriptUrl`), опрос `GET /invoice/{id}` → 200 в статусе pending; checkout-виджет — заказ demo-001, 0.5 OBSD, аналогично. Ошибок в консоли нет. Для прода виджеты требуют `allowed_origins` в конфиге шлюза и передеплой (см. 6.4) — **сделано 2026-12-26**.
- [x] SDK-примеры из docs выполняются. Проверено 2026-12-25: (1) `cargo test -p obsidian-sdk` — 7 юнит-тестов + 1 doctest (пример в `lib.rs`), «test result: ok»; (2) JS smoke `node sdk/tests/smoke.mjs.cjs` → «SDK SMOKE OK», exit 0 (mock fetch: getInfo/getBalance/send/createInvoice, RPC-ошибка с кодом `rpc`, HMAC-подпись вебхука `sha256=<hex>`); (3) пример `site/sdk/js/webhook-node-example.js` поднят на `:8081/hook` и проверен вживую — валидная подпись → 200, неверная → 401, устаревший timestamp → 400; (4) демо-страница `site/sdk/index.html` открыта в браузере против локального шлюза `http://127.0.0.1:18099`: кнопки get_info / «Создать инвойс» / «Проверить оплату» отдают реальные данные (инвойс `inv_…`, адрес депозита, state pending), 0 ошибок консоли. Исправлен комментарий-пример в шапке `obsidian-sdk.js` (`ObsidianSDK.create(...)` вместо `new ObsidianSDK(...)`).

---

## Этап 7. Финал этапа

- [x] Полный прогон: `cargo test --workspace`, e2e, smoke-скрипты на сервере. 2026-12-25: `cargo test --workspace` — **171 тест, 0 провалов** (26 наборов, включая доктест obsidian-sdk). Разбивка: crypto-core 15, consensus 51, storage 1, net 8, node 27, wallet 17, tools 2, gateway 42 (в т.ч. e2e `gateway_e2e` 10 + `e2e_real_chain` 1 на настоящем(chain)), sdk 7+1 доктест. Smoke-скрипты: `node sdk/tests/smoke.mjs.cjs` → «SDK SMOKE OK» (exit 0); webhook-пример `check.mjs` — 3/3 кейса (валидная подпись 200, неверная 401, устаревший timestamp 400). Лог прогона: `.local-demo/testrun.log`. Smoke на боевом сервере — **выполнен 2026-12-26** (см. Этап 8, «Прод-проверки после пиринга»).
- [x] Файл STATUS.md — что готово, что в бэклоге. Создан `STATUS.md` (2026-12-25): готово (ядро, gateway, SDK, виджеты, сайт, прод-инфраструктура), таблица тестов 171/0, e2e-покрытие, бэклог из 7 пунктов (прод `allowed_origins`+передеплой, серверный smoke, чистка crypto-core, Lighthouse/автоpolling эксплорера, мульти-аккаунт seed, партнёрские ключи, UFW), инструкция локального запуска.
- [x] Коммит + тег версии. 2026-12-25: `git init` (ветка `main`), коммит `982168b` «OBSD 0.1.0: полный релиз этапа», аннотированный тег `v0.1.0`. В репозиторий 116 файлов (крейты, тесты, сайт, доки); исключены рантайм-артефакты (`.local-demo`, `smoke/` с redb+identity, рабочие логи `check*.txt`/`expand.txt`) через `.gitignore`.

---

## Этап 8. P2P-пиринг двух серверов — ✅ ЗАКРЫТ 2026-12-26

**Итог (проверено на обоих серверах):**
- Пересобраны release-бинарники из актуального исходника на 188.120.234.84 (старые от 25.12
  не имели `get_block`/`get_deposits_payments`). Задеплоены node/gateway/tools, бэкапы `*.bak-1226`.
- Главный узел: `--no-p2p` → `--p2p 0.0.0.0:19001 --peer /ip4/212.22.74.114/tcp/19001`;
  цепочка цела (высота 3, head `c90300f7…`), gateway health ok.
- Сид 212.22.74.114: новый бинарник + копия главной БД (старая — `chain.redb.bak-testnet`;
  genesis сидов не совпадал, цепи были несовместимы), `--peer /ip4/188.120.234.84/tcp/19001`.
- Проверки: идентичный head на обоих (height=3, utxo_count 2); ESTAB-соединение :19001 с обеих
  сторон; лог сида «голова height=3 (наша 3)». ufw на сиде порты уже открыты; на главном uFW
  не включаем (бэклог п.7 STATUS).
- Ограничение: диск сида заполнен на 96% (417 МБ свободно) — не складывать там артефактов.

**Прод-проверки после пиринга (2026-12-26) — ✅:**
- Smoke с Windows против `https://ceet.fun:9443/obsidian/api/*`: CORS wildcard (чужой Origin →
  200 + эхо `Access-Control-Allow-Origin`), health/get_info, whitelist (write-методы снаружи →
  -32601), эксплорер 200, корень сайта 200.
- **Фикс invoice-роутов**: в `Caddyfile.entry` их не было вовсе (ранее числились сделанными —
  ошибка). Добавлены `@obs_invoice_bare` + `@obs_invoice_get` (`path_regexp` + `rewrite`, т.к.
  `uri replace_regex` в этой сборке Caddy отсутствует) в сниппет `(entry_public)` и сайт ceet.fun.
  Проверка: `POST /obsidian/api/invoice` → **201** с JSON инвойса; `GET /invoice/{id}` роут тоже
  отвечает. `caddy validate` зелёный, контейнер Up.
- VPN-подписка не задета: `sub.ceet.fun:9443/api/sub/sYhoxDJjDaNSQja-` → 200, 14 vless-профилей;
  502 на legacy-префиксах (`/sq2kkU2…` → порты 11080–11088 без листенеров) — существовавшее
  состояние, не регрессия.
- **Живой тест распространения**: на сиде `mine_block` (адрес из `get_deposits_address`, label
  `propagation-test`) → блок height 4 `e8e53cba…` (награда 3500 atoms); главный узел **сам**
  подхватил его по P2P: head height 4, utxo_count 3, цепь непрерывна; публичный health →
  `{"height":4}`. Бэкап главной БД до теста: `chain.redb.bak-pre-proptest`.

---

## Приоритеты и зависимости

```
Этап 1 (RPC) ──► Этап 2 (explorer) ──► Этап 3 (сайт+explorer вместе)
        │
        ▼
Этап 4 (безопасность) ──► Этап 5 (доки) ──► Этап 6 (кошельки/интеграции) ──► Этап 7
```

Начинаем с Этапа 1. Каждый шаг закрываем проверками из чек-листов.