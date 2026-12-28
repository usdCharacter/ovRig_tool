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

#include "pxr/base/gf/vec3f.h"
#include "pxr/usd/sdf/path.h"
#include "pxr/usd/usd/stage.h"

#include <atomic>
#include <cstdint>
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
    // `edits` counts what is written to the stage.
    RigSession(UsdStageRefPtr stage, SdfPath rig,
               std::shared_ptr<const std::atomic<uint64_t>> edits);
    ~RigSession();

    // Whether Warm has something to do: the rig is not open, or the stage has
    // been written to since. On any thread, without waiting.
    bool Due() const
    {
        return _seen.load() != _edits->load();
    }
    // Opens it, or takes in what was written since, ahead of time.
    void Warm();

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
    UsdStageRefPtr _stage;
    SdfPath _rig;
    std::shared_ptr<const std::atomic<uint64_t>> _edits;
    std::shared_ptr<rigExec::RigExecSculptSession> _session;
    std::string _why; // it did not open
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
    // Finds what Scaled takes, so that it need not evaluate the rig each time.
    void Prepare();
    // Whether Prepare has nothing to do.
    bool Prepared() const;
    // The points in that pose with the samples' offsets `factor` times as
    // long. False with `why` when the rig does not evaluate.
    bool Scaled(float factor, std::vector<GfVec3f> *points, std::string *why);

    // What it was made for, and since the first Stand what of that is
    // sculpted and what is not.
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
};

// Closes what the drawing thread has let go of.
void CloseShapes();

// Samples in one pose, for a mesh in hand and its strokes.
struct SculptPose {
    std::shared_ptr<PosedSample> sample;
    rigExec::RigExecSculptPose pose;
    uint64_t id = 0;
};

// The prim that holds a sample's offsets or target points, or empty.
SdfPath ShapeOwner(const UsdStagePtr &stage, const SdfPath &sample);

} // namespace ovrig

#endif // OVRIG_SCENE_SHAPES_H
