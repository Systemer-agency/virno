#!/usr/bin/env bash
# Room on the disk of a hosted runner: the build and the tests of the server make many binaries, and
# the free part of the disk is not enough for them and the restored cache.
# Removes the preinstalled tools this repository does not use.
set -euo pipefail
df -h / | tail -1
sudo rm -rf /usr/local/lib/android /usr/share/dotnet /opt/ghc /usr/local/.ghcup /usr/share/swift
df -h / | tail -1
