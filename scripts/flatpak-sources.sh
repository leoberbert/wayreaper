#!/usr/bin/env bash
# Regenerate packaging/flatpak/cargo-sources.json from Cargo.lock.
#
#   scripts/flatpak-sources.sh
#
# The Flatpak build has no network: every crate is listed there with its checksum. Run this
# whenever Cargo.lock changes. Needs python3 with the venv module and network access.
set -euo pipefail

cd "$(dirname "$0")/.."
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT

curl -fsSL https://raw.githubusercontent.com/flatpak/flatpak-builder-tools/master/cargo/flatpak-cargo-generator.py \
  -o "$tmp/generator.py"
python3 -m venv "$tmp/venv"
"$tmp/venv/bin/pip" install --quiet aiohttp tomlkit PyYAML
"$tmp/venv/bin/python" "$tmp/generator.py" Cargo.lock -o packaging/flatpak/cargo-sources.json
echo "wrote packaging/flatpak/cargo-sources.json"
