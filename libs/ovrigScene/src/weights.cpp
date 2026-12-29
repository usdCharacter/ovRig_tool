// What a mover weights -- see weights.h.
#include "weights.h"

#include "rigExecMath/skinTable.h"
#include "rigExecMath/weightOps.h"
#include "rigExecScene/authoredRestSpace.h"
#include "rigExecScene/setupTransform.h"

#include "pxr/base/gf/matrix4d.h"
#include "pxr/base/tf/token.h"
#include "pxr/usd/usd/relationship.h"

#include <algorithm>
#include <cmath>
#include <stdexcept>

namespace ovrig {
namespace {

const TfToken &
Influences()
{
    static const TfToken token("rigExec:influences");
    return token;
}

SdfPathVector
Targets(const UsdPrim &prim, const TfToken &name)
{
    SdfPathVector targets;
    if (UsdRelationship rel = prim.GetRelationship(name)) {
        rel.GetForwardedTargets(&targets);
    }
    return targets;
}

float
Unit(double value)
{
    return float(std::min(std::max(value, 0.0), 1.0));
}

} // namespace

bool
IsWeightVolume(const UsdPrim &prim)
{
    if (!prim) {
        return false;
    }
    const std::string &type = prim.GetTypeName().GetString();
    return type == "RigExecSphereWeight" || type == "RigExecPlaneWeight" ||
           type == "RigExecCurveWeight";
}

bool
IsWeight(const UsdPrim &prim)
{
    if (!prim) {
        return false;
    }
    const std::string &type = prim.GetTypeName().GetString();
    return IsWeightVolume(prim) || type == "RigExecStaticWeight" ||
           type == "RigExecDynamicWeight" || type == "RigExecCombineWeight";
}

SdfPath
MoverWeightTarget(const UsdPrim &mover)
{
    return mover ? rigExec::RigExecFindWeightTarget(mover.GetStage(),
                                                    mover.GetPath())
                 : SdfPath();
}

bool
StaticWeightValues(const UsdPrim &node, size_t count, std::vector<float> *out)
{
    if (!node) {
        return false;
    }
    try {
        *out = rigExec::RigExecReadStaticWeight(node.GetStage(), node.GetPath(),
                                                count);
    } catch (const std::exception &) {
        return false;
    }
    return true;
}

std::optional<SkinTable>
ReadSkinTable(const UsdPrim &mover)
{
    try {
        return rigExec::RigExecReadSkinWeights(mover.GetStage(),
                                               mover.GetPath());
    } catch (const std::exception &) {
        return std::nullopt;
    }
}

size_t
SkinInfluenceCount(const UsdPrim &mover)
{
    return Targets(mover, Influences()).size();
}

void
ReadInfluenceRests(const UsdPrim &mover, const UsdPrim &mesh,
                   std::vector<GfVec3f> *rests, std::vector<std::string> *names,
                   std::string *why)
{
    // Joints rest in the space of the prim the rig is on; the mesh may have
    // a transform of its own under it.
    UsdPrim rig = mover;
    while (rig && rig.GetTypeName() != "RigExecRoot") {
        rig = rig.GetParent();
    }
    GfMatrix4d toAsset(1.0), toMesh(1.0);
    SdfPathVector reads;
    if (!rig || !mesh) {
        *why = "the skin is in no rig";
        return;
    }
    if (!rigExec::RigExecSetupTransform(
            rigExec::RigExecStageXformReader{get_pointer(mover.GetStage())},
            mesh.GetPath(), rig.GetPath().GetParentPath(), &toAsset, &toMesh,
            &reads, why)) {
        return;
    }
    // Together: the joints of a character share most of their way up, and
    // the hand that takes the skin waits for this.
    const SdfPathVector influences = Targets(mover, Influences());
    std::vector<UsdPrim> joints;
    joints.reserve(influences.size());
    for (const SdfPath &path : influences) {
        joints.push_back(mover.GetStage()->GetPrimAtPath(path));
    }
    std::vector<bool> rigid;
    const std::vector<GfMatrix4d> spaces =
        rigExec::RigExecAuthoredGuideRestSpaces(joints, UsdTimeCode::Default(),
                                                &rigid);
    for (size_t i = 0; i < influences.size(); ++i) {
        if (!rigid[i]) {
            *why = influences[i].GetString() + " has no rest to pair it by";
            rests->clear();
            names->clear();
            return;
        }
        rests->push_back(
            GfVec3f(toMesh.Transform(spaces[i].ExtractTranslation())));
        names->push_back(influences[i].GetString());
    }
}

namespace {

// A row as each influence it has any weight of, once, in order.
using Row = std::vector<std::pair<int, float>>;

Row
ReadRow(const int *indices, const float *weights, size_t size)
{
    Row row;
    for (size_t k = 0; k < size; ++k) {
        if (weights[k] > 0.0f) {
            row.emplace_back(indices[k], weights[k]);
        }
    }
    std::stable_sort(
        row.begin(), row.end(),
        [](const auto &a, const auto &b) { return a.first < b.first; });
    size_t kept = 0;
    for (size_t k = 1; k < row.size(); ++k) {
        if (row[k].first == row[kept].first) {
            row[kept].second += row[k].second;
        } else {
            row[++kept] = row[k];
        }
    }
    row.resize(row.empty() ? 0 : kept + 1);
    return row;
}

float
WeightIn(const Row &row, int influence)
{
    for (const auto &[index, weight] : row) {
        if (index == influence) {
            return weight;
        }
    }
    return 0.0f;
}

} // namespace

bool
LandSkinRows(SkinTable *table, size_t influenceCount, const SkinEdit &edit,
             SkinLanding *landing, std::string *why)
{
    const SkinRows &rows = edit.rows;
    const size_t slots = size_t(std::max(rows.size, 0));
    const size_t numbers = edit.points.size() * slots;
    if (!slots || rows.beforeIndices.size() != numbers ||
        rows.beforeWeights.size() != numbers ||
        rows.afterIndices.size() != numbers ||
        rows.afterWeights.size() != numbers) {
        *why = "a whole row is needed for each point";
        return false;
    }
    if (table->indices.empty()) {
        table->elementSize = 1;
        table->indices.assign(edit.pointCount, 0);
        table->weights.assign(edit.pointCount, 0.0f);
    }
    const size_t size = size_t(table->elementSize);
    const size_t count = table->indices.size() / size;
    // What each point is to have; and those of them something else has
    // changed, in a table of their own for the kernels to normalise.
    std::vector<Row> wanted(edit.points.size());
    std::vector<size_t> rebased;
    rigExec::RigExecSkinTable moved;
    moved.influenceCount = int(influenceCount);
    moved.elementSize = int(size + 2 * slots);
    moved.locked.assign(influenceCount, 0);
    for (const uint32_t influence : rows.locked) {
        if (influence < influenceCount) {
            moved.locked[influence] = 1;
        }
    }
    std::vector<char> skip(edit.points.size(), 0);
    // The usual row is slot for slot what the stroke began from.
    std::vector<char> plain(edit.points.size(), 0);
    for (size_t e = 0; e < edit.points.size(); ++e) {
        if (edit.points[e] >= count) {
            *why = "it has no point " + std::to_string(edit.points[e]);
            return false;
        }
        for (size_t k = e * slots; k < (e + 1) * slots; ++k) {
            if (size_t(rows.afterIndices[k]) >= influenceCount ||
                size_t(rows.beforeIndices[k]) >= influenceCount) {
                *why = "it has other influences than the stroke was made on";
                return false;
            }
            skip[e] = skip[e] || !std::isfinite(rows.afterWeights[k]) ||
                      !std::isfinite(rows.beforeWeights[k]);
        }
        if (skip[e]) {
            ++landing->skipped;
            continue;
        }
        const size_t at = size_t(edit.points[e]) * size;
        if (size == slots &&
            std::equal(rows.beforeIndices.data() + e * slots,
                       rows.beforeIndices.data() + (e + 1) * slots,
                       table->indices.cdata() + at) &&
            std::equal(rows.beforeWeights.data() + e * slots,
                       rows.beforeWeights.data() + (e + 1) * slots,
                       table->weights.cdata() + at)) {
            plain[e] = 1;
            continue;
        }
        const Row now = ReadRow(table->indices.cdata() + at,
                                table->weights.cdata() + at, size);
        const Row before = ReadRow(rows.beforeIndices.data() + e * slots,
                                   rows.beforeWeights.data() + e * slots, slots);
        const Row after = ReadRow(rows.afterIndices.data() + e * slots,
                                  rows.afterWeights.data() + e * slots, slots);
        if (now == before) {
            wanted[e] = after;
            continue;
        }
        Row to = now;
        const auto add = [&](int influence, float by) {
            for (auto &[index, weight] : to) {
                if (index == influence) {
                    weight = Unit(weight + by);
                    return;
                }
            }
            to.emplace_back(influence, Unit(by));
        };
        for (const auto &[influence, weight] : after) {
            add(influence, weight - WeightIn(before, influence));
        }
        for (const auto &[influence, weight] : before) {
            if (WeightIn(after, influence) == 0.0f) {
                add(influence, -weight);
            }
        }
        rebased.push_back(e);
        to.resize(size_t(moved.elementSize));
        for (const auto &[influence, weight] : to) {
            moved.indices.push_back(influence);
            moved.weights.push_back(weight);
        }
    }
    if (!rebased.empty() && edit.normalise &&
        !rigExec::RigExecNormalizeWeights(&moved)) {
        *why = "its rows cannot be normalised";
        return false;
    }
    for (size_t i = 0; i < rebased.size(); ++i) {
        const size_t wide = size_t(moved.elementSize);
        wanted[rebased[i]] = ReadRow(moved.indices.data() + i * wide,
                                     moved.weights.data() + i * wide, wide);
    }
    landing->rebased = uint32_t(rebased.size());
    size_t wide = size;
    for (const Row &row : wanted) {
        wide = std::max(wide, row.size());
    }
    if (wide > size) {
        VtIntArray indices(count * wide, 0);
        VtFloatArray weights(count * wide, 0.0f);
        int *const toIndices = indices.data();
        float *const toWeights = weights.data();
        for (size_t p = 0; p < count; ++p) {
            std::copy_n(table->indices.cdata() + p * size, size,
                        toIndices + p * wide);
            std::copy_n(table->weights.cdata() + p * size, size,
                        toWeights + p * wide);
        }
        table->indices = indices;
        table->weights = weights;
        table->elementSize = int(wide);
    }
    int *const indices = table->indices.data();
    float *const weights = table->weights.data();
    for (size_t e = 0; e < wanted.size(); ++e) {
        if (skip[e]) {
            continue;
        }
        ++landing->touched;
        int *const index = indices + size_t(edit.points[e]) * wide;
        float *const weight = weights + size_t(edit.points[e]) * wide;
        if (plain[e]) {
            std::copy_n(rows.afterIndices.data() + e * slots, slots, index);
            std::copy_n(rows.afterWeights.data() + e * slots, slots, weight);
            std::fill(weight + slots, weight + wide, 0.0f);
            continue;
        }
        // An influence keeps the slot it has.
        Row left = wanted[e];
        for (size_t k = 0; k < wide; ++k) {
            const auto it = std::find_if(
                left.begin(), left.end(), [&](const auto &entry) {
                    return entry.first == index[k] && weight[k] > 0.0f;
                });
            weight[k] = it == left.end() ? 0.0f : it->second;
            if (it != left.end()) {
                left.erase(it);
            }
        }
        size_t k = 0;
        for (const auto &[influence, value] : left) {
            while (weight[k] > 0.0f) {
                ++k;
            }
            index[k] = influence;
            weight[k] = value;
        }
    }
    return true;
}

SkinLanding
ApplySkinRows(const UsdPrim &mover, const SkinEdit &edit)
{
    const UsdStagePtr stage = mover.GetStage();
    const SdfPath path = mover.GetPath();
    const std::string name = mover.GetName().GetString();
    SkinTable table = rigExec::RigExecReadSkinWeights(stage, path);
    SkinLanding landing;
    std::string why;
    if (!LandSkinRows(&table, SkinInfluenceCount(mover), edit, &landing,
                      &why)) {
        throw std::invalid_argument(name + ": " + why);
    }
    rigExec::RigExecWriteSkinWeights(stage, path, table);
    // What the stage now says, against what it was to: a layer over the
    // edit target's shows here.
    const std::optional<SkinTable> read = ReadSkinTable(mover);
    if (!read || read->indices.size() / size_t(read->elementSize) !=
                     table.indices.size() / size_t(table.elementSize)) {
        return landing;
    }
    const SkinTable &now = *read;
    const auto row = [](const SkinTable &from, uint32_t point) {
        const size_t size = size_t(from.elementSize);
        return ReadRow(from.indices.cdata() + point * size,
                       from.weights.cdata() + point * size, size);
    };
    const bool alike = now.elementSize == table.elementSize;
    for (const uint32_t point : edit.points) {
        const size_t at = size_t(point) * size_t(table.elementSize);
        if (alike &&
            std::equal(now.indices.cdata() + at,
                       now.indices.cdata() + at + table.elementSize,
                       table.indices.cdata() + at) &&
            std::equal(now.weights.cdata() + at,
                       now.weights.cdata() + at + table.elementSize,
                       table.weights.cdata() + at)) {
            continue;
        }
        const Row is = row(now, point), meant = row(table, point);
        for (const Row *either : {&is, &meant}) {
            for (const auto &entry : *either) {
                landing.maxError = std::max(
                    landing.maxError,
                    std::abs(double(WeightIn(is, entry.first)) -
                             double(WeightIn(meant, entry.first))));
            }
        }
    }
    return landing;
}

} // namespace ovrig
