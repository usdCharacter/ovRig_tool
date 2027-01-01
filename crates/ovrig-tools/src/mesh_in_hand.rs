//! What a brush tool holds a mesh by.
//!
//! [`MeshInHand`] opens a mesh for the brushes ([`ovrig_scene::Sculpt`]),
//! keeps it in line with the stage between strokes, and takes a stroke's
//! samples. They are laid down once a frame, all of them together or for as
//! long as a frame can wait ([`MeshInHand::lay_some`]): what a wide brush on a
//! dense mesh leaves over goes on in the next, in order. What a stroke makes
//! goes by where the pen was and not by which frame laid it. It
//! needs the scene to open a mesh and to read it again, and for nothing in
//! between: a stroke begins and goes on while a commit has the scene.

use crate::ToolContext;
use ovrig_core::Session;
use ovrig_scene::{InHand, Scene, Sculpt};
use ovrig_types::{
    Brush, BrushSample, Error, PathId, PointerDevice, Result, SculptChange, SculptHit, SculptNews,
    SculptStroke, SculptTarget, Status, Vec2,
};
use ovrig_viewport::ViewState;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// How long a frame lays samples for. A dab of 5,000 points along a surface
/// is 2 to 3 ms, and a fast hand asks for four a frame: this holds those, so
/// that only a hand faster still leaves some for later.
const LAYING: Duration = Duration::from_millis(8);

// For a test: no time at all, which is a sample a frame.
#[cfg(test)]
thread_local!(pub static HURRIED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) });

/// How far a mesh in hand is, for a panel to say.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HandState<'a> {
    /// No mesh.
    Empty,
    /// A worker has it. A stroke that begins is held until it is there
    /// ([`MeshInHand::not_yet`]).
    Preparing,
    /// A stroke can begin.
    Ready,
    /// It cannot be worked on, and why.
    Refused(&'a str),
}

/// A mesh in a tool's hand.
#[derive(Debug, Default)]
pub struct MeshInHand {
    hand: Option<InHand>,
    /// The mesh as it was in the pose before, while a worker makes it ready
    /// in this one. It says what is under a pointer, so that a press there is
    /// a stroke from the first; nothing is drawn on it.
    last: Option<InHand>,
    /// What the scene would not open, and why.
    refused: Option<(SculptTarget, Error)>,
    /// The rig is being made anew, and the scene is asked again after.
    asking: bool,
    /// The stage has been written to since the mesh was read from it.
    behind: bool,
    /// The rig has been put in another pose since, which a stroke is to
    /// begin on and not on the one before.
    posed: bool,
    /// It was to be read again for that, and a worker still had it.
    unread: bool,
    /// No hand is to be on it yet, and maybe none ever.
    early: bool,
    stroking: bool,
    /// What the stroke has yet to lay down.
    samples: Vec<BrushSample>,
    /// What the frame's samples changed.
    changed: (Vec<u32>, Vec<f32>),
    /// The newest sample's time: the brushes' clock does not go back.
    clock: f64,
}

fn same(a: &SculptTarget, b: &SculptTarget) -> bool {
    a.same(b)
}

impl MeshInHand {
    /// What it takes in hand from here on may never be used, until
    /// [`MeshInHand::taken`].
    pub fn early(&mut self) {
        self.early = true;
    }

    /// A hand is to be on it.
    pub fn taken(&mut self) {
        self.early = false;
        if let Some(hand) = &mut self.hand {
            hand.stand();
        }
    }

    /// Takes `target` in hand, or lets go. A stroke under way keeps what it
    /// is on, and a mesh is opened when the scene is there to ask.
    pub fn aim(&mut self, scene: &mut dyn Scene, session: &Session, target: Option<SculptTarget>) {
        if self.stroking {
            return;
        }
        let Some(target) = target else {
            *self = MeshInHand::default();
            return;
        };
        if self.turn(&target) {
            return;
        }
        let refused = |r: &(SculptTarget, Error)| same(&r.0, &target) && !self.behind;
        if self.refused.as_ref().is_some_and(refused) || session.landing {
            return;
        }
        let last = self.last.take().filter(|last| same(last.target(), &target));
        *self = MeshInHand {
            last,
            early: self.early,
            ..MeshInHand::default()
        };
        match scene.sculpt_open(&target) {
            Ok(sculpt) if self.early => self.hand = Some(InHand::early(sculpt)),
            Ok(sculpt) => self.hand = Some(InHand::new(sculpt)),
            Err(error) if error.status == Status::Pending => self.asking = true,
            Err(error) => self.refused = Some((target, error)),
        }
    }

    /// Whether `target` is in hand, or another influence of its skin is and
    /// it could go on with this one, which needs no scene.
    fn turn(&mut self, target: &SculptTarget) -> bool {
        if self.holds(target) {
            return true;
        }
        let Some(hand) = &mut self.hand else {
            return false;
        };
        match (hand.target(), target) {
            (
                SculptTarget::Influence { mover: on, .. },
                SculptTarget::Influence { mover, influences },
            ) if on == mover => hand.aim(influences).is_ok(),
            _ => false,
        }
    }

    /// Why what was aimed at cannot be had, once that is known.
    pub fn refused(&self) -> Option<&str> {
        match (&self.hand, &self.refused) {
            (Some(hand), _) => hand.refused(),
            (None, Some((_, error))) => Some(&error.message),
            (None, None) => None,
        }
    }

    /// What is in hand.
    pub fn target(&self) -> Option<&SculptTarget> {
        self.hand.as_ref().map(InHand::target)
    }

    /// Whether it is this that is in hand.
    pub fn holds(&self, target: &SculptTarget) -> bool {
        self.hand
            .as_ref()
            .is_some_and(|hand| same(hand.target(), target))
    }

    /// Something wrote to the stage, or the time is another.
    pub fn stage_moved(&mut self) {
        self.behind = true;
    }

    /// The rig is held in another pose: no stroke begins before the mesh has
    /// been read in it ([`MeshInHand::not_yet`]).
    pub fn pose_moved(&mut self) {
        self.behind = true;
        self.posed = self.hand.is_some();
    }

    /// The mesh as the stage has it, while it is known to be: nothing has
    /// written there since it was read, and no stroke is on it.
    pub fn as_staged(&self) -> Option<&[f32]> {
        let there = !self.behind && !self.stroking;
        self.get().filter(|_| there).map(|mesh| mesh.values())
    }

    /// Reads the mesh again if the stage has moved, once everything on its
    /// way there has landed. Says what is new.
    pub fn sync(&mut self, scene: &mut dyn Scene, session: &Session) -> Option<SculptNews> {
        // Nor while it has strokes the stage has not.
        let ahead = session.run().is_some();
        if !self.behind || self.stroking || ahead || session.unsettled() {
            return None;
        }
        // What was refused may be otherwise now, a shape that was off for one.
        if self.hand.as_ref()?.refused().is_some() || self.unposed().is_some() {
            self.hand = None;
            self.posed = false;
            return None;
        }
        self.unread = self.hand.as_mut()?.ready().is_none();
        let sculpt = self.hand.as_mut()?.get_mut()?;
        let news = scene.sculpt_sync(sculpt);
        if matches!(&news, Err(error) if error.status == Status::Pending) {
            return None;
        }
        self.behind = false;
        self.posed = false;
        if news.is_err() {
            // Gone, or another mesh or pose by now: it is opened anew.
            self.last = self.hand.take();
        }
        news.ok()
    }

    /// The mesh, once it is ready.
    pub fn ready(&mut self) -> Option<&mut dyn Sculpt> {
        let ready = self.hand.as_mut()?.ready()?;
        self.last = None;
        Some(ready)
    }

    /// How far it is.
    pub fn state(&mut self) -> HandState<'_> {
        if self.ready().is_some() {
            return match self.unposed() {
                Some(why) if !self.stroking => HandState::Refused(why),
                _ => HandState::Ready,
            };
        }
        match (&self.hand, &self.refused) {
            (Some(hand), _) => match hand.refused() {
                Some(why) => HandState::Refused(why),
                None => HandState::Preparing,
            },
            (None, Some((_, error))) => HandState::Refused(&error.message),
            (None, None) if self.asking => HandState::Preparing,
            (None, None) => HandState::Empty,
        }
    }

    /// Why the shape in hand cannot be sculpted in the pose, once that is
    /// known.
    fn unposed(&self) -> Option<&str> {
        self.get()?.unposed()
    }

    /// Whether how the shape in hand stands in the pose is still being found.
    /// A stroke can be drawn all the same, and lands once it is.
    pub fn standing(&self) -> bool {
        let shape = |hand: &InHand| matches!(hand.target(), SculptTarget::Shape { .. });
        self.hand.as_ref().is_some_and(shape)
            && self
                .get()
                .is_none_or(|mesh| mesh.pose().is_none() && mesh.unposed().is_none())
    }

    /// The mesh, if [`MeshInHand::ready`] has found it so.
    pub fn get(&self) -> Option<&dyn Sculpt> {
        self.hand.as_ref()?.get()
    }

    /// The mesh, or while that is made ready what it was.
    fn seen(&self) -> Option<&dyn Sculpt> {
        self.get().or_else(|| self.last.as_ref()?.get())
    }

    /// The mesh, or why it is not there. Never waits for the worker that has
    /// it: this is the thread that draws.
    pub fn now(&mut self) -> Result<&mut dyn Sculpt> {
        let Some(hand) = &mut self.hand else {
            return Err(match &self.refused {
                Some((_, error)) => error.clone(),
                None => Error::new(Status::NotFound, "no mesh is in hand"),
            });
        };
        if hand.ready().is_none() {
            let (status, why) = match hand.refused() {
                Some(why) => (Status::InvalidArgument, why),
                None => (Status::Pending, "the mesh is still being made ready"),
            };
            return Err(Error::new(status, why));
        }
        hand.get_mut()
            .ok_or_else(|| Error::new(Status::Pending, "the mesh is still being made ready"))
    }

    /// The mesh, waited for: for tests, which have no frames to draw.
    #[cfg(test)]
    pub fn wait(&mut self) -> Result<&mut dyn Sculpt> {
        while self.state() == HandState::Preparing {
            std::thread::yield_now();
        }
        self.now()
    }

    /// Whether a pane position is on `mesh`, which is to be in hand and a
    /// worker still has, or which is still in hand as it was in another
    /// pose: what a hand begins there is to be held. So is it if the worker
    /// was done only after [`MeshInHand::sync`] had asked: the mesh is still
    /// to be read again, and may be opened anew for that.
    pub fn not_yet(&mut self, ctx: &mut ToolContext<'_>, mesh: PathId, at: Vec2) -> bool {
        let due = self.unread && ctx.session.run().is_none() && !ctx.session.unsettled();
        if self.state() != HandState::Preparing && !self.posed && !due {
            return false;
        }
        let (origin, direction) = ctx.view.ray(at);
        let met = ctx.scene.mesh_cast(origin, direction);
        met.is_some_and(|hit| hit.mesh == mesh)
    }

    /// What of the mesh is under a pixel, as it now is, whatever else is in
    /// front of it.
    pub fn cast(&self, view: &ViewState, at: Vec2) -> Option<SculptHit> {
        let (origin, direction) = view.ray(at);
        self.seen()?.cast(origin, direction)
    }

    /// What of the mesh is under a pixel, as it now is. `None` too where
    /// another mesh is in front, as far as can be told: that is the scene's
    /// to say, which is not asked while it is away, nor in the middle of a
    /// stroke once it has a new pose to work out for the answer.
    pub fn under(&self, ctx: &mut ToolContext<'_>, at: Vec2) -> Option<SculptHit> {
        let hit = self.cast(ctx.view, at)?;
        if ctx.session.landing || self.stroking && self.behind {
            return Some(hit);
        }
        let mesh = self.seen()?.info().mesh;
        let (origin, direction) = ctx.view.ray(at);
        ctx.scene
            .mesh_cast(origin, direction)
            .is_none_or(|front| front.mesh == mesh || front.distance >= hit.distance)
            .then_some(hit)
    }

    /// Begins a stroke. The mesh has to be there, and how a shape stands in
    /// the pose does not ([`MeshInHand::standing`]).
    pub fn begin(&mut self, brush: &Brush) -> Result<()> {
        if let Some(why) = self.unposed() {
            return Err(Error::new(Status::InvalidArgument, why));
        }
        self.samples.clear();
        self.clock = 0.0;
        self.now()?.begin(brush)?;
        self.stroking = true;
        Ok(())
    }

    /// Notes where the pen was, for the next [`MeshInHand::lay`].
    pub fn put(&mut self, mut sample: BrushSample) {
        self.clock = self.clock.max(sample.time);
        sample.time = self.clock;
        self.samples.push(sample);
    }

    /// Lays down what was put since it last did. `None` when that is
    /// nothing.
    pub fn lay(&mut self) -> Result<Option<SculptChange<'_>>> {
        self.lay_for(Duration::MAX)
    }

    /// Lays down what was put for as long as a frame can wait, and leaves
    /// the rest ([`MeshInHand::laying`]) to the next. A point that changed
    /// twice is there twice, the newest last. The tool has the frames go on
    /// once the pen is up, or its end lays all that is left at once.
    pub fn lay_some(&mut self) -> Result<Option<SculptChange<'_>>> {
        #[cfg(test)]
        if HURRIED.get() {
            return self.lay_for(Duration::ZERO);
        }
        self.lay_for(LAYING)
    }

    /// Whether the stroke has samples that are yet to be laid.
    pub fn laying(&self) -> bool {
        !self.samples.is_empty()
    }

    fn lay_for(&mut self, time: Duration) -> Result<Option<SculptChange<'_>>> {
        if !self.stroking || self.samples.is_empty() {
            return Ok(None);
        }
        let samples = std::mem::take(&mut self.samples);
        let mut changed = std::mem::take(&mut self.changed);
        changed.0.clear();
        changed.1.clear();
        let sculpt = self.now()?;
        let began = Instant::now();
        // The first says what one costs, and then as many go together as fit.
        let (mut laid, mut next) = (0, 1);
        while laid < samples.len() && next > 0 {
            let change = sculpt.dab(&samples[laid..laid + next])?;
            changed.0.extend_from_slice(change.points);
            changed.1.extend_from_slice(change.values);
            laid += next;
            let spent = began.elapsed();
            let each = spent.as_secs_f64() / laid as f64;
            let left = time.saturating_sub(spent).as_secs_f64();
            next = ((left / each.max(1e-9)) as usize).min(samples.len() - laid);
        }
        self.samples = samples;
        self.samples.drain(..laid);
        self.changed = changed;
        Ok(Some(SculptChange {
            points: &self.changed.0,
            values: &self.changed.1,
        }))
    }

    /// Ends the stroke, once everything put has been laid. The change is all
    /// the stroke made. One that cannot be laid is dropped, and what was shown
    /// of it is the caller's to let go of.
    pub fn end(&mut self) -> Result<(SculptStroke, SculptChange<'_>)> {
        let laid = self.lay_for(Duration::MAX).map(|_| ());
        // What becomes of it is the stage's to say, once it is there.
        self.behind = true;
        if let Err(error) = laid {
            self.cancel();
            return Err(error);
        }
        self.stroking = false;
        self.now()?.end()
    }

    /// Whether the rig has been held in another pose since the mesh was read.
    pub fn posed(&self) -> bool {
        self.posed
    }

    /// Puts the points of a finished stroke where it had them, or where they
    /// were before it. A point that others have moved since goes by as much.
    pub fn turn_back(&mut self, stroke: &SculptStroke, back: bool) -> Result<(Vec<u32>, Vec<f32>)> {
        let (from, to) = match back {
            true => (&stroke.after, &stroke.before),
            false => (&stroke.before, &stroke.after),
        };
        // A mesh's own points go by where they are at rest, and what is shown
        // may be the rig's. They are turned back in order, so they are there.
        let shown = matches!(stroke.target, SculptTarget::Shape { .. });
        let mesh = self.now()?;
        let now = mesh.values();
        let mut places = Vec::with_capacity(to.len());
        for (n, i) in stroke.points.iter().enumerate() {
            let is = now.get(*i as usize * 3..*i as usize * 3 + 3);
            for k in 0..3 {
                let (from, to) = (from[3 * n + k], to[3 * n + k]);
                places.push(match is.map(|is| is[k]) {
                    Some(is) if shown && is != from => {
                        f64::from(is) + f64::from(to) - f64::from(from)
                    }
                    _ => f64::from(to),
                });
            }
        }
        let change = mesh.hold(&stroke.points, &places)?;
        let moved = (change.points.to_vec(), change.values.to_vec());
        mesh.keep()?;
        Ok(moved)
    }

    /// Drops the stroke: every point goes back.
    pub fn cancel(&mut self) -> Option<SculptChange<'_>> {
        self.samples.clear();
        if !std::mem::take(&mut self.stroking) {
            return None;
        }
        self.now().ok()?.cancel().ok()
    }
}

/// Asks of each stroke in the hand whether the stage will take it, one after
/// the other and away from the thread that draws.
#[derive(Debug, Default)]
pub struct Trials(Option<(u64, JoinHandle<Result<()>>)>);

impl Trials {
    /// Notes the answer that has come and asks about the next, in every frame
    /// without a stroke under way: what that began on stays under it. One the
    /// stage will not take is told of and off the mesh in the frame after.
    pub fn go_on(&mut self, hand: &mut MeshInHand, session: &mut Session) {
        if hand.stroking {
            return;
        }
        if let Some((number, asked)) = self.0.take_if(|(_, asked)| asked.is_finished()) {
            // Without an answer it is the write that says.
            let answer = asked.join().unwrap_or(Ok(()));
            session.tried(number, answer.map_err(|error| error.message));
        }
        if self.0.is_some() || session.landing {
            return;
        }
        let (Some(next), Some(mesh)) = (session.untried(), hand.ready()) else {
            return;
        };
        let Some(work) = mesh.trial(&next.stroke, next.n) else {
            // A shape may yet be asked about, once its pose is found. Of the
            // others it is the write that says.
            if !matches!(next.stroke.target, SculptTarget::Shape { .. }) {
                session.tried(next.number, Ok(()));
            }
            return;
        };
        let thread = std::thread::Builder::new().name("ovrig-try".into());
        // With no thread to be had it is tried again.
        self.0 = thread.spawn(work).ok().map(|asked| (next.number, asked));
    }
}

/// Whether a drag of `device` takes the place of the brush stroke `with` is
/// making. A hand that rests on the glass while the pen draws does not, and
/// one that came first gives way to the pen: it was not meant.
pub fn takes_over(device: PointerDevice, with: PointerDevice) -> bool {
    device == with || (with == PointerDevice::Touch && device != PointerDevice::Touch)
}

/// A sample of the pen where it meets the surface.
pub fn sample(view: &ViewState, hit: &SculptHit, pressure: f32, time: f64) -> BrushSample {
    let look = ovrig_types::math::normalize(ovrig_types::math::sub(hit.position, view.eye()));
    BrushSample {
        position: hit.position,
        normal: hit.normal,
        view: look,
        pressure,
        time,
        ..BrushSample::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ovrig_core::{Command, Transaction};
    use ovrig_scene::NullScene;
    use ovrig_types::BrushKind;

    #[test]
    fn a_shape_follows_the_pose_and_says_what_it_waits_for() {
        let mut scene = NullScene::new();
        let mesh = scene.path_id("/Model/Body").unwrap();
        let session = Session::new(scene.time_range());
        let mover = scene.shape_mover(mesh).unwrap();
        let shape = scene.shapes(mover).remove(0);
        let sample = shape.samples[0].prim;
        let target = Some(SculptTarget::Shape {
            mesh,
            samples: vec![sample],
        });
        let mut hand = MeshInHand::default();
        assert_eq!(hand.state(), HandState::Empty);
        hand.aim(&mut scene, &session, target.clone());
        hand.wait().unwrap();
        assert_eq!(hand.state(), HandState::Ready);
        assert!(!hand.standing(), "the stand-in knows at once");
        // Off: opened anew, and refused.
        let mut turn = |hand: &mut MeshInHand, weight: f64| {
            let held = [(shape.weight_attr, vec![weight])];
            scene.set_overrides(&held).unwrap();
            hand.stage_moved();
            assert_eq!(hand.sync(&mut scene, &session), None);
            assert_eq!(hand.state(), HandState::Empty);
            hand.aim(&mut scene, &session, target.clone());
            let _ = hand.wait();
        };
        turn(&mut hand, 0.0);
        assert!(matches!(hand.state(), HandState::Refused(_)));
        let brush = Brush::new(BrushKind::Grab, 2.0);
        assert!(hand.begin(&brush).is_err());
        // On again.
        turn(&mut hand, 1.0);
        assert_eq!(hand.state(), HandState::Ready);
        hand.begin(&brush).unwrap();
    }

    /// The worker is done between the reading that found it was not and the
    /// question whether a stroke can begin: what it made is of the pose
    /// before, and the next reading has it opened anew.
    #[test]
    fn a_mesh_ready_just_after_it_was_to_be_read_again_is_not_ready_for_a_stroke() {
        let mut scene = NullScene::new();
        let mesh = scene.path_id("/Model/Body").unwrap();
        scene.set_mesh_under(Some(ovrig_types::MeshHit {
            mesh,
            face: 0,
            point: 0,
            edge: [0, 1],
            position: [0.0; 3],
            distance: 1.0,
        }));
        let mut session = Session::new(scene.time_range());
        let mover = scene.shape_mover(mesh).unwrap();
        let shape = scene.shapes(mover).remove(0);
        let target = Some(SculptTarget::Shape {
            mesh,
            samples: vec![shape.samples[0].prim],
        });
        scene.set_slow_sculpt(Duration::from_millis(100));
        let mut hand = MeshInHand::default();
        hand.aim(&mut scene, &session, target.clone());
        let held = [(shape.weight_attr, vec![0.5])];
        scene.set_overrides(&held).unwrap();
        hand.stage_moved();
        assert_eq!(hand.sync(&mut scene, &session), None, "a worker has it");
        hand.wait().unwrap();
        let view = ViewState::default();
        let mut ctx = ToolContext {
            session: &mut session,
            scene: &mut scene,
            view: &view,
        };
        assert!(hand.not_yet(&mut ctx, mesh, Vec2::default()));
        // As a stroke begins: it would have been refused.
        hand.sync(ctx.scene, ctx.session);
        hand.aim(ctx.scene, ctx.session, target);
        assert!(hand.now().is_err_and(|e| e.status == Status::Pending));
        assert!(hand.not_yet(&mut ctx, mesh, Vec2::default()));
        hand.wait().unwrap();
        assert!(!hand.not_yet(&mut ctx, mesh, Vec2::default()));
    }

    #[test]
    fn a_stroke_that_cannot_be_laid_leaves_the_hand_free() {
        let mut scene = NullScene::new();
        let mesh = scene.path_id("/Model/Body").unwrap();
        let session = Session::new(scene.time_range());
        let time = f64::NAN;
        let mut hand = MeshInHand::default();
        let points = Some(SculptTarget::Points { mesh, time });
        hand.aim(&mut scene, &session, points);
        let brush = Brush::new(BrushKind::Grab, 2.0);
        hand.wait().unwrap();
        hand.begin(&brush).unwrap();
        hand.put(BrushSample::default());
        // The mesh knows of no stroke, and refuses the sample.
        hand.wait().unwrap().cancel().unwrap();
        assert!(hand.end().is_err());
        assert!(!hand.stroking && !hand.laying());
        // It is read again, and takes the next.
        assert!(hand.sync(&mut scene, &session).is_some());
        hand.begin(&brush).unwrap();
        hand.put(BrushSample::default());
        assert!(hand.end().is_ok());
    }

    #[test]
    fn what_a_frame_has_no_time_for_goes_on_in_the_next_and_changes_nothing() {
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
        let session = Session::new(scene.time_range());
        let mut take = || {
            let mut hand = MeshInHand::default();
            let influences = vec![0];
            let target = SculptTarget::Influence { mover, influences };
            hand.aim(&mut scene, &session, Some(target));
            hand.wait().unwrap();
            let brush = Brush::new(BrushKind::Average, 2.0);
            hand.begin(&brush).unwrap();
            for n in 0..9 {
                hand.put(BrushSample {
                    position: [f64::from(n) * 0.75, 0.0, 0.0],
                    pressure: 1.0,
                    time: f64::from(n) * 0.01,
                    ..BrushSample::default()
                });
            }
            hand
        };
        let mut whole = take();
        whole.lay_for(Duration::MAX).unwrap().unwrap();
        assert!(whole.samples.is_empty());
        let mut slow = take();
        for left in [8, 7, 6] {
            slow.lay_for(Duration::ZERO).unwrap().unwrap();
            assert!(slow.laying());
            assert_eq!(slow.samples.len(), left, "one at least, in order");
        }
        // The end lays the rest, and it is the same stroke.
        let (whole, slow) = (whole.end().unwrap().0, slow.end().unwrap().0);
        assert_eq!(whole.points, slow.points);
        assert_eq!((whole.after, whole.rows), (slow.after, slow.rows));
        // One dropped with samples left leaves nothing.
        let mut dropped = take();
        let before = dropped.wait().unwrap().values().to_vec();
        dropped.lay_for(Duration::ZERO).unwrap();
        dropped.cancel().unwrap();
        assert!(dropped.samples.is_empty());
        assert_eq!(dropped.wait().unwrap().values(), before);
    }
}
