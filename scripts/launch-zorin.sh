#!/usr/bin/env bash
set -euo pipefail
# Installed / AppImage launcher; also used by the source-tree run modes.
here=$(CDPATH='' cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
if [[ -x "$here/rustyfiles" ]]; then
    exe="$here/rustyfiles"
else
    exe="$here/../target/fast/rustyfiles"
fi
# Preserve the real launcher for future desktop entries. AppImage itself
# supplies APPIMAGE; never point the desktop integration at its mounted script.
if [[ -n ${APPIMAGE:-} ]]; then
    export RUSTYFILES_LAUNCH_PATH="$APPIMAGE"
else
    export RUSTYFILES_LAUNCH_PATH="$here/$(basename -- "${BASH_SOURCE[0]}")"
fi
case "${1:-}" in
    --rustyfiles-build-info)
        sha256sum "$exe"
        exit 0;;
    --rustyfiles-quit)
        # User-requested graceful exit via the existing main-instance protocol.
        python3 - <<'PYCODE'
import os, socket, tempfile
path = os.path.join(os.environ.get("XDG_RUNTIME_DIR") or tempfile.gettempdir(),
                    f"rustyfiles-{os.getuid()}.sock")
with socket.socket(socket.AF_UNIX, socket.SOCK_STREAM) as s:
    s.settimeout(5)
    try:
        s.connect(path)
    except (FileNotFoundError, ConnectionRefusedError):
        print("Nenhuma instância principal a responder.")
    else:
        s.sendall(b"\x01quit\n")
        if s.recv(32).strip() != b"ok":
            raise SystemExit("O pedido de saída não foi confirmado.")
        print("Saída solicitada. Aguarda a conclusão das transferências e o encerramento.")
PYCODE
        exit 0;;
    --rustyfiles-test)
        shift
        if [[ -n ${RUSTYFILES_TEST_ROOT:-} ]]; then
            mkdir -p "$RUSTYFILES_TEST_ROOT"
            sample=$(mktemp -d "$RUSTYFILES_TEST_ROOT/zorin-teste.XXXXXXXX")
        else
            sample=$(mktemp -d "${TMPDIR:-/tmp}/rustyfiles-zorin-teste.XXXXXXXX")
        fi
        mkdir -p "$sample"/{config,ficheiros/{Origem,Destino},dados}
        printf 'RustyFiles\n' > "$sample/ficheiros/Origem/Olá mundo.txt"
        printf 'Outro conteúdo\n' > "$sample/ficheiros/Destino/Olá mundo.txt"
        export RUSTYFILES_CONFIG_DIR="$sample/config" RUSTYFILES_MULTI_INSTANCE=1 XDG_DATA_HOME="$sample/dados" RUST_BACKTRACE=1
        echo "Pasta de teste em $sample"
        if [[ $# -eq 0 ]]; then set -- "$sample/ficheiros"; fi;;
esac
printf '[Launch] fix21 pid=%s session=%s config=%s multi=%s\n' "$$" "${XDG_SESSION_TYPE:-?}" "${RUSTYFILES_CONFIG_DIR:-normal}" "${RUSTYFILES_MULTI_INSTANCE:-0}" >&2
sha256sum "$exe" >&2
exec "$exe" "$@"
