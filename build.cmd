@echo off
setlocal
cd /d "%~dp0"

echo Building release...
cargo build --release
if errorlevel 1 (
    echo Build failed.
    exit /b 1
)

copy /y "target\release\hawgtie.exe" "hawgtie.exe" >nul
if errorlevel 1 (
    echo Could not copy the executable to the project root.
    exit /b 1
)

echo Built hawgtie.exe in %~dp0
endlocal
