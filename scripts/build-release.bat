@echo off
setlocal enabledelayedexpansion

cd /d "%~dp0\.."

echo [1/4] Running unit tests...
cargo test -p xotify-core
if errorlevel 1 exit /b 1

echo [2/4] Building Release binary (xotify.exe)...
cargo build --release -p xotify-app
if errorlevel 1 exit /b 1

echo [3/4] Assembling portable package in dist\xotify-portable...
set "DIST_DIR=dist\xotify-portable"
if exist "%DIST_DIR%" rmdir /s /q "%DIST_DIR%"
mkdir "%DIST_DIR%"
copy /y "target\release\xotify.exe" "%DIST_DIR%\xotify.exe" >nul
copy /y "README.md" "%DIST_DIR%\README.md" >nul

echo [4/4] Creating portable ZIP...
set "ZIP_PATH=dist\xotify-portable-windows-x64.zip"
if exist "%ZIP_PATH%" del /f /q "%ZIP_PATH%"
powershell -NoProfile -Command "Compress-Archive -Path '%DIST_DIR%\*' -DestinationPath '%ZIP_PATH%' -Force"
if errorlevel 1 exit /b 1

echo Done: %ZIP_PATH%
endlocal
