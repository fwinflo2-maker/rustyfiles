#!/usr/bin/env bash
# Builds a single-file Flatpak bundle of rustyfiles from this tree, for the machine it runs on (x86_64 or aarch64).
# Usage: packaging/linux/build-flatpak.sh
# Output: target/linux-flatpak/rustyfiles-<version>-<x86_64|aarch64>.flatpak
# Needs flatpak (build-finish, build-export and build-bundle). The bundle names its runtime; installing it gets
# org.freedesktop.Platform//25.08 from Flathub unless it is already installed.
set -euo pipefail

ROOT="$(cd "$(dirname "$(readlink -f "$0")")/../.." && pwd)"
cd "$ROOT"

VER="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n1)"
ARCH="$(uname -m)"
case "$ARCH" in
  x86_64|aarch64) ;;
  *) echo "No Flatpak bundle is made for $ARCH (only x86_64 and aarch64)" >&2; exit 1 ;;
esac
RUNTIME_BRANCH="25.08"
APP_ID="com.rustyfiles.linux"

cargo build --release --locked -p rf-app --bin rustyfiles

OUT_DIR="$ROOT/target/linux-flatpak"
BUILD="$OUT_DIR/build"
REPO="$OUT_DIR/repo"
BUNDLE="$OUT_DIR/rustyfiles-${VER}-${ARCH}.flatpak"
rm -rf "$BUILD" "$REPO"
mkdir -p "$BUILD/files/bin" \
         "$BUILD/files/share/applications" \
         "$BUILD/files/share/icons/hicolor/256x256/apps" \
         "$BUILD/files/share/icons/hicolor/scalable/apps" \
         "$BUILD/files/share/doc/rustyfiles"

install -m 755 target/release/rustyfiles "$BUILD/files/bin/rustyfiles"
sed -e 's|^Exec=.*|Exec=rustyfiles %U|' -e "s|^Icon=.*|Icon=${APP_ID}|" packaging/linux/rustyfiles.desktop > "$BUILD/files/share/applications/${APP_ID}.desktop"
install -m 644 crates/rf-app/assets/rustyfiles.png "$BUILD/files/share/icons/hicolor/256x256/apps/${APP_ID}.png"
install -m 644 crates/rf-app/assets/rustyfiles.svg "$BUILD/files/share/icons/hicolor/scalable/apps/${APP_ID}.svg"
install -m 644 packaging/linux/copyright "$BUILD/files/share/doc/rustyfiles/copyright"

cat > "$BUILD/metadata" <<EOF
[Application]
name=${APP_ID}
runtime=org.freedesktop.Platform/${ARCH}/${RUNTIME_BRANCH}
sdk=org.freedesktop.Sdk/${ARCH}/${RUNTIME_BRANCH}
command=rustyfiles
EOF

flatpak build-finish \
  --command=rustyfiles \
  --share=network \
  --share=ipc \
  --socket=x11 \
  --socket=wayland \
  --device=dri \
  --filesystem=host \
  "$BUILD"
flatpak build-export --arch="$ARCH" "$REPO" "$BUILD" stable
flatpak build-bundle --arch="$ARCH" \
  --runtime-repo=https://flathub.org/repo/flathub.flatpakrepo \
  "$REPO" "$BUNDLE" "$APP_ID" stable
echo "Built $BUNDLE"
