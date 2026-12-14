@echo off
rem nanomind.cmd - run nanomind.sh from cmd.exe or Explorer.
rem Needs Git for Windows (Git Bash), which brings curl and bash.

setlocal
set "BASH=%ProgramFiles%\Git\bin\bash.exe"
if not exist "%BASH%" set "BASH=%LOCALAPPDATA%\Programs\Git\bin\bash.exe"
if not exist "%BASH%" set "BASH="
if not defined BASH for /f "delims=" %%i in ('where bash 2^>nul') do if not defined BASH set "BASH=%%~fi"
rem Reject WSL's bash in System32; it cannot run a Windows path.
if not "%BASH:System32=%"=="%BASH%" set "BASH="

if not defined BASH (
  echo nanomind: Git Bash not found.
  echo Install Git for Windows, then run scripts\nanomind.sh from Git Bash.
  exit /b 2
)

"%BASH%" "%~dp0nanomind.sh" %*
exit /b %ERRORLEVEL%
