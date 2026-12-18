#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ANDROID_DIR="$(cd "$SCRIPT_DIR/.." && pwd)"
VARIANT="${1:-debug}"
export ANDROID_HOME="${ANDROID_HOME:-$HOME/Android/Sdk}"

bash "$SCRIPT_DIR/build-rust.sh"

if [ "$VARIANT" = "release" ]; then
    TASK=":app:assembleRelease"
    APK="$ANDROID_DIR/app/build/outputs/apk/release/app-release-unsigned.apk"
else
    TASK=":app:assembleDebug"
    APK="$ANDROID_DIR/app/build/outputs/apk/debug/app-debug.apk"
fi

echo "Building $VARIANT APK..."
gradle -p "$ANDROID_DIR" "$TASK"

echo "APK ready at: $APK"
