#!/usr/bin/env bash
# cargo-deny for the CI jobs (.github/workflows/ci.yml): the release archive of CARGO_DENY_VERSION
# from https://github.com/EmbarkStudios/cargo-deny/releases, checked against CARGO_DENY_SHA256
# before it is unpacked, into ~/.local/bin. Only actions of GitHub itself run here, so no
# third-party action.
set -euo pipefail
: "${CARGO_DENY_VERSION:?}" "${CARGO_DENY_SHA256:?}" "${GITHUB_PATH:?}"
name="cargo-deny-$CARGO_DENY_VERSION-x86_64-unknown-linux-musl"
dir="${RUNNER_TEMP:-$HOME}"
curl -fsSL -o "$dir/$name.tar.gz" \
  "https://github.com/EmbarkStudios/cargo-deny/releases/download/$CARGO_DENY_VERSION/$name.tar.gz"
echo "$CARGO_DENY_SHA256  $dir/$name.tar.gz" | sha256sum -c -
tar -xzf "$dir/$name.tar.gz" -C "$dir"
mkdir -p "$HOME/.local/bin"
install -m 755 "$dir/$name/cargo-deny" "$HOME/.local/bin/cargo-deny"
echo "$HOME/.local/bin" >> "$GITHUB_PATH"
"$HOME/.local/bin/cargo-deny" --version
