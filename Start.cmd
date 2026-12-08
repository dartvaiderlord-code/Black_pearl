@echo off
cd /d "%~dp0"
powershell -NoProfile -Command "Start-Process -FilePath (Join-Path (Get-Location) 'black-pearl.exe') -Verb RunAs"
