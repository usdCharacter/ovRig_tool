#!/bin/bash
# bin/build_usdrig.sh -- build and install the RigExec SDK from the usdRig
# checkout (extern/usdRig), which ovRig's scene library links.
#
# Usage: bin/build_usdrig.sh
#
# Needs OpenUSD v26.08 at $USD (bin/env.sh lists the locations). usdRig's
# tests, Python bindings and the copy of ovRig it still carries are left
# out: only the SDK is built. JOBS caps the compile jobs (default 4); each
# RigExec unit takes about 1 GB.
set -euo pipefail
. "$(dirname "${BASH_SOURCE[0]:-$0}")/env.sh"
: "${JOBS:=4}"

if [ ! -f "$USDRIG_SOURCE/CMakeLists.txt" ]; then
    echo "ERROR: no usdRig checkout at $USDRIG_SOURCE; run" >&2
    echo "       git submodule update --init" >&2
    exit 1
fi
if [ ! -d "$USD/lib" ]; then
    echo "ERROR: no OpenUSD install at $USD; set USD (bin/env.sh)." >&2
    exit 1
fi

LAUNCHER=()
if command -v ccache >/dev/null 2>&1; then
    LAUNCHER=(-DCMAKE_C_COMPILER_LAUNCHER=ccache -DCMAKE_CXX_COMPILER_LAUNCHER=ccache)
fi
cmake -S "$USDRIG_SOURCE" -B "$USDRIG_BUILD" -G Ninja \
      -DCMAKE_BUILD_TYPE=Release \
      -DUSD_INSTALL_DIR="$USD" -DCMAKE_PREFIX_PATH="$USD" \
      -DCMAKE_INSTALL_PREFIX="$USDRIG_SDK" \
      -DRIGEXEC_BUILD_TESTS=OFF -DRIGEXEC_BUILD_PYTHON=OFF \
      -DRIGEXEC_BUILD_OVRIG=OFF \
      ${LAUNCHER[@]+"${LAUNCHER[@]}"}
cmake --build "$USDRIG_BUILD" -j "$JOBS"
cmake --install "$USDRIG_BUILD"
echo "RigExec SDK installed at $USDRIG_SDK" >&2
