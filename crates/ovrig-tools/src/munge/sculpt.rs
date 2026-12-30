//! A mesh's points edited where they are.
//!
//! The mesh is in hand ([`MeshInHand`]) for as long as its points are open,
//! and the brushes that move them are usdRig's. A stroke's points are kept
//! in one buffer of floats in the session, of which the viewport sends on
//! the ones that moved, and when the hand lifts they go to the stage as one
//! [`Command::Sculpt`](ovrig_core::Command). What a sample of the pen costs
//! is what it reaches, whatever the size of the mesh; the stage is not
//! read, written or evaluated until the stroke is over, and a stroke begins
//! and goes on while the one before it is being written. Smooth, Puff and
//! Dent go on under a pen held still.
//!
//! A mesh a rig deforms is pulled where it is seen and written where it is
//! authored.

use super::wave::falloff;
use crate::mesh_in_hand::{sample, MeshInHand};
use crate::ToolContext;
use ovrig_core::{LivePoints, Session};
use ovrig_scene::Scene;
use ovrig_types::math;
use ovrig_types::{
    BrushDistance, BrushKind, BrushSample, Matrix4, PathId, Rect, Result, SculptChange, SculptHit,
    SculptStroke, SculptTarget, Vec2, IDENTITY,
};
use ovrig_viewport::ViewState;

/// What a stroke does.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Brush {
    /// Carries the surface with the hand.
    #[default]
    Pull,
    /// Evens it out; what the eraser end does whichever brush is chosen.
    Smooth,
    /// Raises it along its normals.
    Puff,
    /// Sinks it.
    Dent,
}

impl Brush {
    /// Every brush.
    pub const ALL: [Brush; 4] = [Brush::Pull, Brush::Smooth, Brush::Puff, Brush::Dent];

    /// Its name.
    pub fn label(self) -> &'static str {
        match self {
            Brush::Pull => "Pull",
            Brush::Smooth => "Smooth",
            Brush::Puff => "Puff",
            Brush::Dent => "Dent",
        }
    }
}

/// The dabs a second under a pen held still: the brushes that go over the
/// surface build up there.
const HELD: f64 = 60.0;
/// The most a stroke makes up for of the time since it was last heard of, so
/// that a slow frame is not followed by a slower one.
const CATCH_UP: f64 = 0.05;
/// How many dabs a second of the brush's own clock is. A dab is then a quarter
/// of a pass, as one a quarter of the reach on is.
const DABS: f64 = 16.0;

/// A stroke under way.
#[derive(Debug)]
struct Stroke {
    brush: Brush,
    /// How hard the pen pressed at the last sample, and when that was.
    press: f32,
    heard: f64,
    /// The pen has been heard of since the last frame.
    fresh: bool,
    /// The brush's clock, in dabs: it runs by the way the pen has gone or by
    /// the time, whichever asks for more.
    dabs: f64,
    /// Where the pointer was at the last sample.
    last: Vec2,
    /// Pull: the points in hand and how much of the hand each feels.
    held: Vec<(u32, f32)>,
    /// Where the surface was taken hold of.
    anchor: SculptHit,
    /// Where the pointer took hold.
    start: Vec2,
}

/// What a finished stroke leaves for the stage.
#[derive(Clone, Debug, PartialEq)]
pub struct Moved {
    /// The points and where each was and is.
    pub stroke: SculptStroke,
    /// What did it.
    pub brush: Brush,
}

/// A mesh in hand.
#[derive(Debug)]
pub struct Sculpt {
    /// The mesh.
    pub mesh: PathId,
    /// Its points attribute.
    pub attribute: PathId,
    /// The chosen brush.
    pub brush: Brush,
    /// The brush's reach in screen pixels.
    pub reach: f32,
    /// 0 to 1: how much of the brush is at full strength.
    pub firmness: f32,
    hand: MeshInHand,
    /// The points as authored.
    rest: Vec<f32>,
    world: Matrix4,
    stroke: Option<Stroke>,
    /// What the pointer is over, for the ring.
    pub over: Option<SculptHit>,
    stamp: u64,
    /// The scene's count of writes the points were read at, and the time.
    read: Option<(u64, u64)>,
    /// The points the last stroke moved, for the canvas to read again.
    pub touched: Vec<u32>,
    /// Points are held ahead of the stage by a pull on the wave or an
    /// element's own pad.
    laid: bool,
}

/// Puts the points a call moved in the buffer the viewport draws, and says
/// which they are.
fn show_change(session: &mut Session, stamp: &mut u64, change: SculptChange<'_>) {
    let Some(live) = session.live.points.as_mut() else {
        return;
    };
    if change.points.is_empty() {
        return;
    }
    for (i, to) in change.points.iter().zip(change.values.as_chunks::<3>().0) {
        put(&mut live.points, *i, *to);
    }
    *stamp += 1;
    live.touched.note(live.stamp, *stamp, change.points);
    live.stamp = *stamp;
}

fn put(points: &mut [f32], i: u32, to: [f32; 3]) {
    let at = i as usize * 3;
    if let Some(p) = points.get_mut(at..at + 3) {
        p.copy_from_slice(&to);
    }
}

fn point(points: &[f32], i: u32) -> math::Vec3 {
    let at = i as usize * 3;
    [points[at], points[at + 1], points[at + 2]].map(f64::from)
}

impl Sculpt {
    /// Takes a mesh in hand. `None` for a prim whose points are no mesh's.
    /// What grows with the mesh is worked out away from the caller, so a
    /// mesh of a million points opens at once and takes a stroke a moment
    /// later.
    pub fn new(scene: &mut dyn Scene, mesh: PathId, attribute: PathId) -> Option<Sculpt> {
        let topology = scene.mesh_topology(mesh)?;
        let rest = scene.value_triples(attribute)?;
        if topology.counts.is_empty() || rest.is_empty() {
            return None;
        }
        Some(Sculpt {
            mesh,
            attribute,
            brush: Brush::Pull,
            reach: 90.0,
            firmness: 0.15,
            hand: MeshInHand::default(),
            rest,
            world: scene.prim_world(mesh, &[]).unwrap_or(IDENTITY),
            stroke: None,
            over: None,
            stamp: 0,
            read: None,
            touched: Vec::new(),
            laid: false,
        })
    }

    /// Has the mesh in hand as the stage has it, at `time` or by its
    /// default, and lets go of what was shown ahead of the stage once it is
    /// there.
    pub fn take_in_hand(&mut self, scene: &mut dyn Scene, session: &mut Session, time: f64) {
        let target = SculptTarget::Points {
            mesh: self.mesh,
            time,
        };
        if !session.playing {
            self.hand.aim(scene, session, Some(target));
        }
        self.hand.sync(scene, session);
        if self.stroke.is_none() && !self.laid && !session.unsettled() {
            self.release(session);
        }
    }

    /// Whether the mesh is ready for a stroke.
    pub fn ready(&mut self) -> bool {
        self.hand.ready().is_some()
    }

    /// Whether what a hand begins at a pixel is to be held: it is on the
    /// mesh, which is still being made ready.
    pub fn not_yet(&mut self, ctx: &mut ToolContext<'_>, at: Vec2) -> bool {
        self.hand.not_yet(ctx, self.mesh, at)
    }

    /// Whether the mesh is open for strokes.
    pub fn in_hand(&self) -> bool {
        self.hand.get().is_some()
    }

    /// Whether a stroke is under way.
    pub fn stroking(&self) -> bool {
        self.stroke.is_some()
    }

    /// How many points the mesh has.
    pub fn len(&self) -> usize {
        self.rest.len() / 3
    }

    /// Whether a rig moves the mesh.
    pub fn deformed(&self) -> bool {
        self.hand.get().is_some_and(|mesh| mesh.info().deformed)
    }

    /// The points as shown, in the mesh's own space.
    fn shown(&self) -> &[f32] {
        self.hand.get().map_or(&self.rest, |mesh| mesh.values())
    }

    /// The points as authored, every stroke so far taken in.
    pub fn authored(&self) -> &[f32] {
        &self.rest
    }

    /// Reads the points again when something else wrote to the stage: an
    /// undo, another tool. Returns whether they are others.
    pub fn sync(&mut self, scene: &mut dyn Scene, session: &Session) -> bool {
        if self.stroke.is_some() || session.unsettled() {
            return false;
        }
        let now = Some((scene.authored(), session.time().to_bits()));
        if now == self.read {
            return false;
        }
        self.read = now;
        self.hand.stage_moved();
        self.world = scene.prim_world(self.mesh, &[]).unwrap_or(IDENTITY);
        let Some(rest) = scene.value_triples(self.attribute) else {
            return false;
        };
        let others = rest != self.rest;
        self.rest = rest;
        others
    }

    /// What of the mesh is under a pixel.
    fn cast(&self, view: &ViewState, at: Vec2) -> Option<SculptHit> {
        self.hand.cast(view, at)
    }

    /// Whether a stroke begun at a pixel would be on the mesh, which is
    /// ready for one.
    pub fn under(&self, view: &ViewState, at: Vec2) -> bool {
        self.cast(view, at).is_some()
    }

    /// Follows a hovering pen or mouse with the ring.
    pub fn hover(&mut self, view: &ViewState, at: Vec2) {
        if self.stroke.is_none() {
            self.over = self.cast(view, at);
        }
    }

    /// How much of the brush a point `far` of the way out feels, for its
    /// dot: all of it inside the firm part.
    fn weight(&self, far: f32) -> f32 {
        let firm = self.firmness.clamp(0.0, 0.95);
        falloff(f64::from(((far - firm) / (1.0 - firm)).max(0.0))) as f32
    }

    /// The brush's reach in the world, at a place on the mesh.
    fn radius(&self, view: &ViewState, at: math::Vec3) -> f64 {
        f64::from(self.reach) * view.units_per_pixel(at)
    }

    /// Each point the brush reaches from a place on the mesh, and what it
    /// feels.
    fn reached(&mut self, view: &ViewState, at: &SculptHit) -> Vec<(u32, f32)> {
        let radius = self.radius(view, at.position);
        let near = self
            .hand
            .ready()
            .map(|mesh| mesh.reach(at.position, at.face, radius, BrushDistance::Volume))
            .unwrap_or_default();
        near.points
            .into_iter()
            .map(|(i, far)| (i, self.weight(far / radius as f32)))
            .collect()
    }

    /// The kernels' brush for one of these, on the side of the surface the
    /// eye sees: that is the outside.
    fn brush_of(&self, brush: Brush, view: &ViewState, at: &SculptHit) -> ovrig_types::Brush {
        let away = math::dot(at.normal, math::sub(at.position, view.eye())) > 0.0;
        let (kind, strength, pressure) = match brush {
            Brush::Pull => (BrushKind::Grab, 1.0, 0.0),
            Brush::Smooth => (BrushKind::SmoothPoints, 0.7, 0.75),
            Brush::Puff | Brush::Dent => (BrushKind::Inflate, 0.8, 0.75),
        };
        ovrig_types::Brush {
            strength,
            hardness: self.firmness.clamp(0.0, 0.95),
            pressure_to_strength: pressure,
            dabs_per_second: if brush == Brush::Pull {
                0.0
            } else {
                DABS as f32
            },
            invert: kind == BrushKind::Inflate && (brush == Brush::Dent) != away,
            ..ovrig_types::Brush::new(kind, self.radius(view, at.position) as f32)
        }
    }

    /// Begins a stroke where a pen came down. False off the mesh.
    pub fn begin(
        &mut self,
        session: &mut Session,
        view: &ViewState,
        at: Vec2,
        press: f32,
        time: f64,
        eraser: bool,
    ) -> Result<bool> {
        let Some(met) = self.cast(view, at) else {
            return Ok(false);
        };
        let brush = if eraser { Brush::Smooth } else { self.brush };
        let held = if brush == Brush::Pull {
            self.reached(view, &met)
        } else {
            Vec::new()
        };
        self.show(session);
        self.hand.begin(&self.brush_of(brush, view, &met))?;
        self.over = Some(met);
        self.stroke = Some(Stroke {
            brush,
            press,
            heard: time,
            fresh: true,
            dabs: 0.0,
            last: at,
            held,
            anchor: met,
            start: at,
        });
        self.hand.put(sample(view, &met, press, 0.0));
        self.lay_down(session)?;
        Ok(true)
    }

    /// Carries the stroke to where the pen is now. `press` is how hard it
    /// is pressed: what a smoothing or a puffing one does goes by it. The
    /// points move with [`Sculpt::lay_down`].
    pub fn drag(&mut self, view: &ViewState, at: Vec2, press: f32, time: f64) {
        let Some(stroke) = &mut self.stroke else {
            return;
        };
        let last = std::mem::replace(&mut stroke.last, at);
        let since = (time - stroke.heard).clamp(0.0, CATCH_UP);
        stroke.heard = stroke.heard.max(time);
        stroke.press = press;
        stroke.fresh = true;
        if stroke.brush == Brush::Pull {
            // In the plane that faces the camera where the surface was
            // taken hold of.
            let per = view.units_per_pixel(stroke.anchor.position);
            let camera = &view.camera.world_from_camera;
            let across = f64::from(at.x - stroke.start.x) * per;
            let rise = -f64::from(at.y - stroke.start.y) * per;
            let by = math::add(
                math::scaled(math::axis(camera, 0), across),
                math::scaled(math::axis(camera, 1), rise),
            );
            let met = SculptHit {
                position: math::add(stroke.anchor.position, by),
                ..stroke.anchor
            };
            self.over = Some(met);
            self.hand.put(BrushSample {
                normal: [0.0; 3],
                ..sample(view, &met, press, time)
            });
            return;
        }
        // The surface is followed every quarter of the reach, however fast
        // the pen went.
        let way = f64::from(at.distance(last) / (self.reach * 0.25));
        let steps = way.ceil().clamp(1.0, 24.0) as u32;
        let due = way.max(since * HELD) / f64::from(steps);
        for n in 1..=steps {
            let t = n as f32 / steps as f32;
            let to = Vec2::new(last.x + (at.x - last.x) * t, last.y + (at.y - last.y) * t);
            if let Some(met) = self.cast(view, to) {
                self.over = Some(met);
                if let Some(stroke) = &mut self.stroke {
                    stroke.dabs += due;
                    self.hand.put(sample(view, &met, press, stroke.dabs / DABS));
                }
            }
        }
    }

    /// Goes on with the stroke under a pen that has not been heard of since
    /// the last frame.
    pub fn hold(&mut self, view: &ViewState, time: f64) {
        let Some(stroke) = &mut self.stroke else {
            return;
        };
        if std::mem::take(&mut stroke.fresh) || stroke.brush == Brush::Pull {
            return;
        }
        let (at, press) = (stroke.last, stroke.press);
        self.drag(view, at, press, time);
        if let Some(stroke) = &mut self.stroke {
            stroke.fresh = false;
        }
    }

    /// Moves the points by all the stroke has gone over since the last
    /// frame, at once.
    pub fn lay_down(&mut self, session: &mut Session) -> Result<()> {
        if self.stroke.is_none() {
            return Ok(());
        }
        if let Some(change) = self.hand.lay()? {
            show_change(session, &mut self.stamp, change);
        }
        Ok(())
    }

    /// Ends the stroke. What it moved is the caller's to author; the
    /// session keeps showing it until the stage does.
    pub fn end(&mut self, session: &mut Session) -> Result<Option<Moved>> {
        let Some(ended) = self.stroke.take() else {
            return Ok(None);
        };
        let (stroke, change) = match self.hand.end() {
            Ok(ended) => ended,
            Err(error) => {
                self.let_go(session);
                return Err(error);
            }
        };
        show_change(session, &mut self.stamp, change);
        if stroke.points.is_empty() {
            self.let_go(session);
            return Ok(None);
        }
        for (i, to) in stroke.points.iter().zip(stroke.after.as_chunks::<3>().0) {
            put(&mut self.rest, *i, *to);
        }
        self.touched.clone_from(&stroke.points);
        Ok(Some(Moved {
            stroke,
            brush: ended.brush,
        }))
    }

    /// Has a buffer of the mesh as it is in the session, where the viewport
    /// sees it.
    fn show(&mut self, session: &mut Session) {
        let live = session.live.points.as_ref();
        if live.is_some_and(|live| live.mesh == self.mesh) {
            return;
        }
        self.stamp += 1;
        session.live.points = Some(LivePoints {
            mesh: self.mesh,
            points: self.shown().to_vec(),
            stamp: self.stamp,
            touched: Default::default(),
        });
    }

    /// Takes the buffer from the session.
    fn release(&mut self, session: &mut Session) {
        session.live.points.take_if(|live| live.mesh == self.mesh);
    }

    /// As [`Sculpt::release`], unless a stroke before is in it that has yet
    /// to land.
    fn let_go(&mut self, session: &mut Session) {
        if !session.unsettled() {
            self.release(session);
        }
    }

    /// Holds these points where the numbers put them, ahead of the stage,
    /// and everything it held before back where the stage has it. The
    /// numbers are of the points at rest: on a mesh a rig moves each goes
    /// from where the rig has it by the same move, turned as the pose turns
    /// the surface there.
    pub fn lay(&mut self, session: &mut Session, elements: &[u32], values: &[f64]) -> Result<()> {
        if self.stroke.is_some() || values.len() != elements.len() * 3 {
            return Ok(());
        }
        // One still being made ready shows it at the next change.
        if !self.ready() {
            return Ok(());
        }
        self.show(session);
        self.laid = true;
        let change = self.hand.now()?.hold(elements, values)?;
        show_change(session, &mut self.stamp, change);
        Ok(())
    }

    /// Lets go of what [`Sculpt::lay`] held.
    pub fn unlay(&mut self, session: &mut Session) -> Result<()> {
        if std::mem::take(&mut self.laid) {
            let change = self.hand.now()?.hold(&[], &[])?;
            show_change(session, &mut self.stamp, change);
            self.let_go(session);
        }
        Ok(())
    }

    /// Takes in points about to be authored, so the stage saying the same
    /// is no news.
    pub fn laid(&mut self, elements: &[u32], values: &[f64]) -> Result<()> {
        let shown = std::mem::take(&mut self.laid);
        for (i, to) in elements.iter().zip(values.as_chunks::<3>().0) {
            put(&mut self.rest, *i, to.map(|v| v as f32));
        }
        self.hand.stage_moved();
        if shown {
            self.hand.now()?.keep()?;
        }
        Ok(())
    }

    /// Drops the stroke: every point goes back.
    pub fn cancel(&mut self, session: &mut Session) {
        if self.stroke.take().is_none() {
            return;
        }
        if let Some(change) = self.hand.cancel() {
            show_change(session, &mut self.stamp, change);
        }
        self.let_go(session);
    }

    /// The ring the brush makes on the surface, on screen, and the ring of
    /// its firm part. `None` off the mesh.
    pub fn rings(&self, view: &ViewState) -> Option<(Vec<Vec2>, Vec<Vec2>)> {
        let met = self.over?;
        let centre = met.position;
        // A ring in the surface's own plane, tipped toward the eye enough
        // that it never closes to a line.
        let toward = math::normalize(math::sub(view.eye(), centre));
        // The side the eye sees.
        let side = if math::dot(met.normal, toward) < 0.0 {
            -1.0
        } else {
            1.0
        };
        let normal = math::scaled(met.normal, side);
        let lean = math::normalize(math::add(
            math::scaled(normal, 0.8),
            math::scaled(toward, 0.45),
        ));
        let aside = if lean[1].abs() < 0.9 {
            [0.0, 1.0, 0.0]
        } else {
            [1.0, 0.0, 0.0]
        };
        let x = math::normalize(math::cross(aside, lean));
        let y = math::cross(lean, x);
        let radius = f64::from(self.reach) * view.units_per_pixel(centre);
        let ring = |radius: f64| {
            (0..=48)
                .filter_map(|n| {
                    let (s, c) = (f64::from(n) / 48.0 * std::f64::consts::TAU).sin_cos();
                    let at = math::add(
                        centre,
                        math::add(math::scaled(x, c * radius), math::scaled(y, s * radius)),
                    );
                    view.project(at)
                })
                .collect()
        };
        Some((ring(radius), ring(radius * f64::from(self.firmness))))
    }

    /// The points under the brush on screen with what each feels of it, at
    /// most `most` of them: those in hand during a pull, those a stroke
    /// would take otherwise.
    pub fn dots(&mut self, view: &ViewState, most: usize) -> Vec<(Vec2, f32)> {
        let Some(met) = self.over else {
            return Vec::new();
        };
        let held: Vec<(u32, f32)> = match &self.stroke {
            Some(stroke) if stroke.brush == Brush::Pull => stroke.held.clone(),
            _ => self.reached(view, &met),
        };
        let points = self.shown();
        // Of too many a share, scattered: every so many would fall in rows.
        let share = most as f64 / held.len().max(1) as f64;
        let least = (share.min(1.0) * f64::from(u32::MAX)) as u32;
        let projector = view.projector();
        held.iter()
            // By the point's own number, so the same ones show as the
            // brush moves.
            .filter(|(i, _)| scattered(*i) <= least)
            .filter_map(|(i, weight)| {
                let at = math::transform_point(&self.world, point(points, *i));
                let q = projector.project(at)?;
                Some((
                    Vec2::new(q[0] as f32 + view.rect.min.x, q[1] as f32 + view.rect.min.y),
                    *weight,
                ))
            })
            .collect()
    }

    /// The point of the mesh nearest a pixel on the face under it.
    pub fn nearest(&self, view: &ViewState, at: Vec2) -> Option<u32> {
        self.cast(view, at).map(|met| met.point)
    }

    /// Where a point is on screen.
    pub fn on_screen(&self, view: &ViewState, i: u32) -> Option<Vec2> {
        let points = self.shown();
        if i as usize >= points.len() / 3 {
            return None;
        }
        view.project(math::transform_point(&self.world, point(points, i)))
    }

    /// The box round the mesh on screen.
    pub fn screen_box(&self, view: &ViewState) -> Option<Rect> {
        let [low, high] = self.hand.get()?.info().bounds;
        let mut out: Option<Rect> = None;
        for corner in 0..8 {
            let at = [0, 1, 2].map(|k| {
                if corner >> k & 1 == 0 {
                    low[k]
                } else {
                    high[k]
                }
            });
            // A corner behind the eye: the mesh is all round it.
            let Some(q) = view.project(at) else {
                return Some(view.rect);
            };
            let rect = out.get_or_insert(Rect { min: q, max: q });
            rect.min = Vec2::new(rect.min.x.min(q.x), rect.min.y.min(q.y));
            rect.max = Vec2::new(rect.max.x.max(q.x), rect.max.y.max(q.y));
        }
        out
    }
}

/// A number that goes with a point's and says nothing of where it is.
fn scattered(i: u32) -> u32 {
    let mut x = i.wrapping_add(1).wrapping_mul(0x9E37_79B9);
    x ^= x >> 16;
    x = x.wrapping_mul(0x85EB_CA6B);
    x ^ (x >> 13)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ovrig_core::{Command, Transaction};
    use ovrig_scene::NullScene;
    use ovrig_types::{MeshTopology, Rect};

    /// A sheet of `n` by `n` points a unit apart on the ground.
    fn sheet(n: u32) -> (Vec<f32>, MeshTopology) {
        let points = (0..n * n)
            .flat_map(|i| [(i % n) as f32, 0.0, (i / n) as f32])
            .collect();
        let mut indices = Vec::new();
        for z in 0..n - 1 {
            for x in 0..n - 1 {
                let a = z * n + x;
                indices.extend([a, a + n, a + n + 1, a + 1]);
            }
        }
        let counts = vec![4; ((n - 1) * (n - 1)) as usize];
        (points, MeshTopology { counts, indices })
    }

    /// A view straight down on the middle of a sheet of `n` by `n`.
    fn above(n: u32) -> ViewState {
        let mut view = ViewState {
            rect: Rect::from_xywh(0.0, 0.0, 800.0, 800.0),
            ..ViewState::default()
        };
        let middle = f64::from(n - 1) / 2.0;
        view.camera.vertical_fov_degrees = 53.130_102_354_156;
        // Right is +x and up is -z: looking along -y.
        view.camera.world_from_camera = [
            1.0,
            0.0,
            0.0,
            0.0, //
            0.0,
            0.0,
            -1.0,
            0.0, //
            0.0,
            1.0,
            0.0,
            0.0, //
            middle,
            middle * 2.0,
            middle,
            1.0,
        ];
        view
    }

    fn open(n: u32) -> (NullScene, Session, Sculpt, ViewState) {
        let (points, topology) = sheet(n);
        let mut scene = NullScene::new();
        let mesh = scene.add_solid("/Sheet", &points, topology);
        let attribute = scene.path_id("/Sheet.points").unwrap();
        let mut session = Session::new(scene.time_range());
        let mut sculpt = Sculpt::new(&mut scene, mesh, attribute).unwrap();
        ready(&mut scene, &mut session, &mut sculpt);
        (scene, session, sculpt, above(n))
    }

    /// What a frame does with the mesh, once its worker is done.
    fn ready(scene: &mut NullScene, session: &mut Session, sculpt: &mut Sculpt) {
        sculpt.take_in_hand(scene, session, f64::NAN);
        while !sculpt.ready() {
            std::thread::yield_now();
        }
        sculpt.take_in_hand(scene, session, f64::NAN);
    }

    fn commit(scene: &mut NullScene, moved: &Moved) {
        scene
            .apply(&Transaction {
                label: "Stroke".into(),
                commands: vec![Command::Sculpt(moved.stroke.clone().into())],
            })
            .unwrap();
    }

    /// A sample of the pen and the frame it is drawn in.
    fn drag(session: &mut Session, sculpt: &mut Sculpt, view: &ViewState, to: Vec2) {
        sculpt.drag(view, to, 1.0, 0.0);
        sculpt.lay_down(session).unwrap();
    }

    #[test]
    fn a_pull_carries_the_surface_with_the_pen_and_authors_what_it_moved() {
        let (mut scene, mut session, mut sculpt, view) = open(41);
        // Forty units across 800 pixels: twenty pixels to a unit.
        let centre = Vec2::new(400.0, 400.0);
        assert!((view.units_per_pixel([20.0, 0.0, 20.0]) - 0.05).abs() < 1e-6);
        sculpt.reach = 60.0;
        sculpt.firmness = 0.0;
        assert!(!sculpt
            .begin(&mut session, &view, Vec2::new(-200.0, 9.0), 1.0, 0.0, false)
            .unwrap());
        assert!(sculpt
            .begin(&mut session, &view, centre, 1.0, 0.0, false)
            .unwrap());
        drag(&mut session, &mut sculpt, &view, Vec2::new(440.0, 400.0));
        let middle = 20 * 41 + 20;
        let live = session.live.points.as_ref().unwrap();
        assert!((live.points[middle * 3] - 22.0).abs() < 1e-3, "two units");
        // It follows the pen, it does not add up.
        drag(&mut session, &mut sculpt, &view, Vec2::new(420.0, 400.0));
        let moved = sculpt.end(&mut session).unwrap().unwrap();
        assert_eq!(moved.brush, Brush::Pull);
        // Three units of reach: 25 points inside it, 4 on its edge.
        assert_eq!(moved.stroke.points.len(), 25);
        assert_eq!(scene.authored(), 0, "nothing was written by the stroke");
        commit(&mut scene, &moved);
        assert!(!sculpt.sync(&mut scene, &session), "it is what it holds");
        ready(&mut scene, &mut session, &mut sculpt);
        assert!(session.live.points.is_none());
        let at = scene.value_triples(sculpt.attribute).unwrap();
        assert!((at[middle * 3] - 21.0).abs() < 1e-3);
        assert_eq!(at, sculpt.authored());
        // An undo is read again, and the next stroke starts from it.
        scene.undo().unwrap();
        assert!(sculpt.sync(&mut scene, &session));
        ready(&mut scene, &mut session, &mut sculpt);
        assert_eq!(sculpt.shown()[middle * 3], 20.0);
        assert_eq!(sculpt.authored()[middle * 3], 20.0);
    }

    #[test]
    fn a_cancelled_stroke_leaves_every_point_where_it_was() {
        let (_scene, mut session, mut sculpt, view) = open(31);
        for brush in Brush::ALL {
            sculpt.brush = brush;
            let before = sculpt.authored().to_vec();
            assert!(sculpt
                .begin(
                    &mut session,
                    &view,
                    Vec2::new(300.0, 300.0),
                    1.0,
                    0.0,
                    false
                )
                .unwrap());
            drag(&mut session, &mut sculpt, &view, Vec2::new(500.0, 420.0));
            sculpt.cancel(&mut session);
            assert!(session.live.points.is_none());
            assert_eq!(sculpt.authored(), before, "{brush:?}");
            assert!(sculpt.end(&mut session).unwrap().is_none());
        }
    }

    #[test]
    fn puffing_raises_toward_the_eye_and_the_eraser_evens_it_out() {
        let (mut scene, mut session, mut sculpt, view) = open(41);
        let centre = Vec2::new(400.0, 400.0);
        let mut stroke = |sculpt: &mut Sculpt, eraser: bool, n: usize| {
            assert!(sculpt
                .begin(&mut session, &view, centre, 1.0, 0.0, eraser)
                .unwrap());
            for k in 0..n {
                // To and fro a dab apart: no time goes by.
                let to = Vec2::new(400.0 + 25.0 * (k % 3) as f32, 400.0);
                drag(&mut session, sculpt, &view, to);
            }
            let moved = sculpt.end(&mut session).unwrap().unwrap();
            commit(&mut scene, &moved);
            sculpt.sync(&mut scene, &session);
            ready(&mut scene, &mut session, sculpt);
            moved
        };
        let top = |sculpt: &Sculpt| {
            sculpt
                .authored()
                .as_chunks::<3>()
                .0
                .iter()
                .fold(f32::MIN, |m, p| m.max(p[1]))
        };
        sculpt.brush = Brush::Puff;
        stroke(&mut sculpt, false, 12);
        let raised = top(&sculpt);
        assert!(raised > 0.5, "{raised}");
        // The eraser smooths, whatever the brush.
        let moved = stroke(&mut sculpt, true, 30);
        assert_eq!(moved.brush, Brush::Smooth);
        assert!(top(&sculpt) < raised * 0.8, "{}", top(&sculpt));
        sculpt.brush = Brush::Dent;
        let before = top(&sculpt);
        stroke(&mut sculpt, false, 6);
        assert!(top(&sculpt) < before);
    }

    #[test]
    fn all_but_a_pull_build_up_under_a_pen_held_still() {
        let centre = Vec2::new(400.0, 400.0);
        // For so long, in so many frames a second: how high the middle is.
        let puff = |brush: Brush, seconds: f64, rate: f64| {
            let (_scene, mut session, mut sculpt, view) = open(41);
            sculpt.brush = brush;
            assert!(sculpt
                .begin(&mut session, &view, centre, 1.0, 5.0, false)
                .unwrap());
            for n in 0..=(seconds * rate).round() as u32 {
                sculpt.hold(&view, 5.0 + f64::from(n) / rate);
                sculpt.lay_down(&mut session).unwrap();
            }
            sculpt.shown()[(20 * 41 + 20) * 3 + 1]
        };
        // The one dab of the press and sixty a second.
        let first = puff(Brush::Puff, 0.0, 60.0);
        let half = puff(Brush::Puff, 0.5, 60.0);
        assert!((half / first - 31.0).abs() < 0.5, "{half} of {first}");
        // Whatever the frames.
        for rate in [30.0, 120.0] {
            let other = puff(Brush::Puff, 0.5, rate);
            assert!((other - half).abs() < 0.05 * half, "{other}, not {half}");
        }
        // Slower ones than it catches up with are fewer dabs.
        assert!(puff(Brush::Puff, 0.5, 4.0) < half * 0.5);
        assert!(puff(Brush::Dent, 0.5, 60.0) < -0.5);
        assert_eq!(puff(Brush::Pull, 0.5, 60.0), 0.0);
    }

    #[test]
    fn what_a_sample_costs_is_what_it_reaches() {
        // Not a clock: the points a small brush weighs on a large sheet.
        let (_scene, mut session, mut sculpt, view) = open(301);
        sculpt.reach = 12.0;
        assert!(sculpt
            .begin(
                &mut session,
                &view,
                Vec2::new(400.0, 400.0),
                1.0,
                0.0,
                false
            )
            .unwrap());
        let held = sculpt.stroke.as_ref().unwrap().held.len();
        assert!(held > 10 && held < 200, "{held} of {}", sculpt.len());
        assert!(sculpt.rings(&view).is_some());
        assert!(sculpt.dots(&view, 40).len() <= 48);
        sculpt.cancel(&mut session);
        assert!(sculpt.nearest(&view, Vec2::new(400.0, 400.0)).is_some());
        assert!(sculpt.screen_box(&view).is_some());
    }
}
