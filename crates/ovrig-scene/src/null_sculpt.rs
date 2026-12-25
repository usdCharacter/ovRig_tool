//! [`NullScene`](crate::NullScene)'s stand-in for a mesh in hand: enough of
//! the brushes, over a few hundred points and by the plainest means, for
//! the tools to be tested without the kernels. The brushes themselves are
//! usdRig's.

use crate::sculpt::Sculpt;
use ovrig_types::math::{self, Vec3};
use ovrig_types::{
    Brush, BrushDistance, BrushKind, BrushSample, Error, MeshHit, MeshTopology, PathId, Result,
    SculptChange, SculptHit, SculptInfo, SculptMirror, SculptPose, SculptStroke, SculptTarget,
    SkinRows, Status, StrokeRows, SurfaceReach,
};
use std::any::Any;
use std::sync::{Arc, Mutex};

/// The hit a test has put under every ray, shared with the scene.
pub(crate) type Under = Arc<Mutex<Option<MeshHit>>>;

/// The skin an influence is of: rows of `slots`.
#[derive(Clone, Debug, Default)]
pub(crate) struct Table {
    pub(crate) slots: usize,
    /// How many influences the skin has.
    pub(crate) many: u32,
    pub(crate) influences: Vec<i32>,
    pub(crate) weights: Vec<f32>,
}

impl Table {
    fn row(&self, point: usize) -> std::ops::Range<usize> {
        point * self.slots..(point + 1) * self.slots
    }

    fn weight(&self, point: usize, influence: u32) -> f32 {
        self.row(point)
            .filter(|k| self.influences[*k] == influence as i32)
            .map(|k| self.weights[k])
            .sum()
    }

    /// A slot more a point, if one has no room for an influence.
    fn make_room(&mut self, influence: u32) {
        let full = |mut row: std::ops::Range<usize>| {
            !row.any(|k| self.influences[k] == influence as i32 || self.weights[k] <= 0.0)
        };
        let points = self.weights.len() / self.slots.max(1);
        if !(0..points).any(|p| full(self.row(p))) {
            return;
        }
        self.weights = (self.weights.chunks(self.slots))
            .flat_map(|row| row.iter().copied().chain([0.0]))
            .collect();
        self.influences = (self.influences.chunks(self.slots))
            .flat_map(|row| row.iter().copied().chain([0]))
            .collect();
        self.slots += 1;
    }

    /// Gives a point's influence a weight, over the row as it was when the
    /// stroke began.
    fn give(&mut self, was: &Table, point: usize, influence: u32, to: f32, brush: &Brush) {
        let row = self.row(point);
        self.influences[row.clone()].copy_from_slice(&was.influences[row.clone()]);
        self.weights[row.clone()].copy_from_slice(&was.weights[row.clone()]);
        let kept = |influence: i32| brush.locked.contains(&(influence as u32));
        if kept(influence as i32) {
            return;
        }
        let mine = |k: &usize| self.influences[*k] == influence as i32;
        let of_others = |locked: bool| -> f32 {
            (row.clone())
                .filter(|k| !mine(k) && kept(self.influences[*k]) == locked)
                .map(|k| self.weights[k])
                .sum()
        };
        let (left, others) = (1.0 - of_others(true), of_others(false));
        let to = match brush.normalise {
            // With no other to take what it gives up it keeps it.
            true if others <= 1e-6 => left,
            true => to.min(left),
            false => to,
        };
        let slot = row
            .clone()
            .find(mine)
            .or_else(|| row.clone().find(|k| self.weights[*k] <= 0.0));
        for k in row {
            if Some(k) == slot {
                self.influences[k] = influence as i32;
                self.weights[k] = to;
            } else if brush.normalise && others > 1e-6 && !kept(self.influences[k]) {
                self.weights[k] *= (left - to) / others;
            }
        }
    }

    /// The rows of some points.
    fn rows(&self, points: &[u32]) -> (Vec<i32>, Vec<f32>) {
        let cells = || points.iter().flat_map(|p| self.row(*p as usize));
        (
            cells().map(|k| self.influences[k]).collect(),
            cells().map(|k| self.weights[k]).collect(),
        )
    }
}

#[derive(Debug, Default)]
struct Stroke {
    brush: Option<Brush>,
    last: Option<Vec3>,
    /// Along the path since the last dab.
    way: f64,
    time: f64,
    first: Vec3,
    /// A grab's points and what each feels of it.
    held: Vec<(u32, f32)>,
    /// The most each point has been reached with.
    coat: Vec<f32>,
    before: Vec<f32>,
    skin: Table,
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
    /// An influence's skin.
    pub(crate) skin: Option<Table>,
    /// A demo mesh: a ribbon along x, under every ray or none.
    pub(crate) under: Option<Under>,
    /// A shape: its weight, the mesh without it, and the time and the
    /// overrides it was opened in.
    pub(crate) weight: Option<f32>,
    pub(crate) base: Vec<f32>,
    pub(crate) pose: (f64, Vec<(PathId, Vec<f64>)>),
    pub(crate) ready: bool,
    /// How long preparing it takes.
    pub(crate) slow: std::time::Duration,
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
            skin: None,
            under: None,
            weight: None,
            base: Vec::new(),
            pose: Default::default(),
            ready: false,
            slow: Default::default(),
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

    /// Reads the influence's weights out of the skin.
    pub(crate) fn take_influence(&mut self) {
        if let (Some(skin), SculptTarget::Influence { influence, .. }) =
            (&mut self.skin, self.target)
        {
            skin.make_room(influence);
            self.field = (0..self.places.len() / 3)
                .map(|p| skin.weight(p, influence))
                .collect();
        }
    }

    pub(crate) fn stroking(&self) -> bool {
        self.stroke.is_some()
    }

    fn of_points(&self) -> bool {
        matches!(
            self.target,
            SculptTarget::Points { .. } | SculptTarget::Shape { .. }
        )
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
            // Of a pass, which by time is a quarter second.
            let share = match brush.dabs_per_second {
                a_second if a_second > 0.0 => (4.0 / a_second).min(1.0),
                _ => brush.spacing,
            };
            let to: Vec<(u32, [f32; 3])> = near
                .iter()
                .map(|(i, w)| {
                    let p = self.place(*i);
                    let (beside, normal) = self.about(*i);
                    let to = if brush.kind == BrushKind::Inflate {
                        let by = 0.25 * brush.radius * brush.strength * share * w * sign;
                        [0, 1, 2].map(|k| p[k] + normal[k] as f32 * by)
                    } else if brush.kind == BrushKind::EraseDelta {
                        let base = &self.base[*i as usize * 3..][..3];
                        [0, 1, 2].map(|k| p[k] + (base[k] - p[k]) * w * brush.strength)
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
        let mine = match self.target {
            SculptTarget::Influence { influence, .. } => influence,
            _ => 0,
        };
        self.weigh(stroke, brush, &near, mine);
        if brush.mirror.is_some() {
            let last = (self.places.len() / 3) as u32 - 1;
            let across: Vec<(u32, f32)> = near.iter().map(|(i, w)| (last - i, *w)).collect();
            let theirs = self.skin.as_ref().map_or(0, |skin| skin.many - 1 - mine);
            self.weigh(stroke, brush, &across, theirs);
        }
    }

    /// One dab on the weights of some points, or on one influence's.
    fn weigh(&mut self, stroke: &mut Stroke, brush: &Brush, near: &[(u32, f32)], influence: u32) {
        let now = |of: &NullSculpt, i: usize| match &of.skin {
            Some(skin) => skin.weight(i, influence),
            None => of.field[i],
        };
        let (sum, total) = near.iter().fold((0.0, 0.0), |(sum, total), (i, w)| {
            (sum + now(self, *i as usize) * w, total + w)
        });
        for (i, w) in near {
            let at = *i as usize;
            let w = w * brush.strength;
            let value = if brush.kind == BrushKind::Average {
                let is = now(self, at);
                is + (sum / total - is) * w
            } else {
                if w <= stroke.coat[at] {
                    continue;
                }
                stroke.coat[at] = w;
                let was = match self.skin {
                    Some(_) => stroke.skin.weight(at, influence),
                    None => stroke.before[at],
                };
                match brush.kind {
                    BrushKind::Subtract => was - brush.value * w,
                    BrushKind::Replace => was + (brush.value - was) * w,
                    _ => was + brush.value * w,
                }
            };
            let value = value.clamp(0.0, 1.0);
            self.field[at] = match (&mut self.skin, self.target) {
                (
                    Some(skin),
                    SculptTarget::Influence {
                        influence: mine, ..
                    },
                ) => {
                    skin.give(&stroke.skin, at, influence, value, brush);
                    skin.weight(at, mine)
                }
                _ => value,
            };
            self.out.0.push(*i);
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
        std::thread::sleep(self.slow);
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

    fn pose(&self) -> Option<SculptPose> {
        let on = self.weight.filter(|weight| *weight > 0.0);
        on.map(|effect| SculptPose {
            effect,
            ..SculptPose::default()
        })
    }

    fn unposed(&self) -> Option<&str> {
        let off = self.weight.is_some_and(|weight| weight <= 0.0);
        off.then_some("the shape is off in this pose")
    }

    fn values(&self) -> &[f32] {
        if self.of_points() {
            &self.places
        } else {
            &self.field
        }
    }

    fn skin(&self) -> Option<SkinRows<'_>> {
        self.skin.as_ref().map(|skin| SkinRows {
            slots: skin.slots as u32,
            influences: &skin.influences,
            weights: &skin.weights,
        })
    }

    fn aim(&mut self, influence: u32) -> Result<()> {
        if !self.ready || self.stroking() {
            return Err(refused("not between strokes"));
        }
        let SculptTarget::Influence { influence: on, .. } = &mut self.target else {
            return Err(refused("it is of no skin"));
        };
        if !(self.skin.as_ref()).is_some_and(|skin| influence < skin.many) {
            return Err(Error::new(Status::NotFound, "no such influence"));
        }
        *on = influence;
        self.take_influence();
        Ok(())
    }

    /// The demo's weighted points stand in a row along x, its influences in
    /// order along them, and its other meshes are not symmetric.
    fn mirrored(&mut self, axis: u32) -> Result<SculptMirror> {
        if !self.ready {
            return Err(refused("not ready"));
        }
        if self.of_points() || axis != 0 {
            return Err(Error::new(
                Status::Unavailable,
                format!(
                    "the mesh is not symmetric across {}",
                    ["x", "y", "z"][axis.min(2) as usize]
                ),
            ));
        }
        Ok(SculptMirror {
            paired: (self.places.len() / 3) as u32,
            influence: match (&self.skin, self.target) {
                (Some(skin), SculptTarget::Influence { influence, .. }) => {
                    Some(skin.many - 1 - influence)
                }
                _ => None,
            },
            ..SculptMirror::default()
        })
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
            ) || brush.kind == BrushKind::EraseDelta && !self.base.is_empty()
        } else {
            matches!(
                brush.kind,
                BrushKind::Add | BrushKind::Subtract | BrushKind::Replace | BrushKind::Average
            )
        };
        let locked = |i: u32| !brush.normalise && brush.locked.contains(&i);
        if matches!(self.target, SculptTarget::Influence { influence, .. } if locked(influence)) {
            return Err(refused("the influence is locked"));
        }
        if !self.ready || self.stroking() || !mine || brush.radius <= 0.0 {
            return Err(refused("the null scene has no such stroke"));
        }
        if let Some(axis) = brush.mirror {
            let theirs = self.mirrored(axis)?.influence;
            if let (Some(skin), Some(theirs)) = (&mut self.skin, theirs) {
                skin.make_room(theirs);
            }
        }
        self.stroke = Some(Stroke {
            brush: Some(brush.clone()),
            coat: vec![0.0; self.places.len() / 3],
            before: self.values().to_vec(),
            skin: self.skin.clone().unwrap_or_default(),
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
                stroke.time = sample.time;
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
            let passed = sample.time - std::mem::replace(&mut stroke.time, sample.time);
            let (length, step) = match f64::from(brush.dabs_per_second) {
                a_second if a_second > 0.0 => (passed, 1.0 / a_second),
                _ => (
                    math::length(by),
                    f64::from(brush.spacing) * f64::from(brush.radius),
                ),
            };
            let mut along = step - stroke.way;
            while length > 0.0 && along <= length + 1e-9 {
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
        let brush = stroke
            .brush
            .unwrap_or_else(|| Brush::new(BrushKind::Add, 0.0));
        let normalise = brush.normalise && self.skin.is_some();
        let mut done = SculptStroke {
            target: self.target,
            point_count: (self.places.len() / 3) as u32,
            points: Vec::new(),
            before: Vec::new(),
            after: Vec::new(),
            normalise,
            rows: None,
            dabs: stroke.dabs,
            seconds: 0.0,
            pose: 0,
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
        done.rows = (self.skin.as_ref().filter(|_| normalise)).map(|skin| StrokeRows {
            slots: skin.slots as u32,
            before: stroke.skin.rows(&done.points),
            after: skin.rows(&done.points),
            locked: brush.locked,
        });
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
            if let Some(skin) = &mut self.skin {
                *skin = stroke.skin;
            }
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
