//! Shape editor.
//!
//! Pose-space deformation is invisible until it goes wrong. A corrective
//! either fires or it does not, and when it does not the question is always
//! the same: is the driver not moving, is the interpolator not resolving,
//! or is the shape not bound? The shape editor answers it at a glance by
//! listing every pose interpolator with its poses, each pose's live weight,
//! the corrective it drives and its switch. It reads them through
//! [`Scene::pose_interpolators`] and [`Scene::interpolator_poses`], and the
//! weights through [`Scene::published_values`]: the numbers the rig handed
//! its blend channels this evaluation, not the authored defaults.
//!
//! In the Rig workspace the list sits at the top right of the viewport,
//! under a line that counts interpolators, poses, the poses driving a
//! corrective, those firing and the interpolators switched off. A tap on
//! an interpolator opens or closes it and selects its driver joint; a tap
//! on a pose selects the driver too. A tap on a row's switch turns the
//! interpolator or pose on or off (`inputs:enabled`) as one undo step; a
//! big rig takes seconds to be built again, and the app says "Working…"
//! until it has been.
//!
//! Go, on a pose's row, takes the rig to that pose, so that its corrective
//! fires: the controls the pose was recorded on (`rigExec:poseControls`)
//! are set to what they were then (`rigExec:poseControlValues`), the
//! controls only the interpolator's other poses move go back to rest, and
//! what was set is selected, all as one undo step. The neutral's Go puts
//! every one of them back to rest. A pose with nothing recorded says so.
//!
//! Find filters the list as you type: every word has to appear, in any
//! order and any case, in an interpolator's name, a pose's name or its
//! corrective, and an interpolator whose own name matches keeps all its
//! poses. Firing keeps only the poses carrying weight; the neutral is never
//! counted, because at rest every interpolator's neutral weighs 1. A drag
//! on the list or the wheel over it scrolls it. The marking menu's Shapes
//! ring holds the same and hides the list.
//!
//! A blend shape operator's rows on the marking menu's list, Edit shapes
//! and Firing poses, open the list about that operator: its own shapes
//! (`rigExec:blendInputs`) first, each a dial that shows the shape while
//! it is dragged and sets its weight as one undo step, or as a key when
//! the weight is keyed; then only the poses that drive one of them, under
//! their interpolators. A shape a pose drives shows its weight and does
//! not drag: a drag says which pose sets it, and its Go goes there. A chip beside Firing names the operator and goes back to
//! every interpolator when tapped.
//!
//! The pose readers are drawn in the viewport at each driver ([`pose_readers`]):
//! a cone for each swing pose, a fan for each twist pose and the driver
//! where it points now, brighter the more weight a pose carries. They
//! follow the selection and the open rows by default; the Shapes ring
//! switches them to firing interpolators, all or none, and they stay on
//! while the list is hidden.
//!
//! Replaces: shapeEditorModel, shapeEditorUI, shapeEditorUsdview, poseReaderModel, poseReaderOverlay.

pub mod pose_readers;

pub use pose_readers::Readers;

use crate::dock::{self, Dock, Wants};
use crate::{avar, picker, Tool, ToolContext, ToolInfo};
use ovrig_core::{Command, SelectMode, Session, Transaction, WORKING};
use ovrig_input::{Gesture, TextInput};
use ovrig_overlay::{layers, theme, FieldHit, MenuItem, TextField, TextOutcome};
use ovrig_scene::Scene;
use ovrig_types::draw::DrawList;
use ovrig_types::{
    font, Error, PathId, Pose, PoseInterpolator, PoseReader, Rect, Result, Rgba, Status, Vec2,
};
use ovrig_viewport::{ViewState, Viewport};
use std::collections::HashSet;

/// The tool's catalogue entry.
pub const INFO: ToolInfo = ToolInfo {
    id: "shape_editor",
    name: "Shape editor",
    workspaces: &["rig.rig"],
    surface: "Pose interpolators with live weights at the top right of the viewport; a Shapes ring on the marking menu",
    milestone: 4,
    replaces:
        "shapeEditorModel, shapeEditorUI, shapeEditorUsdview, poseReaderModel, poseReaderOverlay",
};

/// The tool.
pub fn tool() -> Box<dyn Tool> {
    Box::new(ShapeEditor::default())
}

/// Height of one row, in pixels.
pub const ROW: f32 = 22.0;
/// Width of the panel, in pixels.
pub const WIDTH: f32 = 392.0;
/// Gap between the panel and the viewport's edges, in pixels.
pub const MARGIN: f32 = 16.0;
/// Most list rows shown at once; a drag scrolls the rest.
pub const ROWS: usize = 16;
/// A weight below this reads as not firing: it is the least that shows as
/// more than 0.000, so nothing listed as firing reads as nothing.
pub const LIVE: f64 = 5e-4;

const LAYER: u32 = layers::HUD;
const SWITCH_X: f32 = WIDTH - 30.0;
const SWITCH: f32 = 22.0;
/// Where a row's Go starts, and how wide it is.
const GO_X: f32 = SWITCH_X - 34.0;
const GO: f32 = 28.0;
const BAR_X: f32 = 172.0;
const BAR_WIDTH: f32 = 44.0;
/// Width of a shape's dial: the drag that takes it from 0 to 1.
const DIAL_WIDTH: f32 = 108.0;
const TARGET_X: f32 = 250.0;
/// Room left above the panel for the edit-layer badge in the same corner.
const BADGE: f32 = 48.0;
/// Where an interpolator row's driver starts.
const NOTE_X: f32 = TARGET_X - 40.0;
const FIND_WIDTH: f32 = 200.0;
/// The find box's width beside an operator's chip, whose name needs the
/// room more.
const FIND_NARROW: f32 = 96.0;
/// Poses on a stage from which building its rig again is worth a word.
const MANY_POSES: usize = 60;
const DIM: Rgba = Rgba::new(0.55, 0.56, 0.6, 1.0);
const BAR: Rgba = Rgba::new(1.0, 1.0, 1.0, 0.12);
const ON: Rgba = Rgba::new(0.35, 0.8, 0.55, 0.85);
const WEIGHT: Rgba = Rgba::new(0.95, 0.62, 0.18, 0.9);

/// True when `text` survives a find box holding `query`: every word of the
/// query appears in it, in any order and any case. An empty query keeps
/// everything.
pub fn matches(text: &str, query: &str) -> bool {
    let hay = text.to_lowercase();
    query
        .split_whitespace()
        .all(|word| hay.contains(&word.to_lowercase()))
}

/// The last part of a prim's path.
fn name_of(scene: &dyn Scene, prim: PathId) -> String {
    if prim == PathId::INVALID {
        return String::new();
    }
    let path = scene.path_text(prim).unwrap_or_default();
    path.rsplit('/').next().unwrap_or_default().to_string()
}

/// A pose as listed: what the scene says, its names and its live weight.
#[derive(Clone, Debug)]
pub struct PoseRow {
    /// The pose.
    pub pose: Pose,
    /// Its prim's name.
    pub name: String,
    /// The corrective's channel it drives, by name, or empty.
    pub target: String,
    /// Its published weight, 0 when the rig published none.
    pub weight: f64,
    /// The control attributes it was recorded on, each with its value then.
    pub controls: Vec<(PathId, f64)>,
}

impl PoseRow {
    /// A pose other than the neutral carrying weight.
    pub fn firing(&self) -> bool {
        !self.pose.neutral && self.weight.abs() >= LIVE
    }
}

/// An interpolator as listed, with its poses.
#[derive(Clone, Debug)]
pub struct Entry {
    /// The interpolator.
    pub interpolator: PoseInterpolator,
    /// Its prim's name.
    pub name: String,
    /// Its driver's name, or empty.
    pub driver: String,
    /// Its poses, the neutral first.
    pub poses: Vec<PoseRow>,
    /// Its pose readers, in the same order; a pose the scene gives no
    /// reader for has none.
    pub readers: Vec<PoseReader>,
}

/// A blend channel of the operator the list was opened on, as listed: a
/// dial, unless a pose or a connection sets it.
#[derive(Clone, Debug)]
pub struct ShapeRow {
    /// Its prim's name.
    pub name: String,
    /// Its weight attribute.
    pub weight: PathId,
    /// The weight now, previews included.
    pub value: f64,
    /// Whether something else sets the weight, so a drag would not hold.
    pub driven: bool,
    /// The poses that set it, by interpolator and pose index.
    pub poses: Vec<(usize, usize)>,
}

/// One line of the list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Line {
    /// One of the operator's own shapes, by index.
    Shape(usize),
    /// An interpolator, by index.
    Interpolator(usize),
    /// A pose, by interpolator and pose index.
    Pose(usize, usize),
}

impl Line {
    fn entry(self) -> Option<usize> {
        match self {
            Line::Interpolator(i) | Line::Pose(i, _) => Some(i),
            Line::Shape(_) => None,
        }
    }
}

/// What is under a point of the panel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    /// The find box.
    Find,
    /// The Firing switch.
    Firing,
    /// The chip that names the operator the list is about.
    Operator,
    /// The find field while it is open.
    Field(FieldHit),
    /// A line's name.
    Name(Line),
    /// A line's on switch.
    Switch(Line),
    /// A line's Go, which takes the rig to its pose.
    Go(Line),
    /// A shape's dial, by index.
    Dial(usize),
    /// Where the dial would be of a shape that something else sets.
    Held(usize),
    /// The panel between parts.
    Panel,
}

/// Turns an interpolator or pose on or off as one undo step, committed
/// away from the thread that draws.
pub fn set_enabled(
    scene: &mut dyn Scene,
    session: &mut Session,
    prim: PathId,
    on: bool,
) -> Result<()> {
    let path = scene.path_text(prim)?;
    let attribute = scene.path_id(&format!("{path}.inputs:enabled"))?;
    let verb = if on { "Enable" } else { "Disable" };
    let label = format!("{verb} {}", name_of(scene, prim));
    let commands = vec![Command::SetValues {
        attribute,
        time: f64::NAN,
        values: vec![if on { 1.0 } else { 0.0 }],
    }];
    session.commit(Transaction { label, commands }, false);
    Ok(())
}

/// The controls a pose was recorded on, each with its value then. Empty
/// when the pose holds none, or not one value for each.
fn recorded(scene: &mut dyn Scene, pose: PathId) -> Vec<(PathId, f64)> {
    let property = |scene: &mut dyn Scene, name: &str| {
        let path = scene.path_text(pose)?;
        scene.path_id(&format!("{path}.{name}"))
    };
    let (Ok(controls), Ok(values)) = (
        property(scene, "rigExec:poseControls"),
        property(scene, "rigExec:poseControlValues"),
    ) else {
        return Vec::new();
    };
    let controls = scene.property_links(controls);
    let values = scene.attribute_value(values).unwrap_or_default();
    if controls.len() != values.len() {
        return Vec::new();
    }
    controls.into_iter().zip(values).collect()
}

/// The prim a property is on.
fn owner(scene: &mut dyn Scene, property: PathId) -> Option<PathId> {
    let path = scene.path_text(property).ok()?;
    let (prim, _) = path.split_once('.')?;
    scene.path_id(prim).ok()
}

/// A pose the rig was taken to, until its weight there is known.
#[derive(Clone, Copy, Debug)]
struct Going {
    pose: PathId,
    /// The undo depth it was asked for at.
    depth: usize,
    /// Frames drawn since the edit landed.
    frames: usize,
}

/// A scroll drag in progress.
#[derive(Clone, Copy, Debug)]
struct Scroll {
    start_y: f32,
    start: usize,
}

/// A shape's dial being dragged.
#[derive(Clone, Copy, Debug)]
struct Scrub {
    shape: usize,
    start_x: f32,
    start: f64,
    value: f64,
    /// How much faster than the pointer it goes, for the keys held.
    scale: f64,
}

/// The shape editor's state.
#[derive(Default)]
pub struct ShapeEditor {
    entries: Vec<Entry>,
    /// What the entries were read at: the structure epoch and the undo and
    /// redo depths, so an edit or an undo reads them again.
    read_at: Option<(u64, usize, usize)>,
    expanded: HashSet<PathId>,
    query: String,
    field: Option<TextField>,
    firing_only: bool,
    hidden: bool,
    /// The operator the list is about, with its name and the blend
    /// channels it adds.
    operator: Option<(PathId, String, HashSet<PathId>)>,
    /// That operator's blend channels, in its own order.
    shapes: Vec<ShapeRow>,
    readers: Readers,
    top: usize,
    scroll: Option<Scroll>,
    scrub: Option<Scrub>,
    going: Option<Going>,
    /// The wheel's motion not yet a whole row.
    wheel: f32,
    dock: Dock,
}

impl ShapeEditor {
    fn on(session: &Session) -> bool {
        INFO.workspaces.contains(&session.workspace)
    }

    /// The interpolators and poses on show, with their weights.
    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    /// What the find box holds.
    pub fn query(&self) -> &str {
        &self.query
    }

    /// The first list line on show.
    pub fn top(&self) -> usize {
        self.top
    }

    /// Which interpolators' pose readers are drawn.
    pub fn readers(&self) -> Readers {
        self.readers
    }

    /// The entries whose pose readers are drawn, by index.
    pub fn reader_entries(&self, session: &Session) -> Vec<usize> {
        let selected = |prim: PathId| session.selection.items().contains(&prim);
        self.entries
            .iter()
            .enumerate()
            .filter(|(_, entry)| match self.readers {
                Readers::Off => false,
                Readers::All => true,
                Readers::Firing => entry.poses.iter().any(PoseRow::firing),
                Readers::Selected => {
                    let id = entry.interpolator.interpolator;
                    self.expanded.contains(&id)
                        || selected(id)
                        || selected(entry.interpolator.driver)
                        || entry.poses.iter().any(|p| selected(p.pose.pose))
                }
            })
            .map(|(i, _)| i)
            .collect()
    }

    /// Draws the chosen interpolators' pose readers, and returns how many
    /// poses were drawn.
    fn draw_readers(&self, list: &mut DrawList, session: &Session, view: &ViewState) -> usize {
        let mut count = 0;
        for i in self.reader_entries(session) {
            let entry = &self.entries[i];
            let weights: Vec<f64> = entry
                .readers
                .iter()
                .map(|r| {
                    entry
                        .poses
                        .iter()
                        .find(|p| p.pose.pose == r.pose)
                        .map_or(0.0, |p| p.weight)
                })
                .collect();
            count += pose_readers::draw(
                list,
                view,
                &pose_readers::Drawn {
                    driver: entry.interpolator.driver,
                    readers: &entry.readers,
                    weights: &weights,
                    on: entry.interpolator.enabled,
                },
            );
        }
        count
    }

    /// Reads the interpolators again when the stage or the undo history
    /// moved, and the weights every time.
    fn refresh(&mut self, scene: &mut dyn Scene, session: &Session) {
        let key = (
            session.structure_epoch,
            session.history.undo_depth(),
            session.history.redo_depth(),
        );
        if self.read_at != Some(key) {
            self.read_at = Some(key);
            self.entries = scene
                .pose_interpolators()
                .into_iter()
                .map(|interpolator| {
                    let poses = scene
                        .interpolator_poses(interpolator.interpolator)
                        .into_iter()
                        .map(|pose| PoseRow {
                            name: name_of(scene, pose.pose),
                            target: name_of(scene, pose.target),
                            weight: 0.0,
                            controls: recorded(scene, pose.pose),
                            pose,
                        })
                        .collect();
                    let readers = scene.pose_readers(interpolator.interpolator);
                    Entry {
                        name: name_of(scene, interpolator.interpolator),
                        driver: name_of(scene, interpolator.driver),
                        interpolator,
                        poses,
                        readers,
                    }
                })
                .collect();
        }
        for entry in &mut self.entries {
            for row in &mut entry.poses {
                row.weight = scene
                    .published_values(row.pose.weight)
                    .and_then(|v| v.first().copied())
                    .unwrap_or(0.0);
            }
        }
        self.read_shapes(scene);
    }

    /// Reads the operator's own shapes with their weights.
    fn read_shapes(&mut self, scene: &mut dyn Scene) {
        self.shapes.clear();
        let Some((mover, ..)) = &self.operator else {
            return;
        };
        let inputs = scene
            .path_text(*mover)
            .and_then(|path| scene.path_id(&format!("{path}.rigExec:blendInputs")));
        let Ok(inputs) = inputs else { return };
        for shape in scene.property_links(inputs) {
            let weight = scene
                .path_text(shape)
                .and_then(|path| scene.path_id(&format!("{path}.inputs:weight")));
            let Ok(weight) = weight else { continue };
            let poses: Vec<(usize, usize)> = self
                .entries
                .iter()
                .enumerate()
                .flat_map(|(i, e)| (0..e.poses.len()).map(move |k| (i, k)))
                .filter(|(i, k)| self.entries[*i].poses[*k].pose.target == shape)
                .collect();
            let posed = !poses.is_empty();
            let sum = poses
                .iter()
                .map(|(i, k)| self.entries[*i].poses[*k].weight)
                .sum();
            let own = scene
                .attribute_value(weight)
                .and_then(|v| v.first().copied())
                .unwrap_or(0.0);
            self.shapes.push(ShapeRow {
                name: name_of(scene, shape),
                weight,
                value: if posed { sum } else { own },
                driven: posed || !scene.property_links(weight).is_empty(),
                poses,
            });
        }
    }

    /// The pose a line's Go goes to: the row's own, or for a shape the
    /// first that sets it, one with its controls recorded before others.
    fn goal(&self, line: Line) -> Option<(usize, usize)> {
        match line {
            Line::Interpolator(_) => None,
            Line::Pose(i, k) => Some((i, k)),
            Line::Shape(k) => {
                let poses = &self.shapes.get(k)?.poses;
                poses
                    .iter()
                    .find(|(i, k)| self.can_go(*i, *k))
                    .or(poses.first())
                    .copied()
            }
        }
    }

    /// Whether the stage holds what it takes to go to a pose: its own
    /// controls, or for the neutral the others' to put back to rest.
    fn can_go(&self, i: usize, k: usize) -> bool {
        let entry = &self.entries[i];
        let neutral = entry.poses[k].pose.neutral;
        !entry.poses[k].controls.is_empty()
            || (neutral && entry.poses.iter().any(|p| !p.controls.is_empty()))
    }

    /// How to get to a pose of an interpolator that Go cannot take the rig
    /// to.
    fn by_hand(&self, i: usize) -> String {
        match self.entries[i].driver.as_str() {
            "" => "pose the rig by hand".to_string(),
            driver => format!("pose {driver} by hand"),
        }
    }

    /// Takes the rig to a pose, as one undo step.
    fn go(&mut self, ctx: &mut ToolContext<'_>, (i, k): (usize, usize)) -> Result<()> {
        let entry = &self.entries[i];
        let row = &entry.poses[k];
        if !self.can_go(i, k) {
            let by_hand = self.by_hand(i);
            let why = format!(
                "{} was recorded with no control values (rigExec:poseControls): {by_hand}",
                row.name
            );
            return Err(Error::new(Status::Unavailable, why));
        }
        // What only its neighbours move goes back to rest, or the rig would
        // stand between two poses.
        let mut values = row.controls.clone();
        let others = entry.poses.iter().flat_map(|p| &p.controls);
        for (control, _) in others {
            if values.iter().any(|(own, _)| own == control) {
                continue;
            }
            let Some(prim) = owner(ctx.scene, *control) else {
                continue;
            };
            let channels = ctx.scene.channels(prim);
            if let Some(channel) = channels.iter().find(|c| c.attribute == *control) {
                values.push((*control, channel.fallback));
            }
        }
        let mut commands = Vec::new();
        for (attribute, value) in &values {
            let now = ctx.scene.attribute_value(*attribute);
            let now = now.and_then(|v| v.first().copied());
            if now.is_some_and(|now| (now - value).abs() <= 1e-9) {
                continue;
            }
            // A keyed control takes a key: its default would not show.
            let keyed = !ctx.scene.key_times(&[*attribute]).is_empty();
            commands.push(Command::SetValues {
                attribute: *attribute,
                time: if keyed { ctx.session.time() } else { f64::NAN },
                values: vec![*value],
            });
        }
        let mut prims: Vec<PathId> = Vec::new();
        for (attribute, _) in &values {
            if let Some(prim) = owner(ctx.scene, *attribute) {
                if !prims.contains(&prim) {
                    prims.push(prim);
                }
            }
        }
        ctx.session.selection.apply(SelectMode::Replace, &prims);
        if commands.is_empty() {
            ctx.session.said = Some(self.arrived(i, k));
            return Ok(());
        }
        self.going = Some(Going {
            pose: row.pose.pose,
            depth: ctx.session.history.undo_depth(),
            frames: 0,
        });
        let label = format!("Go to {}", row.name);
        ctx.session.commit(Transaction { label, commands }, false);
        Ok(())
    }

    /// How a pose weighs where the rig has been taken to it.
    fn arrived(&self, i: usize, k: usize) -> String {
        let entry = &self.entries[i];
        let row = &entry.poses[k];
        let mut text = format!("At {}, which weighs {:.3}", row.name, row.weight);
        if !entry.interpolator.enabled {
            text.push_str(&format!(": {} is switched off", entry.name));
        } else if !row.pose.enabled {
            text.push_str(": the pose is switched off");
        } else if row.weight.abs() < LIVE {
            text.push_str(": something else holds its driver");
        }
        text
    }

    /// Says how the pose the rig was sent to weighs, once the edit has
    /// landed and a frame has evaluated it.
    fn report_going(&mut self, session: &mut Session) {
        let Some(going) = self.going.as_mut() else {
            return;
        };
        if session.history.undo_depth() == going.depth {
            // Still on its way, or refused.
            if session.outbox.is_empty() {
                self.going = None;
            }
            return;
        }
        going.frames += 1;
        if going.frames < 3 {
            return;
        }
        let pose = going.pose;
        self.going = None;
        let at = self.entries.iter().enumerate().find_map(|(i, e)| {
            let k = e.poses.iter().position(|p| p.pose.pose == pose)?;
            Some((i, k))
        });
        if let Some((i, k)) = at {
            session.said = Some(self.arrived(i, k));
        }
    }

    /// What sets a shape that does not drag.
    fn held_by(&self, k: usize) -> String {
        let shape = &self.shapes[k];
        let Some((i, p)) = self.goal(Line::Shape(k)) else {
            return format!("{} follows what is wired to its weight", shape.name);
        };
        let row = &self.entries[i].poses[p];
        let more = match shape.poses.len() {
            1 => String::new(),
            n => format!(" and {} more", n - 1),
        };
        let how = if self.can_go(i, p) {
            "Go takes the rig there".to_string()
        } else {
            self.by_hand(i)
        };
        format!(
            "{} is set by the pose {} of {}{more}: {how}",
            shape.name, row.name, self.entries[i].name
        )
    }

    /// Whether there is anything to list.
    fn holds_any(&self) -> bool {
        !self.entries.is_empty() || !self.shapes.is_empty()
    }

    /// Moves the dial being dragged to `x` and shows the rig there.
    fn preview(&mut self, scene: &mut dyn Scene, x: f32) -> Result<()> {
        let (Some(scrub), true) = (self.scrub.as_mut(), !self.shapes.is_empty()) else {
            return Ok(());
        };
        let Some(shape) = self.shapes.get(scrub.shape) else {
            return Ok(());
        };
        // Across the dial is from nothing to the whole shape. A weight set
        // past either end by hand can still come back.
        let by = f64::from((x - scrub.start_x) / DIAL_WIDTH) * scrub.scale;
        let value = (scrub.start + by).clamp(scrub.start.min(0.0), scrub.start.max(1.0));
        scrub.value = (value * 1000.0).round() / 1000.0;
        match scene.set_overrides(&[(shape.weight, vec![scrub.value])]) {
            Err(e) if e.status == Status::Unavailable => Ok(()),
            other => other,
        }
    }

    /// Ends the dial's drag: one undo step, at the current time when the
    /// weight is keyed.
    fn commit_dial(&mut self, ctx: &mut ToolContext<'_>) {
        let Some(scrub) = self.scrub.take() else {
            return;
        };
        let shape = self.shapes.get(scrub.shape);
        let Some(shape) = shape.filter(|_| (scrub.value - scrub.start).abs() > 1e-9) else {
            let _ = ctx.scene.set_overrides(&[]);
            return;
        };
        let keyed = !ctx.scene.key_times(&[shape.weight]).is_empty();
        let time = if keyed { ctx.session.time() } else { f64::NAN };
        let label = format!("Set {}", shape.name);
        let commands = vec![Command::SetValues {
            attribute: shape.weight,
            time,
            values: vec![scrub.value],
        }];
        // The preview stays up until the stage holds what it shows.
        ctx.session.commit(Transaction { label, commands }, true);
    }

    /// Puts back what a drag has changed so far.
    fn cancel(&mut self, scene: &mut dyn Scene) -> bool {
        let scrolled = self.scroll.take().map(|scroll| self.top = scroll.start);
        let dialled = self.scrub.take().map(|_| {
            let _ = scene.set_overrides(&[]);
        });
        scrolled.is_some() || dialled.is_some()
    }

    /// Whether a pose is one the list is about: any, or one that drives a
    /// shape of the operator it was opened on.
    fn about(&self, pose: &PoseRow) -> bool {
        match &self.operator {
            Some((_, _, channels)) => channels.contains(&pose.pose.target),
            None => true,
        }
    }

    /// The operator the list is about, by name.
    pub fn operator(&self) -> Option<&str> {
        self.operator.as_ref().map(|(_, name, _)| name.as_str())
    }

    /// Opens the list about deformer `index`'s shapes.
    fn open_on(&mut self, scene: &mut dyn Scene, index: usize, firing: bool) -> Result<bool> {
        let deformers = scene.deformers();
        let Some(mover) = deformers.get(index).map(|d| d.mover) else {
            return Ok(false);
        };
        let path = scene.path_text(mover)?;
        let shapes = scene.path_id(&format!("{path}.rigExec:blendInputs"))?;
        let channels: HashSet<PathId> = scene.property_links(shapes).into_iter().collect();
        // The list draws nothing without a shape or an interpolator, so
        // the tap would look as if it had been dropped.
        if channels.is_empty() && scene.pose_interpolators().is_empty() {
            return Err(Error::new(
                Status::NotFound,
                format!(
                    "{} has no shapes, and this stage has no pose interpolators to list",
                    name_of(scene, mover)
                ),
            ));
        }
        self.operator = Some((mover, name_of(scene, mover), channels));
        self.hidden = false;
        self.firing_only = firing;
        self.field = None;
        self.scroll = None;
        self.top = 0;
        self.read_shapes(scene);
        Ok(true)
    }

    /// One line for the top of the panel.
    pub fn summary(&self) -> String {
        if let Some((_, name, channels)) = &self.operator {
            let mine: Vec<&PoseRow> = self
                .entries
                .iter()
                .flat_map(|e| &e.poses)
                .filter(|p| self.about(p))
                .collect();
            let firing = mine.iter().filter(|p| p.firing()).count();
            return format!(
                "{name}: {} shapes, {} poses driving them; {firing} firing",
                channels.len(),
                mine.len()
            );
        }
        let poses = || self.entries.iter().flat_map(|e| &e.poses);
        let driving = poses().filter(|p| p.pose.target != PathId::INVALID).count();
        let firing = poses().filter(|p| p.firing()).count();
        let off = self
            .entries
            .iter()
            .filter(|e| !e.interpolator.enabled)
            .count();
        let mut text = format!(
            "{} interpolators, {} poses, {driving} driving a corrective; {firing} firing",
            self.entries.len(),
            poses().count(),
        );
        if off > 0 {
            text.push_str(&format!(", {off} off"));
        }
        text
    }

    fn filtering(&self) -> bool {
        self.firing_only || self.operator.is_some() || !self.query.trim().is_empty()
    }

    /// The lines the list shows, in order, before scrolling.
    pub fn lines(&self) -> Vec<Line> {
        let mut lines: Vec<Line> = self
            .shapes
            .iter()
            .enumerate()
            .filter(|(_, s)| {
                matches(&s.name, &self.query) && (!self.firing_only || s.value.abs() >= LIVE)
            })
            .map(|(k, _)| Line::Shape(k))
            .collect();
        for (i, entry) in self.entries.iter().enumerate() {
            let whole = matches(&entry.name, &self.query);
            let kept: Vec<usize> = entry
                .poses
                .iter()
                .enumerate()
                .filter(|(_, p)| {
                    (whole || matches(&format!("{} {}", p.name, p.target), &self.query))
                        && (!self.firing_only || p.firing())
                        && self.about(p)
                })
                .map(|(k, _)| k)
                .collect();
            if self.filtering() && kept.is_empty() {
                continue;
            }
            lines.push(Line::Interpolator(i));
            if self.filtering() || self.expanded.contains(&entry.interpolator.interpolator) {
                lines.extend(kept.into_iter().map(|k| Line::Pose(i, k)));
            }
        }
        lines
    }

    fn shown(&self) -> Vec<Line> {
        let room = self.room();
        self.lines().into_iter().skip(self.top).take(room).collect()
    }

    /// List rows the pane has room for.
    fn room(&self) -> usize {
        self.dock.rows(ROWS)
    }

    /// Height of what sits between the summary and the list: the find box
    /// and Firing, or the open find field.
    fn bar_height(&self) -> f32 {
        match &self.field {
            Some(field) => field.layout(Vec2::default(), WIDTH - 16.0).panel.height(),
            None => ROW,
        }
    }

    /// The panel with `rows` list rows where it stands when nothing is in
    /// the way: at the top right of the pane.
    fn home(&self, pane: Rect, rows: usize) -> Rect {
        let height = ROW + self.bar_height() + ROW * rows as f32 + 6.0;
        Rect::from_xywh(
            pane.max.x - MARGIN - WIDTH,
            pane.min.y + MARGIN + BADGE,
            WIDTH,
            height,
        )
    }

    /// The panel, clear of the other docked ones.
    pub fn panel(&self, pane: Rect) -> Rect {
        let rows = self.lines().len().saturating_sub(self.top);
        let home = self.home(pane, rows.min(self.room()));
        let by = self.dock.aside;
        Rect::from_xywh(
            home.min.x + by.x,
            home.min.y + by.y,
            home.width(),
            home.height(),
        )
    }

    /// Where the first list row starts.
    pub fn list_top(&self, pane: Rect) -> f32 {
        self.panel(pane).min.y + ROW + self.bar_height()
    }

    fn field_origin(&self, pane: Rect) -> Vec2 {
        let panel = self.panel(pane);
        Vec2::new(panel.min.x + 8.0, panel.min.y + ROW)
    }

    /// The find box, while the field is closed.
    pub fn find_box(&self, pane: Rect) -> Rect {
        let panel = self.panel(pane);
        let width = match self.operator {
            Some(_) => FIND_NARROW,
            None => FIND_WIDTH,
        };
        Rect::from_xywh(panel.min.x + 8.0, panel.min.y + ROW + 2.0, width, ROW - 4.0)
    }

    fn firing_box(&self, pane: Rect) -> Rect {
        let find = self.find_box(pane);
        Rect::from_xywh(find.max.x + 8.0, find.min.y, 64.0, find.height())
    }

    /// The chip that names the operator the list is about.
    fn operator_box(&self, pane: Rect) -> Rect {
        let firing = self.firing_box(pane);
        let panel = self.panel(pane);
        Rect {
            min: Vec2::new(firing.max.x + 6.0, firing.min.y),
            max: Vec2::new(panel.max.x - 8.0, firing.max.y),
        }
    }

    /// What is under a window point.
    pub fn hit(&self, pane: Rect, p: Vec2) -> Option<Part> {
        let panel = self.panel(pane);
        if !panel.contains(p) {
            return None;
        }
        if let Some(field) = &self.field {
            let layout = field.layout(self.field_origin(pane), WIDTH - 16.0);
            if let Some(hit) = TextField::hit(&layout, p) {
                return Some(Part::Field(hit));
            }
        } else if self.find_box(pane).contains(p) {
            return Some(Part::Find);
        } else if self.firing_box(pane).contains(p) {
            return Some(Part::Firing);
        } else if self.operator.is_some() && self.operator_box(pane).contains(p) {
            return Some(Part::Operator);
        }
        let top = self.list_top(pane);
        if p.y < top {
            return Some(Part::Panel);
        }
        let index = ((p.y - top) / ROW) as usize;
        let Some(line) = self.shown().get(index).copied() else {
            return Some(Part::Panel);
        };
        let x = p.x - panel.min.x;
        let go = (GO_X - 3.0..GO_X + GO + 3.0).contains(&x);
        if go && self.goal(line).is_some() {
            return Some(Part::Go(line));
        }
        if let Line::Shape(k) = line {
            return Some(match (x >= BAR_X - 6.0, self.shapes[k].driven) {
                (false, _) => Part::Name(line),
                (true, false) => Part::Dial(k),
                (true, true) => Part::Held(k),
            });
        }
        if p.x >= panel.min.x + SWITCH_X {
            return Some(Part::Switch(line));
        }
        Some(Part::Name(line))
    }

    fn draw_bar(&self, list: &mut DrawList, pane: Rect) {
        if let Some(field) = &self.field {
            let layout = field.layout(self.field_origin(pane), WIDTH - 16.0);
            field.draw(list, &layout, LAYER + 2);
            return;
        }
        let find = self.find_box(pane);
        list.rect(find, 3.0, BAR, theme::LINE, LAYER + 1);
        let (text, color) = match (self.query.is_empty(), &self.operator) {
            (true, None) => ("Find a pose or interpolator", DIM),
            (true, Some(_)) => ("Find", DIM),
            (false, _) => (self.query.as_str(), theme::TEXT),
        };
        let text = font::fit(text, find.width() - 12.0, 12.0);
        let at = Vec2::new(find.min.x + 6.0, find.min.y + 3.0);
        list.text(at, 12.0, color, &text, LAYER + 2);
        let firing = self.firing_box(pane);
        let fill = if self.firing_only { WEIGHT } else { BAR };
        list.rect(firing, 3.0, fill, theme::NONE, LAYER + 1);
        let at = Vec2::new(firing.min.x + 10.0, firing.min.y + 3.0);
        list.text(at, 12.0, theme::TEXT, "Firing", LAYER + 2);
        if let Some(name) = self.operator() {
            let chip = self.operator_box(pane);
            list.rect(chip, 3.0, ON, theme::NONE, LAYER + 1);
            let label = font::fit(name, chip.width() - 28.0, 12.0);
            let at = Vec2::new(chip.min.x + 6.0, chip.min.y + 3.0);
            list.text(at, 12.0, theme::TEXT, &label, LAYER + 2);
            // The x that puts it away is drawn: the font has none.
            let (c, r) = (Vec2::new(chip.max.x - 11.0, chip.min.y + 9.0), 3.5);
            for down in [r, -r] {
                let ends = [
                    Vec2::new(c.x - r, c.y - down),
                    Vec2::new(c.x + r, c.y + down),
                ];
                list.polyline(&ends, 1.5, theme::TEXT, LAYER + 2);
            }
        }
    }

    /// Draws an interpolator's row; returns whether it is on.
    fn draw_interpolator(&self, list: &mut DrawList, x: f32, y: f32, i: usize) -> bool {
        let entry = &self.entries[i];
        let open = self.filtering() || self.expanded.contains(&entry.interpolator.interpolator);
        let chevron = if open { "▾" } else { "▸" };
        list.text(Vec2::new(x + 8.0, y + 4.0), 12.0, DIM, chevron, LAYER + 2);
        let color = if entry.interpolator.enabled {
            theme::TEXT
        } else {
            DIM
        };
        list.text(
            Vec2::new(x + 22.0, y + 4.0),
            13.0,
            color,
            &font::fit(&entry.name, NOTE_X - 28.0, 13.0),
            LAYER + 2,
        );
        // The driver is cut to leave the firing count readable, and both
        // stop short of the switch.
        let room = SWITCH_X - NOTE_X - 6.0;
        let firing = entry.poses.iter().filter(|p| p.firing()).count();
        let note = if firing > 0 {
            let count = format!("  {firing} firing");
            let driver = font::fit(&entry.driver, room - font::width(&count, 11.0), 11.0);
            format!("{driver}{count}")
        } else {
            font::fit(&entry.driver, room, 11.0)
        };
        let at = Vec2::new(x + NOTE_X, y + 5.0);
        list.text(at, 11.0, DIM, &note, LAYER + 2);
        entry.interpolator.enabled
    }

    /// Draws one of the operator's shapes: its dial and its weight.
    fn draw_shape(&self, list: &mut DrawList, x: f32, y: f32, k: usize) {
        let shape = &self.shapes[k];
        let value = match &self.scrub {
            Some(scrub) if scrub.shape == k => scrub.value,
            _ => shape.value,
        };
        let color = if shape.driven { DIM } else { theme::TEXT };
        list.text(
            Vec2::new(x + 8.0, y + 4.0),
            13.0,
            color,
            &font::fit(&shape.name, BAR_X - 18.0, 13.0),
            LAYER + 2,
        );
        let bar = Rect::from_xywh(x + BAR_X, y + 7.0, DIAL_WIDTH, 8.0);
        list.rect(bar, 3.0, BAR, theme::NONE, LAYER + 2);
        let share = value.clamp(0.0, 1.0) as f32;
        if value >= LIVE {
            let fill = Rect::from_xywh(bar.min.x, bar.min.y, DIAL_WIDTH * share, 8.0);
            list.rect(fill, 3.0, WEIGHT, theme::NONE, LAYER + 3);
        }
        if !shape.driven {
            let at = Vec2::new(bar.min.x + DIAL_WIDTH * share, bar.min.y + 4.0);
            list.disc(at, 5.0, theme::TEXT, LAYER + 4);
        }
        list.text(
            Vec2::new(bar.max.x + 8.0, y + 4.0),
            12.0,
            color,
            &format!("{value:.3}"),
            LAYER + 2,
        );
        self.draw_go(list, x, y, Line::Shape(k));
    }

    /// Draws a line's Go, dim when nothing says how to get there.
    fn draw_go(&self, list: &mut DrawList, x: f32, y: f32, line: Line) {
        let Some((i, k)) = self.goal(line) else {
            return;
        };
        let can = self.can_go(i, k);
        let button = Rect::from_xywh(x + GO_X, y + 3.0, GO, ROW - 6.0);
        if can {
            list.rect(button, 3.0, BAR, theme::NONE, LAYER + 2);
        }
        let at = Vec2::new(button.min.x + 6.0, y + 4.0);
        let color = if can { theme::TEXT } else { DIM };
        list.text(at, 11.0, color, "Go", LAYER + 3);
    }

    /// Draws a pose's row; returns whether it is on.
    fn draw_pose(&self, list: &mut DrawList, x: f32, y: f32, i: usize, k: usize) -> bool {
        let entry = &self.entries[i];
        let row = &entry.poses[k];
        let color = if entry.interpolator.enabled && row.pose.enabled {
            theme::TEXT
        } else {
            DIM
        };
        list.text(
            Vec2::new(x + 34.0, y + 4.0),
            12.0,
            color,
            &font::fit(&row.name, BAR_X - 40.0, 12.0),
            LAYER + 2,
        );
        let bar = Rect::from_xywh(x + BAR_X, y + 7.0, BAR_WIDTH, 8.0);
        list.rect(bar, 3.0, BAR, theme::NONE, LAYER + 2);
        if row.weight.abs() >= LIVE {
            let share = row.weight.abs().min(1.0) as f32;
            let fill = Rect::from_xywh(bar.min.x, bar.min.y, BAR_WIDTH * share, 8.0);
            list.rect(fill, 3.0, WEIGHT, theme::NONE, LAYER + 3);
        }
        let number = format!("{:.3}", row.weight);
        list.text(
            Vec2::new(bar.max.x + 4.0, y + 4.0),
            11.0,
            color,
            &number,
            LAYER + 2,
        );
        let at = Vec2::new(x + TARGET_X + 16.0, y + 5.0);
        let target = font::fit(&row.target, GO_X - TARGET_X - 20.0, 11.0);
        list.text(at, 11.0, DIM, &target, LAYER + 2);
        self.draw_go(list, x, y, Line::Pose(i, k));
        row.pose.enabled
    }

    fn draw_panel(&self, list: &mut DrawList, pane: Rect) {
        let panel = self.panel(pane);
        list.rect(panel, 6.0, theme::PANEL, theme::LINE, LAYER);
        let at = Vec2::new(panel.min.x + 8.0, panel.min.y + 4.0);
        let summary = font::fit(&self.summary(), WIDTH - 16.0, 12.0);
        let count = self.lines().len();
        let shown = self.shown().len();
        let rows = Rect::from_xywh(panel.min.x, self.list_top(pane), WIDTH, shown as f32 * ROW);
        dock::bar(list, rows, self.top, shown, count, LAYER + 2);
        list.text(at, 12.0, DIM, &summary, LAYER + 2);
        self.draw_bar(list, pane);
        let top = self.list_top(pane);
        for (row, line) in self.shown().into_iter().enumerate() {
            let y = top + row as f32 * ROW;
            let enabled = match line {
                Line::Shape(k) => {
                    self.draw_shape(list, panel.min.x, y, k);
                    continue;
                }
                Line::Interpolator(i) => self.draw_interpolator(list, panel.min.x, y, i),
                Line::Pose(i, k) => self.draw_pose(list, panel.min.x, y, i, k),
            };
            let button = Rect::from_xywh(panel.min.x + SWITCH_X, y + 3.0, SWITCH, ROW - 6.0);
            let fill = if enabled { ON } else { BAR };
            list.rect(button, 3.0, fill, theme::NONE, LAYER + 2);
        }
    }

    /// The prim a line's switch is on.
    fn prim(&self, line: Line) -> PathId {
        match line {
            Line::Shape(_) => PathId::INVALID,
            Line::Interpolator(i) => self.entries[i].interpolator.interpolator,
            Line::Pose(i, k) => self.entries[i].poses[k].pose.pose,
        }
    }

    fn enabled(&self, line: Line) -> bool {
        match line {
            Line::Shape(_) => true,
            Line::Interpolator(i) => self.entries[i].interpolator.enabled,
            Line::Pose(i, k) => self.entries[i].poses[k].pose.enabled,
        }
    }

    fn set_expanded(&mut self, open: bool) {
        if open {
            self.expanded = self
                .entries
                .iter()
                .map(|e| e.interpolator.interpolator)
                .collect();
        } else {
            self.expanded.clear();
        }
    }

    fn open_find(&mut self) {
        let mut field = TextField::new("Find a pose or interpolator", &self.query);
        field.set_completions(self.entries.iter().map(|e| e.name.clone()).collect());
        self.field = Some(field);
    }

    fn clamp_top(&mut self) {
        let lines = self.lines().len();
        self.top = self.top.min(lines.saturating_sub(self.room()));
    }

    fn tap(&mut self, ctx: &mut ToolContext<'_>, part: Part, select: SelectHow) -> Result<()> {
        match part {
            Part::Find => self.open_find(),
            Part::Firing => {
                self.firing_only = !self.firing_only;
                self.clamp_top();
            }
            Part::Operator => {
                self.operator = None;
                self.shapes.clear();
                self.clamp_top();
            }
            Part::Field(FieldHit::Suggestion(index)) => {
                if let Some(field) = self.field.as_mut() {
                    field.pick(index);
                    self.query = field.text().to_string();
                    self.top = 0;
                }
            }
            Part::Field(_) | Part::Panel | Part::Dial(_) => {}
            Part::Held(k) => ctx.session.said = Some(self.held_by(k)),
            Part::Go(line) => {
                if let Some(pose) = self.goal(line) {
                    self.go(ctx, pose)?;
                }
            }
            Part::Switch(line) => {
                let on = !self.enabled(line);
                set_enabled(ctx.scene, ctx.session, self.prim(line), on)?;
                let poses: usize = self.entries.iter().map(|e| e.poses.len()).sum();
                if poses >= MANY_POSES {
                    ctx.session.said = Some(WORKING.into());
                }
            }
            Part::Name(line) => {
                if let Line::Interpolator(i) = line {
                    let prim = self.entries[i].interpolator.interpolator;
                    if !self.expanded.remove(&prim) {
                        self.expanded.insert(prim);
                    }
                    self.clamp_top();
                }
                let driver = line
                    .entry()
                    .map_or(PathId::INVALID, |i| self.entries[i].interpolator.driver);
                if driver != PathId::INVALID {
                    let mode = picker::select_mode(select.0, select.1);
                    ctx.session.selection.apply(mode, &[driver]);
                }
            }
        }
        Ok(())
    }
}

/// The device and modifiers of a tap, for the selection it makes.
type SelectHow = (ovrig_types::PointerDevice, ovrig_types::Modifiers);

impl Tool for ShapeEditor {
    fn info(&self) -> &ToolInfo {
        &INFO
    }

    fn menu_items(&self, session: &Session) -> Vec<MenuItem> {
        if !Self::on(session) || !self.holds_any() {
            return Vec::new();
        }
        let toggle = if self.hidden {
            "Show shape editor"
        } else {
            "Hide shape editor"
        };
        let mut items = vec![MenuItem::new("shape_editor.toggle", toggle)];
        let readers = Readers::EVERY
            .into_iter()
            .filter(|r| *r != self.readers)
            .map(|r| MenuItem::new(&format!("shape_editor.readers.{}", r.word()), r.label()))
            .collect();
        items.push(MenuItem::submenu(
            "shape_editor.readers",
            "Pose readers",
            readers,
        ));
        if !self.hidden {
            items.push(MenuItem::new("shape_editor.find", "Find…"));
            if !self.query.is_empty() {
                items.push(MenuItem::new("shape_editor.clear", "Clear find"));
            }
            let firing = if self.firing_only {
                "Show every pose"
            } else {
                "Show firing poses"
            };
            items.push(MenuItem::new("shape_editor.firing", firing));
            if self.operator.is_some() {
                items.push(MenuItem::new("shape_editor.all", "Every interpolator"));
            }
            items.push(MenuItem::new("shape_editor.expand", "Open all"));
            items.push(MenuItem::new("shape_editor.collapse", "Close all"));
        }
        vec![MenuItem::submenu("shape_editor", "Shapes", items)]
    }

    fn menu_opening(&mut self, ctx: &mut ToolContext<'_>) {
        self.refresh(ctx.scene, ctx.session);
    }

    fn on_command(&mut self, ctx: &mut ToolContext<'_>, command: &str) -> Result<bool> {
        let Some(rest) = command.strip_prefix("shape_editor.") else {
            return Ok(false);
        };
        self.refresh(ctx.scene, ctx.session);
        if let Some(word) = rest.strip_prefix("readers.") {
            return match Readers::from_word(word) {
                Some(readers) => {
                    self.readers = readers;
                    Ok(true)
                }
                None => Ok(false),
            };
        }
        // An operator's rows on the marking menu's list.
        for (word, firing) in [("operator.", false), ("firing.", true)] {
            if let Some(index) = rest.strip_prefix(word) {
                return match index.parse::<usize>() {
                    Ok(index) => self.open_on(ctx.scene, index, firing),
                    Err(_) => Ok(false),
                };
            }
        }
        match rest {
            "toggle" => {
                self.hidden = !self.hidden;
                self.field = None;
                self.scroll = None;
            }
            "all" => {
                self.operator = None;
                self.shapes.clear();
            }
            "find" => {
                self.hidden = false;
                self.open_find();
            }
            "clear" => {
                self.query.clear();
                // The box, while it is open, empties with it.
                if self.field.is_some() {
                    self.open_find();
                }
            }
            "firing" => {
                // Asked for while the editor is away, it comes back
                // showing only what fires.
                self.firing_only = self.hidden || !self.firing_only;
                self.hidden = false;
            }
            "expand" => self.set_expanded(true),
            "collapse" => self.set_expanded(false),
            _ => return Ok(false),
        }
        self.clamp_top();
        Ok(true)
    }

    fn on_gesture(&mut self, ctx: &mut ToolContext<'_>, gesture: &Gesture) -> Result<bool> {
        if !Self::on(ctx.session) || self.hidden {
            return Ok(false);
        }
        self.refresh(ctx.scene, ctx.session);
        if !self.holds_any() {
            return Ok(false);
        }
        let pane = ctx.view.rect;
        if matches!(gesture, Gesture::Tap { .. } | Gesture::DragBegin { .. }) {
            self.going = None;
        }
        match gesture {
            Gesture::Tap {
                position,
                device,
                modifiers,
            } => match self.hit(pane, *position) {
                Some(part) => {
                    self.tap(ctx, part, (*device, *modifiers))?;
                    Ok(true)
                }
                // A tap off the panel closes the find field, keeping what
                // it holds, and goes on to the viewport.
                None => {
                    self.field = None;
                    Ok(false)
                }
            },
            Gesture::DragBegin {
                point, modifiers, ..
            } if self.hit(pane, point.position).is_some() => {
                if let Some(Part::Dial(shape)) = self.hit(pane, point.position) {
                    let start = self.shapes[shape].value;
                    self.scrub = Some(Scrub {
                        shape,
                        start_x: point.position.x,
                        start,
                        value: start,
                        scale: avar::scrub_scale(*modifiers),
                    });
                    return Ok(true);
                }
                if let Some(Part::Held(shape)) = self.hit(pane, point.position) {
                    ctx.session.said = Some(self.held_by(shape));
                }
                self.scroll = Some(Scroll {
                    start_y: point.position.y,
                    start: self.top,
                });
                Ok(true)
            }
            Gesture::Drag { point, .. } if self.scrub.is_some() => {
                self.preview(ctx.scene, point.position.x)?;
                Ok(true)
            }
            Gesture::DragEnd { point, .. } if self.scrub.is_some() => {
                self.preview(ctx.scene, point.position.x)?;
                self.commit_dial(ctx);
                Ok(true)
            }
            Gesture::Drag { point, .. } | Gesture::DragEnd { point, .. }
                if self.scroll.is_some() =>
            {
                if let Some(scroll) = self.scroll {
                    let rows = ((scroll.start_y - point.position.y) / ROW).round() as i64;
                    self.top = (scroll.start as i64 + rows).max(0) as usize;
                    self.clamp_top();
                }
                if matches!(gesture, Gesture::DragEnd { .. }) {
                    self.scroll = None;
                }
                Ok(true)
            }
            Gesture::Scroll { position, lines } if self.hit(pane, *position).is_some() => {
                let shown = self.room();
                let by = dock::wheel_rows(&mut self.wheel, *lines, shown);
                self.top = dock::scrolled(self.top, by, self.lines().len(), shown);
                Ok(true)
            }
            Gesture::Cancel => Ok(self.cancel(ctx.scene)),
            _ => Ok(false),
        }
    }

    fn draw(&mut self, ctx: &mut ToolContext<'_>, viewport: &mut Viewport) -> Result<()> {
        if !Self::on(ctx.session) {
            self.field = None;
            self.cancel(ctx.scene);
            return Ok(());
        }
        self.refresh(ctx.scene, ctx.session);
        self.report_going(ctx.session);
        self.draw_readers(&mut viewport.editor_overlay, ctx.session, ctx.view);
        if self.hidden {
            self.field = None;
            self.cancel(ctx.scene);
            return Ok(());
        }
        if !self.holds_any() {
            return Ok(());
        }
        let pane = ctx.view.rect;
        let count = self.lines().len();
        let wants = Wants {
            home: self.home(pane, count.min(ROWS)),
            rows: count.min(ROWS),
            count,
            most: ROWS,
            row: ROW,
            spare: match &self.field {
                Some(_) => 0.0,
                None => TextField::HEIGHT - ROW,
            },
            hangs: true,
        };
        self.dock
            .find(viewport, ctx.session.mesh_panel_rect, &wants);
        self.clamp_top();
        self.draw_panel(&mut viewport.editor_overlay, pane);
        viewport.claims.push(self.panel(pane));
        Ok(())
    }

    fn wants_text(&self) -> bool {
        self.field.is_some()
    }

    fn describe(&self) -> Option<String> {
        Some(format!(
            "shown={} operator={} firing={} lines={} interpolators={}",
            !self.hidden,
            self.operator().unwrap_or("none"),
            self.firing_only,
            self.lines().len(),
            self.entries.len(),
        ))
    }

    fn on_text(&mut self, _ctx: &mut ToolContext<'_>, input: &TextInput) -> Result<bool> {
        let Some(field) = self.field.as_mut() else {
            return Ok(false);
        };
        let before = self.query.clone();
        match field.apply(input) {
            TextOutcome::Editing => self.query = field.text().to_string(),
            TextOutcome::Submitted(text) => {
                self.query = text;
                self.field = None;
            }
            TextOutcome::Cancelled => {
                self.query.clear();
                self.field = None;
            }
        }
        if self.query != before {
            self.top = 0;
        }
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ovrig_input::StrokePoint;
    use ovrig_render::NullRenderer;
    use ovrig_scene::{land_here, NullScene};
    use ovrig_types::{Buttons, Modifiers, PointerDevice};
    use ovrig_viewport::ViewState;

    struct Rig {
        scene: NullScene,
        session: Session,
        view: ViewState,
    }

    fn rig() -> Rig {
        let scene = NullScene::new();
        let mut session = Session::new(scene.time_range());
        session.workspace = "rig.rig";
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

    fn drawn(tool: &mut ShapeEditor, r: &mut Rig) -> Viewport {
        let mut viewport = Viewport::new(Box::new(NullRenderer::new(800, 600)), 800, 600);
        tool.draw(&mut ctx(r), &mut viewport).unwrap();
        viewport
    }

    fn tap(position: Vec2) -> Gesture {
        Gesture::Tap {
            device: PointerDevice::Pen,
            position,
            modifiers: Modifiers::default(),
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

    /// The centre of a list row's name or switch.
    fn at(tool: &ShapeEditor, r: &Rig, row: usize, switch: bool) -> Vec2 {
        let panel = tool.panel(r.view.rect);
        let x = if switch {
            SWITCH_X + SWITCH * 0.5
        } else {
            60.0
        };
        Vec2::new(
            panel.min.x + x,
            tool.list_top(r.view.rect) + (row as f32 + 0.5) * ROW,
        )
    }

    fn names(tool: &ShapeEditor) -> Vec<String> {
        tool.lines()
            .into_iter()
            .map(|line| match line {
                Line::Shape(k) => format!("={}", tool.shapes[k].name),
                Line::Interpolator(i) => tool.entries[i].name.clone(),
                Line::Pose(i, k) => format!("  {}", tool.entries[i].poses[k].name),
            })
            .collect()
    }

    fn set_avar(r: &mut Rig, attribute: &str, value: f64) {
        let id = r.scene.path_id(attribute).unwrap();
        r.scene
            .apply(&Transaction {
                label: "pose".into(),
                commands: vec![Command::SetValues {
                    attribute: id,
                    time: f64::NAN,
                    values: vec![value],
                }],
            })
            .unwrap();
    }

    #[test]
    fn find_needs_every_word_in_any_order() {
        assert!(matches("L_brow_up", "brow l"));
        assert!(matches("anything", "  "));
        assert!(!matches("R_brow_up", "brow left"));
    }

    #[test]
    fn the_list_shows_closed_interpolators_with_a_summary() {
        let mut r = rig();
        let mut tool = ShapeEditor::default();
        let viewport = drawn(&mut tool, &mut r);
        assert_eq!(names(&tool), ["ElbowSwing_L", "SpineTwist"]);
        assert_eq!(viewport.claims, [tool.panel(r.view.rect)]);
        assert!(!viewport.editor_overlay.prims.is_empty());
        assert_eq!(
            tool.summary(),
            "2 interpolators, 5 poses, 2 driving a corrective; 0 firing"
        );
        let elbow = &tool.entries()[0];
        assert_eq!(elbow.driver, "elbow");
        let poses: Vec<_> = elbow.poses.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(poses, ["neutral", "bent", "half"]);
        assert_eq!(elbow.poses[1].target, "ElbowBulge_L");
        assert!(
            (elbow.poses[0].weight - 1.0).abs() < 1e-9,
            "at rest the neutral weighs 1"
        );
        // Other workspaces show nothing.
        r.session.workspace = "animate";
        assert!(drawn(&mut tool, &mut r).claims.is_empty());
    }

    #[test]
    fn weights_follow_the_pose_and_firing_keeps_the_live_ones() {
        let mut r = rig();
        let mut tool = ShapeEditor::default();
        drawn(&mut tool, &mut r);
        set_avar(&mut r, "/Rig/Arm_L/hand_ctl.avars:tx", 1.5);
        drawn(&mut tool, &mut r);
        let elbow = &tool.entries()[0];
        let weights: Vec<f64> = elbow.poses.iter().map(|p| p.weight).collect();
        assert!((weights[1] - 0.5).abs() < 1e-9 && (weights[2] - 0.5).abs() < 1e-9);
        assert!(tool.summary().ends_with("2 firing"));
        assert!(tool
            .on_command(&mut ctx(&mut r), "shape_editor.firing")
            .unwrap());
        assert_eq!(names(&tool), ["ElbowSwing_L", "  bent", "  half"]);
    }

    #[test]
    fn a_tap_opens_an_interpolator_and_selects_its_driver() {
        let mut r = rig();
        let mut tool = ShapeEditor::default();
        drawn(&mut tool, &mut r);
        let name = at(&tool, &r, 0, false);
        assert!(tool.on_gesture(&mut ctx(&mut r), &tap(name)).unwrap());
        assert_eq!(
            names(&tool),
            [
                "ElbowSwing_L",
                "  neutral",
                "  bent",
                "  half",
                "SpineTwist"
            ]
        );
        let driver = r.scene.path_id("/Rig/Arm_L/elbow").unwrap();
        assert_eq!(r.session.selection.items(), [driver]);
        // A second tap closes it.
        drawn(&mut tool, &mut r);
        let name = at(&tool, &r, 0, false);
        tool.on_gesture(&mut ctx(&mut r), &tap(name)).unwrap();
        assert_eq!(names(&tool), ["ElbowSwing_L", "SpineTwist"]);
    }

    #[test]
    fn a_switch_turns_a_pose_off_as_one_undo_step() {
        let mut r = rig();
        let mut tool = ShapeEditor::default();
        drawn(&mut tool, &mut r);
        assert!(tool
            .on_command(&mut ctx(&mut r), "shape_editor.expand")
            .unwrap());
        // The demo places half at tx 1 and bent at tx 2.
        set_avar(&mut r, "/Rig/Arm_L/hand_ctl.avars:tx", 2.0);
        drawn(&mut tool, &mut r);
        assert!((tool.entries()[0].poses[1].weight - 1.0).abs() < 1e-9);
        // Row 2 is the bent pose.
        let switch = at(&tool, &r, 2, true);
        assert!(tool.on_gesture(&mut ctx(&mut r), &tap(switch)).unwrap());
        land_here(&mut r.scene, &mut r.session).unwrap();
        assert_eq!(r.session.history.undo_depth(), 1);
        drawn(&mut tool, &mut r);
        let bent = &tool.entries()[0].poses[1];
        assert!(!bent.pose.enabled);
        assert_eq!(bent.weight, 0.0, "a disabled pose weighs nothing");
        assert!((tool.entries()[0].poses[0].weight - 1.0).abs() < 1e-9);
        r.scene.undo().unwrap();
        r.session.history.undo();
        drawn(&mut tool, &mut r);
        assert!(
            tool.entries()[0].poses[1].pose.enabled,
            "undo reads it again"
        );
        // An interpolator's switch turns the whole set off.
        let switch = at(&tool, &r, 0, true);
        tool.on_gesture(&mut ctx(&mut r), &tap(switch)).unwrap();
        land_here(&mut r.scene, &mut r.session).unwrap();
        drawn(&mut tool, &mut r);
        assert!(!tool.entries()[0].interpolator.enabled);
        assert!(tool.summary().ends_with(", 1 off"));
    }

    #[test]
    fn find_filters_as_you_type_and_escape_clears_it() {
        let mut r = rig();
        let mut tool = ShapeEditor::default();
        drawn(&mut tool, &mut r);
        let find = {
            let b = tool.find_box(r.view.rect);
            Vec2::new(b.min.x + 10.0, b.min.y + 5.0)
        };
        tool.on_gesture(&mut ctx(&mut r), &tap(find)).unwrap();
        assert!(tool.wants_text());
        tool.on_text(&mut ctx(&mut r), &TextInput::Insert("bulge".into()))
            .unwrap();
        assert_eq!(
            names(&tool),
            ["ElbowSwing_L", "  bent"],
            "a corrective's name matches"
        );
        tool.on_text(&mut ctx(&mut r), &TextInput::Submit).unwrap();
        assert!(!tool.wants_text());
        assert_eq!(tool.query(), "bulge");
        tool.on_command(&mut ctx(&mut r), "shape_editor.find")
            .unwrap();
        tool.on_text(&mut ctx(&mut r), &TextInput::Cancel).unwrap();
        assert_eq!(tool.query(), "");
        // An interpolator's own name keeps all its poses.
        tool.on_command(&mut ctx(&mut r), "shape_editor.find")
            .unwrap();
        tool.on_text(&mut ctx(&mut r), &TextInput::Insert("twist spine".into()))
            .unwrap();
        assert_eq!(names(&tool), ["SpineTwist", "  neutral", "  twist"]);
        // Clear find empties the open box too, so typing starts afresh.
        tool.on_command(&mut ctx(&mut r), "shape_editor.clear")
            .unwrap();
        assert_eq!(names(&tool).len(), 2);
        tool.on_text(&mut ctx(&mut r), &TextInput::Insert("bulge".into()))
            .unwrap();
        assert_eq!(tool.query(), "bulge");
    }

    #[test]
    fn go_takes_the_rig_to_a_pose_as_one_undo_step() {
        let mut r = rig();
        let mut tool = ShapeEditor::default();
        drawn(&mut tool, &mut r);
        tool.on_command(&mut ctx(&mut r), "shape_editor.expand")
            .unwrap();
        drawn(&mut tool, &mut r);
        let go = |tool: &ShapeEditor, r: &Rig, row: usize| {
            let at = at(tool, r, row, true);
            tap(Vec2::new(at.x - SWITCH_X - SWITCH * 0.5 + GO_X + 6.0, at.y))
        };
        let tx = r.scene.path_id("/Rig/Arm_L/hand_ctl.avars:tx").unwrap();
        // Row 2 is the bent pose, recorded at 2.
        let at_bent = go(&tool, &r, 2);
        tool.on_gesture(&mut ctx(&mut r), &at_bent).unwrap();
        land_here(&mut r.scene, &mut r.session).unwrap();
        assert_eq!(r.scene.attribute_value(tx), Some(vec![2.0]));
        assert_eq!(r.session.history.undo_depth(), 1);
        let hand = r.scene.path_id("/Rig/Arm_L/hand_ctl").unwrap();
        assert_eq!(r.session.selection.items(), [hand]);
        for _ in 0..3 {
            drawn(&mut tool, &mut r);
        }
        let said = r.session.said.take().unwrap();
        assert_eq!(said, "At bent, which weighs 1.000");
        // There already, it is no step.
        tool.on_gesture(&mut ctx(&mut r), &at_bent).unwrap();
        assert!(r.session.outbox.is_empty());
        // The neutral puts back what the others move.
        let at_rest = go(&tool, &r, 1);
        tool.on_gesture(&mut ctx(&mut r), &at_rest).unwrap();
        land_here(&mut r.scene, &mut r.session).unwrap();
        assert_eq!(r.scene.attribute_value(tx), Some(vec![0.0]));
        r.scene.undo().unwrap();
        assert_eq!(r.scene.attribute_value(tx), Some(vec![2.0]));
        // One with nothing recorded says so, and changes nothing.
        tool.entries[0].poses[1].controls.clear();
        let error = tool.go(&mut ctx(&mut r), (0, 1)).unwrap_err();
        assert!(error.message.contains("pose elbow by hand"), "{error}");
        assert!(r.session.outbox.is_empty());
    }

    #[test]
    fn a_drag_on_the_list_is_the_lists_and_stays_in_range() {
        let mut r = rig();
        let mut tool = ShapeEditor::default();
        drawn(&mut tool, &mut r);
        tool.on_command(&mut ctx(&mut r), "shape_editor.expand")
            .unwrap();
        drawn(&mut tool, &mut r);
        assert_eq!(tool.lines().len(), 7);
        let start = at(&tool, &r, 3, false);
        let begin = Gesture::DragBegin {
            device: PointerDevice::Touch,
            point: point(start),
            modifiers: Modifiers::default(),
            buttons: Buttons::default(),
        };
        assert!(tool.on_gesture(&mut ctx(&mut r), &begin).unwrap());
        let end = Gesture::DragEnd {
            device: PointerDevice::Touch,
            point: point(Vec2::new(start.x, start.y - 3.0 * ROW)),
        };
        assert!(tool.on_gesture(&mut ctx(&mut r), &end).unwrap());
        // Seven lines all fit, so there is nothing to scroll to.
        assert_eq!(tool.top(), 0);
    }

    #[test]
    fn the_menu_hides_the_list() {
        let mut r = rig();
        let mut tool = ShapeEditor::default();
        drawn(&mut tool, &mut r);
        let menu = tool.menu_items(&r.session);
        assert_eq!(menu[0].label, "Shapes");
        assert!(tool
            .on_command(&mut ctx(&mut r), "shape_editor.toggle")
            .unwrap());
        assert!(drawn(&mut tool, &mut r).claims.is_empty());
        let tapped = tool
            .on_gesture(&mut ctx(&mut r), &tap(Vec2::new(700.0, 40.0)))
            .unwrap();
        assert!(!tapped);
    }

    #[test]
    fn readers_follow_the_selection_then_firing_then_all() {
        let mut r = rig();
        let mut tool = ShapeEditor::default();
        drawn(&mut tool, &mut r);
        assert_eq!(tool.readers(), Readers::Selected);
        assert!(tool.reader_entries(&r.session).is_empty());
        let driver = r.scene.path_id("/Rig/Arm_L/elbow").unwrap();
        r.session
            .selection
            .apply(ovrig_core::SelectMode::Replace, &[driver]);
        assert_eq!(tool.reader_entries(&r.session), vec![0]);
        assert!(tool
            .on_command(&mut ctx(&mut r), "shape_editor.readers.all")
            .unwrap());
        assert_eq!(tool.reader_entries(&r.session).len(), 2);
        assert!(tool
            .on_command(&mut ctx(&mut r), "shape_editor.readers.firing")
            .unwrap());
        assert!(tool.reader_entries(&r.session).is_empty());
        set_avar(&mut r, "/Rig/Spine_ctl.avars:ry", 45.0);
        drawn(&mut tool, &mut r);
        assert_eq!(tool.reader_entries(&r.session), vec![1]);
        assert!(tool
            .on_command(&mut ctx(&mut r), "shape_editor.readers.off")
            .unwrap());
        assert!(tool.reader_entries(&r.session).is_empty());
        assert!(!tool
            .on_command(&mut ctx(&mut r), "shape_editor.readers.nope")
            .unwrap());
    }

    #[test]
    fn readers_draw_at_the_driver_even_with_the_list_hidden() {
        let mut r = rig();
        let mut tool = ShapeEditor::default();
        drawn(&mut tool, &mut r);
        assert_eq!(tool.entries()[0].readers.len(), 3);
        let driver = r.scene.path_id("/Rig/Arm_L/elbow").unwrap();
        let frame = r.scene.path_id("/Rig/Arm_L").unwrap();
        let ahead = ovrig_types::math::translate([0.0, 0.0, -10.0]);
        r.view.world.insert(driver, ahead);
        r.view.world.insert(frame, ahead);
        assert!(tool
            .on_command(&mut ctx(&mut r), "shape_editor.readers.all")
            .unwrap());
        assert!(tool
            .on_command(&mut ctx(&mut r), "shape_editor.toggle")
            .unwrap());
        let viewport = drawn(&mut tool, &mut r);
        let handles = viewport
            .editor_overlay
            .prims
            .iter()
            .filter(|p| p.layer == layers::HANDLES || p.layer == layers::HANDLES + 1)
            .count();
        assert!(handles > 0);
        assert!(viewport
            .editor_overlay
            .prims
            .iter()
            .all(|p| p.layer < LAYER));
        // The menu offers the other reader settings, not the one in force.
        let menu = tool.menu_items(&r.session);
        let readers = menu[0]
            .children
            .iter()
            .find(|i| i.id == "shape_editor.readers")
            .unwrap();
        assert_eq!(readers.children.len(), 3);
        assert!(readers
            .children
            .iter()
            .all(|i| i.id != "shape_editor.readers.all"));
    }

    fn deformer(r: &mut Rig, path: &str) -> usize {
        let mover = r.scene.path_id(path).unwrap();
        let deformers = r.scene.deformers();
        deformers.iter().position(|d| d.mover == mover).unwrap()
    }

    #[test]
    fn an_operators_row_opens_the_list_about_its_shapes() {
        let mut r = rig();
        let mut tool = ShapeEditor::default();
        drawn(&mut tool, &mut r);
        tool.on_command(&mut ctx(&mut r), "shape_editor.toggle")
            .unwrap();
        let bulge = deformer(&mut r, "/Rig/Deform/bulge");
        let command = format!("shape_editor.operator.{bulge}");
        assert!(tool.on_command(&mut ctx(&mut r), &command).unwrap());
        drawn(&mut tool, &mut r);
        // Only the pose that drives the operator's one shape, under its
        // interpolator; the spine's twist drives someone else's.
        assert_eq!(names(&tool), ["=ElbowBulge_L", "ElbowSwing_L", "  bent"]);
        assert_eq!(tool.operator(), Some("bulge"));
        assert_eq!(
            tool.summary(),
            "bulge: 1 shapes, 1 poses driving them; 0 firing"
        );
        assert!(tool
            .describe()
            .unwrap()
            .starts_with("shown=true operator=bulge firing=false lines=3 "));
        // Firing poses is the same list, firing only: nothing at rest.
        let command = format!("shape_editor.firing.{bulge}");
        assert!(tool.on_command(&mut ctx(&mut r), &command).unwrap());
        assert!(names(&tool).is_empty());
        set_avar(&mut r, "/Rig/Arm_L/hand_ctl.avars:tx", 1.5);
        drawn(&mut tool, &mut r);
        assert_eq!(names(&tool), ["=ElbowBulge_L", "ElbowSwing_L", "  bent"]);
        // The pose sets that shape, so it is no dial to drag.
        let dial = Vec2::new(tool.panel(r.view.rect).min.x + BAR_X + 20.0, {
            tool.list_top(r.view.rect) + 0.5 * ROW
        });
        assert_eq!(tool.hit(r.view.rect, dial), Some(Part::Held(0)));
        tool.on_gesture(&mut ctx(&mut r), &drag(dial, 0)).unwrap();
        assert!(tool.scrub.is_none());
        let said = r.session.said.take().unwrap();
        assert!(said.contains("bent of ElbowSwing_L"), "{said}");
        // Go is named where it works, and only there.
        let (i, k) = tool.goal(Line::Shape(0)).unwrap();
        assert!(tool.can_go(i, k) && said.ends_with(": Go takes the rig there"));
        let controls = std::mem::take(&mut tool.entries[i].poses[k].controls);
        let said = tool.held_by(0);
        assert!(
            !tool.can_go(i, k) && said.ends_with(": pose elbow by hand"),
            "{said}"
        );
        tool.entries[i].poses[k].controls = controls;
        tool.on_gesture(&mut ctx(&mut r), &drag(dial, 2)).unwrap();
        // A tap on the chip goes back to every interpolator.
        let chip = tool.operator_box(r.view.rect);
        let at = Vec2::new(chip.min.x + 6.0, chip.min.y + 6.0);
        assert_eq!(tool.hit(r.view.rect, at), Some(Part::Operator));
        assert!(tool.on_gesture(&mut ctx(&mut r), &tap(at)).unwrap());
        assert_eq!(tool.operator(), None);
        assert_eq!(
            names(&tool),
            ["ElbowSwing_L", "  bent", "  half"],
            "still firing only"
        );
    }

    fn drag(at: Vec2, phase: u8) -> Gesture {
        let device = PointerDevice::Pen;
        match phase {
            0 => Gesture::DragBegin {
                device,
                point: point(at),
                modifiers: Modifiers::default(),
                buttons: Buttons::default(),
            },
            1 => Gesture::Drag {
                device,
                point: point(at),
            },
            _ => Gesture::DragEnd {
                device,
                point: point(at),
            },
        }
    }

    #[test]
    fn a_shape_no_pose_drives_is_a_dial() {
        let mut r = rig();
        let mut tool = ShapeEditor::default();
        drawn(&mut tool, &mut r);
        let bulge = deformer(&mut r, "/Rig/Deform/bulge");
        // The pose that drives the shape is taken away.
        let shape = r.scene.path_id("/Rig/BlendInputs/ElbowBulge_L").unwrap();
        tool.on_command(&mut ctx(&mut r), &format!("shape_editor.operator.{bulge}"))
            .unwrap();
        for entry in &mut tool.entries {
            entry.poses.retain(|p| p.pose.target != shape);
        }
        drawn(&mut tool, &mut r);
        assert_eq!(names(&tool), ["=ElbowBulge_L"]);
        let panel = tool.panel(r.view.rect);
        let from = Vec2::new(
            panel.min.x + BAR_X + 4.0,
            tool.list_top(r.view.rect) + 0.5 * ROW,
        );
        assert_eq!(tool.hit(r.view.rect, from), Some(Part::Dial(0)));
        let half = Vec2::new(from.x + DIAL_WIDTH * 0.5, from.y);
        tool.on_gesture(&mut ctx(&mut r), &drag(from, 0)).unwrap();
        tool.on_gesture(&mut ctx(&mut r), &drag(half, 1)).unwrap();
        assert_eq!(tool.scrub.unwrap().value, 0.5);
        assert!(tool.on_gesture(&mut ctx(&mut r), &Gesture::Cancel).unwrap());
        assert!(tool.scrub.is_none());
        assert!(r.session.outbox.is_empty(), "let go, not set");
        tool.on_gesture(&mut ctx(&mut r), &drag(from, 0)).unwrap();
        tool.on_gesture(&mut ctx(&mut r), &drag(half, 2)).unwrap();
        assert_eq!(r.session.outbox.len(), 1);
    }

    #[test]
    fn an_operator_with_no_shapes_opens_an_empty_list() {
        let mut r = rig();
        let mut tool = ShapeEditor::default();
        drawn(&mut tool, &mut r);
        let skin = deformer(&mut r, "/Rig/Deform/skin");
        let command = format!("shape_editor.operator.{skin}");
        assert!(tool.on_command(&mut ctx(&mut r), &command).unwrap());
        assert!(names(&tool).is_empty());
        assert_eq!(
            tool.summary(),
            "skin: 0 shapes, 0 poses driving them; 0 firing"
        );
        assert!(!tool
            .on_command(&mut ctx(&mut r), "shape_editor.operator.99")
            .unwrap());
        assert!(tool
            .on_command(&mut ctx(&mut r), "shape_editor.all")
            .unwrap());
        assert_eq!(names(&tool).len(), 2);
    }
}
