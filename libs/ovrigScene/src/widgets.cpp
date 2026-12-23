// Viewport widgets -- see widgets.h.
#include "widgets.h"

#include "pxr/base/tf/stringUtils.h"
#include "pxr/base/tf/token.h"
#include "pxr/base/vt/array.h"
#include "pxr/usd/sdf/listOp.h"
#include "pxr/usd/usd/attribute.h"
#include "pxr/usd/usd/primRange.h"
#include "pxr/usd/usd/relationship.h"
#include "pxr/usd/usd/tokens.h"

#include <algorithm>
#include <cmath>
#include <set>

namespace ovrig {
namespace {

struct Tokens {
    TfToken root{"RigExecRoot"}, control{"RigExecControl"},
        joint{"RigExecJoint"}, widget{"RigExecWidget"},
        widgetApi{"RigExecWidgetAPI"}, callback{"RigExecWidgetCallback"};
    TfToken kind{"rigExec:widget:kind"}, space{"rigExec:widget:space"},
        anchor{"rigExec:widget:anchor"}, drives{"rigExec:widget:drives"},
        callbacks{"rigExec:widget:callbacks"},
        driveRanges{"rigExec:widget:driveRanges"},
        range{"rigExec:widget:range"}, rest{"rigExec:widget:default"};
    TfToken event{"rigExec:callback:event"}, ops{"rigExec:callback:ops"};
    TfToken position{"ui:position"}, size{"ui:size"}, text{"ui:text"};
    TfToken source{"guide:source"}, offset{"guide:offset"};
    TfToken scale[3] = {TfToken("guide:scaleX"), TfToken("guide:scaleY"),
                        TfToken("guide:scaleZ")};
};

const Tokens &
T()
{
    static const Tokens *tokens = new Tokens;
    return *tokens;
}

template <typename V>
void
Read(const UsdPrim &prim, const TfToken &name, V *out)
{
    const UsdAttribute attr = prim.GetAttribute(name);
    V value;
    if (attr && attr.Get(&value)) {
        *out = value;
    }
}

void
ReadToken(const UsdPrim &prim, const TfToken &name, std::string *out)
{
    TfToken token(*out);
    Read(prim, name, &token);
    *out = token.GetString();
}

// Whether the API is applied. A schema the registry does not know is not in
// GetAppliedSchemas, so the composed metadata is asked as well.
bool
HasWidgetApi(const UsdPrim &prim)
{
    const TfToken &api = T().widgetApi;
    const TfTokenVector known = prim.GetAppliedSchemas();
    if (std::find(known.begin(), known.end(), api) != known.end()) {
        return true;
    }
    SdfTokenListOp authored;
    return prim.GetMetadata(UsdTokens->apiSchemas, &authored) &&
           authored.HasItem(api);
}

// A relationship's composed targets. False when composing them reported an
// error, which is how USD says it dropped one.
bool
Targets(const UsdPrim &prim, const TfToken &name, SdfPathVector *out)
{
    out->clear();
    const UsdRelationship rel = prim.GetRelationship(name);
    if (!rel || !rel.HasAuthoredTargets()) {
        return true;
    }
    return rel.GetTargets(out);
}

void
Report(Widget *widget, const std::string &problem)
{
    if (widget->problem.empty()) {
        widget->problem = problem;
    }
}

void
ReadDrives(const UsdStageRefPtr &stage, const SdfPath &rig, Widget *widget)
{
    const Tokens &t = T();
    SdfPathVector targets;
    if (!Targets(widget->prim, t.drives, &targets)) {
        Report(widget, "a drive target did not compose");
    }
    for (const SdfPath &target : targets) {
        widget->drives.push_back(target);
        const UsdAttribute attr = stage->GetAttributeAtPath(target);
        const TfToken type = attr ? attr.GetPrim().GetTypeName() : TfToken();
        if (!attr || !TfStringStartsWith(target.GetName(), "avars:") ||
            (type != t.control && type != t.joint)) {
            Report(widget, target.GetString() + " is not an avar");
        } else if (!target.HasPrefix(rig)) {
            Report(widget, target.GetString() + " is on another rig");
        }
    }
}

// The widget's own value: its range, its default and a range a drive.
void
ReadValue(Widget *widget)
{
    const Tokens &t = T();
    Read(widget->prim, t.range, &widget->range);
    const GfVec2d &range = widget->range;
    if (!std::isfinite(range[0]) || !std::isfinite(range[1]) ||
        !(range[0] < range[1])) {
        Report(widget, "its range does not rise");
        widget->range = GfVec2d(0.0, 1.0);
    }
    const UsdAttribute rest = widget->prim.GetAttribute(t.rest);
    double value = 0.0;
    if (rest && rest.Get(&value)) {
        if (value >= widget->range[0] && value <= widget->range[1]) {
            widget->rest = value;
        } else {
            Report(widget, "its default is outside its range");
        }
    }
    VtVec2dArray ranges;
    Read(widget->prim, t.driveRanges, &ranges);
    if (ranges.empty()) {
        return;
    }
    if (ranges.size() != widget->drives.size()) {
        Report(widget, "it drives " + std::to_string(widget->drives.size()) +
                           " avars and has ranges for " +
                           std::to_string(ranges.size()));
        return;
    }
    for (size_t i = 0; i < ranges.size(); ++i) {
        const double width = ranges[i][1] - ranges[i][0];
        if (!std::isfinite(width) || width == 0.0) {
            Report(widget, "its range for " + widget->drives[i].GetString() +
                               " goes nowhere");
            return;
        }
    }
    widget->driveRanges.assign(ranges.begin(), ranges.end());
}

void
ReadCallbacks(const UsdStageRefPtr &stage, Widget *widget)
{
    const Tokens &t = T();
    SdfPathVector targets;
    if (!Targets(widget->prim, t.callbacks, &targets)) {
        Report(widget, "a callback target did not compose");
    }
    std::set<std::string> events;
    for (const SdfPath &target : targets) {
        const UsdPrim prim = stage->GetPrimAtPath(target);
        if (!prim || prim.GetTypeName() != t.callback) {
            Report(widget, target.GetString() + " is not a widget callback");
            continue;
        }
        WidgetCallback callback;
        callback.prim = target;
        callback.event = "drag";
        ReadToken(prim, t.event, &callback.event);
        VtTokenArray ops;
        Read(prim, t.ops, &ops);
        for (const TfToken &op : ops) {
            callback.ops.push_back(op.GetString());
        }
        for (const UsdAttribute &attr : prim.GetAuthoredAttributes()) {
            const std::string name = attr.GetName().GetString();
            if (!TfStringStartsWith(name, "inputs:")) {
                continue;
            }
            VtValue value;
            if (attr.Get(&value) && value.CanCast<double>()) {
                callback.settings.emplace_back(
                    name.substr(7),
                    value.Cast<double>().UncheckedGet<double>());
            }
        }
        if (!events.insert(callback.event).second) {
            Report(widget, "two callbacks answer " + callback.event);
        }
        widget->callbacks.push_back(std::move(callback));
    }
}

} // namespace

std::vector<Widget>
ReadWidgets(const UsdStageRefPtr &stage)
{
    const Tokens &t = T();
    std::vector<Widget> widgets;
    for (const UsdPrim &root : stage->Traverse()) {
        if (root.GetTypeName() != t.root) {
            continue;
        }
        for (const UsdPrim &prim : UsdPrimRange(root)) {
            const bool ownGuide =
                prim.GetTypeName() == t.control && HasWidgetApi(prim);
            if (!ownGuide && prim.GetTypeName() != t.widget) {
                continue;
            }
            UsdPrim owner = prim;
            while (owner && owner != root && owner.GetTypeName() != t.control) {
                owner = owner.GetParent();
            }
            if (!owner || owner == root) {
                continue;
            }
            Widget widget;
            widget.prim = prim;
            widget.owner = owner.GetPath();
            widget.ownGuide = ownGuide;
            if (!ownGuide) {
                ReadToken(prim, t.kind, &widget.kind);
                ReadToken(prim, t.space, &widget.space);
                ReadToken(prim, t.anchor, &widget.anchor);
                Read(prim, t.text, &widget.text);
                Read(prim, t.position, &widget.position);
                Read(prim, t.size, &widget.size);
                SdfPathVector sources;
                if (!Targets(prim, t.source, &sources)) {
                    Report(&widget, "a guide:source target did not compose");
                }
                widget.sources.assign(sources.begin(), sources.end());
            }
            if (widget.sources.empty()) {
                widget.sources.push_back(widget.owner);
            }
            Read(prim, t.offset, &widget.offset);
            for (int k = 0; k < 3; ++k) {
                Read(prim, t.scale[k], &widget.scale[k]);
            }
            ReadDrives(stage, root.GetPath(), &widget);
            ReadValue(&widget);
            ReadCallbacks(stage, &widget);
            // One with neither only marks its place and selects its owner.
            if (widget.drives.empty() && !widget.callbacks.empty()) {
                Report(&widget, "it drives no avar");
            }
            widgets.push_back(std::move(widget));
        }
    }
    return widgets;
}

} // namespace ovrig
