//! Gizmos.
//!
//! Move, rotate and scale handles on the selected controls, and marquee
//! selection. The handles sit at the group pivot, oriented to the world,
//! the lead control or its rigExec channel space. A drag previews through
//! [`Scene::set_overrides`], so RigExec evaluates the pose without authoring
//! it, and on release the changed avars are written as one transaction: one
//! undo step. Escape, or the platform cancelling the stroke, drops the
//! preview.
//!
//! The rotate handles are three axis rings, a view ring around them and
//! the ball they enclose. A ring within reach of the pointer wins, then the
//! view ring; a drag from anywhere else inside turns the controls freely,
//! as a ball under the pointer.
//!
//! Step snap is in force while `J` is held, when the menu switches it on
//! and, for a pen, while it is pressed firmly. While `X` is held a move
//! lands the pivot on the world grid instead. A drag that starts off
//! the handles draws a marquee that selects the controls whose origins fall
//! inside it, and in the animate workspace the controls of the touch
//! regions it covers: Shift toggles, Ctrl or the eraser removes.
//!
//! A scale carried through the pivot mirrors the controls, unless the
//! menu's Negative scale is off. The settings ring takes typed step sizes
//! and the grid's, and puts them all back.
//!
//! In the animate workspace an edit keys the current frame; in the rig
//! workspaces it sets the default (rest) value.
//!
//! Replaces: gizmoModel, gizmoUI, gizmoDrag, gizmoFrames, gizmoRotation, gizmoScreen, gizmoSnap, gizmoTargets, gizmoSettings, gizmoPreview, gizmoPerformance, gizmoWidgets, gizmoIcons, gizmoMarquee.

use crate::{pane_field, Tool, ToolContext, ToolInfo};
use ovrig_core::{Command, Holds, SelectMode, Session, Transaction};
use ovrig_input::{Gesture, TextInput};
use ovrig_overlay::{layers, theme, MenuItem, TextField, TextOutcome};
use ovrig_scene::{AvarIds, Scene};
use ovrig_types::draw::DrawList;
use ovrig_types::math::{self, Avars, Vec3};
use ovrig_types::{
    ControlFrame, Error, Matrix4, Modifiers, PathId, PointerDevice, Rect, Result, Rgba, RigRole,
    Status, Vec2, IDENTITY,
};
use ovrig_viewport::{ViewState, Viewport};

/// The tool's catalogue entry.
pub const INFO: ToolInfo = ToolInfo {
    id: "gizmo",
    name: "Gizmos",
    workspaces: &["animate", "rig.rig"],
    surface: "Viewport handles with pen-pressure snapping",
    milestone: 3,
    replaces: "gizmoModel, gizmoUI, gizmoDrag, gizmoFrames, gizmoRotation, gizmoScreen, gizmoSnap, gizmoTargets, gizmoSettings, gizmoPreview, gizmoPerformance, gizmoWidgets, gizmoIcons, gizmoMarquee",
};

/// The tool.
pub fn tool() -> Box<dyn Tool> {
    Box::new(Gizmo::default())
}

/// Which handles show.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    /// None: drags only draw a marquee.
    Select,
    /// Axis arrows, plane squares and a screen-plane box.
    #[default]
    Translate,
    /// Axis rings and a view ring.
    Rotate,
    /// Axis boxes, plane squares and a uniform box.
    Scale,
}

/// What the handles line up with.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Orientation {
    /// World axes.
    #[default]
    World,
    /// The lead control's own axes.
    Object,
    /// The lead control's rigExec channel space.
    Parent,
}

impl Orientation {
    fn next(self) -> Orientation {
        match self {
            Orientation::World => Orientation::Object,
            Orientation::Object => Orientation::Parent,
            Orientation::Parent => Orientation::World,
        }
    }

    fn label(self) -> &'static str {
        match self {
            Orientation::World => "World",
            Orientation::Object => "Object",
            Orientation::Parent => "Parent",
        }
    }
}

/// Where a multi-selection rotates and scales about.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum GroupPivot {
    /// The centre of the selected origins.
    #[default]
    Center,
    /// The lead (last selected) control.
    Lead,
    /// Each control about its own origin.
    Individual,
}

impl GroupPivot {
    fn next(self) -> GroupPivot {
        match self {
            GroupPivot::Center => GroupPivot::Lead,
            GroupPivot::Lead => GroupPivot::Individual,
            GroupPivot::Individual => GroupPivot::Center,
        }
    }

    fn label(self) -> &'static str {
        match self {
            GroupPivot::Center => "Centre",
            GroupPivot::Lead => "Lead",
            GroupPivot::Individual => "Individual",
        }
    }
}

/// The gizmo's settings.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Settings {
    /// Handle orientation.
    pub orientation: Orientation,
    /// Group pivot.
    pub pivot: GroupPivot,
    /// Step snap on for every drag.
    pub snap: bool,
    /// Translate step, world units.
    pub translate_step: f64,
    /// Rotate step, degrees.
    pub angle_step: f64,
    /// Scale step, as a factor.
    pub scale_step: f64,
    /// The world grid's spacing, which a move snaps to while X is held.
    pub grid_size: f64,
    /// Handle length in pixels.
    pub size: f32,
    /// Lets a scale drag carried through the pivot mirror the controls;
    /// off, it stops just above nothing.
    pub negative_scale: bool,
}

impl Default for Settings {
    fn default() -> Settings {
        Settings {
            orientation: Orientation::World,
            pivot: GroupPivot::Center,
            snap: false,
            translate_step: 1.0,
            angle_step: 15.0,
            scale_step: 0.1,
            grid_size: 1.0,
            size: 90.0,
            negative_scale: true,
        }
    }
}

/// The settings a number is typed for in the menu: the command, what it is
/// called and its unit.
const NUMBERS: [(&str, &str, &str); 4] = [
    ("translate_step", "Move step", ""),
    ("angle_step", "Rotate step", " deg"),
    ("scale_step", "Scale step", ""),
    ("grid_size", "Grid size", ""),
];
/// The least and most a step or the grid can be, as in the usdview plugin.
const NUMBER_RANGE: (f64, f64) = (1e-4, 1e5);

impl Settings {
    /// The number a command of [`NUMBERS`] sets.
    fn number(&mut self, name: &str) -> Option<&mut f64> {
        Some(match name {
            "translate_step" => &mut self.translate_step,
            "angle_step" => &mut self.angle_step,
            "scale_step" => &mut self.scale_step,
            "grid_size" => &mut self.grid_size,
            _ => return None,
        })
    }
}

/// A number as the menu and its field show it: to four places, no zeros
/// after them.
fn plain(value: f64) -> String {
    let text = format!("{value:.4}");
    text.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// The least a scale drag multiplies by while negative scale is prevented.
const MIN_SCALE_FACTOR: f64 = 1e-3;
/// Pen pressure at or above which a pen drag snaps.
pub const SNAP_PRESSURE: f32 = 0.9;
/// Pick tolerance for lines and rings, pixels.
const TOLERANCE: f32 = 8.0;
/// Half-size of the centre box, pixels.
const CENTRE_BOX: f32 = 10.0;
/// The view ring's radius relative to the handle length.
const VIEW_RING: f32 = 1.2;
/// The free-rotation ball inside the rings, at rest and under the pointer.
const BALL: Rgba = Rgba::new(0.6, 0.6, 0.6, 0.12);
const BALL_ACTIVE: Rgba = Rgba::new(0.6, 0.6, 0.6, 0.3);
/// Points on a drawn ring.
const RING_POINTS: usize = 48;

/// A handle under the pointer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Handle {
    /// Move or scale along an axis, or rotate about it.
    Axis(usize),
    /// Move in the plane normal to an axis, or scale along the plane's two
    /// axes.
    Plane(usize),
    /// Move in the screen plane, or scale uniformly.
    Centre,
    /// Rotate about the view direction.
    ViewRing,
    /// Rotate freely, as a ball under the pointer: the inside of the
    /// rotation rings.
    Free,
}

/// The handles' placement this frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GizmoFrame {
    /// Where the handles sit.
    pub pivot: Vec3,
    /// Unit world axes.
    pub axes: [Vec3; 3],
    /// Handle length in world units.
    pub length: f64,
}

#[derive(Clone, Debug)]
struct Target {
    ids: AvarIds,
    frame: ControlFrame,
    avars: Avars,
    // The avars at the playhead, which an edit at another frame holds.
    held: Avars,
}

#[derive(Clone, Debug)]
enum Motion {
    /// Along an axis: the closest-point parameter at the start.
    Axis { axis: Vec3, start: f64 },
    /// In a plane: the start hit.
    Plane { normal: Vec3, start: Vec3 },
    /// About an axis: the accumulated angle and the last raw angle.
    Ring {
        axis: Vec3,
        angle: f64,
        last: f64,
        screen: bool,
    },
    /// By how far along `along` (a screen direction, from the pivot) the
    /// pointer is over how far it was at the press; for all three axes, by how
    /// far right of the press it is in handle lengths, since the centre
    /// has no direction and no distance to divide by.
    Scale {
        axes: [bool; 3],
        press: Vec2,
        along: Vec2,
        size: f32,
    },
    /// Turned as a ball: where the pointer last was, and the world
    /// rotation since the press.
    Trackball { last: Vec2, rotation: Matrix4 },
}

#[derive(Clone, Debug)]
struct Drag {
    handle: Handle,
    mode: Mode,
    motion: Motion,
    gizmo: GizmoFrame,
    targets: Vec<Target>,
    pen: bool,
    readout: String,
    // The picked knot's frame, when the edit keys there and not at the
    // playhead.
    knot: Option<f64>,
}

/// The controls as they are at a picked knot's frame, read once and kept
/// until something they depend on moves.
#[derive(Clone, Debug)]
struct Knot {
    frame: f64,
    time: f64,
    items: Vec<PathId>,
    changes: u64,
    frames: Vec<(PathId, ControlFrame)>,
}

/// The frame of the picked motion trail knot, when edits go there: in the
/// animate workspace, with the playhead on another frame.
pub fn knot_frame(session: &Session) -> Option<f64> {
    if session.workspace.starts_with("rig") {
        return None;
    }
    session
        .edit_frame
        .filter(|frame| (frame - session.time()).abs() > 1e-6)
}

/// What keys the playhead's values on the channels an edit at another
/// frame changes, so the pose being looked at stays as it is. They go
/// before the edit's own keys, in the same undo step.
pub fn hold_keys(changed: &[(PathId, f64)], now: f64) -> Vec<Command> {
    changed
        .iter()
        .map(|(attribute, value)| Command::SetValues {
            attribute: *attribute,
            time: now,
            values: vec![*value],
        })
        .collect()
}

#[derive(Clone, Copy, Debug)]
struct Marquee {
    start: Vec2,
    end: Vec2,
    mode: SelectMode,
}

/// The gizmo tool's state.
#[derive(Debug, Default)]
pub struct Gizmo {
    /// Which handles show.
    pub mode: Mode,
    /// Settings.
    pub settings: Settings,
    hover: Option<Handle>,
    drag: Option<Drag>,
    marquee: Option<Marquee>,
    knot: Option<Knot>,
    // Where the handles were last drawn: their centre and the rings'
    // radius, in pixels of the viewport.
    drawn: Option<(Vec2, f32)>,
    // The setting a number is being typed for, and its field.
    typing: Option<(&'static str, TextField)>,
    // Rest values on their way to the scene, and how many steps there were
    // to undo before them.
    rested: Option<(Vec<(PathId, f64)>, usize)>,
}

fn handle_word(handle: Option<Handle>) -> String {
    match handle {
        None => "none".into(),
        Some(Handle::Axis(i)) => format!("axis{i}"),
        Some(Handle::Plane(i)) => format!("plane{i}"),
        Some(Handle::Centre) => "centre".into(),
        Some(Handle::ViewRing) => "view".into(),
        Some(Handle::Free) => "free".into(),
    }
}

fn select_mode(device: PointerDevice, modifiers: Modifiers) -> SelectMode {
    if device == PointerDevice::Eraser || modifiers.ctrl {
        SelectMode::Remove
    } else if modifiers.shift {
        SelectMode::Toggle
    } else {
        SelectMode::Replace
    }
}

/// The selected controls that have a frame, lead last.
fn selected_frames(scene: &dyn Scene, session: &Session) -> Vec<(PathId, ControlFrame)> {
    session
        .selection
        .items()
        .iter()
        .filter_map(|id| scene.control_frame(*id).ok().map(|f| (*id, f)))
        .collect()
}

fn frames_only(frames: Vec<(PathId, ControlFrame)>) -> Vec<ControlFrame> {
    frames.into_iter().map(|(_, f)| f).collect()
}

/// Places the handles for `frames` (lead last).
pub fn gizmo_frame(
    frames: &[ControlFrame],
    settings: &Settings,
    view: &ViewState,
) -> Option<GizmoFrame> {
    let lead = frames.last()?;
    let pivot = match settings.pivot {
        GroupPivot::Center => {
            let sum = frames.iter().fold([0.0; 3], |acc, f| {
                math::add(acc, math::translation(&f.world))
            });
            math::scaled(sum, 1.0 / frames.len() as f64)
        }
        GroupPivot::Lead | GroupPivot::Individual => math::translation(&lead.world),
    };
    let basis = match settings.orientation {
        Orientation::World => IDENTITY,
        Orientation::Object => math::rotation_only(&lead.world),
        Orientation::Parent => math::rotation_only(&lead.channel_space),
    };
    Some(GizmoFrame {
        pivot,
        axes: [
            math::axis(&basis, 0),
            math::axis(&basis, 1),
            math::axis(&basis, 2),
        ],
        length: settings.size as f64 * view.units_per_pixel(pivot),
    })
}

fn distance_to_segment(p: Vec2, a: Vec2, b: Vec2) -> f32 {
    let ab = b - a;
    let len2 = ab.x * ab.x + ab.y * ab.y;
    if len2 < 1e-6 {
        return p.distance(a);
    }
    let t = (((p.x - a.x) * ab.x + (p.y - a.y) * ab.y) / len2).clamp(0.0, 1.0);
    p.distance(Vec2::new(a.x + ab.x * t, a.y + ab.y * t))
}

fn inside_polygon(p: Vec2, poly: &[Vec2]) -> bool {
    let mut inside = false;
    let mut j = poly.len() - 1;
    for i in 0..poly.len() {
        let (a, b) = (poly[i], poly[j]);
        if (a.y > p.y) != (b.y > p.y) && p.x < (b.x - a.x) * (p.y - a.y) / (b.y - a.y) + a.x {
            inside = !inside;
        }
        j = i;
    }
    inside
}

/// Two unit vectors spanning the plane normal to `n`, with `u x w = n`.
fn plane_basis(n: Vec3) -> (Vec3, Vec3) {
    let helper = if n[0].abs() < 0.9 {
        [1.0, 0.0, 0.0]
    } else {
        [0.0, 1.0, 0.0]
    };
    let u = math::normalize(math::cross(helper, n));
    let w = math::cross(n, u);
    (u, w)
}

fn ring_points(view: &ViewState, g: &GizmoFrame, axis: usize) -> Vec<Vec2> {
    let (u, w) = plane_basis(g.axes[axis]);
    (0..=RING_POINTS)
        .filter_map(|i| {
            let a = i as f64 / RING_POINTS as f64 * std::f64::consts::TAU;
            let p = math::add(
                g.pivot,
                math::add(
                    math::scaled(u, a.cos() * g.length),
                    math::scaled(w, a.sin() * g.length),
                ),
            );
            view.project(p)
        })
        .collect()
}

fn plane_quad(view: &ViewState, g: &GizmoFrame, normal: usize) -> Option<Vec<Vec2>> {
    let (j, k) = ((normal + 1) % 3, (normal + 2) % 3);
    let corner = |a: f64, b: f64| {
        view.project(math::add(
            g.pivot,
            math::add(
                math::scaled(g.axes[j], a * g.length),
                math::scaled(g.axes[k], b * g.length),
            ),
        ))
    };
    Some(vec![
        corner(0.25, 0.25)?,
        corner(0.5, 0.25)?,
        corner(0.5, 0.5)?,
        corner(0.25, 0.5)?,
    ])
}

pub(crate) fn toward_eye(view: &ViewState, p: Vec3) -> Vec3 {
    math::normalize(math::sub(view.eye(), p))
}

/// The handle under `p`, if any.
pub fn handle_at(mode: Mode, g: &GizmoFrame, view: &ViewState, p: Vec2) -> Option<Handle> {
    if mode == Mode::Select {
        return None;
    }
    let centre = view.project(g.pivot)?;
    let end = |i: usize| view.project(math::add(g.pivot, math::scaled(g.axes[i], g.length)));
    let size = g.length / view.units_per_pixel(g.pivot);
    match mode {
        Mode::Select => None,
        Mode::Translate | Mode::Scale => {
            if (p.x - centre.x).abs() <= CENTRE_BOX && (p.y - centre.y).abs() <= CENTRE_BOX {
                return Some(Handle::Centre);
            }
            let mut best: Option<(f32, Handle)> = None;
            for i in 0..3 {
                let Some(e) = end(i) else { continue };
                // An axis pointing at the camera is too short to drag.
                if (e.distance(centre) as f64) < 0.15 * size {
                    continue;
                }
                let d = distance_to_segment(p, centre, e);
                if d <= TOLERANCE && !matches!(best, Some((b, _)) if b <= d) {
                    best = Some((d, Handle::Axis(i)));
                }
            }
            if best.is_some() {
                return best.map(|(_, h)| h);
            }
            let eye = toward_eye(view, g.pivot);
            for i in 0..3 {
                if math::dot(g.axes[i], eye).abs() < 0.2 {
                    continue; // edge-on
                }
                if let Some(quad) = plane_quad(view, g, i) {
                    if inside_polygon(p, &quad) {
                        return Some(Handle::Plane(i));
                    }
                }
            }
            None
        }
        Mode::Rotate => {
            let mut best: Option<(f32, Handle)> = None;
            for i in 0..3 {
                let ring = ring_points(view, g, i);
                let d = ring
                    .windows(2)
                    .map(|s| distance_to_segment(p, s[0], s[1]))
                    .fold(f32::MAX, f32::min);
                if d <= TOLERANCE && !matches!(best, Some((b, _)) if b <= d) {
                    best = Some((d, Handle::Axis(i)));
                }
            }
            let d = (p.distance(centre) - VIEW_RING * size as f32).abs();
            if d <= TOLERANCE && !matches!(best, Some((b, _)) if b <= d) {
                best = Some((d, Handle::ViewRing));
            }
            // A ring within reach wins; the rest of the inside is the ball.
            if best.is_none() && p.distance(centre) <= size as f32 {
                return Some(Handle::Free);
            }
            best.map(|(_, h)| h)
        }
    }
}

/// The unit axis and the angle in degrees, 0 to 180, of a rotation matrix.
/// A rotation of nothing has no axis of its own and gives x.
pub fn axis_angle(rotation: &Matrix4) -> (Vec3, f64) {
    let m = |r: usize, c: usize| rotation[r * 4 + c];
    let cos = ((m(0, 0) + m(1, 1) + m(2, 2) - 1.0) * 0.5).clamp(-1.0, 1.0);
    let angle = cos.acos().to_degrees();
    // Rows are the turned axes, so the off-diagonal differences read
    // transposed from the column-vector form.
    let axis = [m(1, 2) - m(2, 1), m(2, 0) - m(0, 2), m(0, 1) - m(1, 0)];
    if math::length(axis) > 1e-9 {
        return (math::normalize(axis), angle);
    }
    if angle < 90.0 {
        return ([1.0, 0.0, 0.0], 0.0);
    }
    // Half a turn: the axis is the column of R + I with the most in it.
    let i = (0..3)
        .max_by(|a, b| m(*a, *a).total_cmp(&m(*b, *b)))
        .unwrap_or(0);
    let column = [
        m(0, i) + f64::from(u8::from(i == 0)),
        m(1, i) + f64::from(u8::from(i == 1)),
        m(2, i) + f64::from(u8::from(i == 2)),
    ];
    (math::normalize(column), angle)
}

/// Where a ray meets a plane.
pub(crate) fn ray_plane(ray: (Vec3, Vec3), point: Vec3, normal: Vec3) -> Option<Vec3> {
    let denom = math::dot(ray.1, normal);
    if denom.abs() < 1e-6 {
        return None;
    }
    let t = math::dot(math::sub(point, ray.0), normal) / denom;
    (t > 0.0).then(|| math::add(ray.0, math::scaled(ray.1, t)))
}

/// The parameter along `point + s * axis` closest to a ray.
pub(crate) fn closest_on_axis(ray: (Vec3, Vec3), point: Vec3, axis: Vec3) -> Option<f64> {
    let w = math::sub(point, ray.0);
    let b = math::dot(axis, ray.1);
    let denom = 1.0 - b * b;
    if denom.abs() < 1e-6 {
        return None;
    }
    Some((b * math::dot(ray.1, w) - math::dot(axis, w)) / denom)
}

/// Screen angle of `p` about `centre`, degrees, counter-clockwise as seen.
fn screen_angle(p: Vec2, centre: Vec2) -> f64 {
    (-(p.y - centre.y) as f64)
        .atan2((p.x - centre.x) as f64)
        .to_degrees()
}

fn ring_angle(ray: (Vec3, Vec3), pivot: Vec3, axis: Vec3) -> Option<f64> {
    let hit = ray_plane(ray, pivot, axis)?;
    let (u, w) = plane_basis(axis);
    let v = math::sub(hit, pivot);
    Some(math::dot(v, w).atan2(math::dot(v, u)).to_degrees())
}

fn wrap(mut degrees: f64) -> f64 {
    while degrees > 180.0 {
        degrees -= 360.0;
    }
    while degrees <= -180.0 {
        degrees += 360.0;
    }
    degrees
}

/// The world axis `direction` lies along, either way round.
fn world_axis(direction: Vec3) -> Option<usize> {
    let unit = math::normalize(direction);
    (0..3).find(|&i| (unit[i].abs() - 1.0).abs() <= 1e-6)
}

/// A point moved along `axis` from `pivot` put on the world grid: its
/// coordinate along a world axis lands on a grid line; an axis that is not
/// the world's has none, so the travel from the pivot is stepped instead.
/// Returns the travel.
fn grid_along(pivot: Vec3, axis: Vec3, travel: f64, grid: f64) -> f64 {
    if world_axis(axis).is_none() {
        return snap(travel, grid);
    }
    let along = math::dot(math::add(pivot, math::scaled(axis, travel)), axis);
    travel + snap(along, grid) - along
}

/// A point moved by `delta` from `pivot` in the plane across `normal` put on
/// the world grid: facing a world axis, its other two coordinates land on
/// grid lines; else its travel along two directions in the plane is
/// stepped. Returns the move.
fn grid_in_plane(pivot: Vec3, normal: Vec3, delta: Vec3, grid: f64) -> Vec3 {
    if let Some(facing) = world_axis(normal) {
        let mut at = math::add(pivot, delta);
        for (i, c) in at.iter_mut().enumerate() {
            if i != facing {
                *c = snap(*c, grid);
            }
        }
        return math::sub(at, pivot);
    }
    let n = math::normalize(normal);
    // The world axis least along the normal, X before Y before Z.
    let mut pick = 0;
    for i in 1..3 {
        if n[i].abs() < n[pick].abs() - 1e-12 {
            pick = i;
        }
    }
    let mut e = [0.0; 3];
    e[pick] = 1.0;
    let u = math::normalize(math::sub(e, math::scaled(n, math::dot(e, n))));
    let v = math::normalize(math::cross(n, u));
    math::add(
        math::scaled(u, snap(math::dot(delta, u), grid)),
        math::scaled(v, snap(math::dot(delta, v), grid)),
    )
}

fn snap(value: f64, step: f64) -> f64 {
    if step > 0.0 {
        (value / step).round() * step
    } else {
        value
    }
}

/// The avars that move a control's origin by a world delta.
pub fn translated(frame: &ControlFrame, avars: &Avars, delta: Vec3) -> Avars {
    let inverse = math::inverse(&frame.channel_space).unwrap_or(IDENTITY);
    let local = math::transform_vector(&inverse, delta);
    let mut out = *avars;
    out.translate = math::add(avars.translate, local);
    out
}

/// The avars that turn a control by a world rotation about a pivot.
pub fn rotated(frame: &ControlFrame, avars: &Avars, pivot: Vec3, rotation: &Matrix4) -> Avars {
    let about = math::mul(
        &math::mul(&math::translate(math::scaled(pivot, -1.0)), rotation),
        &math::translate(pivot),
    );
    let world = math::mul(&frame.world, &about);
    let inverse = math::inverse(&frame.channel_space).unwrap_or(IDENTITY);
    let local = math::mul(&world, &inverse);
    // local = S * R * T: take S off the rows to leave the rotation.
    let mut linear = local;
    for (i, s) in avars
        .scale
        .map(math::normalize_avar_scale)
        .iter()
        .enumerate()
    {
        for c in 0..3 {
            linear[i * 4 + c] /= s;
        }
    }
    let mut out = *avars;
    out.set_rotation(&math::rotation_only(&linear));
    out.translate = math::translation(&local);
    out
}

/// The avars after scaling by `factor` on the avar axes that are set.
pub fn scaled(avars: &Avars, axes: [bool; 3], factor: f64, negative: bool) -> Avars {
    let mut out = *avars;
    for (scale, on) in out.scale.iter_mut().zip(axes) {
        if on {
            let s = *scale * factor;
            // No scale of nothing, which has no way back.
            *scale = if negative {
                math::normalize_avar_scale(s)
            } else {
                s.max(MIN_SCALE_FACTOR)
            };
        }
    }
    out
}

/// A backend without interactive overrides still commits on release; the
/// preview just does not show until then.
fn tolerate_unavailable(result: Result<()>) -> Result<()> {
    match result {
        Err(e) if e.status == Status::Unavailable => Ok(()),
        other => other,
    }
}

const AXIS_COLOURS: [Rgba; 3] = [
    Rgba::new(0.92, 0.28, 0.28, 0.95),
    Rgba::new(0.4, 0.85, 0.3, 0.95),
    Rgba::new(0.3, 0.52, 0.98, 0.95),
];

fn marquee_rect(m: &Marquee) -> Rect {
    Rect {
        min: Vec2::new(m.start.x.min(m.end.x), m.start.y.min(m.end.y)),
        max: Vec2::new(m.start.x.max(m.end.x), m.start.y.max(m.end.y)),
    }
}

impl Gizmo {
    /// The selected controls' frames: at the playhead, or at the picked
    /// knot's frame. Reading another frame evaluates the rig there, so it
    /// is kept between edits; a drag reads it every time, to follow.
    fn frames(&mut self, scene: &mut dyn Scene, session: &Session) -> Vec<(PathId, ControlFrame)> {
        let Some(frame) = knot_frame(session) else {
            self.knot = None;
            return selected_frames(scene, session);
        };
        let time = session.time();
        let settled = !scene.overriding();
        if let Some(knot) = self.knot.as_ref().filter(|k| {
            settled
                && k.frame == frame
                && k.time == time
                && k.items == session.selection.items()
                && k.changes == session.history.changes()
        }) {
            return knot.frames.clone();
        }
        if scene.set_time(frame).is_err() {
            return Vec::new();
        }
        let frames = selected_frames(scene, session);
        let _ = scene.set_time(time);
        self.knot = (settled && !frames.is_empty()).then(|| Knot {
            frame,
            time,
            items: session.selection.items().to_vec(),
            changes: session.history.changes(),
            frames: frames.clone(),
        });
        frames
    }

    fn placement(
        &mut self,
        scene: &mut dyn Scene,
        session: &Session,
        view: &ViewState,
    ) -> Option<GizmoFrame> {
        let frames = frames_only(self.frames(scene, session));
        gizmo_frame(&frames, &self.settings, view)
    }

    fn begin(
        &mut self,
        ctx: &mut ToolContext<'_>,
        handle: Handle,
        g: GizmoFrame,
        position: Vec2,
        modifiers: Modifiers,
        pen: bool,
    ) -> Result<()> {
        let view = ctx.view;
        let ray = view.ray(position);
        let centre = view.project(g.pivot).unwrap_or(position);
        let motion = match (self.mode, handle) {
            (Mode::Translate, Handle::Axis(i)) if !modifiers.ctrl => {
                let axis = g.axes[i];
                Motion::Axis {
                    axis,
                    start: closest_on_axis(ray, g.pivot, axis).unwrap_or(0.0),
                }
            }
            (Mode::Translate, Handle::Axis(i)) | (Mode::Translate, Handle::Plane(i)) => {
                let normal = g.axes[i];
                Motion::Plane {
                    normal,
                    start: ray_plane(ray, g.pivot, normal).unwrap_or(g.pivot),
                }
            }
            (Mode::Translate, _) => {
                let normal = toward_eye(view, g.pivot);
                Motion::Plane {
                    normal,
                    start: ray_plane(ray, g.pivot, normal).unwrap_or(g.pivot),
                }
            }
            (Mode::Rotate, Handle::Axis(i)) => {
                let axis = g.axes[i];
                // Edge-on rings turn with the screen angle instead.
                let screen = math::dot(axis, toward_eye(view, g.pivot)).abs() < 0.1;
                let last = if screen {
                    screen_angle(position, centre)
                } else {
                    ring_angle(ray, g.pivot, axis).unwrap_or(0.0)
                };
                Motion::Ring {
                    axis,
                    angle: 0.0,
                    last,
                    screen,
                }
            }
            (Mode::Rotate, Handle::Free) => Motion::Trackball {
                last: position,
                rotation: IDENTITY,
            },
            (Mode::Rotate, _) => Motion::Ring {
                axis: toward_eye(view, g.pivot),
                angle: 0.0,
                last: screen_angle(position, centre),
                screen: true,
            },
            (_, handle) => {
                let axes = match handle {
                    Handle::Axis(axis) => [0, 1, 2].map(|i| i == axis),
                    Handle::Plane(normal) => [0, 1, 2].map(|i| i != normal),
                    _ => [true; 3],
                };
                // The pressed box is on its axis, so the way to it from the
                // pivot is the axis's own on screen; a plane's square goes
                // out from the pivot between its two.
                let away = position.distance(centre);
                let along = if away > 1.0 {
                    Vec2::new(
                        (position.x - centre.x) / away,
                        (position.y - centre.y) / away,
                    )
                } else {
                    Vec2::new(1.0, 0.0)
                };
                Motion::Scale {
                    axes,
                    press: position,
                    along,
                    size: (g.length / view.units_per_pixel(g.pivot)).max(20.0) as f32,
                }
            }
        };
        let knot = knot_frame(ctx.session);
        let mut targets = Vec::new();
        // Proxy avars are written at their sources: a control whose
        // channels share one would write it twice in a drag, so it gets no
        // gizmo; of several controls sharing one, the first selected moves.
        let mut claimed = std::collections::HashSet::new();
        let mut shared = false;
        for (id, frame) in self.frames(ctx.scene, ctx.session) {
            let ids = AvarIds::of(ctx.scene, id)?;
            let sources: Vec<PathId> = ids
                .translate
                .iter()
                .chain(&ids.rotate)
                .chain(&ids.scale)
                .map(|&avar| ctx.scene.avar_source(avar))
                .collect();
            let mut own = std::collections::HashSet::new();
            if !sources.iter().all(|s| own.insert(*s)) {
                shared = true;
                continue;
            }
            if sources.iter().any(|s| claimed.contains(s)) {
                continue;
            }
            claimed.extend(sources);
            let held = match knot {
                Some(_) => ctx.scene.control_frame(id)?.avars,
                None => frame.avars,
            };
            targets.push(Target {
                ids,
                avars: frame.avars,
                frame,
                held,
            });
        }
        if targets.is_empty() && shared {
            return Err(Error::new(
                Status::InvalidArgument,
                "two channels of this control share one source avar: edit it in the avar editor",
            ));
        }
        self.drag = Some(Drag {
            handle,
            mode: self.mode,
            motion,
            gizmo: g,
            targets,
            pen,
            readout: String::new(),
            knot,
        });
        Ok(())
    }

    /// The avars every target would get for the pointer at `position`.
    fn solve(
        &mut self,
        view: &ViewState,
        position: Vec2,
        pressure: f32,
        holds: Holds,
    ) -> Vec<Avars> {
        let settings = self.settings;
        let Some(drag) = self.drag.as_mut() else {
            return Vec::new();
        };
        let snapping = settings.snap || holds.step || (drag.pen && pressure >= SNAP_PRESSURE);
        // The grid is for moves, and comes before the steps.
        let grid = holds.grid && settings.grid_size > 0.0;
        let g = drag.gizmo;
        let ray = view.ray(position);
        let centre = view.project(g.pivot).unwrap_or(position);
        let individual = settings.pivot == GroupPivot::Individual;
        match &mut drag.motion {
            Motion::Axis { axis, start } => {
                let s = closest_on_axis(ray, g.pivot, *axis).unwrap_or(*start) - *start;
                let s = if grid {
                    grid_along(g.pivot, *axis, s, settings.grid_size)
                } else if snapping {
                    snap(s, settings.translate_step)
                } else {
                    s
                };
                drag.readout = format!("{s:+.3}");
                let delta = math::scaled(*axis, s);
                drag.targets
                    .iter()
                    .map(|t| translated(&t.frame, &t.avars, delta))
                    .collect()
            }
            Motion::Plane { normal, start } => {
                let hit = ray_plane(ray, g.pivot, *normal).unwrap_or(*start);
                let mut delta = math::sub(hit, *start);
                if grid {
                    delta = grid_in_plane(g.pivot, *normal, delta, settings.grid_size);
                } else if snapping {
                    let mut snapped = [0.0; 3];
                    for a in g.axes {
                        let c = snap(math::dot(delta, a), settings.translate_step);
                        snapped = math::add(snapped, math::scaled(a, c));
                    }
                    delta = snapped;
                }
                drag.readout = format!("{:+.3} {:+.3} {:+.3}", delta[0], delta[1], delta[2]);
                drag.targets
                    .iter()
                    .map(|t| translated(&t.frame, &t.avars, delta))
                    .collect()
            }
            Motion::Ring {
                axis,
                angle,
                last,
                screen,
            } => {
                let raw = if *screen {
                    let a = screen_angle(position, centre);
                    // An edge-on ring turns as if it faced the camera on its
                    // visible side; the view ring faces it already.
                    let side = math::dot(*axis, toward_eye(view, g.pivot));
                    if side < 0.0 && drag.handle != Handle::ViewRing {
                        -a
                    } else {
                        a
                    }
                } else {
                    ring_angle(ray, g.pivot, *axis).unwrap_or(*last)
                };
                // Accumulated, so a drag can wind past half a turn.
                *angle += wrap(raw - *last);
                *last = raw;
                let turned = if snapping {
                    snap(*angle, settings.angle_step)
                } else {
                    *angle
                };
                drag.readout = format!("{turned:+.1} deg");
                let rotation = math::axis_rotation(*axis, turned);
                drag.targets
                    .iter()
                    .map(|t| {
                        let pivot = if individual {
                            math::translation(&t.frame.world)
                        } else {
                            g.pivot
                        };
                        rotated(&t.frame, &t.avars, pivot, &rotation)
                    })
                    .collect()
            }
            Motion::Trackball { last, rotation } => {
                // The pointer's move, in the plane through the pivot that
                // faces the camera, turns the ball about the axis across
                // it: half a turn for a drag as long as the ball is wide.
                let eye = toward_eye(view, g.pivot);
                let on_plane = |p: Vec2| ray_plane(view.ray(p), g.pivot, eye);
                let travel = f64::from(position.distance(*last));
                if let (true, Some(from), Some(to)) =
                    (travel > 0.0, on_plane(*last), on_plane(position))
                {
                    let motion = math::sub(to, from);
                    let axis = math::cross(motion, math::scaled(eye, -1.0));
                    let radius = g.length / view.units_per_pixel(g.pivot);
                    if math::length(axis) > 1e-12 && radius > 0.0 {
                        let degrees = travel / (2.0 * radius) * 180.0;
                        let step = math::axis_rotation(math::normalize(axis), degrees);
                        *rotation = math::mul(rotation, &step);
                    }
                }
                *last = position;
                let (axis, angle) = axis_angle(rotation);
                let turned = if snapping {
                    snap(angle, settings.angle_step)
                } else {
                    angle
                };
                drag.readout = format!("{turned:.1} deg");
                let rotation = if snapping {
                    math::axis_rotation(axis, turned)
                } else {
                    *rotation
                };
                drag.targets
                    .iter()
                    .map(|t| {
                        let pivot = if individual {
                            math::translation(&t.frame.world)
                        } else {
                            g.pivot
                        };
                        rotated(&t.frame, &t.avars, pivot, &rotation)
                    })
                    .collect()
            }
            Motion::Scale {
                axes,
                press,
                along,
                size,
            } => {
                let axes = *axes;
                let mut factor = f64::from(if axes == [true; 3] {
                    1.0 + (position.x - press.x) / *size
                } else {
                    let out = |p: Vec2| (p.x - centre.x) * along.x + (p.y - centre.y) * along.y;
                    out(position) / out(*press).max(4.0)
                });
                if snapping {
                    factor = snap(factor, settings.scale_step);
                }
                if !settings.negative_scale {
                    // Carried through the pivot it stays as small as it got.
                    factor = factor.max(if snapping {
                        settings.scale_step
                    } else {
                        MIN_SCALE_FACTOR
                    });
                }
                drag.readout = format!("x{factor:.3}");
                drag.targets
                    .iter()
                    .map(|t| {
                        let mut avars = scaled(&t.avars, axes, factor, settings.negative_scale);
                        if !individual {
                            // Spread the group about the pivot as well.
                            let offset = math::sub(math::translation(&t.frame.world), g.pivot);
                            let mut push = [0.0; 3];
                            for i in (0..3).filter(|&i| axes[i]) {
                                let out = math::dot(offset, g.axes[i]) * (factor - 1.0);
                                push = math::add(push, math::scaled(g.axes[i], out));
                            }
                            avars = translated(&t.frame, &avars, push);
                        }
                        avars
                    })
                    .collect()
            }
        }
    }

    fn preview(&mut self, ctx: &mut ToolContext<'_>, position: Vec2, pressure: f32) -> Result<()> {
        let solved = self.solve(ctx.view, position, pressure, ctx.session.holds);
        let Some(drag) = self.drag.as_ref() else {
            return Ok(());
        };
        let values: Vec<(PathId, Vec<f64>)> = drag
            .targets
            .iter()
            .zip(&solved)
            .flat_map(|(t, a)| t.ids.values(a))
            .map(|(id, v)| (id, vec![v]))
            .collect();
        // At a picked knot the edit is a key there, seen from the playhead.
        tolerate_unavailable(match drag.knot {
            Some(frame) => ctx.scene.set_overrides_keyed(&values, frame),
            None => ctx.scene.set_overrides(&values),
        })
    }

    fn commit(&mut self, ctx: &mut ToolContext<'_>, position: Vec2, pressure: f32) -> Result<()> {
        let solved = self.solve(ctx.view, position, pressure, ctx.session.holds);
        let Some(drag) = self.drag.take() else {
            return Ok(());
        };
        // The rig workspaces author rest values; the animate workspace keys.
        let resting = ctx.session.workspace.starts_with("rig");
        let time = if resting {
            f64::NAN
        } else {
            drag.knot.unwrap_or(ctx.session.time())
        };
        let mut commands = Vec::new();
        let mut held = Vec::new();
        let mut rested = Vec::new();
        for (target, avars) in drag.targets.iter().zip(&solved) {
            let before = target.ids.values(&target.avars);
            let at_playhead = target.ids.values(&target.held);
            for (((id, old), (_, new)), (_, hold)) in
                before.iter().zip(target.ids.values(avars)).zip(at_playhead)
            {
                // A turn leaves the place it turns about with the solve's
                // rounding on it, which is no move to key.
                if (new - old).abs() > 1e-6 * old.abs().max(1.0) {
                    held.push((*id, hold));
                    rested.push((*id, new));
                    commands.push(Command::SetValues {
                        attribute: *id,
                        time,
                        values: vec![new],
                    });
                }
            }
        }
        if drag.knot.is_some() {
            let mut keys = hold_keys(&held, ctx.session.time());
            keys.append(&mut commands);
            commands = keys;
        }
        if commands.is_empty() {
            return tolerate_unavailable(ctx.scene.set_overrides(&[]));
        }
        let verb = match drag.mode {
            Mode::Rotate => "Rotate",
            Mode::Scale => "Scale",
            _ => "Move",
        };
        let subject = match drag.targets.len() {
            1 => {
                let lead = ctx.session.selection.lead().unwrap_or(PathId::INVALID);
                let path = ctx.scene.path_text(lead).unwrap_or_default();
                path.rsplit('/').next().unwrap_or("control").to_string()
            }
            n => format!("{n} controls"),
        };
        // The preview stays up until the stage holds what it shows: the
        // commit drops the overrides as it lands, away from this thread.
        let label = format!("{verb} {subject}");
        self.rested = resting.then(|| (rested, ctx.session.history.undo_depth()));
        ctx.session.commit(Transaction { label, commands }, true);
        Ok(())
    }

    /// Once rest values set here have landed: says so where a channel's
    /// animation goes on holding the control, which else jumps back from
    /// where it was let go with nothing to tell why.
    fn say_still_animated(&mut self, scene: &dyn Scene, session: &mut Session) {
        if !session.outbox.is_empty() {
            return;
        }
        let Some((rested, depth)) = self.rested.take() else {
            return;
        };
        if session.history.undo_depth() == depth {
            return;
        }
        let driven: Vec<PathId> = rested
            .into_iter()
            .filter(|(id, value)| {
                let shown = scene.attribute_value(*id);
                let shown = shown.and_then(|v| v.first().copied());
                shown.is_some_and(|v| (v - value).abs() > 1e-6) && !scene.curve_keys(*id).is_empty()
            })
            .map(|(id, _)| id)
            .collect();
        if driven.is_empty() {
            return;
        }
        let mut channels: Vec<String> = Vec::new();
        for id in driven {
            let path = scene.path_text(id).unwrap_or_default();
            let name = path.rsplit(['.', ':']).next().unwrap_or("").to_string();
            if !channels.contains(&name) {
                channels.push(name);
            }
        }
        session.said = Some(format!(
            "The rest value is set, but animation still drives {} at this frame. \
             Pose it in Animate to change the keys",
            channels.join(", ")
        ));
    }

    fn cancel(&mut self, scene: &mut dyn Scene) -> Result<bool> {
        let active = self.drag.is_some() || self.marquee.is_some();
        if self.drag.take().is_some() {
            tolerate_unavailable(scene.set_overrides(&[]))?;
        }
        self.marquee = None;
        Ok(active)
    }

    /// Whether `at` is on the open number field.
    fn on_field(&self, pane: Rect, at: Option<Vec2>) -> bool {
        self.typing
            .as_ref()
            .zip(at)
            .is_some_and(|((_, field), at)| pane_field::over(field, pane, at))
    }

    /// Closes the number field and sets what was typed. What is no step
    /// changes nothing and is said; returns false for it.
    fn take_number(&mut self, session: &mut Session) -> bool {
        let Some((name, field)) = self.typing.take() else {
            return true;
        };
        let typed = field.text().trim();
        let typed = typed.trim_end_matches("deg").trim_end_matches('\u{b0}');
        let typed = typed.trim();
        if typed.is_empty() {
            return true;
        }
        let (least, most) = NUMBER_RANGE;
        match typed
            .parse::<f64>()
            .ok()
            .filter(|v| v.is_finite() && *v > 0.0)
        {
            Some(value) => {
                if let Some(setting) = self.settings.number(name) {
                    *setting = value.clamp(least, most);
                }
                true
            }
            None => {
                session.said = Some(format!(
                    "\"{typed}\" is no step: type a number above 0 (it is still {})",
                    self.settings
                        .number(name)
                        .map_or(String::new(), |v| plain(*v))
                ));
                false
            }
        }
    }

    fn finish_marquee(&mut self, ctx: &mut ToolContext<'_>) {
        let Some(m) = self.marquee.take() else {
            return;
        };
        let rect = marquee_rect(&m);
        let mut hits = Vec::new();
        for rig in ctx.scene.rigs() {
            for mover in ctx.scene.movers(rig) {
                // Only what an animator poses: a marquee over a skinned
                // character would otherwise take every joint, solver and
                // deformer whose origin it covers.
                if mover.role != RigRole::Control || ctx.session.hidden.contains(&mover.prim) {
                    continue;
                }
                let origin = match ctx.scene.control_frame(mover.prim) {
                    Ok(frame) => math::translation(&frame.world),
                    Err(_) => match ctx.view.world.get(&mover.prim) {
                        Some(world) => math::translation(world),
                        None => continue,
                    },
                };
                // And of those only the ones with a shape: a rig's helper
                // controls have none and are not for posing.
                if ctx.view.project(origin).is_some_and(|p| rect.contains(p))
                    && ctx.scene.control_drawn(mover.prim)
                {
                    hits.push(mover.prim);
                }
            }
        }
        for control in crate::touch_pose::controls_in_rect(ctx.scene, ctx.session, ctx.view, rect) {
            if !hits.contains(&control) {
                hits.push(control);
            }
        }
        ctx.session.selection.apply(m.mode, &hits);
        if ctx.session.workspace == "animate" {
            // As a touch does: a limb whose other half was picked goes to
            // that half, matched. See `ikfk::present`.
            let picked: Vec<PathId> = hits
                .into_iter()
                .filter(|c| ctx.session.selection.items().contains(c))
                .collect();
            crate::ikfk::present_or_say(ctx.scene, ctx.session, &picked);
        }
    }

    fn draw_handles(&self, list: &mut DrawList, g: &GizmoFrame, view: &ViewState) {
        let Some(centre) = view.project(g.pivot) else {
            return;
        };
        let active = self.drag.as_ref().map(|d| d.handle).or(self.hover);
        let colour = |h: Handle, base: Rgba| {
            if active == Some(h) {
                theme::ACTIVE
            } else {
                base
            }
        };
        let end = |i: usize| view.project(math::add(g.pivot, math::scaled(g.axes[i], g.length)));
        match self.mode {
            Mode::Select => {}
            Mode::Translate | Mode::Scale => {
                for (i, base) in AXIS_COLOURS.iter().enumerate() {
                    let Some(e) = end(i) else { continue };
                    let c = colour(Handle::Axis(i), *base);
                    list.polyline(&[centre, e], 2.0, c, layers::HANDLES);
                    if self.mode == Mode::Translate {
                        list.disc(e, 4.5, c, layers::HANDLES);
                    } else {
                        let tip = Rect::from_xywh(e.x - 4.0, e.y - 4.0, 8.0, 8.0);
                        list.rect(tip, 0.0, c, c, layers::HANDLES);
                    }
                }
                for (i, base) in AXIS_COLOURS.iter().enumerate() {
                    if let Some(mut quad) = plane_quad(view, g, i) {
                        quad.push(quad[0]);
                        let c = colour(Handle::Plane(i), *base);
                        list.polyline(&quad, 1.5, c, layers::HANDLES);
                    }
                }
                let half = CENTRE_BOX * 0.6;
                let boxed =
                    Rect::from_xywh(centre.x - half, centre.y - half, half * 2.0, half * 2.0);
                let c = colour(Handle::Centre, theme::TEXT);
                list.rect(boxed, 0.0, theme::NONE, c, layers::HANDLES);
            }
            Mode::Rotate => {
                // The ball: the inside of the rings, lit while it is under
                // the pointer or being turned.
                let inside = (g.length / view.units_per_pixel(g.pivot)) as f32;
                let fill = if active == Some(Handle::Free) {
                    BALL_ACTIVE
                } else {
                    BALL
                };
                list.disc(centre, inside, fill, layers::HANDLES);
                for (i, base) in AXIS_COLOURS.iter().enumerate() {
                    let ring = ring_points(view, g, i);
                    list.polyline(&ring, 2.0, colour(Handle::Axis(i), *base), layers::HANDLES);
                }
                let radius = VIEW_RING * (g.length / view.units_per_pixel(g.pivot)) as f32;
                let ring: Vec<Vec2> = (0..=64)
                    .map(|i| {
                        let a = i as f32 / 64.0 * std::f32::consts::TAU;
                        Vec2::new(centre.x + radius * a.cos(), centre.y + radius * a.sin())
                    })
                    .collect();
                let c = colour(Handle::ViewRing, theme::LINE);
                list.polyline(&ring, 1.5, c, layers::HANDLES);
            }
        }
        if let Some(drag) = &self.drag {
            list.text(
                Vec2::new(centre.x + 14.0, centre.y - 18.0),
                12.0,
                theme::TEXT,
                &drag.readout,
                layers::HANDLES,
            );
        }
    }
}

impl Tool for Gizmo {
    fn info(&self) -> &ToolInfo {
        &INFO
    }

    fn menu_items(&self, _session: &Session) -> Vec<MenuItem> {
        let orient = format!("Orientation: {}", self.settings.orientation.label());
        let pivot = format!("Pivot: {}", self.settings.pivot.label());
        let snap = if self.settings.snap {
            "Step snap: on"
        } else {
            "Step snap: off"
        };
        let mut numbers = self.settings;
        let mut settings: Vec<MenuItem> = NUMBERS
            .iter()
            .filter_map(|(name, label, unit)| {
                let value = plain(*numbers.number(name)?);
                let label = format!("{label}: {value}{unit}");
                Some(MenuItem::new(&format!("gizmo.{name}"), &label))
            })
            .collect();
        let negative = if self.settings.negative_scale {
            "Negative scale: on"
        } else {
            "Negative scale: off"
        };
        settings.extend([
            MenuItem::new("gizmo.negative_scale", negative),
            MenuItem::new("gizmo.bigger", "Bigger handles"),
            MenuItem::new("gizmo.smaller", "Smaller handles"),
            MenuItem::new("gizmo.reset", "Reset tool settings"),
        ]);
        vec![MenuItem::submenu(
            "gizmo",
            "Gizmo",
            vec![
                MenuItem::new("gizmo.translate", "Move"),
                MenuItem::new("gizmo.rotate", "Rotate"),
                MenuItem::new("gizmo.scale", "Scale"),
                MenuItem::new("gizmo.select", "Select only"),
                MenuItem::new("gizmo.orient", &orient),
                MenuItem::new("gizmo.pivot", &pivot),
                MenuItem::new("gizmo.snap", snap),
                MenuItem::submenu("gizmo.settings", "Settings", settings),
            ],
        )]
    }

    fn on_command(&mut self, ctx: &mut ToolContext<'_>, command: &str) -> Result<bool> {
        let Some(name) = command.strip_prefix("gizmo.") else {
            return Ok(false);
        };
        match name {
            "select" => self.mode = Mode::Select,
            "translate" => self.mode = Mode::Translate,
            "rotate" => self.mode = Mode::Rotate,
            "scale" => self.mode = Mode::Scale,
            "orient" => self.settings.orientation = self.settings.orientation.next(),
            // Between the world's axes and the control's own.
            "space" => {
                self.settings.orientation = match self.settings.orientation {
                    Orientation::World => Orientation::Object,
                    _ => Orientation::World,
                }
            }
            "pivot" => self.settings.pivot = self.settings.pivot.next(),
            "snap" => self.settings.snap = !self.settings.snap,
            "bigger" => self.settings.size = (self.settings.size * 1.1).min(400.0),
            "smaller" => self.settings.size = (self.settings.size / 1.1).max(20.0),
            "negative_scale" => self.settings.negative_scale = !self.settings.negative_scale,
            // The handles' size stays: it is the screen's, not a tool's.
            "reset" => {
                self.settings = Settings {
                    size: self.settings.size,
                    ..Settings::default()
                };
                ctx.session.said = Some("The gizmo's settings are the defaults again".into());
            }
            "cancel" => {
                self.cancel(ctx.scene)?;
            }
            _ if self.settings.number(name).is_some() => {
                let number = NUMBERS.iter().find(|n| n.0 == name);
                let value = self.settings.number(name).map(|v| plain(*v));
                if let (Some((name, label, _)), Some(value)) = (number, value) {
                    self.typing = Some((name, TextField::new(label, &value)));
                }
            }
            _ => return Ok(false),
        }
        let picks_handles = matches!(name, "translate" | "rotate" | "scale");
        let animating = ctx.session.workspace == "animate";
        if picks_handles && animating && ctx.scene.rigs().is_empty() {
            ctx.session.said =
                Some("The handles sit on a rig's controls: this file has no rig".into());
        }
        Ok(true)
    }

    // A press on the field a number is typed in is the gizmo's too.
    fn in_scene(&self) -> bool {
        self.typing.is_none()
    }

    // The ball inside the rotate rings is not a handle to reach for: it
    // covers everything near the control, so what is drawn there keeps its
    // own drags.
    fn grabs(&mut self, ctx: &mut ToolContext<'_>, position: Vec2) -> bool {
        self.placement(ctx.scene, ctx.session, ctx.view)
            .and_then(|g| handle_at(self.mode, &g, ctx.view, position))
            .is_some_and(|handle| handle != Handle::Free)
    }

    fn wants_text(&self) -> bool {
        self.typing.is_some()
    }

    fn on_text(&mut self, ctx: &mut ToolContext<'_>, input: &TextInput) -> Result<bool> {
        let Some((_, field)) = self.typing.as_mut() else {
            return Ok(false);
        };
        match field.apply(input) {
            TextOutcome::Editing => {}
            TextOutcome::Cancelled => self.typing = None,
            TextOutcome::Submitted(_) => {
                // What is no step stays, to be put right: with the field
                // gone, the next keys would be hotkeys.
                let kept = self.typing.clone();
                if !self.take_number(ctx.session) {
                    self.typing = kept;
                }
            }
        }
        Ok(true)
    }

    fn leave(&mut self, ctx: &mut ToolContext<'_>, position: Option<Vec2>) {
        if !self.on_field(ctx.view.rect, position) {
            self.take_number(ctx.session);
        }
    }

    fn target(&mut self, pane: Rect, what: &str) -> Option<Vec2> {
        let (_, field) = self.typing.as_ref().filter(|_| what == "field:number")?;
        Some(pane_field::middle(field, pane))
    }

    fn on_gesture(&mut self, ctx: &mut ToolContext<'_>, gesture: &Gesture) -> Result<bool> {
        // What lands on the field stays there.
        let began = match gesture {
            Gesture::Tap { position, .. } => Some(*position),
            Gesture::DragBegin { point, .. } => Some(point.position),
            _ => None,
        };
        if began.is_some() && self.on_field(ctx.view.rect, began) {
            return Ok(true);
        }
        match gesture {
            Gesture::Hover { position, .. } => {
                self.hover = self
                    .placement(ctx.scene, ctx.session, ctx.view)
                    .filter(|_| !ctx.over_panel(*position))
                    .and_then(|g| handle_at(self.mode, &g, ctx.view, *position));
                Ok(false)
            }
            Gesture::DragBegin {
                device,
                point,
                modifiers,
                ..
            } => {
                let hit = self
                    .placement(ctx.scene, ctx.session, ctx.view)
                    .and_then(|g| {
                        handle_at(self.mode, &g, ctx.view, point.position).map(|h| (h, g))
                    });
                match hit {
                    Some((handle, g)) => {
                        let pen = *device == PointerDevice::Pen;
                        self.begin(ctx, handle, g, point.position, *modifiers, pen)?;
                        self.preview(ctx, point.position, point.pressure)?;
                    }
                    None => {
                        self.marquee = Some(Marquee {
                            start: point.position,
                            end: point.position,
                            mode: select_mode(*device, *modifiers),
                        });
                    }
                }
                Ok(true)
            }
            Gesture::Drag { point, .. } => {
                if self.drag.is_some() {
                    self.preview(ctx, point.position, point.pressure)?;
                    Ok(true)
                } else if let Some(m) = self.marquee.as_mut() {
                    m.end = point.position;
                    Ok(true)
                } else {
                    Ok(false)
                }
            }
            Gesture::DragEnd { point, .. } => {
                if self.drag.is_some() {
                    self.commit(ctx, point.position, point.pressure)?;
                    Ok(true)
                } else if let Some(m) = self.marquee.as_mut() {
                    m.end = point.position;
                    self.finish_marquee(ctx);
                    Ok(true)
                } else {
                    Ok(false)
                }
            }
            Gesture::Cancel => self.cancel(ctx.scene),
            _ => Ok(false),
        }
    }

    fn draw(&mut self, ctx: &mut ToolContext<'_>, viewport: &mut Viewport) -> Result<()> {
        let list = &mut viewport.editor_overlay;
        if let Some(m) = &self.marquee {
            let fill = Rgba::new(theme::ACTIVE.r, theme::ACTIVE.g, theme::ACTIVE.b, 0.12);
            list.rect(marquee_rect(m), 0.0, fill, theme::ACTIVE, layers::HANDLES);
        }
        // The rings reach furthest, and a handle is taken a little off it.
        ctx.session.handle_reach = match self.mode {
            Mode::Select => 0.0,
            _ => VIEW_RING * self.settings.size + TOLERANCE,
        };
        self.say_still_animated(ctx.scene, ctx.session);
        self.drawn = None;
        if let Some(g) = self.placement(ctx.scene, ctx.session, ctx.view) {
            self.draw_handles(list, &g, ctx.view);
            let radius = (g.length / ctx.view.units_per_pixel(g.pivot)) as f32;
            self.drawn = ctx.view.project(g.pivot).map(|centre| (centre, radius));
        }
        if let Some((_, field)) = &self.typing {
            pane_field::draw(field, ctx.view.rect, viewport);
        }
        Ok(())
    }

    fn describe(&self) -> Option<String> {
        let mode = match self.mode {
            Mode::Select => "select",
            Mode::Translate => "translate",
            Mode::Rotate => "rotate",
            Mode::Scale => "scale",
        };
        let mut words = vec![
            format!("mode={mode}"),
            format!("orient={}", self.settings.orientation.label()),
            format!("size={:.0}", self.settings.size),
            format!("hover={}", handle_word(self.hover)),
            format!("drag={}", handle_word(self.drag.as_ref().map(|d| d.handle))),
        ];
        if let Some((centre, radius)) = self.drawn {
            words.push(format!("centre={:.0},{:.0}", centre.x, centre.y));
            words.push(format!("radius={radius:.0}"));
        }
        Some(words.join(" "))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ovrig_input::StrokePoint;
    use ovrig_scene::NullScene;
    use ovrig_types::Buttons;
    use ovrig_viewport::OrbitCamera;
    use std::collections::HashMap;

    struct Rig {
        scene: NullScene,
        session: Session,
        view: ViewState,
        hand: PathId,
    }

    fn rig() -> Rig {
        let mut scene = NullScene::new();
        let mut session = Session::new(scene.time_range());
        session.workspace = "animate";
        let hand = scene.path_id("/Rig/Arm_L/hand_ctl").unwrap();
        session.selection.apply(SelectMode::Replace, &[hand]);
        let origin = math::translation(&scene.control_frame(hand).unwrap().world);
        let mut camera = OrbitCamera::default();
        camera.frame_points(&[origin]);
        camera.distance = 10.0;
        let view = ViewState {
            camera: camera.camera(),
            rect: Rect::from_xywh(0.0, 0.0, 800.0, 600.0),
            world: HashMap::new(),
        };
        Rig {
            scene,
            session,
            view,
            hand,
        }
    }

    fn point(position: Vec2) -> StrokePoint {
        StrokePoint {
            position,
            pressure: 0.5,
            tilt: Vec2::default(),
            contact_size: 0.0,
            time: 0.0,
        }
    }

    fn drag(gizmo: &mut Gizmo, r: &mut Rig, from: Vec2, to: Vec2, modifiers: Modifiers) {
        let mut ctx = ToolContext {
            session: &mut r.session,
            scene: &mut r.scene,
            view: &r.view,
        };
        let begin = Gesture::DragBegin {
            device: PointerDevice::Mouse,
            point: point(from),
            modifiers,
            buttons: Buttons::default(),
        };
        assert!(gizmo.on_gesture(&mut ctx, &begin).unwrap());
        let moved = Gesture::Drag {
            device: PointerDevice::Mouse,
            point: point(to),
        };
        assert!(gizmo.on_gesture(&mut ctx, &moved).unwrap());
    }

    fn release(gizmo: &mut Gizmo, r: &mut Rig, at: Vec2) {
        let mut ctx = ToolContext {
            session: &mut r.session,
            scene: &mut r.scene,
            view: &r.view,
        };
        let end = Gesture::DragEnd {
            device: PointerDevice::Mouse,
            point: point(at),
        };
        assert!(gizmo.on_gesture(&mut ctx, &end).unwrap());
        ovrig_scene::land_here(&mut r.scene, &mut r.session).unwrap();
    }

    fn ctx(r: &mut Rig) -> ToolContext<'_> {
        ToolContext {
            session: &mut r.session,
            scene: &mut r.scene,
            view: &r.view,
        }
    }

    fn origin(r: &Rig) -> Vec3 {
        math::translation(&r.scene.control_frame(r.hand).unwrap().world)
    }

    fn handles(gizmo: &Gizmo, r: &Rig) -> GizmoFrame {
        let frame = r.scene.control_frame(r.hand).unwrap();
        gizmo_frame(&[frame], &gizmo.settings, &r.view).unwrap()
    }

    #[test]
    fn handles_are_found_where_they_are_drawn() {
        let r = rig();
        let gizmo = Gizmo::default();
        let g = handles(&gizmo, &r);
        let centre = r.view.project(g.pivot).unwrap();
        assert_eq!(
            handle_at(Mode::Translate, &g, &r.view, centre),
            Some(Handle::Centre)
        );
        let tip = r
            .view
            .project(math::add(g.pivot, math::scaled(g.axes[1], g.length * 0.8)))
            .unwrap();
        assert_eq!(
            handle_at(Mode::Translate, &g, &r.view, tip),
            Some(Handle::Axis(1))
        );
        // The handle is about `size` pixels long on screen.
        let end = r
            .view
            .project(math::add(g.pivot, math::scaled(g.axes[1], g.length)))
            .unwrap();
        assert!((end.distance(centre) - gizmo.settings.size).abs() < 4.0);
        let far = Vec2::new(centre.x + 300.0, centre.y + 200.0);
        assert_eq!(handle_at(Mode::Translate, &g, &r.view, far), None);
        assert_eq!(handle_at(Mode::Select, &g, &r.view, centre), None);
    }

    #[test]
    fn dragging_an_axis_previews_then_commits_one_undo_step() {
        let mut r = rig();
        let mut gizmo = Gizmo::default();
        let g = handles(&gizmo, &r);
        let before = origin(&r);
        let on = |s: f64| {
            r.view
                .project(math::add(g.pivot, math::scaled(g.axes[0], g.length * s)))
                .unwrap()
        };
        let (from, to) = (on(0.6), on(1.6));
        drag(&mut gizmo, &mut r, from, to, Modifiers::default());
        // Previewed, not authored.
        let moved = origin(&r);
        assert!((moved[0] - before[0] - g.length).abs() < 1e-3);
        assert!((moved[1] - before[1]).abs() < 1e-9 && (moved[2] - before[2]).abs() < 1e-9);
        assert_eq!(r.session.history.undo_depth(), 0);
        release(&mut gizmo, &mut r, to);
        assert_eq!(r.session.history.undo_depth(), 1);
        let kept = origin(&r);
        assert!(
            (kept[0] - moved[0]).abs() < 1e-9,
            "the commit keeps the pose"
        );
        r.scene.undo().unwrap();
        let undone = origin(&r);
        assert!((undone[0] - before[0]).abs() < 1e-9);
    }

    #[test]
    fn a_grid_snap_puts_the_pivot_on_world_grid_lines() {
        let pivot = [0.3, 1.7, -0.2];
        // Along world X the coordinate lands on a line, not the travel.
        let s = grid_along(pivot, [1.0, 0.0, 0.0], 0.9, 1.0);
        assert!((pivot[0] + s - 1.0).abs() < 1e-9);
        // The other way round it still does, and a half goes away from zero.
        let s = grid_along(pivot, [-1.0, 0.0, 0.0], 0.9, 1.0);
        assert!((pivot[0] - s + 1.0).abs() < 1e-9);
        assert_eq!(snap(0.5, 1.0), 1.0);
        assert_eq!(snap(-0.5, 1.0), -1.0);
        // An axis that is not the world's steps the travel.
        let slanted = math::normalize([1.0, 1.0, 0.0]);
        assert!((grid_along(pivot, slanted, 1.4, 0.5) - 1.5).abs() < 1e-9);
        // In a plane facing world Y, X and Z land on lines and Y stays.
        let moved = grid_in_plane(pivot, [0.0, 1.0, 0.0], [0.9, 0.0, 0.9], 1.0);
        let at = math::add(pivot, moved);
        assert!((at[0] - 1.0).abs() < 1e-9 && (at[2] - 1.0).abs() < 1e-9);
        assert!((at[1] - pivot[1]).abs() < 1e-9);
        // A slanted plane steps the travel along two directions in it.
        let n = math::normalize([1.0, 1.0, 1.0]);
        let moved = grid_in_plane(pivot, n, [0.3, -0.3, 0.0], 0.25);
        assert!(math::dot(moved, n).abs() < 1e-9);
    }

    #[test]
    fn keys_step_the_size_and_flip_between_world_and_local_axes() {
        let mut r = rig();
        let mut gizmo = Gizmo::default();
        assert_eq!(gizmo.settings.size, 90.0);
        let mut ctx = ctx(&mut r);
        assert!(gizmo.on_command(&mut ctx, "gizmo.bigger").unwrap());
        assert!((gizmo.settings.size - 99.0).abs() < 1e-4);
        for _ in 0..40 {
            gizmo.on_command(&mut ctx, "gizmo.smaller").unwrap();
        }
        assert_eq!(gizmo.settings.size, 20.0);
        assert!(gizmo.on_command(&mut ctx, "gizmo.space").unwrap());
        assert_eq!(gizmo.settings.orientation, Orientation::Object);
        gizmo.on_command(&mut ctx, "gizmo.orient").unwrap();
        assert_eq!(gizmo.settings.orientation, Orientation::Parent);
        gizmo.on_command(&mut ctx, "gizmo.space").unwrap();
        assert_eq!(gizmo.settings.orientation, Orientation::World);
    }

    #[test]
    fn a_held_step_key_snaps_as_the_setting_does() {
        let mut r = rig();
        let mut gizmo = Gizmo {
            mode: Mode::Rotate,
            ..Gizmo::default()
        };
        r.session.holds.step = true;
        let g = handles(&gizmo, &r);
        let centre = r.view.project(g.pivot).unwrap();
        let radius = VIEW_RING * gizmo.settings.size;
        let from = Vec2::new(centre.x + radius, centre.y);
        let to = Vec2::new(centre.x + 8.0, centre.y - radius);
        drag(&mut gizmo, &mut r, from, to, Modifiers::default());
        release(&mut gizmo, &mut r, to);
        let frame = r.scene.control_frame(r.hand).unwrap();
        let x = math::normalize(math::axis(&frame.world, 0));
        let eye = toward_eye(&r.view, g.pivot);
        let expected = math::transform_vector(&math::axis_rotation(eye, 90.0), [1.0, 0.0, 0.0]);
        assert!(
            math::length(math::sub(x, expected)) < 1e-6,
            "{x:?} vs {expected:?}"
        );
    }

    #[test]
    fn snapped_rotation_lands_on_the_step() {
        let mut r = rig();
        let mut gizmo = Gizmo {
            mode: Mode::Rotate,
            ..Gizmo::default()
        };
        gizmo.settings.snap = true;
        let g = handles(&gizmo, &r);
        let centre = r.view.project(g.pivot).unwrap();
        let radius = VIEW_RING * gizmo.settings.size;
        let from = Vec2::new(centre.x + radius, centre.y);
        // A little short of a quarter turn counter-clockwise on screen.
        let to = Vec2::new(centre.x + 8.0, centre.y - radius);
        drag(&mut gizmo, &mut r, from, to, Modifiers::default());
        release(&mut gizmo, &mut r, to);
        let frame = r.scene.control_frame(r.hand).unwrap();
        // The control turned 90 degrees about the view axis.
        let x = math::normalize(math::axis(&frame.world, 0));
        let eye = toward_eye(&r.view, g.pivot);
        let expected = math::transform_vector(&math::axis_rotation(eye, 90.0), [1.0, 0.0, 0.0]);
        assert!(
            math::length(math::sub(x, expected)) < 1e-6,
            "{x:?} vs {expected:?}"
        );
    }

    /// The hand's scales after a scale drag, and undone again.
    fn scale_drag(gizmo: &mut Gizmo, r: &mut Rig, from: Vec2, to: Vec2) -> [f64; 3] {
        drag(gizmo, r, from, to, Modifiers::default());
        release(gizmo, r, to);
        let scale = r.scene.control_frame(r.hand).unwrap().avars.scale;
        r.scene.undo().unwrap();
        scale
    }

    #[test]
    fn a_centre_scale_goes_by_travel_and_shrinks_as_it_grows() {
        let mut r = rig();
        let mut gizmo = Gizmo {
            mode: Mode::Scale,
            ..Gizmo::default()
        };
        let g = handles(&gizmo, &r);
        let centre = r.view.project(g.pivot).unwrap();
        // Wherever in the box it is pressed, a handle's length doubles.
        for x in [0.0, 6.0] {
            let from = Vec2::new(centre.x + x, centre.y);
            for (dx, expected) in [(90.0, 2.0), (45.0, 1.5), (-45.0, 0.5), (-180.0, -1.0)] {
                let to = Vec2::new(from.x + dx, from.y);
                for s in scale_drag(&mut gizmo, &mut r, from, to) {
                    assert!((s - expected).abs() < 0.02, "{dx}: {s}");
                }
            }
        }
    }

    #[test]
    fn an_axis_scale_steps_below_one_and_stops_at_the_pivot() {
        let mut r = rig();
        let mut gizmo = Gizmo {
            mode: Mode::Scale,
            ..Gizmo::default()
        };
        let g = handles(&gizmo, &r);
        let centre = r.view.project(g.pivot).unwrap();
        let i = (0..3)
            .max_by(|&a, &b| {
                let length = |i: usize| {
                    let end = math::add(g.pivot, math::scaled(g.axes[i], g.length));
                    r.view.project(end).unwrap().distance(centre)
                };
                length(a).total_cmp(&length(b))
            })
            .unwrap();
        let end = math::add(g.pivot, math::scaled(g.axes[i], g.length));
        let tip = r.view.project(end).unwrap();
        let along = |t: f32| {
            Vec2::new(
                centre.x + (tip.x - centre.x) * t,
                centre.y + (tip.y - centre.y) * t,
            )
        };
        let half = scale_drag(&mut gizmo, &mut r, tip, along(0.52))[i];
        assert!((half - 0.52).abs() < 1e-3, "{half}");
        // Past the pivot it mirrors, and with that off stays as small as
        // it got.
        let past = scale_drag(&mut gizmo, &mut r, tip, along(-1.5))[i];
        assert!((past + 1.5).abs() < 1e-3, "{past}");
        gizmo.settings.negative_scale = false;
        let past = scale_drag(&mut gizmo, &mut r, tip, along(-1.5))[i];
        assert!(past <= 1e-3 + 1e-9, "{past}");
        gizmo.settings.snap = true;
        let stepped = scale_drag(&mut gizmo, &mut r, tip, along(0.52))[i];
        assert!((stepped - 0.5).abs() < 1e-6, "{stepped}");
    }

    #[test]
    fn a_plane_square_scales_its_two_axes() {
        let mut r = rig();
        let mut gizmo = Gizmo {
            mode: Mode::Scale,
            ..Gizmo::default()
        };
        let g = handles(&gizmo, &r);
        let centre = r.view.project(g.pivot).unwrap();
        // The square that faces the camera most.
        let eye = toward_eye(&r.view, g.pivot);
        let facing = |i: usize| math::dot(g.axes[i], eye).abs();
        let normal = (0..3)
            .max_by(|&a, &b| facing(a).total_cmp(&facing(b)))
            .unwrap();
        let quad = plane_quad(&r.view, &g, normal).unwrap();
        let at = Vec2::new(
            quad.iter().map(|p| p.x).sum::<f32>() / 4.0,
            quad.iter().map(|p| p.y).sum::<f32>() / 4.0,
        );
        assert_eq!(
            handle_at(Mode::Scale, &g, &r.view, at),
            Some(Handle::Plane(normal))
        );
        let to = Vec2::new(
            centre.x + (at.x - centre.x) * 2.0,
            centre.y + (at.y - centre.y) * 2.0,
        );
        let scale = scale_drag(&mut gizmo, &mut r, at, to);
        for (i, s) in scale.iter().enumerate() {
            let expected = if i == normal { 1.0 } else { 2.0 };
            assert!((s - expected).abs() < 1e-3, "{i}: {s}");
        }
    }

    #[test]
    fn the_settings_ring_takes_typed_steps_and_puts_them_back() {
        let mut r = rig();
        let mut gizmo = Gizmo::default();
        let mut c = ctx(&mut r);
        let set = |gizmo: &mut Gizmo, c: &mut ToolContext<'_>, name: &str, text: &str| {
            assert!(gizmo.on_command(c, name).unwrap());
            assert!(gizmo.wants_text());
            gizmo.on_text(c, &TextInput::Insert(text.into())).unwrap();
            gizmo.on_text(c, &TextInput::Submit).unwrap();
        };
        set(&mut gizmo, &mut c, "gizmo.translate_step", "2.5");
        set(&mut gizmo, &mut c, "gizmo.angle_step", "30 deg");
        set(&mut gizmo, &mut c, "gizmo.scale_step", "0.25");
        set(&mut gizmo, &mut c, "gizmo.grid_size", "10");
        let s = gizmo.settings;
        assert_eq!(
            [s.translate_step, s.angle_step, s.scale_step, s.grid_size],
            [2.5, 30.0, 0.25, 10.0]
        );
        assert!(c.session.said.is_none() && !gizmo.wants_text());
        // What is no step stays out and is said, and the field stays.
        for wrong in ["0", "-3", "wide"] {
            set(&mut gizmo, &mut c, "gizmo.grid_size", wrong);
            assert_eq!(gizmo.settings.grid_size, 10.0);
            assert!(c.session.said.take().unwrap().contains("still 10"));
            assert!(gizmo.wants_text());
            gizmo.on_text(&mut c, &TextInput::Cancel).unwrap();
        }
        // A press elsewhere takes the value as Enter does.
        gizmo.on_command(&mut c, "gizmo.grid_size").unwrap();
        gizmo
            .on_text(&mut c, &TextInput::Insert("4".into()))
            .unwrap();
        gizmo.leave(&mut c, Some(Vec2::new(5.0, 500.0)));
        assert_eq!(gizmo.settings.grid_size, 4.0);
        gizmo.on_command(&mut c, "gizmo.negative_scale").unwrap();
        assert!(!gizmo.settings.negative_scale);
        gizmo.on_command(&mut c, "gizmo.bigger").unwrap();
        let size = gizmo.settings.size;
        gizmo.on_command(&mut c, "gizmo.reset").unwrap();
        assert_eq!(
            gizmo.settings,
            Settings {
                size,
                ..Settings::default()
            }
        );
    }

    #[test]
    fn escape_drops_the_preview() {
        let mut r = rig();
        let mut gizmo = Gizmo::default();
        let g = handles(&gizmo, &r);
        let before = origin(&r);
        let centre = r.view.project(g.pivot).unwrap();
        let to = Vec2::new(centre.x + 40.0, centre.y + 10.0);
        drag(&mut gizmo, &mut r, centre, to, Modifiers::default());
        assert!(math::length(math::sub(origin(&r), before)) > 1e-6);
        let mut ctx = ToolContext {
            session: &mut r.session,
            scene: &mut r.scene,
            view: &r.view,
        };
        assert!(gizmo.on_command(&mut ctx, "gizmo.cancel").unwrap());
        assert!(math::length(math::sub(origin(&r), before)) < 1e-12);
        assert_eq!(r.session.history.undo_depth(), 0);
    }

    #[test]
    fn a_marquee_selects_the_controls_inside_it() {
        let mut r = rig();
        let mut gizmo = Gizmo {
            mode: Mode::Select,
            ..Gizmo::default()
        };
        let root = r.scene.path_id("/Rig/Root_ctl").unwrap();
        let spine = r.scene.path_id("/Rig/Spine_ctl").unwrap();
        let at = |r: &Rig, id| {
            r.view
                .project(math::translation(&r.scene.control_frame(id).unwrap().world))
                .unwrap()
        };
        let (a, b) = (at(&r, root), at(&r, spine));
        let from = Vec2::new(a.x.min(b.x) - 5.0, a.y.min(b.y) - 5.0);
        let to = Vec2::new(a.x.max(b.x) + 5.0, a.y.max(b.y) + 5.0);
        drag(&mut gizmo, &mut r, from, to, Modifiers::default());
        release(&mut gizmo, &mut r, to);
        let selected = r.session.selection.items().to_vec();
        assert!(selected.contains(&root) && selected.contains(&spine));
        assert!(!selected.contains(&r.hand));
        // Shift toggles: the hand comes back, and goes again.
        let h = at(&r, r.hand);
        let shift = Modifiers {
            shift: true,
            ..Modifiers::default()
        };
        let (from, to) = (
            Vec2::new(h.x - 4.0, h.y - 4.0),
            Vec2::new(h.x + 4.0, h.y + 4.0),
        );
        drag(&mut gizmo, &mut r, from, to, shift);
        release(&mut gizmo, &mut r, to);
        assert!(r.session.selection.items().contains(&r.hand));
        assert!(r.session.selection.items().contains(&root));
        drag(&mut gizmo, &mut r, from, to, shift);
        release(&mut gizmo, &mut r, to);
        assert!(!r.session.selection.items().contains(&r.hand));
        assert!(r.session.selection.items().contains(&root));
    }

    #[test]
    fn a_marquee_over_everything_takes_controls_and_no_joints() {
        let mut r = rig();
        let mut gizmo = Gizmo {
            mode: Mode::Select,
            ..Gizmo::default()
        };
        let (from, to) = (Vec2::new(-1.0e4, -1.0e4), Vec2::new(1.0e4, 1.0e4));
        drag(&mut gizmo, &mut r, from, to, Modifiers::default());
        release(&mut gizmo, &mut r, to);
        let clavicle = r.scene.path_id("/Rig/Clavicle_L").unwrap();
        let solver = r.scene.path_id("/Rig/Arm_L/ik").unwrap();
        let selected = r.session.selection.items().to_vec();
        assert!(selected.contains(&r.hand));
        assert!(!selected.contains(&clavicle) && !selected.contains(&solver));
    }

    #[test]
    fn world_edits_land_in_the_channel_space() {
        // A channel space turned 90 degrees about z and moved.
        let channel_space = math::mul(
            &math::axis_rotation([0.0, 0.0, 1.0], 90.0),
            &math::translate([3.0, 0.0, 0.0]),
        );
        let avars = Avars {
            translate: [1.0, 0.0, 0.0],
            scale: [2.0, 1.0, 1.0],
            ..Avars::default()
        };
        let frame = ControlFrame {
            world: math::mul(&avars.matrix(), &channel_space),
            channel_space,
            avars,
        };
        let moved = translated(&frame, &avars, [0.0, 2.0, 0.0]);
        let world = math::mul(&moved.matrix(), &channel_space);
        let expected = math::add(math::translation(&frame.world), [0.0, 2.0, 0.0]);
        assert!(math::length(math::sub(math::translation(&world), expected)) < 1e-9);

        let turn = math::axis_rotation([1.0, 0.0, 0.0], 30.0);
        let pivot = [0.5, 1.0, 0.0];
        let turned = rotated(&frame, &avars, pivot, &turn);
        let world = math::mul(&turned.matrix(), &channel_space);
        let about = math::mul(
            &math::mul(&math::translate(math::scaled(pivot, -1.0)), &turn),
            &math::translate(pivot),
        );
        let expected = math::mul(&frame.world, &about);
        for (a, b) in world.iter().zip(expected.iter()) {
            assert!((a - b).abs() < 1e-9, "{world:?} vs {expected:?}");
        }
    }

    #[test]
    fn a_rotation_gives_back_its_axis_and_angle() {
        let axis = math::normalize([1.0, 2.0, -0.5]);
        for degrees in [0.5, 30.0, 90.0, 179.0, 180.0] {
            let (found, angle) = axis_angle(&math::axis_rotation(axis, degrees));
            assert!((angle - degrees).abs() < 1e-6, "{angle} vs {degrees}");
            let off = math::length(math::sub(found, axis));
            // Half a turn is the same about an axis and about its opposite.
            let flipped = math::length(math::add(found, axis));
            assert!(off < 1e-6 || (degrees == 180.0 && flipped < 1e-6));
        }
        assert_eq!(axis_angle(&IDENTITY).1, 0.0);
    }

    #[test]
    fn the_inside_of_the_rings_is_the_free_rotation_ball() {
        let r = rig();
        let gizmo = Gizmo {
            mode: Mode::Rotate,
            ..Gizmo::default()
        };
        let g = handles(&gizmo, &r);
        let centre = r.view.project(g.pivot).unwrap();
        let size = gizmo.settings.size;
        // Clear of every ring by more than the pick tolerance.
        let rings: Vec<Vec2> = (0..3).flat_map(|i| ring_points(&r.view, &g, i)).collect();
        let inside = (0..360)
            .step_by(5)
            .map(|a| {
                let a = (a as f32).to_radians();
                Vec2::new(
                    centre.x + 0.45 * size * a.cos(),
                    centre.y + 0.45 * size * a.sin(),
                )
            })
            .find(|p| rings.iter().all(|q| q.distance(*p) > TOLERANCE * 2.0))
            .expect("a spot inside the rings and off them");
        assert_eq!(
            handle_at(Mode::Rotate, &g, &r.view, inside),
            Some(Handle::Free)
        );
        // A ring within reach still wins over the ball it crosses.
        let on_ring = ring_points(&r.view, &g, 1)[3];
        assert_eq!(
            handle_at(Mode::Rotate, &g, &r.view, on_ring),
            Some(Handle::Axis(1))
        );
        // Past the view ring there is nothing, and a drag draws a marquee.
        let outside = Vec2::new(centre.x + (VIEW_RING * size + 30.0), centre.y);
        assert_eq!(handle_at(Mode::Rotate, &g, &r.view, outside), None);
        // The ball is the rotate gizmo's alone.
        assert_ne!(
            handle_at(Mode::Translate, &g, &r.view, inside),
            Some(Handle::Free)
        );
    }

    #[test]
    fn a_drag_inside_the_rings_turns_the_control_as_a_ball() {
        let mut r = rig();
        let mut gizmo = Gizmo {
            mode: Mode::Rotate,
            ..Gizmo::default()
        };
        let g = handles(&gizmo, &r);
        let centre = r.view.project(g.pivot).unwrap();
        let size = gizmo.settings.size;
        let before = r.scene.control_frame(r.hand).unwrap();
        // The ball's radius to the right: a quarter turn about the screen's
        // up, the near side going with the pointer.
        let from = Vec2::new(centre.x - size * 0.5, centre.y + 3.0);
        let to = Vec2::new(from.x + size, from.y);
        gizmo
            .begin(
                &mut ctx(&mut r),
                Handle::Free,
                g,
                from,
                Modifiers::default(),
                false,
            )
            .unwrap();
        // In steps, as a pointer moves.
        for i in 1..=10 {
            let at = Vec2::new(from.x + size * i as f32 / 10.0, from.y);
            gizmo.preview(&mut ctx(&mut r), at, 0.5).unwrap();
        }
        gizmo.commit(&mut ctx(&mut r), to, 0.5).unwrap();
        ovrig_scene::land_here(&mut r.scene, &mut r.session).unwrap();
        let after = r.scene.control_frame(r.hand).unwrap();
        let turn = math::mul(
            &math::inverse(&math::rotation_only(&before.world)).unwrap(),
            &math::rotation_only(&after.world),
        );
        let (axis, angle) = axis_angle(&turn);
        assert!((angle - 90.0).abs() < 0.5, "{angle}");
        // The screen's up, in the world: from the pivot to the point drawn
        // right above it.
        let eye = toward_eye(&r.view, g.pivot);
        let above = ray_plane(
            r.view.ray(Vec2::new(centre.x, centre.y - 50.0)),
            g.pivot,
            eye,
        )
        .unwrap();
        let up = math::normalize(math::sub(above, g.pivot));
        assert!(math::dot(axis, up) > 0.999, "{axis:?} vs {up:?}");
        // The pivot stays put, and it is one undo step.
        let moved = math::sub(
            math::translation(&after.world),
            math::translation(&before.world),
        );
        assert!(math::length(moved) < 1e-6);
        r.scene.undo().unwrap();
        let undone = r.scene.control_frame(r.hand).unwrap();
        assert!(
            math::length(math::sub(
                math::axis(&undone.world, 0),
                math::axis(&before.world, 0)
            )) < 1e-9
        );
    }

    #[test]
    fn a_rest_value_its_animation_hides_is_said() {
        for keyed in [true, false] {
            let mut r = rig();
            let ids = AvarIds::of(&mut r.scene, r.hand).unwrap();
            let time = r.session.time();
            if keyed {
                let key = |time, value| Command::SetValues {
                    attribute: ids.translate[0],
                    time,
                    values: vec![value],
                };
                let keys = Transaction {
                    label: "Key".into(),
                    commands: vec![key(time, 0.0), key(time + 10.0, 0.0)],
                };
                r.scene.apply(&keys).unwrap();
            }
            r.session.workspace = "rig.rig";
            let mut gizmo = Gizmo {
                mode: Mode::Translate,
                ..Gizmo::default()
            };
            let g = handles(&gizmo, &r);
            let from = r.view.project(g.pivot).unwrap();
            let to = Vec2::new(from.x + 60.0, from.y);
            let begin = gizmo.begin(
                &mut ctx(&mut r),
                Handle::Axis(0),
                g,
                from,
                Modifiers::default(),
                false,
            );
            begin.unwrap();
            gizmo.commit(&mut ctx(&mut r), to, 0.5).unwrap();
            // Nothing is said before the scene has taken it.
            let mut viewport = Viewport::new(
                Box::new(ovrig_render::NullRenderer::new(800, 600)),
                800,
                600,
            );
            gizmo.draw(&mut ctx(&mut r), &mut viewport).unwrap();
            assert_eq!(r.session.said, None);
            ovrig_scene::land_here(&mut r.scene, &mut r.session).unwrap();
            gizmo.draw(&mut ctx(&mut r), &mut viewport).unwrap();
            let said = r.session.said.take();
            assert_eq!(said.is_some(), keyed, "{said:?}");
            assert!(said.is_none_or(|s| s.contains("still drives tx ")));
        }
    }

    #[test]
    fn a_snapped_ball_turns_in_steps() {
        let mut r = rig();
        let mut gizmo = Gizmo {
            mode: Mode::Rotate,
            ..Gizmo::default()
        };
        gizmo.settings.snap = true;
        let g = handles(&gizmo, &r);
        let centre = r.view.project(g.pivot).unwrap();
        let size = gizmo.settings.size;
        let before = r.scene.control_frame(r.hand).unwrap();
        let from = Vec2::new(centre.x, centre.y + 2.0);
        // 0.37 of the radius is 33.3 degrees: the step below is 30.
        let to = Vec2::new(from.x, from.y - size * 0.37);
        gizmo
            .begin(
                &mut ctx(&mut r),
                Handle::Free,
                g,
                from,
                Modifiers::default(),
                false,
            )
            .unwrap();
        gizmo.commit(&mut ctx(&mut r), to, 0.5).unwrap();
        ovrig_scene::land_here(&mut r.scene, &mut r.session).unwrap();
        let after = r.scene.control_frame(r.hand).unwrap();
        let turn = math::mul(
            &math::inverse(&math::rotation_only(&before.world)).unwrap(),
            &math::rotation_only(&after.world),
        );
        assert!((axis_angle(&turn).1 - 30.0).abs() < 1e-6);
    }
}
