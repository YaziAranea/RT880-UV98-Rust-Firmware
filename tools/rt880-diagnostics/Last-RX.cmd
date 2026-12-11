@echo off
setlocal DisableDelayedExpansion
chcp 65001 >nul
set PYTHONUTF8=1
set PYTHONDONTWRITEBYTECODE=1
if "%~1"=="" goto help
where py >nul 2>&1
if errorlevel 1 goto usepython
py -3 "%~dp0rt880_diagnostics.py" rx "%~1"
set "RESULT=%ERRORLEVEL%"
goto done
:usepython
where python >nul 2>&1
if errorlevel 1 goto nopython
python "%~dp0rt880_diagnostics.py" rx "%~1"
set "RESULT=%ERRORLEVEL%"
goto done
:help
echo Drag a saved rx.bin UART log here. Try example-uart.log first.
set RESULT=2
goto done
:nopython
echo Python 3.10 or newer is required.
set RESULT=1
:done
pause
exit /b %RESULT%