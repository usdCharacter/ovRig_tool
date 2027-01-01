// Every value type Sdf has is read, written, undone and redone through the
// scene library: numbers, some elements of an array, and text; and what an
// editor asks beside them: limits, what a text is picked from, and where a
// transform op would put a prim.
#include "ovrig/scene.h"

#include "pxr/usd/sdf/schema.h"
#include "pxr/usd/sdf/types.h"
#include "pxr/usd/sdf/valueTypeName.h"

#include <chrono>
#include <cmath>
#include <cstdio>
#include <cstring>
#include <filesystem>
#include <fstream>
#include <limits>
#include <string>
#include <vector>

PXR_NAMESPACE_USING_DIRECTIVE

namespace {

const double kDefault = std::numeric_limits<double>::quiet_NaN();
int gFailures = 0;

void
Check(bool ok, const std::string &what)
{
    if (!ok) {
        ++gFailures;
        const ovrig_str_t why = ovrig_scene_last_error();
        std::fprintf(stderr, "FAILED: %s (%.*s)\n", what.c_str(), int(why.size),
                     why.data ? why.data : "");
    }
}

ovrig_str_t
Str(const std::string &text)
{
    return ovrig_str_t{text.data(), text.size()};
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

std::vector<double>
Numbers(ovrig_scene_t *scene, ovrig_path_id_t id)
{
    std::vector<double> out(64);
    uint32_t total = 0;
    if (ovrig_scene_attribute_value(scene, id, out.data(), uint32_t(out.size()),
                                    &total) != OVRIG_OK) {
        return {};
    }
    if (total > out.size()) {
        out.resize(total);
        ovrig_scene_attribute_value(scene, id, out.data(), total, &total);
    }
    out.resize(total);
    return out;
}

std::vector<std::string>
Texts(ovrig_scene_t *scene, ovrig_path_id_t id, bool choices = false)
{
    std::vector<ovrig_str_t> views(512);
    uint32_t total = 0;
    const auto call =
        choices ? ovrig_scene_value_choices : ovrig_scene_value_texts;
    std::vector<std::string> out;
    if (call(scene, id, views.data(), uint32_t(views.size()), &total) ==
        OVRIG_OK) {
        for (uint32_t i = 0; i < total; ++i) {
            out.emplace_back(views[i].data, views[i].size);
        }
    }
    return out;
}

template <typename Record>
ovrig_status_t
Edit(ovrig_scene_t *scene, Record record)
{
    ovrig_edit_t *edit = nullptr;
    ovrig_scene_begin_edit(scene, Str("Edit"), &edit);
    const ovrig_status_t recorded = record(edit);
    if (recorded != OVRIG_OK) {
        ovrig_edit_cancel(edit);
        return recorded;
    }
    return ovrig_edit_commit(edit);
}

ovrig_status_t
Set(ovrig_scene_t *scene, ovrig_path_id_t id, const std::vector<double> &v,
    double time = kDefault)
{
    return Edit(scene, [&](ovrig_edit_t *edit) {
        return ovrig_edit_set_doubles(edit, id, time, v.data(),
                                      uint32_t(v.size()));
    });
}

ovrig_status_t
SetTexts(ovrig_scene_t *scene, ovrig_path_id_t id,
         const std::vector<std::string> &texts)
{
    std::vector<ovrig_str_t> views;
    for (const std::string &text : texts) {
        views.push_back(Str(text));
    }
    return Edit(scene, [&](ovrig_edit_t *edit) {
        return ovrig_edit_set_texts(edit, id, kDefault, views.data(),
                                    uint32_t(views.size()));
    });
}

ovrig_status_t
SetElements(ovrig_scene_t *scene, ovrig_path_id_t id,
            const std::vector<uint32_t> &at, const std::vector<double> &v)
{
    return Edit(scene, [&](ovrig_edit_t *edit) {
        return ovrig_edit_set_elements(edit, id, kDefault, at.data(),
                                       uint32_t(at.size()), v.data(),
                                       uint32_t(v.size()));
    });
}

// Every type name but the two that hold nothing.
std::vector<std::string>
TypeNames()
{
    std::vector<std::string> names;
    for (const SdfValueTypeName &type :
         SdfSchema::GetInstance().GetAllTypes()) {
        const std::string name = type.GetAsToken().GetString();
        if (name != "opaque" && name != "group") {
            names.push_back(name);
        }
    }
    return names;
}

std::string
Leaf(const std::string &type)
{
    std::string leaf = "v_" + type;
    if (type.size() > 2 && type.compare(type.size() - 2, 2, "[]") == 0) {
        leaf = "v_" + type.substr(0, type.size() - 2) + "_array";
    }
    return leaf;
}

void
TestEveryType(const std::string &file)
{
    std::ofstream(std::filesystem::u8path(file), std::ios::binary)
        << "#usda 1.0\n(\n    defaultPrim = \"All\"\n)\n\ndef Scope \"All\"\n"
           "{\n}\n";
    ovrig_scene_t *scene = Open(file);
    Check(scene != nullptr, "the stage opens");
    if (!scene) {
        return;
    }
    const ovrig_path_id_t prim = Id(scene, "/All");
    size_t numeric = 0, textual = 0;
    for (const std::string &type : TypeNames()) {
        const std::string leaf = Leaf(type);
        Check(Edit(scene,
                   [&](ovrig_edit_t *edit) {
                       return ovrig_edit_create_attribute(edit, prim, Str(leaf),
                                                          Str(type));
                   }) == OVRIG_OK,
              type + " is declared");
        const ovrig_path_id_t id = Id(scene, "/All." + leaf);
        ovrig_value_info_t info{};
        Check(ovrig_scene_value_info(scene, id, &info) == OVRIG_OK &&
                  info.length == 0,
              type + " has no value yet and says how it would be laid out");
        if (info.stride) {
            ++numeric;
            const uint32_t elements = info.array ? 3 : 1;
            std::vector<double> first, second;
            for (uint32_t i = 0; i < elements * info.stride; ++i) {
                first.push_back(type.rfind("bool", 0) == 0 ? i % 2 : i);
                second.push_back(type.rfind("bool", 0) == 0 ? (i + 1) % 2
                                                            : i + 2);
            }
            Check(Set(scene, id, first) == OVRIG_OK &&
                      Numbers(scene, id) == first,
                  type + " takes numbers and gives them back");
            ovrig_scene_value_info(scene, id, &info);
            Check(info.length == elements, type + " counts its elements");
            Check(Set(scene, id, second) == OVRIG_OK &&
                      Numbers(scene, id) == second,
                  type + " takes others");
            Check(ovrig_scene_undo(scene) == OVRIG_OK &&
                      Numbers(scene, id) == first,
                  type + " undoes");
            Check(ovrig_scene_redo(scene) == OVRIG_OK &&
                      Numbers(scene, id) == second,
                  type + " redoes");
            std::vector<double> tooMany = second;
            tooMany.push_back(1.0);
            if (info.stride > 1 || !info.array) {
                Check(Set(scene, id, tooMany) == OVRIG_INVALID_ARGUMENT &&
                          Numbers(scene, id) == second,
                      type + " refuses a number too many");
            }
            if (!info.array) {
                continue;
            }
            // The middle element alone.
            std::vector<double> one, expected = second;
            for (uint32_t i = 0; i < info.stride; ++i) {
                one.push_back(type.rfind("bool", 0) == 0 ? i % 2 : 9 + i);
                expected[info.stride + i] = one.back();
            }
            Check(SetElements(scene, id, {1}, one) == OVRIG_OK &&
                      Numbers(scene, id) == expected,
                  type + " takes one element and leaves the rest");
            Check(ovrig_scene_undo(scene) == OVRIG_OK &&
                      Numbers(scene, id) == second &&
                      ovrig_scene_redo(scene) == OVRIG_OK &&
                      Numbers(scene, id) == expected,
                  type + " undoes and redoes that element");
            Check(SetElements(scene, id, {3}, one) == OVRIG_INVALID_ARGUMENT &&
                      Numbers(scene, id) == expected,
                  type + " has no fourth element");
        } else {
            ++textual;
            const std::vector<std::string> texts =
                info.array ? std::vector<std::string>{"/a", "/b", "/a"}
                           : std::vector<std::string>{"/a"};
            Check(SetTexts(scene, id, texts) == OVRIG_OK &&
                      Texts(scene, id) == texts,
                  type + " takes text and gives it back");
            Check(ovrig_scene_undo(scene) == OVRIG_OK &&
                      Texts(scene, id).empty() &&
                      ovrig_scene_redo(scene) == OVRIG_OK &&
                      Texts(scene, id) == texts,
                  type + " undoes and redoes");
            Check(Set(scene, id, {1.0}) == OVRIG_INVALID_ARGUMENT,
                  type + " takes no numbers");
        }
    }
    // Sdf's own count: a type it gains fails here until an editor has it.
    Check(numeric + textual == TypeNames().size() && numeric > 80 &&
              textual >= 8,
          "every type was one or the other");
    std::printf("%zu numeric types and %zu of text\n", numeric, textual);
    ovrig_scene_close(scene);
}

void
TestWhatAnEditorAsks(const std::filesystem::path &scratch)
{
    namespace fs = std::filesystem;
    for (const char *name :
         {"skin_a.png", "skin_b.png", "skin_c.exr", "notes.txt", "rig.usda"}) {
        std::ofstream(scratch / name) << "x";
    }
    const std::string file = (scratch / "asks.usda").generic_u8string();
    std::ofstream(fs::u8path(file), std::ios::binary) << R"(#usda 1.0
def Xform "Root"
{
    double3 xformOp:translate = (10, 0, 0)
    uniform token[] xformOpOrder = ["xformOp:translate"]

    def Mesh "Leaf"
    {
        double3 xformOp:scale = (2, 2, 2)
        double3 xformOp:translate = (0, 1, 0)
        uniform token[] xformOpOrder = ["xformOp:translate", "xformOp:scale"]
        int[] faceVertexCounts = [3]
        int[] faceVertexIndices = [0, 1, 2]
        point3f[] points = [(0, 0, 0), (1, 0, 0), (0, 1, 0)]
        asset inputs:file = @./skin_b.png@
        double inputs:gain = 0.5 (
            limits = {
                dictionary hard = {
                    double maximum = 4
                }
                dictionary soft = {
                    double minimum = -1
                    double maximum = 1
                }
            }
        )
    }

    def Mesh "Gone"
    {
        int[] faceVertexCounts = [3]
        int[] faceVertexIndices = [0, 1, 2]
        point3f[] points = [(0, 0, 0), (1, 0, 0), (0, 1, 0)]
        token visibility = "invisible"
    }
}
)";
    ovrig_scene_t *scene = Open(file);
    Check(scene != nullptr, "the stage opens");
    if (!scene) {
        return;
    }
    ovrig_value_info_t info{};
    Check(ovrig_scene_value_info(scene, Id(scene, "/Root/Leaf.inputs:gain"),
                                 &info) == OVRIG_OK &&
              info.has_low && info.has_high && info.low == -1.0 &&
              info.high == 1.0,
          "soft limits come before hard ones");
    Check(Texts(scene, Id(scene, "/Root/Leaf.visibility"), true) ==
              std::vector<std::string>({"inherited", "invisible"}),
          "a token is picked from its allowed tokens");
    Check(Texts(scene, Id(scene, "/Root/Leaf.inputs:file"), true) ==
              std::vector<std::string>(
                  {"./skin_a.png", "./skin_b.png", "./skin_c.exr"}),
          "an image is picked from the images beside it");

    double world[16];
    const ovrig_path_id_t leaf = Id(scene, "/Root/Leaf");
    ovrig_scene_prim_world(scene, leaf, nullptr, 0, world);
    Check(world[12] == 10.0 && world[13] == 1.0 && world[0] == 2.0,
          "a prim's world is its ops' and its parents'");
    const double moved[3] = {0.0, 0.0, 5.0};
    const ovrig_value_override_t held{Id(scene, "/Root.xformOp:translate"),
                                      moved, 3};
    ovrig_scene_prim_world(scene, leaf, &held, 1, world);
    Check(world[12] == 0.0 && world[13] == 1.0 && world[14] == 5.0,
          "a parent's op held elsewhere takes the child along");

    ovrig_path_id_t meshes[4];
    uint32_t count = 0;
    Check(ovrig_scene_drawn_meshes(scene, meshes, 4, &count) == OVRIG_OK &&
              count == 1 && meshes[0] == leaf,
          "an invisible mesh is not drawn");
    ovrig_scene_close(scene);
}

// A ray finds a mesh where its points were just put, by the first opinion on
// them and by the next, and an undo of either puts it back; and a reset
// clears a relationship as it does an attribute.
void
TestPointsArePicked(const std::filesystem::path &scratch)
{
    const std::string base = (scratch / "picked_base.usda").generic_u8string();
    std::ofstream(std::filesystem::u8path(base), std::ios::binary)
        << R"(#usda 1.0
def Mesh "Sheet"
{
    int[] faceVertexCounts = [4]
    int[] faceVertexIndices = [0, 1, 2, 3]
    point3f[] points = [(-1, -1, 0), (1, -1, 0), (1, 1, 0), (-1, 1, 0)]
    rel proxyPrim = </Sheet>
}
)";
    const std::string file = (scratch / "picked.usda").generic_u8string();
    std::ofstream(std::filesystem::u8path(file), std::ios::binary)
        << "#usda 1.0\n(\n    subLayers = [@./picked_base.usda@]\n)\n";
    ovrig_scene_t *scene = Open(file);
    Check(scene != nullptr, "the stage opens");
    if (!scene) {
        return;
    }
    const ovrig_path_id_t points = Id(scene, "/Sheet.points");
    const auto far = [&]() {
        const double origin[3] = {0.25, 0.1, 10.0};
        const double direction[3] = {0.0, 0.0, -1.0};
        ovrig_mesh_hit_t hit{};
        return ovrig_scene_mesh_cast(scene, origin, direction, &hit) == OVRIG_OK
                   ? hit.distance
                   : -1.0;
    };
    const auto at = [&](double z) {
        return Set(scene, points, {-1, -1, z, 1, -1, z, 1, 1, z, -1, 1, z}) ==
               OVRIG_OK;
    };
    const auto near = [&](double to) { return std::fabs(far() - to) < 1e-5; };
    Check(near(10.0), "the ray meets the sheet");
    Check(at(3.0) && near(7.0), "a first opinion on its points moves it");
    Check(at(5.0) && near(5.0), "and so does the next");
    ovrig_scene_undo(scene);
    Check(near(7.0), "an undo puts it back");
    ovrig_scene_undo(scene);
    Check(near(10.0), "to where it began");
    Check(Edit(scene,
               [&](ovrig_edit_t *edit) {
                   return ovrig_edit_clear(edit, points);
               }) == OVRIG_OK &&
              near(10.0),
          "a reset of nothing leaves it");

    const ovrig_path_id_t proxy = Id(scene, "/Sheet.proxyPrim");
    const ovrig_path_id_t sheet = Id(scene, "/Sheet");
    ovrig_scene_set_edit_target(scene, 1);
    ovrig_path_id_t links[4];
    uint32_t count = 0;
    ovrig_scene_property_links(scene, proxy, links, 4, &count);
    Check(count == 1 && links[0] == sheet, "the relationship names the sheet");
    Check(Edit(scene,
               [&](ovrig_edit_t *edit) {
                   return ovrig_edit_clear(edit, proxy);
               }) == OVRIG_OK,
          "a relationship is reset");
    count = 9;
    ovrig_scene_property_links(scene, proxy, links, 4, &count);
    Check(count == 0, "and names nothing");
    ovrig_scene_undo(scene);
    ovrig_scene_property_links(scene, proxy, links, 4, &count);
    Check(count == 1 && links[0] == sheet, "until it is undone");
    ovrig_scene_close(scene);
}

// What a transform in hand moves: every drawn prim under it, lights too,
// but not what places itself or what an instancer places.
void
TestPlacedPrims(const std::filesystem::path &scratch)
{
    const std::string file = (scratch / "placed.usda").generic_u8string();
    std::ofstream(std::filesystem::u8path(file), std::ios::binary)
        << R"(#usda 1.0
def Xform "Set"
{
    double3 xformOp:translate = (1, 0, 0)
    uniform token[] xformOpOrder = ["xformOp:translate"]
    def Cube "Box"
    {
        def Sphere "Knob" {}
    }
    def SphereLight "Lamp" {}
    def Scope "Notes" {}
    def Xform "Apart"
    {
        uniform token[] xformOpOrder = ["!resetXformStack!"]
        def Cube "Still" {}
    }
    def PointInstancer "Many"
    {
        rel prototypes = </Set/Many/One>
        def Sphere "One" {}
    }
}
def Cube "Elsewhere" {}
)";
    ovrig_scene_t *scene = Open(file);
    const auto placed = [&](const char *root) {
        std::vector<ovrig_path_id_t> ids(16);
        uint32_t count = 0;
        if (ovrig_scene_placed_prims(scene, Id(scene, root), ids.data(),
                                     uint32_t(ids.size()),
                                     &count) != OVRIG_OK) {
            count = 0;
        }
        ids.resize(count);
        return ids;
    };
    const std::vector<ovrig_path_id_t> want = {
        Id(scene, "/Set/Box"), Id(scene, "/Set/Box/Knob"),
        Id(scene, "/Set/Lamp"), Id(scene, "/Set/Many")};
    Check(placed("/Set") == want, "a group carries what is drawn under it");
    Check(placed("/Set/Apart") ==
              std::vector<ovrig_path_id_t>{Id(scene, "/Set/Apart/Still")},
          "one that resets the stack carries its own");
    Check(placed("/Set/Box").size() == 2 && placed("/Set/Notes").empty(),
          "a drawn prim carries itself, a scope nothing");
    Check(placed("/Gone").empty(), "a prim that is not there nothing");

    // A value no rig reads wakes no rig: nothing new to draw after it.
    const ovrig_path_id_t size = Id(scene, "/Set/Box.size");
    const double four = 4.0;
    const ovrig_value_override_t held{size, &four, 1};
    Check(ovrig_scene_set_overrides(scene, &held, 1) == OVRIG_OK,
          "a plain attribute can be held");
    double shown = 0;
    uint32_t count = 0;
    Check(ovrig_scene_attribute_value(scene, size, &shown, 1, &count) ==
                  OVRIG_OK &&
              shown == 4.0,
          "and reads as held");
    ovrig_scene_close(scene);
}

// A stroke over a few hundred points of a mesh of a million: the edit and
// its undo carry the few hundred. The times are printed, and held only to
// what no machine should miss.
void
TestLargeMesh(const std::filesystem::path &scratch)
{
    using Clock = std::chrono::steady_clock;
    constexpr uint32_t kSide = 1000;
    const std::string file = (scratch / "large.usda").generic_u8string();
    std::ofstream(std::filesystem::u8path(file), std::ios::binary)
        << "#usda 1.0\ndef Points \"Cloud\"\n{\n}\n";
    ovrig_scene_t *scene = Open(file);
    const ovrig_path_id_t points = Id(scene, "/Cloud.points");
    std::vector<double> flat;
    flat.reserve(3 * size_t(kSide) * kSide);
    for (uint32_t i = 0; i < kSide * kSide; ++i) {
        flat.insert(flat.end(), {double(i % kSide), 0.0, double(i / kSide)});
    }
    Check(Set(scene, points, flat) == OVRIG_OK, "a million points are set");
    std::vector<uint32_t> at;
    std::vector<double> to;
    for (uint32_t i = 0; i < 500; ++i) {
        at.push_back(i * 1999);
        to.insert(to.end(), {0.5, double(i), 0.25});
    }
    const auto start = Clock::now();
    Check(SetElements(scene, points, at, to) == OVRIG_OK, "500 are moved");
    const auto edited = Clock::now();
    uint32_t total = 0;
    std::vector<float> xyz(flat.size());
    Check(ovrig_scene_value_triples(scene, points, xyz.data(), kSide * kSide,
                                    &total) == OVRIG_OK &&
              total == kSide * kSide,
          "and read as floats");
    const auto read = Clock::now();
    bool right = true;
    for (uint32_t i = 0; i < 500; ++i) {
        const float *p = &xyz[3 * size_t(at[i])];
        right = right && p[0] == 0.5f && p[1] == float(i) && p[2] == 0.25f;
    }
    Check(right && xyz[3] == 1.0f && xyz[3 * 1998 + 1] == 0.0f,
          "where they were put, the others where they were");
    const auto undo = Clock::now();
    ovrig_scene_undo(scene);
    const auto undone = Clock::now();
    ovrig_scene_value_triples(scene, points, xyz.data(), kSide * kSide, &total);
    right = true;
    for (uint32_t i = 0; i < kSide * kSide; ++i) {
        right = right && xyz[3 * size_t(i)] == float(i % kSide) &&
                xyz[3 * size_t(i) + 1] == 0.0f;
    }
    Check(right, "undo puts the 500 back");
    const auto ms = [](Clock::duration d) {
        return std::chrono::duration<double, std::milli>(d).count();
    };
    std::printf("a million points: edit %.1f ms, read %.1f ms, undo %.1f ms\n",
                ms(edited - start), ms(read - edited), ms(undone - undo));
    Check(ms(edited - start) < 2000.0, "an edit of 500 is quick");
    ovrig_scene_close(scene);
}

} // namespace

int
main(int argc, char **argv)
{
    if (argc < 2) {
        std::fprintf(stderr, "usage: testOvrigValues <scratch directory>\n");
        return 2;
    }
    const std::filesystem::path scratch = std::filesystem::u8path(argv[1]);
    std::filesystem::create_directories(scratch);
    TestEveryType((scratch / "all.usda").generic_u8string());
    TestWhatAnEditorAsks(scratch);
    TestPointsArePicked(scratch);
    TestPlacedPrims(scratch);
    TestLargeMesh(scratch);
    if (gFailures) {
        std::fprintf(stderr, "%d checks failed\n", gFailures);
        return 1;
    }
    std::printf("testOvrigValues: every value type edits both ways\n");
    return 0;
}
