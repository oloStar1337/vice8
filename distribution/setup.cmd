@echo off
setlocal
powershell.exe -NoProfile -STA -ExecutionPolicy Bypass -File "%~dp0dev\setup.ps1"
if errorlevel 1 (
    pause
    exit /b 1
)
if exist "%~dp0vice8\vice8-launcher.exe" (
    start "" "%~dp0vice8\vice8-launcher.exe"
)
exit /b 0
