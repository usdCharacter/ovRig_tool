//! Graph editor.
//!
//! The selected controls' animation curves over the whole viewport, the
//! scene dimmed beneath and the timeline still live below; docked, in a
//! lane along the viewport's bottom on the timeline's own frame axis, the
//! scene lit above. Each animated channel draws in its axis colour (x red,
//! y green, z blue, rspin yellow) with its keys; selected keys show their
//! tangent handles. G opens and closes it.
//!
//! A tap selects a key (Shift toggles, Ctrl or the eraser removes); a drag
//! from a key moves the selected keys, on whole frames unless Ctrl is held,
//! along one axis while Shift is held; a drag from empty space draws a
//! marquee. Two fingers pan and zoom; with a mouse, Alt or the middle button
//! pans, Alt+Shift zooms and the wheel zooms about the pointer. A frames all
//! curves, F the selected keys, I keys the curves at the current frame and
//! Delete removes the selected keys. The marking menu's Graph ring sets tangents (auto, spline, linear,
//! flat, step; both sides, in or out), breaks and unifies them, and sets
//! what each curve does before its first key and after its last.
//!
//! The same tangent edits sit on a bar at the plot's top right: a button
//! a type, a side button that steps through both sides, in and out, and
//! Break or Unify, whichever the selected keys are not. The bar's types
//! go to the side it shows. T steps the selected keys to the next type and
//! B breaks or unifies them.
//!
//! A drag on a handle's end turns the tangent and, with weighted handles,
//! sets its length; a unified key's other side turns too, and Shift holds
//! the handle to 45-degree steps. The Frame, Value and Pre fields along the
//! top show what the selected keys share and take a typed number: Enter or
//! a tap away takes it, Escape leaves it. A key
//! with a Pre value is dual-valued: it draws a second mark for the value it
//! arrives with, which drags on its own. A drag draws what it would do and
//! authors once, when it is let go.
//!
//! Along the top are the names of the curves. As in the usdview editor's
//! list of curves, the mark before a name hides and shows the curve, and
//! the name itself puts the curve on show alone; a second tap shows them
//! all again and Shift adds a curve to the ones on show or takes it out. A
//! curve that is not on show has its name dimmed and takes no edits. The
//! wheel over the names, or a tap on the count after them, goes through
//! the ones there is no room for.
//!
//! The floating editor moves by its title, the strip along its top, and is
//! sized by its bottom right corner; two taps on the title fill the
//! viewport again. The docked lane is as high as its top edge is dragged.
//! Both keep their place until the app closes.
//!
//! The Options ring switches weighted handles, the active animation
//! layer's curves in place of the blended channels, and docking. Buffer
//! curves keep each curve as it was before its first edit here: shown,
//! they draw grey beneath the curves, and Swap exchanges the two.
//!
//! Splines keep tangents and extrapolation; time samples move, key and
//! delete but have neither, and stay samples ([`Scene::curve`]).
//!
//! Replaces: graphEditorModel, graphEditorUI, graphModel, graphCanvas, graphScreen, pathCurveModel.

use crate::{picker, Tool, ToolContext, ToolInfo};
use ovrig_core::{Command, SelectMode, Session, Transaction};
use ovrig_input::{Gesture, TextInput};
use ovrig_overlay::{layers, theme, MenuItem, TextField, TextOutcome};
use ovrig_scene::Scene;
use ovrig_types::draw::DrawList;
use ovrig_types::{
    font, AnimLayer, ChannelType, CurveEdit, CurveInfo, CurveSource, Extrapolation, Interp, Key,
    KeySide, PathId, Rect, Result, Rgba, Tangent, Vec2,
};
use ovrig_viewport::Viewport;

/// The tool's catalogue entry.
pub const INFO: ToolInfo = ToolInfo {
    id: "graph_editor",
    name: "Graph editor",
    workspaces: &["animate"],
    surface: "Full-viewport overlay over the dimmed scene, or a lane docked on the timeline; a Graph ring on the marking menu",
    milestone: 4,
    replaces:
        "graphEditorModel, graphEditorUI, graphModel, graphCanvas, graphScreen, pathCurveModel",
};

/// The tool.
pub fn tool() -> Box<dyn Tool> {
    Box::new(GraphEditor::default())
}

/// Room left of the plot for value labels, in pixels.
pub const LEFT: f32 = 56.0;
/// Room above the plot for the curve names, in pixels.
pub const TOP: f32 = 30.0;
/// How much lower the floating editor's top row sits: under the app's tab
/// and the window's buttons, which hang over the viewport's top corners.
const UNDER_TABS: f32 = ovrig_overlay::grip::TAB_DROP;
/// Room right of the plot, in pixels.
pub const RIGHT: f32 = 12.0;
/// Room below the plot for frame labels, in pixels.
pub const BOTTOM: f32 = 24.0;
/// Width of a tangent bar button, in pixels.
pub const BAR_BUTTON: f32 = 50.0;
/// Two taps this close in time and place are a double tap.
const DOUBLE_TAP_SECONDS: f32 = 0.4;
const DOUBLE_TAP_SLOP: f32 = 6.0;
/// How far one wheel line zooms, as a power of e.
const WHEEL_ZOOM: f32 = 0.12;
/// How near a key a tap has to land, in pixels.
pub const KEY_REACH: f32 = 10.0;
/// How near a tangent handle's end a press has to land, in pixels.
pub const HANDLE_REACH: f32 = 6.0;
/// The side of the box on a tangent handle's end, in pixels.
pub const HANDLE_BOX: f32 = 5.0;
/// The shortest a tangent handle gets, in frames.
pub const MIN_TANGENT_TIME: f64 = 1e-3;
/// The docked editor's height, in pixels; never over half the viewport.
pub const DOCK_HEIGHT: f32 = 240.0;
/// The least the lane is dragged to: a few lines of its grid.
pub const LEAST_DOCK: f32 = 100.0;
/// What a dragged lane leaves of the viewport above it.
const OVER_DOCK: f32 = 80.0;
/// How far from the lane's top edge a press takes the edge.
const EDGE_REACH: f32 = 5.0;
/// The least the floating editor is sized to: the tangent bar whole, and
/// room for a curve under it.
pub const LEAST_FLOAT: Vec2 = Vec2::new(690.0, 220.0);
/// The part of the viewport the floating editor takes when it is first
/// drawn off the edges it fills.
const FLOAT_PART: f32 = 0.7;
/// The title's height once the editor does not fill the viewport.
const TITLE: f32 = 20.0;
/// The side of the corner that sizes the floating editor.
const CORNER: f32 = 16.0;
/// The room for the mark before a curve's name, in pixels.
const MARK: f32 = 16.0;
/// How many frames the editor goes without reading its curves again when
/// nothing it knows of has changed them.
pub const STALE_FRAMES: u32 = 30;
/// A typed field's width, in pixels.
pub const FIELD_WIDTH: f32 = 104.0;
/// A typed field's height, in pixels.
pub const FIELD_HEIGHT: f32 = 20.0;
/// The width of the panel a field is typed into, in pixels.
pub const TYPING_WIDTH: f32 = 240.0;

const LAYER: u32 = layers::EDITOR;
const GRID: Rgba = Rgba::new(1.0, 1.0, 1.0, 0.07);
const AXIS: Rgba = Rgba::new(1.0, 1.0, 1.0, 0.2);
const DIM: Rgba = Rgba::new(0.55, 0.56, 0.6, 1.0);
const HANDLE: Rgba = Rgba::new(0.77, 0.77, 0.77, 1.0);
const BUFFER: Rgba = Rgba::new(0.62, 0.63, 0.66, 0.55);
const MARQUEE: Rgba = Rgba::new(0.95, 0.62, 0.18, 0.12);
const RED: Rgba = Rgba::new(0.92, 0.35, 0.35, 1.0);
const GREEN: Rgba = Rgba::new(0.45, 0.85, 0.4, 1.0);
const BLUE: Rgba = Rgba::new(0.4, 0.6, 1.0, 1.0);
const YELLOW: Rgba = Rgba::new(0.95, 0.85, 0.3, 1.0);
const OTHERS: [Rgba; 4] = [
    Rgba::new(0.4, 0.85, 0.9, 1.0),
    Rgba::new(0.85, 0.5, 0.9, 1.0),
    Rgba::new(0.95, 0.6, 0.3, 1.0),
    Rgba::new(0.85, 0.85, 0.85, 1.0),
];

/// The colour a channel's curve draws in: its axis, or one of a few others
/// for dials.
pub fn colour_of(name: &str, index: usize) -> Rgba {
    let short = name.rsplit(':').next().unwrap_or(name);
    if short.contains("rspin") {
        YELLOW
    } else if short.ends_with(['x', 'X']) {
        RED
    } else if short.ends_with(['y', 'Y']) {
        GREEN
    } else if short.ends_with(['z', 'Z']) {
        BLUE
    } else {
        OTHERS[index % OTHERS.len()]
    }
}

/// A step of 1, 2 or 5 times a power of ten near `span / count`, no finer
/// than `least`.
pub fn nice_step(span: f64, count: f64, least: f64) -> f64 {
    let raw = (span / count.max(1.0)).abs().max(least).max(1e-9);
    let power = 10f64.powf(raw.log10().floor());
    let step = [1.0, 2.0, 5.0, 10.0]
        .into_iter()
        .map(|m| m * power)
        .find(|s| *s >= raw * (1.0 - 1e-9))
        .unwrap_or(10.0 * power);
    step.max(least)
}

fn number_text(value: f64, step: f64) -> String {
    let places = if step >= 1.0 {
        0
    } else {
        (-step.log10()).ceil().clamp(0.0, 6.0) as usize
    };
    format!("{value:.places$}")
}

/// The part of the graph on show: frames across, values up.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    /// Frame at the left edge.
    pub t0: f64,
    /// Frame at the right edge.
    pub t1: f64,
    /// Value at the bottom edge.
    pub v0: f64,
    /// Value at the top edge.
    pub v1: f64,
}

impl Frame {
    /// Frames `[t0, t1]` and values `[v0, v1]` with a margin, never empty.
    pub fn around(t0: f64, t1: f64, v0: f64, v1: f64) -> Frame {
        let (t0, t1) = if t1 - t0 < 1.0 {
            let mid = 0.5 * (t0 + t1);
            (mid - 5.0, mid + 5.0)
        } else {
            (t0, t1)
        };
        let (v0, v1) = if v1 - v0 < 1e-6 {
            let mid = 0.5 * (v0 + v1);
            (mid - 1.0, mid + 1.0)
        } else {
            (v0, v1)
        };
        let pt = 0.06 * (t1 - t0);
        let pv = 0.1 * (v1 - v0);
        Frame {
            t0: t0 - pt,
            t1: t1 + pt,
            v0: v0 - pv,
            v1: v1 + pv,
        }
    }

    /// A graph point on screen, in `plot`.
    pub fn to_screen(&self, plot: Rect, time: f64, value: f64) -> Vec2 {
        let x = f64::from(plot.min.x)
            + (time - self.t0) / (self.t1 - self.t0) * f64::from(plot.width());
        let y = f64::from(plot.max.y)
            - (value - self.v0) / (self.v1 - self.v0) * f64::from(plot.height());
        Vec2::new(x as f32, y as f32)
    }

    /// A screen point in `plot` as a frame and a value.
    pub fn to_graph(&self, plot: Rect, point: Vec2) -> (f64, f64) {
        let u = f64::from(point.x - plot.min.x) / f64::from(plot.width().max(1.0));
        let w = f64::from(plot.max.y - point.y) / f64::from(plot.height().max(1.0));
        (
            self.t0 + u * (self.t1 - self.t0),
            self.v0 + w * (self.v1 - self.v0),
        )
    }

    /// Frames and value units per pixel.
    pub fn per_pixel(&self, plot: Rect) -> (f64, f64) {
        (
            (self.t1 - self.t0) / f64::from(plot.width().max(1.0)),
            (self.v1 - self.v0) / f64::from(plot.height().max(1.0)),
        )
    }

    fn pan(&mut self, plot: Rect, by: Vec2) {
        let (ft, fv) = self.per_pixel(plot);
        let dt = -f64::from(by.x) * ft;
        let dv = f64::from(by.y) * fv;
        self.t0 += dt;
        self.t1 += dt;
        self.v0 += dv;
        self.v1 += dv;
    }

    fn zoom(&mut self, plot: Rect, about: Vec2, time_scale: f64, value_scale: f64) {
        let (t, v) = self.to_graph(plot, about);
        let time_scale = time_scale.clamp(0.2, 5.0);
        let value_scale = value_scale.clamp(0.2, 5.0);
        // Keep at least a frame and a millionth across, so the plot never
        // folds to nothing.
        if (self.t1 - self.t0) * time_scale >= 1.0 {
            self.t0 = t + (self.t0 - t) * time_scale;
            self.t1 = t + (self.t1 - t) * time_scale;
        }
        if (self.v1 - self.v0) * value_scale >= 1e-6 {
            self.v0 = v + (self.v0 - v) * value_scale;
            self.v1 = v + (self.v1 - v) * value_scale;
        }
    }
}

/// One channel's curve.
#[derive(Clone, Debug, PartialEq)]
pub struct Curve {
    /// The attribute.
    pub attribute: PathId,
    /// The control's name and the channel's, `ShoulderFK rz`.
    pub name: String,
    /// What it draws in.
    pub colour: Rgba,
    /// Where its animation comes from.
    pub info: CurveInfo,
    /// Its keys, earliest first.
    pub keys: Vec<Key>,
    /// Put out of sight by its name.
    pub hidden: bool,
}

impl Curve {
    /// Whether it has keys to draw.
    pub fn animated(&self) -> bool {
        self.info.source != CurveSource::None && !self.keys.is_empty()
    }

    /// Whether it is drawn and takes edits.
    pub fn shown(&self) -> bool {
        self.animated() && !self.hidden
    }
}

/// A tangent handle's end in graph space, when its side has a handle.
pub type HandleEnd = Option<(f64, f64)>;

/// The ends of a key's two tangent handles in graph space, in then out. A
/// side has a handle only where its segment is curved: the in side when
/// the key before leaves on a curve, the out side when this key does and
/// is not the last. A handle is as long as its tangent is wide, so its end
/// is a point the curve's control polygon really has; a tangent with no
/// width of its own (an eased one can have none) shows a third of its
/// segment, the length Ts gives it.
pub fn handle_ends(keys: &[Key], k: usize) -> (HandleEnd, HandleEnd) {
    let Some(key) = keys.get(k) else {
        return (None, None);
    };
    let width = |own: f64, span: f64| {
        if own >= MIN_TANGENT_TIME {
            own
        } else {
            span / 3.0
        }
    };
    let inn = (k > 0 && keys[k - 1].next_interp == Interp::Curve).then(|| {
        let w = width(key.pre_width, key.time - keys[k - 1].time);
        (key.time - w, key.pre_value - w * key.pre_slope)
    });
    let out = (k + 1 < keys.len() && key.next_interp == Interp::Curve).then(|| {
        let w = width(key.post_width, keys[k + 1].time - key.time);
        (key.time + w, key.value + w * key.post_slope)
    });
    (inn, out)
}

/// The slope and the length a handle end gives its side of a key at
/// `anchor`, both in graph space. A handle never points backwards: it
/// keeps at least [`MIN_TANGENT_TIME`] of length.
pub fn tangent_from_handle(anchor: (f64, f64), handle: (f64, f64), side: KeySide) -> (f64, f64) {
    let (mut dt, mut dv) = (handle.0 - anchor.0, handle.1 - anchor.1);
    if side == KeySide::In {
        dt = -dt;
        dv = -dv;
    }
    let dt = dt.max(MIN_TANGENT_TIME);
    (dv / dt, dt)
}

/// A dragged handle end held to 45-degree steps from the angle it had at
/// the press, on screen, about its key at `anchor`. Its length is the
/// drag's reach along that direction, never negative.
pub fn snap_handle(anchor: Vec2, start: Vec2, now: Vec2) -> Vec2 {
    let base = (start.y - anchor.y).atan2(start.x - anchor.x);
    let (dx, dy) = (now.x - anchor.x, now.y - anchor.y);
    let step = std::f32::consts::FRAC_PI_4;
    let angle = base + ((dy.atan2(dx) - base) / step).round() * step;
    let length = (dx * angle.cos() + dy * angle.sin()).max(0.0);
    Vec2::new(
        anchor.x + length * angle.cos(),
        anchor.y + length * angle.sin(),
    )
}

#[derive(Clone, Copy, Debug)]
enum Drag {
    Move {
        start: Vec2,
        now: Vec2,
        snap: bool,
        constrain: bool,
        // Only the values dual keys arrive with move, and every key's time.
        pre_only: bool,
    },
    Tangent {
        attribute: PathId,
        time: f64,
        side: KeySide,
        // The key's mark the handle hangs off, and the handle's end at
        // the press, on screen.
        anchor: Vec2,
        start: Vec2,
        // From the press to the handle's end, kept through the drag.
        grab: Vec2,
        // The handle's end now.
        now: Vec2,
        // Shift: held to 45-degree steps.
        stepped: bool,
    },
    Marquee {
        start: Vec2,
        now: Vec2,
        mode: SelectMode,
    },
    Pan {
        last: Vec2,
    },
    Zoom {
        start: Vec2,
        last: Vec2,
    },
}

/// What of the editor's own shape a drag is changing, and what to put
/// back if it is given up.
#[derive(Clone, Copy, Debug)]
enum Shape {
    /// The floating editor's place, held at this offset from its corner.
    Place { grab: Vec2, before: Option<Rect> },
    /// Its size, held at this offset from the bottom right corner.
    Size { grab: Vec2, before: Option<Rect> },
    /// The lane's height, held this far below its top edge.
    Lane { grab: f32, before: Option<f32> },
}

/// What of the names a point is on.
#[derive(Clone, Copy, Debug, PartialEq)]
enum NameHit {
    Mark(PathId),
    Name(PathId),
    More,
}

/// The names there is room for.
struct Names {
    /// A curve's place in the list, its mark's box and its name's.
    row: Vec<(usize, Rect, Rect)>,
    /// How many are out of sight, and where that is said.
    more: Option<(usize, Rect)>,
}

/// A typed field of the key row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    /// The selected keys' frame.
    Time,
    /// The value they leave with.
    Value,
    /// The value dual-valued keys arrive with.
    Pre,
}

impl Field {
    const ALL: [Field; 3] = [Field::Time, Field::Value, Field::Pre];

    fn label(self) -> &'static str {
        match self {
            Field::Time => "Frame",
            Field::Value => "Value",
            Field::Pre => "Pre",
        }
    }
}

struct Typing {
    field: Field,
    text: TextField,
    /// What the field held when it opened: left like that, it is no edit.
    opened: String,
}

/// A curve as it was, kept to compare against and to swap back in.
#[derive(Clone, Debug, PartialEq)]
struct Buffer {
    attribute: PathId,
    keys: Vec<Key>,
    pre: Extrapolation,
    post: Extrapolation,
}

/// A curve's values across the plot, kept until the curve or the view
/// changes.
#[derive(Clone, Debug, PartialEq)]
struct Samples {
    attribute: PathId,
    span: (f64, f64, u32),
    values: Vec<f64>,
}

/// What a drag would make of a curve, drawn until the drag is let go.
#[derive(Clone, Debug, PartialEq)]
struct Preview {
    attribute: PathId,
    keys: Vec<Key>,
    values: Vec<f64>,
    // The keys the drag moves, by their places: keys keep their order.
    moved: Vec<usize>,
}

/// Where keys sit on their curves: per curve, their places in its keys.
type Places = Vec<(PathId, Vec<usize>)>;

/// The graph editor.
#[derive(Default)]
pub struct GraphEditor {
    open: bool,
    curves: Vec<Curve>,
    framed_for: Vec<PathId>,
    frame: Option<Frame>,
    selected: Vec<(PathId, f64)>,
    // Where the keys a drag moved sat on their curves, and the history's
    // count when the move was left for the scene: once it has landed the
    // keys are selected again at their new times.
    reselect: Option<(Places, u64)>,
    drag: Option<Drag>,
    note: Option<String>,
    // A handle drag turns the handle only, and leaves its length alone.
    fixed_length: bool,
    // Shows and edits the active animation layer's curves.
    active_layer: bool,
    // Channels the active layer has no curve for.
    missing: usize,
    /// Nothing selected has a channel to draw a curve of, and whether what
    /// is selected is animated all the same.
    plain: Option<bool>,
    // Sits in a lane on the timeline's frame axis and leaves the scene.
    docked: bool,
    buffers: Vec<Buffer>,
    show_buffers: bool,
    // The curves their marks have hidden, and the ones their names have put
    // on show alone. Kept for the session: a control selected again has the
    // curves it had.
    hidden: Vec<PathId>,
    alone: Vec<PathId>,
    // The first name there is room for, among the animated curves.
    first_name: usize,
    // Where the floating editor sits, from the viewport's corner, or
    // nothing while it fills the viewport.
    float: Option<Rect>,
    // The lane's height once its edge has been dragged.
    lane: Option<f32>,
    shaping: Option<Shape>,
    // The last tap on the title, for telling a second one.
    title_tapped: Option<std::time::Instant>,
    samples: Vec<Samples>,
    buffer_samples: Vec<Samples>,
    preview: Vec<Preview>,
    typing: Option<Typing>,
    // The last tap off every key, for telling a second one.
    tapped: Option<(Vec2, std::time::Instant)>,
    // The type T last set, and the history's count then.
    cycled: Option<(Tangent, u64)>,
    // The side the tangent bar's types and T go to.
    side: KeySide,
    // What the curves were last read for, and how many frames ago.
    seen: Option<Stamp>,
    age: u32,
}

/// What the curves on show depend on that is cheap to compare: the
/// selection, how often the undo history has moved, and whose curves are
/// asked for.
type Stamp = (Vec<PathId>, u64, bool);

/// A button of the tangent bar.
#[derive(Clone, Copy, Debug, PartialEq)]
enum BarButton {
    Layers,
    CurveType,
    Type(Tangent),
    Side,
    Break,
}

/// The type one side of a key has, where the key says: a custom slope is no
/// type. A segment belongs to the key before it, so the in side's straight
/// or held is that key's (`before`, `None` on a curve's first key, which has
/// no in side to speak of).
fn side_tangent(before: Option<Interp>, key: &Key, side: KeySide) -> Option<Tangent> {
    let (interp, auto, slope) = match side {
        KeySide::In => (before, key.pre_auto, key.pre_slope),
        _ => (Some(key.next_interp), key.post_auto, key.post_slope),
    };
    match interp {
        Some(Interp::Held) => Some(Tangent::Step),
        Some(Interp::Linear) => Some(Tangent::Linear),
        _ if auto => Some(Tangent::Auto),
        _ if slope == 0.0 => Some(Tangent::Flat),
        _ => None,
    }
}

/// The type the keys' tangents share on `side`. Each key comes with the
/// kind of the segment before it.
fn shared_tangent(keys: &[(Option<Interp>, &Key)], side: KeySide) -> Option<Tangent> {
    let of = |(before, key): &(Option<Interp>, &Key)| {
        let out = side_tangent(*before, key, KeySide::Out);
        match side {
            KeySide::In => side_tangent(*before, key, KeySide::In),
            KeySide::Both if before.is_some() => {
                out.filter(|t| side_tangent(*before, key, KeySide::In) == Some(*t))
            }
            _ => out,
        }
    };
    let first = of(keys.first()?)?;
    keys.iter().all(|k| of(k) == Some(first)).then_some(first)
}

fn side_label(side: KeySide) -> &'static str {
    match side {
        KeySide::Both => "Both",
        KeySide::In => "In",
        KeySide::Out => "Out",
    }
}

/// The floating editor's plot, `title` pixels of the pane being its title.
fn plot_of(pane: Rect, title: f32) -> Rect {
    Rect::from_xywh(
        pane.min.x + LEFT,
        pane.min.y + title + TOP,
        (pane.width() - LEFT - RIGHT).max(10.0),
        (pane.height() - title - TOP - BOTTOM).max(10.0),
    )
}

/// The corner that sizes the floating editor.
fn corner_rect(pane: Rect) -> Rect {
    Rect::from_xywh(pane.max.x - CORNER, pane.max.y - CORNER, CORNER, CORNER)
}

/// The strip about the lane's top edge that a press takes it by.
fn edge_rect(pane: Rect) -> Rect {
    Rect::from_xywh(
        pane.min.x,
        pane.min.y - EDGE_REACH,
        pane.width(),
        2.0 * EDGE_REACH,
    )
}

/// The docked editor's pane: a lane along the bottom of the viewport, on
/// top of the timeline.
pub fn dock_pane(view: Rect) -> Rect {
    let height = DOCK_HEIGHT.min(view.height() * 0.5);
    Rect {
        min: Vec2::new(view.min.x, view.max.y - height),
        max: view.max,
    }
}

/// The docked editor's plot. Its frame axis is the timeline's: the first
/// and the last frame of the scene sit [`ovrig_timeline::EDGE`] in from
/// the pane's sides, so a key is right above its mark in the key lane.
pub fn dock_plot(pane: Rect) -> Rect {
    Rect {
        min: Vec2::new(pane.min.x + ovrig_timeline::EDGE, pane.min.y + TOP),
        max: Vec2::new(pane.max.x - ovrig_timeline::EDGE, pane.max.y - 6.0),
    }
}

fn span(a: Vec2, b: Vec2) -> Rect {
    Rect {
        min: Vec2::new(a.x.min(b.x), a.y.min(b.y)),
        max: Vec2::new(a.x.max(b.x), a.y.max(b.y)),
    }
}

pub(crate) fn tangent_id(tangent: Tangent) -> &'static str {
    match tangent {
        Tangent::Auto => "auto",
        Tangent::Spline => "spline",
        Tangent::Linear => "linear",
        Tangent::Flat => "flat",
        Tangent::Step => "step",
    }
}

fn extrapolation_id(mode: Extrapolation) -> &'static str {
    match mode {
        Extrapolation::Constant => "constant",
        Extrapolation::Linear => "linear",
        Extrapolation::Cycle => "cycle",
        Extrapolation::CycleOffset => "cycle_offset",
        Extrapolation::Oscillate => "oscillate",
        Extrapolation::Other => "other",
    }
}

type Bounds = (f64, f64, f64, f64);

fn bounds<'a>(keys: impl Iterator<Item = &'a Key>) -> Option<Bounds> {
    keys.filter(|k| k.value.is_finite())
        .fold(None, |b: Option<Bounds>, k| {
            let low = k.value.min(k.pre_value);
            let high = k.value.max(k.pre_value);
            Some(match b {
                None => (k.time, k.time, low, high),
                Some((t0, t1, v0, v1)) => {
                    (t0.min(k.time), t1.max(k.time), v0.min(low), v1.max(high))
                }
            })
        })
}

/// How many values a curve is drawn from: one about every other pixel.
fn sample_count(plot: Rect) -> u32 {
    ((plot.width() / 2.0) as u32).clamp(2, 4096)
}

/// The attribute that holds a channel's curve on an animation layer:
/// `<layer>/<prim path under the rig, slashes as underscores>__<avar>`,
/// the name the anim layer tools give the layer's mover, and its
/// `inputs:value`. `None` when the channel is not under the rig.
pub fn layer_curve_path(rig: &str, layer: &str, attribute: &str) -> Option<String> {
    let (prim, name) = attribute.rsplit_once('.')?;
    let under = prim.strip_prefix(rig)?.strip_prefix('/')?;
    let leaf = name.rsplit(':').next()?;
    let mover: String = format!("{}__{leaf}", under.replace('/', "_"))
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    Some(format!("{layer}/{mover}.inputs:value"))
}

fn number_field(value: f64) -> String {
    let text = format!("{value:.4}");
    let text = text.trim_end_matches('0').trim_end_matches('.');
    if text == "-0" {
        "0".into()
    } else {
        text.to_string()
    }
}

impl GraphEditor {
    fn on(session: &Session) -> bool {
        INFO.workspaces.contains(&session.workspace)
    }

    /// Whether the editor is open.
    pub fn is_open(&self) -> bool {
        self.open
    }

    /// Whether it is docked on the timeline.
    pub fn is_docked(&self) -> bool {
        self.docked
    }

    /// The selected controls' editable channels, animated or not.
    pub fn curves(&self) -> &[Curve] {
        &self.curves
    }

    /// The selected keys, by attribute and frame.
    pub fn selected(&self) -> &[(PathId, f64)] {
        &self.selected
    }

    /// What is on show, once the editor has drawn.
    pub fn frame(&self) -> Option<Frame> {
        self.frame
    }

    /// The last problem an edit ran into.
    pub fn note(&self) -> Option<&str> {
        self.note.as_deref()
    }

    /// The editor's pane and the plot in it, for a viewport `view`.
    pub fn layout(&self, view: Rect) -> (Rect, Rect) {
        if self.docked {
            let mut pane = dock_pane(view);
            if let Some(height) = self.lane {
                let most = (view.height() - OVER_DOCK).max(view.height() * 0.5);
                pane.min.y = view.max.y - height.max(LEAST_DOCK).min(most);
            }
            return (pane, dock_plot(pane));
        }
        let Some(float) = self.float else {
            return (view, plot_of(view, UNDER_TABS));
        };
        // Whole inside the viewport, whatever that has shrunk to since.
        let width = float.width().max(LEAST_FLOAT.x).min(view.width());
        let height = float.height().max(LEAST_FLOAT.y).min(view.height());
        let x = float.min.x.min(view.width() - width).max(0.0);
        let y = float.min.y.min(view.height() - height).max(0.0);
        let pane = Rect::from_xywh(view.min.x + x, view.min.y + y, width, height);
        (pane, plot_of(pane, TITLE))
    }

    /// The floating editor's title: the strip over the names.
    fn title_rect(pane: Rect, plot: Rect) -> Rect {
        Rect {
            min: pane.min,
            max: Vec2::new(pane.max.x, plot.min.y - TOP),
        }
    }

    /// What of the editor's shape a press at `at` takes hold of.
    fn shape_at(&self, pane: Rect, plot: Rect, at: Vec2) -> Option<Shape> {
        if self.docked {
            return edge_rect(pane).contains(at).then_some(Shape::Lane {
                grab: at.y - pane.min.y,
                before: self.lane,
            });
        }
        let before = self.float;
        if corner_rect(pane).contains(at) {
            let grab = Vec2::new(pane.max.x - at.x, pane.max.y - at.y);
            return Some(Shape::Size { grab, before });
        }
        // The names' row is the title's too, for a drag: at the top of the
        // window the strip alone is thin.
        let mut row = Self::title_rect(pane, plot);
        row.max.y = plot.min.y;
        let taken = Self::field_rects(plot).iter().any(|(_, r)| r.contains(at));
        (row.contains(at) && !taken).then(|| Shape::Place {
            grab: Vec2::new(at.x - pane.min.x, at.y - pane.min.y),
            before,
        })
    }

    /// Follows the pointer with what it holds of the editor's shape.
    fn reshape(&mut self, view: Rect, shape: Shape, at: Vec2) {
        let (pane, _) = self.layout(view);
        match shape {
            Shape::Lane { grab, .. } => {
                let most = (view.height() - OVER_DOCK).max(view.height() * 0.5);
                let height = view.max.y - (at.y - grab);
                self.lane = Some(height.max(LEAST_DOCK).min(most));
            }
            Shape::Size { grab, .. } => {
                let x = pane.min.x - view.min.x;
                let y = pane.min.y - view.min.y;
                // No further than the viewport's corner, or the editor
                // would start moving instead.
                let width = (at.x + grab.x - pane.min.x).min(view.width() - x);
                let height = (at.y + grab.y - pane.min.y).min(view.height() - y);
                self.float = Some(Rect::from_xywh(
                    x,
                    y,
                    width.max(LEAST_FLOAT.x),
                    height.max(LEAST_FLOAT.y),
                ));
            }
            Shape::Place { mut grab, before } => {
                let mut size = Vec2::new(pane.width(), pane.height());
                if self.float.is_none() {
                    // Drawn off the edges it fills, as a maximised window
                    // is: smaller, still under the pointer.
                    size = Vec2::new(
                        (view.width() * FLOAT_PART).max(LEAST_FLOAT.x),
                        (view.height() * FLOAT_PART).max(LEAST_FLOAT.y),
                    );
                    grab.x *= size.x / view.width().max(1.0);
                    grab.y = grab.y.min(TITLE * 0.5);
                    self.shaping = Some(Shape::Place { grab, before });
                }
                let x = at.x - grab.x - view.min.x;
                let y = at.y - grab.y - view.min.y;
                let x = x.min(view.width() - size.x).max(0.0);
                let y = y.min(view.height() - size.y).max(0.0);
                self.float = Some(Rect::from_xywh(x, y, size.x, size.y));
            }
        }
    }

    /// Puts back the shape a drag began with.
    fn give_up_shape(&mut self) -> bool {
        match self.shaping.take() {
            None => return false,
            Some(Shape::Lane { before, .. }) => self.lane = before,
            Some(Shape::Size { before, .. } | Shape::Place { before, .. }) => self.float = before,
        }
        true
    }

    /// Whether the marks and names leave a curve out of sight.
    fn is_hidden(&self, attribute: PathId) -> bool {
        self.hidden.contains(&attribute)
            || (!self.alone.is_empty() && !self.alone.contains(&attribute))
    }

    /// Takes what the marks and names say to the curves. Keys out of sight
    /// are not left selected, so no edit reaches them.
    fn apply_hidden(&mut self) {
        // Curves put on show alone and no longer among the selection's
        // would leave nothing on show.
        let alone = &self.alone;
        if !self
            .curves
            .iter()
            .any(|c| c.animated() && alone.contains(&c.attribute))
        {
            self.alone.clear();
        }
        let hidden: Vec<bool> = self
            .curves
            .iter()
            .map(|c| self.is_hidden(c.attribute))
            .collect();
        for (curve, hidden) in self.curves.iter_mut().zip(hidden) {
            curve.hidden = hidden;
        }
        let curves = &self.curves;
        self.selected
            .retain(|(a, _)| !curves.iter().any(|c| c.attribute == *a && c.hidden));
        self.samples.retain(|s| {
            !curves
                .iter()
                .any(|c| c.attribute == s.attribute && c.hidden)
        });
    }

    /// Shows every curve again.
    fn show_all(&mut self) {
        self.hidden.clear();
        self.alone.clear();
        self.apply_hidden();
    }

    /// The names there is room for in the row over the plot, up to the
    /// fields.
    fn names(&self, pane: Rect, plot: Rect) -> Names {
        let limit = Self::field_rects(plot)[0].1.min.x - 16.0;
        let mut x = plot.min.x.max(pane.min.x + 8.0);
        let top = plot.min.y - TOP + 3.0;
        let listed: Vec<(usize, &Curve)> = self
            .curves
            .iter()
            .enumerate()
            .filter(|(_, c)| c.animated())
            .collect();
        let whole = |x: f32| {
            x + listed
                .iter()
                .map(|(_, c)| MARK + font::width(&c.name, 12.0) + 10.0)
                .sum::<f32>()
                <= limit
        };
        // All of them when they fit; else room is kept for the count.
        let fits = whole(x);
        let first = if fits { 0 } else { self.first_name };
        let end = if fits { limit } else { limit - 40.0 };
        let mut row = Vec::new();
        for (n, curve) in listed.iter().skip(first.min(listed.len())) {
            let width = font::width(&curve.name, 12.0) + 10.0;
            if x + MARK + width > end {
                break;
            }
            let mark = Rect::from_xywh(x, top, MARK, TOP - 6.0);
            let name = Rect::from_xywh(x + MARK, top, width, TOP - 6.0);
            row.push((*n, mark, name));
            x += MARK + width;
        }
        let out = listed.len() - row.len();
        let more = (out > 0).then(|| (out, Rect::from_xywh(x, top, 40.0, TOP - 6.0)));
        Names { row, more }
    }

    fn name_at(&self, pane: Rect, plot: Rect, at: Vec2) -> Option<NameHit> {
        let names = self.names(pane, plot);
        for (n, mark, name) in names.row {
            if mark.contains(at) {
                return Some(NameHit::Mark(self.curves[n].attribute));
            }
            if name.contains(at) {
                return Some(NameHit::Name(self.curves[n].attribute));
            }
        }
        names
            .more
            .filter(|(_, rect)| rect.contains(at))
            .map(|_| NameHit::More)
    }

    /// A tap on the names: see the module's description.
    fn tap_name(&mut self, pane: Rect, plot: Rect, hit: NameHit, shift: bool) {
        let flip = |list: &mut Vec<PathId>, a: PathId| match list.iter().position(|b| *b == a) {
            Some(i) => {
                list.remove(i);
            }
            None => list.push(a),
        };
        match hit {
            NameHit::Mark(a) => {
                // A mark that is off while its curve is only left out by
                // another's name brings the curve in with that one.
                if self.is_hidden(a) && !self.hidden.contains(&a) {
                    self.alone.push(a);
                } else {
                    flip(&mut self.hidden, a);
                    self.alone.retain(|b| *b != a);
                }
            }
            NameHit::Name(a) if shift => {
                self.hidden.retain(|b| *b != a);
                flip(&mut self.alone, a);
            }
            NameHit::Name(a) => {
                let only = self.alone == [a] && !self.hidden.contains(&a);
                self.hidden.retain(|b| *b != a);
                self.alone = if only { Vec::new() } else { vec![a] };
            }
            NameHit::More => {
                let shown = self.names(pane, plot).row.len().max(1);
                let count = self.curves.iter().filter(|c| c.animated()).count();
                self.first_name += shown;
                if self.first_name >= count {
                    self.first_name = 0;
                }
            }
        }
        self.apply_hidden();
    }

    /// The active layer's curve for a channel, when the channel's rig has
    /// animation layers: `None` when it has none, `Some(None)` when the
    /// active layer does not animate the channel yet.
    pub fn layer_curve(
        scene: &mut dyn Scene,
        layers: &[AnimLayer],
        attribute: PathId,
    ) -> Option<Option<(PathId, String)>> {
        let path = scene.path_text(attribute).ok()?;
        for layer in layers.iter().filter(|l| l.active) {
            // The stack sits under the rig: `<rig>/AnimLayers/<layer>`.
            let layer_path = scene.path_text(layer.layer).ok()?;
            let stack = scene.path_text(layer.stack).ok()?;
            let Some((rig, _)) = stack.rsplit_once('/') else {
                continue;
            };
            let Some(curve) = layer_curve_path(rig, &layer_path, &path) else {
                continue;
            };
            let name = scene.display_name(layer.layer);
            let found = scene
                .path_id(&curve)
                .ok()
                .filter(|id| scene.curve(*id).is_some_and(|info| info.editable));
            return Some(found.map(|id| (id, name)));
        }
        None
    }

    /// The curves a channel has on its rig's animation layers, the top
    /// layer first, each with its layer's name.
    pub fn layer_curves(
        scene: &mut dyn Scene,
        layers: &[AnimLayer],
        attribute: PathId,
    ) -> Vec<(PathId, String)> {
        let Ok(path) = scene.path_text(attribute) else {
            return Vec::new();
        };
        let mut found = Vec::new();
        for layer in layers {
            let (Ok(layer_path), Ok(stack)) =
                (scene.path_text(layer.layer), scene.path_text(layer.stack))
            else {
                continue;
            };
            let Some(curve) = stack
                .rsplit_once('/')
                .and_then(|(rig, _)| layer_curve_path(rig, &layer_path, &path))
            else {
                continue;
            };
            let Ok(id) = scene.path_id(&curve) else {
                continue;
            };
            if scene.curve(id).is_some_and(|info| info.editable) {
                let name = scene.display_name(layer.layer);
                found.push((id, name));
            }
        }
        found
    }

    /// Reads the curves again when something they depend on has moved.
    /// Reading them is the dear part of an open editor (every channel of
    /// every selected control, and all their keys), so a frame on which
    /// nothing changed does not. An edit the undo history never saw is
    /// picked up within [`STALE_FRAMES`].
    fn refresh_if_stale(&mut self, session: &Session, scene: &mut dyn Scene) {
        self.age += 1;
        let fresh = self.age < STALE_FRAMES
            && self.seen.as_ref().is_some_and(|(items, changes, layer)| {
                items == session.selection.items()
                    && *changes == session.history.changes()
                    && *layer == self.active_layer
            });
        if !fresh {
            self.refresh(session, scene);
        }
    }

    fn refresh(&mut self, session: &Session, scene: &mut dyn Scene) {
        self.seen = Some((
            session.selection.items().to_vec(),
            session.history.changes(),
            self.active_layer,
        ));
        self.age = 0;
        let layers = scene.anim_layers();
        let only_active = self.active_layer;
        let mut curves = Vec::new();
        let mut missing = 0;
        let mut drawable = false;
        for &prim in session.selection.items() {
            let path = scene.path_text(prim).unwrap_or_default();
            let short = path.rsplit('/').next().unwrap_or("").to_string();
            for (index, channel) in scene.channels(prim).into_iter().enumerate() {
                if channel.config || channel.value_type != ChannelType::Float {
                    continue;
                }
                drawable = true;
                let leaf = channel.name.rsplit(':').next().unwrap_or(&channel.name);
                // The channel's own curve, then the one each animation
                // layer keys it with. With only the active layer asked for,
                // a channel a layer animates shows that layer's curve alone.
                let mut shown: Vec<(PathId, String)> = Vec::new();
                if only_active {
                    match Self::layer_curve(scene, &layers, channel.attribute) {
                        Some(Some((id, layer))) => {
                            shown.push((id, format!("{short} {leaf} ({layer})")));
                        }
                        _ if channel.driven => {}
                        None => shown.push((channel.attribute, format!("{short} {leaf}"))),
                        Some(None) => missing += 1,
                    }
                } else {
                    if !channel.driven {
                        shown.push((channel.attribute, format!("{short} {leaf}")));
                    }
                    for (id, layer) in Self::layer_curves(scene, &layers, channel.attribute) {
                        shown.push((id, format!("{short} {leaf} ({layer})")));
                    }
                }
                for (attribute, name) in shown {
                    let Some(info) = scene.curve(attribute) else {
                        continue;
                    };
                    if !info.editable {
                        continue;
                    }
                    curves.push(Curve {
                        attribute,
                        name,
                        colour: colour_of(&channel.name, index),
                        keys: scene.curve_keys(attribute),
                        info,
                        hidden: self.is_hidden(attribute),
                    });
                }
            }
        }
        self.missing = missing;
        self.plain = match drawable {
            true => None,
            false => Some(!scene.key_times(session.selection.items()).is_empty()),
        };
        if curves != self.curves {
            // A curve is its keys and its ends: the same ones draw the same.
            self.samples.clear();
            self.curves = curves;
        }
        self.apply_hidden();
        if self
            .reselect
            .as_ref()
            .is_some_and(|(_, left)| *left != session.history.changes())
        {
            self.selected.clear();
            for (attribute, places) in self.reselect.take().map(|r| r.0).unwrap_or_default() {
                if let Some(curve) = self.curves.iter().find(|c| c.attribute == attribute) {
                    for place in places {
                        if let Some(key) = curve.keys.get(place) {
                            self.selected.push((attribute, key.time));
                        }
                    }
                }
            }
        }
        let curves = &self.curves;
        self.selected.retain(|(attribute, time)| {
            curves
                .iter()
                .any(|c| c.attribute == *attribute && c.keys.iter().any(|k| k.time == *time))
        });
        let before = self.buffers.len();
        self.buffers
            .retain(|b| curves.iter().any(|c| c.attribute == b.attribute));
        if self.buffers.len() != before {
            self.buffer_samples.clear();
        }
        let shown: Vec<PathId> = self
            .curves
            .iter()
            .filter(|c| c.animated())
            .map(|c| c.attribute)
            .collect();
        if shown != self.framed_for {
            self.framed_for = shown;
            self.frame = None;
            self.first_name = 0;
        }
    }

    fn frame_all(&mut self, session: &Session) {
        let keys = self
            .curves
            .iter()
            .filter(|c| c.shown())
            .flat_map(|c| c.keys.iter());
        self.frame = Some(match bounds(keys) {
            Some((t0, t1, v0, v1)) => Frame::around(t0, t1, v0, v1),
            None => Frame::around(session.range.start, session.range.end, -1.0, 1.0),
        });
    }

    fn frame_selected(&mut self, session: &Session) {
        let selected = &self.selected;
        let keys = self.curves.iter().flat_map(|c| {
            c.keys
                .iter()
                .filter(move |k| selected.contains(&(c.attribute, k.time)))
        });
        match bounds(keys) {
            Some((t0, t1, v0, v1)) => self.frame = Some(Frame::around(t0, t1, v0, v1)),
            None => self.frame_all(session),
        }
    }

    fn frame_or_default(&mut self, session: &Session) -> Frame {
        if self.frame.is_none() {
            self.frame_all(session);
        }
        let mut frame = self
            .frame
            .unwrap_or_else(|| Frame::around(0.0, 1.0, -1.0, 1.0));
        if self.docked {
            // Docked, the frames across are the timeline's, always.
            frame.t0 = session.range.start;
            frame.t1 = session.range.end.max(session.range.start + 1.0);
            self.frame = Some(frame);
        }
        frame
    }

    /// The key nearest `point` within reach: its curve and key index, how
    /// far it is, and whether the mark it arrives at (a dual key's) is
    /// nearer than the one it leaves from.
    fn hit(&self, frame: &Frame, plot: Rect, point: Vec2) -> Option<(usize, usize, f32, bool)> {
        let mut best: Option<(f32, usize, usize, bool)> = None;
        for (c, curve) in self.curves.iter().enumerate().filter(|(_, c)| c.shown()) {
            for (k, key) in curve.keys.iter().enumerate() {
                if !key.value.is_finite() {
                    continue;
                }
                let mut d = frame.to_screen(plot, key.time, key.value).distance(point);
                let mut pre = false;
                if key.dual && key.pre_value.is_finite() {
                    let to_pre = frame
                        .to_screen(plot, key.time, key.pre_value)
                        .distance(point);
                    if to_pre < d {
                        d = to_pre;
                        pre = true;
                    }
                }
                if d <= KEY_REACH && !best.is_some_and(|b| b.0 <= d) {
                    best = Some((d, c, k, pre));
                }
            }
        }
        best.map(|(d, c, k, pre)| (c, k, d, pre))
    }

    /// The handles on show: the selected keys' on spline curves, each with
    /// its curve and key index, its side and its end in graph space.
    fn handles(&self) -> Vec<(usize, usize, KeySide, (f64, f64))> {
        let mut found = Vec::new();
        for (c, curve) in self.curves.iter().enumerate() {
            if !(curve.shown() && curve.info.tangents) {
                continue;
            }
            for (k, key) in curve.keys.iter().enumerate() {
                if !self.selected.contains(&(curve.attribute, key.time)) {
                    continue;
                }
                let (inn, out) = handle_ends(&curve.keys, k);
                found.extend(inn.map(|end| (c, k, KeySide::In, end)));
                found.extend(out.map(|end| (c, k, KeySide::Out, end)));
            }
        }
        found
    }

    /// The handle end nearest `point` within reach: its curve and key
    /// index, its side, where it is on screen and how far.
    fn hit_handle(
        &self,
        frame: &Frame,
        plot: Rect,
        point: Vec2,
    ) -> Option<(usize, usize, KeySide, Vec2, f32)> {
        self.handles()
            .into_iter()
            .map(|(c, k, side, (t, v))| {
                let at = frame.to_screen(plot, t, v);
                (c, k, side, at, at.distance(point))
            })
            .filter(|h| h.4 <= HANDLE_REACH)
            .min_by(|a, b| a.4.total_cmp(&b.4))
    }

    fn select(&mut self, mode: SelectMode, keys: &[(PathId, f64)]) {
        self.cycled = None;
        match mode {
            SelectMode::Replace => {
                self.selected.clear();
                self.selected.extend_from_slice(keys);
            }
            SelectMode::Add => {
                for key in keys {
                    if !self.selected.contains(key) {
                        self.selected.push(*key);
                    }
                }
            }
            SelectMode::Remove => self.selected.retain(|k| !keys.contains(k)),
            SelectMode::Toggle => {
                for key in keys {
                    if let Some(i) = self.selected.iter().position(|k| k == key) {
                        self.selected.remove(i);
                    } else {
                        self.selected.push(*key);
                    }
                }
            }
        }
    }

    /// The selected keys' times on one curve.
    fn selected_times(&self, attribute: PathId) -> Vec<f64> {
        self.selected
            .iter()
            .filter(|(a, _)| *a == attribute)
            .map(|(_, t)| *t)
            .collect()
    }

    /// The selected keys themselves.
    fn selected_keys(&self) -> Vec<&Key> {
        self.curves
            .iter()
            .flat_map(|c| {
                c.keys
                    .iter()
                    .filter(move |k| self.selected.contains(&(c.attribute, k.time)))
            })
            .collect()
    }

    /// The selected keys, each with the kind of the segment before it.
    fn selected_segments(&self) -> Vec<(Option<Interp>, &Key)> {
        let mut out = Vec::new();
        for curve in &self.curves {
            for (i, key) in curve.keys.iter().enumerate() {
                if self.selected.contains(&(curve.attribute, key.time)) {
                    let before = i.checked_sub(1).map(|b| curve.keys[b].next_interp);
                    out.push((before, key));
                }
            }
        }
        out
    }

    /// Keeps a curve as its buffer curve. One it already has stays, unless
    /// `replace` asks for a fresh one.
    fn keep_buffer(&mut self, attribute: PathId, replace: bool) {
        let Some(curve) = self.curves.iter().find(|c| c.attribute == attribute) else {
            return;
        };
        let buffer = Buffer {
            attribute,
            keys: curve.keys.clone(),
            pre: curve.info.pre_extrapolation,
            post: curve.info.post_extrapolation,
        };
        match self.buffers.iter_mut().find(|b| b.attribute == attribute) {
            Some(kept) if replace => *kept = buffer,
            Some(_) => return,
            None => self.buffers.push(buffer),
        }
        self.buffer_samples.clear();
    }

    /// Leaves a drag's curve edits for the scene to take as one undo step,
    /// away from this thread. The curves as they are drawn now, which is
    /// as they were before the drag, are kept as their buffer curves.
    fn leave_edits(
        &mut self,
        ctx: &mut ToolContext<'_>,
        label: &str,
        edits: Vec<(PathId, CurveEdit)>,
    ) {
        if edits.is_empty() {
            return;
        }
        for (attribute, _) in &edits {
            self.keep_buffer(*attribute, false);
        }
        let commands = edits
            .into_iter()
            .map(|(attribute, edit)| Command::EditCurve { attribute, edit })
            .collect();
        let label = label.to_string();
        // The drag's pose preview goes as its edit lands.
        ctx.session.commit(Transaction { label, commands }, true);
        self.note = None;
    }

    /// Applies curve edits as one undo step. Returns whether they applied.
    /// A curve edited for the first time is kept as its buffer curve.
    fn apply_edits(
        &mut self,
        ctx: &mut ToolContext<'_>,
        label: &str,
        edits: Vec<(PathId, CurveEdit)>,
    ) -> bool {
        if edits.is_empty() {
            return false;
        }
        let edited: Vec<PathId> = edits.iter().map(|(attribute, _)| *attribute).collect();
        let commands = edits
            .into_iter()
            .map(|(attribute, edit)| Command::EditCurve { attribute, edit })
            .collect();
        let result = ctx.scene.apply(&Transaction {
            label: label.to_string(),
            commands,
        });
        match result {
            Ok(()) => {
                for attribute in edited {
                    self.keep_buffer(attribute, false);
                }
                ctx.session.history.record(label);
                self.note = None;
                true
            }
            Err(error) => {
                self.note = Some(error.reason());
                false
            }
        }
    }

    /// Applies one curve edit per curve `make` gives one for, as one undo
    /// step. Returns whether anything was applied.
    fn edit(
        &mut self,
        ctx: &mut ToolContext<'_>,
        label: &str,
        mut make: impl FnMut(&Curve, Vec<f64>) -> Option<CurveEdit>,
    ) -> bool {
        let edits: Vec<(PathId, CurveEdit)> = self
            .curves
            .iter()
            .filter_map(|curve| {
                make(curve, self.selected_times(curve.attribute))
                    .map(|edit| (curve.attribute, edit))
            })
            .collect();
        self.apply_edits(ctx, label, edits)
    }

    /// Where the selected keys sit on their curves. Keys keep their order,
    /// so keys an edit moves are found again by their places.
    fn selected_places(&self) -> Places {
        self.curves
            .iter()
            .map(|c| {
                let times = self.selected_times(c.attribute);
                let places: Vec<usize> = c
                    .keys
                    .iter()
                    .enumerate()
                    .filter(|(_, k)| times.contains(&k.time))
                    .map(|(i, _)| i)
                    .collect();
                (c.attribute, places)
            })
            .filter(|(_, places)| !places.is_empty())
            .collect()
    }

    fn move_edit(times: Vec<f64>, dt: f64, dv: f64, snap: bool, pre_only: bool) -> CurveEdit {
        if pre_only {
            CurveEdit::MovePre {
                times,
                dt,
                dv,
                snap,
            }
        } else {
            CurveEdit::MoveKeys {
                times,
                dt,
                dv,
                snap,
            }
        }
    }

    fn move_selected(
        &mut self,
        ctx: &mut ToolContext<'_>,
        dt: f64,
        dv: f64,
        snap: bool,
        pre_only: bool,
    ) -> bool {
        let places = self.selected_places();
        let label = if pre_only {
            "Move pre-values"
        } else {
            "Move keys"
        };
        let moved = self.edit(ctx, label, |_, times| {
            (!times.is_empty()).then(|| Self::move_edit(times, dt, dv, snap, pre_only))
        });
        if !moved {
            return false;
        }
        self.refresh(ctx.session, ctx.scene);
        self.selected.clear();
        for (attribute, places) in places {
            if let Some(curve) = self.curves.iter().find(|c| c.attribute == attribute) {
                for place in places {
                    if let Some(key) = curve.keys.get(place) {
                        self.selected.push((attribute, key.time));
                    }
                }
            }
        }
        true
    }

    /// Leaves a drag's move of the selected keys for the scene to take.
    fn leave_move(
        &mut self,
        ctx: &mut ToolContext<'_>,
        dt: f64,
        dv: f64,
        snap: bool,
        pre_only: bool,
    ) {
        let places = self.selected_places();
        let label = if pre_only {
            "Move pre-values"
        } else {
            "Move keys"
        };
        let edits: Vec<(PathId, CurveEdit)> = self
            .curves
            .iter()
            .filter_map(|curve| {
                let times = self.selected_times(curve.attribute);
                (!times.is_empty()).then(|| {
                    (
                        curve.attribute,
                        Self::move_edit(times, dt, dv, snap, pre_only),
                    )
                })
            })
            .collect();
        if edits.is_empty() {
            return;
        }
        self.leave_edits(ctx, label, edits);
        self.reselect = Some((places, ctx.session.history.changes()));
    }

    fn insert(&mut self, ctx: &mut ToolContext<'_>) {
        let time = ctx.session.time();
        // With nothing animated at all every channel gets its first key.
        let any = self.curves.iter().any(Curve::animated);
        if any && !self.curves.iter().any(Curve::shown) {
            self.note = Some("Every curve is hidden: show one to key it".into());
            return;
        }
        let targets: Vec<PathId> = self
            .curves
            .iter()
            .filter(|c| c.shown() || !any)
            .map(|c| c.attribute)
            .collect();
        let inserted = self.edit(ctx, "Insert key", |curve, _| {
            targets
                .contains(&curve.attribute)
                .then_some(CurveEdit::InsertKey { time })
        });
        if !inserted {
            return;
        }
        self.refresh(ctx.session, ctx.scene);
        let keys: Vec<(PathId, f64)> = self
            .curves
            .iter()
            .filter(|c| targets.contains(&c.attribute))
            .filter_map(|c| {
                c.keys
                    .iter()
                    .find(|k| (k.time - time).abs() < 1e-6)
                    .map(|k| (c.attribute, k.time))
            })
            .collect();
        self.select(SelectMode::Replace, &keys);
    }

    /// Spline curves with a selected key, or every shown spline curve when
    /// no key is selected.
    fn shaping_targets(&self) -> Vec<PathId> {
        if !self.selected.is_empty() {
            return self
                .curves
                .iter()
                .filter(|c| c.info.tangents && !self.selected_times(c.attribute).is_empty())
                .map(|c| c.attribute)
                .collect();
        }
        self.curves
            .iter()
            .filter(|c| c.info.tangents && c.shown())
            .map(|c| c.attribute)
            .collect()
    }

    fn tangents(&mut self, ctx: &mut ToolContext<'_>, tangent: Tangent, side: KeySide) {
        let label = format!("{} tangents", tangent.label());
        let applied = self.edit(ctx, &label, |curve, times| {
            (curve.info.tangents && !times.is_empty()).then_some(CurveEdit::Tangents {
                times,
                tangent,
                side,
            })
        });
        if !applied && self.note.is_none() && !self.selected.is_empty() {
            self.note = Some("Time samples have no tangents".into());
        }
    }

    fn break_or_unify(&mut self, ctx: &mut ToolContext<'_>, unify: bool) {
        let label = if unify {
            "Unify tangents"
        } else {
            "Break tangents"
        };
        let applied = self.edit(ctx, label, |curve, times| {
            (curve.info.tangents && !times.is_empty()).then_some(if unify {
                CurveEdit::Unify { times }
            } else {
                CurveEdit::Break { times }
            })
        });
        if !applied && self.note.is_none() && !self.selected.is_empty() {
            self.note = Some("Time samples have no tangents".into());
        }
    }

    fn extrapolate(&mut self, ctx: &mut ToolContext<'_>, before: bool, mode: Extrapolation) {
        let targets = self.shaping_targets();
        let side = if before { "before" } else { "after" };
        let label = format!("{} {side}", mode.label());
        let applied = self.edit(ctx, &label, |curve, _| {
            targets
                .contains(&curve.attribute)
                .then_some(CurveEdit::Extrapolate {
                    pre: before.then_some(mode),
                    post: (!before).then_some(mode),
                })
        });
        if !applied && self.note.is_none() {
            self.note = Some("Only splines extrapolate".into());
        }
    }

    /// Makes the selected dual-valued keys single-valued again.
    fn make_single(&mut self, ctx: &mut ToolContext<'_>) {
        let applied = self.edit(ctx, "Make single", |curve, times| {
            let dual: Vec<f64> = curve
                .keys
                .iter()
                .filter(|k| k.dual && times.contains(&k.time))
                .map(|k| k.time)
                .collect();
            (curve.info.tangents && !dual.is_empty()).then_some(CurveEdit::Single { times: dual })
        });
        if !applied && self.note.is_none() {
            self.note = Some("No selected key arrives at a value of its own".into());
        }
    }

    /// Swaps each buffer curve with the curve it was kept from: the curve
    /// takes the buffer's keys and the buffer takes the curve's. With keys
    /// selected, only their curves swap.
    fn swap_buffers(&mut self, ctx: &mut ToolContext<'_>) {
        let picked: Vec<PathId> = self.selected.iter().map(|(a, _)| *a).collect();
        let edits: Vec<(PathId, CurveEdit)> = self
            .buffers
            .iter()
            .filter(|b| picked.is_empty() || picked.contains(&b.attribute))
            .filter(|b| !self.is_hidden(b.attribute))
            .map(|b| {
                (
                    b.attribute,
                    CurveEdit::Replace {
                        keys: b.keys.clone(),
                        pre: Some(b.pre),
                        post: Some(b.post),
                    },
                )
            })
            .collect();
        if edits.is_empty() {
            self.note = Some("No buffer curve to swap: edit a curve or snapshot it first".into());
            return;
        }
        // What the curves are now becomes their buffers.
        let swapped: Vec<PathId> = edits.iter().map(|(attribute, _)| *attribute).collect();
        let before = self.curves.clone();
        if self.apply_edits(ctx, "Swap buffer curves", edits) {
            for curve in before.iter().filter(|c| swapped.contains(&c.attribute)) {
                if let Some(buffer) = self
                    .buffers
                    .iter_mut()
                    .find(|b| b.attribute == curve.attribute)
                {
                    buffer.keys = curve.keys.clone();
                    buffer.pre = curve.info.pre_extrapolation;
                    buffer.post = curve.info.post_extrapolation;
                }
            }
            self.buffer_samples.clear();
            self.selected.clear();
        }
    }

    /// What a typed field shows: the selected keys' frame, value or
    /// arriving value when they all agree, and nothing when they differ
    /// (or, for the arriving value, when one of them is not dual-valued).
    pub fn field_text(&self, field: Field) -> String {
        let keys = self.selected_keys();
        let Some(first) = keys.first() else {
            return String::new();
        };
        let all = |of: &dyn Fn(&Key) -> f64| {
            let value = of(first);
            keys.iter()
                .all(|k| (of(k) - value).abs() < 1e-12)
                .then_some(value)
        };
        let shown = match field {
            Field::Time => all(&|k| k.time),
            Field::Value => all(&|k| k.value),
            Field::Pre => all(&|k| k.pre_value).filter(|_| keys.iter().all(|k| k.dual)),
        };
        shown.map(number_field).unwrap_or_default()
    }

    /// Where the three typed fields sit, along the top of the plot.
    fn field_rects(plot: Rect) -> [(Field, Rect); 3] {
        let mut x = plot.max.x - 3.0 * (FIELD_WIDTH + 6.0) + 6.0;
        Field::ALL.map(|field| {
            let rect = Rect::from_xywh(x, plot.min.y - TOP + 5.0, FIELD_WIDTH, FIELD_HEIGHT);
            x += FIELD_WIDTH + 6.0;
            (field, rect)
        })
    }

    /// Where the tangent bar's buttons sit: in the plot's top right corner,
    /// under the fields.
    fn bar_rects(plot: Rect) -> Vec<(BarButton, Rect)> {
        // New buttons go in front, so the buttons after them stay put.
        let mut buttons = vec![
            (BarButton::Layers, BAR_BUTTON + 44.0),
            (BarButton::CurveType, BAR_BUTTON + 12.0),
        ];
        buttons.extend(
            Tangent::ALL
                .into_iter()
                .map(|t| (BarButton::Type(t), BAR_BUTTON)),
        );
        buttons.push((BarButton::Side, BAR_BUTTON));
        buttons.push((BarButton::Break, BAR_BUTTON + 6.0));
        let total: f32 = buttons.iter().map(|(_, w)| w + 4.0).sum();
        let mut x = (plot.max.x - total).max(plot.min.x);
        buttons
            .into_iter()
            .map(|(button, width)| {
                let rect = Rect::from_xywh(x, plot.min.y + 4.0, width, FIELD_HEIGHT);
                x += width + 4.0;
                (button, rect)
            })
            .collect()
    }

    /// Whether Break (false) or Unify (true) is what the bar offers: Unify
    /// once every selected key is broken.
    fn offers_unify(&self) -> bool {
        let keys = self.selected_keys();
        !keys.is_empty() && keys.iter().all(|k| k.broken)
    }

    /// Whether the curves a shaping edit goes to are Hermite: `None` when
    /// there are none or they differ.
    fn shared_hermite(&self) -> Option<bool> {
        let targets = self.shaping_targets();
        let mut types = self
            .curves
            .iter()
            .filter(|c| targets.contains(&c.attribute))
            .map(|c| c.info.hermite);
        let first = types.next()?;
        types.all(|t| t == first).then_some(first)
    }

    /// Makes the selected keys' curves, or every shown spline, Hermite, or
    /// Bezier again once they all are Hermite.
    fn flip_curve_type(&mut self, ctx: &mut ToolContext<'_>) {
        let targets = self.shaping_targets();
        let hermite = self.shared_hermite() != Some(true);
        let label = if hermite {
            "Hermite curve"
        } else {
            "Bezier curve"
        };
        let applied = self.edit(ctx, label, |curve, _| {
            (targets.contains(&curve.attribute) && curve.info.hermite != hermite)
                .then_some(CurveEdit::CurveType { hermite })
        });
        if !applied && self.note.is_none() {
            self.note = Some("Time samples have no curve type".into());
        }
    }

    /// The shown curve within reach of a point, and the whole frame there.
    fn curve_at(&self, frame: &Frame, plot: Rect, point: Vec2) -> Option<(PathId, f64)> {
        const REACH: f32 = 10.0;
        if !plot.contains(point) {
            return None;
        }
        let (time, _) = frame.to_graph(plot, point);
        let mut best: Option<(f32, PathId)> = None;
        for samples in &self.samples {
            let (t0, t1, count) = samples.span;
            if count < 2 || samples.values.len() != count as usize || t1 <= t0 {
                continue;
            }
            let at = ((time - t0) / (t1 - t0) * f64::from(count - 1)).round();
            let Some(value) = samples.values.get(at.max(0.0) as usize) else {
                continue;
            };
            if !value.is_finite() {
                continue;
            }
            let away = (frame.to_screen(plot, time, *value).y - point.y).abs();
            if away <= REACH && !matches!(best, Some((d, _)) if d <= away) {
                best = Some((away, samples.attribute));
            }
        }
        best.map(|(_, attribute)| (attribute, time.round()))
    }

    /// Keys the curve under a point at the whole frame there and selects
    /// the key: what a second tap on a curve does.
    fn insert_at(&mut self, ctx: &mut ToolContext<'_>, frame: &Frame, plot: Rect, point: Vec2) {
        let Some((attribute, time)) = self.curve_at(frame, plot, point) else {
            return;
        };
        let edits = vec![(attribute, CurveEdit::InsertKey { time })];
        if self.apply_edits(ctx, "Insert key", edits) {
            self.refresh(ctx.session, ctx.scene);
            self.select(SelectMode::Replace, &[(attribute, time)]);
        }
    }

    fn press_bar(&mut self, ctx: &mut ToolContext<'_>, button: BarButton) {
        match button {
            BarButton::Layers => {
                self.active_layer = !self.active_layer;
                self.selected.clear();
            }
            BarButton::CurveType => self.flip_curve_type(ctx),
            BarButton::Type(tangent) => self.tangents(ctx, tangent, self.side),
            BarButton::Side => {
                self.side = match self.side {
                    KeySide::Both => KeySide::In,
                    KeySide::In => KeySide::Out,
                    KeySide::Out => KeySide::Both,
                }
            }
            BarButton::Break => {
                let unify = self.offers_unify();
                self.break_or_unify(ctx, unify);
            }
        }
    }

    /// Steps the selected keys to the type after the one they share. Right
    /// after a step it goes on from the type it set: a spline key at a peak
    /// reads as a flat one, and one on a slope as none.
    fn cycle_tangent(&mut self, ctx: &mut ToolContext<'_>) {
        let went = self
            .cycled
            .filter(|(_, changes)| *changes == ctx.session.history.changes())
            .map(|(tangent, _)| tangent);
        let now = went.or_else(|| shared_tangent(&self.selected_segments(), self.side));
        let next = match now.and_then(|t| Tangent::ALL.iter().position(|a| *a == t)) {
            Some(at) => Tangent::ALL[(at + 1) % Tangent::ALL.len()],
            None => Tangent::ALL[0],
        };
        let before = ctx.session.history.changes();
        self.tangents(ctx, next, self.side);
        let after = ctx.session.history.changes();
        self.cycled = (after != before).then_some((next, after));
    }

    fn draw_bar(&self, list: &mut DrawList, plot: Rect) {
        let keys = self.selected_keys();
        let shared = shared_tangent(&self.selected_segments(), self.side);
        let ink = if keys.is_empty() { DIM } else { theme::TEXT };
        for (button, rect) in Self::bar_rects(plot) {
            let (label, lit) = match button {
                BarButton::Layers if self.active_layer => ("Active layer", true),
                BarButton::Layers => ("All layers", false),
                BarButton::CurveType => match self.shared_hermite() {
                    Some(true) => ("Hermite", false),
                    Some(false) => ("Bezier", false),
                    None => ("Curve", false),
                },
                BarButton::Type(t) => (t.label(), shared == Some(t)),
                BarButton::Side => (side_label(self.side), false),
                BarButton::Break if self.offers_unify() => ("Unify", false),
                BarButton::Break => ("Break", false),
            };
            let edge = if lit { theme::ACTIVE } else { theme::LINE };
            list.rect(rect, 4.0, theme::PANEL, edge, LAYER + 6);
            let at = Vec2::new(
                rect.min.x + (rect.width() - font::width(label, 11.0)) * 0.5,
                rect.min.y + 4.0,
            );
            let ink = if button == BarButton::Layers {
                theme::TEXT
            } else {
                ink
            };
            list.text(at, 11.0, ink, label, LAYER + 7);
        }
    }

    fn typing_origin(pane: Rect, plot: Rect, field: Field) -> Vec2 {
        let rect = Self::field_rects(plot)
            .iter()
            .find(|(f, _)| *f == field)
            .map_or(pane, |(_, r)| *r);
        Vec2::new(
            (rect.max.x - TYPING_WIDTH).max(pane.min.x),
            rect.max.y + 4.0,
        )
    }

    /// Opens a typed field on the selected keys.
    fn open_field(&mut self, field: Field) {
        if self.selected.is_empty() {
            self.note = Some("Select keys to type their frame or value".into());
            return;
        }
        let prompt = match field {
            Field::Time => "Frame of the selected keys",
            Field::Value => "Value of the selected keys",
            Field::Pre => "Value the selected keys arrive with",
        };
        // The field opens with what the keys have now, all of it selected,
        // so what is typed replaces it.
        let now = self.field_text(field);
        self.typing = Some(Typing {
            field,
            text: TextField::new(prompt, &now),
            opened: now,
        });
    }

    /// Closes the open field and takes what was typed into it, as a press
    /// away from it does. One left as it opened is no edit.
    fn settle_field(&mut self, ctx: &mut ToolContext<'_>) {
        let Some(typing) = self.typing.take() else {
            return;
        };
        let text = typing.text.text().trim();
        if !text.is_empty() && text != typing.opened {
            self.note = None;
            self.submit_field(ctx, typing.field, text);
        }
    }

    /// Gives the selected keys a typed frame, value or arriving value.
    fn submit_field(&mut self, ctx: &mut ToolContext<'_>, field: Field, text: &str) {
        let number = match text.trim().parse::<f64>() {
            Ok(number) if number.is_finite() => number,
            _ => {
                self.note = Some(format!("{} must be a finite number", field.label()));
                return;
            }
        };
        if self.selected.is_empty() {
            self.note = Some("Select keys first".into());
            return;
        }
        match field {
            Field::Time => {
                // The earliest selected key lands on the frame; the rest
                // keep their distance from it.
                let earliest = self
                    .selected
                    .iter()
                    .map(|(_, t)| *t)
                    .fold(f64::INFINITY, f64::min);
                let dt = number - earliest;
                if dt.abs() < 1e-12 {
                    return;
                }
                let taken = self.curves.iter().find_map(|c| {
                    let times = self.selected_times(c.attribute);
                    times.iter().map(|t| t + dt).find(|target| {
                        c.keys
                            .iter()
                            .any(|k| (k.time - target).abs() < 1e-9 && !times.contains(&k.time))
                    })
                });
                if let Some(frame) = taken {
                    self.note = Some(format!(
                        "Frame {} already has a key; nothing moved",
                        number_field(frame)
                    ));
                    return;
                }
                self.move_selected(ctx, dt, 0.0, false, false);
            }
            Field::Value => {
                self.edit(ctx, "Set key value", |_, times| {
                    (!times.is_empty()).then_some(CurveEdit::SetValue {
                        times,
                        value: number,
                    })
                });
            }
            Field::Pre => {
                let applied = self.edit(ctx, "Set key pre-value", |curve, times| {
                    (curve.info.tangents && !times.is_empty()).then_some(CurveEdit::SetPreValue {
                        times,
                        value: number,
                    })
                });
                if !applied && self.note.is_none() {
                    self.note = Some("An arriving value does not apply to time samples".into());
                }
            }
        }
        self.refresh(ctx.session, ctx.scene);
    }

    /// The curve edits a drag stands for, with its undo label.
    fn drag_edits(
        &self,
        drag: &Drag,
        frame: &Frame,
        plot: Rect,
    ) -> (&'static str, Vec<(PathId, CurveEdit)>) {
        match *drag {
            Drag::Move {
                start,
                now,
                snap,
                constrain,
                pre_only,
            } => {
                let (dt, dv) = move_delta(frame, plot, start, now, constrain);
                let label = if pre_only {
                    "Move pre-values"
                } else {
                    "Move keys"
                };
                if dt == 0.0 && dv == 0.0 {
                    return (label, Vec::new());
                }
                let edits = self
                    .curves
                    .iter()
                    .filter_map(|c| {
                        let times = self.selected_times(c.attribute);
                        (!times.is_empty())
                            .then(|| (c.attribute, Self::move_edit(times, dt, dv, snap, pre_only)))
                    })
                    .collect();
                (label, edits)
            }
            Drag::Tangent {
                attribute,
                time,
                side,
                anchor,
                now,
                ..
            } => {
                let (slope, width) = tangent_from_handle(
                    frame.to_graph(plot, anchor),
                    frame.to_graph(plot, now),
                    side,
                );
                // A Hermite curve's handles have no length of their own.
                let hermite = self
                    .curves
                    .iter()
                    .any(|c| c.attribute == attribute && c.info.hermite);
                let edit = CurveEdit::SetTangent {
                    times: vec![time],
                    side,
                    slope,
                    width: (!self.fixed_length && !hermite).then_some(width),
                };
                ("Edit Tangent", vec![(attribute, edit)])
            }
            Drag::Marquee { .. } | Drag::Pan { .. } | Drag::Zoom { .. } => ("", Vec::new()),
        }
    }

    /// Works out what the drag would make of the curves it edits, to draw
    /// until it is let go, and has the scene pose with them. Nothing is
    /// authored.
    fn preview_drag(&mut self, scene: &mut dyn Scene, frame: &Frame, plot: Rect) {
        self.preview.clear();
        let Some(drag) = self.drag else {
            return;
        };
        let (_, edits) = self.drag_edits(&drag, frame, plot);
        // A scene without curve previews draws the curves alone.
        let _ = scene.preview_curves(&edits);
        let places = self.selected_places();
        let count = sample_count(plot);
        for (attribute, edit) in edits {
            let Some((keys, values)) =
                scene.curve_preview(attribute, &edit, frame.t0, frame.t1, count)
            else {
                continue;
            };
            let moved = places
                .iter()
                .find(|(a, _)| *a == attribute)
                .map(|(_, p)| p.clone())
                .unwrap_or_default();
            self.preview.push(Preview {
                attribute,
                keys,
                values,
                moved,
            });
        }
    }

    fn commit_drag(&mut self, ctx: &mut ToolContext<'_>, drag: Drag, frame: Frame, plot: Rect) {
        self.preview.clear();
        let waiting = ctx.session.outbox.len();
        self.finish_drag(ctx, drag, frame, plot);
        if ctx.session.outbox.len() == waiting {
            // Nothing was left to land and take the pose preview with it.
            let _ = ctx.scene.preview_curves(&[]);
        }
    }

    fn finish_drag(&mut self, ctx: &mut ToolContext<'_>, drag: Drag, frame: Frame, plot: Rect) {
        match drag {
            Drag::Move {
                start,
                now,
                snap,
                constrain,
                pre_only,
            } => {
                let (dt, dv) = move_delta(&frame, plot, start, now, constrain);
                if dt != 0.0 || dv != 0.0 {
                    self.leave_move(ctx, dt, dv, snap, pre_only);
                }
            }
            Drag::Tangent { start, now, .. } => {
                // A handle let go where it was taken is no edit.
                if now != start {
                    let (label, edits) = self.drag_edits(&drag, &frame, plot);
                    self.leave_edits(ctx, label, edits);
                    self.refresh(ctx.session, ctx.scene);
                }
            }
            Drag::Marquee { start, now, mode } => {
                let area = span(start, now);
                let keys: Vec<(PathId, f64)> = self
                    .curves
                    .iter()
                    .filter(|c| c.shown())
                    .flat_map(|c| {
                        c.keys
                            .iter()
                            .filter(|k| {
                                k.value.is_finite()
                                    && area.contains(frame.to_screen(plot, k.time, k.value))
                            })
                            .map(|k| (c.attribute, k.time))
                    })
                    .collect();
                self.select(mode, &keys);
            }
            Drag::Pan { .. } | Drag::Zoom { .. } => {}
        }
    }

    fn draw_grid(list: &mut DrawList, frame: &Frame, pane: Rect, plot: Rect, docked: bool) {
        let t_step = nice_step(frame.t1 - frame.t0, f64::from(plot.width() / 80.0), 1.0);
        let mut t = (frame.t0 / t_step).ceil() * t_step;
        while t <= frame.t1 {
            let x = frame.to_screen(plot, t, frame.v0).x;
            list.polyline(
                &[Vec2::new(x, plot.min.y), Vec2::new(x, plot.max.y)],
                1.0,
                GRID,
                LAYER + 1,
            );
            // Docked, the timeline's ruler right below names the frames.
            if !docked {
                let at = Vec2::new(x + 2.0, plot.max.y + 4.0);
                list.text(at, 11.0, DIM, &number_text(t, t_step), LAYER + 2);
            }
            t += t_step;
        }
        let v_step = nice_step(frame.v1 - frame.v0, f64::from(plot.height() / 50.0), 0.0);
        let mut v = (frame.v0 / v_step).ceil() * v_step;
        while v <= frame.v1 {
            let y = frame.to_screen(plot, frame.t0, v).y;
            let colour = if v.abs() < v_step * 1e-6 { AXIS } else { GRID };
            list.polyline(
                &[Vec2::new(plot.min.x, y), Vec2::new(plot.max.x, y)],
                1.0,
                colour,
                LAYER + 1,
            );
            let x = if docked {
                plot.min.x + 4.0
            } else {
                pane.min.x + 6.0
            };
            let at = Vec2::new(x, y - 7.0);
            list.text(at, 11.0, DIM, &number_text(v, v_step), LAYER + 2);
            v += v_step;
        }
    }

    /// Fills in the values each shown curve draws from, keeping the ones
    /// that are still good: a curve's values hold until its keys or the
    /// view change, so an editor left open costs no sampling.
    fn resample(&mut self, scene: &dyn Scene, frame: &Frame, plot: Rect) {
        let span = (frame.t0, frame.t1, sample_count(plot));
        self.samples.retain(|s| s.span == span);
        self.buffer_samples.retain(|s| s.span == span);
        for curve in self.curves.iter().filter(|c| c.shown()) {
            if !self.samples.iter().any(|s| s.attribute == curve.attribute) {
                self.samples.push(Samples {
                    attribute: curve.attribute,
                    span,
                    values: scene.curve_values(curve.attribute, span.0, span.1, span.2),
                });
            }
        }
        if !self.show_buffers {
            return;
        }
        for buffer in &self.buffers {
            if self
                .buffer_samples
                .iter()
                .any(|s| s.attribute == buffer.attribute)
            {
                continue;
            }
            let replace = CurveEdit::Replace {
                keys: buffer.keys.clone(),
                pre: Some(buffer.pre),
                post: Some(buffer.post),
            };
            if let Some((_, values)) =
                scene.curve_preview(buffer.attribute, &replace, span.0, span.1, span.2)
            {
                self.buffer_samples.push(Samples {
                    attribute: buffer.attribute,
                    span,
                    values,
                });
            }
        }
    }

    fn draw_values(
        list: &mut DrawList,
        frame: &Frame,
        plot: Rect,
        values: &[f64],
        stroke: (f32, Rgba),
        layer: u32,
    ) {
        let count = values.len().max(2);
        let mut run: Vec<Vec2> = Vec::new();
        for (i, value) in values.iter().enumerate() {
            if value.is_finite() {
                let t = frame.t0 + (frame.t1 - frame.t0) * i as f64 / (count - 1) as f64;
                let point = frame.to_screen(plot, t, *value);
                run.push(Vec2::new(
                    point.x,
                    point.y.clamp(plot.min.y - 1000.0, plot.max.y + 1000.0),
                ));
            } else {
                if run.len() > 1 {
                    list.polyline(&run, stroke.0, stroke.1, layer);
                }
                run.clear();
            }
        }
        if run.len() > 1 {
            list.polyline(&run, stroke.0, stroke.1, layer);
        }
    }

    /// What the editor is moved and sized by.
    fn draw_shape(&self, list: &mut DrawList, pane: Rect, plot: Rect) {
        let held = |on: bool| if on { theme::ACTIVE } else { DIM };
        let bar = |list: &mut DrawList, y: f32, ink: Rgba| {
            let x = (pane.min.x + pane.max.x) * 0.5;
            let grip = Rect::from_xywh(x - 18.0, y, 36.0, 3.0);
            list.rect(grip, 1.5, ink, theme::NONE, LAYER + 3);
        };
        if self.docked {
            let on = matches!(self.shaping, Some(Shape::Lane { .. }));
            bar(list, pane.min.y + 1.0, held(on));
            return;
        }
        let on = matches!(self.shaping, Some(Shape::Place { .. }));
        bar(list, pane.min.y + 4.0, held(on));
        if self.float.is_some() {
            list.rect(pane, 0.0, theme::NONE, theme::LINE, LAYER + 1);
            let at = Vec2::new(plot.min.x, pane.min.y + 4.0);
            list.text(at, 12.0, theme::TEXT, "Graph editor", LAYER + 2);
        }
        let on = matches!(self.shaping, Some(Shape::Size { .. }));
        for n in 1..=3 {
            let away = 2.0 + 4.0 * n as f32;
            list.polyline(
                &[
                    Vec2::new(pane.max.x - away, pane.max.y - 2.0),
                    Vec2::new(pane.max.x - 2.0, pane.max.y - away),
                ],
                1.0,
                held(on),
                LAYER + 3,
            );
        }
    }

    /// The names, in their curves' colours, each after the mark that hides
    /// it: filled while the curve is on, a bare outline when it is off.
    fn draw_names(&self, list: &mut DrawList, pane: Rect, plot: Rect) {
        let names = self.names(pane, plot);
        for (n, mark, name) in names.row {
            let curve = &self.curves[n];
            let off = self.hidden.contains(&curve.attribute);
            let (fill, edge) = if off {
                (theme::NONE, DIM)
            } else {
                (curve.colour, curve.colour)
            };
            let box_ = Rect::from_xywh(mark.min.x + 1.0, mark.min.y + 7.0, 10.0, 10.0);
            list.rect(box_, 2.0, fill, edge, LAYER + 2);
            let ink = if curve.hidden { DIM } else { curve.colour };
            let at = Vec2::new(name.min.x, name.min.y + 5.0);
            list.text(at, 12.0, ink, &curve.name, LAYER + 2);
        }
        if let Some((count, rect)) = names.more {
            let at = Vec2::new(rect.min.x, rect.min.y + 5.0);
            list.text(at, 12.0, theme::TEXT, &format!("+{count}"), LAYER + 2);
        }
    }

    fn draw_graph(&self, session: &Session, list: &mut DrawList, pane: Rect, plot: Rect) {
        let Some(frame) = self.frame else {
            return;
        };
        // Moved off the viewport's edges it is there to have the scene in
        // sight as well.
        if !self.docked && self.float.is_none() {
            list.dim_scene = list.dim_scene.max(0.6);
        }
        list.rect(pane, 0.0, theme::PANEL, theme::NONE, LAYER);
        self.draw_shape(list, pane, plot);
        list.rect(plot, 0.0, theme::NONE, theme::LINE, LAYER + 1);
        Self::draw_grid(list, &frame, pane, plot, self.docked);
        // The current frame.
        let now = session.time();
        if now >= frame.t0 && now <= frame.t1 {
            let x = frame.to_screen(plot, now, frame.v0).x;
            list.polyline(
                &[Vec2::new(x, plot.min.y), Vec2::new(x, plot.max.y)],
                1.0,
                theme::ACTIVE,
                LAYER + 2,
            );
        }
        let shown: Vec<&Curve> = self.curves.iter().filter(|c| c.shown()).collect();
        if shown.is_empty() {
            let text = if session.selection.items().is_empty() {
                "Select controls to see their curves".to_string()
            } else if self.curves.iter().any(Curve::animated) {
                "Every curve is hidden: tap a mark or a name above to show one".to_string()
            } else if self.missing > 0 {
                format!(
                    "{} channels are not on the active layer yet: key them in the viewport",
                    self.missing
                )
            } else if let Some(keyed) = self.plain {
                let drawn = "Only rig controls have curves here";
                match keyed {
                    true => format!(
                        "{drawn}: this prim's keys are on the timeline, their values in the outliner"
                    ),
                    false => format!("{drawn}, and none is selected"),
                }
            } else {
                "No keys on the selection yet: I keys its channels here".to_string()
            };
            let at = Vec2::new(plot.min.x + 12.0, plot.min.y + 12.0);
            list.text(at, 13.0, DIM, &text, LAYER + 3);
        }
        // Buffer curves, beneath the curves they were kept from.
        if self.show_buffers {
            for samples in &self.buffer_samples {
                if self.is_hidden(samples.attribute) {
                    continue;
                }
                let stroke = (1.0, BUFFER);
                Self::draw_values(list, &frame, plot, &samples.values, stroke, LAYER + 2);
            }
        }
        // The curves; one a drag is editing draws as the drag would leave
        // it.
        for curve in &shown {
            let preview = self.preview.iter().find(|p| p.attribute == curve.attribute);
            let values = match preview {
                Some(preview) => Some(&preview.values),
                None => self
                    .samples
                    .iter()
                    .find(|s| s.attribute == curve.attribute)
                    .map(|s| &s.values),
            };
            if let Some(values) = values {
                let stroke = (1.5, curve.colour);
                Self::draw_values(list, &frame, plot, values, stroke, LAYER + 3);
            }
        }
        // The keys.
        for curve in &shown {
            let preview = self.preview.iter().find(|p| p.attribute == curve.attribute);
            let keys = preview.map_or(&curve.keys, |p| &p.keys);
            for (k, key) in keys.iter().enumerate() {
                if !key.value.is_finite() {
                    continue;
                }
                let selected = match preview {
                    Some(preview) if !preview.moved.is_empty() => preview.moved.contains(&k),
                    _ => self.selected.contains(&(curve.attribute, key.time)),
                };
                let at = frame.to_screen(plot, key.time, key.value);
                if selected && curve.info.tangents {
                    draw_handles(list, &frame, plot, keys, k);
                }
                let (fill, radius) = if selected {
                    (theme::ACTIVE, 4.5)
                } else {
                    (curve.colour, 3.5)
                };
                if key.dual && key.pre_value.is_finite() {
                    // The value it arrives with: a ring in the same column,
                    // joined to the mark it leaves from.
                    let pre = frame.to_screen(plot, key.time, key.pre_value);
                    if plot.contains(pre) || plot.contains(at) {
                        list.polyline(&[pre, at], 1.0, fill, LAYER + 4);
                    }
                    if plot.contains(pre) {
                        list.disc(pre, radius + 1.0, theme::PANEL, LAYER + 4);
                        list.disc(pre, radius, fill, LAYER + 5);
                        list.disc(pre, radius - 2.0, theme::PANEL, LAYER + 5);
                    }
                }
                if !plot.contains(at) {
                    continue;
                }
                list.disc(at, radius + 1.0, theme::PANEL, LAYER + 4);
                list.disc(at, radius, fill, LAYER + 5);
            }
        }
        if let Some(Drag::Marquee { start, now, .. }) = self.drag {
            list.rect(span(start, now), 0.0, MARQUEE, theme::ACTIVE, LAYER + 6);
        }
        self.draw_names(list, pane, plot);
        let fields = Self::field_rects(plot);
        // The typed fields: the selected keys' frame, value and arriving
        // value.
        for (field, rect) in fields {
            let open = self.typing.as_ref().is_some_and(|t| t.field == field);
            let edge = if open { theme::ACTIVE } else { theme::LINE };
            list.rect(rect, 4.0, theme::PANEL, edge, LAYER + 2);
            let at = Vec2::new(rect.min.x + 6.0, rect.min.y + 4.0);
            list.text(at, 11.0, DIM, field.label(), LAYER + 3);
            let text = self.field_text(field);
            let at = Vec2::new(
                rect.max.x - 6.0 - font::width(&text, 11.0),
                rect.min.y + 4.0,
            );
            list.text(at, 11.0, theme::TEXT, &text, LAYER + 3);
        }
        if !self.docked {
            self.draw_bar(list, plot);
        }
        if let Some(typing) = &self.typing {
            let origin = Self::typing_origin(pane, plot, typing.field);
            let layout = typing.text.layout(origin, TYPING_WIDTH);
            typing.text.draw(list, &layout, LAYER + 7);
        }
        // What is on that a glance at the curves does not show, or the
        // last thing that went wrong.
        let mut flags = Vec::new();
        if self.active_layer {
            flags.push(if self.missing > 0 {
                format!("Active layer ({} channels not on it yet)", self.missing)
            } else {
                "Active layer".to_string()
            });
        }
        if self.fixed_length {
            flags.push("Handles turn only".into());
        }
        if self.show_buffers {
            flags.push(format!("{} buffer curves", self.buffers.len()));
        }
        let (status, colour) = match &self.note {
            Some(note) => (note.clone(), theme::ACTIVE),
            None => (flags.join("   "), DIM),
        };
        if !status.is_empty() {
            let at = Vec2::new(plot.min.x + 60.0, plot.max.y - 18.0);
            list.text(at, 12.0, colour, &status, LAYER + 3);
        }
    }

    fn update_drag(&mut self, drag: Drag, at: Vec2, frame: &mut Frame, plot: Rect) -> Drag {
        match drag {
            Drag::Move {
                start,
                snap,
                constrain,
                pre_only,
                ..
            } => Drag::Move {
                start,
                now: at,
                snap,
                constrain,
                pre_only,
            },
            Drag::Tangent {
                attribute,
                time,
                side,
                anchor,
                start,
                grab,
                stepped,
                ..
            } => {
                let end = Vec2::new(at.x + grab.x, at.y + grab.y);
                Drag::Tangent {
                    attribute,
                    time,
                    side,
                    anchor,
                    start,
                    grab,
                    stepped,
                    now: if stepped {
                        snap_handle(anchor, start, end)
                    } else {
                        end
                    },
                }
            }
            Drag::Marquee { start, mode, .. } => Drag::Marquee {
                start,
                now: at,
                mode,
            },
            Drag::Pan { last } => {
                // Docked, the frames across are the timeline's to move.
                let across = if self.docked { 0.0 } else { at.x - last.x };
                frame.pan(plot, Vec2::new(across, at.y - last.y));
                self.frame = Some(*frame);
                Drag::Pan { last: at }
            }
            Drag::Zoom { start, last } => {
                let time_scale = if self.docked {
                    1.0
                } else {
                    (-f64::from(at.x - last.x) * 0.01).exp()
                };
                let value_scale = (f64::from(at.y - last.y) * 0.01).exp();
                frame.zoom(plot, start, time_scale, value_scale);
                self.frame = Some(*frame);
                Drag::Zoom { start, last: at }
            }
        }
    }

    /// One line on the editor's state, for `--script` checks: what is on,
    /// what is selected and what the typed fields show.
    fn summary(&self) -> String {
        let keys: usize = self.curves.iter().map(|c| c.keys.len()).sum();
        let selected = self.selected_keys();
        let all =
            |of: &dyn Fn(&Key) -> bool| !selected.is_empty() && selected.iter().all(|k| of(k));
        let names: Vec<&str> = self
            .curves
            .iter()
            .filter(|c| c.shown())
            .map(|c| c.name.as_str())
            .collect();
        let typing = self.typing.as_ref().map_or("none", |t| t.field.label());
        let mut words = vec![
            if self.open { "open" } else { "closed" }.to_string(),
            if self.docked { "docked" } else { "floating" }.to_string(),
            format!("curves={}", names.len()),
            format!("keys={keys}"),
            format!("selected={}", selected.len()),
            format!("handles={}", self.handles().len()),
            format!("frame={}", self.field_text(Field::Time)),
            format!("value={}", self.field_text(Field::Value)),
            format!("pre={}", self.field_text(Field::Pre)),
            format!("dual={}", all(&|k| k.dual)),
            format!("broken={}", all(&|k| k.broken)),
            format!("auto={}", all(&|k| k.pre_auto && k.post_auto)),
            format!("weighted={}", !self.fixed_length),
            format!("side={}", side_label(self.side).to_lowercase()),
            format!(
                "type={}",
                match self.shared_hermite() {
                    Some(true) => "hermite",
                    Some(false) => "bezier",
                    None => "none",
                }
            ),
            format!(
                "tangent={}",
                shared_tangent(&self.selected_segments(), self.side).map_or("custom", tangent_id)
            ),
            format!("layer={}", self.active_layer),
            format!("missing={}", self.missing),
            format!("buffers={}", self.buffers.len()),
            format!("buffers_shown={}", self.show_buffers),
            format!("typing={typing}"),
            format!(
                "hidden={}",
                self.curves
                    .iter()
                    .filter(|c| c.animated() && c.hidden)
                    .count()
            ),
            format!("names=[{}]", names.join(",")),
        ];
        // One key's tangents, to two places: a handle drag is checked by
        // them.
        if let [key] = selected[..] {
            words.push(format!("in={:.2}", key.pre_slope));
            words.push(format!("out={:.2}", key.post_slope));
            words.push(format!("in_width={:.2}", key.pre_width));
            words.push(format!("out_width={:.2}", key.post_width));
        }
        if let Some(note) = &self.note {
            words.push(format!("note=[{note}]"));
        }
        words.join(" ")
    }
}

/// A move's frames and value from a drag on screen; with `constrain`, only
/// along the axis the drag went furthest.
fn move_delta(frame: &Frame, plot: Rect, start: Vec2, now: Vec2, constrain: bool) -> (f64, f64) {
    let (ft, fv) = frame.per_pixel(plot);
    let mut dx = f64::from(now.x - start.x);
    let mut dy = f64::from(now.y - start.y);
    if constrain {
        if dx.abs() >= dy.abs() {
            dy = 0.0;
        } else {
            dx = 0.0;
        }
    }
    (dx * ft, -dy * fv)
}

/// A selected key's tangent handles: a line to each handle's end and a box
/// on it, hollow while the tangent eases by itself and filled once it is
/// an authored one.
fn draw_handles(list: &mut DrawList, frame: &Frame, plot: Rect, keys: &[Key], k: usize) {
    let key = &keys[k];
    let (inn, out) = handle_ends(keys, k);
    let mut one = |end: Option<(f64, f64)>, from_value: f64, auto: bool| {
        let Some((t, v)) = end else {
            return;
        };
        let from = frame.to_screen(plot, key.time, from_value);
        let to = frame.to_screen(plot, t, v);
        if !(to.x.is_finite() && to.y.is_finite()) {
            return;
        }
        list.polyline(&[from, to], 1.0, HANDLE, LAYER + 4);
        let half = HANDLE_BOX * 0.5;
        let square = Rect::from_xywh(to.x - half, to.y - half, HANDLE_BOX, HANDLE_BOX);
        let fill = if auto { theme::PANEL } else { HANDLE };
        list.rect(square, 0.0, fill, HANDLE, LAYER + 6);
    };
    one(inn, key.pre_value, key.pre_auto);
    one(out, key.value, key.post_auto);
}

fn tangent_items(prefix: &str) -> Vec<MenuItem> {
    Tangent::ALL
        .into_iter()
        .map(|t| {
            MenuItem::new(
                &format!("graph_editor.{prefix}.{}", tangent_id(t)),
                t.label(),
            )
        })
        .collect()
}

fn extrapolation_items(prefix: &str) -> Vec<MenuItem> {
    Extrapolation::PICKABLE
        .into_iter()
        .map(|m| {
            MenuItem::new(
                &format!("graph_editor.{prefix}.{}", extrapolation_id(m)),
                m.label(),
            )
        })
        .collect()
}

impl Tool for GraphEditor {
    fn info(&self) -> &ToolInfo {
        &INFO
    }

    fn menu_items(&self, session: &Session) -> Vec<MenuItem> {
        if !Self::on(session) {
            return Vec::new();
        }
        if !self.open {
            return vec![MenuItem::new("graph_editor.toggle", "Graph editor")];
        }
        let mut items = vec![
            MenuItem::new("graph_editor.frame_all", "Frame all"),
            MenuItem::new("graph_editor.frame_selected", "Frame selected"),
            MenuItem::new("graph_editor.insert", "Insert key"),
        ];
        if !self.selected.is_empty() {
            let mut tangents = tangent_items("tangent");
            tangents.push(MenuItem::submenu(
                "graph_editor.tangent_in",
                "In",
                tangent_items("tangent_in"),
            ));
            tangents.push(MenuItem::submenu(
                "graph_editor.tangent_out",
                "Out",
                tangent_items("tangent_out"),
            ));
            tangents.push(MenuItem::new("graph_editor.break", "Break"));
            tangents.push(MenuItem::new("graph_editor.unify", "Unify"));
            items.push(MenuItem::new("graph_editor.delete", "Delete keys"));
            items.push(MenuItem::submenu(
                "graph_editor.tangents",
                "Tangents",
                tangents,
            ));
            if self.selected_keys().iter().any(|k| k.dual) {
                items.push(MenuItem::new("graph_editor.single", "Make single"));
            }
        }
        items.push(MenuItem::submenu(
            "graph_editor.pre",
            "Before first key",
            extrapolation_items("pre"),
        ));
        items.push(MenuItem::submenu(
            "graph_editor.post",
            "After last key",
            extrapolation_items("post"),
        ));
        let pick = |on: bool, yes: &'static str, no: &'static str| if on { yes } else { no };
        items.push(MenuItem::submenu(
            "graph_editor.buffer",
            "Buffer curves",
            vec![
                MenuItem::new(
                    "graph_editor.buffer.show",
                    pick(self.show_buffers, "Hide", "Show"),
                ),
                MenuItem::new("graph_editor.buffer.snapshot", "Snapshot"),
                MenuItem::new("graph_editor.buffer.swap", "Swap"),
            ],
        ));
        items.push(MenuItem::submenu(
            "graph_editor.options",
            "Options",
            vec![
                MenuItem::new(
                    "graph_editor.weighted",
                    pick(self.fixed_length, "Weighted handles", "Handles turn only"),
                ),
                MenuItem::new(
                    "graph_editor.curve_type",
                    pick(
                        self.shared_hermite() == Some(true),
                        "Bezier curve",
                        "Hermite curve",
                    ),
                ),
                MenuItem::new(
                    "graph_editor.active_layer",
                    pick(self.active_layer, "All layers' curves", "Active layer only"),
                ),
                MenuItem::new(
                    "graph_editor.dock",
                    pick(self.docked, "Float over the scene", "Dock on the timeline"),
                ),
                MenuItem::new("graph_editor.fill", "Reset size and place"),
                MenuItem::new("graph_editor.show_all", "Show all curves"),
            ],
        ));
        items.push(MenuItem::new("graph_editor.toggle", "Close graph editor"));
        vec![MenuItem::submenu("graph_editor", "Graph", items)]
    }

    fn on_command(&mut self, ctx: &mut ToolContext<'_>, command: &str) -> Result<bool> {
        let Some(rest) = command.strip_prefix("graph_editor.") else {
            return Ok(false);
        };
        if !Self::on(ctx.session) {
            return Ok(false);
        }
        if rest == "toggle" {
            self.open = !self.open;
            self.drag = None;
            self.shaping = None;
            self.note = None;
            self.frame = None;
            self.typing = None;
            self.preview.clear();
            self.framed_for.clear();
            return Ok(true);
        }
        if !self.open {
            return Ok(false);
        }
        self.refresh(ctx.session, ctx.scene);
        self.note = None;
        if let Some((group, id)) = rest.split_once('.') {
            match group {
                "tangent" | "tangent_in" | "tangent_out" => {
                    let Some(tangent) = Tangent::ALL.into_iter().find(|t| tangent_id(*t) == id)
                    else {
                        return Ok(false);
                    };
                    let side = match group {
                        "tangent_in" => KeySide::In,
                        "tangent_out" => KeySide::Out,
                        _ => KeySide::Both,
                    };
                    self.tangents(ctx, tangent, side);
                }
                "pre" | "post" => {
                    let Some(mode) = Extrapolation::PICKABLE
                        .into_iter()
                        .find(|m| extrapolation_id(*m) == id)
                    else {
                        return Ok(false);
                    };
                    self.extrapolate(ctx, group == "pre", mode);
                }
                "buffer" => match id {
                    "show" => {
                        self.show_buffers = !self.show_buffers;
                        self.buffer_samples.clear();
                    }
                    "snapshot" => {
                        // The curves with a selected key, or every curve
                        // on show when no key is selected.
                        let picked: Vec<PathId> = self.selected.iter().map(|(a, _)| *a).collect();
                        let targets: Vec<PathId> = self
                            .curves
                            .iter()
                            .filter(|c| c.shown())
                            .map(|c| c.attribute)
                            .filter(|a| picked.is_empty() || picked.contains(a))
                            .collect();
                        for attribute in targets {
                            self.keep_buffer(attribute, true);
                        }
                        self.show_buffers = true;
                    }
                    "swap" => self.swap_buffers(ctx),
                    _ => return Ok(false),
                },
                "field" => {
                    let Some(field) = Field::ALL
                        .into_iter()
                        .find(|f| f.label().eq_ignore_ascii_case(id))
                    else {
                        return Ok(false);
                    };
                    self.open_field(field);
                }
                _ => return Ok(false),
            }
            self.refresh(ctx.session, ctx.scene);
            return Ok(true);
        }
        match rest {
            "frame_all" => self.frame_all(ctx.session),
            "frame_selected" => self.frame_selected(ctx.session),
            "insert" => self.insert(ctx),
            "delete" => {
                if self.edit(ctx, "Delete keys", |_, times| {
                    (!times.is_empty()).then_some(CurveEdit::DeleteKeys { times })
                }) {
                    self.selected.clear();
                }
            }
            "break" => self.break_or_unify(ctx, false),
            "unify" => self.break_or_unify(ctx, true),
            "break_toggle" => self.press_bar(ctx, BarButton::Break),
            "tangent_cycle" => self.cycle_tangent(ctx),
            "side" => self.press_bar(ctx, BarButton::Side),
            "curve_type" => self.flip_curve_type(ctx),
            "single" => self.make_single(ctx),
            "weighted" => self.fixed_length = !self.fixed_length,
            "active_layer" => self.press_bar(ctx, BarButton::Layers),
            "show_all" => self.show_all(),
            "fill" => {
                self.float = None;
                self.lane = None;
                self.samples.clear();
            }
            "dock" => {
                self.docked = !self.docked;
                self.shaping = None;
                self.drag = None;
                self.typing = None;
                self.frame = None;
                self.preview.clear();
                self.samples.clear();
                self.buffer_samples.clear();
            }
            _ => return Ok(false),
        }
        self.refresh(ctx.session, ctx.scene);
        Ok(true)
    }

    fn on_gesture(&mut self, ctx: &mut ToolContext<'_>, gesture: &Gesture) -> Result<bool> {
        if !Self::on(ctx.session) || !self.open {
            return Ok(false);
        }
        let (pane, plot) = self.layout(ctx.view.rect);
        if let Some(shape) = self.shaping {
            match gesture {
                Gesture::Drag { point, .. } | Gesture::DragEnd { point, .. } => {
                    self.reshape(ctx.view.rect, shape, point.position);
                    if matches!(gesture, Gesture::DragEnd { .. }) {
                        self.shaping = None;
                    }
                    return Ok(true);
                }
                Gesture::Cancel => return Ok(self.give_up_shape()),
                _ => {}
            }
        }
        // Nothing but this drag changes the curves while it lasts, so the
        // scene is not asked for them again on every move of the pen.
        let moving = self.drag.is_some() && matches!(gesture, Gesture::Drag { .. });
        if !moving {
            self.refresh(ctx.session, ctx.scene);
        }
        let mut frame = self.frame_or_default(ctx.session);
        match gesture {
            Gesture::Tap {
                position,
                device,
                modifiers,
            } => {
                if let Some(typing) = &self.typing {
                    let origin = Self::typing_origin(pane, plot, typing.field);
                    let layout = typing.text.layout(origin, TYPING_WIDTH);
                    if layout.panel.contains(*position) {
                        return Ok(true);
                    }
                    self.settle_field(ctx);
                }
                if !pane.contains(*position) {
                    // A tap on the lane's edge is not one on the scene.
                    return Ok(self.docked && edge_rect(pane).contains(*position));
                }
                if let Some(hit) = self.name_at(pane, plot, *position) {
                    self.tap_name(pane, plot, hit, modifiers.shift);
                    return Ok(true);
                }
                if !self.docked && Self::title_rect(pane, plot).contains(*position) {
                    let again = self
                        .title_tapped
                        .take()
                        .is_some_and(|when| when.elapsed().as_secs_f32() <= DOUBLE_TAP_SECONDS);
                    if again {
                        self.float = None;
                    } else {
                        self.title_tapped = Some(std::time::Instant::now());
                    }
                    return Ok(true);
                }
                if let Some((field, _)) = Self::field_rects(plot)
                    .into_iter()
                    .find(|(_, rect)| rect.contains(*position))
                {
                    self.open_field(field);
                    return Ok(true);
                }
                if !self.docked {
                    if let Some((button, _)) = Self::bar_rects(plot)
                        .into_iter()
                        .find(|(_, rect)| rect.contains(*position))
                    {
                        self.press_bar(ctx, button);
                        self.refresh(ctx.session, ctx.scene);
                        return Ok(true);
                    }
                }
                let mode = picker::select_mode(*device, *modifiers);
                match self.hit(&frame, plot, *position) {
                    Some((c, k, _, _)) => {
                        let key = (self.curves[c].attribute, self.curves[c].keys[k].time);
                        self.select(mode, &[key]);
                    }
                    None => {
                        // A second tap in the same place keys the curve there.
                        let again = self.tapped.take().is_some_and(|(at, when)| {
                            when.elapsed().as_secs_f32() <= DOUBLE_TAP_SECONDS
                                && (at.x - position.x).hypot(at.y - position.y) <= DOUBLE_TAP_SLOP
                        });
                        if again && mode == SelectMode::Replace {
                            self.insert_at(ctx, &frame, plot, *position);
                            return Ok(true);
                        }
                        self.tapped = Some((*position, std::time::Instant::now()));
                        if mode == SelectMode::Replace {
                            self.selected.clear();
                        }
                    }
                }
                Ok(true)
            }
            Gesture::DragBegin {
                device,
                point,
                modifiers,
                buttons,
            } => {
                let at = point.position;
                let shape = self
                    .shape_at(pane, plot, at)
                    .filter(|_| !(buttons.tertiary || modifiers.alt));
                if shape.is_none() && !pane.contains(at) {
                    return Ok(false);
                }
                self.settle_field(ctx);
                if shape.is_some() {
                    self.shaping = shape;
                    return Ok(true);
                }
                let key = self.hit(&frame, plot, at);
                // A handle is taken only when it is nearer than every key:
                // one with no length sits on its key.
                let handle = self
                    .hit_handle(&frame, plot, at)
                    .filter(|h| !key.is_some_and(|k| k.2 <= h.4));
                self.drag = Some(if buttons.tertiary || modifiers.alt {
                    if modifiers.shift {
                        Drag::Zoom {
                            start: at,
                            last: at,
                        }
                    } else {
                        Drag::Pan { last: at }
                    }
                } else if let Some((c, k, side, end, _)) = handle {
                    let key = &self.curves[c].keys[k];
                    let from = if side == KeySide::In {
                        key.pre_value
                    } else {
                        key.value
                    };
                    Drag::Tangent {
                        attribute: self.curves[c].attribute,
                        time: key.time,
                        side,
                        anchor: frame.to_screen(plot, key.time, from),
                        start: end,
                        grab: Vec2::new(end.x - at.x, end.y - at.y),
                        now: end,
                        stepped: modifiers.shift,
                    }
                } else if let Some((c, k, _, pre)) = key {
                    let key = (self.curves[c].attribute, self.curves[c].keys[k].time);
                    if !self.selected.contains(&key) {
                        let mode = if modifiers.shift {
                            SelectMode::Add
                        } else {
                            SelectMode::Replace
                        };
                        self.select(mode, &[key]);
                    }
                    Drag::Move {
                        start: at,
                        now: at,
                        snap: !modifiers.ctrl,
                        constrain: modifiers.shift,
                        pre_only: pre,
                    }
                } else {
                    Drag::Marquee {
                        start: at,
                        now: at,
                        mode: picker::select_mode(*device, *modifiers),
                    }
                });
                Ok(true)
            }
            Gesture::Drag { point, .. } | Gesture::DragEnd { point, .. } => {
                let Some(drag) = self.drag else {
                    return Ok(false);
                };
                let drag = self.update_drag(drag, point.position, &mut frame, plot);
                if matches!(gesture, Gesture::DragEnd { .. }) {
                    self.drag = None;
                    self.commit_drag(ctx, drag, frame, plot);
                } else {
                    self.drag = Some(drag);
                    self.preview_drag(ctx.scene, &frame, plot);
                }
                Ok(true)
            }
            Gesture::Navigate {
                center, pan, scale, ..
            } => {
                if !pane.contains(*center) {
                    return Ok(false);
                }
                let s = 1.0 / f64::from(scale.max(0.01));
                if self.docked {
                    frame.pan(plot, Vec2::new(0.0, pan.y));
                    frame.zoom(plot, *center, 1.0, s);
                } else {
                    frame.pan(plot, *pan);
                    frame.zoom(plot, *center, s, s);
                }
                self.frame = Some(frame);
                Ok(true)
            }
            Gesture::Scroll { position, lines } => {
                if !pane.contains(*position) {
                    return Ok(false);
                }
                let names = Rect {
                    min: Vec2::new(pane.min.x, plot.min.y - TOP),
                    max: Vec2::new(Self::field_rects(plot)[0].1.min.x, plot.min.y),
                };
                if names.contains(*position) {
                    // Over the names it goes along them.
                    let count = self.curves.iter().filter(|c| c.animated()).count();
                    if self.names(pane, plot).more.is_some() {
                        self.first_name = if *lines < 0.0 {
                            (self.first_name + 1).min(count - 1)
                        } else {
                            self.first_name.saturating_sub(1)
                        };
                    }
                    return Ok(true);
                }
                // Turned away zooms in, about what the pointer is on.
                let s = f64::from(-lines * WHEEL_ZOOM).exp();
                let across = if self.docked { 1.0 } else { s };
                frame.zoom(plot, *position, across, s);
                self.frame = Some(frame);
                Ok(true)
            }
            Gesture::Cancel => {
                self.preview.clear();
                let _ = ctx.scene.preview_curves(&[]);
                Ok(self.drag.take().is_some())
            }
            _ => Ok(false),
        }
    }

    fn draw(&mut self, ctx: &mut ToolContext<'_>, viewport: &mut Viewport) -> Result<()> {
        if !Self::on(ctx.session) || !self.open {
            if self.drag.take().is_some() {
                let _ = ctx.scene.preview_curves(&[]);
            }
            self.typing = None;
            self.preview.clear();
            self.give_up_shape();
            return Ok(());
        }
        // A drag holds the curves still: see `on_gesture`.
        if self.drag.is_none() {
            self.refresh_if_stale(ctx.session, ctx.scene);
        }
        let frame = self.frame_or_default(ctx.session);
        let (pane, plot) = self.layout(ctx.view.rect);
        self.resample(ctx.scene, &frame, plot);
        self.draw_graph(ctx.session, &mut viewport.editor_overlay, pane, plot);
        viewport.claims.push(pane);
        if self.docked {
            viewport.claims.push(edge_rect(pane));
        }
        Ok(())
    }

    fn wants_text(&self) -> bool {
        self.typing.is_some()
    }

    fn leave(&mut self, ctx: &mut ToolContext<'_>, position: Option<Vec2>) {
        // A press elsewhere is the gesture's.
        if position.is_none() && self.typing.is_some() {
            self.refresh(ctx.session, ctx.scene);
            self.settle_field(ctx);
            if let Some(why) = &self.note {
                ctx.session.said = Some(why.clone());
            }
        }
    }

    fn on_text(&mut self, ctx: &mut ToolContext<'_>, input: &TextInput) -> Result<bool> {
        let Some(typing) = self.typing.as_mut() else {
            return Ok(false);
        };
        let field = typing.field;
        if matches!(input, TextInput::Complete | TextInput::Previous) {
            // Tab takes the number and goes on to the next field, and
            // Shift+Tab back, unless it was refused.
            let kept = self.typing.take();
            if let Some(typing) = &kept {
                let text = typing.text.text().trim();
                self.note = None;
                if !text.is_empty() && text != typing.opened {
                    self.refresh(ctx.session, ctx.scene);
                    self.submit_field(ctx, field, text);
                }
            }
            if self.note.is_some() {
                self.typing = kept;
            } else {
                let all = Field::ALL;
                let at = all.iter().position(|f| *f == field).unwrap_or(0);
                let step = match input {
                    TextInput::Previous => all.len() - 1,
                    _ => 1,
                };
                self.open_field(all[(at + step) % all.len()]);
            }
            return Ok(true);
        }
        match typing.text.apply(input) {
            TextOutcome::Editing => self.note = None,
            TextOutcome::Submitted(text) => {
                let same = text.trim() == typing.opened;
                let kept = self.typing.take();
                self.note = None;
                if !same {
                    self.refresh(ctx.session, ctx.scene);
                    self.submit_field(ctx, field, &text);
                    // What was refused stays, to be put right: with the
                    // field gone, the next letters would be hotkeys.
                    if self.note.is_some() {
                        self.typing = kept;
                    }
                }
            }
            TextOutcome::Cancelled => self.typing = None,
        }
        Ok(true)
    }

    fn describe(&self) -> Option<String> {
        Some(self.summary())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ovrig_input::StrokePoint;
    use ovrig_render::NullRenderer;
    use ovrig_scene::NullScene;
    use ovrig_types::{Buttons, Modifiers, PointerDevice};
    use ovrig_viewport::ViewState;

    struct Rig {
        scene: NullScene,
        session: Session,
        view: ViewState,
    }

    fn rig() -> Rig {
        let mut scene = NullScene::new();
        let mut session = Session::new(scene.time_range());
        session.workspace = "animate";
        let control = scene.controls(PathId::INVALID)[0];
        session.selection.apply(SelectMode::Replace, &[control]);
        let view = ViewState {
            rect: Rect::from_xywh(0.0, 0.0, 800.0, 600.0),
            ..ViewState::default()
        };
        Rig {
            scene,
            session,
            view,
        }
    }

    fn ctx(r: &mut Rig) -> ToolContext<'_> {
        ToolContext {
            session: &mut r.session,
            scene: &mut r.scene,
            view: &r.view,
        }
    }

    fn drawn(tool: &mut GraphEditor, r: &mut Rig) -> Viewport {
        let mut viewport = Viewport::new(Box::new(NullRenderer::new(800, 600)), 800, 600);
        tool.draw(&mut ctx(r), &mut viewport).unwrap();
        viewport
    }

    fn point(position: Vec2) -> StrokePoint {
        StrokePoint {
            position,
            pressure: 1.0,
            tilt: Vec2::new(0.0, 0.0),
            contact_size: 0.0,
            time: 0.0,
        }
    }

    fn drag(tool: &mut GraphEditor, r: &mut Rig, from: Vec2, to: Vec2, modifiers: Modifiers) {
        let begin = Gesture::DragBegin {
            device: PointerDevice::Pen,
            point: point(from),
            modifiers,
            buttons: Buttons {
                primary: true,
                ..Buttons::default()
            },
        };
        assert!(tool.on_gesture(&mut ctx(r), &begin).unwrap());
        let end = Gesture::DragEnd {
            device: PointerDevice::Pen,
            point: point(to),
        };
        assert!(tool.on_gesture(&mut ctx(r), &end).unwrap());
        ovrig_scene::land_here(&mut r.scene, &mut r.session).unwrap();
        drawn(tool, r);
    }

    fn command(tool: &mut GraphEditor, r: &mut Rig, id: &str) -> bool {
        tool.on_command(&mut ctx(r), id).unwrap()
    }

    /// Opens the editor with keys at frames 1 and 10 on the first curve.
    fn keyed(r: &mut Rig) -> (GraphEditor, PathId) {
        let mut tool = GraphEditor::default();
        assert!(command(&mut tool, r, "graph_editor.toggle"));
        drawn(&mut tool, r);
        let attribute = tool.curves()[0].attribute;
        for (time, value) in [(1.0, 0.0), (10.0, 5.0)] {
            r.scene
                .apply(&Transaction {
                    label: "Key".into(),
                    commands: vec![Command::SetValues {
                        attribute,
                        time,
                        values: vec![value],
                    }],
                })
                .unwrap();
            // As whatever keys a control in the app does: the editor reads
            // its curves again when the history has moved.
            r.session.history.record("Key");
        }
        drawn(&mut tool, r);
        (tool, attribute)
    }

    fn key_screen(tool: &GraphEditor, r: &Rig, time: f64, value: f64) -> Vec2 {
        tool.frame()
            .unwrap()
            .to_screen(plot_of(r.view.rect, UNDER_TABS), time, value)
    }

    #[test]
    fn opens_in_animate_only_and_lists_the_selection_channels() {
        let mut r = rig();
        let mut tool = GraphEditor::default();
        r.session.workspace = "rig.rig";
        assert!(!command(&mut tool, &mut r, "graph_editor.toggle"));
        assert!(tool.menu_items(&r.session).is_empty());
        r.session.workspace = "animate";
        assert_eq!(tool.menu_items(&r.session)[0].id, "graph_editor.toggle");
        assert!(command(&mut tool, &mut r, "graph_editor.toggle"));
        let viewport = drawn(&mut tool, &mut r);
        assert!(tool.is_open());
        assert!(viewport.editor_overlay.dim_scene > 0.0);
        assert!(!tool.curves().is_empty());
        assert!(tool.curves().iter().all(|c| !c.shown()));
        let tx = tool
            .curves()
            .iter()
            .find(|c| c.name.ends_with(" tx"))
            .expect("a tx curve");
        assert_eq!(tx.colour, RED);
        assert!(command(&mut tool, &mut r, "graph_editor.toggle"));
        assert!(!tool.is_open());
    }

    #[test]
    fn insert_keys_every_channel_when_nothing_is_animated() {
        let mut r = rig();
        let mut tool = GraphEditor::default();
        command(&mut tool, &mut r, "graph_editor.toggle");
        drawn(&mut tool, &mut r);
        r.session.set_time(12.0);
        assert!(command(&mut tool, &mut r, "graph_editor.insert"));
        assert!(tool.curves().iter().all(Curve::shown));
        assert_eq!(tool.selected().len(), tool.curves().len());
        assert!(tool.selected().iter().all(|(_, t)| *t == 12.0));
        assert_eq!(r.session.history.undo(), Some("Insert key"));
    }

    fn tap_at(tool: &mut GraphEditor, r: &mut Rig, at: Vec2, shift: bool) {
        let tap = Gesture::Tap {
            device: PointerDevice::Pen,
            position: at,
            modifiers: Modifiers {
                shift,
                ..Modifiers::default()
            },
        };
        assert!(tool.on_gesture(&mut ctx(r), &tap).unwrap());
        drawn(tool, r);
    }

    fn middle(rect: Rect) -> Vec2 {
        Vec2::new(
            (rect.min.x + rect.max.x) * 0.5,
            (rect.min.y + rect.max.y) * 0.5,
        )
    }

    /// The mark and the name of the `n`th curve listed.
    fn name_of(tool: &GraphEditor, r: &Rig, n: usize) -> (Vec2, Vec2) {
        let (pane, plot) = tool.layout(r.view.rect);
        let names = tool.names(pane, plot);
        (middle(names.row[n].1), middle(names.row[n].2))
    }

    fn on_show(tool: &GraphEditor) -> Vec<PathId> {
        let shown = tool.curves().iter().filter(|c| c.shown());
        shown.map(|c| c.attribute).collect()
    }

    #[test]
    fn marks_and_names_say_which_curves_are_on_show() {
        let mut r = rig();
        r.view.rect = Rect::from_xywh(0.0, 0.0, 1400.0, 800.0);
        let (mut tool, a) = keyed(&mut r);
        let b = tool.curves()[1].attribute;
        r.scene
            .apply(&Transaction {
                label: "Key".into(),
                commands: vec![Command::SetValues {
                    attribute: b,
                    time: 5.0,
                    values: vec![2.0],
                }],
            })
            .unwrap();
        r.session.history.record("Key");
        drawn(&mut tool, &mut r);
        assert_eq!(on_show(&tool), [a, b]);

        // A mark hides its curve, and with it lets go of its keys.
        tool.select(SelectMode::Replace, &[(a, 1.0), (b, 5.0)]);
        let (mark, name) = name_of(&tool, &r, 0);
        tap_at(&mut tool, &mut r, mark, false);
        assert_eq!(on_show(&tool), [b]);
        assert_eq!(tool.selected(), &[(b, 5.0)]);
        assert!(tool.summary().contains("hidden=1"));
        // It is not there to take a key either, and stays listed.
        assert!(command(&mut tool, &mut r, "graph_editor.insert"));
        drawn(&mut tool, &mut r);
        assert_eq!(r.scene.curve_keys(a).len(), 2);
        // Hidden it stays while something else is selected in between.
        let items = r.session.selection.items().to_vec();
        r.session.selection.apply(SelectMode::Replace, &[]);
        drawn(&mut tool, &mut r);
        r.session.selection.apply(SelectMode::Replace, &items);
        drawn(&mut tool, &mut r);
        assert_eq!(on_show(&tool), [b]);
        tap_at(&mut tool, &mut r, mark, false);
        assert_eq!(on_show(&tool), [a, b]);

        // A name puts its curve on show alone, Shift adds one, and a tap
        // on the only one shows them all.
        tap_at(&mut tool, &mut r, name, false);
        assert_eq!(on_show(&tool), [a]);
        let (_, other) = name_of(&tool, &r, 1);
        tap_at(&mut tool, &mut r, other, true);
        assert_eq!(on_show(&tool), [a, b]);
        tap_at(&mut tool, &mut r, other, false);
        assert_eq!(on_show(&tool), [b]);
        tap_at(&mut tool, &mut r, other, false);
        assert_eq!(on_show(&tool), [a, b]);

        // With both hidden, nothing is keyed behind the user's back.
        let (other, _) = name_of(&tool, &r, 1);
        tap_at(&mut tool, &mut r, mark, false);
        tap_at(&mut tool, &mut r, other, false);
        assert!(on_show(&tool).is_empty());
        let depth = r.session.history.undo_depth();
        assert!(command(&mut tool, &mut r, "graph_editor.insert"));
        assert_eq!(r.session.history.undo_depth(), depth);
        assert!(tool.note().is_some());
        assert!(command(&mut tool, &mut r, "graph_editor.show_all"));
        assert_eq!(on_show(&tool), [a, b]);
    }

    #[test]
    fn the_floating_editor_moves_by_its_title_and_sizes_by_its_corner() {
        let mut r = rig();
        r.view.rect = Rect::from_xywh(10.0, 20.0, 1400.0, 800.0);
        let (mut tool, _) = keyed(&mut r);
        let view = r.view.rect;
        assert_eq!(tool.layout(view).0, view);

        // Drawn off the edges it comes along under the pointer, smaller,
        // and the scene is lit again.
        let none = Modifiers::default();
        let from = Vec2::new(700.0, 24.0);
        drag(&mut tool, &mut r, from, Vec2::new(720.0, 220.0), none);
        let (moved, plot) = tool.layout(view);
        assert!(moved.width() < view.width() && moved.height() < view.height());
        assert!(GraphEditor::title_rect(moved, plot).contains(Vec2::new(720.0, 220.0)));
        assert_eq!(drawn(&mut tool, &mut r).editor_overlay.dim_scene, 0.0);

        // By the corner, no smaller than is of use and no larger than the
        // viewport.
        let corner = middle(corner_rect(moved));
        let to = Vec2::new(corner.x - 60.0, corner.y + 30.0);
        drag(&mut tool, &mut r, corner, to, none);
        let sized = tool.layout(view).0;
        assert_eq!(sized.min, moved.min);
        assert!((sized.width() - moved.width() + 60.0).abs() < 0.01);
        assert!((sized.height() - moved.height() - 30.0).abs() < 0.01);
        let corner = middle(corner_rect(sized));
        drag(&mut tool, &mut r, corner, view.min, none);
        let least = tool.layout(view).0;
        assert_eq!(
            (least.width(), least.height()),
            (LEAST_FLOAT.x, LEAST_FLOAT.y)
        );

        // Closed and opened it is where it was; in a smaller viewport it
        // is still whole.
        assert!(command(&mut tool, &mut r, "graph_editor.toggle"));
        assert!(command(&mut tool, &mut r, "graph_editor.toggle"));
        assert_eq!(tool.layout(view).0, least);
        let small = Rect::from_xywh(0.0, 0.0, 300.0, 150.0);
        assert_eq!(tool.layout(small).0, small);

        // Escape gives the move up, and two taps on the title fill the
        // viewport again.
        let title = Vec2::new(least.min.x + 200.0, least.min.y + 4.0);
        let begin = Gesture::DragBegin {
            device: PointerDevice::Pen,
            point: point(title),
            modifiers: none,
            buttons: Buttons::default(),
        };
        let on = Gesture::Drag {
            device: PointerDevice::Pen,
            point: point(Vec2::new(title.x - 90.0, title.y + 40.0)),
        };
        tool.on_gesture(&mut ctx(&mut r), &begin).unwrap();
        tool.on_gesture(&mut ctx(&mut r), &on).unwrap();
        assert_ne!(tool.layout(view).0, least);
        assert!(tool.on_gesture(&mut ctx(&mut r), &Gesture::Cancel).unwrap());
        assert_eq!(tool.layout(view).0, least);
        tap_at(&mut tool, &mut r, title, false);
        tap_at(&mut tool, &mut r, title, false);
        assert_eq!(tool.layout(view).0, view);
    }

    #[test]
    fn the_lane_is_as_high_as_its_top_edge_is_dragged() {
        let mut r = rig();
        let (mut tool, _) = keyed(&mut r);
        assert!(command(&mut tool, &mut r, "graph_editor.dock"));
        let view = r.view.rect;
        let pane = tool.layout(view).0;
        assert_eq!(pane.height(), DOCK_HEIGHT);
        // The press just over the edge is the lane's, not the scene's.
        let edge = Vec2::new(300.0, pane.min.y - 3.0);
        assert!(drawn(&mut tool, &mut r)
            .claims
            .iter()
            .any(|c| c.contains(edge)));
        let none = Modifiers::default();
        drag(
            &mut tool,
            &mut r,
            edge,
            Vec2::new(300.0, edge.y - 70.0),
            none,
        );
        assert_eq!(tool.layout(view).0.height(), DOCK_HEIGHT + 70.0);
        let edge = Vec2::new(300.0, tool.layout(view).0.min.y);
        drag(&mut tool, &mut r, edge, Vec2::new(300.0, 0.0), none);
        assert_eq!(tool.layout(view).0.height(), view.height() - OVER_DOCK);
        let edge = Vec2::new(300.0, tool.layout(view).0.min.y);
        drag(&mut tool, &mut r, edge, Vec2::new(300.0, 900.0), none);
        assert_eq!(tool.layout(view).0.height(), LEAST_DOCK);
    }

    #[test]
    fn a_second_tap_on_a_curve_keys_it_there() {
        let mut r = rig();
        let (mut tool, attribute) = keyed(&mut r);
        drawn(&mut tool, &mut r);
        // Held samples: between the keys at 1 and 10 the curve is at 0.
        let at = key_screen(&tool, &r, 6.2, 0.0);
        let tap = Gesture::Tap {
            device: PointerDevice::Mouse,
            position: at,
            modifiers: Modifiers::default(),
        };
        assert!(tool.on_gesture(&mut ctx(&mut r), &tap).unwrap());
        assert_eq!(r.scene.curve_keys(attribute).len(), 2);
        assert!(tool.on_gesture(&mut ctx(&mut r), &tap).unwrap());
        let keys = r.scene.curve_keys(attribute);
        assert_eq!(keys.len(), 3);
        assert_eq!(keys[1].time, 6.0);
        assert_eq!(tool.selected(), &[(attribute, 6.0)]);
        assert_eq!(r.session.history.undo(), Some("Insert key"));
        // Off every curve two taps key nothing.
        drawn(&mut tool, &mut r);
        let off = Vec2::new(at.x, at.y - 60.0);
        let tap = Gesture::Tap {
            device: PointerDevice::Mouse,
            position: off,
            modifiers: Modifiers::default(),
        };
        assert!(tool.on_gesture(&mut ctx(&mut r), &tap).unwrap());
        assert!(tool.on_gesture(&mut ctx(&mut r), &tap).unwrap());
        assert_eq!(r.scene.curve_keys(attribute).len(), 3);
        // Samples have no curve type to change.
        assert!(command(&mut tool, &mut r, "graph_editor.curve_type"));
        assert!(tool.summary().contains("type=none"));
    }

    #[test]
    fn a_tap_selects_a_key_and_a_drag_moves_it_on_whole_frames() {
        let mut r = rig();
        let (mut tool, attribute) = keyed(&mut r);
        let at = key_screen(&tool, &r, 10.0, 5.0);
        let tap = Gesture::Tap {
            device: PointerDevice::Pen,
            position: at,
            modifiers: Modifiers::default(),
        };
        assert!(tool.on_gesture(&mut ctx(&mut r), &tap).unwrap());
        assert_eq!(tool.selected(), &[(attribute, 10.0)]);
        // About three frames right and one value unit down.
        let (ft, fv) = tool
            .frame()
            .unwrap()
            .per_pixel(plot_of(r.view.rect, UNDER_TABS));
        let to = Vec2::new(at.x + (3.2 / ft) as f32, at.y + (1.0 / fv) as f32);
        drag(&mut tool, &mut r, at, to, Modifiers::default());
        let keys = r.scene.curve_keys(attribute);
        assert_eq!(keys.len(), 2);
        assert_eq!(keys[1].time, 13.0);
        assert!((keys[1].value - 4.0).abs() < 0.05, "{}", keys[1].value);
        assert_eq!(tool.selected(), &[(attribute, 13.0)]);
        // Far left with Shift: only along time, and it stops a frame after
        // the first key.
        assert!(command(&mut tool, &mut r, "graph_editor.frame_all"));
        let (ft, _) = tool
            .frame()
            .unwrap()
            .per_pixel(plot_of(r.view.rect, UNDER_TABS));
        let at = key_screen(&tool, &r, 13.0, keys[1].value);
        let to = Vec2::new(at.x - (30.0 / ft) as f32, at.y + 3.0);
        let shift = Modifiers {
            shift: true,
            ..Modifiers::default()
        };
        drag(&mut tool, &mut r, at, to, shift);
        let moved = r.scene.curve_keys(attribute);
        assert_eq!(moved[0].time, 1.0);
        assert_eq!(moved[1].time, 2.0);
        assert_eq!(moved[1].value, keys[1].value);
    }

    #[test]
    fn a_marquee_selects_and_delete_removes() {
        let mut r = rig();
        let (mut tool, attribute) = keyed(&mut r);
        let plot = plot_of(r.view.rect, UNDER_TABS);
        drag(
            &mut tool,
            &mut r,
            Vec2::new(plot.min.x + 1.0, plot.min.y + 1.0),
            Vec2::new(plot.max.x - 1.0, plot.max.y - 1.0),
            Modifiers::default(),
        );
        assert_eq!(tool.selected().len(), 2);
        assert!(command(&mut tool, &mut r, "graph_editor.delete"));
        assert!(r.scene.curve_keys(attribute).is_empty());
        assert!(tool.selected().is_empty());
        r.scene.undo().unwrap();
        assert_eq!(r.scene.curve_keys(attribute).len(), 2);
    }

    #[test]
    fn the_tangent_bar_steps_its_side_and_reads_the_shared_type() {
        let mut r = rig();
        let (mut tool, attribute) = keyed(&mut r);
        tool.select(SelectMode::Replace, &[(attribute, 1.0)]);
        let plot = plot_of(r.view.rect, UNDER_TABS);
        let bar = GraphEditor::bar_rects(plot);
        assert_eq!(bar.len(), Tangent::ALL.len() + 4);
        let centre = |button: BarButton| {
            let rect = bar.iter().find(|(b, _)| *b == button).unwrap().1;
            Vec2::new(
                (rect.min.x + rect.max.x) * 0.5,
                (rect.min.y + rect.max.y) * 0.5,
            )
        };
        let tap = |position| Gesture::Tap {
            device: PointerDevice::Mouse,
            position,
            modifiers: Modifiers::default(),
        };
        for side in [KeySide::In, KeySide::Out, KeySide::Both] {
            assert!(tool
                .on_gesture(&mut ctx(&mut r), &tap(centre(BarButton::Side)))
                .unwrap());
            assert_eq!(tool.side, side);
        }
        // The key stays selected, and samples say why nothing changed.
        assert!(tool
            .on_gesture(
                &mut ctx(&mut r),
                &tap(centre(BarButton::Type(Tangent::Flat)))
            )
            .unwrap());
        assert_eq!(tool.selected().len(), 1);
        assert_eq!(tool.note(), Some("Time samples have no tangents"));
        assert!(command(&mut tool, &mut r, "graph_editor.tangent_cycle"));
        assert!(command(&mut tool, &mut r, "graph_editor.break_toggle"));

        let key = |pre_auto, post_auto, slope: f64, next_interp| Key {
            pre_auto,
            post_auto,
            pre_slope: slope,
            post_slope: slope,
            next_interp,
            ..Key::default()
        };
        let auto = key(true, true, 0.5, Interp::Curve);
        let flat = key(false, false, 0.0, Interp::Curve);
        let step = key(false, false, 0.0, Interp::Held);
        let custom = key(false, false, 0.5, Interp::Curve);
        let (curve, linear, held) = (
            Some(Interp::Curve),
            Some(Interp::Linear),
            Some(Interp::Held),
        );
        let shared = |keys: &[(Option<Interp>, &Key)], side| shared_tangent(keys, side);
        assert_eq!(
            shared(&[(curve, &auto)], KeySide::Both),
            Some(Tangent::Auto)
        );
        assert_eq!(
            shared(&[(curve, &flat)], KeySide::Both),
            Some(Tangent::Flat)
        );
        assert_eq!(shared(&[(curve, &step)], KeySide::Out), Some(Tangent::Step));
        // The in side is the segment before the key.
        assert_eq!(shared(&[(curve, &step)], KeySide::In), Some(Tangent::Flat));
        assert_eq!(
            shared(&[(linear, &flat)], KeySide::In),
            Some(Tangent::Linear)
        );
        assert_eq!(shared(&[(held, &flat)], KeySide::In), Some(Tangent::Step));
        // Both sides have a type when they have the same one.
        assert_eq!(shared(&[(linear, &flat)], KeySide::Both), None);
        assert_eq!(shared(&[(held, &step)], KeySide::Both), Some(Tangent::Step));
        assert_eq!(shared(&[(None, &step)], KeySide::Both), Some(Tangent::Step));
        assert_eq!(shared(&[(curve, &custom)], KeySide::Both), None);
        assert_eq!(
            shared(&[(curve, &auto), (curve, &flat)], KeySide::Both),
            None
        );
        assert_eq!(shared_tangent(&[], KeySide::Both), None);
    }

    #[test]
    fn samples_refuse_tangents_with_a_note() {
        let mut r = rig();
        let (mut tool, attribute) = keyed(&mut r);
        tool.select(SelectMode::Replace, &[(attribute, 1.0)]);
        assert!(command(&mut tool, &mut r, "graph_editor.tangent.flat"));
        assert_eq!(tool.note(), Some("Time samples have no tangents"));
        assert!(command(&mut tool, &mut r, "graph_editor.post.cycle"));
        assert_eq!(tool.note(), Some("Only splines extrapolate"));
        let ids: Vec<String> = tool.menu_items(&r.session)[0]
            .children
            .iter()
            .map(|m| m.id.clone())
            .collect();
        assert!(ids.contains(&"graph_editor.tangents".to_string()));
        assert!(ids.contains(&"graph_editor.post".to_string()));
        assert!(!command(&mut tool, &mut r, "graph_editor.tangent.wobbly"));
    }

    #[test]
    fn frames_and_navigates() {
        let mut r = rig();
        let (mut tool, _) = keyed(&mut r);
        let framed = tool.frame().unwrap();
        assert!(framed.t0 < 1.0 && framed.t1 > 10.0);
        assert!(framed.v0 < 0.0 && framed.v1 > 5.0);
        let navigate = Gesture::Navigate {
            center: Vec2::new(400.0, 300.0),
            pan: Vec2::new(50.0, 0.0),
            scale: 2.0,
            rotate: 0.0,
        };
        assert!(tool.on_gesture(&mut ctx(&mut r), &navigate).unwrap());
        let zoomed = tool.frame().unwrap();
        assert!(zoomed.t1 - zoomed.t0 < framed.t1 - framed.t0);
        assert!(command(&mut tool, &mut r, "graph_editor.frame_all"));
        assert_eq!(tool.frame(), Some(framed));
    }

    #[test]
    fn nice_steps_and_labels() {
        assert_eq!(nice_step(100.0, 10.0, 1.0), 10.0);
        assert_eq!(nice_step(7.0, 10.0, 1.0), 1.0);
        assert_eq!(nice_step(3.0, 10.0, 0.0), 0.5);
        assert_eq!(number_text(0.5, 0.5), "0.5");
        assert_eq!(number_text(12.0, 2.0), "12");
        assert_eq!(colour_of("avars:rspin", 0), YELLOW);
        assert_eq!(colour_of("avars:rz", 0), BLUE);
    }

    fn curve_key(time: f64, value: f64) -> Key {
        Key {
            time,
            value,
            pre_value: value,
            next_interp: Interp::Curve,
            ..Key::default()
        }
    }

    #[test]
    fn handles_are_as_long_as_their_tangents_and_only_on_curved_sides() {
        let mut keys = [
            curve_key(0.0, 0.0),
            curve_key(9.0, 3.0),
            curve_key(21.0, 0.0),
        ];
        keys[1].pre_slope = 0.5;
        keys[1].pre_width = 2.0;
        keys[1].post_slope = -1.0;
        // The first key has no segment before it, the last none after.
        assert_eq!(handle_ends(&keys, 0).0, None);
        assert_eq!(handle_ends(&keys, 2).1, None);
        // A handle ends where its tangent does; one with no width of its
        // own shows a third of its segment.
        let (inn, out) = handle_ends(&keys, 1);
        assert_eq!(inn, Some((7.0, 2.0)));
        assert_eq!(out, Some((13.0, -1.0)));
        // A dual key's in handle hangs off the value it arrives with.
        keys[1].dual = true;
        keys[1].pre_value = 1.0;
        assert_eq!(handle_ends(&keys, 1).0, Some((7.0, 0.0)));
        // A held or a linear segment has no handles at its ends.
        keys[0].next_interp = Interp::Linear;
        keys[1].next_interp = Interp::Held;
        assert_eq!(handle_ends(&keys, 1), (None, None));
        assert_eq!(handle_ends(&keys, 7), (None, None));
    }

    #[test]
    fn a_handle_end_gives_its_side_a_slope_and_a_length() {
        let out = tangent_from_handle((10.0, 1.0), (14.0, 3.0), KeySide::Out);
        assert_eq!(out, (0.5, 4.0));
        let inn = tangent_from_handle((10.0, 1.0), (8.0, 2.0), KeySide::In);
        assert_eq!(inn, (-0.5, 2.0));
        // Dragged past its key, a handle keeps the least length there is.
        let (slope, width) = tangent_from_handle((10.0, 1.0), (9.0, 1.0), KeySide::Out);
        assert_eq!((slope, width), (0.0, MIN_TANGENT_TIME));
    }

    #[test]
    fn a_stepped_handle_turns_in_eighths_from_where_it_was() {
        let anchor = Vec2::new(100.0, 100.0);
        let start = Vec2::new(150.0, 100.0);
        // Nearly straight down the screen's diagonal: held to 45 degrees.
        let end = snap_handle(anchor, start, Vec2::new(160.0, 150.0));
        assert!((end.x - anchor.x - (end.y - anchor.y)).abs() < 1e-3);
        assert!((end.x - 155.0).abs() < 1e-3);
        // A small turn stays on the angle it had, at the drag's reach.
        let end = snap_handle(anchor, start, Vec2::new(180.0, 110.0));
        assert!((end.y - 100.0).abs() < 1e-3 && (end.x - 180.0).abs() < 1e-3);
        // Behind the key along that angle there is no length to have.
        let end = snap_handle(anchor, start, Vec2::new(60.0, 101.0));
        assert!(end.distance(Vec2::new(60.0, 100.0)) < 1e-3 || end.distance(anchor) < 1e-3);
    }

    #[test]
    fn a_layer_curve_is_named_as_the_layer_tools_name_its_mover() {
        assert_eq!(
            layer_curve_path(
                "/Shot/Arm/Rig",
                "/Shot/Arm/Rig/AnimLayers/Wave",
                "/Shot/Arm/Rig/Controls/ElbowFK.avars:rz"
            )
            .as_deref(),
            Some("/Shot/Arm/Rig/AnimLayers/Wave/Controls_ElbowFK__rz.inputs:value")
        );
        // A channel that is not under the rig has no curve on its layers.
        assert_eq!(
            layer_curve_path("/Shot/Arm/Rig", "/L", "/Shot/Other/Ctl.avars:rz"),
            None
        );
        assert_eq!(layer_curve_path("/Rig", "/L", "/Rigged/Ctl.avars:rz"), None);
    }

    #[test]
    fn a_field_shows_a_number_as_it_would_be_typed() {
        assert_eq!(number_field(1024.0), "1024");
        assert_eq!(number_field(2.5), "2.5");
        assert_eq!(number_field(-0.00001), "0");
        assert_eq!(number_field(0.12345), "0.1235");
    }

    #[test]
    fn docked_it_shares_the_timelines_frame_axis_and_leaves_the_scene() {
        let mut r = rig();
        let (mut tool, _) = keyed(&mut r);
        assert!(command(&mut tool, &mut r, "graph_editor.dock"));
        let viewport = drawn(&mut tool, &mut r);
        assert!(tool.is_docked());
        assert_eq!(viewport.editor_overlay.dim_scene, 0.0);
        let (pane, plot) = tool.layout(r.view.rect);
        assert_eq!(pane.max, r.view.rect.max);
        assert!(pane.height() <= r.view.rect.height() * 0.5 + 0.01);
        // The scene's first and last frame, the timeline's inset in.
        let frame = tool.frame().unwrap();
        assert_eq!(
            (frame.t0, frame.t1),
            (r.session.range.start, r.session.range.end)
        );
        let first = frame.to_screen(plot, frame.t0, 0.0).x;
        let last = frame.to_screen(plot, frame.t1, 0.0).x;
        assert!((first - (pane.min.x + ovrig_timeline::EDGE)).abs() < 1e-3);
        assert!((last - (pane.max.x - ovrig_timeline::EDGE)).abs() < 1e-3);
        assert!(command(&mut tool, &mut r, "graph_editor.dock"));
        assert!(drawn(&mut tool, &mut r).editor_overlay.dim_scene > 0.0);
    }

    fn typed(tool: &mut GraphEditor, r: &mut Rig, field: &str, text: &str) {
        assert!(command(tool, r, &format!("graph_editor.field.{field}")));
        assert!(tool.wants_text());
        let insert = TextInput::Insert(text.to_string());
        assert!(tool.on_text(&mut ctx(r), &insert).unwrap());
        assert!(tool.on_text(&mut ctx(r), &TextInput::Submit).unwrap());
        // What is refused stays, for the next letters not to be hotkeys.
        assert_eq!(tool.wants_text(), tool.note().is_some());
        tool.on_text(&mut ctx(r), &TextInput::Cancel).unwrap();
        assert!(!tool.wants_text());
    }

    #[test]
    fn typed_fields_set_the_selected_keys_frame_and_value() {
        let mut r = rig();
        let (mut tool, attribute) = keyed(&mut r);
        // With nothing selected there is nothing to type.
        assert!(command(&mut tool, &mut r, "graph_editor.field.value"));
        assert!(!tool.wants_text() && tool.note().is_some());
        tool.select(SelectMode::Replace, &[(attribute, 10.0)]);
        assert_eq!(tool.field_text(Field::Time), "10");
        assert_eq!(tool.field_text(Field::Value), "5");
        assert_eq!(tool.field_text(Field::Pre), "");
        typed(&mut tool, &mut r, "value", "7.25");
        assert_eq!(tool.field_text(Field::Value), "7.25");
        assert_eq!(r.session.history.undo(), Some("Set key value"));
        // Tab goes on to the next field, round to the first, and Shift+Tab
        // back; passing over one sets nothing, and what was typed is taken.
        let depth = r.session.history.undo_depth();
        let at = |tool: &GraphEditor| tool.typing.as_ref().map(|t| t.field);
        assert!(command(&mut tool, &mut r, "graph_editor.field.frame"));
        for (input, field) in [
            (TextInput::Complete, Field::Value),
            (TextInput::Complete, Field::Pre),
            (TextInput::Complete, Field::Time),
            (TextInput::Previous, Field::Pre),
            (TextInput::Previous, Field::Value),
        ] {
            tool.on_text(&mut ctx(&mut r), &input).unwrap();
            assert_eq!(at(&tool), Some(field));
        }
        assert_eq!(r.session.history.undo_depth(), depth);
        tool.on_text(&mut ctx(&mut r), &TextInput::Insert("8".into()))
            .unwrap();
        tool.on_text(&mut ctx(&mut r), &TextInput::Previous)
            .unwrap();
        assert_eq!(at(&tool), Some(Field::Time));
        assert_eq!(tool.field_text(Field::Value), "8");
        assert_eq!(r.session.history.undo_depth(), depth + 1);
        // What is refused stays in its field.
        tool.on_text(&mut ctx(&mut r), &TextInput::Insert("soon".into()))
            .unwrap();
        tool.on_text(&mut ctx(&mut r), &TextInput::Complete)
            .unwrap();
        assert_eq!(at(&tool), Some(Field::Time));
        assert!(tool.note().is_some());
        tool.on_text(&mut ctx(&mut r), &TextInput::Cancel).unwrap();
        r.session.history.redo();
        typed(&mut tool, &mut r, "frame", "6.5");
        assert_eq!(tool.selected(), &[(attribute, 6.5)]);
        assert_eq!(tool.field_text(Field::Time), "6.5");
        // A frame another key holds is refused, and nothing moves.
        typed(&mut tool, &mut r, "frame", "1");
        assert_eq!(tool.selected(), &[(attribute, 6.5)]);
        assert!(tool.note().unwrap().contains("already has a key"));
        // Not a number.
        typed(&mut tool, &mut r, "value", "up");
        assert!(tool.note().unwrap().contains("finite number"));
        assert_eq!(tool.field_text(Field::Value), "8");
        // Time samples arrive at the value they leave with.
        typed(&mut tool, &mut r, "pre", "2");
        assert!(tool.note().is_some());
        assert_eq!(tool.field_text(Field::Pre), "");
    }

    #[test]
    fn an_edit_keeps_a_buffer_curve_and_swap_brings_it_back() {
        let mut r = rig();
        let (mut tool, attribute) = keyed(&mut r);
        assert!(tool.describe().unwrap().contains(" buffers=0 "));
        tool.select(SelectMode::Replace, &[(attribute, 10.0)]);
        typed(&mut tool, &mut r, "value", "9");
        let line = tool.describe().unwrap();
        assert!(line.contains(" buffers=1 ") && line.contains(" value=9 "));
        assert!(command(&mut tool, &mut r, "graph_editor.buffer.show"));
        assert!(tool.describe().unwrap().contains(" buffers_shown=true "));
        // The curve takes the keys it had, and the buffer the edited ones.
        assert!(command(&mut tool, &mut r, "graph_editor.buffer.swap"));
        assert_eq!(r.session.history.undo_depth(), 4);
        let values = |tool: &GraphEditor| -> Vec<f64> {
            tool.curves()[0].keys.iter().map(|k| k.value).collect()
        };
        assert_eq!(values(&tool), [0.0, 5.0]);
        assert!(command(&mut tool, &mut r, "graph_editor.buffer.swap"));
        assert_eq!(values(&tool), [0.0, 9.0]);
        // A snapshot replaces the buffer with the curve as it is.
        assert!(command(&mut tool, &mut r, "graph_editor.buffer.snapshot"));
        assert!(command(&mut tool, &mut r, "graph_editor.buffer.swap"));
        assert_eq!(values(&tool), [0.0, 9.0]);
    }

    #[test]
    fn a_drag_shows_what_it_would_do_and_authors_only_when_let_go() {
        let mut r = rig();
        let (mut tool, attribute) = keyed(&mut r);
        let from = key_screen(&tool, &r, 10.0, 5.0);
        let (ft, fv) = tool
            .frame()
            .unwrap()
            .per_pixel(plot_of(r.view.rect, UNDER_TABS));
        let to = Vec2::new(from.x - (3.0 / ft) as f32, from.y - (1.0 / fv) as f32);
        let begin = Gesture::DragBegin {
            device: PointerDevice::Pen,
            point: point(from),
            modifiers: Modifiers::default(),
            buttons: Buttons {
                primary: true,
                ..Buttons::default()
            },
        };
        assert!(tool.on_gesture(&mut ctx(&mut r), &begin).unwrap());
        let moved = Gesture::Drag {
            device: PointerDevice::Pen,
            point: point(to),
        };
        assert!(tool.on_gesture(&mut ctx(&mut r), &moved).unwrap());
        // The scene still has the key where it was; the preview has moved.
        assert_eq!(r.scene.curve_keys(attribute)[1].time, 10.0);
        assert_eq!(tool.preview.len(), 1);
        assert_eq!(tool.preview[0].keys[1].time, 7.0);
        assert!((tool.preview[0].keys[1].value - 6.0).abs() < 1e-3);
        // The scene poses with the dragged curve too.
        assert_eq!(r.scene.curve_previews.len(), 1);
        assert_eq!(r.scene.curve_previews[0].0, attribute);
        drawn(&mut tool, &mut r);
        assert_eq!(tool.curves()[0].keys[1].time, 10.0);
        // A cancelled drag takes its pose preview away.
        assert!(tool.on_gesture(&mut ctx(&mut r), &Gesture::Cancel).unwrap());
        assert!(r.scene.curve_previews.is_empty() && r.session.outbox.is_empty());
        assert!(tool.on_gesture(&mut ctx(&mut r), &begin).unwrap());
        assert!(tool.on_gesture(&mut ctx(&mut r), &moved).unwrap());
        let end = Gesture::DragEnd {
            device: PointerDevice::Pen,
            point: point(to),
        };
        assert!(tool.on_gesture(&mut ctx(&mut r), &end).unwrap());
        assert!(tool.preview.is_empty());
        // Let go, the move is left for the scene.
        assert_eq!(r.scene.curve_keys(attribute)[1].time, 10.0);
        assert!(r.session.outbox[0].release);
        ovrig_scene::land_here(&mut r.scene, &mut r.session).unwrap();
        drawn(&mut tool, &mut r);
        assert_eq!(r.scene.curve_keys(attribute)[1].time, 7.0);
        assert_eq!(tool.selected(), &[(attribute, 7.0)]);
        // The pose preview went as the move landed.
        assert!(r.scene.curve_previews.is_empty());
    }

    #[test]
    fn a_typed_field_is_taken_by_a_tap_away_and_the_wheel_zooms() {
        let mut r = rig();
        let (mut tool, attribute) = keyed(&mut r);
        let at = key_screen(&tool, &r, 10.0, 5.0);
        let tap = |position| Gesture::Tap {
            device: PointerDevice::Mouse,
            position,
            modifiers: Modifiers::default(),
        };
        assert!(tool.on_gesture(&mut ctx(&mut r), &tap(at)).unwrap());
        // Opened and left alone, a field changes nothing.
        let empty = Vec2::new(400.0, 560.0);
        assert!(command(&mut tool, &mut r, "graph_editor.field.value"));
        let steps = r.session.history.changes();
        assert!(tool.on_gesture(&mut ctx(&mut r), &tap(at)).unwrap());
        assert_eq!(r.session.history.changes(), steps);
        // What was typed into it is taken by a tap away.
        assert!(command(&mut tool, &mut r, "graph_editor.field.value"));
        tool.on_text(&mut ctx(&mut r), &TextInput::Insert("3".into()))
            .unwrap();
        assert!(tool.on_gesture(&mut ctx(&mut r), &tap(empty)).unwrap());
        assert_eq!(r.scene.curve_keys(attribute)[1].value, 3.0);
        // The wheel zooms about the pointer.
        let before = tool
            .frame()
            .unwrap()
            .to_graph(plot_of(r.view.rect, UNDER_TABS), at);
        let wheel = Gesture::Scroll {
            position: at,
            lines: 3.0,
        };
        let wide = tool.frame().unwrap().t1 - tool.frame().unwrap().t0;
        assert!(tool.on_gesture(&mut ctx(&mut r), &wheel).unwrap());
        let frame = tool.frame().unwrap();
        let after = frame.to_graph(plot_of(r.view.rect, UNDER_TABS), at);
        assert!((before.0 - after.0).abs() < 1e-6 && (before.1 - after.1).abs() < 1e-6);
        assert!(frame.t1 - frame.t0 < wide);
    }
}
