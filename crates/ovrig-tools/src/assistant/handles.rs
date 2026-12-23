//! Handles and readouts the assistant puts in the viewport, on prims.
//!
//! A gizmo is a handle drawn at a prim, an arrow along an axis, a ring
//! about one or a dot, whose drag drives one of the stage's numbers: a
//! plain USD attribute (one component of a vector, such as
//! `xformOp:translate`, along the arrow's axis) or a usdRig avar. Like a
//! panel's slider it previews through the scene's overrides while it is
//! dragged, so RigExec evaluates the pose without authoring it, and lands as
//! one undo step: a key at the current frame when animating, a default in
//! the rig workspaces. A gizmo on `selected` follows the selection.
//!
//! A readout is debug drawing at a prim, made again every frame: the values
//! of its attributes as evaluated now (previews included) and what a rig
//! published, its channels, its world position and its speed, its axes, the
//! box round its points, the path it took, the frame's cache state and the
//! rig's last timing.

use super::json::Json;
use super::toolbox::{prim_at, settable};
use super::Said;
use crate::avar::{tolerate_unavailable, write_time};
use crate::ToolContext;
use ovrig_core::{Command, Session, Transaction};
use ovrig_input::Gesture;
use ovrig_overlay::{layers, theme};
use ovrig_scene::Scene;
use ovrig_types::draw::DrawList;
use ovrig_types::math::{self, Vec3};
use ovrig_types::{
    font, Channel, ChannelKind, FrameState, PathId, Rect, Result, Rgba, TimeRange, Vec2,
};
use ovrig_viewport::ViewState;

/// The most gizmos and readouts there are at once.
const MOST_GIZMOS: usize = 8;
const MOST_READOUTS: usize = 6;
/// Where an arrow starts and ends, out from its prim, in pixels: past the
/// app's own move handles' middle.
const ARROW: (f64, f64) = (24.0, 110.0);
/// A ring's radius, pixels.
const RING: f64 = 70.0;
/// How near a handle a press takes it, pixels.
const REACH: f32 = 9.0;
const SIZE: f32 = 12.0;
/// How many places a readout's trail keeps.
const TRAIL: usize = 240;
/// The most channels a readout lists.
const MOST_CHANNELS: usize = 10;
const PLATE: Rgba = Rgba::new(0.05, 0.055, 0.065, 0.82);
const AXES: [Rgba; 3] = [
    Rgba::new(0.93, 0.33, 0.31, 1.0),
    Rgba::new(0.45, 0.82, 0.38, 1.0),
    Rgba::new(0.3, 0.55, 0.96, 1.0),
];
const DOT: Rgba = Rgba::new(1.0, 0.8, 0.25, 1.0);

/// Which prim something is about.
#[derive(Clone, Copy, Debug, PartialEq)]
enum On {
    Prim(PathId),
    /// The lead of the selection, whatever that is now.
    Selected,
}

impl On {
    fn read(scene: &mut dyn Scene, text: &str) -> Said<On> {
        let text = text.trim();
        if text.eq_ignore_ascii_case("selected") || text.eq_ignore_ascii_case("selection") {
            return Ok(On::Selected);
        }
        Ok(On::Prim(prim_at(scene, text)?.path))
    }

    fn prim(self, session: &Session) -> Option<PathId> {
        match self {
            On::Prim(prim) => Some(prim),
            On::Selected => session.selection.lead(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Shape {
    Arrow,
    Ring,
    Dot,
}

/// What a gizmo drives, found again as the selection changes.
#[derive(Clone, Debug)]
struct Driven {
    on: On,
    name: String,
    /// Invalid while nothing selected has it.
    id: PathId,
    /// The component of a vector it drives, or none for a number.
    component: Option<usize>,
}

#[derive(Clone, Debug)]
struct Gizmo {
    title: String,
    driven: Driven,
    /// Where it is drawn; the driven prim when not given.
    at: On,
    shape: Shape,
    /// A world axis, unit length.
    axis: Vec3,
    axis_name: String,
    low: Option<f64>,
    high: Option<f64>,
    /// How much the value changes for a world unit dragged along the
    /// arrow or up the screen, or for a degree turned on the ring.
    per: f64,
    color: Rgba,
}

/// What a gizmo looked like on screen when last drawn.
#[derive(Clone, Debug)]
enum Drawn {
    Arrow {
        from: Vec2,
        to: Vec2,
        /// World units along the axis for a pixel along the arrow.
        units: f64,
    },
    Ring {
        centre: Vec2,
        points: Vec<Vec2>,
        /// The axis points at the camera.
        toward: bool,
    },
    Dot {
        at: Vec2,
        units: f64,
    },
}

impl Drawn {
    fn near(&self, at: Vec2) -> bool {
        match self {
            Drawn::Arrow { from, to, .. } => segment(at, *from, *to) <= REACH,
            Drawn::Ring { points, .. } => points
                .windows(2)
                .any(|pair| segment(at, pair[0], pair[1]) <= REACH),
            Drawn::Dot { at: dot, .. } => dot.distance(at) <= REACH + 3.0,
        }
    }

    /// Small boxes along it, which keep presses there from the scene and
    /// leave the rest of the scene to be picked.
    fn claims(&self) -> Vec<Rect> {
        let around = |p: Vec2| Rect::from_xywh(p.x - REACH, p.y - REACH, 2.0 * REACH, 2.0 * REACH);
        match self {
            Drawn::Arrow { from, to, .. } => {
                let steps = (from.distance(*to) / REACH).ceil().max(1.0) as usize;
                (0..=steps)
                    .map(|i| lerp(*from, *to, i as f32 / steps as f32))
                    .map(around)
                    .collect()
            }
            Drawn::Ring { points, .. } => points.iter().copied().map(around).collect(),
            Drawn::Dot { at, .. } => vec![around(*at)],
        }
    }
}

fn lerp(a: Vec2, b: Vec2, t: f32) -> Vec2 {
    Vec2::new(a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * t)
}

/// How far `p` is from the segment `a`..`b`.
fn segment(p: Vec2, a: Vec2, b: Vec2) -> f32 {
    let (dx, dy) = (b.x - a.x, b.y - a.y);
    let long = dx * dx + dy * dy;
    let t = match long > 0.0 {
        true => (((p.x - a.x) * dx + (p.y - a.y) * dy) / long).clamp(0.0, 1.0),
        false => 0.0,
    };
    p.distance(lerp(a, b, t))
}

/// A gizmo being dragged.
#[derive(Clone, Debug)]
struct Grip {
    gizmo: usize,
    start: Vec2,
    /// The value, or the whole vector, when the drag began.
    from: Vec<f64>,
    /// The ring's turn so far, degrees, and the pointer's last angle.
    turned: f64,
    angle: f32,
    /// What it is now.
    value: f64,
}

/// What a readout shows.
#[derive(Clone, Debug, PartialEq)]
enum Shows {
    /// An attribute or an avar by name, or a property a rig publishes.
    Value(String),
    Channels,
    Position,
    Speed,
    Axes,
    Box,
    Trail,
    Cache,
    Timing,
}

const WORDS: [(&str, Shows); 8] = [
    ("channels", Shows::Channels),
    ("position", Shows::Position),
    ("speed", Shows::Speed),
    ("axes", Shows::Axes),
    ("box", Shows::Box),
    ("trail", Shows::Trail),
    ("cache", Shows::Cache),
    ("timing", Shows::Timing),
];

#[derive(Clone, Debug)]
struct Readout {
    title: String,
    on: On,
    shows: Vec<Shows>,
    color: Rgba,
    /// Where it has been, and when, for its speed and its trail.
    trail: Vec<(f64, Vec3)>,
    speed: Option<f64>,
    /// The prim it was last about, which a new one clears the trail of.
    was: Option<PathId>,
    /// What it said last frame, for the assistant to read.
    lines: Vec<String>,
}

/// The gizmos and readouts that are open.
#[derive(Default)]
pub struct Handles {
    gizmos: Vec<Gizmo>,
    drawn: Vec<Option<Drawn>>,
    grip: Option<Grip>,
    readouts: Vec<Readout>,
    /// The lead the gizmos on the selection were last found for.
    found: Option<Option<PathId>>,
}

fn word<'a>(given: &'a Json, key: &str) -> Option<&'a str> {
    given.get(key).str().filter(|w| !w.trim().is_empty())
}

fn number(given: &Json, key: &str) -> Option<f64> {
    let value = given.get(key);
    let got = value.num().or_else(|| value.str()?.trim().parse().ok());
    got.filter(|n: &f64| n.is_finite())
}

fn color(given: &Json, fallback: Rgba) -> Said<Rgba> {
    match word(given, "color") {
        None => Ok(fallback),
        Some(text) => crate::remodel::colour(text)
            .ok_or_else(|| format!("{text:?} is no colour: write it as #rrggbb.")),
    }
}

fn title(given: &Json) -> Said<String> {
    let title = word(given, "title").ok_or("title is missing.")?;
    Ok(super::plain(title).trim().chars().take(40).collect())
}

/// An axis by name: x, y or z, with a minus sign for the other way.
fn axis(text: &str) -> Said<(Vec3, usize)> {
    let text = text.trim().to_lowercase();
    let (sign, name) = match text.strip_prefix('-') {
        Some(rest) => (-1.0, rest.trim()),
        None => (1.0, text.trim_start_matches('+')),
    };
    let index = match name {
        "x" => 0,
        "y" => 1,
        "z" => 2,
        _ => return Err(format!("axis is x, y or z, or -x, -y or -z, not {text:?}.")),
    };
    let mut v = [0.0; 3];
    v[index] = sign;
    Ok((v, index))
}

/// A prim's place in the world: its own, the middle of its posed points,
/// the middle of the controls and joints under it, or its parent's.
fn anchor(scene: &mut dyn Scene, view: &ViewState, prim: PathId) -> Option<Vec3> {
    if let Some(world) = view.world.get(&prim) {
        return Some(math::translation(world));
    }
    let points = scene.mesh_points(prim);
    if !points.is_empty() {
        let mut lo = [f64::INFINITY; 3];
        let mut hi = [f64::NEG_INFINITY; 3];
        for p in &points {
            for k in 0..3 {
                lo[k] = lo[k].min(f64::from(p[k]));
                hi[k] = hi[k].max(f64::from(p[k]));
            }
        }
        return Some(math::scaled(math::add(lo, hi), 0.5));
    }
    let path = scene.path_text(prim).ok()?;
    let mut sum = [0.0; 3];
    let mut count = 0;
    for (id, world) in &view.world {
        let under = scene
            .path_text(*id)
            .is_ok_and(|p| p.strip_prefix(&path).is_some_and(|r| r.starts_with('/')));
        if under {
            sum = math::add(sum, math::translation(world));
            count += 1;
        }
    }
    if count > 0 {
        return Some(math::scaled(sum, 1.0 / f64::from(count)));
    }
    let parent = path
        .rsplit_once('/')
        .map(|(p, _)| p)
        .filter(|p| !p.is_empty())?;
    let parent = scene.path_id(parent).ok()?;
    anchor(scene, view, parent)
}

/// The box round a prim's posed points.
fn bounds(scene: &mut dyn Scene, prim: PathId) -> Option<(Vec3, Vec3)> {
    let points = scene.mesh_points(prim);
    if points.is_empty() {
        return None;
    }
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    for p in &points {
        for k in 0..3 {
            lo[k] = lo[k].min(f64::from(p[k]));
            hi[k] = hi[k].max(f64::from(p[k]));
        }
    }
    Some((lo, hi))
}

/// An attribute of a prim to read: an avar by its short name too, then any
/// property by its name.
fn readable(scene: &mut dyn Scene, prim: PathId, name: &str) -> Option<(PathId, Option<Channel>)> {
    let end = |n: &str| n.rsplit(':').next().unwrap_or(n).to_string();
    let channels = scene.channels(prim);
    let channel = channels
        .iter()
        .find(|c| c.name == name)
        .or_else(|| {
            let short: Vec<_> = channels
                .iter()
                .filter(|c| end(&c.name) == end(name))
                .collect();
            (short.len() == 1).then(|| short[0])
        })
        .map(|c| (c.attribute, Some(c.clone())));
    if channel.is_some() {
        return channel;
    }
    let property = scene
        .properties(prim)
        .into_iter()
        .find(|p| p.name == name)?;
    Some((property.path, None))
}

/// What a channel is now. A transform avar the rig drives is not authored
/// where it is evaluated, so it is read back from the control's posed frame:
/// `world = avars * channel_space`.
fn reading(scene: &mut dyn Scene, prim: PathId, channel: &Channel) -> Option<Vec<f64>> {
    let end = channel.name.rsplit(':').next().unwrap_or(&channel.name);
    let index = match end.as_bytes() {
        [b't' | b'r' | b's', axis @ (b'x' | b'y' | b'z')] => usize::from(axis - b'x'),
        _ => usize::MAX,
    };
    let solved = channel.driven && index < 3;
    if let (true, Ok(frame)) = (solved, scene.control_frame(prim)) {
        // The frame's own channel space is made from the authored avars, so
        // solve against the parent control's evaluated frame and rest:space.
        let space = match parent_frame(scene, prim) {
            Some(parent) => {
                let path = scene.path_text(prim).ok()?;
                let rest = scene
                    .path_id(&format!("{path}.rest:space"))
                    .ok()
                    .and_then(|id| scene.attribute_value(id))
                    .and_then(|m| <[f64; 16]>::try_from(m).ok())
                    .unwrap_or(ovrig_types::IDENTITY);
                math::mul(&rest, &parent)
            }
            None => frame.channel_space,
        };
        let inverse = math::inverse(&space)?;
        let local = math::mul(&frame.world, &inverse);
        let value = match channel.kind {
            ChannelKind::Translate => math::translation(&local)[index],
            ChannelKind::Scale => math::length(math::axis(&local, index)),
            ChannelKind::Rotate => {
                // Take the scale off the rows to leave the rotation.
                let mut linear = local;
                for row in 0..3 {
                    let long = math::length(math::axis(&local, row)).max(1e-12);
                    for c in 0..3 {
                        linear[row * 4 + c] /= long;
                    }
                }
                let mut avars = frame.avars;
                avars.set_rotation(&math::rotation_only(&linear));
                avars.rotate[index]
            }
            _ => return current(scene, channel.attribute),
        };
        return Some(vec![value]);
    }
    current(scene, channel.attribute)
}

fn numbers_text(values: &[f64]) -> String {
    let shown: Vec<String> = values.iter().take(4).map(|v| format!("{v:.3}")).collect();
    let more = if values.len() > 4 { " ..." } else { "" };
    shown.join(" ") + more
}

/// An attribute's value now; an avar never set reads what reset writes.
fn current(scene: &mut dyn Scene, attribute: PathId) -> Option<Vec<f64>> {
    if let Some(values) = scene.attribute_value(attribute) {
        return Some(values);
    }
    let path = scene.path_text(attribute).ok()?;
    let (prim, _) = path.rsplit_once('.')?;
    let prim = scene.path_id(prim).ok()?;
    let channel = scene
        .channels(prim)
        .into_iter()
        .find(|c| c.attribute == attribute)?;
    Some(vec![channel.fallback])
}

/// The evaluated world frame of the nearest control above a prim.
fn parent_frame(scene: &mut dyn Scene, prim: PathId) -> Option<ovrig_types::Matrix4> {
    let mut path = scene.path_text(prim).ok()?;
    while let Some((up, _)) = path.rsplit_once('/') {
        if up.is_empty() {
            return None;
        }
        path = up.to_string();
        let id = scene.path_id(&path).ok()?;
        if let Ok(frame) = scene.control_frame(id) {
            return Some(frame.world);
        }
    }
    None
}

/// The rig a prim is in.
fn rig_of(scene: &dyn Scene, prim: PathId) -> Option<PathId> {
    let path = scene.path_text(prim).ok()?;
    scene.rigs().into_iter().find(|rig| {
        scene.path_text(*rig).is_ok_and(|r| {
            path == r
                || path
                    .strip_prefix(&r)
                    .is_some_and(|rest| rest.starts_with('/'))
        })
    })
}

impl Handles {
    /// Puts a gizmo in the viewport, in place of one with its title.
    pub fn build_gizmo(&mut self, ctx: &mut ToolContext<'_>, given: &Json) -> Said<String> {
        let title = title(given)?;
        let scene = &mut *ctx.scene;
        let path = word(given, "path").ok_or("path is missing: a prim's path, or selected.")?;
        if path == "app" {
            return Err(
                "A gizmo drives a prim's attribute. For the time or the camera build a panel."
                    .into(),
            );
        }
        // `/Ball.avars:sy` gives both.
        let (prim, name) = match (word(given, "name"), path.split_once('.')) {
            (Some(name), _) => (path.split('.').next().unwrap_or(path), name),
            (None, Some((prim, name))) => (prim, name),
            (None, None) => {
                return Err(
                    "name is missing: the attribute or avar it drives, such as avars:ty.".into(),
                )
            }
        };
        let on = On::read(scene, prim)?;
        let shape = match word(given, "shape").unwrap_or("arrow") {
            "arrow" => Shape::Arrow,
            "ring" => Shape::Ring,
            "dot" => Shape::Dot,
            other => return Err(format!("shape is arrow, ring or dot, not {other:?}.")),
        };
        let axis_name = word(given, "axis").unwrap_or("y").trim().to_lowercase();
        let (axis, index) = axis(&axis_name)?;
        let mut driven = Driven {
            on,
            name: name.to_string(),
            id: PathId::INVALID,
            component: None,
        };
        if let On::Prim(prim) = on {
            let prim_path = scene.path_text(prim).map_err(|e| e.message)?;
            let full = format!("{prim_path}.{name}");
            match settable(scene, &full, 1) {
                Ok(id) => driven.id = id,
                // A vector: the arrow's axis picks its component.
                Err(why) if why.contains("takes 3 numbers") && shape == Shape::Arrow => {
                    driven.id = settable(scene, &full, 3)?;
                    driven.component = Some(index);
                }
                Err(why) => return Err(why),
            }
        }
        let low = number(given, "min");
        let high = number(given, "max");
        if let (Some(low), Some(high)) = (low, high) {
            if low >= high {
                return Err(format!("min {low} is not under max {high}."));
            }
        }
        let at = match word(given, "at") {
            Some(text) => On::read(scene, text)?,
            None => on,
        };
        let fallback = match shape {
            Shape::Dot => DOT,
            _ => AXES[index],
        };
        let gizmo = Gizmo {
            title: title.clone(),
            driven,
            at,
            shape,
            axis,
            axis_name,
            low,
            high,
            per: number(given, "per").filter(|p| *p != 0.0).unwrap_or(1.0),
            color: color(given, fallback)?,
        };
        self.grip = None;
        self.found = None;
        let what = self.gizmo_words(scene, &gizmo);
        if let Some(old) = self.gizmos.iter_mut().find(|g| g.title == title) {
            *old = gizmo;
            return Ok(format!("Changed the gizmo {title}: {what}"));
        }
        if self.gizmos.len() >= MOST_GIZMOS {
            return Err(format!(
                "{MOST_GIZMOS} gizmos are out already: {}. Close one first.",
                self.titles()
            ));
        }
        self.gizmos.push(gizmo);
        Ok(format!(
            "Put the gizmo {title} in the viewport: {what}. The user drags it there."
        ))
    }

    fn gizmo_words(&self, scene: &dyn Scene, gizmo: &Gizmo) -> String {
        let shape = match gizmo.shape {
            Shape::Arrow => format!("an arrow along {}", gizmo.axis_name),
            Shape::Ring => format!("a ring about {}", gizmo.axis_name),
            Shape::Dot => "a dot dragged up and down".to_string(),
        };
        let whose = match gizmo.driven.on {
            On::Prim(_) => scene.path_text(gizmo.driven.id).unwrap_or_default(),
            On::Selected => format!("{} of the selected prim", gizmo.driven.name),
        };
        let range = match (gizmo.low, gizmo.high) {
            (None, None) => String::new(),
            (low, high) => format!(
                ", {} to {}",
                low.map_or("any".into(), |v| v.to_string()),
                high.map_or("any".into(), |v| v.to_string())
            ),
        };
        let per = match gizmo.shape {
            Shape::Ring => "a degree",
            _ => "a unit dragged",
        };
        format!("{shape} on {whose}, {} for {per}{range}", gizmo.per)
    }

    /// Puts a readout at a prim, in place of one with its title.
    pub fn build_readout(&mut self, ctx: &mut ToolContext<'_>, given: &Json) -> Said<String> {
        let title = title(given)?;
        let scene = &mut *ctx.scene;
        let path = word(given, "path").ok_or("path is missing: a prim's path, or selected.")?;
        let on = On::read(scene, path)?;
        // A small model writes the list as one text at times.
        let listed = given.get("show");
        let mut names: Vec<String> = listed
            .items()
            .iter()
            .filter_map(|i| i.str().map(str::to_string))
            .collect();
        if let Some(text) = listed.str() {
            names.extend(
                text.split([',', ' '])
                    .filter(|w| !w.is_empty())
                    .map(str::to_string),
            );
        }
        if names.is_empty() {
            return Err("show is missing: attribute names, and any of position, speed, channels, axes, box, trail, cache, timing.".into());
        }
        let mut shows = Vec::new();
        for name in names.iter().map(|n| n.trim()) {
            let known = WORDS.iter().find(|(w, _)| w.eq_ignore_ascii_case(name));
            let show = match known {
                Some((_, show)) => show.clone(),
                None => {
                    if let On::Prim(prim) = on {
                        let published = scene
                            .path_text(prim)
                            .ok()
                            .and_then(|p| scene.path_id(&format!("{p}.{name}")).ok());
                        let found = readable(scene, prim, name).is_some()
                            || published.is_some_and(|id| scene.published_values(id).is_some());
                        if !found {
                            let path = scene.path_text(prim).unwrap_or_default();
                            return Err(format!("{path} has no attribute {name}. list_controls or get_prim names them."));
                        }
                    }
                    Shows::Value(name.to_string())
                }
            };
            if !shows.contains(&show) {
                shows.push(show);
            }
        }
        let readout = Readout {
            title: title.clone(),
            on,
            shows,
            color: color(given, theme::ACTIVE)?,
            trail: Vec::new(),
            speed: None,
            was: None,
            lines: Vec::new(),
        };
        let count = readout.shows.len();
        if let Some(old) = self.readouts.iter_mut().find(|r| r.title == title) {
            *old = readout;
            return Ok(format!(
                "Changed the readout {title} ({count} things, live)"
            ));
        }
        if self.readouts.len() >= MOST_READOUTS {
            return Err(format!(
                "{MOST_READOUTS} readouts are out already: {}. Close one first.",
                self.titles()
            ));
        }
        self.readouts.push(readout);
        Ok(format!(
            "Put the readout {title} at the prim ({count} things, made again every frame)"
        ))
    }

    /// Takes away the gizmo or readout with a title. Returns whether there
    /// was one.
    pub fn close(&mut self, title: &str) -> bool {
        let before = self.gizmos.len() + self.readouts.len();
        self.gizmos.retain(|g| !g.title.eq_ignore_ascii_case(title));
        self.readouts
            .retain(|r| !r.title.eq_ignore_ascii_case(title));
        self.grip = None;
        self.drawn.clear();
        self.gizmos.len() + self.readouts.len() < before
    }

    /// Takes them all away: they are about another stage's prims.
    pub fn clear(&mut self) {
        self.gizmos.clear();
        self.readouts.clear();
        self.drawn.clear();
        self.grip = None;
    }

    /// How many gizmos and readouts there are.
    pub fn counts(&self) -> (usize, usize) {
        (self.gizmos.len(), self.readouts.len())
    }

    /// Their titles.
    pub fn titles(&self) -> String {
        let gizmos = self.gizmos.iter().map(|g| g.title.as_str());
        let readouts = self.readouts.iter().map(|r| r.title.as_str());
        gizmos.chain(readouts).collect::<Vec<_>>().join(", ")
    }

    /// What each is, and what each readout said last, for the assistant.
    pub fn describe(&self, scene: &dyn Scene) -> String {
        let mut out = String::new();
        for gizmo in &self.gizmos {
            out += &format!(
                "Gizmo {}: {}\n",
                gizmo.title,
                self.gizmo_words(scene, gizmo)
            );
        }
        for readout in &self.readouts {
            out += &format!("Readout {}: {}\n", readout.title, readout.lines.join("; "));
        }
        out
    }

    /// Finds again what the gizmos on the selection drive.
    pub fn follow(&mut self, ctx: &mut ToolContext<'_>) {
        let lead = ctx.session.selection.lead();
        if self.found == Some(lead) {
            return;
        }
        self.found = Some(lead);
        for gizmo in &mut self.gizmos {
            let driven = &mut gizmo.driven;
            if driven.on != On::Selected {
                continue;
            }
            let path = lead.and_then(|p| ctx.scene.path_text(p).ok());
            let full = path.map(|p| format!("{p}.{}", driven.name));
            let (id, component) = match full {
                None => (PathId::INVALID, None),
                Some(full) => match settable(ctx.scene, &full, 1) {
                    Ok(id) => (id, None),
                    Err(_) if gizmo.shape == Shape::Arrow => {
                        let index = gizmo.axis.iter().position(|v| *v != 0.0);
                        match settable(ctx.scene, &full, 3) {
                            Ok(id) => (id, index),
                            Err(_) => (PathId::INVALID, None),
                        }
                    }
                    Err(_) => (PathId::INVALID, None),
                },
            };
            driven.id = id;
            driven.component = component;
        }
    }

    /// The value a gizmo drives now, and the whole of it.
    fn value(scene: &mut dyn Scene, driven: &Driven) -> Option<(f64, Vec<f64>)> {
        if !driven.id.is_valid() {
            return None;
        }
        let all = current(scene, driven.id)?;
        let one = *all.get(driven.component.unwrap_or(0))?;
        Some((one, all))
    }

    /// Takes a press or a drag on a gizmo. Returns whether it did.
    pub fn gesture(&mut self, ctx: &mut ToolContext<'_>, gesture: &Gesture) -> Result<bool> {
        match gesture {
            Gesture::DragBegin { point, .. } => {
                let at = point.position;
                let hit = self
                    .drawn
                    .iter()
                    .enumerate()
                    .find_map(|(i, d)| d.as_ref().filter(|d| d.near(at)).map(|_| i));
                let Some(index) = hit else {
                    return Ok(false);
                };
                let gizmo = &self.gizmos[index];
                let Some((value, from)) = Self::value(ctx.scene, &gizmo.driven) else {
                    ctx.session.said = Some(match gizmo.driven.on {
                        On::Selected => {
                            format!("Select a prim that has {} first.", gizmo.driven.name)
                        }
                        On::Prim(_) => format!("{} has no value to drive.", gizmo.title),
                    });
                    return Ok(true);
                };
                let angle = match &self.drawn[index] {
                    Some(Drawn::Ring { centre, .. }) => (at.y - centre.y).atan2(at.x - centre.x),
                    _ => 0.0,
                };
                self.grip = Some(Grip {
                    gizmo: index,
                    start: at,
                    from,
                    turned: 0.0,
                    angle,
                    value,
                });
                Ok(true)
            }
            Gesture::Drag { point, .. } | Gesture::DragEnd { point, .. } => {
                let Some(mut grip) = self.grip.take() else {
                    return Ok(false);
                };
                let over = matches!(gesture, Gesture::DragEnd { .. });
                let (Some(gizmo), Some(Some(drawn))) =
                    (self.gizmos.get(grip.gizmo), self.drawn.get(grip.gizmo))
                else {
                    return Ok(true);
                };
                let at = point.position;
                let start = grip.from[gizmo.driven.component.unwrap_or(0)];
                let moved = match drawn {
                    Drawn::Arrow { from, to, units } => {
                        let (dx, dy) = (to.x - from.x, to.y - from.y);
                        let long = (dx * dx + dy * dy).sqrt().max(1.0);
                        let along =
                            ((at.x - grip.start.x) * dx + (at.y - grip.start.y) * dy) / long;
                        f64::from(along) * units
                    }
                    Drawn::Dot { units, .. } => f64::from(grip.start.y - at.y) * units,
                    Drawn::Ring { centre, toward, .. } => {
                        let angle = (at.y - centre.y).atan2(at.x - centre.x);
                        let mut step = angle - grip.angle;
                        if step > std::f32::consts::PI {
                            step -= std::f32::consts::TAU;
                        } else if step < -std::f32::consts::PI {
                            step += std::f32::consts::TAU;
                        }
                        grip.angle = angle;
                        // On screen y runs down, so a turn the right hand
                        // makes about an axis at the camera reads negative.
                        let sign = if *toward { -1.0 } else { 1.0 };
                        grip.turned += f64::from(step).to_degrees() * sign;
                        grip.turned
                    }
                };
                let mut value = start + moved * gizmo.per;
                if let Some(low) = gizmo.low {
                    value = value.max(low);
                }
                if let Some(high) = gizmo.high {
                    value = value.min(high);
                }
                grip.value = value;
                let mut values = grip.from.clone();
                values[gizmo.driven.component.unwrap_or(0)] = value;
                let sets = [(gizmo.driven.id, values)];
                // The preview stays until the stage holds the value.
                tolerate_unavailable(ctx.scene.set_overrides(&sets))?;
                if over {
                    let label = format!("Drag {}", gizmo.title);
                    let time = write_time(ctx.session);
                    let commands = sets
                        .iter()
                        .map(|(attribute, values)| Command::SetValues {
                            attribute: *attribute,
                            time,
                            values: values.clone(),
                        })
                        .collect();
                    ctx.session.commit(Transaction { label, commands }, true);
                } else {
                    self.grip = Some(grip);
                }
                Ok(true)
            }
            Gesture::Cancel => {
                if self.grip.take().is_some() {
                    tolerate_unavailable(ctx.scene.set_overrides(&[]))?;
                    return Ok(true);
                }
                Ok(false)
            }
            Gesture::Tap { position, .. } => {
                Ok(self.drawn.iter().flatten().any(|d| d.near(*position)))
            }
            _ => Ok(false),
        }
    }

    /// Where a gizmo is, for a script: `gizmo:TITLE`, or `gizmo:1` for the
    /// first, whatever the model called it.
    pub fn target(&self, what: &str) -> Option<Rect> {
        let title = what.strip_prefix("gizmo:")?;
        let counted = title.parse::<usize>().ok().and_then(|n| n.checked_sub(1));
        let index = self
            .gizmos
            .iter()
            .position(|g| g.title == title)
            .or(counted)?;
        let at = match self.drawn.get(index)?.as_ref()? {
            Drawn::Arrow { from, to, .. } => lerp(*from, *to, 0.8),
            Drawn::Ring { points, .. } => *points.first()?,
            Drawn::Dot { at, .. } => *at,
        };
        Some(Rect::from_xywh(at.x - 2.0, at.y - 2.0, 4.0, 4.0))
    }

    /// One line for `--script`.
    pub fn describe_short(&self) -> String {
        let held = self
            .grip
            .as_ref()
            .map_or("none".to_string(), |g| format!("{:.3}", g.value));
        format!(
            "gizmos={} readouts={} dragging={held}",
            self.gizmos.len(),
            self.readouts.len()
        )
    }

    /// Draws them, and returns where presses are theirs.
    pub fn draw(
        &mut self,
        list: &mut DrawList,
        scene: &mut dyn Scene,
        session: &Session,
        view: &ViewState,
    ) -> Vec<Rect> {
        let mut claims = Vec::new();
        let mut placed = Vec::new();
        self.drawn = vec![None; self.gizmos.len()];
        for (i, gizmo) in self.gizmos.iter().enumerate() {
            let Some(prim) = gizmo.at.prim(session) else {
                continue;
            };
            let Some(centre) = anchor(scene, view, prim) else {
                continue;
            };
            let Some(c) = view.project(centre) else {
                continue;
            };
            let held = self.grip.as_ref().is_some_and(|g| g.gizmo == i);
            let colour = if held { theme::TEXT } else { gizmo.color };
            let units = view.units_per_pixel(centre);
            let value = Self::value(scene, &gizmo.driven).map(|(v, _)| v);
            let text = match value {
                Some(v) => format!("{} {v:.3}", gizmo.title),
                None => format!("{} (select a prim that has it)", gizmo.title),
            };
            let drawn = match gizmo.shape {
                Shape::Arrow => {
                    let point = |d: f64| {
                        view.project(math::add(centre, math::scaled(gizmo.axis, d * units)))
                    };
                    let (Some(from), Some(to)) = (point(ARROW.0), point(ARROW.1)) else {
                        continue;
                    };
                    let long = f64::from(from.distance(to)).max(10.0);
                    let drawn = Drawn::Arrow {
                        from,
                        to,
                        units: (ARROW.1 - ARROW.0) * units / long,
                    };
                    list.polyline(
                        &[from, to],
                        if held { 4.0 } else { 3.0 },
                        colour,
                        layers::HANDLES,
                    );
                    // A head along the arrow as the screen shows it.
                    let (dx, dy) = (to.x - from.x, to.y - from.y);
                    let n = (dx * dx + dy * dy).sqrt().max(1.0);
                    let (ux, uy) = (dx / n, dy / n);
                    let head = [
                        Vec2::new(to.x + ux * 12.0, to.y + uy * 12.0),
                        Vec2::new(to.x - uy * 7.0, to.y + ux * 7.0),
                        Vec2::new(to.x + uy * 7.0, to.y - ux * 7.0),
                    ];
                    list.polygon(&head, colour, theme::NONE, layers::HANDLES);
                    let at = Vec2::new(to.x + ux * 16.0 + 6.0, to.y + uy * 16.0 - SIZE * 0.5);
                    label(list, &mut placed, at, &text, colour);
                    drawn
                }
                Shape::Ring => {
                    // Two axes square to the ring's.
                    let other = if gizmo.axis[1].abs() > 0.9 {
                        [1.0, 0.0, 0.0]
                    } else {
                        [0.0, 1.0, 0.0]
                    };
                    let u = math::normalize(math::cross(gizmo.axis, other));
                    let v = math::cross(gizmo.axis, u);
                    let radius = RING * units;
                    let points: Vec<Vec2> = (0..=48)
                        .filter_map(|k| {
                            let a = f64::from(k) / 48.0 * std::f64::consts::TAU;
                            let p = math::add(
                                centre,
                                math::add(
                                    math::scaled(u, a.cos() * radius),
                                    math::scaled(v, a.sin() * radius),
                                ),
                            );
                            view.project(p)
                        })
                        .collect();
                    if points.len() < 2 {
                        continue;
                    }
                    list.polyline(
                        &points,
                        if held { 4.0 } else { 3.0 },
                        colour,
                        layers::HANDLES,
                    );
                    let top = points
                        .iter()
                        .copied()
                        .min_by(|a, b| a.y.total_cmp(&b.y))
                        .unwrap_or(c);
                    label(
                        list,
                        &mut placed,
                        Vec2::new(top.x + 8.0, top.y - SIZE - 6.0),
                        &text,
                        colour,
                    );
                    let toward = math::dot(gizmo.axis, math::sub(view.eye(), centre)) > 0.0;
                    Drawn::Ring {
                        centre: c,
                        points,
                        toward,
                    }
                }
                Shape::Dot => {
                    list.disc(c, if held { 9.0 } else { 7.0 }, colour, layers::HANDLES);
                    label(
                        list,
                        &mut placed,
                        Vec2::new(c.x + 12.0, c.y - SIZE * 0.5),
                        &text,
                        colour,
                    );
                    Drawn::Dot { at: c, units }
                }
            };
            claims.extend(drawn.claims());
            self.drawn[i] = Some(drawn);
        }
        for readout in &mut self.readouts {
            readout.draw(list, scene, session, view);
        }
        claims
    }
}

/// A line of text on a dark plate, so it reads over any scene.
fn overlap(a: &Rect, b: &Rect) -> bool {
    a.min.x < b.max.x && b.min.x < a.max.x && a.min.y < b.max.y && b.min.y < a.max.y
}

/// Moved down out of the way of the labels already `placed`.
fn label(list: &mut DrawList, placed: &mut Vec<Rect>, at: Vec2, text: &str, colour: Rgba) {
    let width = font::width(text, SIZE);
    let mut plate = Rect::from_xywh(at.x - 4.0, at.y - 2.0, width + 8.0, SIZE + 5.0);
    while let Some(under) = placed.iter().find(|p| overlap(p, &plate)) {
        plate = Rect::from_xywh(
            plate.min.x,
            under.max.y + 2.0,
            plate.width(),
            plate.height(),
        );
    }
    placed.push(plate);
    list.rect(plate, 4.0, PLATE, theme::NONE, layers::HANDLES);
    let at = Vec2::new(plate.min.x + 4.0, plate.min.y + 2.0);
    list.text(at, SIZE, colour, text, layers::HANDLES);
}

impl Readout {
    fn draw(
        &mut self,
        list: &mut DrawList,
        scene: &mut dyn Scene,
        session: &Session,
        view: &ViewState,
    ) {
        self.lines.clear();
        let Some(prim) = self.on.prim(session) else {
            self.lines.push("nothing selected".into());
            return;
        };
        if self.was != Some(prim) {
            self.was = Some(prim);
            self.trail.clear();
            self.speed = None;
        }
        let centre = anchor(scene, view, prim);
        let time = session.time();
        if let Some(p) = centre {
            match self.trail.last() {
                Some((t, q)) if *t != time => {
                    let frames = (time - t).abs().max(1e-9);
                    self.speed = Some(math::length(math::sub(p, *q)) / frames);
                    self.trail.push((time, p));
                }
                None => self.trail.push((time, p)),
                _ => {}
            }
            if self.trail.len() > TRAIL {
                self.trail.remove(0);
            }
        }
        let path = scene.path_text(prim).unwrap_or_default();
        let name = path.rsplit('/').next().unwrap_or(&path).to_string();
        let mut lines = vec![format!("{} - {name}", self.title)];
        let world = view.world.get(&prim).copied();
        for show in self.shows.clone() {
            match show {
                Shows::Value(attribute) => {
                    let found = readable(scene, prim, &attribute);
                    let mut value = match &found {
                        Some((_, Some(channel))) => reading(scene, prim, channel),
                        Some((id, None)) => current(scene, *id),
                        None => None,
                    };
                    if value.is_none() {
                        let id = scene.path_id(&format!("{path}.{attribute}")).ok();
                        value = id.and_then(|id| scene.published_values(id));
                    }
                    let unit = found.and_then(|(_, c)| c).map(|c| c.unit);
                    let unit = unit.filter(|u| !u.is_empty());
                    let unit = unit.map_or(String::new(), |u| format!(" {u}"));
                    lines.push(match value {
                        Some(v) => format!("{attribute} {}{unit}", numbers_text(&v)),
                        None => format!("{attribute} -"),
                    });
                }
                Shows::Channels => {
                    let channels = scene.channels(prim);
                    let mut shown = 0;
                    for channel in channels.iter().filter(|c| !c.config) {
                        if shown == MOST_CHANNELS {
                            lines.push(format!("... {} more", channels.len() - shown));
                            break;
                        }
                        if let Some(v) = reading(scene, prim, channel) {
                            let short = channel.name.rsplit(':').next().unwrap_or(&channel.name);
                            let driven = if channel.driven { " (rig)" } else { "" };
                            lines.push(format!("{short} {}{driven}", numbers_text(&v)));
                            shown += 1;
                        }
                    }
                    if shown == 0 {
                        lines.push("no channels".into());
                    }
                }
                Shows::Position => lines.push(match centre {
                    Some(p) => format!("position {:.3} {:.3} {:.3}", p[0], p[1], p[2]),
                    None => "position -".into(),
                }),
                Shows::Speed => lines.push(match self.speed {
                    Some(s) => format!("speed {s:.3} per frame"),
                    None => "speed - (play or scrub)".into(),
                }),
                Shows::Cache => {
                    let frame = time.round();
                    let state = scene
                        .frame_states(TimeRange {
                            start: frame,
                            end: frame,
                            fps: session.range.fps,
                        })
                        .first()
                        .copied();
                    lines.push(format!(
                        "frame {frame} {}",
                        match state {
                            Some(FrameState::Cached) => "cached",
                            Some(FrameState::Pending) => "evaluating",
                            Some(FrameState::Stale) => "stale",
                            Some(FrameState::Empty) | None => "not evaluated",
                        }
                    ));
                }
                Shows::Timing => {
                    let rig = rig_of(scene, prim);
                    let report = rig.and_then(|rig| scene.last_profile(rig));
                    lines.push(match (rig, report) {
                        (None, _) => "timing - (not in a rig)".into(),
                        (Some(_), None) => "timing - (run the profiler)".into(),
                        (Some(_), Some(r)) => format!(
                            "eval {:.2} ms, scrub {:.2} ms, {} ops",
                            r.replay.median_ms, r.scrub.median_ms, r.op_count
                        ),
                    });
                }
                Shows::Axes => {
                    if let (Some(m), Some(p)) = (world, centre) {
                        let units = view.units_per_pixel(p) * 50.0;
                        for (k, colour) in AXES.iter().enumerate() {
                            let end = math::add(
                                p,
                                math::scaled(math::normalize(math::axis(&m, k)), units),
                            );
                            if let (Some(a), Some(b)) = (view.project(p), view.project(end)) {
                                list.polyline(&[a, b], 2.0, *colour, layers::HANDLES);
                            }
                        }
                    }
                }
                Shows::Box => {
                    if let Some((lo, hi)) = bounds(scene, prim) {
                        let corner = |i: usize| {
                            [
                                if i & 1 == 0 { lo[0] } else { hi[0] },
                                if i & 2 == 0 { lo[1] } else { hi[1] },
                                if i & 4 == 0 { lo[2] } else { hi[2] },
                            ]
                        };
                        for a in 0..8usize {
                            for bit in [1, 2, 4] {
                                let b = a | bit;
                                if b == a {
                                    continue;
                                }
                                if let (Some(p), Some(q)) =
                                    (view.project(corner(a)), view.project(corner(b)))
                                {
                                    list.polyline(&[p, q], 1.5, self.color, layers::HANDLES);
                                }
                            }
                        }
                        let size = math::sub(hi, lo);
                        lines.push(format!("box {:.3} {:.3} {:.3}", size[0], size[1], size[2]));
                    }
                }
                Shows::Trail => {
                    let points: Vec<Vec2> = self
                        .trail
                        .iter()
                        .filter_map(|(_, p)| view.project(*p))
                        .collect();
                    if points.len() > 1 {
                        list.polyline(&points, 2.0, self.color, layers::HANDLES);
                    }
                }
            }
        }
        if let Some(c) = centre.and_then(|p| view.project(p)) {
            list.disc(c, 3.5, self.color, layers::HANDLES);
            let at = Vec2::new(c.x + 18.0, c.y - 18.0 - SIZE * lines.len() as f32);
            let wide = lines
                .iter()
                .map(|l| font::width(l, SIZE))
                .fold(0.0, f32::max);
            let plate = Rect::from_xywh(
                at.x - 6.0,
                at.y - 4.0,
                wide + 12.0,
                (SIZE + 3.0) * lines.len() as f32 + 6.0,
            );
            list.polyline(
                &[c, Vec2::new(plate.min.x, plate.max.y)],
                1.0,
                self.color,
                layers::HANDLES,
            );
            list.rect(plate, 5.0, PLATE, self.color, layers::HANDLES);
            for (k, line) in lines.iter().enumerate() {
                let colour = if k == 0 { self.color } else { theme::TEXT };
                let y = at.y + (SIZE + 3.0) * k as f32;
                list.text(Vec2::new(at.x, y), SIZE, colour, line, layers::HANDLES);
            }
        }
        self.lines = lines;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ovrig_core::SelectMode;
    use ovrig_input::StrokePoint;
    use ovrig_scene::NullScene;
    use ovrig_types::{Buttons, Modifiers, PointerDevice};
    use ovrig_viewport::OrbitCamera;
    use std::collections::HashMap;

    const HAND: &str = "/Rig/Arm_L/hand_ctl";

    struct Bench {
        handles: Handles,
        scene: NullScene,
        session: Session,
        view: ViewState,
        hand: PathId,
    }

    impl Bench {
        fn new() -> Bench {
            let mut scene = NullScene::new();
            let mut session = Session::new(scene.time_range());
            session.workspace = "animate";
            let hand = scene.path_id(HAND).unwrap();
            let world = scene.control_frame(hand).unwrap().world;
            let mut camera = OrbitCamera::default();
            camera.frame_points(&[math::translation(&world)]);
            camera.distance = 10.0;
            let view = ViewState {
                camera: camera.camera(),
                rect: Rect::from_xywh(0.0, 0.0, 800.0, 600.0),
                world: HashMap::from([(hand, world)]),
            };
            Bench {
                handles: Handles::default(),
                scene,
                session,
                view,
                hand,
            }
        }

        fn ctx<R>(&mut self, act: impl FnOnce(&mut Handles, &mut ToolContext<'_>) -> R) -> R {
            let mut ctx = ToolContext {
                session: &mut self.session,
                scene: &mut self.scene,
                view: &self.view,
            };
            act(&mut self.handles, &mut ctx)
        }

        fn gizmo(&mut self, given: &str) -> Said<String> {
            let given = Json::parse(&given.replace("HAND", HAND)).unwrap();
            self.ctx(|h, ctx| h.build_gizmo(ctx, &given))
        }

        fn readout(&mut self, given: &str) -> Said<String> {
            let given = Json::parse(&given.replace("HAND", HAND)).unwrap();
            self.ctx(|h, ctx| h.build_readout(ctx, &given))
        }

        fn draw(&mut self) -> (DrawList, Vec<Rect>) {
            let mut list = DrawList::default();
            let claims = self
                .handles
                .draw(&mut list, &mut self.scene, &self.session, &self.view);
            (list, claims)
        }

        fn send(&mut self, gesture: Gesture) -> bool {
            self.ctx(|h, ctx| {
                h.follow(ctx);
                h.gesture(ctx, &gesture).unwrap()
            })
        }

        /// A pen drawn from `from` to `to`; whether the gizmos took it.
        fn drag(&mut self, from: Vec2, to: Vec2) -> bool {
            let point = |at: Vec2| StrokePoint {
                position: at,
                pressure: 1.0,
                tilt: Vec2::new(0.0, 0.0),
                contact_size: 1.0,
                time: 0.0,
            };
            let device = PointerDevice::Pen;
            let taken = self.send(Gesture::DragBegin {
                device,
                point: point(from),
                modifiers: Modifiers::default(),
                buttons: Buttons::default(),
            });
            self.send(Gesture::Drag {
                device,
                point: point(lerp(from, to, 0.5)),
            });
            if taken {
                assert!(
                    self.session.outbox.is_empty(),
                    "nothing is written while it drags"
                );
            }
            self.send(Gesture::DragEnd {
                device,
                point: point(to),
            });
            taken
        }

        fn written(&mut self) -> Vec<f64> {
            let commit = self.session.outbox.pop().expect("a change");
            assert!(self.session.outbox.is_empty(), "one step");
            match &commit.transaction.commands[..] {
                [Command::SetValues { values, .. }] => values.clone(),
                other => panic!("{other:?}"),
            }
        }

        fn at(&self, title: &str) -> Vec2 {
            let r = self.handles.target(&format!("gizmo:{title}")).unwrap();
            Vec2::new((r.min.x + r.max.x) / 2.0, (r.min.y + r.max.y) / 2.0)
        }
    }

    #[test]
    fn an_arrow_drives_an_avar_with_a_preview_and_one_undo_step() {
        let mut bench = Bench::new();
        let said = bench
            .gizmo(r#"{"title":"Lift","path":"HAND","name":"ty","axis":"y","max":3}"#)
            .unwrap();
        assert!(said.contains("an arrow along y"), "{said}");
        let (list, claims) = bench.draw();
        assert!(!claims.is_empty() && !list.prims.is_empty());
        assert!(list.text.contains("Lift"));
        // Up the screen is up the arrow: the value goes up, and is held to
        // its most.
        let from = bench.at("Lift");
        assert!(bench.drag(from, Vec2::new(from.x, from.y - 40.0)));
        let lifted = bench.written()[0];
        assert!(lifted > 0.0 && lifted <= 3.0, "{lifted}");
        assert!(bench.drag(from, Vec2::new(from.x, from.y - 4000.0)));
        assert_eq!(bench.written(), [3.0]);
        // Off the gizmo the scene has the press.
        assert!(!bench.drag(Vec2::new(5.0, 5.0), Vec2::new(50.0, 50.0)));
        assert!(bench.session.outbox.is_empty());
    }

    #[test]
    fn a_ring_turns_and_a_dot_drags_up_and_a_vector_takes_a_component() {
        let mut bench = Bench::new();
        bench
            .gizmo(r#"{"title":"Twist","path":"HAND","name":"rz","shape":"ring","axis":"z"}"#)
            .unwrap();
        bench
            .gizmo(
                r#"{"title":"Pull","path":"HAND","name":"tx","shape":"dot","per":2,"at":"HAND"}"#,
            )
            .unwrap();
        bench.draw();
        // A quarter turn about the ring's middle.
        let Some(Drawn::Ring { centre, points, .. }) = bench.handles.drawn[0].clone() else {
            panic!("no ring");
        };
        let start = points[0];
        let radius = centre.distance(start);
        let angle = (start.y - centre.y).atan2(start.x - centre.x);
        let quarter = angle + std::f32::consts::FRAC_PI_2;
        let to = Vec2::new(
            centre.x + radius * quarter.cos(),
            centre.y + radius * quarter.sin(),
        );
        assert!(bench.drag(start, to));
        let turned = bench.written()[0];
        assert!((turned.abs() - 90.0).abs() < 10.0, "{turned}");
        // The dot, up the screen, twice as fast as it is dragged.
        bench.draw();
        let dot = bench.at("Pull");
        assert!(bench.drag(dot, Vec2::new(dot.x, dot.y - 30.0)));
        assert!(bench.written()[0] > 0.0);
        // Two of the same title is one, changed.
        let said = bench
            .gizmo(r#"{"title":"Pull","path":"HAND","name":"ty","shape":"dot"}"#)
            .unwrap();
        assert!(said.starts_with("Changed"));
        assert_eq!(bench.handles.counts(), (2, 0));
        assert!(bench.handles.close("pull"));
        assert_eq!(bench.handles.counts(), (1, 0));
    }

    #[test]
    fn a_gizmo_on_the_selection_follows_it() {
        let mut bench = Bench::new();
        bench
            .gizmo(r#"{"title":"Lift","path":"selected","name":"ty"}"#)
            .unwrap();
        let (_, claims) = bench.draw();
        assert!(claims.is_empty(), "nothing selected, nothing drawn");
        let hand = bench.hand;
        bench.session.selection.apply(SelectMode::Replace, &[hand]);
        bench.draw();
        let from = bench.at("Lift");
        assert!(bench.drag(from, Vec2::new(from.x, from.y - 40.0)));
        assert!(bench.written()[0] > 0.0);
    }

    #[test]
    fn what_cannot_work_is_not_built() {
        let mut bench = Bench::new();
        for given in [
            r#"{"title":"A","path":"app","name":"time.frame"}"#,
            r#"{"title":"A","path":"HAND","name":"nothing"}"#,
            r#"{"title":"A","path":"HAND","name":"ty","shape":"cube"}"#,
            r#"{"title":"A","path":"HAND","name":"ty","axis":"w"}"#,
            r#"{"title":"A","path":"HAND","name":"ty","min":2,"max":1}"#,
            r#"{"title":"A","path":"/Nowhere","name":"ty"}"#,
        ] {
            assert!(bench.gizmo(given).is_err(), "{given}");
        }
        assert!(bench
            .readout(r#"{"title":"R","path":"HAND","show":["nothing"]}"#)
            .is_err());
        assert!(bench.readout(r#"{"title":"R","path":"HAND"}"#).is_err());
        assert_eq!(bench.handles.counts(), (0, 0));
    }

    #[test]
    fn a_readout_shows_runtime_values_and_draws_where_the_prim_has_been() {
        let mut bench = Bench::new();
        let said = bench
            .readout(r#"{"title":"Hand","path":"HAND","show":"ty, position, speed, channels, cache, timing, axes, trail"}"#)
            .unwrap();
        assert!(said.contains("8 things"), "{said}");
        let (list, claims) = bench.draw();
        assert!(claims.is_empty(), "a readout takes no presses");
        let said = bench.handles.describe(&bench.scene);
        for word in ["ty 0.000", "position", "speed -", "frame", "timing"] {
            assert!(said.contains(word), "{word}: {said}");
        }
        assert!(list.text.contains("Hand - hand_ctl"));
        // It is made again each frame: the value as it is now, previews
        // too, and how fast the prim went.
        let ty = bench.scene.path_id(&format!("{HAND}.avars:ty")).unwrap();
        bench.scene.set_overrides(&[(ty, vec![2.5])]).unwrap();
        let hand = bench.hand;
        let moved = math::translate([0.0, 2.5, 0.0]);
        bench.session.set_time(bench.session.time() + 1.0);
        bench
            .view
            .world
            .insert(hand, math::mul(&moved, &bench.view.world[&hand]));
        bench.draw();
        let said = bench.handles.describe(&bench.scene);
        assert!(said.contains("ty 2.500"), "{said}");
        assert!(said.contains("speed 2.500 per frame"), "{said}");
        assert!(bench.handles.close("Hand"));
    }
}
