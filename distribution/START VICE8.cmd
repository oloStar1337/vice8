@echo off
setlocal
set "ROOT=%~dp0"
set "EXE=%ROOT%vice8\vice8-launcher.exe"
if not exist "%EXE%" (
    echo [VICE8] Launcher not found: %EXE%
    echo Extract the full ZIP archive into a writable folder and run this file again.
    pause
    exit /b 1
)
powershell.exe -NoProfile -ExecutionPolicy Bypass -Command "try { $d=[Environment]::GetFolderPath('Desktop'); if ($d) { $ws=New-Object -ComObject WScript.Shell; $sc=$ws.CreateShortcut((Join-Path $d 'VICE8 Launcher.lnk')); $sc.TargetPath='%EXE%'; $sc.WorkingDirectory='%ROOT%vice8'; $sc.IconLocation='%EXE%,0'; $sc.Save() } } catch {}" >nul 2>&1
start "" "%EXE%"
exit /b 0
