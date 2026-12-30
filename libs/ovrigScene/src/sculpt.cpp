#include "sculpt.h"
#include "ovrig/guard.h"

#include "rigExecMath/pointStroke.h"
#include "rigExecMath/sculptMirrorMap.h"
#include "rigExecMath/sculptBrushKernel.h"
#include "rigExecMath/sculptSurface.h"
#include "rigExecMath/skinTable.h"
#include "rigExecMath/weightOps.h"
#include "rigExecMath/weightStroke.h"

#include "pxr/base/gf/vec3d.h"
#include "pxr/base/gf/vec3f.h"
#include "pxr/base/work/loops.h"

#include <algorithm>
#include <atomic>
#include <cmath>
#include <limits>
#include <memory>
#include <numeric>
#include <type_traits>
#include <utility>

#define OVRIG_TELL(message) SceneFail(OVRIG_ERROR, message)

using rigExec::RrVec3f;

namespace {

using PointKind = rigExec::RigExecPointBrushKind;
using WeightKind = rigExec::RigExecWeightBrushKind;

static_assert(int(PointKind::Grab) == OVRIG_BRUSH_GRAB &&
                  int(PointKind::SnakeHook) == OVRIG_BRUSH_SNAKE_HOOK &&
                  int(PointKind::Draw) == OVRIG_BRUSH_DRAW &&
                  int(PointKind::Inflate) == OVRIG_BRUSH_INFLATE &&
                  int(PointKind::Smooth) == OVRIG_BRUSH_SMOOTH_POINTS &&
                  int(PointKind::Sharpen) == OVRIG_BRUSH_SHARPEN_POINTS,
              "the brushes of points are RigExecPointBrushKind's");
static_assert(int(WeightKind::Average) ==
                      OVRIG_BRUSH_AVERAGE - OVRIG_BRUSH_ADD &&
                  int(WeightKind::Gradient) ==
                      OVRIG_BRUSH_GRADIENT - OVRIG_BRUSH_ADD,
              "the brushes of weights are RigExecWeightBrushKind's");
static_assert(sizeof(RrVec3f) == 3 * sizeof(float) &&
                  sizeof(GfVec3f) == sizeof(RrVec3f) &&
                  sizeof(int) == sizeof(uint32_t),
              "points and indices cross as plain numbers");

// Spreads a kernel's loops over OpenUSD's threads. Called from the thread
// that draws and, for a mesh being prepared, a worker, at once.
void
RunRanges(size_t count, size_t grain, const rigExec::RigExecRangeBody &body)
{
    WorkParallelForN(
        count, [&body](size_t begin, size_t end) { body(begin, end); }, grain);
}

RrVec3f
ToKernel(const GfVec3d &v)
{
    return RrVec3f(float(v[0]), float(v[1]), float(v[2]));
}

GfVec3d
ToGf(const RrVec3f &v)
{
    return GfVec3d(v[0], v[1], v[2]);
}

GfVec3d
ToGf(const double v[3])
{
    return GfVec3d(v[0], v[1], v[2]);
}

const RrVec3f *
AsKernel(const VtVec3fArray &points)
{
    return reinterpret_cast<const RrVec3f *>(points.cdata());
}

const uint32_t *
AsIndices(const int *indices)
{
    return reinterpret_cast<const uint32_t *>(indices);
}

} // namespace

namespace ovrig {

// How a sample answers in a pose, found while the mesh is already drawn on.
// What it has is written before `state` says so and not after.
struct Standing {
    std::shared_ptr<const SculptPose> pose;
    std::vector<ovrig_path_id_t> ids; // of the pose's samples
    size_t count = 0; // of the points it is for
    std::atomic<int> state{OVRIG_SCULPT_PREPARING};
    std::string reason;
    rigExec::RigExecPosedMeasure measured;
    std::vector<float> parts; // of each sample
    std::vector<std::pair<SdfPath, std::string>> refused;
    std::vector<ovrig_refused_shape_t> refusals; // those, by id
    // The mesh without the samples but with the others of their shapes, where
    // `partial` asks for it.
    bool partial = false;
    std::vector<GfVec3f> base;
};

} // namespace ovrig

struct ovrig_standing {
    std::shared_ptr<ovrig::Standing> found;
    // Or a rig to be made ready ahead of its shapes. Neither: what was let go
    // of is closed.
    std::shared_ptr<ovrig::RigSession> rig;
    // Or this.
    std::function<void()> work;
};

ovrig_standing_t *
ovrig::StandingAhead(std::shared_ptr<RigSession> rig)
{
    return new ovrig_standing{nullptr, std::move(rig), {}};
}

ovrig_standing_t *
ovrig::WorkAhead(std::function<void()> work)
{
    return new ovrig_standing{nullptr, nullptr, std::move(work)};
}

ovrig::Topologies::Ptr
ovrig::Topologies::Of(const VtIntArray &counts, const VtIntArray &indices,
                      size_t points, bool leftHanded, std::string *why)
{
    const std::lock_guard<std::mutex> lock(_held);
    const auto at = std::find_if(_made.begin(), _made.end(), [&](const One &o) {
        return o.Is(counts, indices, points, leftHanded);
    });
    if (at != _made.end()) {
        std::rotate(at, at + 1, _made.end());
        return _made.back().made;
    }
    const rigExec::RigExecRangeRunner ranges = RunRanges;
    Ptr made = rigExec::RigExecSculptTopology::Create(
        points, counts.cdata(), counts.size(), indices.cdata(), indices.size(),
        why, leftHanded, &ranges);
    if (made) {
        if (_made.size() == 4) { // a body with what it wears
            _made.erase(_made.begin());
        }
        _made.push_back({counts, indices, made});
    }
    return made;
}

bool
ovrig::Topologies::Has(const VtIntArray &counts, const VtIntArray &indices,
                       size_t points, bool leftHanded)
{
    const std::unique_lock<std::mutex> lock(_held, std::try_to_lock);
    return !lock ||
           std::any_of(_made.begin(), _made.end(), [&](const One &one) {
               return one.Is(counts, indices, points, leftHanded);
           });
}

struct ovrig_sculpt {
    // What it points to is here.
    ovrig_sculpt_desc_t desc{};
    std::vector<ovrig_path_id_t> shapes;
    std::vector<int> hand; // the influences
    // As last read. Its arrays are shared with the stage's until either is
    // written.
    ovrig::SculptSource source;
    std::atomic<int> state{OVRIG_SCULPT_PREPARING};
    std::string reason;

    // Points are worked on in the mesh's own space, weights on the mesh as
    // it is in the world, where a brush is round.
    GfMatrix4d toWorld{1.0}, toLocal{1.0};
    double scale = 1.0; // surface units to a world unit
    std::unique_ptr<rigExec::RigExecSculptSurface> surface;

    // Points: as authored, and as shown when no stroke is under way.
    std::vector<RrVec3f> authored, rested;
    bool deformed = false;
    // Weights: the target's, and for an influence the table it is of.
    std::vector<float> field;
    rigExec::RigExecSkinTable table;
    // Whether a stroke has changed the table since it was read: an undo
    // may bring back the very arrays it was read from.
    bool strayed = false;
    // Points held, and what each showed before.
    std::vector<int> held;
    std::vector<RrVec3f> heldFrom;
    std::vector<float> heldTo; // as authored

    // OVRIG_SCULPT_SHAPE: how the samples answer in the pose.
    std::shared_ptr<ovrig::Standing> standing;
    // Points that show the offsets longer or shorter than they are, and those
    // a stroke put back and has yet to tell of.
    std::vector<int> scaled, owed;
    // Several samples: the offsets of each, a point, once a brush of offsets
    // asked. Any other stroke changes them by what is found when it lands.
    std::vector<std::vector<RrVec3f>> own;
    bool ownStale = false, overOwn = false;
    // Another edit has moved what `Standing::base` is of.
    bool baseStale = false;
    std::vector<std::vector<uint32_t>> ownPoints;
    std::vector<std::vector<float>> ownOffsets;
    std::vector<ovrig_shape_deltas_t> ownDeltas;

    rigExec::RigExecPointStroke points;
    rigExec::RigExecWeightStroke weights;
    bool normalise = false;
    std::vector<uint32_t> locks;
    // Whether the weight stroke is over the table, and not the field alone.
    bool overTable = false;

    // Across each axis, once something asked.
    struct Mirror {
        rigExec::RigExecSculptMirrorMap::Ptr map;
        rigExec::RigExecInfluencePairs influences;
        std::string why; // it cannot be
    };
    std::unique_ptr<Mirror> mirrors[3];

    std::vector<uint32_t> partners;
    std::vector<ovrig_skin_share_t> shares;

    // What the last call answered with.
    std::vector<rigExec::RigExecSculptSample> samples;
    std::vector<uint32_t> outIndices;
    std::vector<float> outValues, outBefore, outAfter;
    std::vector<int> reached;
    std::vector<float> distances;
    std::vector<float> rim;
    // Per point: its distance in the reach being answered.
    std::vector<float> farOf;

    bool OfPoints() const
    {
        return desc.target == OVRIG_SCULPT_POINTS ||
               desc.target == OVRIG_SCULPT_SHAPE;
    }
    // Whether a brush of offsets works on each sample's own.
    bool Several() const
    {
        return desc.target == OVRIG_SCULPT_SHAPE && shapes.size() > 1;
    }
    void Aim(const uint32_t *influences, uint32_t count)
    {
        hand.assign(influences, influences + count);
        desc.influences = AsIndices(hand.data());
        desc.count = count;
    }
    // What the influences in hand have of a point together.
    float Together(size_t p) const
    {
        float sum = 0.0f;
        for (const int influence : hand) {
            sum += table.Weight(p, influence);
        }
        return sum;
    }
    bool Ready() const
    {
        return state.load(std::memory_order_acquire) == OVRIG_SCULPT_READY;
    }
    bool Stroking() const
    {
        return points.IsActive() || weights.IsActive();
    }

    // The points the surface is made of.
    std::vector<RrVec3f> SurfacePoints() const
    {
        const RrVec3f *const from = AsKernel(source.shown);
        std::vector<RrVec3f> out(from, from + source.shown.size());
        if (!OfPoints()) {
            RunRanges(out.size(), 4096, [&](size_t begin, size_t end) {
                for (size_t i = begin; i < end; ++i) {
                    out[i] = ToKernel(source.toWorld.Transform(
                        GfVec3d(source.shown.cdata()[i])));
                }
            });
        }
        return out;
    }

    void Place()
    {
        if (OfPoints()) {
            toWorld = source.toWorld;
            toLocal = toWorld.GetInverse();
            // By volume: a mesh scaled unevenly has a round brush all the
            // same.
            scale = std::cbrt(std::abs(toLocal.GetDeterminant3()));
        }
    }

    // Reads the values out of `source`.
    void TakeValues()
    {
        if (OfPoints()) {
            const RrVec3f *const from = AsKernel(source.authored);
            authored.assign(from, from + source.authored.size());
            deformed = Deforms();
            return;
        }
        if (desc.target == OVRIG_SCULPT_WEIGHTS) {
            field = source.field;
            return;
        }
        const size_t count = source.shown.size();
        table.influenceCount = source.influenceCount;
        table.elementSize = source.elementSize;
        table.indices.assign(source.jointIndices.cbegin(),
                             source.jointIndices.cend());
        table.weights.assign(source.jointWeights.cbegin(),
                             source.jointWeights.cend());
        if (table.weights.empty()) {
            table.elementSize = 1;
            table.indices.assign(count, 0);
            table.weights.assign(count, 0.0f);
        }
        TakeInfluences();
    }

    // Reads the weights of those in hand out of the table.
    void TakeInfluences()
    {
        const size_t count = table.PointCount();
        // The stroke is to find room on every point, as the edit makes it.
        const size_t size = size_t(table.elementSize);
        std::vector<uint8_t> held(size_t(table.influenceCount));
        for (const int influence : hand) {
            held[size_t(influence)] = 1;
        }
        size_t most = 0; // of the others
        for (size_t p = 0; p < count; ++p) {
            size_t others = 0;
            for (size_t k = p * size; k < (p + 1) * size; ++k) {
                others += table.weights[k] > 0.0f &&
                          !held[size_t(table.indices[k])];
            }
            most = std::max(most, others);
        }
        if (most + hand.size() > size) {
            table.SetElementSize(int(most + hand.size()));
        }
        field.resize(count);
        for (size_t p = 0; p < count; ++p) {
            field[p] = Together(p);
        }
    }

    // Each sample's offsets as a brush of offsets reads them.
    void TakeOwn()
    {
        if (own.size() == source.own.size()) {
            return;
        }
        own.assign(source.own.size(), {});
        for (size_t s = 0; s < own.size(); ++s) {
            const rigExec::RigExecShapeDeltas &from = source.own[s];
            own[s].assign(source.shown.size(), RrVec3f(0.0f));
            for (size_t i = 0; i < from.indices.size(); ++i) {
                const size_t p = size_t(from.indices[i]);
                if (p < own[s].size()) {
                    const GfVec3f &by = from.offsets[i];
                    own[s][p] = RrVec3f(by[0], by[1], by[2]);
                }
            }
        }
    }
    // What the stroke that ended did to them.
    void TellOwn(ovrig_stroke_t *stroke)
    {
        ownPoints.resize(own.size());
        ownOffsets.resize(own.size());
        ownDeltas.clear();
        for (size_t s = 0; s < own.size(); ++s) {
            const rigExec::RigExecSculptDeltas done = points.OwnDeltas(s);
            ownPoints[s].assign(done.indices.begin(), done.indices.end());
            ownOffsets[s].clear();
            for (size_t i = 0; i < done.deltas.size(); ++i) {
                const RrVec3f &by = done.deltas[i];
                ownOffsets[s].insert(ownOffsets[s].end(),
                                     {by[0], by[1], by[2]});
                own[s][ownPoints[s][i]] += by;
            }
            ownDeltas.push_back({ownPoints[s].data(), ownOffsets[s].data(),
                                 uint32_t(ownPoints[s].size())});
        }
        stroke->own = ownDeltas.data();
        stroke->own_count = uint32_t(ownDeltas.size());
    }

    // Ends a look at the offsets scaled.
    void PutBack()
    {
        std::vector<RrVec3f> to;
        for (const int p : scaled) {
            to.push_back(rested[size_t(p)]);
        }
        surface->MovePoints(scaled.data(), to.data(), scaled.size());
        owed.insert(owed.end(), scaled.begin(), scaled.end());
        scaled.clear();
    }
    // Adds the points that put back to the answer.
    void TellOwed()
    {
        if (owed.empty()) {
            return;
        }
        std::vector<uint32_t> told = outIndices;
        std::sort(told.begin(), told.end());
        const RrVec3f *const now = surface->Points();
        for (const int p : owed) {
            if (!std::binary_search(told.begin(), told.end(), uint32_t(p))) {
                outIndices.push_back(uint32_t(p));
                outValues.insert(outValues.end(),
                                 {now[p][0], now[p][1], now[p][2]});
            }
        }
        owed.clear();
    }

    const Mirror &Across(uint32_t axis)
    {
        std::unique_ptr<Mirror> &kept = mirrors[axis];
        if (kept) {
            return *kept;
        }
        kept = std::make_unique<Mirror>();
        if (source.rest.size() != source.shown.size()) {
            kept->why = "the mesh has no points at rest to pair";
            return *kept;
        }
        kept->map = rigExec::RigExecSculptMirrorMap::BuildCentred(
            AsKernel(source.rest), source.rest.size(), int(axis));
        const size_t alone =
            kept->map ? kept->map->seamCount + kept->map->unmatchedCount : 0;
        if (!kept->map || alone >= source.rest.size()) {
            kept->why = std::string("the mesh is not symmetric across ") +
                        "xyz"[axis];
            return *kept;
        }
        if (desc.target != OVRIG_SCULPT_INFLUENCE) {
            return *kept;
        }
        if (!source.restless.empty()) {
            kept->why = source.restless;
        } else if (!rigExec::RigExecPairInfluences(
                       reinterpret_cast<const RrVec3f *>(
                           source.influenceRests.data()),
                       source.influenceNames.data(),
                       source.influenceRests.size(), &kept->influences,
                       int(axis), kept->map->plane)) {
            kept->why = "the joints cannot be paired";
        }
        return *kept;
    }
    // Why a stroke cannot be mirrored there, or nothing.
    std::string NoMirror(const Mirror &mirror) const
    {
        if (!mirror.why.empty() || desc.target != OVRIG_SCULPT_INFLUENCE ||
            std::any_of(hand.begin(), hand.end(), [&](int influence) {
                return mirror.influences.partner[size_t(influence)] >= 0;
            })) {
            return mirror.why;
        }
        return hand.size() == 1 ? source.influenceNames[size_t(hand[0])] +
                                      " has no joint across from it"
                                : "none of the joints has one across from it";
    }

    // Whether a rig has the points elsewhere than the stage. A float's trip
    // through a rig that moves nothing costs a large scene a little.
    bool Deforms() const
    {
        const GfVec3f *const shown = source.shown.cdata();
        const GfVec3f *const rest = source.authored.cdata();
        if (shown == rest) {
            return false;
        }
        float size = 1.0f;
        for (size_t i = 0; i < source.shown.size(); ++i) {
            for (int k = 0; k < 3; ++k) {
                size = std::max(size, std::abs(shown[i][k]));
            }
        }
        const float slack = size * 1e-5f;
        for (size_t i = 0; i < source.shown.size(); ++i) {
            for (int k = 0; k < 3; ++k) {
                if (!(std::abs(shown[i][k] - rest[i][k]) <= slack)) {
                    return true;
                }
            }
        }
        return false;
    }

    // A frame that turns with the surface at a point: along its first edge,
    // its normal, and what is square to both, as long as that edge.
    template <class Read>
    bool Frame(int p, const Read &read, RrVec3f out[3]) const
    {
        const auto &topology = surface->Topology();
        const auto faces = topology.Faces(p);
        if (faces.empty()) {
            return false;
        }
        const auto corners = topology.Corners(faces[0]);
        size_t at = 0;
        while (at < corners.size() && corners[at] != p) {
            ++at;
        }
        if (at == corners.size()) {
            return false;
        }
        const RrVec3f along = read(corners[(at + 1) % corners.size()]) - read(p);
        const RrVec3f normal =
            rigExec::RigExecPointNormalKernel<RrVec3f>(topology, p, read);
        RrVec3f x = rigExec::RigExecTangentPartKernel(along, normal);
        const float length = along.GetLength(), flat = x.GetLength();
        if (!(length > 0.0f) || !(flat > 0.0f) ||
            !(normal.GetLengthSq() > 0.0f)) {
            return false;
        }
        x *= 1.0f / flat;
        out[0] = x * length;
        out[1] = rigExec::surfaceSnapDetail::Cross(normal, x) * length;
        out[2] = normal * length;
        return true;
    }

    // A move of a point on one shape of the mesh as the same move on the
    // other, turned and sized as the surface there is.
    RrVec3f Carried(int p, const RrVec3f &by, const std::vector<RrVec3f> &from,
                    const std::vector<RrVec3f> &to) const
    {
        RrVec3f here[3], there[3];
        if (!Frame(p, [&](int i) { return from[size_t(i)]; }, here) ||
            !Frame(p, [&](int i) { return to[size_t(i)]; }, there)) {
            return by;
        }
        RrVec3f out(0.0f);
        for (int k = 0; k < 3; ++k) {
            out += there[k] * ((by * here[k]) / here[k].GetLengthSq());
        }
        return out;
    }

    ovrig_sculpt_change_t Answer()
    {
        return {outIndices.data(), outValues.data(),
                uint32_t(outIndices.size())};
    }
    ovrig_sculpt_change_t Tell(const rigExec::RigExecSculptChange &change)
    {
        outIndices.assign(change.indices.begin(), change.indices.end());
        const float *const xyz =
            reinterpret_cast<const float *>(change.points.data());
        outValues.assign(xyz, xyz + 3 * change.points.size());
        TellOwed();
        return Answer();
    }
    ovrig_sculpt_change_t Tell(const rigExec::RigExecWeightChange &change)
    {
        outIndices.assign(change.indices.begin(), change.indices.end());
        outValues.resize(outIndices.size());
        for (size_t i = 0; i < outIndices.size(); ++i) {
            const size_t p = outIndices[i];
            if (overTable) {
                field[p] = Together(p);
            }
            outValues[i] = field[p];
        }
        if (desc.target == OVRIG_SCULPT_INFLUENCE && !overTable) {
            // The table goes along, its other weights as they are.
            rigExec::RigExecSetSkinWeights(&table, hand.front(),
                                           change.indices.data(),
                                           outValues.data(), outValues.size(),
                                           true, false, nullptr);
        }
        return Answer();
    }

    // Whether every point has the same influences at the same weights.
    bool SameRows(const rigExec::RigExecSkinTable &other) const
    {
        const size_t count = table.PointCount();
        if (other.PointCount() != count) {
            return false;
        }
        const auto within = [](const rigExec::RigExecSkinTable &a,
                               const rigExec::RigExecSkinTable &b, size_t p) {
            const size_t size = size_t(a.elementSize);
            for (size_t k = p * size; k < (p + 1) * size; ++k) {
                if (a.weights[k] > 0.0f &&
                    a.Weight(p, a.indices[k]) != b.Weight(p, a.indices[k])) {
                    return false;
                }
            }
            return true;
        };
        std::atomic<bool> same{true};
        RunRanges(count, 4096, [&](size_t begin, size_t end) {
            for (size_t p = begin; p < end && same; ++p) {
                if (!within(table, other, p) || !within(other, table, p)) {
                    same = false;
                }
            }
        });
        return same;
    }

    // Puts points somewhere, and says so in the answer.
    void Move(const std::vector<int> &which, const std::vector<RrVec3f> &to)
    {
        surface->MovePoints(which.data(), to.data(), which.size());
        for (size_t i = 0; i < which.size(); ++i) {
            outIndices.push_back(uint32_t(which[i]));
            outValues.insert(outValues.end(), {to[i][0], to[i][1], to[i][2]});
        }
    }
};

namespace ovrig {

ovrig_sculpt_t *
OpenSculpt(const ovrig_sculpt_desc_t &desc, SculptSource source)
{
    auto sculpt = std::make_unique<ovrig_sculpt>();
    sculpt->desc = desc;
    sculpt->desc.samples = nullptr;
    sculpt->desc.influences = nullptr;
    if (desc.target == OVRIG_SCULPT_SHAPE) {
        sculpt->shapes.assign(desc.samples, desc.samples + desc.count);
        sculpt->desc.samples = sculpt->shapes.data();
    } else if (desc.target == OVRIG_SCULPT_INFLUENCE) {
        sculpt->Aim(desc.influences, desc.count);
    }
    sculpt->source = std::move(source);
    if (sculpt->source.pose) {
        sculpt->standing = std::make_shared<Standing>();
        sculpt->standing->pose = sculpt->source.pose;
        sculpt->standing->ids = sculpt->shapes;
        sculpt->standing->count = sculpt->source.shown.size();
        sculpt->standing->partial = sculpt->source.partial;
    }
    // Ownership passes to the caller until ovrig_sculpt_close.
    return sculpt.release();
}

const ovrig_sculpt_desc_t &
SculptTarget(const ovrig_sculpt_t &sculpt)
{
    return sculpt.desc;
}

ovrig_status_t
SyncSculpt(ovrig_sculpt_t *sculpt, SculptSource source, uint32_t *out_changed)
{
    const char *const call = "ovrig_scene_sculpt_sync";
    *out_changed = 0;
    if (sculpt->Stroking()) {
        return SceneFail(OVRIG_PENDING,
                         std::string(call) + ": a stroke is under way");
    }
    if (!sculpt->Ready()) {
        return SceneFail(OVRIG_PENDING, std::string(call) + ": not ready");
    }
    SculptSource &have = sculpt->source;
    if (source.mesh != have.mesh ||
        source.shown.size() != have.shown.size() ||
        source.leftHanded != have.leftHanded ||
        source.counts != have.counts || source.indices != have.indices) {
        return SceneFail(OVRIG_NOT_FOUND,
                         std::string(call) + ": the mesh has other faces");
    }
    if (source.pose != have.pose) {
        return SceneFail(OVRIG_NOT_FOUND,
                         std::string(call) + ": the rig is in another pose");
    }
    const bool influence = sculpt->desc.target == OVRIG_SCULPT_INFLUENCE;
    if (influence && source.influenceCount != have.influenceCount) {
        return SceneFail(OVRIG_NOT_FOUND,
                         std::string(call) + ": the mover has other influences");
    }
    // Against what the object has: the strokes it made since it was read
    // are news to `have` and none to it.
    bool values = false;
    if (sculpt->OfPoints()) {
        sculpt->held.clear();
        sculpt->heldFrom.clear();
        sculpt->heldTo.clear();
        values = !std::equal(sculpt->authored.begin(), sculpt->authored.end(),
                             AsKernel(source.authored));
    } else if (!influence) {
        values = source.field != sculpt->field;
    } else if (sculpt->strayed ||
               !source.jointIndices.IsIdentical(have.jointIndices) ||
               !source.jointWeights.IsIdentical(have.jointWeights)) {
        const rigExec::RigExecSkinTable before = std::move(sculpt->table);
        have.jointIndices = source.jointIndices;
        have.jointWeights = source.jointWeights;
        have.elementSize = source.elementSize;
        sculpt->TakeValues();
        sculpt->strayed = false;
        values = !sculpt->SameRows(before);
    }
    // A mirror goes by the shape the object was opened on, or a stroke on
    // one side would end it.
    source.rest = have.rest;
    if (source.influenceRests != have.influenceRests ||
        source.influenceNames != have.influenceNames ||
        source.restless != have.restless) {
        for (std::unique_ptr<ovrig_sculpt::Mirror> &mirror : sculpt->mirrors) {
            mirror.reset();
        }
    }
    const bool turned = source.toWorld != have.toWorld;
    sculpt->baseStale =
        sculpt->baseStale || (have.partial && source.base != have.base);
    have = std::move(source);
    if (!influence && values) {
        sculpt->TakeValues();
    }
    sculpt->own.clear();
    sculpt->ownStale = false;
    sculpt->scaled.clear();
    sculpt->Place();
    if (sculpt->OfPoints()) {
        sculpt->deformed = sculpt->Deforms();
    }
    std::vector<RrVec3f> shown = sculpt->SurfacePoints();
    const RrVec3f *const now = sculpt->surface->Points();
    const bool moved = !std::equal(shown.begin(), shown.end(), now);
    if (moved) {
        sculpt->surface->SetPoints(shown.data());
    }
    if (sculpt->OfPoints()) {
        sculpt->rested = std::move(shown);
    }
    *out_changed = (moved || turned ? OVRIG_SCULPT_MOVED : 0) |
                   (values ? OVRIG_SCULPT_VALUES : 0);
    return OVRIG_OK;
}

} // namespace ovrig

using ovrig::SceneFail;

namespace {

ovrig_status_t
NeedReady(const ovrig_sculpt_t *sculpt, bool given, const char *call)
{
    if (!sculpt || !given) {
        return SceneFail(OVRIG_INVALID_ARGUMENT, std::string(call) + ": null");
    }
    if (!sculpt->Ready()) {
        return SceneFail(OVRIG_PENDING, std::string(call) + ": not ready");
    }
    return OVRIG_OK;
}

ovrig_status_t
NeedStroke(const ovrig_sculpt_t *sculpt, bool given, const char *call)
{
    if (const ovrig_status_t s = NeedReady(sculpt, given, call)) {
        return s;
    }
    if (!sculpt->Stroking()) {
        return SceneFail(OVRIG_NOT_FOUND, std::string(call) + ": no stroke");
    }
    return OVRIG_OK;
}

ovrig_status_t
NeedSkin(const ovrig_sculpt_t *sculpt, bool given, const char *call)
{
    if (const ovrig_status_t s = NeedReady(sculpt, given, call)) {
        return s;
    }
    if (sculpt->desc.target != OVRIG_SCULPT_INFLUENCE) {
        return SceneFail(OVRIG_UNAVAILABLE,
                         std::string(call) + ": it is of no skin");
    }
    return OVRIG_OK;
}

ovrig_status_t
NeedInfluences(const ovrig_sculpt_t &sculpt, const uint32_t *influences,
               uint32_t count, const char *call)
{
    for (uint32_t i = 0; i < count; ++i) {
        if (influences[i] >= uint32_t(sculpt.table.influenceCount)) {
            return SceneFail(OVRIG_NOT_FOUND, std::string(call) +
                                                  ": no influence " +
                                                  std::to_string(influences[i]));
        }
    }
    return OVRIG_OK;
}

void
TellShares(ovrig_sculpt_t *sculpt,
           const std::vector<rigExec::RigExecInfluenceShare> &shares,
           const ovrig_skin_share_t **out_shares, uint32_t *out_count)
{
    sculpt->shares.clear();
    for (const rigExec::RigExecInfluenceShare &share : shares) {
        sculpt->shares.push_back({uint32_t(share.influence),
                                  uint32_t(share.points), share.mean,
                                  share.most});
    }
    *out_shares = sculpt->shares.data();
    *out_count = uint32_t(sculpt->shares.size());
}

} // namespace

extern "C" {

void
ovrig_sculpt_close(ovrig_sculpt_t *sculpt)
try {
    std::unique_ptr<ovrig_sculpt> owned(sculpt);
}
OVRIG_GUARD_VOID

ovrig_status_t
ovrig_sculpt_prepare(ovrig_sculpt_t *sculpt)
try {
    if (!sculpt) {
        return SceneFail(OVRIG_INVALID_ARGUMENT, "ovrig_sculpt_prepare: null");
    }
    if (sculpt->state.load() != OVRIG_SCULPT_PREPARING) {
        return OVRIG_OK;
    }
    const auto refuse = [sculpt](std::string why) {
        sculpt->reason = std::move(why);
        sculpt->state.store(OVRIG_SCULPT_REFUSED, std::memory_order_release);
        return SceneFail(OVRIG_INVALID_ARGUMENT, sculpt->reason);
    };
    const ovrig::SculptSource &source = sculpt->source;
    const rigExec::RigExecRangeRunner ranges = RunRanges;
    std::string why;
    const auto topology =
        source.topologies->Of(source.counts, source.indices,
                              source.shown.size(), source.leftHanded, &why);
    if (!topology) {
        return refuse("the mesh cannot be worked on: " + why);
    }
    sculpt->Place();
    sculpt->TakeValues();
    if (sculpt->desc.target == OVRIG_SCULPT_INFLUENCE &&
        !sculpt->table.IsValid(&why)) {
        return refuse("its joint weights cannot be painted: " + why);
    }
    std::vector<RrVec3f> shown = sculpt->SurfacePoints();
    sculpt->surface = std::make_unique<rigExec::RigExecSculptSurface>(
        topology, shown.data(), ranges);
    if (sculpt->OfPoints()) {
        sculpt->rested = std::move(shown);
    }
    sculpt->state.store(OVRIG_SCULPT_READY, std::memory_order_release);
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_sculpt_state(const ovrig_sculpt_t *sculpt,
                   ovrig_sculpt_state_t *out_state, ovrig_str_t *out_reason)
try {
    if (!sculpt || !out_state || !out_reason) {
        return SceneFail(OVRIG_INVALID_ARGUMENT, "ovrig_sculpt_state: null");
    }
    *out_state =
        ovrig_sculpt_state_t(sculpt->state.load(std::memory_order_acquire));
    *out_reason = *out_state == OVRIG_SCULPT_REFUSED
                      ? ovrig_str_t{sculpt->reason.data(),
                                    sculpt->reason.size()}
                      : ovrig_str_t{};
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_sculpt_info(const ovrig_sculpt_t *sculpt, ovrig_sculpt_info_t *out_info)
try {
    if (const ovrig_status_t s =
            NeedReady(sculpt, out_info, "ovrig_sculpt_info")) {
        return s;
    }
    *out_info = ovrig_sculpt_info_t{};
    out_info->mesh = sculpt->source.mesh;
    out_info->point_count = uint32_t(sculpt->surface->PointCount());
    out_info->face_count = uint32_t(sculpt->surface->Topology().FaceCount());
    out_info->components = sculpt->OfPoints() ? 3 : 1;
    out_info->deformed = sculpt->deformed;
    const RrVec3f *const points = sculpt->surface->Points();
    RrVec3f lo(std::numeric_limits<float>::infinity()), hi = -lo;
    for (uint32_t i = 0; i < out_info->point_count; ++i) {
        for (int k = 0; k < 3; ++k) {
            // A number that is none is passed over.
            lo[k] = points[i][k] < lo[k] ? points[i][k] : lo[k];
            hi[k] = points[i][k] > hi[k] ? points[i][k] : hi[k];
        }
    }
    GfVec3d low(std::numeric_limits<double>::infinity()), high = -low;
    for (int corner = 0; corner < 8; ++corner) {
        const GfVec3d at = sculpt->toWorld.Transform(
            GfVec3d((corner & 1) ? hi[0] : lo[0], (corner & 2) ? hi[1] : lo[1],
                    (corner & 4) ? hi[2] : lo[2]));
        for (int k = 0; k < 3; ++k) {
            low[k] = std::min(low[k], at[k]);
            high[k] = std::max(high[k], at[k]);
        }
    }
    for (int k = 0; k < 3; ++k) {
        out_info->bounds_min[k] = low[k];
        out_info->bounds_max[k] = high[k];
    }
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_sculpt_standing(const ovrig_sculpt_t *sculpt,
                      ovrig_standing_t **out_standing)
try {
    if (!sculpt || !out_standing) {
        return SceneFail(OVRIG_INVALID_ARGUMENT,
                         "ovrig_sculpt_standing: null");
    }
    if (!sculpt->standing) {
        return SceneFail(OVRIG_UNAVAILABLE,
                         "ovrig_sculpt_standing: it is of no shape");
    }
    *out_standing = new ovrig_standing{sculpt->standing, nullptr, {}};
    return OVRIG_OK;
}
OVRIG_GUARD

struct ovrig_trial {
    std::shared_ptr<const ovrig::SculptPose> pose;
    rigExec::RigExecPointOffsets moves;
    size_t n = 0;
};

ovrig_status_t
ovrig_sculpt_trial(const ovrig_sculpt_t *sculpt, const ovrig_stroke_t *stroke,
                   uint32_t n, ovrig_trial_t **out_trial)
try {
    const std::string call = "ovrig_sculpt_trial: ";
    if (!sculpt || !out_trial || !stroke ||
        (stroke->count &&
         (!stroke->indices || !stroke->before || !stroke->after))) {
        return SceneFail(OVRIG_INVALID_ARGUMENT, call + "no stroke");
    }
    *out_trial = nullptr;
    if (!sculpt->source.pose || stroke->own_count ||
        stroke->pose != sculpt->source.pose->id) {
        return SceneFail(OVRIG_UNAVAILABLE,
                         call + "it is on no shape in this pose");
    }
    auto trial = std::make_unique<ovrig_trial>();
    trial->pose = sculpt->source.pose;
    trial->n = n;
    trial->moves = ovrig::StrokeMoves(stroke->indices, stroke->before,
                                      stroke->after, stroke->count, nullptr);
    *out_trial = trial.release();
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_trial_find(ovrig_trial_t *trial)
try {
    if (!trial) {
        return SceneFail(OVRIG_INVALID_ARGUMENT, "ovrig_trial_find: null");
    }
    // Held until it is read: a stroke that lands may stand it elsewhere.
    const ovrig::LayerLock lock;
    if (trial->pose.use_count() == 1) {
        return OVRIG_OK; // the mesh was closed while this waited
    }
    ovrig::PosedSample &sample = *trial->pose->sample;
    std::string why;
    bool known = false;
    if (!sample.Stand(trial->pose->pose, &why)) {
        why = "the shape cannot take the stroke: " + why;
    } else if (sample.Carry(trial->n, trial->moves, &known, &why)) {
        return OVRIG_OK;
    }
    return SceneFail(OVRIG_UNAVAILABLE, why);
}
OVRIG_GUARD

void
ovrig_trial_close(ovrig_trial_t *trial)
try {
    delete trial;
}
OVRIG_GUARD_VOID

ovrig_status_t
ovrig_sculpt_stands(const ovrig_sculpt_t *sculpt, bool *out_stands)
try {
    const char *const call = "ovrig_sculpt_stands";
    ovrig_sculpt_pose_t pose;
    if (!out_stands) {
        return SceneFail(OVRIG_INVALID_ARGUMENT, std::string(call) + ": null");
    }
    if (const ovrig_status_t s = ovrig_sculpt_pose(sculpt, &pose)) {
        return s;
    }
    const ovrig::LayerLock lock(std::try_to_lock);
    if (!lock) {
        return SceneFail(OVRIG_PENDING,
                         std::string(call) + ": the layers are in use");
    }
    const ovrig::SculptPose &in = *sculpt->standing->pose;
    *out_stands = in.sample->IsAt(in.pose) && in.sample->Prepared();
    return OVRIG_OK;
}
OVRIG_GUARD

void
ovrig_standing_close(ovrig_standing_t *standing)
try {
    delete standing;
}
OVRIG_GUARD_VOID

ovrig_status_t
ovrig_standing_find(ovrig_standing_t *standing)
try {
    if (!standing) {
        return SceneFail(OVRIG_INVALID_ARGUMENT, "ovrig_standing_find: null");
    }
    if (standing->work) {
        standing->work();
        return OVRIG_OK;
    }
    if (standing->rig) {
        const ovrig::LayerLock lock;
        if (standing->rig.use_count() > 1) { // the scene is open still
            standing->rig->Warm();
        }
        return OVRIG_OK;
    }
    if (!standing->found) {
        ovrig::CloseShapes();
        return OVRIG_OK;
    }
    ovrig::Standing &found = *standing->found;
    const int state = found.state.load(std::memory_order_acquire);
    if (state == OVRIG_SCULPT_REFUSED) {
        return OVRIG_OK;
    }
    const auto refuse = [&](std::string why) {
        found.reason = std::move(why);
        found.state.store(OVRIG_SCULPT_REFUSED, std::memory_order_release);
        return SceneFail(OVRIG_INVALID_ARGUMENT, found.reason);
    };
    if (state == OVRIG_SCULPT_PREPARING) {
        // The rig's compile, which gives way to an edit.
        const std::shared_ptr<ovrig::RigSession> rig = found.pose->sample->Rig();
        rig->WarmBetween([&] { return standing->found.use_count() == 1; });
    }
    // Held until it is read: a stroke that lands may stand it elsewhere.
    const ovrig::LayerLock lock;
    if (standing->found.use_count() == 1) {
        return OVRIG_OK; // the mesh was closed while this waited
    }
    std::string why;
    ovrig::PosedSample &sample = *found.pose->sample;
    if (state == OVRIG_SCULPT_READY) {
        // Whether it stands still, ovrig_sculpt_scaled says.
        sample.Stand(found.pose->pose, &why);
        sample.Prepare();
        return OVRIG_OK;
    }
    if (!sample.Stand(found.pose->pose, &why)) {
        return refuse("the shape cannot be sculpted in this pose: " + why);
    }
    if (sample.Points().size() != found.count) {
        return refuse("the rig gives the mesh other points");
    }
    found.measured = sample.Measured();
    const SdfPathVector &all = sample.Samples(), &taken = sample.Taken();
    found.refused = sample.Refused();
    found.parts.assign(all.size(), 0.0f);
    for (size_t i = 0; i < all.size() && i < found.ids.size(); ++i) {
        const size_t at = size_t(
            std::find(taken.begin(), taken.end(), all[i]) - taken.begin());
        if (at < found.measured.shares.size()) {
            found.parts[i] = found.measured.shares[at];
        }
        for (const auto &[path, reason] : found.refused) {
            if (path == all[i]) {
                found.refusals.push_back(
                    {found.ids[i], {reason.data(), reason.size()}});
                break;
            }
        }
    }
    if (found.partial &&
        (!sample.Scaled(0.0f, &found.base, &why) ||
         found.base.size() != found.count)) {
        found.base.clear();
    }
    found.state.store(OVRIG_SCULPT_READY, std::memory_order_release);
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_sculpt_pose(const ovrig_sculpt_t *sculpt, ovrig_sculpt_pose_t *out_pose)
try {
    const char *const call = "ovrig_sculpt_pose";
    if (!sculpt || !out_pose) {
        return SceneFail(OVRIG_INVALID_ARGUMENT, std::string(call) + ": null");
    }
    if (!sculpt->standing) {
        return SceneFail(OVRIG_UNAVAILABLE,
                         std::string(call) + ": it is of no shape");
    }
    switch (sculpt->standing->state.load(std::memory_order_acquire)) {
    case OVRIG_SCULPT_PREPARING:
        return SceneFail(OVRIG_PENDING,
                         std::string(call) + ": it is yet to be found");
    case OVRIG_SCULPT_REFUSED:
        return SceneFail(OVRIG_INVALID_ARGUMENT, sculpt->standing->reason);
    default:
        break;
    }
    const ovrig::Standing &found = *sculpt->standing;
    const rigExec::RigExecPosedMeasure &measured = found.measured;
    *out_pose = {};
    out_pose->effect = measured.effect;
    out_pose->singular_count = uint32_t(measured.singular.size());
    out_pose->singular = AsIndices(measured.singular.data());
    out_pose->limited = AsIndices(measured.limited.data());
    out_pose->limited_count = uint32_t(measured.limited.size());
    out_pose->part_count = uint32_t(found.parts.size());
    out_pose->parts = found.parts.data();
    out_pose->refused = found.refusals.data();
    out_pose->refused_count = uint32_t(found.refusals.size());
    out_pose->seconds = measured.seconds;
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_sculpt_values(ovrig_sculpt_t *sculpt, const float **out_values,
                    uint32_t *out_count)
try {
    if (const ovrig_status_t s = NeedReady(sculpt, out_values && out_count,
                                           "ovrig_sculpt_values")) {
        return s;
    }
    if (sculpt->OfPoints()) {
        *out_values =
            reinterpret_cast<const float *>(sculpt->surface->Points());
        *out_count = uint32_t(3 * sculpt->surface->PointCount());
    } else {
        *out_values = sculpt->field.data();
        *out_count = uint32_t(sculpt->field.size());
    }
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_sculpt_skin(const ovrig_sculpt_t *sculpt, ovrig_skin_rows_t *out_rows)
try {
    if (const ovrig_status_t s =
            NeedSkin(sculpt, out_rows, "ovrig_sculpt_skin")) {
        return s;
    }
    const rigExec::RigExecSkinTable &table = sculpt->table;
    *out_rows = {uint32_t(table.PointCount()), uint32_t(table.elementSize),
                 table.indices.data(), table.weights.data()};
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_sculpt_aim(ovrig_sculpt_t *sculpt, const uint32_t *influences,
                 uint32_t count)
try {
    const char *const call = "ovrig_sculpt_aim";
    if (const ovrig_status_t s = NeedSkin(sculpt, influences && count, call)) {
        return s;
    }
    if (sculpt->Stroking()) {
        return SceneFail(OVRIG_PENDING,
                         std::string(call) + ": a stroke is under way");
    }
    if (const ovrig_status_t s =
            NeedInfluences(*sculpt, influences, count, call)) {
        return s;
    }
    if (count != sculpt->hand.size() ||
        !std::equal(influences, influences + count,
                    AsIndices(sculpt->hand.data()))) {
        sculpt->Aim(influences, count);
        sculpt->TakeInfluences();
    }
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_sculpt_shares(ovrig_sculpt_t *sculpt, const uint32_t *points,
                    uint32_t count, const ovrig_skin_share_t **out_shares,
                    uint32_t *out_count)
try {
    if (const ovrig_status_t s =
            NeedSkin(sculpt, out_shares && out_count && (!count || points),
                     "ovrig_sculpt_shares")) {
        return s;
    }
    std::vector<int> all;
    if (!count) {
        all.resize(sculpt->table.PointCount());
        std::iota(all.begin(), all.end(), 0);
    }
    TellShares(sculpt,
               rigExec::RigExecInfluencesAt(
                   sculpt->table,
                   count ? reinterpret_cast<const int *>(points) : all.data(),
                   count ? count : all.size()),
               out_shares, out_count);
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_sculpt_neighbours(ovrig_sculpt_t *sculpt, const uint32_t *influences,
                        uint32_t count, float least,
                        const ovrig_skin_share_t **out_shares,
                        uint32_t *out_count)
try {
    const char *const call = "ovrig_sculpt_neighbours";
    if (const ovrig_status_t s = NeedSkin(
            sculpt, out_shares && out_count && influences && count, call)) {
        return s;
    }
    if (const ovrig_status_t s =
            NeedInfluences(*sculpt, influences, count, call)) {
        return s;
    }
    TellShares(sculpt,
               rigExec::RigExecInfluencesBeside(
                   sculpt->table, {influences, influences + count}, least),
               out_shares, out_count);
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_sculpt_cast(const ovrig_sculpt_t *sculpt, const double origin[3],
                  const double direction[3], ovrig_sculpt_hit_t *out_hit)
try {
    if (const ovrig_status_t s =
            NeedReady(sculpt, origin && direction && out_hit,
                      "ovrig_sculpt_cast")) {
        return s;
    }
    const GfVec3d from = ToGf(origin), way = ToGf(direction).GetNormalized();
    rigExec::RigExecSculptRay ray;
    ray.origin = ToKernel(sculpt->toLocal.Transform(from));
    ray.direction = ToKernel(sculpt->toLocal.TransformDir(way));
    const rigExec::RigExecSculptHit hit = sculpt->surface->Raycast(ray);
    if (!hit) {
        return OVRIG_NOT_FOUND;
    }
    const GfVec3d at = sculpt->toWorld.Transform(ToGf(hit.position));
    // A normal goes by the inverse the other way about.
    const GfVec3d normal = sculpt->toLocal.GetTranspose()
                               .TransformDir(ToGf(hit.normal))
                               .GetNormalized();
    *out_hit = ovrig_sculpt_hit_t{};
    out_hit->face = uint32_t(hit.face);
    out_hit->point = uint32_t(hit.point);
    out_hit->distance = GfDot(at - from, way);
    for (int k = 0; k < 3; ++k) {
        out_hit->position[k] = at[k];
        out_hit->normal[k] = normal[k];
    }
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_sculpt_reach(ovrig_sculpt_t *sculpt, const double position[3],
                   uint32_t face, double radius,
                   ovrig_brush_distance_t distance,
                   ovrig_sculpt_reach_t *out_reach)
try {
    if (const ovrig_status_t s = NeedReady(sculpt, position && out_reach,
                                           "ovrig_sculpt_reach")) {
        return s;
    }
    const auto &topology = sculpt->surface->Topology();
    if (face >= topology.FaceCount() || !(radius >= 0.0) ||
        distance == OVRIG_BRUSH_CONNECTED) {
        return SceneFail(OVRIG_INVALID_ARGUMENT,
                         "ovrig_sculpt_reach: no such face, radius or "
                         "distance");
    }
    const RrVec3f *const at = sculpt->surface->Points();
    const RrVec3f centre =
        ToKernel(sculpt->toLocal.Transform(ToGf(position)));
    const float reach = float(radius * sculpt->scale);
    auto &points = sculpt->reached;
    auto &distances = sculpt->distances;
    points.clear();
    distances.clear();
    sculpt->rim.clear();
    if (distance == OVRIG_BRUSH_VOLUME) {
        sculpt->surface->PointsInRadius(centre, reach, &points);
        for (int p : points) {
            distances.push_back((at[p] - centre).GetLength());
        }
    } else {
        sculpt->surface->PointsAlong(centre, int(face), reach, &points,
                                     &distances);
        // The line at the radius: where each face's edges leave what was
        // reached, joined across the face.
        constexpr float kFar = std::numeric_limits<float>::infinity();
        auto &farOf = sculpt->farOf;
        farOf.resize(topology.PointCount(), kFar);
        for (size_t i = 0; i < points.size(); ++i) {
            farOf[size_t(points[i])] = distances[i];
        }
        for (int p : points) {
            for (int f : topology.Faces(p)) {
                const auto corners = topology.Corners(f);
                // Once a face: from the first of its corners reached.
                int first = -1;
                bool all = true;
                for (int corner : corners) {
                    const bool in = farOf[size_t(corner)] != kFar;
                    first = first < 0 && in ? corner : first;
                    all = all && in;
                }
                if (all || first != p) {
                    continue;
                }
                RrVec3f from(0.0f);
                bool holding = false;
                for (size_t k = 0; k < corners.size(); ++k) {
                    int a = corners[k], b = corners[(k + 1) % corners.size()];
                    const bool aIn = farOf[size_t(a)] != kFar;
                    if (aIn == (farOf[size_t(b)] != kFar)) {
                        continue;
                    }
                    if (!aIn) {
                        std::swap(a, b);
                    }
                    const RrVec3f edge = at[b] - at[a];
                    const float length = edge.GetLength();
                    const float t =
                        length > 0.0f
                            ? std::min((reach - farOf[size_t(a)]) / length, 1.0f)
                            : 0.0f;
                    const RrVec3f to = at[a] + edge * t;
                    if (holding) {
                        for (const RrVec3f &end : {from, to}) {
                            const GfVec3d world =
                                sculpt->toWorld.Transform(ToGf(end));
                            for (int n = 0; n < 3; ++n) {
                                sculpt->rim.push_back(float(world[n]));
                            }
                        }
                    }
                    from = to;
                    holding = !holding;
                }
            }
        }
        for (int p : points) {
            farOf[size_t(p)] = kFar;
        }
    }
    for (float &d : distances) {
        d = float(double(d) / sculpt->scale);
    }
    *out_reach = {AsIndices(points.data()), distances.data(),
                  uint32_t(points.size()), sculpt->rim.data(),
                  uint32_t(sculpt->rim.size() / 6)};
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_sculpt_mirror(ovrig_sculpt_t *sculpt, uint32_t mirror,
                    ovrig_sculpt_mirror_t *out_mirror)
try {
    const char *const call = "ovrig_sculpt_mirror";
    if (const ovrig_status_t s = NeedReady(sculpt, out_mirror, call)) {
        return s;
    }
    if (mirror < 1 || mirror > 3) {
        return SceneFail(OVRIG_INVALID_ARGUMENT,
                         std::string(call) + ": no such axis");
    }
    const ovrig_sculpt::Mirror &across = sculpt->Across(mirror - 1);
    const std::string why = sculpt->NoMirror(across);
    if (!why.empty()) {
        return SceneFail(OVRIG_UNAVAILABLE, std::string(call) + ": " + why);
    }
    *out_mirror = {};
    out_mirror->seam = uint32_t(across.map->seamCount);
    out_mirror->unmatched = uint32_t(across.map->unmatchedCount);
    out_mirror->paired = uint32_t(across.map->partner.size()) -
                         out_mirror->seam - out_mirror->unmatched;
    if (sculpt->desc.target == OVRIG_SCULPT_INFLUENCE) {
        sculpt->partners.clear();
        for (const int influence : sculpt->hand) {
            const int partner = across.influences.partner[size_t(influence)];
            if (partner >= 0) {
                sculpt->partners.push_back(uint32_t(partner));
            }
        }
        out_mirror->influences = sculpt->partners.data();
        out_mirror->influence_count = uint32_t(sculpt->partners.size());
    }
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_sculpt_begin(ovrig_sculpt_t *sculpt, const ovrig_brush_t *brush)
try {
    const char *const call = "ovrig_sculpt_begin";
    if (const ovrig_status_t s = NeedReady(sculpt, brush, call)) {
        return s;
    }
    const auto refuse = [call](const std::string &why) {
        return SceneFail(OVRIG_INVALID_ARGUMENT, std::string(call) + ": " + why);
    };
    if ((brush->curve_count && !brush->curve) ||
        brush->distance > OVRIG_BRUSH_CONNECTED ||
        brush->distance < OVRIG_BRUSH_VOLUME) {
        return refuse("no such brush");
    }
    if (!sculpt->held.empty()) {
        return refuse("points are held");
    }
    rigExec::RigExecSculptTip tip;
    tip.radius = float(double(brush->radius) * sculpt->scale);
    tip.strength = brush->strength;
    tip.distance = brush->distance == OVRIG_BRUSH_VOLUME
                       ? rigExec::RigExecSculptDistance::Volume
                   : brush->distance == OVRIG_BRUSH_SURFACE
                       ? rigExec::RigExecSculptDistance::Surface
                       : rigExec::RigExecSculptDistance::Connected;
    tip.curve.assign(brush->curve, brush->curve + brush->curve_count);
    tip.hardness = brush->hardness;
    tip.frontFacesOnly = brush->front_faces_only;
    tip.pressureToRadius = brush->pressure_to_radius;
    tip.pressureToStrength = brush->pressure_to_strength;
    tip.tiltToStretch = brush->tilt_to_stretch;
    tip.spacing = brush->spacing;
    tip.dabsPerSecond = brush->dabs_per_second;
    tip.invert = brush->invert;
    const int iterations = int(std::min(brush->iterations, 64u));
    std::string why;
    if (brush->mirror > 3) {
        return refuse("no such axis");
    }
    const ovrig_sculpt::Mirror *const across =
        brush->mirror ? &sculpt->Across(brush->mirror - 1) : nullptr;
    if (across && !(why = sculpt->NoMirror(*across)).empty()) {
        return SceneFail(OVRIG_UNAVAILABLE, std::string(call) + ": " + why);
    }
    if (sculpt->OfPoints()) {
        if (brush->kind < OVRIG_BRUSH_GRAB ||
            brush->kind > OVRIG_BRUSH_AMPLIFY_DELTA) {
            return refuse("not a brush of points");
        }
        if (brush->kind >= OVRIG_BRUSH_ERASE_DELTA &&
            sculpt->source.base.size() != sculpt->source.shown.size()) {
            return refuse("this brush works on the offsets of a blend shape");
        }
        rigExec::RigExecPointBrush with;
        with.kind = PointKind(brush->kind);
        with.tip = std::move(tip);
        with.iterations = iterations;
        with.preserveVolume = brush->preserve_volume;
        with.planeOffset = brush->plane_offset;
        rigExec::RigExecPointStrokeInputs reads;
        reads.mirror = across ? across->map : nullptr;
        if (!sculpt->source.base.empty()) {
            reads.base = AsKernel(sculpt->source.base);
        }
        const bool overOwn =
            sculpt->Several() && brush->kind >= OVRIG_BRUSH_ERASE_DELTA;
        if (overOwn) {
            if (sculpt->ownStale) {
                return SceneFail(OVRIG_PENDING,
                                 std::string(call) +
                                     ": the last stroke has yet to land");
            }
            if (sculpt->source.partial) {
                const int state =
                    sculpt->standing->state.load(std::memory_order_acquire);
                if (state == OVRIG_SCULPT_PREPARING) {
                    return SceneFail(OVRIG_PENDING,
                                     std::string(call) +
                                         ": the pose is yet to be found");
                }
                if (state == OVRIG_SCULPT_READY && !sculpt->baseStale &&
                    !sculpt->standing->base.empty()) {
                    reads.base = reinterpret_cast<const RrVec3f *>(
                        sculpt->standing->base.data());
                }
            }
            sculpt->TakeOwn();
            for (const std::vector<RrVec3f> &own : sculpt->own) {
                reads.own.push_back(own.data());
            }
        }
        sculpt->PutBack();
        if (!sculpt->points.Begin(sculpt->surface.get(), with, reads, &why)) {
            return refuse(why);
        }
        sculpt->overOwn = overOwn;
        return OVRIG_OK;
    }
    if (brush->kind < OVRIG_BRUSH_ADD || brush->kind > OVRIG_BRUSH_GRADIENT) {
        return refuse("not a brush of weights");
    }
    rigExec::RigExecWeightBrush with;
    with.kind = WeightKind(brush->kind - OVRIG_BRUSH_ADD);
    with.tip = std::move(tip);
    with.value = brush->value;
    with.endValue = brush->end_value;
    with.accumulate = brush->accumulate;
    with.iterations = iterations;
    with.allInfluences = brush->all_influences;
    const bool influence = sculpt->desc.target == OVRIG_SCULPT_INFLUENCE;
    const bool overTable = influence && brush->normalise;
    std::vector<uint8_t> locked;
    if (influence && brush->locked_count) {
        if (!brush->locked) {
            return refuse("no locks");
        }
        locked.resize(size_t(sculpt->table.influenceCount));
        for (uint32_t i = 0; i < brush->locked_count; ++i) {
            if (brush->locked[i] >= locked.size()) {
                return refuse("no influence " +
                              std::to_string(brush->locked[i]) + " to lock");
            }
            locked[brush->locked[i]] = 1;
        }
        if (!overTable && locked[size_t(sculpt->hand.front())]) {
            return refuse("the influence is locked");
        }
    }
    if (influence && !overTable && sculpt->hand.size() > 1) {
        return refuse("several joints share what a stroke gives them, which "
                      "needs whole rows");
    }
    if (influence) {
        sculpt->table.locked = std::move(locked);
        sculpt->locks.assign(brush->locked,
                             brush->locked + brush->locked_count);
    }
    rigExec::RigExecWeightStrokeInputs reads;
    if (across) {
        reads.mirror = across->map;
        if (influence) {
            const int index = sculpt->hand.front();
            if (!overTable && across->influences.partner[size_t(index)] != index) {
                return refuse("another joint's weights go with the mirror, "
                              "which needs whole rows");
            }
            reads.mirrorInfluence = &across->influences.partner;
        }
    }
    const bool began =
        overTable
            ? sculpt->weights.Begin(sculpt->surface.get(), &sculpt->table,
                                    sculpt->hand, with, reads, &why)
            : sculpt->weights.Begin(sculpt->surface.get(),
                                    sculpt->field.data(), with, reads, &why);
    if (!began) {
        return refuse(why);
    }
    sculpt->overTable = overTable;
    sculpt->normalise = overTable;
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_sculpt_dab(ovrig_sculpt_t *sculpt, const ovrig_brush_sample_t *samples,
                 uint32_t count, ovrig_sculpt_change_t *out_change)
try {
    if (const ovrig_status_t s = NeedStroke(
            sculpt, out_change && (!count || samples), "ovrig_sculpt_dab")) {
        return s;
    }
    sculpt->samples.resize(count);
    for (uint32_t i = 0; i < count; ++i) {
        const ovrig_brush_sample_t &from = samples[i];
        rigExec::RigExecSculptSample &to = sculpt->samples[i];
        to.position =
            ToKernel(sculpt->toLocal.Transform(ToGf(from.position)));
        to.normal = ToKernel(sculpt->toWorld.GetTranspose().TransformDir(
            ToGf(from.normal)));
        to.view = ToKernel(sculpt->toLocal.TransformDir(ToGf(from.view)));
        // As long as it was: its length is how far the pen leans.
        const GfVec3d tilt = ToGf(from.tilt);
        to.tilt = ToKernel(sculpt->toLocal.TransformDir(tilt).GetNormalized() *
                           tilt.GetLength());
        to.pressure = from.pressure;
        to.amount = from.amount;
        to.time = from.time;
    }
    *out_change =
        sculpt->OfPoints()
            ? sculpt->Tell(sculpt->points.Dab(sculpt->samples.data(), count))
            : sculpt->Tell(sculpt->weights.Dab(sculpt->samples.data(), count));
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_sculpt_end(ovrig_sculpt_t *sculpt, ovrig_stroke_t *out_stroke,
                 ovrig_sculpt_change_t *out_change)
try {
    if (const ovrig_status_t s =
            NeedStroke(sculpt, out_stroke, "ovrig_sculpt_end")) {
        return s;
    }
    ovrig_sculpt_change_t change{};
    sculpt->outBefore.clear();
    sculpt->outAfter.clear();
    ovrig_stroke_t rows{};
    rigExec::RigExecStrokeReport report;
    size_t count = 0; // of the stroke's points, at the front of the change's
    if (sculpt->OfPoints()) {
        const rigExec::RigExecSculptDeltas moved = sculpt->points.End();
        report = sculpt->points.Report();
        const RrVec3f *const now = sculpt->surface->Points();
        const auto tell = [](std::vector<float> *out, const RrVec3f &v) {
            out->insert(out->end(), {v[0], v[1], v[2]});
        };
        sculpt->outIndices.assign(moved.indices.begin(), moved.indices.end());
        sculpt->outValues.clear();
        std::vector<RrVec3f> to(moved.indices.size());
        for (size_t i = 0; i < to.size(); ++i) {
            const size_t p = size_t(moved.indices[i]);
            tell(&sculpt->outValues, now[p]);
            // Back from the pose: along the surface as it was before the
            // stroke, laid along it at rest.
            to[i] = sculpt->deformed
                        ? sculpt->authored[p] +
                              sculpt->Carried(int(p),
                                              now[p] - sculpt->rested[p],
                                              sculpt->rested, sculpt->authored)
                        : now[p];
            tell(&sculpt->outBefore, sculpt->authored[p]);
            tell(&sculpt->outAfter, to[i]);
        }
        for (size_t i = 0; i < to.size(); ++i) {
            const size_t p = size_t(moved.indices[i]);
            sculpt->authored[p] = to[i];
            sculpt->rested[p] = now[p];
        }
        if (sculpt->overOwn) {
            sculpt->TellOwn(&rows);
        } else {
            sculpt->ownStale =
                sculpt->ownStale || (sculpt->Several() && !to.empty());
        }
        count = sculpt->outIndices.size();
        sculpt->TellOwed();
        change = sculpt->Answer();
    } else {
        const rigExec::RigExecWeightChange done = sculpt->weights.End();
        report = sculpt->weights.Report();
        const size_t size =
            sculpt->overTable ? size_t(sculpt->table.elementSize) : 1;
        for (size_t i = 0; i < done.indices.size(); ++i) {
            float was = done.oldWeights[i * size];
            if (sculpt->overTable) {
                was = 0.0f;
                for (size_t k = i * size; k < (i + 1) * size; ++k) {
                    if (done.oldWeights[k] > 0.0f &&
                        std::find(sculpt->hand.begin(), sculpt->hand.end(),
                                  done.oldSkinIndices[k]) !=
                            sculpt->hand.end()) {
                        was += done.oldWeights[k];
                    }
                }
            }
            sculpt->outBefore.push_back(was);
        }
        change = sculpt->Tell(done);
        count = sculpt->outIndices.size();
        sculpt->outAfter = sculpt->outValues;
        sculpt->strayed = sculpt->strayed || !done.indices.empty();
        if (sculpt->overTable) {
            rows.slots = uint32_t(size);
            rows.row_influences_before = done.oldSkinIndices.data();
            rows.row_weights_before = done.oldWeights.data();
            rows.row_influences_after = done.skinIndices.data();
            rows.row_weights_after = done.weights.data();
            rows.locks = sculpt->locks.data();
            rows.lock_count = uint32_t(sculpt->locks.size());
        }
    }
    *out_stroke = rows;
    out_stroke->target = sculpt->desc;
    out_stroke->pose = sculpt->source.pose ? sculpt->source.pose->id : 0;
    out_stroke->point_count = uint32_t(sculpt->surface->PointCount());
    out_stroke->indices = sculpt->outIndices.data();
    out_stroke->before = sculpt->outBefore.data();
    out_stroke->after = sculpt->outAfter.data();
    out_stroke->count = uint32_t(count);
    out_stroke->normalise = sculpt->normalise;
    out_stroke->dabs = uint32_t(report.dabs);
    out_stroke->reached = uint32_t(report.reached);
    out_stroke->masked = uint32_t(report.masked);
    out_stroke->locked = uint32_t(report.locked);
    out_stroke->unnormalized = uint32_t(report.unnormalized);
    out_stroke->seconds = report.seconds;
    if (out_change) {
        *out_change = change;
    }
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_sculpt_cancel(ovrig_sculpt_t *sculpt, ovrig_sculpt_change_t *out_change)
try {
    if (const ovrig_status_t s =
            NeedStroke(sculpt, out_change, "ovrig_sculpt_cancel")) {
        return s;
    }
    *out_change = sculpt->OfPoints() ? sculpt->Tell(sculpt->points.Cancel())
                                     : sculpt->Tell(sculpt->weights.Cancel());
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_sculpt_hold(ovrig_sculpt_t *sculpt, const uint32_t *points,
                  const double *values, uint32_t count,
                  ovrig_sculpt_change_t *out_change)
try {
    const char *const call = "ovrig_sculpt_hold";
    if (const ovrig_status_t s = NeedReady(
            sculpt, out_change && (!count || (points && values)), call)) {
        return s;
    }
    if (!sculpt->OfPoints() || sculpt->Stroking() ||
        !sculpt->scaled.empty()) {
        return SceneFail(OVRIG_INVALID_ARGUMENT,
                         std::string(call) + ": no points free to hold");
    }
    for (uint32_t i = 0; i < count; ++i) {
        if (points[i] >= sculpt->rested.size()) {
            return SceneFail(OVRIG_INVALID_ARGUMENT,
                             std::string(call) + ": no such point");
        }
    }
    sculpt->outIndices.clear();
    sculpt->outValues.clear();
    if (count) {
        // One held again is told once, where it goes.
        std::vector<uint32_t> again(points, points + count);
        std::sort(again.begin(), again.end());
        std::vector<int> gone;
        std::vector<RrVec3f> back;
        for (size_t i = 0; i < sculpt->held.size(); ++i) {
            if (!std::binary_search(again.begin(), again.end(),
                                    uint32_t(sculpt->held[i]))) {
                gone.push_back(sculpt->held[i]);
                back.push_back(sculpt->heldFrom[i]);
            }
        }
        sculpt->Move(gone, back);
    } else {
        sculpt->Move(sculpt->held, sculpt->heldFrom);
    }
    sculpt->held.assign(points, points + count);
    sculpt->heldFrom.resize(count);
    sculpt->heldTo.resize(size_t(count) * 3);
    std::vector<RrVec3f> to(count);
    for (uint32_t i = 0; i < count; ++i) {
        const size_t p = points[i];
        const RrVec3f at = ToKernel(ToGf(values + 3 * size_t(i)));
        for (int k = 0; k < 3; ++k) {
            sculpt->heldTo[3 * size_t(i) + size_t(k)] = at[k];
        }
        sculpt->heldFrom[i] = sculpt->rested[p];
        to[i] = sculpt->deformed
                    ? sculpt->rested[p] +
                          sculpt->Carried(int(p), at - sculpt->authored[p],
                                          sculpt->authored, sculpt->rested)
                    : at;
    }
    sculpt->Move(sculpt->held, to);
    *out_change = sculpt->Answer();
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_sculpt_keep(ovrig_sculpt_t *sculpt)
try {
    if (const ovrig_status_t s =
            NeedReady(sculpt, true, "ovrig_sculpt_keep")) {
        return s;
    }
    const RrVec3f *const now = sculpt->surface->Points();
    for (size_t i = 0; i < sculpt->held.size(); ++i) {
        const size_t p = size_t(sculpt->held[i]);
        sculpt->authored[p] =
            RrVec3f(sculpt->heldTo[3 * i], sculpt->heldTo[3 * i + 1],
                    sculpt->heldTo[3 * i + 2]);
        sculpt->rested[p] = now[p];
    }
    sculpt->held.clear();
    sculpt->heldFrom.clear();
    sculpt->heldTo.clear();
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_sculpt_scaled(ovrig_sculpt_t *sculpt, float factor,
                    const uint32_t *points, uint32_t point_count,
                    ovrig_sculpt_change_t *out_change)
try {
    const char *const call = "ovrig_sculpt_scaled";
    if (const ovrig_status_t s = NeedReady(
            sculpt, out_change && (points || !point_count), call)) {
        return s;
    }
    if (!sculpt->standing) {
        return SceneFail(OVRIG_UNAVAILABLE,
                         std::string(call) + ": it is of no shape");
    }
    if (sculpt->Stroking() || !sculpt->held.empty() ||
        !std::isfinite(factor)) {
        return SceneFail(OVRIG_INVALID_ARGUMENT,
                         std::string(call) + ": no such factor, or a stroke "
                                             "is under way");
    }
    ovrig_sculpt_pose_t pose;
    if (const ovrig_status_t s = ovrig_sculpt_pose(sculpt, &pose)) {
        return s;
    }
    std::vector<GfVec3f> to;
    if (factor != 1.0f) {
        const ovrig::LayerLock lock(std::try_to_lock);
        if (!lock) {
            return SceneFail(OVRIG_PENDING,
                             std::string(call) + ": the layers are in use");
        }
        std::string why;
        const ovrig::SculptPose &in = *sculpt->source.pose;
        if (!in.sample->IsAt(in.pose)) {
            return SceneFail(OVRIG_PENDING,
                             std::string(call) + ": it is to be measured anew");
        }
        if (!in.sample->Stood(&why) ||
            !in.sample->Scaled(factor, &to, &why)) {
            return SceneFail(OVRIG_UNAVAILABLE, std::string(call) + ": " + why);
        }
        if (to.size() != sculpt->rested.size()) {
            return SceneFail(OVRIG_UNAVAILABLE,
                             std::string(call) +
                                 ": the rig gives the mesh other points");
        }
    }
    std::vector<bool> among(sculpt->rested.size(), !point_count);
    for (uint32_t i = 0; i < point_count; ++i) {
        if (points[i] < among.size()) {
            among[points[i]] = true;
        }
    }
    const RrVec3f *const now = sculpt->surface->Points();
    std::vector<int> which;
    std::vector<RrVec3f> where;
    sculpt->scaled.clear();
    for (size_t p = 0; p < sculpt->rested.size(); ++p) {
        const RrVec3f at =
            to.empty() || !among[p]
                ? sculpt->rested[p]
                : RrVec3f(to[p][0], to[p][1], to[p][2]);
        if (at != sculpt->rested[p]) {
            sculpt->scaled.push_back(int(p));
        }
        if (at != now[p]) {
            which.push_back(int(p));
            where.push_back(at);
        }
    }
    sculpt->outIndices.clear();
    sculpt->outValues.clear();
    sculpt->Move(which, where);
    *out_change = sculpt->Answer();
    return OVRIG_OK;
}
OVRIG_GUARD

} // extern "C"
