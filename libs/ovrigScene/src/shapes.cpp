// Sculpting blend shapes in a pose -- see shapes.h.
#include "shapes.h"
#include "ovrig/guard.h"
#include "rigExec/api/stageReading.h"

#include "pxr/base/gf/range3d.h"
#include "pxr/base/tf/token.h"
#include "pxr/usd/usd/prim.h"
#include "pxr/usd/usd/relationship.h"

#include <condition_variable>
#include <chrono>
#include <exception>
#include <map>
#include <optional>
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

// What was let go of, and is to let go of the stage.
struct LetGo {
    struct Shape {
        std::unique_ptr<rigExec::RigExecPosedShape> shape;
        std::shared_ptr<rigExec::RigExecSculptSession> session; // it is on
    };
    std::vector<Shape> shapes;
    std::vector<std::shared_ptr<rigExec::RigExecSculptSession>> sessions;
};

struct Closing {
    std::mutex mutex;
    LetGo left;
    size_t freeing = 0; // threads at it
    std::condition_variable freed;
};

Closing &
ToClose()
{
    static Closing *const closing = new Closing;
    return *closing;
}

// The compile ahead of time that runs or is about to, and how many wait for
// the lock who are not to wait for it.
struct Ahead {
    std::mutex mutex;
    std::shared_ptr<rigExec::RigExecStageReading> reading;
    int wanted = 0;
};

Ahead &
TheAhead()
{
    static Ahead *const ahead = new Ahead;
    return *ahead;
}

// While one stands, the thread's compile can be stopped. Null where someone
// waits already, and then there is to be none.
class AheadScope {
public:
    AheadScope()
    {
        const std::lock_guard<std::mutex> held(TheAhead().mutex);
        if (TheAhead().wanted == 0) {
            _reading = std::make_shared<rigExec::RigExecStageReading>();
            TheAhead().reading = _reading;
        }
    }
    ~AheadScope()
    {
        const std::lock_guard<std::mutex> held(TheAhead().mutex);
        if (TheAhead().reading == _reading) {
            TheAhead().reading.reset();
        }
    }
    AheadScope(const AheadScope &) = delete;
    AheadScope &operator=(const AheadScope &) = delete;
    const std::shared_ptr<rigExec::RigExecStageReading> &Reading() const
    {
        return _reading;
    }

private:
    std::shared_ptr<rigExec::RigExecStageReading> _reading;
};

} // namespace

LayerLock::LayerLock() : _held(Layers()) {}

LayerLock::LayerLock(Now) : _held(Layers(), std::try_to_lock)
{
    if (_held.owns_lock()) {
        return;
    }
    {
        const std::lock_guard<std::mutex> held(TheAhead().mutex);
        ++TheAhead().wanted;
        if (TheAhead().reading) {
            TheAhead().reading->Stop();
        }
    }
    _held.lock();
    const std::lock_guard<std::mutex> held(TheAhead().mutex);
    --TheAhead().wanted;
}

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
    LetGo gone;
    {
        const std::lock_guard<std::mutex> held(ToClose().mutex);
        std::swap(gone, ToClose().left);
    }
    if (gone.sessions.empty()) {
        return; // the shapes are of a session that stays: a call on it
    }
    for (const auto &session : gone.sessions) {
        session->ReleaseStage();
    }
    for (LetGo::Shape &one : gone.shapes) {
        if (one.session->GetStage()) {
            one.shape.reset();
        }
    }
    // A rig's program is most of what closing takes, and has nothing of the
    // stage any more: it goes without the lock.
    const auto shared = std::make_shared<LetGo>(std::move(gone));
    {
        const std::lock_guard<std::mutex> held(ToClose().mutex);
        ++ToClose().freeing;
    }
    const auto free = [](LetGo &all) {
        all = {};
        // Told under the mutex: whoever waits may end the process next.
        const std::lock_guard<std::mutex> held(ToClose().mutex);
        --ToClose().freeing;
        ToClose().freed.notify_all();
    };
    try {
        Thread("freeing a shape's rig", [shared, free] {
            free(*shared);
        }).detach();
    } catch (const std::exception &) {
        free(*shared);
    }
}

void
AwaitFreed()
{
    std::unique_lock<std::mutex> held(ToClose().mutex);
    ToClose().freed.wait(held, [] { return ToClose().freeing == 0; });
}

RigSession::RigSession(UsdStageRefPtr stage, SdfPath rig,
                       std::shared_ptr<const std::atomic<uint64_t>> edits,
                       std::shared_ptr<const std::atomic<bool>> copies)
    : _stage(std::move(stage)), _rig(std::move(rig)), _edits(std::move(edits)),
      _copies(std::move(copies))
{
}

void
RigSession::Give(std::shared_ptr<rigExec::RigExecRigCopy> copy)
{
    _uncopied = false;
    const std::lock_guard<std::mutex> held(_copying);
    _copy = std::move(copy);
}

std::shared_ptr<rigExec::RigExecRigCopy>
RigSession::_Copy() const
{
    const std::lock_guard<std::mutex> held(_copying);
    return _copy && _copy->Stands() ? _copy : nullptr;
}

bool
RigSession::TakesCopy() const
{
    return !_open && !_Copy();
}

RigSession::~RigSession()
{
    if (_session) {
        const std::lock_guard<std::mutex> held(ToClose().mutex);
        ToClose().left.sessions.push_back(std::move(_session));
    }
}

const std::shared_ptr<rigExec::RigExecSculptSession> &
RigSession::Open(std::string *why)
{
    const uint64_t now = Edits();
    if (!_session && _seen != now) {
        try {
            if (const std::shared_ptr<rigExec::RigExecRigCopy> copy = _Copy()) {
                _session = rigExec::RigExecSculptSession::Open(_stage, _rig,
                                                               copy, &_why);
            }
            if (!_session) {
                _session =
                    rigExec::RigExecSculptSession::Open(_stage, _rig, &_why);
            }
            _open = bool(_session);
            const std::lock_guard<std::mutex> held(_copying);
            _copy.reset();
        } catch (const rigExec::RigExecStageReadingStopped &) {
            throw; // it says nothing of the rig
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
    // Before the lock: who wants it has to find what to stop.
    const AheadScope ahead;
    if (!ahead.Reading()) {
        return;
    }
    const LayerLock lock;
    CloseShapes();
    if (!Due() || (!_session && _ForCopy())) {
        return;
    }
    // One that is stopped is good for nothing, so not a session that a shape
    // is measured on: that has only an edit to take in.
    const bool spare = !_session || _session.use_count() == 1;
    try {
        std::optional<rigExec::RigExecStageReadingScope> stoppable;
        if (spare) {
            stoppable.emplace(ahead.Reading());
        }
        if (_session) {
            WarmHeld();
        } else {
            const Private here;
            std::string why;
            Open(&why);
        }
    } catch (const rigExec::RigExecStageReadingStopped &) {
        _Drop();
    }
}

void
RigSession::WarmBetween(const std::function<bool()> &left)
{
    using namespace std::chrono_literals;
    using Clock = std::chrono::steady_clock;
    // Someone who poses with a brush in hand has the machine compile once in
    // a while and not without end. A stroke that lands compiles by itself.
    struct Awaiting {
        std::atomic<int> &count;
        ~Awaiting()
        {
            --count;
        }
    } const awaiting{_awaits};
    ++_awaits;
    for (std::chrono::milliseconds rest = 250ms; Due() && !left();
         rest = std::min<std::chrono::milliseconds>(2 * rest, 8s)) {
        while (!_open && _ForCopy() && Due() && !left()) {
            std::this_thread::sleep_for(2ms);
        }
        const bool copied = bool(_Copy());
        Warm();
        if (copied) {
            rest = 125ms; // the copier says when to go on
            std::this_thread::sleep_for(2ms);
            continue;
        }
        const Clock::time_point until = Clock::now() + rest;
        while (Due() && !left() && Clock::now() < until) {
            std::this_thread::sleep_for(20ms);
        }
    }
}

void
RigSession::_Drop()
{
    if (_session) {
        const std::lock_guard<std::mutex> held(ToClose().mutex);
        ToClose().left.sessions.push_back(std::move(_session));
        _open = false;
    }
    CloseShapes();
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
    } catch (const rigExec::RigExecStageReadingStopped &) {
        throw;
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
        ToClose().left.shapes.push_back({std::move(_shape), _rig->Session()});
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
    _run.clear();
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
PosedSample::Carry(size_t n, const rigExec::RigExecPointOffsets &moves,
                   bool *known, std::string *why)
{
    const LayerLock lock;
    *known = false;
    if (_runAt != _at) {
        _run.clear();
        _runAt = _at;
    }
    if (n < _run.size()) {
        const rigExec::RigExecPointOffsets &had = _run[n].moves;
        if (had.indices == moves.indices && had.offsets == moves.offsets) {
            *known = true;
            return true;
        }
        _run.resize(n);
    }
    // By itself: with others it would seem to be there where they are.
    if (_shape->Solve(moves).indices.empty()) {
        *why = "no offset of the shape moves these points";
        return false;
    }
    if (n > _run.size()) {
        return true;
    }
    // For where all of them together have the points: one may bend another
    // way after the others than alone.
    std::map<int, GfVec3f> to, had;
    const auto sum = [](std::map<int, GfVec3f> *into,
                        const rigExec::RigExecPointOffsets &one) {
        for (size_t i = 0; i < one.indices.size(); ++i) {
            const auto [at, first] =
                into->emplace(one.indices[i], one.offsets[i]);
            if (!first) {
                at->second += one.offsets[i];
            }
        }
    };
    for (const RunStroke &one : _run) {
        sum(&to, one.moves);
        sum(&had, one.adds);
    }
    sum(&to, moves);
    rigExec::RigExecPointOffsets all;
    for (const auto &[point, move] : to) {
        all.indices.push_back(point);
        all.offsets.push_back(move);
    }
    RunStroke made;
    try {
        made.found = Refine(all);
    } catch (const std::exception &error) {
        made.found = {};
        made.found.reason = error.what();
    }
    if (!made.found.ok) {
        *why = "the shape cannot take the stroke: " + made.found.reason;
        return false;
    }
    std::map<int, GfVec3f> now;
    sum(&now, made.found.offsets);
    // One that needs no offset any more gives back what it had.
    for (const auto &[point, offset] : had) {
        now[point] -= offset;
    }
    for (const auto &[point, more] : now) {
        if (more != GfVec3f(0.0f)) {
            made.adds.indices.push_back(point);
            made.adds.offsets.push_back(more);
        }
    }
    made.found.offsets = {};
    made.moves = moves;
    _run.push_back(std::move(made));
    *known = true;
    return true;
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
