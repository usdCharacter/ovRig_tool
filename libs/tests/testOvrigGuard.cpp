// ovrig/guard.h: what an export returns and says when it throws, and that a
// thread that throws ends alone.
#include "ovrig/guard.h"

#include <atomic>
#include <cstdio>
#include <stdexcept>
#include <string>

namespace {

std::string tTold;
int failures = 0;

void
Check(bool condition, const char *what)
{
    if (!condition) {
        std::printf("FAIL: %s\n", what);
        ++failures;
    }
}

} // namespace

#define OVRIG_TELL(message) tTold = message

extern "C" {

ovrig_status_t
ThrowStatus(bool throws)
try {
    if (throws) {
        throw std::runtime_error("no such pose");
    }
    return OVRIG_OK;
}
OVRIG_GUARD

bool
ThrowBool(void)
try {
    throw 7;
}
OVRIG_GUARD

ovrig_str_t
ThrowText(void)
try {
    throw std::bad_alloc();
}
OVRIG_GUARD

uint32_t
ThrowCount(void)
try {
    throw std::logic_error("count");
}
OVRIG_GUARD

void
ThrowNothing(void)
try {
    throw std::logic_error("closing");
}
OVRIG_GUARD_VOID

} // extern "C"

int
main()
{
    Check(ThrowStatus(false) == OVRIG_OK && tTold.empty(),
          "nothing is told of an export that does not throw");
    Check(ThrowStatus(true) == OVRIG_ERROR, "an export that throws refuses");
    Check(tTold == "ThrowStatus: no such pose", "and says where and why");
    Check(!ThrowBool() && tTold == "ThrowBool: an unknown exception",
          "whatever it throws");
    const ovrig_str_t text = ThrowText();
    Check(!text.data && !text.size, "a text is empty");
    Check(ThrowCount() == 0, "a count is 0");
    ThrowNothing();
    Check(tTold == "ThrowNothing: closing", "one that returns nothing says it");

    std::atomic<bool> ran{false};
    ovrig::Thread("the test's thread", [&] {
        ran = true;
        throw std::runtime_error("is meant to throw");
    }).join();
    Check(ran, "a thread that throws ends alone");
    Check(!ovrig::Contained("the test", [] { throw 1; }) &&
              ovrig::Contained("the test", [] {}),
          "Contained says whether it threw");
    std::printf(failures ? "testOvrigGuard: %d failure(s)\n"
                         : "testOvrigGuard: OK\n",
                failures);
    return failures ? 1 : 0;
}
