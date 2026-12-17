#!/bin/bash
# bin/build_ovrig.sh -- configure, build and test ovRig against the RigExec
# SDK (bin/build_usdrig.sh), then build the app with its native libraries.
#
# Usage: bin/build_ovrig.sh [--no-test] [extra cmake -D options...]
#
# Extra options reach the CMake configure, e.g. -DOVRIG_WITH_OVRTX=ON
# -DOVRTX_ROOT=... -DOVSTAGE_ROOT=... (docs/ovrtx.md).
set -euo pipefail
. "$(dirname "${BASH_SOURCE[0]:-$0}")/env.sh"
: "${JOBS:=4}"

RUN_TESTS=1
if [ "${1:-}" = "--no-test" ]; then
    RUN_TESTS=0
    shift
fi
if [ ! -f "$USDRIG_SDK/lib/cmake/rigExec/rigExecConfig.cmake" ]; then
    echo "ERROR: no RigExec SDK at $USDRIG_SDK; run bin/build_usdrig.sh." >&2
    exit 1
fi

LAUNCHER=()
if command -v ccache >/dev/null 2>&1; then
    LAUNCHER=(-DCMAKE_C_COMPILER_LAUNCHER=ccache -DCMAKE_CXX_COMPILER_LAUNCHER=ccache)
fi
cmake -S "$OVRIG_ROOT" -B "$OVRIG_BUILD" -G Ninja \
      -DCMAKE_BUILD_TYPE=Release \
      "-DCMAKE_PREFIX_PATH=$USDRIG_SDK;$USD" \
      -DUSDRIG_SOURCE_DIR="$USDRIG_SOURCE" \
      ${LAUNCHER[@]+"${LAUNCHER[@]}"} "$@"
cmake --build "$OVRIG_BUILD" -j "$JOBS"
if [ "$RUN_TESTS" -eq 1 ]; then
    ctest --test-dir "$OVRIG_BUILD" --output-on-failure
fi
cargo build --release --manifest-path "$OVRIG_ROOT/Cargo.toml" \
    -p ovrig-app --features native-scene
echo "Built $OVRIG_ROOT/target/release/ovrig; bin/run_ovrig.sh launches it." >&2
