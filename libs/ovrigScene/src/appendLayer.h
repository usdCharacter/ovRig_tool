// Appending a layer's animation: its keys, moved to start at a frame, joined
// to the keys the stage shows without that layer.
// Sublayers never add up. The strongest one that animates an attribute wins
// at every frame, so two takes in one stack show as one of them. Joining them
// means writing one curve that holds both, which is what this plans; scene.cpp
// writes it to the edit target and records it for undo.
#ifndef OVRIG_SCENE_APPEND_LAYER_H
#define OVRIG_SCENE_APPEND_LAYER_H

#include "curves.h"

#include "pxr/usd/sdf/layer.h"
#include "pxr/usd/usd/stage.h"

#include <string>
#include <vector>

namespace ovrig {

// One attribute's joined animation, in the stage's time.
struct AppendedChannel {
    SdfPath path;
    SdfValueTypeName type;
    SdfVariability variability = SdfVariabilityVarying;
    bool custom = false;
    bool curve = false; // `spline` holds it, else `samples`
    TsSpline spline;
    Samples samples;
};

struct AppendPlan {
    std::vector<AppendedChannel> channels;
    double start = 0.0; // the first appended key
    double end = 0.0;   // the last one
    size_t skipped = 0; // attributes of prims the stage does not have
    size_t arrays = 0;  // arrays it holds with no keys, which are left out
};

// Plans joining the animation of `source`, a layer whose times `when` takes to
// the stage's, to what the stage shows without it. What it sublayers and the
// clips it names are part of it. The first of its keys lands at `at`, or, when
// that is NaN, a frame after the last key of the stage's other layers. Keys
// already in the frames the take covers give way to it, and up to there an
// attribute holds the value it had. False, with the reason, when the layer
// animates nothing here.
bool PlanAppend(const UsdStageRefPtr &stage, const SdfLayerRefPtr &source,
                const SdfLayerOffset &when, double at, AppendPlan *out,
                std::string *why);

// Writes a plan to the edit target, in one change of the stage.
bool WriteAppend(const UsdStageRefPtr &stage, const AppendPlan &plan,
                 std::string *why);

} // namespace ovrig

#endif
