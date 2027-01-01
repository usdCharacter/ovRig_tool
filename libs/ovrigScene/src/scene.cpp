// ovrig/scene.h over a USD stage and RigExec.
//
// One RigExecRigEvaluator per RigExecRoot evaluates the displayed time live
// on the owner thread. Nothing here authors except ovrig_edit_* commits and
// undo or redo of them. The evaluator follows stage edits through USD
// notices itself; this file listens too, to report changes, mark displayed
// frames stale and evaluate again.
//
// Edits are this library's own undo steps: each operation records the
// opinion it replaces in the edit target layer (a field, a time sample, or a
// whole prim spec copied to an anonymous layer), and undo writes it back.
//
// The frames around the playhead are warmed on background workers (warm.h)
// from values sampled here, and a whole frame that has been evaluated, by a
// worker or by being displayed, is kept and shown again without evaluating
// until the stage changes.
#include "ovrig/scene.h"
#include "ovrig/guard.h"
#include "animLayers.h"
#include "curves.h"
#include "files.h"
#include "guides.h"
#include "layerText.h"
#include "live.h"
#include "opinionStack.h"
#include "touch.h"
#include "warm.h"
#include "sculpt.h"
#include "select.h"
#include "stageIndex.h"
#include "shapes.h"
#include "materials.h"
#include "subsets.h"
#include "surface.h"
#include "values.h"
#include "weights.h"

#include "rigExec/api/bakedProgram.h"
#include "rigExec/api/frameReader.h"
#include "rigExec/api/gfMath.h"
#include "rigExec/api/moverRegistry.h"
#include "rigExec/api/poseFrameReader.h"
#include "rigExec/api/poseQuery.h"
#include "rigExec/api/rigEvaluator.h"
#include "rigExecAuthoring/poseAuthoring.h"
#include "rigExecAuthoring/shapeAuthoring.h"
#include "rigExecAuthoring/stageEdit.h"
#include "rigExecMath/avarScale.h"
#include "rigExecMath/sculptMirrorMap.h"
#include "rigExecMath/sculptTopology.h"
#include "rigExecMath/skinTable.h"
#include "rigExecMath/weightOps.h"
#include "rigExecSchema/schemaTokens.h"
#include "rigExecScene/poseDriver.h"
#include "rigExecScene/poseProgram.h"

#include "pxr/base/gf/matrix4d.h"
#include "pxr/base/gf/quatd.h"
#include "pxr/base/gf/quatf.h"
#include "pxr/base/gf/range3d.h"
#include "pxr/base/gf/rotation.h"
#include "pxr/base/gf/vec2d.h"
#include "pxr/base/gf/vec2f.h"
#include "pxr/base/gf/vec3d.h"
#include "pxr/base/gf/vec3f.h"
#include "pxr/base/gf/vec4d.h"
#include "pxr/base/gf/vec4f.h"
#include "pxr/base/plug/registry.h"
#include "pxr/base/tf/errorMark.h"
#include "pxr/base/tf/fileUtils.h"
#include "pxr/base/tf/hash.h"
#include "pxr/base/tf/notice.h"
#include "pxr/base/tf/stringUtils.h"
#include "pxr/base/tf/weakBase.h"
#include "pxr/base/tf/weakPtr.h"
#include "pxr/base/ts/knot.h"
#include "pxr/base/ts/spline.h"
#include "pxr/base/vt/array.h"
#include "pxr/base/vt/dictionary.h"
#include "pxr/base/work/utils.h"
#include "pxr/base/vt/types.h"
#include "pxr/base/vt/value.h"
#include "pxr/usd/sdf/attributeSpec.h"
#include "pxr/usd/sdf/changeBlock.h"
#include "pxr/usd/sdf/copyUtils.h"
#include "pxr/usd/sdf/layer.h"
#include "pxr/usd/sdf/layerUtils.h"
#include "pxr/usd/sdf/listOp.h"
#include "pxr/usd/sdf/notice.h"
#include "pxr/usd/sdf/path.h"
#include "pxr/usd/sdf/payload.h"
#include "pxr/usd/sdf/primSpec.h"
#include "pxr/usd/sdf/reference.h"
#include "pxr/usd/sdf/relationshipSpec.h"
#include "pxr/usd/sdf/schema.h"
#include "pxr/usd/sdf/types.h"
#include "pxr/usd/sdf/variantSetSpec.h"
#include "pxr/usd/sdf/variantSpec.h"
#include "pxr/usd/usd/attribute.h"
#include "pxr/usd/usd/attributeQuery.h"
#include "pxr/base/plug/registry.h"
#include "pxr/base/work/loops.h"
#include "pxr/usd/usd/editContext.h"
#include "pxr/usd/usd/editTarget.h"
#include "pxr/usd/usd/notice.h"
#include "pxr/usd/usd/prim.h"
#include "pxr/usd/usd/primDefinition.h"
#include "pxr/usd/usd/primRange.h"
#include "pxr/usd/usd/relationship.h"
#include "pxr/usd/usd/resolveInfo.h"
#include "pxr/usd/usd/schemaRegistry.h"
#include "pxr/usd/usd/modelAPI.h"
#include "pxr/usd/usd/stage.h"
#include "pxr/usd/usd/typed.h"
#include "pxr/usd/usd/variantSets.h"
#include "pxr/usd/usdGeom/boundable.h"
#include "pxr/usd/usdGeom/gprim.h"
#include "pxr/usd/usdGeom/imageable.h"
#include "pxr/usd/usdGeom/mesh.h"
#include "pxr/usd/usdGeom/metrics.h"
#include "pxr/usd/usdGeom/pointBased.h"
#include "pxr/usd/usdGeom/pointInstancer.h"
#include "pxr/usd/usdGeom/tokens.h"
#include "pxr/usd/usdGeom/xformCache.h"

#include <algorithm>
#include <array>
#include <atomic>
#include <chrono>
#include <cmath>
#include <cstdio>
#include <cstring>
#include <deque>
#include <limits>
#include <map>
#include <memory>
#include <optional>
#include <set>
#include <sstream>
#include <string>
#include <system_error>
#include <thread>
#include <cctype>
#include <charconv>
#include <tuple>
#include <unordered_map>
#include <utility>
#include <vector>

#define OVRIG_TELL(message) Fail(OVRIG_ERROR, message)

PXR_NAMESPACE_USING_DIRECTIVE

namespace ovrig_scene_detail {

// An opinion in one layer: a field of a spec, or one time sample.
struct FieldOpinion {
    SdfLayerHandle layer;
    SdfPath spec;
    TfToken field;
    bool sample = false;
    double time = 0.0;
    // The spec as the edit left it. An undo of what is above it takes it
    // away, and what puts the opinion back needs it again.
    struct Spec {
        SdfSpecType type = SdfSpecTypeUnknown;
        TfToken typeName;
        SdfVariability variability = SdfVariabilityVarying;
        bool custom = false;
    } made;

    void Remember()
    {
        if (!layer) {
            return;
        }
        made = Spec{};
        made.type = layer->GetSpecType(spec);
        if (made.type == SdfSpecTypeAttribute ||
            made.type == SdfSpecTypeRelationship) {
            made.typeName =
                layer->GetFieldAs<TfToken>(spec, SdfFieldKeys->TypeName);
            made.variability = layer->GetFieldAs<SdfVariability>(
                spec, SdfFieldKeys->Variability, SdfVariabilityVarying);
            made.custom = layer->GetFieldAs<bool>(spec, SdfFieldKeys->Custom);
        }
    }

    VtValue Read() const
    {
        VtValue value;
        if (!layer) {
            return value;
        }
        if (sample) {
            layer->QueryTimeSample(spec, time, &value);
        } else {
            value = layer->GetField(spec, field);
        }
        return value;
    }

    // False where the layer does not have it after.
    bool Write(const VtValue &value) const
    {
        return Put(value, !value.IsEmpty());
    }

    // As the edit left it: with its spec, also where that says nothing.
    bool WriteAgain(const VtValue &value) const
    {
        return Put(value, !value.IsEmpty() || made.type != SdfSpecTypeUnknown);
    }

private:
    bool Put(const VtValue &value, bool needsSpec) const
    {
        if (!layer || !layer->PermissionToEdit()) {
            return false;
        }
        if (layer->HasSpec(spec)) {
            return Set(value);
        }
        if (!needsSpec) {
            return true;
        }
        // In one notice with what it is made for.
        const SdfChangeBlock block;
        return MakeSpec() && Set(value);
    }

    bool Set(const VtValue &value) const
    {
        if (sample) {
            if (value.IsEmpty()) {
                layer->EraseTimeSample(spec, time);
            } else {
                layer->SetTimeSample(spec, time, value);
            }
            return value.IsEmpty() || layer->QueryTimeSample(spec, time);
        }
        if (value.IsEmpty()) {
            // One every spec has goes on reading as there.
            layer->EraseField(spec, field);
            return true;
        }
        layer->SetField(spec, field, value);
        return layer->HasField(spec, field);
    }

    bool MakeSpec() const
    {
        if (made.type == SdfSpecTypePrim) {
            return bool(SdfCreatePrimInLayer(layer, spec));
        }
        if (made.type != SdfSpecTypeAttribute &&
            made.type != SdfSpecTypeRelationship) {
            return false;
        }
        const SdfPrimSpecHandle owner =
            SdfCreatePrimInLayer(layer, spec.GetParentPath());
        if (!owner) {
            return false;
        }
        if (made.type == SdfSpecTypeRelationship) {
            return bool(SdfRelationshipSpec::New(
                owner, spec.GetName(), made.custom, made.variability));
        }
        return bool(SdfAttributeSpec::New(
            owner, spec.GetName(),
            SdfSchema::GetInstance().FindOrCreateType(made.typeName),
            made.variability, made.custom));
    }
};

// A whole prim spec of one layer, kept in an anonymous layer, or its absence.
struct PrimSnapshot {
    SdfLayerRefPtr copy;
    // With no spec, the nearest prim above that has one: those between are
    // made with it, and go with it.
    SdfPath above;
    // With one, the prims beside it and beside each above it, by what they
    // are in: movers run in that order.
    std::vector<std::pair<SdfPath, TfTokenVector>> beside;

    static void Copy(const SdfLayerHandle &from, const SdfLayerHandle &to,
                     const SdfPath &path)
    {
        // In one notice: of one that names nothing but new empty specs an
        // evaluator cannot tell that the rig is as it was.
        const SdfChangeBlock block;
        const SdfPath parent = path.GetParentPath();
        if (parent != SdfPath::AbsoluteRootPath()) {
            SdfPathVector made;
            for (SdfPath above = parent;
                 above.IsPrimPath() && !to->HasSpec(above);
                 above = above.GetParentPath()) {
                made.push_back(above);
            }
            SdfCreatePrimInLayer(to, parent);
            // A prim defined where nothing was has those above it defined too.
            for (const SdfPath &above : made) {
                const SdfPrimSpecHandle was = from->GetPrimAtPath(above);
                const SdfPrimSpecHandle now = to->GetPrimAtPath(above);
                if (was && now && was->GetSpecifier() != now->GetSpecifier()) {
                    now->SetSpecifier(was->GetSpecifier());
                }
            }
        }
        SdfCopySpec(from, path, to, path);
    }

    static PrimSnapshot Take(const SdfLayerHandle &layer, const SdfPath &path)
    {
        PrimSnapshot snapshot;
        if (layer && layer->GetObjectAtPath(path)) {
            snapshot.copy = SdfLayer::CreateAnonymous("ovrigUndo");
            Copy(layer, snapshot.copy, path);
            for (SdfPath at = path; at.IsPrimPath(); at = at.GetParentPath()) {
                const SdfPath in = at.GetParentPath();
                snapshot.beside.emplace_back(
                    in, Names(layer, in, SdfChildrenKeys->PrimChildren));
            }
        } else if (layer) {
            snapshot.above = path.GetParentPath();
            while (!snapshot.above.IsAbsoluteRootPath() &&
                   !layer->GetPrimAtPath(snapshot.above)) {
                snapshot.above = snapshot.above.GetParentPath();
            }
        }
        return snapshot;
    }

    // Takes a spec out of a layer and what is below it one by one, as far as
    // they are overs that say nothing else: a prim's own spec that goes with
    // all it holds has the rig compiled again, and one that says nothing any
    // more is no loss to anyone.
    static void Clear(const SdfLayerHandle &layer,
                      const SdfPrimSpecHandle &spec)
    {
        const std::vector<TfToken> fields = spec->ListFields();
        if (spec->GetSpecifier() == SdfSpecifierOver &&
            std::all_of(fields.begin(), fields.end(), [](const auto &f) {
                return f == SdfFieldKeys->Specifier ||
                       f == SdfChildrenKeys->PropertyChildren ||
                       f == SdfChildrenKeys->PrimChildren;
            })) {
            const std::vector<SdfPrimSpecHandle> children =
                spec->GetNameChildren().values();
            for (const SdfPrimSpecHandle &child : children) {
                Clear(layer, child);
            }
            const std::vector<SdfPropertySpecHandle> properties =
                spec->GetProperties().values();
            for (const SdfPropertySpecHandle &property : properties) {
                spec->RemoveProperty(property);
            }
        }
        Remove(layer, spec);
    }

    // Makes a spec that two layers hold in `to` what it is in `from`, and what
    // is below it, touching only what differs: a rig is compiled again for
    // each prim that is made anew.
    static void Merge(const SdfLayerHandle &from, const SdfLayerHandle &to,
                      const SdfPath &path)
    {
        if (!MergeFields(from, to, path)) {
            SdfCopySpec(from, path, to, path);
            return;
        }
        if (path.IsPropertyPath()) {
            return;
        }
        MergeChildren(from, to, path, SdfChildrenKeys->PropertyChildren,
                      [&](const TfToken &name) {
                          return path.AppendProperty(name);
                      });
        MergeChildren(from, to, path, SdfChildrenKeys->PrimChildren,
                      [&](const TfToken &name) {
                          return path.AppendChild(name);
                      });
        for (const TfToken &set :
             Names(from, path, SdfChildrenKeys->VariantSetChildren)) {
            const SdfPath sets = path.AppendVariantSelection(set, "");
            const TfTokenVector variants =
                Names(from, sets, SdfChildrenKeys->VariantChildren);
            if (variants !=
                Names(to, sets, SdfChildrenKeys->VariantChildren)) {
                SdfCopySpec(from, path, to, path);
                return;
            }
            for (const TfToken &variant : variants) {
                Merge(from, to, path.AppendVariantSelection(set, variant));
            }
        }
    }

    static TfTokenVector Names(const SdfLayerHandle &layer,
                               const SdfPath &path, const TfToken &children)
    {
        return layer->GetFieldAs<TfTokenVector>(path, children);
    }

    // False where the spec has to be copied whole: the paths a property names
    // are specs below it too, and variants come and go with their set.
    static bool MergeFields(const SdfLayerHandle &from,
                            const SdfLayerHandle &to, const SdfPath &path)
    {
        std::vector<TfToken> fields = from->ListFields(path);
        for (const TfToken &field : to->ListFields(path)) {
            if (!from->HasField(path, field)) {
                fields.push_back(field);
            }
        }
        std::vector<std::pair<TfToken, VtValue>> other;
        const auto &children = SdfChildrenKeys->allTokens;
        for (const TfToken &field : fields) {
            if (field == SdfChildrenKeys->PrimChildren ||
                field == SdfChildrenKeys->PropertyChildren) {
                continue;
            }
            VtValue value = from->GetField(path, field);
            if (value == to->GetField(path, field)) {
                continue;
            }
            if (field == SdfFieldKeys->TargetPaths ||
                field == SdfFieldKeys->ConnectionPaths ||
                std::find(children.begin(), children.end(), field) !=
                    children.end()) {
                return false;
            }
            other.emplace_back(field, std::move(value));
        }
        for (const auto &[field, value] : other) {
            if (value.IsEmpty()) {
                to->EraseField(path, field);
            } else {
                to->SetField(path, field, value);
            }
        }
        return true;
    }

    template <class PathOf>
    static void MergeChildren(const SdfLayerHandle &from,
                              const SdfLayerHandle &to, const SdfPath &path,
                              const TfToken &key, const PathOf &pathOf)
    {
        const TfTokenVector want = Names(from, path, key);
        const std::set<TfToken> wanted(want.begin(), want.end());
        std::set<TfToken> held;
        for (const TfToken &name : Names(to, path, key)) {
            if (wanted.count(name)) {
                held.insert(name);
            } else if (key == SdfChildrenKeys->PrimChildren) {
                Clear(to, to->GetPrimAtPath(pathOf(name)));
            } else {
                to->GetPrimAtPath(path)->RemoveProperty(
                    to->GetPropertyAtPath(pathOf(name)));
            }
        }
        for (const TfToken &name : want) {
            const SdfPath child = pathOf(name);
            if (held.count(name)) {
                Merge(from, to, child);
            } else {
                SdfCopySpec(from, child, to, child);
            }
        }
        if (key == SdfChildrenKeys->PrimChildren) {
            ovrig::SetChildOrder(to, path, want);
        }
    }

    static void Remove(const SdfLayerHandle &layer,
                       const SdfPrimSpecHandle &spec)
    {
        if (SdfPrimSpecHandle parent = spec->GetNameParent()) {
            parent->RemoveNameChild(spec);
        } else {
            layer->RemoveRootPrim(spec);
        }
    }

    // Removes the specs that were made to hold one that is gone again.
    void RemoveMade(const SdfLayerHandle &layer, SdfPath path) const
    {
        for (; !above.IsEmpty() && path != above &&
               !path.IsAbsoluteRootPath();
             path = path.GetParentPath()) {
            const SdfPrimSpecHandle spec = layer->GetPrimAtPath(path);
            if (!spec || !path.IsPrimPath() || !spec->IsInert()) {
                return;
            }
            Remove(layer, spec);
        }
    }

    // False where the layer is not left with the spec, or without it.
    bool Restore(const SdfLayerHandle &layer, const SdfPath &path) const
    {
        if (!layer || !layer->PermissionToEdit()) {
            return false;
        }
        Put(layer, path);
        return layer->HasSpec(path) == bool(copy);
    }

private:
    void Put(const SdfLayerHandle &layer, const SdfPath &path) const
    {
        const SdfPrimSpecHandle now = layer->GetPrimAtPath(path);
        if (now && copy && copy->GetPrimAtPath(path)) {
            const SdfChangeBlock block;
            Merge(copy, layer, path);
            return;
        }
        if (now && !copy) {
            const SdfChangeBlock block;
            Clear(layer, now);
            RemoveMade(layer, path.GetParentPath());
            return;
        }
        if (SdfPropertySpecHandle property = layer->GetPropertyAtPath(path)) {
            if (SdfPrimSpecHandle owner =
                    layer->GetPrimAtPath(path.GetPrimPath())) {
                owner->RemoveProperty(property);
            }
        } else if (SdfPrimSpecHandle existing = layer->GetPrimAtPath(path)) {
            Remove(layer, existing);
        }
        if (copy) {
            // What is made comes after what is there.
            const SdfChangeBlock block;
            size_t made = 0;
            for (SdfPath at = path; made < beside.size() && !layer->HasSpec(at);
                 at = at.GetParentPath()) {
                ++made;
            }
            Copy(copy, layer, path);
            for (size_t n = 0; n < made; ++n) {
                ovrig::SetChildOrder(layer, beside[n].first, beside[n].second);
            }
        } else {
            RemoveMade(layer, path.GetParentPath());
        }
    }
};

// One applied operation, reversible.
struct Change {
    // A field or sample change: the opinion before and after.
    FieldOpinion field;
    VtValue before;
    VtValue after;
    // Several fields that only go together, and `field` and `prim` are not
    // it: a shape's offsets and the points they are of.
    struct Field {
        FieldOpinion at;
        VtValue before, after;
    };
    std::vector<Field> fields;
    // And specs of several prims that go with them.
    std::vector<Change> specs;
    // A prim change: the prim spec before and after.
    bool prim = false;
    SdfLayerHandle layer;
    SdfPath primPath;
    PrimSnapshot primBefore;
    PrimSnapshot primAfter;
    // It changes what a rig is compiled from, and the rig that evaluated
    // before it and has not been with it.
    bool compiles = false;
    SdfPath unproven;
    // What that rig did without already.
    std::set<SdfPath> leftOut;
    // An order change: the children of primPath, or the root prims.
    bool order = false;
    std::vector<TfToken> orderBefore;
    std::vector<TfToken> orderAfter;
    // A change of some elements of an array the layer already held: which,
    // and what they were and became. A stroke on a mesh of a million points
    // then costs an undo step the points it moved, and not two meshes.
    std::vector<uint32_t> elements;
    std::vector<double> elementsBefore;
    std::vector<double> elementsAfter;

    // Has it be of another layer, which holds the same.
    void MoveTo(const SdfLayerHandle &to)
    {
        if (layer) {
            layer = to;
        }
        if (field.layer) {
            field.layer = to;
        }
        for (Field &f : fields) {
            f.at.layer = to;
        }
        for (Change &spec : specs) {
            spec.MoveTo(to);
        }
    }

    // Whether the operation got as far as naming what it changes.
    bool Began() const
    {
        return order || prim || !field.field.IsEmpty() || !fields.empty() ||
               !specs.empty();
    }

    // What it is of, to name it by.
    const SdfPath &Path() const
    {
        return !fields.empty()  ? fields.front().at.spec
               : !specs.empty() ? specs.front().Path()
               : order || prim  ? primPath
                                : field.spec;
    }

    // Once the edit is made: what a redo makes its specs again from.
    void Remember()
    {
        field.Remember();
        for (Field &f : fields) {
            f.at.Remember();
        }
        for (Change &spec : specs) {
            spec.Remember();
        }
    }

    bool PutElements(const std::vector<double> &numbers) const
    {
        VtValue value = field.Read();
        return ovrig::WriteElements(&value, elements, numbers) &&
               field.Write(value);
    }

    bool PutOrder(const std::vector<TfToken> &names) const
    {
        if (!layer || !layer->PermissionToEdit() || !layer->HasSpec(primPath)) {
            return false;
        }
        ovrig::SetChildOrder(layer, primPath, names);
        return true;
    }

    // Both are false where a layer did not take all of it. What is not there
    // any more, or in a layer that was closed, is nothing to undo: it would
    // hold up every step before. To redo it is.
    bool Undo() const
    {
        if (!Began()) {
            return true;
        }
        if (!fields.empty() || !specs.empty()) {
            const SdfChangeBlock block;
            bool all = true;
            for (const Field &f : fields) {
                all = (!f.at.layer || f.at.Write(f.before)) && all;
            }
            for (const Change &spec : specs) {
                all = spec.Undo() && all;
            }
            return all;
        }
        if (order || prim ? !layer : !field.layer) {
            return true;
        }
        if (order) {
            return PutOrder(orderBefore) || layer->PermissionToEdit();
        }
        if (prim) {
            return primBefore.Restore(layer, primPath);
        }
        if (elements.empty()) {
            return field.Write(before);
        }
        return PutElements(elementsBefore) || field.layer->PermissionToEdit();
    }

    bool Redo() const
    {
        if (!Began()) {
            return true;
        }
        if (!fields.empty() || !specs.empty()) {
            const SdfChangeBlock block;
            bool all = true;
            for (const Field &f : fields) {
                all = f.at.WriteAgain(f.after) && all;
            }
            for (const Change &spec : specs) {
                all = spec.Redo() && all;
            }
            return all;
        }
        if (order) {
            return PutOrder(orderAfter);
        }
        if (prim) {
            return primAfter.Restore(layer, primPath);
        }
        return elements.empty() ? field.WriteAgain(after)
                                : PutElements(elementsAfter);
    }
};

struct Step {
    std::string label;
    std::vector<Change> changes;
    // It changes what a rig is compiled from.
    bool compiles = false;
    // The rigs that evaluated before it and have not been with it, and what
    // each did without already.
    std::map<SdfPath, std::set<SdfPath>> unproven;
};

// An operation as recorded before commit.
struct PendingOp {
    enum Kind {
        Doubles,
        String,
        Texts,    // variants: the text of the value, or of each entry
        Elements, // points: which elements; values: their numbers
        Targets,
        Define,
        Remove,
        AddOperator, // typeName: the mover's type; targets: the mesh
        CreateAttribute,
        SetActive,
        MoveChild,
        Clear,
        ClearOpinion,
        RemoveSpec, // path: the prim; layer: the layer its spec goes from
        AddArc,
        RemoveArc,
        MoveArc,
        Curve,
        AnimLayer, // index: the ovrig_anim_layer_op_t; text: its text
        // path: the mover; arcTarget: the node; index: the
        // ovrig_weight_op_t; text and values: its arguments
        Weight,
        // path: the skin mover; index: the influence; points and values:
        // each point and its weight; active: whether rows are normalised
        SkinWeights,
        // A stroke: path: its target's prim; arcTarget: the weight's node;
        // index: the influence; active: whether rows are normalised;
        // points: which; strokeBefore and values: each as it was and is
        // to be
        // several influences or, in targets, samples; many: what a brush of
        // offsets did to each
        Sculpt,
        // path, arcTarget and targets: what it is of; index: which edit;
        // others: mirrored to; variants: duplicates' names; many: pasted
        Shape,
        // path: the mover; index: the ovrig_skin_op_t; influences, locked
        // and clip: its arguments
        Skin,
        // path: the mesh; text: the subset or family named; index: the
        // ovrig::SubsetOp; asset: its text; indices: its indices
        Subset,
        // field: startTimeCode or endTimeCode; values: the frame
        TimeCode
    } kind = Doubles;
    SdfPath path;
    TfToken field; // Clear, ClearOpinion: the field it erases
    // ClearOpinion: the layer, whatever the edit target, and what of the
    // prim's (path's) spec there it names.
    SdfLayerHandle layer;
    ovrig_opinion_kind_t opinion = OVRIG_OPINION_METADATA;
    TfToken key;
    double time = std::numeric_limits<double>::quiet_NaN();
    std::vector<double> values;
    std::vector<uint32_t> points;
    std::vector<int> indices;
    std::string text;
    TfToken typeName;
    SdfPathVector targets;
    // AddArc: the arc, its target already made absolute; a variant set's
    // name is `text`. RemoveArc and
    // MoveArc: which item, in `layer`, of the prim's (path's) spec.
    ovrig_arc_kind_t arcKind = OVRIG_ARC_REFERENCE;
    ovrig_arc_arm_t arm = OVRIG_ARC_PREPEND;
    uint32_t index = 0;
    bool stronger = false;
    bool active = true; // SetActive
    // MoveChild: `path` is the parent, `text` the child, `key` the sibling it
    // lands beside (empty: the end) and `append` whether after it.
    std::string asset;
    SdfPath arcTarget;
    SdfLayerOffset offset;
    bool append = false;
    std::vector<std::string> variants;
    // Curve: the curve edit.
    ovrig::CurveOp curve;
    // Sculpt: what it is of, its values before, and the mesh's points.
    ovrig_sculpt_target_t sculpt = OVRIG_SCULPT_POINTS;
    std::vector<float> strokeBefore;
    size_t pointCount = 0;
    ovrig::SkinRows skinRows;
    uint64_t pose = 0;
    std::vector<rigExec::RigExecShapeDeltas> many;
    SdfPathVector others;
    std::vector<int> influences;
    std::vector<uint32_t> locked;
    uint32_t iterations = 0;
    rigExec::RigExecInfluenceClip clip;
};

struct Rig {
    SdfPath path;
    std::unique_ptr<rigExec::RigExecRigEvaluator> evaluator;
    // What it has as interactive overrides.
    std::vector<std::pair<SdfPath, VtValue>> standing;
    rigExec::RigExecSharedFrame frame;
    std::string problems; // why it has none
    GfMatrix4d assetToWorld{1.0};
    std::vector<ovrig_mover_info_t> movers;
    bool moversBuilt = false;
    // What the movers' list has of each prim, but for what the compile says.
    // A change of the stage forgets the prims it is of.
    struct MoverRow {
        bool part = false; // of the list
        ovrig_mover_info_t info{};
        ovrig_path_id_t otherSpace = OVRIG_INVALID_PATH_ID;
    };
    std::unordered_map<SdfPath, MoverRow, SdfPath::Hash> moverRows;
    // ovrig_scene_exec_stack's entries, with the storage their views and
    // targets point into; rebuilt by every call.
    struct ExecEntry {
        ovrig_exec_op_t op{};
        std::string type, reason;
        std::vector<ovrig_path_id_t> targets;
    };
    std::vector<ExecEntry> exec;
    // What it was read of: the edits, but for shapes turned on or off, and
    // the operations the compile has and those it set aside.
    size_t execOf = 0;
    // The last ovrig_scene_profile of this rig, with the storage its rows'
    // views point into.
    struct ProfileScope {
        ovrig_profile_scope_t row{};
        std::string name, category;
    };
    struct ProfileOp {
        ovrig_profile_op_t row{};
        std::string label, domain;
    };
    std::vector<ProfileScope> profileScopes;
    std::vector<ProfileOp> profileOps;
};

// One RigExecPickerButton, with the storage its record's views point into.
struct PickerButton {
    ovrig_picker_button_t record{};
    std::string shape, direction, text, textAlign, command, mode;
    std::vector<float> polygon, bezier;
    std::vector<ovrig_path_id_t> controls;
    std::vector<std::string> labels;
    std::vector<ovrig_str_t> labelViews;
};

struct PickerPanel {
    ovrig_picker_panel_t record{};
    std::string label;
};

struct Picker {
    ovrig_picker_info_t info{};
    std::string label;
    std::vector<PickerPanel> panels;
    std::vector<PickerButton> buttons;
};

} // namespace ovrig_scene_detail

using namespace ovrig_scene_detail;

namespace {

thread_local std::string tLastError;

ovrig_status_t
Fail(ovrig_status_t status, std::string message)
{
    tLastError = std::move(message);
    return status;
}

// What an edit that would put a spline in the layer of a session that
// cannot carry one is told.
ovrig_status_t
NoCurveInLive(const SdfPath &path)
{
    return Fail(OVRIG_ERROR,
                "A live session cannot carry animation curves: leave it to "
                "set keys on " +
                    path.GetName());
}

// What the refusal said: the USD errors posted, else the exception's text.
std::string
Said(TfErrorMark *mark, const std::exception &refusal)
{
    std::string text;
    for (auto it = mark->GetBegin(); it != mark->GetEnd(); ++it) {
        text += it->GetCommentary() + " ";
    }
    mark->Clear();
    return text.empty() ? std::string(refusal.what()) : text;
}

// What a commit the session's client refused is told. ovlive posts a USD
// error that names the value and throws before its layer changes.
ovrig_status_t
RefusedByLive(const SdfPath &path, const std::string &said)
{
    if (said.find("TsSpline") != std::string::npos) {
        return NoCurveInLive(path);
    }
    std::string message = "A live session cannot carry this edit";
    const char marker[] = "value type ";
    const size_t type = said.find(marker);
    if (said.find("SdfPayload") != std::string::npos) {
        message += " (a payload with a layer offset)";
    } else if (type != std::string::npos) {
        const size_t from = type + sizeof(marker) - 1;
        message +=
            " (a " + said.substr(from, said.find(' ', from) - from) + " value)";
    }
    return Fail(OVRIG_ERROR, message + ": nothing changed on " +
                                 (path.IsEmpty() ? std::string("the stage")
                                                 : path.GetName()));
}

std::string
Text(ovrig_str_t s)
{
    return (s.data && s.size) ? std::string(s.data, s.size) : std::string();
}

ovrig_str_t
View(const std::string &s)
{
    return ovrig_str_t{s.data(), s.size()};
}

// As many views as there is room for, and how many there are.
ovrig_status_t
Views(const std::vector<std::string> &texts, ovrig_str_t *out,
      uint32_t capacity, uint32_t *out_count)
{
    *out_count = uint32_t(texts.size());
    for (size_t i = 0; i < std::min<size_t>(texts.size(), capacity); ++i) {
        out[i] = View(texts[i]);
    }
    return OVRIG_OK;
}

void
StoreMatrix(const GfMatrix4d &m, double *out)
{
    std::memcpy(out, m.GetArray(), 16 * sizeof(double));
}

// Control and joint frames are four points, the origin and the tips of the
// unit axes, in asset space.
const std::array<GfVec3d, 4> kIdentityLandmarks = {
    GfVec3d(0.0), GfVec3d(1.0, 0.0, 0.0), GfVec3d(0.0, 1.0, 0.0),
    GfVec3d(0.0, 0.0, 1.0)};

const char *const kRotationOrders[] = {"XYZ", "XZY", "YXZ",
                                       "YZX", "ZXY", "ZYX"};

// Doubles as a value of an attribute's type. False when the type does not
// take numbers or the count does not fit it.
bool
ToValue(const SdfValueTypeName &type, const double *v, uint32_t n, VtValue *out)
{
    return ovrig::ValueOf(type, v, n, out);
}

bool
EndsWith(const std::string &text, const char *suffix)
{
    const size_t n = std::strlen(suffix);
    return text.size() > n && text.compare(text.size() - n, n, suffix) == 0;
}

// A numeric value as doubles: scalars, vectors, matrices and their arrays.
// False for anything else (strings, tokens, assets).
bool
FromValue(const VtValue &value, std::vector<double> *out)
{
    return ovrig::NumbersOf(value, out);
}

// A uniform picker attribute, or the schema fallback when unauthored.
template <typename T>
T
Uniform(const UsdPrim &prim, const char *name, const T &fallback)
{
    T value = fallback;
    if (UsdAttribute attr = prim.GetAttribute(TfToken(name))) {
        if (!attr.Get(&value, UsdTimeCode::Default())) {
            value = fallback;
        }
    }
    return value;
}

std::string
UniformText(const UsdPrim &prim, const char *name)
{
    if (UsdAttribute attr = prim.GetAttribute(TfToken(name))) {
        VtValue value;
        if (attr.Get(&value, UsdTimeCode::Default())) {
            if (value.IsHolding<std::string>()) {
                return value.UncheckedGet<std::string>();
            }
            if (value.IsHolding<TfToken>()) {
                return value.UncheckedGet<TfToken>().GetString();
            }
        }
    }
    return std::string();
}

ovrig_rgba_t
Color(const UsdPrim &prim, const char *name, const GfVec4f &fallback)
{
    const GfVec4f c = Uniform<GfVec4f>(prim, name, fallback);
    return ovrig_rgba_t{c[0], c[1], c[2], c[3]};
}

SdfPathVector
Targets(const UsdPrim &prim, const char *name, bool *authored = nullptr)
{
    SdfPathVector targets;
    const UsdRelationship rel = prim.GetRelationship(TfToken(name));
    if (rel) {
        rel.GetTargets(&targets);
    }
    if (authored) {
        *authored = rel && rel.HasAuthoredTargets();
    }
    return targets;
}

std::vector<float>
Points(const UsdPrim &prim, const char *name)
{
    std::vector<float> flat;
    for (const GfVec2f &p : Uniform<VtVec2fArray>(prim, name, {})) {
        flat.push_back(p[0]);
        flat.push_back(p[1]);
    }
    return flat;
}

// Prims ordered by ui:order, keeping namespace order between equals.
void
SortByOrder(std::vector<UsdPrim> *prims)
{
    std::stable_sort(prims->begin(), prims->end(),
                     [](const UsdPrim &a, const UsdPrim &b) {
                         return Uniform<int>(a, "ui:order", 0) <
                                Uniform<int>(b, "ui:order", 0);
                     });
}

// Joints, controls, solvers and the rest of a rig's graph: no picker lives
// inside one, so the search skips their children. The RigExecRoot is a
// scope a picker may sit in.
bool
IsRigGraph(const UsdPrim &prim)
{
    const std::string &type = prim.GetTypeName().GetString();
    return type.rfind("RigExec", 0) == 0 && type != "RigExecRoot" &&
           type.rfind("RigExecPicker", 0) != 0;
}

// ---- Opinions as one line of text ---------------------------------------

std::string
Item(const SdfPath &path)
{
    return "<" + path.GetString() + ">";
}

std::string
Item(const TfToken &token)
{
    return "\"" + token.GetString() + "\"";
}

std::string
Item(const std::string &text)
{
    return "\"" + text + "\"";
}

std::string
Item(const SdfReference &arc)
{
    std::string text = "@" + arc.GetAssetPath() + "@";
    if (!arc.GetPrimPath().IsEmpty()) {
        text += Item(arc.GetPrimPath());
    }
    return text;
}

std::string
Item(const SdfPayload &arc)
{
    std::string text = "@" + arc.GetAssetPath() + "@";
    if (!arc.GetPrimPath().IsEmpty()) {
        text += Item(arc.GetPrimPath());
    }
    return text;
}

template <class T>
std::string
Items(const std::vector<T> &items)
{
    std::string out = "[";
    for (size_t i = 0; i < items.size(); ++i) {
        out += (i ? ", " : "") + Item(items[i]);
    }
    return out + "]";
}

// A list op as usda arms it: the explicit list, or each arm it edits by.
template <class T>
std::string
ListOpText(const SdfListOp<T> &op)
{
    if (op.IsExplicit()) {
        return Items(op.GetExplicitItems());
    }
    std::string out;
    auto arm = [&](const char *word, const std::vector<T> &items) {
        if (!items.empty()) {
            out +=
                std::string(out.empty() ? "" : " ") + word + " " + Items(items);
        }
    };
    arm("delete", op.GetDeletedItems());
    arm("prepend", op.GetPrependedItems());
    arm("append", op.GetAppendedItems());
    return out;
}

// An opinion's value, and whether it is a list op that only edits the
// weaker opinions rather than replacing them.
struct OpinionValue {
    std::string text;
    bool additive = false;
};

template <class T>
bool
DescribeListOp(const VtValue &value, OpinionValue *out)
{
    if (!value.IsHolding<SdfListOp<T>>()) {
        return false;
    }
    const SdfListOp<T> &op = value.UncheckedGet<SdfListOp<T>>();
    out->text = ListOpText(op);
    out->additive = !op.IsExplicit();
    return true;
}

OpinionValue
Describe(const VtValue &value)
{
    OpinionValue out;
    if (value.IsEmpty() || DescribeListOp<SdfReference>(value, &out) ||
        DescribeListOp<SdfPayload>(value, &out) ||
        DescribeListOp<SdfPath>(value, &out) ||
        DescribeListOp<TfToken>(value, &out) ||
        DescribeListOp<std::string>(value, &out)) {
        return out;
    }
    if (value.IsHolding<std::string>()) {
        out.text = Item(value.UncheckedGet<std::string>());
    } else if (value.IsHolding<TfToken>()) {
        out.text = Item(value.UncheckedGet<TfToken>());
    } else if (value.IsHolding<bool>()) {
        out.text = value.UncheckedGet<bool>() ? "true" : "false";
    } else if (value.IsHolding<SdfSpecifier>()) {
        const SdfSpecifier specifier = value.UncheckedGet<SdfSpecifier>();
        out.text = specifier == SdfSpecifierDef    ? "def"
                   : specifier == SdfSpecifierOver ? "over"
                                                   : "class";
    } else if (value.IsHolding<SdfValueBlock>()) {
        out.text = "None";
    } else if (value.IsHolding<std::vector<TfToken>>()) {
        out.text = Items(value.UncheckedGet<std::vector<TfToken>>());
    } else if (value.IsHolding<SdfVariantSelectionMap>()) {
        for (const auto &[set, selection] :
             value.UncheckedGet<SdfVariantSelectionMap>()) {
            out.text +=
                (out.text.empty() ? "" : ", ") + set + " = " + Item(selection);
        }
        out.text = "{" + out.text + "}";
    } else if (value.IsArrayValued() && value.GetArraySize() > 16) {
        // Streaming a mesh's points to show 80 characters of them is waste.
        out.text = "[" + std::to_string(value.GetArraySize()) + " values]";
    } else {
        std::ostringstream stream;
        stream << value;
        out.text = stream.str();
    }
    return out;
}

// One line of at most 80 bytes, cut on a character boundary.
std::string
OneLine(std::string text)
{
    std::replace(text.begin(), text.end(), '\n', ' ');
    std::replace(text.begin(), text.end(), '\r', ' ');
    if (text.size() <= 80) {
        return text;
    }
    size_t cut = 77;
    while (cut && (static_cast<unsigned char>(text[cut]) & 0xC0) == 0x80) {
        --cut;
    }
    return text.substr(0, cut) + "...";
}

// Whether a weight is of a shape that is off, and nothing else reads it. A
// rig refuses to evaluate with a value held for what it does not read.
bool IsIdleWeight(ovrig_scene &scene, const SdfPath &weight);

} // namespace

struct ovrig_picture_t {
    ovrig::Picture read;
};

struct ovrig_scene : public TfWeakBase {
    UsdStageRefPtr stage;
    // The private stage that edits are made on first, from one to the next.
    std::unique_ptr<rigExec::RigExecKeptEdit> keptEdit;
    // Path table: id - 1 indexes texts; 0 stays invalid.
    std::vector<std::string> texts;
    std::unordered_map<std::string, ovrig_path_id_t> ids;
    // The same by path: writing a path out takes longer than all else about
    // a list of them.
    std::unordered_map<SdfPath, ovrig_path_id_t, SdfPath::Hash> pathIds;
    // The materials last listed, which hold the texts the list is of.
    ovrig::MeshMaterials materialsListed;

    std::vector<Rig> rigs;
    ovrig::Warmer warmer;
    double time = 1.0;
    bool dirty = true;
    // How often the rigs were evaluated (ovrig_scene_evaluations).
    uint64_t evaluations = 0;
    // The thread the evaluator is lent to (ovrig_scene_lend), none when it
    // is not; and the evaluations other threads asked for meanwhile.
    std::atomic<std::thread::id> lentTo{std::thread::id()};
    std::atomic<uint64_t> lendBreaches{0};
    // Whether any rig has interactive overrides.
    bool rigsHeld = false;
    ovrig_generation_t generation = 0;
    ovrig_generation_t acquired = 0;

    // The newest packet's storage, kept until the next evaluation.
    std::vector<ovrig_path_id_t> xformPrims;
    std::vector<double> xformMatrices;
    std::vector<VtVec3fArray> pointArrays;
    std::vector<ovrig_points_span_t> pointSpans;
    std::vector<std::array<float, 16>> primvarValues;
    std::vector<std::string> primvarNames;
    std::vector<ovrig_primvar_span_t> primvarSpans;
    double packetTime = 0.0;

    // A packet's arrays, parked: ovrig_scene_pose_at's result, and the
    // displayed packet while that is being evaluated.
    struct Packet {
        std::vector<ovrig_path_id_t> xformPrims;
        std::vector<double> xformMatrices;
        std::vector<VtVec3fArray> pointArrays;
        std::vector<ovrig_points_span_t> pointSpans;
        std::vector<std::array<float, 16>> primvarValues;
        std::vector<std::string> primvarNames;
        std::vector<ovrig_primvar_span_t> primvarSpans;
    };
    Packet other;
    std::string ghostText;
    std::string heatText;
    ovrig::SurfaceReach reach;
    // The rigs being compiled again on a thread of their own after an edit.
    // Until FinishCompile the evaluators are that thread's: the scene
    // answers from the pose before, stays dirty, and keeps what is previewed
    // for when it is done.
    struct Compile {
        std::thread thread;
        std::atomic<bool> done{false};
        // What the evaluators said last.
        size_t programs = 0;
        std::map<SdfPath, int> ordinals;
        // The rigs in the pose it began in, with what was held then: the pose
        // shown when it is done, if both are still so.
        std::vector<rigExec::RigExecSharedFrame> frames;
        std::map<SdfPath, std::vector<double>> overrides;
        double time = 0.0;
        ~Compile()
        {
            if (thread.joinable()) {
                thread.join();
            }
        }
    };
    std::unique_ptr<Compile> compile;
    // The one that is done, for the next evaluation.
    std::unique_ptr<Compile> compiled;
    // Whether edits leave it to ovrig_scene_compile to evaluate the rigs
    // with them, whether one of them has to be compiled for that, and how
    // often one was.
    bool evaluatesLater = false, compileDue = false;
    // What is to be held from then on, if that changes with the edits.
    std::optional<std::map<SdfPath, std::vector<double>>> holdsNext;
    uint64_t compiles = 0;
    // The steps the rigs would not evaluate with, and why.
    uint32_t takenBack = 0;
    std::string takenWhy;
    // How the last commit's stroke landed, if it had one.
    bool sculpted = false;
    ovrig_sculpt_result_t sculptResult{};
    std::string sculptReason;
    std::vector<uint32_t> sculptUnreached;
    // The blend shape samples last sculpted and the pose they were in, and
    // the poses of the strokes that may yet land.
    struct StrokePose {
        SdfPath rig;
        SdfPathVector samples;
        rigExec::RigExecSculptPose pose;
        // What a mesh in hand in this pose has of it.
        std::weak_ptr<const ovrig::SculptPose> inHand;
    };
    // Of the rig last sculpted: one is as large as the rig itself.
    std::shared_ptr<ovrig::RigSession> rigSession;
    // Copies its rig for it, a little in each frame. `copies`: somebody asks
    // for that (ovrig_scene_shapes_copy).
    struct RigCopying {
        rigExec::RigExecRigCopier copier;
        std::weak_ptr<ovrig::RigSession> of;
        rigExec::RigExecRigCopier::State last =
            rigExec::RigExecRigCopier::State::Working;
        bool awaited = false; // by a hand
        uint64_t edits = 0;   // when it was refused
        std::chrono::steady_clock::time_point since;
    };
    RigCopying rigCopying;
    std::shared_ptr<std::atomic<bool>> copies =
        std::make_shared<std::atomic<bool>>(false);
    std::shared_ptr<ovrig::PosedSample> posedSample;
    std::shared_ptr<const ovrig::SculptPose> sculptPose;
    // Their mesh in that pose without the shapes, and the stageEdits it was
    // found at. A stroke on the shape changes none of it.
    VtVec3fArray shapeBase;
    uint64_t shapeBaseId = 0, shapeBaseEdits = 0;
    std::map<uint64_t, StrokePose> strokePoses;
    // The stroke the last run was refused for.
    int64_t runRefused = -1;
    uint64_t strokePoseCount = 0;
    // How often the stage has changed, for the private stages over it.
    std::shared_ptr<std::atomic<uint64_t>> stageEdits =
        std::make_shared<std::atomic<uint64_t>>(1);
    // What the last commit's shape edit made, if it had one, and why it did
    // not.
    bool shaped = false;
    ovrig_shape_result_t shapeResult{};
    std::string shapeReason;
    std::vector<rigExec::RigExecShapeEdit> shapeEdited;
    std::vector<ovrig_shape_item_t> shapeItems;
    // ovrig_scene_shapes_off's answer.
    std::vector<std::pair<SdfPath, double>> shapesOff;
    // The same of its edit of a skin.
    bool skinned = false;
    std::string skinReason;
    rigExec::RigExecGroupReport skinReport;
    std::vector<ovrig_skin_item_t> skinItems;
    // ovrig_scene_skin_clip's answer.
    rigExec::RigExecInfluenceClip skinClip;
    // The controls' way to a pose: from their neutral to where it is reached,
    // and what that was found in.
    struct PoseWay {
        rigExec::RigExecSculptPose at;
        std::vector<double> from;
        std::vector<std::pair<SdfPath, double>> to;
        std::vector<std::pair<SdfPath, std::string>> refused;
        float weight = 0.0f, givenWeight = 0.0f;
        std::vector<float> weights; // at even steps of it, once asked for
    };
    // Those asked about since the last edit that can change them.
    std::map<SdfPath, PoseWay> poseWays;
    bool poseWaysStale = false;
    // Whether no pose goes by what is below a mover of shapes, what outside
    // of them reads there, and what is to be read again for it.
    bool shapesApart = false;
    std::set<SdfPath> shapeReaders;
    SdfPathVector shapeReadsDue{SdfPath::AbsoluteRootPath()};
    // ovrig_scene_pose_goal's answer: what it points into.
    std::vector<ovrig_control_value_t> goalValues;
    std::vector<ovrig_refused_control_t> goalRefused;
    // ovrig_scene_shape_deltas' answer.
    rigExec::RigExecShapeDeltas shapeDeltas;
    // ovrig_scene_shapes' answer: what its rows point into.
    std::vector<std::vector<ovrig_path_id_t>> shapeParts;
    std::vector<std::vector<ovrig_shape_sample_t>> shapeSamples;
    // ovrig_scene_subsets' rows, with the strings they point into.
    std::vector<ovrig::SubsetInfo> subsets;
    // ovrig_scene_mesh_mirror's pairings by mesh and axis, each with what
    // its points and faces hashed to when it was made.
    std::map<std::pair<SdfPath, int>, std::pair<size_t, ovrig::MirrorTable>>
        mirrors;
    // ovrig_scene_weight_tree's rows, with the strings they point into.
    std::vector<rigExec::RigExecWeightNode> weightNodes;
    std::vector<std::string> weightTypes;
    // Control wires, read again after any change.
    ovrig::GuideIndex guides;
    bool guidesStale = true;
    std::vector<ovrig::GuideLine> guideLines;
    // Edits that can change them, and those and the time they are read at.
    uint64_t wireEdits = 1, guideLinesEdits = 0;
    double guideLinesTime = 0.0;

    // What the box around all there is to see is made of, in the stage's
    // order. Finding it takes a walk over every prim, and only an edit of
    // what prims there are, of what they are or of whether they show changes
    // it; or the time, on a stage where that shows and hides.
    std::vector<UsdPrim> drawn;
    bool drawnStale = true;
    bool drawnVaries = false;
    double drawnTime = 0.0;

    const std::vector<UsdPrim> &Drawn(double time)
    {
        if (!drawnStale && (!drawnVaries || drawnTime == time)) {
            return drawn;
        }
        drawn.clear();
        drawnStale = drawnVaries = false;
        drawnTime = time;
        UsdPrimRange range =
            UsdPrimRange::Stage(stage, UsdTraverseInstanceProxies());
        for (auto it = range.begin(); it != range.end(); ++it) {
            const UsdGeomImageable imageable(*it);
            if (!imageable) {
                continue;
            }
            // Visibility and guide purpose are inherited, so neither needs
            // its subtree looked at.
            const UsdAttribute shows = imageable.GetVisibilityAttr();
            drawnVaries = drawnVaries || shows.ValueMightBeTimeVarying();
            TfToken visibility;
            shows.Get(&visibility, UsdTimeCode(time));
            TfToken purpose;
            imageable.GetPurposeAttr().Get(&purpose);
            if (visibility == UsdGeomTokens->invisible ||
                purpose == UsdGeomTokens->guide) {
                it.PruneChildren();
                continue;
            }
            // Only drawn geometry frames the view: a rig control is boundable
            // too, once its schema is loaded, and its shape is not in the
            // picture.
            if (it->IsA<UsdGeomGprim>()) {
                drawn.push_back(*it);
            }
        }
        return drawn;
    }

    // Trades the displayed packet's arrays with a parked one's. The spans
    // point into heap storage, which moves with its vector.
    void SwapPacket(Packet *parked)
    {
        xformPrims.swap(parked->xformPrims);
        xformMatrices.swap(parked->xformMatrices);
        pointArrays.swap(parked->pointArrays);
        pointSpans.swap(parked->pointSpans);
        primvarValues.swap(parked->primvarValues);
        primvarNames.swap(parked->primvarNames);
        primvarSpans.swap(parked->primvarSpans);
    }

    std::map<SdfPath, std::vector<double>> overrides;
    // When the overrides would be keyed; NaN while they hold at every
    // time. The rigs have `applied`: the overrides themselves, or what
    // keying them at overrideKey leaves at the scene time.
    double overrideKey = std::numeric_limits<double>::quiet_NaN();
    std::map<SdfPath, std::vector<double>> applied;
    // Curves shown as an edit in progress would leave them
    // (ovrig_scene_preview_curves).
    std::map<SdfPath, TsSpline> curvePreviews;
    std::map<long long, ovrig_frame_state_t> frames;
    std::deque<ovrig_change_t> changes;
    std::vector<Step> undo;
    std::vector<Step> redo;
    // The joined live session's layer, or null.
    ovrig::LiveLink *live = nullptr;
    std::string liveIdentifier; // ovrig_scene_live_info's answer

    // Whether a spline authored in `layer` would go to a session whose
    // client cannot send one.
    bool RefusesCurves(const SdfLayerHandle &layer) const
    {
        return ovrig::IsLiveLayer(layer) && !ovrig::LiveCarriesCurves(live);
    }
    struct LayerEntry {
        std::string identifier;
        std::string name;
        SdfLayerRefPtr layer; // null when it could not be opened
        ovrig_layer_info_t info{};
    };
    std::vector<LayerEntry> layerTree;
    // Muted layers and everything they sublayer, kept open so unsaved
    // edits and the undo steps that reach them survive the mute.
    std::map<std::string, std::vector<SdfLayerRefPtr>> heldMuted;
    // The last ovrig_scene_opinions answer and the strings it points into.
    struct Opinion {
        ovrig_opinion_t raw{};
        std::string layerName, key, value;
    };
    std::vector<Opinion> opinions;
    // ovrig_scene_file_layers' last answer and the strings it points into.
    std::vector<ovrig::FileLayer> fileLayers;
    // How often each layer's content has changed, by identifier.
    std::map<std::string, uint64_t> layerRevisions;
    TfNotice::Key layersKey;
    // ovrig_scene_text_layers' last answer.
    std::vector<ovrig::TextLayer> textLayers;
    // The last ovrig_scene_layer_text answer, the layer it is of, and
    // where its specs start, scanned when first asked for.
    std::string layerText;
    std::string layerTextOf;
    bool layerTextScanned = false;
    std::map<SdfPath, ovrig::TextPlace> layerTextSpecs;
    // The last ovrig_scene_flattened_text answer.
    std::string flattenedText;
    std::string textMessage; // ovrig_text_result_t::message
    // The last ovrig_scene_opinion_stacks answer and its strings.
    struct StackRecord {
        ovrig_stack_opinion_t raw{};
        std::string key, layerName, layerIdentifier, spec, at, in, value,
            reason;
    };
    std::vector<StackRecord> stacks;
    // The last prim and property answers and the strings they point into.
    struct PrimRow {
        ovrig_prim_info_t raw{};
        std::string name, type, kind;
    };
    std::vector<PrimRow> primRows;
    struct PropertyRow {
        ovrig_property_info_t raw{};
        std::string name, type, value;
    };
    std::vector<PropertyRow> propertyRows;
    std::vector<std::string> primTypes;
    // ovrig_scene_operator_types' answer: type, name and family, and
    // whether the type waits for wiring.
    struct OperatorTypeRow {
        std::string type, name, family;
        bool needsWiring = false;
        uint32_t capabilities = 0;
    };
    std::vector<OperatorTypeRow> operatorTypes;
    TfNotice::Key noticeKey;
    // What the lists below are made of, and so which a change is for.
    ovrig::StageIndex index;
    ovrig::PoseIndex poses;
    std::vector<Picker> pickers;
    bool pickersStale = true;
    std::set<SdfPath> driven;
    std::string displayName;   // ovrig_scene_display_name's last answer
    std::set<SdfPath> layered; // avars an animation layer's mover moves
    // The movers that work out a shape's weight from those of others.
    std::map<SdfPath, SdfPathVector> combining;
    bool drivenStale = true;
    std::vector<ovrig_limb_t> limbs;
    bool limbsStale = true;
    struct SpaceSwitch {
        ovrig_space_switch_t raw{};
        std::vector<std::string> labels;
        std::vector<ovrig_str_t> views;
    };
    std::vector<SpaceSwitch> spaceSwitches;
    bool spaceSwitchesStale = true;
    // Whether the stage changed since the last ovrig_scene_deformers answer,
    // and the time and the compiled rigs it was for. The marking menu's
    // panel asks every frame, and finding them walks the whole stage.
    bool deformersStale = true;
    double deformersTime = 0.0;
    size_t deformersRigs = 0;
    // The last ovrig_scene_deformers answer and the type names it points
    // into.
    std::vector<ovrig_deformer_t> deformers;
    std::vector<std::string> deformerTypes;
    // The last ovrig_scene_arcs answer and the strings it points into.
    struct ArcRecord {
        ovrig_arc_t raw{};
        std::string layerName, asset, target, selection;
    };
    std::vector<ArcRecord> arcs;
    // The last ovrig_scene_arc_targets answer.
    std::vector<std::string> arcTargets;
    // ovrig_scene_value_texts' and ovrig_scene_value_choices' last answer.
    std::vector<std::string> valueTexts;
    // The last ovrig_scene_channels answer and the strings it points into.
    struct ChannelRecord {
        ovrig_channel_t raw{};
        std::string name, unit;
    };
    std::vector<ChannelRecord> channels;
    // Touch regions and their meshes, found again after a resync or an
    // edit to a region, and posed once per packet.
    ovrig::TouchIndex touch;
    bool touchStale = true;
    static constexpr ovrig_generation_t kUnposed = ~ovrig_generation_t{0};
    ovrig_generation_t touchPosed = kUnposed;
    std::vector<ovrig_touch_region_t> touchRegions;

    ovrig_path_id_t Intern(const std::string &text)
    {
        const auto it = ids.find(text);
        if (it != ids.end()) {
            return it->second;
        }
        texts.push_back(text);
        const ovrig_path_id_t id = texts.size();
        ids.emplace(text, id);
        return id;
    }

    ovrig_path_id_t InternPath(const SdfPath &path)
    {
        if (path.IsEmpty()) {
            return OVRIG_INVALID_PATH_ID;
        }
        const auto [it, fresh] = pathIds.try_emplace(path);
        if (fresh) {
            it->second = Intern(path.GetString());
        }
        return it->second;
    }

    bool Path(ovrig_path_id_t id, SdfPath *out) const
    {
        if (id == OVRIG_INVALID_PATH_ID || id > texts.size()) {
            return false;
        }
        *out = SdfPath(texts[id - 1]);
        return !out->IsEmpty();
    }
    bool Paths(const ovrig_path_id_t *ids, uint32_t count,
               SdfPathVector *out) const
    {
        for (uint32_t i = 0; i < count; ++i) {
            SdfPath path;
            if (!Path(ids[i], &path)) {
                return false;
            }
            out->push_back(path);
        }
        return true;
    }

    Rig *RigOf(const SdfPath &path)
    {
        for (Rig &rig : rigs) {
            if (path.HasPrefix(rig.path)) {
                return &rig;
            }
        }
        return nullptr;
    }

    void Push(ovrig_change_kind_t kind, const SdfPath &path)
    {
        changes.push_back(ovrig_change_t{kind, InternPath(path)});
    }

    void MarkStale()
    {
        dirty = true;
        warmer.Invalidate();
        for (auto &entry : frames) {
            if (entry.second == OVRIG_FRAME_READY) {
                entry.second = OVRIG_FRAME_STALE;
            }
        }
    }

    // The blend shape movers of the rigs, and the shapes of those asked for.
    // Listing them walks the rig, and only an edit to what they are of makes
    // it needed again: not a pose, a stroke or a key.
    struct ShapeMover {
        SdfPath rig, mover, mesh;
        SdfPathVector shapes;
        bool listed = false;
        std::vector<rigExec::RigExecShapeInfo> infos;
        SdfPathVector partners; // of each, or empty
    };
    std::vector<ShapeMover> shapeMovers;
    bool shapeMoversStale = true;
    // Shapes a worker listed ahead, by mover, and the stageEdits it did at. It
    // has the LayerLock before `held`, so that whoever waits for `held` waits
    // for no more than the lists.
    struct ShapesAhead {
        struct List {
            std::vector<rigExec::RigExecShapeInfo> infos;
            SdfPathVector partners;
        };
        std::mutex held;
        std::map<SdfPath, List> lists;
        uint64_t edits = 0;
        // Another thread is about to list them or at it, with no wait for the
        // LayerLock before it.
        std::atomic<bool> coming{false};
        // The scene's thread is about to ask for them itself.
        std::atomic<bool> claimed{false};
        // Whoever is to list them has one: the last to go ends it, whether or
        // not they were listed.
        struct Coming {
            explicit Coming(std::shared_ptr<ShapesAhead> of)
                : ahead(std::move(of))
            {
                ahead->claimed = false;
                ahead->coming = true;
            }
            ~Coming()
            {
                ahead->coming = false;
            }
            Coming(const Coming &) = delete;
            Coming &operator=(const Coming &) = delete;
            std::shared_ptr<ShapesAhead> ahead;
        };
    };
    std::shared_ptr<ShapesAhead> shapesAhead = std::make_shared<ShapesAhead>();
    std::shared_ptr<ovrig::Topologies> topologies =
        std::make_shared<ovrig::Topologies>();
    uint64_t shapeMoversEdits = 0;
    uint64_t shapeEdits = 1;
    // Of shapeEdits, those that turned shapes on or off and no more, and how
    // many of them the movers have.
    uint64_t shapeTurns = 0;
    uint64_t shapeMoversTurns = 0;

    // Where the influences of a skin in hand rest, and the count of edits
    // to such places it was read at.
    struct InfluenceRests {
        uint64_t edits = 0;
        std::vector<GfVec3f> rests;
        std::vector<std::string> names;
        std::string why;
    };
    std::map<SdfPath, InfluenceRests> influenceRests;
    uint64_t restEdits = 1;

    // Edits of anything but a mesh's numbers (IsMeshNumbers).
    uint64_t layoutEdits = 1;
    // Those of layoutEdits that did more than turn shapes on or off.
    uint64_t wiringEdits = 1;
    // Of the mesh last asked about, and the edits it has.
    rigExec::RigExecShapeWiring shapeWiring;
    uint64_t shapeWiringEdits = 0;
    uint64_t shapeWiringTurns = 0;

    // Whether a change is of the numbers a mover has for each of a mesh's
    // points and no more: its joint weights, a painted weight, where a wire
    // has them, a shape's offsets. They say how points move. What the panels list, the order the
    // rig runs in and where a control or a pose stands say nothing of them, so
    // none of that is read again after a stroke.
    bool IsMeshNumbers(const SdfPath &path) const
    {
        using namespace rigExec::SchemaAttrText;
        static const std::set<TfToken> kSkin{TfToken(rigExecJointIndices),
                                             TfToken(rigExecJointWeights),
                                             TfToken(rigExecElementSize)};
        static const std::set<TfToken> kPainted{TfToken(rigExecValues),
                                                TfToken(rigExecIndices),
                                                TfToken(rigExecDefaultWeight),
                                                TfToken(
                                                    rigExecRepresentation)};
        static const std::set<TfToken> kOffsets{TfToken("offsets"),
                                                TfToken("normalOffsets"),
                                                TfToken("pointIndices")};
        if (!path.IsPrimPropertyPath()) {
            return false;
        }
        const TfToken &name = path.GetNameToken();
        static const TfToken kBind(rigExecBindCoordinates);
        if (name == kBind) {
            return true; // of a wire or of what holds them for it
        }
        const bool skin = kSkin.count(name), painted = kPainted.count(name),
                   offsets = kOffsets.count(name);
        if (!skin && !painted && !offsets) {
            return false;
        }
        const UsdPrim prim = stage->GetPrimAtPath(path.GetPrimPath());
        const std::string type =
            prim ? prim.GetTypeName().GetString() : std::string();
        return skin ? type == "RigExecSkinMover" ||
                          type == "RigExecLayeredSkinMover"
                    : type == (painted ? "RigExecStaticWeight" : "BlendShape");
    }

    // Whether a change is of the value of one of a prim's own avars and no
    // more: not of its connections, and the avar is there without it. The
    // schema has some avars; a rig declares others of its own (an IK/FK
    // switch, a stretch), and those are there where a layer said so before:
    // the first value a layer gives one comes with its type, which has to be
    // the one it had.
    bool IsAvarValue(const SdfPath &path, const TfTokenVector &fields) const
    {
        static const std::set<TfToken> kOfValue{SdfFieldKeys->Default,
                                                SdfFieldKeys->TimeSamples,
                                                SdfFieldKeys->Spline};
        static const std::set<TfToken> kOfSpec{SdfFieldKeys->TypeName,
                                               SdfFieldKeys->Custom,
                                               SdfFieldKeys->Variability};
        if (!path.IsPrimPropertyPath() || fields.empty() ||
            !TfStringStartsWith(path.GetName(), "avars:")) {
            return false;
        }
        bool declares = false;
        for (const TfToken &field : fields) {
            if (kOfSpec.count(field)) {
                declares = true;
            } else if (!kOfValue.count(field)) {
                return false;
            }
        }
        const UsdPrim prim = stage->GetPrimAtPath(path.GetPrimPath());
        if (!prim) {
            return false;
        }
        if (prim.GetPrimDefinition().GetPropertyDefinition(
                path.GetNameToken())) {
            return true;
        }
        const UsdAttribute avar = prim.GetAttribute(path.GetNameToken());
        if (!avar) {
            return false;
        }
        const SdfPropertySpecHandleVector said =
            avar.GetPropertyStack(UsdTimeCode::Default());
        if (!declares) {
            return !said.empty();
        }
        // Declared again: by another layer than the one that had it, and
        // as the same.
        return said.size() > 1 &&
               std::all_of(said.begin() + 1, said.end(),
                           [&](const SdfPropertySpecHandle &spec) {
                               return spec->GetTypeName() ==
                                          said[0]->GetTypeName() &&
                                      spec->GetVariability() ==
                                          said[0]->GetVariability() &&
                                      spec->IsCustom() == said[0]->IsCustom();
                           });
    }

    // Whether a change is of which of its shapes a mover has on.
    bool TurnsShapes(const SdfPath &path) const
    {
        static const TfToken kInputs("rigExec:blendInputs");
        if (!path.IsPropertyPath() || path.GetNameToken() != kInputs) {
            return false;
        }
        const UsdPrim prim = stage->GetPrimAtPath(path.GetPrimPath());
        return prim && prim.GetTypeName() ==
                           rigExec::SchemaType::RigExecBlendShapeMover;
    }

    // Whether something is of a shape: also the offsets of one of its samples,
    // which can lie anywhere.
    bool OfShape(const SdfPath &path) const
    {
        if (index.OfShapes(path)) {
            return true;
        }
        static const TfToken kOffsets("BlendShape");
        const UsdPrim prim = stage->GetPrimAtPath(path.GetPrimPath());
        return prim && prim.GetTypeName() == kOffsets;
    }

    // Whether a change is of shapes and what combines them alone, as the index
    // has it from before and as the stage has it now.
    bool EditsShapes(const SdfPath &path) const
    {
        static const TfToken kMoves("rigExec:moves");
        if (TurnsShapes(path) || index.BelowShapes(path)) {
            return true;
        }
        if (path.IsPropertyPath()) {
            return path.GetNameToken() != kMoves && OfShape(path);
        }
        bool any = false;
        if (!index.OnlyOfShapes(path, &any) || poses.AnyBelow(path)) {
            return false;
        }
        const UsdPrim root = stage->GetPrimAtPath(path);
        if (!root) {
            return any;
        }
        // The first combination brings a prim for all of them to be under.
        static const TfToken kScope("Scope");
        SdfPathVector targets;
        UsdPrimRange range = UsdPrimRange::AllPrims(root);
        for (auto it = range.begin(); it != range.end(); ++it) {
            const UsdRelationship moves = it->GetRelationship(kMoves);
            if (!moves) {
                if (it->GetTypeName() != kScope) {
                    return false;
                }
                continue;
            }
            targets.clear();
            moves.GetTargets(&targets);
            if (targets.empty() ||
                !std::all_of(targets.begin(), targets.end(),
                             [&](const SdfPath &target) {
                                 return index.BelowShapes(target);
                             })) {
                return false;
            }
            it.PruneChildren(); // its inputs
        }
        return true;
    }

    void OnObjectsChanged(const UsdNotice::ObjectsChanged &notice,
                          const UsdStageWeakPtr &)
    {
        ++*stageEdits;
        MarkStale();
        const auto numbers = [&](const SdfPath &path) {
            return IsMeshNumbers(path);
        };
        const auto resynced = notice.GetResyncedPaths();
        const auto changed = notice.GetChangedInfoOnlyPaths();
        // Of all a property can say, whether a prim shows; whatever is said
        // of a prim itself may be anything.
        const auto shows = [](const SdfPath &path) {
            return !path.IsPropertyPath() ||
                   path.GetNameToken() == UsdGeomTokens->visibility ||
                   path.GetNameToken() == UsdGeomTokens->purpose;
        };
        drawnStale = drawnStale ||
                     std::any_of(resynced.begin(), resynced.end(), shows) ||
                     std::any_of(changed.begin(), changed.end(), shows);
        // The first edit of a prim in a layer makes specs there, for it and
        // its ancestors, that say nothing; its undo removes them.
        const auto empty = [&](const SdfPath &path) {
            return path.IsPrimPath() && !notice.HasChangedFields(path);
        };
        // A pose, which nothing but a wire's colour follows.
        const auto poses = [&](const SdfPath &path) {
            return IsAvarValue(path, notice.GetChangedFields(path));
        };
        // An edit of shapes leaves the ways to poses as they are, where no
        // pose goes by them. Asked of the index before that changes.
        const auto ways = [&](const SdfPath &path) {
            if (empty(path)) {
                return;
            }
            const bool shape = EditsShapes(path);
            poseWaysStale = poseWaysStale || !shape || !shapesApart;
            if (!shape && !numbers(path) && !poses(path)) {
                shapeReadsDue.push_back(path);
            }
        };
        std::for_each(resynced.begin(), resynced.end(), ways);
        std::for_each(changed.begin(), changed.end(), ways);
        bool laid = false, wires = false;
        for (const SdfPath &path : resynced) {
            laid = laid || !numbers(path);
            wires =
                wires || (!numbers(path) && !TurnsShapes(path) && !poses(path));
        }
        for (const SdfPath &path : changed) {
            const bool says = !numbers(path) && !empty(path);
            laid = laid || says;
            wires = wires || (says && !TurnsShapes(path) && !poses(path));
        }
        layoutEdits += laid ? 1 : 0;
        wiringEdits += wires ? 1 : 0;
        for (const SdfPath &path : resynced) {
            if (poses(path)) {
                wireEdits += guides.Follows(path) ? 1 : 0;
            } else if (!numbers(path)) {
                Changed(path);
            }
        }
        for (const SdfPath &path : changed) {
            if (poses(path)) {
                wireEdits += guides.Follows(path) ? 1 : 0;
            } else if (!empty(path) && !numbers(path)) {
                Changed(path);
            }
        }
        static const TfToken kMoves("rigExec:moves");
        // What places a joint or its mesh at rest, or says which they are.
        const auto rests = [](const SdfPath &path) {
            return !path.IsPropertyPath() ||
                   TfStringStartsWith(path.GetName(), "rest:") ||
                   TfStringStartsWith(path.GetName(), "xformOp") ||
                   path.GetName() == "rigExec:influences" ||
                   path.GetNameToken() == kMoves;
        };
        const auto shapes = [](const SdfPath &path) {
            return !path.IsPropertyPath() ||
                   TfStringStartsWith(path.GetName(), "rigExec:") ||
                   TfStringStartsWith(path.GetName(), "inputs:");
        };
        for (const SdfPath &path : notice.GetResyncedPaths()) {
            if (poses(path)) {
                // The first value a layer gives an avar: a pose as the next
                // will be, and no change to the rig.
                Push(OVRIG_CHANGE_VALUE, path);
                continue;
            }
            shapeEdits += shapes(path) ? 1 : 0;
            shapeTurns += TurnsShapes(path) ? 1 : 0;
            restEdits += rests(path) ? 1 : 0;
            Rig *rig = RigOf(path);
            if (rig) {
                rig->moversBuilt = false;
                for (auto it = rig->moverRows.begin();
                     it != rig->moverRows.end();) {
                    const bool of = path.IsPropertyPath()
                                        ? it->first == path.GetPrimPath()
                                        : it->first.HasPrefix(path);
                    it = of ? rig->moverRows.erase(it) : std::next(it);
                }
            }
            Push(rig ? OVRIG_CHANGE_RIG : OVRIG_CHANGE_STRUCTURE, path);
        }
        for (const SdfPath &path : notice.GetChangedInfoOnlyPaths()) {
            shapeEdits += path.IsPropertyPath() && shapes(path) ? 1 : 0;
            shapeTurns += TurnsShapes(path) ? 1 : 0;
            restEdits += path.IsPropertyPath() && rests(path) ? 1 : 0;
            if (path.IsPropertyPath() &&
                (TfStringStartsWith(path.GetName(), "rigExec:touch:") ||
                 path.GetNameToken() == UsdGeomTokens->faceVertexCounts ||
                 path.GetNameToken() == UsdGeomTokens->faceVertexIndices ||
                 path.GetNameToken() == UsdGeomTokens->points)) {
                TouchChanged(path);
            }
            Push(OVRIG_CHANGE_VALUE, path);
        }
    }

    // Marks the lists a changed object is something to.
    void Changed(const SdfPath &path)
    {
        // What a list reads of a prim that only moves others.
        static const std::set<TfToken> kOfMovers{
            TfToken("rigExec:moves"),
            TfToken(rigExec::SchemaAttrText::rigExecWeightObject),
            TfToken("inputs:enabled")};
        using Index = ovrig::StageIndex;
        poses.Changed(stage, path);
        bool wired = false;
        const uint32_t parts = index.Changed(stage, path, &wired);
        const bool other = parts & Index::Other;
        // A wire's colour can follow any value there is, and a scope can
        // hide it.
        if ((parts && !(parts & Index::BlendShapes)) || guides.Follows(path) ||
            path.GetNameToken() == UsdGeomTokens->visibility) {
            ++wireEdits;
        }
        if (!parts || (!other && path.IsPropertyPath() &&
                       !kOfMovers.count(path.GetNameToken()))) {
            return;
        }
        deformersStale = true;
        drivenStale = drivenStale || (parts & Index::Mover);
        shapeMoversStale = shapeMoversStale || (parts & Index::BlendShapes);
        limbsStale = limbsStale || other || wired;
        spaceSwitchesStale = spaceSwitchesStale || other || wired;
        pickersStale = pickersStale || other;
        guidesStale = guidesStale || other;
        if (other) {
            // An attribute's first opinion resyncs it. Where that only says
            // where a mesh is or how it looks, its touch triangles are what
            // they were, and a mesh of a million points is not worth indexing
            // again for.
            TouchChanged(path);
        }
    }

    void OnLayersChanged(const SdfNotice::LayersDidChange &notice)
    {
        if (ovrig::OnPrivateStage()) {
            return;
        }
        for (const auto &entry : notice.GetChangeListVec()) {
            if (entry.first) {
                ++layerRevisions[entry.first->GetIdentifier()];
            }
        }
    }

    void FindRigs()
    {
        rigs.clear();
        for (const UsdPrim &prim : stage->Traverse()) {
            if (prim.GetTypeName() == rigExec::SchemaType::RigExecRoot) {
                Rig rig;
                rig.path = prim.GetPath();
                rig.evaluator = std::make_unique<rigExec::RigExecRigEvaluator>(
                    stage, rig.path);
                // For poses to come, which it then takes up as it stands.
                rig.evaluator->SetEditRoom(true);
                rigs.push_back(std::move(rig));
            }
        }
    }

    // Evaluates every rig at the displayed time and refills the packet.
    void Evaluate()
    {
        if (compile) {
            return;
        }
        ++evaluations;
        const std::thread::id lent = lentTo.load();
        if (lent != std::thread::id() && lent != std::this_thread::get_id() &&
            lendBreaches.fetch_add(1) == 0) {
            std::fprintf(stderr,
                         "ovrigScene: the rigs were evaluated by a thread "
                         "they are not lent to\n");
        }
        compileDue = false;
        const std::unique_ptr<Compile> made = std::move(compiled);
        const bool as = made && made->time == time &&
                        made->overrides == overrides &&
                        curvePreviews.empty() && std::isnan(overrideKey);
        xformPrims.clear();
        xformMatrices.clear();
        pointArrays.clear();
        pointSpans.clear();
        primvarValues.clear();
        primvarNames.clear();
        primvarSpans.clear();
        UsdGeomXformCache xforms{UsdTimeCode(time)};
        std::string problems;
        // A whole frame with nothing held over the stage's values is the
        // one the warmer keeps.
        const long long whole = std::llround(time);
        const bool keepable = double(whole) == time && overrides.empty() &&
                              applied.empty() && curvePreviews.empty();
        for (Rig &rig : rigs) {
            const size_t index = size_t(&rig - rigs.data());
            rig.frame = keepable ? warmer.Find(whole, index) : nullptr;
            if (!rig.frame) {
                rig.frame = as ? made->frames[index] : nullptr;
                if (!rig.frame) {
                    rig.frame = rigExec::RigExecShareFrame(
                        rig.evaluator->Evaluate(UsdTimeCode(time)));
                }
                if (keepable && rig.frame && rig.frame->IsValid()) {
                    warmer.Store(whole, index, rigs.size(), rig.frame);
                }
            }
            if (!rig.frame || !rig.frame->IsValid()) {
                // What stopped it goes before what a rig that runs may say
                // too: a notice has room for the first alone.
                std::string others, warnings;
                rig.problems.clear();
                const size_t n =
                    rig.frame ? rig.frame->GetDiagnosticCount() : 0;
                for (size_t i = 0; i < n; ++i) {
                    const std::string said = rig.frame->GetDiagnostic(i);
                    std::string &to = said.rfind("warning:", 0) == 0 ? warnings
                                      : said.find(" failed: ") == said.npos
                                          ? others
                                          : rig.problems;
                    to += " " + said + ";";
                }
                rig.problems += others + warnings;
                problems += rig.path.GetString() + ":" + rig.problems;
                rig.frame.reset();
                continue;
            }
            const UsdPrim asset =
                stage->GetPrimAtPath(rig.path.GetParentPath());
            rig.assetToWorld = asset ? xforms.GetLocalToWorldTransform(asset)
                                     : GfMatrix4d(1.0);
            for (const auto domain :
                 {rigExec::RigExecFrameDomain::ControlFrame,
                  rigExec::RigExecFrameDomain::JointFrameFinal}) {
                const size_t count = rig.frame->GetCount(domain);
                for (size_t i = 0; i < count; ++i) {
                    const rigExec::RigExecPointFrame points =
                        rig.frame->GetPointFrame(domain, i);
                    GfMatrix4d m;
                    if (!points.IsValid() ||
                        !rigExec::RigExecPointsToMatrix(kIdentityLandmarks,
                                                        points, &m)) {
                        continue;
                    }
                    xformPrims.push_back(
                        InternPath(rig.frame->GetPath(domain, i)));
                    const size_t at = xformMatrices.size();
                    xformMatrices.resize(at + 16);
                    StoreMatrix(m * rig.assetToWorld, &xformMatrices[at]);
                }
            }
            const auto moved = rigExec::RigExecFrameDomain::MovedProperty;
            const size_t count = rig.frame->GetCount(moved);
            const std::vector<SdfPath> projectors =
                rig.evaluator->GetSurfaceProjectorTargets();
            for (size_t i = 0; i < count; ++i) {
                const SdfPath &path = rig.frame->GetPath(moved, i);
                // A matrix the rig computes for a mesh's shader: a
                // projector's frame is local to the mesh, the rest are
                // plain numbers.
                GfMatrix4d matrix;
                if (TfStringStartsWith(path.GetName(), "primvars:") &&
                    rig.frame->GetMovedValue(i, &matrix)) {
                    if (std::find(projectors.begin(), projectors.end(), path) !=
                        projectors.end()) {
                        const UsdPrim mesh =
                            stage->GetPrimAtPath(path.GetPrimPath());
                        if (mesh) {
                            matrix *= xforms.GetLocalToWorldTransform(mesh);
                        }
                    }
                    std::array<float, 16> values;
                    for (size_t k = 0; k < 16; ++k) {
                        values[k] = float(matrix.GetArray()[k]);
                    }
                    primvarValues.push_back(values);
                    primvarNames.push_back(path.GetName().substr(9));
                    primvarSpans.push_back(ovrig_primvar_span_t{
                        InternPath(path.GetPrimPath()), {}, nullptr, 4, 4});
                    continue;
                }
                if (path.GetNameToken() != UsdGeomTokens->points) {
                    continue;
                }
                VtVec3fArray points;
                if (rig.frame->GetMovedValue(i, &points)) {
                    pointArrays.push_back(std::move(points));
                    pointSpans.push_back(ovrig_points_span_t{
                        InternPath(path.GetPrimPath()), nullptr,
                        uint32_t(pointArrays.back().size())});
                }
            }
        }
        // The arrays have stopped moving; the spans can point into them.
        for (size_t i = 0; i < pointSpans.size(); ++i) {
            pointSpans[i].points =
                reinterpret_cast<const float *>(pointArrays[i].cdata());
        }
        for (size_t i = 0; i < primvarSpans.size(); ++i) {
            primvarSpans[i].name =
                ovrig_str_t{primvarNames[i].data(), primvarNames[i].size()};
            primvarSpans[i].values = primvarValues[i].data();
        }
        packetTime = time;
        ++generation;
        dirty = false;
        frames[std::llround(time)] = OVRIG_FRAME_READY;
        if (!problems.empty()) {
            tLastError = "a rig did not evaluate: " + problems;
        }
    }

    // The rig ovrig_scene_bad_rig tells of, and the packet it was looked for
    // in.
    ovrig_bad_rig_t badRig{};
    std::string badRigReason;
    ovrig_generation_t badRigOf = 0;
    // The movers made here that never ran, as a new one may want more than its
    // schema gives it: nothing is said of them.
    std::set<SdfPath> neverRan;

    // Works out what of the touch index a changed object leaves standing.
    void TouchChanged(const SdfPath &path)
    {
        if (touchStale) {
            return;
        }
        if (path.IsPropertyPath()) {
            const TfToken &name = path.GetNameToken();
            if (name == UsdGeomTokens->xformOpOrder ||
                name == UsdGeomTokens->normals ||
                TfStringStartsWith(name, "xformOp:") ||
                TfStringStartsWith(name, "primvars:")) {
                return;
            }
            if (name == UsdGeomTokens->points) {
                VtVec3fArray points;
                const UsdAttribute attr = stage->GetAttributeAtPath(path);
                if (attr && attr.Get(&points) &&
                    touch.PointsChanged(path.GetPrimPath(), points.size(),
                                        attr.ValueMightBeTimeVarying())) {
                    touchPosed = kUnposed;
                    return;
                }
            }
        }
        touchStale = true;
    }

    // The touch index, built and posed for the newest packet.
    ovrig::TouchIndex &Touch()
    {
        if (dirty) {
            Evaluate();
        }
        if (touchStale) {
            touch.Build(stage);
            touchStale = false;
            touchPosed = kUnposed;
        }
        if (touchPosed != generation) {
            std::map<SdfPath, size_t> moved;
            for (size_t i = 0; i < pointSpans.size(); ++i) {
                SdfPath path;
                if (Path(pointSpans[i].prim, &path)) {
                    moved.emplace(path, i);
                }
            }
            // Before the first packet the meshes are where they rest.
            touch.Pose(stage, UsdTimeCode(generation ? packetTime : time),
                       [&](const SdfPath &mesh) -> const VtVec3fArray * {
                           const auto it = moved.find(mesh);
                           return it == moved.end() ? nullptr
                                                    : &pointArrays[it->second];
                       });
            touchPosed = generation;
        }
        return touch;
    }

    static SdfPath FirstTarget(const UsdPrim &prim, const TfToken &name)
    {
        SdfPathVector targets;
        if (UsdRelationship rel = prim.GetRelationship(name)) {
            rel.GetForwardedTargets(&targets);
        }
        return targets.empty() ? SdfPath() : targets.front().GetPrimPath();
    }

    // Roles come from prim types and the compiled mover order, never from
    // where a prim sits.
    void BuildMovers(Rig &rig)
    {
        static const TfToken kSpace("rigExec:space");
        static const TfToken kTransformSpace("rigExec:transformSpace");
        static const TfToken kChannelSpaces("rigExec:channelSpaces");
        rig.movers.clear();
        std::unordered_map<SdfPath, std::pair<int, bool>, SdfPath::Hash>
            compiled;
        for (const rigExec::RigExecMoverRecord &record :
             rig.evaluator->GetMoverOrder()) {
            compiled[record.moverPath] = {
                record.ordinal,
                rigExec::RigExecRigEvaluator::IsConstraintOperatorType(
                    record.schemaType)};
        }
        const UsdPrim rootPrim = stage->GetPrimAtPath(rig.path);
        const auto read = [&](const UsdPrim &prim, Rig::MoverRow *row) {
            const std::string type = prim.GetTypeName().GetString();
            if (prim == rootPrim || type.rfind("RigExec", 0) != 0) {
                return;
            }
            row->part = true;
            ovrig_mover_info_t &info = row->info;
            info.prim = InternPath(prim.GetPath());
            info.rig_root = InternPath(rig.path);
            if (prim.GetTypeName() == rigExec::SchemaType::RigExecControl) {
                info.role = OVRIG_ROLE_CONTROL;
                info.space = InternPath(FirstTarget(prim, kChannelSpaces));
                return;
            }
            info.role =
                prim.GetTypeName() == rigExec::SchemaType::RigExecJoint
                    ? OVRIG_ROLE_JOINT
                : EndsWith(type, "Weight")    ? OVRIG_ROLE_WEIGHTS
                : prim.GetRelationship(kSpace) ? OVRIG_ROLE_SOLVER
                                               : OVRIG_ROLE_OTHER;
            info.space = InternPath(FirstTarget(prim, kSpace));
            row->otherSpace = InternPath(FirstTarget(prim, kTransformSpace));
        };
        uint32_t sequence = 0;
        for (const UsdPrim &prim : UsdPrimRange(rootPrim)) {
            const SdfPath path = prim.GetPath();
            const auto [it, fresh] = rig.moverRows.try_emplace(path);
            if (fresh) {
                read(prim, &it->second);
            }
            if (!it->second.part) {
                continue;
            }
            ovrig_mover_info_t info = it->second.info;
            info.order = sequence++;
            const auto found = compiled.find(path);
            if (info.role == OVRIG_ROLE_JOINT) {
                info.space = OVRIG_INVALID_PATH_ID;
            } else if (info.role != OVRIG_ROLE_CONTROL &&
                       found != compiled.end()) {
                info.role = found->second.second ? OVRIG_ROLE_CONSTRAINT
                                                 : OVRIG_ROLE_MOVER;
                info.order = uint32_t(std::max(found->second.first, 0));
                info.space = info.space ? info.space : it->second.otherSpace;
            } else if (info.role != OVRIG_ROLE_CONTROL &&
                       info.role != OVRIG_ROLE_SOLVER) {
                info.space = OVRIG_INVALID_PATH_ID;
            }
            rig.movers.push_back(info);
        }
        rig.moversBuilt = true;
    }

    // The root layer's sublayer tree, strongest first, muted layers
    // included: a muted layer is read on its own so its children show what
    // unmuting brings back.
    void RefreshLayers()
    {
        layerTree.clear();
        const SdfLayerRefPtr root = stage->GetRootLayer();
        std::set<std::string> branch{root->GetIdentifier()};
        AddLayer(root->GetIdentifier(), root, UINT32_MAX, 0, false, false,
                 &branch);
        for (LayerEntry &entry : layerTree) {
            entry.info.identifier = View(entry.identifier);
            entry.info.name = View(entry.name);
        }
    }

    void AddLayer(const std::string &identifier, const SdfLayerRefPtr &layer,
                  uint32_t parent, uint32_t depth, bool muted, bool hidden,
                  std::set<std::string> *branch)
    {
        LayerEntry entry;
        entry.identifier = identifier;
        entry.name = TfGetBaseName(identifier);
        if (entry.name.empty()) {
            entry.name = identifier;
        }
        entry.layer = layer;
        entry.info.parent = parent;
        entry.info.depth = depth;
        entry.info.muted = muted;
        entry.info.hidden = hidden;
        entry.info.missing = !layer;
        entry.info.dirty = layer && layer->IsDirty();
        entry.info.edit_target =
            layer && !muted && !hidden &&
            SdfLayerHandle(layer) == stage->GetEditTarget().GetLayer();
        const uint32_t index = uint32_t(layerTree.size());
        layerTree.push_back(std::move(entry));
        if (!layer) {
            return;
        }
        for (const std::string &sub : layer->GetSubLayerPaths()) {
            const std::string child =
                SdfComputeAssetPathRelativeToLayer(layer, sub);
            if (!branch->insert(child).second) {
                continue;
            }
            AddLayer(child, SdfLayer::FindOrOpen(child), index, depth + 1,
                     stage->IsLayerMuted(child), hidden || muted, branch);
            branch->erase(child);
        }
    }

    const LayerEntry *LayerAt(uint32_t index)
    {
        if (layerTree.empty()) {
            RefreshLayers();
        }
        return index < layerTree.size() ? &layerTree[index] : nullptr;
    }

    // The tree entry a composed layer is, or UINT32_MAX: the session layer
    // and anything reached by a reference or payload are outside the tree.
    uint32_t TreeIndex(const SdfLayerHandle &layer) const
    {
        for (uint32_t i = 0; i < layerTree.size(); ++i) {
            const LayerEntry &entry = layerTree[i];
            if (entry.layer && !entry.info.muted && !entry.info.hidden &&
                SdfLayerHandle(entry.layer) == layer) {
                return i;
            }
        }
        return UINT32_MAX;
    }

    // Every opinion the prim's spec stack holds, strongest layer first.
    void ReadOpinions(const UsdPrim &prim)
    {
        RefreshLayers();
        opinions.clear();
        std::set<std::pair<int, std::string>> claimed;
        for (const SdfPrimSpecHandle &spec : prim.GetPrimStack()) {
            const SdfLayerHandle layer = spec->GetLayer();
            std::string layerName =
                layer == SdfLayerHandle(stage->GetSessionLayer())
                    ? std::string("session")
                    : TfGetBaseName(layer->GetIdentifier());
            if (layerName.empty()) {
                layerName = layer->GetIdentifier();
            }
            const uint32_t index = TreeIndex(layer);
            auto push = [&](ovrig_opinion_kind_t kind, const std::string &key,
                            const OpinionValue &value, size_t samples,
                            bool overrides) {
                Opinion opinion;
                opinion.layerName = layerName;
                opinion.key = key;
                opinion.value = OneLine(value.text);
                opinion.raw.layer = index;
                opinion.raw.kind = kind;
                opinion.raw.samples = uint32_t(samples);
                const std::pair<int, std::string> slot{int(kind), key};
                opinion.raw.winning = overrides
                                          ? claimed.insert(slot).second
                                          : claimed.find(slot) == claimed.end();
                opinions.push_back(std::move(opinion));
            };

            std::vector<TfToken> keys = spec->ListInfoKeys();
            // Some OpenUSD builds leave the specifier, a required field, out
            // of the info keys and out of GetInfo; every prim spec has one,
            // so list it and read it with GetSpecifier.
            if (std::find(keys.begin(), keys.end(), SdfFieldKeys->Specifier) ==
                keys.end()) {
                keys.push_back(SdfFieldKeys->Specifier);
            }
            std::sort(keys.begin(), keys.end(),
                      [](const TfToken &a, const TfToken &b) {
                          return a.GetString() < b.GetString();
                      });
            for (const TfToken &key : keys) {
                const VtValue value = key == SdfFieldKeys->Specifier
                                          ? VtValue(spec->GetSpecifier())
                                          : spec->GetInfo(key);
                const OpinionValue described = Describe(value);
                // An over says nothing about what the prim is, and a list
                // op that is not explicit adds to the weaker opinions.
                const bool over =
                    key == SdfFieldKeys->Specifier &&
                    value.IsHolding<SdfSpecifier>() &&
                    value.UncheckedGet<SdfSpecifier>() == SdfSpecifierOver;
                if (over) {
                    push(OVRIG_OPINION_METADATA, key.GetString(), described, 0,
                         false);
                    opinions.back().raw.winning = false;
                    continue;
                }
                push(OVRIG_OPINION_METADATA, key.GetString(), described, 0,
                     !described.additive);
            }

            for (const SdfPropertySpecHandle &prop : spec->GetProperties()) {
                const std::string name = prop->GetName();
                if (prop->HasInfo(SdfFieldKeys->ConnectionPaths)) {
                    push(OVRIG_OPINION_CONNECTION, name,
                         Describe(prop->GetInfo(SdfFieldKeys->ConnectionPaths)),
                         0, true);
                }
                if (prop->HasInfo(SdfFieldKeys->TargetPaths)) {
                    push(OVRIG_OPINION_RELATIONSHIP, name,
                         Describe(prop->GetInfo(SdfFieldKeys->TargetPaths)), 0,
                         true);
                }
                if (prop->GetSpecType() != SdfSpecTypeAttribute) {
                    continue;
                }
                const bool hasDefault = prop->HasDefaultValue();
                const size_t samples =
                    layer->GetNumTimeSamplesForPath(prop->GetPath());
                if (!hasDefault && !samples) {
                    continue;
                }
                push(OVRIG_OPINION_ATTRIBUTE, name,
                     hasDefault ? Describe(prop->GetDefaultValue())
                                : OpinionValue{},
                     samples, true);
            }
        }
        for (Opinion &opinion : opinions) {
            opinion.raw.layer_name = View(opinion.layerName);
            opinion.raw.key = View(opinion.key);
            opinion.raw.value = View(opinion.value);
        }
    }

    // Hands the rigs `set` as their interactive overrides, and with it what
    // the previewed curves read at `at`. Rigs that are being compiled get it
    // when they are done; what stands is said at once, for the strokes that
    // begin meanwhile.
    ovrig_status_t
    ApplyOverrides(const std::map<SdfPath, std::vector<double>> &set, double at)
    {
        // Check every value before handing any rig a new set.
        std::vector<std::vector<rigExec::RigExecValueOverride>> lists(
            rigs.size());
        for (const auto &entry : set) {
            const UsdAttribute attr = stage->GetAttributeAtPath(entry.first);
            // A placed weight has no scale avars: a gizmo's preview of them
            // is of nothing.
            if (!attr || !attr.IsDefined()) {
                const UsdPrim prim =
                    stage->GetPrimAtPath(entry.first.GetPrimPath());
                if (prim && ovrig::IsWeight(prim)) {
                    continue;
                }
            }
            VtValue value;
            if (!attr || !ToValue(attr.GetTypeName(), entry.second.data(),
                                  uint32_t(entry.second.size()), &value)) {
                return Fail(
                    OVRIG_INVALID_ARGUMENT,
                    "ovrig_scene_set_overrides: " + entry.first.GetString() +
                        " is not a numeric attribute of that size");
            }
            if (IsIdleWeight(*this, entry.first)) {
                continue;
            }
            for (size_t r = 0; r < rigs.size(); ++r) {
                if (entry.first.GetPrimPath().HasPrefix(rigs[r].path)) {
                    rigExec::RigExecValueOverride item;
                    item.prim = entry.first.GetPrimPath();
                    item.attribute = entry.first.GetNameToken();
                    item.value = value;
                    lists[r].push_back(std::move(item));
                }
            }
        }
        // An overridden avar shows the override: its layers' movers are
        // held at no weight for as long.
        for (const auto &entry : set) {
            if (!Layered(entry.first)) {
                continue;
            }
            const UsdAttribute attr = stage->GetAttributeAtPath(entry.first);
            for (const SdfPath &weight : ovrig::LayerMoverWeights(attr)) {
                if (set.count(weight)) {
                    continue;
                }
                for (size_t r = 0; r < rigs.size(); ++r) {
                    if (weight.HasPrefix(rigs[r].path)) {
                        rigExec::RigExecValueOverride item;
                        item.prim = weight.GetPrimPath();
                        item.attribute = weight.GetNameToken();
                        item.value = VtValue(0.0f);
                        lists[r].push_back(std::move(item));
                    }
                }
            }
        }
        // A combination is held on where the shapes it is of are off: what
        // works its weight out from theirs would start from the override.
        static const TfToken kOn("inputs:enabled");
        Driven();
        for (const auto &entry : set) {
            const auto of = combining.find(entry.first);
            if (of == combining.end()) {
                continue;
            }
            for (const SdfPath &mover : of->second) {
                if (set.count(mover.AppendProperty(kOn))) {
                    continue;
                }
                for (size_t r = 0; r < rigs.size(); ++r) {
                    if (mover.HasPrefix(rigs[r].path)) {
                        rigExec::RigExecValueOverride item;
                        item.prim = mover;
                        item.attribute = kOn;
                        item.value = VtValue(false);
                        lists[r].push_back(std::move(item));
                    }
                }
            }
        }
        // A previewed curve stands in for its attribute's own animation,
        // so the layers over it stay as they are.
        for (const auto &entry : curvePreviews) {
            if (set.count(entry.first)) {
                continue;
            }
            const UsdAttribute attr = stage->GetAttributeAtPath(entry.first);
            const double number = ovrig::CurveValue(entry.second, at);
            VtValue value;
            if (!attr || std::isnan(number) ||
                !ToValue(attr.GetTypeName(), &number, 1, &value)) {
                continue;
            }
            for (size_t r = 0; r < rigs.size(); ++r) {
                if (entry.first.GetPrimPath().HasPrefix(rigs[r].path)) {
                    rigExec::RigExecValueOverride item;
                    item.prim = entry.first.GetPrimPath();
                    item.attribute = entry.first.GetNameToken();
                    item.value = value;
                    lists[r].push_back(std::move(item));
                }
            }
        }
        bool held = false;
        for (size_t r = 0; r < rigs.size(); ++r) {
            rigs[r].standing.clear();
            for (const rigExec::RigExecValueOverride &item : lists[r]) {
                rigs[r].standing.emplace_back(
                    item.prim.AppendProperty(item.attribute), item.value);
            }
            if (compile) {
                continue;
            }
            if (lists[r].empty()) {
                rigs[r].evaluator->ClearInteractiveOverrides();
            } else {
                held = true;
                rigs[r].evaluator->SetInteractiveOverrides(std::move(lists[r]));
            }
        }
        if (compile) {
            dirty = true;
            return OVRIG_OK;
        }
        applied = set;
        // A value no rig reads, a light's say, moves no pose: the rigs are
        // not evaluated for each sample of a drag on one.
        dirty = dirty || held || rigsHeld;
        rigsHeld = held;
        return OVRIG_OK;
    }

    // An avar's value at the displayed time, its override first.
    // Property paths some mover writes through rigExec:moves, read again
    // after structural changes. A pose channel a mover recomputes is not one
    // an animator poses, so zeroing leaves it alone. An animation layer's
    // movers are how the animator's own keys reach an avar, so they do not
    // count.
    const std::set<SdfPath> &Driven()
    {
        if (drivenStale) {
            driven.clear();
            layered.clear();
            combining.clear();
            for (const auto &[path, row] : index.Rows(stage)) {
                for (const SdfPath &target : row.moves) {
                    if (target.IsPropertyPath()) {
                        (row.layer ? layered : driven).insert(target);
                        if (!row.layer && index.BelowShapes(target)) {
                            combining[target].push_back(path);
                        }
                    }
                }
            }
            drivenStale = false;
        }
        return driven;
    }

    // Whether an animation layer animates the avar, so that its value is
    // the stack's mix. Read with Driven's set: most avars are not.
    bool Layered(const SdfPath &avar)
    {
        Driven();
        return layered.count(avar) != 0;
    }

    // The attribute a property reads through its one connection, or empty.
    static SdfPath OneSource(const UsdPrim &prim, const char *name)
    {
        SdfPathVector sources;
        if (const UsdAttribute attr = prim.GetAttribute(TfToken(name))) {
            attr.GetConnections(&sources);
        }
        return sources.size() == 1 ? sources.front() : SdfPath();
    }

    static SdfPath OneTargetOf(const UsdPrim &prim, const char *name)
    {
        const SdfPathVector targets = Targets(prim, name);
        return targets.size() == 1 ? targets.front() : SdfPath();
    }

    static SdfPath RigRootAbove(UsdPrim prim)
    {
        for (; prim && !prim.IsPseudoRoot(); prim = prim.GetParent()) {
            if (prim.GetTypeName() == rigExec::SchemaType::RigExecRoot) {
                return prim.GetPath();
            }
        }
        return SdfPath();
    }

    // The avar a proxy avar stands for: a control's avar whose one
    // connection leads, through more control avars with one each, to the
    // avar that holds the animation, the one the evaluator reads. Empty
    // when `path` is no control's avar, is not connected, has several
    // connections, or the chain loops or leaves the controls' avars (an
    // operator's output, a joint's avar: the rig's own wiring).
    SdfPath ProxySource(const SdfPath &path) const
    {
        const auto avar = [](const UsdAttribute &attr) {
            return attr &&
                   TfStringStartsWith(attr.GetName().GetString(), "avars:") &&
                   attr.GetPrim().GetTypeName() ==
                       rigExec::SchemaType::RigExecControl;
        };
        UsdAttribute source = stage->GetAttributeAtPath(path);
        if (!avar(source)) {
            return SdfPath();
        }
        std::set<SdfPath> visited;
        while (source.HasAuthoredConnections()) {
            SdfPathVector connections;
            source.GetConnections(&connections);
            if (connections.size() != 1 ||
                !visited.insert(source.GetPath()).second) {
                return SdfPath();
            }
            source = stage->GetAttributeAtPath(connections.front());
            if (!avar(source)) {
                return SdfPath();
            }
        }
        return visited.empty() ? SdfPath() : source.GetPath();
    }

    // Where an edit or a read of an avar belongs: a proxy's source, else
    // the avar itself.
    SdfPath Authoritative(const SdfPath &path) const
    {
        const SdfPath source = ProxySource(path);
        return source.IsEmpty() ? path : source;
    }

    // An attribute a switch may write: it exists (a proxy stands for its
    // source), reads no connection and no mover writes it. Its id, or 0.
    ovrig_path_id_t WritableChannel(const SdfPath &proxy,
                                    const std::set<SdfPath> &written)
    {
        const SdfPath path = Authoritative(proxy);
        if (path.IsEmpty() || written.count(path)) {
            return OVRIG_INVALID_PATH_ID;
        }
        const UsdAttribute attr = stage->GetAttributeAtPath(path);
        if (!attr || attr.HasAuthoredConnections()) {
            return OVRIG_INVALID_PATH_ID;
        }
        return InternPath(path);
    }

    // Every switchable limb, one per IK/FK match constraint, with the
    // channels a switch may write settled once per stage change.
    const std::vector<ovrig_limb_t> &Limbs()
    {
        if (!limbsStale) {
            return limbs;
        }
        static const char *const kChannels[] = {"avars:tx", "avars:ty",
                                                "avars:tz", "avars:rx",
                                                "avars:ry", "avars:rz"};
        limbs.clear();
        const std::set<SdfPath> &written = Driven();
        for (const UsdPrim &prim : stage->Traverse()) {
            if (prim.GetTypeName() !=
                rigExec::SchemaType::RigExecIkFkMatchConstraint) {
                continue;
            }
            const SdfPath control = OneSource(prim, "inputs:switch");
            const SdfPath ik = OneTargetOf(prim, "rigExec:ikControl");
            const SdfPath pole = OneTargetOf(prim, "rigExec:poleControl");
            const SdfPath effector = OneTargetOf(prim, "rigExec:effector");
            const SdfPathVector fk = Targets(prim, "rigExec:fkControls");
            const SdfPathVector joints = Targets(prim, "rigExec:limbJoints");
            if (control.IsEmpty() || ik.IsEmpty() || pole.IsEmpty() ||
                effector.IsEmpty() || fk.size() != 3 || joints.size() != 3) {
                continue;
            }
            ovrig_limb_t limb{};
            limb.match = InternPath(prim.GetPath());
            limb.rig_root = InternPath(RigRootAbove(prim));
            limb.switch_control = InternPath(control.GetPrimPath());
            limb.switch_attribute = InternPath(Authoritative(control));
            limb.ik_value = 1.0;
            std::vector<double> ikValue;
            VtValue value;
            if (const UsdAttribute attr =
                    prim.GetAttribute(TfToken("rigExec:ikValue"))) {
                if (attr.Get(&value, UsdTimeCode::Default()) &&
                    FromValue(value, &ikValue) && ikValue.size() == 1) {
                    limb.ik_value = ikValue.front();
                }
            }
            for (int i = 0; i < 3; ++i) {
                limb.joints[i] = InternPath(joints[i]);
                limb.fk_controls[i] = InternPath(fk[i]);
            }
            limb.ik_control = InternPath(ik);
            limb.effector = InternPath(effector);
            limb.pole = InternPath(pole);
            auto channel = [&](const SdfPath &owner, int i) {
                return WritableChannel(
                    owner.AppendProperty(TfToken(kChannels[i])), written);
            };
            for (int i = 0; i < 6; ++i) {
                limb.ik_channels[i] = channel(ik, i);
            }
            for (int i = 0; i < 3; ++i) {
                limb.ik_channels[6 + i] = channel(pole, i);
            }
            for (int c = 0; c < 3; ++c) {
                for (int i = 0; i < 6; ++i) {
                    limb.fk_channels[c * 6 + i] = channel(fk[c], i);
                }
            }
            const ovrig_path_id_t upper =
                WritableChannel(OneSource(prim, "inputs:upperScale"), written);
            const ovrig_path_id_t lower =
                WritableChannel(OneSource(prim, "inputs:lowerScale"), written);
            limb.ik_channels[9] = limb.fk_channels[18] = upper;
            limb.ik_channels[10] = limb.fk_channels[19] = lower;
            limb.pin = WritableChannel(OneSource(prim, "inputs:pin"), written);
            limb.twist =
                WritableChannel(OneSource(prim, "inputs:twist"), written);
            limbs.push_back(limb);
        }
        limbsStale = false;
        return limbs;
    }

    // Every space switch, one record per attribute selecting its space,
    // with the control's channels a match may write settled once per stage
    // change. Labels are viewed only once every record is in place, since
    // growing the vector moves the strings.
    const std::vector<SpaceSwitch> &SpaceSwitches()
    {
        if (!spaceSwitchesStale) {
            return spaceSwitches;
        }
        static const char *const kChannels[] = {"avars:tx", "avars:ty",
                                                "avars:tz", "avars:rx",
                                                "avars:ry", "avars:rz"};
        spaceSwitches.clear();
        const std::set<SdfPath> &written = Driven();
        for (const UsdPrim &prim : stage->Traverse()) {
            if (prim.GetTypeName() != rigExec::SchemaType::RigExecSpaceSwitch) {
                continue;
            }
            const SdfPathVector actives =
                Targets(prim, "rigExec:activeSpaceAttribute");
            const SdfPathVector targets = Targets(prim, "rigExec:target");
            if (actives.empty() || targets.empty()) {
                continue;
            }
            const SdfPath control = targets.front();
            const SdfPathVector sources = Targets(prim, "rigExec:sources");
            std::vector<std::string> labels;
            for (const TfToken &label :
                 Uniform<VtTokenArray>(prim, "rigExec:spaceLabels", {})) {
                labels.push_back(label.GetString());
            }
            if (labels.size() != sources.size() && !sources.empty()) {
                labels.clear();
                for (const SdfPath &source : sources) {
                    labels.push_back(source.GetName());
                }
            }
            for (const SdfPath &active : actives) {
                SpaceSwitch entry;
                entry.raw.prim = InternPath(prim.GetPath());
                entry.raw.rig_root = InternPath(RigRootAbove(prim));
                entry.raw.control = InternPath(control);
                entry.raw.active = InternPath(active);
                for (int i = 0; i < 6; ++i) {
                    entry.raw.channels[i] = WritableChannel(
                        control.AppendProperty(TfToken(kChannels[i])), written);
                }
                entry.labels = labels;
                spaceSwitches.push_back(std::move(entry));
            }
        }
        for (SpaceSwitch &entry : spaceSwitches) {
            entry.views.clear();
            for (const std::string &label : entry.labels) {
                entry.views.push_back(View(label));
            }
            entry.raw.labels = entry.views.data();
            entry.raw.label_count = uint32_t(entry.views.size());
        }
        spaceSwitchesStale = false;
        return spaceSwitches;
    }

    // A mover that writes a point-based prim's points, and that prim.
    struct Deformer {
        UsdPrim mover;
        SdfPath mesh;
    };

    // Where each compiled mover runs in its rig: a later one has the
    // higher ordinal.
    std::map<SdfPath, int> MoverOrdinals()
    {
        if (compile) {
            return compile->ordinals;
        }
        if (dirty) {
            Evaluate();
        }
        return CompiledOrdinals();
    }

    std::map<SdfPath, int> CompiledOrdinals() const
    {
        std::map<SdfPath, int> ordinals;
        for (const Rig &rig : rigs) {
            if (!rig.evaluator) {
                continue;
            }
            for (const rigExec::RigExecMoverRecord &record :
                 rig.evaluator->GetMoverOrder()) {
                ordinals[record.moverPath] = record.ordinal;
            }
        }
        return ordinals;
    }

    // Which programs the rigs are compiled into: another number once one is
    // compiled again.
    size_t CompiledRigs() const
    {
        if (compile) {
            return compile->programs;
        }
        size_t all = rigs.size() * 1099511628211u + size_t(compiles);
        for (const Rig &rig : rigs) {
            all =
                all * 1099511628211u +
                (rig.evaluator ? rig.evaluator->GetCompiledRigSignature() : 0);
            if (!rig.evaluator) {
                continue;
            }
            // Not in the signature: what the compile set aside.
            for (const auto &[path, reason] :
                 rig.evaluator->GetSkippedOperations()) {
                all = all * 1099511628211u + SdfPath::Hash{}(path);
                all = all * 1099511628211u + std::hash<std::string>{}(reason);
            }
        }
        return all;
    }

    const rigExec::RigExecShapeWiring &ShapeWiring(const SdfPath &rig,
                                                   const SdfPath &mesh)
    {
        if (shapeWiringEdits != wiringEdits || shapeWiringTurns != shapeTurns ||
            shapeWiring.mesh != mesh) {
            shapeWiring = rigExec::RigExecReadShapeWiring(stage, rig, mesh);
            shapeWiringEdits = wiringEdits;
            shapeWiringTurns = shapeTurns;
        }
        return shapeWiring;
    }

    // Every active mover whose rigExec:moves targets a points property,
    // grouped by the prim it writes, each group by mover name.
    std::vector<Deformer> FindDeformers()
    {
        std::vector<Deformer> found;
        for (const auto &[path, row] : index.Rows(stage)) {
            if (!row.traversed) {
                continue;
            }
            for (const SdfPath &target : row.moves) {
                if (target.IsPropertyPath() &&
                    target.GetNameToken() == UsdGeomTokens->points) {
                    found.push_back(Deformer{stage->GetPrimAtPath(path),
                                             target.GetPrimPath()});
                    break;
                }
            }
        }
        std::stable_sort(found.begin(), found.end(),
                         [](const Deformer &a, const Deformer &b) {
                             if (a.mesh != b.mesh) {
                                 return a.mesh < b.mesh;
                             }
                             if (a.mover.GetName() != b.mover.GetName()) {
                                 return a.mover.GetName().GetString() <
                                        b.mover.GetName().GetString();
                             }
                             return a.mover.GetPath() < b.mover.GetPath();
                         });
        return found;
    }

    // Active RigExecControls under a scope prim, or on the whole stage.
    // False when the scope id is unknown.
    bool ControlsUnder(ovrig_path_id_t scopeId, std::vector<UsdPrim> *out)
    {
        UsdPrim scope = stage->GetPseudoRoot();
        if (scopeId != OVRIG_INVALID_PATH_ID) {
            SdfPath path;
            if (!Path(scopeId, &path)) {
                return false;
            }
            scope = stage->GetPrimAtPath(path);
        }
        if (!scope || !scope.IsActive()) {
            return true;
        }
        const TfType controlType = TfType::FindByName("RigExecControl");
        for (const UsdPrim &prim : UsdPrimRange(scope)) {
            if (prim.IsA(controlType)) {
                out->push_back(prim);
            }
        }
        return true;
    }

    // True when the session layer holds a visibility value for the prim.
    // A cleared opinion can leave an empty spec behind; that is no opinion.
    bool SessionVisibility(const UsdPrim &prim) const
    {
        const SdfLayerHandle session = stage->GetSessionLayer();
        const SdfPath path =
            prim.GetPath().AppendProperty(UsdGeomTokens->visibility);
        const SdfAttributeSpecHandle spec = session->GetAttributeAtPath(path);
        return spec && (spec->HasDefaultValue() ||
                        session->GetNumTimeSamplesForPath(path) > 0);
    }

    // True for a control the rig itself authors invisible: showing the
    // controls leaves it hidden, so it does not count against them.
    bool RigHidden(const UsdPrim &prim) const
    {
        if (SessionVisibility(prim)) {
            return false;
        }
        TfToken visibility;
        const UsdAttribute attr = UsdGeomImageable(prim).GetVisibilityAttr();
        return attr && attr.Get(&visibility, UsdTimeCode(time)) &&
               visibility == UsdGeomTokens->invisible;
    }

    // Every RigExecPicker on the stage, by schema, in ui:order.
    void ReadPickers()
    {
        pickers.clear();
        pickersStale = false;
        const TfType pickerType = TfType::FindByName("RigExecPicker");
        std::vector<UsdPrim> found;
        UsdPrimRange range(stage->GetPseudoRoot());
        for (auto it = range.begin(); it != range.end(); ++it) {
            const UsdPrim prim = *it;
            if (prim.IsA(pickerType)) {
                found.push_back(prim);
                it.PruneChildren();
            } else if (IsRigGraph(prim)) {
                it.PruneChildren();
            }
        }
        SortByOrder(&found);
        for (const UsdPrim &prim : found) {
            pickers.push_back(ReadPicker(prim));
        }
        // Views last: moving a short string moves its characters.
        for (Picker &picker : pickers) {
            for (PickerButton &button : picker.buttons) {
                button.labelViews.clear();
                for (const std::string &label : button.labels) {
                    button.labelViews.push_back(View(label));
                }
            }
        }
    }

    Picker ReadPicker(const UsdPrim &prim)
    {
        const TfType panelType = TfType::FindByName("RigExecPickerPanel");
        const TfType buttonType = TfType::FindByName("RigExecPickerButton");
        const TfType controlType = TfType::FindByName("RigExecControl");
        const TfType jointType = TfType::FindByName("RigExecJoint");

        Picker picker;
        picker.info.prim = InternPath(prim.GetPath());
        picker.label = UniformText(prim, "ui:label");
        if (picker.label.empty()) {
            picker.label = prim.GetName().GetString();
        }

        // What a button may select: controls and joints of the named rig,
        // or of the whole stage when it names none. A rig that does not
        // resolve leaves nothing selectable.
        bool rigAuthored = false;
        const SdfPathVector rigTargets =
            Targets(prim, "rigExec:picker:rig", &rigAuthored);
        UsdPrim scope = stage->GetPseudoRoot();
        if (rigAuthored) {
            picker.info.rig = rigTargets.empty()
                                  ? OVRIG_INVALID_PATH_ID
                                  : InternPath(rigTargets.front());
            scope = rigTargets.empty()
                        ? UsdPrim()
                        : stage->GetPrimAtPath(rigTargets.front());
        }
        std::vector<SdfPath> selectable;
        if (scope && scope.IsActive()) {
            for (const UsdPrim &p : UsdPrimRange(scope)) {
                if (p.IsA(controlType) || p.IsA(jointType)) {
                    selectable.push_back(p.GetPath());
                }
            }
        }
        std::sort(selectable.begin(), selectable.end());
        auto isSelectable = [&selectable](const SdfPath &path) {
            return std::binary_search(selectable.begin(), selectable.end(),
                                      path);
        };

        std::vector<UsdPrim> panels;
        for (const UsdPrim &child : prim.GetChildren()) {
            if (child.IsA(panelType)) {
                panels.push_back(child);
            }
        }
        SortByOrder(&panels);
        for (uint32_t index = 0; index < panels.size(); ++index) {
            const UsdPrim &panelPrim = panels[index];
            PickerPanel panel;
            panel.record.prim = InternPath(panelPrim.GetPath());
            panel.label = UniformText(panelPrim, "ui:label");
            if (panel.label.empty()) {
                panel.label = panelPrim.GetName().GetString();
            }
            const GfVec2f size =
                Uniform<GfVec2f>(panelPrim, "ui:size", GfVec2f(400, 600));
            panel.record.size[0] = size[0];
            panel.record.size[1] = size[1];
            panel.record.background = Color(panelPrim, "ui:background",
                                            GfVec4f(0.16f, 0.16f, 0.16f, 1));
            picker.panels.push_back(std::move(panel));
            for (const UsdPrim &child : panelPrim.GetChildren()) {
                if (child.IsA(buttonType)) {
                    picker.buttons.push_back(
                        ReadButton(child, index, isSelectable));
                }
            }
        }
        picker.info.panel_count = uint32_t(picker.panels.size());
        picker.info.button_count = uint32_t(picker.buttons.size());
        return picker;
    }

    template <typename Selectable>
    PickerButton ReadButton(const UsdPrim &prim, uint32_t panel,
                            const Selectable &isSelectable)
    {
        PickerButton b;
        ovrig_picker_button_t &r = b.record;
        r.prim = InternPath(prim.GetPath());
        r.panel = panel;
        const GfVec2f position =
            Uniform<GfVec2f>(prim, "ui:position", GfVec2f(0));
        const GfVec2f size = Uniform<GfVec2f>(prim, "ui:size", GfVec2f(10));
        r.position[0] = position[0];
        r.position[1] = position[1];
        r.size[0] = size[0];
        r.size[1] = size[1];
        r.depth = Uniform<float>(prim, "ui:depth", 0.0f);
        r.rotation = Uniform<float>(prim, "ui:rotation", 0.0f);
        r.roundness = Uniform<float>(prim, "ui:roundness", 0.0f);
        r.slope_left = Uniform<float>(prim, "ui:slopeLeft", 0.0f);
        r.slope_right = Uniform<float>(prim, "ui:slopeRight", 0.0f);
        r.stroke_width = Uniform<float>(prim, "ui:strokeWidth", 1.0f);
        r.font_size = Uniform<float>(prim, "ui:fontSize", 8.0f);
        r.bold = Uniform<bool>(prim, "ui:bold", false);
        r.alternate = Uniform<bool>(prim, "ui:alternate", false);
        r.fill = Color(prim, "ui:fill", GfVec4f(0.5f, 0.5f, 0.5f, 1));
        r.stroke = Color(prim, "ui:stroke", GfVec4f(0, 0, 0, 0.8f));
        r.text_color = Color(prim, "ui:textColor", GfVec4f(0, 0, 0, 1));
        r.value_color = Color(prim, "ui:valueColor", GfVec4f(0, 0, 0, 1));

        b.shape = UniformText(prim, "ui:shape");
        if (b.shape.empty()) {
            b.shape = "rectangle";
        }
        b.direction = UniformText(prim, "ui:direction");
        if (b.direction.empty()) {
            b.direction = "top";
        }
        b.text = UniformText(prim, "ui:text");
        b.textAlign = UniformText(prim, "ui:textAlign");
        if (b.textAlign.empty()) {
            b.textAlign = "center";
        }
        b.command = UniformText(prim, "rigExec:picker:command");
        b.mode = UniformText(prim, "rigExec:picker:mode");
        b.polygon = Points(prim, "ui:polygon");
        b.bezier = Points(prim, "ui:bezier");

        bool controlsAuthored = false;
        const SdfPathVector controls =
            Targets(prim, "rigExec:picker:controls", &controlsAuthored);
        bool allSelectable = !controls.empty();
        for (const SdfPath &path : controls) {
            b.controls.push_back(InternPath(path));
            allSelectable = allSelectable && isSelectable(path);
        }
        const SdfPathVector attribute =
            Targets(prim, "rigExec:picker:attribute");
        for (const TfToken &label : Uniform<VtTokenArray>(
                 prim, "rigExec:picker:attributeLabels", {})) {
            b.labels.push_back(label.GetString());
        }
        const SdfPathVector dial = Targets(prim, "rigExec:picker:modeDial");
        const SdfPathVector mirror = Targets(prim, "rigExec:picker:mirror");
        r.mode_dial =
            dial.empty() ? OVRIG_INVALID_PATH_ID : InternPath(dial.front());
        r.mirror =
            mirror.empty() ? OVRIG_INVALID_PATH_ID : InternPath(mirror.front());

        if (!b.command.empty()) {
            r.kind = OVRIG_PICKER_COMMAND;
            r.live = true;
        } else if (!attribute.empty()) {
            r.kind = OVRIG_PICKER_SWITCH;
            r.attribute = InternPath(attribute.front());
            r.live = isSelectable(attribute.front().GetPrimPath());
        } else if (controlsAuthored) {
            r.kind = OVRIG_PICKER_SELECT;
            r.live = allSelectable;
        } else {
            r.kind = OVRIG_PICKER_DECORATION;
            r.live = true;
        }
        return b;
    }

    double Avar(const UsdPrim &prim, const char *name, double fallback)
    {
        const TfToken token(name);
        const SdfPath path = prim.GetPath().AppendProperty(token);
        const auto it = applied.find(path);
        if (it != applied.end() && it->second.size() == 1) {
            return it->second[0];
        }
        double value = fallback;
        if (UsdAttribute attr = prim.GetAttribute(token)) {
            attr.Get(&value, UsdTimeCode(time));
            if (Layered(path)) {
                ovrig::LayeredValue(attr, time, value, &value);
            }
        }
        return value;
    }
};

struct ovrig_edit {
    ovrig_scene *scene = nullptr;
    std::string label;
    std::vector<PendingOp> ops;
    // The labels of a run of strokes, of which the last so many are undone.
    std::vector<std::string> run;
    size_t undone = 0;
};

namespace {

ovrig_status_t ApplyValue(ovrig_scene &scene, const PendingOp &op,
                          const SdfLayerHandle &layer, const SdfPath &spec,
                          Change *out);

// A key on an avar that an animation layer takes: on the layer's mover for
// the avar, which is made first if the layer has none.
ovrig_status_t
ApplyLayerKey(ovrig_scene &scene, const PendingOp &op,
              const ovrig::LayerKey &key, const SdfLayerHandle &layer,
              Change *out)
{
    if (scene.RefusesCurves(layer)) {
        return NoCurveInLive(op.path);
    }
    const UsdEditTarget target = scene.stage->GetEditTarget();
    const SdfPath valuePath =
        key.moverPath.AppendProperty(TfToken("inputs:value"));
    if (key.mover) {
        PendingOp own;
        own.kind = PendingOp::Doubles;
        own.path = valuePath;
        own.time = op.time;
        own.values = {key.keys.back().second};
        if (!key.off) {
            return ApplyValue(scene, own, layer,
                              target.MapToSpecPath(valuePath), out);
        }
        // A mover that was turned off is turned on with its key, the two
        // as one change of its spec.
        const SdfPath primPath = target.MapToSpecPath(key.moverPath);
        const PrimSnapshot before = PrimSnapshot::Take(layer, primPath);
        Change keyed;
        ovrig_status_t status = OVRIG_OK;
        if (!ovrig::EnableLayerMover(key, op.time)) {
            status = Fail(OVRIG_INVALID_ARGUMENT,
                          "edit: " + key.moverPath.GetString() +
                              " is turned off where this layer cannot "
                              "turn it on");
        } else {
            status = ApplyValue(scene, own, layer,
                                target.MapToSpecPath(valuePath), &keyed);
        }
        if (status != OVRIG_OK) {
            before.Restore(layer, primPath);
            return status;
        }
        out->prim = true;
        out->layer = layer;
        out->primPath = primPath;
        out->primBefore = before;
        out->primAfter = PrimSnapshot::Take(layer, primPath);
        return OVRIG_OK;
    }
    out->prim = true;
    out->layer = layer;
    out->primPath = target.MapToSpecPath(key.moverPath);
    out->primBefore = PrimSnapshot::Take(layer, out->primPath);
    if (!ovrig::CreateLayerMover(scene.stage, key, op.path)) {
        return Fail(OVRIG_ERROR,
                    "edit: could not make " + key.moverPath.GetString());
    }
    const UsdAttribute value = scene.stage->GetAttributeAtPath(valuePath);
    TsSpline spline = ovrig::CurveSpline(value);
    for (const auto &entry : key.keys) {
        ovrig::AuthorKey(&spline, entry.first, entry.second);
    }
    if (!ovrig::WriteCurve(value, false, spline)) {
        return Fail(OVRIG_ERROR,
                    "edit: could not key " + valuePath.GetString());
    }
    out->primAfter = PrimSnapshot::Take(layer, out->primPath);
    return OVRIG_OK;
}

// A stack edit. The change is the stack's own spec, layers and all.
ovrig_status_t
ApplyAnimLayer(ovrig_scene &scene, const PendingOp &op,
               const SdfLayerHandle &layer, Change *out)
{
    const UsdPrim prim = scene.stage->GetPrimAtPath(op.path);
    ovrig::AnimLayerStack stack;
    if (!prim || !ovrig::ReadAnimLayerStack(prim, &stack)) {
        return Fail(OVRIG_NOT_FOUND,
                    "edit: " + op.path.GetString() + " is not in a rig");
    }
    out->prim = true;
    out->layer = layer;
    out->primPath = scene.stage->GetEditTarget().MapToSpecPath(
        ovrig::AnimLayerScopePath(stack.rig));
    out->primBefore = PrimSnapshot::Take(layer, out->primPath);
    std::string why;
    bool done = false;
    switch (ovrig_anim_layer_op_t(op.index)) {
    case OVRIG_ANIM_LAYER_ADD:
        done = ovrig::AddAnimLayer(prim, op.text, &why);
        break;
    case OVRIG_ANIM_LAYER_REMOVE:
        done = ovrig::RemoveAnimLayer(prim, &why);
        break;
    case OVRIG_ANIM_LAYER_RAISE:
    case OVRIG_ANIM_LAYER_LOWER:
        done = ovrig::MoveAnimLayer(prim, op.index == OVRIG_ANIM_LAYER_RAISE,
                                    &why);
        break;
    case OVRIG_ANIM_LAYER_ACTIVATE:
        done = ovrig::ActivateAnimLayer(prim, &why);
        break;
    case OVRIG_ANIM_LAYER_BLEND:
        done = ovrig::SetAnimLayerBlend(prim, op.text == "replace", &why);
        break;
    case OVRIG_ANIM_LAYER_RENAME:
        done = ovrig::RenameAnimLayer(prim, op.text, &why);
        break;
    case OVRIG_ANIM_LAYER_COLOR:
        done = ovrig::SetAnimLayerColor(prim, op.text, &why);
        break;
    case OVRIG_ANIM_LAYER_DUPLICATE:
        done = ovrig::DuplicateAnimLayer(prim, &why);
        break;
    case OVRIG_ANIM_LAYER_MERGE_DOWN:
        done = ovrig::MergeAnimLayerDown(prim, &why);
        break;
    }
    if (!done) {
        return Fail(OVRIG_INVALID_ARGUMENT, "edit: animation layers: " + why);
    }
    out->primAfter = PrimSnapshot::Take(layer, out->primPath);
    return OVRIG_OK;
}

// Runs an edit of usdRig's. It leaves the stage as it was when it throws,
// and what() is the reason.
template <class Edit>
ovrig_status_t
Author(const SdfLayerHandle &layer, const Edit &edit)
{
    try {
        edit();
    } catch (const std::exception &error) {
        if (ovrig::IsLiveLayer(layer)) {
            throw; // the session's own refusal
        }
        return Fail(OVRIG_INVALID_ARGUMENT,
                    std::string("edit: ") + error.what());
    }
    return OVRIG_OK;
}

// The values the edit target's layer has for a prim's properties.
std::vector<Change::Field>
ReadFields(const SdfLayerHandle &layer, const SdfPathVector &properties)
{
    std::vector<Change::Field> fields;
    for (const SdfPath &path : properties) {
        for (const TfToken &name :
             {SdfFieldKeys->Default, SdfFieldKeys->TimeSamples,
              SdfFieldKeys->Spline}) {
            const FieldOpinion at{layer, path, name};
            fields.push_back({at, at.Read(), {}});
        }
    }
    return fields;
}

// Keeps those an edit since changed, as the change it was.
void
KeepFields(std::vector<Change::Field> fields, Change *out)
{
    for (Change::Field &field : fields) {
        field.after = field.at.Read();
        if (field.after != field.before) {
            out->fields.push_back(std::move(field));
        }
    }
}

// Runs an edit of some prims' values, which their fields undo. Those it gives
// the layer its first word on are undone with their specs.
template <class Edit>
ovrig_status_t
AuthorValues(const SdfLayerHandle &layer, const SdfPathVector &specs,
             Change *out, const Edit &edit)
{
    const auto properties = [&](const SdfPath &spec) {
        SdfPathVector paths;
        if (const SdfPrimSpecHandle prim = layer->GetPrimAtPath(spec)) {
            for (const SdfPropertySpecHandle &property :
                 prim->GetProperties()) {
                paths.push_back(property->GetPath());
            }
        }
        return paths;
    };
    struct Held {
        SdfPathVector had;
        std::vector<Change::Field> fields;
        PrimSnapshot whole;
    };
    std::vector<Held> held;
    for (const SdfPath &spec : specs) {
        Held one;
        one.had = properties(spec);
        one.fields = ReadFields(layer, one.had);
        one.whole = PrimSnapshot::Take(layer, spec);
        held.push_back(std::move(one));
    }
    if (const ovrig_status_t s = Author(layer, edit)) {
        return s;
    }
    std::vector<Change> made;
    for (size_t i = 0; i < specs.size(); ++i) {
        Held &one = held[i];
        if (!one.had.empty() && one.had == properties(specs[i])) {
            KeepFields(std::move(one.fields), out);
            continue;
        }
        Change whole;
        whole.prim = true;
        whole.layer = layer;
        whole.primPath = specs[i];
        whole.primBefore = one.whole;
        whole.primAfter = PrimSnapshot::Take(layer, specs[i]);
        made.push_back(std::move(whole));
    }
    if (made.size() == 1 && specs.size() == 1) {
        *out = std::move(made.front());
    } else {
        out->specs = std::move(made);
    }
    return OVRIG_OK;
}

// The points a mover weights: how many, and the ball around them in the
// rig's asset space.
void
MoverPoints(ovrig_scene &scene, const Rig &rig, const UsdPrim &mover,
            rigExec::RigExecWeightEdit *edit)
{
    const UsdGeomPointBased mesh(scene.stage->GetPrimAtPath(
        ovrig::MoverWeightTarget(mover).GetPrimPath()));
    VtVec3fArray points;
    if (!mesh || !mesh.GetPointsAttr().Get(&points, UsdTimeCode(scene.time))) {
        return;
    }
    edit->pointCount = points.size();
    UsdGeomXformCache xforms{UsdTimeCode(scene.time)};
    const UsdPrim asset = scene.stage->GetPrimAtPath(rig.path.GetParentPath());
    const GfMatrix4d toAsset =
        xforms.GetLocalToWorldTransform(mesh.GetPrim()) *
        (asset ? xforms.GetLocalToWorldTransform(asset) : GfMatrix4d(1.0))
            .GetInverse();
    GfRange3d box;
    for (const GfVec3f &point : points) {
        box.UnionWith(toAsset.Transform(GfVec3d(point)));
    }
    if (!box.IsEmpty()) {
        edit->center = box.GetMidpoint();
        edit->radius = std::max(box.GetSize().GetLength() * 0.5, 1e-6);
    }
}

// Whether the rig evaluates, in the pose an edit is made in. An edit that
// does not go by the pose and is evaluated later takes what is known.
bool
Runs(ovrig_scene &scene, const Rig &rig, bool posed = false)
{
    if (scene.dirty &&
        (posed || !scene.evaluatesLater || scene.generation == 0)) {
        scene.Evaluate();
    }
    return bool(rig.frame);
}

// What a rig does without: movers that are not right.
std::set<SdfPath>
LeftOut(const Rig &rig)
{
    std::set<SdfPath> out;
    for (const auto &[path, reason] : rig.evaluator->GetSkippedOperations()) {
        out.insert(path);
    }
    return out;
}

// Why an edit is not kept: the rig does not evaluate with it, or does without
// a mover it had. Empty if it is.
std::string
Broken(const ovrig_scene &scene, const Rig &rig,
       const std::set<SdfPath> &before)
{
    if (!rig.frame) {
        return "edit: the rig does not evaluate with it:" + rig.problems;
    }
    for (const auto &[path, reason] : rig.evaluator->GetSkippedOperations()) {
        // One made here is let be until it is whole.
        if (!before.count(path) && !scene.neverRan.count(path)) {
            return "edit: the rig would do without " + path.GetName() +
                   " with it: " + reason;
        }
    }
    return std::string();
}

// The rig has to evaluate with what an edit authored, and with every mover it
// had, or the edit is not kept. `ran` is whether it did before, `compiles`
// whether it has to be compiled for it.
ovrig_status_t
StillEvaluates(ovrig_scene &scene, const SdfPath &rigPath, bool ran,
               bool compiles, Change *out)
{
    out->compiles = compiles;
    // As the last compile left them: nothing has evaluated the edit yet.
    std::set<SdfPath> before;
    if (const Rig *const rig = scene.RigOf(rigPath)) {
        before = LeftOut(*rig);
    }
    if (scene.evaluatesLater) {
        scene.compileDue = scene.compileDue || compiles;
        out->unproven = ran ? rigPath : SdfPath();
        out->leftOut = std::move(before);
        return OVRIG_OK;
    }
    scene.Evaluate();
    if (const Rig *const rig = ran ? scene.RigOf(rigPath) : nullptr) {
        const std::string why = Broken(scene, *rig, before);
        if (!why.empty()) {
            return Fail(OVRIG_INVALID_ARGUMENT, why);
        }
    }
    return OVRIG_OK;
}

ovrig_status_t ApplySceneOverrides(ovrig_scene &scene);

// Evaluates the rigs with the steps that left it for later, and takes back
// from the last on what they do not evaluate with.
void
Prove(ovrig_scene &scene)
{
    scene.evaluatesLater = false;
    const auto unproven = [&] {
        return !scene.undo.empty() && !scene.undo.back().unproven.empty();
    };
    if (!unproven()) {
        return;
    }
    if (scene.dirty) {
        scene.Evaluate();
    }
    std::string why;
    const auto broken = [&] {
        for (const Step &step : scene.undo) {
            for (const auto &[path, before] : step.unproven) {
                const Rig *const rig = scene.RigOf(path);
                why = rig ? Broken(scene, *rig, before) : std::string();
                if (!why.empty()) {
                    return true;
                }
            }
        }
        return false;
    };
    if (broken() && !scene.overrides.empty()) {
        // Not for what is only being tried.
        scene.overrides.clear();
        ApplySceneOverrides(scene);
        scene.Evaluate();
    }
    while (unproven() && broken()) {
        const ovrig::LayerLock lock(ovrig::LayerLock::Now{});
        ovrig::ClaimLive(scene.live);
        const Step step = std::move(scene.undo.back());
        scene.undo.pop_back();
        try {
            for (auto it = step.changes.rbegin(); it != step.changes.rend();
                 ++it) {
                it->Undo();
            }
        } catch (const std::exception &) {
        }
        ++scene.takenBack;
        scene.takenWhy = why;
        scene.Evaluate();
    }
    for (Step &step : scene.undo) {
        step.unproven.clear();
    }
}

// Has the rigs hold what is previewed, but for what edits took away.
void
HoldWhatIsThere(ovrig_scene &scene)
{
    for (auto it = scene.overrides.begin(); it != scene.overrides.end();) {
        it = scene.stage->GetAttributeAtPath(it->first)
                 ? std::next(it)
                 : scene.overrides.erase(it);
    }
    ApplySceneOverrides(scene);
}

// Takes the rigs back from the thread that compiled them, waiting for it if
// need be.
void
FinishCompile(ovrig_scene &scene)
{
    if (!scene.compile) {
        return;
    }
    scene.compile->thread.join();
    scene.compiled = std::move(scene.compile);
    ++scene.compiles;
    for (Rig &rig : scene.rigs) {
        rig.moversBuilt = false;
        // The pose before the compile: what it holds takes long to free.
        WorkMoveDestroyAsync(rig.frame);
    }
    scene.dirty = true;
    HoldWhatIsThere(scene);
    scene.Evaluate();
    Prove(scene);
}

// A weight composite edit. The change is of the values it writes for a value,
// on the node and on what goes with it, a wire's bind coordinates; and the
// rig's own spec otherwise: an add or a remove touches the mover, the combines
// and the Weights scope together.
ovrig_status_t
ApplyWeight(ovrig_scene &scene, const PendingOp &op,
            const SdfLayerHandle &layer, Change *out)
{
    const UsdPrim mover = scene.stage->GetPrimAtPath(op.path);
    Rig *rig = scene.RigOf(op.path);
    if (!mover || !rig) {
        return Fail(OVRIG_NOT_FOUND,
                    "edit: " + op.path.GetString() + " is not in a rig");
    }
    rigExec::RigExecWeightEdit edit;
    edit.op = rigExec::RigExecWeightOp(op.index);
    edit.text = op.text;
    edit.values = op.values;
    MoverPoints(scene, *rig, mover, &edit);
    const bool ran = Runs(scene, *rig);
    const SdfPath rigPath = rig->path;
    // From the mode on, an edit is of the node's own values, or of where the
    // mover has its points.
    const bool local = edit.op == rigExec::RigExecWeightOp::Bind ||
                       (op.index >= uint32_t(rigExec::RigExecWeightOp::Mode) &&
                        scene.stage->GetPrimAtPath(op.arcTarget));
    const auto apply = [&]() {
        rigExec::RigExecApplyWeightEdit(scene.stage, rigPath, op.path,
                                        op.arcTarget, edit);
    };
    // All it writes, on the node and on what goes with it.
    SdfPathVector specs;
    try {
        for (const SdfPath &path : rigExec::RigExecWeightEditPrims(
                 scene.stage, rigPath, op.path, op.arcTarget, edit)) {
            specs.push_back(scene.stage->GetEditTarget().MapToSpecPath(path));
        }
    } catch (const std::exception &error) {
        return Fail(OVRIG_INVALID_ARGUMENT,
                    std::string("edit: ") + error.what());
    }
    if (local) {
        if (const ovrig_status_t s = AuthorValues(layer, specs, out, apply)) {
            return s;
        }
    } else {
        std::vector<Change> whole;
        for (const SdfPath &spec : specs) {
            Change one;
            one.prim = true;
            one.layer = layer;
            one.primPath = spec;
            one.primBefore = PrimSnapshot::Take(layer, spec);
            whole.push_back(std::move(one));
        }
        if (const ovrig_status_t s = Author(layer, apply)) {
            return s;
        }
        for (Change &one : whole) {
            one.primAfter = PrimSnapshot::Take(layer, one.primPath);
        }
        out->specs = std::move(whole);
    }
    // Points new to a sparse weight, or places new to a wire, have the rig's
    // program built again, as taking them back has. What the rig takes up
    // without that waits for no thread.
    if (const ovrig_status_t s =
            StillEvaluates(scene, rigPath, ran, true, out)) {
        out->Undo();
        return s;
    }
    return OVRIG_OK;
}

// A skin mover's joint weights.
ovrig_status_t
ApplySkinWeights(ovrig_scene &scene, const PendingOp &op,
                 const SdfLayerHandle &layer, Change *out,
                 ovrig::SkinLanding *landing = nullptr)
{
    const UsdPrim mover = scene.stage->GetPrimAtPath(op.path);
    Rig *rig = scene.RigOf(op.path);
    if (!mover || !rig) {
        return Fail(OVRIG_NOT_FOUND,
                    "edit: " + op.path.GetString() + " is not in a rig");
    }
    rigExec::RigExecWeightEdit measure;
    MoverPoints(scene, *rig, mover, &measure);
    const bool ran = Runs(scene, *rig);
    const SdfPath rigPath = rig->path;
    if (const ovrig_status_t s = AuthorValues(
            layer, {scene.stage->GetEditTarget().MapToSpecPath(op.path)}, out,
            [&]() {
                if (op.skinRows.size) {
                    ovrig::SkinEdit edit;
                    edit.points = op.points;
                    edit.rows = op.skinRows;
                    edit.normalise = op.active;
                    edit.pointCount = measure.pointCount;
                    const ovrig::SkinLanding landed =
                        ovrig::ApplySkinRows(mover, edit);
                    if (landing) {
                        *landing = landed;
                    }
                    return;
                }
                rigExec::RigExecSkinEdit edit;
                edit.influence = int(op.index);
                edit.points.assign(op.points.begin(), op.points.end());
                edit.weights.assign(op.values.begin(), op.values.end());
                edit.normalize = op.active;
                edit.pointCount = measure.pointCount;
                rigExec::RigExecApplySkinEdit(scene.stage, op.path, edit);
            })) {
        return s;
    }
    if (const ovrig_status_t s =
            StillEvaluates(scene, rigPath, ran, false, out)) {
        out->Undo();
        return s;
    }
    return OVRIG_OK;
}

// The weights a stroke of `target` paints, one a point.
bool
PaintedWeights(const UsdPrim &mover, const UsdPrim &node,
               ovrig_sculpt_target_t target, uint32_t influence, size_t count,
               std::vector<float> *out)
{
    if (target == OVRIG_SCULPT_WEIGHTS) {
        return ovrig::StaticWeightValues(node, count, out) &&
               out->size() == count;
    }
    const std::optional<ovrig::SkinTable> read = ovrig::ReadSkinTable(mover);
    if (!read) {
        return false;
    }
    const ovrig::SkinTable &table = *read;
    const size_t size = size_t(table.elementSize);
    // With no table yet nothing has any weight.
    if (!table.indices.empty() && table.indices.size() != count * size) {
        return false;
    }
    out->assign(count, 0.0f);
    for (size_t i = 0; i < table.indices.size(); ++i) {
        if (table.indices.AsConst()[i] == int(influence)) {
            (*out)[i / size] += table.weights.AsConst()[i];
        }
    }
    return true;
}

// What a control's channel has in the pose shown.
bool
ChannelValue(const ovrig_scene &scene, const Rig &rig, const SdfPath &path,
             double *out)
{
    VtValue value;
    for (const auto &[held, number] : rig.standing) {
        if (held == path) {
            value = number;
        }
    }
    const UsdAttribute attr = scene.stage->GetAttributeAtPath(path);
    if (value.IsEmpty() &&
        (!attr || !attr.Get(&value, UsdTimeCode(scene.time)))) {
        return false;
    }
    value.Cast<double>();
    if (!value.IsHolding<double>()) {
        return false;
    }
    *out = value.UncheckedGet<double>();
    return true;
}

// The rig as it is with `held` over the stage instead of what it stands
// with, which it is left with again.
rigExec::RigExecSharedFrame
FrameWith(const ovrig_scene &scene, const Rig &rig,
          const std::vector<std::pair<SdfPath, VtValue>> &held)
{
    const auto put =
        [&](const std::vector<std::pair<SdfPath, VtValue>> &values) {
            std::vector<rigExec::RigExecValueOverride> list;
            for (const auto &[path, value] : values) {
                rigExec::RigExecValueOverride item;
                item.prim = path.GetPrimPath();
                item.attribute = path.GetNameToken();
                item.value = value;
                list.push_back(std::move(item));
            }
            if (list.empty()) {
                rig.evaluator->ClearInteractiveOverrides();
            } else {
                rig.evaluator->SetInteractiveOverrides(std::move(list));
            }
        };
    put(held);
    rigExec::RigExecSharedFrame frame = rigExec::RigExecShareFrame(
        rig.evaluator->Evaluate(UsdTimeCode(scene.time)));
    put(rig.standing);
    return frame;
}

// Whether nothing but shapes, their movers and what combines them reads what is
// below such a mover: a control or a constraint may read a shape's weight, and
// a pose can lie there. All of the stage is read for it once, and then what an
// edit changed.
bool
ShapesApart(ovrig_scene &scene)
{
    if (scene.shapeReadsDue.empty()) {
        return scene.shapesApart;
    }
    const auto &rows = scene.index.Rows(scene.stage);
    const auto theirs = [&](const SdfPath &path) {
        return scene.OfShape(path);
    };
    const auto moves = [&](const SdfPath &path) {
        const auto row = rows.find(path);
        return row != rows.end() &&
               (row->second.part & ovrig::StageIndex::BlendShapes);
    };
    std::set<SdfPath> &readers = scene.shapeReaders;
    SdfPathVector read;
    const auto look = [&](const UsdPrim &prim) {
        for (const UsdProperty &property : prim.GetAuthoredProperties()) {
            read.clear();
            if (const UsdRelationship rel = property.As<UsdRelationship>()) {
                rel.GetTargets(&read);
            } else if (const UsdAttribute attr = property.As<UsdAttribute>()) {
                attr.GetConnections(&read);
            }
            if (std::any_of(read.begin(), read.end(), theirs)) {
                readers.insert(prim.GetPath());
                return;
            }
        }
    };
    const auto walk = [&](const SdfPath &from) {
        auto known = readers.lower_bound(from);
        while (known != readers.end() && known->HasPrefix(from)) {
            known = readers.erase(known);
        }
        const UsdPrim root = scene.stage->GetPrimAtPath(from);
        if (!root) {
            return;
        }
        UsdPrimRange range(root);
        for (auto it = range.begin(); it != range.end(); ++it) {
            if (moves(it->GetPath()) || theirs(it->GetPath())) {
                it.PruneChildren();
            } else {
                look(*it);
            }
        }
    };
    // Something can have named what a new mover of shapes brings.
    SdfPathVector due = std::move(scene.shapeReadsDue);
    scene.shapeReadsDue.clear();
    if (std::any_of(due.begin(), due.end(), [&](const SdfPath &path) {
            auto row = rows.lower_bound(path);
            for (; row != rows.end() && row->first.HasPrefix(path); ++row) {
                if (row->second.part & ovrig::StageIndex::BlendShapes) {
                    return true;
                }
            }
            return false;
        })) {
        due = {SdfPath::AbsoluteRootPath()};
    }
    SdfPath::RemoveDescendentPaths(&due);
    for (const SdfPath &path : due) {
        // One of a mover can say whose its inputs are.
        const SdfPath of = path.IsPropertyPath() ? path.GetPrimPath() : path;
        const UsdPrim prim = scene.stage->GetPrimAtPath(of);
        const auto row = rows.find(of);
        if (!path.IsPropertyPath() ||
            (row != rows.end() &&
             (row->second.part & ovrig::StageIndex::Mover))) {
            walk(of);
        } else if (readers.erase(of), prim && !theirs(of)) {
            look(prim);
        }
    }
    const SdfPathVector &poses = scene.poses.Interpolators(scene.stage);
    return readers.empty() && std::none_of(poses.begin(), poses.end(), theirs);
}

// Whether a pose found with what `a` holds is found with what `b` does: with
// other shapes held, where no pose goes by them, too.
bool
SameWay(const ovrig_scene &scene, const rigExec::RigExecSculptPose &a,
        const rigExec::RigExecSculptPose &b)
{
    if (!scene.shapesApart) {
        return ovrig::SamePose(a, b);
    }
    const auto rest = [&](const rigExec::RigExecSculptPose &pose) {
        auto held = pose.overrides;
        held.erase(std::remove_if(held.begin(), held.end(),
                                  [&](const auto &one) {
                                      return scene.index.OfShapes(one.first);
                                  }),
                   held.end());
        return held;
    };
    return a.time == b.time && rest(a) == rest(b);
}

// What is held but for a pose's own controls, which `list` has.
template <class List, class Property>
rigExec::RigExecSculptPose
Around(const ovrig_scene &scene, const Rig &rig, const List &list,
       const Property &property)
{
    rigExec::RigExecSculptPose at{UsdTimeCode(scene.time), {}};
    for (const auto &held : rig.standing) {
        if (std::none_of(list.begin(), list.end(), [&](const auto &one) {
                return property(one) == held.first;
            })) {
            at.overrides.push_back(held);
        }
    }
    return at;
}

// The way to a pose, if it is still the one that was found.
ovrig_scene::PoseWay *
KnownWay(ovrig_scene &scene, const Rig &rig, const SdfPath &pose)
{
    if (scene.poseWaysStale) {
        scene.poseWays.clear();
        scene.poseWaysStale = false;
    }
    const auto known = scene.poseWays.find(pose);
    const auto property = [](const auto &one) { return one.first; };
    if (known == scene.poseWays.end() ||
        !SameWay(scene, known->second.at,
                 Around(scene, rig, known->second.to, property))) {
        return nullptr;
    }
    return &known->second;
}

// The controls' way to a pose, which is found once for a pose of the rest.
ovrig_status_t
FindPoseWay(ovrig_scene &scene, const SdfPath &pose,
            ovrig_scene::PoseWay **out)
{
    const Rig *const rig = scene.RigOf(pose);
    if (!rig) {
        return Fail(OVRIG_NOT_FOUND, pose.GetString() + " is not in a rig");
    }
    if (scene.compile) {
        return Fail(OVRIG_PENDING, "the rig is being compiled");
    }
    try {
        if (scene.dirty) {
            scene.Evaluate();
        }
        if (!KnownWay(scene, *rig, pose)) {
            ovrig_scene::PoseWay way;
            const rigExec::RigExecPoseGoal goal =
                rigExec::RigExecReadPoseGoal(scene.stage, pose);
            rigExec::RigExecSculptPose at =
                Around(scene, *rig, goal.values,
                       [](const auto &one) { return one.property; });
            std::vector<std::pair<SdfPath, double>> given;
            std::vector<double> from;
            for (const rigExec::RigExecControlValue &one :
                 rigExec::RigExecReadPoseGoal(scene.stage, pose, 0.0f)
                     .values) {
                from.push_back(one.value);
            }
            for (const rigExec::RigExecControlValue &one : goal.values) {
                given.emplace_back(one.property, one.value);
            }
            rigExec::RigExecPoseReach reach = rigExec::RigExecReachPose(
                *rig->evaluator, scene.stage, pose, given, at);
            way.from = std::move(from);
            way.to = std::move(reach.values);
            way.refused = goal.refused;
            way.weight = reach.weight;
            way.givenWeight = reach.givenWeight;
            way.at = std::move(at);
            scene.poseWays[pose] = std::move(way);
            scene.shapesApart = ShapesApart(scene);
        }
    } catch (const std::exception &error) {
        scene.poseWays.erase(pose);
        return Fail(OVRIG_UNAVAILABLE, error.what());
    }
    *out = &scene.poseWays[pose];
    return OVRIG_OK;
}

// The controls `amount` of the way.
std::vector<rigExec::RigExecControlValue>
Along(const ovrig_scene::PoseWay &way, double amount)
{
    std::vector<rigExec::RigExecControlValue> values;
    for (size_t i = 0; i < way.to.size(); ++i) {
        values.push_back(
            {way.to[i].first,
             way.from[i] + (way.to[i].second - way.from[i]) * amount});
    }
    return values;
}

// What a rig's shapes are sculpted on, in place of any other rig's.
const std::shared_ptr<ovrig::RigSession> &
SessionOf(ovrig_scene &scene, const SdfPath &rig)
{
    if (!scene.rigSession || scene.rigSession->Rig() != rig) {
        scene.rigSession = std::make_shared<ovrig::RigSession>(
            scene.stage, rig, scene.stageEdits, scene.copies);
    }
    return scene.rigSession;
}

// Goes on for some milliseconds with the copy a session is opened from, or at
// 0 to its end. A rig that changed too often to be copied is tried again once
// a hand is on a shape of it, and for that hand each time the stage has been
// still a while: compiling it takes seconds in which edits wait.
ovrig_copy_state_t
CopyRig(ovrig_scene &scene, const std::shared_ptr<ovrig::RigSession> &session,
        double milliseconds)
{
    using State = rigExec::RigExecRigCopier::State;
    using Clock = std::chrono::steady_clock;
    if (!session->TakesCopy()) {
        return OVRIG_COPY_MADE;
    }
    const auto rig =
        std::find_if(scene.rigs.begin(), scene.rigs.end(), [&](const Rig &one) {
            return one.path == session->Rig() && one.evaluator;
        });
    if (rig == scene.rigs.end()) {
        session->NoCopy();
        return OVRIG_COPY_REFUSED;
    }
    ovrig_scene::RigCopying &copying = scene.rigCopying;
    const bool awaited = session->Awaits();
    bool anew = copying.of.lock() != session;
    if (copying.last == State::Refused) {
        if (copying.edits != *scene.stageEdits) {
            copying.edits = *scene.stageEdits;
            copying.since = Clock::now();
        }
        anew |= awaited && (!copying.awaited ||
                            Clock::now() - copying.since > std::chrono::seconds(1));
    }
    copying.awaited = awaited;
    if (anew) {
        copying.copier.Reset();
        copying.of = session;
        copying.last = State::Working;
    } else if (copying.last == State::Refused && milliseconds > 0) {
        return OVRIG_COPY_REFUSED;
    }
    std::shared_ptr<rigExec::RigExecRigCopy> copy;
    copying.last = copying.copier.Step(*rig->evaluator, milliseconds, &copy);
    switch (copying.last) {
    case State::Done:
        session->Give(std::move(copy));
        return OVRIG_COPY_MADE;
    case State::Resting:
        return OVRIG_COPY_RESTING;
    case State::Refused:
        // At its first step it is not for having changed.
        if (anew) {
            session->NoCopy();
        }
        copying.edits = *scene.stageEdits;
        copying.since = Clock::now();
        return OVRIG_COPY_REFUSED;
    default:
        return OVRIG_COPY_WORKING;
    }
}

// Puts a mover's listed shapes in the order they have with `on` turned on:
// those, then the rest as the mover has them. False when a shape is not among
// them.
bool
Turn(const UsdPrim &mover, const SdfPathVector &on,
     ovrig_scene::ShapeMover *list)
{
    std::map<SdfPath, size_t> rows;
    for (size_t i = 0; i < list->infos.size(); ++i) {
        rows.emplace(list->infos[i].path, i);
    }
    std::vector<rigExec::RigExecShapeInfo> infos;
    SdfPathVector partners;
    const auto take = [&](const SdfPath &path, bool isOn) {
        const auto row = rows.find(path);
        if (row == rows.end()) {
            return false;
        }
        infos.push_back(std::move(list->infos[row->second]));
        infos.back().on = isOn;
        partners.push_back(list->partners[row->second]);
        rows.erase(row);
        return true;
    };
    for (const SdfPath &path : on) {
        if (!take(path, true)) {
            return false;
        }
    }
    if (!rows.empty()) {
        for (const UsdPrim &child : mover.GetChildren()) {
            take(child.GetPath(), false);
        }
    }
    list->infos = std::move(infos);
    list->partners = std::move(partners);
    return rows.empty();
}

// Every blend shape mover, a mesh's in the order they run.
std::vector<ovrig_scene::ShapeMover> &
ShapeMovers(ovrig_scene &scene)
{
    if (scene.shapeMoversEdits == scene.shapeEdits) {
        return scene.shapeMovers;
    }
    static const TfToken kMoves("rigExec:moves");
    static const TfToken kInputs("rigExec:blendInputs");
    const uint64_t turns = scene.shapeTurns - scene.shapeMoversTurns;
    const bool turned = scene.shapeEdits - scene.shapeMoversEdits == turns;
    // What the wiring lacks is what the movers do.
    bool wired = scene.shapeWiringTurns == scene.shapeMoversTurns;
    scene.shapeMoversEdits = scene.shapeEdits;
    scene.shapeMoversTurns = scene.shapeTurns;
    if (!scene.shapeMoversStale) {
        // The same movers, of other shapes maybe.
        for (ovrig_scene::ShapeMover &one : scene.shapeMovers) {
            SdfPathVector on;
            const UsdPrim prim = scene.stage->GetPrimAtPath(one.mover);
            prim.GetRelationship(kInputs).GetTargets(&on);
            if (on == one.shapes && turned) {
                continue;
            }
            one.listed = one.listed && turned && Turn(prim, on, &one);
            if (one.mesh == scene.shapeWiring.mesh) {
                SdfPathVector &of = scene.shapeWiring.shapes;
                const auto at = std::search(
                    of.begin(), of.end(), one.shapes.begin(), one.shapes.end());
                wired = wired && !one.shapes.empty() && at != of.end();
                if (wired) {
                    of.insert(of.erase(at, at + one.shapes.size()), on.begin(),
                              on.end());
                }
            }
            one.shapes = std::move(on);
        }
        if (wired) {
            scene.shapeWiringTurns = scene.shapeTurns;
        }
        return scene.shapeMovers;
    }
    scene.index.Rows(scene.stage); // to be told of the next change to them
    scene.shapeMoversStale = false;
    scene.shapeMovers.clear();
    for (const Rig &rig : scene.rigs) {
        for (const UsdPrim &prim :
             UsdPrimRange(scene.stage->GetPrimAtPath(rig.path))) {
            if (prim.GetTypeName() !=
                rigExec::SchemaType::RigExecBlendShapeMover) {
                continue;
            }
            SdfPathVector moves;
            ovrig_scene::ShapeMover found;
            prim.GetRelationship(kMoves).GetTargets(&moves);
            prim.GetRelationship(kInputs).GetTargets(&found.shapes);
            if (moves.empty()) {
                continue;
            }
            found.rig = rig.path;
            found.mover = prim.GetPath();
            found.mesh = moves.front().GetPrimPath();
            scene.shapeMovers.push_back(std::move(found));
        }
        // The walk is in the stage's order, which reorders of a scope's
        // children do not have to be the running one: usdRig says which is
        // first.
        std::set<SdfPath> meshes;
        for (const ovrig_scene::ShapeMover &one : scene.shapeMovers) {
            meshes.insert(one.mesh);
        }
        for (const SdfPath &mesh : meshes) {
            SdfPath first;
            try {
                first = rigExec::RigExecFindBlendShapeMover(scene.stage,
                                                            rig.path, mesh);
            } catch (const std::exception &) {
            }
            std::stable_partition(
                scene.shapeMovers.begin(), scene.shapeMovers.end(),
                [&](const auto &one) { return one.mover == first; });
        }
    }
    return scene.shapeMovers;
}

// The mover a sample's shape is of, and the shape.
const ovrig_scene::ShapeMover *
MoverOfSample(ovrig_scene &scene, const SdfPath &sample, SdfPath *shape)
{
    static const TfToken kSamples("rigExec:samples");
    for (const ovrig_scene::ShapeMover &mover : ShapeMovers(scene)) {
        for (const SdfPath &path : mover.shapes) {
            const UsdPrim prim = scene.stage->GetPrimAtPath(path);
            SdfPathVector samples;
            if (prim && prim.GetRelationship(kSamples).GetTargets(&samples) &&
                std::find(samples.begin(), samples.end(), sample) !=
                    samples.end()) {
                *shape = path;
                return &mover;
            }
        }
    }
    return nullptr;
}

// A mover's shapes, and the one across from each. Throws what usdRig does.
void
ListShapes(const UsdStageRefPtr &stage, const SdfPath &mover,
           std::vector<rigExec::RigExecShapeInfo> *infos,
           SdfPathVector *partners)
{
    *infos = rigExec::RigExecListShapes(stage, mover);
    partners->clear();
    for (const rigExec::RigExecShapeInfo &shape : *infos) {
        const SdfPath other = rigExec::RigExecFindOtherSide(stage, shape.path);
        partners->push_back(other.GetParentPath() == shape.path.GetParentPath()
                                ? other
                                : SdfPath());
    }
}

// A mover with its shapes listed. Throws what usdRig does.
const ovrig_scene::ShapeMover &
ShapesOf(ovrig_scene &scene, const SdfPath &mover)
{
    for (ovrig_scene::ShapeMover &one : ShapeMovers(scene)) {
        if (one.mover == mover) {
            if (!one.listed) {
                ovrig_scene::ShapesAhead &ahead = *scene.shapesAhead;
                const std::lock_guard<std::mutex> lock(ahead.held);
                const auto there = ahead.lists.find(mover);
                if (there != ahead.lists.end() &&
                    ahead.edits == *scene.stageEdits) {
                    one.infos = std::move(there->second.infos);
                    one.partners = std::move(there->second.partners);
                } else {
                    ListShapes(scene.stage, mover, &one.infos, &one.partners);
                }
                if (there != ahead.lists.end()) {
                    ahead.lists.erase(there);
                }
                one.listed = true;
            }
            return one;
        }
    }
    throw std::invalid_argument(mover.GetString() +
                                " is not a blend shape mover");
}

bool
IsIdleWeight(ovrig_scene &scene, const SdfPath &weight)
{
    static const TfToken kWeight("inputs:weight");
    const SdfPath shape = weight.GetPrimPath();
    if (weight.GetNameToken() != kWeight) {
        return false;
    }
    const auto &movers = ShapeMovers(scene);
    if (std::none_of(movers.begin(), movers.end(), [&](const auto &one) {
            return one.mover == shape.GetParentPath();
        })) {
        return false;
    }
    try {
        bool idle = false;
        for (const rigExec::RigExecShapeInfo &one :
             ShapesOf(scene, shape.GetParentPath()).infos) {
            const SdfPathVector &of = one.combinedShapes;
            if (std::find(of.begin(), of.end(), shape) != of.end()) {
                return false;
            }
            idle = idle || (one.path == shape && !one.on);
        }
        return idle;
    } catch (const std::exception &) {
        return false;
    }
}

// A shape's weight in the pose shown: what the rig made of it, else what is
// held, else what it is connected to or has.
float
ShapeWeight(const ovrig_scene &scene, const Rig &rig,
            const rigExec::RigExecShapeInfo &shape)
{
    static const TfToken kWeight("inputs:weight");
    for (const SdfPath &path :
         {shape.path.AppendProperty(kWeight), shape.weightSource}) {
        size_t index = 0;
        if (!path.IsEmpty() && rig.frame &&
            rig.frame->FindIndex(rigExec::RigExecFrameDomain::MovedProperty,
                                 path, &index)) {
            VtValue value = rig.frame->GetMovedValue(index);
            if (value.Cast<float>().IsHolding<float>()) {
                return value.UncheckedGet<float>();
            }
        }
        for (const auto &[held, value] : rig.standing) {
            if (held == path) {
                return VtValue::Cast<float>(value).GetWithDefault<float>();
            }
        }
    }
    float value = shape.weight;
    const UsdAttribute attribute = scene.stage->GetAttributeAtPath(
        shape.weightSource.IsEmpty() ? shape.path.AppendProperty(kWeight)
                                     : shape.weightSource);
    if (attribute) {
        attribute.Get(&value, UsdTimeCode(scene.time));
    }
    return value;
}

// The rig that moves a mesh, or the only one there is.
Rig *
RigOfMesh(ovrig_scene &scene, const SdfPath &mesh)
{
    for (const ovrig_scene::Deformer &entry : scene.FindDeformers()) {
        if (entry.mesh == mesh) {
            if (Rig *const rig = scene.RigOf(entry.mover.GetPath())) {
                return rig;
            }
        }
    }
    return scene.rigs.size() == 1 ? &scene.rigs[0] : nullptr;
}

// The pose shown as usdRig adds one there: on `driver`, or the joint that
// turned most.
ovrig_status_t
PoseShown(ovrig_scene &scene, Rig &rig, SdfPath driver,
          rigExec::RigExecNewPose *out)
{
    if (driver.IsEmpty()) {
        std::vector<UsdPrim> controls;
        scene.ControlsUnder(scene.InternPath(rig.path), &controls);
        SdfPathVector turned;
        static const TfToken kTurns[] = {
            TfToken("avars:rx"), TfToken("avars:ry"), TfToken("avars:rz")};
        for (const UsdPrim &control : controls) {
            for (const TfToken &turn : kTurns) {
                const SdfPath path = control.GetPath().AppendProperty(turn);
                double value = 0.0;
                if (ChannelValue(scene, rig, path, &value) &&
                    value != 0.0) {
                    turned.push_back(path);
                }
            }
        }
        if (!turned.empty()) {
            driver = rigExec::RigExecFindTurnedJoint(
                *rig.evaluator, scene.stage, turned,
                {UsdTimeCode(scene.time), rig.standing},
                {UsdTimeCode(scene.time), {}});
        }
        if (driver.IsEmpty()) {
            return Fail(OVRIG_INVALID_ARGUMENT,
                        "edit: no joint is turned in this pose for a shape to "
                        "go by");
        }
    }
    const rigExec::RigExecDriverReading reading =
        rigExec::RigExecMeasureDriver(
            scene.stage, driver,
            // The frame the scene has keeps the joints apart from its pose.
            rig.evaluator->Evaluate(UsdTimeCode(scene.time)));
    if (!reading.ok) {
        return Fail(OVRIG_INVALID_ARGUMENT, "edit: " + reading.reason);
    }
    out->driver = driver;
    out->rotation = reading.rotation;
    out->translation = reading.translation;
    for (const SdfPath &path :
         rigExec::RigExecFindJointControls(scene.stage, rig.path, driver)
             .properties) {
        double value = 0.0;
        if (ChannelValue(scene, rig, path, &value)) {
            out->controls.push_back({path, value});
        }
    }
    return OVRIG_OK;
}

// Declared ahead: these edit offsets as a stroke's landing does.
ovrig_status_t ApplyShapeMirror(ovrig_scene &scene, const PendingOp &op,
                                const SdfLayerHandle &layer, Change *out);
ovrig_status_t ApplyShapeOffsets(ovrig_scene &scene, const PendingOp &op,
                                 const SdfLayerHandle &layer, Change *out);

// Keeps how each of several fared. Throws when none of them was done, for
// which nothing was authored.
void
TakeEdited(ovrig_scene &scene, std::vector<rigExec::RigExecShapeEdit> edited)
{
    scene.shapeEdited = std::move(edited);
    const auto &all = scene.shapeEdited;
    if (std::none_of(all.begin(), all.end(),
                     [](const auto &one) { return one.IsDone(); })) {
        throw std::invalid_argument(all.empty() ? "no shape was given"
                                                : all.front().reason);
    }
}

// An edit of shapes and the poses that drive them, by usdRig. The rig's spec
// is the change but where only values are written.
ovrig_status_t
ApplyShape(ovrig_scene &scene, const PendingOp &op,
           const SdfLayerHandle &layer, Change *out)
{
    ovrig_shape_result_t &result = scene.shapeResult;
    const ovrig_shape_op_t what = ovrig_shape_op_t(op.index);
    if (what == OVRIG_SHAPE_MIRROR) {
        return ApplyShapeMirror(scene, op, layer, out);
    }
    if (what == OVRIG_SHAPE_PASTE || what == OVRIG_SHAPE_PRUNE ||
        what == OVRIG_SHAPE_SCALE) {
        return ApplyShapeOffsets(scene, op, layer, out);
    }
    if (what == OVRIG_SHAPE_GO_TO_POSE) {
        std::vector<rigExec::RigExecControlValue> values;
        if (op.values[0] == 0.0) {
            // Neutral is known without finding the way from it.
            try {
                values = rigExec::RigExecReadPoseGoal(scene.stage, op.path, 0.0f)
                             .values;
            } catch (const std::exception &error) {
                return Fail(OVRIG_UNAVAILABLE, error.what());
            }
        } else {
            ovrig_scene::PoseWay *way = nullptr;
            if (const ovrig_status_t s = FindPoseWay(scene, op.path, &way)) {
                return s;
            }
            values = Along(*way, op.values[0]);
            result.weight = way->weight;
        }
        SdfPathVector specs;
        for (const rigExec::RigExecControlValue &value : values) {
            specs.push_back(scene.stage->GetEditTarget().MapToSpecPath(
                value.property));
        }
        std::vector<Change::Field> fields = ReadFields(layer, specs);
        if (const ovrig_status_t s = Author(layer, [&]() {
                rigExec::RigExecSetControls(scene.stage, values,
                                            UsdTimeCode(scene.time));
            })) {
            return s;
        }
        result.prim = scene.InternPath(op.path);
        KeepFields(std::move(fields), out);
        return OVRIG_OK;
    }
    const bool ofMesh =
        what == OVRIG_SHAPE_CREATE || what == OVRIG_SHAPE_CREATE_AT_POSE;
    const bool ofSeveral = what == OVRIG_SHAPE_DUPLICATE ||
                           what == OVRIG_SHAPE_REMOVE ||
                           what == OVRIG_SHAPE_TURN;
    const SdfPath &of = ofSeveral ? op.targets.front() : op.path;
    Rig *const rig = ofMesh ? RigOfMesh(scene, of) : scene.RigOf(of);
    if (!rig || !scene.stage->GetPrimAtPath(of)) {
        return Fail(OVRIG_NOT_FOUND,
                    "edit: " + of.GetString() +
                        (ofMesh ? " is no mesh a rig moves"
                                : " is not in a rig"));
    }
    const bool ran = Runs(scene, *rig, what == OVRIG_SHAPE_CREATE_AT_POSE);
    const SdfPath rigPath = rig->path;
    rigExec::RigExecNewPose pose;
    if (what == OVRIG_SHAPE_CREATE_AT_POSE) {
        try {
            if (const ovrig_status_t s =
                    PoseShown(scene, *rig, op.arcTarget, &pose)) {
                return s;
            }
        } catch (const std::exception &error) {
            return Fail(OVRIG_INVALID_ARGUMENT,
                        std::string("edit: ") + error.what());
        }
        pose.name = op.text;
    }
    out->prim = true;
    out->layer = layer;
    out->primPath = scene.stage->GetEditTarget().MapToSpecPath(rigPath);
    out->primBefore = PrimSnapshot::Take(layer, out->primPath);
    const auto told = [&](const SdfPath &path) {
        result.prim = scene.InternPath(path);
    };
    const auto how = op.append ? rigExec::RigExecShapeCombine::Minimum
                               : rigExec::RigExecShapeCombine::Product;
    // The mesh's mover that runs first, which most meshes with shapes have.
    const auto mover = [&](const UsdStagePtr &stage) {
        for (const ovrig_scene::ShapeMover &one : ShapeMovers(scene)) {
            if (one.rig == rigPath && one.mesh == op.path) {
                return one.mover;
            }
        }
        return rigExec::RigExecEnsureBlendShapeMover(stage, rigPath, op.path);
    };
    const ovrig_status_t status = Author(layer, [&]() {
        // Several calls, one change of the stage and one private stage.
        rigExec::RigExecOneEdit once(scene.stage);
        const UsdStagePtr stage = once.GetStage();
        switch (what) {
        case OVRIG_SHAPE_CREATE: {
            const SdfPath made =
                rigExec::RigExecCreateShape(stage, mover(stage), op.text);
            if (!op.targets.empty()) {
                rigExec::RigExecCombineShapes(stage, made, op.targets, how);
            }
            told(made);
            break;
        }
        case OVRIG_SHAPE_CREATE_AT_POSE: {
            const rigExec::RigExecAddedPose added = rigExec::RigExecAddPose(
                stage, rigPath, pose, mover(stage));
            told(added.shape);
            result.pose = scene.InternPath(added.pose);
            result.largest_change = added.largestChange;
            result.most_changed = scene.InternPath(added.mostChanged);
            break;
        }
        case OVRIG_SHAPE_IN_BETWEEN:
            told(rigExec::RigExecAddInBetween(stage, op.path,
                                              float(op.values[0]), op.text));
            break;
        case OVRIG_SHAPE_RENAME:
            told(rigExec::RigExecRenameShape(stage, op.path, op.text));
            break;
        case OVRIG_SHAPE_DUPLICATE: {
            std::vector<std::pair<SdfPath, std::string>> named;
            for (size_t i = 0; i < op.targets.size(); ++i) {
                named.emplace_back(op.targets[i], op.variants[i]);
            }
            TakeEdited(scene, rigExec::RigExecDuplicateShapes(stage, named));
            break;
        }
        case OVRIG_SHAPE_REMOVE:
            TakeEdited(scene, rigExec::RigExecRemoveShapes(stage, op.targets));
            break;
        case OVRIG_SHAPE_TURN:
            TakeEdited(scene, rigExec::RigExecSetShapesOn(stage, op.targets,
                                                          op.append));
            break;
        case OVRIG_SHAPE_COMBINE:
            rigExec::RigExecCombineShapes(stage, op.path, op.targets, how);
            told(op.path);
            break;
        default:
            break;
        }
        once.Commit();
    });
    if (status != OVRIG_OK) {
        return status;
    }
    {
        // The shape in hand is most often the one this made.
        const ovrig::WarmingBeside beside(
            !scene.evaluatesLater && scene.rigSession &&
                    scene.rigSession->Rig() == rigPath
                ? scene.rigSession
                : nullptr);
        if (const ovrig_status_t s =
                StillEvaluates(scene, rigPath, ran, true, out)) {
            return s;
        }
    }
    out->primAfter = PrimSnapshot::Take(layer, out->primPath);
    return OVRIG_OK;
}

// Declared ahead: a stroke on a mesh's points lands as elements.
ovrig_status_t ApplyElements(ovrig_scene &scene, const PendingOp &op,
                             const SdfLayerHandle &layer, const SdfPath &spec,
                             Change *out);

// An edit of samples' offsets.
template <class Edit>
ovrig_status_t
EditOffsets(ovrig_scene &scene, const SdfLayerHandle &layer,
            const SdfPathVector &samples, Change *out, const Edit &edit)
{
    // The pose without the shapes in hand is as it was if they alone change.
    bool based = scene.sculptPose && scene.shapeBaseEdits == *scene.stageEdits;
    SdfPathVector owners;
    for (const SdfPath &sample : samples) {
        const SdfPath owner = ovrig::ShapeOwner(scene.stage, sample);
        const SdfPath spec =
            scene.stage->GetEditTarget().MapToSpecPath(owner);
        if (!owner.IsEmpty() &&
            std::find(owners.begin(), owners.end(), spec) == owners.end()) {
            owners.push_back(spec);
        }
        if (based) {
            const SdfPathVector &hand = scene.sculptPose->sample->Samples();
            based = std::find(hand.begin(), hand.end(), sample) != hand.end();
        }
    }
    const ovrig_status_t status = AuthorValues(layer, owners, out, edit);
    if (status == OVRIG_OK && based) {
        scene.shapeBaseEdits = *scene.stageEdits;
    }
    return status;
}

// Puts samples in the pose a stroke on them was made in.
ovrig_status_t
StandForStroke(ovrig_scene &scene, const PendingOp &op,
               std::shared_ptr<ovrig::PosedSample> *out)
{
    const auto known = scene.strokePoses.find(op.pose);
    if (known == scene.strokePoses.end() ||
        known->second.samples != op.targets) {
        return Fail(OVRIG_NOT_FOUND,
                    "edit: the pose the stroke was made in is gone");
    }
    const ovrig_scene::StrokePose &stood = known->second;
    std::shared_ptr<ovrig::PosedSample> sample = scene.posedSample;
    if (!sample || sample->Samples() != op.targets) {
        sample = std::make_shared<ovrig::PosedSample>(
            SessionOf(scene, stood.rig), stood.samples);
    }
    std::string why;
    if (!sample->Stand(stood.pose, &why)) {
        return Fail(OVRIG_UNAVAILABLE,
                    "edit: the shape cannot take the stroke: " + why);
    }
    if (sample->Points().size() != op.pointCount) {
        return Fail(OVRIG_INVALID_ARGUMENT,
                    "edit: " + op.path.GetString() +
                        " has other points than the stroke was made on");
    }
    *out = std::move(sample);
    return OVRIG_OK;
}

// How far a stroke moved each point; `*skipped` counts what is no number.
rigExec::RigExecPointOffsets
MovesOf(const PendingOp &op, uint32_t *skipped)
{
    return ovrig::StrokeMoves(op.points.data(), op.strokeBefore.data(),
                              op.values.data(), op.points.size(), skipped);
}

// The offsets that move the points of the pose so, or why there are none.
ovrig_status_t
FindOffsets(ovrig::PosedSample &sample,
            const rigExec::RigExecPointOffsets &moves,
            rigExec::RigExecPosedResidual *found)
{
    try {
        *found = sample.Refine(moves);
    } catch (const std::exception &error) {
        *found = {};
        found->reason = error.what();
    }
    if (!found->ok) {
        return Fail(OVRIG_UNAVAILABLE,
                    "edit: the shape cannot take the stroke: " +
                        found->reason);
    }
    if (found->offsets.indices.empty()) {
        return Fail(OVRIG_INVALID_ARGUMENT,
                    "edit: no offset of the shape moves these points");
    }
    return OVRIG_OK;
}

// Lands a stroke on blend shapes: what the samples need for the points to
// move by what the stroke moved them, in the pose it was made in, or what it
// did to the offsets of each.
ovrig_status_t
ApplyShapeStroke(ovrig_scene &scene, const PendingOp &op,
                 const SdfLayerHandle &layer, Change *out)
{
    std::shared_ptr<ovrig::PosedSample> sample;
    if (const ovrig_status_t s = StandForStroke(scene, op, &sample)) {
        return s;
    }
    ovrig_sculpt_result_t &result = scene.sculptResult;
    const SdfPathVector taken = sample->Taken();
    // The mesh is to be where it was drawn, for which all of them are needed.
    const auto add = [&](const SdfPathVector &to,
                         const std::vector<rigExec::RigExecShapeDeltas> &by) {
        std::string refused;
        const ovrig_status_t status =
            EditOffsets(scene, layer, to, out, [&]() {
                for (const rigExec::RigExecShapeEdit &one :
                     rigExec::RigExecAddShapeDeltas(scene.stage, to, by)) {
                    if (!one.IsDone() && refused.empty()) {
                        refused = one.reason;
                    }
                }
            });
        if (status != OVRIG_OK || refused.empty()) {
            return status;
        }
        out->Undo();
        return Fail(OVRIG_INVALID_ARGUMENT, "edit: " + refused);
    };
    if (!op.many.empty()) {
        SdfPathVector to;
        std::vector<rigExec::RigExecShapeDeltas> by;
        std::set<int> touched;
        for (size_t i = 0; i < op.targets.size(); ++i) {
            const rigExec::RigExecShapeDeltas &own = op.many[i];
            if (!own.indices.empty() &&
                std::find(taken.begin(), taken.end(), op.targets[i]) !=
                    taken.end()) {
                to.push_back(op.targets[i]);
                by.push_back(own);
                touched.insert(own.indices.begin(), own.indices.end());
            }
        }
        if (to.empty()) {
            return Fail(OVRIG_INVALID_ARGUMENT,
                        "edit: the stroke changed nothing");
        }
        result.touched = uint32_t(touched.size());
        return add(to, by);
    }
    rigExec::RigExecPosedResidual found;
    if (const ovrig_status_t s = FindOffsets(
            *sample, MovesOf(op, &result.skipped), &found)) {
        return s;
    }
    result.touched = uint32_t(found.offsets.indices.size());
    result.max_error = found.maxError;
    result.spill = found.spill;
    scene.sculptUnreached.assign(found.unreached.begin(),
                                 found.unreached.end());
    return add(taken, std::vector<rigExec::RigExecShapeDeltas>(
                          taken.size(), {std::move(found.offsets.indices),
                                         std::move(found.offsets.offsets)}));
}

ovrig_status_t
ApplySculpt(ovrig_scene &scene, const PendingOp &op,
            const SdfLayerHandle &layer, const SdfPath &spec, Change *out);

// Those on a mesh's own points: each is written over the one before, and the
// stage is told once.
ovrig_status_t
ApplyRunOfPoints(ovrig_scene &scene, const SdfLayerHandle &layer,
                 const std::vector<PendingOp> &ops, size_t undone,
                 std::vector<Change> *out)
{
    const SdfPath spec =
        scene.stage->GetEditTarget().MapToSpecPath(ops.front().path);
    std::vector<Change> changes(ops.size());
    ovrig_sculpt_result_t whole{};
    size_t at = 0;
    const auto unwind = [&](size_t down) {
        const SdfChangeBlock block;
        while (at > down) {
            changes[--at].Undo();
        }
    };
    const auto write = [&](size_t to) {
        for (; at < to; ++at) {
            scene.sculptResult = ovrig_sculpt_result_t{};
            const ovrig_status_t s =
                ApplySculpt(scene, ops[at], layer, spec, &changes[at]);
            if (s != OVRIG_OK) {
                return s;
            }
            changes[at].Remember();
            const ovrig_sculpt_result_t &one = scene.sculptResult;
            whole.touched = std::max(whole.touched, one.touched);
            whole.skipped += one.skipped;
            whole.rebased += one.rebased;
            whole.max_error = std::max(whole.max_error, one.max_error);
        }
        return OVRIG_OK;
    };
    // The first by itself: where it makes the attribute's spec, the others
    // find it only once the stage has been told.
    ovrig_status_t status = write(1);
    if (status == OVRIG_OK) {
        const SdfChangeBlock block;
        status = write(ops.size());
    }
    if (status != OVRIG_OK) {
        const std::string message = tLastError;
        scene.runRefused = int64_t(at);
        unwind(0);
        return Fail(status, message);
    }
    unwind(ops.size() - undone);
    scene.sculptResult = whole;
    *out = std::move(changes);
    return OVRIG_OK;
}

// The strokes of a run, each as the change it makes to the one before, with
// none of them written yet. They are worked out over a private stage, or
// where there can be none on the stage itself; `write` then writes those that
// are not undone.
ovrig_status_t
ApplyRun(ovrig_scene &scene, const std::vector<PendingOp> &ops, size_t undone,
         std::vector<Change> *out)
{
    const SdfLayerHandle layer = scene.stage->GetEditTarget().GetLayer();
    if (!layer) {
        return Fail(OVRIG_ERROR, "edit: no edit target layer");
    }
    if (ops.front().sculpt != OVRIG_SCULPT_SHAPE) {
        return ApplyRunOfPoints(scene, layer, ops, undone, out);
    }
    std::shared_ptr<ovrig::PosedSample> sample;
    if (const ovrig_status_t s = StandForStroke(scene, ops.front(), &sample)) {
        return s;
    }
    const SdfPathVector taken = sample->Taken();
    ovrig_sculpt_result_t &result = scene.sculptResult;
    for (size_t n = 0; n < ops.size(); ++n) {
        bool known = false;
        std::string why;
        if (!sample->Carry(n, MovesOf(ops[n], &result.skipped), &known,
                           &why)) {
            scene.runRefused = int64_t(n);
            return Fail(OVRIG_UNAVAILABLE, "edit: " + why);
        }
        if (n + undone + 1 == ops.size()) {
            // This is what the stage comes to have.
            const ovrig::PosedSample::RunStroke &last = sample->Carried(n);
            result.max_error = last.found.maxError;
            result.spill = last.found.spill;
            scene.sculptUnreached.assign(last.found.unreached.begin(),
                                         last.found.unreached.end());
        }
        result.touched =
            uint32_t(std::max(size_t(result.touched), ops[n].points.size()));
    }
    // Every state is authored where nobody looks, the way each stroke would
    // be, and the stage is given the one it is to have.
    std::vector<Change> changes(ops.size());
    std::string refused;
    size_t at = 0;
    rigExec::RigExecOneEdit once(scene.stage);
    const UsdStagePtr stage = once.GetStage();
    const bool beside = stage != UsdStagePtr(scene.stage);
    const SdfLayerHandle on = stage->GetEditTarget().GetLayer();
    SdfPathVector owners;
    for (const SdfPath &one : taken) {
        const SdfPath owner = ovrig::ShapeOwner(scene.stage, one);
        const SdfPath spec = scene.stage->GetEditTarget().MapToSpecPath(owner);
        if (!owner.IsEmpty() &&
            std::find(owners.begin(), owners.end(), spec) == owners.end()) {
            owners.push_back(spec);
        }
    }
    const auto unwind = [&](size_t down) {
        while (at > down) {
            changes[--at].Undo();
        }
    };
    for (size_t n = 0; n < ops.size(); ++n) {
        const rigExec::RigExecPointOffsets &by = sample->Carried(n).adds;
        const ovrig_status_t status =
            AuthorValues(on, owners, &changes[n], [&]() {
                for (const rigExec::RigExecShapeEdit &one :
                     rigExec::RigExecAddShapeDeltas(
                         stage, taken,
                         std::vector<rigExec::RigExecShapeDeltas>(
                             taken.size(), {by.indices, by.offsets}))) {
                    if (!one.IsDone() && refused.empty()) {
                        refused = one.reason;
                    }
                }
            });
        if (status != OVRIG_OK || !refused.empty()) {
            const std::string message =
                refused.empty() ? tLastError : "edit: " + refused;
            if (status == OVRIG_OK) {
                ++at;
            }
            if (!beside) {
                unwind(0);
            }
            scene.runRefused = int64_t(n);
            return Fail(status != OVRIG_OK ? status : OVRIG_INVALID_ARGUMENT,
                        message);
        }
        changes[n].Remember();
        ++at;
    }
    if (!beside) {
        unwind(ops.size() - undone);
    } else {
        for (Change &change : changes) {
            change.MoveTo(layer);
        }
        // The pose without the shapes in hand is as it was.
        bool based = scene.sculptPose &&
                     scene.shapeBaseEdits == *scene.stageEdits;
        if (based) {
            const SdfPathVector &hand = scene.sculptPose->sample->Samples();
            for (const SdfPath &one : taken) {
                based = based &&
                        std::find(hand.begin(), hand.end(), one) != hand.end();
            }
        }
        {
            const SdfChangeBlock block;
            for (size_t n = 0; n + undone < ops.size(); ++n) {
                changes[n].Redo();
            }
        }
        if (based) {
            scene.shapeBaseEdits = *scene.stageEdits;
        }
    }
    *out = std::move(changes);
    return OVRIG_OK;
}

// Offsets given to samples, scaled, or the smallest dropped.
ovrig_status_t
ApplyShapeOffsets(ovrig_scene &scene, const PendingOp &op,
                  const SdfLayerHandle &layer, Change *out)
{
    return EditOffsets(scene, layer, op.targets, out, [&]() {
        const UsdStageRefPtr &stage = scene.stage;
        const float amount = float(op.values[0]);
        TakeEdited(
            scene,
            op.index == uint32_t(OVRIG_SHAPE_PRUNE)
                ? rigExec::RigExecPruneShapeDeltas(stage, op.targets, amount)
            : op.index == uint32_t(OVRIG_SHAPE_SCALE)
                ? rigExec::RigExecScaleShapeDeltas(stage, op.targets, amount,
                                                   op.indices)
            : op.append
                ? rigExec::RigExecAddShapeDeltas(stage, op.targets, op.many)
                : rigExec::RigExecReplaceShapeDeltas(
                      stage, op.targets, op.many, op.indices.empty()));
    });
}

ovrig_status_t
ApplyShapeMirror(ovrig_scene &scene, const PendingOp &op,
                 const SdfLayerHandle &layer, Change *out)
{
    SdfPath shape;
    const ovrig_scene::ShapeMover *mover = nullptr;
    std::vector<rigExec::RigExecShapeMirrorPair> pairs;
    SdfPathVector written;
    for (size_t i = 0; i < op.targets.size(); ++i) {
        const SdfPath &to = op.others[i];
        pairs.push_back({op.targets[i], to});
        written.push_back(to.IsEmpty() ? op.targets[i] : to);
        if (!mover) {
            mover = MoverOfSample(scene, op.targets[i], &shape);
        }
    }
    const UsdGeomPointBased mesh(
        mover ? scene.stage->GetPrimAtPath(mover->mesh) : UsdPrim());
    VtVec3fArray rest;
    if (!mesh || (!mesh.GetPointsAttr().Get(&rest) &&
                  !mesh.GetPointsAttr().Get(&rest,
                                            UsdTimeCode::EarliestTime()))) {
        return Fail(OVRIG_NOT_FOUND, "edit: " +
                                         op.targets.front().GetString() +
                                         " is no blend shape sample of a mesh");
    }
    const int axis = op.indices[0];
    const auto map = rigExec::RigExecSculptMirrorMap::BuildCentred(
        reinterpret_cast<const rigExec::RrVec3f *>(rest.cdata()), rest.size(),
        axis);
    if (!map || map->seamCount + map->unmatchedCount >= rest.size()) {
        return Fail(OVRIG_UNAVAILABLE,
                    std::string("edit: the mesh is not symmetric across ") +
                        "xyz"[axis]);
    }
    const bool flip = op.append, positive = op.active;
    std::vector<int> from;
    for (size_t i = 0; !flip && i < rest.size(); ++i) {
        if (map->partner[i] == int(i) ||
            (rest[i][axis] > map->plane) == positive) {
            from.push_back(int(i));
        }
    }
    return EditOffsets(scene, layer, written, out, [&]() {
        TakeEdited(scene, rigExec::RigExecMirrorShapeDeltas(
                              scene.stage, pairs, map->partner, axis,
                              flip ? rigExec::RigExecShapeMirror::Flip
                                   : rigExec::RigExecShapeMirror::Mirror,
                              from));
    });
}

// Why an influence was left as it was, or nothing.
const std::string &
SkinOutcome(ovrig_skin_op_t what, rigExec::RigExecInfluenceOutcome outcome)
{
    static const std::string kNone, kLocked("it is locked"),
        kEither("it or its other side is locked"),
        kAlone("no joint is across from it");
    switch (outcome) {
    case rigExec::RigExecInfluenceOutcome::Locked:
        return what == OVRIG_SKIN_MIRROR ? kEither : kLocked;
    case rigExec::RigExecInfluenceOutcome::NoOtherSide:
        return kAlone;
    default:
        return kNone;
    }
}

// An edit of what some influences have over a whole skin, by usdRig.
ovrig_status_t
ApplySkin(ovrig_scene &scene, const PendingOp &op, const SdfLayerHandle &layer,
          Change *out)
{
    const UsdPrim mover = scene.stage->GetPrimAtPath(op.path);
    const Rig *const rig = scene.RigOf(op.path);
    if (!mover || !rig) {
        return Fail(OVRIG_NOT_FOUND,
                    "edit: " + op.path.GetString() + " is not in a rig");
    }
    const ovrig_skin_op_t what = ovrig_skin_op_t(op.index);
    const UsdGeomMesh mesh(scene.stage->GetPrimAtPath(
        ovrig::MoverWeightTarget(mover).GetPrimPath()));
    VtVec3fArray rest;
    if (!mesh || (!mesh.GetPointsAttr().Get(&rest) &&
                  !mesh.GetPointsAttr().Get(&rest,
                                            UsdTimeCode::EarliestTime()))) {
        return Fail(OVRIG_NOT_FOUND,
                    "edit: " + op.path.GetString() + " moves no mesh");
    }
    std::string why;
    std::shared_ptr<const rigExec::RigExecSculptTopology> topology;
    if (what == OVRIG_SKIN_REMOVE || what == OVRIG_SKIN_SMOOTH) {
        VtIntArray counts, indices;
        mesh.GetFaceVertexCountsAttr().Get(&counts);
        mesh.GetFaceVertexIndicesAttr().Get(&indices);
        topology = rigExec::RigExecSculptTopology::Create(
            rest.size(), counts.cdata(), counts.size(), indices.cdata(),
            indices.size(), &why);
        if (!topology) {
            return Fail(OVRIG_INVALID_ARGUMENT,
                        "edit: the mesh cannot be worked on: " + why);
        }
    }
    const auto *const points =
        reinterpret_cast<const rigExec::RrVec3f *>(rest.cdata());
    const int axis = op.indices[0];
    rigExec::RigExecSculptMirrorMap::Ptr map;
    rigExec::RigExecInfluencePairs across;
    if (what == OVRIG_SKIN_MIRROR) {
        map = rigExec::RigExecSculptMirrorMap::BuildCentred(points, rest.size(),
                                                            axis);
        if (!map || map->seamCount + map->unmatchedCount >= rest.size()) {
            return Fail(OVRIG_UNAVAILABLE,
                        std::string("edit: the mesh is not symmetric across ") +
                            "xyz"[axis]);
        }
        std::vector<GfVec3f> rests;
        std::vector<std::string> names;
        ovrig::ReadInfluenceRests(mover, mesh.GetPrim(), &rests, &names, &why);
        if (!why.empty() ||
            !rigExec::RigExecPairInfluences(
                reinterpret_cast<const rigExec::RrVec3f *>(rests.data()),
                names.data(), rests.size(), &across, axis, map->plane)) {
            return Fail(OVRIG_UNAVAILABLE,
                        "edit: " + (why.empty()
                                        ? "the joints cannot be paired"
                                        : why));
        }
    }
    const bool ran = Runs(scene, *rig);
    const SdfPath rigPath = rig->path;
    rigExec::RigExecGroupReport &report = scene.skinReport;
    const ovrig_status_t status = AuthorValues(
        layer, {scene.stage->GetEditTarget().MapToSpecPath(op.path)}, out,
        [&]() {
            rigExec::RigExecSkinTable table =
                rigExec::RigExecReadSkinTable(scene.stage, op.path);
            if (table.PointCount() != rest.size()) {
                throw std::invalid_argument(
                    "the joint weights do not fit the mesh");
            }
            for (const int influence : op.influences) {
                if (influence >= table.influenceCount) {
                    throw std::invalid_argument("the skin has no influence " +
                                                std::to_string(influence));
                }
            }
            table.locked.assign(size_t(table.influenceCount), 0);
            for (const uint32_t influence : op.locked) {
                if (influence < table.locked.size()) {
                    table.locked[influence] = 1;
                }
            }
            const float amount = float(op.values[0]);
            bool fits = false;
            switch (what) {
            case OVRIG_SKIN_REMOVE:
                fits = rigExec::RigExecRemoveInfluences(*topology, &table,
                                                        op.influences, &report);
                break;
            case OVRIG_SKIN_PRUNE:
                fits = rigExec::RigExecPruneInfluences(&table, op.influences,
                                                       amount, &report);
                break;
            case OVRIG_SKIN_SMOOTH:
                fits = rigExec::RigExecSmoothInfluences(
                    *topology, &table, op.influences, amount,
                    int(op.iterations), nullptr, &report);
                break;
            case OVRIG_SKIN_MIRROR:
                fits = rigExec::RigExecMirrorInfluences(
                    *map, points,
                    op.active ? rigExec::RigExecMirrorSide::PositiveToNegative
                              : rigExec::RigExecMirrorSide::NegativeToPositive,
                    across.partner, op.influences, &table, &report);
                break;
            case OVRIG_SKIN_PASTE:
                if (op.clip.pointCount != table.PointCount()) {
                    throw std::invalid_argument(
                        "the weights copied are of other points");
                }
                fits = rigExec::RigExecPasteInfluences(op.clip, &table,
                                                       op.influences, &report);
                break;
            }
            if (!fits) {
                throw std::invalid_argument(
                    "the joint weights cannot be edited so");
            }
            if (report.points.empty()) {
                const auto &all = report.influences;
                const bool refused = std::all_of(
                    all.begin(), all.end(), [&](const auto &one) {
                        return !SkinOutcome(what, one.outcome).empty();
                    });
                throw std::invalid_argument(
                    refused && !all.empty()
                        ? SkinOutcome(what, all.front().outcome)
                        : "it changes no weight");
            }
            rigExec::RigExecWriteSkinTable(scene.stage, op.path, table);
        });
    if (status != OVRIG_OK) {
        return status;
    }
    if (const ovrig_status_t s =
            StillEvaluates(scene, rigPath, ran, false, out)) {
        out->Undo();
        return s;
    }
    return OVRIG_OK;
}

// What the last edit of several shapes says of each, once it is known whether
// it is kept.
void
TellShapeItems(ovrig_scene &scene, const PendingOp &op)
{
    std::vector<rigExec::RigExecShapeEdit> &edited = scene.shapeEdited;
    if (!scene.shapeReason.empty() &&
        std::any_of(edited.begin(), edited.end(),
                    [](const auto &one) { return one.IsDone(); })) {
        edited.clear();
    }
    scene.shapeItems.clear();
    for (size_t i = 0; i < edited.size(); ++i) {
        const rigExec::RigExecShapeEdit &one = edited[i];
        ovrig_shape_item_t item{};
        item.of = scene.InternPath(one.path);
        item.reason = View(one.reason);
        item.shared = scene.InternPath(one.shared);
        item.touched = uint32_t(one.points);
        item.unmatched = reinterpret_cast<const uint32_t *>(one.unmatched.data());
        item.unmatched_count = uint32_t(one.unmatched.size());
        if (one.IsDone() && op.index != uint32_t(OVRIG_SHAPE_REMOVE)) {
            item.prim = op.index == uint32_t(OVRIG_SHAPE_DUPLICATE)
                            ? scene.InternPath(one.made)
                        : i < op.others.size() && !op.others[i].IsEmpty()
                            ? scene.InternPath(op.others[i])
                            : item.of;
        }
        if (scene.shapeResult.prim == OVRIG_INVALID_PATH_ID) {
            scene.shapeResult.prim = item.prim;
        }
        scene.shapeItems.push_back(item);
    }
}

// The same of an edit of a skin.
void
TellSkinItems(ovrig_scene &scene, const PendingOp &op)
{
    rigExec::RigExecGroupReport &report = scene.skinReport;
    if (!scene.skinReason.empty()) {
        report.points.clear();
        report.stuck.clear();
    }
    scene.skinItems.clear();
    for (const rigExec::RigExecInfluenceResult &one : report.influences) {
        ovrig_skin_item_t item{};
        item.influence = uint32_t(one.influence);
        item.touched =
            scene.skinReason.empty() ? uint32_t(one.touched) : 0;
        item.reason = View(SkinOutcome(ovrig_skin_op_t(op.index), one.outcome));
        scene.skinItems.push_back(item);
    }
}

// Lands a stroke through the edit that writes such values. Where the stage
// still has what the stroke began from it is given what the stroke made;
// elsewhere what the stroke added goes on what is there.
ovrig_status_t
ApplySculpt(ovrig_scene &scene, const PendingOp &op,
            const SdfLayerHandle &layer, const SdfPath &spec, Change *out)
{
    if (op.sculpt == OVRIG_SCULPT_SHAPE) {
        return ApplyShapeStroke(scene, op, layer, out);
    }
    const bool points = op.sculpt == OVRIG_SCULPT_POINTS;
    const size_t components = points ? 3 : 1;
    const UsdPrim prim =
        scene.stage->GetPrimAtPath(op.path.GetPrimPath());
    const UsdPrim node = op.arcTarget.IsEmpty()
                             ? UsdPrim()
                             : scene.stage->GetPrimAtPath(op.arcTarget);
    if (!prim || (op.sculpt == OVRIG_SCULPT_WEIGHTS && !node)) {
        return Fail(OVRIG_NOT_FOUND,
                    "edit: what the stroke was on is gone: " +
                        (prim ? op.arcTarget : op.path).GetString());
    }
    const UsdTimeCode when =
        std::isnan(op.time) ? UsdTimeCode::Default() : UsdTimeCode(op.time);
    // What is there now, as floats: what a stroke works in.
    VtVec3fArray held;
    std::vector<float> field;
    const auto read = [&]() {
        if (points) {
            const UsdAttribute attr =
                scene.stage->GetAttributeAtPath(op.path);
            return attr && attr.Get(&held, when) &&
                   held.size() == op.pointCount;
        }
        const UsdGeomPointBased mesh(scene.stage->GetPrimAtPath(
            ovrig::MoverWeightTarget(prim).GetPrimPath()));
        VtVec3fArray rest;
        return mesh &&
               mesh.GetPointsAttr().Get(&rest, UsdTimeCode(scene.time)) &&
               rest.size() == op.pointCount &&
               PaintedWeights(prim, node, op.sculpt, op.index, op.pointCount,
                              &field);
    };
    const auto numbers = [&]() {
        return points ? reinterpret_cast<const float *>(held.cdata())
                      : field.data();
    };
    if (!read()) {
        return Fail(OVRIG_INVALID_ARGUMENT,
                    "edit: " + op.path.GetPrimPath().GetString() +
                        " has other points than the stroke was made on");
    }
    ovrig_sculpt_result_t &result = scene.sculptResult;
    if (op.skinRows.size) {
        ovrig::SkinLanding landing;
        const ovrig_status_t s =
            ApplySkinWeights(scene, op, layer, out, &landing);
        result.touched = landing.touched;
        result.skipped = landing.skipped;
        result.rebased = landing.rebased;
        result.max_error = landing.maxError;
        return s;
    }
    PendingOp write = op;
    write.points.clear();
    write.values.clear();
    const float *const now = numbers();
    for (size_t i = 0; i < op.points.size(); ++i) {
        const size_t at = size_t(op.points[i]) * components;
        double to[3] = {};
        bool finite = true, rebased = false;
        for (size_t k = 0; k < components; ++k) {
            const float before = op.strokeBefore[i * components + k];
            const double after = op.values[i * components + k];
            const bool same = now[at + k] == before;
            rebased = rebased || !same;
            to[k] = same ? after
                         : double(now[at + k]) + (after - double(before));
            finite = finite && std::isfinite(to[k]);
        }
        if (!finite) {
            ++result.skipped;
            continue;
        }
        result.rebased += rebased ? 1 : 0;
        write.points.push_back(op.points[i]);
        write.values.insert(write.values.end(), to, to + components);
    }
    result.touched = uint32_t(write.points.size());
    if (write.points.empty()) {
        return Fail(OVRIG_INVALID_ARGUMENT, "edit: the stroke changed nothing");
    }
    ovrig_status_t status = OVRIG_OK;
    if (points) {
        status = ApplyElements(scene, write, layer, spec, out);
    } else if (op.sculpt == OVRIG_SCULPT_INFLUENCE) {
        status = ApplySkinWeights(scene, write, layer, out);
    } else {
        PendingOp whole = write;
        whole.index = uint32_t(OVRIG_WEIGHT_SET_VALUES);
        whole.values.assign(field.begin(), field.end());
        for (size_t i = 0; i < write.points.size(); ++i) {
            whole.values[write.points[i]] = write.values[i];
        }
        status = ApplyWeight(scene, whole, layer, out);
    }
    if (status != OVRIG_OK) {
        return status;
    }
    // What the stage now says, against what it was to: a layer over the
    // edit target's, or a type that holds less, shows here.
    if (read()) {
        const float *const landed = numbers();
        for (size_t i = 0; i < write.points.size(); ++i) {
            for (size_t k = 0; k < components; ++k) {
                const size_t at = size_t(write.points[i]) * components + k;
                const double wanted = write.values[i * components + k];
                result.max_error =
                    std::max(result.max_error,
                             std::abs(double(landed[at]) -
                                      (points ? double(float(wanted))
                                              : std::clamp(wanted, 0.0, 1.0))));
            }
        }
    }
    return OVRIG_OK;
}

// A mesh's subsets: the change is the subset's own spec, the mesh's
// family type alone, or the topmost spec the edit has to make.
ovrig_status_t
ApplySubset(ovrig_scene &scene, const PendingOp &op,
            const SdfLayerHandle &layer, Change *out)
{
    const UsdPrim mesh = scene.stage->GetPrimAtPath(op.path);
    if (!mesh) {
        return Fail(OVRIG_NOT_FOUND, "edit: no mesh at " + op.path.GetString());
    }
    ovrig::SubsetEdit edit;
    edit.op = int(op.index);
    edit.name = op.text;
    edit.text = op.asset;
    edit.indices.assign(op.indices.begin(), op.indices.end());
    const SdfPath changed = scene.stage->GetEditTarget().MapToSpecPath(
        ovrig::SubsetEditPath(mesh, edit));
    SdfPath root = changed;
    if (!changed.IsPropertyPath() ||
        !layer->GetPrimAtPath(changed.GetPrimPath())) {
        root = changed.GetPrimPath();
        while (!layer->GetPrimAtPath(root) &&
               root.GetParentPath() != SdfPath::AbsoluteRootPath() &&
               root.GetParentPath().IsPrimPath() &&
               !layer->GetPrimAtPath(root.GetParentPath())) {
            root = root.GetParentPath();
        }
    }
    out->prim = true;
    out->layer = layer;
    out->primPath = root;
    out->primBefore = PrimSnapshot::Take(layer, root);
    std::string why;
    if (!ovrig::ApplySubsetEdit(mesh, layer, edit, &why)) {
        return Fail(OVRIG_INVALID_ARGUMENT,
                    "edit: subsets: " +
                        (why.empty() ? "the layer did not take it" : why));
    }
    out->primAfter = PrimSnapshot::Take(layer, root);
    return OVRIG_OK;
}

ovrig_status_t
ApplyValue(ovrig_scene &scene, const PendingOp &op, const SdfLayerHandle &layer,
           const SdfPath &spec, Change *out)
{
    const UsdAttribute attr = scene.stage->GetAttributeAtPath(op.path);
    if (!attr) {
        return Fail(OVRIG_NOT_FOUND,
                    "edit: no attribute " + op.path.GetString());
    }
    VtValue value;
    const TfType type = attr.GetTypeName().GetType();
    if (op.kind == PendingOp::Doubles) {
        if (!ToValue(attr.GetTypeName(), op.values.data(),
                     uint32_t(op.values.size()), &value)) {
            return Fail(OVRIG_INVALID_ARGUMENT,
                        "edit: " + op.path.GetString() +
                            " does not take that many numbers");
        }
    } else if (type == TfType::Find<TfToken>()) {
        value = VtValue(TfToken(op.text));
    } else if (type == TfType::Find<std::string>()) {
        value = VtValue(op.text);
    } else {
        return Fail(OVRIG_INVALID_ARGUMENT,
                    "edit: " + op.path.GetString() + " does not take text");
    }
    const bool sample = !std::isnan(op.time);
    if (sample && op.kind == PendingOp::Doubles && op.values.size() == 1) {
        ovrig::LayerKey key;
        std::string why;
        switch (ovrig::PlanLayerKey(attr, op.time, op.values[0], &key, &why)) {
        case ovrig::LayerKeyPlan::Unlayered:
            break;
        case ovrig::LayerKeyPlan::Blocked:
            return Fail(OVRIG_INVALID_ARGUMENT,
                        "edit: " + op.path.GetString() +
                            " is not keyed on an animation layer: " + why);
        case ovrig::LayerKeyPlan::Planned:
            return ApplyLayerKey(scene, op, key, layer, out);
        }
    }
    if (sample && op.kind == PendingOp::Doubles &&
        ovrig::IsCurveAttribute(attr) &&
        (attr.GetResolveInfo().GetSource() == UsdResolveInfoSourceSpline ||
         !ovrig::IsSampledCurve(attr))) {
        // A key is a spline knot, as the graph editor would set it: on a
        // spline, and on a curve with no key yet. Only a curve already
        // held in time samples takes one more sample.
        if (scene.RefusesCurves(layer)) {
            return NoCurveInLive(op.path);
        }
        double number = 0.0;
        if (op.values.size() != 1 || !std::isfinite(op.values[0])) {
            return Fail(OVRIG_INVALID_ARGUMENT, "edit: " + op.path.GetString() +
                                                    " takes one finite number");
        }
        number = op.values[0];
        TsSpline spline = ovrig::CurveSpline(attr);
        ovrig::AuthorKey(&spline, op.time, number);
        out->field = FieldOpinion{layer, spec, SdfFieldKeys->Spline};
        out->before = out->field.Read();
        if (!ovrig::WriteCurve(attr, false, spline)) {
            return Fail(OVRIG_ERROR,
                        "edit: could not key " + op.path.GetString());
        }
        out->after = out->field.Read();
        return OVRIG_OK;
    }
    out->field = FieldOpinion{layer, spec, SdfFieldKeys->Default, sample,
                              sample ? op.time : 0.0};
    out->before = out->field.Read();
    if (!attr.Set(value,
                  sample ? UsdTimeCode(op.time) : UsdTimeCode::Default())) {
        return Fail(OVRIG_ERROR, "edit: could not set " + op.path.GetString());
    }
    out->after = out->field.Read();
    return OVRIG_OK;
}

// Writes a value as the attribute's default or a sample, whole.
ovrig_status_t
SetWhole(const UsdAttribute &attr, const PendingOp &op, const VtValue &value,
         const SdfLayerHandle &layer, const SdfPath &spec, Change *out)
{
    const bool sample = !std::isnan(op.time);
    out->field = FieldOpinion{layer, spec, SdfFieldKeys->Default, sample,
                              sample ? op.time : 0.0};
    out->before = out->field.Read();
    if (!attr.Set(value,
                  sample ? UsdTimeCode(op.time) : UsdTimeCode::Default())) {
        return Fail(OVRIG_ERROR, "edit: could not set " + op.path.GetString());
    }
    out->after = out->field.Read();
    return OVRIG_OK;
}

ovrig_status_t
ApplyTexts(ovrig_scene &scene, const PendingOp &op, const SdfLayerHandle &layer,
           const SdfPath &spec, Change *out)
{
    const UsdAttribute attr = scene.stage->GetAttributeAtPath(op.path);
    if (!attr) {
        return Fail(OVRIG_NOT_FOUND,
                    "edit: no attribute " + op.path.GetString());
    }
    VtValue value;
    if (!ovrig::TextValueOf(attr.GetTypeName(), op.variants, &value)) {
        return Fail(OVRIG_INVALID_ARGUMENT, "edit: " + op.path.GetString() +
                                                " does not take that text");
    }
    return SetWhole(attr, op, value, layer, spec, out);
}

// Writes some elements of an attribute's array and leaves the rest as they
// are composed. The step keeps the elements alone where the edit target
// already held an array of that size, and the whole opinion where the edit
// brings one into it.
ovrig_status_t
ApplyElements(ovrig_scene &scene, const PendingOp &op,
              const SdfLayerHandle &layer, const SdfPath &spec, Change *out)
{
    const UsdAttribute attr = scene.stage->GetAttributeAtPath(op.path);
    if (!attr) {
        return Fail(OVRIG_NOT_FOUND,
                    "edit: no attribute " + op.path.GetString());
    }
    const bool sample = !std::isnan(op.time);
    const UsdTimeCode when =
        sample ? UsdTimeCode(op.time) : UsdTimeCode::Default();
    VtValue value;
    if (!attr.Get(&value, when) || !value.IsArrayValued()) {
        return Fail(OVRIG_INVALID_ARGUMENT,
                    "edit: " + op.path.GetString() + " holds no array there");
    }
    std::vector<double> before;
    if (!ovrig::ReadElements(value, op.points, &before) ||
        before.size() != op.values.size()) {
        return Fail(OVRIG_INVALID_ARGUMENT,
                    "edit: " + op.path.GetString() +
                        " has no such elements of that many numbers");
    }
    const FieldOpinion field{layer, spec, SdfFieldKeys->Default, sample,
                             sample ? op.time : 0.0};
    const VtValue held = field.Read();
    const bool sparse = held.GetType() == value.GetType() &&
                        held.GetArraySize() == value.GetArraySize();
    if (sparse) {
        // The edit target's own array, which a stronger layer may cover.
        value = held;
        ovrig::ReadElements(value, op.points, &before);
    }
    ovrig::WriteElements(&value, op.points, op.values);
    if (!sparse) {
        return SetWhole(attr, op, value, layer, spec, out);
    }
    out->field = field;
    if (!attr.Set(value, when)) {
        out->field = FieldOpinion{};
        return Fail(OVRIG_ERROR, "edit: could not set " + op.path.GetString());
    }
    out->elements = op.points;
    out->elementsBefore = std::move(before);
    // As the layer now holds them: a float takes what of a double it can.
    ovrig::ReadElements(value, op.points, &out->elementsAfter);
    return OVRIG_OK;
}

ovrig_status_t
ApplyTargets(ovrig_scene &scene, const PendingOp &op,
             const SdfLayerHandle &layer, const SdfPath &spec, Change *out)
{
    if (UsdRelationship rel = scene.stage->GetRelationshipAtPath(op.path)) {
        out->field = FieldOpinion{layer, spec, SdfFieldKeys->TargetPaths};
        out->before = out->field.Read();
        if (!rel.SetTargets(op.targets)) {
            return Fail(OVRIG_ERROR, "edit: could not set targets of " +
                                         op.path.GetString());
        }
    } else if (UsdAttribute attr = scene.stage->GetAttributeAtPath(op.path)) {
        out->field = FieldOpinion{layer, spec, SdfFieldKeys->ConnectionPaths};
        out->before = out->field.Read();
        if (!attr.SetConnections(op.targets)) {
            return Fail(OVRIG_ERROR,
                        "edit: could not connect " + op.path.GetString());
        }
    } else {
        return Fail(OVRIG_NOT_FOUND, "edit: no relationship or attribute " +
                                         op.path.GetString());
    }
    out->after = out->field.Read();
    return OVRIG_OK;
}

ovrig_status_t
ApplyPrim(ovrig_scene &scene, const PendingOp &op, const SdfLayerHandle &layer,
          const SdfPath &spec, Change *out)
{
    out->prim = true;
    out->layer = layer;
    out->primPath = spec;
    out->primBefore = PrimSnapshot::Take(layer, spec);
    if (op.kind == PendingOp::Define) {
        if (!scene.stage->DefinePrim(op.path, op.typeName)) {
            return Fail(OVRIG_ERROR,
                        "edit: could not define " + op.path.GetString());
        }
        scene.neverRan.insert(op.path);
    } else if (!scene.stage->RemovePrim(op.path)) {
        return Fail(OVRIG_ERROR, "edit: the edit target has no opinion on " +
                                     op.path.GetString());
    }
    out->primAfter = PrimSnapshot::Take(layer, spec);
    return OVRIG_OK;
}

// Defines op.path as a point mover of op.typeName on the mesh op.targets
// names, as RigExecRigBuilder's mover chain does: the typed prim, the mover
// and node-graph APIs, and rigExec:moves on the mesh's points. Everything
// else stays at its schema default.
ovrig_status_t
ApplyAddOperator(ovrig_scene &scene, const PendingOp &op,
                 const SdfLayerHandle &layer, const SdfPath &spec, Change *out)
{
    static const TfToken kNodeGraphApi("NodeGraphNodeAPI");
    const UsdPrim mesh = scene.stage->GetPrimAtPath(op.targets.front());
    if (!rigExec::RigExecIsPointMover(op.typeName) ||
        !UsdGeomPointBased(mesh)) {
        return Fail(OVRIG_INVALID_ARGUMENT, "edit: " + op.typeName.GetString() +
                                                " cannot move " +
                                                op.targets.front().GetString());
    }
    if (scene.stage->GetPrimAtPath(op.path)) {
        return Fail(OVRIG_ERROR,
                    "edit: there is already a prim at " + op.path.GetString());
    }
    scene.neverRan.insert(op.path);
    out->prim = true;
    out->layer = layer;
    out->primPath = spec;
    out->primBefore = PrimSnapshot::Take(layer, spec);
    const UsdPrim prim = scene.stage->DefinePrim(op.path, op.typeName);
    const bool made =
        prim && prim.AddAppliedSchema(rigExec::SchemaType::RigExecMoverAPI) &&
        prim.AddAppliedSchema(kNodeGraphApi) &&
        prim.CreateRelationship(rigExec::SchemaAttr::rigExecMoves, false)
            .SetTargets({mesh.GetPath().AppendProperty(UsdGeomTokens->points)});
    if (!made) {
        out->primBefore.Restore(layer, spec);
        return Fail(OVRIG_ERROR,
                    "edit: could not define " + op.path.GetString());
    }
    out->primAfter = PrimSnapshot::Take(layer, spec);
    return OVRIG_OK;
}

// Declares op.path, an attribute, in the edit target. The change is the
// attribute's own spec, so undo takes away only what this added.
ovrig_status_t
ApplyCreateAttribute(ovrig_scene &scene, const PendingOp &op,
                     const SdfLayerHandle &layer, const SdfPath &spec,
                     Change *out)
{
    const UsdPrim prim = scene.stage->GetPrimAtPath(op.path.GetPrimPath());
    const SdfValueTypeName type =
        SdfSchema::GetInstance().FindType(op.typeName);
    if (!prim || !type) {
        return Fail(OVRIG_INVALID_ARGUMENT, "edit: cannot declare " +
                                                op.path.GetString() + " as " +
                                                op.typeName.GetString());
    }
    out->prim = true;
    out->layer = layer;
    out->primPath = spec;
    out->primBefore = PrimSnapshot::Take(layer, spec);
    if (!prim.GetAttribute(op.path.GetNameToken()) &&
        !prim.CreateAttribute(op.path.GetNameToken(), type, false)) {
        return Fail(OVRIG_ERROR,
                    "edit: could not declare " + op.path.GetString());
    }
    out->primAfter = PrimSnapshot::Take(layer, spec);
    return OVRIG_OK;
}

// A stage's frame range lives in its root layer's pseudo-root.
ovrig_status_t
ApplyTimeCode(ovrig_scene &scene, const PendingOp &op, Change *out)
{
    const SdfLayerHandle root = scene.stage->GetRootLayer();
    if (!root) {
        return Fail(OVRIG_ERROR, "edit: the stage has no root layer");
    }
    out->field = FieldOpinion{root, SdfPath::AbsoluteRootPath(), op.field};
    out->before = out->field.Read();
    out->field.Write(VtValue(op.values.at(0)));
    out->after = out->field.Read();
    return OVRIG_OK;
}

ovrig_status_t
ApplySetActive(ovrig_scene &scene, const PendingOp &op,
               const SdfLayerHandle &layer, const SdfPath &spec, Change *out)
{
    const UsdPrim prim = scene.stage->GetPrimAtPath(op.path);
    if (!prim) {
        return Fail(OVRIG_NOT_FOUND, "edit: no prim " + op.path.GetString());
    }
    out->field = FieldOpinion{layer, spec, SdfFieldKeys->Active};
    out->before = out->field.Read();
    if (!prim.SetActive(op.active)) {
        return Fail(OVRIG_ERROR,
                    "edit: could not set active on " + op.path.GetString());
    }
    out->after = out->field.Read();
    return OVRIG_OK;
}

ovrig_status_t
ApplyMoveChild(ovrig_scene &scene, const PendingOp &op,
               const SdfLayerHandle &layer, const SdfPath &spec, Change *out)
{
    const UsdPrim parent = scene.stage->GetPrimAtPath(op.path);
    if (!parent) {
        return Fail(OVRIG_NOT_FOUND, "edit: no prim " + op.path.GetString());
    }
    const TfToken child(op.text);
    TfTokenVector order = parent.GetAllChildrenNames();
    const auto moved = std::find(order.begin(), order.end(), child);
    if (moved == order.end()) {
        return Fail(OVRIG_NOT_FOUND,
                    "edit: no child " + op.text + " of " + op.path.GetString());
    }
    order.erase(moved);
    auto at = order.end();
    if (!op.key.IsEmpty()) {
        at = std::find(order.begin(), order.end(), op.key);
        if (at == order.end()) {
            return Fail(OVRIG_NOT_FOUND, "edit: no child " +
                                             op.key.GetString() + " of " +
                                             op.path.GetString());
        }
        if (op.append) {
            ++at;
        }
    }
    order.insert(at, child);
    out->field = FieldOpinion{layer, spec, SdfFieldKeys->PrimOrder};
    out->before = out->field.Read();
    if (op.path.IsAbsoluteRootPath()) {
        layer->SetRootPrimOrder(order);
    } else {
        parent.SetChildrenReorder(order);
    }
    if (parent.GetAllChildrenNames() != order) {
        out->field.Write(out->before);
        return Fail(OVRIG_ERROR,
                    "edit: a stronger layer orders the children of " +
                        op.path.GetString() + "; edit that layer to move " +
                        op.text);
    }
    out->after = out->field.Read();
    return OVRIG_OK;
}

ovrig_status_t
ApplyClear(ovrig_scene &scene, const PendingOp &op, const SdfLayerHandle &layer,
           const SdfPath &spec, Change *out)
{
    if (!scene.stage->GetPropertyAtPath(op.path)) {
        return Fail(OVRIG_NOT_FOUND,
                    "edit: no property " + op.path.GetString());
    }
    out->field = FieldOpinion{layer, spec, op.field};
    out->before = out->field.Read();
    if (!out->before.IsEmpty()) {
        layer->EraseField(spec, op.field);
    }
    out->after = out->field.Read();
    return OVRIG_OK;
}

// Erases one field of a layer's spec for the prim, wherever the edit target
// is. An attribute's default and samples are two such operations, either of
// which may be absent; any other opinion must be there to be cleared.
ovrig_status_t
ApplyClearOpinion(ovrig_scene &scene, const PendingOp &op, Change *out)
{
    SdfPath spec;
    if (const UsdPrim prim = scene.stage->GetPrimAtPath(op.path)) {
        for (const SdfPrimSpecHandle &s : prim.GetPrimStack()) {
            if (s->GetLayer() == op.layer) {
                spec = s->GetPath();
                break;
            }
        }
    }
    const std::string where = op.layer ? op.layer->GetDisplayName() : "?";
    if (spec.IsEmpty()) {
        return Fail(OVRIG_NOT_FOUND, "edit: " + where + " has no opinion on " +
                                         op.path.GetString());
    }
    if (op.opinion != OVRIG_OPINION_METADATA) {
        spec = spec.AppendProperty(op.key);
        const bool found = op.opinion == OVRIG_OPINION_RELATIONSHIP
                               ? bool(op.layer->GetRelationshipAtPath(spec))
                               : bool(op.layer->GetAttributeAtPath(spec));
        if (!found) {
            return Fail(OVRIG_NOT_FOUND, "edit: " + where + " has no " +
                                             op.key.GetString() + " on " +
                                             op.path.GetString());
        }
    }
    out->field = FieldOpinion{op.layer, spec, op.field};
    out->before = out->field.Read();
    if (out->before.IsEmpty() && op.opinion != OVRIG_OPINION_ATTRIBUTE) {
        return Fail(OVRIG_NOT_FOUND, "edit: " + where + " has no " +
                                         op.field.GetString() + " opinion on " +
                                         op.path.GetString());
    }
    if (!out->before.IsEmpty()) {
        op.layer->EraseField(spec, op.field);
    }
    out->after = out->field.Read();
    return OVRIG_OK;
}

// Removes the prim's spec, everything under it too, from one layer of the
// tree, wherever the edit target is: the spec the prim's composition finds
// there. Undone, the spec comes back whole.
ovrig_status_t
ApplyRemoveSpec(ovrig_scene &scene, const PendingOp &op, Change *out)
{
    SdfPath spec;
    if (const UsdPrim prim = scene.stage->GetPrimAtPath(op.path)) {
        for (const SdfPrimSpecHandle &s : prim.GetPrimStack()) {
            if (s->GetLayer() == op.layer) {
                spec = s->GetPath();
                break;
            }
        }
    }
    if (spec.IsEmpty() || !spec.IsPrimPath()) {
        const std::string where = op.layer ? op.layer->GetDisplayName() : "?";
        return Fail(OVRIG_NOT_FOUND, "edit: " + where + " has no spec for " +
                                         op.path.GetString());
    }
    out->prim = true;
    out->layer = op.layer;
    out->primPath = spec;
    out->primBefore = PrimSnapshot::Take(op.layer, spec);
    // A snapshot of nothing, put back, takes the spec away.
    PrimSnapshot().Restore(op.layer, spec);
    out->primAfter = PrimSnapshot::Take(op.layer, spec);
    return OVRIG_OK;
}

// Applies one operation in the edit target and records how to undo it.
// ---- Composition arcs ------------------------------------------------------

const TfToken &
ArcField(ovrig_arc_kind_t kind)
{
    switch (kind) {
    case OVRIG_ARC_PAYLOAD:
        return SdfFieldKeys->Payload;
    case OVRIG_ARC_INHERIT:
        return SdfFieldKeys->InheritPaths;
    case OVRIG_ARC_SPECIALIZE:
        return SdfFieldKeys->Specializes;
    case OVRIG_ARC_VARIANT_SET:
        return SdfFieldKeys->VariantSetNames;
    case OVRIG_ARC_REFERENCE:
    default:
        return SdfFieldKeys->References;
    }
}

template <class T>
SdfListOp<T>
ReadListOp(const SdfLayerHandle &layer, const SdfPath &spec,
           const TfToken &field)
{
    const VtValue value = layer->GetField(spec, field);
    return value.IsHolding<SdfListOp<T>>() ? value.UncheckedGet<SdfListOp<T>>()
                                           : SdfListOp<T>();
}

template <class T>
std::vector<T>
ArmItems(const SdfListOp<T> &op, ovrig_arc_arm_t arm)
{
    switch (arm) {
    case OVRIG_ARC_EXPLICIT:
        return op.IsExplicit() ? op.GetExplicitItems() : std::vector<T>();
    case OVRIG_ARC_PREPEND:
        return op.GetPrependedItems();
    case OVRIG_ARC_APPEND:
        return op.GetAppendedItems();
    case OVRIG_ARC_DELETE:
        return op.GetDeletedItems();
    }
    return {};
}

template <class T>
void
SetArmItems(SdfListOp<T> *op, ovrig_arc_arm_t arm, const std::vector<T> &items)
{
    switch (arm) {
    case OVRIG_ARC_EXPLICIT:
        op->SetExplicitItems(items);
        break;
    case OVRIG_ARC_PREPEND:
        op->SetPrependedItems(items);
        break;
    case OVRIG_ARC_APPEND:
        op->SetAppendedItems(items);
        break;
    case OVRIG_ARC_DELETE:
        op->SetDeletedItems(items);
        break;
    }
}

// A list op that says nothing any more. An empty explicit list still says
// "none", which blocks every weaker arc, so it counts as saying something
// only while it holds items.
template <class T>
bool
SaysNothing(const SdfListOp<T> &op)
{
    return op.IsExplicit() ? op.GetExplicitItems().empty() : !op.HasKeys();
}

// Adds an item stronger or weaker than the ones already there. An explicit
// list stays explicit; otherwise the item goes to the front of the prepends
// or the end of the appends, and leaves the other arms, so it composes once
// and is not deleted.
template <class T>
void
AddItem(const SdfLayerHandle &layer, const SdfPath &spec, const TfToken &field,
        const T &item, bool append)
{
    SdfListOp<T> op = ReadListOp<T>(layer, spec, field);
    auto without = [&](std::vector<T> items) {
        items.erase(std::remove(items.begin(), items.end(), item), items.end());
        return items;
    };
    if (op.IsExplicit()) {
        std::vector<T> items = without(op.GetExplicitItems());
        items.insert(append ? items.end() : items.begin(), item);
        op.SetExplicitItems(items);
    } else {
        std::vector<T> prepended = without(op.GetPrependedItems());
        std::vector<T> appended = without(op.GetAppendedItems());
        if (append) {
            appended.push_back(item);
        } else {
            prepended.insert(prepended.begin(), item);
        }
        op.SetDeletedItems(without(op.GetDeletedItems()));
        op.SetPrependedItems(prepended);
        op.SetAppendedItems(appended);
    }
    layer->SetField(spec, field, VtValue(op));
}

// Removes one item of an arm, or moves it a place within the arm.
template <class T>
ovrig_status_t
EditItem(const SdfLayerHandle &layer, const SdfPath &spec, const TfToken &field,
         const PendingOp &op, const std::string &where)
{
    const VtValue value = layer->GetField(spec, field);
    if (!value.IsHolding<SdfListOp<T>>()) {
        return Fail(OVRIG_NOT_FOUND, "edit: " + where + " has no " +
                                         field.GetString() + " on " +
                                         op.path.GetString());
    }
    SdfListOp<T> listOp = value.UncheckedGet<SdfListOp<T>>();
    std::vector<T> items = ArmItems(listOp, op.arm);
    if (op.index >= items.size()) {
        return Fail(OVRIG_NOT_FOUND, "edit: " + where + " has no such " +
                                         field.GetString() + " item on " +
                                         op.path.GetString());
    }
    if (op.kind == PendingOp::RemoveArc) {
        items.erase(items.begin() + op.index);
    } else {
        const bool edge =
            op.stronger ? op.index == 0 : op.index + 1 == items.size();
        if (edge) {
            return Fail(OVRIG_INVALID_ARGUMENT,
                        std::string("edit: that arc is already the ") +
                            (op.stronger ? "strongest" : "weakest") +
                            " of its kind in " + where);
        }
        std::swap(items[op.index],
                  items[op.stronger ? op.index - 1 : op.index + 1]);
    }
    SetArmItems(&listOp, op.arm, items);
    if (SaysNothing(listOp)) {
        layer->EraseField(spec, field);
    } else {
        layer->SetField(spec, field, VtValue(listOp));
    }
    return OVRIG_OK;
}

ovrig_status_t
ApplyArcItem(ovrig_scene &scene, const PendingOp &op, Change *out)
{
    SdfPath spec;
    if (const UsdPrim prim = scene.stage->GetPrimAtPath(op.path)) {
        for (const SdfPrimSpecHandle &s : prim.GetPrimStack()) {
            if (s->GetLayer() == op.layer) {
                spec = s->GetPath();
                break;
            }
        }
    }
    const std::string where = op.layer ? op.layer->GetDisplayName() : "?";
    if (spec.IsEmpty()) {
        return Fail(OVRIG_NOT_FOUND, "edit: " + where + " has no opinion on " +
                                         op.path.GetString());
    }
    const TfToken &field = ArcField(op.arcKind);
    out->field = FieldOpinion{op.layer, spec, field};
    out->before = out->field.Read();
    ovrig_status_t status = OVRIG_OK;
    switch (op.arcKind) {
    case OVRIG_ARC_REFERENCE:
        status = EditItem<SdfReference>(op.layer, spec, field, op, where);
        break;
    case OVRIG_ARC_PAYLOAD:
        status = EditItem<SdfPayload>(op.layer, spec, field, op, where);
        break;
    case OVRIG_ARC_INHERIT:
    case OVRIG_ARC_SPECIALIZE:
        status = EditItem<SdfPath>(op.layer, spec, field, op, where);
        break;
    case OVRIG_ARC_VARIANT_SET:
        status = EditItem<std::string>(op.layer, spec, field, op, where);
        break;
    }
    out->after = out->field.Read();
    return status;
}

// Adds an arc in the edit target. A field change when the prim already has
// a spec there; otherwise, and for a variant set, which adds specs of its
// own, the whole prim spec is recorded, from the highest one this creates.
ovrig_status_t
ApplyAddArc(const PendingOp &op, const SdfLayerHandle &layer,
            const SdfPath &spec, Change *out)
{
    const TfToken &field = ArcField(op.arcKind);
    const bool created = !layer->GetPrimAtPath(spec);
    if (created || op.arcKind == OVRIG_ARC_VARIANT_SET) {
        SdfPath root = spec;
        while (created && root.GetParentPath() != SdfPath::AbsoluteRootPath() &&
               root.GetParentPath().IsPrimPath() &&
               !layer->GetPrimAtPath(root.GetParentPath())) {
            root = root.GetParentPath();
        }
        out->prim = true;
        out->layer = layer;
        out->primPath = root;
        out->primBefore = PrimSnapshot::Take(layer, root);
    } else {
        out->field = FieldOpinion{layer, spec, field};
        out->before = out->field.Read();
    }
    const SdfPrimSpecHandle primSpec = SdfCreatePrimInLayer(layer, spec);
    if (!primSpec) {
        return Fail(OVRIG_ERROR, "edit: could not make a spec for " +
                                     op.path.GetString() + " in " +
                                     layer->GetDisplayName());
    }
    {
        SdfChangeBlock block;
        switch (op.arcKind) {
        case OVRIG_ARC_REFERENCE:
            AddItem(layer, spec, field,
                    SdfReference(op.asset, op.arcTarget, op.offset), op.append);
            break;
        case OVRIG_ARC_PAYLOAD:
            AddItem(layer, spec, field,
                    SdfPayload(op.asset, op.arcTarget, op.offset), op.append);
            break;
        case OVRIG_ARC_INHERIT:
        case OVRIG_ARC_SPECIALIZE:
            AddItem(layer, spec, field, op.arcTarget, op.append);
            break;
        case OVRIG_ARC_VARIANT_SET: {
            const std::string &name = op.text;
            const SdfVariantSetSpecHandle set =
                SdfVariantSetSpec::New(primSpec, name);
            if (!set) {
                break;
            }
            for (const std::string &variant : op.variants) {
                SdfVariantSpec::New(set, variant);
            }
            AddItem(layer, spec, field, name, op.append);
            primSpec->SetVariantSelection(name, op.variants.front());
            break;
        }
        }
    }
    if (out->prim) {
        out->primAfter = PrimSnapshot::Take(layer, out->primPath);
    } else {
        out->after = out->field.Read();
    }
    if (op.arcKind == OVRIG_ARC_VARIANT_SET &&
        !layer->GetObjectAtPath(
            spec.AppendVariantSelection(op.text, op.variants.front()))) {
        return Fail(OVRIG_ERROR,
                    "edit: could not add the variant set " + op.text);
    }
    return OVRIG_OK;
}

void
Describe(const SdfReference &item, ovrig_scene::ArcRecord *record)
{
    record->asset = item.GetAssetPath();
    record->target = item.GetPrimPath().IsEmpty()
                         ? std::string()
                         : item.GetPrimPath().GetString();
    record->raw.offset = item.GetLayerOffset().GetOffset();
    record->raw.scale = item.GetLayerOffset().GetScale();
}

void
Describe(const SdfPayload &item, ovrig_scene::ArcRecord *record)
{
    record->asset = item.GetAssetPath();
    record->target = item.GetPrimPath().IsEmpty()
                         ? std::string()
                         : item.GetPrimPath().GetString();
    record->raw.offset = item.GetLayerOffset().GetOffset();
    record->raw.scale = item.GetLayerOffset().GetScale();
}

void
Describe(const SdfPath &item, ovrig_scene::ArcRecord *record)
{
    record->target = item.GetString();
}

void
Describe(const std::string &item, ovrig_scene::ArcRecord *record)
{
    record->target = item;
}

template <class T>
void
PushArcs(ovrig_scene &scene, const SdfPrimSpecHandle &spec, uint32_t layer,
         const std::string &layerName, ovrig_arc_kind_t kind)
{
    const SdfListOp<T> op =
        ReadListOp<T>(spec->GetLayer(), spec->GetPath(), ArcField(kind));
    for (const ovrig_arc_arm_t arm : {OVRIG_ARC_EXPLICIT, OVRIG_ARC_PREPEND,
                                      OVRIG_ARC_APPEND, OVRIG_ARC_DELETE}) {
        const std::vector<T> items = ArmItems(op, arm);
        for (size_t i = 0; i < items.size(); ++i) {
            ovrig_scene::ArcRecord record;
            record.layerName = layerName;
            record.raw.layer = layer;
            record.raw.kind = kind;
            record.raw.arm = arm;
            record.raw.index = uint32_t(i);
            record.raw.scale = 1.0;
            Describe(items[i], &record);
            if (kind == OVRIG_ARC_VARIANT_SET) {
                const auto selections = spec->GetVariantSelections();
                const auto it = selections.find(record.target);
                if (it != selections.end()) {
                    record.selection = it->second;
                }
            }
            scene.arcs.push_back(std::move(record));
        }
    }
}

// The arcs a prim's specs author in the layers of the root's tree.
void
ReadArcs(ovrig_scene &scene, const UsdPrim &prim)
{
    scene.RefreshLayers();
    scene.arcs.clear();
    std::set<SdfLayerHandle> seen;
    for (const SdfPrimSpecHandle &spec : prim.GetPrimStack()) {
        const SdfLayerHandle layer = spec->GetLayer();
        const uint32_t index = scene.TreeIndex(layer);
        if (index == UINT32_MAX || !seen.insert(layer).second) {
            continue;
        }
        const std::string &name = scene.layerTree[index].name;
        PushArcs<SdfReference>(scene, spec, index, name, OVRIG_ARC_REFERENCE);
        PushArcs<SdfPayload>(scene, spec, index, name, OVRIG_ARC_PAYLOAD);
        PushArcs<SdfPath>(scene, spec, index, name, OVRIG_ARC_INHERIT);
        PushArcs<SdfPath>(scene, spec, index, name, OVRIG_ARC_SPECIALIZE);
        PushArcs<std::string>(scene, spec, index, name, OVRIG_ARC_VARIANT_SET);
    }
    for (ovrig_scene::ArcRecord &record : scene.arcs) {
        record.raw.layer_name = View(record.layerName);
        record.raw.asset = View(record.asset);
        record.raw.target = View(record.target);
        record.raw.selection = View(record.selection);
    }
}

constexpr size_t kArcTargetLimit = 500;

void
LayerPrimPaths(const SdfPrimSpecHandle &spec, std::vector<std::string> *out)
{
    if (out->size() >= kArcTargetLimit) {
        return;
    }
    out->push_back(spec->GetPath().GetString());
    for (const SdfPrimSpecHandle &child : spec->GetNameChildren()) {
        LayerPrimPaths(child, out);
    }
}

// Prim paths an arc can target: the stage's, or an asset layer's.
ovrig_status_t
ReadArcTargets(ovrig_scene &scene, const std::string &asset, bool classOnly)
{
    scene.arcTargets.clear();
    if (asset.empty()) {
        for (const UsdPrim &prim :
             UsdPrimRange::Stage(scene.stage, UsdPrimAllPrimsPredicate)) {
            if (scene.arcTargets.size() >= kArcTargetLimit) {
                break;
            }
            if (prim.IsPseudoRoot() || (classOnly && !prim.IsAbstract())) {
                continue;
            }
            scene.arcTargets.push_back(prim.GetPath().GetString());
        }
        return OVRIG_OK;
    }
    const SdfLayerHandle anchor = scene.stage->GetEditTarget().GetLayer();
    SdfLayerRefPtr layer;
    {
        // An asset that does not resolve yet is legal to author: say so
        // through the status, not through USD's diagnostics.
        TfErrorMark mark;
        layer = SdfLayer::FindOrOpen(
            anchor ? SdfComputeAssetPathRelativeToLayer(anchor, asset) : asset);
        mark.Clear();
    }
    if (!layer) {
        return Fail(
            OVRIG_NOT_FOUND,
            "ovrig_scene_arc_targets: " + asset + " does not resolve from " +
                (anchor ? anchor->GetDisplayName() : std::string("here")));
    }
    for (const SdfPrimSpecHandle &root : layer->GetRootPrims()) {
        LayerPrimPaths(root, &scene.arcTargets);
    }
    return OVRIG_OK;
}

// Edits an attribute's curve in the edit target. The edit happens on a
// copy of the curve first, so an op that does not apply writes nothing; the
// write is recorded as the attribute's prim spec, or the highest one it
// creates, because a curve of samples is many opinions and an emptied one
// can remove the attribute's spec.
ovrig_status_t
ApplyCurve(ovrig_scene &scene, const PendingOp &op, const SdfLayerHandle &layer,
           const SdfPath &spec, Change *out)
{
    const UsdAttribute attr = scene.stage->GetAttributeAtPath(op.path);
    if (!attr) {
        return Fail(OVRIG_NOT_FOUND,
                    "edit: no attribute " + op.path.GetString());
    }
    if (!ovrig::IsCurveAttribute(attr)) {
        return Fail(OVRIG_INVALID_ARGUMENT,
                    "edit: " + op.path.GetString() +
                        " is not an animatable float, double or half");
    }
    const bool sampled = ovrig::IsSampledCurve(attr);
    if (!sampled && scene.RefusesCurves(layer)) {
        return NoCurveInLive(op.path);
    }
    TsSpline spline = ovrig::CurveSpline(attr);
    const double fallback = ovrig::AttributeNumber(attr, op.curve.time);
    // What the channel shows now, before any key goes.
    const double shown = ovrig::AttributeNumber(attr, scene.time);
    std::string why;
    if (const ovrig_status_t status =
            ovrig::ApplyCurveOp(&spline, sampled, op.curve, fallback, &why)) {
        return Fail(status, "edit: " + op.path.GetString() + " " + why);
    }
    // Every key gone from a curve another layer animates: clearing the
    // edit target's animation would change nothing. Under a weaker layer's
    // curve the channel is left unanimated at the value it shows, authored
    // as the edit target's default, which outranks that curve; under a
    // stronger layer's nothing the edit target holds can.
    bool hold = false;
    if (op.curve.kind == OVRIG_CURVE_DELETE_KEYS && spline.IsEmpty()) {
        const SdfAttributeSpecHandle own = layer->GetAttributeAtPath(spec);
        const bool animates = (own && own->HasSpline()) ||
                              !layer->ListTimeSamplesForPath(spec).empty();
        if (!animates) {
            const UsdResolveTarget stronger =
                attr.GetPrim().MakeResolveTargetStrongerThanEditTarget(
                    scene.stage->GetEditTarget());
            if (UsdAttributeQuery(attr, stronger).HasAuthoredValue() ||
                !std::isfinite(shown)) {
                return Fail(OVRIG_NOT_FOUND,
                            "Nothing deleted: those keys come from another "
                            "layer, not the edit target.");
            }
            hold = true;
        }
    }
    SdfPath root = spec.GetPrimPath();
    while (!layer->GetPrimAtPath(root) &&
           root.GetParentPath() != SdfPath::AbsoluteRootPath() &&
           root.GetParentPath().IsPrimPath() &&
           !layer->GetPrimAtPath(root.GetParentPath())) {
        root = root.GetParentPath();
    }
    out->prim = true;
    out->layer = layer;
    out->primPath = root;
    out->primBefore = PrimSnapshot::Take(layer, root);
    if (hold) {
        VtValue value;
        UsdAttribute writable = attr;
        if (!ToValue(attr.GetTypeName(), &shown, 1, &value) ||
            !writable.Set(value)) {
            return Fail(OVRIG_ERROR, "edit: could not hold the value of " +
                                         op.path.GetString() + " in " +
                                         layer->GetDisplayName());
        }
        out->primAfter = PrimSnapshot::Take(layer, root);
        return OVRIG_OK;
    }
    if (!ovrig::WriteCurve(attr, sampled, spline)) {
        return Fail(OVRIG_ERROR, "edit: could not write the curve of " +
                                     op.path.GetString() + " in " +
                                     layer->GetDisplayName());
    }
    out->primAfter = PrimSnapshot::Take(layer, root);
    return OVRIG_OK;
}

ovrig_status_t
Apply(ovrig_scene &scene, const PendingOp &op, Change *out)
{
    if (op.kind == PendingOp::ClearOpinion) {
        return ApplyClearOpinion(scene, op, out);
    }
    if (op.kind == PendingOp::RemoveSpec) {
        return ApplyRemoveSpec(scene, op, out);
    }
    if (op.kind == PendingOp::TimeCode) {
        return ApplyTimeCode(scene, op, out);
    }
    if (op.kind == PendingOp::RemoveArc || op.kind == PendingOp::MoveArc) {
        return ApplyArcItem(scene, op, out);
    }
    const UsdEditTarget target = scene.stage->GetEditTarget();
    const SdfLayerHandle layer = target.GetLayer();
    if (!layer) {
        return Fail(OVRIG_ERROR, "edit: no edit target layer");
    }
    const SdfPath spec = target.MapToSpecPath(op.path);
    switch (op.kind) {
    case PendingOp::Doubles:
    case PendingOp::String:
        return ApplyValue(scene, op, layer, spec, out);
    case PendingOp::Texts:
        return ApplyTexts(scene, op, layer, spec, out);
    case PendingOp::Elements:
        return ApplyElements(scene, op, layer, spec, out);
    case PendingOp::Targets:
        return ApplyTargets(scene, op, layer, spec, out);
    case PendingOp::Define:
    case PendingOp::Remove:
        return ApplyPrim(scene, op, layer, spec, out);
    case PendingOp::AddOperator:
        return ApplyAddOperator(scene, op, layer, spec, out);
    case PendingOp::CreateAttribute:
        return ApplyCreateAttribute(scene, op, layer, spec, out);
    case PendingOp::SetActive:
        return ApplySetActive(scene, op, layer, spec, out);
    case PendingOp::MoveChild:
        return ApplyMoveChild(scene, op, layer, spec, out);
    case PendingOp::Clear:
        return ApplyClear(scene, op, layer, spec, out);
    case PendingOp::AddArc:
        return ApplyAddArc(op, layer, spec, out);
    case PendingOp::Curve:
        return ApplyCurve(scene, op, layer, spec, out);
    case PendingOp::AnimLayer:
        // A layer's keys and its influence are curves.
        if (scene.RefusesCurves(layer)) {
            return NoCurveInLive(op.path);
        }
        return ApplyAnimLayer(scene, op, layer, out);
    case PendingOp::Weight:
        return ApplyWeight(scene, op, layer, out);
    case PendingOp::SkinWeights:
        return ApplySkinWeights(scene, op, layer, out);
    case PendingOp::Shape:
        return ApplyShape(scene, op, layer, out);
    case PendingOp::Skin:
        return ApplySkin(scene, op, layer, out);
    case PendingOp::Sculpt:
        return ApplySculpt(scene, op, layer, spec, out);
    case PendingOp::Subset:
        return ApplySubset(scene, op, layer, out);
    case PendingOp::ClearOpinion:
    case PendingOp::RemoveSpec:
    case PendingOp::RemoveArc:
    case PendingOp::MoveArc:
    case PendingOp::TimeCode:
        break; // handled above: each names its own layer
    }
    return Fail(OVRIG_INVALID_ARGUMENT, "edit: unknown operation");
}

ovrig_status_t
NeedPath(ovrig_scene_t *scene, ovrig_path_id_t id, SdfPath *out,
         const char *call)
{
    if (!scene) {
        return Fail(OVRIG_INVALID_ARGUMENT, std::string(call) + ": no scene");
    }
    if (!scene->Path(id, out)) {
        return Fail(OVRIG_NOT_FOUND, std::string(call) + ": unknown path id");
    }
    return OVRIG_OK;
}

Rig *
NeedRig(ovrig_scene_t *scene, ovrig_path_id_t root, const char *call,
        bool listOnly = false)
{
    SdfPath path;
    if (NeedPath(scene, root, &path, call) != OVRIG_OK) {
        return nullptr;
    }
    Rig *rig = scene->RigOf(path);
    if (!rig || rig->path != path) {
        Fail(OVRIG_NOT_FOUND, std::string(call) + ": not a rig root");
        return nullptr;
    }
    // The evaluator compiles on its first evaluation; roles and the
    // execution stack read what it compiled, so a rig asked about before
    // anything was posed is evaluated first. The list of movers is read
    // from prim types and the compiled order, neither of which a pose
    // changes: one that is built is given as it is (`listOnly`), and the
    // panels that ask for it in every frame wait for no evaluation.
    if (scene->dirty && !(listOnly && rig->moversBuilt)) {
        scene->Evaluate();
    }
    if (!rig->moversBuilt && !scene->compile) {
        scene->BuildMovers(*rig);
    }
    return rig;
}

ovrig_status_t
CopyIds(const std::vector<ovrig_path_id_t> &ids, ovrig_path_id_t *out,
        uint32_t capacity, uint32_t *out_count)
{
    *out_count = uint32_t(ids.size());
    std::copy_n(ids.begin(), std::min<size_t>(ids.size(), capacity), out);
    return OVRIG_OK;
}

// The schema's own channels, in the order the avar HUD lists them, with
// what each moves. Anything else in a rig namespace is a custom channel.
struct SchemaChannel {
    const char *name;
    ovrig_channel_kind_t kind;
};

const SchemaChannel kSchemaChannels[] = {
    {"avars:tx", OVRIG_CHANNEL_TRANSLATE},
    {"avars:ty", OVRIG_CHANNEL_TRANSLATE},
    {"avars:tz", OVRIG_CHANNEL_TRANSLATE},
    {"avars:rx", OVRIG_CHANNEL_ROTATE},
    {"avars:ry", OVRIG_CHANNEL_ROTATE},
    {"avars:rz", OVRIG_CHANNEL_ROTATE},
    {"avars:rspin", OVRIG_CHANNEL_ROTATE},
    {"avars:sx", OVRIG_CHANNEL_SCALE},
    {"avars:sy", OVRIG_CHANNEL_SCALE},
    {"avars:sz", OVRIG_CHANNEL_SCALE},
    {"avars:rotationOrder", OVRIG_CHANNEL_OTHER},
    {"avars:unitScaleFactor", OVRIG_CHANNEL_OTHER},
    {"avars:rotationSign", OVRIG_CHANNEL_OTHER},
    {"avars:defaultSpace", OVRIG_CHANNEL_OTHER},
};

constexpr size_t kSchemaChannelCount =
    sizeof(kSchemaChannels) / sizeof(kSchemaChannels[0]);

// A channel's place among the schema's channels (kSchemaChannelCount for a
// custom one) and its kind.
size_t
SchemaRank(const std::string &name, ovrig_channel_kind_t *kind)
{
    for (size_t i = 0; i < kSchemaChannelCount; ++i) {
        if (name == kSchemaChannels[i].name) {
            *kind = kSchemaChannels[i].kind;
            return i;
        }
    }
    *kind = OVRIG_CHANNEL_CUSTOM;
    return kSchemaChannelCount;
}

bool
IsRigChannelName(const std::string &name)
{
    static const char *const kPrefixes[] = {
        "avars:", "foot:", "face:", "spaces:"};
    for (const char *prefix : kPrefixes) {
        if (name.compare(0, std::strlen(prefix), prefix) == 0) {
            return true;
        }
    }
    return false;
}

ovrig_channel_type_t
ChannelType(const UsdAttribute &attr)
{
    const SdfValueTypeName type = attr.GetTypeName();
    if (type.IsArray()) {
        return OVRIG_CHANNEL_UNSUPPORTED;
    }
    const TfType t = type.GetType();
    if (t == TfType::Find<double>() || t == TfType::Find<float>()) {
        return OVRIG_CHANNEL_FLOAT;
    }
    if (t == TfType::Find<int>()) {
        return OVRIG_CHANNEL_INT;
    }
    if (t == TfType::Find<bool>()) {
        return OVRIG_CHANNEL_BOOL;
    }
    if (t == TfType::Find<TfToken>()) {
        return OVRIG_CHANNEL_TOKEN;
    }
    if (t == TfType::Find<std::string>()) {
        return OVRIG_CHANNEL_STRING;
    }
    return OVRIG_CHANNEL_UNSUPPORTED;
}

// One number from a value, if it holds exactly one.
bool
OneNumber(const VtValue &value, double *out)
{
    std::vector<double> numbers;
    if (!FromValue(value, &numbers) || numbers.size() != 1 ||
        !std::isfinite(numbers[0])) {
        return false;
    }
    *out = numbers[0];
    return true;
}

// The range a rig dial states for itself: `limits` in its customData, the
// soft range first and the hard one otherwise.
bool
AuthoredLimits(const UsdAttribute &attr, double *low, double *high)
{
    const VtValue limits = attr.GetCustomDataByKey(TfToken("limits"));
    if (!limits.IsHolding<VtDictionary>()) {
        return false;
    }
    const VtDictionary &ranges = limits.UncheckedGet<VtDictionary>();
    for (const char *which : {"soft", "hard"}) {
        const auto range = ranges.find(which);
        if (range == ranges.end() || !range->second.IsHolding<VtDictionary>()) {
            continue;
        }
        const VtDictionary &bounds = range->second.UncheckedGet<VtDictionary>();
        const auto minimum = bounds.find("minimum");
        const auto maximum = bounds.find("maximum");
        double lo = 0.0;
        double hi = 0.0;
        if (minimum != bounds.end() && maximum != bounds.end() &&
            OneNumber(minimum->second, &lo) &&
            OneNumber(maximum->second, &hi) && hi > lo) {
            *low = lo;
            *high = hi;
            return true;
        }
    }
    return false;
}

// What reset writes: the schema fallback, else the authored default, else
// the kind's rest value.
double
FallbackValue(const UsdPrim &prim, const UsdAttribute &attr,
              ovrig_channel_kind_t kind)
{
    VtValue value;
    double number = 0.0;
    const UsdPrimDefinition::Attribute schema =
        prim.GetPrimDefinition().GetAttributeDefinition(attr.GetName());
    if (schema && schema.GetFallbackValue(&value) &&
        OneNumber(value, &number)) {
        return number;
    }
    if (attr.Get(&value, UsdTimeCode::Default()) && OneNumber(value, &number)) {
        return number;
    }
    return kind == OVRIG_CHANNEL_SCALE ? 1.0 : 0.0;
}

// The stage's linear unit as a short label.
std::string
UnitLabel(double metersPerUnit)
{
    static const std::pair<double, const char *> kUnits[] = {{1.0, "m"},
                                                             {0.01, "cm"},
                                                             {0.001, "mm"},
                                                             {0.0254, "in"},
                                                             {0.3048, "ft"}};
    for (const auto &unit : kUnits) {
        if (std::fabs(metersPerUnit - unit.first) <= 1e-6 * unit.first) {
            return unit.second;
        }
    }
    return "units";
}

// An attribute an animator poses: in a rig namespace and not a config
// channel. Whether a mover drives it is checked separately.
bool
IsPoseChannelName(const std::string &name)
{
    static const char *const kPrefixes[] = {
        "avars:", "foot:", "face:", "spaces:"};
    static const char *const kConfig[] = {
        "avars:rotationOrder", "avars:rotationSign", "avars:unitScaleFactor",
        "avars:defaultSpace"};
    bool rig = false;
    for (const char *prefix : kPrefixes) {
        rig = rig || name.compare(0, std::strlen(prefix), prefix) == 0;
    }
    if (!rig) {
        return false;
    }
    for (const char *config : kConfig) {
        if (name == config) {
            return false;
        }
    }
    return true;
}

} // namespace

namespace {

const TfToken &
InterpolatorType()
{
    static const TfToken type("RigExecPoseInterpolator");
    return type;
}

const TfToken &
PoseType()
{
    static const TfToken type("RigExecPose");
    return type;
}

bool
EnabledOf(const UsdPrim &prim)
{
    bool enabled = true;
    if (UsdAttribute attr = prim.GetAttribute(TfToken("inputs:enabled"))) {
        attr.Get(&enabled);
    }
    return enabled;
}

bool
IsNeutral(const UsdPrim &pose)
{
    return pose.GetName() == TfToken("neutral");
}

// The neutral first, then by name: the order the shape editor lists poses.
std::vector<UsdPrim>
PosesOf(const UsdPrim &interpolator)
{
    std::vector<UsdPrim> poses;
    for (const UsdPrim &child : interpolator.GetChildren()) {
        if (child.GetTypeName() == PoseType()) {
            poses.push_back(child);
        }
    }
    std::stable_sort(
        poses.begin(), poses.end(), [](const UsdPrim &a, const UsdPrim &b) {
            const bool an = IsNeutral(a), bn = IsNeutral(b);
            if (an != bn) {
                return an;
            }
            return a.GetName().GetString() < b.GetName().GetString();
        });
    return poses;
}

} // namespace

extern "C" {

ovrig_str_t
ovrig_scene_last_error(void)
try {
    return View(tLastError);
}
OVRIG_GUARD

ovrig_status_t
ovrig_scene_open(const ovrig_scene_desc_t *desc, ovrig_scene_t **out_scene)
try {
    if (!desc || !out_scene || !desc->root_layer.data ||
        desc->root_layer.size == 0) {
        return Fail(OVRIG_INVALID_ARGUMENT,
                    "ovrig_scene_open: missing root layer");
    }
    *out_scene = nullptr;
    if (desc->abi_version != OVRIG_ABI_VERSION) {
        return Fail(OVRIG_ABI_MISMATCH,
                    "ovrig_scene_open: ABI version mismatch");
    }
#ifdef RIGEXEC_SCHEMA_RESOURCE_DIR
    // A build-tree run finds RigExec's schema here; an install finds it on
    // PXR_PLUGINPATH_NAME. Registering twice is harmless.
    if (TfIsDir(RIGEXEC_SCHEMA_RESOURCE_DIR)) {
        PlugRegistry::GetInstance().RegisterPlugins(
            RIGEXEC_SCHEMA_RESOURCE_DIR);
    }
#endif
    ovrig::RegisterLivePlugin();
    const std::string path = Text(desc->root_layer);
    UsdStageRefPtr stage = UsdStage::Open(
        path, desc->load_payloads ? UsdStage::LoadAll : UsdStage::LoadNone);
    if (!stage) {
        return Fail(OVRIG_NOT_FOUND, "ovrig_scene_open: cannot open " + path);
    }
    auto scene = std::make_unique<ovrig_scene>();
    scene->stage = stage;
    scene->keptEdit = std::make_unique<rigExec::RigExecKeptEdit>(stage);
    if (stage->HasAuthoredTimeCodeRange()) {
        scene->time = stage->GetStartTimeCode();
    }
    scene->FindRigs();
    scene->RefreshLayers();
    scene->noticeKey = TfNotice::Register(TfCreateWeakPtr(scene.get()),
                                          &ovrig_scene::OnObjectsChanged,
                                          UsdStageWeakPtr(stage));
    scene->layersKey = TfNotice::Register(TfCreateWeakPtr(scene.get()),
                                          &ovrig_scene::OnLayersChanged);
    // Ownership passes to the caller until ovrig_scene_close.
    *out_scene = scene.release();
    return OVRIG_OK;
}
OVRIG_GUARD

extern "C++" {
namespace {

// The LayerLock for work that is long and can be left between its steps.
// Whoever waits for the lock meanwhile has it after a few milliseconds.
class LockInTurns {
public:
    // Between two steps: lets others have it if they may have waited a while.
    void Turn()
    {
        using namespace std::chrono;
        if (steady_clock::now() - _since < milliseconds(5)) {
            return;
        }
        _lock.reset();
        // To yield is not enough: this thread would have it again before one
        // that waits has woken.
        std::this_thread::sleep_for(milliseconds(1));
        _lock.emplace(ovrig::LayerLock::Now{});
        _since = steady_clock::now();
    }

private:
    std::optional<ovrig::LayerLock> _lock{ovrig::LayerLock::Now{}};
    std::chrono::steady_clock::time_point _since =
        std::chrono::steady_clock::now();
};

} // namespace
} // extern "C++"

void
ovrig_scene_close(ovrig_scene_t *scene)
try {
    std::unique_ptr<ovrig_scene> owned(scene);
    if (owned) {
        // Both are waited for here and not under the lock, which other scenes
        // and the shape in hand wait for.
        owned->warmer.Stop();
        owned->compile.reset();
        TfNotice::Revoke(owned->noticeKey);
        TfNotice::Revoke(owned->layersKey);
        // Freeing the rigs' programs and the frames kept of them is most of
        // what closing a character takes. They go last, once the lock is let
        // go: what the rigs have of the stage they let go of under it, and
        // frames have nothing of it. All else closes under the lock, and so
        // does what comes to be part of a scene unless it is named here.
        std::vector<std::unique_ptr<rigExec::RigExecRigEvaluator>> rigs;
        std::vector<rigExec::RigExecSharedFrame> frames;
        std::unique_ptr<ovrig_scene::Compile> compiled;
        std::optional<ovrig::Warmer> warmed;
        {
            LockInTurns lock;
            ovrig::LeaveLive(owned->stage, owned->live);
            for (Rig &rig : owned->rigs) {
                if (rig.evaluator) {
                    rig.evaluator->ReleaseStage();
                    rigs.push_back(std::move(rig.evaluator));
                }
                frames.push_back(std::move(rig.frame));
            }
            compiled = std::move(owned->compiled);
            warmed.emplace(std::move(owned->warmer));
            lock.Turn();
            owned->keptEdit.reset();
            lock.Turn();
            // The layers outlast the stage here, to go one by one.
            owned->stage.Reset();
            lock.Turn();
            for (ovrig_scene::LayerEntry &entry : owned->layerTree) {
                entry.layer.Reset();
                lock.Turn();
            }
            owned.reset();
            lock.Turn();
            ovrig::CloseShapes(); // its private stage among them
        }
        // The last scene may be closed for the process to end.
        ovrig::AwaitFreed();
    }
}
OVRIG_GUARD_VOID

ovrig_status_t
ovrig_scene_ready_edits(ovrig_scene_t *scene)
try {
    if (!scene) {
        return Fail(OVRIG_INVALID_ARGUMENT, "ovrig_scene_ready_edits: null");
    }
    const ovrig::LayerLock lock(ovrig::LayerLock::Now{});
    scene->keptEdit->Ready();
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_scene_path_id(ovrig_scene_t *scene, ovrig_str_t path_text,
                    ovrig_path_id_t *out_id)
try {
    if (!scene || !out_id || !path_text.data || path_text.size == 0 ||
        path_text.data[0] != '/') {
        return Fail(OVRIG_INVALID_ARGUMENT,
                    "ovrig_scene_path_id: not an absolute path");
    }
    *out_id = scene->Intern(Text(path_text));
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_scene_path_text(ovrig_scene_t *scene, ovrig_path_id_t id,
                      ovrig_str_t *out_text)
try {
    if (!scene || !out_text) {
        return Fail(OVRIG_INVALID_ARGUMENT, "ovrig_scene_path_text: null");
    }
    if (id == OVRIG_INVALID_PATH_ID || id > scene->texts.size()) {
        return Fail(OVRIG_NOT_FOUND, "ovrig_scene_path_text: unknown id");
    }
    *out_text = View(scene->texts[id - 1]);
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_scene_time_range(ovrig_scene_t *scene, ovrig_time_range_t *out_range)
try {
    if (!scene || !out_range) {
        return Fail(OVRIG_INVALID_ARGUMENT, "ovrig_scene_time_range: null");
    }
    const UsdStageRefPtr &stage = scene->stage;
    const bool authored = stage->HasAuthoredTimeCodeRange();
    out_range->start = authored ? stage->GetStartTimeCode() : 1.0;
    out_range->end = authored ? stage->GetEndTimeCode() : 1.0;
    out_range->frames_per_second = stage->GetTimeCodesPerSecond();
    return OVRIG_OK;
}
OVRIG_GUARD

extern "C++" {
namespace {

// What `attr` reads at `time` once `value` is keyed on it at `keyTime`, as
// ApplyValue keys it: on its spline, else as a time sample. A key made away
// from `holdTime`, the playhead, comes with one there that holds what the
// attribute reads now, so the pose being looked at stays as it is.
double
KeyedNumberAt(const UsdAttribute &attr, double keyTime, double value,
              double time, double holdTime)
{
    if (time == keyTime) {
        return value;
    }
    const bool hold = std::isfinite(holdTime) && holdTime != keyTime;
    const UsdResolveInfoSource source = attr.GetResolveInfo().GetSource();
    if (source == UsdResolveInfoSourceSpline && ovrig::IsCurveAttribute(attr)) {
        TsSpline spline = ovrig::CurveSpline(attr);
        if (hold) {
            const double held = ovrig::CurveValue(spline, holdTime);
            if (!std::isnan(held)) {
                ovrig::AuthorKey(&spline, holdTime, held);
            }
        }
        ovrig::AuthorKey(&spline, keyTime, value);
        const double keyed = ovrig::CurveValue(spline, time);
        return std::isnan(keyed) ? value : keyed;
    }
    // The samples either side of `time`, the new ones among them. An
    // attribute with a default alone has only the new ones.
    std::vector<double> times;
    if (source == UsdResolveInfoSourceTimeSamples ||
        source == UsdResolveInfoSourceValueClips) {
        attr.GetTimeSamples(&times);
    }
    times.push_back(keyTime);
    if (hold) {
        times.push_back(holdTime);
    }
    double lower = std::numeric_limits<double>::quiet_NaN();
    double upper = std::numeric_limits<double>::quiet_NaN();
    for (const double t : times) {
        if (t <= time && !(lower >= t)) {
            lower = t;
        }
        if (t >= time && !(upper <= t)) {
            upper = t;
        }
    }
    const auto at = [&](double t) {
        const double held =
            t == keyTime ? value : ovrig::AttributeNumber(attr, t);
        return std::isnan(held) ? value : held;
    };
    if (std::isnan(lower)) {
        return at(upper);
    }
    if (std::isnan(upper) || upper == lower ||
        attr.GetStage()->GetInterpolationType() == UsdInterpolationTypeHeld) {
        return at(lower);
    }
    const double u = (time - lower) / (upper - lower);
    return at(lower) + (at(upper) - at(lower)) * u;
}

// The overrides as keying them at `keyTime` leaves them at `time`. A
// one-number override goes through its attribute's curve, or through the
// animation layer mover that would take the key; one that would not be
// keyed, or would need a mover made first, is left out. A key away from
// the scene's time holds what is there (see KeyedNumberAt).
std::map<SdfPath, std::vector<double>>
KeyedOverrides(ovrig_scene &scene, double keyTime, double time)
{
    std::map<SdfPath, std::vector<double>> keyed;
    for (const auto &entry : scene.overrides) {
        const UsdAttribute attr = scene.stage->GetAttributeAtPath(entry.first);
        if (!attr || entry.second.size() != 1) {
            keyed.insert(entry);
            continue;
        }
        const double value = entry.second[0];
        ovrig::LayerKey key;
        std::string why;
        const ovrig::LayerKeyPlan plan =
            ovrig::PlanLayerKey(attr, keyTime, value, &key, &why);
        if (plan == ovrig::LayerKeyPlan::Unlayered) {
            keyed[entry.first] = {
                KeyedNumberAt(attr, keyTime, value, time, scene.time)};
        } else if (plan == ovrig::LayerKeyPlan::Planned && key.mover &&
                   !key.keys.empty()) {
            const SdfPath path =
                key.moverPath.AppendProperty(TfToken("inputs:value"));
            if (const UsdAttribute mover =
                    scene.stage->GetAttributeAtPath(path)) {
                keyed[path] = {KeyedNumberAt(
                    mover, keyTime, key.keys.back().second, time, scene.time)};
            }
        }
    }
    return keyed;
}

// The values to hold, by the attributes the rigs read them from.
ovrig_status_t
OverrideSet(ovrig_scene &scene, const ovrig_value_override_t *overrides,
            uint32_t count, std::map<SdfPath, std::vector<double>> *out)
{
    for (uint32_t i = 0; i < count; ++i) {
        SdfPath path;
        if (!scene.Path(overrides[i].attribute, &path) ||
            !path.IsPropertyPath()) {
            return Fail(OVRIG_NOT_FOUND,
                        "ovrig_scene_set_overrides: not an attribute id");
        }
        if (overrides[i].value_count && !overrides[i].values) {
            return Fail(OVRIG_INVALID_ARGUMENT,
                        "ovrig_scene_set_overrides: count without values");
        }
        // A proxy avar is previewed at its source, which the rig reads.
        path = scene.Authoritative(path);
        (*out)[path].assign(overrides[i].values,
                            overrides[i].values + overrides[i].value_count);
    }
    return OVRIG_OK;
}

// Gives the rigs the overrides as the scene time shows them.
ovrig_status_t
ApplySceneOverrides(ovrig_scene &scene)
{
    if (std::isnan(scene.overrideKey) || scene.overrides.empty()) {
        return scene.ApplyOverrides(scene.overrides, scene.time);
    }
    return scene.ApplyOverrides(
        KeyedOverrides(scene, scene.overrideKey, scene.time), scene.time);
}

} // namespace
} // extern "C++"

ovrig_status_t
ovrig_scene_set_time(ovrig_scene_t *scene, double time)
try {
    if (!scene || !std::isfinite(time)) {
        return Fail(OVRIG_INVALID_ARGUMENT,
                    "ovrig_scene_set_time: no scene or not a finite time");
    }
    if (time != scene->time) {
        scene->time = time;
        scene->dirty = true;
        const bool keyed =
            !scene->overrides.empty() && !std::isnan(scene->overrideKey);
        if (keyed || !scene->curvePreviews.empty()) {
            return ApplySceneOverrides(*scene);
        }
    }
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_scene_acquire_pose(ovrig_scene_t *scene, ovrig_pose_packet_t *out_packet)
try {
    if (!scene || !out_packet) {
        return Fail(OVRIG_INVALID_ARGUMENT, "ovrig_scene_acquire_pose: null");
    }
    if (scene->dirty) {
        scene->Evaluate();
    }
    if (scene->generation == scene->acquired) {
        return OVRIG_PENDING;
    }
    scene->acquired = scene->generation;
    *out_packet = ovrig_pose_packet_t{};
    out_packet->generation = scene->generation;
    out_packet->time = scene->packetTime;
    out_packet->xform_count = uint32_t(scene->xformPrims.size());
    out_packet->xform_prims = scene->xformPrims.data();
    out_packet->xform_matrices = scene->xformMatrices.data();
    out_packet->points_count = uint32_t(scene->pointSpans.size());
    out_packet->points = scene->pointSpans.data();
    out_packet->primvar_count = uint32_t(scene->primvarSpans.size());
    out_packet->primvars = scene->primvarSpans.data();
    return OVRIG_OK;
}
OVRIG_GUARD

void
ovrig_scene_release_pose(ovrig_scene_t *, const ovrig_pose_packet_t *)
try {
    // The scene keeps the storage until it evaluates again.
}
OVRIG_GUARD_VOID

extern "C++" {
namespace {

// The points a mover moves first.
UsdAttribute
MovedPoints(const UsdPrim &mover)
{
    static const TfToken kMoves("rigExec:moves");
    SdfPathVector moves;
    if (const UsdRelationship rel = mover.GetRelationship(kMoves)) {
        rel.GetTargets(&moves);
    }
    return moves.empty() ? UsdAttribute()
                         : mover.GetStage()->GetAttributeAtPath(moves[0]);
}

// What is wrong with the skin `mover`, and with how many of its points.
std::pair<ovrig_rig_fault_t, uint32_t>
SkinFault(const UsdPrim &mover, double time)
{
    static const TfToken kWeights("rigExec:jointWeights"),
        kJoints("rigExec:jointIndices"), kSize("rigExec:elementSize"),
        kInfluences("rigExec:influences");
    VtFloatArray weights;
    VtIntArray joints;
    int size = 1;
    const UsdAttribute attr = mover.GetAttribute(kWeights);
    if (!attr || !attr.Get(&weights, time)) {
        return {OVRIG_RIG_FAULT_OTHER, 0};
    }
    if (const UsdAttribute of = mover.GetAttribute(kSize)) {
        of.Get(&size, time);
    }
    const auto points = [size](const auto &values, const auto &bad) {
        const size_t row = size_t(std::max(size, 1));
        uint32_t count = 0;
        for (size_t at = 0; at < values.size(); at += row) {
            const auto begin = values.cbegin() + at;
            const size_t n = std::min(row, values.size() - at);
            count += std::any_of(begin, begin + n, bad);
        }
        return count;
    };
    if (const uint32_t n = points(weights, [](float w) {
            return !std::isfinite(w) || w < -1e-6f;
        })) {
        return {OVRIG_RIG_FAULT_SKIN_WEIGHTS, n};
    }
    SdfPathVector influences;
    if (const UsdRelationship rel = mover.GetRelationship(kInfluences)) {
        rel.GetTargets(&influences);
    }
    if (const UsdAttribute of = mover.GetAttribute(kJoints)) {
        of.Get(&joints, time);
    }
    const int count = int(influences.size());
    if (const uint32_t n = points(
            joints, [count](int joint) { return joint < 0 || joint >= count; })) {
        return {OVRIG_RIG_FAULT_SKIN_JOINTS, n};
    }
    VtVec3fArray rest;
    const UsdAttribute moved = MovedPoints(mover);
    if (moved && moved.Get(&rest, time) &&
        (joints.size() != weights.size() || size < 1 ||
         weights.size() != rest.size() * size_t(size))) {
        return {OVRIG_RIG_FAULT_SKIN_COUNT, 0};
    }
    return {OVRIG_RIG_FAULT_OTHER, 0};
}

bool
IsSkin(const UsdPrim &prim)
{
    static const TfToken kSkin("RigExecSkinMover"),
        kLayered("RigExecLayeredSkinMover");
    return prim && (prim.GetTypeName() == kSkin ||
                    prim.GetTypeName() == kLayered);
}

void
FindBadRig(ovrig_scene_t &scene)
{
    ovrig_bad_rig_t &bad = scene.badRig;
    bad = {};
    const auto of = [&](const Rig &rig, const UsdPrim &skin) {
        const auto [fault, points] = SkinFault(skin, scene.packetTime);
        const UsdAttribute moved = MovedPoints(skin);
        bad.rig = scene.InternPath(rig.path);
        bad.fault = fault;
        bad.point_count = points;
        bad.mesh = moved ? scene.InternPath(moved.GetPrimPath()) : 0;
        return fault != OVRIG_RIG_FAULT_OTHER;
    };
    for (const Rig &rig : scene.rigs) {
        if (rig.frame) {
            continue;
        }
        const UsdPrim root = scene.stage->GetPrimAtPath(rig.path);
        for (const UsdPrim &prim : root ? UsdPrimRange(root) : UsdPrimRange()) {
            if (IsSkin(prim) && of(rig, prim)) {
                break;
            }
        }
        if (bad.fault == OVRIG_RIG_FAULT_OTHER) {
            bad = {};
            bad.rig = scene.InternPath(rig.path);
        }
        bad.stands = true;
        scene.badRigReason = rig.problems;
        return;
    }
    const auto leftOut = [&](const SdfPath &path) {
        return std::any_of(
            scene.rigs.begin(), scene.rigs.end(), [&](const Rig &rig) {
                return rig.evaluator->GetSkippedOperations().count(path) > 0;
            });
    };
    for (auto it = scene.neverRan.begin(); it != scene.neverRan.end();) {
        it = leftOut(*it) ? std::next(it) : scene.neverRan.erase(it);
    }
    for (const Rig &rig : scene.rigs) {
        for (const auto &[path, reason] :
             rig.evaluator->GetSkippedOperations()) {
            const UsdPrim prim = scene.stage->GetPrimAtPath(path);
            if (bad.rig || !prim ||
                (!IsSkin(prim) && scene.neverRan.count(path))) {
                continue;
            }
            if (IsSkin(prim)) {
                of(rig, prim);
            } else {
                bad.rig = scene.InternPath(rig.path);
                bad.fault = OVRIG_RIG_FAULT_MOVER;
                bad.mesh = scene.InternPath(path);
            }
            scene.badRigReason = reason;
        }
    }
}

} // namespace
} // extern "C++"

ovrig_status_t
ovrig_scene_bad_rig(ovrig_scene_t *scene, ovrig_bad_rig_t *out_rig)
try {
    if (!scene || !out_rig) {
        return Fail(OVRIG_INVALID_ARGUMENT, "ovrig_scene_bad_rig: null");
    }
    // The thread that compiles has the evaluators.
    if (scene->badRigOf != scene->generation && !scene->compile) {
        scene->badRigOf = scene->generation;
        FindBadRig(*scene);
    }
    if (!scene->badRig.rig) {
        return OVRIG_NOT_FOUND;
    }
    *out_rig = scene->badRig;
    out_rig->reason = View(scene->badRigReason);
    return OVRIG_OK;
}
OVRIG_GUARD

namespace {

// Evaluates at `time` into the scene's other packet and puts the displayed
// one back as it was.
void
EvaluateAside(ovrig_scene_t *scene, double time,
              ovrig_pose_packet_t *out_packet)
{
    // Evaluate fills the displayed packet, so that one steps aside and
    // everything Evaluate moves is put back after.
    std::vector<std::pair<rigExec::RigExecSharedFrame, GfMatrix4d>> shown;
    shown.reserve(scene->rigs.size());
    for (const Rig &rig : scene->rigs) {
        shown.emplace_back(rig.frame, rig.assetToWorld);
    }
    const double shownTime = scene->time;
    const double shownPacketTime = scene->packetTime;
    const ovrig_generation_t generation = scene->generation;
    const auto frames = scene->frames;
    const std::string lastError = tLastError;

    scene->SwapPacket(&scene->other);
    scene->time = time;
    scene->Evaluate();
    scene->SwapPacket(&scene->other);

    for (size_t i = 0; i < scene->rigs.size(); ++i) {
        scene->rigs[i].frame = shown[i].first;
        scene->rigs[i].assetToWorld = shown[i].second;
    }
    scene->time = shownTime;
    scene->packetTime = shownPacketTime;
    scene->generation = generation;
    scene->frames = frames;
    scene->dirty = false;
    tLastError = lastError;

    const ovrig_scene::Packet &other = scene->other;
    *out_packet = ovrig_pose_packet_t{};
    out_packet->time = time;
    out_packet->xform_count = uint32_t(other.xformPrims.size());
    out_packet->xform_prims = other.xformPrims.data();
    out_packet->xform_matrices = other.xformMatrices.data();
    out_packet->points_count = uint32_t(other.pointSpans.size());
    out_packet->points = other.pointSpans.data();
    out_packet->primvar_count = uint32_t(other.primvarSpans.size());
    out_packet->primvars = other.primvarSpans.data();
}

} // namespace

ovrig_status_t
ovrig_scene_pose_keyed(ovrig_scene_t *scene, double time, double key_time,
                       ovrig_pose_packet_t *out_packet)
try {
    if (!scene || !out_packet) {
        return Fail(OVRIG_INVALID_ARGUMENT, "ovrig_scene_pose_keyed: null");
    }
    if (scene->compile) {
        return Fail(OVRIG_PENDING, "the rig is being compiled");
    }
    if (scene->dirty) {
        scene->Evaluate();
    }
    // The scene's own key time comes first: the overrides are keyed there.
    const double key =
        std::isnan(scene->overrideKey) ? key_time : scene->overrideKey;
    const bool held = std::isnan(key) || scene->overrides.empty();
    if (held && scene->curvePreviews.empty()) {
        EvaluateAside(scene, time, out_packet);
        return OVRIG_OK;
    }
    // The rigs take the set as it is at `time` for this one evaluation. The
    // displayed pose was made under the set they get back, so it stays
    // good.
    const ovrig_status_t status = scene->ApplyOverrides(
        held ? scene->overrides : KeyedOverrides(*scene, key, time), time);
    if (status == OVRIG_OK) {
        EvaluateAside(scene, time, out_packet);
    }
    const ovrig_status_t restored = ApplySceneOverrides(*scene);
    scene->dirty = restored != OVRIG_OK;
    return status != OVRIG_OK ? status : restored;
}
OVRIG_GUARD

ovrig_status_t
ovrig_scene_pose_at(ovrig_scene_t *scene, double time,
                    ovrig_pose_packet_t *out_packet)
try {
    return ovrig_scene_pose_keyed(
        scene, time, std::numeric_limits<double>::quiet_NaN(), out_packet);
}
OVRIG_GUARD

ovrig_status_t
ovrig_scene_ghost_layer(ovrig_scene_t *scene, const float *rgba, uint32_t count,
                        ovrig_str_t *out_text, ovrig_path_id_t *out_meshes,
                        uint32_t capacity, uint32_t *out_count)
try {
    if (!scene || !out_text || !out_count || (count && !rgba) ||
        (capacity && !out_meshes)) {
        return Fail(OVRIG_INVALID_ARGUMENT, "ovrig_scene_ghost_layer: null");
    }
    if (scene->dirty) {
        scene->Evaluate();
    }
    const UsdTimeCode time(scene->packetTime);
    UsdGeomXformCache xforms{time};
    std::ostringstream text;
    text.precision(17);
    text << "#usda 1.0\n(\n    defaultPrim = \"Ghosts\"\n)\n\n"
         << "def Scope \"Ghosts\"\n{\n    class \"proto\"\n    {\n";
    uint32_t meshes = 0;
    for (const ovrig_points_span_t &span : scene->pointSpans) {
        SdfPath path;
        if (!scene->Path(span.prim, &path)) {
            continue;
        }
        const UsdGeomMesh mesh(scene->stage->GetPrimAtPath(path));
        VtIntArray counts, indices;
        if (!mesh || !mesh.GetFaceVertexCountsAttr().Get(&counts, time) ||
            !mesh.GetFaceVertexIndicesAttr().Get(&indices, time)) {
            continue;
        }
        TfToken scheme = UsdGeomTokens->none;
        mesh.GetSubdivisionSchemeAttr().Get(&scheme);
        text << "        def Mesh \"m" << meshes << "\"\n        {\n"
             << "            int[] faceVertexCounts = [";
        for (size_t i = 0; i < counts.size(); ++i) {
            text << (i ? "," : "") << counts[i];
        }
        text << "]\n            int[] faceVertexIndices = [";
        for (size_t i = 0; i < indices.size(); ++i) {
            text << (i ? "," : "") << indices[i];
        }
        text << "]\n            point3f[] points = [";
        for (uint32_t i = 0; i < span.point_count; ++i) {
            text << (i ? "," : "") << "(0,0,0)";
        }
        text << "]\n            uniform token subdivisionScheme = \""
             << scheme.GetString() << "\"\n"
             << "            uniform bool doubleSided = 1\n"
             << "            bool primvars:doNotCastShadows = 1\n"
             << "            matrix4d xformOp:transform = "
             << xforms.GetLocalToWorldTransform(mesh.GetPrim()) << "\n"
             << "            uniform token[] xformOpOrder = "
                "[\"xformOp:transform\"]\n        }\n";
        if (meshes < capacity) {
            out_meshes[meshes] = span.prim;
        }
        ++meshes;
    }
    text << "    }\n";
    for (uint32_t ghost = 0; ghost < count; ++ghost) {
        const float *tint = rgba + 4 * ghost;
        const std::string root = "/Ghosts/g" + std::to_string(ghost);
        text << "    def Xform \"g" << ghost << "\"\n    {\n"
             << "        def Material \"tint\"\n        {\n"
             << "            token outputs:surface.connect = <" << root
             << "/tint/surface.outputs:surface>\n"
             << "            def Shader \"surface\"\n            {\n"
             << "                uniform token info:id = "
                "\"UsdPreviewSurface\"\n"
             << "                color3f inputs:diffuseColor = (" << tint[0]
             << ", " << tint[1] << ", " << tint[2] << ")\n"
             << "                float inputs:opacity = " << tint[3] << "\n"
             << "                float inputs:roughness = 1\n"
             << "                float inputs:ior = 1\n"
             << "                int inputs:useSpecularWorkflow = 1\n"
             << "                color3f inputs:specularColor = (0, 0, 0)\n"
             << "                token outputs:surface\n            }\n"
             << "        }\n";
        for (uint32_t mesh = 0; mesh < meshes; ++mesh) {
            text << "        def \"m" << mesh
                 << "\" (\n            references = </Ghosts/proto/m" << mesh
                 << ">\n        )\n        {\n"
                 << "            rel material:binding = <" << root
                 << "/tint>\n        }\n";
        }
        text << "    }\n";
    }
    text << "}\n";
    scene->ghostText = text.str();
    *out_text = ovrig_str_t{scene->ghostText.data(), scene->ghostText.size()};
    *out_count = meshes;
    return OVRIG_OK;
}
OVRIG_GUARD

namespace {

// The mover prim and the span of the mesh it weights in the newest packet.
ovrig_status_t
WeightedMover(ovrig_scene_t *scene, ovrig_path_id_t mover, const char *call,
              UsdPrim *out_mover, const ovrig_points_span_t **out_span)
{
    SdfPath path;
    if (const ovrig_status_t s = NeedPath(scene, mover, &path, call)) {
        return s;
    }
    *out_mover = scene->stage->GetPrimAtPath(path);
    const SdfPath target =
        *out_mover ? ovrig::MoverWeightTarget(*out_mover) : SdfPath();
    if (target.IsEmpty() || !scene->RigOf(path)) {
        return Fail(OVRIG_NOT_FOUND, std::string(call) + ": " +
                                         path.GetString() +
                                         " is not a mover of points");
    }
    if (scene->dirty) {
        scene->Evaluate();
    }
    const ovrig_path_id_t mesh = scene->InternPath(target.GetPrimPath());
    *out_span = nullptr;
    for (const ovrig_points_span_t &span : scene->pointSpans) {
        if (span.prim == mesh) {
            *out_span = &span;
        }
    }
    return OVRIG_OK;
}

ovrig_status_t
GiveWeights(const std::vector<float> &weights, float *out, uint32_t capacity,
            uint32_t *out_count)
{
    *out_count = uint32_t(weights.size());
    std::copy_n(weights.begin(), std::min<size_t>(weights.size(), capacity),
                out);
    return OVRIG_OK;
}

} // namespace

ovrig_status_t
ovrig_scene_weight_tree(ovrig_scene_t *scene, ovrig_path_id_t mover,
                        ovrig_weight_node_t *out_nodes, uint32_t capacity,
                        uint32_t *out_count)
try {
    const char *const call = "ovrig_scene_weight_tree";
    SdfPath path;
    if (!scene || !out_count || (capacity && !out_nodes)) {
        return Fail(OVRIG_INVALID_ARGUMENT, std::string(call) + ": null");
    }
    if (const ovrig_status_t s = NeedPath(scene, mover, &path, call)) {
        return s;
    }
    const UsdPrim prim = scene->stage->GetPrimAtPath(path);
    if (!prim) {
        return Fail(OVRIG_NOT_FOUND,
                    std::string(call) + ": no prim at " + path.GetString());
    }
    scene->weightNodes = rigExec::RigExecReadWeightTree(
        scene->stage, path, UsdTimeCode(scene->time));
    scene->weightTypes.clear();
    for (const rigExec::RigExecWeightNode &node : scene->weightNodes) {
        scene->weightTypes.push_back(
            scene->stage->GetPrimAtPath(node.path).GetTypeName().GetString());
    }
    *out_count = uint32_t(scene->weightNodes.size());
    for (size_t i = 0;
         i < std::min<size_t>(scene->weightNodes.size(), capacity); ++i) {
        const rigExec::RigExecWeightNode &node = scene->weightNodes[i];
        ovrig_weight_node_t raw{};
        raw.prim = scene->InternPath(node.path);
        raw.parent = node.parent;
        raw.depth = node.depth;
        raw.kind = ovrig_weight_kind_t(node.kind);
        raw.flags = node.flags;
        raw.type_name = View(scene->weightTypes[i]);
        raw.mode = View(node.mode);
        raw.display = View(node.display);
        raw.strength = node.strength;
        raw.invert = node.invert;
        raw.falloff_min = node.falloffMin;
        raw.falloff_max = node.falloffMax;
        std::copy_n(node.shape.data(), 3, raw.shape);
        raw.value_count = uint32_t(node.valueCount);
        out_nodes[i] = raw;
    }
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_scene_weight_field(ovrig_scene_t *scene, ovrig_path_id_t mover,
                         ovrig_path_id_t node, float *out_weights,
                         uint32_t capacity, uint32_t *out_count)
try {
    const char *const call = "ovrig_scene_weight_field";
    if (!scene || !out_count || (capacity && !out_weights)) {
        return Fail(OVRIG_INVALID_ARGUMENT, std::string(call) + ": null");
    }
    UsdPrim prim;
    const ovrig_points_span_t *span = nullptr;
    if (const ovrig_status_t s =
            WeightedMover(scene, mover, call, &prim, &span)) {
        return s;
    }
    size_t count = span ? span->point_count : 0;
    if (!span) {
        VtVec3fArray points;
        const UsdGeomPointBased mesh(scene->stage->GetPrimAtPath(
            ovrig::MoverWeightTarget(prim).GetPrimPath()));
        if (mesh && (mesh.GetPointsAttr().Get(&points) ||
                     mesh.GetPointsAttr().Get(&points,
                                              UsdTimeCode::EarliestTime()))) {
            count = points.size();
        }
    }
    std::vector<float> weights;
    if (node != OVRIG_INVALID_PATH_ID) {
        SdfPath path;
        if (!scene->Path(node, &path) ||
            !ovrig::StaticWeightValues(scene->stage->GetPrimAtPath(path), count,
                                       &weights)) {
            return Fail(OVRIG_UNAVAILABLE,
                        std::string(call) +
                            ": only a static weight answers on its own");
        }
        return GiveWeights(weights, out_weights, capacity, out_count);
    }
    const std::vector<rigExec::RigExecWeightNode> tree =
        rigExec::RigExecReadWeightTree(scene->stage, prim.GetPath(),
                                       UsdTimeCode(scene->time));
    if (tree.empty()) {
        weights.assign(count, 1.0f);
        return GiveWeights(weights, out_weights, capacity, out_count);
    }
    const Rig *rig = scene->RigOf(prim.GetPath());
    const auto domain = rigExec::RigExecFrameDomain::WeightField;
    size_t index = 0;
    if (!rig->frame ||
        !rig->frame->FindIndex(domain, tree[0].path, &index)) {
        return Fail(OVRIG_UNAVAILABLE, std::string(call) +
                                           ": the rig published no field for " +
                                           tree[0].path.GetString());
    }
    const VtFloatArray field = rig->frame->GetWeightFieldWeights(index);
    weights.assign(field.begin(), field.end());
    return GiveWeights(weights, out_weights, capacity, out_count);
}
OVRIG_GUARD

ovrig_status_t
ovrig_scene_points_along(ovrig_scene_t *scene, ovrig_path_id_t mesh,
                         uint32_t face, const double center[3], double radius,
                         uint32_t *out_indices, float *out_distances,
                         uint32_t capacity, uint32_t *out_count, float *out_rim,
                         uint32_t rim_capacity, uint32_t *out_rim_count)
try {
    const char *const call = "ovrig_scene_points_along";
    SdfPath path;
    if (!scene || !center || !out_count || !out_rim_count ||
        (capacity && (!out_indices || !out_distances)) ||
        (rim_capacity && !out_rim)) {
        return Fail(OVRIG_INVALID_ARGUMENT, std::string(call) + ": null");
    }
    if (const ovrig_status_t s = NeedPath(scene, mesh, &path, call)) {
        return s;
    }
    ovrig::SurfaceReach &reach = scene->reach;
    if (!scene->Touch().Reach(path, int(face),
                              GfVec3d(center[0], center[1], center[2]), radius,
                              &reach)) {
        return Fail(OVRIG_NOT_FOUND, std::string(call) + ": " +
                                         path.GetString() +
                                         " is not a posed mesh");
    }
    *out_count = uint32_t(reach.points.size());
    const size_t n = std::min<size_t>(reach.points.size(), capacity);
    std::copy_n(reach.points.begin(), n, out_indices);
    std::copy_n(reach.distances.begin(), n, out_distances);
    *out_rim_count = uint32_t(reach.rim.size() / 2);
    const size_t ends = std::min<size_t>(reach.rim.size(), 2 * rim_capacity);
    for (size_t i = 0; i < ends; ++i) {
        for (int k = 0; k < 3; ++k) {
            out_rim[3 * i + k] = reach.rim[i][k];
        }
    }
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_scene_points_from(ovrig_scene_t *scene, ovrig_path_id_t mesh,
                        const uint32_t *sources, uint32_t count, double radius,
                        bool along_surface, uint32_t *out_indices,
                        float *out_distances, uint32_t capacity,
                        uint32_t *out_count)
try {
    const char *const call = "ovrig_scene_points_from";
    SdfPath path;
    if (!scene || !out_count || (count && !sources) ||
        (capacity && (!out_indices || !out_distances))) {
        return Fail(OVRIG_INVALID_ARGUMENT, std::string(call) + ": null");
    }
    if (const ovrig_status_t s = NeedPath(scene, mesh, &path, call)) {
        return s;
    }
    ovrig::SurfaceReach &reach = scene->reach;
    if (!scene->Touch().ReachFrom(
            path, std::vector<uint32_t>(sources, sources + count), radius,
            along_surface, &reach)) {
        return Fail(OVRIG_NOT_FOUND, std::string(call) + ": " +
                                         path.GetString() +
                                         " is not a posed mesh");
    }
    *out_count = uint32_t(reach.points.size());
    const size_t n = std::min<size_t>(reach.points.size(), capacity);
    std::copy_n(reach.points.begin(), n, out_indices);
    std::copy_n(reach.distances.begin(), n, out_distances);
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_scene_mesh_points(ovrig_scene_t *scene, ovrig_path_id_t mesh,
                        float *out_xyz, uint32_t capacity, uint32_t *out_count)
try {
    const char *const call = "ovrig_scene_mesh_points";
    SdfPath path;
    if (!scene || !out_count || (capacity && !out_xyz)) {
        return Fail(OVRIG_INVALID_ARGUMENT, std::string(call) + ": null");
    }
    if (const ovrig_status_t s = NeedPath(scene, mesh, &path, call)) {
        return s;
    }
    const ovrig::TouchMesh *posed = scene->Touch().Mesh(path);
    if (!posed) {
        return Fail(OVRIG_NOT_FOUND, std::string(call) + ": " +
                                         path.GetString() +
                                         " is not a posed mesh");
    }
    const VtVec3fArray &points = posed->geometry.GetPoints();
    const GfMatrix4d &toWorld = posed->geometry.GetTransform();
    *out_count = uint32_t(points.size());
    for (size_t i = 0; i < std::min<size_t>(points.size(), capacity); ++i) {
        const GfVec3d at = toWorld.Transform(GfVec3d(points[i]));
        for (int k = 0; k < 3; ++k) {
            out_xyz[3 * i + size_t(k)] = float(at[k]);
        }
    }
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_scene_mesh_topology(ovrig_scene_t *scene, ovrig_path_id_t mesh,
                          uint32_t *out_counts, uint32_t face_capacity,
                          uint32_t *out_faces, uint32_t *out_indices,
                          uint32_t index_capacity, uint32_t *out_index_count)
try {
    const char *const call = "ovrig_scene_mesh_topology";
    SdfPath path;
    if (!scene || !out_faces || !out_index_count ||
        (face_capacity && !out_counts) || (index_capacity && !out_indices)) {
        return Fail(OVRIG_INVALID_ARGUMENT, std::string(call) + ": null");
    }
    if (const ovrig_status_t s = NeedPath(scene, mesh, &path, call)) {
        return s;
    }
    const UsdTimeCode time(scene->time);
    const UsdGeomMesh geom(scene->stage->GetPrimAtPath(path));
    VtIntArray counts, indices;
    if (!geom || !geom.GetFaceVertexCountsAttr().Get(&counts, time) ||
        !geom.GetFaceVertexIndicesAttr().Get(&indices, time)) {
        return Fail(OVRIG_NOT_FOUND, std::string(call) + ": " +
                                         path.GetString() + " is not a mesh");
    }
    *out_faces = uint32_t(counts.size());
    *out_index_count = uint32_t(indices.size());
    for (size_t i = 0; i < std::min<size_t>(counts.size(), face_capacity);
         ++i) {
        out_counts[i] = uint32_t(std::max(counts[i], 0));
    }
    for (size_t i = 0; i < std::min<size_t>(indices.size(), index_capacity);
         ++i) {
        out_indices[i] = uint32_t(std::max(indices[i], 0));
    }
    return OVRIG_OK;
}
OVRIG_GUARD

namespace {

// A mesh's authored points, where it rests, and its faces.
bool
RestMesh(ovrig_scene_t *scene, const SdfPath &path, VtVec3fArray *points,
         VtIntArray *counts, VtIntArray *indices)
{
    const UsdGeomMesh geom(scene->stage->GetPrimAtPath(path));
    if (!geom) {
        return false;
    }
    const UsdAttribute attr = geom.GetPointsAttr();
    return (attr.Get(points) ||
            attr.Get(points, UsdTimeCode::EarliestTime())) &&
           geom.GetFaceVertexCountsAttr().Get(counts,
                                              UsdTimeCode::EarliestTime()) &&
           geom.GetFaceVertexIndicesAttr().Get(indices,
                                               UsdTimeCode::EarliestTime());
}

} // namespace

ovrig_status_t
ovrig_scene_mesh_ring(ovrig_scene_t *scene, ovrig_path_id_t mesh,
                      uint32_t element, bool shrink, const int32_t *indices,
                      uint32_t count, int32_t *out_indices, uint32_t capacity,
                      uint32_t *out_count)
try {
    const char *const call = "ovrig_scene_mesh_ring";
    SdfPath path;
    if (!scene || !out_count || (count && !indices) ||
        (capacity && !out_indices) || element > OVRIG_SUBSET_EDGE) {
        return Fail(OVRIG_INVALID_ARGUMENT, std::string(call) + ": null");
    }
    if (const ovrig_status_t s = NeedPath(scene, mesh, &path, call)) {
        return s;
    }
    VtVec3fArray points;
    VtIntArray counts, corners;
    if (!RestMesh(scene, path, &points, &counts, &corners)) {
        return Fail(OVRIG_NOT_FOUND, std::string(call) + ": " +
                                         path.GetString() + " is not a mesh");
    }
    const std::vector<int> ring = ovrig::SelectionRing(
        counts, corners, points.size(), int(element),
        std::vector<int>(indices, indices + count), shrink);
    *out_count = uint32_t(ring.size());
    std::copy_n(ring.begin(), std::min<size_t>(ring.size(), capacity),
                out_indices);
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_scene_mesh_mirror(ovrig_scene_t *scene, ovrig_path_id_t mesh,
                        uint32_t element, uint32_t axis, const int32_t *indices,
                        uint32_t count, int32_t *out_images,
                        uint32_t *out_unmatched)
try {
    const char *const call = "ovrig_scene_mesh_mirror";
    SdfPath path;
    if (!scene || !out_unmatched || (count && (!indices || !out_images)) ||
        element > OVRIG_SUBSET_EDGE || axis > 2) {
        return Fail(OVRIG_INVALID_ARGUMENT, std::string(call) + ": null");
    }
    if (const ovrig_status_t s = NeedPath(scene, mesh, &path, call)) {
        return s;
    }
    VtVec3fArray points;
    VtIntArray counts, corners;
    if (!RestMesh(scene, path, &points, &counts, &corners)) {
        return Fail(OVRIG_NOT_FOUND, std::string(call) + ": " +
                                         path.GetString() + " is not a mesh");
    }
    const size_t stamp = TfHash::Combine(points, counts, corners);
    auto &kept = scene->mirrors[std::make_pair(path, int(axis))];
    if (kept.first != stamp || kept.second.points.size() != points.size()) {
        kept.first = stamp;
        kept.second = ovrig::BuildMirror(points, counts, corners, int(axis));
    }
    std::vector<int> images;
    *out_unmatched = uint32_t(ovrig::MirrorSelection(
        kept.second, int(element), std::vector<int>(indices, indices + count),
        &images));
    std::copy_n(images.begin(), std::min<size_t>(images.size(), count),
                out_images);
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_scene_subsets(ovrig_scene_t *scene, ovrig_path_id_t mesh,
                    ovrig_subset_t *out_subsets, uint32_t capacity,
                    uint32_t *out_count)
try {
    const char *const call = "ovrig_scene_subsets";
    SdfPath path;
    if (!scene || !out_count || (capacity && !out_subsets)) {
        return Fail(OVRIG_INVALID_ARGUMENT, std::string(call) + ": null");
    }
    if (const ovrig_status_t s = NeedPath(scene, mesh, &path, call)) {
        return s;
    }
    const UsdPrim prim = scene->stage->GetPrimAtPath(path);
    if (!prim) {
        return Fail(OVRIG_NOT_FOUND,
                    std::string(call) + ": no prim at " + path.GetString());
    }
    scene->subsets = ovrig::ReadSubsets(prim, UsdTimeCode(scene->time));
    *out_count = uint32_t(scene->subsets.size());
    for (size_t i = 0; i < std::min<size_t>(scene->subsets.size(), capacity);
         ++i) {
        const ovrig::SubsetInfo &info = scene->subsets[i];
        ovrig_subset_t raw{};
        raw.prim = scene->InternPath(info.prim.GetPath());
        raw.name = View(info.name);
        raw.element = ovrig_subset_element_t(info.element);
        raw.family = View(info.family);
        raw.family_type = View(info.familyType);
        raw.problem = View(info.problem);
        raw.index_count = uint32_t(info.indices.size());
        out_subsets[i] = raw;
    }
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_scene_mesh_materials(ovrig_scene_t *scene, ovrig_path_id_t mesh,
                           ovrig_material_t *out_materials, uint32_t capacity,
                           uint32_t *out_count, uint32_t *out_face_materials,
                           uint32_t face_capacity, uint32_t *out_faces)
try {
    const char *const call = "ovrig_scene_mesh_materials";
    SdfPath path;
    if (!scene || !out_count || !out_faces || (capacity && !out_materials) ||
        (face_capacity && !out_face_materials)) {
        return Fail(OVRIG_INVALID_ARGUMENT, std::string(call) + ": null");
    }
    if (const ovrig_status_t s = NeedPath(scene, mesh, &path, call)) {
        return s;
    }
    const UsdPrim prim = scene->stage->GetPrimAtPath(path);
    if (!prim) {
        return Fail(OVRIG_NOT_FOUND,
                    std::string(call) + ": no prim at " + path.GetString());
    }
    ovrig::MeshMaterials &read = scene->materialsListed;
    read = ovrig::ReadMaterials(prim, UsdTimeCode(scene->time));
    const auto map = [](const ovrig::MaterialMap &from) {
        ovrig_map_t to{};
        to.file = View(from.file);
        to.st = View(from.st);
        to.space = from.space;
        to.channel = from.channel;
        std::copy(from.wrap.begin(), from.wrap.end(), to.wrap);
        std::copy(from.scale.begin(), from.scale.end(), to.scale);
        std::copy(from.bias.begin(), from.bias.end(), to.bias);
        std::copy(from.place.begin(), from.place.end(), to.place);
        return to;
    };
    *out_count = uint32_t(read.materials.size());
    *out_faces = uint32_t(read.faces.size());
    for (size_t i = 0; i < std::min<size_t>(read.materials.size(), capacity);
         ++i) {
        const ovrig::MaterialLook &look = read.materials[i];
        ovrig_material_t raw{};
        raw.prim = scene->InternPath(look.material);
        raw.colour_from = look.colourFrom.IsEmpty()
                              ? OVRIG_INVALID_PATH_ID
                              : scene->InternPath(look.colourFrom);
        raw.opacity_from = look.opacityFrom.IsEmpty()
                               ? OVRIG_INVALID_PATH_ID
                               : scene->InternPath(look.opacityFrom);
        std::copy_n(look.colour.data(), 3, raw.colour);
        raw.opacity = look.opacity;
        raw.has_colour = look.hasColour;
        raw.varies = look.varies;
        raw.is_eye = look.isEye;
        std::copy_n(look.iris.data(), 2, raw.iris);
        std::copy_n(look.pupil.data(), 2, raw.pupil);
        raw.threshold = look.threshold;
        raw.roughness = look.roughness;
        raw.metallic = look.metallic;
        raw.colour_map = map(look.colourMap);
        raw.opacity_map = map(look.opacityMap);
        raw.roughness_map = map(look.roughnessMap);
        raw.metallic_map = map(look.metallicMap);
        out_materials[i] = raw;
    }
    std::copy_n(read.faces.data(),
                std::min<size_t>(read.faces.size(), face_capacity),
                out_face_materials);
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_scene_mesh_st(ovrig_scene_t *scene, ovrig_path_id_t mesh,
                    ovrig_str_t name, float *out_st, uint32_t capacity,
                    uint32_t *out_count, bool *out_varies)
try {
    const char *const call = "ovrig_scene_mesh_st";
    SdfPath path;
    if (!scene || !out_count || (capacity && !out_st)) {
        return Fail(OVRIG_INVALID_ARGUMENT, std::string(call) + ": null");
    }
    if (const ovrig_status_t s = NeedPath(scene, mesh, &path, call)) {
        return s;
    }
    const UsdPrim prim = scene->stage->GetPrimAtPath(path);
    if (!prim) {
        return Fail(OVRIG_NOT_FOUND,
                    std::string(call) + ": no prim at " + path.GetString());
    }
    bool varies = false;
    const auto read = ovrig::ReadCoordinates(
        prim, Text(name), UsdTimeCode(scene->time), &varies);
    if (out_varies) {
        *out_varies = varies;
    }
    *out_count = uint32_t(read.size());
    for (size_t i = 0; i < std::min<size_t>(read.size(), capacity); ++i) {
        out_st[i * 2] = read[i][0];
        out_st[i * 2 + 1] = read[i][1];
    }
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_picture_read(ovrig_str_t file, uint32_t space, uint32_t most,
                   ovrig_picture_t **out_picture)
try {
    if (!out_picture) {
        return Fail(OVRIG_INVALID_ARGUMENT, "ovrig_picture_read: null");
    }
    *out_picture = nullptr;
    auto picture = std::make_unique<ovrig_picture_t>();
    const std::string name = Text(file);
    if (!ovrig::ReadPicture(name, space, most, &picture->read)) {
        return Fail(OVRIG_NOT_FOUND,
                    "ovrig_picture_read: no picture can be read from " + name);
    }
    *out_picture = picture.release();
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_picture_texels(const ovrig_picture_t *picture, const uint8_t **out_texels,
                     uint32_t *out_width, uint32_t *out_height, bool *out_srgb)
try {
    if (!picture || !out_texels || !out_width || !out_height || !out_srgb) {
        return Fail(OVRIG_INVALID_ARGUMENT, "ovrig_picture_texels: null");
    }
    *out_texels = picture->read.texels.data();
    *out_width = picture->read.width;
    *out_height = picture->read.height;
    *out_srgb = picture->read.srgb;
    return OVRIG_OK;
}
OVRIG_GUARD

void
ovrig_picture_free(ovrig_picture_t *picture)
try {
    delete picture;
}
OVRIG_GUARD_VOID

ovrig_status_t
ovrig_scene_subset_indices(ovrig_scene_t *scene, ovrig_path_id_t subset,
                           int32_t *out_indices, uint32_t capacity,
                           uint32_t *out_count)
try {
    const char *const call = "ovrig_scene_subset_indices";
    static const TfToken kIndices("indices");
    SdfPath path;
    if (!scene || !out_count || (capacity && !out_indices)) {
        return Fail(OVRIG_INVALID_ARGUMENT, std::string(call) + ": null");
    }
    if (const ovrig_status_t s = NeedPath(scene, subset, &path, call)) {
        return s;
    }
    const UsdPrim prim = scene->stage->GetPrimAtPath(path);
    VtIntArray indices;
    if (!prim ||
        !prim.GetAttribute(kIndices).Get(&indices, UsdTimeCode(scene->time))) {
        return Fail(OVRIG_NOT_FOUND, std::string(call) + ": " +
                                         path.GetString() + " has no indices");
    }
    *out_count = uint32_t(indices.size());
    std::copy_n(indices.cdata(), std::min<size_t>(indices.size(), capacity),
                out_indices);
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_scene_heat_layer(ovrig_scene_t *scene, ovrig_path_id_t mesh,
                       bool per_face, ovrig_str_t *out_text,
                       uint32_t *out_points, uint32_t *out_colors)
try {
    const char *const call = "ovrig_scene_heat_layer";
    SdfPath path;
    if (!scene || !out_text || !out_points || !out_colors) {
        return Fail(OVRIG_INVALID_ARGUMENT, std::string(call) + ": null");
    }
    if (const ovrig_status_t s = NeedPath(scene, mesh, &path, call)) {
        return s;
    }
    const UsdTimeCode time(scene->time);
    const UsdGeomMesh geom(scene->stage->GetPrimAtPath(path));
    VtIntArray counts, indices;
    VtVec3fArray points;
    if (!geom || !geom.GetFaceVertexCountsAttr().Get(&counts, time) ||
        !geom.GetFaceVertexIndicesAttr().Get(&indices, time) ||
        !geom.GetPointsAttr().Get(&points, time)) {
        return Fail(OVRIG_NOT_FOUND, std::string(call) + ": " +
                                         path.GetString() + " is not a mesh");
    }
    TfToken scheme = UsdGeomTokens->none;
    geom.GetSubdivisionSchemeAttr().Get(&scheme);
    UsdGeomXformCache xforms{time};
    // The arrays are long, and a stream takes its time over each number.
    std::string &layer = scene->heatText;
    const auto numbers = [&](const VtIntArray &values) {
        char digits[16];
        for (size_t i = 0; i < values.size(); ++i) {
            if (i) {
                layer += ',';
            }
            const auto end =
                std::to_chars(digits, digits + sizeof(digits), values.cdata()[i]);
            layer.append(digits, end.ptr);
        }
    };
    const auto zeros = [&](size_t count) {
        for (size_t i = 0; i < count; ++i) {
            layer += i ? ",(0,0,0)" : "(0,0,0)";
        }
    };
    layer = "#usda 1.0\n(\n    defaultPrim = \"Heat\"\n)\n\n"
            "def Xform \"Heat\"\n{\n    def Mesh \"mesh\"\n    {\n"
            "        int[] faceVertexCounts = [";
    numbers(counts);
    layer += "]\n        int[] faceVertexIndices = [";
    numbers(indices);
    layer += "]\n        point3f[] points = [";
    zeros(points.size());
    layer += "]\n        color3f[] primvars:displayColor = [";
    const size_t colors = per_face ? counts.size() : points.size();
    zeros(colors);
    std::ostringstream text;
    text.precision(17);
    text << "] (\n            interpolation = \""
         << (per_face ? "uniform" : "vertex") << "\"\n        )\n"
         << "        uniform token subdivisionScheme = \"" << scheme.GetString()
         << "\"\n        uniform bool doubleSided = 1\n"
         << "        bool primvars:doNotCastShadows = 1\n"
         << "        matrix4d xformOp:transform = "
         << xforms.GetLocalToWorldTransform(geom.GetPrim()) << "\n"
         << "        uniform token[] xformOpOrder = "
            "[\"xformOp:transform\"]\n    }\n}\n";
    layer += text.str();
    *out_text = ovrig_str_t{scene->heatText.data(), scene->heatText.size()};
    *out_points = uint32_t(points.size());
    *out_colors = uint32_t(colors);
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_scene_skin_influences(ovrig_scene_t *scene, ovrig_path_id_t mover,
                            ovrig_path_id_t *out_prims, uint32_t capacity,
                            uint32_t *out_count)
try {
    const char *const call = "ovrig_scene_skin_influences";
    static const TfToken kInfluences("rigExec:influences");
    SdfPath path;
    if (!scene || !out_count || (capacity && !out_prims)) {
        return Fail(OVRIG_INVALID_ARGUMENT, std::string(call) + ": null");
    }
    if (const ovrig_status_t s = NeedPath(scene, mover, &path, call)) {
        return s;
    }
    SdfPathVector targets;
    const UsdPrim prim = scene->stage->GetPrimAtPath(path);
    if (prim) {
        if (UsdRelationship rel = prim.GetRelationship(kInfluences)) {
            rel.GetForwardedTargets(&targets);
        }
    }
    *out_count = uint32_t(targets.size());
    for (size_t i = 0; i < std::min<size_t>(targets.size(), capacity); ++i) {
        out_prims[i] = scene->InternPath(targets[i]);
    }
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_scene_skin_weights(ovrig_scene_t *scene, ovrig_path_id_t mover,
                         uint32_t influence, float *out_weights,
                         uint32_t capacity, uint32_t *out_count)
try {
    const char *const call = "ovrig_scene_skin_weights";
    SdfPath path;
    if (!scene || !out_count || (capacity && !out_weights)) {
        return Fail(OVRIG_INVALID_ARGUMENT, std::string(call) + ": null");
    }
    if (const ovrig_status_t s = NeedPath(scene, mover, &path, call)) {
        return s;
    }
    const UsdPrim prim = scene->stage->GetPrimAtPath(path);
    const std::optional<ovrig::SkinTable> read =
        prim ? ovrig::ReadSkinTable(prim) : std::nullopt;
    if (!read || read->indices.empty()) {
        return Fail(OVRIG_NOT_FOUND, std::string(call) + ": " +
                                         path.GetString() +
                                         " has no joint weights");
    }
    const ovrig::SkinTable &table = *read;
    const size_t size = size_t(table.elementSize);
    const bool all = influence == OVRIG_SKIN_ALL_INFLUENCES;
    std::vector<float> weights(table.indices.size() / size, 0.0f);
    for (size_t i = 0; i < weights.size() * size; ++i) {
        if (all || table.indices[i] == int(influence)) {
            weights[i / size] += table.weights[i];
        }
    }
    return GiveWeights(weights, out_weights, capacity, out_count);
}
OVRIG_GUARD

ovrig_status_t
ovrig_scene_skin_layout(ovrig_scene_t *scene, ovrig_path_id_t mover,
                        ovrig_skin_layout_t *out_layout)
try {
    const char *const call = "ovrig_scene_skin_layout";
    SdfPath path;
    if (!scene || !out_layout) {
        return Fail(OVRIG_INVALID_ARGUMENT, std::string(call) + ": null");
    }
    if (const ovrig_status_t s = NeedPath(scene, mover, &path, call)) {
        return s;
    }
    const UsdPrim prim = scene->stage->GetPrimAtPath(path);
    if (!prim) {
        return Fail(OVRIG_NOT_FOUND,
                    std::string(call) + ": no prim at " + path.GetString());
    }
    const std::optional<ovrig::SkinTable> table = ovrig::ReadSkinTable(prim);
    *out_layout = ovrig_skin_layout_t{};
    out_layout->element_size =
        uint32_t(table ? std::max(table->elementSize, 1) : 1);
    out_layout->point_count =
        table ? uint32_t(table->indices.size() / out_layout->element_size) : 0;
    out_layout->influence_count = uint32_t(ovrig::SkinInfluenceCount(prim));
    out_layout->editable =
        !prim.IsInstanceProxy() && out_layout->influence_count > 0 && table;
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_scene_bounds(ovrig_scene_t *scene, ovrig_bounds_t *out_bounds)
try {
    if (!scene || !out_bounds) {
        return Fail(OVRIG_INVALID_ARGUMENT, "ovrig_scene_bounds: null");
    }
    if (scene->dirty) {
        scene->Evaluate();
    }
    std::map<SdfPath, size_t> moved;
    for (size_t i = 0; i < scene->pointSpans.size(); ++i) {
        SdfPath path;
        if (scene->Path(scene->pointSpans[i].prim, &path)) {
            moved.emplace(path, i);
        }
    }
    const UsdTimeCode time(scene->packetTime);
    UsdGeomXformCache xforms{time};
    GfVec3d lo(std::numeric_limits<double>::infinity());
    GfVec3d hi(-std::numeric_limits<double>::infinity());
    bool any = false;
    const auto grow = [&](const GfVec3d &world) {
        for (int k = 0; k < 3; ++k) {
            if (!std::isfinite(world[k])) {
                return;
            }
        }
        for (int k = 0; k < 3; ++k) {
            lo[k] = std::min(lo[k], world[k]);
            hi[k] = std::max(hi[k], world[k]);
        }
        any = true;
    };
    for (const UsdPrim &prim : scene->Drawn(scene->packetTime)) {
        const UsdGeomBoundable boundable(prim);
        const GfMatrix4d world = xforms.GetLocalToWorldTransform(prim);
        const auto posed = moved.find(prim.GetPath());
        VtVec3fArray points;
        if (posed != moved.end()) {
            for (const GfVec3f &p : scene->pointArrays[posed->second]) {
                grow(world.Transform(GfVec3d(p)));
            }
        } else if (const UsdGeomPointBased based{prim}) {
            based.GetPointsAttr().Get(&points, time);
            for (const GfVec3f &p : points) {
                grow(world.Transform(GfVec3d(p)));
            }
        } else {
            VtVec3fArray extent;
            if (UsdGeomBoundable::ComputeExtentFromPlugins(boundable, time,
                                                           &extent) &&
                extent.size() == 2) {
                for (int corner = 0; corner < 8; ++corner) {
                    grow(world.Transform(GfVec3d(
                        extent[corner & 1][0], extent[(corner >> 1) & 1][1],
                        extent[(corner >> 2) & 1][2])));
                }
            }
        }
    }
    if (!any) {
        return OVRIG_NOT_FOUND;
    }
    for (int k = 0; k < 3; ++k) {
        out_bounds->lo[k] = lo[k];
        out_bounds->hi[k] = hi[k];
    }
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_scene_set_overrides(ovrig_scene_t *scene,
                          const ovrig_value_override_t *overrides,
                          uint32_t count)
try {
    return ovrig_scene_set_overrides_keyed(
        scene, overrides, count, std::numeric_limits<double>::quiet_NaN());
}
OVRIG_GUARD

ovrig_status_t
ovrig_scene_set_overrides_keyed(ovrig_scene_t *scene,
                                const ovrig_value_override_t *overrides,
                                uint32_t count, double key_time)
try {
    if (!scene || (count && !overrides)) {
        return Fail(OVRIG_INVALID_ARGUMENT, "ovrig_scene_set_overrides: null");
    }
    std::map<SdfPath, std::vector<double>> next;
    if (const ovrig_status_t s = OverrideSet(*scene, overrides, count, &next)) {
        return s;
    }
    const double key =
        next.empty() ? std::numeric_limits<double>::quiet_NaN() : key_time;
    const bool sameKey = key == scene->overrideKey ||
                         (std::isnan(key) && std::isnan(scene->overrideKey));
    if (next == scene->overrides && sameKey) {
        return OVRIG_OK;
    }
    std::swap(next, scene->overrides);
    const double keyBefore = scene->overrideKey;
    scene->overrideKey = key;
    const ovrig_status_t status = ApplySceneOverrides(*scene);
    if (status != OVRIG_OK) {
        // Keep the set the rigs still have.
        std::swap(next, scene->overrides);
        scene->overrideKey = keyBefore;
    }
    return status;
}
OVRIG_GUARD

ovrig_status_t
ovrig_scene_frame_states(ovrig_scene_t *scene, double start, double step,
                         ovrig_frame_state_t *out_states, uint32_t count)
try {
    if (!scene || (count && !out_states)) {
        return Fail(OVRIG_INVALID_ARGUMENT, "ovrig_scene_frame_states: null");
    }
    for (uint32_t i = 0; i < count; ++i) {
        const long long frame = std::llround(start + i * step);
        const auto it = scene->frames.find(frame);
        out_states[i] =
            it == scene->frames.end() ? OVRIG_FRAME_EMPTY : it->second;
        if (scene->warmer.Ready(frame)) {
            out_states[i] = OVRIG_FRAME_READY;
        } else if (scene->warmer.Warming(frame)) {
            out_states[i] = OVRIG_FRAME_WARMING;
        }
    }
    return OVRIG_OK;
}
OVRIG_GUARD

} // extern "C"

namespace {

// The evaluators have to stand at the stage as it is, and a pose held over it
// by an override is not the one a kept frame would show.
bool
HoldsWarming(const ovrig_scene_t *scene)
{
    return scene->dirty || scene->generation == 0 ||
           !scene->overrides.empty() || !scene->applied.empty() ||
           !scene->curvePreviews.empty();
}

std::vector<rigExec::RigExecRigEvaluator *>
Evaluators(ovrig_scene_t *scene)
{
    std::vector<rigExec::RigExecRigEvaluator *> rigs;
    rigs.reserve(scene->rigs.size());
    for (Rig &rig : scene->rigs) {
        rigs.push_back(rig.evaluator.get());
    }
    return rigs;
}

} // namespace

extern "C" {

ovrig_status_t
ovrig_scene_warm(ovrig_scene_t *scene, double start, double end,
                 double budget_ms, uint64_t *out_warmed)
try {
    if (!scene || !std::isfinite(start) || !std::isfinite(end)) {
        return Fail(OVRIG_INVALID_ARGUMENT, "ovrig_scene_warm: no range");
    }
    if (scene->compile) {
        if (out_warmed) {
            *out_warmed = scene->warmer.Warmed();
        }
        return OVRIG_OK;
    }
    const std::vector<rigExec::RigExecRigEvaluator *> rigs = Evaluators(scene);
    size_t bytes = scene->xformMatrices.size() * sizeof(double);
    for (const VtVec3fArray &points : scene->pointArrays) {
        bytes += points.size() * sizeof(GfVec3f);
    }
    // A kept frame holds the whole pose, about twice what is shown of it.
    scene->warmer.Service(rigs, scene->time, start, end, bytes * 2, budget_ms,
                          HoldsWarming(scene));
    if (out_warmed) {
        *out_warmed = scene->warmer.Warmed();
    }
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_scene_wires_stamp(ovrig_scene_t *scene, uint64_t *out_stamp)
try {
    if (!scene || !out_stamp) {
        return Fail(OVRIG_INVALID_ARGUMENT, "ovrig_scene_wires_stamp: null");
    }
    *out_stamp = scene->wireEdits;
    if (scene->guideLinesEdits == scene->wireEdits &&
        scene->guides.Varies()) {
        // Another at every time.
        *out_stamp = *out_stamp * 1099511628211u +
                     std::hash<double>{}(scene->time);
    }
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_scene_layout_stamp(ovrig_scene_t *scene, uint64_t *out_stamp)
try {
    if (!scene || !out_stamp) {
        return Fail(OVRIG_INVALID_ARGUMENT, "ovrig_scene_layout_stamp: null");
    }
    *out_stamp = scene->layoutEdits * 1099511628211u + scene->CompiledRigs();
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_scene_evaluations(ovrig_scene_t *scene, uint64_t *out_count)
try {
    if (!scene || !out_count) {
        return Fail(OVRIG_INVALID_ARGUMENT, "ovrig_scene_evaluations: null");
    }
    *out_count = scene->evaluations;
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_scene_lend(ovrig_scene_t *scene, bool lent, uint64_t *out_breaches)
try {
    if (!scene) {
        return Fail(OVRIG_INVALID_ARGUMENT, "ovrig_scene_lend: null");
    }
    scene->lentTo.store(lent ? std::this_thread::get_id()
                             : std::thread::id());
    if (out_breaches) {
        *out_breaches = scene->lendBreaches.load();
    }
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_scene_warm_due(ovrig_scene_t *scene, uint8_t *out_due)
try {
    if (!scene || !out_due) {
        return Fail(OVRIG_INVALID_ARGUMENT, "ovrig_scene_warm_due: null");
    }
    *out_due = scene->warmer.Due() && !HoldsWarming(scene) ? 1 : 0;
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_scene_warm_cost(ovrig_scene_t *scene, double *out_ms)
try {
    if (!scene || !out_ms) {
        return Fail(OVRIG_INVALID_ARGUMENT, "ovrig_scene_warm_cost: null");
    }
    *out_ms = scene->warmer.PrepareCost(Evaluators(scene));
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_scene_evaluate_later(ovrig_scene_t *scene)
try {
    if (!scene) {
        return Fail(OVRIG_INVALID_ARGUMENT, "ovrig_scene_evaluate_later: null");
    }
    FinishCompile(*scene);
    scene->evaluatesLater = true;
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_scene_hold_next(ovrig_scene_t *scene,
                      const ovrig_value_override_t *overrides, uint32_t count)
try {
    if (!scene || (count && !overrides)) {
        return Fail(OVRIG_INVALID_ARGUMENT, "ovrig_scene_hold_next: null");
    }
    std::map<SdfPath, std::vector<double>> next;
    if (const ovrig_status_t s = OverrideSet(*scene, overrides, count, &next)) {
        return s;
    }
    scene->holdsNext = std::move(next);
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_scene_compile(ovrig_scene_t *scene, bool *out_started)
try {
    if (!scene || !out_started) {
        return Fail(OVRIG_INVALID_ARGUMENT, "ovrig_scene_compile: null");
    }
    *out_started = false;
    scene->evaluatesLater = false;
    const bool holds = scene->holdsNext.has_value();
    if (holds) {
        scene->overrides = std::move(*scene->holdsNext);
        scene->overrideKey = std::numeric_limits<double>::quiet_NaN();
        scene->holdsNext.reset();
    }
    // A stage just opened has all its rigs to compile.
    const bool first = scene->generation == 0 && !scene->rigs.empty();
    if (scene->compile || !(scene->compileDue || first)) {
        *out_started = bool(scene->compile);
        if (holds) {
            HoldWhatIsThere(*scene);
        }
        if (!scene->compile) {
            Prove(*scene);
        }
        return OVRIG_OK;
    }
    bool taken = true;
    {
        const ovrig::LayerLock lock(ovrig::LayerLock::Now{});
        for (const Rig &rig : scene->rigs) {
            taken = rig.evaluator->TakeUpEdits() && taken;
        }
    }
    if (taken) {
        HoldWhatIsThere(*scene);
        scene->Evaluate();
        Prove(*scene);
        return OVRIG_OK;
    }
    auto compile = std::make_unique<ovrig_scene::Compile>();
    compile->programs = scene->CompiledRigs();
    compile->ordinals = scene->CompiledOrdinals();
    HoldWhatIsThere(*scene);
    // Curves shown as they would be are of a drag, which is over by then.
    compile->time = scene->curvePreviews.empty() &&
                            std::isnan(scene->overrideKey)
                        ? scene->time
                        : std::numeric_limits<double>::quiet_NaN();
    compile->overrides = scene->overrides;
    compile->frames.resize(scene->rigs.size());
    std::vector<rigExec::RigExecRigEvaluator *> rigs = Evaluators(scene);
    try {
        compile->thread = ovrig::Thread(
            "the compile",
            [rigs = std::move(rigs), time = scene->time,
             session = scene->rigSession, frames = compile->frames.data(),
             done = &compile->done]() mutable {
                {
                    const ovrig::LayerLock lock(ovrig::LayerLock::Now{});
                    // The shape in hand is most often one the edit made.
                    const ovrig::WarmingBeside beside(std::move(session));
                    for (size_t i = 0; i < rigs.size(); ++i) {
                        try {
                            frames[i] = rigExec::RigExecShareFrame(
                                rigs[i]->Evaluate(UsdTimeCode(time)));
                        } catch (...) {
                            // Told when the scene evaluates it.
                        }
                    }
                }
                *done = true;
            });
    } catch (const std::system_error &) {
        Prove(*scene);
        return OVRIG_OK;
    }
    scene->compile = std::move(compile);
    scene->compileDue = false;
    scene->dirty = true;
    *out_started = true;
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_scene_compile_state(const ovrig_scene_t *scene,
                          ovrig_compile_state_t *out_state)
try {
    if (!scene || !out_state) {
        return Fail(OVRIG_INVALID_ARGUMENT, "ovrig_scene_compile_state: null");
    }
    *out_state = !scene->compile        ? OVRIG_COMPILE_NONE
                 : scene->compile->done ? OVRIG_COMPILE_DONE
                                        : OVRIG_COMPILE_RUNNING;
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_scene_compiled(ovrig_scene_t *scene, uint32_t *out_taken_back,
                     ovrig_str_t *out_reason)
try {
    if (!scene || !out_taken_back || !out_reason) {
        return Fail(OVRIG_INVALID_ARGUMENT, "ovrig_scene_compiled: null");
    }
    FinishCompile(*scene);
    *out_taken_back = scene->takenBack;
    *out_reason = View(scene->takenWhy);
    scene->takenBack = 0;
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_scene_prepare_warm(ovrig_scene_t *scene)
try {
    if (!scene) {
        return Fail(OVRIG_INVALID_ARGUMENT, "ovrig_scene_prepare_warm: null");
    }
    if (!HoldsWarming(scene)) {
        scene->warmer.Prepare(Evaluators(scene), scene->time);
    }
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_scene_control_frame(ovrig_scene_t *scene, ovrig_path_id_t control,
                          ovrig_control_frame_t *out_frame)
try {
    SdfPath path;
    if (const ovrig_status_t s =
            NeedPath(scene, control, &path, "ovrig_scene_control_frame")) {
        return s;
    }
    if (!out_frame) {
        return Fail(OVRIG_INVALID_ARGUMENT, "ovrig_scene_control_frame: null");
    }
    const UsdPrim prim = scene->stage->GetPrimAtPath(path);
    Rig *rig = scene->RigOf(path);
    const bool volume = ovrig::IsWeightVolume(prim);
    if (!prim || !rig ||
        (!volume &&
         prim.GetTypeName() != rigExec::SchemaType::RigExecControl)) {
        return Fail(OVRIG_NOT_FOUND,
                    "ovrig_scene_control_frame: " + path.GetString() +
                        " is not a rig control");
    }
    if (scene->dirty) {
        scene->Evaluate();
    }
    const auto domain = volume ? rigExec::RigExecFrameDomain::WeightFrame
                               : rigExec::RigExecFrameDomain::ControlFrame;
    size_t index = 0;
    GfMatrix4d asset;
    const bool found =
        rig->frame && rig->frame->FindIndex(domain, path, &index);
    if (found && volume) {
        asset = rig->frame->GetMatrix(domain, index);
    }
    if (!found ||
        (!volume && !rigExec::RigExecPointsToMatrix(
                        kIdentityLandmarks,
                        rig->frame->GetPointFrame(domain, index), &asset))) {
        return Fail(OVRIG_UNAVAILABLE,
                    "ovrig_scene_control_frame: " + path.GetString() +
                        " has no evaluated frame");
    }
    const GfMatrix4d world = asset * rig->assetToWorld;

    ovrig_control_frame_t f{};
    static const char *const kT[3] = {"avars:tx", "avars:ty", "avars:tz"};
    static const char *const kR[3] = {"avars:rx", "avars:ry", "avars:rz"};
    static const char *const kS[3] = {"avars:sx", "avars:sy", "avars:sz"};
    for (int i = 0; i < 3; ++i) {
        f.translate[i] = scene->Avar(prim, kT[i], 0.0);
        f.rotate[i] = scene->Avar(prim, kR[i], 0.0);
        f.scale[i] = scene->Avar(prim, kS[i], 1.0);
    }
    f.rspin = scene->Avar(prim, "avars:rspin", 0.0);
    const double units = scene->Avar(prim, "avars:unitScaleFactor", 1.0);
    GfVec3d sign(1.0);
    if (UsdAttribute a = prim.GetAttribute(TfToken("avars:rotationSign"))) {
        a.Get(&sign, UsdTimeCode(scene->time));
    }
    TfToken order("XYZ");
    if (UsdAttribute a = prim.GetAttribute(TfToken("avars:rotationOrder"))) {
        a.Get(&order, UsdTimeCode(scene->time));
    }
    for (int i = 0; i < 3; ++i) {
        f.rotation_sign[i] = rigExec::RigExecNormalizeRotationSign(sign[i]);
    }
    for (uint32_t i = 0; i < 6; ++i) {
        if (order.GetString() == kRotationOrders[i]) {
            f.rotation_order = i;
        }
    }
    // world = avars * channel_space, so channel_space = avars^-1 * world.
    // The composer takes translations in units and signed rotations.
    const GfMatrix4d avars = rigExec::RigExecComposePoseAvars(
        f.translate[0] * units, f.translate[1] * units, f.translate[2] * units,
        f.scale[0], f.scale[1], f.scale[2], f.rotate[0] * f.rotation_sign[0],
        f.rotate[1] * f.rotation_sign[1], f.rotate[2] * f.rotation_sign[2],
        f.rspin * f.rotation_sign[0],
        TfToken(kRotationOrders[f.rotation_order]));
    double det = 0.0;
    const GfMatrix4d inverse = avars.GetInverse(&det, 1e-12);
    if (std::abs(det) <= 1e-12) {
        return Fail(OVRIG_UNAVAILABLE,
                    "ovrig_scene_control_frame: the avars do not invert");
    }
    StoreMatrix(world, f.world);
    StoreMatrix(inverse * world, f.channel_space);
    *out_frame = f;
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_scene_key_times(ovrig_scene_t *scene, const ovrig_path_id_t *prims,
                      uint32_t prim_count, double *out_times, uint32_t capacity,
                      uint32_t *out_count)
try {
    if (!scene || (prim_count && !prims) || (capacity && !out_times) ||
        !out_count) {
        return Fail(OVRIG_INVALID_ARGUMENT, "ovrig_scene_key_times: null");
    }
    std::vector<double> times;
    auto add = [&times](const UsdAttribute &attr) {
        std::vector<double> samples;
        if (attr.GetTimeSamples(&samples)) {
            times.insert(times.end(), samples.begin(), samples.end());
        }
        if (attr.GetResolveInfo().GetSource() == UsdResolveInfoSourceSpline) {
            for (const TsKnot &knot : attr.GetSpline().GetKnots()) {
                times.push_back(knot.GetTime());
            }
        }
    };
    for (uint32_t i = 0; i < prim_count; ++i) {
        SdfPath path;
        if (!scene->Path(prims[i], &path)) {
            continue;
        }
        // An avar is keyed on its layers too.
        const auto layers = [&](const UsdAttribute &attr) {
            if (!scene->Layered(attr.GetPath())) {
                return;
            }
            for (const SdfPath &value : ovrig::LayerMoverValues(attr)) {
                if (UsdAttribute keyed =
                        scene->stage->GetAttributeAtPath(value)) {
                    add(keyed);
                }
            }
        };
        if (path.IsPropertyPath()) {
            if (UsdAttribute attr = scene->stage->GetAttributeAtPath(path)) {
                add(attr);
                layers(attr);
            }
        } else if (UsdPrim prim = scene->stage->GetPrimAtPath(path)) {
            for (const UsdAttribute &attr : prim.GetAttributes()) {
                if (attr.IsAuthored()) {
                    add(attr);
                }
                layers(attr);
            }
        }
    }
    std::sort(times.begin(), times.end());
    times.erase(std::unique(times.begin(), times.end()), times.end());
    *out_count = uint32_t(times.size());
    std::copy_n(times.begin(), std::min<size_t>(times.size(), capacity),
                out_times);
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_scene_attribute_value(ovrig_scene_t *scene, ovrig_path_id_t attribute,
                            double *out_values, uint32_t capacity,
                            uint32_t *out_count)
try {
    SdfPath path;
    if (const ovrig_status_t s =
            NeedPath(scene, attribute, &path, "ovrig_scene_attribute_value")) {
        return s;
    }
    // A proxy avar reads its source's value, the one the rig reads.
    path = scene->Authoritative(path);
    if ((capacity && !out_values) || !out_count) {
        return Fail(OVRIG_INVALID_ARGUMENT,
                    "ovrig_scene_attribute_value: null");
    }
    std::vector<double> values;
    const auto it = scene->overrides.find(path);
    if (it != scene->overrides.end()) {
        values = it->second;
    } else {
        const UsdAttribute attr = path.IsPropertyPath()
                                      ? scene->stage->GetAttributeAtPath(path)
                                      : UsdAttribute();
        VtValue value;
        if (!attr || !attr.Get(&value, UsdTimeCode(scene->time)) ||
            !FromValue(value, &values)) {
            return Fail(OVRIG_NOT_FOUND,
                        "ovrig_scene_attribute_value: " + path.GetString() +
                            " has no numeric value");
        }
        if (values.size() == 1 && scene->Layered(path)) {
            ovrig::LayeredValue(attr, scene->time, values[0], &values[0]);
        }
    }
    *out_count = uint32_t(values.size());
    std::copy_n(values.begin(), std::min<size_t>(values.size(), capacity),
                out_values);
    return OVRIG_OK;
}
OVRIG_GUARD

namespace {

ovrig_status_t
NeedAttribute(ovrig_scene_t *scene, ovrig_path_id_t attribute,
              UsdAttribute *out, const char *call)
{
    SdfPath path;
    if (const ovrig_status_t s = NeedPath(scene, attribute, &path, call)) {
        return s;
    }
    if (path.IsPropertyPath()) {
        *out = scene->stage->GetAttributeAtPath(path);
    }
    if (!*out) {
        return Fail(OVRIG_NOT_FOUND, std::string(call) + ": " +
                                         path.GetString() +
                                         " is not an attribute");
    }
    return OVRIG_OK;
}

} // namespace

ovrig_status_t
ovrig_scene_avar_source(ovrig_scene_t *scene, ovrig_path_id_t attribute,
                        ovrig_path_id_t *out_source)
try {
    SdfPath path;
    if (const ovrig_status_t s =
            NeedPath(scene, attribute, &path, "ovrig_scene_avar_source")) {
        return s;
    }
    if (!out_source) {
        return Fail(OVRIG_INVALID_ARGUMENT, "ovrig_scene_avar_source: null");
    }
    const SdfPath source = scene->ProxySource(path);
    *out_source = source.IsEmpty() ? attribute : scene->InternPath(source);
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_scene_curve(ovrig_scene_t *scene, ovrig_path_id_t attribute,
                  ovrig_curve_info_t *out_info)
try {
    UsdAttribute attr;
    if (const ovrig_status_t s =
            NeedAttribute(scene, attribute, &attr, "ovrig_scene_curve")) {
        return s;
    }
    // A proxy avar shows its source's curve.
    attr =
        scene->stage->GetAttributeAtPath(scene->Authoritative(attr.GetPath()));
    if (!out_info) {
        return Fail(OVRIG_INVALID_ARGUMENT, "ovrig_scene_curve: null");
    }
    ovrig::CurveInfo(attr, out_info);
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_scene_curve_keys(ovrig_scene_t *scene, ovrig_path_id_t attribute,
                       ovrig_key_t *out_keys, uint32_t capacity,
                       uint32_t *out_count)
try {
    UsdAttribute attr;
    if (const ovrig_status_t s =
            NeedAttribute(scene, attribute, &attr, "ovrig_scene_curve_keys")) {
        return s;
    }
    // A proxy avar shows its source's curve.
    attr =
        scene->stage->GetAttributeAtPath(scene->Authoritative(attr.GetPath()));
    if ((capacity && !out_keys) || !out_count) {
        return Fail(OVRIG_INVALID_ARGUMENT, "ovrig_scene_curve_keys: null");
    }
    std::vector<ovrig_key_t> keys;
    if (ovrig::IsCurveAttribute(attr)) {
        ovrig::CurveKeys(ovrig::CurveSpline(attr), &keys);
    } else {
        // Not a number a curve can draw: its samples are keys with no
        // value, so the timeline can still show them.
        std::vector<double> times;
        attr.GetTimeSamples(&times);
        for (const double time : times) {
            ovrig_key_t key{};
            key.time = time;
            key.value = key.pre_value =
                std::numeric_limits<double>::quiet_NaN();
            key.next_interp = OVRIG_INTERP_HELD;
            keys.push_back(key);
        }
    }
    *out_count = uint32_t(keys.size());
    std::copy_n(keys.begin(), std::min<size_t>(keys.size(), capacity),
                out_keys);
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_scene_curve_values(ovrig_scene_t *scene, ovrig_path_id_t attribute,
                         double start, double end, uint32_t count,
                         double *out_values)
try {
    UsdAttribute attr;
    if (const ovrig_status_t s = NeedAttribute(scene, attribute, &attr,
                                               "ovrig_scene_curve_values")) {
        return s;
    }
    if (!out_values || count < 2 || count > 4096 || !std::isfinite(start) ||
        !std::isfinite(end)) {
        return Fail(OVRIG_INVALID_ARGUMENT,
                    "ovrig_scene_curve_values: needs 2 to 4096 values "
                    "between finite times");
    }
    for (uint32_t i = 0; i < count; ++i) {
        const double t = start + (end - start) * double(i) / double(count - 1);
        out_values[i] = ovrig::AttributeNumber(attr, t);
    }
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_scene_curve_preview(ovrig_scene_t *scene, ovrig_path_id_t attribute,
                          const ovrig_curve_op_t *raw, double start, double end,
                          uint32_t count, double *out_values,
                          ovrig_key_t *out_keys, uint32_t capacity,
                          uint32_t *out_count)
try {
    UsdAttribute attr;
    if (const ovrig_status_t s = NeedAttribute(scene, attribute, &attr,
                                               "ovrig_scene_curve_preview")) {
        return s;
    }
    ovrig::CurveOp op;
    if (!out_values || !out_count || (capacity && !out_keys) || count < 2 ||
        count > 4096 || !std::isfinite(start) || !std::isfinite(end) ||
        !ovrig::ReadCurveOp(raw, &op)) {
        return Fail(OVRIG_INVALID_ARGUMENT,
                    "ovrig_scene_curve_preview: needs a curve edit and 2 to "
                    "4096 values between finite times");
    }
    if (!ovrig::IsCurveAttribute(attr)) {
        return Fail(OVRIG_INVALID_ARGUMENT,
                    "ovrig_scene_curve_preview: " + attr.GetPath().GetString() +
                        " is not an animatable float, double or half");
    }
    TsSpline spline = ovrig::CurveSpline(attr);
    std::string why;
    if (const ovrig_status_t status =
            ovrig::ApplyCurveOp(&spline, ovrig::IsSampledCurve(attr), op,
                                ovrig::AttributeNumber(attr, op.time), &why)) {
        return Fail(status, "ovrig_scene_curve_preview: " +
                                attr.GetPath().GetString() + " " + why);
    }
    for (uint32_t i = 0; i < count; ++i) {
        const double t = start + (end - start) * double(i) / double(count - 1);
        out_values[i] = ovrig::CurveValue(spline, t);
    }
    std::vector<ovrig_key_t> keys;
    ovrig::CurveKeys(spline, &keys);
    *out_count = uint32_t(keys.size());
    std::copy_n(keys.begin(), std::min<size_t>(keys.size(), capacity),
                out_keys);
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_scene_preview_curves(ovrig_scene_t *scene,
                           const ovrig_path_id_t *attributes,
                           const ovrig_curve_op_t *ops, uint32_t count)
try {
    if (!scene || (count && (!attributes || !ops))) {
        return Fail(OVRIG_INVALID_ARGUMENT, "ovrig_scene_preview_curves: null");
    }
    std::map<SdfPath, TsSpline> next;
    for (uint32_t i = 0; i < count; ++i) {
        UsdAttribute attr;
        if (const ovrig_status_t s = NeedAttribute(
                scene, attributes[i], &attr, "ovrig_scene_preview_curves")) {
            return s;
        }
        ovrig::CurveOp op;
        if (!ovrig::ReadCurveOp(&ops[i], &op) ||
            !ovrig::IsCurveAttribute(attr)) {
            return Fail(
                OVRIG_INVALID_ARGUMENT,
                "ovrig_scene_preview_curves: " + attr.GetPath().GetString() +
                    " needs a curve edit of an animatable float, "
                    "double or half");
        }
        const auto made = next.find(attr.GetPath());
        TsSpline spline =
            made != next.end() ? made->second : ovrig::CurveSpline(attr);
        std::string why;
        if (const ovrig_status_t status = ovrig::ApplyCurveOp(
                &spline, ovrig::IsSampledCurve(attr), op,
                ovrig::AttributeNumber(attr, op.time), &why)) {
            return Fail(status, "ovrig_scene_preview_curves: " +
                                    attr.GetPath().GetString() + " " + why);
        }
        next[attr.GetPath()] = spline;
    }
    if (next.empty() && scene->curvePreviews.empty()) {
        return OVRIG_OK;
    }
    std::swap(next, scene->curvePreviews);
    const ovrig_status_t status = ApplySceneOverrides(*scene);
    if (status != OVRIG_OK) {
        std::swap(next, scene->curvePreviews);
    }
    return status;
}
OVRIG_GUARD

ovrig_status_t
ovrig_scene_picker_count(ovrig_scene_t *scene, uint32_t *out_count)
try {
    if (!scene || !out_count) {
        return Fail(OVRIG_INVALID_ARGUMENT, "ovrig_scene_picker_count: null");
    }
    if (scene->pickersStale) {
        scene->ReadPickers();
    }
    *out_count = uint32_t(scene->pickers.size());
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_scene_picker_info(ovrig_scene_t *scene, uint32_t picker,
                        ovrig_picker_info_t *out_info)
try {
    if (!scene || !out_info) {
        return Fail(OVRIG_INVALID_ARGUMENT, "ovrig_scene_picker_info: null");
    }
    if (picker >= scene->pickers.size()) {
        return Fail(OVRIG_NOT_FOUND, "ovrig_scene_picker_info: no such picker");
    }
    const Picker &p = scene->pickers[picker];
    *out_info = p.info;
    out_info->label = View(p.label);
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_scene_picker_panel(ovrig_scene_t *scene, uint32_t picker, uint32_t panel,
                         ovrig_picker_panel_t *out_panel)
try {
    if (!scene || !out_panel) {
        return Fail(OVRIG_INVALID_ARGUMENT, "ovrig_scene_picker_panel: null");
    }
    if (picker >= scene->pickers.size() ||
        panel >= scene->pickers[picker].panels.size()) {
        return Fail(OVRIG_NOT_FOUND, "ovrig_scene_picker_panel: no such panel");
    }
    const PickerPanel &p = scene->pickers[picker].panels[panel];
    *out_panel = p.record;
    out_panel->label = View(p.label);
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_scene_picker_button(ovrig_scene_t *scene, uint32_t picker,
                          uint32_t button, ovrig_picker_button_t *out_button)
try {
    if (!scene || !out_button) {
        return Fail(OVRIG_INVALID_ARGUMENT, "ovrig_scene_picker_button: null");
    }
    if (picker >= scene->pickers.size() ||
        button >= scene->pickers[picker].buttons.size()) {
        return Fail(OVRIG_NOT_FOUND,
                    "ovrig_scene_picker_button: no such button");
    }
    const PickerButton &b = scene->pickers[picker].buttons[button];
    ovrig_picker_button_t &r = *out_button;
    r = b.record;
    r.shape = View(b.shape);
    r.direction = View(b.direction);
    r.text = View(b.text);
    r.text_align = View(b.textAlign);
    r.command = View(b.command);
    r.mode = View(b.mode);
    r.polygon = b.polygon.data();
    r.polygon_count = uint32_t(b.polygon.size() / 2);
    r.bezier = b.bezier.data();
    r.bezier_count = uint32_t(b.bezier.size() / 2);
    r.controls = b.controls.data();
    r.control_count = uint32_t(b.controls.size());
    r.attribute_labels = b.labelViews.data();
    r.attribute_label_count = uint32_t(b.labelViews.size());
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_scene_controls(ovrig_scene_t *scene, ovrig_path_id_t scope,
                     ovrig_path_id_t *out_controls, uint32_t capacity,
                     uint32_t *out_count)
try {
    if (!scene || !out_count || (capacity && !out_controls)) {
        return Fail(OVRIG_INVALID_ARGUMENT, "ovrig_scene_controls: null");
    }
    std::vector<UsdPrim> prims;
    if (!scene->ControlsUnder(scope, &prims)) {
        return Fail(OVRIG_NOT_FOUND, "ovrig_scene_controls: unknown scope id");
    }
    std::vector<ovrig_path_id_t> ids;
    for (const UsdPrim &prim : prims) {
        ids.push_back(scene->InternPath(prim.GetPath()));
    }
    return CopyIds(ids, out_controls, capacity, out_count);
}
OVRIG_GUARD

ovrig_status_t
ovrig_scene_pose_channels(ovrig_scene_t *scene, ovrig_path_id_t prim,
                          bool authored_only, ovrig_path_id_t *out_attributes,
                          uint32_t capacity, uint32_t *out_count)
try {
    SdfPath path;
    if (const ovrig_status_t s =
            NeedPath(scene, prim, &path, "ovrig_scene_pose_channels")) {
        return s;
    }
    if (!out_count || (capacity && !out_attributes)) {
        return Fail(OVRIG_INVALID_ARGUMENT, "ovrig_scene_pose_channels: null");
    }
    const UsdPrim usdPrim = scene->stage->GetPrimAtPath(path);
    if (!usdPrim) {
        return Fail(OVRIG_NOT_FOUND,
                    "ovrig_scene_pose_channels: no prim " + path.GetString());
    }
    const std::set<SdfPath> &driven = scene->Driven();
    std::vector<ovrig_path_id_t> ids;
    for (const UsdAttribute &attr : usdPrim.GetAttributes()) {
        if (!IsPoseChannelName(attr.GetName().GetString()) ||
            driven.count(attr.GetPath()) ||
            (authored_only && !attr.HasAuthoredValue())) {
            continue;
        }
        ids.push_back(scene->InternPath(attr.GetPath()));
    }
    return CopyIds(ids, out_attributes, capacity, out_count);
}
OVRIG_GUARD

ovrig_status_t
ovrig_scene_channels(ovrig_scene_t *scene, ovrig_path_id_t prim,
                     ovrig_channel_t *out_channels, uint32_t capacity,
                     uint32_t *out_count)
try {
    SdfPath path;
    if (const ovrig_status_t s =
            NeedPath(scene, prim, &path, "ovrig_scene_channels")) {
        return s;
    }
    if (!out_count || (capacity && !out_channels)) {
        return Fail(OVRIG_INVALID_ARGUMENT, "ovrig_scene_channels: null");
    }
    const UsdPrim usdPrim = scene->stage->GetPrimAtPath(path);
    if (!usdPrim) {
        return Fail(OVRIG_NOT_FOUND,
                    "ovrig_scene_channels: no prim " + path.GetString());
    }
    double metersPerUnit = UsdGeomGetStageMetersPerUnit(scene->stage);
    if (!(metersPerUnit > 0.0)) {
        metersPerUnit = 1.0;
    }
    std::string translateUnit = UnitLabel(metersPerUnit);
    double unitScale = 1.0;
    const UsdAttribute scaleFactor =
        usdPrim.GetAttribute(TfToken("avars:unitScaleFactor"));
    VtValue factor;
    if (scaleFactor && scaleFactor.Get(&factor, UsdTimeCode(scene->time)) &&
        OneNumber(factor, &unitScale) && std::fabs(unitScale - 1.0) > 1e-9) {
        // The avar is multiplied by unitScaleFactor before it becomes a
        // distance, so the label says so.
        char text[32];
        std::snprintf(text, sizeof(text), "x%g ", unitScale);
        translateUnit = text + translateUnit;
    }

    const std::set<SdfPath> &driven = scene->Driven();
    struct Sorted {
        size_t kindRank, schemaRank;
        std::string name;
        ovrig_scene::ChannelRecord record;
    };
    std::vector<Sorted> sorted;
    for (const UsdAttribute &attr : usdPrim.GetAttributes()) {
        const std::string name = attr.GetName().GetString();
        if (!IsRigChannelName(name)) {
            continue;
        }
        ovrig_scene::ChannelRecord record;
        ovrig_channel_t &raw = record.raw;
        const size_t rank = SchemaRank(name, &raw.kind);
        raw.attribute = scene->InternPath(attr.GetPath());
        raw.type = ChannelType(attr);
        raw.driven = driven.count(attr.GetPath()) != 0;
        raw.config = !IsPoseChannelName(name);
        raw.animated = attr.GetNumTimeSamples() > 0;
        const bool numeric = raw.type == OVRIG_CHANNEL_FLOAT ||
                             raw.type == OVRIG_CHANNEL_INT ||
                             raw.type == OVRIG_CHANNEL_BOOL;
        raw.editable = numeric && !raw.driven && name != "avars:defaultSpace" &&
                       name != "avars:rotationSign";
        raw.limited = (raw.type == OVRIG_CHANNEL_FLOAT ||
                       raw.type == OVRIG_CHANNEL_INT) &&
                      AuthoredLimits(attr, &raw.minimum, &raw.maximum);
        if (!raw.limited) {
            raw.minimum = 0.0;
            raw.maximum = 1.0;
            if (raw.type == OVRIG_CHANNEL_INT) {
                raw.maximum = 10.0;
            } else if (raw.type == OVRIG_CHANNEL_FLOAT) {
                if (raw.kind == OVRIG_CHANNEL_TRANSLATE) {
                    raw.maximum = 1.0 / metersPerUnit;
                    raw.minimum = -raw.maximum;
                } else if (raw.kind == OVRIG_CHANNEL_ROTATE) {
                    raw.minimum = -180.0;
                    raw.maximum = 180.0;
                } else if (raw.kind == OVRIG_CHANNEL_SCALE ||
                           name == "avars:unitScaleFactor") {
                    raw.maximum = 2.0;
                }
            }
        }
        raw.fallback = numeric ? FallbackValue(usdPrim, attr, raw.kind) : 0.0;
        record.name = name;
        if (raw.kind == OVRIG_CHANNEL_TRANSLATE) {
            record.unit = translateUnit;
        } else if (raw.kind == OVRIG_CHANNEL_ROTATE) {
            record.unit = "deg";
        }
        sorted.push_back({size_t(raw.kind), rank, name, std::move(record)});
    }
    std::sort(sorted.begin(), sorted.end(),
              [](const Sorted &a, const Sorted &b) {
                  return std::tie(a.kindRank, a.schemaRank, a.name) <
                         std::tie(b.kindRank, b.schemaRank, b.name);
              });
    scene->channels.clear();
    for (Sorted &entry : sorted) {
        scene->channels.push_back(std::move(entry.record));
    }
    // The views point into the records, which no longer move.
    for (ovrig_scene::ChannelRecord &record : scene->channels) {
        record.raw.name = View(record.name);
        record.raw.unit = View(record.unit);
    }
    *out_count = uint32_t(scene->channels.size());
    for (uint32_t i = 0; i < std::min(*out_count, capacity); ++i) {
        out_channels[i] = scene->channels[i].raw;
    }
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_scene_controls_drawn(ovrig_scene_t *scene,
                           const ovrig_path_id_t *controls, uint32_t count,
                           uint8_t *out_drawn)
try {
    if (!scene || (count && (!controls || !out_drawn))) {
        return Fail(OVRIG_INVALID_ARGUMENT, "ovrig_scene_controls_drawn: null");
    }
    std::vector<UsdPrim> prims(count);
    for (uint32_t i = 0; i < count; ++i) {
        SdfPath path;
        if (scene->Path(controls[i], &path)) {
            prims[i] = scene->stage->GetPrimAtPath(path);
        }
    }
    static const TfToken kScales[] = {TfToken("guide:scaleX"),
                                      TfToken("guide:scaleY"),
                                      TfToken("guide:scaleZ")};
    const UsdTimeCode time(scene->time);
    const auto collapsed = [&](const UsdPrim &prim) {
        return std::all_of(
            std::begin(kScales), std::end(kScales), [&](const TfToken &name) {
                const UsdAttribute scale = prim.GetAttribute(name);
                VtValue value;
                double number = 1.0;
                return scale && scale.Get(&value, time) &&
                       OneNumber(value, &number) && number == 0.0;
            });
    };
    // A box around a character asks this of hundreds of controls at once.
    WorkParallelForN(
        count,
        [&](size_t first, size_t end) {
            for (size_t i = first; i < end; ++i) {
                out_drawn[i] = prims[i] && !collapsed(prims[i]);
            }
        },
        16);
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_scene_controls_visible(ovrig_scene_t *scene, ovrig_path_id_t scope,
                             bool *out_visible)
try {
    if (!scene || !out_visible) {
        return Fail(OVRIG_INVALID_ARGUMENT,
                    "ovrig_scene_controls_visible: null");
    }
    std::vector<UsdPrim> prims;
    if (!scene->ControlsUnder(scope, &prims)) {
        return Fail(OVRIG_NOT_FOUND,
                    "ovrig_scene_controls_visible: unknown scope id");
    }
    bool governed = false;
    bool visible = true;
    const UsdTimeCode time(scene->time);
    for (const UsdPrim &prim : prims) {
        if (scene->RigHidden(prim)) {
            continue;
        }
        governed = true;
        visible = visible && UsdGeomImageable(prim).ComputeVisibility(time) !=
                                 UsdGeomTokens->invisible;
    }
    *out_visible = governed && visible;
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_scene_set_controls_visible(ovrig_scene_t *scene, ovrig_path_id_t scope,
                                 bool visible)
try {
    if (!scene) {
        return Fail(OVRIG_INVALID_ARGUMENT,
                    "ovrig_scene_set_controls_visible: null");
    }
    std::vector<UsdPrim> prims;
    if (!scene->ControlsUnder(scope, &prims)) {
        return Fail(OVRIG_NOT_FOUND,
                    "ovrig_scene_set_controls_visible: unknown scope id");
    }
    std::vector<UsdAttribute> attrs;
    for (const UsdPrim &prim : prims) {
        if (const UsdAttribute attr =
                UsdGeomImageable(prim).GetVisibilityAttr()) {
            attrs.push_back(attr);
        }
    }
    FinishCompile(*scene);
    const ovrig::LayerLock lock(ovrig::LayerLock::Now{});
    UsdEditContext context(scene->stage, scene->stage->GetSessionLayer());
    SdfChangeBlock block;
    for (UsdAttribute &attr : attrs) {
        if (visible) {
            attr.Clear();
        } else {
            attr.Set(UsdGeomTokens->invisible);
        }
    }
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_scene_limbs(ovrig_scene_t *scene, ovrig_limb_t *out_limbs,
                  uint32_t capacity, uint32_t *out_count)
try {
    if (!scene || !out_count || (capacity && !out_limbs)) {
        return Fail(OVRIG_INVALID_ARGUMENT, "ovrig_scene_limbs: null");
    }
    const std::vector<ovrig_limb_t> &limbs = scene->Limbs();
    *out_count = uint32_t(limbs.size());
    std::copy_n(limbs.begin(), std::min<size_t>(limbs.size(), capacity),
                out_limbs);
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_scene_space_switches(ovrig_scene_t *scene,
                           ovrig_space_switch_t *out_switches,
                           uint32_t capacity, uint32_t *out_count)
try {
    if (!scene || !out_count || (capacity && !out_switches)) {
        return Fail(OVRIG_INVALID_ARGUMENT, "ovrig_scene_space_switches: null");
    }
    const auto &switches = scene->SpaceSwitches();
    *out_count = uint32_t(switches.size());
    for (size_t i = 0; i < std::min<size_t>(switches.size(), capacity); ++i) {
        out_switches[i] = switches[i].raw;
    }
    return OVRIG_OK;
}
OVRIG_GUARD

namespace {

const TfToken &
EnabledToken()
{
    static const TfToken kEnabled("inputs:enabled");
    return kEnabled;
}

// inputs:enabled at the scene time; a mover with none is on.
bool
DeformerEnabled(const UsdPrim &mover, double time)
{
    const UsdAttribute attr = mover.GetAttribute(EnabledToken());
    VtValue value;
    if (!attr || !attr.Get(&value, UsdTimeCode(time)) ||
        !value.IsHolding<bool>()) {
        return true;
    }
    return value.UncheckedGet<bool>();
}

// Removes a prim spec the session layer no longer needs, and each parent
// that only held it.
void
RemoveInertSpecs(const SdfLayerHandle &layer, SdfPath path)
{
    while (!path.IsEmpty() && path != SdfPath::AbsoluteRootPath()) {
        const SdfPrimSpecHandle spec = layer->GetPrimAtPath(path);
        if (!spec) {
            return;
        }
        layer->RemovePrimIfInert(spec);
        if (layer->GetPrimAtPath(path)) {
            return;
        }
        path = path.GetParentPath();
    }
}

} // namespace

ovrig_status_t
ovrig_scene_deformers(ovrig_scene_t *scene, ovrig_deformer_t *out_deformers,
                      uint32_t capacity, uint32_t *out_count)
try {
    if (!scene || !out_count || (capacity && !out_deformers)) {
        return Fail(OVRIG_INVALID_ARGUMENT, "ovrig_scene_deformers: null");
    }
    const auto answer = [&] {
        *out_count = uint32_t(scene->deformers.size());
        std::copy_n(scene->deformers.begin(),
                    std::min<size_t>(scene->deformers.size(), capacity),
                    out_deformers);
        return OVRIG_OK;
    };
    if (!scene->deformersStale) {
        if (scene->deformersTime != scene->time) {
            // Of another time, and only what is on can be another.
            for (ovrig_deformer_t &one : scene->deformers) {
                SdfPath mover;
                scene->Path(one.mover, &mover);
                one.enabled = DeformerEnabled(
                    scene->stage->GetPrimAtPath(mover), scene->time);
            }
            scene->deformersTime = scene->time;
        }
        if (scene->deformersRigs != scene->CompiledRigs()) {
            // Compiled again, and only their order can be another.
            const std::map<SdfPath, int> ordinals = scene->MoverOrdinals();
            for (ovrig_deformer_t &one : scene->deformers) {
                SdfPath mover;
                scene->Path(one.mover, &mover);
                const auto it = ordinals.find(mover);
                one.ordinal = it == ordinals.end() ? -1 : it->second;
            }
            scene->deformersRigs = scene->CompiledRigs();
        }
        return answer();
    }
    const SdfLayerHandle session = scene->stage->GetSessionLayer();
    const std::vector<ovrig_scene::Deformer> found = scene->FindDeformers();
    scene->deformers.clear();
    scene->deformerTypes.clear();
    for (const ovrig_scene::Deformer &entry : found) {
        scene->deformerTypes.push_back(entry.mover.GetTypeName().GetString());
    }
    static const TfToken kWeightObject(
        rigExec::SchemaAttrText::rigExecWeightObject);
    const std::map<SdfPath, int> ordinals = scene->MoverOrdinals();
    for (size_t i = 0; i < found.size(); ++i) {
        const UsdPrim &mover = found[i].mover;
        ovrig_deformer_t raw{};
        raw.mover = scene->InternPath(mover.GetPath());
        raw.mesh = scene->InternPath(found[i].mesh);
        raw.weight =
            scene->InternPath(ovrig_scene::FirstTarget(mover, kWeightObject));
        const auto ordinal = ordinals.find(mover.GetPath());
        raw.ordinal = ordinal == ordinals.end() ? -1 : ordinal->second;
        raw.type_name = View(scene->deformerTypes[i]);
        raw.enabled = DeformerEnabled(mover, scene->time);
        raw.toggled = bool(session->GetAttributeAtPath(
            mover.GetPath().AppendProperty(EnabledToken())));
        scene->deformers.push_back(raw);
    }
    scene->deformersStale = false;
    scene->deformersTime = scene->time;
    scene->deformersRigs = scene->CompiledRigs();
    return answer();
}
OVRIG_GUARD

ovrig_status_t
ovrig_scene_set_deformers_enabled(ovrig_scene_t *scene,
                                  const ovrig_path_id_t *movers,
                                  const bool *enabled, uint32_t count)
try {
    if (!scene || (count && (!movers || !enabled))) {
        return Fail(OVRIG_INVALID_ARGUMENT,
                    "ovrig_scene_set_deformers_enabled: null");
    }
    std::set<SdfPath> known;
    for (const ovrig_scene::Deformer &entry : scene->FindDeformers()) {
        known.insert(entry.mover.GetPath());
    }
    std::vector<SdfPath> paths(count);
    for (uint32_t i = 0; i < count; ++i) {
        if (!scene->Path(movers[i], &paths[i]) || !known.count(paths[i])) {
            return Fail(OVRIG_NOT_FOUND,
                        "ovrig_scene_set_deformers_enabled: not a deformer");
        }
    }
    const SdfLayerHandle session = scene->stage->GetSessionLayer();
    FinishCompile(*scene);
    const ovrig::LayerLock lock(ovrig::LayerLock::Now{});
    SdfChangeBlock block;
    for (uint32_t i = 0; i < count; ++i) {
        const SdfPrimSpecHandle prim = SdfCreatePrimInLayer(session, paths[i]);
        if (!prim) {
            return Fail(OVRIG_ERROR,
                        "ovrig_scene_set_deformers_enabled: no session spec");
        }
        SdfAttributeSpecHandle attr = session->GetAttributeAtPath(
            paths[i].AppendProperty(EnabledToken()));
        if (!attr) {
            attr = SdfAttributeSpec::New(prim, EnabledToken().GetString(),
                                         SdfValueTypeNames->Bool);
        }
        if (!attr) {
            return Fail(OVRIG_ERROR,
                        "ovrig_scene_set_deformers_enabled: no session spec");
        }
        attr->SetDefaultValue(VtValue(enabled[i]));
    }
    // Whether a rig takes it up as it is, ovrig_scene_compile finds out.
    scene->compileDue = scene->compileDue || (scene->evaluatesLater && count);
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_scene_reset_deformers(ovrig_scene_t *scene)
try {
    if (!scene) {
        return Fail(OVRIG_INVALID_ARGUMENT,
                    "ovrig_scene_reset_deformers: null");
    }
    const SdfLayerHandle session = scene->stage->GetSessionLayer();
    const std::vector<ovrig_scene::Deformer> found = scene->FindDeformers();
    FinishCompile(*scene);
    const ovrig::LayerLock lock(ovrig::LayerLock::Now{});
    SdfChangeBlock block;
    for (const ovrig_scene::Deformer &entry : found) {
        const SdfPath path = entry.mover.GetPath();
        const SdfAttributeSpecHandle attr =
            session->GetAttributeAtPath(path.AppendProperty(EnabledToken()));
        const SdfPrimSpecHandle prim = session->GetPrimAtPath(path);
        if (!attr || !prim) {
            continue;
        }
        // Remove the spec, not just its value: an empty spec still counts
        // as an opinion on the attribute.
        prim->RemoveProperty(attr);
        RemoveInertSpecs(session, path);
    }
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_scene_touch_regions(ovrig_scene_t *scene,
                          ovrig_touch_region_t *out_regions, uint32_t capacity,
                          uint32_t *out_count)
try {
    if (!scene || !out_count || (capacity && !out_regions)) {
        return Fail(OVRIG_INVALID_ARGUMENT, "ovrig_scene_touch_regions: null");
    }
    const ovrig::TouchIndex &touch = scene->Touch();
    scene->touchRegions.clear();
    for (const ovrig::TouchRegion &region : touch.Regions()) {
        ovrig_touch_region_t raw{};
        raw.region = scene->InternPath(region.region);
        raw.mesh = scene->InternPath(region.mesh);
        raw.control = scene->InternPath(region.control);
        for (int k = 0; k < 4; ++k) {
            raw.color[k] = region.color[k];
        }
        for (int k = 0; k < 3; ++k) {
            raw.hover[k] = region.hover[k];
            raw.lead[k] = region.lead[k];
            raw.selected[k] = region.selected[k];
        }
        scene->touchRegions.push_back(raw);
    }
    *out_count = uint32_t(scene->touchRegions.size());
    std::copy_n(scene->touchRegions.begin(),
                std::min<size_t>(scene->touchRegions.size(), capacity),
                out_regions);
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_scene_guide_lines(ovrig_scene_t *scene, ovrig_guide_line_t *out_lines,
                        uint32_t capacity, uint32_t *out_count)
try {
    if (!scene || !out_count || (capacity && !out_lines)) {
        return Fail(OVRIG_INVALID_ARGUMENT, "ovrig_scene_guide_lines: null");
    }
    if (scene->guidesStale) {
        std::vector<UsdPrim> controls;
        scene->ControlsUnder(OVRIG_INVALID_PATH_ID, &controls);
        scene->guides.Build(controls);
        scene->guidesStale = false;
        scene->guideLinesEdits = 0;
    }
    if (scene->guideLinesEdits != scene->wireEdits) {
        scene->guides.Lines(UsdTimeCode(scene->time), &scene->guideLines);
        scene->guideLinesEdits = scene->wireEdits;
        scene->guideLinesTime = scene->time;
    } else if (scene->guides.Varies() && scene->guideLinesTime != scene->time) {
        scene->guides.LinesAt(UsdTimeCode(scene->time), &scene->guideLines);
        scene->guideLinesTime = scene->time;
    }
    const std::vector<ovrig::GuideLine> &lines = scene->guideLines;
    for (size_t i = 0; i < std::min<size_t>(lines.size(), capacity); ++i) {
        ovrig_guide_line_t &raw = out_lines[i];
        raw.control = scene->InternPath(lines[i].control);
        for (int k = 0; k < 4; ++k) {
            raw.rgba[k] = lines[i].rgba[k];
        }
        raw.first = lines[i].first;
        raw.count = lines[i].count;
    }
    *out_count = uint32_t(lines.size());
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_scene_guide_points(ovrig_scene_t *scene, float *out_xyz,
                         uint32_t capacity, uint32_t *out_count)
try {
    if (!scene || !out_count || (capacity && !out_xyz)) {
        return Fail(OVRIG_INVALID_ARGUMENT, "ovrig_scene_guide_points: null");
    }
    const std::vector<GfVec3f> &points = scene->guides.Points();
    for (size_t i = 0; i < std::min<size_t>(points.size(), capacity); ++i) {
        for (int k = 0; k < 3; ++k) {
            out_xyz[3 * i + k] = points[i][k];
        }
    }
    *out_count = uint32_t(points.size());
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_scene_touch_meshes(ovrig_scene_t *scene, ovrig_touch_mesh_t *out_meshes,
                         uint32_t capacity, uint32_t *out_count)
try {
    if (!scene || !out_count || (capacity && !out_meshes)) {
        return Fail(OVRIG_INVALID_ARGUMENT, "ovrig_scene_touch_meshes: null");
    }
    const ovrig::TouchIndex &touch = scene->Touch();
    uint32_t n = 0;
    for (const auto &mesh : touch.Meshes()) {
        GfVec3d lo, hi;
        if (!mesh->valid || !mesh->touched ||
            !mesh->geometry.GetWorldBounds(&lo, &hi)) {
            continue;
        }
        if (n < capacity) {
            ovrig_touch_mesh_t &raw = out_meshes[n];
            raw.mesh = scene->InternPath(mesh->path);
            for (int k = 0; k < 3; ++k) {
                raw.lo[k] = lo[k];
                raw.hi[k] = hi[k];
            }
        }
        ++n;
    }
    *out_count = n;
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_scene_touch_cast(ovrig_scene_t *scene, const double origin[3],
                       const double direction[3], ovrig_touch_hit_t *out_hit)
try {
    if (!scene || !origin || !direction || !out_hit) {
        return Fail(OVRIG_INVALID_ARGUMENT, "ovrig_scene_touch_cast: null");
    }
    const GfVec3d d(direction[0], direction[1], direction[2]);
    if (d.GetLength() <= 0.0) {
        return Fail(OVRIG_INVALID_ARGUMENT,
                    "ovrig_scene_touch_cast: no direction");
    }
    const ovrig::TouchIndex &touch = scene->Touch();
    size_t mesh = 0;
    int region = -1;
    double distance = 0.0;
    // Every drawn mesh takes part, so a prop, hair or a hand held up in
    // front of the skin hides it: a ray whose first mesh has no touch
    // regions touches nothing.
    if (!touch.Cast(GfVec3d(origin[0], origin[1], origin[2]), d, &mesh, &region,
                    &distance, /*drawn=*/true) ||
        !touch.Meshes()[mesh]->touched) {
        return OVRIG_NOT_FOUND;
    }
    *out_hit = ovrig_touch_hit_t{};
    out_hit->mesh = scene->InternPath(touch.Meshes()[mesh]->path);
    out_hit->region = region < 0
                          ? OVRIG_INVALID_PATH_ID
                          : scene->InternPath(touch.Regions()[region].region);
    out_hit->distance = distance;
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_scene_touch_trees(ovrig_scene_t *scene, uint32_t *out_meshes,
                        uint32_t *out_ready, uint64_t *out_built)
try {
    if (!scene || !out_meshes || !out_ready || !out_built) {
        return Fail(OVRIG_INVALID_ARGUMENT, "ovrig_scene_touch_trees: null");
    }
    *out_meshes = *out_ready = 0;
    *out_built = 0;
    for (const auto &mesh : scene->Touch().Meshes()) {
        if (!mesh->valid || !mesh->geometry.HasPoints()) {
            continue;
        }
        const size_t built = mesh->geometry.GetBuildCount();
        ++*out_meshes;
        *out_ready += built ? 1 : 0;
        *out_built += built;
    }
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_scene_mesh_cast(ovrig_scene_t *scene, const double origin[3],
                      const double direction[3], ovrig_mesh_hit_t *out_hit)
try {
    if (!scene || !origin || !direction || !out_hit) {
        return Fail(OVRIG_INVALID_ARGUMENT, "ovrig_scene_mesh_cast: null");
    }
    const GfVec3d from(origin[0], origin[1], origin[2]);
    const GfVec3d d(direction[0], direction[1], direction[2]);
    if (d.GetLength() <= 0.0) {
        return Fail(OVRIG_INVALID_ARGUMENT,
                    "ovrig_scene_mesh_cast: no direction");
    }
    const ovrig::TouchIndex &touch = scene->Touch();
    size_t mesh = 0;
    int region = -1;
    int face = -1;
    double distance = 0.0;
    if (!touch.Cast(from, d, &mesh, &region, &distance, true, &face)) {
        return OVRIG_NOT_FOUND;
    }
    const GfVec3d at = from + d.GetNormalized() * distance;
    *out_hit = ovrig_mesh_hit_t{};
    out_hit->mesh = scene->InternPath(touch.Meshes()[mesh]->path);
    out_hit->face = uint32_t(face);
    out_hit->point = uint32_t(std::max(touch.NearestPoint(mesh, face, at), 0));
    int edge[2] = {0, 0};
    touch.NearestEdge(mesh, face, at, edge);
    out_hit->edge[0] = uint32_t(std::max(edge[0], 0));
    out_hit->edge[1] = uint32_t(std::max(edge[1], 0));
    for (int k = 0; k < 3; ++k) {
        out_hit->position[k] = at[k];
    }
    out_hit->distance = distance;
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_scene_touch_polygons(ovrig_scene_t *scene, ovrig_path_id_t region,
                           uint32_t *out_counts, uint32_t face_capacity,
                           uint32_t *out_faces, float *out_xyz,
                           uint32_t point_capacity, uint32_t *out_points)
try {
    SdfPath path;
    if (!scene || !out_faces || !out_points || (face_capacity && !out_counts) ||
        (point_capacity && !out_xyz) || !scene->Path(region, &path)) {
        return Fail(OVRIG_INVALID_ARGUMENT, "ovrig_scene_touch_polygons: null");
    }
    const ovrig::TouchIndex &touch = scene->Touch();
    const int index = touch.Find(path);
    if (index < 0) {
        return Fail(OVRIG_NOT_FOUND,
                    "ovrig_scene_touch_polygons: not a touch region");
    }
    std::vector<uint32_t> counts;
    std::vector<GfVec3f> points;
    touch.Polygons(index, &counts, &points);
    *out_faces = uint32_t(counts.size());
    *out_points = uint32_t(points.size());
    std::copy_n(counts.begin(), std::min<size_t>(counts.size(), face_capacity),
                out_counts);
    for (size_t i = 0; i < std::min<size_t>(points.size(), point_capacity);
         ++i) {
        for (int k = 0; k < 3; ++k) {
            out_xyz[3 * i + k] = points[i][k];
        }
    }
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_scene_touch_occluded(ovrig_scene_t *scene, const double eye[3],
                           const double *xyz, uint32_t count,
                           uint8_t *out_hidden)
try {
    if (!scene || !eye || (count && (!xyz || !out_hidden))) {
        return Fail(OVRIG_INVALID_ARGUMENT, "ovrig_scene_touch_occluded: null");
    }
    const ovrig::TouchIndex &touch = scene->Touch();
    const GfVec3d origin(eye[0], eye[1], eye[2]);
    // The wires of a character ask for thousands of these in a frame.
    const auto cast = [&](size_t first, size_t end) {
        for (size_t i = first; i < end; ++i) {
            const GfVec3d to =
                GfVec3d(xyz[3 * i], xyz[3 * i + 1], xyz[3 * i + 2]) - origin;
            const double away = to.GetLength();
            size_t mesh = 0;
            int region = -1;
            double distance = 0.0;
            out_hidden[i] =
                away > 0.0 &&
                touch.Cast(origin, to, &mesh, &region, &distance, true) &&
                distance < away * (1.0 - 1e-3);
        }
    };
    WorkParallelForN(count, cast, 64);
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_scene_touch_faces(ovrig_scene_t *scene, ovrig_path_id_t region,
                        ovrig_touch_face_t *out_faces, uint32_t capacity,
                        uint32_t *out_count)
try {
    SdfPath path;
    if (!scene || !out_count || (capacity && !out_faces) ||
        !scene->Path(region, &path)) {
        return Fail(OVRIG_INVALID_ARGUMENT, "ovrig_scene_touch_faces: null");
    }
    const ovrig::TouchIndex &touch = scene->Touch();
    const int index = touch.Find(path);
    if (index < 0) {
        return Fail(OVRIG_NOT_FOUND,
                    "ovrig_scene_touch_faces: not a touch region");
    }
    std::vector<GfVec3f> centers, normals;
    touch.Faces(index, &centers, &normals);
    *out_count = uint32_t(centers.size());
    for (size_t i = 0; i < std::min<size_t>(centers.size(), capacity); ++i) {
        for (int k = 0; k < 3; ++k) {
            out_faces[i].center[k] = centers[i][k];
            out_faces[i].normal[k] = normals[i][k];
        }
    }
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_scene_touch_outline(ovrig_scene_t *scene, ovrig_path_id_t region,
                          float *out_points, uint32_t capacity,
                          uint32_t *out_count)
try {
    SdfPath path;
    if (!scene || !out_count || (capacity && !out_points) ||
        !scene->Path(region, &path)) {
        return Fail(OVRIG_INVALID_ARGUMENT, "ovrig_scene_touch_outline: null");
    }
    const ovrig::TouchIndex &touch = scene->Touch();
    const int index = touch.Find(path);
    if (index < 0) {
        return Fail(OVRIG_NOT_FOUND,
                    "ovrig_scene_touch_outline: not a touch region");
    }
    const std::vector<GfVec3f> points = touch.Outline(index);
    const size_t segments = points.size() / 2;
    *out_count = uint32_t(segments);
    for (size_t i = 0; i < std::min<size_t>(segments, capacity) * 2; ++i) {
        for (int k = 0; k < 3; ++k) {
            out_points[i * 3 + k] = points[i][k];
        }
    }
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_scene_anim_layers(ovrig_scene_t *scene, ovrig_anim_layer_t *out_layers,
                        uint32_t capacity, uint32_t *out_count)
try {
    if (!scene || !out_count || (capacity && !out_layers)) {
        return Fail(OVRIG_INVALID_ARGUMENT, "ovrig_scene_anim_layers: null");
    }
    const UsdTimeCode time(scene->time);
    static const TfToken layerType("RigExecAnimLayer");
    static const TfToken moverType("RigExecFloatMathMover");
    static const TfToken activeKey("usdRigAnimLayers:active");
    static const TfToken rootType("RigExecRoot");
    std::vector<ovrig_anim_layer_t> layers;
    for (const UsdPrim &prim : scene->stage->Traverse()) {
        if (prim.GetTypeName() != layerType) {
            continue;
        }
        const UsdPrim stack = prim.GetParent();
        ovrig_anim_layer_t raw{};
        raw.layer = scene->InternPath(prim.GetPath());
        raw.stack = scene->InternPath(stack.GetPath());
        raw.rig = OVRIG_INVALID_PATH_ID;
        for (UsdPrim up = stack; up && !up.IsPseudoRoot();
             up = up.GetParent()) {
            if (up.GetTypeName() == rootType) {
                raw.rig = scene->InternPath(up.GetPath());
                break;
            }
        }
        float influence = 1.0f;
        if (UsdAttribute attr =
                prim.GetAttribute(TfToken("rigExec:influence"))) {
            attr.Get(&influence, time);
            if (attr.GetNumTimeSamples() > 0 || attr.HasSpline()) {
                raw.flags |= OVRIG_ANIM_LAYER_KEYED;
            }
        }
        raw.influence = influence;
        const auto read = [&prim](const char *name, auto fallback) {
            if (UsdAttribute attr = prim.GetAttribute(TfToken(name))) {
                attr.Get(&fallback);
            }
            return fallback;
        };
        const GfVec3f color = read("rigExec:color", GfVec3f(0.5f, 0.5f, 0.5f));
        for (int k = 0; k < 3; ++k) {
            raw.color[k] = color[k];
        }
        const TfToken blend = read("rigExec:blend", TfToken("combine"));
        raw.blend = blend == TfToken("replace") ? OVRIG_ANIM_BLEND_REPLACE
                                                : OVRIG_ANIM_BLEND_COMBINE;
        raw.mute = read("rigExec:mute", false) ? 1 : 0;
        raw.solo = read("rigExec:solo", false) ? 1 : 0;
        raw.lock = read("rigExec:lock", false) ? 1 : 0;
        for (const UsdPrim &child : prim.GetChildren()) {
            if (child.GetTypeName() == moverType) {
                ++raw.movers;
            }
        }
        // The active layer: the one the stack names, else its bottom one.
        UsdPrim named, bottom;
        const VtValue key = stack.GetCustomDataByKey(activeKey);
        for (const UsdPrim &sibling : stack.GetChildren()) {
            if (sibling.GetTypeName() != layerType) {
                continue;
            }
            bottom = sibling;
            if (key.IsHolding<std::string>() &&
                sibling.GetName().GetString() ==
                    key.UncheckedGet<std::string>()) {
                named = sibling;
            }
        }
        const bool active = named ? named == prim : bottom == prim;
        if (active) {
            raw.flags |= OVRIG_ANIM_LAYER_ACTIVE;
        }
        layers.push_back(raw);
    }
    *out_count = uint32_t(layers.size());
    std::copy_n(layers.begin(), std::min<size_t>(layers.size(), capacity),
                out_layers);
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_scene_display_name(ovrig_scene_t *scene, ovrig_path_id_t prim,
                         ovrig_str_t *out_name)
try {
    SdfPath path;
    if (const ovrig_status_t s =
            NeedPath(scene, prim, &path, "ovrig_scene_display_name");
        s != OVRIG_OK) {
        return s;
    }
    const UsdPrim usdPrim =
        path.IsPrimPath() ? scene->stage->GetPrimAtPath(path) : UsdPrim();
    if (!out_name || !usdPrim) {
        return Fail(OVRIG_NOT_FOUND,
                    "ovrig_scene_display_name: no prim " + path.GetString());
    }
    scene->displayName = ovrig::AnimLayerName(usdPrim);
    *out_name = View(scene->displayName);
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_scene_anim_layer_movers(ovrig_scene_t *scene, ovrig_path_id_t layer,
                              ovrig_path_id_t *out_movers, uint32_t capacity,
                              uint32_t *out_count)
try {
    if (!out_count || (capacity && !out_movers)) {
        return Fail(OVRIG_INVALID_ARGUMENT,
                    "ovrig_scene_anim_layer_movers: null");
    }
    SdfPath path;
    if (ovrig_status_t s =
            NeedPath(scene, layer, &path, "ovrig_scene_anim_layer_movers");
        s != OVRIG_OK) {
        return s;
    }
    static const TfToken layerType("RigExecAnimLayer");
    static const TfToken moverType("RigExecFloatMathMover");
    const UsdPrim prim = scene->stage->GetPrimAtPath(path);
    if (!prim || prim.GetTypeName() != layerType) {
        return Fail(OVRIG_NOT_FOUND,
                    "ovrig_scene_anim_layer_movers: not an animation layer");
    }
    uint32_t n = 0;
    for (const UsdPrim &child : prim.GetChildren()) {
        if (child.GetTypeName() != moverType) {
            continue;
        }
        if (n < capacity) {
            out_movers[n] = scene->InternPath(child.GetPath());
        }
        ++n;
    }
    *out_count = n;
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_scene_pose_interpolators(ovrig_scene_t *scene,
                               ovrig_pose_interpolator_t *out_interpolators,
                               uint32_t capacity, uint32_t *out_count)
try {
    if (!scene || !out_count || (capacity && !out_interpolators)) {
        return Fail(OVRIG_INVALID_ARGUMENT,
                    "ovrig_scene_pose_interpolators: null");
    }
    static const TfToken rootType("RigExecRoot");
    std::vector<UsdPrim> found;
    for (const SdfPath &path : scene->poses.Interpolators(scene->stage)) {
        found.push_back(scene->stage->GetPrimAtPath(path));
    }
    std::stable_sort(
        found.begin(), found.end(), [](const UsdPrim &a, const UsdPrim &b) {
            if (a.GetName() != b.GetName()) {
                return a.GetName().GetString() < b.GetName().GetString();
            }
            return a.GetPath() < b.GetPath();
        });
    std::vector<ovrig_pose_interpolator_t> list;
    list.reserve(found.size());
    for (const UsdPrim &prim : found) {
        ovrig_pose_interpolator_t raw{};
        raw.interpolator = scene->InternPath(prim.GetPath());
        raw.rig = OVRIG_INVALID_PATH_ID;
        for (UsdPrim up = prim.GetParent(); up && !up.IsPseudoRoot();
             up = up.GetParent()) {
            if (up.GetTypeName() == rootType) {
                raw.rig = scene->InternPath(up.GetPath());
                break;
            }
        }
        const SdfPath driver =
            ovrig_scene::FirstTarget(prim, TfToken("rigExec:driver"));
        raw.driver = driver.IsEmpty() ? OVRIG_INVALID_PATH_ID
                                      : scene->InternPath(driver);
        for (const UsdPrim &child : prim.GetChildren()) {
            if (child.GetTypeName() == PoseType()) {
                ++raw.poses;
            }
        }
        if (EnabledOf(prim)) {
            raw.flags |= OVRIG_POSE_ENABLED;
        }
        list.push_back(raw);
    }
    *out_count = uint32_t(list.size());
    std::copy_n(list.begin(), std::min<size_t>(list.size(), capacity),
                out_interpolators);
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_scene_interpolator_poses(ovrig_scene_t *scene,
                               ovrig_path_id_t interpolator,
                               ovrig_pose_t *out_poses, uint32_t capacity,
                               uint32_t *out_count)
try {
    if (!out_count || (capacity && !out_poses)) {
        return Fail(OVRIG_INVALID_ARGUMENT,
                    "ovrig_scene_interpolator_poses: null");
    }
    SdfPath path;
    if (ovrig_status_t s = NeedPath(scene, interpolator, &path,
                                    "ovrig_scene_interpolator_poses");
        s != OVRIG_OK) {
        return s;
    }
    const UsdPrim prim = scene->stage->GetPrimAtPath(path);
    if (!prim || prim.GetTypeName() != InterpolatorType()) {
        return Fail(OVRIG_NOT_FOUND,
                    "ovrig_scene_interpolator_poses: not a pose interpolator");
    }
    // The corrective a pose drives: the arrow runs pose.outputs:weight ->
    // blendInput.inputs:weight, so it is found by asking the blend
    // channels who they point at.
    const std::map<SdfPath, SdfPath> &driven =
        scene->poses.Driven(scene->stage);
    uint32_t n = 0;
    for (const UsdPrim &pose : PosesOf(prim)) {
        if (n < capacity) {
            ovrig_pose_t raw{};
            raw.pose = scene->InternPath(pose.GetPath());
            raw.weight = scene->InternPath(
                pose.GetPath().AppendProperty(TfToken("outputs:weight")));
            const auto it = driven.find(pose.GetPath());
            raw.target = it == driven.end() ? OVRIG_INVALID_PATH_ID
                                            : scene->InternPath(it->second);
            TfToken kind("swing");
            if (UsdAttribute attr =
                    pose.GetAttribute(TfToken("rigExec:poseType"))) {
                attr.Get(&kind);
            }
            raw.pose_type = kind == TfToken("twist")   ? OVRIG_POSE_TWIST
                            : kind == TfToken("whole") ? OVRIG_POSE_WHOLE
                                                       : OVRIG_POSE_SWING;
            if (EnabledOf(pose)) {
                raw.flags |= OVRIG_POSE_ENABLED;
            }
            if (IsNeutral(pose)) {
                raw.flags |= OVRIG_POSE_NEUTRAL;
            }
            out_poses[n] = raw;
        }
        ++n;
    }
    *out_count = n;
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_scene_pose_readers(ovrig_scene_t *scene, ovrig_path_id_t interpolator,
                         ovrig_pose_reader_t *out_readers, uint32_t capacity,
                         uint32_t *out_count)
try {
    if (!out_count || (capacity && !out_readers)) {
        return Fail(OVRIG_INVALID_ARGUMENT, "ovrig_scene_pose_readers: null");
    }
    SdfPath path;
    if (ovrig_status_t s =
            NeedPath(scene, interpolator, &path, "ovrig_scene_pose_readers");
        s != OVRIG_OK) {
        return s;
    }
    const UsdPrim prim = scene->stage->GetPrimAtPath(path);
    if (!prim || prim.GetTypeName() != InterpolatorType()) {
        return Fail(OVRIG_NOT_FOUND,
                    "ovrig_scene_pose_readers: not a pose interpolator");
    }
    *out_count = 0;
    const SdfPath driverPath =
        ovrig_scene::FirstTarget(prim, TfToken("rigExec:driver"));
    const UsdPrim driver = driverPath.IsEmpty()
                               ? UsdPrim()
                               : scene->stage->GetPrimAtPath(driverPath);
    if (!driver) {
        return OVRIG_OK;
    }
    // The driver's rest rotation in its namespace parent's frame. RigExec
    // measures the driver as restLocal^-1 * local, so a pose stands at
    // restLocal * rotation.
    GfQuatd rest(1.0);
    GfMatrix4d space(1.0);
    if (UsdAttribute attr = driver.GetAttribute(TfToken("rest:space"))) {
        if (attr.Get(&space)) {
            rest = space.GetOrthonormalized(false).ExtractRotationQuat();
        }
    }
    const UsdPrim parent = driver.GetParent();
    const ovrig_path_id_t frame = parent && !parent.IsPseudoRoot()
                                      ? scene->InternPath(parent.GetPath())
                                      : OVRIG_INVALID_PATH_ID;
    GfVec3d axis(1.0, 0.0, 0.0), side(0.0, 1.0, 0.0);
    TfToken twist("X");
    if (UsdAttribute attr = prim.GetAttribute(TfToken("rigExec:twistAxis"))) {
        attr.Get(&twist);
    }
    if (twist == TfToken("Y")) {
        axis = GfVec3d(0.0, 1.0, 0.0);
        side = GfVec3d(0.0, 0.0, 1.0);
    } else if (twist == TfToken("Z")) {
        axis = GfVec3d(0.0, 0.0, 1.0);
        side = GfVec3d(1.0, 0.0, 0.0);
    }
    uint32_t n = 0;
    for (const UsdPrim &pose : PosesOf(prim)) {
        if (n < capacity) {
            GfQuatf rotation(1.0f);
            float radius = 0.0f, falloff = 0.3f;
            TfToken kind("swing");
            if (UsdAttribute a =
                    pose.GetAttribute(TfToken("rigExec:rotation"))) {
                a.Get(&rotation);
            }
            if (UsdAttribute a =
                    pose.GetAttribute(TfToken("rigExec:rotationRadius"))) {
                a.Get(&radius);
            }
            if (UsdAttribute a =
                    pose.GetAttribute(TfToken("rigExec:falloff"))) {
                a.Get(&falloff);
            }
            if (UsdAttribute a =
                    pose.GetAttribute(TfToken("rigExec:poseType"))) {
                a.Get(&kind);
            }
            GfRotation carry;
            carry.SetQuat((rest * GfQuatd(rotation)).GetNormalized());
            const GfVec3d a = carry.TransformDir(axis).GetNormalized();
            const GfVec3d b = carry.TransformDir(side).GetNormalized();
            ovrig_pose_reader_t &raw = out_readers[n];
            raw = ovrig_pose_reader_t{};
            raw.pose = scene->InternPath(pose.GetPath());
            raw.frame = frame;
            for (int i = 0; i < 3; ++i) {
                raw.axis[i] = float(a[i]);
                raw.local_axis[i] = float(axis[i]);
                raw.side[i] = float(b[i]);
            }
            raw.radius = radius;
            raw.falloff = falloff;
            raw.pose_type = kind == TfToken("twist")   ? OVRIG_POSE_TWIST
                            : kind == TfToken("whole") ? OVRIG_POSE_WHOLE
                                                       : OVRIG_POSE_SWING;
            if (EnabledOf(pose)) {
                raw.flags |= OVRIG_POSE_ENABLED;
            }
            if (IsNeutral(pose)) {
                raw.flags |= OVRIG_POSE_NEUTRAL;
            }
        }
        ++n;
    }
    *out_count = n;
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_scene_published_values(ovrig_scene_t *scene, ovrig_path_id_t property,
                             double *out_values, uint32_t capacity,
                             uint32_t *out_count)
try {
    SdfPath path;
    if (const ovrig_status_t s =
            NeedPath(scene, property, &path, "ovrig_scene_published_values")) {
        return s;
    }
    if (!out_count || (capacity && !out_values)) {
        return Fail(OVRIG_INVALID_ARGUMENT,
                    "ovrig_scene_published_values: null");
    }
    if (scene->dirty) {
        scene->Evaluate();
    }
    const auto moved = rigExec::RigExecFrameDomain::MovedProperty;
    for (const Rig &rig : scene->rigs) {
        size_t index = 0;
        if (!rig.frame || !rig.frame->FindIndex(moved, path, &index)) {
            continue;
        }
        // Matches publish double arrays; a pose's weight is one float.
        const VtValue value = rig.frame->GetMovedValue(index);
        std::vector<double> values;
        if (value.IsHolding<VtDoubleArray>()) {
            const VtDoubleArray &a = value.UncheckedGet<VtDoubleArray>();
            values.assign(a.cbegin(), a.cend());
        } else if (value.IsHolding<VtFloatArray>()) {
            const VtFloatArray &a = value.UncheckedGet<VtFloatArray>();
            values.assign(a.cbegin(), a.cend());
        } else if (value.IsHolding<double>()) {
            values.push_back(value.UncheckedGet<double>());
        } else if (value.IsHolding<float>()) {
            values.push_back(value.UncheckedGet<float>());
        } else {
            continue;
        }
        *out_count = uint32_t(values.size());
        std::copy_n(values.data(), std::min<size_t>(values.size(), capacity),
                    out_values);
        return OVRIG_OK;
    }
    return Fail(OVRIG_NOT_FOUND, "ovrig_scene_published_values: no rig "
                                 "published " +
                                     path.GetString());
}
OVRIG_GUARD

ovrig_status_t
ovrig_scene_rig_count(ovrig_scene_t *scene, uint32_t *out_count)
try {
    if (!scene || !out_count) {
        return Fail(OVRIG_INVALID_ARGUMENT, "ovrig_scene_rig_count: null");
    }
    *out_count = uint32_t(scene->rigs.size());
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_scene_rig_root(ovrig_scene_t *scene, uint32_t index,
                     ovrig_path_id_t *out_root)
try {
    if (!scene || !out_root) {
        return Fail(OVRIG_INVALID_ARGUMENT, "ovrig_scene_rig_root: null");
    }
    if (index >= scene->rigs.size()) {
        return Fail(OVRIG_NOT_FOUND, "ovrig_scene_rig_root: no such rig");
    }
    *out_root = scene->InternPath(scene->rigs[index].path);
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_scene_mover_count(ovrig_scene_t *scene, ovrig_path_id_t rig_root,
                        uint32_t *out_count)
try {
    if (!out_count) {
        return Fail(OVRIG_INVALID_ARGUMENT, "ovrig_scene_mover_count: null");
    }
    Rig *rig = NeedRig(scene, rig_root, "ovrig_scene_mover_count", true);
    if (!rig) {
        return OVRIG_NOT_FOUND;
    }
    *out_count = uint32_t(rig->movers.size());
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_scene_mover_info(ovrig_scene_t *scene, ovrig_path_id_t rig_root,
                       uint32_t index, ovrig_mover_info_t *out_info)
try {
    if (!out_info) {
        return Fail(OVRIG_INVALID_ARGUMENT, "ovrig_scene_mover_info: null");
    }
    Rig *rig = NeedRig(scene, rig_root, "ovrig_scene_mover_info", true);
    if (!rig) {
        return OVRIG_NOT_FOUND;
    }
    if (index >= rig->movers.size()) {
        return Fail(OVRIG_NOT_FOUND, "ovrig_scene_mover_info: no such mover");
    }
    *out_info = rig->movers[index];
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_scene_exec_stack(ovrig_scene_t *scene, ovrig_path_id_t rig_root,
                       ovrig_exec_op_t *out_ops, uint32_t capacity,
                       uint32_t *out_count)
try {
    if (!out_count || (capacity && !out_ops)) {
        return Fail(OVRIG_INVALID_ARGUMENT, "ovrig_scene_exec_stack: null");
    }
    Rig *rig = NeedRig(scene, rig_root, "ovrig_scene_exec_stack");
    if (!rig) {
        return OVRIG_NOT_FOUND;
    }
    static const TfToken kJoints("rigExec:joints");
    auto &exec = rig->exec;
    const auto answer = [&] {
        *out_count = uint32_t(exec.size());
        for (size_t i = 0; i < std::min<size_t>(exec.size(), capacity); ++i) {
            Rig::ExecEntry &entry = exec[i];
            entry.op.type = View(entry.type);
            entry.op.reason = View(entry.reason);
            entry.op.target_count = uint32_t(entry.targets.size());
            out_ops[i] = entry.op;
        }
        return OVRIG_OK;
    };
    if (scene->compile) {
        return answer();
    }
    size_t of = size_t(scene->wiringEdits);
    for (const rigExec::RigExecMoverRecord &record :
         rig->evaluator->GetMoverOrder()) {
        of = TfHash::Combine(of, record.moverPath, record.schemaType,
                             record.ordinal, record.targets);
    }
    for (const auto &[path, reason] : rig->evaluator->GetSkippedOperations()) {
        of = TfHash::Combine(of, path, reason);
    }
    if (!exec.empty() && rig->execOf == of) {
        return answer();
    }
    rig->execOf = of;
    exec.clear();
    const UsdStageRefPtr &stage = scene->stage;
    auto add = [&](const SdfPath &path, std::string type, uint32_t kind,
                   int32_t ordinal) -> Rig::ExecEntry & {
        Rig::ExecEntry &entry = exec.emplace_back();
        entry.type = std::move(type);
        entry.op.prim = scene->InternPath(path);
        entry.op.kind = kind;
        entry.op.ordinal = ordinal;
        const UsdPrim prim = stage->GetPrimAtPath(path);
        if (!prim || EnabledOf(prim)) {
            entry.op.flags |= OVRIG_EXEC_ENABLED;
        }
        return entry;
    };
    std::set<SdfPath> listed;
    std::vector<const rigExec::RigExecMoverRecord *> order;
    for (const rigExec::RigExecMoverRecord &record :
         rig->evaluator->GetMoverOrder()) {
        order.push_back(&record);
    }
    std::stable_sort(
        order.begin(), order.end(),
        [](const auto *a, const auto *b) { return a->ordinal < b->ordinal; });
    for (const rigExec::RigExecMoverRecord *record : order) {
        const bool constraint =
            rigExec::RigExecRigEvaluator::IsConstraintOperatorType(
                record->schemaType);
        Rig::ExecEntry &entry =
            add(record->moverPath, record->schemaType.GetString(),
                constraint ? OVRIG_EXEC_CONSTRAINT : OVRIG_EXEC_MOVER,
                record->ordinal);
        for (const SdfPath &target : record->targets) {
            entry.targets.push_back(scene->InternPath(target));
        }
        listed.insert(record->moverPath);
    }
    const auto &skipped = rig->evaluator->GetSkippedOperations();
    std::vector<UsdPrim> solvers;
    if (const UsdPrim root = stage->GetPrimAtPath(rig->path)) {
        for (const UsdPrim &prim : UsdPrimRange(root)) {
            const std::string type = prim.GetTypeName().GetString();
            if (prim == root || type.rfind("RigExec", 0) != 0 ||
                listed.count(prim.GetPath()) || skipped.count(prim.GetPath())) {
                continue;
            }
            if (prim.GetRelationship(kJoints)) {
                solvers.push_back(prim);
            }
        }
    }
    std::sort(solvers.begin(), solvers.end(),
              [](const UsdPrim &a, const UsdPrim &b) {
                  return a.GetPath() < b.GetPath();
              });
    for (const UsdPrim &prim : solvers) {
        Rig::ExecEntry &entry =
            add(prim.GetPath(), prim.GetTypeName().GetString(),
                OVRIG_EXEC_SOLVER, -1);
        SdfPathVector joints;
        prim.GetRelationship(kJoints).GetForwardedTargets(&joints);
        for (const SdfPath &joint : joints) {
            entry.targets.push_back(scene->InternPath(joint));
        }
    }
    for (const auto &[path, reason] : skipped) {
        const UsdPrim prim = stage->GetPrimAtPath(path);
        Rig::ExecEntry &entry =
            add(path, prim ? prim.GetTypeName().GetString() : std::string(),
                OVRIG_EXEC_SKIPPED, -1);
        entry.reason = reason;
    }
    return answer();
}
OVRIG_GUARD

ovrig_status_t
ovrig_scene_exec_targets(ovrig_scene_t *scene, ovrig_path_id_t rig_root,
                         uint32_t index, ovrig_path_id_t *out_targets,
                         uint32_t capacity, uint32_t *out_count)
try {
    if (!out_count || (capacity && !out_targets)) {
        return Fail(OVRIG_INVALID_ARGUMENT, "ovrig_scene_exec_targets: null");
    }
    Rig *rig = NeedRig(scene, rig_root, "ovrig_scene_exec_targets");
    if (!rig) {
        return OVRIG_NOT_FOUND;
    }
    if (rig->exec.empty()) {
        uint32_t count = 0;
        const ovrig_status_t status =
            ovrig_scene_exec_stack(scene, rig_root, nullptr, 0, &count);
        if (status != OVRIG_OK) {
            return status;
        }
    }
    if (index >= rig->exec.size()) {
        return Fail(OVRIG_NOT_FOUND, "ovrig_scene_exec_targets: no such entry");
    }
    return CopyIds(rig->exec[index].targets, out_targets, capacity, out_count);
}
OVRIG_GUARD

} // extern "C"

namespace {

// Best, median and worst of a workload's timings.
void
Spread(std::vector<double> ms, double *best, double *median, double *worst)
{
    std::sort(ms.begin(), ms.end());
    *best = ms.empty() ? 0.0 : ms.front();
    *median = ms.empty() ? 0.0 : ms[ms.size() / 2];
    *worst = ms.empty() ? 0.0 : ms.back();
}

// The prim a step's label names: its first word that is an absolute path
// of a prim on the stage, or of a property on one.
ovrig_path_id_t
LabelPrim(ovrig_scene_t *scene, const std::string &label)
{
    std::istringstream words(label);
    std::string word;
    while (words >> word) {
        if (word.empty() || word[0] != '/' ||
            !SdfPath::IsValidPathString(word)) {
            continue;
        }
        const SdfPath prim = SdfPath(word).GetPrimPath();
        if (scene->stage->GetPrimAtPath(prim)) {
            return scene->InternPath(prim);
        }
    }
    return 0;
}

// The longest dependency chain of the compiled program, in operations.
uint32_t
LongestPath(const std::vector<rigExec::RigExecOpGraphNode> &nodes)
{
    std::map<size_t, size_t> index;
    for (size_t i = 0; i < nodes.size(); ++i) {
        index[nodes[i].step] = i;
    }
    std::vector<size_t> waiting(nodes.size(), 0);
    std::vector<std::vector<size_t>> next(nodes.size());
    for (size_t i = 0; i < nodes.size(); ++i) {
        for (const size_t pred : nodes[i].preds) {
            const auto it = index.find(pred);
            if (it != index.end()) {
                next[it->second].push_back(i);
                ++waiting[i];
            }
        }
    }
    std::vector<uint32_t> depth(nodes.size(), 1);
    std::vector<size_t> ready;
    for (size_t i = 0; i < nodes.size(); ++i) {
        if (!waiting[i]) {
            ready.push_back(i);
        }
    }
    uint32_t longest = 0;
    while (!ready.empty()) {
        const size_t i = ready.back();
        ready.pop_back();
        longest = std::max(longest, depth[i]);
        for (const size_t n : next[i]) {
            depth[n] = std::max(depth[n], depth[i] + 1);
            if (--waiting[n] == 0) {
                ready.push_back(n);
            }
        }
    }
    return longest;
}

} // namespace

extern "C" {

ovrig_status_t
ovrig_scene_profile(ovrig_scene_t *scene, ovrig_path_id_t rig_root,
                    uint32_t samples, ovrig_profile_summary_t *out_summary)
try {
    if (!out_summary) {
        return Fail(OVRIG_INVALID_ARGUMENT, "ovrig_scene_profile: null");
    }
    Rig *rig = NeedRig(scene, rig_root, "ovrig_scene_profile");
    if (!rig) {
        return OVRIG_NOT_FOUND;
    }
    if (scene->compile) {
        return Fail(OVRIG_PENDING, "the rig is being compiled");
    }
    samples = samples ? std::min<uint32_t>(samples, 500) : 30;
    rigExec::RigExecRigEvaluator &evaluator = *rig->evaluator;
    const bool wasProfiling = evaluator.GetProfilingEnabled();
    const bool wasTiming = evaluator.GetOpTimingEnabled();
    evaluator.SetOpTimingEnabled(true);
    // Warm the shown frame so the first replay is not a cold one.
    evaluator.Evaluate(UsdTimeCode(scene->time));
    evaluator.ClearProfile();
    evaluator.SetProfilingEnabled(true);

    struct OpTotal {
        std::string domain;
        uint32_t runs = 0;
        uint64_t totalUs = 0, maxUs = 0;
    };
    std::map<std::string, OpTotal> ops;
    const auto timed = [&](double time) {
        const auto start = std::chrono::steady_clock::now();
        evaluator.Evaluate(UsdTimeCode(time));
        const auto end = std::chrono::steady_clock::now();
        for (const rigExec::RigExecOpTraceEntry &entry :
             evaluator.GetLastOpTrace()) {
            OpTotal &total = ops[entry.label];
            total.domain = entry.domain;
            ++total.runs;
            total.totalUs += entry.durationUs;
            total.maxUs = std::max(total.maxUs, entry.durationUs);
        }
        return std::chrono::duration<double, std::milli>(end - start).count();
    };
    std::vector<double> replay, scrub;
    for (uint32_t i = 0; i < samples; ++i) {
        replay.push_back(timed(scene->time));
    }
    ovrig_time_range_t range{};
    ovrig_scene_time_range(scene, &range);
    for (uint32_t i = 0; i < samples; ++i) {
        const double t = samples > 1 ? double(i) / double(samples - 1) : 0.0;
        scrub.push_back(timed(range.start + (range.end - range.start) * t));
    }
    evaluator.SetProfilingEnabled(wasProfiling);
    evaluator.SetOpTimingEnabled(wasTiming);
    scene->dirty = true;

    ovrig_profile_summary_t summary{};
    summary.samples = samples;
    Spread(replay, &summary.replay_best_ms, &summary.replay_median_ms,
           &summary.replay_worst_ms);
    Spread(scrub, &summary.scrub_best_ms, &summary.scrub_median_ms,
           &summary.scrub_worst_ms);
    const std::vector<rigExec::RigExecOpGraphNode> graph =
        evaluator.GetOpGraph();
    std::set<int> clusters;
    for (const rigExec::RigExecOpGraphNode &node : graph) {
        if (node.cluster >= 0) {
            clusters.insert(node.cluster);
        }
    }
    summary.op_count = uint32_t(graph.size());
    summary.longest_path = LongestPath(graph);
    summary.cluster_count = uint32_t(clusters.size());
    const rigExec::RigExecProfiler &profiler = evaluator.GetProfiler();
    summary.thread_count = uint32_t(profiler.GetThreadCount());

    rig->profileScopes.clear();
    for (const rigExec::RigExecProfileSummaryRow &row : profiler.Summarize()) {
        Rig::ProfileScope &scope = rig->profileScopes.emplace_back();
        scope.name = row.name;
        scope.category = row.category;
        scope.row.count = row.count;
        scope.row.total_ms = double(row.totalUs) / 1000.0;
        scope.row.max_ms = double(row.maxUs) / 1000.0;
    }
    rig->profileOps.clear();
    for (const auto &[label, total] : ops) {
        Rig::ProfileOp &op = rig->profileOps.emplace_back();
        op.label = label;
        op.domain = total.domain;
        op.row.prim = LabelPrim(scene, label);
        op.row.runs = total.runs;
        op.row.mean_ms =
            double(total.totalUs) / 1000.0 / double(std::max(1u, total.runs));
        op.row.max_ms = double(total.maxUs) / 1000.0;
    }
    std::stable_sort(rig->profileOps.begin(), rig->profileOps.end(),
                     [](const Rig::ProfileOp &a, const Rig::ProfileOp &b) {
                         return a.row.mean_ms > b.row.mean_ms;
                     });
    summary.scope_count = uint32_t(rig->profileScopes.size());
    summary.op_row_count = uint32_t(rig->profileOps.size());
    *out_summary = summary;
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_scene_profile_scopes(ovrig_scene_t *scene, ovrig_path_id_t rig_root,
                           ovrig_profile_scope_t *out_scopes, uint32_t capacity,
                           uint32_t *out_count)
try {
    if (!out_count || (capacity && !out_scopes)) {
        return Fail(OVRIG_INVALID_ARGUMENT, "ovrig_scene_profile_scopes: null");
    }
    Rig *rig = NeedRig(scene, rig_root, "ovrig_scene_profile_scopes");
    if (!rig) {
        return OVRIG_NOT_FOUND;
    }
    *out_count = uint32_t(rig->profileScopes.size());
    for (size_t i = 0; i < std::min<size_t>(capacity, *out_count); ++i) {
        Rig::ProfileScope &scope = rig->profileScopes[i];
        scope.row.name = View(scope.name);
        scope.row.category = View(scope.category);
        out_scopes[i] = scope.row;
    }
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_scene_profile_ops(ovrig_scene_t *scene, ovrig_path_id_t rig_root,
                        ovrig_profile_op_t *out_ops, uint32_t capacity,
                        uint32_t *out_count)
try {
    if (!out_count || (capacity && !out_ops)) {
        return Fail(OVRIG_INVALID_ARGUMENT, "ovrig_scene_profile_ops: null");
    }
    Rig *rig = NeedRig(scene, rig_root, "ovrig_scene_profile_ops");
    if (!rig) {
        return OVRIG_NOT_FOUND;
    }
    *out_count = uint32_t(rig->profileOps.size());
    for (size_t i = 0; i < std::min<size_t>(capacity, *out_count); ++i) {
        Rig::ProfileOp &op = rig->profileOps[i];
        op.row.label = View(op.label);
        op.row.domain = View(op.domain);
        out_ops[i] = op.row;
    }
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_scene_profile_write_trace(ovrig_scene_t *scene, ovrig_path_id_t rig_root,
                                ovrig_str_t path)
try {
    if (!path.data || !path.size) {
        return Fail(OVRIG_INVALID_ARGUMENT,
                    "ovrig_scene_profile_write_trace: no path");
    }
    Rig *rig = NeedRig(scene, rig_root, "ovrig_scene_profile_write_trace");
    if (!rig) {
        return OVRIG_NOT_FOUND;
    }
    if (scene->compile) {
        return Fail(OVRIG_PENDING, "the rig is being compiled");
    }
    std::string error;
    if (!rig->evaluator->WriteProfileTrace(std::string(path.data, path.size),
                                           &error)) {
        return Fail(OVRIG_ERROR, "ovrig_scene_profile_write_trace: " + error);
    }
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_scene_layer_count(ovrig_scene_t *scene, uint32_t *out_count)
try {
    if (!scene || !out_count) {
        return Fail(OVRIG_INVALID_ARGUMENT, "ovrig_scene_layer_count: null");
    }
    scene->RefreshLayers();
    *out_count = uint32_t(scene->layerTree.size());
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_scene_layer_identifier(ovrig_scene_t *scene, uint32_t index,
                             ovrig_str_t *out_identifier)
try {
    if (!scene || !out_identifier) {
        return Fail(OVRIG_INVALID_ARGUMENT,
                    "ovrig_scene_layer_identifier: null");
    }
    const auto *entry = scene->LayerAt(index);
    if (!entry) {
        return Fail(OVRIG_NOT_FOUND, "ovrig_scene_layer_identifier: no layer");
    }
    *out_identifier = entry->info.identifier;
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_scene_layers(ovrig_scene_t *scene, ovrig_layer_info_t *out_layers,
                   uint32_t capacity, uint32_t *out_count)
try {
    if (!scene || !out_count || (capacity && !out_layers)) {
        return Fail(OVRIG_INVALID_ARGUMENT, "ovrig_scene_layers: null");
    }
    scene->RefreshLayers();
    const auto &tree = scene->layerTree;
    *out_count = uint32_t(tree.size());
    for (size_t i = 0; i < std::min<size_t>(tree.size(), capacity); ++i) {
        out_layers[i] = tree[i].info;
    }
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_scene_opinions(ovrig_scene_t *scene, ovrig_path_id_t prim,
                     ovrig_opinion_t *out_opinions, uint32_t capacity,
                     uint32_t *out_count)
try {
    if (!scene || !out_count || (capacity && !out_opinions)) {
        return Fail(OVRIG_INVALID_ARGUMENT, "ovrig_scene_opinions: null");
    }
    SdfPath path;
    if (const ovrig_status_t status =
            NeedPath(scene, prim, &path, "ovrig_scene_opinions");
        status != OVRIG_OK) {
        return status;
    }
    const UsdPrim usdPrim =
        path.IsPrimPath() ? scene->stage->GetPrimAtPath(path) : UsdPrim();
    if (!usdPrim) {
        return Fail(OVRIG_NOT_FOUND,
                    "ovrig_scene_opinions: no prim at " + path.GetString());
    }
    scene->ReadOpinions(usdPrim);
    const auto &opinions = scene->opinions;
    *out_count = uint32_t(opinions.size());
    for (size_t i = 0; i < std::min<size_t>(opinions.size(), capacity); ++i) {
        out_opinions[i] = opinions[i].raw;
    }
    return OVRIG_OK;
}
OVRIG_GUARD

} // extern "C"

namespace ovrig {

ovrig_status_t
SceneFail(ovrig_status_t status, std::string message)
{
    return Fail(status, std::move(message));
}

} // namespace ovrig

namespace {

// The shapes that are on for a mesh in the pose shown.
ovrig_status_t
FiringOn(ovrig_scene &scene, const SdfPath &mesh, std::vector<int> points,
         std::vector<rigExec::RigExecFiringShape> *out)
{
    if (scene.dirty) {
        scene.Evaluate();
    }
    for (Rig &rig : scene.rigs) {
        const std::vector<ovrig_scene::ShapeMover> &movers =
            ShapeMovers(scene);
        if (std::none_of(movers.begin(), movers.end(), [&](const auto &one) {
                return one.rig == rig.path && one.mesh == mesh;
            })) {
            continue;
        }
        const auto *const reader =
            dynamic_cast<const rigExec::RigExecPoseFrameReader *>(
                rig.frame.get());
        if (!reader) {
            return Fail(OVRIG_UNAVAILABLE,
                        rig.path.GetString() + " has no pose to read");
        }
        try {
            *out = rigExec::RigExecListFiringShapes(
                scene.stage, scene.ShapeWiring(rig.path, mesh),
                reader->GetPose(),
                {UsdTimeCode(scene.time), rig.standing}, points);
        } catch (const std::exception &error) {
            return Fail(OVRIG_UNAVAILABLE, error.what());
        }
        return OVRIG_OK;
    }
    return Fail(OVRIG_NOT_FOUND, mesh.GetString() + " has no blend shapes");
}

// Whether a pose is what the stage has by itself, at the values it holds that
// the other does not and the other way round. Values that were held until
// they were written are let go of like that, and nothing moves.
bool
SameValues(ovrig_scene &scene, const rigExec::RigExecSculptPose &a,
           const rigExec::RigExecSculptPose &b)
{
    if (a.time != b.time) {
        return false;
    }
    const auto has = [&](const rigExec::RigExecSculptPose &pose,
                         const SdfPath &path) -> VtValue {
        VtValue value;
        for (const auto &[held, one] : pose.overrides) {
            if (held == path) {
                value = one;
            }
        }
        if (value.IsEmpty()) {
            const UsdAttribute attr = scene.stage->GetAttributeAtPath(path);
            // What a connection or an animation layer brings is not the
            // attribute's to say.
            if (attr && !attr.HasAuthoredConnections() &&
                !scene.Layered(path)) {
                attr.Get(&value, pose.time);
            }
        }
        return value;
    };
    const auto agree = [&](const auto &overrides) {
        return std::all_of(
            overrides.begin(), overrides.end(), [&](const auto &held) {
                const VtValue one = has(a, held.first);
                return !one.IsEmpty() && one == has(b, held.first);
            });
    };
    return agree(a.overrides) && agree(b.overrides);
}

// The pose shown, for sculpting samples: the same object for as long as it
// is the same pose.
std::shared_ptr<const ovrig::SculptPose>
PoseOf(ovrig_scene &scene, const Rig &rig, const SdfPathVector &samples)
{
    if (!scene.posedSample || scene.posedSample->Samples() != samples) {
        scene.posedSample = std::make_shared<ovrig::PosedSample>(
            SessionOf(scene, rig.path), samples);
    }
    const rigExec::RigExecSculptPose pose{UsdTimeCode(scene.time),
                                          rig.standing};
    if (!scene.sculptPose || scene.sculptPose->sample != scene.posedSample ||
        !SameValues(scene, scene.sculptPose->pose, pose)) {
        const uint64_t id = ++scene.strokePoseCount;
        scene.sculptPose = std::make_shared<const ovrig::SculptPose>(
            ovrig::SculptPose{scene.posedSample, pose, id});
        scene.strokePoses[id] = {rig.path, samples, pose, scene.sculptPose};
        // More than are ever on their way at once. A mesh in hand may have
        // strokes in its pose for as long as it is held.
        size_t spare = scene.strokePoses.size();
        for (auto it = scene.strokePoses.begin();
             spare > 64 && it != scene.strokePoses.end(); --spare) {
            it = it->second.inHand.expired() ? scene.strokePoses.erase(it)
                                             : std::next(it);
        }
    }
    return scene.sculptPose;
}

// Where the mesh of the shapes in hand would be without them. A combination
// made of one that is not in hand itself stays as it is, or erasing the one
// would take the other along.
const VtVec3fArray &
ShapeBase(ovrig_scene &scene, const Rig &rig, const SdfPath &mesh)
{
    const uint64_t id = scene.sculptPose->id;
    if (scene.shapeBaseId == id && scene.shapeBaseEdits == *scene.stageEdits) {
        return scene.shapeBase;
    }
    if (scene.compile) {
        // Found when the sculpt is next read up on.
        scene.shapeBase = {};
        scene.shapeBaseId = 0;
        return scene.shapeBase;
    }
    scene.shapeBase = {};
    scene.shapeBaseId = id;
    scene.shapeBaseEdits = *scene.stageEdits;
    static const TfToken kWeight("inputs:weight");
    std::map<SdfPath, float> weights;
    if (scene.dirty) {
        scene.Evaluate();
    }
    std::set<SdfPath> hand, movers;
    for (const SdfPath &sample : scene.sculptPose->sample->Samples()) {
        SdfPath shape;
        if (const ovrig_scene::ShapeMover *const mover =
                MoverOfSample(scene, sample, &shape)) {
            hand.insert(shape);
            movers.insert(mover->mover);
        }
    }
    if (hand.empty()) {
        return scene.shapeBase;
    }
    try {
        for (const SdfPath &mover : movers) {
            for (const rigExec::RigExecShapeInfo &one :
                 ShapesOf(scene, mover).infos) {
                const SdfPathVector &of = one.combinedShapes;
                if (one.on && std::any_of(of.begin(), of.end(),
                                          [&](const SdfPath &path) {
                                              return hand.count(path) > 0;
                                          })) {
                    weights[one.path] = ShapeWeight(scene, rig, one);
                }
            }
        }
    } catch (const std::exception &) {
    }
    for (const SdfPath &shape : hand) {
        weights[shape] = 0.0f;
    }
    std::vector<std::pair<SdfPath, VtValue>> without;
    for (const auto &held : rig.standing) {
        if (held.first.GetNameToken() != kWeight ||
            !weights.count(held.first.GetPrimPath())) {
            without.push_back(held);
        }
    }
    for (const auto &[path, weight] : weights) {
        without.emplace_back(path.AppendProperty(kWeight), VtValue(weight));
    }
    const rigExec::RigExecSharedFrame frame = FrameWith(scene, rig, without);
    size_t index = 0;
    if (frame && frame->IsValid() &&
        frame->FindIndex(rigExec::RigExecFrameDomain::MovedProperty,
                         mesh.AppendProperty(UsdGeomTokens->points), &index)) {
        frame->GetMovedValue(index, &scene.shapeBase);
    }
    return scene.shapeBase;
}

// Whether a target names the samples or influences it is of.
bool
HasParts(const ovrig_sculpt_desc_t &desc)
{
    return desc.target == OVRIG_SCULPT_SHAPE
               ? desc.count && desc.samples
               : desc.target != OVRIG_SCULPT_INFLUENCE ||
                     (desc.count && desc.influences);
}

// Copies offsets of points, all of them below `points`.
bool
TakeDeltas(const ovrig_shape_deltas_t *from, uint32_t count, uint32_t points,
           std::vector<rigExec::RigExecShapeDeltas> *out)
{
    for (uint32_t i = 0; i < count; ++i) {
        const ovrig_shape_deltas_t &one = from[i];
        if (one.count && (!one.points || !one.offsets)) {
            return false;
        }
        rigExec::RigExecShapeDeltas deltas;
        for (uint32_t k = 0; k < one.count; ++k) {
            if (one.points[k] >= points) {
                return false;
            }
            const float *const at = one.offsets + 3 * size_t(k);
            deltas.indices.push_back(int(one.points[k]));
            deltas.offsets.emplace_back(at[0], at[1], at[2]);
        }
        out->push_back(std::move(deltas));
    }
    return true;
}

// The offsets of some points, in order, and with `all` none for those it has
// nothing for.
rigExec::RigExecShapeDeltas
OfPoints(const rigExec::RigExecShapeDeltas &from, const std::vector<int> &points,
         bool all)
{
    std::map<int, GfVec3f> found;
    for (size_t k = 0; k < from.indices.size(); ++k) {
        if (std::binary_search(points.begin(), points.end(), from.indices[k])) {
            found[from.indices[k]] = from.offsets[k];
        }
    }
    if (all) {
        for (const int point : points) {
            found.emplace(point, GfVec3f(0.0f));
        }
    }
    rigExec::RigExecShapeDeltas some;
    for (const auto &[point, offset] : found) {
        some.indices.push_back(point);
        some.offsets.push_back(offset);
    }
    return some;
}

// Reads a sculpt target as the stage has it and its mesh as the newest pose
// has that.
ovrig_status_t
ReadSculpt(ovrig_scene_t *scene, const ovrig_sculpt_desc_t &desc,
           const char *call, ovrig::SculptSource *out)
{
    static const TfToken kLeftHanded("leftHanded");
    const std::string prefix = std::string(call) + ": ";
    SdfPath path;
    if (const ovrig_status_t s = NeedPath(scene, desc.prim, &path, call)) {
        return s;
    }
    const UsdPrim prim = path.IsPrimPath()
                             ? scene->stage->GetPrimAtPath(path)
                             : UsdPrim();
    if (!prim) {
        return Fail(OVRIG_NOT_FOUND, prefix + "no prim " + path.GetString());
    }
    const bool shape = desc.target == OVRIG_SCULPT_SHAPE;
    const bool points = shape || desc.target == OVRIG_SCULPT_POINTS;
    const SdfPath meshPath =
        points ? path : ovrig::MoverWeightTarget(prim).GetPrimPath();
    const ovrig::TouchMesh *posed =
        meshPath.IsEmpty() ? nullptr : scene->Touch().Mesh(meshPath);
    if (!posed) {
        return Fail(OVRIG_NOT_FOUND,
                    prefix + path.GetString() +
                        (points ? " is not a posed mesh"
                                : " moves no posed mesh"));
    }
    out->mesh = scene->InternPath(meshPath);
    out->counts = posed->counts;
    out->indices = posed->indices;
    out->topologies = scene->topologies;
    out->shown = posed->geometry.GetPoints();
    out->toWorld = posed->geometry.GetTransform();
    const UsdGeomMesh mesh(scene->stage->GetPrimAtPath(meshPath));
    TfToken orientation;
    if (mesh && mesh.GetOrientationAttr().Get(&orientation)) {
        out->leftHanded = orientation == kLeftHanded;
    }
    const size_t count = out->shown.size();
    if (shape) {
        SdfPathVector samples;
        const Rig *rig = nullptr;
        for (uint32_t i = 0; i < desc.count; ++i) {
            SdfPath sample;
            if (const ovrig_status_t s =
                    NeedPath(scene, desc.samples[i], &sample, call)) {
                return s;
            }
            const Rig *const of = scene->RigOf(sample);
            const UsdPrim node = scene->stage->GetPrimAtPath(sample);
            if (!of || (rig && of != rig) || !node ||
                node.GetTypeName() !=
                    rigExec::SchemaType::RigExecBlendSample) {
                return Fail(OVRIG_NOT_FOUND,
                            prefix + sample.GetString() +
                                " is no blend shape sample of a rig");
            }
            rig = of;
            samples.push_back(sample);
        }
        if (mesh && !mesh.GetPointsAttr().Get(&out->rest)) {
            mesh.GetPointsAttr().Get(&out->rest, UsdTimeCode::EarliestTime());
        }
        out->authored = out->shown;
        for (size_t i = 0; samples.size() > 1 && i < samples.size(); ++i) {
            // One that cannot be read is refused where it stands in the pose.
            out->own.emplace_back();
            try {
                out->own.back() =
                    rigExec::RigExecReadShapeDeltas(scene->stage, samples[i]);
            } catch (const std::exception &) {
            }
        }
        for (size_t i = 0; samples.size() > 1 && i < samples.size(); ++i) {
            SdfPath of;
            SdfPathVector all;
            if (MoverOfSample(*scene, samples[i], &of)) {
                scene->stage->GetPrimAtPath(of)
                    .GetRelationship(TfToken("rigExec:samples"))
                    .GetTargets(&all);
            }
            out->partial =
                out->partial ||
                std::any_of(all.begin(), all.end(), [&](const SdfPath &one) {
                    return std::find(samples.begin(), samples.end(), one) ==
                           samples.end();
                });
        }
        out->pose = PoseOf(*scene, *rig, samples);
        out->base = ShapeBase(*scene, *rig, meshPath);
        return OVRIG_OK;
    }
    if (points) {
        const UsdTimeCode when = std::isnan(desc.time)
                                     ? UsdTimeCode::Default()
                                     : UsdTimeCode(desc.time);
        if (!mesh || !mesh.GetPointsAttr().Get(&out->authored, when) ||
            out->authored.size() != count) {
            return Fail(OVRIG_UNAVAILABLE,
                        prefix + path.GetString() +
                            " has no points of its own to move there");
        }
        out->rest = out->authored;
        return OVRIG_OK;
    }
    if (mesh && !mesh.GetPointsAttr().Get(&out->rest)) {
        mesh.GetPointsAttr().Get(&out->rest, UsdTimeCode::EarliestTime());
    }
    if (desc.target == OVRIG_SCULPT_WEIGHTS) {
        SdfPath node;
        if (const ovrig_status_t s = NeedPath(scene, desc.node, &node, call)) {
            return s;
        }
        if (!ovrig::StaticWeightValues(scene->stage->GetPrimAtPath(node),
                                       count, &out->field)) {
            return Fail(OVRIG_UNAVAILABLE,
                        prefix + node.GetString() +
                            " has no values to paint");
        }
        return OVRIG_OK;
    }
    out->influenceCount = int(ovrig::SkinInfluenceCount(prim));
    for (uint32_t i = 0; i < desc.count; ++i) {
        if (desc.influences[i] >= uint32_t(out->influenceCount)) {
            return Fail(OVRIG_NOT_FOUND,
                        prefix + path.GetString() + " has no influence " +
                            std::to_string(desc.influences[i]));
        }
    }
    const std::optional<ovrig::SkinTable> table = ovrig::ReadSkinTable(prim);
    if (!table || (!table->indices.empty() &&
                   table->indices.size() !=
                       count * size_t(table->elementSize))) {
        return Fail(OVRIG_UNAVAILABLE,
                    prefix + path.GetString() +
                        "'s joint weights do not fit its mesh");
    }
    if (!table->indices.empty()) {
        out->jointIndices = table->indices;
        out->jointWeights = table->weights;
        out->elementSize = table->elementSize;
    }
    // Composing them up the hierarchy takes a while on a character, and a
    // stroke changes none of them.
    ovrig_scene::InfluenceRests &rests = scene->influenceRests[path];
    if (rests.edits != scene->restEdits) {
        rests = {};
        rests.edits = scene->restEdits;
        ovrig::ReadInfluenceRests(prim, mesh.GetPrim(), &rests.rests,
                                  &rests.names, &rests.why);
    }
    out->influenceRests = rests.rests;
    out->influenceNames = rests.names;
    out->restless = rests.why;
    return OVRIG_OK;
}

// A live layer's address in a file would be read by everyone who opens the
// file. Joining never writes one; this refuses a save should one get there.
ovrig_status_t
RefuseLiveInFiles(const ovrig_scene &scene)
{
    const SdfLayerHandle session = scene.stage->GetSessionLayer();
    const SdfLayerHandle live = ovrig::LiveLayer(scene.live);
    for (const SdfLayerHandle &layer : scene.stage->GetUsedLayers(false)) {
        if (!layer || layer == session || layer == live ||
            layer->IsAnonymous()) {
            continue;
        }
        if (ovrig::NamesLive(layer, scene.live)) {
            return Fail(OVRIG_ERROR,
                        layer->GetDisplayName() +
                            " names a live session's layer, which a file "
                            "must not hold");
        }
    }
    return OVRIG_OK;
}

} // namespace

extern "C" {

ovrig_status_t
ovrig_scene_set_edit_target(ovrig_scene_t *scene, uint32_t layer_index)
try {
    if (!scene) {
        return Fail(OVRIG_INVALID_ARGUMENT,
                    "ovrig_scene_set_edit_target: null");
    }
    if (scene->live) {
        return Fail(OVRIG_ERROR, "Edits go to the live session until you "
                                 "leave it");
    }
    scene->RefreshLayers();
    const auto *entry = scene->LayerAt(layer_index);
    if (!entry) {
        return Fail(OVRIG_NOT_FOUND, "ovrig_scene_set_edit_target: no layer");
    }
    if (entry->info.muted || entry->info.hidden || entry->info.missing) {
        return Fail(OVRIG_INVALID_ARGUMENT,
                    "ovrig_scene_set_edit_target: " + entry->name +
                        " is muted or missing");
    }
    for (const SdfLayerHandle &layer : scene->stage->GetLayerStack(false)) {
        if (layer == SdfLayerHandle(entry->layer)) {
            scene->stage->SetEditTarget(UsdEditTarget(layer));
            scene->Push(OVRIG_CHANGE_LAYERS, SdfPath::AbsoluteRootPath());
            return OVRIG_OK;
        }
    }
    return Fail(OVRIG_NOT_FOUND, "ovrig_scene_set_edit_target: " + entry->name +
                                     " is not in the stack");
}
OVRIG_GUARD

ovrig_status_t
ovrig_scene_set_layer_muted(ovrig_scene_t *scene, uint32_t layer_index,
                            bool muted)
try {
    if (!scene) {
        return Fail(OVRIG_INVALID_ARGUMENT,
                    "ovrig_scene_set_layer_muted: null");
    }
    scene->RefreshLayers();
    const auto *entry = scene->LayerAt(layer_index);
    if (!entry) {
        return Fail(OVRIG_NOT_FOUND, "ovrig_scene_set_layer_muted: no layer");
    }
    if (entry->info.parent == UINT32_MAX) {
        return Fail(OVRIG_INVALID_ARGUMENT,
                    "ovrig_scene_set_layer_muted: the root layer stays on");
    }
    const std::string id = entry->identifier;
    if (muted == entry->info.muted) {
        return OVRIG_OK;
    }
    // Closing a layer is an edit of it, and the shape in hand is to be found
    // in the pose anew.
    FinishCompile(*scene);
    const ovrig::LayerLock lock(ovrig::LayerLock::Now{});
    scene->sculptPose.reset();
    if (muted) {
        std::vector<SdfLayerRefPtr> held;
        const auto &tree = scene->layerTree;
        for (size_t i = layer_index; i < tree.size(); ++i) {
            if (i > layer_index && tree[i].info.depth <= entry->info.depth) {
                break;
            }
            if (tree[i].layer) {
                held.push_back(tree[i].layer);
            }
        }
        scene->heldMuted[id] = std::move(held);
        scene->stage->MuteLayer(id);
        // Edits never go to a layer the stage no longer composes.
        const SdfLayerHandle target = scene->stage->GetEditTarget().GetLayer();
        const SdfLayerHandleVector stack = scene->stage->GetLayerStack(false);
        if (std::find(stack.begin(), stack.end(), target) == stack.end()) {
            scene->stage->SetEditTarget(
                UsdEditTarget(scene->stage->GetRootLayer()));
        }
    } else {
        scene->stage->UnmuteLayer(id);
        scene->heldMuted.erase(id);
    }
    scene->RefreshLayers();
    scene->Push(OVRIG_CHANGE_LAYERS, SdfPath::AbsoluteRootPath());
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_scene_file_layers(ovrig_scene_t *scene, ovrig_file_layer_t *out_layers,
                        uint32_t capacity, uint32_t *out_count)
try {
    if (!scene || !out_count || (capacity && !out_layers)) {
        return Fail(OVRIG_INVALID_ARGUMENT, "ovrig_scene_file_layers: null");
    }
    scene->fileLayers = ovrig::FileLayers(scene->stage);
    const auto &layers = scene->fileLayers;
    *out_count = uint32_t(layers.size());
    for (size_t i = 0; i < std::min<size_t>(layers.size(), capacity); ++i) {
        out_layers[i].path = View(layers[i].path);
        out_layers[i].name = View(layers[i].name);
        out_layers[i].dirty = layers[i].dirty;
        out_layers[i].root = layers[i].root;
        out_layers[i].writable = layers[i].writable;
    }
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_scene_save_layers(ovrig_scene_t *scene, const ovrig_str_t *paths,
                        uint32_t count)
try {
    if (!scene || (count && !paths)) {
        return Fail(OVRIG_INVALID_ARGUMENT, "ovrig_scene_save_layers: null");
    }
    std::vector<std::string> wanted;
    for (uint32_t i = 0; i < count; ++i) {
        wanted.push_back(Text(paths[i]));
    }
    if (const ovrig_status_t held = RefuseLiveInFiles(*scene)) {
        return held;
    }
    FinishCompile(*scene);
    const ovrig::LayerLock lock(ovrig::LayerLock::Now{});
    std::string error;
    if (!ovrig::SaveLayers(scene->stage, wanted, &error)) {
        return Fail(OVRIG_ERROR, "ovrig_scene_save_layers: " + error);
    }
    // The session's copy is sent on its own; this asks for what is held back.
    ovrig::FlushLive(scene->live);
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_scene_revert_layers(ovrig_scene_t *scene, bool check)
try {
    if (!scene) {
        return Fail(OVRIG_INVALID_ARGUMENT, "ovrig_scene_revert_layers: null");
    }
    if (const ovrig_status_t held = RefuseLiveInFiles(*scene)) {
        return held;
    }
    FinishCompile(*scene);
    const ovrig::LayerLock lock(ovrig::LayerLock::Now{});
    std::string error;
    if (!ovrig::RevertLayers(scene->stage, check, &error)) {
        return Fail(OVRIG_ERROR, "ovrig_scene_revert_layers: " + error);
    }
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_scene_root_assets(ovrig_scene_t *scene, ovrig_root_assets_t *out_assets)
try {
    if (!scene || !out_assets) {
        return Fail(OVRIG_INVALID_ARGUMENT, "ovrig_scene_root_assets: null");
    }
    const ovrig::RootAssets found =
        ovrig::ReadRootAssets(scene->stage->GetRootLayer());
    out_assets->relative = found.relative;
    out_assets->unresolved = found.unresolved;
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_scene_export_root(ovrig_scene_t *scene, ovrig_str_t to,
                        ovrig_str_t anchor)
try {
    if (!scene || !to.data || !to.size) {
        return Fail(OVRIG_INVALID_ARGUMENT, "ovrig_scene_export_root: null");
    }
    if (const ovrig_status_t held = RefuseLiveInFiles(*scene)) {
        return held;
    }
    FinishCompile(*scene);
    const ovrig::LayerLock lock(ovrig::LayerLock::Now{});
    std::string error;
    if (!ovrig::ExportRoot(scene->stage->GetRootLayer(), Text(to), Text(anchor),
                           &error)) {
        return Fail(OVRIG_ERROR, "ovrig_scene_export_root: " + error);
    }
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_scene_adopt_root(ovrig_scene_t *scene, ovrig_str_t path)
try {
    if (!scene || !path.data || !path.size) {
        return Fail(OVRIG_INVALID_ARGUMENT, "ovrig_scene_adopt_root: null");
    }
    if (const ovrig_status_t held = RefuseLiveInFiles(*scene)) {
        return held;
    }
    FinishCompile(*scene);
    const ovrig::LayerLock lock(ovrig::LayerLock::Now{});
    std::string error;
    const bool adopted =
        ovrig::AdoptRoot(scene->stage->GetRootLayer(), Text(path), &error);
    // A refusal may still have written the layer's asset paths again.
    scene->RefreshLayers();
    scene->Push(OVRIG_CHANGE_LAYERS, SdfPath::AbsoluteRootPath());
    if (!adopted) {
        return Fail(OVRIG_ERROR, "ovrig_scene_adopt_root: " + error);
    }
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_scene_begin_edit(ovrig_scene_t *scene, ovrig_str_t label,
                       ovrig_edit_t **out_edit)
try {
    if (!scene || !out_edit) {
        return Fail(OVRIG_INVALID_ARGUMENT, "ovrig_scene_begin_edit: null");
    }
    auto edit = std::make_unique<ovrig_edit>();
    edit->scene = scene;
    edit->label = Text(label);
    // Ownership passes to the caller until commit or cancel.
    *out_edit = edit.release();
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_edit_set_doubles(ovrig_edit_t *edit, ovrig_path_id_t attribute,
                       double time, const double *values, uint32_t count)
try {
    PendingOp op;
    if (!edit || (count && !values) ||
        !edit->scene->Path(attribute, &op.path) || !op.path.IsPropertyPath()) {
        return Fail(OVRIG_INVALID_ARGUMENT,
                    "ovrig_edit_set_doubles: not an attribute");
    }
    // A proxy avar is edited, keyed and cleared at its source.
    op.path = edit->scene->Authoritative(op.path);
    op.kind = PendingOp::Doubles;
    op.time = time;
    op.values.assign(values, values + count);
    edit->ops.push_back(std::move(op));
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_edit_curve(ovrig_edit_t *edit, ovrig_path_id_t attribute,
                 const ovrig_curve_op_t *curve)
try {
    PendingOp op;
    if (!edit || !curve || !edit->scene->Path(attribute, &op.path) ||
        !op.path.IsPropertyPath()) {
        return Fail(OVRIG_INVALID_ARGUMENT,
                    "ovrig_edit_curve: not an attribute");
    }
    // A proxy avar is edited, keyed and cleared at its source.
    op.path = edit->scene->Authoritative(op.path);
    if (!ovrig::ReadCurveOp(curve, &op.curve)) {
        return Fail(OVRIG_INVALID_ARGUMENT,
                    "ovrig_edit_curve: names no curve edit");
    }
    const UsdAttribute attr = edit->scene->stage->GetAttributeAtPath(op.path);
    // A key earlier in this edit can make an animation layer's curve: one
    // that is not there yet is for the commit to find.
    if (!attr && std::any_of(edit->ops.begin(), edit->ops.end(),
                             [](const PendingOp &earlier) {
                                 return earlier.kind == PendingOp::Doubles;
                             })) {
        op.kind = PendingOp::Curve;
        edit->ops.push_back(std::move(op));
        return OVRIG_OK;
    }
    if (!ovrig::IsCurveAttribute(attr)) {
        return Fail(OVRIG_INVALID_ARGUMENT,
                    "ovrig_edit_curve: " + op.path.GetString() +
                        " is not an animatable float, double or half");
    }
    op.kind = PendingOp::Curve;
    ovrig::CurveOp &c = op.curve;
    // Try it now, on a copy, so a call that cannot apply says so here and
    // not at the commit; an earlier op of this edit on the same curve can
    // make the keys it names, so then only the commit can tell.
    const bool chained = std::any_of(
        edit->ops.begin(), edit->ops.end(), [&](const PendingOp &earlier) {
            return earlier.kind == PendingOp::Curve && earlier.path == op.path;
        });
    if (chained) {
        edit->ops.push_back(std::move(op));
        return OVRIG_OK;
    }
    TsSpline spline = ovrig::CurveSpline(attr);
    std::string why;
    const ovrig_status_t status =
        ovrig::ApplyCurveOp(&spline, ovrig::IsSampledCurve(attr), c,
                            ovrig::AttributeNumber(attr, c.time), &why);
    if (status != OVRIG_OK) {
        return Fail(OVRIG_INVALID_ARGUMENT,
                    "ovrig_edit_curve: " + op.path.GetString() + " " + why);
    }
    edit->ops.push_back(std::move(op));
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_edit_set_string(ovrig_edit_t *edit, ovrig_path_id_t attribute,
                      ovrig_str_t value)
try {
    PendingOp op;
    if (!edit || !edit->scene->Path(attribute, &op.path) ||
        !op.path.IsPropertyPath()) {
        return Fail(OVRIG_INVALID_ARGUMENT,
                    "ovrig_edit_set_string: not an attribute");
    }
    op.kind = PendingOp::String;
    op.text = Text(value);
    edit->ops.push_back(std::move(op));
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_edit_set_texts(ovrig_edit_t *edit, ovrig_path_id_t attribute, double time,
                     const ovrig_str_t *values, uint32_t count)
try {
    PendingOp op;
    if (!edit || (count && !values) ||
        !edit->scene->Path(attribute, &op.path) || !op.path.IsPropertyPath()) {
        return Fail(OVRIG_INVALID_ARGUMENT,
                    "ovrig_edit_set_texts: not an attribute");
    }
    op.kind = PendingOp::Texts;
    op.time = time;
    for (uint32_t i = 0; i < count; ++i) {
        op.variants.push_back(Text(values[i]));
    }
    edit->ops.push_back(std::move(op));
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_edit_set_elements(ovrig_edit_t *edit, ovrig_path_id_t attribute,
                        double time, const uint32_t *elements, uint32_t count,
                        const double *values, uint32_t value_count)
try {
    PendingOp op;
    if (!edit || !count || !elements || !values || !value_count ||
        value_count % count != 0 || !edit->scene->Path(attribute, &op.path) ||
        !op.path.IsPropertyPath()) {
        return Fail(OVRIG_INVALID_ARGUMENT,
                    "ovrig_edit_set_elements: no elements of an attribute");
    }
    op.kind = PendingOp::Elements;
    op.time = time;
    op.points.assign(elements, elements + count);
    op.values.assign(values, values + value_count);
    edit->ops.push_back(std::move(op));
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_edit_set_targets(ovrig_edit_t *edit,
                       ovrig_path_id_t relationship_or_connection,
                       const ovrig_path_id_t *targets, uint32_t count)
try {
    PendingOp op;
    if (!edit || (count && !targets) ||
        !edit->scene->Path(relationship_or_connection, &op.path) ||
        !op.path.IsPropertyPath()) {
        return Fail(OVRIG_INVALID_ARGUMENT,
                    "ovrig_edit_set_targets: not a property");
    }
    op.kind = PendingOp::Targets;
    for (uint32_t i = 0; i < count; ++i) {
        SdfPath target;
        if (!edit->scene->Path(targets[i], &target)) {
            return Fail(OVRIG_NOT_FOUND,
                        "ovrig_edit_set_targets: unknown target id");
        }
        op.targets.push_back(target);
    }
    edit->ops.push_back(std::move(op));
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_edit_clear(ovrig_edit_t *edit, ovrig_path_id_t attribute)
try {
    PendingOp op;
    if (!edit || !edit->scene->Path(attribute, &op.path) ||
        !op.path.IsPropertyPath()) {
        return Fail(OVRIG_INVALID_ARGUMENT,
                    "ovrig_edit_clear: not an attribute");
    }
    // A proxy avar is edited, keyed and cleared at its source.
    op.path = edit->scene->Authoritative(op.path);
    op.kind = PendingOp::Clear;
    if (edit->scene->stage->GetRelationshipAtPath(op.path)) {
        op.field = SdfFieldKeys->TargetPaths;
        edit->ops.push_back(std::move(op));
        return OVRIG_OK;
    }
    // Three opinions, each undone on its own, any of which may be absent:
    // the default, the samples and the spline.
    for (const TfToken &field :
         {SdfFieldKeys->Default, SdfFieldKeys->TimeSamples,
          SdfFieldKeys->Spline}) {
        op.field = field;
        edit->ops.push_back(op);
    }
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_edit_clear_opinion(ovrig_edit_t *edit, uint32_t layer_index,
                         ovrig_path_id_t prim, ovrig_opinion_kind_t kind,
                         ovrig_str_t key)
try {
    PendingOp op;
    if (!edit || !edit->scene->Path(prim, &op.path) || !op.path.IsPrimPath()) {
        return Fail(OVRIG_INVALID_ARGUMENT,
                    "ovrig_edit_clear_opinion: not a prim");
    }
    op.key = TfToken(Text(key));
    if (op.key.IsEmpty()) {
        return Fail(OVRIG_INVALID_ARGUMENT, "ovrig_edit_clear_opinion: no key");
    }
    ovrig_scene &scene = *edit->scene;
    scene.RefreshLayers();
    const auto *entry = scene.LayerAt(layer_index);
    if (!entry) {
        return Fail(OVRIG_NOT_FOUND, "ovrig_edit_clear_opinion: no layer");
    }
    if (entry->info.muted || entry->info.hidden || entry->info.missing) {
        return Fail(OVRIG_INVALID_ARGUMENT,
                    "ovrig_edit_clear_opinion: " + entry->name +
                        " is muted or missing");
    }
    op.kind = PendingOp::ClearOpinion;
    op.layer = entry->layer;
    op.opinion = kind;
    switch (kind) {
    case OVRIG_OPINION_METADATA:
        // Every prim spec has a specifier; an over is how to have no other.
        if (op.key == SdfFieldKeys->Specifier) {
            return Fail(OVRIG_INVALID_ARGUMENT,
                        "ovrig_edit_clear_opinion: a prim spec keeps its "
                        "specifier");
        }
        op.field = op.key;
        break;
    case OVRIG_OPINION_ATTRIBUTE:
        // Two opinions, each undone on its own: the default and the samples.
        op.field = SdfFieldKeys->Default;
        edit->ops.push_back(op);
        op.field = SdfFieldKeys->TimeSamples;
        break;
    case OVRIG_OPINION_CONNECTION:
        op.field = SdfFieldKeys->ConnectionPaths;
        break;
    case OVRIG_OPINION_RELATIONSHIP:
        op.field = SdfFieldKeys->TargetPaths;
        break;
    default:
        return Fail(OVRIG_INVALID_ARGUMENT,
                    "ovrig_edit_clear_opinion: unknown kind");
    }
    edit->ops.push_back(std::move(op));
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_edit_define_prim(ovrig_edit_t *edit, ovrig_str_t path,
                       ovrig_str_t type_name)
try {
    if (!edit) {
        return Fail(OVRIG_INVALID_ARGUMENT, "ovrig_edit_define_prim: null");
    }
    PendingOp op;
    const std::string text = Text(path);
    if (!SdfPath::IsValidPathString(text) ||
        !(op.path = SdfPath(text)).IsAbsolutePath() || !op.path.IsPrimPath()) {
        return Fail(OVRIG_INVALID_ARGUMENT,
                    "ovrig_edit_define_prim: not an absolute prim path");
    }
    op.kind = PendingOp::Define;
    op.typeName = TfToken(Text(type_name));
    edit->ops.push_back(std::move(op));
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_edit_add_operator(ovrig_edit_t *edit, ovrig_str_t path,
                        ovrig_str_t type_name, ovrig_path_id_t mesh,
                        ovrig_path_id_t after)
try {
    PendingOp op;
    SdfPath target;
    const std::string text = Text(path);
    if (!edit || !SdfPath::IsValidPathString(text) ||
        !(op.path = SdfPath(text)).IsAbsolutePath() || !op.path.IsPrimPath() ||
        !edit->scene->Path(mesh, &target) || !target.IsPrimPath()) {
        return Fail(OVRIG_INVALID_ARGUMENT,
                    "ovrig_edit_add_operator: not a prim path and a mesh");
    }
    op.kind = PendingOp::AddOperator;
    op.typeName = TfToken(Text(type_name));
    op.targets.push_back(target);
    PendingOp order;
    if (after != OVRIG_INVALID_PATH_ID) {
        SdfPath sibling;
        if (!edit->scene->Path(after, &sibling) || !sibling.IsPrimPath() ||
            sibling.GetParentPath() != op.path.GetParentPath() ||
            sibling == op.path) {
            return Fail(OVRIG_INVALID_ARGUMENT,
                        "ovrig_edit_add_operator: not a sibling to run after");
        }
        order.kind = PendingOp::MoveChild;
        order.path = op.path.GetParentPath();
        order.text = op.path.GetName();
        order.key = sibling.GetNameToken();
    }
    edit->ops.push_back(std::move(op));
    if (after != OVRIG_INVALID_PATH_ID) {
        edit->ops.push_back(std::move(order));
    }
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_edit_remove_prim(ovrig_edit_t *edit, ovrig_path_id_t prim)
try {
    PendingOp op;
    if (!edit || !edit->scene->Path(prim, &op.path) || !op.path.IsPrimPath()) {
        return Fail(OVRIG_INVALID_ARGUMENT,
                    "ovrig_edit_remove_prim: not a prim");
    }
    op.kind = PendingOp::Remove;
    edit->ops.push_back(std::move(op));
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_edit_remove_prim_spec(ovrig_edit_t *edit, uint32_t layer_index,
                            ovrig_path_id_t prim)
try {
    PendingOp op;
    if (!edit || !edit->scene->Path(prim, &op.path) || !op.path.IsPrimPath()) {
        return Fail(OVRIG_INVALID_ARGUMENT,
                    "ovrig_edit_remove_prim_spec: not a prim");
    }
    ovrig_scene &scene = *edit->scene;
    scene.RefreshLayers();
    const auto *entry = scene.LayerAt(layer_index);
    if (!entry) {
        return Fail(OVRIG_NOT_FOUND, "ovrig_edit_remove_prim_spec: no layer");
    }
    if (entry->info.muted || entry->info.hidden || entry->info.missing) {
        return Fail(OVRIG_INVALID_ARGUMENT,
                    "ovrig_edit_remove_prim_spec: " + entry->name +
                        " is muted or missing");
    }
    op.kind = PendingOp::RemoveSpec;
    op.layer = entry->layer;
    edit->ops.push_back(std::move(op));
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_edit_create_attribute(ovrig_edit_t *edit, ovrig_path_id_t prim,
                            ovrig_str_t name, ovrig_str_t type_name)
try {
    PendingOp op;
    SdfPath path;
    const std::string property = Text(name);
    if (!edit || !edit->scene->Path(prim, &path) || !path.IsPrimPath() ||
        !SdfPath::IsValidNamespacedIdentifier(property)) {
        return Fail(OVRIG_INVALID_ARGUMENT,
                    "ovrig_edit_create_attribute: not a prim and a name");
    }
    op.kind = PendingOp::CreateAttribute;
    op.path = path.AppendProperty(TfToken(property));
    op.typeName = TfToken(Text(type_name));
    edit->ops.push_back(std::move(op));
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_edit_anim_layer(ovrig_edit_t *edit, ovrig_path_id_t target,
                      ovrig_anim_layer_op_t op, ovrig_str_t text)
try {
    PendingOp pending;
    if (!edit || !edit->scene->Path(target, &pending.path) ||
        !pending.path.IsPrimPath() || op < OVRIG_ANIM_LAYER_ADD ||
        op > OVRIG_ANIM_LAYER_MERGE_DOWN) {
        return Fail(OVRIG_INVALID_ARGUMENT,
                    "ovrig_edit_anim_layer: not a prim and a stack edit");
    }
    pending.kind = PendingOp::AnimLayer;
    pending.index = uint32_t(op);
    pending.text = Text(text);
    if (op == OVRIG_ANIM_LAYER_BLEND && pending.text != "replace" &&
        pending.text != "combine") {
        return Fail(OVRIG_INVALID_ARGUMENT,
                    "ovrig_edit_anim_layer: a blend is replace or combine");
    }
    edit->ops.push_back(std::move(pending));
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_edit_weight(ovrig_edit_t *edit, ovrig_path_id_t mover,
                  ovrig_path_id_t node, ovrig_weight_op_t op, ovrig_str_t text,
                  const double *values, uint32_t count)
try {
    PendingOp pending;
    if (!edit || !edit->scene->Path(mover, &pending.path) ||
        !pending.path.IsPrimPath() || op < OVRIG_WEIGHT_ADD ||
        op > OVRIG_WEIGHT_BIND || (count && !values)) {
        return Fail(OVRIG_INVALID_ARGUMENT,
                    "ovrig_edit_weight: not a mover and a weight edit");
    }
    if (node != OVRIG_INVALID_PATH_ID &&
        (!edit->scene->Path(node, &pending.arcTarget) ||
         !pending.arcTarget.IsPrimPath())) {
        return Fail(OVRIG_INVALID_ARGUMENT, "ovrig_edit_weight: not a node");
    }
    if (op == OVRIG_WEIGHT_BIND) {
        pending.arcTarget = SdfPath();
    } else if (op != OVRIG_WEIGHT_ADD && pending.arcTarget.IsEmpty()) {
        return Fail(OVRIG_INVALID_ARGUMENT,
                    "ovrig_edit_weight: the edit needs a node");
    }
    pending.kind = PendingOp::Weight;
    pending.index = uint32_t(op);
    pending.text = Text(text);
    pending.values.assign(values, values + count);
    edit->ops.push_back(std::move(pending));
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_edit_skin_weights(ovrig_edit_t *edit, ovrig_path_id_t mover,
                        uint32_t influence, const uint32_t *points,
                        const float *weights, uint32_t count, bool normalise)
try {
    PendingOp pending;
    if (!edit || !edit->scene->Path(mover, &pending.path) ||
        !pending.path.IsPrimPath() || !count || !points || !weights) {
        return Fail(OVRIG_INVALID_ARGUMENT,
                    "ovrig_edit_skin_weights: not a mover and its points");
    }
    pending.kind = PendingOp::SkinWeights;
    pending.index = influence;
    pending.active = normalise;
    pending.points.assign(points, points + count);
    pending.values.assign(weights, weights + count);
    edit->ops.push_back(std::move(pending));
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_edit_sculpt(ovrig_edit_t *edit, const ovrig_stroke_t *stroke)
try {
    const char *const call = "ovrig_edit_sculpt";
    if (!edit || !stroke || !(stroke->count || stroke->own_count) ||
        (stroke->count &&
         (!stroke->indices || !stroke->before || !stroke->after)) ||
        (stroke->own_count &&
         (!stroke->own || stroke->own_count != stroke->target.count))) {
        return Fail(OVRIG_INVALID_ARGUMENT, std::string(call) + ": no stroke");
    }
    const ovrig_sculpt_desc_t &target = stroke->target;
    PendingOp op;
    if (target.target < OVRIG_SCULPT_POINTS ||
        target.target > OVRIG_SCULPT_SHAPE || !HasParts(target) ||
        !edit->scene->Path(target.prim, &op.path) || !op.path.IsPrimPath() ||
        (target.target == OVRIG_SCULPT_WEIGHTS &&
         !edit->scene->Path(target.node, &op.arcTarget)) ||
        (target.target == OVRIG_SCULPT_SHAPE &&
         !edit->scene->Paths(target.samples, target.count, &op.targets))) {
        return Fail(OVRIG_INVALID_ARGUMENT, std::string(call) + ": no target");
    }
    const size_t components = target.target == OVRIG_SCULPT_POINTS ||
                                      target.target == OVRIG_SCULPT_SHAPE
                                  ? 3
                                  : 1;
    op.kind = PendingOp::Sculpt;
    op.sculpt = target.target;
    op.pose = stroke->pose;
    if (target.target == OVRIG_SCULPT_POINTS) {
        op.path = op.path.AppendProperty(UsdGeomTokens->points);
        op.time = target.time;
    }
    if (target.target == OVRIG_SCULPT_INFLUENCE) {
        op.index = target.influences[0];
        if (target.count > 1 && !stroke->slots) {
            return Fail(OVRIG_INVALID_ARGUMENT, std::string(call) +
                                                    ": several influences "
                                                    "without their rows");
        }
    }
    op.active = stroke->normalise;
    op.pointCount = stroke->point_count;
    for (uint32_t i = 0; i < stroke->count; ++i) {
        if (stroke->indices[i] >= stroke->point_count) {
            return Fail(OVRIG_INVALID_ARGUMENT,
                        std::string(call) + ": a point the mesh has not");
        }
    }
    const size_t numbers = size_t(stroke->count) * components;
    op.points.assign(stroke->indices, stroke->indices + stroke->count);
    op.strokeBefore.assign(stroke->before, stroke->before + numbers);
    op.values.assign(stroke->after, stroke->after + numbers);
    if (stroke->slots && target.target == OVRIG_SCULPT_INFLUENCE) {
        if (!stroke->row_influences_before || !stroke->row_weights_before ||
            !stroke->row_influences_after || !stroke->row_weights_after ||
            (stroke->lock_count && !stroke->locks)) {
            return Fail(OVRIG_INVALID_ARGUMENT,
                        std::string(call) + ": no rows");
        }
        const size_t slots = size_t(stroke->count) * stroke->slots;
        ovrig::SkinRows &rows = op.skinRows;
        rows.size = int(stroke->slots);
        rows.beforeIndices.assign(stroke->row_influences_before,
                                  stroke->row_influences_before + slots);
        rows.beforeWeights.assign(stroke->row_weights_before,
                                  stroke->row_weights_before + slots);
        rows.afterIndices.assign(stroke->row_influences_after,
                                 stroke->row_influences_after + slots);
        rows.afterWeights.assign(stroke->row_weights_after,
                                 stroke->row_weights_after + slots);
        rows.locked.assign(stroke->locks, stroke->locks + stroke->lock_count);
    }
    if (target.target == OVRIG_SCULPT_SHAPE &&
        !TakeDeltas(stroke->own, stroke->own_count, stroke->point_count,
                    &op.many)) {
        return Fail(OVRIG_INVALID_ARGUMENT, std::string(call) + ": no offsets");
    }
    edit->ops.push_back(std::move(op));
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_edit_run(ovrig_edit_t *edit, const ovrig_str_t *labels, uint32_t count,
               uint32_t undone)
try {
    if (!edit || !labels || !count || undone > count ||
        edit->ops.size() != count) {
        return Fail(OVRIG_INVALID_ARGUMENT, "ovrig_edit_run: no such run");
    }
    const PendingOp &first = edit->ops.front();
    for (const PendingOp &op : edit->ops) {
        const bool sameTime =
            op.time == first.time ||
            (std::isnan(op.time) && std::isnan(first.time));
        if (op.kind != PendingOp::Sculpt || op.sculpt != first.sculpt ||
            (op.sculpt != OVRIG_SCULPT_SHAPE &&
             op.sculpt != OVRIG_SCULPT_POINTS) ||
            !sameTime || op.path != first.path || op.targets != first.targets ||
            op.pose != first.pose || op.pointCount != first.pointCount ||
            !op.many.empty()) {
            return Fail(OVRIG_INVALID_ARGUMENT,
                        "ovrig_edit_run: not strokes on one thing in one pose");
        }
    }
    for (uint32_t i = 0; i < count; ++i) {
        edit->run.push_back(Text(labels[i]));
    }
    edit->undone = undone;
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_scene_run_refused(ovrig_scene_t *scene, uint32_t *out_stroke)
try {
    if (!scene || !out_stroke) {
        return Fail(OVRIG_INVALID_ARGUMENT, "ovrig_scene_run_refused: null");
    }
    if (scene->runRefused < 0) {
        return Fail(OVRIG_NOT_FOUND,
                    "ovrig_scene_run_refused: no stroke was refused");
    }
    *out_stroke = uint32_t(scene->runRefused);
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_scene_sculpt_open(ovrig_scene_t *scene, const ovrig_sculpt_desc_t *desc,
                        ovrig_sculpt_t **out_sculpt)
try {
    const char *const call = "ovrig_scene_sculpt_open";
    if (!scene || !desc || !out_sculpt) {
        return Fail(OVRIG_INVALID_ARGUMENT, std::string(call) + ": null");
    }
    *out_sculpt = nullptr;
    if (desc->abi_version != OVRIG_ABI_VERSION) {
        return Fail(OVRIG_ABI_MISMATCH,
                    std::string(call) + ": ABI version mismatch");
    }
    if (desc->target < OVRIG_SCULPT_POINTS ||
        desc->target > OVRIG_SCULPT_SHAPE || !HasParts(*desc)) {
        return Fail(OVRIG_INVALID_ARGUMENT,
                    std::string(call) + ": no such target");
    }
    ovrig::SculptSource source;
    if (const ovrig_status_t s = ReadSculpt(scene, *desc, call, &source)) {
        return s;
    }
    *out_sculpt = ovrig::OpenSculpt(*desc, std::move(source));
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_scene_sculpt_sync(ovrig_scene_t *scene, ovrig_sculpt_t *sculpt,
                        uint32_t *out_changed)
try {
    const char *const call = "ovrig_scene_sculpt_sync";
    if (!scene || !sculpt || !out_changed) {
        return Fail(OVRIG_INVALID_ARGUMENT, std::string(call) + ": null");
    }
    ovrig::SculptSource source;
    if (const ovrig_status_t s =
            ReadSculpt(scene, ovrig::SculptTarget(*sculpt), call, &source)) {
        return s;
    }
    return ovrig::SyncSculpt(sculpt, std::move(source), out_changed);
}
OVRIG_GUARD

ovrig_status_t
ovrig_scene_sculpt_result(ovrig_scene_t *scene,
                          ovrig_sculpt_result_t *out_result)
try {
    if (!scene || !out_result) {
        return Fail(OVRIG_INVALID_ARGUMENT, "ovrig_scene_sculpt_result: null");
    }
    if (!scene->sculpted) {
        return Fail(OVRIG_NOT_FOUND,
                    "ovrig_scene_sculpt_result: no stroke has landed");
    }
    *out_result = scene->sculptResult;
    out_result->reason = View(scene->sculptReason);
    out_result->unreached = scene->sculptUnreached.data();
    out_result->unreached_count = uint32_t(scene->sculptUnreached.size());
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_edit_shape(ovrig_edit_t *edit, const ovrig_shape_edit_t *shape)
try {
    const std::string call = "ovrig_edit_shape: ";
    PendingOp op;
    if (!edit || !shape || shape->op < OVRIG_SHAPE_CREATE ||
        shape->op > OVRIG_SHAPE_TURN ||
        (shape->shape_count && !shape->shapes)) {
        return Fail(OVRIG_INVALID_ARGUMENT, call + "no such edit");
    }
    const bool several =
        shape->op == OVRIG_SHAPE_DUPLICATE || shape->op == OVRIG_SHAPE_REMOVE ||
        (shape->op >= OVRIG_SHAPE_MIRROR && shape->op != OVRIG_SHAPE_GO_TO_POSE);
    if (several ? !shape->shape_count ||
                      (shape->op == OVRIG_SHAPE_DUPLICATE && !shape->names) ||
                      (shape->op == OVRIG_SHAPE_PASTE && !shape->deltas)
                : !edit->scene->Path(shape->prim, &op.path) ||
                      !op.path.IsPrimPath() ||
                      (shape->other != OVRIG_INVALID_PATH_ID &&
                       !edit->scene->Path(shape->other, &op.arcTarget))) {
        return Fail(OVRIG_INVALID_ARGUMENT, call + "no such edit");
    }
    if (shape->axis > 2 || !std::isfinite(shape->amount)) {
        return Fail(OVRIG_INVALID_ARGUMENT, call + "no such axis or amount");
    }
    if (shape->point_count && !shape->points) {
        return Fail(OVRIG_INVALID_ARGUMENT, call + "no points");
    }
    if (!edit->scene->Paths(shape->shapes, shape->shape_count, &op.targets)) {
        return Fail(OVRIG_NOT_FOUND, call + "unknown path id");
    }
    op.kind = PendingOp::Shape;
    op.index = uint32_t(shape->op);
    op.text = Text(shape->name);
    op.values = {double(shape->amount)};
    op.indices = {int(shape->axis)};
    op.append = shape->flag;
    op.active = shape->from_positive;
    if (shape->op == OVRIG_SHAPE_MIRROR) {
        op.others.resize(op.targets.size());
        for (size_t i = 0; shape->to && i < op.others.size(); ++i) {
            if (shape->to[i] != OVRIG_INVALID_PATH_ID &&
                !edit->scene->Path(shape->to[i], &op.others[i])) {
                return Fail(OVRIG_NOT_FOUND, call + "unknown path id");
            }
        }
    } else if (shape->op == OVRIG_SHAPE_DUPLICATE) {
        for (uint32_t i = 0; i < shape->shape_count; ++i) {
            op.variants.push_back(Text(shape->names[i]));
        }
    } else if (shape->op == OVRIG_SHAPE_PASTE &&
               !TakeDeltas(shape->deltas, shape->shape_count, INT32_MAX,
                           &op.many)) {
        return Fail(OVRIG_INVALID_ARGUMENT, call + "no offsets");
    }
    if (shape->op == OVRIG_SHAPE_PASTE || shape->op == OVRIG_SHAPE_SCALE) {
        const std::set<int> some(shape->points,
                                 shape->points + shape->point_count);
        op.indices.assign(some.begin(), some.end());
        for (size_t i = 0; !some.empty() && i < op.many.size(); ++i) {
            op.many[i] = OfPoints(op.many[i], op.indices, !op.append);
        }
    }
    edit->ops.push_back(std::move(op));
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_edit_skin(ovrig_edit_t *edit, const ovrig_skin_edit_t *skin)
try {
    const std::string call = "ovrig_edit_skin: ";
    PendingOp op;
    const ovrig_skin_clip_t *const clip = skin ? skin->clip : nullptr;
    if (!edit || !skin || skin->op < OVRIG_SKIN_REMOVE ||
        skin->op > OVRIG_SKIN_PASTE || !skin->influence_count ||
        !skin->influences || (skin->locked_count && !skin->locked) ||
        skin->axis > 2 || !std::isfinite(skin->amount) ||
        !edit->scene->Path(skin->mover, &op.path) || !op.path.IsPrimPath() ||
        (skin->op == OVRIG_SKIN_PASTE &&
         (!clip || !clip->influence_count || !clip->influences ||
          (clip->point_count && (!clip->points || !clip->weights))))) {
        return Fail(OVRIG_INVALID_ARGUMENT, call + "no such edit");
    }
    op.kind = PendingOp::Skin;
    op.index = uint32_t(skin->op);
    op.influences.assign(skin->influences,
                         skin->influences + skin->influence_count);
    op.locked.assign(skin->locked, skin->locked + skin->locked_count);
    op.values = {double(skin->amount)};
    op.iterations = std::min(skin->iterations, 64u);
    op.indices = {int(skin->axis)};
    op.active = skin->from_positive;
    if (skin->op == OVRIG_SKIN_PASTE) {
        op.clip.influences.assign(clip->influences,
                                  clip->influences + clip->influence_count);
        op.clip.pointCount = clip->mesh_points;
        op.clip.points.assign(clip->points, clip->points + clip->point_count);
        op.clip.weights.assign(clip->weights,
                               clip->weights + size_t(clip->point_count) *
                                                   clip->influence_count);
    }
    edit->ops.push_back(std::move(op));
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_scene_skin_result(ovrig_scene_t *scene, ovrig_skin_result_t *out_result)
try {
    if (!scene || !out_result) {
        return Fail(OVRIG_INVALID_ARGUMENT, "ovrig_scene_skin_result: null");
    }
    if (!scene->skinned) {
        return Fail(OVRIG_NOT_FOUND,
                    "ovrig_scene_skin_result: no skin was edited");
    }
    const rigExec::RigExecGroupReport &report = scene->skinReport;
    *out_result = {};
    out_result->reason = View(scene->skinReason);
    out_result->items = scene->skinItems.data();
    out_result->item_count = uint32_t(scene->skinItems.size());
    out_result->touched = uint32_t(report.points.size());
    out_result->unreached =
        reinterpret_cast<const uint32_t *>(report.stuck.data());
    out_result->unreached_count = uint32_t(report.stuck.size());
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_scene_skin_clip(ovrig_scene_t *scene, ovrig_path_id_t mover,
                      const uint32_t *influences, uint32_t count,
                      ovrig_skin_clip_t *out_clip)
try {
    const char *const call = "ovrig_scene_skin_clip";
    SdfPath path;
    if (const ovrig_status_t s = NeedPath(scene, mover, &path, call)) {
        return s;
    }
    if (!out_clip || !count || !influences) {
        return Fail(OVRIG_INVALID_ARGUMENT, std::string(call) + ": null");
    }
    rigExec::RigExecInfluenceClip &clip = scene->skinClip;
    try {
        if (!rigExec::RigExecCopyInfluences(
                rigExec::RigExecReadSkinTable(scene->stage, path),
                {influences, influences + count}, &clip)) {
            return Fail(OVRIG_NOT_FOUND,
                        std::string(call) + ": no such influences");
        }
    } catch (const std::exception &error) {
        return Fail(OVRIG_NOT_FOUND, std::string(call) + ": " + error.what());
    }
    *out_clip = {};
    out_clip->influences =
        reinterpret_cast<const uint32_t *>(clip.influences.data());
    out_clip->influence_count = uint32_t(clip.influences.size());
    out_clip->mesh_points = uint32_t(clip.pointCount);
    out_clip->points = reinterpret_cast<const uint32_t *>(clip.points.data());
    out_clip->weights = clip.weights.data();
    out_clip->point_count = uint32_t(clip.points.size());
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_scene_shape_result(ovrig_scene_t *scene, ovrig_shape_result_t *out_result)
try {
    if (!scene || !out_result) {
        return Fail(OVRIG_INVALID_ARGUMENT, "ovrig_scene_shape_result: null");
    }
    if (!scene->shaped) {
        return Fail(OVRIG_NOT_FOUND,
                    "ovrig_scene_shape_result: no shape was edited");
    }
    *out_result = scene->shapeResult;
    out_result->reason = View(scene->shapeReason);
    out_result->items = scene->shapeItems.data();
    out_result->item_count = uint32_t(scene->shapeItems.size());
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_scene_pose_goal(ovrig_scene_t *scene, ovrig_path_id_t pose, float amount,
                      ovrig_pose_goal_t *out_goal)
try {
    const char *const call = "ovrig_scene_pose_goal";
    SdfPath path;
    if (const ovrig_status_t s = NeedPath(scene, pose, &path, call)) {
        return s;
    }
    if (!out_goal || !std::isfinite(amount)) {
        return Fail(OVRIG_INVALID_ARGUMENT, std::string(call) + ": null");
    }
    *out_goal = {};
    ovrig_scene::PoseWay *found = nullptr;
    if (const ovrig_status_t s = FindPoseWay(*scene, path, &found)) {
        return s;
    }
    const ovrig_scene::PoseWay &way = *found;
    scene->goalValues.clear();
    for (const rigExec::RigExecControlValue &one : Along(way, amount)) {
        scene->goalValues.push_back(
            {scene->InternPath(one.property), one.value});
    }
    scene->goalRefused.clear();
    for (const auto &[control, why] : way.refused) {
        scene->goalRefused.push_back({scene->InternPath(control), View(why)});
    }
    out_goal->values = scene->goalValues.data();
    out_goal->value_count = uint32_t(scene->goalValues.size());
    out_goal->refused = scene->goalRefused.data();
    out_goal->refused_count = uint32_t(scene->goalRefused.size());
    out_goal->weight = way.weight;
    out_goal->recorded_weight = way.givenWeight;
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_scene_pose_weights(ovrig_scene_t *scene, ovrig_path_id_t pose,
                         float *out_weights, uint32_t count)
try {
    static const TfToken kWeight("outputs:weight");
    const char *const call = "ovrig_scene_pose_weights";
    SdfPath path;
    if (const ovrig_status_t s = NeedPath(scene, pose, &path, call)) {
        return s;
    }
    if (!out_weights || count < 2 || count > 1024) {
        return Fail(OVRIG_INVALID_ARGUMENT, std::string(call) + ": no steps");
    }
    ovrig_scene::PoseWay *found = nullptr;
    if (const ovrig_status_t s = FindPoseWay(*scene, path, &found)) {
        return s;
    }
    ovrig_scene::PoseWay &way = *found;
    if (way.weights.size() != count) {
        std::vector<rigExec::RigExecSculptPose> steps(count, way.at);
        for (uint32_t i = 0; i < count; ++i) {
            for (const rigExec::RigExecControlValue &one :
                 Along(way, double(i) / double(count - 1))) {
                steps[i].overrides.emplace_back(one.property,
                                                VtValue(one.value));
            }
        }
        try {
            way.weights = rigExec::RigExecEvaluateAlong(
                *scene->RigOf(path)->evaluator, scene->stage, steps,
                path.AppendProperty(kWeight));
        } catch (const std::exception &error) {
            return Fail(OVRIG_UNAVAILABLE, error.what());
        }
    }
    std::copy(way.weights.begin(), way.weights.end(), out_weights);
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_scene_pose_known(ovrig_scene_t *scene, ovrig_path_id_t pose,
                       bool *out_known)
try {
    const char *const call = "ovrig_scene_pose_known";
    SdfPath path;
    if (const ovrig_status_t s = NeedPath(scene, pose, &path, call)) {
        return s;
    }
    if (!out_known) {
        return Fail(OVRIG_INVALID_ARGUMENT, std::string(call) + ": null");
    }
    const Rig *const rig = scene->RigOf(path);
    const ovrig_scene::PoseWay *const way =
        rig ? KnownWay(*scene, *rig, path) : nullptr;
    *out_known = way && !way->weights.empty();
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_scene_shape_deltas(ovrig_scene_t *scene, ovrig_path_id_t sample,
                         ovrig_shape_deltas_t *out_deltas)
try {
    const char *const call = "ovrig_scene_shape_deltas";
    SdfPath path;
    if (const ovrig_status_t s = NeedPath(scene, sample, &path, call)) {
        return s;
    }
    if (!out_deltas) {
        return Fail(OVRIG_INVALID_ARGUMENT, std::string(call) + ": null");
    }
    *out_deltas = {};
    rigExec::RigExecShapeDeltas &deltas = scene->shapeDeltas;
    try {
        deltas = rigExec::RigExecReadShapeDeltas(scene->stage, path);
    } catch (const std::exception &error) {
        return Fail(OVRIG_NOT_FOUND, std::string(call) + ": " + error.what());
    }
    out_deltas->points =
        reinterpret_cast<const uint32_t *>(deltas.indices.data());
    out_deltas->offsets =
        reinterpret_cast<const float *>(deltas.offsets.data());
    out_deltas->count = uint32_t(deltas.indices.size());
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_scene_shapes_off(ovrig_scene_t *scene, const ovrig_path_id_t *shapes,
                       uint32_t count, ovrig_value_override_t *out_overrides,
                       uint32_t capacity, uint32_t *out_count)
try {
    const char *const call = "ovrig_scene_shapes_off";
    if (!scene || !out_count || !count || !shapes ||
        (capacity && !out_overrides)) {
        return Fail(OVRIG_INVALID_ARGUMENT, std::string(call) + ": null");
    }
    *out_count = 0;
    if (scene->compile) {
        return Fail(OVRIG_PENDING, "the rig is being compiled");
    }
    // Asked for the count alone, it is worked out; for them, it is there.
    if (!capacity) {
        SdfPathVector paths(count);
        for (uint32_t i = 0; i < count; ++i) {
            if (const ovrig_status_t s =
                    NeedPath(scene, shapes[i], &paths[i], call)) {
                return s;
            }
        }
        const Rig *const rig = scene->RigOf(paths.front());
        if (!rig) {
            return Fail(OVRIG_NOT_FOUND, std::string(call) + ": not in a rig");
        }
        scene->shapesOff.clear();
        try {
            const rigExec::RigExecSculptPose pose{UsdTimeCode(scene->time),
                                                  rig->standing};
            for (const auto &[path, value] : rigExec::RigExecPreviewShapesOff(
                     scene->stage, rig->path,
                     rig->evaluator->Evaluate(pose.time), pose, paths)) {
                scene->shapesOff.emplace_back(
                    path,
                    VtValue::Cast<double>(value).GetWithDefault<double>());
            }
        } catch (const std::exception &error) {
            return Fail(OVRIG_UNAVAILABLE,
                        std::string(call) + ": " + error.what());
        }
    }
    const auto &off = scene->shapesOff;
    *out_count = uint32_t(off.size());
    for (size_t i = 0; i < std::min<size_t>(off.size(), capacity); ++i) {
        out_overrides[i] = {scene->InternPath(off[i].first), &off[i].second, 1};
    }
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_scene_shape_movers(ovrig_scene_t *scene, ovrig_path_id_t mesh,
                         ovrig_path_id_t *out_movers, uint32_t capacity,
                         uint32_t *out_count)
try {
    const char *const call = "ovrig_scene_shape_movers";
    SdfPath path;
    if (const ovrig_status_t s = NeedPath(scene, mesh, &path, call)) {
        return s;
    }
    if (!out_count || (capacity && !out_movers)) {
        return Fail(OVRIG_INVALID_ARGUMENT, std::string(call) + ": null");
    }
    *out_count = 0;
    for (const ovrig_scene::ShapeMover &one : ShapeMovers(*scene)) {
        if (one.mesh == path) {
            if (*out_count < capacity) {
                out_movers[*out_count] = scene->InternPath(one.mover);
            }
            ++*out_count;
        }
    }
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_scene_shapes_ahead(ovrig_scene_t *scene, ovrig_path_id_t mesh,
                         ovrig_standing_t **out_standing)
try {
    const char *const call = "ovrig_scene_shapes_ahead";
    SdfPath path;
    if (const ovrig_status_t s = NeedPath(scene, mesh, &path, call)) {
        return s;
    }
    if (!out_standing) {
        return Fail(OVRIG_INVALID_ARGUMENT, std::string(call) + ": null");
    }
    *out_standing = nullptr;
    for (const ovrig_scene::ShapeMover &one : ShapeMovers(*scene)) {
        if (one.mesh == path) {
            const std::shared_ptr<ovrig::RigSession> &session =
                SessionOf(*scene, one.rig);
            if (session->Due()) {
                *out_standing = ovrig::StandingAhead(session);
            }
            break;
        }
    }
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_scene_shapes_copy(ovrig_scene_t *scene, ovrig_path_id_t of,
                        double milliseconds, ovrig_copy_state_t *out_state)
try {
    const char *const call = "ovrig_scene_shapes_copy";
    if (!scene || !out_state || !(milliseconds > 0)) {
        return Fail(OVRIG_INVALID_ARGUMENT, std::string(call) + ": null");
    }
    *out_state = OVRIG_COPY_NONE;
    *scene->copies = true;
    if (scene->compile) {
        return OVRIG_OK; // the rigs are with its thread
    }
    if (scene->rigSession && scene->rigSession->Awaits()) {
        *out_state = CopyRig(*scene, scene->rigSession, milliseconds);
        return OVRIG_OK;
    }
    if (of == OVRIG_INVALID_PATH_ID) {
        return OVRIG_OK;
    }
    SdfPath path;
    if (const ovrig_status_t s = NeedPath(scene, of, &path, call)) {
        return s;
    }
    // One that is kept for a mesh in hand is not taken from it.
    const bool kept = scene->rigSession && scene->rigSession.use_count() > 1;
    for (const ovrig_scene::ShapeMover &one : ShapeMovers(*scene)) {
        if ((one.mesh == path || one.mover == path) &&
            (!kept || scene->rigSession->Rig() == one.rig)) {
            *out_state =
                CopyRig(*scene, SessionOf(*scene, one.rig), milliseconds);
            break;
        }
    }
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_scene_sculpt_ahead(ovrig_scene_t *scene, ovrig_path_id_t mesh,
                         ovrig_standing_t **out_standing)
try {
    static const TfToken kLeftHanded("leftHanded");
    const char *const call = "ovrig_scene_sculpt_ahead";
    SdfPath path;
    if (const ovrig_status_t s = NeedPath(scene, mesh, &path, call)) {
        return s;
    }
    if (!out_standing) {
        return Fail(OVRIG_INVALID_ARGUMENT, std::string(call) + ": null");
    }
    *out_standing = nullptr;
    const ovrig::TouchMesh *const posed = scene->Touch().Mesh(path);
    if (!posed) {
        return OVRIG_OK;
    }
    const size_t points = posed->geometry.GetPoints().size();
    TfToken orientation;
    const UsdGeomMesh prim(scene->stage->GetPrimAtPath(path));
    const bool left = prim &&
                      prim.GetOrientationAttr().Get(&orientation) &&
                      orientation == kLeftHanded;
    std::function<void()> connect;
    if (!scene->topologies->Has(posed->counts, posed->indices, points, left)) {
        connect = [all = scene->topologies, counts = posed->counts,
                   indices = posed->indices, points, left] {
            std::string why; // the mesh says so once it is opened
            all->Of(counts, indices, points, left, &why);
        };
    }
    SdfPathVector movers;
    for (const ovrig_scene::ShapeMover &one : ShapeMovers(*scene)) {
        if (one.mesh == path && !one.listed) {
            movers.push_back(one.mover);
        }
    }
    // Returns false, with nothing done, when it would have to wait and may not.
    std::function<bool(bool)> list;
    if (!movers.empty()) {
        list = [coming = std::make_shared<ovrig_scene::ShapesAhead::Coming>(
                    scene->shapesAhead),
                ahead = scene->shapesAhead, stage = scene->stage,
                edits = scene->stageEdits, movers](bool waits) mutable {
            std::optional<ovrig::LayerLock> layers;
            layers.emplace(std::try_to_lock);
            if (!*layers) {
                // That can take seconds, so who asks meanwhile is not to.
                ahead->coming = false;
                if (!waits) {
                    return false;
                }
                layers.emplace();
            }
            // The last to have the stage, maybe: it goes under the lock.
            const UsdStageRefPtr here = std::move(stage);
            const std::lock_guard<std::mutex> lock(ahead->held);
            const auto done = std::move(coming);
            if (ahead->claimed) {
                return true;
            }
            ahead->lists.clear();
            ahead->edits = *edits;
            for (const SdfPath &mover : movers) {
                try {
                    ovrig_scene::ShapesAhead::List made;
                    ListShapes(here, mover, &made.infos, &made.partners);
                    ahead->lists[mover] = std::move(made);
                } catch (const std::exception &) {
                    // Who asks for them is told.
                }
            }
            return true;
        };
    }
    if (connect || list) {
        *out_standing = ovrig::WorkAhead([connect = std::move(connect),
                                          list = std::move(list)] {
            // The shapes first: who chooses a brush waits for them.
            const bool listed = !list || list(false);
            if (connect) {
                connect();
            }
            if (!listed) {
                list(true);
            }
        });
    }
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_scene_shapes_ready(ovrig_scene_t *scene, bool *out_ready)
try {
    if (!scene || !out_ready) {
        return Fail(OVRIG_INVALID_ARGUMENT, "ovrig_scene_shapes_ready: null");
    }
    ovrig_scene::ShapesAhead &ahead = *scene->shapesAhead;
    *out_ready = false;
    if (ahead.coming) {
        return OVRIG_OK;
    }
    const std::unique_lock<std::mutex> lock(ahead.held, std::try_to_lock);
    if (lock.owns_lock()) {
        ahead.claimed = true;
        *out_ready = true;
    }
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_scene_shapes_done(ovrig_scene_t *scene, ovrig_standing_t **out_standing)
try {
    if (!scene || !out_standing) {
        return Fail(OVRIG_INVALID_ARGUMENT, "ovrig_scene_shapes_done: null");
    }
    *out_standing = nullptr;
    const auto &sample = scene->posedSample;
    const auto &pose = scene->sculptPose;
    // Whoever else has one of them is a mesh in hand or at work on it.
    if (!scene->rigSession || pose.use_count() > 1 ||
        sample.use_count() > 1 + long(pose && pose->sample == sample) ||
        scene->rigSession.use_count() > 1 + long(sample != nullptr)) {
        return OVRIG_OK;
    }
    scene->sculptPose.reset();
    scene->posedSample.reset();
    scene->rigSession.reset();
    *out_standing = ovrig::StandingAhead(nullptr);
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_scene_shapes(ovrig_scene_t *scene, ovrig_path_id_t mover,
                   ovrig_shape_t *out_shapes, uint32_t capacity,
                   uint32_t *out_count)
try {
    const char *const call = "ovrig_scene_shapes";
    SdfPath path;
    if (const ovrig_status_t s = NeedPath(scene, mover, &path, call)) {
        return s;
    }
    if (!out_count || (capacity && !out_shapes)) {
        return Fail(OVRIG_INVALID_ARGUMENT, std::string(call) + ": null");
    }
    *out_count = 0;
    const ovrig_scene::ShapeMover *list = nullptr;
    try {
        list = &ShapesOf(*scene, path);
        // Who looks at a mesh's shapes asks next which are on.
        scene->ShapeWiring(list->rig, list->mesh);
    } catch (const std::exception &error) {
        return Fail(OVRIG_INVALID_ARGUMENT,
                    std::string(call) + ": " + error.what());
    }
    if (scene->dirty) {
        scene->Evaluate();
    }
    const std::vector<rigExec::RigExecShapeInfo> &shapes = list->infos;
    const Rig *const rig = scene->RigOf(path);
    static const TfToken kWeight("inputs:weight");
    scene->shapeParts.assign(shapes.size(), {});
    scene->shapeSamples.assign(shapes.size(), {});
    *out_count = uint32_t(shapes.size());
    for (size_t i = 0; i < shapes.size(); ++i) {
        const rigExec::RigExecShapeInfo &shape = shapes[i];
        std::vector<ovrig_path_id_t> &parts = scene->shapeParts[i];
        std::vector<ovrig_shape_sample_t> &samples = scene->shapeSamples[i];
        for (const SdfPath &part : shape.combinedShapes) {
            parts.push_back(scene->InternPath(part));
        }
        for (const rigExec::RigExecShapeSampleInfo &sample : shape.samples) {
            samples.push_back(
                {scene->InternPath(sample.path), sample.activation});
        }
        if (i >= capacity) {
            continue;
        }
        ovrig_shape_t &row = out_shapes[i];
        row = {};
        row.prim = scene->InternPath(shape.path);
        row.weight_attr =
            scene->InternPath(shape.path.AppendProperty(kWeight));
        row.driver = scene->InternPath(shape.weightSource.GetPrimPath());
        row.combined = parts.data();
        row.combined_count = uint32_t(parts.size());
        row.samples = samples.data();
        row.sample_count = uint32_t(samples.size());
        row.weight = rig ? ShapeWeight(*scene, *rig, shape) : shape.weight;
        row.on = shape.on;
        row.interpolator = scene->InternPath(shape.interpolator);
        row.partner = scene->InternPath(list->partners[i]);
    }
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_scene_firing(ovrig_scene_t *scene, ovrig_path_id_t mesh,
                   const uint32_t *points, uint32_t point_count,
                   ovrig_firing_shape_t *out_shapes, uint32_t capacity,
                   uint32_t *out_count)
try {
    const char *const call = "ovrig_scene_firing";
    SdfPath path;
    if (const ovrig_status_t s = NeedPath(scene, mesh, &path, call)) {
        return s;
    }
    if (!out_count || (capacity && !out_shapes) || (point_count && !points)) {
        return Fail(OVRIG_INVALID_ARGUMENT, std::string(call) + ": null");
    }
    *out_count = 0;
    std::vector<rigExec::RigExecFiringShape> firing;
    if (const ovrig_status_t s =
            FiringOn(*scene, path, {points, points + point_count}, &firing)) {
        return s;
    }
    *out_count = uint32_t(firing.size());
    for (size_t i = 0; i < std::min<size_t>(firing.size(), capacity); ++i) {
        out_shapes[i] = {scene->InternPath(firing[i].shape),
                         scene->InternPath(firing[i].pose), firing[i].weight,
                         firing[i].offset};
    }
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_edit_subset(ovrig_edit_t *edit, ovrig_path_id_t mesh, ovrig_str_t name,
                  ovrig_subset_op_t op, ovrig_str_t text,
                  const int32_t *indices, uint32_t count)
try {
    PendingOp pending;
    if (!edit || !edit->scene->Path(mesh, &pending.path) ||
        !pending.path.IsPrimPath() || op < OVRIG_SUBSET_CREATE ||
        op > OVRIG_SUBSET_SET_FAMILY_TYPE || (count && !indices)) {
        return Fail(OVRIG_INVALID_ARGUMENT,
                    "ovrig_edit_subset: not a mesh and a subset edit");
    }
    pending.kind = PendingOp::Subset;
    pending.index = uint32_t(op);
    pending.text = Text(name);
    pending.asset = Text(text);
    pending.indices.assign(indices, indices + count);
    if (op == OVRIG_SUBSET_RENAME) {
        // The new name's spec comes, then the old one's goes: two changes
        // of the one step.
        pending.index = uint32_t(ovrig::SubsetCopy);
        edit->ops.push_back(pending);
        pending.index = uint32_t(ovrig::SubsetDelete);
    }
    edit->ops.push_back(std::move(pending));
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_edit_set_time_range(ovrig_edit_t *edit, double start, double end)
try {
    if (!edit || !std::isfinite(start) || !std::isfinite(end) || start > end) {
        return Fail(OVRIG_INVALID_ARGUMENT,
                    "ovrig_edit_set_time_range: the start must be a frame "
                    "no later than the end");
    }
    for (const auto &[field, frame] :
         {std::pair{SdfFieldKeys->StartTimeCode, start},
          std::pair{SdfFieldKeys->EndTimeCode, end}}) {
        PendingOp op;
        op.kind = PendingOp::TimeCode;
        op.path = SdfPath::AbsoluteRootPath();
        op.field = field;
        op.values = {frame};
        edit->ops.push_back(std::move(op));
    }
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_edit_set_active(ovrig_edit_t *edit, ovrig_path_id_t prim, bool active)
try {
    PendingOp op;
    if (!edit || !edit->scene->Path(prim, &op.path) || !op.path.IsPrimPath()) {
        return Fail(OVRIG_INVALID_ARGUMENT,
                    "ovrig_edit_set_active: not a prim");
    }
    op.kind = PendingOp::SetActive;
    op.active = active;
    edit->ops.push_back(std::move(op));
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_edit_move_child(ovrig_edit_t *edit, ovrig_path_id_t prim,
                      ovrig_path_id_t beside, bool after)
try {
    SdfPath child;
    if (!edit || !edit->scene->Path(prim, &child) || !child.IsPrimPath()) {
        return Fail(OVRIG_INVALID_ARGUMENT,
                    "ovrig_edit_move_child: not a prim");
    }
    PendingOp op;
    op.kind = PendingOp::MoveChild;
    op.path = child.GetParentPath();
    op.text = child.GetName();
    if (beside != OVRIG_INVALID_PATH_ID) {
        SdfPath sibling;
        if (!edit->scene->Path(beside, &sibling) || !sibling.IsPrimPath() ||
            sibling.GetParentPath() != op.path || sibling == child) {
            return Fail(OVRIG_INVALID_ARGUMENT,
                        "ovrig_edit_move_child: not a sibling");
        }
        op.key = sibling.GetNameToken();
        op.append = after;
    }
    edit->ops.push_back(std::move(op));
    return OVRIG_OK;
}
OVRIG_GUARD

} // extern "C"

namespace {

ovrig_scene::PrimRow
MakePrimRow(ovrig_scene &scene, const UsdPrim &prim)
{
    ovrig_scene::PrimRow row;
    row.name = prim.GetName().GetString();
    row.type = prim.GetTypeName().GetString();
    TfToken kind;
    if (UsdModelAPI(prim).GetKind(&kind)) {
        row.kind = kind.GetString();
    }
    row.raw.path = scene.InternPath(prim.GetPath());
    uint32_t children = 0;
    for (const UsdPrim &child : prim.GetFilteredChildren(!UsdPrimIsAbstract)) {
        (void)child;
        ++children;
    }
    row.raw.child_count = children;
    row.raw.active = prim.IsActive();
    row.raw.defined = prim.IsDefined();
    row.raw.instance = prim.IsInstance();
    row.raw.arcs = prim.HasAuthoredReferences() || prim.HasAuthoredPayloads() ||
                   prim.HasAuthoredInherits() ||
                   prim.HasAuthoredSpecializes() || prim.HasVariantSets();
    row.raw.rig = std::any_of(
        scene.rigs.begin(), scene.rigs.end(), [&prim](const Rig &rig) {
            return rig.path == prim.GetPath() ||
                   rig.path.GetParentPath() == prim.GetPath();
        });
    return row;
}

ovrig_prim_info_t
Raw(const ovrig_scene::PrimRow &row)
{
    ovrig_prim_info_t raw = row.raw;
    raw.name = View(row.name);
    raw.type_name = View(row.type);
    raw.kind = View(row.kind);
    return raw;
}

} // namespace

extern "C" {

ovrig_status_t
ovrig_scene_prim_children(ovrig_scene_t *scene, ovrig_path_id_t parent,
                          ovrig_prim_info_t *out_prims, uint32_t capacity,
                          uint32_t *out_count)
try {
    if (!scene || !out_count || (capacity && !out_prims)) {
        return Fail(OVRIG_INVALID_ARGUMENT, "ovrig_scene_prim_children: null");
    }
    SdfPath path = SdfPath::AbsoluteRootPath();
    if (parent != OVRIG_INVALID_PATH_ID) {
        if (const ovrig_status_t status =
                NeedPath(scene, parent, &path, "ovrig_scene_prim_children");
            status != OVRIG_OK) {
            return status;
        }
    }
    const UsdPrim prim = path.IsAbsoluteRootOrPrimPath()
                             ? scene->stage->GetPrimAtPath(path)
                             : UsdPrim();
    if (!prim) {
        return Fail(OVRIG_NOT_FOUND, "ovrig_scene_prim_children: no prim at " +
                                         path.GetString());
    }
    auto &rows = scene->primRows;
    rows.clear();
    for (const UsdPrim &child : prim.GetFilteredChildren(!UsdPrimIsAbstract)) {
        rows.push_back(MakePrimRow(*scene, child));
    }
    *out_count = uint32_t(rows.size());
    for (size_t i = 0; i < std::min<size_t>(rows.size(), capacity); ++i) {
        out_prims[i] = Raw(rows[i]);
    }
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_scene_prim_info(ovrig_scene_t *scene, ovrig_path_id_t prim,
                      ovrig_prim_info_t *out_prim)
try {
    if (!scene || !out_prim) {
        return Fail(OVRIG_INVALID_ARGUMENT, "ovrig_scene_prim_info: null");
    }
    SdfPath path;
    if (const ovrig_status_t status =
            NeedPath(scene, prim, &path, "ovrig_scene_prim_info");
        status != OVRIG_OK) {
        return status;
    }
    const UsdPrim usdPrim =
        path.IsPrimPath() ? scene->stage->GetPrimAtPath(path) : UsdPrim();
    if (!usdPrim) {
        return Fail(OVRIG_NOT_FOUND,
                    "ovrig_scene_prim_info: no prim at " + path.GetString());
    }
    scene->primRows.clear();
    scene->primRows.push_back(MakePrimRow(*scene, usdPrim));
    *out_prim = Raw(scene->primRows.front());
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_scene_properties(ovrig_scene_t *scene, ovrig_path_id_t prim,
                       ovrig_property_info_t *out_properties, uint32_t capacity,
                       uint32_t *out_count)
try {
    if (!scene || !out_count || (capacity && !out_properties)) {
        return Fail(OVRIG_INVALID_ARGUMENT, "ovrig_scene_properties: null");
    }
    SdfPath path;
    if (const ovrig_status_t status =
            NeedPath(scene, prim, &path, "ovrig_scene_properties");
        status != OVRIG_OK) {
        return status;
    }
    const UsdPrim usdPrim =
        path.IsPrimPath() ? scene->stage->GetPrimAtPath(path) : UsdPrim();
    if (!usdPrim) {
        return Fail(OVRIG_NOT_FOUND,
                    "ovrig_scene_properties: no prim at " + path.GetString());
    }
    auto &rows = scene->propertyRows;
    rows.clear();
    for (const UsdProperty &property : usdPrim.GetProperties()) {
        ovrig_scene::PropertyRow row;
        row.name = property.GetName().GetString();
        row.raw.path = scene->InternPath(property.GetPath());
        row.raw.custom = property.IsCustom();
        row.raw.authored = property.IsAuthored();
        SdfPathVector links;
        if (const UsdRelationship rel = property.As<UsdRelationship>()) {
            row.type = "rel";
            row.raw.relationship = true;
            rel.GetTargets(&links);
            row.value = OneLine(Items(links));
        } else if (const UsdAttribute attr = property.As<UsdAttribute>()) {
            row.type = attr.GetTypeName().GetAsToken().GetString();
            if (attr.HasAuthoredConnections()) {
                attr.GetConnections(&links);
            }
            switch (attr.GetResolveInfo(UsdTimeCode(scene->time)).GetSource()) {
            case UsdResolveInfoSourceFallback:
                row.raw.source = OVRIG_VALUE_FALLBACK;
                break;
            case UsdResolveInfoSourceDefault:
                row.raw.source = OVRIG_VALUE_DEFAULT;
                break;
            case UsdResolveInfoSourceTimeSamples:
                row.raw.source = OVRIG_VALUE_SAMPLES;
                break;
            case UsdResolveInfoSourceSpline:
                row.raw.source = OVRIG_VALUE_SPLINE;
                break;
            case UsdResolveInfoSourceValueClips:
                row.raw.source = OVRIG_VALUE_CLIPS;
                break;
            default:
                row.raw.source = OVRIG_VALUE_NONE;
                break;
            }
            VtValue value;
            const auto held = scene->overrides.find(property.GetPath());
            if (held != scene->overrides.end()) {
                ToValue(attr.GetTypeName(), held->second.data(),
                        uint32_t(held->second.size()), &value);
            } else {
                attr.Get(&value, UsdTimeCode(scene->time));
            }
            if (!value.IsEmpty()) {
                row.value = OneLine(Describe(value).text);
                std::vector<double> numbers;
                if (!value.IsArrayValued() && FromValue(value, &numbers) &&
                    numbers.size() <= 4) {
                    row.raw.components = uint32_t(numbers.size());
                }
            }
        }
        row.raw.link_count = uint32_t(links.size());
        rows.push_back(std::move(row));
    }
    *out_count = uint32_t(rows.size());
    for (size_t i = 0; i < std::min<size_t>(rows.size(), capacity); ++i) {
        ovrig_property_info_t raw = rows[i].raw;
        raw.name = View(rows[i].name);
        raw.type_name = View(rows[i].type);
        raw.value = View(rows[i].value);
        out_properties[i] = raw;
    }
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_scene_property_links(ovrig_scene_t *scene, ovrig_path_id_t property,
                           ovrig_path_id_t *out_paths, uint32_t capacity,
                           uint32_t *out_count)
try {
    if (!scene || !out_count || (capacity && !out_paths)) {
        return Fail(OVRIG_INVALID_ARGUMENT, "ovrig_scene_property_links: null");
    }
    SdfPath path;
    if (const ovrig_status_t status =
            NeedPath(scene, property, &path, "ovrig_scene_property_links");
        status != OVRIG_OK) {
        return status;
    }
    SdfPathVector links;
    if (!path.IsPropertyPath()) {
        return Fail(OVRIG_INVALID_ARGUMENT,
                    "ovrig_scene_property_links: not a property");
    }
    if (const UsdRelationship rel = scene->stage->GetRelationshipAtPath(path)) {
        rel.GetTargets(&links);
    } else if (const UsdAttribute attr =
                   scene->stage->GetAttributeAtPath(path)) {
        attr.GetConnections(&links);
    } else {
        return Fail(OVRIG_NOT_FOUND,
                    "ovrig_scene_property_links: no " + path.GetString());
    }
    *out_count = uint32_t(links.size());
    for (size_t i = 0; i < std::min<size_t>(links.size(), capacity); ++i) {
        out_paths[i] = scene->InternPath(links[i]);
    }
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_scene_value_info(ovrig_scene_t *scene, ovrig_path_id_t attribute,
                       ovrig_value_info_t *out_info)
try {
    const char *const call = "ovrig_scene_value_info";
    if (!scene || !out_info) {
        return Fail(OVRIG_INVALID_ARGUMENT, std::string(call) + ": null");
    }
    UsdAttribute attr;
    if (const ovrig_status_t s = NeedAttribute(scene, attribute, &attr, call)) {
        return s;
    }
    ovrig_value_info_t info{};
    const SdfValueTypeName type = attr.GetTypeName();
    VtValue value;
    attr.Get(&value, UsdTimeCode(scene->time));
    const ovrig::ValueShape shape = ovrig::ShapeOf(value);
    info.stride = shape.stride ? shape.stride : ovrig::StrideOf(type);
    info.array = type.IsArray();
    info.length = value.IsEmpty()         ? 0
                  : value.IsArrayValued() ? uint32_t(value.GetArraySize())
                                          : 1;
    ovrig::LimitsOf(attr, &info.low, &info.has_low, &info.high, &info.has_high,
                    &info.strict);
    *out_info = info;
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_scene_value_texts(ovrig_scene_t *scene, ovrig_path_id_t attribute,
                        ovrig_str_t *out_texts, uint32_t capacity,
                        uint32_t *out_count)
try {
    const char *const call = "ovrig_scene_value_texts";
    if (!scene || !out_count || (capacity && !out_texts)) {
        return Fail(OVRIG_INVALID_ARGUMENT, std::string(call) + ": null");
    }
    UsdAttribute attr;
    if (const ovrig_status_t s = NeedAttribute(scene, attribute, &attr, call)) {
        return s;
    }
    VtValue value;
    attr.Get(&value, UsdTimeCode(scene->time));
    if (!ovrig::TextsOf(value, &scene->valueTexts)) {
        return Fail(OVRIG_NOT_FOUND, std::string(call) + ": " +
                                         attr.GetPath().GetString() +
                                         " has no text");
    }
    return Views(scene->valueTexts, out_texts, capacity, out_count);
}
OVRIG_GUARD

ovrig_status_t
ovrig_scene_value_choices(ovrig_scene_t *scene, ovrig_path_id_t attribute,
                          ovrig_str_t *out_choices, uint32_t capacity,
                          uint32_t *out_count)
try {
    const char *const call = "ovrig_scene_value_choices";
    if (!scene || !out_count || (capacity && !out_choices)) {
        return Fail(OVRIG_INVALID_ARGUMENT, std::string(call) + ": null");
    }
    UsdAttribute attr;
    if (const ovrig_status_t s = NeedAttribute(scene, attribute, &attr, call)) {
        return s;
    }
    scene->valueTexts = ovrig::ChoicesOf(attr, UsdTimeCode(scene->time));
    return Views(scene->valueTexts, out_choices, capacity, out_count);
}
OVRIG_GUARD

ovrig_status_t
ovrig_scene_value_triples(ovrig_scene_t *scene, ovrig_path_id_t attribute,
                          float *out_xyz, uint32_t capacity,
                          uint32_t *out_count)
try {
    const char *const call = "ovrig_scene_value_triples";
    if (!scene || !out_count || (capacity && !out_xyz)) {
        return Fail(OVRIG_INVALID_ARGUMENT, std::string(call) + ": null");
    }
    UsdAttribute attr;
    if (const ovrig_status_t s = NeedAttribute(scene, attribute, &attr, call)) {
        return s;
    }
    VtValue value;
    attr.Get(&value, UsdTimeCode(scene->time));
    size_t length = 0;
    const float *const xyz = ovrig::Triples(value, &length);
    if (!value.IsHolding<VtVec3fArray>()) {
        return Fail(OVRIG_NOT_FOUND, std::string(call) + ": " +
                                         attr.GetPath().GetString() +
                                         " is no array of three floats");
    }
    *out_count = uint32_t(length);
    std::copy_n(xyz, 3 * std::min<size_t>(length, capacity), out_xyz);
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_scene_prim_world(ovrig_scene_t *scene, ovrig_path_id_t prim,
                       const ovrig_value_override_t *held, uint32_t count,
                       double *out_matrix)
try {
    const char *const call = "ovrig_scene_prim_world";
    if (!scene || !out_matrix || (count && !held)) {
        return Fail(OVRIG_INVALID_ARGUMENT, std::string(call) + ": null");
    }
    SdfPath path;
    if (const ovrig_status_t s = NeedPath(scene, prim, &path, call)) {
        return s;
    }
    const UsdPrim usdPrim = path.IsAbsoluteRootOrPrimPath()
                                ? scene->stage->GetPrimAtPath(path)
                                : UsdPrim();
    if (!usdPrim) {
        return Fail(OVRIG_NOT_FOUND,
                    std::string(call) + ": no prim at " + path.GetString());
    }
    std::map<SdfPath, std::vector<double>> numbers;
    for (uint32_t i = 0; i < count; ++i) {
        SdfPath attribute;
        if (!scene->Path(held[i].attribute, &attribute) ||
            (held[i].value_count && !held[i].values)) {
            return Fail(OVRIG_INVALID_ARGUMENT,
                        std::string(call) + ": not an attribute's numbers");
        }
        numbers[attribute].assign(held[i].values,
                                  held[i].values + held[i].value_count);
    }
    StoreMatrix(ovrig::WorldWith(usdPrim, UsdTimeCode(scene->time), numbers),
                out_matrix);
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_scene_drawn_meshes(ovrig_scene_t *scene, ovrig_path_id_t *out_meshes,
                         uint32_t capacity, uint32_t *out_count)
try {
    if (!scene || !out_count || (capacity && !out_meshes)) {
        return Fail(OVRIG_INVALID_ARGUMENT, "ovrig_scene_drawn_meshes: null");
    }
    uint32_t total = 0;
    const UsdTimeCode time(scene->time);
    for (const auto &mesh : scene->Touch().Meshes()) {
        const UsdGeomImageable drawn(scene->stage->GetPrimAtPath(mesh->path));
        if (!mesh->valid || !drawn ||
            drawn.ComputeVisibility(time) == UsdGeomTokens->invisible) {
            continue;
        }
        if (total < capacity) {
            out_meshes[total] = scene->InternPath(mesh->path);
        }
        ++total;
    }
    *out_count = total;
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_scene_placed_prims(ovrig_scene_t *scene, ovrig_path_id_t prim,
                         ovrig_path_id_t *out_prims, uint32_t capacity,
                         uint32_t *out_count)
try {
    if (!scene || !out_count || (capacity && !out_prims)) {
        return Fail(OVRIG_INVALID_ARGUMENT, "ovrig_scene_placed_prims: null");
    }
    SdfPath path;
    if (const ovrig_status_t status =
            NeedPath(scene, prim, &path, "ovrig_scene_placed_prims");
        status != OVRIG_OK) {
        return status;
    }
    const UsdPrim root =
        path.IsPrimPath() ? scene->stage->GetPrimAtPath(path) : UsdPrim();
    if (!root) {
        return Fail(OVRIG_NOT_FOUND,
                    "ovrig_scene_placed_prims: no prim at " + path.GetString());
    }
    static const TfToken kLightAPI("LightAPI");
    uint32_t total = 0;
    UsdPrimRange range(root);
    for (auto it = range.begin(); it != range.end(); ++it) {
        const UsdGeomXformable placed(*it);
        if (placed && *it != root && placed.GetResetXformStack()) {
            it.PruneChildren();
            continue;
        }
        const bool instancer = it->IsA<UsdGeomPointInstancer>();
        const bool instance = it->IsInstance();
        if (instancer || instance || it->IsA<UsdGeomGprim>() ||
            it->HasAPI(kLightAPI)) {
            if (total < capacity) {
                out_prims[total] = scene->InternPath(it->GetPath());
            }
            ++total;
        }
        // Its prototypes are placed by the instancer.
        if (instancer) {
            it.PruneChildren();
        }
    }
    *out_count = total;
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_scene_schema_properties(ovrig_scene_t *scene, ovrig_path_id_t prim,
                              ovrig_path_id_t *out_paths, uint32_t capacity,
                              uint32_t *out_count)
try {
    if (!scene || !out_count || (capacity && !out_paths)) {
        return Fail(OVRIG_INVALID_ARGUMENT,
                    "ovrig_scene_schema_properties: null");
    }
    SdfPath path;
    if (const ovrig_status_t status =
            NeedPath(scene, prim, &path, "ovrig_scene_schema_properties");
        status != OVRIG_OK) {
        return status;
    }
    const UsdPrim usdPrim =
        path.IsPrimPath() ? scene->stage->GetPrimAtPath(path) : UsdPrim();
    if (!usdPrim) {
        return Fail(OVRIG_NOT_FOUND,
                    "ovrig_scene_schema_properties: no prim at " +
                        path.GetString());
    }
    const UsdPrimDefinition &definition = usdPrim.GetPrimDefinition();
    uint32_t count = 0;
    for (const TfToken &name : definition.GetPropertyNames()) {
        if (!definition.GetSchemaAttributeSpec(name) &&
            !definition.GetSchemaRelationshipSpec(name)) {
            continue;
        }
        if (count < capacity) {
            out_paths[count] = scene->InternPath(path.AppendProperty(name));
        }
        ++count;
    }
    *out_count = count;
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_scene_prim_types(ovrig_scene_t *scene, ovrig_str_t *out_types,
                       uint32_t capacity, uint32_t *out_count)
try {
    if (!scene || !out_count || (capacity && !out_types)) {
        return Fail(OVRIG_INVALID_ARGUMENT, "ovrig_scene_prim_types: null");
    }
    auto &types = scene->primTypes;
    if (types.empty()) {
        std::set<TfType> derived;
        PlugRegistry::GetAllDerivedTypes(TfType::Find<UsdTyped>(), &derived);
        for (const TfType &type : derived) {
            const TfToken name =
                UsdSchemaRegistry::GetConcreteSchemaTypeName(type);
            if (!name.IsEmpty()) {
                types.push_back(name.GetString());
            }
        }
        std::sort(types.begin(), types.end());
    }
    *out_count = uint32_t(types.size());
    for (size_t i = 0; i < std::min<size_t>(types.size(), capacity); ++i) {
        out_types[i] = View(types[i]);
    }
    return OVRIG_OK;
}
OVRIG_GUARD

} // extern "C"

namespace {

// What a point mover does on a mesh with only its schema defaults.
enum class Bare {
    Runs,   // evaluates as it is
    Waits,  // the compile sets it aside until its inputs are wired
    Breaks, // the rig no longer evaluates: not offered
};

// The family a menu lists a point mover under, and what its defaults do.
// A mover with no family is one whose inputs are graph work (a cage, a
// surface, a curve, a plugin's own): no menu offers it.
struct OperatorKind {
    const char *type;
    const char *family;
    Bare bare;
};

const OperatorKind kOperatorKinds[] = {
    {"RigExecMatrixMover", "Bind", Bare::Waits},
    {"RigExecSkinMover", "Bind", Bare::Waits},
    {"RigExecBlendShapeMover", "Shape", Bare::Runs},
    {"RigExecMlMover", "Shape", Bare::Waits},
    {"RigExecPatchMover", "Shape", Bare::Waits},
    {"RigExecCurveMover", "", Bare::Breaks},
    {"RigExecLatticeMover", "", Bare::Waits},
    {"RigExecSurfaceMover", "", Bare::Waits},
    {"RigExecSurfaceBindingMover", "", Bare::Waits},
    {"RigExecDeltaMushMover", "Relax", Bare::Runs},
    {"RigExecSmoothMover", "Relax", Bare::Runs},
    {"RigExecVolumeCorrectMover", "Relax", Bare::Runs},
    {"RigExecWrinkleMover", "Relax", Bare::Runs},
    {"RigExecClothMover", "Simulate", Bare::Runs},
};

// What an operator of a type supports, read from its schema: every point
// mover blends through the common envelope, so each can take a weight
// object; shapes and per-joint weights show as the properties that hold
// them.
uint32_t
OperatorCapabilities(const TfToken &type)
{
    static const TfToken blendInputs("rigExec:blendInputs");
    static const TfToken jointWeights("rigExec:jointWeights");
    uint32_t bits = OVRIG_OPERATOR_TAKES_WEIGHT;
    const UsdPrimDefinition *definition =
        UsdSchemaRegistry::GetInstance().FindConcretePrimDefinition(type);
    if (!definition) {
        return bits;
    }
    for (const TfToken &name : definition->GetPropertyNames()) {
        if (name == blendInputs) {
            bits |= OVRIG_OPERATOR_HAS_SHAPES | OVRIG_OPERATOR_HAS_FIRING_POSES;
        } else if (name == jointWeights) {
            bits |= OVRIG_OPERATOR_HAS_JOINT_WEIGHTS;
        }
    }
    return bits;
}

// RigExecSmoothMover reads "Smooth", RigExecDeltaMushMover "Delta Mush".
std::string
OperatorName(const std::string &type)
{
    std::string name = type;
    if (name.rfind("RigExec", 0) == 0) {
        name.erase(0, 7);
    }
    if (EndsWith(name, "Mover") && name.size() > 5) {
        name.erase(name.size() - 5);
    }
    std::string spaced;
    for (size_t i = 0; i < name.size(); ++i) {
        if (i && std::isupper(static_cast<unsigned char>(name[i])) &&
            std::islower(static_cast<unsigned char>(name[i - 1]))) {
            spaced += ' ';
        }
        spaced += name[i];
    }
    return spaced;
}

} // namespace

extern "C" {

ovrig_status_t
ovrig_scene_operator_types(ovrig_scene_t *scene,
                           ovrig_operator_type_t *out_types, uint32_t capacity,
                           uint32_t *out_count)
try {
    if (!scene || !out_count || (capacity && !out_types)) {
        return Fail(OVRIG_INVALID_ARGUMENT, "ovrig_scene_operator_types: null");
    }
    auto &types = scene->operatorTypes;
    if (types.empty()) {
        // A lookup first, so the libraries that register plugin movers are
        // loaded before the registry is read.
        rigExec::RigExecFindMoverHandler(TfToken());
        for (const rigExec::RigExecMoverHandler &handler :
             rigExec::RigExecMoverHandlers()) {
            if (handler.domain != rigExec::RigExecMoverDomain::Points) {
                continue;
            }
            const std::string type(handler.schemaType);
            const char *family = "";
            Bare bare = Bare::Waits;
            for (const OperatorKind &kind : kOperatorKinds) {
                if (type == kind.type) {
                    family = kind.family;
                    bare = kind.bare;
                }
            }
            uint32_t capabilities = OperatorCapabilities(TfToken(type));
            if (*family && bare != Bare::Breaks) {
                capabilities |= OVRIG_OPERATOR_OFFERED;
            }
            types.push_back({type, OperatorName(type), family,
                             bare == Bare::Waits, capabilities});
        }
        std::stable_sort(
            types.begin(), types.end(), [](const auto &a, const auto &b) {
                return std::tie(a.family, a.name) < std::tie(b.family, b.name);
            });
    }
    *out_count = uint32_t(types.size());
    for (size_t i = 0; i < std::min<size_t>(types.size(), capacity); ++i) {
        out_types[i].type_name = View(types[i].type);
        out_types[i].name = View(types[i].name);
        out_types[i].family = View(types[i].family);
        out_types[i].needs_wiring = types[i].needsWiring;
        out_types[i].capabilities = types[i].capabilities;
    }
    return OVRIG_OK;
}
OVRIG_GUARD

namespace {

// Commits the strokes of a run: one change of the stage, a step for each.
ovrig_status_t
CommitRun(ovrig_scene &scene, const ovrig_edit &edit)
{
    scene.sculpted = true;
    scene.sculptResult = ovrig_sculpt_result_t{};
    scene.sculptReason.clear();
    scene.sculptUnreached.clear();
    std::vector<Change> changes;
    ovrig_status_t status = OVRIG_OK;
    TfErrorMark mark;
    try {
        status = ApplyRun(scene, edit.ops, edit.undone, &changes);
    } catch (const std::exception &refusal) {
        status = RefusedByLive(edit.ops.front().path, Said(&mark, refusal));
    }
    if (status != OVRIG_OK) {
        const std::string message = tLastError;
        scene.sculptResult = ovrig_sculpt_result_t{};
        scene.sculptUnreached.clear();
        scene.sculptReason = message;
        return Fail(status, message);
    }
    scene.redo.clear();
    const size_t done = changes.size() - edit.undone;
    const auto step = [&](size_t n) {
        Step one;
        one.label = edit.run[n];
        one.changes.push_back(std::move(changes[n]));
        return one;
    };
    for (size_t n = 0; n < done; ++n) {
        scene.undo.push_back(step(n));
    }
    // The first of them is the next to put back.
    for (size_t n = changes.size(); n > done; --n) {
        scene.redo.push_back(step(n - 1));
    }
    return OVRIG_OK;
}

} // namespace

ovrig_status_t
ovrig_edit_commit(ovrig_edit_t *edit)
try {
    std::unique_ptr<ovrig_edit> owned(edit);
    if (!owned) {
        return Fail(OVRIG_INVALID_ARGUMENT, "ovrig_edit_commit: null");
    }
    ovrig_scene &scene = *owned->scene;
    // Waits for a shape that is being prepared.
    FinishCompile(scene);
    // A stroke on a shape needs the rig that others have dropped.
    const auto shape =
        std::find_if(owned->ops.begin(), owned->ops.end(), [](const PendingOp &op) {
            return op.kind == PendingOp::Sculpt && op.pose != 0;
        });
    const bool shapes = shape != owned->ops.end();
    if (shapes && *scene.copies) {
        const auto pose = scene.strokePoses.find(shape->pose);
        if (pose != scene.strokePoses.end()) {
            const std::shared_ptr<ovrig::RigSession> session =
                SessionOf(scene, pose->second.rig);
            CopyRig(scene, session, 0);
        }
    }
    std::optional<ovrig::LayerLock> lock;
    if (shapes) {
        lock.emplace();
    } else {
        lock.emplace(ovrig::LayerLock::Now{});
    }
    ovrig::CloseShapes();
    ovrig::ClaimLive(scene.live);
    scene.runRefused = -1;
    if (!owned->run.empty()) {
        return CommitRun(scene, *owned);
    }
    Step step;
    step.label = owned->label;
    for (const PendingOp &op : owned->ops) {
        Change change;
        ovrig_status_t status = OVRIG_OK;
        if (op.kind == PendingOp::Sculpt) {
            scene.sculpted = true;
            scene.sculptResult = ovrig_sculpt_result_t{};
            scene.sculptReason.clear();
            scene.sculptUnreached.clear();
        }
        if (op.kind == PendingOp::Shape) {
            scene.shaped = true;
            scene.shapeResult = ovrig_shape_result_t{};
            scene.shapeEdited.clear();
            scene.shapeReason.clear();
        }
        if (op.kind == PendingOp::Skin) {
            scene.skinned = true;
            scene.skinReport = {};
            scene.skinReason.clear();
        }
        bool thrown = false;
        TfErrorMark mark;
        try {
            status = Apply(scene, op, &change);
        } catch (const std::exception &refusal) {
            // A session's layer refuses what its wire cannot carry by
            // throwing through the Sdf call, before it changes.
            thrown = true;
            status = RefusedByLive(op.path, Said(&mark, refusal));
        }
        if (status != OVRIG_OK) {
            // Leave the layer as it was: undo what this edit already did.
            const std::string message = tLastError;
            if (op.kind == PendingOp::Sculpt) {
                scene.sculptResult = ovrig_sculpt_result_t{};
                scene.sculptUnreached.clear();
                scene.sculptReason = message;
            }
            if (op.kind == PendingOp::Shape) {
                scene.shapeResult = ovrig_shape_result_t{};
                scene.shapeReason = message;
                TellShapeItems(scene, op);
            }
            if (op.kind == PendingOp::Skin) {
                scene.skinReason = message;
                TellSkinItems(scene, op);
            }
            try {
                if (change.prim || (thrown && change.Began())) {
                    change.Undo();
                }
                for (auto it = step.changes.rbegin(); it != step.changes.rend();
                     ++it) {
                    it->Undo();
                }
            } catch (const std::exception &) {
            }
            return Fail(status, message);
        }
        if (op.kind == PendingOp::Shape) {
            TellShapeItems(scene, op);
        }
        if (op.kind == PendingOp::Skin) {
            TellSkinItems(scene, op);
        }
        change.Remember();
        step.compiles = step.compiles || change.compiles;
        if (!change.unproven.IsEmpty()) {
            step.unproven.emplace(change.unproven, std::move(change.leftOut));
        }
        step.changes.push_back(std::move(change));
    }
    if (!step.changes.empty()) {
        scene.undo.push_back(std::move(step));
        scene.redo.clear();
    }
    return OVRIG_OK;
}
OVRIG_GUARD

void
ovrig_edit_cancel(ovrig_edit_t *edit)
try {
    std::unique_ptr<ovrig_edit> owned(edit);
}
OVRIG_GUARD_VOID

ovrig_status_t
ovrig_scene_arcs(ovrig_scene_t *scene, ovrig_path_id_t prim,
                 ovrig_arc_t *out_arcs, uint32_t capacity, uint32_t *out_count)
try {
    if (!scene || !out_count || (capacity && !out_arcs)) {
        return Fail(OVRIG_INVALID_ARGUMENT, "ovrig_scene_arcs: null");
    }
    SdfPath path;
    if (const ovrig_status_t status =
            NeedPath(scene, prim, &path, "ovrig_scene_arcs");
        status != OVRIG_OK) {
        return status;
    }
    const UsdPrim usdPrim =
        path.IsPrimPath() ? scene->stage->GetPrimAtPath(path) : UsdPrim();
    if (!usdPrim) {
        return Fail(OVRIG_NOT_FOUND,
                    "ovrig_scene_arcs: no prim at " + path.GetString());
    }
    ReadArcs(*scene, usdPrim);
    const auto &arcs = scene->arcs;
    *out_count = uint32_t(arcs.size());
    for (size_t i = 0; i < std::min<size_t>(arcs.size(), capacity); ++i) {
        out_arcs[i] = arcs[i].raw;
    }
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_scene_arc_targets(ovrig_scene_t *scene, ovrig_str_t asset,
                        bool class_only, ovrig_str_t *out_paths,
                        uint32_t capacity, uint32_t *out_count)
try {
    if (!scene || !out_count || (capacity && !out_paths)) {
        return Fail(OVRIG_INVALID_ARGUMENT, "ovrig_scene_arc_targets: null");
    }
    *out_count = 0;
    const ovrig_status_t status =
        ReadArcTargets(*scene, TfStringTrim(Text(asset)), class_only);
    if (status != OVRIG_OK) {
        return status;
    }
    const auto &paths = scene->arcTargets;
    *out_count = uint32_t(paths.size());
    for (size_t i = 0; i < std::min<size_t>(paths.size(), capacity); ++i) {
        out_paths[i] = View(paths[i]);
    }
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_edit_add_arc(ovrig_edit_t *edit, ovrig_path_id_t prim,
                   const ovrig_new_arc_t *arc)
try {
    const std::string call = "ovrig_edit_add_arc: ";
    PendingOp op;
    if (!edit || !arc || !edit->scene->Path(prim, &op.path) ||
        !op.path.IsPrimPath()) {
        return Fail(OVRIG_INVALID_ARGUMENT, call + "not a prim");
    }
    op.kind = PendingOp::AddArc;
    op.arcKind = arc->kind;
    op.append = arc->append;
    op.asset = TfStringTrim(Text(arc->asset));
    const std::string target = TfStringTrim(Text(arc->target));
    switch (arc->kind) {
    case OVRIG_ARC_VARIANT_SET: {
        if (!SdfPath::IsValidIdentifier(target)) {
            return Fail(OVRIG_INVALID_ARGUMENT,
                        call + "a variant set needs a name, like lod");
        }
        if (!arc->variants || arc->variant_count == 0) {
            return Fail(OVRIG_INVALID_ARGUMENT,
                        call + "a variant set needs at least one variant");
        }
        for (uint32_t i = 0; i < arc->variant_count; ++i) {
            const std::string variant = TfStringTrim(Text(arc->variants[i]));
            if (!SdfSchema::IsValidVariantIdentifier(variant)) {
                return Fail(OVRIG_INVALID_ARGUMENT,
                            call + "'" + variant + "' is not a variant name");
            }
            if (std::find(op.variants.begin(), op.variants.end(), variant) !=
                op.variants.end()) {
                return Fail(OVRIG_INVALID_ARGUMENT,
                            call + "the variant " + variant + " is twice");
            }
            op.variants.push_back(variant);
        }
        const UsdPrim usdPrim = edit->scene->stage->GetPrimAtPath(op.path);
        if (usdPrim && usdPrim.GetVariantSets().HasVariantSet(target)) {
            return Fail(OVRIG_INVALID_ARGUMENT,
                        call + op.path.GetString() +
                            " already has a variant set named " + target);
        }
        op.text = target;
        break;
    }
    case OVRIG_ARC_REFERENCE:
    case OVRIG_ARC_PAYLOAD:
    case OVRIG_ARC_INHERIT:
    case OVRIG_ARC_SPECIALIZE: {
        const bool targeted =
            arc->kind == OVRIG_ARC_REFERENCE || arc->kind == OVRIG_ARC_PAYLOAD;
        const bool internal = !targeted || op.asset.empty();
        if (target.empty()) {
            if (internal) {
                return Fail(OVRIG_INVALID_ARGUMENT,
                            call + (targeted ? "an internal arc needs a "
                                               "target prim, or an asset"
                                             : "an inherit or specialize "
                                               "needs a prim to compose"));
            }
        } else {
            if (!SdfPath::IsValidPathString(target)) {
                return Fail(OVRIG_INVALID_ARGUMENT,
                            call + target + " is not a prim path");
            }
            SdfPath path(target);
            if (!path.IsAbsolutePath()) {
                if (!internal) {
                    return Fail(OVRIG_INVALID_ARGUMENT,
                                call + "a prim inside an asset is named from "
                                       "its root, like /Asset");
                }
                path = path.MakeAbsolutePath(op.path);
            }
            if (!path.IsPrimPath() || path == SdfPath::AbsoluteRootPath()) {
                return Fail(OVRIG_INVALID_ARGUMENT,
                            call + target + " is not a prim path");
            }
            if (internal) {
                // Pcp drops all three as cycles, so refuse them rather
                // than author an arc that composes nothing.
                if (path == op.path) {
                    return Fail(OVRIG_INVALID_ARGUMENT,
                                call + "a prim cannot target itself");
                }
                if (op.path.HasPrefix(path)) {
                    return Fail(OVRIG_INVALID_ARGUMENT,
                                call + path.GetString() +
                                    " is an ancestor of " +
                                    op.path.GetString() +
                                    ", which is a composition cycle");
                }
                if (path.HasPrefix(op.path)) {
                    return Fail(OVRIG_INVALID_ARGUMENT,
                                call + path.GetString() + " is inside " +
                                    op.path.GetString() +
                                    ", which is a composition cycle");
                }
            }
            op.arcTarget = path;
        }
        if (targeted) {
            if (!std::isfinite(arc->offset) || !std::isfinite(arc->scale) ||
                arc->scale == 0.0) {
                return Fail(OVRIG_INVALID_ARGUMENT,
                            call + "the time offset and scale must be "
                                   "numbers, and the scale not 0");
            }
            op.offset = SdfLayerOffset(arc->offset, arc->scale);
        } else {
            op.asset.clear();
        }
        break;
    }
    default:
        return Fail(OVRIG_INVALID_ARGUMENT, call + "unknown arc kind");
    }
    edit->ops.push_back(std::move(op));
    return OVRIG_OK;
}
OVRIG_GUARD

namespace {

ovrig_status_t
RecordArcItem(ovrig_edit_t *edit, uint32_t layer_index, ovrig_path_id_t prim,
              ovrig_arc_kind_t kind, ovrig_arc_arm_t arm, uint32_t index,
              bool remove, bool stronger)
{
    const std::string call =
        remove ? "ovrig_edit_remove_arc: " : "ovrig_edit_move_arc: ";
    PendingOp op;
    if (!edit || !edit->scene->Path(prim, &op.path) || !op.path.IsPrimPath()) {
        return Fail(OVRIG_INVALID_ARGUMENT, call + "not a prim");
    }
    if (int(kind) < int(OVRIG_ARC_REFERENCE) ||
        int(kind) > int(OVRIG_ARC_VARIANT_SET) ||
        int(arm) < int(OVRIG_ARC_EXPLICIT) ||
        int(arm) > int(OVRIG_ARC_DELETE)) {
        return Fail(OVRIG_INVALID_ARGUMENT, call + "unknown arc");
    }
    ovrig_scene &scene = *edit->scene;
    scene.RefreshLayers();
    const auto *entry = scene.LayerAt(layer_index);
    if (!entry) {
        return Fail(OVRIG_NOT_FOUND, call + "no layer");
    }
    if (entry->info.muted || entry->info.hidden || entry->info.missing) {
        return Fail(OVRIG_INVALID_ARGUMENT,
                    call + entry->name + " is muted or missing");
    }
    op.kind = remove ? PendingOp::RemoveArc : PendingOp::MoveArc;
    op.layer = entry->layer;
    op.arcKind = kind;
    op.arm = arm;
    op.index = index;
    op.stronger = stronger;
    edit->ops.push_back(std::move(op));
    return OVRIG_OK;
}

} // namespace

ovrig_status_t
ovrig_edit_remove_arc(ovrig_edit_t *edit, uint32_t layer_index,
                      ovrig_path_id_t prim, ovrig_arc_kind_t kind,
                      ovrig_arc_arm_t arm, uint32_t index)
try {
    return RecordArcItem(edit, layer_index, prim, kind, arm, index, true,
                         false);
}
OVRIG_GUARD

ovrig_status_t
ovrig_edit_move_arc(ovrig_edit_t *edit, uint32_t layer_index,
                    ovrig_path_id_t prim, ovrig_arc_kind_t kind,
                    ovrig_arc_arm_t arm, uint32_t index, bool stronger)
try {
    return RecordArcItem(edit, layer_index, prim, kind, arm, index, false,
                         stronger);
}
OVRIG_GUARD

namespace {

// Moves the last step of `from` to `to`, its changes undone or redone. Where a
// layer does not take one of them, none of them is left made, the step stays
// where it was, and the refusal says what it was.
ovrig_status_t
TakeStep(ovrig_scene &scene, std::vector<Step> *from, std::vector<Step> *to,
         bool redo)
{
    FinishCompile(scene);
    const ovrig::LayerLock lock(ovrig::LayerLock::Now{});
    ovrig::ClaimLive(scene.live);
    if (from->empty()) {
        // It went with what the rig did not evaluate with.
        return Fail(OVRIG_NOT_FOUND, "the last step is gone");
    }
    Step &step = from->back();
    const size_t count = step.changes.size();
    const auto change = [&](size_t n) -> const Change & {
        return step.changes[redo ? n : count - 1 - n];
    };
    size_t at = 0;
    const auto goBack = [&]() {
        TfErrorMark quiet;
        // The one that was refused too: it may have been made in part.
        for (size_t n = at + 1; n-- > 0;) {
            try {
                redo ? change(n).Undo() : change(n).Redo();
            } catch (const std::exception &) {
            }
        }
        quiet.Clear();
    };
    TfErrorMark mark;
    try {
        for (; at < count; ++at) {
            if (redo ? change(at).Redo() : change(at).Undo()) {
                continue;
            }
            const std::string what = change(at).Path().GetString();
            mark.Clear();
            goBack();
            return Fail(OVRIG_ERROR, "a layer does not take " + what +
                                         ", so \"" + step.label +
                                         "\" was left as it was");
        }
    } catch (const std::exception &refusal) {
        const std::string said = Said(&mark, refusal);
        goBack();
        return RefusedByLive(SdfPath(), said);
    }
    scene.compileDue =
        scene.compileDue || (scene.evaluatesLater && step.compiles);
    to->push_back(std::move(step));
    from->pop_back();
    return OVRIG_OK;
}

} // namespace

ovrig_status_t
ovrig_scene_undo(ovrig_scene_t *scene)
try {
    if (!scene) {
        return Fail(OVRIG_INVALID_ARGUMENT, "ovrig_scene_undo: null");
    }
    if (scene->undo.empty()) {
        return Fail(OVRIG_NOT_FOUND, "ovrig_scene_undo: nothing to undo");
    }
    return TakeStep(*scene, &scene->undo, &scene->redo, false);
}
OVRIG_GUARD

ovrig_status_t
ovrig_scene_redo(ovrig_scene_t *scene)
try {
    if (!scene) {
        return Fail(OVRIG_INVALID_ARGUMENT, "ovrig_scene_redo: null");
    }
    if (scene->redo.empty()) {
        return Fail(OVRIG_NOT_FOUND, "ovrig_scene_redo: nothing to redo");
    }
    return TakeStep(*scene, &scene->redo, &scene->undo, true);
}
OVRIG_GUARD

bool
ovrig_scene_live_supported(void)
try {
    return ovrig::LiveSupported();
}
OVRIG_GUARD

ovrig_status_t
ovrig_scene_join_live(ovrig_scene_t *scene, const ovrig_live_join_t *join)
try {
    if (!scene || !join) {
        return Fail(OVRIG_INVALID_ARGUMENT, "ovrig_scene_join_live: null");
    }
    if (scene->live) {
        return Fail(OVRIG_ERROR, "The stage is in a live session already");
    }
    ovrig::LiveJoin wanted;
    wanted.layerUri = Text(join->layer_uri);
    wanted.create = join->create;
    wanted.standIn = join->stand_in;
    wanted.withoutCurves = join->stand_in_without_curves;
    wanted.timeoutMs = join->timeout_ms;
    FinishCompile(*scene);
    const ovrig::LayerLock lock(ovrig::LayerLock::Now{});
    std::string error;
    const ovrig_status_t status =
        ovrig::JoinLive(scene->stage, wanted, &scene->live, &error);
    scene->RefreshLayers();
    scene->Push(OVRIG_CHANGE_LAYERS, SdfPath::AbsoluteRootPath());
    if (status != OVRIG_OK) {
        return Fail(status, error);
    }
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_scene_leave_live(ovrig_scene_t *scene)
try {
    if (!scene) {
        return Fail(OVRIG_INVALID_ARGUMENT, "ovrig_scene_leave_live: null");
    }
    if (!scene->live) {
        return OVRIG_OK;
    }
    // The steps hold the live layer's opinions and nothing else's since the
    // join; without the layer they would restore into nothing.
    scene->undo.clear();
    scene->redo.clear();
    FinishCompile(*scene);
    const ovrig::LayerLock lock(ovrig::LayerLock::Now{});
    ovrig::LiveLink *link = scene->live;
    scene->live = nullptr;
    ovrig::LeaveLive(scene->stage, link);
    scene->RefreshLayers();
    scene->Push(OVRIG_CHANGE_LAYERS, SdfPath::AbsoluteRootPath());
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_scene_pump_live(ovrig_scene_t *scene, uint32_t *out_jobs_run)
try {
    if (!scene) {
        return Fail(OVRIG_INVALID_ARGUMENT, "ovrig_scene_pump_live: null");
    }
    // Not while a shape is being prepared: the next frame has it.
    const ovrig::LayerLock lock(std::try_to_lock);
    const uint32_t ran = lock ? ovrig::PumpLive(scene->live) : 0;
    if (out_jobs_run) {
        *out_jobs_run = ran;
    }
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_scene_live_info(ovrig_scene_t *scene, ovrig_live_info_t *out_info)
try {
    if (!scene || !out_info) {
        return Fail(OVRIG_INVALID_ARGUMENT, "ovrig_scene_live_info: null");
    }
    *out_info = ovrig_live_info_t{};
    const SdfLayerHandle layer = ovrig::LiveLayer(scene->live);
    scene->liveIdentifier = layer ? layer->GetIdentifier() : std::string();
    out_info->joined = scene->live != nullptr;
    out_info->stand_in = ovrig::LiveIsStandIn(scene->live);
    out_info->carries_curves = ovrig::LiveCarriesCurves(scene->live);
    out_info->identifier = View(scene->liveIdentifier);
    out_info->pending_jobs = ovrig::PendingLive(scene->live);
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_scene_live_inject(ovrig_scene_t *scene, ovrig_str_t usda)
try {
    if (!scene) {
        return Fail(OVRIG_INVALID_ARGUMENT, "ovrig_scene_live_inject: null");
    }
    FinishCompile(*scene);
    const ovrig::LayerLock lock(ovrig::LayerLock::Now{});
    std::string error;
    const ovrig_status_t status =
        ovrig::InjectLive(scene->live, Text(usda), &error);
    if (status != OVRIG_OK) {
        return Fail(status, "ovrig_scene_live_inject: " + error);
    }
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_scene_poll_changes(ovrig_scene_t *scene, ovrig_change_t *out_changes,
                         uint32_t capacity, uint32_t *out_count)
try {
    if (!scene || !out_count || (capacity && !out_changes)) {
        return Fail(OVRIG_INVALID_ARGUMENT, "ovrig_scene_poll_changes: null");
    }
    uint32_t n = 0;
    while (n < capacity && !scene->changes.empty()) {
        out_changes[n++] = scene->changes.front();
        scene->changes.pop_front();
    }
    *out_count = n;
    return OVRIG_OK;
}
OVRIG_GUARD

} // extern "C"

namespace {

std::string
OpinionLayerName(const ovrig_scene &scene, const SdfLayerHandle &layer)
{
    if (!layer) {
        return std::string();
    }
    if (layer == SdfLayerHandle(scene.stage->GetSessionLayer())) {
        return "session";
    }
    const std::string name = TfGetBaseName(layer->GetIdentifier());
    return name.empty() ? layer->GetIdentifier() : name;
}

// The stage's layers as text. A live layer takes edits one opinion at a
// time, as they are sent, so neither it nor the session layer that holds it
// is edited as text while joined.
void
ReadTextLayers(ovrig_scene *scene)
{
    scene->textLayers = ovrig::TextLayers(scene->stage);
    if (!scene->live) {
        return;
    }
    const SdfLayerHandle live = ovrig::LiveLayer(scene->live);
    const SdfLayerHandle session = scene->stage->GetSessionLayer();
    for (ovrig::TextLayer &layer : scene->textLayers) {
        if (layer.layer == live) {
            layer.writable = false;
            layer.name = "live session";
        } else if (layer.layer == session) {
            layer.writable = false;
        }
    }
}

const ovrig::TextLayer *
FindTextLayer(ovrig_scene *scene, const std::string &identifier)
{
    ReadTextLayers(scene);
    for (const ovrig::TextLayer &layer : scene->textLayers) {
        if (layer.identifier == identifier) {
            return &layer;
        }
    }
    return nullptr;
}

std::vector<TfToken>
ChildNames(const SdfLayerHandle &layer, const SdfPath &parent)
{
    const VtValue value =
        layer->GetField(parent, SdfChildrenKeys->PrimChildren);
    return value.IsHolding<std::vector<TfToken>>()
               ? value.UncheckedGet<std::vector<TfToken>>()
               : std::vector<TfToken>();
}

} // namespace

extern "C" {

ovrig_status_t
ovrig_scene_opinion_stacks(ovrig_scene_t *scene, ovrig_path_id_t prim,
                           ovrig_stack_opinion_t *out_opinions,
                           uint32_t capacity, uint32_t *out_count)
try {
    if (!scene || !out_count || (capacity && !out_opinions)) {
        return Fail(OVRIG_INVALID_ARGUMENT, "ovrig_scene_opinion_stacks: null");
    }
    SdfPath path;
    if (const ovrig_status_t status =
            NeedPath(scene, prim, &path, "ovrig_scene_opinion_stacks");
        status != OVRIG_OK) {
        return status;
    }
    const UsdPrim usdPrim =
        path.IsPrimPath() ? scene->stage->GetPrimAtPath(path) : UsdPrim();
    if (!usdPrim) {
        return Fail(OVRIG_NOT_FOUND, "ovrig_scene_opinion_stacks: no prim at " +
                                         path.GetString());
    }
    scene->RefreshLayers();
    const std::vector<ovrig::StackOpinion> found = ovrig::ReadOpinionStacks(
        usdPrim, [](const VtValue &value, bool *additive) {
            const OpinionValue described = Describe(value);
            *additive = described.additive;
            return OneLine(described.text);
        });
    const SdfLayerHandle target = scene->stage->GetEditTarget().GetLayer();
    auto &stacks = scene->stacks;
    stacks.clear();
    stacks.reserve(found.size());
    for (const ovrig::StackOpinion &opinion : found) {
        ovrig_scene::StackRecord &record = stacks.emplace_back();
        record.key = opinion.key;
        record.layerName = OpinionLayerName(*scene, opinion.layer);
        record.layerIdentifier =
            opinion.layer ? opinion.layer->GetIdentifier() : std::string();
        record.spec =
            opinion.spec.IsEmpty() ? std::string() : opinion.spec.GetString();
        record.at = opinion.introducedAt.IsEmpty()
                        ? std::string()
                        : opinion.introducedAt.GetString();
        record.in = opinion.introducedIn;
        record.value = opinion.value;
        record.reason = opinion.reason;
        record.raw.kind = ovrig_opinion_kind_t(opinion.kind);
        record.raw.layer =
            opinion.layer ? scene->TreeIndex(opinion.layer) : UINT32_MAX;
        record.raw.arc = ovrig_stack_arc_t(int(opinion.arc));
        record.raw.samples = opinion.samples;
        record.raw.spline = opinion.spline;
        record.raw.blocks = opinion.blocks;
        record.raw.winning = opinion.winning;
        record.raw.additive = opinion.additive;
        record.raw.session = opinion.session;
        record.raw.root_layer = opinion.rootLayer;
        record.raw.edit_target = opinion.layer && opinion.layer == target;
        record.raw.editable =
            record.raw.layer != UINT32_MAX && opinion.layer->PermissionToEdit();
    }
    *out_count = uint32_t(stacks.size());
    for (size_t i = 0; i < stacks.size(); ++i) {
        ovrig_scene::StackRecord &record = stacks[i];
        record.raw.key = View(record.key);
        record.raw.layer_name = View(record.layerName);
        record.raw.layer_identifier = View(record.layerIdentifier);
        record.raw.spec_path = View(record.spec);
        record.raw.introduced_at = View(record.at);
        record.raw.introduced_in = View(record.in);
        record.raw.value = View(record.value);
        record.raw.reason = View(record.reason);
        if (i < capacity) {
            out_opinions[i] = record.raw;
        }
    }
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_scene_text_layers(ovrig_scene_t *scene, ovrig_text_layer_t *out_layers,
                        uint32_t capacity, uint32_t *out_count)
try {
    if (!scene || !out_count || (capacity && !out_layers)) {
        return Fail(OVRIG_INVALID_ARGUMENT, "ovrig_scene_text_layers: null");
    }
    scene->RefreshLayers();
    ReadTextLayers(scene);
    const auto &layers = scene->textLayers;
    *out_count = uint32_t(layers.size());
    for (size_t i = 0; i < std::min<size_t>(layers.size(), capacity); ++i) {
        ovrig_text_layer_t &out = out_layers[i];
        out.identifier = View(layers[i].identifier);
        out.name = View(layers[i].name);
        out.layer = scene->TreeIndex(layers[i].layer);
        out.writable = layers[i].writable;
        out.session = layers[i].session;
        out.anonymous = layers[i].anonymous;
        out.local = layers[i].local;
        out.edit_target = layers[i].editTarget;
        out.dirty = layers[i].dirty;
        const auto revision = scene->layerRevisions.find(layers[i].identifier);
        out.revision =
            revision == scene->layerRevisions.end() ? 0 : revision->second;
    }
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_scene_layer_text(ovrig_scene_t *scene, ovrig_str_t identifier,
                       ovrig_str_t *out_text, uint64_t *out_revision)
try {
    if (!scene || !out_text) {
        return Fail(OVRIG_INVALID_ARGUMENT, "ovrig_scene_layer_text: null");
    }
    const std::string id = Text(identifier);
    const ovrig::TextLayer *layer = FindTextLayer(scene, id);
    if (!layer) {
        return Fail(OVRIG_NOT_FOUND,
                    "ovrig_scene_layer_text: the stage does not use " + id);
    }
    std::string text;
    if (!layer->layer->ExportToString(&text)) {
        return Fail(OVRIG_ERROR,
                    "ovrig_scene_layer_text: could not write " + layer->name);
    }
    scene->layerText = std::move(text);
    scene->layerTextOf = id;
    scene->layerTextScanned = false;
    scene->layerTextSpecs.clear();
    *out_text = View(scene->layerText);
    if (out_revision) {
        *out_revision = scene->layerRevisions[id];
    }
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_scene_flattened_text(ovrig_scene_t *scene, ovrig_str_t *out_text)
try {
    if (!scene || !out_text) {
        return Fail(OVRIG_INVALID_ARGUMENT, "ovrig_scene_flattened_text: null");
    }
    const SdfLayerRefPtr flat = scene->stage->Flatten(false);
    std::string text;
    if (!flat || !flat->ExportToString(&text)) {
        return Fail(OVRIG_ERROR,
                    "ovrig_scene_flattened_text: could not flatten the stage");
    }
    scene->flattenedText = std::move(text);
    *out_text = View(scene->flattenedText);
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_scene_locate_spec(ovrig_scene_t *scene, ovrig_str_t identifier,
                        ovrig_str_t spec_path, uint32_t *out_line,
                        uint32_t *out_column)
try {
    if (!scene || !out_line || !out_column) {
        return Fail(OVRIG_INVALID_ARGUMENT, "ovrig_scene_locate_spec: null");
    }
    const std::string id = Text(identifier);
    if (id != scene->layerTextOf) {
        return Fail(OVRIG_NOT_FOUND,
                    "ovrig_scene_locate_spec: the last text was not of " + id);
    }
    if (!scene->layerTextScanned) {
        scene->layerTextSpecs = ovrig::ScanSpecs(scene->layerText);
        scene->layerTextScanned = true;
    }
    const std::string text = Text(spec_path);
    const auto found = SdfPath::IsValidPathString(text)
                           ? scene->layerTextSpecs.find(SdfPath(text))
                           : scene->layerTextSpecs.end();
    if (found == scene->layerTextSpecs.end()) {
        return Fail(OVRIG_NOT_FOUND,
                    "ovrig_scene_locate_spec: the text has no spec " + text);
    }
    *out_line = found->second.line;
    *out_column = found->second.column;
    return OVRIG_OK;
}
OVRIG_GUARD

ovrig_status_t
ovrig_scene_apply_layer_text(ovrig_scene_t *scene, ovrig_str_t identifier,
                             ovrig_str_t text, ovrig_str_t label,
                             ovrig_text_result_t *out_result)
try {
    if (!scene || !out_result) {
        return Fail(OVRIG_INVALID_ARGUMENT,
                    "ovrig_scene_apply_layer_text: null");
    }
    *out_result = ovrig_text_result_t{};
    const std::string id = Text(identifier);
    const ovrig::TextLayer *entry = FindTextLayer(scene, id);
    if (!entry) {
        return Fail(OVRIG_NOT_FOUND,
                    "ovrig_scene_apply_layer_text: the stage does not use " +
                        id);
    }
    if (!entry->writable) {
        return Fail(OVRIG_ERROR, entry->name + " is read-only");
    }
    FinishCompile(*scene);
    const ovrig::LayerLock lock(ovrig::LayerLock::Now{});
    ovrig::ClaimLive(scene->live);
    const SdfLayerHandle live = entry->layer;
    ovrig::TextError error;
    const SdfLayerRefPtr edited = ovrig::ParseText(Text(text), &error);
    if (!edited) {
        scene->textMessage = error.message;
        out_result->line = error.line;
        out_result->column = error.column;
        out_result->message = View(scene->textMessage);
        return Fail(OVRIG_INVALID_ARGUMENT, error.message);
    }
    const std::vector<ovrig::TextOp> ops = ovrig::DiffLayers(edited, live);
    Step step;
    step.label = Text(label);
    std::set<SdfPath> touched;
    TfErrorMark mark;
    {
        SdfChangeBlock block;
        for (const ovrig::TextOp &op : ops) {
            Change change;
            switch (op.kind) {
            case ovrig::TextOp::Field:
                change.field = FieldOpinion{live, op.path, op.field};
                change.before = change.field.Read();
                change.after = op.value;
                if (!change.field.Write(op.value)) {
                    TF_RUNTIME_ERROR("%s of <%s> could not be written",
                                     op.field.GetText(), op.path.GetText());
                }
                change.Remember();
                touched.insert(op.path);
                break;
            case ovrig::TextOp::Replace:
                change.prim = true;
                change.layer = live;
                change.primPath = op.path;
                change.primBefore = PrimSnapshot::Take(live, op.path);
                change.primAfter = PrimSnapshot::Take(edited, op.path);
                change.primAfter.Restore(live, op.path);
                touched.insert(op.path);
                break;
            case ovrig::TextOp::Order:
                change.order = true;
                change.layer = live;
                change.primPath = op.path;
                change.orderBefore = ChildNames(live, op.path);
                change.orderAfter = op.order;
                ovrig::SetChildOrder(live, op.path, op.order);
                if (change.orderBefore != change.orderAfter) {
                    touched.insert(op.path);
                }
                break;
            }
            step.changes.push_back(std::move(change));
        }
        if (!mark.IsClean()) {
            // Leave the layer as it was.
            for (auto it = step.changes.rbegin(); it != step.changes.rend();
                 ++it) {
                it->Undo();
            }
        }
    }
    if (!mark.IsClean()) {
        std::string why = "the edit could not be applied";
        if (mark.GetBegin() != mark.GetEnd()) {
            why = mark.GetBegin()->GetCommentary();
        }
        mark.Clear();
        return Fail(OVRIG_ERROR, entry->name + ": " + why);
    }
    out_result->changed = uint32_t(touched.size());
    if (!touched.empty()) {
        scene->undo.push_back(std::move(step));
        scene->redo.clear();
        scene->RefreshLayers();
        scene->Push(OVRIG_CHANGE_LAYERS, SdfPath::AbsoluteRootPath());
    }
    return OVRIG_OK;
}
OVRIG_GUARD

} // extern "C"
