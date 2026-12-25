// Blend shapes sculpted on the posed mesh. usdRig does the work: a private
// stage over the same layers answers how each point of the pose follows an
// offset of the shape (rigExec/api/posedShape.h).
//
// Opening that stage compiles the rig and measuring a pose evaluates it four
// times, so neither is for the thread that draws. The private stage reads the
// layers a commit writes, which no two threads may do at once: whatever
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

// One sample, opened on a private stage once something asks. Its last owner
// may be the thread that draws, which leaves the closing to the next that
// works on one (CloseShapes).
class PosedSample {
public:
    // `edits` counts what is written to the stage.
    PosedSample(UsdStageRefPtr stage, SdfPath rig, SdfPath sample,
                std::shared_ptr<const std::atomic<uint64_t>> edits);
    ~PosedSample();

    // Has the sample measured in `pose` as the stage now is. False with
    // `why` when it cannot be sculpted there.
    bool Stand(const rigExec::RigExecSculptPose &pose, std::string *why);
    // Of the last Stand.
    const rigExec::RigExecPosedMeasure &Measured() const
    {
        return _measured;
    }
    const std::vector<GfVec3f> &Points() const
    {
        return _shape->GetPosedPoints();
    }
    // What the sample needs for these points to move by `moves` in the pose
    // of the last Stand.
    rigExec::RigExecPosedResidual
    Refine(const rigExec::RigExecPointOffsets &moves);

    const SdfPath &Sample() const
    {
        return _sample;
    }

private:
    bool _Measure(const rigExec::RigExecSculptPose &pose, std::string *why);

    UsdStageRefPtr _stage;
    SdfPath _rig, _sample;
    std::shared_ptr<const std::atomic<uint64_t>> _edits;
    std::unique_ptr<rigExec::RigExecPosedShape> _shape;
    rigExec::RigExecSculptPose _pose;
    rigExec::RigExecPosedMeasure _measured;
    uint64_t _at = 0; // the edits it has seen
};

// Closes what the drawing thread has let go of.
void CloseShapes();

bool SamePose(const rigExec::RigExecSculptPose &a,
              const rigExec::RigExecSculptPose &b);

// A sample in one pose, for a mesh in hand and its strokes.
struct SculptPose {
    std::shared_ptr<PosedSample> sample;
    rigExec::RigExecSculptPose pose;
    uint64_t id = 0;
};

// The prim that holds a sample's offsets or target points, or empty.
SdfPath ShapeOwner(const UsdStagePtr &stage, const SdfPath &sample);

} // namespace ovrig

#endif // OVRIG_SCENE_SHAPES_H
