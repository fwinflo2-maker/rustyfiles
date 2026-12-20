#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
uuid=rustyfiles-glass@local
dest="${XDG_DATA_HOME:-$HOME/.local/share}/gnome-shell/extensions/$uuid"
case "${1:-install}" in
install)
    if ! gnome-shell --version | grep -Eq '(^| )46([.]|$)'; then
        echo 'Esta extensão destina-se ao GNOME 46.'; exit 1
    fi
    mkdir -p "$dest"
    install -m 644 extensions/rustyfiles-glass/{extension.js,metadata.json} "$dest/"
    echo "Termina a sessão e volta a entrar para carregar o fix04.";;
enable|status)
    if [[ "$1" == enable ]]; then gnome-extensions enable "$uuid"; sleep 1; fi
    gnome-extensions info "$uuid"
    gdbus call --session --dest org.gnome.Shell --object-path /org/rustyfiles/Glass --method org.rustyfiles.Glass.Status;;
disable) gnome-extensions disable "$uuid";;
remove) gnome-extensions disable "$uuid" || true
    rm -f "$dest/extension.js" "$dest/metadata.json"
    rmdir "$dest" || true;;
*) exit 2;;
esac
