// The end of the process -- see ovrig_scene_end_process.
#include "ovrig/scene.h"

#include "ovrig/guard.h"

#include <cstdio>
#include <cstdlib>

#if defined(_WIN32)
#define WIN32_LEAN_AND_MEAN
#define NOMINMAX
#include <windows.h>
#endif

// Nobody is left to ask for the last error.
#define OVRIG_TELL(message)                                                    \
    std::fprintf(stderr, "ovrig: %s\n", (message).c_str())

extern "C" void
ovrig_scene_end_process(int32_t code)
try {
    std::fflush(nullptr);
#if defined(_WIN32)
    // Every other way out has the libraries told, after their threads ended.
    TerminateProcess(GetCurrentProcess(), UINT(code));
#endif
    std::_Exit(code);
}
OVRIG_GUARD_VOID
