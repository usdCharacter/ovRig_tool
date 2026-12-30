// The subsets ovrigScene authors are the ones OpenUSD reads, and the other
// way about: an edge is two points, the lower first, both ways. This is
// the one test of the scene library that also talks to OpenUSD itself.
#include "ovrig/scene.h"

#include "pxr/base/tf/token.h"
#include "pxr/base/vt/array.h"
#include "pxr/usd/sdf/layer.h"
#include "pxr/usd/usd/stage.h"
#include "pxr/usd/usdGeom/mesh.h"
#include "pxr/usd/usdGeom/subset.h"
#include "pxr/usd/usdGeom/tokens.h"

#include <cstdio>
#include <cstring>
#include <filesystem>
#include <fstream>
#include <limits>
#include <string>
#include <vector>

PXR_NAMESPACE_USING_DIRECTIVE

namespace {

int gFailures = 0;

void
Check(bool ok, const char *what)
{
    if (!ok) {
        ++gFailures;
        std::fprintf(stderr, "FAILED: %s\n", what);
    }
}

ovrig_str_t
Str(const std::string &text)
{
    return ovrig_str_t{text.data(), text.size()};
}

// A strip of three quads: points 0 to 3 below, 4 to 7 above.
const char *const kStrip =
    "#usda 1.0\n(\n    defaultPrim = \"Strip\"\n)\n\n"
    "def Mesh \"Strip\"\n{\n"
    "    int[] faceVertexCounts = [4, 4, 4]\n"
    "    int[] faceVertexIndices = [0, 1, 5, 4, 1, 2, 6, 5, 2, 3, 7, 6]\n"
    "    point3f[] points = [(0,0,0), (1,0,0), (2,0,0), (3,0,0), (0,1,0), "
    "(1,1,0), (2,1,0), (3,1,0)]\n"
    "    uniform token subdivisionScheme = \"none\"\n}\n";

ovrig_scene_t *
Open(const std::string &file)
{
    ovrig_scene_desc_t desc;
    std::memset(&desc, 0, sizeof(desc));
    desc.abi_version = OVRIG_ABI_VERSION;
    desc.root_layer = Str(file);
    ovrig_scene_t *scene = nullptr;
    return ovrig_scene_open(&desc, &scene) == OVRIG_OK ? scene : nullptr;
}

ovrig_path_id_t
Id(ovrig_scene_t *scene, const std::string &path)
{
    ovrig_path_id_t id = OVRIG_INVALID_PATH_ID;
    ovrig_scene_path_id(scene, Str(path), &id);
    return id;
}

ovrig_status_t
Edit(ovrig_scene_t *scene, ovrig_path_id_t mesh, const std::string &name,
     ovrig_subset_op_t op, const std::string &text,
     const std::vector<int32_t> &indices = {})
{
    ovrig_edit_t *edit = nullptr;
    ovrig_scene_begin_edit(scene, Str("Subsets"), &edit);
    ovrig_edit_subset(edit, mesh, Str(name), op, Str(text), indices.data(),
                      uint32_t(indices.size()));
    return ovrig_edit_commit(edit);
}

// A layer that takes no edits, which nothing of the C API makes: an undo or a
// redo it refuses says so, leaves the other layers alone and can be asked for
// again.
void
CheckRefused(const std::string &folder)
{
    namespace fs = std::filesystem;
    const std::string top = folder + "/refuse.usda",
                      below = folder + "/refuse_below.usda";
    std::ofstream(fs::u8path(below), std::ios::binary) << "#usda 1.0\n";
    std::ofstream(fs::u8path(top), std::ios::binary)
        << "#usda 1.0\n(\n    subLayers = [@./refuse_below.usda@]\n)\n";
    ovrig_scene_t *scene = Open(top);
    const SdfLayerHandle root = SdfLayer::Find(top),
                         layer = SdfLayer::Find(below);
    if (!scene || !root || !layer) {
        Check(false, "the two layers open");
        return;
    }
    ovrig_scene_set_edit_target(scene, 1);
    ovrig_edit_t *edit = nullptr;
    ovrig_scene_begin_edit(scene, Str("Make"), &edit);
    ovrig_edit_define_prim(edit, Str("/New"), Str("Cube"));
    Check(ovrig_edit_commit(edit) == OVRIG_OK, "a prim is made below");
    const double size = 5;
    ovrig_scene_begin_edit(scene, Str("Size"), &edit);
    ovrig_edit_set_time_range(edit, 1, 9);
    ovrig_edit_set_doubles(edit, Id(scene, "/New.size"),
                           std::numeric_limits<double>::quiet_NaN(), &size, 1);
    Check(ovrig_edit_commit(edit) == OVRIG_OK, "one edit of both layers");
    const auto text = [&]() {
        std::string upper, lower;
        root->ExportToString(&upper);
        layer->ExportToString(&lower);
        return upper + lower;
    };
    const std::string made = text();
    const auto refused = [&](ovrig_status_t (*step)(ovrig_scene_t *)) {
        const std::string was = text();
        layer->SetPermissionToEdit(false);
        const bool said = step(scene) == OVRIG_ERROR;
        const ovrig_str_t why = ovrig_scene_last_error();
        const bool named = std::string(why.data, why.size).find("/New.size") !=
                           std::string::npos;
        layer->SetPermissionToEdit(true);
        return said && named && text() == was;
    };
    Check(refused(ovrig_scene_undo), "an undo a layer refuses does nothing");
    Check(ovrig_scene_undo(scene) == OVRIG_OK &&
              ovrig_scene_undo(scene) == OVRIG_OK &&
              ovrig_scene_undo(scene) == OVRIG_NOT_FOUND &&
              ovrig_scene_redo(scene) == OVRIG_OK,
          "and is there to undo after");
    Check(refused(ovrig_scene_redo), "a redo a layer refuses does nothing");
    Check(ovrig_scene_redo(scene) == OVRIG_OK && text() == made &&
              ovrig_scene_redo(scene) == OVRIG_NOT_FOUND,
          "and is there to redo after");

    // What somebody else took away meanwhile is no reason to hold up the
    // steps before: there is nothing of it to undo. To redo there is.
    layer->ImportFromString(
        "#usda 1.0\n"
        "def Cube \"New\"\n{\n    int[] many = [1, 2, 3]\n}\n");
    const auto set = [&]() {
        const uint32_t last = 2;
        const double to = 9;
        ovrig_scene_begin_edit(scene, Str("One"), &edit);
        ovrig_edit_set_elements(edit, Id(scene, "/New.many"),
                                std::numeric_limits<double>::quiet_NaN(), &last,
                                1, &to, 1);
        return ovrig_edit_commit(edit) == OVRIG_OK;
    };
    Check(set() && set(), "elements are written");
    layer->ImportFromString("#usda 1.0\n"
                            "def Cube \"New\"\n{\n    int[] many = [1]\n}\n");
    const std::string shorter = text();
    Check(ovrig_scene_undo(scene) == OVRIG_OK && text() == shorter &&
              ovrig_scene_undo(scene) == OVRIG_OK && text() == shorter,
          "an undo with nothing left to undo lets the ones before it be");
    Check(ovrig_scene_redo(scene) == OVRIG_ERROR && text() == shorter,
          "a redo that has nothing to go on says so");

    // A layer that the stage is without goes on being undone and redone.
    layer->ImportFromString(
        "#usda 1.0\n"
        "def Cube \"New\"\n{\n    int[] many = [1, 2, 3]\n}\n");
    const std::string whole = text();
    Check(set(), "an element is written again");
    const std::string written = text();
    ovrig_scene_set_edit_target(scene, 0);
    const std::vector<std::string> paths = root->GetSubLayerPaths();
    root->SetSubLayerPaths({});
    Check(ovrig_scene_undo(scene) == OVRIG_OK, "a step in it is undone");
    root->SetSubLayerPaths(paths);
    Check(text() == whole, "there");
    root->SetSubLayerPaths({});
    Check(ovrig_scene_redo(scene) == OVRIG_OK, "and redone");
    root->SetSubLayerPaths(paths);
    Check(text() == written, "there too");
    ovrig_scene_close(scene);
}

} // namespace

int
main(int argc, char **argv)
{
    namespace fs = std::filesystem;
    if (argc < 2) {
        std::fprintf(stderr, "usage: testOvrigSubsets <scratch directory>\n");
        return 2;
    }
    const fs::path scratch = fs::u8path(argv[1]);
    fs::create_directories(scratch);
    const std::string file = (scratch / "strip.usda").generic_u8string();
    std::ofstream(fs::u8path(file), std::ios::binary) << kStrip;
    CheckRefused(scratch.generic_u8string());

    // What the scene library authors, OpenUSD reads.
    {
        ovrig_scene_t *scene = Open(file);
        if (!scene) {
            Check(false, "the strip opens");
            return 1;
        }
        const ovrig_path_id_t mesh = Id(scene, "/Strip");
        // The two cross edges, one given the higher point first.
        Check(Edit(scene, mesh, "rungs", OVRIG_SUBSET_CREATE, "edge",
                   {5, 1, 2, 6}) == OVRIG_OK &&
                  Edit(scene, mesh, "rungs", OVRIG_SUBSET_SET_FAMILY,
                       "creases") == OVRIG_OK &&
                  Edit(scene, mesh, "creases", OVRIG_SUBSET_SET_FAMILY_TYPE,
                       "nonOverlapping") == OVRIG_OK &&
                  Edit(scene, mesh, "ends", OVRIG_SUBSET_CREATE, "face",
                       {2, 0}) == OVRIG_OK &&
                  Edit(scene, mesh, "corners", OVRIG_SUBSET_CREATE, "point",
                       {7, 0}) == OVRIG_OK,
              "subsets of edges, faces and points are authored");
        uint32_t layers = 0;
        ovrig_file_layer_t root{};
        ovrig_scene_file_layers(scene, &root, 1, &layers);
        const std::string path(root.path.data, root.path.size);
        const ovrig_str_t view = Str(path);
        Check(ovrig_scene_save_layers(scene, &view, 1) == OVRIG_OK,
              "and saved");
        ovrig_scene_close(scene);
    }
    {
        const UsdStageRefPtr stage = UsdStage::Open(file);
        const UsdGeomMesh mesh(stage ? stage->GetPrimAtPath(SdfPath("/Strip"))
                                     : UsdPrim());
        if (!mesh) {
            Check(false, "OpenUSD opens what was saved");
            return 1;
        }
        const UsdGeomImageable geom(mesh.GetPrim());
        const TfToken creases("creases");
        Check(UsdGeomSubset::GetAllGeomSubsets(geom).size() == 3,
              "OpenUSD finds three subsets on the mesh");
        const std::vector<UsdGeomSubset> edges =
            UsdGeomSubset::GetGeomSubsets(geom, UsdGeomTokens->edge, creases);
        VtIntArray indices;
        TfToken type;
        Check(edges.size() == 1 &&
                  edges[0].GetPrim().GetName() == TfToken("rungs") &&
                  edges[0].GetElementTypeAttr().Get(&type) &&
                  type == UsdGeomTokens->edge &&
                  edges[0].GetIndicesAttr().Get(&indices) &&
                  indices == VtIntArray({1, 5, 2, 6}),
              "the edge subset is of element type edge, each edge a pair of "
              "points with the lower first");
        std::string reason;
        Check(UsdGeomSubset::GetFamilyType(geom, creases) ==
                      UsdGeomTokens->nonOverlapping &&
                  UsdGeomSubset::ValidateFamily(geom, UsdGeomTokens->edge,
                                                creases, &reason),
              "OpenUSD finds the family valid");
        // The strip has ten edges; the family names two of them.
        const VtIntArray unassigned = UsdGeomSubset::GetUnassignedIndices(
            geom, UsdGeomTokens->edge, creases);
        bool named = false;
        for (size_t i = 0; i + 1 < unassigned.size(); i += 2) {
            named = named || (unassigned[i] == 1 && unassigned[i + 1] == 5) ||
                    (unassigned[i] == 2 && unassigned[i + 1] == 6);
        }
        Check(unassigned.size() == 16 && !named,
              "and counts the mesh's other eight edges as unassigned, so it "
              "reads the pairs as the edges they are");
        const std::vector<UsdGeomSubset> faces =
            UsdGeomSubset::GetGeomSubsets(geom, UsdGeomTokens->face);
        const std::vector<UsdGeomSubset> points =
            UsdGeomSubset::GetGeomSubsets(geom, UsdGeomTokens->point);
        VtIntArray faceIndices, pointIndices;
        Check(faces.size() == 1 &&
                  faces[0].GetIndicesAttr().Get(&faceIndices) &&
                  faceIndices == VtIntArray({0, 2}) && points.size() == 1 &&
                  points[0].GetIndicesAttr().Get(&pointIndices) &&
                  pointIndices == VtIntArray({0, 7}),
              "the face and point subsets read as authored");

        // What OpenUSD authors, the scene library reads.
        UsdGeomSubset::CreateGeomSubset(geom, TfToken("rails"),
                                        UsdGeomTokens->edge,
                                        VtIntArray({0, 1, 6, 7}), creases);
        stage->GetRootLayer()->Save();
    }
    {
        ovrig_scene_t *scene = Open(file);
        if (!scene) {
            Check(false, "the strip opens again");
            return 1;
        }
        const ovrig_path_id_t mesh = Id(scene, "/Strip");
        uint32_t n = 0;
        ovrig_subset_t subsets[8];
        ovrig_scene_subsets(scene, mesh, subsets, 8, &n);
        bool found = false;
        ovrig_path_id_t rails = OVRIG_INVALID_PATH_ID;
        for (uint32_t i = 0; i < n && i < 8; ++i) {
            const std::string name(subsets[i].name.data, subsets[i].name.size);
            if (name == "rails") {
                found = subsets[i].element == OVRIG_SUBSET_EDGE &&
                        subsets[i].index_count == 4 &&
                        std::string(subsets[i].family.data,
                                    subsets[i].family.size) == "creases" &&
                        subsets[i].problem.size == 0;
                rails = subsets[i].prim;
            }
        }
        int32_t indices[4] = {-1, -1, -1, -1};
        uint32_t count = 0;
        Check(n == 4 && found &&
                  ovrig_scene_subset_indices(scene, rails, indices, 4,
                                             &count) == OVRIG_OK &&
                  count == 4 && indices[0] == 0 && indices[1] == 1 &&
                  indices[2] == 6 && indices[3] == 7,
              "an edge subset OpenUSD authored is listed as edges, valid in "
              "its family");
        ovrig_scene_close(scene);
    }
    if (gFailures) {
        std::fprintf(stderr, "%d failure(s)\n", gFailures);
        return 1;
    }
    std::printf("testOvrigSubsets: ok\n");
    return 0;
}
