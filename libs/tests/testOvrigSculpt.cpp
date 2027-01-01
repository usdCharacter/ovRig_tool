// The sculpt object: strokes on a mesh's points, a painted weight layer and
// a skin influence, through ovrig/scene.h alone. A stroke reads and writes
// no stage, outlives the scene it was opened from, and lands as one step.
// With a second argument, the points along a side of a bigger sheet, it
// says what each part of a stroke costs there.
#include "ovrig/scene.h"

#include <algorithm>
#include <atomic>
#include <chrono>
#include <cmath>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <deque>
#include <filesystem>
#include <fstream>
#include <functional>
#include <limits>
#include <random>
#include <sstream>
#include <string>
#include <thread>
#include <vector>

namespace {

int gFailures = 0;

void
Check(bool ok, const char *what)
{
    if (!ok) {
        ++gFailures;
        const ovrig_str_t said = ovrig_scene_last_error();
        std::fprintf(stderr, "FAILED: %s (last error: %.*s)\n", what,
                     int(said.size), said.data);
    }
}

ovrig_str_t
Str(const std::string &text)
{
    return ovrig_str_t{text.data(), text.size()};
}

const double kNan = std::numeric_limits<double>::quiet_NaN();

// A sheet of n by n points a unit apart over the floor, twice: /Plain as it
// is, and one a skin turns a quarter about z, so that what is +x at rest is
// +y in the pose.
std::string
SheetRig(int n)
{
    std::ostringstream points, counts, indices, joints, weights;
    for (int z = 0; z < n; ++z) {
        for (int x = 0; x < n; ++x) {
            points << "(" << x << ",0," << z << "),";
            joints << "0,1,";
            weights << "1,0,";
        }
    }
    for (int z = 0; z + 1 < n; ++z) {
        for (int x = 0; x + 1 < n; ++x) {
            const int a = z * n + x;
            counts << "4,";
            indices << a << "," << a + n << "," << a + n + 1 << "," << a + 1
                    << ",";
        }
    }
    const std::string mesh =
        "    int[] faceVertexCounts = [" + counts.str() +
        "]\n    int[] faceVertexIndices = [" + indices.str() +
        "]\n    point3f[] points = [" + points.str() +
        "]\n    uniform token subdivisionScheme = \"none\"\n}\n";
    const char *const one =
        "((1,0,0,0),(0,1,0,0),(0,0,1,0),(0,0,0,1))";
    std::ostringstream out;
    out << "#usda 1.0\n(\n    upAxis = \"Y\"\n)\n"
        << "def Mesh \"Plain\"\n{\n"
        << "    double3 xformOp:translate = (0, 10, 0)\n"
        << "    float3 xformOp:scale = (2, 2, 2)\n"
        << "    uniform token[] xformOpOrder = [\"xformOp:translate\", "
           "\"xformOp:scale\"]\n"
        << mesh << "def Xform \"Asset\"\n{\ndef RigExecRoot \"Rig\"\n{\n"
        << "uniform token rigExec:partition = \"Asset\"\n"
        << "def RigExecControl \"Turn\" (prepend apiSchemas = "
           "[\"RigExecControlAPI\"])\n{\n    double avars:rz = 90\n"
        << "    matrix4d rest:space = " << one << "\n"
        << "    def RigExecControl \"Two\" (prepend apiSchemas = "
           "[\"RigExecControlAPI\"])\n    {\n        matrix4d rest:space = "
        << one << "\n    }\n}\n"
        << "def RigExecFkChain \"Chain\"\n{\n"
        << "    rel rigExec:controls = [</Asset/Rig/Turn>, "
           "</Asset/Rig/Turn/Two>]\n"
        << "    uniform token rigExec:controlSpace = \"parentRelative\"\n"
        << "    rel rigExec:joints = [</Asset/Rig/Root>, "
           "</Asset/Rig/Root/Mid>]\n}\n"
        << "def RigExecJoint \"Root\"\n{\n    matrix4d rest:space = " << one
        << "\n    def RigExecJoint \"Mid\"\n    {\n"
        << "        matrix4d rest:space = " << one
        << "\n    }\n    def RigExecJoint \"Tip\"\n    {\n"
        << "        matrix4d rest:space = " << one
        // Across x from each other, about the middle of the sheet.
        << "\n    }\n    def RigExecJoint \"Side_l\"\n    {\n"
        << "        matrix4d rest:space = ( (1, 0, 0, 0), (0, 1, 0, 0), "
           "(0, 0, 1, 0), (5, 0, 10, 1) )\n    }\n"
        << "    def RigExecJoint \"Side_r\"\n    {\n"
        << "        matrix4d rest:space = ( (1, 0, 0, 0), (0, 1, 0, 0), "
           "(0, 0, 1, 0), (15, 0, 10, 1) )\n    }\n}\n"
        << "def RigExecSkinMover \"Skin\" (prepend apiSchemas = "
           "[\"RigExecMoverAPI\"])\n{\n"
        << "    uniform int rigExec:elementSize = 2\n"
        << "    rel rigExec:influences = [</Asset/Rig/Root>, "
           "</Asset/Rig/Root/Mid>, </Asset/Rig/Root/Tip>, </Asset/Rig/Root/Side_l>, "
           "</Asset/Rig/Root/Side_r>] (\n        rigExecReadPhase = "
           "\"final\"\n    )\n"
        << "    int[] rigExec:jointIndices = [" << joints.str() << "]\n"
        << "    float[] rigExec:jointWeights = [" << weights.str() << "]\n"
        << "    rel rigExec:moves = </Asset/Sheet.points>\n"
        << "    uniform token rigExec:skinningMethod = \"classicLinear\"\n"
        << "}\n}\n" // the rig
        << "def Mesh \"Sheet\"\n{\n" << mesh << "}\n";
    return out.str();
}

// A strip along x that a joint at x = 3 bends a quarter about z, so that its
// far half stands along y. The bend drives the shape Bend, which is empty;
// the shape Bump has one point and is half on.
std::string
ShapeRig(int along, int across)
{
    std::ostringstream points, counts, indices, joints, weights;
    for (int i = 0; i < along; ++i) {
        for (int k = 0; k < across; ++k) {
            const double x = 6.0 * i / (along - 1);
            const double w = std::min(1.0, std::max(0.0, x - 2.5));
            points << "(" << x << ",0," << 2.0 * k / (across - 1) << "),";
            joints << "0,1,";
            weights << 1.0 - w << "," << w << ",";
        }
    }
    for (int i = 0; i + 1 < along; ++i) {
        for (int k = 0; k + 1 < across; ++k) {
            const int a = i * across + k;
            counts << "4,";
            indices << a << "," << a + 1 << "," << a + across + 1 << ","
                    << a + across << ",";
        }
    }
    const auto at = [](int x) {
        return "((1,0,0,0),(0,1,0,0),(0,0,1,0),(" + std::to_string(x) +
               ",0,0,1))";
    };
    const std::string mover = "/Asset/Rig/Shapes", mesh = "/Asset/Strip";
    std::ostringstream out;
    const auto shape = [&](const char *name, const char *weight,
                           const char *offsets, const char *of) {
        const std::string sample = mover + "/" + name + "/Full";
        out << "def RigExecBlendInput \"" << name << "\"\n{\n    " << weight
            << "\n    rel rigExec:samples = <" << sample << ">\n"
            << "    def RigExecBlendSample \"Full\"\n    {\n"
            << "        float rigExec:activation = 1\n"
            << "        rel rigExec:blendShape = <" << sample << "/Shape>\n"
            << "        def BlendShape \"Shape\"\n        {\n"
            << "            uniform vector3f[] offsets = [" << offsets
            << "]\n            uniform int[] pointIndices = [" << of
            << "]\n        }\n    }\n}\n";
    };
    out << "#usda 1.0\n(\n    upAxis = \"Y\"\n)\n"
        << "def Xform \"Asset\"\n{\ndef RigExecRoot \"Rig\"\n{\n"
        << "def RigExecControl \"Upper\" (prepend apiSchemas = "
           "[\"RigExecControlAPI\"])\n{\n    matrix4d rest:space = "
        << at(0)
        << "\n}\ndef RigExecControl \"Elbow\" (prepend apiSchemas = "
           "[\"RigExecControlAPI\"])\n{\n    double avars:rz = 90\n"
        << "    matrix4d rest:space = " << at(3) << "\n}\n"
        << "def RigExecJoint \"Arm\"\n{\n    matrix4d rest:space = " << at(0)
        << "\n    def RigExecJoint \"Fore\"\n    {\n"
        << "        matrix4d rest:space = " << at(3) << "\n    }\n}\n"
        << "def RigExecFkChain \"Chain\"\n{\n"
        << "    rel rigExec:controls = [</Asset/Rig/Upper>, "
           "</Asset/Rig/Elbow>]\n    rel rigExec:joints = [</Asset/Rig/Arm>, "
           "</Asset/Rig/Arm/Fore>]\n}\n"
        << "def RigExecSkinMover \"Skin\" (prepend apiSchemas = "
           "[\"RigExecMoverAPI\"])\n{\n"
        << "    uniform int rigExec:elementSize = 2\n"
        << "    rel rigExec:influences = [</Asset/Rig/Arm>, "
           "</Asset/Rig/Arm/Fore>] (\n        rigExecReadPhase = "
           "\"final\"\n    )\n"
        << "    int[] rigExec:jointIndices = [" << joints.str() << "]\n"
        << "    float[] rigExec:jointWeights = [" << weights.str() << "]\n"
        << "    rel rigExec:moves = <" << mesh << ".points>\n}\n"
        << "def RigExecBlendShapeMover \"Shapes\" (prepend apiSchemas = "
           "[\"RigExecMoverAPI\"])\n{\n"
        << "    rel rigExec:blendInputs = [<" << mover << "/Bend>, <" << mover
        << "/Bump>]\n    rel rigExec:moves = <" << mesh << ".points>\n";
    shape("Bend",
          "float inputs:weight = 0\n    float inputs:weight.connect = "
          "</Asset/Rig/Poses/Bent.outputs:weight>",
          "", "");
    shape("Bump", "float inputs:weight = 0.5", "(0, 0.5, 0)", "0");
    const auto pose = [&](const char *name, const char *rotation,
                          const char *reached) {
        out << "    def RigExecPose \"" << name << "\"\n    {\n"
            << "        float outputs:weight = 0\n"
            << "        uniform token rigExec:poseType = \"whole\"\n"
            << "        quatf rigExec:rotation = " << rotation << "\n"
            << "        float rigExec:rotationRadius = 2\n"
            << "        float rigExec:translationRadius = 0\n" << reached
            << "    }\n";
    };
    out << "}\ndef RigExecPoseInterpolator \"Poses\"\n{\n"
        << "    rel rigExec:driver = </Asset/Rig/Arm/Fore>\n";
    pose("Neutral", "(1, 0, 0, 0)", "");
    // Recorded short of where it stands, as on a rig changed since.
    pose("Bent", "(0.7071068, 0, 0, 0.7071068)",
         "        rel rigExec:poseControls = </Asset/Rig/Elbow.avars:rz>\n"
         "        double[] rigExec:poseControlValues = [70]\n");
    out << "}\n}\n" // the interpolator and the rig
        << "def Mesh \"Strip\"\n{\n    int[] faceVertexCounts = ["
        << counts.str() << "]\n    int[] faceVertexIndices = ["
        << indices.str() << "]\n    point3f[] points = [" << points.str()
        << "]\n    uniform token subdivisionScheme = \"none\"\n}\n}\n";
    return out.str();
}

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

ovrig_sculpt_desc_t
Target(ovrig_sculpt_target_t target, ovrig_path_id_t prim,
       ovrig_path_id_t node = OVRIG_INVALID_PATH_ID, uint32_t index = 0)
{
    // They stay: a target only names them.
    static std::deque<ovrig_path_id_t> nodes;
    static std::deque<uint32_t> indices;
    nodes.push_back(node);
    indices.push_back(index);
    return {OVRIG_ABI_VERSION, target,          prim, node,
            &nodes.back(),     &indices.back(), 1,    kNan};
}

// Several samples of a mesh, or several influences of a skin.
ovrig_sculpt_desc_t
Several(ovrig_path_id_t mesh, const std::vector<ovrig_path_id_t> &samples)
{
    return {OVRIG_ABI_VERSION, OVRIG_SCULPT_SHAPE, mesh,
            OVRIG_INVALID_PATH_ID, samples.data(), nullptr,
            uint32_t(samples.size()), kNan};
}

ovrig_sculpt_desc_t
Several(ovrig_path_id_t skin, const std::vector<uint32_t> &influences)
{
    return {OVRIG_ABI_VERSION, OVRIG_SCULPT_INFLUENCE, skin,
            OVRIG_INVALID_PATH_ID, nullptr, influences.data(),
            uint32_t(influences.size()), kNan};
}

ovrig_status_t
Aim(ovrig_sculpt_t *sculpt, uint32_t influence)
{
    return ovrig_sculpt_aim(sculpt, &influence, 1);
}

ovrig_brush_t
Brush(ovrig_brush_kind_t kind, float radius)
{
    ovrig_brush_t brush;
    std::memset(&brush, 0, sizeof(brush));
    brush.kind = kind;
    brush.distance = OVRIG_BRUSH_SURFACE;
    brush.radius = radius;
    brush.strength = 1.0f;
    brush.spacing = 0.25f;
    brush.iterations = 1;
    brush.value = 0.5f;
    brush.end_value = 0.5f;
    brush.normalise = true;
    return brush;
}

ovrig_brush_sample_t
At(double x, double y, double z)
{
    ovrig_brush_sample_t sample;
    std::memset(&sample, 0, sizeof(sample));
    sample.position[0] = x;
    sample.position[1] = y;
    sample.position[2] = z;
    sample.pressure = 1.0f;
    return sample;
}

// How a shape stands in the pose, as a worker finds it.
void
FindStanding(ovrig_sculpt_t *sculpt)
{
    ovrig_standing_t *standing = nullptr;
    if (ovrig_sculpt_standing(sculpt, &standing) == OVRIG_OK) {
        ovrig_standing_find(standing);
        ovrig_standing_close(standing);
    }
}

// Has a mesh's shapes ready on a thread of its own. False with nothing to do.
bool
ReadyAhead(ovrig_scene_t *scene, ovrig_path_id_t mesh)
{
    ovrig_standing_t *standing = nullptr;
    if (ovrig_scene_shapes_ahead(scene, mesh, &standing) != OVRIG_OK ||
        !standing) {
        return false;
    }
    std::thread([standing] {
        ovrig_standing_find(standing);
        ovrig_standing_close(standing);
    }).join();
    return true;
}

// The same for what opening the mesh takes.
bool
OpenAhead(ovrig_scene_t *scene, ovrig_path_id_t mesh)
{
    ovrig_standing_t *standing = nullptr;
    if (ovrig_scene_sculpt_ahead(scene, mesh, &standing) != OVRIG_OK ||
        !standing) {
        return false;
    }
    std::thread([standing] {
        ovrig_standing_find(standing);
        ovrig_standing_close(standing);
    }).join();
    return true;
}

// Lets go of what that made. False with nothing to let go of.
bool
DoneWithShapes(ovrig_scene_t *scene)
{
    ovrig_standing_t *standing = nullptr;
    if (ovrig_scene_shapes_done(scene, &standing) != OVRIG_OK || !standing) {
        return false;
    }
    ovrig_standing_find(standing);
    ovrig_standing_close(standing);
    return true;
}

// An object that is ready, prepared on a thread of its own.
ovrig_sculpt_t *
Ready(ovrig_scene_t *scene, const ovrig_sculpt_desc_t &desc)
{
    ovrig_sculpt_t *sculpt = nullptr;
    if (ovrig_scene_sculpt_open(scene, &desc, &sculpt) != OVRIG_OK) {
        return nullptr;
    }
    std::thread([sculpt] {
        ovrig_sculpt_prepare(sculpt);
        FindStanding(sculpt);
    }).join();
    return sculpt;
}

std::vector<float>
Points(ovrig_scene_t *scene, const std::string &mesh)
{
    uint32_t n = 0;
    const ovrig_path_id_t id = Id(scene, mesh + ".points");
    ovrig_scene_value_triples(scene, id, nullptr, 0, &n);
    std::vector<float> out(size_t(n) * 3);
    ovrig_scene_value_triples(scene, id, out.data(), n, &n);
    return out;
}

std::vector<float>
Influence(ovrig_scene_t *scene, ovrig_path_id_t mover, uint32_t influence)
{
    uint32_t n = 0;
    ovrig_scene_skin_weights(scene, mover, influence, nullptr, 0, &n);
    std::vector<float> out(n);
    ovrig_scene_skin_weights(scene, mover, influence, out.data(), n, &n);
    return out;
}

ovrig_status_t
Land(ovrig_scene_t *scene, const ovrig_stroke_t &stroke)
{
    ovrig_edit_t *edit = nullptr;
    ovrig_scene_begin_edit(scene, Str("Stroke"), &edit);
    if (const ovrig_status_t s = ovrig_edit_sculpt(edit, &stroke)) {
        ovrig_edit_cancel(edit);
        return s;
    }
    return ovrig_edit_commit(edit);
}

// A stroke through some samples; what it leaves is borrowed as ever.
ovrig_stroke_t
Stroke(ovrig_sculpt_t *sculpt, const ovrig_brush_t &brush,
       const std::vector<ovrig_brush_sample_t> &samples)
{
    ovrig_sculpt_change_t change;
    ovrig_stroke_t stroke;
    std::memset(&stroke, 0, sizeof(stroke));
    Check(ovrig_sculpt_begin(sculpt, &brush) == OVRIG_OK &&
              ovrig_sculpt_dab(sculpt, samples.data(),
                               uint32_t(samples.size()), &change) == OVRIG_OK &&
              ovrig_sculpt_end(sculpt, &stroke, &change) == OVRIG_OK,
          "a stroke begins, lands its dabs and ends");
    return stroke;
}

std::vector<float>
Values(ovrig_sculpt_t *sculpt)
{
    const float *values = nullptr;
    uint32_t n = 0;
    ovrig_sculpt_values(sculpt, &values, &n);
    return {values, values + n};
}

ovrig_sculpt_result_t
Result(ovrig_scene_t *scene)
{
    ovrig_sculpt_result_t result;
    std::memset(&result, 0, sizeof(result));
    ovrig_scene_sculpt_result(scene, &result);
    return result;
}

bool
Near(double a, double b, double by = 1e-4)
{
    return std::abs(a - b) <= by;
}

void
CheckOpening(ovrig_scene_t *scene)
{
    const ovrig_path_id_t plain = Id(scene, "/Plain");
    ovrig_sculpt_t *sculpt = nullptr;
    ovrig_sculpt_desc_t desc = Target(OVRIG_SCULPT_SHAPE, plain, plain);
    Check(ovrig_scene_sculpt_open(scene, &desc, &sculpt) == OVRIG_NOT_FOUND &&
              !sculpt && ovrig_scene_last_error().size > 0,
          "a prim that is no blend shape's sample is refused");
    desc = Target(OVRIG_SCULPT_POINTS, Id(scene, "/Asset"));
    Check(ovrig_scene_sculpt_open(scene, &desc, &sculpt) == OVRIG_NOT_FOUND,
          "a prim that is no mesh is refused");
    desc = Target(OVRIG_SCULPT_INFLUENCE, Id(scene, "/Asset/Rig/Skin"),
                  OVRIG_INVALID_PATH_ID, 9);
    Check(ovrig_scene_sculpt_open(scene, &desc, &sculpt) == OVRIG_NOT_FOUND,
          "an influence the mover has not is refused");
    desc = Target(OVRIG_SCULPT_POINTS, plain);
    desc.abi_version = 0;
    Check(ovrig_scene_sculpt_open(scene, &desc, &sculpt) == OVRIG_ABI_MISMATCH,
          "another ABI version is refused");
    desc.abi_version = OVRIG_ABI_VERSION;
    Check(ovrig_scene_sculpt_open(scene, &desc, &sculpt) == OVRIG_OK,
          "a mesh opens");
    ovrig_sculpt_state_t state = OVRIG_SCULPT_READY;
    ovrig_str_t reason;
    ovrig_sculpt_state(sculpt, &state, &reason);
    const ovrig_brush_t brush = Brush(OVRIG_BRUSH_INFLATE, 4.0f);
    Check(state == OVRIG_SCULPT_PREPARING &&
              ovrig_sculpt_begin(sculpt, &brush) == OVRIG_PENDING,
          "it takes no stroke before it is prepared");
    ovrig_sculpt_prepare(sculpt);
    ovrig_sculpt_state(sculpt, &state, &reason);
    ovrig_sculpt_info_t info;
    Check(state == OVRIG_SCULPT_READY && reason.size == 0 &&
              ovrig_sculpt_info(sculpt, &info) == OVRIG_OK &&
              info.mesh == plain && info.point_count == 441 &&
              info.face_count == 400 && info.components == 3 &&
              !info.deformed && Near(info.bounds_max[0], 40.0) &&
              Near(info.bounds_min[1], 10.0),
          "and says what it is once it is");
    const ovrig_brush_t paint = Brush(OVRIG_BRUSH_ADD, 4.0f);
    ovrig_brush_t bad = brush;
    bad.radius = std::numeric_limits<float>::quiet_NaN();
    ovrig_sculpt_change_t change;
    Check(ovrig_sculpt_begin(sculpt, &paint) == OVRIG_INVALID_ARGUMENT &&
              ovrig_sculpt_begin(sculpt, &bad) == OVRIG_INVALID_ARGUMENT &&
              ovrig_sculpt_dab(sculpt, nullptr, 0, &change) == OVRIG_NOT_FOUND,
          "a brush of weights and one of no size begin no stroke on points");
    ovrig_sculpt_close(sculpt);
}

void
CheckPoints(ovrig_scene_t *scene)
{
    ovrig_sculpt_t *sculpt =
        Ready(scene, Target(OVRIG_SCULPT_POINTS, Id(scene, "/Plain")));
    if (!sculpt) {
        Check(false, "the plain sheet is in hand");
        return;
    }
    // Scaled by two and ten up: the middle point is at (20, 10, 20).
    const uint32_t middle = 10 * 21 + 10;
    const double above[3] = {20.2, 50.0, 20.2}, down[3] = {0.0, -3.0, 0.0};
    const double away[3] = {200.0, 50.0, 20.0};
    ovrig_sculpt_hit_t hit;
    Check(ovrig_sculpt_cast(sculpt, above, down, &hit) == OVRIG_OK &&
              hit.point == middle && Near(hit.distance, 40.0) &&
              Near(hit.position[1], 10.0) && Near(hit.normal[1], 1.0) &&
              ovrig_sculpt_cast(sculpt, away, down, &hit) == OVRIG_NOT_FOUND,
          "a ray meets the sheet where it is in the world, or misses it");
    // Straight at each point, as an exact front, side or top view does. The
    // sign of a zero is no direction.
    bool straight = true;
    for (int i = 0; i < 21 * 21 * 4; ++i) {
        const int p = i / 4;
        const double over[3] = {2.0 * (p % 21), 50.0, 2.0 * (p / 21)};
        const double way[3] = {i & 1 ? -0.0 : 0.0, -1.0, i & 2 ? -0.0 : 0.0};
        straight = straight &&
                   ovrig_sculpt_cast(sculpt, over, way, &hit) == OVRIG_OK &&
                   hit.point == uint32_t(p);
    }
    Check(straight, "a ray along an axis meets every point it is aimed at");
    ovrig_sculpt_cast(sculpt, above, down, &hit);
    ovrig_sculpt_reach_t reach;
    Check(ovrig_sculpt_reach(sculpt, hit.position, hit.face, 5.0,
                             OVRIG_BRUSH_SURFACE, &reach) == OVRIG_OK &&
              reach.count > 12 && reach.count < 32 && reach.rim_count > 8,
          "a brush reaches a few points and has a line about them");
    bool on = reach.count > 0;
    for (uint32_t i = 0; i < reach.rim_count * 6; i += 3) {
        const double far =
            std::hypot(double(reach.rim[i]) - hit.position[0],
                       double(reach.rim[i + 2]) - hit.position[2]);
        on = on && far > 4.2 && far < 5.8 && Near(reach.rim[i + 1], 10.0);
    }
    Check(on, "the line is at the radius, in the world");

    const std::vector<float> before = Points(scene, "/Plain");
    ovrig_brush_t grab = Brush(OVRIG_BRUSH_GRAB, 6.0f);
    grab.distance = OVRIG_BRUSH_VOLUME;
    ovrig_stroke_t stroke =
        Stroke(sculpt, grab, {At(20, 10, 20), At(20, 12, 20), At(20, 14, 20)});
    Check(stroke.count > 20 && stroke.count < 40 &&
              std::is_sorted(stroke.indices, stroke.indices + stroke.count) &&
              Near(Values(sculpt)[middle * 3 + 1], 2.0),
          "a pull of four units is two of the mesh's");
    Check(Points(scene, "/Plain") == before, "nothing is written by a stroke");
    Check(Land(scene, stroke) == OVRIG_OK, "the stroke lands");
    const ovrig_sculpt_result_t result = Result(scene);
    Check(result.touched == stroke.count && result.skipped == 0 &&
              result.rebased == 0 && result.max_error == 0.0 &&
              result.reason.size == 0,
          "with every point where it was to be");
    Check(Points(scene, "/Plain") == Values(sculpt),
          "the stage has what the object shows");
    uint32_t changed = 9;
    Check(ovrig_scene_sculpt_sync(scene, sculpt, &changed) == OVRIG_OK &&
              changed == 0,
          "which is no news to it");

    // A second stroke, landed after something else moved a point of it.
    stroke = Stroke(sculpt, grab, {At(20, 14, 20), At(20, 16, 20)});
    ovrig_edit_t *edit = nullptr;
    ovrig_scene_begin_edit(scene, Str("Other"), &edit);
    const double lifted[3] = {10.0, 5.0, 10.0};
    ovrig_edit_set_elements(edit, Id(scene, "/Plain.points"), kNan, &middle, 1,
                            lifted, 3);
    ovrig_edit_commit(edit);
    Check(Land(scene, stroke) == OVRIG_OK && Result(scene).rebased == 1 &&
              Near(Points(scene, "/Plain")[middle * 3 + 1], 6.0),
          "what a stroke added goes on what is there by now");
    Check(ovrig_scene_sculpt_sync(scene, sculpt, &changed) == OVRIG_OK &&
              changed == (OVRIG_SCULPT_MOVED | OVRIG_SCULPT_VALUES) &&
              Near(Values(sculpt)[middle * 3 + 1], 6.0),
          "and the object takes it in");
    for (int i = 0; i < 3; ++i) {
        ovrig_scene_undo(scene);
    }
    Check(Points(scene, "/Plain") == before &&
              ovrig_scene_sculpt_sync(scene, sculpt, &changed) == OVRIG_OK &&
              Values(sculpt) == before,
          "three undos take it all back, exactly");

    // A cancelled one leaves nothing, and says what it put back.
    ovrig_sculpt_change_t change;
    ovrig_brush_t inflate = Brush(OVRIG_BRUSH_INFLATE, 6.0f);
    ovrig_brush_sample_t sample = At(20, 10, 20);
    Check(ovrig_sculpt_begin(sculpt, &inflate) == OVRIG_OK &&
              ovrig_sculpt_dab(sculpt, &sample, 1, &change) == OVRIG_OK &&
              change.count > 0 && change.values[1] > 0.0f &&
              ovrig_scene_sculpt_sync(scene, sculpt, &changed) ==
                  OVRIG_PENDING &&
              ovrig_sculpt_begin(sculpt, &inflate) == OVRIG_INVALID_ARGUMENT,
          "a stroke under way is not synced over, nor another begun");
    Check(ovrig_sculpt_cancel(sculpt, &change) == OVRIG_OK &&
              change.count > 0 && Values(sculpt) == before,
          "a cancelled stroke leaves every point where it was");

    // Numbers a pad holds, and then writes.
    const uint32_t held[2] = {3, 4};
    const double to[6] = {3, 1, 0, 4, 2, 0};
    Check(ovrig_sculpt_hold(sculpt, held, to, 2, &change) == OVRIG_OK &&
              change.count == 2 && Values(sculpt)[13] == 2.0f &&
              ovrig_sculpt_hold(sculpt, held, to, 1, &change) == OVRIG_OK &&
              change.count == 2 && Values(sculpt)[13] == 0.0f &&
              Values(sculpt)[10] == 1.0f &&
              ovrig_sculpt_hold(sculpt, nullptr, nullptr, 0, &change) ==
                  OVRIG_OK &&
              Values(sculpt) == before,
          "points are held and let go of");
    ovrig_sculpt_close(sculpt);
}

void
CheckDeformed(ovrig_scene_t *scene)
{
    ovrig_sculpt_t *sculpt =
        Ready(scene, Target(OVRIG_SCULPT_POINTS, Id(scene, "/Asset/Sheet")));
    ovrig_sculpt_info_t info;
    if (!sculpt || ovrig_sculpt_info(sculpt, &info) != OVRIG_OK) {
        Check(false, "the skinned sheet is in hand");
        return;
    }
    Check(info.deformed && Near(info.bounds_max[1], 20.0) &&
              Near(info.bounds_max[0], 0.0),
          "it is worked on as the rig has it");
    const std::vector<float> before = Points(scene, "/Asset/Sheet");
    ovrig_brush_t grab = Brush(OVRIG_BRUSH_GRAB, 3.0f);
    // Its middle is at (0, 10, 10); up in the pose is +x at rest.
    const ovrig_stroke_t stroke =
        Stroke(sculpt, grab, {At(0, 10, 10), At(0, 10.5, 10)});
    const uint32_t middle = 10 * 21 + 10;
    Check(Near(Values(sculpt)[middle * 3 + 1], 10.5) &&
              Land(scene, stroke) == OVRIG_OK,
          "a pull up in the pose lands");
    const std::vector<float> after = Points(scene, "/Asset/Sheet");
    Check(Near(after[middle * 3], 10.5, 1e-3) &&
              Near(after[middle * 3 + 1], 0.0, 1e-3),
          "as one along x at rest");
    uint32_t changed = 9;
    ovrig_scene_sculpt_sync(scene, sculpt, &changed);
    Check(Near(Values(sculpt)[middle * 3 + 1], 10.5, 1e-3) &&
              !(changed & OVRIG_SCULPT_VALUES),
          "and the rig shows it where the hand left it");
    ovrig_scene_undo(scene);
    Check(Points(scene, "/Asset/Sheet") == before, "one undo takes it back");
    ovrig_sculpt_close(sculpt);
}

void
CheckWeights(ovrig_scene_t *scene)
{
    const ovrig_path_id_t skin = Id(scene, "/Asset/Rig/Skin");
    ovrig_edit_t *edit = nullptr;
    ovrig_scene_begin_edit(scene, Str("Add"), &edit);
    ovrig_edit_weight(edit, skin, OVRIG_INVALID_PATH_ID, OVRIG_WEIGHT_ADD,
                      Str("painted"), nullptr, 0);
    ovrig_edit_commit(edit);
    ovrig_weight_node_t node;
    uint32_t n = 0;
    ovrig_scene_weight_tree(scene, skin, &node, 1, &n);
    ovrig_sculpt_t *sculpt =
        Ready(scene, Target(OVRIG_SCULPT_WEIGHTS, skin, node.prim));
    if (n != 1 || !sculpt) {
        Check(false, "a painted layer is in hand");
        return;
    }
    const uint32_t middle = 10 * 21 + 10;
    const std::vector<float> before = Values(sculpt);
    const auto authored = [&]() {
        std::vector<float> field(441);
        ovrig_scene_weight_field(scene, skin, node.prim, field.data(), 441, &n);
        return field;
    };
    ovrig_brush_t brush = Brush(OVRIG_BRUSH_SUBTRACT, 3.0f);
    // Twice over the same place: one even coat.
    ovrig_stroke_t stroke = Stroke(
        sculpt, brush, {At(0, 10, 10), At(0, 12, 10), At(0, 10, 10)});
    Check(before[middle] == 1.0f && Values(sculpt)[middle] == 0.5f &&
              authored() == before,
          "a stroke takes the brush's value once, on the object alone");
    Check(Land(scene, stroke) == OVRIG_OK && authored() == Values(sculpt) &&
              Result(scene).max_error == 0.0,
          "and lands as it was shown");
    ovrig_scene_undo(scene);
    uint32_t changed = 0;
    Check(authored() == before &&
              ovrig_scene_sculpt_sync(scene, sculpt, &changed) == OVRIG_OK &&
              changed == OVRIG_SCULPT_VALUES && Values(sculpt) == before,
          "an undo is taken in");
    ovrig_sculpt_close(sculpt);

    // An influence: its weight on the point goes up and the other's down.
    sculpt = Ready(scene, Target(OVRIG_SCULPT_INFLUENCE, skin,
                                 OVRIG_INVALID_PATH_ID, 1));
    brush.kind = OVRIG_BRUSH_ADD;
    stroke = Stroke(sculpt, brush, {At(0, 10, 10)});
    const std::vector<float> shown = Values(sculpt);
    Check(Near(shown[middle], 0.5) && Land(scene, stroke) == OVRIG_OK,
          "an influence is painted");
    const std::vector<float> mine = Influence(scene, skin, 1),
                             other = Influence(scene, skin, 0);
    bool same = mine.size() == shown.size();
    for (size_t i = 0; same && i < mine.size(); ++i) {
        same = Near(mine[i], shown[i], 1e-6) &&
               Near(mine[i] + other[i], 1.0, 1e-6);
    }
    Check(same, "it lands as shown and every row sums to one");
    ovrig_scene_undo(scene);
    Check(ovrig_scene_sculpt_sync(scene, sculpt, &changed) == OVRIG_OK &&
              changed == OVRIG_SCULPT_VALUES && Values(sculpt)[middle] == 0.0f,
          "an undo is taken in when no sync came before it");
    // Mid-stroke the whole table is there to read, as it is drawn.
    ovrig_skin_rows_t rows;
    ovrig_brush_sample_t sample = At(0, 10, 10);
    ovrig_sculpt_change_t change;
    const auto held = [&](uint32_t influence) {
        ovrig_sculpt_skin(sculpt, &rows);
        double sum = 0.0;
        for (uint32_t k = middle * rows.slots; k < (middle + 1) * rows.slots;
             ++k) {
            sum += rows.influences[k] == int32_t(influence) ? rows.weights[k]
                                                            : 0.0f;
        }
        return sum;
    };
    ovrig_sculpt_begin(sculpt, &brush);
    ovrig_sculpt_dab(sculpt, &sample, 1, &change);
    Check(Near(held(1), 0.5) && Near(held(0), 0.5) &&
              rows.point_count == 441 &&
              Aim(sculpt, 0) == OVRIG_PENDING,
          "a stroke is in the table, and the influence stays while it lasts");
    ovrig_sculpt_cancel(sculpt, &change);
    Check(held(1) == 0.0 && held(0) == 1.0, "and out of it when dropped");
    // The root's own: with no other to take what it gives up, it stays.
    Check(Aim(sculpt, 9) == OVRIG_NOT_FOUND &&
              Aim(sculpt, 0) == OVRIG_OK &&
              Values(sculpt)[middle] == 1.0f,
          "another influence is taken without the scene");
    brush.kind = OVRIG_BRUSH_SUBTRACT;
    stroke = Stroke(sculpt, brush, {At(0, 10, 10)});
    Check(stroke.count == 0 && Values(sculpt)[middle] == 1.0f &&
              stroke.reached > 0 && Land(scene, stroke) != OVRIG_OK,
          "a point's only influence keeps it whole");
    brush.normalise = false;
    stroke = Stroke(sculpt, brush, {At(0, 10, 10)});
    Check(Near(Values(sculpt)[middle], 0.5) && Near(held(0), 0.5) &&
              held(1) == 0.0 &&
              Land(scene, stroke) == OVRIG_OK &&
              Near(Influence(scene, skin, 0)[middle], 0.5, 1e-6) &&
              Influence(scene, skin, 1)[middle] == 0.0f,
          "and gives it up when rows are not kept to one");
    ovrig_scene_undo(scene);
    ovrig_scene_undo(scene); // the layer
    ovrig_sculpt_close(sculpt);
}

// Locks, and landing by whole rows, on a skin of three joints.
void
CheckRows(ovrig_scene_t *scene)
{
    const ovrig_path_id_t skin = Id(scene, "/Asset/Rig/Skin");
    const uint32_t middle = 10 * 21 + 10;
    const auto open = [&](uint32_t influence) {
        return Ready(scene, Target(OVRIG_SCULPT_INFLUENCE, skin,
                                   OVRIG_INVALID_PATH_ID, influence));
    };
    const auto at = [&](uint32_t influence) {
        return double(Influence(scene, skin, influence)[middle]);
    };
    // A half each for the first two.
    ovrig_sculpt_t *sculpt = open(1);
    ovrig_brush_t brush = Brush(OVRIG_BRUSH_ADD, 3.0f);
    Land(scene, Stroke(sculpt, brush, {At(0, 10, 10)}));
    Check(at(0) == 0.5 && at(1) == 0.5, "two joints share a point");

    // The first locked: the third takes from the second alone, and no more
    // than it has.
    const uint32_t first = 0, none = 9;
    Aim(sculpt, 2);
    brush.locked = &first;
    brush.locked_count = 1;
    brush.value = 0.9f;
    ovrig_stroke_t stroke = Stroke(sculpt, brush, {At(0, 10, 10)});
    Check(stroke.slots > 0 && stroke.lock_count == 1 &&
              Land(scene, stroke) == OVRIG_OK && at(0) == 0.5 &&
              Near(at(1), 0.0, 1e-6) && at(2) == 0.5 && Result(scene).max_error == 0.0,
          "a locked joint keeps its weight, in hand and on the stage");
    ovrig_scene_undo(scene);
    Check(at(1) == 0.5 && at(2) == 0.0, "and it is one step to undo");

    // Something else writes the row first: what the stroke added goes on
    // that, and the lock holds there too.
    uint32_t changed = 0;
    ovrig_scene_sculpt_sync(scene, sculpt, &changed);
    brush.value = 0.2f;
    stroke = Stroke(sculpt, brush, {At(0, 10, 10)});
    ovrig_edit_t *edit = nullptr;
    const float less = 0.4f;
    ovrig_scene_begin_edit(scene, Str("Other"), &edit);
    ovrig_edit_skin_weights(edit, skin, 0, &middle, &less, 1, true);
    ovrig_edit_commit(edit);
    Check(Land(scene, stroke) == OVRIG_OK && Result(scene).rebased == 1 &&
              Near(at(0), 0.4, 1e-6) && Near(at(1), 0.4, 1e-6) &&
              Near(at(2), 0.2, 1e-6),
          "it lands on what is there, around the lock");

    // Refusals: a joint there is not, and a locked one with rows left open.
    brush.locked = &none;
    Check(ovrig_sculpt_begin(sculpt, &brush) != OVRIG_OK,
          "a lock on no influence is refused");
    Aim(sculpt, 0);
    brush.locked = &first;
    brush.normalise = false;
    Check(ovrig_sculpt_begin(sculpt, &brush) != OVRIG_OK,
          "a locked joint is not painted by itself");

    // However the samples are shared out over the calls, it is one stroke.
    ovrig_scene_sculpt_sync(scene, sculpt, &changed);
    brush = Brush(OVRIG_BRUSH_SMOOTH, 3.0f);
    brush.all_influences = true;
    std::vector<ovrig_brush_sample_t> way;
    for (int i = 0; i < 12; ++i) {
        way.push_back(At(0, 6 + 0.7 * i, 10 + 0.3 * i));
    }
    std::vector<float> weights[2];
    for (size_t each : {way.size(), size_t(1)}) {
        ovrig_sculpt_change_t change;
        ovrig_sculpt_begin(sculpt, &brush);
        for (size_t i = 0; i < way.size(); i += each) {
            ovrig_sculpt_dab(sculpt, &way[i], uint32_t(each), &change);
        }
        weights[each == 1] = Values(sculpt);
        ovrig_sculpt_cancel(sculpt, &change);
    }
    Check(weights[0] == weights[1] && weights[0] != Values(sculpt),
          "samples laid together or one by one come to the same bits");

    // Every influence evened out at once, as previewed.
    ovrig_scene_sculpt_sync(scene, sculpt, &changed);
    brush = Brush(OVRIG_BRUSH_SMOOTH, 3.0f);
    brush.all_influences = true;
    stroke = Stroke(sculpt, brush, {At(0, 10, 10), At(0, 11, 10)});
    ovrig_skin_rows_t rows;
    Check(stroke.count > 0 && Land(scene, stroke) == OVRIG_OK &&
              ovrig_sculpt_skin(sculpt, &rows) == OVRIG_OK,
          "a stroke on all influences lands");
    bool same = true;
    for (uint32_t influence = 0; influence < 3; ++influence) {
        const std::vector<float> landed = Influence(scene, skin, influence);
        for (uint32_t p = 0; p < rows.point_count; ++p) {
            float shown = 0.0f;
            for (uint32_t k = p * rows.slots; k < (p + 1) * rows.slots; ++k) {
                shown += rows.influences[k] == int32_t(influence)
                             ? rows.weights[k]
                             : 0.0f;
            }
            same = same && shown == landed[p];
        }
    }
    Check(same && Result(scene).max_error == 0.0,
          "and every joint has what was shown, to the bit");
    for (int i = 0; i < 4; ++i) {
        ovrig_scene_undo(scene);
    }
    ovrig_sculpt_close(sculpt);
}

// A stroke on both sides at once: points, and joints that rest across from
// each other.
void
CheckMirror(ovrig_scene_t *scene)
{
    const ovrig_path_id_t skin = Id(scene, "/Asset/Rig/Skin");
    const uint32_t here = 10 * 21 + 5, there = 10 * 21 + 15;
    ovrig_sculpt_mirror_t mirror;
    const auto said = [] {
        const ovrig_str_t error = ovrig_scene_last_error();
        return std::string(error.data, error.size);
    };
    ovrig_sculpt_t *sculpt =
        Ready(scene, Target(OVRIG_SCULPT_POINTS, Id(scene, "/Plain")));
    Check(ovrig_sculpt_mirror(sculpt, 1, &mirror) == OVRIG_OK &&
              mirror.paired == 420 && mirror.seam == 21 &&
              mirror.unmatched == 0,
          "the sheet is the same across x");
    Check(ovrig_sculpt_mirror(sculpt, 4, &mirror) == OVRIG_INVALID_ARGUMENT,
          "there is no fourth axis");
    ovrig_sculpt_close(sculpt);

    sculpt = Ready(scene, Target(OVRIG_SCULPT_INFLUENCE, skin,
                                 OVRIG_INVALID_PATH_ID, 0));
    ovrig_brush_t brush = Brush(OVRIG_BRUSH_ADD, 3.0f);
    brush.mirror = 1;
    Check(ovrig_sculpt_mirror(sculpt, 1, &mirror) == OVRIG_UNAVAILABLE &&
              ovrig_sculpt_begin(sculpt, &brush) == OVRIG_UNAVAILABLE &&
              said().find("/Asset/Rig/Root ") != std::string::npos,
          "a joint with none across from it is not mirrored, by name");
    Aim(sculpt, 3);
    Check(ovrig_sculpt_mirror(sculpt, 1, &mirror) == OVRIG_OK &&
              mirror.influence_count == 1 && mirror.influences[0] == 4,
          "a side joint has the other");
    brush.normalise = false;
    Check(ovrig_sculpt_begin(sculpt, &brush) != OVRIG_OK,
          "which one influence alone cannot reach");
    brush.normalise = true;
    // The sheet stands turned by the rig's pose; it is painted where it is.
    const ovrig_stroke_t stroke = Stroke(sculpt, brush, {At(0, 5, 10)});
    Check(stroke.count > 0 && Land(scene, stroke) == OVRIG_OK &&
              Result(scene).max_error == 0.0,
          "a mirrored stroke lands");
    const std::vector<float> left = Influence(scene, skin, 3),
                             right = Influence(scene, skin, 4);
    bool same = left[here] == 0.5f && right[there] == 0.5f &&
                left[there] == 0.0f && right[here] == 0.0f;
    for (uint32_t z = 0; z < 21; ++z) {
        for (uint32_t x = 0; x < 21; ++x) {
            same = same && left[z * 21 + x] == right[z * 21 + 20 - x];
        }
    }
    Check(same, "each side has its own joint, point for point");
    ovrig_scene_undo(scene);
    Check(Influence(scene, skin, 4)[there] == 0.0f, "in one step");

    // Who is across from whom goes by where the joints rest now, which an
    // edit of one, or of what both hang from, can change under the hand.
    const auto paired = [&] {
        uint32_t changed = 0;
        return ovrig_scene_sculpt_sync(scene, sculpt, &changed) == OVRIG_OK &&
               ovrig_sculpt_mirror(sculpt, 1, &mirror) == OVRIG_OK;
    };
    Check(paired(), "the side joint still has the other");
    for (const char *const joint :
         {"/Asset/Rig/Root/Side_l", "/Asset/Rig/Root"}) {
        ovrig_edit_t *edit = nullptr;
        const double along = 3.0;
        ovrig_scene_begin_edit(scene, Str("Rest"), &edit);
        ovrig_edit_set_doubles(edit, Id(scene, std::string(joint) + ".rest:tx"),
                               kNan, &along, 1);
        Check(ovrig_edit_commit(edit) == OVRIG_OK && !paired(),
              "a joint that rests elsewhere is not across from it");
        ovrig_sculpt_t *anew =
            Ready(scene, Target(OVRIG_SCULPT_INFLUENCE, skin,
                                OVRIG_INVALID_PATH_ID, 3));
        Check(ovrig_sculpt_mirror(anew, 1, &mirror) == OVRIG_UNAVAILABLE,
              "nor for a skin taken after the edit");
        ovrig_sculpt_close(anew);
        ovrig_scene_undo(scene);
        Check(paired(), "until it is put back");
    }
    ovrig_sculpt_close(sculpt);
}

ovrig_skin_result_t
EditSkin(ovrig_scene_t *scene, const ovrig_skin_edit_t &what)
{
    ovrig_edit_t *edit = nullptr;
    ovrig_scene_begin_edit(scene, Str("Skin"), &edit);
    Check(ovrig_edit_skin(edit, &what) == OVRIG_OK, "a skin edit is queued");
    const ovrig_status_t landed = ovrig_edit_commit(edit);
    ovrig_skin_result_t result;
    std::memset(&result, 0, sizeof(result));
    Check(ovrig_scene_skin_result(scene, &result) == OVRIG_OK &&
              (landed == OVRIG_OK) == (result.reason.size == 0),
          "it says what came of it");
    return result;
}

// Several influences in hand, and edits of what they have.
void
CheckGroup(ovrig_scene_t *scene)
{
    const ovrig_path_id_t skin = Id(scene, "/Asset/Rig/Skin");
    const uint32_t middle = 10 * 21 + 10;
    const auto at = [&](uint32_t influence, uint32_t point) {
        return double(Influence(scene, skin, influence)[point]);
    };
    const auto all = [&]() {
        std::vector<std::vector<float>> weights;
        for (uint32_t i = 0; i < 5; ++i) {
            weights.push_back(Influence(scene, skin, i));
        }
        return weights;
    };
    const auto before = all();
    const std::vector<uint32_t> pair = {1, 2};
    ovrig_sculpt_t *sculpt = Ready(scene, Several(skin, pair));
    ovrig_brush_t brush = Brush(OVRIG_BRUSH_ADD, 3.0f);
    ovrig_stroke_t stroke = Stroke(sculpt, brush, {At(0, 10, 10)});
    const std::vector<float> shown = Values(sculpt);
    Check(stroke.target.count == 2 && Near(shown[middle], 0.5) &&
              Land(scene, stroke) == OVRIG_OK &&
              Near(at(1, middle), 0.25) && Near(at(2, middle), 0.25) &&
              Near(at(0, middle), 0.5) && Result(scene).max_error == 0.0,
          "two joints that had nothing share a stroke evenly");
    bool same = true;
    const std::vector<float> one = Influence(scene, skin, 1),
                             two = Influence(scene, skin, 2);
    for (size_t p = 0; p < shown.size(); ++p) {
        same = same && Near(one[p] + two[p], shown[p], 1e-6);
    }
    Check(same, "and show what they have together");
    brush.normalise = false;
    Check(ovrig_sculpt_begin(sculpt, &brush) != OVRIG_OK,
          "which needs whole rows");
    brush.normalise = true;

    const ovrig_skin_share_t *shares = nullptr;
    uint32_t n = 0;
    Check(ovrig_sculpt_shares(sculpt, &middle, 1, &shares, &n) == OVRIG_OK &&
              n == 3 && shares[0].influence == 0 && Near(shares[0].mean, 0.5) &&
              shares[1].points == 1,
          "a point's joints are told, the heaviest first");
    Check(ovrig_sculpt_neighbours(sculpt, pair.data(), 2, 0.01f, &shares,
                                  &n) == OVRIG_OK &&
              n == 1 && shares[0].influence == 0 && shares[0].points > 5,
          "and those beside the ones in hand");

    // Copied, taken away and given back.
    ovrig_skin_clip_t clip;
    Check(ovrig_scene_skin_clip(scene, skin, pair.data(), 2, &clip) ==
                  OVRIG_OK &&
              clip.influence_count == 2 && clip.mesh_points == 441 &&
              clip.point_count > 5 && clip.point_count < 100,
          "their weights are copied, where they have any");
    ovrig_skin_edit_t edit;
    std::memset(&edit, 0, sizeof(edit));
    edit.mover = skin;
    const uint32_t three[] = {1, 2, 3};
    edit.influences = three;
    edit.influence_count = 3;
    edit.locked = &three[1];
    edit.locked_count = 1;
    const auto painted = all();
    ovrig_skin_result_t result = EditSkin(scene, edit);
    Check(result.item_count == 3 && result.items[0].touched > 5 &&
              result.items[0].reason.size == 0 &&
              result.items[1].reason.size > 0 && result.items[1].touched == 0 &&
              result.touched == result.items[0].touched &&
              at(1, middle) == 0.0 && at(2, middle) == painted[2][middle] &&
              Near(at(0, middle), 0.75),
          "one is taken away, and the locked one says why not");
    ovrig_scene_undo(scene);
    Check(all() == painted, "in one step");
    edit.locked_count = 0;
    EditSkin(scene, edit);
    Check(at(1, middle) == 0.0 && at(2, middle) == 0.0, "both are gone");
    edit.op = OVRIG_SKIN_PASTE;
    edit.influence_count = 2;
    edit.clip = &clip;
    result = EditSkin(scene, edit);
    Check(result.touched == clip.point_count && Near(at(1, middle), 0.25) &&
              Near(at(2, middle), 0.25),
          "and pasted back");
    edit.influence_count = 1;
    EditSkin(scene, edit);
    Check(Near(at(1, middle), 0.5), "or their total on one");
    for (int i = 0; i < 3; ++i) {
        ovrig_scene_undo(scene);
    }
    Check(all() == painted, "three steps back");
    edit.influence_count = 2;
    edit.op = OVRIG_SKIN_PRUNE;
    edit.amount = 0.2f;
    result = EditSkin(scene, edit);
    Check(result.touched > 0 && Near(at(1, middle), 0.25), "pruned");
    edit.op = OVRIG_SKIN_SMOOTH;
    edit.amount = 1.0f;
    edit.iterations = 2;
    result = EditSkin(scene, edit);
    Check(result.touched > 5 && at(1, middle) < 0.25, "and evened out");
    ovrig_scene_undo(scene);
    ovrig_scene_undo(scene);
    ovrig_scene_undo(scene);
    Check(all() == before, "undone");

    // Across: the root has no other side, and the left one has.
    uint32_t changed = 0;
    ovrig_scene_sculpt_sync(scene, sculpt, &changed);
    const uint32_t sides[] = {0, 3};
    ovrig_sculpt_mirror_t mirror;
    Check(ovrig_sculpt_aim(sculpt, sides, 2) == OVRIG_OK &&
              ovrig_sculpt_mirror(sculpt, 1, &mirror) == OVRIG_OK &&
              mirror.influence_count == 1 && mirror.influences[0] == 4,
          "those that have another side are mirrored");
    Aim(sculpt, 3);
    Land(scene, Stroke(sculpt, brush, {At(0, 5, 10)}));
    edit.op = OVRIG_SKIN_MIRROR;
    edit.influences = sides;
    result = EditSkin(scene, edit);
    Check(result.items[0].reason.size > 0 && result.items[1].touched > 5 &&
              at(4, 10 * 21 + 15) == 0.5 && at(3, 10 * 21 + 5) == 0.5,
          "a joint's weights go to the other side's");
    ovrig_scene_undo(scene);
    ovrig_scene_undo(scene);
    Check(all() == before, "undone");
    edit.influence_count = 1;
    Check(EditSkin(scene, edit).items[0].reason.size > 0,
          "and it is refused where none has one");
    ovrig_sculpt_close(sculpt);
}

// What is under a stroke goes away: the mesh, and then the scene.
void
CheckGone(ovrig_scene_t *scene)
{
    ovrig_sculpt_t *sculpt =
        Ready(scene, Target(OVRIG_SCULPT_POINTS, Id(scene, "/Plain")));
    const ovrig_brush_t brush = Brush(OVRIG_BRUSH_INFLATE, 6.0f);
    ovrig_brush_sample_t sample = At(20, 10, 20);
    ovrig_sculpt_change_t change;
    ovrig_sculpt_begin(sculpt, &brush);
    ovrig_sculpt_dab(sculpt, &sample, 1, &change);
    ovrig_edit_t *edit = nullptr;
    ovrig_scene_begin_edit(scene, Str("Delete"), &edit);
    ovrig_edit_remove_prim(edit, Id(scene, "/Plain"));
    Check(ovrig_edit_commit(edit) == OVRIG_OK, "the mesh is deleted");
    sample = At(24, 10, 20);
    ovrig_stroke_t stroke;
    Check(ovrig_sculpt_dab(sculpt, &sample, 1, &change) == OVRIG_OK &&
              ovrig_sculpt_end(sculpt, &stroke, nullptr) == OVRIG_OK &&
              stroke.count > 0,
          "a stroke on a mesh deleted under it goes on to its end");
    Check(Land(scene, stroke) == OVRIG_NOT_FOUND &&
              Result(scene).reason.size > 0,
          "and is refused with a reason when it would land");
    uint32_t changed = 0;
    Check(ovrig_scene_sculpt_sync(scene, sculpt, &changed) == OVRIG_NOT_FOUND,
          "the object is to be opened anew");
    ovrig_sculpt_begin(sculpt, &brush);
    ovrig_scene_close(scene);
    Check(ovrig_sculpt_dab(sculpt, &sample, 1, &change) == OVRIG_OK &&
              ovrig_sculpt_cancel(sculpt, &change) == OVRIG_OK,
          "with the scene closed a stroke still has its mesh");
    ovrig_sculpt_close(sculpt);
}

double
Apart(const std::vector<float> &a, const std::vector<float> &b)
{
    double most = a.size() == b.size() ? 0.0 : 1e9;
    for (size_t i = 0; i < std::min(a.size(), b.size()); ++i) {
        most = std::max(most, double(std::abs(a[i] - b[i])));
    }
    return most;
}

// The elbow, held at an angle over what is authored, or let go.
void
Bend(ovrig_scene_t *scene, const double *angle)
{
    ovrig_value_override_t held;
    std::memset(&held, 0, sizeof(held));
    held.attribute = Id(scene, "/Asset/Rig/Elbow.avars:rz");
    held.values = angle;
    held.value_count = 1;
    Check(ovrig_scene_set_overrides(scene, &held, angle ? 1 : 0) == OVRIG_OK,
          "the elbow is held");
}

void
CheckShapes(const std::string &file)
{
    ovrig_scene_t *scene = Open(file);
    if (!scene) {
        Check(false, "the strip opens");
        return;
    }
    const ovrig_path_id_t mesh = Id(scene, "/Asset/Strip");
    const ovrig_path_id_t bend = Id(scene, "/Asset/Rig/Shapes/Bend");
    const ovrig_path_id_t bump = Id(scene, "/Asset/Rig/Shapes/Bump");
    const ovrig_path_id_t full = Id(scene, "/Asset/Rig/Shapes/Bend/Full");

    ovrig_path_id_t mover = 0;
    uint32_t movers = 0;
    Check(ovrig_scene_shape_movers(scene, mesh, &mover, 1, &movers) == OVRIG_OK &&
              movers == 1 &&
              mover == Id(scene, "/Asset/Rig/Shapes"),
          "the mesh's shapes are found");
    ovrig_shape_t shapes[4];
    uint32_t n = 0;
    // Listed ahead they are what they are now, whatever was edited since.
    if (ovrig_scene_t *const edited = Open(file)) {
        ovrig_edit_t *edit = nullptr;
        Check(OpenAhead(edited, Id(edited, "/Asset/Strip")),
              "a mesh is made ready to be opened");
        ovrig_scene_begin_edit(edited, Str("Delete"), &edit);
        ovrig_edit_remove_prim(edit, Id(edited, "/Asset/Rig/Shapes/Bump"));
        Check(ovrig_edit_commit(edit) == OVRIG_OK &&
                  ovrig_scene_shapes(edited, Id(edited, "/Asset/Rig/Shapes"),
                                     shapes, 4, &n) == OVRIG_OK &&
                  n == 1,
              "a list from before an edit is not taken");
        Check(!OpenAhead(edited, Id(edited, "/Asset/Strip")),
              "with all of it there is nothing to do");
        ovrig_scene_undo(edited); // the layer is the other scene's too
        ovrig_scene_close(edited);
    }
    // While another thread lists them, whoever asks whether they are ready is
    // told at once, and has all of them after.
    if (ovrig_scene_t *const raced = Open(file)) {
        const ovrig_path_id_t of = Id(raced, "/Asset/Rig/Shapes");
        const ovrig_path_id_t bumped = Id(raced, "/Asset/Rig/Shapes/Bump");
        bool all = true, begun = true, waits = true;
        for (int i = 0; i < 40; ++i) {
            ovrig_standing_t *standing = nullptr;
            ovrig_scene_sculpt_ahead(raced, Id(raced, "/Asset/Strip"),
                                     &standing);
            begun = begun && standing;
            bool early = true;
            ovrig_scene_shapes_ready(raced, &early);
            waits = waits && !early;
            std::thread lists([standing] {
                ovrig_standing_find(standing);
                ovrig_standing_close(standing);
            });
            if (i % 2) {
                std::this_thread::sleep_for(std::chrono::microseconds(50 * i));
            }
            bool ready = false;
            while (ovrig_scene_shapes_ready(raced, &ready) == OVRIG_OK &&
                   !ready) {
                std::this_thread::yield();
            }
            all = all &&
                  ovrig_scene_shapes(raced, of, shapes, 4, &n) == OVRIG_OK &&
                  n == 2 && shapes[1].prim == bumped;
            lists.join();
            // Prims that come and go have them listed anew.
            ovrig_edit_t *edit = nullptr;
            ovrig_scene_begin_edit(raced, Str("Delete"), &edit);
            ovrig_edit_remove_prim(edit, bumped);
            all = all && ovrig_edit_commit(edit) == OVRIG_OK &&
                  ovrig_scene_undo(raced) == OVRIG_OK;
        }
        Check(begun && all, "listed by two threads at once they are the same");
        Check(waits, "and are not ready before the other thread has begun");
        ovrig_standing_t *dropped = nullptr;
        bool ready = false;
        Check(ovrig_scene_sculpt_ahead(raced, Id(raced, "/Asset/Strip"),
                                       &dropped) == OVRIG_OK &&
                  dropped,
              "they are to be listed once more");
        ovrig_standing_close(dropped);
        Check(ovrig_scene_shapes_ready(raced, &ready) == OVRIG_OK && ready,
              "and are nobody's to wait for when that is dropped");
        ovrig_scene_close(raced);
    }
    Check(OpenAhead(scene, mesh) && !OpenAhead(scene, bend),
          "of a mesh, and nothing else");
    Check(ovrig_scene_shapes(scene, mover, shapes, 4, &n) == OVRIG_OK &&
              n == 2 && shapes[0].prim == bend && shapes[1].prim == bump &&
              Near(shapes[0].weight, 1.0) && Near(shapes[1].weight, 0.5) &&
              shapes[0].driver == Id(scene, "/Asset/Rig/Poses/Bent") &&
              shapes[1].driver == OVRIG_INVALID_PATH_ID &&
              shapes[0].weight_attr ==
                  Id(scene, "/Asset/Rig/Shapes/Bend.inputs:weight") &&
              shapes[0].sample_count == 1 && shapes[0].samples[0].prim == full &&
              shapes[0].samples[0].activation == 1.0f,
          "and listed with their weights in the pose and their samples");
    ovrig_firing_shape_t firing[4];
    Check(ovrig_scene_firing(scene, mesh, nullptr, 0, firing, 4, &n) ==
                  OVRIG_OK &&
              n == 2 && firing[0].shape == bend &&
              firing[0].pose == Id(scene, "/Asset/Rig/Poses/Bent") &&
              firing[1].shape == bump && Near(firing[1].offset, 0.25),
          "both are on, the heavier first");
    uint32_t point = 0;
    Check(ovrig_scene_firing(scene, mesh, &point, 1, firing, 4, &n) ==
                  OVRIG_OK &&
              n == 1 && firing[0].shape == bump,
          "and one of them moves the first point");

    Check(!ReadyAhead(scene, bend) && ReadyAhead(scene, mesh) &&
              !ReadyAhead(scene, mesh),
          "its rig is made ready for them ahead of time, once");
    Check(DoneWithShapes(scene) && !DoneWithShapes(scene) &&
              ReadyAhead(scene, mesh),
          "and again once it was let go of");
    const ovrig_sculpt_desc_t desc = Target(OVRIG_SCULPT_SHAPE, mesh, full);
    ovrig_sculpt_t *sculpt = Ready(scene, desc);
    ovrig_sculpt_state_t state = OVRIG_SCULPT_PREPARING;
    ovrig_str_t why{};
    ovrig_sculpt_state(sculpt, &state, &why);
    ovrig_sculpt_pose_t pose;
    Check(state == OVRIG_SCULPT_READY &&
              ovrig_sculpt_pose(sculpt, &pose) == OVRIG_OK &&
              pose.effect > 0.9f && pose.singular_count == 0,
          "a sample is ready to be sculpted in the pose");
    const std::vector<float> bent = Values(sculpt);
    // On the half that stands up.
    const ovrig_brush_t inflate = Brush(OVRIG_BRUSH_INFLATE, 0.8f);
    ovrig_stroke_t stroke =
        Stroke(sculpt, inflate, {At(3, 1.2, 1), At(3, 2, 1)});
    const std::vector<float> made = Values(sculpt);
    Check(stroke.count > 10 && Apart(made, bent) > 0.05,
          "a stroke moves the posed points");
    Check(Land(scene, stroke) == OVRIG_OK, "it lands");
    ovrig_sculpt_result_t result = Result(scene);
    Check(result.touched == stroke.count && result.max_error < 1e-3 &&
              result.unreached_count == 0 && result.reason.size == 0,
          "every point of it");
    Check(ReadyAhead(scene, mesh) && !ReadyAhead(scene, mesh),
          "and is taken in for the next");
    uint32_t changed = 0;
    Check(ovrig_scene_sculpt_sync(scene, sculpt, &changed) == OVRIG_OK &&
              Apart(Values(sculpt), made) < 1e-3,
          "the rig has the mesh where the brush had it");

    ovrig_scene_undo(scene);
    ovrig_scene_sculpt_sync(scene, sculpt, &changed);
    Check(changed && Apart(Values(sculpt), bent) < 1e-5,
          "an undo takes it back");
    ovrig_scene_redo(scene);
    ovrig_scene_sculpt_sync(scene, sculpt, &changed);
    Check(Apart(Values(sculpt), made) < 1e-3, "and a redo brings it again");

    // Two more, the second made before the first has landed.
    const std::vector<ovrig_brush_sample_t> middle = {At(3, 1.5, 1)};
    const auto keep = [](const ovrig_stroke_t &of) {
        struct {
            ovrig_stroke_t stroke;
            std::vector<uint32_t> points;
            std::vector<float> before, after;
        } out{of,
              {of.indices, of.indices + of.count},
              {of.before, of.before + 3 * of.count},
              {of.after, of.after + 3 * of.count}};
        return out;
    };
    auto first = keep(Stroke(sculpt, inflate, middle));
    auto second = keep(Stroke(sculpt, inflate, middle));
    const std::vector<float> both = Values(sculpt);
    for (auto *one : {&first, &second}) {
        one->stroke.indices = one->points.data();
        one->stroke.before = one->before.data();
        one->stroke.after = one->after.data();
        Check(Land(scene, one->stroke) == OVRIG_OK, "each lands");
    }
    ovrig_scene_sculpt_sync(scene, sculpt, &changed);
    Check(Apart(Values(sculpt), both) < 1e-3, "and both are there");

    // Erased, the mesh is where the pose has it without the shape.
    ovrig_brush_t erase = Brush(OVRIG_BRUSH_ERASE_DELTA, 50.0f);
    erase.distance = OVRIG_BRUSH_VOLUME;
    erase.hardness = 1.0f;
    std::vector<ovrig_brush_sample_t> hold;
    for (int i = 0; i < 40; ++i) {
        hold.push_back(At(3 + 13.0 * (i % 2), 1.5, 1));
        hold.back().time = i;
    }
    stroke = Stroke(sculpt, erase, hold);
    Check(Apart(Values(sculpt), bent) < 1e-3 && Land(scene, stroke) == OVRIG_OK,
          "what the shape does can be erased");
    ovrig_scene_undo(scene);
    ovrig_scene_sculpt_sync(scene, sculpt, &changed);

    // Another pose is another object; a stroke made in this one lands in it.
    auto late = keep(Stroke(sculpt, inflate, middle));
    late.stroke.indices = late.points.data();
    late.stroke.before = late.before.data();
    late.stroke.after = late.after.data();
    const std::vector<float> then = Values(sculpt);
    const double less = 60;
    Bend(scene, &less);
    Check(ovrig_scene_sculpt_sync(scene, sculpt, &changed) == OVRIG_NOT_FOUND,
          "in another pose it is to be opened anew");
    // While the new one is being prepared: the one waits for the other.
    ovrig_sculpt_t *other = nullptr;
    ovrig_scene_sculpt_open(scene, &desc, &other);
    ovrig_sculpt_prepare(other);
    ovrig_sculpt_change_t drawn;
    const ovrig_brush_sample_t there = At(3.6, 1.04, 1);
    Check(ovrig_sculpt_pose(other, &pose) == OVRIG_PENDING &&
              ovrig_sculpt_begin(other, &inflate) == OVRIG_OK &&
              ovrig_sculpt_dab(other, &there, 1, &drawn) == OVRIG_OK &&
              drawn.count > 0,
          "a stroke does not wait for how the shape stands");
    ovrig_sculpt_cancel(other, &drawn);
    std::thread worker([other] { FindStanding(other); });
    Check(Land(scene, late.stroke) == OVRIG_OK,
          "the stroke lands all the same");
    worker.join();
    Check(ovrig_scene_sculpt_sync(scene, other, &changed) == OVRIG_OK &&
              ovrig_sculpt_pose(other, &pose) == OVRIG_OK &&
              pose.effect > 0.05f && pose.effect < 0.95f,
          "with the shape partly on in the new pose");
    stroke = Stroke(other, inflate, {At(3.6, 1.04, 1)});
    const std::vector<float> partly = Values(other);
    Check(stroke.count > 0 && Land(scene, stroke) == OVRIG_OK &&
              ovrig_scene_sculpt_sync(scene, other, &changed) == OVRIG_OK &&
              Apart(Values(other), partly) < 1e-3,
          "a stroke there is as deep as it was made");
    ovrig_scene_undo(scene);
    ovrig_sculpt_close(other);
    Bend(scene, nullptr);
    Check(ovrig_scene_sculpt_sync(scene, sculpt, &changed) == OVRIG_NOT_FOUND,
          "back again it is another pose still");
    ovrig_sculpt_close(sculpt);
    sculpt = Ready(scene, desc);
    Check(Apart(Values(sculpt), then) < 1e-3,
          "and the late stroke is where it was made");

    // Held at what is then written, and let go: the pose is the same all
    // along, and what is in hand stays. Another value is another pose.
    const auto write = [&](double angle) {
        ovrig_edit_t *edit = nullptr;
        ovrig_scene_begin_edit(scene, Str("Bend"), &edit);
        ovrig_edit_set_doubles(
            edit, Id(scene, "/Asset/Rig/Elbow.avars:rz"), kNan, &angle, 1);
        Check(ovrig_edit_commit(edit) == OVRIG_OK, "the elbow is written");
    };
    Bend(scene, &less);
    other = Ready(scene, desc);
    const std::vector<float> held = Values(other);
    write(less);
    Check(ovrig_scene_sculpt_sync(scene, other, &changed) == OVRIG_OK,
          "written as it is held, the pose is the same");
    Bend(scene, nullptr);
    Check(ovrig_scene_sculpt_sync(scene, other, &changed) == OVRIG_OK &&
              changed == 0 && Apart(Values(other), held) == 0.0,
          "and let go of it is still");
    stroke = Stroke(other, inflate, {At(3.6, 1.04, 1)});
    const std::vector<float> drawnThere = Values(other);
    Check(stroke.count > 0 && Land(scene, stroke) == OVRIG_OK &&
              ovrig_scene_sculpt_sync(scene, other, &changed) == OVRIG_OK &&
              Apart(Values(other), drawnThere) < 1e-3,
          "a stroke lands there as deep as it was made");
    ovrig_scene_undo(scene);
    ovrig_scene_undo(scene);
    Check(ovrig_scene_sculpt_sync(scene, other, &changed) == OVRIG_NOT_FOUND,
          "with the bend undone it is another pose");
    ovrig_sculpt_close(other);
    ovrig_sculpt_close(sculpt);
    sculpt = Ready(scene, desc);
    Check(Apart(Values(sculpt), then) < 1e-3, "and the one from before");

    // The one point no brush of the pose should be asked about.
    const double none = 0;
    Bend(scene, &none);
    other = Ready(scene, desc);
    Check(ovrig_sculpt_pose(other, &pose) == OVRIG_INVALID_ARGUMENT &&
              ovrig_scene_last_error().size > 0,
          "a shape that is off is refused with the reason");
    ovrig_sculpt_close(other);
    Bend(scene, nullptr);

    stroke = Stroke(sculpt, inflate, middle);
    ovrig_edit_t *edit = nullptr;
    ovrig_scene_begin_edit(scene, Str("Delete"), &edit);
    ovrig_edit_remove_prim(edit, bend);
    Check(ovrig_edit_commit(edit) == OVRIG_OK, "the shape is deleted");
    Check(Land(scene, stroke) != OVRIG_OK && Result(scene).reason.size > 0,
          "its stroke is refused with a reason");
    ovrig_scene_undo(scene);
    Check(Land(scene, stroke) == OVRIG_OK,
          "and lands once the shape is there again");
    Check(!DoneWithShapes(scene), "a mesh in hand keeps its rig");
    ovrig_scene_close(scene);
    ovrig_sculpt_close(sculpt);
}

// A stroke kept beyond the next call.
struct KeptStroke {
    ovrig_stroke_t stroke;
    std::vector<uint32_t> points;
    std::vector<float> before, after;

    explicit KeptStroke(const ovrig_stroke_t &of)
        : stroke(of), points(of.indices, of.indices + of.count),
          before(of.before, of.before + 3 * of.count),
          after(of.after, of.after + 3 * of.count)
    {
    }
    const ovrig_stroke_t &Told()
    {
        stroke.indices = points.data();
        stroke.before = before.data();
        stroke.after = after.data();
        return stroke;
    }
};

ovrig_status_t
LandRun(ovrig_scene_t *scene, std::vector<KeptStroke> *strokes,
        uint32_t undone)
{
    ovrig_edit_t *edit = nullptr;
    ovrig_scene_begin_edit(scene, Str("Strokes"), &edit);
    std::vector<ovrig_str_t> labels;
    for (KeptStroke &one : *strokes) {
        Check(ovrig_edit_sculpt(edit, &one.Told()) == OVRIG_OK,
              "a stroke of a run is taken");
        labels.push_back(Str("Stroke"));
    }
    if (const ovrig_status_t s = ovrig_edit_run(
            edit, labels.data(), uint32_t(labels.size()), undone)) {
        ovrig_edit_cancel(edit);
        return s;
    }
    return ovrig_edit_commit(edit);
}

// What the layer has, as text.
std::string
LayerText(ovrig_scene_t *scene, std::string file)
{
    std::replace(file.begin(), file.end(), '\\', '/');
    ovrig_str_t text{};
    uint64_t revision = 0;
    Check(ovrig_scene_layer_text(scene, Str(file.c_str()), &text, &revision) ==
              OVRIG_OK,
          "the layer is read");
    return std::string(text.data, text.size);
}

// Strokes made one after the other with nothing written land as one change
// and an undo step each: on a shape, or on the points the rig moves.
void
CheckRun(const std::string &file, bool shape)
{
    ovrig_scene_t *scene = Open(file);
    if (!scene) {
        Check(false, "the strip opens for a run");
        return;
    }
    const ovrig_path_id_t strip = Id(scene, "/Asset/Strip");
    const ovrig_sculpt_desc_t desc =
        shape ? Target(OVRIG_SCULPT_SHAPE, strip,
                       Id(scene, "/Asset/Rig/Shapes/Bend/Full"))
              : Target(OVRIG_SCULPT_POINTS, strip);
    ovrig_sculpt_t *sculpt = Ready(scene, desc);
    const std::string untouched = LayerText(scene, file);
    const ovrig_brush_t inflate = Brush(OVRIG_BRUSH_INFLATE, 0.8f);
    std::vector<std::vector<float>> states = {Values(sculpt)};
    std::vector<KeptStroke> strokes;
    for (int i = 0; i < 4; ++i) {
        strokes.emplace_back(
            Stroke(sculpt, inflate, {At(3, 1.1 + 0.3 * i, 1)}));
        states.push_back(Values(sculpt));
    }
    Check(LayerText(scene, file) == untouched, "strokes in hand write nothing");

    uint32_t changed = 0, refused = 9;
    const auto shows = [&](size_t state) {
        ovrig_scene_sculpt_sync(scene, sculpt, &changed);
        // The points are carried to rest and back, one stroke like many.
        return Apart(Values(sculpt), states[state]) < (shape ? 1e-3 : 2e-3);
    };
    // One that is no stroke at all, in the middle, keeps all of them out.
    std::vector<KeptStroke> bad = strokes;
    for (float &v : bad[1].after) {
        v = float(kNan);
    }
    Check(LandRun(scene, &bad, 0) != OVRIG_OK &&
              ovrig_scene_run_refused(scene, &refused) == OVRIG_OK &&
              refused == 1 && Result(scene).reason.size > 0 &&
              LayerText(scene, file) == untouched &&
              ovrig_scene_undo(scene) == OVRIG_NOT_FOUND,
          "a run is refused whole, and says for which stroke");

    // Each can be asked about by itself, on any thread and in any order.
    const auto tried = [&](KeptStroke &one, uint32_t n) {
        ovrig_trial_t *trial = nullptr;
        ovrig_status_t found = ovrig_sculpt_trial(sculpt, &one.Told(), n,
                                                  &trial);
        std::thread([&] { found = ovrig_trial_find(trial); }).join();
        ovrig_trial_close(trial);
        return found == OVRIG_OK;
    };
    Check(shape || !tried(strokes[0], 0), "points have nothing to be asked");
    Check(!shape ||
          (tried(strokes[0], 0) && tried(strokes[2], 2) &&
              tried(strokes[1], 1) && !tried(bad[1], 1) &&
              tried(strokes[1], 1) && tried(strokes[2], 2) &&
              LayerText(scene, file) == untouched),
          "a stroke is known to go or not to before it is written");

    // Three of four; the last had been taken back in hand.
    Check(LandRun(scene, &strokes, 1) == OVRIG_OK &&
              ovrig_scene_run_refused(scene, &refused) == OVRIG_NOT_FOUND,
          "a run lands");
    ovrig_change_t changes[256];
    uint32_t drained = 0;
    ovrig_scene_poll_changes(scene, changes, 256, &drained);
    Check(shows(3), "with what was not undone");
    const std::string landed = LayerText(scene, file);
    Check(ovrig_scene_redo(scene) == OVRIG_OK && shows(4) &&
              ovrig_scene_redo(scene) == OVRIG_NOT_FOUND,
          "the undone one can be put back, and is the last");
    for (size_t state : {3, 2, 1, 0}) {
        Check(ovrig_scene_undo(scene) == OVRIG_OK && shows(state),
              "each stroke is a step to take back");
    }
    Check(ovrig_scene_undo(scene) == OVRIG_NOT_FOUND &&
              LayerText(scene, file) == untouched,
          "and with all of them the layer is as it was");
    for (size_t state : {1, 2, 3}) {
        Check(ovrig_scene_redo(scene) == OVRIG_OK && shows(state),
              "and to put back");
    }
    Check(LayerText(scene, file) == landed, "to what had landed");

    // All undone in hand: nothing is written, and they can be put back.
    for (int i = 0; i < 3; ++i) {
        ovrig_scene_undo(scene);
    }
    shows(0);
    Check(LandRun(scene, &strokes, 4) == OVRIG_OK &&
              LayerText(scene, file) == untouched &&
              ovrig_scene_undo(scene) == OVRIG_NOT_FOUND &&
              ovrig_scene_redo(scene) == OVRIG_OK && shows(1),
          "a run that was all taken back is only there to put back");
    ovrig_scene_undo(scene);
    ovrig_sculpt_close(sculpt);
    ovrig_scene_close(scene);
}

// A shape in hand goes by the layers that are composed: `file` has `half` over
// the strip, with a weight of its own for a shape.
void
CheckShapeUnderMute(const std::string &file, const std::string &half)
{
    ovrig_scene_t *scene = Open(file);
    if (!scene) {
        Check(false, "the strip opens under a layer");
        return;
    }
    const ovrig_sculpt_desc_t desc =
        Target(OVRIG_SCULPT_SHAPE, Id(scene, "/Asset/Strip"),
               Id(scene, "/Asset/Rig/Shapes/Bump/Full"));
    ovrig_sculpt_t *sculpt = Ready(scene, desc);
    const auto effect = [&] {
        uint32_t changed = 0;
        if (ovrig_scene_sculpt_sync(scene, sculpt, &changed) ==
            OVRIG_NOT_FOUND) { // to be opened anew
            ovrig_sculpt_close(sculpt);
            sculpt = Ready(scene, desc);
        }
        ovrig_sculpt_pose_t pose;
        return ovrig_sculpt_pose(sculpt, &pose) == OVRIG_OK ? pose.effect
                                                            : 0.0f;
    };
    Check(Near(effect(), 0.25), "a shape has the weight of the layer over it");
    ovrig_layer_info_t layers[8];
    uint32_t n = 0, over = 0;
    ovrig_scene_layers(scene, layers, 8, &n);
    while (over < n && std::string(layers[over].identifier.data,
                                   layers[over].identifier.size)
                               .find(half) == std::string::npos) {
        ++over;
    }
    Check(ovrig_scene_set_layer_muted(scene, over, true) == OVRIG_OK &&
              Near(effect(), 0.5),
          "the one below with that muted");
    Check(ovrig_scene_set_layer_muted(scene, over, false) == OVRIG_OK &&
              Near(effect(), 0.25),
          "and the first with it back");
    ovrig_sculpt_close(sculpt);
    ovrig_scene_close(scene);
}

// One edit of the shapes, and what came of it.
ovrig_shape_result_t
EditShape(ovrig_scene_t *scene, const ovrig_shape_edit_t &what)
{
    ovrig_edit_t *edit = nullptr;
    ovrig_scene_begin_edit(scene, Str("Shapes"), &edit);
    Check(ovrig_edit_shape(edit, &what) == OVRIG_OK, "a shape edit is queued");
    const ovrig_status_t landed = ovrig_edit_commit(edit);
    ovrig_shape_result_t result;
    std::memset(&result, 0, sizeof(result));
    Check(ovrig_scene_shape_result(scene, &result) == OVRIG_OK &&
              (landed == OVRIG_OK) == (result.reason.size == 0),
          "it says what came of it");
    return result;
}

ovrig_shape_edit_t
ShapeEdit(ovrig_shape_op_t op, ovrig_path_id_t prim, const char *name = "")
{
    ovrig_shape_edit_t edit;
    std::memset(&edit, 0, sizeof(edit));
    edit.op = op;
    edit.prim = prim;
    edit.name = ovrig_str_t{name, std::strlen(name)};
    if (op == OVRIG_SHAPE_DUPLICATE || op == OVRIG_SHAPE_REMOVE ||
        (op >= OVRIG_SHAPE_MIRROR && op != OVRIG_SHAPE_GO_TO_POSE)) {
        // They stay: an edit only names them.
        static std::deque<ovrig_path_id_t> shapes;
        static std::deque<ovrig_str_t> names;
        shapes.push_back(prim);
        names.push_back(edit.name);
        edit.shapes = &shapes.back();
        edit.names = &names.back();
        edit.shape_count = 1;
    }
    return edit;
}

std::vector<ovrig_shape_t>
Shapes(ovrig_scene_t *scene)
{
    std::vector<ovrig_shape_t> shapes(16);
    uint32_t n = 0;
    ovrig_scene_shapes(scene, Id(scene, "/Asset/Rig/Shapes"), shapes.data(), 16,
                       &n);
    shapes.resize(n);
    return shapes;
}

double
Elbow(ovrig_scene_t *scene)
{
    double value = 0;
    uint32_t n = 0;
    ovrig_scene_attribute_value(scene, Id(scene, "/Asset/Rig/Elbow.avars:rz"),
                                &value, 1, &n);
    return value;
}

// A combination held on where a shape it is of is off, drawn on, and let go.
void
CheckHeldCombination(ovrig_scene_t *scene, ovrig_path_id_t mesh)
{
    const double off = 0, on = 1;
    ovrig_value_override_t held[2];
    std::memset(held, 0, sizeof(held));
    held[0].attribute = Id(scene, "/Asset/Rig/Shapes/Bump.inputs:weight");
    held[0].values = &off;
    held[1].attribute = Id(scene, "/Asset/Rig/Shapes/Smile.inputs:weight");
    held[1].values = &on;
    held[0].value_count = held[1].value_count = 1;
    ovrig_scene_set_overrides(scene, held, 1);
    Check(Near(Shapes(scene)[2].weight, 0), "it is off where one is");
    ovrig_scene_set_overrides(scene, held, 2);
    Check(Near(Shapes(scene)[2].weight, 1), "and held on there");
    ovrig_sculpt_t *hand =
        Ready(scene, Target(OVRIG_SCULPT_SHAPE, mesh,
                            Shapes(scene)[2].samples[0].prim));
    Check(hand != nullptr, "to be drawn on");
    if (hand) {
        const std::vector<float> flat = Values(hand);
        const size_t middle = flat.size() / 6;
        const ovrig_stroke_t stroke = Stroke(
            hand, Brush(OVRIG_BRUSH_INFLATE, 1.5f),
            {At(flat[3 * middle], flat[3 * middle + 1], flat[3 * middle + 2])});
        const std::vector<float> pulled = Values(hand);
        Check(stroke.count > 0 && Apart(pulled, flat) > 1e-3 &&
                  Land(scene, stroke) == OVRIG_OK,
              "a stroke lands on it");
        ovrig_pose_packet_t pose;
        std::vector<float> seen;
        ovrig_scene_acquire_pose(scene, &pose);
        for (uint32_t i = 0; i < pose.points_count; ++i) {
            const ovrig_points_span_t &span = pose.points[i];
            if (span.prim == mesh) {
                seen.assign(span.points, span.points + 3 * span.point_count);
            }
        }
        ovrig_scene_release_pose(scene, &pose);
        Check(Apart(seen, pulled) < 1e-3, "where it was drawn");
        ovrig_scene_undo(scene);
        ovrig_sculpt_close(hand);
    }
    ovrig_scene_set_overrides(scene, nullptr, 0);
    Check(Near(Shapes(scene)[2].weight, 0.5, 1e-3), "let go it follows again");
}

void
CheckShapeEdits(const std::string &file)
{
    ovrig_scene_t *scene = Open(file);
    const ovrig_path_id_t mesh = Id(scene, "/Asset/Strip");
    const ovrig_path_id_t bend = Id(scene, "/Asset/Rig/Shapes/Bend");
    const ovrig_path_id_t bump = Id(scene, "/Asset/Rig/Shapes/Bump");
    const ovrig_path_id_t bent = Id(scene, "/Asset/Rig/Poses/Bent");
    const double less = 30;

    // To a pose.
    ovrig_shape_edit_t edit = ShapeEdit(OVRIG_SHAPE_GO_TO_POSE, bent);
    edit.amount = 0.5f;
    Bend(scene, &less);
    ovrig_pose_goal_t goal;
    Check(ovrig_scene_pose_goal(scene, bent, 1, &goal) == OVRIG_OK &&
              goal.value_count == 1 && goal.refused_count == 0 &&
              Near(goal.values[0].value, 90, 0.1) && goal.weight > 0.998f &&
              goal.recorded_weight < 0.95f && Near(Elbow(scene), less),
          "a pose is reached where it is and not where it was recorded");
    Check(ovrig_scene_pose_goal(scene, bump, 1, &goal) != OVRIG_OK,
          "what is no pose is refused");
    Bend(scene, nullptr);
    ovrig_shape_result_t result = EditShape(scene, edit);
    Check(result.prim == bent && Near(Elbow(scene), 45, 0.1),
          "half the way from neutral is authored");
    float weights[17] = {};
    Check(ovrig_scene_pose_weights(scene, bent, weights, 17) == OVRIG_OK &&
              weights[0] < 0.01f && weights[8] > 0.1f && weights[8] < 0.9f &&
              weights[16] > 0.998f && Near(Elbow(scene), 45, 0.1),
          "its weight is known along the way");
    ovrig_scene_undo(scene);
    Check(Elbow(scene) == 90, "undone");

    // A shape, and one at a pose.
    result = EditShape(scene, ShapeEdit(OVRIG_SHAPE_CREATE, mesh, "Smile"));
    const ovrig_path_id_t smile = result.prim;
    Check(smile == Id(scene, "/Asset/Rig/Shapes/Smile") &&
              Shapes(scene).size() == 3 && Shapes(scene)[2].weight == 0,
          "a shape is made, off");
    Bend(scene, &less);
    result = EditShape(scene,
                       ShapeEdit(OVRIG_SHAPE_CREATE_AT_POSE, mesh, "Third"));
    std::vector<ovrig_shape_t> shapes = Shapes(scene);
    Check(shapes.size() == 4 && result.prim == shapes[3].prim &&
              result.pose == shapes[3].driver &&
              Near(shapes[3].weight, 1, 1e-3) &&
              result.most_changed != OVRIG_INVALID_PATH_ID &&
              result.largest_change > 0,
          "one at this pose is on in it and says what it takes from");
    ovrig_sculpt_t *sculpt = Ready(
        scene, Target(OVRIG_SCULPT_SHAPE, mesh, shapes[3].samples[0].prim));
    const ovrig_brush_t inflate = Brush(OVRIG_BRUSH_INFLATE, 0.8f);
    ovrig_stroke_t stroke = Stroke(sculpt, inflate, {At(4.5, 0.87, 1)});
    const std::vector<float> made = Values(sculpt);
    uint32_t changed = 0;
    Check(stroke.count > 0 && Land(scene, stroke) == OVRIG_OK &&
              ovrig_scene_sculpt_sync(scene, sculpt, &changed) == OVRIG_OK &&
              Apart(Values(sculpt), made) < 1e-3,
          "and takes a stroke there");
    ovrig_sculpt_close(sculpt);
    result = EditShape(scene,
                       ShapeEdit(OVRIG_SHAPE_CREATE_AT_POSE, mesh, "Again"));
    Check(result.reason.size > 0 && Shapes(scene).size() == 4,
          "a second there is refused with the reason, and leaves nothing");
    ovrig_scene_undo(scene);
    ovrig_scene_undo(scene);
    Check(Shapes(scene).size() == 3, "undone");
    ovrig_scene_redo(scene);
    Check(Shapes(scene).size() == 4, "and redone");
    ovrig_scene_undo(scene);
    Bend(scene, nullptr);

    // An in-between, on the shape Bump.
    edit = ShapeEdit(OVRIG_SHAPE_IN_BETWEEN, bump);
    edit.amount = 0.5f;
    result = EditShape(scene, edit);
    shapes = Shapes(scene);
    ovrig_firing_shape_t firing[4];
    uint32_t n = 0;
    ovrig_scene_firing(scene, mesh, nullptr, 0, firing, 4, &n);
    Check(shapes[1].sample_count == 2 &&
              shapes[1].samples[0].prim == result.prim &&
              shapes[1].samples[0].activation == 0.5f && n == 2 &&
              Near(firing[1].offset, 0.25),
          "an in-between holds what the shape was there");
    result = EditShape(scene, ShapeEdit(OVRIG_SHAPE_REMOVE, result.prim));
    Check(Shapes(scene)[1].sample_count == 1, "and is removed");

    // The first point's bump, on the other side.
    ovrig_shape_edit_t mirror =
        ShapeEdit(OVRIG_SHAPE_MIRROR, shapes[1].samples[1].prim);
    mirror.axis = 2;
    result = EditShape(scene, mirror);
    const uint32_t across = 10;
    ovrig_scene_firing(scene, mesh, &across, 1, firing, 4, &n);
    Check(result.item_count == 1 && result.items[0].touched == 2 &&
              result.items[0].unmatched_count == 0 && n == 1 &&
              firing[0].shape == bump,
          "a sample is mirrored onto its other side");
    ovrig_scene_undo(scene);
    ovrig_scene_firing(scene, mesh, &across, 1, firing, 4, &n);
    Check(n == 0, "undone");
    mirror.axis = 1;
    Check(EditShape(scene, mirror).reason.size > 0,
          "and not across an axis the mesh is flat in");

    // Offsets copied, pasted and pruned.
    ovrig_shape_deltas_t deltas;
    std::vector<ovrig_shape_t> now = Shapes(scene);
    const ovrig_path_id_t from = now[1].samples[0].prim;
    const ovrig_path_id_t to = now[2].samples[0].prim;
    Check(ovrig_scene_shape_deltas(scene, from, &deltas) == OVRIG_OK &&
              deltas.count == 1,
          "a sample's offsets are read");
    const uint32_t points[] = {deltas.points[0], deltas.points[0] + 1};
    const float offsets[] = {deltas.offsets[0], deltas.offsets[1],
                             deltas.offsets[2], 0, 0.001f, 0};
    edit = ShapeEdit(OVRIG_SHAPE_PASTE, to);
    const ovrig_shape_deltas_t copied = {points, offsets, 2};
    edit.deltas = &copied;
    Check(EditShape(scene, edit).items[0].touched == 2, "pasted in place");
    edit.flag = true;
    EditShape(scene, edit);
    Check(ovrig_scene_shape_deltas(scene, to, &deltas) == OVRIG_OK &&
              deltas.count == 2 && Near(deltas.offsets[1], 2 * offsets[1]),
          "pasted on top");
    edit = ShapeEdit(OVRIG_SHAPE_PRUNE, to);
    edit.amount = 0.01f;
    Check(EditShape(scene, edit).items[0].touched == 1,
          "and the smallest dropped");
    for (int i = 0; i < 3; ++i) {
        ovrig_scene_undo(scene);
    }
    Check(ovrig_scene_shape_deltas(scene, to, &deltas) == OVRIG_OK &&
              deltas.count == 0,
          "undone");

    // A combination, a copy and a name.
    const ovrig_path_id_t parts[] = {bend, bump};
    edit = ShapeEdit(OVRIG_SHAPE_COMBINE, smile);
    edit.shapes = parts;
    edit.shape_count = 2;
    result = EditShape(scene, edit);
    shapes = Shapes(scene);
    Check(shapes[2].combined_count == 2 && shapes[2].combined[0] == bend &&
              Near(shapes[2].weight, 0.5, 1e-3),
          "a combination is on as far as both are");

    CheckHeldCombination(scene, mesh);
    edit.op = OVRIG_SHAPE_CREATE;
    edit.prim = mesh;
    edit.name = ovrig_str_t{"Both", 4};
    edit.flag = true;
    EditShape(scene, edit);
    Check(Shapes(scene)[3].combined_count == 2 &&
              Near(Shapes(scene)[3].weight, 0.5, 1e-3),
          "one is made of others at once");
    ovrig_scene_undo(scene);
    Check(Shapes(scene).size() == 3, "undone");
    Check(EditShape(scene, ShapeEdit(OVRIG_SHAPE_REMOVE, bump)).reason.size > 0,
          "a shape others read is not removed");
    result = EditShape(scene, ShapeEdit(OVRIG_SHAPE_DUPLICATE, bump, "Copy"));
    Check(result.prim == Id(scene, "/Asset/Rig/Shapes/Copy") &&
              Shapes(scene).size() == 4,
          "a shape is copied");

    // The way to a pose stays known over edits of shapes and holds on them.
    const auto known = [&] {
        bool out = false;
        return ovrig_scene_pose_known(scene, bent, &out) == OVRIG_OK && out;
    };
    Check(!known(), "a way nobody asked for is not known");
    Check(ovrig_scene_pose_goal(scene, bent, 1, &goal) == OVRIG_OK && !known(),
          "nor one without the weights along it");
    const double there = goal.values[0].value;
    ovrig_scene_pose_weights(scene, bent, weights, 17);
    Check(known(), "it is once both are");
    ovrig_scene_undo(scene);
    Check(Shapes(scene).size() == 3 && known(), "a copy taken back");
    ovrig_scene_undo(scene);
    Check(Shapes(scene)[2].combined_count == 0 && known(),
          "a combination taken apart");
    ovrig_scene_redo(scene);
    Check(Shapes(scene)[2].combined_count == 2 && known(),
          "and put together again");
    ovrig_scene_redo(scene);
    Check(Shapes(scene).size() == 4 && known(), "and made again");
    const ovrig_path_id_t copyWeight =
        Id(scene, "/Asset/Rig/Shapes/Copy.inputs:weight");
    const double on = 1;
    ovrig_value_override_t held;
    std::memset(&held, 0, sizeof(held));
    held.attribute = copyWeight;
    held.values = &on;
    held.value_count = 1;
    Check(ovrig_scene_set_overrides(scene, &held, 1) == OVRIG_OK && known(),
          "and held on");
    ovrig_scene_set_overrides(scene, nullptr, 0);
    Check(ovrig_scene_pose_goal(scene, bent, 1, &goal) == OVRIG_OK &&
              goal.values[0].value == there,
          "is the same way");
    EditShape(scene, ShapeEdit(OVRIG_SHAPE_GO_TO_POSE, bent));
    Check(!known(), "a control that moves has it found anew");
    ovrig_scene_undo(scene);
    ovrig_scene_pose_weights(scene, bent, weights, 17);
    ovrig_scene_undo(scene);
    Check(Shapes(scene).size() == 3 && known(), "and it stays known then too");
    ovrig_scene_redo(scene);
    result = EditShape(scene, ShapeEdit(OVRIG_SHAPE_RENAME, bump, "Lump"));
    Check(result.prim == Id(scene, "/Asset/Rig/Shapes/Lump") &&
              Shapes(scene)[2].combined[1] == result.prim,
          "and renamed, where others name it too");
    ovrig_scene_close(scene);
}

// Where a control reads a shape, or a pose lies below their mover, the way to
// a pose is found anew after an edit of shapes as after any other: from the
// edit on that wires it so, and until one that takes it back.
void
CheckShapeRead(const std::string &file, const std::string &below,
               const std::string &offsets)
{
    ovrig_scene_t *scene = Open(file);
    // Whether the way outlasts an edit of shapes.
    const auto lasts = [&](ovrig_scene_t *of) {
        const ovrig_path_id_t bent = Id(of, "/Asset/Rig/Poses/Bent");
        const ovrig_path_id_t bump = Id(of, "/Asset/Rig/Shapes/Bump");
        float weights[17] = {};
        bool known = false;
        Check(ovrig_scene_pose_weights(of, bent, weights, 17) == OVRIG_OK &&
                  ovrig_scene_pose_known(of, bent, &known) == OVRIG_OK &&
                  known,
              "a way is known once it is found");
        EditShape(of, ShapeEdit(OVRIG_SHAPE_DUPLICATE, bump, "Copy"));
        ovrig_scene_pose_known(of, bent, &known);
        ovrig_scene_undo(of);
        return known;
    };
    Check(!lasts(scene), "not where a control reads a shape");
    const auto read = [&](std::vector<ovrig_path_id_t> from) {
        ovrig_edit_t *edit = nullptr;
        ovrig_scene_begin_edit(scene, Str("Read"), &edit);
        ovrig_edit_set_targets(edit, Id(scene, "/Asset/Rig/Upper.reads"),
                               from.data(), uint32_t(from.size()));
        Check(ovrig_edit_commit(edit) == OVRIG_OK, "it is wired");
    };
    read({Id(scene, "/Asset/Rig/Elbow.avars:rz")});
    Check(lasts(scene), "but where it reads something else");
    read({Id(scene, "/Asset/Rig/Shapes/Bump.inputs:weight")});
    Check(!lasts(scene), "and not once it reads one again");
    ovrig_scene_undo(scene);
    Check(lasts(scene), "until that is taken back");
    ovrig_scene_close(scene);
    scene = Open(below);
    Check(!lasts(scene), "nor where a pose is below their mover");
    ovrig_scene_close(scene);

    // The offsets of a sample can lie away from the mover.
    scene = Open(offsets);
    const ovrig_path_id_t bent = Id(scene, "/Asset/Rig/Poses/Bent");
    const auto scaled = [&] {
        float weights[17] = {};
        ovrig_scene_pose_weights(scene, bent, weights, 17);
        ovrig_shape_edit_t edit = ShapeEdit(
            OVRIG_SHAPE_SCALE, Id(scene, "/Asset/Rig/Shapes/Bump/Full"));
        edit.amount = 2.0f;
        EditShape(scene, edit);
        bool known = false;
        ovrig_scene_pose_known(scene, bent, &known);
        return known;
    };
    Check(scaled(), "the way outlasts an edit of those");
    ovrig_scene_undo(scene);
    bool known = false;
    Check(ovrig_scene_pose_known(scene, bent, &known) == OVRIG_OK && known,
          "and that taken back");
    read({Id(scene, "/Asset/Apart.offsets")});
    Check(!scaled(), "but not where a control reads them");
    ovrig_scene_close(scene);
}

std::vector<float>
Offsets(ovrig_scene_t *scene, ovrig_path_id_t sample, uint32_t points)
{
    std::vector<float> out(size_t(points) * 3);
    ovrig_shape_deltas_t deltas;
    if (ovrig_scene_shape_deltas(scene, sample, &deltas) == OVRIG_OK) {
        for (uint32_t i = 0; i < deltas.count; ++i) {
            std::copy_n(deltas.offsets + 3 * size_t(i), 3,
                        out.begin() + 3 * size_t(deltas.points[i]));
        }
    }
    return out;
}

// Several shapes in hand, and edits of several.
void
CheckMany(const std::string &file)
{
    ovrig_scene_t *scene = Open(file);
    const ovrig_path_id_t mesh = Id(scene, "/Asset/Strip");
    const std::string mover = "/Asset/Rig/Shapes/";
    // One for each side, off.
    EditShape(scene, ShapeEdit(OVRIG_SHAPE_CREATE, mesh, "Brow_l"));
    EditShape(scene, ShapeEdit(OVRIG_SHAPE_CREATE, mesh, "Brow_r"));
    std::vector<ovrig_shape_t> shapes = Shapes(scene);
    Check(shapes.size() == 4 && shapes[2].partner == shapes[3].prim &&
              shapes[3].partner == shapes[2].prim && shapes[2].on &&
              shapes[0].partner == OVRIG_INVALID_PATH_ID &&
              shapes[0].interpolator == Id(scene, "/Asset/Rig/Poses") &&
              shapes[1].interpolator == OVRIG_INVALID_PATH_ID,
          "a shape has its other side and its interpolator");
    std::vector<ovrig_path_id_t> samples, prims;
    for (const ovrig_shape_t &shape : shapes) {
        prims.push_back(shape.prim);
        samples.push_back(shape.samples[0].prim);
    }
    const uint32_t count = uint32_t(Points(scene, "/Asset/Strip").size() / 3);
    const auto offsets = [&]() {
        std::vector<std::vector<float>> all;
        for (const ovrig_path_id_t sample : samples) {
            all.push_back(Offsets(scene, sample, count));
        }
        return all;
    };
    const auto added = [](const std::vector<float> &now,
                          const std::vector<float> &then) {
        std::vector<float> by(now.size());
        for (size_t i = 0; i < by.size(); ++i) {
            by[i] = now[i] - then[i];
        }
        return by;
    };

    // One stroke on three, of which one is wholly on, one half and one off.
    const std::vector<ovrig_path_id_t> three = {samples[0], samples[1],
                                                samples[2]};
    ovrig_sculpt_t *sculpt = Ready(scene, Several(mesh, three));
    ovrig_sculpt_pose_t pose;
    Check(ovrig_sculpt_pose(sculpt, &pose) == OVRIG_OK &&
              pose.part_count == 3 && Near(pose.parts[0], 1, 1e-3) &&
              Near(pose.parts[1], 0.5, 1e-3) && Near(pose.parts[2], 0) &&
              pose.refused_count == 0,
          "how much of each is on is told");
    const std::vector<float> bent = Values(sculpt);
    const auto were = offsets();
    const ovrig_brush_t inflate = Brush(OVRIG_BRUSH_INFLATE, 0.8f);
    ovrig_stroke_t stroke =
        Stroke(sculpt, inflate, {At(3, 1.2, 1), At(3, 2, 1)});
    const std::vector<float> made = Values(sculpt);
    uint32_t changed = 0;
    Check(stroke.count > 10 && Land(scene, stroke) == OVRIG_OK &&
              Result(scene).max_error < 1e-3 &&
              ovrig_scene_sculpt_sync(scene, sculpt, &changed) == OVRIG_OK &&
              Apart(Values(sculpt), made) < 1e-3,
          "together they have the mesh where it was drawn");
    const auto drawn = offsets();
    const std::vector<float> by = added(drawn[0], were[0]);
    Check(Apart(by, std::vector<float>(by.size())) > 0.02 &&
              Apart(added(drawn[1], were[1]), by) < 1e-6 &&
              Apart(added(drawn[2], were[2]), by) < 1e-6 &&
              drawn[3] == were[3],
          "and each has the same offsets more, the one that is off too");
    ovrig_scene_undo(scene);
    Check(offsets() == were, "one step back");
    ovrig_scene_redo(scene);
    Check(offsets() == drawn &&
              ovrig_scene_sculpt_sync(scene, sculpt, &changed) == OVRIG_OK,
          "and one forward");

    // What each has, half erased: the mesh, and the one that is off.
    ovrig_brush_t erase = Brush(OVRIG_BRUSH_ERASE_DELTA, 50.0f);
    erase.distance = OVRIG_BRUSH_VOLUME;
    erase.hardness = 1.0f;
    erase.strength = 0.5f;
    stroke = Stroke(sculpt, erase, {At(3, 1.5, 1)});
    const std::vector<float> less = Values(sculpt);
    Check(stroke.own_count == 3 && stroke.own[2].count > 10 &&
              Land(scene, stroke) == OVRIG_OK &&
              Result(scene).touched >= stroke.own[2].count &&
              ovrig_scene_sculpt_sync(scene, sculpt, &changed) == OVRIG_OK &&
              Apart(Values(sculpt), less) < 1e-3,
          "a brush of offsets works on each one's own");
    const auto erased = offsets();
    double ratio[3] = {};
    for (size_t s = 0; s < 3; ++s) {
        double was = 0, is = 0;
        for (size_t i = 0; i < drawn[s].size(); ++i) {
            was += std::abs(drawn[s][i]);
            is += std::abs(erased[s][i]);
        }
        ratio[s] = is / was;
    }
    Check(ratio[0] < 0.9 && ratio[0] > 0.1 && Near(ratio[0], ratio[2], 1e-3) &&
              ratio[1] < 0.9,
          "and takes the same share off each");
    ovrig_scene_undo(scene);
    ovrig_scene_sculpt_sync(scene, sculpt, &changed);
    // The next one waits for what a stroke of the other kind comes to.
    stroke = Stroke(sculpt, inflate, {At(3, 1.5, 1)});
    Check(ovrig_sculpt_begin(sculpt, &erase) == OVRIG_PENDING,
          "a stroke that has yet to land is waited for");
    ovrig_scene_sculpt_sync(scene, sculpt, &changed);

    // Twice as long: seen first, and then so.
    ovrig_sculpt_change_t change;
    const std::vector<float> plain = Values(sculpt);
    bool stands = true;
    Check(ovrig_sculpt_stands(sculpt, &stands) == OVRIG_OK && !stands &&
              ovrig_sculpt_scaled(sculpt, 2.0f, nullptr, 0, &change) ==
                  OVRIG_PENDING,
          "after an edit it is measured anew, and not by who asks");
    ovrig_standing_t *again = nullptr;
    ovrig_sculpt_standing(sculpt, &again);
    std::thread([&] { ovrig_standing_find(again); }).join();
    ovrig_standing_close(again);
    Check(ovrig_sculpt_stands(sculpt, &stands) == OVRIG_OK && stands &&
              ovrig_sculpt_scaled(sculpt, 2.0f, nullptr, 0, &change) ==
                  OVRIG_OK &&
              change.count > 10 && offsets() == drawn,
          "the offsets are seen twice as long with nothing authored");
    {
        // Each point moves in a line with the factor, whatever was seen last.
        const std::vector<float> two = Values(sculpt);
        ovrig_sculpt_scaled(sculpt, 0.5f, nullptr, 0, &change);
        const std::vector<float> half = Values(sculpt);
        float off = 0.0f;
        for (size_t i = 0; i < plain.size(); ++i) {
            // 0.5 is a third of the way from 2 past 1.
            off = std::max(off, std::fabs(1.5f * plain[i] - 0.5f * two[i] -
                                          half[i]));
        }
        Check(off < 1e-4f && half != plain, "and half as long between");
        ovrig_sculpt_scaled(sculpt, 2.0f, nullptr, 0, &change);
        Check(Values(sculpt) == two, "and twice again");
    }
    const std::vector<uint32_t> moving(change.indices,
                                       change.indices + change.count);
    const uint32_t only[] = {moving[3], moving[5]};
    const std::vector<float> twice = Values(sculpt);
    ovrig_brush_sample_t sample = At(3, 1.5, 1);
    ovrig_brush_t small = inflate;
    small.radius = 0.3f;
    Check(ovrig_sculpt_begin(sculpt, &small) == OVRIG_OK &&
              ovrig_sculpt_dab(sculpt, &sample, 1, &change) == OVRIG_OK &&
              change.count > 10 &&
              ovrig_sculpt_cancel(sculpt, &change) == OVRIG_OK &&
              Values(sculpt) == plain,
          "a stroke puts them back and says so");
    ovrig_sculpt_scaled(sculpt, 2.0f, nullptr, 0, &change);
    Check(ovrig_sculpt_scaled(sculpt, 1.0f, nullptr, 0, &change) == OVRIG_OK &&
              Values(sculpt) == plain,
          "and so does once as long");
    std::vector<float> seen = plain;
    for (const uint32_t p : only) {
        std::copy_n(&twice[3 * p], 3, &seen[3 * p]);
    }
    Check(ovrig_sculpt_scaled(sculpt, 2.0f, only, 2, &change) == OVRIG_OK &&
              Values(sculpt) == seen && seen != plain,
          "of two points, only those are seen so");
    ovrig_sculpt_scaled(sculpt, 1.0f, nullptr, 0, &change);
    ovrig_shape_edit_t edit = ShapeEdit(OVRIG_SHAPE_SCALE, 0);
    edit.shapes = three.data();
    edit.shape_count = 3;
    edit.amount = 2.0f;
    ovrig_shape_result_t result = EditShape(scene, edit);
    Check(result.item_count == 3 && result.items[2].of == three[2] &&
              result.items[2].touched > 10 &&
              ovrig_scene_sculpt_sync(scene, sculpt, &changed) == OVRIG_OK &&
              Apart(Values(sculpt), twice) < 1e-4 && Apart(twice, plain) > 0.02,
          "scaled, the mesh is as it was seen");
    ovrig_scene_undo(scene);
    Check(offsets() == drawn, "in one step");

    {
        // Acts on some of the points leave the rest as they are.
        const auto some = [&](ovrig_shape_op_t op, float amount, bool add,
                              const ovrig_shape_deltas_t *given) {
            ovrig_shape_edit_t act = ShapeEdit(op, three[0]);
            act.amount = amount;
            act.flag = add;
            act.deltas = given;
            act.points = only;
            act.point_count = 2;
            EditShape(scene, act);
            const std::vector<float> all = Offsets(scene, three[0], count);
            ovrig_scene_undo(scene);
            bool rest = true;
            for (uint32_t p = 0; p < count; ++p) {
                rest = rest && (p == only[0] || p == only[1] ||
                                std::equal(&all[3 * p], &all[3 * p] + 3,
                                           &drawn[0][3 * p]));
            }
            Check(rest, "the other points keep their offsets");
            std::vector<float> two(&all[3 * only[0]], &all[3 * only[0]] + 3);
            two.insert(two.end(), &all[3 * only[1]], &all[3 * only[1]] + 3);
            return two;
        };
        std::vector<float> had(&drawn[0][3 * only[0]], &drawn[0][3 * only[0]] + 3);
        had.insert(had.end(), &drawn[0][3 * only[1]], &drawn[0][3 * only[1]] + 3);
        const std::vector<float> none(6, 0.0f);
        std::vector<float> twofold = had, given = none, added = had;
        for (float &v : twofold) {
            v *= 2.0f;
        }
        // One of the two, and one that is not of them.
        const uint32_t copied[] = {only[0], moving[7]};
        const float copy[] = {1, 2, 3, 4, 5, 6};
        const ovrig_shape_deltas_t clip = {copied, copy, 2};
        std::copy_n(copy, 3, given.begin());
        for (int i = 0; i < 3; ++i) {
            added[i] += copy[i];
        }
        Check(had != none && Apart(some(OVRIG_SHAPE_SCALE, 2.0f, false, nullptr),
                                   twofold) < 1e-6,
              "two points' offsets are scaled");
        Check(some(OVRIG_SHAPE_SCALE, 0.0f, false, nullptr) == none,
              "and taken away");
        Check(some(OVRIG_SHAPE_PASTE, 0.0f, false, &clip) == given,
              "a paste gives them what is copied, and none for what is not");
        Check(Apart(some(OVRIG_SHAPE_PASTE, 0.0f, true, &clip), added) < 1e-6,
              "and adds to them alone");
        Check(offsets() == drawn, "each in one step");
    }
    ovrig_sculpt_close(sculpt);

    // An in-between that is not in hand stays, on the mesh and in the shape.
    ovrig_shape_edit_t between = ShapeEdit(OVRIG_SHAPE_IN_BETWEEN, prims[1]);
    between.amount = 0.25f;
    const ovrig_path_id_t early = EditShape(scene, between).prim;
    Check(early != OVRIG_INVALID_PATH_ID, "an in-between is made");
    // Unlike what the whole shape is there.
    between = ShapeEdit(OVRIG_SHAPE_SCALE, early);
    between.amount = 3.0f;
    EditShape(scene, between);
    const std::vector<float> kept = Offsets(scene, early, count);
    const std::vector<ovrig_path_id_t> pair = {samples[0], samples[1]};
    ovrig_sculpt_t *part = Ready(scene, Several(mesh, pair));
    const std::vector<float> full = Values(part);
    ovrig_brush_t whole = erase;
    whole.strength = 1.0f;
    stroke = Stroke(part, whole, {At(3, 1.5, 1)});
    const std::vector<float> bare = Values(part);
    Check(Land(scene, stroke) == OVRIG_OK &&
              ovrig_scene_sculpt_sync(scene, part, &changed) == OVRIG_OK &&
              Apart(Values(part), bare) < 1e-3 && Apart(full, bare) > 0.02 &&
              Offsets(scene, early, count) == kept,
          "what is erased is what those in hand have");
    ovrig_sculpt_close(part);
    ovrig_scene_undo(scene);
    ovrig_scene_undo(scene);
    ovrig_scene_undo(scene);
    Check(offsets() == drawn, "undone");

    // Of those given, one that is none: the rest are done.
    const std::vector<ovrig_path_id_t> some = {samples[0], mesh, samples[2]};
    edit.shapes = some.data();
    edit.amount = 0.0f;
    result = EditShape(scene, edit);
    Check(result.reason.size == 0 && result.items[1].reason.size > 0 &&
              result.items[0].reason.size == 0 && result.items[0].touched == 0 &&
              offsets()[0] == were[0] && offsets()[2] == were[2] &&
              offsets()[1] == drawn[1],
          "one that cannot be cleared says so and the others are");
    ovrig_scene_undo(scene);
    edit.shapes = &some[1];
    edit.shape_count = 1;
    Check(EditShape(scene, edit).items[0].reason.size > 0 && offsets() == drawn,
          "and alone it is refused");

    // Each side gives the other what it has.
    const ovrig_path_id_t from[] = {samples[2], samples[3]};
    const ovrig_path_id_t to[] = {samples[3], samples[2]};
    edit = ShapeEdit(OVRIG_SHAPE_MIRROR, 0);
    edit.axis = 2;
    edit.flag = true;
    edit.shapes = from;
    edit.to = to;
    edit.shape_count = 2;
    result = EditShape(scene, edit);
    const auto mirrored = offsets();
    Check(result.item_count == 2 && result.items[0].prim == samples[3] &&
              mirrored[2] == were[2] &&
              Near(Apart(mirrored[3], were[3]), Apart(drawn[2], were[2]), 1e-6),
          "two shapes trade sides");
    ovrig_scene_undo(scene);

    // Off for good, a copy of each, and away.
    const auto posed = [&]() {
        ovrig_sculpt_t *seen =
            Ready(scene, Target(OVRIG_SCULPT_SHAPE, mesh, samples[0]));
        const std::vector<float> values = Values(seen);
        ovrig_sculpt_close(seen);
        return values;
    };
    const std::vector<float> lit = posed();
    const double none = 0.0;
    ovrig_value_override_t held[2];
    std::memset(held, 0, sizeof(held));
    for (int i = 0; i < 2; ++i) {
        held[i].attribute = shapes[size_t(i) + 1].weight_attr;
        held[i].values = &none;
        held[i].value_count = 1;
    }
    ovrig_scene_set_overrides(scene, held, 2);
    const std::vector<float> muted = posed();
    ovrig_scene_set_overrides(scene, nullptr, 0);
    edit = ShapeEdit(OVRIG_SHAPE_TURN, 0);
    edit.shapes = &prims[1];
    edit.shape_count = 2;
    result = EditShape(scene, edit);
    const std::vector<float> without = posed();
    Check(Apart(without, muted) < 1e-5 && Apart(without, lit) > 0.02,
          "the mesh is as with a weight of none held");
    shapes = Shapes(scene);
    Check(result.item_count == 2 && shapes.size() == 4 && shapes[0].on &&
              shapes[1].on && !shapes[2].on && !shapes[3].on &&
              shapes[2].prim == prims[1] && offsets() == drawn,
          "two are turned off, and listed last");
    edit.flag = true;
    EditShape(scene, edit);
    Check(Shapes(scene)[3].on, "and on again");
    ovrig_scene_undo(scene);
    Check(!Shapes(scene)[3].on, "undone");
    ovrig_scene_undo(scene);
    const std::string one = "One", two = "Two";
    const ovrig_str_t names[] = {Str(one), Str(two)};
    edit = ShapeEdit(OVRIG_SHAPE_DUPLICATE, 0);
    edit.shapes = prims.data();
    edit.names = names;
    edit.shape_count = 2;
    result = EditShape(scene, edit);
    Check(result.prim == Id(scene, mover + "One") &&
              result.items[1].prim == Id(scene, mover + "Two") &&
              Shapes(scene).size() == 6,
          "two are copied");
    // A combination and what it is made of, in either order.
    edit = ShapeEdit(OVRIG_SHAPE_CREATE, mesh, "Both");
    edit.shapes = &prims[2];
    edit.shape_count = 2;
    const ovrig_path_id_t both = EditShape(scene, edit).prim;
    edit = ShapeEdit(OVRIG_SHAPE_REMOVE, 0);
    const ovrig_path_id_t gone[] = {prims[2], both, prims[3]};
    edit.shapes = gone;
    edit.shape_count = 3;
    result = EditShape(scene, edit);
    Check(result.reason.size == 0 && result.items[0].reason.size == 0 &&
              result.items[0].prim == OVRIG_INVALID_PATH_ID &&
              Shapes(scene).size() == 4,
          "a combination goes with the shapes it is made of");
    ovrig_scene_undo(scene);
    Check(Shapes(scene).size() == 7, "undone in one step");
    ovrig_scene_close(scene);
}

// Edits that have the rig compiled, with nobody waiting for that.
void
CheckLater(const std::string &file)
{
    ovrig_scene_t *scene = Open(file);
    const ovrig_path_id_t mesh = Id(scene, "/Asset/Strip");
    const std::string mover = "/Asset/Rig/Shapes/";
    const ovrig_path_id_t bend = Id(scene, mover + "Bend");
    const ovrig_path_id_t bump = Id(scene, mover + "Bump");
    const auto packet = [&](std::vector<float> *points) {
        ovrig_pose_packet_t pose;
        const ovrig_status_t status = ovrig_scene_acquire_pose(scene, &pose);
        for (uint32_t i = 0; status == OVRIG_OK && i < pose.points_count; ++i) {
            const ovrig_points_span_t &span = pose.points[i];
            if (points && span.prim == mesh) {
                points->assign(span.points, span.points + 3 * span.point_count);
            }
        }
        return status;
    };
    const auto state = [&]() {
        ovrig_compile_state_t is = OVRIG_COMPILE_NONE;
        ovrig_scene_compile_state(scene, &is);
        return is;
    };
    const auto taken = [&](std::string *why = nullptr) {
        uint32_t steps = 99;
        ovrig_str_t reason{nullptr, 0};
        ovrig_scene_compiled(scene, &steps, &reason);
        if (why) {
            *why = std::string(reason.data, reason.size);
        }
        return steps;
    };
    const auto turn = [&](ovrig_path_id_t shape, bool on) {
        ovrig_shape_edit_t edit = ShapeEdit(OVRIG_SHAPE_TURN, 0);
        edit.shapes = &shape;
        edit.shape_count = 1;
        edit.flag = on;
        EditShape(scene, edit);
    };
    const auto weigh = [&](ovrig_path_id_t shape, double weight) {
        ovrig_value_override_t held;
        std::memset(&held, 0, sizeof(held));
        for (const ovrig_shape_t &one : Shapes(scene)) {
            held.attribute = one.prim == shape ? one.weight_attr
                                               : held.attribute;
        }
        held.values = &weight;
        held.value_count = 1;
        return ovrig_scene_set_overrides(scene, &held, 1);
    };
    std::vector<float> lit, muted, seen;
    packet(&lit);
    ovrig_sculpt_t *hand = Ready(
        scene,
        Target(OVRIG_SCULPT_SHAPE, mesh, Id(scene, mover + "Bend/Full")));
    weigh(bump, 0.0);
    packet(&muted);
    Check(Apart(lit, muted) > 0.1, "a weight of none held is shown");

    // A combination goes on reading a shape that is off.
    EditShape(scene, ShapeEdit(OVRIG_SHAPE_CREATE, mesh, "Left"));
    const ovrig_path_id_t with[] = {bump, Id(scene, mover + "Left")};
    ovrig_shape_edit_t both = ShapeEdit(OVRIG_SHAPE_CREATE, mesh, "Both");
    both.shapes = with;
    both.shape_count = 2;
    EditShape(scene, both);
    ovrig_scene_set_overrides(scene, nullptr, 0);
    ovrig_value_override_t off[8];
    uint32_t offs = 0;
    Check(ovrig_scene_shapes_off(scene, &bump, 1, nullptr, 0, &offs) ==
                  OVRIG_OK &&
              offs > 1 && offs <= 8 &&
              ovrig_scene_shapes_off(scene, &bump, 1, off, 8, &offs) ==
                  OVRIG_OK,
          "it is found what to hold");
    Check(ovrig_scene_set_overrides(scene, off, offs) == OVRIG_OK &&
              packet(&seen) == OVRIG_OK && Apart(seen, muted) < 1e-5,
          "and that shows the shape gone");
    std::vector<float> gone;
    ovrig_scene_set_overrides(scene, nullptr, 0);
    turn(bump, false);
    Check(packet(&gone) == OVRIG_OK && Apart(gone, seen) < 1e-6,
          "as the edit does");
    for (int i = 0; i < 3; ++i) {
        ovrig_scene_undo(scene);
    }
    weigh(bump, 0.0);
    packet(&seen);

    // Off, as it is let go of: what was held stays on show.
    bool started = false;
    ovrig_scene_evaluate_later(scene);
    ovrig_scene_set_overrides(scene, nullptr, 0);
    turn(bump, false);
    Check(state() == OVRIG_COMPILE_NONE, "a commit begins no compile");
    Check(ovrig_scene_compile(scene, &started) == OVRIG_OK && started &&
              state() != OVRIG_COMPILE_NONE,
          "it is compiled on a thread of its own");
    Check(packet(nullptr) == OVRIG_PENDING, "with the picture as it was");
    std::vector<ovrig_shape_t> shapes = Shapes(scene);
    Check(shapes.size() == 2 && shapes[0].prim == bend && !shapes[1].on,
          "and the list as it is now");
    ovrig_pose_packet_t aside;
    float weights[3];
    Check(ovrig_scene_pose_at(scene, 5.0, &aside) == OVRIG_PENDING &&
              ovrig_scene_pose_weights(scene,
                                       Id(scene, "/Asset/Rig/Poses/Bent"),
                                       weights, 3) == OVRIG_PENDING,
          "another pose has to wait");
    uint32_t changed = 0;
    Check(ovrig_scene_sculpt_sync(scene, hand, &changed) == OVRIG_OK,
          "the mesh in hand stays there");
    ovrig_sculpt_t *next =
        Ready(scene, Target(OVRIG_SCULPT_SHAPE, mesh,
                            Id(scene, mover + "Bump/Full")));
    Check(next != nullptr, "and another can be taken up");
    ovrig_sculpt_close(next);
    Check(ovrig_scene_set_overrides(scene, nullptr, 0) == OVRIG_OK &&
              weigh(bump, 0.3) == OVRIG_OK,
          "what is held meanwhile is kept");
    Check(taken() == 0 && state() == OVRIG_COMPILE_NONE &&
              packet(&seen) == OVRIG_OK && Apart(seen, muted) < 1e-5,
          "then it is posed, and a weight of a shape that is off does "
          "nothing");
    ovrig_scene_set_overrides(scene, nullptr, 0);

    // What is held changes with the edit it is for: the first pose there is
    // has both.
    turn(bump, true);
    packet(&seen);
    Check(Apart(seen, lit) < 1e-5, "it is on again");
    const auto hold = [&](bool next, double first, double second) {
        const double values[2] = {first, second};
        ovrig_value_override_t held[2];
        std::memset(held, 0, sizeof(held));
        held[0].attribute = Id(scene, mover + "Bump.inputs:weight");
        held[1].attribute = Id(scene, mover + "Twin.inputs:weight");
        for (int i = 0; i < 2; ++i) {
            held[i].values = &values[i];
            held[i].value_count = 1;
        }
        const uint32_t count = second < 0.0 ? (first < 0.0 ? 0 : 1) : 2;
        return next ? ovrig_scene_hold_next(scene, held, count)
                    : ovrig_scene_set_overrides(scene, held, count);
    };
    const auto land = [&]() {
        std::vector<float> points;
        ovrig_scene_compile(scene, &started);
        Check(taken() == 0 && packet(&points) == OVRIG_OK, "it is posed");
        return points;
    };
    const std::string twin = "Twin";
    const ovrig_str_t called = Str(twin);
    const auto copy = [&]() {
        ovrig_shape_edit_t edit = ShapeEdit(OVRIG_SHAPE_DUPLICATE, 0);
        edit.shapes = &bump;
        edit.names = &called;
        edit.shape_count = 1;
        EditShape(scene, edit);
    };
    ovrig_scene_evaluate_later(scene);
    copy();
    Check(hold(true, 0.0, 1.0) == OVRIG_OK, "its weight is there to hold");
    std::vector<float> copied = land();
    ovrig_scene_set_overrides(scene, nullptr, 0);
    packet(&seen);
    Check(hold(false, 0.0, 1.0) == OVRIG_OK && packet(&seen) == OVRIG_OK &&
              Apart(copied, seen) < 1e-6 && Apart(copied, muted) > 0.1,
          "a copy is there in place of the shape at once");
    ovrig_scene_evaluate_later(scene);
    ovrig_scene_undo(scene);
    Check(Apart(land(), muted) < 1e-5,
          "what is not told stays held, the shape hidden for its copy too");
    ovrig_scene_set_overrides(scene, nullptr, 0);
    ovrig_scene_evaluate_later(scene);
    ovrig_scene_redo(scene);
    hold(true, 0.0, 1.0);
    Check(Apart(land(), copied) < 1e-6, "a redo has the copy held");
    ovrig_scene_evaluate_later(scene);
    ovrig_scene_undo(scene);
    hold(true, -1.0, -1.0);
    Check(Apart(land(), lit) < 1e-5, "and an undo the shape on");
    ovrig_scene_evaluate_later(scene);
    hold(true, 0.0, 1.0);
    Check(Apart(land(), muted) < 1e-5,
          "with no edit it is held too, but for what is not there");
    ovrig_scene_set_overrides(scene, nullptr, 0);
    turn(bump, false);
    packet(&seen);

    // Several, undone in part, are compiled once.
    uint64_t before = 0, after = 0;
    ovrig_scene_layout_stamp(scene, &before);
    ovrig_scene_evaluate_later(scene);
    turn(bump, true);
    EditShape(scene, ShapeEdit(OVRIG_SHAPE_CREATE, mesh, "New"));
    EditShape(scene, ShapeEdit(OVRIG_SHAPE_CREATE, mesh, "Newer"));
    ovrig_scene_undo(scene);
    ovrig_scene_compile(scene, &started);
    Check(started && Shapes(scene).size() == 3, "all are there at once");
    while (state() != OVRIG_COMPILE_DONE) {
        std::this_thread::yield();
    }
    Check(packet(nullptr) == OVRIG_PENDING, "done, it is not evaluated here");
    Check(taken() == 0 && packet(&seen) == OVRIG_OK && Apart(seen, lit) < 1e-5,
          "and the mesh is as before");
    ovrig_scene_layout_stamp(scene, &after);
    Check(before != after, "what was read of the rig is stale");

    // Writing waits for the compile, and nothing is lost.
    ovrig_scene_evaluate_later(scene);
    ovrig_scene_undo(scene);
    ovrig_scene_undo(scene);
    ovrig_scene_compile(scene, &started);
    Check(started && ovrig_scene_undo(scene) == OVRIG_OK &&
              state() == OVRIG_COMPILE_NONE && Shapes(scene).size() == 2 &&
              packet(&seen) == OVRIG_OK && Apart(seen, lit) < 1e-5,
          "an undo ends it");
    ovrig_scene_evaluate_later(scene);
    ovrig_scene_redo(scene);
    ovrig_scene_compile(scene, &started);
    Check(started && taken() == 0 &&
              ovrig_scene_compile(scene, &started) == OVRIG_OK && !started,
          "and it is compiled once");
    ovrig_scene_undo(scene);

    // A step the rig does not evaluate with is taken back: here a shape, and
    // all that the rig has put away.
    ovrig_scene_evaluate_later(scene);
    turn(bump, false);
    ovrig_edit_t *edit = nullptr;
    ovrig_scene_begin_edit(scene, Str("Break"), &edit);
    ovrig_shape_edit_t made = ShapeEdit(OVRIG_SHAPE_CREATE, mesh, "Refused");
    ovrig_edit_shape(edit, &made);
    for (const char *const part :
         {"Upper", "Elbow", "Arm", "Chain", "Skin", "Shapes", "Poses"}) {
        ovrig_edit_set_active(
            edit, Id(scene, std::string("/Asset/Rig/") + part), false);
    }
    Check(ovrig_edit_commit(edit) == OVRIG_OK, "it is not known yet");
    ovrig_scene_compile(scene, &started);
    std::string why;
    const uint32_t back = taken(&why);
    Check(back == 1 && why.find("does not evaluate") != std::string::npos &&
              Shapes(scene).size() == 2 && !Shapes(scene)[1].on,
          "the last is taken back, and why is told");
    Check(taken() == 0 && packet(&seen) == OVRIG_OK &&
              Apart(seen, muted) < 1e-5,
          "once, and the one before it stays");
    ovrig_scene_undo(scene);
    Check(packet(&seen) == OVRIG_OK && Apart(seen, lit) < 1e-5,
          "and is the next to undo");

    // A deformer turned off and on again compiles nothing.
    const ovrig_path_id_t blend = Id(scene, "/Asset/Rig/Shapes");
    for (const bool on : {false, true}) {
        ovrig_scene_evaluate_later(scene);
        Check(ovrig_scene_set_deformers_enabled(scene, &blend, &on, 1) ==
                      OVRIG_OK &&
                  ovrig_scene_compile(scene, &started) == OVRIG_OK &&
                  !started && taken() == 0 && packet(&seen) == OVRIG_OK &&
                  (Apart(seen, lit) < 1e-5) == on,
              "a deformer is switched where the edit lands");
    }

    // A stroke on a shape just made, held at full weight, while its rig is
    // compiled: drawn at once, and landed when that is over.
    ovrig_scene_set_overrides(scene, nullptr, 0);
    packet(&seen);
    ovrig_scene_evaluate_later(scene);
    EditShape(scene, ShapeEdit(OVRIG_SHAPE_CREATE, mesh, "Fresh"));
    ovrig_scene_compile(scene, &started);
    const ovrig_path_id_t fresh = Id(scene, mover + "Fresh");
    Check(started && weigh(fresh, 1.0) == OVRIG_OK, "a weight is held for it");
    std::vector<ovrig_path_id_t> samples;
    for (const ovrig_shape_t &one : Shapes(scene)) {
        if (one.prim == fresh && one.sample_count) {
            samples.push_back(one.samples[0].prim);
        }
    }
    ovrig_sculpt_t *drawn =
        Ready(scene, Target(OVRIG_SCULPT_SHAPE, mesh,
                            samples.empty() ? OVRIG_INVALID_PATH_ID
                                            : samples[0]));
    Check(drawn != nullptr, "it is there to draw on");
    if (drawn) {
        const size_t middle = Values(drawn).size() / 6;
        const std::vector<float> flat = Values(drawn);
        const ovrig_stroke_t stroke = Stroke(
            drawn, Brush(OVRIG_BRUSH_INFLATE, 1.5f),
            {At(flat[3 * middle], flat[3 * middle + 1], flat[3 * middle + 2])});
        const std::vector<float> pulled = Values(drawn);
        Check(stroke.count > 0 && Apart(pulled, flat) > 1e-3,
              "a stroke moves it");
        Check(taken() == 0 && Land(scene, stroke) == OVRIG_OK,
              "and lands on it");
        Check(packet(&seen) == OVRIG_OK && Apart(seen, pulled) < 1e-3,
              "where it was drawn");
        ovrig_scene_undo(scene);
        ovrig_sculpt_close(drawn);
    }
    ovrig_scene_set_overrides(scene, nullptr, 0);
    ovrig_scene_undo(scene);

    // Closed in the middle.
    ovrig_scene_evaluate_later(scene);
    turn(bump, false);
    ovrig_scene_compile(scene, &started);
    ovrig_sculpt_close(hand);
    ovrig_scene_close(scene);
}

double
Ms(std::chrono::steady_clock::time_point since)
{
    return std::chrono::duration<double, std::milli>(
               std::chrono::steady_clock::now() - since)
        .count();
}

// What each part costs on a sheet of n by n points. No limits: a clock on a
// busy machine is no test.
void
Measure(ovrig_scene_t *scene, int n)
{
    using Clock = std::chrono::steady_clock;
    const double middle = (n - 1) / 2.0;
    const std::vector<uint32_t> one = {1}, four = {1, 2, 3, 4};
    for (int which = 0; which < 4; ++which) {
        const bool points = which < 2;
        const ovrig_sculpt_desc_t desc =
            points ? Target(OVRIG_SCULPT_POINTS, Id(scene, "/Plain"))
                   : Several(Id(scene, "/Asset/Rig/Skin"),
                             which == 2 ? one : four);
        ovrig_sculpt_t *sculpt = nullptr;
        auto t = Clock::now();
        ovrig_scene_sculpt_open(scene, &desc, &sculpt);
        const double open = Ms(t);
        t = Clock::now();
        ovrig_sculpt_prepare(sculpt);
        const double prepare = Ms(t);
        // Forty points of reach: about five thousand of them.
        const double unit = points ? 2.0 : 1.0;
        ovrig_brush_t brush = Brush(
            points ? OVRIG_BRUSH_INFLATE : OVRIG_BRUSH_ADD, float(40 * unit));
        brush.distance = which ? OVRIG_BRUSH_SURFACE : OVRIG_BRUSH_VOLUME;
        const auto at = [&](double along) {
            return points ? At(2 * (middle + along), 10, 2 * middle)
                          : At(0, middle + along, middle);
        };
        t = Clock::now();
        ovrig_sculpt_begin(sculpt, &brush);
        const double begin = Ms(t);
        std::vector<double> dabs;
        size_t most = 0;
        for (int i = 0; i < 21; ++i) {
            const ovrig_brush_sample_t sample = at(10.0 * (i - 10));
            ovrig_sculpt_change_t change;
            t = Clock::now();
            ovrig_sculpt_dab(sculpt, &sample, 1, &change);
            dabs.push_back(Ms(t));
            most = std::max(most, size_t(change.count));
        }
        ovrig_stroke_t stroke;
        t = Clock::now();
        ovrig_sculpt_end(sculpt, &stroke, nullptr);
        const double end = Ms(t);
        t = Clock::now();
        const ovrig_status_t landed = Land(scene, stroke);
        const double land = Ms(t);
        uint32_t changed = 0;
        ovrig_pose_packet_t pose;
        t = Clock::now();
        ovrig_scene_acquire_pose(scene, &pose);
        const double evaluate = Ms(t);
        ovrig_scene_release_pose(scene, &pose);
        t = Clock::now();
        ovrig_scene_sculpt_sync(scene, sculpt, &changed);
        const double sync = Ms(t);
        std::sort(dabs.begin(), dabs.end());
        std::printf("%s, %d points: open %.2f ms, prepare %.1f, begin %.3f, "
                    "a dab of %zu points %.2f (worst %.2f), end %.2f, commit "
                    "%.1f of %u points (%s), pose %.1f, sync %.2f\n",
                    points       ? which ? "points, along" : "points, straight"
                    : which == 2 ? "influence"
                                 : "four influences",
                    n * n, open, prepare,
                    begin, most, dabs[dabs.size() / 2], dabs.back(), end, land,
                    stroke.count, landed == OVRIG_OK ? "landed" : "refused",
                    evaluate, sync);
        ovrig_sculpt_close(sculpt);
    }
}

// The same for a shape on a strip of n by n points, with a stroke where the
// strip stands up.
void
MeasureShape(ovrig_scene_t *scene, int n)
{
    using Clock = std::chrono::steady_clock;
    const ovrig_path_id_t mesh = Id(scene, "/Asset/Strip");
    std::vector<ovrig_path_id_t> samples = {
        Id(scene, "/Asset/Rig/Shapes/Bend/Full")};
    // Three times with one shape and then with five.
    for (int round = 0; round < 6; ++round) {
        for (int i = 0; round == 3 && i < 4; ++i) {
            const std::string name = "More" + std::to_string(i);
            EditShape(scene, ShapeEdit(OVRIG_SHAPE_CREATE, mesh, name.c_str()));
            samples.push_back(Shapes(scene).back().samples[0].prim);
        }
        const ovrig_sculpt_desc_t desc = Several(mesh, samples);
        const double angle = 90 - round;
        Bend(scene, &angle);
        ovrig_pose_packet_t packet;
        ovrig_scene_acquire_pose(scene, &packet);
        ovrig_scene_release_pose(scene, &packet);
        ovrig_sculpt_t *sculpt = nullptr;
        auto t = Clock::now();
        ovrig_scene_sculpt_open(scene, &desc, &sculpt);
        const double open = Ms(t);
        t = Clock::now();
        std::thread([sculpt] {
            ovrig_sculpt_prepare(sculpt);
            FindStanding(sculpt);
        }).join();
        const double prepare = Ms(t);
        ovrig_sculpt_pose_t pose{};
        ovrig_sculpt_pose(sculpt, &pose);
        ovrig_brush_t brush = Brush(OVRIG_BRUSH_INFLATE, 0.44f);
        brush.strength = 0.2f;
        t = Clock::now();
        ovrig_sculpt_begin(sculpt, &brush);
        const double begin = Ms(t);
        std::vector<double> dabs;
        size_t most = 0;
        for (int i = 0; i < 9; ++i) {
            const ovrig_brush_sample_t sample = At(3, 1.0 + 0.11 * i, 1);
            ovrig_sculpt_change_t change;
            t = Clock::now();
            ovrig_sculpt_dab(sculpt, &sample, 1, &change);
            dabs.push_back(Ms(t));
            most = std::max(most, size_t(change.count));
        }
        std::sort(dabs.begin(), dabs.end());
        ovrig_stroke_t stroke;
        t = Clock::now();
        ovrig_sculpt_end(sculpt, &stroke, nullptr);
        const double end = Ms(t);
        t = Clock::now();
        const ovrig_status_t landed = Land(scene, stroke);
        const double land = Ms(t);
        const ovrig_sculpt_result_t result = Result(scene);
        t = Clock::now();
        ovrig_scene_acquire_pose(scene, &packet);
        const double evaluate = Ms(t);
        ovrig_scene_release_pose(scene, &packet);
        uint32_t changed = 0;
        t = Clock::now();
        ovrig_scene_sculpt_sync(scene, sculpt, &changed);
        const double sync = Ms(t);
        ovrig_firing_shape_t firing[4];
        t = Clock::now();
        ovrig_scene_firing(scene, mesh, nullptr, 0, firing, 4, &changed);
        std::printf("%zu shapes, %d points: open %.2f ms, prepare %.1f (%.1f of it "
                    "the pose), begin %.3f, a dab of %zu points %.2f (worst "
                    "%.2f), end %.2f, commit %.1f of %u points (%s, error "
                    "%.1e), pose %.1f, sync %.2f, firing %.2f\n",
                    samples.size(), n * n, open, prepare, 1e3 * pose.seconds, begin, most,
                    dabs[dabs.size() / 2], dabs.back(), end, land, stroke.count,
                    landed == OVRIG_OK ? "landed" : "refused",
                    result.max_error, evaluate, sync, Ms(t));
        ovrig_sculpt_close(sculpt);
    }
}

} // namespace

// An edit of the shapes has the rig that is kept for them take it in as the
// scene's own does, and nothing of that is still under way when it is undone.
void
CheckBeside(const std::string &file)
{
    ovrig_scene_t *scene = Open(file);
    const ovrig_path_id_t mesh = Id(scene, "/Asset/Strip");
    const ovrig_brush_t inflate = Brush(OVRIG_BRUSH_INFLATE, 0.8f);
    Check(ReadyAhead(scene, mesh), "the rig is kept");
    for (int round = 0; round < 25; ++round) {
        const ovrig_shape_result_t made =
            EditShape(scene, ShapeEdit(OVRIG_SHAPE_CREATE, mesh, "Made"));
        Check(made.reason.size == 0 && !ReadyAhead(scene, mesh),
              "it has the new shape once the edit has landed");
        if (round % 5 == 0) {
            // On a pose of its own the shape is on, and takes a stroke.
            ovrig_scene_undo(scene);
            Check(ReadyAhead(scene, mesh), "an undo is taken in after");
            const double bend = 40;
            Bend(scene, &bend);
            EditShape(scene,
                      ShapeEdit(OVRIG_SHAPE_CREATE_AT_POSE, mesh, "Posed"));
            const std::vector<ovrig_shape_t> shapes = Shapes(scene);
            Check(shapes.size() == 3 && !ReadyAhead(scene, mesh),
                  "nor for a shape at a pose");
            std::vector<float> values[2];
            for (std::vector<float> &out : values) {
                ovrig_sculpt_t *sculpt = Ready(
                    scene, Target(OVRIG_SCULPT_SHAPE, mesh,
                                  shapes.back().samples[0].prim));
                Stroke(sculpt, inflate, {At(4.5, 0.87, 1)});
                out = Values(sculpt);
                ovrig_sculpt_close(sculpt);
                // The second time on a rig that was compiled for it alone.
                DoneWithShapes(scene);
            }
            Check(!values[0].empty() && values[0].size() == values[1].size() &&
                      Apart(values[0], values[1]) < 1e-6,
                  "a stroke is what it is on a rig opened after");
            Bend(scene, nullptr);
            ReadyAhead(scene, mesh);
        }
        Check(ovrig_scene_undo(scene) == OVRIG_OK &&
                  Shapes(scene).size() == 2 && ReadyAhead(scene, mesh),
              "undone, and taken in");
    }
    ovrig_scene_close(scene);
}

// An edit that comes while a mesh's shapes are made ready has that dropped and
// does not wait for it. The edit is whole, and so are the shapes after.
void
CheckDropped(const std::string &file)
{
    using Clock = std::chrono::steady_clock;
    ovrig_scene_t *scene = Open(file);
    if (!scene) {
        Check(false, "the strip opens to be edited beside a compile");
        return;
    }
    const std::string untouched = LayerText(scene, file);
    const ovrig_path_id_t mesh = Id(scene, "/Asset/Strip"),
                          turned = Id(scene, "/Asset/Rig/Elbow.avars:rz"),
                          full = Id(scene, "/Asset/Rig/Shapes/Bend/Full");
    const auto sculpted = [&] {
        ovrig_sculpt_t *sculpt =
            Ready(scene, Target(OVRIG_SCULPT_SHAPE, mesh, full));
        Stroke(sculpt, Brush(OVRIG_BRUSH_INFLATE, 0.8f), {At(3, 1.1, 1)});
        const std::vector<float> made = Values(sculpt);
        ovrig_sculpt_close(sculpt);
        return made;
    };
    // How long it takes when nobody comes, at best.
    double whole = 1e9;
    for (int i = 0; i < 3; ++i) {
        const auto t = Clock::now();
        Check(ReadyAhead(scene, mesh), "the shapes are made ready");
        whole = std::min(whole, Ms(t));
        DoneWithShapes(scene);
    }
    const std::vector<float> first = sculpted();
    DoneWithShapes(scene);
    bool landed = true;
    double angle = 0;
    std::vector<double> waits;
    const auto middle = [](std::vector<double> all) {
        std::sort(all.begin(), all.end());
        return all[all.size() / 2];
    };
    for (int round = 0; round < 60; ++round) {
        ovrig_standing_t *standing = nullptr;
        ovrig_scene_shapes_ahead(scene, mesh, &standing);
        std::thread ahead([standing] {
            if (standing) {
                ovrig_standing_find(standing);
                ovrig_standing_close(standing);
            }
        });
        // From before it has begun to when it is all but done.
        std::this_thread::sleep_for(
            std::chrono::duration<double, std::milli>(whole * round / 60));
        angle += 0.5;
        ovrig_edit_t *edit = nullptr;
        const auto t = Clock::now();
        landed &= ovrig_scene_begin_edit(scene, Str("Turn"), &edit) == OVRIG_OK &&
                  ovrig_edit_set_doubles(edit, turned, kNan, &angle, 1) ==
                      OVRIG_OK &&
                  ovrig_edit_commit(edit) == OVRIG_OK;
        if (round >= 6 && round < 30) {
            // The rest took most of it still.
            waits.push_back(Ms(t));
        }
        landed &= ovrig_scene_undo(scene) == OVRIG_OK;
        ahead.join();
        DoneWithShapes(scene);
    }
    const double wait = middle(waits);
    std::printf("made ready in %.1f ms, an edit beside it takes %.1f\n", whole,
                wait);
    Check(landed, "edits land while the shapes are made ready");
    Check(wait < whole / 3, "and do not wait for them");
    Check(ReadyAhead(scene, mesh), "what was dropped is there to do");
    const std::vector<float> after = sculpted();
    Check(!first.empty() && after.size() == first.size() &&
              Apart(after, first) < 1e-6,
          "and a shape stands as if none had been");
    // The same with a shape in hand, whose own worker compiles: it begins
    // again after each edit. A stroke is drawn meanwhile, and one that lands
    // does not have what it waits for dropped.
    const auto turn = [&] {
        angle += 0.5;
        ovrig_edit_t *edit = nullptr;
        return ovrig_scene_begin_edit(scene, Str("Turn"), &edit) == OVRIG_OK &&
               ovrig_edit_set_doubles(edit, turned, kNan, &angle, 1) ==
                   OVRIG_OK &&
               ovrig_edit_commit(edit) == OVRIG_OK &&
               ovrig_scene_undo(scene) == OVRIG_OK;
    };
    bool found = true, same = true;
    std::vector<double> held;
    for (int round = 0; round < 12; ++round) {
        DoneWithShapes(scene);
        const ovrig_sculpt_desc_t of = Target(OVRIG_SCULPT_SHAPE, mesh, full);
        ovrig_sculpt_t *sculpt = nullptr;
        landed &= ovrig_scene_sculpt_open(scene, &of, &sculpt) == OVRIG_OK;
        std::thread([sculpt] { ovrig_sculpt_prepare(sculpt); }).join();
        std::thread finding([sculpt] { FindStanding(sculpt); });
        std::this_thread::sleep_for(
            std::chrono::duration<double, std::milli>(whole * round / 24));
        if (round % 2 == 0) {
            const auto t = Clock::now();
            landed &= turn();
            held.push_back(Ms(t));
        }
        const ovrig_stroke_t stroke =
            Stroke(sculpt, Brush(OVRIG_BRUSH_INFLATE, 0.8f), {At(3, 1.1, 1)});
        const std::vector<float> made = Values(sculpt);
        same &= made.size() == first.size() && Apart(made, first) < 1e-6;
        landed &= Land(scene, stroke) == OVRIG_OK &&
                  ovrig_scene_undo(scene) == OVRIG_OK;
        finding.join();
        ovrig_sculpt_pose_t pose;
        found &= ovrig_sculpt_pose(sculpt, &pose) == OVRIG_OK;
        ovrig_sculpt_close(sculpt);
    }
    std::printf("a turn and its undo beside a shape taken in hand: %.1f ms\n",
                middle(held));
    Check(middle(held) < whole / 3, "neither waits for the brush's compile");
    Check(landed && same, "a stroke lands whatever came between");
    Check(found, "and how the shape stands is found all the same");
    Check(LayerText(scene, file) == untouched, "with nothing left behind");
    ovrig_scene_close(scene);
    // Nor do a save and the close of the file, which also ends the search.
    std::vector<double> saves, closes;
    bool saved = true;
    for (int round = 0; round < 9; ++round) {
        ovrig_scene_t *again = Open(file);
        const ovrig_sculpt_desc_t of =
            Target(OVRIG_SCULPT_SHAPE, Id(again, "/Asset/Strip"),
                   Id(again, "/Asset/Rig/Shapes/Bend/Full"));
        ovrig_sculpt_t *sculpt = nullptr;
        ovrig_standing_t *standing = nullptr;
        saved &= ovrig_scene_sculpt_open(again, &of, &sculpt) == OVRIG_OK;
        std::thread([sculpt] { ovrig_sculpt_prepare(sculpt); }).join();
        ovrig_sculpt_standing(sculpt, &standing);
        std::thread finding([standing] {
            ovrig_standing_find(standing);
            ovrig_standing_close(standing);
        });
        std::this_thread::sleep_for(
            std::chrono::duration<double, std::milli>(whole / 4));
        auto t = Clock::now();
        if (round % 2 == 0) {
            const std::string copy = file + ".beside.usda";
            saved &= ovrig_scene_export_root(again, Str(copy), Str(file)) ==
                     OVRIG_OK;
            saves.push_back(Ms(t));
            std::remove(copy.c_str());
            t = Clock::now();
        }
        ovrig_sculpt_close(sculpt);
        ovrig_scene_close(again);
        if (round % 2) {
            closes.push_back(Ms(t));
        }
        finding.join();
    }
    std::printf("beside it a save takes %.1f ms and closing the file %.1f\n",
                middle(saves), middle(closes));
    Check(saved, "a file is saved and closed while a brush's rig compiles");
}

// The rig of a shape in hand is a copy of the scene's, made by the thread that
// has the scene, a little in each frame. The shape stands as on one that was
// compiled, whatever is edited, undone or drawn while the copy is on its way.
void
CheckCopied(const std::string &file)
{
    using Clock = std::chrono::steady_clock;
    ovrig_scene_t *scene = Open(file);
    if (!scene) {
        Check(false, "the strip opens to have its rig copied");
        return;
    }
    const std::string untouched = LayerText(scene, file);
    const ovrig_path_id_t mesh = Id(scene, "/Asset/Strip"),
                          turned = Id(scene, "/Asset/Rig/Elbow.avars:rz"),
                          full = Id(scene, "/Asset/Rig/Shapes/Bend/Full");
    const ovrig_sculpt_desc_t of = Target(OVRIG_SCULPT_SHAPE, mesh, full);
    const auto drawn = [&](ovrig_sculpt_t *sculpt, ovrig_stroke_t *stroke) {
        *stroke =
            Stroke(sculpt, Brush(OVRIG_BRUSH_INFLATE, 0.8f), {At(3, 1.1, 1)});
        return Values(sculpt);
    };
    ovrig_stroke_t stroke;
    ovrig_sculpt_t *sculpt = Ready(scene, of);
    const std::vector<float> compiled = drawn(sculpt, &stroke);
    Check(Land(scene, stroke) == OVRIG_OK, "a stroke lands on a compiled rig");
    const std::string told = LayerText(scene, file);
    Check(ovrig_scene_undo(scene) == OVRIG_OK, "and is undone");
    ovrig_sculpt_close(sculpt);
    DoneWithShapes(scene);

    const auto stands = [&] {
        ovrig_sculpt_pose_t pose;
        return ovrig_sculpt_pose(sculpt, &pose) == OVRIG_OK;
    };
    const auto step = [&] {
        ovrig_copy_state_t state = OVRIG_COPY_REFUSED;
        Check(ovrig_scene_shapes_copy(scene, mesh, 1.0, &state) == OVRIG_OK,
              "the rig is copied a little");
        return state;
    };
    double angle = 0, slowest = 0;
    bool waited = true, same = true, landed = true, found = true;
    // 0: the copy is there before the shape is. 1: it is made for the hand. 2:
    // an edit and its undo come while it is. 3: the stroke lands before it is.
    // 4: the shape is put away again.
    for (int round = 0; round < 25; ++round) {
        const int how = round % 5;
        ovrig_copy_state_t state = step();
        for (int frame = 0; how == 0 && frame < 5000 &&
                            state != OVRIG_COPY_MADE;
             ++frame) {
            std::this_thread::sleep_for(std::chrono::milliseconds(1));
            state = step();
        }
        ovrig_scene_sculpt_open(scene, &of, &sculpt);
        std::thread([&] { ovrig_sculpt_prepare(sculpt); }).join();
        ovrig_standing_t *standing = nullptr;
        ovrig_sculpt_standing(sculpt, &standing);
        std::thread finding([standing] {
            ovrig_standing_find(standing);
            ovrig_standing_close(standing);
        });
        if (how == 4) {
            ovrig_sculpt_close(sculpt);
            finding.join();
            DoneWithShapes(scene);
            continue;
        }
        if (how == 1 && round < 10) {
            // Nobody copies, so it waits and does not compile.
            std::this_thread::sleep_for(std::chrono::milliseconds(200));
            waited &= !stands();
        }
        for (int frame = 0; how != 3 && frame < 5000 && !stands(); ++frame) {
            const auto t = Clock::now();
            step();
            slowest = std::max(slowest, Ms(t));
            if (how == 2 && frame < 60 && frame % 20 == round % 20) {
                angle += 0.5;
                ovrig_edit_t *edit = nullptr;
                landed &=
                    ovrig_scene_begin_edit(scene, Str("Turn"), &edit) ==
                        OVRIG_OK &&
                    ovrig_edit_set_doubles(edit, turned, kNan, &angle, 1) ==
                        OVRIG_OK &&
                    ovrig_edit_commit(edit) == OVRIG_OK &&
                    ovrig_scene_undo(scene) == OVRIG_OK;
            }
            std::this_thread::sleep_for(std::chrono::milliseconds(1));
        }
        const std::vector<float> made = drawn(sculpt, &stroke);
        same &= made.size() == compiled.size() && Apart(made, compiled) < 1e-6;
        landed &= Land(scene, stroke) == OVRIG_OK;
        same &= LayerText(scene, file) == told;
        landed &= ovrig_scene_undo(scene) == OVRIG_OK;
        finding.join();
        found &= stands();
        ovrig_sculpt_close(sculpt);
        DoneWithShapes(scene);
    }
    std::printf("the slowest step of a copy: %.1f ms\n", slowest);
    Check(waited, "a shape in hand waits for the copy of its rig");
    Check(found, "and is found to stand once that is there");
    Check(landed, "strokes and edits land while a rig is copied");
    Check(same, "and write what they do on one that was compiled");
    Check(LayerText(scene, file) == untouched, "with nothing left behind");
    ovrig_scene_close(scene);
}

// A shape is put down after a stroke that landed, and its rig let go of on a
// thread while the scene is edited and undone. What it held is freed beside
// that. Another is taken in hand at once and stands as the first one did.
void
CheckPutDown(const std::string &file)
{
    ovrig_scene_t *scene = Open(file);
    if (!scene) {
        Check(false, "the strip opens to put its shape down");
        return;
    }
    const std::string untouched = LayerText(scene, file);
    const ovrig_path_id_t mesh = Id(scene, "/Asset/Strip"),
                          turned = Id(scene, "/Asset/Rig/Elbow.avars:rz"),
                          full = Id(scene, "/Asset/Rig/Shapes/Bend/Full");
    std::vector<float> first;
    bool same = true, landed = true, gone = true;
    double angle = 0;
    for (int round = 0; round < 100; ++round) {
        ovrig_sculpt_t *sculpt =
            Ready(scene, Target(OVRIG_SCULPT_SHAPE, mesh, full));
        ovrig_stroke_t stroke =
            Stroke(sculpt, Brush(OVRIG_BRUSH_INFLATE, 0.8f), {At(3, 1.1, 1)});
        landed &= stroke.count > 10 && Land(scene, stroke) == OVRIG_OK;
        const std::vector<float> made = Values(sculpt);
        if (first.empty()) {
            first = made;
        }
        same &= made.size() == first.size() && Apart(made, first) < 1e-6;
        ovrig_sculpt_close(sculpt);
        ovrig_standing_t *standing = nullptr;
        gone &= ovrig_scene_shapes_done(scene, &standing) == OVRIG_OK &&
                standing != nullptr;
        // Now and then the edit comes first and lets go of it itself.
        std::thread letting([standing, round] {
            if (round % 3) {
                ovrig_standing_find(standing);
            }
            ovrig_standing_close(standing);
        });
        for (int n = 0; n < 5; ++n) {
            ovrig_edit_t *edit = nullptr;
            angle += 0.5;
            landed &=
                ovrig_scene_begin_edit(scene, Str("Turn"), &edit) == OVRIG_OK &&
                ovrig_edit_set_doubles(edit, turned, kNan, &angle, 1) ==
                    OVRIG_OK &&
                ovrig_edit_commit(edit) == OVRIG_OK &&
                ovrig_scene_undo(scene) == OVRIG_OK;
        }
        letting.join();
        landed &= ovrig_scene_undo(scene) == OVRIG_OK; // the stroke
    }
    Check(gone, "a mesh that is put down lets its rig go");
    Check(landed, "strokes before it and edits beside it land");
    Check(same, "and the next in hand is as the first was");
    Check(LayerText(scene, file) == untouched, "with nothing left behind");
    ovrig_scene_close(scene);
}

// Scenes of one file close one after the other on a thread, while another of
// that file is edited, undone and saved. The last of what closing frees is
// freed without the lock, so it may touch nothing the layers have. They close
// as they are, while their rig compiles, with a shape in hand and a stroke
// tried on it, and while their frames are being made.
void
CheckCloses(const std::string &file)
{
    ovrig_scene_t *stays = Open(file);
    if (!stays) {
        Check(false, "the strip opens to stay");
        return;
    }
    const std::string untouched = LayerText(stays, file);
    const ovrig_path_id_t turned = Id(stays, "/Asset/Rig/Elbow.avars:rz");
    std::string layer = file;
    std::replace(layer.begin(), layer.end(), '\\', '/');
    const ovrig_str_t saved = Str(layer);
    double angle = 0;
    int compiling = 0, inHand = 0, warmed = 0, beside = 0;
    bool landed = true;
    for (int round = 0; round < 400; ++round) {
        ovrig_scene_t *goes = Open(file);
        ovrig_pose_packet_t pose;
        if (!goes || ovrig_scene_acquire_pose(goes, &pose) != OVRIG_OK) {
            Check(false, "one opens to go");
            break;
        }
        ovrig_sculpt_t *sculpt = nullptr;
        switch (round % 4) {
        case 1: {
            bool started = false;
            ovrig_scene_evaluate_later(goes);
            EditShape(goes, ShapeEdit(OVRIG_SHAPE_CREATE,
                                      Id(goes, "/Asset/Strip"), "Made"));
            ovrig_scene_undo(goes);
            ovrig_scene_compile(goes, &started);
            compiling += started;
            break;
        }
        case 2: {
            sculpt = Ready(goes,
                           Target(OVRIG_SCULPT_SHAPE, Id(goes, "/Asset/Strip"),
                                  Id(goes, "/Asset/Rig/Shapes/Bend/Full")));
            KeptStroke stroke(Stroke(sculpt, Brush(OVRIG_BRUSH_INFLATE, 0.8f),
                                     {At(3, 1.1, 1)}));
            ovrig_trial_t *trial = nullptr;
            ovrig_sculpt_trial(sculpt, &stroke.Told(), 0, &trial);
            inHand += ovrig_trial_find(trial) == OVRIG_OK;
            ovrig_trial_close(trial);
            break;
        }
        case 3: {
            uint64_t made = 0;
            for (int turn = 0; turn < 200 && !made; ++turn) {
                uint8_t due = 0;
                ovrig_scene_warm(goes, 1, 48, 4, &made);
                ovrig_scene_warm_due(goes, &due);
                if (due) {
                    ovrig_scene_prepare_warm(goes);
                } else {
                    std::this_thread::sleep_for(std::chrono::milliseconds(1));
                }
            }
            warmed += made > 0;
            break;
        }
        default:
            break;
        }
        // The mesh goes before its scene, or after all of it.
        if (round % 8 == 2) {
            ovrig_sculpt_close(sculpt);
            sculpt = nullptr;
        }
        std::atomic<bool> closed{false};
        std::thread closing([&] {
            ovrig_scene_close(goes);
            closed = true;
        });
        do {
            ovrig_edit_t *edit = nullptr;
            angle += 0.5;
            landed &= ovrig_scene_begin_edit(stays, Str("Turn"), &edit) ==
                          OVRIG_OK &&
                      ovrig_edit_set_doubles(edit, turned, kNan, &angle, 1) ==
                          OVRIG_OK &&
                      ovrig_edit_commit(edit) == OVRIG_OK;
            beside += !closed;
            if (round % 8 == 0) {
                landed &=
                    ovrig_scene_save_layers(stays, &saved, 1) == OVRIG_OK;
            }
            landed &= ovrig_scene_undo(stays) == OVRIG_OK;
        } while (!closed);
        closing.join();
        ovrig_sculpt_close(sculpt);
    }
    Check(compiling == 100 && inHand == 100 && warmed == 100,
          "they close compiling, with a stroke in hand and warm");
    Check(landed && beside > 0, "and the edits beside them land");
    Check(LayerText(stays, file) == untouched, "which leave nothing undone");
    Check(ovrig_scene_save_layers(stays, &saved, 1) == OVRIG_OK,
          "the file is as it was");
    ovrig_scene_close(stays);
}

// Steps on a stage whose rig is in a layer below, so that each makes the specs
// it writes to.
struct RedoStage {
    using Queue = std::function<void(ovrig_edit_t *)>;
    std::string file;
    ovrig_scene_t *scene = nullptr;

    explicit RedoStage(const std::string &folder)
    {
        static int made = 0;
        file = folder + "/redo" + std::to_string(++made) + ".usda";
        std::ofstream(std::filesystem::u8path(file), std::ios::binary)
            << "#usda 1.0\n(\n    subLayers = [@./below_redo.usda@]\n"
               "    upAxis = \"Y\"\n)\n";
        scene = Open(file);
    }
    ~RedoStage()
    {
        ovrig_scene_close(scene);
    }
    ovrig_path_id_t At(const std::string &path)
    {
        return Id(scene, path);
    }
    std::string Text()
    {
        return LayerText(scene, file);
    }
    ovrig_status_t Commit(const Queue &queue)
    {
        ovrig_edit_t *edit = nullptr;
        ovrig_scene_begin_edit(scene, Str("Step"), &edit);
        queue(edit);
        return ovrig_edit_commit(edit);
    }
    void Define(ovrig_edit_t *edit)
    {
        ovrig_edit_define_prim(edit, Str("/Asset"), Str("Xform"));
    }
    void Set(ovrig_edit_t *edit, const std::string &path, double value,
             double time = kNan)
    {
        ovrig_edit_set_doubles(edit, At(path), time, &value, 1);
    }
    void Texts(ovrig_edit_t *edit, const std::string &path, const char *value)
    {
        const ovrig_str_t text{value, std::strlen(value)};
        ovrig_edit_set_texts(edit, At(path), kNan, &text, 1);
    }
    void Aim(ovrig_edit_t *edit, const std::string &path,
             const std::string &target)
    {
        const ovrig_path_id_t id = At(target);
        ovrig_edit_set_targets(edit, At(path), &id, 1);
    }
    void Arc(ovrig_edit_t *edit, ovrig_arc_kind_t kind, const char *target)
    {
        static const ovrig_str_t variants[] = {{"one", 3}, {"two", 3}};
        ovrig_new_arc_t arc;
        std::memset(&arc, 0, sizeof(arc));
        arc.kind = kind;
        arc.target = ovrig_str_t{target, std::strlen(target)};
        arc.scale = 1;
        arc.variants = variants;
        arc.variant_count = kind == OVRIG_ARC_VARIANT_SET ? 2 : 0;
        ovrig_edit_add_arc(edit, At("/Asset/Extra"), &arc);
    }
    void Keys(ovrig_edit_t *edit, ovrig_curve_op_kind_t kind, double at)
    {
        ovrig_curve_op_t op;
        std::memset(&op, 0, sizeof(op));
        op.kind = kind;
        op.time = at;
        op.times = &at;
        op.time_count = 1;
        op.value = 12;
        op.width = kNan;
        ovrig_edit_curve(edit, At("/Asset/Rig/Elbow.avars:rz"), &op);
    }
    // The layer's text with something else in it.
    ovrig_status_t Typed(const std::string &from, const std::string &to)
    {
        std::string text = Text();
        const size_t at = text.find(from);
        if (at == std::string::npos) {
            return OVRIG_NOT_FOUND;
        }
        text.replace(at, from.size(), to);
        ovrig_text_result_t result;
        std::string id = file;
        std::replace(id.begin(), id.end(), '\\', '/');
        return ovrig_scene_apply_layer_text(scene, Str(id), Str(text),
                                            Str("Text"), &result);
    }
    // Strokes on something in hand, landed one by one or as one run.
    ovrig_status_t Draw(const ovrig_sculpt_desc_t &desc, bool run = false)
    {
        const bool offsets = desc.target == OVRIG_SCULPT_SHAPE ||
                             desc.target == OVRIG_SCULPT_POINTS;
        ovrig_sculpt_t *sculpt = Ready(scene, desc);
        if (!sculpt) {
            return OVRIG_ERROR;
        }
        const ovrig_brush_t brush = offsets ? Brush(OVRIG_BRUSH_INFLATE, 0.8f)
                                    : desc.target == OVRIG_SCULPT_INFLUENCE
                                        ? Brush(OVRIG_BRUSH_ADD, 3.0f)
                                        : Brush(OVRIG_BRUSH_SUBTRACT, 0.8f);
        ovrig_status_t landed = OVRIG_OK;
        if (run) {
            std::vector<KeptStroke> strokes;
            for (int i = 0; i < 3; ++i) {
                strokes.emplace_back(
                    Stroke(sculpt, brush, {::At(3, 1.1 + 0.3 * i, 1)}));
            }
            const bool drawn = std::all_of(
                strokes.begin(), strokes.end(),
                [](const KeptStroke &one) { return one.stroke.count > 0; });
            landed = drawn ? LandRun(scene, &strokes, 1) : OVRIG_ERROR;
        } else {
            landed = Land(scene, Stroke(sculpt, brush, {::At(3, 1.4, 1)}));
        }
        ovrig_sculpt_close(sculpt);
        return landed;
    }
    ovrig_status_t Shape(const ovrig_shape_edit_t &what)
    {
        return Commit(
            [&](ovrig_edit_t *edit) { ovrig_edit_shape(edit, &what); });
    }
    // A painted layer on the skin.
    ovrig_path_id_t Weight()
    {
        const ovrig_path_id_t skin = At("/Asset/Rig/Skin");
        ovrig_weight_node_t node;
        uint32_t n = 0;
        ovrig_scene_weight_tree(scene, skin, &node, 1, &n);
        return n ? node.prim : OVRIG_INVALID_PATH_ID;
    }
};

struct RedoStep {
    const char *what;
    std::function<void(RedoStage &, ovrig_edit_t *)> queue; // or
    std::function<ovrig_status_t(RedoStage &)> act;
    // A step of its own it needs made first.
    const char *after = nullptr;

    ovrig_status_t Do(RedoStage &on) const
    {
        return act ? act(on)
                   : on.Commit([&](ovrig_edit_t *edit) { queue(on, edit); });
    }
};

std::vector<RedoStep>
RedoSteps()
{
    using S = RedoStage;
    const std::string rig = "/Asset/Rig", extra = "/Asset/Extra";
    const auto one = [&](const char *what, auto queue,
                         const char *after = nullptr) {
        return RedoStep{what, queue, nullptr, after};
    };
    const auto act = [&](const char *what, auto run,
                         const char *after = nullptr) {
        return RedoStep{what, nullptr, run, after};
    };
    return {
        one("a value",
            [=](S &s, ovrig_edit_t *e) { s.Set(e, extra + ".size", 5); }),
        one("a value of its own type",
            [=](S &s, ovrig_edit_t *e) { s.Set(e, extra + ".plain", 5); }),
        one("a uniform text",
            [=](S &s, ovrig_edit_t *e) {
                s.Texts(e, extra + ".purpose", "guide");
            }),
        one("a text",
            [=](S &s, ovrig_edit_t *e) { s.Texts(e, extra + ".note", "hi"); }),
        one("a key",
            [=](S &s, ovrig_edit_t *e) {
                s.Set(e, rig + "/Elbow.avars:rz", 5, 3);
            }),
        one(
            "another key",
            [=](S &s, ovrig_edit_t *e) {
                s.Set(e, rig + "/Elbow.avars:rz", 7, 9);
            },
            "a key"),
        one(
            "a curve's edit",
            [=](S &s, ovrig_edit_t *e) {
                s.Keys(e, OVRIG_CURVE_INSERT_KEY, 6);
            },
            "another key"),
        one("a time sample",
            [=](S &s, ovrig_edit_t *e) { s.Set(e, extra + ".sampled", 5, 2); }),
        one(
            "another time sample",
            [=](S &s, ovrig_edit_t *e) { s.Set(e, extra + ".sampled", 6, 4); },
            "a time sample"),
        one("some elements",
            [=](S &s, ovrig_edit_t *e) {
                const uint32_t which = 1;
                const double value = 8;
                ovrig_edit_set_elements(e, s.At(extra + ".many"), kNan, &which,
                                        1, &value, 1);
            }),
        one(
            "other elements",
            [=](S &s, ovrig_edit_t *e) {
                const uint32_t which = 2;
                const double value = 9;
                ovrig_edit_set_elements(e, s.At(extra + ".many"), kNan, &which,
                                        1, &value, 1);
            },
            "some elements"),
        one("a relationship",
            [=](S &s, ovrig_edit_t *e) { s.Aim(e, extra + ".uses", rig); }),
        one("a connection",
            [=](S &s, ovrig_edit_t *e) {
                s.Aim(e, extra + ".plain", extra + ".size");
            }),
        one(
            "a cleared value",
            [=](S &s, ovrig_edit_t *e) {
                ovrig_edit_clear(e, s.At(extra + ".size"));
            },
            "a value"),
        one("a declared attribute",
            [=](S &s, ovrig_edit_t *e) {
                ovrig_edit_create_attribute(e, s.At(extra), Str("mine"),
                                            Str("double3"));
            }),
        one(
            "the declared attribute's value",
            [=](S &s, ovrig_edit_t *e) {
                const double of[] = {1, 2, 3};
                ovrig_edit_set_doubles(e, s.At(extra + ".mine"), kNan, of, 3);
            },
            "a declared attribute"),
        one("a prim turned off",
            [=](S &s, ovrig_edit_t *e) {
                ovrig_edit_set_active(e, s.At(extra + "/Leaf"), false);
            }),
        one("a new prim",
            [=](S &, ovrig_edit_t *e) {
                ovrig_edit_define_prim(e, Str("/Asset/New/Deep"), Str("Cube"));
            }),
        one(
            "the new prim's value",
            [=](S &s, ovrig_edit_t *e) { s.Set(e, "/Asset/New/Deep.size", 4); },
            "a new prim"),
        one(
            "a prim gone",
            [=](S &s, ovrig_edit_t *e) {
                ovrig_edit_remove_prim(e, s.At("/Asset/New/Deep"));
            },
            "the new prim's value"),
        one("an order",
            [=](S &s, ovrig_edit_t *e) {
                ovrig_edit_move_child(e, s.At(extra), s.At(rig), false);
            }),
        one("a reference",
            [=](S &s, ovrig_edit_t *e) {
                s.Arc(e, OVRIG_ARC_REFERENCE, "/Loose");
            }),
        one(
            "an inherit",
            [=](S &s, ovrig_edit_t *e) {
                s.Arc(e, OVRIG_ARC_INHERIT, "/Loose");
            },
            "a reference"),
        one(
            "an arc gone",
            [=](S &s, ovrig_edit_t *e) {
                ovrig_edit_remove_arc(e, 0, s.At(extra), OVRIG_ARC_REFERENCE,
                                      OVRIG_ARC_PREPEND, 0);
            },
            "a reference"),
        one("a variant set",
            [=](S &s, ovrig_edit_t *e) {
                s.Arc(e, OVRIG_ARC_VARIANT_SET, "look");
            }),
        act(
            "a value in a variant",
            [=](S &s) {
                return s.Typed("\"one\" {",
                               "\"one\" {\ncustom double in = 3\n");
            },
            "a variant set"),
        act(
            "metadata",
            [=](S &s) {
                return s.Typed("over \"Extra\"",
                               "over \"Extra\" (\n kind = \"component\"\n"
                               "doc = \"said\"\n)");
            },
            "a value"),
        act(
            "a property's metadata",
            [=](S &s) {
                return s.Typed("double size = 5",
                               "double size = 5 ( doc = \"said\" )");
            },
            "a value"),
        act(
            "a declaration that says less",
            [=](S &s) {
                // What every spec has reads as there also where it is not.
                const ovrig_status_t more =
                    s.Typed("over \"Extra\"\n    {\n",
                            "over \"Extra\"\n    {\n"
                            "custom uniform double odd = 1 ( doc = \"o\" )\n"
                            "def Cube \"Typed\" {}\n");
                if (more != OVRIG_OK) {
                    return more;
                }
                const ovrig_status_t less =
                    s.Typed("custom uniform double odd", "double odd");
                return less != OVRIG_OK
                           ? less
                           : s.Typed("def Cube \"Typed\"", "over \"Typed\"");
            },
            "a value"),
        one("a layer of animation",
            [=](S &s, ovrig_edit_t *e) {
                ovrig_edit_anim_layer(e, s.At(rig), OVRIG_ANIM_LAYER_ADD,
                                      Str(std::string()));
            }),
        one("a subset",
            [=](S &s, ovrig_edit_t *e) {
                const int32_t faces[] = {0, 1};
                ovrig_edit_subset(e, s.At("/Asset/Strip"), Str("Part"),
                                  OVRIG_SUBSET_CREATE, Str("face"), faces, 2);
            }),
        one(
            "a subset's faces",
            [=](S &s, ovrig_edit_t *e) {
                const int32_t faces[] = {2, 3};
                ovrig_edit_subset(e, s.At("/Asset/Strip"), Str("Part"),
                                  OVRIG_SUBSET_SET_INDICES, Str(std::string()),
                                  faces, 2);
            },
            "a subset"),
        one(
            "a subset's name",
            [=](S &s, ovrig_edit_t *e) {
                ovrig_edit_subset(e, s.At("/Asset/Strip"), Str("Part"),
                                  OVRIG_SUBSET_RENAME, Str("Other"), nullptr,
                                  0);
            },
            "a subset"),
        one("a mover",
            [=](S &s, ovrig_edit_t *e) {
                ovrig_edit_add_operator(
                    e, Str("/Asset/Rig/Soft"), Str("RigExecSmoothMover"),
                    s.At("/Asset/Strip"), OVRIG_INVALID_PATH_ID);
            }),
        one("a painted layer",
            [=](S &s, ovrig_edit_t *e) {
                ovrig_edit_weight(e, s.At(rig + "/Skin"), OVRIG_INVALID_PATH_ID,
                                  OVRIG_WEIGHT_ADD, Str("painted"), nullptr, 0);
            }),
        act(
            "a stroke of weight",
            [=](S &s) {
                return s.Draw(Target(OVRIG_SCULPT_WEIGHTS, s.At(rig + "/Skin"),
                                     s.Weight()));
            },
            "a painted layer"),
        one("joint weights",
            [=](S &s, ovrig_edit_t *e) {
                const uint32_t of[] = {0, 1};
                const float to[] = {0.5f, 0.25f};
                ovrig_edit_skin_weights(e, s.At(rig + "/Skin"), 1, of, to, 2,
                                        true);
            }),
        act("a stroke of an influence",
            [=](S &s) {
                return s.Draw(Target(OVRIG_SCULPT_INFLUENCE,
                                     s.At(rig + "/Skin"), OVRIG_INVALID_PATH_ID,
                                     1));
            }),
        act("a stroke on points",
            [=](S &s) {
                return s.Draw(
                    Target(OVRIG_SCULPT_POINTS, s.At("/Asset/Strip")));
            }),
        act("a run on points",
            [=](S &s) {
                return s.Draw(Target(OVRIG_SCULPT_POINTS, s.At("/Asset/Strip")),
                              true);
            }),
        act("a stroke on a shape",
            [=](S &s) {
                return s.Draw(Target(OVRIG_SCULPT_SHAPE, s.At("/Asset/Strip"),
                                     s.At(rig + "/Shapes/Bend/Full")));
            }),
        act("a run on a shape",
            [=](S &s) {
                return s.Draw(Target(OVRIG_SCULPT_SHAPE, s.At("/Asset/Strip"),
                                     s.At(rig + "/Shapes/Bend/Full")),
                              true);
            }),
        act("a new shape",
            [=](S &s) {
                return s.Shape(ShapeEdit(OVRIG_SHAPE_CREATE,
                                         s.At("/Asset/Strip"), "Smile"));
            }),
        act(
            "a shape's name",
            [=](S &s) {
                return s.Shape(ShapeEdit(OVRIG_SHAPE_RENAME,
                                         s.At(rig + "/Shapes/Smile"), "Grin"));
            },
            "a new shape"),
        act("a shape's offsets",
            [=](S &s) {
                ovrig_shape_edit_t edit = ShapeEdit(
                    OVRIG_SHAPE_SCALE, s.At(rig + "/Shapes/Bump/Full"));
                edit.amount = 2;
                return s.Shape(edit);
            }),
        act("a shape off",
            [=](S &s) {
                return s.Shape(
                    ShapeEdit(OVRIG_SHAPE_TURN, s.At(rig + "/Shapes/Bump")));
            }),
    };
}

// Whether the layer has what it had, with where it differs if it does not.
bool
Same(const std::string &had, const std::string &has, bool said,
     const char *what)
{
    if (said && has == had) {
        return true;
    }
    const auto differ =
        std::mismatch(had.begin(), had.end(), has.begin(), has.end());
    const size_t at = size_t(differ.first - had.begin());
    const size_t from = at < 80 ? 0 : at - 80;
    std::fprintf(stderr, "%s, there and back: %s; had\n%s\nhas\n%s\n", what,
                 said ? "redo says it is back" : "redo says it is not",
                 had.substr(from, 240).c_str(),
                 has.substr(std::min(from, has.size()), 240).c_str());
    return false;
}

// Takes all back and puts all back; whether the layer has what it had.
bool
ThereAndBack(RedoStage &on, const char *what)
{
    const std::string had = on.Text();
    int steps = 0;
    while (ovrig_scene_undo(on.scene) == OVRIG_OK) {
        ++steps;
    }
    bool said = true;
    for (int n = 0; n < steps; ++n) {
        said = ovrig_scene_redo(on.scene) == OVRIG_OK && said;
    }
    return Same(had, on.Text(), said, what);
}

// A redo gives the layer what the undo took, to the letter, also where the
// undo took the specs away that a step had written to.
void
CheckRedo(const std::string &folder, int walks)
{
    std::string below = ShapeRig(41, 11);
    // The last brace is /Asset's.
    below.erase(below.rfind('}'));
    below += "def Cube \"Extra\"\n{\n    custom double plain = 1\n"
             "    custom string note = \"was\"\n"
             "    custom double sampled.timeSamples = { 1: 1, 8: 2 }\n"
             "    custom int[] many = [1, 2, 3]\n    custom rel uses\n"
             "    def Scope \"Leaf\"\n    {\n    }\n}\n}\n"
             "def Scope \"Loose\"\n{\n}\n";
    std::ofstream(std::filesystem::u8path(folder + "/below_redo.usda"),
                  std::ios::binary)
        << below;
    const std::vector<RedoStep> steps = RedoSteps();
    const std::function<bool(RedoStage &, const RedoStep &)> make =
        [&](RedoStage &on, const RedoStep &step) {
            for (const RedoStep &first : steps) {
                if (step.after && std::string(first.what) == step.after &&
                    !make(on, first)) {
                    return false;
                }
            }
            return step.Do(on) == OVRIG_OK;
        };
    for (const RedoStep &step : steps) {
        const std::string what = step.what;
        RedoStage on(folder);
        if (!on.scene) {
            Check(false, "the stage for the redos opens");
            return;
        }
        on.Commit([&](ovrig_edit_t *edit) { on.Define(edit); });
        Check(make(on, step), (what + " is made").c_str());
        Check(ThereAndBack(on, step.what),
              (what + " comes back after the prim it is in").c_str());
        Check(ThereAndBack(on, step.what), (what + ", and again").c_str());
        if (step.queue && !step.after) {
            RedoStage both(folder);
            Check(both.Commit([&](ovrig_edit_t *edit) {
                both.Define(edit);
                step.queue(both, edit);
            }) == OVRIG_OK,
                  (what + " is made in one step with its prim").c_str());
            Check(ThereAndBack(both, step.what),
                  (what + " comes back in one step with its prim").c_str());
        }
    }
    // A prim that was deleted is back in its place: movers run in that order.
    {
        RedoStage on(folder);
        for (const char *name : {"/Asset/One", "/Asset/Two", "/Asset/Three"}) {
            on.Commit([&](ovrig_edit_t *edit) {
                ovrig_edit_define_prim(edit, Str(name), Str("Cube"));
            });
        }
        const std::string had = on.Text();
        on.Commit([&](ovrig_edit_t *edit) {
            ovrig_edit_remove_prim(edit, on.At("/Asset/One"));
        });
        Check(on.Text() != had && ovrig_scene_undo(on.scene) == OVRIG_OK &&
                  on.Text() == had,
              "an undone delete puts a prim back where it was");
        Check(ThereAndBack(on, "three prims"), "as does a redo");
    }
    // Any of them, one after the other.
    size_t made = 0;
    for (int walk = 0; walk < walks; ++walk) {
        std::minstd_rand dice(uint32_t(walk) + 1);
        RedoStage on(folder);
        std::string log;
        for (int n = 0; n < 24; ++n) {
            if (dice() % 6 == 0) {
                on.Commit([&](ovrig_edit_t *edit) { on.Define(edit); });
                log += "the prim; ";
            }
            const RedoStep &step = steps[dice() % steps.size()];
            // One that is refused, as with nothing to do it to, is no step.
            if (step.Do(on) == OVRIG_OK) {
                log += std::string(step.what) + "; ";
                ++made;
            }
        }
        // One no run has left a stroke to put back after.
        on.Commit([&](ovrig_edit_t *edit) {
            on.Set(edit, "/Asset/Extra.plain", 77);
        });
        const std::string which = "walk " + std::to_string(walk);
        const std::string had = on.Text();
        if (!ThereAndBack(on, which.c_str())) {
            Check(false, (which + ": " + log).c_str());
            continue;
        }
        // Some back and forth, and all put back.
        for (int n = 0; n < 40; ++n) {
            dice() % 3 ? ovrig_scene_undo(on.scene)
                       : ovrig_scene_redo(on.scene);
        }
        while (ovrig_scene_redo(on.scene) == OVRIG_OK) {
        }
        Check(Same(had, on.Text(), true, which.c_str()),
              (which + ", back and forth: " + log).c_str());
    }
    Check(made > size_t(walks) * 8, "the walks have steps");
}

int
main(int argc, char **argv)
{
    namespace fs = std::filesystem;
    if (argc > 2 && std::string(argv[1]) == "redo") {
        fs::create_directories(fs::u8path(argv[2]));
        CheckRedo(argv[2], argc > 3 ? std::atoi(argv[3]) : 12);
        std::fprintf(stderr, "%d failure(s)\n", gFailures);
        return gFailures ? 1 : 0;
    }
    const fs::path folder = fs::u8path(argc > 1 ? argv[1] : "sculpt");
    fs::create_directories(folder);
    const auto write = [&](int n) {
        const std::string file =
            (folder / ("sheet" + std::to_string(n) + ".usda")).u8string();
        std::ofstream(file, std::ios::binary) << SheetRig(n);
        return file;
    };
    if (argc > 2) {
        const int n = std::max(std::atoi(argv[2]), 101);
        ovrig_scene_t *scene = Open(write(n));
        Measure(scene, n);
        ovrig_scene_close(scene);
        const std::string strip = (folder / "wide.usda").u8string();
        std::ofstream(strip, std::ios::binary) << ShapeRig(n, n);
        scene = Open(strip);
        MeasureShape(scene, n);
        ovrig_scene_close(scene);
        return 0;
    }
    ovrig_scene_t *scene = Open(write(21));
    if (!scene) {
        Check(false, "the sheets open");
        return 1;
    }
    CheckOpening(scene);
    CheckPoints(scene);
    CheckDeformed(scene);
    CheckWeights(scene);
    CheckRows(scene);
    CheckMirror(scene);
    CheckGroup(scene);
    CheckGone(scene);
    const std::string strip = (folder / "strip.usda").u8string();
    std::ofstream(strip, std::ios::binary) << ShapeRig(41, 11);
    CheckShapes(strip);
    CheckRun(strip, true);
    CheckRun(strip, false);
    std::ofstream(folder / "half.usda", std::ios::binary)
        << "#usda 1.0\nover \"Asset\"\n{\nover \"Rig\"\n{\nover "
           "\"Shapes\"\n{\nover \"Bump\"\n{\n    float inputs:weight = "
           "0.25\n}\n}\n}\n}\n";
    const std::string under = (folder / "under.usda").u8string();
    std::ofstream(under, std::ios::binary)
        << "#usda 1.0\n(\n    subLayers = [@./half.usda@, "
           "@./strip.usda@]\n    upAxis = \"Y\"\n)\n";
    CheckShapeUnderMute(under, "half.usda");
    CheckShapeEdits(strip);
    const std::string read = (folder / "read.usda").u8string();
    std::ofstream(read, std::ios::binary)
        << "#usda 1.0\n(\n    subLayers = [@./strip.usda@]\n    upAxis = "
           "\"Y\"\n)\nover \"Asset\"\n{\nover \"Rig\"\n{\nover \"Upper\"\n{\n"
           "    custom float reads.connect = "
           "</Asset/Rig/Shapes/Bump.inputs:weight>\n}\n}\n}\n";
    const std::string below = (folder / "below.usda").u8string();
    std::ofstream(below, std::ios::binary)
        << "#usda 1.0\n(\n    subLayers = [@./strip.usda@]\n    upAxis = "
           "\"Y\"\n)\nover \"Asset\"\n{\nover \"Rig\"\n{\nover \"Shapes\"\n{\n"
           "def RigExecPoseInterpolator \"Low\"\n{\n    rel rigExec:driver = "
           "</Asset/Rig/Arm/Fore>\n    def RigExecPose \"Neutral\"\n    {\n"
           "        float outputs:weight = 0\n    }\n}\n}\n}\n}\n";
    const std::string offsets = (folder / "offsets.usda").u8string();
    std::ofstream(offsets, std::ios::binary)
        << "#usda 1.0\n(\n    subLayers = [@./strip.usda@]\n    upAxis = "
           "\"Y\"\n)\nover \"Asset\"\n{\ndef BlendShape \"Apart\"\n{\n"
           "    uniform vector3f[] offsets = [(0, 0.5, 0)]\n"
           "    uniform int[] pointIndices = [0]\n}\n"
           "over \"Rig\"\n{\nover \"Upper\"\n{\n    custom float reads\n}\n"
           "over \"Shapes\"\n{\nover \"Bump\"\n{\nover \"Full\"\n{\n"
           "    rel rigExec:blendShape = </Asset/Apart>\n}\n}\n}\n}\n}\n";
    CheckShapeRead(read, below, offsets);
    CheckMany(strip);
    CheckLater(strip);
    CheckBeside(strip);
    CheckPutDown(strip);
    CheckCloses(strip);
    const std::string fine = (folder / "fine.usda").u8string();
    std::ofstream(fine, std::ios::binary) << ShapeRig(301, 201);
    CheckDropped(fine);
    CheckCopied(fine);
    if (gFailures) {
        std::fprintf(stderr, "%d failure(s)\n", gFailures);
        return 1;
    }
    std::printf("testOvrigSculpt: ok\n");
    return 0;
}
