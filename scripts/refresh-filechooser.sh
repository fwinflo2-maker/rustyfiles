#!/usr/bin/env bash
# Refresh the enabled FileChooser registration to the installed AppImage.
# Does not restart the desktop portal or alter any other portal preference.
set -euo pipefail
cd "$(dirname "$0")/.."
launcher="${1:-$HOME/portix-apps/RustyFiles/RustyFiles.AppImage}"
[[ -x "$launcher" ]] || { echo "AppImage não encontrado: $launcher" >&2; exit 1; }
launcher="$(realpath "$launcher")"
backend="${XDG_DATA_HOME:-$HOME/.local/share}/rustyfiles/portal_backend.py"
mkdir -p "$(dirname "$backend")"
tmp="$(mktemp "$(dirname "$backend")/.portal-backend.XXXXXX")"
trap 'rm -f -- "$tmp"' EXIT
install -m644 crates/rf-linux/src/portal_backend.py "$tmp"
mv -f -- "$tmp" "$backend"
unset APPIMAGE APPDIR LD_LIBRARY_PATH PYTHONHOME PYTHONPATH GIO_EXTRA_MODULES
/usr/bin/python3 -I crates/rf-linux/src/portal_config.py enable "$launcher" "$backend"
echo "Backend fix21 actualizado. Termina a sessão e volta a entrar."
