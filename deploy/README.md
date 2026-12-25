# Деплой OBSD в продакшн

Пошаговая инструкция выхода на боевой сервер (FirstVDS, домен ceet.fun).

## 1. Сборка

```powershell
# локально (Windows):
$env:PATH = "$env:USERPROFILE\.cargo\bin;$env:PATH"
cd D:\newcoin
cargo build --release
# бинарники: target\release\obsidian-node.exe, obsidian-gateway.exe
```

На сервер (Linux) перенести release-бинарники (пересобрать под Linux:
`cargo build --release` на самом сервере — предпочтительнее).

## 2. Установка на сервер

```bash
sudo useradd -r -s /usr/sbin/nologin obsidian || true
sudo mkdir -p /opt/obsidian
sudo cp obsidian-node obsidian-gateway /opt/obsidian/
sudo cp deploy/gateway.prod.json /opt/obsidian/gateway.json
sudo chown -R obsidian:obsidian /opt/obsidian
```

**ВАЖНО — перед стартом отредактировать `/opt/obsidian/gateway.json`:**
- `api_keys[0].key` — заменить заглушку на случайный ключ ≥ 24 символов
  (например: `openssl rand -hex 24`);
- `allowed_origins` — добавить все домены, с которых открываются сайт/виджеты
  (по умолчанию: `https://ceet.fun`, `https://www.ceet.fun`);
- `webhooks` — при необходимости добавить получателей уведомлений об оплатах.

## 3. systemd

```bash
sudo cp deploy/obsidian-node.service deploy/obsidian-gateway.service /etc/systemd/system/
sudo systemctl daemon-reload
sudo systemctl enable --now obsidian-node obsidian-gateway
systemctl status obsidian-node obsidian-gateway
```

## 4. Reverse-proxy (порт 9443)

Шлюз слушает `127.0.0.1:18099`. Наружу он уже опубликован как
`https://ceet.fun:9443/obsidian/api` — проверить, что nginx проксирует на
`127.0.0.1:18099` и пробрасывает заголовки `Origin`, `X-Obsidian-*`.
Нода (18089) наружу НЕ публикуется.

## 5. Мониторинг и бэкапы

```bash
sudo cp deploy/backup.sh deploy/healthcheck.sh /opt/obsidian/deploy/
sudo chmod +x /opt/obsidian/deploy/*.sh
# cron:
#   0 */6 * * * /opt/obsidian/deploy/backup.sh >> /var/log/obsidian-backup.log 2>&1
#   * * * * * /opt/obsidian/deploy/healthcheck.sh >> /var/log/obsidian-health.log 2>&1
```

Или любой внешний uptime-монитор на `POST /` с `get_info`.

## 6. Smoke-тесты после деплоя

```bash
curl -s -X POST http://127.0.0.1:18089/ -H 'Content-Type: application/json' \
  -d '{"jsonrpc":"2.0","id":1,"method":"get_info","params":{}}'
curl -sk -X POST https://ceet.fun:9443/obsidian/api -H 'Content-Type: application/json' \
  -H 'Origin: https://ceet.fun' -d '{"jsonrpc":"2.0","id":1,"method":"get_info","params":{}}'
# в ответе заголовка Access-Control-Allow-Origin должен быть https://ceet.fun
```

Затем: создать инвойс через `POST /obsidian/api/invoice` и проверить
CORS-заголовки preflight-запросом (`OPTIONS`).

## 7. Тестнет перед мейннетом

Минимальная схема — 2–3 ноды:

| Нодa | Роль | Публичный порт P2P |
|------|------|--------------------|
| node-1 (текущий сервер) | seed-нода | 19001/tcp (открыть в UFW/панели) |
| node-2 | вторая нода | 19001/tcp |
| node-3 (опционально) | наблюдатель | — |

Запуск второй ноды:

```bash
./obsidian-node --db /opt/obsidian-testnet/chain.redb --rpc 127.0.0.1:18089 \
  --bootnodes /ip4/<IP-node-1>/tcp/19001
# или через RPC первой ноды на каждой второй:
# add_peer {"addr": "/ip4/<IP>/tcp/19001"}
```

Критерии готовности тестнета к мейннету:
- ноды синхронизированы и обмениваются блоками ≥ 2 недели;
- высота растёт стабильно, эмиссия ~3500 atoms/блок;
- инвойсы/вебхуки работают через тестнет-шлюз;
- проведён хотя бы один сценарий «нода упала → systemd поднял → догнала сеть».

## 8. Git remote (бэкап кода)

```bash
git config user.name  "<Ваше имя>"
git config user.email "<ваш email>"
git remote add origin git@github.com:<you>/obsidian.git
git push -u origin main --tags
```

Перед пушем проверить, что в истории нет секретов (ключи API, identity-файлы).
`.gitignore` уже исключает рантайм-артефакты.

## Что НЕ сделано намеренно

- UFW на сервере не включался (инфраструктура FirstVDS — решение за владельцем).
- Листинги на биржах: технический кит готов (`site/listing/`), дальше —
  переговоры и KYC на стороне площадок.