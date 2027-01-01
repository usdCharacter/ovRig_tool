#include "values.h"

#include "pxr/base/gf/half.h"
#include "pxr/base/gf/matrix2d.h"
#include "pxr/base/gf/matrix3d.h"
#include "pxr/base/gf/quatd.h"
#include "pxr/base/gf/quatf.h"
#include "pxr/base/gf/quath.h"
#include "pxr/base/gf/vec2d.h"
#include "pxr/base/gf/vec2f.h"
#include "pxr/base/gf/vec2h.h"
#include "pxr/base/gf/vec2i.h"
#include "pxr/base/gf/vec3d.h"
#include "pxr/base/gf/vec3f.h"
#include "pxr/base/gf/vec3h.h"
#include "pxr/base/gf/vec3i.h"
#include "pxr/base/gf/vec4d.h"
#include "pxr/base/gf/vec4f.h"
#include "pxr/base/gf/vec4h.h"
#include "pxr/base/gf/vec4i.h"
#include "pxr/base/tf/errorMark.h"
#include "pxr/base/tf/fileUtils.h"
#include "pxr/base/tf/pathUtils.h"
#include "pxr/base/tf/stringUtils.h"
#include "pxr/base/vt/array.h"
#include "pxr/base/vt/types.h"
#include "pxr/usd/sdf/assetPath.h"
#include "pxr/usd/sdf/pathExpression.h"
#include "pxr/usd/sdf/schema.h"
#include "pxr/usd/sdf/timeCode.h"
#include "pxr/usd/sdf/types.h"
#include "pxr/usd/usd/attributeLimits.h"
#include "pxr/usd/usdGeom/xformOp.h"
#include "pxr/usd/usdGeom/xformable.h"

#include "rigExecSchema/schemaTokens.h"

#include <algorithm>
#include <array>
#include <cmath>
#include <limits>
#include <type_traits>

namespace ovrig {

namespace {

// ---- One element of each numeric type as numbers --------------------------

template <typename S>
S
Narrow(double v)
{
    if constexpr (std::is_same_v<S, bool>) {
        return v >= 0.5;
    } else if constexpr (std::is_same_v<S, SdfTimeCode>) {
        return SdfTimeCode(v);
    } else if constexpr (std::is_integral_v<S>) {
        if (std::isnan(v)) {
            return S(0);
        }
        const double whole = std::round(v);
        // Compared as doubles: the largest 64-bit whole numbers round up
        // when they are made one, and the cast back would overflow.
        if (whole <= double(std::numeric_limits<S>::lowest())) {
            return std::numeric_limits<S>::lowest();
        }
        if (whole >= double(std::numeric_limits<S>::max())) {
            return std::numeric_limits<S>::max();
        }
        return S(whole);
    } else {
        return S(float(v));
    }
}
template <>
double
Narrow<double>(double v)
{
    return v;
}

template <typename S>
double
Widen(const S &v)
{
    if constexpr (std::is_same_v<S, SdfTimeCode>) {
        return v.GetValue();
    } else if constexpr (std::is_same_v<S, bool>) {
        return v ? 1.0 : 0.0;
    } else {
        return double(v);
    }
}

template <typename T, typename = void> struct Element {
    static constexpr uint32_t stride = 1;
    static void Read(const T &value, double *out)
    {
        out[0] = Widen(value);
    }
    static void Write(const double *in, T *value)
    {
        *value = Narrow<T>(in[0]);
    }
};

template <typename T> struct Element<T, std::enable_if_t<GfIsGfVec<T>::value>> {
    static constexpr uint32_t stride = uint32_t(T::dimension);
    static void Read(const T &value, double *out)
    {
        for (uint32_t i = 0; i < stride; ++i) {
            out[i] = Widen(value[i]);
        }
    }
    static void Write(const double *in, T *value)
    {
        for (uint32_t i = 0; i < stride; ++i) {
            (*value)[i] = Narrow<typename T::ScalarType>(in[i]);
        }
    }
};

template <typename T>
struct Element<T, std::enable_if_t<GfIsGfQuat<T>::value>> {
    static constexpr uint32_t stride = 4;
    static void Read(const T &value, double *out)
    {
        out[0] = Widen(value.GetReal());
        for (int i = 0; i < 3; ++i) {
            out[i + 1] = Widen(value.GetImaginary()[i]);
        }
    }
    static void Write(const double *in, T *value)
    {
        using S = typename T::ScalarType;
        *value = T(Narrow<S>(in[0]), Narrow<S>(in[1]), Narrow<S>(in[2]),
                   Narrow<S>(in[3]));
    }
};

template <typename T>
struct Element<T, std::enable_if_t<GfIsGfMatrix<T>::value>> {
    static constexpr uint32_t stride = uint32_t(T::numRows * T::numColumns);
    static void Read(const T &value, double *out)
    {
        std::copy_n(value.GetArray(), stride, out);
    }
    static void Write(const double *in, T *value)
    {
        std::copy_n(in, stride, value->GetArray());
    }
};

template <typename T> struct Tag {
    using type = T;
};

// Calls f with a Tag of each numeric type in turn until one returns true.
template <typename F>
bool
AnyNumeric(F &&f)
{
    return f(Tag<double>{}) || f(Tag<float>{}) || f(Tag<int>{}) ||
           f(Tag<bool>{}) || f(Tag<GfVec3f>{}) || f(Tag<GfVec3d>{}) ||
           f(Tag<GfVec2f>{}) || f(Tag<GfVec4f>{}) || f(Tag<GfVec2d>{}) ||
           f(Tag<GfVec4d>{}) || f(Tag<GfMatrix4d>{}) || f(Tag<GfQuatf>{}) ||
           f(Tag<GfQuatd>{}) || f(Tag<GfQuath>{}) || f(Tag<GfHalf>{}) ||
           f(Tag<GfVec2h>{}) || f(Tag<GfVec3h>{}) || f(Tag<GfVec4h>{}) ||
           f(Tag<GfVec2i>{}) || f(Tag<GfVec3i>{}) || f(Tag<GfVec4i>{}) ||
           f(Tag<GfMatrix3d>{}) || f(Tag<GfMatrix2d>{}) ||
           f(Tag<SdfTimeCode>{}) || f(Tag<unsigned char>{}) ||
           f(Tag<unsigned int>{}) || f(Tag<int64_t>{}) || f(Tag<uint64_t>{});
}

// ---- Text -----------------------------------------------------------------

template <typename T>
bool
TextsIn(const VtValue &value, std::vector<std::string> *out,
        std::string (*text)(const T &))
{
    if (value.IsHolding<T>()) {
        out->push_back(text(value.UncheckedGet<T>()));
        return true;
    }
    if (value.IsHolding<VtArray<T>>()) {
        for (const T &one : value.UncheckedGet<VtArray<T>>()) {
            out->push_back(text(one));
        }
        return true;
    }
    return false;
}

template <typename T>
bool
TextsAs(const TfType &type, const std::vector<std::string> &texts, VtValue *out)
{
    if (type == TfType::Find<T>()) {
        if (texts.size() != 1) {
            return false;
        }
        *out = VtValue(T(texts.front()));
        return true;
    }
    if (type == TfType::Find<VtArray<T>>()) {
        VtArray<T> array;
        array.reserve(texts.size());
        for (const std::string &text : texts) {
            array.push_back(T(text));
        }
        *out = VtValue::Take(array);
        return true;
    }
    return false;
}

// Files that stand in for one another: a texture for a texture, a layer for
// a layer, anything else only for its own extension.
int
FileFamily(const std::string &extension)
{
    static const std::array<std::vector<std::string>, 2> families = {{
        {"usd", "usda", "usdc", "usdz"},
        {"png", "jpg", "jpeg", "exr", "hdr", "tif", "tiff", "tx", "tex", "tga",
         "bmp", "avif"},
    }};
    for (size_t i = 0; i < families.size(); ++i) {
        if (std::find(families[i].begin(), families[i].end(), extension) !=
            families[i].end()) {
            return int(i);
        }
    }
    return -1;
}

std::vector<std::string>
FilesBeside(const SdfAssetPath &asset)
{
    // Entries past this many are more than a flick goes through.
    constexpr size_t kMost = 500;
    std::vector<std::string> out;
    const std::string authored = asset.GetAuthoredPath();
    const std::string resolved = asset.GetResolvedPath();
    // A path into a package, and a URL, have no directory to read.
    if (authored.empty() || resolved.empty() ||
        resolved.find('[') != std::string::npos || !TfPathExists(resolved)) {
        return out;
    }
    const std::string extension = TfStringToLower(TfGetExtension(resolved));
    const int family = FileFamily(extension);
    const std::string directory = TfGetPathName(resolved);
    const std::string spelled = TfGetPathName(authored);
    std::vector<std::string> names;
    if (!TfReadDir(directory.empty() ? "." : directory, nullptr, &names,
                   nullptr)) {
        return out;
    }
    std::sort(names.begin(), names.end());
    for (const std::string &name : names) {
        const std::string other = TfStringToLower(TfGetExtension(name));
        if (other == extension ||
            (family >= 0 && FileFamily(other) == family)) {
            out.push_back(spelled + name);
            if (out.size() == kMost) {
                break;
            }
        }
    }
    return out;
}

} // namespace

// ---- Numbers --------------------------------------------------------------

ValueShape
ShapeOf(const VtValue &value)
{
    ValueShape shape;
    AnyNumeric([&](auto tag) {
        using T = typename decltype(tag)::type;
        if (value.IsHolding<T>()) {
            shape = ValueShape{Element<T>::stride, 1, false};
            return true;
        }
        if (value.IsHolding<VtArray<T>>()) {
            shape = ValueShape{Element<T>::stride, value.GetArraySize(), true};
            return true;
        }
        return false;
    });
    return shape;
}

uint32_t
StrideOf(const SdfValueTypeName &name)
{
    const TfType type = name.GetScalarType().GetType();
    uint32_t stride = 0;
    AnyNumeric([&](auto tag) {
        using T = typename decltype(tag)::type;
        if (type != TfType::Find<T>()) {
            return false;
        }
        stride = Element<T>::stride;
        return true;
    });
    return stride;
}

bool
NumbersOf(const VtValue &value, std::vector<double> *out)
{
    out->clear();
    return AnyNumeric([&](auto tag) {
        using T = typename decltype(tag)::type;
        constexpr uint32_t stride = Element<T>::stride;
        const T *data = nullptr;
        size_t count = 0;
        if (value.IsHolding<T>()) {
            data = &value.UncheckedGet<T>();
            count = 1;
        } else if (value.IsHolding<VtArray<T>>()) {
            const VtArray<T> &array = value.UncheckedGet<VtArray<T>>();
            data = array.cdata();
            count = array.size();
        } else {
            return false;
        }
        out->resize(count * stride);
        for (size_t i = 0; i < count; ++i) {
            Element<T>::Read(data[i], out->data() + i * stride);
        }
        return true;
    });
}

bool
ValueOf(const SdfValueTypeName &name, const double *numbers, size_t count,
        VtValue *out)
{
    const TfType type = name.GetType();
    return AnyNumeric([&](auto tag) {
        using T = typename decltype(tag)::type;
        constexpr uint32_t stride = Element<T>::stride;
        if (type == TfType::Find<T>() && count == stride) {
            T value{};
            Element<T>::Write(numbers, &value);
            *out = VtValue(value);
            return true;
        }
        if (type == TfType::Find<VtArray<T>>() && count % stride == 0) {
            VtArray<T> array(count / stride);
            T *data = array.data();
            for (size_t i = 0; i < array.size(); ++i) {
                Element<T>::Write(numbers + i * stride, &data[i]);
            }
            *out = VtValue::Take(array);
            return true;
        }
        return false;
    });
}

const float *
Triples(const VtValue &value, size_t *length)
{
    if (!value.IsHolding<VtVec3fArray>()) {
        return nullptr;
    }
    const VtVec3fArray &array = value.UncheckedGet<VtVec3fArray>();
    *length = array.size();
    return array.empty() ? nullptr : array.cdata()->data();
}

bool
ReadElements(const VtValue &value, const std::vector<uint32_t> &at,
             std::vector<double> *numbers)
{
    return AnyNumeric([&](auto tag) {
        using T = typename decltype(tag)::type;
        constexpr uint32_t stride = Element<T>::stride;
        if (!value.IsHolding<VtArray<T>>()) {
            return false;
        }
        const VtArray<T> &array = value.UncheckedGet<VtArray<T>>();
        const T *data = array.cdata();
        numbers->resize(at.size() * stride);
        for (size_t i = 0; i < at.size(); ++i) {
            if (at[i] >= array.size()) {
                return false;
            }
            Element<T>::Read(data[at[i]], numbers->data() + i * stride);
        }
        return true;
    });
}

bool
WriteElements(VtValue *value, const std::vector<uint32_t> &at,
              const std::vector<double> &numbers)
{
    return AnyNumeric([&](auto tag) {
        using T = typename decltype(tag)::type;
        constexpr uint32_t stride = Element<T>::stride;
        if (!value->IsHolding<VtArray<T>>()) {
            return false;
        }
        const size_t size = value->UncheckedGet<VtArray<T>>().size();
        if (numbers.size() != at.size() * stride ||
            std::any_of(at.begin(), at.end(),
                        [size](uint32_t i) { return i >= size; })) {
            return false;
        }
        // Out of the value and back, so the array is this one's alone
        // unless a layer still holds it.
        VtArray<T> array;
        value->UncheckedSwap(array);
        T *data = array.data();
        for (size_t i = 0; i < at.size(); ++i) {
            Element<T>::Write(numbers.data() + i * stride, &data[at[i]]);
        }
        value->UncheckedSwap(array);
        return true;
    });
}

// ---- Text and what a value is picked from ---------------------------------

bool
TextsOf(const VtValue &value, std::vector<std::string> *out)
{
    out->clear();
    return TextsIn<TfToken>(value, out,
                            [](const TfToken &t) { return t.GetString(); }) ||
           TextsIn<std::string>(value, out,
                                [](const std::string &t) { return t; }) ||
           TextsIn<SdfAssetPath>(
               value, out,
               [](const SdfAssetPath &a) { return a.GetAuthoredPath(); }) ||
           TextsIn<SdfPathExpression>(
               value, out,
               [](const SdfPathExpression &e) { return e.GetText(); });
}

bool
TextValueOf(const SdfValueTypeName &name, const std::vector<std::string> &texts,
            VtValue *out)
{
    const TfType type = name.GetType();
    // An asset path with a control character in it, and an expression that
    // does not parse, are coding errors: refuse them quietly.
    TfErrorMark mark;
    const bool made = TextsAs<TfToken>(type, texts, out) ||
                      TextsAs<std::string>(type, texts, out) ||
                      TextsAs<SdfAssetPath>(type, texts, out) ||
                      TextsAs<SdfPathExpression>(type, texts, out);
    if (!mark.IsClean()) {
        mark.Clear();
        return false;
    }
    return made;
}

std::vector<std::string>
ChoicesOf(const UsdAttribute &attr, UsdTimeCode time)
{
    std::vector<std::string> out;
    VtTokenArray allowed;
    if (attr.GetMetadata(SdfFieldKeys->AllowedTokens, &allowed)) {
        for (const TfToken &token : allowed) {
            out.push_back(token.GetString());
        }
        return out;
    }
    SdfAssetPath asset;
    if (attr.GetTypeName() == SdfValueTypeNames->Asset &&
        attr.Get(&asset, time)) {
        return FilesBeside(asset);
    }
    return out;
}

bool
LimitsOf(const UsdAttribute &attr, double *low, bool *hasLow, double *high,
         bool *hasHigh, bool *strict)
{
    *hasLow = *hasHigh = *strict = false;
    // A vector's limits are vectors: a slider takes the widest of them.
    const auto read = [](const VtValue &value, bool lowest, double *out) {
        std::vector<double> numbers;
        if (!NumbersOf(value, &numbers) || numbers.empty()) {
            return false;
        }
        *out = lowest ? *std::min_element(numbers.begin(), numbers.end())
                      : *std::max_element(numbers.begin(), numbers.end());
        return std::isfinite(*out);
    };
    for (const UsdAttributeLimits &limits :
         {attr.GetSoftLimits(), attr.GetHardLimits()}) {
        if (!limits.IsValid()) {
            continue;
        }
        if (!*hasLow) {
            *hasLow = read(limits.GetMinimum(), true, low);
        }
        if (!*hasHigh) {
            *hasHigh = read(limits.GetMaximum(), false, high);
        }
    }
    if (*hasLow && *hasHigh && *low >= *high) {
        *hasLow = *hasHigh = false;
    }
    // What RigExec refuses a strict weight for, which its schema doesn't say.
    static const TfToken kDefault(rigExec::SchemaAttrText::rigExecDefaultWeight),
        kPolicy(rigExec::SchemaAttrText::rigExecRangePolicy);
    if (attr.GetName() == kDefault) {
        const UsdPrim prim = attr.GetPrim();
        TfToken policy = rigExec::SchemaFallback::RangePolicyFor(
            prim.GetTypeName());
        if (const UsdAttribute of = prim.GetAttribute(kPolicy)) {
            of.Get(&policy);
        }
        if (policy == rigExec::SchemaValueText::strict) {
            *low = 0;
            *high = 1;
            *hasLow = *hasHigh = *strict = true;
        }
    }
    return *hasLow || *hasHigh;
}

// ---- Transforms -----------------------------------------------------------

GfMatrix4d
WorldWith(const UsdPrim &prim, UsdTimeCode time,
          const std::map<SdfPath, std::vector<double>> &held)
{
    GfMatrix4d world(1.0);
    for (UsdPrim at = prim; at && !at.IsPseudoRoot(); at = at.GetParent()) {
        const UsdGeomXformable xformable(at);
        if (!xformable) {
            continue;
        }
        bool resets = false;
        GfMatrix4d local(1.0);
        for (const UsdGeomXformOp &op : xformable.GetOrderedXformOps(&resets)) {
            const UsdAttribute attr = op.GetAttr();
            VtValue value;
            const auto it = held.find(attr.GetPath());
            if (it == held.end() ||
                !ValueOf(attr.GetTypeName(), it->second.data(),
                         it->second.size(), &value)) {
                if (!attr.Get(&value, time)) {
                    continue;
                }
            }
            // The first op listed is the outermost.
            local = UsdGeomXformOp::GetOpTransform(op.GetOpType(), value,
                                                   op.IsInverseOp()) *
                    local;
        }
        world *= local;
        if (resets) {
            break;
        }
    }
    return world;
}

} // namespace ovrig
