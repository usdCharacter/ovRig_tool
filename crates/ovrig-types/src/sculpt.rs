//! What sculpting and painting a mesh is told in: targets, brushes, pen
//! samples and finished strokes (`ovrig/scene.h`, "Sculpting and painting").

use crate::math::Vec3;
use crate::PathId;
use std::sync::Arc;

/// What a brush changes (`ovrig_sculpt_target_t`). Several influences or
/// samples are worked on as one, the first of them leading.
#[derive(Clone, Debug, PartialEq)]
pub enum SculptTarget {
    /// The points a mesh has on the stage.
    Points {
        /// The mesh.
        mesh: PathId,
        /// The time sample worked on, or NaN for the default value.
        time: f64,
    },
    /// The values of a painted weight.
    Weights {
        /// The mover whose composite it is in.
        mover: PathId,
        /// The static weight.
        node: PathId,
    },
    /// The weight some influences of a skin have together. What a brush
    /// adds or takes they share as they already stand at the point, and
    /// evenly where none of them has any. Those that even out do so to each.
    Influence {
        /// The skin mover.
        mover: PathId,
        /// The influences, by their places in the mover's list, each once.
        influences: Vec<u32>,
    },
    /// Samples of blend shapes, by where they have the mesh's points in the
    /// pose shown. A stroke gives each the same offsets, those that together
    /// show as it was drawn. The pose is the scene time and the overrides
    /// then in force: in another it is to be opened anew.
    Shape {
        /// The mesh.
        mesh: PathId,
        /// The samples ([`ShapeSample`]), whole shapes or in-betweens, each
        /// once and all of the one mesh.
        samples: Vec<PathId>,
    },
}

impl SculptTarget {
    /// Whether two are one. The default time is no number, which is not equal
    /// to itself.
    pub fn same(&self, other: &SculptTarget) -> bool {
        match (self, other) {
            (SculptTarget::Points { mesh: m, time: t }, SculptTarget::Points { mesh, time }) => {
                m == mesh && t.to_bits() == time.to_bits()
            }
            _ => self == other,
        }
    }
}

/// What a mesh in hand is (`ovrig_sculpt_info_t`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SculptInfo {
    /// The mesh.
    pub mesh: PathId,
    /// Its points.
    pub points: u32,
    /// Its faces.
    pub faces: u32,
    /// Its points are shown elsewhere than they are authored.
    pub deformed: bool,
    /// The corners of the box round what is shown, in the world.
    pub bounds: [Vec3; 2],
}

/// Where a ray meets a mesh in hand (`ovrig_sculpt_hit_t`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SculptHit {
    /// The face.
    pub face: u32,
    /// The corner of the face nearest the hit.
    pub point: u32,
    /// Where, in the world.
    pub position: Vec3,
    /// The face's outside, at length one.
    pub normal: Vec3,
    /// How far along the ray.
    pub distance: f64,
}

/// How far a point is from a brush (`ovrig_brush_distance_t`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BrushDistance {
    /// In a straight line.
    #[default]
    Volume = 0,
    /// Along the surface.
    Surface = 1,
    /// In a straight line, where the surface joins up.
    Connected = 2,
}

/// The brushes (`ovrig_brush_kind_t`), by the kernels' own names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[allow(missing_docs)]
pub enum BrushKind {
    Grab = 0,
    ElasticGrab = 1,
    Thumb = 2,
    SnakeHook = 3,
    Nudge = 4,
    Twist = 5,
    ScalePoints = 6,
    Draw = 7,
    Layer = 8,
    Clay = 9,
    Inflate = 10,
    Blob = 11,
    Crease = 12,
    Pinch = 13,
    Flatten = 14,
    Fill = 15,
    Scrape = 16,
    SmoothPoints = 17,
    Relax = 18,
    SharpenPoints = 19,
    /// Takes points back to where they are without the shape. This and the
    /// next two are for a [`SculptTarget::Shape`] alone.
    EraseDelta = 20,
    /// Smooths how far the shape has them from there.
    SmoothDelta = 21,
    /// Grows that, or shrinks it when inverted.
    AmplifyDelta = 22,
    Add = 64,
    Subtract = 65,
    Replace = 66,
    Scale = 67,
    Smooth = 68,
    Sharpen = 69,
    Average = 70,
    Gradient = 71,
}

/// A brush's settings (`ovrig_brush_t`).
#[derive(Clone, Debug, PartialEq)]
pub struct Brush {
    /// What it does.
    pub kind: BrushKind,
    /// How it measures.
    pub distance: BrushDistance,
    /// Its reach, in world units.
    pub radius: f32,
    /// How much a dab does.
    pub strength: f32,
    /// The part of the radius that feels all of it.
    pub hardness: f32,
    /// The falloff at even steps from the rim to the centre; empty for a
    /// smooth one.
    pub curve: Vec<f32>,
    /// Between dabs, in radii.
    pub spacing: f32,
    /// Dabs laid while the pen stands still.
    pub dabs_per_second: f32,
    /// How much the pen's pressure sizes it.
    pub pressure_to_radius: f32,
    /// How much the pen's pressure is its strength.
    pub pressure_to_strength: f32,
    /// How much the pen's lean stretches it.
    pub tilt_to_stretch: f32,
    /// It leaves faces turned away alone.
    pub front_faces_only: bool,
    /// It does the opposite.
    pub invert: bool,
    /// Passes a dab, for the brushes that even out.
    pub iterations: u32,
    /// Points: smoothing keeps the volume.
    pub preserve_volume: bool,
    /// Points: how far the plane of the flattening brushes is raised.
    pub plane_offset: f32,
    /// Weights: what it adds, or goes to.
    pub value: f32,
    /// Weights: the far end of a gradient.
    pub end_value: f32,
    /// Weights: going over a point again adds up.
    pub accumulate: bool,
    /// An influence: the point's others take up what it gains or loses.
    pub normalise: bool,
    /// An influence, with `normalise`: the brushes that even out do so to
    /// every influence a point has, and not to the one alone.
    pub all_influences: bool,
    /// An influence: the ones of its skin whose weights are to stay.
    pub locked: Vec<u32>,
    /// Paints the other side of the mesh too, across this axis of it: 0, 1
    /// or 2. An influence paints its partner there.
    pub mirror: Option<u32>,
}

/// How a mesh answers itself across a mirror (`ovrig_sculpt_mirror_t`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SculptMirror {
    /// Points with one on the other side.
    pub paired: u32,
    /// Points on the plane.
    pub seam: u32,
    /// Points with none, which a mirrored stroke does not carry over.
    pub unmatched: u32,
    /// Influences: the ones painted on the other side, in the target's
    /// order. One in the middle is its own.
    pub influences: Vec<u32>,
}

impl Brush {
    /// A brush of a kind with the plainest settings.
    pub fn new(kind: BrushKind, radius: f32) -> Brush {
        Brush {
            kind,
            distance: BrushDistance::Volume,
            radius,
            strength: 1.0,
            hardness: 0.0,
            curve: Vec::new(),
            spacing: 0.25,
            dabs_per_second: 0.0,
            pressure_to_radius: 0.0,
            pressure_to_strength: 0.0,
            tilt_to_stretch: 0.0,
            front_faces_only: false,
            invert: false,
            iterations: 1,
            preserve_volume: false,
            plane_offset: 0.0,
            value: 1.0,
            end_value: 0.0,
            accumulate: false,
            normalise: true,
            all_influences: true,
            locked: Vec::new(),
            mirror: None,
        }
    }
}

/// Where the pen was (`ovrig_brush_sample_t`), in the world.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct BrushSample {
    /// On the surface, or where the pointer has carried it.
    pub position: Vec3,
    /// The surface's normal there, or nought.
    pub normal: Vec3,
    /// The way the eye looks, or nought.
    pub view: Vec3,
    /// The way the pen leans, as long as the sine of how far.
    pub tilt: Vec3,
    /// How hard it is pressed, 0 to 1.
    pub pressure: f32,
    /// What a twist or a scale goes by.
    pub amount: f32,
    /// Seconds, never less than the sample before.
    pub time: f64,
}

/// The points a call changed and their values now (`ovrig_sculpt_change_t`):
/// three numbers a point in the mesh's own space, or a weight.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SculptChange<'a> {
    /// The points, each once.
    pub points: &'a [u32],
    /// Their values, in that order.
    pub values: &'a [f32],
}

/// A skin's table as a mesh in hand has it (`ovrig_skin_rows_t`): a row of
/// slots for each point.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SkinRows<'a> {
    /// Slots a point.
    pub slots: u32,
    /// The influence in each. In a slot of weight zero it means nothing.
    pub influences: &'a [i32],
    /// Its weight.
    pub weights: &'a [f32],
}

impl SkinRows<'_> {
    /// What one point has: each influence and its weight, the free slots
    /// left out.
    pub fn of(&self, point: u32) -> impl Iterator<Item = (u32, f32)> + '_ {
        let slots = self.slots as usize;
        let row = point as usize * slots..(point as usize + 1) * slots;
        let influences = self.influences.get(row.clone()).unwrap_or_default();
        let weights = self.weights.get(row).unwrap_or_default();
        influences
            .iter()
            .zip(weights)
            .filter(|(_, w)| **w > 0.0)
            .map(|(i, w)| (*i as u32, *w))
    }
}

/// The whole rows of a skin's table a stroke changed: `slots` influences
/// and weights for each of its points.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct StrokeRows {
    /// Slots a row.
    pub slots: u32,
    /// As they were.
    pub before: (Vec<i32>, Vec<f32>),
    /// As the stroke left them.
    pub after: (Vec<i32>, Vec<f32>),
    /// The influences the stroke kept, and its landing is to.
    pub locked: Vec<u32>,
}

/// A finished stroke (`ovrig_stroke_t`): what an edit of the stage is made
/// of.
#[derive(Clone, Debug, PartialEq)]
pub struct SculptStroke {
    /// What it is of.
    pub target: SculptTarget,
    /// How many points the mesh has.
    pub point_count: u32,
    /// The points it changed, ascending.
    pub points: Vec<u32>,
    /// Their values as authored, before it: three numbers each, or a
    /// weight.
    pub before: Vec<f32>,
    /// And after.
    pub after: Vec<f32>,
    /// An influence: the point's others take up the difference.
    pub normalise: bool,
    /// An influence, with `normalise`: the points' rows, which is what
    /// lands.
    pub rows: Option<StrokeRows>,
    /// The dabs it was made of.
    pub dabs: u32,
    /// Seconds the brushes worked.
    pub seconds: f64,
    /// A shape: which pose it was made in, for the scene to land it there.
    pub pose: u64,
    /// Several shapes, and a brush that works on the offsets each has: what
    /// it did to them, in the target's order. That is what lands.
    pub own: Vec<ShapeDeltas>,
}

/// How the last stroke landed (`ovrig_sculpt_result_t`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SculptResult {
    /// Points written.
    pub touched: u32,
    /// Points left, their values being no finite numbers.
    pub skipped: u32,
    /// Points something else had changed since the stroke began.
    pub rebased: u32,
    /// The most a value on the stage is from what it was to be.
    pub max_error: f64,
    /// Why it was refused; empty when it landed.
    pub reason: String,
    /// A shape: the points that stay short of where the stroke had them,
    /// ascending. Their error is not in `max_error`.
    pub unreached: Vec<u32>,
    /// A shape: the farthest a point the stroke left alone moved with the
    /// others.
    pub spill: f64,
}

/// How a shape reaches its mesh in the pose it is sculpted in
/// (`ovrig_sculpt_pose_t`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SculptPose {
    /// The part of an offset the mesh shows, at the median.
    pub effect: f32,
    /// How much of each sample is on, in the target's order. One that is off
    /// takes a stroke's offsets too.
    pub parts: Vec<f32>,
    /// The samples that strokes leave out, and why.
    pub refused: Vec<(PathId, String)>,
    /// Points no offset takes where a brush does, ascending.
    pub singular: Vec<u32>,
    /// Points that may stay short of the brush: all the way would take an
    /// offset out of all proportion.
    pub limited: Vec<u32>,
    /// Seconds it took to find out.
    pub seconds: f64,
}

/// One sample of a [`Shape`] (`ovrig_shape_sample_t`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShapeSample {
    /// The sample, which a [`SculptTarget::Shape`] is opened on.
    pub prim: PathId,
    /// The weight at which it is the whole shape.
    pub activation: f32,
}

/// A blend shape of a mesh (`ovrig_shape_t`).
#[derive(Clone, Debug, PartialEq)]
pub struct Shape {
    /// Its prim.
    pub prim: PathId,
    /// The prim's name.
    pub name: String,
    /// Its weight in the pose shown.
    pub weight: f32,
    /// The attribute the weight is, which an override holds on at 1 and
    /// mutes at 0.
    pub weight_attr: PathId,
    /// The prim the weight is connected to, a pose for one.
    pub driver: Option<PathId>,
    /// The interpolator that pose is of.
    pub interpolator: Option<PathId>,
    /// The shape of the same mover for the other side of the body.
    pub partner: Option<PathId>,
    /// Whether it is turned on ([`ShapeEdit::Turn`]).
    pub on: bool,
    /// The shapes a combination takes its weight from.
    pub combined: Vec<PathId>,
    /// By activation.
    pub samples: Vec<ShapeSample>,
}

/// A shape that is on in the pose shown (`ovrig_firing_shape_t`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FiringShape {
    /// The shape.
    pub shape: PathId,
    /// How much of it.
    pub weight: f32,
    /// The pose that drives it. A combination has none of its own.
    pub pose: Option<PathId>,
    /// The longest it adds on the points asked about, before what moves
    /// them after it.
    pub offset: f32,
}

/// What reading the stage again found to be others.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SculptNews {
    /// Where the points are shown.
    pub moved: bool,
    /// The values, or the points as authored.
    pub values: bool,
}

/// An edit of a mesh's shapes (`ovrig_shape_op_t`). What it made, or why it
/// was refused, `Scene::shape_result` says once it has landed. One of several
/// does what it can: it is refused when none of them can take it, and else
/// the result says which could not.
#[derive(Clone, Debug, PartialEq)]
pub enum ShapeEdit {
    /// A shape, off and with nothing in it.
    Create {
        /// The mesh it is for.
        mesh: PathId,
        /// Its name, made unique.
        name: String,
        /// The shapes it is on as far as, as in [`ShapeEdit::Combine`], or
        /// none.
        shapes: Vec<PathId>,
        /// By the least of their weights, and not their product.
        minimum: bool,
    },
    /// One that a new pose where the rig now is drives.
    CreateAtPose {
        /// The mesh it is for.
        mesh: PathId,
        /// The joint or control the pose goes by, or the joint that has
        /// turned most.
        driver: Option<PathId>,
        /// The name of the shape and the pose.
        name: String,
    },
    /// A sample with what the shape already is at a weight.
    InBetween {
        /// The shape.
        shape: PathId,
        /// The weight.
        activation: f32,
    },
    /// Another name.
    Rename {
        /// The shape.
        shape: PathId,
        /// The name.
        name: String,
    },
    /// Copies that nothing drives.
    Duplicate {
        /// Each shape and its copy's name.
        shapes: Vec<(PathId, String)>,
    },
    /// Takes shapes and in-betweens away.
    Remove {
        /// Which.
        prims: Vec<PathId>,
    },
    /// Turns shapes off for good, and on again as they were driven. The rig
    /// compiles again: only to look, override [`Shape::weight_attr`].
    Turn {
        /// The shapes.
        shapes: Vec<PathId>,
        /// Which way.
        on: bool,
    },
    /// Has a shape be on as far as others are together.
    Combine {
        /// The shape.
        shape: PathId,
        /// The others, two or more.
        shapes: Vec<PathId>,
        /// By the least of their weights, and not their product.
        minimum: bool,
    },
    /// Reflects samples across the mesh at rest.
    Mirror {
        /// Each sample, and the one the outcome goes to, or itself.
        samples: Vec<(PathId, Option<PathId>)>,
        /// Across x, y or z: 0, 1 or 2.
        axis: u32,
        /// Each side goes to the other, and not one onto the other.
        flip: bool,
        /// The side copied is that of the greater coordinates.
        from_positive: bool,
    },
    /// Gives samples offsets that `Scene::shape_deltas` answered.
    Paste {
        /// Each sample and its offsets.
        samples: Vec<(PathId, Arc<ShapeDeltas>)>,
        /// On top of what it has, and not in place of it.
        add: bool,
        /// Only those of these points, and none leaves the rest as they are:
        /// one that what is given has nothing for loses its offset, but not
        /// with `add`. Empty for the whole of it.
        points: Arc<[u32]>,
    },
    /// Takes offsets of samples away.
    Clear {
        /// The samples.
        samples: Vec<PathId>,
        /// Of these points, or empty for all.
        points: Arc<[u32]>,
    },
    /// Makes the offsets of samples so many times as long. What it will look
    /// like `Sculpt::scaled` shows.
    Scale {
        /// The samples.
        samples: Vec<PathId>,
        /// How many times.
        factor: f32,
        /// Of these points, or empty for all.
        points: Arc<[u32]>,
    },
    /// Drops the smallest offsets of samples.
    Prune {
        /// The samples.
        samples: Vec<PathId>,
        /// Those no longer than this.
        tolerance: f32,
    },
    /// Authors what `Scene::pose_goal` answers.
    GoToPose {
        /// The pose.
        pose: PathId,
        /// How much of the way.
        amount: f64,
    },
}

/// What the last [`ShapeEdit`] did (`ovrig_shape_result_t`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ShapeResult {
    /// Why it was refused; empty when it landed.
    pub reason: String,
    /// What it made or changed, by its name now, or the first of it.
    pub prim: Option<PathId>,
    /// How each thing it was given fared, in that order.
    pub items: Vec<ShapeItem>,
    /// [`ShapeEdit::CreateAtPose`]: the new pose.
    pub pose: Option<PathId>,
    /// And the pose whose weight it changes most, somewhere on the ways
    /// between any two of the poses and the rest that is not its own.
    pub most_changed: Option<PathId>,
    /// By how much, up or down. Over one, the weight runs past where it
    /// should be. Negative where it is not known.
    pub largest_change: f32,
    /// [`ShapeEdit::GoToPose`]: the weight the pose has at its end.
    pub weight: f32,
}

/// How one of the things a [`ShapeEdit`] was given fared
/// (`ovrig_shape_item_t`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ShapeItem {
    /// The shape or the sample.
    pub of: PathId,
    /// What was made of it or changed, by its name now.
    pub prim: Option<PathId>,
    /// Why it could not be done, or empty.
    pub reason: String,
    /// An edit of offsets: the points the sample then moves.
    pub touched: u32,
    /// The one before it that has the same offsets, whose edit was its too.
    pub shared: Option<PathId>,
    /// And of a mirror those whose offset has no other side to go to.
    pub unmatched: Vec<u32>,
}

/// A shape's name on the other side of the body.
pub fn other_side(name: &str) -> Option<String> {
    const SIDES: [(&str, &str); 4] = [("l", "r"), ("L", "R"), ("left", "right"), ("Left", "Right")];
    let mut words: Vec<&str> = name.split('_').collect();
    let (at, other) = words.iter().enumerate().find_map(|(at, word)| {
        SIDES.iter().find_map(|(a, b)| match word {
            word if word == a => Some((at, *b)),
            word if word == b => Some((at, *a)),
            _ => None,
        })
    })?;
    words[at] = other;
    Some(words.join("_"))
}

/// An edit of what some influences of a skin have on its points
/// (`ovrig_skin_op_t`). Influences that are locked keep what they have, and
/// the others of a point take up what those gain or lose. How it went
/// `Scene::skin_result` says once it has landed.
#[derive(Clone, Debug, PartialEq)]
pub enum SkinEdit {
    /// Takes them off the skin. What they had goes to the others at the
    /// point, or where there is none to those nearby.
    Remove,
    /// Drops their smallest weights.
    Prune {
        /// Those below this.
        tolerance: f32,
    },
    /// Evens each out over the mesh.
    Smooth {
        /// How much of the way to what is round a point, 0 to 1.
        strength: f32,
        /// How many times over.
        iterations: u32,
    },
    /// Gives each one's partner across the mesh at rest what it has, from the
    /// side where it has most.
    Mirror {
        /// Across x, y or z: 0, 1 or 2.
        axis: u32,
        /// For one in the middle, and a pair that are both given: the side of
        /// the greater coordinates is copied.
        from_positive: bool,
    },
    /// Gives them weights that `Scene::skin_clip` answered.
    Paste {
        /// The weights: the first for the first of as many influences, and
        /// their total for any other number, shared as a stroke's is.
        clip: Arc<SkinClip>,
    },
}

/// The weights some influences have, to keep and paste
/// (`ovrig_skin_clip_t`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SkinClip {
    /// The influences they were copied from.
    pub influences: Vec<u32>,
    /// How many points the mesh has.
    pub point_count: u32,
    /// Those that any of them has weight on, ascending.
    pub points: Vec<u32>,
    /// A weight for each influence on the first of them, then on the next.
    pub weights: Vec<f32>,
}

/// What the last [`SkinEdit`] did (`ovrig_skin_result_t`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SkinResult {
    /// Why it was refused; empty when it landed.
    pub reason: String,
    /// How each influence it was given fared, in that order.
    pub items: Vec<SkinItem>,
    /// The points whose weights it changed.
    pub touched: u32,
    /// The points where it could not be done, or not all of it, as nothing
    /// unlocked was there or near to take the weight, ascending.
    pub unreached: Vec<u32>,
}

/// How one of the influences a [`SkinEdit`] was given fared.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SkinItem {
    /// The influence.
    pub influence: u32,
    /// Why it could not be done, or empty.
    pub reason: String,
    /// The points where its weight, or its partner's, is another.
    pub touched: u32,
}

/// What an influence has on some points (`ovrig_skin_share_t`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SkinShare {
    /// The influence.
    pub influence: u32,
    /// How many of the points it has weight on.
    pub points: u32,
    /// Its weight on all of them, at the mean.
    pub mean: f32,
    /// Its greatest.
    pub most: f32,
}

/// The way to a pose (`ovrig_pose_goal_t`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PoseGoal {
    /// The controls and where they go, to override or to author.
    pub values: Vec<(PathId, f64)>,
    /// The controls that cannot be moved, and why.
    pub refused: Vec<(PathId, String)>,
    /// The weight the pose has all the way there.
    pub weight: f32,
    /// And with the values it recorded, which a rig changed since may fall
    /// short with.
    pub recorded_weight: f32,
}

/// The offsets a blend shape's sample has (`ovrig_shape_deltas_t`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ShapeDeltas {
    /// The points it moves.
    pub points: Vec<u32>,
    /// How far, a point each.
    pub offsets: Vec<[f32; 3]>,
}
