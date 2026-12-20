#!/usr/bin/env bash
# Read-only diagnostics; no configuration is changed.
set -u
cd "$(dirname "$0")/.."
printf '=== Sessão ===\n'
printf 'XDG_SESSION_TYPE=%s\nXDG_CURRENT_DESKTOP=%s\nWAYLAND_DISPLAY=%s\n' "${XDG_SESSION_TYPE:-}" "${XDG_CURRENT_DESKTOP:-}" "${WAYLAND_DISPLAY:-}"
printf '\n=== Configuração XDG FileChooser ===\n'
/usr/bin/python3 -I crates/rf-linux/src/portal_config.py diagnose || true
printf '\n=== Versão do backend instalado ===\n'
grep -E 'fix[0-9]+: Backend registado' "${XDG_DATA_HOME:-$HOME/.local/share}/rustyfiles/portal_backend.py" || true
printf '\n=== Hash do binário compilado e instalado ===\n'
sha256sum target/fast/rustyfiles 2>/dev/null || true
if [[ -x "$HOME/portix-apps/RustyFiles/RustyFiles.AppImage" ]]; then
    "$HOME/portix-apps/RustyFiles/RustyFiles.AppImage" --rustyfiles-build-info || true
fi
printf '\n=== Estado do portal ===\n'
systemctl --user status xdg-desktop-portal.service --no-pager -l || true
printf '\n=== Mensagens do portal ===\n'
journalctl --user -b --no-pager -n 3000 | grep -Ei 'rustyfiles.filechooser|portal.desktop.rustyfiles|\[Picker\]|xdg-desktop-portal.*(filechooser|rustyfiles|error|failed)' | tail -80 || true
printf '\n=== Instrução para confirmar o encaminhamento ===\n'
printf '%s\n' 'Num outro terminal, abre uma janela de selecção numa aplicação:' 'dbus-monitor --session "type=method_call,interface=org.freedesktop.portal.FileChooser" "type=method_call,interface=org.freedesktop.impl.portal.FileChooser"'
