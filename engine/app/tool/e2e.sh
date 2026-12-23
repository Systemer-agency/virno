#!/usr/bin/env bash
# End-to-end smoke of the client on a real build against a live ledgerd:
# `integration_test/` with the harnesses of
# the widget tests.
#
#   tool/e2e.sh linux [flutter test args…]   Linux desktop build
#   tool/e2e.sh web   [flutter drive args…]  Chrome through chromedriver
#
# Starts `ledgerd app` on a free port with a fresh data directory, creates
# the demo base «demo_trade» (as «Бази → Нова база» does), runs the tests
# with LEDGER_URL pointing at it and stops the server.
#
# Environment:
#   E2E_LEDGERD      ledgerd binary to use (default: built with cargo into
#                    CARGO_TARGET_DIR, as tool/api_integration.sh does)
#   CARGO_TARGET_DIR cargo target directory (default: target/e2e of the workspace)
#   E2E_DIR          where the data directories and the server log go
#                    (default: $HOME/tmp/oblik-e2e; /tmp is avoided because
#                    it is often tmpfs). Every run takes a new subdirectory.
#   E2E_DEMO_YEAR    demo year (default: the last finished year)
#   E2E_HEADED=1     linux: show the window instead of a virtual display
#                    (xvfb-run, when installed)
#   CHROMEDRIVER     web: chromedriver binary (default: from PATH); it must
#                    match the installed Chrome
#   LEDGER_KEEP=1    keep the server running after the tests
set -euo pipefail

mode="${1:-}"
case "$mode" in
  linux | web) shift ;;
  *)
    echo "usage: $0 linux|web [args…]" >&2
    exit 2
    ;;
esac

app_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
ce_dir="$(cd "$app_dir/../.." && pwd)"
root="${E2E_DIR:-$HOME/tmp/oblik-e2e}"
mkdir -p "$root"
export TMPDIR="$root"
run_dir="$(mktemp -d "$root/run.XXXXXX")"
year="${E2E_DEMO_YEAR:-$(($(date +%Y) - 1))}"

if [[ "$mode" == "web" ]]; then
  chromedriver="${CHROMEDRIVER:-$(command -v chromedriver || true)}"
  if [[ -z "$chromedriver" ]]; then
    cat >&2 <<'EOF'
chromedriver не знайдено. Веб-варіант потребує chromedriver тієї самої
версії, що й Chrome: https://googlechromelabs.github.io/chrome-for-testing/
(розпакуйте й покладіть у PATH або вкажіть CHROMEDRIVER=/шлях/chromedriver).
EOF
    exit 2
  fi
fi

ledgerd="${E2E_LEDGERD:-}"
if [[ -z "$ledgerd" ]]; then
  export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$ce_dir/target/e2e}"
  echo "==> Збирання ledgerd ($CARGO_TARGET_DIR)"
  (cd "$ce_dir" && cargo build --locked --quiet -p edition-community --bin ledgerd)
  ledgerd="$CARGO_TARGET_DIR/debug/ledgerd"
fi

# The pack of reference data the demo base needs: without OBLIK_DATA_PACKS, the test pack of the
# repository (a small selection of codes, signed by a key an ordinary build does not trust).
if [[ -z "${OBLIK_DATA_PACKS:-}" ]]; then
  export OBLIK_DATA_PACKS="$ce_dir/engine/crates/engine/testdata" OBLIK_ALLOW_UNSIGNED_PACKS=1
fi

port="$(python3 -c 'import socket; s = socket.socket(); s.bind(("127.0.0.1", 0)); print(s.getsockname()[1]); s.close()')"
url="http://127.0.0.1:$port"
log="$run_dir/ledgerd.log"
# --allow-local-origins: the web build is served by `flutter drive` from
# its own port.
# the password of the administrator of the server, as a container gives it;
# the client signs in as the creator of the base with its password (a login always takes one)
server_password="e2e-admin-password"
e2e_password="e2e-password"
OBLIK_SERVER_ADMIN_PASSWORD="$server_password" \
  "$ledgerd" app --data-dir "$run_dir/data" --port "$port" --no-browser \
  --allow-local-origins >"$log" 2>&1 &
server_pid=$!
driver_pid=""
stop() {
  if [[ -n "$driver_pid" ]]; then
    kill "$driver_pid" 2>/dev/null || true
    wait "$driver_pid" 2>/dev/null || true
  fi
  if [[ "${LEDGER_KEEP:-0}" == "1" ]]; then
    echo "==> Сервер працює далі: $url (PID $server_pid)"
  else
    kill "$server_pid" 2>/dev/null || true
    wait "$server_pid" 2>/dev/null || true
  fi
}
trap stop EXIT

for _ in $(seq 1 100); do
  if curl -fsS "$url/health" >/dev/null 2>&1; then break; fi
  if ! kill -0 "$server_pid" 2>/dev/null; then
    echo "ledgerd не запустився, журнал: $log" >&2
    exit 1
  fi
  sleep 0.1
done
curl -fsS "$url/health" >/dev/null || {
  echo "ledgerd не відповідає на $url/health" >&2
  exit 1
}

echo "==> Демо-база demo_trade за $year рік ($run_dir/data)"
created="$(curl -fsS -X POST "$url/rpc" -H 'content-type: application/json' \
  -d "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"infobase.create\",\"params\":{\"name\":\"Демо e2e\",\"template\":\"demo_trade\",\"year\":$year,\"serverPassword\":\"$server_password\",\"firstUser\":{\"name\":\"Тестувальник\",\"password\":\"$e2e_password\"}}}")"
if [[ "$created" != *'"result"'* ]]; then
  echo "Не вдалося створити демо-базу: $created" >&2
  exit 1
fi
e2e_user_id="$(printf '%s' "$created" | python3 -c 'import json,sys; print(json.load(sys.stdin)["result"]["session"]["user"]["id"])')"
echo "==> ledgerd: $url"

cd "$app_dir"
case "$mode" in
  linux)
    runner=()
    if [[ "${E2E_HEADED:-0}" != "1" ]] && command -v xvfb-run >/dev/null; then
      runner=(xvfb-run -a)
    fi
    "${runner[@]}" flutter test integration_test -d linux \
      --dart-define=LEDGER_URL="$url" --dart-define=E2E_USER_ID="$e2e_user_id" \
      --dart-define=E2E_PASSWORD="$e2e_password" "$@"
    ;;
  web)
    # The Chrome of the tests inherits the environment of chromedriver: cut off from the session
    # bus of the desktop (no portal, keyring, tray icon or application scope), as every test
    # Chrome of the repository.
    DBUS_SESSION_BUS_ADDRESS=disabled: "$chromedriver" --port=4444 >"$run_dir/chromedriver.log" 2>&1 &
    driver_pid=$!
    sleep 1
    for target in integration_test/*_test.dart; do
      flutter drive --driver=test_driver/integration_test.dart \
        --target="$target" -d web-server --browser-name=chrome \
        --dart-define=LEDGER_URL="$url" --dart-define=E2E_USER_ID="$e2e_user_id" \
        --dart-define=E2E_PASSWORD="$e2e_password" "$@"
    done
    ;;
esac
