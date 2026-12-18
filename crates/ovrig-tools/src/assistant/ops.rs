//! The stage edits beyond values, connections and prims.
//!
//! `edit_stage` reaches every [`Command`] a tool can make, so that what a
//! user does with any tool the assistant, or a panel it built, can do too.
//! The tool's description only names these: an edit that is short of a
//! field is answered with the fields its op takes, which keeps the
//! description small enough for a small model. `tools/check_connected.py`
//! fails when a kind of edit has no op here or in `toolbox`.

use super::json::Json;
use super::toolbox::{prim_at, settable};
use super::Said;
use ovrig_core::Command;
use ovrig_scene::Scene;
use ovrig_types::{
    AnimBlend, AnimLayerEdit, ArcKind, CurveEdit, Extrapolation, Interp, Key, KeySide, NewArc,
    OpinionKind, PathId, SubsetEdit, SubsetElement, Tangent, WeightEdit,
};

/// The ops, and what each takes.
pub const OPS: [(&str, &str); 14] = [
    ("add_operator", "path: the new mover; type; mesh: the mesh it moves; after: the mover it follows, if any"),
    ("clear_opinion", "layer: its name in stage_overview; path: the prim; kind: metadata, attribute, connection or relationship; key: the field or property"),
    ("remove_spec", "layer: its name in stage_overview; path: the prim, whose opinions in that layer go"),
    ("add_arc", "path; kind: reference, payload, inherit, specialize or variant_set; asset; target: a prim path, or the variant set's name; offset; scale; append: true for weaker; variants: the set's variants, the first selected"),
    ("remove_arc", "path; index: the arc's place among the prim's arcs, from 0"),
    ("move_arc", "path; index: the arc's place among the prim's arcs, from 0; stronger: true or false"),
    ("curve", "attribute: its whole path; edit: move, value, insert, delete, tangents, hermite, bezier, break, unify, extrapolate, tangent, pre_value, single, move_pre or replace; times: the frames of the keys; dt and dv for move and move_pre; value for value and pre_value; tangent: auto, spline, linear, flat or step for tangents; side: both, in or out; slope and width for tangent; pre and post for extrapolate: constant, linear, cycle, cycle_offset or oscillate; keys for replace: [[frame, value], ...]"),
    ("create_attribute", "path: the prim; name; type: such as double or float2"),
    ("anim_layer", "path: the rig for add, else the layer; edit: add, remove, raise, lower, activate, blend, rename, color, duplicate or merge_down; value: the name, replace or combine, or #rrggbb"),
    ("weight", "path: the mover; node: the weight object, if any; edit: add, wrap, unwrap, remove, mode, strength, invert, falloff or values; value: painted, sphere or plane for add, the mode, or the number; values: the two ends of a falloff, or a weight for every point"),
    ("skin_weights", "path: the skin mover; influence: its number; points: [[point, weight], ...]; normalise: true or false"),
    ("subset", "mesh; name; edit: create, indices, rename, delete, family or family_type; element: face, point or edge for create; values: the indices; value: the new name, the family or its type"),
    ("time_range", "start; end"),
    ("move_child", "path; beside: the sibling it goes next to, or none for the end; after: true or false"),
];

/// What the fields of an op are, for an answer that says what is missing.
pub fn fields(op: &str) -> Option<&'static str> {
    OPS.iter().find(|(name, _)| *name == op).map(|(_, f)| *f)
}

struct Given<'a>(&'a Json);

impl Given<'_> {
    fn word(&self, key: &str) -> Said<&str> {
        self.maybe(key).ok_or_else(|| format!("{key} is missing."))
    }

    fn maybe(&self, key: &str) -> Option<&str> {
        self.0.get(key).str().filter(|w| !w.trim().is_empty())
    }

    fn number(&self, key: &str) -> Said<f64> {
        self.maybe_number(key)
            .ok_or_else(|| format!("{key} is missing: a number."))
    }

    fn maybe_number(&self, key: &str) -> Option<f64> {
        number(self.0.get(key))
    }

    fn whole(&self, key: &str) -> Said<usize> {
        let value = self.number(key)?;
        if value < 0.0 || value.fract() != 0.0 || value > 1e9 {
            return Err(format!("{key} is a whole number from 0."));
        }
        Ok(value as usize)
    }

    fn flag(&self, key: &str) -> bool {
        let given = self.0.get(key);
        given.bool().unwrap_or(given.str() == Some("true"))
    }

    fn numbers(&self, key: &str) -> Said<Vec<f64>> {
        let listed: Option<Vec<f64>> = self.0.get(key).items().iter().map(number).collect();
        listed
            .filter(|l| !l.is_empty())
            .or_else(|| self.maybe_number(key).map(|one| vec![one]))
            .ok_or_else(|| format!("{key} is missing: a list of numbers."))
    }

    fn pairs(&self, key: &str) -> Said<Vec<(f64, f64)>> {
        let pair = |p: &Json| match p.items() {
            [a, b] => Some((number(a)?, number(b)?)),
            _ => None,
        };
        let listed: Option<Vec<_>> = self.0.get(key).items().iter().map(pair).collect();
        listed
            .filter(|l| !l.is_empty())
            .ok_or_else(|| format!("{key} is missing: a list of pairs of numbers."))
    }
}

fn number(value: &Json) -> Option<f64> {
    let given = value.num().or_else(|| value.str()?.trim().parse().ok());
    given.filter(|n: &f64| n.is_finite())
}

fn layer(scene: &mut dyn Scene, name: &str) -> Said<u32> {
    let layers = scene.layer_tree();
    let found = layers
        .iter()
        .position(|l| l.name == name || l.identifier == name);
    let names: Vec<&str> = layers.iter().map(|l| l.name.as_str()).collect();
    found
        .map(|i| i as u32)
        .ok_or_else(|| format!("There is no layer {name}. There are: {}", names.join(", ")))
}

fn extrapolation(word: Option<&str>) -> Said<Option<Extrapolation>> {
    Ok(Some(match word {
        None => return Ok(None),
        Some("constant") => Extrapolation::Constant,
        Some("linear") => Extrapolation::Linear,
        Some("cycle") => Extrapolation::Cycle,
        Some("cycle_offset") => Extrapolation::CycleOffset,
        Some("oscillate") => Extrapolation::Oscillate,
        Some(other) => return Err(format!("There is no extrapolation {other:?}.")),
    }))
}

fn side(given: &Given<'_>) -> Said<KeySide> {
    Ok(match given.maybe("side").unwrap_or("both") {
        "both" => KeySide::Both,
        "in" => KeySide::In,
        "out" => KeySide::Out,
        other => return Err(format!("There is no side {other:?}.")),
    })
}

fn curve(given: &Given<'_>) -> Said<CurveEdit> {
    let times = || given.numbers("times");
    let by = |key: &str| given.maybe_number(key).unwrap_or(0.0);
    Ok(match given.word("edit")? {
        "move" => CurveEdit::MoveKeys {
            times: times()?,
            dt: by("dt"),
            dv: by("dv"),
            snap: true,
        },
        "move_pre" => CurveEdit::MovePre {
            times: times()?,
            dt: by("dt"),
            dv: by("dv"),
            snap: true,
        },
        "value" => CurveEdit::SetValue {
            times: times()?,
            value: given.number("value")?,
        },
        "pre_value" => CurveEdit::SetPreValue {
            times: times()?,
            value: given.number("value")?,
        },
        "insert" => CurveEdit::InsertKey { time: times()?[0] },
        "delete" => CurveEdit::DeleteKeys { times: times()? },
        "tangents" => CurveEdit::Tangents {
            times: times()?,
            tangent: match given.word("tangent")? {
                "auto" => Tangent::Auto,
                "spline" => Tangent::Spline,
                "linear" => Tangent::Linear,
                "flat" => Tangent::Flat,
                "step" => Tangent::Step,
                other => return Err(format!("There is no tangent {other:?}.")),
            },
            side: side(given)?,
        },
        "tangent" => CurveEdit::SetTangent {
            times: times()?,
            side: match side(given)? {
                KeySide::Both => return Err("side is in or out.".into()),
                one => one,
            },
            slope: given.number("slope")?,
            width: given.maybe_number("width"),
        },
        "hermite" => CurveEdit::CurveType { hermite: true },
        "bezier" => CurveEdit::CurveType { hermite: false },
        "break" => CurveEdit::Break { times: times()? },
        "unify" => CurveEdit::Unify { times: times()? },
        "single" => CurveEdit::Single { times: times()? },
        "extrapolate" => {
            let pre = extrapolation(given.maybe("pre"))?;
            let post = extrapolation(given.maybe("post"))?;
            if pre.is_none() && post.is_none() {
                return Err("pre or post is missing.".into());
            }
            CurveEdit::Extrapolate { pre, post }
        }
        "replace" => {
            let mut keys = given.pairs("keys")?;
            keys.sort_by(|a, b| a.0.total_cmp(&b.0));
            CurveEdit::Replace {
                keys: keys
                    .into_iter()
                    .map(|(time, value)| Key {
                        time,
                        value,
                        pre_value: value,
                        pre_slope: 0.0,
                        post_slope: 0.0,
                        pre_width: 1.0,
                        post_width: 1.0,
                        next_interp: Interp::Curve,
                        dual: false,
                        pre_auto: true,
                        post_auto: true,
                        broken: false,
                    })
                    .collect(),
                pre: extrapolation(given.maybe("pre"))?,
                post: extrapolation(given.maybe("post"))?,
            }
        }
        other => return Err(format!("There is no curve edit {other:?}.")),
    })
}

fn anim_layer(given: &Given<'_>) -> Said<AnimLayerEdit> {
    let name = || given.word("value").map(str::to_string);
    Ok(match given.word("edit")? {
        "add" => AnimLayerEdit::Add {
            name: given.maybe("value").unwrap_or_default().to_string(),
        },
        "remove" => AnimLayerEdit::Remove,
        "raise" => AnimLayerEdit::Raise,
        "lower" => AnimLayerEdit::Lower,
        "activate" => AnimLayerEdit::Activate,
        "blend" => AnimLayerEdit::Blend(match given.word("value")? {
            "replace" => AnimBlend::Replace,
            "combine" => AnimBlend::Combine,
            other => return Err(format!("There is no blend {other:?}.")),
        }),
        "rename" => AnimLayerEdit::Rename { name: name()? },
        "color" => AnimLayerEdit::Color(name()?),
        "duplicate" => AnimLayerEdit::Duplicate,
        "merge_down" => AnimLayerEdit::MergeDown,
        other => return Err(format!("There is no layer edit {other:?}.")),
    })
}

fn weight(given: &Given<'_>) -> Said<WeightEdit> {
    Ok(match given.word("edit")? {
        "add" => WeightEdit::Add(given.word("value")?.to_string()),
        "wrap" => WeightEdit::Wrap,
        "unwrap" => WeightEdit::Unwrap,
        "remove" => WeightEdit::Remove,
        "mode" => WeightEdit::Mode(given.word("value")?.to_string()),
        "strength" => WeightEdit::Strength(given.number("value")?),
        "invert" => WeightEdit::Invert(given.number("value")?),
        "falloff" => match given.numbers("values")?.as_slice() {
            [on, off] => WeightEdit::Falloff(*on, *off),
            _ => return Err("values is the two ends of the falloff.".into()),
        },
        "values" if !given.0.get("points").is_null() => WeightEdit::Sparse {
            points: points(given)?,
            rest: given.maybe_number("value").unwrap_or(0.0) as f32,
        },
        "values" => {
            let values = given.numbers("values")?;
            WeightEdit::Values(values.into_iter().map(|v| v as f32).collect())
        }
        other => return Err(format!("There is no weight edit {other:?}.")),
    })
}

fn points(given: &Given<'_>) -> Said<Vec<(u32, f32)>> {
    let pairs = given.pairs("points")?;
    if pairs.iter().any(|(p, _)| *p < 0.0 || p.fract() != 0.0) {
        return Err("points is a list of [point, weight], each point a whole number.".into());
    }
    Ok(pairs
        .into_iter()
        .map(|(p, w)| (p as u32, w as f32))
        .collect())
}

fn subset(given: &Given<'_>) -> Said<SubsetEdit> {
    let indices = || -> Said<Vec<i32>> {
        let values = given.numbers("values")?;
        Ok(values.into_iter().map(|v| v as i32).collect())
    };
    let value = || given.word("value").map(str::to_string);
    Ok(match given.word("edit")? {
        "create" => SubsetEdit::Create {
            element: match given.maybe("element").unwrap_or("face") {
                "face" => SubsetElement::Face,
                "point" => SubsetElement::Point,
                "edge" => SubsetElement::Edge,
                other => return Err(format!("There is no element {other:?}.")),
            },
            indices: match given.0.get("values").is_null() {
                true => Vec::new(),
                false => indices()?,
            },
        },
        "indices" => SubsetEdit::Indices(indices()?),
        "rename" => SubsetEdit::Rename(value()?),
        "delete" => SubsetEdit::Delete,
        "family" => SubsetEdit::Family(given.maybe("value").unwrap_or_default().to_string()),
        "family_type" => SubsetEdit::FamilyType(value()?),
        other => return Err(format!("There is no subset edit {other:?}.")),
    })
}

/// The command an edit of one of [`OPS`] asks for.
pub fn read(scene: &mut dyn Scene, op: &str, edit: &Json) -> Said<Command> {
    let Some(takes) = fields(op) else {
        let names: Vec<&str> = OPS.iter().map(|(name, _)| *name).collect();
        return Err(format!(
            "There is no op {op:?}. There are: set, clear, connect, define, remove, active, {}.",
            names.join(", ")
        ));
    };
    command(scene, op, &Given(edit)).map_err(|why| format!("{why} {op} takes {takes}."))
}

fn command(scene: &mut dyn Scene, op: &str, given: &Given<'_>) -> Said<Command> {
    let mut prim = |key: &str| Ok::<PathId, String>(prim_at(scene, given.word(key)?)?.path);
    Ok(match op {
        "add_operator" => {
            let mesh = prim("mesh")?;
            let after = match given.maybe("after") {
                Some(_) => Some(prim("after")?),
                None => None,
            };
            let type_name = given.word("type")?;
            let types = scene.operator_types();
            if !types.iter().any(|t| t.type_name == type_name) {
                let names: Vec<&str> = types.iter().map(|t| t.type_name.as_str()).collect();
                return Err(format!(
                    "There is no operator {type_name}. There are: {}.",
                    names.join(", ")
                ));
            }
            Command::AddOperator {
                path: given.word("path")?.to_string(),
                type_name: type_name.to_string(),
                mesh,
                after,
            }
        }
        "clear_opinion" => Command::ClearOpinion {
            prim: prim("path")?,
            layer: layer(scene, given.word("layer")?)?,
            kind: match given.word("kind")? {
                "metadata" => OpinionKind::Metadata,
                "attribute" => OpinionKind::Attribute,
                "connection" => OpinionKind::Connection,
                "relationship" => OpinionKind::Relationship,
                other => return Err(format!("There is no kind {other:?}.")),
            },
            key: given.word("key")?.to_string(),
        },
        "remove_spec" => Command::RemovePrimSpec {
            prim: prim("path")?,
            layer: layer(scene, given.word("layer")?)?,
        },
        "add_arc" => Command::AddArc {
            prim: prim("path")?,
            arc: NewArc {
                kind: match given.word("kind")? {
                    "reference" => ArcKind::Reference,
                    "payload" => ArcKind::Payload,
                    "inherit" => ArcKind::Inherit,
                    "specialize" => ArcKind::Specialize,
                    "variant_set" => ArcKind::VariantSet,
                    other => return Err(format!("There is no kind {other:?}.")),
                },
                asset: given.maybe("asset").unwrap_or_default().to_string(),
                target: given.maybe("target").unwrap_or_default().to_string(),
                offset: given.maybe_number("offset").unwrap_or(0.0),
                scale: given.maybe_number("scale").unwrap_or(1.0),
                append: given.flag("append"),
                variants: {
                    let given = given.0.get("variants").items().iter();
                    given.filter_map(Json::str).map(str::to_string).collect()
                },
            },
        },
        "remove_arc" | "move_arc" => {
            let prim = prim("path")?;
            let arcs = scene.arcs(prim);
            let index = given.whole("index")?;
            let arc = arcs
                .get(index)
                .ok_or_else(|| format!("The prim has {} arcs.", arcs.len()))?;
            let (layer, kind, arm, index) = (arc.layer as u32, arc.kind, arc.arm, arc.index);
            if op == "remove_arc" {
                Command::RemoveArc {
                    layer,
                    prim,
                    kind,
                    arm,
                    index,
                }
            } else {
                Command::MoveArc {
                    layer,
                    prim,
                    kind,
                    arm,
                    index,
                    stronger: given.flag("stronger"),
                }
            }
        }
        "curve" => Command::EditCurve {
            attribute: settable(scene, given.word("attribute")?, 1)?,
            edit: curve(given)?,
        },
        "create_attribute" => Command::CreateAttribute {
            prim: prim("path")?,
            name: given.word("name")?.to_string(),
            type_name: given.word("type")?.to_string(),
        },
        "anim_layer" => Command::AnimLayer {
            target: prim("path")?,
            edit: anim_layer(given)?,
        },
        "weight" => Command::Weight {
            mover: prim("path")?,
            node: match given.maybe("node") {
                Some(_) => Some(prim("node")?),
                None => None,
            },
            edit: weight(given)?,
        },
        "skin_weights" => Command::SkinWeights {
            mover: prim("path")?,
            influence: given.whole("influence")? as u32,
            points: points(given)?,
            normalise: given.flag("normalise"),
        },
        "subset" => Command::Subset {
            mesh: prim("mesh")?,
            name: given.word("name")?.to_string(),
            edit: subset(given)?,
        },
        "time_range" => {
            let (start, end) = (given.number("start")?, given.number("end")?);
            if end < start {
                return Err("end is before start.".into());
            }
            Command::SetTimeRange { start, end }
        }
        "move_child" => Command::MoveChild {
            prim: prim("path")?,
            beside: match given.maybe("beside") {
                Some(_) => Some(prim("beside")?),
                None => None,
            },
            after: given.flag("after"),
        },
        _ => return Err(format!("There is no op {op:?}.")),
    })
}
