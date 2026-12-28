//! A mesh in hand to be sculpted, its own points or one of its shapes, and
//! the stroke.
//!
//! A shape is sculpted in the pose shown, by where it has the points there;
//! what that makes of its offsets is the engine's to work out. A stroke goes
//! into the sample at the shape's weight or the next above it.
//!
//! The brushes are the engine's ([`ovrig_scene::Sculpt`]). What a stroke
//! moves is held ahead of the stage in [`ovrig_core::LivePoints`], of which
//! the viewport sends on what moved, and a finished stroke is one
//! [`Command::Sculpt`] written away from the thread that draws. A mesh a rig
//! moves is sculpted where it is seen and written where it is authored.

use super::paint::{Began, Ended};
use super::pen::Pen;
use crate::control_wires::pose_stamp;
use crate::mesh_in_hand::HandState;
use crate::ToolContext;
use ovrig_core::{Command, LivePoints, Session, Transaction};
use ovrig_overlay::studio::strip::weight_said;
use ovrig_types::math::{self, Vec3};
use ovrig_types::{
    Brush, Matrix4, PathId, Result, SculptResult, SculptTarget, Shape, ShapeSample, Vec2, IDENTITY,
};

/// The axis of the mesh the sides are across: its left and right.
const ACROSS: u32 = 0;
/// A shape on by less than this shows too little of itself to be sculpted.
pub const LEAST: f32 = 0.05;
/// How many frames a pose stands before the shape is prepared in it: a rig
/// that is being moved would have it done over and over.
const STANDS: u8 = 3;

/// The shape in hand.
#[derive(Clone, Debug)]
pub struct OfShape {
    /// The operator that adds it to the mesh.
    pub mover: PathId,
    /// The shape, its weight as it is in the pose shown.
    pub shape: Shape,
}

impl OfShape {
    /// The sample a stroke goes into.
    pub fn into(&self) -> Option<ShapeSample> {
        let samples = &self.shape.samples;
        let above = |s: &&ShapeSample| s.activation >= self.shape.weight - 1e-4;
        samples.iter().find(above).or(samples.last()).copied()
    }
}

/// The mesh in hand.
#[derive(Debug)]
pub struct Sculpt {
    /// The mesh.
    pub mesh: PathId,
    /// Its name.
    pub name: String,
    /// The shape sculpted; the mesh's own points without one.
    pub of: Option<OfShape>,
    /// The shape is held on, whatever the rig does.
    pub held: bool,
    /// How the last stroke landed.
    pub landed: SculptResult,
    /// The mesh in the hand and the pen on it.
    pub pen: Pen,
    /// Why it cannot be sculpted.
    pub refused: Option<String>,
    /// How many points the last stroke moved.
    pub touched: usize,
    /// Strokes go on both sides, once the engine has found the other.
    mirror: bool,
    paired: bool,
    /// Why the mesh has no other side, once a mirror was asked for.
    pub alone: Option<String>,
    /// Its points are written at the scene's time and not as they are at
    /// every time.
    keyed: bool,
    stamp: u64,
    /// What the mesh was last read at: edits, structure and time, and the
    /// pose.
    seen: Option<([u64; 3], u64)>,
    /// What the prims were when [`Sculpt::there`] last looked.
    looked: Option<u64>,
    /// Frames the pose has stood.
    stood: u8,
    world: Matrix4,
}

/// Whether a mesh's points are written at the scene's time.
fn keyed(ctx: &mut ToolContext<'_>, mesh: PathId) -> bool {
    ctx.scene
        .properties(mesh)
        .iter()
        .find(|property| property.name == "points")
        .is_some_and(|property| crate::munge::keys(ctx.session, property))
}

impl Sculpt {
    /// Takes a mesh's own points in hand, or one of its shapes.
    pub fn open(ctx: &mut ToolContext<'_>, mesh: PathId, shape: Option<PathId>) -> Sculpt {
        let path = ctx.scene.path_text(mesh).unwrap_or_default();
        let of = shape.and_then(|prim| {
            let mut movers = ctx.scene.shape_movers(mesh).into_iter();
            movers.find_map(|mover| {
                let shape = find(ctx, mover, prim)?;
                Some(OfShape { mover, shape })
            })
        });
        Sculpt {
            mesh,
            name: path.rsplit('/').next().unwrap_or(&path).to_string(),
            of,
            held: false,
            landed: SculptResult::default(),
            pen: Pen::default(),
            refused: None,
            touched: 0,
            mirror: false,
            paired: false,
            alone: None,
            keyed: keyed(ctx, mesh),
            stamp: ctx.session.live.points.as_ref().map_or(0, |p| p.stamp),
            seen: None,
            looked: None,
            stood: STANDS,
            world: IDENTITY,
        }
    }

    /// What is in hand: the shape, or the mesh.
    pub fn title(&self) -> &str {
        self.of.as_ref().map_or(&self.name, |of| &of.shape.name)
    }

    /// The scene shows something else than it did, and not by an edit.
    pub fn stage_moved(&mut self) {
        self.seen = None;
        self.stood = 0;
        self.pen.hand.stage_moved();
    }

    /// Whether the mesh is there to be drawn on.
    pub fn ready(&self) -> bool {
        self.pen.hand.get().is_some()
    }

    /// How the shape stands in this pose is still being worked out. Strokes
    /// are drawn all the same, and land once it is.
    pub fn standing(&self) -> bool {
        self.pen.hand.standing()
    }

    /// Has strokes go on both sides, or on one.
    pub fn set_mirror(&mut self, on: bool) {
        (self.mirror, self.paired, self.alone) = (on, false, None);
        self.pair();
    }

    /// Finds the other side once the mesh is there to ask.
    fn pair(&mut self) {
        if !self.mirror || self.paired {
            return;
        }
        if let Some(sculpt) = self.pen.hand.ready() {
            self.paired = true;
            if let Err(error) = sculpt.mirrored(ACROSS) {
                self.mirror = false;
                self.alone = Some(error.message);
            }
        }
    }

    /// Whether what is in hand is still there, for while it is shown without
    /// the shape and does not keep up. Looks when prims came or went.
    pub fn there(&mut self, ctx: &mut ToolContext<'_>) -> bool {
        let epoch = Some(ctx.session.structure_epoch);
        if ctx.session.landing || self.looked == epoch {
            return true;
        }
        self.looked = epoch;
        self.of
            .as_ref()
            .is_none_or(|of| find(ctx, of.mover, of.shape.prim).is_some())
    }

    /// Keeps up with the stage, before anything is drawn. Returns whether
    /// what is in hand is still there.
    pub fn keep_up(&mut self, ctx: &mut ToolContext<'_>) -> Result<bool> {
        self.keep(ctx, false)
    }

    /// `now` has a shape prepared in the pose without waiting for the pose
    /// to stand.
    fn keep(&mut self, ctx: &mut ToolContext<'_>, at_once: bool) -> Result<bool> {
        if !ctx.session.landing {
            let now = (
                [
                    ctx.scene.authored(),
                    ctx.session.structure_epoch,
                    ctx.session.time().to_bits(),
                ],
                pose_stamp(ctx.view),
            );
            let seen = self.seen.replace(now);
            if seen.is_some_and(|seen| seen.0[1] != now.0[1]) {
                if self.of.is_none() && ctx.scene.prim_info(self.mesh).is_none() {
                    return Ok(false);
                }
                self.keyed = keyed(ctx, self.mesh);
            }
            if seen != Some(now) {
                if let Some(of) = &mut self.of {
                    match find(ctx, of.mover, of.shape.prim) {
                        Some(shape) => of.shape = shape,
                        None => return Ok(false),
                    }
                }
                self.world = ctx.scene.prim_world(self.mesh, &[]).unwrap_or(IDENTITY);
            }
            if seen.is_some_and(|seen| seen != now) {
                self.pen.hand.stage_moved();
                self.stood = 0;
            } else {
                self.stood = self.stood.saturating_add(1);
            }
        }
        // A shape follows a rig that moves once it stands still.
        let stands = self.stood >= STANDS && !ctx.session.playing;
        // One that is hardly on is not worth preparing.
        let little = self.of.as_ref().filter(|of| of.shape.weight < LEAST);
        if let Some(of) = little.filter(|_| !ctx.session.landing) {
            let weight = of.shape.weight;
            self.refused = Some(format!("{} on: too little to sculpt", weight_said(weight)));
        } else if self.of.is_none() || stands || at_once {
            let target = self.target(ctx.session);
            self.pen.hand.sync(ctx.scene, ctx.session);
            self.pen.hand.aim(ctx.scene, ctx.session, target);
            self.refused = match self.pen.hand.state() {
                HandState::Refused(why) => Some(why.to_string()),
                _ => None,
            };
        }
        self.pair();
        self.lay(ctx.session)?;
        self.let_go(ctx.session);
        Ok(true)
    }

    fn target(&self, session: &Session) -> Option<SculptTarget> {
        let mesh = self.mesh;
        Some(match &self.of {
            Some(of) => SculptTarget::Shape {
                mesh,
                samples: vec![of.into()?.prim],
            },
            None => SculptTarget::Points {
                mesh,
                time: if self.keyed { session.time() } else { f64::NAN },
            },
        })
    }

    /// Whether the mesh is under a pane position. The scene says so while
    /// the mesh is not in hand.
    fn meets(&self, ctx: &mut ToolContext<'_>, at: Vec2) -> bool {
        if self.ready() {
            return self.pen.under(ctx, at).is_some();
        }
        let (origin, direction) = ctx.view.ray(at);
        let met = ctx.scene.mesh_cast(origin, direction);
        met.is_some_and(|hit| hit.mesh == self.mesh)
    }

    /// Why a shape is not to be sculpted now, if it is not.
    fn hindered(&mut self) -> Option<Began> {
        let of = self.of.as_ref()?;
        let (name, weight) = (&of.shape.name, of.shape.weight);
        if weight < LEAST {
            return Some(Began::TooLittle(format!(
                "{name} is at {} here: too little to sculpt",
                weight_said(weight)
            )));
        }
        None
    }

    /// The points under a brush, by where they are on screen, that the shape
    /// cannot take along in this pose; at most `most` of them.
    pub fn stuck(&self, ctx: &ToolContext<'_>, size: f32, most: usize) -> Vec<Vec2> {
        let (Some((hit, _)), Some(sculpt)) = (self.pen.over, self.pen.hand.get()) else {
            return Vec::new();
        };
        let Some(pose) = sculpt.pose() else {
            return Vec::new();
        };
        let radius = f64::from(size) * ctx.view.units_per_pixel(hit.position);
        let points = sculpt.values().as_chunks::<3>().0;
        let place = |i: &u32| -> Option<Vec3> {
            let at = points.get(*i as usize)?.map(f64::from);
            Some(math::transform_point(&self.world, at))
        };
        pose.singular
            .iter()
            .filter_map(place)
            .filter(|at| math::length(math::sub(*at, hit.position)) < radius)
            .filter_map(|at| ctx.view.project(at))
            .take(most)
            .collect()
    }

    /// Whether a stroke begun here is to be held: the mesh is still being
    /// made ready.
    pub fn not_yet(&mut self, ctx: &mut ToolContext<'_>, at: Vec2) -> bool {
        let there = self.keep(ctx, true).unwrap_or(false);
        there && self.hindered().is_none() && self.pen.hand.not_yet(ctx, self.mesh, at)
    }

    /// Begins a stroke at a pane position with a brush `size` pixels round.
    /// `brush` makes the engine's brush of the radius that is in the world,
    /// and says whether it pulls.
    pub fn begin(
        &mut self,
        ctx: &mut ToolContext<'_>,
        at: Vec2,
        size: f32,
        press: (f32, f64),
        brush: impl FnOnce(f64) -> (Brush, bool),
    ) -> Result<Began> {
        self.drop_stroke(ctx.session);
        if !ctx.session.landing {
            self.keep(ctx, true)?;
        }
        if let Some(why) = self.hindered() {
            let met = self.meets(ctx, at);
            return Ok(if met { why } else { Began::Missed });
        }
        if let Err(error) = self.pen.hand.now() {
            let met = self.meets(ctx, at);
            return Ok(if met {
                Began::Refused(error.message)
            } else {
                Began::Missed
            });
        }
        let Some(hit) = self.pen.under(ctx, at) else {
            return Ok(Began::Missed);
        };
        let (brush, pulls) = brush(f64::from(size) * ctx.view.units_per_pixel(hit.position));
        let brush = Brush {
            mirror: self.mirror.then_some(ACROSS),
            ..brush
        };
        self.show(ctx.session);
        if let Err(error) = self.pen.begin(ctx, at, hit, &brush, pulls, press) {
            self.let_go(ctx.session);
            return Ok(Began::Refused(error.message));
        }
        self.lay(ctx.session)?;
        Ok(Began::Yes)
    }

    /// Moves the points by what the stroke has gone over since it last did.
    fn lay(&mut self, session: &mut Session) -> Result<()> {
        if let Some(change) = self.pen.hand.lay()? {
            put(session, &mut self.stamp, change.points, change.values);
        }
        Ok(())
    }

    /// Ends the stroke and sends it to the stage as one step. The session
    /// goes on showing it until the stage does.
    pub fn end(&mut self, session: &mut Session, did: &str) -> Result<Ended> {
        self.lay(session)?;
        if !self.pen.lift() {
            return Ok(Ended::None);
        }
        let (stroke, change) = self.pen.hand.end()?;
        put(session, &mut self.stamp, change.points, change.values);
        self.touched = stroke.points.len();
        if stroke.points.is_empty() {
            self.let_go(session);
            return Ok(Ended::Same);
        }
        session.commit(
            Transaction {
                label: format!("{did} {}", self.title()),
                commands: vec![Command::Sculpt(stroke)],
            },
            false,
        );
        Ok(Ended::Sent)
    }

    /// Drops the stroke: every point goes back. Returns whether there was
    /// one.
    pub fn drop_stroke(&mut self, session: &mut Session) -> bool {
        if let Some(change) = self.pen.hand.cancel() {
            put(session, &mut self.stamp, change.points, change.values);
        }
        let was = self.pen.lift();
        self.let_go(session);
        was
    }

    /// Has the mesh as it is in the hand where the viewport sees it.
    fn show(&mut self, session: &mut Session) {
        let live = session.live.points.as_ref();
        if live.is_some_and(|live| live.mesh == self.mesh) {
            return;
        }
        let Some(mesh) = self.pen.hand.get() else {
            return;
        };
        self.stamp += 1;
        session.live.points = Some(LivePoints {
            mesh: self.mesh,
            points: mesh.values().to_vec(),
            stamp: self.stamp,
            touched: Default::default(),
        });
    }

    /// Has the stage's own points shown again, once every stroke is there.
    fn let_go(&mut self, session: &mut Session) {
        if !self.pen.stroking() && !session.unsettled() {
            release(session, self.mesh);
        }
    }
}

/// A shape of a mover, as it is in the pose shown.
fn find(ctx: &mut ToolContext<'_>, mover: PathId, prim: PathId) -> Option<Shape> {
    let shapes = ctx.scene.shapes(mover);
    shapes.into_iter().find(|shape| shape.prim == prim)
}

/// Has a mesh shown as the stage has it.
pub fn release(session: &mut Session, mesh: PathId) {
    session.live.points.take_if(|live| live.mesh == mesh);
}

/// Puts the points a call moved in the buffer the viewport draws, and says
/// which they are.
fn put(session: &mut Session, stamp: &mut u64, points: &[u32], values: &[f32]) {
    let Some(live) = session.live.points.as_mut().filter(|_| !points.is_empty()) else {
        return;
    };
    for (point, to) in points.iter().zip(values.as_chunks::<3>().0) {
        let at = *point as usize * 3;
        if let Some(held) = live.points.get_mut(at..at + 3) {
            held.copy_from_slice(to);
        }
    }
    *stamp += 1;
    live.touched.note(live.stamp, *stamp, points);
    live.stamp = *stamp;
}
