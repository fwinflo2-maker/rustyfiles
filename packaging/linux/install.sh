#!/bin/sh
# Installs rustyfiles from an extracted .tar.zst archive for the current user (or into PREFIX).
# Usage: ./install.sh
#        sudo PREFIX=/usr/local ./install.sh
set -eu
umask 022

here=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
prefix=${PREFIX:-$HOME/.local}
bindir="$prefix/bin"
applications="$prefix/share/applications"
icons="$prefix/share/icons/hicolor"
doc="$prefix/share/doc/rustyfiles"

install -d "$bindir" "$applications" "$icons/256x256/apps" "$icons/scalable/apps" "$doc"
install -m 755 "$here/usr/bin/rustyfiles" "$bindir/rustyfiles"
escaped=$(printf '%s' "$bindir/rustyfiles" | sed 's/[\\&|]/\\&/g')
sed "s|^Exec=.*|Exec=\"$escaped\" %U|" "$here/usr/share/applications/rustyfiles.desktop" > "$applications/rustyfiles.desktop"
install -m 644 "$here/usr/share/icons/hicolor/256x256/apps/rustyfiles.png" "$icons/256x256/apps/rustyfiles.png"
install -m 644 "$here/usr/share/icons/hicolor/scalable/apps/rustyfiles.svg" "$icons/scalable/apps/rustyfiles.svg"
install -m 644 "$here/usr/share/doc/rustyfiles/copyright" "$doc/copyright"
echo "rustyfiles installed: $bindir/rustyfiles"
