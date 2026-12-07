@echo off
chcp 65001 >nul
set RUSTUP_HOME=D:\Cathe\.rustup
set CARGO_HOME=D:\Cathe\.cargo
set PATH=D:\Cathe\.cargo\bin;%PATH%

echo ============================================
echo  CopyCat build script
echo ============================================
echo.

rustc --version
cargo --version

echo.
echo [Setup] Locating MSVC linker and Windows SDK...

set "VSROOT=D:\Cathe\VSBuildTools"
set "MSVC="

for /d %%D in ("%VSROOT%\VC\Tools\MSVC\*") do set "MSVC=%%D"
if not defined MSVC (
    echo [FAILED] MSVC toolchain not found in %VSROOT%\VC\Tools\MSVC
    pause
    exit /b 1
)

set "PATH=%MSVC%\bin\Hostx64\x64;%PATH%"
echo   MSVC: %MSVC%

set "SDKROOT=D:\Cathe\VSBuildTools\Windows Kits\10"
if not exist "%SDKROOT%\Lib" (
    echo [FAILED] Windows SDK not found at %SDKROOT%
    pause
    exit /b 1
)
echo   SDK:  %SDKROOT%

for /d %%D in ("%SDKROOT%\Lib\*") do set "SDKLIB=%%D"
for /d %%D in ("%SDKROOT%\Include\*") do set "SDKINC=%%D"
set "LIB=%SDKLIB%\ucrt\x64;%SDKLIB%\um\x64;%LIB%"
set "INCLUDE=%SDKINC%\ucrt;%SDKINC%\um;%SDKINC%\shared;%INCLUDE%"

echo.
echo [1/2] cargo check...
cd /d %~dp0
cargo check
if errorlevel 1 (
    echo.
    echo [FAILED] cargo check failed. See errors above.
    pause
    exit /b 1
)

echo.
echo [2/2] cargo build --release...
cargo build --release
if errorlevel 1 (
    echo.
    echo [FAILED] cargo build failed. See errors above.
    pause
    exit /b 1
)

echo.
echo ============================================
echo  BUILD OK
echo  Output: target\release\CopyCat.exe
echo ============================================
pause
