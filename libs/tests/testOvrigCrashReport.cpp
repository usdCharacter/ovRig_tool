// crashReport.h, by crashing: this program starts itself once for each kind of
// death and reads what the dying copy said.
#include "crashReport.h"

#include <cstdio>
#include <cstring>
#include <stdexcept>
#include <string>
#include <thread>

#ifdef _WIN32
#define popen _popen
#define pclose _pclose
#endif

namespace {

[[noreturn]] void
Die(const std::string &how)
{
    ovrigTest::InstallCrashReport();
    ovrigTest::gLastCheck = "the check before";
    const auto fault = [] {
        volatile int *volatile nowhere = nullptr;
        *nowhere = 1;
    };
    if (how == "fault") {
        fault();
    } else if (how == "worker") {
        std::thread(fault).join();
    }
    throw std::runtime_error("the reason");
}

int
Expect(const char *self, const char *how, const char *said)
{
    // cmd drops the outer pair of quotes and keeps the inner one.
    const std::string command =
#ifdef _WIN32
        "\"\"" + std::string(self) + "\" " + how + " 2>&1\"";
#else
        "'" + std::string(self) + "' " + how + " 2>&1";
#endif
    FILE *pipe = popen(command.c_str(), "r");
    if (!pipe) {
        std::fprintf(stderr, "FAIL: %s does not start\n", command.c_str());
        return 1;
    }
    std::string text;
    char part[512];
    while (const size_t count = std::fread(part, 1, sizeof(part), pipe)) {
        text.append(part, count);
    }
    const int status = pclose(pipe);
    int failures = 0;
    for (const char *want :
         {said, "after the check: the check before", "testOvrigCrashReport"}) {
        if (text.find(want) == std::string::npos) {
            std::fprintf(stderr, "FAIL: %s does not say \"%s\":\n%s\n", how,
                         want, text.c_str());
            ++failures;
        }
    }
    if (status == 0) {
        std::fprintf(stderr, "FAIL: %s ends as if nothing happened\n", how);
        ++failures;
    }
    return failures;
}

} // namespace

int
main(int argc, char **argv)
{
    if (argc > 1) {
        Die(argv[1]);
    }
#ifdef _WIN32
    const char *const fault = "FAULT 0xc0000005";
#else
    const char *const fault = "a bad memory access";
#endif
    return Expect(argv[0], "fault", fault) + Expect(argv[0], "worker", fault) +
                   Expect(argv[0], "throw", "UNCAUGHT: the reason")
               ? 1
               : 0;
}
