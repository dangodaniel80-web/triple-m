@echo off
rem Runs install.ps1 for this one run only (no admin, and it does not change your PowerShell settings).
powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0install.ps1" %*
echo.
pause
