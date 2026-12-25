//! Lines of equal weight on a mesh.
//!
//! They are worked out over the whole mesh, so not while a stroke is drawn
//! or the scene is away: the lines wait until the pen is up.

use crate::mesh_marks::MeshMarks;
use crate::ToolContext;
use ovrig_overlay::layers;
use ovrig_types::draw::DrawList;
use ovrig_types::math::{self, Vec3};
use ovrig_types::{MeshTopology, PathId, Rgba};

/// The weights there is a line at.
const LEVELS: [f32; 5] = [0.1, 0.3, 0.5, 0.7, 0.9];
const LINE: Rgba = Rgba::new(1.0, 1.0, 1.0, 0.85);

/// The lines on one mesh.
#[derive(Debug, Default)]
pub struct Contours {
    marks: MeshMarks,
    topology: Option<(PathId, u64, MeshTopology)>,
    /// The weights the lines are of, by their stamp.
    of: Option<(u64, usize)>,
    lines: Vec<[Vec3; 2]>,
    /// The middle of each, which is seen or hidden with it.
    middles: Vec<Vec3>,
}

/// The lines over faces' corners at the levels, each a segment across one
/// triangle.
fn lines(points: &[Vec3], topology: &MeshTopology, weights: &[f32]) -> Vec<[Vec3; 2]> {
    let mut out = Vec::new();
    let mut from = 0;
    for count in &topology.counts {
        let face = &topology.indices[from..from + *count as usize];
        from += *count as usize;
        for k in 2..face.len() {
            let corners = [face[0], face[k - 1], face[k]].map(|i| i as usize);
            if corners
                .iter()
                .any(|i| *i >= points.len() || *i >= weights.len())
            {
                continue;
            }
            let w = corners.map(|i| weights[i]);
            let (least, most) = (w[0].min(w[1]).min(w[2]), w[0].max(w[1]).max(w[2]));
            for level in LEVELS.iter().filter(|l| least < **l && most >= **l) {
                let mut ends = (0..3).filter_map(|e| {
                    let (a, b) = (e, (e + 1) % 3);
                    ((w[a] < *level) != (w[b] < *level)).then(|| {
                        let t = f64::from((level - w[a]) / (w[b] - w[a]));
                        let (a, b) = (points[corners[a]], points[corners[b]]);
                        math::add(a, math::scaled(math::sub(b, a), t))
                    })
                });
                if let (Some(a), Some(b)) = (ends.next(), ends.next()) {
                    out.push([a, b]);
                }
            }
        }
    }
    out
}

impl Contours {
    /// Works the lines out again when the weights, by their `stamp`, or the
    /// mesh's points are others.
    pub fn refresh(
        &mut self,
        ctx: &mut ToolContext<'_>,
        mesh: PathId,
        weights: &[f32],
        stamp: u64,
    ) {
        let epoch = ctx.session.structure_epoch;
        let had = |t: &(PathId, u64, MeshTopology)| (t.0, t.1) == (mesh, epoch);
        if !self.topology.as_ref().is_some_and(had) {
            self.topology = ctx
                .scene
                .mesh_topology(mesh)
                .map(|topology| (mesh, epoch, topology));
            self.of = None;
        }
        let read = self.marks.refresh(ctx, mesh);
        let of = Some((stamp, read));
        if self.of == of {
            return;
        }
        self.of = of;
        self.lines = match &self.topology {
            Some((_, _, topology)) => lines(&self.marks.points, topology, weights),
            None => Vec::new(),
        };
        self.middles = self
            .lines
            .iter()
            .map(|[a, b]| math::scaled(math::add(*a, *b), 0.5))
            .collect();
    }

    /// How many segments there are.
    pub fn len(&self) -> usize {
        self.lines.len()
    }

    /// Draws the ones the mesh does not hide.
    pub fn draw(&mut self, ctx: &mut ToolContext<'_>, list: &mut DrawList) {
        let stamp = self.of.map_or(0, |(stamp, _)| stamp);
        let hidden = self.marks.hidden(ctx, stamp, &self.middles);
        let projector = ctx.view.projector();
        let corner = ctx.view.rect.min;
        let on_screen = |p: Vec3| {
            projector
                .project(p)
                .map(|q| ovrig_types::Vec2::new(q[0] as f32 + corner.x, q[1] as f32 + corner.y))
        };
        for (i, [a, b]) in self.lines.iter().enumerate() {
            if hidden.get(i).copied().unwrap_or(false) {
                continue;
            }
            if let (Some(a), Some(b)) = (on_screen(*a), on_screen(*b)) {
                list.polyline(&[a, b], 1.4, LINE, layers::HANDLES);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_crosses_a_quad_where_the_weight_is_the_level() {
        let points = [
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [1.0, 1.0, 0.0],
            [0.0, 1.0, 0.0],
        ];
        let topology = MeshTopology {
            counts: vec![4],
            indices: vec![0, 1, 2, 3],
        };
        let found = lines(&points, &topology, &[0.0, 1.0, 1.0, 0.0]);
        // Two triangles, five levels.
        assert_eq!(found.len(), 10);
        for level in LEVELS {
            let on = |p: &Vec3| (p[0] - f64::from(level)).abs() < 1e-6;
            assert_eq!(found.iter().filter(|l| l.iter().all(on)).count(), 2);
        }
        assert!(lines(&points, &topology, &[1.0; 4]).is_empty());
        assert!(lines(&points, &topology, &[0.0; 3]).is_empty());
    }
}
