//! A mesh in hand to be sculpted, its own points or one of its shapes, and
//! the stroke.
//!
//! A shape is sculpted in the pose shown, by where it has the points there;
//! what that makes of its offsets is the engine's to work out. A stroke goes
//! into the sample at the shape's weight or the next above it. Several shapes
//! are sculpted as one: each gets the change that, together, is what was
//! drawn.
//!
//! The brushes are the engine's ([`ovrig_scene::Sculpt`]). What a stroke
//! moves is held ahead of the stage in [`ovrig_core::LivePoints`], of which
//! the viewport sends on what moved, and a finished stroke is one
//! [`Command::Sculpt`] written away from the thread that draws. A mesh a rig
//! moves is sculpted where it is seen and written where it is authored.

use super::handed::Copies;
use super::paint::{Began, Ended};
use super::pen::Pen;
use super::points::Points;
use super::seen_now;
use crate::mesh_in_hand::HandState;
use crate::ToolContext;
use ovrig_core::{Command, LivePoints, Session, Transaction};
use ovrig_overlay::studio::strip::weight_said;
use ovrig_types::math::{self, Vec3};
use ovrig_types::{
    Brush, Matrix4, PathId, Result, SculptResult, SculptTarget, Shape, ShapeSample, Vec2, IDENTITY,
};
use std::sync::Arc;
use std::thread::JoinHandle;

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
    /// The shape sculpted, or that leads those that are; the mesh's own
    /// points without one.
    pub of: Option<OfShape>,
    /// The shapes sculpted together with it, the last taken first.
    pub others: Vec<OfShape>,
    /// The names of all of them, that one's first.
    pub names: Vec<String>,
    /// The shape is held on, whatever the rig does.
    pub held: bool,
    /// What is in hand are copies held on in place of others.
    pub(super) copies: Option<Copies>,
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
    /// Which of several strokes leave out, once that is known.
    pub leaves: Option<String>,
    asked: bool,
    /// Its points are written at the scene's time and not as they are at
    /// every time.
    keyed: bool,
    /// The points taken, for what acts on offsets.
    pub points: Points,
    /// Its offsets are shown this many times as long as they are.
    pub stretched: f32,
    /// Those of these points, or of all.
    stretched_on: Arc<[u32]>,
    /// What measures how the offsets reach the mesh, off this thread.
    measuring: Option<JoinHandle<()>>,
    /// What asks whether the stage will take a stroke, off this thread, and
    /// the stroke's number.
    trying: Option<(u64, JoinHandle<Result<()>>)>,
    /// A rig is being compiled: the pose is from before what has landed.
    compiling: bool,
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
    pub fn open(ctx: &mut ToolContext<'_>, mesh: PathId, shapes: &[PathId]) -> Sculpt {
        let path = ctx.scene.path_text(mesh).unwrap_or_default();
        let mut others = found(ctx, mesh, shapes);
        let of = (!others.is_empty()).then(|| others.remove(0));
        let mut sculpt = Sculpt {
            mesh,
            name: path.rsplit('/').next().unwrap_or(&path).to_string(),
            of,
            others,
            names: Vec::new(),
            held: false,
            copies: None,
            landed: SculptResult::default(),
            pen: Pen::default(),
            refused: None,
            touched: 0,
            mirror: false,
            paired: false,
            alone: None,
            leaves: None,
            asked: false,
            keyed: keyed(ctx, mesh),
            stamp: ctx.session.live.points.as_ref().map_or(0, |p| p.stamp),
            points: Points::default(),
            stretched: 1.0,
            stretched_on: Arc::default(),
            measuring: None,
            trying: None,
            compiling: false,
            seen: None,
            looked: None,
            stood: STANDS,
            world: IDENTITY,
        };
        sculpt.name_all();
        sculpt
    }

    /// The shapes sculpted, the one that leads first.
    pub fn shapes(&self) -> impl Iterator<Item = &OfShape> {
        self.of.iter().chain(&self.others)
    }

    /// Their prims.
    pub fn prims(&self) -> Vec<PathId> {
        self.shapes().map(|of| of.shape.prim).collect()
    }

    /// Whether a shape is one of those sculpted.
    pub fn holds(&self, prim: PathId) -> bool {
        self.shapes().any(|of| of.shape.prim == prim)
    }

    /// Sculpts these shapes of the mesh together, the first leading.
    pub fn gather(&mut self, ctx: &mut ToolContext<'_>, shapes: &[PathId]) {
        let mut there = found(ctx, self.mesh, shapes);
        if there.is_empty() || self.pen.stroking() {
            return;
        }
        self.of = Some(there.remove(0));
        self.others = there;
        self.paired = false;
        (self.leaves, self.asked) = (None, false);
        self.name_all();
    }

    fn name_all(&mut self) {
        self.names = self.shapes().map(|of| of.shape.name.clone()).collect();
    }

    /// How much of what is in hand is on, together.
    pub fn on(&self) -> f32 {
        self.shapes().map(|of| of.shape.weight.max(0.0)).sum()
    }

    /// What is in hand, in words.
    pub fn called(&self) -> String {
        match self.names.as_slice() {
            [] => self.name.clone(),
            [one] => one.clone(),
            some => format!("{} shapes", some.len()),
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
        self.pen.hand.pose_moved();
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

    /// Finds which of several strokes do not go into, once how they reach
    /// the mesh is known.
    fn ask_left_out(&mut self) {
        if self.asked || self.others.is_empty() {
            return;
        }
        let Some(pose) = self.pen.hand.get().and_then(|mesh| mesh.pose()) else {
            return;
        };
        self.asked = true;
        let named = |sample: PathId| {
            let of = |of: &&OfShape| of.shape.samples.iter().any(|s| s.prim == sample);
            self.shapes().find(of).map(|of| of.shape.name.as_str())
        };
        if let Some((sample, why)) = pose.refused.first() {
            let name = named(*sample).unwrap_or("one of these");
            let mut said = format!("Strokes leave out {name}: {why}");
            if pose.refused.len() > 1 {
                said += &format!(", and {} more", pose.refused.len() - 1);
            }
            self.leaves = Some(said);
        }
    }

    /// Whether what is in hand is still there, for while it is shown without
    /// the shape and does not keep up. Looks when prims came or went.
    pub fn there(&mut self, ctx: &mut ToolContext<'_>) -> bool {
        self.let_go(ctx.session);
        let epoch = Some(ctx.session.structure_epoch);
        if ctx.session.landing || self.looked == epoch {
            return true;
        }
        self.looked = epoch;
        self.look(ctx)
    }

    /// Reads the shapes in hand again and lets go of those that are gone.
    /// Returns whether any is left, or there was none to begin with.
    pub fn look(&mut self, ctx: &mut ToolContext<'_>) -> bool {
        if self.of.is_none() {
            return true;
        }
        let had = self.prims();
        let mut now = found(ctx, self.mesh, &had);
        if now.is_empty() {
            return false;
        }
        self.of = Some(now.remove(0));
        self.others = now;
        let same = self.names.len() == 1 + self.others.len()
            && (self.shapes().zip(&self.names)).all(|(of, name)| of.shape.name == *name);
        if !same {
            self.name_all();
        }
        true
    }

    /// Keeps up with the stage, before anything is drawn. Returns whether
    /// what is in hand is still there.
    pub fn keep_up(&mut self, ctx: &mut ToolContext<'_>) -> Result<bool> {
        self.keep(ctx, false)
    }

    /// Has the mesh made ready before a hand is to be on it
    /// ([`Sculpt::take_early`]).
    pub fn open_early(&mut self, ctx: &mut ToolContext<'_>) -> Result<()> {
        self.pen.hand.early();
        self.keep(ctx, true).map(|_| ())
    }

    /// It is to be sculpted.
    pub fn take_early(&mut self) {
        self.pen.hand.taken();
    }

    /// Reads the mesh in the pose the rig has just been put in, for a stroke
    /// to begin on before that is written.
    pub fn read_posed(&mut self, ctx: &mut ToolContext<'_>) -> Result<()> {
        self.keep(ctx, true).map(|_| ())
    }

    /// `now` has a shape prepared in the pose without waiting for the pose
    /// to stand.
    fn keep(&mut self, ctx: &mut ToolContext<'_>, at_once: bool) -> Result<bool> {
        self.compiling = ctx.scene.compiling();
        // Whatever is on its way to the stage, the worker may be done.
        self.pen.hand.ready();
        self.try_strokes(ctx.session);
        self.turn_strokes(ctx.session);
        if self.pen.hand.posed() {
            // They were made in the pose before.
            ctx.session.write_run();
        }
        if !ctx.session.landing {
            let now = seen_now(ctx);
            let seen = self.seen.replace(now);
            if seen.is_some_and(|seen| seen.0[1] != now.0[1]) {
                if self.of.is_none() && ctx.scene.prim_info(self.mesh).is_none() {
                    return Ok(false);
                }
                self.keyed = keyed(ctx, self.mesh);
            }
            if seen != Some(now) {
                if !self.look(ctx) {
                    return Ok(false);
                }
                self.world = ctx.scene.prim_world(self.mesh, &[]).unwrap_or(IDENTITY);
            }
            if seen.is_some_and(|seen| seen != now) {
                // The mesh is to be read again, for which it has to be the
                // stage's.
                ctx.session.write_run();
                self.stretched = 1.0;
                self.pen.hand.stage_moved();
                self.stood = 0;
            } else {
                self.stood = self.stood.saturating_add(1);
            }
        }
        // A shape follows a rig that moves once it stands still.
        let stands = self.stood >= STANDS && !ctx.session.playing;
        // What is hardly on is not worth preparing.
        let weight = self.on();
        let little = self.of.is_some() && weight < LEAST && self.weighed();
        if little && !stands && !at_once {
            // How much is on in a pose that is not there yet is not said.
        } else if little && !ctx.session.landing {
            self.refused = Some(format!("{} on: too little to sculpt", weight_said(weight)));
        } else if self.of.is_none() || stands || at_once {
            let target = self.target(ctx.session);
            let run = ctx.session.run().map(|run| run.target());
            if run.is_some_and(|run| Some(run) != target.as_ref()) {
                ctx.session.write_run();
            }
            self.pen.hand.sync(ctx.scene, ctx.session);
            self.pen.hand.aim(ctx.scene, ctx.session, target);
            self.refused = match self.pen.hand.state() {
                HandState::Refused(why) => Some(why.to_string()),
                _ => None,
            };
        }
        self.pair();
        self.ask_left_out();
        self.lay(ctx.session)?;
        self.let_go(ctx.session);
        Ok(true)
    }

    fn target(&self, session: &Session) -> Option<SculptTarget> {
        let mesh = self.mesh;
        Some(match &self.of {
            Some(of) => SculptTarget::Shape {
                mesh,
                samples: std::iter::once(of)
                    .chain(&self.others)
                    .filter_map(|of| Some(of.into()?.prim))
                    .collect(),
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

    /// Whether how much of the shape is on is known: of one just made or
    /// turned on it is not before the rig is compiled.
    fn weighed(&self) -> bool {
        !self.compiling || self.of.as_ref().is_some_and(|of| !of.shape.on)
    }

    /// Why a shape is not to be sculpted now, if it is not.
    fn hindered(&mut self) -> Option<Began> {
        let of = self.of.as_ref()?;
        if !self.weighed() {
            return None;
        }
        let (name, weight) = (&of.shape.name, self.on());
        if weight < LEAST && !self.others.is_empty() {
            return Some(Began::TooLittle(format!(
                "These are at {} here together, {name} leading: too little to sculpt",
                weight_said(weight)
            )));
        }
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
        self.turn_strokes(ctx.session);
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

    /// Asks of each stroke in the hand whether the stage will take it, one
    /// after the other. One it will not take is told of and off the mesh in
    /// the frame after the answer.
    fn try_strokes(&mut self, session: &mut Session) {
        if self.pen.stroking() {
            return; // what it began on stays under it
        }
        if let Some((number, asked)) = self.trying.take_if(|(_, asked)| asked.is_finished()) {
            // Without an answer it is the write that says.
            let answer = asked.join().unwrap_or(Ok(()));
            session.tried(number, answer.map_err(|error| error.message));
        }
        if self.trying.is_some() || session.landing {
            return;
        }
        let Some(next) = session.untried() else {
            return;
        };
        let mesh = self.pen.hand.ready();
        let Some(work) = mesh.and_then(|mesh| mesh.trial(&next.stroke, next.n)) else {
            return;
        };
        let thread = std::thread::Builder::new().name("ovrig-try".into());
        // With no thread to be had it is tried again.
        self.trying = thread.spawn(work).ok().map(|asked| (next.number, asked));
    }

    /// Takes back or puts back in the hand the strokes that an undo or a
    /// redo was asked of.
    fn turn_strokes(&mut self, session: &mut Session) {
        let Some(target) = self.pen.hand.target().cloned() else {
            return;
        };
        for (stroke, back) in session.owed(&target) {
            self.show(session);
            match self.pen.hand.turn_back(&stroke, back) {
                Ok((points, values)) => put(session, &mut self.stamp, &points, &values),
                // It is not known where the points are: the stage has it said.
                Err(_) => {
                    session.write_run();
                }
            }
        }
    }

    /// Ends the stroke, which is one step. One on a shape stays in the hand
    /// ([`Session::stroke`]), any other goes to the stage. The session goes on
    /// showing it until the stage does.
    pub fn end(&mut self, session: &mut Session, did: &str) -> Result<Ended> {
        self.lay(session)?;
        if !self.pen.lift() {
            return Ok(Ended::None);
        }
        let (stroke, change) = self.pen.hand.end()?;
        put(session, &mut self.stamp, change.points, change.values);
        // What a brush did to the offsets of several may cancel out where
        // they are seen.
        let own = stroke.own.iter().map(|own| own.points.len()).max();
        self.touched = stroke.points.len().max(own.unwrap_or(0));
        if self.touched == 0 {
            self.let_go(session);
            return Ok(Ended::Same);
        }
        let label = format!("{did} {}", self.called());
        if self.of.is_some() {
            session.stroke(label, &self.called(), stroke);
        } else {
            let commands = vec![Command::Sculpt(stroke.into())];
            session.commit(Transaction { label, commands }, false);
        }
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

    /// Shows the shapes with offsets this many times as long, and writes
    /// nothing: those of some points, or with none of all. It is not done
    /// while how they reach the mesh is not known, which this has measured:
    /// ask again in the next frame.
    pub fn stretch(&mut self, session: &mut Session, factor: f32, points: &Arc<[u32]>) {
        // What is longer or shorter is what the stage has.
        if factor != 1.0 && (session.write_run() || session.unsettled()) {
            return;
        }
        self.measure();
        if self.measuring.is_some() {
            return;
        }
        self.show(session);
        let Some(Ok(change)) = (self.pen.hand.ready()).map(|mesh| mesh.scaled(factor, points))
        else {
            return;
        };
        put(session, &mut self.stamp, change.points, change.values);
        self.stretched = factor;
        self.stretched_on = points.clone();
        self.let_go(session);
    }

    /// Whether that is what is shown.
    pub fn shows(&self, factor: f32, points: &Arc<[u32]>) -> bool {
        self.stretched == factor && (factor == 1.0 || self.stretched_on == *points)
    }

    /// Has what [`Sculpt::stretch`] needs measured ahead of it, which takes
    /// as long as the rig does and is not waited for.
    pub fn measure(&mut self) {
        if self.measuring.as_ref().is_some_and(|m| !m.is_finished()) {
            return;
        }
        self.measuring = None;
        let work = self.pen.hand.ready().and_then(|mesh| mesh.scaled_ahead());
        if let Some(work) = work {
            let thread = std::thread::Builder::new().name("ovrig-measure".into());
            // With no thread to be had it is tried again.
            self.measuring = thread.spawn(work).ok();
        }
    }

    /// The mesh as the stage has it, while that is what is in the hand.
    pub fn as_staged(&self) -> Option<&[f32]> {
        let there = !self.compiling && self.stretched == 1.0;
        self.pen.hand.as_staged().filter(|_| there)
    }

    /// Shows the mesh with its points here until what is on its way to the
    /// stage is there.
    pub fn foresee(&mut self, session: &mut Session, points: &[f32]) {
        self.stamp += 1;
        session.live.points = Some(LivePoints {
            mesh: self.mesh,
            points: points.to_vec(),
            stamp: self.stamp,
            touched: Default::default(),
        });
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

    /// Has the stage's own points shown again, once every stroke is there and
    /// in the pose, which stays as it was while a rig is compiled.
    fn let_go(&mut self, session: &mut Session) {
        let there = !session.unsettled() && session.run().is_none() && !self.compiling;
        if !self.pen.stroking() && there && self.stretched == 1.0 {
            release(session, self.mesh);
        }
    }
}

/// These shapes of a mesh that are there, in the order asked for, as they are
/// in the pose shown.
fn found(ctx: &mut ToolContext<'_>, mesh: PathId, prims: &[PathId]) -> Vec<OfShape> {
    if prims.is_empty() {
        return Vec::new();
    }
    let mut there: Vec<(usize, OfShape)> = Vec::with_capacity(prims.len());
    for mover in ctx.scene.shape_movers(mesh) {
        for shape in ctx.scene.shapes(mover) {
            if let Some(n) = prims.iter().position(|prim| *prim == shape.prim) {
                there.push((n, OfShape { mover, shape }));
            }
        }
    }
    there.sort_by_key(|(n, _)| *n);
    there.dedup_by_key(|(n, _)| *n);
    there.into_iter().map(|(_, of)| of).collect()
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
