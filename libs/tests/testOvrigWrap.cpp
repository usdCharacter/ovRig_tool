// A wrap binds one mesh to ride another's surface (ovrig_edit_wrap). What it
// authors is a surface binding mover OpenUSD reads; the bound mesh stays
// where it rests, follows its driver as a rig moves the driver, binds each
// of its pieces to the driver's nearest piece when asked, and goes away
// again with an undo.
#include "ovrig/scene.h"

#include "pxr/base/gf/vec3f.h"
#include "pxr/base/tf/token.h"
#include "pxr/base/vt/array.h"
#include "pxr/base/vt/value.h"
#include "pxr/usd/sdf/path.h"
#include "pxr/usd/usd/attribute.h"
#include "pxr/usd/usd/prim.h"
#include "pxr/usd/usd/relationship.h"
#include "pxr/usd/usd/stage.h"

#include <cmath>
#include <cstdio>
#include <cstring>
#include <filesystem>
#include <fstream>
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
        const ovrig_str_t why = ovrig_scene_last_error();
        if (why.size) {
            std::fprintf(stderr, "  last error: %.*s\n", int(why.size),
                         why.data);
        }
    }
}

ovrig_str_t
Str(const std::string &text)
{
    return ovrig_str_t{text.data(), text.size()};
}

// Two flat strips side by side, a gap of 0.1 between them, which a matrix
// mover carries by a control's avars: up by 1 at 10, turned 90 degrees
// about Z at 20. Over them, in a raised transform, the cords: a quad over
// each strip 0.1 above it, the first reaching past its strip's edge to a
// point that is nearer the second strip.
const char *const kStage = R"USD(#usda 1.0
(
    defaultPrim = "World"
    startTimeCode = 1
    endTimeCode = 20
)

def Xform "World"
{
    def RigExecRoot "Rig"
    {
        def RigExecControl "Driver"
        {
            double avars:rz.timeSamples = {1: 0, 10: 0, 20: 90}
            double avars:tz.timeSamples = {1: 0, 10: 1, 20: 0}
        }

        def Mesh "Strips"
        {
            int[] faceVertexCounts = [4, 4]
            int[] faceVertexIndices = [0, 1, 2, 3, 4, 5, 6, 7]
            point3f[] points = [(0, 0, 0), (1, 0, 0), (1, 1, 0), (0, 1, 0), (1.1, 0, 0), (2.1, 0, 0), (2.1, 1, 0), (1.1, 1, 0)]
        }

        def Scope "Movers"
        {
            def RigExecMatrixMover "StripsPose" (
                prepend apiSchemas = ["RigExecMoverAPI"]
            )
            {
                rel rigExec:moves = </World/Rig/Strips.points>
                rel rigExec:transform = </World/Rig/Driver>
            }
        }
    }

    def Xform "Raised"
    {
        double3 xformOp:translate = (0, 0, 0.25)
        uniform token[] xformOpOrder = ["xformOp:translate"]

        def Mesh "Cords"
        {
            int[] faceVertexCounts = [4, 4]
            int[] faceVertexIndices = [0, 1, 2, 3, 4, 5, 6, 7]
            point3f[] points = [(0.2, 0.2, -0.15), (1.08, 0.2, -0.15), (1.08, 0.8, -0.15), (0.2, 0.8, -0.15), (1.3, 0.2, -0.15), (1.9, 0.2, -0.15), (1.9, 0.8, -0.15), (1.3, 0.8, -0.15)]
        }
    }
}
)USD";

const char *const kMover = "/World/Rig/Movers/Cords_wrap";
const GfVec3f kRaised(0.0f, 0.0f, 0.25f);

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
Wrap(ovrig_scene_t *scene, bool eachPiece)
{
    ovrig_edit_t *edit = nullptr;
    ovrig_scene_begin_edit(scene, Str("Wrap Cords to Strips"), &edit);
    const ovrig_status_t queued = ovrig_edit_wrap(
        edit, Id(scene, kMover), Id(scene, "/World/Raised/Cords"),
        Id(scene, "/World/Rig/Strips"), eachPiece ? OVRIG_WRAP_EACH_PIECE : 0);
    const ovrig_status_t committed = ovrig_edit_commit(edit);
    return queued != OVRIG_OK ? queued : committed;
}

// How many movers write the cords.
uint32_t
Wraps(ovrig_scene_t *scene)
{
    const ovrig_path_id_t cords = Id(scene, "/World/Raised/Cords");
    ovrig_deformer_t deformers[16];
    uint32_t n = 0;
    ovrig_scene_deformers(scene, deformers, 16, &n);
    uint32_t found = 0;
    for (uint32_t i = 0; i < n && i < 16; ++i) {
        found += deformers[i].mesh == cords;
    }
    return found;
}

// The cords' points as the rig moves them at `time`, in their own space.
std::vector<GfVec3f>
Cords(ovrig_scene_t *scene, double time)
{
    const ovrig_path_id_t cords = Id(scene, "/World/Raised/Cords");
    ovrig_pose_packet_t packet{};
    std::vector<GfVec3f> points;
    if (ovrig_scene_pose_at(scene, time, &packet) != OVRIG_OK) {
        return points;
    }
    for (uint32_t i = 0; i < packet.points_count; ++i) {
        const ovrig_points_span_t &span = packet.points[i];
        if (span.prim != cords) {
            continue;
        }
        for (uint32_t p = 0; p < span.point_count; ++p) {
            points.emplace_back(span.points[3 * p], span.points[3 * p + 1],
                                span.points[3 * p + 2]);
        }
    }
    return points;
}

const std::vector<GfVec3f> kRest = {
    {0.2f, 0.2f, -0.15f}, {1.08f, 0.2f, -0.15f}, {1.08f, 0.8f, -0.15f},
    {0.2f, 0.8f, -0.15f}, {1.3f, 0.2f, -0.15f},  {1.9f, 0.2f, -0.15f},
    {1.9f, 0.8f, -0.15f}, {1.3f, 0.8f, -0.15f}};

bool
Near(const std::vector<GfVec3f> &a, const std::vector<GfVec3f> &b,
     const char *what)
{
    bool same = a.size() == b.size();
    for (size_t i = 0; same && i < a.size(); ++i) {
        if ((a[i] - b[i]).GetLength() > 1e-4f) {
            std::fprintf(stderr,
                         "  %s: point %zu is (%g, %g, %g), not (%g, %g, %g)\n",
                         what, i, a[i][0], a[i][1], a[i][2], b[i][0], b[i][1],
                         b[i][2]);
            same = false;
        }
    }
    if (a.size() != b.size()) {
        std::fprintf(stderr, "  %s: %zu points, not %zu\n", what, a.size(),
                     b.size());
    }
    return same;
}

// The driver's points that cord point `point` is bound to, as OpenUSD reads
// the mover's arrays from `file`.
std::vector<int>
StencilOf(const std::string &file, int point)
{
    std::vector<int> corners;
    const UsdStageRefPtr stage = UsdStage::Open(file);
    const UsdPrim mover =
        stage ? stage->GetPrimAtPath(SdfPath(kMover)) : UsdPrim();
    if (!mover) {
        return corners;
    }
    VtIntArray vertices, vertexOffsets, polygonOffsets, pointIndices;
    mover.GetAttribute(TfToken("rigExec:vertices")).Get(&vertices);
    mover.GetAttribute(TfToken("rigExec:vertexOffsets")).Get(&vertexOffsets);
    mover.GetAttribute(TfToken("rigExec:polygonOffsets")).Get(&polygonOffsets);
    mover.GetAttribute(TfToken("rigExec:pointIndices")).Get(&pointIndices);
    for (size_t v = 0; v < vertices.size(); ++v) {
        if (vertices[v] != point || v + 1 >= vertexOffsets.size()) {
            continue;
        }
        for (int s = vertexOffsets[v]; s < vertexOffsets[v + 1]; ++s) {
            if (size_t(s) + 1 >= polygonOffsets.size()) {
                break;
            }
            for (int k = polygonOffsets[s]; k < polygonOffsets[s + 1]; ++k) {
                if (size_t(k) < pointIndices.size()) {
                    corners.push_back(pointIndices[k]);
                }
            }
        }
    }
    return corners;
}

bool
Within(const std::vector<int> &corners, int lo, int hi)
{
    bool in = !corners.empty();
    for (int c : corners) {
        in = in && c >= lo && c < hi;
    }
    return in;
}

bool
Save(ovrig_scene_t *scene)
{
    uint32_t layers = 0;
    ovrig_file_layer_t root{};
    ovrig_scene_file_layers(scene, &root, 1, &layers);
    const std::string path(root.path.data, root.path.size);
    const ovrig_str_t view = Str(path);
    return ovrig_scene_save_layers(scene, &view, 1) == OVRIG_OK;
}

} // namespace

int
main(int argc, char **argv)
{
    namespace fs = std::filesystem;
    if (argc < 2) {
        std::fprintf(stderr, "usage: testOvrigWrap <scratch directory>\n");
        return 2;
    }
    const fs::path scratch = fs::u8path(argv[1]);
    fs::create_directories(scratch);
    const std::string file = (scratch / "cords.usda").generic_u8string();
    std::ofstream(fs::u8path(file), std::ios::binary) << kStage;

    // Bound point by point, each cord point takes the strip nearest it.
    {
        ovrig_scene_t *scene = Open(file);
        if (!scene) {
            Check(false, "the cords open");
            return 1;
        }
        Check(Wraps(scene) == 0, "nothing moves the cords at first");
        Check(Wrap(scene, false) == OVRIG_OK, "the cords wrap to the strips");
        Check(Wraps(scene) == 1, "a mover now writes the cords");
        Check(ovrig_scene_undo(scene) == OVRIG_OK && Wraps(scene) == 0,
              "an undo takes the wrap and its mover away");
        Check(Wrap(scene, false) == OVRIG_OK && Wraps(scene) == 1,
              "and it wraps again");
        Check(Save(scene), "and is saved");
        ovrig_scene_close(scene);
    }
    {
        const UsdStageRefPtr stage = UsdStage::Open(file);
        const UsdPrim mover =
            stage ? stage->GetPrimAtPath(SdfPath(kMover)) : UsdPrim();
        Check(mover &&
                  mover.GetTypeName() == TfToken("RigExecSurfaceBindingMover"),
              "OpenUSD reads a surface binding mover");
        SdfPathVector targets;
        VtValue phase;
        TfToken normals;
        if (mover) {
            const UsdRelationship surface =
                mover.GetRelationship(TfToken("rigExec:surface"));
            surface.GetTargets(&targets);
            if (!surface.GetMetadata(TfToken("rigExecReadPhase"), &phase)) {
                phase = VtValue();
            }
            mover.GetAttribute(TfToken("rigExec:normalMode")).Get(&normals);
        }
        Check(targets == SdfPathVector{SdfPath("/World/Rig/Strips")},
              "its surface is the strips");
        Check(phase.IsHolding<std::string>() &&
                  phase.UncheckedGet<std::string>() == "final",
              "read once the strips' own movers have run");
        Check(normals == TfToken("smooth"), "with smooth normals");
    }
    Check(Within(StencilOf(file, 1), 4, 8),
          "point by point, the cord point past its strip's edge binds to the "
          "second strip, the nearer");
    Check(Within(StencilOf(file, 0), 0, 4),
          "and the others to the strip under them");

    // Bound piece by piece, the whole first cord takes the first strip; the
    // cords rest where they were and follow the strips as they move.
    {
        ovrig_scene_t *scene = Open(file);
        if (!scene) {
            Check(false, "the wrapped cords open");
            return 1;
        }
        Check(Wrap(scene, true) == OVRIG_OK && Wraps(scene) == 1,
              "the cords bind again, piece by piece, on the same mover");
        Check(Near(Cords(scene, 1.0), kRest, "at rest"),
              "at rest the cords stay where they were");
        std::vector<GfVec3f> raised;
        for (const GfVec3f &p : kRest) {
            raised.push_back(p + GfVec3f(0, 0, 1));
        }
        Check(Near(Cords(scene, 10.0), raised, "raised"),
              "raised by the control, the cords rise with the strips");
        std::vector<GfVec3f> turned;
        for (const GfVec3f &p : kRest) {
            // Turned in world space, about the rig's Z.
            const GfVec3f world = p + kRaised;
            turned.push_back(GfVec3f(-world[1], world[0], world[2]) - kRaised);
        }
        Check(Near(Cords(scene, 20.0), turned, "turned"),
              "turned by the control, the cords turn with the strips");
        Check(Save(scene), "the piece by piece binding is saved");
        ovrig_scene_close(scene);
    }
    Check(Within(StencilOf(file, 1), 0, 4),
          "piece by piece, every point of the first cord binds to the first "
          "strip");
    Check(Within(StencilOf(file, 5), 4, 8),
          "and the second cord to the second strip");

    // What cannot be wrapped is refused, and nothing is left behind.
    {
        ovrig_scene_t *scene = Open(file);
        if (!scene) {
            Check(false, "the cords open a third time");
            return 1;
        }
        ovrig_edit_t *edit = nullptr;
        ovrig_scene_begin_edit(scene, Str("Wrap to itself"), &edit);
        const ovrig_path_id_t cords = Id(scene, "/World/Raised/Cords");
        ovrig_edit_wrap(edit, Id(scene, kMover), cords, cords, 0);
        Check(ovrig_edit_commit(edit) != OVRIG_OK,
              "a mesh does not wrap to itself");
        ovrig_scene_begin_edit(scene, Str("Wrap to a control"), &edit);
        ovrig_edit_wrap(edit, Id(scene, kMover), cords,
                        Id(scene, "/World/Rig/Driver"), 0);
        Check(ovrig_edit_commit(edit) != OVRIG_OK,
              "nor to a prim that is no mesh");
        Check(Wraps(scene) == 1, "and the wrap it has stays");
        ovrig_scene_close(scene);
    }

    if (gFailures) {
        std::fprintf(stderr, "%d failure(s)\n", gFailures);
        return 1;
    }
    std::printf("testOvrigWrap: ok\n");
    return 0;
}
