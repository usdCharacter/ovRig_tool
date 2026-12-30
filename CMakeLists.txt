# ovRig: usdRig's standalone animation and rigging app.
#
# The native libraries. Each library's public surface is one C header under
# include/ovrig/; everything else in a library directory is private to it.
# The Rust app (Cargo.toml) links these through ovrig-sys.
#
# Dependency rules (checked by tools/check_layers.py):
#   ovrigAbi     -> nothing
#   ovrigRender  -> ovrigAbi (+ ovrtx SDK or Metal, privately)
#   ovrigDeform  -> ovrigAbi (+ CUDA driver and Warp AOT modules, privately)
#   ovrigGraph   -> ovrigAbi (+ vendored noodles core, privately)
#   ovrigScene   -> ovrigAbi (+ rigExec, rigExecScene, OpenUSD and the ovlive
#                   host API, privately)
#   ovrigLive    -> ovrigAbi (+ the ovlive client's C ABI, privately)
# No ovRig library links another ovRig library except ovrigAbi.
#
# usdRig is the dependency. ovrigScene links the RigExec SDK that usdRig
# installs (find_package(rigExec)), and reads a usdRig checkout of the same
# commit (USDRIG_SOURCE_DIR, the extern/usdRig submodule by default) for the
# one RigExec source it compiles in and for the example rigs its tests open.
# Every other library builds with neither. docs/building.md has the steps.
cmake_minimum_required(VERSION 3.26)
project(ovRig VERSION 0.1.1 LANGUAGES C CXX)

set(CMAKE_CXX_STANDARD 17)
set(CMAKE_CXX_STANDARD_REQUIRED ON)
if (WIN32)
    # windows.h, pulled in by TBB and some sources, defines min and max as
    # macros, which break OpenUSD's own headers (pxrTslRobinMap). Targets
    # that link the RigExec SDK got this from it; a target that uses OpenUSD
    # alone, like testOvrigSubsets, did not.
    add_compile_definitions(NOMINMAX)
endif()

option(OVRIG_WITH_USD
       "Build ovrigScene against usdRig's RigExec SDK and OpenUSD" ON)
option(OVRIG_BUILD_TESTS "Build and register the native library tests" ON)
set(USDRIG_SOURCE_DIR "${CMAKE_CURRENT_SOURCE_DIR}/extern/usdRig"
    CACHE PATH "usdRig checkout at the commit the RigExec SDK was built from")

if (OVRIG_BUILD_TESTS)
    enable_testing()
endif()

if (OVRIG_WITH_USD)
    # A superbuild that already added usdRig has its targets; otherwise the
    # installed SDK is found through CMAKE_PREFIX_PATH or rigExec_DIR.
    if (NOT TARGET rigExec::rigExec)
        # garch's exported link interface names OpenGL::GL, so that imported
        # target must exist before RigExec's package finds pxr.
        if (NOT CMAKE_CROSSCOMPILING)
            find_package(OpenGL REQUIRED)
        endif()
        find_package(rigExec 0.2 CONFIG REQUIRED)
        if (NOT rigExec_WITH_USD)
            message(FATAL_ERROR
                "OVRIG_WITH_USD needs a RigExec SDK built with OVRIG_WITH_USD "
                "(${rigExec_DIR} was not)")
        endif()
        set(OVRIG_RIGEXEC_SCHEMA_RESOURCE_DIR
            "${rigExec_PLUGIN_DIR}/rigExecSchema/resources")
    else()
        set(OVRIG_RIGEXEC_SCHEMA_RESOURCE_DIR
            "${rigExec_BINARY_DIR}/usd/rigExecSchema/resources")
    endif()
    if (NOT EXISTS "${USDRIG_SOURCE_DIR}/libs/rigExecImaging/touchPoseMesh.cpp")
        message(FATAL_ERROR
            "No usdRig checkout at USDRIG_SOURCE_DIR (${USDRIG_SOURCE_DIR}). "
            "Run `git submodule update --init` or point USDRIG_SOURCE_DIR at "
            "the usdRig commit the RigExec SDK was built from.")
    endif()
    # The checkout and the SDK must be one usdRig: compare their versions.
    file(STRINGS "${USDRIG_SOURCE_DIR}/CMakeLists.txt" _ovrig_usdrig_project
        REGEX "^project\\(rigExec VERSION [0-9.]+" LIMIT_COUNT 1)
    string(REGEX MATCH "[0-9]+\\.[0-9]+\\.[0-9]+" _ovrig_usdrig_version
        "${_ovrig_usdrig_project}")
    if (DEFINED rigExec_VERSION AND _ovrig_usdrig_version
            AND NOT _ovrig_usdrig_version VERSION_EQUAL rigExec_VERSION)
        message(FATAL_ERROR
            "The usdRig checkout is ${_ovrig_usdrig_version} but the RigExec "
            "SDK is ${rigExec_VERSION}; build them from one commit")
    endif()
    message(STATUS "ovRig: RigExec ${rigExec_VERSION} from ${rigExec_DIR}, "
                   "usdRig sources at ${USDRIG_SOURCE_DIR}")
endif()

option(OVRIG_WITH_OVRTX "Build the ovrtx render backend (needs OVRTX_ROOT and OVSTAGE_ROOT)" OFF)
set(OVRTX_ROOT "" CACHE PATH "Unpacked ovrtx SDK package (lib/cmake/ovrtx)")
set(OVSTAGE_ROOT "" CACHE PATH "Unpacked ovstage package that ovrtx pins (lib/cmake/ovstage)")
option(OVRIG_WITH_WARP "Build the Warp AOT preview kernels (needs WARP_ROOT and CUDA)" OFF)
set(WARP_ROOT "" CACHE PATH "Warp package root (warp/native/aot.h)")

add_library(ovrigAbi INTERFACE)
target_include_directories(ovrigAbi INTERFACE
    $<BUILD_INTERFACE:${CMAKE_CURRENT_SOURCE_DIR}/libs/ovrigAbi/include>)
target_compile_features(ovrigAbi INTERFACE c_std_11)

function(ovrig_library name)
    add_library(${name} SHARED ${ARGN})
    target_include_directories(${name}
        PUBLIC $<BUILD_INTERFACE:${CMAKE_CURRENT_SOURCE_DIR}/libs/${name}/include>
        PRIVATE ${CMAKE_CURRENT_SOURCE_DIR}/libs/${name}/src
                ${CMAKE_CURRENT_SOURCE_DIR}/libs/ovrigAbi/guard)
    target_link_libraries(${name} PUBLIC ovrigAbi)
    target_compile_definitions(${name} PRIVATE OVRIG_BUILDING_LIBRARY)
    set_target_properties(${name} PROPERTIES
        CXX_VISIBILITY_PRESET hidden
        VISIBILITY_INLINES_HIDDEN ON
        LIBRARY_OUTPUT_DIRECTORY ${CMAKE_BINARY_DIR}/ovrig/lib
        RUNTIME_OUTPUT_DIRECTORY ${CMAKE_BINARY_DIR}/ovrig/lib
        ARCHIVE_OUTPUT_DIRECTORY ${CMAKE_BINARY_DIR}/ovrig/lib)
endfunction()

# ---- ovrigRender ----------------------------------------------------------
set(_ovrig_render_sources
    libs/ovrigRender/src/render.cpp
    libs/ovrigRender/src/valueBytes.cpp
    libs/ovrigRender/src/cudaDriver.cpp
    libs/ovrigRender/src/cudaBridge.cpp
    libs/ovrigRender/src/presenterD3D12.cpp
    libs/ovrigRender/src/presenterVulkan.cpp
    libs/ovrigRender/backends/null/nullBackend.cpp
    libs/ovrigRender/backends/ovrtx/ovrtxBackend.cpp
    libs/ovrigRender/backends/metal/metalBackend.cpp)
# The Metal backend reads the stage through OpenUSD, so it builds on macOS
# with OVRIG_WITH_USD; anywhere else the stub (metalBackend.cpp) reports it
# unavailable.
if (APPLE AND OVRIG_WITH_USD)
    enable_language(OBJCXX)
    list(REMOVE_ITEM _ovrig_render_sources
        libs/ovrigRender/backends/metal/metalBackend.cpp)
    list(APPEND _ovrig_render_sources
        libs/ovrigRender/backends/metal/metalBackend.mm
        libs/ovrigRender/backends/metal/sceneData.cpp
        libs/ovrigRender/backends/metal/heldValues.cpp
        libs/ovrigRender/src/presenterMetal.mm)
    set(_ovrig_with_metal ON)
else()
    set(_ovrig_with_metal OFF)
endif()
ovrig_library(ovrigRender ${_ovrig_render_sources})
if (WIN32)
    # The D3D12 presenter; the CUDA driver is loaded at run time.
    target_link_libraries(ovrigRender PRIVATE d3d12 dxgi d3dcompiler)
endif()
if (NOT WIN32 AND NOT APPLE)
    target_link_libraries(ovrigRender PRIVATE ${CMAKE_DL_LIBS})
endif()
# The Vulkan presenter: the default on Linux once it has run on a Linux GPU;
# off for now. Needs the Vulkan headers and glslc; the loader is opened at
# run time.
option(OVRIG_WITH_VULKAN_PRESENTER "Build ovrigRender's Vulkan presenter" OFF)
if (OVRIG_WITH_VULKAN_PRESENTER)
    find_package(Vulkan COMPONENTS glslc)
    if (NOT TARGET Vulkan::Headers OR NOT TARGET Vulkan::glslc)
        message(FATAL_ERROR
            "OVRIG_WITH_VULKAN_PRESENTER needs the Vulkan headers and glslc")
    endif()
    set(_ovrig_present_shaders ${CMAKE_CURRENT_SOURCE_DIR}/libs/ovrigRender/src/shaders)
    set(_ovrig_present_generated ${CMAKE_CURRENT_BINARY_DIR}/generated/ovrigRender)
    file(MAKE_DIRECTORY ${_ovrig_present_generated})
    set(_ovrig_present_spirv)
    foreach (_stage vert frag)
        set(_spv ${_ovrig_present_generated}/present.${_stage}.spv.inc)
        add_custom_command(
            OUTPUT ${_spv}
            COMMAND Vulkan::glslc --target-env=vulkan1.2 -mfmt=num
                    -o ${_spv} ${_ovrig_present_shaders}/present.${_stage}
            DEPENDS ${_ovrig_present_shaders}/present.${_stage}
            VERBATIM)
        list(APPEND _ovrig_present_spirv ${_spv})
    endforeach()
    target_sources(ovrigRender PRIVATE ${_ovrig_present_spirv})
    target_include_directories(ovrigRender PRIVATE ${_ovrig_present_generated})
    target_link_libraries(ovrigRender PRIVATE Vulkan::Headers)
    target_compile_definitions(ovrigRender PRIVATE OVRIG_HAVE_VULKAN_PRESENTER)
endif()
if (OVRIG_WITH_OVRTX)
    # The SDK is NVIDIA-licensed and never vendored: point OVRTX_ROOT and
    # OVSTAGE_ROOT at the packages you unpacked (docs/ovrtx.md). ovrtx's own
    # package config checks that ovstage is the release it was built with.
    # OVRTX_ROOT and OVSTAGE_ROOT double as find_package's <Package>_ROOT
    # hints, which point at the same packages.
    if (POLICY CMP0144)
        cmake_policy(SET CMP0144 NEW)
    endif()
    if (NOT OVRTX_ROOT OR NOT OVSTAGE_ROOT)
        message(FATAL_ERROR "OVRIG_WITH_OVRTX needs OVRTX_ROOT and OVSTAGE_ROOT")
    endif()
    find_package(ovstage CONFIG REQUIRED
        PATHS "${OVSTAGE_ROOT}/lib/cmake/ovstage" NO_DEFAULT_PATH)
    find_package(ovrtx CONFIG REQUIRED
        PATHS "${OVRTX_ROOT}/lib/cmake/ovrtx" NO_DEFAULT_PATH)
    if (WIN32)
        # NVIDIA's DLLs, delay-loaded: ovrigRender carries none of the SDK and
        # loads without it, so a release can ship before the user has fetched
        # ovrtx (tools/get-ovrtx.ps1). The backend loads both by full path
        # before its first call.
        target_link_libraries(ovrigRender PRIVATE ovrtx::ovrtx ovstage::ovstage delayimp)
        target_link_options(ovrigRender PRIVATE
            /DELAYLOAD:ovrtx-dynamic.dll /DELAYLOAD:ovstage-dynamic.dll)
    else()
        target_link_libraries(ovrigRender PRIVATE ovrtx::ovrtx_static ovstage::ovstage_static)
    endif()
    # The packages' bin/ directories hold the runtime plugins; the backend
    # passes them to ovstage and ovrtx. OVRIG_OVRTX_BIN and OVRIG_OVSTAGE_BIN
    # override them at run time for a moved install.
    target_compile_definitions(ovrigRender PRIVATE OVRIG_HAVE_OVRTX
        OVRIG_OVRTX_BIN_DIR="${OVRTX_ROOT}/bin"
        OVRIG_OVSTAGE_BIN_DIR="${OVSTAGE_ROOT}/bin")
endif()
if (_ovrig_with_metal)
    # Objective-C++ with ARC for the Metal and AppKit sides; the scene store
    # is plain C++ over OpenUSD, private to this library. Default visibility
    # shares OpenUSD's type_infos with Sdf and Usd, as ovrigScene does; the C
    # header stays the API.
    set_source_files_properties(
        libs/ovrigRender/backends/metal/metalBackend.mm
        libs/ovrigRender/src/presenterMetal.mm
        PROPERTIES COMPILE_OPTIONS "-fobjc-arc")
    set_target_properties(ovrigRender PROPERTIES
        CXX_VISIBILITY_PRESET default
        OBJCXX_VISIBILITY_PRESET default
        VISIBILITY_INLINES_HIDDEN OFF)
    target_link_libraries(ovrigRender PRIVATE
        arch tf gf vt sdf usd usdGeom usdShade usdLux geomUtil pxOsd
        "-framework Metal" "-framework MetalFX" "-framework QuartzCore" "-framework AppKit"
        "-framework Foundation" "-framework ImageIO" "-framework CoreGraphics")
    target_compile_definitions(ovrigRender PRIVATE OVRIG_HAVE_METAL)
endif()

# ---- ovrigDeform ----------------------------------------------------------
ovrig_library(ovrigDeform libs/ovrigDeform/src/deform.cpp)
if (OVRIG_WITH_WARP)
    if (NOT WARP_ROOT)
        message(FATAL_ERROR "OVRIG_WITH_WARP needs WARP_ROOT")
    endif()
    find_package(CUDAToolkit REQUIRED)
    target_include_directories(ovrigDeform PRIVATE "${WARP_ROOT}")
    target_link_libraries(ovrigDeform PRIVATE CUDA::cuda_driver)
    target_compile_definitions(ovrigDeform PRIVATE OVRIG_HAVE_WARP)
endif()

# ---- ovrigGraph (UsdNoodles core, GL-free) --------------------------------
set(_noodles ${CMAKE_CURRENT_SOURCE_DIR}/libs/ovrigGraph/thirdparty/noodles)
add_library(ovrigNoodles STATIC
    ${_noodles}/core/Animator.cpp
    ${_noodles}/core/GraphLayout.cpp
    ${_noodles}/core/NodeData.cpp
    ${_noodles}/core/NodeLayout.cpp
    ${_noodles}/core/RenderConfig.cpp
    ${_noodles}/render/LinkGeometry.cpp
    ${_noodles}/spatial/SpatialIndex.cpp)
target_include_directories(ovrigNoodles PUBLIC ${_noodles})
target_compile_definitions(ovrigNoodles PUBLIC NOODLES_STATIC)
set_target_properties(ovrigNoodles PROPERTIES POSITION_INDEPENDENT_CODE ON)
ovrig_library(ovrigGraph libs/ovrigGraph/src/graph.cpp)
target_link_libraries(ovrigGraph PRIVATE ovrigNoodles)

# ---- ovrigStorage (open, save and browse through ovstorage) ---------------
#   ovrigStorage -> ovrigAbi (+ the ovstorage SDK's C sources, privately)
option(OVRIG_WITH_OVSTORAGE "Build ovrigStorage on the ovstorage SDK (needs OVSTORAGE_ROOT)" OFF)
set(OVSTORAGE_ROOT "" CACHE PATH "Unpacked ovstorage SDK package (c-source/, plugins/)")
ovrig_library(ovrigStorage
    libs/ovrigStorage/src/storage.cpp
    libs/ovrigStorage/src/address.cpp
    libs/ovrigStorage/src/engine.cpp)
# ovrig/storage.h is the whole surface: the SDK's own C API stays inside.
set_target_properties(ovrigStorage PROPERTIES
    C_VISIBILITY_PRESET hidden
    WINDOWS_EXPORT_ALL_SYMBOLS OFF)
if (OVRIG_WITH_OVSTORAGE)
    # The SDK is Apache-2.0 and never vendored: point OVSTORAGE_ROOT at the
    # package you unpacked. It ships its storage library as C sources for
    # the consumer to compile, so they build into this library from there;
    # its provider plugins are loaded at run time from plugins/, which
    # ovrig_storage_desc_t::plugin_dir overrides for a moved install.
    if (NOT OVSTORAGE_ROOT)
        message(FATAL_ERROR "OVRIG_WITH_OVSTORAGE needs OVSTORAGE_ROOT")
    endif()
    file(GLOB _ovrig_ovstorage_sources CONFIGURE_DEPENDS
        "${OVSTORAGE_ROOT}/c-source/src/*.c")
    if (NOT _ovrig_ovstorage_sources)
        message(FATAL_ERROR
            "OVSTORAGE_ROOT has no c-source/src/*.c: ${OVSTORAGE_ROOT}")
    endif()
    target_sources(ovrigStorage PRIVATE ${_ovrig_ovstorage_sources})
    target_include_directories(ovrigStorage PRIVATE
        "${OVSTORAGE_ROOT}/c-source/include")
    if (NOT WIN32)
        find_package(Threads REQUIRED)
        target_link_libraries(ovrigStorage PRIVATE Threads::Threads ${CMAKE_DL_LIBS})
    endif()
    target_compile_definitions(ovrigStorage PRIVATE OVRIG_HAVE_OVSTORAGE
        OVRIG_OVSTORAGE_PLUGIN_DIR="${OVSTORAGE_ROOT}/plugins")
    if (OVRIG_BUILD_TESTS)
        # Local files only, in a scratch directory under the build tree;
        # OVRIG_STORAGE_TEST_NETWORK=1 adds one anonymous https read.
        add_executable(testOvrigStorage libs/tests/testOvrigStorage.cpp)
        target_link_libraries(testOvrigStorage PRIVATE ovrigStorage)
        set_target_properties(testOvrigStorage PROPERTIES
            RUNTIME_OUTPUT_DIRECTORY ${CMAKE_BINARY_DIR}/ovrig/lib)
        add_test(NAME testOvrigStorage COMMAND testOvrigStorage
            "${CMAKE_CURRENT_BINARY_DIR}/testOvrigStorage")
    endif()
endif()

# ---- ovrigLive (live sessions through ovlive) ------------------------------
#   ovrigLive -> ovrigAbi (+ the ovlive client's C ABI, privately)
option(OVRIG_WITH_OVLIVE "Build live sessions on the ovlive client (needs OVLIVE_ROOT)" OFF)
set(OVLIVE_ROOT "" CACHE PATH "ovlive client package built for this OpenUSD (bin/, lib/, include/, resources/)")
ovrig_library(ovrigLive
    libs/ovrigLive/src/live.cpp
    libs/ovrigLive/src/engine.cpp)
# Links the ovlive client into `target`. The package is Apache-2.0 and never
# vendored: point OVLIVE_ROOT at one built against the same OpenUSD, compiler
# and runtime as this tree (its C++ host API crosses the library boundary).
# On Windows the import is delay-loaded, so a build with live sessions still
# starts where the package is missing, and the library is taken from
# $OVRIG_OVLIVE_ROOT/bin, else OVLIVE_ROOT/bin, whatever PATH says.
function(ovrig_use_ovlive target)
    if (NOT OVLIVE_ROOT)
        message(FATAL_ERROR "OVRIG_WITH_OVLIVE needs OVLIVE_ROOT")
    endif()
    if (NOT EXISTS "${OVLIVE_ROOT}/include/omni/usd/live/Live.h")
        message(FATAL_ERROR
            "OVLIVE_ROOT has no include/omni/usd/live/Live.h: ${OVLIVE_ROOT}")
    endif()
    target_include_directories(${target} PRIVATE "${OVLIVE_ROOT}/include")
    target_compile_definitions(${target} PRIVATE OVRIG_HAVE_OVLIVE
        OVRIG_OVLIVE_ROOT_DIR="${OVLIVE_ROOT}")
    if (WIN32)
        target_link_libraries(${target} PRIVATE
            "${OVLIVE_ROOT}/lib/omni_usd_live.lib" delayimp)
        target_link_options(${target} PRIVATE "/DELAYLOAD:omni_usd_live.dll")
    else()
        find_library(_ovrig_ovlive_library omni_usd_live
            PATHS "${OVLIVE_ROOT}/lib" "${OVLIVE_ROOT}/bin" NO_DEFAULT_PATH REQUIRED)
        get_filename_component(_ovrig_ovlive_dir "${_ovrig_ovlive_library}" DIRECTORY)
        target_link_libraries(${target} PRIVATE "${_ovrig_ovlive_library}")
        set_property(TARGET ${target} APPEND PROPERTY BUILD_RPATH "${_ovrig_ovlive_dir}")
    endif()
endfunction()
if (OVRIG_WITH_OVLIVE)
    ovrig_use_ovlive(ovrigLive)
endif()
if (OVRIG_BUILD_TESTS)
    # The stub's answers without the option. With it: the runtime starting
    # and stopping, an endpoint, and a connect to a closed loopback port. No
    # service is needed; OVRIG_LIVE_TEST_ENDPOINT=host:port (with
    # OVRIG_LIVE_TEST_TOKEN) adds a real session against one.
    add_executable(testOvrigLive libs/tests/testOvrigLive.cpp)
    target_link_libraries(testOvrigLive PRIVATE ovrigLive)
    set_target_properties(testOvrigLive PROPERTIES
        RUNTIME_OUTPUT_DIRECTORY ${CMAKE_BINARY_DIR}/ovrig/lib)
    add_test(NAME testOvrigLive COMMAND testOvrigLive)
endif()

# ---- ovrigScene (needs OpenUSD) -------------------------------------------
if (OVRIG_WITH_USD)
    # TouchPose's posed-mesh picking is RigExec's own geometry, compiled in
    # alone: the rest of rigExecImaging is Hydra, which ovRig does not use.
    set(_ovrig_touch_mesh ${USDRIG_SOURCE_DIR}/libs/rigExecImaging/touchPoseMesh.cpp)
    ovrig_library(ovrigScene
        libs/ovrigScene/src/scene.cpp
        libs/ovrigScene/src/animLayers.cpp
        libs/ovrigScene/src/curves.cpp
        libs/ovrigScene/src/files.cpp
        libs/ovrigScene/src/guides.cpp
        libs/ovrigScene/src/stageIndex.cpp
        libs/ovrigScene/src/layerText.cpp
        libs/ovrigScene/src/live.cpp
        libs/ovrigScene/src/materials.cpp
        libs/ovrigScene/src/opinionStack.cpp
        libs/ovrigScene/src/process.cpp
        libs/ovrigScene/src/sculpt.cpp
        libs/ovrigScene/src/select.cpp
        libs/ovrigScene/src/shapes.cpp
        libs/ovrigScene/src/pictures.cpp
        libs/ovrigScene/src/subsets.cpp
        libs/ovrigScene/src/surface.cpp
        libs/ovrigScene/src/touch.cpp
        libs/ovrigScene/src/values.cpp
        libs/ovrigScene/src/warm.cpp
        libs/ovrigScene/src/weights.cpp
        ${_ovrig_touch_mesh})
    # rigExecScene's interface source registers the USD scene translation in
    # this library, so RigExec evaluates stage rigs here.
    # rigExecMathKernels is the brushes: surfaces and strokes with no USD.
    # rigExecAuthoring edits blend shapes.
    target_link_libraries(ovrigScene PRIVATE rigExec::rigExec rigExec::rigExecScene
        rigExec::rigExecAuthoring rigExec::rigExecMathKernels work usdShade hio)
    # VtValue tells held types apart by their type_info. With hidden
    # visibility, macOS gives this library its own type_info for OpenUSD's
    # templates and enums (SdfListOp<SdfReference>, SdfSpecifier), so the
    # list ops it authors look foreign to Sdf and Pcp, and the ones Sdf
    # reads from a file look foreign here. The C header stays the
    # library's only API; default visibility shares those type_infos.
    set_target_properties(ovrigScene PROPERTIES
        CXX_VISIBILITY_PRESET default
        VISIBILITY_INLINES_HIDDEN OFF)
    # Hidden visibility keeps the TouchPose class private to this library.
    if (NOT MSVC)
        set_source_files_properties(${_ovrig_touch_mesh} PROPERTIES
            COMPILE_OPTIONS "-fvisibility=hidden")
    endif()
    # A build-tree run registers RigExec's schema from here.
    target_compile_definitions(ovrigScene PRIVATE
        RIGEXEC_SCHEMA_RESOURCE_DIR="${OVRIG_RIGEXEC_SCHEMA_RESOURCE_DIR}")
    # A session's live layer is opened and composed here, through ovlive's
    # C++ host API; without the option a join answers OVRIG_UNAVAILABLE and
    # only the stand-in layer of the tests can be joined.
    if (OVRIG_WITH_OVLIVE)
        ovrig_use_ovlive(ovrigScene)
    endif()
endif()

# ---- Tests ----------------------------------------------------------------
if (OVRIG_BUILD_TESTS)
    add_executable(testOvrigHeaders libs/tests/testOvrigHeaders.c)
    target_link_libraries(testOvrigHeaders PRIVATE ovrigRender ovrigDeform ovrigGraph ovrigLive)
    if (OVRIG_WITH_USD)
        target_link_libraries(testOvrigHeaders PRIVATE ovrigScene)
    else()
        # The header still compiles without the library; the test calls
        # nothing from it.
        target_include_directories(testOvrigHeaders PRIVATE libs/ovrigScene/include)
    endif()
    set_target_properties(testOvrigHeaders PROPERTIES C_STANDARD 11 C_STANDARD_REQUIRED ON
        C_EXTENSIONS OFF)
    add_test(NAME testOvrigHeaders COMMAND testOvrigHeaders)

    add_executable(testOvrigGraph libs/tests/testOvrigGraph.cpp)
    target_link_libraries(testOvrigGraph PRIVATE ovrigGraph)
    add_test(NAME testOvrigGraph COMMAND testOvrigGraph)

    add_executable(testOvrigRenderNull libs/tests/testOvrigRenderNull.cpp)
    target_link_libraries(testOvrigRenderNull PRIVATE ovrigRender)
    add_test(NAME testOvrigRenderNull COMMAND testOvrigRenderNull)

    # The bytes a live value goes to a scene store as; private to the library,
    # so its source is built in.
    add_executable(testOvrigValueBytes libs/tests/testOvrigValueBytes.cpp
        libs/ovrigRender/src/valueBytes.cpp)
    target_include_directories(testOvrigValueBytes PRIVATE libs/ovrigRender/include)
    target_link_libraries(testOvrigValueBytes PRIVATE ovrigAbi)
    add_test(NAME testOvrigValueBytes COMMAND testOvrigValueBytes)

    # What keeps an exception inside an export or a thread.
    add_executable(testOvrigGuard libs/tests/testOvrigGuard.cpp)
    target_include_directories(testOvrigGuard PRIVATE libs/ovrigAbi/guard)
    target_link_libraries(testOvrigGuard PRIVATE ovrigAbi)
    add_test(NAME testOvrigGuard COMMAND testOvrigGuard)

    # Windows finds a DLL beside the executable, so the tests sit with the
    # libraries.
    set_target_properties(testOvrigHeaders testOvrigGraph testOvrigRenderNull
        testOvrigValueBytes PROPERTIES
        RUNTIME_OUTPUT_DIRECTORY ${CMAKE_BINARY_DIR}/ovrig/lib)

    if (_ovrig_with_metal)
        # Needs a Mac's GPU: CI's runners are Linux, so it runs on a
        # developer's Mac (docs/metal.md) as an ordinary test.
        add_executable(smokeOvrigRenderMetal libs/tests/smokeOvrigRenderMetal.mm)
        set_source_files_properties(libs/tests/smokeOvrigRenderMetal.mm
            PROPERTIES COMPILE_OPTIONS "-fobjc-arc")
        target_link_libraries(smokeOvrigRenderMetal PRIVATE ovrigRender
            "-framework AppKit")
        set_target_properties(smokeOvrigRenderMetal PROPERTIES
            RUNTIME_OUTPUT_DIRECTORY ${CMAKE_BINARY_DIR}/ovrig/lib)
        add_test(NAME smokeOvrigRenderMetal COMMAND smokeOvrigRenderMetal
            "${CMAKE_CURRENT_BINARY_DIR}/smokeOvrigRenderMetal")
    endif()

    if (OVRIG_WITH_OVRTX)
        # Needs an RTX GPU: run by hand on one (docs/ovrtx.md), never in CI,
        # which builds without the SDK. Not registered with ctest.
        add_executable(smokeOvrigRenderOvrtx libs/tests/smokeOvrigRenderOvrtx.cpp)
        target_link_libraries(smokeOvrigRenderOvrtx PRIVATE ovrigRender)
        set_target_properties(smokeOvrigRenderOvrtx PROPERTIES
            RUNTIME_OUTPUT_DIRECTORY ${CMAKE_BINARY_DIR}/ovrig/lib)
    endif()

    if (OVRIG_WITH_USD)
        # Drives ovrigScene through its C header only, on the arm example, the
        # picker example, the biped's IK/FK limbs, the space switch example
        # and a small shot for composition arcs.
        add_executable(testOvrigScene libs/tests/testOvrigScene.cpp)
        target_link_libraries(testOvrigScene PRIVATE ovrigScene)
        set_target_properties(testOvrigScene PROPERTIES
            RUNTIME_OUTPUT_DIRECTORY ${CMAKE_BINARY_DIR}/ovrig/lib)
        add_test(NAME testOvrigScene COMMAND testOvrigScene
            "${USDRIG_SOURCE_DIR}/examples/ArmRig.usda"
            "${USDRIG_SOURCE_DIR}/docs/examples/picker.usda"
            "${USDRIG_SOURCE_DIR}/examples/biped/Biped_stack.usda"
            "${USDRIG_SOURCE_DIR}/docs/examples/space_switch.usda"
            "${CMAKE_CURRENT_SOURCE_DIR}/libs/tests/arcs.usda"
            "${CMAKE_CURRENT_SOURCE_DIR}/libs/tests/touch.usda"
            "${USDRIG_SOURCE_DIR}/tests/fixtures/anim_layers.usda"
            "${USDRIG_SOURCE_DIR}/docs/examples/pose_interpolator.usda"
            "${USDRIG_SOURCE_DIR}/examples/ArmShotAnim.usda"
            "${CMAKE_CURRENT_BINARY_DIR}/testOvrigSceneFiles")
        # What an edit leaves unread, against reading everything again. By
        # itself, as it has the biped compiled some twenty times.
        add_test(NAME testOvrigReadAgain COMMAND testOvrigScene again
            "${USDRIG_SOURCE_DIR}/examples/biped/Biped_stack.usda"
            "${CMAKE_CURRENT_BINARY_DIR}/testOvrigReadAgainFiles")
        # The control wires of every frame, against reading them all again.
        add_test(NAME testOvrigWires COMMAND testOvrigScene wires
            "${CMAKE_CURRENT_BINARY_DIR}/testOvrigWiresFiles")
        # The one test that reads what the scene library authored back
        # through OpenUSD's own UsdGeomSubset, and the other way about.
        add_executable(testOvrigSubsets libs/tests/testOvrigSubsets.cpp)
        target_link_libraries(testOvrigSubsets PRIVATE ovrigScene tf vt sdf usd usdGeom)
        set_target_properties(testOvrigSubsets PROPERTIES
            RUNTIME_OUTPUT_DIRECTORY ${CMAKE_BINARY_DIR}/ovrig/lib)
        add_test(NAME testOvrigSubsets COMMAND testOvrigSubsets
            "${CMAKE_CURRENT_BINARY_DIR}/testOvrigSubsetsFiles")
        # The materials a mesh and its subsets are bound to, through the C
        # header only.
        add_executable(testOvrigMaterials libs/tests/testOvrigMaterials.cpp)
        target_link_libraries(testOvrigMaterials PRIVATE ovrigScene)
        set_target_properties(testOvrigMaterials PROPERTIES
            RUNTIME_OUTPUT_DIRECTORY ${CMAKE_BINARY_DIR}/ovrig/lib)
        add_test(NAME testOvrigMaterials COMMAND testOvrigMaterials
            "${CMAKE_CURRENT_BINARY_DIR}/testOvrigMaterialsFiles")
        # Strokes on points, painted weights and a skin influence, through
        # the C header only; run by hand with a sheet's side after the folder
        # it says what each part of one costs.
        add_executable(testOvrigSculpt libs/tests/testOvrigSculpt.cpp)
        target_link_libraries(testOvrigSculpt PRIVATE ovrigScene)
        set_target_properties(testOvrigSculpt PROPERTIES
            RUNTIME_OUTPUT_DIRECTORY ${CMAKE_BINARY_DIR}/ovrig/lib)
        add_test(NAME testOvrigSculpt COMMAND testOvrigSculpt
            "${CMAKE_CURRENT_BINARY_DIR}/testOvrigSculptFiles")
        # Every kind of step taken back and put back, against what it wrote.
        add_test(NAME testOvrigRedo COMMAND testOvrigSculpt redo
            "${CMAKE_CURRENT_BINARY_DIR}/testOvrigRedoFiles")
        # Every value type Sdf has, both ways; it asks Sdf for the list, so
        # a type a newer OpenUSD brings is missed by no editor.
        add_executable(testOvrigValues libs/tests/testOvrigValues.cpp)
        target_link_libraries(testOvrigValues PRIVATE ovrigScene tf vt sdf)
        set_target_properties(testOvrigValues PROPERTIES
            RUNTIME_OUTPUT_DIRECTORY ${CMAKE_BINARY_DIR}/ovrig/lib)
        add_test(NAME testOvrigValues COMMAND testOvrigValues
            "${CMAKE_CURRENT_BINARY_DIR}/testOvrigValuesFiles")
        # The Metal backend's scene store reads USD in plain C++, so what it
        # does with a value under a hand is tested on any platform whose
        # OpenUSD came with OpenSubdiv's headers.
        get_target_property(_ovrig_osd_near pxOsd LOCATION)
        get_filename_component(_ovrig_osd_near "${_ovrig_osd_near}" DIRECTORY)
        find_library(OVRIG_OSD_LIBRARY NAMES osdCPU HINTS "${_ovrig_osd_near}")
        get_target_property(_ovrig_osd_includes pxOsd INTERFACE_INCLUDE_DIRECTORIES)
        find_path(OVRIG_OSD_INCLUDE opensubdiv/far/primvarRefiner.h
            HINTS ${_ovrig_osd_includes} "${_ovrig_osd_near}/../include")
        if (OVRIG_OSD_LIBRARY AND OVRIG_OSD_INCLUDE)
            add_executable(testOvrigHeldValues libs/tests/testOvrigHeldValues.cpp
                libs/ovrigRender/backends/metal/sceneData.cpp
                libs/ovrigRender/backends/metal/heldValues.cpp)
            target_include_directories(testOvrigHeldValues PRIVATE
                libs/ovrigRender/src libs/ovrigRender/include ${OVRIG_OSD_INCLUDE})
            target_link_libraries(testOvrigHeldValues PRIVATE ovrigAbi
                arch tf gf vt sdf usd usdGeom usdShade usdLux geomUtil pxOsd
                ${OVRIG_OSD_LIBRARY})
            # OpenSubdiv's headers use M_PI, which MSVC hides by default.
            target_compile_definitions(testOvrigHeldValues PRIVATE _USE_MATH_DEFINES)
            set_target_properties(testOvrigHeldValues PROPERTIES
                RUNTIME_OUTPUT_DIRECTORY ${CMAKE_BINARY_DIR}/ovrig/lib)
            add_test(NAME testOvrigHeldValues COMMAND testOvrigHeldValues
                "${CMAKE_CURRENT_BINARY_DIR}/testOvrigHeldValuesFiles")
        else()
            message(STATUS "ovRig: no OpenSubdiv beside OpenUSD, so testOvrigHeldValues is not built")
        endif()
        if (OVRIG_WITH_OVLIVE)
            # One participant of a real session, for a run by hand against
            # a Live Edit service (docs/architecture.md). Not registered
            # with ctest, which has no service.
            add_executable(smokeOvrigLiveSession libs/tests/smokeOvrigLiveSession.cpp)
            target_link_libraries(smokeOvrigLiveSession PRIVATE ovrigLive ovrigScene)
            set_target_properties(smokeOvrigLiveSession PROPERTIES
                RUNTIME_OUTPUT_DIRECTORY ${CMAKE_BINARY_DIR}/ovrig/lib)
        endif()
    endif()

endif()
