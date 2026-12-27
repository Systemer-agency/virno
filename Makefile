# virno Community Edition: build and check this repository on its own.
#
# Needs Rust 1.99 or newer (rustfmt and clippy for `make lint`), Flutter 3.47 (Dart 3.13) and make;
# `make build-desktop` also needs the GTK 3 development packages (Linux). Every cargo call is
# --locked and every `flutter pub get` keeps pubspec.lock as it is: the locks are part of the source.
#
#   make build           ledgerd (release) with the web client embedded: target/release/ledgerd
#   make test            all the tests: Rust, then the Flutter client (format, analyze, tests)
#   make lint            rustfmt, clippy with warnings as errors, the architecture lint, dart format, flutter analyze
#   make check           lint + test: what CI runs (CI also runs `make build`, `make audit`, `make licenses`)
#   make help            every target
#   make module-check M=<code>
#                        one module alone (codes: cargo xtask modules list): its module.toml and the
#                        dependencies of its crate, the build of its crate with what it needs only, its
#                        tests; a ledger module also the build of every module of the edition with the
#                        core and its requirements (engine/crates/server/tests/module_closure.rs)
#
# Variables (override on the command line: `make test FLUTTER_TEST_ARGS=--concurrency=4`):
#   CARGO, FLUTTER, DART   the tools                       (default: from PATH)
#   CARGO_TARGET_DIR       where cargo builds               (default: target/)
#   FLUTTER_TEST           the command of the Flutter tests (default: flutter test)
#   FLUTTER_ANALYZE        the command of the analysis      (default: flutter analyze)
#   FLUTTER_TEST_ARGS      extra arguments of `flutter test`, e.g. --concurrency=4 or test files
#   WEB_BUILD_FLAGS        extra flags of the web build     (default: --wasm, with a JS fallback)
#   SAMPLES_DIR            output of print-samples          (default: print-samples/)

SHELL := bash
.SHELLFLAGS := -eu -o pipefail -c
.DEFAULT_GOAL := help
MAKEFLAGS += --no-print-directory

ROOT := $(patsubst %/,%,$(dir $(abspath $(lastword $(MAKEFILE_LIST)))))

CARGO   ?= cargo
FLUTTER ?= flutter
DART    ?= dart
FLUTTER_TEST    ?= $(FLUTTER) test
FLUTTER_ANALYZE ?= $(FLUTTER) analyze
FLUTTER_TEST_ARGS ?=
WEB_BUILD_FLAGS ?= --wasm
SAMPLES_DIR ?= $(ROOT)/print-samples

APP := $(ROOT)/engine/app
# the client packages of the modules over the books (modules/<code>/client): each a package over
# the client of engine/app, tested on the versions of engine/app/pubspec.lock
MODULE_CLIENTS := $(patsubst %/pubspec.yaml,%,$(wildcard $(ROOT)/modules/*/client/pubspec.yaml))
TARGET := $(or $(CARGO_TARGET_DIR),$(ROOT)/target)
LEDGERD_RELEASE := $(TARGET)/release/ledgerd
LEDGERD_DEBUG := $(TARGET)/debug/ledgerd
# the demo year of print-samples needs a pack of reference data (КВЕД, countries, the tax offices):
# without OBLIK_DATA_PACKS, the test pack of the repository, for this command only
TEST_PACKS := $(if $(OBLIK_DATA_PACKS),,OBLIK_DATA_PACKS="$(ROOT)/engine/crates/engine/testdata" OBLIK_ALLOW_UNSIGNED_PACKS=1)
# the build mark the client shows: the commit of this repository, `source` outside git
BUILD_MARK := $(shell git -C "$(ROOT)" describe --always --dirty 2>/dev/null || echo source)

.PHONY: help build build-demo build-hosted build-web build-desktop smoke test rust-test app-deps app-test app-lint app-unit-test \
	modules-client-test lint rust-lint rust-style arch check audit licenses api-docs print-samples \
	module-check module-new-check site site-check deploy-check

help: ## Every target with its description
	@grep -hE '^[a-zA-Z0-9_-]+:.*## ' $(MAKEFILE_LIST) | \
	  awk 'BEGIN { FS = ":.*## " } { printf "  %-20s %s\n", $$1, $$2 }'

# ---- build ---------------------------------------------------------------------------------------

build: build-web ## ledgerd (release) with the web client embedded: target/release/ledgerd
	$(CARGO) build --locked --release -p edition-community --bin ledgerd
	@"$(LEDGERD_RELEASE)" --version
	@echo "==> $(LEDGERD_RELEASE): run it, the program opens in the browser"

build-demo: ## After make build: virno-demo, the server of the website's try-out (hosting/demo): target/release/virno-demo
	$(CARGO) build --locked --release -p edition-demo --bin virno-demo

build-hosted: ## After make build: virno-hosted and virno-pay, the program and the payment of our server (hosting/billing)
	$(CARGO) build --locked --release -p edition-billing --bin virno-hosted --bin virno-pay

# The web client ledgerd embeds (server/build.rs reads engine/app/build/web): no CDN, so it works
# offline, and the API on the page's own origin. `web-compress` puts a brotli and a gzip copy of
# every file beside it (the release build of xtask: brotli is slow in a debug one); the server sends
# the copies as they are, so a first visit downloads less and waits for no compression.
build-web: app-deps ## The web client for ledgerd into engine/app/build/web
	cd "$(APP)" && $(FLUTTER) build web --release $(WEB_BUILD_FLAGS) --no-web-resources-cdn \
	  --dart-define=OBLIK_EMBEDDED=true --dart-define=OBLIK_BUILD=$(BUILD_MARK)
	$(CARGO) run --locked --release -q -p xtask -- web-compress "$(APP)/build/web"

# The desktop window starts the ledgerd next to its executable (core/local_backend), so the
# release ledgerd of `make build` is copied into the bundle.
build-desktop: build ## Linux desktop client (GTK 3) with ledgerd beside it: engine/app/build/linux/x64/release/bundle
	cd "$(APP)" && $(FLUTTER) build linux --release \
	  --dart-define=OBLIK_DESKTOP=true --dart-define=OBLIK_BUILD=$(BUILD_MARK)
	cp "$(LEDGERD_RELEASE)" "$(APP)/build/linux/x64/release/bundle/"
	@echo "==> $(APP)/build/linux/x64/release/bundle/virno"

# The ledgerd of `make build` on a fresh data folder: the web client is embedded (not the page
# «веб-клієнт не вбудовано»), the help is served, the first password of the administrator of the
# server is set from this computer, a base is created, the server stops on request.
smoke: ## After make build: start ledgerd app on a fresh data folder, check /health, the client, the help, a new base, shutdown
	@[[ -x "$(LEDGERD_RELEASE)" ]] || { echo "no $(LEDGERD_RELEASE): make build first" >&2; exit 2; }
	@dir="$$(mktemp -d)"; out="$$dir/stdout.log"; \
	"$(LEDGERD_RELEASE)" app --data-dir "$$dir/data" --port 0 --no-browser >"$$out" 2>"$$dir/stderr.log" & pid=$$!; \
	trap 'kill $$pid 2>/dev/null || true; rm -rf "$$dir"' EXIT; \
	url=""; for _ in $$(seq 1 300); do \
	  url="$$(sed -n 's/.*"event":"listening","url":"\([^"]*\)".*/\1/p' "$$out")"; [[ -n "$$url" ]] && break; \
	  kill -0 $$pid 2>/dev/null || { cat "$$dir/stderr.log" >&2; echo "ledgerd did not start" >&2; exit 1; }; \
	  sleep 0.1; \
	done; \
	[[ -n "$$url" ]] || { echo "ledgerd did not report its address" >&2; exit 1; }; \
	ltoken="$$(sed -n 's/.*"event":"listening".*"localToken":"\([^"]*\)".*/\1/p' "$$out")"; \
	rpc() { curl -fsS -H 'Content-Type: application/json' -H "X-Oblik-Local-Token: $$ltoken" -d "$$1" "$${url}rpc"; }; \
	curl -fsS "$${url}health" | grep -q '"app":"oblik"'; \
	curl -fsS "$${url}" | grep -q 'flutter_bootstrap.js' || { echo "the web client is not embedded" >&2; exit 1; }; \
	curl -fsS "$${url}help/index.json" | grep -q '"id":"admin"'; \
	rpc '{"jsonrpc":"2.0","id":1,"method":"server.adminPassword.set","params":{"password":"smoke-admin-1"}}' \
	  | grep -q '"result"' || { echo "server.adminPassword.set failed" >&2; exit 1; }; \
	rpc '{"jsonrpc":"2.0","id":2,"method":"infobase.create","params":{"serverPassword":"smoke-admin-1","name":"Smoke","template":"empty","firstUser":{"name":"Smoke","password":"smoke-user-1"}}}' \
	  | grep -q '"result"' || { echo "infobase.create failed" >&2; exit 1; }; \
	rpc '{"jsonrpc":"2.0","id":3,"method":"server.shutdown","params":{"force":true}}' | grep -q '"ok":true'; \
	for _ in $$(seq 1 100); do kill -0 $$pid 2>/dev/null || break; sleep 0.1; done; \
	if kill -0 $$pid 2>/dev/null; then echo "ledgerd did not stop after server.shutdown" >&2; exit 1; fi; \
	echo "==> smoke: OK ($$url)"

# ---- tests ---------------------------------------------------------------------------------------

test: rust-test app-test ## All the tests: Rust, then the Flutter client (format, analyze, tests)

rust-test: ## Rust: build every test binary, then run all the tests without stopping at the first failure
	$(CARGO) test --locked --workspace --no-run
	$(CARGO) test --locked --workspace --no-fail-fast

app-deps: ## flutter pub get of the client, on the versions of pubspec.lock
	cd "$(APP)" && $(FLUTTER) pub get --enforce-lockfile

app-test: app-lint app-unit-test modules-client-test ## Flutter: dart format, flutter analyze, then the tests of the client and of the module clients

app-lint: app-deps ## Flutter: dart format check and flutter analyze of the client
	cd "$(APP)" && $(DART) format --output=none --set-exit-if-changed lib test integration_api
	cd "$(APP)" && $(FLUTTER_ANALYZE) --no-pub

app-unit-test: app-deps ## Flutter: the unit and widget tests of the client (no server needed)
	cd "$(APP)" && $(FLUTTER_TEST) --no-pub $(FLUTTER_TEST_ARGS)

modules-client-test: app-deps ## Flutter: each module client (modules/*/client): format, analyze, tests on engine/app/pubspec.lock
	@for c in $(MODULE_CLIENTS); do \
	  echo "==> $${c#$(ROOT)/}"; \
	  (cd "$$c" && cp "$(APP)/pubspec.lock" pubspec.lock && \
	    $(FLUTTER) pub get >/dev/null && \
	    $(DART) format --output=none --set-exit-if-changed lib test && \
	    $(FLUTTER_ANALYZE) --no-pub && $(FLUTTER_TEST) --no-pub $(FLUTTER_TEST_ARGS)); \
	done

# ---- checks --------------------------------------------------------------------------------------

lint: rust-lint app-lint ## rustfmt, clippy, the architecture lint (cargo xtask check-deps), dart format, flutter analyze

rust-lint: rust-style arch ## Rust: cargo fmt --check, clippy with warnings as errors, the architecture lint

rust-style: ## Rust: cargo fmt --check and clippy with warnings as errors
	$(CARGO) fmt --all --check
	$(CARGO) clippy --locked --workspace --all-targets -- -D warnings

# engine/xtask: the boundaries of the modules and the layers, the ratchet lists of engine/xtask/allow
# (only shorter), the edition (the program knows no other edition); about ten minutes on one core
# `cargo xtask` asks `cargo tree --offline`: a machine with an empty cargo cache gets every dependency first
arch: ## The architecture lint: cargo xtask check-deps (engine/xtask/README.md)
	$(CARGO) fetch --locked
	$(CARGO) xtask check-deps

check: lint test ## lint + test: the checks of the code (CI also runs build, smoke, audit, licenses)

# cargo-deny (https://github.com/EmbarkStudios/cargo-deny) and reuse (https://reuse.software) are
# not part of the toolchain: install them first (`cargo install --locked cargo-deny`,
# `pipx install reuse`). The policy of both cargo-deny checks is deny.toml.
CARGO_DENY = @command -v cargo-deny >/dev/null || { echo "cargo-deny not found: cargo install --locked cargo-deny" >&2; exit 2; }

audit: ## Known vulnerabilities: no Rust dependency with a RustSec advisory, yanked or unmaintained (cargo deny, deny.toml)
	$(CARGO_DENY)
	$(CARGO) deny --locked check advisories

licenses: ## Licenses: every Rust dependency is permissive (cargo deny, deny.toml), every file is tagged (reuse lint)
	$(CARGO_DENY)
	@command -v reuse >/dev/null || { echo "reuse not found: pipx install reuse" >&2; exit 2; }
	$(CARGO) deny --locked check licenses
	reuse --root "$(ROOT)" lint

# ---- generated documents -------------------------------------------------------------------------

site: ## The pages of the website virno.com.ua: site/src into site/public (site/README.md)
	python3 site/build.py

site-check: ## The website: its own tests, every link leads somewhere, site/public is built from site/src
	python3 -B site/test_build.py
	python3 -B site/build.py --check

deploy-check: ## The scripts of the server: the copies outside it (deploy/backup), bases for clients, the payment
	python3 -B deploy/backup/test_backup.py
	python3 -B deploy/test_virno_base.py
	python3 -B deploy/test_virno_pay.py

api-docs: ## Regenerate engine/docs/api (the OpenRPC document and the method pages) from the build
	$(CARGO) build --locked -p edition-community --bin ledgerd
	"$(LEDGERD_DEBUG)" api-docs --out "$(ROOT)/engine/docs/api"

print-samples: ## PDF samples of every print form on the demo year into SAMPLES_DIR
	$(CARGO) build --locked -p edition-community --bin ledgerd
	@mkdir -p "$(SAMPLES_DIR)"
	$(TEST_PACKS) "$(LEDGERD_DEBUG)" print-samples --out "$(SAMPLES_DIR)"

# ---- one module --------------------------------------------------------------------------------

module-check: ## One module alone: make module-check M=<code> (codes: cargo xtask modules list)
	@test -n "$(M)" || { echo "make module-check M=<code> (cargo xtask modules list)" >&2; exit 2; }
	$(CARGO) --locked xtask modules check $(M)
	@set -e; \
	located=$$($(CARGO) --locked xtask modules locate $(M)); \
	tier=$$(printf '%s\n' "$$located" | cut -f1); \
	crate=$$(printf '%s\n' "$$located" | cut -f2); \
	echo "==> $(M) ($$tier): $$crate"; \
	$(CARGO) check --locked --manifest-path "$$crate/Cargo.toml" --all-targets; \
	$(CARGO) test --locked --manifest-path "$$crate/Cargo.toml" --no-fail-fast; \
	if [ "$$tier" = ledger ]; then \
	  $(CARGO) test --locked --manifest-path "$(ROOT)/engine/crates/server/Cargo.toml" --test module_closure --no-fail-fast; \
	fi

module-new-check: ## The promise of `cargo xtask modules new`: two ledger modules made in a copy of the tree pass module-check beside the template
	CARGO="$(CARGO)" CARGO_TARGET_DIR="$(TARGET)" "$(ROOT)/engine/xtask/module-new-check.sh"
