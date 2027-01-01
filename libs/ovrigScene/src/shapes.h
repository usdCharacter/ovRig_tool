// Blend shapes sculpted on the posed mesh. usdRig does the work: a private
// stage over the same layers answers how each point of the pose follows an
// offset of the shape (rigExec/api/posedShape.h).
//
// Opening that stage compiles the rig, once for all its shapes, and measuring
// a pose evaluates it four times, so neither is for the thread that draws. The
// private stage reads the layers a commit writes, and hears of each write on
// the thread that makes it, which no two threads may do at once: whatever
// writes a layer holds a LayerLock for as long, and so does all of this.
#ifndef OVRIG_SCENE_SHAPES_H
#define OVRIG_SCENE_SHAPES_H

#include "rigExec/api/posedShape.h"
#include "rigExec/api/rigCopy.h"

#include "pxr/base/gf/vec3f.h"
#include "pxr/usd/sdf/path.h"
#include "pxr/usd/usd/stage.h"

#include <atomic>
#include <cmath>
#include <cstdint>
#include <functional>
#include <memory>
#include <mutex>
#include <string>
#include <thread>
#include <utility>
#include <vector>

PXR_NAMESPACE_USING_DIRECTIVE

namespace ovrig {

// Layers are the process's, so the lock is as well.
class LayerLock {
public:
    LayerLock();

    // For what somebody waits for: a commit, a save. A compile ahead of time
    // that has the lock (RigSession::Warm) is dropped for it.
    struct Now {};
    explicit LayerLock(Now);

    // Without waiting, for what the thread that draws can do a frame later.
    explicit LayerLock(std::try_to_lock_t);
    explicit operator bool() const
    {
        return _held.owns_lock();
    }

private:
    std::unique_lock<std::recursive_mutex> _held;
};

// Whether this thread is at work on a private stage, whose edits are news to
// nobody else.
bool OnPrivateStage();

// A rig's private stage, opened once something asks. The last owner of this
// and of a PosedSample may be the thread that draws, which leaves the closing
// to the next that works on one (CloseShapes).
class RigSession {
public:
    // `edits` counts what is written to the stage. While `copies` is set the
    // thread that has the scene gives copies of its rig (Give), and Warm waits
    // for one where it would compile.
    RigSession(UsdStageRefPtr stage, SdfPath rig,
               std::shared_ptr<const std::atomic<uint64_t>> edits,
               std::shared_ptr<const std::atomic<bool>> copies);
    ~RigSession();

    // Whether Warm has something to do: the rig is not open, or the stage has
    // been written to since. On any thread, without waiting.
    bool Due() const
    {
        return _seen.load() != _edits->load();
    }
    // Opens it, or takes in what was written since, ahead of time. Whoever
    // wants the lock Now has it dropped, and then it is Due as before.
    void Warm();
    // Warms it for a hand that is on a shape, again after each time that was
    // dropped and a rest, which gets longer. Returns once a shape can be
    // measured without a compile, or `left` says that nobody waits any more.
    void WarmBetween(const std::function<bool()> &left);

    // The scene's compiled rig, for Open to take in place of a compile. On the
    // thread that has the scene, without waiting, as are the next three.
    void Give(std::shared_ptr<rigExec::RigExecRigCopy> copy);
    // There is no copying the rig, so it is compiled. Until one is given.
    void NoCopy()
    {
        _uncopied = true;
    }
    // Whether a copy would be of use: none is there that stands, and the rig
    // is not open.
    bool TakesCopy() const;
    // Whether a hand is on a shape and waits for one.
    bool Awaits() const
    {
        return _awaits > 0;
    }

    // The rest is for whoever holds the LayerLock.
    //
    // As Warm, for one that is open, on a thread that the holder waits for.
    void WarmHeld();
    bool IsOpen() const
    {
        return bool(_session);
    }
    // The session, opened if it is not. Null with `why` when the rig does not
    // compile, which is not tried again before an edit.
    const std::shared_ptr<rigExec::RigExecSculptSession> &
    Open(std::string *why);
    // What Open opened, which stays the same for as long as this is there.
    const std::shared_ptr<rigExec::RigExecSculptSession> &Session() const
    {
        return _session;
    }
    // Takes note of the session having taken in the stage as it was at
    // `edits`.
    void Saw(uint64_t edits)
    {
        _seen = edits;
    }
    uint64_t Edits() const
    {
        return _edits->load();
    }

    const SdfPath &Rig() const
    {
        return _rig;
    }

private:
    // Lets go of a session left half way through an edit or a compile.
    void _Drop();
    std::shared_ptr<rigExec::RigExecRigCopy> _Copy() const;
    // Whether there is nothing to open it from but a compile that is not due:
    // a copy is still to come.
    bool _ForCopy() const
    {
        return *_copies && !_uncopied && !_Copy();
    }

    UsdStageRefPtr _stage;
    SdfPath _rig;
    std::shared_ptr<const std::atomic<uint64_t>> _edits;
    std::shared_ptr<rigExec::RigExecSculptSession> _session;
    std::atomic<bool> _open{false}; // there is a _session
    std::string _why;               // it did not open
    std::shared_ptr<const std::atomic<bool>> _copies;
    mutable std::mutex _copying; // for _copy
    std::shared_ptr<rigExec::RigExecRigCopy> _copy;
    std::atomic<bool> _uncopied{false};
    std::atomic<int> _awaits{0};
    // The edits it was opened, tried or brought up to date at.
    std::atomic<uint64_t> _seen{0};
};

// Has an open session take in an edit on a thread of its own while the thread
// that made the edit, and holds the LayerLock, evaluates the scene's rig with
// it: where both are compiled again, neither waits for the other. It is over
// when this goes, which has to be before anything is written.
class WarmingBeside {
public:
    explicit WarmingBeside(std::shared_ptr<RigSession> rig);
    ~WarmingBeside();
    WarmingBeside(const WarmingBeside &) = delete;
    WarmingBeside &operator=(const WarmingBeside &) = delete;

private:
    std::thread _thread;
};

bool SamePose(const rigExec::RigExecSculptPose &a,
              const rigExec::RigExecSculptPose &b);

// Samples of one mesh on their rig's session, sculpted as one.
class PosedSample {
public:
    PosedSample(std::shared_ptr<RigSession> rig, SdfPathVector samples);
    ~PosedSample();

    // Has the samples measured in `pose` as the stage now is. False with
    // `why` when they cannot be sculpted there.
    bool Stand(const rigExec::RigExecSculptPose &pose, std::string *why);
    // Whether the last Stand was in this pose and of the stage as it is. What
    // came of it Stood says.
    bool IsAt(const rigExec::RigExecSculptPose &pose) const
    {
        return _at == _rig->Edits() && SamePose(pose, _pose);
    }
    bool Stood(std::string *why) const
    {
        *why = _why;
        return _measured.ok;
    }
    // Of the last Stand.
    const rigExec::RigExecPosedMeasure &Measured() const
    {
        return _measured;
    }
    const std::vector<GfVec3f> &Points() const
    {
        return _shape->GetPosedPoints();
    }
    // What each sample needs for these points to move by `moves` in the pose
    // of the last Stand.
    rigExec::RigExecPosedResidual
    Refine(const rigExec::RigExecPointOffsets &moves);
    // A stroke of a run: strokes made one after the other, in the pose of the
    // last Stand and with nothing written in between.
    struct RunStroke {
        rigExec::RigExecPointOffsets moves;
        // What it adds to the offsets the ones before it come to, and how
        // near the points are with all of them; its own offsets are empty.
        rigExec::RigExecPointOffsets adds;
        rigExec::RigExecPosedResidual found;
    };
    // Finds what stroke `n` of a run needs, unless it is known. After others
    // that are not known it is only said whether it can be had at all, which
    // `known` tells apart. False with `why` when it cannot.
    bool Carry(size_t n, const rigExec::RigExecPointOffsets &moves,
               bool *known, std::string *why);
    const RunStroke &Carried(size_t n) const
    {
        return _run[n];
    }
    // Finds what Scaled takes, so that it need not evaluate the rig each time.
    void Prepare();
    // Whether Prepare has nothing to do.
    bool Prepared() const;
    // The points in that pose with the samples' offsets `factor` times as
    // long. False with `why` when the rig does not evaluate.
    bool Scaled(float factor, std::vector<GfVec3f> *points, std::string *why);

    // What it was made for, and since the first Stand what of that is
    // sculpted and what is not.
    const std::shared_ptr<RigSession> &Rig() const
    {
        return _rig;
    }
    const SdfPathVector &Samples() const
    {
        return _samples;
    }
    const SdfPathVector &Taken() const
    {
        return _shape->GetSamples();
    }
    const std::vector<std::pair<SdfPath, std::string>> &Refused() const
    {
        return _refused;
    }

private:
    bool _Measure(const rigExec::RigExecSculptPose &pose, std::string *why);

    std::shared_ptr<RigSession> _rig;
    SdfPathVector _samples;
    std::vector<std::pair<SdfPath, std::string>> _refused;
    std::unique_ptr<rigExec::RigExecPosedShape> _shape;
    rigExec::RigExecSculptPose _pose;
    rigExec::RigExecPosedMeasure _measured;
    std::string _why; // it does not stand
    uint64_t _at = 0; // the edits it has seen
    // The run it was last asked about, and at which edits.
    std::vector<RunStroke> _run;
    uint64_t _runAt = 0;
};

// Has what the drawing thread has let go of let go of the stage, and frees it
// on a thread of its own.
void CloseShapes();
// Waits until all of that is freed. Not for a thread that has the LayerLock.
void AwaitFreed();

// Samples in one pose, for a mesh in hand and its strokes.
struct SculptPose {
    std::shared_ptr<PosedSample> sample;
    rigExec::RigExecSculptPose pose;
    uint64_t id = 0;
};

// How far a stroke moved each point, x y z a point before and after.
// `skipped`, if given, counts those that are no number.
template <class After>
rigExec::RigExecPointOffsets
StrokeMoves(const uint32_t *points, const float *before, const After *after,
            size_t count, uint32_t *skipped)
{
    rigExec::RigExecPointOffsets moves;
    for (size_t i = 0; i < count; ++i) {
        GfVec3f by;
        for (size_t k = 0; k < 3; ++k) {
            by[k] = float(double(after[3 * i + k]) - double(before[3 * i + k]));
        }
        if (!std::isfinite(by[0]) || !std::isfinite(by[1]) ||
            !std::isfinite(by[2])) {
            if (skipped) {
                ++*skipped;
            }
            continue;
        }
        moves.indices.push_back(int(points[i]));
        moves.offsets.push_back(by);
    }
    return moves;
}

// The prim that holds a sample's offsets or target points, or empty.
SdfPath ShapeOwner(const UsdStagePtr &stage, const SdfPath &sample);

} // namespace ovrig

#endif // OVRIG_SCENE_SHAPES_H
