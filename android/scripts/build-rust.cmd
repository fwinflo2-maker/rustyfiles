@echo off
setlocal enabledelayedexpansion

set ROOT=%~dp0..\..
set ANDROID_DIR=%~dp0..
set MANIFEST=%ROOT%\crates\rf-android\Cargo.toml
set JNI_BASE=%ANDROID_DIR%\app\src\main\jniLibs
set GEN_DIR=%ANDROID_DIR%\app\src\main\java

if not defined ANDROID_HOME set ANDROID_HOME=%LOCALAPPDATA%\Android\Sdk
if not defined NDK_VERSION (
    for /f "delims=" %%D in ('dir /b /on "%ANDROID_HOME%\ndk" 2^>nul') do set NDK_VERSION=%%D
)
if not defined NDK_VERSION (
    echo Android NDK not found under %ANDROID_HOME%\ndk. Set ANDROID_HOME or NDK_VERSION. >&2
    exit /b 1
)
set NDK_BIN=%ANDROID_HOME%\ndk\%NDK_VERSION%\toolchains\llvm\prebuilt\windows-x86_64\bin

if not defined VCINSTALLDIR (
    set "VSWHERE=%ProgramFiles(x86)%\Microsoft Visual Studio\Installer\vswhere.exe"
    if exist "!VSWHERE!" (
        for /f "usebackq delims=" %%I in (`"!VSWHERE!" -latest -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath`) do (
            if exist "%%I\VC\Auxiliary\Build\vcvars64.bat" call "%%I\VC\Auxiliary\Build\vcvars64.bat" >nul
        )
    )
)

set CC_aarch64_linux_android=%NDK_BIN%\aarch64-linux-android24-clang.cmd
set AR_aarch64_linux_android=%NDK_BIN%\llvm-ar.exe
set CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER=%NDK_BIN%\aarch64-linux-android24-clang.cmd

set CC_armv7_linux_androideabi=%NDK_BIN%\armv7a-linux-androideabi24-clang.cmd
set AR_armv7_linux_androideabi=%NDK_BIN%\llvm-ar.exe
set CARGO_TARGET_ARMV7_LINUX_ANDROIDEABI_LINKER=%NDK_BIN%\armv7a-linux-androideabi24-clang.cmd

set CC_x86_64_linux_android=%NDK_BIN%\x86_64-linux-android24-clang.cmd
set AR_x86_64_linux_android=%NDK_BIN%\llvm-ar.exe
set CARGO_TARGET_X86_64_LINUX_ANDROID_LINKER=%NDK_BIN%\x86_64-linux-android24-clang.cmd

echo Building rf-android for aarch64-linux-android (arm64-v8a)...
cargo build --manifest-path "%MANIFEST%" --release --target aarch64-linux-android
if errorlevel 1 exit /b 1
if not exist "%JNI_BASE%\arm64-v8a" mkdir "%JNI_BASE%\arm64-v8a"
copy /Y "%ROOT%\crates\rf-android\target\aarch64-linux-android\release\librf_android.so" "%JNI_BASE%\arm64-v8a\librf_android.so" >nul

echo Building rf-android for armv7-linux-androideabi (armeabi-v7a)...
cargo build --manifest-path "%MANIFEST%" --release --target armv7-linux-androideabi
if errorlevel 1 exit /b 1
if not exist "%JNI_BASE%\armeabi-v7a" mkdir "%JNI_BASE%\armeabi-v7a"
copy /Y "%ROOT%\crates\rf-android\target\armv7-linux-androideabi\release\librf_android.so" "%JNI_BASE%\armeabi-v7a\librf_android.so" >nul

echo Building rf-android for x86_64-linux-android (x86_64)...
cargo build --manifest-path "%MANIFEST%" --release --target x86_64-linux-android
if errorlevel 1 exit /b 1
if not exist "%JNI_BASE%\x86_64" mkdir "%JNI_BASE%\x86_64"
copy /Y "%ROOT%\crates\rf-android\target\x86_64-linux-android\release\librf_android.so" "%JNI_BASE%\x86_64\librf_android.so" >nul

echo Generating Kotlin UniFFI bindings...
pushd "%ROOT%\crates\rf-android"
cargo run --bin uniffi-bindgen -- generate --no-format --library "%JNI_BASE%\arm64-v8a\librf_android.so" --language kotlin --out-dir "%GEN_DIR%"
set BINDGEN_ERR=%errorlevel%
popd
if not "%BINDGEN_ERR%"=="0" exit /b %BINDGEN_ERR%

echo Done!
