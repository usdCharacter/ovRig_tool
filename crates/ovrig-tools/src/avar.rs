//! Avar HUD.
//!
//! In the Animate workspace the lead control's rig channels are drawn as a
//! column of rows beside it in the viewport: translate, rotate and scale,
//! then the rig's own dials, then config. Each row shows the value at the
//! current time, previews included, its unit and where it sits in its
//! range. A drag along a row scrubs the value, previewed while the pen is
//! down and keyed at the current time on release as one undo step; Ctrl
//! scrubs ten times finer and Ctrl+Shift ten times faster, as the usdview
//! plugin's fields did. A tap on the value types one in: Enter, Tab (which
//! goes on to the next row) or a tap anywhere else sets it, and Escape
//! leaves it. A tap on a switch turns it on or off, and a double tap on a
//! channel's name puts that channel back to its rest value. Where there is
//! no room for every row the wheel scrolls them. Rows a mover drives, config channels and
//! values that are not numbers are drawn dimmed and do not take edits.
//!
//! With several controls selected the rows are the lead's, and an edit goes
//! to every selected control that has the channel, as one undo step. A tab
//! over the rows says how many there are.
//!
//! The HUD finds its place in what the graph editor, the other panels and
//! the buttons at the bottom right leave free: it goes to the side of them that is nearest and shows the
//! most rows. It keeps off the gizmo's handles too, down to a single row
//! that scrolls where there is room for no more. Where they leave nothing it
//! stays where it would have been.
//!
//! A drag that starts where nothing is edited, on a channel's name, a
//! dimmed row or the panel's edge, moves the HUD. It keeps that offset from
//! the control, for every control after, until the marking menu puts it
//! back.
//!
//! The marking menu's Avars ring puts the selected controls back to rest,
//! zeroes them and selects the ones on the other side ([`crate::pose`]),
//! hides or shows the HUD and puts a moved HUD back.
//!
//! Replaces: avarEditorModel, avarEditorUI, avarDock, avarWidgets.

use crate::{picker, pose, Tool, ToolContext, ToolInfo};
use ovrig_core::{Command, Session, Transaction};
use ovrig_input::{Gesture, TextInput};
use ovrig_overlay::{layers, theme, MenuItem, TextField, TextOutcome};
use ovrig_scene::Scene;
use ovrig_types::draw::DrawList;
use ovrig_types::math;
use ovrig_types::{
    font, Channel, ChannelType, Modifiers, PathId, Rect, Result, Rgba, Status, Vec2,
};
use ovrig_viewport::{ViewState, Viewport};

/// The tool's catalogue entry.
pub const INFO: ToolInfo = ToolInfo {
    id: "avar",
    name: "Avar editor",
    workspaces: &["animate"],
    surface: "Contextual HUD beside the selection",
    milestone: 3,
    replaces: "avarEditorModel, avarEditorUI, avarDock, avarWidgets",
};

const ROW: f32 = 22.0;
const WIDTH: f32 = 300.0;
const NAME_WIDTH: f32 = 102.0;
const VALUE_WIDTH: f32 = 70.0;
const UNIT_WIDTH: f32 = 34.0;
/// How far right of the control the HUD starts: clear of the gizmo at its
/// default size, view ring included.
const GAP: f32 = 140.0;
/// The room between the HUD and handles made to reach further.
const CLEAR: f32 = 24.0;
const MARGIN: f32 = 16.0;
/// What is left of the margin where there is no room for it.
const TIGHT: f32 = 4.0;
const PIN_WIDTH: f32 = 20.0;
const PIN_HEIGHT: f32 = 15.0;
/// The tab over the panel that says how many controls an edit goes to.
const COUNT_HEIGHT: f32 = 16.0;
/// Two taps on a channel's name within this are a double tap.
const DOUBLE_TAP_SECONDS: f32 = 0.4;
const FIELD_WIDTH: f32 = 260.0;
const FIELD_HEIGHT: f32 = 56.0;
/// Pixels a drag travels to cover a channel's whole range.
const SCRUB_PIXELS: f32 = 300.0;
/// Whole above the panels it can land on in a small window, which it also
/// takes a press before.
const LAYER: u32 = layers::HUD + 4;

/// What stands in the HUD's way: a panel at least this big, or a header on
/// its own, as the layers' with no layer under it, or a mark a tab of the
/// picker hangs off, which could not be pressed. The picker's buttons and
/// the other small claims are not worth moving for.
const IN_THE_WAY: Vec2 = Vec2::new(120.0, 40.0);
const HEADER_IN_THE_WAY: Vec2 = Vec2::new(200.0, 20.0);
/// The fewest rows worth moving the HUD for.
const LEAST_ROWS: f32 = 3.0;

const DIM: Rgba = Rgba::new(0.55, 0.56, 0.6, 1.0);
const KEYED: Rgba = Rgba::new(0.95, 0.62, 0.18, 1.0);
const DRIVEN: Rgba = Rgba::new(0.45, 0.7, 0.95, 1.0);
const WARN: Rgba = Rgba::new(0.95, 0.45, 0.35, 1.0);
const BAR: Rgba = Rgba::new(1.0, 1.0, 1.0, 0.12);

/// The tool.
pub fn tool() -> Box<dyn Tool> {
    Box::new(AvarHud::default())
}

/// Whether a channel takes edits from the HUD.
pub fn takes_edits(channel: &Channel) -> bool {
    channel.editable
        && !channel.driven
        && !channel.config
        && matches!(
            channel.value_type,
            ChannelType::Float | ChannelType::Int | ChannelType::Bool
        )
}

/// The rows that fit in the pane.
fn room(pane: Rect) -> usize {
    ((pane.height() - 2.0 * MARGIN) / ROW).floor().max(1.0) as usize
}

/// What the HUD sits beside, on screen.
#[derive(Clone, Copy, Debug, Default)]
pub struct Beside {
    /// The lead control.
    pub lead: Option<Vec2>,
    /// The gizmo of several controls, when that is not on the lead.
    pub middle: Option<Vec2>,
    /// How far the gizmo's handles reach from its centre.
    pub reach: f32,
}

impl Beside {
    fn gizmo(&self, pane: Rect) -> Option<Vec2> {
        let lead = self.lead.filter(|p| pane.contains(*p))?;
        Some(self.middle.filter(|m| pane.contains(*m)).unwrap_or(lead))
    }

    /// The square the gizmo's handles are in.
    fn handles(&self, pane: Rect) -> Option<Rect> {
        let (at, r) = (self.gizmo(pane)?, self.reach);
        (r > 0.0).then(|| Rect::from_xywh(at.x - r, at.y - r, 2.0 * r, 2.0 * r))
    }
}

/// Where the HUD sits: beside the lead control and centred on it, to the
/// right or, near the pane's right edge, to the left, so it never covers the
/// control or its gizmo; at the right middle of the pane when the control is
/// not on screen. Always inside the pane, and clear of the gizmo of several
/// controls as well.
pub fn panel_rect(pane: Rect, beside: &Beside, rows: usize) -> Rect {
    placed_in(pane, pane, beside, rows)
}

/// Where the HUD sits in `area`, the part of `pane` that is free.
fn placed_in(pane: Rect, area: Rect, beside: &Beside, rows: usize) -> Rect {
    let height = rows as f32 * ROW + 8.0;
    let (x, y) = match beside.lead.zip(beside.gizmo(pane)) {
        Some((p, gizmo)) => {
            let gap = GAP.max(beside.reach + CLEAR);
            // Past both points on one side, or with no room there, past
            // the gizmo alone: a handle under the HUD cannot be grabbed.
            let sides = [
                p.x.max(gizmo.x) + gap,
                p.x.min(gizmo.x) - gap - WIDTH,
                gizmo.x + gap,
                gizmo.x - gap - WIDTH,
            ];
            let fits = |x: f32| x >= area.min.x + MARGIN && x + WIDTH <= area.max.x - MARGIN;
            let x = sides
                .into_iter()
                .find(|x| fits(*x))
                .unwrap_or(gizmo.x + gap);
            (x, p.y - height * 0.5)
        }
        None => (
            area.max.x - MARGIN - WIDTH,
            (area.min.y + area.max.y - height) * 0.5,
        ),
    };
    pinned_rect(area, Vec2::new(x, y), rows)
}

fn overlaps(a: &Rect, b: &Rect) -> bool {
    a.min.x < b.max.x && b.min.x < a.max.x && a.min.y < b.max.y && b.min.y < a.max.y
}

/// The parts of `pane` clear of all of `taken` that have room for `rows`
/// rows with `side` left round them, and the pin under them.
fn free_parts(pane: Rect, taken: &[Rect], rows: f32, side: f32) -> Vec<Rect> {
    let height = rows * ROW + 8.0 + side + side.max(PIN_HEIGHT);
    let wide = |a: &Rect| a.width() >= WIDTH + 2.0 * side && a.height() >= height;
    let mut areas = vec![pane];
    for p in taken {
        let (hit, mut free): (Vec<Rect>, Vec<Rect>) =
            areas.into_iter().partition(|a| overlaps(a, p));
        for a in hit {
            let mut cuts = [a; 4];
            cuts[0].max.x = p.min.x;
            cuts[1].min.x = p.max.x;
            cuts[2].max.y = p.min.y;
            cuts[3].min.y = p.max.y;
            free.extend(cuts.into_iter().filter(wide));
        }
        areas = free;
    }
    areas
}

/// The part of `pane` the HUD goes in, clear of `panels` and of the gizmo:
/// the whole of it when nothing is in the way of its home, else what is
/// free to one side of them, taken for the most rows and then for being
/// nearest. Where that is too small for a few rows with a margin, it is the
/// place for as many as there are without one, down to a single row that
/// scrolls; and the whole pane when there is no such place either.
fn free_area(pane: Rect, panels: &[Rect], beside: &Beside, count: usize) -> Rect {
    let place = |area: Rect| placed_in(pane, area, beside, count.min(room(area)));
    let home = place(pane);
    let whole = |rect: &Rect| {
        // The pin's tab hangs below the rows, in the margin.
        let mut rect = *rect;
        rect.max.y += PIN_HEIGHT;
        rect
    };
    let taken: Vec<Rect> = panels.iter().copied().chain(beside.handles(pane)).collect();
    if !taken.iter().any(|p| overlaps(p, &whole(&home))) {
        return pane;
    }
    let cost = |area: &Rect| {
        let at = place(*area);
        let away = (at.min.x - home.min.x).abs() + (at.min.y - home.min.y).abs();
        // A row out of sight is as bad as a step of a few rows' height; the
        // control under the HUD is worse than either.
        let mut points = [beside.lead, beside.middle].into_iter().flatten();
        let covers = points.any(|p| at.contains(p));
        (home.height() - at.height()) * 4.0 + away + if covers { 1000.0 } else { 0.0 }
    };
    let best = |areas: Vec<Rect>| areas.into_iter().min_by(|a, b| cost(a).total_cmp(&cost(b)));
    best(free_parts(pane, &taken, LEAST_ROWS, MARGIN))
        .or_else(|| {
            // The margin the HUD is laid out with is let hang over the
            // edges of the place.
            let mut tight = free_parts(pane, &taken, 1.0, TIGHT);
            for area in &mut tight {
                let over = MARGIN - TIGHT;
                area.min = Vec2::new(area.min.x - over, area.min.y - over);
                area.max = Vec2::new(area.max.x + over, area.max.y + MARGIN - PIN_HEIGHT);
            }
            best(tight)
        })
        .unwrap_or(pane)
}

/// The HUD with its corner at `at`, a place on screen, still inside the
/// pane.
pub fn pinned_rect(pane: Rect, at: Vec2, rows: usize) -> Rect {
    let height = rows as f32 * ROW + 8.0;
    let x =
        at.x.min(pane.max.x - MARGIN - WIDTH)
            .max(pane.min.x + MARGIN);
    let y =
        at.y.min(pane.max.y - MARGIN - height)
            .max(pane.min.y + MARGIN);
    Rect::from_xywh(x, y, WIDTH, height)
}

/// The pin: a tab that hangs from the panel's bottom right corner.
pub fn pin_rect(panel: Rect) -> Rect {
    Rect::from_xywh(
        panel.max.x - PIN_WIDTH - 6.0,
        panel.max.y,
        PIN_WIDTH,
        PIN_HEIGHT,
    )
}

fn row_rect(panel: Rect, n: usize) -> Rect {
    Rect::from_xywh(
        panel.min.x,
        panel.min.y + 4.0 + n as f32 * ROW,
        panel.width(),
        ROW,
    )
}

fn value_rect(row: Rect) -> Rect {
    Rect::from_xywh(row.min.x + NAME_WIDTH, row.min.y, VALUE_WIDTH, ROW)
}

fn bar_rect(row: Rect) -> Rect {
    let x = row.min.x + NAME_WIDTH + VALUE_WIDTH + UNIT_WIDTH;
    Rect::from_xywh(x, row.min.y + ROW * 0.5 - 2.0, row.max.x - 10.0 - x, 4.0)
}

/// Where a row of the HUD was hit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hit {
    /// A row's value: tap to type one, or to flip a switch.
    Value(usize),
    /// Anywhere else on a row: drag to scrub.
    Row(usize),
    /// The panel between rows.
    Panel,
}

/// What `point` hits on a HUD of `rows` rows at `panel`.
pub fn hit(panel: Rect, rows: usize, point: Vec2) -> Option<Hit> {
    if !panel.contains(point) {
        return None;
    }
    for n in 0..rows {
        let row = row_rect(panel, n);
        if row.contains(point) {
            return Some(if value_rect(row).contains(point) {
                Hit::Value(n)
            } else {
                Hit::Row(n)
            });
        }
    }
    Some(Hit::Panel)
}

/// How much faster a scrub goes for the keys held at its press: a tenth
/// with Ctrl, ten times with Ctrl and Shift.
pub fn scrub_scale(modifiers: Modifiers) -> f64 {
    match (modifiers.ctrl, modifiers.shift) {
        (true, false) => 0.1,
        (true, true) => 10.0,
        _ => 1.0,
    }
}

/// The value a scrub reaches: the start moved by `dx` pixels across the
/// channel's range times `scale` (see [`scrub_scale`]), snapped to the
/// channel's step, which a finer scrub makes finer, and kept inside the
/// rig's own limits.
pub fn scrubbed(channel: &Channel, start: f64, dx: f32, scale: f64) -> f64 {
    let (low, high) = channel.range(start);
    let per_pixel = (high - low) / SCRUB_PIXELS as f64 * scale;
    let mut step = channel.step();
    if scale < 1.0 && channel.value_type == ChannelType::Float {
        step *= scale;
    }
    let raw = start + dx as f64 * per_pixel;
    let value = (raw / step).round() * step;
    channel.coerce(channel.limit(value))
}

/// The time an edit is written at: rest values in the rig workspaces, a
/// key at the current time when animating.
fn write_time(session: &Session) -> f64 {
    if session.workspace.starts_with("rig") {
        f64::NAN
    } else {
        session.time()
    }
}

/// A backend without interactive overrides still commits on release; the
/// preview just does not show until then.
fn tolerate_unavailable(result: Result<()>) -> Result<()> {
    match result {
        Err(e) if e.status == Status::Unavailable => Ok(()),
        other => other,
    }
}

/// A channel's value now, previews included, or its rest value when the
/// scene has none.
pub(crate) fn current(scene: &dyn Scene, channel: &Channel) -> f64 {
    scene
        .attribute_value(channel.attribute)
        .and_then(|v| v.first().copied())
        .unwrap_or(channel.fallback)
}

/// Leaves values for the scene to take as one undo step at the edit time.
/// Values that would not change are left out; nothing is left when none
/// would, and it returns false.
pub fn write(
    scene: &mut dyn Scene,
    session: &mut Session,
    values: &[(PathId, f64)],
    label: String,
) -> bool {
    let time = write_time(session);
    let commands: Vec<Command> = values
        .iter()
        .filter(
            |(id, value)| match scene.attribute_value(*id).and_then(|v| v.first().copied()) {
                Some(old) => (old - value).abs() > 1e-9,
                None => true,
            },
        )
        .map(|(id, value)| Command::SetValues {
            attribute: *id,
            time,
            values: vec![*value],
        })
        .collect();
    if commands.is_empty() {
        return false;
    }
    pose::commit(session, label, commands);
    true
}

/// The same channel on each control an edit goes to, the lead's first.
type Shared = Vec<(PathId, Channel)>;

/// What `value` is on each of those channels: whole where the channel is,
/// and inside its own limits.
fn spread(shared: &Shared, value: f64) -> Vec<(PathId, f64)> {
    shared
        .iter()
        .map(|(_, c)| (c.attribute, c.coerce(c.limit(value))))
        .collect()
}

#[derive(Clone, Debug)]
struct Scrub {
    row: usize,
    /// What it scrubs. The selection it began on is the one it edits.
    shared: Shared,
    start_x: f32,
    start: f64,
    value: f64,
    scale: f64,
}

/// A drag that moves the HUD: where the pointer and the offset began.
#[derive(Clone, Copy, Debug)]
struct Moving {
    from: Vec2,
    offset: Vec2,
}

struct Typing {
    row: usize,
    /// What it sets: the controls that were selected when it opened, as a
    /// press that picks another is what closes it.
    shared: Shared,
    field: TextField,
    /// What the field opened with: left as it was, it sets nothing.
    opened: String,
    /// The time it was opened at, which is the time it sets the value at
    /// even when a tap on the timeline is what closes it.
    time: f64,
    note: Option<String>,
    /// A press elsewhere takes the keyboard away, so what was typed lands.
    left: bool,
}

/// The avar HUD.
#[derive(Default)]
pub struct AvarHud {
    prim: Option<PathId>,
    channels: Vec<Channel>,
    hidden: bool,
    scrub: Option<Scrub>,
    typing: Option<Typing>,
    /// How far the HUD has been dragged from where it would sit.
    offset: Vec2,
    /// Where on screen the HUD is pinned: it stays there, whatever is
    /// selected and wherever the control goes.
    pinned: Option<Vec2>,
    moving: Option<Moving>,
    /// Where the panel was last drawn.
    shown_at: Rect,
    /// Where the field a value is typed in was last drawn.
    field_at: Rect,
    /// The selected controls, for where their gizmo is.
    group: Vec<PathId>,
    /// How many selected controls an edit goes to, and the selection and
    /// structure epoch they were counted at.
    several: usize,
    counted: Option<(Vec<PathId>, u64)>,
    /// The last tapped name, for telling a second tap.
    tapped: Option<(PathId, std::time::Instant)>,
    /// The first channel shown, where there is no room for all of them.
    first: usize,
    /// The pane, and the part of it the HUD has its home in, as last
    /// drawn: what the other panels leave free.
    free: Option<(Rect, Rect)>,
    /// How far the gizmo's handles reach from its centre, as last drawn.
    reach: f32,
    /// The pane without what is docked across its bottom, which is where
    /// the HUD can be put by hand.
    bounds: Rect,
}

impl AvarHud {
    fn active(session: &Session) -> bool {
        session.workspace == INFO.workspaces[0]
    }

    /// Reads the lead control's channels again; a new lead drops any edit
    /// in flight.
    fn refresh(&mut self, scene: &mut dyn Scene, session: &Session) {
        let lead = session.selection.lead();
        if lead != self.prim {
            self.scrub = None;
            self.typing = None;
            self.first = 0;
            self.prim = lead;
        }
        self.group = session.selection.items().to_vec();
        let epoch = session.structure_epoch;
        if !matches!(&self.counted, Some((of, at)) if *of == self.group && *at == epoch) {
            self.several = match self.group.len() {
                0 | 1 => self.group.len(),
                _ => {
                    let has = |p: &&PathId| scene.channels(**p).iter().any(takes_edits);
                    self.group.iter().filter(has).count()
                }
            };
            self.counted = Some((self.group.clone(), epoch));
        }
        self.channels = match lead {
            Some(prim) => scene.channels(prim),
            None => Vec::new(),
        };
    }

    /// Sets a typed value whose field lost the keyboard: to a press
    /// elsewhere, another control picked or another frame shown.
    fn settle(&mut self, ctx: &mut ToolContext<'_>) -> Result<()> {
        let elsewhere = self.prim != ctx.session.selection.lead();
        let Some(typing) = self
            .typing
            .as_ref()
            .filter(|t| elsewhere || t.left || t.time != ctx.session.time())
        else {
            return Ok(());
        };
        let name = self
            .channels
            .get(typing.row)
            .map_or(String::new(), |c| c.short_name().to_string());
        self.submit(ctx, false)?;
        if let Some(why) = self.typing.take().and_then(|t| t.note) {
            // Nobody is left in the field to read the note.
            ctx.session.said = Some(format!("{name} not set: {why}"));
        }
        Ok(())
    }

    /// The part of the pane the HUD has its home in.
    fn area(&self, view: &ViewState) -> Rect {
        match self.free {
            Some((pane, area)) if pane == view.rect => area,
            _ => view.rect,
        }
    }

    /// Where in the pane the HUD can be put by hand.
    fn bounds(&self, view: &ViewState) -> Rect {
        match self.free {
            Some((pane, _)) if pane == view.rect => self.bounds,
            _ => view.rect,
        }
    }

    /// Looks for the HUD's room among the panels: the ones drawn before it
    /// this frame, and for the ones drawn after it where they were in the
    /// last. Not while the pen is down on it, when a row would move from
    /// under the pen.
    fn find_room(&mut self, view: &ViewState, session: &Session, viewport: &Viewport) {
        let same = matches!(self.free, Some((pane, _)) if pane == view.rect);
        if same && (self.scrub.is_some() || self.moving.is_some()) {
            return;
        }
        let pane = view.rect;
        let own = [self.shown_at, self.field_at];
        let claims = viewport.claims.iter().chain(&session.panels);
        let claims = claims.filter(|p| !own.contains(p));
        let mut panels: Vec<Rect> = claims
            .clone()
            .filter(|p| {
                let holds = |least: Vec2| p.width() >= least.x && p.height() >= least.y;
                holds(IN_THE_WAY) || holds(HEADER_IN_THE_WAY)
            })
            .copied()
            .collect();
        let mut marks: Vec<Rect> = claims.filter(|p| picker::is_mark(p)).copied().collect();
        // The buttons at the bottom right would be out of reach under it.
        if viewport.show_pucks {
            panels.push(crate::dock::pucks(viewport));
        }
        if self.several > 1 {
            // The tab over the rows needs room under what is above it.
            for p in panels.iter_mut().chain(&mut marks) {
                p.max.y += COUNT_HEIGHT;
            }
            // And under the pane's own top.
            let top = Rect::from_xywh(pane.min.x, pane.min.y, pane.width(), COUNT_HEIGHT);
            panels.push(top);
        }
        let count = self.channels.len();
        self.reach = session.handle_reach;
        let beside = self.beside(view);
        // Clear of the marks where that can be had; the panels come first.
        let clear = free_area(pane, &[&panels[..], &marks].concat(), &beside, count);
        let area = if clear == pane {
            free_area(pane, &panels, &beside, count)
        } else {
            clear
        };
        self.free = Some((pane, area));
        // What spans the pane at its bottom is a lane of its own, and the
        // HUD has no business under it wherever it was put.
        self.bounds = pane;
        let least = LEAST_ROWS * ROW + 8.0 + 2.0 * MARGIN;
        for p in panels {
            let lane = p.width() >= pane.width() - 2.0 && p.max.y >= pane.max.y - 2.0;
            if lane && p.min.y - pane.min.y >= least {
                self.bounds.max.y = self.bounds.max.y.min(p.min.y);
            }
        }
    }

    fn rows(&self, view: &ViewState) -> usize {
        self.channels.len().min(room(self.area(view)))
    }

    fn anchor(&self, view: &ViewState) -> Option<Vec2> {
        let world = view.world.get(&self.prim?)?;
        view.project(math::translation(world))
    }

    /// The channel in the `n`th row shown.
    fn channel_at(&self, n: usize) -> usize {
        n + self.first
    }

    /// Where the gizmo of several selected controls sits, on screen.
    fn middle(&self, view: &ViewState) -> Option<Vec2> {
        let points: Vec<math::Vec3> = self
            .group
            .iter()
            .filter_map(|prim| view.world.get(prim).map(math::translation))
            .collect();
        if points.len() < 2 {
            return None;
        }
        let sum = points.iter().fold([0.0; 3], |sum, p| math::add(sum, *p));
        view.project(math::scaled(sum, 1.0 / points.len() as f64))
    }

    fn beside(&self, view: &ViewState) -> Beside {
        Beside {
            lead: self.anchor(view),
            middle: self.middle(view),
            reach: self.reach,
        }
    }

    /// Where the HUD sits before its offset.
    fn home(&self, view: &ViewState) -> Rect {
        let beside = self.beside(view);
        placed_in(view.rect, self.area(view), &beside, self.rows(view))
    }

    fn panel(&self, view: &ViewState) -> Rect {
        let bounds = self.bounds(view);
        if let Some(at) = self.pinned {
            return pinned_rect(bounds, at, self.rows(view));
        }
        let home = self.home(view);
        if self.offset == Vec2::default() {
            return home;
        }
        let at = Vec2::new(home.min.x + self.offset.x, home.min.y + self.offset.y);
        pinned_rect(bounds, at, self.rows(view))
    }

    /// Whether a drag from `found` moves the HUD and edits nothing.
    fn moves(&self, found: Hit, panel: Rect, x: f32) -> bool {
        match found {
            Hit::Panel => true,
            Hit::Value(row) | Hit::Row(row) => {
                x < panel.min.x + NAME_WIDTH || !self.channels.get(row).is_some_and(takes_edits)
            }
        }
    }

    /// Pins the HUD where it is, or lets it follow the control again.
    fn flip_pin(&mut self, view: &ViewState) {
        self.pinned = match self.pinned {
            Some(_) => None,
            None => Some(self.panel(view).min),
        };
        self.moving = None;
    }

    /// Follows the pointer, and keeps only as much offset as the pane has
    /// room for, so a drag back starts moving at once.
    fn track_move(&mut self, view: &ViewState, at: Vec2) {
        let Some(moving) = self.moving else {
            return;
        };
        if self.pinned.is_some() {
            let at = Vec2::new(
                moving.offset.x + at.x - moving.from.x,
                moving.offset.y + at.y - moving.from.y,
            );
            self.pinned = Some(pinned_rect(self.bounds(view), at, self.rows(view)).min);
            return;
        }
        self.offset = Vec2::new(
            moving.offset.x + at.x - moving.from.x,
            moving.offset.y + at.y - moving.from.y,
        );
        let home = self.home(view);
        let now = self.panel(view);
        self.offset = Vec2::new(now.min.x - home.min.x, now.min.y - home.min.y);
    }

    /// The channel in `row` on every selected control that has it: the same
    /// name and type, and open to edits there. Two dials that are proxies
    /// of one avar count once.
    fn shared(&self, scene: &mut dyn Scene, row: usize) -> Shared {
        let (Some(lead), Some(channel)) = (self.prim, self.channels.get(row)) else {
            return Vec::new();
        };
        let mut seen = vec![scene.avar_source(channel.attribute)];
        let mut shared = vec![(lead, channel.clone())];
        for prim in self.group.iter().filter(|p| **p != lead) {
            let peer = scene
                .channels(*prim)
                .into_iter()
                .find(|c| c.name == channel.name);
            let Some(peer) = peer.filter(|c| takes_edits(c) && c.value_type == channel.value_type)
            else {
                continue;
            };
            let source = scene.avar_source(peer.attribute);
            if !seen.contains(&source) {
                seen.push(source);
                shared.push((*prim, peer));
            }
        }
        shared
    }

    /// The undo label of an edit: `Set rz on hand_ctl`.
    fn label(scene: &dyn Scene, verb: &str, shared: &Shared) -> String {
        let prims: Vec<PathId> = shared.iter().map(|(prim, _)| *prim).collect();
        let name = shared.first().map_or("", |(_, c)| c.short_name());
        format!("{verb} {name} on {}", pose::who(scene, &prims))
    }

    /// A tap on a channel's name; a second one puts the channel back to
    /// rest on every selected control that has it.
    fn tap_name(&mut self, ctx: &mut ToolContext<'_>, row: usize) -> Result<()> {
        let Some(channel) = self.channels.get(row).filter(|c| takes_edits(c)) else {
            return Ok(());
        };
        let (id, name) = (channel.attribute, channel.short_name().to_string());
        let again = self.tapped.take().is_some_and(|(last, when)| {
            last == id && when.elapsed().as_secs_f32() <= DOUBLE_TAP_SECONDS
        });
        if !again {
            self.tapped = Some((id, std::time::Instant::now()));
            return Ok(());
        }
        let shared = self.shared(ctx.scene, row);
        let values: Vec<(PathId, f64)> = shared
            .iter()
            .map(|(_, c)| (c.attribute, c.fallback))
            .collect();
        let label = Self::label(ctx.scene, "Reset", &shared);
        if !write(ctx.scene, ctx.session, &values, label) {
            ctx.session.said = Some(format!("{name} is at its rest value already"));
        }
        Ok(())
    }

    fn begin_scrub(&mut self, scene: &mut dyn Scene, row: usize, x: f32, scale: f64) {
        let Some(channel) = self.channels.get(row) else {
            return;
        };
        if !takes_edits(channel) {
            return;
        }
        let start = current(scene, channel);
        let shared = self.shared(scene, row);
        self.typing = None;
        self.scrub = Some(Scrub {
            row,
            shared,
            start_x: x,
            start,
            value: start,
            scale,
        });
    }

    fn preview(&mut self, scene: &mut dyn Scene, x: f32) -> Result<()> {
        let Some(scrub) = self.scrub.as_mut() else {
            return Ok(());
        };
        let channel = &self.channels[scrub.row];
        scrub.value = scrubbed(channel, scrub.start, x - scrub.start_x, scrub.scale);
        let held: Vec<(PathId, Vec<f64>)> = spread(&scrub.shared, scrub.value)
            .into_iter()
            .map(|(attribute, value)| (attribute, vec![value]))
            .collect();
        tolerate_unavailable(scene.set_overrides(&held))
    }

    fn commit(&mut self, ctx: &mut ToolContext<'_>, x: f32) -> Result<()> {
        self.preview(ctx.scene, x)?;
        let Some(scrub) = self.scrub.take() else {
            return Ok(());
        };
        if (scrub.value - scrub.start).abs() <= 1e-9 {
            return tolerate_unavailable(ctx.scene.set_overrides(&[]));
        }
        // The preview stays up until the stage holds what it shows.
        let label = Self::label(ctx.scene, "Set", &scrub.shared);
        let time = write_time(ctx.session);
        let commands = spread(&scrub.shared, scrub.value)
            .into_iter()
            .map(|(attribute, value)| Command::SetValues {
                attribute,
                time,
                values: vec![value],
            })
            .collect();
        ctx.session.commit(Transaction { label, commands }, true);
        Ok(())
    }

    /// A tap on a value: a switch flips, anything else opens the field.
    fn tap_value(&mut self, ctx: &mut ToolContext<'_>, row: usize) -> Result<()> {
        let Some(channel) = self.channels.get(row).cloned() else {
            return Ok(());
        };
        if !takes_edits(&channel) {
            return Ok(());
        }
        let value = current(ctx.scene, &channel);
        let shared = self.shared(ctx.scene, row);
        if channel.value_type == ChannelType::Bool {
            let label = Self::label(ctx.scene, "Set", &shared);
            let flipped = if value >= 0.5 { 0.0 } else { 1.0 };
            write(ctx.scene, ctx.session, &spread(&shared, flipped), label);
            return Ok(());
        }
        let unit = if channel.unit.is_empty() {
            String::new()
        } else {
            format!(" {}", channel.unit)
        };
        let prompt = format!(
            "{}, now {}{unit}",
            channel.short_name(),
            channel.format(value)
        );
        let text = channel.format(value);
        self.typing = Some(Typing {
            row,
            shared,
            field: TextField::new(&prompt, &text),
            opened: text,
            time: ctx.session.time(),
            note: None,
            left: false,
        });
        Ok(())
    }

    /// Sets what was typed. A field left as it opened sets nothing, unless
    /// it was `entered` for several controls: that gives them all the
    /// lead's value.
    fn submit(&mut self, ctx: &mut ToolContext<'_>, entered: bool) -> Result<()> {
        let Some(typing) = self.typing.as_mut() else {
            return Ok(());
        };
        let Some(channel) = self.channels.get(typing.row).cloned() else {
            self.typing = None;
            return Ok(());
        };
        // An emptied field is given up, not a value that does not parse.
        let text = typing.field.text().trim();
        let same = text == typing.opened;
        let align = entered && typing.shared.len() > 1;
        if text.is_empty() || (same && !align) {
            self.typing = None;
            return Ok(());
        }
        match channel.parse(text) {
            Err(why) => typing.note = Some(why),
            Ok(value) => {
                let time = typing.time;
                let shared = std::mem::take(&mut typing.shared);
                self.typing = None;
                let label = Self::label(ctx.scene, "Set", &shared);
                // Entered as it was, the others take what the lead has, which
                // may be more places than the field shows.
                let value = if same {
                    current(ctx.scene, &channel)
                } else {
                    value
                };
                let values = spread(&shared, value);
                if time != ctx.session.time() && !write_time(ctx.session).is_nan() {
                    // The playhead moved on: the value goes where it was
                    // typed for.
                    let commands = values
                        .into_iter()
                        .map(|(attribute, value)| Command::SetValues {
                            attribute,
                            time,
                            values: vec![value],
                        })
                        .collect();
                    pose::commit(ctx.session, label, commands);
                } else {
                    write(ctx.scene, ctx.session, &values, label);
                }
            }
        }
        Ok(())
    }

    /// Opens the next row that takes a number after `row`, or with `back`
    /// the one before it, round from one end to the other, scrolled into
    /// view.
    fn type_next(&mut self, ctx: &mut ToolContext<'_>, row: usize, back: bool) -> Result<()> {
        let count = self.channels.len();
        let step = |n: usize| if back { row + count - n } else { row + n };
        let next = (1..=count).map(|n| step(n) % count).find(|n| {
            let channel = &self.channels[*n];
            takes_edits(channel) && channel.value_type != ChannelType::Bool
        });
        let Some(next) = next else {
            return Ok(());
        };
        let rows = self.rows(ctx.view);
        if next < self.first {
            self.first = next;
        } else if next >= self.first + rows {
            self.first = next + 1 - rows;
        }
        self.tap_value(ctx, next)
    }

    fn field_origin(panel: Rect, pane: Rect) -> Vec2 {
        let below = panel.max.y + 6.0;
        let y = if below + FIELD_HEIGHT <= pane.max.y {
            below
        } else {
            panel.min.y - 6.0 - FIELD_HEIGHT
        };
        Vec2::new(panel.min.x, y.max(pane.min.y))
    }

    /// The pin's tab: a pushpin, lit and upright once the HUD is pinned.
    fn draw_pin(&self, list: &mut DrawList, tab: Rect) {
        let pinned = self.pinned.is_some();
        let (edge, ink) = if pinned {
            (theme::ACTIVE, theme::ACTIVE)
        } else {
            (theme::NONE, DIM)
        };
        list.rect(tab, 4.0, theme::PANEL, edge, LAYER);
        let c = Vec2::new((tab.min.x + tab.max.x) * 0.5, tab.min.y + 5.0);
        // Leaning while free, straight down once it is in.
        let lean = if pinned { 0.0 } else { 3.0 };
        let head = Vec2::new(c.x + lean, c.y);
        let tip = Vec2::new(c.x - lean, tab.max.y - 2.0);
        list.polyline(&[head, tip], 1.5, ink, LAYER + 1);
        list.disc(head, 3.0, ink, LAYER + 1);
    }

    /// The tab over the panel's top left corner that says how many controls
    /// an edit goes to; none for one control.
    fn count_tab(&self, panel: Rect) -> Option<(Rect, String)> {
        let text = format!("{} controls, edited together", self.several);
        let width = font::width(&text, 12.0) + 16.0;
        let top = panel.min.y - COUNT_HEIGHT;
        (self.several > 1).then(|| {
            let tab = Rect::from_xywh(panel.min.x, top, width, COUNT_HEIGHT);
            (tab, text)
        })
    }

    fn draw_rows(&self, list: &mut DrawList, scene: &dyn Scene, panel: Rect, rows: usize) {
        list.rect(panel, 8.0, theme::PANEL, theme::NONE, LAYER);
        let shown = self.channels.iter().enumerate().skip(self.first);
        for (n, channel) in shown.take(rows) {
            let row = row_rect(panel, n - self.first);
            let y = row.min.y + 4.0;
            let live = takes_edits(channel);
            let scrubbing = self.scrub.as_ref().filter(|s| s.row == n);
            let value = scrubbing.map_or_else(|| current(scene, channel), |s| s.value);
            if scrubbing.is_some() {
                list.rect(row, 4.0, theme::NONE, theme::ACTIVE, LAYER + 1);
            }
            let name_colour = if live { theme::TEXT } else { DIM };
            list.text(
                Vec2::new(row.min.x + 8.0, y),
                13.0,
                name_colour,
                &font::fit(channel.short_name(), NAME_WIDTH - 14.0, 13.0),
                LAYER + 1,
            );
            let value_colour = if channel.driven {
                DRIVEN
            } else if !live {
                DIM
            } else if channel.animated {
                KEYED
            } else {
                theme::TEXT
            };
            let text = match channel.value_type {
                ChannelType::Float | ChannelType::Int | ChannelType::Bool => channel.format(value),
                _ => "-".to_string(),
            };
            list.text(
                Vec2::new(row.min.x + NAME_WIDTH, y),
                13.0,
                value_colour,
                &text,
                LAYER + 1,
            );
            list.text(
                Vec2::new(row.min.x + NAME_WIDTH + VALUE_WIDTH, y),
                12.0,
                DIM,
                &channel.unit,
                LAYER + 1,
            );
            if live {
                let bar = bar_rect(row);
                list.rect(bar, 2.0, BAR, theme::NONE, LAYER + 1);
                let (low, high) = channel.range(value);
                let t = if high > low {
                    ((value - low) / (high - low)).clamp(0.0, 1.0) as f32
                } else {
                    0.0
                };
                let x = bar.min.x + t * bar.width();
                list.disc(Vec2::new(x, bar.min.y + 2.0), 4.0, theme::ACTIVE, LAYER + 2);
            }
        }
    }
}

impl Tool for AvarHud {
    fn info(&self) -> &ToolInfo {
        &INFO
    }

    fn menu_items(&self, session: &Session) -> Vec<MenuItem> {
        // Always there in Animate, selection or none, so the ring keeps
        // its shape; with nothing selected its commands change nothing.
        if !Self::active(session) {
            return Vec::new();
        }
        let toggle = if self.hidden {
            "Show avars"
        } else {
            "Hide avars"
        };
        vec![MenuItem::submenu(
            "avar",
            "Avars",
            vec![
                MenuItem::new("avar.reset", "Reset to rest"),
                MenuItem::new("avar.zero", "Zero pose"),
                MenuItem::new("avar.select_counterpart", "Select counterpart"),
                MenuItem::new("avar.toggle", toggle),
                MenuItem::new(
                    "avar.pin",
                    if self.pinned.is_some() {
                        "Unpin avars"
                    } else {
                        "Pin avars here"
                    },
                ),
                MenuItem::new("avar.home", "Put avars back"),
            ],
        )]
    }

    fn on_command(&mut self, ctx: &mut ToolContext<'_>, command: &str) -> Result<bool> {
        if command.starts_with("avar.") {
            // What was being typed lands first.
            if let Some(typing) = self.typing.as_mut() {
                typing.left = true;
            }
            self.settle(ctx)?;
        }
        match command {
            "avar.toggle" => {
                self.hidden = !self.hidden;
                self.scrub = None;
                self.typing = None;
                Ok(true)
            }
            "avar.home" => {
                self.offset = Vec2::new(0.0, 0.0);
                self.pinned = None;
                self.moving = None;
                Ok(true)
            }
            "avar.pin" => {
                self.refresh(ctx.scene, ctx.session);
                self.flip_pin(ctx.view);
                Ok(true)
            }
            "avar.reset" => {
                pose::reset(ctx.scene, ctx.session);
                Ok(true)
            }
            "avar.zero" => {
                pose::zero(ctx.scene, ctx.session)?;
                Ok(true)
            }
            "avar.select_counterpart" => {
                pose::select_counterpart(ctx.scene, ctx.session);
                Ok(true)
            }
            _ => Ok(false),
        }
    }

    fn on_gesture(&mut self, ctx: &mut ToolContext<'_>, gesture: &Gesture) -> Result<bool> {
        if !Self::active(ctx.session) || self.hidden {
            return Ok(false);
        }
        self.settle(ctx)?;
        match gesture {
            Gesture::Scroll { position, lines } => {
                self.refresh(ctx.scene, ctx.session);
                let rows = self.rows(ctx.view);
                if self.channels.len() <= rows || !self.panel(ctx.view).contains(*position) {
                    return Ok(false);
                }
                let last = self.channels.len() - rows;
                let first = self.first as f32 - lines.signum() * lines.abs().max(1.0).round();
                self.first = (first.max(0.0) as usize).min(last);
                return Ok(true);
            }
            Gesture::Drag { point, .. } if self.moving.is_some() => {
                self.track_move(ctx.view, point.position);
                return Ok(true);
            }
            Gesture::DragEnd { point, .. } if self.moving.is_some() => {
                self.track_move(ctx.view, point.position);
                self.moving = None;
                return Ok(true);
            }
            Gesture::Cancel if self.moving.is_some() => {
                let before = self.moving.take().map_or(self.offset, |m| m.offset);
                if self.pinned.is_some() {
                    self.pinned = Some(before);
                } else {
                    self.offset = before;
                }
                return Ok(true);
            }
            Gesture::Drag { point, .. } if self.scrub.is_some() => {
                self.preview(ctx.scene, point.position.x)?;
                return Ok(true);
            }
            Gesture::DragEnd { point, .. } if self.scrub.is_some() => {
                self.commit(ctx, point.position.x)?;
                return Ok(true);
            }
            Gesture::Cancel if self.scrub.is_some() => {
                self.scrub = None;
                tolerate_unavailable(ctx.scene.set_overrides(&[]))?;
                return Ok(true);
            }
            _ => {}
        }
        let (position, drag) = match gesture {
            Gesture::Tap { position, .. } => (*position, None),
            Gesture::DragBegin {
                point, modifiers, ..
            } => (point.position, Some(scrub_scale(*modifiers))),
            _ => return Ok(false),
        };
        self.refresh(ctx.scene, ctx.session);
        if self.channels.is_empty() {
            return Ok(false);
        }
        let pane = self.bounds(ctx.view);
        let panel = self.panel(ctx.view);
        if let Some(typing) = &self.typing {
            let layout = typing
                .field
                .layout(Self::field_origin(panel, pane), FIELD_WIDTH);
            if layout.panel.contains(position) {
                return Ok(true);
            }
        }
        let grabbed = Moving {
            from: position,
            offset: self.pinned.unwrap_or(self.offset),
        };
        if pin_rect(panel).contains(position) {
            // A tap pins or frees; a drag from the pin moves the HUD.
            self.typing = None;
            match drag {
                None => self.flip_pin(ctx.view),
                Some(_) => self.moving = Some(grabbed),
            }
            return Ok(true);
        }
        if self
            .count_tab(panel)
            .is_some_and(|(tab, _)| tab.contains(position))
        {
            // Part of the panel's edge: a drag on it moves the HUD.
            if drag.is_some() {
                self.typing = None;
                self.moving = Some(grabbed);
            }
            return Ok(true);
        }
        let found = match hit(panel, self.rows(ctx.view), position) {
            None => return Ok(false),
            Some(Hit::Value(n)) => Hit::Value(self.channel_at(n)),
            Some(Hit::Row(n)) => Hit::Row(self.channel_at(n)),
            Some(Hit::Panel) => Hit::Panel,
        };
        match (found, drag) {
            (found, Some(_)) if self.moves(found, panel, position.x) => {
                self.typing = None;
                self.moving = Some(grabbed);
            }
            (Hit::Value(row) | Hit::Row(row), Some(scale)) => {
                self.begin_scrub(ctx.scene, row, position.x, scale);
            }
            (Hit::Value(row), None) => self.tap_value(ctx, row)?,
            (Hit::Row(row), None) if position.x < panel.min.x + NAME_WIDTH => {
                self.tap_name(ctx, row)?;
            }
            _ => {}
        }
        Ok(true)
    }

    fn blur(&mut self, pane: Rect, position: Vec2) {
        let pane = match self.free {
            Some((drawn, _)) if drawn == pane => self.bounds,
            _ => pane,
        };
        let panel = self.shown_at;
        if let Some(typing) = self.typing.as_mut() {
            let layout = typing
                .field
                .layout(Self::field_origin(panel, pane), FIELD_WIDTH);
            typing.left = !layout.panel.contains(position);
        }
    }

    fn leave(&mut self, ctx: &mut ToolContext<'_>, position: Option<Vec2>) {
        // A press elsewhere is `blur`'s; this is the workspace or the stage
        // being left, or saved, before another frame draws.
        if position.is_some() {
            return;
        }
        if let Some(typing) = self.typing.as_mut() {
            typing.left = true;
        }
        if let Err(error) = self.settle(ctx) {
            ctx.session.said = Some(error.to_string());
        }
    }

    fn draw(&mut self, ctx: &mut ToolContext<'_>, viewport: &mut Viewport) -> Result<()> {
        self.settle(ctx)?;
        if !Self::active(ctx.session) || self.hidden {
            self.prim = None;
            self.channels.clear();
            self.scrub = None;
            self.typing = None;
            return Ok(());
        }
        self.refresh(ctx.scene, ctx.session);
        if self.channels.is_empty() {
            return Ok(());
        }
        self.find_room(ctx.view, ctx.session, viewport);
        let pane = self.bounds(ctx.view);
        let rows = self.rows(ctx.view);
        self.first = self.first.min(self.channels.len() - rows);
        let panel = self.panel(ctx.view);
        self.shown_at = panel;
        let mut list = std::mem::take(&mut viewport.editor_overlay);
        self.draw_rows(&mut list, ctx.scene, panel, rows);
        self.draw_pin(&mut list, pin_rect(panel));
        if rows < self.channels.len() {
            // Rows are out of sight: how far down the list this is.
            let height = panel.height() - 8.0;
            let count = self.channels.len() as f32;
            let bar = Rect::from_xywh(
                panel.max.x - 5.0,
                panel.min.y + 4.0 + height * self.first as f32 / count,
                3.0,
                height * rows as f32 / count,
            );
            list.rect(bar, 1.5, DIM, theme::NONE, LAYER + 2);
        }
        viewport.claims.push(panel);
        viewport.claims.push(pin_rect(panel));
        if let Some((tab, text)) = self.count_tab(panel) {
            list.rect(tab, 4.0, theme::PANEL, theme::NONE, LAYER);
            let at = Vec2::new(tab.min.x + 8.0, tab.min.y + 2.0);
            list.text(at, 12.0, theme::ACTIVE, &text, LAYER + 1);
            viewport.claims.push(tab);
        }
        if let Some(typing) = &self.typing {
            let layout = typing
                .field
                .layout(Self::field_origin(panel, pane), FIELD_WIDTH);
            typing.field.draw(&mut list, &layout, LAYER + 3);
            if let Some(note) = &typing.note {
                list.text(
                    Vec2::new(layout.panel.min.x + 8.0, layout.panel.max.y + 4.0),
                    12.0,
                    WARN,
                    note,
                    LAYER + 4,
                );
            }
            viewport.claims.push(layout.panel);
            self.field_at = layout.panel;
        }
        viewport.editor_overlay = list;
        Ok(())
    }

    fn describe(&self) -> Option<String> {
        Some(format!(
            "rows={} controls={} offset={:.0},{:.0} moving={} pinned={}",
            self.channels.len(),
            self.several,
            self.offset.x,
            self.offset.y,
            if self.moving.is_some() { "on" } else { "off" },
            self.pinned
                .map_or("off".to_string(), |at| format!("{:.0},{:.0}", at.x, at.y)),
        ))
    }

    fn wants_text(&self) -> bool {
        self.typing.is_some()
    }

    fn on_text(&mut self, ctx: &mut ToolContext<'_>, input: &TextInput) -> Result<bool> {
        let Some(typing) = self.typing.as_mut() else {
            return Ok(false);
        };
        if matches!(input, TextInput::Complete | TextInput::Previous) {
            // Tab sets the value and goes on, and Shift+Tab back, unless it
            // does not parse.
            let row = typing.row;
            self.submit(ctx, false)?;
            if self.typing.is_none() {
                self.type_next(ctx, row, matches!(input, TextInput::Previous))?;
            }
            return Ok(true);
        }
        match typing.field.apply(input) {
            TextOutcome::Editing => typing.note = None,
            TextOutcome::Submitted(_) => self.submit(ctx, true)?,
            TextOutcome::Cancelled => self.typing = None,
        }
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ovrig_core::SelectMode;
    use ovrig_input::StrokePoint;
    use ovrig_render::NullRenderer;
    use ovrig_scene::NullScene;
    use ovrig_types::{Buttons, ChannelKind, PointerDevice};

    fn pane() -> Rect {
        Rect::from_xywh(0.0, 0.0, 1200.0, 800.0)
    }

    fn view() -> ViewState {
        ViewState {
            rect: pane(),
            ..Default::default()
        }
    }

    /// The demo hand control, selected, in the Animate workspace at frame 10.
    fn hand() -> (NullScene, Session, PathId) {
        let mut scene = NullScene::new();
        let mut session = Session::new(scene.time_range());
        session.workspace = "animate";
        session.set_time(10.0);
        scene.set_time(10.0).unwrap();
        let hand = scene.path_id("/Rig/Arm_L/hand_ctl").unwrap();
        session.selection.apply(SelectMode::Replace, &[hand]);
        (scene, session, hand)
    }

    /// What the app does with an edit once the input is over.
    fn land(ctx: &mut ToolContext<'_>) {
        ovrig_scene::land_here(ctx.scene, ctx.session).unwrap();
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

    fn tap(at: Vec2) -> Gesture {
        Gesture::Tap {
            device: PointerDevice::Pen,
            position: at,
            modifiers: Modifiers::default(),
        }
    }

    fn begin(at: Vec2, shift: bool) -> Gesture {
        Gesture::DragBegin {
            device: PointerDevice::Pen,
            point: point(at),
            modifiers: Modifiers {
                shift,
                ..Modifiers::default()
            },
            buttons: Buttons::default(),
        }
    }

    fn centre(rect: Rect) -> Vec2 {
        Vec2::new(
            (rect.min.x + rect.max.x) * 0.5,
            (rect.min.y + rect.max.y) * 0.5,
        )
    }

    /// The HUD's panel for the demo hand, which has no world matrix in
    /// these views, so it sits at the right middle.
    fn panel(scene: &mut NullScene, hand: PathId) -> Rect {
        let rows = scene.channels(hand).len();
        panel_rect(pane(), &Beside::default(), rows)
    }

    fn row_of(scene: &mut NullScene, hand: PathId, name: &str) -> usize {
        scene
            .channels(hand)
            .iter()
            .position(|c| c.name == name)
            .unwrap()
    }

    fn channel(kind: ChannelKind, minimum: f64, maximum: f64) -> Channel {
        Channel {
            kind,
            minimum,
            maximum,
            ..Channel::default()
        }
    }

    #[test]
    fn long_channel_names_are_cut_to_their_column() {
        assert_eq!(font::fit("tx", NAME_WIDTH - 14.0, 13.0), "tx");
        let cut = font::fit("unitScaleFactor", NAME_WIDTH - 14.0, 13.0);
        assert!(cut.ends_with('\u{2026}') && cut.starts_with("unitSc"));
        assert!(font::width(&cut, 13.0) <= NAME_WIDTH - 14.0);
        assert_eq!(font::fit("autoClav", NAME_WIDTH - 14.0, 13.0), "autoClav");
    }

    #[test]
    fn the_panel_sits_beside_the_control_and_stays_in_the_pane() {
        let beside = panel_rect(pane(), &by(400.0, 300.0), 4);
        assert_eq!(beside.min.x, 400.0 + GAP);
        assert_eq!(centre(beside).y, 300.0);
        let edge = panel_rect(pane(), &by(1100.0, 790.0), 4);
        assert_eq!(edge.max.x, 1100.0 - GAP);
        assert!(edge.max.y <= pane().max.y - MARGIN);
        let off = panel_rect(pane(), &Beside::default(), 4);
        assert_eq!(off.max.x, pane().max.x - MARGIN);
        assert_eq!(centre(off).y, 400.0);
        assert!(room(pane()) >= 30);
    }

    #[test]
    fn a_scrub_covers_the_range_in_steps_and_keeps_to_limits() {
        let rotate = channel(ChannelKind::Rotate, -180.0, 180.0);
        assert_eq!(scrubbed(&rotate, 0.0, 100.0, 1.0), 120.0);
        assert_eq!(scrubbed(&rotate, 0.0, 100.0, 0.1), 12.0);
        assert_eq!(scrubbed(&rotate, 0.0, 10.0, 10.0), 120.0);
        assert_eq!(scrubbed(&rotate, 10.0, 0.4, 1.0), 10.0);
        // Ctrl is the fine scrub, Ctrl+Shift the fast one; Shift alone is
        // neither.
        let held = |shift, ctrl| Modifiers {
            shift,
            ctrl,
            ..Modifiers::default()
        };
        assert_eq!(scrub_scale(held(false, true)), 0.1);
        assert_eq!(scrub_scale(held(true, true)), 10.0);
        assert_eq!(scrub_scale(held(true, false)), 1.0);
        let limited = Channel {
            limited: true,
            ..channel(ChannelKind::Custom, 0.0, 1.0)
        };
        assert_eq!(scrubbed(&limited, 0.5, 1000.0, 1.0), 1.0);
        let int = Channel {
            value_type: ChannelType::Int,
            ..channel(ChannelKind::Custom, 0.0, 10.0)
        };
        assert_eq!(scrubbed(&int, 2.0, 50.0, 1.0), 4.0);
        assert!(!takes_edits(&Channel {
            config: true,
            ..Channel::default()
        }));
    }

    #[test]
    fn the_hud_shows_in_animate_with_a_control_selected() {
        let (mut scene, mut session, hand) = hand();
        let expected = panel(&mut scene, hand);
        let mut tool = tool();
        let view = view();
        let mut ctx = ToolContext {
            session: &mut session,
            scene: &mut scene,
            view: &view,
        };
        let mut viewport = Viewport::new(Box::new(NullRenderer::new(1200, 800)), 1200, 800);
        tool.draw(&mut ctx, &mut viewport).unwrap();
        assert_eq!(viewport.claims, vec![expected, pin_rect(expected)]);
        assert!(!viewport.editor_overlay.prims.is_empty());
        let menu = tool.menu_items(ctx.session);
        assert_eq!(menu[0].label, "Avars");

        tool.on_command(&mut ctx, "avar.toggle").unwrap();
        let mut viewport = Viewport::new(Box::new(NullRenderer::new(1200, 800)), 1200, 800);
        tool.draw(&mut ctx, &mut viewport).unwrap();
        assert!(viewport.claims.is_empty());
        let ring = tool.menu_items(ctx.session).remove(0).children;
        assert!(ring.iter().any(|i| i.label == "Show avars"));
        tool.on_command(&mut ctx, "avar.toggle").unwrap();

        ctx.session.workspace = "rig.prim_layer";
        let mut viewport = Viewport::new(Box::new(NullRenderer::new(1200, 800)), 1200, 800);
        tool.draw(&mut ctx, &mut viewport).unwrap();
        assert!(viewport.claims.is_empty());
        assert!(tool.menu_items(ctx.session).is_empty());
        assert!(!tool.on_gesture(&mut ctx, &tap(centre(expected))).unwrap());
    }

    #[test]
    fn a_drag_scrubs_with_a_preview_and_keys_on_release() {
        let (mut scene, mut session, hand) = hand();
        let panel = panel(&mut scene, hand);
        let rz = row_of(&mut scene, hand, "avars:rz");
        let attribute = scene.channels(hand)[rz].attribute;
        let row = row_rect(panel, rz);
        let start = Vec2::new(bar_rect(row).min.x, centre(row).y);
        let mut tool = tool();
        let view = view();
        let mut ctx = ToolContext {
            session: &mut session,
            scene: &mut scene,
            view: &view,
        };
        assert!(tool.on_gesture(&mut ctx, &begin(start, false)).unwrap());
        let moved = Gesture::Drag {
            device: PointerDevice::Pen,
            point: point(Vec2::new(start.x + 25.0, start.y + 40.0)),
        };
        assert!(tool.on_gesture(&mut ctx, &moved).unwrap());
        assert_eq!(ctx.scene.attribute_value(attribute), Some(vec![30.0]));
        assert_eq!(ctx.session.history.undo_depth(), 0);
        let end = Gesture::DragEnd {
            device: PointerDevice::Pen,
            point: point(Vec2::new(start.x + 25.0, start.y)),
        };
        assert!(tool.on_gesture(&mut ctx, &end).unwrap());
        // Left for the scene, with the preview still up.
        assert_eq!(ctx.session.history.undo_depth(), 0);
        assert_eq!(ctx.scene.attribute_value(attribute), Some(vec![30.0]));
        ovrig_scene::land_here(ctx.scene, ctx.session).unwrap();
        assert_eq!(ctx.session.history.undo(), Some("Set rz on hand_ctl"));
        assert_eq!(scene.value(attribute, 10.0), Some(&[30.0][..]));
        assert_eq!(scene.value(attribute, f64::NAN), None);
    }

    #[test]
    fn a_drag_on_a_name_moves_the_hud_and_the_offset_stays() {
        let (mut scene, mut session, hand) = hand();
        let home = panel(&mut scene, hand);
        let rz = row_of(&mut scene, hand, "avars:rz");
        let mut tool = tool();
        let view = view();
        let mut ctx = ToolContext {
            session: &mut session,
            scene: &mut scene,
            view: &view,
        };
        let row = row_rect(home, rz);
        let from = Vec2::new(row.min.x + 20.0, row.min.y + 10.0);
        assert!(tool.on_gesture(&mut ctx, &begin(from, false)).unwrap());
        let to = Vec2::new(from.x - 200.0, from.y + 60.0);
        let drag = Gesture::Drag {
            device: PointerDevice::Pen,
            point: point(to),
        };
        assert!(tool.on_gesture(&mut ctx, &drag).unwrap());
        assert!(tool.describe().unwrap().contains("moving=on"));
        let end = Gesture::DragEnd {
            device: PointerDevice::Pen,
            point: point(to),
        };
        assert!(tool.on_gesture(&mut ctx, &end).unwrap());
        // Nothing was scrubbed or keyed, and the HUD is where it was put.
        assert!(!ctx.scene.overriding());
        assert_eq!(ctx.session.history.undo_depth(), 0);
        assert!(tool
            .describe()
            .unwrap()
            .contains("offset=-200,60 moving=off"));
        // A scrub starts where the row now is.
        let moved = Vec2::new(row.max.x - 30.0 - 200.0, row.min.y + 10.0 + 60.0);
        assert!(tool.on_gesture(&mut ctx, &begin(moved, false)).unwrap());
        assert!(tool.describe().unwrap().contains("moving=off"));
        assert!(tool.on_gesture(&mut ctx, &Gesture::Cancel).unwrap());
        // Dragged past the pane's edge it stops there, and keeps no more.
        assert!(tool
            .on_gesture(&mut ctx, &begin(Vec2::new(to.x, to.y), false))
            .unwrap());
        let far = Gesture::DragEnd {
            device: PointerDevice::Pen,
            point: point(Vec2::new(to.x - 5000.0, to.y)),
        };
        assert!(tool.on_gesture(&mut ctx, &far).unwrap());
        let kept = MARGIN - home.min.x;
        assert!(tool
            .describe()
            .unwrap()
            .contains(&format!("offset={kept:.0},60")));
        assert!(tool.on_command(&mut ctx, "avar.home").unwrap());
        assert!(tool.describe().unwrap().contains("offset=0,0"));
    }

    #[test]
    fn the_pin_holds_the_hud_to_a_place_on_screen() {
        let (mut scene, mut session, hand) = hand();
        let home = panel(&mut scene, hand);
        let mut tool = tool();
        let mut view = view();
        let pin = centre(pin_rect(home));
        {
            let mut ctx = ToolContext {
                session: &mut session,
                scene: &mut scene,
                view: &view,
            };
            assert!(tool.describe().unwrap().contains("pinned=off"));
            assert!(tool.on_gesture(&mut ctx, &tap(pin)).unwrap());
            let at = format!("pinned={:.0},{:.0}", home.min.x, home.min.y);
            assert!(tool.describe().unwrap().contains(&at));
            assert_eq!(ctx.session.history.undo_depth(), 0);
        }
        // The control goes elsewhere on screen; the HUD does not.
        view.world.clear();
        {
            let mut ctx = ToolContext {
                session: &mut session,
                scene: &mut scene,
                view: &view,
            };
            // A drag from the pin moves the pinned place.
            assert!(tool.on_gesture(&mut ctx, &begin(pin, false)).unwrap());
            let to = Vec2::new(pin.x - 100.0, pin.y + 40.0);
            let end = Gesture::DragEnd {
                device: PointerDevice::Pen,
                point: point(to),
            };
            assert!(tool.on_gesture(&mut ctx, &end).unwrap());
            let at = format!("pinned={:.0},{:.0}", home.min.x - 100.0, home.min.y + 40.0);
            assert!(tool.describe().unwrap().contains(&at));
            // A tap on the pin where it now is frees it.
            assert!(tool.on_gesture(&mut ctx, &tap(to)).unwrap());
            assert!(tool.describe().unwrap().contains("pinned=off"));
        }
    }

    #[test]
    fn a_drag_off_the_hud_is_left_to_the_gizmo() {
        let (mut scene, mut session, _) = hand();
        let mut tool = tool();
        let view = view();
        let mut ctx = ToolContext {
            session: &mut session,
            scene: &mut scene,
            view: &view,
        };
        assert!(!tool
            .on_gesture(&mut ctx, &begin(Vec2::new(100.0, 100.0), false))
            .unwrap());
        let ids: Vec<&str> = crate::catalogue().iter().map(|t| t.info().id).collect();
        let at = |id| ids.iter().position(|i| *i == id).unwrap();
        assert!(at("avar") < at("gizmo"));
    }

    #[test]
    fn a_tap_on_a_value_types_one_in() {
        let (mut scene, mut session, hand) = hand();
        let panel = panel(&mut scene, hand);
        let ty = row_of(&mut scene, hand, "avars:ty");
        let attribute = scene.channels(hand)[ty].attribute;
        let order = row_of(&mut scene, hand, "avars:rotationOrder");
        let mut tool = tool();
        let view = view();
        let mut ctx = ToolContext {
            session: &mut session,
            scene: &mut scene,
            view: &view,
        };
        let config = value_rect(row_rect(panel, order));
        assert!(tool.on_gesture(&mut ctx, &tap(centre(config))).unwrap());
        assert!(!tool.wants_text());

        let value = value_rect(row_rect(panel, ty));
        assert!(tool.on_gesture(&mut ctx, &tap(centre(value))).unwrap());
        assert!(tool.wants_text());
        assert_eq!(ctx.session.history.undo_depth(), 0);
        tool.on_text(&mut ctx, &TextInput::Insert("soon".into()))
            .unwrap();
        tool.on_text(&mut ctx, &TextInput::Submit).unwrap();
        assert!(tool.wants_text());
        assert_eq!(ctx.session.history.undo_depth(), 0);

        tool.on_text(&mut ctx, &TextInput::Cancel).unwrap();
        assert!(!tool.wants_text());
        tool.on_gesture(&mut ctx, &tap(centre(value))).unwrap();
        tool.on_text(&mut ctx, &TextInput::Insert("12.5".into()))
            .unwrap();
        tool.on_text(&mut ctx, &TextInput::Submit).unwrap();
        assert!(!tool.wants_text());
        land(&mut ctx);
        assert_eq!(ctx.session.history.undo(), Some("Set ty on hand_ctl"));
        assert_eq!(ctx.scene.attribute_value(attribute), Some(vec![12.5]));
    }

    fn by(x: f32, y: f32) -> Beside {
        Beside {
            lead: Some(Vec2::new(x, y)),
            ..Beside::default()
        }
    }

    #[test]
    fn the_hud_keeps_off_the_handles_down_to_one_row() {
        // The least window, with the chip, the layers' header alone, the
        // edits' notch and the pucks where they are drawn there.
        let small = Rect::from_xywh(0.0, 0.0, 760.0, 427.0);
        let panels = [
            Rect::from_xywh(40.0, 45.0, 200.0, 44.0),
            Rect::from_xywh(16.0, 387.0, 300.0, 24.0),
            Rect::from_xywh(560.0, 16.0, 200.0, 44.0),
            Rect::from_xywh(515.0, 380.0, 240.0, 34.0),
        ];
        for y in (130..=300).step_by(10) {
            for x in (60..=700).step_by(10) {
                let beside = Beside {
                    reach: 116.0,
                    ..by(x as f32, y as f32)
                };
                let area = free_area(small, &panels, &beside, 14);
                let hud = placed_in(small, area, &beside, 14.min(room(area)));
                let handles = beside.handles(small).unwrap();
                for taken in panels.iter().chain([&handles]) {
                    assert!(!overlaps(&hud, taken), "{hud:?} on {taken:?} at {x},{y}");
                }
                assert!(hud.min.x >= 0.0 && hud.max.x <= 760.0);
                assert!(hud.min.y >= 0.0 && hud.max.y + PIN_HEIGHT <= 427.0);
            }
        }
        // Handles made larger push the HUD as far.
        let far = Beside {
            reach: 200.0,
            ..by(300.0, 300.0)
        };
        assert!(panel_rect(pane(), &far, 4).min.x >= 500.0);
    }

    #[test]
    fn the_hud_goes_where_the_other_panels_leave_room() {
        // Clear of its home, a panel changes nothing.
        let lead = by(600.0, 300.0);
        let corner = Rect::from_xywh(0.0, 600.0, 280.0, 200.0);
        assert_eq!(free_area(pane(), &[corner], &lead, 10), pane());

        // Over a lane docked along the bottom, with fewer rows if need be.
        let lane = Rect::from_xywh(0.0, 560.0, 1200.0, 240.0);
        let low = Vec2::new(600.0, 500.0);
        let area = free_area(pane(), &[lane], &by(low.x, low.y), 40);
        assert_eq!(area, Rect::from_xywh(0.0, 0.0, 1200.0, 560.0));
        let hud = placed_in(pane(), area, &by(low.x, low.y), room(area));
        assert!(!overlaps(&hud, &lane) && !hud.contains(low));

        // Beside or over the layers panel in a small window, whichever
        // shows it all.
        let small = Rect::from_xywh(0.0, 0.0, 700.0, 420.0);
        let layers = Rect::from_xywh(16.0, 200.0, 280.0, 204.0);
        let lead = by(620.0, 300.0);
        let area = free_area(small, &[layers], &lead, 12);
        let hud = placed_in(small, area, &lead, 12.min(room(area)));
        assert!(!overlaps(&hud, &layers));

        // Under a panel that covers the pane there is nowhere to go.
        assert_eq!(free_area(small, &[small], &lead, 12), small);
    }

    #[test]
    fn the_hud_shows_its_title_and_the_pickers_marks_in_a_small_window() {
        let (mut scene, mut session, _) = hand();
        let prims = ["/Rig/Arm_L/hand_ctl", "/Rig/Root_ctl"].map(|p| scene.path_id(p).unwrap());
        session.selection.apply(SelectMode::Replace, &prims);
        let mut tool = AvarHud::default();
        let mut view = view();
        view.rect = Rect::from_xywh(0.0, 26.0, 760.0, 396.0);
        let mut viewport = Viewport::new(Box::new(NullRenderer::new(760, 520)), 760, 520);
        let mut ctx = ToolContext {
            session: &mut session,
            scene: &mut scene,
            view: &view,
        };
        tool.draw(&mut ctx, &mut viewport).unwrap();
        // A mark where it would be moves it.
        let home = tool.shown_at;
        let marks = picker::marks_at(&[Vec2::new(home.min.x + 20.0, home.min.y + 20.0)]);
        viewport.claims = marks.clone();
        tool.draw(&mut ctx, &mut viewport).unwrap();
        let hud = tool.shown_at;
        let (title, _) = tool.count_tab(hud).unwrap();
        assert!(!overlaps(&hud, &marks[0]) && !overlaps(&title, &marks[0]));
        // Panels leave it no more than a strip at the top of the pane: the
        // title is in the pane too, and where there is no place clear of the
        // marks the panels come first.
        let floor = Rect::from_xywh(0.0, 126.0, 760.0, 296.0);
        let everywhere: Vec<Vec2> = (0..76).map(|n| Vec2::new(n as f32 * 10.0, 76.0)).collect();
        for marks in [vec![], picker::marks_at(&everywhere)] {
            viewport.claims = marks;
            viewport.claims.push(floor);
            tool.draw(&mut ctx, &mut viewport).unwrap();
            let hud = tool.shown_at;
            let (title, _) = tool.count_tab(hud).unwrap();
            assert!(title.min.y >= view.rect.min.y, "{title:?}");
            assert!(!overlaps(&hud, &floor), "{hud:?}");
        }
    }

    #[test]
    fn the_hud_keeps_off_a_docked_lane_wherever_it_was_put() {
        let (mut scene, mut session, _) = hand();
        let mut tool = AvarHud::default();
        let view = view();
        let mut viewport = Viewport::new(Box::new(NullRenderer::new(1280, 800)), 1280, 800);
        let lane = Rect::from_xywh(0.0, 560.0, 1200.0, 240.0);
        let mut ctx = ToolContext {
            session: &mut session,
            scene: &mut scene,
            view: &view,
        };
        tool.pinned = Some(Vec2::new(40.0, 700.0));
        tool.draw(&mut ctx, &mut viewport).unwrap();
        let free = tool.shown_at;
        assert!(free.max.y > lane.min.y);
        viewport.claims = vec![lane];
        tool.draw(&mut ctx, &mut viewport).unwrap();
        assert!(!overlaps(&tool.shown_at, &lane));
        // The place it was put is kept for when the lane has gone.
        viewport.claims.clear();
        tool.draw(&mut ctx, &mut viewport).unwrap();
        assert_eq!(tool.shown_at, free);
    }

    #[test]
    fn a_typed_value_lands_when_the_field_is_left_and_tab_goes_on() {
        let (mut scene, mut session, hand) = hand();
        let panel = panel(&mut scene, hand);
        let ty = row_of(&mut scene, hand, "avars:ty");
        let attribute = scene.channels(hand)[ty].attribute;
        let next = scene.channels(hand)[ty + 1].attribute;
        let value = centre(value_rect(row_rect(panel, ty)));
        let mut tool = tool();
        let view = view();
        let mut viewport = Viewport::new(Box::new(NullRenderer::new(1280, 800)), 1280, 800);
        let mut ctx = ToolContext {
            session: &mut session,
            scene: &mut scene,
            view: &view,
        };
        let typed = |text: &str| TextInput::Insert(text.into());
        tool.draw(&mut ctx, &mut viewport).unwrap();

        // A press on nothing.
        tool.on_gesture(&mut ctx, &tap(value)).unwrap();
        tool.on_text(&mut ctx, &typed("3")).unwrap();
        tool.blur(view.rect, Vec2::new(5.0, 5.0));
        tool.draw(&mut ctx, &mut viewport).unwrap();
        assert!(!tool.wants_text());
        land(&mut ctx);
        assert_eq!(ctx.scene.attribute_value(attribute), Some(vec![3.0]));

        // Left as it was, it sets nothing; nor does one that is no number,
        // which says so.
        tool.on_gesture(&mut ctx, &tap(value)).unwrap();
        tool.blur(view.rect, Vec2::new(5.0, 5.0));
        tool.draw(&mut ctx, &mut viewport).unwrap();
        assert_eq!(ctx.session.history.undo_depth(), 1);
        tool.on_gesture(&mut ctx, &tap(value)).unwrap();
        tool.on_text(&mut ctx, &typed("soon")).unwrap();
        tool.blur(view.rect, Vec2::new(5.0, 5.0));
        tool.draw(&mut ctx, &mut viewport).unwrap();
        assert!(!tool.wants_text());
        assert!(ctx.session.said.take().unwrap().starts_with("ty not set"));

        // Tab sets it and opens the next row.
        tool.on_gesture(&mut ctx, &tap(value)).unwrap();
        tool.on_text(&mut ctx, &typed("4")).unwrap();
        tool.on_text(&mut ctx, &TextInput::Complete).unwrap();
        assert!(tool.wants_text());
        land(&mut ctx);
        assert_eq!(ctx.scene.attribute_value(attribute), Some(vec![4.0]));
        // Shift+Tab goes back to the row before.
        tool.on_text(&mut ctx, &TextInput::Previous).unwrap();
        tool.on_text(&mut ctx, &typed("6")).unwrap();
        tool.on_text(&mut ctx, &TextInput::Complete).unwrap();
        land(&mut ctx);
        tool.on_text(&mut ctx, &typed("5")).unwrap();
        // Another control picked: the value is still the first one's.
        ctx.session.selection.apply(SelectMode::Replace, &[]);
        tool.draw(&mut ctx, &mut viewport).unwrap();
        land(&mut ctx);
        assert_eq!(ctx.scene.attribute_value(attribute), Some(vec![6.0]));
        assert_eq!(ctx.scene.attribute_value(next), Some(vec![5.0]));
    }

    #[test]
    fn the_hud_keeps_clear_of_a_groups_gizmo() {
        let of = |lead: Vec2, gizmo: Vec2| Beside {
            middle: Some(gizmo),
            ..by(lead.x, lead.y)
        };
        let lead = Vec2::new(300.0, 300.0);
        let gizmo = Vec2::new(460.0, 300.0);
        let rect = panel_rect(pane(), &of(lead, gizmo), 4);
        assert!(rect.min.x >= gizmo.x + GAP - 1.0);
        // No room on the right: to the left of both.
        let lead = Vec2::new(1100.0, 300.0);
        let gizmo = Vec2::new(900.0, 300.0);
        let rect = panel_rect(pane(), &of(lead, gizmo), 4);
        assert!(rect.max.x <= gizmo.x - GAP + 1.0);
    }

    #[test]
    fn reset_writes_rest_values_as_one_step() {
        let (mut scene, mut session, hand) = hand();
        let mut tool = tool();
        let channels = scene.channels(hand);
        let tx = channels.iter().find(|c| c.name == "avars:tx").unwrap();
        let sx = channels.iter().find(|c| c.name == "avars:sx").unwrap();
        write(
            &mut scene,
            &mut session,
            &[(tx.attribute, 3.0), (sx.attribute, 2.0)],
            "Pose".into(),
        );
        let view = view();
        let mut ctx = ToolContext {
            session: &mut session,
            scene: &mut scene,
            view: &view,
        };
        land(&mut ctx);
        assert!(tool.on_command(&mut ctx, "avar.reset").unwrap());
        land(&mut ctx);
        assert_eq!(ctx.session.history.undo(), Some("Reset hand_ctl to rest"));
        assert_eq!(ctx.scene.attribute_value(tx.attribute), Some(vec![0.0]));
        assert_eq!(ctx.scene.attribute_value(sx.attribute), Some(vec![1.0]));
        let depth = ctx.session.history.undo_depth();
        tool.on_command(&mut ctx, "avar.reset").unwrap();
        assert!(ctx.session.outbox.is_empty());
        assert_eq!(ctx.session.history.undo_depth(), depth);
    }

    /// The hand, the lead, with the root control selected before it.
    fn two() -> (NullScene, Session, PathId, PathId) {
        let (mut scene, mut session, hand) = hand();
        let root = scene.path_id("/Rig/Root_ctl").unwrap();
        session.selection.apply(SelectMode::Replace, &[root, hand]);
        (scene, session, hand, root)
    }

    fn attribute(scene: &mut NullScene, prim: PathId, name: &str) -> PathId {
        let channels = scene.channels(prim);
        channels.iter().find(|c| c.name == name).unwrap().attribute
    }

    #[test]
    fn an_edit_goes_to_every_selected_control_as_one_step() {
        let (mut scene, mut session, hand, root) = two();
        let rows = panel(&mut scene, hand);
        let ty = row_of(&mut scene, hand, "avars:ty");
        let both = [hand, root].map(|p| attribute(&mut scene, p, "avars:ty"));
        let before = both.map(|id| scene.attribute_value(id));
        let row = row_rect(rows, ty);
        let mut tool = AvarHud::default();
        let view = view();
        let mut viewport = Viewport::new(Box::new(NullRenderer::new(1200, 800)), 1200, 800);
        let mut ctx = ToolContext {
            session: &mut session,
            scene: &mut scene,
            view: &view,
        };
        tool.draw(&mut ctx, &mut viewport).unwrap();
        let (tab, text) = tool.count_tab(tool.shown_at).unwrap();
        assert_eq!(text, "2 controls, edited together");
        assert!(viewport.claims.contains(&tab));

        // A scrub previews on both, and keys both on release.
        let start = Vec2::new(bar_rect(row).min.x, centre(row).y);
        tool.on_gesture(&mut ctx, &begin(start, false)).unwrap();
        let to = point(Vec2::new(start.x + 30.0, start.y));
        let device = PointerDevice::Pen;
        tool.on_gesture(&mut ctx, &Gesture::Drag { device, point: to })
            .unwrap();
        let shown = ctx.scene.attribute_value(both[0]).unwrap();
        assert!(shown[0] > 0.0);
        assert_eq!(ctx.scene.attribute_value(both[1]).unwrap(), shown);
        let end = Gesture::DragEnd { device, point: to };
        tool.on_gesture(&mut ctx, &end).unwrap();
        land(&mut ctx);
        assert_eq!(ctx.session.history.undo_depth(), 1);
        assert_eq!(ctx.session.history.undo(), Some("Set ty on 2 controls"));
        ctx.scene.undo().unwrap();
        assert_eq!(both.map(|id| ctx.scene.attribute_value(id)), before);

        // So does a typed value, whatever is picked to close the field.
        let value = centre(value_rect(row));
        tool.on_gesture(&mut ctx, &tap(value)).unwrap();
        tool.on_text(&mut ctx, &TextInput::Insert("7".into()))
            .unwrap();
        ctx.session.selection.apply(SelectMode::Replace, &[]);
        tool.draw(&mut ctx, &mut viewport).unwrap();
        land(&mut ctx);
        for id in both {
            assert_eq!(ctx.scene.attribute_value(id), Some(vec![7.0]));
        }

        // Enter on the lead's own value gives it to the other.
        ctx.session
            .selection
            .apply(SelectMode::Replace, &[root, hand]);
        write(ctx.scene, ctx.session, &[(both[1], 1.0)], "Pose".into());
        land(&mut ctx);
        tool.on_gesture(&mut ctx, &tap(value)).unwrap();
        tool.on_text(&mut ctx, &TextInput::Submit).unwrap();
        land(&mut ctx);
        assert_eq!(ctx.scene.attribute_value(both[1]), Some(vec![7.0]));
    }

    #[test]
    fn a_double_tap_on_a_name_resets_that_channel_alone() {
        let (mut scene, mut session, hand, root) = two();
        let rows = panel(&mut scene, hand);
        let sx = row_of(&mut scene, hand, "avars:sx");
        let ids = [hand, root].map(|p| attribute(&mut scene, p, "avars:sx"));
        let tx = attribute(&mut scene, hand, "avars:tx");
        let pose = [(ids[0], 2.0), (ids[1], 3.0), (tx, 4.0)];
        write(&mut scene, &mut session, &pose, "Pose".into());
        let row = row_rect(rows, sx);
        let name = Vec2::new(row.min.x + 20.0, centre(row).y);
        let mut tool = tool();
        let view = view();
        let mut ctx = ToolContext {
            session: &mut session,
            scene: &mut scene,
            view: &view,
        };
        land(&mut ctx);
        tool.on_gesture(&mut ctx, &tap(name)).unwrap();
        assert_eq!(ctx.scene.attribute_value(ids[0]), Some(vec![2.0]));
        tool.on_gesture(&mut ctx, &tap(name)).unwrap();
        land(&mut ctx);
        for id in ids {
            assert_eq!(ctx.scene.attribute_value(id), Some(vec![1.0]));
        }
        assert_eq!(ctx.scene.attribute_value(tx), Some(vec![4.0]));
        assert_eq!(ctx.session.history.undo(), Some("Reset sx on 2 controls"));
        // Another pair says there is nothing to do.
        tool.on_gesture(&mut ctx, &tap(name)).unwrap();
        tool.on_gesture(&mut ctx, &tap(name)).unwrap();
        assert!(ctx.session.said.take().unwrap().contains("rest value"));
    }
}
