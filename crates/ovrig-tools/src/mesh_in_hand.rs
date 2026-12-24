//! What a brush tool holds a mesh by.
//!
//! [`MeshInHand`] opens a mesh for the brushes ([`ovrig_scene::Sculpt`]),
//! keeps it in line with the stage between strokes, and takes a stroke's
//! samples. They are laid down once a frame, all that came since the last
//! together, so a fast pen costs a frame one call and not one a sample. It
//! needs the scene to open a mesh and to read it again, and for nothing in
//! between: a stroke begins and goes on while a commit has the scene.

use crate::ToolContext;
use ovrig_core::Session;
use ovrig_scene::{InHand, Scene, Sculpt};
use ovrig_types::{
    Brush, BrushSample, Error, Result, SculptChange, SculptHit, SculptNews, SculptStroke,
    SculptTarget, Status, Vec2,
};
use ovrig_viewport::ViewState;

/// A mesh in a tool's hand.
#[derive(Debug, Default)]
pub struct MeshInHand {
    hand: Option<InHand>,
    /// What the scene would not open, and why.
    refused: Option<(SculptTarget, Error)>,
    /// The stage has been written to since the mesh was read from it.
    behind: bool,
    stroking: bool,
    /// What the stroke has yet to lay down.
    samples: Vec<BrushSample>,
    /// The newest sample's time: the brushes' clock does not go back.
    clock: f64,
}

/// Whether two targets are one. The default time is no number, which is not
/// equal to itself.
fn same(a: &SculptTarget, b: &SculptTarget) -> bool {
    match (a, b) {
        (SculptTarget::Points { mesh: m, time: t }, SculptTarget::Points { mesh, time }) => {
            m == mesh && t.to_bits() == time.to_bits()
        }
        _ => a == b,
    }
}

impl MeshInHand {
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
        *self = MeshInHand::default();
        match scene.sculpt_open(&target) {
            Ok(sculpt) => self.hand = Some(InHand::new(sculpt)),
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
        match (hand.target(), *target) {
            (
                SculptTarget::Influence { mover: on, .. },
                SculptTarget::Influence { mover, influence },
            ) if on == mover => hand.aim(influence).is_ok(),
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

    /// Whether it is this that is in hand.
    pub fn holds(&self, target: &SculptTarget) -> bool {
        self.hand
            .as_ref()
            .is_some_and(|hand| same(&hand.target(), target))
    }

    /// Something wrote to the stage, or the time is another.
    pub fn stage_moved(&mut self) {
        self.behind = true;
    }

    /// Reads the mesh again if the stage has moved, once everything on its
    /// way there has landed. Says what is new.
    pub fn sync(&mut self, scene: &mut dyn Scene, session: &Session) -> Option<SculptNews> {
        if !self.behind || self.stroking || session.unsettled() {
            return None;
        }
        let sculpt = self.hand.as_mut()?.ready()?;
        self.behind = false;
        let news = scene.sculpt_sync(sculpt);
        if news.is_err() {
            // Gone, or another mesh by now: it is opened anew.
            self.hand = None;
        }
        news.ok()
    }

    /// The mesh, once it is ready.
    pub fn ready(&mut self) -> Option<&mut dyn Sculpt> {
        self.hand.as_mut()?.ready()
    }

    /// The mesh, if [`MeshInHand::ready`] has found it so.
    pub fn get(&self) -> Option<&dyn Sculpt> {
        self.hand.as_ref()?.get()
    }

    /// The mesh, waited for if a worker still has it.
    pub fn wait(&mut self) -> Result<&mut dyn Sculpt> {
        match (&mut self.hand, &self.refused) {
            (Some(hand), _) => hand.wait(),
            (None, Some((_, error))) => Err(error.clone()),
            (None, None) => Err(Error::new(Status::NotFound, "no mesh is in hand")),
        }
    }

    /// What of the mesh is under a pixel, as it now is, whatever else is in
    /// front of it.
    pub fn cast(&self, view: &ViewState, at: Vec2) -> Option<SculptHit> {
        let (origin, direction) = view.ray(at);
        self.get()?.cast(origin, direction)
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
        let mesh = self.get()?.info().mesh;
        let (origin, direction) = ctx.view.ray(at);
        ctx.scene
            .mesh_cast(origin, direction)
            .is_none_or(|front| front.mesh == mesh || front.distance >= hit.distance)
            .then_some(hit)
    }

    /// Begins a stroke.
    pub fn begin(&mut self, brush: &Brush) -> Result<()> {
        self.samples.clear();
        self.clock = 0.0;
        self.wait()?.begin(brush)?;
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
        if !self.stroking || self.samples.is_empty() {
            return Ok(None);
        }
        let samples = std::mem::take(&mut self.samples);
        self.wait()?.dab(&samples).map(Some)
    }

    /// Ends the stroke, everything put having been laid.
    pub fn end(&mut self) -> Result<(SculptStroke, SculptChange<'_>)> {
        self.stroking = false;
        // What becomes of it is the stage's to say, once it is there.
        self.behind = true;
        self.wait()?.end()
    }

    /// Drops the stroke: every point goes back.
    pub fn cancel(&mut self) -> Option<SculptChange<'_>> {
        self.samples.clear();
        if !std::mem::take(&mut self.stroking) {
            return None;
        }
        self.wait().ok()?.cancel().ok()
    }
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
