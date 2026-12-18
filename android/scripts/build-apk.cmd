@echo off
setlocal enabledelayedexpansion

set SCRIPT_DIR=%~dp0
set ANDROID_DIR=%SCRIPT_DIR%..
set VARIANT=%~1
if "%VARIANT%"=="" set VARIANT=debug
if not defined ANDROID_HOME set ANDROID_HOME=%LOCALAPPDATA%\Android\Sdk

call "%SCRIPT_DIR%build-rust.cmd"
if errorlevel 1 exit /b 1

set GRADLE_CMD=gradle
where gradle >nul 2>nul
if errorlevel 1 (
    for /f "delims=" %%G in ('dir /b /s "%USERPROFILE%\.gradle\wrapper\dists\gradle-8.14-bin\gradle.bat" 2^>nul') do (
        set GRADLE_CMD=%%G
    )
)

set BUILD_OUT=%TEMP%\ferry-android-build
set DIST_DIR=%ANDROID_DIR%\dist
if not exist "%DIST_DIR%" mkdir "%DIST_DIR%"

if /I "%VARIANT%"=="release" (
    set TASK=:app:assembleRelease
    set SRC_APK=%BUILD_OUT%\app\outputs\apk\release\app-release-unsigned.apk
    set DST_APK=%DIST_DIR%\ferry-release-unsigned.apk
) else (
    set TASK=:app:assembleDebug
    set SRC_APK=%BUILD_OUT%\app\outputs\apk\debug\app-debug.apk
    set DST_APK=%DIST_DIR%\ferry-debug.apk
)

echo Building %VARIANT% APK with %GRADLE_CMD%...
call "%GRADLE_CMD%" -p "%ANDROID_DIR%" --no-daemon -PferryBuildDir="%BUILD_OUT%" %TASK%
if errorlevel 1 exit /b 1

copy /Y "%SRC_APK%" "%DST_APK%" >nul
echo APK ready at: %DST_APK%
