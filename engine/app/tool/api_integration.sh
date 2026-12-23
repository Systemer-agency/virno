#!/usr/bin/env bash
# API integration suite of the Flutter client against a real ledgerd.
#
# Builds ledgerd, seeds a fresh demo database (the last finished year), serves it on a free
# local port with the login required and runs `flutter test integration_api` against it: the
# suite logs in with a password, as every tool of the release — the first user of the base with the password of the administrator of
# the server (`OBLIK_SERVER_ADMIN_PASSWORD` of the server, `LEDGER_SERVER_PASSWORD` of the
# suite). Extra arguments go to `flutter test` (e.g. a single file or `--name`).
#
# Environment:
#   CARGO_TARGET_DIR   cargo target directory (default: target/api-integration of the workspace)
#   CARGO_BUILD_JOBS   parallel cargo jobs (default: 3)
#   LEDGER_TEST_DIR    directory for the database and the server log
#                      (default: $HOME/tmp/oblik-api-integration; /tmp is avoided
#                      because it is often tmpfs)
#   LEDGER_DEMO_YEAR   demo year to seed (default: the last finished year; the
#                      current year is seeded only up to its last finished month,
#                      and the suite expects a whole closed year)
#   LEDGER_KEEP=1      keep the server running after the tests
set -euo pipefail

app_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
ce_dir="$(cd "$app_dir/../.." && pwd)"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$ce_dir/target/api-integration}"
export CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-3}"
data_dir="${LEDGER_TEST_DIR:-$HOME/tmp/oblik-api-integration}"
year="${LEDGER_DEMO_YEAR:-$(( $(date +%Y) - 1 ))}"
mkdir -p "$data_dir"
export TMPDIR="$data_dir"

echo "==> Збирання ledgerd ($CARGO_TARGET_DIR)"
(cd "$ce_dir" && cargo build --locked --quiet -p edition-community --bin ledgerd)
ledgerd="$CARGO_TARGET_DIR/debug/ledgerd"

# The pack of reference data the demo base needs: without OBLIK_DATA_PACKS, the test pack of the
# repository (a small selection of codes, signed by a key an ordinary build does not trust).
if [[ -z "${OBLIK_DATA_PACKS:-}" ]]; then
  export OBLIK_DATA_PACKS="$ce_dir/engine/crates/engine/testdata" OBLIK_ALLOW_UNSIGNED_PACKS=1
fi

db="$data_dir/demo.db"
rm -f "$db" "$db-wal" "$db-shm"
echo "==> Демо-база за $year рік: $db"
"$ledgerd" seed-demo --db "$db" --year "$year"

port="$(python3 -c 'import socket; s = socket.socket(); s.bind(("127.0.0.1", 0)); print(s.getsockname()[1]); s.close()')"
url="http://127.0.0.1:$port"
log="$data_dir/ledgerd.log"
# a password of this run only: the base is new every run
server_password="api-$(od -An -N8 -tx1 /dev/urandom | tr -d ' \n')"
OBLIK_SERVER_ADMIN_PASSWORD="$server_password" \
  "$ledgerd" serve --db "$db" --addr "127.0.0.1:$port" --auth required >"$log" 2>&1 &
server_pid=$!
stop_server() {
  if [[ "${LEDGER_KEEP:-0}" == "1" ]]; then
    echo "==> Сервер працює далі: $url (PID $server_pid)"
  else
    kill "$server_pid" 2>/dev/null || true
    wait "$server_pid" 2>/dev/null || true
  fi
}
trap stop_server EXIT

for _ in $(seq 1 100); do
  if curl -fsS "$url/health" >/dev/null 2>&1; then break; fi
  if ! kill -0 "$server_pid" 2>/dev/null; then
    echo "ledgerd не запустився, журнал: $log" >&2
    exit 1
  fi
  sleep 0.1
done
curl -fsS "$url/health" >/dev/null || { echo "ledgerd не відповідає на $url/health" >&2; exit 1; }
echo "==> ledgerd: $url"

cd "$app_dir"
# Files share one database: run them one after another.
LEDGER_URL="$url" LEDGER_SERVER_PASSWORD="$server_password" \
  flutter test integration_api --concurrency=1 "$@"
