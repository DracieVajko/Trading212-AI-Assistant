@echo off
REM Stop the watchdog and remove its Startup shortcut.
setlocal
cd /d "%~dp0"
py -3.12 scripts\watchdog.py stop >nul 2>&1
powershell -NoProfile -ExecutionPolicy Bypass -Command ^
  "$lnk=Join-Path ([Environment]::GetFolderPath('Startup')) 'PortfolioAI-Watchdog.lnk'; Remove-Item $lnk -ErrorAction SilentlyContinue; Write-Output ('removed: ' + $lnk)"
exit /b %ERRORLEVEL%
