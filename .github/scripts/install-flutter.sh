#!/usr/bin/env bash
# Flutter for the CI jobs (.github/workflows/ci.yml): the stable archive of FLUTTER_VERSION,
# checked against FLUTTER_SHA256 before it is unpacked, into ~/flutter-sdk (the jobs cache that
# folder, so a cached SDK is used as it is). Only actions of GitHub itself run here, so no
# third-party setup action: the archive comes from the official storage of the Flutter releases
# (https://docs.flutter.dev/install/archive).
set -euo pipefail
: "${FLUTTER_VERSION:?}" "${FLUTTER_SHA256:?}" "${GITHUB_PATH:?}"
sdk="$HOME/flutter-sdk/flutter"
mark="$HOME/flutter-sdk/.archive-sha256"  # which archive the cached SDK came from
if [[ ! -x "$sdk/bin/flutter" ]] || [[ "$(cat "$mark" 2>/dev/null)" != "$FLUTTER_SHA256" ]]; then
  archive="${RUNNER_TEMP:-$HOME}/flutter.tar.xz"
  curl -fsSL -o "$archive" \
    "https://storage.googleapis.com/flutter_infra_release/releases/stable/linux/flutter_linux_${FLUTTER_VERSION}-stable.tar.xz"
  echo "$FLUTTER_SHA256  $archive" | sha256sum -c -
  rm -rf "$HOME/flutter-sdk"
  mkdir -p "$HOME/flutter-sdk"
  tar -xJf "$archive" -C "$HOME/flutter-sdk"
  rm -f "$archive"
  echo "$FLUTTER_SHA256" > "$mark"
fi
echo "$sdk/bin" >> "$GITHUB_PATH"
export PATH="$sdk/bin:$PATH"
flutter config --no-analytics >/dev/null
dart --disable-analytics >/dev/null
flutter --version
