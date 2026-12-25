#!/usr/bin/env bash
# Compile the Android Java sources and convert bytecode to DEX for API 29+.
set -euo pipefail
cd "$(dirname "$0")"

sdk="${ANDROID_HOME:-${ANDROID_SDK_ROOT:-}}"
if [ -z "${ANDROID_JAR:-}" ]; then
  if [ -n "$sdk" ]; then
    ANDROID_JAR="$(ls -d "$sdk"/platforms/android-*/android.jar 2>/dev/null | sort -V | tail -n 1 || true)"
    [ -n "$ANDROID_JAR" ] || { echo "Error: no platforms/android-*/android.jar found under $sdk." >&2; exit 1; }
  else
    echo "Error: set ANDROID_JAR or ANDROID_HOME before running java.sh." >&2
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

mkdir -p build/classes build/dex
javac -source 11 -target 11 -classpath "$ANDROID_JAR" -d build/classes java/*.java
classes=()
while IFS= read -r -d '' f; do
  classes+=("$f")
done < <(find build/classes -name '*.class' -print0)
d8 --lib "$ANDROID_JAR" --min-api 29 --output build/dex "${classes[@]}"
