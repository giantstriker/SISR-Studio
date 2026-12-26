@echo off
pwsh.exe -NoProfile -File "%~dp0Package.ps1" %*
if errorlevel 1 (echo Build failed & pause & exit /b 1)
pause
