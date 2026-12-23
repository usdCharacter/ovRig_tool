# Building ovRig

ovRig is built in three steps: OpenUSD, the RigExec SDK from usdRig, then
ovRig itself. The first two only rebuild when their pins move.

## What ovRig depends on

- **usdRig**, as a git submodule at `extern/usdRig`, pinned to one commit.
  ovRig links the RigExec SDK that usdRig installs (`find_package(rigExec
  0.2 CONFIG)`, targets `rigExec::rigExec` and `rigExec::rigExecScene`),
  and reads three more things from the checkout: one source file,
  `libs/rigExecImaging/touchPoseMesh.cpp`, that `ovrigScene` compiles so it
  need not link Hydra, and the example rigs and test fixtures the checks and
  tests open. The SDK and the checkout must be the same usdRig version; the
  configure step stops if they are not.
- **OpenUSD v26.08** with OpenExec (`PXR_BUILD_EXEC=ON`) and USD imaging,
  the build usdRig itself is tested on.
- **Rust** (stable) for the app and its crates.
- Optional SDKs for the GPU backends, never vendored: NVIDIA ovrtx and
  ovstage ([ovrtx.md](ovrtx.md)), Warp, ovstorage, ovlive, the Vulkan SDK.

Get the code with the submodule:

```
git clone --recurse-submodules https://github.com/usdCharacter/ovRig_tool
cd ovRig_tool
```

To move to a newer usdRig, check out the commit in `extern/usdRig`, commit
the submodule change and rebuild the SDK.

## 1. OpenUSD

The usual OpenUSD build script, with OpenExec on and Python and usdview off:

```
git clone --depth 1 --branch v26.08 https://github.com/PixarAnimationStudios/OpenUSD
python3 OpenUSD/build_scripts/build_usd.py ../usd-install \
    --generator Ninja --build-variant release \
    --usd-imaging --no-usdview --no-python --no-materialx \
    --no-tests --no-examples --no-tutorials --no-docs \
    --build-args USD,"-DPXR_BUILD_EXEC=ON"
```

On Linux it needs the OpenGL and X11 development packages (on Ubuntu:
`libgl1-mesa-dev libglew-dev xorg-dev`). The scripts below look for it at
`../usd-install`; set `USD` to use another prefix.

## 2. The RigExec SDK

```
bin/build_usdrig.sh          # Windows: bin\build_usdrig.bat
```

configures `extern/usdRig` against `$USD` with its tests, Python bindings and
its own copy of ovRig turned off, builds it into `build/usdrig` and installs
the SDK into `build/usdrig-sdk`.

## 3. ovRig

```
bin/build_ovrig.sh           # Windows: bin\build_ovrig.bat
```

configures this repository into `build/ovrig` against the SDK and OpenUSD,
builds the C++ libraries, runs their tests with ctest and builds the app with
`cargo build --release --features native-scene`. Extra arguments reach the
CMake configure, for example `-DOVRIG_WITH_OVRTX=ON -DOVRTX_ROOT=...
-DOVSTAGE_ROOT=...` for the ovrtx backend. `--no-test` skips ctest.

Then:

```
bin/run_ovrig.sh             # the rolling-ball tutorial
bin/run_ovrig.sh --layer extern/usdRig/examples/ArmShotAnim.usda --workspace animate
. bin/env.sh && cargo test --features ovrig-app/native-scene
```

`bin/env.sh` (`bin\env.bat` on Windows) sets the paths everything above uses:
`OVRIG_NATIVE_LIB_DIR`, the loader path, and `PXR_PLUGINPATH_NAME` for the
RigExec schema, imaging and operator plugins. Every location in it can be set
beforehand: `USD`, `USDRIG_SOURCE`, `USDRIG_BUILD`, `USDRIG_SDK`,
`OVRIG_BUILD`.

On Windows, run the `.bat` scripts from a Visual Studio x64 developer prompt.

## Without OpenUSD

Most of ovRig builds with no OpenUSD and no usdRig at all, which is the quick
loop for the renderer, graph, deformer, storage and live libraries and for
every Rust crate:

```
cmake -S . -B build-nousd -G Ninja -DCMAKE_BUILD_TYPE=Release -DOVRIG_WITH_USD=OFF
cmake --build build-nousd
ctest --test-dir build-nousd
export OVRIG_NATIVE_LIB_DIR=$PWD/build-nousd/ovrig/lib LD_LIBRARY_PATH=$PWD/build-nousd/ovrig/lib
cargo test --features ovrig-app/native
```

`cargo test` alone, with no CMake build, runs every crate on the null
backends.

## CMake options

| Option | Default | Effect |
|---|---|---|
| `OVRIG_WITH_USD` | ON | Build `ovrigScene` against the RigExec SDK and OpenUSD |
| `OVRIG_BUILD_TESTS` | ON | The C ABI tests run by ctest |
| `USDRIG_SOURCE_DIR` | `extern/usdRig` | The usdRig checkout matching the SDK |
| `OVRIG_WITH_OVRTX` | OFF | The ovrtx backend; needs `OVRTX_ROOT`, `OVSTAGE_ROOT` |
| `OVRIG_WITH_WARP` | OFF | Warp preview kernels; needs `WARP_ROOT` |
| `OVRIG_WITH_OVSTORAGE` | OFF | `ovrigStorage` on the ovstorage SDK; needs `OVSTORAGE_ROOT` |
| `OVRIG_WITH_OVLIVE` | OFF | Live sessions; needs `OVLIVE_ROOT` |
| `OVRIG_WITH_VULKAN_PRESENTER` | OFF | The Vulkan presenter; needs the Vulkan headers and `glslc` |

## CI

`.github/workflows/ci.yml` runs the layer check; the libraries and the Rust
workspace without OpenUSD on Linux and Windows; and on Linux the full build
against usdRig, with OpenUSD and the RigExec SDK cached by the commits they
were built from. The GPU backends need hardware and SDKs the hosted runners
lack, so there they report unavailable and fall back to null.

macOS is built and tested nightly, not on pull requests. For a change that
touches macOS-specific code, run it on your branch before merging:
`gh workflow run ci.yml --ref <branch>`.

`.github/workflows/release.yml` packages and publishes the app for Linux,
Windows and macOS on each new minor version; see [releasing.md](releasing.md).
