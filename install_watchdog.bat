@echo off
REM Install a Startup shortcut so the watchdog runs from PC login.
setlocal
set ROOT=%~dp0
set SCRIPT=%ROOT%scripts\watchdog.py
powershell -NoProfile -ExecutionPolicy Bypass -Command ^
  "$startup=[Environment]::GetFolderPath('Startup'); $lnk=Join-Path $startup 'PortfolioAI-Watchdog.lnk'; $s=(New-Object -ComObject WScript.Shell).CreateShortcut($lnk); $s.TargetPath='pyw.exe'; $s.Arguments='-3.12 \"%SCRIPT%\" start'; $s.WorkingDirectory='%ROOT%'; $s.Save(); Write-Output ('installed: ' + $lnk)"
exit /b %ERRORLEVEL%
