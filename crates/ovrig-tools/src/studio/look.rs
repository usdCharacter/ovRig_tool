//! What the brush draws over the scene: its ring on the surface, and the
//! joints a hand can choose from.

use super::brush::FIRM;
use ovrig_overlay::ink::{faded, mixed, Ink, BODY, NONE, TEXT};
use ovrig_overlay::{layers, theme};
use ovrig_types::draw::DrawList;
use ovrig_types::math::{self, Vec3};
use ovrig_types::{font, Rect, Rgba, Vec2};
use ovrig_viewport::ViewState;

/// How near a joint's dot a hand chooses it.
pub const REACH: f32 = 22.0;
/// The name over the hand that chooses.
const OVER: f32 = 46.0;

/// The ring a brush `size` pixels round makes on the surface, and the ring
/// of its firm part, on screen: in the surface's own plane, tipped toward
/// the eye enough that it never closes to a line.
pub fn rings(view: &ViewState, centre: Vec3, normal: Vec3, size: f32) -> [Vec<Vec2>; 2] {
    let toward = math::normalize(math::sub(view.eye(), centre));
    let side = if math::dot(normal, toward) < 0.0 {
        -0.8
    } else {
        0.8
    };
    let lean = math::normalize(math::add(
        math::scaled(normal, side),
        math::scaled(toward, 0.45),
    ));
    let aside = if lean[1].abs() < 0.9 {
        [0.0, 1.0, 0.0]
    } else {
        [1.0, 0.0, 0.0]
    };
    let x = math::normalize(math::cross(aside, lean));
    let y = math::cross(lean, x);
    let radius = f64::from(size) * view.units_per_pixel(centre);
    let projector = view.projector();
    let corner = view.rect.min;
    [1.0, f64::from(FIRM)].map(|part| {
        (0..=64)
            .filter_map(|i| {
                let (sin, cos) = (f64::from(i % 64) / 64.0 * std::f64::consts::TAU).sin_cos();
                let out = math::add(math::scaled(x, cos), math::scaled(y, sin));
                let at = math::add(centre, math::scaled(out, radius * part));
                let q = projector.project(at)?;
                Some(Vec2::new(q[0] as f32 + corner.x, q[1] as f32 + corner.y))
            })
            .collect()
    })
}

/// Marks points that no brush can move here.
pub fn draw_stuck(list: &mut DrawList, points: &[Vec2]) {
    const ARM: f32 = 2.5;
    let mut ink = Ink {
        list,
        alpha: 0.6,
        layer: layers::HANDLES,
    };
    for at in points {
        for way in [-ARM, ARM] {
            let ends = [
                Vec2::new(at.x - ARM, at.y - way),
                Vec2::new(at.x + ARM, at.y + way),
            ];
            ink.line(&ends, 1.4, ovrig_overlay::ink::GOING);
        }
    }
}

/// A joint a hand can choose.
#[derive(Clone, Copy, Debug)]
pub struct Dot {
    /// Which joint.
    pub joint: usize,
    /// Where it is on screen.
    pub at: Vec2,
    /// Its colour.
    pub hue: Rgba,
}

/// The joint whose dot is under a hand, if one is.
pub fn dot_at(dots: &[Dot], at: Vec2) -> Option<usize> {
    dots.iter()
        .map(|dot| (dot.at.distance(at), dot.joint))
        .filter(|(far, _)| *far <= REACH)
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, joint)| joint)
}

/// Draws the joints, the one `lit` larger by `swell`.
pub fn draw_dots(list: &mut DrawList, dots: &[Dot], lit: Option<usize>, swell: f32) {
    let mut pen = Ink {
        list,
        alpha: 1.0,
        layer: layers::HANDLES,
    };
    let last = dots.iter().filter(|dot| Some(dot.joint) == lit);
    let rest = dots.iter().filter(|dot| Some(dot.joint) != lit);
    for dot in rest.chain(last) {
        let on = Some(dot.joint) == lit;
        let radius = if on { 9.0 * (1.0 + 0.35 * swell) } else { 5.0 };
        pen.disc(dot.at, radius + 2.5, faded(BODY, 0.75));
        pen.disc(dot.at, radius, dot.hue);
        if on {
            pen.ring(dot.at, radius + 4.0, 2.0, theme::TEXT);
        }
    }
}

/// Draws a joint's name over the hand, inside the pane.
pub fn draw_name(list: &mut DrawList, pane: Rect, at: Vec2, name: &str, hue: Rgba) {
    let wide = font::width(name, 15.0) + 44.0;
    let x = (at.x - wide * 0.5)
        .min(pane.max.x - wide - 8.0)
        .max(pane.min.x + 8.0);
    let y = (at.y - OVER - 16.0).max(pane.min.y + 8.0);
    let rect = Rect::from_xywh(x, y, wide, 32.0);
    let mut pen = Ink {
        list,
        alpha: 1.0,
        layer: layers::EDITOR,
    };
    pen.dark_glass(rect, 16.0);
    let mut pen = pen.over(1, 1.0);
    pen.disc(Vec2::new(x + 17.0, y + 16.0), 6.0, hue);
    pen.rect(rect, 16.0, NONE, faded(mixed(hue, TEXT, 0.4), 0.5));
    pen.text_at(Vec2::new(x + 30.0, y + 16.0), 15.0, TEXT, name);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_nearest_dot_within_a_fingertip_is_the_one() {
        let dot = |joint, x| Dot {
            joint,
            at: Vec2::new(x, 0.0),
            hue: TEXT,
        };
        let dots = [dot(4, 0.0), dot(7, 30.0)];
        assert_eq!(dot_at(&dots, Vec2::new(16.0, 0.0)), Some(7));
        assert_eq!(dot_at(&dots, Vec2::new(-20.0, 0.0)), Some(4));
        assert_eq!(dot_at(&dots, Vec2::new(0.0, 23.0)), None);
    }
}
