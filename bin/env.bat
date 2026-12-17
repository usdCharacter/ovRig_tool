@echo off
rem bin\env.bat -- call it: the paths ovRig's build, tests and app use.
rem
rem   call bin\env.bat
rem
rem Every location can be set before calling; the defaults:
rem   USD           ..\usd-install       OpenUSD v26.08, the prefix usdRig builds against
rem   USDRIG_SOURCE extern\usdRig        the usdRig checkout (git submodule)
rem   USDRIG_BUILD  build\usdrig         usdRig's build tree
rem   USDRIG_SDK    build\usdrig-sdk     the RigExec SDK usdRig installs
rem   OVRIG_BUILD   build\ovrig          this repository's CMake build tree
for %%I in ("%~dp0..") do set "OVRIG_ROOT=%%~fI"
if not defined USD for %%I in ("%OVRIG_ROOT%\..\usd-install") do set "USD=%%~fI"
if not defined USDRIG_SOURCE set "USDRIG_SOURCE=%OVRIG_ROOT%\extern\usdRig"
if not defined USDRIG_BUILD set "USDRIG_BUILD=%OVRIG_ROOT%\build\usdrig"
if not defined USDRIG_SDK set "USDRIG_SDK=%OVRIG_ROOT%\build\usdrig-sdk"
if not defined OVRIG_BUILD set "OVRIG_BUILD=%OVRIG_ROOT%\build\ovrig"
set "OVRIG_NATIVE_LIB_DIR=%OVRIG_BUILD%\ovrig\lib"
set "PATH=%OVRIG_NATIVE_LIB_DIR%;%USDRIG_SDK%\lib;%USD%\lib;%USD%\bin;%PATH%"
set "PXR_PLUGINPATH_NAME=%USDRIG_SDK%\lib\usd\rigExecSchema\resources;%USDRIG_SDK%\lib\usd\rigExecImaging\resources;%USDRIG_SDK%\lib\usd\rigExecOpPlugins;%PXR_PLUGINPATH_NAME%"
