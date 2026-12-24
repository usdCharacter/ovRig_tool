// How a value under a hand is laid out for a scene store with no USD: the
// element type, the role and the bytes of each Sdf type.
#include "../ovrigRender/src/valueBytes.h"

#include <cmath>
#include <cstdio>
#include <cstring>
#include <limits>
#include <string>
#include <vector>

using ovrig::render::PackedValue;
using ovrig::render::PackValue;
using ovrig::render::ValueWrite;

namespace {

int gFailures = 0;

void
Check(bool ok, const std::string &what)
{
    if (!ok) {
        std::fprintf(stderr, "FAIL: %s\n", what.c_str());
        ++gFailures;
    }
}

bool
Pack(const std::string &type, const std::vector<double> &numbers,
     PackedValue *out)
{
    ValueWrite value;
    value.typeName = type;
    value.numbers = numbers.data();
    value.numberCount = numbers.size();
    return PackValue(value, out);
}

template <typename T>
std::vector<T>
As(const PackedValue &value)
{
    std::vector<T> out(value.bytes.size() / sizeof(T));
    std::memcpy(out.data(), value.bytes.data(), out.size() * sizeof(T));
    return out;
}

uint16_t
Half(double number)
{
    PackedValue packed;
    return Pack("half", {number}, &packed) ? As<uint16_t>(packed)[0]
                                           : uint16_t(0xffff);
}

} // namespace

int
main()
{
    using Kind = PackedValue::Kind;
    using Role = PackedValue::Role;
    PackedValue packed;

    Check(Pack("float", {2.5}, &packed) && packed.kind == Kind::Float &&
              packed.bits == 32 && packed.lanes == 1 && !packed.array &&
              packed.rows == 1 && As<float>(packed)[0] == 2.5f,
          "a float");
    Check(Pack("color3f", {0.25, 0.5, 1}, &packed) && packed.lanes == 3 &&
              packed.role == Role::Color && packed.rows == 1 &&
              As<float>(packed)[1] == 0.5f,
          "a colour");
    Check(Pack("color3f[]", {1, 0, 0, 0, 1, 0}, &packed) && packed.array &&
              packed.rows == 2 && packed.bytes.size() == 24,
          "an array of colours");
    Check(Pack("point3f[]", {}, &packed) && packed.rows == 0,
          "an empty array");
    Check(Pack("double3", {1, 2, 3}, &packed) && packed.bits == 64 &&
              packed.role == Role::None && As<double>(packed)[2] == 3.0,
          "a double3");
    std::vector<double> matrix(16, 0.0);
    matrix[12] = 7;
    Check(Pack("matrix4d", matrix, &packed) && packed.lanes == 16 &&
              packed.role == Role::Matrix && As<double>(packed)[12] == 7.0,
          "a matrix, row by row");
    Check(Pack("bool", {1}, &packed) && packed.kind == Kind::Bool &&
              packed.bytes == std::vector<uint8_t>{1},
          "a flag");

    // A pad's number can be past what the type holds.
    Check(Pack("int", {4e12}, &packed) &&
              As<int32_t>(packed)[0] == std::numeric_limits<int32_t>::max(),
          "an int past its end");
    Check(Pack("uchar", {-3}, &packed) && packed.bytes[0] == 0,
          "an unsigned number below zero");
    Check(Pack("int64[]", {-2, 1e19}, &packed) &&
              As<int64_t>(packed)[0] == -2 &&
              As<int64_t>(packed)[1] == std::numeric_limits<int64_t>::max(),
          "an int64 past its end");

    Check(Half(1.0) == 0x3c00 && Half(-2.0) == 0xc000 &&
              Half(0.5) == 0x3800 && Half(65504.0) == 0x7bff &&
              Half(65520.0) == 0x7c00 && Half(0.0) == 0,
          "halves");
    Check(Half(std::ldexp(1.0, -14)) == 0x0400 &&
              Half(std::ldexp(1.0, -24)) == 0x0001 &&
              Half(1.0 / 3.0) == 0x3555 && Half(2047.0 / 1024.0) == 0x3fff,
          "small halves and rounding");
    Check(Half(4095.0 / 2048.0) == 0x4000, "a half that rounds up a power");

    ValueWrite token;
    token.typeName = "token";
    token.texts = {"invisible"};
    Check(PackValue(token, &packed) && packed.kind == Kind::Token &&
              packed.rows == 1 && packed.tokens[0] == "invisible",
          "a token");
    token.typeName = "token[]";
    token.texts = {"a", "", "c"};
    Check(PackValue(token, &packed) && packed.array && packed.rows == 3,
          "an array of tokens");

    // Roles, for a store that tells them apart from plain vectors.
    Check(Pack("normal3f[]", {0, 0, 1, 0, 1, 0}, &packed) &&
              packed.role == Role::Normal && packed.rows == 2,
          "normals");
    Check(Pack("vector3h", {0, 0, 1}, &packed) && packed.bits == 16 &&
              packed.role == Role::Vector && packed.lanes == 3,
          "a vector");
    Check(Pack("texCoord2f[]", {0, 1, 0.5, 0.25}, &packed) &&
              packed.role == Role::TexCoord && packed.lanes == 2 &&
              As<float>(packed)[2] == 0.5f,
          "texture coordinates");
    Check(Pack("timecode", {24}, &packed) && packed.bits == 64 &&
              packed.role == Role::TimeCode,
          "a time code");
    Check(Pack("frame4d", matrix, &packed) && packed.role == Role::Frame &&
              packed.lanes == 16,
          "a frame");
    // The real part comes first and is stored last.
    Check(Pack("quatf[]", {1, 2, 3, 4, 5, 6, 7, 8}, &packed) &&
              packed.role == Role::Quaternion && packed.rows == 2 &&
              As<float>(packed) == std::vector<float>{2, 3, 4, 1, 6, 7, 8, 5},
          "quaternions");

    // Text is left to the stage.
    for (const char *type : {"string", "asset", "asset[]", ""}) {
        Check(!Pack(type, {0, 0, 0, 0}, &packed),
              std::string("no guess at ") + type);
    }
    Check(!Pack("float3", {1, 2}, &packed) && !Pack("float", {1, 2}, &packed) &&
              !Pack("float3[]", {1, 2, 3, 4}, &packed),
          "numbers that fill no whole element");

    if (gFailures) {
        std::fprintf(stderr, "%d checks failed\n", gFailures);
        return 1;
    }
    std::puts("testOvrigValueBytes: ok");
    return 0;
}
