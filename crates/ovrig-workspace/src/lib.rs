//! Workspaces.
//!
//! A workspace is a saved viewport mode: which tools are on the marking
//! menu, which HUDs and overlays draw, which timeline lanes are open. There
//! is one animation workspace and three rigging workspaces. In a Rig
//! workspace, picking a mover indexes the workspace off that mover's rigExec
//! space ([`MoverSpaceIndex`]): the graph and exec stack scope to it and the
//! HUDs name it. The [`Host`] routes viewport events to the active
//! workspace's tools.

use ovrig_core::{Command, Panel, PlaybackRate, SelectMode, Session, Transaction, WorkspaceId};
use ovrig_input::{Gesture, TextInput};
use ovrig_overlay::{
    close::Back, layers, Closer, MarkingMenu, MenuContent, MenuItem, MenuRow, TextField,
};
use ovrig_scene::{AvarIds, Scene};
use ovrig_timeline::{Lane, Timeline};
use ovrig_tools::{catalogue, Brushed, Tool, ToolContext};
use ovrig_types::{Error, PathId, PointerDevice, Rect, Result, Status, Vec2};
use ovrig_viewport::{ViewState, Viewport, ViewportEvent};
use std::collections::BTreeMap;

/// A text field on show ([`Host::text_fields`]).
#[derive(Clone, Copy, Debug)]
pub struct Field<'a> {
    /// The tool that drew it.
    pub tool: &'static str,
    /// Its place among the tool's fields.
    pub at: usize,
    /// The field.
    pub field: &'a TextField,
    /// It has the keyboard.
    pub typed: bool,
}

/// What a workspace is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Focus {
    /// Animation authoring in the viewport.
    Animate,
    /// Prim and layer authoring.
    PrimAndLayer,
    /// Rig authoring.
    Rig,
    /// Graph authoring.
    Graph,
}

/// A timeline lane a workspace opens.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LaneKind {
    /// Keys.
    Keys,
    /// Cache strip.
    CacheStrip,
    /// Animation layers.
    AnimLayers,
}

/// A workspace definition.
#[derive(Clone, Debug, PartialEq)]
pub struct Workspace {
    /// Stable id.
    pub id: WorkspaceId,
    /// Display name on the workspace ring.
    pub name: &'static str,
    /// What it is for.
    pub focus: Focus,
    /// Tool ids, in marking-menu order.
    pub tools: Vec<&'static str>,
    /// Timeline lanes.
    pub lanes: Vec<LaneKind>,
    /// Whether picking a mover indexes the workspace off its space.
    pub indexes_mover_space: bool,
}

/// The four workspaces.
pub fn builtin() -> Vec<Workspace> {
    vec![
        Workspace {
            id: "animate",
            name: "Animate",
            focus: Focus::Animate,
            tools: vec![
                "gizmo",
                "munge",
                "picker",
                "avar",
                "space_switch",
                "ikfk",
                "control_wires",
                "touch_pose",
                "anim_layers",
                "onion_skin",
                "graph_editor",
                "playblast",
                "deformer_toggles",
                "studio",
                "layer_stack",
                "preferences",
                "file",
                "assistant",
            ],
            lanes: vec![LaneKind::Keys, LaneKind::AnimLayers, LaneKind::CacheStrip],
            indexes_mover_space: false,
        },
        Workspace {
            id: "rig.prim_layer",
            name: "Rig: Prim and Layer",
            focus: Focus::PrimAndLayer,
            tools: vec![
                "outliner",
                "munge",
                "picker",
                "control_wires",
                "touch_pose",
                "layer_stack",
                "layer_opinions",
                "composition_arcs",
                "subsets",
                "preferences",
                "file",
                "assistant",
            ],
            lanes: vec![LaneKind::CacheStrip],
            indexes_mover_space: false,
        },
        Workspace {
            id: "rig.rig",
            name: "Rig: Rig",
            focus: Focus::Rig,
            tools: vec![
                "operators",
                "studio",
                "munge",
                "gizmo",
                "picker",
                "control_wires",
                "touch_pose",
                "exec_stack",
                "deformer_toggles",
                "weights",
                "subsets",
                "shape_editor",
                "profiler",
                "layer_stack",
                "layer_opinions",
                "preferences",
                "file",
                "assistant",
            ],
            lanes: vec![LaneKind::CacheStrip],
            indexes_mover_space: true,
        },
        Workspace {
            id: "rig.graph",
            name: "Rig: Graph",
            focus: Focus::Graph,
            tools: vec![
                "noodles",
                "munge",
                "picker",
                "control_wires",
                "touch_pose",
                "outliner",
                "layer_stack",
                "layer_opinions",
                "preferences",
                "file",
                "assistant",
            ],
            lanes: vec![],
            indexes_mover_space: true,
        },
    ]
}

/// The wedges a mesh's wheel begins with, from the top clockwise, so that a
/// hand can learn them: sculpting straight up, adding an operator beside it
/// and weights straight to the right.
const FIRST: [&str; 3] = [
    ovrig_tools::studio::WEDGES[0],
    "operators.add",
    ovrig_tools::studio::WEDGES[1],
];
/// The panels that open by themselves about what is selected. They would lie
/// under a brush's own controls, so they are put away while one is in hand.
const ASIDE: [&str; 2] = ["deformer_toggles", "shape_editor"];

/// Whether a tool has made way for the brush in hand.
fn aside(tool: &dyn Tool, session: &Session) -> bool {
    session.mesh_panel == ovrig_tools::studio::INFO.id && ASIDE.contains(&tool.info().id)
}

/// The wedges that share the Inspect wedge, in its order.
const INSPECTED: [&str; 4] = ["deformer_toggles", "shape_editor", "exec_stack", "profiler"];

/// Movers grouped by the rigExec space they evaluate in, from the scene's
/// compiled rigs. Rebuilt when the rig changes.
#[derive(Clone, Debug, Default)]
pub struct MoverSpaceIndex {
    space_of: BTreeMap<PathId, PathId>,
    members: BTreeMap<PathId, Vec<PathId>>,
}

impl MoverSpaceIndex {
    /// Reads every rig's movers.
    pub fn build(scene: &dyn Scene) -> MoverSpaceIndex {
        let mut index = MoverSpaceIndex::default();
        for rig in scene.rigs() {
            for mover in scene.movers(rig) {
                let space = if mover.space.is_valid() {
                    mover.space
                } else {
                    rig
                };
                index.space_of.insert(mover.prim, space);
                index.members.entry(space).or_default().push(mover.prim);
            }
        }
        index
    }

    /// The space a mover evaluates in. A prim that is itself a space owner
    /// indexes to its own space.
    pub fn space_of(&self, prim: PathId) -> Option<PathId> {
        if self.members.contains_key(&prim) && !self.space_of.contains_key(&prim) {
            return Some(prim);
        }
        self.space_of.get(&prim).copied()
    }

    /// The movers in a space.
    pub fn members(&self, space: PathId) -> &[PathId] {
        self.members.get(&space).map(Vec::as_slice).unwrap_or(&[])
    }
}

/// Runs the workspaces: owns every tool and routes events to the active
/// workspace's tools.
pub struct Host {
    workspaces: Vec<Workspace>,
    tools: Vec<Box<dyn Tool>>,
    index: MoverSpaceIndex,
    /// The workspace last drawn, and the tools it left something of.
    drawn: &'static str,
    leaving: Vec<&'static str>,
    /// The drags under way that a tool took, by what makes them.
    drags: Vec<(PointerDevice, &'static str)>,
    /// The X of each panel on show, as last drawn.
    closers: Vec<Closer>,
    /// The parts of the pane the tools' panels had, as last drawn.
    panels: Vec<(&'static str, Rect)>,
    /// The panels that were closed and that only their rows in the menu
    /// bring back: the workspace, the tool, and its row.
    closed: Vec<(&'static str, &'static str, Back)>,
    /// The X that is held, by what holds it, and whether that is still on
    /// it.
    held_x: Option<HeldX>,
    /// Where a mouse or a pen last was, to light the X under it.
    pointer: Option<Vec2>,
}

/// An X with a pointer down on it.
#[derive(Clone, Copy, Debug, PartialEq)]
struct HeldX {
    contact: (PointerDevice, u32),
    at: Vec2,
    on: bool,
}

impl Host {
    /// A host with the built-in workspaces and every tool. Fails if a
    /// workspace names a tool the catalogue lacks.
    pub fn new(scene: &dyn Scene) -> Result<Host> {
        let tools = catalogue();
        let workspaces = builtin();
        for workspace in &workspaces {
            for id in &workspace.tools {
                if !tools.iter().any(|t| t.info().id == *id) {
                    return Err(Error::new(
                        Status::NotFound,
                        format!("workspace {} names unknown tool {id}", workspace.id),
                    ));
                }
            }
        }
        Ok(Host {
            workspaces,
            tools,
            index: MoverSpaceIndex::build(scene),
            drawn: "",
            leaving: Vec::new(),
            drags: Vec::new(),
            closers: Vec::new(),
            panels: Vec::new(),
            closed: Vec::new(),
            held_x: None,
            pointer: None,
        })
    }

    /// The workspace definitions.
    pub fn workspaces(&self) -> &[Workspace] {
        &self.workspaces
    }

    fn active(&self, session: &Session) -> &Workspace {
        self.workspaces
            .iter()
            .find(|w| w.id == session.workspace)
            .unwrap_or(&self.workspaces[0])
    }

    /// Switches workspace; leaving a Rig workspace drops the space index.
    pub fn switch(&mut self, session: &mut Session, id: &str) -> Result<()> {
        let workspace = self
            .workspaces
            .iter()
            .find(|w| w.id == id)
            .ok_or_else(|| Error::new(Status::NotFound, format!("no workspace {id}")))?;
        session.workspace = workspace.id;
        if !workspace.indexes_mover_space {
            session.indexed_space = None;
        }
        Ok(())
    }

    /// The marking menu for the current selection: the active tools' items,
    /// then the workspace ring. The ring holds no more wedges than it
    /// shows at once, so none is folded away: on a mesh, sculpting, adding
    /// an operator and weights lead it, and the panels, which are read more
    /// than they are reached for, share the Inspect wedge.
    pub fn menu(&self, session: &Session) -> Vec<MenuItem> {
        let active = self.active(session);
        let mut items: Vec<MenuItem> = self
            .tools
            .iter()
            .filter(|t| active.tools.contains(&t.info().id))
            .flat_map(|t| t.menu_items(session))
            .collect();
        items.sort_by_key(|item| {
            let first = FIRST.iter().position(|id| item.id == *id);
            first.unwrap_or(FIRST.len())
        });
        if let Some(first) = items
            .iter()
            .position(|i| INSPECTED.contains(&i.id.as_str()))
        {
            let (mut inspected, rest): (Vec<MenuItem>, Vec<MenuItem>) = items
                .into_iter()
                .partition(|i| INSPECTED.contains(&i.id.as_str()));
            items = rest;
            inspected.sort_by_key(|i| INSPECTED.iter().position(|id| i.id == *id));
            items.insert(first, MenuItem::submenu("inspect", "Inspect", inspected));
        }
        items.push(playback_menu(session));
        items.push(MenuItem::submenu(
            "workspace",
            "Workspace",
            self.workspaces
                .iter()
                .map(|w| MenuItem::new(&format!("workspace.{}", w.id), w.name))
                .collect(),
        ));
        items
    }

    /// The list under the marking menu: the rows of the active tools, in
    /// catalogue order. In Rig: Rig that is the operators on the mesh the
    /// menu is about, each with the tools its type supports under it.
    pub fn menu_rows(&self, session: &Session) -> Vec<MenuRow> {
        let active = self.active(session);
        // A panel that was closed is a row away.
        let closed = self
            .closed
            .iter()
            .filter(|(workspace, ..)| *workspace == active.id)
            .map(|(_, _, back)| MenuRow::new(&back.command, &format!("Show {}", back.name)));
        let mut rows: Vec<MenuRow> = self
            .tools
            .iter()
            .filter(|t| active.tools.contains(&t.info().id))
            .flat_map(|t| t.menu_rows(session))
            .chain(closed)
            .collect();
        // The view's own switches together, over the operators of a mesh,
        // which can be a great many.
        let mut switches: Vec<MenuRow> = Vec::new();
        rows.retain(|row| {
            let ours = SWITCHES.contains(&row.id.as_str());
            if ours {
                switches.push(row.clone());
            }
            !ours
        });
        if session.materials_offered {
            let row = MenuRow::new(MATERIALS, "Materials");
            switches.push(row.state(session.materials).staying());
        }
        let at = rows.iter().position(|row| row.header);
        let at = at.unwrap_or(rows.len());
        rows.splice(at..at, switches);
        rows
    }

    /// The wheel and the list together, as the viewport's menu takes them.
    pub fn menu_content(&self, session: &Session) -> MenuContent {
        MenuContent {
            items: self.menu(session),
            rows: self.menu_rows(session),
        }
    }

    /// The wheel of the tool with a brush in hand on what is here, if there
    /// is one ([`Tool::menu_instead`]).
    pub fn menu_instead(
        &mut self,
        position: Vec2,
        device: PointerDevice,
        session: &mut Session,
        scene: &mut dyn Scene,
        view: &ViewState,
    ) -> Option<MarkingMenu> {
        let active = self.active(session).clone();
        let mut ctx = ToolContext {
            session,
            scene,
            view,
        };
        self.tools
            .iter_mut()
            .filter(|t| active.tools.contains(&t.info().id))
            .find_map(|t| t.menu_instead(&mut ctx, position, device))
    }

    /// What a tool's own wheel now says ([`Tool::menu_again`]).
    pub fn menu_again(&self, session: &Session) -> MenuContent {
        let active = self.active(session);
        self.tools
            .iter()
            .filter(|t| active.tools.contains(&t.info().id))
            .find_map(|t| t.menu_again())
            .unwrap_or_default()
    }

    /// Lets the active tools read what the menu about to open, or to be
    /// read again, says about the selection ([`Tool::menu_opening`]).
    pub fn menu_opening(&mut self, session: &mut Session, scene: &mut dyn Scene, view: &ViewState) {
        let active = self.active(session).clone();
        let mut ctx = ToolContext {
            session,
            scene,
            view,
        };
        for tool in self
            .tools
            .iter_mut()
            .filter(|t| active.tools.contains(&t.info().id))
        {
            tool.menu_opening(&mut ctx);
        }
    }
}

/// Keys every transform avar of the selected controls at the current
/// time, as one undo step. Prims that are not controls are skipped.
pub fn set_key(session: &mut Session, scene: &mut dyn Scene) -> Result<()> {
    let time = session.time();
    let mut commands = Vec::new();
    let mut keyed = Vec::new();
    for &prim in session.selection.items() {
        let Ok(frame) = scene.control_frame(prim) else {
            continue;
        };
        let ids = AvarIds::of(scene, prim)?;
        commands.extend(
            ids.values(&frame.avars)
                .map(|(attribute, value)| Command::SetValues {
                    attribute,
                    time,
                    values: vec![value],
                }),
        );
        keyed.push(prim);
    }
    let subject = match keyed.as_slice() {
        [] => return Ok(()),
        [one] => {
            let path = scene.path_text(*one).unwrap_or_default();
            path.rsplit('/').next().unwrap_or("control").to_string()
        }
        many => format!("{} controls", many.len()),
    };
    let label = format!("Key {subject}");
    session.commit(Transaction { label, commands }, false);
    Ok(())
}

/// The command that draws meshes in the colours of their materials, or in
/// their own.
pub const MATERIALS: &str = "view.materials";
/// The rows that switch what the view offers, listed next to that one.
const SWITCHES: [&str; 2] = ["picker.toggle", "touch_pose.toggle"];

/// Playback items on the marking menu: play, loop, real time or every
/// frame, and jumps to the playback range's ends.
fn playback_menu(session: &Session) -> MenuItem {
    let play = if session.playing { "Stop" } else { "Play" };
    let looping = if session.looping { "Play once" } else { "Loop" };
    let rate = match session.rate {
        PlaybackRate::RealTime => "Play every frame",
        PlaybackRate::EveryFrame => "Play in real time",
    };
    MenuItem::submenu(
        "playback",
        "Playback",
        vec![
            MenuItem::new("playback.play", play),
            MenuItem::new("playback.key", "Set key"),
            MenuItem::new("playback.loop", looping),
            MenuItem::new("playback.rate", rate),
            MenuItem::new("playback.first", "First frame"),
            MenuItem::new("playback.last", "Last frame"),
        ],
    )
}

/// Runs a playback menu command.
fn playback_command(session: &mut Session, scene: &mut dyn Scene, id: &str) -> Result<()> {
    match id {
        "playback.key" => set_key(session, scene)?,
        "playback.play" => session.toggle_play(),
        "playback.loop" => session.looping = !session.looping,
        "playback.rate" => {
            session.rate = match session.rate {
                PlaybackRate::RealTime => PlaybackRate::EveryFrame,
                PlaybackRate::EveryFrame => PlaybackRate::RealTime,
            }
        }
        "playback.first" => {
            session.playing = false;
            session.set_time(session.play_range().0);
        }
        "playback.last" => {
            session.playing = false;
            session.set_time(session.play_range().1);
        }
        _ => {}
    }
    Ok(())
}

impl Host {
    /// Opens the timeline lanes the active workspace wants. The key lane
    /// shows the key times of `keyed`.
    pub fn configure_timeline(
        &self,
        session: &Session,
        scene: &dyn Scene,
        keyed: &[PathId],
        timeline: &mut Timeline,
    ) {
        timeline.lanes = self
            .active(session)
            .lanes
            .iter()
            .map(|lane| match lane {
                LaneKind::Keys => Lane::Keys(scene.key_times(keyed)),
                LaneKind::AnimLayers => Lane::AnimLayer {
                    name: "base".into(),
                    weight: 1.0,
                    keys: Vec::new(),
                },
                LaneKind::CacheStrip => Lane::CacheStrip(scene.frame_states(session.range)),
            })
            .collect();
    }

    /// Offers a command to the active workspace's tools in routing order,
    /// and returns whether one took it. Key bindings use this to fall back
    /// when no tool wants a key: F frames the graph editor's keys while it
    /// is open, and the selection in the scene otherwise.
    pub fn command(
        &mut self,
        id: &str,
        session: &mut Session,
        scene: &mut dyn Scene,
        view: &ViewState,
    ) -> Result<bool> {
        let active = self.active(session).clone();
        if let Some(what) = id.strip_prefix("panel.close ") {
            let Some(command) = self.close_command(what) else {
                return Ok(false);
            };
            return self.command(&command, session, scene, view);
        }
        if let Some(tool) = id.strip_prefix("panel.show ") {
            let mut closed = self.closed.iter().rev();
            let Some((.., back)) = closed.find(|(of, t, _)| *of == active.id && *t == tool) else {
                return Ok(false);
            };
            let command = back.command.to_string();
            return self.command(&command, session, scene, view);
        }
        let mut ctx = ToolContext {
            session,
            scene,
            view,
        };
        for tool in self
            .tools
            .iter_mut()
            .filter(|t| active.tools.contains(&t.info().id))
        {
            if tool.on_command(&mut ctx, id)? {
                self.remember_closed(active.id, id);
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// The command of the X on a tool's panel: the last one drawn, or the
    /// one named after the tool (`file text:close`).
    fn close_command(&self, what: &str) -> Option<String> {
        let (tool, name) = what.split_once(' ').unwrap_or((what, ""));
        self.closers
            .iter()
            .rev()
            .find(|x| x.tool == tool && (name.is_empty() || x.what == name))
            .map(|x| x.command.to_string())
    }

    /// Notes a panel that the command `id` closed, for its row in the menu,
    /// and forgets one it brought back.
    fn remember_closed(&mut self, workspace: &'static str, id: &str) {
        let before = self.closed.len();
        self.closed
            .retain(|(of, _, back)| *of != workspace || back.command != id);
        if self.closed.len() < before {
            return;
        }
        if let Some(n) = self.closers.iter().position(|x| x.command == id) {
            // It is gone at once, not when it is next drawn.
            let closer = self.closers.remove(n);
            if let Some(back) = closer.back {
                self.closed.push((workspace, closer.tool, back));
            }
        }
    }

    /// The X of each panel on show, as last drawn.
    pub fn closers(&self) -> &[Closer] {
        &self.closers
    }

    /// The parts of the pane each tool's panels had, as last drawn.
    pub fn panels(&self) -> &[(&'static str, Rect)] {
        &self.panels
    }

    /// The X under a pointer that a press there would be for: none under
    /// a panel in front of it, or behind a modal one.
    pub fn closer_at(&self, session: &Session, at: Vec2, device: PointerDevice) -> Option<&Closer> {
        let active = self.active(session);
        let rank = |id: &str| {
            let tool = self.tools.iter().find(|t| t.info().id == id);
            tool.map_or(0, |t| match (t.modal(), t.front()) {
                (true, _) => 2,
                (false, true) => 1,
                (false, false) => 0,
            })
        };
        let least = if self.modal(session) { 2 } else { 0 };
        self.closers
            .iter()
            .filter(|x| active.tools.contains(&x.tool) && x.hit(at, device))
            .filter(|x| {
                let own = rank(x.tool);
                let over = |(tool, part): &(&'static str, Rect)| {
                    *tool != x.tool && rank(tool) > own && part.contains(at)
                };
                let above = |y: &Closer| {
                    y.tool != x.tool
                        && (rank(y.tool), y.layer) > (own, x.layer)
                        && y.panel.contains(at)
                };
                own >= least && !self.panels.iter().any(over) && !self.closers.iter().any(above)
            })
            // Drawn last is drawn on top.
            .max_by_key(|x| rank(x.tool))
    }

    /// A pointer is at `at`, not down: the X under it is brighter. A finger
    /// is nowhere until it is down.
    pub fn point(&mut self, at: Vec2, device: PointerDevice) {
        self.pointer = (device != PointerDevice::Touch).then_some(at);
    }

    /// Takes a press on an X. Returns whether it was on one.
    pub fn press_closer(
        &mut self,
        session: &Session,
        at: Vec2,
        contact: (PointerDevice, u32),
    ) -> bool {
        let Some(x) = self.closer_at(session, at, contact.0).map(|x| x.at) else {
            return false;
        };
        self.held_x = Some(HeldX {
            contact,
            at: x,
            on: true,
        });
        true
    }

    /// Whether this contact holds an X.
    pub fn holds_closer(&self, contact: (PointerDevice, u32)) -> bool {
        self.held_x.is_some_and(|held| held.contact == contact)
    }

    /// The contact that holds an X has moved.
    pub fn carry_closer(&mut self, at: Vec2) {
        let Some(held) = &mut self.held_x else {
            return;
        };
        let x = self.closers.iter().find(|x| x.at == held.at);
        held.on = x.is_some_and(|x| x.hit(at, held.contact.0));
    }

    /// The contact that holds an X is up, or was taken away. Returns what
    /// closes the panel, when it was let go on the X.
    pub fn release_closer(&mut self, at: Vec2, cancelled: bool) -> Option<Closer> {
        self.carry_closer(at);
        let held = self.held_x.take()?;
        self.closers
            .iter()
            .find(|x| x.at == held.at && held.on && !cancelled)
            .cloned()
    }

    /// Takes back a stroke in progress, if a tool has one, and otherwise the
    /// newest step.
    pub fn undo(
        &mut self,
        session: &mut Session,
        scene: &mut dyn Scene,
        view: &ViewState,
    ) -> Result<()> {
        if !self.command("undo", session, scene, view)? {
            session.undo();
        }
        Ok(())
    }

    /// Routes viewport events to the active workspace's tools. Returns the
    /// gestures no tool took, for [`Viewport::decline`].
    pub fn dispatch(
        &mut self,
        events: Vec<ViewportEvent>,
        session: &mut Session,
        scene: &mut dyn Scene,
        view: &ViewState,
    ) -> Result<Vec<Gesture>> {
        let mut declined = Vec::new();
        let active = self.active(session).clone();
        for event in events {
            if matches!(event, ViewportEvent::Gesture(Gesture::Cancel)) {
                self.drags.clear();
            }
            // How the picture looks is nothing a stroke has to end for.
            if matches!(&event, ViewportEvent::MenuChosen(id) if id != MATERIALS) {
                self.settle(session, scene, view)?;
            }
            match event {
                ViewportEvent::MenuChosen(id) if id.starts_with("workspace.") => {
                    self.switch(session, &id["workspace.".len()..])?;
                }
                ViewportEvent::MenuChosen(id) if id.starts_with("playback.") => {
                    playback_command(session, scene, &id)?;
                }
                ViewportEvent::MenuChosen(id) if id == MATERIALS => {
                    session.materials = !session.materials;
                }
                // The viewport's history pucks: a step when there is one.
                ViewportEvent::MenuChosen(id) if id == ovrig_viewport::UNDO => {
                    self.undo(session, scene, view)?;
                }
                ViewportEvent::MenuChosen(id) if id == ovrig_viewport::REDO => session.redo(),
                ViewportEvent::MenuChosen(id) => {
                    self.command(&id, session, scene, view)?;
                }
                ViewportEvent::Picked { prims, mode } => {
                    if active.indexes_mover_space && mode == SelectMode::Replace {
                        if let Some(space) = prims.first().and_then(|p| self.index.space_of(*p)) {
                            session.indexed_space = Some(space);
                        }
                    }
                }
                ViewportEvent::Gesture(gesture) => {
                    let mut ctx = ToolContext {
                        session: &mut *session,
                        scene: &mut *scene,
                        view,
                    };
                    if let Gesture::DragBegin { point, .. } = &gesture {
                        let mut over = false;
                        for tool in self
                            .tools
                            .iter_mut()
                            .filter(|t| active.tools.contains(&t.info().id))
                        {
                            over = over || tool.grabs(&mut ctx, point.position);
                        }
                        ctx.session.over_handle = over;
                    }
                    // A modal panel comes before every other tool, and a
                    // panel in front before the rest.
                    let mut taken = None;
                    for rank in [0, 1, 2] {
                        for tool in self
                            .tools
                            .iter_mut()
                            .filter(|t| active.tools.contains(&t.info().id))
                            .filter(|t| match (t.modal(), t.front()) {
                                (true, _) => rank == 0,
                                (false, true) => rank == 1,
                                (false, false) => rank == 2,
                            })
                        {
                            if taken.is_none()
                                && !aside(tool.as_ref(), ctx.session)
                                && tool.on_gesture(&mut ctx, &gesture)?
                            {
                                taken = Some(tool.info().id);
                            }
                        }
                    }
                    self.drags_with(taken, &gesture);
                    if taken.is_none() {
                        declined.push(gesture);
                    }
                }
            }
        }
        self.absorb_changes(session, scene);
        Ok(declined)
    }

    /// The tool that takes a gesture while the scene is away
    /// ([`Tool::goes_on`]), for [`Host::give`]. None does behind a modal
    /// panel, or on a manipulator's handle.
    pub fn goes_on(
        &mut self,
        gesture: &Gesture,
        session: &mut Session,
        scene: &mut dyn Scene,
        view: &ViewState,
    ) -> Option<&'static str> {
        let at = match gesture {
            Gesture::Tap { .. } => None,
            Gesture::DragBegin { point, .. } => Some(point.position),
            _ => return None,
        };
        if self.modal(session) {
            return None;
        }
        let active = self.active(session).clone();
        let mut ctx = ToolContext {
            session,
            scene,
            view,
        };
        let mut found = None;
        for tool in self
            .tools
            .iter_mut()
            .filter(|t| active.tools.contains(&t.info().id))
        {
            if at.is_some_and(|at| tool.grabs(&mut ctx, at)) {
                return None;
            }
            if found.is_none() && tool.goes_on(&mut ctx, gesture) {
                found = Some(tool.info().id);
            }
        }
        found
    }

    /// Whether an active tool is to be given a command later
    /// ([`Tool::not_now`]).
    pub fn not_now(
        &mut self,
        command: &str,
        session: &mut Session,
        scene: &mut dyn Scene,
        view: &ViewState,
    ) -> bool {
        let active = self.active(session).clone();
        let mut ctx = ToolContext {
            session,
            scene,
            view,
        };
        (self.tools.iter_mut())
            .filter(|t| active.tools.contains(&t.info().id))
            .any(|t| t.not_now(&mut ctx, command))
    }

    /// Whether an active tool is to be given a gesture later
    /// ([`Tool::not_yet`]).
    pub fn not_yet(
        &mut self,
        gesture: &Gesture,
        session: &mut Session,
        scene: &mut dyn Scene,
        view: &ViewState,
    ) -> bool {
        let at = match gesture {
            Gesture::Tap { position, .. } => *position,
            Gesture::DragBegin { point, .. } => point.position,
            _ => return false,
        };
        if self.modal(session) {
            return false;
        }
        let active = self.active(session).clone();
        let mut ctx = ToolContext {
            session,
            scene,
            view,
        };
        let mut tools: Vec<_> = (self.tools.iter_mut())
            .filter(|t| active.tools.contains(&t.info().id))
            .collect();
        // Asked anew: what the session has is of the last drag that began.
        ctx.session.over_handle = tools.iter_mut().any(|t| t.grabs(&mut ctx, at));
        if ctx.session.over_handle {
            // A rig that is being compiled does not move with the hand.
            return ctx.scene.compiling();
        }
        for tool in tools {
            if tool.not_yet(&mut ctx, gesture) {
                return true;
            }
        }
        false
    }

    /// Whether a tool turned out not to be ready for the gesture it was just
    /// given ([`Tool::put_off`]). The drag it begins is nobody's until it is
    /// given again.
    pub fn put_off(&mut self, gesture: &Gesture) -> bool {
        let mut off = false;
        for tool in &mut self.tools {
            off |= tool.put_off();
        }
        if off {
            self.drags_with(None, gesture);
        }
        off
    }

    /// Has the active tools finish what a hand has let go of
    /// ([`Tool::settle`]).
    pub fn settle(
        &mut self,
        session: &mut Session,
        scene: &mut dyn Scene,
        view: &ViewState,
    ) -> Result<()> {
        let active = self.active(session).clone();
        let mut ctx = ToolContext {
            session,
            scene,
            view,
        };
        self.tools
            .iter_mut()
            .filter(|t| active.tools.contains(&t.info().id))
            .try_for_each(|t| t.settle(&mut ctx))
    }

    /// Whether an active tool has a stroke under way that an early second
    /// finger takes back ([`Tool::takes_back`]).
    pub fn takes_back(&self, session: &Session) -> bool {
        let active = self.active(session);
        self.tools
            .iter()
            .any(|t| active.tools.contains(&t.info().id) && t.takes_back())
    }

    /// Whether a hand that comes down here draws from the first
    /// ([`Tool::draws_at`]).
    pub fn draws_at(
        &mut self,
        begins: &Gesture,
        session: &mut Session,
        scene: &mut dyn Scene,
        view: &ViewState,
    ) -> bool {
        let Gesture::DragBegin { point, .. } = begins else {
            return false;
        };
        if self.modal(session) {
            return false;
        }
        let at = point.position;
        let active = self.active(session).clone();
        let mut ctx = ToolContext {
            session,
            scene,
            view,
        };
        let mut tools: Vec<_> = (self.tools.iter_mut())
            .filter(|t| active.tools.contains(&t.info().id))
            .collect();
        // What is on the skin only matters with a brush to it.
        tools.iter_mut().any(|t| t.draws_at(&mut ctx, begins))
            && !tools.iter_mut().any(|t| t.grabs(&mut ctx, at))
    }

    /// Whether a hand that comes down here is on a handle of an active tool
    /// ([`Tool::grabs`]): a mouse or a pen pulls it from the press.
    pub fn grabs_at(
        &mut self,
        at: Vec2,
        session: &mut Session,
        scene: &mut dyn Scene,
        view: &ViewState,
    ) -> bool {
        if self.modal(session) {
            return false;
        }
        let active = self.active(session).clone();
        let mut ctx = ToolContext {
            session,
            scene,
            view,
        };
        (self.tools.iter_mut())
            .filter(|t| active.tools.contains(&t.info().id))
            .any(|t| t.grabs(&mut ctx, at))
    }

    /// What an active tool has a mesh in hand for ([`Tool::brushes`]).
    pub fn brushes(&self, session: &Session) -> Option<Brushed> {
        let active = self.active(session);
        (self.tools.iter())
            .filter(|t| active.tools.contains(&t.info().id))
            .find_map(|t| t.brushes())
    }

    /// Has the tool whose drag a contact was making put it back: the
    /// platform took the contact away, and others may go on. Returns whether
    /// a tool had taken it.
    pub fn take_back(
        &mut self,
        device: PointerDevice,
        session: &mut Session,
        scene: &mut dyn Scene,
        view: &ViewState,
    ) -> Result<bool> {
        let Some(n) = self.drags.iter().position(|(with, _)| *with == device) else {
            return Ok(false);
        };
        let (_, tool) = self.drags.swap_remove(n);
        let beside = (self.tools.iter())
            .find(|t| t.info().id == tool)
            .and_then(|t| t.strokes())
            .is_some_and(|with| with != device);
        if !beside {
            self.give(tool, &Gesture::Cancel, session, scene, view)?;
        }
        Ok(true)
    }

    /// Notes whose a drag is, once it was offered.
    fn drags_with(&mut self, tool: Option<&'static str>, gesture: &Gesture) {
        if let Gesture::DragBegin { device, .. } | Gesture::DragEnd { device, .. } = gesture {
            self.drags.retain(|(with, _)| with != device);
            if let (Gesture::DragBegin { .. }, Some(tool)) = (gesture, tool) {
                self.drags.push((*device, tool));
            }
        }
    }

    /// The tool that claims a press ([`Tool::claims_press`]). None does
    /// behind another's modal panel.
    pub fn claims_press(
        &mut self,
        position: Vec2,
        device: PointerDevice,
        session: &mut Session,
        scene: &mut dyn Scene,
        view: &ViewState,
    ) -> Option<&'static str> {
        let modal = self.modal(session);
        let active = self.active(session).clone();
        let mut ctx = ToolContext {
            session,
            scene,
            view,
        };
        self.tools
            .iter_mut()
            .filter(|t| active.tools.contains(&t.info().id))
            .filter(|t| !modal || t.modal())
            .find_map(|t| {
                t.claims_press(&mut ctx, position, device)
                    .then(|| t.info().id)
            })
    }

    /// Gives one tool a gesture. Returns whether it took it.
    pub fn give(
        &mut self,
        tool: &str,
        gesture: &Gesture,
        session: &mut Session,
        scene: &mut dyn Scene,
        view: &ViewState,
    ) -> Result<bool> {
        if matches!(gesture, Gesture::DragBegin { .. }) {
            session.over_handle = false;
        }
        let mut ctx = ToolContext {
            session,
            scene,
            view,
        };
        let Some(tool) = self.tools.iter_mut().find(|t| t.info().id == tool) else {
            return Ok(false);
        };
        let taken = tool.on_gesture(&mut ctx, gesture)?;
        let tool = taken.then_some(tool.info().id);
        self.drags_with(tool, gesture);
        Ok(taken)
    }

    /// Reads the frame's change notices: a change to the stage's structure
    /// indexes the movers again and bumps the epoch tools cache on.
    fn absorb_changes(&mut self, session: &mut Session, scene: &mut dyn Scene) {
        for change in session.changes.drain() {
            // Muting a layer recomposes the stage, so it counts as structure.
            if change.kind == ovrig_types::ChangeKind::Rig
                || change.kind == ovrig_types::ChangeKind::Structure
                || change.kind == ovrig_types::ChangeKind::Layers
            {
                self.index = MoverSpaceIndex::build(scene);
                session.structure_epoch += 1;
            }
        }
    }

    /// Runs a command on the modal panel an active tool has open: `dismiss`
    /// puts it away, as Escape does. Returns whether one took it.
    pub fn command_modal(
        &mut self,
        command: &str,
        session: &mut Session,
        scene: &mut dyn Scene,
        view: &ViewState,
    ) -> Result<bool> {
        let active = self.active(session).clone();
        let mut ctx = ToolContext {
            session,
            scene,
            view,
        };
        for tool in self
            .tools
            .iter_mut()
            .filter(|t| active.tools.contains(&t.info().id) && t.modal())
        {
            if tool.on_command(&mut ctx, command)? {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// Whether an active tool has a panel open that everything else waits
    /// behind ([`Tool::modal`]).
    pub fn modal(&self, session: &Session) -> bool {
        let active = self.active(session);
        self.tools
            .iter()
            .any(|t| active.tools.contains(&t.info().id) && t.modal())
    }

    /// Takes the tool `id` from another host in place of this one's own:
    /// what outlives a stage (the File tool's storage, and the lease on a
    /// downloaded stage's file) moves to the host built for the next stage.
    pub fn keep_tool(&mut self, from: &mut Host, id: &str) {
        let find = |host: &Host| host.tools.iter().position(|t| t.info().id == id);
        if let (Some(mine), Some(theirs)) = (find(self), find(from)) {
            std::mem::swap(&mut self.tools[mine], &mut from.tools[theirs]);
            self.tools[mine].stage_opened();
        }
    }

    /// Whether an active tool has a text field open, so the keyboard should
    /// type into it rather than run hotkeys.
    pub fn wants_text(&self, session: &Session) -> bool {
        let active = self.active(session);
        self.tools
            .iter()
            .any(|t| active.tools.contains(&t.info().id) && (t.wants_text() || t.wants_keys()))
    }

    /// The text fields on show, with their tool, their place among its fields
    /// and whether each has the keyboard. Behind a modal panel there is only
    /// what is on that, and a panel in front comes before the others.
    pub fn text_fields(&self, session: &Session, window: Option<Panel>) -> Vec<Field<'_>> {
        let active = self.active(session);
        let modal = self.modal(session);
        let mut fields = Vec::new();
        for front in [true, false] {
            for tool in &self.tools {
                let id = tool.info().id;
                if tool.front() != front
                    || !active.tools.contains(&id)
                    || (modal && window.is_none() && !tool.modal())
                {
                    continue;
                }
                let its = tool.text_fields(window).into_iter().enumerate();
                fields.extend(its.map(|(at, (field, typed))| Field {
                    tool: id,
                    at,
                    field,
                    typed,
                }));
            }
        }
        fields
    }

    /// Whether another tool's panel is over one of [`Host::text_fields`] at a
    /// place: a press there is that panel's. Which is on top goes as for an X
    /// ([`Host::closer_at`]), and of two alike the one drawn last.
    pub fn covered(&self, field: &Field<'_>, at: Vec2) -> bool {
        let place = |id: &str| {
            let n = self.tools.iter().position(|t| t.info().id == id);
            let n = n.unwrap_or_default();
            let layers = self
                .closers
                .iter()
                .filter(|x| x.tool == id)
                .map(|x| x.layer);
            let layer = layers.max().unwrap_or(layers::HUD + 4);
            let tool = self.tools.get(n);
            let rank = tool.map(|t| (t.modal(), t.front()));
            (rank, layer, n)
        };
        let own = place(field.tool);
        let mut its = self.panels.iter().filter(|(tool, _)| *tool == field.tool);
        // A finger's room round an X can reach past the panel it is on.
        let on = its.any(|(_, part)| part.contains(at))
            || field.field.frame().is_some_and(|frame| frame.contains(at));
        let mut others = self.panels.iter().filter(|(tool, _)| *tool != field.tool);
        others.any(|(tool, part)| part.contains(at) && (!on || place(tool) > own))
    }

    /// Gives the keyboard to one of [`Host::text_fields`].
    pub fn focus_field(&mut self, window: Option<Panel>, tool: &str, at: usize) {
        if let Some(tool) = self.tools.iter_mut().find(|t| t.info().id == tool) {
            tool.focus_field(window, at);
        }
    }

    /// A tap or a drag began at `position`: an active tool whose focused
    /// editor is elsewhere gives the keyboard up ([`Tool::blur`]).
    pub fn blur(
        &mut self,
        session: &Session,
        pane: ovrig_types::Rect,
        position: ovrig_types::Vec2,
    ) {
        let active = self.active(session).clone();
        for tool in self
            .tools
            .iter_mut()
            .filter(|t| active.tools.contains(&t.info().id))
        {
            tool.blur(pane, position);
        }
    }

    /// Whether an active tool has an editor focused that takes every key
    /// ([`Tool::wants_keys`]).
    pub fn wants_keys(&self, session: &Session) -> bool {
        let active = self.active(session);
        self.tools
            .iter()
            .any(|t| active.tools.contains(&t.info().id) && t.wants_keys())
    }

    /// Sends a key press to the active tool whose editor is focused.
    pub fn key(
        &mut self,
        chord: &ovrig_input::KeyChord,
        session: &mut Session,
        scene: &mut dyn Scene,
        view: &ViewState,
    ) -> Result<()> {
        let active = self.active(session).clone();
        let mut ctx = ToolContext {
            session,
            scene,
            view,
        };
        for tool in self
            .tools
            .iter_mut()
            .filter(|t| active.tools.contains(&t.info().id) && t.wants_keys())
        {
            tool.on_key(&mut ctx, chord)?;
        }
        Ok(())
    }

    /// A tool's line on its own state ([`Tool::describe`]), by its id. Of
    /// `panels` it is the X of each panel on show: `weights/close`.
    pub fn describe(&self, id: &str) -> Option<String> {
        if id == "panels" {
            let each = self
                .closers
                .iter()
                .map(|x| format!("{}/{}", x.tool, x.what));
            return Some(each.collect::<Vec<_>>().join(" "));
        }
        self.tools
            .iter()
            .find(|t| t.info().id == id)
            .and_then(|t| t.describe())
    }

    /// Where something on a tool's panel is ([`Tool::target`]), by the
    /// tool's id and the tool's name for it.
    pub fn target(
        &mut self,
        id: &str,
        pane: ovrig_types::Rect,
        what: &str,
    ) -> Option<ovrig_types::Vec2> {
        if let Some(x) = self
            .closers
            .iter()
            .rev()
            .find(|x| x.tool == id && x.what == what)
        {
            return Some(x.at);
        }
        self.tools
            .iter_mut()
            .find(|t| t.info().id == id)
            .and_then(|t| t.target(pane, what))
    }

    /// Sends a text edit to the active tool whose field is open. Returns
    /// whether one took it.
    pub fn text(
        &mut self,
        input: &TextInput,
        session: &mut Session,
        scene: &mut dyn Scene,
        view: &ViewState,
    ) -> Result<bool> {
        let active = self.active(session).clone();
        let mut ctx = ToolContext {
            session,
            scene,
            view,
        };
        for tool in self
            .tools
            .iter_mut()
            .filter(|t| active.tools.contains(&t.info().id) && (t.wants_text() || t.wants_keys()))
        {
            if tool.on_text(&mut ctx, input)? {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// The active tool whose panel `panel` is, if the workspace has it.
    fn owner(&mut self, session: &Session, panel: Panel) -> Option<&mut Box<dyn Tool>> {
        let active = self.active(session).tools.clone();
        self.tools
            .iter_mut()
            .find(|t| active.contains(&t.info().id) && t.windows().contains(&panel))
    }

    fn owner_ref(&self, session: &Session, panel: Panel) -> Option<&dyn Tool> {
        let active = self.active(session);
        self.tools
            .iter()
            .find(|t| active.tools.contains(&t.info().id) && t.windows().contains(&panel))
            .map(|t| t.as_ref())
    }

    /// Whether `panel` has anything to show in its own window: its tool is
    /// in the workspace and the panel is open.
    pub fn window_shown(&self, session: &Session, panel: Panel) -> bool {
        self.owner_ref(session, panel)
            .is_some_and(|t| t.window_shown(session, panel))
    }

    /// Draws `panel` over the whole of its window, `view.rect`.
    pub fn draw_window(
        &mut self,
        panel: Panel,
        session: &mut Session,
        scene: &mut dyn Scene,
        view: &ViewState,
        list: &mut ovrig_types::draw::DrawList,
    ) -> Result<()> {
        let Some(tool) = self.owner(session, panel) else {
            return Ok(());
        };
        let mut ctx = ToolContext {
            session,
            scene,
            view,
        };
        tool.draw_window(&mut ctx, panel, list)
    }

    /// Sends a gesture in `panel`'s window to its tool. Returns whether it
    /// was taken.
    pub fn window_gesture(
        &mut self,
        panel: Panel,
        gesture: &Gesture,
        session: &mut Session,
        scene: &mut dyn Scene,
        view: &ViewState,
    ) -> Result<bool> {
        let Some(tool) = self.owner(session, panel) else {
            return Ok(false);
        };
        let mut ctx = ToolContext {
            session: &mut *session,
            scene: &mut *scene,
            view,
        };
        let taken = tool.window_gesture(&mut ctx, panel, gesture)?;
        self.absorb_changes(session, scene);
        Ok(taken)
    }

    /// Whether `panel`'s window takes every key ([`Tool::window_keys`]).
    pub fn window_keys(&self, session: &Session, panel: Panel) -> bool {
        self.owner_ref(session, panel)
            .is_some_and(|t| t.window_keys(panel))
    }

    /// Whether `panel`'s window has a text field open.
    pub fn window_wants_text(&self, session: &Session, panel: Panel) -> bool {
        self.owner_ref(session, panel)
            .is_some_and(|t| t.window_wants_text(panel))
    }

    /// Sends a key pressed in `panel`'s window to its tool. Returns whether
    /// the panel took it.
    pub fn window_key(
        &mut self,
        panel: Panel,
        chord: &ovrig_input::KeyChord,
        session: &mut Session,
        scene: &mut dyn Scene,
        view: &ViewState,
    ) -> Result<bool> {
        let Some(tool) = self.owner(session, panel) else {
            return Ok(false);
        };
        let mut ctx = ToolContext {
            session: &mut *session,
            scene: &mut *scene,
            view,
        };
        let taken = tool.window_key(&mut ctx, panel, chord)?;
        self.absorb_changes(session, scene);
        Ok(taken)
    }

    /// Sends what the keyboard typed in `panel`'s window to its tool.
    pub fn window_text(
        &mut self,
        panel: Panel,
        input: &TextInput,
        session: &mut Session,
        scene: &mut dyn Scene,
        view: &ViewState,
    ) -> Result<bool> {
        let Some(tool) = self.owner(session, panel) else {
            return Ok(false);
        };
        let mut ctx = ToolContext {
            session: &mut *session,
            scene: &mut *scene,
            view,
        };
        let taken = tool.window_text(&mut ctx, panel, input)?;
        self.absorb_changes(session, scene);
        Ok(taken)
    }

    /// `panel`'s window got or lost the keyboard.
    pub fn window_focus(&mut self, session: &Session, panel: Panel, focused: bool) {
        if let Some(tool) = self.owner(session, panel) {
            tool.window_focus(panel, focused);
        }
    }

    /// Where something on `panel` is in its window of size `rect`.
    pub fn window_target(
        &mut self,
        session: &Session,
        panel: Panel,
        rect: ovrig_types::Rect,
        what: &str,
    ) -> Option<ovrig_types::Vec2> {
        self.owner(session, panel)?.window_target(panel, rect, what)
    }

    /// Lets the active tools draw.
    pub fn draw(
        &mut self,
        session: &mut Session,
        scene: &mut dyn Scene,
        viewport: &mut Viewport,
    ) -> Result<()> {
        let active = self.active(session).clone();
        viewport.dim_scene = 0.0;
        viewport.claims.clear();
        viewport.closers.clear();
        viewport.tap_claims.clear();
        viewport.middle_claim = false;
        session.notice = None;
        self.panels.clear();
        let view = viewport.view().clone();
        let mut ctx = ToolContext {
            session,
            scene,
            view: &view,
        };
        // What the workspace before leaves is gone before this one is drawn.
        if self.drawn != active.id {
            let before = self.workspaces.iter().find(|w| w.id == self.drawn);
            self.leaving
                .extend(before.iter().flat_map(|w| w.tools.iter().copied()));
            self.drawn = active.id;
        }
        self.leaving.retain(|id| !active.tools.contains(id));
        for id in std::mem::take(&mut self.leaving) {
            if let Some(tool) = self.tools.iter_mut().find(|t| t.info().id == id) {
                if !tool.put_away(&mut ctx)? {
                    self.leaving.push(id);
                }
            }
        }
        for tool in self
            .tools
            .iter_mut()
            .filter(|t| active.tools.contains(&t.info().id))
        {
            if aside(tool.as_ref(), ctx.session) {
                continue;
            }
            let (claims, closers) = (viewport.claims.len(), viewport.closers.len());
            tool.draw(&mut ctx, viewport)?;
            let id = tool.info().id;
            for closer in &mut viewport.closers[closers..] {
                closer.tool = id;
                let held = self.held_x.filter(|held| held.at == closer.at);
                let hot = self
                    .pointer
                    .is_some_and(|at| closer.hit(at, PointerDevice::Mouse));
                let pressed = held.is_some_and(|held| held.on);
                closer.draw(&mut viewport.editor_overlay, hot, pressed);
            }
            let panels = viewport.claims.get(claims..).unwrap_or_default();
            self.panels.extend(panels.iter().map(|part| (id, *part)));
        }
        self.closers.clone_from(&viewport.closers);
        // One that came back another way needs no row.
        let closers = &self.closers;
        self.closed
            .retain(|(_, _, back)| !closers.iter().any(|x| x.command == back.command));
        ctx.session.panels.clone_from(&viewport.claims);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ovrig_scene::NullScene;

    #[test]
    fn with_no_field_open_text_reaches_no_tool() {
        let mut scene = NullScene::new();
        let mut host = Host::new(&scene).unwrap();
        let mut session = Session::new(scene.time_range());
        for workspace in ["animate", "rig.prim_layer", "rig.rig", "rig.graph"] {
            host.switch(&mut session, workspace).unwrap();
            assert!(!host.wants_text(&session));
            let taken = host
                .text(
                    &TextInput::Insert("a".into()),
                    &mut session,
                    &mut scene,
                    &ViewState::default(),
                )
                .unwrap();
            assert!(!taken, "keys stay hotkeys in {workspace}");
        }
    }

    #[test]
    fn structural_changes_bump_the_epoch_tools_cache_on() {
        let mut scene = NullScene::new();
        let mut host = Host::new(&scene).unwrap();
        let mut session = Session::new(scene.time_range());
        session.changes.push(vec![ovrig_types::Change {
            kind: ovrig_types::ChangeKind::Values,
            prim: PathId::INVALID,
        }]);
        host.dispatch(Vec::new(), &mut session, &mut scene, &ViewState::default())
            .unwrap();
        assert_eq!(session.structure_epoch, 0);
        session.changes.push(vec![ovrig_types::Change {
            kind: ovrig_types::ChangeKind::Structure,
            prim: PathId::INVALID,
        }]);
        host.dispatch(Vec::new(), &mut session, &mut scene, &ViewState::default())
            .unwrap();
        assert_eq!(session.structure_epoch, 1);
    }

    #[test]
    fn every_workspace_tool_exists_and_animate_is_default() {
        let scene = NullScene::new();
        let host = Host::new(&scene).unwrap();
        let session = Session::new(scene.time_range());
        assert_eq!(host.active(&session).focus, Focus::Animate);
        assert_eq!(host.workspaces().len(), 4);
    }

    #[test]
    fn a_command_reports_whether_a_tool_took_it() {
        let mut scene = NullScene::new();
        let mut host = Host::new(&scene).unwrap();
        let mut session = Session::new(scene.time_range());
        let view = ViewState::default();
        // Closed, the graph editor leaves F to the viewport.
        let frame = "graph_editor.frame_selected";
        assert!(!host
            .command(frame, &mut session, &mut scene, &view)
            .unwrap());
        let toggle = "graph_editor.toggle";
        assert!(host
            .command(toggle, &mut session, &mut scene, &view)
            .unwrap());
        assert!(host
            .command(frame, &mut session, &mut scene, &view)
            .unwrap());
        assert!(!host
            .command("nobody.here", &mut session, &mut scene, &view)
            .unwrap());
    }

    #[test]
    fn picking_a_mover_in_a_rig_workspace_indexes_its_space() {
        let mut scene = NullScene::new();
        let mut host = Host::new(&scene).unwrap();
        let mut session = Session::new(scene.time_range());
        let pole = scene.path_id("/Rig/Arm_L/pole_ctl").unwrap();
        let clavicle = scene.path_id("/Rig/Clavicle_L").unwrap();

        host.dispatch(
            vec![ViewportEvent::Picked {
                prims: vec![pole],
                mode: SelectMode::Replace,
            }],
            &mut session,
            &mut scene,
            &ViewState::default(),
        )
        .unwrap();
        assert_eq!(session.indexed_space, None, "Animate does not index");

        host.switch(&mut session, "rig.rig").unwrap();
        host.dispatch(
            vec![ViewportEvent::Picked {
                prims: vec![pole],
                mode: SelectMode::Replace,
            }],
            &mut session,
            &mut scene,
            &ViewState::default(),
        )
        .unwrap();
        assert_eq!(session.indexed_space, Some(clavicle));

        host.dispatch(
            vec![ViewportEvent::MenuChosen("workspace.animate".into())],
            &mut session,
            &mut scene,
            &ViewState::default(),
        )
        .unwrap();
        assert_eq!(session.workspace, "animate");
        assert_eq!(session.indexed_space, None);
    }

    #[test]
    fn index_groups_movers_by_space() {
        let mut scene = NullScene::new();
        let index = MoverSpaceIndex::build(&scene);
        let clavicle = scene.path_id("/Rig/Clavicle_L").unwrap();
        let rig = scene.path_id("/Rig").unwrap();
        assert_eq!(index.members(clavicle).len(), 3);
        assert_eq!(index.members(rig).len(), 3);
        assert_eq!(index.space_of(clavicle), Some(rig));
    }

    #[test]
    fn the_key_lane_follows_the_selection_and_playback_runs_from_the_menu() {
        let mut scene = NullScene::new();
        let mut host = Host::new(&scene).unwrap();
        let mut session = Session::new(scene.time_range());
        let hand = scene.path_id("/Rig/Arm_L/hand_ctl").unwrap();
        let tx = scene.path_id("/Rig/Arm_L/hand_ctl.avars:tx").unwrap();
        scene
            .apply(&Transaction {
                label: "Key".into(),
                commands: vec![Command::SetValues {
                    attribute: tx,
                    time: 10.0,
                    values: vec![1.0],
                }],
            })
            .unwrap();
        session.selection.apply(SelectMode::Replace, &[hand]);
        let mut timeline = Timeline::new(ovrig_types::Rect::from_xywh(0.0, 0.0, 100.0, 96.0));
        host.configure_timeline(&session, &scene, session.selection.items(), &mut timeline);
        assert!(timeline.lanes.contains(&Lane::Keys(vec![10.0])));

        let menu = host.menu(&session);
        let playback = menu.iter().find(|i| i.id == "playback").unwrap();
        assert_eq!(playback.children[0].label, "Play");
        let chosen = |id: &str| vec![ViewportEvent::MenuChosen(id.into())];
        let view = ViewState::default();
        host.dispatch(chosen("playback.play"), &mut session, &mut scene, &view)
            .unwrap();
        assert!(session.playing);
        host.dispatch(chosen("playback.rate"), &mut session, &mut scene, &view)
            .unwrap();
        assert_eq!(session.rate, PlaybackRate::EveryFrame);
        host.dispatch(chosen("playback.last"), &mut session, &mut scene, &view)
            .unwrap();
        assert!(!session.playing);
        assert_eq!(session.time(), session.play_range().1);
    }

    #[test]
    fn the_history_pucks_undo_and_redo_a_step_and_do_nothing_without_one() {
        let mut scene = NullScene::new();
        let mut host = Host::new(&scene).unwrap();
        let mut session = Session::new(scene.time_range());
        let hand = scene.path_id("/Rig/hand_ctl").unwrap();
        session.selection.apply(SelectMode::Replace, &[hand]);
        // A puck steps nothing itself: the step waits for the commit thread.
        let mut tap = |id: &str, session: &mut Session, scene: &mut NullScene| {
            let before = scene.authored();
            let chosen = vec![ViewportEvent::MenuChosen(id.into())];
            host.dispatch(chosen, session, scene, &ViewState::default())
                .unwrap();
            assert_eq!(scene.authored(), before);
            assert!(session.unsettled());
            ovrig_scene::land_here(scene, session)
        };
        let nothing = tap(ovrig_viewport::UNDO, &mut session, &mut scene).unwrap_err();
        assert_eq!(nothing.status, ovrig_types::Status::NotFound);
        let authored = scene.authored();
        let rz = scene.path_id("/Rig/Arm_L/hand_ctl.avars:rz").unwrap();
        scene
            .apply(&Transaction {
                label: "Set rz".into(),
                commands: vec![Command::SetValues {
                    attribute: rz,
                    time: 10.0,
                    values: vec![4.0],
                }],
            })
            .unwrap();
        session.history.record("Set rz");
        assert_eq!(session.history.undo_depth(), 1);
        tap(ovrig_viewport::UNDO, &mut session, &mut scene).unwrap();
        assert_eq!(session.history.undo_depth(), 0);
        assert_eq!(session.history.redo_depth(), 1);
        assert!(scene.authored() > authored + 1, "the scene took it back");
        tap(ovrig_viewport::REDO, &mut session, &mut scene).unwrap();
        assert_eq!(session.history.undo_depth(), 1);
        tap(ovrig_viewport::REDO, &mut session, &mut scene).unwrap_err();
        assert_eq!(session.history.undo_depth(), 1);
    }

    fn wedges(host: &Host, session: &Session) -> Vec<String> {
        host.menu(session).into_iter().map(|i| i.label).collect()
    }

    /// A wedge of the Inspect wedge.
    fn inspected(host: &Host, session: &Session, id: &str) -> MenuItem {
        let menu = host.menu(session);
        let inspect = menu.into_iter().find(|i| i.id == "inspect").unwrap();
        inspect.children.into_iter().find(|i| i.id == id).unwrap()
    }

    fn aimed(workspace: &'static str, path: &str) -> (NullScene, Host, Session) {
        let mut scene = NullScene::new();
        let mut host = Host::new(&scene).unwrap();
        let mut session = Session::new(scene.time_range());
        session.workspace = workspace;
        let prim = scene.path_id(path).unwrap();
        session.selection.apply(SelectMode::Replace, &[prim]);
        host.menu_opening(&mut session, &mut scene, &ViewState::default());
        (scene, host, session)
    }

    #[test]
    fn the_rig_menu_on_a_mesh_has_a_place_for_each_wedge() {
        let (_scene, host, session) = aimed("rig.rig", "/Model/Body");
        assert_eq!(
            wedges(&host, &session),
            [
                "Sculpt",
                "Add operator",
                "Weights",
                "Inspect",
                "Gizmo",
                "File",
                "Playback",
                "Workspace"
            ]
        );
        let menu = host.menu(&session);
        let inspect = menu.iter().find(|i| i.id == "inspect").unwrap();
        // The profiler joins the exec stack there once it has read a rig.
        let inspected: Vec<&str> = inspect.children.iter().map(|i| i.id.as_str()).collect();
        assert_eq!(inspected, INSPECTED[..3]);
    }

    #[test]
    fn the_file_wedge_is_on_every_menu() {
        for workspace in ["rig.prim_layer", "rig.rig", "rig.graph"] {
            let (_scene, host, session) = aimed(workspace, "/Model/Body");
            let menu = wedges(&host, &session);
            assert!(menu.contains(&"File".to_string()), "{workspace}: {menu:?}");
            assert!(menu.len() <= 8, "{workspace}: {menu:?}");
        }
        let (_scene, host, session) = aimed("animate", "/Model/Body");
        let menu = host.menu(&session);
        assert!(menu.iter().any(|i| i.id == "file"));
        assert!(menu.iter().all(|i| i.id != "operators.add"));
        // What is selected has its properties to edit, and nothing of the
        // rigging menus'.
        let rows = host.menu_rows(&session);
        let labels: Vec<&str> = rows.iter().map(|r| r.label.as_str()).collect();
        assert_eq!(labels, ["Properties", "Fix the shape here"]);
    }

    #[test]
    fn the_list_is_the_meshs_operators_and_an_open_one_carries_its_tools() {
        let (mut scene, mut host, mut session) = aimed("rig.rig", "/Model/Body");
        let labels = |host: &Host, session: &Session| -> Vec<String> {
            let rows = host.menu_rows(session);
            rows.iter().map(|r| r.label.clone()).collect()
        };
        assert_eq!(
            labels(&host, &session),
            [
                "Properties",
                "Picker",
                "Touch Pose",
                "Shapes here",
                "ElbowBulge_L",
                "New shape at this pose",
                "Sculpt the mesh itself",
                "Subsets",
                "Operators on Body",
                "skin",
                "bulge",
                "smooth"
            ]
        );
        // A tap on the blend shape operator opens it: its tools, and no
        // one else's.
        let view = ViewState::default();
        let bulge = host.menu_rows(&session)[10].id.clone();
        host.dispatch(
            vec![ViewportEvent::MenuChosen(bulge)],
            &mut session,
            &mut scene,
            &view,
        )
        .unwrap();
        host.menu_opening(&mut session, &mut scene, &view);
        // The menu is still about the body: the app keeps its selection.
        assert_eq!(
            labels(&host, &session),
            [
                "Properties",
                "Picker",
                "Touch Pose",
                "Shapes here",
                "ElbowBulge_L",
                "New shape at this pose",
                "Sculpt the mesh itself",
                "Subsets",
                "Operators on Body",
                "skin",
                "bulge",
                "Edit shapes",
                "Firing poses",
                "Weights",
                "smooth"
            ]
        );
        let rows = host.menu_rows(&session);
        assert!(rows[11].sub && rows[12].sub && rows[13].sub && !rows[14].sub);
        assert_eq!(rows[10].open, Some(true));
        assert_eq!(rows[9].open, Some(false));
    }

    #[test]
    fn a_row_and_its_dot_run_as_menu_commands() {
        let (mut scene, mut host, mut session) = aimed("rig.rig", "/Model/Body");
        let rows = host.menu_rows(&session);
        let skin = rows.iter().find(|r| r.label == "skin").unwrap().clone();
        let view = ViewState::default();
        let chosen = |id: &str| vec![ViewportEvent::MenuChosen(id.into())];
        host.dispatch(chosen(&skin.toggle), &mut session, &mut scene, &view)
            .unwrap();
        host.menu_opening(&mut session, &mut scene, &view);
        let rows = host.menu_rows(&session);
        let after = rows.iter().find(|r| r.label == "skin").unwrap();
        assert_eq!((skin.state, after.state), (Some(true), Some(false)));
        host.dispatch(chosen(&skin.id), &mut session, &mut scene, &view)
            .unwrap();
        let mover = scene.path_id("/Rig/Deform/skin").unwrap();
        assert_eq!(session.selection.items(), [mover]);
        // The panels the list once carried are on the wheel.
        let deformers = inspected(&host, &session, "deformer_toggles");
        assert_eq!(deformers.children[0].id, "deformer_toggles.panel");
        assert_eq!(deformers.children[0].label, "Hide panel");
        host.dispatch(
            chosen("deformer_toggles.panel"),
            &mut session,
            &mut scene,
            &view,
        )
        .unwrap();
        host.menu_opening(&mut session, &mut scene, &view);
        let deformers = inspected(&host, &session, "deformer_toggles");
        assert_eq!(deformers.children[0].label, "Show panel");
    }

    #[test]
    fn the_materials_row_is_there_where_the_renderer_can_do_without_them() {
        let mut scene = NullScene::new();
        let mut session = Session::new(scene.time_range());
        let mut host = Host::new(&scene).unwrap();
        let view = ViewState::default();
        let row = |host: &Host, session: &Session| {
            let rows = host.menu_rows(session);
            rows.into_iter().find(|row| row.id == MATERIALS)
        };
        for id in ["animate", "rig.rig", "rig.prim_layer"] {
            host.switch(&mut session, id).unwrap();
            session.materials_offered = false;
            assert_eq!(row(&host, &session), None);
            session.materials_offered = true;
            for on in [true, false] {
                let row = row(&host, &session).unwrap();
                assert_eq!((row.state, row.stays), (Some(on), true), "{id}");
                let chosen = vec![ViewportEvent::MenuChosen(MATERIALS.into())];
                host.dispatch(chosen, &mut session, &mut scene, &view)
                    .unwrap();
            }
        }
    }

    #[test]
    fn menu_ends_with_the_workspace_ring() {
        let scene = NullScene::new();
        let host = Host::new(&scene).unwrap();
        let session = Session::new(scene.time_range());
        let menu = host.menu(&session);
        assert_eq!(menu.last().unwrap().id, "workspace");
        assert_eq!(menu.last().unwrap().children.len(), 4);
    }

    /// A tool with a button held under a finger, in the place of another.
    struct Holds(
        ovrig_tools::ToolInfo,
        std::rc::Rc<std::cell::RefCell<Vec<Gesture>>>,
    );

    impl Tool for Holds {
        fn info(&self) -> &ovrig_tools::ToolInfo {
            &self.0
        }
        fn claims_press(
            &mut self,
            _ctx: &mut ToolContext<'_>,
            position: Vec2,
            device: PointerDevice,
        ) -> bool {
            device == PointerDevice::Touch && position.x < 50.0
        }
        fn takes_back(&self) -> bool {
            true
        }
        fn on_gesture(&mut self, _ctx: &mut ToolContext<'_>, gesture: &Gesture) -> Result<bool> {
            self.1.borrow_mut().push(gesture.clone());
            Ok(true)
        }
    }

    #[test]
    fn a_press_is_sent_to_the_tool_that_claims_it_and_to_no_other() {
        let mut scene = NullScene::new();
        let mut session = Session::new(scene.time_range());
        let mut host = Host::new(&scene).unwrap();
        let view = ViewState::default();
        let mut asks = |host: &mut Host, session: &mut Session, x: f32, device| {
            host.claims_press(Vec2::new(x, 0.0), device, session, &mut scene, &view)
        };
        let touch = PointerDevice::Touch;
        session.workspace = "rig.rig";
        assert_eq!(asks(&mut host, &mut session, 9.0, touch), None);
        assert!(!host.takes_back(&session), "no tool does unless it says so");
        let got = std::rc::Rc::default();
        let at = host
            .tools
            .iter()
            .position(|t| t.info().id == "weights")
            .unwrap();
        host.tools[at] = Box::new(Holds(ovrig_tools::weights::INFO, std::rc::Rc::clone(&got)));
        assert_eq!(asks(&mut host, &mut session, 9.0, touch), Some("weights"));
        assert_eq!(asks(&mut host, &mut session, 99.0, touch), None);
        assert_eq!(asks(&mut host, &mut session, 9.0, PointerDevice::Pen), None);
        assert!(host.takes_back(&session));
        session.workspace = "animate";
        assert!(!host.takes_back(&session));
        assert_eq!(asks(&mut host, &mut session, 9.0, touch), None);
        // It hears that the finger is up wherever it has gone since.
        let up = Gesture::Release {
            contact: 1,
            device: touch,
            cancelled: true,
        };
        host.give("weights", &up, &mut session, &mut scene, &view)
            .unwrap();
        assert_eq!(*got.borrow(), [up]);
    }
}
