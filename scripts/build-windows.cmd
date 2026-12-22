@echo off
rem SabiNekoView: pull the latest code of this branch and build the exe (double-click to run).
rem 今のブランチの最新を取ってきて、exe を作る（ダブルクリックで動く）。
setlocal
cd /d "%~dp0.."
for /f "delims=" %%b in ('git rev-parse --abbrev-ref HEAD') do set BRANCH=%%b
echo Branch: %BRANCH%
git pull --ff-only origin %BRANCH%
if errorlevel 1 goto failed
cargo build --release
if errorlevel 1 goto failed
echo.
echo OK: %CD%\target\release\sabinekoview.exe
pause
exit /b 0
:failed
echo.
echo Failed. Please send the messages above.
pause
exit /b 1