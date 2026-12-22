//! The prim outliner.
//!
//! In the Rig: Prim and Layer and Rig: Graph workspaces the stage's prims
//! are a tree down the right of the viewport, in four columns: Name, Value,
//! Set Type and Type. A row's arrow opens its children, its box at the left
//! activates or deactivates the prim, and a tap on the row selects it; the
//! selected row is highlighted, and the selection made anywhere else is
//! opened to and scrolled into view. The eye at the end of its name hides the
//! prim or shows it again, in the edit target: it is shut when the prim's own
//! visibility hides it, faint when a prim above does, and missing on a prim
//! that is never drawn. Under the selected prim sit its
//! properties, one a row: the value at the current time, where the value
//! comes from (fallback, default, keyed, spline, connected) and the value
//! type. A tap on a value opens a field to type a new one, a number, a
//! bool, a token, a string or an asset path, written to the edit target as
//! one undo step; a tap or a press anywhere else writes it too, and Escape
//! leaves the value as it was. A drag on a number scrubs it, and on a vector
//! the component under the pointer. An edit is keyed at the current
//! time when the value is animated and written as the default otherwise; a
//! tap on the Set Type column switches a property between the two, and it
//! then says `key` or `default`. A double tap on a property keys the value
//! it shows at the current time. Every prim type has a picture; a rig
//! and a model are an axolotl. A grip runs across the panel's top: dragged
//! off the panel's place it takes the panel to an OS window of its own,
//! which it fills and the panels beside its dock spread into; that
//! window's grip carried back onto the place, or closing the window, puts
//! it back. A mouse or a pen drags a prim by its name: onto the edge of a
//! sibling's row to stand before or after it, onto any other prim's row to
//! go into that one.
//!
//! Replaces: usdview's prim browser and property browser, as the rig
//! workspaces used them.

use crate::{text_value, Tool, ToolContext, ToolInfo};
use ovrig_core::{Command, Panel, SelectMode, Session, Transaction};
use ovrig_input::{Gesture, TextInput};
use ovrig_overlay::text::{FieldHit, TextField, TextFieldLayout, TextOutcome};
use ovrig_overlay::{grip, layers, theme, wheel_step};
use ovrig_scene::Scene;
use ovrig_types::draw::DrawList;
use ovrig_types::{
    font, PathId, PointerDevice, PrimInfo, PropertyInfo, Rect, Result, Rgba, ValueSource, Vec2,
    Visibility,
};
use ovrig_viewport::Viewport;
use std::collections::{HashMap, HashSet};
use std::time::Instant;

/// The tool's catalogue entry.
pub const INFO: ToolInfo = ToolInfo {
    id: "outliner",
    name: "Prim outliner",
    workspaces: &["rig.prim_layer", "rig.graph"],
    surface: "Tree of prims and the selected prim's properties, at the right of the viewport",
    milestone: 2,
    replaces: "usdview prim browser, property browser",
};

/// A row's height.
pub const ROW: f32 = 22.0;
/// The panel's width, in a pane with room for it.
pub const WIDTH: f32 = 700.0;
/// The most of a narrower pane it takes, and the least it can do with.
const SHARE: f32 = 0.55;
const NARROW: f32 = 460.0;
const CHECK: f32 = 24.0;
/// How much of a row, at its top and at its bottom, takes a dragged prim
/// beside it and not into it.
const EDGE: f32 = 0.25;
const VALUE: f32 = 150.0;
const SET: f32 = 76.0;
const TYPE: f32 = 140.0;
const TOGGLE: f32 = 16.0;
/// The eye's column, between the names and the attributes toggles.
const EYE_ROOM: f32 = 20.0;
/// How far a scrub moves a value per pixel, as a share of its size (or of
/// one, for a small value); Shift makes it a tenth of that.
const SCRUB_RATE: f64 = 0.005;
/// A level's indent, and how much of the panel all the levels may take: a
/// deep row's levels narrow so its name still has room.
const INDENT: f32 = 12.0;
const INDENT_ROOM: f32 = 96.0;
const TOP: f32 = 48.0;
const SIZE: f32 = 13.0;
const LAYER: u32 = layers::EDITOR;

const FILL: Rgba = Rgba::new(0.16, 0.16, 0.17, 0.96);
const PLATE: Rgba = Rgba::new(0.1, 0.11, 0.12, 1.0);
const HEADER: Rgba = Rgba::new(0.24, 0.24, 0.25, 1.0);
const STRIPE: Rgba = Rgba::new(1.0, 1.0, 1.0, 0.03);
const SELECTED: Rgba = Rgba::new(0.80, 0.72, 0.46, 1.0);
const ON_SELECTED: Rgba = Rgba::new(0.08, 0.08, 0.08, 1.0);
const DIM: Rgba = Rgba::new(0.55, 0.56, 0.6, 1.0);
const GRID: Rgba = Rgba::new(0.0, 0.0, 0.0, 0.45);
const KEYED: Rgba = Rgba::new(0.45, 0.85, 0.45, 1.0);
const CONNECTED: Rgba = Rgba::new(0.45, 0.68, 0.98, 1.0);
const TARGETS: Rgba = Rgba::new(0.9, 0.45, 0.42, 1.0);

/// The tool.
pub fn tool() -> Box<dyn Tool> {
    Box::new(Outliner::default())
}

/// Whether the outliner shows in a workspace.
pub fn shows(workspace: &str) -> bool {
    INFO.workspaces.contains(&workspace)
}

/// Where the panel sits in a pane: the right edge, top to bottom.
pub fn panel_rect(pane: Rect) -> Rect {
    let width = WIDTH
        .min((pane.width() * SHARE).max(NARROW))
        .min(pane.width() - 32.0);
    Rect::from_xywh(
        pane.max.x - 16.0 - width,
        pane.min.y + TOP,
        width,
        (pane.height() - TOP - 72.0).max(ROW * 3.0),
    )
}

/// The part of a pane the outliner leaves to whatever is beside it.
pub fn beside(pane: Rect) -> Rect {
    Rect::from_xywh(
        pane.min.x,
        pane.min.y,
        (panel_rect(pane).min.x - 8.0 - pane.min.x).max(0.0),
        pane.height(),
    )
}

/// How many rows a panel has room for, under its header.
pub fn room(panel: Rect) -> usize {
    (((panel.height() - ROW - 8.0) / ROW).floor().max(1.0)) as usize
}

/// One row of the tree.
#[derive(Clone, Debug, PartialEq)]
pub enum Row {
    /// A prim, at a depth below the root prims.
    Prim {
        /// Its place in the tree: 0 for a root prim.
        depth: u32,
        /// The prim.
        prim: PrimInfo,
        /// Whether its children are shown.
        open: bool,
        /// Whether its properties are shown.
        attributes: bool,
        /// Whether it is a `class`, there for other prims to inherit.
        class: bool,
    },
    /// A property of a prim whose attributes are shown.
    Property {
        /// One below its prim.
        depth: u32,
        /// The property.
        property: PropertyInfo,
    },
}

impl Row {
    fn depth(&self) -> u32 {
        match self {
            Row::Prim { depth, .. } | Row::Property { depth, .. } => *depth,
        }
    }
}

/// The stage's class prims, by the prim they are under: none for a root
/// one. The scene leaves them out of a prim's children.
pub type Classes = HashMap<Option<PathId>, Vec<PrimInfo>>;

/// Reads the class prims.
pub fn classes(scene: &mut dyn Scene) -> Classes {
    let mut out = Classes::new();
    for path in scene.arc_targets("", true).unwrap_or_default() {
        let Some(prim) = scene.path_id(&path).ok().and_then(|p| scene.prim_info(p)) else {
            continue;
        };
        let parent = match path.rsplit_once('/') {
            Some(("", _)) | None => None,
            Some((parent, _)) => match scene.path_id(parent) {
                Ok(parent) => Some(parent),
                Err(_) => continue,
            },
        };
        out.entry(parent).or_default().push(prim);
    }
    out
}

/// The tree as rows: every root prim, the children of each prim in
/// `expanded`, and the properties of each prim in `attributes` right under
/// it. A prim's class children come after its others.
pub fn rows(
    scene: &mut dyn Scene,
    expanded: &HashSet<PathId>,
    attributes: &HashSet<PathId>,
    classes: &Classes,
) -> Vec<Row> {
    fn walk(
        scene: &mut dyn Scene,
        expanded: &HashSet<PathId>,
        attributes: &HashSet<PathId>,
        classes: &Classes,
        parent: Option<PathId>,
        depth: u32,
        out: &mut Vec<Row>,
    ) {
        let under = |prim: Option<PathId>| classes.get(&prim).map_or(&[][..], Vec::as_slice);
        let children = scene.prim_children(parent).into_iter().map(|p| (p, false));
        let abstracts = under(parent).iter().cloned().map(|p| (p, true));
        for (mut prim, class) in children.chain(abstracts).collect::<Vec<_>>() {
            let path = prim.path;
            prim.children += under(Some(path)).len() as u32;
            let open = prim.children > 0 && expanded.contains(&path);
            let shown = attributes.contains(&path);
            out.push(Row::Prim {
                depth,
                prim,
                open,
                attributes: shown,
                class,
            });
            if shown {
                for property in scene.properties(path) {
                    out.push(Row::Property {
                        depth: depth + 1,
                        property,
                    });
                }
            }
            if open {
                walk(
                    scene,
                    expanded,
                    attributes,
                    classes,
                    Some(path),
                    depth + 1,
                    out,
                );
            }
        }
    }
    let mut out = Vec::new();
    walk(scene, expanded, attributes, classes, None, 0, &mut out);
    out
}

fn row_rect(panel: Rect, line: usize) -> Rect {
    Rect::from_xywh(
        panel.min.x,
        panel.min.y + ROW + 4.0 + ROW * line as f32,
        panel.width(),
        ROW,
    )
}

/// The left edges of the Value, Set Type and Type columns.
fn columns(panel: Rect) -> (f32, f32, f32) {
    // A narrow panel's columns narrow too, so the names keep some room.
    let part = (panel.width() / WIDTH).clamp(0.7, 1.0);
    // The Type column gives the eyes theirs.
    let kind = panel.max.x - TYPE * part + EYE_ROOM * (1.0 - part) / 0.3;
    let set = kind - SET.min(SET * part + 12.0);
    (set - VALUE * part, set, kind)
}

/// The left edge of a prim row's attributes toggle, at the end of the Name
/// column.
fn toggle_x(panel: Rect) -> f32 {
    columns(panel).0 - TOGGLE - 4.0
}

/// The left edge of a prim row's eye, beside its attributes toggle.
fn eye_x(panel: Rect) -> f32 {
    toggle_x(panel) - EYE_ROOM
}

fn arrow_x(panel: Rect, depth: u32) -> f32 {
    let depth = depth as f32;
    panel.min.x + CHECK + 4.0 + (INDENT * depth).min(INDENT_ROOM + depth * 3.0)
}

/// What a point on the panel lands on. Rows are counted in the whole list,
/// not from the first one shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hit {
    /// The box that activates a prim.
    Check(usize),
    /// The arrow that opens a prim.
    Arrow(usize),
    /// The eye that shows or hides a prim.
    Eye(usize),
    /// The toggle that shows or hides a prim's attributes.
    Attributes(usize),
    /// A property's value.
    Value(usize),
    /// A property's Set Type: whether its edits are keys or its default.
    SetType(usize),
    /// Anywhere else on a row.
    Row(usize),
    /// The header, or the space under the last row.
    Panel,
}

/// What a point lands on, for `rows` drawn from row `top` in `panel`.
pub fn hit(panel: Rect, rows: &[Row], top: usize, point: Vec2) -> Option<Hit> {
    if !panel.contains(point) {
        return None;
    }
    let (value, set, kind) = columns(panel);
    for line in 0..room(panel) {
        let index = top + line;
        let Some(row) = rows.get(index) else {
            break;
        };
        if !row_rect(panel, line).contains(point) {
            continue;
        }
        return Some(match row {
            Row::Prim { depth, prim, .. } => {
                let arrow = arrow_x(panel, *depth);
                if point.x < panel.min.x + CHECK {
                    Hit::Check(index)
                } else if prim.children > 0 && point.x >= arrow - 2.0 && point.x < arrow + 14.0 {
                    Hit::Arrow(index)
                } else if point.x >= toggle_x(panel) - 2.0 && point.x < value {
                    Hit::Attributes(index)
                } else if point.x >= eye_x(panel) && point.x < value {
                    Hit::Eye(index)
                } else {
                    Hit::Row(index)
                }
            }
            Row::Property { .. } if point.x >= value && point.x < set => Hit::Value(index),
            Row::Property { .. } if point.x >= set && point.x < kind => Hit::SetType(index),
            Row::Property { .. } => Hit::Row(index),
        });
    }
    Some(Hit::Panel)
}

/// What a row's Set Type column says.
pub fn set_type(row: &Row) -> &'static str {
    match row {
        Row::Prim { prim, .. } if !prim.active => "inactive",
        Row::Prim { class: true, .. } => "class",
        Row::Prim { prim, .. } if !prim.defined => "over",
        Row::Prim { prim, .. } if prim.instance => "instance",
        Row::Prim { prim, .. } if prim.arcs => "arcs",
        Row::Prim { .. } => "",
        Row::Property { property, .. } if property.relationship => "targets",
        Row::Property { property, .. } if property.links > 0 => "connected",
        Row::Property { property, .. } => property.source.label(),
    }
}

/// The picture a prim type gets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Picture {
    /// A rig or a model: an axolotl.
    Axolotl,
    /// A mesh.
    Mesh,
    /// A transform.
    Xform,
    /// A scope or an untyped prim: a folder.
    Folder,
    /// A camera.
    Camera,
    /// A light.
    Light,
    /// A material or a shader.
    Material,
    /// A joint or a skeleton.
    Joint,
    /// An animator's control.
    Control,
    /// A solver.
    Solver,
    /// A constraint or a space.
    Constraint,
    /// A deformer or a shape.
    Deformer,
    /// A curve.
    Curve,
    /// Anything else of a rig: a mover.
    Mover,
    /// Any other prim.
    Prim,
}

/// The picture for a prim, from what it is and the words in its type.
pub fn picture(prim: &PrimInfo) -> Picture {
    let t = prim.type_name.as_str();
    // A transform is drawn as its axes whatever it holds or is tagged as.
    if t == "Xform" {
        return Picture::Xform;
    }
    let kind = prim.kind.as_str();
    if prim.rig || matches!(kind, "component" | "assembly" | "model" | "group") {
        return Picture::Axolotl;
    }
    let has = |word: &str| t.contains(word);
    if t.is_empty() || t == "Scope" {
        Picture::Folder
    } else if t == "RigExecRig" || has("Character") {
        Picture::Axolotl
    } else if t == "Mesh" || has("Subset") {
        Picture::Mesh
    } else if has("Camera") {
        Picture::Camera
    } else if has("Light") {
        Picture::Light
    } else if has("Material") || has("Shader") || has("NodeGraph") {
        Picture::Material
    } else if has("Joint") || has("Skel") {
        Picture::Joint
    } else if has("Control") || has("Picker") {
        Picture::Control
    } else if has("Solver") || has("IK") {
        Picture::Solver
    } else if has("Constraint") || has("Space") {
        Picture::Constraint
    } else if has("Deform")
        || has("Skin")
        || has("Shape")
        || has("Lattice")
        || has("Wrap")
        || has("Smooth")
    {
        Picture::Deformer
    } else if has("Curve") {
        Picture::Curve
    } else if t.starts_with("RigExec") {
        Picture::Mover
    } else {
        Picture::Prim
    }
}

/// Draws a prim's eye in the column that begins at `x`, on the row from `y`
/// down: open, or closed when its own visibility hides it, and faint under
/// a parent that does.
fn draw_eye(list: &mut DrawList, seen: Visibility, x: f32, y: f32, colour: Rgba) {
    if !seen.imageable {
        return;
    }
    let faint = if seen.hidden { 0.3 } else { 1.0 };
    let colour = Rgba::new(colour.r, colour.g, colour.b, colour.a * faint);
    let c = Vec2::new(x + EYE_ROOM * 0.5 - 1.0, y + ROW * 0.5);
    let p = |dx: f32, dy: f32| Vec2::new(c.x + dx, c.y + dy);
    let lid = |side: f32| {
        let arc = [(-7.0, 0.0), (-4.0, 3.2), (0.0, 4.4), (4.0, 3.2), (7.0, 0.0)];
        arc.map(|(dx, dy)| p(dx, dy * side))
    };
    if seen.invisible {
        // A closed lid with its lashes.
        list.polyline(&lid(1.0), 1.5, colour, LAYER + 3);
        for (from, to) in [
            ((-4.4, 3.0), (-5.8, 5.4)),
            ((0.0, 4.4), (0.0, 7.0)),
            ((4.4, 3.0), (5.8, 5.4)),
        ] {
            list.polyline(&[p(from.0, from.1), p(to.0, to.1)], 1.4, colour, LAYER + 3);
        }
        return;
    }
    list.polyline(&lid(-1.0), 1.4, colour, LAYER + 3);
    list.polyline(&lid(1.0), 1.4, colour, LAYER + 3);
    list.disc(c, 2.0, colour, LAYER + 3);
}

const PINK: Rgba = Rgba::new(0.98, 0.62, 0.72, 1.0);
const GILL: Rgba = Rgba::new(0.93, 0.36, 0.52, 1.0);
const EYE: Rgba = Rgba::new(0.1, 0.08, 0.1, 1.0);

/// Draws a picture in a square `size` across with its top left at `at`.
pub fn draw_picture(list: &mut DrawList, picture: Picture, at: Vec2, size: f32, layer: u32) {
    let u = size / 16.0;
    let p = |x: f32, y: f32| Vec2::new(at.x + x * u, at.y + y * u);
    let line = |list: &mut DrawList, points: &[(f32, f32)], colour: Rgba| {
        let points: Vec<Vec2> = points.iter().map(|(x, y)| p(*x, *y)).collect();
        list.polyline(&points, 1.4 * u, colour, layer);
    };
    let fill = |list: &mut DrawList, points: &[(f32, f32)], colour: Rgba| {
        let points: Vec<Vec2> = points.iter().map(|(x, y)| p(*x, *y)).collect();
        list.polygon(&points, colour, theme::NONE, layer);
    };
    match picture {
        Picture::Axolotl => {
            // Three gill fronds a side, behind a wide head with a smile.
            for (side, x) in [(-1.0, 4.2), (1.0, 11.8)] {
                for (dx, dy) in [(2.6, -4.2), (3.1, -0.8), (2.4, 2.6)] {
                    line(list, &[(x, 8.0), (x + side * dx, 8.0 + dy)], GILL);
                    list.disc(p(x + side * dx, 8.0 + dy), 1.1 * u, GILL, layer);
                }
            }
            list.rect(
                Rect::from_xywh(at.x + 2.6 * u, at.y + 4.2 * u, 10.8 * u, 8.6 * u),
                4.2 * u,
                PINK,
                theme::NONE,
                layer,
            );
            list.disc(p(5.4, 7.6), 1.0 * u, EYE, layer);
            list.disc(p(10.6, 7.6), 1.0 * u, EYE, layer);
            line(
                list,
                &[(6.0, 10.0), (7.0, 10.8), (9.0, 10.8), (10.0, 10.0)],
                EYE,
            );
        }
        Picture::Mesh => {
            let c = Rgba::new(0.55, 0.8, 0.95, 1.0);
            line(
                list,
                &[
                    (2.0, 5.0),
                    (8.0, 2.0),
                    (14.0, 5.0),
                    (14.0, 11.0),
                    (8.0, 14.0),
                    (2.0, 11.0),
                    (2.0, 5.0),
                    (8.0, 8.0),
                    (14.0, 5.0),
                ],
                c,
            );
            line(list, &[(8.0, 8.0), (8.0, 14.0)], c);
        }
        Picture::Xform => {
            line(
                list,
                &[(8.0, 9.0), (8.0, 2.0)],
                Rgba::new(0.45, 0.85, 0.45, 1.0),
            );
            line(
                list,
                &[(8.0, 9.0), (14.0, 12.0)],
                Rgba::new(0.95, 0.4, 0.4, 1.0),
            );
            line(
                list,
                &[(8.0, 9.0), (2.0, 12.0)],
                Rgba::new(0.45, 0.6, 0.98, 1.0),
            );
        }
        Picture::Folder => {
            let c = Rgba::new(0.86, 0.72, 0.42, 1.0);
            fill(list, &[(2.0, 4.0), (7.0, 4.0), (8.0, 6.0), (2.0, 6.0)], c);
            list.rect(
                Rect::from_xywh(at.x + 2.0 * u, at.y + 5.6 * u, 12.0 * u, 7.6 * u),
                1.2 * u,
                c,
                theme::NONE,
                layer,
            );
        }
        Picture::Camera => {
            let c = Rgba::new(0.75, 0.76, 0.8, 1.0);
            list.rect(
                Rect::from_xywh(at.x + 2.0 * u, at.y + 5.0 * u, 8.5 * u, 7.0 * u),
                1.2 * u,
                c,
                theme::NONE,
                layer,
            );
            fill(list, &[(10.5, 8.5), (14.0, 5.5), (14.0, 11.5)], c);
        }
        Picture::Light => {
            let c = Rgba::new(0.98, 0.86, 0.4, 1.0);
            list.disc(p(8.0, 8.0), 3.0 * u, c, layer);
            for i in 0..8 {
                let a = i as f32 * std::f32::consts::FRAC_PI_4;
                let (s, co) = a.sin_cos();
                line(
                    list,
                    &[
                        (8.0 + co * 4.6, 8.0 + s * 4.6),
                        (8.0 + co * 6.6, 8.0 + s * 6.6),
                    ],
                    c,
                );
            }
        }
        Picture::Material => {
            list.disc(p(8.0, 8.0), 5.6 * u, Rgba::new(0.42, 0.62, 0.9, 1.0), layer);
            list.disc(p(6.2, 6.2), 1.8 * u, Rgba::new(0.85, 0.92, 1.0, 1.0), layer);
        }
        Picture::Joint => {
            let c = Rgba::new(0.9, 0.9, 0.86, 1.0);
            line(list, &[(4.5, 11.5), (11.5, 4.5)], c);
            list.disc(p(4.0, 12.0), 2.4 * u, c, layer);
            list.disc(p(12.0, 4.0), 1.8 * u, c, layer);
        }
        Picture::Control => {
            let c = Rgba::new(0.98, 0.78, 0.3, 1.0);
            list.arc(
                p(8.0, 8.0),
                4.6 * u,
                6.0 * u,
                0.0,
                std::f32::consts::TAU,
                c,
                layer,
            );
            line(list, &[(8.0, 4.5), (8.0, 11.5)], c);
            line(list, &[(4.5, 8.0), (11.5, 8.0)], c);
        }
        Picture::Solver => {
            let c = Rgba::new(0.6, 0.9, 0.75, 1.0);
            line(list, &[(3.0, 13.0), (7.0, 5.0), (13.0, 9.0)], c);
            for (x, y) in [(3.0, 13.0), (7.0, 5.0), (13.0, 9.0)] {
                list.disc(p(x, y), 1.7 * u, c, layer);
            }
        }
        Picture::Constraint => {
            let c = Rgba::new(0.8, 0.66, 0.95, 1.0);
            let ring = Rgba::new(0.0, 0.0, 0.0, 0.0);
            list.rect(
                Rect::from_xywh(at.x + 2.0 * u, at.y + 5.5 * u, 7.0 * u, 5.0 * u),
                2.4 * u,
                ring,
                c,
                layer,
            );
            list.rect(
                Rect::from_xywh(at.x + 7.0 * u, at.y + 5.5 * u, 7.0 * u, 5.0 * u),
                2.4 * u,
                ring,
                c,
                layer,
            );
        }
        Picture::Deformer => {
            let c = Rgba::new(0.95, 0.6, 0.4, 1.0);
            line(
                list,
                &[
                    (2.0, 12.0),
                    (4.5, 10.5),
                    (6.5, 5.0),
                    (9.5, 5.0),
                    (11.5, 10.5),
                    (14.0, 12.0),
                ],
                c,
            );
            line(list, &[(2.0, 13.6), (14.0, 13.6)], c);
        }
        Picture::Curve => {
            line(
                list,
                &[
                    (2.0, 12.0),
                    (5.0, 5.0),
                    (8.0, 4.0),
                    (10.0, 9.0),
                    (14.0, 11.0),
                ],
                Rgba::new(0.6, 0.85, 0.98, 1.0),
            );
        }
        Picture::Mover => {
            let c = Rgba::new(0.62, 0.8, 0.62, 1.0);
            fill(list, &[(8.0, 2.5), (13.5, 8.0), (8.0, 13.5), (2.5, 8.0)], c);
        }
        Picture::Prim => {
            list.rect(
                Rect::from_xywh(at.x + 3.0 * u, at.y + 3.0 * u, 10.0 * u, 10.0 * u),
                2.0 * u,
                Rgba::new(0.62, 0.64, 0.7, 1.0),
                theme::NONE,
                layer,
            );
        }
    }
}

/// A property's mark: a dot for an attribute, an arrowhead for a
/// relationship, in the colour of where its value comes from.
fn draw_property_mark(list: &mut DrawList, property: &PropertyInfo, at: Vec2, layer: u32) {
    let colour = value_colour(property);
    if property.relationship {
        list.polygon(
            &[
                Vec2::new(at.x + 4.0, at.y + 3.5),
                Vec2::new(at.x + 12.0, at.y + 8.0),
                Vec2::new(at.x + 4.0, at.y + 12.5),
            ],
            colour,
            theme::NONE,
            layer,
        );
    } else if keys_by_default(&property.source) {
        list.polygon(
            &[
                Vec2::new(at.x + 8.0, at.y + 3.0),
                Vec2::new(at.x + 13.0, at.y + 8.0),
                Vec2::new(at.x + 8.0, at.y + 13.0),
                Vec2::new(at.x + 3.0, at.y + 8.0),
            ],
            colour,
            theme::NONE,
            layer,
        );
    } else {
        list.disc(Vec2::new(at.x + 8.0, at.y + 8.0), 3.2, colour, layer);
    }
}

fn value_colour(property: &PropertyInfo) -> Rgba {
    if property.relationship {
        TARGETS
    } else if property.links > 0 {
        CONNECTED
    } else {
        match property.source {
            ValueSource::Samples | ValueSource::Spline | ValueSource::Clips => KEYED,
            ValueSource::Default => theme::TEXT,
            ValueSource::Fallback | ValueSource::None => DIM,
        }
    }
}

/// The numbers typed into a value field: as many as the value holds,
/// apart by spaces or commas, brackets allowed.
pub fn parse_numbers(text: &str, components: u32) -> std::result::Result<Vec<f64>, String> {
    let numbers: std::result::Result<Vec<f64>, _> = text
        .split(|c: char| c.is_whitespace() || matches!(c, ',' | '(' | ')' | '[' | ']'))
        .filter(|word| !word.is_empty())
        .map(str::parse::<f64>)
        .collect();
    match numbers {
        Ok(numbers) if numbers.len() == components as usize => Ok(numbers),
        Ok(_) if components == 1 => Err("One number".into()),
        Ok(_) => Err(format!("{components} numbers")),
        Err(_) => Err("Not a number".into()),
    }
}

/// A bool typed into a value field, as the number it is written as.
pub fn parse_bool(text: &str) -> std::result::Result<f64, String> {
    match text.trim().to_lowercase().as_str() {
        "true" | "1" | "on" | "yes" => Ok(1.0),
        "false" | "0" | "off" | "no" => Ok(0.0),
        _ => Err("true or false".into()),
    }
}

/// Which number of a printed vector is `x` pixels into it: the numbers are
/// packed at the left of the column, so it goes by where the commas are.
pub fn component_at(shown: &str, components: usize, x: f32) -> usize {
    let mut commas = 0;
    let mut used = 0.0;
    for c in shown.chars() {
        used += font::advance(c) * SIZE;
        if used > x {
            break;
        }
        commas += usize::from(c == ',');
    }
    commas.min(components.saturating_sub(1))
}

/// Whether a property's value can be scrubbed: a number, or a vector of up
/// to four, that nothing drives.
pub fn scrubbable(property: &PropertyInfo) -> bool {
    let t = property.type_name.as_str();
    let numeric = ["double", "float", "half", "int", "uint"]
        .iter()
        .any(|kind| t.starts_with(kind))
        || t.starts_with("vector3")
        || t.starts_with("point3")
        || t.starts_with("normal3")
        || t.starts_with("color3")
        || t.starts_with("texCoord");
    numeric
        && !t.ends_with("[]")
        && !property.relationship
        && property.links == 0
        && (1..=4).contains(&property.components)
}

/// A scrubbed number: `dx` pixels from `start`, a share of its size per
/// pixel, `fine` for a tenth of that; whole for an integer type.
pub fn scrubbed(start: f64, dx: f32, fine: bool, integer: bool) -> f64 {
    let mut rate = start.abs().max(1.0) * SCRUB_RATE;
    if fine {
        rate *= 0.1;
    }
    let value = start + dx as f64 * rate;
    if integer {
        value.round()
    } else {
        (value * 1000.0).round() / 1000.0
    }
}

/// Values as the Value column prints them while they are scrubbed.
pub fn format_values(values: &[f64]) -> String {
    let one = |v: &f64| {
        let text = format!("{v:.3}");
        let text = text.trim_end_matches('0').trim_end_matches('.');
        if text == "-0" {
            "0".to_string()
        } else {
            text.to_string()
        }
    };
    match values {
        [v] => one(v),
        many => format!("({})", many.iter().map(one).collect::<Vec<_>>().join(", ")),
    }
}

/// The longest between two taps on a property that key it, in seconds.
const DOUBLE_TAP: f64 = 0.4;

/// Whether a property's edits are written as keys or as its default, when
/// nothing was chosen for it: keys when the value is animated.
fn keys_by_default(source: &ValueSource) -> bool {
    matches!(
        source,
        ValueSource::Samples | ValueSource::Spline | ValueSource::Clips
    )
}

/// A value being scrubbed.
#[derive(Clone, Debug)]
struct Scrub {
    property: PropertyInfo,
    component: usize,
    start_x: f32,
    start: Vec<f64>,
    values: Vec<f64>,
    fine: bool,
}

/// Where dragged prims would land.
#[derive(Clone, Debug, PartialEq)]
enum Drop {
    /// Beside a sibling with this name, and whether after it.
    Beside(PathId, String, bool),
    /// In another prim, the last of its children.
    Into(PathId, String),
}

/// Prims dragged into another parent, until the scene has taken the move.
struct Moved {
    /// Each prim's path before and after.
    prims: Vec<(PathId, PathId)>,
    /// How many steps the history held before.
    depth: usize,
}

/// Prims being dragged to a new place: among their siblings or into another
/// prim.
#[derive(Clone, Debug)]
struct Reorder {
    /// The moved prims, in the order they stand in.
    prims: Vec<PathId>,
    /// The first one's name.
    name: String,
    /// The row the drag began on.
    from: usize,
    drop: Option<Drop>,
}

/// The row of the prim that holds row `index`; none for a root prim.
fn parent_row(rows: &[Row], index: usize) -> Option<usize> {
    let depth = rows.get(index)?.depth();
    (0..index)
        .rev()
        .find(|&i| matches!(&rows[i], Row::Prim { depth: d, .. } if *d + 1 == depth))
}

/// Where prims dragged from row `from` would land for a pointer at `point`:
/// beside the sibling under it when that is near the row's upper or lower
/// edge, and into the prim under it from anywhere else on its row. Not into
/// the parent they have, nor into one of themselves.
fn drop_place(
    panel: Rect,
    rows: &[Row],
    top: usize,
    from: usize,
    moved: &[PathId],
    point: Vec2,
) -> Option<Drop> {
    if !panel.contains(point) {
        return None;
    }
    let line = (0..room(panel)).find(|&line| row_rect(panel, line).contains(point))?;
    let index = top + line;
    let Row::Prim { prim, depth, .. } = rows.get(index)? else {
        return None;
    };
    let mut above = Some(index);
    while let Some(row) = above {
        if matches!(&rows[row], Row::Prim { prim, .. } if moved.contains(&prim.path)) {
            return None;
        }
        above = parent_row(rows, row);
    }
    let name = prim.name.clone();
    let home = parent_row(rows, from);
    if *depth == rows[from].depth() && parent_row(rows, index) == home {
        let part = (point.y - row_rect(panel, line).min.y) / ROW;
        if !(EDGE..=1.0 - EDGE).contains(&part) {
            return Some(Drop::Beside(prim.path, name, part > 0.5));
        }
    }
    (home != Some(index)).then_some(Drop::Into(prim.path, name))
}

/// A value being typed.
struct Typing {
    property: PropertyInfo,
    field: TextField,
    /// What the field held when it opened: leaving that is no edit.
    shown: String,
    note: Option<String>,
}

impl Typing {
    /// A field on a property's value, or why it cannot be typed.
    fn open(property: &PropertyInfo) -> std::result::Result<Typing, String> {
        let name = &property.name;
        let mut completions: &[&str] = &[];
        let shown = if property.links > 0 && !property.relationship {
            return Err(format!("{name} is connected: its value comes from there"));
        } else if property.type_name == "bool" {
            completions = &["true", "false"];
            property.value.clone()
        } else if property.components > 0 {
            property.value.clone()
        } else if text_value::is_text(&property.type_name) {
            completions = text_value::known_values(name);
            text_value::unwrapped(&property.value).ok_or_else(|| {
                format!("{name} is too long to edit here: use File > Edit as text")
            })?
        } else {
            return Err(format!(
                "{name} ({}) is edited in File > Edit as text",
                property.type_name
            ));
        };
        let mut field = TextField::new(name, &shown);
        field.set_completions(completions.iter().map(|c| c.to_string()).collect());
        Ok(Typing {
            property: property.clone(),
            field,
            shown,
            note: None,
        })
    }
}

/// What the rows were read for: the stage as written, the time, the lead
/// selection, the open prims and whether a preview was over the values:
/// one called off leaves the stage as it was, and the rows are read again.
type Stamp = (u64, u64, Option<PathId>, u64, bool);

/// The tool.
#[derive(Default)]
struct Outliner {
    expanded: HashSet<PathId>,
    /// Counts changes to `expanded`.
    opened: u64,
    rows: Vec<Row>,
    /// The class prims, and the edit count they were read at.
    classes: Classes,
    classes_at: Option<u64>,
    stamp: Option<Stamp>,
    top: usize,
    /// The selection the tree was last opened to.
    revealed: Option<PathId>,
    drag: Option<(f32, usize)>,
    typing: Option<Typing>,
    scrub: Option<Scrub>,
    reorder: Option<Reorder>,
    /// A move into another parent on its way to the scene.
    moved: Option<Moved>,
    /// A prim being shown under a hidden one, and the undo steps there were
    /// before it: it is told once the scene has taken it.
    shown_under: Option<(String, usize)>,
    /// Prims whose attributes were opened by their toggle.
    pinned: HashSet<PathId>,
    /// Prims whose attributes were closed by their toggle; a selected prim
    /// shows its attributes unless it is here.
    hidden: HashSet<PathId>,
    /// In a window of its own, which it fills, and not docked down the
    /// right of the viewport.
    undocked: bool,
    /// That window's client area, as last seen.
    window: Rect,
    /// The pointer is on the docked panel's grip, or holds it.
    grip_hot: bool,
    /// Properties whose edits were switched by their Set Type, from keys
    /// to the default or back: true for keys.
    keyed: HashMap<PathId, bool>,
    /// Whether the prims on show are drawn, read for the rows on screen
    /// alone, and the edit count and time they were read at.
    seen: HashMap<PathId, Visibility>,
    seen_at: Option<(u64, u64)>,
    /// The last tap on a property, and when, for a double tap.
    last_tap: Option<(PathId, Instant)>,
}

impl Outliner {
    /// Whether an edit of `property` is written as a key: as its Set Type
    /// was switched, else when it is animated.
    fn keys(&self, property: &PropertyInfo) -> bool {
        self.keyed
            .get(&property.path)
            .copied()
            .unwrap_or_else(|| keys_by_default(&property.source))
    }

    /// When an edit of `property` is written: at the current time as a
    /// key, or NaN for the default.
    fn edit_time(&self, property: &PropertyInfo, session: &Session) -> f64 {
        if self.keys(property) {
            session.time()
        } else {
            f64::NAN
        }
    }

    /// Switches a property's edits between keys and its default.
    fn switch_edits(&mut self, property: &PropertyInfo) {
        let keys = !self.keys(property);
        if keys == keys_by_default(&property.source) {
            self.keyed.remove(&property.path);
        } else {
            self.keyed.insert(property.path, keys);
        }
    }

    /// Keys a number property at the current time with the value it shows,
    /// as one undo step. Returns whether it could.
    fn key_property(&mut self, ctx: &mut ToolContext<'_>, property: &PropertyInfo) -> Result<bool> {
        if !scrubbable(property) {
            return Ok(false);
        }
        let Ok(values) = parse_numbers(&property.value, property.components) else {
            return Ok(false);
        };
        let time = ctx.session.time();
        ctx.session.commit(
            Transaction {
                label: format!("Key {}", property.name),
                commands: vec![Command::SetValues {
                    attribute: property.path,
                    time,
                    values,
                }],
            },
            false,
        );
        // Keyed, its edits are keys.
        self.keyed.remove(&property.path);
        self.stamp = None;
        Ok(true)
    }

    /// The panel's room in `pane`: all of it in the panel's own window,
    /// whose grip the window shell draws, else its place down the right
    /// under the grip.
    fn panel(&self, pane: Rect) -> Rect {
        if self.undocked {
            pane
        } else {
            grip::split(panel_rect(pane)).1
        }
    }

    fn refresh(&mut self, scene: &mut dyn Scene, session: &Session, pane: Rect) {
        let lead = session.selection.lead();
        if lead != self.revealed {
            self.revealed = lead;
            if let Some(prim) = lead {
                self.open_to(scene, prim);
            }
            self.read(scene, session);
            if let Some(at) = lead.and_then(|prim| self.row_of(prim)) {
                let room = room(self.panel(pane));
                if at < self.top || at >= self.top + room {
                    self.top = at.saturating_sub(room / 3);
                }
            }
        }
        let stamp = self.stamp_for(scene, session);
        if self.stamp != Some(stamp) || scene.overriding() {
            self.read(scene, session);
        }
        let last = self.rows.len().saturating_sub(room(self.panel(pane)));
        self.top = self.top.min(last);
    }

    fn stamp_for(&self, scene: &dyn Scene, session: &Session) -> Stamp {
        (
            scene.authored(),
            session.time().to_bits(),
            session.selection.lead(),
            self.opened,
            scene.overriding(),
        )
    }

    fn read(&mut self, scene: &mut dyn Scene, session: &Session) {
        let attributes = self.attributes(session);
        if self.classes_at != Some(scene.authored()) {
            self.classes_at = Some(scene.authored());
            self.classes = classes(scene);
        }
        self.rows = rows(scene, &self.expanded, &attributes, &self.classes);
        self.stamp = Some(self.stamp_for(scene, session));
    }

    /// Reads whether the prims on show in `pane` are drawn. A stage may have
    /// thousands of prims open, so no other row is asked about.
    fn look(&mut self, scene: &mut dyn Scene, session: &Session, pane: Rect) {
        let now = (scene.authored(), session.time().to_bits());
        if self.seen_at != Some(now) {
            self.seen_at = Some(now);
            self.seen.clear();
        }
        let shown = room(self.panel(pane));
        for row in self.rows.iter().skip(self.top).take(shown) {
            if let Row::Prim { prim, .. } = row {
                self.seen
                    .entry(prim.path)
                    .or_insert_with(|| scene.visibility(prim.path));
            }
        }
    }

    /// Shows a prim its own visibility hides, or hides it.
    fn toggle_visible(&mut self, ctx: &mut ToolContext<'_>, prim: &PrimInfo) -> Result<()> {
        let seen = ctx.scene.visibility(prim.path);
        if !seen.imageable {
            return Ok(());
        }
        let visible = seen.invisible;
        ctx.session.commit(
            Transaction {
                label: format!("{} {}", if visible { "Show" } else { "Hide" }, prim.name),
                commands: vec![Command::SetVisible {
                    prim: prim.path,
                    visible,
                }],
            },
            false,
        );
        if visible && seen.hidden {
            let depth = ctx.session.history.undo_depth();
            self.shown_under = Some((prim.name.clone(), depth));
        }
        self.stamp = None;
        self.seen_at = None;
        Ok(())
    }

    fn row_of(&self, prim: PathId) -> Option<usize> {
        self.rows
            .iter()
            .position(|row| matches!(row, Row::Prim { prim: p, .. } if p.path == prim))
    }

    /// Opens every ancestor of a prim.
    fn open_to(&mut self, scene: &mut dyn Scene, prim: PathId) {
        let Ok(path) = scene.path_text(prim) else {
            return;
        };
        let prim_part = path.split('.').next().unwrap_or(&path);
        let mut at = 0;
        while let Some(next) = prim_part[at + 1..].find('/') {
            at += next + 1;
            if let Ok(ancestor) = scene.path_id(&prim_part[..at]) {
                if self.expanded.insert(ancestor) {
                    self.opened += 1;
                }
            }
        }
    }

    /// The prims whose attributes are shown: those opened by their toggle,
    /// and the lead selection unless its toggle closed it.
    fn attributes(&self, session: &Session) -> HashSet<PathId> {
        let mut shown = self.pinned.clone();
        if let Some(lead) = session.selection.lead() {
            if !self.hidden.contains(&lead) {
                shown.insert(lead);
            }
        }
        shown
    }

    fn toggle_attributes(&mut self, prim: PathId, shown: bool) {
        if shown {
            self.pinned.remove(&prim);
            self.hidden.insert(prim);
        } else {
            self.hidden.remove(&prim);
            self.pinned.insert(prim);
        }
        self.opened += 1;
    }

    fn begin_scrub(&mut self, row: usize, x: f32, fine: bool, pane: Rect) -> bool {
        let Some(Row::Property { property, .. }) = self.rows.get(row) else {
            return false;
        };
        if !scrubbable(property) {
            return false;
        }
        let Ok(start) = parse_numbers(&property.value, property.components) else {
            return false;
        };
        let (value, _, _) = columns(self.panel(pane));
        self.scrub = Some(Scrub {
            property: property.clone(),
            component: component_at(&property.value, start.len(), x - value - 6.0),
            start_x: x,
            values: start.clone(),
            start,
            fine,
        });
        true
    }

    fn move_scrub(&mut self, scene: &mut dyn Scene, x: f32) -> Result<()> {
        let Some(scrub) = self.scrub.as_mut() else {
            return Ok(());
        };
        let integer = scrub.property.type_name.contains("int");
        let at = scrub.component;
        scrub.values[at] = scrubbed(scrub.start[at], x - scrub.start_x, scrub.fine, integer);
        let values = scrub.values.clone();
        match scene.set_overrides(&[(scrub.property.path, values)]) {
            Err(e) if e.status != ovrig_types::Status::Unavailable => Err(e),
            _ => Ok(()),
        }
    }

    /// Ends a scrub: the edit goes to the scene once the gesture is over,
    /// as one undo step, keyed at the current time when the value is
    /// animated and as the default otherwise.
    fn end_scrub(&mut self, ctx: &mut ToolContext<'_>, x: f32) -> Result<()> {
        self.move_scrub(ctx.scene, x)?;
        let Some(scrub) = self.scrub.take() else {
            return Ok(());
        };
        if scrub.values == scrub.start {
            return match ctx.scene.set_overrides(&[]) {
                Err(e) if e.status != ovrig_types::Status::Unavailable => Err(e),
                _ => Ok(()),
            };
        }
        let time = self.edit_time(&scrub.property, ctx.session);
        ctx.session.commit(
            Transaction {
                label: format!("Set {}", scrub.property.name),
                commands: vec![Command::SetValues {
                    attribute: scrub.property.path,
                    time,
                    values: scrub.values,
                }],
            },
            true,
        );
        self.stamp = None;
        Ok(())
    }

    fn toggle_open(&mut self, prim: PathId) {
        if !self.expanded.remove(&prim) {
            self.expanded.insert(prim);
        }
        self.opened += 1;
    }

    fn scroll_by(&mut self, pane: Rect, by: i64) {
        let last = self.rows.len().saturating_sub(room(self.panel(pane))) as i64;
        self.top = (self.top as i64 + by).clamp(0, last.max(0)) as usize;
    }

    fn set_active(&mut self, ctx: &mut ToolContext<'_>, prim: &PrimInfo) -> Result<()> {
        let active = !prim.active;
        let label = format!(
            "{} {}",
            if active { "Activate" } else { "Deactivate" },
            prim.name
        );
        ctx.session.commit(
            Transaction {
                label,
                commands: vec![Command::SetActive {
                    prim: prim.path,
                    active,
                }],
            },
            false,
        );
        self.stamp = None;
        Ok(())
    }

    /// Starts moving the prim on row `index`, with the selected siblings
    /// when it is one of the selection.
    fn begin_reorder(&mut self, index: usize, selection: &[PathId]) -> bool {
        let Some(Row::Prim { prim, depth, .. }) = self.rows.get(index) else {
            return false;
        };
        let parent = parent_row(&self.rows, index);
        let mut prims = vec![prim.path];
        if selection.contains(&prim.path) {
            prims = self
                .rows
                .iter()
                .enumerate()
                .filter_map(|(i, row)| match row {
                    Row::Prim { prim, depth: d, .. }
                        if d == depth
                            && selection.contains(&prim.path)
                            && parent_row(&self.rows, i) == parent =>
                    {
                        Some(prim.path)
                    }
                    _ => None,
                })
                .collect();
        }
        self.reorder = Some(Reorder {
            prims,
            name: prim.name.clone(),
            from: index,
            drop: None,
        });
        true
    }

    fn end_reorder(&mut self, ctx: &mut ToolContext<'_>) -> Result<()> {
        let Some(reorder) = self.reorder.take() else {
            return Ok(());
        };
        let what = match reorder.prims.len() {
            1 => reorder.name.clone(),
            count => format!("{count} prims"),
        };
        let (beside, sibling, after) = match reorder.drop {
            Some(Drop::Beside(beside, sibling, after)) => (beside, sibling, after),
            Some(Drop::Into(parent, name)) => {
                let label = format!("Move {what} into {name}");
                self.move_into(ctx, &reorder.prims, parent, label);
                return Ok(());
            }
            None => return Ok(()),
        };
        let label = format!(
            "Move {what} {} {sibling}",
            if after { "after" } else { "before" }
        );
        // Each one lands after the one before it, so they keep their order.
        let mut place = (beside, after);
        let commands = reorder
            .prims
            .iter()
            .map(|&prim| {
                let command = Command::MoveChild {
                    prim,
                    beside: Some(place.0),
                    after: place.1,
                };
                place = (prim, true);
                command
            })
            .collect();
        ctx.session.commit(Transaction { label, commands }, false);
        self.stamp = None;
        Ok(())
    }

    /// Leaves the move of prims into another parent for the scene to take:
    /// all that names them follows, which on a big rig takes a while.
    fn move_into(
        &mut self,
        ctx: &mut ToolContext<'_>,
        prims: &[PathId],
        parent: PathId,
        label: String,
    ) {
        let depth = ctx.session.history.undo_depth();
        ctx.session.commit(
            Transaction {
                label,
                commands: prims
                    .iter()
                    .map(|&prim| Command::MoveInto { prim, parent })
                    .collect(),
            },
            false,
        );
        let Ok(into) = ctx.scene.path_text(parent) else {
            return;
        };
        let mut paths = Vec::new();
        for &prim in prims {
            let now = ctx.scene.path_text(prim).ok().and_then(|path| {
                let name = path.rsplit('/').next()?;
                ctx.scene.path_id(&format!("{into}/{name}")).ok()
            });
            paths.extend(now.map(|now| (prim, now)));
        }
        self.moved = Some(Moved {
            prims: paths,
            depth,
        });
    }

    /// The scene has answered a move into another parent. When it took it,
    /// what was selected or open stays so under its new path.
    fn move_landed(&mut self, session: &mut Session) {
        let Some(moved) = self.moved.take() else {
            return;
        };
        if session.history.undo_depth() == moved.depth {
            return;
        }
        let of = |prim: PathId| {
            let found = moved.prims.iter().find(|(was, _)| *was == prim);
            found.map_or(prim, |&(_, now)| now)
        };
        self.expanded = self.expanded.drain().map(of).collect();
        self.opened += 1;
        let chosen = session.selection.items();
        if chosen.iter().any(|&prim| of(prim) != prim) {
            let now: Vec<PathId> = chosen.iter().map(|&prim| of(prim)).collect();
            session.selection.apply(SelectMode::Replace, &now);
        }
        self.stamp = None;
    }

    fn field_origin(&self, pane: Rect, line: usize) -> Vec2 {
        let panel = self.panel(pane);
        let (value, _, _) = columns(panel);
        let row = row_rect(panel, line);
        Vec2::new(value - 8.0, (row.max.y).min(pane.max.y - 90.0))
    }

    /// Where the open value field is, under the row it edits.
    fn field_layout(&self, pane: Rect, typing: &Typing) -> TextFieldLayout {
        let line = self
            .rows
            .iter()
            .position(|row| {
                matches!(row, Row::Property { property, .. }
                    if property.path == typing.property.path)
            })
            .map_or(0, |at| at.saturating_sub(self.top))
            .min(room(self.panel(pane)) - 1);
        let layout = typing
            .field
            .layout(self.field_origin(pane, line), VALUE + SET);
        // Suggestions that would run off the pane lift the field.
        let over = (layout.panel.max.y + 24.0 - pane.max.y).max(0.0);
        let up = Vec2::new(layout.panel.min.x, layout.panel.min.y - over);
        typing.field.layout(up, VALUE + SET)
    }

    /// Writes the value typed, as one undo step. One that does not read
    /// stays in its field, which says why.
    fn submit(&mut self, ctx: &mut ToolContext<'_>) -> Result<()> {
        let Some(typing) = self.typing.as_mut() else {
            return Ok(());
        };
        let typed = typing.field.text().to_string();
        let property = typing.property.clone();
        let label = format!("Set {}", property.name);
        if text_value::is_text(&property.type_name) {
            self.typing = None;
            if text_value::write(ctx.scene, &property, &typed, &label)? {
                ctx.session.history.record(label);
            }
            self.stamp = None;
            return Ok(());
        }
        let read = if property.type_name == "bool" {
            parse_bool(&typed).map(|value| vec![value])
        } else {
            parse_numbers(&typed, property.components)
        };
        match read {
            Err(why) => typing.note = Some(why),
            Ok(values) => {
                self.typing = None;
                let time = self.edit_time(&property, ctx.session);
                ctx.session.commit(
                    Transaction {
                        label,
                        commands: vec![Command::SetValues {
                            attribute: property.path,
                            time,
                            values,
                        }],
                    },
                    false,
                );
                self.stamp = None;
            }
        }
        Ok(())
    }

    /// Ends typing because the pointer or the workspace went elsewhere: a
    /// value that was changed is written, and one that does not read is
    /// dropped with a word on why.
    fn finish(&mut self, ctx: &mut ToolContext<'_>) {
        let Some(typing) = &self.typing else {
            return;
        };
        if typing.field.text() == typing.shown {
            self.typing = None;
            return;
        }
        if let Err(error) = self.submit(ctx) {
            ctx.session.said = Some(error.to_string());
        }
        if let Some(typing) = self.typing.take() {
            let why = typing.note.unwrap_or_default();
            ctx.session.said = Some(format!("{} is unchanged: {why}", typing.property.name));
        }
    }

    fn draw_panel(&self, list: &mut DrawList, pane: Rect, selection: &[PathId]) {
        let panel = self.panel(pane);
        let (value, set, kind) = columns(panel);
        if self.undocked {
            list.rect(panel, 0.0, FILL, theme::LINE, LAYER);
        } else {
            // Docked, the grip is across the top of its place.
            let place = panel_rect(pane);
            list.rect(place, 6.0, FILL, theme::LINE, LAYER);
            let look = grip::Look {
                title: Panel::Outliner.title(),
                hot: self.grip_hot,
                lift: 0.0,
            };
            grip::draw(list, grip::split(place).0, 6.0, &look, LAYER + 1);
        }
        let header = Rect::from_xywh(panel.min.x, panel.min.y, panel.width(), ROW + 2.0);
        list.rect(header, 0.0, HEADER, theme::NONE, LAYER + 1);
        for (x, title) in [
            (panel.min.x + CHECK + 6.0, "Name"),
            (value + 6.0, "Value"),
            (set + 6.0, "Set Type"),
            (kind + 6.0, "Type"),
        ] {
            list.text(
                Vec2::new(x, panel.min.y + 5.0),
                SIZE,
                theme::TEXT,
                title,
                LAYER + 2,
            );
        }
        let room = room(panel);
        for line in 0..room {
            let index = self.top + line;
            let Some(row) = self.rows.get(index) else {
                break;
            };
            let rect = row_rect(panel, line);
            let picked = matches!(row, Row::Prim { prim, .. } if selection.contains(&prim.path));
            if picked {
                list.rect(rect, 0.0, SELECTED, theme::NONE, LAYER + 1);
            } else if index % 2 == 1 {
                list.rect(rect, 0.0, STRIPE, theme::NONE, LAYER + 1);
            }
            let text = |colour: Rgba| if picked { ON_SELECTED } else { colour };
            let y = rect.min.y + 4.0;
            let x = arrow_x(panel, row.depth());
            let name_room = |from: f32| (value - from - 6.0).max(20.0);
            match row {
                Row::Prim {
                    prim,
                    open,
                    attributes,
                    class,
                    ..
                } => {
                    let left = toggle_x(panel);
                    let mark = if *attributes { theme::ACTIVE } else { DIM };
                    let mark = if picked { ON_SELECTED } else { mark };
                    for bar in 0..3 {
                        let y = rect.min.y + 6.5 + bar as f32 * 4.5;
                        list.polyline(
                            &[Vec2::new(left + 2.0, y), Vec2::new(left + 4.0, y)],
                            1.6,
                            mark,
                            LAYER + 3,
                        );
                        list.polyline(
                            &[Vec2::new(left + 6.0, y), Vec2::new(left + TOGGLE - 2.0, y)],
                            1.6,
                            mark,
                            LAYER + 3,
                        );
                    }
                    let seen = self.seen.get(&prim.path).copied().unwrap_or_default();
                    draw_eye(list, seen, eye_x(panel), rect.min.y, text(DIM));
                    let tick = Rect::from_xywh(rect.min.x + 6.0, rect.min.y + 5.0, 12.0, 12.0);
                    list.rect(tick, 2.0, theme::NONE, text(DIM), LAYER + 2);
                    if prim.active {
                        list.polyline(
                            &[
                                Vec2::new(tick.min.x + 2.5, tick.min.y + 6.0),
                                Vec2::new(tick.min.x + 5.0, tick.min.y + 9.0),
                                Vec2::new(tick.min.x + 9.5, tick.min.y + 3.0),
                            ],
                            1.6,
                            text(theme::TEXT),
                            LAYER + 3,
                        );
                    }
                    if prim.children > 0 {
                        let c = Vec2::new(x + 6.0, rect.min.y + ROW * 0.5);
                        let points = if *open {
                            [
                                Vec2::new(c.x - 4.0, c.y - 2.5),
                                Vec2::new(c.x + 4.0, c.y - 2.5),
                                Vec2::new(c.x, c.y + 3.5),
                            ]
                        } else {
                            [
                                Vec2::new(c.x - 2.5, c.y - 4.0),
                                Vec2::new(c.x + 3.5, c.y),
                                Vec2::new(c.x - 2.5, c.y + 4.0),
                            ]
                        };
                        list.polygon(&points, text(DIM), theme::NONE, LAYER + 2);
                    }
                    draw_picture(
                        list,
                        picture(prim),
                        Vec2::new(x + 15.0, rect.min.y + 3.0),
                        16.0,
                        LAYER + 2,
                    );
                    let colour = if prim.active && prim.defined && !class {
                        theme::TEXT
                    } else {
                        DIM
                    };
                    let from = x + 35.0;
                    list.text(
                        Vec2::new(from, y),
                        SIZE,
                        text(colour),
                        &font::fit(
                            &prim.name,
                            (name_room(from) - TOGGLE - 4.0 - EYE_ROOM).max(8.0),
                            SIZE,
                        ),
                        LAYER + 2,
                    );
                    list.text(
                        Vec2::new(value + 6.0, y),
                        SIZE,
                        text(DIM),
                        &font::fit(&prim.kind, set - value - 10.0, SIZE),
                        LAYER + 2,
                    );
                    list.text(
                        Vec2::new(kind + 6.0, y),
                        SIZE,
                        text(theme::TEXT),
                        &font::fit(&prim.type_name, panel.max.x - kind - 10.0, SIZE),
                        LAYER + 2,
                    );
                }
                Row::Property { property, .. } => {
                    draw_property_mark(
                        list,
                        property,
                        Vec2::new(x + 15.0, rect.min.y + 3.0),
                        LAYER + 2,
                    );
                    let from = x + 35.0;
                    let colour = if property.authored || property.links > 0 {
                        theme::TEXT
                    } else {
                        DIM
                    };
                    list.text(
                        Vec2::new(from, y),
                        SIZE,
                        colour,
                        &font::fit(&property.name, name_room(from), SIZE),
                        LAYER + 2,
                    );
                    let scrubbing = self
                        .scrub
                        .as_ref()
                        .filter(|scrub| scrub.property.path == property.path);
                    let shown = match scrubbing {
                        Some(scrub) => format_values(&scrub.values),
                        None => property.value.clone(),
                    };
                    if scrubbing.is_some() {
                        list.rect(
                            Rect::from_xywh(
                                value + 1.0,
                                rect.min.y + 1.0,
                                set - value - 2.0,
                                ROW - 2.0,
                            ),
                            3.0,
                            theme::NONE,
                            theme::ACTIVE,
                            LAYER + 2,
                        );
                    }
                    list.text(
                        Vec2::new(value + 6.0, y),
                        SIZE,
                        value_colour(property),
                        &font::fit(&shown, set - value - 10.0, SIZE),
                        LAYER + 2,
                    );
                    list.text(
                        Vec2::new(kind + 6.0, y),
                        SIZE,
                        DIM,
                        &font::fit(&property.type_name, panel.max.x - kind - 10.0, SIZE),
                        LAYER + 2,
                    );
                }
            }
            // A property whose edits were switched says where they go.
            let switched = match row {
                Row::Property { property, .. } => self.keyed.get(&property.path),
                Row::Prim { .. } => None,
            };
            let (label, colour) = match switched {
                Some(true) => ("key", theme::ACTIVE),
                Some(false) => ("default", theme::ACTIVE),
                None => (set_type(row), text(DIM)),
            };
            list.text(Vec2::new(set + 6.0, y), SIZE, colour, label, LAYER + 2);
        }
        let bottom = panel.max.y - 2.0;
        for x in [panel.min.x + CHECK, value, set, kind] {
            list.polyline(
                &[Vec2::new(x, panel.min.y + 2.0), Vec2::new(x, bottom)],
                1.0,
                GRID,
                LAYER + 2,
            );
        }
        if let Some(reorder) = &self.reorder {
            for line in 0..room {
                let Some(Row::Prim { prim, .. }) = self.rows.get(self.top + line) else {
                    continue;
                };
                let rect = row_rect(panel, line);
                if reorder.prims.contains(&prim.path) {
                    list.rect(rect, 0.0, theme::NONE, theme::ACTIVE, LAYER + 3);
                }
                match &reorder.drop {
                    Some(Drop::Beside(beside, _, after)) if *beside == prim.path => {
                        let y = if *after { rect.max.y } else { rect.min.y };
                        list.polyline(
                            &[Vec2::new(panel.min.x + CHECK, y), Vec2::new(value, y)],
                            2.0,
                            theme::ACTIVE,
                            LAYER + 4,
                        );
                    }
                    Some(Drop::Into(parent, _)) if *parent == prim.path => {
                        let into = Rect {
                            min: Vec2::new(panel.min.x + CHECK, rect.min.y),
                            max: Vec2::new(value, rect.max.y),
                        };
                        list.rect(into, 2.0, theme::NONE, theme::ACTIVE, LAYER + 4);
                    }
                    _ => {}
                }
            }
        }
        if self.rows.len() > room {
            let track = panel.height() - ROW - 12.0;
            let size = (track * room as f32 / self.rows.len() as f32).max(18.0);
            let at = (track - size) * self.top as f32 / (self.rows.len() - room) as f32;
            list.rect(
                Rect::from_xywh(panel.max.x - 5.0, panel.min.y + ROW + 6.0 + at, 3.0, size),
                1.5,
                theme::LINE,
                theme::NONE,
                LAYER + 3,
            );
        }
    }
}

impl Tool for Outliner {
    fn info(&self) -> &ToolInfo {
        &INFO
    }

    fn on_gesture(&mut self, ctx: &mut ToolContext<'_>, gesture: &Gesture) -> Result<bool> {
        if !shows(ctx.session.workspace) || self.undocked {
            return Ok(false);
        }
        self.gesture(ctx, gesture)
    }

    fn prim_at(&self, pane: Rect, position: Vec2) -> Option<PathId> {
        if self.undocked {
            return None;
        }
        let row = match hit(self.panel(pane), &self.rows, self.top, position)? {
            Hit::Panel => return None,
            Hit::Check(row) | Hit::Arrow(row) | Hit::Eye(row) | Hit::Attributes(row) => row,
            Hit::Value(row) | Hit::SetType(row) | Hit::Row(row) => row,
        };
        // A property's row is about the prim it is listed under.
        self.rows[..=row].iter().rev().find_map(|row| match row {
            Row::Prim { prim, .. } => Some(prim.path),
            Row::Property { .. } => None,
        })
    }

    fn draw(&mut self, ctx: &mut ToolContext<'_>, viewport: &mut Viewport) -> Result<()> {
        let undocked = ctx.session.undocked.contains(Panel::Outliner);
        if undocked && !self.undocked {
            // Pulled out by its grip: its window is its place's size.
            if let Some(from) = ctx.session.undocked.from(Panel::Outliner) {
                let room = grip::split(from).1;
                self.window = Rect::from_xywh(0.0, 0.0, room.width(), room.height());
            }
        }
        if ctx.session.outbox.is_empty() {
            self.move_landed(ctx.session);
            if let Some((name, depth)) = self.shown_under.take() {
                if ctx.session.history.undo_depth() != depth {
                    ctx.session.said = Some(format!(
                        "{name} stays out of sight: a prim above it is hidden"
                    ));
                }
            }
        }
        self.undocked = undocked;
        self.grip_hot = ctx.session.undocked.hot == Some(Panel::Outliner);
        if !shows(ctx.session.workspace) {
            self.finish(ctx);
            self.stamp = None;
            self.rows.clear();
            self.drag = None;
            self.reorder = None;
            self.revealed = None;
            return Ok(());
        }
        // The rows follow the stage and the selection wherever the panel is.
        let pane = if self.undocked {
            self.window
        } else {
            viewport.rect
        };
        self.refresh(ctx.scene, ctx.session, pane);
        self.look(ctx.scene, ctx.session, pane);
        if self.undocked {
            return Ok(());
        }
        let mut list = std::mem::take(&mut viewport.editor_overlay);
        self.draw_rows(&mut list, pane, ctx.session.selection.items());
        viewport.editor_overlay = list;
        let place = panel_rect(pane);
        viewport.claims.push(place);
        ctx.session
            .undocked
            .show_docked(Panel::Outliner, place, place);
        Ok(())
    }

    fn wants_text(&self) -> bool {
        self.typing.is_some() && !self.undocked
    }

    fn on_text(&mut self, ctx: &mut ToolContext<'_>, input: &TextInput) -> Result<bool> {
        self.typed(ctx, input)
    }

    fn leave(&mut self, ctx: &mut ToolContext<'_>, position: Option<Vec2>) {
        // A tap on the panel, or on the field itself, is the gesture's.
        let pane = ctx.view.rect;
        let here = position.is_some_and(|at| {
            !self.undocked
                && (self.panel(pane).contains(at)
                    || self
                        .typing
                        .as_ref()
                        .is_some_and(|t| self.field_layout(pane, t).panel.contains(at)))
        });
        if !here {
            self.finish(ctx);
        }
    }

    fn target(&mut self, pane: Rect, what: &str) -> Option<Vec2> {
        if self.undocked {
            return None;
        }
        self.find(pane, what)
    }

    fn windows(&self) -> &'static [Panel] {
        &[Panel::Outliner]
    }

    fn window_shown(&self, session: &Session, panel: Panel) -> bool {
        panel == Panel::Outliner && shows(session.workspace)
    }

    fn draw_window(
        &mut self,
        ctx: &mut ToolContext<'_>,
        panel: Panel,
        list: &mut DrawList,
    ) -> Result<()> {
        if panel != Panel::Outliner || !self.undocked {
            return Ok(());
        }
        let pane = ctx.view.rect;
        if pane != self.window {
            // The window was sized: the list keeps its rows in view.
            self.window = pane;
            let last = self.rows.len().saturating_sub(room(pane));
            self.top = self.top.min(last);
            self.look(ctx.scene, ctx.session, pane);
        }
        self.draw_rows(list, pane, ctx.session.selection.items());
        Ok(())
    }

    fn window_gesture(
        &mut self,
        ctx: &mut ToolContext<'_>,
        panel: Panel,
        gesture: &Gesture,
    ) -> Result<bool> {
        if panel != Panel::Outliner || !self.undocked || !shows(ctx.session.workspace) {
            return Ok(false);
        }
        self.window = ctx.view.rect;
        self.gesture(ctx, gesture)
    }

    fn window_wants_text(&self, panel: Panel) -> bool {
        panel == Panel::Outliner && self.undocked && self.typing.is_some()
    }

    fn window_text(
        &mut self,
        ctx: &mut ToolContext<'_>,
        panel: Panel,
        input: &TextInput,
    ) -> Result<bool> {
        if panel != Panel::Outliner || !self.undocked {
            return Ok(false);
        }
        self.typed(ctx, input)
    }

    fn window_target(&mut self, panel: Panel, rect: Rect, what: &str) -> Option<Vec2> {
        if panel != Panel::Outliner || !self.undocked {
            return None;
        }
        self.find(rect, what)
    }

    fn describe(&self) -> Option<String> {
        self.describe_rows()
    }
}

impl Outliner {
    /// Whether a point is on the open value field.
    fn on_field(&self, pane: Rect, at: Vec2) -> bool {
        self.typing
            .as_ref()
            .is_some_and(|typing| self.field_layout(pane, typing).panel.contains(at))
    }

    /// A tap on the value field: a suggestion there is taken as the value.
    fn pick_value(&mut self, ctx: &mut ToolContext<'_>, pane: Rect, at: Vec2) -> Result<()> {
        let Some(typing) = &self.typing else {
            return Ok(());
        };
        let layout = self.field_layout(pane, typing);
        if let Some(FieldHit::Suggestion(index)) = TextField::hit(&layout, at) {
            if let Some(typing) = self.typing.as_mut() {
                typing.field.pick(index);
            }
            self.submit(ctx)?;
        }
        Ok(())
    }

    /// What the keyboard typed into the open value field.
    fn typed(&mut self, ctx: &mut ToolContext<'_>, input: &TextInput) -> Result<bool> {
        let Some(typing) = self.typing.as_mut() else {
            return Ok(false);
        };
        match typing.field.apply(input) {
            TextOutcome::Editing => typing.note = None,
            TextOutcome::Submitted(_) => self.submit(ctx)?,
            TextOutcome::Cancelled => self.typing = None,
        }
        Ok(true)
    }

    /// Where something on the panel laid out in `pane` is: `grip`, the
    /// docked panel's grip, `row:NAME` for a prim's row on show, `eye:NAME`
    /// for its eye, or `value:NAME` for the value of a property on show.
    fn find(&mut self, pane: Rect, what: &str) -> Option<Vec2> {
        let panel = self.panel(pane);
        if what == "grip" {
            return (!self.undocked).then(|| grip::pill(panel_rect(pane)));
        }
        if let Some(name) = what.strip_prefix("value:") {
            let rows = self.rows.iter().enumerate();
            let mut shown = rows.skip(self.top).take(room(panel));
            let (index, _) = shown.find(
                |(_, row)| matches!(row, Row::Property { property, .. } if property.name == name),
            )?;
            let row = row_rect(panel, index - self.top);
            return Some(Vec2::new(
                columns(panel).0 + 20.0,
                (row.min.y + row.max.y) / 2.0,
            ));
        }
        let (name, x) = match what.strip_prefix("eye:") {
            Some(name) => (name, eye_x(panel) + EYE_ROOM * 0.5),
            None => (what.strip_prefix("row:")?, columns(panel).0 - 60.0),
        };
        let index = self
            .rows
            .iter()
            .position(|row| matches!(row, Row::Prim { prim, .. } if prim.name == name))?;
        let room = room(panel);
        if index < self.top || index >= self.top + room {
            self.top = index.saturating_sub(room / 3);
        }
        let row = row_rect(panel, index - self.top);
        Some(Vec2::new(x, (row.min.y + row.max.y) / 2.0))
    }

    /// A gesture on the panel, laid out in `ctx.view.rect`: the viewport,
    /// or its own window.
    fn gesture(&mut self, ctx: &mut ToolContext<'_>, gesture: &Gesture) -> Result<bool> {
        let pane = ctx.view.rect;
        let panel = self.panel(pane);
        match gesture {
            Gesture::Scroll { position, lines } => {
                if !panel.contains(*position) {
                    return Ok(false);
                }
                self.refresh(ctx.scene, ctx.session, pane);
                self.scroll_by(pane, (-lines * wheel_step(room(panel))).round() as i64);
                Ok(true)
            }
            Gesture::DragBegin {
                device,
                point,
                modifiers,
                ..
            } => {
                if self.on_field(pane, point.position) {
                    return Ok(true);
                }
                if !panel.contains(point.position) {
                    return Ok(false);
                }
                self.finish(ctx);
                self.refresh(ctx.scene, ctx.session, pane);
                match hit(panel, &self.rows, self.top, point.position) {
                    Some(Hit::Value(row))
                        if self.begin_scrub(row, point.position.x, modifiers.shift, pane) =>
                    {
                        return Ok(true);
                    }
                    // A finger on the names scrolls them; a mouse or a pen
                    // has the wheel for that and picks the prim up.
                    Some(Hit::Row(row))
                        if *device != PointerDevice::Touch
                            && self.begin_reorder(row, ctx.session.selection.items()) =>
                    {
                        return Ok(true);
                    }
                    _ => {}
                }
                self.drag = Some((point.position.y, self.top));
                Ok(true)
            }
            Gesture::Drag { point, .. } if self.reorder.is_some() => {
                // Held at the panel's top or bottom row, the tree goes on.
                let shown = row_rect(panel, room(panel) - 1);
                if point.position.y < row_rect(panel, 0).min.y + ROW * EDGE {
                    self.scroll_by(pane, -1);
                } else if point.position.y > shown.max.y - ROW * EDGE {
                    self.scroll_by(pane, 1);
                }
                self.refresh(ctx.scene, ctx.session, pane);
                if let Some(reorder) = self.reorder.as_mut() {
                    reorder.drop = (reorder.from < self.rows.len())
                        .then(|| {
                            drop_place(
                                panel,
                                &self.rows,
                                self.top,
                                reorder.from,
                                &reorder.prims,
                                point.position,
                            )
                        })
                        .flatten();
                }
                Ok(true)
            }
            Gesture::DragEnd { .. } if self.reorder.is_some() => {
                self.end_reorder(ctx)?;
                Ok(true)
            }
            Gesture::Drag { point, .. } if self.scrub.is_some() => {
                self.move_scrub(ctx.scene, point.position.x)?;
                Ok(true)
            }
            Gesture::DragEnd { point, .. } if self.scrub.is_some() => {
                self.end_scrub(ctx, point.position.x)?;
                Ok(true)
            }
            Gesture::Drag { point, .. } | Gesture::DragEnd { point, .. } => {
                let Some((start_y, start)) = self.drag else {
                    return Ok(false);
                };
                self.top = start;
                self.scroll_by(pane, ((start_y - point.position.y) / ROW).round() as i64);
                if matches!(gesture, Gesture::DragEnd { .. }) {
                    self.drag = None;
                }
                Ok(true)
            }
            Gesture::Cancel => {
                if self.scrub.take().is_some() {
                    let _ = ctx.scene.set_overrides(&[]);
                    return Ok(true);
                }
                if self.reorder.take().is_some() {
                    return Ok(true);
                }
                Ok(self.drag.take().is_some())
            }
            Gesture::Tap {
                position,
                modifiers,
                ..
            } => {
                self.refresh(ctx.scene, ctx.session, pane);
                if self.on_field(pane, *position) {
                    self.pick_value(ctx, pane, *position)?;
                    return Ok(true);
                }
                let typed = self.typing.is_some();
                self.finish(ctx);
                if typed {
                    self.refresh(ctx.scene, ctx.session, pane);
                }
                let Some(found) = hit(panel, &self.rows, self.top, *position) else {
                    return Ok(false);
                };
                // A second tap on a property soon after the first keys it.
                let tapped = match found {
                    Hit::Value(i) | Hit::SetType(i) | Hit::Row(i) => match self.rows.get(i) {
                        Some(Row::Property { property, .. }) => Some(property.clone()),
                        _ => None,
                    },
                    _ => None,
                };
                // Only a number can be keyed: a second tap on another value
                // opens its field again.
                if let Some(property) = tapped.as_ref().filter(|p| scrubbable(p)) {
                    let now = Instant::now();
                    let again = self.last_tap.is_some_and(|(path, at)| {
                        path == property.path && now.duration_since(at).as_secs_f64() <= DOUBLE_TAP
                    });
                    if again {
                        self.last_tap = None;
                        self.typing = None;
                        // The first tap's switch is undone: the key
                        // makes the edits keys.
                        if matches!(found, Hit::SetType(_)) {
                            self.switch_edits(property);
                        }
                        self.key_property(ctx, property)?;
                        return Ok(true);
                    }
                    self.last_tap = Some((property.path, now));
                } else {
                    self.last_tap = None;
                }
                match found {
                    Hit::SetType(i) => {
                        if let Some(Row::Property { property, .. }) = self.rows.get(i).cloned() {
                            if scrubbable(&property) {
                                self.switch_edits(&property);
                            }
                        }
                    }
                    Hit::Panel => {}
                    Hit::Check(i) => {
                        if let Some(Row::Prim { prim, .. }) = self.rows.get(i).cloned() {
                            self.set_active(ctx, &prim)?;
                        }
                    }
                    Hit::Eye(i) => {
                        if let Some(Row::Prim { prim, .. }) = self.rows.get(i).cloned() {
                            self.toggle_visible(ctx, &prim)?;
                        }
                    }
                    Hit::Arrow(i) => {
                        if let Some(Row::Prim { prim, .. }) = self.rows.get(i) {
                            let prim = prim.path;
                            self.toggle_open(prim);
                        }
                    }
                    Hit::Attributes(i) => {
                        if let Some(Row::Prim {
                            prim, attributes, ..
                        }) = self.rows.get(i)
                        {
                            let (prim, shown) = (prim.path, *attributes);
                            self.toggle_attributes(prim, shown);
                        }
                    }
                    Hit::Value(i) => {
                        if let Some(Row::Property { property, .. }) = self.rows.get(i) {
                            match Typing::open(property) {
                                Ok(typing) => self.typing = Some(typing),
                                Err(why) => ctx.session.said = Some(why),
                            }
                        }
                    }
                    Hit::Row(i) => {
                        if let Some(Row::Prim { prim, .. }) = self.rows.get(i) {
                            let mode = if modifiers.ctrl {
                                SelectMode::Toggle
                            } else if modifiers.shift {
                                SelectMode::Add
                            } else {
                                SelectMode::Replace
                            };
                            ctx.session.selection.apply(mode, &[prim.path]);
                            // The row is under the pointer: leave the list
                            // where it is.
                            self.revealed = ctx.session.selection.lead();
                        }
                    }
                }
                Ok(true)
            }
            _ => Ok(false),
        }
    }

    /// Draws the panel laid out in `pane`, with the value field when one
    /// is open.
    fn draw_rows(&self, list: &mut DrawList, pane: Rect, selection: &[PathId]) {
        self.draw_panel(list, pane, selection);
        if let Some(typing) = &self.typing {
            let layout = self.field_layout(pane, typing);
            // Nothing of the rows under the field shows through it.
            list.rect(layout.panel, 8.0, PLATE, theme::LINE, LAYER + 4);
            typing.field.draw(list, &layout, LAYER + 5);
            if let Some(note) = &typing.note {
                // On a plate of its own: there are rows under the field.
                let plate = Rect::from_xywh(
                    layout.panel.min.x,
                    layout.panel.max.y + 1.0,
                    layout.panel.width(),
                    20.0,
                );
                list.rect(plate, 6.0, PLATE, theme::NONE, LAYER + 5);
                list.text(
                    Vec2::new(layout.panel.min.x + 8.0, layout.panel.max.y + 4.0),
                    12.0,
                    TARGETS,
                    note,
                    LAYER + 6,
                );
            }
        }
    }

    fn describe_rows(&self) -> Option<String> {
        self.stamp?;
        let prims = self
            .rows
            .iter()
            .filter(|r| matches!(r, Row::Prim { .. }))
            .count();
        let properties: Vec<&PropertyInfo> = self
            .rows
            .iter()
            .filter_map(|r| match r {
                Row::Property { property, .. } => Some(property),
                _ => None,
            })
            .collect();
        let pictures: HashSet<String> = self
            .rows
            .iter()
            .filter_map(|r| match r {
                Row::Prim { prim, .. } => Some(format!("{:?}", picture(prim)).to_lowercase()),
                _ => None,
            })
            .collect();
        let mut pictures: Vec<String> = pictures.into_iter().collect();
        pictures.sort();
        let mut words = vec![
            "open".to_string(),
            format!("prims={prims}"),
            format!("properties={}", properties.len()),
            format!("top={}", self.top),
        ];
        // The lead selection among its siblings, as they stand.
        let lead = self
            .rows
            .iter()
            .position(|r| matches!(r, Row::Prim { prim, .. } if Some(prim.path) == self.revealed));
        if let Some(lead) = lead {
            let parent = parent_row(&self.rows, lead);
            let depth = self.rows[lead].depth();
            let siblings: Vec<&str> = self
                .rows
                .iter()
                .enumerate()
                .filter_map(|(i, row)| match row {
                    Row::Prim { prim, depth: d, .. }
                        if *d == depth && parent_row(&self.rows, i) == parent =>
                    {
                        Some(prim.name.as_str())
                    }
                    _ => None,
                })
                .collect();
            words.push(format!("order={}", siblings.join(",")));
        }
        if let Some(reorder) = &self.reorder {
            words.push(match &reorder.drop {
                Some(Drop::Into(_, parent)) => format!("moving:{}:into:{parent}", reorder.name),
                Some(Drop::Beside(_, sibling, after)) => format!(
                    "moving:{}:{}:{sibling}",
                    reorder.name,
                    if *after { "after" } else { "before" }
                ),
                None => format!("moving:{}", reorder.name),
            });
        }
        words.extend(pictures.iter().map(|p| format!("picture:{p}")));
        for property in properties {
            words.push(format!(
                "{}={}",
                property.name,
                property.value.replace(' ', "")
            ));
            let set = set_type(&Row::Property {
                depth: 0,
                property: property.clone(),
            });
            if !set.is_empty() {
                words.push(format!("{}:{set}", property.name));
            }
            if let Some(keys) = self.keyed.get(&property.path) {
                let to = if *keys { "key" } else { "default" };
                words.push(format!("{}:edits={to}", property.name));
            }
        }
        if self.typing.is_some() {
            words.push("typing".to_string());
        }
        if self.undocked {
            words.push("window=on".to_string());
        }
        if let Some(scrub) = &self.scrub {
            words.push(format!(
                "scrubbing:{}={}",
                scrub.property.name,
                format_values(&scrub.values).replace(' ', "")
            ));
        }
        for row in &self.rows {
            if let Row::Prim {
                prim,
                attributes: true,
                ..
            } = row
            {
                words.push(format!("attributes:{}", prim.name));
            }
        }
        Some(words.join(" "))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ovrig_render::NullRenderer;
    use ovrig_scene::NullScene;
    use ovrig_types::{Modifiers, PointerDevice};
    use ovrig_viewport::ViewState;

    fn pane() -> Rect {
        Rect::from_xywh(0.0, 0.0, 1600.0, 900.0)
    }

    fn view() -> ViewState {
        ViewState {
            rect: pane(),
            ..Default::default()
        }
    }

    fn setup() -> (NullScene, Session) {
        let scene = NullScene::new();
        let mut session = Session::new(scene.time_range());
        session.workspace = INFO.workspaces[0];
        (scene, session)
    }

    fn tap(at: Vec2) -> Gesture {
        Gesture::Tap {
            device: PointerDevice::Mouse,
            position: at,
            modifiers: Modifiers::default(),
        }
    }

    fn draw(tool: &mut Box<dyn Tool>, scene: &mut NullScene, session: &mut Session) -> Viewport {
        let mut viewport = Viewport::new(Box::new(NullRenderer::new(1600, 900)), 1600, 900);
        tool.draw(
            &mut ToolContext {
                session,
                scene,
                view: &view(),
            },
            &mut viewport,
        )
        .unwrap();
        viewport
    }

    fn names(rows: &[Row]) -> Vec<String> {
        rows.iter()
            .map(|row| match row {
                Row::Prim { prim, depth, .. } => format!("{depth}:{}", prim.name),
                Row::Property { property, depth } => format!("{depth}.{}", property.name),
            })
            .collect()
    }

    #[test]
    fn the_tree_opens_a_prim_at_a_time_and_lists_the_selected_prims_properties() {
        let mut scene = NullScene::new();
        let rig = scene.path_id("/Rig").unwrap();
        let arm = scene.path_id("/Rig/Arm_L").unwrap();
        let hand = scene.path_id("/Rig/Arm_L/hand_ctl").unwrap();
        let tx = scene.path_id("/Rig/Arm_L/hand_ctl.avars:tx").unwrap();
        scene
            .apply(&Transaction {
                label: "Set".into(),
                commands: vec![Command::SetValues {
                    attribute: tx,
                    time: f64::NAN,
                    values: vec![2.5],
                }],
            })
            .unwrap();

        let mut open = HashSet::new();
        assert_eq!(
            names(&rows(&mut scene, &open, &HashSet::new(), &Classes::new())),
            ["0:Rig"]
        );
        open.insert(rig);
        open.insert(arm);
        let all = rows(&mut scene, &open, &HashSet::from([hand]), &Classes::new());
        assert_eq!(
            names(&all),
            [
                "0:Rig",
                "1:Root_ctl",
                "1:Spine_ctl",
                "1:Clavicle_L",
                "1:Arm_L",
                "2:ik",
                "2:hand_ctl",
                "3.avars:tx",
                "2:pole_ctl",
            ]
        );
        let Row::Property { property, .. } = &all[7] else {
            panic!("a property row");
        };
        assert_eq!(property.value, "2.5");
        assert_eq!(set_type(&all[7]), "default");
        let Row::Prim { prim, .. } = &all[0] else {
            panic!("a prim row");
        };
        assert_eq!(picture(prim), Picture::Axolotl);
    }

    #[test]
    fn a_selection_made_elsewhere_is_opened_to_and_its_row_highlighted() {
        let (mut scene, mut session) = setup();
        let hand = scene.path_id("/Rig/Arm_L/hand_ctl").unwrap();
        let mut tool = tool();
        let viewport = draw(&mut tool, &mut scene, &mut session);
        assert_eq!(viewport.claims, vec![panel_rect(pane())]);
        assert!(tool.describe().unwrap().contains("prims=1 "));

        session.selection.apply(SelectMode::Replace, &[hand]);
        draw(&mut tool, &mut scene, &mut session);
        let said = tool.describe().unwrap();
        assert!(said.contains("prims=8 "), "{said}");
        assert!(said.contains("picture:axolotl"), "{said}");

        session.workspace = "animate";
        let viewport = draw(&mut tool, &mut scene, &mut session);
        assert!(viewport.claims.is_empty());
        assert_eq!(tool.describe(), None);
    }

    #[test]
    fn taps_open_select_and_deactivate_and_a_typed_value_is_one_undo_step() {
        let (mut scene, mut session) = setup();
        let rig = scene.path_id("/Rig").unwrap();
        let root = scene.path_id("/Rig/Root_ctl").unwrap();
        let tx = scene.path_id("/Rig/Root_ctl.avars:tx").unwrap();
        scene
            .apply(&Transaction {
                label: "Set".into(),
                commands: vec![Command::SetValues {
                    attribute: tx,
                    time: f64::NAN,
                    values: vec![1.0],
                }],
            })
            .unwrap();
        let mut tool = tool();
        draw(&mut tool, &mut scene, &mut session);
        let panel = grip::split(panel_rect(pane())).1;
        let at = |line: usize, x: f32| Vec2::new(x, row_rect(panel, line).min.y + ROW * 0.5);
        let view = view();

        // The arrow opens the rig; the row selects its first child.
        let arrow = arrow_x(panel, 0) + 6.0;
        let mut ctx = ToolContext {
            session: &mut session,
            scene: &mut scene,
            view: &view,
        };
        assert!(tool.on_gesture(&mut ctx, &tap(at(0, arrow))).unwrap());
        assert!(tool
            .on_gesture(&mut ctx, &tap(at(1, panel.min.x + 120.0)))
            .unwrap());
        assert_eq!(session.selection.items(), [root]);
        draw(&mut tool, &mut scene, &mut session);
        assert!(tool.describe().unwrap().contains("avars:tx=1 "));

        // Its value, typed over.
        let (value, _, _) = columns(panel);
        let mut ctx = ToolContext {
            session: &mut session,
            scene: &mut scene,
            view: &view,
        };
        assert!(tool
            .on_gesture(&mut ctx, &tap(at(2, value + 20.0)))
            .unwrap());
        assert!(tool.wants_text());
        for input in [
            TextInput::Backspace,
            TextInput::Insert("4.5".into()),
            TextInput::Submit,
        ] {
            assert!(tool.on_text(&mut ctx, &input).unwrap());
        }
        assert!(!tool.wants_text());
        ovrig_scene::land_here(&mut scene, &mut session).unwrap();
        assert_eq!(scene.attribute_value(tx), Some(vec![4.5]));
        assert_eq!(session.history.undo(), Some("Set avars:tx"));

        // The box at the left deactivates the rig.
        let mut ctx = ToolContext {
            session: &mut session,
            scene: &mut scene,
            view: &view,
        };
        assert!(tool
            .on_gesture(&mut ctx, &tap(at(0, panel.min.x + 12.0)))
            .unwrap());
        ovrig_scene::land_here(&mut scene, &mut session).unwrap();
        assert!(!scene.prim_info(rig).unwrap().active);
        assert_eq!(session.history.undo(), Some("Deactivate Rig"));

        // Off the panel a tap passes through.
        let mut ctx = ToolContext {
            session: &mut session,
            scene: &mut scene,
            view: &view,
        };
        assert!(!tool
            .on_gesture(&mut ctx, &tap(Vec2::new(100.0, 400.0)))
            .unwrap());
    }

    #[test]
    fn an_eye_hides_a_prim_and_what_is_under_it_and_shows_it_again() {
        let (mut scene, mut session) = setup();
        let rig = scene.path_id("/Rig").unwrap();
        let root = scene.path_id("/Rig/Root_ctl").unwrap();
        session.selection.apply(SelectMode::Replace, &[root]);
        let mut tool = tool();
        draw(&mut tool, &mut scene, &mut session);
        let view = view();
        let eye = tool.target(pane(), "eye:Rig").unwrap();
        let mut ctx = ToolContext {
            session: &mut session,
            scene: &mut scene,
            view: &view,
        };
        assert!(tool.on_gesture(&mut ctx, &tap(eye)).unwrap());
        ovrig_scene::land_here(ctx.scene, ctx.session).unwrap();
        assert!(ctx.scene.visibility(rig).invisible);
        let under = ctx.scene.visibility(root);
        assert!(under.hidden && !under.invisible);
        assert_eq!(
            ctx.session.selection.items(),
            [root],
            "the eye selects nothing"
        );
        assert_eq!(ctx.session.history.undo(), Some("Hide Rig"));
        assert!(tool.on_gesture(&mut ctx, &tap(eye)).unwrap());
        ovrig_scene::land_here(ctx.scene, ctx.session).unwrap();
        assert!(!ctx.scene.visibility(rig).invisible);
        assert_eq!(ctx.session.history.undo(), Some("Show Rig"));
        ctx.scene.undo().unwrap();
        assert!(ctx.scene.visibility(rig).invisible);
    }

    #[test]
    fn only_the_rows_on_show_are_asked_whether_they_are_drawn() {
        let (mut scene, session) = setup();
        let mut tool = Outliner::default();
        let all: Vec<PathId> = scene
            .arc_targets("", false)
            .unwrap()
            .iter()
            .map(|p| scene.path_id(p).unwrap())
            .collect();
        tool.expanded.extend(all);
        let small = Rect::from_xywh(0.0, 0.0, 1600.0, 240.0);
        tool.refresh(&mut scene, &session, small);
        let shown = room(tool.panel(small));
        assert!(tool.rows.len() > shown);
        tool.look(&mut scene, &session, small);
        assert_eq!(tool.seen.len(), shown);
    }

    #[test]
    fn set_type_switches_keys_and_default_and_a_double_tap_keys() {
        let (mut scene, mut session) = setup();
        let root = scene.path_id("/Rig/Root_ctl").unwrap();
        let tx = scene.path_id("/Rig/Root_ctl.avars:tx").unwrap();
        scene
            .apply(&Transaction {
                label: "Set".into(),
                commands: vec![Command::SetValues {
                    attribute: tx,
                    time: f64::NAN,
                    values: vec![1.0],
                }],
            })
            .unwrap();
        let mut tool = Outliner::default();
        let mut viewport = Viewport::new(Box::new(NullRenderer::new(1600, 900)), 1600, 900);
        // Selected, the control is opened to and its properties are under it.
        for select in [false, true] {
            if select {
                session.selection.apply(SelectMode::Replace, &[root]);
            }
            tool.draw(
                &mut ToolContext {
                    session: &mut session,
                    scene: &mut scene,
                    view: &view(),
                },
                &mut viewport,
            )
            .unwrap();
        }
        let panel = grip::split(panel_rect(pane())).1;
        let line = |tool: &Outliner| {
            tool.rows
                .iter()
                .position(
                    |row| matches!(row, Row::Property { property, .. } if property.path == tx),
                )
                .unwrap()
                - tool.top
        };
        let at = |line: usize, x: f32| Vec2::new(x, row_rect(panel, line).min.y + ROW * 0.5);
        let (value, set, _) = columns(panel);
        let view = view();
        let row = line(&tool);

        // A tap on Set Type: edits of the default become keys, and back.
        let mut ctx = ToolContext {
            session: &mut session,
            scene: &mut scene,
            view: &view,
        };
        assert!(tool
            .on_gesture(&mut ctx, &tap(at(row, set + 20.0)))
            .unwrap());
        assert!(tool.describe().unwrap().contains("avars:tx:edits=key"));
        let property = match &tool.rows[tool.top + row] {
            Row::Property { property, .. } => property.clone(),
            Row::Prim { .. } => unreachable!(),
        };
        assert_eq!(tool.edit_time(&property, &session), session.time());
        tool.last_tap = None;
        let mut ctx = ToolContext {
            session: &mut session,
            scene: &mut scene,
            view: &view,
        };
        assert!(tool
            .on_gesture(&mut ctx, &tap(at(row, set + 20.0)))
            .unwrap());
        assert!(!tool.describe().unwrap().contains("edits="));
        assert!(tool.edit_time(&property, &session).is_nan());
        tool.last_tap = None;

        // A double tap on the value keys it, and opens no field.
        let mut ctx = ToolContext {
            session: &mut session,
            scene: &mut scene,
            view: &view,
        };
        assert!(tool
            .on_gesture(&mut ctx, &tap(at(row, value + 20.0)))
            .unwrap());
        assert!(tool.wants_text());
        assert!(tool
            .on_gesture(&mut ctx, &tap(at(row, value + 20.0)))
            .unwrap());
        assert!(!tool.wants_text());
        ovrig_scene::land_here(&mut scene, &mut session).unwrap();
        assert_eq!(session.history.undo(), Some("Key avars:tx"));
    }

    fn stroke(kind: u8, at: Vec2) -> Gesture {
        let point = ovrig_input::StrokePoint {
            position: at,
            pressure: 1.0,
            tilt: Vec2::new(0.0, 0.0),
            contact_size: 0.0,
            time: 0.0,
        };
        match kind {
            0 => Gesture::DragBegin {
                device: PointerDevice::Mouse,
                point,
                modifiers: Modifiers::default(),
                buttons: ovrig_types::Buttons {
                    primary: true,
                    ..Default::default()
                },
            },
            1 => Gesture::Drag {
                device: PointerDevice::Mouse,
                point,
            },
            _ => Gesture::DragEnd {
                device: PointerDevice::Mouse,
                point,
            },
        }
    }

    #[test]
    fn a_prim_dragged_onto_a_sibling_moves_before_or_after_it_in_one_undo_step() {
        let (mut scene, mut session) = setup();
        let mut tool = tool();
        draw(&mut tool, &mut scene, &mut session);
        let panel = grip::split(panel_rect(pane())).1;
        let x = panel.min.x + 200.0;
        let view = view();
        // The rig's arrow opens it.
        let arrow = Vec2::new(
            arrow_x(panel, 0) + 4.0,
            row_rect(panel, 0).min.y + ROW * 0.5,
        );
        tool.on_gesture(
            &mut ToolContext {
                session: &mut session,
                scene: &mut scene,
                view: &view,
            },
            &tap(arrow),
        )
        .unwrap();
        draw(&mut tool, &mut scene, &mut session);
        let rig = scene.path_id("/Rig").unwrap();
        let before: Vec<String> = scene
            .prim_children(Some(rig))
            .into_iter()
            .map(|p| p.name)
            .collect();
        assert!(before.len() >= 3, "{before:?}");
        let mut send = |scene: &mut NullScene, session: &mut Session, gesture: Gesture| {
            tool.on_gesture(
                &mut ToolContext {
                    session,
                    scene,
                    view: &view,
                },
                &gesture,
            )
            .unwrap();
            ovrig_scene::land_here(scene, session).unwrap();
            true
        };
        // The first child, dropped on the lower half of the third.
        let row = |line: usize, part: f32| Vec2::new(x, row_rect(panel, line).min.y + ROW * part);
        assert!(send(&mut scene, &mut session, stroke(0, row(1, 0.5))));
        assert!(send(&mut scene, &mut session, stroke(1, row(3, 0.8))));
        assert!(send(&mut scene, &mut session, stroke(2, row(3, 0.8))));
        let after: Vec<String> = scene
            .prim_children(Some(rig))
            .into_iter()
            .map(|p| p.name)
            .collect();
        let mut want = before.clone();
        let moved = want.remove(0);
        want.insert(2, moved);
        assert_eq!(after, want);
        assert_eq!(
            session.history.undo(),
            Some(format!("Move {} after {}", before[0], before[2]).as_str())
        );
        // Back before the first, from the upper half of its row.
        assert!(send(&mut scene, &mut session, stroke(0, row(3, 0.5))));
        assert!(send(&mut scene, &mut session, stroke(1, row(1, 0.2))));
        assert!(send(&mut scene, &mut session, stroke(2, row(1, 0.2))));
        let back: Vec<String> = scene
            .prim_children(Some(rig))
            .into_iter()
            .map(|p| p.name)
            .collect();
        assert_eq!(back, before);
        // Dropped on the rig, which is no sibling, it stays; a finger scrolls.
        assert!(send(&mut scene, &mut session, stroke(0, row(1, 0.5))));
        assert!(send(&mut scene, &mut session, stroke(1, row(0, 0.5))));
        assert!(send(&mut scene, &mut session, stroke(2, row(0, 0.5))));
        scene.undo().unwrap();
        let undone: Vec<String> = scene
            .prim_children(Some(rig))
            .into_iter()
            .map(|p| p.name)
            .collect();
        assert_eq!(undone, want);
    }

    #[test]
    fn a_prim_dropped_on_another_goes_into_it_and_stays_selected() {
        let (mut scene, mut session) = setup();
        let made = |path: &str| Command::DefinePrim {
            path: path.into(),
            type_name: "Xform".into(),
        };
        scene
            .apply(&Transaction {
                label: "Make".into(),
                commands: vec![made("/Set"), made("/Set/Cup"), made("/Table")],
            })
            .unwrap();
        let mut tool = tool();
        let table = scene.path_id("/Table").unwrap();
        draw(&mut tool, &mut scene, &mut session);
        let panel = grip::split(panel_rect(pane())).1;
        let view = view();
        let line = |scene: &mut NullScene, name: &str| {
            let roots = scene.prim_children(None);
            roots.iter().position(|p| p.name == name).unwrap()
        };
        let at = |line: usize| {
            let row = row_rect(panel, line);
            Vec2::new(panel.min.x + 200.0, row.min.y + ROW * 0.5)
        };
        let (from, to) = (line(&mut scene, "Table"), line(&mut scene, "Set"));
        for (kind, line) in [(0, from), (1, to), (2, to)] {
            if kind == 2 {
                assert!(tool.describe().unwrap().contains("moving:Table:into:Set"));
            }
            let mut ctx = ToolContext {
                session: &mut session,
                scene: &mut scene,
                view: &view,
            };
            tool.on_gesture(&mut ctx, &stroke(kind, at(line))).unwrap();
        }
        // It is selected on its way to the scene, as a tap on it would do.
        session.selection.apply(SelectMode::Replace, &[table]);
        ovrig_scene::land_here(&mut scene, &mut session).unwrap();
        draw(&mut tool, &mut scene, &mut session);
        assert_eq!(session.history.undo(), Some("Move Table into Set"));
        let now = scene.path_id("/Set/Table").unwrap();
        assert_eq!(session.selection.items(), [now]);
        let set = scene.path_id("/Set").unwrap();
        let held = scene.prim_children(Some(set));
        assert!(held.iter().any(|p| p.path == now), "{held:?}");
        assert!(scene.prim_children(None).iter().all(|p| p.name != "Table"));
    }

    #[test]
    fn a_prims_attributes_open_and_close_by_its_toggle_and_a_value_scrubs() {
        let (mut scene, mut session) = setup();
        let root = scene.path_id("/Rig/Root_ctl").unwrap();
        let tx = scene.path_id("/Rig/Root_ctl.avars:tx").unwrap();
        scene
            .apply(&Transaction {
                label: "Set".into(),
                commands: vec![Command::SetValues {
                    attribute: tx,
                    time: f64::NAN,
                    values: vec![1.0],
                }],
            })
            .unwrap();
        session.selection.apply(SelectMode::Replace, &[root]);
        let mut tool = tool();
        draw(&mut tool, &mut scene, &mut session);
        let panel = grip::split(panel_rect(pane())).1;
        let at = |line: usize, x: f32| Vec2::new(x, row_rect(panel, line).min.y + ROW * 0.5);
        let view = view();
        let said = tool.describe().unwrap();
        assert!(said.contains("attributes:Root_ctl"), "{said}");
        assert!(said.contains("avars:tx=1 "), "{said}");

        // The selected prim's toggle closes its attributes, and they stay
        // closed while it is selected; the rig's opens the rig's too.
        let toggle = toggle_x(panel) + TOGGLE * 0.5;
        let mut ctx = ToolContext {
            session: &mut session,
            scene: &mut scene,
            view: &view,
        };
        assert!(tool.on_gesture(&mut ctx, &tap(at(1, toggle))).unwrap());
        draw(&mut tool, &mut scene, &mut session);
        let said = tool.describe().unwrap();
        assert!(!said.contains("attributes:Root_ctl"), "{said}");
        assert!(said.contains("properties=0 "), "{said}");
        let mut ctx = ToolContext {
            session: &mut session,
            scene: &mut scene,
            view: &view,
        };
        assert!(tool.on_gesture(&mut ctx, &tap(at(1, toggle))).unwrap());
        assert!(tool.on_gesture(&mut ctx, &tap(at(0, toggle))).unwrap());
        draw(&mut tool, &mut scene, &mut session);
        let said = tool.describe().unwrap();
        assert!(said.contains("attributes:Root_ctl"), "{said}");
        assert!(said.contains("attributes:Rig"), "{said}");

        // A drag across the value scrubs it, previewed, and leaves one edit
        // for the scene when it ends.
        let mut ctx = ToolContext {
            session: &mut session,
            scene: &mut scene,
            view: &view,
        };
        assert!(tool.on_gesture(&mut ctx, &tap(at(0, toggle))).unwrap());
        draw(&mut tool, &mut scene, &mut session);
        let (value, _, _) = columns(panel);
        let from = at(2, value + 20.0);
        let mut ctx = ToolContext {
            session: &mut session,
            scene: &mut scene,
            view: &view,
        };
        assert!(tool.on_gesture(&mut ctx, &stroke(0, from)).unwrap());
        let to = Vec2::new(from.x + 100.0, from.y);
        assert!(tool.on_gesture(&mut ctx, &stroke(1, to)).unwrap());
        assert!(tool.describe().unwrap().contains("scrubbing:avars:tx=1.5"));
        assert!(scene.overriding());
        let mut ctx = ToolContext {
            session: &mut session,
            scene: &mut scene,
            view: &view,
        };
        assert!(tool.on_gesture(&mut ctx, &stroke(2, to)).unwrap());
        assert_eq!(session.outbox.len(), 1);
        let commit = &session.outbox[0];
        assert_eq!(commit.transaction.label, "Set avars:tx");
        assert!(matches!(
            &commit.transaction.commands[..],
            [Command::SetValues { attribute, time, values }]
                if *attribute == tx && time.is_nan() && *values == vec![1.5]
        ));
    }

    /// The root control selected with a tx of 1, in the first row under it.
    fn a_value() -> (Box<dyn Tool>, NullScene, Session, PathId, Vec2) {
        let (mut scene, mut session) = setup();
        let root = scene.path_id("/Rig/Root_ctl").unwrap();
        let tx = scene.path_id("/Rig/Root_ctl.avars:tx").unwrap();
        scene
            .apply(&Transaction {
                label: "Set".into(),
                commands: vec![Command::SetValues {
                    attribute: tx,
                    time: f64::NAN,
                    values: vec![1.0],
                }],
            })
            .unwrap();
        session.selection.apply(SelectMode::Replace, &[root]);
        let mut tool = tool();
        draw(&mut tool, &mut scene, &mut session);
        let panel = grip::split(panel_rect(pane())).1;
        let row = row_rect(panel, 2);
        let at = Vec2::new(columns(panel).0 + 8.0, row.min.y + ROW * 0.5);
        (tool, scene, session, tx, at)
    }

    #[test]
    fn a_scrub_called_off_puts_the_value_shown_back() {
        let (mut tool, mut scene, mut session, _, at) = a_value();
        let view = view();
        let to = Vec2::new(at.x + 100.0, at.y);
        for (gesture, shown) in [
            (stroke(0, at), "avars:tx=1 "),
            (stroke(1, to), "scrubbing:avars:tx=1.5"),
            (Gesture::Cancel, "avars:tx=1 "),
        ] {
            let mut ctx = ToolContext {
                session: &mut session,
                scene: &mut scene,
                view: &view,
            };
            assert!(tool.on_gesture(&mut ctx, &gesture).unwrap());
            draw(&mut tool, &mut scene, &mut session);
            let said = tool.describe().unwrap();
            assert!(said.contains(shown), "{said}");
        }
        assert!(session.outbox.is_empty() && !scene.overriding());
    }

    #[test]
    fn a_value_being_typed_is_written_when_the_pen_or_the_workspace_leaves_it() {
        for (typed, position, wants) in [
            ("2.5", Some(Vec2::new(5.0, 700.0)), 2.5),
            ("3", None, 3.0),
            ("no", None, 1.0),
        ] {
            let (mut tool, mut scene, mut session, tx, at) = a_value();
            let view = view();
            let mut ctx = ToolContext {
                session: &mut session,
                scene: &mut scene,
                view: &view,
            };
            assert!(tool.on_gesture(&mut ctx, &tap(at)).unwrap());
            assert!(tool.wants_text());
            tool.on_text(&mut ctx, &TextInput::Insert(typed.into()))
                .unwrap();
            // On the panel it stays, for the tap that follows to end.
            tool.leave(&mut ctx, Some(at));
            assert!(tool.wants_text());
            tool.leave(&mut ctx, position);
            assert!(!tool.wants_text(), "{typed}");
            ovrig_scene::land_here(ctx.scene, ctx.session).unwrap();
            assert_eq!(ctx.scene.attribute_value(tx).unwrap(), [wants]);
            let refused = ctx.session.said.is_some();
            assert_eq!(refused, typed == "no", "{:?}", ctx.session.said);
        }
    }

    #[test]
    fn a_bool_is_typed_in_words_and_a_vector_scrubs_under_the_pointer() {
        assert_eq!(parse_bool(" True "), Ok(1.0));
        assert_eq!(parse_bool("false"), Ok(0.0));
        assert_eq!(parse_bool("0"), Ok(0.0));
        assert!(parse_bool("maybe").is_err());
        let shown = "(1, 25.5, 3)";
        let x = |upto: &str| font::width(upto, SIZE);
        assert_eq!(component_at(shown, 3, x("(1") - 1.0), 0);
        assert_eq!(component_at(shown, 3, x("(1, 25") - 1.0), 1);
        assert_eq!(component_at(shown, 3, x("(1, 25.5, 3") - 1.0), 2);
        assert_eq!(component_at(shown, 3, 500.0), 2);
        assert_eq!(component_at("7", 1, 500.0), 0);
    }

    #[test]
    fn class_prims_are_listed_after_a_prims_other_children() {
        let (mut scene, _) = setup();
        let rig = scene.path_id("/Rig").unwrap();
        let class = PrimInfo {
            name: "_class_Ctrl".into(),
            ..PrimInfo::default()
        };
        let classes = Classes::from([(Some(rig), vec![class])]);
        let rows = rows(&mut scene, &HashSet::from([rig]), &HashSet::new(), &classes);
        let class = rows
            .iter()
            .find(|row| matches!(row, Row::Prim { class: true, .. }))
            .expect("the class");
        let Row::Prim { prim, depth, .. } = class else {
            unreachable!()
        };
        assert_eq!((prim.name.as_str(), *depth), ("_class_Ctrl", 1));
    }

    #[test]
    fn scrubs_scale_with_the_value_and_whole_types_stay_whole() {
        assert_eq!(scrubbed(1.0, 100.0, false, false), 1.5);
        assert_eq!(scrubbed(100.0, 10.0, false, false), 105.0);
        assert_eq!(scrubbed(1.0, 100.0, true, false), 1.05);
        assert_eq!(scrubbed(3.0, 30.0, false, true), 3.0);
        assert_eq!(scrubbed(3.0, 200.0, false, true), 6.0);
        assert_eq!(format_values(&[1.5, -0.0, 2.0]), "(1.5, 0, 2)");
        let mut property = PropertyInfo {
            type_name: "double3".into(),
            components: 3,
            ..Default::default()
        };
        assert!(scrubbable(&property));
        property.links = 1;
        assert!(!scrubbable(&property));
        property.links = 0;
        property.type_name = "token".into();
        assert!(!scrubbable(&property));
    }

    #[test]
    fn typed_numbers_must_match_the_value() {
        assert_eq!(parse_numbers("1.5", 1), Ok(vec![1.5]));
        assert_eq!(parse_numbers("(1, 2, 3)", 3), Ok(vec![1.0, 2.0, 3.0]));
        assert!(parse_numbers("1 2", 3).is_err());
        assert!(parse_numbers("one", 1).is_err());
    }

    #[test]
    fn pictures_follow_the_prim_type() {
        let of = |type_name: &str, kind: &str| {
            picture(&PrimInfo {
                type_name: type_name.into(),
                kind: kind.into(),
                ..Default::default()
            })
        };
        assert_eq!(of("Xform", "component"), Picture::Xform);
        assert_eq!(of("", "component"), Picture::Axolotl);
        let holder = PrimInfo {
            type_name: "Xform".into(),
            rig: true,
            ..Default::default()
        };
        assert_eq!(picture(&holder), Picture::Xform);
        assert_eq!(of("RigExecRig", ""), Picture::Axolotl);
        assert_eq!(of("Mesh", ""), Picture::Mesh);
        assert_eq!(of("Xform", ""), Picture::Xform);
        assert_eq!(of("", ""), Picture::Folder);
        assert_eq!(of("RigExecTwoBoneIKSolver", ""), Picture::Solver);
        assert_eq!(of("RigExecControl", ""), Picture::Control);
        assert_eq!(of("RigExecAimConstraint", ""), Picture::Constraint);
        assert_eq!(of("RigExecFloatMathMover", ""), Picture::Mover);
        assert_eq!(of("Cube", ""), Picture::Prim);
    }
}
