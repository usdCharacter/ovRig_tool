// What a mover weights: its weight objects and joint weights. usdRig's
// weightAuthoring reads and edits them; here is what the scene asks about them
// besides, and the landing of a stroke's rows on joint weights that may have
// changed since it began.
#ifndef OVRIG_SCENE_WEIGHTS_H
#define OVRIG_SCENE_WEIGHTS_H

#include "rigExecAuthoring/weightAuthoring.h"

#include "pxr/base/gf/vec3f.h"
#include "pxr/base/vt/array.h"
#include "pxr/usd/sdf/path.h"
#include "pxr/usd/usd/prim.h"
#include "pxr/usd/usd/stage.h"

#include <cstdint>
#include <optional>
#include <string>
#include <vector>

PXR_NAMESPACE_USING_DIRECTIVE

namespace ovrig {

// Whether a prim is a weight object a panel lists, and whether it is a sphere,
// plane or curve.
bool IsWeight(const UsdPrim &prim);
bool IsWeightVolume(const UsdPrim &prim);

// The property the mover's weights are over: what rigExec:moves names.
SdfPath MoverWeightTarget(const UsdPrim &mover);

// A static weight's field over `count` points, whatever its representation.
// False when its values do not fit that many points.
bool StaticWeightValues(const UsdPrim &node, size_t count,
                        std::vector<float> *out);

using SkinTable = rigExec::RigExecSkinWeights;

// A skin mover's joint weights, empty when it has none and nothing when its
// arrays do not fit each other.
std::optional<SkinTable> ReadSkinTable(const UsdPrim &mover);

// How many influences the mover names.
size_t SkinInfluenceCount(const UsdPrim &mover);

// Whole rows a stroke has changed, `size` slots each, one for each of an
// edit's points, as they were when it began and as it left them.
struct SkinRows {
    int size = 0; // 0 for none
    std::vector<int> beforeIndices, afterIndices;
    std::vector<float> beforeWeights, afterWeights;
    std::vector<uint32_t> locked; // the influences it kept
};

// How a stroke's rows landed.
struct SkinLanding {
    uint32_t touched = 0;
    uint32_t skipped = 0; // for a number that is none
    uint32_t rebased = 0; // onto a row that had been changed since
    double maxError = 0.0; // of a weight on the stage from what was meant
};

// A stroke's rows for some points.
struct SkinEdit {
    std::vector<uint32_t> points;
    SkinRows rows;
    // Whether a row changed since is normalised.
    bool normalise = true;
    // The mesh's points: a mover with no table yet gets an empty row each.
    size_t pointCount = 0;
};

// Where a skin's influences rest, in the space of the mesh it moves, and
// their paths. Empty with a reason when one has no placement of its own.
void ReadInfluenceRests(const UsdPrim &mover, const UsdPrim &mesh,
                        std::vector<GfVec3f> *rests,
                        std::vector<std::string> *names, std::string *why);

// Puts a stroke's rows in the table. A row that is still what the stroke
// began from becomes what the stroke made, to the bit; one that is not
// takes what the stroke added to each influence, and is then normalised
// around the locked ones if the edit says so.
bool LandSkinRows(SkinTable *table, size_t influenceCount, const SkinEdit &edit,
                  SkinLanding *landing, std::string *why);

// Lands the rows and writes the table in the stage's edit target. Throws with
// the reason for what it refuses, as usdRig's edits do.
SkinLanding ApplySkinRows(const UsdPrim &mover, const SkinEdit &edit);

} // namespace ovrig

#endif
