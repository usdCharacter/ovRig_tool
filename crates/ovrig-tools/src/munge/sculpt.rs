//! A mesh's points edited where they are.
//!
//! The points live in one buffer of floats for as long as the mesh is in
//! hand. A stroke moves some of them in that buffer, the viewport sends the
//! buffer to the renderer, and when the hand lifts the points it moved go to
//! the stage by index ([`Command::SetElements`](ovrig_core::Command)). What a
//! sample of the pen costs is what it reaches, whatever the size of the mesh;
//! the stage is not read, written or evaluated until the stroke is over.
//!
//! A mesh a rig deforms is pulled where it is seen and written where it is
//! authored: each point's pull is turned back through the frame its surface
//! has in the pose and at rest.

use super::surface::{point, Met, Surface};
use super::wave::falloff;
use ovrig_core::{LivePoints, Session};
use ovrig_scene::Scene;
use ovrig_types::math;
use ovrig_types::{Matrix4, MeshTopology, PathId, Vec2, IDENTITY};
use ovrig_viewport::ViewState;
use std::thread::JoinHandle;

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

/// A stroke under way.
#[derive(Debug)]
struct Stroke {
    brush: Brush,
    /// Where the pointer was at the last sample.
    last: Vec2,
    /// Pull: the points in hand and how much of the hand each feels.
    held: Vec<(u32, f32)>,
    /// Pull: where they were, in the order of `held`.
    from: Vec<[f32; 3]>,
    /// Pull: where the surface was taken hold of, in the world.
    anchor: math::Vec3,
    /// Where the pointer took hold.
    start: Vec2,
    /// Every point moved so far and where the stage has it.
    moved: Vec<(u32, [f32; 3])>,
}

/// What a finished stroke leaves for the stage.
#[derive(Clone, Debug, PartialEq)]
pub struct Moved {
    /// The points.
    pub elements: Vec<u32>,
    /// Where each now is, as authored.
    pub values: Vec<f64>,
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
    /// The points as authored.
    rest: Vec<f32>,
    /// The points as shown, in the mesh's space, where a rig moves them.
    posed: Option<Vec<f32>>,
    world: Matrix4,
    back: Matrix4,
    surface: Option<Surface>,
    building: Option<JoinHandle<Option<Surface>>>,
    topology: MeshTopology,
    stroke: Option<Stroke>,
    /// What the pointer is over, for the ring.
    pub over: Option<Met>,
    /// Points already in the stroke, by its stamp.
    marks: Vec<u32>,
    mark: u32,
    stamp: u64,
    /// The scene's count of writes the points were read at.
    read: u64,
    /// The points the last stroke moved, for the canvas to read again.
    pub touched: Vec<u32>,
    /// Points held ahead of the stage by a pull on the wave or an element's
    /// own pad, and where the stage has each.
    laid: Vec<(u32, [f32; 3])>,
}

fn to_f32(p: math::Vec3) -> [f32; 3] {
    p.map(|v| v as f32)
}

fn to_f64(p: [f32; 3]) -> math::Vec3 {
    p.map(f64::from)
}

impl Sculpt {
    /// Takes a mesh in hand. `None` for a prim whose points are no mesh's.
    /// The tree over its faces is built away from the caller, so a mesh of
    /// a million points opens at once and takes a stroke a moment later.
    pub fn new(scene: &mut dyn Scene, mesh: PathId, attribute: PathId) -> Option<Sculpt> {
        let topology = scene.mesh_topology(mesh)?;
        let rest = scene.value_triples(attribute)?;
        if topology.counts.is_empty() || rest.is_empty() {
            return None;
        }
        let mut sculpt = Sculpt {
            mesh,
            attribute,
            brush: Brush::Pull,
            reach: 90.0,
            firmness: 0.15,
            marks: vec![0; rest.len() / 3],
            mark: 0,
            rest,
            posed: None,
            world: IDENTITY,
            back: IDENTITY,
            surface: None,
            building: None,
            topology,
            stroke: None,
            over: None,
            stamp: 0,
            read: 0,
            touched: Vec::new(),
            laid: Vec::new(),
        };
        sculpt.place(scene);
        sculpt.read = scene.authored();
        let points = sculpt.shown(None).to_vec();
        let (counts, indices) = (
            sculpt.topology.counts.clone(),
            sculpt.topology.indices.clone(),
        );
        sculpt.building = std::thread::Builder::new()
            .name("ovrig-surface".into())
            .spawn(move || Surface::new(&points, &counts, &indices))
            .ok();
        Some(sculpt)
    }

    /// Reads where the mesh is and whether a rig moves its points.
    fn place(&mut self, scene: &mut dyn Scene) {
        self.world = scene.prim_world(self.mesh, &[]).unwrap_or(IDENTITY);
        self.back = math::inverse(&self.world).unwrap_or(IDENTITY);
        let shown = scene.mesh_points(self.mesh);
        self.posed = None;
        if shown.len() * 3 != self.rest.len() {
            return;
        }
        // A thousandth of a unit is what a float's trip to the world and
        // back can cost a large scene; a rig's pose is more.
        let size = shown
            .iter()
            .flatten()
            .fold(1.0f32, |most, v| most.max(v.abs()));
        let near = (size * 1e-5) as f64;
        let still = shown
            .iter()
            .zip(self.rest.as_chunks::<3>().0.iter())
            .all(|(p, r)| {
                let at = math::transform_point(&self.world, to_f64([r[0], r[1], r[2]]));
                (0..3).all(|k| (at[k] - f64::from(p[k])).abs() <= near)
            });
        if !still {
            let local = shown
                .iter()
                .flat_map(|p| to_f32(math::transform_point(&self.back, to_f64(*p))))
                .collect();
            self.posed = Some(local);
        }
    }

    /// Whether the tree is ready for a stroke.
    pub fn ready(&mut self) -> bool {
        if self.building.as_ref().is_some_and(JoinHandle::is_finished) {
            if let Some(done) = self.building.take() {
                self.surface = done.join().ok().flatten();
            }
        }
        self.surface.is_some()
    }

    /// Waits for the tree, for a test or a script.
    #[cfg(test)]
    pub fn wait(&mut self) {
        while self.building.is_some() && !self.ready() {
            std::thread::yield_now();
        }
    }

    /// Whether a stroke is under way.
    pub fn stroking(&self) -> bool {
        self.stroke.is_some()
    }

    /// How many points the mesh has.
    pub fn len(&self) -> usize {
        self.marks.len()
    }

    /// Whether a rig moves the mesh.
    pub fn deformed(&self) -> bool {
        self.posed.is_some()
    }

    /// The points as shown: the session's while a stroke holds them there.
    fn shown<'a>(&'a self, session: Option<&'a Session>) -> &'a [f32] {
        if let Some(live) = session.and_then(|s| s.live.points.as_ref()) {
            if live.mesh == self.mesh && !live.points.is_empty() {
                return &live.points;
            }
        }
        self.posed.as_deref().unwrap_or(&self.rest)
    }

    /// The points as authored, every stroke so far taken in.
    pub fn authored(&self) -> &[f32] {
        &self.rest
    }

    /// Takes the buffer back from the session once the stage has what it
    /// showed, and reads the points again when something else wrote to the
    /// stage: an undo, another tool. Returns whether they are others.
    pub fn sync(&mut self, scene: &mut dyn Scene, session: &mut Session) -> bool {
        if self.stroke.is_some() || session.unsettled() {
            return false;
        }
        if session
            .live
            .points
            .as_ref()
            .is_some_and(|live| live.mesh == self.mesh)
        {
            if let Some(live) = session.live.points.take() {
                match &mut self.posed {
                    Some(posed) => *posed = live.points,
                    None => self.rest = live.points,
                }
            }
            self.laid.clear();
        }
        let writes = scene.authored();
        if writes == self.read {
            return false;
        }
        self.read = writes;
        let Some(rest) = scene.value_triples(self.attribute) else {
            return false;
        };
        let others = rest != self.rest;
        let resized = rest.len() != self.rest.len();
        if others {
            self.rest = rest;
        }
        if resized {
            // The mesh is another: start again.
            if let Some(fresh) = Sculpt::new(scene, self.mesh, self.attribute) {
                let (brush, reach, firmness) = (self.brush, self.reach, self.firmness);
                *self = Sculpt {
                    brush,
                    reach,
                    firmness,
                    ..fresh
                };
            }
            return true;
        }
        let before = self.world;
        let deformed = self.posed.is_some();
        if others || deformed || scene.prim_world(self.mesh, &[]) != Some(before) {
            self.place(scene);
            let points = self.posed.as_deref().unwrap_or(&self.rest);
            if let Some(surface) = &mut self.surface {
                surface.refit(points);
            }
        }
        others
    }

    /// Units of the mesh's space to a pixel at a place in the world.
    fn units(&self, view: &ViewState, at: math::Vec3) -> f32 {
        // The world's units in the mesh's, by volume: a mesh scaled
        // unevenly has a round brush all the same.
        let m = &self.back;
        let volume = m[0] * (m[5] * m[10] - m[6] * m[9]) - m[1] * (m[4] * m[10] - m[6] * m[8])
            + m[2] * (m[4] * m[9] - m[5] * m[8]);
        (view.units_per_pixel(at) * volume.abs().cbrt()) as f32
    }

    /// What of the mesh is under a pixel.
    pub fn cast(&self, session: &Session, view: &ViewState, at: Vec2) -> Option<Met> {
        let (origin, direction) = view.ray(at);
        let origin = math::transform_point(&self.back, origin);
        let direction = math::transform_vector(&self.back, direction);
        self.surface
            .as_ref()?
            .cast(self.shown(Some(session)), to_f32(origin), to_f32(direction))
    }

    /// Follows a hovering pen or mouse with the ring.
    pub fn hover(&mut self, session: &Session, view: &ViewState, at: Vec2) {
        if self.stroke.is_none() {
            self.over = self.cast(session, view, at);
        }
    }

    /// How much of the brush a point `far` of the way out feels: all of it
    /// inside the firm part.
    fn weight(&self, far: f32) -> f32 {
        let firm = self.firmness.clamp(0.0, 0.95);
        falloff(f64::from(((far - firm) / (1.0 - firm)).max(0.0))) as f32
    }

    /// Begins a stroke where a pen came down. False off the mesh.
    pub fn begin(
        &mut self,
        session: &mut Session,
        view: &ViewState,
        at: Vec2,
        eraser: bool,
    ) -> bool {
        let Some(met) = self.cast(session, view, at) else {
            return false;
        };
        let anchor = math::transform_point(&self.world, to_f64(met.at));
        let radius = self.reach * self.units(view, anchor);
        let brush = if eraser { Brush::Smooth } else { self.brush };
        // The buffer goes to the session, where the viewport sees it.
        let points = match &mut self.posed {
            Some(posed) => std::mem::take(posed),
            None => self.rest.clone(),
        };
        let mut held = Vec::new();
        let mut from = Vec::new();
        if brush == Brush::Pull {
            if let Some(surface) = &mut self.surface {
                for (i, far) in surface.within(&points, met.at, radius) {
                    held.push((i, far / radius));
                }
            }
            for (_, far) in &mut held {
                *far = self.weight(*far);
            }
            held.retain(|(_, weight)| *weight > 0.0);
            from.extend(held.iter().map(|(i, _)| point(&points, *i)));
        }
        self.mark = self.mark.wrapping_add(1);
        if self.mark == 0 {
            self.marks.fill(0);
            self.mark = 1;
        }
        self.stamp += 1;
        session.live.points = Some(LivePoints {
            mesh: self.mesh,
            points,
            stamp: self.stamp,
            touched: Default::default(),
        });
        self.over = Some(met);
        self.stroke = Some(Stroke {
            brush,
            last: at,
            held,
            from,
            anchor,
            start: at,
            moved: Vec::new(),
        });
        true
    }

    /// Carries the stroke to where the pen is now. `pressure` is how hard
    /// it is pressed: what a smoothing or a puffing one does goes by it.
    pub fn drag(&mut self, session: &mut Session, view: &ViewState, at: Vec2, pressure: f32) {
        let Some(mut stroke) = self.stroke.take() else {
            return;
        };
        if session.live.points.is_some() {
            match stroke.brush {
                Brush::Pull => self.pull(session, view, &mut stroke, at),
                brush => {
                    // A dab every quarter of the reach, however fast the
                    // pen went.
                    let way = at.distance(stroke.last);
                    let dabs = (way / (self.reach * 0.25)).ceil().clamp(1.0, 24.0) as u32;
                    for n in 1..=dabs {
                        let t = n as f32 / dabs as f32;
                        let to = Vec2::new(
                            stroke.last.x + (at.x - stroke.last.x) * t,
                            stroke.last.y + (at.y - stroke.last.y) * t,
                        );
                        self.dab(session, view, &mut stroke, to, brush, pressure);
                    }
                }
            }
            stroke.last = at;
        }
        self.stroke = Some(stroke);
    }

    /// Moves the points in hand with the pointer, in the plane that faces
    /// the camera where the surface was taken hold of.
    fn pull(&mut self, session: &mut Session, view: &ViewState, stroke: &mut Stroke, at: Vec2) {
        let per = view.units_per_pixel(stroke.anchor);
        let camera = &view.camera.world_from_camera;
        let (right, up) = (math::axis(camera, 0), math::axis(camera, 1));
        let across = f64::from(at.x - stroke.start.x) * per;
        let rise = -f64::from(at.y - stroke.start.y) * per;
        let world = math::add(math::scaled(right, across), math::scaled(up, rise));
        let by = to_f32(math::transform_vector(&self.back, world));
        let Some(live) = session.live.points.as_mut() else {
            return;
        };
        let first = stroke.moved.is_empty();
        for ((i, weight), from) in stroke.held.iter().zip(&stroke.from) {
            let slot = *i as usize * 3;
            for k in 0..3 {
                live.points[slot + k] = from[k] + by[k] * weight;
            }
        }
        if first {
            stroke.moved.extend(
                stroke
                    .held
                    .iter()
                    .zip(&stroke.from)
                    .map(|((i, _), p)| (*i, *p)),
            );
        }
        if let Some(met) = &mut self.over {
            let start = math::transform_point(&self.back, stroke.anchor);
            met.at = [0, 1, 2].map(|k| start[k] as f32 + by[k]);
        }
        self.stamp += 1;
        live.stamp = self.stamp;
    }

    fn dab(
        &mut self,
        session: &mut Session,
        view: &ViewState,
        stroke: &mut Stroke,
        at: Vec2,
        brush: Brush,
        pressure: f32,
    ) {
        let Some(met) = self.cast(session, view, at) else {
            return;
        };
        self.over = Some(met);
        let centre = math::transform_point(&self.world, to_f64(met.at));
        let radius = self.reach * self.units(view, centre);
        let (Some(live), Some(surface)) = (session.live.points.as_mut(), self.surface.as_mut())
        else {
            return;
        };
        let near = surface.within(&live.points, met.at, radius);
        let firm = self.firmness.clamp(0.0, 0.95);
        let press = 0.25 + 0.75 * pressure.clamp(0.0, 1.0);
        // Read them all before any is written: each goes by where its
        // neighbours were, and not by the order they come in.
        let to: Vec<(u32, [f32; 3])> = near
            .iter()
            .filter_map(|(i, far)| {
                let far = (far / radius - firm).max(0.0) / (1.0 - firm);
                let weight = falloff(f64::from(far)) as f32 * press;
                if weight <= 0.0 {
                    return None;
                }
                let p = point(&live.points, *i);
                let to = match brush {
                    Brush::Smooth => {
                        let middle = surface.middle(&live.points, *i);
                        [0, 1, 2].map(|k| p[k] + (middle[k] - p[k]) * weight * 0.7)
                    }
                    _ => {
                        let sign = if brush == Brush::Dent { -1.0 } else { 1.0 };
                        let n = surface.normal(&live.points, *i);
                        // The side the camera sees is the outside.
                        let side = if dot(n, met.normal) < 0.0 { -1.0 } else { 1.0 };
                        [0, 1, 2].map(|k| p[k] + n[k] * side * sign * weight * radius * 0.05)
                    }
                };
                Some((*i, to))
            })
            .collect();
        let mut moved = Vec::with_capacity(to.len());
        for (i, p) in to {
            let slot = i as usize * 3;
            if std::mem::replace(&mut self.marks[i as usize], self.mark) != self.mark {
                stroke.moved.push((i, point(&live.points, i)));
            }
            live.points[slot..slot + 3].copy_from_slice(&p);
            moved.push(i);
        }
        surface.refit_about(&live.points, &moved);
        self.stamp += 1;
        live.stamp = self.stamp;
    }

    /// Ends the stroke. What it moved is the caller's to author; the
    /// session keeps showing it until the stage does.
    pub fn end(&mut self, session: &mut Session) -> Option<Moved> {
        let stroke = self.stroke.take()?;
        let live = session.live.points.as_mut()?;
        let mut elements = Vec::with_capacity(stroke.moved.len());
        let mut to = Vec::with_capacity(stroke.moved.len());
        for (i, before) in &stroke.moved {
            let now = point(&live.points, *i);
            if now != *before {
                elements.push(*i);
                to.push((now, *before));
            }
        }
        let mut values = Vec::with_capacity(elements.len() * 3);
        if self.posed.is_none() {
            values.extend(to.iter().flat_map(|(now, _)| now.map(f64::from)));
        } else {
            // Back from the pose: each pull in the frame the surface had
            // there before the stroke, laid along the one it has at rest.
            let put = |points: &mut [f32], after: bool| {
                for (i, (now, before)) in elements.iter().zip(&to) {
                    let slot = *i as usize * 3;
                    points[slot..slot + 3].copy_from_slice(if after { now } else { before });
                }
            };
            put(&mut live.points, false);
            for (i, (now, before)) in elements.iter().zip(&to) {
                let slot = *i as usize * 3;
                let by = [0, 1, 2].map(|k| now[k] - before[k]);
                let by = unposed(self.surface.as_ref(), *i, by, &live.points, &self.rest);
                values.extend((0..3).map(|k| f64::from(self.rest[slot + k] + by[k])));
            }
            put(&mut live.points, true);
        }
        if let Some(surface) = &mut self.surface {
            surface.refit_about(&live.points, &elements);
        }
        if elements.is_empty() {
            self.release(session);
            return None;
        }
        for (i, to) in elements.iter().zip(values.as_chunks::<3>().0.iter()) {
            let slot = *i as usize * 3;
            for (held, to) in self.rest[slot..].iter_mut().zip(to) {
                *held = *to as f32;
            }
        }
        self.touched.clone_from(&elements);
        Some(Moved {
            elements,
            values,
            brush: stroke.brush,
        })
    }

    /// Gives the buffer back to the mesh, nothing having come of it.
    fn release(&mut self, session: &mut Session) {
        if let Some(live) = session.live.points.take() {
            if let Some(posed) = &mut self.posed {
                *posed = live.points;
            }
        }
    }

    /// Holds these points where the numbers put them, ahead of the stage,
    /// and everything it held before back where the stage has it. The
    /// numbers are of the points at rest: on a mesh a rig moves each goes
    /// from where the rig has it by the same move, turned as the pose turns
    /// the surface there.
    pub fn lay(&mut self, session: &mut Session, elements: &[u32], values: &[f64]) {
        if self.stroke.is_some() || values.len() != elements.len() * 3 {
            return;
        }
        let shown = self.posed.as_deref().unwrap_or(&self.rest);
        let live = session.live.points.get_or_insert_with(|| LivePoints {
            mesh: self.mesh,
            points: shown.to_vec(),
            stamp: 0,
            touched: Default::default(),
        });
        for (i, before) in self.laid.drain(..) {
            let slot = i as usize * 3;
            live.points[slot..slot + 3].copy_from_slice(&before);
        }
        for (i, to) in elements.iter().zip(values.as_chunks::<3>().0.iter()) {
            let slot = *i as usize * 3;
            self.laid.push((*i, point(&live.points, *i)));
            let to = to.map(|v| v as f32);
            let to = match &self.posed {
                None => to,
                Some(posed) => {
                    let rest = point(&self.rest, *i);
                    let by = [0, 1, 2].map(|k| to[k] - rest[k]);
                    let by = unposed(self.surface.as_ref(), *i, by, &self.rest, posed);
                    let at = point(posed, *i);
                    [0, 1, 2].map(|k| at[k] + by[k])
                }
            };
            live.points[slot..slot + 3].copy_from_slice(&to);
        }
        self.stamp += 1;
        live.stamp = self.stamp;
    }

    /// Lets go of what [`Sculpt::lay`] held.
    pub fn unlay(&mut self, session: &mut Session) {
        if self.stroke.is_none() && !self.laid.is_empty() {
            self.laid.clear();
            session.live.points = None;
        }
    }

    /// Takes in points about to be authored, so the stage saying the same
    /// is no news.
    pub fn laid(&mut self, elements: &[u32], values: &[f64]) {
        for (i, to) in elements.iter().zip(values.as_chunks::<3>().0.iter()) {
            let slot = *i as usize * 3;
            for (held, to) in self.rest[slot..].iter_mut().zip(to) {
                *held = *to as f32;
            }
        }
        if self.posed.is_none() {
            if let Some(surface) = &mut self.surface {
                surface.refit_about(&self.rest, elements);
            }
        }
    }

    /// Drops the stroke: every point goes back.
    pub fn cancel(&mut self, session: &mut Session) {
        let Some(stroke) = self.stroke.take() else {
            return;
        };
        if let Some(live) = session.live.points.as_mut() {
            let mut moved = Vec::with_capacity(stroke.moved.len());
            for (i, before) in &stroke.moved {
                let slot = *i as usize * 3;
                live.points[slot..slot + 3].copy_from_slice(before);
                moved.push(*i);
            }
            if let Some(surface) = &mut self.surface {
                surface.refit_about(&live.points, &moved);
            }
        }
        self.release(session);
    }

    /// The ring the brush makes on the surface, on screen, and the ring of
    /// its firm part. `None` off the mesh.
    pub fn rings(&self, view: &ViewState) -> Option<(Vec<Vec2>, Vec<Vec2>)> {
        let met = self.over?;
        let centre = math::transform_point(&self.world, to_f64(met.at));
        // A ring in the surface's own plane, tipped toward the eye enough
        // that it never closes to a line.
        let normal = math::normalize(math::transform_vector(&self.world, to_f64(met.normal)));
        let toward = math::normalize(math::sub(view.eye(), centre));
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
    pub fn dots(&mut self, session: &Session, view: &ViewState, most: usize) -> Vec<(Vec2, f32)> {
        let Some(met) = self.over else {
            return Vec::new();
        };
        let held: Vec<(u32, f32)> = match &self.stroke {
            Some(stroke) if stroke.brush == Brush::Pull => stroke.held.clone(),
            _ => {
                let centre = math::transform_point(&self.world, to_f64(met.at));
                let radius = self.reach * self.units(view, centre);
                let Some(mut surface) = self.surface.take() else {
                    return Vec::new();
                };
                let near = surface.within(self.shown(Some(session)), met.at, radius);
                self.surface = Some(surface);
                near.into_iter()
                    .map(|(i, far)| (i, self.weight(far / radius)))
                    .collect()
            }
        };
        let points = self.shown(Some(session));
        // Of too many a share, scattered: every so many would fall in rows.
        let share = most as f64 / held.len().max(1) as f64;
        let least = (share.min(1.0) * f64::from(u32::MAX)) as u32;
        let projector = view.projector();
        held.iter()
            // By the point's own number, so the same ones show as the
            // brush moves.
            .filter(|(i, _)| scattered(*i) <= least)
            .filter_map(|(i, weight)| {
                let at = math::transform_point(&self.world, to_f64(point(points, *i)));
                let q = projector.project(at)?;
                Some((
                    Vec2::new(q[0] as f32 + view.rect.min.x, q[1] as f32 + view.rect.min.y),
                    *weight,
                ))
            })
            .collect()
    }

    /// The point of the mesh nearest a pixel on the face under it.
    pub fn nearest(&self, session: &Session, view: &ViewState, at: Vec2) -> Option<u32> {
        let met = self.cast(session, view, at)?;
        let points = self.shown(Some(session));
        let far = |i: &u32| {
            let p = point(points, *i);
            (0..3).map(|k| (p[k] - met.at[k]).powi(2)).sum::<f32>()
        };
        self.surface
            .as_ref()?
            .face(met.face)
            .iter()
            .copied()
            .min_by(|a, b| far(a).total_cmp(&far(b)))
    }

    /// Where a point is on screen.
    pub fn on_screen(&self, session: &Session, view: &ViewState, i: u32) -> Option<Vec2> {
        if i as usize >= self.len() {
            return None;
        }
        let at = to_f64(point(self.shown(Some(session)), i));
        view.project(math::transform_point(&self.world, at))
    }

    /// The box round the mesh on screen.
    pub fn screen_box(&self, view: &ViewState) -> Option<ovrig_types::Rect> {
        let (low, high) = self.surface.as_ref()?.bounds()?;
        let mut out: Option<ovrig_types::Rect> = None;
        for corner in 0..8 {
            let pick = |k: usize| {
                if corner >> k & 1 == 0 {
                    low[k]
                } else {
                    high[k]
                }
            };
            let at = math::transform_point(&self.world, to_f64([pick(0), pick(1), pick(2)]));
            // A corner behind the eye: the mesh is all round it.
            let Some(q) = view.project(at) else {
                return Some(view.rect);
            };
            let rect = out.get_or_insert(ovrig_types::Rect { min: q, max: q });
            rect.min = Vec2::new(rect.min.x.min(q.x), rect.min.y.min(q.y));
            rect.max = Vec2::new(rect.max.x.max(q.x), rect.max.y.max(q.y));
        }
        out
    }
}

fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// A move of a posed point as the same move of the point at rest; with the
/// two the other way about, of a point at rest as the pose has it.
fn unposed(
    surface: Option<&Surface>,
    i: u32,
    by: [f32; 3],
    posed: &[f32],
    rest: &[f32],
) -> [f32; 3] {
    let frames =
        surface.and_then(|surface| Some((surface.frame(posed, i)?, surface.frame(rest, i)?)));
    let Some((from, to)) = frames else {
        return by;
    };
    let mut out = [0.0f32; 3];
    for (f, t) in from.iter().zip(&to) {
        let along = dot(by, *f) / dot(*f, *f).max(1e-20);
        for k in 0..3 {
            out[k] += t[k] * along;
        }
    }
    out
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
    use super::super::surface::tests::sheet;
    use super::*;
    use ovrig_core::{Command, Transaction};
    use ovrig_scene::NullScene;
    use ovrig_types::Rect;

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
        let (points, counts, indices) = sheet(n);
        let mut scene = NullScene::new();
        let mesh = scene.add_solid("/Sheet", &points, MeshTopology { counts, indices });
        let attribute = scene.path_id("/Sheet.points").unwrap();
        let session = Session::new(scene.time_range());
        let mut sculpt = Sculpt::new(&mut scene, mesh, attribute).unwrap();
        sculpt.wait();
        (scene, session, sculpt, above(n))
    }

    fn commit(scene: &mut NullScene, attribute: PathId, moved: &Moved) {
        scene
            .apply(&Transaction {
                label: "Stroke".into(),
                commands: vec![Command::SetElements {
                    attribute,
                    time: f64::NAN,
                    elements: moved.elements.clone(),
                    values: moved.values.clone(),
                }],
            })
            .unwrap();
    }

    #[test]
    fn a_pull_carries_the_surface_with_the_pen_and_authors_what_it_moved() {
        let (mut scene, mut session, mut sculpt, view) = open(41);
        // Forty units across 800 pixels: twenty pixels to a unit.
        let centre = Vec2::new(400.0, 400.0);
        assert!((view.units_per_pixel([20.0, 0.0, 20.0]) - 0.05).abs() < 1e-6);
        sculpt.reach = 60.0;
        sculpt.firmness = 0.0;
        assert!(!sculpt.begin(&mut session, &view, Vec2::new(-200.0, 9.0), false));
        assert!(sculpt.begin(&mut session, &view, centre, false));
        sculpt.drag(&mut session, &view, Vec2::new(440.0, 400.0), 1.0);
        let middle = 20 * 41 + 20;
        let live = session.live.points.as_ref().unwrap();
        assert!((live.points[middle * 3] - 22.0).abs() < 1e-3, "two units");
        // It follows the pen, it does not add up.
        sculpt.drag(&mut session, &view, Vec2::new(420.0, 400.0), 1.0);
        let moved = sculpt.end(&mut session).unwrap();
        assert_eq!(moved.brush, Brush::Pull);
        // Three units of reach: 25 points inside it, 4 on its edge.
        assert_eq!(moved.elements.len(), 25);
        assert_eq!(scene.authored(), 0, "nothing was written by the stroke");
        commit(&mut scene, sculpt.attribute, &moved);
        assert!(
            !sculpt.sync(&mut scene, &mut session),
            "it is what it holds"
        );
        assert!(session.live.points.is_none());
        let at = scene.value_triples(sculpt.attribute).unwrap();
        assert!((at[middle * 3] - 21.0).abs() < 1e-3);
        assert_eq!(at, sculpt.authored());
        // An undo is read again, and the next stroke starts from it.
        scene.undo().unwrap();
        assert!(sculpt.sync(&mut scene, &mut session));
        assert_eq!(sculpt.authored()[middle * 3], 20.0);
    }

    #[test]
    fn a_cancelled_stroke_leaves_every_point_where_it_was() {
        let (_scene, mut session, mut sculpt, view) = open(31);
        for brush in Brush::ALL {
            sculpt.brush = brush;
            let before = sculpt.authored().to_vec();
            assert!(sculpt.begin(&mut session, &view, Vec2::new(300.0, 300.0), false));
            sculpt.drag(&mut session, &view, Vec2::new(500.0, 420.0), 1.0);
            sculpt.cancel(&mut session);
            assert!(session.live.points.is_none());
            assert_eq!(sculpt.authored(), before, "{brush:?}");
            assert!(sculpt.end(&mut session).is_none());
        }
    }

    #[test]
    fn puffing_raises_toward_the_eye_and_the_eraser_evens_it_out() {
        let (mut scene, mut session, mut sculpt, view) = open(41);
        let centre = Vec2::new(400.0, 400.0);
        let mut stroke = |sculpt: &mut Sculpt, eraser: bool, n: usize| {
            assert!(sculpt.begin(&mut session, &view, centre, eraser));
            for k in 0..n {
                let to = Vec2::new(400.0 + (k % 3) as f32, 400.0);
                sculpt.drag(&mut session, &view, to, 1.0);
            }
            let moved = sculpt.end(&mut session).unwrap();
            commit(&mut scene, sculpt.attribute, &moved);
            sculpt.sync(&mut scene, &mut session);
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
    fn a_posed_mesh_is_pulled_where_it_is_and_written_where_it_is_authored() {
        let (_scene, mut session, mut sculpt, view) = open(21);
        // Posed a quarter turn about y from how it is authored: what is +x
        // at rest is -z in the pose.
        let turned: Vec<f32> = sculpt
            .rest
            .as_chunks::<3>()
            .0
            .iter()
            .flat_map(|p| [p[2], p[1], 20.0 - p[0]])
            .collect();
        sculpt.surface.as_mut().unwrap().refit(&turned);
        sculpt.posed = Some(turned);
        assert!(sculpt.deformed());
        sculpt.reach = 50.0;
        assert!(sculpt.begin(&mut session, &view, Vec2::new(400.0, 400.0), false));
        // Up the screen, which is -z in the pose.
        sculpt.drag(&mut session, &view, Vec2::new(400.0, 360.0), 1.0);
        let rest = sculpt.rest.clone();
        let moved = sculpt.end(&mut session).unwrap();
        let middle = 10 * 21 + 10;
        let n = moved.elements.iter().position(|e| *e == middle).unwrap();
        let by: Vec<f64> = (0..3)
            .map(|k| moved.values[n * 3 + k] - f64::from(rest[middle as usize * 3 + k]))
            .collect();
        assert!(by[0] > 0.9, "along +x at rest: {by:?}");
        assert!(by[1].abs() < 1e-3 && by[2].abs() < 0.2, "{by:?}");
    }

    #[test]
    fn what_a_sample_costs_is_what_it_reaches() {
        // Not a clock: the points a small brush weighs on a large sheet.
        let (_scene, mut session, mut sculpt, view) = open(301);
        sculpt.reach = 12.0;
        assert!(sculpt.begin(&mut session, &view, Vec2::new(400.0, 400.0), false));
        let held = sculpt.stroke.as_ref().unwrap().held.len();
        assert!(held > 10 && held < 200, "{held} of {}", sculpt.len());
        assert!(sculpt.rings(&view).is_some());
        assert!(sculpt.dots(&session, &view, 40).len() <= 48);
        sculpt.cancel(&mut session);
        assert!(sculpt
            .nearest(&session, &view, Vec2::new(400.0, 400.0))
            .is_some());
        assert!(sculpt.screen_box(&view).is_some());
    }
}
