#!/usr/bin/env bash
# Package, align (16 KB for native libs), sign with the local debug key, and verify the APK.
set -euo pipefail
cd "$(dirname "$0")"

sdk="${ANDROID_HOME:-${ANDROID_SDK_ROOT:-}}"
if [ -z "${ANDROID_JAR:-}" ]; then
  if [ -n "$sdk" ]; then
    ANDROID_JAR="$(ls -d "$sdk"/platforms/android-*/android.jar 2>/dev/null | sort -V | tail -n 1 || true)"
    [ -n "$ANDROID_JAR" ] || { echo "Error: no platforms/android-*/android.jar found under $sdk." >&2; exit 1; }
  else
    echo "Error: set ANDROID_JAR or ANDROID_HOME before running apk.sh." >&2
    exit 1
  fi
elif [ ! -f "$ANDROID_JAR" ]; then
  echo "Error: ANDROID_JAR does not exist: $ANDROID_JAR" >&2
  exit 1
fi

if [ -n "$sdk" ] && [ -d "$sdk/build-tools" ]; then
  bt="$(ls -d "$sdk"/build-tools/* 2>/dev/null | sort -V | tail -n 1 || true)"
  [ -n "$bt" ] && export PATH="$PATH:$bt"
fi

mkdir -p build/assets
if [ ! -e build/debug.p12 ] || [ ! -e build/debug.pass ]; then
  (
    umask 077
    rm -f build/debug.p12 build/debug.pass
    python3 -c 'import secrets; print(secrets.token_hex(25))' >build/debug.pass
    keytool -genkeypair -keystore build/debug.p12 -storepass:file build/debug.pass \
      -alias debug -keyalg RSA -keysize 3072 -validity 10000 -dname "CN=Android Debug"
  )
fi

cp NOTICE build/assets/NOTICE
aapt2 compile --dir res -o build/res.zip
aapt2 link -o build/base.apk -I "$ANDROID_JAR" --manifest AndroidManifest.xml \
  -A build/assets --min-sdk-version 29 --target-sdk-version 35 build/res.zip
python3 paquete.py

apk="build/rustyfiles-android.apk"
apksigner sign --ks build/debug.p12 --ks-pass file:build/debug.pass \
  --v2-signing-enabled true --v4-signing-enabled false --out "$apk" build/app.apk
apksigner verify --verbose "$apk"
python3 paquete.py "$apk"
aapt2 dump badging "$apk" | grep -E 'package:|minSdkVersion|targetSdk|uses-permission|native-code|launchable'
