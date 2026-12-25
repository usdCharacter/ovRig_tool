//! Shape Studio: weights by hand, on the character.
//!
//! A flick on a mesh puts a brush in the hand. The wheel's hub becomes the
//! bead at the pane's edge, which is the brush; a low strip says which joint
//! it paints: the one that owns the skin the wheel was opened on. Nothing
//! else opens, and when the brush is put away both are gone.
//!
//! What a drag means goes by where it begins and what it is made with. On
//! the skin the pen, the left button and, until a pen has been seen, one
//! finger draw; anywhere else, and with a finger after that, a drag turns
//! the camera. With Pick on, a drag or a tap on the skin chooses the joint.
//! What a stroke does is fixed as it begins, so a button let go of or a palm
//! the platform takes away changes nothing about it.
//!
//! The widgets are [`ovrig_overlay::studio`]'s and the weights the
//! engine's ([`paint`]); this is what joins them. Neither the widgets nor a
//! stroke wait for the scene, so a hand goes on while a commit lands.
//!
//! Replaces the slider panel ([`crate::weights`]) for a skin's joints. The
//! panel still has what this has not: weight objects, their volumes and
//! painted layers, and work on chosen points.

mod brush;
mod contours;
mod look;
pub mod paint;
mod ruler;
mod wiggle;

use crate::{Tool, ToolContext, ToolInfo};
use brush::{pressed, Hold, Kind, Meaning};
use contours::Contours;
use look::Dot;
use ovrig_core::Session;
use ovrig_input::{Gesture, StrokePoint};
use ovrig_overlay::icons::Icon;
use ovrig_overlay::studio::{
    bead, card, strip, Answer, Bead, BeadEvent, BrushRing, CardRow, Dock, Hand, JointStrip, Notice,
    RingState, Slot, Stage, Strip, StripEvent, StripState, Subject, Tone, Touch, View, Wait,
};
use ovrig_overlay::{MarkingMenu, MenuContent, MenuItem, MenuRow};
use ovrig_types::{Error, Modifiers, PathId, PointerDevice, Rect, Result, Rgba, Status, Vec2};
use ovrig_viewport::Viewport;
use paint::{Began, Paint, Want};
use ruler::Ruler;
use wiggle::Wiggle;

/// The workspace it works in.
pub const WORKSPACE: &str = "rig.rig";

/// The tool's catalogue entry.
pub const INFO: ToolInfo = ToolInfo {
    id: "studio",
    name: "Shape Studio",
    workspaces: &[WORKSPACE],
    surface: "Marking menu on a mesh: Weights, and the bead and strip while a brush is in hand",
    milestone: 5,
    replaces: "weightPainter: the joint weights of a skin",
};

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

/// What the wheel on a mesh was opened on.
#[derive(Clone, Debug, Default)]
struct Aimed {
    mesh: Option<PathId>,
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
    Orbit(PointerDevice, Vec2),
}

impl Drag {
    fn device(self) -> PointerDevice {
        match self {
            Drag::Stroke(device, _) | Drag::Pick(device) | Drag::Orbit(device, _) => device,
        }
    }
}

/// The tool.
#[derive(Default)]
struct Studio {
    paint: Option<Paint>,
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
    /// The brush's own wheel was last opened on the skin, not on the bead.
    on_skin: bool,
    /// A marking menu is open.
    menu: bool,
    aimed: Aimed,
    /// The joints to choose from, where they are on screen.
    dots: Vec<Dot>,
    /// The dot just reached, swelling.
    swell: f32,
    /// What was put away: the skin, the mesh and the joint.
    last: Option<(PathId, PathId, usize)>,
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

/// What the strip says of a skin in hand.
fn strip_state(paint: &Paint, picking: bool, mirror: bool, view: View) -> StripState<'_> {
    let shown = paint.lit.filter(|_| picking).unwrap_or(paint.joint);
    let joint = paint.joints.get(shown);
    StripState {
        subject: Subject::Joint(JointStrip {
            name: joint.map_or("", |j| j.name()),
            hue: joint.map_or(Rgba::new(0.5, 0.5, 0.5, 1.0), |j| j.hue),
            points: paint.count,
            partner: paint
                .partner
                .and_then(|j| paint.joints.get(j))
                .map(|j| j.name()),
            locked: joint.is_some_and(|j| j.locked),
            picking,
            view,
        }),
        mirror,
        refused: paint.refused.as_deref(),
    }
}

/// How the scene stands for the bead.
fn wait_of(paint: &Paint, landing: bool) -> Wait {
    if landing {
        Wait::Landing
    } else if paint.ready() || paint.refused.is_some() {
        Wait::None
    } else {
        Wait::Opening
    }
}

impl Studio {
    fn open(&self) -> bool {
        self.paint.is_some()
    }

    fn stage(&self, pane: Rect) -> Stage {
        Stage {
            pane,
            dock: self.dock,
            open: self.open(),
            menu: self.menu,
            stroke: self.paint.as_ref().and_then(Paint::stroke_at),
            calm: self.calm,
        }
    }

    /// A drag or a tap on the skin chooses a joint, and draws nothing.
    fn picking(&self) -> bool {
        self.hold.on(Slot::Look)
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
    /// is selected.
    fn take(&mut self, ctx: &mut ToolContext<'_>, kind: Kind) -> Result<()> {
        let asked = std::mem::take(&mut self.aimed);
        self.hold.take(kind);
        if self.open() && asked.at.is_none() {
            // The brush's own wheel: the joint stays.
            return Ok(());
        }
        let from = asked.at;
        let mesh = asked.mesh.or_else(|| {
            let lead = ctx.session.selection.lead()?;
            let deformers = ctx.scene.deformers();
            crate::deformer_toggles::focus(&deformers, Some(lead))
        });
        let refuse = |why: String| Err(Error::new(Status::InvalidArgument, why));
        let Some(mesh) = mesh else {
            return refuse("Open the wheel on a mesh to paint its weights".into());
        };
        let mover = match asked.skin.unwrap_or_else(|| skin_of(ctx, mesh)) {
            Ok(mover) => mover,
            Err(why) => return refuse(why),
        };
        let want = match (asked.point, self.last) {
            (Some(point), _) => Want::Owner(point),
            (None, Some((last, _, joint))) if last == mover => Want::Joint(joint),
            _ => Want::Joint(0),
        };
        self.hold_skin(ctx, mover, mesh, want);
        if let Some(from) = from {
            self.bead.arrive(from);
        }
        Ok(())
    }

    /// Has a skin in hand, with the bead and the strip.
    fn hold_skin(&mut self, ctx: &mut ToolContext<'_>, mover: PathId, mesh: PathId, want: Want) {
        self.settle_down(ctx);
        let same = self.paint.as_mut().filter(|p| p.mover == mover);
        match (same, want) {
            (Some(paint), Want::Joint(joint)) => paint.choose(joint),
            (Some(paint), Want::Owner(point)) if paint.ready() => {
                if let Some(joint) = paint.owner(point) {
                    paint.choose(joint);
                }
            }
            _ => {
                self.paint = Some(Paint::open(ctx, mover, mesh, want, self.view));
                self.mirror = false;
            }
        }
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
        let stage = self.stage(ctx.view.rect);
        let Some(paint) = &self.paint else { return };
        let bead = self.hold.bead(Wait::None, false);
        let state = strip_state(paint, self.picking(), self.mirror, self.view);
        let events = self.bead.drop_all(&stage, &bead);
        self.strip.drop_all(&stage, &state);
        for event in events {
            self.bead_did(event);
        }
        self.ruler = Ruler::default();
        self.hold.held = [false; 3];
    }

    /// Puts the brush away.
    fn close(&mut self, ctx: &mut ToolContext<'_>) {
        self.settle_down(ctx);
        self.hold.kept = [false; 3];
        self.pointer = None;
        self.wheel = None;
        self.dots.clear();
        self.contours = Contours::default();
        self.notice.clear();
        if let Some(paint) = self.paint.take() {
            self.last = Some((paint.mover, paint.mesh, paint.joint));
        }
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
        if let Some(paint) = &mut self.paint {
            paint.drop_stroke(ctx);
            paint.light(None);
        }
        matches!(drag, Some(Drag::Stroke(..) | Drag::Pick(_)))
    }

    /// Paints another joint. A hand on the strip was on the one before.
    fn choose(&mut self, ctx: &mut ToolContext<'_>, joint: usize) {
        self.drop_drag(ctx);
        let stage = self.stage(ctx.view.rect);
        if let Some(paint) = &mut self.paint {
            if paint.joint != joint {
                self.wiggle.drop();
                let state = strip_state(paint, false, self.mirror, self.view);
                self.strip.drop_all(&stage, &state);
            }
            paint.choose(joint);
        }
        self.notice.clear();
        self.refused = false;
    }

    /// Finds a joint by its path or its name.
    fn joint_named(&self, name: &str) -> Result<usize> {
        self.paint
            .as_ref()
            .and_then(|paint| {
                let by = |f: &dyn Fn(&paint::Joint) -> bool| paint.joints.iter().position(f);
                by(&|j| j.path == name).or_else(|| by(&|j| j.name() == name))
            })
            .ok_or_else(|| Error::new(Status::NotFound, format!("the skin has no joint {name}")))
    }

    fn lock(&mut self, joint: usize, on: bool) {
        if let Some(joint) = self.paint.as_mut().and_then(|p| p.joints.get_mut(joint)) {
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

    /// Strokes on both sides, or on one. The engine finds the other side.
    fn set_mirror(&mut self, on: bool) {
        let Some(paint) = &mut self.paint else {
            return;
        };
        match paint.set_mirror(on) {
            Ok(()) => {
                self.mirror = on;
                self.notice.clear();
                self.refused = false;
            }
            Err(error) => {
                self.mirror = false;
                self.refuse(&error.message);
            }
        }
    }

    // The widgets.

    /// Whether a contact that lands here is a widget's.
    fn on_widget(&self, pane: Rect, at: Vec2) -> bool {
        let Some(paint) = &self.paint else {
            return false;
        };
        let stage = self.stage(pane);
        let state = strip_state(paint, self.picking(), self.mirror, self.view);
        !self.menu
            && (self.bead.hit(at, &stage).is_some()
                || self.strip.hit(at, &stage, &state).is_some()
                || self.ruler_place(&stage).is_some_and(|r| r.contains(at)))
    }

    /// Where the value ruler is, for a brush that goes by one.
    fn ruler_place(&self, stage: &Stage) -> Option<Rect> {
        let paint = self.paint.as_ref()?;
        self.hold.kind.most()?;
        let state = strip_state(paint, false, false, View::One);
        Some(ruler::place(stage, &state.subject))
    }

    /// A contact on a widget landed, moved or is gone.
    fn touch(&mut self, ctx: &mut ToolContext<'_>, touch: Touch, phase: Phase) {
        let stage = self.stage(ctx.view.rect);
        let place = self.ruler_place(&stage);
        let Some(paint) = &self.paint else { return };
        let bead = self
            .hold
            .bead(wait_of(paint, self.landing), paint.refused.is_some());
        let state = strip_state(paint, self.picking(), self.mirror, self.view);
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

    fn bead_did(&mut self, event: BeadEvent) {
        match event {
            BeadEvent::Size(change) => self.hold.resize(change.value()),
            BeadEvent::Strength(change) => self.hold.strength = change.value().clamp(0.0, 1.0),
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
            StripEvent::Name(_) => {
                let kept = &mut self.hold.kept[Slot::Look as usize];
                *kept = !*kept;
            }
            StripEvent::Wiggle(at) => self.wiggle.set(at, true),
            StripEvent::View(view) => self.view = view,
            StripEvent::Lock(on) => {
                if let Some(joint) = self.paint.as_ref().map(|p| p.joint) {
                    self.lock(joint, on);
                }
            }
            StripEvent::Mirror(on) => self.set_mirror(on),
            StripEvent::Done => self.close(ctx),
            // A shape's.
            StripEvent::Scrub(_)
            | StripEvent::InBetween
            | StripEvent::NewShape
            | StripEvent::HoldOn(_) => {}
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
        let paint = self.paint.as_ref()?;
        let hit = paint.under(ctx, at)?;
        paint.owner(hit.point)
    }

    fn light(&mut self, ctx: &mut ToolContext<'_>, at: Vec2) {
        let joint = self.joint_under(ctx, at);
        if let Some(paint) = &mut self.paint {
            if joint.is_some() && joint != paint.lit {
                self.swell = 1.0;
            }
            paint.light(joint);
        }
    }

    /// Chooses the joint under a hand that lets go here.
    fn pick(&mut self, ctx: &mut ToolContext<'_>, at: Vec2) -> bool {
        let Some(joint) = self.joint_under(ctx, at) else {
            return false;
        };
        // Held by a button the choice goes on; tapped on, it was for one.
        self.choose(ctx, joint);
        self.hold.kept[Slot::Look as usize] = false;
        true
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
        let Some(paint) = &mut self.paint else {
            return Ok(false);
        };
        let press = pressed(device, point.pressure);
        let began = paint.begin(
            ctx,
            point.position,
            hold.size,
            press,
            point.time,
            |radius| hold.engine(meaning, radius),
        )?;
        self.pointer = Some(point.position);
        match began {
            Began::Missed => return Ok(false),
            Began::Refused(why) => self.refuse(&why),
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
        let Some(paint) = &mut self.paint else {
            return Ok(());
        };
        let kind = match (meaning.kind, meaning.opposite) {
            (Kind::Add, true) => Kind::Subtract,
            (Kind::Subtract, true) => Kind::Add,
            (Kind::Smooth, true) => Kind::Sharpen,
            (Kind::Sharpen, true) => Kind::Smooth,
            (kind, _) => kind,
        };
        let did = match kind {
            Kind::Add => "Add weight to",
            Kind::Subtract => "Take weight from",
            Kind::Set => "Set the weight of",
            Kind::Scale => "Scale the weight of",
            Kind::Smooth => "Smooth the weight of",
            Kind::Sharpen => "Sharpen the weight of",
            Kind::Average => "Average the weight of",
        };
        if paint.end(ctx, did)? {
            self.landing = true;
            self.ring.landed();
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

    /// The brush's own wheel and its list.
    fn wheel_content(&self) -> MenuContent {
        let items = WHEEL
            .iter()
            .map(|kind| match kind {
                Some(kind) => {
                    MenuItem::new(&format!("studio.weight.{}", kind.word()), kind.label())
                        .with_icon(kind.icon())
                }
                None => MenuItem::new("studio.weight.gradient", "Gradient")
                    .with_icon(Icon::WeightRamp)
                    .refusing("Gradient is still to come"),
            })
            .collect();
        let mut rows = Vec::new();
        if let Some(paint) = &self.paint {
            let joint = paint.joint();
            rows.push(MenuRow::header(joint.map_or("Weights", |j| j.name())));
            rows.push(MenuRow::new("studio.pick on", "Pick another joint").with_icon(Icon::Pick));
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
        menu.title = "Weights".into();
        menu
    }

    // Drawing.

    /// Where the joints are on screen, while one is chosen.
    fn place_dots(&mut self, ctx: &ToolContext<'_>) {
        self.dots.clear();
        if !self.picking() {
            return;
        }
        let Some(paint) = &self.paint else { return };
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
        let Some(paint) = &self.paint else { return };
        let (Some((hit, normal)), Some(at)) = (paint.over, self.pointer) else {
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
            let locked = paint.joint().is_some_and(|j| j.locked);
            let tone = if self.refused || locked || paint.refused.is_some() {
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
                pulled_from: None,
            };
            self.ring.draw(list, stage, &state);
        }
        let Some(rows) = paint.rows() else { return };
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
                    painted: *joint == paint.joint,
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
            let Some(kind) = Kind::named(kind) else {
                return Err(Error::new(
                    Status::NotFound,
                    format!("no weight brush {kind}"),
                ));
            };
            self.take(ctx, kind)?;
            return Ok(true);
        }
        match name {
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
                let Some((mover, mesh, joint)) = self.last.filter(|_| !self.open()) else {
                    return Ok(true);
                };
                self.hold_skin(ctx, mover, mesh, Want::Joint(joint));
                return Ok(true);
            }
            _ => {}
        }
        // The rest is for a brush in hand; with none the command, which may
        // be a key's, is not this tool's.
        let Some(paint) = &self.paint else {
            return Ok(false);
        };
        let joint = paint.joint;
        let locked = paint.joint().is_some_and(|j| j.locked);
        let size = self.hold.size;
        let strength = self.hold.strength;
        match name {
            "size" => self.hold.resize(number(word)?),
            "bigger" => self.hold.resize(size * 1.15),
            "smaller" => self.hold.resize(size / 1.15),
            "strength" => self.hold.strength = number(word)?.clamp(0.0, 1.0),
            "stronger" => self.hold.strength = (strength + 0.05).min(1.0),
            "weaker" => self.hold.strength = (strength - 0.05).max(0.0),
            "value" => self.hold.set_value(self.hold.kind, number(word)?),
            "smooth" | "opposite" | "pick" => {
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
            "lock" if word.is_empty() => self.lock(joint, !locked),
            "lock" => {
                let joint = self.joint_named(word)?;
                let locked = self.paint.as_ref().is_some_and(|p| p.joints[joint].locked);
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
                self.set_mirror(on);
            }
            "wiggle" => self
                .wiggle
                .set(Vec2::new(number(word)?.clamp(-1.0, 1.0), 0.0), true),
            "close" => self.close(ctx),
            _ => return Ok(false),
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
        self.aimed = Aimed {
            mesh,
            skin: mesh.map(|mesh| skin_of(ctx, mesh)),
            at,
            point: at.and_then(|at| {
                let (origin, direction) = ctx.view.ray(at);
                let hit = ctx.scene.mesh_cast(origin, direction)?;
                (Some(hit.mesh) == mesh).then_some(hit.point)
            }),
        };
    }

    fn menu_items(&self, session: &Session) -> Vec<MenuItem> {
        if session.workspace != WORKSPACE || self.aimed.mesh.is_none() {
            return Vec::new();
        }
        let weights = MenuItem::submenu(WEDGES[1], "Weights", self.wheel_content().items)
            .with_icon(Icon::Brush);
        let weights = match &self.aimed.skin {
            Some(Err(why)) => MenuItem {
                children: Vec::new(),
                ..weights.refusing(why)
            },
            _ => weights,
        };
        vec![
            MenuItem::new(WEDGES[0], "Sculpt")
                .with_icon(Icon::Grab)
                .refusing("Sculpting is still to come"),
            weights,
        ]
    }

    fn menu_rows(&self, session: &Session) -> Vec<MenuRow> {
        if session.workspace != WORKSPACE || self.aimed.mesh.is_some() {
            return Vec::new();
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
        self.paint.as_ref()?.under(ctx, at)?;
        self.aimed = Aimed::default();
        self.on_skin = true;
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

    fn takes_back(&self) -> bool {
        matches!(self.drag, Some(Drag::Stroke(..)))
    }

    fn goes_on(&mut self, ctx: &mut ToolContext<'_>, gesture: &Gesture) -> bool {
        let (device, at, drag) = match gesture {
            Gesture::Tap {
                device, position, ..
            } => (*device, *position, false),
            Gesture::DragBegin { device, point, .. } => (*device, point.position, true),
            _ => return false,
        };
        let ready = ctx.session.workspace == WORKSPACE
            && ctx.session.mesh_panel == INFO.id
            && self.paint.as_ref().is_some_and(Paint::ready)
            && self.free(ctx, at);
        if !ready {
            return false;
        }
        if drag && !self.draws(device) {
            return true;
        }
        let on_skin = |paint: &Paint, ctx: &mut ToolContext<'_>| paint.under(ctx, at).is_some();
        drag || self.paint.as_ref().is_some_and(|p| on_skin(p, ctx))
    }

    fn on_gesture(&mut self, ctx: &mut ToolContext<'_>, gesture: &Gesture) -> Result<bool> {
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
                if self.drag.is_some_and(|drag| drag.device() != *device) {
                    // Another hand is drawing.
                    return Ok(true);
                }
                self.drop_drag(ctx);
                if self.draws(*device) {
                    if self.picking() {
                        if self.joint_under(ctx, at).is_some() {
                            self.drag = Some(Drag::Pick(*device));
                            // A button held through this was held.
                            self.bead.stroke_began();
                            self.pointer = Some(at);
                            self.light(ctx, at);
                            return Ok(true);
                        }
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
                        if let Some(paint) = self.paint.as_mut().filter(|_| !ends) {
                            // A pen that has lifted presses with nothing.
                            let press = pressed(*device, point.pressure);
                            paint.carry(ctx, at, press, point.time);
                        }
                    }
                    Some(Drag::Pick(_)) => {
                        self.pointer = Some(at);
                        self.light(ctx, at);
                    }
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
                    Some(Drag::Pick(_)) => {
                        self.pick(ctx, at);
                    }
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

    fn draw(&mut self, ctx: &mut ToolContext<'_>, viewport: &mut Viewport) -> Result<()> {
        let now = viewport.clock;
        let dt = self.clock.map_or(0.0, |last| (now - last).clamp(0.0, 0.1)) as f32;
        self.clock = Some(now);
        self.menu = viewport.menu_open();
        self.undo = ctx.session.history.undo_depth();
        self.landing &= ctx.session.unsettled();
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
        let there = match &mut self.paint {
            Some(paint) => paint.keep_up(ctx)?,
            None => true,
        };
        if !there {
            self.close(ctx);
            ctx.session.said = Some("The skin was removed: the brush is away".into());
        }
        let view = self.shown_as();
        self.place_dots(ctx);
        if let Some(paint) = &mut self.paint {
            paint.show_as(view);
            if view != View::All || !self.hold.on(Slot::Look) {
                paint.light(None);
            }
        }
        let stage = self.stage(viewport.rect);
        // A stroke stays on the pose it began on: the ball waits for it.
        if stage.stroke.is_none() {
            let joint = self.paint.as_ref().and_then(|p| p.joint()).map(|j| j.prim);
            self.wiggle.show(ctx, joint)?;
        }
        let Some(paint) = &self.paint else {
            return Ok(());
        };
        let bead = self
            .hold
            .bead(wait_of(paint, self.landing), paint.refused.is_some());
        let state = strip_state(paint, self.picking(), self.mirror, self.view);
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
        if lines && paint.ready() {
            let (values, stamp) = (paint.values(), paint.stamp);
            self.contours.refresh(ctx, paint.mesh, values, stamp);
            self.contours.draw(ctx, &mut list);
        }
        if self.picking() {
            look::draw_dots(&mut list, &self.dots, paint.lit, self.swell);
        }
        self.draw_brush(ctx, &stage, &mut list);
        if let (true, Some(at), Some(joint)) = (
            self.picking() && !self.menu,
            self.pointer,
            paint.lit.and_then(|n| paint.joints.get(n)),
        ) {
            look::draw_name(&mut list, stage.pane, at, joint.name(), joint.hue);
        }
        self.strip.draw(&mut list, &stage, &state);
        let ruler = self.ruler_place(&stage).filter(|_| stage.stroke.is_none());
        if let (Some(place), Some(most), false) = (ruler, self.hold.kind.most(), self.menu) {
            let value = self.hold.value(self.hold.kind);
            self.ruler.draw(&mut list, place, value, most);
        }
        self.bead.draw(&mut list, &stage, &bead);
        self.notice.draw(&mut list, &stage);
        viewport.editor_overlay = list;

        viewport.claims.extend(self.rects(&stage));
        // A tap on the skin is a dab; one off it still picks.
        viewport.tap_claims.push(viewport.rect);
        if let Some(at) = self.wheel.take() {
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
        let paint = self.paint.as_ref()?;
        let beads = bead::places(&stage);
        let state = strip_state(paint, false, false, View::One);
        let parts = strip::places(&stage, &state.subject);
        let middle = ovrig_overlay::ink::middle;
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
            "mirror" => middle(parts.mirror),
            "done" => middle(parts.done),
            "value" => middle(self.ruler_place(&stage)?),
            _ => {
                let name = what.strip_prefix("joint:")?;
                let joint = self.joint_named(name).ok()?;
                self.dots.iter().find(|dot| dot.joint == joint)?.at
            }
        })
    }

    fn describe(&self) -> Option<String> {
        let Some(paint) = &self.paint else {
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
        } else if meaning.opposite {
            "opposite"
        } else if meaning.kind != self.hold.kind {
            "smooth"
        } else {
            "none"
        };
        let state = if paint.refused.is_some() {
            "refused"
        } else if paint.stroking() {
            "drawing"
        } else if paint.ready() {
            "ready"
        } else {
            "opening"
        };
        let weight = |joint: usize| {
            let (hit, _) = paint.over?;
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
        let mut line = format!(
            "studio task=weights brush={} mode={mode} state={state} mirror={} partner={} size={:.0} \
             strength={:.2} stroke={} undo={} joint={} value={:.2} view={} locked={} points={} \
             sum_error={:.6} lines={} wiggle={} control={} hand={} landing={} pen={} over={} lit={}",
            self.hold.kind.word(),
            on(self.mirror),
            named(paint.partner),
            self.hold.size,
            self.hold.strength,
            yes(paint.stroking()),
            self.undo,
            named(Some(paint.joint)),
            self.hold.value(self.hold.kind),
            view_word(self.shown_as()),
            yes(paint.joint().is_some_and(|j| j.locked)),
            paint.count,
            paint.sum_error,
            self.contours.len(),
            on(self.wiggle.moving()),
            self.wiggle.control().unwrap_or("none"),
            match self.dock.hand {
                Hand::Left => "left",
                Hand::Right => "right",
            },
            yes(self.landing),
            yes(self.pen_seen),
            weight(paint.joint).map_or("none".into(), |w| format!("{w:.3}")),
            named(paint.lit),
        );
        let why = self.notice.why().or(paint.refused.as_deref());
        if let Some(why) = why {
            line += &format!(" refused=\"{}\"", why.replace(' ', "_"));
        }
        Some(line)
    }
}

impl Studio {
    /// The brush follows a pointer with nothing down.
    fn hover(&mut self, ctx: &mut ToolContext<'_>, at: Vec2) {
        self.pointer = None;
        self.refused = self.notice.why().is_some() && self.refused;
        let free = self.free(ctx, at);
        let Some(paint) = &mut self.paint else { return };
        if free && paint.hover(ctx, at) || self.hold.on(Slot::Look) && free {
            self.pointer = Some(at);
        }
        if self.hold.on(Slot::Look) {
            if free {
                self.light(ctx, at);
            } else {
                paint.light(None);
            }
        }
    }

    /// What the widgets cover: no menu opens there and nothing behind them
    /// is touched.
    fn rects(&self, stage: &Stage) -> Vec<Rect> {
        let Some(paint) = &self.paint else {
            return Vec::new();
        };
        let at = bead::places(stage);
        let half = bead::REACH;
        let column = Rect {
            min: Vec2::new(at.bead.x - half, at.grip.y - 24.0),
            max: Vec2::new(at.bead.x + half, at.buttons[2].y + bead::BUTTON_REACH),
        };
        let state = strip_state(paint, false, false, View::One);
        let mut rects = vec![column, strip::places(stage, &state.subject).strip];
        rects.extend(self.ruler_place(stage));
        rects
    }

    /// Whether a place is under the widgets.
    fn mine(&self, pane: Rect, at: Vec2) -> bool {
        let stage = self.stage(pane);
        self.rects(&stage).iter().any(|rect| rect.contains(at))
    }
}

#[cfg(test)]
mod tests;
