@echo off
setlocal
set "pointpc_ps=%SystemRoot%\System32\WindowsPowerShell\v1.0\powershell.exe"
if not exist "%~dp0Arranque.ps1" (
    echo Falta Arranque.ps1 en la carpeta de codigo de PointPC.
    if /i not "%~1"=="-CheckStartup" pause
    exit /b 1
)
if /i "%~1"=="-CheckStartup" (
    "%pointpc_ps%" -NoProfile -STA -ExecutionPolicy Bypass -File "%~dp0Arranque.ps1" -CheckStartup
    exit /b
)
if /i "%~1"=="-CheckReview" (
    "%pointpc_ps%" -NoProfile -STA -ExecutionPolicy Bypass -File "%~dp0Arranque.ps1" -CheckReview
    exit /b
)
if /i "%~1"=="-SoloRevision" (
    "%pointpc_ps%" -NoProfile -STA -ExecutionPolicy Bypass -File "%~dp0Arranque.ps1" -SoloRevision
    exit /b
)
if exist "%~dp0..\release\PointPC.exe" (
    start "" "%~dp0..\release\PointPC.exe"
    exit /b
)
"%pointpc_ps%" -NoProfile -STA -ExecutionPolicy Bypass -File "%~dp0Arranque.ps1"
if errorlevel 1 (
    pause
    exit /b 1
)
exit /b 0
