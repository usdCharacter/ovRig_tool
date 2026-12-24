//! A skin in hand: its joints, the one whose weights are painted, what the
//! mesh shows of them, and the stroke.
//!
//! The weights are the engine's ([`ovrig_scene::Sculpt`]): a stroke is its
//! samples handed on, and what comes back is only coloured here. A finished
//! stroke is one [`Command::Sculpt`], written away from the thread that
//! draws; what is shown stands until the stage can be read again.

use crate::control_wires::pose_stamp;
use crate::mesh_in_hand::{sample, MeshInHand};
use crate::weights::{colour as heat_colour, Display};
use crate::ToolContext;
use ovrig_core::{Command, Heat, Transaction};
use ovrig_overlay::studio::View;
use ovrig_types::math::{self, Vec3};
use ovrig_types::{Brush, PathId, Result, Rgba, SculptHit, SculptTarget, SkinRows, Vec2};

/// What has no weight is shown as: clay, not a colour of the ramp.
const CLAY: [f32; 3] = [0.4, 0.4, 0.41];
/// The ramp is there from this weight on.
const SHOWS: f32 = 0.06;

/// A joint of the skin.
#[derive(Clone, Debug)]
pub struct Joint {
    /// The joint.
    pub prim: PathId,
    /// Its path.
    pub path: String,
    /// Its colour among the joints.
    pub hue: Rgba,
    /// Its weights are kept as they are.
    pub locked: bool,
}

impl Joint {
    /// Its name.
    pub fn name(&self) -> &str {
        self.path.rsplit('/').next().unwrap_or(&self.path)
    }
}

/// The joint wanted, before the skin is there to ask.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Want {
    /// The one that has most of this point.
    Owner(u32),
    /// This one, by its place in the skin's list.
    Joint(usize),
}

/// How a stroke's beginning went.
#[derive(Clone, Debug, PartialEq)]
pub enum Began {
    /// The brush is not on the skin.
    Missed,
    /// It cannot be drawn, and why.
    Refused(String),
    /// It is under way.
    Yes,
}

/// A stroke under way.
#[derive(Clone, Copy, Debug)]
struct Stroke {
    last: Vec2,
    radius: f64,
}

/// The skin in hand.
#[derive(Debug)]
pub struct Paint {
    /// The skin mover.
    pub mover: PathId,
    /// The mesh it moves.
    pub mesh: PathId,
    /// The joints, in the skin's order.
    pub joints: Vec<Joint>,
    /// The one painted.
    pub joint: usize,
    /// The one painted on the other side with it, when strokes go on both.
    pub partner: Option<usize>,
    /// How many points it has weight on.
    pub count: usize,
    /// The furthest a point's weights are from one together.
    pub sum_error: f32,
    /// How the weights are shown.
    pub view: View,
    /// The joint under a hand that is choosing, which the rest dims round.
    pub lit: Option<usize>,
    /// Why the skin cannot be painted.
    pub refused: Option<String>,
    /// Where the brush meets the skin, and its smoothed normal.
    pub over: Option<(SculptHit, Vec3)>,
    /// Goes up with every change of the colours.
    pub stamp: u64,
    want: Option<Want>,
    hand: MeshInHand,
    stroke: Option<Stroke>,
    /// What the mesh was last read at: edits, structure and time, and the
    /// pose.
    seen: Option<([u64; 3], u64)>,
    /// The colours are not of what is in hand.
    stale: bool,
    /// Strokes go on both sides, and the joint the partner was found for.
    mirror: bool,
    across: Option<usize>,
}

/// The axis of the mesh the sides are across: its left and right.
const ACROSS: u32 = 0;

/// The colour of joint `n` for a widget: golden-ratio steps round the
/// wheel, so that no two near each other in the list are alike.
pub fn hue(n: usize) -> Rgba {
    let h = (n as f32 * 0.618_034 + 0.08).fract() * 6.0;
    let channel = |shift: f32| {
        let k = (h + shift) % 6.0;
        let on = (2.0 - (k - 2.0).abs()).clamp(0.0, 1.0);
        0.95 * (1.0 - 0.5 + 0.5 * on)
    };
    Rgba::new(channel(2.0), channel(0.0), channel(4.0), 1.0)
}

/// One joint's weight as a colour on the mesh: the ramp over clay.
fn one(weight: f32) -> [f32; 3] {
    let ramp = heat_colour(Display::Heatmap, weight);
    if weight >= SHOWS {
        return ramp;
    }
    let t = (weight / SHOWS).max(0.0);
    let t = t * t * (3.0 - 2.0 * t);
    [0, 1, 2].map(|k| CLAY[k] + (ramp[k] - CLAY[k]) * t)
}

/// Every joint's colour, mixed by its weight.
fn all(rows: &SkinRows<'_>, hues: &[[f32; 3]], point: u32, lit: Option<usize>) -> [f32; 3] {
    let mut rgb = [0.0; 3];
    let mut on = 0.0;
    for (joint, weight) in rows.of(point) {
        let joint = joint as usize;
        if let Some(hue) = hues.get(joint) {
            for k in 0..3 {
                rgb[k] += hue[k] * weight;
            }
        }
        if Some(joint) == lit {
            on += weight;
        }
    }
    if lit.is_some() {
        let keep = 0.32 + 0.68 * on;
        rgb = [
            rgb[0] * keep + 0.12 * on,
            rgb[1] * keep + 0.08 * on,
            rgb[2] * keep,
        ];
    }
    rgb
}

/// The hue as it is on the mesh, which is lit: deeper than on a widget.
fn on_mesh(hue: Rgba) -> [f32; 3] {
    [hue.r, hue.g, hue.b].map(|c| c * c * 0.8)
}

/// How far off one a point's weights are together; nothing for a point
/// that has none.
fn off_one(rows: &SkinRows<'_>, point: u32) -> f32 {
    let sum: f32 = rows.of(point).map(|(_, w)| w).sum();
    if sum > 0.0 {
        (sum - 1.0).abs()
    } else {
        0.0
    }
}

impl Paint {
    /// Takes a skin in hand. An error is why it cannot be painted.
    pub fn open(
        ctx: &mut ToolContext<'_>,
        mover: PathId,
        mesh: PathId,
        want: Want,
        view: View,
    ) -> Paint {
        let mut paint = Paint {
            mover,
            mesh,
            joints: Vec::new(),
            joint: match want {
                Want::Joint(joint) => joint,
                Want::Owner(_) => 0,
            },
            count: 0,
            sum_error: 0.0,
            view,
            lit: None,
            refused: None,
            over: None,
            stamp: ctx.session.heat.as_ref().map_or(0, |heat| heat.stamp),
            want: Some(want),
            hand: MeshInHand::default(),
            stroke: None,
            seen: None,
            stale: true,
            partner: None,
            mirror: false,
            across: None,
        };
        paint.read_joints(ctx);
        paint
    }

    /// Reads the skin's joints. What was locked stays so.
    fn read_joints(&mut self, ctx: &mut ToolContext<'_>) {
        let had = std::mem::take(&mut self.joints);
        self.joints = ctx
            .scene
            .skin_influences(self.mover)
            .into_iter()
            .enumerate()
            .map(|(n, prim)| Joint {
                prim,
                path: ctx.scene.path_text(prim).unwrap_or_default(),
                hue: hue(n),
                locked: had.iter().any(|j| j.prim == prim && j.locked),
            })
            .collect();
        self.joint = self.joint.min(self.joints.len().saturating_sub(1));
    }

    /// The joint painted.
    pub fn joint(&self) -> Option<&Joint> {
        self.joints.get(self.joint)
    }

    /// Whether the skin is there to be drawn on.
    pub fn ready(&self) -> bool {
        self.hand.get().is_some() && self.want.is_none()
    }

    /// Whether a stroke is under way.
    pub fn stroking(&self) -> bool {
        self.stroke.is_some()
    }

    /// The weights as they now are, a stroke under way included.
    pub fn rows(&self) -> Option<SkinRows<'_>> {
        self.hand.get()?.skin()
    }

    /// The painted joint's weight on every point.
    pub fn values(&self) -> &[f32] {
        self.hand.get().map_or(&[], |sculpt| sculpt.values())
    }

    /// The joint that has most of a point.
    pub fn owner(&self, point: u32) -> Option<usize> {
        self.rows()?
            .of(point)
            .max_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(joint, _)| joint as usize)
            .filter(|joint| *joint < self.joints.len())
    }

    fn target(&self) -> SculptTarget {
        SculptTarget::Influence {
            mover: self.mover,
            influence: self.joint as u32,
        }
    }

    /// Paints another joint. It waits for nothing.
    pub fn choose(&mut self, joint: usize) {
        if joint < self.joints.len() && self.stroke.is_none() {
            self.want = None;
            self.joint = joint;
            self.stale = true;
        }
    }

    /// Goes to the joint wanted, once the skin can say which it is, and has
    /// that one in hand. Another of the same skin needs no scene.
    fn settle(&mut self, ctx: &mut ToolContext<'_>) {
        if let (Some(want), true) = (self.want, self.hand.get().is_some()) {
            self.want = None;
            let joint = match want {
                Want::Owner(point) => self.owner(point).unwrap_or(self.joint),
                Want::Joint(joint) => joint,
            };
            self.joint = joint.min(self.joints.len().saturating_sub(1));
            self.stale = true;
        }
        self.hand.aim(ctx.scene, ctx.session, Some(self.target()));
        if self.mirror && self.across != Some(self.joint) {
            self.meet_partner();
        }
    }

    /// Has strokes go on both sides, or on one. The engine finds the other
    /// side; an error is why it cannot.
    pub fn set_mirror(&mut self, on: bool) -> Result<()> {
        (self.mirror, self.partner, self.across) = (false, None, None);
        if on {
            let sculpt = self.hand.wait()?;
            sculpt.mirrored(ACROSS)?;
            self.mirror = true;
            self.meet_partner();
        }
        Ok(())
    }

    /// Finds the joint across from the one in hand. One with none says why
    /// when a stroke begins.
    fn meet_partner(&mut self) {
        let Some(sculpt) = self.hand.ready() else {
            return;
        };
        let partner = sculpt.mirrored(ACROSS).ok().and_then(|m| m.influence);
        self.across = Some(self.joint);
        self.partner = partner.map(|j| j as usize).filter(|j| *j != self.joint);
    }

    /// Shows the weights another way.
    pub fn show_as(&mut self, view: View) {
        self.stale |= self.view != view;
        self.view = view;
    }

    /// Lights a joint under a hand that is choosing.
    pub fn light(&mut self, joint: Option<usize>) {
        self.stale |= self.lit != joint;
        self.lit = joint;
    }

    /// Keeps up with the stage, before anything is drawn. Returns whether
    /// the skin is still there.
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
                self.read_joints(ctx);
                if self.joints.is_empty() {
                    return Ok(false);
                }
            }
            if seen.is_some_and(|seen| seen != now) {
                self.hand.stage_moved();
            }
        }
        self.settle(ctx);
        let fresh = self.hand.ready().is_some();
        self.refused = self.hand.refused().map(str::to_string);
        if fresh && self.want.is_some() {
            self.settle(ctx);
        }
        if let Some(news) = self.hand.sync(ctx.scene, ctx.session) {
            self.stale |= news.values;
        }
        self.lay(ctx)?;
        let mine = ctx
            .session
            .heat
            .as_ref()
            .is_some_and(|heat| heat.mesh == self.mesh && heat.stamp == self.stamp);
        if fresh && (self.stale || !mine) {
            self.colour(ctx);
        }
        Ok(true)
    }

    /// The colour of one point as the weights are shown.
    fn colour_of(
        view: View,
        lit: Option<usize>,
        values: &[f32],
        rows: Option<&SkinRows<'_>>,
        hues: &[[f32; 3]],
        point: usize,
    ) -> [f32; 3] {
        match (view, rows) {
            (View::All, Some(rows)) => all(rows, hues, point as u32, lit),
            _ => one(values.get(point).copied().unwrap_or(0.0)),
        }
    }

    fn hues(&self) -> Vec<[f32; 3]> {
        self.joints.iter().map(|j| on_mesh(j.hue)).collect()
    }

    /// Colours the whole mesh.
    fn colour(&mut self, ctx: &mut ToolContext<'_>) {
        let hues = self.hues();
        let Some(sculpt) = self.hand.get() else {
            return;
        };
        let (values, rows) = (sculpt.values(), sculpt.skin());
        let colors = (0..values.len())
            .flat_map(|p| Paint::colour_of(self.view, self.lit, values, rows.as_ref(), &hues, p))
            .collect();
        self.count = values.iter().filter(|w| **w > 0.0).count();
        self.sum_error = rows.as_ref().map_or(0.0, |rows| {
            (0..values.len() as u32)
                .map(|p| off_one(rows, p))
                .fold(0.0, f32::max)
        });
        self.stale = false;
        self.stamp += 1;
        ctx.session.heat = Some(Heat {
            mesh: self.mesh,
            colors,
            per_face: false,
            stamp: self.stamp,
            touched: Default::default(),
            workspace: super::WORKSPACE,
        });
    }

    /// Colours the points a stroke changed.
    fn touch_up(&mut self, ctx: &mut ToolContext<'_>, points: &[u32]) {
        let hues = if self.view == View::All {
            self.hues()
        } else {
            Vec::new()
        };
        let (Some(sculpt), Some(heat)) = (self.hand.get(), ctx.session.heat.as_mut()) else {
            return;
        };
        if points.is_empty() || heat.mesh != self.mesh {
            return;
        }
        let (values, rows) = (sculpt.values(), sculpt.skin());
        for point in points {
            let i = *point as usize;
            if let Some(rgb) = heat.colors.get_mut(i * 3..i * 3 + 3) {
                let new = Paint::colour_of(self.view, self.lit, values, rows.as_ref(), &hues, i);
                rgb.copy_from_slice(&new);
            }
        }
        self.stamp += 1;
        heat.touched.note(heat.stamp, self.stamp, points);
        heat.stamp = self.stamp;
    }

    /// Where the brush meets the skin under a pane position, for the ring.
    /// Returns whether it does.
    pub fn hover(&mut self, ctx: &mut ToolContext<'_>, at: Vec2) -> bool {
        let hit = self.hand.under(ctx, at);
        self.rest_on(hit);
        self.over.is_some()
    }

    /// The ring's normal follows the surface's and does not jump with each
    /// face.
    fn rest_on(&mut self, hit: Option<SculptHit>) {
        self.over = hit.map(|hit| {
            let normal = match self.over {
                Some((_, last)) if math::dot(last, hit.normal) > 0.0 => math::normalize(math::add(
                    math::scaled(last, 0.7),
                    math::scaled(hit.normal, 0.3),
                )),
                _ => hit.normal,
            };
            (hit, normal)
        });
    }

    /// Whether the skin is under a pane position, asking nothing of a scene
    /// that is away.
    pub fn under(&self, ctx: &mut ToolContext<'_>, at: Vec2) -> Option<SculptHit> {
        self.hand.under(ctx, at)
    }

    /// Begins a stroke at a pane position with a brush `size` pixels round.
    /// `brush` makes the engine's brush of the radius that is in the world.
    pub fn begin(
        &mut self,
        ctx: &mut ToolContext<'_>,
        at: Vec2,
        size: f32,
        press: f32,
        time: f64,
        brush: impl FnOnce(f64) -> Brush,
    ) -> Result<Began> {
        self.drop_stroke(ctx);
        if !ctx.session.landing {
            self.keep_up(ctx)?;
        }
        // A skin that is still being opened is waited for: a hand is on it.
        if let Err(error) = self.hand.wait() {
            let (origin, direction) = ctx.view.ray(at);
            let met = ctx.scene.mesh_cast(origin, direction).map(|hit| hit.mesh);
            return Ok(if met == Some(self.mesh) {
                Began::Refused(error.message)
            } else {
                Began::Missed
            });
        }
        self.settle(ctx);
        let Some(hit) = self.hand.under(ctx, at) else {
            return Ok(Began::Missed);
        };
        if let Some(joint) = self.joint().filter(|joint| joint.locked) {
            let name = joint.name();
            return Ok(Began::Refused(format!(
                "{name} is locked: unlock it on the strip to paint it"
            )));
        }
        if self.stale || ctx.session.heat.is_none() {
            self.colour(ctx);
        }
        let radius = f64::from(size) * ctx.view.units_per_pixel(hit.position);
        let brush = Brush {
            locked: (0..self.joints.len())
                .filter(|j| self.joints[*j].locked)
                .map(|j| j as u32)
                .collect(),
            mirror: self.mirror.then_some(ACROSS),
            ..brush(radius)
        };
        if let Err(error) = self.hand.begin(&brush) {
            return Ok(Began::Refused(error.message));
        }
        self.stroke = Some(Stroke { last: at, radius });
        self.meet(ctx, at, press, time);
        self.lay(ctx)?;
        Ok(Began::Yes)
    }

    /// The pen is over a pane position.
    fn meet(&mut self, ctx: &mut ToolContext<'_>, at: Vec2, press: f32, time: f64) {
        if let Some(hit) = self.hand.under(ctx, at) {
            self.hand.put(sample(ctx.view, &hit, press, time));
            self.rest_on(Some(hit));
        }
    }

    /// Carries the stroke to a pane position, following the surface on the
    /// way so that a fast hand leaves no gaps.
    pub fn carry(&mut self, ctx: &mut ToolContext<'_>, to: Vec2, press: f32, time: f64) {
        let Some(Stroke { last, radius }) = self.stroke else {
            return;
        };
        let pixels = self.over.map_or(16.0, |(hit, _)| {
            (radius / ctx.view.units_per_pixel(hit.position).max(1e-9)) as f32
        });
        let steps = ((to.distance(last) / (pixels * 0.5).max(2.0)).ceil() as usize).clamp(1, 4);
        for step in 1..=steps {
            let t = step as f32 / steps as f32;
            let at = Vec2::new(last.x + (to.x - last.x) * t, last.y + (to.y - last.y) * t);
            self.meet(ctx, at, press, time);
        }
        self.stroke = Some(Stroke { last: to, radius });
    }

    /// Where the stroke under way is.
    pub fn stroke_at(&self) -> Option<Vec2> {
        self.stroke.map(|stroke| stroke.last)
    }

    /// Lays down what the stroke has gone over since it last did, in one
    /// call.
    fn lay(&mut self, ctx: &mut ToolContext<'_>) -> Result<()> {
        if self.stroke.is_none() {
            return Ok(());
        }
        let points = self.hand.lay()?.map(|change| change.points.to_vec());
        if let Some(points) = points {
            self.touch_up(ctx, &points);
        }
        Ok(())
    }

    /// Ends the stroke and sends it to the stage as one step, named after
    /// what was done. Returns whether anything changed.
    pub fn end(&mut self, ctx: &mut ToolContext<'_>, did: &str) -> Result<bool> {
        self.lay(ctx)?;
        if self.stroke.take().is_none() {
            return Ok(false);
        }
        let (stroke, points) = {
            let (stroke, change) = self.hand.end()?;
            (stroke, change.points.to_vec())
        };
        self.touch_up(ctx, &points);
        let values = self.values();
        self.count = values.iter().filter(|w| **w > 0.0).count();
        if let Some(rows) = self.rows() {
            let most = stroke
                .points
                .iter()
                .copied()
                .map(|p| off_one(&rows, p))
                .fold(self.sum_error, f32::max);
            self.sum_error = most;
        }
        if stroke.points.is_empty() {
            return Ok(false);
        }
        let name = self.joint().map(Joint::name).unwrap_or_default();
        ctx.session.commit(
            Transaction {
                label: format!("{did} {name}"),
                commands: vec![Command::Sculpt(stroke)],
            },
            false,
        );
        Ok(true)
    }

    /// Drops the stroke: the weights and their colours go back to what it
    /// began on. Returns whether there was one.
    pub fn drop_stroke(&mut self, ctx: &mut ToolContext<'_>) -> bool {
        let points = self.hand.cancel().map(|change| change.points.to_vec());
        if let Some(points) = points {
            self.touch_up(ctx, &points);
        }
        self.stroke.take().is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_weight_is_clay_and_a_little_is_the_ramp() {
        assert_eq!(one(0.0), CLAY);
        assert_eq!(one(0.5), heat_colour(Display::Heatmap, 0.5));
        assert_eq!(one(SHOWS), heat_colour(Display::Heatmap, SHOWS));
    }

    #[test]
    fn joints_near_each_other_in_the_list_have_colours_apart() {
        for n in 0..60 {
            let (a, b) = (hue(n), hue(n + 1));
            let far = (a.r - b.r)
                .abs()
                .max((a.g - b.g).abs())
                .max((a.b - b.b).abs());
            assert!(far > 0.15, "{n}: {a:?} {b:?}");
            for c in [a.r, a.g, a.b] {
                assert!((0.45..=0.96).contains(&c));
            }
        }
    }

    #[test]
    fn a_point_is_its_joints_mixed_and_a_lit_joint_stands_out() {
        let rows = SkinRows {
            slots: 2,
            influences: &[0, 1, 1, -1],
            weights: &[0.25, 0.75, 1.0, 0.0],
        };
        let hues = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0]];
        assert_eq!(all(&rows, &hues, 0, None), [0.25, 0.75, 0.0]);
        assert_eq!(all(&rows, &hues, 1, None), [0.0, 1.0, 0.0]);
        assert!(all(&rows, &hues, 1, Some(0))[1] < 0.4);
        assert_eq!(off_one(&rows, 0), 0.0);
        assert_eq!(rows.of(7).count(), 0);
    }
}
