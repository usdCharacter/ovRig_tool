//! Meshes on the CPU: what the null renderer shows of a stage.
//!
//! A build with no GPU backend still has to show what a hand is moving, so
//! the null renderer is given the stage's meshes ([`Solid`]) and draws them
//! here with a depth buffer, smooth normals and three lights fixed to the
//! camera. It is a stand-in to work by, with no materials or shadows, and
//! nothing uses it where a GPU backend draws the stage itself.

use super::{Image, Projector};
use ovrig_types::Camera;
use std::sync::Arc;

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
}

/// The meshes a frame draws, with the normals of each kept until its
/// points move.
#[derive(Clone, Debug, Default)]
pub struct Solids {
    kept: Vec<(Solid, Vec<[f32; 3]>)>,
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
                        solid.triangles = Arc::new(
                            solid
                                .triangles
                                .iter()
                                .copied()
                                .filter(|t| t.iter().all(|i| *i < count))
                                .collect(),
                        );
                    }
                    let normals = normals(&solid);
                    (solid, normals)
                }
            };
            self.kept.push(entry);
        }
    }

    /// Whether there is nothing to draw.
    pub fn is_empty(&self) -> bool {
        self.kept.is_empty()
    }

    /// Draws the meshes over what the image holds.
    pub fn draw(&self, image: &mut Image, camera: &Camera) {
        let count: usize = self.kept.iter().map(|(s, _)| s.triangles.len()).sum();
        if count == 0 || image.width == 0 || image.height == 0 {
            return;
        }
        let fine = if count <= FINE { 2 } else { 1 };
        let (width, height) = (image.width as usize * fine, image.height as usize * fine);
        let projector = Projector::new(camera, width as u32, height as u32);
        let seen: Vec<Seen<'_>> = self
            .kept
            .iter()
            .map(|(solid, normals)| Seen::new(solid, normals, &projector))
            .collect();
        let threads = std::thread::available_parallelism().map_or(1, |n| n.get());
        let rows = image.height as usize;
        let band = rows.div_ceil(threads.clamp(1, 16));
        let across = image.width as usize;
        std::thread::scope(|scope| {
            for (n, pixels) in image.pixels.chunks_mut(band * across).enumerate() {
                let seen = &seen;
                scope.spawn(move || {
                    let first = n * band * fine;
                    let tall = pixels.len() / across * fine;
                    let mut samples = Samples::new(width, first, tall);
                    for mesh in seen {
                        mesh.draw(&mut samples);
                    }
                    samples.resolve(pixels, across, fine);
                });
            }
        });
    }
}

/// The samples of some whole rows: a colour, and how near it is.
struct Samples {
    width: usize,
    first: usize,
    tall: usize,
    near: Vec<f32>,
    colour: Vec<[u8; 3]>,
}

impl Samples {
    fn new(width: usize, first: usize, tall: usize) -> Samples {
        Samples {
            width,
            first,
            tall,
            near: vec![0.0; width * tall],
            colour: vec![[0; 3]; width * tall],
        }
    }

    /// Lays the samples that hit something over the pixels.
    fn resolve(&self, pixels: &mut [u32], across: usize, fine: usize) {
        for (y, row) in pixels.chunks_mut(across).enumerate() {
            for (x, pixel) in row.iter_mut().enumerate() {
                let (mut hits, mut sum) = (0u32, [0u32; 3]);
                for sy in 0..fine {
                    for sx in 0..fine {
                        let at = (y * fine + sy) * self.width + x * fine + sx;
                        if self.near[at] > 0.0 {
                            hits += 1;
                            for (s, c) in sum.iter_mut().zip(self.colour[at]) {
                                *s += u32::from(c);
                            }
                        }
                    }
                }
                if hits == 0 {
                    continue;
                }
                let all = (fine * fine) as u32;
                let under = [*pixel >> 16 & 0xff, *pixel >> 8 & 0xff, *pixel & 0xff];
                let mix = |k: usize| (sum[k] + under[k] * (all - hits)) / all;
                *pixel = mix(0) << 16 | mix(1) << 8 | mix(2);
            }
        }
    }
}

/// A mesh as the camera has it.
struct Seen<'a> {
    solid: &'a Solid,
    /// Each point on screen, and one over its depth; 0 for a point behind
    /// the near plane.
    at: Vec<V3>,
    /// Each point's normal in the camera's axes.
    facing: Vec<V3>,
}

impl<'a> Seen<'a> {
    fn new(solid: &'a Solid, normals: &[V3], projector: &Projector) -> Seen<'a> {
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
        Seen { solid, at, facing }
    }

    fn draw(&self, out: &mut Samples) {
        let colours = &self.solid.colours;
        let grey = [0.45f32; 3];
        for t in self.solid.triangles.iter() {
            let [a, b, c] = t.map(|i| self.at[i as usize]);
            if a[2] <= 0.0 || b[2] <= 0.0 || c[2] <= 0.0 {
                continue;
            }
            let area = (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
            if area.abs() < 1e-6 {
                continue;
            }
            let low = |k: usize| a[k].min(b[k]).min(c[k]);
            let high = |k: usize| a[k].max(b[k]).max(c[k]);
            let x0 = (low(0) - 0.5).ceil().max(0.0) as usize;
            let x1 = ((high(0) - 0.5).floor() + 1.0).clamp(0.0, out.width as f32) as usize;
            let y0 = ((low(1) - 0.5).ceil().max(0.0) as usize).max(out.first);
            let y1 = ((high(1) - 0.5).floor() + 1.0).max(0.0) as usize;
            let y1 = y1.min(out.first + out.tall);
            if x0 >= x1 || y0 >= y1 {
                continue;
            }
            let n = t.map(|i| self.facing[i as usize]);
            let paint = t.map(|i| match colours.len() {
                0 => grey,
                1 => colours[0],
                _ => colours.get(i as usize).copied().unwrap_or(grey),
            });
            let over = 1.0 / area;
            for y in y0..y1 {
                let py = y as f32 + 0.5;
                for x in x0..x1 {
                    let px = x as f32 + 0.5;
                    let u = ((b[0] - px) * (c[1] - py) - (b[1] - py) * (c[0] - px)) * over;
                    let v = ((c[0] - px) * (a[1] - py) - (c[1] - py) * (a[0] - px)) * over;
                    let w = 1.0 - u - v;
                    if u < 0.0 || v < 0.0 || w < 0.0 {
                        continue;
                    }
                    let near = u * a[2] + v * b[2] + w * c[2];
                    let at = (y - out.first) * out.width + x;
                    if near <= out.near[at] {
                        continue;
                    }
                    out.near[at] = near;
                    let blend = |p: &[V3; 3], k: usize| u * p[0][k] + v * p[1][k] + w * p[2][k];
                    let normal = unit([0, 1, 2].map(|k| blend(&n, k)));
                    out.colour[at] = shade(normal, [0, 1, 2].map(|k| blend(&paint, k)));
                }
            }
        }
    }
}

/// A surface facing `n`, in the camera's axes, under a key light over the
/// left shoulder, a cool fill from the right and a rim from behind.
fn shade(n: V3, paint: V3) -> [u8; 3] {
    // Both sides are lit: a sheet has no back.
    let n = if n[2] < 0.0 { n.map(|v| -v) } else { n };
    let key = dot(n, unit([-0.45, 0.7, 0.62])).max(0.0);
    let fill = dot(n, unit([0.8, 0.1, 0.45])).max(0.0);
    let rim = (1.0 - n[2]).powi(3);
    let shine = dot(n, unit([-0.24, 0.38, 0.9])).max(0.0).powi(48) * 0.18;
    let light = [
        0.14 + 0.92 * key + 0.16 * fill,
        0.15 + 0.88 * key + 0.20 * fill,
        0.17 + 0.82 * key + 0.28 * fill,
    ];
    [0, 1, 2].map(|k| {
        let linear = paint[k].max(0.0) * light[k] + shine + rim * 0.10;
        (display(linear) * 255.0 + 0.5) as u8
    })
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

    fn sheet(z: f32, colour: V3) -> Solid {
        Solid {
            points: Arc::new(vec![-1.0, -1.0, z, 1.0, -1.0, z, 1.0, 1.0, z, -1.0, 1.0, z]),
            triangles: Arc::new(vec![[0, 1, 2], [0, 2, 3]]),
            colours: Arc::new(vec![colour]),
        }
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
    fn a_mesh_across_the_eye_draws_what_is_in_front_and_does_not_panic() {
        let mut solids = Solids::default();
        solids.set(&[Solid {
            points: Arc::new(vec![0.0, 0.0, 9.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0]),
            triangles: Arc::new(vec![[0, 1, 2]]),
            colours: Arc::default(),
        }]);
        solids.draw(&mut Image::new(16, 16), &camera());
    }
}
