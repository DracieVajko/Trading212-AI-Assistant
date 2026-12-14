@echo off
REM Environment gate for every run: Python 3.12, core deps, pinned stack,
REM pip check, credential guards. Single source of truth is
REM scripts\verify_environment.py (exit 0 = OK, 1 = environment broken).
REM Called by run_automated.bat / run_full_report.bat before doing real work.
py -3.12 "%~dp0verify_environment.py"
if errorlevel 1 (
    echo.
    echo [ERROR] Environment check failed - fix the items above before running.
    exit /b 2
)
exit /b 0
