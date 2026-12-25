#!/usr/bin/env bash
# Бэкап базы ноды и конфигураций. Запускать по cron, например каждые 6 часов:
#   0 */6 * * * /opt/obsidian/deploy/backup.sh >> /var/log/obsidian-backup.log 2>&1
# Хранить не менее 7 последних копий (старые удаляются автоматически).
set -euo pipefail

SRC_DIR=/opt/obsidian
BACKUP_DIR=/opt/obsidian-backups
KEEP=7

mkdir -p "$BACKUP_DIR"
STAMP=$(date +%Y%m%d-%H%M%S)
DEST="$BACKUP_DIR/chain-$STAMP.redb"

# redb не делает горячий бэкап извне; корректнее всего — копия после остановки
# либо копия работающего файла (допустимо для point-in-time восстановления).
cp "$SRC_DIR/chain.redb" "$DEST"
cp "$SRC_DIR/gateway.json" "$BACKUP_DIR/gateway-$STAMP.json" 2>/dev/null || true

# Ротация: оставляем только KEEP последних копий.
ls -1t "$BACKUP_DIR"/chain-*.redb 2>/dev/null | tail -n +$((KEEP + 1)) | xargs -r rm -f || true

echo "[$(date -Is)] бэкап завершён: $DEST"