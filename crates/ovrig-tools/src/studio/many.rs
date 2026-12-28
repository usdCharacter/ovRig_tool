//! Several joints or shapes in hand, and how a hand gathers them.
//!
//! With Pick on, the first touch chooses and each after it adds or takes
//! off, for as long as Pick stays on. A drag over the skin takes everything
//! it passes over, and one begun off it is a lasso round the joints' dots.
//! The last one taken leads: the strip names it first, and its pose is the
//! one a scrubber goes to.

use super::*;
use crate::lasso;

/// How far apart a drag looks for joints it passes over, in points, and how
/// many places between two samples at most.
const EVERY: f32 = 9.0;
const LOOKS: usize = 24;

/// What becomes of what is in hand.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Take {
    /// These alone.
    Only,
    /// These too.
    Add,
    /// Not these.
    Drop,
    /// Each the other way.
    Toggle,
}

/// `hand` with `these` taken so. What was taken last leads.
pub(super) fn taken<T: Copy + PartialEq>(hand: &[T], these: &[T], take: Take) -> Vec<T> {
    let mut now: Vec<T> = match take {
        Take::Only => Vec::new(),
        _ => hand.to_vec(),
    };
    if take == Take::Only {
        // The first of several that are named leads.
        for it in these {
            if !now.contains(it) {
                now.push(*it);
            }
        }
        return now;
    }
    for it in these {
        let had = now.iter().position(|h| h == it);
        match (had, take) {
            (Some(at), Take::Drop | Take::Toggle) => {
                now.remove(at);
            }
            (None, Take::Add | Take::Toggle) => now.insert(0, *it),
            _ => {}
        }
    }
    now
}

/// Joints being gathered with Pick.
#[derive(Debug, Default)]
pub(super) struct Gather {
    /// One has been chosen since Pick came on: more are added to it.
    pub(super) under_way: bool,
    /// What was in hand before the drag under way, for one that is taken
    /// back.
    before: Option<(Vec<usize>, bool)>,
    /// Where that drag last was.
    last: Vec2,
    /// The outline of one begun off the skin.
    pub(super) lasso: lasso::Lasso,
}

impl Studio {
    /// Paints these joints together, the first leading.
    pub(super) fn hold_joints(&mut self, ctx: &mut ToolContext<'_>, joints: &[usize]) {
        let stage = self.stage(ctx.view.rect);
        let leads = joints.first().copied();
        if let Some(work) = &mut self.work {
            if !matches!(work, Work::Weights(paint) if Some(paint.joint) == leads) {
                self.wiggle.drop();
                let state = work.strip((false, false), self.mirror, self.view, &self.road);
                self.strip.drop_all(&stage, &state);
            }
        }
        if let Some(paint) = self.paint_mut() {
            paint.gather(joints);
        }
        self.notice.clear();
        self.refused = false;
    }

    /// Takes joints, adds them or takes them off. The last one stays.
    pub(super) fn take_joints(&mut self, ctx: &mut ToolContext<'_>, these: &[usize], take: Take) {
        let Some(paint) = self.paint() else { return };
        let hand: Vec<usize> = paint.hand().collect();
        let now = taken(&hand, these, take);
        if !now.is_empty() && now != hand {
            self.hold_joints(ctx, &now);
        }
    }

    /// Takes shapes of the mesh in hand, adds them or takes them off. The
    /// last one stays.
    pub(super) fn take_shapes(&mut self, ctx: &mut ToolContext<'_>, these: &[PathId], take: Take) {
        let Some(sculpt) = self.sculpt() else { return };
        let (mesh, hand) = (sculpt.mesh, sculpt.prims());
        let now = taken(&hand, these, take);
        if !now.is_empty() && now != hand {
            self.hold_shapes(ctx, mesh, &now);
        }
    }

    /// Chooses the joint under a hand that lets go here, or, once one is
    /// chosen, adds it or takes it off.
    pub(super) fn pick(&mut self, ctx: &mut ToolContext<'_>, at: Vec2) -> bool {
        let Some(joint) = self.joint_under(ctx, at) else {
            return false;
        };
        self.leave();
        self.drop_drag(ctx);
        let take = if self.gather.under_way {
            Take::Toggle
        } else {
            Take::Only
        };
        self.take_joints(ctx, &[joint], take);
        self.gather.under_way = true;
        self.stand_at(ctx, at);
        self.light(ctx, at);
        true
    }

    /// What is under a hand is what the list has as here.
    fn stand_at(&mut self, ctx: &mut ToolContext<'_>, at: Vec2) {
        if let Some(work) = &mut self.work {
            if work.pen_mut().hover(ctx, at) {
                self.been(ctx.view);
            }
        }
    }

    /// Begins a drag that gathers, on the skin or, as a lasso, off it.
    pub(super) fn begin_gather(
        &mut self,
        ctx: &mut ToolContext<'_>,
        device: PointerDevice,
        at: Vec2,
    ) {
        let joint = self.joint_under(ctx, at);
        self.leave();
        let hand = self.paint().map(|p| p.hand().collect()).unwrap_or_default();
        self.gather.before = Some((hand, self.gather.under_way));
        self.gather.last = at;
        // A button held through this was held.
        self.bead.stroke_began();
        self.pointer = Some(at);
        match joint {
            Some(joint) => {
                self.drag = Some(Drag::Pick(device));
                self.pass(ctx, joint);
            }
            None => {
                self.drag = Some(Drag::Lasso(device));
                self.gather.lasso.begin(at);
            }
        }
    }

    /// A drag went over a joint: it is taken too.
    fn pass(&mut self, ctx: &mut ToolContext<'_>, joint: usize) {
        let first = !std::mem::replace(&mut self.gather.under_way, true);
        let take = if first { Take::Only } else { Take::Add };
        self.take_joints(ctx, &[joint], take);
        let Some(paint) = self.paint_mut() else {
            return;
        };
        if paint.lit != Some(joint) {
            paint.light(Some(joint));
            self.swell = 1.0;
        }
    }

    /// Takes what a drag passes over on its way to `at`, or draws the
    /// lasso on to there.
    pub(super) fn carry_gather(&mut self, ctx: &mut ToolContext<'_>, at: Vec2) {
        self.pointer = Some(at);
        if self.gather.lasso.drawing() {
            self.gather.lasso.carry(at);
            return;
        }
        let from = std::mem::replace(&mut self.gather.last, at);
        let looks = ((from.distance(at) / EVERY).ceil() as usize).clamp(1, LOOKS);
        for n in 1..=looks {
            let t = n as f32 / looks as f32;
            let way = at - from;
            let on = Vec2::new(from.x + way.x * t, from.y + way.y * t);
            match self.joint_under(ctx, on) {
                Some(joint) => self.pass(ctx, joint),
                None if n == looks => {
                    if let Some(paint) = self.paint_mut() {
                        paint.light(None);
                    }
                }
                None => {}
            }
        }
    }

    /// Ends the drag that gathers: the lasso takes the joints whose dots
    /// are in it.
    pub(super) fn end_gather(&mut self, ctx: &mut ToolContext<'_>, at: Vec2) {
        self.gather.before = None;
        if !self.gather.lasso.drawing() {
            self.stand_at(ctx, at);
            return;
        }
        let Some(outline) = self.gather.lasso.end(at) else {
            return;
        };
        let inside = |dot: &&Dot| lasso::inside(&outline, dot.at);
        let round: Vec<usize> = self
            .dots
            .iter()
            .filter(inside)
            .map(|dot| dot.joint)
            .collect();
        if round.is_empty() {
            return self.notice.say("No joint was inside that", false);
        }
        let first = !std::mem::replace(&mut self.gather.under_way, true);
        let take = if first { Take::Only } else { Take::Add };
        self.take_joints(ctx, &round, take);
    }

    /// Takes back the drag that gathers: what was in hand before it is.
    pub(super) fn drop_gather(&mut self) {
        self.gather.lasso.cancel();
        if let Some((hand, under_way)) = self.gather.before.take() {
            self.gather.under_way = under_way;
            if let Some(paint) = self.paint_mut() {
                paint.gather(&hand);
            }
        }
    }

    /// The names of what is in hand, the leading one's first.
    pub(super) fn names(&self) -> &[String] {
        match &self.work {
            Some(Work::Weights(paint)) => &paint.names,
            Some(Work::Sculpt(sculpt)) => &sculpt.names,
            None => &[],
        }
    }

    /// Runs `gather` and its kin: words after `studio.gather`. Returns
    /// whether it is one.
    pub(super) fn gathers(
        &mut self,
        ctx: &mut ToolContext<'_>,
        how: &str,
        words: &str,
    ) -> Result<bool> {
        let take = match how {
            "" => Take::Only,
            "_add" => Take::Add,
            "_drop" => Take::Drop,
            "_all" | "_none" | "_invert" => return self.gather_whole(ctx, how),
            _ => return Ok(false),
        };
        let none = |name: &str| Error::new(Status::NotFound, format!("there is no {name} here"));
        self.leave();
        self.drop_drag(ctx);
        if self.paint().is_some() {
            let joints: Result<Vec<usize>> = words
                .split_whitespace()
                .map(|name| self.joint_named(name))
                .collect();
            self.take_joints(ctx, &joints?, take);
            return Ok(true);
        }
        let Some(mesh) = self.sculpt().map(|s| s.mesh) else {
            return Ok(false);
        };
        let shapes = shapes_of(ctx, mesh);
        let mut these = Vec::new();
        for name in words.split_whitespace() {
            let path = ctx.scene.path_id(name).ok();
            let named = |s: &&Shape| Some(s.prim) == path || s.name == name;
            these.push(shapes.iter().find(named).ok_or_else(|| none(name))?.prim);
        }
        self.take_shapes(ctx, &these, take);
        Ok(true)
    }

    /// Takes all there are, only the one that leads, or those that are not
    /// in hand.
    fn gather_whole(&mut self, ctx: &mut ToolContext<'_>, how: &str) -> Result<bool> {
        self.leave();
        self.drop_drag(ctx);
        fn whole<T: Copy + PartialEq>(hand: &[T], all: Vec<T>, how: &str) -> Vec<T> {
            match how {
                "_all" => taken(&hand[..1.min(hand.len())], &all, Take::Only)
                    .into_iter()
                    .collect(),
                "_none" => hand.iter().take(1).copied().collect(),
                _ => all.into_iter().filter(|it| !hand.contains(it)).collect(),
            }
        }
        if let Some(paint) = self.paint() {
            let hand: Vec<usize> = paint.hand().collect();
            let now = whole(&hand, (0..paint.joints.len()).collect(), how);
            self.take_joints(ctx, &now, Take::Only);
        } else if let Some(sculpt) = self.sculpt() {
            let (mesh, hand) = (sculpt.mesh, sculpt.prims());
            let all = shapes_of(ctx, mesh).iter().map(|s| s.prim).collect();
            let now = whole(&hand, all, how);
            self.take_shapes(ctx, &now, Take::Only);
        }
        Ok(true)
    }

    /// Locks every joint in hand, or unlocks them all.
    pub(super) fn lock_hand(&mut self, on: bool) {
        let hand: Vec<usize> = self.paint().map(|p| p.hand().collect()).unwrap_or_default();
        for joint in hand {
            self.lock(joint, on);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_last_one_taken_leads_and_one_that_is_in_comes_off() {
        assert_eq!(taken(&[1], &[2, 3], Take::Add), [3, 2, 1]);
        assert_eq!(taken(&[3, 2, 1], &[2], Take::Toggle), [3, 1]);
        assert_eq!(taken(&[3, 1], &[1], Take::Add), [3, 1], "no change");
        assert_eq!(taken(&[3, 1], &[3], Take::Drop), [1]);
        assert_eq!(taken(&[3, 1], &[5, 4, 5], Take::Only), [5, 4]);
    }
}
