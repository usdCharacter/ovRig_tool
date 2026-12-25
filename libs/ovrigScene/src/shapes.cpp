// Sculpting blend shapes in a pose -- see shapes.h.
#include "shapes.h"

#include "pxr/base/gf/range3d.h"
#include "pxr/base/tf/token.h"
#include "pxr/usd/usd/prim.h"
#include "pxr/usd/usd/relationship.h"

#include <exception>
#include <utility>

namespace ovrig {
namespace {

std::recursive_mutex &
Layers()
{
    // Never destroyed: a worker may outlive main's statics.
    static std::recursive_mutex *const mutex = new std::recursive_mutex;
    return *mutex;
}

thread_local int tPrivate = 0;

struct Private {
    Private()
    {
        ++tPrivate;
    }
    ~Private()
    {
        --tPrivate;
    }
};

struct Closing {
    std::mutex mutex;
    std::vector<std::unique_ptr<rigExec::RigExecPosedShape>> shapes;
};

Closing &
ToClose()
{
    static Closing *const closing = new Closing;
    return *closing;
}

} // namespace

LayerLock::LayerLock() : _held(Layers()) {}

LayerLock::LayerLock(std::try_to_lock_t) : _held(Layers(), std::try_to_lock) {}

bool
OnPrivateStage()
{
    return tPrivate > 0;
}

void
CloseShapes()
{
    const LayerLock lock;
    const Private here;
    std::vector<std::unique_ptr<rigExec::RigExecPosedShape>> shapes;
    {
        const std::lock_guard<std::mutex> held(ToClose().mutex);
        shapes.swap(ToClose().shapes);
    }
}

PosedSample::PosedSample(UsdStageRefPtr stage, SdfPath rig, SdfPath sample,
                         std::shared_ptr<const std::atomic<uint64_t>> edits)
    : _stage(std::move(stage)), _rig(std::move(rig)),
      _sample(std::move(sample)), _edits(std::move(edits))
{
}

PosedSample::~PosedSample()
{
    if (_shape) {
        const std::lock_guard<std::mutex> held(ToClose().mutex);
        ToClose().shapes.push_back(std::move(_shape));
    }
}

bool
PosedSample::_Measure(const rigExec::RigExecSculptPose &pose, std::string *why)
{
    try {
        if (!_shape) {
            _shape =
                rigExec::RigExecPosedShape::Open(_stage, _rig, _sample, why);
            if (!_shape) {
                return false;
            }
        }
        _pose = pose;
        _measured = _shape->Measure(pose);
        *why = _measured.reason;
    } catch (const std::exception &error) {
        _measured = {};
        *why = error.what();
    }
    return _measured.ok;
}

bool
PosedSample::Stand(const rigExec::RigExecSculptPose &pose, std::string *why)
{
    const LayerLock lock;
    CloseShapes();
    const Private here;
    const uint64_t now = _edits->load();
    if (_measured.ok && SamePose(pose, _pose)) {
        if (now == _at || _shape->Update()) {
            _at = now;
            return true;
        }
    }
    _measured = {};
    const bool kept = bool(_shape);
    bool stands = _Measure(pose, why);
    if (!stands && kept && now != _at) {
        // It was opened on another rig than there is by now.
        _shape.reset();
        stands = _Measure(pose, why);
    }
    _at = now;
    return stands;
}

rigExec::RigExecPosedResidual
PosedSample::Refine(const rigExec::RigExecPointOffsets &moves)
{
    const LayerLock lock;
    const Private here;
    // As near as the mesh's own size leaves floats room to be.
    GfRange3d box;
    for (const GfVec3f &point : Points()) {
        box.UnionWith(GfVec3d(point));
    }
    rigExec::RigExecPosedRefineOptions options;
    options.tolerance = float(1e-5 * box.GetSize().GetLength());
    return _shape->Refine(moves, options);
}

bool
SamePose(const rigExec::RigExecSculptPose &a,
         const rigExec::RigExecSculptPose &b)
{
    return a.time == b.time && a.overrides == b.overrides;
}

SdfPath
ShapeOwner(const UsdStagePtr &stage, const SdfPath &sample)
{
    static const TfToken kBlendShape("rigExec:blendShape");
    static const TfToken kTargetPoints("rigExec:targetPoints");
    const UsdPrim prim = stage->GetPrimAtPath(sample);
    for (const TfToken &name : {kBlendShape, kTargetPoints}) {
        SdfPathVector targets;
        const UsdRelationship rel =
            prim ? prim.GetRelationship(name) : UsdRelationship();
        if (rel && rel.GetTargets(&targets) && !targets.empty()) {
            return targets.front().GetPrimPath();
        }
    }
    return SdfPath();
}

} // namespace ovrig
