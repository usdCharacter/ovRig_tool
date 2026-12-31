//! Session state shared by the viewport, the timeline, tools and workspaces.
//!
//! `ovrig-core` owns what the user is looking at and working on (time,
//! selection, the edit target, the active workspace) and the Rust side of
//! undo. Authored data never lives here: commands describe an edit, and the
//! scene applies it as one transaction (`ovrig_scene_begin_edit` ...
//! `ovrig_edit_commit`), so undo and redo stay the scene's.

use ovrig_types::{
    AnimLayerEdit, ArcArm, ArcKind, Change, CurveEdit, Matrix4, NewArc, OpinionKind, PathId,
    SculptStroke, ShapeEdit, SkinEdit, SubsetEdit, TimeRange, Vec2, WeightEdit,
};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::Arc;

pub mod onion;
mod run;
mod stamps;
pub mod touch;
pub use onion::{OnionSkin, PoseCache};
use run::Shelves;
pub use run::{Kept, LeftOut, Run, RunStroke, Untried};
pub use stamps::{Reading, Stamp, Stamps};

/// What is selected, in pick order. The first entry is the lead.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Selection {
    items: Vec<PathId>,
}

/// How a pick changes the selection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SelectMode {
    /// Replace the selection.
    Replace,
    /// Add (Shift, or a second finger held).
    Add,
    /// Toggle each item.
    Toggle,
    /// Remove (Ctrl, or the pen's eraser end).
    Remove,
}

impl Selection {
    /// The selected prims, lead first.
    pub fn items(&self) -> &[PathId] {
        &self.items
    }

    /// The lead item.
    pub fn lead(&self) -> Option<PathId> {
        self.items.first().copied()
    }

    /// True when nothing is selected.
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// Applies a pick.
    pub fn apply(&mut self, mode: SelectMode, picked: &[PathId]) {
        match mode {
            SelectMode::Replace => {
                self.items.clear();
                self.push_unique(picked);
            }
            SelectMode::Add => self.push_unique(picked),
            SelectMode::Remove => self.items.retain(|item| !picked.contains(item)),
            SelectMode::Toggle => {
                for id in picked {
                    if let Some(index) = self.items.iter().position(|item| item == id) {
                        self.items.remove(index);
                    } else {
                        self.items.push(*id);
                    }
                }
            }
        }
    }

    fn push_unique(&mut self, picked: &[PathId]) {
        for id in picked {
            if id.is_valid() && !self.items.contains(id) {
                self.items.push(*id);
            }
        }
    }
}

/// An edit the scene applies as one transaction. Commands are values, so a
/// tool can build one from a gesture and the session can log, replay or
/// refuse it without knowing the tool.
#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    /// Set attribute values at a time (animation keys, rig parameters).
    SetValues {
        /// The attribute, as a path id.
        attribute: PathId,
        /// USD time, or NaN for the default value.
        time: f64,
        /// The values.
        values: Vec<f64>,
    },
    /// Set some elements of an attribute's numeric array, by index, and
    /// leave the rest as they are (`ovrig_edit_set_elements`): what a
    /// stroke over a mesh's points moved.
    SetElements {
        /// The attribute.
        attribute: PathId,
        /// USD time, or NaN for the default value.
        time: f64,
        /// Which elements.
        elements: Vec<u32>,
        /// Their numbers, one element after another, in that order.
        values: Vec<f64>,
    },
    /// Set the text of a string, token or asset attribute, or of every
    /// entry of an array of them (`ovrig_edit_set_texts`).
    SetTexts {
        /// The attribute.
        attribute: PathId,
        /// USD time, or NaN for the default value.
        time: f64,
        /// The text; one entry where the type is no array.
        texts: Vec<String>,
    },
    /// Set relationship targets (rig wiring, space parents).
    SetTargets {
        /// The relationship.
        relationship: PathId,
        /// The new targets.
        targets: Vec<PathId>,
    },
    /// Define a prim.
    DefinePrim {
        /// Absolute path.
        path: String,
        /// Schema type name.
        type_name: String,
    },
    /// Remove a prim.
    RemovePrim {
        /// The prim.
        prim: PathId,
    },
    /// Give a mesh a point mover with its schema defaults
    /// (`ovrig_edit_add_operator`).
    AddOperator {
        /// Absolute path of the new mover prim.
        path: String,
        /// Its schema type, one of `Scene::operator_types`.
        type_name: String,
        /// The mesh whose points it moves.
        mesh: PathId,
        /// The mover it runs right after, a sibling of `path`; with none
        /// the order is left to where `path` puts it.
        after: Option<PathId>,
    },
    /// Remove the edit target's opinions on an attribute, its default and
    /// every key, so it reads what the rig authors (zeroing a control).
    Clear {
        /// The attribute.
        attribute: PathId,
    },
    /// Remove one opinion from a layer of the tree, whatever the edit
    /// target, as the scene reports it (`ovrig_edit_clear_opinion`).
    ClearOpinion {
        /// The layer's index.
        layer: u32,
        /// The prim.
        prim: PathId,
        /// What it is an opinion of.
        kind: OpinionKind,
        /// The field or property name.
        key: String,
    },
    /// Remove a prim's spec, with everything under it, from one layer of
    /// the tree, whatever the edit target (`ovrig_edit_remove_prim_spec`).
    /// The prim stays where other layers still say something of it.
    RemovePrimSpec {
        /// The layer's index.
        layer: u32,
        /// The prim.
        prim: PathId,
    },
    /// Add a composition arc to a prim in the edit target, creating its spec
    /// there if need be (`ovrig_edit_add_arc`).
    AddArc {
        /// The prim.
        prim: PathId,
        /// The arc.
        arc: NewArc,
    },
    /// Remove one arc, as the scene lists it, from its own layer; the last
    /// one of a list op clears the field (`ovrig_edit_remove_arc`).
    RemoveArc {
        /// The layer's index.
        layer: u32,
        /// The prim.
        prim: PathId,
        /// What the arc is.
        kind: ArcKind,
        /// The part of the list op that holds it.
        arm: ArcArm,
        /// Its place in the arm.
        index: usize,
    },
    /// Move one arc a place stronger or weaker inside its own arm
    /// (`ovrig_edit_move_arc`).
    MoveArc {
        /// The layer's index.
        layer: u32,
        /// The prim.
        prim: PathId,
        /// What the arc is.
        kind: ArcKind,
        /// The part of the list op that holds it.
        arm: ArcArm,
        /// Its place in the arm.
        index: usize,
        /// Toward the front of the arm, rather than the back.
        stronger: bool,
    },
    /// Edit an attribute's curve in the edit target, as the graph editor
    /// does (`ovrig_edit_curve`).
    EditCurve {
        /// The attribute.
        attribute: PathId,
        /// The edit.
        edit: CurveEdit,
    },
    /// Declare an attribute on a prim in the edit target, as a graph node's
    /// place is before its first move (`ovrig_edit_create_attribute`). One
    /// that is there already is left as it is.
    CreateAttribute {
        /// The prim.
        prim: PathId,
        /// The attribute's name, namespaces included.
        name: String,
        /// Its value type (`float2`, `double`).
        type_name: String,
    },
    /// Edits a rig's animation layer stack (`ovrig_edit_anim_layer`).
    AnimLayer {
        /// The rig root for an add, else the layer.
        target: PathId,
        /// What to do.
        edit: AnimLayerEdit,
    },
    /// Edits a mover's weight composite (`ovrig_edit_weight`).
    Weight {
        /// The mover.
        mover: PathId,
        /// The weight object the edit is on or beside; `None` for an add
        /// with nothing to stand beside.
        node: Option<PathId>,
        /// What to do.
        edit: WeightEdit,
    },
    /// Sets the weight one influence of a skin mover has on some points
    /// (`ovrig_edit_skin_weights`). An influence new to a point takes a
    /// slot of its row with no weight, and when a point has none every
    /// row grows by one.
    SkinWeights {
        /// The skin mover.
        mover: PathId,
        /// The influence, by its place in the mover's list.
        influence: u32,
        /// Each point and the weight it is to have, 0 to 1.
        points: Vec<(u32, f32)>,
        /// Whether a point's other influences are scaled so its weights
        /// sum to one. Where it has no other, this one takes it whole.
        normalise: bool,
    },
    /// Lands a finished stroke (`ovrig_edit_sculpt`). Where something else
    /// has changed a point since the stroke began, what the stroke added
    /// goes on what is there. A mesh in a hand may still have it.
    Sculpt(Arc<SculptStroke>),
    /// Edits a mesh's blend shapes and the poses that drive them
    /// (`ovrig_edit_shape`).
    Shape(ShapeEdit),
    /// Edits what some influences of a skin mover have, over the whole skin
    /// (`ovrig_edit_skin`).
    Skin {
        /// The skin mover.
        mover: PathId,
        /// The influences, by their places in the mover's list.
        influences: Vec<u32>,
        /// Those of the skin whose weights are to stay.
        locked: Vec<u32>,
        /// What to do.
        edit: SkinEdit,
    },
    /// Edits a mesh's `UsdGeomSubset`s (`ovrig_edit_subset`).
    Subset {
        /// The mesh.
        mesh: PathId,
        /// The subset, or the family for [`SubsetEdit::FamilyType`].
        name: String,
        /// What to do.
        edit: SubsetEdit,
    },
    /// Sets the stage's frame range, in its root layer whatever the edit
    /// target (`ovrig_edit_set_time_range`).
    SetTimeRange {
        /// The first frame.
        start: f64,
        /// The last frame, not before the first.
        end: f64,
    },
    /// Activates or deactivates a prim in the edit target
    /// (`ovrig_edit_set_active`).
    SetActive {
        /// The prim.
        prim: PathId,
        /// Whether it is active.
        active: bool,
    },
    /// Moves a prim among its siblings by writing the parent's `primOrder`
    /// in the edit target (`ovrig_edit_move_child`).
    MoveChild {
        /// The prim.
        prim: PathId,
        /// The sibling it lands beside; none moves it to the end.
        beside: Option<PathId>,
        /// Whether it lands after that sibling and not before it.
        after: bool,
    },
}

/// A labelled group of commands: one undo step.
#[derive(Clone, Debug, PartialEq)]
pub struct Transaction {
    /// Shown on the undo HUD ("Key Arm_L", "Add space").
    pub label: String,
    /// Applied in order.
    pub commands: Vec<Command>,
}

/// A transaction left for the scene to take once the interaction that made
/// it is over. A drag previews through overrides and ends by leaving one of
/// these on [`Session::outbox`]; the app applies it away from the thread
/// that draws, and records its undo step when it has landed.
#[derive(Clone, Debug, PartialEq)]
pub struct Commit {
    /// What it does to the stage.
    pub step: Step,
    /// What to apply; for an undo or a redo only a label, for a note about
    /// one the scene refuses.
    pub transaction: Transaction,
    /// Drop the preview overrides first: the stage then holds what they
    /// showed.
    pub release: bool,
    /// What is held once this is done, in place of what is now; none of it
    /// changes where a tool does not say. It goes with the step, so that
    /// there is no pose with the one and without the other.
    pub holds: Option<Vec<(Held, f64)>>,
}

/// Something a preview holds at a value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Held {
    /// An attribute.
    Value(PathId),
    /// The weight of a shape.
    Shape(PathId),
    /// The weights of the shapes the last edit of them makes: they have no
    /// names before it is done.
    Made,
}

/// What a [`Commit`] does to the stage.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Step {
    /// Applies its transaction.
    #[default]
    Edit,
    /// Applies the strokes that are its transaction as one change, and keeps
    /// an undo step for each.
    Run {
        /// The steps' labels.
        labels: Vec<String>,
        /// Their numbers in the history, which has them already; none when it
        /// is to have them once they are there.
        numbers: Vec<u64>,
        /// How many of them, the last ones, are taken back already.
        undone: usize,
    },
    /// Takes back the newest step.
    Undo,
    /// Puts back the step last taken back.
    Redo,
    /// Turns something on or off for the session.
    Switch(Switch),
}

impl Step {
    /// Whether it takes a step back or puts one back.
    pub fn turns_back(&self) -> bool {
        matches!(self, Step::Undo | Step::Redo)
    }
}

/// How many steps have been asked for since the session began, each counted
/// as it is, whether it has landed or not ([`Session::asked`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Asked {
    /// Steps to take back.
    pub undos: u64,
    /// Steps to put back.
    pub redos: u64,
    /// Everything else.
    pub edits: u64,
}

impl Asked {
    /// All of them.
    pub fn all(self) -> u64 {
        self.undos + self.redos + self.edits
    }
}

/// Something the session turns on or off over the stage: an opinion in the
/// session layer or a muted layer. Nothing on disk changes, so it is no undo
/// step, but the stage may have to be composed or its rigs posed again.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Switch {
    /// Deformers, each on or off.
    Deformers(Vec<(PathId, bool)>),
    /// Every deformer back to what the asset says.
    ResetDeformers,
    /// A layer, by its index: muted or not.
    Mute(u32, bool),
    /// The controls under a prim: shown or not.
    Controls(PathId, bool),
    /// Nothing, but the way to a pose is worked out, which can take a second
    /// on a large rig: `Scene::pose_goal` then answers at once. What refuses
    /// the pose, that says too.
    FindPose(PathId),
}

/// The Rust side of the undo history: labels for the HUD and the cursor. The
/// scene keeps the actual inverse edits.
#[derive(Clone, Debug, Default)]
pub struct UndoHistory {
    done: Vec<(u64, String)>,
    undone: Vec<(u64, String)>,
    /// How many were ever recorded: the last one's number.
    recorded: u64,
    changes: u64,
    /// What the strokes noted took the place of. The stage has it still until
    /// one of them is there.
    shelves: Shelves<(u64, String)>,
    /// The next stroke noted is the first of another run.
    parted: bool,
}

impl UndoHistory {
    /// Records a committed transaction and drops the redo branch.
    pub fn record(&mut self, label: impl Into<String>) {
        self.recorded += 1;
        self.done.push((self.recorded, label.into()));
        self.undone.clear();
        self.shelves = Shelves::default();
        self.changes += 1;
    }

    /// As [`UndoHistory::record`], of a stroke in a hand: nothing that is
    /// read from the stage is another for it. Returns its number.
    pub(crate) fn note(&mut self, label: String) -> u64 {
        self.recorded += 1;
        self.done.push((self.recorded, label));
        let undone = std::mem::take(&mut self.undone);
        let first = std::mem::take(&mut self.parted);
        self.shelves.put(self.recorded, undone, first);
        self.recorded
    }

    /// The strokes noted are on their way to the stage, those taken back for
    /// it to put back. It never hears of these.
    pub(crate) fn part(&mut self, dropped: &[u64]) {
        self.shelves.drop_these(dropped);
        self.parted = true;
    }

    /// The stage has these, and nothing to put back from before them.
    pub(crate) fn landed(&mut self, numbers: &[u64]) {
        self.shelves.landed(numbers);
        self.changes += 1;
    }

    /// Moves one step back, of a stroke in a hand.
    pub(crate) fn back(&mut self) {
        self.undone.extend(self.done.pop());
    }

    /// Moves one step forward, of a stroke in a hand.
    pub(crate) fn forth(&mut self) {
        self.done.extend(self.undone.pop());
    }

    /// Drops steps that never came to be.
    pub(crate) fn withdraw(&mut self, numbers: &[u64]) {
        let stays = |(n, _): &(u64, String)| !numbers.contains(n);
        self.done.retain(stays);
        self.undone.retain(stays);
        self.shelves.drop_these(numbers);
        self.shelves.take_back(&self.done, &mut self.undone);
        self.changes += 1;
    }

    /// Moves one step back; returns the label to show.
    pub fn undo(&mut self) -> Option<&str> {
        let label = self.done.pop()?;
        self.undone.push(label);
        self.changes += 1;
        self.undone.last().map(|(_, label)| label.as_str())
    }

    /// Moves one step forward; returns the label to show.
    pub fn redo(&mut self) -> Option<&str> {
        let label = self.undone.pop()?;
        self.done.push(label);
        self.changes += 1;
        self.done.last().map(|(_, label)| label.as_str())
    }

    /// How many steps were ever recorded, which is the last one's number.
    pub fn recorded(&self) -> u64 {
        self.recorded
    }

    /// The steps that can be undone, oldest first, each with a number no
    /// other step has.
    pub fn done(&self) -> impl DoubleEndedIterator<Item = (u64, &str)> {
        self.done.iter().map(|(n, label)| (*n, label.as_str()))
    }

    /// The steps that can be redone, the next one last.
    pub fn undone(&self) -> impl DoubleEndedIterator<Item = (u64, &str)> {
        self.undone.iter().map(|(n, label)| (*n, label.as_str()))
    }

    /// Steps that can be undone.
    pub fn undo_depth(&self) -> usize {
        self.done.len()
    }

    /// Steps that can be redone.
    pub fn redo_depth(&self) -> usize {
        self.undone.len()
    }

    /// How many times the history has moved: a step recorded, undone or
    /// redone. A view of the scene that is the same number old is not
    /// stale by anything the history knows of.
    pub fn changes(&self) -> u64 {
        self.changes
    }

    /// The scene took its last step back for good, which is the last but for
    /// those with these numbers; returns its label.
    pub(crate) fn forget(&mut self, but: &[u64]) -> Option<String> {
        self.changes += 1;
        let at = self.done.iter().rposition(|(n, _)| !but.contains(n))?;
        Some(self.done.remove(at).1)
    }

    /// The scene changed by no step of this history: another participant
    /// of a live session edited it. The steps stay; views go stale.
    pub fn touch(&mut self) {
        self.changes += 1;
    }

    /// Drops every step: the scene dropped its own, as it does when it
    /// leaves a live session.
    pub fn clear(&mut self) {
        self.done.clear();
        self.undone.clear();
        self.shelves = Shelves::default();
        self.changes += 1;
    }
}

/// Collects scene change notices once per frame and hands each subscriber
/// the batch, so tools and overlays never hold scene callbacks.
#[derive(Debug, Default)]
pub struct ChangeBus {
    pending: VecDeque<Change>,
}

impl ChangeBus {
    /// Queues changes polled from the scene.
    pub fn push(&mut self, changes: impl IntoIterator<Item = Change>) {
        self.pending.extend(changes);
    }

    /// Takes this frame's batch.
    pub fn drain(&mut self) -> Vec<Change> {
        self.pending.drain(..).collect()
    }
}

/// A workspace id, as the workspace registry names it.
pub type WorkspaceId = &'static str;

/// How playback steps through frames.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PlaybackRate {
    /// Keeps to the frame rate, skipping frames when evaluation falls behind.
    #[default]
    RealTime,
    /// Shows every frame, no faster than the frame rate, slower when
    /// evaluation falls behind.
    EveryFrame,
}

/// Keys that change a drag for as long as they are held, as the usdview
/// plugin's did: J snaps to steps and X to the world grid. D is a brush's.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Holds {
    /// Step snap (J).
    pub step: bool,
    /// Grid snap (X).
    pub grid: bool,
    /// A tap picks what a brush works on, and does not paint (D).
    pub pick: bool,
}

/// What the File menu asks of the app, which owns the scene and the
/// renderer. The app shows one more frame, carries the request out away
/// from the thread that draws, and answers in [`Session::stage`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StageRequest {
    /// Replace the stage with the one in this local file.
    Open {
        /// The root layer's file.
        layer: String,
        /// The scene's count of edits (`Scene::authored`) when the user let
        /// go of what was unsaved, or nothing was. With unsaved edits made
        /// since, the stage on show stays and this is refused.
        agreed: u64,
    },
    /// Save these layers' unsaved edits, each to its own file.
    Save {
        /// The layers' files, as the scene lists them.
        layers: Vec<String>,
    },
    /// Write a copy of the root layer to a file.
    Export {
        /// The file to write.
        to: String,
        /// The file the copy is meant for, which its relative asset paths
        /// are written from; empty when no local path reaches it.
        anchor: String,
    },
    /// Save the root layer as this file and carry on there.
    Adopt {
        /// The root layer's new file.
        path: String,
    },
    /// Compose a live session's layer into the stage and send edits to it.
    JoinLive {
        /// The layer's address in the session.
        layer_uri: String,
        /// Start the layer, which the session does not have yet.
        create: bool,
    },
    /// Take the live session's layer out of the stage again.
    LeaveLive,
}

/// Which [`StageRequest`] an answer is to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StageAsk(u64);

/// The requests for the stage's files, in the order they were made, and
/// their answers. None takes another's place, and an answer is had only by
/// whoever has the [`StageAsk`] it is to.
#[derive(Debug, Default)]
pub struct StageDesk {
    asked: u64,
    waiting: std::collections::VecDeque<(StageAsk, StageRequest)>,
    replies: Vec<(StageAsk, std::result::Result<(), String>)>,
}

impl StageDesk {
    /// Asks this of the app, after what was asked before.
    pub fn ask(&mut self, request: StageRequest) -> StageAsk {
        self.asked += 1;
        let ask = StageAsk(self.asked);
        self.waiting.push_back((ask, request));
        ask
    }

    /// The request to carry out next.
    pub fn next(&self) -> Option<&StageRequest> {
        self.waiting.front().map(|(_, request)| request)
    }

    /// Takes that one, to carry it out and [`StageDesk::answer`] it.
    pub fn take(&mut self) -> Option<(StageAsk, StageRequest)> {
        self.waiting.pop_front()
    }

    /// How a request went: done, or why not.
    pub fn answer(&mut self, ask: StageAsk, reply: std::result::Result<(), String>) {
        self.replies.push((ask, reply));
    }

    /// The answer to this request, once there is one.
    pub fn reply(&mut self, ask: StageAsk) -> Option<std::result::Result<(), String>> {
        let at = self.replies.iter().position(|(to, _)| *to == ask)?;
        Some(self.replies.swap_remove(at).1)
    }
}

/// How far closing the app has come. The app asks for it, the File tool
/// finds what is unsaved and asks the user, and the app goes once that is
/// agreed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum Leave {
    /// Nobody wants to close it.
    #[default]
    Not,
    /// It is to close, and what is unsaved is being found out.
    Asked,
    /// The question is on show: Save, Discard or Cancel.
    Asking,
    /// Save was the answer: it closes once everything is written.
    Saving,
    /// Discard was the answer: nothing more is written.
    Discarding,
    /// It may close now.
    Agreed,
}

/// [`Leave`], and what the app knows of it that no tool does.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Closing {
    /// How far it has come.
    pub leave: Leave,
    /// Input still waits for the scene: work nobody has seen to yet.
    pub held: bool,
    /// A hand is at work, and the question waits for it to be done.
    pub hand: bool,
    /// Something may be unsaved, as the File tool last saw it: what the
    /// system goes by when it asks whether it may shut down.
    pub unsaved: bool,
}

impl Closing {
    /// Whether what a hand does now is an answer: the question is about to
    /// be asked or on show, or it is answered with Discard.
    pub fn asks(&self) -> bool {
        !matches!(self.leave, Leave::Not | Leave::Saving) && !self.hand
    }
}

/// What the text editor asks of the app, which owns the scene: a layer's
/// text can be megabytes and an edit to it recomposes the stage, so the
/// app carries both out away from the thread that draws, as it does a
/// commit, and answers in [`Session::text_reply`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TextRequest {
    /// Read a layer as text.
    Read {
        /// The layer's identifier.
        layer: String,
        /// A spec to find in the text.
        locate: Option<String>,
    },
    /// Make a layer's content that of this text, as one undo step.
    Apply {
        /// The layer's identifier.
        layer: String,
        /// The text.
        text: String,
        /// The undo step's label.
        label: String,
    },
}

/// How a [`TextRequest`] went.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TextReply {
    /// The layer's text, or why there is none.
    Read(std::result::Result<ovrig_types::LayerText, String>),
    /// How many specs the edit touched, or why nothing changed.
    Applied(std::result::Result<u32, ovrig_types::TextError>),
}

/// A spec for the text editor to show: what "Show in text" leaves for it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextOpen {
    /// The layer's identifier.
    pub layer: String,
    /// The spec's path in that layer; empty for the top of the layer.
    pub spec: String,
}

/// A tool panel that can leave the main window for a window of its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Panel {
    /// Edit as text.
    Text,
    /// The opinion debugger.
    Opinions,
    /// The prim outliner.
    Outliner,
}

impl Panel {
    /// Every panel that can have a window.
    pub const ALL: [Panel; 3] = [Panel::Text, Panel::Opinions, Panel::Outliner];

    /// The panel's name in scripts: `text`, `opinions`, `outliner`.
    pub fn name(self) -> &'static str {
        match self {
            Panel::Text => "text",
            Panel::Opinions => "opinions",
            Panel::Outliner => "outliner",
        }
    }

    /// The panel by its name in scripts.
    pub fn named(name: &str) -> Option<Panel> {
        Panel::ALL.into_iter().find(|p| p.name() == name)
    }

    /// The title of its window.
    pub fn title(self) -> &'static str {
        match self {
            Panel::Text => "Edit as text",
            Panel::Opinions => "Opinions",
            Panel::Outliner => "Outliner",
        }
    }
}

/// The panels that are in windows of their own. Every such panel has a
/// grip across its top, docked or not: a panel is undocked here when its
/// grip is dragged off its place in the main window, and docked again when
/// its window is carried by the grip back onto that place, or closed; the
/// window shell opens and closes the windows to match. Each keeps where it
/// was in the main window when it left, which is where its window first
/// opens.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Undocked {
    panels: Vec<(Panel, ovrig_types::Rect)>,
    /// A panel whose window should come to the front: the menu asked for
    /// a panel that is already in a window.
    pub raise: Option<Panel>,
    /// The docked panels drawn in the main window this frame, with their
    /// grips: each tool puts its panel here as it draws it.
    pub docked: Vec<Docked>,
    /// The docked panel whose grip the pointer is on or holds: its pill is
    /// lit.
    pub hot: Option<Panel>,
}

/// A panel docked in the main window, as drawn this frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Docked {
    /// The panel.
    pub panel: Panel,
    /// Its place, in main-window pixels, the grip across its top.
    pub place: ovrig_types::Rect,
    /// Where its window opens when the grip takes it out: its place, or
    /// taller where the panel wants more room in a window than its dock
    /// gives it.
    pub opens: ovrig_types::Rect,
}

impl Undocked {
    /// Says that `panel` is docked at `place` this frame, its grip across
    /// the top; its window opens at `opens`.
    pub fn show_docked(
        &mut self,
        panel: Panel,
        place: ovrig_types::Rect,
        opens: ovrig_types::Rect,
    ) {
        self.docked.retain(|d| d.panel != panel);
        self.docked.push(Docked {
            panel,
            place,
            opens,
        });
    }

    /// The docked panel whose grip is under `at`, in main-window pixels.
    pub fn grip_at(&self, at: ovrig_types::Vec2, grip: f32) -> Option<Docked> {
        // Drawn last is on top.
        self.docked.iter().rev().copied().find(|d| {
            let p = d.place;
            at.x >= p.min.x && at.x < p.max.x && at.y >= p.min.y && at.y < p.min.y + grip
        })
    }

    /// Whether the panel is in a window of its own.
    pub fn contains(&self, panel: Panel) -> bool {
        self.panels.iter().any(|(p, _)| *p == panel)
    }

    /// Puts the panel in a window, which first opens where it was: `from`,
    /// in main-window pixels.
    pub fn undock(&mut self, panel: Panel, from: ovrig_types::Rect) {
        if !self.contains(panel) {
            self.panels.push((panel, from));
        }
    }

    /// Puts the panel back in the main window. Returns whether it was out.
    pub fn dock(&mut self, panel: Panel) -> bool {
        let before = self.panels.len();
        self.panels.retain(|(p, _)| *p != panel);
        self.panels.len() != before
    }

    /// Where the panel was in the main window when it left.
    pub fn from(&self, panel: Panel) -> Option<ovrig_types::Rect> {
        self.panels
            .iter()
            .find(|(p, _)| *p == panel)
            .map(|(_, r)| *r)
    }

    /// The panels in windows, in the order they left.
    pub fn panels(&self) -> impl Iterator<Item = Panel> + '_ {
        self.panels.iter().map(|(p, _)| *p)
    }
}

/// Which entries of an array a tool has changed of late, by the stamps it
/// gave the array, so that a frame passes on those and not a mesh's million.
/// One that has seen neither stamp is told nothing and takes the whole.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Touched {
    /// The stamp the first entries were changed from.
    from: u64,
    /// The stamp after each change, and where the entries after it start.
    marks: Vec<(u64, usize)>,
    entries: Vec<u32>,
}

impl Touched {
    /// More entries than this are not worth telling apart.
    const MOST: usize = 1 << 18;

    /// Notes that these entries, and no others, changed between two stamps.
    pub fn note(&mut self, from: u64, to: u64, entries: &[u32]) {
        let last = self.marks.last().map(|(stamp, _)| *stamp);
        if last != Some(from) || self.entries.len() + entries.len() > Touched::MOST {
            self.marks.clear();
            self.entries.clear();
            self.from = from;
        }
        self.entries.extend_from_slice(entries);
        self.marks.push((to, self.entries.len()));
    }

    /// The entries that changed between when the array had `stamp` and
    /// `now`, the one it has, some more than once. `None` when that is not
    /// known.
    pub fn since(&self, stamp: u64, now: u64) -> Option<&[u32]> {
        if self.marks.last()?.0 != now {
            return None;
        }
        if stamp == self.from {
            return Some(&self.entries);
        }
        let (_, start) = self.marks.iter().rev().find(|(s, _)| *s == stamp)?;
        Some(&self.entries[*start..])
    }
}

/// A weight field drawn on a mesh: what the viewport's heat mesh shows.
#[derive(Clone, Debug, PartialEq)]
pub struct Heat {
    /// The mesh the field is over.
    pub mesh: PathId,
    /// A colour a point, or a face with `per_face`, as r, g, b in 0 to 1.
    pub colors: Vec<f32>,
    /// The colours are one a face, each flat to its edges, and not one a
    /// point.
    pub per_face: bool,
    /// Bumped whenever the colours change; the viewport sends them to the
    /// renderer only then.
    pub stamp: u64,
    /// The colours that changed from stamp to stamp, where the tool says.
    pub touched: Touched,
    /// The workspace it is drawn in; it is put away in any other.
    pub workspace: WorkspaceId,
}

/// A mesh's points as a hand has them, ahead of the stage: what the viewport
/// shows in place of the mesh's own while a stroke is under way.
#[derive(Clone, Debug, PartialEq)]
pub struct LivePoints {
    /// The mesh.
    pub mesh: PathId,
    /// Its points in its own space, xyz after xyz. The tool that owns the
    /// stroke writes the ones it moves in place.
    pub points: Vec<f32>,
    /// Bumped whenever a point moves; the viewport sends them to the
    /// renderer only then.
    pub stamp: u64,
    /// The points that moved from stamp to stamp, where the tool says.
    pub touched: Touched,
}

/// What is held ahead of the stage while a property is dragged. The viewport
/// hands it to the renderer as it draws, and nothing is authored.
#[derive(Clone, Debug, Default)]
pub struct Live {
    /// A mesh being moved a point at a time.
    pub points: Option<LivePoints>,
    /// Prims carried by a transform, each with where it is in the world.
    pub worlds: Vec<(PathId, Matrix4)>,
    /// Attributes at the values a hand has them at.
    pub values: Vec<LiveValue>,
}

/// An attribute's value ahead of the stage.
#[derive(Clone, Debug)]
pub struct LiveValue {
    /// The prim it is on.
    pub prim: PathId,
    /// The attribute.
    pub attribute: PathId,
    /// Its name (`inputs:intensity`).
    pub name: String,
    /// Its Sdf value type (`color3f`, `float[]`).
    pub type_name: String,
    /// Its numbers, element after element. Shared, so an array of a million
    /// is handed on and not copied.
    pub numbers: Arc<Vec<f64>>,
    /// Its text, for a token, a string or an asset path.
    pub texts: Vec<String>,
    /// Another for every change of it; the viewport hands it on only then.
    pub stamp: u64,
}

/// A wire pulled out of a relationship or a connection, on its way to what
/// it will name.
#[derive(Clone, Debug, PartialEq)]
pub struct Wire {
    /// Where its end is, in viewport pixels.
    pub at: ovrig_types::Vec2,
    /// What a list says is under that end, with its name: a panel that
    /// lists prims or properties fills it in as it draws.
    pub over: Option<(PathId, String)>,
}

/// The wires whose segments the character may hide, asked of a scene that is
/// lent: each control's points before its world matrix, in the order drawn.
#[derive(Clone, Debug, PartialEq)]
pub struct CoverAsk {
    /// Where the camera is.
    pub eye: ovrig_types::math::Vec3,
    /// Each wire's control and its points.
    pub lines: Vec<(PathId, Vec<ovrig_types::math::Vec3>)>,
}

impl CoverAsk {
    /// The middle of every segment, with each control where `world` has it.
    /// None when a control has no place.
    pub fn middles(
        &self,
        mut world: impl FnMut(PathId) -> Option<ovrig_types::Matrix4>,
    ) -> Option<Vec<ovrig_types::math::Vec3>> {
        use ovrig_types::math;
        let mut middles = Vec::new();
        for (control, points) in &self.lines {
            let world = world(*control)?;
            let points: Vec<math::Vec3> = points
                .iter()
                .map(|p| math::transform_point(&world, *p))
                .collect();
            middles.extend(
                points
                    .windows(2)
                    .map(|w| math::scaled(math::add(w[0], w[1]), 0.5)),
            );
        }
        Some(middles)
    }
}

/// Whether the wires ask what is hidden at every pose (`OVRIG_WIRE_EVERY`),
/// not every so many frames of a drag: for a run that holds each pose of a
/// lent drag against the same pose of one that is not.
pub fn wires_every() -> bool {
    static EVERY: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *EVERY.get_or_init(|| std::env::var_os("OVRIG_WIRE_EVERY").is_some())
}

/// Which of those segments the character hides in one pose of a drag.
#[derive(Clone, Debug, PartialEq)]
pub struct Cover {
    /// Which of the drag's values the pose is of ([`Session::previews`]).
    pub number: u64,
    /// Where the camera was.
    pub eye: ovrig_types::math::Vec3,
    /// Whether each segment's middle is hidden.
    pub hidden: Vec<bool>,
}

/// Everything the user is looking at and working on.
#[derive(Debug)]
pub struct Session {
    /// The scene's frame range.
    pub range: TimeRange,
    /// The current time.
    time: f64,
    /// Whether playback runs.
    pub playing: bool,
    /// How playback steps.
    pub rate: PlaybackRate,
    /// Loop at the end of the playback range; off stops there.
    pub looping: bool,
    play: (f64, f64),
    carry: f64,
    /// The selection.
    pub selection: Selection,
    /// The layer index edits go to.
    pub edit_target: u32,
    /// The active workspace.
    pub workspace: WorkspaceId,
    /// The rigExec space a Rig workspace is indexed off, if any.
    pub indexed_space: Option<PathId>,
    /// Prims hidden in the viewport (display only, never authored).
    pub hidden: BTreeSet<PathId>,
    /// Undo labels.
    pub history: UndoHistory,
    /// Change notices for this frame.
    pub changes: ChangeBus,
    /// Bumped whenever prims or rigs are added, removed or recomposed, so
    /// tools that cache what they read from the stage know to read again.
    pub structure_epoch: u64,
    /// Onion skin and motion trail settings.
    pub onion: OnionSkin,
    /// Whether meshes are drawn with the colours of their materials.
    pub materials: bool,
    /// Whether the renderer can draw them without: the menu offers the
    /// switch then.
    pub materials_offered: bool,
    /// The renderer draws the onion skin's ghosts.
    pub ghosts_offered: bool,
    /// The frame of the motion trail knot picked for editing. While it is
    /// not the playhead's, the gizmo sits on the control where it is at
    /// that frame and keys there; the playhead stays where it is.
    pub edit_frame: Option<f64>,
    /// The keys held down that change a drag while they are.
    pub holds: Holds,
    /// The keys the pointer's last sample came with.
    pub modifiers: ovrig_types::Modifiers,
    /// Where the marking menu about to open, or open, was asked for, while
    /// it is one that is about what is there.
    pub menu_at: Option<ovrig_types::Vec2>,
    /// The drag now beginning started on a manipulator's handle
    /// (`Tool::grabs`), which comes before whatever is drawn under it.
    pub over_handle: bool,
    /// The tap being handled came through a gizmo's handle: over nothing it
    /// leaves the selection as it is.
    pub through_handle: bool,
    /// The control whose wire the pointer is within reach of, as of the last
    /// hover: a press there takes it before whatever is under the wire, so
    /// that is what lights up there, and not the skin beneath.
    pub over_wire: Option<PathId>,
    /// Whether touching the character picks its controls in the rigging
    /// workspaces, where a tap on the skin else picks the mesh. In Animate
    /// it always does.
    pub touch_pose: bool,
    /// What a finger and the pencil do.
    pub touch: touch::TouchSettings,
    /// How many times a tool has put up the values of a drag that counts
    /// them. The pose on show says which of them it is of (the view's
    /// `pose_of`), so the tool can hold it against what it gave then.
    pub previews: u64,
    /// The drag in hand is one its tool can carry on and end without the
    /// scene: it previews through values it holds, and commits from them
    /// asking nothing new. Only such a drag may have the scene lent
    /// ([`Session::lent`]), and only while it is the one drag in hand. The
    /// tool says so, with the device that drags, each time it puts its
    /// values up; the app takes it back whenever a drag begins or ends, so
    /// it is never one contact's word for another's drag.
    pub lendable: Option<ovrig_types::PointerDevice>,
    /// Poses at other frames, for the ghosts and the trails.
    pub poses: PoseCache,
    /// Commits waiting for the scene to take them.
    pub outbox: Vec<Commit>,
    /// The strokes in a tool's hand ([`Session::stroke`]).
    run: Option<Run>,
    /// Strokes the stage would not take, for the user to say what becomes of
    /// them.
    pub kept: Vec<Kept>,
    asked: Asked,
    /// The switches asked for that the stage does not have yet.
    switches: Vec<Switch>,
    /// Whether the scene is away taking what was on the outbox; the app
    /// says ([`Session::unsettled`]).
    pub landing: bool,
    /// The scene is away, but with nothing to land: it is lent to a thread
    /// that makes the poses of the drag in hand, whose values are still up.
    pub lent: bool,
    /// What the wires want to know of a lent scene: the thread that has it
    /// answers with a pose it makes ([`Cover`]).
    pub cover_ask: Option<CoverAsk>,
    /// Its newest answer.
    pub cover: Option<Cover>,
    /// The steps that are away with the scene, each with its label, for
    /// [`Session::turning`].
    pub underway: Vec<(Step, String)>,
    /// What the File menu wants done with the stage's files, and how it
    /// went.
    pub stage: StageDesk,
    /// How far closing the app has come.
    pub closing: Closing,
    /// What the text editor is asking of the app.
    pub text_request: Option<TextRequest>,
    /// How the last [`TextRequest`] went.
    pub text_reply: Option<TextReply>,
    /// A spec a tool wants the text editor to show.
    pub text_open: Option<TextOpen>,
    /// How much of the viewport's left the text editor is docked over, in
    /// pixels; zero while it is closed. Panels beside it make room.
    pub text_dock: f32,
    /// The panels in windows of their own.
    pub undocked: Undocked,
    /// Something a tool has to say that is no refusal ("Saved 2 layers"):
    /// the app shows it at the top of the viewport for a few seconds.
    pub said: Option<String>,
    /// The last edit the scene would not make: its label, and why. A tool
    /// that waits for one of its own clears it first.
    pub refused: Option<(String, String)>,
    /// What a tool says at the top of the viewport in the frame being drawn,
    /// and where, its buttons included: the app's own notice goes under it.
    pub notice: Option<(ovrig_types::Rect, String)>,
    /// How many times the File menu has saved layers. What shows which
    /// layers have unsaved edits reads them again when it moves.
    pub saves: u64,
    /// The stage's files as it has them.
    pub stamps: Stamps,
    /// The node graph frames the selection when it next draws: set by a
    /// tool that sends the user there to wire what is selected.
    pub graph_frame: bool,
    /// The weight field the viewport draws on a mesh, if a tool shows one.
    pub heat: Option<Heat>,
    /// The tool whose panel has the mesh: its colours are the heat and a
    /// stroke on the mesh is its own. A tool that opens such a panel puts
    /// its id here, and one that finds another's closes its own. Empty
    /// for none.
    pub mesh_panel: &'static str,
    /// The points of a mesh the user last took, for a tool other than
    /// the one they were taken in to use.
    pub picked_points: Option<(PathId, Vec<u32>)>,
    /// Where the tools' panels were drawn in the last frame
    /// (`Viewport::claims`): a tool that takes a drag begun anywhere in
    /// the view leaves the ones begun on another's panel, and a panel
    /// that opens finds room beside them.
    pub panels: Vec<ovrig_types::Rect>,
    /// Where the panel that has the mesh ([`Session::mesh_panel`]) was
    /// last drawn, which the next one to take the mesh may open over.
    pub mesh_panel_rect: Option<ovrig_types::Rect>,
    /// The outliner is not down the right of the viewport: it was closed,
    /// or has a window of its own.
    pub outliner_away: bool,
    /// World points a tool wants the camera to frame when the viewport
    /// next draws, and the least they are taken to be across from their
    /// centre: what F frames while a tool has something of its own
    /// selected that is no prim.
    pub frame_points: Option<(Vec<ovrig_types::math::Vec3>, f64)>,
    /// The live session the stage is in, by name: edits go to it and not
    /// to a file.
    pub live_session: Option<String>,
    /// Geometry shown ahead of the stage while a hand has it.
    pub live: Live,
    /// A property to open in the property editor: a tool that lists one
    /// leaves it here when a finger or a pen taps it.
    pub munge: Option<PathId>,
    /// Properties whose edits were switched from what their value says, to
    /// keys (true) or to the default.
    pub edit_keys: BTreeMap<PathId, bool>,
    /// The wire a hand is pulling, if there is one.
    pub wire: Option<Wire>,
    /// How far, in pixels, a hand has dragged the camera round since the
    /// viewport last took it: a tool's drag that missed what it works on.
    pub turn: Vec2,
}

impl Session {
    /// A session on the Animate workspace at the start of the range.
    pub fn new(range: TimeRange) -> Session {
        Session {
            range,
            time: range.start,
            playing: false,
            rate: PlaybackRate::RealTime,
            looping: true,
            play: (range.start, range.end),
            carry: 0.0,
            selection: Selection::default(),
            edit_target: 0,
            workspace: "animate",
            indexed_space: None,
            hidden: BTreeSet::new(),
            history: UndoHistory::default(),
            changes: ChangeBus::default(),
            structure_epoch: 0,
            onion: OnionSkin::default(),
            materials: true,
            materials_offered: false,
            ghosts_offered: true,
            edit_frame: None,
            holds: Holds::default(),
            modifiers: ovrig_types::Modifiers::default(),
            menu_at: None,
            over_handle: false,
            through_handle: false,
            over_wire: None,
            touch_pose: false,
            touch: Default::default(),
            previews: 0,
            lendable: None,
            poses: PoseCache::default(),
            outbox: Vec::new(),
            run: None,
            kept: Vec::new(),
            switches: Vec::new(),
            landing: false,
            lent: false,
            cover_ask: None,
            cover: None,
            underway: Vec::new(),
            asked: Asked::default(),
            stage: StageDesk::default(),
            text_request: None,
            text_reply: None,
            text_open: None,
            text_dock: 0.0,
            undocked: Undocked::default(),
            said: None,
            refused: None,
            notice: None,
            saves: 0,
            stamps: Stamps::default(),
            closing: Closing::default(),
            graph_frame: false,
            heat: None,
            mesh_panel: "",
            picked_points: None,
            panels: Vec::new(),
            mesh_panel_rect: None,
            outliner_away: false,
            frame_points: None,
            live_session: None,
            live: Live::default(),
            munge: None,
            edit_keys: BTreeMap::new(),
            wire: None,
            turn: Vec2::default(),
        }
    }

    /// Leaves a transaction for the scene to take when the interaction is
    /// over; `release` drops the preview overrides as it does. Its undo
    /// step is recorded once it has landed. Strokes in a hand go first.
    pub fn commit(&mut self, transaction: Transaction, release: bool) {
        self.write_run();
        self.asked.edits += 1;
        self.outbox.push(Commit {
            step: Step::Edit,
            transaction,
            release,
            holds: None,
        });
    }

    /// Asks for the newest step to be taken back, after the commits already
    /// waiting. The scene does it away from the thread that draws, as it
    /// takes a commit. A stroke in a hand is taken back there.
    pub fn undo(&mut self) {
        if self.undo_stroke() {
            return;
        }
        self.write_run();
        self.ask(Step::Undo, "Undo");
    }

    /// Asks for the step last taken back to be put back.
    pub fn redo(&mut self) {
        if self.run.is_some() {
            // Whatever the stage had to put back went with the first stroke.
            return self.redo_stroke();
        }
        self.ask(Step::Redo, "Redo");
    }

    /// Asks for something to be turned on or off. The scene does it away
    /// from the thread that draws; until it has, [`Session::switches`] says
    /// what was asked, for a panel to show at once.
    pub fn switch(&mut self, label: &str, switch: Switch) {
        // Finding a pose changes nothing.
        if !matches!(switch, Switch::FindPose(_)) {
            self.write_run();
        }
        self.switches.push(switch.clone());
        self.ask(Step::Switch(switch), label);
    }

    /// The switches on their way to the stage, oldest first.
    pub fn switches(&self) -> &[Switch] {
        &self.switches
    }

    /// Whether a deformer is on its way to being on or off.
    pub fn switched(&self, deformer: PathId) -> Option<bool> {
        self.switches.iter().rev().find_map(|switch| match switch {
            Switch::Deformers(to) => to.iter().find(|(d, _)| *d == deformer).map(|(_, on)| *on),
            _ => None,
        })
    }

    /// The steps asked for so far: what tells one asked for since from one
    /// that the scene has taken in the same frame.
    pub fn asked(&self) -> Asked {
        self.asked
    }

    fn ask(&mut self, step: Step, label: &str) {
        match step {
            Step::Undo => self.asked.undos += 1,
            Step::Redo => self.asked.redos += 1,
            _ => self.asked.edits += 1,
        }
        self.outbox.push(Commit {
            step,
            transaction: Transaction {
                label: label.into(),
                commands: Vec::new(),
            },
            release: false,
            holds: None,
        });
    }

    /// Whether edits are on their way to the stage: waiting on the outbox,
    /// or with the thread that writes them. What a hand left is then still
    /// ahead of the stage, and what the scene says is from before it.
    pub fn unsettled(&self) -> bool {
        self.landing || !self.outbox.is_empty()
    }

    /// Whether anything done here has yet to reach the stage: an edit, an
    /// undo or a redo that waits, or is away with the scene, and strokes in
    /// a hand or refused.
    pub fn holds_work(&self) -> bool {
        !self.outbox.is_empty() || !self.underway.is_empty() || self.unwritten() > 0
    }

    /// Sends what is done here and not yet written on its way to the stage,
    /// for a save to have it. Returns whether any of it is still on its way:
    /// ask again until none is. What the stage would not have stays, and
    /// [`Session::holds_work`] goes on saying so.
    pub fn write_work(&mut self) -> bool {
        self.write_run();
        self.unsettled()
    }

    /// Whether an undo or a redo is on its way: what the stage has is then
    /// neither what it had nor what a hand is about to work on, and work
    /// begun from it would be from the wrong values.
    pub fn reverting(&self) -> bool {
        self.on_their_way().any(|(step, _)| step.turns_back())
    }

    /// The steps the history does not have yet, oldest first.
    pub fn on_their_way(&self) -> impl Iterator<Item = (&Step, &str)> {
        let waits = self.outbox.iter();
        let waits = waits.map(|c| (&c.step, c.transaction.label.as_str()));
        let away = self.underway.iter().map(|(step, l)| (step, l.as_str()));
        away.chain(waits)
    }

    /// The undo or redo asked for last, while it is on its way, and the label
    /// of what it takes back or puts back where the history knows it.
    pub fn turning(&self) -> Option<(&Step, Option<&str>)> {
        let mut done: Vec<&str> = self.history.done().map(|(_, label)| label).collect();
        let mut undone: Vec<&str> = self.history.undone().map(|(_, label)| label).collect();
        let mut last = None;
        for (step, name) in self.on_their_way() {
            let label = match step {
                Step::Undo => {
                    let label = done.pop();
                    undone.extend(label);
                    label
                }
                Step::Redo => {
                    let label = undone.pop();
                    done.extend(label);
                    label
                }
                Step::Edit => {
                    done.push(name);
                    undone.clear();
                    continue;
                }
                Step::Run {
                    labels, numbers, ..
                } => {
                    if numbers.is_empty() {
                        done.extend(labels.iter().map(String::as_str));
                        undone.clear();
                    }
                    continue;
                }
                Step::Switch(_) => continue,
            };
            last = Some((step, label));
        }
        last
    }

    /// The scene took a step or refused it: a switch is no longer on its way.
    pub fn over(&mut self, step: &Step) {
        if let Step::Switch(switch) = step {
            if let Some(at) = self.switches.iter().position(|s| s == switch) {
                self.switches.remove(at);
            }
        }
    }

    /// The scene would not take a step.
    pub fn turned_down(&mut self, step: &Step, label: &str, why: &str) {
        self.over(step);
        if matches!(step, Step::Edit | Step::Run { .. }) {
            self.refused = Some((label.into(), why.into()));
        }
    }

    /// Records what became of a step the scene took.
    pub fn stepped(&mut self, step: Step, label: String) {
        self.over(&step);
        match step {
            Step::Switch(Switch::FindPose(_)) => {}
            // No step of the history, but views of the stage are stale.
            Step::Switch(_) => self.history.touch(),
            Step::Edit => self.history.record(label),
            Step::Run {
                labels, numbers, ..
            } if numbers.is_empty() => {
                for label in labels {
                    self.history.record(label);
                }
            }
            Step::Run { numbers, .. } => self.history.landed(&numbers),
            Step::Undo => {
                self.history.undo();
            }
            Step::Redo => {
                self.history.redo();
            }
        }
    }

    /// The current time.
    pub fn time(&self) -> f64 {
        self.time
    }

    /// Sets the time, clamped to the range.
    pub fn set_time(&mut self, time: f64) {
        self.time = self.range.clamp(time);
    }

    /// The playback range: the frames playback runs over, inside the
    /// scene's range (the inner handles of the timeline's range bar).
    pub fn play_range(&self) -> (f64, f64) {
        let start = self.range.clamp(self.play.0);
        (start, self.range.clamp(self.play.1).max(start))
    }

    /// Sets the playback range, clamped into the scene's range. A start
    /// after the end pushes the end along.
    pub fn set_play_range(&mut self, start: f64, end: f64) {
        let start = self.range.clamp(start);
        self.play = (start, self.range.clamp(end).max(start));
    }

    /// Takes a new scene range, as when the stage's startTimeCode or
    /// endTimeCode changes under the session. A playback range that ran
    /// over the whole old range runs over the whole new one; a narrower one
    /// and the time are clamped into it.
    pub fn set_range(&mut self, range: TimeRange) {
        if range == self.range {
            return;
        }
        let whole = self.play_range() == (self.range.start, self.range.end);
        self.range = range;
        self.play = if whole {
            (range.start, range.end)
        } else {
            self.play_range()
        };
        self.carry = 0.0;
        self.time = range.clamp(self.time);
    }

    /// Starts or stops playback. Starting at the end of a range that does
    /// not loop starts again from its beginning.
    pub fn toggle_play(&mut self) {
        self.playing = !self.playing;
        self.carry = 0.0;
        let (start, end) = self.play_range();
        if self.playing && !self.looping && self.time >= end {
            self.time = start;
        }
    }

    /// Steps `frames` whole frames and stops playback.
    pub fn step(&mut self, frames: i32) {
        self.playing = false;
        self.set_time(self.time.round() + frames as f64);
    }

    /// Advances playback by `seconds` of wall time, in whole frames at the
    /// frame rate. Returns true when the time changed. Outside the playback
    /// range, playback starts at its beginning; at its end it loops or
    /// stops.
    pub fn advance(&mut self, seconds: f64) -> bool {
        if !self.playing || self.range.fps <= 0.0 {
            self.carry = 0.0;
            return false;
        }
        let period = 1.0 / self.range.fps;
        self.carry += seconds.max(0.0);
        // A hair of slack so a frame timer at exactly 1/fps never slips.
        let due = ((self.carry + 1e-9) / period).floor();
        if due < 1.0 {
            return false;
        }
        let frames = match self.rate {
            PlaybackRate::RealTime => {
                self.carry -= due * period;
                due
            }
            PlaybackRate::EveryFrame => {
                // Never skip: drop the backlog instead.
                self.carry = 0.0;
                1.0
            }
        };
        let (start, end) = self.play_range();
        let before = self.time;
        let mut t = if self.time < start || self.time > end {
            start
        } else {
            self.time.round() + frames
        };
        if t > end {
            if self.looping {
                t = start + (t - start) % (end - start + 1.0);
            } else {
                t = end;
                self.playing = false;
            }
        }
        self.time = t;
        self.time != before
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stage_request_waits_its_turn_and_has_an_answer_of_its_own() {
        let mut desk = StageDesk::default();
        let save = StageRequest::Save {
            layers: vec!["shot.usda".into()],
        };
        let open = StageRequest::Open {
            layer: "next.usda".into(),
            agreed: 0,
        };
        let (first, second) = (desk.ask(save.clone()), desk.ask(open.clone()));
        assert_ne!(first, second);
        assert_eq!(desk.take(), Some((first, save)));
        assert_eq!(desk.next(), Some(&open));
        // The answers come the other way round, and nobody has another's.
        assert_eq!(desk.reply(first), None);
        desk.answer(second, Err("broken".into()));
        assert_eq!(desk.reply(first), None);
        desk.answer(first, Ok(()));
        assert_eq!(desk.reply(second), Some(Err("broken".into())));
        assert_eq!(desk.reply(first), Some(Ok(())));
        assert_eq!(desk.reply(first), None, "it is read once");
    }

    fn id(n: u64) -> PathId {
        PathId(n)
    }

    #[test]
    fn an_undo_is_named_also_with_others_away_before_it() {
        let mut session = Session::new(TimeRange {
            start: 1.0,
            end: 2.0,
            fps: 24.0,
        });
        session.history.record("one".to_string());
        session.history.record("two".to_string());
        session.undo();
        assert_eq!(session.turning(), Some((&Step::Undo, Some("two"))));
        // The first is away, and the history has it once it is back.
        session.underway = vec![(Step::Undo, "Undo".into())];
        session.outbox.clear();
        assert_eq!(session.turning(), Some((&Step::Undo, Some("two"))));
        assert!(session.reverting());
        session.undo();
        assert_eq!(session.turning(), Some((&Step::Undo, Some("one"))));
        session.redo();
        session.redo();
        assert_eq!(session.turning(), Some((&Step::Redo, Some("two"))));
        session.underway.clear();
        session.outbox.clear();
        assert_eq!(session.turning(), None);
    }

    #[test]
    fn playback_runs_whole_frames_at_the_frame_rate_inside_the_play_range() {
        let mut s = Session::new(TimeRange {
            start: 1.0,
            end: 100.0,
            fps: 24.0,
        });
        s.set_play_range(10.0, 12.0);
        s.toggle_play();
        // Outside the play range, playback starts at its beginning.
        assert!(s.advance(1.0 / 24.0));
        assert_eq!(s.time(), 10.0);
        // A 60 Hz display steps every second or third refresh.
        let steps = (0..6).filter(|_| s.advance(1.0 / 60.0)).count();
        assert_eq!(steps, 2);
        assert_eq!(s.time(), 12.0);
        // Loops back to the start.
        assert!(s.advance(1.0 / 24.0));
        assert_eq!(s.time(), 10.0);
    }

    #[test]
    fn real_time_skips_and_every_frame_does_not() {
        let range = TimeRange {
            start: 1.0,
            end: 100.0,
            fps: 24.0,
        };
        let mut real = Session::new(range);
        real.toggle_play();
        real.advance(4.0 / 24.0);
        assert_eq!(real.time(), 5.0);
        let mut every = Session::new(range);
        every.rate = PlaybackRate::EveryFrame;
        every.toggle_play();
        every.advance(4.0 / 24.0);
        assert_eq!(every.time(), 2.0);
    }

    #[test]
    fn once_stops_at_the_end_and_restarts_from_the_beginning() {
        let mut s = Session::new(TimeRange {
            start: 1.0,
            end: 3.0,
            fps: 24.0,
        });
        s.looping = false;
        s.toggle_play();
        s.advance(10.0);
        assert_eq!(s.time(), 3.0);
        assert!(!s.playing);
        s.toggle_play();
        assert_eq!(s.time(), 1.0);
        s.set_play_range(5.0, 0.0);
        assert_eq!(s.play_range(), (3.0, 3.0));
        s.step(-1);
        assert_eq!(s.time(), 1.0);
        assert!(!s.playing);
    }

    #[test]
    fn a_new_scene_range_carries_a_whole_play_range_and_clamps_a_narrow_one() {
        let range = |start, end| TimeRange {
            start,
            end,
            fps: 24.0,
        };
        let mut s = Session::new(range(1.0, 120.0));
        s.set_time(100.0);
        // A play range over the whole range follows it out and in.
        s.set_range(range(1.0, 200.0));
        assert_eq!(s.play_range(), (1.0, 200.0));
        assert_eq!(s.time(), 100.0);
        s.set_range(range(10.0, 50.0));
        assert_eq!(s.play_range(), (10.0, 50.0));
        assert_eq!(s.time(), 50.0);
        // A narrower one stays where it was, clamped into the new range.
        s.set_play_range(20.0, 40.0);
        s.set_range(range(1.0, 30.0));
        assert_eq!(s.play_range(), (20.0, 30.0));
        s.set_range(range(1.0, 100.0));
        assert_eq!(s.play_range(), (20.0, 30.0));
        assert_eq!(s.range, range(1.0, 100.0));
    }

    #[test]
    fn selection_modes() {
        let mut sel = Selection::default();
        sel.apply(SelectMode::Replace, &[id(1), id(2)]);
        assert_eq!(sel.lead(), Some(id(1)));
        sel.apply(SelectMode::Add, &[id(2), id(3)]);
        assert_eq!(sel.items(), &[id(1), id(2), id(3)]);
        sel.apply(SelectMode::Toggle, &[id(1), id(4)]);
        assert_eq!(sel.items(), &[id(2), id(3), id(4)]);
        sel.apply(SelectMode::Remove, &[id(3)]);
        assert_eq!(sel.items(), &[id(2), id(4)]);
        sel.apply(SelectMode::Replace, &[PathId::INVALID]);
        assert!(sel.is_empty());
    }

    #[test]
    fn undo_history_drops_redo_on_new_work() {
        let mut history = UndoHistory::default();
        history.record("Key Arm");
        history.record("Key Leg");
        assert_eq!(history.undo(), Some("Key Leg"));
        assert_eq!(history.redo_depth(), 1);
        history.record("Key Head");
        assert_eq!(history.redo_depth(), 0);
        assert_eq!(history.undo_depth(), 2);
    }

    #[test]
    fn playback_loops_inside_the_range() {
        let mut session = Session::new(TimeRange {
            start: 1.0,
            end: 24.0,
            fps: 24.0,
        });
        session.playing = true;
        session.set_time(23.0);
        session.advance(2.0 / 24.0);
        assert_eq!(session.time(), 1.0);
        session.set_time(100.0);
        assert_eq!(session.time(), 24.0);
    }

    #[test]
    fn what_changed_is_told_from_a_stamp_that_was_seen_and_no_other() {
        let mut touched = Touched::default();
        assert_eq!(touched.since(0, 0), None);
        touched.note(3, 4, &[7, 8]);
        touched.note(4, 5, &[9]);
        assert_eq!(touched.since(3, 5), Some(&[7, 8, 9][..]));
        assert_eq!(touched.since(4, 5), Some(&[9][..]));
        assert_eq!(touched.since(5, 5), Some(&[][..]));
        assert_eq!(touched.since(2, 5), None);
        assert_eq!(touched.since(5, 6), None, "it was changed and not told");
        // The whole array was replaced between: nothing older is known.
        touched.note(9, 10, &[1]);
        assert_eq!(touched.since(5, 10), None);
        assert_eq!(touched.since(9, 10), Some(&[1][..]));
        let many: Vec<u32> = (0..Touched::MOST as u32).collect();
        touched.note(10, 11, &many);
        assert_eq!(touched.since(9, 11), None);
        assert_eq!(touched.since(10, 11).map(<[u32]>::len), Some(many.len()));
    }
}
