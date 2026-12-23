//! The widgets' wires: guide lines placed by posed frames, cut where the
//! character is in front and found under a pointer, by the rules of the
//! controls' own wires ([`crate::control_wires`]). These keep where each
//! segment is in the world, which is what a drag takes hold of.

use crate::control_wires::{occlusion_key, pose_stamp, PICK_RADIUS, SELECTED_WIDTH, WIDTH};
use ovrig_scene::Scene;
use ovrig_types::{
    math::{self, Vec3},
    PathId, Rect, Rgba, Vec2,
};
use ovrig_viewport::ViewState;

/// One polyline to draw, in world space.
pub(crate) struct Placed {
    /// What the line belongs to: a control, or a widget.
    pub key: PathId,
    pub colour: Rgba,
    pub points: Vec<Vec3>,
}

/// A wire as last drawn: the window-pixel segments of one key.
#[derive(Clone, Debug)]
pub(crate) struct Drawn {
    pub key: PathId,
    pub colour: Rgba,
    pub segments: Vec<(Vec2, Vec2)>,
    /// The same segments in world space.
    pub world: Vec<(Vec3, Vec3)>,
    pub bounds: Rect,
}

impl Drawn {
    /// The bounds with the reach of a tap around them.
    pub fn claim(&self) -> Rect {
        let pad = Vec2::new(PICK_RADIUS, PICK_RADIUS);
        Rect {
            min: Vec2::new(self.bounds.min.x - pad.x, self.bounds.min.y - pad.y),
            max: Vec2::new(self.bounds.max.x + pad.x, self.bounds.max.y + pad.y),
        }
    }

    /// How far off the wire a window pixel is and the nearest place on it,
    /// in world space, within the pick radius.
    pub fn under(&self, position: Vec2) -> Option<(f32, Vec3)> {
        let near = self.claim();
        if position.x < near.min.x
            || position.x > near.max.x
            || position.y < near.min.y
            || position.y > near.max.y
        {
            return None;
        }
        let mut best: Option<(f32, Vec3)> = None;
        for ((a, b), (from, to)) in self.segments.iter().zip(&self.world) {
            let (t, distance) = nearest(position, *a, *b);
            if distance <= PICK_RADIUS && !matches!(best, Some((d, _)) if d <= distance) {
                let along = math::scaled(math::sub(*to, *from), t as f64);
                best = Some((distance, math::add(*from, along)));
            }
        }
        best
    }
}

/// The wires on screen.
#[derive(Default)]
pub(crate) struct Wires {
    pub drawn: Vec<Drawn>,
    /// Which segment middles the character hides, and what they were
    /// worked out for.
    occlusion: Option<(u64, Vec<bool>)>,
}

/// How far along a segment is nearest a point, 0 to 1, and how far off, in
/// pixels.
pub(crate) fn nearest(p: Vec2, a: Vec2, b: Vec2) -> (f32, f32) {
    let (dx, dy) = (b.x - a.x, b.y - a.y);
    let length = dx * dx + dy * dy;
    let t = if length > 0.0 {
        (((p.x - a.x) * dx + (p.y - a.y) * dy) / length).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let (x, y) = (a.x + t * dx - p.x, a.y + t * dy - p.y);
    (t, (x * x + y * y).sqrt())
}

impl Wires {
    /// Projects the lines, leaving out the segments the character hides.
    /// Lines of one key that follow each other are one wire.
    pub fn project(&mut self, scene: &mut dyn Scene, view: &ViewState, placed: &[Placed]) {
        self.drawn.clear();
        let middles: Vec<Vec3> = placed
            .iter()
            .flat_map(|line| line.points.windows(2))
            .map(|w| math::scaled(math::add(w[0], w[1]), 0.5))
            .collect();
        let eye = view.eye();
        let key = occlusion_key(eye, &middles, pose_stamp(view));
        if self.occlusion.as_ref().map(|o| o.0) != Some(key) {
            self.occlusion = Some((key, scene.touch_occluded(eye, &middles)));
        }
        let covered = self
            .occlusion
            .as_ref()
            .map(|o| o.1.as_slice())
            .unwrap_or(&[]);

        let projector = view.projector();
        let offset = view.rect.min;
        let at = |s: [f64; 2]| Vec2::new(s[0] as f32 + offset.x, s[1] as f32 + offset.y);
        let mut next = 0;
        for line in placed {
            let first = next;
            next += line.points.len().saturating_sub(1);
            let mut segments = Vec::new();
            let mut world = Vec::new();
            for (i, w) in line.points.windows(2).enumerate() {
                if covered.get(first + i).copied().unwrap_or(false) {
                    continue;
                }
                if let Some((a, b)) = projector.segment(w[0], w[1]) {
                    segments.push((at(a), at(b)));
                    world.push((w[0], w[1]));
                }
            }
            let Some(start) = segments.first() else {
                continue;
            };
            let mut bounds = Rect {
                min: start.0,
                max: start.0,
            };
            for (a, b) in &segments {
                for p in [a, b] {
                    bounds.min = Vec2::new(bounds.min.x.min(p.x), bounds.min.y.min(p.y));
                    bounds.max = Vec2::new(bounds.max.x.max(p.x), bounds.max.y.max(p.y));
                }
            }
            match self.drawn.last_mut() {
                Some(d) if d.key == line.key => {
                    d.segments.extend(segments);
                    d.world.extend(world);
                    d.bounds = Rect {
                        min: Vec2::new(
                            d.bounds.min.x.min(bounds.min.x),
                            d.bounds.min.y.min(bounds.min.y),
                        ),
                        max: Vec2::new(
                            d.bounds.max.x.max(bounds.max.x),
                            d.bounds.max.y.max(bounds.max.y),
                        ),
                    };
                }
                _ => self.drawn.push(Drawn {
                    key: line.key,
                    colour: line.colour,
                    segments,
                    world,
                    bounds,
                }),
            }
        }
    }
}

/// How a wire is drawn: wider and brighter when it is lit.
pub(crate) fn style(colour: Rgba, lit: bool) -> (f32, Rgba) {
    if !lit {
        return (WIDTH, colour);
    }
    let lift = |v: f32| v + (1.0 - v) * 0.5;
    (
        SELECTED_WIDTH,
        Rgba::new(lift(colour.r), lift(colour.g), lift(colour.b), 1.0),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn distance_to_a_segment_clamps_at_its_ends() {
        let (a, b) = (Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0));
        assert_eq!(nearest(Vec2::new(5.0, 3.0), a, b), (0.5, 3.0));
        assert_eq!(nearest(Vec2::new(13.0, 4.0), a, b), (1.0, 5.0));
    }
}
