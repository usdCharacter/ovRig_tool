//! The property editor for a finger and a pen.
//!
//! Every property of the selected prim is a strip as tall as a fingertip,
//! and the strip is the control: a drag along it moves the value it shows.
//! A number slides along a ruler, a flag is thrown over, a token is flicked
//! through its choices, a colour goes round its hues, digits in a name are
//! turned. Moving off the strip changes the gear of the drag, up for finer
//! and down for coarser, and a firm press keeps it to whole steps. A drag
//! that sets out up or down scrolls instead.
//!
//! A tap opens a strip into a pad with everything its type can do (see
//! [`pad`]). A mesh's points open into the mesh: with them open a pen or a
//! finger on the mesh pulls, smooths and puffs it where it stands, at the
//! cost of what the brush reaches (see [`sculpt`]).
//!
//! Nothing is authored while a hand is down. What it does is previewed, on
//! the rig through overrides and in the viewport through
//! [`Session::live`](ovrig_core::Session), and goes to the stage as one undo
//! step when it lifts, away from the thread that draws.
//!
//! The editor is opened on the selection from the marking menu's list, or
//! by a tap of a finger or a pen on a value the outliner or the avar HUD
//! shows, in every workspace.
//!
//! Replaces: usdview's attribute value editor.

mod feel;
mod ink;
mod look;
mod pad;
mod sculpt;
mod wave;

pub use feel::{gear, gear_name};

use crate::ahead::Ahead;
use crate::mesh_in_hand::takes_over;
use crate::{outliner, Tool, ToolContext, ToolInfo};
use ink::{faded, inset, middle, mixed, Ink};
use look::{Parts, Scenery};
use ovrig_core::{Command, Panel, SelectMode, Session, Transaction, Wire};
use ovrig_input::{Gesture, StrokePoint, TextInput};
use ovrig_overlay::text::{FieldHit, TextField, TextOutcome};
use ovrig_overlay::{layers, theme, Closer, MenuRow, Spring};
use ovrig_scene::Scene;
use ovrig_types::{
    font, math, PathId, PointerDevice, PropertyInfo, Rect, Result, Rgba, ValueSource, Vec2,
    IDENTITY,
};
use ovrig_viewport::{ViewState, Viewport};
use pad::{Body, Edit, Hand, Pad, Part, Shown};
use sculpt::{Brush, Sculpt};

/// The tool's catalogue entry.
pub const INFO: ToolInfo = ToolInfo {
    id: "munge",
    name: "Properties",
    workspaces: &["animate", "rig.prim_layer", "rig.rig", "rig.graph"],
    surface: "Panel of strips and pads for the selected prim's properties, and its mesh's points in the viewport",
    milestone: 2,
    replaces: "usdview attribute value editor",
};

const WIDTH: f32 = 396.0;
const HEAD: f32 = 50.0;
const STRIP: f32 = 46.0;
const GAP: f32 = 4.0;
const SIDE: f32 = 12.0;
/// How much of a strip its value has.
const VALUE: f32 = 0.56;
/// The dot at a strip's right end, a finger wide.
const DOT: f32 = 34.0;
/// The room left over the panel and under it.
const ABOVE: f32 = 56.0;
const BELOW: f32 = 92.0;
/// Pixels a wheel notch scrolls.
const WHEEL: f32 = 60.0;
const LAYER: u32 = layers::EDITOR;
/// How far a pen goes while it lifts.
const LIFT: f32 = 12.0;

/// The tool.
pub fn tool() -> Box<dyn Tool> {
    Box::new(Munge::default())
}

/// A property in the list.
struct Strip {
    pad: Pad,
}

/// What a drag is doing.
enum Drag {
    /// On a strip, not yet along it or across it.
    Undecided {
        strip: usize,
        from: Vec2,
        along: f32,
    },
    /// Moving a closed property's value.
    Strip(usize),
    /// On a part of the open pad.
    Pad(Rect),
    Scroll {
        from: f32,
        at: f32,
    },
    Carry {
        from: Vec2,
        corner: Vec2,
    },
    /// On the mesh.
    Stroke,
    /// Beside the mesh whose points are open: it turns the camera.
    Orbit(Vec2),
}

/// What the keyboard is writing.
enum Target {
    /// The numbers of the open pad.
    Numbers,
    /// Its text.
    Text,
    /// An entry of its list, or one past the last for a new one.
    Entry(usize),
}

struct Typing {
    field: TextField,
    target: Target,
    note: Option<String>,
}

/// The stage as written, the time and the prim the list was read for.
type Read = (u64, u64, Option<PathId>);

struct Munge {
    open: bool,
    prim: Option<PathId>,
    /// The prim's name and its type.
    title: (String, String),
    strips: Vec<Strip>,
    /// Properties nothing authors, shown or not.
    more: bool,
    left_out: usize,
    read: Option<Read>,
    /// The open property.
    focus: Option<PathId>,
    pad: Option<Pad>,
    /// How far open it is.
    grown: Spring,
    /// How far the panel has come in.
    shown: Spring,
    /// How far it has stood back from what is being moved in the scene.
    aside: Spring,
    scroll: Spring,
    /// How fast the list is being thrown.
    thrown: f32,
    drag: Option<Drag>,
    /// The gesture just given came before the mesh was ready.
    put_off: bool,
    /// The value in hand, on its way to the picture.
    ahead: Ahead,
    /// Where the panel was carried to.
    corner: Option<Vec2>,
    panel: Rect,
    parts: Parts,
    typing: Option<Typing>,
    sculpt: Option<Sculpt>,
    /// The mesh put away last, which may still be shown ahead of the stage.
    left: Option<PathId>,
    clock: Option<f64>,
    /// The hand on it: where, what it is and how it presses.
    hand: Option<(Vec2, PointerDevice, f32)>,
    /// When the brush goes from the mesh, the hand that had it having lifted.
    lifted: Option<f64>,
    /// Where a pen last pressed hard.
    firm: Option<Vec2>,
    /// What a wire would name if it were let go here.
    aim: Option<(PathId, String)>,
    /// Something it has to say, and until when.
    note: Option<(String, f64)>,
    /// What was last drawn, for its room.
    front: ovrig_types::draw::DrawList,
}

impl Default for Munge {
    fn default() -> Munge {
        Munge {
            open: false,
            prim: None,
            title: Default::default(),
            strips: Vec::new(),
            more: false,
            left_out: 0,
            read: None,
            focus: None,
            pad: None,
            grown: Spring::new(0.0),
            shown: Spring::new(0.0),
            aside: Spring::new(0.0),
            scroll: Spring::new(0.0),
            thrown: 0.0,
            drag: None,
            put_off: false,
            ahead: Ahead::default(),
            corner: None,
            panel: Rect::default(),
            parts: Vec::new(),
            typing: None,
            sculpt: None,
            left: None,
            clock: None,
            hand: None,
            firm: None,
            lifted: None,
            aim: None,
            note: None,
            front: Default::default(),
        }
    }
}

/// Whether a property's edits are keys when nothing was chosen for it.
fn keyed_already(property: &PropertyInfo) -> bool {
    matches!(property.source, ValueSource::Samples | ValueSource::Spline)
}

/// Whether an edit of a property is written as a key.
pub fn keys(session: &Session, property: &PropertyInfo) -> bool {
    session
        .edit_keys
        .get(&property.path)
        .copied()
        .unwrap_or_else(|| keyed_already(property))
}

/// Switches a property's edits between keys and its default.
pub fn switch_keys(session: &mut Session, property: &PropertyInfo) {
    let now = !keys(session, property);
    if now == keyed_already(property) {
        session.edit_keys.remove(&property.path);
    } else {
        session.edit_keys.insert(property.path, now);
    }
}

/// Where the panel is when nobody has carried it: beside the outliner where
/// that is docked, and at the right of the viewport elsewhere.
fn home(session: &Session, pane: Rect) -> Vec2 {
    let docked = outliner::shows(session.workspace) && !session.outliner_away;
    let right = if docked {
        outliner::beside(pane).max.x
    } else {
        pane.max.x - 16.0
    };
    Vec2::new((right - WIDTH).max(pane.min.x + 8.0), pane.min.y + ABOVE)
}

/// How hard a stroke on the mesh presses. A finger has no pressure to speak
/// of.
fn pressed(device: PointerDevice, point: &StrokePoint) -> f32 {
    match device {
        PointerDevice::Pen | PointerDevice::Eraser => point.pressure,
        _ => 0.6,
    }
}

impl Munge {
    fn show(&mut self, session: &Session) -> bool {
        self.open && INFO.workspaces.contains(&session.workspace)
    }

    fn put_away(&mut self, session: &mut Session) {
        self.close_pad(session);
        self.open = false;
        self.typing = None;
        self.drag = None;
    }

    fn close_pad(&mut self, session: &mut Session) {
        if let Some(mut sculpt) = self.sculpt.take() {
            sculpt.cancel(session);
            self.left = Some(sculpt.mesh);
        }
        self.pad = None;
        self.focus = None;
        self.typing = None;
        session.wire = None;
    }

    // ---- What is listed ---------------------------------------------------

    /// Reads the prim's properties again when the stage, the time or the
    /// selection moved, and the open one's value with them.
    fn refresh(&mut self, ctx: &mut ToolContext<'_>) {
        if let Some(property) = ctx.session.munge.take() {
            self.open_on(ctx, property);
        }
        if !self.open || self.held() {
            return;
        }
        let lead = ctx.session.selection.lead();
        let now = (ctx.scene.authored(), ctx.session.time().to_bits(), lead);
        if self.read == Some(now) {
            return;
        }
        let other = lead != self.prim;
        self.read = Some(now);
        if other {
            self.close_pad(ctx.session);
            self.prim = lead;
            self.strips.clear();
            self.scroll.put(0.0);
            self.more = false;
        }
        let Some(prim) = lead else {
            self.title = Default::default();
            self.left_out = 0;
            self.strips.clear();
            return;
        };
        if let Some(info) = ctx.scene.prim_info(prim) {
            self.title = (info.name, info.type_name);
        }
        self.list(ctx.scene, prim);
        self.follow(ctx);
    }

    /// Lists the properties: what is authored first, then the rest once
    /// they are asked for.
    fn list(&mut self, scene: &mut dyn Scene, prim: PathId) {
        let (mut listed, rest): (Vec<PropertyInfo>, Vec<PropertyInfo>) = scene
            .properties(prim)
            .into_iter()
            .partition(|p| p.authored || p.links > 0 || Some(p.path) == self.focus);
        // A prim that authors nothing shows everything it could.
        if listed.is_empty() {
            self.more = true;
        }
        self.left_out = rest.len();
        if self.more {
            listed.extend(rest);
        }
        let mut before = std::mem::take(&mut self.strips);
        for property in listed {
            // One that was there keeps what is still moving in it.
            let kept = before.iter().position(|s| {
                s.pad.property.path == property.path
                    && s.pad.property.type_name == property.type_name
            });
            let pad = match kept {
                Some(n) => {
                    let mut pad = before.swap_remove(n).pad;
                    pad.property = property;
                    pad.read(scene);
                    pad
                }
                None => Pad::glance(scene, &property),
            };
            self.strips.push(Strip { pad });
        }
    }

    /// Brings the open pad and the mesh in hand in line with the stage.
    fn follow(&mut self, ctx: &mut ToolContext<'_>) {
        let Some(at) = self.focused() else {
            if self.focus.is_some() {
                self.close_pad(ctx.session);
            }
            return;
        };
        let property = self.strips[at].pad.property.clone();
        let Some(pad) = &mut self.pad else {
            return;
        };
        let retyped = pad.property.type_name != property.type_name;
        pad.property = property.clone();
        pad.read(ctx.scene);
        if retyped {
            self.pad = Some(Pad::open(ctx.scene, &property));
        } else if pad.ty.array && pad.ty.numeric() {
            match &mut self.sculpt {
                Some(sculpt) => {
                    if sculpt.sync(ctx.scene, ctx.session) {
                        pad.read_wave(ctx.scene);
                    } else {
                        let moved = std::mem::take(&mut sculpt.touched);
                        pad.follow(&moved, sculpt.authored());
                    }
                }
                None => pad.read_wave(ctx.scene),
            }
        }
    }

    fn focused(&self) -> Option<usize> {
        let focus = self.focus?;
        self.strips
            .iter()
            .position(|s| s.pad.property.path == focus)
    }

    fn held(&self) -> bool {
        matches!(
            self.drag,
            Some(Drag::Strip(_) | Drag::Pad(_) | Drag::Stroke)
        )
    }

    /// Opens the editor on a property, its prim becoming the selection.
    fn open_on(&mut self, ctx: &mut ToolContext<'_>, property: PathId) {
        let Ok(path) = ctx.scene.path_text(property) else {
            return;
        };
        let Some(prim) = path
            .split('.')
            .next()
            .and_then(|prim| ctx.scene.path_id(prim).ok())
        else {
            return;
        };
        if ctx.session.selection.lead() != Some(prim) {
            ctx.session.selection.apply(SelectMode::Replace, &[prim]);
        }
        self.open = true;
        self.close_pad(ctx.session);
        // Listed, whether it is authored or not.
        self.focus = Some(property);
        self.prim = Some(prim);
        self.read = None;
        self.strips.clear();
        if let Some(info) = ctx.scene.prim_info(prim) {
            self.title = (info.name, info.type_name);
        }
        self.list(ctx.scene, prim);
        self.focus = None;
        if let Some(at) = self
            .strips
            .iter()
            .position(|s| s.pad.property.path == property)
        {
            self.open_strip(ctx, at);
        }
        self.read = Some((
            ctx.scene.authored(),
            ctx.session.time().to_bits(),
            Some(prim),
        ));
    }

    fn open_strip(&mut self, ctx: &mut ToolContext<'_>, at: usize) {
        self.close_pad(ctx.session);
        let property = self.strips[at].pad.property.clone();
        let mut pad = Pad::open(ctx.scene, &property);
        // A mesh's points open into the mesh.
        if property.name == "points" && property.type_name == "point3f[]" && property.links == 0 {
            if let Some(prim) = self.prim {
                self.sculpt = Sculpt::new(ctx.scene, prim, property.path);
            }
        }
        pad.step(0.0);
        self.pad = Some(pad);
        self.focus = Some(property.path);
        self.grown.put(0.0);
        self.grown.aim(1.0);
        // All of it in view, its strip at the top if it is a tall one.
        let top = self.strip_top(at);
        let tall = STRIP + self.pad_height() + GAP;
        let view = self.view_height();
        let mut to = self.scroll.to;
        if top + tall > to + view {
            to = top + tall - view;
        }
        self.scroll.aim(to.min(top).max(0.0));
    }

    // ---- Where it is ------------------------------------------------------

    fn pad_height(&self) -> f32 {
        self.pad
            .as_ref()
            .map_or(0.0, |pad| pad.height(self.sculpt.is_some()))
    }

    /// Where strip `at` starts down the list.
    fn strip_top(&self, at: usize) -> f32 {
        let open = self
            .focused()
            .filter(|f| *f < at)
            .map_or(0.0, |_| self.pad_height() * self.grown.at);
        at as f32 * (STRIP + GAP) + open
    }

    /// How tall the list is.
    fn list_height(&self) -> f32 {
        let more = if self.left_out > 0 { STRIP + GAP } else { 0.0 };
        self.strip_top(self.strips.len()) + more
    }

    fn view_height(&self) -> f32 {
        (self.panel.height() - HEAD - 8.0).max(0.0)
    }

    fn place(&mut self, session: &Session, pane: Rect) {
        let most = (pane.height() - ABOVE - BELOW).max(200.0);
        // As tall as it will be once what is opening is open.
        let open = self.pad_height();
        let more = if self.left_out > 0 { STRIP + GAP } else { 0.0 };
        let list = self.strips.len() as f32 * (STRIP + GAP) + open + more;
        let tall = (HEAD + list.max(60.0) + 12.0).min(most);
        let corner = self.corner.unwrap_or_else(|| home(session, pane));
        let x = corner.x.min(pane.max.x - WIDTH - 4.0).max(pane.min.x + 4.0);
        let y = corner.y.min(pane.max.y - tall - 8.0).max(pane.min.y + 30.0);
        self.panel = Rect::from_xywh(x, y, WIDTH.min(pane.width() - 8.0), tall);
    }

    fn part_at(&self, at: Vec2) -> Option<(Part, Rect)> {
        self.parts
            .iter()
            .rev()
            .find(|(_, rect)| rect.contains(at))
            .copied()
    }

    /// Where along a strip's value a place is: 0 to 1, or less on its name.
    fn along(&self, x: f32) -> f32 {
        let value = self.value_rect(0.0);
        (x - value.min.x) / value.width()
    }

    /// The value's room on a strip that starts at `top`.
    fn value_rect(&self, top: f32) -> Rect {
        let left = self.panel.min.x + SIDE;
        let wide = self.panel.width() - 2.0 * SIDE;
        let value = wide * VALUE;
        Rect::from_xywh(left + wide - value - DOT, top, value, STRIP)
    }

    // ---- Edits ------------------------------------------------------------

    fn author(&mut self, session: &mut Session, property: &PropertyInfo, edit: Edit) {
        let time = if keys(session, property) {
            session.time()
        } else {
            f64::NAN
        };
        let name = pad::leaf(&property.name);
        let attribute = property.path;
        let (label, command) = match edit {
            Edit::Numbers(values) => (
                format!("Set {name}"),
                Command::SetValues {
                    attribute,
                    time,
                    values,
                },
            ),
            Edit::Elements(elements, values) => (
                match elements.len() {
                    1 => format!("Set {name} [{}]", elements[0]),
                    n => format!("Pull {n} of {name}"),
                },
                Command::SetElements {
                    attribute,
                    time,
                    elements,
                    values,
                },
            ),
            Edit::Texts(texts) => (
                format!("Set {name}"),
                Command::SetTexts {
                    attribute,
                    time,
                    texts,
                },
            ),
            Edit::Links(targets) => (
                format!("Wire {name}"),
                Command::SetTargets {
                    relationship: attribute,
                    targets,
                },
            ),
        };
        session.commit(
            Transaction {
                label,
                commands: vec![command],
            },
            true,
        );
        self.read = None;
    }

    /// Shows what a hand has made of a value before anything is written:
    /// on the rig, and in the viewport.
    fn preview(&mut self, ctx: &mut ToolContext<'_>, strip: Option<usize>) -> Result<()> {
        let pad = match strip {
            Some(n) => self.strips.get(n).map(|s| &s.pad),
            None => self.pad.as_ref(),
        };
        let Some(pad) = pad else {
            return Ok(());
        };
        let property = &pad.property;
        match pad.shown() {
            Some(Shown::Numbers(numbers)) => self.ahead.numbers(ctx, property, numbers)?,
            Some(Shown::Texts(texts)) => self.ahead.texts(ctx, property, texts),
            Some(Shown::Array { all, moved, values }) => match (&mut self.sculpt, strip) {
                // A mesh's points are its picture's own.
                (Some(sculpt), None) => sculpt.lay(ctx.session, &moved, &values)?,
                _ => self.ahead.array(ctx, property, all, moved, &values),
            },
            None => {}
        }
        Ok(())
    }

    fn drop_preview(&mut self, ctx: &mut ToolContext<'_>) -> Result<()> {
        if let Some(sculpt) = &mut self.sculpt {
            sculpt.unlay(ctx.session)?;
        }
        self.ahead.cancel(ctx)
    }

    fn say(&mut self, text: impl Into<String>) {
        let until = self.clock.unwrap_or(0.0) + 3.5;
        self.note = Some((text.into(), until));
    }

    // ---- Wires ------------------------------------------------------------

    /// What a wire let go at a place would name: what a list says is there,
    /// or the control or the mesh the viewport shows there. A connection
    /// ends on a property, so on a prim it takes the one that fits.
    fn wire_target(&self, ctx: &mut ToolContext<'_>, at: Vec2) -> Option<(PathId, String)> {
        let pad = self.pad.as_ref()?;
        if self.panel.contains(at) {
            return None;
        }
        let over = ctx.session.wire.as_ref().and_then(|w| w.over.clone());
        let listed = ctx.session.panels.iter().any(|p| p.contains(at));
        let (path, name) = match over {
            Some(over) => over,
            None if listed => return None,
            None => {
                let (origin, direction) = ctx.view.ray(at);
                let prim = crate::control_wires::control_at(ctx.scene, ctx.session, ctx.view, at)
                    .or_else(|| ctx.scene.mesh_cast(origin, direction).map(|hit| hit.mesh))
                    .filter(|p| p.is_valid())?;
                let text = ctx.scene.path_text(prim).ok()?;
                (prim, text.rsplit('/').next().unwrap_or(&text).to_string())
            }
        };
        if pad.property.relationship {
            return Some((path, name));
        }
        let text = ctx.scene.path_text(path).ok()?;
        if path == pad.property.path {
            return None;
        }
        if text.contains('.') {
            return Some((path, name));
        }
        // The property of the same name, or the first of the same type, an
        // output before anything else.
        let mut fits: Vec<PropertyInfo> = ctx
            .scene
            .properties(path)
            .into_iter()
            .filter(|p| p.type_name == pad.property.type_name && p.path != pad.property.path)
            .collect();
        fits.sort_by_key(|p| {
            (
                p.name != pad.property.name,
                !p.name.starts_with("outputs:"),
                !p.authored,
            )
        });
        let fit = fits.first()?;
        Some((fit.path, format!("{name}.{}", fit.name)))
    }

    fn end_wire(&mut self, ctx: &mut ToolContext<'_>, at: Vec2) {
        let target = self.wire_target(ctx, at);
        ctx.session.wire = None;
        self.aim = None;
        let Some(pad) = &mut self.pad else {
            return;
        };
        pad.end();
        let Some((target, name)) = target else {
            let what = if pad.property.relationship {
                "a prim"
            } else {
                "something with a value of this type"
            };
            if !self.panel.contains(at) {
                self.say(format!("Let go of it over {what}"));
            }
            return;
        };
        let mut links: Vec<PathId> = pad.links.iter().map(|l| l.path).collect();
        if links.contains(&target) {
            self.say(format!("It names {name} already"));
            return;
        }
        links.push(target);
        let property = pad.property.clone();
        self.author(ctx.session, &property, Edit::Links(links));
    }

    // ---- The hand ---------------------------------------------------------

    /// What the hand is doing. A pen that has pressed hard stays firm while
    /// it is where it was: it lets go of its pressure as it lifts, and the
    /// step it was on would go with it.
    fn hand<'a>(
        &mut self,
        session: &Session,
        view: &'a ViewState,
        point: &StrokePoint,
        device: PointerDevice,
    ) -> Hand<'a> {
        let pen = matches!(device, PointerDevice::Pen | PointerDevice::Eraser);
        if pen && point.pressure >= feel::FIRM {
            self.firm = Some(point.position);
        } else if self
            .firm
            .is_some_and(|at| !pen || at.distance(point.position) > LIFT)
        {
            self.firm = None;
        }
        Hand {
            at: point.position,
            firm: session.holds.step || self.firm.is_some(),
            time: point.time,
            view,
        }
    }

    fn begin(
        &mut self,
        ctx: &mut ToolContext<'_>,
        device: PointerDevice,
        point: &StrokePoint,
    ) -> Result<bool> {
        let at = point.position;
        if let Some(with) = self.strokes() {
            if !takes_over(device, with) {
                return Ok(true);
            }
            self.cancelled(ctx)?;
        }
        let hand = self.hand(ctx.session, ctx.view, point, device);
        if !self.panel.contains(at) {
            // On the mesh whose points are open, but not through a panel.
            if ctx.session.panels.iter().any(|p| p.contains(at)) {
                return Ok(false);
            }
            let eraser = device == PointerDevice::Eraser;
            let Some(sculpt) = &mut self.sculpt else {
                return Ok(false);
            };
            if !sculpt.ready() {
                self.put_off = sculpt.not_yet(ctx, at);
                return Ok(self.put_off);
            }
            let press = pressed(device, point);
            if !sculpt.begin(ctx.session, ctx.view, at, press, point.time, eraser)? {
                // A stroke that misses is no marquee: that would drop the
                // mesh out of the hand.
                self.drag = Some(Drag::Orbit(at));
                return Ok(true);
            }
            self.typing = None;
            self.lifted = None;
            self.drag = Some(Drag::Stroke);
            self.hand = Some((at, device, point.pressure));
            return Ok(true);
        }
        self.thrown = 0.0;
        self.firm = self
            .firm
            .filter(|_| hand.firm && point.pressure >= feel::FIRM);
        self.hand = Some((at, device, point.pressure));
        if self.over_field(at) {
            return Ok(true);
        }
        self.typing = None;
        let (part, rect) = self.part_at(at).unwrap_or((Part::Deck, self.panel));
        self.drag = Some(match part {
            Part::Title => Drag::Carry {
                from: at,
                corner: self.panel.min,
            },
            Part::Strip(strip) | Part::Dot(strip) => Drag::Undecided {
                strip,
                from: at,
                along: self.along(at.x),
            },
            _ => {
                let taken = self.pad.as_mut().is_some_and(|pad| {
                    pad.begin(ctx.scene, self.sculpt.as_ref(), part, rect, &hand)
                });
                if taken {
                    Drag::Pad(rect)
                } else {
                    Drag::Scroll {
                        from: at.y,
                        at: self.scroll.at,
                    }
                }
            }
        });
        Ok(true)
    }

    fn moved(
        &mut self,
        ctx: &mut ToolContext<'_>,
        device: PointerDevice,
        point: &StrokePoint,
    ) -> Result<bool> {
        let hand = self.hand(ctx.session, ctx.view, point, device);
        let at = hand.at;
        if self.drag.is_some() {
            self.hand = Some((at, device, point.pressure));
        }
        if let Some(Drag::Undecided { strip, from, along }) = self.drag {
            let by = at - from;
            self.drag = Some(if by.y.abs() > by.x.abs() {
                Drag::Scroll {
                    from: from.y,
                    at: self.scroll.at,
                }
            } else {
                let from = Hand { at: from, ..hand };
                let taken = self
                    .strips
                    .get_mut(strip)
                    .is_some_and(|s| s.pad.begin_strip(ctx.scene, along, &from));
                if taken {
                    Drag::Strip(strip)
                } else {
                    // What a strip cannot move by itself opens to be moved.
                    if self.focused() != Some(strip) && strip < self.strips.len() {
                        self.open_strip(ctx, strip);
                    }
                    Drag::Scroll {
                        from: at.y,
                        at: self.scroll.to,
                    }
                }
            });
        }
        match self.drag {
            Some(Drag::Strip(n)) => {
                if let Some(strip) = self.strips.get_mut(n) {
                    strip.pad.drag(None, Rect::default(), &hand);
                }
                self.preview(ctx, Some(n))?;
                Ok(true)
            }
            Some(Drag::Pad(rect)) => {
                if let Some(pad) = &mut self.pad {
                    pad.drag(self.sculpt.as_mut(), rect, &hand);
                    if pad.wiring() {
                        let over = ctx.session.wire.take().and_then(|w| w.over);
                        ctx.session.wire = Some(Wire { at, over });
                        self.aim = self.wire_target(ctx, at);
                        return Ok(true);
                    }
                }
                self.preview(ctx, None)?;
                Ok(true)
            }
            Some(Drag::Scroll { from, at: start }) => {
                let most = (self.list_height() - self.view_height()).max(0.0);
                let raw = start + from - at.y;
                // It gives past either end, and comes back when let go.
                let eased = if raw < 0.0 {
                    raw * 0.35
                } else if raw > most {
                    most + (raw - most) * 0.35
                } else {
                    raw
                };
                self.thrown = self.thrown * 0.5 + (eased - self.scroll.at) * 0.5;
                self.scroll.put(eased);
                Ok(true)
            }
            Some(Drag::Orbit(last)) => {
                let by = at - last;
                ctx.session.turn = ctx.session.turn + by;
                self.drag = Some(Drag::Orbit(at));
                Ok(true)
            }
            Some(Drag::Carry { from, corner }) => {
                self.corner = Some(corner + (at - from));
                Ok(true)
            }
            Some(Drag::Stroke) => {
                if let Some(sculpt) = &mut self.sculpt {
                    sculpt.drag(ctx.view, at, pressed(device, point), point.time);
                }
                Ok(true)
            }
            _ => Ok(false),
        }
    }

    fn ended(
        &mut self,
        ctx: &mut ToolContext<'_>,
        device: PointerDevice,
        point: &StrokePoint,
    ) -> Result<bool> {
        // A pen that has lifted presses with nothing; it wrote with what it
        // had.
        let point = &StrokePoint {
            pressure: self.hand.map_or(point.pressure, |(_, _, p)| p),
            ..*point
        };
        let wiring = self.pad.as_ref().is_some_and(Pad::wiring);
        if !wiring && !self.moved(ctx, device, point)? {
            return Ok(false);
        }
        let drag = self.drag.take();
        self.hand = None;
        if wiring {
            self.end_wire(ctx, point.position);
            return Ok(true);
        }
        match drag {
            Some(Drag::Strip(n)) => {
                let Some(strip) = self.strips.get_mut(n) else {
                    return Ok(true);
                };
                let property = strip.pad.property.clone();
                match strip.pad.end() {
                    Some(edit) => self.author(ctx.session, &property, edit),
                    None => self.drop_preview(ctx)?,
                }
            }
            Some(Drag::Pad(_)) => {
                let Some(pad) = &mut self.pad else {
                    return Ok(true);
                };
                let property = pad.property.clone();
                match pad.end() {
                    Some(edit) => {
                        if let (Some(sculpt), Edit::Elements(elements, values)) =
                            (&mut self.sculpt, &edit)
                        {
                            sculpt.laid(elements, values)?;
                        }
                        self.author(ctx.session, &property, edit);
                    }
                    None => self.drop_preview(ctx)?,
                }
            }
            Some(Drag::Stroke) => {
                let Some(sculpt) = &mut self.sculpt else {
                    return Ok(true);
                };
                // A mouse is still over the mesh. A finger is gone, and a pen
                // is until it says it is near.
                self.lifted = match device {
                    PointerDevice::Mouse => None,
                    PointerDevice::Touch => Some(f64::NEG_INFINITY),
                    _ => Some(self.clock.unwrap_or(0.0) + 0.6),
                };
                if let Some(moved) = sculpt.end(ctx.session)? {
                    let points = moved.stroke.points.len();
                    let noun = if points == 1 { "point" } else { "points" };
                    ctx.session.commit(
                        Transaction {
                            label: format!("{} {points} {noun}", moved.brush.label()),
                            commands: vec![Command::Sculpt(moved.stroke.into())],
                        },
                        false,
                    );
                    self.read = None;
                }
            }
            Some(Drag::Scroll { .. }) => {
                let most = (self.list_height() - self.view_height()).max(0.0);
                let to = (self.scroll.at + self.thrown * 14.0).clamp(0.0, most);
                self.scroll.aim(to);
                self.thrown = 0.0;
            }
            _ => {}
        }
        Ok(true)
    }

    fn cancelled(&mut self, ctx: &mut ToolContext<'_>) -> Result<bool> {
        let Some(drag) = self.drag.take() else {
            return Ok(false);
        };
        self.hand = None;
        self.aim = None;
        ctx.session.wire = None;
        // The rig lets go first, or what is read back is what was held.
        self.drop_preview(ctx)?;
        match drag {
            Drag::Strip(n) => {
                if let Some(strip) = self.strips.get_mut(n) {
                    strip.pad.cancel();
                    strip.pad.read(ctx.scene);
                }
            }
            Drag::Pad(_) => {
                if let Some(pad) = &mut self.pad {
                    pad.cancel();
                    pad.read(ctx.scene);
                    pad.choose(pad.element);
                }
            }
            Drag::Stroke => {
                if let Some(sculpt) = &mut self.sculpt {
                    sculpt.cancel(ctx.session);
                }
            }
            _ => {}
        }
        Ok(true)
    }

    fn tapped(&mut self, ctx: &mut ToolContext<'_>, at: Vec2) -> Result<bool> {
        if self.over_field(at) {
            let hit = self.field_layout().and_then(|l| TextField::hit(&l, at));
            if let (Some(typing), Some(FieldHit::Suggestion(n))) = (&mut self.typing, hit) {
                typing.field.pick(n);
                self.submit(ctx);
            }
            return Ok(true);
        }
        self.typing = None;
        if !self.panel.contains(at) {
            // A tap on the mesh chooses its nearest point.
            let on_panel = ctx.session.panels.iter().any(|p| p.contains(at));
            let near = self
                .sculpt
                .as_ref()
                .filter(|_| !on_panel)
                .and_then(|s| s.nearest(ctx.view, at));
            if let (Some(n), Some(pad)) = (near, &mut self.pad) {
                pad.choose(n as usize);
                return Ok(true);
            }
            return Ok(false);
        }
        let Some((part, rect)) = self.part_at(at) else {
            return Ok(true);
        };
        match part {
            Part::More => {
                self.more = !self.more;
                self.read = None;
            }
            Part::Strip(n) => {
                let lever = self
                    .strips
                    .get(n)
                    .is_some_and(|s| s.pad.body == Body::Lever);
                if self.focused() == Some(n) {
                    self.close_pad(ctx.session);
                } else if lever && self.along(at.x) > 0.6 {
                    // A tap on a flag's lever throws it where it is.
                    let strip = &mut self.strips[n];
                    let property = strip.pad.property.clone();
                    if let Some(edit) = strip.pad.tap(Part::Lever, rect, at) {
                        self.author(ctx.session, &property, edit);
                    }
                } else {
                    self.open_strip(ctx, n);
                }
            }
            Part::Dot(n) => {
                if let Some(strip) = self.strips.get(n) {
                    if !strip.pad.property.relationship {
                        switch_keys(ctx.session, &strip.pad.property);
                    }
                }
            }
            Part::Key => {
                if let Some(pad) = &self.pad {
                    switch_keys(ctx.session, &pad.property);
                }
            }
            Part::Reset => {
                if let Some(pad) = &self.pad {
                    let property = pad.property.clone();
                    ctx.session.commit(
                        Transaction {
                            label: format!("Reset {}", pad::leaf(&property.name)),
                            commands: vec![Command::Clear {
                                attribute: property.path,
                            }],
                        },
                        true,
                    );
                    self.read = None;
                }
            }
            Part::Brush(n) => {
                if let (Some(sculpt), Some(brush)) = (&mut self.sculpt, Brush::ALL.get(n)) {
                    sculpt.brush = *brush;
                }
            }
            Part::Type | Part::Lane(_) | Part::Words | Part::Run(_) => self.write(None),
            Part::Add => {
                let end = self.pad.as_ref().map_or(0, |p| p.texts.len());
                self.write(Some(end));
            }
            Part::Row(n) => {
                let link = self.pad.as_ref().and_then(|p| p.links.get(n)).cloned();
                match link {
                    // To what it names.
                    Some(link) => {
                        let prim = ctx
                            .scene
                            .path_text(link.path)
                            .ok()
                            .and_then(|p| p.split('.').next().map(str::to_string))
                            .and_then(|p| ctx.scene.path_id(&p).ok());
                        if let Some(prim) = prim {
                            ctx.session.selection.apply(SelectMode::Replace, &[prim]);
                        }
                    }
                    None => self.write(Some(n)),
                }
            }
            _ => {
                if let Some(pad) = &mut self.pad {
                    let property = pad.property.clone();
                    if let Some(edit) = pad.tap(part, rect, at) {
                        self.author(ctx.session, &property, edit);
                    }
                }
            }
        }
        Ok(true)
    }

    // ---- The keyboard -----------------------------------------------------

    /// Opens the keyboard on the open pad's value, or on an entry of its
    /// list.
    fn write(&mut self, entry: Option<usize>) {
        let Some(pad) = &self.pad else {
            return;
        };
        if !pad.links.is_empty() || pad.property.relationship {
            return;
        }
        let (target, text) = match entry {
            Some(n) => (
                Target::Entry(n),
                pad.texts.get(n).cloned().unwrap_or_default(),
            ),
            None if pad.ty.text() => (Target::Text, pad.texts.first().cloned().unwrap_or_default()),
            None => (
                Target::Numbers,
                pad.numbers
                    .iter()
                    .map(|v| feel::show(*v))
                    .collect::<Vec<_>>()
                    .join(" "),
            ),
        };
        let mut field = TextField::new(pad::leaf(&pad.property.name), &text);
        field.set_completions(pad.choices.clone());
        self.typing = Some(Typing {
            field,
            target,
            note: None,
        });
    }

    fn field_layout(&self) -> Option<ovrig_overlay::TextFieldLayout> {
        let typing = self.typing.as_ref()?;
        // Over the top of the panel, clear of an on-screen keyboard.
        let at = Vec2::new(self.panel.min.x + 8.0, self.panel.min.y + HEAD);
        Some(typing.field.layout(at, self.panel.width() - 16.0))
    }

    fn over_field(&self, at: Vec2) -> bool {
        self.field_layout().is_some_and(|l| l.panel.contains(at))
    }

    fn submit(&mut self, ctx: &mut ToolContext<'_>) {
        let (Some(typing), Some(pad)) = (&mut self.typing, &mut self.pad) else {
            return;
        };
        let text = typing.field.text().to_string();
        let edit = match typing.target {
            Target::Numbers => match outliner::parse_numbers(&text, pad.ty.stride as u32) {
                Ok(mut numbers) => {
                    pad.info.hold(&mut numbers);
                    pad.numbers = numbers;
                    pad.numbers_edit()
                }
                Err(why) => {
                    typing.note = Some(why);
                    return;
                }
            },
            Target::Text => Edit::Texts(vec![text]),
            Target::Entry(n) => {
                let mut texts = pad.texts.clone();
                if n < texts.len() {
                    texts[n] = text;
                } else if !text.is_empty() {
                    texts.push(text);
                }
                Edit::Texts(texts)
            }
        };
        let property = pad.property.clone();
        self.typing = None;
        self.author(ctx.session, &property, edit);
    }

    // ---- Drawing ----------------------------------------------------------

    /// Moves what moves by itself on to now.
    fn step(&mut self, clock: f64) {
        let dt = self.clock.map_or(0.0, |before| (clock - before) as f32);
        self.clock = Some(clock);
        self.shown.aim(if self.open { 1.0 } else { 0.0 });
        self.shown.step(dt);
        self.grown.step(dt);
        let away = match &self.drag {
            Some(Drag::Stroke) => true,
            Some(Drag::Strip(n)) => self
                .strips
                .get(*n)
                .is_some_and(|s| s.pad.property.name.starts_with("xformOp:")),
            Some(Drag::Pad(_)) => self
                .pad
                .as_ref()
                .is_some_and(|p| p.property.name.starts_with("xformOp:") || p.wiring()),
            _ => false,
        };
        self.aside.aim(if away { 1.0 } else { 0.0 });
        self.aside.step(dt);
        if !matches!(self.drag, Some(Drag::Scroll { .. })) {
            let most = (self.list_height() - self.view_height()).max(0.0);
            if self.scroll.to > most || self.scroll.to < 0.0 {
                self.scroll.aim(self.scroll.to.clamp(0.0, most));
            }
            self.scroll.step(dt);
        }
        for strip in &mut self.strips {
            strip.pad.step(dt);
        }
        if let Some(pad) = &mut self.pad {
            pad.step(dt);
        }
        if self.note.as_ref().is_some_and(|(_, until)| clock > *until) {
            self.note = None;
        }
    }

    fn draw_panel(&mut self, ctx: &mut ToolContext<'_>, list: &mut ovrig_types::draw::DrawList) {
        self.parts.clear();
        let panel = self.panel;
        let come = self.shown.at.clamp(0.0, 1.0);
        let quiet = 1.0 - 0.72 * self.aside.at.clamp(0.0, 1.0);
        let mut ink = Ink {
            list,
            alpha: come,
            layer: LAYER,
        };
        // It comes in from the side a little.
        let slide = (1.0 - come) * 26.0;
        let place = Rect::from_xywh(
            panel.min.x + slide,
            panel.min.y,
            panel.width(),
            panel.height(),
        );
        ink.over(0, quiet).rect(place, 16.0, ink::FILL, theme::LINE);
        self.parts.push((Part::Deck, panel));

        // The strips, thinning out where they run under the head and off
        // the end.
        let view = Rect::from_xywh(
            place.min.x,
            place.min.y + HEAD,
            place.width(),
            self.view_height(),
        );
        let seen = |top: f32, tall: f32| -> f32 {
            let over = (top + tall).min(view.max.y) - top.max(view.min.y);
            (over / tall).clamp(0.0, 1.0).powf(1.6)
        };
        let left = place.min.x + SIDE;
        let wide = place.width() - 2.0 * SIDE;
        let focus = self.focused();
        let hand = match self.drag {
            Some(Drag::Strip(n)) => Some(n),
            _ => None,
        };
        for n in 0..self.strips.len() {
            let top = view.min.y + self.strip_top(n) - self.scroll.at;
            let light = seen(top, STRIP);
            let held = hand == Some(n);
            let stand = if held || focus == Some(n) { 1.0 } else { quiet };
            if light > 0.02 {
                let rect = Rect::from_xywh(left, top, wide, STRIP);
                self.draw_strip(
                    &mut ink.over(1, light * stand),
                    ctx.session,
                    n,
                    rect,
                    focus == Some(n),
                    held,
                );
                if light > 0.4 {
                    self.parts.push((Part::Strip(n), rect));
                    self.parts.push((
                        Part::Dot(n),
                        Rect::from_xywh(rect.max.x - DOT, rect.min.y, DOT, STRIP),
                    ));
                }
            }
            if focus != Some(n) {
                continue;
            }
            let Some(pad) = &self.pad else { continue };
            let tall = pad.height(self.sculpt.is_some());
            let open = self.grown.at.clamp(0.0, 1.0);
            let body = Rect::from_xywh(left, top + STRIP + 4.0, wide, tall);
            // It unrolls: faint until there is room for it.
            let light = seen(body.min.y, body.height()).max(if body.height() > view.height() {
                1.0
            } else {
                0.0
            }) * ((open - 0.62) / 0.38).clamp(0.0, 1.0);
            if light > 0.02 {
                let frame = self
                    .prim
                    .and_then(|p| ctx.scene.prim_world(p, &[]))
                    .map_or(IDENTITY, |m| math::rotation_only(&m));
                let around = Scenery {
                    camera: &ctx.view.camera.world_from_camera,
                    sculpt: self.sculpt.as_ref(),
                    keys: keys(ctx.session, &pad.property),
                    view,
                    frame: if pad.property.name.starts_with("xformOp:") {
                        IDENTITY
                    } else {
                        frame
                    },
                };
                let mut parts = Vec::new();
                pad.draw(&mut ink.over(2, light), body, &around, &mut parts);
                self.parts.extend(
                    parts
                        .into_iter()
                        .filter(|(_, r)| view.contains(middle(*r)) && open > 0.6),
                );
            }
        }
        if self.left_out > 0 {
            let top = view.min.y + self.strip_top(self.strips.len()) - self.scroll.at;
            let light = seen(top, STRIP);
            let rect = Rect::from_xywh(left, top, wide, STRIP - 6.0);
            let word = if self.more {
                "Only what is authored".to_string()
            } else {
                format!("{} more", self.left_out)
            };
            ink.over(1, light * quiet)
                .text_in(rect, 13.0, ink::DIM, &word);
            if light > 0.4 {
                self.parts.push((Part::More, rect));
            }
        }
        if self.strips.is_empty() {
            let word = if self.prim.is_some() {
                "It has no properties"
            } else {
                "Select something to see its properties"
            };
            ink.over(1, 1.0).text_in(view, 14.0, ink::DIM, word);
        }

        // The head, over whatever has scrolled under it.
        let head = Rect::from_xywh(place.min.x, place.min.y, place.width(), HEAD);
        let mut over = ink.over(9, quiet);
        self.parts.push((Part::Title, head));
        let grip = Rect::from_xywh(middle(head).x - 18.0, head.min.y + 6.0, 36.0, 4.0);
        over.rect(grip, 2.0, Rgba::new(1.0, 1.0, 1.0, 0.22), ink::NONE);
        let name = if self.title.0.is_empty() {
            "Properties"
        } else {
            self.title.0.as_str()
        };
        let name = font::fit(name, wide - 130.0, 17.0);
        over.text(
            Vec2::new(left + 4.0, head.min.y + 17.0),
            17.0,
            ink::TEXT,
            &name,
        );
        let after = left + 12.0 + font::width(&name, 17.0);
        let kind = font::fit(&self.title.1, (head.max.x - 54.0 - after).max(0.0), 12.5);
        over.text(Vec2::new(after, head.min.y + 21.0), 12.5, ink::DIM, &kind);
        // How far down the list it is.
        let most = self.list_height();
        if most > view.height() + 1.0 {
            let tall = (view.height() * view.height() / most).max(26.0);
            let t = (self.scroll.at / (most - view.height())).clamp(0.0, 1.0);
            ink.over(3, quiet).rect(
                Rect::from_xywh(
                    place.max.x - 6.0,
                    view.min.y + t * (view.height() - tall),
                    3.0,
                    tall,
                ),
                1.5,
                Rgba::new(1.0, 1.0, 1.0, 0.25),
                ink::NONE,
            );
        }
        self.draw_note(&mut ink, place);
        self.draw_field(&mut ink);
    }

    fn draw_strip(
        &self,
        ink: &mut Ink<'_>,
        session: &Session,
        n: usize,
        rect: Rect,
        open: bool,
        held: bool,
    ) {
        let strip = &self.strips[n];
        // The open one shows what the pad has in hand.
        let pad = match &self.pad {
            Some(pad) if open && (!pad.ty.array || pad.single()) => pad,
            _ => &strip.pad,
        };
        let property = &pad.property;
        let fill = if open {
            Rgba::new(1.0, 1.0, 1.0, 0.1)
        } else {
            ink::STRIP
        };
        ink.rect(
            rect,
            12.0,
            fill,
            if held {
                faded(ink::ACTIVE, 0.9)
            } else {
                ink::NONE
            },
        );
        let value = self.value_rect(rect.min.y);
        let ruled = held && pad.body == Body::Tape;
        if ruled {
            // The whole strip is the ruler while it is in hand.
            ink.ruler(
                inset(rect, 1.5),
                pad.ruled(0),
                f64::from(pad.scale.at).exp(),
                (pad.info.low, pad.info.high),
                ink::TEXT,
            );
        } else {
            let (name, spaces) = pad.names();
            // As much of the name as the value leaves.
            let used = pad.glance_width(value.width());
            let room = value.max.x - used - rect.min.x - 24.0;
            let bright = if property.authored || property.links > 0 {
                ink::TEXT
            } else {
                mixed(ink::DIM, ink::TEXT, 0.4)
            };
            let mut over = ink.over(1, 1.0);
            let y = if spaces.is_empty() { 14.5 } else { 20.0 };
            over.text(
                Vec2::new(rect.min.x + 13.0, rect.min.y + y),
                14.5,
                bright,
                &font::fit(name, room, 14.5),
            );
            if !spaces.is_empty() {
                over.text(
                    Vec2::new(rect.min.x + 13.0, rect.min.y + 6.5),
                    10.5,
                    ink::DIM,
                    &font::fit(spaces, room, 10.5),
                );
            }
            pad.draw_glance(
                &mut over,
                Rect::from_xywh(value.min.x, value.min.y, value.width() - 2.0, STRIP),
            );
        }
        if !property.relationship {
            // A diamond for keys, a dot for the default.
            let c = Vec2::new(rect.max.x - DOT * 0.5 + 2.0, middle(rect).y);
            let mut over = ink.over(2, 1.0);
            if keys(session, property) {
                let r = 6.5;
                over.shape(
                    &[
                        Vec2::new(c.x, c.y - r),
                        Vec2::new(c.x + r, c.y),
                        Vec2::new(c.x, c.y + r),
                        Vec2::new(c.x - r, c.y),
                    ],
                    ink::KEYED,
                );
            } else {
                let solid = matches!(property.source, ValueSource::Default);
                over.disc(c, 4.0, if solid { ink::DIM } else { ink::FAINT });
            }
        }
    }

    /// The value by the hand, clear of the finger that covers it.
    fn draw_say(&self, list: &mut ovrig_types::draw::DrawList, pane: Rect) {
        let Some((at, device, _)) = self.hand else {
            return;
        };
        let pad = match self.drag {
            Some(Drag::Strip(n)) => self.strips.get(n).map(|s| &s.pad),
            Some(Drag::Pad(_)) => self.pad.as_ref(),
            _ => None,
        };
        let Some((value, gear, colour)) = pad.and_then(Pad::say) else {
            return;
        };
        let wide = font::width(&value, 22.0)
            .max(gear.as_ref().map_or(0.0, |g| font::width(g, 12.0)))
            + 34.0;
        let tall = if gear.is_some() { 54.0 } else { 40.0 };
        let up = if device == PointerDevice::Touch {
            92.0
        } else {
            58.0
        };
        let x = (at.x - wide * 0.5)
            .min(pane.max.x - wide - 6.0)
            .max(pane.min.x + 6.0);
        let y = (at.y - up - tall * 0.5).max(pane.min.y + 6.0);
        let rect = Rect::from_xywh(x, y, wide, tall);
        let mut ink = Ink {
            list,
            alpha: 1.0,
            layer: LAYER + 14,
        };
        ink.rect(
            Rect::from_xywh(x, y + 4.0, wide, tall),
            16.0,
            Rgba::new(0.0, 0.0, 0.0, 0.3),
            ink::NONE,
        );
        let mut over = ink.over(1, 1.0);
        over.rect(
            rect,
            16.0,
            Rgba::new(0.14, 0.15, 0.175, 0.98),
            faded(colour, 0.8),
        );
        let mut top = over.over(1, 1.0);
        let first = Rect::from_xywh(x, y, wide, 40.0);
        top.text_in(first, 22.0, ink::TEXT, &value);
        if let Some(gear) = gear {
            top.text_in(
                Rect::from_xywh(x, y + 32.0, wide, 16.0),
                12.0,
                ink::ACTIVE,
                &gear,
            );
        }
    }

    /// The wire on its way, and what it would name.
    fn draw_wire(&self, list: &mut ovrig_types::draw::DrawList) {
        let Some(at) = self
            .hand
            .map(|h| h.0)
            .filter(|_| self.pad.as_ref().is_some_and(Pad::wiring))
        else {
            return;
        };
        let from = match self.drag {
            Some(Drag::Pad(rect)) => Vec2::new(rect.max.x - 15.0, middle(rect).y),
            _ => return,
        };
        let sag = (at.distance(from) * 0.35).min(160.0);
        // It hangs, as a cord does.
        let curve: Vec<Vec2> = (0..=28)
            .map(|n| {
                let t = n as f32 / 28.0;
                let u = 1.0 - t;
                let (b, c) = (
                    Vec2::new(from.x, from.y + sag),
                    Vec2::new(at.x, at.y + sag * 0.6),
                );
                let mix = |a: f32, b: f32, c: f32, d: f32| {
                    u * u * u * a + 3.0 * u * u * t * b + 3.0 * u * t * t * c + t * t * t * d
                };
                Vec2::new(mix(from.x, b.x, c.x, at.x), mix(from.y, b.y, c.y, at.y))
            })
            .collect();
        let mut ink = Ink {
            list,
            alpha: 1.0,
            layer: LAYER + 12,
        };
        let lit = self.aim.is_some();
        let colour = if lit { ink::ACTIVE } else { ink::DRIVEN };
        ink.line(&curve, 7.0, Rgba::new(0.0, 0.0, 0.0, 0.35));
        ink.over(1, 1.0).line(&curve, 3.5, colour);
        ink.over(2, 1.0)
            .disc(at, if lit { 11.0 } else { 7.0 }, colour);
        if let Some((_, name)) = &self.aim {
            let wide = font::width(name, 16.0) + 28.0;
            let rect = Rect::from_xywh(at.x - wide * 0.5, at.y - 84.0, wide, 34.0);
            ink.over(2, 1.0)
                .rect(rect, 17.0, Rgba::new(0.14, 0.15, 0.175, 0.98), ink::ACTIVE);
            ink.over(3, 1.0).text_in(rect, 16.0, ink::TEXT, name);
        }
    }

    fn draw_note(&self, ink: &mut Ink<'_>, place: Rect) {
        let Some((text, _)) = &self.note else {
            return;
        };
        let text = font::fit(text, place.width() - 40.0, 13.0);
        let wide = font::width(&text, 13.0) + 28.0;
        let rect = Rect::from_xywh(middle(place).x - wide * 0.5, place.max.y - 44.0, wide, 32.0);
        ink.over(12, 1.0).rect(
            rect,
            16.0,
            Rgba::new(0.2, 0.17, 0.12, 0.98),
            faded(ink::ACTIVE, 0.7),
        );
        ink.over(13, 1.0).text_in(rect, 13.0, ink::TEXT, &text);
    }

    fn draw_field(&self, ink: &mut Ink<'_>) {
        let (Some(typing), Some(layout)) = (&self.typing, self.field_layout()) else {
            return;
        };
        ink.over(12, 1.0)
            .rect(inset(layout.panel, -2.0), 10.0, ink::FILL, ink::ACTIVE);
        typing.field.draw(ink.list, &layout, LAYER + 13);
        if let Some(note) = &typing.note {
            ink.over(15, 1.0).text_to(
                Vec2::new(layout.panel.max.x - 12.0, layout.panel.min.y + 6.0),
                12.0,
                ink::GOING,
                note,
            );
        }
    }

    /// Keeps the mesh in hand in line with the stage, and moves its points by
    /// what a stroke has gone over since the last frame.
    fn sculpts(&mut self, ctx: &mut ToolContext<'_>, now: f64) {
        let time = match self.pad.as_ref().map(|p| &p.property) {
            Some(property) if keys(ctx.session, property) => ctx.session.time(),
            _ => f64::NAN,
        };
        let Some(sculpt) = &mut self.sculpt else {
            // One put away with its last stroke still on the way there.
            if !ctx.session.unsettled() {
                if let Some(mesh) = self.left.take() {
                    ctx.session.live.points.take_if(|live| live.mesh == mesh);
                }
            }
            return;
        };
        sculpt.take_in_hand(ctx.scene, ctx.session, time);
        sculpt.hold(ctx.view, now);
        if let Err(error) = sculpt.lay_down(ctx.session) {
            sculpt.cancel(ctx.session);
            self.drag = None;
            self.say(error.message);
        }
    }

    /// The brush on the mesh: its ring, the points it has or would take,
    /// and the chosen point.
    fn draw_brush(&mut self, ctx: &mut ToolContext<'_>, list: &mut ovrig_types::draw::DrawList) {
        let chosen = self.pad.as_ref().map(|p| p.element as u32);
        let gone = self.lifted.is_some_and(|at| at < self.clock.unwrap_or(0.0));
        let Some(sculpt) = &mut self.sculpt else {
            return;
        };
        if gone {
            self.lifted = None;
            sculpt.over = None;
        }
        let mut ink = Ink {
            list,
            alpha: 1.0,
            layer: layers::HANDLES,
        };
        if !sculpt.ready() {
            return;
        }
        for (at, weight) in sculpt.dots(ctx.view, 700) {
            let colour = mixed(Rgba::new(0.4, 0.66, 1.0, 0.75), ink::ACTIVE, weight);
            ink.disc(at, 1.3 + 1.9 * weight, faded(colour, 0.35 + 0.65 * weight));
        }
        if let Some((outer, firm)) = sculpt.rings(ctx.view) {
            let lit = if sculpt.stroking() { 1.0 } else { 0.7 };
            ink.over(1, 1.0)
                .line(&outer, 3.5, Rgba::new(0.0, 0.0, 0.0, 0.3));
            ink.over(2, lit).line(&outer, 1.8, ink::ACTIVE);
            ink.over(2, lit * 0.6).line(&firm, 1.2, ink::TEXT);
        }
        if let Some(at) = chosen.and_then(|n| sculpt.on_screen(ctx.view, n)) {
            ink.over(3, 1.0)
                .disc(at, 6.0, Rgba::new(0.0, 0.0, 0.0, 0.5));
            ink.over(4, 1.0).disc(at, 4.2, ink::TEXT);
            ink.over(5, 1.0).disc(at, 2.4, ink::ACTIVE);
        }
    }
}

impl Tool for Munge {
    fn info(&self) -> &ToolInfo {
        &INFO
    }

    fn menu_rows(&self, session: &Session) -> Vec<MenuRow> {
        if session.selection.is_empty() {
            return Vec::new();
        }
        let detail = if self.open { "open" } else { "" };
        vec![MenuRow::new("munge.open", "Properties").detail(detail)]
    }

    fn on_command(&mut self, ctx: &mut ToolContext<'_>, command: &str) -> Result<bool> {
        match command {
            "munge.open" => {
                self.open = true;
                self.read = None;
            }
            "munge.close" => self.put_away(ctx.session),
            "munge.toggle" if self.open => self.put_away(ctx.session),
            "munge.toggle" => {
                self.open = true;
                self.read = None;
            }
            // What the gizmo's Escape does to a drag of its own.
            "gizmo.cancel" if self.drag.is_some() => {
                self.cancelled(ctx)?;
            }
            _ => return Ok(false),
        }
        Ok(true)
    }

    fn goes_on(&mut self, ctx: &mut ToolContext<'_>, gesture: &Gesture) -> bool {
        // A stroke on the mesh in hand; the panel's own drags read the stage.
        let Gesture::DragBegin { point, .. } = gesture else {
            return false;
        };
        let at = point.position;
        self.show(ctx.session)
            && self.drag.is_none()
            && !self.panel.contains(at)
            && !ctx.session.panels.iter().any(|p| p.contains(at))
            && self.sculpt.as_ref().is_some_and(|s| s.under(ctx.view, at))
    }

    fn not_yet(&mut self, ctx: &mut ToolContext<'_>, gesture: &Gesture) -> bool {
        let at = match gesture {
            Gesture::Tap { position, .. } => *position,
            Gesture::DragBegin { point, .. } => point.position,
            _ => return false,
        };
        self.show(ctx.session)
            && self.drag.is_none()
            && !self.over_field(at)
            && !self.panel.contains(at)
            && !ctx.session.panels.iter().any(|p| p.contains(at))
            && self.sculpt.as_mut().is_some_and(|s| s.not_yet(ctx, at))
    }

    fn put_off(&mut self) -> bool {
        std::mem::take(&mut self.put_off)
    }

    fn brushes(&self) -> Option<crate::Brushed> {
        (self.sculpt.as_ref())
            .filter(|s| s.in_hand())
            .map(|_| crate::Brushed::Points)
    }

    fn strokes(&self) -> Option<PointerDevice> {
        matches!(self.drag, Some(Drag::Stroke)).then_some(self.hand?.1)
    }

    fn on_gesture(&mut self, ctx: &mut ToolContext<'_>, gesture: &Gesture) -> Result<bool> {
        if !self.show(ctx.session) {
            return Ok(false);
        }
        match gesture {
            Gesture::Hover { position, .. } => {
                self.lifted = None;
                if let Some(sculpt) = &mut self.sculpt {
                    let covered = ctx.session.panels.iter().any(|p| p.contains(*position));
                    if covered {
                        sculpt.over = None;
                    } else {
                        sculpt.hover(ctx.view, *position);
                    }
                }
                Ok(false)
            }
            Gesture::Tap { position, .. } => self.tapped(ctx, *position),
            Gesture::DragBegin { device, point, .. } => self.begin(ctx, *device, point),
            Gesture::Drag { device, .. } | Gesture::DragEnd { device, .. }
                if self.strokes().is_some_and(|with| with != *device) =>
            {
                Ok(true) // another hand's
            }
            Gesture::Drag { device, point } => self.moved(ctx, *device, point),
            Gesture::DragEnd { device, point } => self.ended(ctx, *device, point),
            Gesture::Cancel => self.cancelled(ctx),
            Gesture::Scroll { position, lines } => {
                if !self.panel.contains(*position) {
                    return Ok(false);
                }
                match (self.part_at(*position), &mut self.pad) {
                    (Some((Part::Wave, rect)), Some(pad)) => {
                        pad.pinch(rect, *position, 1.2f32.powf(*lines), Vec2::default());
                    }
                    _ => {
                        let most = (self.list_height() - self.view_height()).max(0.0);
                        self.scroll
                            .aim((self.scroll.to - lines * WHEEL).clamp(0.0, most));
                    }
                }
                Ok(true)
            }
            Gesture::Navigate {
                center, pan, scale, ..
            } => {
                let Some((Part::Wave, rect)) = self.part_at(*center) else {
                    // Two fingers anywhere else on it do nothing to the
                    // camera behind.
                    return Ok(self.panel.contains(*center));
                };
                if let Some(pad) = &mut self.pad {
                    pad.pinch(rect, *center, *scale, *pan);
                }
                Ok(true)
            }
            _ => Ok(false),
        }
    }

    fn draw(&mut self, ctx: &mut ToolContext<'_>, viewport: &mut Viewport) -> Result<()> {
        // What was held ahead of the stage is in it by now.
        if !self.held() && !ctx.session.unsettled() {
            self.ahead.release(ctx.session);
        }
        self.refresh(ctx);
        self.sculpts(ctx, viewport.clock);
        self.step(viewport.clock);
        if !self.show(ctx.session) {
            if self.shown.at < 0.02 || !INFO.workspaces.contains(&ctx.session.workspace) {
                self.parts.clear();
                return Ok(());
            }
        } else {
            self.place(ctx.session, viewport.rect);
            viewport.claims.push(self.panel);
            let mut x = Closer::new(self.panel, HEAD, "munge.close", layers::MENU - 1);
            x.alpha = 1.0 - 0.72 * self.aside.at.clamp(0.0, 1.0);
            viewport.closers.push(x);
        }
        let mut list = std::mem::take(&mut viewport.editor_overlay);
        self.draw_brush(ctx, &mut list);
        if let Some(rect) = self.sculpt.as_ref().and_then(|s| s.screen_box(ctx.view)) {
            // Taps on the mesh are offered here before they pick a prim.
            viewport.tap_claims.push(rect);
        }
        // The panel is over every other, all of its own layers together.
        let mut front = std::mem::take(&mut self.front);
        front.clear();
        self.draw_panel(ctx, &mut front);
        self.draw_wire(&mut front);
        self.draw_say(&mut front, viewport.rect);
        front.flatten(layers::MENU - 1);
        list.append(&front, Vec2::default());
        self.front = front;
        viewport.editor_overlay = list;
        Ok(())
    }

    fn text_fields(&self, _window: Option<Panel>) -> Vec<(&TextField, bool)> {
        let typing = self.typing.iter().filter(|_| self.open);
        typing.map(|typing| (&typing.field, true)).collect()
    }

    fn wants_text(&self) -> bool {
        self.open && self.typing.is_some()
    }

    fn on_text(&mut self, ctx: &mut ToolContext<'_>, input: &TextInput) -> Result<bool> {
        let Some(typing) = &mut self.typing else {
            return Ok(false);
        };
        match typing.field.apply(input) {
            TextOutcome::Editing => typing.note = None,
            TextOutcome::Submitted(_) => self.submit(ctx),
            TextOutcome::Cancelled => self.typing = None,
        }
        Ok(true)
    }

    fn front(&self) -> bool {
        self.open
    }

    /// `strip:NAME` is a property's value and `name:NAME` its name;
    /// everything on the open pad has the name [`Part::named`] reads.
    fn target(&mut self, _pane: Rect, what: &str) -> Option<Vec2> {
        if !self.open {
            return None;
        }
        let strip = what
            .strip_prefix("strip:")
            .map(|name| (name, true))
            .or_else(|| what.strip_prefix("name:").map(|name| (name, false)));
        if let Some((name, value)) = strip {
            let at = self
                .strips
                .iter()
                .position(|s| s.pad.property.name == name)?;
            let top = self.strip_top(at);
            let view = self.view_height();
            if top < self.scroll.at || top + STRIP > self.scroll.at + view {
                let most = (self.list_height() - view).max(0.0);
                self.scroll.put((top - view * 0.3).clamp(0.0, most));
            }
            let y = self.panel.min.y + HEAD + top - self.scroll.at;
            let rect = self.value_rect(y);
            return Some(if value {
                middle(rect)
            } else {
                Vec2::new(self.panel.min.x + SIDE + 40.0, y + STRIP * 0.5)
            });
        }
        let part = Part::named(what)?;
        self.parts
            .iter()
            .rev()
            .find(|(p, _)| *p == part)
            .map(|(_, rect)| match part {
                // Off the ball, on the ring.
                Part::Rim => Vec2::new(rect.max.x - 9.0, middle(*rect).y),
                _ => middle(*rect),
            })
    }

    fn describe(&self) -> Option<String> {
        if !self.open {
            return Some("closed".into());
        }
        let mut words = vec![
            "open".to_string(),
            format!("prim={}", self.title.0),
            format!("strips={}", self.strips.len()),
        ];
        if let Some(pad) = &self.pad {
            words.push(format!("focus={}", pad.property.name));
            if pad.ty.numeric() {
                let all: Vec<String> = pad.numbers.iter().map(|v| feel::show(*v)).collect();
                words.push(format!("value={}", all.join(",")));
            }
            if pad.ty.text() {
                words.push(format!("text={}", pad.texts.join(",").replace(' ', "_")));
            }
            if !pad.links.is_empty() {
                let names: Vec<&str> = pad.links.iter().map(|l| l.name.as_str()).collect();
                words.push(format!("links={}", names.join(",")));
            }
            if pad.wave.is_some() {
                words.push(format!("element={}", pad.element));
                words.push(format!("length={}", pad.info.length));
            }
        }
        if let Some(sculpt) = &self.sculpt {
            words.push(format!("brush={}", sculpt.brush.label().to_lowercase()));
            words.push(format!("points={}", sculpt.len()));
        }
        if self.typing.is_some() {
            words.push("typing".into());
        }
        Some(words.join(" "))
    }
}

#[cfg(test)]
mod tests;
