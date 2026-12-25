# FINAL PLAN — Obsidian (OBSD) до релиза

Дата: 2026-12-25. Правило: каждый пункт = запись в файл + проверка (тест/прогон/рендер), затем переход к следующему. Чекбоксы отмечаем `[x]` и в ROADMAP.md, и здесь.

## Этап A. Завершение ROADMAP 6.3–6.5

### A1. 6.3 — SDK и протокол платежей
- [x] Invoice-сервис в gateway: `POST /obsidian/api/invoice` (создание: amount_atoms, label, callback_url, confirmations) → выдача депозитного адреса + invoice_id; монитор подтверждений (переиспользовать txwatch/webhook-механизм); callback на callback_url с HMAC-подписью `sha256=<hex>`, ретраи, идемпотентность.
- [x] Тесты gateway: создание invoice, подтверждение, callback-подпись, защита от подделки. (31 lib + 10 e2e, включая `invoice_create_poll_and_callback`)
- [ ] Rust SDK crate `sdk/`: обёртка JSON-RPC (get_info, get_balance, scan, get_tx, send/submit_tx, invoice-клиент). Юнит-тесты на мок-сервере.
- [ ] JS SDK `site/sdk/js/obsidian-sdk.js` (UMD, без сборки): getBalance, send, checkPayment, createInvoice, webhook-верификация пример. Syntax-check + пример страницы.

### A2. 6.4 — Виджеты
- [ ] `obsidian-donate.js` — кнопка+QR, встраиваемый `<script>`, адрес из конфигурации.
- [ ] `obsidian-checkout.js` — сумма, адрес/QR, статус оплаты (poll/long-poll), invoice через gateway.
- [ ] Страница-витрина `site/widgets/index.html` с живым примером; RU/EN i18n, parity-проверка.

## Этап B. Security-аудит (OWASP + crypto-специфика)
- [ ] Gateway: rate limiting, валидация whitelist/label (уже частично), тайминг-безопасное сравнение HMAC/API-ключей, защита от SSRF в webhook URL, лимиты тела запросов, security-заголовки.
- [ ] Node RPC: лимиты методов, отсутствие write-методов без ключа, DoS (большие тела, частые scan).
- [ ] Wallet/site: XSS в обозревателе/кошельке (экранирование вводимых строк, txid-валидация), хранение ключей (0600, не в логах), BIP39-реализация (якоря, no Math.random).
- [ ] Caddy/деплой: TLS, заголовки (HSTS, CSP, X-Frame-Options), 14 VPN-профилей не трогать.
- [ ] Фиксация находок в `SECURITY_AUDIT.md` (findings → fix → retest), исправление найденного.

## Этап C. Ресёрч и подготовка к площадкам
- [ ] Веб-поиск: что нужно пользователям/биржам/маркетплейсам для приёма криптовалюты; идеи по улучшению сервиса и безопасности.
- [ ] Итог ресёрча →改进 список в `RESEARCH.md`; внедрить реалистичное (FAQ, документация, openapi.json, статус-страница).
- [ ] Listing-пакет уже готов (site/listing/). Дополнить: merchant FAQ, SLA-обещания, sandbox-доступ, документация по вебхукам (готово частично).

## Этап D. Финализация
- [ ] 6.5 E2E: реальная транзакция → обозреватель → webhook → invoice callback.
- [ ] Полный прогон `cargo test --workspace`, 0 провалов.
- [ ] STATUS.md (итоговый отчёт), commit + git tag v0.1.0.
- [ ] Деплой изменённых файлов на VPS (scp, Caddy не трогать, 14 VPN-профилей проверить).

## Жёсткие правила (не нарушать)
1. Никогда не добавлять `ceet.fun` в `@reality` (Caddy).
2. VPN-подписка = 14 профилей после любых изменений.
3. Не заменять корневой `index.html` на VPS.
4. Никогда не писать на диск `C:` — все файлы `D:\newcoin\...`.
5. Ответы по-русски, без вопросов — делать по порядку.