@echo off
REM Live auto-trading runner (OPT-IN). Sets the three env flags that allow
REM the day trader to place LIVE BUY orders with stop-loss / take-profit
REM brackets automatically. Use ONLY after you have reviewed the reconciliation
REM status and are comfortable with live execution.
REM
REM Usage: run_live.bat [auto|public|locals]   (default: auto)
REM Scheduled task should point at this file instead of run_automated.bat
REM if you want live auto-trading enabled.

set T212_LIVE_ORDER_ENABLED=1
set T212_LIVE_ACK=I_UNDERSTAND_LIVE_TRADING
set T212_LIVE_BUY_AUTO_APPROVE=1

call run_automated.bat %1
exit /b %ERRORLEVEL%
