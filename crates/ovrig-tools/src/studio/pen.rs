//! The pen on a mesh in hand: where its brush meets the surface, and the
//! way a stroke has gone over it.

use crate::mesh_in_hand::{sample, MeshInHand};
use crate::ToolContext;
use ovrig_types::math::{self, Vec3};
use ovrig_types::{Brush, BrushDistance, BrushSample, Result, SculptHit, Vec2};
use ovrig_viewport::ViewState;

/// How far a pen goes, in pixels, before it has moved.
const MOVED: f32 = 3.0;

/// A stroke under way.
#[derive(Clone, Copy, Debug)]
struct Stroke {
    from: Vec2,
    last: Vec2,
    radius: f64,
    /// Where a brush that pulls took hold.
    hold: Option<SculptHit>,
    moved: bool,
}

/// The mesh in hand and the pen on it.
#[derive(Debug, Default)]
pub struct Pen {
    /// The mesh.
    pub hand: MeshInHand,
    /// Where the brush meets it, and its smoothed normal.
    pub over: Option<(SculptHit, Vec3)>,
    stroke: Option<Stroke>,
}

impl Pen {
    /// Whether a stroke is under way.
    pub fn stroking(&self) -> bool {
        self.stroke.is_some()
    }

    /// Where the stroke under way is.
    pub fn stroke_at(&self) -> Option<Vec2> {
        self.stroke.map(|stroke| stroke.last)
    }

    /// Where the stroke under way took hold, of a brush that pulls.
    pub fn pulled_from(&self) -> Option<Vec2> {
        let stroke = self.stroke?;
        stroke.hold.map(|_| stroke.from)
    }

    /// Whether the stroke under way has gone anywhere.
    pub fn moved(&self) -> bool {
        self.stroke.is_some_and(|stroke| stroke.moved)
    }

    /// The points a brush `size` pixels round has under it where it last met
    /// the mesh.
    pub fn reaches(&mut self, view: &ViewState, size: f32) -> Vec<u32> {
        let Some((hit, _)) = self.over else {
            return Vec::new();
        };
        let radius = f64::from(size) * view.units_per_pixel(hit.position);
        let Some(sculpt) = self.hand.ready() else {
            return Vec::new();
        };
        let along = BrushDistance::Surface;
        let there = sculpt.reach(hit.position, hit.face, radius, along);
        there.points.into_iter().map(|(point, _)| point).collect()
    }

    /// What of the mesh is under a pane position, asking nothing of a scene
    /// that is away.
    pub fn under(&self, ctx: &mut ToolContext<'_>, at: Vec2) -> Option<SculptHit> {
        self.hand.under(ctx, at)
    }

    /// Where the brush meets the mesh under a pane position, for the ring.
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

    /// Begins a stroke at a pane position, where the brush met the mesh. One
    /// that `pulls` carries what is there with the pen; any other goes over
    /// the surface.
    pub fn begin(
        &mut self,
        ctx: &mut ToolContext<'_>,
        at: Vec2,
        hit: SculptHit,
        brush: &Brush,
        pulls: bool,
        (press, time): (f32, f64),
    ) -> Result<()> {
        self.hand.begin(brush)?;
        self.stroke = Some(Stroke {
            from: at,
            last: at,
            radius: f64::from(brush.radius),
            hold: pulls.then_some(hit),
            moved: false,
        });
        self.hand.put(sample(ctx.view, &hit, press, time));
        self.rest_on(Some(hit));
        Ok(())
    }

    /// Carries the stroke to a pane position. Over the surface it follows it
    /// on the way, so that a fast hand leaves no gaps.
    pub fn carry(&mut self, ctx: &mut ToolContext<'_>, to: Vec2, press: f32, time: f64) {
        let Some(stroke) = &mut self.stroke else {
            return;
        };
        let last = std::mem::replace(&mut stroke.last, to);
        stroke.moved |= to.distance(stroke.from) > MOVED;
        let Stroke {
            from, radius, hold, ..
        } = *stroke;
        if let Some(hold) = hold {
            // In the plane that faces the camera where it took hold.
            let per = ctx.view.units_per_pixel(hold.position);
            let camera = &ctx.view.camera.world_from_camera;
            let across = math::scaled(math::axis(camera, 0), f64::from(to.x - from.x) * per);
            let rise = math::scaled(math::axis(camera, 1), f64::from(from.y - to.y) * per);
            let hit = SculptHit {
                position: math::add(hold.position, math::add(across, rise)),
                ..hold
            };
            self.hand.put(BrushSample {
                normal: [0.0; 3],
                ..sample(ctx.view, &hit, press, time)
            });
            self.rest_on(Some(hit));
            return;
        }
        let pixels = self.over.map_or(16.0, |(hit, _)| {
            (radius / ctx.view.units_per_pixel(hit.position).max(1e-9)) as f32
        });
        let steps = ((to.distance(last) / (pixels * 0.5).max(2.0)).ceil() as usize).clamp(1, 4);
        for step in 1..=steps {
            let t = step as f32 / steps as f32;
            let at = Vec2::new(last.x + (to.x - last.x) * t, last.y + (to.y - last.y) * t);
            if let Some(hit) = self.hand.under(ctx, at) {
                self.hand.put(sample(ctx.view, &hit, press, time));
                self.rest_on(Some(hit));
            }
        }
    }

    /// The pen is up, or its stroke is dropped. Returns whether there was
    /// one.
    pub fn lift(&mut self) -> bool {
        self.stroke.take().is_some()
    }
}
