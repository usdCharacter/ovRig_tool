// What the scene's lists are made of -- see stageIndex.h.
#include "stageIndex.h"

#include "pxr/base/tf/stringUtils.h"
#include "pxr/base/tf/token.h"
#include "pxr/usd/usd/attribute.h"
#include "pxr/usd/usd/primRange.h"
#include "pxr/usd/usd/relationship.h"

#include <algorithm>
#include <set>

namespace ovrig {
namespace {

// Whether a prim of a type that moves nothing is one the lists read. All are
// but those named here, so that a type nobody thought of is read again.
bool
IsListed(const TfToken &type)
{
    static const std::set<TfToken> kNone{
        TfToken("Scope"),
        TfToken("BlendShape"),
        TfToken("RigExecBlendInput"),
        TfToken("RigExecBlendSample"),
        TfToken("RigExecPoseInterpolator"),
        TfToken("RigExecPose"),
        TfToken("RigExecStaticWeight"),
    };
    return !kNone.count(type);
}

} // namespace

bool
StageIndex::Read(const UsdPrim &prim, Row *row)
{
    static const TfToken kMoves("rigExec:moves");
    static const TfToken kAnimLayer("RigExecAnimLayer");
    static const TfToken kBlendShapes("RigExecBlendShapeMover");
    static const TfToken kLimb("RigExecIkFkMatchConstraint");
    static const TfToken kSpace("RigExecSpaceSwitch");
    const TfToken &type = prim.GetTypeName();
    if (const UsdRelationship moves = prim.GetRelationship(kMoves)) {
        moves.GetTargets(&row->moves);
        row->part = Mover;
        row->part |= type == kBlendShapes ? BlendShapes : 0;
        row->part |= type == kLimb || type == kSpace ? Other : 0;
        row->layer = prim.GetParent().GetTypeName() == kAnimLayer;
    } else if (IsListed(type)) {
        row->part = Other;
    }
    row->traversed = UsdPrimDefaultPredicate(prim);
    return row->part != 0;
}

void
StageIndex::Walk(const UsdStageRefPtr &stage, const SdfPath &from)
{
    const UsdPrim root = stage->GetPrimAtPath(from);
    if (!root) {
        return;
    }
    for (const UsdPrim &prim : UsdPrimRange::AllPrims(root)) {
        Row row;
        if (!prim.IsPseudoRoot() && Read(prim, &row)) {
            _rows.insert_or_assign(prim.GetPath(), std::move(row));
        }
    }
}

const std::map<SdfPath, StageIndex::Row> &
StageIndex::Rows(const UsdStageRefPtr &stage)
{
    if (!_read) {
        Walk(stage, SdfPath::AbsoluteRootPath());
        _read = true;
    }
    return _rows;
}

bool
StageIndex::Wired(const Row &row) const
{
    return std::any_of(row.moves.begin(), row.moves.end(),
                       [&](const SdfPath &target) {
                           const auto it = _rows.find(target.GetPrimPath());
                           return it != _rows.end() &&
                                  (it->second.part & Other);
                       });
}

bool
StageIndex::BelowShapes(const SdfPath &path) const
{
    for (SdfPath at = path.GetPrimPath().GetParentPath();
         at.IsPrimPath(); at = at.GetParentPath()) {
        const auto it = _rows.find(at);
        if (it != _rows.end()) {
            return it->second.part & BlendShapes;
        }
    }
    return false;
}

bool
StageIndex::OfShapes(const SdfPath &path) const
{
    for (SdfPath at = path.GetPrimPath(); at.IsPrimPath();
         at = at.GetParentPath()) {
        const auto it = _rows.find(at);
        if (it == _rows.end()) {
            continue;
        }
        const SdfPathVector &moves = it->second.moves;
        if (it->second.part & BlendShapes) {
            return at != path.GetPrimPath();
        }
        return !moves.empty() &&
               std::all_of(
                   moves.begin(), moves.end(),
                   [&](const SdfPath &target) { return BelowShapes(target); });
    }
    return false;
}

bool
StageIndex::OnlyOfShapes(const SdfPath &prim, bool *any) const
{
    auto it = _rows.lower_bound(prim);
    for (; it != _rows.end() && it->first.HasPrefix(prim); ++it) {
        *any = true;
        if (!OfShapes(it->first)) {
            return false;
        }
    }
    return true;
}

uint32_t
StageIndex::Changed(const UsdStageRefPtr &stage, const SdfPath &path,
                    bool *wired)
{
    if (!_read) {
        // Nothing was listed by it yet.
        *wired = true;
        return ~0u;
    }
    static const TfToken kMoves("rigExec:moves");
    uint32_t parts = 0;
    if (path.IsPropertyPath()) {
        const auto it = _rows.find(path.GetPrimPath());
        if (path.GetNameToken() == kMoves) {
            const UsdPrim prim = stage->GetPrimAtPath(path.GetPrimPath());
            Row row;
            *wired = *wired || (it != _rows.end() && Wired(it->second));
            if (prim && Read(prim, &row)) {
                *wired = *wired || Wired(row);
                parts = row.part;
                _rows.insert_or_assign(prim.GetPath(), std::move(row));
            }
        }
        const auto now = _rows.find(path.GetPrimPath());
        return parts | (now == _rows.end() ? 0 : now->second.part);
    }
    const auto below = [&](const auto &each) {
        auto it = _rows.lower_bound(path);
        while (it != _rows.end() && it->first.HasPrefix(path)) {
            each(it->second);
            ++it;
        }
        return it;
    };
    const auto tell = [&](const Row &row) {
        parts |= row.part;
        *wired = *wired || Wired(row);
    };
    const auto end = below(tell);
    _rows.erase(_rows.lower_bound(path), end);
    Walk(stage, path);
    below(tell);
    return parts;
}

namespace {

const TfToken kInterpolator("RigExecPoseInterpolator");
const TfToken kBlendInput("RigExecBlendInput");
const TfToken kWeight("inputs:weight");

} // namespace

void
PoseIndex::Read(const UsdStageRefPtr &stage)
{
    if (_read) {
        return;
    }
    _interpolators.clear();
    _driven.clear();
    _known.clear();
    for (const UsdPrim &prim : stage->Traverse()) {
        const TfToken &type = prim.GetTypeName();
        if (type == kInterpolator) {
            _interpolators.push_back(prim.GetPath());
        } else if (type == kBlendInput) {
            SdfPathVector sources;
            if (const UsdAttribute weight = prim.GetAttribute(kWeight)) {
                weight.GetConnections(&sources);
            }
            for (const SdfPath &source : sources) {
                _driven.emplace(source.GetPrimPath(), prim.GetPath());
            }
        } else {
            continue;
        }
        _known.insert(prim.GetPath());
    }
    _read = true;
}

const SdfPathVector &
PoseIndex::Interpolators(const UsdStageRefPtr &stage)
{
    Read(stage);
    return _interpolators;
}

const std::map<SdfPath, SdfPath> &
PoseIndex::Driven(const UsdStageRefPtr &stage)
{
    Read(stage);
    return _driven;
}

void
PoseIndex::Changed(const UsdStageRefPtr &stage, const SdfPath &path)
{
    if (!_read) {
        return;
    }
    if (path.IsPropertyPath()) {
        _read = path.GetNameToken() != kWeight ||
                !_known.count(path.GetPrimPath());
        return;
    }
    const auto was = _known.lower_bound(path);
    if (was != _known.end() && was->HasPrefix(path)) {
        _read = false;
        return;
    }
    if (const UsdPrim root = stage->GetPrimAtPath(path)) {
        for (const UsdPrim &prim : UsdPrimRange(root)) {
            const TfToken &type = prim.GetTypeName();
            if (type == kInterpolator || type == kBlendInput) {
                _read = false;
                return;
            }
        }
    }
}

} // namespace ovrig
