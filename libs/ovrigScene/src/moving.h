// The prims outside the rigs that change with time by what is authored on
// them: a keyed transform, a visibility, a sphere's radius, points that come
// from a cache. A rig's own values come with its poses, so its prims are not
// among them. What changes on the stage is looked at again alone, so an edit
// of a rig costs next to nothing here.
#ifndef OVRIG_SCENE_MOVING_H
#define OVRIG_SCENE_MOVING_H

#include "pxr/usd/sdf/path.h"
#include "pxr/usd/usd/prim.h"
#include "pxr/usd/usd/stage.h"

#include <map>
#include <set>

PXR_NAMESPACE_USING_DIRECTIVE

namespace ovrig {

// Whether a renderer reads this property off the stage: a prim's visibility,
// a sphere's radius, a mesh's colour, and none of a rig's. Which faces a subset
// holds is one only where it puts a material on them.
bool DrawnByItself(const UsdStageRefPtr &stage, const SdfPath &property);

class MovingPrims {
public:
    // A stage notice named this path: with `below`, all under it may be new.
    void Changed(const SdfPath &path, bool below);

    // The prims now, read where the stage changed since the last call. An
    // instance stands for what moves in its prototype.
    const std::set<SdfPath> &Read(const UsdStageRefPtr &stage);

private:
    void Look(const UsdPrim &prim, bool clips, bool below);

    std::set<SdfPath> _moving;
    std::map<SdfPath, bool> _changed;
    bool _all = true; // the whole stage is to be looked at
};

} // namespace ovrig

#endif // OVRIG_SCENE_MOVING_H
