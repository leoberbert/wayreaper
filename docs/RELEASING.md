# Releasing

A release is a tag. The `Release` workflow does the rest.

1. In `Cargo.toml`, set the new `version`. Run `cargo build` so `Cargo.lock` follows.
2. In `packaging/flatpak/io.github.leoberbert.wayreaper.metainfo.xml`, replace the `<release>` line with the new version and date (drop `type="development"`). If `Cargo.lock` changed, run `scripts/flatpak-sources.sh`.
3. In `CHANGELOG.md`, rename `## Unreleased` to `## X.Y.Z` (the heading must start with the version, e.g. `## 0.2.0 - 2027-01-15`) and add a fresh `## Unreleased` above it.
4. Commit, push to `main`, and wait for CI to pass.
5. Tag and push:

   ```bash
   git tag -a vX.Y.Z -m "WayReaper X.Y.Z"
   git push origin vX.Y.Z
   ```

The workflow then:

- refuses to continue if the tag differs from the `Cargo.toml` version, or if the changelog or the Flatpak metainfo has no entry for it;
- runs `fmt`, `clippy` and the tests;
- builds `x86_64` and `aarch64` tarballs with `scripts/package.sh` on Ubuntu 22.04 runners (oldest glibc available there) and checks that the packed binary runs and that its checksum matches;
- builds the Flatpak bundle (`wayreaper-X.Y.Z.flatpak`) from `packaging/flatpak`, see [FLATPAK.md](FLATPAK.md);
- publishes a GitHub release with the tarballs, the Flatpak bundle, their `.sha256` files and the changelog section as notes. A tag with a hyphen (`v0.2.0-rc.1`) is published as a pre-release.

After the release is published, the `Publish AUR` workflow (`.github/workflows/aur.yml`) sets `pkgver` and the source checksum in `packaging/arch/PKGBUILD`, builds the package in an `archlinux:base-devel` container with its tests, generates `.SRCINFO` and pushes both to `ssh://aur@aur.archlinux.org/wayreaper.git`. The first push creates the package. It needs the repository secret `AUR_SSH_KEY`, a private key whose public half is in the maintainer's AUR account. Pre-releases (`-rc`) are not sent to the AUR. To re-publish an existing tag, run the workflow by hand and give the tag.

Nothing is published without a tag. **Actions, Run workflow** on a branch builds the same artifacts and uploads them to the run, which is the way to check the pipeline before tagging.

Run `scripts/package.sh` locally to see exactly what CI will pack. The archive is reproducible: the same commit gives the same SHA-256.

Not covered yet: signing, build provenance attestations, and distribution packages other than the AUR (COPR, DEB/RPM).
