// What the scene's lists are made of: the prims of the stage that a list of
// pickers, deformers, limbs, spaces, wires or touch meshes reads, and what
// each is to them. A change of the stage is held against it, so that a list is
// read again for what it is of and for nothing else: a rig has thousands of
// prims, and most edits are of a few that no list knows.
#ifndef OVRIG_SCENE_STAGE_INDEX_H
#define OVRIG_SCENE_STAGE_INDEX_H

#include "pxr/usd/sdf/path.h"
#include "pxr/usd/usd/stage.h"

#include <algorithm>
#include <cstdint>
#include <map>
#include <set>

PXR_NAMESPACE_USING_DIRECTIVE

namespace ovrig {

class StageIndex {
public:
    // What a prim is to the lists.
    enum Part : uint32_t {
        Mover = 1 << 0,       // it has a rigExec:moves
        BlendShapes = 1 << 1, // a mover, of blend shapes
        // Anything else: a control, a joint, a picker, a mesh, a switch.
        Other = 1 << 2,
    };
    struct Row {
        uint32_t part = 0;
        SdfPathVector moves;
        // An animation layer's mover.
        bool layer = false;
        // What stage->Traverse() goes through.
        bool traversed = false;
    };
    // The prims that are something to a list. One that is not there is a part
    // of a rig that none reads: a shape and its samples, a weight, a pose.
    const std::map<SdfPath, Row> &Rows(const UsdStageRefPtr &stage);

    // What a change can have made different: parts of the prims that were at
    // `path` and below it and of those that are now. Of a property, those of
    // its prim. `wired` is set where one moves, or moved, what is itself in
    // the index: a control's avar, a mesh's points.
    uint32_t Changed(const UsdStageRefPtr &stage, const SdfPath &path,
                     bool *wired);
    // Whether a path is below a mover of blend shapes, where its shapes and
    // their samples are. False while nothing was listed yet.
    bool BelowShapes(const SdfPath &path) const;
    // Whether it is there, or is or is below what moves only that: the weight
    // of a combination, which reads shapes for another.
    bool OfShapes(const SdfPath &path) const;
    // Whether that is so of all it lists from a prim down, and if there is
    // any.
    bool OnlyOfShapes(const SdfPath &prim, bool *any) const;

private:
    static bool Read(const UsdPrim &prim, Row *row);
    void Walk(const UsdStageRefPtr &stage, const SdfPath &from);
    bool Wired(const Row &row) const;

    std::map<SdfPath, Row> _rows;
    bool _read = false;
};

// The pose interpolators of the stage, and which shape each pose drives. Read
// by one walk of the stage, and again only after a change to one of those: each
// interpolator asks, and a walk takes milliseconds.
class PoseIndex {
public:
    // In the order stage->Traverse() comes to them.
    const SdfPathVector &Interpolators(const UsdStageRefPtr &stage);
    // From a pose to the first blend input its weight goes to.
    const std::map<SdfPath, SdfPath> &Driven(const UsdStageRefPtr &stage);

    // Whether an interpolator was at a prim or below it, as they were walked
    // over last.
    bool AnyBelow(const SdfPath &prim) const
    {
        return std::any_of(
            _interpolators.begin(), _interpolators.end(),
            [&](const SdfPath &one) { return one.HasPrefix(prim); });
    }

    void Changed(const UsdStageRefPtr &stage, const SdfPath &path);

private:
    void Read(const UsdStageRefPtr &stage);

    SdfPathVector _interpolators;
    std::map<SdfPath, SdfPath> _driven;
    // Every interpolator and blend input that was walked over.
    std::set<SdfPath> _known;
    bool _read = false;
};

} // namespace ovrig

#endif
