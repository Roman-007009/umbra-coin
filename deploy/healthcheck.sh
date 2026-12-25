#!/usr/bin/env bash
# Uptime-чекер: проверяет ноду и шлюз, при падении пишет в лог.
# Можно ставить в cron каждую минуту:
#   * * * * * /opt/obsidian/deploy/healthcheck.sh >> /var/log/obsidian-health.log 2>&1
set -uo pipefail

NODE_RPC=http://127.0.0.1:18089/
GW_RPC=http://127.0.0.1:18099/obsidian/api   # путь уточните под свой reverse-proxy
FAILED=0

check() {
  local name=$1 url=$2 body=$3
  local code
  code=$(curl -s -o /dev/null -w '%{http_code}' -m 5 -X POST -H 'Content-Type: application/json' -d "$body" "$url" || true)
  if [ "$code" != "200" ]; then
    echo "[$(date -Is)] ПРОВАЛ: $name ($url) -> HTTP $code"
    FAILED=1
  fi
}

check "node"   "$NODE_RPC" '{"jsonrpc":"2.0","id":1,"method":"get_info","params":{}}'
check "gateway" "$GW_RPC" '{"jsonrpc":"2.0","id":1,"method":"get_info","params":{}}'

# Дополнительно: высота головы должна расти — сравниваем с прошлым замером.
STATE=/tmp/obsidian-height
H=$(curl -s -m 5 -X POST -H 'Content-Type: application/json' \
  -d '{"jsonrpc":"2.0","id":1,"method":"get_info","params":{}}' "$NODE_RPC" \
  | grep -o '"height":[0-9]*' | head -1 | cut -d: -f2)
if [ -n "${H:-}" ]; then
  OLD=$(cat "$STATE" 2>/dev/null || echo "")
  if [ -n "$OLD" ] && [ "$H" = "$OLD" ]; then
    AGE=$(( $(date +%s) - $(stat -c %Y "$STATE") ))
    if [ "$AGE" -gt 600 ]; then
      echo "[$(date -Is)] ВНИМАНИЕ: высота не растёт более 10 минут (height=$H)"
      FAILED=1
    fi
  fi
  echo "$H" > "$STATE"
fi

exit $FAILED