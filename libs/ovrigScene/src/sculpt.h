// A mesh in hand for the brushes: usdRig's sculpt surface and strokes over
// what the scene had when it was read. Nothing here holds the stage: the
// scene fills a SculptSource, and a finished stroke goes back to it as
// plain data (ovrig_edit_sculpt).
#ifndef OVRIG_SCENE_SCULPT_H
#define OVRIG_SCENE_SCULPT_H

#include "ovrig/scene.h"

#include "shapes.h"

#include "rigExecAuthoring/shapeAuthoring.h"
#include "rigExecMath/sculptTopology.h"

#include "pxr/base/gf/matrix4d.h"
#include "pxr/base/vt/array.h"

#include <atomic>
#include <cstdint>
#include <functional>
#include <memory>
#include <mutex>
#include <string>
#include <vector>

PXR_NAMESPACE_USING_DIRECTIVE

namespace ovrig {

// Sets the message ovrig_scene_last_error gives and answers `status`.
// Defined beside it.
ovrig_status_t SceneFail(ovrig_status_t status, std::string message);

// How the faces of the meshes worked on last hang together, which is found
// once for each: it changes with neither a pose nor a stroke.
class Topologies {
public:
    using Ptr = rigExec::RigExecSculptTopology::Ptr;

    // Makes it if need be. Two that ask for the same one make it once.
    Ptr Of(const VtIntArray &counts, const VtIntArray &indices, size_t points,
           bool leftHanded, std::string *why);
    // Whether it is there, or one is just being made. Does not wait.
    bool Has(const VtIntArray &counts, const VtIntArray &indices, size_t points,
             bool leftHanded);

private:
    struct One {
        VtIntArray counts, indices;
        Ptr made;
        bool Is(const VtIntArray &c, const VtIntArray &i, size_t points,
                bool leftHanded) const
        {
            return made->PointCount() == points &&
                   made->IsLeftHanded() == leftHanded && counts == c &&
                   indices == i;
        }
    };
    std::mutex _held;
    std::vector<One> _made; // the one asked for last at the back
};

// What a target is on the stage.
struct SculptSource {
    ovrig_path_id_t mesh = OVRIG_INVALID_PATH_ID;
    VtIntArray counts, indices;
    bool leftHanded = false;
    std::shared_ptr<Topologies> topologies;
    // As the newest pose has them, in the mesh's own space.
    VtVec3fArray shown;
    GfMatrix4d toWorld{1.0};
    // OVRIG_SCULPT_POINTS: as authored at the target's time.
    // OVRIG_SCULPT_SHAPE: as shown, and the sample in the pose.
    VtVec3fArray authored;
    std::shared_ptr<const SculptPose> pose;
    // And the pose without the shapes, or empty. With several, the offsets
    // each sample has.
    VtVec3fArray base;
    std::vector<rigExec::RigExecShapeDeltas> own;
    // Some of their shapes have samples that are not in hand, which `base`
    // is without too.
    bool partial = false;
    // OVRIG_SCULPT_WEIGHTS: a weight a point.
    std::vector<float> field;
    // OVRIG_SCULPT_INFLUENCE: the mover's table.
    VtIntArray jointIndices;
    VtFloatArray jointWeights;
    int elementSize = 1;
    int influenceCount = 0;
    // What a mirror pairs: the mesh's points at rest, and for an influence
    // where each rests, in the mesh's own space, and its name. Empty with a
    // reason when there are none.
    VtVec3fArray rest;
    std::vector<GfVec3f> influenceRests;
    std::vector<std::string> influenceNames;
    std::string restless;
};

// Neither reads the stage nor does what grows with the mesh.
ovrig_sculpt_t *OpenSculpt(const ovrig_sculpt_desc_t &desc,
                           SculptSource source);
// What has a rig ready for its shapes when it is found, or for none closes
// what was let go of.
ovrig_standing_t *StandingAhead(std::shared_ptr<RigSession> rig);
// Any other work for a thread of its own.
ovrig_standing_t *WorkAhead(std::function<void()> work);
const ovrig_sculpt_desc_t &SculptTarget(const ovrig_sculpt_t &sculpt);
// Takes the target as it now is; `*out_changed` is OVRIG_SCULPT_MOVED and
// OVRIG_SCULPT_VALUES bits.
ovrig_status_t SyncSculpt(ovrig_sculpt_t *sculpt, SculptSource source,
                          uint32_t *out_changed);

} // namespace ovrig

#endif // OVRIG_SCENE_SCULPT_H
