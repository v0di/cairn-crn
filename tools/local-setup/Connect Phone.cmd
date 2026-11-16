@echo off
powershell.exe -NoProfile -ExecutionPolicy Bypass -File "%~dp0connect-android.ps1"
if errorlevel 1 pause
