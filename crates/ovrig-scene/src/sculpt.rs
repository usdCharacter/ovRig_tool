//! A mesh in hand for the brushes.
//!
//! [`Sculpt`] is opened from the scene and then needs none: it has the
//! mesh, says what a ray meets and what a brush reaches, and takes strokes,
//! while the scene is away with a commit as at any other time. A finished
//! stroke is plain data ([`SculptStroke`]) for a `Command::Sculpt`.

use ovrig_types::math::Vec3;
use ovrig_types::{
    Brush, BrushDistance, BrushSample, Error, Result, SculptChange, SculptHit, SculptInfo,
    SculptMirror, SculptPose, SculptStroke, SculptTarget, SkinRows, SkinShare, Status,
    SurfaceReach,
};
use std::any::Any;
use std::thread::JoinHandle;

/// What finds out whether the stage will take a stroke, for any thread.
pub type Trial = Box<dyn FnOnce() -> Result<()> + Send>;

/// A mesh in hand: one stroke at a time, on one thread at a time.
pub trait Sculpt: Send {
    /// What it was opened on.
    fn target(&self) -> &SculptTarget;

    /// Does what grows with the mesh, once, on whatever thread has it. An
    /// error is why a brush cannot work on the mesh.
    fn prepare(&mut self) -> Result<()>;

    /// What the mesh is. The calls from here on are refused or empty
    /// before it is prepared.
    fn info(&self) -> SculptInfo;

    /// A shape: finds how it reaches the mesh in the pose, on another thread
    /// than has the mesh, as it can take seconds. A stroke does not wait for
    /// it; its landing does. [`InHand`] has it done.
    fn standing(&self) -> Option<Box<dyn FnOnce() + Send>> {
        None
    }

    /// A shape: how it reaches the mesh in the pose, once that is found.
    fn pose(&self) -> Option<SculptPose>;

    /// Why it does not reach it, once that is found: a stroke on it would be
    /// refused.
    fn unposed(&self) -> Option<&str> {
        None
    }

    /// Its values as they now are, a stroke under way included: the points
    /// in the mesh's own space as they are shown, or a weight a point.
    fn values(&self) -> &[f32];

    /// An influence: the whole table it is in, as it now is, a stroke under
    /// way included.
    fn skin(&self) -> Option<SkinRows<'_>>;

    /// Influences: goes on with others of the same skin, between strokes.
    /// The target and the values are theirs from then on.
    fn aim(&mut self, influences: &[u32]) -> Result<()>;

    /// Influences: what those of the skin have on some points, the most
    /// first, or over the whole mesh with no points. As the table now is.
    fn shares(&self, points: &[u32]) -> Vec<SkinShare> {
        let _ = points;
        Vec::new()
    }

    /// Influences: the others of the skin that have more than `least` on a
    /// point where these have, the most first, and what they have there.
    fn neighbours(&self, influences: &[u32], least: f32) -> Vec<SkinShare> {
        let _ = (influences, least);
        Vec::new()
    }

    /// Shapes: shows them with their offsets this many times as long as they
    /// are, between strokes and with nothing authored, for a
    /// [`ShapeEdit::Scale`] to look at first. 1 puts the points back, and so
    /// does a stroke. Of these points only, or with none of all.
    ///
    /// Refused until it is known how they reach the mesh, and as pending
    /// while [`Sculpt::scaled_ahead`] has something to do.
    ///
    /// [`ShapeEdit::Scale`]: ovrig_types::ShapeEdit::Scale
    fn scaled(&mut self, factor: f32, points: &[u32]) -> Result<SculptChange<'_>>;

    /// What [`Sculpt::scaled`] waits for since the last edit, for a thread
    /// of its own: it can take as long as an evaluation of the rig, and much
    /// longer after one that the rig is compiled again for. `None` with
    /// nothing to do, or for now, with the layers in use.
    fn scaled_ahead(&self) -> Option<Box<dyn FnOnce() + Send>> {
        None
    }

    /// Shapes: asks whether the stage will take a stroke that has ended, the
    /// one after `n` others of its run, on a thread of its own: it can take as
    /// long as evaluating the rig. An error is why not. `None` where it is
    /// not known before it is written.
    fn trial(&self, stroke: &SculptStroke, n: usize) -> Option<Trial> {
        let _ = (stroke, n);
        None
    }

    /// Whether a stroke can be mirrored across an axis of the mesh, 0, 1 or
    /// 2 as in [`Brush::mirror`], and how much of the mesh that is. An error
    /// is why not. The first call for an axis grows with the mesh.
    fn mirrored(&mut self, axis: u32) -> Result<SculptMirror>;

    /// What of the mesh as it now is a world ray meets first.
    fn cast(&self, origin: Vec3, direction: Vec3) -> Option<SculptHit>;

    /// The points within a world radius of a place on a face, and along
    /// the surface the line at the radius.
    fn reach(
        &mut self,
        position: Vec3,
        face: u32,
        radius: f64,
        distance: BrushDistance,
    ) -> SurfaceReach;

    /// Begins a stroke.
    fn begin(&mut self, brush: &Brush) -> Result<()>;

    /// Takes every sample since the last call, oldest first.
    fn dab(&mut self, samples: &[BrushSample]) -> Result<SculptChange<'_>>;

    /// Ends the stroke. The mesh goes on from what it made.
    fn end(&mut self) -> Result<(SculptStroke, SculptChange<'_>)>;

    /// Drops the stroke: every point goes back.
    fn cancel(&mut self) -> Result<SculptChange<'_>>;

    /// Holds some points of a mesh where these numbers put them, as
    /// authored, and lets go of the ones held before.
    fn hold(&mut self, points: &[u32], values: &[f64]) -> Result<SculptChange<'_>>;

    /// Takes what is held as authored: it is about to be.
    fn keep(&mut self) -> Result<()>;

    /// For the scene it is of to know its own.
    fn as_any(&mut self) -> &mut dyn Any;
}

/// A [`Sculpt`] and the worker that prepares it.
pub struct InHand {
    target: SculptTarget,
    state: State,
    /// What finds how a shape stands, while no hand is to be on it yet.
    stands: Option<Box<dyn FnOnce() + Send>>,
}

enum State {
    Preparing(JoinHandle<Result<Box<dyn Sculpt>>>),
    Ready(Box<dyn Sculpt>),
    Refused(Error),
}

impl std::fmt::Debug for InHand {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let state = match &self.state {
            State::Preparing(_) => "preparing",
            State::Ready(_) => "ready",
            State::Refused(_) => "refused",
        };
        write!(f, "InHand({:?}, {state})", self.target)
    }
}

impl InHand {
    /// Has it prepared on a thread of its own.
    pub fn new(sculpt: Box<dyn Sculpt>) -> InHand {
        InHand::with(sculpt, true)
    }

    /// The same for one that may never be used. How a shape stands is only
    /// found once it is ([`InHand::stand`]): edits wait for that.
    pub fn early(sculpt: Box<dyn Sculpt>) -> InHand {
        InHand::with(sculpt, false)
    }

    /// A hand is to be on it after all.
    pub fn stand(&mut self) {
        if let Some(find) = self.stands.take() {
            // Without a thread its landing finds it.
            let thread = std::thread::Builder::new().name("ovrig-standing".into());
            let _ = thread.spawn(find);
        }
    }

    fn with(mut sculpt: Box<dyn Sculpt>, used: bool) -> InHand {
        let target = sculpt.target().clone();
        let stands = if used { None } else { sculpt.standing() };
        let worker = std::thread::Builder::new()
            .name("ovrig-sculpt".into())
            .spawn(move || {
                if let Some(find) = used.then(|| sculpt.standing()).flatten() {
                    // Without a thread its landing finds it.
                    let _ = std::thread::Builder::new()
                        .name("ovrig-standing".into())
                        .spawn(find);
                }
                sculpt.prepare().map(|()| sculpt)
            });
        InHand {
            target,
            stands,
            state: match worker {
                Ok(worker) => State::Preparing(worker),
                Err(e) => State::Refused(Error::new(
                    Status::Error,
                    format!("no thread for the mesh: {e}"),
                )),
            },
        }
    }

    /// What it was opened on.
    pub fn target(&self) -> &SculptTarget {
        &self.target
    }

    /// Goes on with other influences of the skin it is of, once it is
    /// ready ([`Sculpt::aim`]).
    pub fn aim(&mut self, influences: &[u32]) -> Result<()> {
        let sculpt = self
            .ready()
            .ok_or_else(|| Error::new(Status::Pending, "the mesh is not ready for a brush yet"))?;
        sculpt.aim(influences)?;
        self.target = sculpt.target().clone();
        Ok(())
    }

    /// The mesh once it is ready, without waiting for it.
    pub fn ready(&mut self) -> Option<&mut dyn Sculpt> {
        if matches!(&self.state, State::Preparing(worker) if worker.is_finished()) {
            let _ = self.wait();
        }
        self.get_mut()
    }

    /// The mesh if [`InHand::ready`] has found it so.
    pub fn get(&self) -> Option<&dyn Sculpt> {
        match &self.state {
            State::Ready(sculpt) => Some(sculpt.as_ref()),
            _ => None,
        }
    }

    /// As [`InHand::get`], to change.
    pub fn get_mut(&mut self) -> Option<&mut dyn Sculpt> {
        match &mut self.state {
            State::Ready(sculpt) => Some(sculpt.as_mut()),
            _ => None,
        }
    }

    /// The mesh, waited for: a hand is on it.
    pub fn wait(&mut self) -> Result<&mut dyn Sculpt> {
        if matches!(self.state, State::Preparing(_)) {
            let none = State::Refused(Error::new(Status::Error, "the mesh's thread died"));
            if let State::Preparing(worker) = std::mem::replace(&mut self.state, none) {
                match worker.join() {
                    Ok(Ok(sculpt)) => self.state = State::Ready(sculpt),
                    Ok(Err(error)) => self.state = State::Refused(error),
                    Err(_) => {}
                }
            }
        }
        match &mut self.state {
            State::Ready(sculpt) => Ok(sculpt.as_mut()),
            State::Refused(error) => Err(error.clone()),
            State::Preparing(_) => Err(Error::new(Status::Pending, "the mesh is not ready")),
        }
    }

    /// Why a brush cannot work on the mesh, once that is known.
    pub fn refused(&self) -> Option<&str> {
        match &self.state {
            State::Refused(error) => Some(&error.message),
            _ => None,
        }
    }
}
