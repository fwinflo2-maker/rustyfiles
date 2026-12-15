@echo off
setlocal enabledelayedexpansion

set ROOT=%~dp0..
set MANIFEST=%ROOT%\crates\rf-android\Cargo.toml
set JNI_DIR=%~dp0app\src\main\jniLibs\arm64-v8a
set GEN_DIR=%~dp0app\src\main\java

if not defined ANDROID_HOME set ANDROID_HOME=%LOCALAPPDATA%\Android\Sdk
if not defined NDK_VERSION set NDK_VERSION=28.2.13676358
set NDK_BIN=%ANDROID_HOME%\ndk\%NDK_VERSION%\toolchains\llvm\prebuilt\windows-x86_64\bin

if exist "C:\Program Files (x86)\Microsoft Visual Studio\18\BuildTools\VC\Auxiliary\Build\vcvars64.bat" (
    call "C:\Program Files (x86)\Microsoft Visual Studio\18\BuildTools\VC\Auxiliary\Build\vcvars64.bat" >nul
) else if exist "C:\Program Files\Microsoft Visual Studio\2022\BuildTools\VC\Auxiliary\Build\vcvars64.bat" (
    call "C:\Program Files\Microsoft Visual Studio\2022\BuildTools\VC\Auxiliary\Build\vcvars64.bat" >nul
) else if exist "C:\Program Files\Microsoft Visual Studio\2022\Community\VC\Auxiliary\Build\vcvars64.bat" (
    call "C:\Program Files\Microsoft Visual Studio\2022\Community\VC\Auxiliary\Build\vcvars64.bat" >nul
)

set CC_aarch64_linux_android=%NDK_BIN%\aarch64-linux-android24-clang.cmd
set AR_aarch64_linux_android=%NDK_BIN%\llvm-ar.exe
set CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER=%NDK_BIN%\aarch64-linux-android24-clang.cmd

echo Building rf-android for aarch64-linux-android (release)...
cargo build --manifest-path "%MANIFEST%" --release --target aarch64-linux-android
if errorlevel 1 exit /b 1

if not exist "%JNI_DIR%" mkdir "%JNI_DIR%"
copy /Y "%ROOT%\crates\rf-android\target\aarch64-linux-android\release\librf_android.so" "%JNI_DIR%\librf_android.so" >nul

echo Generating Kotlin UniFFI bindings...
cargo run --manifest-path "%MANIFEST%" --bin uniffi-bindgen -- generate --library "%JNI_DIR%\librf_android.so" --language kotlin --out-dir "%GEN_DIR%"
if errorlevel 1 exit /b 1

echo Done!
