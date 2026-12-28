//! Shape Studio: weights and sculpting by hand, on the character.
//!
//! A flick on a mesh puts a brush in the hand. The wheel's hub becomes the
//! bead at the pane's edge, which is the brush; a low strip says what it
//! works on: the mesh, or the joint that owns the skin the wheel was opened
//! on. Nothing else opens, and when the brush is put away both are gone.
//!
//! What a drag means goes by where it begins and what it is made with. On
//! the skin the pen, the left button and, until a pen has been seen, one
//! finger draw; anywhere else, and with a finger after that, a drag turns
//! the camera. With Pick on, a drag or a tap on the skin chooses joints
//! ([`many`]). What is in hand can be several, and whatever works on one works
//! on them all.
//! What a stroke does is fixed as it begins, so a button let go of or a palm
//! the platform takes away changes nothing about it.
//!
//! The widgets are [`ovrig_overlay::studio`]'s, and the weights and points
//! the engine's ([`paint`], [`sculpt`]); this is what joins them. Neither the widgets nor a
//! stroke wait for the scene, so a hand goes on while a commit lands.
//!
//! Replaces the slider panel ([`crate::weights`]) for a skin's joints. The
//! panel still has what this has not: weight objects, their volumes and
//! painted layers, and work on chosen points.

mod brush;
mod contours;
mod listing;
mod look;
mod many;
pub mod paint;
mod pen;
mod pin;
mod road;
mod ruler;
pub mod sculpt;
mod wiggle;

use crate::lasso;
use crate::mesh_in_hand::takes_over;
use crate::{Tool, ToolContext, ToolInfo};
use brush::{pressed, Hold, Kind, Meaning, Task};
use contours::Contours;
use listing::Listing;
use look::Dot;
use many::Gather;
use ovrig_core::{Command, SelectMode, Session, Transaction};
use ovrig_input::{Gesture, StrokePoint, TextInput};
use ovrig_overlay::icons::Icon;
use ovrig_overlay::studio::{
    bead, card, strip, Answer, Bead, BeadEvent, BrushRing, CardRow, Change, Dock, Fix, Group, Hand,
    JointStrip, List, Notice, RingState, ShapeStrip, Slot, Stage, Strip, StripEvent, StripState,
    Subject, Tone, Touch, View, Wait,
};
use ovrig_overlay::{
    layers, MarkingMenu, MenuContent, MenuItem, MenuRow, TextField, TextFieldLayout, TextOutcome,
};
use ovrig_types::{
    other_side, Error, Modifiers, PathId, PointerDevice, Rect, Result, Rgba, Shape, ShapeDeltas,
    ShapeEdit, Status, Vec2,
};
use ovrig_viewport::Viewport;
use paint::{Began, Ended, Paint, Want};
use pen::Pen;
use pin::Pin;
use road::{Road, To};
use ruler::Ruler;
use sculpt::{OfShape, Sculpt};
use std::sync::Arc;
use wiggle::Wiggle;

/// The workspace it works in.
pub const WORKSPACE: &str = "rig.rig";

/// The tool's catalogue entry.
pub const INFO: ToolInfo = ToolInfo {
    id: "studio",
    name: "Shape Studio",
    workspaces: &[ANIMATE, WORKSPACE],
    surface: "Marking menu on a mesh: Sculpt and Weights, and the bead and strip while a brush is in hand",
    milestone: 5,
    replaces: "weightPainter: the joint weights of a skin",
};

/// Where a mesh's menu has a row that comes here.
const ANIMATE: &str = "animate";

/// The tool.
pub fn tool() -> Box<dyn Tool> {
    Box::new(Studio::default())
}

/// The wedges of the wheel on a mesh, in its order, whatever tool each is
/// of: Sculpt is straight up, Weights straight to the right.
pub const WEDGES: [&str; 2] = ["studio.sculpt", "studio.weights"];

/// Opens the rig's own wheel from the brush's; the app runs it.
pub const RIG_MENU: &str = "menu.rig";

/// Where the weight brushes are on their wheel, from the top clockwise. The
/// empty place is a brush that is still to come.
const WHEEL: [Option<Kind>; 8] = [
    Some(Kind::Set),
    Some(Kind::Scale),
    Some(Kind::Add),
    Some(Kind::Average),
    Some(Kind::Smooth),
    None,
    Some(Kind::Subtract),
    Some(Kind::Sharpen),
];

/// What the brush of a shape says while there is no shape in hand.
const NO_SHAPE: &str = "This works on a shape, and in hand is the mesh itself";

/// What the wheel says of a mesh with shapes and none of them on.
const NONE_ON: &str =
    "No shape is on here: pose the rig first, or take the mesh itself in the list";

/// A new pose that takes this much of another's weight says so.
const CHANGED: f32 = 0.1;

/// Offsets shorter than this, in the mesh's units, are tiny.
const TINY: f32 = 1e-4;

/// What has no colour of its own.
const GREY: Rgba = Rgba::new(0.5, 0.5, 0.5, 1.0);

/// The most points marked as ones a shape cannot take along.
const STUCK: usize = 200;

/// How many of the shapes that are on somewhere a list names.
const NAMED: usize = 3;

/// A shape that is on where the wheel was opened.
#[derive(Clone, Debug, PartialEq)]
struct On {
    shape: PathId,
    path: String,
    weight: f32,
}

/// What the wheel on a mesh was opened on.
#[derive(Clone, Debug, Default)]
struct Aimed {
    mesh: Option<PathId>,
    /// A rig moves the mesh.
    rigged: bool,
    /// The mesh has blend shapes.
    shapes: bool,
    /// Those on here, the one that does the most first.
    on: Vec<On>,
    /// The skin that moves it, or why there is none to paint.
    skin: Option<std::result::Result<PathId, String>>,
    /// Where on the screen, and the nearest point of the mesh there.
    at: Option<Vec2>,
    point: Option<u32>,
}

/// A drag of the tool's own.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Drag {
    Stroke(PointerDevice, Meaning),
    Pick(PointerDevice),
    Lasso(PointerDevice),
    Orbit(PointerDevice, Vec2),
}

impl Drag {
    fn device(self) -> PointerDevice {
        match self {
            Drag::Stroke(device, _)
            | Drag::Pick(device)
            | Drag::Lasso(device)
            | Drag::Orbit(device, _) => device,
        }
    }
}

/// What the brush is on.
#[derive(Debug)]
enum Work {
    /// A skin's weights.
    Weights(Box<Paint>),
    /// A mesh's points.
    Sculpt(Box<Sculpt>),
}

impl Work {
    fn pen(&self) -> &Pen {
        match self {
            Work::Weights(paint) => &paint.pen,
            Work::Sculpt(sculpt) => &sculpt.pen,
        }
    }

    fn pen_mut(&mut self) -> &mut Pen {
        match self {
            Work::Weights(paint) => &mut paint.pen,
            Work::Sculpt(sculpt) => &mut sculpt.pen,
        }
    }

    fn ready(&self) -> bool {
        match self {
            Work::Weights(paint) => paint.ready(),
            Work::Sculpt(sculpt) => sculpt.ready(),
        }
    }

    /// Why there is no working on it.
    fn refused(&self) -> Option<&str> {
        match self {
            Work::Weights(paint) => paint.refused.as_deref(),
            Work::Sculpt(sculpt) => sculpt.refused.as_deref(),
        }
    }

    /// Keeps up with the stage. Returns whether it is still there.
    fn keep_up(&mut self, ctx: &mut ToolContext<'_>) -> Result<bool> {
        match self {
            Work::Weights(paint) => paint.keep_up(ctx),
            Work::Sculpt(sculpt) => sculpt.keep_up(ctx),
        }
    }

    fn drop_stroke(&mut self, ctx: &mut ToolContext<'_>) -> bool {
        match self {
            Work::Weights(paint) => paint.drop_stroke(ctx),
            Work::Sculpt(sculpt) => sculpt.drop_stroke(ctx.session),
        }
    }

    fn set_mirror(&mut self, on: bool) {
        match self {
            Work::Weights(paint) => paint.set_mirror(on),
            Work::Sculpt(sculpt) => sculpt.set_mirror(on),
        }
    }

    /// Why strokes go on one side alone though both were asked for, once.
    fn alone(&mut self) -> Option<String> {
        match self {
            Work::Weights(paint) => paint.alone.take(),
            Work::Sculpt(sculpt) => sculpt.alone.take(),
        }
    }

    /// Whether a stroke begun here is to be held until what is in hand is
    /// ready.
    fn not_yet(&mut self, ctx: &mut ToolContext<'_>, at: Vec2) -> bool {
        match self {
            Work::Weights(paint) => paint.not_yet(ctx, at),
            Work::Sculpt(sculpt) => sculpt.not_yet(ctx, at),
        }
    }

    /// What the strip says of it.
    fn strip<'a>(
        &'a self,
        (picking, before): (bool, bool),
        mirror: bool,
        view: View,
        road: &'a Road,
    ) -> StripState<'a> {
        let subject = match self {
            Work::Weights(paint) => joint_strip(paint, picking, view),
            Work::Sculpt(sculpt) => Subject::Shape(ShapeStrip {
                name: sculpt.title(),
                exists: sculpt.of.is_some(),
                weight: sculpt.of.as_ref().map_or(0.0, |of| of.shape.weight),
                before,
                held: sculpt.held,
                scrub: road.scrubber().filter(|_| !sculpt.held),
                group: shape_group(sculpt),
            }),
        };
        StripState {
            subject,
            mirror,
            refused: self.refused(),
            waits: false,
            list: false,
            hidden: 0,
        }
    }

    /// How the scene stands for the bead.
    fn wait(&self, landing: bool) -> Wait {
        let standing = matches!(self, Work::Sculpt(sculpt) if sculpt.standing());
        if landing {
            Wait::Landing
        } else if standing && self.refused().is_none() {
            Wait::Opening
        } else if self.ready() || self.refused().is_some() {
            Wait::None
        } else {
            Wait::Opening
        }
    }
}

/// An edit of shapes on its way to the stage.
#[derive(Clone, Debug)]
struct Making {
    /// The mesh whose shape is taken in hand when it is there.
    take: Option<PathId>,
    /// Its transaction's label.
    label: String,
    /// What it is mirrored to.
    onto: String,
    /// The shape it gives another name, which is another prim.
    renames: Option<PathId>,
    /// The shape in hand that it changes, where it makes none.
    alters: Option<PathId>,
    /// The tool that had the mesh when it was asked for.
    panel: &'static str,
    /// Whether the user has since gone to something else, or put the brush
    /// away: it is then not taken in hand.
    left: bool,
}

/// What was put away, to be taken up again.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Last {
    /// A skin on a mesh, and the joints.
    Skin(PathId, PathId, Vec<usize>),
    /// A mesh, or shapes of it.
    Mesh(PathId, Vec<PathId>),
}

/// The tool.
#[derive(Default)]
struct Studio {
    work: Option<Work>,
    hold: Hold,
    view: View,
    mirror: bool,
    dock: Dock,
    /// The user asked for less motion.
    calm: bool,
    bead: Bead,
    strip: Strip,
    ring: BrushRing,
    notice: Notice,
    ruler: Ruler,
    wiggle: Wiggle,
    contours: Contours,
    drag: Option<Drag>,
    /// The contacts on the widgets, as they last were.
    touched: Vec<Touch>,
    /// Where a pointer that shows the brush is.
    pointer: Option<Vec2>,
    /// The skin says no to a stroke here.
    refused: bool,
    /// A pen has been seen: fingers only turn the camera from then on.
    pen_seen: bool,
    /// The names beside the bead have been shown.
    introduced: bool,
    /// The brush's own wheel is to open here.
    wheel: Option<Vec2>,
    /// The shape's wheel is to.
    shape_wheel: Option<Vec2>,
    /// The wheel last opened of the tool's own is the shape's.
    on_shape: bool,
    /// The brush's own wheel was last opened on the skin, not on the bead.
    on_skin: bool,
    /// A marking menu is open.
    menu: bool,
    aimed: Aimed,
    /// The joints to choose from, where they are on screen.
    dots: Vec<Dot>,
    /// The dot just reached, swelling.
    swell: f32,
    /// Joints being gathered.
    gather: Gather,
    /// The list of what there is to have in hand, and its rows.
    card: List,
    /// What last touched a widget.
    by: Option<PointerDevice>,
    listing: Listing,
    /// The joints whose weights are kept as they are, whatever brush is out.
    locks: Vec<PathId>,
    last: Option<Last>,
    /// The way to the shape's pose.
    road: Road,
    /// What the scene is held at.
    pin: Pin,
    /// The offsets that were copied, and of what.
    copied: Option<(String, Arc<ShapeDeltas>)>,
    /// An edit of shapes that is landing.
    making: Option<Making>,
    /// When one was last refused: what was drawn meanwhile was for a shape
    /// there is not.
    unmade: f64,
    /// Shapes that were given another name and what they were then, for an
    /// undo or a redo that goes from one to the other.
    renamed: Vec<[PathId; 2]>,
    /// The new name of the shape in hand, while it is typed.
    naming: Option<TextField>,
    /// Whose drags were left to another tool, until they end.
    declined: Vec<PointerDevice>,
    /// A mesh put away whose last stroke may still be on its way.
    left: Option<PathId>,
    clock: Option<f64>,
    undo: usize,
    /// A stroke of the tool's is on its way to the stage.
    landing: bool,
}

/// The skin whose weights a brush on `mesh` paints: the last in the order
/// they run of the ones an edit can set.
fn skin_of(ctx: &mut ToolContext<'_>, mesh: PathId) -> std::result::Result<PathId, String> {
    let mut skins: Vec<(bool, i32, PathId)> = ctx
        .scene
        .deformers()
        .iter()
        .filter(|d| d.mesh == mesh)
        .map(|d| (d.enabled, d.ordinal, d.mover))
        .collect();
    skins.sort_unstable_by_key(|(on, ordinal, _)| (*on, *ordinal));
    let mut why = "This mesh has no skin to paint";
    for (_, _, mover) in skins.into_iter().rev() {
        if ctx.scene.skin_influences(mover).is_empty() {
            continue;
        }
        if ctx.scene.skin_layout(mover).is_some_and(|l| l.editable) {
            return Ok(mover);
        }
        why = "This skin's weights cannot be edited here";
    }
    Err(why.to_string())
}

/// The shapes that are on for a mesh, or for one point of it, enough to be
/// sculpted: the one that moves it the farthest first.
fn on_here(ctx: &mut ToolContext<'_>, mesh: PathId, point: Option<u32>) -> Vec<On> {
    let mut firing = ctx.scene.firing(mesh, point.as_slice());
    firing.retain(|on| on.weight >= sculpt::LEAST);
    firing.sort_by(|a, b| b.offset.total_cmp(&a.offset));
    let mut on = |on: &ovrig_types::FiringShape| On {
        shape: on.shape,
        path: ctx.scene.path_text(on.shape).unwrap_or_default(),
        weight: on.weight,
    };
    firing.iter().map(&mut on).collect()
}

/// Every shape of a mesh, whichever operator adds it.
fn shapes_of(ctx: &mut ToolContext<'_>, mesh: PathId) -> Vec<Shape> {
    let movers = ctx.scene.shape_movers(mesh).into_iter();
    movers.flat_map(|mover| ctx.scene.shapes(mover)).collect()
}

/// The joint that the pose of a shape goes by.
fn driver_of(ctx: &mut ToolContext<'_>, mesh: PathId, shape: PathId) -> Option<PathId> {
    let shapes = shapes_of(ctx, mesh);
    let pose = shapes.iter().find(|s| s.prim == shape)?.driver?;
    let path = ctx.scene.path_text(pose).ok()?;
    let at = ctx.scene.path_id(path.rsplit_once('/')?.0).ok()?;
    let readers = ctx.scene.pose_interpolators();
    let reader = readers.iter().find(|reader| reader.interpolator == at)?;
    Some(reader.driver).filter(|driver| driver.is_valid())
}

/// A name none of the shapes has.
fn unused(shapes: &[Shape], name: &str) -> String {
    let taken = |name: &str| shapes.iter().any(|shape| shape.name == name);
    let mut names = std::iter::once(name.to_string());
    let more = (2..).map(|n| format!("{name}_{n}"));
    names.find(|n| !taken(n)).unwrap_or_else(|| {
        let mut more = more;
        more.find(|n| !taken(n)).unwrap_or_default()
    })
}

/// The last part of a path.
fn leaf(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// What a stroke did to a joint's weights, for the history.
fn did(meaning: Meaning) -> &'static str {
    match (meaning.kind, meaning.opposite) {
        (Kind::Add, false) | (Kind::Subtract, true) => "Add weight to",
        (Kind::Subtract, false) | (Kind::Add, true) => "Take weight from",
        (Kind::Set, _) => "Set the weight of",
        (Kind::Scale, _) => "Scale the weight of",
        (Kind::Sharpen, false) | (Kind::Smooth, true) => "Sharpen the weight of",
        (Kind::Average, _) => "Average the weight of",
        _ => "Smooth the weight of",
    }
}

/// A brush on a wheel.
fn item(kind: Kind) -> MenuItem {
    let task = match kind.task() {
        Task::Weights => "weight",
        Task::Sculpt => "sculpt",
    };
    MenuItem::new(&format!("studio.{task}.{}", kind.word()), kind.label()).with_icon(kind.icon())
}

fn on_off(word: &str, now: bool) -> Result<bool> {
    match word {
        "on" => Ok(true),
        "off" => Ok(false),
        "" => Ok(!now),
        _ => Err(Error::new(Status::InvalidArgument, "not on or off")),
    }
}

fn number(word: &str) -> Result<f32> {
    word.trim()
        .parse::<f32>()
        .ok()
        .filter(|v| v.is_finite())
        .ok_or_else(|| Error::new(Status::InvalidArgument, format!("not a number: {word}")))
}

fn view_word(view: View) -> &'static str {
    match view {
        View::One => "one",
        View::All => "all",
        View::Lines => "lines",
    }
}

/// The shapes in hand, when there are several.
fn shape_group(sculpt: &Sculpt) -> Option<Group<'_>> {
    if sculpt.names.len() < 2 {
        return None;
    }
    let mut weights = [0.0; 3];
    for (to, of) in weights.iter_mut().zip(sculpt.shapes()) {
        *to = of.shape.weight;
    }
    Some(Group {
        names: &sculpt.names,
        hues: [GREY; 3],
        weights,
    })
}

/// The joints in hand, when there are several.
fn joint_group(paint: &Paint) -> Option<Group<'_>> {
    if paint.names.len() < 2 {
        return None;
    }
    let mut hues = [GREY; 3];
    for (to, joint) in hues.iter_mut().zip(paint.hand()) {
        *to = paint.joints.get(joint).map_or(GREY, |j| j.hue);
    }
    Some(Group {
        names: &paint.names,
        hues,
        weights: [0.0; 3],
    })
}

/// What the strip says of a skin in hand.
fn joint_strip(paint: &Paint, picking: bool, view: View) -> Subject<'_> {
    let group = joint_group(paint);
    let locks = paint.locks();
    // One under a hand that is choosing is what it would be about.
    let hover = paint.lit.filter(|_| picking && group.is_none());
    let shown = hover.unwrap_or(paint.joint);
    let joint = paint.joints.get(shown);
    Subject::Joint(JointStrip {
        name: joint.map_or("", |j| j.name()),
        hue: joint.map_or(GREY, |j| j.hue),
        points: paint.count,
        partner: paint
            .partner
            .and_then(|j| paint.joints.get(j))
            .map(|j| j.name()),
        locked: match group {
            Some(group) => locks == group.names.len(),
            None => joint.is_some_and(|j| j.locked),
        },
        picking,
        view,
        group,
        locks,
    })
}

impl Studio {
    fn open(&self) -> bool {
        self.work.is_some()
    }

    fn paint(&self) -> Option<&Paint> {
        match &self.work {
            Some(Work::Weights(paint)) => Some(paint),
            _ => None,
        }
    }

    fn paint_mut(&mut self) -> Option<&mut Paint> {
        match &mut self.work {
            Some(Work::Weights(paint)) => Some(paint),
            _ => None,
        }
    }

    fn stage(&self, pane: Rect) -> Stage {
        Stage {
            pane,
            dock: self.dock,
            open: self.open(),
            menu: self.menu,
            stroke: self.work.as_ref().and_then(|w| w.pen().stroke_at()),
            calm: self.calm,
        }
    }

    /// A drag or a tap on the skin chooses a joint, and draws nothing.
    fn picking(&self) -> bool {
        self.hold.on(Slot::Look) && self.paint().is_some()
    }

    /// Before is on: the shape in hand is off, to see what was there.
    fn before(&self) -> bool {
        self.hold.on(Slot::Look) && self.shape().is_some()
    }

    /// What the third button does, of its two.
    fn looking(&self) -> (bool, bool) {
        (self.picking(), self.before())
    }

    fn sculpt(&self) -> Option<&Sculpt> {
        match &self.work {
            Some(Work::Sculpt(sculpt)) => Some(sculpt),
            _ => None,
        }
    }

    fn sculpt_mut(&mut self) -> Option<&mut Sculpt> {
        match &mut self.work {
            Some(Work::Sculpt(sculpt)) => Some(sculpt),
            _ => None,
        }
    }

    /// The shape in hand.
    fn shape(&self) -> Option<&OfShape> {
        self.sculpt()?.of.as_ref()
    }

    /// The weights are shown so while a joint is chosen; otherwise as the
    /// user has them.
    fn shown_as(&self) -> View {
        if self.picking() {
            View::All
        } else {
            self.view
        }
    }

    /// Puts a brush in the hand on what the wheel was opened on, or on what
    /// is selected. `itself` has a mesh with shapes sculpted all the same.
    fn take(&mut self, ctx: &mut ToolContext<'_>, kind: Kind, itself: bool) -> Result<()> {
        let asked = std::mem::take(&mut self.aimed);
        let task = match self.work {
            Some(Work::Weights(_)) => Some(Task::Weights),
            Some(Work::Sculpt(_)) => Some(Task::Sculpt),
            None => None,
        };
        if task == Some(kind.task()) && asked.at.is_none() && !itself {
            // The brush's own wheel: what it works on stays.
            if kind.of_shape() && self.shape().is_none() {
                return Err(Error::new(Status::InvalidArgument, NO_SHAPE));
            }
            self.hold.take(kind);
            return Ok(());
        }
        let refuse = |why: &str| Err(Error::new(Status::InvalidArgument, why));
        let mesh = asked.mesh.or_else(|| {
            let lead = ctx.session.selection.lead()?;
            let deformers = ctx.scene.deformers();
            crate::deformer_toggles::focus(&deformers, Some(lead)).or_else(|| {
                let info = ctx.scene.prim_info(lead)?;
                (info.type_name == "Mesh").then_some(lead)
            })
        });
        let Some(mesh) = mesh else {
            return refuse("Open the wheel on a mesh to take a brush to it");
        };
        match kind.task() {
            Task::Weights => {
                let mover = match asked.skin.unwrap_or_else(|| skin_of(ctx, mesh)) {
                    Ok(mover) => mover,
                    Err(why) => return refuse(&why),
                };
                let last = match &self.last {
                    Some(Last::Skin(last, _, joints)) if *last == mover => joints.clone(),
                    _ => Vec::new(),
                };
                match asked.point {
                    Some(point) => self.hold_skin(ctx, mover, mesh, Want::Owner(point)),
                    None => self.hold_again(ctx, mover, mesh, &last),
                }
            }
            Task::Sculpt => {
                let shaped = !itself && ctx.scene.shape_mover(mesh).is_some();
                let on = match asked.at {
                    _ if !shaped => Vec::new(),
                    Some(_) => asked.on,
                    None => on_here(ctx, mesh, None),
                };
                let shape = on.first().map(|on| on.shape);
                if shaped && shape.is_none() {
                    return refuse(NONE_ON);
                }
                if kind.of_shape() && !shaped {
                    return refuse(NO_SHAPE);
                }
                self.hold_shapes(ctx, mesh, shape.as_slice());
            }
        }
        self.listing.touched(asked.point.into_iter().collect());
        self.hold.take(kind);
        if let Some(from) = asked.at {
            self.bead.arrive(from);
        }
        Ok(())
    }

    /// Has a skin in hand, with the bead and the strip.
    fn hold_skin(&mut self, ctx: &mut ToolContext<'_>, mover: PathId, mesh: PathId, want: Want) {
        self.settle_down(ctx);
        let view = self.view;
        let same = self.paint_mut().filter(|p| p.mover == mover);
        match (same, want) {
            (Some(paint), Want::Joint(joint)) => paint.choose(joint),
            (Some(paint), Want::Owner(point)) if paint.ready() => {
                if let Some(joint) = paint.owner(point) {
                    paint.choose(joint);
                }
            }
            _ => {
                let paint = Paint::open(ctx, mover, mesh, want, view, &self.locks);
                self.turn_to(Some(Work::Weights(Box::new(paint))));
                self.mirror = false;
            }
        }
        self.taken(ctx);
    }

    /// Has the joints in hand that were, the first leading.
    fn hold_again(
        &mut self,
        ctx: &mut ToolContext<'_>,
        mover: PathId,
        mesh: PathId,
        joints: &[usize],
    ) {
        let lead = joints.first().copied().unwrap_or(0);
        self.hold_skin(ctx, mover, mesh, Want::Joint(lead));
        if let Some(paint) = self.paint_mut().filter(|_| joints.len() > 1) {
            paint.gather(joints);
        }
    }

    /// Has a mesh's own points in hand, or shapes of it, with the bead and
    /// the strip. The first of several leads.
    fn hold_shapes(&mut self, ctx: &mut ToolContext<'_>, mesh: PathId, shapes: &[PathId]) {
        self.settle_down(ctx);
        let same = |s: &Sculpt| s.mesh == mesh && s.prims() == shapes;
        let more = |s: &&mut Sculpt| s.mesh == mesh && s.of.is_some() && !shapes.is_empty();
        if self.sculpt().is_some_and(same) {
        } else if let Some(sculpt) = self.sculpt_mut().filter(more) {
            // The same mesh: what is held on stays so, and the mirror.
            sculpt.gather(ctx, shapes);
            self.naming = None;
        } else {
            let sculpt = Sculpt::open(ctx, mesh, shapes);
            self.turn_to(Some(Work::Sculpt(Box::new(sculpt))));
            self.mirror = false;
        }
        // The skin is seen as it is.
        ctx.session.heat = None;
        self.taken(ctx);
    }

    fn taken(&mut self, ctx: &mut ToolContext<'_>) {
        self.leave();
        ctx.session.mesh_panel = INFO.id;
        ctx.session.mesh_panel_rect = None;
        self.notice.clear();
        self.refused = false;
        if !std::mem::replace(&mut self.introduced, true) {
            self.bead.introduce();
        }
    }

    /// Lets go of everything a hand has under way, as if it had been taken
    /// away.
    fn settle_down(&mut self, ctx: &mut ToolContext<'_>) {
        self.drop_drag(ctx);
        self.wiggle.drop();
        self.road.scrub(None);
        let stage = self.stage(ctx.view.rect);
        let Some(work) = &self.work else { return };
        let bead = self.hold.bead(Wait::None, false);
        let state = work.strip(self.looking(), self.mirror, self.view, &self.road);
        let events = self.bead.drop_all(&stage, &bead);
        self.strip.drop_all(&stage, &state);
        for event in events {
            self.bead_did(event);
        }
        self.ruler = Ruler::default();
        self.hold.held = [false; 3];
    }

    /// Has something else in hand, or nothing. The mesh that was sculpted is
    /// shown as it is held until its strokes have landed ([`Studio::let_go`]).
    fn turn_to(&mut self, work: Option<Work>) -> Option<Work> {
        let of = |work: &Work| match work {
            Work::Weights(paint) => paint.mover,
            Work::Sculpt(sculpt) => sculpt.mesh,
        };
        if work.as_ref().map(of) != self.work.as_ref().map(of) {
            self.listing.elsewhere();
        }
        if let Some(Work::Sculpt(sculpt)) = &self.work {
            self.left = Some(sculpt.mesh);
        }
        self.note_locks();
        self.naming = None;
        std::mem::replace(&mut self.work, work)
    }

    /// Keeps the locks of the skin in hand for when it is again.
    fn note_locks(&mut self) {
        let Some(Work::Weights(paint)) = &self.work else {
            return;
        };
        for joint in &paint.joints {
            self.locks.retain(|prim| *prim != joint.prim);
            if joint.locked {
                self.locks.push(joint.prim);
            }
        }
    }

    /// Has the stage's own points shown again on a mesh that is no longer in
    /// hand, once every stroke on it is there.
    fn let_go(&mut self, ctx: &mut ToolContext<'_>) {
        if ctx.session.unsettled() {
            return;
        }
        let Some(mesh) = self.left.take() else {
            return;
        };
        let stroking = self.work.as_ref().is_some_and(|w| w.pen().stroking());
        if !(stroking && self.sculpt().is_some_and(|s| s.mesh == mesh)) {
            sculpt::release(ctx.session, mesh);
        }
    }

    /// Puts the brush away.
    fn close(&mut self, ctx: &mut ToolContext<'_>) {
        if self.open() {
            self.leave();
        }
        self.settle_down(ctx);
        self.hold.kept = [false; 3];
        self.pointer = None;
        self.wheel = None;
        self.dots.clear();
        self.contours = Contours::default();
        self.card.close();
        self.notice.clear();
        self.last = match self.turn_to(None) {
            Some(Work::Weights(paint)) => {
                Some(Last::Skin(paint.mover, paint.mesh, paint.hand().collect()))
            }
            Some(Work::Sculpt(sculpt)) => Some(Last::Mesh(sculpt.mesh, sculpt.prims())),
            None => self.last.take(),
        };
        // Another tool that has taken the mesh keeps its colours on it.
        if ctx.session.mesh_panel == INFO.id {
            ctx.session.mesh_panel = "";
            ctx.session.heat = None;
            ctx.session.mesh_panel_rect = None;
        }
    }

    /// Drops the drag under way. Returns whether there was one that did
    /// something.
    fn drop_drag(&mut self, ctx: &mut ToolContext<'_>) -> bool {
        let drag = self.drag.take();
        if let Some(work) = &mut self.work {
            work.drop_stroke(ctx);
        }
        if let Some(paint) = self.paint_mut() {
            paint.light(None);
        }
        if matches!(drag, Some(Drag::Pick(_) | Drag::Lasso(_))) {
            self.drop_gather();
        }
        matches!(
            drag,
            Some(Drag::Stroke(..) | Drag::Pick(_) | Drag::Lasso(_))
        )
    }

    /// Paints another joint. A hand on the strip was on the one before.
    fn choose(&mut self, ctx: &mut ToolContext<'_>, joint: usize) {
        self.leave();
        self.drop_drag(ctx);
        self.hold_joints(ctx, &[joint]);
    }

    /// Finds a joint by its path or its name.
    fn joint_named(&self, name: &str) -> Result<usize> {
        self.paint()
            .and_then(|paint| {
                let by = |f: &dyn Fn(&paint::Joint) -> bool| paint.joints.iter().position(f);
                by(&|j| j.path == name).or_else(|| by(&|j| j.name() == name))
            })
            .ok_or_else(|| Error::new(Status::NotFound, format!("the skin has no joint {name}")))
    }

    fn lock(&mut self, joint: usize, on: bool) {
        if let Some(joint) = self.paint_mut().and_then(|p| p.joints.get_mut(joint)) {
            joint.locked = on;
        }
        self.notice.clear();
        self.refused = false;
    }

    /// Says why something was not done.
    fn refuse(&mut self, why: &str) {
        self.notice.say(why, false);
        self.refused = true;
    }

    /// Holds the shape on whatever the rig does, or lets it go.
    fn hold_on(&mut self, on: bool) {
        self.road.scrub(None);
        if let Some(sculpt) = self.sculpt_mut().filter(|s| s.of.is_some()) {
            sculpt.held = on;
        }
        self.notice.clear();
        self.refused = false;
    }

    /// Takes the rig to the shape's pose, or to rest.
    fn go(&mut self, to: To) {
        let Some(of) = self.shape() else {
            return self.refuse(NO_SHAPE);
        };
        if of.shape.driver.is_none() {
            let why = format!("No pose drives {}: hold it on instead", of.shape.name);
            return self.notice.say(&why, false);
        }
        // Held on, the shape would seem to be there wherever the rig is.
        self.hold_on(false);
        self.road.go(to);
    }

    /// Sends an edit of shapes to the stage as one step.
    fn make(
        &mut self,
        ctx: &mut ToolContext<'_>,
        label: String,
        edits: Vec<ShapeEdit>,
        take: Option<PathId>,
    ) {
        self.drop_drag(ctx);
        self.making = Some(Making {
            take,
            label: label.clone(),
            onto: String::new(),
            renames: None,
            alters: (self.shape().map(|of| of.shape.prim)).filter(|_| take.is_none()),
            panel: ctx.session.mesh_panel,
            left: false,
        });
        ctx.session.refused = None;
        // Seconds, for some: what is drawn meanwhile is held for the shape.
        self.notice.wait(&match edits.first() {
            Some(ShapeEdit::InBetween { .. }) => "Making the in-between...".to_string(),
            _ if take.is_some() => "Making the shape...".to_string(),
            _ => format!("{label}..."),
        });
        self.refused = false;
        let commands = edits.into_iter().map(Command::Shape).collect();
        ctx.session.commit(Transaction { label, commands }, false);
    }

    /// The user takes something else in hand, or nothing: what is being made
    /// does not come between, and what is drawn from here on is not for it.
    fn leave(&mut self) {
        if let Some(making) = &mut self.making {
            making.left = true;
        }
        self.unmade = 0.0;
    }

    /// Whether what is drawn waits for an edit of shapes on its way: it is
    /// for what that makes, or on a shape that it changes.
    fn waits(&self) -> bool {
        let of = self.shape().map(|of| &of.shape);
        self.making.as_ref().is_some_and(|making| {
            let changes = |of: &Shape| {
                let prim = Some(of.prim);
                prim == making.alters || prim == making.renames || of.name == making.onto
            };
            !making.left || of.is_some_and(changes)
        })
    }

    /// The edit is on the stage, or was refused.
    fn made(&mut self, ctx: &mut ToolContext<'_>, making: &Making) {
        let result = ctx.scene.shape_result().unwrap_or_default();
        let other = ctx.session.mesh_panel;
        let left = making.left
            || ctx.session.workspace != WORKSPACE
            || !["", INFO.id, making.panel].contains(&other);
        if !left {
            self.notice.clear();
        }
        let refused = ctx.session.refused.take();
        if let Some((_, why)) = refused.filter(|(label, _)| *label == making.label) {
            // The scene says it for people where it can.
            let why = if result.reason.is_empty() {
                &why
            } else {
                &result.reason
            };
            if left {
                // Not the business of what is in hand now.
                ctx.session.said = Some(why.clone());
                return;
            }
            self.unmade = self.clock.unwrap_or_default();
            return self.refuse(why);
        }
        let there = |(mesh, shape): &(PathId, PathId)| {
            // It may have been taken back already.
            shapes_of(ctx, *mesh).iter().any(|s| s.prim == *shape)
        };
        self.renamed
            .extend(making.renames.zip(result.prim).map(|(a, b)| [a, b]));
        if let Some((mesh, shape)) = (making.take.filter(|_| !left))
            .zip(result.prim)
            .filter(there)
        {
            self.hold_shapes(ctx, mesh, &[shape]);
            if self.hold.kind.task() != Task::Sculpt {
                self.hold.take(Kind::Grab);
            }
        }
        if let Some(pose) = result
            .most_changed
            .filter(|_| result.largest_change > CHANGED)
        {
            let path = ctx.scene.path_text(pose).unwrap_or_default();
            let (name, by) = (leaf(&path), result.largest_change);
            let say = format!("The new pose takes up to {by:.2} of {name} on the way to it");
            self.notice.say(&say, false);
        } else if !making.onto.is_empty() {
            let mut say = format!("Mirrored to {}", making.onto);
            let alone: usize = result.items.iter().map(|i| i.unmatched.len()).sum();
            if alone > 0 {
                say += &format!(": {alone} points have no other side");
            }
            self.notice.say(&say, false);
        }
    }

    /// Takes in hand what the shape that is gone is called now, after an
    /// undo or a redo of a new name. Returns whether there is one.
    fn follow(&mut self, ctx: &mut ToolContext<'_>) -> bool {
        let Some((mesh, gone)) = self
            .sculpt()
            .and_then(|s| Some((s.mesh, s.of.as_ref()?.shape.prim)))
        else {
            return false;
        };
        let shapes = shapes_of(ctx, mesh);
        let other = |[a, b]: &[PathId; 2]| match gone {
            gone if gone == *a => Some(*b),
            gone if gone == *b => Some(*a),
            _ => None,
        };
        let there = |shape: &PathId| shapes.iter().any(|s| s.prim == *shape);
        let Some(now) = self.renamed.iter().rev().filter_map(other).find(there) else {
            return false;
        };
        self.hold_shapes(ctx, mesh, &[now]);
        true
    }

    /// A shape that a new pose where the rig is drives.
    fn new_shape(&mut self, ctx: &mut ToolContext<'_>, mesh: PathId, on: &[On], name: &str) {
        if self.road.moving() {
            return self.refuse("The rig is still on its way to a pose");
        }
        // It goes by what the shape in hand goes by, or the one that is most
        // on where the wheel was opened: that is the joint being worked on.
        let near = self.shape().map(|of| of.shape.prim);
        let near = near.or_else(|| on.first().map(|on| on.shape));
        let driver = near.and_then(|near| driver_of(ctx, mesh, near));
        let edit = ShapeEdit::CreateAtPose {
            mesh,
            driver,
            name: name.into(),
        };
        self.make(ctx, "New shape at this pose".into(), vec![edit], Some(mesh));
    }

    /// A shape that is on as far as two others both are.
    fn combine(&mut self, ctx: &mut ToolContext<'_>, mesh: PathId, of: [PathId; 2]) -> Result<()> {
        let none = || Error::new(Status::NotFound, "no such shapes");
        let shapes = shapes_of(ctx, mesh);
        let name = |prim: PathId| shapes.iter().find(|s| s.prim == prim).map(|s| &s.name);
        let (a, b) = (name(of[0]).ok_or_else(none)?, name(of[1]).ok_or_else(none)?);
        let label = format!("Combine {a} and {b}");
        let name = unused(&shapes, &format!("{a}_{b}"));
        let edits = vec![ShapeEdit::Create {
            mesh,
            name,
            shapes: of.to_vec(),
            minimum: false,
        }];
        self.make(ctx, label, edits, Some(mesh));
        Ok(())
    }

    /// Runs one of the edits of the shape in hand.
    fn edit_shape(&mut self, ctx: &mut ToolContext<'_>, edit: &str, word: &str) -> Result<bool> {
        let refused = |why: String| Err(Error::new(Status::InvalidArgument, why));
        let Some(Work::Sculpt(sculpt)) = &self.work else {
            return refused(NO_SHAPE.into());
        };
        let mesh = sculpt.mesh;
        let Some((mover, shape)) = sculpt.of.as_ref().map(|of| (of.mover, of.shape.clone())) else {
            return refused(NO_SHAPE.into());
        };
        let prim = shape.prim;
        match edit {
            "inbetween" => {
                let Some(activation) = self.road.new_sample() else {
                    return refused(format!(
                        "{} is at {:.2}: an in-between goes where it is partly on and has no sample",
                        shape.name, shape.weight
                    ));
                };
                let edit = ShapeEdit::InBetween {
                    shape: prim,
                    activation,
                };
                let label = format!("In-between of {} at {activation:.2}", shape.name);
                self.make(ctx, label, vec![edit], None);
            }
            "combine" => {
                let on = on_here(ctx, mesh, None);
                let Some(other) = on.iter().find(|on| on.shape != prim) else {
                    return refused(
                        "Combining takes a second shape that is on in this pose".into(),
                    );
                };
                if shape.weight < sculpt::LEAST {
                    return refused(format!("{} is not on in this pose", shape.name));
                }
                self.combine(ctx, mesh, [prim, other.shape])?;
            }
            "mirror" => {
                let Some(onto) = other_side(&shape.name) else {
                    return refused(format!("The name {} has no side to mirror to", shape.name));
                };
                let shapes = ctx.scene.shapes(mover);
                let Some(other) = shapes.iter().find(|s| s.name == onto) else {
                    return refused(format!("There is no {onto} to mirror to"));
                };
                let mut samples = Vec::new();
                for sample in &shape.samples {
                    let near = |s: &&ovrig_types::ShapeSample| {
                        (s.activation - sample.activation).abs() < 1e-3
                    };
                    let Some(to) = other.samples.iter().find(near) else {
                        let at = sample.activation;
                        return refused(format!("{onto} has no in-between at {at:.2}"));
                    };
                    samples.push((sample.prim, Some(to.prim)));
                }
                let edit = ShapeEdit::Mirror {
                    samples,
                    axis: 0,
                    flip: true,
                    from_positive: false,
                };
                let label = format!("Mirror {} to {onto}", shape.name);
                self.make(ctx, label, vec![edit], None);
                if let Some(making) = &mut self.making {
                    making.onto = onto;
                }
            }
            "rename" | "duplicate" => {
                let copies = edit == "duplicate";
                let shapes = ctx.scene.shapes(mover);
                let name = match word {
                    "" if copies => unused(&shapes, &format!("{}_copy", shape.name)),
                    "" => {
                        self.naming = Some(TextField::new("Name of the shape", &shape.name));
                        return Ok(true);
                    }
                    word => word.to_string(),
                };
                let (label, edit) = if copies {
                    let label = format!("Duplicate {}", shape.name);
                    let shapes = vec![(prim, name)];
                    (label, ShapeEdit::Duplicate { shapes })
                } else {
                    let label = format!("Rename {} to {name}", shape.name);
                    (label, ShapeEdit::Rename { shape: prim, name })
                };
                self.make(ctx, label, vec![edit], Some(mesh));
                if let Some(making) = self.making.as_mut().filter(|_| !copies) {
                    making.renames = Some(prim);
                }
            }
            "copy" => {
                let sample = sculpt.of.as_ref().and_then(OfShape::into);
                let deltas = sample.and_then(|sample| ctx.scene.shape_deltas(sample.prim));
                let Some(deltas) = deltas else {
                    return refused(format!("{} has nothing to copy", shape.name));
                };
                self.notice.say(&format!("Copied {}", shape.name), false);
                self.copied = Some((shape.name, Arc::new(deltas)));
            }
            "paste_add" | "paste_over" | "prune" => {
                let Some(sample) = sculpt.of.as_ref().and_then(OfShape::into) else {
                    return refused(format!("{} has no sample", shape.name));
                };
                let sample = sample.prim;
                let (label, edit) = if edit == "prune" {
                    let label = format!("Drop tiny offsets of {}", shape.name);
                    let tolerance = TINY;
                    let samples = vec![sample];
                    (label, ShapeEdit::Prune { samples, tolerance })
                } else {
                    let Some((from, deltas)) = self.copied.clone() else {
                        return refused("Nothing is copied yet".into());
                    };
                    let add = edit == "paste_add";
                    let how = if add { "Add" } else { "Paste" };
                    let label = format!("{how} {from} to {}", shape.name);
                    let edit = ShapeEdit::Paste {
                        samples: vec![(sample, deltas)],
                        add,
                    };
                    (label, edit)
                };
                self.make(ctx, label, vec![edit], None);
            }
            "delete" => {
                let label = format!("Delete {}", shape.name);
                self.make(
                    ctx,
                    label,
                    vec![ShapeEdit::Remove { prims: vec![prim] }],
                    None,
                );
            }
            _ => return Ok(false),
        }
        Ok(true)
    }

    /// Strokes on both sides, or on one; the engine finds the other side. A
    /// shape of one side is mirrored as it is to its partner instead.
    fn set_mirror(&mut self, ctx: &mut ToolContext<'_>, on: bool) {
        // What is of one side has the other as a shape of its own.
        if on
            && self
                .shape()
                .is_some_and(|of| other_side(&of.shape.name).is_some())
        {
            self.notice.clear();
            if let Err(error) = self.edit_shape(ctx, "mirror", "") {
                self.refuse(&error.message);
            }
            return;
        }
        let Some(work) = &mut self.work else {
            return;
        };
        work.set_mirror(on);
        self.mirror = on;
        self.notice.clear();
        self.refused = false;
        self.paired();
    }

    /// Says that what is in hand has no other side, once that is known.
    fn paired(&mut self) {
        if let Some(why) = self.work.as_mut().and_then(Work::alone) {
            self.mirror = false;
            self.refuse(&why);
        }
    }

    // The widgets.

    /// Whether a contact that lands here is a widget's.
    fn on_widget(&self, pane: Rect, at: Vec2) -> bool {
        let Some(work) = &self.work else {
            return false;
        };
        let stage = self.stage(pane);
        let state = work.strip(self.looking(), self.mirror, self.view, &self.road);
        let listed = || {
            let strip = strip::places(&stage, &state.subject).strip;
            let list = self.listing.state(self.paint().is_some());
            self.card.hit(at, &stage, strip, &list)
        };
        !self.menu
            && (self.notice.hit(at, &stage).is_some()
                || listed()
                || self.bead.hit(at, &stage).is_some()
                || self.strip.hit(at, &stage, &state).is_some()
                || self.ruler_place(&stage).is_some_and(|r| r.contains(at)))
    }

    /// Where the value ruler is, for a brush that goes by one.
    fn ruler_place(&self, stage: &Stage) -> Option<Rect> {
        let work = self.work.as_ref()?;
        self.hold.kind.most()?;
        let state = work.strip((false, false), false, View::One, &self.road);
        Some(ruler::place(stage, &state.subject))
    }

    /// A contact on a widget landed, moved or is gone.
    fn touch(&mut self, ctx: &mut ToolContext<'_>, touch: Touch, phase: Phase) {
        let stage = self.stage(ctx.view.rect);
        let place = self.ruler_place(&stage);
        let fix = match phase {
            Phase::Down => self.notice.press(touch, &stage),
            Phase::Moved => self.notice.moved(touch),
            Phase::Up { cancelled } => self.notice.release(touch, cancelled, &stage),
        };
        match fix {
            Answer::Missed => {}
            Answer::Did(Fix::HoldOn) => return self.hold_on(true),
            Answer::Did(Fix::GoToPose) => return self.go(To::Pose),
            Answer::Did(Fix::Undo) => return ctx.session.undo(),
            Answer::Took => return,
        }
        if self.touch_list(ctx, touch, phase, &stage) {
            return;
        }
        let Some(work) = &self.work else { return };
        let bead = self
            .hold
            .bead(work.wait(self.landing), work.refused().is_some());
        let state = work.strip(self.looking(), self.mirror, self.view, &self.road);
        let kind = self.hold.kind;
        let value = self.hold.value(kind);
        let (strip, bead) = match phase {
            Phase::Down => {
                if place.is_some_and(|place| self.ruler.press(touch, place, value)) {
                    return;
                }
                match self.strip.press(touch, &stage, &state) {
                    Answer::Missed => (None, self.bead.press(touch, &stage).event()),
                    answer => (answer.event(), None),
                }
            }
            Phase::Moved => {
                if let Some(change) = self.ruler.moved(touch, value) {
                    self.hold.set_value(kind, change.value());
                    return;
                }
                (
                    self.strip.moved(touch, &stage, &state).event(),
                    self.bead.moved(touch, &stage, &bead).event(),
                )
            }
            Phase::Up { cancelled } => {
                if let Some(change) = self.ruler.release(touch, cancelled, value) {
                    self.hold.set_value(kind, change.value());
                    return;
                }
                (
                    self.strip.release(touch, cancelled, &stage, &state).event(),
                    self.bead.release(touch, cancelled, &stage, &bead).event(),
                )
            }
        };
        if let Some(event) = bead {
            self.bead_did(event);
        }
        if let Some(event) = strip {
            self.strip_did(ctx, event);
        }
    }

    /// The list's part of a contact. Returns whether it is the list's.
    fn touch_list(
        &mut self,
        ctx: &mut ToolContext<'_>,
        touch: Touch,
        phase: Phase,
        stage: &Stage,
    ) -> bool {
        let Some(strip) = self.strip_place(stage).filter(|_| self.card.is_open()) else {
            return false;
        };
        let list = self.listing.state(self.paint().is_some());
        let mut did = Vec::new();
        let answer = match phase {
            Phase::Down => self.card.press(touch, stage, strip, &list),
            Phase::Moved if self.card.moved(touch, stage, strip, &list, &mut did) => Answer::Took,
            Phase::Moved => Answer::Missed,
            Phase::Up { cancelled } => self.card.release(touch, cancelled, &list),
        };
        let mine = answer != Answer::Missed;
        did.extend(answer.event());
        for event in did {
            self.list_did(ctx, event);
        }
        mine
    }

    fn bead_did(&mut self, event: BeadEvent) {
        match event {
            BeadEvent::Size(change) => self.hold.resize(change.value()),
            BeadEvent::Strength(change) => self.hold.strengthen(change.value()),
            BeadEvent::Wheel(at) => self.wheel = Some(at),
            BeadEvent::Held(slot) => self.hold.held[slot as usize] = true,
            BeadEvent::LetGo { slot, kept } => {
                self.hold.held[slot as usize] = false;
                self.hold.kept[slot as usize] = kept;
            }
            BeadEvent::Dock(change) => self.dock = change.value(),
        }
    }

    fn strip_did(&mut self, ctx: &mut ToolContext<'_>, event: StripEvent) {
        match event {
            StripEvent::Name(at) => self.shape_wheel = Some(at),
            StripEvent::HoldOn(on) => self.hold_on(on),
            StripEvent::List(on) => self.show_list(ctx, on),
            StripEvent::Wiggle(at) => self.wiggle.set(at, true),
            StripEvent::View(view) => self.view = view,
            StripEvent::Lock(on) => {
                self.lock_hand(on);
            }
            StripEvent::Mirror(on) => self.set_mirror(ctx, on),
            StripEvent::NewShape => {
                if let Some(mesh) = self.sculpt().map(|s| s.mesh) {
                    self.new_shape(ctx, mesh, &[], "");
                }
            }
            StripEvent::Scrub(change) => self.scrub(ctx, change),
            StripEvent::InBetween => {
                if let Err(error) = self.edit_shape(ctx, "inbetween", "") {
                    self.refuse(&error.message);
                }
            }
        }
    }

    /// The scrubber has the rig part of the way to the pose.
    fn scrub(&mut self, ctx: &mut ToolContext<'_>, change: Change<f32>) {
        self.notice.clear();
        self.refused = false;
        match change {
            Change::Live(at) => self.road.scrub(Some(at)),
            Change::Undone(_) => self.road.scrub(None),
            Change::Done(at) => self.road.leave(ctx, at),
        }
    }

    // On the skin.

    /// Whether a hand with this device draws, or only turns the camera.
    fn draws(&self, device: PointerDevice) -> bool {
        device != PointerDevice::Touch || !self.pen_seen
    }

    /// Whether a place is the tool's to work in: no other panel is there.
    fn free(&self, ctx: &ToolContext<'_>, at: Vec2) -> bool {
        ctx.view.rect.contains(at) && !ctx.session.panels.iter().any(|panel| panel.contains(at))
    }

    /// The joint a hand that chooses is on: one whose dot is under it, or
    /// the one that has most of the skin there.
    fn joint_under(&self, ctx: &mut ToolContext<'_>, at: Vec2) -> Option<usize> {
        if let Some(joint) = look::dot_at(&self.dots, at) {
            return Some(joint);
        }
        let paint = self.paint()?;
        let hit = paint.pen.under(ctx, at)?;
        paint.owner(hit.point)
    }

    fn light(&mut self, ctx: &mut ToolContext<'_>, at: Vec2) {
        let joint = self.joint_under(ctx, at);
        let Some(paint) = self.paint_mut() else {
            return;
        };
        let other = joint.is_some() && joint != paint.lit;
        paint.light(joint);
        if other {
            self.swell = 1.0;
        }
    }

    /// Begins a stroke here. Returns whether the brush was on the skin.
    fn begin_stroke(
        &mut self,
        ctx: &mut ToolContext<'_>,
        device: PointerDevice,
        point: &StrokePoint,
    ) -> Result<bool> {
        let meaning = self.hold.meaning();
        let hold = self.hold;
        let before = self.before();
        let press = (pressed(device, point.pressure), point.time);
        let at = point.position;
        // Drawn for a shape that then was not made: not for the one in hand.
        let unmade = point.time < self.unmade;
        let began = match &mut self.work {
            Some(_) if unmade => Began::Refused(
                (self.notice.why())
                    .unwrap_or("The shape it was for was not made")
                    .into(),
            ),
            Some(Work::Weights(paint)) => paint.begin(ctx, at, hold.size, press, |radius| {
                hold.engine(meaning, radius)
            })?,
            Some(Work::Sculpt(_)) if before => Began::Refused(
                "Before shows the mesh without the shape: let go of it to draw".into(),
            ),
            Some(Work::Sculpt(_)) if self.road.moving() => {
                Began::Refused("The rig is still on its way to the pose".into())
            }
            Some(Work::Sculpt(sculpt)) => sculpt.begin(ctx, at, hold.size, press, |radius| {
                (hold.engine(meaning, radius), meaning.kind.pulls())
            })?,
            None => return Ok(false),
        };
        self.pointer = Some(point.position);
        match began {
            Began::Missed => return Ok(false),
            Began::Refused(why) => self.refuse(&why),
            Began::TooLittle(why) => {
                self.notice.say(&why, true);
                self.refused = true;
            }
            Began::Yes => {
                self.drag = Some(Drag::Stroke(device, meaning));
                self.bead.stroke_began();
                self.notice.clear();
                self.refused = false;
            }
        }
        Ok(true)
    }

    fn end_stroke(&mut self, ctx: &mut ToolContext<'_>, meaning: Meaning) -> Result<()> {
        self.been(ctx.view);
        let Some(work) = &mut self.work else {
            return Ok(());
        };
        // A pull that went nowhere is no news.
        let meant = !meaning.kind.pulls() || work.pen().moved();
        let ended = match work {
            Work::Weights(paint) => paint.end(ctx, did(meaning))?,
            Work::Sculpt(sculpt) => {
                let label = meaning.kind.label();
                let did = if meaning.opposite {
                    format!("{label}, turned over, on")
                } else {
                    format!("{label} on")
                };
                sculpt.end(ctx.session, &did)?
            }
        };
        match ended {
            Ended::Sent => {
                self.landing = true;
                self.ring.landed();
            }
            Ended::Same if meant => self.notice.say(
                "That stroke changed nothing: there is nothing here for this brush to do",
                false,
            ),
            _ => {}
        }
        Ok(())
    }

    /// The point of a tap, which has no pressure of its own.
    fn tapped(at: Vec2) -> StrokePoint {
        StrokePoint {
            position: at,
            pressure: 0.6,
            tilt: Vec2::new(0.0, 0.0),
            contact_size: 0.0,
            time: 0.0,
        }
    }

    // The menus.

    /// The weight brushes' wheel.
    fn weights_wheel() -> Vec<MenuItem> {
        WHEEL
            .iter()
            .map(|kind| match kind {
                Some(kind) => item(*kind),
                None => MenuItem::new("studio.weight.gradient", "Gradient")
                    .with_icon(Icon::WeightRamp)
                    .refusing("Gradient is still to come"),
            })
            .collect()
    }

    /// The sculpting brushes' wheel. A ring's order has the one it is best
    /// known for in line with its wedge.
    fn sculpt_wheel(shaped: bool) -> Vec<MenuItem> {
        let ring = |id: &str, label: &str, icon: Icon, kinds: &[Kind]| {
            MenuItem::submenu(id, label, kinds.iter().copied().map(item).collect()).with_icon(icon)
        };
        let of_shape = |item: MenuItem| {
            if shaped {
                item
            } else {
                MenuItem {
                    children: Vec::new(),
                    ..item.refusing(NO_SHAPE)
                }
            }
        };
        let shape = [Kind::Amplify, Kind::SmoothShape];
        let build = [
            Kind::Draw,
            Kind::Inflate,
            Kind::Layer,
            Kind::Blob,
            Kind::Crease,
            Kind::Pinch,
        ];
        let even = [Kind::Flatten, Kind::Relax, Kind::SharpenPoints];
        vec![
            item(Kind::Grab),
            ring("studio.build", "Build", Icon::Draw, &build),
            item(Kind::Clay),
            ring("studio.even", "Even", Icon::Flatten, &even),
            item(Kind::SmoothPoints),
            of_shape(ring("studio.of_shape", "Shape", Icon::SmoothShape, &shape)),
            of_shape(item(Kind::Erase)),
            item(Kind::Elastic),
        ]
    }

    /// The wheel of the shape in hand.
    fn shape_content(&self) -> MenuContent {
        let can = |id: &str, label: &str, icon: Icon, no: Option<String>| {
            let item = MenuItem::new(&format!("studio.shape.{id}"), label).with_icon(icon);
            match no {
                Some(why) => item.refusing(&why),
                None => item,
            }
        };
        let held = self.sculpt().is_some_and(|s| s.held);
        let hold = if held { "Let go" } else { "Hold on" };
        let shape = self.shape().map(|of| &of.shape);
        let driven = shape.is_some_and(|shape| shape.driver.is_some());
        let no_way = || match (driven, &self.road.no) {
            (false, _) => Some("No pose drives this shape".to_string()),
            (_, Some(why)) => Some(format!("Its pose cannot be gone to: {why}")),
            _ => None,
        };
        let onto = shape.and_then(|shape| other_side(&shape.name));
        let mirror = match &onto {
            Some(onto) => format!("Mirror to {onto}"),
            None => "Mirror to the other side".into(),
        };
        let no_side = onto
            .is_none()
            .then(|| "Its name has no side to mirror to".into());
        let no_sample = self.road.new_sample().is_none();
        let no_sample = no_sample.then(|| "The shape has a sample here, or is not on".into());
        let copied = self.copied.is_some();
        let no_copy = || (!copied).then(|| "Nothing is copied yet".into());
        let items = vec![
            can("go", "Go to pose", Icon::GoToPose, no_way()),
            can("inbetween", "In-between here", Icon::InBetween, no_sample),
            can("paste_add", "Paste add", Icon::PasteAdd, no_copy()),
            can("mirror", &mirror, Icon::Mirror, no_side),
            can("neutral", "Neutral", Icon::Neutral, no_way()),
            MenuItem::new("studio.shape.hold", hold)
                .with_icon(Icon::HoldOn)
                .staying(),
            can("copy", "Copy", Icon::Copy, None),
            can("combine", "Combine", Icon::Combine, None),
        ];
        let rows = vec![
            MenuRow::new("studio.shape.new", "New shape at this pose").with_icon(Icon::NewShape),
            MenuRow::new("studio.shape.paste_over", "Paste in place").with_icon(Icon::PasteOver),
            MenuRow::new("studio.shape.prune", "Drop tiny offsets").with_icon(Icon::EraseShape),
            MenuRow::new("studio.shape.rename", "Rename").with_icon(Icon::Rename),
            MenuRow::new("studio.shape.duplicate", "Duplicate").with_icon(Icon::Copy),
            MenuRow::new("studio.shape.delete", "Delete").with_icon(Icon::Cross),
        ];
        MenuContent { items, rows }
    }

    /// The brush's own wheel and its list, or the shape's.
    fn wheel_content(&self) -> MenuContent {
        if self.on_shape && self.shape().is_some() {
            return self.shape_content();
        }
        let items = match &self.work {
            Some(Work::Sculpt(sculpt)) => Studio::sculpt_wheel(sculpt.of.is_some()),
            _ => Studio::weights_wheel(),
        };
        let mut rows = Vec::new();
        match &self.work {
            Some(Work::Weights(paint)) => {
                let joint = paint.joint();
                rows.push(MenuRow::header(joint.map_or("Weights", |j| j.name())));
                rows.push(
                    MenuRow::new("studio.pick on", "Pick another joint").with_icon(Icon::Pick),
                );
                rows.push(
                    MenuRow::new("studio.lock", "Lock this joint")
                        .state(joint.is_some_and(|j| j.locked))
                        .staying(),
                );
                for (view, label) in [
                    (View::One, "This joint"),
                    (View::All, "All joints"),
                    (View::Lines, "Lines of equal weight"),
                ] {
                    rows.push(
                        MenuRow::new(&format!("studio.view {}", view_word(view)), label)
                            .state(self.view == view)
                            .staying(),
                    );
                }
            }
            Some(Work::Sculpt(sculpt)) => {
                rows.push(MenuRow::header(sculpt.title()));
                rows.push(
                    MenuRow::new("studio.mirror", "Both sides")
                        .state(self.mirror)
                        .staying(),
                );
            }
            None => {}
        }
        if self.open() {
            rows.push(MenuRow::new("studio.close", "Put the brush away").with_icon(Icon::Cross));
        }
        if self.on_skin {
            rows.push(MenuRow::new(RIG_MENU, "Rig menu").with_icon(Icon::More));
        }
        MenuContent { items, rows }
    }

    /// The brush's own wheel, opened at a place by a device.
    fn own_wheel(&self, at: Vec2, device: PointerDevice, pane: Rect) -> MarkingMenu {
        let content = self.wheel_content();
        let mut menu = MarkingMenu::open(content.items, at).sized_for(device);
        menu.set_rows(content.rows);
        menu.list_when_pinned = true;
        menu.bounds = Some(pane);
        menu.title = match &self.work {
            Some(Work::Sculpt(sculpt)) if self.on_shape => sculpt.title().into(),
            Some(Work::Sculpt(_)) => "Sculpt".into(),
            _ => "Weights".into(),
        };
        menu
    }

    // Drawing.

    /// Where the joints are on screen, while one is chosen.
    fn place_dots(&mut self, ctx: &ToolContext<'_>) {
        self.dots.clear();
        if !self.picking() {
            return;
        }
        let Some(Work::Weights(paint)) = &self.work else {
            return;
        };
        for (joint, it) in paint.joints.iter().enumerate() {
            let at = wiggle::place(ctx, it.prim).and_then(|p| ctx.view.project(p));
            if let Some(at) = at.filter(|at| ctx.view.rect.contains(*at)) {
                self.dots.push(Dot {
                    joint,
                    at,
                    hue: it.hue,
                });
            }
        }
    }

    /// The ring, and the card of weights beside it.
    fn draw_brush(
        &self,
        ctx: &ToolContext<'_>,
        stage: &Stage,
        list: &mut ovrig_types::draw::DrawList,
    ) {
        let Some(work) = &self.work else { return };
        let (Some((hit, normal)), Some(at)) = (work.pen().over, self.pointer) else {
            return;
        };
        let (kind, mode) = match self.drag {
            Some(Drag::Stroke(_, meaning)) => (meaning, None),
            _ => (self.hold.meaning(), self.hold.mode()),
        };
        let size = self.hold.size;
        if !self.picking() {
            let [reach, firm] = look::rings(ctx.view, hit.position, normal, size);
            let centre = ctx.view.project(hit.position).unwrap_or(at);
            let locked = self.paint().is_some_and(|p| p.locks() == p.names.len());
            // As long as it says why.
            let refused = self.refused && self.notice.why().is_some();
            let tone = if refused || locked || work.refused().is_some() {
                Tone::Refused
            } else {
                self.hold.tone(kind)
            };
            let state = RingState {
                reach: &reach,
                firm: &firm,
                centre,
                tone,
                mode,
                pulled_from: work.pen().pulled_from(),
            };
            self.ring.draw(list, stage, &state);
        }
        if let Some(sculpt) = self.sculpt() {
            look::draw_stuck(list, &sculpt.stuck(ctx, size, STUCK));
        }
        let Some((paint, rows)) = self.paint().and_then(|p| Some((p, p.rows()?))) else {
            return;
        };
        let mut on: Vec<(usize, f32)> = rows.of(hit.point).map(|(j, w)| (j as usize, w)).collect();
        on.sort_by(|a, b| b.1.total_cmp(&a.1));
        let cards: Vec<CardRow<'_>> = on
            .iter()
            .filter_map(|(joint, weight)| {
                let it = paint.joints.get(*joint)?;
                Some(CardRow {
                    name: it.name(),
                    hue: it.hue,
                    weight: *weight,
                    painted: paint.holds(*joint),
                })
            })
            .take(3)
            .collect();
        card::draw(list, stage, at, size, &cards);
    }

    /// Runs a command of the tool's own: its words after `studio.`.
    fn run(&mut self, ctx: &mut ToolContext<'_>, command: &str) -> Result<bool> {
        let (name, word) = command.split_once(' ').unwrap_or((command, ""));
        let word = word.trim();
        if let Some(kind) = name.strip_prefix("weight.") {
            let Some(kind) = Kind::named(Task::Weights, kind) else {
                return Err(Error::new(
                    Status::NotFound,
                    format!("no weight brush {kind}"),
                ));
            };
            self.take(ctx, kind, false)?;
            return Ok(true);
        }
        if let Some(word) = name.strip_prefix("sculpt.") {
            let itself = word == "itself";
            self.on_shape = false;
            let kind = match Kind::named(Task::Sculpt, word) {
                Some(kind) => kind,
                None if itself && self.hold.kind.task() == Task::Sculpt => self.hold.kind,
                None if itself => Kind::Grab,
                None => {
                    return Err(Error::new(
                        Status::NotFound,
                        format!("no sculpting brush {word}"),
                    ))
                }
            };
            let aimed = self.aimed.mesh;
            self.take(ctx, kind, itself)?;
            // From Animate's row: the brush is the Rig workspace's, where the
            // press for the menu would have selected the mesh.
            if ctx.session.workspace == ANIMATE {
                ctx.session.workspace = WORKSPACE;
                if let Some(mesh) = aimed {
                    ctx.session.selection.apply(SelectMode::Replace, &[mesh]);
                }
            }
            return Ok(true);
        }
        match name {
            "shape.select" => {
                let mesh = self.aimed.mesh.or(self.sculpt().map(|s| s.mesh));
                let from = std::mem::take(&mut self.aimed).at;
                let none = |name: &str| Error::new(Status::NotFound, format!("no shape {name}"));
                let mesh = mesh.ok_or_else(|| none(word))?;
                let shapes = shapes_of(ctx, mesh);
                // One, or several of which the first leads.
                let mut these = Vec::new();
                for name in word.split_whitespace() {
                    let path = ctx.scene.path_id(name).ok();
                    let named = |s: &&Shape| Some(s.prim) == path || s.name == name;
                    these.push(shapes.iter().find(named).ok_or_else(|| none(name))?.prim);
                }
                if these.is_empty() {
                    return Err(none(word));
                }
                self.hold_shapes(ctx, mesh, &these);
                if self.hold.kind.task() != Task::Sculpt {
                    self.hold.take(Kind::Grab);
                }
                if let Some(from) = from {
                    self.bead.arrive(from);
                }
                return Ok(true);
            }
            "shape.new" => {
                let mesh = self.aimed.mesh.or(self.sculpt().map(|s| s.mesh));
                let on = std::mem::take(&mut self.aimed).on;
                let Some(mesh) = mesh else {
                    return Err(Error::new(Status::InvalidArgument, "no mesh is selected"));
                };
                self.new_shape(ctx, mesh, &on, word);
                return Ok(true);
            }
            // Of two that are named; the wedge's is of the one in hand.
            "shape.combine" if !word.is_empty() => {
                let mesh = self.aimed.mesh.or(self.sculpt().map(|s| s.mesh));
                self.aimed = Aimed::default();
                let (a, b) = word.split_once(' ').unwrap_or((word, ""));
                let of = [ctx.scene.path_id(a)?, ctx.scene.path_id(b.trim())?];
                let none = || Error::new(Status::InvalidArgument, "no mesh is selected");
                self.combine(ctx, mesh.ok_or_else(none)?, of)?;
                return Ok(true);
            }
            "hand" => {
                self.dock.hand = match word {
                    "left" => Hand::Left,
                    "right" => Hand::Right,
                    _ => return Err(Error::new(Status::InvalidArgument, "left or right")),
                };
                return Ok(true);
            }
            "calm" => {
                self.calm = on_off(word, self.calm)?;
                return Ok(true);
            }
            "resume" => {
                match self.last.clone().filter(|_| !self.open()) {
                    Some(Last::Skin(mover, mesh, joints)) => {
                        self.hold_again(ctx, mover, mesh, &joints);
                    }
                    Some(Last::Mesh(mesh, shapes)) => self.hold_shapes(ctx, mesh, &shapes),
                    None => {}
                }
                return Ok(true);
            }
            _ => {}
        }
        // The rest is for a brush in hand; with none the command, which may
        // be a key's, is not this tool's.
        if !self.open() {
            return Ok(false);
        }
        let size = self.hold.size;
        let strength = self.hold.strength(self.hold.kind);
        match name {
            "size" => self.hold.resize(number(word)?),
            "bigger" => self.hold.resize(size * 1.15),
            "smaller" => self.hold.resize(size / 1.15),
            "strength" => self.hold.strengthen(number(word)?),
            "stronger" => self.hold.strengthen(strength + 0.05),
            "weaker" => self.hold.strengthen(strength - 0.05),
            "value" => self.hold.set_value(self.hold.kind, number(word)?),
            "smooth" | "opposite" | "pick" | "before" => {
                let slot = match name {
                    "smooth" => Slot::Smooth,
                    "opposite" => Slot::Opposite,
                    _ => Slot::Look,
                };
                let kept = &mut self.hold.kept[slot as usize];
                *kept = on_off(word, *kept)?;
            }
            "joint" => {
                let joint = self.joint_named(word)?;
                self.choose(ctx, joint);
            }
            "lock" if word.is_empty() => {
                let all = self.paint().is_some_and(|p| p.locks() == p.names.len());
                self.lock_hand(!all);
            }
            "lock" => {
                let joint = self.joint_named(word)?;
                let locked = self.paint().is_some_and(|p| p.joints[joint].locked);
                self.lock(joint, !locked);
            }
            "view" => {
                self.view = match (word, self.view) {
                    ("one", _) | ("", View::Lines) => View::One,
                    ("all", _) | ("", View::One) => View::All,
                    ("lines", _) | ("", View::All) => View::Lines,
                    _ => return Err(Error::new(Status::InvalidArgument, "one, all or lines")),
                }
            }
            "mirror" => {
                let on = on_off(word, self.mirror)?;
                self.set_mirror(ctx, on);
            }
            "wiggle" => self
                .wiggle
                .set(Vec2::new(number(word)?.clamp(-1.0, 1.0), 0.0), true),
            "shape.hold" => {
                let on = on_off(word, self.sculpt().is_some_and(|s| s.held))?;
                self.hold_on(on);
            }
            "shape.go" => self.go(To::Pose),
            "shape.neutral" => self.go(To::Rest),
            "scrub" => {
                if self.road.scrubber().is_none() {
                    return Err(Error::new(Status::Unavailable, "no way to a pose is known"));
                }
                let at = number(word)?.clamp(0.0, 1.0);
                if let Some(sculpt) = self.sculpt_mut() {
                    sculpt.held = false;
                }
                self.scrub(ctx, Change::Done(at));
            }
            "close" => self.close(ctx),
            _ if name.starts_with("list") => return self.lists(ctx, name, word),
            _ if name.starts_with("gather") => {
                return self.gathers(ctx, &name["gather".len()..], word);
            }
            _ => match name.strip_prefix("shape.") {
                Some(edit) => return self.edit_shape(ctx, edit, word),
                None => return Ok(false),
            },
        }
        Ok(true)
    }
}

/// What a contact on a widget did.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Phase {
    Down,
    Moved,
    Up { cancelled: bool },
}

impl Studio {
    /// What the brush, its widgets and the camera's turn make of a gesture.
    fn gesture(&mut self, ctx: &mut ToolContext<'_>, gesture: &Gesture) -> Result<bool> {
        if !self.open() {
            return Ok(false);
        }
        // The widgets', whatever else goes on.
        let now = self.clock.unwrap_or(0.0);
        match *gesture {
            Gesture::Press {
                contact,
                position,
                device,
            } => {
                let touch = Touch {
                    contact: (device, contact),
                    at: position,
                    time: now,
                };
                self.pointer = None;
                self.by = Some(device);
                self.touched.retain(|t| t.contact != touch.contact);
                self.touched.push(touch);
                self.touch(ctx, touch, Phase::Down);
                return Ok(true);
            }
            Gesture::Carry {
                contact,
                device,
                ref point,
            } => {
                let touch = Touch {
                    contact: (device, contact),
                    at: point.position,
                    time: now,
                };
                if let Some(last) = self.touched.iter_mut().find(|t| t.contact == touch.contact) {
                    *last = touch;
                }
                self.touch(ctx, touch, Phase::Moved);
                return Ok(true);
            }
            Gesture::Release {
                contact,
                device,
                cancelled,
            } => {
                let of = (device, contact);
                let last = self.touched.iter().position(|t| t.contact == of);
                if let Some(last) = last.map(|n| self.touched.swap_remove(n)) {
                    let touch = Touch { time: now, ..last };
                    self.touch(ctx, touch, Phase::Up { cancelled });
                }
                return Ok(true);
            }
            _ => {}
        }
        if let Gesture::Scroll { position, lines } = *gesture {
            let stage = self.stage(ctx.view.rect);
            let Some(strip) = self.strip_place(&stage) else {
                return Ok(false);
            };
            let list = self.listing.state(self.paint().is_some());
            let mine = self.card.hit(position, &stage, strip, &list);
            if mine {
                self.card.wheel(lines, &stage, strip, &list);
            }
            return Ok(mine);
        }
        if ctx.session.mesh_panel != INFO.id {
            self.close(ctx);
        }
        if !self.open() || ctx.session.workspace != WORKSPACE {
            return Ok(false);
        }
        match gesture {
            Gesture::Hover { device, position } => {
                self.pen_seen |= *device == PointerDevice::Pen;
                // Nothing of this device is down that could be drawing.
                if self.drag.is_some_and(|drag| drag.device() == *device) {
                    self.drop_drag(ctx);
                }
                if self.drag.is_none() {
                    self.hover(ctx, *position);
                }
                Ok(false)
            }
            Gesture::Tap {
                device, position, ..
            } => {
                self.pen_seen |= *device == PointerDevice::Pen;
                if !self.free(ctx, *position) {
                    // Between the widgets: nothing, and nothing behind them.
                    return Ok(self.mine(ctx.view.rect, *position));
                }
                if self.picking() {
                    return Ok(self.pick(ctx, *position));
                }
                if !self.draws(*device) {
                    return Ok(true);
                }
                self.drop_drag(ctx);
                let point = Studio::tapped(*position);
                if !self.begin_stroke(ctx, *device, &point)? {
                    return Ok(false);
                }
                if let Some(Drag::Stroke(_, meaning)) = self.drag.take() {
                    self.end_stroke(ctx, meaning)?;
                }
                Ok(true)
            }
            Gesture::DragBegin {
                device,
                point,
                buttons,
                ..
            } => {
                self.pen_seen |= *device == PointerDevice::Pen;
                let at = point.position;
                if !self.free(ctx, at) {
                    return Ok(self.mine(ctx.view.rect, at));
                }
                if buttons.tertiary || ctx.session.over_handle {
                    return Ok(false);
                }
                if (self.drag).is_some_and(|drag| !takes_over(*device, drag.device())) {
                    // Another hand is drawing.
                    return Ok(true);
                }
                self.drop_drag(ctx);
                if self.draws(*device) {
                    if self.picking() {
                        self.begin_gather(ctx, *device, at);
                        return Ok(true);
                    } else if self.begin_stroke(ctx, *device, point)? {
                        return Ok(true);
                    }
                }
                self.drag = Some(Drag::Orbit(*device, at));
                self.pointer = None;
                Ok(true)
            }
            Gesture::Drag { device, point } | Gesture::DragEnd { device, point } => {
                let ends = matches!(gesture, Gesture::DragEnd { .. });
                let at = point.position;
                match self.drag {
                    Some(drag) if drag.device() != *device => return Ok(true),
                    Some(Drag::Stroke(..)) => {
                        self.pointer = Some(at);
                        if let Some(work) = self.work.as_mut().filter(|_| !ends) {
                            // A pen that has lifted presses with nothing.
                            let press = pressed(*device, point.pressure);
                            work.pen_mut().carry(ctx, at, press, point.time);
                        }
                    }
                    Some(Drag::Pick(_) | Drag::Lasso(_)) => self.carry_gather(ctx, at),
                    Some(Drag::Orbit(device, last)) => {
                        ctx.session.turn = ctx.session.turn + (at - last);
                        self.drag = Some(Drag::Orbit(device, at));
                    }
                    // A stroke that was refused or taken back: the hand is
                    // still down, and does nothing more.
                    None => return Ok(true),
                }
                if !ends {
                    return Ok(true);
                }
                match self.drag.take() {
                    Some(Drag::Stroke(_, meaning)) => self.end_stroke(ctx, meaning)?,
                    Some(Drag::Pick(_) | Drag::Lasso(_)) => self.end_gather(ctx, at),
                    _ => {}
                }
                if *device == PointerDevice::Touch {
                    self.pointer = None;
                }
                Ok(true)
            }
            Gesture::Cancel => Ok(self.drop_drag(ctx)),
            _ => Ok(false),
        }
    }
}

impl Tool for Studio {
    fn info(&self) -> &ToolInfo {
        &INFO
    }

    fn front(&self) -> bool {
        self.open()
    }

    fn menu_opening(&mut self, ctx: &mut ToolContext<'_>) {
        let at = ctx.session.menu_at;
        let mesh = ctx.session.selection.lead().filter(|prim| {
            ctx.scene
                .prim_info(*prim)
                .is_some_and(|info| info.type_name == "Mesh")
        });
        let mesh = mesh.or_else(|| {
            // A selected operator's menu is its mesh's too.
            let lead = ctx.session.selection.lead()?;
            let deformers = ctx.scene.deformers();
            crate::deformer_toggles::focus(&deformers, Some(lead))
        });
        let under = at.and_then(|at| {
            let (origin, direction) = ctx.view.ray(at);
            ctx.scene.mesh_cast(origin, direction)
        });
        // A press on a character's skin selects a control in Animate, and
        // the skin under it is what is to be fixed.
        let mesh = match under {
            Some(hit) if ctx.session.workspace == ANIMATE => Some(hit.mesh),
            _ => mesh,
        };
        let point = under.and_then(|hit| (Some(hit.mesh) == mesh).then_some(hit.point));
        let shaped = mesh.filter(|mesh| ctx.scene.shape_mover(*mesh).is_some());
        self.aimed = Aimed {
            mesh,
            rigged: mesh.is_some_and(|mesh| ctx.scene.deformers().iter().any(|d| d.mesh == mesh)),
            shapes: shaped.is_some(),
            on: shaped.map_or_else(Vec::new, |mesh| on_here(ctx, mesh, point)),
            skin: mesh.map(|mesh| skin_of(ctx, mesh)),
            at,
            point,
        };
    }

    fn menu_items(&self, session: &Session) -> Vec<MenuItem> {
        if session.workspace != WORKSPACE || self.aimed.mesh.is_none() {
            return Vec::new();
        }
        let weights =
            MenuItem::submenu(WEDGES[1], "Weights", Studio::weights_wheel()).with_icon(Icon::Brush);
        let weights = match &self.aimed.skin {
            Some(Err(why)) => MenuItem {
                children: Vec::new(),
                ..weights.refusing(why)
            },
            _ => weights,
        };
        let sculpt = if self.aimed.shapes && self.aimed.on.is_empty() {
            MenuItem::new(WEDGES[0], "Sculpt").refusing(NONE_ON)
        } else {
            let wheel = Studio::sculpt_wheel(self.aimed.shapes);
            MenuItem::submenu(WEDGES[0], "Sculpt", wheel)
        };
        vec![sculpt.with_icon(Icon::Grab), weights]
    }

    fn menu_rows(&self, session: &Session) -> Vec<MenuRow> {
        if session.workspace == ANIMATE && !self.aimed.on.is_empty() {
            let fix = MenuRow::new("studio.sculpt.grab", "Fix the shape here");
            return vec![fix.with_icon(Icon::Grab)];
        }
        if session.workspace != WORKSPACE {
            return Vec::new();
        }
        if self.aimed.mesh.is_some() {
            let mut rows = Vec::new();
            if !self.aimed.on.is_empty() {
                rows.push(MenuRow::header("Shapes here"));
            }
            for on in self.aimed.on.iter().take(NAMED) {
                let id = format!("studio.shape.select {}", on.path);
                rows.push(
                    MenuRow::new(&id, leaf(&on.path))
                        .weight(on.weight)
                        .detail(&format!("{:.2}", on.weight)),
                );
            }
            if self.aimed.on.len() > 1 {
                let paths: Vec<&str> = self.aimed.on.iter().map(|on| on.path.as_str()).collect();
                let id = format!("studio.shape.select {}", paths.join(" "));
                let label = format!("Take all {}", paths.len());
                rows.push(MenuRow::new(&id, &label).with_icon(Icon::List));
            }
            if self.aimed.rigged {
                let new = MenuRow::new("studio.shape.new", "New shape at this pose");
                rows.push(new.with_icon(Icon::NewShape));
            }
            if let [a, b, ..] = self.aimed.on.as_slice() {
                let id = format!("studio.shape.combine {} {}", a.path, b.path);
                let label = format!("New combo of {} + {}", leaf(&a.path), leaf(&b.path));
                rows.push(MenuRow::new(&id, &label).with_icon(Icon::Combine));
            }
            if self.aimed.shapes {
                let itself = MenuRow::new("studio.sculpt.itself", "Sculpt the mesh itself");
                rows.push(itself.with_icon(Icon::Grab));
            }
            return rows;
        }
        if self.open() {
            return vec![MenuRow::new("studio.close", "Put the brush away").with_icon(Icon::Cross)];
        }
        let back = format!("Back to {}", self.hold.kind.label());
        self.last
            .iter()
            .map(|_| MenuRow::new("studio.resume", &back).with_icon(self.hold.kind.icon()))
            .collect()
    }

    fn menu_instead(
        &mut self,
        ctx: &mut ToolContext<'_>,
        at: Vec2,
        device: PointerDevice,
    ) -> Option<MarkingMenu> {
        if ctx.session.workspace != WORKSPACE || ctx.session.mesh_panel != INFO.id {
            return None;
        }
        let stage = self.stage(ctx.view.rect);
        let strip = self.strip_place(&stage)?;
        let list = self.listing.state(self.paint().is_some());
        if let Some(row) = self.card.row(at, &stage, strip, &list) {
            self.act_on(ctx, row);
            self.aimed = Aimed::default();
            (self.on_skin, self.on_shape) = (false, true);
            return Some(self.own_wheel(at, device, ctx.view.rect));
        }
        if self.mine(ctx.view.rect, at) || !self.free(ctx, at) {
            return None;
        }
        self.work.as_ref()?.pen().under(ctx, at)?;
        self.aimed = Aimed::default();
        self.on_skin = true;
        self.on_shape = false;
        Some(self.own_wheel(at, device, ctx.view.rect))
    }

    fn menu_again(&self) -> Option<MenuContent> {
        self.open().then(|| self.wheel_content())
    }

    fn on_command(&mut self, ctx: &mut ToolContext<'_>, command: &str) -> Result<bool> {
        if let Some(command) = command.strip_prefix("studio.") {
            return self.run(ctx, command);
        }
        if !self.open() {
            return Ok(false);
        }
        match command {
            // Takes back the stroke in progress, and not the one before it.
            "undo" => Ok(self.drop_drag(ctx)),
            // Escape ends a stroke, and with none puts the brush away.
            "gizmo.cancel" => {
                if self.hold.kept.contains(&true) && self.drag.is_none() {
                    self.hold.kept = [false; 3];
                } else if !self.drop_drag(ctx) {
                    self.close(ctx);
                }
                Ok(true)
            }
            _ => Ok(false),
        }
    }

    fn claims_press(
        &mut self,
        ctx: &mut ToolContext<'_>,
        position: Vec2,
        _device: PointerDevice,
    ) -> bool {
        self.on_widget(ctx.view.rect, position)
    }

    /// The brush, the side it is laid out for and whether there is a pen are
    /// the user's, whatever is open.
    fn stage_opened(&mut self) {
        (self.hold.held, self.hold.kept) = Default::default();
        *self = Studio {
            dock: self.dock,
            hold: self.hold,
            view: self.view,
            pen_seen: self.pen_seen,
            introduced: self.introduced,
            calm: self.calm,
            ..Studio::default()
        };
    }

    fn wants_text(&self) -> bool {
        self.naming.is_some() || self.listing.typing
    }

    fn on_text(&mut self, ctx: &mut ToolContext<'_>, input: &TextInput) -> Result<bool> {
        if self.naming.is_none() && self.listing.typing {
            let Some(field) = &mut self.listing.find else {
                return Ok(false);
            };
            let outcome = field.apply(input);
            if outcome != TextOutcome::Editing {
                self.listing.typing = false;
            }
            if outcome == TextOutcome::Cancelled {
                self.listing.find = None;
            }
            self.card.to_top();
            return Ok(true);
        }
        let Some(field) = &mut self.naming else {
            return Ok(false);
        };
        let outcome = field.apply(input);
        if outcome != TextOutcome::Editing {
            self.naming = None;
        }
        if let TextOutcome::Submitted(name) = outcome {
            let name = name.trim();
            let same = self.shape().is_some_and(|of| of.shape.name == name);
            if !name.is_empty() && !same {
                self.edit_shape(ctx, "rename", name)?;
            }
        }
        Ok(true)
    }

    fn blur(&mut self, pane: Rect, position: Vec2) {
        let place = self.naming_place(&self.stage(pane));
        if !place.is_some_and(|place| place.panel.contains(position)) {
            self.naming = None;
        }
        let stage = self.stage(pane);
        let list = self.listing.state(self.paint().is_some());
        let strip = self.strip_place(&stage);
        if !strip.is_some_and(|strip| self.card.hit(position, &stage, strip, &list)) {
            // What was found stays; the keyboard goes.
            self.listing.typing = false;
            self.listing.find.take_if(|find| find.text().is_empty());
        }
    }

    fn takes_back(&self) -> bool {
        matches!(self.drag, Some(Drag::Stroke(..)))
    }

    fn brushes(&self) -> Option<crate::Brushed> {
        (self.work.as_ref()).filter(|w| w.ready()).map(|w| match w {
            Work::Weights(_) => crate::Brushed::Weights,
            Work::Sculpt(_) => crate::Brushed::Points,
        })
    }

    fn strokes(&self) -> Option<PointerDevice> {
        self.drag.filter(|_| self.takes_back()).map(Drag::device)
    }

    fn goes_on(&mut self, ctx: &mut ToolContext<'_>, gesture: &Gesture) -> bool {
        let (device, at, drag) = match gesture {
            Gesture::Tap {
                device, position, ..
            } => (*device, *position, false),
            Gesture::DragBegin { device, point, .. } => (*device, point.position, true),
            _ => return false,
        };
        let ready = !self.waits()
            && ctx.session.workspace == WORKSPACE
            && ctx.session.mesh_panel == INFO.id
            && self.work.as_ref().is_some_and(Work::ready)
            && self.free(ctx, at);
        if !ready {
            return false;
        }
        if drag && !self.draws(device) {
            return true;
        }
        drag || (self.work.as_ref()).is_some_and(|w| w.pen().under(ctx, at).is_some())
    }

    fn not_yet(&mut self, ctx: &mut ToolContext<'_>, gesture: &Gesture) -> bool {
        let (device, at) = match gesture {
            Gesture::Tap {
                device, position, ..
            } => (*device, *position),
            Gesture::DragBegin {
                device,
                point,
                buttons,
                ..
            } if !buttons.tertiary && !ctx.session.over_handle => (*device, point.position),
            _ => return false,
        };
        let begins = ctx.session.workspace == WORKSPACE
            && ctx.session.mesh_panel == INFO.id
            && self.drag.is_none()
            && self.draws(device)
            && self.free(ctx, at)
            && !self.before()
            && !self.road.moving();
        begins && (self.waits() || self.work.as_mut().is_some_and(|w| w.not_yet(ctx, at)))
    }

    fn on_gesture(&mut self, ctx: &mut ToolContext<'_>, gesture: &Gesture) -> Result<bool> {
        // A drag this left to another is that one's until it ends.
        if let Gesture::Drag { device, .. } | Gesture::DragEnd { device, .. } = gesture {
            if let Some(n) = self.declined.iter().position(|d| d == device) {
                if matches!(gesture, Gesture::DragEnd { .. }) {
                    self.declined.swap_remove(n);
                }
                return Ok(false);
            }
        }
        let taken = self.gesture(ctx, gesture)?;
        if let Gesture::DragBegin { device, .. } = gesture {
            self.declined.retain(|d| d != device);
            if !taken {
                self.declined.push(*device);
            }
        }
        Ok(taken)
    }

    /// The tool is put away with its workspace: nothing it held ahead of the
    /// stage stays.
    fn put_away(&mut self, ctx: &mut ToolContext<'_>) -> Result<bool> {
        if self.open() {
            self.close(ctx);
        }
        self.road = Road::default();
        self.let_go(ctx);
        self.wiggle.show(ctx, None)?;
        self.pin.show(ctx, Vec::new())?;
        Ok(!ctx.session.unsettled())
    }

    fn draw(&mut self, ctx: &mut ToolContext<'_>, viewport: &mut Viewport) -> Result<()> {
        let now = viewport.clock;
        let dt = self.clock.map_or(0.0, |last| (now - last).clamp(0.0, 0.1)) as f32;
        self.clock = Some(now);
        self.menu = viewport.menu_open();
        self.undo = ctx.session.history.undo_depth();
        if self.landing && !ctx.session.unsettled() {
            self.landing = false;
            self.landed(ctx);
            self.road.still_good(ctx);
        }
        if let Some(making) = self.making.take_if(|_| !ctx.session.unsettled()) {
            self.made(ctx, &making);
        }
        self.hold.keys = if self.open() {
            ctx.session.modifiers
        } else {
            Modifiers::default()
        };
        self.hold.pick = self.open() && ctx.session.holds.pick;
        if self.open() && (ctx.session.mesh_panel != INFO.id || ctx.session.workspace != WORKSPACE)
        {
            self.close(ctx);
        }
        // A stroke stays on the pose it began on.
        if !self.work.as_ref().is_some_and(|w| w.pen().stroking()) {
            let on = self.sculpt().is_some_and(|s| s.held);
            let to = match (self.before(), on) {
                (true, _) => Some(0.0),
                (false, true) => Some(1.0),
                _ => None,
            };
            let hand: Vec<PathId> = match (self.sculpt(), to) {
                (Some(sculpt), Some(_)) => sculpt.shapes().map(|of| of.shape.weight_attr).collect(),
                _ => Vec::new(),
            };
            let pose = self.shape().and_then(|of| of.shape.driver);
            let free = !ctx.session.unsettled() && !ctx.session.playing;
            let step = if self.calm { 1.0 } else { dt };
            let mut held = self.road.frame(ctx, step, pose, free);
            held.extend(hand.iter().map(|weight| (*weight, to.unwrap_or(0.0))));
            let hidden = self.listing.hidden.iter().map(|(_, weight)| *weight);
            held.extend(hidden.filter(|w| !hand.contains(w)).map(|w| (w, 0.0)));
            if self.pin.show(ctx, held)? {
                if let Some(sculpt) = self.sculpt_mut() {
                    sculpt.stage_moved();
                }
            }
        }
        // While the shape is off the mesh in hand stays as it was.
        let before = self.before();
        let there = match &mut self.work {
            Some(work) if !before => work.keep_up(ctx)?,
            Some(Work::Sculpt(sculpt)) => sculpt.there(ctx),
            _ => true,
        };
        if there && !before && !ctx.session.unsettled() {
            self.weigh(ctx);
        }
        self.paired();
        if !there && !self.follow(ctx) {
            let what = match (self.paint(), self.shape()) {
                (Some(_), _) => "skin",
                (_, Some(_)) => "shape",
                _ => "mesh",
            };
            self.close(ctx);
            ctx.session.said = Some(format!("The {what} was removed: the brush is away"));
        }
        self.let_go(ctx);
        if self.hold.on(Slot::Look) && self.sculpt().is_some_and(|s| s.of.is_none()) {
            // The weight it would hold at nought is a shape's.
            self.notice.say(NO_SHAPE, false);
            self.hold.kept[Slot::Look as usize] = false;
        }
        let view = self.shown_as();
        self.place_dots(ctx);
        let picking = self.picking();
        if !picking && !matches!(self.drag, Some(Drag::Pick(_) | Drag::Lasso(_))) {
            // The next touch with Pick on chooses anew.
            self.gather.under_way = false;
        }
        let glow = self.gather.under_way;
        if let Some(paint) = self.paint_mut() {
            paint.show_as(view);
            paint.light_all(glow);
            if view != View::All || !picking {
                paint.light(None);
            }
        }
        let stage = self.stage(viewport.rect);
        self.step_list(ctx, dt, now, &stage);
        // A stroke stays on the pose it began on: the ball waits for it.
        if stage.stroke.is_none() {
            let joint = self.paint().and_then(|p| p.joint()).map(|j| j.prim);
            self.wiggle.show(ctx, joint)?;
        }
        let making = match &self.work {
            Some(_) => self.waits(),
            None => self.making.as_ref().is_some_and(|m| !m.left),
        };
        let Some(work) = &self.work else {
            // The first shape made with no brush out yet is said too.
            if making {
                self.notice.step(dt);
                self.notice.draw(&mut viewport.editor_overlay, &stage);
                let covers = self.notice.covers(&stage);
                ctx.session.notice = covers.zip(self.notice.why().map(String::from));
            }
            return Ok(());
        };
        let wait = if making {
            Wait::Opening
        } else {
            work.wait(self.landing)
        };
        let bead = self.hold.bead(wait, work.refused().is_some());
        let mut state = work.strip(self.looking(), self.mirror, self.view, &self.road);
        state.waits = making;
        state.list = self.card.is_open();
        state.hidden = self.listing.hidden.len();
        self.bead.step(dt, &stage, &bead);
        if let Some(StripEvent::Wiggle(at)) = self.strip.step(dt, &stage, &state) {
            self.wiggle.set(at, false);
        }
        self.ring.step(dt, &stage);
        self.notice.step(dt);
        self.swell = if self.calm {
            0.0
        } else {
            self.swell * (-9.0 * dt).exp()
        };

        let mut list = std::mem::take(&mut viewport.editor_overlay);
        let lines = view == View::Lines && stage.stroke.is_none() && !ctx.session.landing;
        let paint = match work {
            Work::Weights(paint) => Some(paint),
            Work::Sculpt(_) => None,
        };
        if let Some(paint) = paint.filter(|paint| lines && paint.ready()) {
            let (values, stamp) = (paint.values(), paint.stamp);
            self.contours.refresh(ctx, paint.mesh, values, stamp);
            self.contours.draw(ctx, &mut list);
        }
        if let Some(paint) = paint.filter(|_| picking) {
            look::draw_dots(&mut list, &self.dots, paint, self.swell);
            self.gather.lasso.draw(&mut list, lasso::Lasso::LAYER);
        }
        self.draw_brush(ctx, &stage, &mut list);
        let lit = paint.and_then(|paint| paint.joints.get(paint.lit?));
        if let (true, Some(at), Some(joint)) = (picking && !self.menu, self.pointer, lit) {
            let count = self.names().len();
            let many = (self.gather.under_way && count > 1).then_some(count);
            look::draw_name(&mut list, stage.pane, at, (joint.name(), many), joint.hue);
        }
        self.strip.draw(&mut list, &stage, &state);
        let x = self
            .strip
            .closer(&stage, &state, "studio.close", layers::EDITOR + 8);
        viewport.closers.push(x);
        if self.card.is_open() {
            let place = strip::places(&stage, &state.subject).strip;
            let rows = self.listing.state(paint.is_some());
            self.card.draw(&mut list, &stage, place, &rows);
            let off = "studio.list off";
            let x = self
                .card
                .closer(&stage, place, &rows, off, layers::EDITOR + 8);
            viewport.closers.push(x);
        }
        let ruler = self.ruler_place(&stage).filter(|_| stage.stroke.is_none());
        if let (Some(place), Some(most), false) = (ruler, self.hold.kind.most(), self.menu) {
            let value = self.hold.value(self.hold.kind);
            self.ruler.draw(&mut list, place, value, most);
        }
        self.bead.draw(&mut list, &stage, &bead);
        self.notice.draw(&mut list, &stage);
        if let (Some(field), Some(place)) = (&self.naming, self.naming_place(&stage)) {
            field.draw(&mut list, &place, layers::EDITOR + 4);
        }
        let covers = self.notice.covers(&stage);
        ctx.session.notice = covers.zip(self.notice.why().map(String::from));
        viewport.editor_overlay = list;

        viewport.claims.extend(self.rects(&stage));
        // A tap on the skin is a dab; one off it still picks.
        viewport.tap_claims.push(viewport.rect);
        let of_shape = self.shape_wheel.take();
        if let Some(at) = of_shape.or(self.wheel.take()) {
            self.on_shape = of_shape.is_some();
            self.on_skin = false;
            // Pinned: the hand that tapped the bead has let go.
            let mut menu = self.own_wheel(at, PointerDevice::Touch, viewport.rect);
            menu.handle(&Gesture::MenuRelease { position: at });
            self.aimed = Aimed::default();
            viewport.open_menu(menu);
        }
        Ok(())
    }

    fn target(&mut self, pane: Rect, what: &str) -> Option<Vec2> {
        let stage = self.stage(pane);
        let work = self.work.as_ref()?;
        let beads = bead::places(&stage);
        let state = work.strip((false, false), false, View::One, &self.road);
        let parts = strip::places(&stage, &state.subject);
        let middle = ovrig_overlay::ink::middle;
        if let Some(part) = what.strip_prefix("list:") {
            let rows = self.listing.state(self.paint().is_some());
            let part = self.card.is_open().then_some(part)?;
            return self.card.target(part, &stage, parts.strip, &rows);
        }
        Some(match what {
            "bead" => beads.bead,
            "skin" => self.pointer?,
            "grip" => beads.grip,
            "smooth" => beads.buttons[0],
            "opposite" => beads.buttons[1],
            "pick" => beads.buttons[2],
            "name" => middle(parts.name),
            "ball" => middle(parts.middle),
            "view" => middle(parts.view?.0),
            "lock" => middle(parts.view?.1),
            "fix:hold" => middle(*self.notice.places(&stage).first()?),
            "fix:go" => middle(*self.notice.places(&stage).get(1)?),
            "scrub" => middle(parts.middle),
            "inbetween" => middle(strip::in_between_place(&stage, &state)?),
            "mirror" => middle(parts.mirror),
            "list" => middle(parts.list),
            "fix:undo" => middle(*self.notice.places(&stage).first()?),
            "value" => middle(self.ruler_place(&stage)?),
            _ => {
                let name = what.strip_prefix("joint:")?;
                let joint = self.joint_named(name).ok()?;
                self.dots.iter().find(|dot| dot.joint == joint)?.at
            }
        })
    }

    fn describe(&self) -> Option<String> {
        let Some(work) = &self.work else {
            return Some(format!(
                "studio task=none state=away last={}",
                if self.last.is_some() { "yes" } else { "no" }
            ));
        };
        let yes = |on: bool| if on { "yes" } else { "no" };
        let on = |on: bool| if on { "on" } else { "off" };
        let meaning = match self.drag {
            Some(Drag::Stroke(_, meaning)) => meaning,
            _ => self.hold.meaning(),
        };
        let mode = if self.picking() {
            "pick"
        } else if self.before() {
            "before"
        } else if meaning.opposite {
            "opposite"
        } else if meaning.kind != self.hold.kind {
            "smooth"
        } else {
            "none"
        };
        let state = if self.waits() {
            "making"
        } else if work.refused().is_some() {
            "refused"
        } else if work.pen().stroking() {
            "drawing"
        } else if work.ready() {
            "ready"
        } else {
            "opening"
        };
        let kind = self.hold.kind;
        let head = format!(
            "brush={} mode={mode} state={state} mirror={} size={:.0} strength={:.2} stroke={} \
             undo={} hand={} landing={} pen={} many={} lead={}",
            kind.word(),
            on(self.mirror),
            self.hold.size,
            self.hold.strength(kind),
            yes(work.pen().stroking()),
            self.undo,
            match self.dock.hand {
                Hand::Left => "left",
                Hand::Right => "right",
            },
            yes(self.landing),
            yes(self.pen_seen),
            self.names().len(),
            self.names().first().map_or("none", String::as_str),
        );
        let mut line = match work {
            Work::Weights(paint) => {
                format!(
                    "studio task=weights {head} {}",
                    self.describe_weights(paint)
                )
            }
            Work::Sculpt(sculpt) => {
                let of = sculpt.of.as_ref();
                format!(
                    "studio task=sculpt {head} shape={} sample={:.2} weight={:.3} pose={} held={} way={} mesh={} \
                     touched={} skipped={} short={} error={:.5} spill={:.5} over={}",
                    of.map_or("none", |of| &of.shape.name),
                    of.and_then(OfShape::into).map_or(0.0, |s| s.activation),
                    of.map_or(0.0, |of| of.shape.weight),
                    if sculpt.standing() { "finding" } else { "known" },
                    yes(sculpt.held),
                    match self.road.scrubber() {
                        _ if self.road.moving() => "moving".into(),
                        Some(scrub) => format!("{:.2}", scrub.at),
                        None => "none".to_string(),
                    },
                    sculpt.name,
                    sculpt.touched,
                    sculpt.landed.skipped,
                    sculpt.landed.unreached.len(),
                    sculpt.landed.max_error,
                    sculpt.landed.spill,
                    yes(sculpt.pen.over.is_some()),
                )
            }
        };
        line += " ";
        line += &self.describe_list();
        let why = self.notice.why().or(work.refused());
        if let Some(why) = why {
            line += &format!(" refused=\"{}\"", why.replace(' ', "_"));
        }
        Some(line)
    }
}

impl Studio {
    /// How much of the shape is on has been read again: what goes by it.
    fn weigh(&mut self, ctx: &ToolContext<'_>) {
        let Some(Work::Sculpt(sculpt)) = &self.work else {
            return;
        };
        let Some(of) = &sculpt.of else { return };
        let (name, weight) = (&of.shape.name, of.shape.weight);
        self.road.weigh(weight, &of.shape.samples, of.into());
        let held_back = self.road.held_back(ctx);
        let say = match self.road.arrived() {
            _ if held_back.is_some() => format!(
                "{} did not go there: something stronger than this edit holds it. {name} is {weight:.2} on",
                held_back.unwrap_or_default()
            ),
            Some(To::Pose) if weight < road::REACHED => {
                format!("{name} is {weight:.2} on: as near to its pose as the rig gets")
            }
            Some(To::Rest) if weight > road::LEFT => {
                format!("The pose's own controls are at rest, and {name} is still {weight:.2} on")
            }
            _ => return,
        };
        self.notice.say(&say, false);
    }

    /// The last stroke is on the stage: says what it could not do.
    fn landed(&mut self, ctx: &mut ToolContext<'_>) {
        let Some(sculpt) = self.sculpt_mut() else {
            return;
        };
        sculpt.landed = ctx.scene.sculpt_result().unwrap_or_default();
        let short = sculpt.landed.unreached.len();
        let why = std::mem::take(&mut sculpt.landed.reason);
        if !why.is_empty() {
            self.notice.say(&why, false);
        } else if short > 0 {
            let points = if short == 1 { "point" } else { "points" };
            let say = format!("{short} {points} could not follow all the way in this pose");
            self.notice.say(&say, false);
        }
    }

    /// The words of a skin in hand.
    fn describe_weights(&self, paint: &Paint) -> String {
        let weight = |joint: usize| {
            let (hit, _) = paint.pen.over?;
            let rows = paint.rows()?;
            let on: f32 = rows
                .of(hit.point)
                .filter(|(j, _)| *j as usize == joint)
                .map(|(_, w)| w)
                .sum();
            Some(on)
        };
        let named = |joint: Option<usize>| {
            joint
                .and_then(|n| paint.joints.get(n))
                .map_or("none", |j| j.name())
        };
        format!(
            "partner={} joint={} value={:.2} view={} locked={} points={} sum_error={:.6} lines={} \
             wiggle={} control={} over={} lit={}",
            named(paint.partner),
            named(Some(paint.joint)),
            self.hold.value(self.hold.kind),
            view_word(self.shown_as()),
            match paint.locks() {
                0 => "no",
                n if n == paint.names.len() => "yes",
                _ => "some",
            },
            paint.count,
            paint.sum_error,
            self.contours.len(),
            if self.wiggle.moving() { "on" } else { "off" },
            self.wiggle.control().unwrap_or("none"),
            weight(paint.joint).map_or("none".into(), |w| format!("{w:.3}")),
            named(paint.lit),
        )
    }

    /// What the list does by itself, before it is drawn.
    fn step_list(&mut self, ctx: &mut ToolContext<'_>, dt: f32, now: f64, stage: &Stage) {
        if !self.card.is_open() {
            return;
        }
        self.refresh_list(ctx);
        let Some(strip) = self.strip_place(stage) else {
            return;
        };
        let list = self.listing.state(self.paint().is_some());
        let did = self.card.step(dt, now, stage, strip, &list);
        for event in did {
            self.list_did(ctx, event);
        }
    }

    /// The brush follows a pointer with nothing down.
    fn hover(&mut self, ctx: &mut ToolContext<'_>, at: Vec2) {
        self.card.hover(Some(at));
        self.pointer = None;
        self.refused = self.notice.why().is_some() && self.refused;
        let free = self.free(ctx, at);
        let picking = self.picking();
        let Some(work) = &mut self.work else { return };
        if free && work.pen_mut().hover(ctx, at) || picking && free {
            self.pointer = Some(at);
        }
        if picking && free {
            self.light(ctx, at);
        } else if let Some(paint) = self.paint_mut().filter(|_| picking) {
            paint.light(None);
        }
    }

    /// What the widgets cover: no menu opens there and nothing behind them
    /// is touched.
    fn rects(&self, stage: &Stage) -> Vec<Rect> {
        let Some(work) = &self.work else {
            return Vec::new();
        };
        let at = bead::places(stage);
        let half = bead::REACH;
        let column = Rect {
            min: Vec2::new(at.bead.x - half, at.grip.y - 24.0),
            max: Vec2::new(at.bead.x + half, at.buttons[2].y + bead::BUTTON_REACH),
        };
        let state = work.strip((false, false), false, View::One, &self.road);
        let mut rects = vec![column, strip::places(stage, &state.subject).strip];
        rects.extend(self.ruler_place(stage));
        if self.card.is_open() {
            let list = self.listing.state(self.paint().is_some());
            rects.push(self.card.place(stage, rects[1], &list));
        }
        rects.extend(self.notice.places(stage));
        rects.extend(self.naming_place(stage).map(|place| place.panel));
        rects
    }

    /// Where the name is typed: over the name on the strip.
    fn naming_place(&self, stage: &Stage) -> Option<TextFieldLayout> {
        let field = self.naming.as_ref()?;
        let work = self.work.as_ref()?;
        let state = work.strip((false, false), false, View::One, &self.road);
        let name = strip::places(stage, &state.subject).name;
        let at = Vec2::new(name.min.x, name.min.y - 66.0);
        Some(field.layout(at, name.width().max(260.0)))
    }

    /// Whether a place is under the widgets.
    fn mine(&self, pane: Rect, at: Vec2) -> bool {
        let stage = self.stage(pane);
        self.rects(&stage).iter().any(|rect| rect.contains(at))
    }
}

#[cfg(test)]
mod tests;
