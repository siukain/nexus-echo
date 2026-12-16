@echo off
setlocal
set "MC_EXPERIMENTAL_ENCODER=pipe"
start "" "%~dp0nexus-echo.exe"
