#!/usr/bin/env bash
# The promise of `cargo xtask modules new --tier ledger` (engine/docs/modules.md): what it makes
# builds and passes `make module-check` as it is, and nothing it declares clashes by name with the
# template or with another module made the same way.
#
# One account is kept by the register of one module, and a copy still keeps the account of the
# template: a build with two of them is refused, rightly. So the check does what an author does
# before the next module — the first one gives the account up — and the open edition builds with
# both; at the end the second gives it up too, and the edition builds with both and the template
# (engine/crates/server/tests/module_closure.rs).
#
#   make module-new-check
#
# The copy lies in a temporary folder (TMPDIR), the build in <target>/module-new-check, kept.
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
cargo="${CARGO:-cargo}"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$root/target}/module-new-check"
copy="$(mktemp -d)"
trap 'rm -rf "$copy"' EXIT

tar -C "$root" --exclude=./.git --exclude=./target --exclude=./engine/app/build \
  --exclude=.dart_tool -cf - . | tar -C "$copy" -xf -
cd "$copy"

# the register of the module without its mirror of the account
give_up_the_account() {
  local file="modules/$1/backend/src/registers/mod.rs"
  grep -q '^        \.mirror(.*);$' "$file"
  sed -i.bak 's/^        \.mirror(.*);$/        ;/' "$file"
  rm "$file.bak"
}

"$cargo" xtask modules new cost_centers --tier ledger --name "Центри витрат"
make module-check M=cost_centers
give_up_the_account cost_centers
"$cargo" xtask modules new gift_cards --tier ledger --name "Подарункові сертифікати"
make module-check M=gift_cards
give_up_the_account gift_cards
"$cargo" test --locked --manifest-path engine/crates/server/Cargo.toml --test module_closure \
  --no-fail-fast -- --nocapture 2>&1 | tee closure.log
if grep -q "is left out" closure.log; then
  echo "module-new-check: the build with the template was not checked" >&2
  exit 1
fi
echo "==> two modules made by \`modules new\` build beside the template"
