@echo off
rem bin\build_ovrig.bat [extra cmake -D options...] -- configure, build and
rem test ovRig against the RigExec SDK, then build the app. The Windows
rem twin of build_ovrig.sh; run it from a Visual Studio x64 developer
rem prompt. For ovrtx add -DOVRIG_WITH_OVRTX=ON -DOVRTX_ROOT=... -DOVSTAGE_ROOT=...
setlocal
call "%~dp0env.bat"
if not defined JOBS set JOBS=4
if not exist "%USDRIG_SDK%\lib\cmake\rigExec\rigExecConfig.cmake" (
    echo ERROR: no RigExec SDK at %USDRIG_SDK%; run bin\build_usdrig.bat
    exit /b 1
)
cmake -S "%OVRIG_ROOT%" -B "%OVRIG_BUILD%" -G Ninja -DCMAKE_BUILD_TYPE=Release ^
    "-DCMAKE_PREFIX_PATH=%USDRIG_SDK%;%USD%" -DUSDRIG_SOURCE_DIR="%USDRIG_SOURCE%" %* || exit /b 1
cmake --build "%OVRIG_BUILD%" -j %JOBS% || exit /b 1
ctest --test-dir "%OVRIG_BUILD%" --output-on-failure || exit /b 1
cargo build --release --manifest-path "%OVRIG_ROOT%\Cargo.toml" -p ovrig-app --features native-scene || exit /b 1
echo Built %OVRIG_ROOT%\target\release\ovrig.exe; bin\run_ovrig.bat launches it.
