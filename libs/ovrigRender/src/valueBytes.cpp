#include "valueBytes.h"

#include <algorithm>
#include <cmath>
#include <cstring>
#include <limits>
#include <map>

namespace ovrig::render {
namespace {

using Kind = PackedValue::Kind;
using Role = PackedValue::Role;

struct Layout {
    Kind kind;
    uint8_t bits;
    uint16_t lanes;
    Role role;
};

const std::map<std::string, Layout> &
Layouts()
{
    static const std::map<std::string, Layout> layouts = [] {
        std::map<std::string, Layout> all{
            {"bool", {Kind::Bool, 8, 1, Role::None}},
            {"uchar", {Kind::UInt, 8, 1, Role::None}},
            {"int", {Kind::Int, 32, 1, Role::None}},
            {"uint", {Kind::UInt, 32, 1, Role::None}},
            {"int64", {Kind::Int, 64, 1, Role::None}},
            {"uint64", {Kind::UInt, 64, 1, Role::None}},
            {"token", {Kind::Token, 64, 1, Role::None}},
            {"matrix2d", {Kind::Float, 64, 4, Role::Matrix}},
            {"matrix3d", {Kind::Float, 64, 9, Role::Matrix}},
            {"matrix4d", {Kind::Float, 64, 16, Role::Matrix}},
            {"frame4d", {Kind::Float, 64, 16, Role::Frame}},
            {"timecode", {Kind::Float, 64, 1, Role::TimeCode}},
        };
        const struct {
            const char *name;
            const char *suffix;
            uint8_t bits;
        } reals[] = {{"half", "h", 16}, {"float", "f", 32}, {"double", "d", 64}};
        for (const auto &real : reals) {
            const std::string name(real.name);
            const std::string suffix(real.suffix);
            all[name] = {Kind::Float, real.bits, 1, Role::None};
            for (uint16_t n = 2; n <= 4; ++n) {
                all[name + std::to_string(n)] = {Kind::Float, real.bits, n,
                                                 Role::None};
            }
            all["point3" + suffix] = {Kind::Float, real.bits, 3, Role::Point};
            all["vector3" + suffix] = {Kind::Float, real.bits, 3, Role::Vector};
            all["normal3" + suffix] = {Kind::Float, real.bits, 3, Role::Normal};
            all["texCoord2" + suffix] = {Kind::Float, real.bits, 2,
                                         Role::TexCoord};
            all["texCoord3" + suffix] = {Kind::Float, real.bits, 3,
                                         Role::TexCoord};
            all["quat" + suffix] = {Kind::Float, real.bits, 4,
                                    Role::Quaternion};
            all["color3" + suffix] = {Kind::Float, real.bits, 3, Role::Color};
            all["color4" + suffix] = {Kind::Float, real.bits, 4, Role::Color};
        }
        for (uint16_t n = 2; n <= 4; ++n) {
            all["int" + std::to_string(n)] = {Kind::Int, 32, n, Role::None};
        }
        return all;
    }();
    return layouts;
}

// Nearest half, ties to even; what is past its range is infinite.
uint16_t
ToHalf(double number)
{
    const float value = float(number);
    uint32_t raw;
    std::memcpy(&raw, &value, sizeof(raw));
    const uint16_t sign = uint16_t((raw >> 16) & 0x8000u);
    if (std::isnan(value)) {
        return uint16_t(sign | 0x7e00u);
    }
    const double size = std::fabs(double(value));
    if (size >= 65520.0) {
        return uint16_t(sign | 0x7c00u);
    }
    if (size < std::ldexp(1.0, -14)) { // subnormal, in steps of 2^-24
        return uint16_t(sign | uint16_t(std::nearbyint(std::ldexp(size, 24))));
    }
    int exponent = 0;
    const double part = std::frexp(size, &exponent); // [0.5, 1)
    // 1.f in steps of 2^-10; rounding up to 2.0 carries into the exponent.
    const uint32_t steps = uint32_t(std::nearbyint(std::ldexp(part, 11)));
    return uint16_t(sign + (uint32_t(exponent + 13) << 10) + steps);
}

// A whole number inside T: a pad's double can be past either end.
template <typename T>
T
Whole(double number)
{
    if (std::isnan(number)) {
        return T(0);
    }
    const double low = double(std::numeric_limits<T>::lowest());
    const double high = double(std::numeric_limits<T>::max());
    const double whole = std::nearbyint(number);
    if (whole <= low) {
        return std::numeric_limits<T>::lowest();
    }
    return whole >= high ? std::numeric_limits<T>::max() : T(whole);
}

template <typename T, typename Convert>
void
Fill(const double *numbers, size_t count, std::vector<uint8_t> *bytes,
     Convert convert)
{
    bytes->resize(count * sizeof(T));
    uint8_t *to = bytes->data();
    for (size_t i = 0; i < count; ++i, to += sizeof(T)) {
        const T value = convert(numbers[i]);
        std::memcpy(to, &value, sizeof(T));
    }
}

} // namespace

bool
PackValue(const ValueWrite &value, PackedValue *out)
{
    std::string type = value.typeName;
    const bool array =
        type.size() > 2 && type.compare(type.size() - 2, 2, "[]") == 0;
    if (array) {
        type.resize(type.size() - 2);
    }
    const auto found = Layouts().find(type);
    if (found == Layouts().end()) {
        return false;
    }
    const Layout &layout = found->second;
    *out = PackedValue{};
    out->kind = layout.kind;
    out->bits = layout.bits;
    out->lanes = layout.lanes;
    out->role = layout.role;
    out->array = array;
    if (layout.kind == Kind::Token) {
        out->tokens = value.texts;
        out->rows = value.texts.size();
        return array || out->rows == 1;
    }
    const size_t count = value.numberCount;
    if (count % layout.lanes != 0) {
        return false;
    }
    out->rows = count / layout.lanes;
    if (!array && out->rows != 1) {
        return false;
    }
    const double *from = value.numbers;
    std::vector<double> turned;
    if (layout.role == Role::Quaternion) {
        // They cross with the real part first.
        turned.assign(from, from + count);
        for (size_t i = 0; i < count; i += 4) {
            std::rotate(turned.begin() + i, turned.begin() + i + 1,
                        turned.begin() + i + 4);
        }
        from = turned.data();
    }
    switch (layout.kind) {
    case Kind::Float:
        if (layout.bits == 16) {
            Fill<uint16_t>(from, count, &out->bytes, ToHalf);
        } else if (layout.bits == 32) {
            Fill<float>(from, count, &out->bytes,
                        [](double v) { return float(v); });
        } else {
            Fill<double>(from, count, &out->bytes, [](double v) { return v; });
        }
        break;
    case Kind::Int:
        if (layout.bits == 32) {
            Fill<int32_t>(from, count, &out->bytes, Whole<int32_t>);
        } else {
            Fill<int64_t>(from, count, &out->bytes, Whole<int64_t>);
        }
        break;
    case Kind::UInt:
        if (layout.bits == 8) {
            Fill<uint8_t>(from, count, &out->bytes, Whole<uint8_t>);
        } else if (layout.bits == 32) {
            Fill<uint32_t>(from, count, &out->bytes, Whole<uint32_t>);
        } else {
            Fill<uint64_t>(from, count, &out->bytes, Whole<uint64_t>);
        }
        break;
    case Kind::Bool:
        Fill<uint8_t>(from, count, &out->bytes,
                      [](double v) { return uint8_t(v != 0.0); });
        break;
    case Kind::Token:
        break;
    }
    return true;
}

} // namespace ovrig::render
