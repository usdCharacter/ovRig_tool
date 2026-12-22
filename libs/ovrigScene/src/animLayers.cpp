#include "animLayers.h"

#include "curves.h"

#include "pxr/base/gf/vec3f.h"
#include "pxr/base/tf/stringUtils.h"
#include "pxr/base/ts/spline.h"
#include "pxr/usd/sdf/types.h"
#include "pxr/usd/usd/relationship.h"
#include "pxr/usd/usd/stage.h"

#include <algorithm>
#include <cmath>
#include <cstdio>
#include <set>

namespace ovrig {

namespace {

const double kEpsilon = 1e-9;

struct Tokens {
    const TfToken scope{"AnimLayers"};
    const TfToken scopeType{"Scope"};
    const TfToken layerType{"RigExecAnimLayer"};
    const TfToken moverType{"RigExecFloatMathMover"};
    const TfToken moverApi{"RigExecMoverAPI"};
    const TfToken rootType{"RigExecRoot"};
    const TfToken controlType{"RigExecControl"};
    const TfToken activeKey{"usdRigAnimLayers:active"};
    const TfToken blend{"rigExec:blend"};
    const TfToken color{"rigExec:color"};
    const TfToken influence{"rigExec:influence"};
    const TfToken lock{"rigExec:lock"};
    const TfToken mute{"rigExec:mute"};
    const TfToken solo{"rigExec:solo"};
    const TfToken operation{"rigExec:operation"};
    const TfToken moves{"rigExec:moves"};
    const TfToken value{"inputs:value"};
    const TfToken weight{"inputs:defaultWeight"};
    const TfToken enabled{"inputs:enabled"};
    const TfToken replace{"replace"};
    const TfToken combine{"combine"};
    const TfToken opBlend{"blend"};
    const TfToken opAdd{"add"};
    const TfToken opMultiply{"multiply"};
};

const Tokens &
T()
{
    static const Tokens tokens;
    return tokens;
}

// The colours new layers cycle through.
const float kColors[][3] = {
    {0.357f, 0.553f, 0.937f}, {0.910f, 0.639f, 0.239f},
    {0.345f, 0.702f, 0.408f}, {0.851f, 0.373f, 0.416f},
    {0.608f, 0.435f, 0.839f}, {0.247f, 0.714f, 0.698f},
    {0.788f, 0.757f, 0.290f}, {0.886f, 0.498f, 0.749f},
};

template <class V>
V
Read(const UsdPrim &prim, const TfToken &name, V fallback,
     UsdTimeCode time = UsdTimeCode::Default())
{
    if (const UsdAttribute attr = prim.GetAttribute(name)) {
        attr.Get(&fallback, time);
    }
    return fallback;
}

bool
Number(const UsdAttribute &attr, double time, double *out)
{
    VtValue value;
    if (!attr || !attr.Get(&value, UsdTimeCode(time))) {
        return false;
    }
    if (value.IsHolding<double>()) {
        *out = value.UncheckedGet<double>();
    } else if (value.IsHolding<float>()) {
        *out = double(value.UncheckedGet<float>());
    } else {
        return false;
    }
    return true;
}

bool
IsScale(const TfToken &name)
{
    return name == "avars:sx" || name == "avars:sy" || name == "avars:sz";
}

UsdPrim
RigRootOf(UsdPrim prim)
{
    for (; prim && !prim.IsPseudoRoot(); prim = prim.GetParent()) {
        if (prim.GetTypeName() == T().rootType) {
            return prim;
        }
    }
    return UsdPrim();
}

UsdPrim
ScopeOf(const UsdPrim &rig)
{
    if (const UsdPrim named = rig.GetChild(T().scope)) {
        return named;
    }
    for (const UsdPrim &child : rig.GetChildren()) {
        for (const UsdPrim &layer : child.GetChildren()) {
            if (layer.GetTypeName() == T().layerType) {
                return child;
            }
        }
    }
    return UsdPrim();
}

UsdPrim
MoverOf(const UsdPrim &layer, const SdfPath &avar)
{
    for (const UsdPrim &child : layer.GetChildren()) {
        if (child.GetTypeName() != T().moverType) {
            continue;
        }
        SdfPathVector targets;
        if (const UsdRelationship rel = child.GetRelationship(T().moves)) {
            rel.GetTargets(&targets);
        }
        if (std::find(targets.begin(), targets.end(), avar) != targets.end()) {
            return child;
        }
    }
    return UsdPrim();
}

// A layer's influence as a mover's weight. False when the evaluator would
// pass the value below through: a weight outside [0, 1] or not finite.
bool
Weight(const UsdPrim &layer, double time, double *out)
{
    const double w =
        double(Read(layer, T().influence, 1.0f, UsdTimeCode(time)));
    if (!std::isfinite(w) || w < 0.0 || w > 1.0) {
        return false;
    }
    *out = w;
    return true;
}

// One layer's say in an avar at a time.
struct Contribution {
    bool has = false;
    bool replace = false;
    double value = 0.0;
    double weight = 1.0;
};

Contribution
ContributionOf(const AnimLayerInfo &layer, const SdfPath &avar, double time)
{
    Contribution c;
    c.replace = layer.replace;
    if (!layer.audible) {
        return c;
    }
    const UsdPrim mover = MoverOf(layer.prim, avar);
    if (!mover || !Read(mover, T().enabled, true, UsdTimeCode(time)) ||
        !Weight(layer.prim, time, &c.weight)) {
        return c;
    }
    c.has = Number(mover.GetAttribute(T().value), time, &c.value);
    return c;
}

double
Blend(bool scale, double below, const Contribution &c)
{
    if (c.replace) {
        return below + (c.value - below) * c.weight;
    }
    if (scale) {
        return below * (1.0 + c.weight * (c.value - 1.0));
    }
    return below + c.weight * c.value;
}

// The input a layer must have had to put out `out`.
bool
Unblend(bool scale, double out, const Contribution &c, double *in,
        std::string *why)
{
    if (c.replace) {
        if (c.weight >= 1.0 - kEpsilon) {
            *why = "a full-influence replace layer above animates it";
            return false;
        }
        *in = (out - c.weight * c.value) / (1.0 - c.weight);
    } else if (scale) {
        const double factor = 1.0 + c.weight * (c.value - 1.0);
        if (std::abs(factor) < kEpsilon) {
            *why = "a layer above scales it to 0";
            return false;
        }
        *in = out / factor;
    } else {
        *in = out - c.weight * c.value;
    }
    return true;
}

// The layer value that blends `below` into `out`.
bool
SolveOwn(bool scale, double below, double out, bool replace, double weight,
         double *value, std::string *why)
{
    if (replace) {
        *value = below + (out - below) / weight;
    } else if (scale) {
        if (std::abs(below) < kEpsilon) {
            *why = "the value below is a scale of 0";
            return false;
        }
        *value = 1.0 + (out / below - 1.0) / weight;
    } else {
        *value = (out - below) / weight;
    }
    return true;
}

double
Base(const UsdAttribute &avar, double time)
{
    double base = IsScale(avar.GetName()) ? 1.0 : 0.0;
    Number(avar, time, &base);
    return base;
}

// The stack's value for the avar over `base`, the layer at `skip` left out.
double
Mix(const AnimLayerStack &stack, const SdfPath &avar, double time, double base,
    size_t begin, size_t end, int skip, bool *any = nullptr)
{
    const bool scale = IsScale(avar.GetNameToken());
    for (size_t i = begin; i < end; ++i) {
        if (int(i) == skip) {
            continue;
        }
        const Contribution c = ContributionOf(stack.layers[i], avar, time);
        if (c.has) {
            base = Blend(scale, base, c);
            if (any) {
                *any = true;
            }
        }
    }
    return base;
}

// The value to key on layer `index` so the stack shows `target`.
bool
Solve(const AnimLayerStack &stack, const SdfPath &avar, double time,
      double base, int index, double weight, double target, double *value,
      std::string *why)
{
    const bool scale = IsScale(avar.GetNameToken());
    const double below = Mix(stack, avar, time, base, 0, size_t(index), -1);
    double out = target;
    for (size_t i = stack.layers.size(); i-- > size_t(index) + 1;) {
        const Contribution c = ContributionOf(stack.layers[i], avar, time);
        if (c.has && !Unblend(scale, out, c, &out, why)) {
            return false;
        }
    }
    return SolveOwn(scale, below, out, stack.layers[size_t(index)].replace,
                    weight, value, why);
}

// When an attribute is keyed: its knots, or its samples.
std::vector<double>
KeyTimes(const UsdAttribute &attr)
{
    std::vector<double> times;
    if (!attr) {
        return times;
    }
    if (attr.GetResolveInfo().GetSource() == UsdResolveInfoSourceSpline) {
        for (const TsKnot &knot : attr.GetSpline().GetKnots()) {
            times.push_back(knot.GetTime());
        }
    } else {
        attr.GetTimeSamples(&times);
    }
    return times;
}

std::string
MoverName(const UsdPrim &rig, const SdfPath &avar)
{
    std::string control =
        avar.GetPrimPath().MakeRelativePath(rig.GetPath()).GetString();
    std::replace(control.begin(), control.end(), '/', '_');
    const std::string &name = avar.GetName();
    const size_t colon = name.find(':');
    return TfMakeValidIdentifier(
        control + "__" +
        (colon == std::string::npos ? name : name.substr(colon + 1)));
}

TfToken
Operation(bool replace, const TfToken &avar)
{
    return replace ? T().opBlend : IsScale(avar) ? T().opMultiply : T().opAdd;
}

// The stack's layer names as authored, top first.
TfTokenVector
Order(const AnimLayerStack &stack)
{
    TfTokenVector order;
    for (auto it = stack.layers.rbegin(); it != stack.layers.rend(); ++it) {
        order.push_back(it->prim.GetName());
    }
    return order;
}

// Re-authors what each mover takes from its layer: its operation, from the
// blend, and whether it runs, from mute and solo.
void
Refresh(const UsdPrim &rig)
{
    AnimLayerStack stack;
    if (!ReadAnimLayerStack(rig, &stack)) {
        return;
    }
    for (const AnimLayerInfo &layer : stack.layers) {
        for (const UsdPrim &mover : layer.prim.GetChildren()) {
            if (mover.GetTypeName() != T().moverType) {
                continue;
            }
            SdfPathVector targets;
            if (const UsdRelationship rel = mover.GetRelationship(T().moves)) {
                rel.GetTargets(&targets);
            }
            if (targets.empty()) {
                continue;
            }
            const TfToken op =
                Operation(layer.replace, targets[0].GetNameToken());
            if (Read(mover, T().operation, TfToken()) != op) {
                mover
                    .CreateAttribute(T().operation, SdfValueTypeNames->Token,
                                     false, SdfVariabilityUniform)
                    .Set(op);
            }
            if (Read(mover, T().enabled, true) != layer.audible) {
                mover
                    .CreateAttribute(T().enabled, SdfValueTypeNames->Bool,
                                     false)
                    .Set(layer.audible);
            }
        }
    }
}

bool
StackOfLayer(const UsdPrim &layer, AnimLayerStack *stack, int *index,
             std::string *why)
{
    if (!layer || layer.GetTypeName() != T().layerType ||
        !ReadAnimLayerStack(layer, stack)) {
        *why = "not an animation layer of a rig";
        return false;
    }
    for (size_t i = 0; i < stack->layers.size(); ++i) {
        if (stack->layers[i].prim == layer) {
            *index = int(i);
            return true;
        }
    }
    *why = "not an animation layer of a rig";
    return false;
}

} // namespace

bool
ReadAnimLayerStack(const UsdPrim &prim, AnimLayerStack *out)
{
    *out = AnimLayerStack();
    out->rig = RigRootOf(prim);
    if (!out->rig) {
        return false;
    }
    out->scope = ScopeOf(out->rig);
    if (!out->scope) {
        return true;
    }
    for (const UsdPrim &child : out->scope.GetChildren()) {
        if (child.GetTypeName() != T().layerType) {
            continue;
        }
        AnimLayerInfo info;
        info.prim = child;
        info.replace = Read(child, T().blend, T().combine) == T().replace;
        info.lock = Read(child, T().lock, false);
        out->layers.push_back(info);
    }
    std::reverse(out->layers.begin(), out->layers.end());
    bool anySolo = false;
    for (const AnimLayerInfo &layer : out->layers) {
        anySolo = anySolo || (Read(layer.prim, T().solo, false) &&
                              !Read(layer.prim, T().mute, false));
    }
    const VtValue key = out->scope.GetCustomDataByKey(T().activeKey);
    for (size_t i = 0; i < out->layers.size(); ++i) {
        AnimLayerInfo &layer = out->layers[i];
        layer.audible = !Read(layer.prim, T().mute, false) &&
                        (!anySolo || Read(layer.prim, T().solo, false));
        if (key.IsHolding<std::string>() &&
            layer.prim.GetName().GetString() ==
                key.UncheckedGet<std::string>()) {
            out->active = int(i);
        }
    }
    if (out->active < 0 && !out->layers.empty()) {
        out->active = 0;
    }
    return true;
}

bool
AnimLayerSwitch(const UsdPrim &prim, TfToken *attribute, VtValue *off)
{
    if (!prim) {
        return false;
    }
    const bool layer = prim.GetTypeName() == T().layerType;
    if (!layer && (prim.GetTypeName() != T().moverType ||
                   prim.GetParent().GetTypeName() != T().layerType)) {
        return false;
    }
    if (attribute) {
        *attribute = layer ? T().influence : T().enabled;
    }
    if (off) {
        *off = layer ? VtValue(0.0f) : VtValue(false);
    }
    return true;
}

bool
IsLayerable(const UsdAttribute &attr)
{
    if (!attr || !TfStringStartsWith(attr.GetName().GetString(), "avars:") ||
        attr.GetVariability() == SdfVariabilityUniform) {
        return false;
    }
    const SdfValueTypeName type = attr.GetTypeName();
    if (type != SdfValueTypeNames->Double && type != SdfValueTypeNames->Float) {
        return false;
    }
    const TfToken name = attr.GetName();
    if (name == "avars:rotationOrder" || name == "avars:unitScaleFactor" ||
        attr.HasAuthoredConnections()) {
        return false;
    }
    const UsdPrim prim = attr.GetPrim();
    return prim.GetTypeName() == T().controlType && RigRootOf(prim);
}

bool
LayeredValue(const UsdAttribute &avar, double time, double base, double *out)
{
    AnimLayerStack stack;
    if (!IsLayerable(avar) || !ReadAnimLayerStack(avar.GetPrim(), &stack) ||
        stack.layers.empty()) {
        return false;
    }
    bool any = false;
    *out = Mix(stack, avar.GetPath(), time, base, 0, stack.layers.size(), -1,
               &any);
    return any;
}

namespace {

SdfPathVector
MoverProperties(const UsdAttribute &avar, const TfToken &name)
{
    SdfPathVector paths;
    AnimLayerStack stack;
    if (!IsLayerable(avar) || !ReadAnimLayerStack(avar.GetPrim(), &stack)) {
        return paths;
    }
    for (const AnimLayerInfo &layer : stack.layers) {
        if (const UsdPrim mover = MoverOf(layer.prim, avar.GetPath())) {
            paths.push_back(mover.GetPath().AppendProperty(name));
        }
    }
    return paths;
}

} // namespace

SdfPathVector
LayerMoverWeights(const UsdAttribute &avar)
{
    return MoverProperties(avar, T().weight);
}

SdfPathVector
LayerMoverValues(const UsdAttribute &avar)
{
    return MoverProperties(avar, T().value);
}

std::string
AnimLayerName(const UsdPrim &layer)
{
    const std::string shown = layer.GetDisplayName();
    return shown.empty() ? layer.GetName().GetString() : shown;
}

namespace {

// A new replace mover's curve, where one animated curve below makes the
// value the mover must hold: `solve` gives that value at a time. Then the
// mover can keep every tangent of it. Empty when no one curve does.
template <class Solved>
TsSpline
CarriedCurve(const std::vector<UsdAttribute> &below, const Solved &solve)
{
    std::vector<double> times;
    std::vector<UsdAttribute> animated;
    for (const UsdAttribute &attr : below) {
        const std::vector<double> own = KeyTimes(attr);
        if (!own.empty() && IsCurveAttribute(attr)) {
            animated.push_back(attr);
            times.insert(times.end(), own.begin(), own.end());
        }
    }
    if (animated.empty()) {
        return TsSpline();
    }
    UniqueTimes(&times);
    // Between the keys and past them too: two keys alone fit any line.
    std::vector<double> tests = times;
    for (size_t i = 1; i < times.size(); ++i) {
        const double span = times[i] - times[i - 1];
        tests.push_back(times[i - 1] + span * 0.31);
        tests.push_back(times[i - 1] + span * 0.77);
    }
    tests.push_back(times.front() - 3.0);
    tests.push_back(times.back() + 3.0);
    std::vector<double> want;
    for (const double t : tests) {
        double value = 0.0;
        if (!solve(t, &value) || !std::isfinite(value)) {
            return TsSpline();
        }
        want.push_back(value);
    }
    for (const UsdAttribute &attr : animated) {
        const TsSpline spline = CurveSpline(attr);
        std::vector<double> held;
        for (const double t : tests) {
            held.push_back(CurveValue(spline, t));
        }
        const auto [low, high] = std::minmax_element(held.begin(), held.end());
        if (!std::isfinite(*low) || !std::isfinite(*high)) {
            continue;
        }
        const double span = *high - *low;
        const size_t l = size_t(low - held.begin());
        const size_t h = size_t(high - held.begin());
        const double a = span > kEpsilon ? (want[h] - want[l]) / span : 1.0;
        const double b = want[l] - a * held[l];
        bool fits = std::isfinite(a);
        for (size_t i = 0; fits && i < tests.size(); ++i) {
            // The mover holds floats, and so may what is below.
            const double off = std::abs(a * held[i] + b - want[i]);
            fits = off <= 1e-5 * std::max(1.0, std::abs(want[i]));
        }
        if (fits) {
            return MappedSpline(spline, TfType::Find<float>(), a, b);
        }
    }
    return TsSpline();
}

} // namespace

LayerKeyPlan
PlanLayerKey(const UsdAttribute &avar, double time, double value, LayerKey *out,
             std::string *why)
{
    AnimLayerStack stack;
    if (!IsLayerable(avar) || !ReadAnimLayerStack(avar.GetPrim(), &stack) ||
        stack.layers.empty()) {
        return LayerKeyPlan::Unlayered;
    }
    const int index = stack.layers.size() == 1 ? 0 : stack.active;
    const AnimLayerInfo &own = stack.layers[size_t(index)];
    const std::string name = AnimLayerName(own.prim);
    if (own.lock) {
        *why = "layer " + name + " is locked";
        return LayerKeyPlan::Blocked;
    }
    if (!own.audible) {
        *why = "layer " + name + " is muted, or silenced by a solo";
        return LayerKeyPlan::Blocked;
    }
    double weight = 0.0;
    if (!Weight(own.prim, time, &weight) || weight < kEpsilon) {
        *why = "layer " + name + " has no influence at this frame";
        return LayerKeyPlan::Blocked;
    }
    const SdfPath path = avar.GetPath();
    out->layer = own.prim;
    out->mover = MoverOf(own.prim, path);
    out->moverPath = out->mover ? out->mover.GetPath()
                                : own.prim.GetPath().AppendChild(
                                      TfToken(MoverName(stack.rig, path)));
    out->operation = Operation(own.replace, avar.GetName());
    out->enabled = own.audible;
    out->off =
        out->mover && !Read(out->mover, T().enabled, true, UsdTimeCode(time));
    out->keys.clear();
    out->curve = TsSpline();
    if (!out->mover && own.replace) {
        // One key must not flatten or bend what is below: the new mover
        // takes the curve there is, or what the avar shows at every time
        // it is keyed where several curves make it up.
        std::vector<UsdAttribute> below{avar};
        for (int i = 0; i < index; ++i) {
            if (const UsdPrim mover =
                    MoverOf(stack.layers[size_t(i)].prim, path)) {
                below.push_back(mover.GetAttribute(T().value));
            }
        }
        const auto solve = [&](double t, double *solved) {
            double w = 0.0;
            std::string ignored;
            if (!Weight(own.prim, t, &w) || w < kEpsilon) {
                return false;
            }
            const double base = Base(avar, t);
            const double shown =
                Mix(stack, path, t, base, 0, stack.layers.size(), index);
            return Solve(stack, path, t, base, index, w, shown, solved,
                         &ignored);
        };
        out->curve = CarriedCurve(below, solve);
        if (out->curve.IsEmpty()) {
            std::vector<double> times;
            for (const UsdAttribute &attr : below) {
                const std::vector<double> keyed = KeyTimes(attr);
                times.insert(times.end(), keyed.begin(), keyed.end());
            }
            UniqueTimes(&times);
            for (const double t : times) {
                double solved = 0.0;
                if (std::abs(t - time) > kSameTime && solve(t, &solved)) {
                    out->keys.emplace_back(t, solved);
                }
            }
        }
    }
    double solved = 0.0;
    if (!Solve(stack, path, time, Base(avar, time), index, weight, value,
               &solved, why)) {
        return LayerKeyPlan::Blocked;
    }
    out->keys.emplace_back(time, solved);
    return LayerKeyPlan::Planned;
}

bool
CreateLayerMover(const UsdStagePtr &stage, const LayerKey &key,
                 const SdfPath &avar)
{
    const UsdPrim mover = stage->DefinePrim(key.moverPath, T().moverType);
    if (!mover || !mover.AddAppliedSchema(T().moverApi)) {
        return false;
    }
    return mover
               .CreateAttribute(T().operation, SdfValueTypeNames->Token, false,
                                SdfVariabilityUniform)
               .Set(key.operation) &&
           mover.CreateAttribute(T().value, SdfValueTypeNames->Float, false) &&
           mover.CreateAttribute(T().weight, SdfValueTypeNames->Float, false)
               .SetConnections(
                   {key.layer.GetPath().AppendProperty(T().influence)}) &&
           mover.CreateAttribute(T().enabled, SdfValueTypeNames->Bool, false)
               .Set(key.enabled) &&
           mover.CreateRelationship(T().moves, false).SetTargets({avar});
}

bool
EnableLayerMover(const LayerKey &key, double time)
{
    return key.mover &&
           key.mover
               .CreateAttribute(T().enabled, SdfValueTypeNames->Bool, false)
               .Set(true) &&
           Read(key.mover, T().enabled, true, UsdTimeCode(time));
}

SdfPath
AnimLayerScopePath(const UsdPrim &rig)
{
    const UsdPrim scope = ScopeOf(rig);
    return scope ? scope.GetPath() : rig.GetPath().AppendChild(T().scope);
}

namespace {

// A new empty layer named `label` at place `at` of the stack's order (top
// first), made active.
UsdPrim
NewLayer(const AnimLayerStack &stack, UsdPrim scope, const std::string &label,
         size_t at, bool replace, const GfVec3f &color)
{
    const UsdStagePtr stage = scope.GetStage();
    const std::string stem = TfMakeValidIdentifier(label);
    std::string key = stem;
    for (int n = 2; scope.GetChild(TfToken(key)); ++n) {
        key = stem + std::to_string(n);
    }
    const UsdPrim layer = stage->DefinePrim(
        scope.GetPath().AppendChild(TfToken(key)), T().layerType);
    if (!layer) {
        return layer;
    }
    layer.SetDisplayName(label);
    layer
        .CreateAttribute(T().blend, SdfValueTypeNames->Token, false,
                         SdfVariabilityUniform)
        .Set(replace ? T().replace : T().combine);
    layer
        .CreateAttribute(T().color, SdfValueTypeNames->Color3f, false,
                         SdfVariabilityUniform)
        .Set(color);
    layer.CreateAttribute(T().influence, SdfValueTypeNames->Float, false)
        .Set(1.0f);
    for (const TfToken &flag : {T().mute, T().solo, T().lock}) {
        layer
            .CreateAttribute(flag, SdfValueTypeNames->Bool, false,
                             SdfVariabilityUniform)
            .Set(false);
    }
    TfTokenVector order = Order(stack);
    order.insert(order.begin() + std::ptrdiff_t(std::min(at, order.size())),
                 TfToken(key));
    scope.SetChildrenReorder(order);
    scope.SetCustomDataByKey(T().activeKey, VtValue(key));
    return layer;
}

// The strongest layer that says `field` of the prim, or `key` of it.
std::string
Holder(const UsdPrim &prim, const TfToken &field,
       const TfToken &key = TfToken())
{
    for (const SdfPrimSpecHandle &spec : prim.GetPrimStack()) {
        const SdfLayerHandle layer = spec->GetLayer();
        if (key.IsEmpty()
                ? layer->HasField(spec->GetPath(), field)
                : layer->HasFieldDictKey(spec->GetPath(), field, key)) {
            return layer->GetDisplayName();
        }
    }
    return "a stronger layer";
}

// Whether the layer just made active is: a stronger file can say another is.
bool
IsActiveNow(const UsdPrim &scope, const UsdPrim &layer, std::string *why)
{
    if (scope.GetCustomDataByKey(T().activeKey) ==
        VtValue(layer.GetName().GetString())) {
        return true;
    }
    const std::string holder =
        Holder(scope, SdfFieldKeys->CustomData, T().activeKey);
    *why = holder + " says which animation layer is active; edit that layer to "
                    "change it";
    return false;
}

// Every opinion on `from`, default, samples or spline, authored on `to`.
void
CopyValue(const UsdAttribute &from, const UsdAttribute &to)
{
    if (!from || !to) {
        return;
    }
    if (from.GetResolveInfo().GetSource() == UsdResolveInfoSourceSpline) {
        to.SetSpline(from.GetSpline());
        return;
    }
    VtValue value;
    if (from.Get(&value)) {
        to.Set(value);
    }
    std::vector<double> times;
    from.GetTimeSamples(&times);
    for (const double t : times) {
        if (from.Get(&value, UsdTimeCode(t))) {
            to.Set(value, UsdTimeCode(t));
        }
    }
}

// The layer's mover for the avar, made empty if it has none.
UsdPrim
EnsureMover(const AnimLayerStack &stack, const AnimLayerInfo &layer,
            const SdfPath &avar)
{
    if (const UsdPrim mover = MoverOf(layer.prim, avar)) {
        return mover;
    }
    LayerKey key;
    key.layer = layer.prim;
    key.moverPath =
        layer.prim.GetPath().AppendChild(TfToken(MoverName(stack.rig, avar)));
    key.operation = Operation(layer.replace, avar.GetNameToken());
    key.enabled = layer.audible;
    const UsdStagePtr stage = layer.prim.GetStage();
    return CreateLayerMover(stage, key, avar)
               ? stage->GetPrimAtPath(key.moverPath)
               : UsdPrim();
}

// The avars a layer's movers move, each with its mover.
std::vector<std::pair<SdfPath, UsdPrim>>
MoversOf(const UsdPrim &layer)
{
    std::vector<std::pair<SdfPath, UsdPrim>> movers;
    for (const UsdPrim &child : layer.GetChildren()) {
        if (child.GetTypeName() != T().moverType) {
            continue;
        }
        SdfPathVector targets;
        if (const UsdRelationship rel = child.GetRelationship(T().moves)) {
            rel.GetTargets(&targets);
        }
        if (!targets.empty()) {
            movers.emplace_back(targets[0], child);
        }
    }
    return movers;
}

} // namespace

bool
AddAnimLayer(const UsdPrim &rig, const std::string &name, std::string *why)
{
    AnimLayerStack stack;
    if (!rig || rig.GetTypeName() != T().rootType ||
        !ReadAnimLayerStack(rig, &stack)) {
        *why = "not a rig root";
        return false;
    }
    UsdPrim scope = stack.scope;
    if (!scope) {
        scope =
            rig.GetStage()->DefinePrim(AnimLayerScopePath(rig), T().scopeType);
    }
    if (!scope) {
        *why = "could not make the rig's AnimLayers scope";
        return false;
    }
    const size_t count = stack.layers.size();
    const float *rgb = kColors[count % (sizeof(kColors) / sizeof(kColors[0]))];
    // Above the active layer, or on top.
    const size_t at = stack.active < 0 ? 0 : count - 1 - size_t(stack.active);
    const UsdPrim made = NewLayer(
        stack, scope, name.empty() ? "Layer" + std::to_string(count + 1) : name,
        at, count == 0, GfVec3f(rgb[0], rgb[1], rgb[2]));
    if (!made) {
        *why = "could not make the layer";
        return false;
    }
    return IsActiveNow(scope, made, why);
}

bool
RemoveAnimLayer(const UsdPrim &layer, std::string *why)
{
    AnimLayerStack stack;
    int index = -1;
    if (!StackOfLayer(layer, &stack, &index, why)) {
        return false;
    }
    if (stack.layers.size() == 1) {
        *why = "the stack keeps at least one layer";
        return false;
    }
    const UsdStagePtr stage = layer.GetStage();
    const SdfPath path = layer.GetPath();
    const UsdPrim scope = stack.scope;
    const UsdPrim rig = stack.rig;
    TfTokenVector order = Order(stack);
    order.erase(std::remove(order.begin(), order.end(), path.GetNameToken()),
                order.end());
    const int next = index > 0 ? index - 1 : 1;
    const std::string nextName =
        stack.layers[size_t(next)].prim.GetName().GetString();
    const bool wasActive = stack.active == index;
    stage->RemovePrim(path);
    if (const UsdPrim left = stage->GetPrimAtPath(path)) {
        // Defined in a weaker layer too: deactivating is how the edit
        // target says it is gone.
        left.SetActive(false);
        if (stage->GetPrimAtPath(path).IsActive()) {
            const std::string holder =
                Holder(stage->GetPrimAtPath(path), SdfFieldKeys->Active);
            *why = holder + " keeps it on; edit that layer to remove it";
            return false;
        }
    }
    scope.SetChildrenReorder(order);
    if (wasActive) {
        scope.SetCustomDataByKey(T().activeKey, VtValue(nextName));
    }
    Refresh(rig);
    return true;
}

bool
MoveAnimLayer(const UsdPrim &layer, bool up, std::string *why)
{
    AnimLayerStack stack;
    int index = -1;
    if (!StackOfLayer(layer, &stack, &index, why)) {
        return false;
    }
    const int other = index + (up ? 1 : -1);
    if (other < 0 || other >= int(stack.layers.size())) {
        *why = up ? "the layer is already on top"
                  : "the layer is already at the bottom";
        return false;
    }
    std::swap(stack.layers[size_t(index)], stack.layers[size_t(other)]);
    const TfTokenVector want = Order(stack);
    stack.scope.SetChildrenReorder(want);
    if (stack.scope.GetChildrenReorder() != want) {
        const std::string holder = Holder(stack.scope, SdfFieldKeys->PrimOrder);
        *why = holder +
               " orders the animation layers; edit that layer to change it";
        return false;
    }
    return true;
}

bool
ActivateAnimLayer(const UsdPrim &layer, std::string *why)
{
    AnimLayerStack stack;
    int index = -1;
    if (!StackOfLayer(layer, &stack, &index, why)) {
        return false;
    }
    stack.scope.SetCustomDataByKey(T().activeKey,
                                   VtValue(layer.GetName().GetString()));
    return IsActiveNow(stack.scope, layer, why);
}

namespace {

// For an edit that the layer's prim does not show after it was made: a
// stronger file holds what it set. Says which one, by the first of `specs`
// that is not in the edit target.
template <class Specs>
bool
Overruled(const UsdPrim &layer, const char *what, const Specs &specs,
          const TfToken &field, std::string *why)
{
    const SdfLayerHandle target = layer.GetStage()->GetEditTarget().GetLayer();
    std::string holder = "a stronger layer";
    for (const auto &spec : specs) {
        if (spec->GetLayer() != target && spec->HasField(field)) {
            holder = spec->GetLayer()->GetDisplayName();
            break;
        }
    }
    *why = holder + " keeps the " + what + " of " + AnimLayerName(layer) +
           "; edit that layer to change it";
    return false;
}

} // namespace

bool
SetAnimLayerBlend(const UsdPrim &layer, bool replace, std::string *why)
{
    AnimLayerStack stack;
    int index = -1;
    if (!StackOfLayer(layer, &stack, &index, why)) {
        return false;
    }
    const TfToken &want = replace ? T().replace : T().combine;
    const UsdAttribute blend = layer.CreateAttribute(
        T().blend, SdfValueTypeNames->Token, false, SdfVariabilityUniform);
    blend.Set(want);
    if (Read(layer, T().blend, TfToken()) != want) {
        return Overruled(layer, "blend", blend.GetPropertyStack(),
                         SdfFieldKeys->Default, why);
    }
    Refresh(stack.rig);
    return true;
}

bool
RenameAnimLayer(const UsdPrim &layer, const std::string &name, std::string *why)
{
    AnimLayerStack stack;
    int index = -1;
    if (!StackOfLayer(layer, &stack, &index, why)) {
        return false;
    }
    const std::string trimmed = TfStringTrim(name);
    if (trimmed.empty()) {
        *why = "a layer needs a name";
        return false;
    }
    if (!layer.SetDisplayName(trimmed)) {
        return false;
    }
    if (layer.GetDisplayName() != trimmed) {
        return Overruled(layer, "name", layer.GetPrimStack(),
                         SdfFieldKeys->DisplayName, why);
    }
    return true;
}

bool
SetAnimLayerColor(const UsdPrim &layer, const std::string &color,
                  std::string *why)
{
    AnimLayerStack stack;
    int index = -1;
    if (!StackOfLayer(layer, &stack, &index, why)) {
        return false;
    }
    unsigned int r = 0, g = 0, b = 0;
    if (color.size() != 7 || color[0] != '#' ||
        color.find_first_not_of("0123456789abcdefABCDEF", 1) !=
            std::string::npos ||
        std::sscanf(color.c_str(), "#%02x%02x%02x", &r, &g, &b) != 3) {
        *why = "a colour is #rrggbb";
        return false;
    }
    const GfVec3f want(float(r) / 255.0f, float(g) / 255.0f, float(b) / 255.0f);
    const UsdAttribute held = layer.CreateAttribute(
        T().color, SdfValueTypeNames->Color3f, false, SdfVariabilityUniform);
    if (!held.Set(want)) {
        return false;
    }
    if (Read(layer, T().color, GfVec3f(-1.0f)) != want) {
        return Overruled(layer, "colour", held.GetPropertyStack(),
                         SdfFieldKeys->Default, why);
    }
    return true;
}

bool
DuplicateAnimLayer(const UsdPrim &layer, std::string *why)
{
    AnimLayerStack stack;
    int index = -1;
    if (!StackOfLayer(layer, &stack, &index, why)) {
        return false;
    }
    const AnimLayerInfo &source = stack.layers[size_t(index)];
    const size_t at = stack.layers.size() - 1 - size_t(index);
    const UsdPrim copy = NewLayer(
        stack, stack.scope, AnimLayerName(layer) + " copy", at, source.replace,
        Read(layer, T().color, GfVec3f(0.5f, 0.5f, 0.5f)));
    if (!copy) {
        *why = "could not make the copy";
        return false;
    }
    if (!IsActiveNow(stack.scope, copy, why)) {
        return false;
    }
    copy.GetAttribute(T().mute).Set(Read(layer, T().mute, false));
    copy.GetAttribute(T().lock).Set(source.lock);
    CopyValue(layer.GetAttribute(T().influence),
              copy.GetAttribute(T().influence));
    AnimLayerInfo made = source;
    made.prim = copy;
    for (const auto &entry : MoversOf(layer)) {
        const UsdPrim mover = EnsureMover(stack, made, entry.first);
        if (!mover) {
            *why = "could not copy a mover";
            return false;
        }
        CopyValue(entry.second.GetAttribute(T().value),
                  mover.GetAttribute(T().value));
    }
    Refresh(stack.rig);
    return true;
}

bool
MergeAnimLayerDown(const UsdPrim &layer, std::string *why)
{
    AnimLayerStack stack;
    int index = -1;
    if (!StackOfLayer(layer, &stack, &index, why)) {
        return false;
    }
    if (index == 0) {
        *why = "the bottom layer has nothing to merge into";
        return false;
    }
    const AnimLayerInfo upper = stack.layers[size_t(index)];
    AnimLayerInfo lower = stack.layers[size_t(index) - 1];
    if (Read(upper.prim, T().mute, false) ||
        Read(lower.prim, T().mute, false)) {
        *why = "unmute both layers before merging them";
        return false;
    }
    if (lower.lock) {
        *why = "layer " + AnimLayerName(lower.prim) + " is locked";
        return false;
    }
    // What the two show together, with everything under them and no solo
    // in the way, at every time either is keyed.
    AnimLayerStack below = stack;
    below.layers.resize(size_t(index) + 1);
    for (AnimLayerInfo &info : below.layers) {
        info.audible = !Read(info.prim, T().mute, false);
    }
    std::set<SdfPath> avars;
    for (const UsdPrim &prim : {upper.prim, lower.prim}) {
        for (const auto &entry : MoversOf(prim)) {
            avars.insert(entry.first);
        }
    }
    const UsdStagePtr stage = layer.GetStage();
    std::vector<std::pair<SdfPath, std::vector<std::pair<double, double>>>>
        baked;
    for (const SdfPath &path : avars) {
        const UsdAttribute avar = stage->GetAttributeAtPath(path);
        if (!avar) {
            continue;
        }
        std::vector<double> times;
        const auto keyed = [&times](const UsdAttribute &attr) {
            const std::vector<double> own = KeyTimes(attr);
            times.insert(times.end(), own.begin(), own.end());
        };
        keyed(avar);
        for (const UsdPrim &prim : {upper.prim, lower.prim}) {
            keyed(prim.GetAttribute(T().influence));
            if (const UsdPrim mover = MoverOf(prim, path)) {
                keyed(mover.GetAttribute(T().value));
            }
        }
        if (!times.empty() && stage->HasAuthoredTimeCodeRange()) {
            // Two curves do not mix to one through their keys alone: every
            // whole frame of the range is baked too.
            for (double t = std::floor(stage->GetStartTimeCode());
                 t <= std::ceil(stage->GetEndTimeCode()); t += 1.0) {
                times.push_back(t);
            }
        }
        if (times.empty()) {
            times.push_back(UsdTimeCode::EarliestTime().GetValue());
        }
        UniqueTimes(&times);
        std::vector<std::pair<double, double>> samples;
        for (const double t : times) {
            samples.emplace_back(t, Mix(below, path, t, Base(avar, t), 0,
                                        below.layers.size(), -1));
        }
        baked.emplace_back(path, std::move(samples));
    }
    lower.prim
        .CreateAttribute(T().blend, SdfValueTypeNames->Token, false,
                         SdfVariabilityUniform)
        .Set(T().replace);
    const UsdAttribute influence = lower.prim.GetAttribute(T().influence);
    influence.Clear();
    influence.Set(1.0f);
    lower.replace = true;
    for (const auto &entry : baked) {
        const UsdPrim mover = EnsureMover(stack, lower, entry.first);
        const UsdAttribute value = mover.GetAttribute(T().value);
        if (!value) {
            *why = "could not make a mover on the lower layer";
            return false;
        }
        value.Clear();
        if (entry.second.size() == 1) {
            value.Set(float(entry.second[0].second));
            continue;
        }
        for (const auto &sample : entry.second) {
            value.Set(float(sample.second), UsdTimeCode(sample.first));
        }
    }
    const std::string lowerName = lower.prim.GetName().GetString();
    const UsdPrim scope = stack.scope;
    const UsdPrim rig = stack.rig;
    if (!RemoveAnimLayer(upper.prim, why)) {
        return false;
    }
    scope.SetCustomDataByKey(T().activeKey, VtValue(lowerName));
    Refresh(rig);
    return true;
}

} // namespace ovrig
