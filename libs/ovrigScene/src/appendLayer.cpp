#include "appendLayer.h"

#include "animLayers.h"

#include "pxr/usd/sdf/attributeSpec.h"
#include "pxr/usd/sdf/changeBlock.h"
#include "pxr/usd/sdf/layerUtils.h"
#include "pxr/usd/usd/prim.h"
#include "pxr/usd/usd/primDefinition.h"
#include "pxr/usd/usd/primRange.h"
#include "pxr/usd/usd/stagePopulationMask.h"
#include "pxr/usd/usd/tokens.h"

#include <algorithm>
#include <cmath>
#include <limits>
#include <optional>
#include <set>

namespace ovrig {

namespace {

// An attribute's animation in one layer, or its unanimated value.
struct Take {
    std::optional<TsSpline> spline;
    Samples samples;
    VtValue still;

    bool Animated() const
    {
        return spline || !samples.empty();
    }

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

// What an attribute says on a stage, its keys where `when` takes them.
Take
ReadTake(const UsdAttribute &attr,
         const SdfLayerOffset &when = SdfLayerOffset())
{
    Take out;
    switch (attr.GetResolveInfo().GetSource()) {
    case UsdResolveInfoSourceTimeSamples:
    case UsdResolveInfoSourceValueClips:
        for (auto &[time, value] : ReadSamples(attr)) {
            out.samples.emplace(when * time, std::move(value));
        }
        break;
    case UsdResolveInfoSourceSpline: {
        TsSpline spline = attr.GetSpline();
        spline.BakeInnerLoops();
        if (!spline.IsEmpty()) {
            out.spline =
                MappedSpline(spline, spline.GetValueType(), 1.0, 0.0, when);
        }
        break;
    }
    default:
        break;
    }
    if (!out.Animated()) {
        attr.Get(&out.still, UsdTimeCode::Default());
    }
    return out;
}

// A layer and all it sublayers.
SdfLayerRefPtrVector
WithSublayers(const SdfLayerRefPtr &source)
{
    SdfLayerRefPtrVector out{source};
    for (size_t i = 0; i < out.size(); ++i) {
        for (const std::string &sub : out[i]->GetSubLayerPaths()) {
            const SdfLayerRefPtr layer = SdfLayer::FindOrOpen(
                SdfComputeAssetPathRelativeToLayer(out[i], sub));
            if (layer &&
                std::find(out.begin(), out.end(), layer) == out.end()) {
                out.push_back(layer);
            }
        }
    }
    return out;
}

// Two stages beside the one that is open, of the prims the layer speaks of.
// Its composition answers what each opinion comes to: arcs, clips, sublayers.
struct Beside {
    UsdStageRefPtr with;    // the layer over all others, in its own time
    UsdStageRefPtr without; // the stage as it is without the layer
};

Beside
OpenBeside(const UsdStageRefPtr &stage, const SdfLayerRefPtr &source,
           const UsdStagePopulationMask &mask)
{
    const ArResolverContext context = stage->GetPathResolverContext();
    std::vector<std::string> muted = stage->GetMutedLayers();
    const std::string own = source->GetIdentifier();
    muted.erase(std::remove(muted.begin(), muted.end(), own), muted.end());

    const SdfLayerRefPtr over = SdfLayer::CreateAnonymous("append.usda");
    over->SetTimeCodesPerSecond(source->GetTimeCodesPerSecond());
    std::vector<std::string> under{own};
    if (stage->GetRootLayer() != source) {
        under.push_back(stage->GetRootLayer()->GetIdentifier());
    }
    over->SetSubLayerPaths(under);

    Beside out;
    out.with = UsdStage::OpenMasked(over, SdfLayerHandle(), context, mask,
                                    UsdStage::LoadNone);
    out.without =
        UsdStage::OpenMasked(stage->GetRootLayer(), stage->GetSessionLayer(),
                             context, mask, UsdStage::LoadNone);
    for (const UsdStageRefPtr &each : {out.with, out.without}) {
        if (each) {
            each->SetInterpolationType(stage->GetInterpolationType());
            each->SetLoadRules(stage->GetLoadRules());
        }
    }
    if (out.with) {
        out.with->MuteAndUnmuteLayers(muted, {});
    }
    if (out.without) {
        muted.push_back(own);
        out.without->MuteAndUnmuteLayers(muted, {});
    }
    return out;
}

bool
HasValue(const SdfLayerHandle &layer, const SdfPath &path)
{
    return layer->HasField(path, SdfFieldKeys->Default) ||
           layer->HasField(path, SdfFieldKeys->TimeSamples) ||
           layer->HasField(path, SdfFieldKeys->Spline);
}

bool
Moves(const UsdAttribute &attr)
{
    const UsdResolveInfoSource source = attr.GetResolveInfo().GetSource();
    return source == UsdResolveInfoSourceTimeSamples ||
           source == UsdResolveInfoSourceSpline ||
           source == UsdResolveInfoSourceValueClips;
}

// Whether what an attribute shows is the source's, over other animation:
// `there` is the attribute without the source.
bool
Covers(const UsdAttribute &attr, const UsdAttribute &there,
       const SdfLayerRefPtrVector &source)
{
    if (!attr || !there || !Moves(there)) {
        return false;
    }
    for (const SdfPropertySpecHandle &spec : attr.GetPropertyStack()) {
        if (HasValue(spec->GetLayer(), spec->GetPath())) {
            return std::find(source.begin(), source.end(), spec->GetLayer()) !=
                   source.end();
        }
    }
    return false;
}

// The last key of the stage's own layers but `source`, where it shows.
double
LastKey(const UsdStageRefPtr &stage, const SdfLayerRefPtrVector &source)
{
    double last = -std::numeric_limits<double>::infinity();
    std::set<SdfPath> seen;
    for (const SdfLayerHandle &layer : stage->GetLayerStack()) {
        if (std::find(source.begin(), source.end(), layer) != source.end()) {
            continue;
        }
        const SdfLayerOffset when = stage->GetEditTargetForLocalLayer(layer)
                                        .GetMapFunction()
                                        .GetTimeOffset();
        layer->Traverse(SdfPath::AbsoluteRootPath(), [&](const SdfPath &path) {
            if (!path.IsPrimPropertyPath() ||
                path.ContainsPrimVariantSelection() || !HasValue(layer, path) ||
                !seen.insert(path).second) {
                return;
            }
            const std::set<double> times = layer->ListTimeSamplesForPath(path);
            if (!times.empty()) {
                last = std::max(last, when * *times.rbegin());
                return;
            }
            const SdfAttributeSpecHandle spec = layer->GetAttributeAtPath(path);
            if (spec && spec->HasSpline() && !spec->GetSpline().IsEmpty()) {
                last = std::max(
                    last,
                    when * spec->GetSpline().GetKnots().rbegin()->GetTime());
            }
        });
    }
    return last;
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

// The spline with the repeats of its extrapolation from `from` to `until` as
// keys. A side with such repeats is left holding.
TsSpline
Unrolled(const TsSpline &spline, double from, double until)
{
    if (spline.IsEmpty()) {
        return spline;
    }
    const double first = spline.GetKnots().begin()->GetTime();
    const double last = spline.GetKnots().rbegin()->GetTime();
    const bool pre = spline.GetPreExtrapolation().IsLooping() && from < first;
    const bool post = spline.GetPostExtrapolation().IsLooping() && until > last;
    if (!pre && !post) {
        return spline;
    }
    TsSpline out = spline;
    out.SetKnots(spline.GetKnotsWithLoopsBaked(
        GfInterval(pre ? from : first, post ? until : last)));
    if (pre) {
        out.SetPreExtrapolation(TsExtrapolation(TsExtrapHeld));
    }
    if (post) {
        out.SetPostExtrapolation(TsExtrapolation(TsExtrapHeld));
    }
    return out;
}

// The curve below up to the frame before `start`, then the take, then what
// the curve below holds past the take's end. `begin` is the stage's first
// frame.
TsSpline
JoinCurves(const Take &below, TsSpline take, double start, double end,
           double begin, const TfType &type)
{
    const double before = start - 1.0;
    TsSpline out = AsSpline(below, type);
    if (!out.IsEmpty()) {
        const double first = out.GetKnots().begin()->GetTime();
        const double last = out.GetKnots().rbegin()->GetTime();
        TsExtrapolation lead = out.GetPreExtrapolation();
        // What repeats before the curve is the curve, not the take with it.
        const bool whole = last < start - kSameTime;
        out = Unrolled(out, whole ? std::min(before, first) : begin, before);
        if (whole && lead.IsLooping() && before >= first) {
            if (!lead.loopBoundaryTime) {
                lead.loopBoundaryTime = last;
            }
            out.SetPreExtrapolation(lead);
        }
        EdgeKey(&out, before);
    } else if (!below.still.IsEmpty()) {
        const double value = VtValue::Cast<double>(below.still)
                                 .GetWithDefault<double>(
                                     std::numeric_limits<double>::quiet_NaN());
        if (std::isfinite(value)) {
            AuthorKey(&out, before, value);
        }
    }
    const double first = take.GetKnots().begin()->GetTime();
    TsExtrapolation after = take.GetPostExtrapolation();
    const TsKnotMap stood = out.GetKnots();
    const bool goesOn =
        !stood.empty() && stood.rbegin()->GetTime() > end + kSameTime;
    if (goesOn) {
        EdgeKey(&out, stood.lower_bound(end + kSameTime)->GetTime());
    }
    for (const TsKnot &knot : stood) {
        if (Within(knot.GetTime(), start, end)) {
            out.RemoveKnot(knot.GetTime());
        }
    }
    // The take is all there is between its first key and its last, on every
    // attribute it holds: one whose keys start later or stop sooner shows
    // what it does in the take, not a way there from the keys around it.
    if (out.IsEmpty()) {
        out.SetPreExtrapolation(take.GetPreExtrapolation());
    } else {
        take = Unrolled(take, start, goesOn ? end : start);
        EdgeKey(&take, start);
        if (goesOn) {
            EdgeKey(&take, end);
        }
    }
    for (const TsKnot &knot : take.GetKnots()) {
        if (Within(knot.GetTime(), start, knot.GetTime())) {
            out.SetKnot(knot);
        }
    }
    if (!goesOn) {
        // What repeats after the take is the take.
        if (after.IsLooping() && !after.loopBoundaryTime) {
            after.loopBoundaryTime = first;
        }
        out.SetPostExtrapolation(after);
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
JoinSamples(const UsdAttribute &attr, const Take &below, Samples take,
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
    // As in JoinCurves: the take holds still outside its own keys.
    if (take.begin()->first > start + kSameTime) {
        take.emplace(start, take.begin()->second);
    }
    if (!out.empty() && out.rbegin()->first > end &&
        take.rbegin()->first < end - kSameTime) {
        take.emplace(end, take.rbegin()->second);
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
    const SdfLayerRefPtrVector layers = WithSublayers(source);
    std::set<SdfPath> paths, prims, clipped;
    for (const SdfLayerRefPtr &layer : layers) {
        layer->Traverse(SdfPath::AbsoluteRootPath(), [&](const SdfPath &path) {
            if (path.ContainsPrimVariantSelection()) {
                return;
            }
            if (path.IsPrimPath()) {
                prims.insert(path);
                if (layer->HasField(path, UsdTokens->clips)) {
                    clipped.insert(path);
                }
            } else if (path.IsPrimPropertyPath() &&
                       layer->GetSpecType(path) == SdfSpecTypeAttribute &&
                       HasValue(layer, path)) {
                paths.insert(path);
            }
        });
    }
    UsdStagePopulationMask mask;
    for (const SdfPath &path : prims) {
        if (path.IsRootPrimPath()) {
            mask.Add(path);
        }
    }
    const Beside beside = OpenBeside(stage, source, mask);
    if (!beside.with || !beside.without) {
        *why = "its stage does not open";
        return false;
    }
    // What the layer's clips drive, which it may name nowhere.
    for (const SdfPath &path : clipped) {
        const UsdPrim top = beside.with->GetPrimAtPath(path);
        for (const UsdPrim &prim :
             top ? UsdPrimRange::AllPrims(top) : UsdPrimRange()) {
            for (const UsdAttribute &attr : prim.GetAttributes()) {
                if (attr.GetResolveInfo().GetSource() ==
                    UsdResolveInfoSourceValueClips) {
                    paths.insert(attr.GetPath());
                }
            }
        }
    }

    struct Pair {
        SdfPath path;
        Take take, below;
    };
    std::vector<Pair> pairs;
    double first = std::numeric_limits<double>::infinity();
    double last = -first;
    double shown = LastKey(stage, layers);
    // Where the take shows over other animation, the frames before the join
    // are the others'. An animation layer it brings, or adds a mover to,
    // mixes with those too, so it is off until the take starts. A take that
    // covers nothing leaves what shows before the join as it is.
    const SdfLayerHandleVector on = stage->GetLayerStack(false);
    const bool shows = std::find(on.begin(), on.end(), source) != on.end();
    const bool covers =
        shows && std::any_of(paths.begin(), paths.end(), [&](const auto &path) {
            return Covers(stage->GetAttributeAtPath(path),
                          beside.without->GetAttributeAtPath(path), layers);
        });
    std::set<SdfPath> switches;
    for (const SdfPath &path : covers ? prims : std::set<SdfPath>()) {
        TfToken name;
        VtValue off;
        const UsdPrim prim = beside.with->GetPrimAtPath(path);
        const bool with = switches.count(path.GetParentPath());
        if (!with && AnimLayerSwitch(prim, &name, &off) &&
            !AnimLayerSwitch(beside.without->GetPrimAtPath(path), nullptr,
                             nullptr) &&
            stage->GetPrimAtPath(path)) {
            const SdfPath at = path.AppendProperty(name);
            Pair pair{at, Take(), Take()};
            if (paths.count(at)) {
                pair.take = ReadTake(prim.GetAttribute(name), when);
            } else {
                // Nothing the stage says of it is the take's.
                prim.GetPrimDefinition().GetAttributeFallbackValue(
                    name, &pair.take.still);
            }
            // An earlier join left its own keys in a layer that stays.
            const UsdPrim under = beside.without->GetPrimAtPath(path);
            const UsdAttribute there =
                under ? under.GetAttribute(name) : UsdAttribute();
            if (there) {
                pair.below = ReadTake(there);
            }
            if (!pair.below.Animated()) {
                pair.below.still = off;
            }
            switches.insert(at);
            switches.insert(path);
            pairs.push_back(std::move(pair));
        }
    }
    bool animated = false;
    for (const SdfPath &path : paths) {
        if (switches.count(path)) {
            continue;
        }
        const UsdAttribute from = beside.with->GetAttributeAtPath(path);
        if (!from) {
            continue;
        }
        Take take = ReadTake(from, when);
        const UsdPrim prim = stage->GetPrimAtPath(path.GetPrimPath());
        if (!prim) {
            out->skipped += take.Animated();
            continue;
        }
        const UsdPrim under = beside.without->GetPrimAtPath(path.GetPrimPath());
        const UsdAttribute there =
            under ? under.GetAttribute(path.GetNameToken()) : UsdAttribute();
        Take below = there ? ReadTake(there) : Take();
        if (shows && !below.Animated()) {
            // Moved by nothing but the take, it moves up to the join as it
            // does now.
            below = ReadTake(prim.GetAttribute(path.GetNameToken()));
        }
        if (!take.Animated()) {
            // A value with no keys is part of the take where the stage says
            // another without it. One of a prim the layer itself makes is
            // what that prim is.
            if (take.still.IsEmpty() || !under || !under.IsDefined() ||
                from.GetVariability() == SdfVariabilityUniform ||
                (!below.Animated() && below.still == take.still)) {
                continue;
            }
            if (take.still.IsArrayValued()) {
                ++out->arrays;
                continue;
            }
            pairs.push_back({path, std::move(take), std::move(below)});
            continue;
        }
        animated = true;
        first = std::min(first, take.First());
        last = std::max(last, take.Last());
        if (below.Animated()) {
            shown = std::max(shown, below.Last());
        }
        pairs.push_back({path, std::move(take), std::move(below)});
    }
    if (!animated) {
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
        const UsdAttribute attr = beside.with->GetAttributeAtPath(pair.path);
        AppendedChannel channel;
        channel.path = pair.path;
        channel.type = attr.GetTypeName();
        channel.variability = SdfVariabilityVarying;
        channel.custom = attr.IsCustom();
        channel.curve = pair.take.spline || pair.below.spline;
        if (switches.count(pair.path) && !pair.below.spline &&
            shown > out->end + kSameTime) {
            // What goes on after the take goes on without its layers.
            Samples &keys = pair.below.samples;
            for (const double edge : {out->start - 1.0, out->end + 1.0}) {
                keys.emplace(edge, keys.empty() ? pair.below.still
                                                : Between(attr, keys, edge));
            }
        }
        if (!pair.take.Animated()) {
            // It holds while the take plays.
            pair.take.samples = {{first, pair.take.still}};
        }
        if (channel.curve) {
            const TfType type = channel.type.GetType();
            const TsSpline take =
                MappedSpline(AsSpline(pair.take, type), type, 1.0, 0.0, shift);
            channel.spline = JoinCurves(pair.below, take, out->start, out->end,
                                        stage->GetStartTimeCode(), type);
        } else {
            Samples take;
            for (auto &[time, value] : pair.take.samples) {
                take.emplace(shift * time, std::move(value));
            }
            channel.samples = JoinSamples(attr, pair.below, std::move(take),
                                          out->start, out->end);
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
