//! A skin in hand: its joints, those whose weights are painted, what the mesh
//! shows of them, and the stroke. Several joints are painted as one, by the
//! weight they have together.
//!
//! The weights are the engine's ([`ovrig_scene::Sculpt`]): a stroke is its
//! samples handed on, and what comes back is only coloured here. A finished
//! stroke is one [`Command::Sculpt`], written away from the thread that
//! draws; what is shown stands until the stage can be read again.

use super::pen::Pen;
use super::recall::FREE;
use super::seen_now;
use crate::weights::{colour as heat_colour, Display};
use crate::ToolContext;
use ovrig_core::{Command, Heat, LivePoints, Session, Transaction};
use ovrig_overlay::studio::View;
use ovrig_types::{
    Brush, Error, PathId, Result, Rgba, SculptTarget, SkinRows, SkinShare, Status, Vec2,
};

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
    /// What it is to be on is still being made ready: it is to be tried
    /// again.
    NotYet,
    /// The shape is not on enough to be sculpted, in so many words.
    TooLittle(String),
    /// It is under way.
    Yes,
}

impl Began {
    /// What the mesh in hand had against it.
    pub fn failed(error: Error) -> Began {
        match error.status {
            Status::Pending => Began::NotYet,
            _ => Began::Refused(error.message),
        }
    }
}

/// How a stroke's end went.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ended {
    /// There was none.
    None,
    /// It changed nothing.
    Same,
    /// It is on its way to the stage.
    Sent,
}

/// The weights of a skin as an undo or a redo will leave them: what is shown
/// in place of those in the hand until the stage has done it.
#[derive(Debug)]
struct Foreseen {
    slots: u32,
    influences: Vec<i32>,
    weights: Vec<f32>,
    /// What those in hand have together on each point.
    values: Vec<f32>,
}

impl Foreseen {
    fn rows(&self) -> SkinRows<'_> {
        SkinRows {
            slots: self.slots,
            influences: &self.influences,
            weights: &self.weights,
        }
    }

    /// Has the values be those of these joints.
    fn aim(&mut self, hand: &[usize]) {
        let slots = (self.slots as usize).max(1);
        let rows = (self.influences.chunks_exact(slots)).zip(self.weights.chunks_exact(slots));
        // Joint by joint, as the hand adds them: another order rounds
        // otherwise.
        let sum = |(js, ws): (&[i32], &[f32])| {
            let of = |joint: &usize| -> f32 {
                let theirs = js.iter().zip(ws);
                let theirs = theirs.filter(|(j, w)| **w > 0.0 && **j as usize == *joint);
                theirs.map(|(_, w)| w).sum()
            };
            hand.iter().map(of).sum()
        };
        self.values = rows.map(sum).collect();
    }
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
    /// The one painted, or that leads those that are.
    pub joint: usize,
    /// The ones painted together with it, the last taken first.
    pub others: Vec<usize>,
    /// The names of all of them, that one's first.
    pub names: Vec<String>,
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
    /// The ones in hand are lit as well: a hand is gathering.
    pub glow: bool,
    /// Why the skin cannot be painted.
    pub refused: Option<String>,
    /// The mesh in the hand and the pen on it.
    pub pen: Pen,
    /// Goes up with every change of the colours.
    pub stamp: u64,
    /// Goes up when the weights are others: a stroke, or the stage's.
    pub turns: u64,
    want: Option<Want>,
    /// What the mesh was last read at: edits, structure and time, and the
    /// pose.
    seen: Option<([u64; 3], u64)>,
    /// The colours are not of what is in hand.
    stale: bool,
    /// The joints that are lit are others than these, which the colours
    /// are of.
    relit: bool,
    shone: Vec<bool>,
    /// Strokes go on both sides, and the joint the partner was found for.
    mirror: bool,
    /// The engine has found the other side, or why it did not.
    paired: bool,
    /// Why the skin has no other side, once a mirror was asked for.
    pub alone: Option<String>,
    across: Option<usize>,
    /// The weights an undo on its way will come to.
    foreseen: Option<Foreseen>,
    /// The stamp of the points shown of the skin ahead of the stage.
    posed: Option<u64>,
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
fn all(rows: &SkinRows<'_>, hues: &[[f32; 3]], point: u32, lit: &[bool]) -> [f32; 3] {
    let mut rgb = [0.0; 3];
    let mut on = 0.0;
    for (joint, weight) in rows.of(point) {
        let joint = joint as usize;
        if let Some(hue) = hues.get(joint) {
            for k in 0..3 {
                rgb[k] += hue[k] * weight;
            }
        }
        if lit.get(joint) == Some(&true) {
            on += weight;
        }
    }
    if !lit.is_empty() {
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
        locked: &[PathId],
    ) -> Paint {
        let mut paint = Paint {
            mover,
            mesh,
            joints: Vec::new(),
            joint: match want {
                Want::Joint(joint) => joint,
                Want::Owner(_) => 0,
            },
            others: Vec::new(),
            names: Vec::new(),
            count: 0,
            sum_error: 0.0,
            view,
            lit: None,
            glow: false,
            refused: None,
            pen: Pen::default(),
            stamp: ctx.session.heat.as_ref().map_or(0, |heat| heat.stamp),
            want: Some(want),
            seen: None,
            stale: true,
            relit: false,
            shone: Vec::new(),
            turns: 0,
            partner: None,
            mirror: false,
            paired: false,
            alone: None,
            across: None,
            foreseen: None,
            posed: None,
        };
        paint.read_joints(ctx);
        for joint in &mut paint.joints {
            joint.locked = locked.contains(&joint.prim);
        }
        paint
    }

    /// Reads the skin's joints. What was locked stays so, and what is in
    /// hand.
    fn read_joints(&mut self, ctx: &mut ToolContext<'_>) {
        let had = std::mem::take(&mut self.joints);
        let held: Vec<PathId> = (self.hand())
            .filter_map(|j| had.get(j).map(|j| j.prim))
            .collect();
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
        let place = |prim| self.joints.iter().position(|j| j.prim == prim);
        let mut now = held.into_iter().filter_map(place);
        let lead = now.next().unwrap_or(self.joint);
        self.others = now.collect();
        self.joint = lead.min(self.joints.len().saturating_sub(1));
        self.name();
    }

    /// Those painted, the one that leads first.
    pub fn hand(&self) -> impl Iterator<Item = usize> + '_ {
        std::iter::once(self.joint).chain(self.others.iter().copied())
    }

    /// Whether a joint is one of those painted.
    pub fn holds(&self, joint: usize) -> bool {
        self.joint == joint || self.others.contains(&joint)
    }

    /// How many of those painted are locked.
    pub fn locks(&self) -> usize {
        let locked = |j: &usize| self.joints.get(*j).is_some_and(|j| j.locked);
        self.hand().filter(locked).count()
    }

    fn name(&mut self) {
        let name = |j: usize| self.joints.get(j).map(|j| j.name().to_string());
        self.names = self.hand().filter_map(name).collect();
    }

    /// What is painted, in words.
    pub fn called(&self) -> String {
        match self.names.as_slice() {
            [one] => one.clone(),
            some => format!("{} joints", some.len()),
        }
    }

    /// The joint painted.
    pub fn joint(&self) -> Option<&Joint> {
        self.joints.get(self.joint)
    }

    /// Whether the skin is there to be drawn on.
    pub fn ready(&self) -> bool {
        self.pen.hand.get().is_some() && self.want.is_none()
    }

    /// The weights as they now are, a stroke under way included.
    pub fn rows(&self) -> Option<SkinRows<'_>> {
        if let Some(foreseen) = &self.foreseen {
            return Some(foreseen.rows());
        }
        self.pen.hand.get()?.skin()
    }

    /// The painted joint's weight on every point.
    pub fn values(&self) -> &[f32] {
        if let Some(foreseen) = &self.foreseen {
            return &foreseen.values;
        }
        self.pen.hand.get().map_or(&[], |sculpt| sculpt.values())
    }

    /// What the joints have on some points, or on the whole mesh with none.
    pub fn shares(&self, points: &[u32]) -> Vec<SkinShare> {
        let hand = self.pen.hand.get();
        hand.map_or_else(Vec::new, |sculpt| sculpt.shares(points))
    }

    /// The other joints with more than `least` where these have some.
    pub fn beside(&self, joints: &[u32], least: f32) -> Vec<SkinShare> {
        let hand = self.pen.hand.get();
        hand.map_or_else(Vec::new, |sculpt| sculpt.neighbours(joints, least))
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
            influences: self.hand().map(|j| j as u32).collect(),
        }
    }

    /// Paints another joint. It waits for nothing.
    pub fn choose(&mut self, joint: usize) {
        self.gather(&[joint]);
    }

    /// Paints these joints together, the first leading. It waits for
    /// nothing.
    pub fn gather(&mut self, joints: &[usize]) {
        let there = |j: &&usize| **j < self.joints.len();
        let mut hand: Vec<usize> = Vec::with_capacity(joints.len());
        for joint in joints.iter().filter(there) {
            if !hand.contains(joint) {
                hand.push(*joint);
            }
        }
        if hand.is_empty() || self.pen.stroking() {
            return;
        }
        self.want = None;
        self.joint = hand.remove(0);
        self.others = hand;
        let now: Vec<usize> = self.hand().collect();
        if let Some(foreseen) = &mut self.foreseen {
            foreseen.aim(&now);
        }
        // All of them are shown the same whichever is in hand, but for the
        // light on it.
        self.stale |= self.view != View::All;
        self.relit = true;
        self.name();
        if self.mirror {
            self.across = None;
        }
    }

    /// Goes to the joint wanted, once the skin can say which it is, and has
    /// that one in hand. Another of the same skin needs no scene.
    fn settle(&mut self, ctx: &mut ToolContext<'_>) {
        if let (Some(want), true) = (self.want, self.pen.hand.get().is_some()) {
            self.want = None;
            let joint = match want {
                Want::Owner(point) => self.owner(point).unwrap_or(self.joint),
                Want::Joint(joint) => joint,
            };
            self.joint = joint.min(self.joints.len().saturating_sub(1));
            self.others.clear();
            self.name();
            self.stale = true;
        }
        self.pen
            .hand
            .aim(ctx.scene, ctx.session, Some(self.target()));
        self.pair();
        if self.mirror && self.paired && self.across != Some(self.joint) {
            self.meet_partner();
        }
    }

    /// Has strokes go on both sides, or on one. The engine finds the other
    /// side.
    pub fn set_mirror(&mut self, on: bool) {
        (self.mirror, self.partner, self.across) = (on, None, None);
        (self.paired, self.alone) = (false, None);
        self.pair();
    }

    /// Finds the other side once the mesh is there to ask.
    fn pair(&mut self) {
        if !self.mirror || self.paired {
            return;
        }
        if let Some(sculpt) = self.pen.hand.ready() {
            self.paired = true;
            match sculpt.mirrored(ACROSS) {
                Ok(_) => self.meet_partner(),
                Err(error) => {
                    self.mirror = false;
                    self.alone = Some(error.message);
                }
            }
        }
    }

    /// Whether a stroke begun here is to be held: the skin is still being
    /// made ready.
    pub fn not_yet(&mut self, ctx: &mut ToolContext<'_>, at: Vec2) -> bool {
        let there = self.keep_up(ctx).unwrap_or(false);
        there && self.pen.hand.not_yet(ctx, self.mesh, at)
    }

    /// Finds the joint across from the one in hand. One with none says why
    /// when a stroke begins.
    fn meet_partner(&mut self) {
        let Some(sculpt) = self.pen.hand.ready() else {
            return;
        };
        let mirrored = sculpt.mirrored(ACROSS).ok();
        let partner = mirrored.and_then(|m| m.influences.first().copied());
        self.across = Some(self.joint);
        self.partner =
            (partner.map(|j| j as usize)).filter(|j| *j != self.joint && self.others.is_empty());
    }

    /// Shows the weights another way.
    pub fn show_as(&mut self, view: View) {
        self.stale |= self.view != view;
        self.view = view;
    }

    /// Lights a joint under a hand that is choosing.
    pub fn light(&mut self, joint: Option<usize>) {
        self.relit |= self.lit != joint;
        self.lit = joint;
    }

    /// Lights those in hand with it, while more are taken.
    pub fn light_all(&mut self, on: bool) {
        self.relit |= self.glow != on;
        self.glow = on;
    }

    /// Which joints are lit, by their places; none at all when no hand is
    /// choosing.
    fn lights(&self) -> Vec<bool> {
        if self.view != View::All || (self.lit.is_none() && !self.glow) {
            return Vec::new();
        }
        let on = |j| self.lit == Some(j) || (self.glow && self.holds(j));
        (0..self.joints.len()).map(on).collect()
    }

    /// Has the skin made ready before a hand is to be on it
    /// ([`Paint::take_early`]), with nothing shown of it.
    pub fn open_early(&mut self, ctx: &mut ToolContext<'_>) {
        self.seen = Some(seen_now(ctx));
        self.pen.hand.early();
        let target = self.target();
        self.pen.hand.aim(ctx.scene, ctx.session, Some(target));
    }

    /// It is to be painted, `want` first.
    pub fn take_early(&mut self, want: Want) {
        self.want = Some(want);
        self.pen.hand.taken();
    }

    /// Keeps up with the stage, before anything is drawn. Returns whether
    /// the skin is still there.
    pub fn keep_up(&mut self, ctx: &mut ToolContext<'_>) -> Result<bool> {
        if !ctx.session.landing {
            let now = seen_now(ctx);
            let seen = self.seen.replace(now);
            if seen.is_some_and(|seen| seen.0[1] != now.0[1]) {
                self.read_joints(ctx);
                if self.joints.is_empty() {
                    return Ok(false);
                }
            }
            if seen.is_some_and(|seen| seen != now) {
                self.pen.hand.stage_moved();
            }
        }
        self.settle(ctx);
        let fresh = self.pen.hand.ready().is_some();
        self.refused = self.pen.hand.refused().map(str::to_string);
        if fresh && self.want.is_some() {
            self.settle(ctx);
        }
        if let Some(news) = self.pen.hand.sync(ctx.scene, ctx.session) {
            self.stale |= news.values;
            self.turns += u64::from(news.values);
        }
        if !ctx.session.unsettled() && self.pen.hand.as_staged().is_some() {
            self.see_the_stage(ctx);
        }
        self.lay(ctx)?;
        let mine = ctx
            .session
            .heat
            .as_ref()
            .is_some_and(|heat| heat.mesh == self.mesh && heat.stamp == self.stamp);
        if fresh && (self.stale || !mine) {
            self.colour(ctx);
        } else if fresh && self.relit {
            self.relight(ctx);
        }
        Ok(true)
    }

    /// The colour of one point as the weights are shown.
    fn colour_of(
        view: View,
        lit: &[bool],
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
        let (hues, lit) = (self.hues(), self.lights());
        if self.pen.hand.get().is_none() {
            return;
        }
        let (values, rows) = (self.values(), self.rows());
        let colors = (0..values.len())
            .flat_map(|p| Paint::colour_of(self.view, &lit, values, rows.as_ref(), &hues, p))
            .collect();
        self.sum_up();
        (self.relit, self.shone) = (false, lit);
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

    /// Counts what the joints in hand have, and how far off one the weights
    /// are.
    fn sum_up(&mut self) {
        let (values, rows) = (self.values(), self.rows());
        let count = values.iter().filter(|w| **w > 0.0).count();
        let most = rows.map_or(0.0, |rows| {
            (0..values.len() as u32)
                .map(|p| off_one(&rows, p))
                .fold(0.0, f32::max)
        });
        (self.count, self.sum_error) = (count, most);
    }

    /// The weights as the stage has them, each slot's influence and what it
    /// has, once they are known to be. The first is how many numbers that is
    /// a point, `least` or more.
    pub fn as_staged(&self, least: usize) -> Option<(usize, Vec<f32>)> {
        self.pen.hand.as_staged()?;
        let rows = self.pen.hand.get()?.skin()?;
        let slots = (rows.slots as usize).max(1);
        let wide = least.max(slots * 2);
        let each = (rows.influences.chunks_exact(slots)).zip(rows.weights.chunks_exact(slots));
        let mut table = Vec::with_capacity(rows.weights.len() / slots * wide);
        for (influences, weights) in each {
            for (influence, weight) in influences.iter().zip(weights) {
                // In a slot of no weight it means nothing.
                let there = *weight > 0.0;
                table.extend(if there {
                    [*influence as f32, *weight]
                } else {
                    FREE
                });
            }
            table.extend((slots..wide / 2).flat_map(|_| FREE));
        }
        Some((wide, table))
    }

    /// Shows the weights an undo or a redo will come to, a table as
    /// [`Paint::as_staged`] gives it, which is another at `moved`.
    pub fn foresee(
        &mut self,
        ctx: &mut ToolContext<'_>,
        (wide, table): (usize, &[f32]),
        moved: &[u32],
    ) {
        if moved.is_empty() {
            return;
        }
        let each = table.as_chunks::<2>().0.iter();
        let mut foreseen = Foreseen {
            slots: (wide / 2) as u32,
            influences: each.clone().map(|slot| slot[0] as i32).collect(),
            weights: each.map(|slot| slot[1]).collect(),
            values: Vec::new(),
        };
        foreseen.aim(&self.hand().collect::<Vec<_>>());
        self.foreseen = Some(foreseen);
        self.turns += 1;
        self.sum_up();
        self.touch_up(ctx, moved);
    }

    /// Shows the skin with these points until the stage is there, which are
    /// others at `moved` than those last shown.
    pub fn pose(&mut self, session: &mut Session, points: &[f32], moved: &[u32]) {
        if moved.is_empty() {
            return;
        }
        let live = session.live.points.as_mut();
        let live = live.filter(|live| live.mesh == self.mesh && live.points.len() == points.len());
        if let Some(live) = live {
            let stamp = live.stamp + 1;
            live.points.copy_from_slice(points);
            live.touched.note(live.stamp, stamp, moved);
            live.stamp = stamp;
            self.posed = Some(stamp);
            return;
        }
        // The heat's stamp goes up with every undo shown: no two alike.
        self.posed = Some(self.stamp);
        session.live.points = Some(LivePoints {
            mesh: self.mesh,
            points: points.to_vec(),
            stamp: self.stamp,
            touched: Default::default(),
        });
    }

    /// Whether the skin is shown ahead of the stage.
    pub fn posed(&self) -> bool {
        self.posed.is_some()
    }

    /// What is shown ahead of the stage, in a word.
    pub fn ahead(&self) -> &'static str {
        match (self.foreseen.is_some(), self.posed()) {
            (false, false) => "no",
            (true, false) => "weights",
            (_, true) => "skin",
        }
    }

    /// Goes back to what the stage has, which is there now.
    fn see_the_stage(&mut self, ctx: &mut ToolContext<'_>) {
        self.stale |= self.foreseen.take().is_some();
        if self.posed.is_some() && !ctx.scene.compiling() {
            self.posed = None;
            super::sculpt::release(ctx.session, self.mesh);
        }
    }

    /// Colours the points of the joints whose light went on or off.
    fn relight(&mut self, ctx: &mut ToolContext<'_>) {
        let lit = self.lights();
        if lit.is_empty() != self.shone.is_empty() {
            // It went on or off everywhere.
            return self.colour(ctx);
        }
        self.relit = false;
        let shone = std::mem::replace(&mut self.shone, lit);
        let values = self.values();
        let count = values.iter().filter(|w| **w > 0.0).count();
        let other = |(joint, _): (u32, f32)| {
            let joint = joint as usize;
            shone.get(joint) != self.shone.get(joint)
        };
        let points: Vec<u32> = self.rows().map_or_else(Vec::new, |rows| {
            let all = 0..values.len() as u32;
            all.filter(|p| rows.of(*p).any(other)).collect()
        });
        self.count = count;
        self.touch_up(ctx, &points);
    }

    /// Colours the points a stroke changed.
    fn touch_up(&mut self, ctx: &mut ToolContext<'_>, points: &[u32]) {
        let hues = if self.view == View::All {
            self.hues()
        } else {
            Vec::new()
        };
        let lit = self.lights();
        let Some(heat) = ctx.session.heat.as_mut() else {
            return;
        };
        if points.is_empty() || heat.mesh != self.mesh {
            return;
        }
        let (values, rows) = (self.values(), self.rows());
        for point in points {
            let i = *point as usize;
            if let Some(rgb) = heat.colors.get_mut(i * 3..i * 3 + 3) {
                let new = Paint::colour_of(self.view, &lit, values, rows.as_ref(), &hues, i);
                rgb.copy_from_slice(&new);
            }
        }
        self.stamp += 1;
        heat.touched.note(heat.stamp, self.stamp, points);
        heat.stamp = self.stamp;
    }

    /// Begins a stroke at a pane position with a brush `size` pixels round.
    /// `brush` makes the engine's brush of the radius that is in the world.
    pub fn begin(
        &mut self,
        ctx: &mut ToolContext<'_>,
        at: Vec2,
        size: f32,
        press: (f32, f64),
        brush: impl FnOnce(f64) -> Brush,
    ) -> Result<Began> {
        self.drop_stroke(ctx);
        if !ctx.session.landing {
            self.keep_up(ctx)?;
        }
        if let Err(error) = self.pen.hand.now() {
            let (origin, direction) = ctx.view.ray(at);
            let met = ctx.scene.mesh_cast(origin, direction).map(|hit| hit.mesh);
            return Ok(if met == Some(self.mesh) {
                Began::failed(error)
            } else {
                Began::Missed
            });
        }
        self.settle(ctx);
        self.stale |= self.foreseen.take().is_some();
        let Some(hit) = self.pen.under(ctx, at) else {
            return Ok(Began::Missed);
        };
        // Those of several that are locked keep theirs.
        if self.locks() == self.names.len() {
            let said = match self.names.as_slice() {
                [name] => format!("{name} is locked: unlock it on the strip to paint it"),
                _ => "All of these are locked: unlock one to paint it".to_string(),
            };
            return Ok(Began::Refused(said));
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
        if let Err(error) = self.pen.begin(ctx, at, hit, &brush, false, press) {
            return Ok(Began::failed(error));
        }
        self.lay(ctx)?;
        Ok(Began::Yes)
    }

    /// Lays down what the stroke has gone over since it last did, in one
    /// call.
    fn lay(&mut self, ctx: &mut ToolContext<'_>) -> Result<()> {
        if !self.pen.stroking() {
            return Ok(());
        }
        let points = self.pen.hand.lay()?.map(|change| change.points.to_vec());
        if let Some(points) = points {
            self.touch_up(ctx, &points);
        }
        Ok(())
    }

    /// Ends the stroke and sends it to the stage as one step, named after
    /// what was done.
    pub fn end(&mut self, ctx: &mut ToolContext<'_>, did: &str) -> Result<Ended> {
        self.lay(ctx)?;
        if !self.pen.lift() {
            return Ok(Ended::None);
        }
        let (stroke, points) = {
            let (stroke, change) = self.pen.hand.end()?;
            (stroke, change.points.to_vec())
        };
        self.touch_up(ctx, &points);
        self.turns += 1;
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
            return Ok(Ended::Same);
        }
        let name = self.called();
        ctx.session.commit(
            Transaction {
                label: format!("{did} {name}"),
                commands: vec![Command::Sculpt(stroke.into())],
            },
            false,
        );
        Ok(Ended::Sent)
    }

    /// Drops the stroke: the weights and their colours go back to what it
    /// began on. Returns whether there was one.
    pub fn drop_stroke(&mut self, ctx: &mut ToolContext<'_>) -> bool {
        let points = self.pen.hand.cancel().map(|change| change.points.to_vec());
        if let Some(points) = points {
            self.touch_up(ctx, &points);
        }
        self.pen.lift()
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
        assert_eq!(all(&rows, &hues, 0, &[]), [0.25, 0.75, 0.0]);
        assert_eq!(all(&rows, &hues, 1, &[]), [0.0, 1.0, 0.0]);
        assert!(all(&rows, &hues, 1, &[true, false])[1] < 0.4);
        assert_eq!(off_one(&rows, 0), 0.0);
        assert_eq!(rows.of(7).count(), 0);
    }
}
