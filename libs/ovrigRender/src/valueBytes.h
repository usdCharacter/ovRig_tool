// A value's numbers as a scene store keeps them: the bytes, element type and
// role of its Sdf value type. No SDK and no OpenUSD in here, so the tests run
// where neither is. Private to ovrigRender.
#ifndef OVRIG_RENDER_VALUE_BYTES_H
#define OVRIG_RENDER_VALUE_BYTES_H

#include "backend.h"

#include <cstdint>
#include <string>
#include <vector>

namespace ovrig::render {

struct PackedValue {
    enum class Kind { Float, Int, UInt, Bool, Token };
    enum class Role {
        None,
        Point,
        Vector,
        Normal,
        Color,
        TexCoord,
        Quaternion, // the real part last, as Gf and ovstage store it
        Matrix,
        Frame,
        TimeCode
    };

    Kind kind = Kind::Float;
    uint8_t bits = 32;
    uint16_t lanes = 1; // numbers an element
    Role role = Role::None;
    bool array = false;
    size_t rows = 0;                 // elements
    std::vector<uint8_t> bytes;      // empty for tokens
    std::vector<std::string> tokens; // one a row, for Kind::Token
};

// Packs a value as its type is stored. False for text and asset paths, which
// a store may resolve or pin to a form of its own, and for numbers that do not
// fill whole elements; the caller then has the stage read again.
bool PackValue(const ValueWrite &value, PackedValue *out);

} // namespace ovrig::render

#endif // OVRIG_RENDER_VALUE_BYTES_H
