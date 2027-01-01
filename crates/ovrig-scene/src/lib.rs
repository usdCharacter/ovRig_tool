//! The scene: the USD stage, its rigs and their RigExec evaluation.
//!
//! [`Scene`] is the app's only door to USD and RigExec. The native scene
//! (feature `native`) wraps `ovrigScene`, which owns the stage, evaluates
//! rigs through RigExec's unified loop on its own workers and hands back one
//! [`PosePacket`] per generation. [`NullScene`] is an in-memory stand-in with
//! a small rig, so every crate above can be tested without USD or a GPU.

use null_sculpt::NullSculpt;
use ovrig_core::{
    Command, Commit, Held, LeftOut, Session, Stamps, Step, Switch, TextReply, TextRequest,
    Transaction,
};
use ovrig_types::math::{self, Avars, RotationOrder};
use ovrig_types::{
    other_side, AnimBlend, AnimLayer, AnimLayerEdit, ArcArm, ArcKind, BadRig, Change, ChangeKind,
    Channel, ChannelKind, ChannelType, CompositionArc, ControlFrame, CurveEdit, CurveInfo,
    CurveSource, Deformer, Error, ExecKind, ExecOp, FileLayer, FiringShape, FrameState, Generation,
    GuideLine, Interp, Key, LayerInfo, LayerText, Limb, Matrix4, MeshHit, MeshMaterials,
    MeshTopology, MoverInfo, NewArc, OperatorCaps, OperatorType, Opinion, OpinionKind, PathId,
    Picker, PickerButton, PickerButtonKind, PickerPanel, Picture, PictureFile, Pose, PoseGoal,
    PoseInterpolator, PoseReader, PoseType, PrimInfo, ProfileOp, ProfileReport, ProfileScope,
    PropertyInfo, Result, Rgba, RigRole, RootAssets, SculptNews, SculptResult, SculptStroke,
    SculptTarget, Shape, ShapeDeltas, ShapeEdit, ShapeItem, ShapeResult, ShapeSample, SkinClip,
    SkinEdit, SkinItem, SkinLayout, SkinResult, SpaceSwitch, StackArc, StackOpinion, Status,
    Subset, SubsetEdit, SubsetElement, SurfaceReach, TextError, TextLayer, TimeRange, TouchFace,
    TouchHit, TouchMesh, TouchRegion, ValueInfo, ValueSource, ValueType, Vec2, WeightEdit,
    WeightKind, WeightNode, IDENTITY,
};
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

#[cfg(feature = "native")]
mod native;
mod nothing;
mod null_sculpt;
mod recall;
mod sampled;
mod sculpt;
#[cfg(feature = "native")]
pub use native::{end_process, NativeScene, TouchTrees};
pub use nothing::Nothing;
pub use recall::{Asked, Away, Left, Memo, Recording};
pub use sculpt::{InHand, Sculpt, Trial};

pub use ovrig_types::{PosePacket, SkinRows};

/// The reading of a picture ([`Scene::picture`]); `None` for a file that is
/// not there or holds none.
pub type PictureJob = Box<dyn FnOnce() -> Option<Picture> + Send>;

/// `avars:tx`, `avars:ty`, `avars:tz`.
pub const AVAR_T: [&str; 3] = ["avars:tx", "avars:ty", "avars:tz"];
/// `avars:rx`, `avars:ry`, `avars:rz`, degrees.
pub const AVAR_R: [&str; 3] = ["avars:rx", "avars:ry", "avars:rz"];
/// `avars:sx`, `avars:sy`, `avars:sz`.
pub const AVAR_S: [&str; 3] = ["avars:sx", "avars:sy", "avars:sz"];

/// Namespaces a rig keeps animator dials in: avars, and the float dials of
/// the reverse foot, the face and space switches.
pub const RIG_PREFIXES: [&str; 4] = ["avars:", "foot:", "face:", "spaces:"];

/// Rig-namespace attributes that configure a control rather than pose it.
pub const CONFIG_CHANNELS: [&str; 4] = [
    "avars:rotationOrder",
    "avars:rotationSign",
    "avars:unitScaleFactor",
    "avars:defaultSpace",
];

/// True for an attribute name an animator poses: in a rig namespace and
/// not a config channel. (Whether a mover drives it is the scene's call.)
pub fn is_pose_channel(name: &str) -> bool {
    RIG_PREFIXES.iter().any(|p| name.starts_with(p)) && !CONFIG_CHANNELS.contains(&name)
}

/// How the null scene describes a rig channel: centimetres and degrees,
/// scale resetting to one, config channels read only.
fn null_channel(attribute: PathId, name: String, animated: bool) -> Channel {
    let config = CONFIG_CHANNELS.contains(&name.as_str());
    let mut channel = Channel {
        attribute,
        animated,
        config,
        ..Channel::default()
    };
    if AVAR_T.contains(&name.as_str()) {
        channel.kind = ChannelKind::Translate;
        channel.unit = "cm".into();
        (channel.minimum, channel.maximum) = (-100.0, 100.0);
    } else if AVAR_R.contains(&name.as_str()) {
        channel.kind = ChannelKind::Rotate;
        channel.unit = "deg".into();
        (channel.minimum, channel.maximum) = (-180.0, 180.0);
    } else if AVAR_S.contains(&name.as_str()) {
        channel.kind = ChannelKind::Scale;
        (channel.maximum, channel.fallback) = (2.0, 1.0);
    } else if config {
        channel.kind = ChannelKind::Other;
        channel.value_type = ChannelType::Token;
        channel.editable = false;
    }
    channel.name = name;
    channel
}

/// The path ids of a control's nine transform avars, interned.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AvarIds {
    /// Translate channels.
    pub translate: [PathId; 3],
    /// Rotate channels.
    pub rotate: [PathId; 3],
    /// Scale channels.
    pub scale: [PathId; 3],
}

impl AvarIds {
    /// Interns `<mover>.avars:*` for a mover.
    pub fn of(scene: &mut dyn Scene, mover: PathId) -> Result<AvarIds> {
        let prim = scene.path_text(mover)?;
        let mut ids = |names: [&str; 3]| -> Result<[PathId; 3]> {
            Ok([
                scene.path_id(&format!("{prim}.{}", names[0]))?,
                scene.path_id(&format!("{prim}.{}", names[1]))?,
                scene.path_id(&format!("{prim}.{}", names[2]))?,
            ])
        };
        Ok(AvarIds {
            translate: ids(AVAR_T)?,
            rotate: ids(AVAR_R)?,
            scale: ids(AVAR_S)?,
        })
    }

    /// Each channel id with its value from `avars`.
    pub fn values(&self, avars: &Avars) -> [(PathId, f64); 9] {
        let mut out = [(PathId::INVALID, 0.0); 9];
        for i in 0..3 {
            out[i] = (self.translate[i], avars.translate[i]);
            out[3 + i] = (self.rotate[i], avars.rotate[i]);
            out[6 + i] = (self.scale[i], avars.scale[i]);
        }
        out
    }
}

/// True when a guide's three scales are all authored and all zero.
fn guide_collapsed(scales: [Option<f64>; 3]) -> bool {
    scales.iter().all(|scale| *scale == Some(0.0))
}

/// How far a copy of a rig is, for `Scene::shapes_copy`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShapesCopy {
    /// Nothing given has shapes, nor waits for a copy.
    None,
    /// Ask again in the next frame.
    Coming,
    /// The rig changes too often, or cannot be copied.
    Refused,
    /// It is there, or a shape has the rig open.
    Made,
}

/// The scene interface. All edits go through [`Scene::apply`], one
/// transaction per undo step.
pub trait Scene {
    /// Interns a prim or property path.
    fn path_id(&mut self, path: &str) -> Result<PathId>;
    /// The text of an interned path.
    fn path_text(&self, id: PathId) -> Result<String>;
    /// The stage's frame range.
    fn time_range(&self) -> TimeRange;
    /// Asks for evaluation at a time. The pose arrives on a later poll.
    fn set_time(&mut self, time: f64) -> Result<()>;
    /// The newest evaluated pose, if a newer one than the last taken exists.
    fn take_pose(&mut self) -> Option<PosePacket>;
    /// Reads what a stage's first picture shows, on the thread that opened
    /// it: the controls' wires, and the poses the correctives are read at.
    fn read_first(&mut self) {
        self.guide_lines();
        for of in self.pose_interpolators() {
            self.interpolator_poses(of.interpolator);
            self.pose_readers(of.interpolator);
        }
    }
    /// The first rig that is not in the newest pose, as it did not evaluate,
    /// or with none the first that left a skin out.
    fn bad_rig(&mut self) -> Option<BadRig> {
        None
    }
    /// The pose at another time, with the overrides in force. The current
    /// time and its pose are untouched, and the packet's generation is 0.
    fn pose_at(&mut self, _time: f64) -> Option<PosePacket> {
        None
    }
    /// The pose at another time were the overrides keyed at `key_time` and
    /// not held at every time: what an edit previewed there shows at `time`
    /// once it lands. A NaN `key_time` is [`Scene::pose_at`].
    fn pose_keyed(&mut self, time: f64, _key_time: f64) -> Option<PosePacket> {
        self.pose_at(time)
    }
    /// A usda layer of ghosts for an onion skin, and the meshes it copies:
    /// under its default prim, ghost `i` of the mesh at `n` in that list is
    /// `g{i}/m{n}`, shaded in `tints[i]`, with the mesh's topology and no
    /// points yet. `None` where there is no stage to copy from.
    fn ghost_layer(&mut self, _tints: &[Rgba]) -> Option<(String, Vec<PathId>)> {
        None
    }
    /// Lends the rigs' evaluator to the calling thread (`lent`), or takes
    /// it back (`ovrig_scene_lend`). A scene is with one thread at a time;
    /// while it is lent, an evaluation another thread asks for is counted.
    /// Returns how many there have been, which is to be none.
    fn lend(&mut self, lent: bool) -> u64 {
        let _ = lent;
        0
    }

    /// Whether [`Scene::set_overrides`] values are in force, so the pose is
    /// a preview of an edit and not what the stage holds.
    fn overriding(&self) -> bool {
        false
    }
    /// Rig roots on the stage.
    fn rigs(&self) -> Vec<PathId>;
    /// A rig's authoring movers, in evaluation order.
    fn movers(&self, rig: PathId) -> Vec<MoverInfo>;
    /// Layer identifiers of the sublayer tree, strongest first, muted
    /// layers included; an index here is a layer index everywhere.
    fn layers(&self) -> Vec<String>;
    /// Where edits go: a layer the stage composes, by its index.
    fn set_edit_target(&mut self, layer: u32) -> Result<()>;
    /// Applies a transaction as one undo step.
    fn apply(&mut self, transaction: &Transaction) -> Result<()>;
    /// Applies strokes that were made one after the other on one shape
    /// ([`Step::Run`]): all of them as one change with an undo step each, or
    /// none, and then says which it was that would not go, if it was one. The
    /// last `undone` are steps to put back, and not on the stage.
    fn apply_run(
        &mut self,
        transaction: &Transaction,
        labels: &[String],
        undone: usize,
    ) -> std::result::Result<(), (Option<usize>, Error)> {
        for (n, command) in transaction.commands.iter().enumerate() {
            let one = Transaction {
                label: labels.get(n).cloned().unwrap_or_default(),
                commands: vec![command.clone()],
            };
            if let Err(error) = self.apply(&one) {
                for _ in 0..n {
                    let _ = self.undo();
                }
                return Err((Some(n), error));
            }
        }
        for _ in 0..undone {
            self.undo().map_err(|error| (None, error))?;
        }
        Ok(())
    }
    /// Undoes one step.
    fn undo(&mut self) -> Result<()>;
    /// Redoes one step.
    fn redo(&mut self) -> Result<()>;
    /// How many times the stage has been written to: a transaction, an
    /// undo or redo, the edit target, a mute, or a session-layer switch.
    /// Nothing may raise it while a pointer is moving or a frame is drawn;
    /// the shell checks that. Previews (overrides, curve previews) do not
    /// count: they author nothing.
    fn authored(&self) -> u64 {
        0
    }
    /// Has the edits, undos and redos from here to the next
    /// [`Scene::settle`] only write to the stage: that evaluates the rigs
    /// with all of them at once.
    fn evaluate_later(&mut self) {}
    /// Holds these from when the rigs evaluate with what was written since
    /// [`Scene::evaluate_later`], in place of what is held now: no pose has
    /// the one without the other. An attribute that is not there by then is
    /// left out.
    fn hold_next(&mut self, values: &[(PathId, f64)]) -> Result<()> {
        let each = values.iter().map(|(id, value)| (*id, vec![*value]));
        self.set_overrides(&each.collect::<Vec<_>>())
    }
    /// Begins the compile the edits since [`Scene::evaluate_later`] need, if
    /// they do. [`Scene::settle`] does so itself: this is for who wants the
    /// pose before what that reads.
    fn compile(&mut self) {}
    /// Whether a rig is being compiled again after an edit, on a thread of
    /// its own that the last [`Scene::settle`] began. The scene can be used
    /// meanwhile and waits for nothing: it lists the stage as it is now, has
    /// no new pose, keeps overrides for when it is done, and is
    /// [`Status::Pending`] where it would have to evaluate. What writes to
    /// the stage does wait, so an edit is for [`Scene::compiled`] first.
    fn compiling(&self) -> bool {
        false
    }
    /// Whether that is done, so that [`Scene::compiled`] will not wait.
    fn compile_done(&self) -> bool {
        false
    }
    /// Ends a compile and evaluates the pose, away from the thread that
    /// draws. Says what was taken back since it was last asked because the
    /// rigs did not evaluate with it.
    fn compiled(&mut self) -> Option<TakenBack> {
        None
    }
    /// Does now the reading an edit has made stale (the pose, the touch
    /// meshes, what the panels list), so the next frame does not. Called
    /// where a commit lands, away from the thread that draws. It is asked
    /// between one read and the next whether to `stop`: a hand that has come
    /// down wants the scene back more than a warm one.
    fn settle(&mut self, stop: &dyn Fn() -> bool) {
        let _ = stop;
    }
    /// Change notices since the last poll.
    fn poll_changes(&mut self) -> Vec<Change>;
    /// Cache state per frame for the timeline's cache strip.
    fn frame_states(&self, range: TimeRange) -> Vec<FrameState>;
    /// Warms the frames of `range` around the current time on background
    /// workers, spending at most `budget_ms` on this thread and never
    /// waiting on a worker (`ovrig_scene_warm`). Called once a frame.
    /// Answers how many frames the workers have delivered so far.
    fn warm(&mut self, _range: TimeRange, _budget_ms: f64) -> u64 {
        0
    }
    /// Whether warming waits for [`Scene::prepare_warm`]: there are frames
    /// to warm, and the stage has changed since the rigs were prepared.
    fn warm_due(&self) -> bool {
        false
    }
    /// Takes a step in readying the rigs for the workers as the stage now
    /// stands; [`Scene::warm_due`] says whether there is another. One can take
    /// half a second, so it is not for the thread that draws.
    fn prepare_warm(&mut self) {}

    /// About how long that will take in all, in milliseconds.
    fn warm_cost(&self) -> f64 {
        0.0
    }

    /// A control's frame and channel values at the current time, for the
    /// gizmo. Previews set with [`Scene::set_overrides`] are included.
    fn control_frame(&self, mover: PathId) -> Result<ControlFrame> {
        let _ = mover;
        Err(Error::new(
            Status::Unavailable,
            "control frames arrive with ovrigScene over RigExec",
        ))
    }

    /// The times the prims' animated attributes have keys at, sorted, for
    /// the timeline's key lane. Time samples count as keys.
    fn key_times(&self, prims: &[PathId]) -> Vec<f64> {
        let _ = prims;
        Vec::new()
    }

    /// An attribute's animation as a curve (`ovrig_scene_curve`); `None`
    /// when it is not an attribute.
    fn curve(&self, attribute: PathId) -> Option<CurveInfo> {
        let _ = attribute;
        None
    }

    /// The curve's keys, earliest first (`ovrig_scene_curve_keys`).
    fn curve_keys(&self, attribute: PathId) -> Vec<Key> {
        let _ = attribute;
        Vec::new()
    }

    /// The attribute's authored value at `count` times spread evenly from
    /// `start` to `end`, both included, for drawing its curve; NaN where it
    /// has none (`ovrig_scene_curve_values`). Previews are left out.
    fn curve_values(&self, attribute: PathId, start: f64, end: f64, count: u32) -> Vec<f64> {
        let _ = (attribute, start, end, count);
        Vec::new()
    }

    /// What `edit` would make of the curve, without editing anything: its
    /// keys, and its values as [`Scene::curve_values`] spreads them
    /// (`ovrig_scene_curve_preview`). `None` when the edit does not apply.
    /// The graph editor draws a drag with it before the drag is committed.
    fn curve_preview(
        &self,
        attribute: PathId,
        edit: &CurveEdit,
        start: f64,
        end: f64,
        count: u32,
    ) -> Option<(Vec<Key>, Vec<f64>)> {
        let _ = (attribute, edit, start, end, count);
        None
    }

    /// [`Scene::set_overrides`] for values that preview a key at `key_time`
    /// and not a value held at every time: the pose shows what keying them
    /// there leaves at the time evaluated, so an edit at another frame is
    /// previewed without moving the scene time. A scene without curves
    /// holds them.
    fn set_overrides_keyed(&mut self, values: &[(PathId, Vec<f64>)], _key_time: f64) -> Result<()> {
        self.set_overrides(values)
    }

    /// Shows curves as `edits` would leave them, without editing anything
    /// (`ovrig_scene_preview_curves`): the pose here and at other times
    /// follows a tangent or a key being dragged. Each call replaces the
    /// last; an empty one ends the preview.
    fn preview_curves(&mut self, edits: &[(PathId, CurveEdit)]) -> Result<()> {
        if edits.is_empty() {
            return Ok(());
        }
        Err(Error::new(
            Status::Unavailable,
            "curve previews arrive with ovrigScene over RigExec",
        ))
    }

    /// Replaces the interactive previews: values RigExec evaluates with but
    /// never authors (a gizmo drag before release). An empty set clears them.
    fn set_overrides(&mut self, values: &[(PathId, Vec<f64>)]) -> Result<()> {
        let _ = values;
        Err(Error::new(
            Status::Unavailable,
            "interactive overrides arrive with ovrigScene over RigExec",
        ))
    }

    /// An attribute's value at the current time, previews included, as
    /// numbers; `None` when it has no numeric value.
    fn attribute_value(&self, attribute: PathId) -> Option<Vec<f64>> {
        let _ = attribute;
        None
    }

    /// The avar an edit of `attribute` lands on: a proxy avar's source (the
    /// control avar at the end of its one-connection chain), else the
    /// attribute itself. Edits, previews and reads of a proxy already go to
    /// its source; tools use this to write each source once.
    fn avar_source(&mut self, attribute: PathId) -> PathId {
        attribute
    }

    /// The stage's control pickers (`RigExecPicker` prims), in tab order.
    fn pickers(&mut self) -> Vec<Picker> {
        Vec::new()
    }

    /// The controls under `scope` (a rig, or any prim above controls), or
    /// on the whole stage when `scope` is invalid, in stage order.
    fn controls(&mut self, scope: PathId) -> Vec<PathId> {
        let _ = scope;
        Vec::new()
    }

    /// Whether a control has a shape to draw and pick. A rig's helper
    /// controls (constraint targets, followers, bend offsets) are controls
    /// by schema but author a guide of no size, `guide:scaleX`, `Y` and `Z`
    /// all zero: nothing an animator sees or poses. A control that authors
    /// no guide scale counts as drawn.
    fn control_drawn(&mut self, control: PathId) -> bool {
        let Ok(path) = self.path_text(control) else {
            return false;
        };
        let mut scales = [None; 3];
        for (scale, axis) in scales.iter_mut().zip(["X", "Y", "Z"]) {
            *scale = self
                .path_id(&format!("{path}.guide:scale{axis}"))
                .ok()
                .and_then(|id| self.attribute_value(id))
                .and_then(|value| value.first().copied());
        }
        !guide_collapsed(scales)
    }

    /// [`Scene::control_drawn`] of each of these, which is much less than
    /// asking one by one.
    fn controls_drawn(&mut self, controls: &[PathId]) -> Vec<bool> {
        controls.iter().map(|c| self.control_drawn(*c)).collect()
    }

    /// A control's or joint's pose channels: its rig-namespace attributes
    /// an animator poses, less config channels and anything a mover writes.
    /// With `authored_only`, just those with a value authored, which is what
    /// zeroing the control clears.
    fn pose_channels(&mut self, prim: PathId, authored_only: bool) -> Vec<PathId> {
        let _ = (prim, authored_only);
        Vec::new()
    }

    /// A control's rig-namespace channels as the avar HUD lists them:
    /// translate, rotate and scale first, then custom dials, then config,
    /// each with its unit, range and reset value.
    fn channels(&mut self, prim: PathId) -> Vec<Channel> {
        let _ = prim;
        Vec::new()
    }

    /// Whether the controls under `scope` show, leaving out controls the
    /// rig itself hides. False when there are none.
    fn controls_visible(&mut self, scope: PathId) -> bool {
        let _ = scope;
        false
    }

    /// Hides or shows the controls under `scope` with a session opinion.
    /// The rig's layers never change, so this is not an undo step.
    fn set_controls_visible(&mut self, scope: PathId, visible: bool) -> Result<()> {
        let _ = (scope, visible);
        Err(Error::new(
            Status::Unavailable,
            "control visibility arrives with ovrigScene over RigExec",
        ))
    }

    /// The stage's switchable IK/FK limbs, one per match constraint, in
    /// stage order.
    fn limbs(&mut self) -> Vec<Limb> {
        Vec::new()
    }

    /// A double array a rig published at the current time, previews
    /// included (a match's `outputs:ikValues` or `outputs:fkValues`), or
    /// `None` when no rig published it.
    fn published_values(&mut self, property: PathId) -> Option<Vec<f64>> {
        let _ = property;
        None
    }

    /// The root layer's sublayer tree, in [`Scene::layers`] order. A scene
    /// that reads no tree reports its layers under the root, none muted.
    fn layer_tree(&mut self) -> Vec<LayerInfo> {
        self.layers()
            .into_iter()
            .enumerate()
            .map(|(i, identifier)| LayerInfo {
                name: identifier
                    .rsplit(['/', '\\'])
                    .next()
                    .unwrap_or(&identifier)
                    .to_string(),
                identifier,
                parent: (i > 0).then_some(0),
                depth: u32::from(i > 0),
                ..LayerInfo::default()
            })
            .collect()
    }

    /// Every file the stage uses, the root layer first, then its layer
    /// stack, then the rest: which have unsaved edits and which a save can
    /// write. The session layer is not one.
    fn file_layers(&mut self) -> Vec<FileLayer> {
        Vec::new()
    }

    /// Saves those of `paths` ([`FileLayer::path`]) that have unsaved
    /// edits, each to its own file. Not an edit and not an undo step.
    fn save_layers(&mut self, paths: &[String]) -> Result<()> {
        let _ = paths;
        Err(Error::new(
            Status::Unavailable,
            "saving arrives with ovrigScene over RigExec",
        ))
    }

    /// The root layer's asset paths: how many are relative to it and how
    /// many name nothing.
    fn root_assets(&mut self) -> RootAssets {
        RootAssets::default()
    }

    /// Puts every layer with unsaved edits back to what is in its file, in
    /// every stage that shares it. Fails with nothing changed when a file
    /// cannot be read; with `check_only` finding that out is all it does.
    fn revert_layers(&mut self, check_only: bool) -> Result<()> {
        let _ = check_only;
        Ok(())
    }

    /// Writes a copy of the root layer, unsaved edits included, to the
    /// file `to`, with its relative asset paths written for a layer kept
    /// at `anchor`. With no anchor the copy is for a place no local path
    /// reaches, and a layer with relative asset paths is refused.
    fn export_root(&mut self, to: &str, anchor: &str) -> Result<()> {
        let _ = (to, anchor);
        Err(Error::new(
            Status::Unavailable,
            "saving arrives with ovrigScene over RigExec",
        ))
    }

    /// Save as: makes the file `path` the root layer's and saves it
    /// there, its relative asset paths written again when the directory
    /// changes. The stage, the edit target and the undo steps carry on.
    fn adopt_root(&mut self, path: &str) -> Result<()> {
        let _ = path;
        Err(Error::new(
            Status::Unavailable,
            "saving arrives with ovrigScene over RigExec",
        ))
    }

    /// Whether the scene can join a real live session.
    fn live_supported(&self) -> bool {
        false
    }

    /// Joins a live session: opens or creates its layer, composes it over
    /// the stage and sends every edit to it from then on. Waits for the
    /// service, so call it away from the thread that draws. Not an undo
    /// step.
    fn join_live(&mut self, join: &LiveJoin) -> Result<()> {
        let _ = join;
        Err(Error::new(
            Status::Unavailable,
            "This build has no live sessions",
        ))
    }

    /// Leaves the live session: its layer goes, with every opinion only
    /// the session held, and edits go to the files again. The scene drops
    /// its undo steps. Nothing to do when not joined.
    fn leave_live(&mut self) -> Result<()> {
        Ok(())
    }

    /// Runs what the live session queued for the stage, the other
    /// participants' edits among it, and answers how many jobs ran. Called
    /// once a frame by whoever holds the scene, and first thing by a
    /// thread the scene is handed to.
    fn pump_live(&mut self) -> u32 {
        0
    }

    /// Whether the stage is in a live session.
    fn live_joined(&self) -> bool {
        false
    }

    /// Whether the session joined carries keys and curve edits. Its client
    /// is asked at the join; one that cannot send a spline has every such
    /// edit refused before it is made, since a spline sent would end the
    /// session's layer for everyone.
    fn live_carries_curves(&self) -> bool {
        false
    }

    /// Mutes or unmutes a layer, by its index, and with it everything it
    /// sublayers. Session state: no layer is written and it is not an undo
    /// step. An edit target muting turns off moves to the root layer. The
    /// root layer stays on.
    fn set_layer_muted(&mut self, layer: u32, muted: bool) -> Result<()> {
        let _ = (layer, muted);
        Err(Error::new(
            Status::Unavailable,
            "layer muting arrives with ovrigScene over RigExec",
        ))
    }

    /// The stage's deformers, the movers that write a prim's points,
    /// grouped by that prim in path order and each group by mover name.
    /// [`Deformer::ordinal`] says in what order a rig runs them.
    fn deformers(&mut self) -> Vec<Deformer> {
        Vec::new()
    }

    /// Turns deformers on or off with an `inputs:enabled` opinion in the
    /// session layer. Nothing on disk changes, so this is not an undo step.
    /// A mover that is not a deformer fails the whole call.
    fn set_deformers_enabled(&mut self, toggles: &[(PathId, bool)]) -> Result<()> {
        let _ = toggles;
        Err(Error::new(
            Status::Unavailable,
            "deformer toggles arrive with ovrigScene over RigExec",
        ))
    }

    /// Clears every toggle the session layer holds, so each deformer goes
    /// back to what the asset says.
    fn reset_deformers(&mut self) -> Result<()> {
        Err(Error::new(
            Status::Unavailable,
            "deformer toggles arrive with ovrigScene over RigExec",
        ))
    }

    /// Every opinion a prim has, strongest layer first: each layer's
    /// metadata, then its properties. An attribute a layer only declares is
    /// no opinion. A scene that reads no layers reports none.
    fn opinions(&mut self, prim: PathId) -> Vec<Opinion> {
        let _ = prim;
        Vec::new()
    }

    /// Every opinion a prim's composition holds: its metadata by field,
    /// then its properties by name, each key's opinions together and
    /// strongest first, across the root layer stack and every arc, with
    /// why each weaker one loses. An attribute's opinions end in its
    /// schema fallback. A scene that reads no layers reports none.
    fn opinion_stacks(&mut self, prim: PathId) -> Vec<StackOpinion> {
        let _ = prim;
        Vec::new()
    }

    /// The layers a text editor can show: the root layer stack, session
    /// layer first, then the layers arcs reach.
    fn text_layers(&mut self) -> Vec<TextLayer> {
        Vec::new()
    }

    /// A layer as usda text, by [`TextLayer::identifier`], and where the
    /// spec at `locate` starts in it. The text can be megabytes: the app
    /// asks away from the thread that draws ([`answer_text`]).
    fn layer_text(&mut self, layer: &str, locate: Option<&str>) -> Result<LayerText> {
        let _ = (layer, locate);
        Err(Error::new(
            Status::Unavailable,
            "layers as text arrive with ovrigScene over RigExec",
        ))
    }

    /// The composed stage flattened into one layer, as usda text, with its
    /// asset paths anchored: for a renderer that reads the stage with a USD
    /// of its own and cannot see the edits held in memory here. It takes as
    /// long as composing the stage again.
    fn flattened_text(&mut self) -> Result<String> {
        Err(Error::new(
            Status::Unavailable,
            "a flattened stage arrives with ovrigScene over RigExec",
        ))
    }

    /// Makes a layer's content that of `text`, as one undo step named
    /// `label` that touches only the specs that differ, and returns how
    /// many those are; none is no undo step. Text that does not parse
    /// changes nothing and says where.
    fn apply_layer_text(
        &mut self,
        layer: &str,
        text: &str,
        label: &str,
    ) -> std::result::Result<u32, TextError> {
        let _ = (layer, text, label);
        Err(TextError {
            message: "layers as text arrive with ovrigScene over RigExec".into(),
            ..TextError::default()
        })
    }

    /// A prim's children in namespace order, or the stage's root prims
    /// with `None`. Inactive children and `over`s are listed too; a class
    /// is not.
    fn prim_children(&mut self, parent: Option<PathId>) -> Vec<PrimInfo> {
        let _ = parent;
        Vec::new()
    }

    /// One prim, or `None` when there is none at the path.
    fn prim_info(&mut self, prim: PathId) -> Option<PrimInfo> {
        let _ = prim;
        None
    }

    /// A prim's properties, a schema's in its order and then the rest by
    /// name, with each attribute's value at the scene's time.
    fn properties(&mut self, prim: PathId) -> Vec<PropertyInfo> {
        let _ = prim;
        Vec::new()
    }

    /// How an attribute's value is laid out at the scene's time, and the
    /// range its limits metadata gives it (`ovrig_scene_value_info`). Its
    /// numbers are [`Scene::attribute_value`]'s, element after element.
    fn value_info(&mut self, attribute: PathId) -> Option<ValueInfo> {
        let _ = attribute;
        None
    }

    /// The text of a string, token or asset attribute, or of each entry of
    /// an array of them. `None` for any other type.
    fn value_texts(&mut self, attribute: PathId) -> Option<Vec<String>> {
        let _ = attribute;
        None
    }

    /// What an attribute's text can be picked from: a token's allowed
    /// tokens, or the files beside the one an asset names. Empty when
    /// anything goes.
    fn value_choices(&mut self, attribute: PathId) -> Vec<String> {
        let _ = attribute;
        Vec::new()
    }

    /// An array of three-float elements as authored, xyz after xyz: a
    /// mesh's `points`, without a detour through doubles.
    fn value_triples(&mut self, attribute: PathId) -> Option<Vec<f32>> {
        let _ = attribute;
        None
    }

    /// A prim's local-to-world matrix at the scene's time, with the
    /// attributes in `held` reading those numbers: where a transform op
    /// being dragged would put it.
    fn prim_world(&mut self, prim: PathId, held: &[(PathId, Vec<f64>)]) -> Option<Matrix4> {
        let _ = (prim, held);
        None
    }

    /// The meshes the stage draws at the scene's time. [`Scene::mesh_points`]
    /// and [`Scene::mesh_topology`] answer for each.
    fn drawn_meshes(&mut self) -> Vec<PathId> {
        Vec::new()
    }

    /// The drawn prims a prim's own transform places: gprims, instancers and
    /// lights at and under it, without those under a prim that resets the
    /// transform stack.
    fn placed_prims(&mut self, prim: PathId) -> Vec<PathId> {
        let _ = prim;
        Vec::new()
    }

    /// The properties a prim's type and applied schemas declare, in the
    /// order its definition lists them (`ovrig_scene_schema_properties`).
    fn schema_properties(&mut self, prim: PathId) -> Vec<PathId> {
        let _ = prim;
        Vec::new()
    }

    /// What a property points at: an attribute's connections or a
    /// relationship's targets, in order.
    fn property_links(&mut self, property: PathId) -> Vec<PathId> {
        let _ = property;
        Vec::new()
    }

    /// The concrete prim types a new prim can be given, by name.
    fn prim_types(&mut self) -> Vec<String> {
        Vec::new()
    }

    /// The composition arcs a prim's specs author in the layers of the tree,
    /// strongest layer first; in a layer, references, payloads, inherits,
    /// specializes, then variant sets, each in list-op order. Arcs in the
    /// session layer or a referenced asset are left out.
    fn arcs(&mut self, prim: PathId) -> Vec<CompositionArc> {
        let _ = prim;
        Vec::new()
    }

    /// Prim paths an arc can target, to complete a typed one: the stage's
    /// own with no asset (`class_only`: class prims), or those of the asset,
    /// resolved against the edit target. [`Status::NotFound`] when the
    /// asset does not resolve, which is still legal to author.
    fn arc_targets(&mut self, asset: &str, class_only: bool) -> Result<Vec<String>> {
        let _ = (asset, class_only);
        Ok(Vec::new())
    }

    /// The stage's space switches, one per attribute selecting a space, in
    /// stage order. Their match rows are published values
    /// (`<control>.spaces:matchValues`).
    fn space_switches(&mut self) -> Vec<SpaceSwitch> {
        Vec::new()
    }

    /// The stage's touch regions (`RigExecTouchRegion`), scope by scope in
    /// stage order. Every touch answer is about the meshes as the newest
    /// pose draws them.
    fn touch_regions(&mut self) -> Vec<TouchRegion> {
        Vec::new()
    }

    /// The world box, low corner then high, around everything drawn at the
    /// scene time, rig-moved points included. `None` when nothing is drawn,
    /// or the scene cannot tell. A camera frames this: the posed transforms
    /// are only controls and joints, which can all sit inside the mesh.
    fn bounds(&mut self) -> Option<(math::Vec3, math::Vec3)> {
        None
    }

    /// The meshes the touch regions sit on, with their posed world bounds.
    fn touch_meshes(&mut self) -> Vec<TouchMesh> {
        Vec::new()
    }

    /// The wire guides of the controls visible at the scene time, each line
    /// in its control's local frame, in stage order.
    fn guide_lines(&mut self) -> Vec<GuideLine> {
        Vec::new()
    }

    /// The touch mesh face a world ray meets first, either side of the
    /// surface; `None` when it meets no touch mesh, or a drawn mesh without
    /// touch regions (a prop in front of the skin) first.
    fn touch_cast(&mut self, origin: math::Vec3, direction: math::Vec3) -> Option<TouchHit> {
        let _ = (origin, direction);
        None
    }

    /// The drawn mesh a world ray meets first, touch scope or none, as the
    /// newest pose moved its points; `None` when it meets no mesh. The face
    /// and the vertex are in the mesh's own indexing. Asked when a menu
    /// opens or a brush lands, not every frame.
    fn mesh_cast(&mut self, origin: math::Vec3, direction: math::Vec3) -> Option<MeshHit> {
        let _ = (origin, direction);
        None
    }

    /// The point mover types [`Command::AddOperator`] can give a mesh with
    /// nothing but their schema defaults, family by family.
    fn operator_types(&mut self) -> Vec<OperatorType> {
        Vec::new()
    }

    /// The weight composite a mover binds (`rigExec:weightObject`), the
    /// root first and each combine's inputs after it in their order. Empty
    /// when none is bound.
    fn weight_tree(&mut self, mover: PathId) -> Vec<WeightNode> {
        let _ = mover;
        Vec::new()
    }

    /// One weight per point of the mover's mesh at the scene time. With no
    /// node, the whole composite as the rig's evaluation resolved it, all
    /// ones when none is bound. With a node, that node alone, which only
    /// one with [`WeightNode::own_field`] answers. `None` otherwise.
    fn weight_field(&mut self, mover: PathId, node: Option<PathId>) -> Option<Vec<f32>> {
        let _ = (mover, node);
        None
    }

    /// Takes a target in hand for the brushes (`ovrig_scene_sculpt_open`):
    /// what it returns has yet to be prepared ([`InHand`]) and after that
    /// needs no scene. The error says why it cannot be: no such prim, a
    /// weight that is computed. What only shows when it is prepared, such as
    /// a shape that is off in the pose shown, [`InHand::refused`] says.
    fn sculpt_open(&mut self, target: &SculptTarget) -> Result<Box<dyn Sculpt>> {
        let _ = target;
        Err(Error::new(
            Status::Unavailable,
            "this scene has no mesh to give",
        ))
    }

    /// Has a mesh in hand take what the stage and the pose now say
    /// (`ovrig_scene_sculpt_sync`): after an undo, another time, an edit by
    /// other means. Refused with `Status::Pending` during a stroke, and
    /// for a target that is gone or has other faces, or a shape that is in
    /// another pose: that is to be opened anew.
    fn sculpt_sync(&mut self, sculpt: &mut dyn Sculpt) -> Result<SculptNews> {
        let _ = sculpt;
        Err(Error::new(
            Status::Unavailable,
            "this scene has no mesh to give",
        ))
    }

    /// How the last [`Command::Sculpt`] landed.
    fn sculpt_result(&mut self) -> Option<SculptResult> {
        None
    }

    /// What to hold ([`Scene::set_overrides`]) for the pose shown to be the
    /// one turning `shapes` off will make, before the rig is compiled for it.
    /// They are for this pose: ask again at another, for all of them at once
    /// and with none of them held, and let go of them with the edit
    /// (`Commit::release`). [`Status::Pending`] while a rig is compiled. That
    /// evaluates the rig, so ask for it when the hand acts and not each frame.
    fn shapes_off(&mut self, shapes: &[PathId]) -> Result<Vec<(PathId, Vec<f64>)>> {
        let _ = shapes;
        Err(Error::new(Status::Unavailable, "no shapes to turn off"))
    }

    /// The blend shape movers of a mesh, the one that runs first at the front
    /// (`ovrig_scene_shape_movers`).
    fn shape_movers(&mut self, mesh: PathId) -> Vec<PathId> {
        let _ = mesh;
        Vec::new()
    }

    /// The first of them, which new shapes go in.
    fn shape_mover(&mut self, mesh: PathId) -> Option<PathId> {
        self.shape_movers(mesh).first().copied()
    }

    /// What there is to do for a mesh's shapes to be sculpted at once, seconds
    /// of it the first time, on a thread of its own
    /// (`ovrig_scene_shapes_ahead`). Edits wait for as long. `None` for
    /// nothing, which is cheap to be told.
    fn shapes_ahead(&mut self, mesh: PathId) -> Option<Box<dyn FnOnce() + Send>> {
        let _ = mesh;
        None
    }

    /// Copies the compiled rig of a mesh's shapes for so many milliseconds
    /// (`ovrig_scene_shapes_copy`), of the mesh or what moves it by them. For
    /// each frame the scene is there for: a shape taken in hand waits for it
    /// and has its rig copied first, with nothing given too.
    fn shapes_copy(&mut self, of: Option<PathId>, milliseconds: f64) -> ShapesCopy {
        let _ = (of, milliseconds);
        ShapesCopy::None
    }

    /// What there is to do for a mesh to be opened for a brush at once,
    /// milliseconds of it, on a thread of its own
    /// (`ovrig_scene_sculpt_ahead`). `None` for nothing.
    fn sculpt_ahead(&mut self, mesh: PathId) -> Option<Box<dyn FnOnce() + Send>> {
        let _ = mesh;
        None
    }

    /// Whether a mesh's shapes can be asked for without a wait: not while
    /// what [`Scene::sculpt_ahead`] gave lists them, some milliseconds
    /// (`ovrig_scene_shapes_ready`). Ask again a frame later.
    fn shapes_ready(&mut self) -> bool {
        true
    }

    /// Lets go of what [`Scene::shapes_ahead`] keeps, and gives the freeing of it, for a thread
    /// of its own (`ovrig_scene_shapes_done`). `None` while a mesh in hand
    /// needs it and when there is nothing.
    fn shapes_done(&mut self) -> Option<Box<dyn FnOnce() + Send>> {
        None
    }

    /// A blend shape mover's shapes, in its order (`ovrig_scene_shapes`),
    /// with their weights in the pose shown. Cheap to ask for each pose.
    fn shapes(&mut self, mover: PathId) -> Vec<Shape> {
        let _ = mover;
        Vec::new()
    }

    /// What the last [`Command::Shape`] did, or why it did not
    /// (`ovrig_scene_shape_result`).
    fn shape_result(&mut self) -> Option<ShapeResult> {
        None
    }

    /// The offsets a blend shape's sample has (`ovrig_scene_shape_deltas`),
    /// to keep and paste.
    fn shape_deltas(&mut self, sample: PathId) -> Option<ShapeDeltas> {
        let _ = sample;
        None
    }

    /// The weight a pose has at [`POSE_STEPS`] even steps of
    /// [`Scene::pose_goal`]'s way (`ovrig_scene_pose_weights`). Found by
    /// [`Switch::FindPose`] too.
    fn pose_weights(&mut self, pose: PathId) -> Result<Vec<f32>> {
        let _ = pose;
        Err(Error::new(Status::Unavailable, "this scene has no poses"))
    }

    /// Whether [`Scene::pose_goal`] and [`Scene::pose_weights`] would answer
    /// at once and as before (`ovrig_scene_pose_known`): an edit of shapes
    /// does not change the way to a pose.
    fn pose_known(&mut self, pose: PathId) -> bool {
        let _ = pose;
        false
    }

    /// The controls `amount` of the way, 0 to 1, from their neutral values
    /// to a `RigExecPose`, for [`Scene::set_overrides`] to show
    /// (`ovrig_scene_pose_goal`). The first question about a pose evaluates
    /// the rig a few times, to find where the pose is really reached, so
    /// have [`Switch::FindPose`] ask it away from the thread that draws. The
    /// next ones do not, until the stage, the time or an override of
    /// anything but the pose's controls changes.
    fn pose_goal(&mut self, pose: PathId, amount: f64) -> Result<PoseGoal> {
        let _ = (pose, amount);
        Err(Error::new(Status::Unavailable, "this scene has no poses"))
    }

    /// The shapes that are on for a mesh in the pose shown, heaviest first:
    /// with points, those that move one of them (`ovrig_scene_firing`).
    fn firing(&mut self, mesh: PathId, points: &[u32]) -> Vec<FiringShape> {
        let _ = (mesh, points);
        Vec::new()
    }

    /// What a brush of `radius` reaches on a posed mesh from `center`, a
    /// world point on its face `face` (a [`MeshHit`]'s): each point within
    /// the radius and its distance along the surface as the newest pose
    /// moved it, and the line at the radius. Nothing is reached across a
    /// gap, in a part the mesh does not join to the face, or on the far
    /// side of a thin part. A brush asks this as it lands; it reads and
    /// writes nothing.
    fn points_along(
        &mut self,
        mesh: PathId,
        face: u32,
        center: math::Vec3,
        radius: f64,
    ) -> SurfaceReach {
        let _ = (mesh, face, center, radius);
        SurfaceReach::default()
    }

    /// What lies within `radius` of the nearest of a posed mesh's points
    /// `sources`: each point and its distance, the sources themselves at
    /// none. Along the surface the distance is the shortest way over the
    /// mesh, as [`Scene::points_along`] measures it; otherwise a straight
    /// line, whatever is between. Asked when a selection changes, not
    /// every frame.
    fn points_from(
        &mut self,
        mesh: PathId,
        sources: &[u32],
        radius: f64,
        along_surface: bool,
    ) -> Vec<(u32, f32)> {
        let _ = (mesh, sources, radius, along_surface);
        Vec::new()
    }

    /// A drawn mesh's points in world space, as the newest pose moved
    /// them. Empty for a prim that is no posed mesh.
    fn mesh_points(&mut self, mesh: PathId) -> Vec<[f32; 3]> {
        let _ = mesh;
        Vec::new()
    }

    /// A mesh's faces. `None` for a prim that is no mesh.
    fn mesh_topology(&mut self, mesh: PathId) -> Option<MeshTopology> {
        let _ = mesh;
        None
    }

    /// The materials bound to a mesh and its `materialBind` subsets at the
    /// scene's time, and which of them each face has.
    fn mesh_materials(&mut self, mesh: PathId) -> MeshMaterials {
        let _ = mesh;
        MeshMaterials::default()
    }

    /// A mesh's texture coordinates by a primvar's name, one for each corner
    /// of each face in turn, and whether they may be others at another time.
    /// Empty when it has none that fit.
    fn mesh_st(&mut self, mesh: PathId, name: &str) -> (Vec<[f32; 2]>, bool) {
        let _ = (mesh, name);
        Default::default()
    }

    /// The reading of a material's picture, no side of it longer than `most`,
    /// to be done on a thread nothing waits for: it needs no scene and takes
    /// as long as the file does.
    fn picture(&self, file: &PictureFile, most: usize) -> Option<PictureJob> {
        let _ = (file, most);
        None
    }

    /// A selection of a mesh's faces, points or edges one ring larger,
    /// or with `shrink` one smaller, in rising order. `indices` are faces
    /// or points, or for edges pairs of points, the lower first. A
    /// point's ring is the points an edge from it; a face's, the faces
    /// that share a point with it; an edge's, the edges that share a
    /// point with it. Shrinking takes out what has something unselected
    /// in its ring. The selection as it was for a prim that is no mesh.
    fn mesh_ring(
        &mut self,
        mesh: PathId,
        element: SubsetElement,
        indices: &[i32],
        shrink: bool,
    ) -> Vec<i32> {
        let _ = (mesh, element, shrink);
        indices.to_vec()
    }

    /// The image of each of a mesh's faces, points or edges in its plane
    /// of symmetry across `axis` (0 x, 1 y, 2 z of the mesh's own space),
    /// in the order of `indices`, and how many have none: those are -1,
    /// twice for an edge. Points are paired by where the mesh rests, each
    /// with the one nearest its reflection within a thousandth of the
    /// mesh's extent; the plane goes through the origin of the mesh's
    /// space, or the middle of its extent when that pairs more.
    fn mesh_mirror(
        &mut self,
        mesh: PathId,
        element: SubsetElement,
        axis: u32,
        indices: &[i32],
    ) -> (Vec<i32>, usize) {
        let _ = (mesh, element, axis);
        (vec![-1; indices.len()], indices.len())
    }

    /// A layer holding a copy of a mesh with a colour a point, or a face
    /// with `per_face`, for a renderer to draw a weight field or subsets
    /// with (`Renderer::set_heat`); its point count; and how many colours
    /// it takes. `None` from a scene that cannot write one.
    fn heat_layer(&mut self, mesh: PathId, per_face: bool) -> Option<(String, u32, u32)> {
        let _ = (mesh, per_face);
        None
    }

    /// The `UsdGeomSubset`s of a mesh, in their order.
    fn subsets(&mut self, mesh: PathId) -> Vec<Subset> {
        let _ = mesh;
        Vec::new()
    }

    /// A subset's indices: faces, points, or two points an edge.
    fn subset_indices(&mut self, subset: PathId) -> Vec<i32> {
        let _ = subset;
        Vec::new()
    }

    /// A skin mover's influences, in the order its joint indices name
    /// them.
    fn skin_influences(&mut self, mover: PathId) -> Vec<PathId> {
        let _ = mover;
        Vec::new()
    }

    /// One weight per point of a skin mover's mesh: what one influence has
    /// on it.
    fn skin_weights(&mut self, mover: PathId, influence: u32) -> Option<Vec<f32>> {
        let _ = (mover, influence);
        None
    }

    /// The weights some influences have on a skin mover's mesh
    /// (`ovrig_scene_skin_clip`), to keep and paste.
    fn skin_clip(&mut self, mover: PathId, influences: &[u32]) -> Option<SkinClip> {
        let _ = (mover, influences);
        None
    }

    /// What the last [`Command::Skin`] did, or why it did not
    /// (`ovrig_scene_skin_result`).
    fn skin_result(&mut self) -> Option<SkinResult> {
        None
    }

    /// What all of a skin mover's influences have on each point together.
    /// A point whose total is under one keeps that much of where it rests.
    fn skin_totals(&mut self, mover: PathId) -> Option<Vec<f32>> {
        let _ = mover;
        None
    }

    /// How a skin mover's joint weights are laid out, and whether
    /// [`Command::SkinWeights`] can edit them. `None` for a prim that is
    /// not there.
    fn skin_layout(&mut self, mover: PathId) -> Option<SkinLayout> {
        let _ = mover;
        None
    }

    /// A region's faces in world space, each its vertices in winding
    /// order. Empty for a prim that is not a region.
    fn touch_polygons(&mut self, region: PathId) -> Vec<Vec<math::Vec3>> {
        let _ = region;
        Vec::new()
    }

    /// For each world point, whether a touch mesh lies between the eye and
    /// it. A point on the surface counts as seen.
    fn touch_occluded(&mut self, eye: math::Vec3, points: &[math::Vec3]) -> Vec<bool> {
        points
            .iter()
            .map(|p| {
                let to = math::sub(*p, eye);
                let away = math::length(to);
                self.touch_cast(eye, to)
                    .is_some_and(|hit| hit.distance < away * (1.0 - 1e-3))
            })
            .collect()
    }

    /// A region's faces in world space, for a marquee to test which the
    /// camera sees. Empty for a prim that is not a region.
    fn touch_faces(&mut self, region: PathId) -> Vec<TouchFace> {
        let _ = region;
        Vec::new()
    }

    /// A region's border in world space: the edges only one of its faces
    /// uses. Empty for a prim that is not a region.
    fn touch_outline(&mut self, region: PathId) -> Vec<(math::Vec3, math::Vec3)> {
        let _ = region;
        Vec::new()
    }

    /// Every animation layer on the stage, stack by stack, each stack top
    /// layer first (`ovrig_scene_anim_layers`).
    fn anim_layers(&mut self) -> Vec<AnimLayer> {
        Vec::new()
    }

    /// The name a prim shows: its displayName, else its name
    /// (`ovrig_scene_display_name`).
    fn display_name(&self, prim: PathId) -> String {
        let path = self.path_text(prim).unwrap_or_default();
        path.rsplit('/').next().unwrap_or_default().to_string()
    }

    /// A layer's `RigExecFloatMathMover` children, one per avar it
    /// animates, in child order (`ovrig_scene_anim_layer_movers`).
    fn anim_layer_movers(&mut self, layer: PathId) -> Vec<PathId> {
        let _ = layer;
        Vec::new()
    }

    /// Every pose interpolator on the stage, by prim name
    /// (`ovrig_scene_pose_interpolators`). Toggle one by writing its
    /// `inputs:enabled`.
    fn pose_interpolators(&mut self) -> Vec<PoseInterpolator> {
        Vec::new()
    }

    /// An interpolator's poses, the neutral first and the rest by name
    /// (`ovrig_scene_interpolator_poses`). A pose's live weight is
    /// [`Scene::published_values`] of its `weight`.
    fn interpolator_poses(&mut self, interpolator: PathId) -> Vec<Pose> {
        let _ = interpolator;
        Vec::new()
    }

    /// Where an interpolator's poses sit, in [`Scene::interpolator_poses`]'
    /// order, for drawing their readers (`ovrig_scene_pose_readers`).
    fn pose_readers(&mut self, interpolator: PathId) -> Vec<PoseReader> {
        let _ = interpolator;
        Vec::new()
    }

    /// A rig's execution stack as its last compile left it: the compiled
    /// movers and constraints in order, then the solvers by path with the
    /// joints they write, then what the compile set aside with its reason
    /// (`ovrig_scene_exec_stack`).
    fn exec_stack(&mut self, rig: PathId) -> Vec<ExecOp> {
        let _ = rig;
        Vec::new()
    }

    /// Times a rig (`ovrig_scene_profile`): `samples` evaluations of the
    /// shown frame with nothing changed, then `samples` frames spread across
    /// the time range. Nothing is authored; the shown frame is evaluated
    /// again on the next pose. The report is also kept for
    /// [`Scene::last_profile`]. `samples` 0 means 30.
    fn profile(&mut self, rig: PathId, samples: u32) -> Result<ProfileReport> {
        let _ = (rig, samples);
        Err(Error::new(Status::Unimplemented, "profile"))
    }

    /// The last measurement of a rig in this scene, if there was one.
    fn last_profile(&self, rig: PathId) -> Option<&ProfileReport> {
        let _ = rig;
        None
    }

    /// Writes a rig's last measurement as a Chrome trace, which Perfetto
    /// opens.
    fn write_profile_trace(&mut self, rig: PathId, path: &str) -> Result<()> {
        let _ = (rig, path);
        Err(Error::new(Status::Unimplemented, "write_profile_trace"))
    }
}

/// What became of one commit.
#[derive(Clone, Debug)]
pub struct Landed {
    /// What it was to do.
    pub step: Step,
    /// Its transaction's label.
    pub label: String,
    /// Whether the stage took it.
    pub result: Result<()>,
    /// The strokes of a run it would not take, with the others taken.
    pub left: Vec<LeftOut>,
    /// The run, where none of it was.
    pub back: Option<Transaction>,
}

/// What the steps come to that there are for an undo to take back, where some
/// were refused: an undo of one that never was takes nothing back, and not
/// the step before in its place.
#[derive(Debug, Default)]
pub struct Stack {
    done: Vec<bool>,
    undone: Vec<bool>,
}

impl Stack {
    /// `gone` steps were there last and are not any more.
    pub fn new(gone: usize) -> Stack {
        Stack {
            done: vec![false; gone],
            undone: Vec::new(),
        }
    }

    /// Whether a step has anything to do.
    pub fn there(&self, step: &Step) -> bool {
        let last = match step {
            Step::Undo => self.done.last(),
            Step::Redo => self.undone.last(),
            _ => None,
        };
        last.copied().unwrap_or(true)
    }

    /// A step was done, or refused. Of a run these strokes were left out.
    pub fn step(&mut self, step: &Step, taken: bool, left: &[LeftOut]) {
        match step {
            Step::Edit => {
                self.undone.clear();
                self.done.push(taken);
            }
            Step::Run { labels, undone, .. } => {
                let done = labels.len() - undone;
                let there = |n: usize| taken && left.iter().all(|one| one.n != n);
                self.done.extend((0..done).map(there));
                // The next to put back is the last.
                self.undone = (done..labels.len()).rev().map(there).collect();
            }
            Step::Undo => {
                let there = self.done.pop().unwrap_or(true);
                self.undone.push(there);
            }
            Step::Redo => {
                let there = self.undone.pop().unwrap_or(true);
                self.done.push(there);
            }
            Step::Switch(_) => {}
        }
    }
}

/// The last steps the scene took, taken back because the rigs did not
/// evaluate with them. They are in neither its undo nor its redo steps.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TakenBack {
    /// How many steps, the last ones first.
    pub steps: u32,
    /// Why.
    pub why: String,
}

/// Applies a run without the strokes that the stage will not take for
/// themselves, which go to `left`. An error is of all of it, which
/// `transaction` then has, and `left` nothing.
fn land_run(
    scene: &mut dyn Scene,
    transaction: &mut Transaction,
    labels: &[String],
    undone: usize,
    left: &mut Vec<LeftOut>,
) -> Result<()> {
    // Each that is still with them, by its place in the run.
    let mut with: Vec<usize> = (0..labels.len()).collect();
    let done = labels.len() - undone;
    while !with.is_empty() {
        let names: Vec<String> = with.iter().map(|n| labels[*n].clone()).collect();
        let back = with.iter().filter(|n| **n >= done).count();
        let error = match scene.apply_run(transaction, &names, back) {
            Ok(()) => break,
            Err((Some(at), error)) if at < with.len() => {
                let n = with.remove(at);
                if let Command::Sculpt(stroke) = transaction.commands.remove(at) {
                    let why = error.message;
                    left.push(LeftOut { n, stroke, why });
                }
                continue;
            }
            Err((_, error)) => error,
        };
        left.sort_by_key(|one| one.n);
        for one in left.drain(..) {
            let stroke = Command::Sculpt(one.stroke);
            transaction.commands.insert(one.n, stroke);
        }
        return Err(error);
    }
    left.sort_by_key(|one| one.n);
    Ok(())
}

/// Applies commits in order and settles the scene after them, for as long as
/// nothing wants it back (`stop`). One that fails does not stop the rest. The
/// scene may still be compiling after it ([`Scene::compiling`]).
///
/// The pose they make goes to `shown` as soon as it is there, before the
/// scene reads all else that they changed. Without it the scene keeps it for
/// who asks next.
pub fn land(
    scene: &mut dyn Scene,
    commits: Vec<Commit>,
    stop: &dyn Fn() -> bool,
    shown: Option<&dyn Fn(PosePacket)>,
) -> Vec<Landed> {
    scene.evaluate_later();
    // What the last step that says so is to hold, and what the last edit made.
    let (mut holds, mut made) = (None, Vec::new());
    let mut stack = Stack::default();
    let mut landed: Vec<Landed> = commits
        .into_iter()
        .map(|commit| {
            let released = if commit.release {
                // A backend without overrides had nothing to drop.
                match scene
                    .set_overrides(&[])
                    .and_then(|()| scene.preview_curves(&[]))
                {
                    Err(e) if e.status != Status::Unavailable => Err(e),
                    _ => Ok(()),
                }
            } else {
                Ok(())
            };
            let mut commit = commit;
            let mut left = Vec::new();
            let there = stack.there(&commit.step);
            let result = released.and_then(|()| match &commit.step {
                _ if !there => Err(Error::new(Status::NotFound, "the step was refused")),
                Step::Edit => scene.apply(&commit.transaction),
                Step::Run { labels, undone, .. } => {
                    land_run(scene, &mut commit.transaction, labels, *undone, &mut left)
                }
                Step::Undo => scene.undo(),
                Step::Redo => scene.redo(),
                Step::Switch(switch) => match switch {
                    Switch::Deformers(to) => scene.set_deformers_enabled(to),
                    Switch::ResetDeformers => scene.reset_deformers(),
                    Switch::Mute(layer, muted) => scene.set_layer_muted(*layer, *muted),
                    Switch::Controls(scope, shown) => scene.set_controls_visible(*scope, *shown),
                    Switch::FindPose(pose) => {
                        // Refused again, with the reason, when it is asked for.
                        let _ = scene.pose_weights(*pose);
                        Ok(())
                    }
                },
            });
            if let (Ok(()), Some(now)) = (&result, commit.holds) {
                if commit.step == Step::Edit {
                    made = made_shapes(scene);
                }
                holds = Some(now);
            }
            stack.step(&commit.step, result.is_ok(), &left);
            let label = commit.transaction.label.clone();
            let strokes = matches!(commit.step, Step::Run { .. }) && result.is_err();
            Landed {
                left,
                back: strokes.then_some(commit.transaction),
                step: commit.step,
                label,
                result,
            }
        })
        .collect();
    if let Some(holds) = holds {
        if made.is_empty() {
            // It was made before these.
            made = made_shapes(scene);
        }
        let values = held_values(scene, &holds, &made);
        // Without it the tool holds them once it draws again.
        let _ = scene.hold_next(&values);
    }
    let show = |scene: &mut dyn Scene| {
        if let Some(shown) = shown {
            scene.take_pose().into_iter().for_each(shown);
        }
    };
    if shown.is_some() {
        scene.compile();
        if !scene.compiling() {
            show(scene);
        }
    }
    scene.settle(stop);
    // Most edits of shapes a rig takes up without a compile, and is done
    // with by the time the lists are read.
    let soon = scene.compile_done();
    if soon || !scene.compiling() {
        if let Some(back) = scene.compiled() {
            refuse(&mut landed, &back);
        }
    }
    if soon {
        show(scene);
        scene.settle(stop);
    }
    landed
}

/// The shapes the last edit of shapes made.
pub fn made_shapes(scene: &mut dyn Scene) -> Vec<PathId> {
    let result = scene.shape_result().unwrap_or_default();
    match result.items.len() {
        0 | 1 => result.prim.into_iter().collect(),
        _ => result.items.iter().filter_map(|item| item.prim).collect(),
    }
}

/// The attributes to hold, and what at.
fn held_values(
    scene: &mut dyn Scene,
    holds: &[(Held, f64)],
    made: &[PathId],
) -> Vec<(PathId, f64)> {
    let mut weight = |shape: &PathId| {
        let path = scene.path_text(*shape).ok()?;
        scene.path_id(&format!("{path}.inputs:weight")).ok()
    };
    let mut values = Vec::new();
    for (held, value) in holds {
        match held {
            Held::Value(attribute) => values.push((*attribute, *value)),
            Held::Shape(shape) => values.extend(weight(shape).map(|id| (id, *value))),
            Held::Made => values.extend(made.iter().filter_map(&mut weight).map(|id| (id, *value))),
        }
    }
    values
}

/// Has the last edits that landed be the ones that were taken back.
fn refuse(landed: &mut [Landed], back: &TakenBack) {
    let made =
        |one: &&mut Landed| one.result.is_ok() && matches!(one.step, Step::Edit | Step::Redo);
    for one in (landed.iter_mut().rev())
        .filter(made)
        .take(back.steps as usize)
    {
        one.result = Err(Error::new(Status::InvalidArgument, back.why.clone()));
    }
}

/// Carries out what the text editor asked and settles the scene after an
/// edit. The app calls this away from the thread that draws.
pub fn answer_text(scene: &mut dyn Scene, request: &TextRequest) -> TextReply {
    match request {
        TextRequest::Read { layer, locate } => TextReply::Read(
            scene
                .layer_text(layer, locate.as_deref())
                .map_err(|e| e.message),
        ),
        TextRequest::Apply { layer, text, label } => {
            let applied = scene.apply_layer_text(layer, text, label);
            scene.settle(&|| false);
            TextReply::Applied(applied)
        }
    }
}

/// Notes which files the stage has once a save of `layers` is over, also one
/// that got no further than some of them.
pub fn stamp_saved(scene: &mut dyn Scene, stamps: &mut Stamps, layers: &[String]) {
    for file in scene.file_layers() {
        if !file.dirty && layers.contains(&file.path) {
            stamps.written(&file.path);
        }
    }
}

/// Notes which file the root layer has gone to.
pub fn stamp_adopted(scene: &mut dyn Scene, stamps: &mut Stamps) {
    if let Some(root) = scene.file_layers().iter().find(|l| l.root) {
        stamps.written(&root.path);
    }
}

/// Puts a text request's answer on the session, and records the undo step
/// of an edit that changed something.
pub fn text_answered(session: &mut Session, request: &TextRequest, reply: TextReply) {
    if let (TextRequest::Apply { label, .. }, TextReply::Applied(Ok(changed))) = (request, &reply) {
        if *changed > 0 {
            session.history.record(label.clone());
        }
    }
    session.text_reply = Some(reply);
}

/// Answers the session's waiting text request on the calling thread. For
/// tests and tools run without the app.
pub fn answer_text_here(scene: &mut dyn Scene, session: &mut Session) {
    if let Some(request) = session.text_request.take() {
        let reply = answer_text(scene, &request);
        text_answered(session, &request, reply);
    }
}

/// Lands the session's waiting commits on the calling thread and records
/// their undo steps; the first one refused is the error. For tests and
/// tools run without the app, which lands them on a thread of their own.
pub fn land_here(scene: &mut dyn Scene, session: &mut Session) -> Result<()> {
    let mut first = Ok(());
    let mut all = land(scene, std::mem::take(&mut session.outbox), &|| false, None);
    if scene.compiling() {
        if let Some(back) = scene.compiled() {
            refuse(&mut all, &back);
        }
        scene.settle(&|| false);
    }
    for landed in all {
        match landed.result {
            Ok(()) => {
                let step = session.left_out(landed.step, &landed.label, landed.left);
                session.stepped(step, landed.label);
            }
            Err(error) => {
                if let Some(transaction) = landed.back {
                    session.run_refused(&landed.step, transaction, &error.message);
                }
                session.turned_down(&landed.step, &landed.label, &error.message);
                first = first.and(Err(error));
            }
        }
    }
    first
}

/// A live session's layer for the stage to join ([`Scene::join_live`]).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LiveJoin {
    /// The layer's address in the session.
    pub layer_uri: String,
    /// Start the layer, which the session does not have yet.
    pub create: bool,
    /// A local layer in the live layer's place, with no service: what
    /// tests join.
    pub stand_in: bool,
    /// A stand-in for a session whose client cannot send a spline.
    pub without_curves: bool,
}

/// How many weights [`Scene::pose_weights`] answers, both ends included.
pub const POSE_STEPS: usize = 17;

/// Half the side of a demo touch box.
const TOUCH_HALF: f64 = 0.3;

/// The demo shot's layers, strongest first, with the index of the layer
/// that sublayers each.
const DEMO_LAYERS: [(&str, Option<usize>); 5] = [
    ("shot.usda", None),
    ("anim.usda", Some(0)),
    ("rig.usda", Some(0)),
    ("rig_face.usda", Some(2)),
    ("model.usda", Some(0)),
];

/// The demo layer that defines the rig.
const RIG_LAYER: usize = 2;

fn demo_layer(name: &str) -> Option<usize> {
    DEMO_LAYERS.iter().position(|(n, _)| *n == name)
}

/// The stand-in's text for a layer: an `over` per prim, by its whole path,
/// holding its attributes' defaults. It reads as usda does and is not it.
fn demo_text(defaults: &[(String, Vec<f64>)]) -> String {
    let mut text = String::from("#usda 1.0\n");
    let mut open: Option<&str> = None;
    for (path, values) in defaults {
        let Some((prim, name)) = path.rsplit_once('.') else {
            continue;
        };
        if open != Some(prim) {
            if open.is_some() {
                text.push_str("}\n");
            }
            text.push_str(&format!("\nover \"{prim}\"\n{{\n"));
            open = Some(prim);
        }
        match values.as_slice() {
            [one] => text.push_str(&format!("    double {name} = {one}\n")),
            many => text.push_str(&format!(
                "    double{} {name} = ({})\n",
                many.len(),
                many.iter()
                    .map(f64::to_string)
                    .collect::<Vec<_>>()
                    .join(", ")
            )),
        }
    }
    if open.is_some() {
        text.push_str("}\n");
    }
    text
}

/// Reads [`demo_text`] back: each attribute's path and default.
fn demo_parse(text: &str) -> std::result::Result<Vec<(String, Vec<f64>)>, TextError> {
    let mut out = Vec::new();
    let mut prim: Option<String> = None;
    let mut inside = false;
    for (index, raw) in text.lines().enumerate() {
        let line = raw.trim();
        let wrong = |message: &str| TextError {
            line: index as u32 + 1,
            column: (raw.len() - raw.trim_start().len()) as u32 + 1,
            message: message.to_string(),
        };
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some(rest) = line.strip_prefix("over ") {
            let name = rest.trim().trim_matches('"');
            if inside || name.is_empty() || !rest.trim().starts_with('"') {
                return Err(wrong("Expected a prim name"));
            }
            prim = Some(name.to_string());
        } else if line == "{" && prim.is_some() && !inside {
            inside = true;
        } else if line == "}" && inside {
            inside = false;
            prim = None;
        } else if let (true, Some(prim)) = (inside, &prim) {
            let parsed = line.split_once('=').and_then(|(left, right)| {
                let mut words = left.split_whitespace();
                let typed = words.next().is_some_and(|word| word.starts_with("double"));
                let name = words.next().filter(|_| typed && words.next().is_none())?;
                let right = right.trim().trim_start_matches('(').trim_end_matches(')');
                let values: Option<Vec<f64>> =
                    right.split(',').map(|v| v.trim().parse().ok()).collect();
                Some((format!("{prim}.{name}"), values?))
            });
            match parsed {
                Some(attribute) => out.push(attribute),
                None => return Err(wrong("Expected a type, a name and a value")),
            }
        } else {
            return Err(wrong("Expected an over"));
        }
    }
    if inside {
        return Err(TextError {
            line: text.lines().count() as u32,
            column: 1,
            message: "Expected }".into(),
        });
    }
    Ok(out)
}

/// Where a prim or an attribute starts in [`demo_text`].
fn demo_locate(text: &str, spec: &str) -> Option<(u32, u32)> {
    let (prim, name) = match spec.rsplit_once('.') {
        Some((prim, name)) => (prim, Some(name)),
        None => (spec, None),
    };
    let mut inside = false;
    for (index, raw) in text.lines().enumerate() {
        let line = raw.trim_start();
        let column = (raw.len() - line.len()) as u32 + 1;
        if line.starts_with("over ") {
            inside = line == format!("over \"{prim}\"");
            if inside && name.is_none() {
                return Some((index as u32 + 1, column));
            }
        } else if let (true, Some(name)) = (inside, name) {
            if line.split_whitespace().nth(1) == Some(name) {
                return Some((index as u32 + 1, column));
            }
        }
    }
    None
}

/// A list op's arms in the order they are listed and composed.
fn arm_order(arm: ArcArm) -> usize {
    match arm {
        ArcArm::Explicit => 0,
        ArcArm::Prepend => 1,
        ArcArm::Append => 2,
        ArcArm::Delete => 3,
    }
}

impl NullScene {
    /// Counts a pose, if values were put up since the last one.
    fn pose_now(&mut self) {
        if std::mem::take(&mut self.unposed) {
            self.posed.fetch_add(1, Ordering::Relaxed);
        }
    }
}

/// An in-memory scene: one rig with a few movers in two spaces, values held
/// in a map, undo by snapshot. Behaves like the native scene at the API.
#[derive(Debug)]
pub struct NullScene {
    paths: Vec<String>,
    ids: HashMap<String, PathId>,
    range: TimeRange,
    time: f64,
    generation: Generation,
    pending: bool,
    writes: u64,
    values: HashMap<(PathId, u64), Vec<f64>>,
    value_layers: HashMap<PathId, u32>,
    prims: Vec<(String, String)>,
    targets: HashMap<PathId, Vec<PathId>>,
    declared: Vec<(PathId, String)>,
    /// The text of declared token, string and asset attributes.
    texts: HashMap<PathId, Vec<String>>,
    /// What a declared attribute is picked from, and its limits.
    choices: HashMap<PathId, Vec<String>>,
    limits: HashMap<PathId, (f64, f64)>,
    /// Those a rig refuses a value past.
    strict: HashSet<PathId>,
    /// Meshes a test added, each with its topology; its points are its
    /// `points` attribute's.
    solids: Vec<(PathId, MeshTopology)>,
    /// The materials a test bound to them, their coordinates and what is in
    /// the files.
    materials: HashMap<PathId, MeshMaterials>,
    coordinates: HashMap<(PathId, String), Vec<[f32; 2]>>,
    pictures: HashMap<PictureFile, Picture>,
    inactive: Vec<PathId>,
    orders: HashMap<String, Vec<String>>,
    edit_target: u32,
    muted: Vec<bool>,
    /// The demo layers with unsaved edits.
    unsaved: Vec<bool>,
    /// Whether the root layer has unsaved edits that every scene given this
    /// has as well, as stages on one file do.
    pub shared: Option<Arc<AtomicBool>>,
    /// The live layer joined, by its address.
    live: Option<String>,
    /// Whether the session joined takes keys and curve edits.
    live_curves: bool,
    /// Where the demo layers are kept as files, once [`NullScene::keep_files`]
    /// says, and the root layer's file after a save as.
    files: Option<std::path::PathBuf>,
    root_file: Option<String>,
    saves: u32,
    undo: Vec<(String, Snapshot)>,
    redo: Vec<(String, Snapshot)>,
    changes: Vec<Change>,
    rig: PathId,
    movers: Vec<MoverInfo>,
    overrides: HashMap<PathId, Vec<f64>>,
    /// The curve edits being previewed ([`Scene::preview_curves`]).
    pub curve_previews: Vec<(PathId, CurveEdit)>,
    /// Whether [`Scene::warm_due`]: a test says so, and
    /// [`Scene::prepare_warm`] is what ends it.
    pub unprepared: bool,
    /// The thread that first asked for the guide lines, which is the one
    /// that builds them.
    pub guides_built_by: std::sync::Arc<std::sync::OnceLock<std::thread::ThreadId>>,
    /// The time it was at when the guide lines were first asked for, if it
    /// had been given one.
    pub opened_at: std::sync::Arc<std::sync::OnceLock<Option<f64>>>,
    timed: bool,
    /// The thread that first asked for an interpolator's poses.
    pub poses_read_by: std::sync::Arc<std::sync::OnceLock<std::thread::ThreadId>>,
    /// [`Scene::warm_cost`], as a test has it.
    pub warm_cost: f64,
    /// How often the rig was posed for values a drag put up: once when a
    /// pose is taken, and once for each read of a published value that
    /// comes after new values and before a pose, as the native scene has
    /// to evaluate for such a read.
    pub posed: Arc<std::sync::atomic::AtomicU64>,
    unposed: bool,
    /// Has edits compile until a test says it is done, and what then keeps
    /// the rig from evaluating with the last of them.
    pub compiles: Option<Arc<AtomicBool>>,
    /// Refuses every stroke while this is set, for tests.
    pub refuses: Option<Arc<AtomicBool>>,
    /// Refuses to undo and redo while this is set, for tests.
    pub locked: Option<Arc<AtomicBool>>,
    /// See [`NullScene::compiles`].
    pub breaks: Option<String>,
    /// By how much a new pose changes the weight of another one, at most.
    pub throws_off: f32,
    compiling: bool,
    /// [`Scene::evaluate_later`] was called with this many writes made.
    evaluates_later: Option<u64>,
    cache: HashMap<i64, FrameState>,
    pickers: Vec<Picker>,
    hidden: bool,
    limb: Limb,
    space_switch: SpaceSwitch,
    published: HashMap<PathId, Vec<f64>>,
    deformers: Vec<Deformer>,
    deformer_toggles: HashMap<PathId, bool>,
    arcs: Vec<(PathId, CompositionArc)>,
    touch_mesh: PathId,
    touch_regions: Vec<TouchRegion>,
    touch_skin: PathId,
    anim_layers: Vec<DemoAnimLayer>,
    anim_active: Option<PathId>,
    interpolators: Vec<DemoInterpolator>,
    exec: Vec<ExecOp>,
    profiles: HashMap<PathId, ProfileReport>,
    profile_serial: u64,
    drawn: Option<(math::Vec3, math::Vec3)>,
    /// Shared with the meshes in hand, which see the same under a ray.
    mesh_under: null_sculpt::Under,
    slow_sculpt: std::time::Duration,
    shapes_follow: bool,
    sculpted: Option<SculptResult>,
    /// What [`Scene::shapes_ahead`] gives has been done.
    shapes_ready: Arc<AtomicBool>,
    copied: u32,
    /// The shapes are being listed, as far as it says.
    listing: Arc<AtomicBool>,
    shaped: Option<ShapeResult>,
    skinned: Option<SkinResult>,
    demo_shapes: HashMap<PathId, DemoShape>,
    /// What strokes have given a blend shape's sample, by point.
    shape_moves: HashMap<PathId, HashMap<u32, [f32; 3]>>,
    /// Points of the demo meshes that have no mirror image.
    unmirrored: Vec<u32>,
    weights: Vec<DemoWeight>,
    skins: HashMap<PathId, DemoSkin>,
    subsets: Vec<DemoSubset>,
    family_types: Vec<(PathId, String, String)>,
}

impl DemoSkin {
    /// A slot for each influence a point, which any row fits in.
    fn whole(&self, many: usize) -> Vec<f32> {
        let mut whole = vec![0.0; DEMO_POINTS * many];
        for (slot, (i, w)) in self.indices.iter().zip(&self.weights).enumerate() {
            whole[slot / self.size * many + *i as usize] += w;
        }
        whole
    }

    /// That in as few slots as hold every row, and no fewer than there were.
    fn packed(&self, whole: &[f32], many: usize) -> DemoSkin {
        let fullest = (whole.chunks(many))
            .map(|row| row.iter().filter(|w| **w > 0.0).count())
            .max();
        let size = self.size.max(fullest.unwrap_or(0));
        let mut packed = DemoSkin {
            size,
            indices: vec![0; DEMO_POINTS * size],
            weights: vec![0.0; DEMO_POINTS * size],
        };
        for (point, row) in whole.chunks(many).enumerate() {
            let held = row.iter().enumerate().filter(|(_, w)| **w > 0.0);
            for (k, (influence, weight)) in held.enumerate() {
                packed.indices[point * size + k] = influence as u32;
                packed.weights[point * size + k] = *weight;
            }
        }
        packed
    }
}

/// Whether an edit is of a point: of all where it names none.
fn among(points: &[u32], point: u32) -> bool {
    points.is_empty() || points.contains(&point)
}

fn gone() -> Error {
    Error::new(Status::NotFound, "no such shape")
}

/// How an edit of one shape or sample went.
fn one(of: PathId, prim: PathId, touched: u32) -> ShapeItem {
    ShapeItem {
        of,
        prim: Some(prim),
        touched,
        ..ShapeItem::default()
    }
}

/// Finds each shape the one for the other side, by its name.
pub(crate) fn pair_up(shapes: &mut [Shape]) {
    let named: HashMap<String, PathId> = (shapes.iter())
        .map(|shape| (shape.name.clone(), shape.prim))
        .collect();
    for shape in shapes {
        shape.partner = other_side(&shape.name).and_then(|name| named.get(&name).copied());
    }
}

/// What influences are to have at a point of the table as it is.
type GiveRow<'a> = &'a dyn Fn(&[f32], usize) -> Vec<(usize, f32)>;

/// Gives a row's influences the weights in `to`. The ones in `kept` stay, and
/// the others take up the difference; where there are none, what is given is
/// all there is. Returns whether that could be done.
fn settle(row: &mut [f32], to: &[(usize, f32)], kept: &dyn Fn(usize) -> bool) -> bool {
    let given = |i: usize| to.iter().any(|(j, _)| *j == i);
    let part = |row: &[f32], of: &dyn Fn(usize) -> bool| -> f32 {
        (0..row.len()).filter(|i| of(*i)).map(|i| row[i]).sum()
    };
    let left = (1.0 - part(row, kept)).max(0.0);
    let others = part(row, &|i| !kept(i) && !given(i));
    let sum: f32 = to.iter().map(|(_, w)| w).sum();
    if others <= 1e-6 && sum <= 1e-6 {
        return false;
    }
    let share = if others <= 1e-6 || sum > left {
        left / sum.max(1e-6)
    } else {
        1.0
    };
    for (i, w) in row.iter_mut().enumerate() {
        if !kept(i) && !given(i) && others > 1e-6 {
            *w *= (left - sum * share) / others;
        }
    }
    for (i, w) in to {
        row[*i] = w * share;
    }
    true
}

/// What a demo blend shape is, where an edit has made it other than one that
/// has a sample at 1 and is driven by the demo pose that names it.
#[derive(Clone, Debug, Default)]
struct DemoShape {
    samples: Vec<(PathId, f32)>,
    driver: Option<PathId>,
    combined: Vec<PathId>,
    minimum: bool,
    off: bool,
}

/// How many points every demo mesh has, in a row along x a unit apart.
pub const DEMO_POINTS: usize = 8;

/// How many faces every demo mesh has: face `f` is the triangle of points
/// `f`, `f + 1` and `f + 2`.
pub const DEMO_FACES: usize = DEMO_POINTS - 2;

/// A selection of a mesh one ring larger or smaller, by the rules of
/// [`Scene::mesh_ring`], for the demo meshes.
fn demo_ring(
    topology: &MeshTopology,
    element: SubsetElement,
    indices: &[i32],
    shrink: bool,
) -> Vec<i32> {
    use std::collections::BTreeSet;
    let mut faces: Vec<Vec<i32>> = Vec::new();
    let mut at = 0;
    for count in &topology.counts {
        let end = at + *count as usize;
        let corners = topology.indices.get(at..end).unwrap_or(&[]);
        faces.push(corners.iter().map(|c| *c as i32).collect());
        at = end;
    }
    let edges: BTreeSet<[i32; 2]> = faces
        .iter()
        .flat_map(|corners| {
            (0..corners.len()).map(move |k| {
                let (a, b) = (corners[k], corners[(k + 1) % corners.len()]);
                [a.min(b), a.max(b)]
            })
        })
        .filter(|edge| edge[0] != edge[1])
        .collect();
    // What spreads: the selected to grow, the unselected to shrink.
    let spread = |chosen: bool| chosen != shrink;
    let kept = |chosen: bool, touched: bool| {
        if shrink {
            chosen && !touched
        } else {
            chosen || touched
        }
    };
    match element {
        SubsetElement::Point => {
            let chosen: BTreeSet<i32> = indices.iter().copied().collect();
            let points: BTreeSet<i32> = edges.iter().flatten().copied().collect();
            let touched: BTreeSet<i32> = edges
                .iter()
                .flat_map(|[a, b]| [(*a, *b), (*b, *a)])
                .filter(|(from, _)| spread(chosen.contains(from)))
                .map(|(_, to)| to)
                .collect();
            points
                .into_iter()
                .filter(|p| kept(chosen.contains(p), touched.contains(p)))
                .collect()
        }
        SubsetElement::Face => {
            let chosen: BTreeSet<i32> = indices.iter().copied().collect();
            let marked: BTreeSet<i32> = faces
                .iter()
                .enumerate()
                .filter(|(f, _)| spread(chosen.contains(&(*f as i32))))
                .flat_map(|(_, corners)| corners.iter().copied())
                .collect();
            faces
                .iter()
                .enumerate()
                .filter(|(f, corners)| {
                    kept(
                        chosen.contains(&(*f as i32)),
                        corners.iter().any(|c| marked.contains(c)),
                    )
                })
                .map(|(f, _)| f as i32)
                .collect()
        }
        SubsetElement::Edge => {
            let chosen: BTreeSet<[i32; 2]> = indices
                .chunks(2)
                .filter(|pair| pair.len() == 2)
                .map(|pair| [pair[0].min(pair[1]), pair[0].max(pair[1])])
                .filter(|edge| edges.contains(edge))
                .collect();
            let marked: BTreeSet<i32> = edges
                .iter()
                .filter(|edge| spread(chosen.contains(*edge)))
                .flatten()
                .copied()
                .collect();
            edges
                .iter()
                .filter(|edge| {
                    kept(
                        chosen.contains(*edge),
                        edge.iter().any(|p| marked.contains(p)),
                    )
                })
                .flatten()
                .copied()
                .collect()
        }
        SubsetElement::Other => indices.to_vec(),
    }
}

/// A demo mesh's subset.
#[derive(Clone, Debug)]
struct DemoSubset {
    mesh: PathId,
    name: String,
    element: SubsetElement,
    family: String,
    indices: Vec<i32>,
}

/// Why a demo subset's family is not valid, as the native scene words it.
fn demo_family_problem(subset: &DemoSubset, all: &[DemoSubset], family_type: &str) -> String {
    if subset.family.is_empty() || family_type == "unrestricted" {
        return String::new();
    }
    let step = if subset.element == SubsetElement::Edge {
        2
    } else {
        1
    };
    let mut seen: Vec<&[i32]> = Vec::new();
    let mut shared = 0;
    for member in all
        .iter()
        .filter(|s| s.family == subset.family && s.element == subset.element)
    {
        for element in member.indices.chunks(step) {
            if seen.contains(&element) {
                shared += 1;
            } else {
                seen.push(element);
            }
        }
    }
    let noun = |count: usize| match (subset.element, count) {
        (SubsetElement::Face, 1) => "face",
        (SubsetElement::Face, _) => "faces",
        (SubsetElement::Point, 1) => "point",
        (SubsetElement::Point, _) => "points",
        (_, 1) => "edge",
        _ => "edges",
    };
    let verb = |count: usize| if count == 1 { "is" } else { "are" };
    let mut said = Vec::new();
    if shared > 0 {
        said.push(format!(
            "{shared} {} {} in more than one subset of {}",
            noun(shared),
            verb(shared),
            subset.family
        ));
    }
    let total = match subset.element {
        SubsetElement::Face => DEMO_FACES,
        SubsetElement::Point => DEMO_POINTS,
        _ => 2 * DEMO_FACES + 1,
    };
    if family_type == "partition" && seen.len() < total {
        let left = total - seen.len();
        said.push(format!(
            "{left} {} {} in no subset of {}",
            noun(left),
            verb(left),
            subset.family
        ));
    }
    said.join("; ")
}

/// A demo skin's joint weights, once an edit has changed them: `size`
/// slots a point, each an influence and its weight.
#[derive(Clone, Debug)]
struct DemoSkin {
    size: usize,
    indices: Vec<u32>,
    weights: Vec<f32>,
}

/// A demo weight object.
#[derive(Clone, Debug)]
struct DemoWeight {
    prim: PathId,
    kind: WeightKind,
    mode: String,
    strength: f64,
    invert: f64,
    falloff: (f64, f64),
    values: Vec<f32>,
    inputs: Vec<PathId>,
}

/// A demo animation layer: its prim, colour, blend and movers.
#[derive(Clone, Debug)]
struct DemoAnimLayer {
    layer: PathId,
    /// The name it shows, when it was renamed.
    name: Option<String>,
    color: Rgba,
    blend: AnimBlend,
    movers: Vec<PathId>,
}

/// A demo pose interpolator. Its weights come from one avar, `scale` of
/// it reaching the last pose, so posing the control moves them.
#[derive(Clone, Debug)]
struct DemoInterpolator {
    interpolator: PathId,
    driver: PathId,
    avar: (&'static str, &'static str),
    scale: f64,
    poses: Vec<Pose>,
    readers: Vec<PoseReader>,
}

#[derive(Clone, Debug)]
struct Snapshot {
    values: HashMap<(PathId, u64), Vec<f64>>,
    value_layers: HashMap<PathId, u32>,
    prims: Vec<(String, String)>,
    arcs: Vec<(PathId, CompositionArc)>,
    targets: HashMap<PathId, Vec<PathId>>,
    declared: Vec<(PathId, String)>,
    texts: HashMap<PathId, Vec<String>>,
    inactive: Vec<PathId>,
    orders: HashMap<String, Vec<String>>,
    anim_layers: Vec<DemoAnimLayer>,
    anim_active: Option<PathId>,
    deformers: Vec<Deformer>,
    weights: Vec<DemoWeight>,
    skins: HashMap<PathId, DemoSkin>,
    demo_shapes: HashMap<PathId, DemoShape>,
    shape_moves: HashMap<PathId, HashMap<u32, [f32; 3]>>,
    subsets: Vec<DemoSubset>,
    family_types: Vec<(PathId, String, String)>,
    range: (f64, f64),
}

/// A subset's indices as the scene authors them: sorted with none twice,
/// an edge's two points the lower first.
fn tidy_subset(element: SubsetElement, indices: &[i32]) -> Vec<i32> {
    if element == SubsetElement::Edge {
        let mut edges: Vec<[i32; 2]> = (0..indices.len() / 2)
            .map(|e| (indices[e * 2], indices[e * 2 + 1]))
            .map(|(a, b)| [a.min(b), a.max(b)])
            .collect();
        edges.sort_unstable();
        edges.dedup();
        return edges.into_iter().flatten().collect();
    }
    let mut sorted = indices.to_vec();
    sorted.sort_unstable();
    sorted.dedup();
    sorted
}

/// Held samples as the graph editor's keys.
fn held_keys(keys: &[(f64, f64)]) -> Vec<Key> {
    keys.iter()
        .map(|&(time, value)| Key {
            time,
            value,
            pre_value: value,
            next_interp: Interp::Held,
            ..Key::default()
        })
        .collect()
}

fn time_key(time: f64) -> u64 {
    time.to_bits()
}

impl NullScene {
    /// As a layer that takes no edits has it.
    fn unlocked(&self) -> Result<()> {
        match &self.locked {
            Some(locked) if locked.load(Ordering::Relaxed) => Err(Error::new(
                Status::Error,
                "a layer does not take /Body.points, so \"Stroke\" was left as it was",
            )),
            _ => Ok(()),
        }
    }

    /// The demo rig: `/Rig` with a root, a spine in rig space and an arm IK
    /// solver whose movers evaluate in the clavicle's space.
    pub fn new() -> NullScene {
        let mut scene = NullScene {
            paths: Vec::new(),
            ids: HashMap::new(),
            range: TimeRange::default(),
            time: TimeRange::default().start,
            generation: 0,
            pending: true,
            writes: 0,
            values: HashMap::new(),
            value_layers: HashMap::new(),
            prims: Vec::new(),
            targets: HashMap::new(),
            declared: Vec::new(),
            texts: HashMap::new(),
            choices: HashMap::new(),
            limits: HashMap::new(),
            strict: HashSet::new(),
            solids: Vec::new(),
            materials: HashMap::new(),
            coordinates: HashMap::new(),
            pictures: HashMap::new(),
            inactive: Vec::new(),
            orders: HashMap::new(),
            edit_target: 0,
            muted: vec![false; DEMO_LAYERS.len()],
            unsaved: vec![false; DEMO_LAYERS.len()],
            shared: None,
            live: None,
            live_curves: true,
            files: None,
            root_file: None,
            saves: 0,
            undo: Vec::new(),
            redo: Vec::new(),
            changes: Vec::new(),
            rig: PathId::INVALID,
            movers: Vec::new(),
            overrides: HashMap::new(),
            curve_previews: Vec::new(),
            unprepared: false,
            guides_built_by: Default::default(),
            opened_at: Default::default(),
            timed: false,
            poses_read_by: Default::default(),
            warm_cost: 0.0,
            posed: Arc::default(),
            unposed: false,
            compiles: None,
            refuses: None,
            locked: None,
            breaks: None,
            throws_off: 0.0,
            compiling: false,
            evaluates_later: None,
            cache: HashMap::new(),
            pickers: Vec::new(),
            hidden: false,
            limb: Limb::default(),
            space_switch: SpaceSwitch::default(),
            published: HashMap::new(),
            deformers: Vec::new(),
            deformer_toggles: HashMap::new(),
            arcs: Vec::new(),
            touch_mesh: PathId::INVALID,
            touch_regions: Vec::new(),
            touch_skin: PathId::INVALID,
            anim_layers: Vec::new(),
            anim_active: None,
            interpolators: Vec::new(),
            exec: Vec::new(),
            profiles: HashMap::new(),
            profile_serial: 0,
            drawn: None,
            mesh_under: Default::default(),
            slow_sculpt: Default::default(),
            shapes_follow: false,
            sculpted: None,
            shapes_ready: Arc::default(),
            copied: 0,
            listing: Arc::default(),
            shaped: None,
            skinned: None,
            demo_shapes: HashMap::new(),
            shape_moves: HashMap::new(),
            unmirrored: Vec::new(),
            weights: Vec::new(),
            skins: HashMap::new(),
            subsets: Vec::new(),
            family_types: Vec::new(),
        };
        scene.rig = scene.intern("/Rig");
        let clavicle = scene.intern("/Rig/Clavicle_L");
        let movers = [
            ("/Rig/Root_ctl", RigRole::Control, PathId::INVALID),
            ("/Rig/Spine_ctl", RigRole::Control, PathId::INVALID),
            ("/Rig/Clavicle_L", RigRole::Joint, PathId::INVALID),
            ("/Rig/Arm_L/ik", RigRole::Solver, clavicle),
            ("/Rig/Arm_L/hand_ctl", RigRole::Control, clavicle),
            ("/Rig/Arm_L/pole_ctl", RigRole::Control, clavicle),
        ];
        for (order, (path, role, space)) in movers.into_iter().enumerate() {
            let prim = scene.intern(path);
            scene.movers.push(MoverInfo {
                prim,
                rig_root: scene.rig,
                role,
                space,
                order: order as u32,
            });
        }
        scene.pickers = vec![scene.demo_picker()];
        scene.limb = scene.demo_limb();
        scene.space_switch = scene.demo_space_switch();
        scene.deformers = scene.demo_deformers();
        scene.arcs = scene.demo_arcs();
        scene.demo_touch();
        scene.demo_anim_layers();
        scene.demo_interpolators();
        scene.demo_exec();
        // The body's blend shape operator adds the elbow's corrective.
        let shapes = scene.intern("/Rig/Deform/bulge.rigExec:blendInputs");
        let elbow = scene.intern("/Rig/BlendInputs/ElbowBulge_L");
        scene.targets.insert(shapes, vec![elbow]);
        scene
    }

    /// The movers' world frames at the scene's time.
    fn posed(&self) -> PosePacket {
        let xforms = self
            .movers
            .iter()
            .map(|mover| {
                let world = math::mul(&self.avars(mover).matrix(), &self.channel_space(mover));
                (mover.prim, world)
            })
            .collect();
        PosePacket {
            generation: 0,
            time: self.time,
            xforms,
            points: Vec::new(),
            primvars: Vec::new(),
        }
    }

    /// The demo rig's execution stack: four compiled entries, the arm's IK
    /// solver writing three joints, and a curve mover the compile set aside.
    fn demo_exec(&mut self) {
        type DemoOp = (
            &'static str,
            &'static str,
            ExecKind,
            &'static [&'static str],
            &'static str,
        );
        let ops: [DemoOp; 6] = [
            (
                "/Rig/Movers/ClampBlend",
                "RigExecFloatMathMover",
                ExecKind::Mover,
                &["/Rig/Arm_L/ik.inputs:weight"],
                "",
            ),
            (
                "/Rig/Movers/WristAim",
                "RigExecAimConstraint",
                ExecKind::Constraint,
                &["/Rig/Arm_L/wrist"],
                "",
            ),
            (
                "/Rig/Movers/BodySkin",
                "RigExecSkinMover",
                ExecKind::Mover,
                &["/Model/Body.points"],
                "",
            ),
            (
                "/Rig/Movers/ElbowBulge",
                "RigExecBlendShapeMover",
                ExecKind::Mover,
                &["/Model/Body.points"],
                "",
            ),
            (
                "/Rig/Arm_L/ik",
                "RigExecTwoBoneIk",
                ExecKind::Solver,
                &["/Rig/Clavicle_L", "/Rig/Arm_L/elbow", "/Rig/Arm_L/wrist"],
                "",
            ),
            (
                "/Rig/Movers/SleeveWrap",
                "RigExecCurveMover",
                ExecKind::Skipped,
                &[],
                "rigExec:moves names no attribute",
            ),
        ];
        let mut slot = 0;
        for (path, type_name, kind, targets, reason) in ops {
            let prim = self.intern(path);
            let ordinal = matches!(kind, ExecKind::Mover | ExecKind::Constraint).then(|| {
                slot += 1;
                slot - 1
            });
            let targets = targets.iter().map(|t| self.intern(t)).collect();
            self.exec.push(ExecOp {
                prim,
                type_name: type_name.to_string(),
                kind,
                ordinal,
                targets,
                reason: reason.to_string(),
                enabled: true,
            });
        }
    }

    /// The demo correctives, `/Rig/PoseInterpolators`: ElbowSwing_L, whose
    /// neutral, half and bent poses follow the hand's `avars:tx` from 0 to
    /// 2, the bent pose driving the elbow's bulge; and SpineTwist, whose
    /// twist pose follows the spine's `avars:ry` from 0 to 45. Their
    /// switches are ordinary values.
    fn demo_interpolators(&mut self) {
        // Each set: name, driver, the avar its weights follow and the value
        // that reaches the last pose, the twist axis, the axis its poses
        // turn about, and its poses in place order with their turn in
        // degrees.
        type DemoPose = (&'static str, PoseType, Option<&'static str>, f64);
        type DemoSet = (
            &'static str,
            &'static str,
            (&'static str, &'static str),
            f64,
            math::Vec3,
            math::Vec3,
            &'static [DemoPose],
        );
        let sets: [DemoSet; 2] = [
            (
                "ElbowSwing_L",
                "/Rig/Arm_L/elbow",
                ("/Rig/Arm_L/hand_ctl", "avars:tx"),
                2.0,
                [1.0, 0.0, 0.0],
                [0.0, 0.0, 1.0],
                &[
                    ("neutral", PoseType::Swing, None, 0.0),
                    ("half", PoseType::Swing, None, -45.0),
                    (
                        "bent",
                        PoseType::Swing,
                        Some("/Rig/BlendInputs/ElbowBulge_L"),
                        -90.0,
                    ),
                ],
            ),
            (
                "SpineTwist",
                "/Rig/Spine_ctl",
                ("/Rig/Spine_ctl", "avars:ry"),
                45.0,
                [0.0, 1.0, 0.0],
                [0.0, 1.0, 0.0],
                &[
                    ("neutral", PoseType::Twist, None, 0.0),
                    (
                        "twist",
                        PoseType::Twist,
                        Some("/Rig/BlendInputs/SpineTwist"),
                        45.0,
                    ),
                ],
            ),
        ];
        for (name, driver_path, avar, scale, twist, turn, poses) in sets {
            let path = format!("/Rig/PoseInterpolators/{name}");
            let interpolator = self.intern(&path);
            let enabled = self.intern(&format!("{path}.inputs:enabled"));
            self.values.insert((enabled, time_key(f64::NAN)), vec![1.0]);
            let driver = self.intern(driver_path);
            let parent = driver_path.rsplit_once('/').map_or("", |(p, _)| p);
            let frame = self.intern(parent);
            // A vector across the twist axis.
            let across = math::normalize(math::cross(twist, [0.3, 0.5, 0.8]));
            let mut built = Vec::new();
            let mut readers = Vec::new();
            for &(pose, pose_type, target, degrees) in poses {
                let prim = format!("{path}/{pose}");
                let enabled = self.intern(&format!("{prim}.inputs:enabled"));
                self.values.insert((enabled, time_key(f64::NAN)), vec![1.0]);
                let id = self.intern(&prim);
                built.push(Pose {
                    pose: id,
                    weight: self.intern(&format!("{prim}.outputs:weight")),
                    target: target.map_or(PathId::INVALID, |t| self.intern(t)),
                    pose_type,
                    enabled: true,
                    neutral: pose == "neutral",
                });
                let rotation = math::axis_rotation(turn, degrees);
                readers.push(PoseReader {
                    pose: id,
                    frame,
                    axis: math::transform_vector(&rotation, twist),
                    side: math::transform_vector(&rotation, across),
                    local_axis: twist,
                    radius: 0.7,
                    falloff: 0.3,
                    pose_type,
                    enabled: true,
                    neutral: pose == "neutral",
                });
            }
            self.interpolators.push(DemoInterpolator {
                interpolator,
                driver,
                avar,
                scale,
                poses: built,
                readers,
            });
        }
    }

    /// Whether a demo prim's `inputs:enabled` is on.
    fn enabled(&self, prim: PathId) -> bool {
        self.path_text(prim)
            .ok()
            .and_then(|p| self.ids.get(&format!("{p}.inputs:enabled")).copied())
            .and_then(|id| self.current(id))
            .filter(|v| *v == 0.0)
            .is_none()
    }

    /// A demo pose's weight now: the avar along the poses, neutral to the
    /// last, each pose rising to 1 at its place and falling to 0 at the
    /// next; a disabled pose or interpolator weighs nothing, and the
    /// neutral takes what the disabled poses leave.
    fn demo_weight(&self, weight: PathId) -> Option<f64> {
        let demo = self
            .interpolators
            .iter()
            .find(|d| d.poses.iter().any(|p| p.weight == weight))?;
        if !self.enabled(demo.interpolator) {
            return Some(0.0);
        }
        let (prim, name) = demo.avar;
        let x = (self.channel(prim, name, 0.0) / demo.scale).clamp(0.0, 1.0);
        // Poses in place order: the neutral, then the list's order.
        let places = demo.poses.len().saturating_sub(1).max(1) as f64;
        let raw: Vec<f64> = (0..demo.poses.len())
            .map(|i| (1.0 - (x * places - i as f64).abs()).max(0.0))
            .collect();
        let index = demo.poses.iter().position(|p| p.weight == weight)?;
        let pose = &demo.poses[index];
        if pose.neutral {
            let lost: f64 = demo
                .poses
                .iter()
                .zip(&raw)
                .filter(|(p, _)| !p.neutral && !self.enabled(p.pose))
                .map(|(_, w)| w)
                .sum();
            return Some(if self.enabled(pose.pose) {
                raw[index] + lost
            } else {
                0.0
            });
        }
        Some(if self.enabled(pose.pose) {
            raw[index]
        } else {
            0.0
        })
    }

    /// The demo stack, `/Rig/AnimLayers`: Polish, a combine layer over the
    /// hand, on top of Base, a replace layer over the root and spine. Their
    /// settings are ordinary values, so edits and undo work as for avars.
    fn demo_anim_layers(&mut self) {
        let layers = [
            (
                "Polish",
                Rgba::new(0.91, 0.64, 0.24, 1.0),
                AnimBlend::Combine,
                &["Arm_L_hand_ctl__tx"][..],
            ),
            (
                "Base",
                Rgba::new(0.36, 0.55, 0.94, 1.0),
                AnimBlend::Replace,
                &["Root_ctl__tx", "Spine_ctl__ry"][..],
            ),
        ];
        for (name, color, blend, movers) in layers {
            let path = format!("/Rig/AnimLayers/{name}");
            let layer = self.intern(&path);
            for (attribute, value) in [
                ("influence", 1.0),
                ("mute", 0.0),
                ("solo", 0.0),
                ("lock", 0.0),
            ] {
                let id = self.intern(&format!("{path}.rigExec:{attribute}"));
                self.values.insert((id, time_key(f64::NAN)), vec![value]);
            }
            let movers = movers
                .iter()
                .map(|m| {
                    let mover = self.intern(&format!("{path}/{m}"));
                    let enabled = self.intern(&format!("{path}/{m}.inputs:enabled"));
                    self.values.insert((enabled, time_key(f64::NAN)), vec![1.0]);
                    mover
                })
                .collect();
            self.anim_layers.push(DemoAnimLayer {
                layer,
                name: None,
                color,
                blend,
                movers,
            });
        }
    }

    /// A demo layer's setting, read like any other value.
    fn anim_setting(&self, layer: PathId, name: &str) -> Option<f64> {
        let path = self.path_text(layer).ok()?;
        let id = *self.ids.get(&format!("{path}.rigExec:{name}"))?;
        self.current(id)
    }

    /// The demo body for Touch Pose: a box about the root, the spine and
    /// the hand, each a region that selects that control, and one about
    /// the clavicle joint that is skin off every region. The boxes follow
    /// the pose.
    fn demo_touch(&mut self) {
        self.touch_mesh = self.intern("/Geom/body");
        let regions = [
            ("Root_touch", "/Rig/Root_ctl", Rgba::new(0.9, 0.6, 0.2, 0.5)),
            (
                "Spine_touch",
                "/Rig/Spine_ctl",
                Rgba::new(0.3, 0.7, 0.4, 0.5),
            ),
            (
                "Hand_touch",
                "/Rig/Arm_L/hand_ctl",
                Rgba::new(0.4, 0.5, 0.9, 0.5),
            ),
        ];
        for (name, control, color) in regions {
            let region = self.intern(&format!("/Rig/TouchPose/{name}"));
            let control = self.intern(control);
            self.touch_regions.push(TouchRegion {
                region,
                mesh: self.touch_mesh,
                control,
                color,
                hover: Rgba::new(color.r, color.g, color.b, 1.0),
                lead: Rgba::new(0.122, 0.95, 0.423, 1.0),
                selected: Rgba::new(0.62, 0.62, 0.62, 1.0),
            });
        }
        self.touch_skin = self.intern("/Rig/Clavicle_L");
    }

    /// Every demo touch box: its centre, and its region or none for skin.
    fn touch_boxes(&self) -> Vec<(math::Vec3, PathId)> {
        let centre = |prim: PathId| {
            self.mover(prim).ok().map(|m| {
                let world = math::mul(&self.avars(m).matrix(), &self.channel_space(m));
                math::translation(&world)
            })
        };
        let mut boxes: Vec<(math::Vec3, PathId)> = self
            .touch_regions
            .iter()
            .filter_map(|r| centre(r.control).map(|c| (c, r.region)))
            .collect();
        if let Some(c) = centre(self.touch_skin) {
            boxes.push((c, PathId::INVALID));
        }
        boxes
    }

    fn touch_box_of(&self, region: PathId) -> Option<math::Vec3> {
        if region == PathId::INVALID {
            return None;
        }
        self.touch_boxes()
            .into_iter()
            .find(|(_, r)| *r == region)
            .map(|(c, _)| c)
    }

    /// The demo arcs: the body references the model asset, and the hand
    /// control inherits a control class, both in the rig layer.
    fn demo_arcs(&mut self) -> Vec<(PathId, CompositionArc)> {
        let body = self.intern("/Model/Body");
        let hand = self.intern("/Rig/Arm_L/hand_ctl");
        let arc = |kind, asset: &str, target: &str| CompositionArc {
            layer: RIG_LAYER,
            layer_name: DEMO_LAYERS[RIG_LAYER].0.into(),
            kind,
            asset: asset.into(),
            target: target.into(),
            ..CompositionArc::default()
        };
        vec![
            (body, arc(ArcKind::Reference, "./body.usda", "/Body")),
            (hand, arc(ArcKind::Inherit, "", "/Rig/_class_Ctrl")),
        ]
    }

    /// The demo deformers: skin, a delta mush and a corrective shape the
    /// asset ships off on the body, and a wire on the eyes, as the asset
    /// has them, in the order [`Scene::deformers`] lists them.
    fn demo_deformers(&mut self) -> Vec<Deformer> {
        let mut deformer =
            |mover: &str, mesh: &str, type_name: &str, enabled: bool, ordinal: i32| Deformer {
                mover: self.intern(mover),
                mesh: self.intern(mesh),
                type_name: type_name.into(),
                enabled,
                toggled: false,
                weight: PathId::INVALID,
                ordinal,
            };
        // The body's run skin, bulge, smooth: not the order of their names.
        let mut deformers = vec![
            deformer(
                "/Rig/Deform/bulge",
                "/Model/Body",
                "RigExecBlendShapeMover",
                false,
                1,
            ),
            deformer(
                "/Rig/Deform/skin",
                "/Model/Body",
                "RigExecMatrixMover",
                true,
                0,
            ),
            deformer(
                "/Rig/Deform/smooth",
                "/Model/Body",
                "RigExecDeltaMushMover",
                true,
                2,
            ),
            deformer(
                "/Rig/Deform/blink",
                "/Model/Eyes",
                "RigExecWireMover",
                true,
                3,
            ),
        ];
        deformers[1].weight = self.intern("/Rig/Weights/arm");
        deformers
    }

    /// Has a shape without a weight of its own be on by how far its pose is,
    /// for a test that needs the mesh to be other in another pose.
    pub fn set_shapes_follow(&mut self, follow: bool) {
        self.shapes_follow = follow;
    }

    /// Has the shapes said to be on their way for as long as this is set, for
    /// a test to choose a brush meanwhile.
    pub fn set_listing(&mut self, listing: Arc<AtomicBool>) {
        self.listing = listing;
    }

    /// Has a mesh take this long to be made ready for a brush, for a test
    /// to draw on it meanwhile.
    pub fn set_slow_sculpt(&mut self, slow: std::time::Duration) {
        self.slow_sculpt = slow;
    }

    /// What [`Scene::mesh_cast`] answers, for a test to change it later.
    pub fn mesh_under(&self) -> Arc<std::sync::Mutex<Option<MeshHit>>> {
        self.mesh_under.clone()
    }

    /// Says what [`Scene::mesh_cast`] answers, for a test to put a mesh
    /// under the pointer.
    pub fn set_mesh_under(&mut self, hit: Option<MeshHit>) {
        if let Ok(mut under) = self.mesh_under.lock() {
            *under = hit;
        }
    }

    /// Leaves these points of every demo mesh with no mirror image.
    pub fn set_unmirrored(&mut self, points: &[u32]) {
        self.unmirrored = points.to_vec();
    }

    /// Adds a deformer of `type_name` on `mesh`, running after every other
    /// on it, as the native scene's add does.
    fn add_operator(&mut self, path: &str, type_name: &str, mesh: PathId) -> Result<()> {
        let offered = self
            .operator_types()
            .iter()
            .any(|t| t.type_name == type_name && t.caps.offered);
        let has_points = self.deformers.iter().any(|d| d.mesh == mesh);
        if !offered || !has_points {
            return Err(Error::new(
                Status::InvalidArgument,
                format!("{type_name} cannot move {}", self.path_text(mesh)?),
            ));
        }
        let mover = self.intern(path);
        if self.deformers.iter().any(|d| d.mover == mover) {
            return Err(Error::new(
                Status::Error,
                format!("there is already a prim at {path}"),
            ));
        }
        let waits = self
            .operator_types()
            .iter()
            .any(|t| t.type_name == type_name && t.needs_wiring);
        let ordinal = if waits {
            -1
        } else {
            self.deformers.iter().map(|d| d.ordinal).max().unwrap_or(-1) + 1
        };
        self.deformers.push(Deformer {
            mover,
            mesh,
            type_name: type_name.to_string(),
            ordinal,
            ..Deformer::default()
        });
        let key = |scene: &NullScene, d: &Deformer| {
            let leaf = |id: PathId| {
                let path = scene.path_text(id).unwrap_or_default();
                path.rsplit('/').next().unwrap_or("").to_string()
            };
            (scene.path_text(d.mesh).unwrap_or_default(), leaf(d.mover))
        };
        let mut sorted = std::mem::take(&mut self.deformers);
        sorted.sort_by_key(|d| key(self, d));
        self.deformers = sorted;
        Ok(())
    }

    /// The demo hand control's spaces: world, the clavicle and the chest,
    /// selected by its own `avars:space`, unauthored and so in world. Like
    /// the limb,
    /// each space's match row holds the values the hand has now until
    /// [`NullScene::publish`] says otherwise.
    fn demo_space_switch(&mut self) -> SpaceSwitch {
        let hand = "/Rig/Arm_L/hand_ctl";
        let active = self.intern(&format!("{hand}.avars:space"));
        let channels = [AVAR_T, AVAR_R]
            .concat()
            .iter()
            .map(|n| self.intern(&format!("{hand}.{n}")))
            .collect::<Vec<_>>();
        SpaceSwitch {
            prim: self.intern("/Rig/Spaces/hand_spaces"),
            rig_root: self.rig,
            control: self.intern(hand),
            active,
            channels: channels.try_into().expect("six channels"),
            labels: vec!["world".into(), "clavicle".into(), "chest".into()],
        }
    }

    /// The demo arm as an IK/FK limb, switched by the picker's dial. A
    /// mover writes the FK hand's translate, so a switch leaves it alone.
    /// The demo rig has no solver: until [`NullScene::publish`] says
    /// otherwise, each half publishes the values it holds now.
    fn demo_limb(&mut self) -> Limb {
        let channels = |prim: &str, names: &[&str], scene: &mut NullScene| -> Vec<PathId> {
            names
                .iter()
                .map(|n| scene.intern(&format!("{prim}.{n}")))
                .collect()
        };
        let six = [AVAR_T, AVAR_R].concat();
        let fk = [
            "/Rig/Arm_L/fk_upper_ctl",
            "/Rig/Arm_L/fk_lower_ctl",
            "/Rig/Arm_L/fk_hand_ctl",
        ];
        let mut ik_channels = channels("/Rig/Arm_L/hand_ctl", &six, self);
        ik_channels.extend(channels("/Rig/Arm_L/pole_ctl", &AVAR_T, self));
        let scales = channels(
            "/Rig/Arm_L/ik",
            &["avars:stretchTop", "avars:stretchBottom"],
            self,
        );
        ik_channels.extend(&scales);
        let mut fk_channels = Vec::new();
        for (i, control) in fk.iter().enumerate() {
            let mut ids = channels(control, &six, self);
            if i == 2 {
                ids[..3].fill(PathId::INVALID);
            }
            fk_channels.extend(ids);
        }
        fk_channels.extend(&scales);
        let solve = channels("/Rig/Arm_L/ik", &["avars:pin", "avars:twist"], self);
        let joints =
            ["shoulder", "elbow", "wrist"].map(|j| self.intern(&format!("/Rig/Arm_L/{j}_jnt")));
        Limb {
            match_prim: self.intern("/Rig/Arm_L/ikfk_match"),
            rig_root: self.rig,
            switch_control: self.intern("/Rig/Arm_L/ik"),
            switch_attribute: self.intern("/Rig/Arm_L/ik.avars:ikfk"),
            ik_value: 1.0,
            joints,
            fk_controls: fk.map(|c| self.intern(c)),
            ik_control: self.intern("/Rig/Arm_L/hand_ctl"),
            effector: self.intern("/Rig/Arm_L/hand_ctl/effector"),
            pole: self.intern("/Rig/Arm_L/pole_ctl"),
            ik_channels: ik_channels.try_into().expect("eleven IK channels"),
            fk_channels: fk_channels.try_into().expect("twenty FK channels"),
            pin: solve[0],
            twist: solve[1],
        }
    }

    /// Gives the scene drawn geometry filling the box from `lo` to `hi`,
    /// which [`Scene::bounds`] then answers with.
    pub fn draw_box(&mut self, lo: math::Vec3, hi: math::Vec3) {
        self.drawn = Some((lo, hi));
    }

    /// Sets what the demo limb's match publishes for one of its outputs,
    /// standing in for the solve the demo rig does not have.
    pub fn publish(&mut self, property: PathId, values: Vec<f64>) {
        self.published.insert(property, values);
    }

    /// The demo rig's picker: a backdrop, the body controls, the arm's IK
    /// half behind its IK/FK dial (at IK), the switch, Zero Ctrls and Ctrl Vis.
    fn demo_picker(&mut self) -> Picker {
        let dial = self.intern("/Rig/Arm_L/ik.avars:ikfk");
        self.values.insert((dial, time_key(f64::NAN)), vec![1.0]);
        let mut buttons = Vec::new();
        let mut button = |name: &str,
                          kind: PickerButtonKind,
                          (x, y, w, h): (f32, f32, f32, f32),
                          controls: &[&str],
                          scene: &mut NullScene| {
            let prim = scene.intern(&format!("/Rig/Picker/Body/{name}"));
            let controls: Vec<PathId> = controls.iter().map(|c| scene.intern(c)).collect();
            buttons.push(PickerButton {
                prim,
                kind,
                live: true,
                position: Vec2::new(x, y),
                size: Vec2::new(w, h),
                stroke_width: 1.0,
                font_size: 9.0,
                fill: Rgba::new(0.28, 0.59, 0.88, 1.0),
                stroke: Rgba::new(0.12, 0.12, 0.12, 1.0),
                text_color: Rgba::new(0.95, 0.95, 0.95, 1.0),
                value_color: Rgba::new(0.84, 0.78, 0.1, 1.0),
                shape: "roundedRectangle".into(),
                roundness: 0.2,
                text_align: "center".into(),
                text: name.into(),
                controls,
                ..PickerButton::default()
            });
        };
        button(
            "backdrop",
            PickerButtonKind::Decoration,
            (0.0, 0.0, 140.0, 170.0),
            &[],
            self,
        );
        button(
            "Root",
            PickerButtonKind::Select,
            (40.0, 130.0, 60.0, 22.0),
            &["/Rig/Root_ctl"],
            self,
        );
        button(
            "Spine",
            PickerButtonKind::Select,
            (55.0, 70.0, 30.0, 50.0),
            &["/Rig/Spine_ctl"],
            self,
        );
        button(
            "Hand",
            PickerButtonKind::Select,
            (100.0, 70.0, 30.0, 22.0),
            &["/Rig/Arm_L/hand_ctl"],
            self,
        );
        button(
            "Pole",
            PickerButtonKind::Select,
            (100.0, 100.0, 30.0, 22.0),
            &["/Rig/Arm_L/pole_ctl"],
            self,
        );
        button(
            "Arm",
            PickerButtonKind::Switch,
            (10.0, 10.0, 60.0, 20.0),
            &[],
            self,
        );
        button(
            "Zero",
            PickerButtonKind::Command,
            (75.0, 10.0, 60.0, 20.0),
            &[],
            self,
        );
        button(
            "Vis",
            PickerButtonKind::Command,
            (10.0, 40.0, 40.0, 20.0),
            &[],
            self,
        );
        buttons[0].depth = -1.0;
        buttons[0].fill = Rgba::new(0.22, 0.24, 0.28, 1.0);
        buttons[0].roundness = 0.1;
        for hand_or_pole in &mut buttons[3..5] {
            hand_or_pole.mode = "ik".into();
            hand_or_pole.mode_dial = dial;
        }
        buttons[5].attribute = dial;
        buttons[5].attribute_labels = vec!["FK".into(), "IK".into()];
        buttons[5].fill = Rgba::new(0.21, 0.21, 0.21, 1.0);
        // Like the asset's own command buttons, these leave ui:text empty and
        // the picker names them from the command.
        for (button, command) in buttons[6..8].iter_mut().zip(["zero_ctrls", "ctrl_vis"]) {
            button.command = command.into();
            button.text = String::new();
            button.fill = Rgba::new(0.4, 0.4, 0.4, 1.0);
        }
        Picker {
            prim: self.intern("/Rig/Picker"),
            rig: self.rig,
            label: "Demo".into(),
            panels: vec![PickerPanel {
                prim: self.intern("/Rig/Picker/Body"),
                label: "Body".into(),
                size: Vec2::new(140.0, 170.0),
                background: Rgba::new(0.16, 0.16, 0.16, 1.0),
            }],
            buttons,
        }
    }

    /// Every prim the demo stage holds: the rig, its movers and the prims
    /// edits defined.
    fn demo_prim_paths(&self) -> Vec<String> {
        let mut paths: Vec<String> = std::iter::once(self.rig)
            .chain(self.movers.iter().map(|m| m.prim))
            .filter_map(|id| self.path_text(id).ok())
            .collect();
        paths.extend(self.prims.iter().map(|(p, _)| p.clone()));
        paths
    }

    fn intern(&mut self, path: &str) -> PathId {
        if let Some(id) = self.ids.get(path) {
            return *id;
        }
        self.paths.push(path.to_string());
        let id = PathId(self.paths.len() as u64);
        self.ids.insert(path.to_string(), id);
        id
    }

    /// Keeps the demo layers as files in `directory`, so a storage can stat,
    /// list and fetch them and a save changes them. Those not there yet are
    /// written now.
    pub fn keep_files(&mut self, directory: &std::path::Path) -> Result<()> {
        self.files = Some(directory.to_path_buf());
        self.root_file = None;
        for i in 0..DEMO_LAYERS.len() {
            let path = self.layer_file(i);
            if std::path::Path::new(&path).exists() {
                self.saves += 1; // the next text is another all the same
            } else {
                self.write_layer(&path)?;
            }
        }
        Ok(())
    }

    /// The file a demo layer saves to.
    fn layer_file(&self, index: usize) -> String {
        if index == 0 {
            if let Some(root) = &self.root_file {
                return root.clone();
            }
        }
        let name = DEMO_LAYERS[index].0;
        match &self.files {
            Some(directory) => directory.join(name).to_string_lossy().replace('\\', "/"),
            None => format!("/demo/{name}"),
        }
    }

    /// Writes a stand-in for a layer's text; each write differs, so the
    /// file's etag moves. Without [`NullScene::keep_files`] the demo's own
    /// layers have no files, and nothing is written for them.
    fn write_layer(&mut self, path: &str) -> Result<()> {
        if self.files.is_none() && path.starts_with("/demo/") {
            return Ok(());
        }
        self.saves += 1;
        let text = format!(
            "#usda 1.0\n# save {}{}\n",
            self.saves,
            "!".repeat(self.saves as usize)
        );
        std::fs::write(path, text)
            .map_err(|e| Error::new(Status::Error, format!("could not write {path}: {e}")))
    }

    /// An edit, an undo or a redo leaves the edit target unsaved. In a
    /// live session the edit is the session's and no file's.
    fn touch_layer(&mut self) {
        if self.live.is_none() {
            self.unsaved[self.edit_target as usize] = true;
            if let Some(shared) = &self.shared {
                shared.store(true, Ordering::Relaxed);
            }
        }
    }

    fn snapshot(&self) -> Snapshot {
        Snapshot {
            values: self.values.clone(),
            value_layers: self.value_layers.clone(),
            prims: self.prims.clone(),
            arcs: self.arcs.clone(),
            targets: self.targets.clone(),
            declared: self.declared.clone(),
            texts: self.texts.clone(),
            inactive: self.inactive.clone(),
            orders: self.orders.clone(),
            anim_layers: self.anim_layers.clone(),
            anim_active: self.anim_active,
            deformers: self.deformers.clone(),
            weights: self.weights.clone(),
            skins: self.skins.clone(),
            demo_shapes: self.demo_shapes.clone(),
            shape_moves: self.shape_moves.clone(),
            subsets: self.subsets.clone(),
            family_types: self.family_types.clone(),
            range: (self.range.start, self.range.end),
        }
    }

    /// An edit leaves every evaluated frame stale.
    fn invalidate(&mut self) {
        for state in self.cache.values_mut() {
            *state = FrameState::Stale;
        }
    }

    fn restore(&mut self, snapshot: Snapshot) {
        self.values = snapshot.values;
        self.value_layers = snapshot.value_layers;
        self.prims = snapshot.prims;
        self.arcs = snapshot.arcs;
        self.targets = snapshot.targets;
        self.declared = snapshot.declared;
        self.texts = snapshot.texts;
        self.inactive = snapshot.inactive;
        self.orders = snapshot.orders;
        self.anim_layers = snapshot.anim_layers;
        self.anim_active = snapshot.anim_active;
        self.deformers = snapshot.deformers;
        self.weights = snapshot.weights;
        self.skins = snapshot.skins;
        self.demo_shapes = snapshot.demo_shapes;
        self.shape_moves = snapshot.shape_moves;
        self.subsets = snapshot.subsets;
        self.family_types = snapshot.family_types;
        (self.range.start, self.range.end) = snapshot.range;
        self.time = self.range.clamp(self.time);
        self.pending = true;
        self.invalidate();
        self.changes.push(Change {
            kind: ChangeKind::Values,
            prim: PathId::INVALID,
        });
    }

    /// The value authored at a time, for tests and the null renderer.
    pub fn value(&self, attribute: PathId, time: f64) -> Option<&[f64]> {
        self.values
            .get(&(attribute, time_key(time)))
            .map(Vec::as_slice)
    }

    /// The numbers an attribute evaluates to now: a preview, else the key
    /// at or before the current time, else the default (NaN time).
    fn numbers(&self, attribute: PathId) -> Option<&Vec<f64>> {
        if let Some(values) = self.overrides.get(&attribute) {
            return Some(values);
        }
        let mut best: Option<(f64, &Vec<f64>)> = None;
        let mut default = None;
        for ((id, key), values) in &self.values {
            if *id != attribute || values.is_empty() {
                continue;
            }
            let t = f64::from_bits(*key);
            if t.is_nan() {
                default = Some(values);
            } else if t <= self.time {
                match best {
                    Some((bt, _)) if bt >= t => {}
                    _ => best = Some((t, values)),
                }
            }
        }
        best.map(|(_, v)| v).or(default)
    }

    /// The first of an attribute's [`NullScene::numbers`].
    fn current(&self, attribute: PathId) -> Option<f64> {
        self.numbers(attribute)?.first().copied()
    }

    /// Declares an attribute that holds numbers, for a test to edit: a
    /// whole array's, element after element.
    pub fn declare_numbers(&mut self, path: &str, type_name: &str, values: Vec<f64>) -> PathId {
        let id = self.intern(path);
        self.declared.push((id, type_name.to_string()));
        self.values.insert((id, time_key(f64::NAN)), values);
        id
    }

    /// Declares an attribute that holds text, and what it is picked from.
    pub fn declare_texts(
        &mut self,
        path: &str,
        type_name: &str,
        texts: &[&str],
        choices: &[&str],
    ) -> PathId {
        let id = self.intern(path);
        let owned = |list: &[&str]| list.iter().map(|t| t.to_string()).collect::<Vec<_>>();
        self.declared.push((id, type_name.to_string()));
        self.texts.insert(id, owned(texts));
        self.choices.insert(id, owned(choices));
        id
    }

    /// Has the rig refuse a value past an attribute's limits.
    pub fn be_strict(&mut self, attribute: PathId) {
        self.strict.insert(attribute);
    }

    /// Gives an attribute limits, as its metadata would.
    pub fn limit(&mut self, attribute: PathId, low: f64, high: f64) {
        self.limits.insert(attribute, (low, high));
    }

    /// Adds a mesh the stage draws, at the origin: its points are what its
    /// `points` attribute holds, so an edit of them moves it.
    pub fn add_solid(&mut self, path: &str, points: &[f32], topology: MeshTopology) -> PathId {
        let mesh = self.intern(path);
        self.prims.push((path.to_string(), "Mesh".to_string()));
        self.declare_numbers(
            &format!("{path}.points"),
            "point3f[]",
            points.iter().map(|v| f64::from(*v)).collect(),
        );
        self.solids.push((mesh, topology));
        mesh
    }

    /// Binds materials to a mesh. A colour comes from the attribute that is
    /// said to hold it, so an edit of that changes it.
    pub fn bind_materials(&mut self, mesh: PathId, materials: MeshMaterials) {
        self.materials.insert(mesh, materials);
    }

    /// Gives a mesh texture coordinates, one a corner.
    pub fn place_texture(&mut self, mesh: PathId, name: &str, st: Vec<[f32; 2]>) {
        self.coordinates.insert((mesh, name.into()), st);
    }

    /// Puts a picture where a material finds it.
    pub fn add_picture(&mut self, file: PictureFile, picture: Picture) {
        self.pictures.insert(file, picture);
    }

    fn solid(&self, mesh: PathId) -> Option<&MeshTopology> {
        self.solids.iter().find(|(m, _)| *m == mesh).map(|(_, t)| t)
    }

    /// An attribute's keys, earliest first: its timed values.
    fn demo_keys(&self, attribute: PathId) -> Vec<(f64, f64)> {
        let mut keys: Vec<(f64, f64)> = self
            .values
            .iter()
            .filter(|((id, _), _)| *id == attribute)
            .map(|((_, key), values)| (f64::from_bits(*key), values.first().copied()))
            .filter_map(|(t, v)| v.filter(|_| !t.is_nan()).map(|v| (t, v)))
            .collect();
        keys.sort_by(|a, b| a.0.total_cmp(&b.0));
        keys
    }

    /// Whether an id names an attribute: a path with a property part.
    fn is_attribute(&self, id: PathId) -> bool {
        self.path_text(id)
            .map(|path| {
                path.rsplit('/')
                    .next()
                    .is_some_and(|leaf| leaf.contains('.'))
            })
            .unwrap_or(false)
    }

    fn channel(&self, prim: &str, name: &str, fallback: f64) -> f64 {
        self.ids
            .get(&format!("{prim}.{name}"))
            .and_then(|id| self.current(*id))
            .unwrap_or(fallback)
    }

    /// The channel space a demo mover's avars live in: movers line up along
    /// x by order and rise with time, so tests can see a pose move.
    fn channel_space(&self, mover: &MoverInfo) -> Matrix4 {
        math::translate([mover.order as f64, self.time * 0.01, 0.0])
    }

    fn avars(&self, mover: &MoverInfo) -> Avars {
        let prim = &self.paths[mover.prim.0 as usize - 1];
        let mut avars = Avars {
            order: RotationOrder::Xyz,
            ..Avars::default()
        };
        for i in 0..3 {
            avars.translate[i] = self.channel(prim, AVAR_T[i], 0.0);
            avars.rotate[i] = self.channel(prim, AVAR_R[i], 0.0);
            avars.scale[i] = self.channel(prim, AVAR_S[i], 1.0);
        }
        avars
    }

    fn mover(&self, prim: PathId) -> Result<&MoverInfo> {
        self.movers
            .iter()
            .find(|m| m.prim == prim)
            .ok_or_else(|| Error::new(Status::NotFound, format!("path id {} is no mover", prim.0)))
    }

    /// The demo's opinions on a prim: the rig layer defines the rig and its
    /// movers, and each authored attribute is an opinion of the layer that
    /// was the edit target when it was authored.
    fn demo_opinions(&self, prim: PathId) -> Vec<Opinion> {
        let Ok(path) = self.path_text(prim) else {
            return Vec::new();
        };
        let tree_active: Vec<bool> = (0..DEMO_LAYERS.len()).map(|i| self.layer_on(i)).collect();
        let mut out = Vec::new();
        for (index, (name, _)) in DEMO_LAYERS.iter().enumerate() {
            if !tree_active[index] {
                continue;
            }
            let opinion = |kind, key: &str, value: String, samples| Opinion {
                layer: Some(index),
                layer_name: name.to_string(),
                kind,
                key: key.to_string(),
                value,
                samples,
                winning: true,
            };
            if index == RIG_LAYER
                && (prim == self.rig || self.movers.iter().any(|m| m.prim == prim))
            {
                out.push(opinion(OpinionKind::Metadata, "specifier", "def".into(), 0));
            }
            let mut attributes: Vec<(String, PathId)> = self
                .value_layers
                .iter()
                .filter(|(_, layer)| **layer as usize == index)
                .filter_map(|(id, _)| {
                    let text = self.paths.get(id.0 as usize - 1)?;
                    let key = text.strip_prefix(&path)?.strip_prefix('.')?;
                    Some((key.to_string(), *id))
                })
                .collect();
            attributes.sort();
            for (key, id) in attributes {
                let mut samples = 0;
                let mut default = None;
                for ((a, t), values) in &self.values {
                    if *a != id {
                        continue;
                    }
                    if f64::from_bits(*t).is_nan() {
                        default = Some(values);
                    } else {
                        samples += 1;
                    }
                }
                let value = match default.map(Vec::as_slice) {
                    None => String::new(),
                    Some([one]) => one.to_string(),
                    Some(many) => format!(
                        "({})",
                        many.iter()
                            .map(f64::to_string)
                            .collect::<Vec<_>>()
                            .join(", ")
                    ),
                };
                out.push(opinion(OpinionKind::Attribute, &key, value, samples));
            }
        }
        out
    }

    fn layer_on(&self, index: usize) -> bool {
        let mut at = Some(index);
        while let Some(i) = at {
            if self.muted[i] {
                return false;
            }
            at = DEMO_LAYERS[i].1;
        }
        true
    }

    /// Clears one demo opinion, returning the attribute it was on (or the
    /// prim, for metadata).
    fn clear_opinion(
        &mut self,
        layer: u32,
        prim: PathId,
        kind: OpinionKind,
        key: &str,
    ) -> Result<PathId> {
        let index = layer as usize;
        if index >= DEMO_LAYERS.len() {
            return Err(Error::new(Status::NotFound, format!("no layer {layer}")));
        }
        if !self.layer_on(index) {
            return Err(Error::new(
                Status::InvalidArgument,
                format!("{} is muted", DEMO_LAYERS[index].0),
            ));
        }
        let path = self.path_text(prim)?;
        let missing = || {
            Error::new(
                Status::NotFound,
                format!("{} has no {key} on {path}", DEMO_LAYERS[index].0),
            )
        };
        match kind {
            OpinionKind::Metadata if key == "specifier" => Err(Error::new(
                Status::InvalidArgument,
                "a prim spec keeps its specifier",
            )),
            OpinionKind::Attribute => {
                let attribute = *self.ids.get(&format!("{path}.{key}")).ok_or_else(missing)?;
                if self.value_layers.get(&attribute) != Some(&layer) {
                    return Err(missing());
                }
                self.values.retain(|(id, _), _| *id != attribute);
                self.value_layers.remove(&attribute);
                Ok(attribute)
            }
            _ => Err(missing()),
        }
    }

    /// Removes a demo layer's spec for a prim: every opinion it holds on
    /// the prim's attributes. The rig layer's specs define the demo rig,
    /// which stays.
    fn remove_prim_spec(&mut self, layer: u32, prim: PathId) -> Result<()> {
        let index = layer as usize;
        if index >= DEMO_LAYERS.len() {
            return Err(Error::new(Status::NotFound, format!("no layer {layer}")));
        }
        if !self.layer_on(index) {
            return Err(Error::new(
                Status::InvalidArgument,
                format!("{} is muted", DEMO_LAYERS[index].0),
            ));
        }
        let path = self.path_text(prim)?;
        if index == RIG_LAYER {
            return Err(Error::new(
                Status::InvalidArgument,
                format!("the demo's {} keeps its rig", DEMO_LAYERS[index].0),
            ));
        }
        let under = format!("{path}.");
        let attributes: Vec<PathId> = self
            .value_layers
            .iter()
            .filter(|(id, l)| {
                **l == layer
                    && self
                        .paths
                        .get(id.0 as usize - 1)
                        .is_some_and(|p| p.starts_with(&under))
            })
            .map(|(id, _)| *id)
            .collect();
        if attributes.is_empty() {
            return Err(Error::new(
                Status::NotFound,
                format!("{} has no spec for {path}", DEMO_LAYERS[index].0),
            ));
        }
        for attribute in attributes {
            self.values.retain(|(id, _), _| *id != attribute);
            self.value_layers.remove(&attribute);
        }
        Ok(())
    }

    /// The attributes a demo layer holds a default for, by path, sorted.
    fn demo_defaults(&self, layer: usize) -> Vec<(String, Vec<f64>)> {
        let mut out: Vec<(String, Vec<f64>)> = self
            .value_layers
            .iter()
            .filter(|(_, l)| **l as usize == layer)
            .filter_map(|(id, _)| {
                let values = self.values.get(&(*id, time_key(f64::NAN)))?;
                Some((self.paths.get(id.0 as usize - 1)?.clone(), values.clone()))
            })
            .collect();
        out.sort_by(|a, b| a.0.cmp(&b.0));
        out
    }

    /// Prims defined through [`Scene::apply`].
    pub fn defined_prims(&self) -> &[(String, String)] {
        &self.prims
    }
}

impl Default for NullScene {
    fn default() -> NullScene {
        NullScene::new()
    }
}

impl Scene for NullScene {
    fn path_id(&mut self, path: &str) -> Result<PathId> {
        if !path.starts_with('/') {
            return Err(Error::new(
                Status::InvalidArgument,
                format!("not an absolute path: {path}"),
            ));
        }
        Ok(self.intern(path))
    }

    fn path_text(&self, id: PathId) -> Result<String> {
        if !id.is_valid() {
            return Err(Error::new(Status::NotFound, "invalid path id"));
        }
        self.paths
            .get(id.0 as usize - 1)
            .cloned()
            .ok_or_else(|| Error::new(Status::NotFound, format!("unknown path id {}", id.0)))
    }

    fn time_range(&self) -> TimeRange {
        self.range
    }

    fn set_time(&mut self, time: f64) -> Result<()> {
        let time = self.range.clamp(time);
        self.timed = true;
        if time != self.time {
            self.time = time;
            self.pending = true;
        }
        Ok(())
    }

    fn take_pose(&mut self) -> Option<PosePacket> {
        if !self.pending || self.compiling {
            return None;
        }
        self.pending = false;
        self.pose_now();
        self.generation += 1;
        self.cache
            .insert(self.time.round() as i64, FrameState::Cached);
        Some(PosePacket {
            generation: self.generation,
            ..self.posed()
        })
    }

    fn pose_at(&mut self, time: f64) -> Option<PosePacket> {
        let shown = std::mem::replace(&mut self.time, time);
        let pose = self.posed();
        self.time = shown;
        Some(pose)
    }

    fn overriding(&self) -> bool {
        !self.overrides.is_empty() || !self.curve_previews.is_empty()
    }

    fn rigs(&self) -> Vec<PathId> {
        vec![self.rig]
    }

    fn movers(&self, rig: PathId) -> Vec<MoverInfo> {
        self.movers
            .iter()
            .filter(|m| m.rig_root == rig)
            .cloned()
            .collect()
    }

    fn layers(&self) -> Vec<String> {
        DEMO_LAYERS
            .iter()
            .map(|(name, _)| name.to_string())
            .collect()
    }

    fn file_layers(&mut self) -> Vec<FileLayer> {
        (0..DEMO_LAYERS.len())
            .map(|i| FileLayer {
                path: self.layer_file(i),
                name: self
                    .layer_file(i)
                    .rsplit('/')
                    .next()
                    .unwrap_or("")
                    .to_string(),
                dirty: self.unsaved[i]
                    || i == 0 && (self.shared.as_ref()).is_some_and(|s| s.load(Ordering::Relaxed)),
                root: i == 0,
                writable: true,
            })
            .collect()
    }

    fn save_layers(&mut self, paths: &[String]) -> Result<()> {
        for path in paths {
            let Some(i) = (0..DEMO_LAYERS.len()).find(|&i| self.layer_file(i) == *path) else {
                return Err(Error::new(
                    Status::Error,
                    format!("{path} is not a layer of the stage"),
                ));
            };
            if self.unsaved[i] {
                self.write_layer(path)?;
                self.unsaved[i] = false;
            }
        }
        Ok(())
    }

    fn revert_layers(&mut self, check_only: bool) -> Result<()> {
        if self.files.is_some() && !std::path::Path::new(&self.layer_file(0)).exists() {
            let why = format!("{} cannot be read", self.layer_file(0));
            return Err(Error::new(Status::Error, why));
        }
        if !check_only {
            self.unsaved.fill(false);
            if let Some(shared) = &self.shared {
                shared.store(false, Ordering::Relaxed);
            }
        }
        Ok(())
    }

    fn root_assets(&mut self) -> RootAssets {
        // The shot sublayers its four layers by relative path.
        RootAssets {
            relative: DEMO_LAYERS.len() as u32 - 1,
            unresolved: 0,
        }
    }

    fn export_root(&mut self, to: &str, anchor: &str) -> Result<()> {
        if anchor.is_empty() {
            return Err(Error::new(
                Status::Error,
                "4 asset paths are relative to shot.usda and would not resolve there",
            ));
        }
        self.write_layer(to)
    }

    fn live_supported(&self) -> bool {
        true
    }

    fn join_live(&mut self, join: &LiveJoin) -> Result<()> {
        if self.live.is_some() {
            return Err(Error::new(
                Status::Error,
                "The stage is in a live session already",
            ));
        }
        if !join.stand_in && !join.layer_uri.starts_with("live:") {
            return Err(Error::new(
                Status::InvalidArgument,
                format!("not a live layer's address: {}", join.layer_uri),
            ));
        }
        self.live = Some(join.layer_uri.clone());
        self.live_curves = !join.without_curves;
        self.writes += 1;
        Ok(())
    }

    fn leave_live(&mut self) -> Result<()> {
        if self.live.take().is_some() {
            self.undo.clear();
            self.redo.clear();
            self.writes += 1;
        }
        Ok(())
    }

    fn live_joined(&self) -> bool {
        self.live.is_some()
    }

    fn live_carries_curves(&self) -> bool {
        self.live.is_some() && self.live_curves
    }

    fn adopt_root(&mut self, path: &str) -> Result<()> {
        if !path.ends_with(".usda") {
            return Err(Error::new(
                Status::Error,
                "Save as keeps the file type: .usda",
            ));
        }
        self.write_layer(path)?;
        self.root_file = Some(path.replace('\\', "/"));
        self.unsaved[0] = false;
        self.writes += 1;
        Ok(())
    }

    fn layer_tree(&mut self) -> Vec<LayerInfo> {
        let mut out: Vec<LayerInfo> = Vec::new();
        for (i, (name, parent)) in DEMO_LAYERS.iter().enumerate() {
            let hidden = parent.is_some_and(|p| out[p].muted || out[p].hidden);
            out.push(LayerInfo {
                identifier: name.to_string(),
                name: name.to_string(),
                parent: *parent,
                depth: parent.map_or(0, |p| out[p].depth + 1),
                muted: self.muted[i],
                hidden,
                missing: false,
                dirty: self.unsaved[i],
                edit_target: false,
            });
        }
        let target = self.edit_target as usize;
        if out[target].active() {
            out[target].edit_target = true;
        }
        out
    }

    fn set_layer_muted(&mut self, layer: u32, muted: bool) -> Result<()> {
        let index = layer as usize;
        match DEMO_LAYERS.get(index) {
            None => return Err(Error::new(Status::NotFound, format!("no layer {layer}"))),
            Some((_, None)) => {
                return Err(Error::new(
                    Status::InvalidArgument,
                    "the root layer stays on",
                ))
            }
            Some(_) => {}
        }
        self.muted[index] = muted;
        if !self.layer_tree()[self.edit_target as usize].active() {
            self.edit_target = 0;
        }
        self.changes.push(Change {
            kind: ChangeKind::Layers,
            prim: PathId::INVALID,
        });
        Ok(())
    }

    fn set_edit_target(&mut self, layer: u32) -> Result<()> {
        let tree = self.layer_tree();
        let Some(info) = tree.get(layer as usize) else {
            return Err(Error::new(Status::NotFound, format!("no layer {layer}")));
        };
        if !info.active() {
            return Err(Error::new(
                Status::InvalidArgument,
                format!("{} is muted or missing", info.name),
            ));
        }
        self.edit_target = layer;
        self.changes.push(Change {
            kind: ChangeKind::Layers,
            prim: PathId::INVALID,
        });
        Ok(())
    }

    fn warm_due(&self) -> bool {
        self.unprepared
    }

    fn prepare_warm(&mut self) {
        self.unprepared = false;
    }

    fn warm_cost(&self) -> f64 {
        self.warm_cost
    }

    fn evaluate_later(&mut self) {
        self.evaluates_later = Some(self.writes);
    }

    fn compiling(&self) -> bool {
        self.compiling
    }

    fn compile_done(&self) -> bool {
        let done = |d: &Arc<AtomicBool>| d.load(Ordering::Relaxed);
        self.compiling && self.compiles.as_ref().is_none_or(done)
    }

    fn compiled(&mut self) -> Option<TakenBack> {
        while self.compiling && !self.compile_done() {
            std::thread::yield_now();
        }
        if !std::mem::take(&mut self.compiling) {
            return None;
        }
        self.pending = true;
        let why = self.breaks.take()?;
        let (_, before) = self.undo.pop()?;
        self.restore(before);
        Some(TakenBack { steps: 1, why })
    }

    fn settle(&mut self, _stop: &dyn Fn() -> bool) {
        self.compile();
    }

    fn compile(&mut self) {
        let wrote = |since| since < self.writes;
        self.compiling |= self.evaluates_later.take().is_some_and(wrote) && self.compiles.is_some();
    }

    fn authored(&self) -> u64 {
        self.writes
    }

    fn apply(&mut self, transaction: &Transaction) -> Result<()> {
        let before = self.snapshot();
        let mut changes = Vec::new();
        for command in &transaction.commands {
            let curve = match command {
                Command::SetValues { time, .. } => !time.is_nan(),
                Command::EditCurve { .. } | Command::AnimLayer { .. } => true,
                _ => false,
            };
            if curve && self.live.is_some() && !self.live_curves {
                self.restore_silently(before);
                return Err(Error::new(
                    Status::Error,
                    "A live session cannot carry animation curves: leave it to set keys",
                ));
            }
            match command {
                Command::SetValues {
                    attribute,
                    time,
                    values,
                } => {
                    if !attribute.is_valid() {
                        self.restore_silently(before);
                        return Err(Error::new(Status::InvalidArgument, "invalid attribute id"));
                    }
                    self.values
                        .insert((*attribute, time_key(*time)), values.clone());
                    self.value_layers.insert(*attribute, self.edit_target);
                    changes.push(Change {
                        kind: ChangeKind::Values,
                        prim: *attribute,
                    });
                }
                Command::SetElements {
                    attribute,
                    time,
                    elements,
                    values,
                } => {
                    let stride = values.len() / elements.len().max(1);
                    let mut whole = self.numbers(*attribute).cloned().unwrap_or_default();
                    let fits = stride > 0
                        && stride * elements.len() == values.len()
                        && elements
                            .iter()
                            .all(|e| (*e as usize + 1) * stride <= whole.len());
                    if !fits {
                        self.restore_silently(before);
                        return Err(Error::new(Status::InvalidArgument, "no such elements"));
                    }
                    for (element, numbers) in elements.iter().zip(values.chunks(stride)) {
                        let at = *element as usize * stride;
                        whole[at..at + stride].copy_from_slice(numbers);
                    }
                    self.values.insert((*attribute, time_key(*time)), whole);
                    self.value_layers.insert(*attribute, self.edit_target);
                    changes.push(Change {
                        kind: ChangeKind::Values,
                        prim: *attribute,
                    });
                }
                Command::SetTexts {
                    attribute, texts, ..
                } => {
                    if !self.texts.contains_key(attribute) {
                        self.restore_silently(before);
                        return Err(Error::new(Status::InvalidArgument, "takes no text"));
                    }
                    self.texts.insert(*attribute, texts.clone());
                    changes.push(Change {
                        kind: ChangeKind::Values,
                        prim: *attribute,
                    });
                }
                Command::SetTargets {
                    relationship,
                    targets,
                } => {
                    self.targets.insert(*relationship, targets.clone());
                    changes.push(Change {
                        kind: ChangeKind::Rig,
                        prim: *relationship,
                    });
                }
                Command::DefinePrim { path, type_name } => {
                    let prim = self.intern(path);
                    self.prims.push((path.clone(), type_name.clone()));
                    changes.push(Change {
                        kind: ChangeKind::Structure,
                        prim,
                    });
                }
                Command::AddOperator {
                    path,
                    type_name,
                    mesh,
                    after: _,
                } => {
                    if let Err(error) = self.add_operator(path, type_name, *mesh) {
                        self.restore_silently(before);
                        return Err(error);
                    }
                    let prim = self.intern(path);
                    changes.push(Change {
                        kind: ChangeKind::Structure,
                        prim,
                    });
                }
                Command::Clear { attribute } => {
                    self.values.retain(|(id, _), _| id != attribute);
                    self.value_layers.remove(attribute);
                    changes.push(Change {
                        kind: ChangeKind::Values,
                        prim: *attribute,
                    });
                }
                Command::ClearOpinion {
                    layer,
                    prim,
                    kind,
                    key,
                } => match self.clear_opinion(*layer, *prim, *kind, key) {
                    Ok(attribute) => changes.push(Change {
                        kind: ChangeKind::Values,
                        prim: attribute,
                    }),
                    Err(error) => {
                        self.restore_silently(before);
                        return Err(error);
                    }
                },
                Command::RemovePrimSpec { layer, prim } => {
                    if let Err(error) = self.remove_prim_spec(*layer, *prim) {
                        self.restore_silently(before);
                        return Err(error);
                    }
                    changes.push(Change {
                        kind: ChangeKind::Structure,
                        prim: *prim,
                    });
                }
                Command::AddArc { prim, arc } => {
                    if let Err(error) = self.add_arc(*prim, arc) {
                        self.restore_silently(before);
                        return Err(error);
                    }
                    changes.push(Change {
                        kind: ChangeKind::Structure,
                        prim: *prim,
                    });
                }
                Command::RemoveArc {
                    layer,
                    prim,
                    kind,
                    arm,
                    index,
                }
                | Command::MoveArc {
                    layer,
                    prim,
                    kind,
                    arm,
                    index,
                    ..
                } => {
                    let stronger = match command {
                        Command::MoveArc { stronger, .. } => Some(*stronger),
                        _ => None,
                    };
                    if let Err(error) = self.edit_arc(*layer, *prim, *kind, *arm, *index, stronger)
                    {
                        self.restore_silently(before);
                        return Err(error);
                    }
                    changes.push(Change {
                        kind: ChangeKind::Structure,
                        prim: *prim,
                    });
                }
                Command::EditCurve { attribute, edit } => {
                    if !self.is_attribute(*attribute) {
                        self.restore_silently(before);
                        return Err(Error::new(Status::InvalidArgument, "not an attribute"));
                    }
                    let mut keys = self.demo_keys(*attribute);
                    let fallback = self.current(*attribute).unwrap_or(0.0);
                    if let Err(error) = sampled::apply(&mut keys, edit, fallback) {
                        self.restore_silently(before);
                        return Err(error);
                    }
                    self.values
                        .retain(|(id, key), _| id != attribute || f64::from_bits(*key).is_nan());
                    for (time, value) in keys {
                        self.values
                            .insert((*attribute, time_key(time)), vec![value]);
                    }
                    self.value_layers.insert(*attribute, self.edit_target);
                    changes.push(Change {
                        kind: ChangeKind::Values,
                        prim: *attribute,
                    });
                }
                Command::RemovePrim { prim } => {
                    let path = match self.path_text(*prim) {
                        Ok(path) => path,
                        Err(error) => {
                            self.restore_silently(before);
                            return Err(error);
                        }
                    };
                    self.prims.retain(|(p, _)| *p != path);
                    changes.push(Change {
                        kind: ChangeKind::Structure,
                        prim: *prim,
                    });
                }
                Command::CreateAttribute {
                    prim,
                    name,
                    type_name,
                } => {
                    let path = match self.path_text(*prim) {
                        Ok(path) => path,
                        Err(error) => {
                            self.restore_silently(before);
                            return Err(error);
                        }
                    };
                    let attribute = self.intern(&format!("{path}.{name}"));
                    if !self.declared.iter().any(|(a, _)| *a == attribute) {
                        self.declared.push((attribute, type_name.clone()));
                    }
                    changes.push(Change {
                        kind: ChangeKind::Structure,
                        prim: *prim,
                    });
                }
                Command::Weight { mover, node, edit } => {
                    if let Err(error) = self.edit_weight(*mover, *node, edit) {
                        self.restore_silently(before);
                        return Err(error);
                    }
                    changes.push(Change {
                        kind: ChangeKind::Structure,
                        prim: *mover,
                    });
                }
                Command::SkinWeights {
                    mover,
                    influence,
                    points,
                    normalise,
                } => {
                    if let Err(error) = self.edit_skin(*mover, *influence, points, *normalise) {
                        self.restore_silently(before);
                        return Err(error);
                    }
                    changes.push(Change {
                        kind: ChangeKind::Structure,
                        prim: *mover,
                    });
                }
                Command::Sculpt(stroke) => {
                    let landed = self.land_stroke(stroke);
                    self.sculpted = Some(match &landed {
                        Ok(result) => result.clone(),
                        Err(error) => SculptResult {
                            reason: error.message.clone(),
                            ..SculptResult::default()
                        },
                    });
                    if let Err(error) = landed {
                        self.restore_silently(before);
                        return Err(error);
                    }
                    let (kind, prim) = match &stroke.target {
                        SculptTarget::Points { mesh, .. } | SculptTarget::Shape { mesh, .. } => {
                            (ChangeKind::Values, mesh)
                        }
                        SculptTarget::Weights { mover, .. }
                        | SculptTarget::Influence { mover, .. } => (ChangeKind::Structure, mover),
                    };
                    let prim = *prim;
                    changes.push(Change { kind, prim });
                }
                Command::Skin {
                    mover,
                    influences,
                    locked,
                    edit,
                } => match self.edit_influences(*mover, influences, locked, edit) {
                    Ok(result) => {
                        changes.push(Change {
                            kind: ChangeKind::Structure,
                            prim: *mover,
                        });
                        self.skinned = Some(result);
                    }
                    Err(error) => {
                        self.skinned = Some(SkinResult {
                            reason: error.message.clone(),
                            ..SkinResult::default()
                        });
                        self.restore_silently(before);
                        return Err(error);
                    }
                },
                Command::Shape(edit) => match self.edit_shape(edit) {
                    Ok(result) => {
                        changes.push(Change {
                            kind: ChangeKind::Structure,
                            prim: result.prim.unwrap_or(PathId::INVALID),
                        });
                        self.shaped = Some(result);
                    }
                    Err(error) => {
                        self.shaped = Some(ShapeResult {
                            reason: error.message.clone(),
                            ..ShapeResult::default()
                        });
                        self.restore_silently(before);
                        return Err(error);
                    }
                },
                Command::Subset { mesh, name, edit } => {
                    if let Err(error) = self.edit_subset(*mesh, name, edit) {
                        self.restore_silently(before);
                        return Err(error);
                    }
                    changes.push(Change {
                        kind: ChangeKind::Values,
                        prim: *mesh,
                    });
                }
                Command::AnimLayer { target, edit } => {
                    if let Err(error) = self.edit_anim_layer(*target, edit) {
                        self.restore_silently(before);
                        return Err(error);
                    }
                    changes.push(Change {
                        kind: ChangeKind::Structure,
                        prim: *target,
                    });
                }
                Command::MoveChild {
                    prim,
                    beside,
                    after,
                } => {
                    if let Err(error) = self.move_child(*prim, *beside, *after) {
                        self.restore_silently(before);
                        return Err(error);
                    }
                    changes.push(Change {
                        kind: ChangeKind::Structure,
                        prim: *prim,
                    });
                }
                Command::SetTimeRange { start, end } => {
                    if !(start.is_finite() && end.is_finite() && start <= end) {
                        self.restore_silently(before);
                        return Err(Error::new(
                            Status::InvalidArgument,
                            "the start must be a frame no later than the end",
                        ));
                    }
                    self.range.start = *start;
                    self.range.end = *end;
                    self.time = self.range.clamp(self.time);
                    changes.push(Change {
                        kind: ChangeKind::Values,
                        prim: PathId::INVALID,
                    });
                }
                Command::SetActive { prim, active } => {
                    self.inactive.retain(|p| p != prim);
                    if !*active {
                        self.inactive.push(*prim);
                    }
                    changes.push(Change {
                        kind: ChangeKind::Structure,
                        prim: *prim,
                    });
                }
            }
        }
        self.undo.push((transaction.label.clone(), before));
        self.redo.clear();
        self.changes.extend(changes);
        self.writes += 1;
        self.touch_layer();
        self.pending = true;
        self.invalidate();
        Ok(())
    }

    fn undo(&mut self) -> Result<()> {
        self.unlocked()?;
        let (label, snapshot) = self
            .undo
            .pop()
            .ok_or_else(|| Error::new(Status::NotFound, "nothing to undo"))?;
        let current = self.snapshot();
        self.redo.push((label, current));
        self.restore(snapshot);
        self.writes += 1;
        self.touch_layer();
        Ok(())
    }

    fn redo(&mut self) -> Result<()> {
        self.unlocked()?;
        let (label, snapshot) = self
            .redo
            .pop()
            .ok_or_else(|| Error::new(Status::NotFound, "nothing to redo"))?;
        let current = self.snapshot();
        self.undo.push((label, current));
        self.restore(snapshot);
        self.writes += 1;
        self.touch_layer();
        Ok(())
    }

    fn poll_changes(&mut self) -> Vec<Change> {
        std::mem::take(&mut self.changes)
    }

    fn frame_states(&self, range: TimeRange) -> Vec<FrameState> {
        (0..range.frame_count())
            .map(|i| {
                let frame = (range.start + i as f64).round() as i64;
                self.cache.get(&frame).copied().unwrap_or(FrameState::Empty)
            })
            .collect()
    }

    fn control_frame(&self, mover: PathId) -> Result<ControlFrame> {
        let info = self.mover(mover)?;
        let avars = self.avars(info);
        let channel_space = self.channel_space(info);
        Ok(ControlFrame {
            world: math::mul(&avars.matrix(), &channel_space),
            channel_space,
            avars,
        })
    }

    fn key_times(&self, prims: &[PathId]) -> Vec<f64> {
        // A prim's attributes, or the attribute itself.
        let prefixes: Vec<String> = prims
            .iter()
            .filter_map(|p| self.path_text(*p).ok())
            .map(|p| format!("{p}."))
            .collect();
        let mut times: Vec<f64> = self
            .values
            .keys()
            .filter(|(id, _)| {
                prims.contains(id)
                    || self
                        .path_text(*id)
                        .map(|path| prefixes.iter().any(|p| path.starts_with(p)))
                        .unwrap_or(false)
            })
            .map(|(_, key)| f64::from_bits(*key))
            .filter(|t| !t.is_nan())
            .collect();
        times.sort_by(f64::total_cmp);
        times.dedup();
        times
    }

    fn set_overrides(&mut self, values: &[(PathId, Vec<f64>)]) -> Result<()> {
        if values.iter().any(|(id, _)| !id.is_valid()) {
            return Err(Error::new(Status::InvalidArgument, "invalid attribute id"));
        }
        self.overrides = values.iter().cloned().collect();
        self.pending = true;
        self.unposed = true;
        Ok(())
    }

    fn preview_curves(&mut self, edits: &[(PathId, CurveEdit)]) -> Result<()> {
        self.curve_previews = edits.to_vec();
        Ok(())
    }

    fn attribute_value(&self, attribute: PathId) -> Option<Vec<f64>> {
        self.numbers(attribute).cloned()
    }

    fn curve(&self, attribute: PathId) -> Option<CurveInfo> {
        if !self.is_attribute(attribute) {
            return None;
        }
        let keys = self.demo_keys(attribute);
        Some(CurveInfo {
            source: if keys.is_empty() {
                CurveSource::None
            } else {
                CurveSource::Samples
            },
            key_count: u32::try_from(keys.len()).unwrap_or(u32::MAX),
            editable: true,
            ..CurveInfo::default()
        })
    }

    fn curve_keys(&self, attribute: PathId) -> Vec<Key> {
        held_keys(&self.demo_keys(attribute))
    }

    fn curve_preview(
        &self,
        attribute: PathId,
        edit: &CurveEdit,
        start: f64,
        end: f64,
        count: u32,
    ) -> Option<(Vec<Key>, Vec<f64>)> {
        if !(2..=4096).contains(&count) || !self.is_attribute(attribute) {
            return None;
        }
        let mut keys = self.demo_keys(attribute);
        let fallback = self.current(attribute).unwrap_or(0.0);
        sampled::apply(&mut keys, edit, fallback).ok()?;
        let values = (0..count)
            .map(|i| {
                let t = start + (end - start) * f64::from(i) / f64::from(count - 1);
                sampled::value_at(&keys, t).unwrap_or(f64::NAN)
            })
            .collect();
        Some((held_keys(&keys), values))
    }

    fn curve_values(&self, attribute: PathId, start: f64, end: f64, count: u32) -> Vec<f64> {
        if !(2..=4096).contains(&count) || !self.is_attribute(attribute) {
            return Vec::new();
        }
        let keys = self.demo_keys(attribute);
        let default = self
            .values
            .get(&(attribute, time_key(f64::NAN)))
            .and_then(|v| v.first().copied())
            .unwrap_or(f64::NAN);
        (0..count)
            .map(|i| {
                let t = start + (end - start) * f64::from(i) / f64::from(count - 1);
                sampled::value_at(&keys, t).unwrap_or(default)
            })
            .collect()
    }

    fn controls(&mut self, scope: PathId) -> Vec<PathId> {
        let prefix = if scope.is_valid() {
            match self.path_text(scope) {
                Ok(path) => path,
                Err(_) => return Vec::new(),
            }
        } else {
            String::new()
        };
        self.movers
            .iter()
            .filter(|m| m.role == RigRole::Control)
            .filter(|m| {
                let path = &self.paths[m.prim.0 as usize - 1];
                prefix.is_empty() || *path == prefix || path.starts_with(&format!("{prefix}/"))
            })
            .map(|m| m.prim)
            .collect()
    }

    fn pose_channels(&mut self, prim: PathId, authored_only: bool) -> Vec<PathId> {
        let Ok(path) = self.path_text(prim) else {
            return Vec::new();
        };
        let mut channels: Vec<PathId> = Vec::new();
        if !authored_only {
            for name in AVAR_T.iter().chain(&AVAR_R).chain(&AVAR_S) {
                channels.push(self.intern(&format!("{path}.{name}")));
            }
        }
        let own = format!("{path}.");
        for (id, _) in self.values.keys() {
            let text = &self.paths[id.0 as usize - 1];
            let Some(name) = text.strip_prefix(&own) else {
                continue;
            };
            if is_pose_channel(name) && !channels.contains(id) {
                channels.push(*id);
            }
        }
        channels.sort_by_key(|id| id.0);
        channels
    }

    fn channels(&mut self, prim: PathId) -> Vec<Channel> {
        let Ok(path) = self.path_text(prim) else {
            return Vec::new();
        };
        let own = format!("{path}.");
        let mut names: Vec<String> = AVAR_T
            .iter()
            .chain(&AVAR_R)
            .chain(&AVAR_S)
            .map(|n| n.to_string())
            .collect();
        let mut authored: Vec<String> = self
            .values
            .keys()
            .filter_map(|(id, _)| self.paths[id.0 as usize - 1].strip_prefix(&own))
            .filter(|name| RIG_PREFIXES.iter().any(|p| name.starts_with(p)))
            .map(str::to_string)
            .collect();
        authored.sort();
        authored.dedup();
        for name in authored {
            if !names.contains(&name) {
                names.push(name);
            }
        }
        if !names.iter().any(|n| n == "avars:rotationOrder") {
            names.push("avars:rotationOrder".into());
        }
        let mut channels: Vec<Channel> = names
            .into_iter()
            .map(|name| {
                let attribute = self.intern(&format!("{path}.{name}"));
                let animated = self
                    .values
                    .keys()
                    .any(|(id, key)| *id == attribute && !f64::from_bits(*key).is_nan());
                null_channel(attribute, name, animated)
            })
            .collect();
        channels.sort_by_key(|c| c.kind);
        channels
    }

    fn controls_visible(&mut self, scope: PathId) -> bool {
        !self.hidden && !self.controls(scope).is_empty()
    }

    fn set_controls_visible(&mut self, scope: PathId, visible: bool) -> Result<()> {
        if !scope.is_valid() || scope == self.rig {
            self.hidden = !visible;
        }
        Ok(())
    }

    fn pickers(&mut self) -> Vec<Picker> {
        self.pickers.clone()
    }

    fn limbs(&mut self) -> Vec<Limb> {
        vec![self.limb.clone()]
    }

    fn opinions(&mut self, prim: PathId) -> Vec<Opinion> {
        self.demo_opinions(prim)
    }

    fn opinion_stacks(&mut self, prim: PathId) -> Vec<StackOpinion> {
        let target = self.edit_target as usize;
        let mut out = Vec::new();
        let path = self.path_text(prim).unwrap_or_default();
        for opinion in self.demo_opinions(prim) {
            let attribute = opinion.kind == OpinionKind::Attribute;
            let spec = if attribute {
                format!("{path}.{}", opinion.key)
            } else {
                path.clone()
            };
            out.push(StackOpinion {
                kind: opinion.kind,
                key: opinion.key.clone(),
                layer: opinion.layer,
                layer_name: opinion.layer_name.clone(),
                layer_identifier: opinion.layer_name.clone(),
                spec_path: spec,
                value: opinion.value.clone(),
                samples: opinion.samples,
                winning: true,
                root_layer: opinion.layer == Some(0),
                edit_target: opinion.layer == Some(target),
                editable: true,
                ..StackOpinion::default()
            });
            if attribute {
                // The stand-in has one layer per attribute; a fallback
                // under each gives the stack a loser.
                out.push(StackOpinion {
                    kind: opinion.kind,
                    key: opinion.key,
                    arc: StackArc::Fallback,
                    value: "0".into(),
                    reason: "An authored value is stronger".into(),
                    ..StackOpinion::default()
                });
            }
        }
        out
    }

    fn text_layers(&mut self) -> Vec<TextLayer> {
        let mut out = vec![TextLayer {
            identifier: "session".into(),
            name: "session".into(),
            writable: true,
            session: true,
            anonymous: true,
            local: true,
            ..TextLayer::default()
        }];
        for (i, (name, _)) in DEMO_LAYERS.iter().enumerate() {
            out.push(TextLayer {
                identifier: name.to_string(),
                name: name.to_string(),
                layer: Some(i),
                writable: true,
                local: true,
                edit_target: i == self.edit_target as usize,
                dirty: self.unsaved[i],
                revision: self.writes,
                ..TextLayer::default()
            });
        }
        out
    }

    fn layer_text(&mut self, layer: &str, locate: Option<&str>) -> Result<LayerText> {
        let text = if layer == "session" {
            "#usda 1.0\n\n".to_string()
        } else {
            let index = demo_layer(layer)
                .ok_or_else(|| Error::new(Status::NotFound, format!("no layer {layer}")))?;
            demo_text(&self.demo_defaults(index))
        };
        let located = locate.and_then(|spec| demo_locate(&text, spec));
        Ok(LayerText {
            text,
            revision: self.writes,
            located,
        })
    }

    fn apply_layer_text(
        &mut self,
        layer: &str,
        text: &str,
        label: &str,
    ) -> std::result::Result<u32, TextError> {
        let refuse = |message: String| TextError {
            message,
            ..TextError::default()
        };
        let edited = demo_parse(text)?;
        if layer == "session" {
            return if edited.is_empty() {
                Ok(0)
            } else {
                Err(refuse("the stand-in's session layer holds nothing".into()))
            };
        }
        let index = demo_layer(layer).ok_or_else(|| refuse(format!("no layer {layer}")))?;
        let live = self.demo_defaults(index);
        let before = self.snapshot();
        let mut touched = Vec::new();
        for (path, values) in &live {
            if !edited.iter().any(|(p, _)| p == path) {
                let id = self.intern(path);
                self.values.remove(&(id, time_key(f64::NAN)));
                if !self.values.keys().any(|(a, _)| *a == id) {
                    self.value_layers.remove(&id);
                }
                touched.push(id);
            }
            let _ = values;
        }
        for (path, values) in &edited {
            if live.iter().any(|(p, v)| p == path && v == values) {
                continue;
            }
            let id = self.intern(path);
            if self
                .value_layers
                .get(&id)
                .is_some_and(|l| *l as usize != index)
            {
                self.restore_silently(before);
                return Err(refuse(format!("{path} is another layer's in the stand-in")));
            }
            self.values.insert((id, time_key(f64::NAN)), values.clone());
            self.value_layers.insert(id, index as u32);
            touched.push(id);
        }
        if touched.is_empty() {
            return Ok(0);
        }
        self.undo.push((label.to_string(), before));
        self.redo.clear();
        self.changes.extend(touched.iter().map(|id| Change {
            kind: ChangeKind::Values,
            prim: *id,
        }));
        self.writes += 1;
        self.unsaved[index] = true;
        self.pending = true;
        self.invalidate();
        Ok(touched.len() as u32)
    }

    fn prim_children(&mut self, parent: Option<PathId>) -> Vec<PrimInfo> {
        let parent = match parent {
            Some(id) => match self.path_text(id) {
                Ok(path) => path,
                Err(_) => return Vec::new(),
            },
            None => String::new(),
        };
        let prefix = format!("{parent}/");
        let mut names: Vec<String> = Vec::new();
        for path in self.demo_prim_paths() {
            if let Some(rest) = path.strip_prefix(&prefix) {
                let name = rest.split('/').next().unwrap_or(rest).to_string();
                if !name.is_empty() && !names.contains(&name) {
                    names.push(name);
                }
            }
        }
        if let Some(order) = self.orders.get(&parent) {
            names.sort_by_key(|name| order.iter().position(|n| n == name));
        }
        names
            .iter()
            .filter_map(|name| {
                let id = self.intern(&format!("{prefix}{name}"));
                self.prim_info(id)
            })
            .collect()
    }

    fn prim_info(&mut self, prim: PathId) -> Option<PrimInfo> {
        let path = self.path_text(prim).ok()?;
        let paths = self.demo_prim_paths();
        let below = format!("{path}/");
        if !paths.iter().any(|p| *p == path || p.starts_with(&below)) {
            return None;
        }
        let mut children: Vec<&str> = paths
            .iter()
            .filter_map(|p| p.strip_prefix(&below))
            .map(|rest| rest.split('/').next().unwrap_or(rest))
            .collect();
        children.sort_unstable();
        children.dedup();
        let type_name = if prim == self.rig {
            "RigExecRig".to_string()
        } else if let Some(mover) = self.movers.iter().find(|m| m.prim == prim) {
            match mover.role {
                RigRole::Solver => "RigExecTwoBoneIKSolver",
                RigRole::Joint => "RigExecJoint",
                _ => "RigExecControl",
            }
            .to_string()
        } else {
            self.prims
                .iter()
                .find(|(p, _)| *p == path)
                .map(|(_, t)| t.clone())
                .unwrap_or_else(|| "Scope".to_string())
        };
        Some(PrimInfo {
            path: prim,
            name: path.rsplit('/').next().unwrap_or("").to_string(),
            type_name,
            kind: String::new(),
            children: children.len() as u32,
            active: !self.inactive.contains(&prim),
            defined: true,
            instance: false,
            arcs: self.arcs.iter().any(|(p, _)| *p == prim),
            rig: prim == self.rig,
        })
    }

    fn properties(&mut self, prim: PathId) -> Vec<PropertyInfo> {
        let Ok(path) = self.path_text(prim) else {
            return Vec::new();
        };
        let prefix = format!("{path}.");
        let mut found: Vec<(String, PathId)> = self
            .values
            .keys()
            .map(|(id, _)| *id)
            .chain(self.declared.iter().map(|(id, _)| *id))
            .chain(self.targets.keys().copied())
            .filter_map(|id| {
                let text = self.path_text(id).ok()?;
                text.strip_prefix(&prefix)
                    .map(|name| (name.to_string(), id))
            })
            .collect();
        found.sort();
        found.dedup();
        found
            .into_iter()
            .map(|(name, id)| {
                let keys = self.demo_keys(id);
                let value = self.current(id);
                let declared = self.declared.iter().find(|(a, _)| *a == id);
                let links = self.targets.get(&id).map_or(0, |t| t.len() as u32);
                let texts = self.texts.get(&id);
                let relationship = links > 0 && value.is_none() && declared.is_none()
                    || declared.is_some_and(|(_, t)| t == "rel");
                let read = ValueType::parse(declared.map_or("double", |(_, t)| t.as_str()));
                PropertyInfo {
                    path: id,
                    name,
                    type_name: if relationship {
                        "rel".to_string()
                    } else {
                        declared.map_or_else(|| "double".to_string(), |(_, t)| t.clone())
                    },
                    value: match self.numbers(id) {
                        Some(all) if read.array => {
                            format!("[{} values]", all.len() / read.stride.max(1))
                        }
                        _ if texts.is_some() => texts.map_or(String::new(), |t| t.join(", ")),
                        // A tuple prints as the stage prints one.
                        Some(tuple) if tuple.len() > 1 => {
                            let parts: Vec<String> = tuple.iter().map(|v| format!("{v}")).collect();
                            format!("({})", parts.join(", "))
                        }
                        _ => value.map(|v| format!("{v}")).unwrap_or_default(),
                    },
                    source: match (value, keys.is_empty()) {
                        (None, _) if texts.is_some() => ValueSource::Default,
                        (None, _) => ValueSource::None,
                        (Some(_), true) => ValueSource::Default,
                        (Some(_), false) => ValueSource::Samples,
                    },
                    relationship,
                    custom: false,
                    authored: true,
                    links,
                    components: match self.numbers(id).map_or(1, Vec::len) {
                        _ if relationship || read.array || texts.is_some() => 0,
                        many if many <= 4 => many as u32,
                        _ => 0,
                    },
                }
            })
            .collect()
    }

    fn property_links(&mut self, property: PathId) -> Vec<PathId> {
        self.targets.get(&property).cloned().unwrap_or_default()
    }

    fn value_info(&mut self, attribute: PathId) -> Option<ValueInfo> {
        let (_, name) = self.declared.iter().find(|(id, _)| *id == attribute)?;
        let read = ValueType::parse(name);
        let numbers = self.numbers(attribute).map_or(0, Vec::len);
        let limits = self.limits.get(&attribute);
        Some(ValueInfo {
            stride: read.stride as u32,
            length: match self.texts.get(&attribute) {
                Some(texts) => texts.len() as u32,
                None => (numbers / read.stride.max(1)) as u32,
            },
            array: read.array,
            low: limits.map(|l| l.0),
            high: limits.map(|l| l.1),
            strict: self.strict.contains(&attribute),
        })
    }

    fn value_texts(&mut self, attribute: PathId) -> Option<Vec<String>> {
        self.texts.get(&attribute).cloned()
    }

    fn value_choices(&mut self, attribute: PathId) -> Vec<String> {
        self.choices.get(&attribute).cloned().unwrap_or_default()
    }

    fn value_triples(&mut self, attribute: PathId) -> Option<Vec<f32>> {
        let (_, name) = self.declared.iter().find(|(id, _)| *id == attribute)?;
        let read = ValueType::parse(name);
        if !read.array || read.stride != 3 {
            return None;
        }
        Some(self.numbers(attribute)?.iter().map(|v| *v as f32).collect())
    }

    fn prim_world(&mut self, prim: PathId, held: &[(PathId, Vec<f64>)]) -> Option<Matrix4> {
        // The null stage's prims have one op between them: a translate.
        let path = self.path_text(prim).ok()?;
        let op = self.ids.get(&format!("{path}.xformOp:translate"));
        let at = op.and_then(|op| {
            held.iter()
                .find(|(id, _)| id == op)
                .map(|(_, v)| v.clone())
                .or_else(|| self.numbers(*op).cloned())
        });
        Some(match at.as_deref() {
            Some([x, y, z]) => math::translate([*x, *y, *z]),
            _ => IDENTITY,
        })
    }

    fn drawn_meshes(&mut self) -> Vec<PathId> {
        self.solids.iter().map(|(mesh, _)| *mesh).collect()
    }

    fn placed_prims(&mut self, prim: PathId) -> Vec<PathId> {
        let Ok(root) = self.path_text(prim) else {
            return Vec::new();
        };
        self.drawn_meshes()
            .into_iter()
            .filter(|mesh| {
                self.path_text(*mesh).is_ok_and(|path| {
                    path.strip_prefix(&root)
                        .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
                })
            })
            .collect()
    }

    fn prim_types(&mut self) -> Vec<String> {
        ["Scope", "Xform", "RigExecControl", "RigExecJoint"]
            .iter()
            .map(|t| t.to_string())
            .collect()
    }

    fn arcs(&mut self, prim: PathId) -> Vec<CompositionArc> {
        let tree = self.layer_tree();
        let mut out: Vec<CompositionArc> = self
            .arcs
            .iter()
            .filter(|(p, a)| *p == prim && tree.get(a.layer).is_some_and(|l| l.active()))
            .map(|(_, a)| a.clone())
            .collect();
        out.sort_by_key(|a| {
            let kind = ArcKind::ALL.iter().position(|k| *k == a.kind);
            (a.layer, kind, arm_order(a.arm), a.index)
        });
        out
    }

    fn arc_targets(&mut self, asset: &str, class_only: bool) -> Result<Vec<String>> {
        let asset = asset.trim();
        if asset == "./body.usda" {
            return Ok(vec!["/Body".into(), "/Body/Geom".into()]);
        }
        if !asset.is_empty() {
            return Err(Error::new(
                Status::NotFound,
                format!(
                    "{asset} does not resolve from {}",
                    DEMO_LAYERS[self.edit_target as usize].0
                ),
            ));
        }
        let mut paths: Vec<String> = self
            .paths
            .iter()
            .filter(|p| !p.contains('.'))
            .filter(|p| {
                !class_only
                    || p.rsplit('/')
                        .next()
                        .is_some_and(|n| n.starts_with("_class"))
            })
            .cloned()
            .collect();
        if class_only && !paths.iter().any(|p| p == "/Rig/_class_Ctrl") {
            paths.push("/Rig/_class_Ctrl".into());
        }
        paths.sort();
        paths.dedup();
        Ok(paths)
    }

    fn deformers(&mut self) -> Vec<Deformer> {
        self.deformers
            .iter()
            .map(|d| match self.deformer_toggles.get(&d.mover) {
                Some(&enabled) => Deformer {
                    enabled,
                    toggled: true,
                    ..d.clone()
                },
                None => d.clone(),
            })
            .collect()
    }

    fn set_deformers_enabled(&mut self, toggles: &[(PathId, bool)]) -> Result<()> {
        if let Some((mover, _)) = toggles
            .iter()
            .find(|(m, _)| !self.deformers.iter().any(|d| d.mover == *m))
        {
            return Err(Error::new(
                Status::NotFound,
                format!(
                    "{} is not a deformer",
                    self.path_text(*mover).unwrap_or_default()
                ),
            ));
        }
        self.deformer_toggles.extend(toggles.iter().copied());
        // The meshes deform differently, so every cached frame goes stale.
        self.pending = true;
        self.invalidate();
        Ok(())
    }

    fn reset_deformers(&mut self) -> Result<()> {
        if !self.deformer_toggles.is_empty() {
            self.deformer_toggles.clear();
            self.pending = true;
            self.invalidate();
        }
        Ok(())
    }

    fn space_switches(&mut self) -> Vec<SpaceSwitch> {
        vec![self.space_switch.clone()]
    }

    fn touch_regions(&mut self) -> Vec<TouchRegion> {
        self.touch_regions.clone()
    }

    fn bounds(&mut self) -> Option<(math::Vec3, math::Vec3)> {
        self.drawn
    }

    fn guide_lines(&mut self) -> Vec<GuideLine> {
        let _ = self.guides_built_by.set(std::thread::current().id());
        let _ = self.opened_at.set(self.timed.then_some(self.time));
        // Each control a circle five across in its XZ plane.
        self.movers
            .iter()
            .filter(|m| m.role == RigRole::Control)
            .map(|m| GuideLine {
                control: m.prim,
                colour: Rgba::new(1.0, 0.85, 0.2, 1.0),
                points: (0..=16)
                    .map(|i| {
                        let a = i as f64 / 16.0 * std::f64::consts::TAU;
                        [2.5 * a.cos(), 0.0, 2.5 * a.sin()]
                    })
                    .collect(),
            })
            .collect()
    }

    fn touch_meshes(&mut self) -> Vec<TouchMesh> {
        let boxes = self.touch_boxes();
        if boxes.is_empty() {
            return Vec::new();
        }
        let mut lo = [f64::MAX; 3];
        let mut hi = [f64::MIN; 3];
        for (c, _) in &boxes {
            for k in 0..3 {
                lo[k] = lo[k].min(c[k] - TOUCH_HALF);
                hi[k] = hi[k].max(c[k] + TOUCH_HALF);
            }
        }
        vec![TouchMesh {
            mesh: self.touch_mesh,
            lo,
            hi,
        }]
    }

    fn touch_cast(&mut self, origin: math::Vec3, direction: math::Vec3) -> Option<TouchHit> {
        let length = math::length(direction);
        if length <= 0.0 {
            return None;
        }
        let d = math::scaled(direction, 1.0 / length);
        let mut best: Option<TouchHit> = None;
        for (c, region) in self.touch_boxes() {
            // Slabs: the ray is inside the box between the latest entry
            // and the earliest exit.
            let (mut near, mut far) = (f64::MIN, f64::MAX);
            for k in 0..3 {
                let (lo, hi) = (c[k] - TOUCH_HALF, c[k] + TOUCH_HALF);
                if d[k].abs() < 1e-12 {
                    if origin[k] < lo || origin[k] > hi {
                        near = f64::MAX;
                    }
                    continue;
                }
                let (a, b) = ((lo - origin[k]) / d[k], (hi - origin[k]) / d[k]);
                near = near.max(a.min(b));
                far = far.min(a.max(b));
            }
            if near > far || far < 0.0 {
                continue;
            }
            let t = if near >= 0.0 { near } else { far };
            let nearer = match best {
                Some(b) => t < b.distance,
                None => true,
            };
            if nearer {
                best = Some(TouchHit {
                    mesh: self.touch_mesh,
                    region,
                    distance: t,
                });
            }
        }
        best
    }

    fn mesh_cast(&mut self, _origin: math::Vec3, _direction: math::Vec3) -> Option<MeshHit> {
        self.mesh_under.lock().ok().and_then(|under| *under)
    }

    fn sculpt_open(&mut self, target: &SculptTarget) -> Result<Box<dyn Sculpt>> {
        self.take_in_hand(target)
            .map(|sculpt| Box::new(sculpt) as Box<dyn Sculpt>)
    }

    fn sculpt_sync(&mut self, sculpt: &mut dyn Sculpt) -> Result<SculptNews> {
        let Some(own) = sculpt.as_any().downcast_mut::<NullSculpt>() else {
            return Err(Error::new(Status::InvalidArgument, "not this scene's"));
        };
        if own.stroking() {
            return Err(Error::new(Status::Pending, "a stroke is under way"));
        }
        let fresh = self.take_in_hand(&own.target)?;
        if fresh.pose != own.pose {
            return Err(Error::new(Status::NotFound, "the rig is in another pose"));
        }
        if fresh.topology != own.topology || fresh.places.len() != own.places.len() {
            return Err(Error::new(Status::NotFound, "the mesh has other faces"));
        }
        let moved = fresh.places != own.places || fresh.at != own.at;
        let values = fresh.field != own.field || own.field.is_empty() && moved;
        own.take(fresh);
        Ok(SculptNews { moved, values })
    }

    fn sculpt_result(&mut self) -> Option<SculptResult> {
        self.sculpted.clone()
    }

    fn shapes_off(&mut self, shapes: &[PathId]) -> Result<Vec<(PathId, Vec<f64>)>> {
        if self.compiling {
            return Err(Error::new(Status::Pending, "the rig is being compiled"));
        }
        let movers: Vec<PathId> = self.deformers.iter().map(|d| d.mover).collect();
        let all: Vec<Shape> = movers.iter().flat_map(|m| self.shapes(*m)).collect();
        let off = (all.iter()).filter(|s| s.on && shapes.contains(&s.prim));
        Ok(off.map(|s| (s.weight_attr, vec![0.0])).collect())
    }

    fn shape_movers(&mut self, mesh: PathId) -> Vec<PathId> {
        self.deformers
            .iter()
            .filter(|d| d.mesh == mesh && d.type_name == "RigExecBlendShapeMover")
            .map(|d| d.mover)
            .collect()
    }

    /// It has nothing to compile, and says whether it was asked to.
    fn shapes_ahead(&mut self, mesh: PathId) -> Option<Box<dyn FnOnce() + Send>> {
        let ready = self.shapes_ready.clone();
        if self.shape_mover(mesh).is_none() || ready.load(Ordering::Relaxed) {
            return None;
        }
        Some(Box::new(move || ready.store(true, Ordering::Relaxed)))
    }

    /// It takes three calls.
    fn shapes_copy(&mut self, of: Option<PathId>, _milliseconds: f64) -> ShapesCopy {
        let shaped = |d: &&Deformer| of == Some(d.mesh) || of == Some(d.mover);
        let movers = self.deformers.iter().filter(shaped);
        if !(movers.into_iter()).any(|d| d.type_name == "RigExecBlendShapeMover") {
            return ShapesCopy::None;
        }
        self.copied += 1;
        if self.copied < 3 {
            ShapesCopy::Coming
        } else {
            ShapesCopy::Made
        }
    }

    fn shapes_ready(&mut self) -> bool {
        !self.listing.load(Ordering::Relaxed)
    }

    fn shapes_done(&mut self) -> Option<Box<dyn FnOnce() + Send>> {
        let ready = self.shapes_ready.clone();
        (ready.load(Ordering::Relaxed)).then(|| -> Box<dyn FnOnce() + Send> {
            Box::new(move || ready.store(false, Ordering::Relaxed))
        })
    }

    /// The demo's: each has one sample, and is all on where nothing says
    /// otherwise. What a stroke gives one shows in a mesh in hand alone.
    fn shapes(&mut self, mover: PathId) -> Vec<Shape> {
        let inputs = self.path_text(mover).unwrap_or_default() + ".rigExec:blendInputs";
        let inputs = self.intern(&inputs);
        let shapes = self.targets.get(&inputs).cloned().unwrap_or_default();
        let mut found = Vec::new();
        for prim in shapes {
            let path = self.path_text(prim).unwrap_or_default();
            let demo = self.demo_shape(prim);
            let holds = |d: &&DemoInterpolator| d.poses.iter().any(|p| Some(p.pose) == demo.driver);
            found.push(Shape {
                interpolator: (self.interpolators.iter().find(holds)).map(|d| d.interpolator),
                partner: None,
                on: !demo.off,
                prim,
                name: path.rsplit('/').next().unwrap_or_default().into(),
                weight: self.shape_weight(prim),
                weight_attr: self.intern(&format!("{path}.inputs:weight")),
                driver: demo.driver,
                combined: demo.combined,
                samples: (demo.samples.into_iter())
                    .map(|(prim, activation)| ShapeSample { prim, activation })
                    .collect(),
            });
        }
        pair_up(&mut found);
        found
    }

    fn shape_result(&mut self) -> Option<ShapeResult> {
        self.shaped.clone()
    }

    fn skin_result(&mut self) -> Option<SkinResult> {
        self.skinned.clone()
    }

    fn skin_clip(&mut self, mover: PathId, influences: &[u32]) -> Option<SkinClip> {
        let of: Option<Vec<Vec<f32>>> = (influences.iter())
            .map(|i| self.skin_weights(mover, *i))
            .collect();
        let of = of.filter(|of| !of.is_empty())?;
        let held = |p: &u32| of.iter().any(|of| of[*p as usize] > 0.0);
        let points: Vec<u32> = (0..DEMO_POINTS as u32).filter(held).collect();
        let row = |p: &u32| of.iter().map(|of| of[*p as usize]).collect::<Vec<f32>>();
        Some(SkinClip {
            influences: influences.to_vec(),
            point_count: DEMO_POINTS as u32,
            weights: points.iter().flat_map(row).collect(),
            points,
        })
    }

    fn shape_deltas(&mut self, sample: PathId) -> Option<ShapeDeltas> {
        let moves = self.shape_moves.get(&sample).cloned().unwrap_or_default();
        let mut moves: Vec<_> = moves.into_iter().collect();
        moves.sort_by_key(|(point, _)| *point);
        let (points, offsets) = moves.into_iter().unzip();
        Some(ShapeDeltas { points, offsets })
    }

    fn pose_weights(&mut self, pose: PathId) -> Result<Vec<f32>> {
        self.pose_goal(pose, 0.0)?;
        let places = self.interpolators.iter().find_map(|demo| {
            let at = demo.poses.iter().position(|p| p.pose == pose)?;
            Some(at as f32)
        });
        let at = places.unwrap_or(1.0);
        let step = |i: usize| i as f32 / (POSE_STEPS - 1) as f32;
        Ok((0..POSE_STEPS)
            .map(|i| (1.0 - (at * step(i) - at).abs()).max(0.0))
            .collect())
    }

    /// The demo's poses go by one control, which is all the way there at the
    /// last of them.
    fn pose_goal(&mut self, pose: PathId, amount: f64) -> Result<PoseGoal> {
        let found = self.interpolators.iter().find_map(|demo| {
            let at = demo.poses.iter().position(|p| p.pose == pose)?;
            let far = demo.scale * at as f64 / (demo.poses.len() - 1) as f64;
            Some((demo.avar, far))
        });
        let Some(((control, avar), far)) = found else {
            return Err(Error::new(
                Status::Unavailable,
                "the pose does not say how it is reached",
            ));
        };
        let attribute = self.intern(&format!("{control}.{avar}"));
        Ok(PoseGoal {
            values: vec![(attribute, far * amount)],
            refused: Vec::new(),
            weight: 1.0,
            recorded_weight: 1.0,
        })
    }

    fn firing(&mut self, mesh: PathId, points: &[u32]) -> Vec<FiringShape> {
        let shapes = match self.shape_mover(mesh) {
            Some(mover) => self.shapes(mover),
            None => Vec::new(),
        };
        let moves = &self.shape_moves;
        let mut firing: Vec<FiringShape> = shapes
            .iter()
            .filter(|shape| shape.weight > 0.0)
            .filter_map(|shape| {
                let of = moves.get(&shape.samples[0].prim);
                let far = of
                    .into_iter()
                    .flatten()
                    .filter(|(i, _)| points.is_empty() || points.contains(i))
                    .map(|(_, by)| shape.weight * by.iter().map(|v| v * v).sum::<f32>().sqrt());
                let offset = far.fold(0.0, f32::max);
                (points.is_empty() || offset > 0.0).then_some(FiringShape {
                    shape: shape.prim,
                    weight: shape.weight,
                    pose: shape.driver,
                    offset,
                })
            })
            .collect();
        firing.sort_by(|a, b| b.weight.total_cmp(&a.weight));
        firing
    }

    fn weight_tree(&mut self, mover: PathId) -> Vec<WeightNode> {
        let root = self
            .deformers
            .iter()
            .find(|d| d.mover == mover)
            .map(|d| d.weight)
            .filter(|w| w.is_valid());
        let mut out = Vec::new();
        let mut open: Vec<(PathId, Option<usize>, u32)> =
            root.map(|r| (r, None, 0)).into_iter().collect();
        while let Some((prim, parent, depth)) = open.pop() {
            let Some(node) = self.weight(prim) else {
                continue;
            };
            let volume = matches!(
                node.kind,
                WeightKind::Sphere | WeightKind::Plane | WeightKind::Curve
            );
            let index = out.len();
            out.push(WeightNode {
                prim,
                parent,
                depth,
                kind: node.kind,
                type_name: format!("RigExec{:?}Weight", node.kind),
                mode: node.mode.clone(),
                display: "heatmap".into(),
                editable: true,
                volume,
                strength_plain: volume || node.kind == WeightKind::Combine,
                falloff_plain: volume,
                own_field: node.kind == WeightKind::Static,
                strength: node.strength,
                invert: node.invert,
                falloff_min: node.falloff.0,
                falloff_max: node.falloff.1,
                shape: [1.0; 3],
                value_count: node.values.len() as u32,
            });
            for input in node.inputs.iter().rev() {
                open.push((*input, Some(index), depth + 1));
            }
        }
        out
    }

    fn weight_field(&mut self, mover: PathId, node: Option<PathId>) -> Option<Vec<f32>> {
        let deformer = self.deformers.iter().find(|d| d.mover == mover)?;
        match node {
            None => Some(self.weight_values(deformer.weight)),
            Some(node) => self
                .weight(node)
                .filter(|w| w.kind == WeightKind::Static)
                .map(|w| w.values.clone()),
        }
    }

    fn points_along(
        &mut self,
        _mesh: PathId,
        _face: u32,
        center: math::Vec3,
        radius: f64,
    ) -> SurfaceReach {
        // The demo mesh is a ribbon along x: its surface is that line.
        let points = (0..DEMO_POINTS)
            .filter_map(|i| {
                let d = (i as f64 - center[0]).abs();
                (d <= radius).then_some((i as u32, d as f32))
            })
            .collect();
        let across = |x: f64| [[x, -0.5, 0.0], [x, 0.5, 0.0]];
        SurfaceReach {
            points,
            rim: vec![across(center[0] - radius), across(center[0] + radius)],
        }
    }

    fn points_from(
        &mut self,
        _mesh: PathId,
        sources: &[u32],
        radius: f64,
        along_surface: bool,
    ) -> Vec<(u32, f32)> {
        // The demo ribbon is taken to be folded, so a straight line
        // between two of its points is half the way along it.
        let scale = if along_surface { 1.0 } else { 0.5 };
        (0..DEMO_POINTS as u32)
            .filter_map(|i| {
                let d = sources
                    .iter()
                    .map(|s| (f64::from(i) - f64::from(*s)).abs() * scale)
                    .fold(f64::INFINITY, f64::min);
                (d <= radius).then_some((i, d as f32))
            })
            .collect()
    }

    fn mesh_points(&mut self, mesh: PathId) -> Vec<[f32; 3]> {
        if self.solid(mesh).is_some() {
            let world = self.prim_world(mesh, &[]).unwrap_or(IDENTITY);
            let path = self.path_text(mesh).unwrap_or_default();
            let points = self
                .ids
                .get(&format!("{path}.points"))
                .and_then(|id| self.numbers(*id));
            return points.map_or(Vec::new(), |all| {
                all.as_chunks::<3>()
                    .0
                    .iter()
                    .map(|p| math::transform_point(&world, [p[0], p[1], p[2]]).map(|v| v as f32))
                    .collect()
            });
        }
        if !self.is_demo_mesh(mesh) {
            return Vec::new();
        }
        let path = self.path_text(mesh).unwrap_or_default();
        let own = self.ids.get(&format!("{path}.points")).copied();
        let own = own.and_then(|points| self.numbers(points));
        match own {
            Some(own) if own.len() == DEMO_POINTS * 3 => {
                let own = own.as_chunks::<3>().0.iter();
                own.map(|at| at.map(|v| v as f32)).collect()
            }
            _ => (0..DEMO_POINTS).map(|i| [i as f32, 0.0, 0.0]).collect(),
        }
    }

    fn mesh_materials(&mut self, mesh: PathId) -> MeshMaterials {
        let mut bound = self.materials.get(&mesh).cloned().unwrap_or_default();
        for material in &mut bound.materials {
            if let Some([r, g, b]) = self.numbers(material.colour_from).map(Vec::as_slice) {
                material.colour = Some([*r, *g, *b].map(|v| v as f32));
            }
        }
        bound
    }

    fn mesh_st(&mut self, mesh: PathId, name: &str) -> (Vec<[f32; 2]>, bool) {
        let key = (mesh, name.to_string());
        (
            self.coordinates.get(&key).cloned().unwrap_or_default(),
            false,
        )
    }

    fn picture(&self, file: &PictureFile, _most: usize) -> Option<PictureJob> {
        let picture = self.pictures.get(file).cloned();
        Some(Box::new(move || picture))
    }

    fn mesh_topology(&mut self, mesh: PathId) -> Option<MeshTopology> {
        if let Some(topology) = self.solid(mesh) {
            return Some(topology.clone());
        }
        self.is_demo_mesh(mesh).then(|| MeshTopology {
            counts: vec![3; DEMO_FACES],
            indices: (0..DEMO_FACES as u32)
                .flat_map(|f| [f, f + 1, f + 2])
                .collect(),
        })
    }

    fn mesh_ring(
        &mut self,
        mesh: PathId,
        element: SubsetElement,
        indices: &[i32],
        shrink: bool,
    ) -> Vec<i32> {
        match self.mesh_topology(mesh) {
            Some(topology) => demo_ring(&topology, element, indices, shrink),
            None => indices.to_vec(),
        }
    }

    fn mesh_mirror(
        &mut self,
        mesh: PathId,
        element: SubsetElement,
        axis: u32,
        indices: &[i32],
    ) -> (Vec<i32>, usize) {
        if !self.is_demo_mesh(mesh) {
            return (vec![-1; indices.len()], indices.len());
        }
        // The ribbon lies along x, so its plane across x is at its middle
        // and every point is its own image across y or z.
        let point = |p: i32| -> i32 {
            let lone = u32::try_from(p).map_or(true, |p| self.unmirrored.contains(&p));
            match (lone || p >= DEMO_POINTS as i32, axis) {
                (true, _) => -1,
                (false, 0) => DEMO_POINTS as i32 - 1 - p,
                (false, _) => p,
            }
        };
        let images: Vec<i32> = match element {
            SubsetElement::Point => indices.iter().map(|p| point(*p)).collect(),
            SubsetElement::Face => indices
                .iter()
                .map(|f| {
                    // Face f is points f to f + 2: its image is the face
                    // that starts at the image of the last of them.
                    let corners = [point(*f), point(*f + 1), point(*f + 2)];
                    let first = corners.into_iter().min().unwrap_or(-1);
                    let whole = *f >= 0 && (*f as usize) < DEMO_FACES && first >= 0;
                    if whole {
                        first
                    } else {
                        -1
                    }
                })
                .collect(),
            SubsetElement::Edge => indices
                .chunks(2)
                .flat_map(|edge| {
                    let (a, b) = (point(edge[0]), point(*edge.get(1).unwrap_or(&-1)));
                    if a < 0 || b < 0 {
                        [-1, -1]
                    } else {
                        [a.min(b), a.max(b)]
                    }
                })
                .collect(),
            SubsetElement::Other => vec![-1; indices.len()],
        };
        let step = if element == SubsetElement::Edge { 2 } else { 1 };
        let unmatched = images.iter().step_by(step).filter(|i| **i < 0).count();
        (images, unmatched)
    }

    fn heat_layer(&mut self, mesh: PathId, per_face: bool) -> Option<(String, u32, u32)> {
        let colors = if per_face { DEMO_FACES } else { DEMO_POINTS };
        mesh.is_valid()
            .then(|| ("#usda 1.0\n".to_string(), DEMO_POINTS as u32, colors as u32))
    }

    fn subsets(&mut self, mesh: PathId) -> Vec<Subset> {
        let Ok(mesh_path) = self.path_text(mesh) else {
            return Vec::new();
        };
        let mine: Vec<DemoSubset> = self
            .subsets
            .iter()
            .filter(|s| s.mesh == mesh)
            .cloned()
            .collect();
        mine.iter()
            .map(|subset| {
                let family_type = self.family_type(mesh, &subset.family);
                Subset {
                    prim: self.intern(&format!("{mesh_path}/{}", subset.name)),
                    name: subset.name.clone(),
                    element: subset.element,
                    family: subset.family.clone(),
                    problem: demo_family_problem(subset, &mine, &family_type),
                    family_type,
                    index_count: subset.indices.len() as u32,
                }
            })
            .collect()
    }

    fn subset_indices(&mut self, subset: PathId) -> Vec<i32> {
        let Ok(path) = self.path_text(subset) else {
            return Vec::new();
        };
        let Some((mesh, name)) = path.rsplit_once('/') else {
            return Vec::new();
        };
        let mesh = self.intern(mesh);
        self.subsets
            .iter()
            .find(|s| s.mesh == mesh && s.name == name)
            .map(|s| s.indices.clone())
            .unwrap_or_default()
    }

    fn skin_influences(&mut self, mover: PathId) -> Vec<PathId> {
        let skin = self
            .deformers
            .iter()
            .any(|d| d.mover == mover && d.type_name == "RigExecSkinMover");
        if !skin {
            return Vec::new();
        }
        ["/Rig/Joints/Hip", "/Rig/Joints/Chest", "/Rig/Joints/Head"]
            .iter()
            .map(|path| self.intern(path))
            .collect()
    }

    fn skin_weights(&mut self, mover: PathId, influence: u32) -> Option<Vec<f32>> {
        if influence as usize >= self.skin_influences(mover).len() {
            return None;
        }
        let skin = self.skin(mover);
        Some(
            (0..DEMO_POINTS)
                .map(|point| {
                    (0..skin.size)
                        .map(|k| point * skin.size + k)
                        .filter(|slot| skin.indices[*slot] == influence)
                        .map(|slot| skin.weights[slot])
                        .fold(0.0, |sum, weight| sum + weight)
                })
                .collect(),
        )
    }

    fn skin_totals(&mut self, mover: PathId) -> Option<Vec<f32>> {
        if self.skin_influences(mover).is_empty() {
            return None;
        }
        let skin = self.skin(mover);
        Some(
            skin.weights
                .chunks(skin.size)
                .map(|row| row.iter().fold(0.0, |sum, weight| sum + weight))
                .collect(),
        )
    }

    fn skin_layout(&mut self, mover: PathId) -> Option<SkinLayout> {
        let influences = self.skin_influences(mover).len() as u32;
        let skin = self.skin(mover);
        Some(SkinLayout {
            element_size: skin.size as u32,
            point_count: if influences > 0 {
                DEMO_POINTS as u32
            } else {
                0
            },
            influence_count: influences,
            editable: influences > 0,
        })
    }

    fn operator_types(&mut self) -> Vec<OperatorType> {
        // Family, waits for wiring, shapes, joint weights.
        [
            ("RigExecLatticeMover", "Lattice", "", true, false, false),
            ("RigExecWireMover", "Wire", "", true, false, false),
            ("RigExecMatrixMover", "Matrix", "Bind", true, false, false),
            ("RigExecSkinMover", "Skin", "Bind", true, false, true),
            (
                "RigExecDeltaMushMover",
                "Delta Mush",
                "Relax",
                false,
                false,
                false,
            ),
            ("RigExecSmoothMover", "Smooth", "Relax", false, false, false),
            (
                "RigExecBlendShapeMover",
                "Blend Shape",
                "Shape",
                false,
                true,
                false,
            ),
        ]
        .iter()
        .map(
            |(type_name, name, family, needs_wiring, shapes, joints)| OperatorType {
                type_name: type_name.to_string(),
                name: name.to_string(),
                family: family.to_string(),
                needs_wiring: *needs_wiring,
                caps: OperatorCaps {
                    offered: !family.is_empty(),
                    takes_weight: true,
                    has_shapes: *shapes,
                    has_firing_poses: *shapes,
                    has_joint_weights: *joints,
                },
            },
        )
        .collect()
    }

    fn touch_faces(&mut self, region: PathId) -> Vec<TouchFace> {
        let Some(c) = self.touch_box_of(region) else {
            return Vec::new();
        };
        let mut faces = Vec::new();
        for k in 0..3 {
            for sign in [-1.0, 1.0] {
                let mut normal = [0.0; 3];
                normal[k] = sign;
                faces.push(TouchFace {
                    center: math::add(c, math::scaled(normal, TOUCH_HALF)),
                    normal,
                });
            }
        }
        faces
    }

    fn touch_polygons(&mut self, region: PathId) -> Vec<Vec<math::Vec3>> {
        let Some(c) = self.touch_box_of(region) else {
            return Vec::new();
        };
        let mut faces = Vec::new();
        for k in 0..3 {
            let (u, v) = ((k + 1) % 3, (k + 2) % 3);
            for sign in [-1.0, 1.0] {
                // Wound so the normal points out of the box.
                let corners = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)];
                let mut face: Vec<math::Vec3> = corners
                    .iter()
                    .map(|(a, b)| {
                        let mut p = c;
                        p[k] += sign * TOUCH_HALF;
                        p[u] += a * TOUCH_HALF;
                        p[v] += b * TOUCH_HALF;
                        p
                    })
                    .collect();
                if sign < 0.0 {
                    face.reverse();
                }
                faces.push(face);
            }
        }
        faces
    }

    fn touch_outline(&mut self, region: PathId) -> Vec<(math::Vec3, math::Vec3)> {
        let Some(c) = self.touch_box_of(region) else {
            return Vec::new();
        };
        let corner = |i: usize| {
            let mut p = c;
            for (k, v) in p.iter_mut().enumerate() {
                *v += if i & (1 << k) != 0 {
                    TOUCH_HALF
                } else {
                    -TOUCH_HALF
                };
            }
            p
        };
        let mut edges = Vec::new();
        for i in 0..8 {
            for k in 0..3 {
                if i & (1 << k) == 0 {
                    edges.push((corner(i), corner(i | (1 << k))));
                }
            }
        }
        edges
    }

    fn anim_layers(&mut self) -> Vec<AnimLayer> {
        let stack = self.path_id("/Rig/AnimLayers").unwrap_or(PathId::INVALID);
        let active = self.anim_active_index().map(|i| self.anim_layers[i].layer);
        let mut layers = Vec::new();
        for demo in &self.anim_layers {
            let setting = |name: &str| self.anim_setting(demo.layer, name).unwrap_or(0.0);
            let keyed = self
                .path_text(demo.layer)
                .ok()
                .and_then(|p| self.ids.get(&format!("{p}.rigExec:influence")).copied())
                .is_some_and(|id| {
                    self.values
                        .keys()
                        .any(|(a, t)| *a == id && !f64::from_bits(*t).is_nan())
                });
            layers.push(AnimLayer {
                layer: demo.layer,
                stack,
                rig: self.rig,
                influence: setting("influence"),
                keyed,
                color: demo.color,
                blend: demo.blend,
                movers: demo.movers.len() as u32,
                mute: setting("mute") != 0.0,
                solo: setting("solo") != 0.0,
                lock: setting("lock") != 0.0,
                active: Some(demo.layer) == active,
            });
        }
        layers
    }

    fn display_name(&self, prim: PathId) -> String {
        if let Some(name) = self
            .anim_layers
            .iter()
            .find(|l| l.layer == prim)
            .and_then(|l| l.name.clone())
        {
            return name;
        }
        let path = self.path_text(prim).unwrap_or_default();
        path.rsplit('/').next().unwrap_or_default().to_string()
    }

    fn anim_layer_movers(&mut self, layer: PathId) -> Vec<PathId> {
        self.anim_layers
            .iter()
            .find(|l| l.layer == layer)
            .map(|l| l.movers.clone())
            .unwrap_or_default()
    }

    fn pose_interpolators(&mut self) -> Vec<PoseInterpolator> {
        let mut list: Vec<PoseInterpolator> = self
            .interpolators
            .iter()
            .map(|d| PoseInterpolator {
                interpolator: d.interpolator,
                rig: self.rig,
                driver: d.driver,
                poses: d.poses.len() as u32,
                enabled: self.enabled(d.interpolator),
            })
            .collect();
        list.sort_by_key(|i| self.path_text(i.interpolator).unwrap_or_default());
        list
    }

    fn interpolator_poses(&mut self, interpolator: PathId) -> Vec<Pose> {
        let _ = self.poses_read_by.set(std::thread::current().id());
        let Some(demo) = self
            .interpolators
            .iter()
            .find(|d| d.interpolator == interpolator)
        else {
            return Vec::new();
        };
        let mut poses: Vec<Pose> = demo
            .poses
            .iter()
            .map(|p| Pose {
                enabled: self.enabled(p.pose),
                ..p.clone()
            })
            .collect();
        poses.sort_by_key(|p| (!p.neutral, self.path_text(p.pose).unwrap_or_default()));
        poses
    }

    fn pose_readers(&mut self, interpolator: PathId) -> Vec<PoseReader> {
        let order: Vec<PathId> = self
            .interpolator_poses(interpolator)
            .iter()
            .map(|p| p.pose)
            .collect();
        let Some(demo) = self
            .interpolators
            .iter()
            .find(|d| d.interpolator == interpolator)
        else {
            return Vec::new();
        };
        order
            .iter()
            .filter_map(|pose| demo.readers.iter().find(|r| r.pose == *pose))
            .map(|r| PoseReader {
                enabled: self.enabled(r.pose),
                ..r.clone()
            })
            .collect()
    }

    fn exec_stack(&mut self, rig: PathId) -> Vec<ExecOp> {
        if rig != self.rig {
            return Vec::new();
        }
        self.exec
            .iter()
            .map(|op| ExecOp {
                enabled: self.enabled(op.prim),
                ..op.clone()
            })
            .collect()
    }

    fn profile(&mut self, rig: PathId, samples: u32) -> Result<ProfileReport> {
        if rig != self.rig {
            return Err(Error::new(Status::NotFound, "profile: not a rig root"));
        }
        let samples = if samples == 0 { 30 } else { samples.min(500) };
        // A fixed demo measurement: the demo stack's movers, slowest first,
        // with a disabled deformer costing nothing because it does not run.
        let demo = [
            ("Skin /Rig/Movers/BodySkin", "geometry", 0.62, 0.9),
            ("BlendShape /Rig/Movers/ElbowBulge", "geometry", 0.31, 0.4),
            ("Solve /Rig/Arm_L/ik", "solver", 0.12, 0.2),
            ("/Rig/Movers/WristAim", "constraint", 0.04, 0.06),
            ("/Rig/Movers/ClampBlend", "property", 0.01, 0.02),
            ("SpaceRaw spaces:parent", "provider", 0.004, 0.01),
        ];
        let mut ops = Vec::new();
        for (label, domain, mean_ms, max_ms) in demo {
            let prim = label
                .split_whitespace()
                .find(|w| w.starts_with('/'))
                .map(|path| self.intern(path));
            if prim.is_some_and(|p| !self.enabled(p)) {
                continue;
            }
            ops.push(ProfileOp {
                prim,
                label: label.to_string(),
                domain: domain.to_string(),
                runs: samples,
                mean_ms,
                max_ms,
            });
        }
        let scrub: f64 = ops.iter().map(|op| op.mean_ms).sum();
        let scope = |name: &str, category: &str, count: u64, total_ms: f64| ProfileScope {
            name: name.to_string(),
            category: category.to_string(),
            count,
            total_ms,
            max_ms: total_ms / count.max(1) as f64 * 1.5,
        };
        let n = u64::from(samples);
        let per = f64::from(samples);
        self.profile_serial += 1;
        let report = ProfileReport {
            rig,
            serial: self.profile_serial,
            samples,
            op_count: 14,
            longest_path: 6,
            cluster_count: 2,
            thread_count: 1,
            replay: ovrig_types::Timing {
                best_ms: 0.05,
                median_ms: 0.06,
                worst_ms: 0.09,
            },
            scrub: ovrig_types::Timing {
                best_ms: scrub * 0.9,
                median_ms: scrub * 1.1,
                worst_ms: scrub * 1.8,
            },
            scopes: vec![
                scope("Evaluate", "evaluate", 2 * n, (0.06 + scrub * 1.1) * per),
                scope("Evaluate.Run", "evaluate", 2 * n, scrub * 1.05 * per),
                scope("Baked", "baked", n, scrub * per),
                scope("BakedRegion", "baked", n, scrub * 0.8 * per),
            ],
            ops,
        };
        self.profiles.insert(rig, report.clone());
        Ok(report)
    }

    fn last_profile(&self, rig: PathId) -> Option<&ProfileReport> {
        self.profiles.get(&rig)
    }

    fn write_profile_trace(&mut self, rig: PathId, path: &str) -> Result<()> {
        let Some(report) = self.profiles.get(&rig) else {
            return Err(Error::new(
                Status::NotFound,
                "write_profile_trace: not measured",
            ));
        };
        let events: Vec<String> = report
            .scopes
            .iter()
            .map(|s| {
                format!(
                    "{{\"name\":\"{}\",\"cat\":\"{}\",\"ph\":\"X\",\"ts\":0,\"dur\":{},\"pid\":0,\"tid\":0}}",
                    s.name,
                    s.category,
                    (s.total_ms * 1000.0) as u64
                )
            })
            .collect();
        let text = format!("{{\"traceEvents\":[{}]}}\n", events.join(","));
        std::fs::write(path, text)
            .map_err(|e| Error::new(Status::Error, format!("write_profile_trace: {e}")))
    }

    fn published_values(&mut self, property: PathId) -> Option<Vec<f64>> {
        self.pose_now();
        if let Some(values) = self.published.get(&property) {
            return Some(values.clone());
        }
        if let Some(weight) = self.demo_weight(property) {
            return Some(vec![weight]);
        }
        let text = self.path_text(property).ok()?;
        let control = self.path_text(self.space_switch.control).ok()?;
        if text == format!("{control}.{}", SpaceSwitch::MATCH_VALUES) {
            let row: Vec<f64> = self
                .space_switch
                .channels
                .iter()
                .map(|id| self.current(*id).unwrap_or(0.0))
                .collect();
            return Some(row.repeat(self.space_switch.labels.len()));
        }
        let prim = self.path_text(self.limb.match_prim).ok()?;
        let channels: &[PathId] = if text == format!("{prim}.{}", Limb::IK_VALUES) {
            &self.limb.ik_channels
        } else if text == format!("{prim}.{}", Limb::FK_VALUES) {
            &self.limb.fk_channels
        } else {
            return None;
        };
        // The last two are the stretch scales, which rest at one.
        let last = channels.len() - 2;
        Some(
            channels
                .iter()
                .enumerate()
                .map(|(i, id)| {
                    let rest = if i >= last { 1.0 } else { 0.0 };
                    self.current(*id).unwrap_or(rest)
                })
                .collect(),
        )
    }
}

impl NullScene {
    fn move_child(&mut self, prim: PathId, beside: Option<PathId>, after: bool) -> Result<()> {
        let path = self.path_text(prim)?;
        let (parent, name) = path
            .rsplit_once('/')
            .ok_or_else(|| Error::new(Status::InvalidArgument, format!("{path} is not a prim")))?;
        let parent_id = (!parent.is_empty()).then(|| self.intern(parent));
        let mut order: Vec<String> = self
            .prim_children(parent_id)
            .into_iter()
            .map(|child| child.name)
            .filter(|n| n != name)
            .collect();
        let at = match beside {
            Some(beside) => {
                let sibling = self.path_text(beside)?;
                let found = sibling
                    .rsplit_once('/')
                    .filter(|(p, _)| *p == parent)
                    .and_then(|(_, n)| order.iter().position(|o| o == n))
                    .ok_or_else(|| {
                        Error::new(
                            Status::InvalidArgument,
                            format!("{sibling} is not a sibling of {path}"),
                        )
                    })?;
                found + usize::from(after)
            }
            None => order.len(),
        };
        order.insert(at, name.to_string());
        self.orders.insert(parent.to_string(), order);
        Ok(())
    }

    fn restore_silently(&mut self, snapshot: Snapshot) {
        self.values = snapshot.values;
        self.value_layers = snapshot.value_layers;
        self.prims = snapshot.prims;
        self.arcs = snapshot.arcs;
        self.targets = snapshot.targets;
        self.declared = snapshot.declared;
        self.texts = snapshot.texts;
        self.inactive = snapshot.inactive;
        self.orders = snapshot.orders;
        self.anim_layers = snapshot.anim_layers;
        self.anim_active = snapshot.anim_active;
        self.deformers = snapshot.deformers;
        self.weights = snapshot.weights;
        self.skins = snapshot.skins;
        self.demo_shapes = snapshot.demo_shapes;
        self.shape_moves = snapshot.shape_moves;
        (self.range.start, self.range.end) = snapshot.range;
    }

    /// A skin's joint weights: what an edit left, or the demo's own, where
    /// the hip holds the low points, the chest the high ones and the head
    /// none.
    fn skin(&self, mover: PathId) -> DemoSkin {
        self.skins.get(&mover).cloned().unwrap_or_else(|| {
            let mut skin = DemoSkin {
                size: 2,
                indices: Vec::new(),
                weights: Vec::new(),
            };
            for i in 0..DEMO_POINTS {
                let chest = i as f32 / (DEMO_POINTS - 1) as f32;
                skin.indices.extend([0, 1]);
                skin.weights.extend([1.0 - chest, chest]);
            }
            skin
        })
    }

    /// Sets one influence's weight on some points, as the native scene
    /// does: a slot with no weight is taken first, and every row grows by
    /// one when a point has none.
    fn edit_skin(
        &mut self,
        mover: PathId,
        influence: u32,
        points: &[(u32, f32)],
        normalise: bool,
    ) -> Result<()> {
        let invalid = |what: &str| Error::new(Status::InvalidArgument, what);
        if influence as usize >= self.skin_influences(mover).len() {
            return Err(invalid("the skin has no such influence"));
        }
        let mut skin = self.skin(mover);
        if points
            .iter()
            .any(|(p, w)| *p as usize >= DEMO_POINTS || !w.is_finite())
        {
            return Err(invalid("not a point of the skin and a weight"));
        }
        let full = |skin: &DemoSkin, point: usize| {
            let row = point * skin.size..(point + 1) * skin.size;
            !row.into_iter()
                .any(|slot| skin.indices[slot] == influence || skin.weights[slot] <= 0.0)
        };
        if points
            .iter()
            .any(|(p, w)| *w > 0.0 && full(&skin, *p as usize))
        {
            let size = skin.size + 1;
            let mut grown = DemoSkin {
                size,
                indices: vec![0; DEMO_POINTS * size],
                weights: vec![0.0; DEMO_POINTS * size],
            };
            for point in 0..DEMO_POINTS {
                for k in 0..skin.size {
                    grown.indices[point * size + k] = skin.indices[point * skin.size + k];
                    grown.weights[point * size + k] = skin.weights[point * skin.size + k];
                }
            }
            skin = grown;
        }
        for (point, weight) in points {
            let row = *point as usize * skin.size..(*point as usize + 1) * skin.size;
            let mut value = weight.clamp(0.0, 1.0);
            let others: f32 = row
                .clone()
                .filter(|slot| skin.indices[*slot] != influence)
                .map(|slot| skin.weights[slot])
                .sum();
            if normalise && others > 1e-6 {
                for slot in row.clone() {
                    if skin.indices[slot] != influence {
                        skin.weights[slot] *= (1.0 - value) / others;
                    }
                }
            } else if normalise {
                value = 1.0;
            }
            let slot = row
                .clone()
                .find(|slot| skin.indices[*slot] == influence)
                .or_else(|| {
                    row.clone()
                        .find(|slot| skin.weights[*slot] <= 0.0)
                        .filter(|_| value > 0.0)
                });
            if let Some(slot) = slot {
                skin.indices[slot] = influence;
                skin.weights[slot] = value;
            }
        }
        self.skins.insert(mover, skin);
        Ok(())
    }

    /// A target as the brushes' stand-in has it.
    fn take_in_hand(&mut self, target: &SculptTarget) -> Result<NullSculpt> {
        let none = |what: &str| Error::new(Status::NotFound, what);
        let mesh = match target {
            SculptTarget::Points { mesh, .. } | SculptTarget::Shape { mesh, .. } => *mesh,
            SculptTarget::Weights { mover, .. } | SculptTarget::Influence { mover, .. } => self
                .deformers
                .iter()
                .find(|d| d.mover == *mover)
                .map(|d| d.mesh)
                .ok_or_else(|| none("not a mover of points"))?,
        };
        let path = self.path_text(mesh)?;
        let solid = self.solid(mesh).is_some();
        let there = !solid || self.prims.iter().any(|(p, _)| *p == path);
        let topology = there
            .then(|| self.mesh_topology(mesh))
            .flatten()
            .ok_or_else(|| none("no such mesh"))?;
        let world = self.prim_world(mesh, &[]).unwrap_or(IDENTITY);
        let places: Vec<f32> = if solid {
            let points = self.intern(&format!("{path}.points"));
            self.value_triples(points)
                .ok_or_else(|| none("no points"))?
        } else {
            self.mesh_points(mesh).into_iter().flatten().collect()
        };
        let mut sculpt = NullSculpt::new(
            target.clone(),
            mesh,
            topology,
            places,
            math::translation(&world),
        );
        sculpt.slow = self.slow_sculpt;
        sculpt.refuses = self.refuses.clone();
        if !solid {
            sculpt.under = Some(self.mesh_under.clone());
        }
        match target {
            SculptTarget::Weights { mover, node } => {
                sculpt.field = self
                    .weight_field(*mover, Some(*node))
                    .ok_or_else(|| none("no values to paint"))?;
            }
            SculptTarget::Influence { mover, influences } => {
                let many = self.skin_influences(*mover).len() as u32;
                if influences.is_empty() || influences.iter().any(|i| *i >= many) {
                    return Err(none("no such influence"));
                }
                let skin = self.skin(*mover);
                sculpt.skin = Some(null_sculpt::Table {
                    slots: skin.size,
                    many,
                    influences: skin.indices.iter().map(|i| *i as i32).collect(),
                    weights: skin.weights,
                });
                sculpt.take_influences();
            }
            SculptTarget::Shape { samples, .. } => {
                let mover = self.shape_mover(mesh);
                let shapes = mover.map_or_else(Vec::new, |mover| self.shapes(mover));
                sculpt.base = sculpt.places.clone();
                let mut parts = Vec::new();
                for sample in samples {
                    let holds = |shape: &&Shape| shape.samples.iter().any(|s| s.prim == *sample);
                    let shape = (shapes.iter().find(holds))
                        .ok_or_else(|| none("no blend shape's sample"))?;
                    for (i, by) in self.shape_moves.get(sample).into_iter().flatten() {
                        for (k, by) in by.iter().enumerate() {
                            sculpt.places[*i as usize * 3 + k] += by * shape.weight;
                        }
                    }
                    parts.push(shape.weight);
                    let own = self.shape_moves.get(sample).cloned();
                    sculpt.own.push(own.unwrap_or_default());
                }
                if parts.is_empty() {
                    return Err(none("no blend shape's sample"));
                }
                sculpt.parts = Some(parts);
                let mut held: Vec<_> = self.overrides.clone().into_iter().collect();
                held.sort_by_key(|(attribute, _)| attribute.0);
                sculpt.pose = (self.time, held);
            }
            SculptTarget::Points { .. } => {}
        }
        Ok(sculpt)
    }

    fn demo_shape(&mut self, shape: PathId) -> DemoShape {
        if let Some(demo) = self.demo_shapes.get(&shape) {
            return demo.clone();
        }
        let path = self.path_text(shape).unwrap_or_default();
        let drives = |pose: &&Pose| pose.target == shape;
        DemoShape {
            samples: vec![(self.intern(&format!("{path}/Full")), 1.0)],
            driver: (self.interpolators.iter())
                .find_map(|d| d.poses.iter().find(drives))
                .map(|pose| pose.pose),
            ..DemoShape::default()
        }
    }

    /// All on where nothing says otherwise.
    fn shape_weight(&mut self, shape: PathId) -> f32 {
        let path = self.path_text(shape).unwrap_or_default();
        let attribute = self.intern(&format!("{path}.inputs:weight"));
        let demo = self.demo_shape(shape);
        if demo.off && !self.overrides.contains_key(&attribute) {
            return 0.0;
        }
        if !demo.combined.is_empty() && !self.overrides.contains_key(&attribute) {
            let parts = demo.combined.iter().map(|part| self.shape_weight(*part));
            return match demo.minimum {
                true => parts.fold(1.0, f32::min),
                false => parts.product(),
            };
        }
        let value = self.numbers(attribute).and_then(|v| v.first().copied());
        if let Some(value) = value {
            return value as f32;
        }
        if !self.shapes_follow {
            return 1.0;
        }
        let poses = self.interpolators.iter().flat_map(|d| &d.poses);
        let pose = demo
            .driver
            .and_then(|of| poses.into_iter().find(|p| p.pose == of));
        let weight = pose.map(|p| p.weight);
        weight.and_then(|w| self.demo_weight(w)).unwrap_or(1.0) as f32
    }

    /// Edits the demo's shapes, by the plainest means.
    fn edit_shape(&mut self, edit: &ShapeEdit) -> Result<ShapeResult> {
        let refused = |why: &str| Err(Error::new(Status::InvalidArgument, why));
        let mut result = ShapeResult::default();
        let inputs = |scene: &mut NullScene, mover: PathId| {
            let path = scene.path_text(mover).unwrap_or_default();
            scene.intern(&format!("{path}.rigExec:blendInputs"))
        };
        match edit {
            ShapeEdit::Create { mesh, name, .. } | ShapeEdit::CreateAtPose { mesh, name, .. } => {
                let mover = self.shape_mover(*mesh).ok_or_else(gone)?;
                let at = self.path_text(mover)?;
                let shape = self.intern(&format!("{at}/{name}"));
                let input = inputs(self, mover);
                let list = self.targets.entry(input).or_default();
                if name.is_empty() || list.contains(&shape) {
                    return refused("a shape needs a name of its own");
                }
                list.push(shape);
                let mut demo = self.demo_shape(shape);
                let posed = matches!(edit, ShapeEdit::CreateAtPose { .. });
                if posed {
                    demo.driver = Some(self.intern(&format!("/Rig/Poses/{name}")));
                    result.most_changed = Some(self.intern("/Rig/Poses/Arm_up"));
                    result.largest_change = self.throws_off;
                }
                if let ShapeEdit::Create {
                    shapes, minimum, ..
                } = edit
                {
                    demo.combined.clone_from(shapes);
                    demo.minimum = *minimum;
                }
                result.pose = demo.driver;
                self.demo_shapes.insert(shape, demo);
                let weight = self.intern(&format!("{at}/{name}.inputs:weight"));
                self.values.insert(
                    (weight, time_key(f64::NAN)),
                    vec![f64::from(u8::from(posed))],
                );
                result.prim = Some(shape);
            }
            ShapeEdit::InBetween { shape, activation } => {
                let mut demo = self.demo_shape(*shape);
                if demo.samples.iter().any(|(_, at)| at == activation) {
                    return refused("the shape has a sample there");
                }
                let path = self.path_text(*shape)?;
                let sample = self.intern(&format!("{path}/At{}", (activation * 100.0) as i32));
                let full = self.shape_moves.get(&demo.samples[0].0).cloned();
                let mut moves = full.unwrap_or_default();
                moves.values_mut().flatten().for_each(|v| *v *= activation);
                self.shape_moves.insert(sample, moves);
                demo.samples.push((sample, *activation));
                demo.samples.sort_by(|a, b| a.1.total_cmp(&b.1));
                self.demo_shapes.insert(*shape, demo);
                result.prim = Some(sample);
            }
            ShapeEdit::Rename { shape, name } => {
                result.prim = Some(self.name_shape(*shape, name, false)?);
            }
            ShapeEdit::Duplicate { shapes } => {
                let made = |scene: &mut NullScene, (shape, name): &(PathId, String)| {
                    let copy = scene.name_shape(*shape, name, true)?;
                    Ok(one(*shape, copy, 0))
                };
                result.items = self.each(shapes, |(shape, _)| *shape, made)?;
            }
            ShapeEdit::Turn { shapes, on } => {
                let turned = |scene: &mut NullScene, shape: &PathId| {
                    if scene.list_of(*shape).is_none() {
                        return Err(gone());
                    }
                    let mut demo = scene.demo_shape(*shape);
                    demo.off = !on;
                    scene.demo_shapes.insert(*shape, demo);
                    Ok(one(*shape, *shape, 0))
                };
                result.items = self.each(shapes, |shape| *shape, turned)?;
            }
            ShapeEdit::Remove { prims } => {
                let removed = |scene: &mut NullScene, prim: &PathId| {
                    let used = |(shape, demo): (&PathId, &DemoShape)| {
                        demo.combined.contains(prim) && !prims.contains(shape)
                    };
                    if scene.demo_shapes.iter().any(used) {
                        return Err(Error::new(
                            Status::InvalidArgument,
                            "another shape reads it",
                        ));
                    }
                    if let Some(input) = scene.list_of(*prim) {
                        let list = scene.targets.entry(input).or_default();
                        list.retain(|p| p != prim);
                        scene.demo_shapes.remove(prim);
                    } else {
                        let holds = |demo: &&mut DemoShape| {
                            demo.samples.len() > 1 && demo.samples.iter().any(|(s, _)| s == prim)
                        };
                        let mut demos = scene.demo_shapes.values_mut();
                        let demo = demos.find(holds).ok_or_else(gone)?;
                        demo.samples.retain(|(sample, _)| sample != prim);
                    }
                    Ok(ShapeItem {
                        of: *prim,
                        ..ShapeItem::default()
                    })
                };
                result.items = self.each(prims, |prim| *prim, removed)?;
            }
            ShapeEdit::Combine {
                shape,
                shapes,
                minimum,
            } => {
                if shapes.len() < 2 || shapes.contains(shape) {
                    return refused("a combination is of two other shapes or more");
                }
                let mut demo = self.demo_shape(*shape);
                demo.combined.clone_from(shapes);
                demo.minimum = *minimum;
                demo.driver = None;
                self.demo_shapes.insert(*shape, demo);
                result.prim = Some(*shape);
            }
            ShapeEdit::Mirror {
                samples,
                axis,
                flip,
                from_positive,
            } => {
                if *axis != 0 {
                    return refused("the mesh is not symmetric across it");
                }
                let mirrored = |scene: &mut NullScene, (sample, to): &(PathId, Option<PathId>)| {
                    let from = scene.shape_moves.get(sample).cloned().unwrap_or_default();
                    let to = to.unwrap_or(*sample);
                    let last = DEMO_POINTS as u32 - 1;
                    let touched = scene.edit_moves(to, |moves| {
                        for i in 0..=last {
                            if *flip || (i > last / 2) == *from_positive {
                                match from.get(&i) {
                                    Some([x, y, z]) => moves.insert(last - i, [-x, *y, *z]),
                                    None => moves.remove(&(last - i)),
                                };
                            }
                        }
                    });
                    Ok(one(*sample, to, touched))
                };
                result.items = self.each(samples, |(sample, _)| *sample, mirrored)?;
            }
            ShapeEdit::Paste {
                samples,
                add,
                points,
            } => {
                let pasted =
                    |scene: &mut NullScene, (sample, deltas): &(PathId, Arc<ShapeDeltas>)| {
                        let touched = scene.edit_moves(*sample, |moves| {
                            if !add {
                                moves.retain(|point, _| !among(points, *point));
                            }
                            let given = deltas.points.iter().zip(&deltas.offsets);
                            for (point, offset) in given.filter(|(p, _)| among(points, **p)) {
                                let at = moves.entry(*point).or_default();
                                (0..3).for_each(|i| at[i] += offset[i]);
                            }
                        });
                        Ok(one(*sample, *sample, touched))
                    };
                result.items = self.each(samples, |(sample, _)| *sample, pasted)?;
            }
            ShapeEdit::Clear { samples, points } => {
                result.items = self.each_moves(samples, |moves| {
                    moves.retain(|point, _| !among(points, *point));
                })?;
            }
            ShapeEdit::Scale {
                samples,
                factor,
                points,
            } => {
                result.items = self.each_moves(samples, |moves| {
                    let of = moves.iter_mut().filter(|(point, _)| among(points, **point));
                    of.flat_map(|(_, d)| d).for_each(|v| *v *= factor);
                })?;
            }
            ShapeEdit::Prune { samples, tolerance } => {
                result.items = self.each_moves(samples, |moves| {
                    moves.retain(|_, d| d.iter().map(|v| v * v).sum::<f32>().sqrt() > *tolerance);
                })?;
            }
            ShapeEdit::GoToPose { pose, amount } => {
                let goal = self.pose_goal(*pose, *amount)?;
                for (attribute, value) in goal.values {
                    self.values
                        .insert((attribute, time_key(f64::NAN)), vec![value]);
                }
                result.prim = Some(*pose);
                result.weight = goal.weight;
            }
        }
        result.prim = (result.prim).or_else(|| result.items.iter().find_map(|item| item.prim));
        Ok(result)
    }

    /// Does an edit to each of several, the rest where one refuses. An error
    /// is that all did.
    fn each<T>(
        &mut self,
        of: &[T],
        name: impl Fn(&T) -> PathId,
        mut edit: impl FnMut(&mut NullScene, &T) -> Result<ShapeItem>,
    ) -> Result<Vec<ShapeItem>> {
        let mut last = Error::new(Status::InvalidArgument, "nothing to edit");
        let mut done = false;
        let mut items = Vec::new();
        for one in of {
            items.push(match edit(self, one) {
                Ok(item) => {
                    done = true;
                    item
                }
                Err(error) => {
                    last = error;
                    ShapeItem {
                        of: name(one),
                        reason: last.message.clone(),
                        ..ShapeItem::default()
                    }
                }
            });
        }
        if done {
            Ok(items)
        } else {
            Err(last)
        }
    }

    /// Edits a sample's offsets, and says how many points it then moves.
    fn edit_moves(
        &mut self,
        sample: PathId,
        edit: impl FnOnce(&mut HashMap<u32, [f32; 3]>),
    ) -> u32 {
        let moves = self.shape_moves.entry(sample).or_default();
        edit(moves);
        moves.len() as u32
    }

    fn each_moves(
        &mut self,
        samples: &[PathId],
        edit: impl Fn(&mut HashMap<u32, [f32; 3]>),
    ) -> Result<Vec<ShapeItem>> {
        let edited = |scene: &mut NullScene, sample: &PathId| {
            Ok(one(*sample, *sample, scene.edit_moves(*sample, &edit)))
        };
        self.each(samples, |sample| *sample, edited)
    }

    /// The mover's list a shape is in.
    fn list_of(&self, shape: PathId) -> Option<PathId> {
        let mut lists = self.targets.iter();
        let found = lists.find(|(_, list)| list.contains(&shape));
        found.map(|(input, _)| *input)
    }

    /// Gives a shape another name, or a copy of it one.
    fn name_shape(&mut self, shape: PathId, name: &str, copy: bool) -> Result<PathId> {
        let input = self.list_of(shape).ok_or_else(gone)?;
        let path = self.path_text(shape)?;
        let parent = path.rsplit_once('/').map_or("", |(parent, _)| parent);
        let next = self.intern(&format!("{parent}/{name}"));
        let mut demo = self.demo_shape(shape);
        let list = self.targets.entry(input).or_default();
        if name.is_empty() || list.contains(&next) {
            return Err(Error::new(
                Status::InvalidArgument,
                "a shape needs a name of its own",
            ));
        }
        if copy {
            list.push(next);
            demo.driver = None;
            demo.combined.clear();
            let weight = self.intern(&format!("{parent}/{name}.inputs:weight"));
            self.values.insert((weight, time_key(f64::NAN)), vec![0.0]);
        } else {
            let of = |p: &&mut PathId| **p == shape;
            list.iter_mut().filter(of).for_each(|p| *p = next);
            let demos = self.demo_shapes.values_mut();
            let parts = demos.flat_map(|demo| &mut demo.combined);
            parts.filter(of).for_each(|p| *p = next);
        }
        for (sample, at) in &mut demo.samples {
            let to = self.intern(&format!("{parent}/{name}/At{}", (*at * 100.0) as i32));
            let moves = self.shape_moves.get(sample).cloned();
            self.shape_moves.insert(to, moves.unwrap_or_default());
            *sample = to;
        }
        self.demo_shapes.insert(next, demo);
        Ok(next)
    }

    /// Edits what some influences of a demo skin have, by the plainest means:
    /// a point's neighbours are those beside it in the row.
    fn edit_influences(
        &mut self,
        mover: PathId,
        influences: &[u32],
        locked: &[u32],
        edit: &SkinEdit,
    ) -> Result<SkinResult> {
        let refused = |why: &str| Err(Error::new(Status::InvalidArgument, why));
        let many = self.skin_influences(mover).len();
        if influences.is_empty() || influences.iter().any(|i| *i as usize >= many) {
            return refused("the skin has no such influence");
        }
        let kept = |i: usize| locked.contains(&(i as u32));
        // What an influence's edit is written to.
        let onto = |i: u32| match edit {
            SkinEdit::Mirror { .. } => many - 1 - i as usize,
            _ => i as usize,
        };
        let free: Vec<(usize, usize)> = (influences.iter().enumerate())
            .map(|(k, i)| (k, onto(*i)))
            .filter(|(_, to)| !kept(*to))
            .collect();
        if free.is_empty() {
            return refused("it is locked");
        }
        let skin = self.skin(mover);
        let was = skin.whole(many);
        let mut now = was.clone();
        let last = DEMO_POINTS - 1;
        let mut unreached = Vec::new();
        // Has each point's row given what the edit says of it.
        let mut pass = |now: &mut Vec<f32>, to: GiveRow<'_>| {
            let from = now.clone();
            for (point, row) in now.chunks_mut(many).enumerate() {
                let to = to(&from, point);
                if !to.is_empty() && !settle(row, &to, &kept) {
                    unreached.push(point as u32);
                }
            }
        };
        match edit {
            SkinEdit::Remove => pass(&mut now, &|from, point| {
                let had = |(_, i): &&(usize, usize)| from[point * many + i] > 0.0;
                free.iter().filter(had).map(|(_, i)| (*i, 0.0)).collect()
            }),
            SkinEdit::Prune { tolerance } => pass(&mut now, &|from, point| {
                let small = |i: usize| {
                    let w = from[point * many + i];
                    w > 0.0 && w < *tolerance
                };
                let small = free.iter().filter(|(_, i)| small(*i));
                small.map(|(_, i)| (*i, 0.0)).collect()
            }),
            SkinEdit::Smooth {
                strength,
                iterations,
            } => {
                for _ in 0..*iterations {
                    pass(&mut now, &|from, point| {
                        let beside = [point.saturating_sub(1), (point + 1).min(last)];
                        (free.iter())
                            .map(|(_, i)| {
                                let at = |p: usize| from[p * many + i];
                                let about = (at(beside[0]) + at(beside[1])) / 2.0;
                                (*i, at(point) + (about - at(point)) * strength)
                            })
                            .collect()
                    });
                }
            }
            SkinEdit::Mirror { axis, .. } if *axis != 0 => {
                return refused("the mesh is not symmetric across it");
            }
            SkinEdit::Mirror { from_positive, .. } => pass(&mut now, &|from, point| {
                let across = last - point;
                (free.iter())
                    .map(|(k, to)| (influences[*k] as usize, *to))
                    .filter(|(of, to)| of != to || (across > last / 2) == *from_positive)
                    .map(|(of, to)| (to, from[across * many + of]))
                    .collect()
            }),
            SkinEdit::Paste { clip } => {
                if clip.point_count as usize != DEMO_POINTS || clip.influences.is_empty() {
                    return refused("the weights copied are of other points");
                }
                pass(&mut now, &|from, point| {
                    let at = clip.points.iter().position(|p| *p as usize == point);
                    let row = at.map(|at| clip.weights.chunks(clip.influences.len()).nth(at));
                    let row = row.flatten().unwrap_or_default();
                    if clip.influences.len() == influences.len() {
                        let of = |k: usize| row.get(k).copied().unwrap_or_default();
                        return free.iter().map(|(k, i)| (*i, of(*k))).collect();
                    }
                    let had = |i: &usize| from[point * many + i];
                    let sum: f32 = free.iter().map(|(_, i)| had(i)).sum();
                    let share = |i: &usize| match sum > 1e-6 {
                        true => had(i) / sum,
                        false => 1.0 / free.len() as f32,
                    };
                    let total: f32 = row.iter().sum();
                    free.iter().map(|(_, i)| (*i, total * share(i))).collect()
                });
            }
        }
        unreached.dedup();
        if matches!(edit, SkinEdit::Remove) {
            // Where nothing else is, what the nearest point has steps in.
            let stands = now.clone();
            unreached.retain(|point| {
                let point = *point as usize;
                let others = |p: usize| -> Vec<(usize, f32)> {
                    (0..many)
                        .filter(|i| !kept(*i) && !free.iter().any(|(_, mine)| mine == i))
                        .map(|i| (i, stands[p * many + i]))
                        .filter(|(_, w)| *w > 0.0)
                        .collect()
                };
                let mut near: Vec<usize> = (0..DEMO_POINTS).collect();
                near.sort_by_key(|p| p.abs_diff(point));
                let Some(from) = near.into_iter().map(others).find(|of| !of.is_empty()) else {
                    return true;
                };
                let gone = free.iter().map(|(_, i)| (*i, 0.0));
                let to: Vec<(usize, f32)> = from.into_iter().chain(gone).collect();
                !settle(&mut now[point * many..][..many], &to, &kept)
            });
        }
        let differs = |of: &dyn Fn(usize) -> std::ops::Range<usize>| {
            let changed = |p: &usize| now[of(*p)] != was[of(*p)];
            (0..DEMO_POINTS).filter(changed).count() as u32
        };
        let items = influences.iter().map(|i| {
            let to = onto(*i);
            SkinItem {
                influence: *i,
                reason: if kept(to) {
                    "it is locked".into()
                } else {
                    String::new()
                },
                touched: differs(&|p| p * many + to..p * many + to + 1),
            }
        });
        let result = SkinResult {
            reason: String::new(),
            items: items.collect(),
            touched: differs(&|p| p * many..(p + 1) * many),
            unreached,
        };
        self.skins.insert(mover, skin.packed(&now, many));
        Ok(result)
    }

    /// Lands a stroke as the native scene does: over what it began from,
    /// or by what it added.
    fn land_stroke(&mut self, stroke: &SculptStroke) -> Result<SculptResult> {
        let refuses = self.refuses.as_ref();
        if refuses.is_some_and(|no| no.load(std::sync::atomic::Ordering::Relaxed)) {
            return Err(Error::new(Status::Unavailable, "the layer is locked"));
        }
        let now = self.take_in_hand(&stroke.target)?;
        let effect = now.effect();
        let parts = if now.field.is_empty() { 3 } else { 1 };
        let mut whole = match now.field.is_empty() {
            true => now.places,
            false => now.field,
        };
        let fits = whole.len() == stroke.point_count as usize * parts
            && !stroke.points.is_empty()
            && stroke.points.iter().all(|i| *i < stroke.point_count)
            && stroke.before.len() == stroke.points.len() * parts
            && stroke.after.len() == stroke.before.len();
        if !fits {
            return Err(Error::new(
                Status::InvalidArgument,
                "the mesh has other points than the stroke was made on",
            ));
        }
        let mut result = SculptResult {
            touched: stroke.points.len() as u32,
            ..SculptResult::default()
        };
        for (n, i) in stroke.points.iter().enumerate() {
            let mut rebased = false;
            for k in 0..parts {
                let (at, k) = (*i as usize * parts + k, n * parts + k);
                let (before, after) = (stroke.before[k], stroke.after[k]);
                let same = whole[at] == before;
                rebased |= !same;
                whole[at] = if same {
                    after
                } else {
                    whole[at] + (after - before)
                };
            }
            result.rebased += u32::from(rebased);
        }
        match &stroke.target {
            SculptTarget::Weights { mover, node } => {
                self.edit_weight(*mover, Some(*node), &WeightEdit::Values(whole))?;
            }
            SculptTarget::Influence { mover, .. } if stroke.rows.is_some() => {
                result.rebased = self.land_rows(*mover, stroke);
            }
            SculptTarget::Influence { mover, influences } => {
                let points: Vec<(u32, f32)> = stroke
                    .points
                    .iter()
                    .map(|i| (*i, whole[*i as usize]))
                    .collect();
                self.edit_skin(*mover, influences[0], &points, stroke.normalise)?;
            }
            SculptTarget::Points { mesh, time } => {
                let path = format!("{}.points", self.path_text(*mesh)?);
                let attribute = self.intern(&path);
                let whole = whole.into_iter().map(f64::from).collect();
                self.values.insert((attribute, time_key(*time)), whole);
                self.value_layers.insert(attribute, self.edit_target);
            }
            SculptTarget::Shape { samples, .. } => {
                if effect < null_sculpt::LEAST {
                    return Err(Error::new(
                        Status::Unavailable,
                        "the shape is off in this pose",
                    ));
                }
                for (sample, own) in samples.iter().zip(&stroke.own) {
                    let moves = self.shape_moves.entry(*sample).or_default();
                    for (i, by) in own.points.iter().zip(&own.offsets) {
                        let at = moves.entry(*i).or_default();
                        (0..3).for_each(|k| at[k] += by[k]);
                    }
                }
                for sample in samples.iter().filter(|_| stroke.own.is_empty()) {
                    let moves = self.shape_moves.entry(*sample).or_default();
                    let by = stroke.before.chunks(3).zip(stroke.after.chunks(3));
                    for (i, (before, after)) in stroke.points.iter().zip(by) {
                        let at = moves.entry(*i).or_default();
                        for k in 0..3 {
                            at[k] += (after[k] - before[k]) / effect;
                        }
                    }
                }
                result.rebased = 0;
            }
        }
        Ok(result)
    }

    /// Puts a stroke's rows in a demo skin: as they are where the skin still
    /// has what the stroke began from, and by what it added elsewhere.
    /// Answers how many it was elsewhere.
    fn land_rows(&mut self, mover: PathId, stroke: &SculptStroke) -> u32 {
        let Some(rows) = &stroke.rows else {
            return 0;
        };
        let many = self.skin_influences(mover).len();
        let skin = self.skin(mover);
        let mut whole = skin.whole(many);
        let mut rebased = 0;
        let slots = rows.slots as usize;
        for (n, point) in stroke.points.iter().enumerate() {
            let spread = |(influences, weights): &(Vec<i32>, Vec<f32>)| {
                let mut row = vec![0.0; many];
                for k in n * slots..(n + 1) * slots {
                    row[influences[k] as usize] += weights[k];
                }
                row
            };
            let (before, after) = (spread(&rows.before), spread(&rows.after));
            let now = &mut whole[*point as usize * many..][..many];
            if *now == *before {
                now.copy_from_slice(&after);
                continue;
            }
            rebased += 1;
            for (k, weight) in now.iter_mut().enumerate() {
                *weight = (*weight + (after[k] - before[k])).clamp(0.0, 1.0);
            }
        }
        self.skins.insert(mover, skin.packed(&whole, many));
        rebased
    }

    /// Whether a prim is one of the demo's meshes.
    fn is_demo_mesh(&self, prim: PathId) -> bool {
        self.path_text(prim).is_ok_and(|path| {
            self.prims
                .iter()
                .any(|(p, type_name)| *p == path && type_name == "Mesh")
        }) || self.deformers.iter().any(|d| d.mesh == prim)
    }

    fn family_type(&self, mesh: PathId, family: &str) -> String {
        self.family_types
            .iter()
            .find(|(m, f, _)| *m == mesh && f == family)
            .map_or("unrestricted", |(_, _, t)| t.as_str())
            .to_string()
    }

    fn edit_subset(&mut self, mesh: PathId, name: &str, edit: &SubsetEdit) -> Result<()> {
        let refuse = |why: String| Err(Error::new(Status::InvalidArgument, why));
        let named = |text: &str| {
            !text.is_empty()
                && text.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
                && !text.starts_with(|c: char| c.is_ascii_digit())
        };
        if !self.is_demo_mesh(mesh) {
            return refuse("edit: subsets: not a mesh".into());
        }
        let mesh_name = self
            .path_text(mesh)
            .map(|p| p.rsplit('/').next().unwrap_or_default().to_string())
            .unwrap_or_default();
        let taken = |scene: &NullScene, name: &str| {
            scene
                .subsets
                .iter()
                .any(|s| s.mesh == mesh && s.name == name)
        };
        if let SubsetEdit::FamilyType(family_type) = edit {
            if !named(name)
                || !["partition", "nonOverlapping", "unrestricted"].contains(&family_type.as_str())
            {
                return refuse(
                    "edit: subsets: a family is partition, nonOverlapping or unrestricted".into(),
                );
            }
            self.family_types
                .retain(|(m, f, _)| !(*m == mesh && f == name));
            self.family_types
                .push((mesh, name.to_string(), family_type.clone()));
            return Ok(());
        }
        if let SubsetEdit::Create { element, indices } = edit {
            if !named(name) {
                return refuse(format!(
                    "edit: subsets: '{name}' is not a name: use letters, digits and _, not a \
                     digit first"
                ));
            }
            if taken(self, name) {
                return refuse(format!(
                    "edit: subsets: {mesh_name} already has a child named {name}"
                ));
            }
            self.subsets.push(DemoSubset {
                mesh,
                name: name.to_string(),
                element: *element,
                family: String::new(),
                indices: tidy_subset(*element, indices),
            });
            return Ok(());
        }
        let Some(at) = self
            .subsets
            .iter()
            .position(|s| s.mesh == mesh && s.name == name)
        else {
            return refuse(format!("edit: subsets: {mesh_name} has no subset {name}"));
        };
        match edit {
            SubsetEdit::Indices(indices) => {
                let element = self.subsets[at].element;
                self.subsets[at].indices = tidy_subset(element, indices);
            }
            SubsetEdit::Rename(to) => {
                if !named(to) {
                    return refuse(format!(
                        "edit: subsets: '{to}' is not a name: use letters, digits and _, not a \
                         digit first"
                    ));
                }
                if taken(self, to) {
                    return refuse(format!(
                        "edit: subsets: {mesh_name} already has a child named {to}"
                    ));
                }
                let mut renamed = self.subsets.remove(at);
                renamed.name = to.clone();
                self.subsets.push(renamed);
            }
            SubsetEdit::Delete => {
                self.subsets.remove(at);
            }
            SubsetEdit::Family(family) => {
                if !family.is_empty() && !named(family) {
                    return refuse(format!(
                        "edit: subsets: '{family}' is not a family name: use letters, digits \
                         and _, not a digit first"
                    ));
                }
                self.subsets[at].family = family.clone();
            }
            SubsetEdit::Create { .. } | SubsetEdit::FamilyType(_) => {}
        }
        Ok(())
    }

    fn weight(&self, prim: PathId) -> Option<&DemoWeight> {
        self.weights.iter().find(|w| w.prim == prim)
    }

    /// The node a demo weight object feeds.
    fn weight_parent(&self, prim: PathId) -> Option<PathId> {
        self.weights
            .iter()
            .find(|w| w.inputs.contains(&prim))
            .map(|w| w.prim)
    }

    /// A demo weight object's field over the demo points: a volume falls
    /// off along x from the origin.
    fn weight_values(&self, prim: PathId) -> Vec<f32> {
        let Some(node) = self.weight(prim) else {
            return vec![1.0; DEMO_POINTS];
        };
        let shaped = |w: f64| {
            let w = w + (1.0 - 2.0 * w) * node.invert;
            (w * node.strength) as f32
        };
        match node.kind {
            WeightKind::Static => node.values.clone(),
            WeightKind::Combine => {
                let fields: Vec<Vec<f32>> =
                    node.inputs.iter().map(|i| self.weight_values(*i)).collect();
                (0..DEMO_POINTS)
                    .map(|p| {
                        let mut each = fields.iter().map(|f| f64::from(f[p]));
                        let first = each.next().unwrap_or(1.0);
                        let folded = match node.mode.as_str() {
                            "add" => each.fold(first, |a, b| a + b),
                            "subtract" => each.fold(first, |a, b| a - b),
                            "max" => each.fold(first, f64::max),
                            "min" => each.fold(first, f64::min),
                            "average" => {
                                each.fold(first, |a, b| a + b) / fields.len().max(1) as f64
                            }
                            _ => each.fold(first, |a, b| a * b),
                        };
                        shaped(folded.clamp(0.0, 1.0))
                    })
                    .collect()
            }
            _ => {
                let (lo, hi) = node.falloff;
                (0..DEMO_POINTS)
                    .map(|p| {
                        let d = p as f64;
                        shaped(if d <= lo {
                            1.0
                        } else if d >= hi {
                            0.0
                        } else {
                            1.0 - (d - lo) / (hi - lo)
                        })
                    })
                    .collect()
            }
        }
    }

    /// A weight edit on the demo composites, as the native scene makes it.
    fn edit_weight(
        &mut self,
        mover: PathId,
        node: Option<PathId>,
        edit: &WeightEdit,
    ) -> Result<()> {
        let invalid = |what: &str| Error::new(Status::InvalidArgument, what);
        let Some(deformer) = self.deformers.iter().position(|d| d.mover == mover) else {
            return Err(Error::new(Status::NotFound, "not a mover of points"));
        };
        let root = Some(self.deformers[deformer].weight).filter(|w| w.is_valid());
        let leaf = self.path_text(mover)?;
        let leaf = leaf.rsplit('/').next().unwrap_or_default().to_string();
        let define = |scene: &mut NullScene, word: &str, kind: WeightKind| {
            let mut n = 1;
            let prim = loop {
                let suffix = if n == 1 { String::new() } else { n.to_string() };
                let path = format!("/Rig/Weights/{leaf}_{word}{suffix}");
                let prim = scene.intern(&path);
                if scene.weight(prim).is_none() {
                    break prim;
                }
                n += 1;
            };
            scene.weights.push(DemoWeight {
                prim,
                kind,
                mode: match kind {
                    WeightKind::Combine => "multiply".into(),
                    WeightKind::Static => "dense".into(),
                    _ => "smooth".into(),
                },
                strength: 1.0,
                invert: 0.0,
                falloff: (16.0, 24.0),
                values: Vec::new(),
                inputs: Vec::new(),
            });
            prim
        };
        if *edit == WeightEdit::Bind {
            return match self.deformers[deformer].type_name.as_str() {
                "RigExecCurveMover" => Ok(()),
                _ => Err(invalid("not a wire")),
            };
        }
        if let WeightEdit::Add(kind) = edit {
            let at = node.and_then(|n| self.weight(n)).cloned();
            let combine = match (&at, root.and_then(|r| self.weight(r))) {
                (Some(at), _) if at.kind == WeightKind::Combine => Some((at.prim, None)),
                (Some(at), _) if self.weight_parent(at.prim).is_some() => {
                    self.weight_parent(at.prim).map(|p| (p, Some(at.prim)))
                }
                (_, Some(root)) if root.kind == WeightKind::Combine => Some((root.prim, None)),
                _ => None,
            };
            let mode = combine
                .and_then(|(c, _)| self.weight(c))
                .map_or("multiply".to_string(), |c| c.mode.clone());
            let made = match kind.as_str() {
                "painted" => {
                    let made = define(self, "painted", WeightKind::Static);
                    let zero = matches!(mode.as_str(), "add" | "subtract" | "max");
                    let fill = if zero { 0.0 } else { 1.0 };
                    self.weights.last_mut().expect("just made").values = vec![fill; DEMO_POINTS];
                    made
                }
                "sphere" => define(self, "sphere", WeightKind::Sphere),
                "plane" => define(self, "plane", WeightKind::Plane),
                _ => return Err(invalid("a new weight is painted, sphere or plane")),
            };
            match (combine, root) {
                (Some((combine, after)), _) => {
                    let group = self
                        .weights
                        .iter_mut()
                        .find(|w| w.prim == combine)
                        .expect("found above");
                    let at = after
                        .and_then(|a| group.inputs.iter().position(|i| *i == a))
                        .map_or(group.inputs.len(), |i| i + 1);
                    group.inputs.insert(at, made);
                }
                (None, Some(root)) => {
                    let group = define(self, "combine", WeightKind::Combine);
                    self.weights.last_mut().expect("just made").inputs = vec![root, made];
                    self.deformers[deformer].weight = group;
                }
                (None, None) => self.deformers[deformer].weight = made,
            }
            return Ok(());
        }
        let prim = node.ok_or_else(|| invalid("the edit needs a node"))?;
        let at = self
            .weights
            .iter()
            .position(|w| w.prim == prim)
            .ok_or_else(|| invalid("not a weight of the mover"))?;
        let kind = self.weights[at].kind;
        let volume = matches!(
            kind,
            WeightKind::Sphere | WeightKind::Plane | WeightKind::Curve
        );
        let parent = self.weight_parent(prim);
        // Puts `with` where the node is bound.
        let replace = |scene: &mut NullScene, node: PathId, with: Vec<PathId>| match scene
            .weight_parent(node)
        {
            Some(parent) => {
                let group = scene
                    .weights
                    .iter_mut()
                    .find(|w| w.prim == parent)
                    .expect("a parent is a weight");
                let i = group
                    .inputs
                    .iter()
                    .position(|i| *i == node)
                    .expect("it holds the node");
                group.inputs.splice(i..=i, with);
            }
            None => {
                scene.deformers[deformer].weight = with.first().copied().unwrap_or(PathId::INVALID);
            }
        };
        match edit {
            WeightEdit::Add(_) | WeightEdit::Bind => unreachable!("handled above"),
            WeightEdit::Wrap => {
                let group = define(self, "combine", WeightKind::Combine);
                replace(self, prim, vec![group]);
                self.weights.last_mut().expect("just made").inputs = vec![prim];
            }
            WeightEdit::Unwrap => {
                if kind != WeightKind::Combine {
                    return Err(invalid("not a combine"));
                }
                let inputs = self.weights[at].inputs.clone();
                if parent.is_none() && inputs.len() != 1 {
                    return Err(invalid("a mover binds one weight"));
                }
                replace(self, prim, inputs);
                self.weights.retain(|w| w.prim != prim);
            }
            WeightEdit::Remove => {
                let mut gone = prim;
                while let Some(above) = self.weight_parent(gone) {
                    if self.weight(above).map_or(0, |w| w.inputs.len()) > 1 {
                        break;
                    }
                    gone = above;
                }
                replace(self, gone, Vec::new());
                let mut doomed = vec![gone];
                while let Some(next) = doomed.pop() {
                    if let Some(node) = self.weight(next) {
                        doomed.extend(node.inputs.iter().copied());
                    }
                    self.weights.retain(|w| w.prim != next);
                }
            }
            WeightEdit::Mode(mode) => {
                const MODES: [&str; 7] = [
                    "multiply", "add", "subtract", "max", "min", "average", "overlay",
                ];
                if kind != WeightKind::Combine || !MODES.contains(&mode.as_str()) {
                    return Err(invalid("not a combine and a combine mode"));
                }
                self.weights[at].mode = mode.clone();
            }
            WeightEdit::Strength(_) | WeightEdit::Invert(_)
                if !volume && kind != WeightKind::Combine =>
            {
                return Err(invalid("it has no strength"));
            }
            WeightEdit::Strength(value) => self.weights[at].strength = *value,
            WeightEdit::Invert(value) => self.weights[at].invert = value.clamp(0.0, 1.0),
            WeightEdit::Falloff(lo, hi) => {
                if !volume {
                    return Err(invalid("it has no falloff"));
                }
                let lo = lo.max(0.0);
                self.weights[at].falloff = (lo, hi.max(lo));
            }
            WeightEdit::Values(values) => {
                if kind != WeightKind::Static || values.len() != DEMO_POINTS {
                    return Err(invalid("a painted weight needs one value a point"));
                }
                self.weights[at].values = values.iter().map(|v| v.clamp(0.0, 1.0)).collect();
                self.weights[at].mode = "dense".into();
            }
            WeightEdit::Sparse { points, rest } => {
                if kind != WeightKind::Static
                    || points.iter().any(|(i, _)| *i as usize >= DEMO_POINTS)
                {
                    return Err(invalid("a painted weight and points of its mesh"));
                }
                let mut values = vec![rest.clamp(0.0, 1.0); DEMO_POINTS];
                for (i, w) in points {
                    values[*i as usize] = w.clamp(0.0, 1.0);
                }
                self.weights[at].values = values;
                self.weights[at].mode = "sparse".into();
            }
        }
        Ok(())
    }

    /// A stack edit on the demo stack, as the native scene makes it.
    fn edit_anim_layer(&mut self, target: PathId, edit: &AnimLayerEdit) -> Result<()> {
        const COLORS: [Rgba; 3] = [
            Rgba::new(0.357, 0.553, 0.937, 1.0),
            Rgba::new(0.910, 0.639, 0.239, 1.0),
            Rgba::new(0.345, 0.702, 0.408, 1.0),
        ];
        let invalid = |what: &str| Error::new(Status::InvalidArgument, what);
        if let AnimLayerEdit::Add { name } = edit {
            if target != self.rig {
                return Err(invalid("not a rig root"));
            }
            let count = self.anim_layers.len();
            let stem = if name.is_empty() {
                format!("Layer{}", count + 1)
            } else {
                name.clone()
            };
            let mut key = stem.clone();
            let mut n = 2;
            while self.ids.contains_key(&format!("/Rig/AnimLayers/{key}")) {
                key = format!("{stem}{n}");
                n += 1;
            }
            let path = format!("/Rig/AnimLayers/{key}");
            self.intern("/Rig/AnimLayers");
            let layer = self.intern(&path);
            for (attribute, value) in [
                ("influence", 1.0),
                ("mute", 0.0),
                ("solo", 0.0),
                ("lock", 0.0),
            ] {
                let id = self.intern(&format!("{path}.rigExec:{attribute}"));
                self.values.insert((id, time_key(f64::NAN)), vec![value]);
            }
            let at = self.anim_active_index().unwrap_or(0);
            self.anim_layers.insert(
                at,
                DemoAnimLayer {
                    layer,
                    name: None,
                    color: COLORS[count % COLORS.len()],
                    blend: if count == 0 {
                        AnimBlend::Replace
                    } else {
                        AnimBlend::Combine
                    },
                    movers: Vec::new(),
                },
            );
            self.anim_active = Some(layer);
            return Ok(());
        }
        let Some(index) = self.anim_layers.iter().position(|l| l.layer == target) else {
            return Err(invalid("not an animation layer of a rig"));
        };
        match edit {
            AnimLayerEdit::Add { .. } => {}
            AnimLayerEdit::Remove => {
                if self.anim_layers.len() == 1 {
                    return Err(invalid("the stack keeps at least one layer"));
                }
                let active = self.anim_active_index() == Some(index);
                self.anim_layers.remove(index);
                if active {
                    let below = index.min(self.anim_layers.len() - 1);
                    self.anim_active = Some(self.anim_layers[below].layer);
                }
            }
            AnimLayerEdit::Raise | AnimLayerEdit::Lower => {
                let up = *edit == AnimLayerEdit::Raise;
                if (up && index == 0) || (!up && index + 1 == self.anim_layers.len()) {
                    return Err(invalid("the layer is already there"));
                }
                let other = if up { index - 1 } else { index + 1 };
                self.anim_layers.swap(index, other);
            }
            AnimLayerEdit::Activate => self.anim_active = Some(target),
            AnimLayerEdit::Blend(blend) => self.anim_layers[index].blend = *blend,
            AnimLayerEdit::Rename { name } => {
                if name.trim().is_empty() {
                    return Err(invalid("a layer needs a name"));
                }
                self.anim_layers[index].name = Some(name.trim().to_string());
            }
            AnimLayerEdit::Color(color) => {
                let channel = |at: usize| {
                    color
                        .get(at..at + 2)
                        .and_then(|hex| u8::from_str_radix(hex, 16).ok())
                        .map(|c| f32::from(c) / 255.0)
                };
                match (color.len(), channel(1), channel(3), channel(5)) {
                    (7, Some(r), Some(g), Some(b)) if color.starts_with('#') => {
                        self.anim_layers[index].color = Rgba::new(r, g, b, 1.0);
                    }
                    _ => return Err(invalid("a colour is #rrggbb")),
                }
            }
            AnimLayerEdit::Duplicate => {
                let mut copy = self.anim_layers[index].clone();
                let shown = self.display_name(target);
                let path = format!("/Rig/AnimLayers/{}_copy", shown.replace(' ', "_"));
                copy.layer = self.intern(&path);
                copy.name = Some(format!("{shown} copy"));
                copy.movers.clear();
                for attribute in ["influence", "mute", "solo", "lock"] {
                    let from = self.anim_setting(target, attribute).unwrap_or(0.0);
                    let id = self.intern(&format!("{path}.rigExec:{attribute}"));
                    self.values.insert((id, time_key(f64::NAN)), vec![from]);
                }
                self.anim_active = Some(copy.layer);
                self.anim_layers.insert(index, copy);
            }
            AnimLayerEdit::MergeDown => {
                if index + 1 == self.anim_layers.len() {
                    return Err(invalid("the bottom layer has nothing to merge into"));
                }
                let upper = self.anim_layers.remove(index);
                let lower = &mut self.anim_layers[index];
                lower.blend = AnimBlend::Replace;
                lower.movers.extend(upper.movers);
                self.anim_active = Some(lower.layer);
            }
        }
        Ok(())
    }

    /// The active demo layer's place in the stack: the one chosen, else
    /// the bottom one.
    fn anim_active_index(&self) -> Option<usize> {
        self.anim_active
            .and_then(|a| self.anim_layers.iter().position(|l| l.layer == a))
            .or(self.anim_layers.len().checked_sub(1))
    }

    /// One list op's items: a prim's arcs of one kind in one layer, by arm.
    fn list_op(&self, prim: PathId, layer: usize, kind: ArcKind) -> Vec<CompositionArc> {
        let mut items: Vec<CompositionArc> = self
            .arcs
            .iter()
            .filter(|(p, a)| *p == prim && a.layer == layer && a.kind == kind)
            .map(|(_, a)| a.clone())
            .collect();
        items.sort_by_key(|a| (arm_order(a.arm), a.index));
        items
    }

    /// Replaces one list op's items, numbering each arm from 0.
    fn set_list_op(
        &mut self,
        prim: PathId,
        layer: usize,
        kind: ArcKind,
        items: Vec<CompositionArc>,
    ) {
        self.arcs
            .retain(|(p, a)| !(*p == prim && a.layer == layer && a.kind == kind));
        let mut next = [0usize; 4];
        for mut arc in items {
            let slot = arm_order(arc.arm);
            arc.index = next[slot];
            next[slot] += 1;
            self.arcs.push((prim, arc));
        }
    }

    fn add_arc(&mut self, prim: PathId, arc: &NewArc) -> Result<()> {
        let path = self.path_text(prim)?;
        let arc = arc
            .checked(&path)
            .map_err(|why| Error::new(Status::InvalidArgument, why))?;
        let layer = self.edit_target as usize;
        if arc.kind == ArcKind::VariantSet
            && self.arcs.iter().any(|(p, a)| {
                *p == prim
                    && a.kind == ArcKind::VariantSet
                    && a.arm != ArcArm::Delete
                    && a.target == arc.target
            })
        {
            return Err(Error::new(
                Status::InvalidArgument,
                format!("{path} already has a variant set named {}", arc.target),
            ));
        }
        let item = CompositionArc {
            layer,
            layer_name: DEMO_LAYERS[layer].0.into(),
            kind: arc.kind,
            arm: if arc.append {
                ArcArm::Append
            } else {
                ArcArm::Prepend
            },
            index: 0,
            asset: arc.asset.clone(),
            target: arc.target.clone(),
            selection: arc.variants.first().cloned().unwrap_or_default(),
            offset: if arc.kind.takes_asset() {
                arc.offset
            } else {
                0.0
            },
            scale: if arc.kind.takes_asset() {
                arc.scale
            } else {
                1.0
            },
        };
        let same = |a: &CompositionArc| {
            a.asset == item.asset
                && a.target == item.target
                && a.offset == item.offset
                && a.scale == item.scale
        };
        let mut items = self.list_op(prim, layer, arc.kind);
        let explicit = items.iter().any(|a| a.arm == ArcArm::Explicit);
        items.retain(|a| !same(a) || (explicit && a.arm != ArcArm::Explicit));
        let arm = if explicit { ArcArm::Explicit } else { item.arm };
        let item = CompositionArc { arm, ..item };
        let at = if arc.append {
            items
                .iter()
                .rposition(|a| a.arm == arm)
                .map_or_else(|| items.len(), |i| i + 1)
        } else {
            items.iter().position(|a| a.arm == arm).unwrap_or_else(|| {
                // Before the appends and deletes, after any explicit items.
                items
                    .iter()
                    .position(|a| arm_order(a.arm) > arm_order(arm))
                    .unwrap_or(items.len())
            })
        };
        items.insert(at, item);
        self.set_list_op(prim, layer, arc.kind, items);
        Ok(())
    }

    fn edit_arc(
        &mut self,
        layer: u32,
        prim: PathId,
        kind: ArcKind,
        arm: ArcArm,
        index: usize,
        stronger: Option<bool>,
    ) -> Result<()> {
        let layer = layer as usize;
        let tree = self.layer_tree();
        match tree.get(layer) {
            None => return Err(Error::new(Status::NotFound, format!("no layer {layer}"))),
            Some(info) if !info.active() => {
                return Err(Error::new(
                    Status::InvalidArgument,
                    format!("{} is muted or missing", info.name),
                ))
            }
            Some(_) => {}
        }
        let mut items = self.list_op(prim, layer, kind);
        let Some(at) = items.iter().position(|a| a.arm == arm && a.index == index) else {
            return Err(Error::new(
                Status::NotFound,
                format!(
                    "{} has no such {} item",
                    DEMO_LAYERS[layer].0,
                    kind.keyword()
                ),
            ));
        };
        match stronger {
            None => {
                items.remove(at);
            }
            Some(stronger) => {
                let to = if stronger {
                    at.checked_sub(1)
                } else {
                    Some(at + 1)
                };
                match to.filter(|&to| items.get(to).is_some_and(|a| a.arm == arm)) {
                    Some(to) => items.swap(at, to),
                    None => {
                        return Err(Error::new(
                            Status::InvalidArgument,
                            format!(
                                "that arc is already the {} of its kind",
                                if stronger { "strongest" } else { "weakest" }
                            ),
                        ))
                    }
                }
            }
        }
        self.set_list_op(prim, layer, kind, items);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ovrig_types::{Brush, BrushKind, BrushSample};

    #[test]
    fn an_added_operator_runs_last_on_its_mesh_and_undo_takes_it_away() {
        let mut scene = NullScene::new();
        let body = scene.path_id("/Model/Body").unwrap();
        let before = scene.deformers();
        let add = |path: &str, type_name: &str, mesh: PathId| Transaction {
            label: "Add".into(),
            commands: vec![Command::AddOperator {
                path: path.into(),
                type_name: type_name.into(),
                mesh,
                after: None,
            }],
        };
        scene
            .apply(&add("/Rig/Deform/relax", "RigExecSmoothMover", body))
            .unwrap();
        let relax = scene.path_id("/Rig/Deform/relax").unwrap();
        let now = scene.deformers();
        let added = now.iter().find(|d| d.mover == relax).unwrap();
        assert_eq!(now.len(), before.len() + 1);
        assert_eq!(added.mesh, body);
        assert!(added.enabled);
        assert!(before.iter().all(|d| d.ordinal < added.ordinal));

        // A type that waits for wiring is listed with no place in the order.
        scene
            .apply(&add("/Rig/Deform/bind", "RigExecMatrixMover", body))
            .unwrap();
        let bind = scene.path_id("/Rig/Deform/bind").unwrap();
        let waiting = scene.deformers();
        assert_eq!(
            waiting.iter().find(|d| d.mover == bind).unwrap().ordinal,
            -1
        );

        scene.undo().unwrap();
        scene.undo().unwrap();
        assert_eq!(scene.deformers(), before);

        // Not a point mover, not a mesh with points, or a path in use.
        let rig = scene.path_id("/Rig").unwrap();
        assert!(scene
            .apply(&add("/Rig/Deform/x", "RigExecFloatMathMover", body))
            .is_err());
        assert!(scene
            .apply(&add("/Rig/Deform/x", "RigExecSmoothMover", rig))
            .is_err());
        assert!(scene
            .apply(&add("/Rig/Deform/skin", "RigExecSmoothMover", body))
            .is_err());
        assert_eq!(scene.deformers(), before);
    }

    #[test]
    fn a_mesh_cast_answers_what_a_test_puts_under_the_pointer() {
        let mut scene = NullScene::new();
        assert_eq!(scene.mesh_cast([0.0; 3], [0.0, 0.0, -1.0]), None);
        let hit = MeshHit {
            mesh: scene.path_id("/Model/Body").unwrap(),
            face: 2,
            point: 5,
            edge: [0, 1],
            position: [1.0, 2.0, 3.0],
            distance: 4.0,
        };
        scene.set_mesh_under(Some(hit));
        assert_eq!(scene.mesh_cast([0.0; 3], [0.0, 0.0, -1.0]), Some(hit));
    }

    #[test]
    fn a_guide_of_no_size_is_not_drawn() {
        assert!(guide_collapsed([Some(0.0); 3]));
        assert!(!guide_collapsed([Some(0.0), Some(0.0), Some(1.5)]));
        assert!(
            !guide_collapsed([None; 3]),
            "no guide scale authored: drawn"
        );
        assert!(!guide_collapsed([Some(0.0), None, Some(0.0)]));
        let mut scene = NullScene::new();
        let hand = scene.path_id("/Rig/Arm_L/hand_ctl").unwrap();
        assert!(scene.control_drawn(hand));
        assert!(!scene.control_drawn(PathId::default()), "no such control");
    }

    #[test]
    fn poses_follow_time_with_increasing_generations() {
        let mut scene = NullScene::new();
        let first = scene.take_pose().expect("an initial pose");
        assert!(scene.take_pose().is_none(), "no new pose without a change");
        scene.set_time(10.0).unwrap();
        let second = scene.take_pose().unwrap();
        assert!(second.generation > first.generation);
        assert_eq!(second.xforms.len(), 6);
        assert!((second.xforms[0].1[13] - 0.1).abs() < 1e-12);
    }

    #[test]
    fn movers_report_their_rigexec_space() {
        let mut scene = NullScene::new();
        let rig = scene.rigs()[0];
        let clavicle = scene.path_id("/Rig/Clavicle_L").unwrap();
        let in_clavicle: Vec<_> = scene
            .movers(rig)
            .into_iter()
            .filter(|m| m.space == clavicle)
            .collect();
        assert_eq!(in_clavicle.len(), 3);
    }

    #[test]
    fn transactions_undo_and_redo_as_one_step() {
        let mut scene = NullScene::new();
        let attr = scene.path_id("/Rig/Arm_L/hand_ctl.rotate").unwrap();
        let key = Transaction {
            label: "Key hand".into(),
            commands: vec![
                Command::SetValues {
                    attribute: attr,
                    time: 1.0,
                    values: vec![0.0, 45.0, 0.0],
                },
                Command::DefinePrim {
                    path: "/Rig/Arm_L/hand_ctl/offset".into(),
                    type_name: "Xform".into(),
                },
            ],
        };
        scene.apply(&key).unwrap();
        assert_eq!(scene.value(attr, 1.0), Some(&[0.0, 45.0, 0.0][..]));
        assert_eq!(scene.poll_changes().len(), 2);
        scene.undo().unwrap();
        assert_eq!(scene.value(attr, 1.0), None);
        assert!(scene.defined_prims().is_empty());
        scene.redo().unwrap();
        assert_eq!(scene.defined_prims().len(), 1);
        assert!(scene.redo().is_err());
    }

    #[test]
    fn touch_boxes_follow_the_pose_and_a_ray_meets_the_nearest() {
        let mut scene = NullScene::new();
        let regions = scene.touch_regions();
        assert_eq!(regions.len(), 3);
        let hand = scene.path_id("/Rig/Arm_L/hand_ctl").unwrap();
        let region = regions.iter().find(|r| r.control == hand).unwrap().region;
        let centre =
            |scene: &NullScene| math::translation(&scene.control_frame(hand).unwrap().world);

        let c = centre(&scene);
        let hit = scene
            .touch_cast(math::add(c, [0.0, 0.0, 5.0]), [0.0, 0.0, -2.0])
            .unwrap();
        assert_eq!(hit.region, region);
        assert!((hit.distance - (5.0 - TOUCH_HALF)).abs() < 1e-9);
        assert!(scene
            .touch_cast(math::add(c, [0.0, 0.0, 5.0]), [0.0, 0.0, 1.0])
            .is_none());

        // The clavicle's box is skin off every region.
        let clavicle = scene.path_id("/Rig/Clavicle_L").unwrap();
        let skin = math::translation(&scene.control_frame(clavicle).unwrap().world);
        let hit = scene
            .touch_cast(math::add(skin, [0.0, 0.0, 5.0]), [0.0, 0.0, -1.0])
            .unwrap();
        assert_eq!(hit.region, PathId::INVALID);

        assert_eq!(scene.touch_faces(region).len(), 6);
        assert_eq!(scene.touch_outline(region).len(), 12);
        assert!(scene.touch_faces(hand).is_empty());
        let meshes = scene.touch_meshes();
        assert_eq!(meshes.len(), 1);
        assert!(meshes[0].lo[0] < c[0] && c[0] < meshes[0].hi[0]);

        // A preview moves the box with the hand.
        let ids = AvarIds::of(&mut scene, hand).unwrap();
        scene
            .set_overrides(&[(ids.translate[2], vec![3.0])])
            .unwrap();
        let moved = centre(&scene);
        assert!((moved[2] - c[2] - 3.0).abs() < 1e-12);
        let hit = scene
            .touch_cast(math::add(moved, [0.0, 5.0, 0.0]), [0.0, -1.0, 0.0])
            .unwrap();
        assert_eq!(hit.region, region);
    }

    #[test]
    fn the_pose_of_a_commit_is_shown_first_unless_the_rig_compiles() {
        let mut scene = NullScene::new();
        let tx = scene.path_id("/Rig/Arm_L/hand_ctl.avars:tx").unwrap();
        let edit = |to: f64| {
            vec![Commit {
                step: Step::Edit,
                transaction: Transaction {
                    label: "Move".into(),
                    commands: vec![Command::SetValues {
                        attribute: tx,
                        time: f64::NAN,
                        values: vec![to],
                    }],
                },
                release: false,
                holds: None,
            }]
        };
        scene.take_pose();
        let shown = std::cell::RefCell::new(Vec::new());
        let show = |pose: PosePacket| shown.borrow_mut().push(pose);

        // Kept for who asks next, or shown and not said again.
        land(&mut scene, edit(1.0), &|| false, None);
        assert!(scene.take_pose().is_some());
        land(&mut scene, edit(2.0), &|| false, Some(&show));
        assert_eq!(shown.borrow().len(), 1);
        assert!(scene.take_pose().is_none());

        // A rig that compiles has no pose of the edit yet.
        scene.compiles = Some(Arc::new(AtomicBool::new(false)));
        land(&mut scene, edit(3.0), &|| false, Some(&show));
        assert!(scene.compiling());
        assert_eq!(shown.borrow().len(), 1);
        scene.compiles = Some(Arc::new(AtomicBool::new(true)));
        scene.compiled();
        scene.take_pose();

        // But if it is done with it by the time the lists are read.
        land(&mut scene, edit(4.0), &|| false, Some(&show));
        assert!(!scene.compiling());
        assert_eq!(shown.borrow().len(), 2);
    }

    #[test]
    fn avars_move_the_control_and_previews_win_until_cleared() {
        let mut scene = NullScene::new();
        let hand = scene.path_id("/Rig/Arm_L/hand_ctl").unwrap();
        let ids = AvarIds::of(&mut scene, hand).unwrap();
        let rest = scene.control_frame(hand).unwrap();
        assert_eq!(rest.world, rest.channel_space);
        scene
            .apply(&Transaction {
                label: "Move hand".into(),
                commands: vec![Command::SetValues {
                    attribute: ids.translate[1],
                    time: scene.time_range().start,
                    values: vec![2.0],
                }],
            })
            .unwrap();
        let keyed = scene.control_frame(hand).unwrap();
        assert_eq!(keyed.avars.translate, [0.0, 2.0, 0.0]);
        assert!((keyed.world[13] - rest.world[13] - 2.0).abs() < 1e-12);
        scene.set_overrides(&[(ids.rotate[2], vec![90.0])]).unwrap();
        let previewed = scene.control_frame(hand).unwrap();
        assert_eq!(previewed.avars.rotate[2], 90.0);
        let pose = scene.take_pose().unwrap();
        let hand_pose = pose.xforms.iter().find(|(id, _)| *id == hand).unwrap();
        assert_eq!(hand_pose.1, previewed.world);
        scene.set_overrides(&[]).unwrap();
        assert_eq!(scene.control_frame(hand).unwrap().avars.rotate[2], 0.0);
        // A key holds after its time.
        scene.set_time(scene.time_range().start + 5.0).unwrap();
        assert_eq!(scene.control_frame(hand).unwrap().avars.translate[1], 2.0);
    }

    #[test]
    fn keys_and_the_frame_cache_follow_edits() {
        let mut scene = NullScene::new();
        let hand = scene.path_id("/Rig/Arm_L/hand_ctl").unwrap();
        let tx = scene.path_id("/Rig/Arm_L/hand_ctl.avars:tx").unwrap();
        let range = scene.time_range();
        scene.take_pose();
        let states = scene.frame_states(range);
        assert_eq!(states[0], FrameState::Cached);
        assert_eq!(states[1], FrameState::Empty);
        let key = |time| Command::SetValues {
            attribute: tx,
            time,
            values: vec![1.0],
        };
        scene
            .apply(&Transaction {
                label: "Key".into(),
                commands: vec![key(12.0), key(4.0), key(f64::NAN)],
            })
            .unwrap();
        assert_eq!(scene.key_times(&[hand]), vec![4.0, 12.0]);
        assert_eq!(scene.frame_states(range)[0], FrameState::Stale);
        let root = scene.path_id("/Rig/Root_ctl").unwrap();
        assert!(scene.key_times(&[root]).is_empty());
    }

    #[test]
    fn a_key_set_in_a_live_session_is_the_sessions_and_one_undo_step() {
        let mut scene = NullScene::new();
        let hand = scene.path_id("/Rig/Arm_L/hand_ctl").unwrap();
        let tx = scene.path_id("/Rig/Arm_L/hand_ctl.avars:tx").unwrap();
        assert!(!scene.live_carries_curves());
        scene
            .join_live(&LiveJoin {
                stand_in: true,
                ..LiveJoin::default()
            })
            .unwrap();
        assert!(scene.live_carries_curves());
        scene
            .apply(&Transaction {
                label: "Key".into(),
                commands: vec![Command::SetValues {
                    attribute: tx,
                    time: 12.0,
                    values: vec![1.0],
                }],
            })
            .unwrap();
        assert_eq!(scene.key_times(&[hand]), vec![12.0]);
        assert!(scene.file_layers().iter().all(|layer| !layer.dirty));
        scene.undo().unwrap();
        assert!(scene.key_times(&[hand]).is_empty());
        scene.leave_live().unwrap();
        assert!(!scene.live_carries_curves());
    }

    #[test]
    fn a_session_whose_client_has_no_curves_refuses_keys_and_changes_nothing() {
        let mut scene = NullScene::new();
        let hand = scene.path_id("/Rig/Arm_L/hand_ctl").unwrap();
        let tx = scene.path_id("/Rig/Arm_L/hand_ctl.avars:tx").unwrap();
        scene
            .join_live(&LiveJoin {
                stand_in: true,
                without_curves: true,
                ..LiveJoin::default()
            })
            .unwrap();
        assert!(scene.live_joined() && !scene.live_carries_curves());
        let set = |time| Transaction {
            label: "Set".into(),
            commands: vec![
                Command::SetValues {
                    attribute: tx,
                    time: f64::NAN,
                    values: vec![3.0],
                },
                Command::SetValues {
                    attribute: tx,
                    time,
                    values: vec![1.0],
                },
            ],
        };
        let refused = scene.apply(&set(12.0)).unwrap_err();
        assert!(refused.message.contains("animation curves"), "{refused:?}");
        assert!(scene.key_times(&[hand]).is_empty());
        assert_ne!(scene.attribute_value(tx), Some(vec![3.0]));
        assert!(scene.undo().is_err(), "a refused edit is no step");
        scene.apply(&set(f64::NAN)).unwrap();
        assert_eq!(scene.attribute_value(tx), Some(vec![1.0]));
    }

    #[test]
    fn channels_list_transforms_then_dials_then_config() {
        let mut scene = NullScene::new();
        let ik = scene.path_id("/Rig/Arm_L/ik").unwrap();
        let channels = scene.channels(ik);
        let names: Vec<&str> = channels.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(&names[..3], &AVAR_T);
        assert!(names.contains(&"avars:ikfk"));
        assert_eq!(names.last(), Some(&"avars:rotationOrder"));
        let kinds: Vec<ChannelKind> = channels.iter().map(|c| c.kind).collect();
        let mut sorted = kinds.clone();
        sorted.sort();
        assert_eq!(kinds, sorted);

        let rz = channels.iter().find(|c| c.name == "avars:rz").unwrap();
        assert_eq!(
            (rz.unit.as_str(), rz.minimum, rz.maximum),
            ("deg", -180.0, 180.0)
        );
        let sx = channels.iter().find(|c| c.name == "avars:sx").unwrap();
        assert_eq!(sx.fallback, 1.0);
        let order = channels.last().unwrap();
        assert!(order.config && !order.editable);
        assert!(scene.channels(PathId::INVALID).is_empty());
    }

    #[test]
    fn pose_channels_leave_out_config_and_clear_undoes_as_one_step() {
        assert!(is_pose_channel("avars:rz"));
        assert!(is_pose_channel("foot:roll"));
        assert!(is_pose_channel("spaces:active"));
        assert!(!is_pose_channel("avars:rotationOrder"));
        assert!(!is_pose_channel("rest:space"));

        let mut scene = NullScene::new();
        let rig = scene.rigs()[0];
        assert_eq!(scene.controls(rig).len(), 4);
        assert_eq!(scene.controls(PathId::INVALID), scene.controls(rig));
        let root = scene.path_id("/Rig/Root_ctl").unwrap();
        assert!(scene.pose_channels(root, true).is_empty());
        assert_eq!(scene.pose_channels(root, false).len(), 9);

        let roll = scene.path_id("/Rig/Root_ctl.foot:roll").unwrap();
        let order = scene.path_id("/Rig/Root_ctl.avars:rotationOrder").unwrap();
        for (attribute, time) in [(roll, 1.0), (roll, f64::NAN), (order, f64::NAN)] {
            scene
                .apply(&Transaction {
                    label: "pose".into(),
                    commands: vec![Command::SetValues {
                        attribute,
                        time,
                        values: vec![1.0],
                    }],
                })
                .unwrap();
        }
        assert_eq!(scene.pose_channels(root, true), [roll]);
        scene
            .apply(&Transaction {
                label: "Zero".into(),
                commands: vec![Command::Clear { attribute: roll }],
            })
            .unwrap();
        assert_eq!(scene.value(roll, 1.0), None);
        assert_eq!(scene.value(roll, f64::NAN), None);
        assert_eq!(scene.value(order, f64::NAN), Some(&[1.0][..]));
        scene.undo().unwrap();
        assert_eq!(scene.value(roll, 1.0), Some(&[1.0][..]));

        assert!(scene.controls_visible(rig));
        scene.set_controls_visible(rig, false).unwrap();
        assert!(!scene.controls_visible(rig));
        scene.set_controls_visible(rig, true).unwrap();
        assert!(scene.controls_visible(rig));
    }

    #[test]
    fn a_bad_command_leaves_the_scene_unchanged() {
        let mut scene = NullScene::new();
        let attr = scene.path_id("/Rig/Root_ctl.tx").unwrap();
        let bad = Transaction {
            label: "Bad".into(),
            commands: vec![
                Command::SetValues {
                    attribute: attr,
                    time: 1.0,
                    values: vec![1.0],
                },
                Command::SetValues {
                    attribute: PathId::INVALID,
                    time: 1.0,
                    values: vec![2.0],
                },
            ],
        };
        assert!(scene.apply(&bad).is_err());
        assert_eq!(scene.value(attr, 1.0), None);
        assert!(scene.undo().is_err());
    }

    #[test]
    fn deformers_toggle_in_the_session_and_reset_to_the_asset() {
        let mut scene = NullScene::new();
        let names = |scene: &mut NullScene| -> Vec<(String, bool, bool)> {
            scene
                .deformers()
                .iter()
                .map(|d| (scene.path_text(d.mover).unwrap(), d.enabled, d.toggled))
                .collect()
        };
        assert_eq!(
            names(&mut scene),
            [
                ("/Rig/Deform/bulge".into(), false, false),
                ("/Rig/Deform/skin".into(), true, false),
                ("/Rig/Deform/smooth".into(), true, false),
                ("/Rig/Deform/blink".into(), true, false),
            ]
        );
        scene.take_pose();
        let skin = scene.deformers()[1].mover;
        let bulge = scene.deformers()[0].mover;
        scene
            .set_deformers_enabled(&[(skin, false), (bulge, true)])
            .unwrap();
        assert!(scene.take_pose().is_some(), "the meshes evaluate again");
        let after = names(&mut scene);
        assert_eq!(after[0], ("/Rig/Deform/bulge".into(), true, true));
        assert_eq!(after[1], ("/Rig/Deform/skin".into(), false, true));
        assert!(!after[2].2 && !after[3].2);
        assert!(scene.undo.is_empty(), "a toggle is not an undo step");

        let rig = scene.rig;
        let err = scene.set_deformers_enabled(&[(rig, false)]).unwrap_err();
        assert_eq!(err.status, Status::NotFound);

        scene.reset_deformers().unwrap();
        let reset = names(&mut scene);
        assert_eq!(reset[0], ("/Rig/Deform/bulge".into(), false, false));
        assert!(reset.iter().all(|d| !d.2));
    }

    #[test]
    fn opinions_name_the_layer_each_came_from_and_clear_from_it() {
        let mut scene = NullScene::new();
        let hand = scene.path_id("/Rig/Arm_L/hand_ctl").unwrap();
        let tx = scene.path_id("/Rig/Arm_L/hand_ctl.avars:tx").unwrap();
        let rows = scene.opinions(hand);
        assert_eq!(rows.len(), 1);
        assert_eq!(
            (
                rows[0].layer_name.as_str(),
                rows[0].key.as_str(),
                rows[0].clearable()
            ),
            ("rig.usda", "specifier", false)
        );

        scene.set_edit_target(1).unwrap();
        let key = |time, value| Command::SetValues {
            attribute: tx,
            time,
            values: vec![value],
        };
        scene
            .apply(&Transaction {
                label: "Key".into(),
                commands: vec![key(f64::NAN, 2.0), key(1001.0, 3.0), key(1010.0, 4.0)],
            })
            .unwrap();
        let rows = scene.opinions(hand);
        let row = rows
            .iter()
            .find(|o| o.key == "avars:tx")
            .expect("the key's opinion");
        assert_eq!(row.layer, Some(1));
        assert_eq!(row.summary(), "2, 2 keys");
        assert!(row.clearable() && row.winning);

        let clear = |layer| Transaction {
            label: "Clear".into(),
            commands: vec![Command::ClearOpinion {
                layer,
                prim: hand,
                kind: OpinionKind::Attribute,
                key: "avars:tx".into(),
            }],
        };
        assert_eq!(scene.apply(&clear(0)).unwrap_err().status, Status::NotFound);
        scene.apply(&clear(1)).unwrap();
        assert_eq!(scene.opinions(hand).len(), 1);
        assert_eq!(scene.value(tx, 1001.0), None);
        scene.undo().unwrap();
        assert_eq!(scene.opinions(hand).len(), 2);

        // A muted layer's opinions are not composed, and cannot be cleared.
        scene.set_layer_muted(1, true).unwrap();
        assert_eq!(scene.opinions(hand).len(), 1);
        assert_eq!(
            scene.apply(&clear(1)).unwrap_err().status,
            Status::InvalidArgument
        );
    }

    #[test]
    fn arcs_add_move_remove_and_undo_in_the_edit_target() {
        let mut scene = NullScene::new();
        let hand = scene.path_id("/Rig/Arm_L/hand_ctl").unwrap();
        let arcs = scene.arcs(hand);
        assert_eq!(arcs.len(), 1);
        assert_eq!(arcs[0].label(), "prepend inherits [0]");
        let tx = |label: &str, command: Command| Transaction {
            label: label.into(),
            commands: vec![command],
        };
        let add = |target: &str, append: bool| Command::AddArc {
            prim: hand,
            arc: NewArc {
                kind: ArcKind::Inherit,
                target: target.into(),
                append,
                ..NewArc::default()
            },
        };
        scene.set_edit_target(RIG_LAYER as u32).unwrap();
        scene
            .apply(&tx("Add", add("/Rig/_class_Arm", false)))
            .unwrap();
        let targets: Vec<String> = scene.arcs(hand).into_iter().map(|a| a.target).collect();
        assert_eq!(targets, ["/Rig/_class_Arm", "/Rig/_class_Ctrl"]);

        scene
            .apply(&tx(
                "Weaker",
                Command::MoveArc {
                    layer: RIG_LAYER as u32,
                    prim: hand,
                    kind: ArcKind::Inherit,
                    arm: ArcArm::Prepend,
                    index: 0,
                    stronger: false,
                },
            ))
            .unwrap();
        let targets: Vec<String> = scene.arcs(hand).into_iter().map(|a| a.target).collect();
        assert_eq!(targets, ["/Rig/_class_Ctrl", "/Rig/_class_Arm"]);
        let strongest = Command::MoveArc {
            layer: RIG_LAYER as u32,
            prim: hand,
            kind: ArcKind::Inherit,
            arm: ArcArm::Prepend,
            index: 0,
            stronger: true,
        };
        assert!(scene.apply(&tx("Stronger", strongest)).is_err());

        let remove = |index| Command::RemoveArc {
            layer: RIG_LAYER as u32,
            prim: hand,
            kind: ArcKind::Inherit,
            arm: ArcArm::Prepend,
            index,
        };
        scene.apply(&tx("Remove", remove(1))).unwrap();
        assert_eq!(scene.arcs(hand).len(), 1);
        assert_eq!(
            scene.apply(&tx("Remove", remove(5))).unwrap_err().status,
            Status::NotFound
        );
        scene.undo().unwrap();
        assert_eq!(scene.arcs(hand).len(), 2);
        scene.undo().unwrap();
        scene.undo().unwrap();
        assert_eq!(scene.arcs(hand).len(), 1);

        // Refusals leave the scene as it was.
        assert!(scene.apply(&tx("Cycle", add("/Rig", true))).is_err());
        assert!(scene.apply(&tx("Empty", add("", true))).is_err());
        assert_eq!(scene.arcs(hand).len(), 1);
    }

    #[test]
    fn variant_sets_refuse_a_second_set_of_the_same_name() {
        let mut scene = NullScene::new();
        let hand = scene.path_id("/Rig/Arm_L/hand_ctl").unwrap();
        let set = Transaction {
            label: "Variant set".into(),
            commands: vec![Command::AddArc {
                prim: hand,
                arc: NewArc {
                    kind: ArcKind::VariantSet,
                    target: "look".into(),
                    variants: vec!["red".into(), "blue".into()],
                    ..NewArc::default()
                },
            }],
        };
        scene.apply(&set).unwrap();
        let added = scene
            .arcs(hand)
            .into_iter()
            .find(|a| a.kind == ArcKind::VariantSet)
            .unwrap();
        assert_eq!(added.summary(), "look = \"red\"");
        assert_eq!(
            scene.apply(&set).unwrap_err().status,
            Status::InvalidArgument
        );
    }

    #[test]
    fn arc_targets_list_the_asset_or_the_stage() {
        let mut scene = NullScene::new();
        assert_eq!(
            scene.arc_targets("./body.usda", false).unwrap(),
            ["/Body", "/Body/Geom"]
        );
        assert_eq!(
            scene
                .arc_targets("./missing.usda", false)
                .unwrap_err()
                .status,
            Status::NotFound
        );
        let classes = scene.arc_targets("", true).unwrap();
        assert!(classes.iter().any(|p| p == "/Rig/_class_Ctrl"));
        assert!(classes
            .iter()
            .all(|p| p.rsplit('/').next().unwrap().starts_with("_class")));
    }

    /// A sheet of `n` by `n` points a unit apart on the ground, in hand.
    fn sheet(n: u32) -> (NullScene, PathId, InHand) {
        let points: Vec<f32> = (0..n * n)
            .flat_map(|i| [(i % n) as f32, 0.0, (i / n) as f32])
            .collect();
        let corner = |i: u32| (i / (n - 1)) * n + i % (n - 1);
        let topology = MeshTopology {
            counts: vec![4; ((n - 1) * (n - 1)) as usize],
            indices: (0..(n - 1) * (n - 1))
                .map(corner)
                .flat_map(|a| [a, a + n, a + n + 1, a + 1])
                .collect(),
        };
        let mut scene = NullScene::new();
        let mesh = scene.add_solid("/Sheet", &points, topology);
        let target = SculptTarget::Points {
            mesh,
            time: f64::NAN,
        };
        let sculpt = InHand::new(scene.sculpt_open(&target).unwrap());
        (scene, mesh, sculpt)
    }

    fn sample(x: f64, y: f64, z: f64) -> BrushSample {
        BrushSample {
            position: [x, y, z],
            pressure: 1.0,
            ..BrushSample::default()
        }
    }

    fn land_one(scene: &mut NullScene, stroke: SculptStroke) -> Result<()> {
        scene.apply(&Transaction {
            label: "Stroke".into(),
            commands: vec![Command::Sculpt(stroke.into())],
        })
    }

    #[test]
    fn a_stroke_goes_on_while_the_scene_is_away_and_lands_over_what_is_there() {
        let (mut scene, mesh, mut hand) = sheet(11);
        let sculpt = hand.wait().unwrap();
        let points = scene.path_id("/Sheet.points").unwrap();
        let before = scene.value_triples(points).unwrap();
        let hit = sculpt.cast([5.1, 9.0, 5.1], [0.0, -2.0, 0.0]).unwrap();
        assert_eq!((hit.point, hit.position[1]), (60, 0.0));
        let grab = Brush::new(BrushKind::Grab, 2.5);
        sculpt.begin(&grab).unwrap();
        sculpt.dab(&[sample(5.0, 0.0, 5.0)]).unwrap();
        let stage = std::thread::spawn(move || {
            scene
                .apply(&Transaction {
                    label: "Lift".into(),
                    commands: vec![Command::SetElements {
                        attribute: points,
                        time: f64::NAN,
                        elements: vec![60],
                        values: vec![5.0, 1.0, 5.0],
                    }],
                })
                .unwrap();
            scene
        });
        let change = sculpt.dab(&[sample(5.0, 2.0, 5.0)]).unwrap();
        assert!(change.points.contains(&60) && change.values.len() == change.points.len() * 3);
        assert_eq!(sculpt.values()[60 * 3 + 1], 2.0);
        let (stroke, _) = sculpt.end().unwrap();
        let mut scene = stage.join().unwrap();
        land_one(&mut scene, stroke.clone()).unwrap();
        let result = scene.sculpt_result().unwrap();
        assert_eq!(
            (result.touched, result.rebased),
            (stroke.points.len() as u32, 1)
        );
        assert_eq!(scene.value_triples(points).unwrap()[60 * 3 + 1], 3.0);
        assert_eq!(
            scene.sculpt_sync(sculpt).unwrap(),
            SculptNews {
                moved: true,
                values: true
            }
        );
        assert_eq!(sculpt.values()[60 * 3 + 1], 3.0);
        scene.undo().unwrap();
        scene.undo().unwrap();
        assert_eq!(scene.value_triples(points).unwrap(), before);
        // Gone from under it: the stroke is refused and says why.
        scene
            .apply(&Transaction {
                label: "Delete".into(),
                commands: vec![Command::RemovePrim { prim: mesh }],
            })
            .unwrap();
        assert!(land_one(&mut scene, stroke).is_err());
        assert!(!scene.sculpt_result().unwrap().reason.is_empty());
    }

    #[test]
    fn a_skin_in_hand_shows_its_table_and_turns_to_another_influence() {
        let mut scene = NullScene::new();
        let mesh = scene.path_id("/Model/Body").unwrap();
        scene
            .apply(&Transaction {
                label: "Add skin".into(),
                commands: vec![Command::AddOperator {
                    path: "/Rig/Deform/joints".into(),
                    type_name: "RigExecSkinMover".into(),
                    mesh,
                    after: None,
                }],
            })
            .unwrap();
        let mover = scene.path_id("/Rig/Deform/joints").unwrap();
        let target = |influence| SculptTarget::Influence {
            mover,
            influences: vec![influence],
        };
        let mut hand = InHand::new(scene.sculpt_open(&target(1)).unwrap());
        // The demo skins blend from the one to the other along x.
        let sculpt = hand.wait().unwrap();
        let of = |rows: ovrig_types::SkinRows<'_>, influence| {
            let weights = rows.of(3).filter(|(i, _)| *i == influence);
            weights.map(|(_, w)| w).sum::<f32>()
        };
        assert_eq!(of(sculpt.skin().unwrap(), 1), 3.0 / 7.0);
        sculpt.begin(&Brush::new(BrushKind::Add, 0.5)).unwrap();
        sculpt.dab(&[sample(3.0, 0.0, 0.0)]).unwrap();
        let rows = sculpt.skin().unwrap();
        assert_eq!((of(rows, 1), of(rows, 0)), (1.0, 0.0));
        assert!(sculpt.aim(&[0]).is_err(), "not during a stroke");
        sculpt.cancel().unwrap();
        assert_eq!(of(sculpt.skin().unwrap(), 1), 3.0 / 7.0);
        assert!(hand.aim(&[9]).is_err());
        hand.aim(&[0]).unwrap();
        assert_eq!(*hand.target(), target(0));
        let sculpt = hand.ready().unwrap();
        assert_eq!(sculpt.values()[3], 1.0 - 3.0 / 7.0);
        // With the other locked this one can have what that leaves, which
        // it has: nothing changes, and nothing lands.
        let locked = Brush {
            locked: vec![1],
            ..Brush::new(BrushKind::Add, 0.5)
        };
        sculpt.begin(&locked).unwrap();
        sculpt.dab(&[sample(3.0, 0.0, 0.0)]).unwrap();
        assert_eq!(sculpt.end().unwrap().0.points, []);
        // A stroke lands as whole rows, over what is there.
        sculpt.begin(&Brush::new(BrushKind::Add, 0.5)).unwrap();
        sculpt.dab(&[sample(3.0, 0.0, 0.0)]).unwrap();
        let (stroke, _) = sculpt.end().unwrap();
        assert_eq!(stroke.rows.as_ref().unwrap().before.1.len(), 2);
        land_one(&mut scene, stroke).unwrap();
        assert_eq!(scene.skin_weights(mover, 0).unwrap()[3], 1.0);
        assert_eq!(scene.skin_weights(mover, 1).unwrap()[3], 0.0);
        assert_eq!(scene.sculpt_result().unwrap().rebased, 0);
        // Mirrored across x, the point opposite takes the influence
        // opposite. The other axes have nothing to mirror.
        let mut hand = InHand::new(scene.sculpt_open(&target(0)).unwrap());
        let sculpt = hand.wait().unwrap();
        assert_eq!(sculpt.mirrored(0).unwrap().influences, [2]);
        assert!(sculpt.mirrored(1).is_err());
        let both = Brush {
            mirror: Some(0),
            ..Brush::new(BrushKind::Replace, 0.5)
        };
        sculpt.begin(&both).unwrap();
        sculpt.dab(&[sample(1.0, 0.0, 0.0)]).unwrap();
        assert_eq!(sculpt.values()[1], 1.0);
        let (stroke, _) = sculpt.end().unwrap();
        assert_eq!(stroke.points, [1, 6]);
        land_one(&mut scene, stroke).unwrap();
        assert_eq!(scene.skin_weights(mover, 2).unwrap()[6], 1.0);
    }

    #[test]
    fn a_shape_is_sculpted_in_the_pose_it_is_on_in() {
        let mut scene = NullScene::new();
        let mesh = scene.path_id("/Model/Body").unwrap();
        let mover = scene.shape_mover(mesh).unwrap();
        let shape = scene.shapes(mover)[0].clone();
        assert_eq!((shape.name.as_str(), shape.weight), ("ElbowBulge_L", 1.0));
        assert!(shape.driver.is_some());
        let sample_of = shape.samples[0].prim;
        let target = SculptTarget::Shape {
            mesh,
            samples: vec![sample_of],
        };
        let mut hand = InHand::new(scene.sculpt_open(&target).unwrap());
        let sculpt = hand.wait().unwrap();
        assert_eq!(sculpt.pose().unwrap().effect, 1.0);
        let was = sculpt.values().to_vec();
        let grab = Brush::new(BrushKind::Grab, 2.5);
        sculpt.begin(&grab).unwrap();
        sculpt
            .dab(&[sample(3.0, 0.0, 0.0), sample(3.0, 2.0, 0.0)])
            .unwrap();
        let (stroke, _) = sculpt.end().unwrap();
        land_one(&mut scene, stroke).unwrap();
        assert_eq!(scene.sculpt_sync(sculpt).unwrap(), SculptNews::default());
        assert_eq!(sculpt.values()[3 * 3 + 1], 2.0);
        assert_eq!(scene.firing(mesh, &[3])[0].offset, 2.0);
        assert_eq!(scene.firing(mesh, &[7]), []);
        // Erased, it is the mesh without the shape.
        let erase = Brush {
            hardness: 0.9,
            ..Brush::new(BrushKind::EraseDelta, 20.0)
        };
        sculpt.begin(&erase).unwrap();
        sculpt.dab(&[sample(3.0, 0.0, 0.0)]).unwrap();
        assert_eq!(sculpt.values(), was);
        sculpt.cancel().unwrap();
        scene.undo().unwrap();
        assert!(scene.sculpt_sync(sculpt).unwrap().values);
        assert_eq!(sculpt.values(), was);
        // Another pose is another object, and one with the shape off none.
        let off = [(shape.weight_attr, vec![0.0])];
        scene.set_overrides(&off).unwrap();
        assert!(scene.sculpt_sync(sculpt).is_err());
        let mut hand = InHand::new(scene.sculpt_open(&target).unwrap());
        let mesh_only = hand.wait().unwrap();
        assert!(mesh_only.pose().is_none() && mesh_only.unposed().is_some());
        // The mesh itself has no shape to erase.
        let target = SculptTarget::Points {
            mesh,
            time: f64::NAN,
        };
        let mut hand = InHand::new(scene.sculpt_open(&target).unwrap());
        assert!(hand.wait().unwrap().begin(&erase).is_err());
    }

    #[test]
    fn shapes_are_made_combined_mirrored_and_undone() {
        let mut scene = NullScene::new();
        let mesh = scene.path_id("/Model/Body").unwrap();
        let mover = scene.shape_mover(mesh).unwrap();
        let bulge = scene.shapes(mover)[0].clone();
        let edit = |scene: &mut NullScene, edit: ShapeEdit| {
            let landed = scene.apply(&Transaction {
                label: "Shapes".into(),
                commands: vec![Command::Shape(edit)],
            });
            let result = scene.shape_result().unwrap();
            assert_eq!(landed.is_ok(), result.reason.is_empty());
            result
        };
        let name = |name: &str| name.to_string();
        let smile = edit(
            &mut scene,
            ShapeEdit::Create {
                mesh,
                name: name("Smile"),
                shapes: Vec::new(),
                minimum: false,
            },
        );
        let smile = smile.prim.unwrap();
        assert_eq!(scene.shapes(mover)[1].weight, 0.0);
        let again = ShapeEdit::Create {
            mesh,
            name: name("Smile"),
            shapes: Vec::new(),
            minimum: false,
        };
        assert!(!edit(&mut scene, again).reason.is_empty());
        let posed = ShapeEdit::CreateAtPose {
            mesh,
            driver: None,
            name: name("Raise"),
        };
        let raise = edit(&mut scene, posed);
        assert!(raise.pose.is_some());
        let shapes = vec![bulge.prim, raise.prim.unwrap()];
        let both = ShapeEdit::Combine {
            shape: smile,
            shapes: shapes.clone(),
            minimum: false,
        };
        edit(&mut scene, both);
        let listed = scene.shapes(mover);
        assert_eq!((listed.len(), listed[1].weight), (3, 1.0));
        assert_eq!(listed[1].combined, shapes);
        let deltas = std::sync::Arc::new(ShapeDeltas {
            points: vec![3, 5],
            offsets: vec![[0.0, 1.0, 0.0], [0.0, 0.01, 0.0]],
        });
        let sample = listed[2].samples[0].prim;
        for (add, tolerance, left) in [(false, 0.0, 2), (true, 0.1, 1)] {
            let paste = ShapeEdit::Paste {
                samples: vec![(sample, deltas.clone())],
                add,
                points: Arc::default(),
            };
            edit(&mut scene, paste);
            let samples = vec![sample];
            let prune = ShapeEdit::Prune { samples, tolerance };
            assert_eq!(edit(&mut scene, prune).items[0].touched, left);
        }
        let left = scene.shape_deltas(sample).unwrap();
        assert_eq!(left.offsets, [[0.0, 2.0, 0.0]]);
        let half = ShapeEdit::InBetween {
            shape: bulge.prim,
            activation: 0.5,
        };
        let half = edit(&mut scene, half).prim.unwrap();
        assert_eq!(scene.shapes(mover)[0].samples[0].prim, half);
        for _ in 0..8 {
            scene.undo().unwrap();
        }
        assert_eq!(scene.shapes(mover), std::slice::from_ref(&bulge));
        // To a pose, as a preview and authored.
        let pose = bulge.driver.unwrap();
        let mut session = Session::new(TimeRange::default());
        session.switch("Find pose", Switch::FindPose(pose));
        land_here(&mut scene, &mut session).unwrap();
        assert_eq!(
            (session.switches(), session.history.undo_depth()),
            (&[][..], 0)
        );
        let goal = scene.pose_goal(pose, 0.5).unwrap();
        assert_eq!((goal.values[0].1, goal.weight), (1.0, 1.0));
        assert_eq!(scene.pose_weights(pose).unwrap().last(), Some(&1.0));
        edit(&mut scene, ShapeEdit::GoToPose { pose, amount: 1.0 });
        assert_eq!(scene.attribute_value(goal.values[0].0).unwrap(), [2.0]);
    }

    #[test]
    fn several_shapes_are_sculpted_as_one_and_edited_in_one_step() {
        let mut scene = NullScene::new();
        let mesh = scene.path_id("/Model/Body").unwrap();
        let mover = scene.shape_mover(mesh).unwrap();
        let edit = |scene: &mut NullScene, edit: ShapeEdit| {
            let landed = scene.apply(&Transaction {
                label: "Shapes".into(),
                commands: vec![Command::Shape(edit)],
            });
            let result = scene.shape_result().unwrap();
            assert_eq!(landed.is_ok(), result.reason.is_empty());
            result
        };
        let bulge = scene.shapes(mover)[0].prim;
        let copies = ["ElbowBulge_R", "Other", "Other"].map(|name| (bulge, name.to_string()));
        let shapes = copies.to_vec();
        let made = edit(&mut scene, ShapeEdit::Duplicate { shapes });
        let said: Vec<bool> = made.items.iter().map(|i| i.reason.is_empty()).collect();
        assert_eq!(said, [true, true, false], "the rest are done");
        let listed = scene.shapes(mover);
        assert_eq!(listed.len(), 3);
        assert_eq!(listed[0].partner, Some(listed[1].prim));
        assert_eq!(listed[1].partner, Some(listed[0].prim));
        assert_eq!(listed[2].partner, None);
        assert!(listed[0].interpolator.is_some() && listed[1].interpolator.is_none());
        // One all on, one half and one off: a stroke goes into each alike, and
        // shows as it was drawn.
        let on = [(listed[1].weight_attr, vec![0.5])];
        scene.set_overrides(&on).unwrap();
        let samples: Vec<PathId> = listed.iter().map(|s| s.samples[0].prim).collect();
        let target = SculptTarget::Shape {
            mesh,
            samples: samples.clone(),
        };
        let mut hand = InHand::new(scene.sculpt_open(&target).unwrap());
        let sculpt = hand.wait().unwrap();
        assert_eq!(sculpt.pose().unwrap().parts, [1.0, 0.5, 0.0]);
        sculpt.begin(&Brush::new(BrushKind::Grab, 2.5)).unwrap();
        let path = [sample(3.0, 0.0, 0.0), sample(3.0, 3.0, 0.0)];
        sculpt.dab(&path).unwrap();
        let (stroke, _) = sculpt.end().unwrap();
        land_one(&mut scene, stroke).unwrap();
        assert_eq!(scene.sculpt_sync(sculpt).unwrap(), SculptNews::default());
        let at = |scene: &mut NullScene, sample: PathId| {
            let deltas = scene.shape_deltas(sample).unwrap();
            let found = deltas.points.iter().position(|p| *p == 3);
            found.map(|k| deltas.offsets[k][1])
        };
        for sample in &samples {
            assert_eq!(at(&mut scene, *sample), Some(2.0));
        }
        // Scaled, it is only shown.
        let shown = sculpt.scaled(2.0, &[]).unwrap();
        assert_eq!(shown.values[3 * 3 + 1], 6.0);
        sculpt.scaled(0.5, &[3]).unwrap();
        assert_eq!(sculpt.values()[3 * 3 + 1], 1.5, "of what it is, each time");
        sculpt.scaled(0.5, &[4]).unwrap();
        assert_eq!(sculpt.values()[3 * 3 + 1], 3.0, "it is not one of them");
        sculpt.scaled(1.0, &[]).unwrap();
        assert_eq!(sculpt.values()[3 * 3 + 1], 3.0);
        assert_eq!(at(&mut scene, samples[0]), Some(2.0));
        // The eraser takes off each what it has.
        let double = ShapeEdit::Scale {
            samples: vec![samples[2]],
            factor: 2.0,
            points: Arc::default(),
        };
        edit(&mut scene, double);
        scene.sculpt_sync(sculpt).unwrap();
        let erase = Brush {
            strength: 0.5,
            hardness: 0.9,
            ..Brush::new(BrushKind::EraseDelta, 20.0)
        };
        sculpt.begin(&erase).unwrap();
        sculpt.dab(&path[..1]).unwrap();
        let (stroke, _) = sculpt.end().unwrap();
        assert_eq!(stroke.own.len(), 3);
        land_one(&mut scene, stroke).unwrap();
        for (sample, left) in samples.iter().zip([1.0, 1.0, 2.0]) {
            assert_eq!(at(&mut scene, *sample), Some(left));
        }
        scene.undo().unwrap();
        // Each act is one step.
        let some = |points: &[u32]| ShapeEdit::Clear {
            samples: samples.clone(),
            points: points.into(),
        };
        edit(&mut scene, some(&[4]));
        assert_eq!(at(&mut scene, samples[1]), Some(2.0), "of another point");
        scene.undo().unwrap();
        let clear = some(&[]);
        let cleared = edit(&mut scene, clear);
        assert!(cleared.items.iter().all(|i| i.touched == 0));
        assert_eq!(at(&mut scene, samples[1]), None);
        scene.undo().unwrap();
        assert_eq!(at(&mut scene, samples[1]), Some(2.0));
        let shapes: Vec<PathId> = listed.iter().map(|s| s.prim).collect();
        let off = ShapeEdit::Turn {
            shapes: shapes.clone(),
            on: false,
        };
        edit(&mut scene, off);
        assert!(scene.shapes(mover).iter().all(|s| !s.on));
        assert_eq!(scene.shapes(mover)[0].weight, 0.0);
        scene.undo().unwrap();
        assert_eq!(scene.shapes(mover)[0].driver, listed[0].driver);
        // A combination and its parts go together, and a part alone stays.
        let both = ShapeEdit::Combine {
            shape: shapes[2],
            shapes: shapes[..2].to_vec(),
            minimum: false,
        };
        edit(&mut scene, both);
        let prims = vec![shapes[0]];
        assert!(!edit(&mut scene, ShapeEdit::Remove { prims })
            .reason
            .is_empty());
        let gone = edit(&mut scene, ShapeEdit::Remove { prims: shapes });
        assert!(gone.items.iter().all(|i| i.reason.is_empty()));
        assert_eq!(scene.shapes(mover), []);
    }

    #[test]
    fn several_influences_are_painted_as_one_and_edited_in_one_step() {
        let mut scene = NullScene::new();
        let mesh = scene.path_id("/Model/Body").unwrap();
        let path = "/Rig/Deform/joints";
        scene
            .apply(&Transaction {
                label: "Add skin".into(),
                commands: vec![Command::AddOperator {
                    path: path.into(),
                    type_name: "RigExecSkinMover".into(),
                    mesh,
                    after: None,
                }],
            })
            .unwrap();
        let mover = scene.path_id(path).unwrap();
        let near = |a: &[f32], b: &[f32]| {
            assert_eq!(a.len(), b.len());
            let same = |(a, b): (&f32, &f32)| (a - b).abs() < 1e-5;
            assert!(a.iter().zip(b).all(same), "{a:?} is not {b:?}");
        };
        let row = |scene: &mut NullScene, point: usize| -> Vec<f32> {
            (0..3)
                .map(|i| scene.skin_weights(mover, i).unwrap()[point])
                .collect()
        };
        let edit = |scene: &mut NullScene, influences: &[u32], locked: &[u32], edit: SkinEdit| {
            let landed = scene.apply(&Transaction {
                label: "Joints".into(),
                commands: vec![Command::Skin {
                    mover,
                    influences: influences.to_vec(),
                    locked: locked.to_vec(),
                    edit,
                }],
            });
            let result = scene.skin_result().unwrap();
            assert_eq!(landed.is_ok(), result.reason.is_empty());
            result
        };
        // The third has nothing yet: at point 3 the first two have 4 and 3
        // parts of 7.
        let target = SculptTarget::Influence {
            mover,
            influences: vec![0, 2],
        };
        let mut hand = InHand::new(scene.sculpt_open(&target).unwrap());
        let sculpt = hand.wait().unwrap();
        near(&[sculpt.values()[3]], &[4.0 / 7.0]);
        let shares = sculpt.shares(&[3]);
        assert_eq!((shares.len(), shares[0].influence), (2, 0));
        near(&[shares[0].mean, shares[1].most], &[4.0 / 7.0, 3.0 / 7.0]);
        assert_eq!(sculpt.neighbours(&[0], 0.0)[0].influence, 1);
        assert_eq!(sculpt.neighbours(&[2], 0.0), []);
        let half = |value: f32| Brush {
            value,
            ..Brush::new(BrushKind::Replace, 0.5)
        };
        // None of them has any at the last point: they share it evenly.
        sculpt.begin(&half(0.5)).unwrap();
        sculpt.dab(&[sample(7.0, 0.0, 0.0)]).unwrap();
        near(&[sculpt.values()[7]], &[0.5]);
        let (stroke, _) = sculpt.end().unwrap();
        land_one(&mut scene, stroke).unwrap();
        near(&row(&mut scene, 7), &[0.25, 0.5, 0.25]);
        // As they stand from then on, and one that is locked keeps its own.
        let locked = Brush {
            locked: vec![2],
            ..half(0.75)
        };
        sculpt.begin(&locked).unwrap();
        sculpt.dab(&[sample(7.0, 0.0, 0.0)]).unwrap();
        let (stroke, _) = sculpt.end().unwrap();
        land_one(&mut scene, stroke).unwrap();
        near(&row(&mut scene, 7), &[0.5, 0.25, 0.25]);
        // Acts on them, each one step.
        let clip = Arc::new(scene.skin_clip(mover, &[0, 2]).unwrap());
        let removed = edit(&mut scene, &[0, 2], &[], SkinEdit::Remove);
        assert_eq!(removed.unreached, []);
        assert_eq!((removed.items[0].touched, removed.items[1].touched), (8, 1));
        near(&row(&mut scene, 7), &[0.0, 1.0, 0.0]);
        near(&row(&mut scene, 0), &[0.0, 1.0, 0.0]);
        edit(&mut scene, &[0, 2], &[], SkinEdit::Paste { clip });
        near(&row(&mut scene, 7), &[0.5, 0.25, 0.25]);
        near(&row(&mut scene, 3), &[4.0 / 7.0, 3.0 / 7.0, 0.0]);
        scene.undo().unwrap();
        scene.undo().unwrap();
        let mirror = || SkinEdit::Mirror {
            axis: 0,
            from_positive: false,
        };
        edit(&mut scene, &[0], &[], mirror());
        near(&row(&mut scene, 7)[2..], &[1.0]);
        let some = edit(
            &mut scene,
            &[0, 1],
            &[1],
            SkinEdit::Prune { tolerance: 0.3 },
        );
        assert!(some.items[0].reason.is_empty() && !some.items[1].reason.is_empty());
        let none = edit(&mut scene, &[1], &[1], SkinEdit::Remove);
        assert_eq!(none.reason, "it is locked");
        // With everything else locked there is nobody to take it.
        let held = edit(&mut scene, &[0], &[1, 2], SkinEdit::Remove);
        assert!(!held.unreached.is_empty() && held.touched == 0);
    }

    #[test]
    fn a_mesh_in_hand_is_refused_where_there_is_none() {
        let (mut scene, mesh, _) = sheet(3);
        let status = |scene: &mut NullScene, target| {
            scene.sculpt_open(&target).err().map(|error| error.status)
        };
        let shape = SculptTarget::Shape {
            mesh,
            samples: vec![mesh],
        };
        assert_eq!(status(&mut scene, shape), Some(Status::NotFound));
        let rig = SculptTarget::Points {
            mesh: scene.rigs()[0],
            time: f64::NAN,
        };
        assert_eq!(status(&mut scene, rig), Some(Status::NotFound));
        let mut away = Away::new(scene.time_range());
        let target = SculptTarget::Points {
            mesh,
            time: f64::NAN,
        };
        assert!(away.sculpt_open(&target).is_err());
    }
}
