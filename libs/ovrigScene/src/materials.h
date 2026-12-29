// What the materials bound to a mesh say of its look, for a renderer with no
// stage of its own to read them from.
#ifndef OVRIG_SCENE_MATERIALS_H
#define OVRIG_SCENE_MATERIALS_H

#include "pxr/base/gf/vec2f.h"
#include "pxr/base/gf/vec3f.h"
#include "pxr/usd/sdf/path.h"
#include "pxr/usd/usd/prim.h"
#include "pxr/usd/usd/timeCode.h"

#include <cstdint>
#include <vector>

PXR_NAMESPACE_USING_DIRECTIVE

namespace ovrig {

struct MaterialLook {
    SdfPath material;
    // The colour a surface has under white light, linear Rec.709, and the
    // attribute whose value it is as it stands: empty when it is worked out.
    bool hasColour = false;
    GfVec3f colour{0.0f};
    SdfPath colourFrom;
    // 1 for a surface nothing is seen through, and where that is from.
    float opacity = 1.0f;
    SdfPath opacityFrom;
    // Whether any of it may be another at another time.
    bool varies = false;
    // An iris and a pupil in place of a colour: half their widths and
    // heights on an eyeball of radius 1.
    bool isEye = false;
    GfVec2f iris{0.0f};
    GfVec2f pupil{0.0f};
};

struct MeshMaterials {
    std::vector<MaterialLook> materials;
    // The material of each face, or NoMaterial. Empty when every face has
    // the first one, or there is none.
    std::vector<uint32_t> faces;
    static constexpr uint32_t NoMaterial = 0xffffffffu;
};

// The materials UsdShade computes for a mesh and its materialBind face
// subsets: direct and collection bindings, inherited ones and their strength,
// those for previews before those for any purpose.
MeshMaterials ReadMaterials(const UsdPrim &mesh, UsdTimeCode time);

} // namespace ovrig

#endif // OVRIG_SCENE_MATERIALS_H
