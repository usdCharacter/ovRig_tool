// Values held over the shared stage, in a session layer of the store's own
// (heldValues.h).
#include "heldValues.h"

#include <pxr/base/gf/half.h>
#include <pxr/base/gf/matrix2d.h>
#include <pxr/base/gf/matrix3d.h>
#include <pxr/base/gf/matrix4d.h>
#include <pxr/base/gf/quatd.h>
#include <pxr/base/gf/quatf.h>
#include <pxr/base/gf/quath.h>
#include <pxr/base/gf/vec2d.h>
#include <pxr/base/gf/vec2f.h>
#include <pxr/base/gf/vec2h.h>
#include <pxr/base/gf/vec2i.h>
#include <pxr/base/gf/vec3d.h>
#include <pxr/base/gf/vec3f.h>
#include <pxr/base/gf/vec3h.h>
#include <pxr/base/gf/vec3i.h>
#include <pxr/base/gf/vec4d.h>
#include <pxr/base/gf/vec4f.h>
#include <pxr/base/gf/vec4h.h>
#include <pxr/base/gf/vec4i.h>
#include <pxr/base/tf/token.h>
#include <pxr/base/vt/array.h>
#include <pxr/base/vt/value.h>
#include <pxr/usd/sdf/assetPath.h>
#include <pxr/usd/sdf/changeBlock.h>
#include <pxr/usd/sdf/layer.h>
#include <pxr/usd/sdf/primSpec.h>
#include <pxr/usd/sdf/schema.h>
#include <pxr/usd/sdf/timeCode.h>
#include <pxr/usd/sdf/valueTypeName.h>
#include <pxr/usd/usd/attribute.h>
#include <pxr/usd/usd/editContext.h>
#include <pxr/usd/usd/stage.h>

#include <algorithm>
#include <cmath>
#include <limits>
#include <type_traits>

PXR_NAMESPACE_USING_DIRECTIVE

namespace ovrig::render::metal {
namespace {

// Numbers as one element of a type.
template <typename T, typename = void>
struct Element {
    static constexpr size_t size = 1;
    static T Make(const double *v)
    {
        if constexpr (std::is_same_v<T, bool>) {
            return *v != 0.0;
        } else if constexpr (std::is_integral_v<T>) {
            const double low = double(std::numeric_limits<T>::lowest());
            const double high = double(std::numeric_limits<T>::max());
            const double whole = std::isnan(*v) ? 0.0 : std::nearbyint(*v);
            return whole <= low    ? std::numeric_limits<T>::lowest()
                   : whole >= high ? std::numeric_limits<T>::max()
                                   : T(whole);
        } else if constexpr (std::is_same_v<T, SdfTimeCode>) {
            return SdfTimeCode(*v);
        } else if constexpr (std::is_same_v<T, GfHalf>) {
            return GfHalf(float(*v));
        } else {
            return T(*v);
        }
    }
};

template <typename T>
struct Element<T, std::enable_if_t<GfIsGfVec<T>::value>> {
    static constexpr size_t size = T::dimension;
    static T Make(const double *v)
    {
        T out;
        for (size_t i = 0; i < size; ++i) {
            out[i] = Element<typename T::ScalarType>::Make(v + i);
        }
        return out;
    }
};

// A matrix row by row.
template <typename T>
struct Element<T, std::enable_if_t<GfIsGfMatrix<T>::value>> {
    static constexpr size_t size = T::numRows * T::numColumns;
    static T Make(const double *v)
    {
        T out;
        for (size_t i = 0; i < size; ++i) {
            out.GetArray()[i] = v[i];
        }
        return out;
    }
};

// A quaternion's real part first.
template <typename T>
struct Element<T, std::enable_if_t<GfIsGfQuat<T>::value>> {
    static constexpr size_t size = 4;
    static T Make(const double *v)
    {
        using Real = typename T::ScalarType;
        return T(Element<Real>::Make(v),
                 Element<typename T::ImaginaryType>::Make(v + 1));
    }
};

template <typename T>
bool
PutNumbers(const TfType &type, const ValueWrite &from, VtValue *out)
{
    constexpr size_t size = Element<T>::size;
    if (type == TfType::Find<T>()) {
        if (from.numberCount != size) {
            return false;
        }
        *out = VtValue(Element<T>::Make(from.numbers));
        return true;
    }
    if (type != TfType::Find<VtArray<T>>() || from.numberCount % size) {
        return false;
    }
    VtArray<T> all(from.numberCount / size);
    T *to = all.data();
    for (size_t i = 0; i < all.size(); ++i) {
        to[i] = Element<T>::Make(from.numbers + i * size);
    }
    *out = VtValue::Take(all);
    return true;
}

template <typename T>
bool
PutTexts(const TfType &type, const ValueWrite &from, VtValue *out)
{
    if (type == TfType::Find<T>()) {
        if (from.texts.size() != 1) {
            return false;
        }
        *out = VtValue(T(from.texts.front()));
        return true;
    }
    if (type != TfType::Find<VtArray<T>>()) {
        return false;
    }
    VtArray<T> all;
    all.reserve(from.texts.size());
    for (const std::string &text : from.texts) {
        all.push_back(T(text));
    }
    *out = VtValue::Take(all);
    return true;
}

template <typename... T>
bool
AnyNumbers(const TfType &type, const ValueWrite &from, VtValue *out)
{
    return (PutNumbers<T>(type, from, out) || ...);
}

bool
ToValue(const SdfValueTypeName &name, const ValueWrite &from, VtValue *out)
{
    const TfType type = name.GetType();
    return AnyNumbers<bool, unsigned char, int, unsigned int, int64_t, uint64_t,
                      GfHalf, float, double, SdfTimeCode, GfVec2i, GfVec3i,
                      GfVec4i, GfVec2h, GfVec3h, GfVec4h, GfVec2f, GfVec3f,
                      GfVec4f, GfVec2d, GfVec3d, GfVec4d, GfQuath, GfQuatf,
                      GfQuatd, GfMatrix2d, GfMatrix3d, GfMatrix4d>(type, from,
                                                                   out) ||
           PutTexts<TfToken>(type, from, out) ||
           PutTexts<std::string>(type, from, out) ||
           PutTexts<SdfAssetPath>(type, from, out);
}

// Whether a prim can be read again by itself: a sample of a drag is no time
// to read a stage whole, which is what an instancer and its prototypes take.
bool
Refreshes(const SceneData &scene, const UsdPrim &prim, const std::string &path)
{
    const TfToken &type = prim.GetTypeName();
    if (type == TfToken("Material") || type == TfToken("Shader")) {
        return true;
    }
    if (!scene.nodeByPath.count(path)) {
        return false;
    }
    const auto within = [&](const std::string &root) {
        return SdfPath(path).HasPrefix(SdfPath(root));
    };
    for (const Instancer &inst : scene.instancers) {
        if (within(inst.path) || std::any_of(inst.prototypes.begin(),
                                             inst.prototypes.end(), within)) {
            return false;
        }
    }
    return true;
}

UsdStageRefPtr
StageOf(const SceneData &scene)
{
    return scene.stage ? *static_cast<UsdStageRefPtr *>(scene.stage.get())
                       : UsdStageRefPtr();
}

} // namespace

bool
HoldValues(const std::vector<ValueWrite> &values, SceneData *scene,
           std::vector<uint8_t> *shown, Refreshed *refreshed,
           std::string *error)
{
    const UsdStageRefPtr stage = StageOf(*scene);
    if (!stage) {
        return false;
    }
    std::vector<std::string> prims;
    {
        const UsdEditContext session(stage, stage->GetSessionLayer());
        for (size_t i = 0; i < values.size(); ++i) {
            const ValueWrite &value = values[i];
            const UsdPrim prim = SdfPath::IsValidPathString(value.prim)
                                     ? stage->GetPrimAtPath(SdfPath(value.prim))
                                     : UsdPrim();
            const SdfValueTypeName type =
                SdfSchema::GetInstance().FindType(value.typeName);
            VtValue made;
            if (!prim || prim.IsInstanceProxy() || !type ||
                !Refreshes(*scene, prim, value.prim) ||
                !ToValue(type, value, &made)) {
                continue;
            }
            const TfToken name(value.name);
            UsdAttribute attr = prim.GetAttribute(name);
            if (!attr) {
                attr = prim.CreateAttribute(name, type);
            }
            if (attr && attr.Set(made)) {
                (*shown)[i] = 1;
                prims.push_back(value.prim);
            }
        }
    }
    return prims.empty() || RefreshPrims(prims, scene, refreshed, error);
}

bool
ReleaseValues(const std::vector<ValueWrite> &values, SceneData *scene,
              Refreshed *refreshed, std::string *error)
{
    const UsdStageRefPtr stage = StageOf(*scene);
    if (!stage) {
        return false;
    }
    const SdfLayerHandle session = stage->GetSessionLayer();
    std::vector<std::string> prims;
    {
        const SdfChangeBlock block;
        for (const ValueWrite &value : values) {
            if (!SdfPath::IsValidPathString(value.prim)) {
                continue;
            }
            const SdfPrimSpecHandle prim =
                session->GetPrimAtPath(SdfPath(value.prim));
            const SdfPropertySpecHandle held =
                prim ? session->GetPropertyAtPath(
                           prim->GetPath().AppendProperty(TfToken(value.name)))
                     : SdfPropertySpecHandle();
            if (held) {
                prim->RemoveProperty(held);
                prims.push_back(value.prim);
            }
        }
        session->RemoveInertSceneDescription();
    }
    return prims.empty() || RefreshPrims(prims, scene, refreshed, error);
}

} // namespace ovrig::render::metal
