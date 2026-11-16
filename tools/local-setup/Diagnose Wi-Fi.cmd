@echo off
powershell.exe -NoProfile -ExecutionPolicy Bypass -File "%~dp0request-wifi-diagnostic.ps1"
if errorlevel 1 pause
