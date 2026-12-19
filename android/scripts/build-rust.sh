#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ANDROID_DIR="$(cd "$SCRIPT_DIR/.." && pwd)"
ROOT="$(cd "$ANDROID_DIR/.." && pwd)"
MANIFEST="$ROOT/crates/rf-android/Cargo.toml"
JNI_BASE="$ANDROID_DIR/app/src/main/jniLibs"
GEN_DIR="$ANDROID_DIR/app/src/main/java"

if [ -n "${ANDROID_NDK_HOME:-}" ]; then
    NDK_ROOT="$ANDROID_NDK_HOME"
elif [ -n "${ANDROID_NDK_LATEST_HOME:-}" ]; then
    NDK_ROOT="$ANDROID_NDK_LATEST_HOME"
else
    ANDROID_HOME="${ANDROID_HOME:-$HOME/Android/Sdk}"
    if [ -d "$ANDROID_HOME/ndk" ]; then
        NDK_ROOT="$(ls -1d "$ANDROID_HOME/ndk/"* | sort -V | tail -n 1)"
    else
        echo "Android NDK not found. Set ANDROID_NDK_HOME or ANDROID_HOME." >&2
        exit 1
    fi
fi

HOST_OS="$(uname -s)"
case "$HOST_OS" in
    Linux*)  HOST_TAG="linux-x86_64" ;;
    Darwin*)
        if [ -d "$NDK_ROOT/toolchains/llvm/prebuilt/darwin-arm64" ]; then
            HOST_TAG="darwin-arm64"
        else
            HOST_TAG="darwin-x86_64"
        fi
        ;;
    *)
        echo "Unsupported host OS: $HOST_OS" >&2
        exit 1
        ;;
esac

NDK_BIN="$NDK_ROOT/toolchains/llvm/prebuilt/$HOST_TAG/bin"

export CC_aarch64_linux_android="$NDK_BIN/aarch64-linux-android24-clang"
export AR_aarch64_linux_android="$NDK_BIN/llvm-ar"
export CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER="$NDK_BIN/aarch64-linux-android24-clang"

export CC_armv7_linux_androideabi="$NDK_BIN/armv7a-linux-androideabi24-clang"
export AR_armv7_linux_androideabi="$NDK_BIN/llvm-ar"
export CARGO_TARGET_ARMV7_LINUX_ANDROIDEABI_LINKER="$NDK_BIN/armv7a-linux-androideabi24-clang"

export CC_x86_64_linux_android="$NDK_BIN/x86_64-linux-android24-clang"
export AR_x86_64_linux_android="$NDK_BIN/llvm-ar"
export CARGO_TARGET_X86_64_LINUX_ANDROID_LINKER="$NDK_BIN/x86_64-linux-android24-clang"

build_abi() {
    local target="$1"
    local abi="$2"
    echo "Building rf-android for $target ($abi)..."
    cargo build --manifest-path "$MANIFEST" --release --target "$target"
    mkdir -p "$JNI_BASE/$abi"
    cp "$ROOT/crates/rf-android/target/$target/release/librf_android.so" "$JNI_BASE/$abi/librf_android.so"
}

build_abi aarch64-linux-android arm64-v8a
build_abi armv7-linux-androideabi armeabi-v7a
build_abi x86_64-linux-android x86_64

echo "Generating Kotlin UniFFI bindings..."
(
    cd "$ROOT/crates/rf-android"
    cargo run --bin uniffi-bindgen -- \
        generate --no-format --library "$JNI_BASE/arm64-v8a/librf_android.so" \
        --language kotlin --out-dir "$GEN_DIR"
)

echo "Done!"
