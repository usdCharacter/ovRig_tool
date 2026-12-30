// The materials bound to a mesh -- see materials.h.
#include "materials.h"

#include "pxr/base/gf/color.h"
#include "pxr/base/gf/colorSpace.h"
#include "pxr/base/gf/vec4f.h"
#include "pxr/base/tf/stringUtils.h"
#include "pxr/usd/sdf/assetPath.h"
#include "pxr/usd/sdf/types.h"
#include "pxr/usd/usd/colorSpaceAPI.h"
#include "pxr/usd/usdGeom/mesh.h"
#include "pxr/usd/usdGeom/primvarsAPI.h"
#include "pxr/usd/usdGeom/subset.h"
#include "pxr/usd/usdGeom/tokens.h"
#include "pxr/usd/usdShade/material.h"
#include "pxr/usd/usdShade/materialBindingAPI.h"
#include "pxr/usd/usdShade/shader.h"
#include "pxr/usd/usdShade/tokens.h"
#include "pxr/usd/usdShade/utils.h"

#include <algorithm>
#include <cmath>
#include <map>
#include <string>

namespace ovrig {
namespace {

bool
IsOutput(const UsdAttribute &attr)
{
    return UsdShadeUtils::GetBaseNameAndType(attr.GetName()).second ==
           UsdShadeAttributeType::Output;
}

// What gives an input its value: an attribute that holds one, through any
// node graph's own inputs, or the output of the shader it is connected to.
UsdAttribute
Producer(const UsdShadeInput &input)
{
    if (!input) {
        return UsdAttribute();
    }
    const UsdShadeAttributeVector producers =
        input.GetValueProducingAttributes(/*shaderOutputsOnly=*/false);
    return producers.empty() ? UsdAttribute() : producers.front();
}

// A colour's numbers as linear Rec.709, which is what USD takes them for
// when nothing says otherwise. Returns whether they were that already.
bool
ToLinear(const UsdAttribute &attr, GfVec3f *colour)
{
    TfToken space = UsdColorSpaceAPI::ComputeColorSpaceName(attr);
    // The names shaders have had for it since before there were colour spaces.
    if (space == TfToken("sRGB") || space == TfToken("srgb_texture")) {
        space = GfColorSpaceNames->SRGBRec709;
    }
    if (space.IsEmpty() || space == GfColorSpaceNames->LinearRec709 ||
        space == GfColorSpaceNames->Raw || space == GfColorSpaceNames->Data ||
        space == GfColorSpaceNames->Identity ||
        space == GfColorSpaceNames->Unknown || !GfColorSpace::IsValid(space)) {
        return true;
    }
    *colour = GfColor(GfColor(*colour, GfColorSpace(space)),
                      GfColorSpace(GfColorSpaceNames->LinearRec709))
                  .GetRGB();
    return false;
}

bool
ReadColour(const UsdAttribute &attr, UsdTimeCode time, MaterialLook *look)
{
    VtValue value;
    if (!attr || !attr.Get(&value, time)) {
        return false;
    }
    if (value.IsHolding<GfVec4f>()) {
        const GfVec4f &v = value.UncheckedGet<GfVec4f>();
        look->colour = GfVec3f(v[0], v[1], v[2]);
    } else if (value.CanCast<GfVec3f>()) {
        look->colour = value.Cast<GfVec3f>().UncheckedGet<GfVec3f>();
    } else {
        return false;
    }
    look->hasColour = true;
    look->varies = look->varies || attr.ValueMightBeTimeVarying();
    if (ToLinear(attr, &look->colour)) {
        look->colourFrom = attr.GetPath();
    }
    return true;
}

// The value an input has, or `fallback`.
template <typename T>
T
Held(const UsdShadeShader &shader, const char *name, const T &fallback,
     UsdTimeCode time)
{
    const UsdAttribute from = Producer(shader.GetInput(TfToken(name)));
    VtValue value;
    if (!from || IsOutput(from) || !from.Get(&value, time)) {
        return fallback;
    }
    return value.CanCast<T>() ? value.Cast<T>().template UncheckedGet<T>()
                              : fallback;
}

std::string
Word(const UsdShadeShader &shader, const char *name, UsdTimeCode time)
{
    const std::string text =
        Held<std::string>(shader, name, std::string(), time);
    return text.empty()
               ? Held<TfToken>(shader, name, TfToken(), time).GetString()
               : text;
}

// The picture behind an input: one UsdUVTexture, read by a primvar's
// coordinates that a UsdTransform2d may place. Anything else is left to the
// fallback, a file of many tiles too.
void
ReadMap(const UsdShadeInput &input, UsdTimeCode time, MaterialMap *map)
{
    const UsdAttribute from = Producer(input);
    TfToken id;
    if (!from || !IsOutput(from)) {
        return;
    }
    const UsdShadeShader texture(from.GetPrim());
    if (!texture || !texture.GetShaderId(&id) || id != "UsdUVTexture") {
        return;
    }
    const SdfAssetPath file =
        Held(texture, "file", SdfAssetPath(), time);
    if (file.GetResolvedPath().empty() ||
        TfStringContains(file.GetResolvedPath(), "<UDIM>")) {
        return;
    }
    MaterialMap read;
    const std::string output =
        UsdShadeUtils::GetBaseNameAndType(from.GetName()).first.GetString();
    static const std::string kChannels = "rgba";
    read.channel = output.size() == 1 && kChannels.find(output) != std::string::npos
                       ? uint32_t(kChannels.find(output))
                       : 4;
    const std::string space = Word(texture, "sourceColorSpace", time);
    read.space = space == "raw" ? 1 : space == "sRGB" ? 2 : 0;
    const auto wrap = [&](const char *name) -> uint32_t {
        const std::string how = Word(texture, name, time);
        return how == "clamp" ? 1 : how == "repeat" ? 2 : how == "mirror" ? 3 : 0;
    };
    read.wrap = {wrap("wrapS"), wrap("wrapT")};
    const GfVec4f scale = Held(texture, "scale", GfVec4f(1.0f), time);
    const GfVec4f bias = Held(texture, "bias", GfVec4f(0.0f), time);
    std::copy_n(scale.data(), 4, read.scale.begin());
    std::copy_n(bias.data(), 4, read.bias.begin());
    UsdAttribute st = Producer(texture.GetInput(TfToken("st")));
    UsdShadeShader reader(st ? st.GetPrim() : UsdPrim());
    if (reader && reader.GetShaderId(&id) && id == "UsdTransform2d") {
        const GfVec2f size = Held(reader, "scale", GfVec2f(1.0f), time);
        const GfVec2f by = Held(reader, "translation", GfVec2f(0.0f), time);
        const double turn =
            Held(reader, "rotation", 0.0f, time) * 3.14159265358979 / 180.0;
        const float c = float(std::cos(turn)), s = float(std::sin(turn));
        read.place = {size[0] * c, -size[1] * s, by[0],
                      size[0] * s, size[1] * c,  by[1]};
        st = Producer(reader.GetInput(TfToken("in")));
        reader = UsdShadeShader(st ? st.GetPrim() : UsdPrim());
    }
    if (!reader || !reader.GetShaderId(&id) || id != "UsdPrimvarReader_float2") {
        return;
    }
    read.st = Word(reader, "varname", time);
    if (read.st.empty()) {
        return;
    }
    read.file = file.GetResolvedPath();
    *map = std::move(read);
}

// A colour input's value. One that is read from a texture or a primvar has
// the fallback the reader names; from one that names none there is no colour,
// and the mesh's own displayColor, which is what such a reader mostly reads,
// is drawn.
bool
ReadInput(const UsdShadeInput &input, UsdTimeCode time, MaterialLook *look)
{
    const UsdAttribute from = Producer(input);
    if (!from) {
        return false;
    }
    if (!IsOutput(from)) {
        return ReadColour(from, time, look);
    }
    const UsdShadeShader reader(from.GetPrim());
    const UsdAttribute fallback = Producer(reader.GetInput(TfToken("fallback")));
    if (!fallback || IsOutput(fallback)) {
        return false;
    }
    ReadColour(fallback, time, look);
    // It stands in for the picture: an edit of it is no edit of the colour.
    look->colourFrom = SdfPath();
    return look->hasColour;
}

// The input that is a shader's base colour, going by its name: these first,
// as the shaders in use have them, then any colour that says it is one.
UsdShadeInput
BaseColour(const UsdShadeShader &shader)
{
    static const char *const kNames[] = {
        "diffuseColor",  "baseColor",
        "base_color",    "diffuse_color_constant",
        "diffuse_color", "diffuse_reflection_color",
        "albedo",        "color"};
    for (const char *const name : kNames) {
        const UsdShadeInput input = shader.GetInput(TfToken(name));
        if (input) {
            return input;
        }
    }
    for (const UsdShadeInput &input : shader.GetInputs()) {
        if (input.GetTypeName().GetScalarType().GetRole() !=
            SdfValueRoleNames->Color) {
            continue;
        }
        const std::string name =
            TfStringToLowerAscii(input.GetBaseName().GetString());
        for (const char *const word : {"diffuse", "base", "albedo"}) {
            if (TfStringContains(name, word)) {
                return input;
            }
        }
    }
    return UsdShadeInput();
}

// The part of a UsdPreviewSurface that is drawn, with the values its
// specification gives an input nobody wrote.
void
ReadPreviewSurface(const UsdShadeShader &surface, UsdTimeCode time,
                   MaterialLook *look)
{
    const UsdShadeInput diffuse = surface.GetInput(TfToken("diffuseColor"));
    if (!Producer(diffuse)) {
        look->hasColour = true;
        look->colour = GfVec3f(0.18f);
    } else {
        ReadInput(diffuse, time, look);
    }
    ReadMap(diffuse, time, &look->colourMap);
    const auto number = [&](const char *name, float *out,
                            MaterialMap *map) -> SdfPath {
        const UsdShadeInput input = surface.GetInput(TfToken(name));
        const UsdAttribute from = Producer(input);
        if (from && !IsOutput(from) && from.Get(out, time)) {
            look->varies = look->varies || from.ValueMightBeTimeVarying();
            return from.GetPath();
        }
        if (map) {
            ReadMap(input, time, map);
        }
        return SdfPath();
    };
    look->opacityFrom = number("opacity", &look->opacity, &look->opacityMap);
    number("roughness", &look->roughness, &look->roughnessMap);
    number("metallic", &look->metallic, &look->metallicMap);
    number("opacityThreshold", &look->threshold, nullptr);
    const float least = look->threshold;
    if (least > 0.0f) {
        look->opacity = look->opacity < least ? 0.0f : 1.0f;
        look->opacityFrom = SdfPath();
    }
}

// A shader that draws an eye, by the inputs that give its iris and pupil
// their sizes: the picture itself is the shader's own business, and its
// colours are in its source. Returns whether it is one.
bool
ReadEye(const UsdShadeShader &shader, UsdTimeCode time, MaterialLook *look)
{
    const auto number = [&](const char *name, float *out) {
        const UsdAttribute from = Producer(shader.GetInput(TfToken(name)));
        if (!from || IsOutput(from) || !from.Get(out, time)) {
            return false;
        }
        look->varies = look->varies || from.ValueMightBeTimeVarying();
        return true;
    };
    float iris = 0.0f, pupil = 0.0f;
    if (!number("irisRadius", &iris) || !number("pupilRadius", &pupil)) {
        return false;
    }
    float across[4] = {1.0f, 1.0f, 1.0f, 1.0f};
    number("irisWidth", &across[0]);
    number("irisHeight", &across[1]);
    number("pupilWidth", &across[2]);
    number("pupilHeight", &across[3]);
    look->isEye = true;
    look->iris = GfVec2f(across[0], across[1]) * iris;
    look->pupil = GfVec2f(across[2], across[3]) * pupil;
    return true;
}

MaterialLook
ReadMaterial(const UsdShadeMaterial &material, UsdTimeCode time)
{
    MaterialLook look;
    look.material = material.GetPath();
    // The surface any renderer can read first, then those written for one:
    // there the base colour goes by its input's name.
    const UsdShadeShader surface = material.ComputeSurfaceSource();
    TfToken id;
    if (surface && surface.GetShaderId(&id) &&
        id == TfToken("UsdPreviewSurface")) {
        ReadPreviewSurface(surface, time, &look);
        return look;
    }
    if (surface && (ReadInput(BaseColour(surface), time, &look) ||
                    ReadEye(surface, time, &look))) {
        return look;
    }
    for (const UsdShadeOutput &output : material.GetSurfaceOutputs()) {
        const TfTokenVector parts =
            SdfPath::TokenizeIdentifierAsTokens(output.GetBaseName());
        if (parts.size() < 2) {
            continue;
        }
        const UsdShadeShader other = material.ComputeSurfaceSource(parts[0]);
        if (other && other.GetPath() != surface.GetPath() &&
            (ReadInput(BaseColour(other), time, &look) ||
             ReadEye(other, time, &look))) {
            break;
        }
    }
    return look;
}

} // namespace

std::vector<std::array<float, 2>>
ReadCoordinates(const UsdPrim &mesh, const std::string &name, UsdTimeCode time,
                bool *varies)
{
    std::vector<std::array<float, 2>> out;
    const UsdGeomPrimvar primvar =
        UsdGeomPrimvarsAPI(mesh).FindPrimvarWithInheritance(TfToken(name));
    *varies = primvar && primvar.ValueMightBeTimeVarying();
    VtValue value;
    VtIntArray counts, indices;
    const UsdGeomMesh geometry(mesh);
    if (!primvar || !primvar.ComputeFlattened(&value, time) ||
        !value.CanCast<VtVec2fArray>() ||
        !geometry.GetFaceVertexCountsAttr().Get(&counts, time) ||
        !geometry.GetFaceVertexIndicesAttr().Get(&indices, time)) {
        return out;
    }
    const VtVec2fArray held =
        value.Cast<VtVec2fArray>().UncheckedGet<VtVec2fArray>();
    const TfToken per = primvar.GetInterpolation();
    out.reserve(indices.size());
    size_t corner = 0;
    for (size_t face = 0; face < counts.size(); ++face) {
        for (int k = 0; k < counts[face]; ++k, ++corner) {
            if (corner >= indices.size()) {
                return {};
            }
            const size_t at = per == UsdGeomTokens->faceVarying ? corner
                              : per == UsdGeomTokens->constant  ? 0
                              : per == UsdGeomTokens->uniform
                                  ? face
                                  : size_t(indices[corner]);
            if (at >= held.size()) {
                return {};
            }
            out.push_back({held[at][0], held[at][1]});
        }
    }
    return out;
}

MeshMaterials
ReadMaterials(const UsdPrim &mesh, UsdTimeCode time)
{
    MeshMaterials out;
    UsdShadeMaterialBindingAPI::BindingsCache bindings;
    UsdShadeMaterialBindingAPI::CollectionQueryCache collections;
    std::map<SdfPath, uint32_t> known;
    const auto bound = [&](const UsdPrim &prim) {
        const UsdShadeMaterial material =
            UsdShadeMaterialBindingAPI(prim).ComputeBoundMaterial(
                &bindings, &collections, UsdShadeTokens->preview);
        if (!material) {
            return MeshMaterials::NoMaterial;
        }
        const auto [at, fresh] = known.emplace(
            material.GetPath(), uint32_t(out.materials.size()));
        if (fresh) {
            out.materials.push_back(ReadMaterial(material, time));
        }
        return at->second;
    };
    const uint32_t whole = bound(mesh);
    VtIntArray counts;
    const std::vector<UsdGeomSubset> subsets =
        UsdShadeMaterialBindingAPI(mesh).GetMaterialBindSubsets();
    if (subsets.empty() ||
        !UsdGeomMesh(mesh).GetFaceVertexCountsAttr().Get(&counts, time)) {
        return out;
    }
    out.faces.assign(counts.size(), whole);
    bool other = false, varies = false;
    for (const UsdGeomSubset &subset : subsets) {
        TfToken type;
        subset.GetElementTypeAttr().Get(&type);
        const uint32_t material = bound(subset.GetPrim());
        VtIntArray faces;
        if (type != UsdGeomTokens->face || material == whole ||
            !subset.GetIndicesAttr().Get(&faces, time)) {
            continue;
        }
        varies = varies || subset.GetIndicesAttr().ValueMightBeTimeVarying();
        for (const int face : faces) {
            if (face >= 0 && size_t(face) < out.faces.size()) {
                out.faces[size_t(face)] = material;
                other = true;
            }
        }
    }
    if (!other && whole != MeshMaterials::NoMaterial) {
        out.faces.clear();
    }
    for (MaterialLook &look : out.materials) {
        look.varies = look.varies || varies;
    }
    return out;
}

} // namespace ovrig
