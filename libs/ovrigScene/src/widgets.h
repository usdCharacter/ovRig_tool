// Viewport widgets: the handles a rig brings with it. RigExecWidget prims,
// and controls with RigExecWidgetAPI applied, say what to draw, what it moves
// with, which avars it drives and which ops a drag runs. They are read from
// the composed stage and nowhere else: which layer or arc brought an opinion
// is never asked. The attributes' defaults are the schema's, held here too,
// so a stage reads the same when the RigExec schema on the plugin path is
// older than the widget types.
#ifndef OVRIG_SCENE_WIDGETS_H
#define OVRIG_SCENE_WIDGETS_H

#include "pxr/base/gf/vec2d.h"
#include "pxr/base/gf/vec2f.h"
#include "pxr/base/gf/vec3d.h"
#include "pxr/usd/usd/prim.h"
#include "pxr/usd/usd/stage.h"

#include <optional>
#include <string>
#include <vector>

PXR_NAMESPACE_USING_DIRECTIVE

namespace ovrig {

// How one gesture becomes avar values: registered op names, run in order.
struct WidgetCallback {
    SdfPath prim;
    std::string event;
    std::vector<std::string> ops;
    // The callback's inputs:<op>:<setting> numbers, named "<op>:<setting>".
    std::vector<std::pair<std::string, double>> settings;
};

struct Widget {
    UsdPrim prim;
    // The nearest RigExecControl at or above the prim: what a pick selects.
    SdfPath owner;
    // The prim is a control whose own guide shape has the drag.
    bool ownGuide = false;
    std::string kind = "guide";
    std::string space = "frame";
    std::string anchor = "bottomLeft";
    std::string text;
    GfVec2f position{24.0f, 24.0f};
    GfVec2f size{120.0f, 24.0f};
    // guide:source, else the owner: the frames the widget is placed by.
    std::vector<SdfPath> sources;
    GfVec3d offset{0.0};
    GfVec3d scale{1.0};
    // The avars a drag edits, in order.
    std::vector<SdfPath> drives;
    // Where each of them is at the two ends of the widget's travel; empty
    // for the avars' own limits.
    std::vector<GfVec2d> driveRanges;
    // The widget's own value at the two ends, and where it rests, which is
    // where the avars' own defaults put it when nothing is authored.
    GfVec2d range{0.0, 1.0};
    std::optional<double> rest;
    std::vector<WidgetCallback> callbacks;
    // Why the widget cannot be dragged; empty when the stage says it can.
    std::string problem;
};

// Every widget of the stage's rigs, in stage order. One with no control above
// it has no owner to select and is left out.
std::vector<Widget> ReadWidgets(const UsdStageRefPtr &stage);

} // namespace ovrig

#endif
