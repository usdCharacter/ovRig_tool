// Control wires: the guide curves a RigExecControl draws as, in the
// control's own frame, for the viewport to place at the posed control and
// pick by. The shapes follow rigExecSchema's guide:* attributes (unit
// circle, box, cube, sphere, diamond, pyramid, or custom polylines; plane
// normal, per-axis scale, orient, offset), and a connected opacity follows
// its source the way the imaging bridge does.
#ifndef OVRIG_SCENE_GUIDES_H
#define OVRIG_SCENE_GUIDES_H

#include "pxr/base/gf/vec3f.h"
#include "pxr/base/gf/vec4f.h"
#include "pxr/usd/usd/attributeQuery.h"
#include "pxr/usd/usd/prim.h"
#include "pxr/usd/usd/timeCode.h"

#include <cstdint>
#include <set>
#include <vector>

PXR_NAMESPACE_USING_DIRECTIVE

namespace ovrig {

// One polyline of a control's wire.
struct GuideLine {
    SdfPath control;
    GfVec4f rgba{1.0f, 0.85f, 0.2f, 1.0f};
    uint32_t first = 0; // into the points
    uint32_t count = 0;
};

class GuideIndex {
public:
    // Reads every wire control's shape again.
    void Build(const std::vector<UsdPrim> &controls);

    // The lines of the controls visible at a time, coloured for it, and
    // the points they index (control-local).
    void Lines(UsdTimeCode time, std::vector<GuideLine> *lines);
    // The same at another time, with nothing edited since the last call to
    // either: reads only the values that may be others there, of attributes
    // resolved by then, as a play asks for them in every frame.
    void LinesAt(UsdTimeCode time, std::vector<GuideLine> *lines);
    // Whether the lines last asked for may be others at another time.
    bool Varies() const
    {
        return _varies;
    }
    // Whether the lines last asked for take a colour or an opacity from an
    // attribute, or from one of a prim or of those under it.
    bool Follows(const SdfPath &path) const
    {
        const auto from = _sources.lower_bound(path);
        return from != _sources.end() && from->HasPrefix(path);
    }
    const std::vector<GfVec3f> &Points() const
    {
        return _points;
    }

private:
    // An attribute, resolved, and the one it is connected to, whose value
    // goes before its own.
    struct Value {
        UsdAttributeQuery source, own;
        bool varies = false;
        void Resolve(const UsdAttribute &attr);
    };
    struct Control {
        UsdPrim prim;
        uint32_t firstLine = 0;
        uint32_t lineCount = 0;
        // As last read, and whether either can be another at another time.
        bool visible = false, hides = false;
        Value color, opacity;
        bool invert = false;
        float floor = 0.15f;
        GfVec4f rgba{1.0f, 0.85f, 0.2f, 1.0f};
    };
    static bool Visible(const Control &control, UsdTimeCode time);
    static GfVec4f Colour(const Control &control, UsdTimeCode time);
    void Shown(std::vector<GuideLine> *lines) const;
    std::vector<Control> _controls;
    std::vector<GuideLine> _lines;
    std::vector<GfVec3f> _points;
    std::set<SdfPath> _sources;
    bool _varies = false;
};

} // namespace ovrig

#endif
