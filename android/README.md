# rustyfiles for Android

An experimental Android file manager (`io.github.rustyfiles.android`) built with native Android views (Java) and a Rust/JNI core. Like `crates/rf-mac`, `android/` is a Cargo workspace of its own and is excluded from the root Windows workspace.

- **Interface language:** Spanish only for now. It is not yet wired into rustyfiles' 49-language translation files.
- **Network:** The app does not use the network and does not request `INTERNET`. Everything runs locally on the device.

## Shared crates

`android/Cargo.toml` depends directly on `../crates/rf-core` and `../crates/rf-archive` without copying their code:

- **`rf-core`**: `rf_core::freedesktop_trash::unique_name` for collision-free naming when keeping both files on copy, move, or duplicate.
- **`rf-archive`**: `list`, `extract`, `extract_with` (selective extraction via `Options::only`), and `compress` (browsing and extracting ZIP, 7z, RAR, and tar; creating ZIP and 7z).

## Building

Requirements:

- Rust (stable; add the `aarch64-linux-android` target when cross-compiling from Linux)
- JDK 11 or newer (`javac`, `java`, `keytool`)
- Python 3
- Android SDK (`android.jar`, `aapt2`, `d8`, `apksigner`) and Android NDK on Linux, or the equivalent native toolchain on an arm64 Android host

Set `ANDROID_HOME` (or `ANDROID_JAR`) in your environment, `CARGO_HOME` if it is not `~/.cargo`, and `ANDROID_NDK_HOME` when cross-compiling from Linux (if the NDK is not under `$ANDROID_HOME/ndk`). On low-RAM devices, you can also set `CARGO_BUILD_JOBS=1`.

From the repository root:

```bash
bash android/build.sh
```

The script compiles and tests the Rust core, runs the JVM tests, verifies the `arm64-v8a` shared library (no RPATH/RUNPATH, only Android NDK system libraries, 16 KB page alignment), and writes a debug-signed APK to `android/build/rustyfiles-android.apk`.

If no local debug keystore exists, `build.sh` generates one under `android/build/` (gitignored). No signing key or password is stored in the repository.

## Permissions

- `MANAGE_EXTERNAL_STORAGE` (Android 11+ / API 30+): needed for a general-purpose file manager to browse, copy, move, and archive files across user folders on internal and removable storage.
- `READ_EXTERNAL_STORAGE` and `WRITE_EXTERNAL_STORAGE` (`maxSdkVersion="29"`): legacy storage access on Android 10 (API 29).
- `FOREGROUND_SERVICE` and `FOREGROUND_SERVICE_DATA_SYNC`: keeps long-running file operations alive with a status notification if the user leaves the app (started only after 1 second).
- `<queries>` for `com.google.android.apps.docs`: checks whether Google Drive is installed so an optional launcher shortcut can appear in the sidebar.

## Known limits

- The UI, error messages, Java class names, and Rust package name (`carpetas`) are currently in Spanish.
- Builds `arm64-v8a` only (`minSdkVersion` 29, `targetSdkVersion` 35).
- Android restricts `Android/data` and `Android/obb`; the app refuses to enter or modify them.
- Symbolic links are refused during copy, move, and archive operations and skipped in listings.
- Archive browsing is read-only (list, extract all, extract selection); creating ZIP and 7z is supported, while editing inside archives and password-protected archives are not wired into the UI yet.
- Trash is stored in a per-volume `.Carpetas-Papelera` folder rather than Android's MediaStore trash.
- No Ferry, dual-pane mode, or network shares (SMB/FTP/SFTP).

## What has not been tested

- Cross-compilation from a Linux x86_64/arm64 desktop with Android SDK and NDK (this build was run natively on arm64 Android).
- Non-`arm64-v8a` ABIs (`armeabi-v7a`, `x86_64`).
- Android 10 (API 29) legacy storage permissions, and removable SD/USB OTG volumes on real hardware.
- This exact package on a device. The same app under another package name was tried over adb on one foldable phone (Android 17); the light theme was checked only on its cover screen.
