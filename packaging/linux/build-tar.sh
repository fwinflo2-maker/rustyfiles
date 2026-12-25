#!/usr/bin/env bash
# Builds a portable .tar.zst archive of rustyfiles from this tree, for the machine it runs on (x86_64 or aarch64).
# Usage: packaging/linux/build-tar.sh
# Output: target/linux-tar/rustyfiles-<version>-<x86_64|aarch64>.tar.zst
set -euo pipefail

ROOT="$(cd "$(dirname "$(readlink -f "$0")")/../.." && pwd)"
cd "$ROOT"

VER="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n1)"
MACHINE="$(uname -m)"

cargo build --release --locked -p rf-app --bin rustyfiles

OUT_DIR="$ROOT/target/linux-tar"
STAGE_NAME="rustyfiles-${VER}-${MACHINE}"
STAGE="$OUT_DIR/$STAGE_NAME"
rm -rf "$STAGE"
mkdir -p "$STAGE/usr/bin" \
         "$STAGE/usr/share/applications" \
         "$STAGE/usr/share/icons/hicolor/256x256/apps" \
         "$STAGE/usr/share/icons/hicolor/scalable/apps" \
         "$STAGE/usr/share/doc/rustyfiles"

install -m 755 target/release/rustyfiles "$STAGE/usr/bin/rustyfiles"
install -m 644 packaging/linux/rustyfiles.desktop "$STAGE/usr/share/applications/rustyfiles.desktop"
install -m 644 crates/rf-app/assets/rustyfiles.png "$STAGE/usr/share/icons/hicolor/256x256/apps/rustyfiles.png"
install -m 644 crates/rf-app/assets/rustyfiles.svg "$STAGE/usr/share/icons/hicolor/scalable/apps/rustyfiles.svg"
install -m 644 packaging/linux/copyright "$STAGE/usr/share/doc/rustyfiles/copyright"
install -m 755 packaging/linux/install.sh "$STAGE/install.sh"
cat > "$STAGE/README" <<EOF
rustyfiles ${VER} (${MACHINE})

Run without installing:
  ./usr/bin/rustyfiles

Install for the current user (~/.local):
  ./install.sh

Install for all users:
  sudo PREFIX=/usr/local ./install.sh
EOF

tar --zstd -cf "$OUT_DIR/${STAGE_NAME}.tar.zst" -C "$OUT_DIR" "$STAGE_NAME"
echo "Built $OUT_DIR/${STAGE_NAME}.tar.zst"
