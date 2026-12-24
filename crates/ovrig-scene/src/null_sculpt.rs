//! [`NullScene`](crate::NullScene)'s stand-in for a mesh in hand: enough of
//! the brushes, over a few hundred points and by the plainest means, for
//! the tools to be tested without the kernels. The brushes themselves are
//! usdRig's.

use crate::sculpt::Sculpt;
use ovrig_types::math::{self, Vec3};
use ovrig_types::{
    Brush, BrushDistance, BrushKind, BrushSample, Error, MeshHit, MeshTopology, PathId, Result,
    SculptChange, SculptHit, SculptInfo, SculptStroke, SculptTarget, Status, SurfaceReach,
};
use std::any::Any;
use std::sync::{Arc, Mutex};

/// The hit a test has put under every ray, shared with the scene.
pub(crate) type Under = Arc<Mutex<Option<MeshHit>>>;

#[derive(Debug, Default)]
struct Stroke {
    brush: Option<Brush>,
    last: Option<Vec3>,
    /// Along the path since the last dab.
    way: f64,
    first: Vec3,
    /// A grab's points and what each feels of it.
    held: Vec<(u32, f32)>,
    /// The most each point has been reached with.
    coat: Vec<f32>,
    before: Vec<f32>,
    dabs: u32,
}

#[derive(Debug)]
pub(crate) struct NullSculpt {
    pub(crate) target: SculptTarget,
    pub(crate) mesh: PathId,
    pub(crate) topology: MeshTopology,
    /// Where the points are, in the mesh's own space.
    pub(crate) places: Vec<f32>,
    pub(crate) at: Vec3,
    /// A weight a point; empty for a target that is the points.
    pub(crate) field: Vec<f32>,
    /// What a point's other influences have on it.
    pub(crate) others: Vec<f32>,
    /// A demo mesh: a ribbon along x, under every ray or none.
    pub(crate) under: Option<Under>,
    pub(crate) ready: bool,
    stroke: Option<Stroke>,
    held: Vec<(u32, [f32; 3])>,
    out: (Vec<u32>, Vec<f32>),
}

fn refused(what: &str) -> Error {
    Error::new(Status::InvalidArgument, what)
}

impl NullSculpt {
    pub(crate) fn new(
        target: SculptTarget,
        mesh: PathId,
        topology: MeshTopology,
        places: Vec<f32>,
        at: Vec3,
    ) -> NullSculpt {
        NullSculpt {
            target,
            mesh,
            topology,
            places,
            at,
            field: Vec::new(),
            others: Vec::new(),
            under: None,
            ready: false,
            stroke: None,
            held: Vec::new(),
            out: Default::default(),
        }
    }

    /// Takes the target as `fresh` has it.
    pub(crate) fn take(&mut self, fresh: NullSculpt) {
        let ready = self.ready;
        *self = fresh;
        self.ready = ready;
    }

    pub(crate) fn stroking(&self) -> bool {
        self.stroke.is_some()
    }

    fn of_points(&self) -> bool {
        matches!(self.target, SculptTarget::Points { .. })
    }

    fn place(&self, i: u32) -> [f32; 3] {
        let at = i as usize * 3;
        [self.places[at], self.places[at + 1], self.places[at + 2]]
    }

    fn world(&self, i: u32) -> Vec3 {
        math::add(self.place(i).map(f64::from), self.at)
    }

    fn faces(&self) -> impl Iterator<Item = &[u32]> {
        let mut from = 0;
        self.topology.counts.iter().map(move |n| {
            let face = &self.topology.indices[from..from + *n as usize];
            from += *n as usize;
            face
        })
    }

    /// Every point within a radius and how far off it is.
    fn near(&self, centre: Vec3, radius: f64) -> Vec<(u32, f32)> {
        (0..(self.places.len() / 3) as u32)
            .filter_map(|i| {
                let p = self.world(i);
                let d = if self.under.is_some() {
                    (p[0] - centre[0]).abs()
                } else {
                    math::length(math::sub(p, centre))
                };
                (d <= radius).then_some((i, d as f32))
            })
            .collect()
    }

    /// What is beside a point along an edge, and its normal.
    fn about(&self, i: u32) -> (Vec<u32>, Vec3) {
        let (mut beside, mut normal) = (Vec::new(), [0.0; 3]);
        for face in self.faces() {
            let n = face.len();
            if let Some(at) = face.iter().position(|c| *c == i) {
                let (next, prev) = (face[(at + 1) % n], face[(at + n - 1) % n]);
                beside.extend([next, prev]);
                let here = self.world(i);
                normal = math::add(
                    normal,
                    math::cross(
                        math::sub(self.world(next), here),
                        math::sub(self.world(prev), here),
                    ),
                );
            }
        }
        (beside, math::normalize(normal))
    }

    fn put(&mut self, i: u32, to: [f32; 3]) {
        self.places[i as usize * 3..][..3].copy_from_slice(&to);
        self.out.0.push(i);
    }

    /// One dab of the brush.
    fn land(&mut self, stroke: &mut Stroke, brush: &Brush, at: Vec3, pressure: f32) {
        stroke.dabs += 1;
        let press = 1.0 - brush.pressure_to_strength + brush.pressure_to_strength * pressure;
        let near: Vec<(u32, f32)> = self
            .near(at, f64::from(brush.radius))
            .into_iter()
            .map(|(i, d)| (i, feels(brush, d / brush.radius) * press))
            .filter(|(_, w)| *w > 0.0)
            .collect();
        if self.of_points() {
            let sign = if brush.invert { -1.0 } else { 1.0 };
            let to: Vec<(u32, [f32; 3])> = near
                .iter()
                .map(|(i, w)| {
                    let p = self.place(*i);
                    let (beside, normal) = self.about(*i);
                    let to = if brush.kind == BrushKind::Inflate {
                        let by = 0.25 * brush.radius * brush.strength * brush.spacing * w * sign;
                        [0, 1, 2].map(|k| p[k] + normal[k] as f32 * by)
                    } else {
                        let n = beside.len().max(1) as f32;
                        let sum = |k: usize| beside.iter().map(|j| self.place(*j)[k]).sum::<f32>();
                        [0, 1, 2].map(|k| p[k] + (sum(k) / n - p[k]) * w * brush.strength)
                    };
                    (*i, to)
                })
                .collect();
            for (i, to) in to {
                self.put(i, to);
            }
            return;
        }
        let before = &stroke.before;
        let (sum, total) = near.iter().fold((0.0, 0.0), |(sum, total), (i, w)| {
            (sum + self.field[*i as usize] * w, total + w)
        });
        for (i, w) in near {
            let at = i as usize;
            let w = w * brush.strength;
            let value = if brush.kind == BrushKind::Average {
                self.field[at] + (sum / total - self.field[at]) * w
            } else {
                if w <= stroke.coat[at] {
                    continue;
                }
                stroke.coat[at] = w;
                match brush.kind {
                    BrushKind::Subtract => before[at] - brush.value * w,
                    BrushKind::Replace => before[at] + (brush.value - before[at]) * w,
                    _ => before[at] + brush.value * w,
                }
            };
            // A point's only influence keeps it whole.
            let sole = brush.normalise && self.others.get(at).is_some_and(|o| *o <= 1e-6);
            self.field[at] = if sole { 1.0 } else { value.clamp(0.0, 1.0) };
            self.out.0.push(i);
        }
    }

    /// Fills in the values of the points in the answer, each once.
    fn answer(&mut self) -> SculptChange<'_> {
        self.out.0.sort_unstable();
        self.out.0.dedup();
        self.out.1.clear();
        for i in &self.out.0 {
            let i = *i as usize;
            if self.field.is_empty() {
                self.out.1.extend(&self.places[i * 3..i * 3 + 3]);
            } else {
                self.out.1.push(self.field[i]);
            }
        }
        SculptChange {
            points: &self.out.0,
            values: &self.out.1,
        }
    }
}

/// What a point so far of the way out feels of a brush.
fn feels(brush: &Brush, far: f32) -> f32 {
    let t = 1.0 - ((far - brush.hardness) / (1.0 - brush.hardness)).clamp(0.0, 1.0);
    let last = brush.curve.len().saturating_sub(1);
    if last == 0 {
        return t * t * (3.0 - 2.0 * t);
    }
    let at = t * last as f32;
    let i = (at as usize).min(last - 1);
    brush.curve[i] + (brush.curve[i + 1] - brush.curve[i]) * (at - i as f32)
}

impl Sculpt for NullSculpt {
    fn target(&self) -> SculptTarget {
        self.target
    }

    fn prepare(&mut self) -> Result<()> {
        self.ready = true;
        Ok(())
    }

    fn info(&self) -> SculptInfo {
        let points = (self.places.len() / 3) as u32;
        let mut bounds = [[f64::INFINITY; 3], [f64::NEG_INFINITY; 3]];
        for p in (0..points).map(|i| self.world(i)) {
            for k in 0..3 {
                bounds[0][k] = bounds[0][k].min(p[k]);
                bounds[1][k] = bounds[1][k].max(p[k]);
            }
        }
        SculptInfo {
            mesh: self.mesh,
            points,
            faces: self.topology.counts.len() as u32,
            deformed: false,
            bounds,
        }
    }

    fn values(&self) -> &[f32] {
        if self.of_points() {
            &self.places
        } else {
            &self.field
        }
    }

    fn cast(&self, origin: Vec3, direction: Vec3) -> Option<SculptHit> {
        if let Some(under) = &self.under {
            let hit = (*under.lock().ok()?)?;
            return (hit.mesh == self.mesh).then_some(SculptHit {
                face: hit.face,
                point: hit.point,
                position: hit.position,
                normal: [0.0; 3],
                distance: hit.distance,
            });
        }
        let direction = math::normalize(direction);
        let mut best: Option<SculptHit> = None;
        for (f, face) in self.faces().enumerate() {
            for k in 2..face.len() {
                let [a, b, c] = [face[0], face[k - 1], face[k]].map(|i| self.world(i));
                let (e1, e2) = (math::sub(b, a), math::sub(c, a));
                let p = math::cross(direction, e2);
                let det = math::dot(e1, p);
                let s = math::sub(origin, a);
                let q = math::cross(s, e1);
                let (u, v) = (math::dot(s, p) / det, math::dot(direction, q) / det);
                let t = math::dot(e2, q) / det;
                let met = det.abs() > 1e-12 && u >= 0.0 && v >= 0.0 && u + v <= 1.0 && t > 0.0;
                if !met || best.is_some_and(|b| b.distance <= t) {
                    continue;
                }
                let position = math::add(origin, math::scaled(direction, t));
                let far = |i: &u32| math::length(math::sub(self.world(*i), position));
                best = Some(SculptHit {
                    face: f as u32,
                    point: face
                        .iter()
                        .copied()
                        .min_by(|a, b| far(a).total_cmp(&far(b)))
                        .unwrap_or_default(),
                    position,
                    normal: math::normalize(math::cross(e1, e2)),
                    distance: t,
                });
            }
        }
        best
    }

    fn reach(
        &mut self,
        position: Vec3,
        _face: u32,
        radius: f64,
        distance: BrushDistance,
    ) -> SurfaceReach {
        // The demo mesh is a ribbon along x: its surface is that line.
        let across = |x: f64| [[x, -0.5, 0.0], [x, 0.5, 0.0]];
        let rim = if self.under.is_some() && distance == BrushDistance::Surface {
            vec![across(position[0] - radius), across(position[0] + radius)]
        } else {
            Vec::new()
        };
        SurfaceReach {
            points: self.near(position, radius),
            rim,
        }
    }

    fn begin(&mut self, brush: &Brush) -> Result<()> {
        let mine = if self.of_points() {
            matches!(
                brush.kind,
                BrushKind::Grab | BrushKind::Inflate | BrushKind::SmoothPoints
            )
        } else {
            matches!(
                brush.kind,
                BrushKind::Add | BrushKind::Subtract | BrushKind::Replace | BrushKind::Average
            )
        };
        if !self.ready || self.stroking() || !mine || brush.radius <= 0.0 {
            return Err(refused("the null scene has no such stroke"));
        }
        self.stroke = Some(Stroke {
            brush: Some(brush.clone()),
            coat: vec![0.0; self.places.len() / 3],
            before: self.values().to_vec(),
            ..Stroke::default()
        });
        Ok(())
    }

    fn dab(&mut self, samples: &[BrushSample]) -> Result<SculptChange<'_>> {
        let mut stroke = self.stroke.take().ok_or_else(|| refused("no stroke"))?;
        let Some(brush) = stroke.brush.clone() else {
            return Err(refused("no stroke"));
        };
        self.out.0.clear();
        for sample in samples {
            let to = sample.position;
            let Some(from) = stroke.last.replace(to) else {
                stroke.first = to;
                if brush.kind == BrushKind::Grab {
                    stroke.held = self
                        .near(to, f64::from(brush.radius))
                        .into_iter()
                        .map(|(i, d)| (i, feels(&brush, d / brush.radius)))
                        .filter(|(_, w)| *w > 0.0)
                        .collect();
                } else {
                    self.land(&mut stroke, &brush, to, sample.pressure);
                }
                continue;
            };
            let by = math::sub(to, from);
            if brush.kind == BrushKind::Grab {
                let by = math::sub(to, stroke.first);
                for (i, w) in stroke.held.clone() {
                    let at = i as usize * 3;
                    let moved = [0, 1, 2]
                        .map(|k| stroke.before[at + k] + (by[k] as f32) * w * brush.strength);
                    self.put(i, moved);
                }
                continue;
            }
            let (length, step) = (
                math::length(by),
                f64::from(brush.spacing) * f64::from(brush.radius),
            );
            let mut along = step - stroke.way;
            while along <= length + 1e-9 {
                let at = math::add(from, math::scaled(by, along / length));
                self.land(&mut stroke, &brush, at, sample.pressure);
                along += step;
            }
            stroke.way = length - (along - step);
        }
        self.stroke = Some(stroke);
        Ok(self.answer())
    }

    fn end(&mut self) -> Result<(SculptStroke, SculptChange<'_>)> {
        let stroke = self.stroke.take().ok_or_else(|| refused("no stroke"))?;
        let parts = if self.of_points() { 3 } else { 1 };
        let mut done = SculptStroke {
            target: self.target,
            point_count: (self.places.len() / 3) as u32,
            points: Vec::new(),
            before: Vec::new(),
            after: Vec::new(),
            normalise: stroke.brush.is_some_and(|b| b.normalise) && !self.others.is_empty(),
            dabs: stroke.dabs,
            seconds: 0.0,
        };
        let now = self.values();
        for (i, (was, is)) in stroke
            .before
            .chunks(parts)
            .zip(now.chunks(parts))
            .enumerate()
        {
            if was != is {
                done.points.push(i as u32);
                done.before.extend(was);
                done.after.extend(is);
            }
        }
        self.out.0.clone_from(&done.points);
        Ok((done, self.answer()))
    }

    fn cancel(&mut self) -> Result<SculptChange<'_>> {
        let stroke = self.stroke.take().ok_or_else(|| refused("no stroke"))?;
        self.out.0 = (0..(self.places.len() / 3) as u32).collect();
        if self.of_points() {
            self.places = stroke.before;
        } else {
            self.field = stroke.before;
        }
        Ok(self.answer())
    }

    fn hold(&mut self, points: &[u32], values: &[f64]) -> Result<SculptChange<'_>> {
        let many = (self.places.len() / 3) as u32;
        if !self.of_points()
            || self.stroking()
            || values.len() != points.len() * 3
            || points.iter().any(|i| *i >= many)
        {
            return Err(refused("no points free to hold"));
        }
        self.out.0.clear();
        for (i, before) in std::mem::take(&mut self.held) {
            self.put(i, before);
        }
        for (i, to) in points.iter().zip(values.as_chunks::<3>().0) {
            self.held.push((*i, self.place(*i)));
            self.put(*i, to.map(|v| v as f32));
        }
        Ok(self.answer())
    }

    fn keep(&mut self) -> Result<()> {
        self.held.clear();
        Ok(())
    }

    fn as_any(&mut self) -> &mut dyn Any {
        self
    }
}
