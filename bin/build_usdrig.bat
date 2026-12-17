@echo off
rem bin\build_usdrig.bat -- build and install the RigExec SDK from the
rem usdRig checkout (extern\usdRig). The Windows twin of build_usdrig.sh;
rem run it from a Visual Studio x64 developer prompt.
setlocal
call "%~dp0env.bat"
if not defined JOBS set JOBS=4
if not exist "%USDRIG_SOURCE%\CMakeLists.txt" (
    echo ERROR: no usdRig checkout at %USDRIG_SOURCE%; run git submodule update --init
    exit /b 1
)
cmake -S "%USDRIG_SOURCE%" -B "%USDRIG_BUILD%" -G Ninja -DCMAKE_BUILD_TYPE=Release ^
    -DUSD_INSTALL_DIR="%USD%" -DCMAKE_PREFIX_PATH="%USD%" ^
    -DCMAKE_INSTALL_PREFIX="%USDRIG_SDK%" ^
    -DRIGEXEC_BUILD_TESTS=OFF -DRIGEXEC_BUILD_PYTHON=OFF -DRIGEXEC_BUILD_OVRIG=OFF || exit /b 1
cmake --build "%USDRIG_BUILD%" -j %JOBS% || exit /b 1
cmake --install "%USDRIG_BUILD%" || exit /b 1
echo RigExec SDK installed at %USDRIG_SDK%
