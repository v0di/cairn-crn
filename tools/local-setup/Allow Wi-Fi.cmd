@echo off
powershell.exe -NoProfile -ExecutionPolicy Bypass -File "%~dp0request-wifi-firewall.ps1"
if errorlevel 1 pause
