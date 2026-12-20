#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"
export CARGO_TARGET_DIR="$PWD/target"
export CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-3}"
action="${1:-run}"
mkdir -p target
exec > >(tee -a target/zorin.log) 2>&1
echo "RustyFiles | $(date -Is) | $action | $(uname -m)"
if [[ "$action" == setup ]]; then
    sudo apt-get update
    sudo apt-get install -y build-essential git curl ca-certificates pkg-config cmake clang libclang-dev libxcb1-dev libxkbcommon-dev libxkbcommon-x11-dev libfreetype-dev libfontconfig1-dev libwayland-dev libvulkan1 libssl-dev libasound2-dev libudev-dev libx11-dev wl-clipboard xclip xdg-utils libglib2.0-bin python3-gi gir1.2-gtk-3.0 zenity
    if ! command -v rustup >/dev/null; then
        echo 'Instala o Rust com rustup em https://rustup.rs e volta a executar setup.'
        exit 1
    fi
    rustup update stable
    exit 0
fi
rustc +stable --version
rustc +stable --version | awk -F'[ .]' '$2>1 || ($2==1 && $3>=98) {ok=1} END{exit !ok}' || { echo 'É necessário Rust 1.98 ou superior. Executa rustup update stable.'; exit 1; }
# ZIP overlays can restore old source mtimes; detect changes by content.
python3 scripts/source-freshness.py
args=(--locked -p rf-app --bins)
case "$action" in
    check) cargo +stable check "${args[@]}";;
    test) cargo +stable test --locked -p rf-linux --test zorin; cargo +stable test --locked -p rf-linux --lib;;
    build|run|run-normal)
        cargo +stable build --profile fast "${args[@]}"
        if [[ "$action" == run ]]; then
            export RUSTYFILES_TEST_ROOT="$PWD/target"
            bash scripts/launch-zorin.sh --rustyfiles-test
        elif [[ "$action" == run-normal ]]; then
            bash scripts/launch-zorin.sh
        fi;;
    *) echo 'Utilização: bash scripts/zorin.sh setup|check|test|build|run|run-normal'; exit 2;;
esac
