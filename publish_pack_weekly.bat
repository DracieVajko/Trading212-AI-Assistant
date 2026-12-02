@echo off
REM Weekly training-pack export + publish to the private repo.
REM Run once a week (Task Scheduler) after the regular runs have produced data.
setlocal
cd /d "%~dp0"

for /f %%D in ('powershell -NoProfile -Command "Get-Date -Format yyyy-MM-dd"') do set VERSION=%%D

py -3.12 scripts/export_training_pack.py --out "training_pack\v%VERSION%" --version "%VERSION%"
if errorlevel 1 exit /b 1

py -3.12 scripts/publish_training_pack.py --pack "training_pack\training_pack_%VERSION%.zip" --repo "..\portfolio-training-pack" --version "%VERSION%" --yes
exit /b %ERRORLEVEL%
