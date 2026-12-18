@echo off
setlocal enabledelayedexpansion

set ROOT=%~dp0..\..
set MANIFEST=%ROOT%\crates\rf-android\Cargo.toml

if not defined VCINSTALLDIR (
    set "VSWHERE=%ProgramFiles(x86)%\Microsoft Visual Studio\Installer\vswhere.exe"
    if exist "!VSWHERE!" (
        for /f "usebackq delims=" %%I in (`"!VSWHERE!" -latest -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath`) do (
            if exist "%%I\VC\Auxiliary\Build\vcvars64.bat" call "%%I\VC\Auxiliary\Build\vcvars64.bat" >nul
        )
    )
)

cargo test --manifest-path "%MANIFEST%" %*
