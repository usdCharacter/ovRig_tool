//! The wiggle: the control nearest a joint turned a little from where it
//! is, to see what the weights do. A preview, always: the scene is given
//! values to evaluate with and none to keep, and at rest it is given none.

use crate::ToolContext;
use ovrig_scene::AvarIds;
use ovrig_types::math::{self, Vec3};
use ovrig_types::{Matrix4, PathId, Result, RigRole, Vec2};

/// How far the control turns at the ball's end, in degrees.
const MOST: f64 = 34.0;
const REST: Vec2 = Vec2::new(0.0, 0.0);

/// A channel that is turned: its attribute, its value at rest and which way.
#[derive(Clone, Copy, Debug)]
struct Channel {
    attribute: PathId,
    rest: f64,
    way: f64,
}

/// The wiggle.
#[derive(Clone, Debug)]
pub struct Wiggle {
    /// Where the ball is, each way -1 to 1.
    at: Vec2,
    /// What the scene was last given.
    shown: Vec2,
    /// The control turned, sideways and up and down.
    turned: Option<(PathId, [Channel; 2])>,
    /// That control's name.
    name: String,
    /// The ball is still swinging from the joint before: nothing of this
    /// one's.
    deaf: bool,
}

impl Default for Wiggle {
    fn default() -> Wiggle {
        Wiggle {
            at: REST,
            shown: REST,
            turned: None,
            name: String::new(),
            deaf: false,
        }
    }
}

impl Wiggle {
    /// The ball is here, under a `hand` or swinging back by itself.
    pub fn set(&mut self, at: Vec2, hand: bool) {
        if hand {
            self.deaf = false;
        } else if self.deaf {
            self.deaf = at != REST;
            return;
        }
        self.at = at;
    }

    /// Back to rest at once: the joint is another, or the brush is away.
    pub fn drop(&mut self) {
        self.deaf = true;
        self.at = REST;
    }

    /// The control that is turned, by its name.
    pub fn control(&self) -> Option<&str> {
        self.turned.as_ref().map(|_| self.name.as_str())
    }

    /// Whether the scene shows anything but the pose it had.
    pub fn moving(&self) -> bool {
        self.shown != REST
    }

    /// Gives the scene what the ball says, once a frame and never while it
    /// is away. At rest it is given nothing, which is the pose as it was.
    pub fn show(&mut self, ctx: &mut ToolContext<'_>, joint: Option<PathId>) -> Result<()> {
        if self.at == self.shown || ctx.session.landing {
            return Ok(());
        }
        if self.at == REST || joint.is_none() {
            self.at = REST;
            self.shown = REST;
            self.turned = None;
            return ctx.scene.set_overrides(&[]);
        }
        if self.turned.is_none() {
            self.turned = joint.and_then(|joint| nearest(ctx, joint));
            let path = self.turned.map(|(control, _)| ctx.scene.path_text(control));
            let path = path.and_then(Result::ok).unwrap_or_default();
            self.name = path.rsplit('/').next().unwrap_or_default().to_string();
        }
        let Some((_, channels)) = self.turned else {
            return Ok(());
        };
        let by = [self.at.x, self.at.y];
        let values: Vec<(PathId, Vec<f64>)> = channels
            .iter()
            .zip(by)
            .map(|(c, by)| (c.attribute, vec![c.rest + c.way * f64::from(by) * MOST]))
            .collect();
        self.shown = self.at;
        ctx.scene.set_overrides(&values)
    }
}

/// Where a prim is in the newest pose.
pub fn place(ctx: &ToolContext<'_>, prim: PathId) -> Option<Vec3> {
    let world = match ctx.view.world.get(&prim) {
        Some(world) => *world,
        None => ctx.scene.control_frame(prim).ok()?.world,
    };
    Some(math::translation(&world))
}

/// The control nearest a joint, one that is drawn before one that is put away,
/// and the two of its rotations that turn it across the view and toward it.
fn nearest(ctx: &mut ToolContext<'_>, joint: PathId) -> Option<(PathId, [Channel; 2])> {
    let at = place(ctx, joint)?;
    let mut best: Option<(f64, PathId)> = None;
    for rig in ctx.scene.rigs() {
        for mover in ctx.scene.movers(rig) {
            if mover.role != RigRole::Control {
                continue;
            }
            let Some(from) = place(ctx, mover.prim) else {
                continue;
            };
            let far = math::length(math::sub(from, at));
            // One that is put away counts as three times as far.
            let far = if ctx.scene.control_drawn(mover.prim) {
                far
            } else {
                far * 3.0 + 1e-6
            };
            if best.is_none_or(|(least, _)| far < least) {
                best = Some((far, mover.prim));
            }
        }
    }
    let control = best?.1;
    let frame = ctx.scene.control_frame(control).ok()?;
    let ids = AvarIds::of(ctx.scene, control).ok()?;
    let row = |m: &Matrix4, k: usize| math::normalize([m[k * 4], m[k * 4 + 1], m[k * 4 + 2]]);
    let axis = |k: usize| row(&frame.world, k);
    let of_camera = |k: usize| row(&ctx.view.camera.world_from_camera, k);
    let along = |to: Vec3, but: Option<usize>| {
        (0..3)
            .filter(|k| Some(*k) != but)
            .map(|k| (k, math::dot(axis(k), to)))
            .max_by(|a, b| a.1.abs().total_cmp(&b.1.abs()))
    };
    let (across, facing) = along(of_camera(2), None)?;
    let (toward, sideways) = along(of_camera(0), Some(across))?;
    let channel = |k: usize, way: f64| Channel {
        attribute: ids.rotate[k],
        rest: frame.avars.rotate[k],
        way: if way * frame.avars.sign[k] < 0.0 {
            -1.0
        } else {
            1.0
        },
    };
    // The ball to the right turns it clockwise, and down turns it down.
    Some((
        control,
        [channel(across, -facing), channel(toward, sideways)],
    ))
}
