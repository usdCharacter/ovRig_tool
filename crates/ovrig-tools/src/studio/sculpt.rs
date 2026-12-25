//! A mesh in hand to be sculpted: its own points, and the stroke.
//!
//! The brushes are the engine's ([`ovrig_scene::Sculpt`]). What a stroke
//! moves is held ahead of the stage in [`ovrig_core::LivePoints`], of which
//! the viewport sends on what moved, and a finished stroke is one
//! [`Command::Sculpt`] written away from the thread that draws. A mesh a rig
//! moves is sculpted where it is seen and written where it is authored.

use super::paint::{Began, Ended};
use super::pen::Pen;
use crate::control_wires::pose_stamp;
use crate::ToolContext;
use ovrig_core::{Command, LivePoints, Session, Transaction};
use ovrig_types::{Brush, PathId, Result, SculptTarget, Vec2};

/// The axis of the mesh the sides are across: its left and right.
const ACROSS: u32 = 0;

/// The mesh in hand.
#[derive(Debug)]
pub struct Sculpt {
    /// The mesh.
    pub mesh: PathId,
    /// Its name.
    pub name: String,
    /// The mesh in the hand and the pen on it.
    pub pen: Pen,
    /// Why it cannot be sculpted.
    pub refused: Option<String>,
    /// How many points the last stroke moved.
    pub touched: usize,
    mirror: bool,
    /// Its points are written at the scene's time and not as they are at
    /// every time.
    keyed: bool,
    stamp: u64,
    /// What the mesh was last read at: edits, structure and time, and the
    /// pose.
    seen: Option<([u64; 3], u64)>,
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
    /// Takes a mesh's own points in hand.
    pub fn open(ctx: &mut ToolContext<'_>, mesh: PathId) -> Sculpt {
        let path = ctx.scene.path_text(mesh).unwrap_or_default();
        Sculpt {
            mesh,
            name: path.rsplit('/').next().unwrap_or(&path).to_string(),
            pen: Pen::default(),
            refused: None,
            touched: 0,
            mirror: false,
            keyed: keyed(ctx, mesh),
            stamp: ctx.session.live.points.as_ref().map_or(0, |p| p.stamp),
            seen: None,
        }
    }

    /// Whether the mesh is there to be drawn on.
    pub fn ready(&self) -> bool {
        self.pen.hand.get().is_some()
    }

    /// Has strokes go on both sides, or on one. An error is why the mesh has
    /// no other side.
    pub fn set_mirror(&mut self, on: bool) -> Result<()> {
        self.mirror = false;
        if on {
            self.pen.hand.wait()?.mirrored(ACROSS)?;
            self.mirror = true;
        }
        Ok(())
    }

    /// Keeps up with the stage, before anything is drawn. Returns whether
    /// the mesh is still there.
    pub fn keep_up(&mut self, ctx: &mut ToolContext<'_>) -> Result<bool> {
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
                if ctx.scene.prim_info(self.mesh).is_none() {
                    return Ok(false);
                }
                self.keyed = keyed(ctx, self.mesh);
            }
            if seen.is_some_and(|seen| seen != now) {
                self.pen.hand.stage_moved();
            }
        }
        let target = SculptTarget::Points {
            mesh: self.mesh,
            time: if self.keyed {
                ctx.session.time()
            } else {
                f64::NAN
            },
        };
        self.pen.hand.aim(ctx.scene, ctx.session, Some(target));
        self.pen.hand.ready();
        self.refused = self.pen.hand.refused().map(str::to_string);
        self.pen.hand.sync(ctx.scene, ctx.session);
        self.lay(ctx.session)?;
        self.let_go(ctx.session);
        Ok(true)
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
            self.keep_up(ctx)?;
        }
        // A mesh that is still being opened is waited for: a hand is on it.
        if let Err(error) = self.pen.hand.wait() {
            let (origin, direction) = ctx.view.ray(at);
            let met = ctx.scene.mesh_cast(origin, direction).map(|hit| hit.mesh);
            return Ok(if met == Some(self.mesh) {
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
                label: format!("{did} {}", self.name),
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
