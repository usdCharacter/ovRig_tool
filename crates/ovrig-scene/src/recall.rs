//! What the scene last said, for while it is away.
//!
//! A commit takes the scene to a thread of its own, and the hand and the
//! camera go on meanwhile. What the tools draw is asked of the scene every
//! frame, and it is the same questions as long as nothing changes but the
//! view. So the frame before a commit leaves is drawn through a
//! [`Recording`], which passes each question on and keeps the answer, and
//! the frames until the scene is back are drawn from an [`Away`], which has
//! the answers and no scene.
//!
//! The answers are from before the edit reached the stage, but with the
//! hand's preview still up, so they are what the stage will say.

use crate::{LiveJoin, PictureJob, Scene, Sculpt, ShapesCopy, TakenBack};
use ovrig_core::Transaction;
use ovrig_types::math;
use ovrig_types::{
    AnimLayer, BadRig, Change, Channel, CompositionArc, ControlFrame, CurveEdit, CurveInfo,
    Deformer, Error, ExecOp, FileLayer, FiringShape, FrameState, GuideLine, Key, LayerInfo,
    LayerText, Limb, Matrix4, MeshHit, MeshMaterials, MeshTopology, MoverInfo, OperatorType,
    Opinion, PathId, Picker, PictureFile, Pose, PoseGoal, PoseInterpolator, PosePacket, PoseReader,
    PrimInfo, ProfileReport, PropertyInfo, Result, Rgba, RootAssets, SculptNews, SculptResult,
    SculptTarget, Shape, ShapeDeltas, ShapeResult, SkinClip, SkinLayout, SkinResult, SpaceSwitch,
    StackOpinion, Status, Subset, SubsetElement, SurfaceReach, TextError, TextLayer, TimeRange,
    TouchFace, TouchHit, TouchMesh, TouchRegion, ValueInfo, WeightNode,
};
use std::any::Any;
use std::cell::{Cell, RefCell};
use std::collections::hash_map::DefaultHasher;
use std::collections::{BTreeSet, HashMap};
use std::hash::{Hash, Hasher};
use std::sync::{Arc, Mutex};

/// The most of an answer that is kept, in bytes: a mesh's million points are
/// asked for once and not for each frame, and copying them would hold the
/// frame the hand lets go in.
const KEPT: usize = 4 << 20;

/// An argument, as far as telling one question from another goes.
pub(crate) trait Ask {
    fn mark(&self, to: &mut DefaultHasher);
    /// The prim it names, if it is one: what an [`Asked`] is made of.
    fn path(&self) -> Option<PathId> {
        None
    }
}

impl Ask for PathId {
    fn mark(&self, to: &mut DefaultHasher) {
        self.hash(to);
    }
    fn path(&self) -> Option<PathId> {
        Some(*self)
    }
}

macro_rules! ask_as_hashed {
    ($($ty:ty),*) => {$(
        impl Ask for $ty {
            fn mark(&self, to: &mut DefaultHasher) {
                self.hash(to);
            }
        }
    )*};
}
ask_as_hashed!(u32, i32, bool, &str, String);

impl Ask for f64 {
    fn mark(&self, to: &mut DefaultHasher) {
        self.to_bits().hash(to);
    }
}

impl Ask for SubsetElement {
    fn mark(&self, to: &mut DefaultHasher) {
        (*self as i32).hash(to);
    }
}

impl Ask for CurveEdit {
    fn mark(&self, to: &mut DefaultHasher) {
        format!("{self:?}").hash(to);
    }
}

impl Ask for &CurveEdit {
    fn mark(&self, to: &mut DefaultHasher) {
        (**self).mark(to);
    }
}

impl<const N: usize> Ask for [f64; N] {
    fn mark(&self, to: &mut DefaultHasher) {
        self.iter().for_each(|v| v.mark(to));
    }
}

impl<A: Ask> Ask for Option<A> {
    fn mark(&self, to: &mut DefaultHasher) {
        self.is_some().hash(to);
        self.iter().for_each(|v| v.mark(to));
    }
}

impl<A: Ask> Ask for &[A] {
    fn mark(&self, to: &mut DefaultHasher) {
        self.len().hash(to);
        self.iter().for_each(|v| v.mark(to));
    }
}

impl<A: Ask> Ask for Vec<A> {
    fn mark(&self, to: &mut DefaultHasher) {
        self.as_slice().mark(to);
    }
}

impl<A: Ask, B: Ask> Ask for (A, B) {
    fn mark(&self, to: &mut DefaultHasher) {
        self.0.mark(to);
        self.1.mark(to);
    }
}

pub(crate) fn asked(arguments: &[&dyn Ask]) -> u64 {
    let mut to = DefaultHasher::new();
    arguments.iter().for_each(|a| a.mark(&mut to));
    to.finish()
}

/// An answer: what stands for it when there is none, and what a copy costs.
pub(crate) trait Answer: Clone + Send + 'static {
    fn none() -> Self;
    fn bytes(&self) -> usize {
        std::mem::size_of::<Self>()
    }
}

macro_rules! answer_by_default {
    ($($ty:ty),*) => {$(
        impl Answer for $ty {
            fn none() -> Self {
                <$ty>::default()
            }
        }
    )*};
}
answer_by_default!(
    bool,
    u64,
    usize,
    f64,
    String,
    RootAssets,
    SurfaceReach,
    MeshMaterials
);

impl<T: Clone + Send + 'static> Answer for Vec<T> {
    fn none() -> Self {
        Vec::new()
    }
    fn bytes(&self) -> usize {
        std::mem::size_of_val(self.as_slice())
    }
}

/// How much an optional answer holds: an array of it is what weighs.
trait Weigh {
    fn weigh(&self) -> usize;
}

impl<T: Clone + Send + 'static> Answer for Option<T> {
    fn none() -> Self {
        None
    }
    fn bytes(&self) -> usize {
        let any = self as &dyn Any;
        any.downcast_ref::<Option<Vec<f32>>>()
            .and_then(|v| v.as_ref().map(Weigh::weigh))
            .or_else(|| {
                any.downcast_ref::<Option<Vec<f64>>>()
                    .and_then(|v| v.as_ref().map(Weigh::weigh))
            })
            .or_else(|| {
                any.downcast_ref::<Option<MeshTopology>>()
                    .and_then(|v| v.as_ref().map(Weigh::weigh))
            })
            .unwrap_or(std::mem::size_of::<Self>())
    }
}

impl<T> Weigh for Vec<T> {
    fn weigh(&self) -> usize {
        std::mem::size_of_val(self.as_slice())
    }
}

impl Weigh for MeshTopology {
    fn weigh(&self) -> usize {
        self.counts.weigh() + self.indices.weigh()
    }
}

impl<T: Clone + Send + 'static> Answer for Result<T> {
    fn none() -> Self {
        refused()
    }
}

impl<A: Answer, B: Answer> Answer for (A, B) {
    fn none() -> Self {
        (A::none(), B::none())
    }
    fn bytes(&self) -> usize {
        self.0.bytes() + self.1.bytes()
    }
}

fn refused<T>() -> Result<T> {
    Err(Error::new(
        Status::Unavailable,
        "the scene is away with a commit",
    ))
}

/// Each answer by what was asked: the method and its arguments.
type Said = HashMap<(&'static str, u64), Box<dyn Any + Send>>;

/// Attributes and the numbers they are previewed at.
type Overrides = Vec<(PathId, Vec<f64>)>;

/// The answers a [`Recording`] heard.
#[derive(Default)]
pub struct Memo {
    said: RefCell<Said>,
    /// The points last asked about against an eye, and whether each is
    /// hidden: a view that has turned a little hides nearly the same.
    hidden: RefCell<(u64, Vec<bool>)>,
    /// The scene was written to after it had answered.
    spoilt: Cell<bool>,
}

impl std::fmt::Debug for Memo {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Memo")
            .field("answers", &self.said.borrow().len())
            .field("spoilt", &self.spoilt.get())
            .finish()
    }
}

impl Memo {
    pub(crate) fn keep<T: Answer>(&self, name: &'static str, asked: u64, said: &T) {
        if said.bytes() <= KEPT {
            self.said
                .borrow_mut()
                .insert((name, asked), Box::new(said.clone()));
        }
    }

    pub(crate) fn recall<T: Answer>(&self, name: &'static str, asked: u64) -> Option<T> {
        self.said
            .borrow()
            .get(&(name, asked))
            .and_then(|said| said.downcast_ref::<T>())
            .cloned()
    }

    fn spoil(&self) {
        self.spoilt.set(true);
    }

    /// Whether the answers still hold: nothing wrote to the scene while it
    /// was giving them.
    pub fn holds(&self) -> bool {
        !self.spoilt.get() && !self.said.borrow().is_empty()
    }

    /// Takes the answers of another, the newer over its own.
    pub fn absorb(&self, other: Memo) {
        self.said.borrow_mut().extend(other.said.into_inner());
    }
}

/// A question an [`Away`] had no answer to, which the thread that has the
/// scene can ask it there ([`Asked::answer`]): those a frame asks once a
/// drag has ended that it did not ask during the drag.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Asked {
    /// [`Scene::control_frame`].
    ControlFrame(PathId),
    /// [`Scene::path_text`].
    PathText(PathId),
    /// [`Scene::touch_polygons`].
    TouchPolygons(PathId),
    /// [`Scene::touch_meshes`].
    TouchMeshes,
}

impl Asked {
    /// The question of that name with those arguments, if it is one of
    /// these.
    fn of(name: &str, arguments: &[&dyn Ask]) -> Option<Asked> {
        let path = match arguments {
            [one] => one.path(),
            _ => None,
        };
        match (name, path) {
            ("control_frame", Some(id)) => Some(Asked::ControlFrame(id)),
            ("path_text", Some(id)) => Some(Asked::PathText(id)),
            ("touch_polygons", Some(id)) => Some(Asked::TouchPolygons(id)),
            ("touch_meshes", None) if arguments.is_empty() => Some(Asked::TouchMeshes),
            _ => None,
        }
    }

    /// Asks the scene and keeps what it says in `memo`, for the stand-in
    /// that was asked ([`Left::answers`]).
    pub fn answer(&self, scene: &mut dyn Scene, memo: &Memo) {
        match self {
            Asked::ControlFrame(id) => {
                let said = scene.control_frame(*id);
                memo.keep("control_frame", asked(&[id as &dyn Ask]), &said);
            }
            Asked::PathText(id) => {
                let said = scene.path_text(*id);
                memo.keep("path_text", asked(&[id as &dyn Ask]), &said);
            }
            Asked::TouchPolygons(id) => {
                let said = scene.touch_polygons(*id);
                memo.keep("touch_polygons", asked(&[id as &dyn Ask]), &said);
            }
            Asked::TouchMeshes => memo.keep("touch_meshes", asked(&[]), &scene.touch_meshes()),
        }
    }
}

/// What was asked of an [`Away`] that it could not do, for when the scene is
/// back.
#[derive(Debug, Default)]
pub struct Left {
    /// Preview overrides and the time they are keyed at.
    pub overrides: Option<(Overrides, f64)>,
    /// Curves to preview.
    pub curves: Option<Vec<(PathId, CurveEdit)>>,
    /// The questions there was no answer to. What asked them has drawn
    /// without, and is to ask again.
    pub missed: BTreeSet<&'static str>,
    /// The other way round: the pose the scene has already made of the
    /// commits, while it reads the rest of what they changed.
    pub pose: Option<PosePacket>,
    /// When the hand gave the values in `overrides`: how late their pose is
    /// shown is counted from it.
    pub given: Option<std::time::Instant>,
    /// When the hand gave the values `pose` was made of.
    pub pose_given: Option<std::time::Instant>,
    /// Which of a drag's values those in `overrides` and `curves` are, once
    /// who had them given has said: a thread that poses them takes them
    /// only then, so a pose is never said to be of other values than it is.
    pub number: Option<u64>,
    /// Which of them `pose` was made of.
    pub pose_number: Option<u64>,
    /// The questions without an answer that the scene can be asked where
    /// it is, by a thread that does so ([`Asked::answer`]).
    pub asked: Vec<Asked>,
    /// What it said to them: the stand-in says so from then on.
    pub answers: Option<Memo>,
    /// Such a thread is about to answer, and the frame that asked is kept
    /// back until it has: a question it can answer is not `missed`.
    pub answering: bool,
    /// The pose is no longer the one the stand-in was told of: what can be
    /// asked where the scene is, is, and what it was told before is not
    /// said for it.
    pub renewed: bool,
}

/// A scene that keeps what it says, for an [`Away`] to say again.
pub struct Recording<'a> {
    scene: &'a mut dyn Scene,
    memo: Memo,
}

impl<'a> Recording<'a> {
    /// Asks this scene.
    pub fn new(scene: &'a mut dyn Scene) -> Recording<'a> {
        let recording = Recording {
            scene,
            memo: Memo::default(),
        };
        // Every tool goes by this, some only now and then.
        recording.authored();
        recording
    }

    /// What it said.
    pub fn into_memo(self) -> Memo {
        self.memo
    }
}

/// What stands where the scene was while a commit has it. It says what the
/// scene last said, takes no edit, and keeps a preview asked of it for the
/// scene to show when it is back.
#[derive(Debug)]
pub struct Away {
    range: TimeRange,
    memo: Memo,
    left: Arc<Mutex<Left>>,
    /// The previews it was last given: those are the values of their
    /// attributes, whatever the scene said before.
    given: Vec<(PathId, Vec<f64>)>,
}

impl Away {
    /// A stand-in for a scene with this frame range, which knows nothing.
    pub fn new(range: TimeRange) -> Away {
        Away::recalling(range, Memo::default())
    }

    /// A stand-in that says what the scene said.
    pub fn recalling(range: TimeRange, memo: Memo) -> Away {
        Away {
            range,
            memo,
            left: Arc::default(),
            given: Vec::new(),
        }
    }

    /// What it was asked and could not do, filled in as it is asked.
    pub fn left(&self) -> Arc<Mutex<Left>> {
        self.left.clone()
    }

    fn note(&self, what: impl FnOnce(&mut Left)) {
        if let Ok(mut left) = self.left.lock() {
            what(&mut left);
        }
    }

    fn say<T: Answer>(&self, name: &'static str, arguments: &[&dyn Ask]) -> T {
        let asked = asked(arguments);
        let ask = Asked::of(name, arguments);
        let renewed = ask.is_some() && self.left.lock().is_ok_and(|left| left.renewed);
        let old = self.memo.recall::<T>(name, asked);
        if !renewed {
            if let Some(said) = old {
                return said;
            }
        }
        // Not said before the scene left, or of a pose that is gone: said
        // since, where it is, or asked there if it can be. With nobody
        // there to answer, what was said of the older pose is better than
        // nothing: a handle a little behind, not none.
        let old = old.filter(|_| renewed);
        let mut since = None;
        self.note(|left| {
            since = (left.answers.as_ref()).and_then(|memo| memo.recall::<T>(name, asked));
            if since.is_some() {
                return;
            }
            if let Some(ask) = ask.filter(|_| left.answering || old.is_none()) {
                if !left.asked.contains(&ask) {
                    left.asked.push(ask);
                }
            }
            if !(left.answering && ask.is_some()) && old.is_none() {
                left.missed.insert(name);
            }
        });
        since.or(old).unwrap_or_else(T::none)
    }
}

/// The scene's questions, each as [`Recording`] passes it on and [`Away`]
/// answers it.
macro_rules! questions {
    (
        shared { $(fn $s:ident($sme:ident $(, $sa:ident: $st:ty)*) -> $so:ty;)* }
        exclusive { $(fn $x:ident($xme:ident $(, $xa:ident: $xt:ty)*) -> $xo:ty;)* }
        recording { $($recording:tt)* }
        away { $($away:tt)* }
    ) => {
        impl Scene for Recording<'_> {
            $(fn $s(&$sme $(, $sa: $st)*) -> $so {
                let said = $sme.scene.$s($($sa),*);
                $sme.memo.keep(stringify!($s), asked(&[$(&$sa),*]), &said);
                said
            })*
            $(fn $x(&mut $xme $(, $xa: $xt)*) -> $xo {
                let said = $xme.scene.$x($($xa),*);
                $xme.memo.keep(stringify!($x), asked(&[$(&$xa),*]), &said);
                said
            })*
            $($recording)*
        }

        impl Scene for Away {
            $(fn $s(&$sme $(, $sa: $st)*) -> $so {
                $sme.say(stringify!($s), &[$(&$sa),*])
            })*
            $(fn $x(&mut $xme $(, $xa: $xt)*) -> $xo {
                $xme.say(stringify!($x), &[$(&$xa),*])
            })*
            $($away)*
        }
    };
}

questions! {
    shared {
        fn path_text(self, id: PathId) -> Result<String>;
        fn overriding(self) -> bool;
        fn rigs(self) -> Vec<PathId>;
        fn movers(self, rig: PathId) -> Vec<MoverInfo>;
        fn layers(self) -> Vec<String>;
        fn authored(self) -> u64;
        fn control_frame(self, mover: PathId) -> Result<ControlFrame>;
        fn key_times(self, prims: &[PathId]) -> Vec<f64>;
        fn curve(self, attribute: PathId) -> Option<CurveInfo>;
        fn curve_keys(self, attribute: PathId) -> Vec<Key>;
        fn curve_values(self, attribute: PathId, start: f64, end: f64, count: u32) -> Vec<f64>;
        fn curve_preview(self, attribute: PathId, edit: &CurveEdit, start: f64, end: f64, count: u32) -> Option<(Vec<Key>, Vec<f64>)>;
        fn live_supported(self) -> bool;
        fn live_joined(self) -> bool;
        fn live_carries_curves(self) -> bool;
        fn display_name(self, prim: PathId) -> String;
    }
    exclusive {
        fn path_id(self, path: &str) -> Result<PathId>;
        fn pickers(self) -> Vec<Picker>;
        fn controls(self, scope: PathId) -> Vec<PathId>;
        fn control_drawn(self, control: PathId) -> bool;
        fn controls_drawn(self, controls: &[PathId]) -> Vec<bool>;
        fn pose_channels(self, prim: PathId, authored_only: bool) -> Vec<PathId>;
        fn channels(self, prim: PathId) -> Vec<Channel>;
        fn controls_visible(self, scope: PathId) -> bool;
        fn limbs(self) -> Vec<Limb>;
        fn published_values(self, property: PathId) -> Option<Vec<f64>>;
        fn layer_tree(self) -> Vec<LayerInfo>;
        fn file_layers(self) -> Vec<FileLayer>;
        fn root_assets(self) -> RootAssets;
        fn deformers(self) -> Vec<Deformer>;
        fn opinions(self, prim: PathId) -> Vec<Opinion>;
        fn opinion_stacks(self, prim: PathId) -> Vec<StackOpinion>;
        fn text_layers(self) -> Vec<TextLayer>;
        fn prim_children(self, parent: Option<PathId>) -> Vec<PrimInfo>;
        fn prim_info(self, prim: PathId) -> Option<PrimInfo>;
        fn properties(self, prim: PathId) -> Vec<PropertyInfo>;
        fn value_info(self, attribute: PathId) -> Option<ValueInfo>;
        fn value_texts(self, attribute: PathId) -> Option<Vec<String>>;
        fn value_choices(self, attribute: PathId) -> Vec<String>;
        fn value_triples(self, attribute: PathId) -> Option<Vec<f32>>;
        fn prim_world(self, prim: PathId, held: &[(PathId, Vec<f64>)]) -> Option<Matrix4>;
        fn drawn_meshes(self) -> Vec<PathId>;
        fn schema_properties(self, prim: PathId) -> Vec<PathId>;
        fn property_links(self, property: PathId) -> Vec<PathId>;
        fn prim_types(self) -> Vec<String>;
        fn arcs(self, prim: PathId) -> Vec<CompositionArc>;
        fn arc_targets(self, asset: &str, class_only: bool) -> Result<Vec<String>>;
        fn space_switches(self) -> Vec<SpaceSwitch>;
        fn touch_regions(self) -> Vec<TouchRegion>;
        fn bounds(self) -> Option<(math::Vec3, math::Vec3)>;
        fn touch_meshes(self) -> Vec<TouchMesh>;
        fn guide_lines(self) -> Vec<GuideLine>;
        fn operator_types(self) -> Vec<OperatorType>;
        fn weight_tree(self, mover: PathId) -> Vec<WeightNode>;
        fn weight_field(self, mover: PathId, node: Option<PathId>) -> Option<Vec<f32>>;
        fn points_along(self, mesh: PathId, face: u32, center: math::Vec3, radius: f64) -> SurfaceReach;
        fn points_from(self, mesh: PathId, sources: &[u32], radius: f64, along_surface: bool) -> Vec<(u32, f32)>;
        fn mesh_points(self, mesh: PathId) -> Vec<[f32; 3]>;
        fn mesh_topology(self, mesh: PathId) -> Option<MeshTopology>;
        fn mesh_materials(self, mesh: PathId) -> MeshMaterials;
        fn mesh_st(self, mesh: PathId, name: &str) -> (Vec<[f32; 2]>, bool);
        fn mesh_ring(self, mesh: PathId, element: SubsetElement, indices: &[i32], shrink: bool) -> Vec<i32>;
        fn mesh_mirror(self, mesh: PathId, element: SubsetElement, axis: u32, indices: &[i32]) -> (Vec<i32>, usize);
        fn heat_layer(self, mesh: PathId, per_face: bool) -> Option<(String, u32, u32)>;
        fn subsets(self, mesh: PathId) -> Vec<Subset>;
        fn subset_indices(self, subset: PathId) -> Vec<i32>;
        fn shape_mover(self, mesh: PathId) -> Option<PathId>;
        fn shapes_off(self, shapes: &[PathId]) -> Result<Vec<(PathId, Vec<f64>)>>;
        fn shape_movers(self, mesh: PathId) -> Vec<PathId>;
        fn shapes(self, mover: PathId) -> Vec<Shape>;
        fn pose_goal(self, pose: PathId, amount: f64) -> Result<PoseGoal>;
        fn pose_weights(self, pose: PathId) -> Result<Vec<f32>>;
        fn pose_known(self, pose: PathId) -> bool;
        fn shape_deltas(self, sample: PathId) -> Option<ShapeDeltas>;
        fn firing(self, mesh: PathId, points: &[u32]) -> Vec<FiringShape>;
        fn skin_influences(self, mover: PathId) -> Vec<PathId>;
        fn skin_weights(self, mover: PathId, influence: u32) -> Option<Vec<f32>>;
        fn skin_clip(self, mover: PathId, influences: &[u32]) -> Option<SkinClip>;
        fn skin_totals(self, mover: PathId) -> Option<Vec<f32>>;
        fn skin_layout(self, mover: PathId) -> Option<SkinLayout>;
        fn touch_polygons(self, region: PathId) -> Vec<Vec<math::Vec3>>;
        fn touch_faces(self, region: PathId) -> Vec<TouchFace>;
        fn touch_outline(self, region: PathId) -> Vec<(math::Vec3, math::Vec3)>;
        fn anim_layers(self) -> Vec<AnimLayer>;
        fn anim_layer_movers(self, layer: PathId) -> Vec<PathId>;
        fn pose_interpolators(self) -> Vec<PoseInterpolator>;
        fn interpolator_poses(self, interpolator: PathId) -> Vec<Pose>;
        fn pose_readers(self, interpolator: PathId) -> Vec<PoseReader>;
        fn exec_stack(self, rig: PathId) -> Vec<ExecOp>;
        fn placed_prims(self, prim: PathId) -> Vec<PathId>;
    }
    recording {
    fn attribute_value(&self, attribute: PathId) -> Option<Vec<f64>> {
        let said = self.scene.attribute_value(attribute);
        self.memo.keep("attribute_value", asked(&[&attribute]), &said);
        said
    }

    fn touch_occluded(&mut self, eye: math::Vec3, points: &[math::Vec3]) -> Vec<bool> {
        let hidden = self.scene.touch_occluded(eye, points);
        *self.memo.hidden.borrow_mut() = (asked(&[&points]), hidden.clone());
        hidden
    }

    fn touch_cast(&mut self, origin: math::Vec3, direction: math::Vec3) -> Option<TouchHit> {
        self.scene.touch_cast(origin, direction)
    }

    fn mesh_cast(&mut self, origin: math::Vec3, direction: math::Vec3) -> Option<MeshHit> {
        self.scene.mesh_cast(origin, direction)
    }

    // A mesh in hand needs no scene, so there is nothing of it to recall.
    fn sculpt_open(&mut self, target: &SculptTarget) -> Result<Box<dyn Sculpt>> {
        self.scene.sculpt_open(target)
    }
    fn sculpt_sync(&mut self, sculpt: &mut dyn Sculpt) -> Result<SculptNews> {
        self.scene.sculpt_sync(sculpt)
    }
    fn picture(&self, file: &PictureFile, most: usize) -> Option<PictureJob> {
        self.scene.picture(file, most)
    }
    fn shapes_ahead(&mut self, mesh: PathId) -> Option<Box<dyn FnOnce() + Send>> {
        self.scene.shapes_ahead(mesh)
    }
    fn shapes_copy(&mut self, of: Option<PathId>, milliseconds: f64) -> ShapesCopy {
        self.scene.shapes_copy(of, milliseconds)
    }
    fn sculpt_ahead(&mut self, mesh: PathId) -> Option<Box<dyn FnOnce() + Send>> {
        self.scene.sculpt_ahead(mesh)
    }
    fn shapes_ready(&mut self) -> bool {
        self.scene.shapes_ready()
    }
    fn shapes_done(&mut self) -> Option<Box<dyn FnOnce() + Send>> {
        self.scene.shapes_done()
    }
    fn sculpt_result(&mut self) -> Option<SculptResult> {
        self.scene.sculpt_result()
    }
    fn shape_result(&mut self) -> Option<ShapeResult> {
        self.scene.shape_result()
    }
    fn skin_result(&mut self) -> Option<SkinResult> {
        self.scene.skin_result()
    }

    fn avar_source(&mut self, attribute: PathId) -> PathId {
        let source = self.scene.avar_source(attribute);
        self.memo.keep("avar_source", asked(&[&attribute]), &vec![source]);
        source
    }

    fn set_time(&mut self, time: f64) -> Result<()> {
        self.scene.set_time(time)
    }
    fn take_pose(&mut self) -> Option<PosePacket> {
        self.scene.take_pose()
    }
    fn bad_rig(&mut self) -> Option<BadRig> {
        self.scene.bad_rig()
    }
    fn pose_at(&mut self, time: f64) -> Option<PosePacket> {
        self.scene.pose_at(time)
    }
    fn pose_keyed(&mut self, time: f64, key_time: f64) -> Option<PosePacket> {
        self.scene.pose_keyed(time, key_time)
    }
    fn ghost_layer(&mut self, tints: &[Rgba]) -> Option<(String, Vec<PathId>)> {
        self.scene.ghost_layer(tints)
    }
    fn settle(&mut self, stop: &dyn Fn() -> bool) {
        self.scene.settle(stop)
    }
    fn read_first(&mut self) {
        self.scene.read_first();
    }
    fn evaluate_later(&mut self) {
        self.scene.evaluate_later();
    }
    fn hold_next(&mut self, values: &[(PathId, f64)]) -> Result<()> {
        self.memo.spoil();
        self.scene.hold_next(values)
    }
    fn compile(&mut self) {
        self.memo.spoil();
        self.scene.compile();
    }
    fn compiling(&self) -> bool {
        self.scene.compiling()
    }
    fn compile_done(&self) -> bool {
        self.scene.compile_done()
    }
    fn compiled(&mut self) -> Option<TakenBack> {
        self.memo.spoil();
        self.scene.compiled()
    }
    fn poll_changes(&mut self) -> Vec<Change> {
        self.scene.poll_changes()
    }
    fn warm(&mut self, range: TimeRange, budget_ms: f64) -> u64 {
        self.scene.warm(range, budget_ms)
    }
    fn warm_due(&self) -> bool {
        self.scene.warm_due()
    }
    fn prepare_warm(&mut self) {
        self.scene.prepare_warm();
    }

    fn warm_cost(&self) -> f64 {
        self.scene.warm_cost()
    }
    fn layer_text(&mut self, layer: &str, locate: Option<&str>) -> Result<LayerText> {
        self.scene.layer_text(layer, locate)
    }
    fn flattened_text(&mut self) -> Result<String> {
        self.scene.flattened_text()
    }
    fn profile(&mut self, rig: PathId, samples: u32) -> Result<ProfileReport> {
        self.scene.profile(rig, samples)
    }
    fn last_profile(&self, rig: PathId) -> Option<&ProfileReport> {
        self.scene.last_profile(rig)
    }
    fn write_profile_trace(&mut self, rig: PathId, path: &str) -> Result<()> {
        self.scene.write_profile_trace(rig, path)
    }
    fn frame_states(&self, range: TimeRange) -> Vec<FrameState> {
        self.scene.frame_states(range)
    }
    fn time_range(&self) -> TimeRange {
        self.scene.time_range()
    }
    fn set_overrides(&mut self, values: &[(PathId, Vec<f64>)]) -> Result<()> {
        self.memo.spoil();
        self.scene.set_overrides(values)
    }
    fn set_overrides_keyed(&mut self, values: &[(PathId, Vec<f64>)], key_time: f64) -> Result<()> {
        self.memo.spoil();
        self.scene.set_overrides_keyed(values, key_time)
    }
    fn preview_curves(&mut self, edits: &[(PathId, CurveEdit)]) -> Result<()> {
        self.memo.spoil();
        self.scene.preview_curves(edits)
    }
    fn set_edit_target(&mut self, layer: u32) -> Result<()> {
        self.memo.spoil();
        self.scene.set_edit_target(layer)
    }
    fn lend(&mut self, lent: bool) -> u64 {
        self.scene.lend(lent)
    }
    fn apply(&mut self, transaction: &Transaction) -> Result<()> {
        self.memo.spoil();
        self.scene.apply(transaction)
    }
    fn apply_run(
        &mut self,
        transaction: &Transaction,
        labels: &[String],
        undone: usize,
    ) -> std::result::Result<(), (Option<usize>, Error)> {
        self.memo.spoil();
        self.scene.apply_run(transaction, labels, undone)
    }
    fn undo(&mut self) -> Result<()> {
        self.memo.spoil();
        self.scene.undo()
    }
    fn redo(&mut self) -> Result<()> {
        self.memo.spoil();
        self.scene.redo()
    }
    fn set_controls_visible(&mut self, scope: PathId, visible: bool) -> Result<()> {
        self.memo.spoil();
        self.scene.set_controls_visible(scope, visible)
    }
    fn save_layers(&mut self, paths: &[String]) -> Result<()> {
        self.memo.spoil();
        self.scene.save_layers(paths)
    }
    fn revert_layers(&mut self, check_only: bool) -> Result<()> {
        self.memo.spoil();
        self.scene.revert_layers(check_only)
    }
    fn export_root(&mut self, to: &str, anchor: &str) -> Result<()> {
        self.memo.spoil();
        self.scene.export_root(to, anchor)
    }
    fn adopt_root(&mut self, path: &str) -> Result<()> {
        self.memo.spoil();
        self.scene.adopt_root(path)
    }
    fn join_live(&mut self, join: &LiveJoin) -> Result<()> {
        self.memo.spoil();
        self.scene.join_live(join)
    }
    fn leave_live(&mut self) -> Result<()> {
        self.memo.spoil();
        self.scene.leave_live()
    }
    fn pump_live(&mut self) -> u32 {
        self.memo.spoil();
        self.scene.pump_live()
    }
    fn set_layer_muted(&mut self, layer: u32, muted: bool) -> Result<()> {
        self.memo.spoil();
        self.scene.set_layer_muted(layer, muted)
    }
    fn set_deformers_enabled(&mut self, toggles: &[(PathId, bool)]) -> Result<()> {
        self.memo.spoil();
        self.scene.set_deformers_enabled(toggles)
    }
    fn reset_deformers(&mut self) -> Result<()> {
        self.memo.spoil();
        self.scene.reset_deformers()
    }
    fn apply_layer_text(&mut self, layer: &str, text: &str, label: &str) -> std::result::Result<u32, TextError> {
        self.memo.spoil();
        self.scene.apply_layer_text(layer, text, label)
    }
    }
    away {
    fn time_range(&self) -> TimeRange {
        self.range
    }

    fn attribute_value(&self, attribute: PathId) -> Option<Vec<f64>> {
        // A preview it holds is the value: a panel that shows what a drag
        // is giving goes on with the hand while the scene is away.
        let given = self.given.iter().find(|(id, _)| *id == attribute);
        match given {
            Some((_, value)) => Some(value.clone()),
            None => self.say("attribute_value", &[&attribute]),
        }
    }

    fn touch_occluded(&mut self, _eye: math::Vec3, points: &[math::Vec3]) -> Vec<bool> {
        let hidden = self.memo.hidden.borrow();
        if hidden.0 == asked(&[&points]) {
            hidden.1.clone()
        } else {
            vec![false; points.len()]
        }
    }

    // Nothing is under a pointer until the scene is back.
    fn touch_cast(&mut self, _origin: math::Vec3, _direction: math::Vec3) -> Option<TouchHit> {
        None
    }

    fn mesh_cast(&mut self, _origin: math::Vec3, _direction: math::Vec3) -> Option<MeshHit> {
        None
    }

    fn avar_source(&mut self, attribute: PathId) -> PathId {
        self.memo
            .recall::<Vec<PathId>>("avar_source", asked(&[&attribute]))
            .and_then(|source| source.first().copied())
            .unwrap_or(attribute)
    }

    fn set_overrides(&mut self, values: &[(PathId, Vec<f64>)]) -> Result<()> {
        self.set_overrides_keyed(values, f64::NAN)
    }

    fn set_overrides_keyed(&mut self, values: &[(PathId, Vec<f64>)], key_time: f64) -> Result<()> {
        self.given = values.to_vec();
        self.note(|left| {
            left.overrides = Some((values.to_vec(), key_time));
            left.number = None;
        });
        Ok(())
    }

    fn preview_curves(&mut self, edits: &[(PathId, CurveEdit)]) -> Result<()> {
        self.note(|left| {
            left.curves = Some(edits.to_vec());
            left.number = None;
        });
        Ok(())
    }

    fn sculpt_open(&mut self, _target: &SculptTarget) -> Result<Box<dyn Sculpt>> {
        refused()
    }
    fn sculpt_sync(&mut self, _sculpt: &mut dyn Sculpt) -> Result<SculptNews> {
        refused()
    }

    fn set_time(&mut self, _time: f64) -> Result<()> {
        refused()
    }
    fn take_pose(&mut self) -> Option<PosePacket> {
        None
    }
    fn set_edit_target(&mut self, _layer: u32) -> Result<()> {
        refused()
    }
    fn apply(&mut self, _transaction: &Transaction) -> Result<()> {
        refused()
    }
    fn apply_run(
        &mut self,
        _transaction: &Transaction,
        _labels: &[String],
        _undone: usize,
    ) -> std::result::Result<(), (Option<usize>, Error)> {
        refused().map_err(|error| (None, error))
    }
    fn undo(&mut self) -> Result<()> {
        refused()
    }
    fn redo(&mut self) -> Result<()> {
        refused()
    }
    fn poll_changes(&mut self) -> Vec<Change> {
        Vec::new()
    }
    fn frame_states(&self, _range: TimeRange) -> Vec<FrameState> {
        Vec::new()
    }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::NullScene;

    #[test]
    fn a_scene_away_says_what_it_last_said() {
        let mut scene = NullScene::new();
        let rig = scene.rigs()[0];
        let hand = scene.path_id("/Rig/Arm_L/hand_ctl").unwrap();
        let tx = scene.path_id("/Rig/Arm_L/hand_ctl.avars:tx").unwrap();
        scene.set_overrides(&[(tx, vec![4.0])]).unwrap();
        let (range, authored) = (scene.time_range(), scene.authored());

        let mut asked = Recording::new(&mut scene);
        let movers = asked.movers(rig);
        let info = asked.prim_info(hand);
        let frame = asked.control_frame(hand).unwrap();
        assert_eq!(asked.attribute_value(tx), Some(vec![4.0]));
        assert!(!asked.touch_occluded([0.0; 3], &[[1.0; 3]]).is_empty());
        let memo = asked.into_memo();
        assert!(memo.holds());

        let mut away = Away::recalling(range, memo);
        let left = away.left();
        assert_eq!(away.movers(rig), movers);
        assert_eq!(away.prim_info(hand), info);
        assert_eq!(away.control_frame(hand).unwrap(), frame);
        assert_eq!(away.attribute_value(tx), Some(vec![4.0]), "as previewed");
        assert_eq!(away.authored(), authored);
        assert_eq!(away.time_range(), range);
        // The view may turn meanwhile.
        assert_eq!(away.touch_occluded([9.0; 3], &[[1.0; 3]]).len(), 1);
        assert_eq!(away.mesh_cast([0.0; 3], [0.0, 0.0, 1.0]), None);
        assert!(left.lock().unwrap().missed.is_empty());

        // What it was not asked before it does not know, and says so.
        assert_eq!(away.prim_info(rig), None);
        assert!(away.curve_keys(tx).is_empty());
        let missed = left.lock().unwrap().missed.clone();
        assert_eq!(missed, BTreeSet::from(["curve_keys", "prim_info"]));
    }

    /// What a stand-in was not told before the scene left, the thread that
    /// has the scene can tell it: it is asked there, and says so from then.
    #[test]
    fn a_question_without_an_answer_can_be_asked_where_the_scene_is() {
        let mut scene = NullScene::new();
        let hand = scene.path_id("/Rig/Arm_L/hand_ctl").unwrap();
        let away = Away::new(scene.time_range());
        let left = away.left();
        assert!(away.control_frame(hand).is_err(), "not said");
        assert!(away.rigs().is_empty(), "nor this, which cannot be asked");
        let asked = std::mem::take(&mut left.lock().unwrap().asked);
        assert_eq!(asked, [Asked::ControlFrame(hand)]);
        let missed = std::mem::take(&mut left.lock().unwrap().missed);
        assert_eq!(missed.len(), 2, "with nobody to answer, both: {missed:?}");
        left.lock().unwrap().answering = true;
        assert!(away.control_frame(hand).is_err(), "not said yet");
        assert!(left.lock().unwrap().missed.is_empty(), "but it will be");
        let asked = std::mem::take(&mut left.lock().unwrap().asked);
        let memo = Memo::default();
        asked.iter().for_each(|ask| ask.answer(&mut scene, &memo));
        left.lock().unwrap().answers = Some(memo);
        let said = away.control_frame(hand).unwrap();
        assert_eq!(said.world, scene.control_frame(hand).unwrap().world);
        assert!(left.lock().unwrap().asked.is_empty(), "not asked again");
        assert_eq!(away.control_frame(hand).unwrap().world, said.world);
    }

    /// Once the pose has changed where the scene is, what the stand-in was
    /// told of the old one is not said for the new.
    #[test]
    fn what_was_said_of_an_older_pose_is_not_said_of_the_new_one() {
        let mut scene = NullScene::new();
        let hand = scene.path_id("/Rig/Arm_L/hand_ctl").unwrap();
        let asked = Recording::new(&mut scene);
        asked.control_frame(hand).unwrap();
        let memo = asked.into_memo();
        let away = Away::recalling(scene.time_range(), memo);
        let left = away.left();
        let old = away.control_frame(hand).expect("as it was told").world;
        // The pose changes where the scene is.
        let tx = scene.path_id("/Rig/Arm_L/hand_ctl.avars:tx").unwrap();
        scene.set_overrides(&[(tx, vec![4.0])]).unwrap();
        let new = scene.control_frame(hand).unwrap().world;
        assert_ne!(old, new);
        left.lock().unwrap().renewed = true;
        left.lock().unwrap().answering = true;
        // Until it is answered the older one stands in, in a frame that is
        // not shown, and the question is put.
        assert_eq!(away.control_frame(hand).unwrap().world, old);
        let asked = std::mem::take(&mut left.lock().unwrap().asked);
        assert_eq!(asked, [Asked::ControlFrame(hand)]);
        assert!(left.lock().unwrap().missed.is_empty());
        let memo = Memo::default();
        asked.iter().for_each(|ask| ask.answer(&mut scene, &memo));
        left.lock().unwrap().answers = Some(memo);
        left.lock().unwrap().answering = false;
        assert_eq!(away.control_frame(hand).unwrap().world, new, "the new pose");

        // With nobody to answer, the older one is better than none: a
        // handle a little behind, and nothing counted as missed.
        scene.set_overrides(&[]).unwrap();
        let asked = Recording::new(&mut scene);
        asked.control_frame(hand).unwrap();
        let memo = asked.into_memo();
        let away = Away::recalling(scene.time_range(), memo);
        let left = away.left();
        left.lock().unwrap().renewed = true;
        assert_eq!(away.control_frame(hand).unwrap().world, old);
        assert!(left.lock().unwrap().missed.is_empty());
        assert!(left.lock().unwrap().asked.is_empty());
    }

    #[test]
    fn a_scene_away_keeps_a_preview_and_takes_no_edit() {
        let mut scene = NullScene::new();
        let tx = scene.path_id("/Rig/Arm_L/hand_ctl.avars:tx").unwrap();
        let mut away = Away::new(scene.time_range());
        let left = away.left();
        away.set_overrides(&[(tx, vec![1.0])]).unwrap();
        away.set_overrides(&[(tx, vec![2.0])]).unwrap();
        let kept = left.lock().unwrap().overrides.take().unwrap();
        assert_eq!(kept.0, [(tx, vec![2.0])], "the last asked for");
        assert_eq!(away.attribute_value(tx), Some(vec![2.0]), "which it says");
        assert!(left.lock().unwrap().missed.is_empty());
        let nothing = Transaction {
            label: "Nothing".into(),
            commands: Vec::new(),
        };
        assert_eq!(
            away.apply(&nothing).unwrap_err().status,
            Status::Unavailable
        );
        assert!(away.undo().is_err() && away.redo().is_err());
    }

    #[test]
    fn a_scene_written_to_while_it_answers_is_not_recalled() {
        let mut scene = NullScene::new();
        let tx = scene.path_id("/Rig/Arm_L/hand_ctl.avars:tx").unwrap();
        let mut asked = Recording::new(&mut scene);
        asked.attribute_value(tx);
        asked.set_overrides(&[(tx, vec![3.0])]).unwrap();
        assert!(!asked.into_memo().holds());
        assert_eq!(scene.attribute_value(tx), Some(vec![3.0]), "but it was set");
    }

    /// Left out of the list, a question would fall to the trait's default
    /// and the frame before a commit would draw without its answer.
    #[test]
    fn every_method_of_a_scene_is_passed_on() {
        let methods = |text: &str, from: &str, to: &str| -> BTreeSet<String> {
            // A checkout on Windows ends its lines the other way.
            let text = text.replace("\r\n", "\n");
            let start = text.find(from).expect(from) + from.len();
            let end = start + text[start..].find(to).expect(to);
            text[start..end]
                .lines()
                .filter_map(|line| line.trim_start().strip_prefix("fn "))
                .map(|rest| rest[..rest.find('(').unwrap()].to_string())
                .collect()
        };
        let scene = methods(include_str!("lib.rs"), "\npub trait Scene {", "\n}\n");
        let here = include_str!("recall.rs");
        let mut passed = methods(here, "\n    shared {", "\n    recording {");
        passed.extend(methods(here, "\n    recording {", "\n    away {"));
        assert!(scene.len() > 100, "the trait was found");
        let left_out: Vec<_> = scene.difference(&passed).collect();
        assert!(left_out.is_empty(), "add to recall.rs: {left_out:?}");
    }
}
