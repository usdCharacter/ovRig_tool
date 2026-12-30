// Control wires -- see guides.h.
#include "guides.h"

#include "pxr/base/gf/quatf.h"
#include "pxr/base/gf/vec3d.h"
#include "pxr/base/tf/token.h"
#include "pxr/base/vt/array.h"
#include "pxr/usd/usd/attribute.h"
#include "pxr/usd/usd/stage.h"
#include "pxr/usd/usdGeom/imageable.h"
#include "pxr/usd/usdGeom/tokens.h"

#include <algorithm>
#include <cmath>
#include <functional>
#include <map>

namespace ovrig {
namespace {

struct Tokens {
    TfToken shape{"guide:shape"};
    TfToken points{"guide:points"};
    TfToken counts{"guide:curveVertexCounts"};
    TfToken planeNormal{"guide:planeNormal"};
    TfToken drawMode{"guide:drawMode"};
    TfToken scale[3] = {TfToken("guide:scaleX"), TfToken("guide:scaleY"),
                        TfToken("guide:scaleZ")};
    TfToken offset{"guide:offset"};
    TfToken orient{"guide:orient"};
    TfToken color{"guide:displayColor"};
    TfToken opacity{"guide:displayOpacity"};
    TfToken invert{"guide:displayOpacityInvert"};
    TfToken floor{"guide:displayOpacityMin"};
    TfToken circle{"circle"}, box{"box"}, cube{"cube"}, sphere{"sphere"},
        diamond{"diamond"}, pyramid{"pyramid"}, custom{"custom"},
        geometry{"geometry"}, x{"X"}, z{"Z"};
};

const Tokens &
T()
{
    static const Tokens *tokens = new Tokens;
    return *tokens;
}

using Polyline = std::vector<GfVec3f>;

template <typename V>
bool
Read(const UsdPrim &prim, const TfToken &name, V *out,
     UsdTimeCode time = UsdTimeCode::Default())
{
    const UsdAttribute attr = prim.GetAttribute(name);
    return attr && attr.Get(out, time);
}

Polyline
Ring(int a, int b, int n = 32)
{
    Polyline ring;
    for (int i = 0; i <= n; ++i) {
        const double t = 2.0 * M_PI * i / n;
        GfVec3f p(0.0f);
        p[a] = float(std::cos(t));
        p[b] = float(std::sin(t));
        ring.push_back(p);
    }
    return ring;
}

Polyline
Square(int a, int b, float level = 0.0f, int along = -1, bool tilted = false)
{
    Polyline square;
    for (int i = 0; i <= 4; ++i) {
        GfVec3f p(0.0f);
        if (along >= 0) {
            p[along] = level;
        }
        const int k = i % 4;
        if (tilted) {
            // Corners on the axes: a diamond's equator.
            const float s = (k < 2) ? 1.0f : -1.0f;
            p[(k % 2) ? b : a] = s;
        } else {
            p[a] = (k == 0 || k == 3) ? 1.0f : -1.0f;
            p[b] = (k < 2) ? 1.0f : -1.0f;
        }
        square.push_back(p);
    }
    return square;
}

// The unit shape, planar ones in XZ with their normal on +Y.
std::vector<Polyline>
UnitShape(const TfToken &shape)
{
    const Tokens &t = T();
    if (shape == t.circle) {
        return {Ring(0, 2)};
    }
    if (shape == t.box) {
        return {Square(0, 2)};
    }
    if (shape == t.sphere) {
        return {Ring(0, 2), Ring(0, 1), Ring(1, 2)};
    }
    if (shape == t.cube) {
        std::vector<Polyline> lines = {Square(0, 2, -1.0f, 1),
                                       Square(0, 2, 1.0f, 1)};
        for (float x : {-1.0f, 1.0f}) {
            for (float z : {-1.0f, 1.0f}) {
                lines.push_back({GfVec3f(x, -1, z), GfVec3f(x, 1, z)});
            }
        }
        return lines;
    }
    if (shape == t.diamond) {
        return {Square(0, 1, 0, -1, true), Square(1, 2, 0, -1, true),
                Square(0, 2, 0, -1, true)};
    }
    if (shape == t.pyramid) {
        std::vector<Polyline> lines = {Square(0, 2, -1.0f, 1)};
        for (float x : {-1.0f, 1.0f}) {
            for (float z : {-1.0f, 1.0f}) {
                lines.push_back({GfVec3f(x, -1, z), GfVec3f(0, 1, 0)});
            }
        }
        return lines;
    }
    return {};
}

// The value of what an attribute is connected to, when it is and has one of
// the kind.
template <typename V>
bool
Connected(const UsdAttributeQuery &source, UsdTimeCode time, V *out)
{
    VtValue held;
    if (!source.IsValid() || !source.Get(&held, time) || !held.CanCast<V>()) {
        return false;
    }
    *out = held.Cast<V>().template UncheckedGet<V>();
    return true;
}

} // namespace

void
GuideIndex::Build(const std::vector<UsdPrim> &controls)
{
    const Tokens &t = T();
    _controls.clear();
    _lines.clear();
    _points.clear();
    for (const UsdPrim &prim : controls) {
        TfToken shape = t.circle, mode, normal;
        Read(prim, t.shape, &shape);
        Read(prim, t.drawMode, &mode);
        Read(prim, t.planeNormal, &normal);
        std::vector<Polyline> lines;
        if (shape == t.custom) {
            VtVec3fArray points;
            VtIntArray counts;
            Read(prim, t.points, &points);
            Read(prim, t.counts, &counts);
            size_t at = 0, total = 0;
            bool valid = mode != t.geometry && !counts.empty();
            for (int count : counts) {
                valid = valid && count >= 2;
                total += size_t(std::max(count, 0));
            }
            if (!valid || total != points.size()) {
                continue;
            }
            for (int count : counts) {
                lines.emplace_back(points.begin() + at,
                                   points.begin() + at + count);
                at += size_t(count);
            }
        } else {
            lines = UnitShape(shape);
            const bool planar = shape == t.circle || shape == t.box;
            if (planar && (normal == t.x || normal == t.z)) {
                const int to = normal == t.x ? 0 : 2;
                for (Polyline &line : lines) {
                    for (GfVec3f &p : line) {
                        std::swap(p[1], p[to]);
                    }
                }
            }
        }
        if (lines.empty()) {
            continue;
        }
        GfVec3f scale(1.0f);
        bool sized = true;
        for (int k = 0; k < 3; ++k) {
            double s = 1.0;
            Read(prim, t.scale[k], &s);
            sized = sized && std::isfinite(s) && s > 0.0;
            scale[k] = float(s);
        }
        if (!sized) {
            continue;
        }
        GfVec3d offset(0.0);
        GfQuatf orient(1.0f);
        Read(prim, t.offset, &offset);
        Read(prim, t.orient, &orient);
        orient.Normalize();
        Control control;
        control.prim = prim;
        control.firstLine = uint32_t(_lines.size());
        control.lineCount = uint32_t(lines.size());
        for (const Polyline &line : lines) {
            GuideLine out;
            out.control = prim.GetPath();
            out.first = uint32_t(_points.size());
            out.count = uint32_t(line.size());
            for (const GfVec3f &p : line) {
                _points.push_back(orient.Transform(GfCompMult(p, scale)) +
                                  GfVec3f(offset));
            }
            _lines.push_back(out);
        }
        _controls.push_back(control);
    }
}

bool
GuideIndex::Visible(const Control &control, UsdTimeCode time)
{
    return control.prim &&
           UsdGeomImageable(control.prim).ComputeVisibility(time) !=
               UsdGeomTokens->invisible;
}

void
GuideIndex::Value::Resolve(const UsdAttribute &attr)
{
    *this = Value();
    if (!attr) {
        return;
    }
    own = UsdAttributeQuery(attr);
    varies = own.ValueMightBeTimeVarying();
    SdfPathVector sources;
    if (attr.GetConnections(&sources) && !sources.empty()) {
        if (const UsdAttribute from =
                attr.GetStage()->GetAttributeAtPath(sources.front())) {
            source = UsdAttributeQuery(from);
            varies = varies || source.ValueMightBeTimeVarying();
        }
    }
}

GfVec4f
GuideIndex::Colour(const Control &control, UsdTimeCode time)
{
    GfVec3f color(1.0f, 0.85f, 0.2f);
    if (!Connected(control.color.source, time, &color) &&
        control.color.own.IsValid()) {
        control.color.own.Get(&color, time);
    }
    float opacity = 1.0f;
    double source = 1.0;
    if (Connected(control.opacity.source, time, &source)) {
        const double v = control.invert ? 1.0 - source : source;
        opacity = std::max(float(std::clamp(v, 0.0, 1.0)), control.floor);
    } else if (control.opacity.own.IsValid()) {
        control.opacity.own.Get(&opacity, time);
    }
    return GfVec4f(color[0], color[1], color[2],
                   std::clamp(opacity, 0.0f, 1.0f));
}

void
GuideIndex::Shown(std::vector<GuideLine> *lines) const
{
    lines->clear();
    for (const Control &control : _controls) {
        for (uint32_t i = 0; control.visible && i < control.lineCount; ++i) {
            lines->push_back(_lines[control.firstLine + i]);
            lines->back().rgba = control.rgba;
        }
    }
}

void
GuideIndex::LinesAt(UsdTimeCode time, std::vector<GuideLine> *lines)
{
    for (Control &control : _controls) {
        const bool seen = control.visible;
        if (control.hides) {
            control.visible = Visible(control, time);
        }
        // One that comes to light has not had its colour read.
        if (control.visible &&
            (control.color.varies || control.opacity.varies || !seen)) {
            control.rgba = Colour(control, time);
        }
    }
    Shown(lines);
}

void
GuideIndex::Lines(UsdTimeCode time, std::vector<GuideLine> *lines)
{
    const Tokens &t = T();
    _varies = false;
    _sources.clear();
    for (const Control &control : _controls) {
        for (const TfToken &name : {t.color, t.opacity}) {
            SdfPathVector sources;
            const UsdAttribute attr =
                control.prim ? control.prim.GetAttribute(name) : UsdAttribute();
            if (attr && attr.GetConnections(&sources) && !sources.empty()) {
                _sources.insert(sources.front());
            }
        }
    }
    // Whether each prim's visibility, or that of one it is under, does.
    std::map<SdfPath, bool> hides;
    const std::function<bool(const UsdPrim &)> hiding =
        [&](const UsdPrim &prim) -> bool {
        if (!prim || prim.IsPseudoRoot()) {
            return false;
        }
        const auto found = hides.find(prim.GetPath());
        if (found != hides.end()) {
            return found->second;
        }
        const UsdAttribute seen =
            prim.GetAttribute(UsdGeomTokens->visibility);
        const bool varies = (seen && seen.ValueMightBeTimeVarying()) ||
                            hiding(prim.GetParent());
        hides.emplace(prim.GetPath(), varies);
        return varies;
    };
    for (Control &control : _controls) {
        control.visible = false;
        if (!control.prim) {
            control.hides = false;
            control.color = control.opacity = Value();
            continue;
        }
        control.hides = hiding(control.prim);
        control.color.Resolve(control.prim.GetAttribute(t.color));
        control.opacity.Resolve(control.prim.GetAttribute(t.opacity));
        control.invert = false;
        control.floor = 0.15f;
        Read(control.prim, t.invert, &control.invert);
        Read(control.prim, t.floor, &control.floor);
        _varies = _varies || control.hides || control.color.varies ||
                  control.opacity.varies;
        control.visible = Visible(control, time);
        if (control.visible) {
            control.rgba = Colour(control, time);
        }
    }
    Shown(lines);
}

} // namespace ovrig
