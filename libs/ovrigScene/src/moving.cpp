// Which prims outside the rigs time moves -- see moving.h.
#include "moving.h"

#include "pxr/base/tf/stringUtils.h"
#include "pxr/usd/usd/attribute.h"
#include "pxr/usd/usd/primFlags.h"
#include "pxr/usd/usd/tokens.h"
#include "pxr/usd/usdGeom/subset.h"
#include "pxr/usd/usdGeom/tokens.h"
#include "pxr/usd/usdShade/material.h"
#include "pxr/usd/usdShade/materialBindingAPI.h"
#include "pxr/usd/usdShade/tokens.h"

#include <algorithm>
#include <cstddef>
#include <iterator>

namespace ovrig {

namespace {

// More changes than this with no reader are read as the whole stage.
constexpr size_t kMostChanged = 1024;

bool
IsRigPrim(const UsdPrim &prim)
{
    return TfStringStartsWith(prim.GetTypeName().GetString(), "RigExec");
}

bool
HasClips(const UsdPrim &prim)
{
    return prim.HasAuthoredMetadata(UsdTokens->clips);
}

// Whether a property is one of the rigs' own: what they make of it reaches the
// view as poses.
bool
IsRigName(const std::string &name)
{
    return TfStringStartsWith(name, "avars:") ||
           TfStringStartsWith(name, "rigExec:");
}

// With `clips`, value clips may move an attribute no layer names.
bool
Moves(const UsdPrim &prim, bool clips)
{
    const std::vector<UsdAttribute> attributes =
        clips ? prim.GetAttributes() : prim.GetAuthoredAttributes();
    return std::any_of(attributes.begin(), attributes.end(),
                       [](const UsdAttribute &attr) {
                           return !IsRigName(attr.GetName().GetString()) &&
                                  attr.ValueMightBeTimeVarying();
                       });
}

// Whether anything under a prototype moves.
bool
MovesUnder(const UsdPrim &prim, bool clips)
{
    for (const UsdPrim &child :
         prim.GetFilteredChildren(UsdPrimDefaultPredicate)) {
        const bool under = clips || HasClips(child);
        if ((!IsRigPrim(child) && Moves(child, under)) ||
            MovesUnder(child.IsInstance() ? child.GetPrototype() : child,
                       under)) {
            return true;
        }
    }
    return false;
}

// Whether a subset's faces show another material than the rest of its mesh
// does: one that has none of its own is a list a renderer never looks at.
bool
HasItsOwnMaterial(const UsdPrim &subset)
{
    const UsdShadeMaterialBindingAPI own(subset);
    const UsdShadeMaterialBindingAPI mesh(subset.GetParent());
    const TfToken purposes[] = {UsdShadeTokens->allPurpose,
                                UsdShadeTokens->preview, UsdShadeTokens->full};
    return std::any_of(std::begin(purposes), std::end(purposes),
                       [&](const TfToken &purpose) {
                           return own.ComputeBoundMaterial(purpose).GetPath() !=
                                  mesh.ComputeBoundMaterial(purpose).GetPath();
                       });
}

} // namespace

bool
DrawnByItself(const UsdStageRefPtr &stage, const SdfPath &property)
{
    const std::string &name = property.GetName();
    if (!property.IsPropertyPath() || IsRigName(name) ||
        TfStringStartsWith(name, "ui:") ||
        TfStringStartsWith(name, "subsetFamily:")) {
        return false;
    }
    const UsdPrim prim = stage->GetPrimAtPath(property.GetPrimPath());
    if (!prim || IsRigPrim(prim)) {
        return false;
    }
    const TfToken &token = property.GetNameToken();
    if (prim.IsA<UsdGeomSubset>() && (token == UsdGeomTokens->indices ||
                                      token == UsdGeomTokens->elementType ||
                                      token == UsdGeomTokens->familyName)) {
        return HasItsOwnMaterial(prim);
    }
    return true;
}

void
MovingPrims::Changed(const SdfPath &path, bool below)
{
    if (_all) {
        return;
    }
    // The root's own path has no prim path: a layer muted, heard again or
    // added that holds the root prims is named by it.
    const SdfPath prim = path.GetAbsoluteRootOrPrimPath();
    if (_changed.size() >= kMostChanged ||
        (below && prim == SdfPath::AbsoluteRootPath())) {
        _all = true;
        _changed.clear();
        return;
    }
    bool &under = _changed[prim];
    under = under || below;
}

void
MovingPrims::Look(const UsdPrim &prim, bool clips, bool below)
{
    clips = clips || HasClips(prim);
    if (!prim.IsPseudoRoot() &&
        ((!IsRigPrim(prim) && Moves(prim, clips)) ||
         (prim.IsInstance() && MovesUnder(prim.GetPrototype(), clips)))) {
        _moving.insert(prim.GetPath());
    }
    if (below) {
        for (const UsdPrim &child :
             prim.GetFilteredChildren(UsdPrimDefaultPredicate)) {
            Look(child, clips, true);
        }
    }
}

const std::set<SdfPath> &
MovingPrims::Read(const UsdStageRefPtr &stage)
{
    // What changed in a prototype changed in instances that no notice names.
    for (const auto &[path, below] : _changed) {
        const UsdPrim prim = stage->GetPrimAtPath(path);
        _all = _all || UsdPrim::IsPathInPrototype(path) ||
               (prim && prim.IsInPrototype());
    }
    if (_all) {
        _all = false;
        _changed.clear();
        _moving.clear();
        Look(stage->GetPseudoRoot(), false, true);
        return _moving;
    }
    for (const auto &[path, below] : _changed) {
        if (below) {
            for (auto it = _moving.lower_bound(path);
                 it != _moving.end() && it->HasPrefix(path);) {
                it = _moving.erase(it);
            }
        } else {
            _moving.erase(path);
        }
        const UsdPrim prim = stage->GetPrimAtPath(path);
        if (!prim || prim.IsPseudoRoot() || !UsdPrimDefaultPredicate(prim)) {
            continue;
        }
        bool clips = false;
        for (UsdPrim above = prim.GetParent(); above && !clips;
             above = above.GetParent()) {
            clips = HasClips(above);
        }
        Look(prim, clips, below);
    }
    _changed.clear();
    return _moving;
}

} // namespace ovrig
