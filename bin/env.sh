#!/bin/bash
# bin/env.sh -- source it: the paths ovRig's build, tests and app use.
#
#   . bin/env.sh
#
# Every location can be set before sourcing; the defaults:
#   USD           ../usd-install        OpenUSD v26.08, the prefix usdRig builds against
#   USDRIG_SOURCE extern/usdRig         the usdRig checkout (git submodule)
#   USDRIG_BUILD  build/usdrig          usdRig's build tree
#   USDRIG_SDK    build/usdrig-sdk      the RigExec SDK usdRig installs
#   OVRIG_BUILD   build/ovrig           this repository's CMake build tree
# Exports OVRIG_NATIVE_LIB_DIR for the Rust build, the loader path for the
# libraries, and PXR_PLUGINPATH_NAME for RigExec's USD plugins.
OVRIG_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]:-$0}")/.." && pwd)"
_ovrig_abs() {
    case "$1" in
        /*) printf '%s\n' "$1" ;;
        *)  printf '%s\n' "$OVRIG_ROOT/$1" ;;
    esac
}
USD="$(_ovrig_abs "${USD:-$OVRIG_ROOT/../usd-install}")"
USDRIG_SOURCE="$(_ovrig_abs "${USDRIG_SOURCE:-extern/usdRig}")"
USDRIG_BUILD="$(_ovrig_abs "${USDRIG_BUILD:-build/usdrig}")"
USDRIG_SDK="$(_ovrig_abs "${USDRIG_SDK:-build/usdrig-sdk}")"
OVRIG_BUILD="$(_ovrig_abs "${OVRIG_BUILD:-build/ovrig}")"
export USD USDRIG_SOURCE USDRIG_BUILD USDRIG_SDK OVRIG_BUILD OVRIG_ROOT
export OVRIG_NATIVE_LIB_DIR="$OVRIG_BUILD/ovrig/lib"

_ovrig_libs="$OVRIG_NATIVE_LIB_DIR:$USDRIG_SDK/lib:$USD/lib"
case "$(uname -s 2>/dev/null || echo unknown)" in
    Darwin) export DYLD_LIBRARY_PATH="$_ovrig_libs${DYLD_LIBRARY_PATH:+:$DYLD_LIBRARY_PATH}" ;;
    *)      export LD_LIBRARY_PATH="$_ovrig_libs${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}" ;;
esac
export PATH="$USD/bin:$PATH"
_ovrig_plugins="$USDRIG_SDK/lib/usd/rigExecSchema/resources:$USDRIG_SDK/lib/usd/rigExecImaging/resources:$USDRIG_SDK/lib/usd/rigExecOpPlugins"
export PXR_PLUGINPATH_NAME="$_ovrig_plugins${PXR_PLUGINPATH_NAME:+:$PXR_PLUGINPATH_NAME}"
unset _ovrig_libs _ovrig_plugins
