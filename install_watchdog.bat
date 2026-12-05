@echo off
REM Install a Startup shortcut so the watchdog runs from PC login.
setlocal
set ROOT=%~dp0
if "%ROOT:~-1%"=="\" set ROOT=%ROOT:~0,-1%
powershell -NoProfile -ExecutionPolicy Bypass -File "%ROOT%\scripts\install_startup.ps1" -Root "%ROOT%"
exit /b %ERRORLEVEL%
