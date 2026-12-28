//! Points of the mesh taken in hand, for what acts on offsets to act on
//! those alone: clearing, scaling and pasting go by them, as in mix, and the
//! rest is of the whole shape.
//!
//! With Points on a touch on the skin takes what the brush reaches, one on
//! points that are taken lets go of them, and a drag begun off the skin is a
//! lasso round some: the gestures of Pick. What is taken is the session's
//! ([`Session::picked_points`]), so that points taken with the weights brush
//! are here too, and the strip says how many for as long as there are any.

use super::*;
use crate::mesh_marks::MeshMarks;
use ovrig_types::math::Vec3;

/// How far apart on screen the dots are at the least: more would only be
/// drawn over each other.
const APART: f32 = 6.0;
/// The most places looked at between two samples of a drag.
const LOOKS: usize = 24;

/// The points of a mesh in hand that are taken.
#[derive(Debug, Default)]
pub struct Points {
    /// A touch takes points, and does not draw.
    pub on: bool,
    /// Which, in order.
    pub taken: Arc<[u32]>,
    /// The same, one answer a point.
    mask: Vec<bool>,
    /// What there was before the drag under way.
    before: Option<Arc<[u32]>>,
    /// The drag under way lets go of what it passes over.
    drops: bool,
    /// Where that drag last was.
    last: Vec2,
    stamp: u64,
    /// Where they are, and which the meshes hide.
    marks: MeshMarks,
}

impl Points {
    /// "on 214 points", or nothing where the whole shape is meant.
    pub fn said(&self) -> String {
        match self.taken.len() {
            0 => String::new(),
            1 => " on 1 point".into(),
            n => format!(" on {n} points"),
        }
    }

    fn set(&mut self, taken: Vec<u32>) {
        self.mask.iter_mut().for_each(|at| *at = false);
        for point in &taken {
            let at = *point as usize;
            if at >= self.mask.len() {
                self.mask.resize(at + 1, false);
            }
            self.mask[at] = true;
        }
        self.taken = taken.into();
        self.stamp += 1;
    }

    /// Takes points, or lets go of them. Returns whether any changed.
    fn change(&mut self, points: &[u32], drops: bool) -> bool {
        let mut changed = false;
        for point in points {
            let at = *point as usize;
            if at >= self.mask.len() {
                self.mask.resize(at + 1, false);
            }
            changed |= std::mem::replace(&mut self.mask[at], !drops) == drops;
        }
        if changed {
            let taken = |(at, on): (usize, &bool)| on.then_some(at as u32);
            self.taken = self.mask.iter().enumerate().filter_map(taken).collect();
            self.stamp += 1;
        }
        changed
    }

    fn has(&self, point: u32) -> bool {
        self.mask.get(point as usize) == Some(&true)
    }
}

impl Studio {
    /// A touch on the skin takes points.
    pub(super) fn pointing(&self) -> bool {
        self.shape().is_some() && self.sculpt().is_some_and(|s| s.points.on)
    }

    /// How many points acts are for; none is the whole shape.
    pub(super) fn on_points(&self) -> String {
        self.sculpt().map_or(String::new(), |s| s.points.said())
    }

    /// Has a touch take points, or draw again. What is taken stays.
    pub(super) fn point(&mut self, ctx: &mut ToolContext<'_>, on: bool) -> Result<()> {
        if self.shape().is_none() {
            return Err(Error::new(Status::InvalidArgument, NO_SHAPE));
        }
        self.leave();
        self.drop_drag(ctx);
        if let Some(sculpt) = self.sculpt_mut() {
            sculpt.points.on = on;
        }
        Ok(())
    }

    /// Lets go of every point.
    pub(super) fn unpick(&mut self, ctx: &mut ToolContext<'_>) {
        self.drop_drag(ctx);
        if let Some(sculpt) = self.sculpt_mut() {
            sculpt.points.set(Vec::new());
        }
        self.tell_points(ctx);
    }

    /// Leaves what is taken where the other tools find it.
    fn tell_points(&mut self, ctx: &mut ToolContext<'_>) {
        if let Some(sculpt) = self.sculpt() {
            let taken = &sculpt.points.taken;
            ctx.session.picked_points = (!taken.is_empty()).then(|| (sculpt.mesh, taken.to_vec()));
        }
    }

    /// Has the points of the mesh in hand be those the session has.
    pub(super) fn same_points(&mut self, ctx: &ToolContext<'_>) {
        if self.shape().is_none() {
            // The mesh itself has no offsets for them to be of.
            if let Some(sculpt) = self.sculpt_mut() {
                sculpt.points = Points::default();
            }
            return;
        }
        let Some(sculpt) = self.sculpt_mut() else {
            return;
        };
        if sculpt.points.before.is_some() {
            // A drag has not said yet.
            return;
        }
        let picked = ctx.session.picked_points.as_ref();
        let theirs = picked.filter(|(mesh, _)| *mesh == sculpt.mesh);
        let theirs = theirs.map_or(&[][..], |(_, points)| points.as_slice());
        if *theirs != *sculpt.points.taken {
            sculpt.points.set(theirs.to_vec());
        }
    }

    /// The points under the brush at a pane position; none off the skin.
    fn brushed(&mut self, ctx: &mut ToolContext<'_>, at: Vec2) -> Option<(u32, Vec<u32>)> {
        let size = self.hold.size;
        let sculpt = self.sculpt_mut()?;
        if sculpt.ready() {
            sculpt.pen.hover(ctx, at);
            let nearest = sculpt.pen.over?.0.point;
            let mut points = sculpt.pen.reaches(ctx.view, size);
            if !points.contains(&nearest) {
                points.push(nearest);
            }
            return Some((nearest, points));
        }
        // The scene says so of a shape too little on to be sculpted.
        let mesh = sculpt.mesh;
        let (origin, direction) = ctx.view.ray(at);
        let hit = ctx.scene.mesh_cast(origin, direction);
        let hit = hit.filter(|hit| hit.mesh == mesh)?;
        let radius = f64::from(size) * ctx.view.units_per_pixel(hit.position);
        let reached = (ctx.scene).points_along(mesh, hit.face, hit.position, radius);
        let mut points: Vec<u32> = reached.points.into_iter().map(|(point, _)| point).collect();
        if !points.contains(&hit.point) {
            points.push(hit.point);
        }
        Some((hit.point, points))
    }

    fn brush_points(&mut self, ctx: &mut ToolContext<'_>, at: Vec2, begins: bool) -> bool {
        let Some((nearest, points)) = self.brushed(ctx, at) else {
            return false;
        };
        let opposite = self.hold.on(Slot::Opposite);
        if let Some(sculpt) = self.sculpt_mut() {
            if begins {
                sculpt.points.drops = opposite || sculpt.points.has(nearest);
            }
            let drops = sculpt.points.drops;
            sculpt.points.change(&points, drops);
        }
        true
    }

    /// A tap takes what the brush reaches, or lets go of it.
    pub(super) fn tap_points(&mut self, ctx: &mut ToolContext<'_>, at: Vec2) -> bool {
        self.leave();
        self.drop_drag(ctx);
        let there = self.brush_points(ctx, at, true);
        if there {
            self.pointer = Some(at);
            self.tell_points(ctx);
        }
        there
    }

    /// Begins a drag that takes points, on the skin or, as a lasso, off it.
    pub(super) fn begin_points(
        &mut self,
        ctx: &mut ToolContext<'_>,
        device: PointerDevice,
        at: Vec2,
    ) {
        self.leave();
        self.bead.stroke_began();
        self.notice.clear();
        self.pointer = Some(at);
        if let Some(sculpt) = self.sculpt_mut() {
            sculpt.points.before = Some(sculpt.points.taken.clone());
            sculpt.points.last = at;
        }
        if self.brush_points(ctx, at, true) {
            self.drag = Some(Drag::Pick(device));
        } else {
            self.drag = Some(Drag::Lasso(device));
            self.gather.lasso.begin(at);
        }
    }

    /// Takes what a drag passes over on its way to `at`.
    pub(super) fn carry_points(&mut self, ctx: &mut ToolContext<'_>, at: Vec2) {
        self.pointer = Some(at);
        if self.gather.lasso.drawing() {
            return self.gather.lasso.carry(at);
        }
        let every = (self.hold.size * 0.4).max(4.0);
        let Some(sculpt) = self.sculpt_mut() else {
            return;
        };
        let from = std::mem::replace(&mut sculpt.points.last, at);
        let looks = ((from.distance(at) / every).ceil() as usize).clamp(1, LOOKS);
        for n in 1..=looks {
            let t = n as f32 / looks as f32;
            let on = Vec2::new(from.x + (at.x - from.x) * t, from.y + (at.y - from.y) * t);
            self.brush_points(ctx, on, false);
        }
    }

    /// Ends that drag: a lasso takes the points in it that are seen.
    pub(super) fn end_points(&mut self, ctx: &mut ToolContext<'_>, at: Vec2) {
        if let Some(sculpt) = self.sculpt_mut() {
            sculpt.points.before = None;
        }
        if !self.gather.lasso.drawing() {
            return self.tell_points(ctx);
        }
        let Some(outline) = self.gather.lasso.end(at) else {
            return;
        };
        let Some(sculpt) = self.sculpt_mut() else {
            return;
        };
        sculpt.points.marks.refresh(ctx, sculpt.mesh);
        let found = lasso::taken(ctx, &outline, &sculpt.points.marks.points, false);
        if found.is_empty() {
            return self.notice.say("No point was inside that", false);
        }
        let found: Vec<u32> = found.into_iter().map(|point| point as u32).collect();
        let drops = self.hold.on(Slot::Opposite);
        if let Some(sculpt) = self.sculpt_mut() {
            sculpt.points.change(&found, drops);
        }
        self.tell_points(ctx);
    }

    /// Takes back the drag under way.
    pub(super) fn drop_points(&mut self) {
        if let Some(sculpt) = self.sculpt_mut() {
            if let Some(before) = sculpt.points.before.take() {
                sculpt.points.set(before.to_vec());
            }
        }
    }

    /// The points taken, as dots on the skin, where it does not hide them.
    /// A stroke goes on without them.
    pub(super) fn draw_points(
        &mut self,
        ctx: &mut ToolContext<'_>,
        list: &mut ovrig_types::draw::DrawList,
    ) {
        let Some(Work::Sculpt(sculpt)) = &mut self.work else {
            return;
        };
        if sculpt.points.taken.is_empty() || sculpt.pen.stroking() {
            return;
        }
        let points = &mut sculpt.points;
        let hint = !points.on;
        points.marks.refresh(ctx, sculpt.mesh);
        let all = &points.marks.points;
        let place = |point: &u32| all.get(*point as usize).copied();
        let places: Vec<Vec3> = points.taken.iter().filter_map(place).collect();
        let hidden = points.marks.hidden(ctx, points.stamp, &places);
        let pane = ctx.view.rect;
        let across = (pane.width() / APART).ceil() as usize + 1;
        let down = (pane.height() / APART).ceil() as usize + 1;
        let mut there = vec![false; across * down];
        for (n, place) in places.iter().enumerate() {
            if hidden.get(n) == Some(&true) {
                continue;
            }
            let at = ctx.view.project(*place).filter(|at| pane.contains(*at));
            let Some(at) = at else { continue };
            let x = ((at.x - pane.min.x) / APART) as usize;
            let y = ((at.y - pane.min.y) / APART) as usize;
            if !std::mem::replace(&mut there[y * across + x], true) {
                look::draw_point(list, at, hint);
            }
        }
    }
}
