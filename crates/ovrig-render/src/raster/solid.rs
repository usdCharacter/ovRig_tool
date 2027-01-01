//! Meshes on the CPU: what the null renderer shows of a stage.
//!
//! A build with no GPU backend still has to show what a hand is moving, so
//! the null renderer is given the stage's meshes ([`Solid`]) and draws them
//! here with a depth buffer, smooth normals and three lights fixed to the
//! camera. It is a stand-in to work by: of a material it has the base colour
//! and the opacity ([`Skin`]), there are no shadows, and nothing
//! uses it where a GPU backend draws the stage itself.

use super::{Image, Projector};
use crate::crew;
use ovrig_types::{Camera, Level, MapSource, Picture, Wrap};
use std::ops::Range;
use std::sync::{Arc, OnceLock};

/// Triangles past this many are drawn with one sample a pixel, not four.
const FINE: usize = 400_000;

/// A mesh for a renderer that has no stage of its own to draw it from. Its
/// parts are shared, so handing the same mesh over again costs nothing.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Solid {
    /// World points, xyz after xyz.
    pub points: Arc<Vec<f32>>,
    /// The points of each triangle.
    pub triangles: Arc<Vec<[u32; 3]>>,
    /// A linear colour, or one a point.
    pub colours: Arc<Vec<[f32; 3]>>,
    /// The materials it is drawn with, over `colours`.
    pub skin: Option<Arc<Skin>>,
    /// The eye that the triangles of an eye's material are painted as.
    pub eye: Option<Eye>,
}

/// An iris and a pupil on an eyeball, worked out where a sample is and not at
/// the points: their edges are as fine on a coarse ball as on a dense one, and
/// turning the eye changes this and no colour. Sizes are in the eye's own
/// space, where the ball is the unit sphere and looks along +Z.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Eye {
    /// From the world into that space: the three columns of a row-vector
    /// matrix, each with its translation last.
    pub from_world: [[f32; 4]; 3],
    /// Half the iris's width and height.
    pub iris: [f32; 2],
    /// Half the pupil's.
    pub pupil: [f32; 2],
    /// The pupil's middle, from the iris's.
    pub pupil_at: [f32; 2],
}

/// The parts of an eye, linear: its material names no colours.
const WHITE: V3 = [0.78, 0.75, 0.71];
const IRIS: V3 = [0.10, 0.15, 0.11];
const IRIS_INNER: V3 = [0.24, 0.15, 0.06];
const PUPIL: V3 = [0.004; 3];

impl Eye {
    /// The colour of a place in the world.
    fn colour(&self, p: V3) -> V3 {
        let [x, y, z] = self
            .from_world
            .map(|c| p[0] * c[0] + p[1] * c[1] + p[2] * c[2] + c[3]);
        if z <= 0.0 {
            return WHITE;
        }
        let iris = self.iris.map(|v| v.max(1e-4));
        let out = (x / iris[0]).hypot(y / iris[1]);
        let on = 1.0 - ramp(0.95, 1.05, out);
        if on <= 0.0 {
            return WHITE;
        }
        // The pupil keeps inside the iris, wherever it is asked to be.
        let pupil = [0, 1].map(|k| self.pupil[k].clamp(1e-4, 0.95 * iris[k]));
        let room = 1.0 - (pupil[0] / iris[0]).max(pupil[1] / iris[1]);
        let away = (self.pupil_at[0] / iris[0]).hypot(self.pupil_at[1] / iris[1]);
        let keep = if away > room { room / away } else { 1.0 };
        let [px, py] = self.pupil_at.map(|v| v * keep);
        let from = ((x - px) / pupil[0]).hypot((y - py) / pupil[1]);
        let edge = 1.0 / (pupil[0] / iris[0]).max(pupil[1] / iris[1]);
        let blend = |a: V3, b: V3, t: f32| [0, 1, 2].map(|k| a[k] + (b[k] - a[k]) * t);
        let ring = blend(IRIS_INNER, IRIS, ramp(1.0, 1.0 + 0.5 * (edge - 1.0), from));
        let rim = 1.0 - 0.6 * ramp(0.75, 1.0, out);
        let iris = blend(PUPIL, ring.map(|v| v * rim), ramp(0.9, 1.1, from));
        blend(WHITE, iris, on)
    }
}

/// 0 up to `from`, 1 past `to` and smooth between.
fn ramp(from: f32, to: f32, v: f32) -> f32 {
    let t = ((v - from) / (to - from).max(1e-6)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// What a renderer draws of a material. A picture that has been read takes the
/// place of the number beside it.
#[derive(Clone, Debug, PartialEq)]
pub struct Paint {
    /// Its base colour, linear; `None` for the mesh's own colours.
    pub colour: Option<[f32; 3]>,
    /// 1 for a surface nothing is seen through.
    pub opacity: f32,
    /// It is an eye's: its triangles are painted as the mesh's [`Eye`].
    pub eye: bool,
    /// An opacity of a picture under this is 0 and any other 1, when it is
    /// over 0.
    pub threshold: f32,
    /// 0 for a mirror, 1 for chalk. The CPU picture has one gloss for all.
    pub roughness: f32,
    /// 1 for bare metal, which the CPU picture does not tell from the rest.
    pub metallic: f32,
    /// The base colour's picture.
    pub colour_map: Option<Map>,
    /// The opacity's.
    pub opacity_map: Option<Map>,
    /// The roughness's.
    pub roughness_map: Option<Map>,
    /// The metal's.
    pub metallic_map: Option<Map>,
}

impl Default for Paint {
    /// The mesh's own colours.
    fn default() -> Paint {
        Paint {
            colour: None,
            opacity: 1.0,
            eye: false,
            threshold: 0.0,
            roughness: 0.5,
            metallic: 0.0,
            colour_map: None,
            opacity_map: None,
            roughness_map: None,
            metallic_map: None,
        }
    }
}

/// A picture on a surface, and how it is read there.
#[derive(Clone, Debug)]
pub struct Map {
    /// The picture, shared by all that show it.
    pub picture: Arc<Picture>,
    /// How it is read.
    pub how: MapSource,
}

impl PartialEq for Map {
    /// The same picture is the same allocation: its texels are not compared.
    fn eq(&self, other: &Map) -> bool {
        Arc::ptr_eq(&self.picture, &other.picture) && self.how == other.how
    }
}

/// What a byte of sRGB is in light.
fn linear() -> &'static [f32; 256] {
    static LINEAR: OnceLock<[f32; 256]> = OnceLock::new();
    LINEAR.get_or_init(|| {
        std::array::from_fn(|i| {
            let v = i as f32 / 255.0;
            match v <= 0.04045 {
                true => v / 12.92,
                false => ((v + 0.055) / 1.055).powf(2.4),
            }
        })
    })
}

/// A picture as one triangle has it: the size that is read, and the way from
/// the triangle's coordinates to its texels.
struct Reader<'a> {
    level: &'a Level,
    how: &'a MapSource,
    srgb: bool,
    /// Only the texel nearest is read.
    quick: bool,
    place: [f32; 6],
}

impl Map {
    /// For a triangle that covers `area` of the picture, in shares of the
    /// whole, and `samples` of the screen. A `quick` one is for a picture
    /// that is on its way to being another: a texel and no blend of four.
    fn reader(&self, area: f32, samples: f32, quick: bool) -> Reader<'_> {
        let levels = &self.picture.levels;
        let [a, b, c, d, e, f] = self.how.place;
        let texels = area.abs() * (levels[0].width * levels[0].height) as f32;
        let mut each = texels * (a * e - b * d).abs() / samples.abs().max(1e-6);
        // Half the sides is a quarter of the texels; the nearer size is read.
        let mut at = 0;
        while each > 2.0 && at + 1 < levels.len() {
            each *= 0.25;
            at += 1;
        }
        let level = &levels[at];
        let (w, h) = (level.width as f32, level.height as f32);
        Reader {
            level,
            how: &self.how,
            srgb: self.picture.srgb,
            quick,
            // The first row is the top one, and t goes up.
            place: [
                a * w,
                b * w,
                c * w - 0.5,
                -d * h,
                -e * h,
                (1.0 - f) * h - 0.5,
            ],
        }
    }

    /// Whether it is 1 everywhere as an opacity.
    fn is_whole(&self) -> bool {
        let part = usize::from(self.how.channel.unwrap_or(3).min(3));
        let outside = |k: usize| self.how.wrap[k] == Wrap::Nothing;
        part == 3
            && self.picture.opaque
            && self.how.scale[3] == 1.0
            && self.how.bias[3] == 0.0
            && !outside(0)
            && !outside(1)
    }
}

impl Reader<'_> {
    /// The place of a texel in the level, by its column or row.
    fn place(at: i64, size: usize, wrap: Wrap) -> Option<usize> {
        // Nearly all are inside, where nothing is to be done.
        if (0..size as i64).contains(&at) {
            return Some(at as usize);
        }
        let size = size as i64;
        let at = match wrap {
            Wrap::Nothing => return None,
            Wrap::Edge => at.clamp(0, size - 1),
            Wrap::Again => at.rem_euclid(size),
            Wrap::Mirrored => {
                let at = at.rem_euclid(size * 2);
                at.min(size * 2 - 1 - at)
            }
        };
        Some(at as usize)
    }

    /// The texel at some coordinates, with the whole share.
    fn nearest(&self, [s, t]: [f32; 2]) -> [([u8; 4], f32); 1] {
        let [a, b, c, d, e, f] = self.place;
        let (x, y) = (s * a + t * b + c + 0.5, s * d + t * e + f + 0.5);
        if !(x.abs() < 1e9 && y.abs() < 1e9) {
            return [([0; 4], 0.0)];
        }
        let x = Self::place(x.floor() as i64, self.level.width, self.how.wrap[0]);
        let y = Self::place(y.floor() as i64, self.level.height, self.how.wrap[1]);
        match (x, y) {
            (Some(x), Some(y)) => [(self.level.texels[y * self.level.width + x], 1.0)],
            _ => [([0; 4], 0.0)],
        }
    }

    /// The four texels about some coordinates, each with its share.
    fn around(&self, [s, t]: [f32; 2]) -> [([u8; 4], f32); 4] {
        let [a, b, c, d, e, f] = self.place;
        let (x, y) = (s * a + t * b + c, s * d + t * e + f);
        if !(x.abs() < 1e9 && y.abs() < 1e9) {
            return [([0; 4], 0.0); 4];
        }
        let (left, top) = (x.floor(), y.floor());
        let (across, down) = (x - left, y - top);
        let columns =
            [0, 1].map(|i| Self::place(left as i64 + i, self.level.width, self.how.wrap[0]));
        let rows = [0, 1].map(|i| Self::place(top as i64 + i, self.level.height, self.how.wrap[1]));
        let texel = |i: usize, j: usize, share: f32| match (columns[i], rows[j]) {
            (Some(x), Some(y)) => (self.level.texels[y * self.level.width + x], share),
            _ => ([0; 4], 0.0),
        };
        [
            texel(0, 0, (1.0 - across) * (1.0 - down)),
            texel(1, 0, across * (1.0 - down)),
            texel(0, 1, (1.0 - across) * down),
            texel(1, 1, across * down),
        ]
    }

    /// One part of what is there, colours linear.
    fn part(&self, around: &[([u8; 4], f32)], k: usize) -> f32 {
        let sum: f32 = match self.srgb && k < 3 {
            true => {
                let light = linear();
                around
                    .iter()
                    .map(|(texel, share)| light[usize::from(texel[k])] * share)
                    .sum()
            }
            false => {
                let parts = around
                    .iter()
                    .map(|(texel, share)| f32::from(texel[k]) * share);
                parts.sum::<f32>() * (1.0 / 255.0)
            }
        };
        sum * self.how.scale[k] + self.how.bias[k]
    }

    /// An opacity of it.
    fn opacity(&self, st: [f32; 2]) -> f32 {
        let part = usize::from(self.how.channel.unwrap_or(3).min(3));
        match self.quick {
            true => self.part(&self.nearest(st), part),
            false => self.part(&self.around(st), part),
        }
    }

    /// A colour of it.
    fn colour(&self, st: [f32; 2]) -> V3 {
        let of = |around: &[([u8; 4], f32)]| match self.how.channel {
            Some(channel) => [self.part(around, usize::from(channel.min(3))); 3],
            None => [0, 1, 2].map(|k| self.part(around, k)),
        };
        match self.quick {
            true => of(&self.nearest(st)),
            false => of(&self.around(st)),
        }
    }
}

/// The materials of a mesh's triangles. It is made when a material or what
/// it is bound to changes, not for a frame or a stroke.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Skin {
    /// The materials.
    pub materials: Vec<Paint>,
    /// Which of them each triangle has, past the last for none of them;
    /// empty when all have the first.
    pub of: Arc<Vec<u32>>,
    /// Where the corners of each triangle are on the pictures; empty without
    /// any.
    pub st: Arc<Vec<[[f32; 2]; 3]>>,
}

impl Skin {
    /// The corners of a triangle on a picture.
    fn on(&self, triangle: u32) -> Option<&[[f32; 2]; 3]> {
        self.st.get(triangle as usize)
    }

    /// The material of a triangle.
    pub fn paint(&self, triangle: u32) -> Option<&Paint> {
        let at = match self.of.is_empty() {
            true => 0,
            false => *self.of.get(triangle as usize)?,
        };
        self.materials.get(at as usize)
    }
}

/// Whether a surface of this opacity is in a sample. Four samples in a
/// square take a quarter each, so a surface is seen through as much as it is
/// clear, whatever is drawn first; a clear one leaves none.
fn holds(opacity: f32, x: usize, y: usize) -> bool {
    const RANKS: [[f32; 2]; 2] = [[0.125, 0.625], [0.875, 0.375]];
    opacity >= RANKS[y % 2][x % 2]
}

/// The meshes a frame draws, with the normals of each kept until its
/// points move.
#[derive(Clone, Debug, Default)]
pub struct Solids {
    kept: Vec<(Solid, Vec<[f32; 3]>)>,
    /// The triangles about each point of the mesh last bent.
    about: Option<(Arc<Vec<[u32; 3]>>, About)>,
    once: Once,
    changes: u64,
    changed: Changed,
    /// What a sharper picture than the last can be drawn from.
    sight: Option<Sight>,
}

/// What is not as the meshes were last drawn.
#[derive(Clone, Debug, Default)]
struct Changed {
    /// A mesh is another, or more of one moved than is worth telling apart.
    whole: bool,
    /// Otherwise, the corners of every triangle that looks different, where
    /// they were and where they are.
    corners: Vec<V3>,
}

/// Past this many corners a frame is drawn whole.
const MANY: usize = 60_000;

impl Changed {
    /// Notes `points` of a mesh.
    fn note(&mut self, places: &[f32], points: &[u32]) {
        if self.whole || self.corners.len() + points.len() > MANY {
            self.whole = true;
            self.corners.clear();
            return;
        }
        self.corners
            .extend(points.iter().map(|i| point(places, *i)));
    }
}

/// Numbers told each once and in rising order, at the cost of those told
/// and not of how many there could be: a wide brush tells half a million,
/// most of them several times over.
#[derive(Clone, Debug, Default)]
struct Once {
    /// A bit a number, all clear between two tellings.
    bits: Vec<u64>,
    /// The words of `bits` that have one set.
    words: Vec<u32>,
}

impl Once {
    /// `some`, all below `count`, each once and in rising order.
    fn tell(&mut self, count: usize, some: impl Iterator<Item = u32>) -> Vec<u32> {
        if self.bits.len() < count.div_ceil(64) {
            self.bits.resize(count.div_ceil(64), 0);
        }
        let mut told = 0;
        for i in some {
            let word = &mut self.bits[i as usize / 64];
            if *word == 0 {
                self.words.push(i / 64);
            }
            let bit = 1u64 << (i % 64);
            told += usize::from(*word & bit == 0);
            *word |= bit;
        }
        self.words.sort_unstable();
        let mut out = Vec::with_capacity(told);
        for at in self.words.drain(..) {
            let mut word = std::mem::take(&mut self.bits[at as usize]);
            while word != 0 {
                out.push(at * 64 + word.trailing_zeros());
                word &= word - 1;
            }
        }
        out
    }
}

/// The triangles about each point, one point's after another's.
#[derive(Clone, Debug)]
struct About {
    starts: Vec<u32>,
    triangles: Vec<u32>,
}

impl About {
    fn new(triangles: &[[u32; 3]], points: usize) -> About {
        let mut starts = vec![0u32; points + 1];
        for i in triangles.iter().flatten() {
            starts[*i as usize + 1] += 1;
        }
        for i in 0..points {
            starts[i + 1] += starts[i];
        }
        let mut next = starts.clone();
        let mut about = vec![0; triangles.len() * 3];
        for (t, corners) in triangles.iter().enumerate() {
            for i in corners {
                let slot = &mut next[*i as usize];
                about[*slot as usize] = t as u32;
                *slot += 1;
            }
        }
        About {
            starts,
            triangles: about,
        }
    }

    fn of(&self, point: u32) -> &[u32] {
        let at = point as usize;
        &self.triangles[self.starts[at] as usize..self.starts[at + 1] as usize]
    }

    /// The triangles about some points, each once.
    fn all(&self, points: &[u32], once: &mut Once) -> Vec<u32> {
        let count = self.triangles.len() / 3;
        once.tell(count, points.iter().flat_map(|i| self.of(*i)).copied())
    }

    /// [`About::all`] of a mesh, worked out when the mesh is another.
    fn kept<'a>(
        kept: &'a mut Option<(Arc<Vec<[u32; 3]>>, About)>,
        triangles: &Arc<Vec<[u32; 3]>>,
        points: usize,
    ) -> &'a About {
        if !matches!(kept, Some((of, _)) if Arc::ptr_eq(of, triangles)) {
            *kept = None;
        }
        &kept
            .get_or_insert_with(|| (triangles.clone(), About::new(triangles, points)))
            .1
    }
}

/// The corners of some triangles, each once, of a mesh of `count` points.
fn corners(triangles: &[[u32; 3]], some: &[u32], count: usize, once: &mut Once) -> Vec<u32> {
    once.tell(count, some.iter().flat_map(|t| triangles[*t as usize]))
}

type V3 = [f32; 3];

fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn dot(a: V3, b: V3) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn unit(a: V3) -> V3 {
    let l = dot(a, a).sqrt().max(1e-20);
    [a[0] / l, a[1] / l, a[2] / l]
}

fn cross(a: V3, b: V3) -> V3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn point(points: &[f32], i: u32) -> V3 {
    let at = i as usize * 3;
    [points[at], points[at + 1], points[at + 2]]
}

/// Each point's normal, its faces weighed by their size.
fn normals(solid: &Solid) -> Vec<V3> {
    let mut out = vec![[0.0f32; 3]; solid.points.len() / 3];
    for t in solid.triangles.iter() {
        let [a, b, c] = t.map(|i| point(&solid.points, i));
        let n = cross(sub(b, a), sub(c, a));
        for i in t {
            let sum = &mut out[*i as usize];
            for k in 0..3 {
                sum[k] += n[k];
            }
        }
    }
    out
}

/// Brings the normals of `before` up to `solid`, the same faces with some
/// of their points moved: a brush moves a few of a great many, and only the
/// faces about those have anything to add up again.
fn renewed(before: &Solid, mut normals: Vec<V3>, solid: &Solid) -> Vec<V3> {
    let (old, new) = (&before.points[..], &solid.points[..]);
    let moved: Vec<bool> = old
        .as_chunks::<3>()
        .0
        .iter()
        .zip(new.as_chunks::<3>().0.iter())
        .map(|(a, b)| a != b)
        .collect();
    for t in solid.triangles.iter() {
        if !t.iter().any(|i| moved[*i as usize]) {
            continue;
        }
        let face = |points: &[f32]| {
            let [a, b, c] = t.map(|i| point(points, i));
            cross(sub(b, a), sub(c, a))
        };
        let by = sub(face(new), face(old));
        for i in t {
            let sum = &mut normals[*i as usize];
            for k in 0..3 {
                sum[k] += by[k];
            }
        }
    }
    normals
}

impl Solids {
    /// Takes the frame's meshes. A triangle that names a point its mesh
    /// lacks is left out.
    pub fn set(&mut self, solids: &[Solid]) {
        let still = self.kept.len() == solids.len()
            && self.kept.iter().zip(solids).all(|((old, _), new)| {
                Arc::ptr_eq(&old.points, &new.points)
                    && Arc::ptr_eq(&old.triangles, &new.triangles)
                    && Arc::ptr_eq(&old.colours, &new.colours)
                    && old.eye == new.eye
                    && match (&old.skin, &new.skin) {
                        (Some(old), Some(new)) => Arc::ptr_eq(old, new),
                        (old, new) => old.is_none() && new.is_none(),
                    }
            });
        if still {
            return;
        }
        self.changes += 1;
        self.changed.whole = true;
        let mut before = std::mem::take(&mut self.kept);
        for solid in solids {
            let same = before.iter().position(|(old, _)| {
                Arc::ptr_eq(&old.points, &solid.points)
                    && Arc::ptr_eq(&old.triangles, &solid.triangles)
            });
            let bent = before.iter().position(|(old, _)| {
                Arc::ptr_eq(&old.triangles, &solid.triangles)
                    && old.points.len() == solid.points.len()
            });
            let entry = match (same, bent) {
                (Some(i), _) => (solid.clone(), before.swap_remove(i).1),
                (None, Some(i)) => {
                    let (old, normals) = before.swap_remove(i);
                    let normals = renewed(&old, normals, solid);
                    (solid.clone(), normals)
                }
                (None, None) => {
                    let count = (solid.points.len() / 3) as u32;
                    let mut solid = solid.clone();
                    if solid.triangles.iter().flatten().any(|i| *i >= count) {
                        let whole = |t: &[u32; 3]| t.iter().all(|i| *i < count);
                        let all = solid.triangles.clone();
                        if let Some(skin) = solid.skin.as_mut().filter(|s| !s.of.is_empty()) {
                            let kept = all.iter().zip(skin.of.iter());
                            let of = kept.filter(|(t, _)| whole(t)).map(|(_, of)| *of);
                            let of = Arc::new(of.collect());
                            let skin = Arc::make_mut(skin);
                            skin.of = of;
                        }
                        if let Some(skin) = solid.skin.as_mut().filter(|s| !s.st.is_empty()) {
                            let kept = all.iter().zip(skin.st.iter());
                            let st = kept.filter(|(t, _)| whole(t)).map(|(_, st)| *st);
                            let st = Arc::new(st.collect());
                            Arc::make_mut(skin).st = st;
                        }
                        solid.triangles =
                            Arc::new(all.iter().copied().filter(|t| whole(t)).collect());
                    }
                    let normals = normals(&solid);
                    (solid, normals)
                }
            };
            self.kept.push(entry);
        }
    }

    /// Moves some points of a mesh, at the cost of the faces about them.
    /// Returns false for a mesh or a point there is none of.
    pub fn bend(&mut self, index: usize, points: &[u32], to: &[V3]) -> bool {
        let Some((solid, normals)) = self.kept.get_mut(index) else {
            return false;
        };
        let count = normals.len();
        if points.len() != to.len() || points.iter().any(|i| *i as usize >= count) {
            return false;
        }
        let about = About::kept(&mut self.about, &solid.triangles, count);
        let once = &mut self.once;
        let due = about.all(points, once);
        let places = Arc::make_mut(&mut solid.points);
        self.changed.note(places, points);
        // A moved point turns the normals of its neighbours, and so shades
        // the triangles about those. A frame that is drawn whole anyway
        // does not ask which they are.
        let looks = match self.changed.whole {
            true => Vec::new(),
            false => {
                let near = corners(&solid.triangles, &due, count, once);
                let turned = about.all(&near, once);
                corners(&solid.triangles, &turned, count, once)
            }
        };
        let mut add = |places: &[f32], sign: f32| {
            for t in &due {
                let t = solid.triangles[*t as usize];
                let [a, b, c] = t.map(|i| point(places, i));
                let n = cross(sub(b, a), sub(c, a));
                for i in t {
                    for (sum, n) in normals[i as usize].iter_mut().zip(n) {
                        *sum += n * sign;
                    }
                }
            }
        };
        add(places, -1.0);
        for (i, to) in points.iter().zip(to) {
            places[*i as usize * 3..][..3].copy_from_slice(to);
        }
        add(places, 1.0);
        self.changed.note(places, &looks);
        self.changes += 1;
        true
    }

    /// Colours some points of a mesh that has a colour a point. Returns false
    /// for a mesh that has not, or a point there is none of.
    pub fn tint(&mut self, index: usize, points: &[u32], to: &[V3]) -> bool {
        let Some((solid, normals)) = self.kept.get_mut(index) else {
            return false;
        };
        let count = normals.len();
        if solid.colours.len() != count
            || points.len() != to.len()
            || points.iter().any(|i| *i as usize >= count)
        {
            return false;
        }
        let colours = Arc::make_mut(&mut solid.colours);
        for (i, to) in points.iter().zip(to) {
            colours[*i as usize] = *to;
        }
        let about = About::kept(&mut self.about, &solid.triangles, count);
        let once = &mut self.once;
        let looks = corners(&solid.triangles, &about.all(points, once), count, once);
        self.changed.note(&solid.points, &looks);
        self.changes += 1;
        true
    }

    /// The meshes, as last handed over and changed since.
    pub fn meshes(&self) -> impl Iterator<Item = &Solid> {
        self.kept.iter().map(|(solid, _)| solid)
    }

    /// How many times the meshes have been other than the frame before's.
    /// A picture drawn at this count, of the same view, is still right.
    pub fn changes(&self) -> u64 {
        self.changes
    }

    /// The world points of each mesh.
    pub fn points(&self) -> Vec<Arc<Vec<f32>>> {
        self.kept
            .iter()
            .map(|(solid, _)| solid.points.clone())
            .collect()
    }

    /// Whether there is nothing to draw.
    pub fn is_empty(&self) -> bool {
        self.kept.is_empty()
    }

    /// Brings `image` up to the meshes: over `ground`, the picture without
    /// them. An image that already has them, as last drawn by this through
    /// the same camera, is drawn again only where they have changed; one
    /// that has not is said to be `anew`.
    pub fn renew(&mut self, image: &mut Image, ground: &Image, camera: &Camera, anew: bool) {
        let changed = std::mem::take(&mut self.changed);
        self.sight = None;
        if anew || changed.whole || (image.width, image.height) != (ground.width, ground.height) {
            image.clone_from(ground);
            self.sight = self.draw_in(image, camera, None, self.pictured());
            return;
        }
        let Some((columns, rows)) = span(&changed.corners, camera, image) else {
            return;
        };
        let across = image.width as usize;
        for y in rows.clone() {
            let row = y * across + columns.start..y * across + columns.end;
            image.pixels[row.clone()].copy_from_slice(&ground.pixels[row]);
        }
        let only = Some((columns, rows));
        self.sight = self.draw_in(image, camera, only, self.pictured());
    }

    /// Whether a picture is on any of the meshes. Then [`Solids::renew`]
    /// reads them quickly, a texel at a sample, and leaves what
    /// [`Solids::take_sight`] gives.
    pub fn pictured(&self) -> bool {
        self.kept.iter().any(|(solid, _)| {
            let paints = solid.skin.iter().flat_map(|skin| &skin.materials);
            let mut maps = paints.map(|paint| (&paint.colour_map, &paint.opacity_map));
            maps.any(|(colour, opacity)| colour.is_some() || opacity.is_some())
        })
    }

    /// The meshes as [`Solids::renew`] last drew them, to be drawn again with
    /// their pictures read well. None when there is nothing to better.
    pub(crate) fn take_sight(&mut self) -> Option<Sight> {
        self.sight.take()
    }

    /// Draws the meshes over what the image holds.
    pub fn draw(&self, image: &mut Image, camera: &Camera) {
        self.draw_in(image, camera, None, false);
    }

    /// Draws the meshes, or what of them is in some columns and rows. When it
    /// was `quick` it returns what the whole can be drawn well from.
    fn draw_in(
        &self,
        image: &mut Image,
        camera: &Camera,
        only: Option<(Range<usize>, Range<usize>)>,
        quick: bool,
    ) -> Option<Sight> {
        let count: usize = self.kept.iter().map(|(s, _)| s.triangles.len()).sum();
        if count == 0 || image.width == 0 || image.height == 0 {
            return None;
        }
        // A quick picture is of pixels: a quarter of the samples to look up.
        let best = if count <= FINE { 2 } else { 1 };
        let fine = if quick { 1 } else { best };
        let (width, height) = (image.width as usize * fine, image.height as usize * fine);
        let projector = Projector::new(camera, width as u32, height as u32);
        let seen: Vec<Seen> = self
            .kept
            .iter()
            .map(|(solid, normals)| Seen::new(solid, normals, &projector))
            .collect();
        let (mut columns, mut rows) = covered(&seen, width, height, fine)?;
        let whole = (columns.clone(), rows.clone());
        // For a part of the picture, the triangles that can be in it are
        // found once and not by every band.
        let mut some: Vec<Option<Vec<u32>>> = vec![None; seen.len()];
        if let Some((x, y)) = only {
            columns = columns.start.max(x.start)..columns.end.min(x.end);
            rows = rows.start.max(y.start)..rows.end.min(y.end);
            if columns.is_empty() || rows.is_empty() {
                let across = image.width as usize;
                return quick.then(|| Sight::new(seen, whole, across, best));
            }
            let scaled = |r: &Range<usize>| [(r.start * fine) as f32, (r.end * fine) as f32];
            let part = [scaled(&columns), scaled(&rows)];
            some = seen.iter().map(|mesh| Some(mesh.within(part))).collect();
        }
        let light = Light::new();
        // A small part is drawn before many threads have begun.
        let worth = 1 + columns.len() * rows.len() / 8192;
        let threads = crew::hands().min(worth).clamp(1, 16);
        let across = image.width as usize;
        // More bands than threads: a figure fills some rows and not others,
        // and a thread that is through with its own takes the next.
        let band = rows.len().div_ceil(threads * 4).max(1);
        let bands = (rows.start..rows.end)
            .step_by(band)
            .map(|first| first * across..(first + band).min(rows.end) * across)
            .collect();
        let order = Arc::new(match quick {
            true => nearest_first(&seen),
            false => (0..seen.len()).collect(),
        });
        let seen = Arc::new(seen);
        let shared = seen.clone();
        crew::bands(&mut image.pixels, bands, move |at, pixels| {
            let seen = shared.as_slice();
            thread_local! {
                static SAMPLES: std::cell::RefCell<Samples> = std::cell::RefCell::default();
            }
            SAMPLES.with_borrow_mut(|samples| {
                samples.start(&columns, at / across, pixels.len() / across, fine);
                for n in order.iter().copied() {
                    let mesh = &seen[n];
                    match &some[n] {
                        Some(some) => {
                            let triangles = some.iter().copied();
                            mesh.cover(n as u32, triangles, samples, quick);
                        }
                        None => {
                            let all = 0..mesh.solid.triangles.len() as u32;
                            mesh.cover(n as u32, all, samples, quick);
                        }
                    }
                }
                samples.resolve(pixels, across, fine, seen, &light, quick, &|| true);
            });
        });
        let seen = quick.then(|| Arc::try_unwrap(seen).ok())??;
        Some(Sight::new(seen, whole, across, best))
    }
}

/// Meshes as a camera has them, for drawing their picture well while nothing
/// waits for it.
#[derive(Clone, Debug)]
pub(crate) struct Sight {
    seen: Vec<Seen>,
    columns: Range<usize>,
    rows: Range<usize>,
    across: usize,
    fine: usize,
}

impl Sight {
    fn new(
        mut seen: Vec<Seen>,
        (columns, rows): (Range<usize>, Range<usize>),
        across: usize,
        fine: usize,
    ) -> Sight {
        // A stroke writes a mesh's points in place, which it cannot while
        // they are held here. Only an eye's are drawn from again.
        for mesh in &mut seen {
            if mesh.solid.eye.is_none() {
                mesh.solid.points = Arc::default();
            }
        }
        Sight {
            seen,
            columns,
            rows,
            across,
            fine,
        }
    }

    /// The same ready to draw. The meshes were seen a sample to a pixel, and
    /// it is as much work as they have points: not for a thread that is waited
    /// for.
    pub(crate) fn sharpened(&self) -> Sight {
        let (mut sight, fine) = (self.clone(), self.fine as f32);
        for at in sight.seen.iter_mut().flat_map(|mesh| &mut mesh.at) {
            *at = [at[0] * fine, at[1] * fine, at[2]];
        }
        sight
    }

    /// The picture in bands of `tall` rows, each by its first pixel and its
    /// pixels' end.
    pub(crate) fn bands(&self, tall: usize) -> Vec<Range<usize>> {
        let end = |first: usize| (first + tall).min(self.rows.end) * self.across;
        let rows = (self.rows.clone()).step_by(tall.max(1));
        rows.map(|first| first * self.across..end(first)).collect()
    }

    /// Draws a band over what is in it. `on` is asked between two meshes and
    /// two rows, and the rest is left when it says no.
    pub(crate) fn draw(&self, at: usize, pixels: &mut [u32], on: &dyn Fn() -> bool) -> bool {
        let mut samples = Samples::default();
        let tall = pixels.len() / self.across;
        samples.start(&self.columns, at / self.across, tall, self.fine);
        for n in nearest_first(&self.seen) {
            let mesh = &self.seen[n];
            if !on() {
                return false;
            }
            let all = 0..mesh.solid.triangles.len() as u32;
            mesh.cover(n as u32, all, &mut samples, false);
        }
        let (across, fine) = (self.across, self.fine);
        samples.resolve(pixels, across, fine, &self.seen, &Light::new(), false, on);
        on()
    }
}

/// The meshes by how near they come: what is behind those already drawn costs
/// no look at its picture.
fn nearest_first(seen: &[Seen]) -> Vec<usize> {
    let near = |mesh: &Seen| mesh.at.iter().fold(0.0f32, |near, at| near.max(at[2]));
    let near: Vec<f32> = seen.iter().map(near).collect();
    let mut order: Vec<usize> = (0..seen.len()).collect();
    order.sort_by(|a, b| near[*b].total_cmp(&near[*a]));
    order
}

/// The columns and rows of the image that some places are in, with one to
/// spare all round for the pixels a triangle shares.
fn span(places: &[V3], camera: &Camera, image: &Image) -> Option<(Range<usize>, Range<usize>)> {
    let projector = Projector::new(camera, image.width, image.height);
    let (mut low, mut high) = ([f64::MAX; 2], [f64::MIN; 2]);
    let seen = places.iter().filter_map(|p| {
        let c = projector.to_camera(p.map(f64::from));
        projector.to_pixel(c)
    });
    for p in seen {
        for k in 0..2 {
            low[k] = low[k].min(p[k]);
            high[k] = high[k].max(p[k]);
        }
    }
    let span = |k: usize, size: u32| {
        let first = (low[k] - 1.0).max(0.0) as usize;
        let end = (high[k] + 2.0).max(0.0) as usize;
        first..end.min(size as usize)
    };
    let (columns, rows) = (span(0, image.width), span(1, image.height));
    let some = low[0] <= high[0] && !columns.is_empty() && !rows.is_empty();
    some.then_some((columns, rows))
}

/// The pixels the meshes can touch, columns and rows, or none. `width` and
/// `height` are in samples, `fine` of them to a pixel.
fn covered(
    seen: &[Seen],
    width: usize,
    height: usize,
    fine: usize,
) -> Option<(Range<usize>, Range<usize>)> {
    let (mut low, mut high) = ([f32::MAX; 2], [f32::MIN; 2]);
    for p in seen.iter().flat_map(|mesh| &mesh.at).filter(|p| p[2] > 0.0) {
        for k in 0..2 {
            low[k] = low[k].min(p[k]);
            high[k] = high[k].max(p[k]);
        }
    }
    let span = |k: usize, size: usize| {
        let first = low[k].max(0.0) as usize / fine;
        let end = (high[k].max(0.0) as usize / fine + 1).min(size / fine);
        first..end
    };
    let (columns, rows) = (span(0, width), span(1, height));
    let some = low[0] <= high[0] && !columns.is_empty() && !rows.is_empty();
    some.then_some((columns, rows))
}

/// The samples of a block of pixels: the triangle in front, and how near it
/// is. What is hidden is never painted.
#[derive(Default)]
struct Samples {
    /// The first sample's place in the picture.
    left: usize,
    first: usize,
    width: usize,
    tall: usize,
    near: Vec<f32>,
    /// The mesh and the triangle of it, where something is near.
    face: Vec<[u32; 2]>,
}

impl Samples {
    /// Makes ready for `tall` rows of pixels from `first`, `fine` samples
    /// across each pixel and down it.
    fn start(&mut self, columns: &Range<usize>, first: usize, tall: usize, fine: usize) {
        self.left = columns.start * fine;
        self.first = first * fine;
        self.width = columns.len() * fine;
        self.tall = tall * fine;
        self.near.clear();
        self.near.resize(self.width * self.tall, 0.0);
        self.face.resize(self.width * self.tall, [0; 2]);
    }

    /// Lays what the samples hit over the pixels. A triangle is painted once
    /// for all the samples of a pixel it has. `on` is asked at every row, and
    /// the rest is left when it says no.
    #[allow(clippy::too_many_arguments)]
    fn resolve(
        &self,
        pixels: &mut [u32],
        across: usize,
        fine: usize,
        seen: &[Seen],
        light: &Light,
        quick: bool,
        on: &dyn Fn() -> bool,
    ) {
        let left = self.left / fine;
        let columns = self.width / fine;
        let all = (fine * fine) as u32;
        for (y, row) in pixels.chunks_mut(across).enumerate() {
            if !on() {
                return;
            }
            let at = y * fine * self.width;
            let near = &self.near[at..at + fine * self.width];
            let face = &self.face[at..at + fine * self.width];
            for (x, pixel) in row[left..left + columns].iter_mut().enumerate() {
                let (mut hits, mut sum) = (0u32, [0u32; 3]);
                let mut painted: Option<([u32; 2], [u8; 3])> = None;
                for sy in 0..fine {
                    for sx in 0..fine {
                        let sample = sy * self.width + x * fine + sx;
                        if near[sample] <= 0.0 {
                            continue;
                        }
                        hits += 1;
                        let face = face[sample];
                        let colour = match painted {
                            // An iris has an edge within a triangle.
                            Some((same, colour))
                                if same == face && seen[face[0] as usize].solid.eye.is_none() =>
                            {
                                colour
                            }
                            _ => {
                                let px = (self.left + x * fine + sx) as f32 + 0.5;
                                let py = (self.first + y * fine + sy) as f32 + 0.5;
                                seen[face[0] as usize].paint(face[1], [px, py], light, quick)
                            }
                        };
                        painted = Some((face, colour));
                        for (s, c) in sum.iter_mut().zip(colour) {
                            *s += u32::from(c);
                        }
                    }
                }
                if hits == 0 {
                    continue;
                }
                let under = [*pixel >> 16 & 0xff, *pixel >> 8 & 0xff, *pixel & 0xff];
                let mix = |k: usize| (sum[k] + under[k] * (all - hits)) / all;
                *pixel = mix(0) << 16 | mix(1) << 8 | mix(2);
            }
        }
    }
}

/// A mesh as the camera has it. It shares the mesh's parts, so the standing
/// threads can draw from it.
#[derive(Clone, Debug)]
struct Seen {
    solid: Solid,
    /// Each point on screen, and one over its depth; 0 for a point behind
    /// the near plane.
    at: Vec<V3>,
    /// Each point's normal in the camera's axes.
    facing: Vec<V3>,
}

impl Seen {
    fn new(solid: &Solid, normals: &[V3], projector: &Projector) -> Seen {
        let at = solid
            .points
            .as_chunks::<3>()
            .0
            .iter()
            .map(|p| {
                let c = projector.to_camera([p[0], p[1], p[2]].map(f64::from));
                match projector.to_pixel(c) {
                    Some(q) => [q[0] as f32, q[1] as f32, (1.0 / -c[2]) as f32],
                    None => [0.0; 3],
                }
            })
            .collect();
        let origin = projector.to_camera([0.0; 3]);
        let facing = normals
            .iter()
            .map(|n| {
                let c = projector.to_camera(n.map(f64::from));
                unit([0, 1, 2].map(|k| (c[k] - origin[k]) as f32))
            })
            .collect();
        Seen {
            solid: solid.clone(),
            at,
            facing,
        }
    }

    /// The triangles that can be in some columns and rows of samples.
    fn within(&self, [x, y]: [[f32; 2]; 2]) -> Vec<u32> {
        let meets = |t: &[u32; 3]| {
            let [a, b, c] = t.map(|i| self.at[i as usize]);
            let on = |k: usize, [first, end]: [f32; 2]| {
                a[k].min(b[k]).min(c[k]) <= end && a[k].max(b[k]).max(c[k]) >= first
            };
            on(0, x) && on(1, y)
        };
        (0..)
            .zip(self.solid.triangles.iter())
            .filter(|(_, t)| meets(t))
            .map(|(n, _)| n)
            .collect()
    }

    /// Puts some of the mesh's triangles, as those of mesh `mesh`, in the
    /// samples they are nearest in. What a sample gets does not depend on
    /// which part of the picture is drawn.
    fn cover(
        &self,
        mesh: u32,
        triangles: impl Iterator<Item = u32>,
        out: &mut Samples,
        quick: bool,
    ) {
        let (top, bottom) = (out.first as f32, (out.first + out.tall) as f32);
        let (from, to) = (out.left as f32, (out.left + out.width) as f32);
        let clear = (self.solid.skin.as_ref()).filter(|skin| {
            let clear = |paint: &Paint| paint.opacity < 1.0 || paint.opacity_map.is_some();
            skin.materials.iter().any(clear)
        });
        for n in triangles {
            let [a, b, c] = self.solid.triangles[n as usize].map(|i| self.at[i as usize]);
            if a[2] <= 0.0 || b[2] <= 0.0 || c[2] <= 0.0 {
                continue;
            }
            // The rows first: most triangles are in another band.
            let (y0, y1) = (a[1].min(b[1]).min(c[1]), a[1].max(b[1]).max(c[1]));
            if y1 < top || y0 > bottom {
                continue;
            }
            let area = (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
            if area.abs() < 1e-6 {
                continue;
            }
            let paint = clear.and_then(|skin| skin.paint(n));
            let opacity = paint.map_or(1.0, |paint| paint.opacity);
            // One of a picture is another at each sample.
            let cut = paint.zip(clear).and_then(|(paint, skin)| {
                let map = paint.opacity_map.as_ref().filter(|map| !map.is_whole())?;
                let st = skin.on(n)?;
                Some((st, map.reader(extent(st), area, quick), paint.threshold))
            });
            // From the first sample whose centre is not before the edge to
            // the one after the last.
            let start = |low: f32, least: f32| (low - 0.5).max(least).ceil() as usize;
            let end = |high: f32, most: f32| (high + 0.5).min(most).floor().max(0.0) as usize;
            let (y0, y1) = (start(y0, top), end(y1, bottom));
            let left = a[0].min(b[0]).min(c[0]);
            let x0 = start(left, from);
            let x1 = end(a[0].max(b[0]).max(c[0]), to);
            if x0 >= x1 {
                continue;
            }
            let over = 1.0 / area;
            let (ux, vx) = ((b[1] - c[1]) * over, (c[1] - a[1]) * over);
            // Along a row the shares go up from the triangle's own first
            // sample, wherever the part drawn begins.
            let own = start(left, 0.0);
            for y in y0..y1 {
                let [u0, v0] = shares(a, b, c, over, own as f32 + 0.5, y as f32 + 0.5);
                let row = (y - out.first) * out.width + x0 - out.left;
                let near = &mut out.near[row..row + x1 - x0];
                let face = &mut out.face[row..row + x1 - x0];
                for (k, (near, face)) in (x0 - own..).zip(near.iter_mut().zip(face)) {
                    let (u, v) = (u0 + ux * k as f32, v0 + vx * k as f32);
                    let w = 1.0 - u - v;
                    if u >= 0.0 && v >= 0.0 && w >= 0.0 {
                        let here = u * a[2] + v * b[2] + w * c[2];
                        let there = |opacity: f32| opacity >= 1.0 || holds(opacity, own + k, y);
                        let seen = |(st, map, least): &(&[[f32; 2]; 3], Reader<'_>, f32)| {
                            let near = [u * a[2], v * b[2], w * c[2]].map(|v| v / here);
                            let of = map.opacity(across(st, near));
                            match *least > 0.0 {
                                true => of >= *least,
                                false => there(of),
                            }
                        };
                        if here > *near && cut.as_ref().map_or_else(|| there(opacity), &seen) {
                            *near = here;
                            *face = [mesh, n];
                        }
                    }
                }
            }
        }
    }

    /// The colour of a triangle at a sample.
    fn paint(&self, triangle: u32, [px, py]: [f32; 2], light: &Light, quick: bool) -> [u8; 3] {
        let t = self.solid.triangles[triangle as usize];
        let [a, b, c] = t.map(|i| self.at[i as usize]);
        let area = (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
        let [u, v] = shares(a, b, c, 1.0 / area, px, py);
        let w = 1.0 - u - v;
        let blend = |p: &[V3; 3]| [0, 1, 2].map(|k| u * p[0][k] + v * p[1][k] + w * p[2][k]);
        let colours = &self.solid.colours;
        let grey = [0.45f32; 3];
        let skin = self.solid.skin.as_ref();
        let skin = skin.and_then(|skin| skin.paint(triangle));
        let eye = self.solid.eye.filter(|_| skin.is_some_and(|s| s.eye));
        // Even steps on the screen are not even on the surface.
        let shares = || {
            let near = [u * a[2], v * b[2], w * c[2]];
            let over = 1.0 / (near[0] + near[1] + near[2]);
            near.map(|v| v * over)
        };
        let map = skin.and_then(|skin| skin.colour_map.as_ref());
        let on = (self.solid.skin.as_ref()).and_then(|skin| skin.on(triangle));
        let paint = match skin.and_then(|skin| skin.colour) {
            _ if eye.is_some() => {
                let near = shares();
                let at = t.map(|i| point(&self.solid.points, i));
                let place = |k: usize| (0..3).map(|n| near[n] * at[n][k]).sum::<f32>();
                eye.map_or(grey, |eye| eye.colour([0, 1, 2].map(place)))
            }
            _ if map.is_some() && on.is_some() => map.zip(on).map_or(grey, |(map, st)| {
                map.reader(extent(st), area, quick)
                    .colour(across(st, shares()))
            }),
            Some(colour) => colour,
            None if colours.is_empty() => grey,
            None if colours.len() == 1 => colours[0],
            None => blend(&t.map(|i| colours.get(i as usize).copied().unwrap_or(grey))),
        };
        let normal = unit(blend(&t.map(|i| self.facing[i as usize])));
        light.shade(normal, paint)
    }
}

/// How much of a picture a triangle covers.
fn extent([a, b, c]: &[[f32; 2]; 3]) -> f32 {
    ((b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])).abs() * 0.5
}

/// Between the corners of a triangle on a picture.
fn across(st: &[[f32; 2]; 3], shares: V3) -> [f32; 2] {
    [0, 1].map(|k| (0..3).map(|n| st[n][k] * shares[n]).sum())
}

/// How much of a point is `a`'s and `b`'s; the rest is `c`'s. `over` is one
/// over twice the triangle's area.
fn shares(a: V3, b: V3, c: V3, over: f32, px: f32, py: f32) -> [f32; 2] {
    [
        ((b[0] - px) * (c[1] - py) - (b[1] - py) * (c[0] - px)) * over,
        ((c[0] - px) * (a[1] - py) - (c[1] - py) * (a[0] - px)) * over,
    ]
}

/// The lights, and what a linear channel looks like on a display: worked out
/// once a frame, since a sample needs them all.
struct Light {
    key: V3,
    fill: V3,
    shine: V3,
    display: Vec<u8>,
}

impl Light {
    /// Steps from black to white: fine enough that none skips a display's.
    const STEPS: usize = 8192;

    fn new() -> Light {
        let step = |i: usize| display(i as f32 / (Self::STEPS - 1) as f32);
        Light {
            key: unit([-0.45, 0.7, 0.62]),
            fill: unit([0.8, 0.1, 0.45]),
            shine: unit([-0.24, 0.38, 0.9]),
            display: (0..Self::STEPS)
                .map(|i| (step(i) * 255.0 + 0.5) as u8)
                .collect(),
        }
    }

    /// A surface facing `n`, in the camera's axes, under a key light over
    /// the left shoulder, a cool fill from the right and a rim from behind.
    fn shade(&self, n: V3, paint: V3) -> [u8; 3] {
        // Both sides are lit: a sheet has no back.
        let n = if n[2] < 0.0 { n.map(|v| -v) } else { n };
        let key = dot(n, self.key).max(0.0);
        let fill = dot(n, self.fill).max(0.0);
        let rim = (1.0 - n[2]).powi(3);
        let shine = dot(n, self.shine).max(0.0).powi(48) * 0.18;
        let light = [
            0.14 + 0.92 * key + 0.16 * fill,
            0.15 + 0.88 * key + 0.20 * fill,
            0.17 + 0.82 * key + 0.28 * fill,
        ];
        [0, 1, 2].map(|k| {
            let linear = paint[k].max(0.0) * light[k] + shine + rim * 0.10;
            let at = linear.clamp(0.0, 1.0) * (Self::STEPS - 1) as f32 + 0.5;
            self.display[at as usize]
        })
    }
}

/// A linear channel as a display takes it.
pub fn display(linear: f32) -> f32 {
    let v = linear.clamp(0.0, 1.0);
    if v <= 0.003_130_8 {
        v * 12.92
    } else {
        1.055 * v.powf(1.0 / 2.4) - 0.055
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_are_told_once_and_in_order_whatever_was_told_before() {
        let mut once = Once::default();
        let mut seed = 7u32;
        for round in 0..4 {
            let some: Vec<u32> = (0..5000)
                .map(|_| {
                    seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                    (seed >> 8) % (900 + 300 * round)
                })
                .collect();
            let mut sorted = some.clone();
            sorted.sort_unstable();
            sorted.dedup();
            assert_eq!(once.tell(2000, some.iter().copied()), sorted);
            assert!(once.bits.iter().all(|word| *word == 0) && once.words.is_empty());
        }
        assert!(once.tell(0, std::iter::empty()).is_empty());
    }

    #[test]
    fn normals_follow_the_points_that_move() {
        let still = sheet(0.0, [1.0; 3]);
        let mut points = still.points.to_vec();
        points[2] = 0.7;
        points[7] = 1.4;
        let bent = Solid {
            points: Arc::new(points),
            ..still.clone()
        };
        let mut solids = Solids::default();
        solids.set(&[still]);
        solids.set(std::slice::from_ref(&bent));
        let whole = normals(&bent);
        for (a, b) in solids.kept[0].1.iter().zip(&whole) {
            assert!((0..3).all(|k| (a[k] - b[k]).abs() < 1e-5), "{a:?} {b:?}");
        }
    }

    #[test]
    fn bending_some_points_leaves_what_handing_over_the_whole_would() {
        let still = sheet(0.0, [1.0; 3]);
        let mut solids = Solids::default();
        solids.set(std::slice::from_ref(&still));
        let first = solids.changes();
        assert!(!solids.bend(1, &[0], &[[0.0; 3]]) && !solids.bend(0, &[9], &[[0.0; 3]]));
        assert_eq!(solids.changes(), first);
        assert!(solids.bend(0, &[0, 2], &[[-1.0, -1.0, 0.7], [1.0, 1.0, 1.4]]));
        assert_eq!(solids.changes(), first + 1);
        let (bent, found) = &solids.kept[0];
        assert_eq!((bent.points[2], bent.points[8]), (0.7, 1.4));
        for (a, b) in found.iter().zip(&normals(bent)) {
            assert!((0..3).all(|k| (a[k] - b[k]).abs() < 1e-5), "{a:?} {b:?}");
        }
        assert_eq!(still.points[2], 0.0, "the one handed over is its owner's");
    }

    #[test]
    fn tinting_some_points_needs_a_colour_a_point() {
        let mut still = sheet(0.0, [1.0; 3]);
        let mut solids = Solids::default();
        solids.set(std::slice::from_ref(&still));
        assert!(!solids.tint(0, &[1], &[[0.5; 3]]), "one for them all");
        still.colours = Arc::new(vec![[1.0; 3]; 4]);
        solids.set(std::slice::from_ref(&still));
        let first = solids.changes();
        assert!(!solids.tint(0, &[4], &[[0.5; 3]]) && !solids.tint(1, &[0], &[[0.5; 3]]));
        assert!(solids.tint(0, &[1], &[[0.5; 3]]));
        assert_eq!(solids.changes(), first + 1);
        assert_eq!(solids.kept[0].0.colours[..2], [[1.0; 3], [0.5; 3]]);
        assert_eq!(still.colours[1], [1.0; 3]);
    }

    /// A bumpy ball in front of the camera, a colour a point.
    fn ball(turns: u32) -> Solid {
        let (mut points, mut triangles) = (Vec::new(), Vec::new());
        for i in 0..=turns {
            for j in 0..=turns {
                let (a, b) = (i as f32 / turns as f32 * 3.1, j as f32 / turns as f32 * 6.2);
                let r = 1.5 + 0.1 * (a * 9.0).sin() * (b * 7.0).cos();
                points.extend([r * a.sin() * b.cos(), r * a.cos(), r * a.sin() * b.sin()]);
                if i < turns && j < turns {
                    let at = i * (turns + 1) + j;
                    triangles.push([at, at + 1, at + turns + 1]);
                    triangles.push([at + 1, at + turns + 2, at + turns + 1]);
                }
            }
        }
        let count = points.len() / 3;
        // Stripes of a colour, of the points' own and of glass.
        let paint = |colour, opacity, eye| Paint {
            colour,
            opacity,
            eye,
            ..Paint::default()
        };
        // A picture on some, cut out where it is clear.
        let map = checks(Wrap::Again);
        let pictured = Paint {
            colour_map: Some(map.clone()),
            opacity_map: Some(map),
            threshold: 0.5,
            ..Paint::default()
        };
        let st = |i: u32| {
            let at = |k: u32| (i * 7 % 13 + k) as f32 * 0.3;
            [[at(0), at(1)], [at(2), at(1)], [at(2), at(3)]]
        };
        let skin = Skin {
            materials: vec![
                paint(Some([0.8, 0.3, 0.1]), 1.0, false),
                paint(None, 1.0, false),
                paint(Some([0.1, 0.3, 0.8]), 0.4, false),
                paint(None, 1.0, true),
                pictured,
            ],
            of: Arc::new((0..triangles.len() as u32).map(|i| i / 2 % 5).collect()),
            st: Arc::new((0..triangles.len() as u32).map(st).collect()),
        };
        Solid {
            eye: Some(looking([0.0; 2])),
            skin: Some(Arc::new(skin)),
            points: Arc::new(points),
            triangles: Arc::new(triangles),
            colours: Arc::new(
                (0..count)
                    .map(|i| [0.2, i as f32 / count as f32, 0.5])
                    .collect(),
            ),
        }
    }

    #[test]
    fn a_part_drawn_again_is_the_picture_drawn_whole() {
        let mut solids = Solids::default();
        solids.set(&[sheet(-1.0, [0.9, 0.2, 0.1]), ball(40)]);
        let mut ground = Image::new(233, 171);
        crate::raster::backdrop(&mut ground);
        let camera = camera();
        let whole = |solids: &Solids| {
            let mut image = ground.clone();
            solids.draw_in(&mut image, &camera, None, solids.pictured());
            image
        };
        let mut image = Image::default();
        solids.renew(&mut image, &ground, &camera, true);
        assert!(image == whole(&solids));
        let mut shown = 0;
        for n in 0..30u32 {
            let before = image.clone();
            let some: Vec<u32> = (0..9).map(|k| (n * 53 + k * 41) % 1681).collect();
            if n % 3 == 0 {
                assert!(solids.tint(1, &some, &[[1.0, 0.1, 0.3]; 9]));
            } else {
                let points = solids.kept[1].0.points.clone();
                let to: Vec<V3> = some
                    .iter()
                    .map(|i| point(&points, *i).map(|v| v * 1.13))
                    .collect();
                assert!(solids.bend(1, &some, &to));
            }
            solids.renew(&mut image, &ground, &camera, false);
            shown += u32::from(image != before);
            assert!(image == whole(&solids), "{n}");
        }
        assert!(shown > 15, "only {shown} of the changes were in sight");
        // Nothing changed: nothing is drawn, whatever the image holds.
        let mut bare = ground.clone();
        solids.renew(&mut bare, &ground, &camera, false);
        assert!(bare == ground);
        // Another mesh is drawn whole.
        solids.set(&[ball(12)]);
        solids.renew(&mut image, &ground, &camera, false);
        assert!(image == whole(&solids));
    }

    fn sheet(z: f32, colour: V3) -> Solid {
        Solid {
            points: Arc::new(vec![-1.0, -1.0, z, 1.0, -1.0, z, 1.0, 1.0, z, -1.0, 1.0, z]),
            triangles: Arc::new(vec![[0, 1, 2], [0, 2, 3]]),
            colours: Arc::new(vec![colour]),
            skin: None,
            eye: None,
        }
    }

    /// An eye of the unit sphere, its pupil a third of its iris.
    fn looking(pupil_at: [f32; 2]) -> Eye {
        Eye {
            from_world: [
                [1.0, 0.0, 0.0, 0.0],
                [0.0, 1.0, 0.0, 0.0],
                [0.0, 0.0, 1.0, 0.0],
            ],
            iris: [0.6, 0.6],
            pupil: [0.2, 0.2],
            pupil_at,
        }
    }

    /// Two texels by two: red, green, blue, and a clear one at the lower right.
    fn checks(wrap: Wrap) -> Map {
        let texels = vec![
            [255, 0, 0, 255],
            [0, 255, 0, 255],
            [0, 0, 255, 255],
            [255, 255, 255, 0],
        ];
        Map {
            picture: Arc::new(Picture::new(2, 2, texels, true, 64).unwrap()),
            how: MapSource {
                wrap: [wrap; 2],
                ..MapSource::default()
            },
        }
    }

    /// Cards one behind the other, each cut out of a picture of its own, as a
    /// character on cards is.
    fn cards(count: usize) -> Vec<Solid> {
        let side = 1024;
        let card = |n: usize| {
            let texel = |i: usize| {
                let (x, y) = (i % side / 32, i / side / 32);
                let clear = (x * 7 + y * 13 + n * 5).is_multiple_of(3);
                [
                    (x * 8) as u8,
                    (y * 8) as u8,
                    (n * 9) as u8,
                    if clear { 0 } else { 255 },
                ]
            };
            let texels = (0..side * side).map(texel).collect();
            let picture = Picture::new(side, side, texels, true, side).unwrap();
            let map = |channel| {
                Some(Map {
                    picture: Arc::new(picture.clone()),
                    how: MapSource {
                        channel,
                        wrap: [Wrap::Edge; 2],
                        ..MapSource::default()
                    },
                })
            };
            let mut card = sheet(n as f32 * 0.01, [1.0; 3]);
            card.skin = Some(Arc::new(Skin {
                materials: vec![Paint {
                    colour_map: map(None),
                    opacity_map: map(Some(3)),
                    threshold: 0.5,
                    ..Paint::default()
                }],
                of: Arc::default(),
                st: Arc::new(vec![
                    [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0]],
                    [[0.0, 0.0], [1.0, 1.0], [0.0, 1.0]],
                ]),
            }));
            card
        };
        (0..count).map(card).collect()
    }

    /// What pictures cost a frame; run by hand, in release.
    #[test]
    #[ignore = "a timing"]
    fn what_pictures_cost() {
        let mut solids = Solids::default();
        let time = |solids: &mut Solids, quick: bool| {
            let mut image = Image::new(1600, 900);
            let mut all: Vec<f64> = (0..200)
                .map(|_| {
                    let since = std::time::Instant::now();
                    solids.draw_in(&mut image, &camera(), None, quick);
                    since.elapsed().as_secs_f64() * 1e3
                })
                .collect();
            all.sort_by(f64::total_cmp);
            (all[100], all[190])
        };
        let mut cards = cards(26);
        solids.set(&cards);
        let (well, quick) = (time(&mut solids, false), time(&mut solids, true));
        cards.iter_mut().for_each(|card| card.skin = None);
        solids.set(&cards);
        let none = time(&mut solids, false);
        println!("p50, p95 ms: well {well:.1?}, quick {quick:.1?}, none {none:.1?}");
    }

    #[test]
    fn a_picture_read_quickly_is_drawn_well_at_rest() {
        use crate::{NullRenderer, Renderer};
        let mut renderer = NullRenderer::new(320, 200);
        renderer.set_camera(&camera()).unwrap();
        let mut image = Image::default();
        renderer.read_color(&mut image).unwrap();
        let mut well = image.clone();
        let cards = cards(3);
        renderer.set_solids(&cards).unwrap();
        renderer.read_color(&mut image).unwrap();
        renderer.solids.draw(&mut well, &camera());
        assert_ne!(image, well);
        // It is dropped by the next move, and begun again after that.
        renderer.set_solids(&cards[..2]).unwrap();
        renderer.read_color(&mut image).unwrap();
        renderer.set_solids(&cards).unwrap();
        let since = std::time::Instant::now();
        while image != well && since.elapsed().as_secs() < 20 {
            std::thread::sleep(std::time::Duration::from_millis(5));
            renderer.read_color(&mut image).unwrap();
        }
        assert!(image == well);
    }

    /// A press that changes nothing in the picture must not leave it as it
    /// was drawn quickly.
    #[test]
    fn a_picture_being_drawn_well_stops_for_a_hand_and_is_finished_after() {
        use crate::{NullRenderer, Renderer};
        let mut renderer = NullRenderer::new(320, 200);
        renderer.set_camera(&camera()).unwrap();
        let mut image = Image::default();
        renderer.read_color(&mut image).unwrap();
        let mut well = image.clone();
        renderer.set_solids(&cards(3)).unwrap();
        renderer.solids.draw(&mut well, &camera());
        let since = std::time::Instant::now();
        while !renderer.rest.state().0 && since.elapsed().as_secs() < 20 {
            renderer.read_color(&mut image).unwrap();
        }
        assert_eq!(renderer.rest.state(), (true, true));
        renderer.give_way();
        assert_eq!(renderer.rest.state(), (false, true));
        // Not before it has been still for a while.
        renderer.read_color(&mut image).unwrap();
        assert_eq!(renderer.rest.state(), (false, true));
        while image != well && since.elapsed().as_secs() < 20 {
            std::thread::sleep(std::time::Duration::from_millis(5));
            renderer.read_color(&mut image).unwrap();
        }
        assert!(image == well);
    }

    #[test]
    fn a_picture_is_read_where_the_corners_say() {
        let mut map = checks(Wrap::Nothing);
        let read = |map: &Map, st| {
            let reader = map.reader(0.0, 1.0, false);
            let around = reader.around(st);
            [0, 1, 2, 3].map(|k| (reader.part(&around, k) * 100.0).round() as i32)
        };
        // t goes up: the first row is the top one.
        assert_eq!(read(&map, [0.25, 0.75]), [100, 0, 0, 100]);
        assert_eq!(read(&map, [0.25, 0.25]), [0, 0, 100, 100]);
        assert_eq!(read(&map, [0.5, 0.75]), [50, 50, 0, 100], "in light");
        assert_eq!(read(&map, [2.25, 0.75]), [0; 4]);
        for (wrap, red) in [(Wrap::Edge, 0), (Wrap::Again, 100), (Wrap::Mirrored, 0)] {
            map.how.wrap = [wrap; 2];
            assert_eq!(read(&map, [1.25, 0.75])[0], red, "{wrap:?}");
        }
        assert_eq!(read(&map, [f32::NAN, 0.0]), [0; 4]);
        map.how.scale = [0.5; 4];
        map.how.bias = [0.0, 0.0, 0.25, 0.0];
        assert_eq!(read(&map, [0.25, 0.75]), [50, 0, 25, 50]);
        assert_eq!(map.reader(1.0, 4.0, false).level.width, 2);
        assert_eq!(
            map.reader(1.0, 0.5, false).level.width,
            1,
            "smaller than its texels"
        );
    }

    #[test]
    fn a_picture_is_on_the_surface_and_cut_out_of_it() {
        let map = checks(Wrap::Edge);
        let paint = Paint {
            colour_map: Some(map.clone()),
            opacity_map: Some(Map {
                how: MapSource {
                    channel: Some(3),
                    ..map.how.clone()
                },
                ..map
            }),
            threshold: 0.5,
            ..Paint::default()
        };
        let mut card = sheet(0.0, [1.0; 3]);
        card.skin = Some(Arc::new(Skin {
            materials: vec![paint],
            of: Arc::default(),
            st: Arc::new(vec![
                [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0]],
                [[0.0, 0.0], [1.0, 1.0], [0.0, 1.0]],
            ]),
        }));
        let mut solids = Solids::default();
        solids.set(&[card]);
        let mut image = Image::new(200, 200);
        solids.draw(&mut image, &camera());
        let projector = Projector::new(&camera(), 200, 200);
        let at = |x: f64, y: f64| {
            let [x, y] = projector.project([x, y, 0.0]).unwrap();
            image.at(x as u32, y as u32)
        };
        let most = |pixel: u32| {
            let parts = [pixel >> 16 & 255, pixel >> 8 & 255, pixel & 255];
            (0..3).max_by_key(|k| parts[*k]).unwrap()
        };
        assert_eq!(most(at(-0.7, 0.7)), 0);
        assert_eq!(most(at(0.7, 0.7)), 1);
        assert_eq!(most(at(-0.7, -0.7)), 2);
        assert_eq!(at(0.7, -0.7), 0, "nothing is there");
    }

    #[test]
    fn an_iris_is_as_fine_as_the_picture_whatever_the_mesh_is_made_of() {
        // Two triangles: no point of them is near the iris.
        let mut solid = sheet(0.5, [0.0, 1.0, 0.0]);
        let paint = Paint {
            eye: true,
            ..Paint::default()
        };
        solid.skin = Some(Arc::new(Skin {
            materials: vec![paint],
            ..Skin::default()
        }));
        let mut solids = Solids::default();
        let mut look = |eye: Option<Eye>, camera: &Camera| {
            solid.eye = eye;
            solids.set(std::slice::from_ref(&solid));
            let mut image = Image::new(200, 200);
            solids.draw(&mut image, camera);
            let projector = Projector::new(camera, 200, 200);
            move |x: f64, y: f64| {
                let [x, y] = projector.project([x, y, 0.5]).unwrap();
                image.rgb(x as u32, y as u32).map(u32::from)
            }
        };
        let sum = |c: [u32; 3]| c.iter().sum::<u32>();
        // From the side, where the near of a triangle is not its middle.
        let round = ovrig_types::math::axis_rotation([0.0, 1.0, 0.0], 45.0);
        let turned = Camera {
            world_from_camera: ovrig_types::math::mul(
                &ovrig_types::math::translate([0.0, 0.0, 3.0]),
                &round,
            ),
            ..Camera::default()
        };
        for camera in [camera(), turned] {
            let at = look(Some(looking([0.0; 2])), &camera);
            for (x, y) in [(1.0, 0.0), (0.0, 1.0), (-0.6, 0.6)] {
                let (pupil, iris, white) = (
                    at(x * 0.1, y * 0.1),
                    at(x * 0.4, y * 0.4),
                    at(x * 0.8, y * 0.8),
                );
                assert!(sum(pupil) + 60 < sum(iris), "{pupil:?} {iris:?}");
                assert!(sum(iris) + 120 < sum(white), "{iris:?} {white:?}");
            }
            // The pupil moves alone, and stays in the iris when told not to.
            let at = look(Some(looking([5.0, 0.0])), &camera);
            assert!(sum(at(0.4, 0.0)) + 60 < sum(at(-0.4, 0.0)));
            assert!(sum(at(0.8, 0.0)) > sum(at(0.0, 0.0)) + 120);
        }
        // Without an eye to be there is the mesh's own colour.
        let own = look(None, &self::camera())(0.0, 0.0);
        assert!(own[1] > 150 && own[0] < 110, "{own:?}");
    }

    fn camera() -> Camera {
        Camera {
            world_from_camera: ovrig_types::math::translate([0.0, 0.0, 5.0]),
            ..Camera::default()
        }
    }

    #[test]
    fn the_nearer_sheet_covers_the_farther_whatever_the_order() {
        let red = sheet(1.0, [1.0, 0.0, 0.0]);
        let blue = sheet(-1.0, [0.0, 0.0, 1.0]);
        for order in [[red.clone(), blue.clone()], [blue, red]] {
            let mut solids = Solids::default();
            solids.set(&order);
            let mut image = Image::new(64, 64);
            solids.draw(&mut image, &camera());
            let [r, _, b] = image.rgb(32, 32);
            assert!(r > 150 && b < 90, "{r} {b}");
            assert_eq!(image.at(1, 1), 0, "nothing is drawn off the sheets");
        }
    }

    /// A sheet with a material for each of its two triangles.
    fn skinned(z: f32, paints: [(Option<V3>, f32); 2]) -> Solid {
        let materials = paints.map(|(colour, opacity)| Paint {
            colour,
            opacity,
            ..Paint::default()
        });
        let skin = Skin {
            materials: materials.to_vec(),
            of: Arc::new(vec![0, 1]),
            ..Skin::default()
        };
        Solid {
            skin: Some(Arc::new(skin)),
            ..sheet(z, [0.0, 1.0, 0.0])
        }
    }

    #[test]
    fn a_triangle_has_its_materials_colour_and_the_meshs_own_where_there_is_none() {
        let red = Some([1.0, 0.0, 0.0]);
        let mut solids = Solids::default();
        let mut image = Image::new(64, 64);
        // Under the diagonal the first triangle, over it the second.
        let (low, high) = ((38, 40), (26, 24));
        let mut look = |solid: Solid, changes: u64| {
            solids.set(std::slice::from_ref(&solid));
            solids.set(&[solid]);
            assert_eq!(solids.changes(), changes, "once for a skin");
            image.pixels.fill(0);
            solids.draw(&mut image, &camera());
            [low, high].map(|(x, y)| image.rgb(x, y))
        };
        let [a, b] = look(skinned(0.0, [(red, 1.0), (None, 1.0)]), 1);
        assert!(a[0] > 150 && a[1] < 110, "{a:?}");
        assert!(b[1] > 150 && b[0] < 110, "{b:?}");
        // Off, both are the mesh's own; a triangle past the materials too.
        let [a, _] = look(sheet(0.0, [0.0, 1.0, 0.0]), 2);
        assert!(a[1] > 150 && a[0] < 110, "{a:?}");
        let mut none = skinned(0.0, [(red, 1.0), (red, 1.0)]);
        let skin = Skin {
            of: Arc::new(vec![u32::MAX, 1]),
            ..(**none.skin.as_ref().unwrap()).clone()
        };
        none.skin = Some(Arc::new(skin));
        let [a, b] = look(none.clone(), 3);
        assert!(a[1] > 150 && b[0] > 150, "{a:?} {b:?}");
        // A triangle that is left out takes its material with it.
        none.triangles = Arc::new(vec![[0, 1, 9], [0, 2, 3]]);
        solids.set(&[none]);
        let kept = solids.meshes().next().unwrap();
        assert_eq!(*kept.skin.as_ref().unwrap().of, vec![1]);
    }

    #[test]
    fn what_is_clear_hides_nothing_and_half_of_it_half() {
        let behind = sheet(-1.0, [0.0, 0.0, 1.0]);
        let mut seen = [0.0, 0.5, 1.0].map(|opacity| {
            let glass = (Some([1.0, 0.0, 0.0]), opacity);
            let mut solids = Solids::default();
            solids.set(&[skinned(1.0, [glass, glass]), behind.clone()]);
            let mut image = Image::new(64, 64);
            solids.draw(&mut image, &camera());
            image.rgb(32, 40)
        });
        let [clear, half, solid] = seen;
        assert!(clear[2] > 150 && clear[0] < 90, "{clear:?}");
        assert!(solid[0] > 150 && solid[2] < 90, "{solid:?}");
        assert!(half[0] > 100 && half[2] > 100, "{half:?}");
        seen.sort_by_key(|rgb| rgb[0]);
        assert_eq!(seen, [clear, half, solid]);
    }

    #[test]
    fn normals_are_kept_until_the_points_change_and_a_bad_triangle_is_left_out() {
        let mut one = sheet(0.0, [1.0; 3]);
        one.triangles = Arc::new(vec![[0, 1, 2], [0, 2, 9]]);
        let mut solids = Solids::default();
        solids.set(&[one]);
        assert_eq!(solids.kept[0].0.triangles.len(), 1);
        assert_eq!(unit(solids.kept[0].1[0]), [0.0, 0.0, 1.0]);
        assert!(!solids.is_empty());
        solids.set(&[]);
        assert!(solids.is_empty());
    }

    #[test]
    fn the_count_moves_with_the_meshes_and_only_then() {
        let one = sheet(0.0, [1.0; 3]);
        let mut solids = Solids::default();
        solids.set(std::slice::from_ref(&one));
        let first = solids.changes();
        solids.set(std::slice::from_ref(&one));
        assert_eq!(solids.changes(), first);
        let painted = Solid {
            colours: Arc::new(vec![[0.2; 3]]),
            ..one.clone()
        };
        solids.set(&[painted]);
        assert_eq!(solids.changes(), first + 1);
        solids.set(&[]);
        assert_eq!(solids.changes(), first + 2);
    }

    #[test]
    fn a_mesh_across_the_eye_draws_what_is_in_front_and_does_not_panic() {
        let mut solids = Solids::default();
        solids.set(&[Solid {
            points: Arc::new(vec![0.0, 0.0, 9.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0]),
            triangles: Arc::new(vec![[0, 1, 2]]),
            colours: Arc::default(),
            skin: None,
            eye: None,
        }]);
        solids.draw(&mut Image::new(16, 16), &camera());
    }
}
