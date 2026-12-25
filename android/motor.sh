#!/usr/bin/env bash
# Build and test the Rust core and link the arm64-v8a JNI shared library.
set -euo pipefail
cd "$(dirname "$0")"

if [ -z "${CARGO_HOME:-}" ]; then
  if [ -d "${HOME:-}/.cargo" ]; then
    export CARGO_HOME="$HOME/.cargo"
  else
    echo "Error: CARGO_HOME is not set and \$HOME/.cargo was not found." >&2
    exit 1
  fi
fi

host="$(rustc -vV | sed -n 's/^host: //p')"
mkdir -p tmp build/lib/arm64-v8a
so="build/lib/arm64-v8a/libcarpetas.so"

cargo test -p carpetas

if [ "$host" = "aarch64-linux-android" ]; then
  # Native build directly on an arm64 Android host.
  cargo build --release
  static_lib="target/release/libcarpetas.a"
  cc="${CC:-clang}"
  readelf_bin="${READELF:-readelf}"
else
  # Cross-compilation from Linux using the Android NDK toolchain.
  ndk="${ANDROID_NDK_HOME:-${ANDROID_NDK_ROOT:-${NDK_HOME:-}}}"
  if [ -z "$ndk" ]; then
    sdk="${ANDROID_HOME:-${ANDROID_SDK_ROOT:-}}"
    if [ -n "$sdk" ] && [ -d "$sdk/ndk" ]; then
      ndk="$(ls -d "$sdk"/ndk/* 2>/dev/null | sort -V | tail -n 1 || true)"
    fi
  fi
  if [ -z "$ndk" ] || [ ! -d "$ndk" ]; then
    echo "Error: cross-compiling for aarch64-linux-android requires ANDROID_NDK_HOME (or an NDK under ANDROID_HOME/ndk)." >&2
    exit 1
  fi
  case "$(uname -s)-$(uname -m)" in
    Linux-x86_64)  prebuilt="linux-x86_64" ;;
    Linux-aarch64) prebuilt="linux-aarch64" ;;
    *) echo "Error: unsupported host for Android NDK cross-compilation: $(uname -s)-$(uname -m)" >&2; exit 1 ;;
  esac
  ndk_bin="$ndk/toolchains/llvm/prebuilt/$prebuilt/bin"
  cc="$ndk_bin/aarch64-linux-android29-clang"
  if [ ! -x "$cc" ]; then
    echo "Error: NDK compiler not found: $cc" >&2
    exit 1
  fi
  export CC_aarch64_linux_android="$cc"
  export AR_aarch64_linux_android="$ndk_bin/llvm-ar"
  export CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER="$cc"
  cargo build --release --target aarch64-linux-android
  static_lib="target/aarch64-linux-android/release/libcarpetas.a"
  readelf_bin="${READELF:-$ndk_bin/llvm-readelf}"
fi

# 16 KB page alignment is required on Android 15+ devices with 16 KB memory pages.
"$cc" -shared -fPIC puente.c "$static_lib" -o "$so" \
  -Wl,-z,max-page-size=16384,--gc-sections,--exclude-libs,ALL,-z,defs -ldl -lm -llog -s

# Strip host RUNPATH/RPATH (for native Android builds) so Android's dynamic linker accepts the library.
if command -v patchelf >/dev/null 2>&1; then
  patchelf --remove-rpath "$so"
fi

"$readelf_bin" -dW "$so" | grep -E 'NEEDED|PATH'
"$readelf_bin" -lW "$so" | grep LOAD
"$readelf_bin" -Ws "$so" | grep Java_

python3 - "$so" "$readelf_bin" <<'PY'
import re, sys, subprocess
so, readelf_bin = sys.argv[1], sys.argv[2]
def elf(flag):
    return subprocess.check_output([readelf_bin, flag, so], text=True)
dyn = elf('-dW')
assert 'RPATH' not in dyn and 'RUNPATH' not in dyn
assert set(re.findall(r'NEEDED.*?\[(.*?)\]', dyn)) == {'libc.so', 'libdl.so', 'libm.so', 'liblog.so'}
loads = [line.split() for line in elf('-lW').splitlines() if line.strip().startswith('LOAD')]
assert loads and all(int(x[-1], 16) >= 16384 and (int(x[1], 16) - int(x[2], 16)) % 16384 == 0 for x in loads)
PY
