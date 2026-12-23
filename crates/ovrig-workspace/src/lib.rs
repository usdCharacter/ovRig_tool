//! Workspaces.
//!
//! A workspace is a saved viewport mode: which tools are on the marking
//! menu, which HUDs and overlays draw, which timeline lanes are open. There
//! is one animation workspace and three rigging workspaces. In a Rig
//! workspace, picking a mover indexes the workspace off that mover's rigExec
//! space ([`MoverSpaceIndex`]): the graph and exec stack scope to it and the
//! HUDs name it. The [`Host`] routes viewport events to the active
//! workspace's tools.

mod remodel;
pub use remodel::{TIMELINE, VIEWPORT};

use ovrig_core::{Command, Panel, PlaybackRate, SelectMode, Session, Transaction, WorkspaceId};
use ovrig_input::{Gesture, InputMap, TextInput};
use ovrig_overlay::{MenuContent, MenuItem, MenuRow};
use ovrig_scene::{AvarIds, Scene};
use ovrig_timeline::{Lane, Timeline};
use ovrig_tools::assistant::toolbox::NEVER_RUN;
use ovrig_tools::{catalogue, AppAnswer, AppRequest, Tool, ToolContext, UNLISTED};
use ovrig_types::{Error, PathId, Result, Status};
use ovrig_viewport::{ViewState, Viewport, ViewportEvent};
use remodel::Aim;
use std::collections::BTreeMap;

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
                "layer_stack",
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
                "control_wires",
                "layer_stack",
                "layer_opinions",
                "composition_arcs",
                "subsets",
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
                "gizmo",
                "control_wires",
                "exec_stack",
                "deformer_toggles",
                "weights",
                "subsets",
                "shape_editor",
                "profiler",
                "layer_stack",
                "layer_opinions",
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
                "control_wires",
                "outliner",
                "layer_stack",
                "layer_opinions",
                "file",
                "assistant",
            ],
            lanes: vec![],
            indexes_mover_space: true,
        },
    ]
}

/// The tool whose rows are the operators on the menu's mesh.
/// The wedge that adds an operator.
const ADD_OPERATOR: &str = "operators.add";
/// Frames the selection: the F key, which no tool owns.
const FRAME: &str = "view.frame";
/// The wedges that share the Inspect wedge.
const INSPECTED: [&str; 2] = ["exec_stack", "profiler"];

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
    /// The workspaces without the assistant, which its own hand works in.
    without: Vec<Workspace>,
    /// What is done now is done by the assistant's hand.
    hand: bool,
    /// The assistant's claims on the viewport in the last frame.
    consoles: Vec<ovrig_types::Rect>,
    /// What a tool asked that the app itself answers, and which tool.
    wanted: Option<(usize, AppRequest)>,
    /// The UI as the assistant changed it, and the hotkeys with that.
    changed: remodel::Changed,
    keys: InputMap,
    /// The app's room, the viewport and the timeline together, in the
    /// viewport's pixels: what places are told in, 0 to 1 across and down.
    pub window: ovrig_types::Rect,
}

const ASSISTANT: &str = "assistant";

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
        let mut without = workspaces.clone();
        for workspace in &mut without {
            workspace.tools.retain(|id| *id != ASSISTANT);
        }
        Ok(Host {
            workspaces,
            tools,
            index: MoverSpaceIndex::build(scene),
            without,
            hand: false,
            consoles: Vec::new(),
            wanted: None,
            changed: remodel::Changed::default(),
            keys: InputMap::default(),
            window: ovrig_types::Rect::default(),
        })
    }

    /// The workspace definitions.
    pub fn workspaces(&self) -> &[Workspace] {
        &self.workspaces
    }

    fn active(&self, session: &Session) -> &Workspace {
        let workspaces = match self.hand {
            true => &self.without,
            false => &self.workspaces,
        };
        workspaces
            .iter()
            .find(|w| w.id == session.workspace)
            .unwrap_or(&workspaces[0])
    }

    /// Says whose input comes next: the assistant's hand or the user's. Its
    /// own console is not there for the hand, neither to press nor to type
    /// into, so it cannot turn its own Edits switch on.
    pub fn set_hand(&mut self, on: bool) {
        self.hand = on;
    }

    /// Where the assistant's console and panels are.
    pub fn consoles(&self) -> &[ovrig_types::Rect] {
        &self.consoles
    }

    /// Whether only the user may press at `at`, or type when there is no
    /// `at` ([`Tool::users_own`]).
    pub fn users_own(
        &self,
        session: &Session,
        window: Option<Panel>,
        pane: ovrig_types::Rect,
        at: Option<ovrig_types::Vec2>,
    ) -> bool {
        let active = self.active(session);
        self.tools
            .iter()
            .filter(|t| active.tools.contains(&t.info().id))
            .any(|t| {
                // Wherever it was moved to and whatever it says now.
                let laid = at.map(|at| self.changed.inward(t.info().id, window, at));
                match laid {
                    Some(None) => false,
                    Some(at) => t.users_own(window, pane, at),
                    None => t.users_own(window, pane, None),
                }
            })
    }

    /// What a tool has asked that the app answers, with
    /// [`Host::answer_wanted`].
    pub fn wanted(&self) -> Option<&AppRequest> {
        self.wanted.as_ref().map(|(_, request)| request)
    }

    /// Answers [`Host::wanted`], unless the tool has given up on it.
    pub fn answer_wanted(
        &mut self,
        session: &mut Session,
        scene: &mut dyn Scene,
        view: &ViewState,
        answer: std::result::Result<AppAnswer, String>,
    ) {
        let Some((i, request)) = self.wanted.take() else {
            return;
        };
        if self.tools[i].asks_app() == Some(request) {
            let mut ctx = ToolContext {
                session,
                scene,
                view,
            };
            self.tools[i].app_answers(&mut ctx, answer);
        }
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
    /// shows at once, so none is folded away: adding an operator leads it,
    /// and the exec stack and the profiler, which are read more than they
    /// are reached for, share the Inspect wedge.
    pub fn menu(&self, session: &Session) -> Vec<MenuItem> {
        self.changed.model.menu(self.built_menu(session))
    }

    /// The menu as the app has it, before any change to it.
    fn built_menu(&self, session: &Session) -> Vec<MenuItem> {
        let active = self.active(session);
        let mut items: Vec<MenuItem> = self
            .tools
            .iter()
            .filter(|t| active.tools.contains(&t.info().id))
            .flat_map(|t| t.menu_items(session))
            .collect();
        if let Some(add) = items.iter().position(|i| i.id == ADD_OPERATOR) {
            let add = items.remove(add);
            items.insert(0, add);
        }
        if let Some(first) = items
            .iter()
            .position(|i| INSPECTED.contains(&i.id.as_str()))
        {
            let (inspected, rest): (Vec<MenuItem>, Vec<MenuItem>) = items
                .into_iter()
                .partition(|i| INSPECTED.contains(&i.id.as_str()));
            items = rest;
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
        self.changed.model.rows(self.built_rows(session))
    }

    fn built_rows(&self, session: &Session) -> Vec<MenuRow> {
        let active = self.active(session);
        self.tools
            .iter()
            .filter(|t| active.tools.contains(&t.info().id))
            .flat_map(|t| t.menu_rows(session))
            .collect()
    }

    /// The wheel and the list together, as the viewport's menu takes them.
    pub fn menu_content(&self, session: &Session) -> MenuContent {
        MenuContent {
            items: self.menu(session),
            rows: self.menu_rows(session),
        }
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
    scene.apply(&Transaction {
        label: label.clone(),
        commands,
    })?;
    session.history.record(label);
    Ok(())
}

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
                return Ok(true);
            }
        }
        Ok(false)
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
            match event {
                ViewportEvent::MenuChosen(id) if self.hand && NEVER_RUN.contains(&id.as_str()) => {
                    session.said = Some("Saving is for you: the assistant leaves it".into());
                }
                ViewportEvent::MenuChosen(id) if id.starts_with("workspace.") => {
                    self.switch(session, &id["workspace.".len()..])?;
                }
                ViewportEvent::MenuChosen(id) if id.starts_with("playback.") => {
                    playback_command(session, scene, &id)?;
                }
                // The viewport's history pucks: a step when there is one.
                ViewportEvent::MenuChosen(id) if id == ovrig_viewport::UNDO => {
                    if session.history.undo_depth() > 0 {
                        scene.undo()?;
                        session.history.undo();
                    }
                }
                ViewportEvent::MenuChosen(id) if id == ovrig_viewport::REDO => {
                    if session.history.redo_depth() > 0 {
                        scene.redo()?;
                        session.history.redo();
                    }
                }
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
                            let id = tool.info().id;
                            let at = self.changed.inward(id, None, point.position);
                            over = over || at.is_some_and(|at| tool.grabs(&mut ctx, at));
                        }
                        ctx.session.over_handle = over;
                    }
                    // A modal panel comes before every other tool, and a
                    // panel in front before the rest.
                    let mut taken = false;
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
                            if taken {
                                continue;
                            }
                            taken = match self.changed.aim(tool.info().id, &gesture) {
                                Aim::Give(gesture) => tool.on_gesture(&mut ctx, &gesture)?,
                                Aim::Take => true,
                                Aim::Skip => false,
                            };
                        }
                    }
                    if !taken {
                        declined.push(gesture);
                    }
                }
            }
        }
        self.absorb_changes(session, scene);
        Ok(declined)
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

    /// Puts away the modal panel an active tool has open, as Escape does.
    /// Returns whether there was one.
    pub fn dismiss(
        &mut self,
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
            if tool.on_command(&mut ctx, "dismiss")? {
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
        }
    }

    /// Whether an active tool has a text field open, so the keyboard should
    /// type into it rather than run hotkeys.
    pub fn wants_text(&self, session: &Session) -> bool {
        let active = self.active(session);
        self.tools.iter().any(|t| {
            let id = t.info().id;
            active.tools.contains(&id)
                && !self.changed.hides(t.as_ref())
                && (t.wants_text() || t.wants_keys())
        })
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
            let at = self.changed.inward(tool.info().id, None, position);
            // Off it, it is told of a place that is none of its own.
            let away = ovrig_types::Vec2::new(-1e6, -1e6);
            tool.blur(pane, at.unwrap_or(away));
        }
    }

    /// Whether an active tool has an editor focused that takes every key
    /// ([`Tool::wants_keys`]).
    pub fn wants_keys(&self, session: &Session) -> bool {
        let active = self.active(session);
        self.tools.iter().any(|t| {
            let id = t.info().id;
            active.tools.contains(&id) && !self.changed.hides(t.as_ref()) && t.wants_keys()
        })
    }

    /// Whether the active tool `id` has the keyboard.
    pub fn typing_in(&self, session: &Session, id: &str) -> bool {
        self.active(session).tools.contains(&id)
            && self
                .tools
                .iter()
                .any(|t| t.info().id == id && (t.wants_text() || t.wants_keys()))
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
        // An editor the assistant opens leaves the console the keyboard.
        let console = self.typing_in(session, ASSISTANT);
        let mut ctx = ToolContext {
            session,
            scene,
            view,
        };
        for tool in self
            .tools
            .iter_mut()
            .filter(|t| active.tools.contains(&t.info().id) && t.wants_keys())
            .filter(|t| !self.changed.hides(t.as_ref()))
            .filter(|t| !console || t.info().id == ASSISTANT)
        {
            tool.on_key(&mut ctx, chord)?;
        }
        Ok(())
    }

    /// A tool's line on its own state ([`Tool::describe`]), by its id.
    pub fn describe(&self, id: &str) -> Option<String> {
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
        self.tools
            .iter_mut()
            .find(|t| t.info().id == id)
            .and_then(|t| t.target(pane, what))
            .and_then(|at| self.changed.outward(id, None, at))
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
        // An editor the assistant opens leaves the console the keyboard.
        let console = self.typing_in(session, ASSISTANT);
        let mut ctx = ToolContext {
            session,
            scene,
            view,
        };
        for tool in self
            .tools
            .iter_mut()
            .filter(|t| active.tools.contains(&t.info().id) && (t.wants_text() || t.wants_keys()))
            .filter(|t| !self.changed.hides(t.as_ref()))
            .filter(|t| !console || t.info().id == ASSISTANT)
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
        self.owner_ref(session, panel).is_some_and(|t| {
            t.window_shown(session, panel) && !self.changed.model.hides(t.info().id)
        })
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
        tool.draw_window(&mut ctx, panel, list)?;
        let id = tool.info().id;
        self.changed.drew_window(id, panel, list, view.rect);
        Ok(())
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
        let Some(id) = self.owner_ref(session, panel).map(|t| t.info().id) else {
            return Ok(false);
        };
        let gesture = match self.changed.aim_window(id, panel, gesture) {
            Aim::Give(gesture) => gesture,
            Aim::Take => return Ok(true),
            Aim::Skip => return Ok(false),
        };
        let Some(tool) = self.owner(session, panel) else {
            return Ok(false);
        };
        let mut ctx = ToolContext {
            session: &mut *session,
            scene: &mut *scene,
            view,
        };
        let taken = tool.window_gesture(&mut ctx, panel, &gesture)?;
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
        let tool = self.owner(session, panel)?;
        let (id, at) = (tool.info().id, tool.window_target(panel, rect, what)?);
        self.changed.outward(id, Some(panel), at)
    }

    /// Lets the active tools do what waits on no input, between frames.
    pub fn serve(
        &mut self,
        session: &mut Session,
        scene: &mut dyn Scene,
        viewport: &mut Viewport,
    ) -> Result<()> {
        let active = self.active(session).clone();
        let view = viewport.view().clone();
        let mut ctx = ToolContext {
            session,
            scene,
            view: &view,
        };
        for tool in self
            .tools
            .iter_mut()
            .filter(|t| active.tools.contains(&t.info().id))
        {
            tool.serve(&mut ctx, viewport)?;
        }
        for i in 0..self.tools.len() {
            while let Some(request) = self.tools[i].asks_app() {
                let answer = match request {
                    AppRequest::Survey => Ok(self.survey(session, scene, &view)),
                    AppRequest::Run(id) => self.run(&id, session, scene, viewport),
                    AppRequest::Remodel(order) => {
                        self.menu_opening(session, scene, &view);
                        let done = self.order(&order, session, viewport);
                        viewport.remodel.clone_from(&self.changed.model);
                        done
                    }
                    // The rest takes the app itself, and some frames.
                    request => {
                        if self.wanted.is_none() {
                            self.wanted = Some((i, request));
                        }
                        break;
                    }
                };
                let mut ctx = ToolContext {
                    session: &mut *session,
                    scene: &mut *scene,
                    view: &view,
                };
                self.tools[i].app_answers(&mut ctx, answer.map(AppAnswer::from));
            }
        }
        // One given up on is not done.
        if let Some((i, request)) = &self.wanted {
            if self.tools[*i].asks_app().as_ref() != Some(request) {
                self.wanted = None;
            }
        }
        Ok(())
    }

    /// The commands there are now, each with where the user finds it.
    fn commands(&self, session: &Session) -> Vec<(String, String)> {
        fn walk(items: &[MenuItem], above: &str, out: &mut Vec<(String, String)>) {
            for item in items {
                let label = format!("{above}{}", item.label);
                if item.children.is_empty() {
                    out.push((item.id.clone(), label));
                } else {
                    walk(&item.children, &format!("{label} > "), out);
                }
            }
        }
        let mut out = Vec::new();
        // One hidden from the menu runs all the same.
        walk(&self.built_menu(session), "", &mut out);
        for row in self.built_rows(session) {
            let label = format!("{} {}", row.label, row.detail);
            out.push((row.id, label.trim().to_string()));
            out.push((row.toggle, format!("{} on or off", row.label)));
        }
        for (id, label) in [
            (FRAME, "Frame the selection in the view, or everything"),
            (ovrig_viewport::UNDO, "Undo"),
            (ovrig_viewport::REDO, "Redo"),
        ] {
            out.push((id.to_string(), label.to_string()));
        }
        let active = self.active(session);
        for (id, label) in UNLISTED {
            let tool = id.split('.').next().unwrap_or(id);
            if active.tools.contains(&tool) {
                out.push((id.to_string(), label.to_string()));
            }
        }
        let mut seen = std::collections::BTreeSet::new();
        out.retain(|(id, _)| {
            !id.is_empty() && !id.starts_with("assistant.") && seen.insert(id.clone())
        });
        out
    }

    /// What the user can do now, in words, one thing a line.
    pub fn survey(
        &mut self,
        session: &mut Session,
        scene: &mut dyn Scene,
        view: &ViewState,
    ) -> String {
        self.menu_opening(session, scene, view);
        let active = self.active(session).clone();
        let mut out = String::from("Workspaces:\n");
        for w in &self.workspaces {
            let now = if w.id == active.id { " [now]" } else { "" };
            out += &format!("workspace.{} - {}{now}\n", w.id, w.name);
        }
        out += "Tools here, and their state:\n";
        for tool in &self.tools {
            let info = tool.info();
            if active.tools.contains(&info.id) && info.id != "assistant" {
                let state = tool.describe().map_or(String::new(), |s| format!(" [{s}]"));
                out += &format!("{} - {}{state}\n", info.name, info.surface);
            }
        }
        out += "Commands, with their place in the marking menu (right click):\n";
        for (id, label) in self.commands(session) {
            if !id.starts_with("workspace.") {
                out += &format!("{id} - {label}\n");
            }
        }
        out += "Hotkeys:\n";
        for (chord, action) in self.keys.bindings() {
            let does = remodel::action_text(action);
            out += &format!("{} - {does}\n", remodel::chord_text(chord));
        }
        out
    }

    /// Runs a command by its id. Says what state it left its tool in, or
    /// why it did nothing.
    pub fn run(
        &mut self,
        id: &str,
        session: &mut Session,
        scene: &mut dyn Scene,
        viewport: &mut Viewport,
    ) -> std::result::Result<String, String> {
        let view = viewport.view().clone();
        self.menu_opening(session, scene, &view);
        let hotkey = remodel::has_hotkey(id);
        let label = |host: &Host, session: &Session| {
            let commands = host.commands(session);
            let found = commands.into_iter().find(|(known, _)| known == id);
            found.map(|(_, label)| label)
        };
        let was = label(self, session);
        // A tool says itself whether it takes a command that is listed
        // nowhere now.
        let group = id.split('.').next().unwrap_or(id);
        let tools = || self.active(session).tools.contains(&group) && id != group;
        if group == ASSISTANT || !(hotkey || was.is_some() || tools()) {
            return Err(format!(
                "There is no command {id:?} now. Some depend on the workspace and the selection."
            ));
        }
        let before = session.said.take();
        let wrong = |e: Error| e.message;
        let ours = ["workspace.", "playback.", "edit."];
        if id == FRAME {
            viewport.frame_selection(scene, session);
        } else if ours.iter().any(|group| id.starts_with(group)) {
            let chosen = vec![ViewportEvent::MenuChosen(id.to_string())];
            self.dispatch(chosen, session, scene, &view)
                .map_err(wrong)?;
        } else if !viewport.command(id) {
            let taken = self.command(id, session, scene, &view).map_err(wrong)?;
            self.absorb_changes(session, scene);
            if !taken {
                return Err(format!("{id} has nothing to work on now."));
            }
        }
        let mut out = format!("Ran {id}.");
        // What the app would tell the user of it, it still does.
        match &session.said {
            Some(said) => out += &format!(" The app says: {said}"),
            None => session.said = before,
        }
        // A menu's label tells the state: on from off, shown from hidden.
        self.menu_opening(session, scene, &view);
        if let (Some(was), Some(is)) = (was, label(self, session)) {
            if was != is {
                out += &format!(" Its menu entry was {was:?} and is now {is:?}.");
            }
        }
        let tool = id.split('.').next().unwrap_or(id);
        if let Some(state) = self.describe(tool) {
            out += &format!(" Now: {state}");
        }
        Ok(out)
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
        viewport.tap_claims.clear();
        viewport.middle_claim = false;
        self.changed.clear();
        let view = viewport.view().clone();
        let mut ctx = ToolContext {
            session,
            scene,
            view: &view,
        };
        for tool in self
            .tools
            .iter_mut()
            .filter(|t| active.tools.contains(&t.info().id))
        {
            let claims = viewport.claims.len();
            let before = (
                viewport.editor_overlay.prims.len(),
                claims,
                viewport.tap_claims.len(),
            );
            let dim = viewport.dim_scene;
            tool.draw(&mut ctx, viewport)?;
            let id = tool.info().id;
            if id == ASSISTANT {
                self.consoles = viewport.claims[claims..].to_vec();
            } else if !tool.modal() {
                // What everything waits behind is always all there.
                self.changed
                    .drew(id, tool.windows(), viewport, ctx.session, before);
                if self.changed.model.hides(id) {
                    viewport.dim_scene = dim;
                }
            }
        }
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
        let chosen = |id: &str| vec![ViewportEvent::MenuChosen(id.into())];
        let view = ViewState::default();
        host.dispatch(
            chosen(ovrig_viewport::UNDO),
            &mut session,
            &mut scene,
            &view,
        )
        .unwrap();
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
        host.dispatch(
            chosen(ovrig_viewport::UNDO),
            &mut session,
            &mut scene,
            &view,
        )
        .unwrap();
        assert_eq!(session.history.undo_depth(), 0);
        assert_eq!(session.history.redo_depth(), 1);
        assert!(scene.authored() > authored + 1, "the scene took it back");
        host.dispatch(
            chosen(ovrig_viewport::REDO),
            &mut session,
            &mut scene,
            &view,
        )
        .unwrap();
        assert_eq!(session.history.undo_depth(), 1);
        host.dispatch(
            chosen(ovrig_viewport::REDO),
            &mut session,
            &mut scene,
            &view,
        )
        .unwrap();
        assert_eq!(session.history.undo_depth(), 1);
    }

    fn wedges(host: &Host, session: &Session) -> Vec<String> {
        host.menu(session).into_iter().map(|i| i.label).collect()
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
    fn the_rig_menu_on_a_mesh_leads_with_add_operator_and_fits_one_ring() {
        let (_scene, host, session) = aimed("rig.rig", "/Model/Body");
        assert_eq!(
            wedges(&host, &session),
            [
                "Add operator",
                "Shapes",
                "Inspect",
                "Deformers",
                "Gizmo",
                "File",
                "Playback",
                "Workspace"
            ]
        );
        let menu = host.menu(&session);
        let inspect = menu.iter().find(|i| i.id == "inspect").unwrap();
        // The profiler joins the exec stack there once it has read a rig.
        assert_eq!(inspect.children[0].id, "exec_stack");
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
        assert!(host.menu_rows(&session).is_empty());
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
            ["Subsets", "Operators on Body", "skin", "bulge", "smooth"]
        );
        // A tap on the blend shape operator opens it: its tools, and no
        // one else's.
        let view = ViewState::default();
        let bulge = host.menu_rows(&session)[3].id.clone();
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
        assert!(rows[4].sub && rows[5].sub && rows[6].sub && !rows[7].sub);
        assert_eq!(rows[3].open, Some(true));
        assert_eq!(rows[2].open, Some(false));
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
        let menu = host.menu(&session);
        let deformers = menu.iter().find(|i| i.id == "deformer_toggles").unwrap();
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
        let menu = host.menu(&session);
        let deformers = menu.iter().find(|i| i.id == "deformer_toggles").unwrap();
        assert_eq!(deformers.children[0].label, "Show panel");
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
}
