@echo off
rem bin\run_ovrig.bat [ovrig args...] -- launch the ovRig app built by
rem bin\build_ovrig.bat. With no arguments it opens the rolling-ball
rem tutorial in the animate workspace.
setlocal
call "%~dp0env.bat"
set "APP=%OVRIG_ROOT%\target\release\ovrig.exe"
if not exist "%APP%" (
    echo ERROR: %APP% not built; run bin\build_ovrig.bat
    exit /b 1
)
if "%~1"=="" (
    "%APP%" --layer "%USDRIG_SOURCE%\docs\examples\tutorial_rolling_ball.usda" --workspace animate --size 1600x900
) else (
    "%APP%" %*
)
