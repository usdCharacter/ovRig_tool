#include "appendLayer.h"

#include "pxr/usd/sdf/attributeSpec.h"
#include "pxr/usd/sdf/changeBlock.h"
#include "pxr/usd/usd/prim.h"

#include <algorithm>
#include <cmath>
#include <limits>
#include <optional>

namespace ovrig {

namespace {

// An attribute's animation in one layer, or its unanimated value.
struct Take {
    std::optional<TsSpline> spline;
    Samples samples;
    VtValue still;

    bool Animated() const { return spline || !samples.empty(); }

    double First() const
    {
        return spline ? spline->GetKnots().begin()->GetTime()
                      : samples.begin()->first;
    }

    double Last() const
    {
        return spline ? spline->GetKnots().rbegin()->GetTime()
                      : samples.rbegin()->first;
    }
};

Take
ReadTake(const SdfLayerHandle &layer, const SdfPath &path,
         const SdfLayerOffset &when)
{
    Take out;
    for (const double time : layer->ListTimeSamplesForPath(path)) {
        VtValue value;
        if (layer->QueryTimeSample(path, time, &value)) {
            out.samples.emplace(when * time, std::move(value));
        }
    }
    const SdfAttributeSpecHandle spec = layer->GetAttributeAtPath(path);
    if (out.samples.empty() && spec && spec->HasSpline()) {
        const TsSpline spline = spec->GetSpline();
        if (!spline.IsEmpty()) {
            out.spline =
                MappedSpline(spline, spline.GetValueType(), 1.0, 0.0, when);
        }
    }
    if (!out.Animated() && spec && spec->HasDefaultValue()) {
        out.still = spec->GetDefaultValue();
    }
    return out;
}

// What the attribute says without `source`: the strongest other layer that
// gives it a value.
Take
Below(const UsdAttribute &attr, const SdfLayerHandle &source)
{
    for (const auto &[spec, when] : attr.GetPropertyStackWithLayerOffsets()) {
        if (spec->GetLayer() == source) {
            continue;
        }
        Take take = ReadTake(spec->GetLayer(), spec->GetPath(), when);
        if (take.Animated() || !take.still.IsEmpty()) {
            return take;
        }
    }
    Take none;
    attr.Get(&none.still, UsdTimeCode::Default());
    return none;
}

// The take as a spline: samples join in straight lines, as the stage reads
// them.
TsSpline
AsSpline(const Take &take, const TfType &type)
{
    if (take.spline) {
        return *take.spline;
    }
    TsSpline out(type);
    for (const auto &[time, value] : take.samples) {
        const VtValue number = VtValue::CastToTypeid(value, type.GetTypeid());
        if (number.IsEmpty()) {
            continue;
        }
        TsKnot knot(type);
        knot.SetTime(time);
        knot.SetValue(number);
        knot.SetNextInterpolation(TsInterpLinear);
        out.SetKnot(knot);
    }
    return out;
}

bool
Within(double time, double from, double to)
{
    return time >= from - kSameTime && time <= to + kSameTime;
}

// The curve below up to the frame before `start`, then the take, then what
// the curve below holds past the take's end.
TsSpline
JoinCurves(const Take &below, const TsSpline &take, double start, double end,
           const TfType &type)
{
    TsSpline out = AsSpline(below, type);
    const double before = start - 1.0;
    double value = out.IsEmpty() ? std::numeric_limits<double>::quiet_NaN()
                                 : CurveValue(out, before);
    if (out.IsEmpty() && !below.still.IsEmpty()) {
        value = VtValue::Cast<double>(below.still)
                    .GetWithDefault<double>(
                        std::numeric_limits<double>::quiet_NaN());
    }
    if (std::isfinite(value)) {
        AuthorKey(&out, before, value);
    }
    for (const TsKnot &knot : TsKnotMap(out.GetKnots())) {
        if (Within(knot.GetTime(), start, end)) {
            out.RemoveKnot(knot.GetTime());
        }
    }
    for (const TsKnot &knot : take.GetKnots()) {
        out.SetKnot(knot);
    }
    return out;
}

// What samples of an attribute's type read at a time, joined as the stage
// joins them.
VtValue
Between(const UsdAttribute &attr, const Samples &samples, double time)
{
    const auto next = samples.upper_bound(time + kSameTime);
    const VtValue held =
        next == samples.begin() ? next->second : std::prev(next)->second;
    const UsdStageRefPtr aside = UsdStage::CreateInMemory();
    aside->SetInterpolationType(attr.GetStage()->GetInterpolationType());
    const UsdAttribute alone =
        aside->DefinePrim(SdfPath("/Aside"))
            .CreateAttribute(TfToken("value"), attr.GetTypeName());
    for (const auto &[at, value] : samples) {
        alone.Set(value, UsdTimeCode(at));
    }
    VtValue shown;
    return alone.Get(&shown, UsdTimeCode(time)) ? shown : held;
}

Samples
JoinSamples(const UsdAttribute &attr, const Take &below, const Samples &take,
            double start, double end)
{
    Samples out = below.samples;
    const double before = start - 1.0;
    VtValue value = below.still;
    if (!out.empty()) {
        value = Between(attr, out, before);
    }
    const auto held = out.lower_bound(before - kSameTime);
    if (!value.IsEmpty() &&
        (held == out.end() || held->first > before + kSameTime)) {
        out.emplace(before, value);
    }
    for (auto it = out.begin(); it != out.end();) {
        it = Within(it->first, start, end) ? out.erase(it) : std::next(it);
    }
    out.insert(take.begin(), take.end());
    return out;
}

} // namespace

bool
PlanAppend(const UsdStageRefPtr &stage, const SdfLayerRefPtr &source,
           const SdfLayerOffset &when, double at, AppendPlan *out,
           std::string *why)
{
    *out = AppendPlan();
    std::vector<SdfPath> paths;
    source->Traverse(SdfPath::AbsoluteRootPath(), [&](const SdfPath &path) {
        if (path.IsPrimPropertyPath() &&
            !path.ContainsPrimVariantSelection() &&
            source->GetAttributeAtPath(path)) {
            paths.push_back(path);
        }
    });
    std::sort(paths.begin(), paths.end());

    struct Pair {
        SdfPath path;
        Take take, below;
    };
    std::vector<Pair> pairs;
    double first = std::numeric_limits<double>::infinity();
    double last = -first;
    double shown = -first; // the last key of what is there already
    for (const SdfPath &path : paths) {
        Take take = ReadTake(source, path, when);
        if (!take.Animated()) {
            continue;
        }
        const UsdPrim prim = stage->GetPrimAtPath(path.GetPrimPath());
        if (!prim) {
            ++out->skipped;
            continue;
        }
        Take below;
        if (const UsdAttribute attr = prim.GetAttribute(path.GetNameToken())) {
            below = Below(attr, source);
        }
        first = std::min(first, take.First());
        last = std::max(last, take.Last());
        if (below.Animated()) {
            shown = std::max(shown, below.Last());
        }
        pairs.push_back({path, std::move(take), std::move(below)});
    }
    if (pairs.empty()) {
        *why = out->skipped ? "it animates only prims this stage does not have"
                            : "it holds no keys";
        return false;
    }
    if (std::isnan(at)) {
        at = std::isfinite(shown) ? std::floor(shown + kSameTime) + 1.0 : first;
    }
    const SdfLayerOffset shift(at - first);
    out->start = at;
    out->end = shift * last;
    for (Pair &pair : pairs) {
        const SdfAttributeSpecHandle spec =
            source->GetAttributeAtPath(pair.path);
        const UsdAttribute attr = stage->GetAttributeAtPath(pair.path);
        AppendedChannel channel;
        channel.path = pair.path;
        channel.type = attr ? attr.GetTypeName() : spec->GetTypeName();
        channel.variability = SdfVariabilityVarying;
        channel.custom = spec->IsCustom();
        channel.curve = pair.take.spline || pair.below.spline;
        if (channel.curve) {
            const TfType type = channel.type.GetType();
            const TsSpline take = MappedSpline(AsSpline(pair.take, type), type,
                                               1.0, 0.0, shift);
            channel.spline =
                JoinCurves(pair.below, take, out->start, out->end, type);
        } else {
            Samples take;
            for (auto &[time, value] : pair.take.samples) {
                take.emplace(shift * time, std::move(value));
            }
            channel.samples = JoinSamples(attr, pair.below, take, out->start,
                                          out->end);
        }
        out->channels.push_back(std::move(channel));
    }
    return true;
}

bool
WriteAppend(const UsdStageRefPtr &stage, const AppendPlan &plan,
            std::string *why)
{
    // An attribute only the taken layer names comes to the stage first: a
    // change block would keep it from being found.
    for (const AppendedChannel &channel : plan.channels) {
        if (!stage->GetAttributeAtPath(channel.path)) {
            stage->GetPrimAtPath(channel.path.GetPrimPath())
                .CreateAttribute(channel.path.GetNameToken(), channel.type,
                                 channel.custom, channel.variability);
        }
    }
    const UsdEditTarget target = stage->GetEditTarget();
    const SdfLayerHandle layer = target.GetLayer();
    const SdfChangeBlock block;
    for (const AppendedChannel &channel : plan.channels) {
        const UsdAttribute attr = stage->GetAttributeAtPath(channel.path);
        const SdfPath spec = target.MapToSpecPath(channel.path);
        // One kind of animation in the layer: samples would hide a spline.
        if (layer->HasSpec(spec)) {
            layer->EraseField(spec, channel.curve ? SdfFieldKeys->TimeSamples
                                                  : SdfFieldKeys->Spline);
        }
        if (!attr || !(channel.curve ? WriteCurve(attr, false, channel.spline)
                                     : WriteSamples(attr, channel.samples))) {
            *why = "could not write " + channel.path.GetString();
            return false;
        }
    }
    return true;
}

} // namespace ovrig
