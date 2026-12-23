//! The node graph of Rig: Graph: the UsdNoodles editor on the overlay.
//!
//! A node is a prim, the children of one container prim at a time. Its
//! rows are its properties as UsdNoodles lists them, grouped under their
//! namespaces: an attribute has a port on both edges and a relationship
//! one on the right. A wire is an attribute connection, from a right port
//! to a left one, or a relationship target, from the relationship's row to
//! the property it names or onto the top of the prim. Node places are the `ui:nodegraph:node:pos` UsdNoodles authored,
//! and a node without one is laid out by `ovrigGraph`.
//!
//! Everything it changes is one undo step on the scene: a node drag, a
//! wire drawn or pulled off, a prim made from the type-ahead, a node
//! deactivated.
//!
//! Replaces: plugin/usdNoodles (usdNoodles model, viewmodel, views, node
//! libraries, hotbox, minimap, status; the GL renderer).

use crate::outliner;
use crate::{Tool, ToolContext, ToolInfo};
use ovrig_core::{Command, SelectMode, Session, Transaction};
use ovrig_graph::{Link, NodeGraph, NodeSpec};
use ovrig_input::{Gesture, TextInput};
use ovrig_overlay::text::{FieldHit, TextField, TextOutcome};
use ovrig_overlay::{layers, theme, MenuItem};
use ovrig_scene::Scene;
use ovrig_types::draw::DrawList;
use ovrig_types::{
    font, ArcArm, ArcKind, NewArc, PathId, PointerDevice, PrimInfo, PropertyInfo, Rect, Result,
    Rgba, Vec2,
};
use ovrig_viewport::Viewport;
use std::collections::{HashMap, HashSet};
use std::time::Instant;

/// The tool's catalogue entry.
pub const INFO: ToolInfo = ToolInfo {
    id: "noodles",
    name: "Node graph (UsdNoodles)",
    workspaces: &["rig.graph"],
    surface: "Overlay beside the outliner, over a dimmed scene",
    milestone: 4,
    replaces: "usdNoodles: model, viewmodel, view, api, node libraries, hotbox, minimap, stickers, status, settings, GL renderer",
};

/// The tool.
pub fn tool() -> Box<dyn Tool> {
    Box::new(Noodles::new(ovrig_graph::open()))
}

/// The attribute a node's place is kept in, as UsdNoodles and UsdUI do.
pub const POSITION: &str = "ui:nodegraph:node:pos";

/// The word the create field takes to make a class: `Class Finger`.
const CLASS_WORD: &str = "Class";

/// What the create field makes.
#[derive(Clone, Debug, PartialEq)]
enum Making {
    /// A prim of a type.
    Prim,
    /// A class.
    Class,
    /// A prim that inherits the class at this path.
    Instance(String),
}

/// The attribute UsdNoodles keeps a node's collapse in.
pub const EXPANSION: &str = "ui:nodegraph:node:expansionState";

// UsdNoodles' node metrics (its RenderConfig), at 0.36 of their size.
const TITLE_FONT: f32 = 17.0;
/// The size a node's name is drawn at when the view is zoomed out too far
/// for its title.
const OVERVIEW_FONT: f32 = 12.0;
const PIN_FONT: f32 = 13.0;
const TYPE_FONT: f32 = 9.5;
const MARGIN_H: f32 = 11.0;
const MARGIN_V: f32 = 7.0;
const PORT_WIDTH: f32 = 14.0;
const PIN_ROW: f32 = 31.0;
const TITLE: f32 = 35.0;
const SUBTITLE: f32 = 13.0;
const ROW_ICON: f32 = 23.0;
const MIN_WIDTH: f32 = 54.0;
const PIN_REACH: f32 = 9.0;
const COLUMN_GAP: f32 = 160.0;
const ROW_GAP: f32 = 70.0;
const MAP: (f32, f32) = (170.0, 110.0);
const LAYER: u32 = layers::EDITOR;

const BACK: Rgba = Rgba::new(0.075, 0.08, 0.09, 0.9);
const GRID: Rgba = Rgba::new(1.0, 1.0, 1.0, 0.035);
const BODY: Rgba = Rgba::new(0.15, 0.16, 0.18, 0.97);
const DIM: Rgba = Rgba::new(0.62, 0.64, 0.68, 1.0);
const ATTRIBUTE: Rgba = Rgba::new(0.31, 0.55, 0.86, 0.95);
const RELATIONSHIP: Rgba = Rgba::new(0.78, 0.24, 0.24, 0.95);
const PORT_ON: Rgba = Rgba::new(0.7, 0.8, 0.0, 1.0);
const PORT_OFF: Rgba = Rgba::new(0.235, 0.235, 0.235, 1.0);

/// What a row of a node is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowKind {
    /// A property outside any group.
    Plain,
    /// A group's header, its rows hidden.
    Folded,
    /// A group's header, its rows under it.
    Unfolded,
    /// A property under its group's header.
    Child,
}

/// One row of a node: a property, or the header of a namespace group. An
/// attribute has a port on both edges, a relationship one on the right.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    /// The pin's name: the property's without its direction namespace, or
    /// the group's for a header.
    pub name: String,
    /// What is drawn: a child's name without its group.
    pub label: String,
    /// An attribute's value type.
    pub type_name: String,
    /// Plain, header or child.
    pub kind: RowKind,
    /// The property; none for a header.
    pub property: Option<PathId>,
    /// A relationship rather than an attribute.
    pub relationship: bool,
    /// An `outputs:` attribute, labelled on the right.
    pub output: bool,
    /// Whether a wire ends at the left port.
    pub linked_in: bool,
    /// Whether a wire leaves the right port.
    pub linked_out: bool,
}

/// The direction namespace of a property name, and the name without it:
/// true for an output.
pub fn direction(name: &str) -> Option<(bool, &str)> {
    [
        ("inputs:", false),
        ("input:", false),
        ("in:", false),
        ("outputs:", true),
        ("output:", true),
        ("out:", true),
    ]
    .into_iter()
    .find_map(|(prefix, output)| {
        name.strip_prefix(prefix)
            .filter(|rest| !rest.is_empty())
            .map(|rest| (output, rest))
    })
}

/// The header a property's row is listed under.
fn group_of(name: &str) -> Option<String> {
    match direction(name) {
        Some((output, rest)) => Some(match rest.split_once(':') {
            Some((group, _)) => group.to_string(),
            None if output => "<output>".to_string(),
            None => "<input>".to_string(),
        }),
        None => name.split_once(':').map(|(group, _)| group.to_string()),
    }
}

/// A prim's properties in the order UsdNoodles lists them: the ones its
/// schemas declare, as its definition orders them, each group followed by
/// the authored properties that belong to it, then every other authored
/// property.
pub fn in_schema_order(listed: Vec<PropertyInfo>, schema: &[PathId]) -> Vec<PropertyInfo> {
    let mut slots: Vec<Option<PropertyInfo>> = listed.into_iter().map(Some).collect();
    let mut declared: Vec<PropertyInfo> = schema
        .iter()
        .filter_map(|path| {
            slots
                .iter_mut()
                .find(|slot| slot.as_ref().is_some_and(|p| p.path == *path))
                .and_then(Option::take)
        })
        .collect();
    let mut last: HashMap<String, usize> = HashMap::new();
    for (index, property) in declared.iter().enumerate() {
        if let Some(group) = group_of(&property.name) {
            last.insert(group, index);
        }
    }
    let mut joined: HashMap<usize, Vec<PropertyInfo>> = HashMap::new();
    let mut trailing = Vec::new();
    for property in slots.into_iter().flatten() {
        match group_of(&property.name).and_then(|group| last.get(&group)) {
            Some(index) => joined.entry(*index).or_default().push(property),
            None => trailing.push(property),
        }
    }
    let mut ordered = Vec::new();
    for (index, property) in declared.drain(..).enumerate() {
        ordered.push(property);
        ordered.extend(joined.remove(&index).unwrap_or_default());
    }
    ordered.extend(trailing);
    ordered
}

/// The rows of a prim's properties as UsdNoodles lists them, and the row
/// each property's wires end at: its own, or its group's header when that
/// is folded. Every property is a row but `ui:` editor attributes; an
/// attribute under a namespace sits one level under the namespace's
/// header, and `inputs:`/`outputs:` attributes under theirs.
pub fn rows_of(
    properties: &[PropertyInfo],
    folded: &dyn Fn(&str) -> bool,
) -> (Vec<Row>, HashMap<PathId, usize>) {
    struct Entry<'a> {
        output: bool,
        name: String,
        group: Option<String>,
        property: &'a PropertyInfo,
    }
    let mut entries: Vec<Entry> = Vec::new();
    for property in properties {
        let (output, name, group) = if property.relationship {
            let group = property.name.split_once(':').map(|(g, _)| g.to_string());
            (true, property.name.clone(), group)
        } else if let Some((output, rest)) = direction(&property.name) {
            let group = match rest.split_once(':') {
                Some((group, _)) => group,
                None if output => "outputs",
                None => "inputs",
            };
            (output, rest.to_string(), Some(group.to_string()))
        } else if property.name.starts_with("ui:") {
            continue;
        } else {
            let group = property.name.split_once(':').map(|(g, _)| g.to_string());
            (false, property.name.clone(), group)
        };
        // A relationship takes the row of an attribute of the same name.
        if let Some(same) = entries
            .iter_mut()
            .find(|e| e.output == output && e.name == name)
        {
            if property.relationship && !same.property.relationship {
                same.property = property;
            }
            continue;
        }
        entries.push(Entry {
            output,
            name,
            group,
            property,
        });
    }
    let mut rows: Vec<Row> = Vec::new();
    let mut ports = HashMap::new();
    let mut headers: HashMap<String, usize> = HashMap::new();
    for entry in entries {
        let row = Row {
            label: entry.name.clone(),
            name: entry.name,
            type_name: if entry.property.relationship {
                String::new()
            } else {
                entry.property.type_name.clone()
            },
            kind: RowKind::Plain,
            property: Some(entry.property.path),
            relationship: entry.property.relationship,
            output: entry.output,
            linked_in: false,
            linked_out: false,
        };
        let Some(group) = entry.group else {
            ports.insert(entry.property.path, rows.len());
            rows.push(row);
            continue;
        };
        let closed = folded(&group);
        let header = *headers.entry(group.clone()).or_insert_with(|| {
            rows.push(Row {
                name: group.clone(),
                label: group.clone(),
                type_name: String::new(),
                kind: if closed {
                    RowKind::Folded
                } else {
                    RowKind::Unfolded
                },
                property: None,
                relationship: false,
                output: false,
                linked_in: false,
                linked_out: false,
            });
            rows.len() - 1
        });
        if closed {
            ports.insert(entry.property.path, header);
            continue;
        }
        let prefix = format!("{group}:");
        ports.insert(entry.property.path, rows.len());
        rows.push(Row {
            label: row
                .name
                .strip_prefix(&prefix)
                .unwrap_or(&row.name)
                .to_string(),
            kind: RowKind::Child,
            ..row
        });
    }
    (rows, ports)
}

/// One node: a prim of the container.
#[derive(Clone, Debug)]
pub struct Node {
    /// The prim.
    pub prim: PrimInfo,
    /// Its path.
    pub path: String,
    /// Its rows, top to bottom.
    pub rows: Vec<Row>,
    /// The row each property's wires end at.
    pub ports: HashMap<PathId, usize>,
    /// Whether the title's caret has the rows put away.
    pub collapsed: bool,
    /// How wide its labels make it, in graph units.
    pub width: f32,
    /// Top-left corner, in graph units.
    pub at: Vec2,
    /// Whether the place is authored rather than laid out.
    pub placed: bool,
    /// Brought into this container's view from somewhere else in the
    /// stage, so its wires can be drawn here; its place is kept for the
    /// session and never authored.
    pub guest: bool,
    /// What it is to a class: `class` for one, `instance of NAME` for a
    /// prim that inherits one; empty for neither.
    pub note: String,
}

impl Node {
    fn title(&self) -> f32 {
        if self.subtitle().is_empty() {
            TITLE
        } else {
            TITLE + SUBTITLE
        }
    }

    fn size(&self) -> Vec2 {
        let rows = if self.collapsed { 0 } else { self.rows.len() };
        let foot = if rows > 0 { MARGIN_V } else { 0.0 };
        Vec2::new(self.width, self.title() + rows as f32 * PIN_ROW + foot)
    }

    fn rect(&self) -> Rect {
        let size = self.size();
        Rect::from_xywh(self.at.x, self.at.y, size.x, size.y)
    }

    /// A row's port on the left or right edge; the title's for no row or
    /// a collapsed node.
    fn port(&self, input: bool, row: Option<usize>) -> Vec2 {
        let x = if input {
            self.at.x
        } else {
            self.at.x + self.width
        };
        match row.filter(|_| !self.collapsed) {
            Some(row) => Vec2::new(x, self.at.y + self.title() + (row as f32 + 0.5) * PIN_ROW),
            None => Vec2::new(x, self.at.y + self.title() * 0.5),
        }
    }

    /// Where a relationship to the prim itself ends: the middle of the
    /// node's top, or of its bottom for a wire from below its middle, so
    /// the wire never loops over the node to reach it.
    fn top(&self, from: Vec2) -> (Vec2, bool) {
        let rect = self.rect();
        let x = self.at.x + self.width * 0.5;
        if from.y > (rect.min.y + rect.max.y) * 0.5 {
            (Vec2::new(x, rect.max.y), true)
        } else {
            (Vec2::new(x, rect.min.y), false)
        }
    }

    fn row_at(&self, g: Vec2) -> Option<usize> {
        if self.collapsed || g.y < self.at.y + self.title() {
            return None;
        }
        let row = ((g.y - self.at.y - self.title()) / PIN_ROW) as usize;
        (row < self.rows.len()).then_some(row)
    }

    /// The line under the title: the schema type, and for a guest where
    /// on the stage it lives; for a class or an instance of one, that.
    fn subtitle(&self) -> String {
        if self.guest {
            let home = self.path.rsplit_once('/').map_or("", |(home, _)| home);
            format!("{} in {}", self.prim.type_name, short(home))
        } else if self.note.is_empty() {
            self.prim.type_name.clone()
        } else if self.prim.type_name.is_empty() {
            self.note.clone()
        } else {
            format!("{}, {}", self.prim.type_name, self.note)
        }
    }

    /// Its title bar's colour: a class and its instances share one, so
    /// they read as the same thing.
    fn tint(&self) -> Rgba {
        if self.note.is_empty() || self.guest {
            header(&self.prim.type_name)
        } else {
            CLASS_TINT
        }
    }

    fn measure(&mut self) {
        let decor = TITLE_FONT * 2.0;
        let mut title = font::width(&self.prim.name, TITLE_FONT) + decor;
        if !self.subtitle().is_empty() {
            title = title.max(font::width(&self.subtitle(), TITLE_FONT * 0.65) + decor);
        }
        let (mut left, mut right) = (0.0_f32, 0.0_f32);
        for row in &self.rows {
            let mut wide = font::width(&row.label, PIN_FONT);
            if !row.type_name.is_empty() {
                wide = wide.max(font::width(&format!("({})", row.type_name), TYPE_FONT));
            }
            if row.kind == RowKind::Child {
                wide += PORT_WIDTH;
            }
            if row.output && !row.relationship {
                right = right.max(wide);
            } else {
                left = left.max(wide);
            }
        }
        // A collapsed node shows only its title, so it is only as wide as
        // that: its rows' labels would leave it wide and empty.
        let pins = if self.collapsed {
            0.0
        } else {
            PORT_WIDTH * 2.0 + left + right + ROW_ICON * 2.0 + MARGIN_H * 2.0
        };
        self.width = (title + MARGIN_H * 2.0).max(pins).max(MIN_WIDTH).ceil();
    }
}

/// A wire from a right port to a left port, or to a node's top.
#[derive(Clone, Debug, PartialEq)]
pub struct Wire {
    /// The node it leaves.
    pub from: usize,
    /// That node's row; none for something inside it.
    pub out: Option<usize>,
    /// The node it enters.
    pub to: usize,
    /// That node's row; none for the prim or something inside it.
    pub pin: Option<usize>,
    /// Ends on the node's top: a relationship to the prim.
    pub top: bool,
    /// A relationship target rather than a connection.
    pub relationship: bool,
    /// The property that holds the link.
    pub owner: PathId,
    /// What it points at.
    pub target: PathId,
}

#[derive(Clone, Debug)]
struct Stub {
    node: usize,
    pin: Option<usize>,
    right: bool,
    label: String,
    target: PathId,
    count: usize,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct PinRef {
    node: usize,
    pin: usize,
    input: bool,
}

#[derive(Clone, Debug)]
enum Drag {
    Pan {
        last: Vec2,
    },
    Move {
        last: Vec2,
        moved: bool,
    },
    Marquee {
        from: Vec2,
        to: Vec2,
        add: bool,
    },
    Wire {
        from: PinRef,
        at: Vec2,
        /// The input and target a wire was pulled off.
        detached: Option<(PathId, PathId)>,
        /// The view's pan and zoom when the wire was picked up.
        view: (Vec2, f32),
    },
    Map,
}

#[derive(Clone, Debug)]
struct Creating {
    field: TextField,
    /// Where the new node goes, in graph units.
    place: Vec2,
    /// Where the field is drawn.
    origin: Vec2,
    /// The field names a prim to bring in rather than a type to create.
    bring: bool,
    /// The prim whose new name the field holds, for a rename: it opens
    /// over the node's title holding the old name, all selected, so what
    /// is typed replaces it.
    rename: Option<PathId>,
}

impl Creating {
    /// How wide the field is drawn: a path wants more room than a type.
    fn width(&self) -> f32 {
        if self.bring {
            420.0
        } else {
            280.0
        }
    }
}

/// What is under a point.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Hit {
    Crumb(usize),
    Map,
    Pin(PinRef),
    Caret(usize),
    Header(usize, usize),
    Node(usize),
    Wire(usize),
}

/// The graph overlay.
pub struct Noodles {
    graph: Box<dyn NodeGraph>,
    container: Option<PathId>,
    crumbs: Vec<(String, Option<PathId>)>,
    nodes: Vec<Node>,
    wires: Vec<Wire>,
    stubs: Vec<Stub>,
    stamp: Option<(u64, Option<PathId>)>,
    /// Graph point at the area's top-left corner.
    pan: Vec2,
    /// Pixels per graph unit.
    scale: f32,
    views: HashMap<Option<PathId>, (Vec2, f32)>,
    frame_next: bool,
    /// The container was entered for the first time: a prim made from a
    /// class opens on the view its class was left at.
    opened: bool,
    started: bool,
    /// Folded groups, by prim and group name.
    folds: HashSet<(PathId, String)>,
    /// Nodes whose collapse was toggled here, over what is authored.
    collapsed: HashMap<PathId, bool>,
    /// Nodes already given their class's folds and collapse: a prim that
    /// inherits a class opens as tidy as the class was left, once.
    seeded: HashSet<PathId>,
    last_pin: Option<(PinRef, Instant)>,
    drag: Option<Drag>,
    wire_selected: Option<usize>,
    last_tap: Option<(PathId, Instant)>,
    pointer: Vec2,
    creating: Option<Creating>,
    note: Option<String>,
    followed: Option<PathId>,
    area: Rect,
    shown: bool,
    /// The container the layout last ran for.
    laid_for: Option<Option<PathId>>,
    /// Prims brought into each container's view, in the order they came.
    guests: HashMap<Option<PathId>, Vec<PathId>>,
    /// Where a brought-in prim sits in a container's view.
    guest_places: HashMap<(Option<PathId>, PathId), Vec2>,
    /// For each wire made by a drag, newest last, whether it could be
    /// followed on screen from start to end: `seen:` and the wire, or
    /// `unseen:`, the wire and why not.
    seen: Vec<String>,
}

/// The least zoom a wire is made at for its nodes and pins to read as
/// they were drawn to.
const READABLE_ZOOM: f32 = 1.0;

/// How the course videos draw a held pointer over the app's frames
/// (tutorial/tools/assemble.py), in screen px: an arrow this wide and
/// tall below and right of its tip, and a ring of this radius round the
/// tip while a button is down. A wire let go in a lesson is judged
/// against it, so the words of both its nodes stay readable.
const HELD_ARROW: (f32, f32) = (21.0, 31.0);
const HELD_RING: f32 = 22.0;

/// Whether a held pointer with its tip at `tip`, drawn as the course
/// videos draw it, hides any of `rect`, with a couple of px to spare.
fn hides(tip: Vec2, rect: Rect) -> bool {
    let spare = 2.0;
    let arrow = Rect {
        min: Vec2::new(tip.x - spare, tip.y - spare),
        max: Vec2::new(tip.x + HELD_ARROW.0 + spare, tip.y + HELD_ARROW.1 + spare),
    };
    let near = Vec2::new(
        tip.x.clamp(rect.min.x, rect.max.x),
        tip.y.clamp(rect.min.y, rect.max.y),
    );
    near.distance(tip) <= HELD_RING + spare || cut(arrow, rect).is_some()
}

/// Where a node's title words go on screen: its name after the caret
/// and icon, and the line under it on the right.
struct TitleWords {
    name: String,
    name_at: Vec2,
    kind: String,
    kind_at: Vec2,
    size: f32,
}

impl TitleWords {
    /// The boxes the words fill on screen.
    fn rects(&self) -> Vec<Rect> {
        let mut rects = vec![Rect::from_xywh(
            self.name_at.x,
            self.name_at.y,
            font::width(&self.name, self.size),
            self.size * 1.2,
        )];
        if !self.kind.is_empty() && self.size * 0.65 >= 6.0 {
            let small = self.size * 0.65;
            rects.push(Rect::from_xywh(
                self.kind_at.x,
                self.kind_at.y,
                font::width(&self.kind, small),
                small * 1.2,
            ));
        }
        rects
    }
}

fn add(a: Vec2, b: Vec2) -> Vec2 {
    Vec2::new(a.x + b.x, a.y + b.y)
}

fn fade(colour: Rgba, by: f32) -> Rgba {
    Rgba::new(colour.r, colour.g, colour.b, colour.a * by)
}

/// The two numbers of an authored place, as the scene prints a `float2`.
pub fn parse_place(text: &str) -> Option<Vec2> {
    let mut numbers = text
        .split(|c: char| !(c.is_ascii_digit() || matches!(c, '.' | '-' | '+' | 'e' | 'E')))
        .filter(|word| !word.is_empty())
        .map(str::parse::<f32>);
    match (numbers.next(), numbers.next(), numbers.next()) {
        (Some(Ok(x)), Some(Ok(y)), None) => Some(Vec2::new(x, y)),
        _ => None,
    }
}

/// The title bar of a class, and of a prim that inherits one: teal.
const CLASS_TINT: Rgba = Rgba::new(0.16, 0.52, 0.52, 0.97);

/// A header colour for a prim type: rig types by what they do, the rest
/// grey.
fn header(type_name: &str) -> Rgba {
    let name = type_name.to_ascii_lowercase();
    let (r, g, b) = if name.contains("control") {
        (0.72, 0.58, 0.2)
    } else if name.contains("solver") || name.contains("constraint") {
        (0.25, 0.5, 0.72)
    } else if name.contains("joint") || name.contains("skel") {
        (0.3, 0.58, 0.42)
    } else if name.contains("deform") || name.contains("skin") || name.contains("shape") {
        (0.58, 0.36, 0.66)
    } else if name.contains("rig") {
        (0.8, 0.45, 0.55)
    } else if name.contains("mesh") || name.contains("geom") {
        (0.4, 0.44, 0.62)
    } else {
        (0.34, 0.36, 0.4)
    };
    Rgba::new(r, g, b, 0.97)
}

fn curve(from: Vec2, to: Vec2) -> Vec<Vec2> {
    let reach = ((to.x - from.x).abs() * 0.5).max(30.0);
    let (a, b) = (
        Vec2::new(from.x + reach, from.y),
        Vec2::new(to.x - reach, to.y),
    );
    (0..=18)
        .map(|i| {
            let t = i as f32 / 18.0;
            let u = 1.0 - t;
            let w = [u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t];
            Vec2::new(
                w[0] * from.x + w[1] * a.x + w[2] * b.x + w[3] * to.x,
                w[0] * from.y + w[1] * a.y + w[2] * b.y + w[3] * to.y,
            )
        })
        .collect()
}

/// A wire that comes down onto a node's top, or up onto its bottom.
fn drop_curve(from: Vec2, to: Vec2, up: bool) -> Vec<Vec2> {
    let reach = (from.distance(to) * 0.4).max(30.0);
    let (a, b) = (
        Vec2::new(from.x + reach, from.y),
        Vec2::new(to.x, if up { to.y + reach } else { to.y - reach }),
    );
    (0..=18)
        .map(|i| {
            let t = i as f32 / 18.0;
            let u = 1.0 - t;
            let w = [u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t];
            Vec2::new(
                w[0] * from.x + w[1] * a.x + w[2] * b.x + w[3] * to.x,
                w[0] * from.y + w[1] * a.y + w[2] * b.y + w[3] * to.y,
            )
        })
        .collect()
}

/// A fold caret: pointing right when shut, down when open.
fn caret(list: &mut DrawList, at: Vec2, size: f32, shut: bool, colour: Rgba, layer: u32) {
    let half = size * 0.5;
    let points = if shut {
        [
            Vec2::new(at.x, at.y - half),
            Vec2::new(at.x + size * 0.8, at.y),
            Vec2::new(at.x, at.y + half),
        ]
    } else {
        [
            Vec2::new(at.x, at.y - half * 0.8),
            Vec2::new(at.x + size, at.y - half * 0.8),
            Vec2::new(at.x + half, at.y + half * 0.8),
        ]
    };
    list.polygon(&points, colour, theme::NONE, layer);
}

/// The part of `rect` inside `area`, if any.
fn cut(rect: Rect, area: Rect) -> Option<Rect> {
    let cut = Rect {
        min: Vec2::new(rect.min.x.max(area.min.x), rect.min.y.max(area.min.y)),
        max: Vec2::new(rect.max.x.min(area.max.x), rect.max.y.min(area.max.y)),
    };
    (cut.min.x < cut.max.x && cut.min.y < cut.max.y).then_some(cut)
}

/// The stretches of a line whose points are inside `area`.
fn runs_inside(points: &[Vec2], area: Rect) -> Vec<Vec<Vec2>> {
    let mut runs = Vec::new();
    let mut run: Vec<Vec2> = Vec::new();
    for point in points {
        if area.contains(*point) {
            run.push(*point);
        } else if run.len() > 1 {
            runs.push(std::mem::take(&mut run));
        } else {
            run.clear();
        }
    }
    if run.len() > 1 {
        runs.push(run);
    }
    runs
}

fn near_line(points: &[Vec2], point: Vec2, within: f32) -> bool {
    points.windows(2).any(|pair| {
        let (a, b) = (pair[0], pair[1]);
        let (dx, dy) = (b.x - a.x, b.y - a.y);
        let length = dx * dx + dy * dy;
        let t = if length > 0.0 {
            (((point.x - a.x) * dx + (point.y - a.y) * dy) / length).clamp(0.0, 1.0)
        } else {
            0.0
        };
        Vec2::new(a.x + dx * t, a.y + dy * t).distance(point) <= within
    })
}

/// The prim type a word asks for: the one it names, ignoring case, else
/// the first that starts with it, else the first that holds it, as the
/// type-ahead suggests them.
fn type_for(types: &[String], word: &str) -> Option<String> {
    let word = word.to_lowercase();
    if word.is_empty() {
        return None;
    }
    let lowered: Vec<String> = types.iter().map(|t| t.to_lowercase()).collect();
    // usdRig's types all start RigExec, so the word a rigger says is the
    // rest: `Control`, `ParentConstraint`, `Root`.
    let bare = |t: &String| t.strip_prefix("rigexec").unwrap_or(t).to_string();
    let found = lowered
        .iter()
        .position(|t| *t == word)
        .or_else(|| lowered.iter().position(|t| bare(t) == word))
        .or_else(|| lowered.iter().position(|t| t.starts_with(&word)))
        .or_else(|| lowered.iter().position(|t| bare(t).starts_with(&word)))
        .or_else(|| lowered.iter().position(|t| t.contains(&word)))?;
    Some(types[found].clone())
}

/// The path that a typed name brings in: the whole path, or else the prim
/// whose own name it is, nearest the root, so `Elbow` is the joint and not
/// a prim under it.
fn named<'a>(paths: &'a [String], wanted: &str) -> Option<&'a String> {
    let leaf = |p: &String| p.rsplit('/').next().unwrap_or("").to_lowercase();
    paths.iter().find(|p| p.as_str() == wanted).or_else(|| {
        paths
            .iter()
            .filter(|p| leaf(p) == wanted.to_lowercase())
            .min_by_key(|p| p.matches('/').count())
    })
}

/// Whether a name can be a prim's: a letter or `_`, then letters, digits
/// and `_`.
fn prim_name(name: &str) -> bool {
    let mut chars = name.chars();
    chars
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

fn leaf(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// The class a prim inherits, by path: the first inherit it authors whose
/// target is a class on the stage.
fn inherited_class(scene: &mut dyn Scene, prim: &PrimInfo) -> Option<String> {
    if !prim.arcs {
        return None;
    }
    scene
        .arcs(prim.path)
        .into_iter()
        .filter(|arc| arc.kind == ArcKind::Inherit && arc.arm != ArcArm::Delete)
        .map(|arc| arc.target)
        .find(|target| {
            target.starts_with('/')
                && scene
                    .path_id(target)
                    .ok()
                    .and_then(|id| scene.prim_info(id))
                    .is_some_and(|info| info.class)
        })
}

/// The prim in a class that `path` is made from, when `path` is a prim
/// that inherits the class or one under it: the class's prim at the same
/// place.
fn class_twin(scene: &mut dyn Scene, path: &str) -> Option<PathId> {
    let mut at = path.len();
    loop {
        let home = &path[..at];
        if home.is_empty() {
            return None;
        }
        let info = scene.path_id(home).ok().and_then(|id| scene.prim_info(id));
        if let Some(class) = info.and_then(|info| inherited_class(scene, &info)) {
            let twin = format!("{class}{}", &path[at..]);
            return scene.path_id(&twin).ok().filter(|_| twin != path);
        }
        at = home.rfind('/')?;
    }
}

/// The classes on the stage a new prim can be made from: their names and
/// paths, outermost classes only.
fn classes(scene: &mut dyn Scene) -> Vec<(String, String)> {
    let listed = scene.arc_targets("", true).unwrap_or_default();
    let mut out: Vec<(String, String)> = Vec::new();
    for path in &listed {
        let outer = path
            .rsplit_once('/')
            .is_none_or(|(parent, _)| !listed.iter().any(|p| p == parent));
        let real = scene
            .path_id(path)
            .ok()
            .and_then(|id| scene.prim_info(id))
            .is_some_and(|info| info.class);
        if outer && real && !out.iter().any(|(name, _)| name == leaf(path)) {
            out.push((leaf(path).to_string(), path.clone()));
        }
    }
    out
}

fn short(path: &str) -> String {
    let mut parts: Vec<&str> = path.rsplitn(3, '/').collect();
    parts.truncate(2);
    parts.reverse();
    parts.join("/")
}

impl Noodles {
    /// The overlay over a graph model.
    pub fn new(graph: Box<dyn NodeGraph>) -> Noodles {
        Noodles {
            graph,
            container: None,
            crumbs: Vec::new(),
            nodes: Vec::new(),
            wires: Vec::new(),
            stubs: Vec::new(),
            stamp: None,
            pan: Vec2::new(0.0, 0.0),
            scale: 1.0,
            views: HashMap::new(),
            frame_next: true,
            opened: false,
            started: false,
            laid_for: None,
            folds: HashSet::new(),
            collapsed: HashMap::new(),
            seeded: HashSet::new(),
            last_pin: None,
            drag: None,
            wire_selected: None,
            last_tap: None,
            pointer: Vec2::new(0.0, 0.0),
            creating: None,
            note: None,
            followed: None,
            area: Rect::from_xywh(0.0, 0.0, 0.0, 0.0),
            shown: false,
            guests: HashMap::new(),
            guest_places: HashMap::new(),
            seen: Vec::new(),
        }
    }

    /// The nodes, in namespace order.
    pub fn nodes(&self) -> &[Node] {
        &self.nodes
    }

    /// The wires between the nodes.
    pub fn wires(&self) -> &[Wire] {
        &self.wires
    }

    /// Node count, for tests and the status corner.
    pub fn node_count(&self) -> usize {
        self.nodes.len()
    }

    /// The prim whose children are the nodes; `None` is the stage's root.
    pub fn container(&self) -> Option<PathId> {
        self.container
    }

    fn to_screen(&self, g: Vec2) -> Vec2 {
        Vec2::new(
            self.area.min.x + (g.x - self.pan.x) * self.scale,
            self.area.min.y + (g.y - self.pan.y) * self.scale,
        )
    }

    fn to_graph(&self, p: Vec2) -> Vec2 {
        Vec2::new(
            (p.x - self.area.min.x) / self.scale + self.pan.x,
            (p.y - self.area.min.y) / self.scale + self.pan.y,
        )
    }

    fn screen_rect(&self, rect: Rect) -> Rect {
        let min = self.to_screen(rect.min);
        Rect::from_xywh(
            min.x,
            min.y,
            rect.width() * self.scale,
            rect.height() * self.scale,
        )
    }

    fn go(&mut self, container: Option<PathId>) {
        if container == self.container && self.started {
            return;
        }
        self.views.insert(self.container, (self.pan, self.scale));
        self.container = container;
        self.stamp = None;
        self.wire_selected = None;
        self.drag = None;
        match self.views.get(&container) {
            Some((pan, scale)) => {
                self.pan = *pan;
                self.scale = *scale;
                self.frame_next = false;
                self.opened = false;
            }
            None => {
                self.frame_next = true;
                self.opened = true;
            }
        }
    }

    fn parent_of(scene: &mut dyn Scene, prim: PathId) -> Option<PathId> {
        let path = scene.path_text(prim).ok()?;
        let (parent, _) = path.rsplit_once('/')?;
        if parent.is_empty() {
            None
        } else {
            scene.path_id(parent).ok()
        }
    }

    fn read_crumbs(&mut self, scene: &mut dyn Scene) {
        self.crumbs = vec![("/".to_string(), None)];
        let Some(path) = self.container.and_then(|c| scene.path_text(c).ok()) else {
            return;
        };
        let mut so_far = String::new();
        for name in path.split('/').filter(|n| !n.is_empty()) {
            so_far.push('/');
            so_far.push_str(name);
            let id = scene.path_id(&so_far).ok();
            self.crumbs.push((name.to_string(), id));
        }
    }

    /// Reads the container's children, their pins and their wires.
    fn rebuild(&mut self, scene: &mut dyn Scene) -> Result<()> {
        self.read_crumbs(scene);
        self.wires.clear();
        self.stubs.clear();
        let mut nodes: Vec<Node> = Vec::new();
        let mut links = Vec::new();
        let mut prims: Vec<(PrimInfo, bool)> = scene
            .prim_children(self.container)
            .into_iter()
            .map(|prim| (prim, false))
            .collect();
        // Prims brought in from elsewhere follow the container's own, once
        // each, while they are still on the stage.
        for guest in self
            .guests
            .get(&self.container)
            .cloned()
            .unwrap_or_default()
        {
            if prims.iter().all(|(prim, _)| prim.path != guest) {
                if let Some(prim) = scene.prim_info(guest) {
                    prims.push((prim, true));
                }
            }
        }
        let in_class = self
            .container
            .and_then(|c| scene.prim_info(c))
            .is_some_and(|c| c.class);
        for (prim, guest) in prims {
            let path = scene.path_text(prim.path)?;
            let note = if guest {
                String::new()
            } else if prim.class && !in_class {
                "class".to_string()
            } else {
                inherited_class(scene, &prim)
                    .map(|class| format!("instance of {}", leaf(&class)))
                    .unwrap_or_default()
            };
            if !guest && self.seeded.insert(prim.path) {
                self.seed(scene, prim.path, &path);
            }
            let schema = scene.schema_properties(prim.path);
            let listed = in_schema_order(scene.properties(prim.path), &schema);
            // A guest's authored place is for the graph of its own
            // container; here it sits where it was put this session.
            let mut place = if guest {
                self.guest_places.get(&(self.container, prim.path)).copied()
            } else {
                None
            };
            let mut closed = false;
            for property in &listed {
                if property.name == POSITION {
                    if !guest {
                        place = parse_place(&property.value);
                    }
                } else if property.name == EXPANSION {
                    closed =
                        property.value.contains("closed") || property.value.contains("minimized");
                }
            }
            let folds = &self.folds;
            let (rows, ports) = rows_of(&listed, &|group| {
                folds.contains(&(prim.path, group.to_string()))
            });
            for property in &listed {
                if property.links > 0 && ports.contains_key(&property.path) {
                    links.push((
                        nodes.len(),
                        property.path,
                        property.relationship,
                        direction(&property.name).map(|(output, _)| output),
                        scene.property_links(property.path),
                    ));
                }
            }
            nodes.push(Node {
                collapsed: self.collapsed.get(&prim.path).copied().unwrap_or(closed),
                prim,
                path,
                rows,
                ports,
                width: MIN_WIDTH,
                at: place.unwrap_or(Vec2::new(0.0, 0.0)),
                placed: place.is_some(),
                guest,
                note,
            });
        }
        for (node, owner, relationship, hint, targets) in links {
            let own = nodes[node].ports.get(&owner).copied();
            for target in targets {
                let text = scene.path_text(target)?;
                let (prim, property) = match text.split_once('.') {
                    Some((prim, property)) => (prim, Some(property)),
                    None => (text.as_str(), None),
                };
                // The deepest node that holds the target takes it, so a prim
                // brought in from under another node gets its own wires.
                let found = nodes
                    .iter()
                    .enumerate()
                    .filter(|(_, other)| {
                        prim == other.path
                            || prim
                                .strip_prefix(other.path.as_str())
                                .is_some_and(|rest| rest.starts_with('/'))
                    })
                    .max_by_key(|(_, other)| other.path.len())
                    .map(|(index, _)| index);
                let Some(other) = found.filter(|other| *other != node) else {
                    // Several targets elsewhere share one stub.
                    let again = self
                        .stubs
                        .iter_mut()
                        .find(|stub| stub.node == node && stub.pin == own && own.is_some());
                    if let (None, Some(stub)) = (found, again) {
                        stub.count += 1;
                        stub.label = format!("{} elsewhere", stub.count);
                    } else if found.is_none() {
                        self.stubs.push(Stub {
                            count: 1,
                            node,
                            pin: own,
                            right: relationship,
                            label: short(&text),
                            target,
                        });
                    }
                    continue;
                };
                let direct = prim == nodes[other].path;
                let mut far = match (direct, property) {
                    (true, Some(_)) => nodes[other].ports.get(&target).copied(),
                    _ => None,
                };
                if relationship {
                    // A relationship leaves its row and ends at the
                    // property it names, or on the top of the prim.
                    let top = !far.is_some_and(|row| !nodes[other].rows[row].relationship);
                    self.wires.push(Wire {
                        from: node,
                        out: own,
                        to: other,
                        pin: far.filter(|_| !top),
                        top,
                        relationship,
                        owner,
                        target,
                    });
                    continue;
                }
                // The end of a connection is a row whether or not the
                // prim lists the property.
                if let (None, true, Some(name)) = (far, direct, property) {
                    let rows = &mut nodes[other].rows;
                    rows.push(Row {
                        name: name.to_string(),
                        label: name.to_string(),
                        type_name: String::new(),
                        kind: RowKind::Plain,
                        property: Some(target),
                        relationship: false,
                        output: false,
                        linked_in: false,
                        linked_out: false,
                    });
                    far = Some(rows.len() - 1);
                    let last = rows.len() - 1;
                    nodes[other].ports.insert(target, last);
                }
                // An input reads what it is connected to; any other
                // attribute drives an input it names and reads the rest.
                let names_input = property
                    .and_then(direction)
                    .is_some_and(|(output, _)| !output);
                let reads = hint == Some(false) || !names_input;
                let (from, out, to, pin) = if reads {
                    (other, far, node, own)
                } else {
                    (node, own, other, far)
                };
                self.wires.push(Wire {
                    from,
                    out,
                    to,
                    pin,
                    top: false,
                    relationship,
                    owner,
                    target,
                });
            }
        }
        for wire in &self.wires {
            if let Some(row) = wire.out {
                nodes[wire.from].rows[row].linked_out = true;
            }
            if let Some(row) = wire.pin {
                nodes[wire.to].rows[row].linked_in = true;
            }
        }
        for stub in &self.stubs {
            if let Some(row) = stub.pin {
                let row = &mut nodes[stub.node].rows[row];
                if stub.right {
                    row.linked_out = true;
                } else {
                    row.linked_in = true;
                }
            }
        }
        for node in &mut nodes {
            node.measure();
        }
        // A node the layout placed stays where it was while its container
        // is shown, whatever is added beside it.
        let kept: HashMap<PathId, Vec2> = if self.laid_for == Some(self.container) {
            self.nodes
                .iter()
                .filter(|node| !node.placed)
                .map(|node| (node.prim.path, node.at))
                .collect()
        } else {
            HashMap::new()
        };
        self.nodes = nodes;
        self.layout()?;
        for node in &mut self.nodes {
            if let (false, Some(at)) = (node.placed, kept.get(&node.prim.path)) {
                node.at = *at;
            }
        }
        if !kept.is_empty() {
            self.clear_new_nodes(&kept);
        }
        self.laid_for = Some(self.container);
        if self.wire_selected.is_some_and(|w| w >= self.wires.len()) {
            self.wire_selected = None;
        }
        Ok(())
    }

    /// The layout placed a new node as if every node moved, but the kept
    /// ones went back where they were: a new node that lands on one of them
    /// moves down until it covers none, so each can be seen and wired.
    /// Gives a node of a prim that inherits a class what its twin in the
    /// class has here: the caret's collapse and the folded groups, unless
    /// the node has its own.
    fn seed(&mut self, scene: &mut dyn Scene, prim: PathId, path: &str) {
        let Some(twin) = class_twin(scene, path) else {
            return;
        };
        if !self.collapsed.contains_key(&prim) {
            if let Some(shut) = self.collapsed.get(&twin).copied() {
                self.collapsed.insert(prim, shut);
            }
        }
        let groups: Vec<String> = self
            .folds
            .iter()
            .filter(|(p, _)| *p == twin)
            .map(|(_, group)| group.clone())
            .collect();
        for group in groups {
            self.folds.insert((prim, group));
        }
    }

    fn clear_new_nodes(&mut self, kept: &HashMap<PathId, Vec2>) {
        let overlaps = |a: &Rect, b: &Rect| {
            a.min.x < b.max.x && b.min.x < a.max.x && a.min.y < b.max.y && b.min.y < a.max.y
        };
        let mut settled: Vec<Rect> = self
            .nodes
            .iter()
            .filter(|node| node.placed || kept.contains_key(&node.prim.path))
            .map(Node::rect)
            .collect();
        for index in 0..self.nodes.len() {
            let node = &self.nodes[index];
            if node.placed || kept.contains_key(&node.prim.path) {
                continue;
            }
            let mut rect = node.rect();
            while let Some(below) = settled
                .iter()
                .filter(|other| overlaps(&rect, other))
                .map(|other| other.max.y)
                .reduce(f32::max)
            {
                let down = below + ROW_GAP - rect.min.y;
                rect.min.y += down;
                rect.max.y += down;
            }
            self.nodes[index].at = rect.min;
            settled.push(rect);
        }
    }

    /// Places the nodes that have no authored place: columns from the
    /// graph's layering, sources left and sinks right, stacked by height.
    fn layout(&mut self) -> Result<()> {
        if self.nodes.iter().all(|node| node.placed) {
            return Ok(());
        }
        self.graph.clear();
        // The layout knows a pin by its row.
        let pin = |row: Option<usize>| row.map_or("node".to_string(), |row| row.to_string());
        let pins = |node: &Node| -> Vec<String> {
            (0..node.rows.len())
                .map(|row| row.to_string())
                .chain(["node".to_string()])
                .collect()
        };
        let wide = self
            .nodes
            .iter()
            .map(|node| node.width)
            .fold(MIN_WIDTH, f32::max);
        for node in &self.nodes {
            let size = node.size();
            self.graph.set_node(&NodeSpec {
                id: node.path.clone(),
                type_name: node.prim.type_name.clone(),
                inputs: pins(node),
                outputs: pins(node),
                size: (size.x, size.y),
            })?;
        }
        for wire in &self.wires {
            let (from, to) = (&self.nodes[wire.from], &self.nodes[wire.to]);
            // A link the layout cannot take (a repeat, a cycle) only costs
            // the node its column.
            let _ = self.graph.add_link(&Link {
                source: from.path.clone(),
                source_pin: pin(wire.out),
                target: to.path.clone(),
                target_pin: pin(wire.pin),
                relationship: wire.relationship,
            });
        }
        self.graph.layout()?;
        let mut spots = Vec::new();
        for (index, node) in self.nodes.iter().enumerate() {
            let (x, y) = self.graph.position(&node.path)?;
            spots.push((x, y, index));
        }
        // Columns follow the wires: a node sits right of what is wired into
        // it, so a wire runs left to right. A cycle stops at the last column.
        let count = self.nodes.len();
        let mut layer = vec![0_usize; count];
        for _ in 0..count {
            for wire in &self.wires {
                if layer[wire.to] <= layer[wire.from] && layer[wire.from] + 1 < count {
                    layer[wire.to] = layer[wire.from] + 1;
                }
            }
        }
        if !self.wires.is_empty() {
            for spot in &mut spots {
                spot.0 = layer[spot.2] as f64;
            }
        }
        spots.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        let linked: HashSet<usize> = self
            .wires
            .iter()
            .flat_map(|wire| [wire.from, wire.to])
            .collect();
        let (mut column, mut last_x, mut y) = (0.0_f32, f64::NAN, 0.0_f32);
        let mut loose = Vec::new();
        for (x, _, index) in spots {
            if !linked.contains(&index) && !self.wires.is_empty() {
                loose.push(index);
                continue;
            }
            if x != last_x {
                if !last_x.is_nan() {
                    column += wide + COLUMN_GAP;
                }
                last_x = x;
                y = 0.0;
            }
            // Unwired nodes of an unwired container wrap into a block.
            if self.wires.is_empty() && y > 900.0 {
                column += wide + COLUMN_GAP * 0.5;
                y = 0.0;
            }
            let height = self.nodes[index].size().y;
            if !self.nodes[index].placed {
                self.nodes[index].at = Vec2::new(column, y);
            }
            y += height + ROW_GAP;
        }
        // Nodes nothing is wired to sit in rows under the wired ones.
        let floor = self
            .nodes
            .iter()
            .enumerate()
            .filter(|(index, _)| linked.contains(index))
            .map(|(_, node)| node.rect().max.y)
            .fold(0.0_f32, f32::max)
            + ROW_GAP * 2.0;
        let (mut x, mut y, mut tall) = (0.0_f32, floor, 0.0_f32);
        for index in loose {
            let size = self.nodes[index].size();
            if x > 0.0 && x + size.x > 6.0 * (wide + COLUMN_GAP * 0.5) {
                x = 0.0;
                y += tall + ROW_GAP;
                tall = 0.0;
            }
            if !self.nodes[index].placed {
                self.nodes[index].at = Vec2::new(x, y);
            }
            x += size.x + COLUMN_GAP * 0.5;
            tall = tall.max(size.y);
        }
        Ok(())
    }

    fn bounds(&self, only: Option<&[PathId]>) -> Option<Rect> {
        let mut found: Option<Rect> = None;
        for node in &self.nodes {
            if only.is_some_and(|only| !only.contains(&node.prim.path)) {
                continue;
            }
            let rect = node.rect();
            found = Some(match found {
                None => rect,
                Some(all) => Rect {
                    min: Vec2::new(all.min.x.min(rect.min.x), all.min.y.min(rect.min.y)),
                    max: Vec2::new(all.max.x.max(rect.max.x), all.max.y.max(rect.max.y)),
                },
            });
        }
        found
    }

    fn frame(&mut self, only: Option<&[PathId]>) {
        let Some(bounds) = self.bounds(only).or_else(|| self.bounds(None)) else {
            // An empty container opens at 100%, or at the closer zoom the
            // view had: entering a node to build inside it keeps what is
            // made there as easy to read as what was left outside.
            self.scale = self.scale.clamp(1.0, 3.0);
            self.pan = Vec2::new(-40.0 / self.scale, -60.0 / self.scale);
            return;
        };
        let (w, h) = (
            (self.area.width() - 80.0).max(50.0),
            (self.area.height() - 140.0).max(50.0),
        );
        self.scale = (w / bounds.width().max(1.0))
            .min(h / bounds.height().max(1.0))
            .clamp(0.08, 1.0);
        self.pan = Vec2::new(
            bounds.min.x - (self.area.width() / self.scale - bounds.width()) * 0.5,
            bounds.min.y - (self.area.height() / self.scale - bounds.height()) * 0.5,
        );
    }

    fn zoom_about(&mut self, point: Vec2, by: f32) {
        let before = self.to_graph(point);
        self.scale = (self.scale * by).clamp(0.05, 3.0);
        let after = self.to_graph(point);
        self.pan = Vec2::new(
            self.pan.x + before.x - after.x,
            self.pan.y + before.y - after.y,
        );
    }

    fn map_rect(&self) -> Rect {
        Rect::from_xywh(
            self.area.max.x - MAP.0 - 12.0,
            self.area.max.y - MAP.1 - 12.0,
            MAP.0,
            MAP.1,
        )
    }

    /// The graph rectangle the minimap shows, and its pixels per unit.
    fn map_view(&self) -> Option<(Rect, f32)> {
        let bounds = self.bounds(None)?;
        let scale = ((MAP.0 - 12.0) / bounds.width().max(1.0))
            .min((MAP.1 - 12.0) / bounds.height().max(1.0));
        Some((bounds, scale))
    }

    fn map_centre_on(&mut self, point: Vec2) {
        let Some((bounds, scale)) = self.map_view() else {
            return;
        };
        let map = self.map_rect();
        let g = Vec2::new(
            bounds.min.x + (point.x - map.min.x - 6.0) / scale,
            bounds.min.y + (point.y - map.min.y - 6.0) / scale,
        );
        self.pan = Vec2::new(
            g.x - self.area.width() / self.scale * 0.5,
            g.y - self.area.height() / self.scale * 0.5,
        );
    }

    fn crumb_rects(&self) -> Vec<Rect> {
        let mut x = self.area.min.x + 14.0;
        self.crumbs
            .iter()
            .map(|(name, _)| {
                let width = font::width(name, 13.0) + 16.0;
                let rect = Rect::from_xywh(x, self.area.min.y + 12.0, width, 24.0);
                x += width + 14.0;
                rect
            })
            .collect()
    }

    fn wire_points(&self, wire: &Wire) -> Vec<Vec2> {
        let start = self.nodes[wire.from].port(false, wire.out);
        let from = self.to_screen(start);
        if wire.top {
            let (end, up) = self.nodes[wire.to].top(start);
            drop_curve(from, self.to_screen(end), up)
        } else {
            curve(
                from,
                self.to_screen(self.nodes[wire.to].port(true, wire.pin)),
            )
        }
    }

    /// The port nearest a point, of the topmost node with one in reach.
    fn pin_at(&self, point: Vec2) -> Option<PinRef> {
        let reach = (PIN_REACH * self.scale).max(7.0);
        for (index, node) in self.nodes.iter().enumerate().rev() {
            if node.collapsed {
                continue;
            }
            let mut best: Option<(f32, PinRef)> = None;
            for (pin, row) in node.rows.iter().enumerate() {
                if row.kind == RowKind::Unfolded {
                    continue;
                }
                for input in [true, false] {
                    if input && row.relationship {
                        continue;
                    }
                    let far = self.to_screen(node.port(input, Some(pin))).distance(point);
                    if far <= reach && !best.is_some_and(|(nearest, _)| far >= nearest) {
                        best = Some((
                            far,
                            PinRef {
                                node: index,
                                pin,
                                input,
                            },
                        ));
                    }
                }
            }
            if let Some((_, pin)) = best {
                return Some(pin);
            }
        }
        None
    }

    /// The port of the row under a point in the outer tenth of its node,
    /// where a wire starts or ends whether or not the port is drawn.
    fn edge_port(&self, point: Vec2) -> Option<PinRef> {
        let g = self.to_graph(point);
        let index = self
            .nodes
            .iter()
            .rposition(|node| node.rect().contains(g))?;
        let node = &self.nodes[index];
        let pin = node.row_at(g)?;
        let row = &node.rows[pin];
        let band = node.width * 0.1;
        let input = if g.x <= node.at.x + band {
            true
        } else if g.x >= node.at.x + node.width - band {
            false
        } else {
            return None;
        };
        if row.kind == RowKind::Unfolded || (input && row.relationship) {
            return None;
        }
        Some(PinRef {
            node: index,
            pin,
            input,
        })
    }

    fn hit(&self, point: Vec2) -> Option<Hit> {
        if let Some(crumb) = self.crumb_rects().iter().position(|r| r.contains(point)) {
            return Some(Hit::Crumb(crumb));
        }
        if !self.nodes.is_empty() && self.map_rect().contains(point) {
            return Some(Hit::Map);
        }
        if let Some(pin) = self.pin_at(point) {
            return Some(Hit::Pin(pin));
        }
        let g = self.to_graph(point);
        if let Some(index) = self.nodes.iter().rposition(|node| node.rect().contains(g)) {
            let node = &self.nodes[index];
            if g.y < node.at.y + node.title() && g.x < node.at.x + MARGIN_H + TITLE_FONT * 0.75 {
                return Some(Hit::Caret(index));
            }
            if let Some(row) = node.row_at(g) {
                if matches!(node.rows[row].kind, RowKind::Folded | RowKind::Unfolded) {
                    return Some(Hit::Header(index, row));
                }
            }
            return Some(Hit::Node(index));
        }
        self.wires
            .iter()
            .position(|wire| near_line(&self.wire_points(wire), point, 6.0))
            .map(Hit::Wire)
    }

    fn apply(&mut self, ctx: &mut ToolContext<'_>, label: String, commands: Vec<Command>) {
        if commands.is_empty() {
            return;
        }
        match ctx.scene.apply(&Transaction {
            label: label.clone(),
            commands,
        }) {
            Ok(_) => {
                ctx.session.history.record(label);
                self.note = None;
            }
            Err(error) => self.note = Some(error.to_string()),
        }
        self.stamp = None;
    }

    fn place_commands(
        scene: &mut dyn Scene,
        prim: PathId,
        path: &str,
        placed: bool,
        at: Vec2,
    ) -> Result<Vec<Command>> {
        let mut commands = Vec::new();
        if !placed {
            commands.push(Command::CreateAttribute {
                prim,
                name: POSITION.to_string(),
                type_name: "float2".to_string(),
            });
        }
        commands.push(Command::SetValues {
            attribute: scene.path_id(&format!("{path}.{POSITION}"))?,
            time: f64::NAN,
            values: vec![at.x.round() as f64, at.y.round() as f64],
        });
        Ok(commands)
    }

    fn commit_places(&mut self, ctx: &mut ToolContext<'_>, label: &str, all: bool) -> Result<()> {
        let selected = ctx.session.selection.items().to_vec();
        let mut commands = Vec::new();
        for node in &self.nodes {
            if !(all || selected.contains(&node.prim.path)) {
                continue;
            }
            if node.guest {
                // A guest's place belongs to this view, not to its prim.
                self.guest_places
                    .insert((self.container, node.prim.path), node.at);
            } else {
                commands.extend(Self::place_commands(
                    ctx.scene,
                    node.prim.path,
                    &node.path,
                    node.placed,
                    node.at,
                )?);
            }
        }
        if commands.is_empty() {
            self.stamp = None;
        } else {
            self.apply(ctx, label.to_string(), commands);
        }
        Ok(())
    }

    /// What an input pin's property points at now.
    fn targets_of(&self, scene: &mut dyn Scene, input: PathId) -> Vec<PathId> {
        scene.property_links(input)
    }

    fn connect(
        &mut self,
        ctx: &mut ToolContext<'_>,
        from: PinRef,
        to: PinRef,
        detached: Option<(PathId, PathId)>,
    ) {
        let (out, input) = if from.input { (to, from) } else { (from, to) };
        if out.input || !input.input || out.node == input.node {
            self.note = Some("a wire runs from a right port to another node's left".to_string());
            return;
        }
        let source = &self.nodes[out.node].rows[out.pin];
        let into = &self.nodes[input.node].rows[input.pin];
        let (Some(source_property), Some(into_property)) = (source.property, into.property) else {
            self.note = Some("unfold the group to wire one of its pins".to_string());
            return;
        };
        // A relationship holds what it points at; an attribute what it
        // reads.
        let (owner, target, many, label) = if source.relationship {
            (
                source_property,
                into_property,
                true,
                format!("Connect {}.{}", self.nodes[out.node].prim.name, source.name),
            )
        } else {
            (
                into_property,
                source_property,
                false,
                format!("Connect {}.{}", self.nodes[input.node].prim.name, into.name),
            )
        };
        self.link(ctx, owner, target, many, detached, label);
    }

    /// Points `owner` at `target`: one more target for a relationship, the
    /// one connection of an attribute. A wire pulled off somewhere else
    /// leaves there in the same step.
    fn link(
        &mut self,
        ctx: &mut ToolContext<'_>,
        owner: PathId,
        target: PathId,
        many: bool,
        detached: Option<(PathId, PathId)>,
        label: String,
    ) {
        let mut commands = Vec::new();
        if let Some((old, gone)) = detached {
            if old == owner {
                if gone == target {
                    return;
                }
            } else {
                let mut left = self.targets_of(ctx.scene, old);
                left.retain(|t| *t != gone);
                commands.push(Command::SetTargets {
                    relationship: old,
                    targets: left,
                });
            }
        }
        let mut targets = if many {
            self.targets_of(ctx.scene, owner)
        } else {
            Vec::new()
        };
        if let Some((old, gone)) = detached {
            if old == owner {
                targets.retain(|t| *t != gone);
            }
        }
        if !targets.contains(&target) {
            targets.push(target);
        }
        commands.push(Command::SetTargets {
            relationship: owner,
            targets,
        });
        self.apply(ctx, label, commands);
    }

    fn disconnect(&mut self, ctx: &mut ToolContext<'_>, input: PathId, target: PathId) {
        let mut targets = self.targets_of(ctx.scene, input);
        targets.retain(|t| *t != target);
        self.apply(
            ctx,
            "Disconnect".to_string(),
            vec![Command::SetTargets {
                relationship: input,
                targets,
            }],
        );
        self.wire_selected = None;
    }

    fn selected_nodes(&self, session: &Session) -> Vec<usize> {
        let selected = session.selection.items();
        (0..self.nodes.len())
            .filter(|i| selected.contains(&self.nodes[*i].prim.path))
            .collect()
    }

    fn delete(&mut self, ctx: &mut ToolContext<'_>) -> bool {
        if let Some(wire) = self.wire_selected.and_then(|w| self.wires.get(w)).cloned() {
            self.disconnect(ctx, wire.owner, wire.target);
            return true;
        }
        let mut chosen = self.selected_nodes(ctx.session);
        if chosen.is_empty() {
            return false;
        }
        // A guest only leaves this view: its prim is not this graph's.
        let gone: Vec<PathId> = chosen
            .iter()
            .filter(|i| self.nodes[**i].guest)
            .map(|i| self.nodes[*i].prim.path)
            .collect();
        if !gone.is_empty() {
            if let Some(guests) = self.guests.get_mut(&self.container) {
                guests.retain(|guest| !gone.contains(guest));
            }
            for guest in &gone {
                self.guest_places.remove(&(self.container, *guest));
            }
            ctx.session.selection.apply(SelectMode::Remove, &gone);
            self.followed = ctx.session.selection.lead();
            self.stamp = None;
            chosen.retain(|i| !self.nodes[*i].guest);
            if chosen.is_empty() {
                return true;
            }
        }
        let commands = chosen
            .iter()
            .filter(|i| self.nodes[**i].prim.active)
            .map(|i| Command::SetActive {
                prim: self.nodes[*i].prim.path,
                active: false,
            })
            .collect();
        let label = match chosen.as_slice() {
            [one] => format!("Deactivate {}", self.nodes[*one].prim.name),
            many => format!("Deactivate {} prims", many.len()),
        };
        self.apply(ctx, label, commands);
        true
    }

    /// Opens the field that makes a prim here: of a type, a class
    /// (`Class Finger`), or a prim that inherits a class (`Finger Index`).
    fn open_create(&mut self, ctx: &mut ToolContext<'_>, at: Vec2) {
        let mut words: Vec<String> = classes(ctx.scene)
            .into_iter()
            .map(|(name, _)| name)
            .collect();
        words.push(CLASS_WORD.to_string());
        words.extend(ctx.scene.prim_types());
        self.open_field(at, "Create", words, false);
    }

    /// Opens the field that brings a prim from anywhere on the stage into
    /// this view, offering every prim not already shown, shallow ones
    /// first so a joint comes before the parts under it.
    fn open_bring(&mut self, ctx: &mut ToolContext<'_>, at: Vec2) {
        let shown: HashSet<PathId> = self.nodes.iter().map(|node| node.prim.path).collect();
        let mut found = Vec::new();
        let mut open: Vec<Option<PathId>> = vec![None];
        while let Some(parent) = open.pop() {
            for prim in ctx.scene.prim_children(parent) {
                // A class is a template: nothing in it is posed to wire to.
                if prim.class {
                    continue;
                }
                open.push(Some(prim.path));
                if Some(prim.path) == self.container || shown.contains(&prim.path) {
                    continue;
                }
                if let Ok(path) = ctx.scene.path_text(prim.path) {
                    found.push(path);
                }
            }
        }
        found.sort_by(|a, b| {
            let depth = |p: &String| p.matches('/').count();
            depth(a).cmp(&depth(b)).then_with(|| a.cmp(b))
        });
        self.open_field(at, "Bring in", found, true);
    }

    fn open_field(&mut self, at: Vec2, label: &str, completions: Vec<String>, bring: bool) {
        let at = if self.area.contains(at) {
            at
        } else {
            Vec2::new(
                self.area.min.x + self.area.width() * 0.4,
                self.area.min.y + self.area.height() * 0.3,
            )
        };
        let mut field = TextField::new(label, "");
        field.set_completions(completions);
        let creating = Creating {
            bring,
            field,
            place: self.to_graph(at),
            origin: at,
            rename: None,
        };
        let room = creating.width() + 20.0;
        self.creating = Some(Creating {
            origin: Vec2::new(
                at.x.min(self.area.max.x - room).max(self.area.min.x + 8.0),
                at.y.min(self.area.max.y - 260.0)
                    .max(self.area.min.y + 44.0),
            ),
            ..creating
        });
        self.note = None;
    }

    /// Opens the field that renames a node's prim, over its title: it
    /// holds the old name, all selected, so typing replaces it, Enter
    /// renames and Escape leaves the name as it was.
    fn open_rename(&mut self, index: usize) {
        let Some(node) = self.nodes.get(index) else {
            return;
        };
        let head = self.head_rect(node);
        let mut field = TextField::new(&format!("Rename {}", node.prim.name), &node.prim.name);
        field.select_all();
        let width = 280.0;
        // The box itself lies on the title bar, its label just above it.
        let origin = Vec2::new(
            (head.min.x - 6.0)
                .min(self.area.max.x - width - 8.0)
                .max(self.area.min.x + 8.0),
            (head.min.y - 22.0)
                .min(self.area.max.y - 60.0)
                .max(self.area.min.y + 8.0),
        );
        self.creating = Some(Creating {
            field,
            place: node.at,
            origin,
            bring: false,
            rename: Some(node.prim.path),
        });
        self.note = None;
    }

    /// What the open field was asked to do with the text typed in it.
    fn finish(&mut self, ctx: &mut ToolContext<'_>, typed: &str) -> Result<()> {
        match &self.creating {
            Some(creating) if creating.rename.is_some() => self.rename(ctx, typed),
            Some(creating) if creating.bring => self.bring(ctx, typed),
            _ => self.create(ctx, typed),
        }
    }

    /// Renames the prim the open rename field is for to the name typed,
    /// as one undo step, and selects it under its new name. Anything that
    /// named it in the edit target (a wire, a relationship, an inherit)
    /// follows the new name. A name that can't name a prim, or that a
    /// sibling has, keeps the field open with a note; the old name, or
    /// nothing, leaves the prim as it was.
    fn rename(&mut self, ctx: &mut ToolContext<'_>, typed: &str) -> Result<()> {
        let Some(prim) = self.creating.as_ref().and_then(|c| c.rename) else {
            return Ok(());
        };
        let name = typed.trim();
        let path = ctx.scene.path_text(prim)?;
        let old = leaf(&path).to_string();
        if name.is_empty() || name == old {
            self.creating = None;
            return Ok(());
        }
        if !prim_name(name) {
            self.note = Some(format!(
                "'{name}' can't name a prim: letters, digits and _, not starting with a digit"
            ));
            return Ok(());
        }
        let parent = path.rsplit_once('/').map_or("", |(parent, _)| parent);
        let parent_id = if parent.is_empty() {
            None
        } else {
            Some(ctx.scene.path_id(parent)?)
        };
        if ctx
            .scene
            .prim_children(parent_id)
            .iter()
            .any(|sibling| sibling.name == name)
        {
            self.note = Some(format!("there is already a {name} beside {old}"));
            return Ok(());
        }
        self.creating = None;
        self.apply(
            ctx,
            format!("Rename {old} to {name}"),
            vec![Command::RenamePrim {
                prim,
                name: name.to_string(),
            }],
        );
        if self.note.is_some() {
            return Ok(());
        }
        let renamed = ctx.scene.path_id(&format!("{parent}/{name}"))?;
        // What this view keeps by prim goes with it to its new name.
        if let Some(collapsed) = self.collapsed.remove(&prim) {
            self.collapsed.insert(renamed, collapsed);
        }
        if self.seeded.remove(&prim) {
            self.seeded.insert(renamed);
        }
        self.folds = std::mem::take(&mut self.folds)
            .into_iter()
            .map(|(p, group)| (if p == prim { renamed } else { p }, group))
            .collect();
        if let Some(view) = self.views.remove(&Some(prim)) {
            self.views.insert(Some(renamed), view);
        }
        for guests in self.guests.values_mut() {
            for guest in guests.iter_mut().filter(|g| **g == prim) {
                *guest = renamed;
            }
        }
        self.guest_places = std::mem::take(&mut self.guest_places)
            .into_iter()
            .map(|((c, p), at)| ((c, if p == prim { renamed } else { p }), at))
            .collect();
        self.last_tap = None;
        ctx.session.selection.apply(SelectMode::Replace, &[renamed]);
        self.followed = Some(renamed);
        Ok(())
    }

    /// Shows the prim the field names in this view as a guest, where the
    /// field was opened, and selects it. Nothing is authored: the guest is
    /// there so a wire can reach it.
    fn bring(&mut self, ctx: &mut ToolContext<'_>, typed: &str) -> Result<()> {
        let Some(creating) = self.creating.as_ref() else {
            return Ok(());
        };
        let paths = creating.field.completions();
        let wanted = typed.trim();
        let path = named(paths, wanted)
            .or_else(|| {
                creating
                    .field
                    .suggestions()
                    .first()
                    .and_then(|index| paths.get(*index))
            })
            .cloned();
        let Some(path) = path.filter(|_| !wanted.is_empty()) else {
            self.note = Some(format!("no prim like '{wanted}'"));
            return Ok(());
        };
        let mut place = creating.place;
        self.creating = None;
        // A second guest brought in at the same spot goes under the first.
        for _ in 0..self.nodes.len() {
            match self.nodes.iter().find(|node| node.rect().contains(place)) {
                Some(node) => place.y = node.rect().max.y + ROW_GAP,
                None => break,
            }
        }
        let prim = ctx.scene.path_id(&path)?;
        let guests = self.guests.entry(self.container).or_default();
        if !guests.contains(&prim) {
            guests.push(prim);
        }
        self.guest_places.insert((self.container, prim), place);
        ctx.session.selection.apply(SelectMode::Replace, &[prim]);
        self.followed = Some(prim);
        self.stamp = None;
        Ok(())
    }

    /// Defines a prim of the type the field names, as a child of the
    /// container where the field was opened, and selects it. A word after
    /// the type is its name (`ParentConstraint ElbowParent`); with none
    /// it is named for its type, or its class, and a number. `Class NAME` defines a
    /// class, a template built like any prim; a class's own name for the
    /// type makes a prim that inherits it (`Finger Index`), which takes
    /// everything in the class and keeps its own values and wires.
    fn create(&mut self, ctx: &mut ToolContext<'_>, typed: &str) -> Result<()> {
        if self.creating.is_none() {
            return Ok(());
        }
        let typed = typed.trim();
        let (word, named) = match typed.split_once(char::is_whitespace) {
            Some((word, named)) => (word, Some(named.trim())),
            None => (typed, None),
        };
        let class = classes(ctx.scene)
            .into_iter()
            .find(|(name, _)| name.eq_ignore_ascii_case(word));
        let making = if word.eq_ignore_ascii_case(CLASS_WORD) {
            Making::Class
        } else if let Some((_, path)) = class {
            Making::Instance(path)
        } else {
            Making::Prim
        };
        let Some(creating) = self.creating.as_ref() else {
            return Ok(());
        };
        let type_name = match &making {
            Making::Class => String::new(),
            Making::Instance(class) => ctx
                .scene
                .path_id(class)
                .ok()
                .and_then(|id| ctx.scene.prim_info(id))
                .map(|info| info.type_name)
                .unwrap_or_default(),
            Making::Prim => match type_for(creating.field.completions(), word) {
                Some(type_name) => type_name,
                None => {
                    self.note = Some(format!("no prim type like '{word}'"));
                    return Ok(());
                }
            },
        };
        let taken: HashSet<String> = ctx
            .scene
            .prim_children(self.container)
            .into_iter()
            .map(|prim| prim.name)
            .collect();
        let name = match named {
            Some(name) if !prim_name(name) => {
                self.note = Some(format!(
                    "'{name}' can't name a prim: letters, digits and _, not starting with a digit"
                ));
                return Ok(());
            }
            Some(name) if taken.contains(name) => {
                self.note = Some(format!("there is already a {name} here"));
                return Ok(());
            }
            Some(name) => name.to_string(),
            // Named for what it is and a number (Control1, Class1, Finger1
            // for a prim made from the class Finger), for a double tap on
            // its title to rename.
            None => {
                let base = match &making {
                    Making::Class => CLASS_WORD.to_string(),
                    Making::Instance(class) => leaf(class).to_string(),
                    Making::Prim => type_name
                        .strip_prefix("RigExec")
                        .filter(|rest| !rest.is_empty())
                        .unwrap_or(&type_name)
                        .to_string(),
                };
                (1..)
                    .map(|n| format!("{base}{n}"))
                    .find(|name| !taken.contains(name))
                    .unwrap_or(base)
            }
        };
        let place = creating.place;
        self.creating = None;
        let parent = match self.container {
            Some(container) => ctx.scene.path_text(container)?,
            None => String::new(),
        };
        let path = format!("{parent}/{name}");
        let prim = ctx.scene.path_id(&path)?;
        let mut commands = match making {
            Making::Class => vec![Command::DefineClass {
                path: path.clone(),
                type_name,
            }],
            Making::Instance(class) => vec![
                Command::DefinePrim {
                    path: path.clone(),
                    type_name,
                },
                Command::AddArc {
                    prim,
                    arc: NewArc {
                        kind: ArcKind::Inherit,
                        target: class,
                        ..NewArc::default()
                    },
                },
            ],
            Making::Prim => vec![Command::DefinePrim {
                path: path.clone(),
                type_name,
            }],
        };
        commands.extend(Self::place_commands(ctx.scene, prim, &path, false, place)?);
        self.apply(ctx, format!("Create {name}"), commands);
        if self.note.is_none() {
            ctx.session.selection.apply(SelectMode::Replace, &[prim]);
            self.followed = Some(prim);
        }
        Ok(())
    }

    /// Where something in the graph is, for a script to tap or pull:
    /// `node:NAME` for a node's title, `title:NAME` for its title bar and
    /// never its body (where a second tap renames), `in:NAME.PIN` and `out:NAME.PIN`
    /// for the left and right ports of its row of that pin's name
    /// (`out:ElbowParent.rigExec:sources`, `in:Blend.sourceWeights`), or
    /// the folded header the row is under, `caret:NAME` for the caret
    /// that collapses its title, `fold:NAME.GROUP` for the header of one
    /// of its groups (`fold:ElbowParent.inputs`), `drop:NAME` for where a
    /// wire pulled in a recorded lesson is let go on a node's title (see
    /// drop_spot; its title as `node:` where there is no such spot), and
    /// `crumb:NAME` for a breadcrumb. A node out of view is brought into
    /// it first.
    fn find(&mut self, what: &str) -> Option<Vec2> {
        if let Some(name) = what.strip_prefix("crumb:") {
            let index = self.crumbs.iter().position(|(crumb, _)| crumb == name)?;
            let rect = *self.crumb_rects().get(index)?;
            return Some(Vec2::new(
                (rect.min.x + rect.max.x) * 0.5,
                (rect.min.y + rect.max.y) * 0.5,
            ));
        }
        let (kind, rest) = what.split_once(':')?;
        let (name, pin) = match kind {
            "node" | "title" | "caret" | "drop" => (rest, None),
            "in" | "out" | "fold" => {
                let (name, pin) = rest.split_once('.')?;
                (name, Some(pin))
            }
            _ => return None,
        };
        let node = self.nodes.iter().find(|node| node.prim.name == name)?;
        let g = match pin {
            None if kind == "caret" => {
                Vec2::new(node.at.x + MARGIN_H + 3.0, node.at.y + TITLE * 0.5)
            }
            Some(group) if kind == "fold" => {
                if node.collapsed {
                    return None;
                }
                // In the middle of the header's row, clear of its ports at
                // either edge at any zoom.
                let row = node.rows.iter().position(|row| {
                    row.name == group && matches!(row.kind, RowKind::Folded | RowKind::Unfolded)
                })?;
                Vec2::new(
                    node.at.x + node.width * 0.5,
                    node.at.y + node.title() + (row as f32 + 0.5) * PIN_ROW,
                )
            }
            None if kind == "title" => {
                let title = Vec2::new(node.at.x + node.width * 0.5, node.at.y + 12.0);
                if !self.in_clear(self.to_screen(title)) {
                    if let Some(at) = self.clear_title(node) {
                        return Some(at);
                    }
                }
                title
            }
            None if kind == "drop" => {
                let index = self.nodes.iter().position(|node| node.prim.name == name)?;
                let shown = self.find(&format!("node:{name}"))?;
                return Some(self.drop_spot(index).unwrap_or(shown));
            }
            None => {
                let title = Vec2::new(node.at.x + node.width * 0.5, node.at.y + 12.0);
                // With the middle of its title out of view or under the
                // minimap, a node in view is found on the rest of its
                // title, or else on its body: a tap selects it there and
                // a wire is let go over it just as well. Moving the view
                // to the title instead would carry the graph under a
                // drag's pointer, which then stays put and lets go as a
                // tap: a tall node beside a tall constraint is often like
                // this, and so is one brought in near the minimap.
                if !self.in_clear(self.to_screen(title)) {
                    if let Some(at) = self.clear_title(node).or_else(|| self.visible_body(node)) {
                        return Some(at);
                    }
                }
                title
            }
            Some(pin) => {
                let input = kind == "in";
                let row = node
                    .rows
                    .iter()
                    .position(|row| row.name == pin && row.kind != RowKind::Unfolded)
                    .or_else(|| {
                        node.rows.iter().position(|row| {
                            row.kind == RowKind::Folded
                                && pin
                                    .strip_prefix(row.name.as_str())
                                    .is_some_and(|rest| rest.starts_with(':'))
                        })
                    })?;
                if node.collapsed || (input && node.rows[row].relationship) {
                    return None;
                }
                node.port(input, Some(row))
            }
        };
        Some(self.shown_at(g))
    }

    /// Where a graph point is on screen, the view moved first to centre it
    /// when it would be outside the pane, under the breadcrumbs or under
    /// the minimap.
    fn shown_at(&mut self, g: Vec2) -> Vec2 {
        let at = self.to_screen(g);
        if !self.in_clear(at) {
            self.pan = Vec2::new(
                g.x - self.area.width() / self.scale * 0.5,
                g.y - self.area.height() / self.scale * 0.45,
            );
        }
        self.to_screen(g)
    }

    /// A node's title bar on screen.
    fn head_rect(&self, node: &Node) -> Rect {
        let rect = self.screen_rect(node.rect());
        Rect::from_xywh(
            rect.min.x + 1.0,
            rect.min.y + 1.0,
            rect.width() - 2.0,
            node.title() * self.scale - 1.0,
        )
    }

    /// Where the words on a node's title bar `head` are drawn.
    fn title_words(&self, node: &Node, head: Rect) -> TitleWords {
        let size = TITLE_FONT * self.scale;
        let margin = MARGIN_H * self.scale;
        let icon = size;
        let after = head.min.x + margin + size * 0.65;
        let room = head.max.x - margin - after - icon - size * 0.15;
        let name = font::fit(&node.prim.name, room, size);
        let kind = font::fit(&node.subtitle(), head.width() - 2.0 * margin, size * 0.65);
        TitleWords {
            name_at: Vec2::new(
                after + icon + size * 0.15,
                head.min.y + (TITLE * self.scale - size * 1.2) * 0.5,
            ),
            name,
            kind_at: Vec2::new(
                head.max.x - margin - font::width(&kind, size * 0.65),
                head.min.y + (TITLE - 6.0) * self.scale,
            ),
            kind,
            size,
        }
    }

    /// The boxes a node's title words fill on screen; none when zoomed
    /// out too far for them.
    fn title_rects(&self, node: &Node) -> Vec<Rect> {
        if TITLE_FONT * self.scale < 7.0 {
            return Vec::new();
        }
        self.title_words(node, self.head_rect(node)).rects()
    }

    /// Where a wire being pulled was pressed: its pin's port on screen.
    fn pressed_at(&self) -> Option<(usize, Vec2)> {
        match &self.drag {
            Some(Drag::Wire { from, .. }) => {
                let node = &self.nodes[from.node];
                Some((
                    from.node,
                    self.to_screen(node.port(from.input, Some(from.pin))),
                ))
            }
            _ => None,
        }
    }

    /// Where to let go of a wire over node `index` in a recorded lesson:
    /// on its title bar, where the held pointer, drawn as the course
    /// videos draw it, hides no word of this node or of the node the wire
    /// comes from, there or halfway along the drag; the spot nearest the
    /// title's middle, and on top there, so the wire ends on this node.
    /// `None` when no such spot is in the clear part of the pane.
    fn drop_spot(&self, index: usize) -> Option<Vec2> {
        let node = &self.nodes[index];
        let rect = self.screen_rect(node.rect());
        let pressed = self.pressed_at();
        let mut words = self.title_rects(node);
        if let Some((from, _)) = pressed {
            words.extend(self.title_rects(&self.nodes[from]));
        }
        let goal = self.to_screen(Vec2::new(node.at.x + node.width * 0.5, node.at.y + 12.0));
        let bottom = rect.min.y + node.title() * self.scale - 3.0;
        let mut best: Option<(f32, Vec2)> = None;
        let mut y = rect.min.y + 4.0;
        while y <= bottom {
            let mut x = rect.min.x + 4.0;
            while x <= rect.max.x - 4.0 {
                let tip = Vec2::new(x, y);
                let halfway = pressed.map(|(_, at)| Vec2::new((at.x + x) * 0.5, (at.y + y) * 0.5));
                let top = self
                    .nodes
                    .iter()
                    .rposition(|other| other.rect().contains(self.to_graph(tip)));
                let clean = self.in_clear(tip)
                    && top == Some(index)
                    && words.iter().all(|word| {
                        !hides(tip, *word) && !halfway.is_some_and(|half| hides(half, *word))
                    });
                let far = tip.distance(goal);
                if clean && !matches!(best, Some((nearest, _)) if nearest <= far) {
                    best = Some((far, tip));
                }
                x += 3.0;
            }
            y += 3.0;
        }
        best.map(|(_, tip)| tip)
    }

    /// The part of the pane a script's target can be pressed in: inside
    /// it, clear of the breadcrumbs and the edges, and off the minimap.
    fn clear_rect(&self) -> Rect {
        Rect::from_xywh(
            self.area.min.x + 30.0,
            self.area.min.y + 56.0,
            (self.area.width() - 60.0).max(1.0),
            (self.area.height() - 86.0).max(1.0),
        )
    }

    fn in_clear(&self, at: Vec2) -> bool {
        self.clear_rect().contains(at) && !self.map_rect().contains(at)
    }

    /// A point along a node's title that is on screen and clear, with room
    /// either side of it, nearest the title's middle: past the fold caret,
    /// which a tap folds the node on, in from the right edge, and not under
    /// another node. `None` when no such point is in view.
    fn clear_title(&self, node: &Node) -> Option<Vec2> {
        let y = node.at.y + 12.0;
        let left = self.to_screen(Vec2::new(node.at.x + MARGIN_H + TITLE_FONT * 0.75 + 8.0, y));
        let right = self.to_screen(Vec2::new(node.at.x + node.width - 12.0, y));
        let middle = self.to_screen(Vec2::new(node.at.x + node.width * 0.5, y)).x;
        let steps = ((right.x - left.x) / 4.0).floor();
        if steps < 0.0 {
            return None;
        }
        (0..=steps as usize)
            .map(|i| left.x + i as f32 * 4.0)
            .filter(|x| {
                [x - 12.0, *x, x + 12.0]
                    .iter()
                    .all(|x| self.in_clear(Vec2::new(*x, left.y)))
            })
            .filter(|x| {
                let g = self.to_graph(Vec2::new(*x, left.y));
                self.nodes
                    .iter()
                    .rfind(|other| other.rect().contains(g))
                    .is_some_and(|top| top.prim.path == node.prim.path)
            })
            .map(|x| Vec2::new(x, left.y))
            .min_by(|p, q| (p.x - middle).abs().total_cmp(&(q.x - middle).abs()))
    }

    /// A point on a node's body that is on screen and clear: the middle of
    /// the row nearest the middle of what is in view, a row a tap selects
    /// the node on (not a group's header, which folds), and a port's
    /// reach in from the edges so it is not taken for a pin. `None` when
    /// no such row is in view.
    fn visible_body(&self, node: &Node) -> Option<Vec2> {
        if node.collapsed {
            return None;
        }
        let rect = node.rect();
        let (a, b) = (self.to_screen(rect.min), self.to_screen(rect.max));
        let clear = self.clear_rect();
        let inset = 16.0;
        let (x0, x1) = (a.x.max(clear.min.x) + inset, b.x.min(clear.max.x) - inset);
        let (y0, y1) = (a.y.max(clear.min.y), b.y.min(clear.max.y));
        if x0 >= x1 || y0 >= y1 {
            return None;
        }
        let middle = (y0 + y1) * 0.5;
        node.rows
            .iter()
            .enumerate()
            .filter(|(_, row)| !matches!(row.kind, RowKind::Folded | RowKind::Unfolded))
            .map(|(index, _)| {
                let y = node.at.y + node.title() + (index as f32 + 0.5) * PIN_ROW;
                self.to_screen(Vec2::new(node.at.x, y)).y
            })
            .filter(|y| *y > y0 && *y < y1)
            .map(|y| Vec2::new((x0 + x1) * 0.5, y))
            .filter(|at| self.in_clear(*at))
            .min_by(|p, q| (p.y - middle).abs().total_cmp(&(q.y - middle).abs()))
    }

    /// Goes to the container of a prim selected somewhere else, so the
    /// outliner and the scene lead the graph.
    fn follow(&mut self, ctx: &mut ToolContext<'_>) {
        let lead = ctx.session.selection.lead();
        if lead == self.followed {
            return;
        }
        self.followed = lead;
        let Some(lead) = lead else {
            return;
        };
        if self.nodes.iter().any(|node| node.prim.path == lead) {
            return;
        }
        if ctx.scene.prim_info(lead).is_none() {
            return;
        }
        let parent = Self::parent_of(ctx.scene, lead);
        if parent != self.container {
            self.go(parent);
        }
    }

    fn start(&mut self, ctx: &mut ToolContext<'_>) {
        self.started = true;
        self.followed = ctx.session.selection.lead();
        let from = ctx
            .session
            .selection
            .lead()
            .filter(|lead| ctx.scene.prim_info(*lead).is_some())
            .and_then(|lead| Self::parent_of(ctx.scene, lead))
            .or_else(|| ctx.scene.rigs().first().copied());
        self.container = from;
        self.frame_next = true;
        self.stamp = None;
    }

    fn draw_graph(&self, list: &mut DrawList, selected: &[PathId]) {
        let area = self.area;
        list.rect(area, 0.0, BACK, theme::NONE, LAYER);
        let step = 100.0 * self.scale;
        if step >= 24.0 {
            let mut x = area.min.x - (self.pan.x * self.scale).rem_euclid(step);
            while x < area.max.x {
                if x > area.min.x {
                    list.polyline(
                        &[Vec2::new(x, area.min.y), Vec2::new(x, area.max.y)],
                        1.0,
                        GRID,
                        LAYER,
                    );
                }
                x += step;
            }
            let mut y = area.min.y - (self.pan.y * self.scale).rem_euclid(step);
            while y < area.max.y {
                if y > area.min.y {
                    list.polyline(
                        &[Vec2::new(area.min.x, y), Vec2::new(area.max.x, y)],
                        1.0,
                        GRID,
                        LAYER,
                    );
                }
                y += step;
            }
        }
        // The list has no clipping, so a node that reaches past the pane is
        // drawn as the part of it inside: its box cut to the pane, and the
        // header, pins and wires that are in it. A node taller than the
        // pane, as an expanded one zoomed in is, stays on screen.
        let inside = |rect: &Rect| {
            rect.min.x >= area.min.x
                && rect.max.x <= area.max.x
                && rect.min.y >= area.min.y
                && rect.max.y <= area.max.y
        };
        let seen: Vec<bool> = self
            .nodes
            .iter()
            .map(|node| cut(self.screen_rect(node.rect()), area).is_some())
            .collect();
        for (index, wire) in self.wires.iter().enumerate() {
            if !seen[wire.from] && !seen[wire.to] {
                continue;
            }
            let chosen = self.wire_selected == Some(index);
            let colour = if chosen {
                theme::ACTIVE
            } else if wire.relationship {
                RELATIONSHIP
            } else {
                ATTRIBUTE
            };
            for run in runs_inside(&self.wire_points(wire), area) {
                list.polyline(&run, if chosen { 3.0 } else { 2.0 }, colour, LAYER + 1);
            }
        }
        for (index, wire) in self.wires.iter().enumerate() {
            // A relationship points at what it names.
            if !wire.relationship || !seen[wire.to] {
                continue;
            }
            let points = self.wire_points(wire);
            let (Some(tip), Some(before)) = (points.last(), points.get(points.len() - 3)) else {
                continue;
            };
            let along = *tip - *before;
            let length = along.length();
            if length < 0.5 || !area.contains(*tip) {
                continue;
            }
            let (ux, uy) = (along.x / length, along.y / length);
            let size = (12.0 * self.scale).max(5.0);
            let back = Vec2::new(tip.x - ux * size, tip.y - uy * size);
            let colour = if self.wire_selected == Some(index) {
                theme::ACTIVE
            } else {
                RELATIONSHIP
            };
            list.polygon(
                &[
                    *tip,
                    Vec2::new(back.x - uy * size * 0.5, back.y + ux * size * 0.5),
                    Vec2::new(back.x + uy * size * 0.5, back.y - ux * size * 0.5),
                ],
                colour,
                theme::NONE,
                LAYER + 4,
            );
        }
        let text = PIN_FONT * self.scale;
        let small = TYPE_FONT * self.scale;
        for stub in &self.stubs {
            if !seen[stub.node] {
                continue;
            }
            let at = self.to_screen(self.nodes[stub.node].port(!stub.right, stub.pin));
            let reach = 26.0 * self.scale;
            let side = if stub.right { 1.0 } else { -1.0 };
            let end = Vec2::new(at.x + side * reach, at.y);
            if !inside(&Rect::from_xywh(
                at.x.min(end.x),
                at.y - text,
                reach,
                2.0 * text,
            )) {
                continue;
            }
            let colour = if stub.right { RELATIONSHIP } else { ATTRIBUTE };
            list.polyline(&[end, at], 2.0, fade(colour, 0.6), LAYER + 1);
            if text >= 6.0 {
                let width = font::width(&stub.label, text);
                let x = if stub.right {
                    end.x + 4.0
                } else {
                    end.x - width - 4.0
                };
                if x > area.min.x && x + width < area.max.x {
                    list.text(
                        Vec2::new(x, at.y - text * 0.6),
                        text,
                        DIM,
                        &stub.label,
                        LAYER + 1,
                    );
                }
            }
        }
        for (index, node) in self.nodes.iter().enumerate() {
            if !seen[index] {
                continue;
            }
            let rect = self.screen_rect(node.rect());
            let live = if node.prim.active { 1.0 } else { 0.4 };
            let chosen = selected.contains(&node.prim.path);
            let radius = (6.0 * self.scale).max(1.0);
            let Some(body) = cut(rect, area) else {
                continue;
            };
            list.rect(
                body,
                radius,
                fade(BODY, live),
                if chosen { theme::ACTIVE } else { theme::LINE },
                LAYER + 2,
            );
            let head = Rect::from_xywh(
                rect.min.x + 1.0,
                rect.min.y + 1.0,
                rect.width() - 2.0,
                node.title() * self.scale - 1.0,
            );
            if let Some(head) = cut(head, area) {
                list.rect(
                    head,
                    radius,
                    fade(node.tint(), live),
                    theme::NONE,
                    LAYER + 2,
                );
            }
            let size = TITLE_FONT * self.scale;
            let margin = MARGIN_H * self.scale;
            if size >= 7.0 && inside(&head) {
                caret(
                    list,
                    Vec2::new(head.min.x + margin, head.min.y + TITLE * 0.5 * self.scale),
                    size * 0.5,
                    node.collapsed,
                    fade(theme::TEXT, 0.8 * live),
                    LAYER + 3,
                );
                let icon = size;
                let after = head.min.x + margin + size * 0.65;
                outliner::draw_picture(
                    list,
                    outliner::picture(&node.prim),
                    Vec2::new(after, head.min.y + (TITLE * self.scale - icon) * 0.5),
                    icon,
                    LAYER + 3,
                );
                let words = self.title_words(node, head);
                list.text(
                    words.name_at,
                    size,
                    fade(theme::TEXT, live),
                    &words.name,
                    LAYER + 3,
                );
                // The schema type, under the title on the right; a guest
                // says where on the stage it lives.
                if !words.kind.is_empty() && size * 0.65 >= 6.0 {
                    list.text(
                        words.kind_at,
                        size * 0.65,
                        fade(theme::TEXT, 0.6 * live),
                        &words.kind,
                        LAYER + 3,
                    );
                }
            } else if inside(&head) {
                // Zoomed too far out for the title: the name still reads,
                // at a size of its own, just above the node.
                let name = font::fit(
                    &node.prim.name,
                    rect.width().max(OVERVIEW_FONT * 8.0),
                    OVERVIEW_FONT,
                );
                let at = Vec2::new(rect.min.x, rect.min.y - OVERVIEW_FONT * 1.3);
                if area.contains(at) {
                    list.text(at, OVERVIEW_FONT, fade(theme::TEXT, live), &name, LAYER + 3);
                }
            }
            let dot = (PORT_WIDTH * 0.32 * self.scale).max(2.0);
            let pulled = |row: Option<usize>, input: bool| {
                matches!(&self.drag, Some(Drag::Wire { from, .. })
                    if from.node == index && Some(from.pin) == row && from.input == input)
            };
            if node.collapsed {
                // Every wire of a collapsed node ends on its title.
                for input in [true, false] {
                    let linked =
                        node.rows.iter().any(
                            |row| {
                                if input {
                                    row.linked_in
                                } else {
                                    row.linked_out
                                }
                            },
                        );
                    let centre = self.to_screen(node.port(input, None));
                    if linked && area.contains(centre) {
                        list.disc(centre, dot, fade(PORT_ON, live), LAYER + 3);
                    }
                }
                continue;
            }
            for (at, row) in node.rows.iter().enumerate() {
                let left = self.to_screen(node.port(true, Some(at)));
                let right = self.to_screen(node.port(false, Some(at)));
                let half = PIN_ROW * 0.5 * self.scale;
                let band = Rect {
                    min: Vec2::new(left.x - dot, left.y - half),
                    max: Vec2::new(right.x + dot, left.y + half),
                };
                if !inside(&band) {
                    continue;
                }
                if row.relationship {
                    // A relationship points out of the right edge.
                    list.polygon(
                        &[
                            Vec2::new(right.x + dot, right.y),
                            Vec2::new(right.x - dot, right.y - dot),
                            Vec2::new(right.x - dot, right.y + dot),
                        ],
                        fade(if row.linked_out { PORT_ON } else { PORT_OFF }, live),
                        fade(PORT_ON, live),
                        LAYER + 3,
                    );
                } else if row.kind != RowKind::Unfolded {
                    // An attribute's ports show once something is wired.
                    if row.linked_in || pulled(Some(at), true) {
                        list.disc(left, dot, fade(PORT_ON, live), LAYER + 3);
                    }
                    if row.linked_out || pulled(Some(at), false) {
                        list.disc(right, dot, fade(PORT_ON, live), LAYER + 3);
                    }
                }
                if text < 6.0 {
                    continue;
                }
                let start = rect.min.x + margin;
                if matches!(row.kind, RowKind::Folded | RowKind::Unfolded) {
                    caret(
                        list,
                        Vec2::new(start, left.y),
                        text * 0.875,
                        row.kind == RowKind::Folded,
                        fade(theme::TEXT, 0.8 * live),
                        LAYER + 3,
                    );
                    let label = font::fit(&row.label, rect.width() - 2.0 * margin - text, text);
                    list.text(
                        Vec2::new(start + text * 1.025, left.y - text * 0.6),
                        text,
                        fade(theme::TEXT, live),
                        &label,
                        LAYER + 3,
                    );
                    continue;
                }
                let indent = if row.kind == RowKind::Child {
                    PORT_WIDTH * self.scale
                } else {
                    0.0
                };
                let typed = !row.type_name.is_empty() && small >= 6.0;
                let top = left.y - (text + if typed { small } else { 0.0 }) * 0.6;
                let room = rect.width() - 2.0 * margin - ROW_ICON * self.scale - indent;
                let label = font::fit(&row.label, room, text);
                let kind = font::fit(&format!("({})", row.type_name), room, small);
                let on_right = row.output && !row.relationship;
                let place = |width: f32| {
                    if on_right {
                        rect.max.x - margin - indent - width
                    } else {
                        start + ROW_ICON * self.scale + indent
                    }
                };
                list.text(
                    Vec2::new(place(font::width(&label, text)), top),
                    text,
                    fade(DIM, live),
                    &label,
                    LAYER + 3,
                );
                if typed {
                    list.text(
                        Vec2::new(place(font::width(&kind, small)), top + text * 1.15),
                        small,
                        fade(DIM, 0.7 * live),
                        &kind,
                        LAYER + 3,
                    );
                }
            }
        }
        match &self.drag {
            Some(Drag::Wire { from, at, .. }) => {
                let pin = self.to_screen(self.nodes[from.node].port(from.input, Some(from.pin)));
                let points = if from.input {
                    curve(*at, pin)
                } else {
                    curve(pin, *at)
                };
                list.polyline(&points, 2.0, theme::ACTIVE, LAYER + 4);
            }
            Some(Drag::Marquee { from, to, .. }) => {
                let rect = Rect {
                    min: Vec2::new(from.x.min(to.x), from.y.min(to.y)),
                    max: Vec2::new(from.x.max(to.x), from.y.max(to.y)),
                };
                list.rect(
                    rect,
                    0.0,
                    fade(theme::ACTIVE, 0.12),
                    theme::ACTIVE,
                    LAYER + 4,
                );
            }
            _ => {}
        }
        self.draw_chrome(list, selected);
    }

    fn draw_chrome(&self, list: &mut DrawList, selected: &[PathId]) {
        let area = self.area;
        let rects = self.crumb_rects();
        for (index, ((name, _), rect)) in self.crumbs.iter().zip(&rects).enumerate() {
            let last = index + 1 == self.crumbs.len();
            list.rect(
                *rect,
                5.0,
                theme::PANEL,
                if last { theme::ACTIVE } else { theme::LINE },
                LAYER + 5,
            );
            list.text(
                Vec2::new(rect.min.x + 8.0, rect.min.y + 5.0),
                13.0,
                if last { theme::TEXT } else { DIM },
                name,
                LAYER + 6,
            );
            if !last {
                list.text(
                    Vec2::new(rect.max.x + 3.0, rect.min.y + 5.0),
                    13.0,
                    DIM,
                    ">",
                    LAYER + 6,
                );
            }
        }
        let chosen = self
            .nodes
            .iter()
            .filter(|node| selected.contains(&node.prim.path))
            .count();
        let mut status = format!(
            "{} nodes   {} wires   {} selected   {:.0}%",
            self.nodes.len(),
            self.wires.len(),
            chosen,
            self.scale * 100.0
        );
        if let Some(note) = &self.note {
            status = format!("{note}   |   {status}");
        }
        let status = font::fit(&status, area.width() - MAP.0 - 60.0, 12.0);
        list.text(
            Vec2::new(area.min.x + 16.0, area.max.y - 26.0),
            12.0,
            if self.note.is_some() {
                RELATIONSHIP
            } else {
                DIM
            },
            &status,
            LAYER + 6,
        );
        if self.nodes.is_empty() {
            list.text(
                Vec2::new(area.min.x + 16.0, area.min.y + 56.0),
                13.0,
                DIM,
                "No prims here. N or the menu's Create makes one.",
                LAYER + 6,
            );
            return;
        }
        let Some((bounds, scale)) = self.map_view() else {
            return;
        };
        let map = self.map_rect();
        list.rect(map, 4.0, theme::PANEL, theme::LINE, LAYER + 5);
        let place = |g: Vec2| {
            Vec2::new(
                map.min.x + 6.0 + (g.x - bounds.min.x) * scale,
                map.min.y + 6.0 + (g.y - bounds.min.y) * scale,
            )
        };
        for node in &self.nodes {
            let rect = node.rect();
            let at = place(rect.min);
            let colour = if selected.contains(&node.prim.path) {
                theme::ACTIVE
            } else {
                node.tint()
            };
            list.rect(
                Rect::from_xywh(
                    at.x,
                    at.y,
                    (rect.width() * scale).max(2.0),
                    (rect.height() * scale).max(2.0),
                ),
                0.0,
                colour,
                theme::NONE,
                LAYER + 6,
            );
        }
        let lo = place(self.pan);
        let hi = place(Vec2::new(
            self.pan.x + area.width() / self.scale,
            self.pan.y + area.height() / self.scale,
        ));
        let view = Rect {
            min: Vec2::new(lo.x.max(map.min.x), lo.y.max(map.min.y)),
            max: Vec2::new(hi.x.min(map.max.x), hi.y.min(map.max.y)),
        };
        if view.max.x > view.min.x && view.max.y > view.min.y {
            list.rect(view, 0.0, theme::NONE, theme::TEXT, LAYER + 7);
        }
    }

    fn tap(&mut self, ctx: &mut ToolContext<'_>, position: Vec2, shift: bool, ctrl: bool) {
        self.note = None;
        match self.hit(position) {
            Some(Hit::Crumb(index)) => {
                let to = self.crumbs[index].1;
                self.go(to);
            }
            Some(Hit::Map) => self.map_centre_on(position),
            Some(Hit::Caret(index)) => {
                let prim = self.nodes[index].prim.path;
                self.toggle_collapsed(&[prim]);
            }
            Some(Hit::Header(index, row)) => self.toggle_fold(index, row),
            Some(Hit::Pin(pin)) => {
                let again = self
                    .last_pin
                    .is_some_and(|(last, when)| last == pin && when.elapsed().as_millis() < 450);
                self.last_pin = Some((pin, Instant::now()));
                if again && !shift && !ctrl {
                    self.last_pin = None;
                    // A second tap opens a pin: its group when that is
                    // folded, the prim it points at when that is elsewhere.
                    if self.nodes[pin.node].rows[pin.pin].kind == RowKind::Folded {
                        self.toggle_fold(pin.node, pin.pin);
                        return;
                    }
                    let stub = self
                        .stubs
                        .iter()
                        .find(|s| s.node == pin.node && s.pin == Some(pin.pin));
                    if let Some(far) = stub.and_then(|s| ctx.scene.path_text(s.target).ok()) {
                        let prim = far.split('.').next().unwrap_or(&far);
                        if let Ok(prim) = ctx.scene.path_id(prim) {
                            ctx.session.selection.apply(SelectMode::Replace, &[prim]);
                        }
                        return;
                    }
                }
                self.wire_selected = self.wires.iter().position(|w| {
                    if pin.input {
                        !w.top && w.to == pin.node && w.pin == Some(pin.pin)
                    } else {
                        w.from == pin.node && w.out == Some(pin.pin)
                    }
                });
                let prim = self.nodes[pin.node].prim.path;
                ctx.session.selection.apply(SelectMode::Replace, &[prim]);
                self.followed = Some(prim);
            }
            Some(Hit::Node(index)) => {
                let prim = self.nodes[index].prim.path;
                let again = self
                    .last_tap
                    .is_some_and(|(last, when)| last == prim && when.elapsed().as_millis() < 450);
                self.wire_selected = None;
                if again && !shift && !ctrl {
                    self.last_tap = None;
                    let node = &self.nodes[index];
                    let g = self.to_graph(position);
                    // A second tap on the title renames the prim, as the
                    // reference's does; on the body it enters a node with
                    // children and collapses one without.
                    if g.y < node.at.y + node.title() {
                        self.open_rename(index);
                    } else if node.prim.children > 0 {
                        self.go(Some(prim));
                    } else {
                        self.toggle_collapsed(&[prim]);
                    }
                    return;
                }
                self.last_tap = Some((prim, Instant::now()));
                let mode = if ctrl {
                    SelectMode::Toggle
                } else if shift {
                    SelectMode::Add
                } else {
                    SelectMode::Replace
                };
                ctx.session.selection.apply(mode, &[prim]);
                self.followed = ctx.session.selection.lead();
            }
            Some(Hit::Wire(index)) => self.wire_selected = Some(index),
            None => {
                self.wire_selected = None;
                if !shift && !ctrl {
                    ctx.session.selection.apply(SelectMode::Replace, &[]);
                    self.followed = None;
                }
            }
        }
    }

    fn toggle_collapsed(&mut self, prims: &[PathId]) {
        for prim in prims {
            if let Some(node) = self.nodes.iter().find(|node| node.prim.path == *prim) {
                self.collapsed.insert(*prim, !node.collapsed);
            }
        }
        self.stamp = None;
    }

    fn toggle_fold(&mut self, node: usize, row: usize) {
        let key = (
            self.nodes[node].prim.path,
            self.nodes[node].rows[row].name.clone(),
        );
        if !self.folds.remove(&key) {
            self.folds.insert(key);
        }
        self.stamp = None;
    }

    fn drag_begin(
        &mut self,
        ctx: &mut ToolContext<'_>,
        at: Vec2,
        pan: bool,
        shift: bool,
    ) -> Option<Drag> {
        if pan {
            return Some(Drag::Pan { last: at });
        }
        match self.hit(at) {
            Some(Hit::Map) => {
                self.map_centre_on(at);
                Some(Drag::Map)
            }
            Some(Hit::Pin(pin)) => Some(self.wire_from(pin, at)),
            Some(Hit::Node(_)) | Some(Hit::Header(..)) if self.edge_port(at).is_some() => {
                self.edge_port(at).map(|pin| self.wire_from(pin, at))
            }
            Some(Hit::Node(index)) | Some(Hit::Caret(index)) | Some(Hit::Header(index, _)) => {
                let prim = self.nodes[index].prim.path;
                if !ctx.session.selection.items().contains(&prim) {
                    let mode = if shift {
                        SelectMode::Add
                    } else {
                        SelectMode::Replace
                    };
                    ctx.session.selection.apply(mode, &[prim]);
                    self.followed = ctx.session.selection.lead();
                }
                Some(Drag::Move {
                    last: at,
                    moved: false,
                })
            }
            Some(Hit::Crumb(_)) => None,
            Some(Hit::Wire(_)) | None => Some(Drag::Marquee {
                from: at,
                to: at,
                add: shift,
            }),
        }
    }

    /// The wire a press on a port pulls: the one that ends there, let go
    /// and following the pointer from where it came, or a new one.
    fn wire_from(&self, pin: PinRef, at: Vec2) -> Drag {
        let wire = self.wires.iter().rev().find(|w| {
            pin.input && !w.top && w.to == pin.node && w.pin == Some(pin.pin) && w.out.is_some()
        });
        match wire {
            Some(wire) => Drag::Wire {
                from: PinRef {
                    node: wire.from,
                    pin: wire.out.unwrap_or(0),
                    input: false,
                },
                at,
                detached: Some((wire.owner, wire.target)),
                view: (self.pan, self.scale),
            },
            None => Drag::Wire {
                from: pin,
                at,
                detached: None,
                view: (self.pan, self.scale),
            },
        }
    }

    /// Notes whether a wire being made by a drag could be followed on
    /// screen: both nodes wholly in the pane's clear part and off the
    /// minimap, the view where it was when the wire was picked up, at a
    /// zoom its labels read at, and the wire itself in view and over no
    /// node, and no word of either node's title hidden by the held
    /// pointer, drawn as the course videos draw it, where it was let go
    /// (`at`) or halfway there from the press. `to_pin` is the row let go
    /// on, or `None` for a relationship let go over a node, which points
    /// at its prim.
    fn judge(
        &mut self,
        from: PinRef,
        to: usize,
        to_pin: Option<usize>,
        view: (Vec2, f32),
        at: Vec2,
    ) {
        let (source, target) = (&self.nodes[from.node], &self.nodes[to]);
        // A pin pulled from an input runs the other way: name it as the
        // wire will be listed, from its output.
        let (out, into) = if from.input {
            ((target, to_pin), (source, Some(from.pin)))
        } else {
            ((source, Some(from.pin)), (target, to_pin))
        };
        let pin = |node: &Node, row: Option<usize>| match row {
            Some(row) => node.rows[row].name.clone(),
            None => "(prim)".to_string(),
        };
        let wire = format!(
            "{}.{}>{}.{}",
            out.0.prim.name,
            pin(out.0, out.1),
            into.0.prim.name,
            pin(into.0, into.1)
        );
        let mut why = Vec::new();
        let moved = (view.0.x - self.pan.x).abs() > 0.5
            || (view.0.y - self.pan.y).abs() > 0.5
            || (view.1 - self.scale).abs() > 0.001;
        if moved {
            why.push("moved".to_string());
        }
        if self.scale < READABLE_ZOOM - 0.001 {
            why.push(format!("zoom{:.0}", self.scale * 100.0));
        }
        let clear = self.clear_rect();
        let map = self.map_rect();
        for node in [source, target] {
            let rect = self.screen_rect(node.rect());
            let within = rect.min.x >= clear.min.x
                && rect.min.y >= clear.min.y
                && rect.max.x <= clear.max.x
                && rect.max.y <= clear.max.y;
            if !within {
                why.push(format!("cut:{}", node.prim.name));
            } else if cut(rect, map).is_some() {
                why.push(format!("map:{}", node.prim.name));
            }
        }
        let port = out.0.port(false, out.1);
        let start = self.to_screen(port);
        let points = match into.1 {
            None => {
                let (end, up) = into.0.top(port);
                drop_curve(start, self.to_screen(end), up)
            }
            Some(row) => curve(start, self.to_screen(into.0.port(true, Some(row)))),
        };
        if points
            .iter()
            .any(|p| !clear.contains(*p) || map.contains(*p))
        {
            why.push("off".to_string());
        }
        let press = self.to_screen(source.port(from.input, Some(from.pin)));
        let halfway = Vec2::new((press.x + at.x) * 0.5, (press.y + at.y) * 0.5);
        for node in [source, target] {
            let hidden = self
                .title_rects(node)
                .iter()
                .any(|word| hides(at, *word) || hides(halfway, *word));
            if hidden {
                why.push(format!("covered:{}", node.prim.name));
            }
        }
        // Wires are drawn under the nodes, so one through a node is lost.
        for node in &self.nodes {
            let rect = self.screen_rect(node.rect());
            let inner = Rect {
                min: Vec2::new(rect.min.x + 3.0, rect.min.y + 3.0),
                max: Vec2::new(rect.max.x - 3.0, rect.max.y - 3.0),
            };
            if points.iter().any(|p| inner.contains(*p)) {
                why.push(format!("under:{}", node.prim.name));
            }
        }
        let word = if why.is_empty() {
            format!("seen:{wire}")
        } else {
            format!("unseen:{wire}:{}", why.join(","))
        };
        self.seen.retain(|said| {
            !said.strip_prefix("seen:").is_some_and(|rest| rest == wire)
                && !said
                    .strip_prefix("unseen:")
                    .is_some_and(|rest| rest.starts_with(&format!("{wire}:")))
        });
        self.seen.push(word);
        if self.seen.len() > 200 {
            self.seen.remove(0);
        }
    }

    fn drag_end(&mut self, ctx: &mut ToolContext<'_>, drag: Drag, at: Vec2) -> Result<()> {
        match drag {
            Drag::Move { moved: true, .. } => self.commit_places(ctx, "Move nodes", false)?,
            Drag::Marquee { from, add, .. } => {
                let (a, b) = (self.to_graph(from), self.to_graph(at));
                let (lo, hi) = (
                    Vec2::new(a.x.min(b.x), a.y.min(b.y)),
                    Vec2::new(a.x.max(b.x), a.y.max(b.y)),
                );
                let inside: Vec<PathId> = self
                    .nodes
                    .iter()
                    .filter(|node| {
                        let r = node.rect();
                        r.min.x <= hi.x && r.max.x >= lo.x && r.min.y <= hi.y && r.max.y >= lo.y
                    })
                    .map(|node| node.prim.path)
                    .collect();
                let mode = if add {
                    SelectMode::Add
                } else {
                    SelectMode::Replace
                };
                ctx.session.selection.apply(mode, &inside);
                self.followed = ctx.session.selection.lead();
            }
            Drag::Wire {
                from,
                detached,
                view,
                ..
            } => {
                let to = self.pin_at(at).or_else(|| self.edge_port(at));
                let g = self.to_graph(at);
                let over = self.nodes.iter().rposition(|node| node.rect().contains(g));
                let source = self.nodes[from.node].rows[from.pin].clone();
                match (to, over) {
                    (Some(to), _) => self.judge(from, to.node, Some(to.pin), view, at),
                    (None, Some(node))
                        if source.relationship && !from.input && node != from.node =>
                    {
                        self.judge(from, node, None, view, at)
                    }
                    _ => {}
                }
                match (to, over, detached) {
                    (Some(to), _, _) => self.connect(ctx, from, to, detached),
                    // A relationship let go over a node points at its prim.
                    (None, Some(node), _)
                        if source.relationship && !from.input && node != from.node =>
                    {
                        if let Some(owner) = source.property {
                            let target = self.nodes[node].prim.path;
                            let label = format!(
                                "Connect {}.{}",
                                self.nodes[from.node].prim.name, source.name
                            );
                            self.link(ctx, owner, target, true, detached, label);
                        }
                    }
                    (None, _, Some((owner, target))) => self.disconnect(ctx, owner, target),
                    _ => {}
                }
            }
            _ => {}
        }
        Ok(())
    }
}

impl Tool for Noodles {
    fn info(&self) -> &ToolInfo {
        &INFO
    }

    fn menu_items(&self, session: &Session) -> Vec<MenuItem> {
        // Framing and layout share a wedge (F frames too), which leaves
        // room at the root for Enter once a node is selected.
        let mut items = vec![
            MenuItem::new("noodles.create", "Create node"),
            MenuItem::new("noodles.bring", "Bring in"),
            MenuItem::submenu(
                "noodles.view",
                "View",
                vec![
                    MenuItem::new("noodles.frame", "Frame all"),
                    MenuItem::new("noodles.layout", "Layout"),
                ],
            ),
            MenuItem::new("noodles.up", "Up"),
        ];
        let chosen = self.selected_nodes(session);
        if !chosen.is_empty() {
            // Guests only leave the view; anything else is deactivated.
            let off = if chosen.iter().all(|i| self.nodes[*i].guest) {
                "Remove from view"
            } else {
                "Deactivate"
            };
            // Going into the selected node is a wedge of its own on the
            // first ring; the rest of what acts on it shares one.
            items.push(MenuItem::new("noodles.enter", "Enter"));
            items.push(MenuItem::submenu(
                "noodles.node",
                "Node",
                vec![
                    MenuItem::new("noodles.rename", "Rename"),
                    MenuItem::new("noodles.collapse", "Collapse"),
                    MenuItem::new("noodles.delete", off),
                ],
            ));
        } else if self.wire_selected.is_some() {
            items.push(MenuItem::new("noodles.delete", "Disconnect"));
        }
        items
    }

    fn on_command(&mut self, ctx: &mut ToolContext<'_>, command: &str) -> Result<bool> {
        if !INFO.workspaces.contains(&ctx.session.workspace) {
            return Ok(false);
        }
        match command {
            "noodles.layout" => {
                for node in &mut self.nodes {
                    node.placed = false;
                }
                self.layout()?;
                let authored: Vec<PathId> = self.nodes.iter().map(|n| n.prim.path).collect();
                for node in &mut self.nodes {
                    node.placed = false;
                }
                // The scene says which nodes already carry the attribute.
                for (node, prim) in self.nodes.iter_mut().zip(authored) {
                    node.placed = ctx
                        .scene
                        .properties(prim)
                        .iter()
                        .any(|p| p.name == POSITION);
                }
                self.commit_places(ctx, "Lay out nodes", true)?;
                self.frame_next = true;
                Ok(true)
            }
            "noodles.frame" | "graph_editor.frame_all" => {
                self.frame(None);
                Ok(true)
            }
            "noodles.frame_selected" => {
                let selected = ctx.session.selection.items().to_vec();
                self.frame(Some(&selected));
                Ok(true)
            }
            "noodles.up" => {
                if let Some(container) = self.container {
                    let parent = Self::parent_of(ctx.scene, container);
                    self.go(parent);
                }
                Ok(true)
            }
            "noodles.enter" => {
                let inside = self
                    .selected_nodes(ctx.session)
                    .first()
                    .map(|i| self.nodes[*i].prim.path);
                if let Some(inside) = inside {
                    self.go(Some(inside));
                }
                Ok(true)
            }
            "noodles.rename" => {
                if let Some(index) = self.selected_nodes(ctx.session).first().copied() {
                    self.open_rename(index);
                }
                Ok(true)
            }
            "noodles.collapse" => {
                let chosen: Vec<PathId> = self
                    .selected_nodes(ctx.session)
                    .iter()
                    .map(|i| self.nodes[*i].prim.path)
                    .collect();
                self.toggle_collapsed(&chosen);
                Ok(true)
            }
            "noodles.delete" | "graph_editor.delete" => Ok(self.delete(ctx)),
            "noodles.create" => {
                self.open_create(ctx, self.pointer);
                Ok(true)
            }
            "noodles.bring" => {
                self.open_bring(ctx, self.pointer);
                Ok(true)
            }
            _ => Ok(false),
        }
    }

    fn on_gesture(&mut self, ctx: &mut ToolContext<'_>, gesture: &Gesture) -> Result<bool> {
        if !self.shown || !INFO.workspaces.contains(&ctx.session.workspace) {
            return Ok(false);
        }
        let area = self.area;
        if let Some(creating) = &mut self.creating {
            if let Gesture::Tap { position, .. } = gesture {
                let layout = creating.field.layout(creating.origin, creating.width());
                match TextField::hit(&layout, *position) {
                    Some(FieldHit::Suggestion(index)) => {
                        creating.field.pick(index);
                        let typed = creating.field.text().to_string();
                        self.finish(ctx, &typed)?;
                    }
                    Some(_) => {}
                    None => self.creating = None,
                }
                return Ok(true);
            }
        }
        match gesture {
            Gesture::Hover { position, .. } => {
                self.pointer = *position;
                Ok(false)
            }
            Gesture::Tap {
                position,
                modifiers,
                ..
            } if area.contains(*position) => {
                self.pointer = *position;
                self.tap(ctx, *position, modifiers.shift, modifiers.ctrl);
                Ok(true)
            }
            Gesture::Scroll { position, lines } if area.contains(*position) => {
                self.zoom_about(*position, 1.1_f32.powf(*lines));
                Ok(true)
            }
            Gesture::Navigate {
                center, pan, scale, ..
            } if area.contains(*center) => {
                self.pan = Vec2::new(
                    self.pan.x - pan.x / self.scale,
                    self.pan.y - pan.y / self.scale,
                );
                self.zoom_about(*center, *scale);
                Ok(true)
            }
            Gesture::DragBegin {
                device,
                point,
                modifiers,
                buttons,
            } if area.contains(point.position) => {
                self.pointer = point.position;
                self.note = None;
                let empty = self.hit(point.position).is_none();
                let pan =
                    modifiers.alt || buttons.tertiary || (empty && *device == PointerDevice::Touch);
                self.drag = self.drag_begin(ctx, point.position, pan, modifiers.shift);
                Ok(true)
            }
            Gesture::Drag { point, .. } if self.drag.is_some() => {
                let at = point.position;
                self.pointer = at;
                let scale = self.scale;
                let selected = ctx.session.selection.items().to_vec();
                match self.drag.as_mut() {
                    Some(Drag::Pan { last }) => {
                        let by = at - *last;
                        *last = at;
                        self.pan = Vec2::new(self.pan.x - by.x / scale, self.pan.y - by.y / scale);
                    }
                    Some(Drag::Move { last, moved }) => {
                        let by = at - *last;
                        *last = at;
                        *moved = true;
                        for node in &mut self.nodes {
                            if selected.contains(&node.prim.path) {
                                node.at = add(node.at, Vec2::new(by.x / scale, by.y / scale));
                            }
                        }
                    }
                    Some(Drag::Marquee { to, .. }) => *to = at,
                    Some(Drag::Wire { at: end, .. }) => *end = at,
                    Some(Drag::Map) => self.map_centre_on(at),
                    None => {}
                }
                Ok(true)
            }
            Gesture::DragEnd { point, .. } if self.drag.is_some() => {
                if let Some(drag) = self.drag.take() {
                    self.drag_end(ctx, drag, point.position)?;
                }
                Ok(true)
            }
            Gesture::Cancel => {
                if matches!(self.drag.take(), Some(Drag::Move { moved: true, .. })) {
                    self.stamp = None;
                }
                Ok(false)
            }
            _ => Ok(false),
        }
    }

    fn draw(&mut self, ctx: &mut ToolContext<'_>, viewport: &mut Viewport) -> Result<()> {
        if !INFO.workspaces.contains(&ctx.session.workspace) {
            self.shown = false;
            self.drag = None;
            self.creating = None;
            return Ok(());
        }
        self.shown = true;
        // The outliner in a window of its own leaves the whole pane.
        self.area = if ctx.session.undocked.contains(ovrig_core::Panel::Outliner) {
            viewport.rect
        } else {
            outliner::beside(viewport.rect)
        };
        if !self.started {
            self.start(ctx);
        }
        if self.drag.is_none() {
            self.follow(ctx);
            let stamp = (ctx.scene.authored(), self.container);
            if self.stamp != Some(stamp) {
                self.rebuild(ctx.scene)?;
                self.stamp = Some(stamp);
            }
        }
        if ctx.session.graph_frame && self.area.width() > 0.0 {
            ctx.session.graph_frame = false;
            let selected = ctx.session.selection.items().to_vec();
            self.frame(Some(&selected));
            self.frame_next = false;
        }
        if self.frame_next && self.area.width() > 0.0 {
            // A prim made from a class opens on the view its class was
            // left at, so its nodes stand where they were built.
            let twin = if self.opened {
                self.container
                    .and_then(|c| ctx.scene.path_text(c).ok())
                    .and_then(|path| class_twin(ctx.scene, &path))
                    .and_then(|twin| self.views.get(&Some(twin)).copied())
            } else {
                None
            };
            match twin {
                Some((pan, scale)) => {
                    self.pan = pan;
                    self.scale = scale;
                }
                None => self.frame(None),
            }
            self.frame_next = false;
            self.opened = false;
        }
        viewport.dim_scene = 0.6;
        let mut list = std::mem::take(&mut viewport.editor_overlay);
        self.draw_graph(&mut list, ctx.session.selection.items());
        if let Some(creating) = &self.creating {
            let layout = creating.field.layout(creating.origin, creating.width());
            creating.field.draw(&mut list, &layout, LAYER + 8);
        }
        viewport.editor_overlay = list;
        viewport.claims.push(self.area);
        Ok(())
    }

    fn wants_text(&self) -> bool {
        self.creating.is_some()
    }

    fn target(&mut self, _pane: Rect, what: &str) -> Option<Vec2> {
        if !self.shown {
            return None;
        }
        self.find(what)
    }

    fn on_text(&mut self, ctx: &mut ToolContext<'_>, input: &TextInput) -> Result<bool> {
        let Some(creating) = self.creating.as_mut() else {
            return Ok(false);
        };
        match creating.field.apply(input) {
            TextOutcome::Editing => self.note = None,
            TextOutcome::Submitted(typed) => self.finish(ctx, &typed)?,
            TextOutcome::Cancelled => self.creating = None,
        }
        Ok(true)
    }

    fn describe(&self) -> Option<String> {
        if !self.shown {
            return None;
        }
        let at = self
            .crumbs
            .iter()
            .skip(1)
            .map(|(name, _)| format!("/{name}"))
            .collect::<String>();
        let mut words = vec![
            "open".to_string(),
            format!("in={}", if at.is_empty() { "/" } else { &at }),
            format!("nodes={}", self.nodes.len()),
            format!("wires={}", self.wires.len()),
            format!(
                "drawn={}",
                self.nodes
                    .iter()
                    .filter(|n| cut(self.screen_rect(n.rect()), self.area).is_some())
                    .count()
            ),
            format!("zoom={:.0}", self.scale * 100.0),
            format!("pan={:.0},{:.0}", self.pan.x, self.pan.y),
        ];
        match &self.creating {
            Some(creating) if creating.rename.is_some() => words.push("renaming".to_string()),
            Some(creating) if creating.bring => words.push("bringing".to_string()),
            Some(_) => words.push("creating".to_string()),
            None => {}
        }
        if self.wire_selected.is_some() {
            words.push("wire".to_string());
        }
        if let Some(note) = &self.note {
            words.push(format!("note:{}", note.replace(' ', "_")));
        }
        for node in &self.nodes {
            words.push(format!(
                "{}@{:.0},{:.0}",
                node.prim.name, node.at.x, node.at.y
            ));
            if !node.prim.active {
                words.push(format!("off:{}", node.prim.name));
            }
            if node.guest {
                words.push(format!("guest:{}", node.prim.name));
            }
        }
        for node in &self.nodes {
            words.push(format!("rows:{}={}", node.prim.name, node.rows.len()));
            if node.collapsed {
                words.push(format!("closed:{}", node.prim.name));
            }
            for row in &node.rows {
                if row.kind == RowKind::Folded {
                    words.push(format!("folded:{}.{}", node.prim.name, row.name));
                }
            }
        }
        let named = |node: &Node, row: Option<usize>, top: bool| match row {
            Some(row) => node.rows[row].name.clone(),
            None if top => "(prim)".to_string(),
            None => "(inside)".to_string(),
        };
        for wire in &self.wires {
            let (from, to) = (&self.nodes[wire.from], &self.nodes[wire.to]);
            words.push(format!(
                "{}.{}>{}.{}",
                from.prim.name,
                named(from, wire.out, false),
                to.prim.name,
                named(to, wire.pin, wire.top)
            ));
        }
        words.extend(self.seen.iter().cloned());
        Some(words.join(" "))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ovrig_graph::RustGraph;
    use ovrig_input::StrokePoint;
    use ovrig_render::NullRenderer;
    use ovrig_scene::NullScene;
    use ovrig_types::{Buttons, Modifiers};
    use ovrig_viewport::ViewState;

    struct Rig {
        scene: NullScene,
        session: Session,
        tool: Noodles,
        viewport: Viewport,
    }

    fn view() -> ViewState {
        ViewState {
            rect: Rect::from_xywh(0.0, 0.0, 1600.0, 900.0),
            ..Default::default()
        }
    }

    impl Rig {
        fn new() -> Rig {
            let scene = NullScene::new();
            let mut session = Session::new(scene.time_range());
            session.workspace = INFO.workspaces[0];
            let mut rig = Rig {
                scene,
                session,
                tool: Noodles::new(Box::new(RustGraph::default())),
                viewport: Viewport::new(Box::new(NullRenderer::new(1600, 900)), 1600, 900),
            };
            rig.draw();
            rig
        }

        fn draw(&mut self) {
            self.viewport.editor_overlay.clear();
            self.viewport.claims.clear();
            self.tool
                .draw(
                    &mut ToolContext {
                        session: &mut self.session,
                        scene: &mut self.scene,
                        view: &view(),
                    },
                    &mut self.viewport,
                )
                .unwrap();
        }

        fn gesture(&mut self, gesture: Gesture) -> bool {
            let taken = self
                .tool
                .on_gesture(
                    &mut ToolContext {
                        session: &mut self.session,
                        scene: &mut self.scene,
                        view: &view(),
                    },
                    &gesture,
                )
                .unwrap();
            self.draw();
            taken
        }

        fn command(&mut self, command: &str) -> bool {
            let taken = self
                .tool
                .on_command(
                    &mut ToolContext {
                        session: &mut self.session,
                        scene: &mut self.scene,
                        view: &view(),
                    },
                    command,
                )
                .unwrap();
            self.draw();
            taken
        }

        fn tap(&mut self, at: Vec2) -> bool {
            self.gesture(Gesture::Tap {
                device: PointerDevice::Mouse,
                position: at,
                modifiers: Modifiers::default(),
            })
        }

        fn drag(&mut self, from: Vec2, to: Vec2) {
            let point = |position| StrokePoint {
                position,
                pressure: 1.0,
                tilt: Vec2::new(0.0, 0.0),
                contact_size: 0.0,
                time: 0.0,
            };
            self.gesture(Gesture::DragBegin {
                device: PointerDevice::Mouse,
                point: point(from),
                modifiers: Modifiers::default(),
                buttons: Buttons {
                    primary: true,
                    ..Default::default()
                },
            });
            self.gesture(Gesture::Drag {
                device: PointerDevice::Mouse,
                point: point(to),
            });
            self.gesture(Gesture::DragEnd {
                device: PointerDevice::Mouse,
                point: point(to),
            });
        }

        fn node(&self, name: &str) -> &Node {
            self.tool
                .nodes()
                .iter()
                .find(|node| node.prim.name == name)
                .unwrap()
        }

        fn centre(&self, name: &str) -> Vec2 {
            let node = self.node(name);
            self.tool
                .to_screen(Vec2::new(node.at.x + node.width * 0.5, node.at.y + 12.0))
        }

        fn pin(&self, name: &str, input: bool, pin: &str) -> Vec2 {
            let node = self.node(name);
            let property = format!("{}.{pin}", node.path);
            let index = node
                .rows
                .iter()
                .position(|row| {
                    row.property
                        .is_some_and(|p| self.scene.path_text(p).ok().as_deref() == Some(&property))
                })
                .unwrap();
            self.tool.to_screen(node.port(input, Some(index)))
        }

        fn declare(&mut self, prim: &str, name: &str) -> PathId {
            self.declare_as(prim, name, "double")
        }

        fn declare_as(&mut self, prim: &str, name: &str, type_name: &str) -> PathId {
            let prim = self.scene.path_id(prim).unwrap();
            self.scene
                .apply(&Transaction {
                    label: "declare".into(),
                    commands: vec![Command::CreateAttribute {
                        prim,
                        name: name.into(),
                        type_name: type_name.into(),
                    }],
                })
                .unwrap();
            let path = format!("{}.{name}", self.scene.path_text(prim).unwrap());
            self.scene.path_id(&path).unwrap()
        }
    }

    #[test]
    fn nodes_added_one_by_one_never_land_on_each_other() {
        // Operators added to a mesh one after another have no authored
        // place: each is laid out fresh while the others keep theirs.
        let mut rig = Rig::new();
        for index in 1..=4 {
            rig.scene
                .apply(&Transaction {
                    label: "add".into(),
                    commands: vec![Command::DefinePrim {
                        path: format!("/Rig/Mover{index}"),
                        type_name: "RigExecMatrixMover".into(),
                    }],
                })
                .unwrap();
            rig.draw();
            let nodes = rig.tool.nodes();
            for (i, a) in nodes.iter().enumerate() {
                for b in &nodes[i + 1..] {
                    let (a_box, b_box) = (a.rect(), b.rect());
                    let overlap = a_box.min.x < b_box.max.x
                        && b_box.min.x < a_box.max.x
                        && a_box.min.y < b_box.max.y
                        && b_box.min.y < a_box.max.y;
                    assert!(!overlap, "{} covers {}", b.prim.name, a.prim.name);
                }
            }
        }
    }

    #[test]
    fn the_rigs_children_are_the_nodes_and_a_tap_selects_one() {
        let mut rig = Rig::new();
        let root = rig.scene.path_id("/Rig").unwrap();
        assert_eq!(rig.tool.container(), Some(root));
        assert!(rig.tool.node_count() > 1);
        assert!(rig.viewport.dim_scene > 0.0);
        assert_eq!(rig.viewport.claims.len(), 1);
        let name = rig.tool.nodes()[0].prim.name.clone();
        let prim = rig.tool.nodes()[0].prim.path;
        assert!(rig.tap(rig.centre(&name)));
        assert_eq!(rig.session.selection.lead(), Some(prim));
        // Empty graph clears the selection.
        let empty = Vec2::new(rig.tool.area.min.x + 3.0, rig.tool.area.max.y - 60.0);
        rig.tap(empty);
        assert_eq!(rig.session.selection.lead(), None);
    }

    #[test]
    fn zoomed_out_too_far_for_titles_a_node_still_shows_its_name() {
        let mut rig = Rig::new();
        let name = rig.tool.nodes()[0].prim.name.clone();
        let sized = |rig: &Rig, size: f32| {
            let list = &rig.viewport.editor_overlay;
            list.prims.iter().any(|p| {
                p.kind == ovrig_types::draw::PrimKind::Text
                    && (p.extra - size).abs() < 1e-3
                    && list.text[p.first as usize..(p.first + p.count) as usize] == name
            })
        };
        rig.tool.scale = 1.0;
        rig.draw();
        assert!(sized(&rig, TITLE_FONT), "the title reads at full size");
        rig.tool.scale = 0.2;
        rig.draw();
        assert!(!sized(&rig, TITLE_FONT * 0.2), "no title too small to read");
        assert!(
            sized(&rig, OVERVIEW_FONT),
            "the name is drawn at a size of its own"
        );
    }

    #[test]
    fn a_node_drag_authors_its_place_as_one_undo_step() {
        let mut rig = Rig::new();
        let name = rig.tool.nodes()[0].prim.name.clone();
        let before = rig.node(&name).at;
        assert!(!rig.node(&name).placed);
        let from = rig.centre(&name);
        let scale = rig.tool.scale;
        rig.drag(
            from,
            Vec2::new(from.x + 50.0 * scale, from.y + 30.0 * scale),
        );
        let after = rig.node(&name).at;
        assert!(rig.node(&name).placed);
        assert!((after.x - before.x - 50.0).abs() < 1.0);
        assert!((after.y - before.y - 30.0).abs() < 1.0);
        rig.scene.undo().unwrap();
        rig.draw();
        assert!(!rig.node(&name).placed);
    }

    #[test]
    fn a_wire_drawn_between_pins_connects_and_delete_takes_it_off() {
        let mut rig = Rig::new();
        let (a, b) = (
            rig.tool.nodes()[0].path.clone(),
            rig.tool.nodes()[1].path.clone(),
        );
        let (an, bn) = (
            rig.tool.nodes()[0].prim.name.clone(),
            rig.tool.nodes()[1].prim.name.clone(),
        );
        let out = rig.declare(&a, "outputs:value");
        let input = rig.declare(&b, "inputs:value");
        rig.draw();
        rig.command("noodles.frame");
        let (from, to) = (
            rig.pin(&an, false, "outputs:value"),
            rig.pin(&bn, true, "inputs:value"),
        );
        rig.drag(from, to);
        assert_eq!(rig.scene.property_links(input), vec![out]);
        assert_eq!(rig.tool.wires().len(), 1);
        // Tapping the wired input picks its wire; delete disconnects it.
        let to = rig.pin(&bn, true, "inputs:value");
        rig.tap(to);
        assert!(rig.command("noodles.delete"));
        assert!(rig.scene.property_links(input).is_empty());
        rig.scene.undo().unwrap();
        assert_eq!(rig.scene.property_links(input), vec![out]);
        // Pulled off its input and dropped on nothing, the wire goes too.
        rig.draw();
        let to = rig.pin(&bn, true, "inputs:value");
        rig.drag(to, Vec2::new(to.x - 40.0, to.y + 200.0));
        assert!(rig.scene.property_links(input).is_empty());
    }

    #[test]
    fn delete_deactivates_and_the_type_ahead_makes_a_prim() {
        let mut rig = Rig::new();
        let name = rig.tool.nodes()[0].prim.name.clone();
        let count = rig.tool.node_count();
        rig.tap(rig.centre(&name));
        assert!(rig.command("graph_editor.delete"));
        assert!(!rig.node(&name).prim.active);
        rig.scene.undo().unwrap();
        rig.draw();
        assert!(rig.node(&name).prim.active);

        assert!(rig.command("noodles.create"));
        assert!(rig.tool.wants_text());
        let types = rig.scene.prim_types();
        let wanted = types[0].clone();
        let mut ctx = ToolContext {
            session: &mut rig.session,
            scene: &mut rig.scene,
            view: &view(),
        };
        rig.tool.create(&mut ctx, &wanted).unwrap();
        rig.draw();
        assert!(!rig.tool.wants_text());
        assert_eq!(rig.tool.node_count(), count + 1);
        let made = rig.session.selection.lead().unwrap();
        assert!(rig
            .tool
            .nodes()
            .iter()
            .any(|n| n.prim.path == made && n.placed));
    }

    #[test]
    fn a_name_after_the_type_names_the_prim_and_scripts_find_its_parts() {
        let mut rig = Rig::new();
        let count = rig.tool.node_count();
        let make = |rig: &mut Rig, typed: &str| {
            assert!(rig.command("noodles.create"));
            for input in [TextInput::Insert(typed.into()), TextInput::Submit] {
                let mut ctx = ToolContext {
                    session: &mut rig.session,
                    scene: &mut rig.scene,
                    view: &view(),
                };
                rig.tool.on_text(&mut ctx, &input).unwrap();
            }
            rig.draw();
        };
        // Part of a type's name, then the prim's own.
        make(&mut rig, "control Elbow_Ctrl");
        assert!(!rig.tool.wants_text());
        assert_eq!(rig.tool.node_count(), count + 1);
        assert_eq!(rig.node("Elbow_Ctrl").prim.type_name, "RigExecControl");
        let made = rig.session.selection.lead().unwrap();
        assert_eq!(rig.scene.path_text(made).unwrap(), "/Rig/Elbow_Ctrl");
        // A name that is taken, or that can't be a prim's, makes nothing
        // and leaves the field open to fix it.
        for typed in ["Xform Elbow_Ctrl", "Xform 2nd", "Xform has-dash"] {
            make(&mut rig, typed);
            assert!(rig.tool.wants_text(), "{typed}");
            assert_eq!(rig.tool.node_count(), count + 1, "{typed}");
            rig.tool.creating = None;
        }
        // With no name the type and a number name it, past those taken.
        make(&mut rig, "control");
        assert!(rig.tool.nodes().iter().any(|n| n.prim.name == "Control1"));

        // A script finds a node's title and its ports by name.
        let pane = view().rect;
        let name = rig.tool.nodes()[0].prim.name.clone();
        let path = rig.tool.nodes()[0].path.clone();
        rig.declare(&path, "outputs:value");
        rig.draw();
        rig.command("noodles.frame");
        let centre = rig.centre(&name);
        assert_eq!(rig.tool.target(pane, &format!("node:{name}")), Some(centre));
        let port = rig.pin(&name, false, "outputs:value");
        assert_eq!(
            rig.tool.target(pane, &format!("out:{name}.value")),
            Some(port)
        );
        assert_eq!(rig.tool.target(pane, "node:Nothing"), None);
        assert_eq!(rig.tool.target(pane, &format!("out:{name}.nothing")), None);
        // A node out of view is brought into it.
        rig.tool.pan = Vec2::new(-50_000.0, -50_000.0);
        let at = rig.tool.target(pane, &format!("node:{name}")).unwrap();
        assert!(rig.tool.area.contains(at), "{at:?}");
        assert_eq!(at, rig.centre(&name));
        // A node whose title is out of view but whose body is in it is
        // found on its body, and the view stays put: panning to the title
        // would carry the graph under a drag's pointer.
        for i in 0..16 {
            rig.declare("/Rig/Elbow_Ctrl", &format!("inputs:p{i:02}"));
        }
        rig.draw();
        let ctrl = rig
            .tool
            .nodes()
            .iter()
            .position(|n| n.prim.name == "Elbow_Ctrl")
            .unwrap();
        let rect = rig.tool.nodes()[ctrl].rect();
        assert!(rect.height() * rig.tool.scale > 300.0, "{rect:?}");
        let pan = Vec2::new(rect.min.x - 60.0, rect.min.y + 80.0 / rig.tool.scale);
        rig.tool.pan = pan;
        let title = Vec2::new(rect.min.x + rect.width() * 0.5, rect.min.y + 12.0);
        assert!(!rig.tool.in_clear(rig.tool.to_screen(title)));
        let at = rig.tool.target(pane, "node:Elbow_Ctrl").unwrap();
        assert_eq!(rig.tool.pan, pan);
        assert!(rig.tool.in_clear(at), "{at:?}");
        assert!(
            matches!(rig.tool.hit(at), Some(Hit::Node(index)) if index == ctrl),
            "a tap there selects the node"
        );
        // A node brought in with the middle of its title under the minimap
        // and its body under it too is found on the clear part of its
        // title, past the fold caret, and the view stays put. (Control1
        // went under Elbow_Ctrl's title before Elbow_Ctrl grew; it moves
        // aside first, so nothing covers that title.)
        let made = rig
            .tool
            .nodes()
            .iter()
            .position(|n| n.prim.name == "Control1")
            .unwrap();
        rig.tool.nodes[made].at.x += 2000.0;
        let map = rig.tool.map_rect();
        let scale = rig.tool.scale;
        let width = rig.tool.nodes()[ctrl].width;
        let caret = (MARGIN_H + TITLE_FONT * 0.75) * scale;
        let shown = Vec2::new(map.min.x - caret - 40.0, map.min.y + 4.0);
        assert!(width * scale * 0.5 > caret + 40.0, "{width}");
        let pan = Vec2::new(
            rect.min.x - (shown.x - rig.tool.area.min.x) / scale,
            rect.min.y - (shown.y - rig.tool.area.min.y) / scale,
        );
        rig.tool.pan = pan;
        let title = Vec2::new(rect.min.x + width * 0.5, rect.min.y + 12.0);
        assert!(map.contains(rig.tool.to_screen(title)));
        assert_eq!(rig.tool.visible_body(&rig.tool.nodes()[ctrl]), None);
        let at = rig.tool.target(pane, "node:Elbow_Ctrl").unwrap();
        assert_eq!(rig.tool.pan, pan);
        assert!(rig.tool.in_clear(at), "{at:?}");
        assert!(at.x < map.min.x - 12.0, "{at:?} {map:?}");
        assert_eq!(at.y, rig.tool.to_screen(title).y);
        assert!(
            matches!(rig.tool.hit(at), Some(Hit::Node(index)) if index == ctrl),
            "a tap there selects the node, not its fold caret"
        );
    }

    #[test]
    fn a_class_is_built_once_and_each_prim_made_from_it_opens_as_tidy() {
        let mut rig = Rig::new();
        let make = |rig: &mut Rig, typed: &str| {
            assert!(rig.command("noodles.create"));
            for input in [TextInput::Insert(typed.into()), TextInput::Submit] {
                let mut ctx = ToolContext {
                    session: &mut rig.session,
                    scene: &mut rig.scene,
                    view: &view(),
                };
                rig.tool.on_text(&mut ctx, &input).unwrap();
            }
            rig.draw();
        };
        let root = rig.scene.path_id("/Rig").unwrap();
        rig.session.selection.apply(SelectMode::Replace, &[root]);
        rig.draw();
        assert!(rig.command("noodles.enter"));
        rig.draw();
        // A class, named after the word Class; with no name it is Class1,
        // renamed like any prim.
        make(&mut rig, "Class");
        assert!(!rig.tool.wants_text());
        assert!(rig.node("Class1").prim.class);
        assert!(rig.command("noodles.rename"));
        for input in [TextInput::Insert("Finger".into()), TextInput::Submit] {
            let mut ctx = ToolContext {
                session: &mut rig.session,
                scene: &mut rig.scene,
                view: &view(),
            };
            rig.tool.on_text(&mut ctx, &input).unwrap();
        }
        rig.draw();
        assert!(!rig.tool.wants_text());
        let class = rig.node("Finger");
        assert!(class.prim.class);
        assert_eq!(class.subtitle(), "class");
        assert_eq!(class.tint(), CLASS_TINT);
        // Built inside like any prim: a control, its caret shut, and a
        // constraint with its inputs folded.
        assert!(rig.command("noodles.enter"));
        rig.draw();
        assert_eq!(rig.tool.container(), rig.scene.path_id("/Rig/Finger").ok());
        make(&mut rig, "Control ProxCtrl");
        assert!(rig.command("noodles.collapse"));
        make(&mut rig, "Xform ProxParent");
        rig.declare("/Rig/Finger/ProxParent", "inputs:weight");
        rig.draw();
        let parent = rig
            .tool
            .nodes()
            .iter()
            .position(|n| n.prim.name == "ProxParent")
            .unwrap();
        let group = rig.tool.nodes()[parent]
            .rows
            .iter()
            .position(|row| row.name == "inputs")
            .unwrap();
        rig.tool.toggle_fold(parent, group);
        rig.draw();
        let inside = rig.node("ProxCtrl");
        assert!(inside.prim.class && inside.collapsed);
        assert_eq!(
            inside.subtitle(),
            "RigExecControl",
            "only the class says class"
        );
        assert!(rig.command("noodles.up"));
        rig.draw();
        // A prim made from it: the class's name, then its own.
        assert!(rig.command("noodles.create"));
        let words = rig
            .tool
            .creating
            .as_ref()
            .unwrap()
            .field
            .completions()
            .to_vec();
        assert!(words.contains(&"Finger".to_string()) && words.contains(&"Class".to_string()));
        rig.tool.creating = None;
        // With no name it is named for its class and a number.
        make(&mut rig, "Finger");
        assert!(!rig.tool.wants_text());
        assert_eq!(rig.node("Finger1").subtitle(), "instance of Finger");
        rig.scene.undo().unwrap();
        rig.draw();
        make(&mut rig, "Finger Index");
        let index = rig.node("Index");
        assert!(!index.prim.class);
        assert_eq!(index.subtitle(), "instance of Finger");
        assert_eq!(index.tint(), CLASS_TINT);
        let made = rig.session.selection.lead().unwrap();
        assert_eq!(rig.scene.path_text(made).unwrap(), "/Rig/Index");
        let arcs = rig.scene.arcs(made);
        assert!(
            arcs.iter()
                .any(|a| a.kind == ArcKind::Inherit && a.target == "/Rig/Finger"),
            "{arcs:?}"
        );
        assert_eq!(rig.session.history.undo(), Some("Create Index"));
        rig.session.history.redo();
        // Inside, it holds the class's prims, its own and not the class's,
        // shut and folded as the class's were left, on the class's view.
        let class_view = rig.tool.views[&rig.scene.path_id("/Rig/Finger").ok()];
        assert!(rig.command("noodles.enter"));
        rig.draw();
        assert_eq!((rig.tool.pan, rig.tool.scale), class_view);
        let ctrl = rig.node("ProxCtrl");
        assert_eq!(ctrl.path, "/Rig/Index/ProxCtrl");
        assert!(!ctrl.prim.class && ctrl.collapsed);
        assert_eq!(ctrl.tint(), header("RigExecControl"));
        let ctrl = ctrl.prim.path;
        let parent = rig.node("ProxParent").prim.path;
        assert!(rig.tool.folds.contains(&(parent, "inputs".to_string())));
        // Its own caret stays its own.
        rig.session.selection.apply(SelectMode::Replace, &[ctrl]);
        assert!(rig.command("noodles.collapse"));
        rig.draw();
        assert!(!rig.node("ProxCtrl").collapsed);
        let twin = rig.scene.path_id("/Rig/Finger/ProxCtrl").unwrap();
        assert_eq!(rig.tool.collapsed.get(&twin), Some(&true));
        // Nothing in a class is offered to bring in: it is never posed.
        rig.tool.open_bring(
            &mut ToolContext {
                session: &mut rig.session,
                scene: &mut rig.scene,
                view: &view(),
            },
            Vec2::new(400.0, 300.0),
        );
        let offered = rig
            .tool
            .creating
            .as_ref()
            .unwrap()
            .field
            .completions()
            .to_vec();
        assert!(
            !offered.iter().any(|p| p.starts_with("/Rig/Finger")),
            "{offered:?}"
        );
    }

    #[test]
    fn a_second_tap_on_a_title_renames_and_enter_is_on_the_first_ring() {
        let mut rig = Rig::new();
        let typing = |rig: &mut Rig, inputs: Vec<TextInput>| {
            for input in inputs {
                let mut ctx = ToolContext {
                    session: &mut rig.session,
                    scene: &mut rig.scene,
                    view: &view(),
                };
                rig.tool.on_text(&mut ctx, &input).unwrap();
            }
            rig.draw();
        };
        // With nothing selected the ring has no Enter; with a node it is a
        // wedge of its own, beside the Node wedge that renames.
        let ids = |rig: &Rig| -> Vec<String> {
            rig.tool
                .menu_items(&rig.session)
                .iter()
                .map(|item| item.id.clone())
                .collect()
        };
        assert_eq!(
            ids(&rig),
            [
                "noodles.create",
                "noodles.bring",
                "noodles.view",
                "noodles.up"
            ]
        );
        let root = rig.scene.path_id("/Rig").unwrap();
        rig.session.selection.apply(SelectMode::Replace, &[root]);
        rig.draw();
        assert_eq!(
            ids(&rig),
            [
                "noodles.create",
                "noodles.bring",
                "noodles.view",
                "noodles.up",
                "noodles.enter",
                "noodles.node"
            ]
        );
        let ring = rig.tool.menu_items(&rig.session);
        let node = ring.iter().find(|item| item.id == "noodles.node").unwrap();
        assert!(node.children.iter().any(|item| item.id == "noodles.rename"));
        let view_ring = ring.iter().find(|item| item.id == "noodles.view").unwrap();
        assert!(view_ring
            .children
            .iter()
            .any(|item| item.id == "noodles.frame"));
        assert!(rig.command("noodles.enter"));
        assert_eq!(rig.tool.container(), Some(root));

        // Tab, the type, Enter: the prim is named for its type.
        assert!(rig.command("noodles.create"));
        typing(
            &mut rig,
            vec![TextInput::Insert("control".into()), TextInput::Submit],
        );
        let made = rig.node("Control1").prim.path;
        // Two taps on its title open a field over it holding the name,
        // all selected, so the new name replaces it.
        // (A script finds the title bar, bringing it into view first.)
        let pane = view().rect;
        let title = rig.tool.target(pane, "title:Control1").unwrap();
        assert_eq!(title, rig.centre("Control1"));
        rig.tap(title);
        assert!(!rig.tool.wants_text());
        rig.tap(title);
        assert!(rig.tool.wants_text());
        let creating = rig.tool.creating.as_ref().unwrap();
        assert_eq!(creating.rename, Some(made));
        assert_eq!(creating.field.text(), "Control1");
        assert!(creating.field.is_selected());
        assert!(rig.tool.describe().unwrap().contains("renaming"));
        typing(
            &mut rig,
            vec![TextInput::Insert("ElbowCtrl".into()), TextInput::Submit],
        );
        assert!(!rig.tool.wants_text());
        assert!(rig.tool.nodes().iter().all(|n| n.prim.name != "Control1"));
        let renamed = rig.node("ElbowCtrl").prim.path;
        assert_eq!(rig.session.selection.lead(), Some(renamed));
        assert_eq!(rig.scene.path_text(renamed).unwrap(), "/Rig/ElbowCtrl");
        // One undo step puts the old name back, and redo the new one.
        rig.scene.undo().unwrap();
        rig.draw();
        assert!(rig.tool.nodes().iter().any(|n| n.prim.name == "Control1"));
        rig.scene.redo().unwrap();
        rig.draw();
        assert!(rig.tool.nodes().iter().any(|n| n.prim.name == "ElbowCtrl"));

        // A sibling's name, or one that can't name a prim, keeps the field
        // open with a note; Escape leaves the name as it was.
        let sibling = rig
            .tool
            .nodes()
            .iter()
            .find(|n| n.prim.name != "ElbowCtrl")
            .map(|n| n.prim.name.clone())
            .unwrap();
        assert!(rig.command("noodles.rename"));
        for typed in [sibling.as_str(), "2nd"] {
            typing(
                &mut rig,
                vec![TextInput::Insert(typed.into()), TextInput::Submit],
            );
            assert!(rig.tool.wants_text(), "{typed}");
            assert!(rig.tool.note.is_some(), "{typed}");
            rig.tool.creating.as_mut().unwrap().field.set_text("");
        }
        typing(&mut rig, vec![TextInput::Cancel]);
        assert!(!rig.tool.wants_text());
        assert!(rig.tool.nodes().iter().any(|n| n.prim.name == "ElbowCtrl"));
        // A second tap on the body collapses a node without children, as
        // it did (and enters one with them).
        rig.declare("/Rig/ElbowCtrl", "outputs:value");
        rig.draw();
        let body = {
            let node = rig.node("ElbowCtrl");
            assert!(!node.collapsed && !node.rows.is_empty());
            rig.tool.to_screen(Vec2::new(
                node.at.x + node.width * 0.5,
                node.rect().max.y - 6.0,
            ))
        };
        rig.tap(body);
        rig.tap(body);
        assert!(!rig.tool.wants_text());
        assert!(rig.node("ElbowCtrl").collapsed);
    }

    #[test]
    fn a_selection_elsewhere_leads_the_graph_and_up_goes_back() {
        let mut rig = Rig::new();
        let root = rig.scene.path_id("/Rig").unwrap();
        rig.session.selection.apply(SelectMode::Replace, &[root]);
        rig.draw();
        assert_eq!(rig.tool.container(), None);
        assert!(rig.tool.nodes().iter().any(|n| n.prim.path == root));
        assert!(rig.command("noodles.enter"));
        assert_eq!(rig.tool.container(), Some(root));
        assert!(rig.command("noodles.up"));
        assert_eq!(rig.tool.container(), None);
    }

    #[test]
    fn a_type_is_found_without_rigexec_and_a_prim_by_its_own_name() {
        let types: Vec<String> = [
            "RigExecControlRig",
            "RigExecControl",
            "RigExecParentConstraint",
            "RigExecRoot",
            "Xform",
        ]
        .iter()
        .map(|t| t.to_string())
        .collect();
        assert_eq!(
            type_for(&types, "Control").as_deref(),
            Some("RigExecControl")
        );
        assert_eq!(
            type_for(&types, "control").as_deref(),
            Some("RigExecControl")
        );
        assert_eq!(
            type_for(&types, "Parent").as_deref(),
            Some("RigExecParentConstraint")
        );
        assert_eq!(type_for(&types, "Root").as_deref(), Some("RigExecRoot"));
        assert_eq!(type_for(&types, "xform").as_deref(), Some("Xform"));
        assert_eq!(type_for(&types, "Bone"), None);

        let paths: Vec<String> = [
            "/CyborgArm/Socket/Shoulder/Elbow/Elbow_Plate",
            "/CyborgArm/Socket/Shoulder/Elbow",
            "/CyborgArm/Rig/ElbowCtrl",
            "/CyborgArm/Socket/Shoulder/Elbow/Wrist/Elbow",
        ]
        .iter()
        .map(|p| p.to_string())
        .collect();
        assert_eq!(
            named(&paths, "Elbow").map(String::as_str),
            Some("/CyborgArm/Socket/Shoulder/Elbow")
        );
        assert_eq!(
            named(&paths, "/CyborgArm/Rig/ElbowCtrl").map(String::as_str),
            Some("/CyborgArm/Rig/ElbowCtrl")
        );
        assert_eq!(named(&paths, "Elb"), None, "a part is left to the field");
    }

    #[test]
    fn bring_in_shows_a_prim_from_elsewhere_so_a_wire_can_reach_it() {
        let mut rig = Rig::new();
        let root = rig.scene.path_id("/Rig").unwrap();
        let hand = rig.scene.path_id("/Rig/Arm_L/hand_ctl").unwrap();
        let pole = rig.scene.path_id("/Rig/Arm_L/pole_ctl").unwrap();
        let sources = rig.scene.path_id("/Rig/Root_ctl.rigExec:sources").unwrap();
        rig.scene
            .apply(&Transaction {
                label: "wire".into(),
                commands: vec![Command::SetTargets {
                    relationship: sources,
                    targets: vec![hand],
                }],
            })
            .unwrap();
        rig.draw();
        // From the rig's own children the hand is out of reach, inside Arm_L.
        let said = rig.tool.describe().unwrap();
        assert!(
            said.contains("Root_ctl.rigExec:sources>Arm_L.(prim)"),
            "{said}"
        );

        let bring = |rig: &mut Rig, typed: &str| {
            assert!(rig.command("noodles.bring"));
            assert!(rig.tool.describe().unwrap().contains("bringing"));
            for input in [TextInput::Insert(typed.into()), TextInput::Submit] {
                let mut ctx = ToolContext {
                    session: &mut rig.session,
                    scene: &mut rig.scene,
                    view: &view(),
                };
                rig.tool.on_text(&mut ctx, &input).unwrap();
            }
            rig.draw();
        };
        let authored = rig.scene.authored();
        bring(&mut rig, "hand_ctl");
        assert!(!rig.tool.wants_text());
        assert_eq!(
            rig.tool.container(),
            Some(root),
            "the graph stays where it is"
        );
        assert!(rig.node("hand_ctl").guest);
        assert_eq!(rig.session.selection.lead(), Some(hand));
        let said = rig.tool.describe().unwrap();
        assert!(said.contains("guest:hand_ctl"), "{said}");
        assert!(
            said.contains("Root_ctl.rigExec:sources>hand_ctl.(prim)"),
            "{said}"
        );

        // A guest moves in this view only: nothing is authored on its prim.
        let before = rig.node("hand_ctl").at;
        let from = rig.centre("hand_ctl");
        rig.drag(from, Vec2::new(from.x + 60.0, from.y + 40.0));
        assert!(rig.node("hand_ctl").at.x > before.x);
        assert_eq!(rig.scene.authored(), authored);
        assert!(rig
            .scene
            .properties(hand)
            .iter()
            .all(|p| p.name != POSITION));

        // A relationship let go over a guest points at it.
        bring(&mut rig, "/Rig/Arm_L/pole_ctl");
        assert!(rig.node("pole_ctl").guest);
        let (hand_box, pole_box) = (rig.node("hand_ctl").rect(), rig.node("pole_ctl").rect());
        let overlap = hand_box.min.x < pole_box.max.x
            && hand_box.max.x > pole_box.min.x
            && hand_box.min.y < pole_box.max.y
            && hand_box.max.y > pole_box.min.y;
        assert!(!overlap, "the second guest does not cover the first");
        rig.command("noodles.frame");
        let from = rig.pin("Root_ctl", false, "rigExec:sources");
        rig.drag(from, rig.centre("pole_ctl"));
        assert_eq!(rig.scene.property_links(sources), vec![hand, pole]);

        // Taken out of the view, a guest's prim stays as it was.
        rig.tap(rig.centre("hand_ctl"));
        let ring = rig.tool.menu_items(&rig.session);
        let node = ring.iter().find(|item| item.id == "noodles.node").unwrap();
        assert!(node
            .children
            .iter()
            .any(|item| item.label == "Remove from view"));
        assert!(rig.command("noodles.delete"));
        assert!(rig.tool.nodes().iter().all(|n| n.prim.path != hand));
        assert!(rig.scene.prim_info(hand).unwrap().active);
        assert_eq!(rig.scene.property_links(sources), vec![hand, pole]);

        // Guests belong to their container's view and come back with it.
        assert!(rig.command("noodles.up"));
        assert!(rig.tool.nodes().iter().all(|n| n.prim.path != pole));
        rig.session.selection.apply(SelectMode::Replace, &[root]);
        rig.draw();
        assert!(rig.command("noodles.enter"));
        assert!(rig.node("pole_ctl").guest);
    }

    #[test]
    fn rows_are_listed_and_grouped_as_usdnoodles_does() {
        let property = |index: u64, name: &str, relationship: bool| PropertyInfo {
            path: PathId(index),
            name: name.to_string(),
            type_name: if relationship { "rel" } else { "double" }.to_string(),
            relationship,
            ..Default::default()
        };
        let listed = [
            property(1, "points", false),
            property(2, "inputs:a", false),
            property(3, "outputs:r", false),
            property(4, "xformOp:translate", false),
            property(5, "ui:nodegraph:node:pos", false),
            property(6, "xformOp:rotate", false),
            property(7, "skel:skeleton", true),
            property(8, "proxyPrim", true),
        ];
        let (rows, ports) = rows_of(&listed, &|_| false);
        let seen: Vec<(&str, RowKind)> = rows.iter().map(|r| (r.label.as_str(), r.kind)).collect();
        assert_eq!(
            seen,
            [
                ("points", RowKind::Plain),
                ("inputs", RowKind::Unfolded),
                ("a", RowKind::Child),
                ("outputs", RowKind::Unfolded),
                ("r", RowKind::Child),
                ("xformOp", RowKind::Unfolded),
                ("translate", RowKind::Child),
                ("rotate", RowKind::Child),
                ("skel", RowKind::Unfolded),
                ("skeleton", RowKind::Child),
                ("proxyPrim", RowKind::Plain),
            ]
        );
        // Only an outputs attribute is labelled on the right; a
        // relationship is a right port and nothing on the left.
        assert!(rows[4].output && !rows[4].relationship);
        assert!(rows[9].relationship && rows[10].relationship);
        assert!(!ports.contains_key(&PathId(5)));
        // A folded group is its header, where its pins' wires end.
        let (rows, ports) = rows_of(&listed, &|group| group == "xformOp");
        assert_eq!(rows.len(), 9);
        assert_eq!(rows[5].kind, RowKind::Folded);
        assert_eq!(ports[&PathId(4)], 5);
        assert_eq!(ports[&PathId(6)], 5);
    }

    #[test]
    fn schema_properties_lead_and_authored_ones_join_their_group() {
        let property = |index: u64, name: &str| PropertyInfo {
            path: PathId(index),
            name: name.to_string(),
            ..Default::default()
        };
        let listed = vec![
            property(1, "avars:smile"),
            property(2, "avars:tx"),
            property(3, "custom"),
            property(4, "purpose"),
            property(5, "visibility"),
        ];
        let schema = [PathId(4), PathId(2), PathId(5)];
        let names: Vec<String> = in_schema_order(listed.clone(), &schema)
            .into_iter()
            .map(|p| p.name)
            .collect();
        assert_eq!(
            names,
            ["purpose", "avars:tx", "avars:smile", "visibility", "custom"]
        );
        // With nothing declared the order is the scene's.
        assert_eq!(in_schema_order(listed.clone(), &[]), listed);
    }

    #[test]
    fn a_header_folds_its_group_and_the_caret_collapses_the_node() {
        let mut rig = Rig::new();
        let (path, name) = (
            rig.tool.nodes()[0].path.clone(),
            rig.tool.nodes()[0].prim.name.clone(),
        );
        rig.declare(&path, "tune:a");
        rig.declare(&path, "tune:b");
        rig.draw();
        rig.command("noodles.frame");
        let header = |rig: &Rig| {
            let node = rig.node(&name);
            let row = node.rows.iter().position(|r| r.name == "tune").unwrap();
            (row, node.rows[row].kind, node.rows.len())
        };
        let (row, kind, rows) = header(&rig);
        assert_eq!(kind, RowKind::Unfolded);
        let places = |rig: &Rig| -> Vec<(f32, f32)> {
            rig.tool.nodes().iter().map(|n| (n.at.x, n.at.y)).collect()
        };
        let (still, view) = (places(&rig), (rig.tool.pan, rig.tool.scale));
        // A tap on the header folds the group; a second tap on the folded
        // header's port opens it again.
        let node = rig.node(&name);
        let middle = Vec2::new(node.at.x + node.width * 0.5, node.port(true, Some(row)).y);
        let middle = rig.tool.to_screen(middle);
        rig.tap(middle);
        assert_eq!(header(&rig), (row, RowKind::Folded, rows - 2));
        assert_eq!(places(&rig), still);
        let port = rig.tool.to_screen(rig.node(&name).port(true, Some(row)));
        rig.tap(port);
        rig.tap(port);
        assert_eq!(header(&rig), (row, RowKind::Unfolded, rows));
        // The title's caret puts every row away.
        let node = rig.node(&name);
        let tall = node.size().y;
        let caret = rig.tool.to_screen(Vec2::new(
            node.at.x + MARGIN_H + 2.0,
            node.at.y + TITLE * 0.5,
        ));
        rig.tap(caret);
        assert!(rig.node(&name).collapsed);
        assert!(rig.node(&name).size().y < tall);
        assert!(rig
            .tool
            .describe()
            .unwrap()
            .contains(&format!("closed:{name}")));
        rig.tap(caret);
        assert!(!rig.node(&name).collapsed);
        // Nothing moved under the pointer: not a node, not the view.
        assert_eq!(places(&rig), still);
        assert_eq!((rig.tool.pan, rig.tool.scale), view);
    }

    #[test]
    fn scripts_find_carets_and_headers_and_each_wire_says_if_it_was_seen() {
        let mut rig = Rig::new();
        let (a, b) = (
            rig.tool.nodes()[0].path.clone(),
            rig.tool.nodes()[1].path.clone(),
        );
        let (an, bn) = (
            rig.tool.nodes()[0].prim.name.clone(),
            rig.tool.nodes()[1].prim.name.clone(),
        );
        let out = rig.declare(&a, "outputs:value");
        let input = rig.declare(&b, "inputs:value");
        rig.declare(&a, "tune:a");
        rig.declare(&a, "tune:b");
        rig.draw();
        rig.command("noodles.frame");
        let pane = view().rect;
        // The two nodes side by side at 100%, the rest far away.
        let others: Vec<usize> = (0..rig.tool.nodes().len())
            .filter(|&i| {
                ![an.as_str(), bn.as_str()].contains(&rig.tool.nodes()[i].prim.name.as_str())
            })
            .collect();
        for i in others {
            rig.tool.nodes[i].at.x += 50_000.0;
        }
        let ia = rig
            .tool
            .nodes()
            .iter()
            .position(|n| n.prim.name == an)
            .unwrap();
        let ib = rig
            .tool
            .nodes()
            .iter()
            .position(|n| n.prim.name == bn)
            .unwrap();
        rig.tool.nodes[ia].at = Vec2::new(0.0, 0.0);
        rig.tool.nodes[ib].at = Vec2::new(rig.tool.nodes[ia].width + 120.0, 0.0);
        rig.tool.scale = 1.0;
        rig.tool.pan = Vec2::new(-60.0, -80.0);
        rig.draw();

        // A script folds a group by its header and collapses a node by
        // its caret, so a lesson can keep nodes small enough to read.
        let fold = rig.tool.target(pane, &format!("fold:{an}.tune")).unwrap();
        rig.tap(fold);
        let node = rig.node(&an);
        let row = node.rows.iter().position(|r| r.name == "tune").unwrap();
        assert_eq!(node.rows[row].kind, RowKind::Folded);
        assert_eq!(rig.tool.target(pane, &format!("fold:{an}.nothing")), None);
        let wide = rig.node(&an).width;
        let caret = rig.tool.target(pane, &format!("caret:{an}")).unwrap();
        rig.tap(caret);
        assert!(rig.node(&an).collapsed);
        // Collapsed, it is only as wide as its title, and has no headers.
        assert!(rig.node(&an).width <= wide);
        assert_eq!(rig.tool.target(pane, &format!("fold:{an}.tune")), None);
        let caret = rig.tool.target(pane, &format!("caret:{an}")).unwrap();
        rig.tap(caret);
        assert!(!rig.node(&an).collapsed);

        // A wire drawn with both nodes whole on screen, at 100% or closer,
        // with the view still, is listed as seen.
        let wire = format!("{an}.value>{bn}.value");
        let (from, to) = (
            rig.pin(&an, false, "outputs:value"),
            rig.pin(&bn, true, "inputs:value"),
        );
        rig.drag(from, to);
        assert_eq!(rig.scene.property_links(input), vec![out]);
        let said = rig.tool.describe().unwrap();
        assert!(said.contains(&format!("seen:{wire}")), "{said}");
        assert!(!said.contains("unseen:"), "{said}");

        // Drawn again zoomed out, it is not: titles that small can't be
        // read in a video.
        rig.scene.undo().unwrap();
        rig.tool.scale = 0.5;
        rig.draw();
        let (from, to) = (
            rig.pin(&an, false, "outputs:value"),
            rig.pin(&bn, true, "inputs:value"),
        );
        rig.drag(from, to);
        let said = rig.tool.describe().unwrap();
        assert!(said.contains(&format!("unseen:{wire}:zoom50")), "{said}");
        assert!(!said.contains(&format!("seen:{wire} ")), "{said}");

        // And with the other node pushed past the pane's edge, it is cut.
        rig.scene.undo().unwrap();
        rig.tool.scale = 1.0;
        let edge = rig
            .tool
            .to_graph(Vec2::new(rig.tool.clear_rect().max.x, 0.0))
            .x;
        rig.tool.nodes[ib].at.x = edge - 40.0;
        rig.draw();
        let (from, to) = (
            rig.pin(&an, false, "outputs:value"),
            rig.pin(&bn, true, "inputs:value"),
        );
        rig.drag(from, to);
        let said = rig.tool.describe().unwrap();
        assert!(said.contains(&format!("unseen:{wire}:cut:{bn}")), "{said}");

        // A relationship dropped on a node from below its middle ends at
        // the node's bottom, so the wire never loops over the node.
        let node = rig.node(&bn);
        let rect = node.rect();
        let (end, up) = node.top(Vec2::new(rect.min.x, rect.max.y + 100.0));
        assert!(up);
        assert_eq!(end.y, rect.max.y);
        let (end, up) = node.top(Vec2::new(rect.min.x, rect.min.y - 100.0));
        assert!(!up);
        assert_eq!(end.y, rect.min.y);
    }

    #[test]
    fn a_wire_let_go_on_a_title_is_unseen_and_drop_finds_a_clear_spot() {
        let mut rig = Rig::new();
        let (a, an, bn) = (
            rig.tool.nodes()[0].path.clone(),
            rig.tool.nodes()[0].prim.name.clone(),
            rig.tool.nodes()[1].prim.name.clone(),
        );
        rig.declare_as(&a, "rigExec:sources", "rel");
        rig.draw();
        let pane = view().rect;
        // The two nodes at 100%, the target below and right of the source,
        // the rest far away.
        for i in 0..rig.tool.nodes().len() {
            let name = rig.tool.nodes()[i].prim.name.clone();
            let width = rig.tool.nodes()[i].width;
            rig.tool.nodes[i].at = if name == an {
                Vec2::new(0.0, 0.0)
            } else if name == bn {
                Vec2::new(width + 200.0, 260.0)
            } else {
                Vec2::new(50_000.0, 0.0)
            };
        }
        rig.tool.scale = 1.0;
        rig.tool.pan = Vec2::new(-80.0, -100.0);
        rig.draw();
        let from = rig.pin(&an, false, "rigExec:sources");
        let point = |position| StrokePoint {
            position,
            pressure: 1.0,
            tilt: Vec2::new(0.0, 0.0),
            contact_size: 0.0,
            time: 0.0,
        };

        // Let go on the middle of the target's name, the held pointer
        // drawn over the video hides part of it: the wire is made, but
        // not listed as seen.
        let words = rig.tool.title_rects(rig.node(&bn));
        assert!(!words.is_empty());
        let on_name = Vec2::new(
            (words[0].min.x + words[0].max.x) * 0.5,
            (words[0].min.y + words[0].max.y) * 0.5,
        );
        rig.drag(from, on_name);
        let said = rig.tool.describe().unwrap();
        assert!(said.contains(&format!(":covered:{bn}")), "{said}");
        rig.scene.undo().unwrap();
        rig.draw();

        // A script that lets go at drop:NAME lets go on the target's
        // title where the pointer hides no word of either title, there or
        // halfway along, and the wire is seen.
        rig.gesture(Gesture::DragBegin {
            device: PointerDevice::Mouse,
            point: point(from),
            modifiers: Modifiers::default(),
            buttons: Buttons {
                primary: true,
                ..Default::default()
            },
        });
        rig.gesture(Gesture::Drag {
            device: PointerDevice::Mouse,
            point: point(Vec2::new(from.x + 20.0, from.y + 20.0)),
        });
        let spot = rig.tool.target(pane, &format!("drop:{bn}")).unwrap();
        let node = rig.node(&bn);
        let head = rig.tool.head_rect(node);
        assert!(head.contains(spot), "{spot:?} off the title bar {head:?}");
        let halfway = Vec2::new((from.x + spot.x) * 0.5, (from.y + spot.y) * 0.5);
        let mut words = rig.tool.title_rects(node);
        words.extend(rig.tool.title_rects(rig.node(&an)));
        for word in &words {
            assert!(!hides(spot, *word) && !hides(halfway, *word), "{word:?}");
        }
        rig.gesture(Gesture::Drag {
            device: PointerDevice::Mouse,
            point: point(spot),
        });
        rig.gesture(Gesture::DragEnd {
            device: PointerDevice::Mouse,
            point: point(spot),
        });
        let said = rig.tool.describe().unwrap();
        assert!(said.contains(&format!("seen:{an}.")), "{said}");
        assert!(!said.contains("unseen:"), "{said}");
        // Without a wire being pulled, drop:NAME is just on the node.
        assert!(rig.tool.target(pane, &format!("drop:{bn}")).is_some());
    }

    #[test]
    fn an_empty_container_opens_at_a_readable_zoom() {
        let mut rig = Rig::new();
        rig.scene
            .apply(&Transaction {
                label: "make".into(),
                commands: vec![Command::DefinePrim {
                    path: "/Rig/Empty".into(),
                    type_name: "Scope".into(),
                }],
            })
            .unwrap();
        rig.tool.scale = 1.21;
        let empty = rig.scene.path_id("/Rig/Empty").unwrap();
        rig.tool.go(Some(empty));
        rig.draw();
        assert_eq!(rig.tool.node_count(), 0);
        assert!((rig.tool.scale - 1.21).abs() < 0.001, "{}", rig.tool.scale);
        rig.tool.scale = 0.3;
        rig.command("noodles.frame");
        assert_eq!(rig.tool.scale, 1.0);
    }

    #[test]
    fn a_node_reaching_past_the_pane_is_cut_to_it_and_not_dropped() {
        let area = Rect::from_xywh(100.0, 100.0, 400.0, 300.0);
        // Taller than the pane, as an expanded node zoomed in is.
        let tall = Rect::from_xywh(200.0, 50.0, 120.0, 500.0);
        assert_eq!(
            cut(tall, area),
            Some(Rect::from_xywh(200.0, 100.0, 120.0, 300.0))
        );
        assert_eq!(cut(Rect::from_xywh(600.0, 100.0, 50.0, 50.0), area), None);
        // A wire keeps the stretches of it that are in the pane.
        let wire = [
            Vec2::new(50.0, 200.0),
            Vec2::new(150.0, 200.0),
            Vec2::new(250.0, 200.0),
            Vec2::new(250.0, 450.0),
            Vec2::new(300.0, 300.0),
            Vec2::new(350.0, 300.0),
        ];
        let runs = runs_inside(&wire, area);
        assert_eq!(runs.len(), 2);
        assert_eq!(runs[0], wire[1..3].to_vec());
        assert_eq!(runs[1], wire[4..6].to_vec());
    }

    #[test]
    fn places_parse_as_the_scene_prints_them() {
        assert_eq!(parse_place("(120, -40.5)"), Some(Vec2::new(120.0, -40.5)));
        assert_eq!(parse_place("12 7"), Some(Vec2::new(12.0, 7.0)));
        assert_eq!(parse_place("(1, 2, 3)"), None);
        assert_eq!(parse_place(""), None);
    }
}
