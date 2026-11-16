@echo off
powershell.exe -NoProfile -ExecutionPolicy Bypass -File "%~dp0enable-wifi.ps1"
if errorlevel 1 pause
