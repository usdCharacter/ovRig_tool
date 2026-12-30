// The materials a mesh's faces are drawn with, as UsdShade binds them.
#include "ovrig/scene.h"

#include <cmath>
#include <cstdio>
#include <cstring>
#include <filesystem>
#include <fstream>
#include <string>
#include <vector>

namespace {

int gFailures = 0;

void
Check(bool ok, const std::string &what)
{
    if (!ok) {
        ++gFailures;
        std::fprintf(stderr, "FAILED: %s\n", what.c_str());
    }
}

ovrig_str_t
Str(const std::string &text)
{
    return ovrig_str_t{text.data(), text.size()};
}

struct Bound {
    std::vector<ovrig_material_t> materials;
    std::vector<uint32_t> faces;

    // The first colour, or nothing's.
    std::vector<float> Colour(size_t i = 0) const
    {
        if (i >= materials.size() || !materials[i].has_colour) {
            return {};
        }
        return {materials[i].colour, materials[i].colour + 3};
    }
};

struct Scene {
    ovrig_scene_t *raw = nullptr;

    ovrig_path_id_t Id(const std::string &path) const
    {
        ovrig_path_id_t id = OVRIG_INVALID_PATH_ID;
        ovrig_scene_path_id(raw, Str(path), &id);
        return id;
    }

    Bound Of(const std::string &mesh) const
    {
        Bound out;
        uint32_t count = 0, faces = 0;
        const ovrig_path_id_t id = Id(mesh);
        // The totals first, then as much as they say.
        Check(ovrig_scene_mesh_materials(raw, id, nullptr, 0, &count, nullptr,
                                         0, &faces) == OVRIG_OK,
              mesh + " answers");
        out.materials.resize(count);
        out.faces.resize(faces);
        ovrig_scene_mesh_materials(raw, id, out.materials.data(), count,
                                   &count, out.faces.data(), faces, &faces);
        return out;
    }
};

bool
Near(const std::vector<float> &got, const std::vector<float> &want)
{
    if (got.size() != want.size()) {
        return false;
    }
    for (size_t i = 0; i < got.size(); ++i) {
        if (std::fabs(got[i] - want[i]) > 1e-3f) {
            return false;
        }
    }
    return true;
}

std::string
Material(const std::string &name, const std::string &inputs,
         const std::string &more = "",
         const std::string &id = "uniform token info:id = "
                                 "\"UsdPreviewSurface\"",
         const std::string &output = "outputs:surface")
{
    const std::string path = "</Looks/" + name + "/Surface.outputs:out>";
    return "def Material \"" + name + "\"\n{\n    token " + output +
           ".connect = " + path + "\n    def Shader \"Surface\"\n    {\n" + id +
           "\n" + inputs + "\n        token outputs:out\n    }\n" + more + "}\n";
}

// A strip of three quads with what is said of it.
std::string
Strip(const std::string &name, const std::string &body,
      const std::string &meta = "")
{
    return "def Mesh \"" + name +
           "\" (prepend apiSchemas = [\"MaterialBindingAPI\"" + meta +
           "])\n{\n    int[] faceVertexCounts = [4, 4, 4]\n"
           "    int[] faceVertexIndices = [0, 1, 5, 4, 1, 2, 6, 5, 2, 3, 7, "
           "6]\n    point3f[] points = [(0,0,0), (1,0,0), (2,0,0), (3,0,0), "
           "(0,1,0), (1,1,0), (2,1,0), (3,1,0)]\n" +
           body + "}\n";
}

std::string
Bind(const std::string &material, const std::string &purpose = "",
     const std::string &strength = "")
{
    return "    rel material:binding" + purpose + " = </Looks/" + material +
           ">" +
           (strength.empty()
                ? ""
                : " (bindMaterialAs = \"" + strength + "\")") +
           "\n";
}

std::string
Subset(const std::string &name, const std::string &indices,
       const std::string &body, const std::string &family = "materialBind",
       const std::string &element = "face")
{
    return "    def GeomSubset \"" + name +
           "\" (prepend apiSchemas = [\"MaterialBindingAPI\"])\n    {\n"
           "    uniform token elementType = \"" +
           element + "\"\n    uniform token familyName = \"" + family +
           "\"\n    int[] indices = [" + indices + "]\n" + body + "    }\n";
}

std::string
Stage()
{
    std::string text = "#usda 1.0\n(\n    defaultPrim = \"Set\"\n)\n"
                       "def Scope \"Looks\"\n{\n";
    text += Material("red", "color3f inputs:diffuseColor = (1, 0, 0)");
    text += Material("blue", "color3f inputs:diffuseColor = (0, 0, 1)");
    text += Material("plain", "");
    text += Material("clear", "color3f inputs:diffuseColor = (0.5, 0.5, 0.5)\n"
                              "float inputs:opacity = 0");
    text += Material("cut", "float inputs:opacity = 0.4\n"
                            "float inputs:opacityThreshold = 0.5");
    text += Material("coded", "color3f inputs:diffuseColor = (0.5, 0.5, 0.5) "
                              "(colorSpace = \"srgb_rec709_scene\")");
    text += Material("moving", "color3f inputs:diffuseColor.timeSamples = "
                               "{1: (0, 0, 0), 11: (1, 1, 1)}");
    text += Material("read", "color3f inputs:diffuseColor.connect = "
                             "</Looks/read/Paint.outputs:result>",
                     "    def Shader \"Paint\"\n    {\n"
            "uniform token info:id = \"UsdPrimvarReader_float3\"\n"
            "string inputs:varname = \"displayColor\"\n"
            "color3f outputs:result\n    }\n");
    text += Material("picture", "color3f inputs:diffuseColor.connect = "
                                "</Looks/picture/Image.outputs:rgb>",
                     "    def Shader \"Image\"\n    {\n"
            "uniform token info:id = \"UsdUVTexture\"\n"
            "float4 inputs:fallback = (0.2, 0.4, 0.6, 1)\n"
            "float3 outputs:rgb\n    }\n");
    const std::string from = "</Looks/painted/";
    text += Material("painted",
                     "color3f inputs:diffuseColor.connect = " + from +
                         "Image.outputs:rgb>\n"
                         "float inputs:opacity.connect = " +
                         from +
                         "Image.outputs:a>\n"
                         "float inputs:opacityThreshold = 0.5\n"
                         "float inputs:roughness.connect = " +
                         from +
                         "Image.outputs:g>\n"
                         "float inputs:metallic = 0.75",
                     "    string inputs:set = \"map1\"\n"
                     "    def Shader \"Image\"\n    {\n"
                     "uniform token info:id = \"UsdUVTexture\"\n"
                     "asset inputs:file = @checks.tga@\n"
                     "token inputs:sourceColorSpace = \"sRGB\"\n"
                     "token inputs:wrapS = \"repeat\"\n"
                     "token inputs:wrapT = \"clamp\"\n"
                     "float4 inputs:scale = (0.5, 1, 1, 1)\n"
                     "float4 inputs:fallback = (0.2, 0.4, 0.6, 1)\n"
                     "float2 inputs:st.connect = " +
                         from +
                         "Place.outputs:result>\n"
                         "float3 outputs:rgb\nfloat outputs:a\n"
                         "float outputs:g\n    }\n"
                         "    def Shader \"Place\"\n    {\n"
                         "uniform token info:id = \"UsdTransform2d\"\n"
                         "float2 inputs:in.connect = " +
                         from +
                         "Where.outputs:result>\n"
                         "float inputs:rotation = 90\n"
                         "float2 inputs:scale = (2, 3)\n"
                         "float2 inputs:translation = (0.25, 0.5)\n"
                         "float2 outputs:result\n    }\n"
                         "    def Shader \"Where\"\n    {\n"
                         "uniform token info:id = \"UsdPrimvarReader_float2\"\n"
                         "string inputs:varname.connect = </Looks/painted"
                         ".inputs:set>\nfloat2 outputs:result\n    }\n");
    // A material's own input behind its shader's.
    text += Material("public", "color3f inputs:diffuseColor.connect = "
                               "</Looks/public.inputs:paint>",
                     "    color3f inputs:paint = (0, 1, 0)\n");
    const std::string mdl =
        "uniform token info:implementationSource = \"sourceAsset\"\n"
        "uniform asset info:mdl:sourceAsset = @OmniPBR.mdl@";
    text += Material("omni", "color3f inputs:emissive_color = (9, 9, 9)\n"
                             "color3f inputs:diffuse_color_constant = "
                             "(0.1, 0.2, 0.3)",
                     "", mdl, "outputs:mdl:surface");
    text += Material("own", "color3f inputs:glow = (9, 9, 9)\n"
                            "color3f inputs:my_base_tint = (0.3, 0.2, 0.1)",
                     "", mdl, "outputs:mdl:surface");
    text += Material("mute", "float inputs:irisRadius = 0.5", "", mdl,
                     "outputs:mdl:surface");
    text += Material("eye", "float inputs:irisRadius = 0.5\n"
                            "float inputs:irisHeight = 0.8\n"
                            "float inputs:pupilRadius = 0.2\n"
                            "float inputs:pupilWidth = 0.5",
                     "", mdl, "outputs:mdl:surface");
    text += Material("wide", "float inputs:irisRadius = 0.5\n"
                             "float inputs:pupilRadius.timeSamples = "
                             "{1: 0.1, 11: 0.3}",
                     "", mdl, "outputs:mdl:surface");
    text += "}\ndef Xform \"Set\"\n{\n";
    for (const char *const name :
         {"red", "plain", "clear", "cut", "coded", "moving", "read", "picture",
          "public", "omni", "own", "mute", "eye", "wide"}) {
        text += Strip(name, Bind(name));
    }
    text += Strip("bare", "");
    text += Strip("painted",
                  Bind("painted") +
                      "    texCoord2f[] primvars:map1 = [(0,0), (1,0), (2,0), "
                      "(3,0), (0,1), (1,1), (2,1), (3,1)] (interpolation = "
                      "\"vertex\")\n"
                      "    texCoord2f[] primvars:each = [(0,0), (0.5,1)] "
                      "(interpolation = \"uniform\")\n"
                      "    int[] primvars:each:indices = [0, 1, 0]\n"
                      "    texCoord2f[] primvars:few = [(0,0), (1,1)] "
                      "(interpolation = \"faceVarying\")\n");
    text += Strip("parts",
                  Bind("red") + Subset("a", "1", Bind("blue")) +
                      Subset("b", "2, 7, -1", Bind("clear")) +
                      Subset("points", "0", Bind("clear"), "materialBind",
                             "point") +
                      Subset("other", "0", Bind("clear"), "shapes"));
    text += Strip("loose", Subset("a", "1", Bind("blue")));
    text += Strip("asWhole", Bind("red") + Subset("a", "0, 1", ""));
    text += Strip("purposes",
                  Bind("red") + Bind("blue", ":preview") +
                      Bind("clear", ":full"));
    text += Strip("fullOnly", Bind("red", ":full"));
    // A binding above, one that gives way to those below and one that does
    // not, and one by a collection.
    const auto group = [&](const std::string &name, const std::string &bind) {
        text += "def Xform \"" + name +
                "\" (prepend apiSchemas = [\"MaterialBindingAPI\", "
                "\"CollectionAPI:some\"])\n{\n" +
                bind + Strip("own", Bind("red")) + Strip("none", "") + "}\n";
    };
    group("weak", Bind("blue"));
    group("strong", Bind("blue", "", "strongerThanDescendants"));
    group("some", "    rel collection:some:includes = </Set/some/none>\n"
                  "    rel material:binding:collection:some = "
                  "[</Set/some.collection:some>, </Looks/blue>]\n");
    return text + "}\n";
}

// Two texels by two, as a TGA: red, green, blue, and a clear white one.
std::string
Checks()
{
    const unsigned char bytes[] = {
        0, 0, 2,   0,   0, 0,   0,   0, 0,   0, 0,   0,   2,   0,   2,   0,
        32, 0x28, 0, 0, 255, 255, 0, 255, 0, 255, 255, 0, 0, 255, 255, 255,
        255, 0};
    return std::string(reinterpret_cast<const char *>(bytes), sizeof(bytes));
}

} // namespace

int
main(int argc, char **argv)
{
    namespace fs = std::filesystem;
    if (argc < 2) {
        std::fprintf(stderr, "usage: testOvrigMaterials <scratch directory>\n");
        return 2;
    }
    const fs::path scratch = fs::u8path(argv[1]);
    fs::create_directories(scratch);
    const std::string file = (scratch / "looks.usda").generic_u8string();
    std::ofstream(fs::u8path(file), std::ios::binary) << Stage();
    std::ofstream(scratch / "checks.tga", std::ios::binary) << Checks();
    ovrig_scene_desc_t desc;
    std::memset(&desc, 0, sizeof(desc));
    desc.abi_version = OVRIG_ABI_VERSION;
    desc.root_layer = Str(file);
    Scene scene;
    if (ovrig_scene_open(&desc, &scene.raw) != OVRIG_OK) {
        std::fprintf(stderr, "FAILED: the looks open\n");
        return 1;
    }
    const std::vector<float> none, red{1, 0, 0}, blue{0, 0, 1};
    const auto colour = [&](const std::string &mesh) {
        return scene.Of("/Set/" + mesh).Colour();
    };

    Bound got = scene.Of("/Set/red");
    Check(got.materials.size() == 1 && got.faces.empty() &&
              Near(got.Colour(), red) && got.materials[0].opacity == 1.0f &&
              !got.materials[0].varies &&
              got.materials[0].prim == scene.Id("/Looks/red") &&
              got.materials[0].colour_from ==
                  scene.Id("/Looks/red/Surface.inputs:diffuseColor"),
          "a mesh bound whole has the one material and no list of faces");
    Check(scene.Of("/Set/bare").materials.empty(), "one that is not has none");
    Check(Near(colour("plain"), {0.18f, 0.18f, 0.18f}),
          "a preview surface that names no colour is its default's");
    got = scene.Of("/Set/clear");
    Check(got.materials.size() == 1 && got.materials[0].opacity == 0.0f &&
              got.materials[0].opacity_from ==
                  scene.Id("/Looks/clear/Surface.inputs:opacity"),
          "a clear one says so");
    got = scene.Of("/Set/cut");
    Check(got.materials.size() == 1 && got.materials[0].opacity == 0.0f &&
              got.materials[0].opacity_from == OVRIG_INVALID_PATH_ID,
          "under the threshold there is nothing");
    got = scene.Of("/Set/coded");
    Check(Near(got.Colour(), {0.2140f, 0.2140f, 0.2140f}) &&
              got.materials[0].colour_from == OVRIG_INVALID_PATH_ID,
          "a colour in sRGB is made linear, and is no attribute's own then");
    Check(Near(colour("read"), none) &&
              scene.Of("/Set/read").materials.size() == 1,
          "one read from the mesh's displayColor leaves it to the mesh");
    Check(Near(colour("picture"), {0.2f, 0.4f, 0.6f}),
          "a texture's fallback stands in for it");
    const auto text = [](ovrig_str_t s) { return std::string(s.data, s.size); };
    got = scene.Of("/Set/painted");
    Check(got.materials.size() == 1, "a painted mesh has its material");
    const ovrig_material_t &painted = got.materials.at(0);
    const ovrig_map_t &map = painted.colour_map;
    Check(Near(got.Colour(), {0.2f, 0.4f, 0.6f}) &&
              painted.threshold == 0.5f && painted.metallic == 0.75f &&
              painted.metallic_map.file.size == 0,
          "the numbers stand beside the pictures");
    Check(text(map.file).find("checks.tga") != std::string::npos &&
              text(map.st) == "map1" && map.space == 2 && map.channel == 4 &&
              map.wrap[0] == 2 && map.wrap[1] == 1 && map.scale[0] == 0.5f &&
              map.bias[0] == 0.0f && painted.opacity_map.channel == 3 &&
              painted.roughness_map.channel == 1,
          "a picture is told by its file, coordinates, part and edges");
    // Scaled, then turned, then moved: (1, 0) goes to (0.25, 2.5).
    Check(Near({map.place[0], map.place[3]}, {0, 2}) &&
              Near({map.place[1], map.place[4]}, {-3, 0}) &&
              Near({map.place[2], map.place[5]}, {0.25f, 0.5f}),
          "and where it is placed");
    const auto st = [&](const std::string &name) {
        std::vector<float> out(24);
        uint32_t corners = 0;
        Check(ovrig_scene_mesh_st(scene.raw, scene.Id("/Set/painted"),
                                  Str(name), out.data(), 12, &corners,
                                  nullptr) == OVRIG_OK,
              name + " answers");
        out.resize(corners * 2);
        return out;
    };
    Check(Near(st("map1"), {0, 0, 1, 0, 1, 1, 0, 1, 1, 0, 2, 0,
                            2, 1, 1, 1, 2, 0, 3, 0, 3, 1, 2, 1}),
          "coordinates of points are each corner's");
    const std::vector<float> each = st("each");
    Check(each.size() == 24 && each[0] == 0.0f && each[8] == 0.5f &&
              each[15] == 1.0f && each[16] == 0.0f,
          "and those of faces, by their indices");
    Check(st("few").empty() && st("none").empty(), "what does not fit is none");
    ovrig_picture_t *picture = nullptr;
    const uint8_t *texels = nullptr;
    uint32_t width = 0, height = 0;
    bool srgb = false;
    Check(ovrig_picture_read(map.file, map.space, 64, &picture) == OVRIG_OK &&
              ovrig_picture_texels(picture, &texels, &width, &height, &srgb) ==
                  OVRIG_OK &&
              width == 2 && height == 2 && srgb,
          "a picture is read");
    const std::vector<uint8_t> want{255, 0, 0,   255, 0,   255, 0,   255,
                                    0,   0, 255, 255, 255, 255, 255, 0};
    Check(texels && std::vector<uint8_t>(texels, texels + 16) == want,
          "from its top row, in red, green, blue and opacity");
    ovrig_picture_free(picture);
    Check(ovrig_picture_read(Str("nowhere.png"), 0, 64, &picture) != OVRIG_OK &&
              !picture,
          "one that is not there is refused");
    got = scene.Of("/Set/public");
    Check(Near(got.Colour(), {0, 1, 0}) &&
              got.materials[0].colour_from ==
                  scene.Id("/Looks/public.inputs:paint"),
          "a material's own input is followed");
    Check(Near(colour("omni"), {0.1f, 0.2f, 0.3f}),
          "an MDL material's base colour goes by its name");
    Check(Near(colour("own"), {0.3f, 0.2f, 0.1f}),
          "or by what the name says");
    Check(Near(colour("mute"), none) && !scene.Of("/Set/mute").materials[0].is_eye,
          "one with no such input names none");
    const auto two = [](const float *v) { return std::vector<float>{v[0], v[1]}; };
    got = scene.Of("/Set/eye");
    Check(got.materials.size() == 1 && got.materials[0].is_eye &&
              !got.materials[0].has_colour && !got.materials[0].varies &&
              Near(two(got.materials[0].iris), {0.5f, 0.4f}) &&
              Near(two(got.materials[0].pupil), {0.1f, 0.2f}),
          "an eye's has the sizes of its iris and its pupil");

    got = scene.Of("/Set/parts");
    Check(got.materials.size() == 3 &&
              got.faces == std::vector<uint32_t>{0, 1, 2} &&
              Near(got.Colour(0), red) && Near(got.Colour(1), blue) &&
              got.materials[2].opacity == 0.0f,
          "face subsets of the materialBind family have their own");
    got = scene.Of("/Set/loose");
    Check(got.materials.size() == 1 &&
              got.faces == std::vector<uint32_t>{OVRIG_NO_MATERIAL, 0,
                                                 OVRIG_NO_MATERIAL},
          "the faces in none have the mesh's, here nothing");
    got = scene.Of("/Set/asWhole");
    Check(got.materials.size() == 1 && got.faces.empty(),
          "a subset bound to nothing has the mesh's");

    Check(Near(colour("purposes"), blue), "a binding for previews wins");
    Check(scene.Of("/Set/fullOnly").materials.empty(),
          "one for final renders alone is not for here");
    Check(Near(colour("weak/none"), blue) && Near(colour("weak/own"), red),
          "a binding above reaches what has none of its own");
    Check(Near(colour("strong/own"), blue), "a stronger one all of it");
    Check(Near(colour("some/none"), blue) && Near(colour("some/own"), red),
          "a collection's what is in it");

    ovrig_scene_set_time(scene.raw, 6.0);
    got = scene.Of("/Set/moving");
    Check(Near(got.Colour(), {0.5f, 0.5f, 0.5f}) && got.materials[0].varies,
          "one that is animated is read at the time and says it varies");
    got = scene.Of("/Set/wide");
    Check(Near(two(got.materials[0].pupil), {0.2f, 0.2f}) &&
              got.materials[0].varies,
          "a pupil that is animated too");
    uint32_t count = 0, faces = 0;
    Check(ovrig_scene_mesh_materials(scene.raw, scene.Id("/Set/nobody"),
                                     nullptr, 0, &count, nullptr, 0,
                                     &faces) != OVRIG_OK,
          "a prim that is not there is refused");
    ovrig_scene_close(scene.raw);
    if (gFailures == 0) {
        std::printf("testOvrigMaterials: ok\n");
    }
    return gFailures ? 1 : 0;
}
