#!/bin/sh
# Encrypted copies of the bases outside this server: Cloudflare R2 through restic. Runs in the
# container `backup` of compose.yml, which reads the data of the program and cannot change it.
#
#   watch     once an hour: what the program copied into backups/ goes to R2 (what the container runs)
#   once      the same now
#   list      the copies in R2
#   check     reads everything back from R2 and compares it with its checksums
#   recover   a new server: puts the newest copy of every base into the empty folder /recover
#
# The program copies every changed base once a day and by «Створити копію зараз»
# (engine/crates/server/src/backups.rs); a live database file is never read here. The settings are
# in deploy/.env (deploy/README.md, «Резервні копії»).
set -eu

DATA="${VIRNO_BACKUP_DATA:-/data}"
STATUS_DIR="${VIRNO_BACKUP_STATUS:-/status}"
RECOVER="${VIRNO_BACKUP_RECOVER:-/recover}"
EVERY="${VIRNO_BACKUP_EVERY:-60}" # minutes
# the user of the program in its image (deploy/Dockerfile: distroless nonroot)
OWNER="${VIRNO_BACKUP_OWNER:-65532:65532}"
STATUS="$STATUS_DIR/status.json"
# what the last run that reached R2 left for the next ones
SUCCESS="$STATUS_DIR/last-success"
TIDIED="$STATUS_DIR/last-tidy"
CHECKED="$STATUS_DIR/last-check"
export RESTIC_CACHE_DIR="${RESTIC_CACHE_DIR:-/cache}"
export AWS_DEFAULT_REGION=auto
HOST=virno

now() { date -u +%Y-%m-%dT%H:%M:%SZ; }
log() { echo "$(now) virno-backup: $*"; }
kept() { if [ -s "$1" ]; then head -n 1 "$1"; fi; }

# ---- the settings ---------------------------------------------------------------------------------

# Empty when everything is set; `off` when nothing is; otherwise what is missing.
missing() {
  if [ -n "${RESTIC_REPOSITORY:-}" ]; then
    [ -n "${RESTIC_PASSWORD:-}" ] || echo "VIRNO_BACKUP_PASSWORD"
    return
  fi
  if [ -z "${VIRNO_R2_ACCOUNT_ID:-}${VIRNO_R2_ACCESS_KEY_ID:-}${VIRNO_R2_SECRET_ACCESS_KEY:-}${RESTIC_PASSWORD:-}" ]; then
    echo off
    return
  fi
  for pair in \
    "VIRNO_R2_ACCOUNT_ID=${VIRNO_R2_ACCOUNT_ID:-}" "VIRNO_R2_BUCKET=${VIRNO_R2_BUCKET:-}" \
    "VIRNO_R2_ACCESS_KEY_ID=${VIRNO_R2_ACCESS_KEY_ID:-}" \
    "VIRNO_R2_SECRET_ACCESS_KEY=${VIRNO_R2_SECRET_ACCESS_KEY:-}" \
    "VIRNO_BACKUP_PASSWORD=${RESTIC_PASSWORD:-}"; do
    [ -n "${pair#*=}" ] || printf '%s ' "${pair%%=*}"
  done | sed 's/ $//'
}

use_settings() {
  [ -z "${RESTIC_REPOSITORY:-}" ] || return 0
  export RESTIC_REPOSITORY="s3:https://$VIRNO_R2_ACCOUNT_ID.r2.cloudflarestorage.com/$VIRNO_R2_BUCKET/restic"
  export AWS_ACCESS_KEY_ID="$VIRNO_R2_ACCESS_KEY_ID"
  export AWS_SECRET_ACCESS_KEY="$VIRNO_R2_SECRET_ACCESS_KEY"
}

# ---- the state the program shows ------------------------------------------------------------------

# Text for a JSON string: one line, no quotes, no backslashes.
plain() { printf '%s' "$1" | tr '\n\r\t"\\' "   ''" | cut -c 1-300; }

# {"<id of a base>": "<its newest copy>"}: what a run that starts now takes.
newest_copies() {
  sep=""
  printf '{'
  for dir in "$DATA"/backups/*/; do
    id="$(basename "$dir")"
    case "$id" in _* | *[!a-zA-Z0-9_-]*) continue ;; esac
    file="$(newest "$dir")"
    [ -n "$file" ] || continue
    printf '%s"%s":"%s"' "$sep" "$id" "$(plain "$file")"
    sep=,
  done
  printf '}'
}

# The newest finished copy in a folder: the names start with the time.
newest() {
  for f in "$1"/[0-9][0-9][0-9][0-9]-*.db; do [ ! -f "$f" ] || basename "$f"; done | sort | tail -n 1
}

# state, error, copies ({} of newest_copies), snapshots, bytes
tell() {
  success="$(kept "$SUCCESS")"
  tmp="$STATUS.$$"
  printf '{"state":"%s","attemptAt":"%s","successAt":%s,"error":%s,"everyMinutes":%s,"snapshots":%s,"bytes":%s,"copies":%s}\n' \
    "$1" "$(now)" \
    "$([ -n "$success" ] && printf '"%s"' "$success" || printf null)" \
    "$([ -n "$2" ] && printf '"%s"' "$(plain "$2")" || printf null)" \
    "$EVERY" "${4:-null}" "${5:-null}" "$3" > "$tmp"
  chmod 644 "$tmp"
  mv "$tmp" "$STATUS"
}

# What restic could not do, for a person (its exit codes: https://restic.readthedocs.io).
reason() {
  case "$1" in
    10) echo "сховища копій немає" ;;
    11) echo "сховище копій зайняте іншим запуском" ;;
    12) echo "пароль копій (VIRNO_BACKUP_PASSWORD) не підходить до сховища" ;;
    3) echo "частину файлів не вдалося прочитати" ;;
    *) echo "сховище копій не відповідає або не приймає ключ доступу" ;;
  esac
}

# ---- the work -------------------------------------------------------------------------------------

# Runs restic; its code is in $code.
try() {
  code=0
  restic "$@" || code=$?
}

# Opens the storage, makes it on the first run.
open_storage() {
  # restic itself would knock on a storage that does not answer for a quarter of an hour
  code=0
  timeout 120 restic cat config > /dev/null || code=$?
  if [ "$code" = 10 ]; then
    log "the first run: a new storage"
    try init
  fi
  # a lock left by a run that was cut off
  [ "$code" != 0 ] || restic unlock --quiet > /dev/null || true
}

copy() {
  # relative names: the storage holds `backups/…`, and the folder above them is no part of a copy
  cd "$DATA"
  set -- backups
  # reference data loaded from a file
  [ ! -d packs ] || set -- "$@" packs
  # a copy the program is still writing is `.<name>.partial`
  try backup --quiet --host "$HOST" --group-by host --skip-if-unchanged --iexclude '*.partial' "$@"
}

# Once a day: 14 daily, 8 weekly and 12 monthly copies stay.
tidy() {
  [ "$(kept "$TIDIED")" != "$(date -u +%F)" ] || return 0
  try forget --quiet --host "$HOST" --group-by host --keep-within 2d --keep-daily 14 --keep-weekly 8 --keep-monthly 12 --prune
  [ "$code" != 0 ] || date -u +%F > "$TIDIED"
}

# Once a week an eighth of the storage is read back, another one each time.
look() {
  week="$(($(date -u +%s) / 604800))"
  [ "$(kept "$CHECKED")" != "$week" ] || return 0
  try check --quiet --read-data-subset "$((week % 8 + 1))/8"
  [ "$code" != 0 ] || echo "$week" > "$CHECKED"
}

once() {
  lacks="$(missing)"
  if [ "$lacks" = off ]; then
    tell OFF "" "{}"
    return 0
  fi
  if [ -n "$lacks" ]; then
    log "not set: $lacks"
    tell FAILED "у deploy/.env не задано: $lacks" "{}"
    return 1
  fi
  if [ ! -d "$DATA/backups" ]; then
    log "the program has made no copy yet"
    tell UNKNOWN "" "{}"
    return 0
  fi
  use_settings
  copies="$(newest_copies)"
  before="$(kept "$STATUS" | sed -n 's/.*"copies":\({[^}]*}\).*/\1/p')"
  [ -n "$before" ] || before="{}"
  tell RUNNING "" "$before"
  open_storage
  [ "$code" != 0 ] || copy
  # the program removed an old copy while it was read
  if [ "$code" = 3 ]; then copy; fi
  if [ "$code" != 0 ]; then
    log "failed (restic: $code)"
    tell FAILED "$(reason "$code")" "$before"
    return 1
  fi
  now > "$SUCCESS"
  tidy
  [ "$code" != 0 ] || look
  if [ "$code" != 0 ]; then
    log "the storage has a problem (restic: $code)"
    tell FAILED "копію надіслано, але перевірка сховища не пройшла" "$copies"
    return 1
  fi
  count="$(restic snapshots --json --host "$HOST" | tr '{' '\n' | grep -c '"short_id"')" || count=null
  bytes="$(restic stats --json --mode raw-data | sed -n 's/.*"total_size":\([0-9]*\).*/\1/p')" || bytes=null
  tell OK "" "$copies" "$count" "$bytes"
  log "done: $count copies, $bytes bytes"
}

need_settings() {
  lacks="$(missing)"
  if [ -n "$lacks" ]; then
    echo "virno-backup: the settings of the copies are not in deploy/.env: $lacks" >&2
    exit 1
  fi
  use_settings
}

recover() {
  need_settings
  if [ -n "$(ls -A "$RECOVER/bases" 2> /dev/null)" ] || [ -e "$RECOVER/catalog.db" ]; then
    echo "virno-backup: $RECOVER already has bases, nothing is changed" >&2
    exit 1
  fi
  restic restore latest --host "$HOST" --target "$RECOVER" --verify
  file="$(newest "$RECOVER/backups/_catalog")"
  [ -z "$file" ] || cp "$RECOVER/backups/_catalog/$file" "$RECOVER/catalog.db"
  for dir in "$RECOVER"/backups/*/; do
    id="$(basename "$dir")"
    case "$id" in _*) continue ;; esac
    file="$(newest "$dir")"
    [ -n "$file" ] || continue
    mkdir -p "$RECOVER/bases/$id"
    cp "$dir/$file" "$RECOVER/bases/$id/oblik.db"
    echo "virno-backup: $id is back from $file"
  done
  chown -R "$OWNER" "$RECOVER"
}

case "${1:-}" in
  once) once ;;
  watch)
    trap 'exit 0' TERM INT
    while :; do
      # a new process each time: the script of an updated repository takes effect by itself
      sh "$0" once || true
      sleep "$((EVERY * 60))" &
      wait $! || true
    done
    ;;
  list) need_settings && restic snapshots --host "$HOST" ;;
  check) need_settings && restic check --read-data ;;
  recover) recover ;;
  *)
    sed -n '2,/^set -eu/p' "$0" | sed '$d;s/^# \{0,1\}//' >&2
    exit 2
    ;;
esac
