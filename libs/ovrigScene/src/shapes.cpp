// Sculpting blend shapes in a pose -- see shapes.h.
#include "shapes.h"
#include "ovrig/guard.h"

#include "pxr/base/gf/range3d.h"
#include "pxr/base/tf/token.h"
#include "pxr/usd/usd/prim.h"
#include "pxr/usd/usd/relationship.h"

#include <exception>
#include <system_error>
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
    std::vector<std::shared_ptr<rigExec::RigExecSculptSession>> sessions;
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
    std::vector<std::shared_ptr<rigExec::RigExecSculptSession>> sessions;
    std::vector<std::unique_ptr<rigExec::RigExecPosedShape>> shapes;
    {
        const std::lock_guard<std::mutex> held(ToClose().mutex);
        shapes.swap(ToClose().shapes);
        sessions.swap(ToClose().sessions);
    }
}

RigSession::RigSession(UsdStageRefPtr stage, SdfPath rig,
                       std::shared_ptr<const std::atomic<uint64_t>> edits)
    : _stage(std::move(stage)), _rig(std::move(rig)), _edits(std::move(edits))
{
}

RigSession::~RigSession()
{
    if (_session) {
        const std::lock_guard<std::mutex> held(ToClose().mutex);
        ToClose().sessions.push_back(std::move(_session));
    }
}

const std::shared_ptr<rigExec::RigExecSculptSession> &
RigSession::Open(std::string *why)
{
    const uint64_t now = Edits();
    if (!_session && _seen != now) {
        try {
            _session =
                rigExec::RigExecSculptSession::Open(_stage, _rig, &_why);
        } catch (const std::exception &error) {
            _why = error.what();
        }
        _seen = now;
    }
    if (!_session) {
        *why = _why;
    }
    return _session;
}

void
RigSession::Warm()
{
    const LayerLock lock;
    CloseShapes();
    if (!Due()) {
        return;
    }
    if (_session) {
        WarmHeld();
        return;
    }
    const Private here;
    std::string why;
    Open(&why);
}

void
RigSession::WarmHeld()
{
    const Private here;
    const uint64_t now = Edits();
    std::string why;
    try {
        // A rig that does not evaluate says so where a shape is measured.
        _session->Prepare(&why);
    } catch (const std::exception &) {
    }
    _seen = now;
}

WarmingBeside::WarmingBeside(std::shared_ptr<RigSession> rig)
{
    if (!rig || !rig->IsOpen()) {
        return;
    }
    try {
        _thread = Thread("the shape in hand",
                         [rig = std::move(rig)] { rig->WarmHeld(); });
    } catch (const std::system_error &) {
        // Without a thread it is done when a shape asks.
    }
}

WarmingBeside::~WarmingBeside()
{
    if (_thread.joinable()) {
        _thread.join();
    }
}

PosedSample::PosedSample(std::shared_ptr<RigSession> rig,
                         SdfPathVector samples)
    : _rig(std::move(rig)), _samples(std::move(samples))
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
            const auto &session = _rig->Open(why);
            if (session) {
                _refused.clear();
                _shape = _samples.size() == 1
                             ? rigExec::RigExecPosedShape::Open(
                                   session, _samples.front(), why)
                             : rigExec::RigExecPosedShape::Open(
                                   session, _samples, why, &_refused);
            }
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
    const uint64_t now = _rig->Edits();
    if (_measured.ok && SamePose(pose, _pose)) {
        if (now == _at || _shape->Update()) {
            _at = now;
            _rig->Saw(now);
            return true;
        }
    }
    _measured = {};
    const bool stands = _Measure(pose, why);
    _pose = pose;
    _why = stands ? std::string() : *why;
    _at = now;
    if (stands) {
        _rig->Saw(now);
    }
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
PosedSample::Prepared() const
{
    return !_measured.ok || _shape->IsScaledPrepared();
}

void
PosedSample::Prepare()
{
    const LayerLock lock;
    const Private here;
    try {
        if (_measured.ok) {
            _shape->PrepareScaled();
        }
    } catch (const std::exception &) {
        // Scaled says why.
    }
}

bool
PosedSample::Scaled(float factor, std::vector<GfVec3f> *points,
                    std::string *why)
{
    const LayerLock lock;
    const Private here;
    try {
        return _shape->EvaluateScaled(factor, points, why);
    } catch (const std::exception &error) {
        *why = error.what();
        return false;
    }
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
