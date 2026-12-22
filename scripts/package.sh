#!/usr/bin/env bash
# Build the release tarball for this machine's architecture.
#
#   scripts/package.sh [output-dir]      (default: dist)
#
# Writes <output-dir>/wayreaper-<version>-<arch>-linux.tar.gz and its .sha256. The release
# workflow runs exactly this on each architecture, so a local run shows what CI will ship.
set -euo pipefail

cd "$(dirname "$0")/.."
out=${1:-dist}

version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n 1)
[ -n "$version" ] || { echo "cannot read the version from Cargo.toml" >&2; exit 1; }
arch=$(uname -m)
name="wayreaper-$version-$arch-linux"

cargo build --release --locked

rm -rf "${out:?}/$name" "$out/$name.tar.gz" "$out/$name.tar.gz.sha256"
mkdir -p "$out/$name/docs"
install -m755 target/release/wayreaper "$out/$name/wayreaper"
install -m644 LICENSE README.md CHANGELOG.md "$out/$name/"
install -m644 docs/INSTALL.md docs/GNOME.md docs/COMPATIBILITY.md docs/SECURITY.md "$out/$name/docs/"
cp -r integrations "$out/$name/integrations"
mkdir -p "$out/$name/share"
cp -r assets/icons "$out/$name/share/icons"
install -Dm644 packaging/wayreaper.desktop -t "$out/$name/share/applications"

# Same input, same archive: sorted names, fixed owner, and the commit time as mtime.
epoch=${SOURCE_DATE_EPOCH:-$(git log -1 --format=%ct 2>/dev/null || echo 0)}
tar --sort=name --owner=0 --group=0 --numeric-owner --mtime="@$epoch" \
  -C "$out" -czf "$out/$name.tar.gz" "$name"
rm -rf "${out:?}/$name"

(cd "$out" && sha256sum "$name.tar.gz" >"$name.tar.gz.sha256")
echo "$out/$name.tar.gz"
