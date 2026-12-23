// The widgets ovrigScene reads are the ones the composed stage holds: what
// each draws, moves with, drives and runs, the same whether payloads,
// references or one flat file brought them; what is not composed is not
// there; and a widget the stage gets wrong says why it cannot be dragged.
// OpenUSD writes the variants of the example, so this test links it too.
#include "ovrig/scene.h"

#include "pxr/usd/sdf/layer.h"
#include "pxr/usd/sdf/payload.h"
#include "pxr/usd/sdf/primSpec.h"
#include "pxr/usd/sdf/reference.h"
#include "pxr/usd/usd/stage.h"

#include <cmath>
#include <cstdio>
#include <cstring>
#include <filesystem>
#include <fstream>
#include <sstream>
#include <string>
#include <vector>

PXR_NAMESPACE_USING_DIRECTIVE

// The Rust mirror in ovrig-sys asserts the same sizes.
static_assert(sizeof(void *) != 8 || sizeof(ovrig_widget_t) == 248,
              "ovrig_widget_t layout");
static_assert(sizeof(void *) != 8 || sizeof(ovrig_widget_setting_t) == 24,
              "ovrig_widget_setting_t layout");
static_assert(sizeof(void *) != 8 || sizeof(ovrig_widget_callback_t) == 56,
              "ovrig_widget_callback_t layout");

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

std::string
Text(ovrig_str_t s)
{
    return std::string(s.data ? s.data : "", s.size);
}

ovrig_str_t
Str(const std::string &text)
{
    return ovrig_str_t{text.data(), text.size()};
}

ovrig_scene_t *
Open(const std::string &file, bool payloads = true)
{
    ovrig_scene_desc_t desc;
    std::memset(&desc, 0, sizeof(desc));
    desc.abi_version = OVRIG_ABI_VERSION;
    desc.root_layer = Str(file);
    desc.load_payloads = payloads;
    ovrig_scene_t *scene = nullptr;
    if (ovrig_scene_open(&desc, &scene) != OVRIG_OK) {
        Check(false, file + " opens: " + Text(ovrig_scene_last_error()));
        return nullptr;
    }
    ovrig_scene_set_time(scene, 1001.0);
    return scene;
}

std::string
Path(ovrig_scene_t *scene, ovrig_path_id_t id)
{
    ovrig_str_t text{};
    ovrig_scene_path_text(scene, id, &text);
    return Text(text);
}

ovrig_path_id_t
Id(ovrig_scene_t *scene, const std::string &path)
{
    ovrig_path_id_t id = OVRIG_INVALID_PATH_ID;
    ovrig_scene_path_id(scene, Str(path), &id);
    return id;
}

// Everything a host is told about the stage's widgets, as text.
std::string
Describe(ovrig_scene_t *scene)
{
    std::ostringstream out;
    uint32_t count = 0;
    ovrig_scene_widget_count(scene, &count);
    for (uint32_t i = 0; i < count; ++i) {
        ovrig_widget_t w;
        if (ovrig_scene_widget(scene, i, &w) != OVRIG_OK) {
            return "a widget did not read";
        }
        out << Path(scene, w.prim) << " owner=" << Path(scene, w.owner)
            << " own=" << w.own_guide << " visible=" << w.visible
            << " kind=" << Text(w.kind) << " space=" << Text(w.space)
            << " anchor=" << Text(w.anchor) << " text=" << Text(w.text)
            << " at=" << w.position[0] << "," << w.position[1]
            << " size=" << w.size[0] << "," << w.size[1]
            << " rgba=" << w.rgba[0] << "," << w.rgba[1] << "," << w.rgba[2]
            << "," << w.rgba[3] << " offset=" << w.offset[0] << ","
            << w.offset[1] << "," << w.offset[2] << " scale=" << w.scale[0]
            << "," << w.scale[1] << "," << w.scale[2] << " with";
        for (uint32_t k = 0; k < w.source_count; ++k) {
            out << " " << Path(scene, w.sources[k]);
        }
        out << " drives";
        for (uint32_t k = 0; k < w.drive_count; ++k) {
            out << " " << Path(scene, w.drives[k]);
            if (w.drive_ranges) {
                out << "[" << w.drive_ranges[2 * k] << ","
                    << w.drive_ranges[2 * k + 1] << "]";
            }
        }
        out << " over " << w.range[0] << ".." << w.range[1] << " rest "
            << (w.has_default ? std::to_string(w.rest) : "unauthored");
        for (uint32_t c = 0; c < w.callback_count; ++c) {
            ovrig_widget_callback_t call;
            ovrig_scene_widget_callback(scene, i, c, &call);
            out << " on " << Text(call.event);
            for (uint32_t k = 0; k < call.op_count; ++k) {
                out << " " << Text(call.ops[k]);
            }
            for (uint32_t k = 0; k < call.setting_count; ++k) {
                out << " " << Text(call.settings[k].name) << "="
                    << call.settings[k].value;
            }
        }
        out << " problem=" << Text(w.problem) << "\n";
    }
    uint32_t lines = 0, points = 0;
    ovrig_scene_widget_lines(scene, nullptr, 0, &lines);
    std::vector<ovrig_guide_line_t> line(lines);
    ovrig_scene_widget_lines(scene, line.data(), lines, &lines);
    ovrig_scene_widget_points(scene, nullptr, 0, &points);
    std::vector<float> xyz(points * 3);
    ovrig_scene_widget_points(scene, xyz.data(), points, &points);
    for (const ovrig_guide_line_t &l : line) {
        out << "wire " << Path(scene, l.control) << " " << l.count << " from "
            << xyz[l.first * 3] << "," << xyz[l.first * 3 + 1] << ","
            << xyz[l.first * 3 + 2] << "\n";
    }
    return out.str();
}

std::string
Problem(ovrig_scene_t *scene, const std::string &name)
{
    uint32_t count = 0;
    ovrig_scene_widget_count(scene, &count);
    for (uint32_t i = 0; i < count; ++i) {
        ovrig_widget_t w;
        ovrig_scene_widget(scene, i, &w);
        if (Path(scene, w.prim) == name) {
            return Text(w.problem);
        }
    }
    return "not read";
}

const char *const kTail = "/BallTail/Rig/Ball/Tail";
const char *const kJoint = "/BallTail/Rig/Joints/Body/Tail1";

// The example with its payload arcs turned into references.
void
WriteReferences(const std::string &example, const std::string &to)
{
    const SdfLayerRefPtr layer = SdfLayer::OpenAsAnonymous(example);
    const std::string folder =
        std::filesystem::path(example).parent_path().generic_string() + "/";
    for (const char *path : {"/BallTail/Rig/Ball", kTail}) {
        const SdfPrimSpecHandle prim = layer->GetPrimAtPath(SdfPath(path));
        const SdfPayloadVector arcs =
            prim->GetPayloadList().GetPrependedItems();
        prim->GetPayloadList().ClearEdits();
        for (const SdfPayload &arc : arcs) {
            prim->GetReferenceList().Append(
                SdfReference(folder + arc.GetAssetPath()));
        }
    }
    layer->Export(to);
}

void
CheckExample(const std::string &example, const std::string &scratch)
{
    ovrig_scene_t *scene = Open(example);
    if (!scene) {
        return;
    }
    const std::string read = Describe(scene);
    for (const char *expected :
         {"/BallTail/Rig/Ball owner=/BallTail/Rig/Ball own=1 visible=1 "
          "kind=guide",
          "drives /BallTail/Rig/Ball.avars:ty /BallTail/Rig/Ball.avars:ry over "
          "0..1 rest unauthored on drag grabPoint clamp problem=\n",
          "/BallTail/Rig/Ball/Tail/Ring2 owner=/BallTail/Rig/Ball/Tail own=0",
          "with /BallTail/Rig/Joints/Body/Tail1/Tail2 drives "
          "/BallTail/Rig/Ball/Tail.avars:curl2 "
          "/BallTail/Rig/Ball/Tail.avars:sway2 over 0..1 rest unauthored on "
          "drag grabPoint clamp",
          "/BallTail/Rig/Ball/Tail.avars:curl1[-25,25] "
          "/BallTail/Rig/Ball/Tail.avars:curl2[-50,50] "
          "/BallTail/Rig/Ball/Tail.avars:curl3[-75,75] over -1..1 rest "
          "0.000000 on drag slideDelta clamp problem=\n",
          "kind=curve space=frame anchor=bottomLeft text= at=24,24 "
          "size=120,24 rgba=0.92,0.93,0.95,1",
          "on drag angleDelta falloff clamp falloff:width=1.2 problem=\n",
          "wire /BallTail/Rig/Ball/Tail/Ring1 33 from 0.42,0.33,0"}) {
        Check(read.find(expected) != std::string::npos,
              std::string("the example's widgets hold: ") + expected);
    }

    // The frame a ring sits on follows an avar the ring drives, and is the
    // one the pose packet has.
    double rest[16], bent[16];
    const ovrig_path_id_t joint = Id(scene, kJoint);
    Check(ovrig_scene_posed_frame(scene, joint, rest) == OVRIG_OK &&
              std::fabs(rest[13] - 1.0) < 1e-6 && std::fabs(rest[1]) < 1e-6,
          "a joint's rest frame reads");
    const double value = 30.0;
    ovrig_value_override_t held{Id(scene, std::string(kTail) + ".avars:curl1"),
                                &value, 1};
    ovrig_scene_set_overrides(scene, &held, 1);
    Check(ovrig_scene_posed_frame(scene, joint, bent) == OVRIG_OK &&
              std::fabs(bent[1] - 0.5) < 1e-6,
          "the joint's frame turns 30 degrees with the avar the ring drives");
    ovrig_scene_set_overrides(scene, nullptr, 0);
    double none[16];
    Check(ovrig_scene_posed_frame(scene, Id(scene, "/BallTail/Geom/Ball"),
                                  none) == OVRIG_NOT_FOUND,
          "a prim that is no control and no joint has no posed frame");

    // An edit is read at once.
    ovrig_edit_t *edit = nullptr;
    ovrig_scene_begin_edit(scene, Str("Width"), &edit);
    const double width = 2.5;
    ovrig_edit_set_doubles(
        edit,
        Id(scene, std::string(kTail) + "/Curve/Pull.inputs:falloff:width"),
        std::nan(""), &width, 1);
    Check(ovrig_edit_commit(edit) == OVRIG_OK &&
              Describe(scene).find("falloff:width=2.5") != std::string::npos,
          "an edited setting is read again");
    ovrig_scene_close(scene);

    // However it was composed, a host is told the same.
    const std::string references = scratch + "/references.usda";
    const std::string flat = scratch + "/flat.usda";
    WriteReferences(example, references);
    UsdStage::Open(example)->Flatten()->Export(flat);
    for (const std::string &variant : {references, flat}) {
        if (ovrig_scene_t *other = Open(variant)) {
            Check(Describe(other) == read,
                  variant + " gives the same widgets as the payloads");
            ovrig_scene_close(other);
        }
    }

    // What is not composed is not there.
    if (ovrig_scene_t *unloaded = Open(example, false)) {
        Check(Describe(unloaded).empty(),
              "no widget is read from behind an unloaded payload");
        ovrig_scene_close(unloaded);
    }
}

// Widgets with one thing wrong each.
const char *const kWrong = R"(#usda 1.0
def Xform "Char"
{
    def RigExecRoot "Rig"
    {
        def RigExecControl "Dial"
        {
            custom double avars:x = 0
            def RigExecWidget "Good" {
                rel rigExec:widget:drives = <../../Dial.avars:x>
            }
            def RigExecWidget "Missing" {
                rel rigExec:widget:drives = <../../Dial.avars:y>
            }
            def RigExecWidget "NotAvar" {
                rel rigExec:widget:drives = <../../Dial.guide:scaleX>
            }
            def RigExecWidget "Mark" {
            }
            def RigExecWidget "Nothing" {
                rel rigExec:widget:callbacks = <Nothing/A>
                def RigExecWidgetCallback "A" {}
            }
            def RigExecWidget "OtherRig" {
                rel rigExec:widget:drives = </Char/Other/Dial.avars:x>
            }
            def RigExecWidget "Twice" {
                rel rigExec:widget:drives = <../../Dial.avars:x>
                rel rigExec:widget:callbacks = [<Twice/A>, <Twice/B>]
                def RigExecWidgetCallback "A" {}
                def RigExecWidgetCallback "B" {}
            }
            def RigExecWidget "NoCallback" {
                rel rigExec:widget:drives = <../../Dial.avars:x>
                rel rigExec:widget:callbacks = <../../Dial>
            }
            def RigExecWidget "FewRanges" {
                rel rigExec:widget:drives = [
                    <../../Dial.avars:x>, <../../Dial.avars:rx>]
                uniform double2[] rigExec:widget:driveRanges = [(0, 1)]
            }
            def RigExecWidget "FlatRange" {
                rel rigExec:widget:drives = <../../Dial.avars:x>
                uniform double2[] rigExec:widget:driveRanges = [(2, 2)]
            }
            def RigExecWidget "Backwards" {
                rel rigExec:widget:drives = <../../Dial.avars:x>
                uniform double2[] rigExec:widget:driveRanges = [(3, -1)]
            }
            def RigExecWidget "FallingRange" {
                rel rigExec:widget:drives = <../../Dial.avars:x>
                uniform double2 rigExec:widget:range = (1, 0)
            }
            def RigExecWidget "FarDefault" {
                rel rigExec:widget:drives = <../../Dial.avars:x>
                uniform double rigExec:widget:default = 4
            }
        }
        def Scope "Loose" {
            def RigExecWidget "Unowned" {
                rel rigExec:widget:drives = </Char/Rig/Dial.avars:x>
            }
        }
    }
    def RigExecRoot "Other"
    {
        def RigExecControl "Dial"
        {
            custom double avars:x = 0
        }
    }
    def RigExecControl "NoRig"
    {
        def RigExecWidget "OffRig" {
        }
    }
}
)";

void
CheckProblems(const std::string &scratch)
{
    const std::string file = scratch + "/wrong.usda";
    std::string text = kWrong;
    // Relative targets, spelled out: the text above reads better without.
    const std::pair<const char *, const char *> spelled[] = {
        {"<../../Dial", "</Char/Rig/Dial"},
        {"<Twice/", "</Char/Rig/Dial/Twice/"},
        {"<Nothing/", "</Char/Rig/Dial/Nothing/"}};
    for (const auto &[from, to] : spelled) {
        for (size_t at = 0; (at = text.find(from, at)) != std::string::npos;) {
            text.replace(at, std::strlen(from), to);
        }
    }
    std::ofstream(file, std::ios::binary) << text;
    ovrig_scene_t *scene = Open(file);
    if (!scene) {
        return;
    }
    const std::string dial = "/Char/Rig/Dial/";
    const std::pair<const char *, const char *> expected[] = {
        {"Good", ""},
        {"Missing", "/Char/Rig/Dial.avars:y is not an avar"},
        {"NotAvar", "/Char/Rig/Dial.guide:scaleX is not an avar"},
        {"Mark", ""},
        {"Nothing", "it drives no avar"},
        {"OtherRig", "/Char/Other/Dial.avars:x is on another rig"},
        {"Twice", "two callbacks answer drag"},
        {"NoCallback", "/Char/Rig/Dial is not a widget callback"},
        {"FewRanges", "it drives 2 avars and has ranges for 1"},
        {"FlatRange", "its range for /Char/Rig/Dial.avars:x goes nowhere"},
        {"Backwards", ""},
        {"FallingRange", "its range does not rise"},
        {"FarDefault", "its default is outside its range"},
    };
    for (const auto &[name, problem] : expected) {
        const std::string said = Problem(scene, dial + name);
        Check(said == problem, dial + name + " says \"" + said + "\"");
    }
    Check(Problem(scene, "/Char/Rig/Loose/Unowned") == "not read" &&
              Problem(scene, "/Char/NoRig/OffRig") == "not read",
          "a widget with no control above it, or off every rig, is left out");
    ovrig_scene_close(scene);
}

} // namespace

int
main(int argc, char **argv)
{
    if (argc < 3) {
        std::fprintf(stderr,
                     "usage: testOvrigWidgets <example> <scratch directory>\n");
        return 2;
    }
    const std::string scratch = argv[2];
    std::filesystem::create_directories(scratch);
    CheckExample(argv[1], scratch);
    CheckProblems(scratch);
    if (gFailures) {
        std::fprintf(stderr, "%d failure(s)\n", gFailures);
        return 1;
    }
    std::printf("testOvrigWidgets: ok\n");
    return 0;
}
