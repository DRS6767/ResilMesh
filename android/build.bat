@echo off
setlocal
chcp 65001 >nul
cd /d "%~dp0"
where py >nul 2>nul
if %errorlevel%==0 (
  py -3 "%~dp0build.py" %*
  exit /b %errorlevel%
)
where python >nul 2>nul
if %errorlevel%==0 (
  python "%~dp0build.py" %*
  exit /b %errorlevel%
)
echo [ResilMesh] Python 3 not found. Please install Python 3 or add it to PATH.
exit /b 1
