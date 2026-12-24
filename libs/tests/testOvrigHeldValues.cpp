// Values under a hand over a stage two readers share: the Metal backend's
// store (its OpenUSD side, which builds on any platform) shows them, the
// application's stage and its layers do not, and letting go shows the stage.
#include "../ovrigRender/backends/metal/heldValues.h"

#include <pxr/base/gf/vec3f.h>
#include <pxr/base/tf/token.h>
#include <pxr/base/vt/array.h>
#include <pxr/usd/sdf/layer.h>
#include <pxr/usd/sdf/path.h>
#include <pxr/usd/usd/attribute.h>
#include <pxr/usd/usd/prim.h>
#include <pxr/usd/usd/stage.h>

#include <cmath>
#include <cstdio>
#include <filesystem>
#include <string>
#include <vector>

PXR_NAMESPACE_USING_DIRECTIVE
using namespace ovrig::render;
using namespace ovrig::render::metal;

namespace {

int gFailures = 0;

void
Check(bool ok, const std::string &what)
{
    if (!ok) {
        std::fprintf(stderr, "FAIL: %s\n", what.c_str());
        ++gFailures;
    }
}

const char *const kStage = R"(#usda 1.0
(
    defaultPrim = "World"
    upAxis = "Y"
)

def Xform "World"
{
    def Cube "Box" (
        prepend apiSchemas = ["MaterialBindingAPI"]
    )
    {
        double size = 2
        color3f[] primvars:displayColor = [(1, 0, 0)]
        rel material:binding = </World/Paint>
        double3 xformOp:translate = (0, 0, 0)
        uniform token[] xformOpOrder = ["xformOp:translate"]
    }

    def SphereLight "Lamp"
    {
        float inputs:intensity = 10
        float inputs:radius = 1
    }

    def Material "Paint"
    {
        token outputs:surface.connect = </World/Paint/Surface.outputs:surface>

        def Shader "Surface"
        {
            uniform token info:id = "UsdPreviewSurface"
            float inputs:roughness = 0.5
            token outputs:surface
        }
    }

    def PointInstancer "Many"
    {
        point3f[] positions = [(0, 0, 0)]
        int[] protoIndices = [0]
        rel prototypes = </World/Many/One>

        def Sphere "One"
        {
        }
    }
}
)";

// The store's value of what each check moves.
double
Extent(const SceneData &scene)
{
    const Geom &g = scene.geoms[size_t(scene.geomByPath.at("/World/Box"))];
    double most = 0;
    for (float v : g.points) {
        most = std::fmax(most, std::fabs(double(v)));
    }
    return most;
}

struct Hand {
    SceneData *scene;

    bool Hold(const std::string &prim, const std::string &name,
              const std::string &type, const std::vector<double> &numbers,
              const std::vector<std::string> &texts, Refreshed *refreshed)
    {
        std::vector<uint8_t> shown(1, 0);
        std::string error;
        *refreshed = Refreshed{};
        const bool done = HoldValues({Value(prim, name, type, numbers, texts)},
                                     scene, &shown, refreshed, &error);
        return done && shown[0];
    }

    bool Release(const std::string &prim, const std::string &name)
    {
        Refreshed refreshed;
        std::string error;
        return ReleaseValues({Value(prim, name, "", {}, {})}, scene, &refreshed,
                             &error);
    }

    static ValueWrite Value(const std::string &prim, const std::string &name,
                            const std::string &type,
                            const std::vector<double> &numbers,
                            const std::vector<std::string> &texts)
    {
        ValueWrite value;
        value.prim = prim;
        value.name = name;
        value.typeName = type;
        value.numbers = numbers.data();
        value.numberCount = numbers.size();
        value.texts = texts;
        return value;
    }
};

} // namespace

int
main(int argc, char **argv)
{
    const std::filesystem::path dir = argc > 1 ? argv[1] : ".";
    std::filesystem::create_directories(dir);
    const std::string file = (dir / "held.usda").generic_string();
    const SdfLayerRefPtr layer = SdfLayer::CreateNew(file);
    Check(layer && layer->ImportFromString(kStage) && layer->Save(),
          "the stage is written");

    // The application's stage, and the backend's over the same layer.
    const UsdStageRefPtr app = UsdStage::Open(layer);
    SceneData scene;
    std::string error;
    Check(LoadRootLayer(file, 0.0, &scene, &error), "the store reads it");
    std::string authored;
    layer->ExportToString(&authored);

    Hand hand{&scene};
    Refreshed refreshed;
    const double before = Extent(scene);
    Check(hand.Hold("/World/Box", "size", "double", {6}, {}, &refreshed) &&
              !refreshed.geoms.empty(),
          "a size in hand is taken");
    Check(std::fabs(Extent(scene) - 3 * before) < 1e-4,
          "and the cube is that size");
    Check(hand.Hold("/World/Box", "size", "double", {4}, {}, &refreshed) &&
              std::fabs(Extent(scene) - 2 * before) < 1e-4,
          "the next sample of the drag takes its place");

    double size = 0;
    app->GetPrimAtPath(SdfPath("/World/Box"))
        .GetAttribute(TfToken("size"))
        .Get(&size);
    std::string now;
    layer->ExportToString(&now);
    Check(size == 2.0 && now == authored, "nothing is authored by it");

    // The stage is written while the hand still has it: the hand's shows.
    app->GetPrimAtPath(SdfPath("/World/Box"))
        .GetAttribute(TfToken("size"))
        .Set(4.0);
    Refreshed again;
    Check(RefreshPrims({"/World/Box"}, &scene, &again, &error) &&
              std::fabs(Extent(scene) - 2 * before) < 1e-4,
          "landing changes nothing of what is seen");
    Check(hand.Release("/World/Box", "size") &&
              std::fabs(Extent(scene) - 2 * before) < 1e-4,
          "nor does letting go of what landed");
    app->GetPrimAtPath(SdfPath("/World/Box"))
        .GetAttribute(TfToken("size"))
        .Set(2.0);
    Check(RefreshPrims({"/World/Box"}, &scene, &again, &error) &&
              std::fabs(Extent(scene) - before) < 1e-4,
          "and an undo shows, with nothing left over the stage");

    Check(hand.Hold("/World/Box", "primvars:displayColor", "color3f[]",
                    {0, 0, 1}, {}, &refreshed),
          "an array of one colour");
    const Geom &box = scene.geoms[size_t(scene.geomByPath.at("/World/Box"))];
    Check(box.displayColor.values.size() >= 3 &&
              box.displayColor.values[2] == 1.0f,
          "is the box's colour");
    Check(hand.Release("/World/Box", "primvars:displayColor") &&
              scene.geoms[size_t(scene.geomByPath.at("/World/Box"))]
                      .displayColor.values[0] == 1.0f,
          "and red again when let go");

    Check(hand.Hold("/World/Lamp", "inputs:intensity", "float", {300}, {},
                    &refreshed) &&
              refreshed.lights,
          "a light's intensity");
    Check(hand.Hold("/World/Paint/Surface", "inputs:roughness", "float", {0.1},
                    {}, &refreshed) &&
              refreshed.materials,
          "a shader's input");
    // An attribute no layer has yet, and one that is text.
    Check(hand.Hold("/World/Box", "visibility", "token", {}, {"invisible"},
                    &refreshed),
          "a token nothing authored");
    Check(hand.Release("/World/Box", "visibility") &&
              hand.Release("/World/Lamp", "inputs:intensity") &&
              hand.Release("/World/Paint/Surface", "inputs:roughness"),
          "all let go");
    Check(hand.Release("/World/Box", "size"), "letting go twice is no error");

    Check(!hand.Hold("/World/Many/One", "radius", "double", {3}, {}, &refreshed),
          "a prototype waits for the stage");
    Check(!hand.Hold("/World/Gone", "size", "double", {3}, {}, &refreshed),
          "a prim that is not there is not shown");
    Check(!hand.Hold("/World/Box", "size", "double", {1, 2}, {}, &refreshed),
          "nor numbers that are not the type's");
    layer->ExportToString(&now);
    Check(now == authored, "the layer is as it was");

    if (gFailures) {
        std::fprintf(stderr, "%d checks failed\n", gFailures);
        return 1;
    }
    std::puts("testOvrigHeldValues: ok");
    return 0;
}
