#include "crashReport.h"

#include <csignal>
#include <cstdio>
#include <cstdlib>
#include <exception>

#ifdef _WIN32
#ifndef NOMINMAX
#define NOMINMAX
#endif
#ifndef WIN32_LEAN_AND_MEAN
#define WIN32_LEAN_AND_MEAN
#endif
#include <windows.h>
// windows.h first.
#include <dbghelp.h>
#else
#include <execinfo.h>
#endif

namespace ovrigTest {

const char *volatile gLastCheck = "none yet";

namespace {

constexpr int kMost = 48;

#ifdef _WIN32
// The calls that led to a fault, from the registers it left. A call through a
// bad pointer has no code at its address, which ends an ordinary walk at
// once; its caller is still on top of the stack.
int
CallsAt(CONTEXT at, void **calls)
{
    int count = 0;
    while (count < kMost && at.Rip) {
        calls[count++] = reinterpret_cast<void *>(at.Rip);
        DWORD64 base = 0;
        if (PRUNTIME_FUNCTION entry =
                RtlLookupFunctionEntry(at.Rip, &base, nullptr)) {
            void *data = nullptr;
            DWORD64 frame = 0;
            RtlVirtualUnwind(UNW_FLAG_NHANDLER, base, at.Rip, entry, &at, &data,
                             &frame, nullptr);
            continue;
        }
        SIZE_T got = 0;
        DWORD64 caller = 0;
        if (!ReadProcessMemory(GetCurrentProcess(),
                               reinterpret_cast<void *>(at.Rsp), &caller,
                               sizeof(caller), &got) ||
            got != sizeof(caller)) {
            break;
        }
        at.Rip = caller;
        at.Rsp += sizeof(caller);
    }
    return count;
}
#endif

// The calls on this thread, innermost first, or those that led to a fault.
// Without debug information a name is the nearest exported one, so read the
// offset beside it too.
void
PrintCalls(const void *fault = nullptr)
{
    void *calls[kMost];
#ifdef _WIN32
    const int count = fault
                          ? CallsAt(*static_cast<const CONTEXT *>(fault), calls)
                          : CaptureStackBackTrace(0, kMost, calls, nullptr);
    const HANDLE process = GetCurrentProcess();
    SymSetOptions(SYMOPT_UNDNAME | SYMOPT_DEFERRED_LOADS);
    SymInitialize(process, nullptr, TRUE);
    for (int i = 0; i < count; ++i) {
        const DWORD64 address = reinterpret_cast<DWORD64>(calls[i]);
        HMODULE module = nullptr;
        char file[MAX_PATH] = "?";
        if (GetModuleHandleExA(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS |
                                   GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
                               static_cast<const char *>(calls[i]), &module)) {
            GetModuleFileNameA(module, file, MAX_PATH);
        }
        alignas(SYMBOL_INFO) char room[sizeof(SYMBOL_INFO) + 512] = {};
        SYMBOL_INFO *symbol = reinterpret_cast<SYMBOL_INFO *>(room);
        symbol->SizeOfStruct = sizeof(SYMBOL_INFO);
        symbol->MaxNameLen = 512;
        DWORD64 past = 0;
        const bool named = SymFromAddr(process, address, &past, symbol) != 0;
        std::fprintf(stderr, "  %s+0x%llx %s+0x%llx\n", file,
                     static_cast<unsigned long long>(
                         address - reinterpret_cast<DWORD64>(module)),
                     named ? symbol->Name : "?",
                     static_cast<unsigned long long>(past));
    }
#else
    (void)fault;
    std::fflush(stderr);
    backtrace_symbols_fd(calls, backtrace(calls, kMost), 2);
#endif
}

extern "C" void
OvrigTestOnSignal(int signal)
{
    std::signal(signal, SIG_DFL);
    std::fprintf(stderr, "CRASH after the check: %s\n",
                 static_cast<const char *>(gLastCheck));
    std::fprintf(stderr, "  %s\n",
                 signal == SIGSEGV   ? "a bad memory access (SIGSEGV)"
                 : signal == SIGABRT ? "the program gave up (SIGABRT)"
                 : signal == SIGFPE  ? "a bad arithmetic operation (SIGFPE)"
                                     : "a signal");
    PrintCalls();
    std::fflush(stderr);
    std::raise(signal);
}

#ifdef _WIN32
// Any thread's hardware fault. The signals above are the C runtime's own and
// see only the main thread's, so a worker's would end the test with no word.
LONG CALLBACK
OnFault(EXCEPTION_POINTERS *fault)
{
    const DWORD code = fault->ExceptionRecord->ExceptionCode;
    if (code != EXCEPTION_ACCESS_VIOLATION && code != EXCEPTION_IN_PAGE_ERROR &&
        code != EXCEPTION_ILLEGAL_INSTRUCTION &&
        code != EXCEPTION_INT_DIVIDE_BY_ZERO &&
        code != EXCEPTION_STACK_OVERFLOW) {
        return EXCEPTION_CONTINUE_SEARCH;
    }
    // Once: a fault while printing must not start over.
    static volatile LONG said = 0;
    if (InterlockedExchange(&said, 1)) {
        return EXCEPTION_CONTINUE_SEARCH;
    }
    const EXCEPTION_RECORD &record = *fault->ExceptionRecord;
    std::fprintf(
        stderr,
        "FAULT 0x%08lx on thread %lu at %p, touching 0x%llx, after "
        "the check: %s\n",
        code, GetCurrentThreadId(), record.ExceptionAddress,
        record.NumberParameters > 1
            ? static_cast<unsigned long long>(record.ExceptionInformation[1])
            : 0ull,
        static_cast<const char *>(gLastCheck));
    // What the bad address was read from is often still in a register.
    const CONTEXT &at = *fault->ContextRecord;
    std::fprintf(stderr,
                 "  rax %llx rbx %llx rcx %llx rdx %llx rsi %llx rdi %llx\n"
                 "  r8 %llx r9 %llx r10 %llx r11 %llx r12 %llx r13 %llx\n"
                 "  r14 %llx r15 %llx rbp %llx rsp %llx\n",
                 at.Rax, at.Rbx, at.Rcx, at.Rdx, at.Rsi, at.Rdi, at.R8, at.R9,
                 at.R10, at.R11, at.R12, at.R13, at.R14, at.R15, at.Rbp,
                 at.Rsp);
    // A full stack has no room to walk itself.
    if (code != EXCEPTION_STACK_OVERFLOW) {
        PrintCalls(&at);
    }
    std::fflush(stderr);
    return EXCEPTION_CONTINUE_SEARCH;
}
#endif

// An exception nothing caught, by name, before it becomes a SIGABRT.
void
OnUncaught()
{
    if (const std::exception_ptr error = std::current_exception()) {
        try {
            std::rethrow_exception(error);
        } catch (const std::exception &e) {
            std::fprintf(stderr, "UNCAUGHT: %s\n", e.what());
        } catch (...) {
            std::fprintf(stderr, "UNCAUGHT: not a std::exception\n");
        }
    }
    std::abort();
}

} // namespace

void
InstallCrashReport()
{
    std::signal(SIGSEGV, OvrigTestOnSignal);
    std::signal(SIGABRT, OvrigTestOnSignal);
    std::signal(SIGFPE, OvrigTestOnSignal);
    std::set_terminate(OnUncaught);
#ifdef _WIN32
    AddVectoredExceptionHandler(1, OnFault);
#else
    // The first call loads its library, which a crash is no time for.
    void *one[1];
    backtrace(one, 1);
#endif
}

} // namespace ovrigTest
