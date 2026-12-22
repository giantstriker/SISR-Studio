@echo off
setlocal
powershell.exe -NoProfile -ExecutionPolicy Bypass -File "%~dp0build-rust.ps1" -Tests -Publish
exit /b %errorlevel%
