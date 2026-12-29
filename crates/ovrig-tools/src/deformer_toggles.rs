//! Deformer toggles.
//!
//! Turns deformers off one at a time to find which one breaks a mesh,
//! without editing the asset. A deformer is a mover that writes a prim's
//! points; movers that only drive scalars or matrices are rig plumbing and
//! are not listed. Every toggle is an `inputs:enabled` opinion in the
//! session layer: nothing on disk changes and it is not an undo step.
//!
//! In the Rig: Rig workspace, selecting a mesh or one of its deformers
//! opens a card at the left of the viewport, clear of the shape editor and
//! the exec stack on the right, that lists the mesh's deformers in the order
//! they run. It is the list the studio has for joints and shapes: the eye at
//! the right of a row turns that deformer on or off, the circle at the left
//! takes it in hand, and a slide down either does the same to every row it
//! passes. A tap on the row takes it alone; Shift takes all between, Ctrl one
//! more. A right press or a hold opens the wheel on what is in hand: turn it
//! off, turn the others off, which is the gesture the bisect is really made
//! of, select it, paint its weights. The eye of a row in hand turns all that
//! are. A dot after a name says the session holds that toggle, and one of the
//! filters shows those alone. The marking menu carries the acts on the whole
//! mesh: all on, all off, invert, and reset every toggle on the stage back to
//! what the asset says, so a deformer the asset ships off stays off.
//!
//! A session toggle is easy to forget, so while any is held, the Rig: Rig
//! and Animate workspaces show a badge counting them, and their marking
//! menu offers the reset.
//!
//! Replaces: deformerTogglesUI.

use crate::operators::{caps_of, tool_rows};
use crate::studio::many::{taken, Take};
use crate::{Tool, ToolContext, ToolInfo};
use ovrig_core::{Panel, SelectMode, Session, Switch};
use ovrig_input::{Gesture, TextInput};
use ovrig_overlay::studio::{
    Answer, Held, List, ListEvent, ListRow, ListState, Stage, Switch as RowSwitch, Touch,
};
use ovrig_overlay::{
    layers, theme, Anchor, Filter, Hud, Icon, MarkingMenu, MenuContent, MenuItem, MenuRow,
    TextField, TextOutcome,
};
use ovrig_scene::Scene;
use ovrig_types::{Deformer, Error, PathId, PointerDevice, Rect, Result, Status, Vec2};
use ovrig_viewport::Viewport;

/// The tool's catalogue entry.
pub const INFO: ToolInfo = ToolInfo {
    id: "deformer_toggles",
    name: "Deformer toggles",
    workspaces: &["rig.rig", "animate"],
    surface: "List of the selected mesh's deformers drawn in the viewport, with a wheel on those in hand; marking menu",
    milestone: 3,
    replaces: "deformerTogglesUI",
};

/// The workspace that shows the panel.
const PANEL_WORKSPACE: &str = "rig.rig";
/// The command that puts the panel away and brings it back.
const PANEL_COMMAND: &str = "deformer_toggles.panel";
/// What a wheel and its words take to either side.
const WHEEL: f32 = 190.0;
/// The filters, and what a command calls them.
const FILTERS: [&str; 4] = ["All", "Off", "In hand", "Changed"];
const WORDS: [&str; 4] = ["all", "off", "chosen", "changed"];

/// The tool.
pub fn tool() -> Box<dyn Tool> {
    Box::new(DeformerToggles::default())
}

/// An act on the focused mesh's deformers, or on the stage's toggles.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    /// Turn one deformer, by its index in the scene's list, on or off.
    Toggle(usize),
    /// Keep one deformer on and turn every other on its mesh off.
    Solo(usize),
    /// Turn every deformer on the mesh on.
    AllOn,
    /// Turn every deformer on the mesh off.
    AllOff,
    /// Turn every deformer on the mesh the other way.
    Invert,
    /// Clear every toggle the session holds, on any mesh.
    Reset,
}

impl Act {
    const NAMED: [(Act, &'static str); 4] = [
        (Act::AllOn, "All on"),
        (Act::AllOff, "All off"),
        (Act::Invert, "Invert"),
        (Act::Reset, "Reset"),
    ];

    /// The marking-menu command for the act.
    pub fn command(self) -> String {
        match self {
            Act::Toggle(i) => format!("deformer_toggles.toggle.{i}"),
            Act::Solo(i) => format!("deformer_toggles.solo.{i}"),
            Act::AllOn => "deformer_toggles.all_on".into(),
            Act::AllOff => "deformer_toggles.all_off".into(),
            Act::Invert => "deformer_toggles.invert".into(),
            Act::Reset => "deformer_toggles.reset".into(),
        }
    }

    /// The act a marking-menu command names.
    pub fn parse(command: &str) -> Option<Act> {
        let rest = command.strip_prefix("deformer_toggles.")?;
        let index = |text: &str| text.parse::<usize>().ok();
        match rest {
            "all_on" => Some(Act::AllOn),
            "all_off" => Some(Act::AllOff),
            "invert" => Some(Act::Invert),
            "reset" => Some(Act::Reset),
            _ => {
                let (act, i) = rest.split_once('.')?;
                match act {
                    "toggle" => index(i).map(Act::Toggle),
                    "solo" => index(i).map(Act::Solo),
                    _ => None,
                }
            }
        }
    }

    fn label(self) -> &'static str {
        Act::NAMED
            .iter()
            .find(|(a, _)| *a == self)
            .map(|(_, label)| *label)
            .unwrap_or("")
    }
}

/// The mesh the selection is about: the lead itself when it is a deformed
/// mesh, or the mesh a selected deformer writes.
pub fn focus(deformers: &[Deformer], lead: Option<PathId>) -> Option<PathId> {
    let lead = lead?;
    deformers
        .iter()
        .find(|d| d.mesh == lead || d.mover == lead)
        .map(|d| d.mesh)
}

/// The toggles an act writes, on the deformers of `mesh`. Reset writes
/// none: it clears instead.
pub fn toggles(deformers: &[Deformer], mesh: PathId, act: Act) -> Vec<(PathId, bool)> {
    let on_mesh = || deformers.iter().filter(move |d| d.mesh == mesh);
    match act {
        Act::Toggle(i) => deformers
            .get(i)
            .map(|d| vec![(d.mover, !d.enabled)])
            .unwrap_or_default(),
        Act::Solo(i) => match deformers.get(i) {
            Some(keep) => deformers
                .iter()
                .filter(|d| d.mesh == keep.mesh)
                .map(|d| (d.mover, d.mover == keep.mover))
                .collect(),
            None => Vec::new(),
        },
        Act::AllOn => on_mesh().map(|d| (d.mover, true)).collect(),
        Act::AllOff => on_mesh().map(|d| (d.mover, false)).collect(),
        Act::Invert => on_mesh().map(|d| (d.mover, !d.enabled)).collect(),
        Act::Reset => Vec::new(),
    }
}

/// Asks for an act. Toggles go to the session layer, so nothing here is an
/// undo step. The rig is posed again with them away from the thread that
/// draws; [`asked`] shows them until then.
pub fn act(session: &mut Session, deformers: &[Deformer], mesh: PathId, act: Act) {
    if act == Act::Reset {
        session.switch("Reset deformers", Switch::ResetDeformers);
        return;
    }
    let toggles = toggles(deformers, mesh, act);
    if !toggles.is_empty() {
        session.switch("Turn deformers on or off", Switch::Deformers(toggles));
    }
}

/// Shows the deformers as they were asked to be, before the stage has it.
pub fn asked(deformers: &mut [Deformer], session: &Session) {
    if session.switches().is_empty() {
        return;
    }
    for deformer in deformers {
        if let Some(on) = session.switched(deformer.mover) {
            deformer.enabled = on;
            deformer.toggled = true;
        }
    }
}

/// The last part of a path.
fn leaf(text: &str) -> &str {
    text.rsplit('/').next().unwrap_or(text)
}

/// A mover type without the schema's prefix and suffix: `RigExecWireMover`
/// reads `Wire`.
pub fn short_type(type_name: &str) -> &str {
    let name = type_name.strip_prefix("RigExec").unwrap_or(type_name);
    match name.strip_suffix("Mover") {
        Some(short) if !short.is_empty() => short,
        _ => name,
    }
}

/// The indices, in the scene's list, of `mesh`'s deformers.
pub fn rows(deformers: &[Deformer], mesh: PathId) -> Vec<usize> {
    (0..deformers.len())
        .filter(|&i| deformers[i].mesh == mesh)
        .collect()
}

/// The indices of a mesh's deformers in the order they run; one that is not
/// run comes last.
fn in_order(deformers: &[Deformer], mesh: PathId) -> Vec<usize> {
    crate::operators::in_order(deformers, mesh)
}

/// What the card's rows were made of.
#[derive(Clone, Debug, Default, PartialEq)]
struct Made {
    of: Vec<Deformer>,
    mesh: Option<PathId>,
    hand: Vec<PathId>,
    filter: usize,
    find: Filter,
}

/// The tool. The stage's deformers are read every frame either workspace
/// shows, since any edit or a toggle from elsewhere can change them, and
/// after the tool's own acts.
struct DeformerToggles {
    deformers: Vec<Deformer>,
    names: Vec<String>,
    paths: Vec<String>,
    /// The movers the names and the paths are of.
    named: Vec<PathId>,
    mesh: Option<PathId>,
    workspace: String,
    card: List,
    rows: Vec<ListRow>,
    made: Option<Made>,
    /// The deformers in hand; the first leads.
    hand: Vec<PathId>,
    filter: usize,
    find: Option<TextField>,
    /// The keyboard is that field's.
    typing: bool,
    /// The row last taken, that a range goes from.
    anchor: Option<PathId>,
    /// What each contact on the card last did.
    touched: Vec<Touch>,
    clock: Option<f64>,
    /// A mouse was last over the pane, and its rows are lower.
    fine: bool,
    /// Where the wheel is to open.
    wheel: Option<Vec2>,
    /// Whether one deformer in hand has weights to paint, and its tools.
    tools: Vec<MenuRow>,
    /// The wheel that is open is the card's own.
    acting: bool,
    /// The panel is put away; the toggles still run from the menu.
    hidden: bool,
    /// The time and the rest that the last frame was drawn at.
    time: Option<u64>,
    stamp: Option<Stamp>,
}

impl Default for DeformerToggles {
    fn default() -> DeformerToggles {
        DeformerToggles {
            deformers: Vec::new(),
            names: Vec::new(),
            paths: Vec::new(),
            named: Vec::new(),
            mesh: None,
            workspace: String::new(),
            card: List::alone(),
            rows: Vec::new(),
            made: None,
            hand: Vec::new(),
            filter: 0,
            find: None,
            typing: false,
            anchor: None,
            touched: Vec::new(),
            clock: None,
            fine: false,
            wheel: None,
            tools: Vec::new(),
            acting: false,
            hidden: false,
            time: None,
            stamp: None,
        }
    }
}

/// What the deformers go by, but for the time.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Stamp {
    counts: [u64; 4],
    landing: bool,
    lead: Option<PathId>,
    listed: bool,
}

impl Stamp {
    fn of(ctx: &ToolContext<'_>) -> Stamp {
        let session = &ctx.session;
        Stamp {
            counts: [
                ctx.scene.authored(),
                session.structure_epoch,
                session.history.changes(),
                session.switches().len() as u64,
            ],
            landing: session.landing,
            lead: session.selection.lead(),
            listed: session.workspace == PANEL_WORKSPACE,
        }
    }
}

/// How the card is told the pane: it is up whenever there is a mesh.
fn stage(pane: Rect) -> Stage {
    Stage {
        pane,
        dock: Default::default(),
        open: true,
        menu: false,
        stroke: None,
        calm: false,
    }
}

impl DeformerToggles {
    fn refresh(&mut self, scene: &mut dyn Scene, session: &Session) {
        if self.workspace != session.workspace {
            self.workspace = session.workspace.to_string();
        }
        self.deformers = scene.deformers();
        asked(&mut self.deformers, session);
        let movers = || self.deformers.iter().map(|d| d.mover);
        if !movers().eq(self.named.iter().copied()) {
            self.named = movers().collect();
            let path = |mover: &PathId| scene.path_text(*mover).unwrap_or_default();
            self.paths = self.named.iter().map(path).collect();
            self.names = self.paths.iter().map(|p| leaf(p).to_string()).collect();
            self.made = None;
        }
        let mesh = if session.workspace == PANEL_WORKSPACE {
            focus(&self.deformers, session.selection.lead())
        } else {
            None
        };
        if mesh != self.mesh {
            // Another mesh's list starts at its top, with nothing in hand.
            self.card.to_top();
            self.hand.clear();
            self.anchor = None;
            self.find = None;
            self.typing = false;
        }
        self.mesh = mesh;
        let there = |mover: &PathId| {
            let its = |d: &Deformer| d.mover == *mover && Some(d.mesh) == mesh;
            self.deformers.iter().any(its)
        };
        self.hand.retain(there);
        self.make_rows();
    }

    /// Makes the card's rows again when something they show is another.
    fn make_rows(&mut self) {
        let every = Filter::default();
        let find = self.find.as_ref().map_or(&every, TextField::filter);
        let same = self.made.as_ref().is_some_and(|made| {
            made.of == self.deformers
                && made.mesh == self.mesh
                && made.hand == self.hand
                && made.filter == self.filter
                && made.find == *find
        });
        // Under a slide the rows stay where they are.
        let still = self.card.sweeps() && self.made.is_some();
        if same {
            return;
        }
        let made = Made {
            of: self.deformers.clone(),
            mesh: self.mesh,
            hand: self.hand.clone(),
            filter: self.filter,
            find: find.clone(),
        };
        let filter = if find.is_empty() { self.filter } else { 0 };
        let order = self.mesh.map(|mesh| in_order(&self.deformers, mesh));
        let kept: Vec<u64> = if still {
            self.rows.iter().map(|row| row.key).collect()
        } else {
            Vec::new()
        };
        let row = |i: usize| {
            let d = &self.deformers[i];
            let held = self.hand.contains(&d.mover);
            let shows = match filter {
                _ if still => kept.contains(&d.mover.0),
                1 => !d.enabled,
                2 => held,
                3 => d.toggled,
                _ => find.keeps(&self.names[i], &self.paths[i]),
            };
            shows.then(|| ListRow {
                key: d.mover.0,
                name: self.names[i].clone(),
                hue: theme::ACTIVE,
                held: if held { Held::Yes } else { Held::No },
                leads: self.hand.first() == Some(&d.mover),
                share: 0.0,
                kind: short_type(&d.type_name).to_string(),
                marked: d.toggled,
                switch: Some(RowSwitch::Eye(d.enabled)),
                group: None,
                inside: false,
            })
        };
        self.rows = order.into_iter().flatten().filter_map(row).collect();
        self.made = Some(made);
    }

    fn list(&self) -> ListState<'_> {
        let all = self.deformers.iter().filter(|d| Some(d.mesh) == self.mesh);
        ListState {
            title: "Deformers",
            count: (self.hand.len(), all.count()),
            filters: &FILTERS,
            filter: self.filter,
            find: self.find.as_ref().map(|find| (find, self.typing)),
            rows: &self.rows,
            empty: match self.filter {
                _ if self.find.is_some() => "Nothing has that in its name",
                1 => "Every one is on",
                2 => "Nothing is in hand",
                3 => "Every one is as the asset has it",
                _ => "The mesh has none",
            },
        }
    }

    /// Whether the card is up: a brush of the studio's has the place.
    fn shows(&self, session: &Session) -> bool {
        session.workspace == PANEL_WORKSPACE
            && !self.hidden
            && self.mesh.is_some()
            && session.mesh_panel != crate::studio::INFO.id
    }

    fn held(&self) -> usize {
        self.deformers.iter().filter(|d| d.toggled).count()
    }

    fn on(&self, mover: PathId) -> Option<&Deformer> {
        self.deformers.iter().find(|d| d.mover == mover)
    }

    /// What is in hand, by name or number.
    fn called(&self) -> String {
        match self.hand.as_slice() {
            [one] => {
                let at = self.named.iter().position(|mover| mover == one);
                at.map(|n| self.names[n].clone()).unwrap_or_default()
            }
            some => format!("{} deformers", some.len()),
        }
    }

    fn run(&mut self, ctx: &mut ToolContext<'_>, chosen: Act) -> Result<()> {
        match self.mesh {
            Some(mesh) => act(ctx.session, &self.deformers, mesh, chosen),
            None if chosen == Act::Reset => ctx
                .session
                .switch("Reset deformers", Switch::ResetDeformers),
            None => {}
        }
        self.refresh(ctx.scene, ctx.session);
        Ok(())
    }

    /// Turns those that `which` says on or off, but for any that are so.
    fn turn(
        &mut self,
        ctx: &mut ToolContext<'_>,
        on: bool,
        which: impl Fn(&Deformer) -> bool,
    ) -> Vec<(PathId, bool)> {
        let of = |d: &&Deformer| Some(d.mesh) == self.mesh && d.enabled != on && which(d);
        let turned: Vec<_> = self.deformers.iter().filter(of).collect();
        let turned: Vec<(PathId, bool)> = turned.into_iter().map(|d| (d.mover, on)).collect();
        if !turned.is_empty() {
            let switch = Switch::Deformers(turned.clone());
            ctx.session.switch("Turn deformers on or off", switch);
        }
        turned
    }

    /// An act on what is in hand.
    fn act_hand(&mut self, ctx: &mut ToolContext<'_>, what: &str) -> Result<bool> {
        if self.hand.is_empty() {
            return Err(Error::new(Status::NotFound, "no deformer is in hand"));
        }
        let hand = self.hand.clone();
        match what {
            "on" | "off" => {
                self.turn(ctx, what == "on", |d| hand.contains(&d.mover));
            }
            // What is left on is what one wants to see.
            "alone" => {
                let mesh = self.mesh;
                let turned: Vec<(PathId, bool)> = (self.deformers.iter())
                    .filter(|d| Some(d.mesh) == mesh)
                    .map(|d| (d.mover, hand.contains(&d.mover)))
                    .collect();
                let switch = Switch::Deformers(turned);
                ctx.session.switch("Turn deformers on or off", switch);
            }
            "others_on" => {
                self.turn(ctx, true, |d| !hand.contains(&d.mover));
            }
            "select" => ctx.session.selection.apply(SelectMode::Replace, &hand),
            _ => return Ok(false),
        }
        self.refresh(ctx.scene, ctx.session);
        Ok(true)
    }

    fn take(&mut self, movers: &[PathId], take: Take) {
        self.hand = taken(&self.hand, movers, take);
        self.make_rows();
    }

    /// A row was clicked: Shift takes all from the last, Ctrl one more.
    fn click(&mut self, ctx: &ToolContext<'_>, key: PathId) {
        let keys = ctx.session.modifiers;
        let place = |mover: PathId| self.rows.iter().position(|row| row.key == mover.0);
        let range = self.anchor.and_then(place).zip(place(key));
        if let Some((from, to)) = range.filter(|_| keys.shift) {
            let between = self.rows[from.min(to)..=from.max(to)].iter();
            let mut movers: Vec<PathId> = between.map(|row| PathId(row.key)).collect();
            if to > from {
                movers.reverse();
            }
            return self.take(&movers, Take::Only);
        }
        self.take(&[key], if keys.ctrl { Take::Toggle } else { Take::Only });
        self.anchor = Some(key);
    }

    fn did(&mut self, ctx: &mut ToolContext<'_>, event: ListEvent) {
        match event {
            ListEvent::Filter(n) => {
                self.filter = n;
                self.card.to_top();
            }
            ListEvent::Find(on) => {
                self.typing = on;
                if !on {
                    self.find = None;
                } else if self.find.is_none() {
                    self.find = Some(TextField::for_filter("Find by name"));
                    self.card.to_top();
                }
            }
            ListEvent::Only(key) => self.click(ctx, PathId(key)),
            ListEvent::Take(key, on) => {
                self.take(&[PathId(key)], if on { Take::Add } else { Take::Drop });
                self.anchor = Some(PathId(key));
            }
            ListEvent::Switch(key, on) => {
                // One in hand turns all that are.
                let hand = self.hand.clone();
                let of = |mover: PathId| match hand.contains(&PathId(key)) {
                    true => hand.contains(&mover),
                    false => mover.0 == key,
                };
                self.turn(ctx, on, |d| of(d.mover));
                asked(&mut self.deformers, ctx.session);
            }
            ListEvent::Fold(_) => {}
            ListEvent::Act(key) => {
                self.aim(ctx, PathId(key));
                self.wheel = self.touched.last().map(|t| t.at);
            }
        }
        self.make_rows();
    }

    /// Has a row in hand to be acted on, if it is not among what is.
    fn aim(&mut self, ctx: &mut ToolContext<'_>, mover: PathId) {
        if !self.hand.contains(&mover) {
            self.take(&[mover], Take::Only);
        }
        self.tools.clear();
        if let [one] = self.hand[..] {
            if let Some(i) = self.deformers.iter().position(|d| d.mover == one) {
                let types = ctx.scene.operator_types();
                let caps = caps_of(&types, &self.deformers[i].type_name);
                self.tools = tool_rows(caps, i);
            }
        }
    }

    /// The wheel on what is in hand.
    fn content(&self) -> MenuContent {
        let hand = |id: &str, label: &str, icon: Icon| {
            MenuItem::new(&format!("deformer_toggles.hand.{id}"), label).with_icon(icon)
        };
        let on = |mover: &PathId| self.on(*mover).is_some_and(|d| d.enabled);
        let turn = if self.hand.iter().any(on) {
            hand("off", "Turn off", Icon::Eye)
        } else {
            hand("on", "Turn on", Icon::Eye)
        };
        let weights = self.tools.iter().find(|row| row.id.starts_with("weights."));
        let paint = match weights {
            Some(row) => MenuItem::new(&row.id, "Weights").with_icon(Icon::Brush),
            None => {
                let why = match self.hand.len() {
                    1 => "It takes no weights",
                    _ => "One at a time",
                };
                let item = MenuItem::new("weights.open", "Weights").with_icon(Icon::Brush);
                item.refusing(why)
            }
        };
        let whole =
            |act: Act, icon: Icon| MenuItem::new(&act.command(), act.label()).with_icon(icon);
        let items = vec![
            hand("others_on", "Others on", Icon::AllJoints),
            whole(Act::AllOn, Icon::Eye),
            paint,
            whole(Act::Invert, Icon::Mirror),
            hand("alone", "Only these", Icon::OneJoint),
            whole(Act::Reset, Icon::Undo),
            turn,
            hand("select", "Select", Icon::Select),
        ];
        let mut rows = vec![MenuRow::header(&self.called())];
        let mut tools = self.tools.clone();
        for row in &mut tools {
            row.sub = false;
        }
        rows.append(&mut tools);
        rows.push(MenuRow::new(&Act::AllOff.command(), "All off").with_icon(Icon::Eye));
        MenuContent { items, rows }
    }

    fn own_wheel(&mut self, at: Vec2, device: PointerDevice, pane: Rect) -> MarkingMenu {
        let content = self.content();
        let mut menu = MarkingMenu::open(content.items, at).sized_for(device);
        menu.set_rows(content.rows);
        menu.list_when_pinned = true;
        menu.bounds = Some(pane);
        menu.title = self.called();
        self.acting = true;
        menu
    }

    /// A contact on the card.
    fn touch(&mut self, ctx: &mut ToolContext<'_>, gesture: &Gesture) -> bool {
        let (pane, time) = (ctx.view.rect, self.clock.unwrap_or(0.0));
        let (stage, floor) = (stage(pane), List::floor(pane));
        let mut did = Vec::new();
        let list = self.list();
        // The card is taken out while its rows are read.
        let mut card = self.card.clone();
        let mut touched = self.touched.clone();
        let answer = match *gesture {
            Gesture::Press {
                contact,
                position,
                device,
            } => {
                let touch = Touch {
                    contact: (device, contact),
                    at: position,
                    time,
                };
                touched.retain(|t| t.contact != touch.contact);
                touched.push(touch);
                card.press(touch, &stage, floor, &list)
            }
            Gesture::Carry {
                contact,
                device,
                ref point,
            } => {
                let touch = Touch {
                    contact: (device, contact),
                    at: point.position,
                    time,
                };
                if let Some(last) = touched.iter_mut().find(|t| t.contact == touch.contact) {
                    *last = touch;
                }
                card.moved(touch, &stage, floor, &list, &mut did);
                Answer::Took
            }
            Gesture::Release {
                contact,
                device,
                cancelled,
            } => {
                let of = (device, contact);
                match touched.iter().position(|t| t.contact == of) {
                    Some(n) => {
                        let last = touched.swap_remove(n);
                        card.release(Touch { time, ..last }, cancelled, &list)
                    }
                    None => Answer::Took,
                }
            }
            _ => return false,
        };
        (self.card, self.touched) = (card, touched);
        did.extend(answer.event());
        for event in did {
            self.did(ctx, event);
        }
        true
    }
}

impl Tool for DeformerToggles {
    fn info(&self) -> &ToolInfo {
        &INFO
    }

    fn describe(&self) -> Option<String> {
        let panel = if self.hidden { "hidden" } else { "shown" };
        let off = self.deformers.iter().filter(|d| !d.enabled).count();
        let hand = if self.hand.is_empty() {
            "none".to_string()
        } else {
            self.called().replace(' ', "_")
        };
        Some(format!(
            "panel={panel} deformers={} off={off} changed={} hand={hand} filter={} rows={}",
            self.deformers.len(),
            self.held(),
            WORDS[self.filter],
            self.rows.len(),
        ))
    }

    fn menu_items(&self, session: &Session) -> Vec<MenuItem> {
        if self.workspace != session.workspace {
            return Vec::new();
        }
        let mut items = Vec::new();
        if session.workspace == PANEL_WORKSPACE && self.mesh.is_some() {
            let label = if self.hidden {
                "Show panel"
            } else {
                "Hide panel"
            };
            items.push(MenuItem::new(PANEL_COMMAND, label));
        }
        if let Some(mesh) = self.mesh {
            let rows = rows(&self.deformers, mesh);
            let toggles = rows
                .iter()
                .map(|&i| {
                    let state = if self.deformers[i].enabled {
                        "on"
                    } else {
                        "off"
                    };
                    MenuItem::new(
                        &Act::Toggle(i).command(),
                        &format!("{}: {state}", self.names[i]),
                    )
                })
                .collect();
            let solos = rows
                .iter()
                .map(|&i| MenuItem::new(&Act::Solo(i).command(), &self.names[i]))
                .collect();
            items.push(MenuItem::submenu(
                "deformer_toggles.toggle",
                "Turn on or off",
                toggles,
            ));
            items.push(MenuItem::submenu("deformer_toggles.solo", "Solo", solos));
            for act in [Act::AllOn, Act::AllOff, Act::Invert] {
                items.push(MenuItem::new(&act.command(), act.label()));
            }
        }
        let held = self.held();
        if held > 0 {
            let label = if held == 1 {
                "Reset 1 session toggle".to_string()
            } else {
                format!("Reset {held} session toggles")
            };
            items.push(MenuItem::new(&Act::Reset.command(), &label));
        }
        if items.is_empty() {
            return Vec::new();
        }
        vec![MenuItem::submenu("deformer_toggles", "Deformers", items)]
    }

    fn menu_opening(&mut self, ctx: &mut ToolContext<'_>) {
        self.acting = false;
        self.refresh(ctx.scene, ctx.session);
    }

    fn menu_instead(
        &mut self,
        ctx: &mut ToolContext<'_>,
        at: Vec2,
        device: PointerDevice,
    ) -> Option<MarkingMenu> {
        if !self.shows(ctx.session) {
            return None;
        }
        let pane = ctx.view.rect;
        let list = self.list();
        let row = self.card.row(at, &stage(pane), List::floor(pane), &list)?;
        self.card.drop_all();
        self.aim(ctx, PathId(row));
        Some(self.own_wheel(at, device, pane))
    }

    fn menu_again(&self) -> Option<MenuContent> {
        self.acting.then(|| self.content())
    }

    fn on_command(&mut self, ctx: &mut ToolContext<'_>, command: &str) -> Result<bool> {
        if command == PANEL_COMMAND {
            self.hidden = !self.hidden;
            self.card.drop_all();
            return Ok(true);
        }
        let Some(rest) = command.strip_prefix("deformer_toggles.") else {
            return Ok(false);
        };
        let (word, with) = rest.split_once(' ').unwrap_or((rest, ""));
        if let Some(what) = word.strip_prefix("hand.") {
            self.refresh(ctx.scene, ctx.session);
            return self.act_hand(ctx, what);
        }
        if word == "take" {
            self.refresh(ctx.scene, ctx.session);
            let find = |name: &str| {
                let of = |(i, d): &(usize, &Deformer)| {
                    Some(d.mesh) == self.mesh && self.names[*i] == name
                };
                let it = self.deformers.iter().enumerate().find(of);
                it.map(|(_, d)| d.mover)
                    .ok_or_else(|| Error::new(Status::NotFound, format!("no deformer {name}")))
            };
            let movers: Result<Vec<PathId>> = with.split_whitespace().map(find).collect();
            self.take(&movers?, Take::Only);
            return Ok(true);
        }
        let Some(chosen) = Act::parse(command) else {
            return Ok(false);
        };
        self.refresh(ctx.scene, ctx.session);
        self.run(ctx, chosen)?;
        Ok(true)
    }

    fn claims_press(
        &mut self,
        ctx: &mut ToolContext<'_>,
        position: Vec2,
        _device: PointerDevice,
    ) -> bool {
        let pane = ctx.view.rect;
        self.shows(ctx.session)
            && self
                .card
                .hit(position, &stage(pane), List::floor(pane), &self.list())
    }

    fn on_gesture(&mut self, ctx: &mut ToolContext<'_>, gesture: &Gesture) -> Result<bool> {
        match *gesture {
            Gesture::Press { .. } | Gesture::Carry { .. } | Gesture::Release { .. } => {
                return Ok(self.touch(ctx, gesture));
            }
            Gesture::Scroll { position, lines } if self.shows(ctx.session) => {
                let (stage, floor) = (stage(ctx.view.rect), List::floor(ctx.view.rect));
                let mut card = self.card.clone();
                let list = self.list();
                let mine = card.hit(position, &stage, floor, &list);
                if mine {
                    card.wheel(lines, &stage, floor, &list);
                }
                self.card = card;
                return Ok(mine);
            }
            Gesture::Hover { device, position } => {
                self.card.hover(Some(position));
                if device == PointerDevice::Mouse {
                    self.fine = true;
                    self.card.fine();
                }
            }
            Gesture::Cancel => {
                let sweeps = self.card.sweeps();
                self.card.drop_all();
                self.touched.clear();
                return Ok(sweeps);
            }
            _ => {}
        }
        Ok(false)
    }

    fn text_fields(&self, _window: Option<Panel>) -> Vec<(&TextField, bool)> {
        let find = self.find.iter().filter(|_| self.card.is_open());
        find.map(|find| (find, self.typing)).collect()
    }

    fn focus_field(&mut self, _window: Option<Panel>, _field: usize) {
        self.typing = self.find.is_some();
    }

    fn wants_text(&self) -> bool {
        self.typing
    }

    fn on_text(&mut self, _ctx: &mut ToolContext<'_>, input: &TextInput) -> Result<bool> {
        let Some(field) = self.find.as_mut().filter(|_| self.typing) else {
            return Ok(false);
        };
        let outcome = field.apply(input);
        let goes = matches!(outcome, TextOutcome::Submitted(_)) && !field.filter().is_empty();
        self.typing = outcome == TextOutcome::Editing;
        if outcome == TextOutcome::Cancelled {
            self.find = None;
        }
        self.card.to_top();
        self.make_rows();
        // Enter takes the first there is.
        if let Some(first) = self
            .rows
            .first()
            .filter(|_| goes)
            .map(|row| PathId(row.key))
        {
            self.take(&[first], Take::Only);
            self.anchor = Some(first);
            self.make_rows();
        }
        Ok(true)
    }

    fn blur(&mut self, pane: Rect, position: Vec2) {
        let list = self.list();
        if !self
            .card
            .hit(position, &stage(pane), List::floor(pane), &list)
        {
            self.typing = false;
            self.find.take_if(|find| find.text().is_empty());
        }
    }

    fn target(&mut self, pane: Rect, what: &str) -> Option<Vec2> {
        self.mesh.filter(|_| !self.hidden)?;
        let list = self.list();
        self.card
            .target(what, &stage(pane), List::floor(pane), &list)
    }

    fn draw(&mut self, ctx: &mut ToolContext<'_>, viewport: &mut Viewport) -> Result<()> {
        // Which are on at another time is asked of the rig, which nobody
        // sees while the time runs on and the list is not up.
        let time = ctx.session.time().to_bits();
        let runs = self.time.replace(time) != Some(time);
        let now = Stamp::of(ctx);
        if self.shows(ctx.session) || !runs || self.stamp != Some(now) {
            self.refresh(ctx.scene, ctx.session);
            self.stamp = Some(now);
        }
        let now = viewport.clock;
        let dt = self.clock.map_or(0.0, |last| (now - last).clamp(0.0, 0.1)) as f32;
        self.clock = Some(now);
        if self.shows(ctx.session) {
            let pane = viewport.rect;
            let (stage, floor) = (stage(pane), List::floor(pane));
            if !self.card.is_open() {
                let tall = match self.fine {
                    true => PointerDevice::Mouse,
                    false => PointerDevice::Touch,
                };
                self.card.open(tall);
            }
            let mut card = std::mem::replace(&mut self.card, List::alone());
            let did = card.step(dt, now, &stage, floor, &self.list());
            self.card = card;
            for event in did {
                self.did(ctx, event);
            }
            let list = self.list();
            // Its own wheel has the place while it is open.
            if !(self.acting && viewport.menu_open()) {
                self.card
                    .draw(&mut viewport.editor_overlay, &stage, floor, &list);
                let x = self
                    .card
                    .closer(&stage, floor, &list, PANEL_COMMAND, layers::EDITOR + 8);
                viewport
                    .closers
                    .push(x.called("close").shown_by("deformers"));
            }
            viewport.claims.push(self.card.place(&stage, floor, &list));
            if let Some(at) = self.wheel.take() {
                // Pinned: the finger that rested there lets go, so the wheel
                // can stand where all of it shows.
                let room = WHEEL.min(pane.width() * 0.5);
                let x = at.x.clamp(pane.min.x + room, pane.max.x - room);
                let at = Vec2::new(x, at.y);
                let mut menu = self.own_wheel(at, PointerDevice::Touch, pane);
                menu.handle(&Gesture::MenuRelease { position: at });
                viewport.open_menu(menu);
            }
            return Ok(());
        }
        if self.card.is_open() {
            self.card.close();
            self.typing = false;
        }
        let held = self.held();
        if held > 0 {
            let off = self
                .deformers
                .iter()
                .filter(|d| d.toggled && !d.enabled)
                .count();
            viewport.huds.push(Hud {
                title: "Deformers".into(),
                rows: vec![
                    ("toggles".into(), held.to_string()),
                    ("off".into(), off.to_string()),
                ],
                anchor: Anchor::Beside(Vec2::new(
                    viewport.cube.beside(viewport.rect, 200.0) - 16.0,
                    viewport.rect.min.y + 72.0,
                )),
            });
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ovrig_core::SelectMode;
    use ovrig_render::NullRenderer;
    use ovrig_scene::NullScene;
    use ovrig_types::PointerDevice;

    fn session(scene: &NullScene, workspace: &'static str) -> Session {
        let mut session = Session::new(scene.time_range());
        session.workspace = workspace;
        session
    }

    /// The tool on the null scene, with the body's three deformers listed.
    struct Rig {
        scene: NullScene,
        session: Session,
        tool: Box<dyn Tool>,
        view: ovrig_viewport::ViewState,
    }

    impl Rig {
        fn on(path: &str) -> Rig {
            let mut scene = NullScene::new();
            let mut session = session(&scene, PANEL_WORKSPACE);
            if !path.is_empty() {
                let id = scene.path_id(path).unwrap();
                session.selection.apply(SelectMode::Replace, &[id]);
            }
            let mut rig = Rig {
                scene,
                session,
                tool: tool(),
                view: Default::default(),
            };
            rig.draw();
            rig
        }

        fn ctx(&mut self) -> (ToolContext<'_>, &mut Box<dyn Tool>) {
            let ctx = ToolContext {
                session: &mut self.session,
                scene: &mut self.scene,
                view: &self.view,
            };
            (ctx, &mut self.tool)
        }

        fn draw(&mut self) -> Viewport {
            let mut viewport = Viewport::new(Box::new(NullRenderer::new(800, 600)), 800, 600);
            self.view.rect = viewport.rect;
            let (mut ctx, tool) = self.ctx();
            tool.draw(&mut ctx, &mut viewport).unwrap();
            viewport
        }

        fn at(&mut self, what: &str) -> Vec2 {
            self.tool.target(self.view.rect, what).unwrap()
        }

        fn send(&mut self, gesture: Gesture) -> bool {
            let (mut ctx, tool) = self.ctx();
            tool.on_gesture(&mut ctx, &gesture).unwrap()
        }

        fn press(&mut self, device: PointerDevice, at: Vec2) {
            let (mut ctx, tool) = self.ctx();
            assert!(tool.claims_press(&mut ctx, at, device));
            assert!(self.send(Gesture::Press {
                contact: 1,
                position: at,
                device,
            }));
        }

        fn release(&mut self, device: PointerDevice) {
            self.send(Gesture::Release {
                contact: 1,
                device,
                cancelled: false,
            });
        }

        fn tap(&mut self, device: PointerDevice, what: &str) {
            let at = self.at(what);
            self.press(device, at);
            self.release(device);
        }

        fn command(&mut self, id: &str) {
            let (mut ctx, tool) = self.ctx();
            assert!(tool.on_command(&mut ctx, id).unwrap(), "{id}");
        }

        /// What the card says is on, before the scene has it and after.
        fn enabled(&mut self) -> Vec<bool> {
            let mut shown = self.scene.deformers();
            asked(&mut shown, &self.session);
            let resets = self.session.switches().contains(&Switch::ResetDeformers);
            ovrig_scene::land_here(&mut self.scene, &mut self.session).unwrap();
            assert!(resets || shown == self.scene.deformers());
            assert_eq!(self.session.history.undo_depth(), 0, "no undo step");
            self.draw();
            self.scene.deformers().iter().map(|d| d.enabled).collect()
        }

        fn says(&self, word: &str) -> bool {
            let said = self.tool.describe().unwrap();
            said.split(' ').any(|w| w == word)
        }
    }

    const DEVICES: [PointerDevice; 3] = [
        PointerDevice::Mouse,
        PointerDevice::Touch,
        PointerDevice::Pen,
    ];

    #[test]
    fn acts_write_the_toggles_they_name_on_one_mesh() {
        let mut scene = NullScene::new();
        let deformers = scene.deformers();
        let body = deformers[0].mesh;
        let at = |lead| focus(&deformers, Some(lead));
        assert_eq!(at(deformers[3].mover), Some(deformers[3].mesh));
        assert_eq!(at(body), Some(body));
        assert_eq!(at(scene.path_id("/Rig").unwrap()), None);

        let skin = deformers[1].mover;
        assert_eq!(toggles(&deformers, body, Act::Toggle(1)), [(skin, false)]);
        let solo = toggles(&deformers, body, Act::Solo(1));
        assert_eq!(solo.len(), 3, "the eyes' wire is on another mesh");
        assert!(solo.iter().all(|(m, on)| *on == (*m == skin)));
        let inverted = toggles(&deformers, body, Act::Invert);
        let inverted: Vec<bool> = inverted.iter().map(|(_, on)| *on).collect();
        assert_eq!(inverted, [true, false, false]);
        assert!(toggles(&deformers, body, Act::Reset).is_empty());

        for chosen in [
            Act::Toggle(2),
            Act::Solo(0),
            Act::AllOn,
            Act::AllOff,
            Act::Invert,
            Act::Reset,
        ] {
            assert_eq!(Act::parse(&chosen.command()), Some(chosen));
        }
        assert_eq!(Act::parse("deformer_toggles.solo.x"), None);
        assert_eq!(Act::parse("layer_stack.mute.1"), None);
        assert_eq!(short_type("RigExecDeltaMushMover"), "DeltaMush");
        assert_eq!(short_type("Mover"), "Mover");
    }

    #[test]
    fn the_card_shows_for_a_selected_mesh_and_an_eye_turns_a_deformer_off() {
        assert!(Rig::on("").draw().claims.is_empty());
        for device in DEVICES {
            let mut r = Rig::on("/Rig/Deform/smooth");
            let viewport = r.draw();
            assert_eq!((viewport.claims.len(), viewport.closers.len()), (1, 1));
            assert!(!viewport.editor_overlay.prims.is_empty());
            assert!(r.says("rows=3") && r.says("hand=none"));
            r.tap(device, "switch:skin");
            assert!(r.says("off=2"), "it is said at once");
            assert_eq!(r.enabled(), [false, false, true, true]);
            r.tap(device, "switch:skin");
            assert_eq!(r.enabled(), [false, true, true, true]);
        }
    }

    #[test]
    fn a_slide_takes_deformers_and_an_act_is_on_all_in_hand() {
        for device in DEVICES {
            let mut r = Rig::on("/Model/Body");
            let (from, to) = (r.at("circle:bulge"), r.at("circle:smooth"));
            r.press(device, from);
            let mut point = ovrig_input::StrokePoint {
                position: to,
                pressure: 1.0,
                tilt: Vec2::default(),
                contact_size: 0.0,
                time: 0.0,
            };
            point.position.x += 40.0;
            r.send(Gesture::Carry {
                contact: 1,
                device,
                point,
            });
            r.release(device);
            assert!(r.says("hand=2_deformers"), "{:?}", r.tool.describe());
            r.command("deformer_toggles.hand.off");
            assert_eq!(r.enabled(), [false, true, false, true]);
            // The eye of one in hand is that of all.
            r.tap(device, "switch:smooth");
            assert_eq!(r.enabled(), [true, true, true, true]);
            r.tap(device, "row:bulge");
            assert!(r.says("hand=bulge"));
            r.command("deformer_toggles.hand.alone");
            assert_eq!(r.enabled(), [true, false, false, true]);
            r.command("deformer_toggles.hand.others_on");
            assert_eq!(r.enabled(), [true, true, true, true]);
            r.tap(device, "filter:Changed");
            assert!(r.says("filter=changed") && r.says("rows=3"));
            r.command("deformer_toggles.reset");
            assert_eq!(r.enabled(), [false, true, true, true]);
            assert!(r.says("changed=0") && r.says("rows=0"));
            r.command("deformer_toggles.hand.select");
            let lead = r.session.selection.lead().unwrap();
            assert_eq!(r.scene.path_text(lead).unwrap(), "/Rig/Deform/bulge");
        }
    }

    #[test]
    fn a_right_press_on_a_row_opens_the_wheel_on_what_is_in_hand() {
        let mut r = Rig::on("/Model/Body");
        let at = r.at("row:skin");
        let (mut ctx, tool) = r.ctx();
        let menu = tool.menu_instead(&mut ctx, at, PointerDevice::Mouse);
        assert_eq!(menu.unwrap().title, "skin");
        r.command("deformer_toggles.take smooth skin");
        let (mut ctx, tool) = r.ctx();
        let menu = tool.menu_instead(&mut ctx, at, PointerDevice::Mouse);
        assert_eq!(menu.unwrap().title, "2 deformers", "it was among them");
        let off = Vec2::new(700.0, 30.0);
        let (mut ctx, tool) = r.ctx();
        assert!(tool
            .menu_instead(&mut ctx, off, PointerDevice::Mouse)
            .is_none());
        assert!(!tool.claims_press(&mut ctx, off, PointerDevice::Mouse));
    }

    #[test]
    fn a_name_is_found_and_the_card_goes_and_comes_back() {
        let mut r = Rig::on("/Model/Body");
        r.tap(PointerDevice::Touch, "find");
        assert!(r.tool.wants_text());
        let (mut ctx, tool) = r.ctx();
        tool.on_text(&mut ctx, &TextInput::Insert("SMO".into()))
            .unwrap();
        r.draw();
        assert!(r.says("rows=1"));
        let (mut ctx, tool) = r.ctx();
        tool.on_text(&mut ctx, &TextInput::Submit).unwrap();
        assert!(!r.tool.wants_text());
        r.draw();
        assert!(
            r.says("rows=1") && r.says("hand=smooth"),
            "{:?}",
            r.tool.describe()
        );
        r.command(PANEL_COMMAND);
        assert!(r.draw().claims.is_empty() && r.says("panel=hidden"));
        assert!(!r.tool.wants_text());
        r.command(PANEL_COMMAND);
        assert_eq!(r.draw().closers.len(), 1);
        r.session.mesh_panel = crate::studio::INFO.id;
        assert!(r.draw().claims.is_empty(), "a brush has the place");
    }

    #[test]
    fn the_marking_menu_carries_the_acts_and_the_reset() {
        let mut r = Rig::on("/Model/Body");
        let menu = r.tool.menu_items(&r.session);
        assert_eq!(menu[0].label, "Deformers");
        assert_eq!(menu[0].children[0].label, "Hide panel");
        let states = |r: &Rig| -> Vec<String> {
            let menu = r.tool.menu_items(&r.session);
            let rows = menu[0].children[1].children.iter();
            rows.map(|i| i.label.clone()).collect()
        };
        assert_eq!(states(&r), ["bulge: off", "skin: on", "smooth: on"]);
        let children = menu[0].children.len();
        assert_eq!(children, 6, "no reset until something is held");

        r.command("deformer_toggles.solo.0");
        let (mut ctx, tool) = r.ctx();
        assert!(!tool.on_command(&mut ctx, "layer_stack.mute.1").unwrap());
        // The menu says what was asked before the scene has it.
        assert_eq!(states(&r), ["bulge: on", "skin: off", "smooth: off"]);
        assert_eq!(r.enabled(), [true, false, false, true]);

        // Animating, the badge and the reset stay; the per-mesh acts go.
        r.session.workspace = "animate";
        let viewport = r.draw();
        assert!(viewport.claims.is_empty());
        assert_eq!(viewport.huds.len(), 1);
        assert_eq!(viewport.huds[0].rows[0].1, "3");
        let menu = r.tool.menu_items(&r.session);
        assert_eq!(menu[0].children.len(), 1);
        assert_eq!(menu[0].children[0].label, "Reset 3 session toggles");
        r.command("deformer_toggles.reset");
        assert_eq!(r.enabled(), [false, true, true, true]);
        assert!(r.draw().huds.is_empty());
        assert!(r.tool.menu_items(&r.session).is_empty());
    }
}
