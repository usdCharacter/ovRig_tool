// What the materials bound to a mesh say of its look, for a renderer with no
// stage of its own to read them from.
#ifndef OVRIG_SCENE_MATERIALS_H
#define OVRIG_SCENE_MATERIALS_H

#include "pxr/base/gf/vec2f.h"
#include "pxr/base/gf/vec3f.h"
#include "pxr/usd/sdf/path.h"
#include "pxr/usd/usd/prim.h"
#include "pxr/usd/usd/timeCode.h"

#include <array>
#include <cstdint>
#include <string>
#include <vector>

PXR_NAMESPACE_USING_DIRECTIVE

namespace ovrig {

// An input a picture gives: a UsdUVTexture and what it is read by.
struct MaterialMap {
    // The picture, resolved; empty for an input that has none.
    std::string file;
    // The mesh's primvar of texture coordinates.
    std::string st;
    // How the file's numbers are meant: 0 as the file says, 1 as they are, 2
    // as sRGB.
    uint32_t space = 0;
    // The component that is read, or 4 for the first three.
    uint32_t channel = 4;
    // What is past the picture's edges, across and up: 0 nothing, 1 its edge,
    // 2 it again, 3 it again mirrored.
    std::array<uint32_t, 2> wrap{0, 0};
    std::array<float, 4> scale{1.0f, 1.0f, 1.0f, 1.0f};
    std::array<float, 4> bias{0.0f, 0.0f, 0.0f, 0.0f};
    // The coordinates it is read at: s * [0] + t * [1] + [2] and the same of
    // the rest.
    std::array<float, 6> place{1.0f, 0.0f, 0.0f, 0.0f, 1.0f, 0.0f};
};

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
    // An opacity under this is none and over it whole, when it is over 0.
    float threshold = 0.0f;
    float roughness = 0.5f;
    float metallic = 0.0f;
    // Pictures over the four; what stands above is drawn without them.
    MaterialMap colourMap, opacityMap, roughnessMap, metallicMap;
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

// A mesh's texture coordinates for each corner of each face, whatever they
// were authored for. Empty when it has none of that name that fit. *varies:
// they may be others at another time.
std::vector<std::array<float, 2>> ReadCoordinates(const UsdPrim &mesh,
                                                  const std::string &name,
                                                  UsdTimeCode time,
                                                  bool *varies);

struct Picture {
    uint32_t width = 0, height = 0;
    bool srgb = false;
    // Red, green, blue and opacity, row by row from the top.
    std::vector<uint8_t> texels;
};

// Reads a picture, one of bytes made smaller if a side is longer than `most`.
// Any thread.
bool ReadPicture(const std::string &file, uint32_t space, uint32_t most,
                 Picture *out);

} // namespace ovrig

#endif // OVRIG_SCENE_MATERIALS_H
