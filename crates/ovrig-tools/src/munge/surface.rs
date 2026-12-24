//! A mesh's faces ready for a hand: what is under a ray, what is within
//! reach of a point, who a point's neighbours are.
//!
//! The faces hang in a tree of boxes. Moving some points changes no
//! topology, so a stroke refits only the boxes over the faces it moved and
//! the ones above them, and a mesh of a million points answers in
//! microseconds. The points are the caller's: every call is handed the
//! buffer they are in, xyz after xyz.

/// Faces in a leaf.
const LEAF: usize = 32;

type V3 = [f32; 3];

fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn dot(a: V3, b: V3) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: V3, b: V3) -> V3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

/// `a` at length one, or nought where it has none.
pub fn unit(a: V3) -> V3 {
    let l = dot(a, a).sqrt();
    if l > 1e-20 {
        [a[0] / l, a[1] / l, a[2] / l]
    } else {
        [0.0; 3]
    }
}

/// Point `i` of a buffer.
pub fn point(points: &[f32], i: u32) -> V3 {
    let at = i as usize * 3;
    [points[at], points[at + 1], points[at + 2]]
}

#[derive(Clone, Copy, Debug)]
struct Node {
    low: V3,
    high: V3,
    /// A leaf's faces in `order`, or an inner node's first child (the
    /// other follows it).
    first: u32,
    /// A leaf's faces, or 0.
    count: u32,
    parent: u32,
}

/// Where a ray met a mesh.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Met {
    /// The face.
    pub face: u32,
    /// The point on it.
    pub at: V3,
    /// Its normal, facing the ray.
    pub normal: V3,
    /// How far along the ray, in its direction's lengths.
    pub distance: f32,
}

/// A mesh's faces in a tree, with who touches whom.
#[derive(Debug, Default)]
pub struct Surface {
    /// Where each face starts in `corners`, and one past the last.
    starts: Vec<u32>,
    corners: Vec<u32>,
    /// Where each point's faces start in `faces`, and one past the last.
    point_starts: Vec<u32>,
    faces: Vec<u32>,
    nodes: Vec<Node>,
    order: Vec<u32>,
    leaf_of: Vec<u32>,
    /// Stamps for what a search has already seen.
    seen: Vec<u32>,
    stamp: u32,
}

impl Surface {
    /// Builds the tree. `None` when a face names a point there is none of.
    pub fn new(points: &[f32], counts: &[u32], indices: &[u32]) -> Option<Surface> {
        let point_count = points.len() / 3;
        let mut starts = Vec::with_capacity(counts.len() + 1);
        let mut at = 0u32;
        starts.push(0);
        for count in counts {
            at = at.checked_add(*count)?;
            starts.push(at);
        }
        if at as usize != indices.len() || indices.iter().any(|i| *i as usize >= point_count) {
            return None;
        }
        // Each point's faces, by counting.
        let mut point_starts = vec![0u32; point_count + 1];
        for i in indices {
            point_starts[*i as usize + 1] += 1;
        }
        for i in 0..point_count {
            point_starts[i + 1] += point_starts[i];
        }
        let mut next = point_starts.clone();
        let mut faces = vec![0u32; indices.len()];
        for face in 0..counts.len() {
            for corner in starts[face]..starts[face + 1] {
                let slot = &mut next[indices[corner as usize] as usize];
                faces[*slot as usize] = face as u32;
                *slot += 1;
            }
        }
        let mut surface = Surface {
            starts,
            corners: indices.to_vec(),
            point_starts,
            faces,
            nodes: Vec::new(),
            order: (0..counts.len() as u32).collect(),
            leaf_of: vec![0; counts.len()],
            seen: vec![0; point_count.max(counts.len())],
            stamp: 0,
        };
        surface.plant(points);
        Some(surface)
    }

    /// Faces in the mesh.
    pub fn face_count(&self) -> usize {
        self.starts.len().saturating_sub(1)
    }

    /// The box round everything.
    pub fn bounds(&self) -> Option<(V3, V3)> {
        self.nodes
            .first()
            .filter(|_| !self.order.is_empty())
            .map(|n| (n.low, n.high))
    }

    /// A face's points in order.
    pub fn face(&self, face: u32) -> &[u32] {
        let face = face as usize;
        &self.corners[self.starts[face] as usize..self.starts[face + 1] as usize]
    }

    /// The faces a point is a corner of.
    pub fn faces_of(&self, i: u32) -> &[u32] {
        let i = i as usize;
        &self.faces[self.point_starts[i] as usize..self.point_starts[i + 1] as usize]
    }

    fn plant(&mut self, points: &[f32]) {
        let centres: Vec<V3> = (0..self.face_count() as u32)
            .map(|f| {
                let corners = self.face(f);
                let mut sum = [0.0f32; 3];
                for c in corners {
                    let p = point(points, *c);
                    for k in 0..3 {
                        sum[k] += p[k];
                    }
                }
                sum.map(|v| v / corners.len().max(1) as f32)
            })
            .collect();
        let empty = Node {
            low: [0.0; 3],
            high: [0.0; 3],
            first: 0,
            count: 0,
            parent: u32::MAX,
        };
        let mut order = std::mem::take(&mut self.order);
        self.nodes.push(empty);
        let mut open = vec![(0usize, 0usize, order.len())];
        while let Some((node, from, to)) = open.pop() {
            if to - from <= LEAF {
                self.nodes[node].first = from as u32;
                self.nodes[node].count = (to - from) as u32;
                for f in &order[from..to] {
                    self.leaf_of[*f as usize] = node as u32;
                }
                continue;
            }
            // Halved across the longest side of the box round the centres.
            let (mut low, mut high) = ([f32::INFINITY; 3], [f32::NEG_INFINITY; 3]);
            for f in &order[from..to] {
                let c = centres[*f as usize];
                for k in 0..3 {
                    low[k] = low[k].min(c[k]);
                    high[k] = high[k].max(c[k]);
                }
            }
            let side = (0..3)
                .max_by(|a, b| (high[*a] - low[*a]).total_cmp(&(high[*b] - low[*b])))
                .unwrap_or(0);
            let half = (to - from) / 2;
            order[from..to].select_nth_unstable_by(half, |a, b| {
                centres[*a as usize][side].total_cmp(&centres[*b as usize][side])
            });
            let child = self.nodes.len();
            self.nodes[node].first = child as u32;
            for _ in 0..2 {
                self.nodes.push(Node {
                    parent: node as u32,
                    ..empty
                });
            }
            open.push((child, from, from + half));
            open.push((child + 1, from + half, to));
        }
        self.order = order;
        self.refit(points);
    }

    fn fit(&mut self, node: usize, points: &[f32]) {
        let Node { first, count, .. } = self.nodes[node];
        let (mut low, mut high) = ([f32::INFINITY; 3], [f32::NEG_INFINITY; 3]);
        if count > 0 {
            for f in &self.order[first as usize..(first + count) as usize] {
                for c in self.face(*f) {
                    let p = point(points, *c);
                    for k in 0..3 {
                        low[k] = low[k].min(p[k]);
                        high[k] = high[k].max(p[k]);
                    }
                }
            }
        } else if (first as usize) > node {
            for child in [first as usize, first as usize + 1] {
                for k in 0..3 {
                    low[k] = low[k].min(self.nodes[child].low[k]);
                    high[k] = high[k].max(self.nodes[child].high[k]);
                }
            }
        }
        self.nodes[node].low = low;
        self.nodes[node].high = high;
    }

    /// Fits every box to where the points are now.
    pub fn refit(&mut self, points: &[f32]) {
        // A child always comes after its parent.
        for node in (0..self.nodes.len()).rev() {
            self.fit(node, points);
        }
    }

    /// Fits the boxes over the faces of these points alone.
    pub fn refit_about(&mut self, points: &[f32], moved: &[u32]) {
        let mut due: Vec<u32> = Vec::new();
        for i in moved {
            for f in self.faces_of(*i) {
                due.push(self.leaf_of[*f as usize]);
            }
        }
        due.sort_unstable();
        due.dedup();
        // Children before parents: the highest index first.
        let mut heap: std::collections::BinaryHeap<u32> = due.into();
        let mut last = u32::MAX;
        while let Some(node) = heap.pop() {
            if node == last {
                continue;
            }
            last = node;
            self.fit(node as usize, points);
            let parent = self.nodes[node as usize].parent;
            if parent != u32::MAX {
                heap.push(parent);
            }
        }
    }

    /// The nearest face a ray meets, from either side.
    pub fn cast(&self, points: &[f32], origin: V3, direction: V3) -> Option<Met> {
        let inverse = direction.map(|d| 1.0 / d);
        let mut best: Option<Met> = None;
        let mut near = f32::INFINITY;
        let mut open: Vec<u32> = if self.order.is_empty() {
            vec![]
        } else {
            vec![0]
        };
        while let Some(node) = open.pop() {
            let n = &self.nodes[node as usize];
            if !enters(n, origin, inverse).is_some_and(|t| t < near) {
                continue;
            }
            if n.count == 0 {
                // The nearer child last, so it is looked in first.
                let (a, b) = (n.first, n.first + 1);
                let at = |c: u32| {
                    enters(&self.nodes[c as usize], origin, inverse).unwrap_or(f32::INFINITY)
                };
                open.extend(if at(a) < at(b) { [b, a] } else { [a, b] });
                continue;
            }
            for f in &self.order[n.first as usize..(n.first + n.count) as usize] {
                let corners = self.face(*f);
                for k in 2..corners.len() {
                    let [a, b, c] =
                        [corners[0], corners[k - 1], corners[k]].map(|i| point(points, i));
                    let Some(t) = meets(origin, direction, a, b, c).filter(|t| *t < near) else {
                        continue;
                    };
                    near = t;
                    let normal = unit(cross(sub(b, a), sub(c, a)));
                    best = Some(Met {
                        face: *f,
                        at: [0, 1, 2].map(|k| origin[k] + direction[k] * t),
                        normal: if dot(normal, direction) > 0.0 {
                            normal.map(|v| -v)
                        } else {
                            normal
                        },
                        distance: t,
                    });
                }
            }
        }
        best
    }

    /// The points within `radius` of a place, each with how far off it is.
    pub fn within(&mut self, points: &[f32], centre: V3, radius: f32) -> Vec<(u32, f32)> {
        self.stamp = self.stamp.wrapping_add(1);
        if self.stamp == 0 {
            self.seen.fill(0);
            self.stamp = 1;
        }
        let square = radius * radius;
        let mut out = Vec::new();
        let mut open: Vec<u32> = if self.order.is_empty() {
            vec![]
        } else {
            vec![0]
        };
        while let Some(node) = open.pop() {
            let n = self.nodes[node as usize];
            let off: f32 = (0..3)
                .map(|k| (n.low[k] - centre[k]).max(centre[k] - n.high[k]).max(0.0))
                .map(|d| d * d)
                .sum();
            if off > square {
                continue;
            }
            if n.count == 0 {
                open.extend([n.first, n.first + 1]);
                continue;
            }
            for at in n.first..n.first + n.count {
                let f = self.order[at as usize] as usize;
                for c in self.starts[f]..self.starts[f + 1] {
                    let i = self.corners[c as usize];
                    if std::mem::replace(&mut self.seen[i as usize], self.stamp) == self.stamp {
                        continue;
                    }
                    let d = sub(point(points, i), centre);
                    let far = dot(d, d);
                    if far <= square {
                        out.push((i, far.sqrt()));
                    }
                }
            }
        }
        out
    }

    /// The middle of the points an edge away from one, or the point itself
    /// where nothing touches it.
    pub fn middle(&self, points: &[f32], i: u32) -> V3 {
        let (mut sum, mut count) = ([0.0f32; 3], 0u32);
        for f in self.faces_of(i) {
            let corners = self.face(*f);
            let n = corners.len();
            let Some(at) = corners.iter().position(|c| *c == i) else {
                continue;
            };
            for j in [corners[(at + 1) % n], corners[(at + n - 1) % n]] {
                let p = point(points, j);
                for k in 0..3 {
                    sum[k] += p[k];
                }
                count += 1;
            }
        }
        if count == 0 {
            point(points, i)
        } else {
            sum.map(|v| v / count as f32)
        }
    }

    /// A point's normal, its faces weighed by their size.
    pub fn normal(&self, points: &[f32], i: u32) -> V3 {
        let mut sum = [0.0f32; 3];
        for f in self.faces_of(i) {
            let corners = self.face(*f);
            for k in 2..corners.len() {
                let [a, b, c] = [corners[0], corners[k - 1], corners[k]].map(|c| point(points, c));
                let n = cross(sub(b, a), sub(c, a));
                for k in 0..3 {
                    sum[k] += n[k];
                }
            }
        }
        unit(sum)
    }

    /// A frame that turns with the surface at a point: its normal, the way
    /// to its first neighbour along the surface, and what is square to
    /// both, all as long as the edges about it.
    pub fn frame(&self, points: &[f32], i: u32) -> Option<[V3; 3]> {
        let face = *self.faces_of(i).first()?;
        let corners = self.face(face);
        let at = corners.iter().position(|c| *c == i)?;
        let along = sub(
            point(points, corners[(at + 1) % corners.len()]),
            point(points, i),
        );
        let length = dot(along, along).sqrt();
        let normal = self.normal(points, i);
        let flat = dot(along, normal);
        let x = unit([0, 1, 2].map(|k| along[k] - normal[k] * flat));
        if length <= 1e-12 || x == [0.0; 3] || normal == [0.0; 3] {
            return None;
        }
        let y = cross(normal, x);
        Some([x, y, normal].map(|v| v.map(|c| c * length)))
    }
}

/// Where a ray enters a node's box, or `None` for a miss.
fn enters(n: &Node, origin: V3, inverse: V3) -> Option<f32> {
    let (mut near, mut far) = (0.0f32, f32::INFINITY);
    for k in 0..3 {
        let a = (n.low[k] - origin[k]) * inverse[k];
        let b = (n.high[k] - origin[k]) * inverse[k];
        // A ray in the plane of a side gives no number: the side does not
        // decide then.
        if a.is_nan() || b.is_nan() {
            continue;
        }
        near = near.max(a.min(b));
        far = far.min(a.max(b));
    }
    (near <= far).then_some(near)
}

fn meets(origin: V3, direction: V3, a: V3, b: V3, c: V3) -> Option<f32> {
    let (e1, e2) = (sub(b, a), sub(c, a));
    let p = cross(direction, e2);
    let det = dot(e1, p);
    if det.abs() < 1e-20 {
        return None;
    }
    let s = sub(origin, a);
    let u = dot(s, p) / det;
    let q = cross(s, e1);
    let v = dot(direction, q) / det;
    let t = dot(e2, q) / det;
    (u >= 0.0 && v >= 0.0 && u + v <= 1.0 && t > 0.0).then_some(t)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A sheet of `n` by `n` points a unit apart on the ground.
    pub(crate) fn sheet(n: u32) -> (Vec<f32>, Vec<u32>, Vec<u32>) {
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
        (points, vec![4; ((n - 1) * (n - 1)) as usize], indices)
    }

    #[test]
    fn a_ray_meets_the_face_under_it_from_either_side() {
        let (points, counts, indices) = sheet(40);
        let surface = Surface::new(&points, &counts, &indices).unwrap();
        for (x, z) in [(0.3, 0.2), (17.5, 30.25), (38.9, 38.9)] {
            for (y, down) in [(5.0, -1.0), (-5.0, 1.0)] {
                let met = surface.cast(&points, [x, y, z], [0.0, down, 0.0]).unwrap();
                assert_eq!(met.face, z as u32 * 39 + x as u32);
                assert!((met.at[0] - x).abs() < 1e-5 && met.at[1].abs() < 1e-5);
                assert_eq!(met.normal[1], -down, "it faces the ray");
            }
        }
        assert!(surface
            .cast(&points, [50.0, 5.0, 5.0], [0.0, -1.0, 0.0])
            .is_none());
        assert!(surface
            .cast(&points, [5.0, 5.0, 5.0], [0.0, 1.0, 0.0])
            .is_none());
    }

    #[test]
    fn what_is_in_reach_is_what_measuring_every_point_says() {
        let (mut points, counts, indices) = sheet(50);
        let mut surface = Surface::new(&points, &counts, &indices).unwrap();
        let plain = |points: &[f32], c: V3, r: f32| -> Vec<u32> {
            (0..2500)
                .filter(|i| {
                    let d = sub(point(points, *i), c);
                    dot(d, d) <= r * r
                })
                .collect()
        };
        let check = |surface: &mut Surface, points: &[f32]| {
            for (c, r) in [
                ([25.0, 0.0, 25.0], 6.5),
                ([0.0, 3.0, 0.0], 4.0),
                ([80.0, 0.0, 0.0], 9.0),
                ([10.2, 0.4, 33.3], 0.1),
            ] {
                let mut found: Vec<u32> =
                    surface.within(points, c, r).iter().map(|p| p.0).collect();
                found.sort_unstable();
                assert_eq!(found, plain(points, c, r));
            }
        };
        check(&mut surface, &points);
        // A hill raised, and only the boxes about it fitted again.
        let hill: Vec<u32> = plain(&points, [25.0, 0.0, 25.0], 6.0);
        for i in &hill {
            points[*i as usize * 3 + 1] = 9.0;
        }
        surface.refit_about(&points, &hill);
        check(&mut surface, &points);
        let met = surface
            .cast(&points, [25.2, 20.0, 25.2], [0.0, -1.0, 0.0])
            .unwrap();
        assert!((met.at[1] - 9.0).abs() < 1e-4);
        assert_eq!(surface.bounds().unwrap().1[1], 9.0);
    }

    #[test]
    fn neighbours_normals_and_frames() {
        let (points, counts, indices) = sheet(5);
        let surface = Surface::new(&points, &counts, &indices).unwrap();
        // Twelve is the middle of the sheet.
        assert_eq!(surface.middle(&points, 12), [2.0, 0.0, 2.0]);
        assert_eq!(surface.faces_of(12).len(), 4);
        assert_eq!(surface.normal(&points, 12), [0.0, 1.0, 0.0]);
        let frame = surface.frame(&points, 12).unwrap();
        assert_eq!(frame[2], [0.0, 1.0, 0.0]);
        assert!((dot(frame[0], frame[1])).abs() < 1e-6);
    }

    #[test]
    fn a_mesh_that_names_a_point_it_lacks_is_no_surface() {
        assert!(Surface::new(&[0.0; 9], &[3], &[0, 1, 3]).is_none());
        assert!(Surface::new(&[0.0; 9], &[4], &[0, 1, 2]).is_none());
        let empty = Surface::new(&[], &[], &[]).unwrap();
        assert!(empty.bounds().is_none());
        assert!(empty.cast(&[], [0.0; 3], [0.0, 0.0, 1.0]).is_none());
    }
}
