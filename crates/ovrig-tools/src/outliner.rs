//! The prim outliner.
//!
//! In the Rig: Prim and Layer and Rig: Graph workspaces the stage's prims
//! are a tree down the right of the viewport, in four columns: Name, Value,
//! Set Type and Type. A row's arrow opens its children, its box at the left
//! activates or deactivates the prim, and a tap on the row selects it; the
//! selected row is highlighted, and the selection made anywhere else is
//! opened to and scrolled into view. Under the selected prim sit its
//! properties, one a row: the value at the current time, where the value
//! comes from (fallback, default, keyed, spline, connected) and the value
//! type. A click on a number's value opens a field to type a new one, written
//! to the edit target as one undo step; a tap there with a finger or a pen,
//! and either on any other value, opens it in the property editor
//! ([`crate::munge`]). A drag along a number scrubs it, finer the farther it
//! strays up from its row and coarser down. An edit is keyed at the current
//! time when the value is animated and written as the default otherwise; a
//! tap on the Set Type column switches a property between the two, and it
//! then says `key` or `default`. A double tap on a property keys the value
//! it shows at the current time. Every prim type has a picture; a rig
//! and a model are an axolotl. A grip runs across the panel's top: dragged
//! off the panel's place it takes the panel to an OS window of its own,
//! which it fills and the panels beside its dock spread into; that
//! window's grip carried back onto the place, or closing the window, puts
//! it back.
//!
//! The field across the top filters the tree by the rules every list has
//! ([`Filter`]): what matches stays with all it is under, and Enter selects
//! the first match and opens the tree to it. The stage's prims are read once,
//! over a few frames as the field is opened; a key reads nothing.
//!
//! Replaces: usdview's prim browser and property browser, as the rig
//! workspaces used them.

use crate::{munge, Tool, ToolContext, ToolInfo};
use ovrig_core::{Command, Panel, SelectMode, Session, Transaction};
use ovrig_input::{Gesture, TextInput};
use ovrig_overlay::text::{TextField, TextOutcome};
use ovrig_overlay::{grip, layers, theme, Closer, FieldLook, Filter};
use ovrig_scene::Scene;
use ovrig_types::draw::DrawList;
use ovrig_types::{
    font, PathId, PointerDevice, PrimInfo, PropertyInfo, Rect, Result, Rgba, ValueInfo,
    ValueSource, Vec2,
};
use ovrig_viewport::Viewport;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::rc::Rc;
use std::time::{Duration, Instant};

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
/// The panel's width.
pub const WIDTH: f32 = 700.0;
const CHECK: f32 = 24.0;
const VALUE: f32 = 150.0;
const SET: f32 = 76.0;
const TYPE: f32 = 140.0;
const TOGGLE: f32 = 16.0;
/// How far a scrub moves a value per pixel, as a share of its size (or of
/// one, for a small value); Shift makes it a tenth of that.
const SCRUB_RATE: f64 = 0.005;
/// A level's indent, and how much of the panel all the levels may take: a
/// deep row's levels narrow so its name still has room.
const INDENT: f32 = 12.0;
const INDENT_ROOM: f32 = 96.0;
const TOP: f32 = 48.0;
/// The bar the filter is typed in, over the header.
const FIND: f32 = 34.0;
const SIZE: f32 = 13.0;
const LAYER: u32 = layers::EDITOR;
/// Rows a wheel notch scrolls.
const WHEEL: f32 = 3.0;

const FILL: Rgba = Rgba::new(0.16, 0.16, 0.17, 0.96);
const WELL: Rgba = Rgba::new(1.0, 1.0, 1.0, 0.08);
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
    let width = WIDTH.min(pane.width() - 32.0);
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

/// How many rows a panel has room for, under its filter and its header.
pub fn room(panel: Rect) -> usize {
    (((panel.height() - FIND - ROW - 8.0) / ROW).floor().max(1.0)) as usize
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

/// The tree as rows: every root prim, the children of each prim in
/// `expanded`, and the properties of each prim in `attributes` right under
/// it.
pub fn rows(
    scene: &mut dyn Scene,
    expanded: &HashSet<PathId>,
    attributes: &HashSet<PathId>,
) -> Vec<Row> {
    fn walk(
        scene: &mut dyn Scene,
        expanded: &HashSet<PathId>,
        attributes: &HashSet<PathId>,
        parent: Option<PathId>,
        depth: u32,
        out: &mut Vec<Row>,
    ) {
        for prim in scene.prim_children(parent) {
            let path = prim.path;
            let open = prim.children > 0 && expanded.contains(&path);
            let shown = attributes.contains(&path);
            out.push(Row::Prim {
                depth,
                prim,
                open,
                attributes: shown,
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
                walk(scene, expanded, attributes, Some(path), depth + 1, out);
            }
        }
    }
    let mut out = Vec::new();
    walk(scene, expanded, attributes, None, 0, &mut out);
    out
}

/// How much of a frame reading the stage's prims for a filter may take: a
/// character has thousands, and the tree fills in over a few frames.
const READING: Duration = Duration::from_millis(3);

/// Every prim of the stage in the tree's order, read once for a filter to
/// go through as it is typed.
#[derive(Debug, Default)]
struct Index {
    /// The structure it is of.
    epoch: u64,
    prims: Vec<Indexed>,
    /// What is still to be read: the prims left under each parent, the
    /// deepest last. Empty once all are.
    left: Vec<(Option<usize>, std::vec::IntoIter<PrimInfo>)>,
    /// What the filter keeps of them.
    kept: Option<(Filter, Kept)>,
}

#[derive(Debug)]
struct Indexed {
    prim: PrimInfo,
    path: String,
    depth: u32,
    parent: Option<usize>,
}

/// The prims a filter keeps and those they are under, by index, with how
/// many children of each show, and the first that is one looked for.
#[derive(Clone, Debug, Default)]
struct Kept {
    shown: Rc<[(usize, u32)]>,
    first: Option<PathId>,
}

impl Index {
    fn new(scene: &mut dyn Scene, epoch: u64) -> Index {
        Index {
            epoch,
            left: vec![(None, scene.prim_children(None).into_iter())],
            ..Index::default()
        }
    }

    /// Reads on for as long as it may. Returns whether that was all.
    fn read(&mut self, scene: &mut dyn Scene, long: Duration) -> bool {
        let began = Instant::now();
        while let Some((parent, prims)) = self.left.last_mut() {
            let parent = *parent;
            let Some(prim) = prims.next() else {
                self.left.pop();
                continue;
            };
            let above = parent.map(|at| &self.prims[at]);
            let path = [above.map_or("", |it| &it.path), "/", &prim.name].concat();
            let depth = above.map_or(0, |it| it.depth + 1);
            if prim.children > 0 {
                let under = scene.prim_children(Some(prim.path)).into_iter();
                self.left.push((Some(self.prims.len()), under));
            }
            self.prims.push(Indexed {
                prim,
                path,
                depth,
                parent,
            });
            if began.elapsed() >= long {
                break;
            }
        }
        self.kept = None;
        self.left.is_empty()
    }

    fn keep(&mut self, filter: &Filter) -> Kept {
        match &self.kept {
            Some((by, kept)) if by == filter => kept.clone(),
            _ => {
                let kept = self.sift(filter);
                self.kept = Some((filter.clone(), kept.clone()));
                kept
            }
        }
    }

    fn sift(&self, filter: &Filter) -> Kept {
        let of = |it: &Indexed| filter.keeps(&it.prim.name, &it.path);
        let mut shows: Vec<bool> = self.prims.iter().map(of).collect();
        let first = shows.iter().position(|it| *it);
        let mut children = vec![0; shows.len()];
        // A child is after its parent, so from the end up each is known.
        for at in (0..shows.len()).rev().filter(|_| first.is_some()) {
            if let (true, Some(parent)) = (shows[at], self.prims[at].parent) {
                shows[parent] = true;
                children[parent] += 1;
            }
        }
        let shown = (0..shows.len()).filter(|at| shows[*at]);
        Kept {
            shown: shown.map(|at| (at, children[at])).collect(),
            first: first.map(|at| self.prims[at].prim.path),
        }
    }
}

fn row_rect(panel: Rect, line: usize) -> Rect {
    Rect::from_xywh(
        panel.min.x,
        panel.min.y + FIND + ROW + 4.0 + ROW * line as f32,
        panel.width(),
        ROW,
    )
}

/// The left edges of the Value, Set Type and Type columns.
fn columns(panel: Rect) -> (f32, f32, f32) {
    let kind = panel.max.x - TYPE;
    (kind - SET - VALUE, kind - SET, kind)
}

/// The left edge of a prim row's attributes toggle, at the end of the Name
/// column.
fn toggle_x(panel: Rect) -> f32 {
    columns(panel).0 - TOGGLE - 4.0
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
    /// The toggle that shows or hides a prim's attributes.
    Attributes(usize),
    /// A property's value.
    Value(usize),
    /// A property's Set Type: whether its edits are keys or its default.
    SetType(usize),
    /// Anywhere else on a row.
    Row(usize),
    /// The filter, the header, or the space under the last row.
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
    } else if matches!(property.source, ValueSource::Samples | ValueSource::Spline) {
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

/// A scrubbed number: `travel` pixels from `start`, a share of its size per
/// pixel, `fine` for a tenth of that; whole for an integer type, and else
/// to a thousandth, or finer in a gear that can feel less.
pub fn scrubbed(start: f64, travel: f64, gear: f64, fine: bool, integer: bool) -> f64 {
    let mut rate = start.abs().max(1.0) * SCRUB_RATE;
    if fine {
        rate *= 0.1;
    }
    let value = start + travel * rate;
    if integer {
        return value.round();
    }
    let per = 1000.0 * 10f64.powf((1.0 / gear.min(1.0)).log10().ceil());
    (value * per).round() / per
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

/// A value being scrubbed.
#[derive(Clone, Debug)]
struct Scrub {
    property: PropertyInfo,
    component: usize,
    /// Where the pointer took hold and where it was last.
    from: Vec2,
    last_x: f32,
    /// How far it has gone, in the gears it went in.
    travel: f64,
    start: Vec<f64>,
    values: Vec<f64>,
    fine: bool,
    /// Its range, once it moved.
    info: Option<ValueInfo>,
}

/// Prims being dragged to a new place among their siblings.
#[derive(Clone, Debug)]
struct Reorder {
    /// The moved prims, in the order they stand in.
    prims: Vec<PathId>,
    /// The first one's name.
    name: String,
    /// The row the drag began on.
    from: usize,
    /// The sibling they would land beside, its name, and whether after it.
    drop: Option<(PathId, String, bool)>,
}

/// The row of the prim that holds row `index`; none for a root prim.
fn parent_row(rows: &[Row], index: usize) -> Option<usize> {
    let depth = rows.get(index)?.depth();
    (0..index)
        .rev()
        .find(|&i| matches!(&rows[i], Row::Prim { depth: d, .. } if *d + 1 == depth))
}

/// Where prims dragged from row `from` would land for a pointer at `point`:
/// beside the sibling under it, before it from the row's upper half and
/// after it from the lower.
fn drop_place(
    panel: Rect,
    rows: &[Row],
    top: usize,
    from: usize,
    moved: &[PathId],
    point: Vec2,
) -> Option<(PathId, String, bool)> {
    if !panel.contains(point) {
        return None;
    }
    let line = (0..room(panel)).find(|&line| row_rect(panel, line).contains(point))?;
    let index = top + line;
    let Row::Prim { prim, depth, .. } = rows.get(index)? else {
        return None;
    };
    if moved.contains(&prim.path)
        || *depth != rows[from].depth()
        || parent_row(rows, index) != parent_row(rows, from)
    {
        return None;
    }
    let after = point.y >= row_rect(panel, line).min.y + ROW * 0.5;
    Some((prim.path, prim.name.clone(), after))
}

/// A value being typed.
struct Typing {
    property: PropertyInfo,
    field: TextField,
    note: Option<String>,
}

/// What the rows were read for: the stage as written, the time, the lead
/// selection and the open prims.
type Stamp = (u64, u64, Option<PathId>, u64);

/// The tool.
#[derive(Default)]
struct Outliner {
    /// The panel was closed.
    closed: bool,
    expanded: HashSet<PathId>,
    /// Counts changes to `expanded`.
    opened: u64,
    rows: Vec<Row>,
    stamp: Option<Stamp>,
    top: usize,
    /// The selection the tree was last opened to.
    revealed: Option<PathId>,
    drag: Option<(f32, usize)>,
    typing: Option<Typing>,
    /// The filter, and whether it has the keyboard.
    find: TextField,
    finding: bool,
    /// All the prims, once there is something to look for, and those being
    /// read: the first time what is read shows, and after an edit what there
    /// was stays until all is.
    index: Option<Index>,
    coming: Option<Index>,
    /// What the rows were filtered by.
    by: Filter,
    /// Prims whose children were put away while the tree is filtered.
    folded: HashSet<PathId>,
    /// The properties on show, as read for the stamp: a filter reads none.
    properties: HashMap<PathId, Vec<PropertyInfo>>,
    scrub: Option<Scrub>,
    /// A scrubbed value on its way to the picture.
    ahead: crate::ahead::Ahead,
    reorder: Option<Reorder>,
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
    /// Which properties' edits were switched, as the session had it when
    /// the rows were last drawn ([`Session::edit_keys`]).
    keyed: BTreeMap<PathId, bool>,
    /// The row a wire's end is over.
    wired: Option<usize>,
    /// The last tap on a property, and when, for a double tap.
    last_tap: Option<(PathId, Instant)>,
}

impl Outliner {
    /// When an edit of `property` is written: at the current time as a
    /// key, or NaN for the default.
    fn edit_time(property: &PropertyInfo, session: &Session) -> f64 {
        if munge::keys(session, property) {
            session.time()
        } else {
            f64::NAN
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
        let label = format!("Key {}", property.name);
        ctx.session.commit(
            Transaction {
                label,
                commands: vec![Command::SetValues {
                    attribute: property.path,
                    time: ctx.session.time(),
                    values,
                }],
            },
            false,
        );
        // Keyed, its edits are keys.
        ctx.session.edit_keys.remove(&property.path);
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

    /// Finds the row under a wire's end and says on the session what the
    /// wire would name there.
    fn catch_wire(&mut self, ctx: &mut ToolContext<'_>, pane: Rect) {
        self.wired = None;
        let Some(wire) = &mut ctx.session.wire else {
            return;
        };
        let found = match hit(self.panel(pane), &self.rows, self.top, wire.at) {
            Some(Hit::Panel) | None => None,
            Some(
                Hit::Check(i)
                | Hit::Arrow(i)
                | Hit::Attributes(i)
                | Hit::Value(i)
                | Hit::SetType(i)
                | Hit::Row(i),
            ) => Some(i),
        };
        wire.over = found.and_then(|i| match &self.rows[i] {
            Row::Prim { prim, .. } => Some((prim.path, prim.name.clone())),
            Row::Property { property, .. } => {
                let text = ctx.scene.path_text(property.path).ok()?;
                let name = text.rsplit('/').next().unwrap_or(&text).to_string();
                Some((property.path, name))
            }
        });
        self.wired = found.filter(|_| wire.over.is_some());
    }

    fn refresh(&mut self, scene: &mut dyn Scene, session: &Session, pane: Rect) {
        self.keyed.clone_from(&session.edit_keys);
        if !self.find.filters() {
            self.find = TextField::for_filter("Find a prim");
        }
        let more = self.read_on(scene, session.structure_epoch);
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
        } else if self.by != *self.find.filter() || (more && !self.by.is_empty()) {
            self.make_rows(scene, session);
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
        )
    }

    fn read(&mut self, scene: &mut dyn Scene, session: &Session) {
        self.properties.clear();
        self.make_rows(scene, session);
        self.stamp = Some(self.stamp_for(scene, session));
    }

    /// Reads the stage's prims, for as much of this frame as that may take,
    /// while there is something to look for. Returns whether there are more
    /// to show than there were.
    fn read_on(&mut self, scene: &mut dyn Scene, epoch: u64) -> bool {
        if !self.finding && self.find.filter().is_empty() {
            (self.index, self.coming) = (None, None);
            return false;
        }
        let known = self.index.as_ref().is_some_and(|it| it.epoch == epoch);
        if self.coming.is_none() && known {
            return false;
        }
        let coming = (self.coming).get_or_insert_with(|| Index::new(scene, epoch));
        if coming.read(scene, READING) {
            self.index = self.coming.take();
            return true;
        }
        self.index.is_none()
    }

    /// Makes the rows: the tree as it is open, or what the filter keeps.
    fn make_rows(&mut self, scene: &mut dyn Scene, session: &Session) {
        let attributes = self.attributes(session);
        self.by.clone_from(self.find.filter());
        let index = self.index.as_mut().or(self.coming.as_mut());
        let Some(index) = index.filter(|_| !self.by.is_empty()) else {
            self.rows = rows(scene, &self.expanded, &attributes);
            return;
        };
        let kept = index.keep(&self.by);
        self.rows.clear();
        let mut under = None;
        for &(at, children) in kept.shown.iter() {
            let it = &index.prims[at];
            if under.is_some_and(|depth| it.depth > depth) {
                continue;
            }
            let path = it.prim.path;
            let folded = children > 0 && self.folded.contains(&path);
            under = folded.then_some(it.depth);
            let shown = attributes.contains(&path);
            self.rows.push(Row::Prim {
                depth: it.depth,
                prim: PrimInfo {
                    children,
                    ..it.prim.clone()
                },
                open: children > 0 && !folded,
                attributes: shown,
            });
            if shown {
                let properties = self.properties.entry(path);
                let properties = properties.or_insert_with(|| scene.properties(path));
                self.rows
                    .extend(properties.iter().map(|property| Row::Property {
                        depth: it.depth + 1,
                        property: property.clone(),
                    }));
            }
        }
    }

    /// The bar with the filter and the header under it: a tap on either is
    /// one on the filter, which gives a finger room.
    fn finds(&self, pane: Rect, at: Vec2) -> bool {
        let panel = self.panel(pane);
        panel.contains(at) && at.y < panel.min.y + FIND + ROW + 2.0
    }

    fn open_find(&mut self) {
        self.typing = None;
        self.finding = true;
    }

    /// Whether the panel's fields are in this window.
    fn fields_in(&self, window: Option<Panel>) -> bool {
        match window {
            None => !self.undocked && !self.closed && self.stamp.is_some(),
            Some(panel) => panel == Panel::Outliner && self.undocked,
        }
    }

    /// What the keyboard typed into the filter. The tree follows by the next
    /// frame.
    fn sought(&mut self, ctx: &mut ToolContext<'_>, input: &TextInput) {
        let outcome = self.find.apply(input);
        self.finding = outcome == TextOutcome::Editing;
        if outcome == TextOutcome::Cancelled {
            self.find.set_text("");
        }
        if self.by != *self.find.filter() {
            self.folded.clear();
            self.top = 0;
        }
        if !matches!(outcome, TextOutcome::Submitted(_)) || self.find.filter().is_empty() {
            return;
        }
        // Enter goes to the first there is.
        let epoch = ctx.session.structure_epoch;
        let index = match &mut self.index {
            Some(index) => index,
            None => (self.coming).get_or_insert_with(|| Index::new(ctx.scene, epoch)),
        };
        let filter = self.find.filter();
        let mut first = index.keep(filter).first;
        while first.is_none() && !index.left.is_empty() {
            index.read(ctx.scene, READING);
            first = index.keep(filter).first;
        }
        if let Some(first) = first {
            let selection = &mut ctx.session.selection;
            selection.apply(SelectMode::Replace, &[first]);
            self.folded.clear();
            // Gone to even if it was selected.
            self.revealed = None;
        }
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

    fn begin_scrub(&mut self, row: usize, at: Vec2, fine: bool, pane: Rect) -> bool {
        let Some(Row::Property { property, .. }) = self.rows.get(row) else {
            return false;
        };
        if !scrubbable(property) {
            return false;
        }
        let Ok(start) = parse_numbers(&property.value, property.components) else {
            return false;
        };
        let (value, set, _) = columns(self.panel(pane));
        let share = ((at.x - value) / (set - value)).clamp(0.0, 0.999);
        self.scrub = Some(Scrub {
            property: property.clone(),
            component: (share * start.len() as f32) as usize,
            from: at,
            last_x: at.x,
            travel: 0.0,
            values: start.clone(),
            start,
            fine,
            info: None,
        });
        true
    }

    fn move_scrub(&mut self, ctx: &mut ToolContext<'_>, to: Vec2) -> Result<()> {
        let Some(scrub) = self.scrub.as_mut() else {
            return Ok(());
        };
        let integer = scrub.property.type_name.contains("int");
        let at = scrub.component;
        let gear = munge::gear(to.y - scrub.from.y);
        scrub.travel += f64::from(to.x - scrub.last_x) * gear;
        scrub.last_x = to.x;
        scrub.values[at] = scrubbed(scrub.start[at], scrub.travel, gear, scrub.fine, integer);
        if scrub.info.is_none() {
            scrub.info = ctx.scene.value_info(scrub.property.path);
        }
        if let Some(info) = &scrub.info {
            info.hold(&mut scrub.values);
        }
        self.ahead.numbers(ctx, &scrub.property, &scrub.values)
    }

    /// Ends a scrub: the edit goes to the scene once the gesture is over,
    /// as one undo step, keyed at the current time when the value is
    /// animated and as the default otherwise.
    fn end_scrub(&mut self, ctx: &mut ToolContext<'_>, to: Vec2) -> Result<()> {
        self.move_scrub(ctx, to)?;
        let Some(scrub) = self.scrub.take() else {
            return Ok(());
        };
        if scrub.values == scrub.start {
            return self.ahead.cancel(ctx);
        }
        let time = Self::edit_time(&scrub.property, ctx.session);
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
        // A filtered tree is open but for what is put away in it.
        let which = if self.by.is_empty() {
            &mut self.expanded
        } else {
            &mut self.folded
        };
        if !which.remove(&prim) {
            which.insert(prim);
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
        let Some((beside, sibling, after)) = reorder.drop else {
            return Ok(());
        };
        let what = match reorder.prims.len() {
            1 => reorder.name.clone(),
            count => format!("{count} prims"),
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

    fn field_origin(&self, pane: Rect, line: usize) -> Vec2 {
        let panel = self.panel(pane);
        let (value, _, _) = columns(panel);
        let row = row_rect(panel, line);
        Vec2::new(value - 8.0, (row.max.y).min(pane.max.y - 90.0))
    }

    fn submit(&mut self, ctx: &mut ToolContext<'_>) -> Result<()> {
        let Some(typing) = self.typing.as_mut() else {
            return Ok(());
        };
        match parse_numbers(typing.field.text(), typing.property.components) {
            Err(why) => typing.note = Some(why),
            Ok(mut values) => {
                if let Some(info) = ctx.scene.value_info(typing.property.path) {
                    info.hold(&mut values);
                }
                let label = format!("Set {}", typing.property.name);
                let property = typing.property.clone();
                let attribute = property.path;
                self.typing = None;
                let time = Self::edit_time(&property, ctx.session);
                ctx.session.commit(
                    Transaction {
                        label,
                        commands: vec![Command::SetValues {
                            attribute,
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
        let find = Rect::from_xywh(
            panel.min.x + 6.0,
            panel.min.y + 4.0,
            panel.width() - 12.0,
            FIND - 8.0,
        );
        let edge = if self.finding {
            theme::ACTIVE
        } else {
            theme::LINE
        };
        list.rect(find, 4.0, WELL, edge, LAYER + 1);
        let look = FieldLook {
            size: SIZE,
            typed: self.finding,
            alpha: 1.0,
            layer: LAYER + 1,
            spare: 0.0,
        };
        self.find.draw_in(list, find, look);
        let head = panel.min.y + FIND;
        let header = Rect::from_xywh(panel.min.x, head, panel.width(), ROW + 2.0);
        list.rect(header, 0.0, HEADER, theme::NONE, LAYER + 1);
        for (x, title) in [
            (panel.min.x + CHECK + 6.0, "Name"),
            (value + 6.0, "Value"),
            (set + 6.0, "Set Type"),
            (kind + 6.0, "Type"),
        ] {
            list.text(
                Vec2::new(x, head + 5.0),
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
                    let colour = if prim.active && prim.defined {
                        theme::TEXT
                    } else {
                        DIM
                    };
                    let from = x + 35.0;
                    list.text(
                        Vec2::new(from, y),
                        SIZE,
                        text(colour),
                        &font::fit(&prim.name, name_room(from) - TOGGLE - 4.0, SIZE),
                        LAYER + 2,
                    );
                    list.text(
                        Vec2::new(value + 6.0, y),
                        SIZE,
                        text(DIM),
                        &font::fit(&prim.kind, VALUE - 10.0, SIZE),
                        LAYER + 2,
                    );
                    list.text(
                        Vec2::new(kind + 6.0, y),
                        SIZE,
                        text(theme::TEXT),
                        &font::fit(&prim.type_name, TYPE - 10.0, SIZE),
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
                            Rect::from_xywh(value + 1.0, rect.min.y + 1.0, VALUE - 2.0, ROW - 2.0),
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
                        &font::fit(&shown, VALUE - 10.0, SIZE),
                        LAYER + 2,
                    );
                    list.text(
                        Vec2::new(kind + 6.0, y),
                        SIZE,
                        DIM,
                        &font::fit(&property.type_name, TYPE - 10.0, SIZE),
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
                &[Vec2::new(x, head + 2.0), Vec2::new(x, bottom)],
                1.0,
                GRID,
                LAYER + 2,
            );
        }
        if let Some(line) = self.wired.and_then(|i| i.checked_sub(self.top)) {
            if line < room {
                let rect = row_rect(panel, line);
                list.rect(rect, 4.0, theme::NONE, theme::ACTIVE, LAYER + 3);
            }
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
                if let Some((beside, _, after)) = &reorder.drop {
                    if *beside == prim.path {
                        let y = if *after { rect.max.y } else { rect.min.y };
                        list.polyline(
                            &[Vec2::new(panel.min.x + CHECK, y), Vec2::new(value, y)],
                            2.0,
                            theme::ACTIVE,
                            LAYER + 4,
                        );
                    }
                }
            }
        }
        if self.rows.len() > room {
            let track = panel.height() - FIND - ROW - 12.0;
            let size = (track * room as f32 / self.rows.len() as f32).max(18.0);
            let at = (track - size) * self.top as f32 / (self.rows.len() - room) as f32;
            list.rect(
                Rect::from_xywh(panel.max.x - 5.0, head + ROW + 6.0 + at, 3.0, size),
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

    fn on_command(&mut self, _ctx: &mut ToolContext<'_>, command: &str) -> Result<bool> {
        if command != "outliner.toggle" {
            return Ok(false);
        }
        self.closed = !self.closed;
        self.typing = None;
        self.finding = false;
        self.drag = None;
        self.reorder = None;
        Ok(true)
    }

    fn on_gesture(&mut self, ctx: &mut ToolContext<'_>, gesture: &Gesture) -> Result<bool> {
        if !shows(ctx.session.workspace) || self.undocked || self.closed {
            return Ok(false);
        }
        self.gesture(ctx, gesture)
    }

    fn draw(&mut self, ctx: &mut ToolContext<'_>, viewport: &mut Viewport) -> Result<()> {
        // What a scrub held ahead of the stage is in it by now.
        if self.scrub.is_none() && !ctx.session.unsettled() {
            self.ahead.release(ctx.session);
        }
        let undocked = ctx.session.undocked.contains(Panel::Outliner);
        if undocked && !self.undocked {
            // Pulled out by its grip: its window is its place's size.
            if let Some(from) = ctx.session.undocked.from(Panel::Outliner) {
                let room = grip::split(from).1;
                self.window = Rect::from_xywh(0.0, 0.0, room.width(), room.height());
            }
        }
        self.undocked = undocked;
        ctx.session.outliner_away = undocked || self.closed;
        self.grip_hot = ctx.session.undocked.hot == Some(Panel::Outliner);
        if !shows(ctx.session.workspace) {
            self.stamp = None;
            self.rows.clear();
            self.typing = None;
            self.finding = false;
            self.drag = None;
            self.reorder = None;
            self.revealed = None;
            return Ok(());
        }
        if self.closed && !self.undocked {
            return Ok(());
        }
        // The rows follow the stage and the selection wherever the panel is.
        let pane = if self.undocked {
            self.window
        } else {
            viewport.rect
        };
        self.refresh(ctx.scene, ctx.session, pane);
        if self.undocked {
            return Ok(());
        }
        self.catch_wire(ctx, pane);
        let mut list = std::mem::take(&mut viewport.editor_overlay);
        self.draw_rows(&mut list, pane, ctx.session.selection.items());
        viewport.editor_overlay = list;
        let place = panel_rect(pane);
        viewport.claims.push(place);
        let x = Closer::new(place, grip::HEIGHT, "outliner.toggle", LAYER + 4);
        viewport.closers.push(x.shown_by("outliner"));
        ctx.session
            .undocked
            .show_docked(Panel::Outliner, place, place);
        Ok(())
    }

    fn text_fields(&self, window: Option<Panel>) -> Vec<(&TextField, bool)> {
        if !self.fields_in(window) {
            return Vec::new();
        }
        let typing = self.typing.iter().map(|typing| (&typing.field, true));
        let find = (&self.find, self.finding);
        std::iter::once(find).chain(typing).collect()
    }

    fn focus_field(&mut self, _window: Option<Panel>, field: usize) {
        if field == 0 {
            self.open_find();
        }
    }

    fn wants_text(&self) -> bool {
        (self.typing.is_some() || self.finding) && !self.undocked
    }

    fn on_text(&mut self, ctx: &mut ToolContext<'_>, input: &TextInput) -> Result<bool> {
        self.typed(ctx, input)
    }

    fn target(&mut self, pane: Rect, what: &str) -> Option<Vec2> {
        if self.undocked || self.closed {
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
        panel == Panel::Outliner && self.undocked && (self.typing.is_some() || self.finding)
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
    /// What the keyboard typed into the open value field, or the filter.
    fn typed(&mut self, ctx: &mut ToolContext<'_>, input: &TextInput) -> Result<bool> {
        if self.finding {
            self.sought(ctx, input);
            return Ok(true);
        }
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
    /// docked panel's grip, `find`, `row:NAME` for a prim's row on show or
    /// `value:NAME` for a property's value.
    fn find(&mut self, pane: Rect, what: &str) -> Option<Vec2> {
        let panel = self.panel(pane);
        if what == "grip" {
            return (!self.undocked).then(|| grip::pill(panel_rect(pane)));
        }
        if what == "find" {
            return Some(Vec2::new(panel.min.x + 60.0, panel.min.y + FIND * 0.5));
        }
        if let Some(name) = what.strip_prefix("value:") {
            let index = self.rows.iter().position(
                |row| matches!(row, Row::Property { property, .. } if property.name == name),
            )?;
            let room = room(panel);
            if index < self.top || index >= self.top + room {
                self.top = index.saturating_sub(room / 3);
            }
            let row = row_rect(panel, index - self.top);
            return Some(Vec2::new(
                columns(panel).0 + VALUE * 0.5,
                (row.min.y + row.max.y) / 2.0,
            ));
        }
        let name = what.strip_prefix("row:")?;
        let index = self
            .rows
            .iter()
            .position(|row| matches!(row, Row::Prim { prim, .. } if prim.name == name))?;
        let room = room(panel);
        if index < self.top || index >= self.top + room {
            self.top = index.saturating_sub(room / 3);
        }
        let row = row_rect(panel, index - self.top);
        Some(Vec2::new(
            columns(panel).0 - 60.0,
            (row.min.y + row.max.y) / 2.0,
        ))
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
                self.scroll_by(pane, (-lines * WHEEL).round() as i64);
                Ok(true)
            }
            Gesture::DragBegin {
                device,
                point,
                modifiers,
                ..
            } => {
                if !panel.contains(point.position) {
                    return Ok(false);
                }
                self.refresh(ctx.scene, ctx.session, pane);
                match hit(panel, &self.rows, self.top, point.position) {
                    Some(Hit::Value(row)) => {
                        self.typing = None;
                        if self.begin_scrub(row, point.position, modifiers.shift, pane) {
                            return Ok(true);
                        }
                    }
                    // A finger on the names scrolls them; a mouse or a pen
                    // has the wheel for that and picks the prim up.
                    Some(Hit::Row(row)) if *device != PointerDevice::Touch => {
                        self.typing = None;
                        if self.begin_reorder(row, ctx.session.selection.items()) {
                            return Ok(true);
                        }
                    }
                    _ => {}
                }
                self.drag = Some((point.position.y, self.top));
                Ok(true)
            }
            Gesture::Drag { point, .. } if self.reorder.is_some() => {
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
                self.move_scrub(ctx, point.position)?;
                Ok(true)
            }
            Gesture::DragEnd { point, .. } if self.scrub.is_some() => {
                self.end_scrub(ctx, point.position)?;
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
                    let _ = self.ahead.cancel(ctx);
                    return Ok(true);
                }
                if self.reorder.take().is_some() {
                    return Ok(true);
                }
                Ok(self.drag.take().is_some())
            }
            Gesture::Tap {
                device,
                position,
                modifiers,
            } => {
                self.refresh(ctx.scene, ctx.session, pane);
                if let Some(typing) = &self.typing {
                    let line = self
                        .rows
                        .iter()
                        .position(|row| {
                            matches!(row, Row::Property { property, .. }
                                if property.path == typing.property.path)
                        })
                        .map_or(0, |at| at.saturating_sub(self.top));
                    let layout = typing
                        .field
                        .layout(self.field_origin(pane, line), VALUE + SET);
                    if layout.panel.contains(*position) {
                        return Ok(true);
                    }
                    self.typing = None;
                }
                self.finding = self.finds(pane, *position);
                if self.finding {
                    return Ok(true);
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
                if let Some(property) = &tapped {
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
                            munge::switch_keys(ctx.session, property);
                            self.keyed.clone_from(&ctx.session.edit_keys);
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
                                munge::switch_keys(ctx.session, &property);
                                self.keyed.clone_from(&ctx.session.edit_keys);
                            }
                        }
                    }
                    Hit::Panel => {}
                    Hit::Check(i) => {
                        if let Some(Row::Prim { prim, .. }) = self.rows.get(i).cloned() {
                            self.set_active(ctx, &prim)?;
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
                    // A finger wants the property editor's room, and has
                    // hit the right row if not the right column.
                    Hit::Value(i) | Hit::Row(i)
                        if matches!(self.rows.get(i), Some(Row::Property { .. }))
                            && (matches!(device, PointerDevice::Touch)
                                || matches!(device, PointerDevice::Pen)
                                    && matches!(found, Hit::Value(_))) =>
                    {
                        if let Some(Row::Property { property, .. }) = self.rows.get(i) {
                            ctx.session.munge = Some(property.path);
                        }
                    }
                    Hit::Value(i) => {
                        if let Some(Row::Property { property, .. }) = self.rows.get(i) {
                            if property.components == 0 || property.links > 0 {
                                // No number to type: a token, a colour's
                                // array, what a relationship names.
                                ctx.session.munge = Some(property.path);
                            } else {
                                self.typing = Some(Typing {
                                    field: TextField::new(&property.name, &property.value),
                                    property: property.clone(),
                                    note: None,
                                });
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
            let line = self
                .rows
                .iter()
                .position(|row| {
                    matches!(row, Row::Property { property, .. }
                        if property.path == typing.property.path)
                })
                .map_or(0, |at| at.saturating_sub(self.top));
            let layout = typing
                .field
                .layout(self.field_origin(pane, line), VALUE + SET);
            typing.field.draw(list, &layout, LAYER + 5);
            if let Some(note) = &typing.note {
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
                Some((_, sibling, after)) => format!(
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

    #[test]
    fn the_prims_are_read_a_little_at_a_time_in_the_trees_order() {
        let (mut scene, _) = setup();
        let mut whole = Index::new(&mut scene, 1);
        assert!(whole.read(&mut scene, Duration::MAX));
        let mut slow = Index::new(&mut scene, 1);
        let mut frames = 1;
        while !slow.read(&mut scene, Duration::ZERO) {
            assert_eq!(slow.prims.len(), frames);
            frames += 1;
        }
        let paths = |index: &Index| -> Vec<String> {
            let path = |it: &Indexed| {
                let parent = it.parent.map_or("", |at| &index.prims[at].path);
                assert_eq!(it.path, format!("{parent}/{}", it.prim.name));
                it.path.clone()
            };
            index.prims.iter().map(path).collect()
        };
        assert_eq!(paths(&slow), paths(&whole));
        let at = |path: &str| paths(&whole).iter().position(|p| p == path);
        assert!(at("/Rig/Arm_L") < at("/Rig/Arm_L/hand_ctl"));
        assert!(at("/Rig/Arm_L/hand_ctl").is_some());
    }

    #[test]
    fn a_filter_keeps_what_a_match_is_under_and_enter_goes_to_the_first() {
        let (mut scene, mut session) = setup();
        let tx = scene.path_id("/Rig/Arm_L/hand_ctl.avars:tx").unwrap();
        let set = Command::SetValues {
            attribute: tx,
            time: f64::NAN,
            values: vec![1.0],
        };
        let label = "Set".into();
        let commands = vec![set];
        scene.apply(&Transaction { label, commands }).unwrap();
        let view = view();
        let mut tool = Outliner::default();
        let mut viewport = Viewport::new(Box::new(NullRenderer::new(1600, 900)), 1600, 900);
        let mut ctx = ToolContext {
            session: &mut session,
            scene: &mut scene,
            view: &view,
        };
        tool.draw(&mut ctx, &mut viewport).unwrap();
        let whole = names(&tool.rows);
        let at = tool.target(pane(), "find").unwrap();
        assert!(tool.on_gesture(&mut ctx, &tap(at)).unwrap());
        assert!(tool.wants_text());
        let mut typed = |tool: &mut Outliner, ctx: &mut ToolContext<'_>, input: TextInput| {
            tool.on_text(ctx, &input).unwrap();
            tool.draw(ctx, &mut viewport).unwrap();
        };
        typed(&mut tool, &mut ctx, TextInput::Insert("HAND*ctl".into()));
        assert_eq!(names(&tool.rows), ["0:Rig", "1:Arm_L", "2:hand_ctl"]);
        // A parent is put away and comes back with another filter.
        let Row::Prim { prim, .. } = tool.rows[1].clone() else {
            panic!();
        };
        tool.toggle_open(prim.path);
        typed(&mut tool, &mut ctx, TextInput::End);
        assert_eq!(names(&tool.rows), ["0:Rig", "1:Arm_L"]);
        typed(&mut tool, &mut ctx, TextInput::Insert(",".into()));
        assert_eq!(
            names(&tool.rows),
            ["0:Rig", "1:Arm_L"],
            "it is the same filter"
        );
        typed(&mut tool, &mut ctx, TextInput::Insert("pole".into()));
        assert_eq!(
            names(&tool.rows),
            ["0:Rig", "1:Arm_L", "2:hand_ctl", "2:pole_ctl"]
        );
        typed(&mut tool, &mut ctx, TextInput::Submit);
        assert!(!tool.wants_text());
        let hand = ctx.scene.path_id("/Rig/Arm_L/hand_ctl").unwrap();
        assert_eq!(ctx.session.selection.items(), [hand]);
        let property = |row: &Row| matches!(row, Row::Property { .. });
        assert!(tool.rows.iter().any(property), "its values are there");
        // Cleared, the tree is as it was, and open to what was gone to.
        tool.focus_field(None, 0);
        typed(&mut tool, &mut ctx, TextInput::Cancel);
        assert!(!tool.wants_text() && tool.find.text().is_empty());
        assert!(names(&tool.rows).contains(&"2:hand_ctl".to_string()));
        assert!(whole.iter().all(|name| names(&tool.rows).contains(name)));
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
        assert_eq!(names(&rows(&mut scene, &open, &HashSet::new())), ["0:Rig"]);
        open.insert(rig);
        open.insert(arm);
        let all = rows(&mut scene, &open, &HashSet::from([hand]));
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

        // One the rig is strict about takes the end of its range.
        scene.declare_numbers("/Rig/Root_ctl.avars:tx", "double", vec![4.5]);
        scene.limit(tx, 0.0, 1.0);
        scene.be_strict(tx);
        // Not a double tap on the first.
        std::thread::sleep(std::time::Duration::from_secs_f64(DOUBLE_TAP + 0.05));
        draw(&mut tool, &mut scene, &mut session);
        let mut ctx = ToolContext {
            session: &mut session,
            scene: &mut scene,
            view: &view,
        };
        assert!(tool
            .on_gesture(&mut ctx, &tap(at(2, value + 20.0)))
            .unwrap());
        for input in [TextInput::Insert("9".into()), TextInput::Submit] {
            assert!(tool.on_text(&mut ctx, &input).unwrap());
        }
        ovrig_scene::land_here(&mut scene, &mut session).unwrap();
        assert_eq!(scene.attribute_value(tx), Some(vec![1.0]));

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
        assert_eq!(Outliner::edit_time(&property, &session), session.time());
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
        assert!(Outliner::edit_time(&property, &session).is_nan());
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
            let taken = tool
                .on_gesture(
                    &mut ToolContext {
                        session,
                        scene,
                        view: &view,
                    },
                    &gesture,
                )
                .unwrap();
            ovrig_scene::land_here(scene, session).unwrap();
            taken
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

    #[test]
    fn scrubs_scale_with_the_value_and_whole_types_stay_whole() {
        assert_eq!(scrubbed(1.0, 100.0, 1.0, false, false), 1.5);
        assert_eq!(scrubbed(100.0, 10.0, 1.0, false, false), 105.0);
        assert_eq!(scrubbed(1.0, 100.0, 1.0, true, false), 1.05);
        // A finer gear keeps the places it can feel.
        assert_eq!(scrubbed(1.0, 0.5, 0.01, false, false), 1.0025);
        assert_eq!(scrubbed(3.0, 30.0, 1.0, false, true), 3.0);
        assert_eq!(scrubbed(3.0, 200.0, 1.0, false, true), 6.0);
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
