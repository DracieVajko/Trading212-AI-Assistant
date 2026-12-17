@echo off
cd /d "%~dp0"
py -3.12 scripts\settings_cli.py %*
if "%~1"=="" pause
