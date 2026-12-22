@echo off
rem SabiNekoView: pull the latest code of this branch and build the exe (double-click to run).
setlocal
cd /d "%~dp0.."
for /f "delims=" %%b in ('git rev-parse --abbrev-ref HEAD') do set BRANCH=%%b
echo Branch: %BRANCH%
git pull --ff-only origin %BRANCH%
if errorlevel 1 goto failed
rem Keep the Windows user name out of the exe: panic messages embed the source paths of
rem the crates (C:\Users\NAME\.cargo\registry\...), so replace that prefix with "cargo".
if not defined CARGO_HOME set "CARGO_HOME=%USERPROFILE%\.cargo"
set "CARGO_ENCODED_RUSTFLAGS=--remap-path-prefix=%CARGO_HOME%=cargo"
cargo build --release
if errorlevel 1 goto failed
rem Check the result: no path under a user folder may remain in the exe.
powershell -NoProfile -Command "$ErrorActionPreference='Stop'; $t=[Text.Encoding]::GetEncoding(28591).GetString([IO.File]::ReadAllBytes((Join-Path $PWD.Path 'target\release\sabinekoview.exe'))); $n=[regex]::Matches($t,'(?i)[\\/]Users[\\/]').Count; Write-Host ('User folder paths in the exe: '+$n); if($n -gt 0){exit 1}"
if errorlevel 1 goto leaked
echo.
echo OK: %CD%\target\release\sabinekoview.exe
pause
exit /b 0
:leaked
echo.
echo DO NOT distribute this exe: it contains a user folder path, or the check did not run.
pause
exit /b 1
:failed
echo.
echo Failed. Please send the messages above.
pause
exit /b 1