// Weight composites: the tree of weight objects a mover's
// rigExec:weightObject binds, read for a panel to list, and the edits that
// author it.
// A composite is one weight object, or a RigExecCombineWeight folding an
// ordered list of others. Every object in it weights the mover's own
// target, the points property rigExec:moves names. Objects an edit makes go
// in a Scope named Weights under the rig root.
#ifndef OVRIG_SCENE_WEIGHTS_H
#define OVRIG_SCENE_WEIGHTS_H

#include "pxr/base/gf/vec3d.h"
#include "pxr/base/vt/array.h"
#include "pxr/usd/sdf/path.h"
#include "pxr/usd/usd/prim.h"
#include "pxr/usd/usd/stage.h"
#include "pxr/usd/usd/timeCode.h"

#include <cstdint>
#include <string>
#include <vector>

PXR_NAMESPACE_USING_DIRECTIVE

namespace ovrig {

// Values match ovrig_weight_kind_t and ovrig_weight_flag_t.
enum WeightKind {
    WeightStatic,
    WeightSphere,
    WeightPlane,
    WeightCurve,
    WeightDynamic,
    WeightCombine,
    WeightOther
};
enum WeightFlag : uint32_t {
    WeightEditable = 1u << 0,
    WeightVolume = 1u << 1,
    WeightStrength = 1u << 2,
    WeightFalloff = 1u << 3,
    WeightField = 1u << 4
};

struct WeightNode {
    UsdPrim prim;
    int parent = -1;
    int depth = 0;
    WeightKind kind = WeightOther;
    uint32_t flags = 0;
    std::string mode;
    std::string display;
    double strength = 1.0;
    double invert = 0.0;
    double falloffMin = 0.0;
    double falloffMax = 1.0;
    double shape[3] = {1.0, 1.0, 1.0};
    uint32_t valueCount = 0;
};

WeightKind WeightKindOf(const UsdPrim &prim);

// The mover's composite, the root first, each combine's inputs after it.
std::vector<WeightNode> ReadWeightTree(const UsdPrim &mover, UsdTimeCode time);

// The property the mover's weights are over: what rigExec:moves names.
SdfPath MoverWeightTarget(const UsdPrim &mover);

// A static weight's field over `count` points, whatever its representation.
// False when its values do not fit that many points.
bool StaticWeightValues(const UsdPrim &node, size_t count,
                        std::vector<float> *out);

// One edit (ovrig_weight_op_t).
struct WeightEdit {
    int op = 0;
    std::string text;
    std::vector<double> values;
    // The points the mover weights, and where they are in the rig's asset
    // space: a new volume starts around them.
    size_t pointCount = 0;
    GfVec3d centre{0.0};
    double radius = 1.0;
};

// Whether the edit changes nothing but `node`'s own spec.
bool WeightEditIsLocal(int op);

// Authors the edit in the stage's edit target. `node` may be invalid for an
// add. False with `why` when it cannot be done; the caller restores the
// rig's spec then.
bool ApplyWeightEdit(const UsdStagePtr &stage, const UsdPrim &rig,
                     const UsdPrim &mover, const UsdPrim &node,
                     const WeightEdit &edit, std::string *why);

// A skin mover's joint weights: `size` influences a point, each an index
// into rigExec:influences and its weight.
struct SkinTable {
    VtIntArray indices;
    VtFloatArray weights;
    int size = 1;
};

// False when the mover has no table or its arrays do not fit each other.
bool ReadSkinTable(const UsdPrim &mover, SkinTable *out);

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

// The weight one influence is to have on each of some points, or their
// whole rows, in which case the influence and the weights are not read.
struct SkinEdit {
    uint32_t influence = 0;
    std::vector<uint32_t> points;
    std::vector<float> weights;
    SkinRows rows;
    // Scales a point's other influences so its weights sum to one. Where
    // it has no other, this one takes it whole.
    bool normalise = true;
    // The mesh's points: a mover with no table yet gets an empty row each.
    size_t pointCount = 0;
};

// Changes the table in place. An influence new to a point takes a slot
// whose weight is zero; when some point has none left, every row grows by
// one slot. False with `why` for an edit the table cannot take.
bool EditSkinTable(SkinTable *table, size_t influenceCount,
                   const SkinEdit &edit, std::string *why);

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

// Authors the edit on the mover in the stage's edit target. `landing` is of
// an edit of rows, and may be null.
bool ApplySkinEdit(const UsdPrim &mover, const SkinEdit &edit, std::string *why,
                   SkinLanding *landing = nullptr);

} // namespace ovrig

#endif
