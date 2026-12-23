// What a C++ test prints when it dies: the kind of fault, the last check it
// reached and the calls that led there. A rare crash gets one chance to say
// where it was, often on a machine with no debugger.
#pragma once

namespace ovrigTest {

// The last check reached.
extern const char *volatile gLastCheck;

// Call first thing in main.
void InstallCrashReport();

} // namespace ovrigTest
