//! The ring the brush makes on the surface.

use super::{go, moved, Stage, Tone, BODY};
use crate::ink::{faded, Ink};
use crate::{layers, theme, Icon, Spring};
use ovrig_types::draw::DrawList;
use ovrig_types::Vec2;

/// How the ring lies on the surface, as the tool projects it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RingState<'a> {
    /// The brush's reach on the surface, on screen, closed.
    pub reach: &'a [Vec2],
    /// The part that is in full force, inside it.
    pub firm: &'a [Vec2],
    /// The middle of the brush on the surface.
    pub centre: Vec2,
    /// What it does here. [`Tone::Refused`] crosses the ring out.
    pub tone: Tone,
    /// The icon of what a held button makes of the brush.
    pub mode: Option<Icon>,
    /// Where a brush that pulls took hold.
    pub pulled_from: Option<Vec2>,
}

/// The ring, which gives a little when a stroke lands.
#[derive(Clone, Debug)]
pub struct BrushRing {
    land: Spring,
}

impl Default for BrushRing {
    fn default() -> BrushRing {
        BrushRing {
            land: Spring::new(1.0).lively(),
        }
    }
}

impl BrushRing {
    /// A stroke was drawn: the ring springs.
    pub fn landed(&mut self) {
        self.land.put(1.14);
    }

    /// Moves the ring on by `dt` seconds.
    pub fn step(&mut self, dt: f32, stage: &Stage) {
        go(&mut self.land, 1.0, dt, stage.calm);
    }

    /// Draws the ring.
    pub fn draw(&self, list: &mut DrawList, stage: &Stage, state: &RingState<'_>) {
        if !stage.reachable() || state.reach.len() < 2 {
            return;
        }
        let centre = state.centre;
        let grown = self.land.at;
        let about = |p: Vec2| {
            Vec2::new(
                centre.x + (p.x - centre.x) * grown,
                centre.y + (p.y - centre.y) * grown,
            )
        };
        let colour = state.tone.colour();
        let reach = || state.reach.iter().map(|p| about(*p));
        let mut pen = Ink {
            list,
            alpha: 1.0,
            layer: layers::HANDLES,
        };
        pen.ribbon(reach().map(|p| moved(p, 1.0, 1.5)), 2.4, theme::HALO);
        if state.tone == Tone::Refused {
            pen.ribbon(reach(), 2.0, colour);
            for (shift, ink) in [(1.0, theme::HALO), (0.0, colour)] {
                for side in [-7.0, 7.0] {
                    let from = moved(centre, side + shift, -7.0 + shift);
                    let to = moved(centre, shift - side, 7.0 + shift);
                    pen.path([from, to], 2.0, ink);
                }
            }
            return;
        }
        let line = if stage.stroke.is_some() { 2.2 } else { 1.8 };
        pen.ribbon(reach(), line, colour);
        let firm = state.firm.iter().map(|p| about(*p));
        pen.ribbon(firm, 1.0, faded(colour, 0.42));
        if let Some(from) = state.pulled_from {
            pen.path([from, centre], 1.5, colour);
            pen.disc(from, 2.6, colour);
        }
        pen.disc(centre, 3.4, theme::HALO);
        pen.disc(centre, 2.4, theme::TEXT);
        if let Some(icon) = state.mode {
            // On the ring where the hand is not: up, and toward the bead.
            let away = |p: &Vec2| (centre.x - p.x) * stage.inward() + (centre.y - p.y);
            let far = |a: &Vec2, b: &Vec2| away(a).total_cmp(&away(b));
            let at = about(state.reach.iter().copied().max_by(far).unwrap_or(centre));
            let mut pen = Ink {
                list: pen.list,
                alpha: 1.0,
                layer: layers::HUD,
            };
            pen.bead(at, 13.0, &theme::GLASS_PILL);
            pen.disc(at, 12.0, faded(BODY, 0.6));
            pen.icon(icon, at, 14.0, colour);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::testing::{stage, stages, PANES};
    use super::super::Hand;
    use super::*;
    use ovrig_types::draw::PrimKind;
    use std::f32::consts::TAU;

    const CENTRE: Vec2 = Vec2::new(600.0, 400.0);

    fn round(radius: f32) -> Vec<Vec2> {
        (0..=48)
            .map(|n| {
                let (s, c) = (n as f32 / 48.0 * TAU).sin_cos();
                moved(CENTRE, c * radius, s * radius * 0.7)
            })
            .collect()
    }

    fn drawn(ring: &BrushRing, stage: &Stage, tone: Tone, mode: Option<Icon>) -> DrawList {
        let mut list = DrawList::default();
        let state = RingState {
            reach: &round(50.0),
            firm: &round(17.0),
            centre: CENTRE,
            tone,
            mode,
            pulled_from: None,
        };
        ring.draw(&mut list, stage, &state);
        list
    }

    #[test]
    fn each_tone_has_its_colour_and_a_mode_or_a_refusal_is_a_picture_too() {
        for stage in stages() {
            let ring = BrushRing::default();
            let plain = drawn(&ring, &stage, Tone::Adds, None);
            let mut seen = Vec::new();
            for tone in [Tone::Adds, Tone::Takes, Tone::Evens, Tone::Refused] {
                let list = drawn(&ring, &stage, tone, None);
                assert!(list.prims.iter().any(|p| p.fill == tone.colour()));
                assert!(!seen.contains(&tone.colour()));
                seen.push(tone.colour());
            }
            let pairs = |list: &DrawList| list.prims.iter().filter(|p| p.count == 2).count();
            assert_eq!(pairs(&plain), 0);
            assert_eq!(
                pairs(&drawn(&ring, &stage, Tone::Refused, None)),
                4,
                "a cross"
            );
            let flipped = drawn(&ring, &stage, Tone::Takes, Some(Icon::Flip));
            let badge = flipped
                .prims
                .iter()
                .find(|p| p.kind == PrimKind::GlassRect)
                .unwrap();
            let x = badge.bounds[0] + badge.bounds[2] * 0.5;
            // On the side the drawing hand does not cover.
            assert_eq!(x < CENTRE.x, stage.dock.hand == Hand::Right);
            assert!(badge.bounds[1] < CENTRE.y);
        }
    }

    #[test]
    fn it_springs_when_a_stroke_lands_unless_motion_is_unwanted() {
        let stage = stage(PANES[0], Hand::Right);
        let widest = |ring: &BrushRing| {
            let list = drawn(ring, &stage, Tone::Adds, None);
            list.points.iter().step_by(2).fold(0.0f32, |m, x| m.max(*x)) - CENTRE.x
        };
        let mut ring = BrushRing::default();
        let rest = widest(&ring);
        ring.landed();
        assert!((widest(&ring) - 1.0) / (rest - 1.0) > 1.13);
        for _ in 0..60 {
            ring.step(1.0 / 60.0, &stage);
        }
        assert_eq!(widest(&ring), rest);
        ring.landed();
        let calm = Stage {
            calm: true,
            ..stage
        };
        ring.step(1.0 / 60.0, &calm);
        assert_eq!(widest(&ring), rest);
    }

    #[test]
    fn it_is_not_there_under_a_menu_or_off_the_surface() {
        let stage = stage(PANES[0], Hand::Right);
        let ring = BrushRing::default();
        let under = Stage {
            menu: true,
            ..stage
        };
        assert!(drawn(&ring, &under, Tone::Adds, None).prims.is_empty());
        let mut list = DrawList::default();
        let state = RingState {
            reach: &[],
            firm: &[],
            centre: CENTRE,
            tone: Tone::Adds,
            mode: None,
            pulled_from: None,
        };
        ring.draw(&mut list, &stage, &state);
        assert!(list.prims.is_empty());
    }
}
