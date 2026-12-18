#!/usr/bin/env bash
# Builds the Flatpak of rustyfiles from this tree and installs it for the current user.
# Needs flatpak, flatpak-builder and python3 with aiohttp and tomlkit (Fedora: python3-aiohttp python3-tomlkit).
# Usage: packaging/flatpak/build.sh [more flatpak-builder options]
# Then: flatpak run com.rustyfiles.linux
set -euo pipefail

HERE="$(cd "$(dirname "$(readlink -f "$0")")" && pwd)"
ROOT="$(cd "$HERE/../.." && pwd)"
OUT="$ROOT/target/flatpak"
mkdir -p "$OUT"

# flatpak-cargo-generator turns Cargo.lock into sources flatpak-builder downloads before the build (the gpui git crates
# included). Pinned to one commit of flatpak-builder-tools, so the same script runs every time.
GEN_REV=9d86d336a39b9af38b86f114b6ce5820fe260f91
GEN="$OUT/flatpak-cargo-generator.py"
if [ ! -f "$GEN" ]; then
  curl -fsSL -o "$GEN" "https://raw.githubusercontent.com/flatpak/flatpak-builder-tools/$GEN_REV/cargo/flatpak-cargo-generator.py"
fi
python3 "$GEN" "$ROOT/Cargo.lock" -o "$HERE/cargo-sources.json"

flatpak remote-add --user --if-not-exists flathub https://dl.flathub.org/repo/flathub.flatpakrepo
flatpak-builder --user --install --install-deps-from=flathub --force-clean \
  --state-dir="$OUT/state" "$@" "$OUT/build" "$HERE/com.rustyfiles.linux.yml"
