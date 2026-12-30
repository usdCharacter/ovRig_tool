// Attribute values as a value editor takes them: numbers, some elements of
// an array, or text, for every value type Sdf has.
//
// A numeric value is a run of elements, each `stride` numbers wide: one
// element for a scalar, a vector, a quaternion (real part first, as usda
// writes one) or a matrix (row by row), and one an entry for an array. An
// array's elements are read and written where they stand, so an edit of a
// few points of a mesh of a million carries only those few.
#ifndef OVRIG_SCENE_VALUES_H
#define OVRIG_SCENE_VALUES_H

#include "pxr/base/gf/matrix4d.h"
#include "pxr/base/vt/value.h"
#include "pxr/usd/sdf/path.h"
#include "pxr/usd/sdf/valueTypeName.h"
#include "pxr/usd/usd/attribute.h"
#include "pxr/usd/usd/prim.h"
#include "pxr/usd/usd/timeCode.h"

#include <cstdint>
#include <map>
#include <string>
#include <vector>

PXR_NAMESPACE_USING_DIRECTIVE

namespace ovrig {

// How a numeric value is laid out; a stride of 0 is no numeric value.
struct ValueShape {
    uint32_t stride = 0;
    size_t length = 0; // elements: 1 for what is no array
    bool array = false;
};
ValueShape ShapeOf(const VtValue &value);

// Numbers in one element of a type, 0 for a type that holds none.
uint32_t StrideOf(const SdfValueTypeName &type);

// Every number of a value, element by element. False for no numeric value.
bool NumbersOf(const VtValue &value, std::vector<double> *out);

// The numbers as a value of a type; a whole type rounds each one and keeps
// it in its range. False when the type takes no numbers, or not that many.
bool ValueOf(const SdfValueTypeName &type, const double *numbers, size_t count,
             VtValue *out);

// The floats of an array of three-float elements, or null.
const float *Triples(const VtValue &value, size_t *length);

// Reads, or writes, whole elements of an array held in `value`: `numbers`
// is one element after another, in the order of `at`. The array is copied
// at most once, when something else still shares it. False when `value`
// holds no numeric array or an index is past its end, and then nothing is
// changed.
bool ReadElements(const VtValue &value, const std::vector<uint32_t> &at,
                  std::vector<double> *numbers);
bool WriteElements(VtValue *value, const std::vector<uint32_t> &at,
                   const std::vector<double> &numbers);

// The text of a string, token, asset or path expression value, or of each
// entry of an array of them. False for anything else.
bool TextsOf(const VtValue &value, std::vector<std::string> *out);
bool TextValueOf(const SdfValueTypeName &type,
                 const std::vector<std::string> &texts, VtValue *out);

// What a text value can be picked from: a token's allowed tokens, or the
// files beside the one an asset path names that are of its kind, each
// spelled as the authored path spells its own. Empty when anything goes.
std::vector<std::string> ChoicesOf(const UsdAttribute &attr, UsdTimeCode time);

// The range an attribute's limits metadata gives it, soft before hard.
// Either end can be missing; false when both are.
bool LimitsOf(const UsdAttribute &attr, double *low, bool *hasLow, double *high,
              bool *hasHigh, bool *strict);

// A prim's local-to-world at a time, with these attributes reading the
// numbers given in place of the stage's: where a transform op being dragged
// would put it.
GfMatrix4d WorldWith(const UsdPrim &prim, UsdTimeCode time,
                     const std::map<SdfPath, std::vector<double>> &held);

} // namespace ovrig

#endif // OVRIG_SCENE_VALUES_H
