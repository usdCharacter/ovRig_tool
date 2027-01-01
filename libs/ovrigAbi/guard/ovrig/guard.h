// What stands between ovRig's C++ and the C callers of its libraries: an
// exception that leaves an export, a thread or an SDK's callback ends the
// application, and with it the work that was not saved.
//
//     ovrig_status_t
//     ovrig_thing_do(ovrig_thing_t *thing)
//     try {
//         ...
//     }
//     OVRIG_GUARD
//
// The library defines OVRIG_TELL(message), which keeps the message for its
// last_error call. tools/check_layers.py lists every export without a guard, and
// every thread that is not begun with ovrig::Thread.
#ifndef OVRIG_GUARD_H
#define OVRIG_GUARD_H

#include "ovrig/abi.h"

#include <cstdio>
#include <exception>
#include <string>
#include <thread>
#include <type_traits>
#include <utility>

namespace ovrig {

// Says what is being caught, and where. In a catch block only.
inline std::string
Thrown(const char *where) noexcept
{
    try {
        try {
            throw;
        } catch (const std::exception &error) {
            return std::string(where) + ": " + error.what();
        } catch (...) {
            return std::string(where) + ": an unknown exception";
        }
    } catch (...) {
        return std::string(); // no memory to say it with
    }
}

// OVRIG_ERROR from an export that returns a status, else nothing: false, 0,
// an empty string or a null pointer.
struct Refused {
    template <class T> operator T() const noexcept
    {
        if constexpr (std::is_same_v<T, ovrig_status_t>) {
            return OVRIG_ERROR;
        } else {
            return T{};
        }
    }
};

// Runs the body of a thread, or of a callback from an SDK. Returns false, with
// a line on stderr, when it threw.
template <class Fn>
bool
Contained(const char *where, Fn &&fn) noexcept
{
    try {
        fn();
        return true;
    } catch (...) {
        std::fprintf(stderr, "ovrig: %s\n", Thrown(where).c_str());
        return false;
    }
}

// A thread whose body is contained.
template <class Fn>
std::thread
Thread(const char *where, Fn &&fn)
{
    return std::thread(
        [where, fn = std::forward<Fn>(fn)]() mutable { Contained(where, fn); });
}

} // namespace ovrig

#define OVRIG_GUARD                                                            \
    catch (...)                                                                \
    {                                                                          \
        OVRIG_TELL(ovrig::Thrown(__func__));                                   \
        return ovrig::Refused{};                                               \
    }

// The same for an export that returns nothing.
#define OVRIG_GUARD_VOID                                                       \
    catch (...)                                                                \
    {                                                                          \
        OVRIG_TELL(ovrig::Thrown(__func__));                                   \
    }

#endif // OVRIG_GUARD_H
