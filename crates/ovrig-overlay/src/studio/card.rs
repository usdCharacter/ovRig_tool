//! The weights under the pen, on a card beside it.

use super::{moved, Hand, Stage, BODY};
use crate::ink::{faded, Ink, SOFT};
use crate::{layers, theme};
use ovrig_types::draw::{DrawList, Glass};
use ovrig_types::{font, Rect, Rgba, Vec2};

/// The card's width.
pub const WIDTH: f32 = 206.0;
/// The most joints it names.
pub const ROWS: usize = 3;
/// A row's height.
const ROW: f32 = 19.0;
/// From the ring to the card.
const GAP: f32 = 18.0;
/// Kept free at the pane's sides.
const SIDE: f32 = 8.0;

/// One joint's weight.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CardRow<'a> {
    /// The joint's name.
    pub name: &'a str,
    /// Its colour among the joints.
    pub hue: Rgba,
    /// Its weight here.
    pub weight: f32,
    /// It is the joint being painted.
    pub painted: bool,
}

/// Where the card is for a brush `size` pixels round at `at`: up and to the
/// side the drawing hand is not on, and on the other side where the pane
/// ends first.
pub fn place(stage: &Stage, at: Vec2, size: f32, rows: usize) -> Rect {
    let pane = stage.pane;
    let height = rows.min(ROWS) as f32 * ROW + 13.0;
    let left = at.x - size - GAP - WIDTH;
    let right = at.x + size + GAP;
    let (least, most) = (pane.min.x + SIDE, pane.max.x - SIDE - WIDTH);
    let x = match stage.dock.hand {
        Hand::Right if left >= least => left,
        Hand::Left if right > most => left,
        _ => right,
    };
    let y = (at.y - size * 0.5 - height)
        .min(pane.max.y - SIDE - height)
        .max(pane.min.y + 56.0);
    Rect::from_xywh(x.min(most).max(least), y, WIDTH, height)
}

/// Draws the first [`ROWS`] of `rows`, heaviest first as they come.
pub fn draw(list: &mut DrawList, stage: &Stage, at: Vec2, size: f32, rows: &[CardRow<'_>]) {
    if !stage.reachable() || rows.is_empty() {
        return;
    }
    let card = place(stage, at, size, rows.len());
    let mut pen = Ink {
        list,
        alpha: 1.0,
        layer: layers::HUD,
    };
    let glass = Glass {
        rim: Rgba::new(1.0, 1.0, 1.0, 0.45),
        ..theme::GLASS_PANE
    };
    pen.glass(card, 10.0, &glass);
    let body = crate::ink::inset(card, 1.0);
    pen.rect(body, 9.0, faded(BODY, 0.62), theme::NONE);
    for (n, row) in rows.iter().take(ROWS).enumerate() {
        let y = card.min.y + 16.0 + n as f32 * ROW;
        let left = Vec2::new(card.min.x + 14.0, y);
        let (name, weight) = if row.painted {
            (theme::ACTIVE, theme::ACTIVE)
        } else {
            (theme::TEXT, SOFT)
        };
        pen.disc(left, 4.0, row.hue);
        let word = font::fit_name(row.name, 130.0, 12.0);
        pen.text_at(moved(left, 11.0, 0.0), 12.0, name, &word);
        let figure = format!("{:.3}", row.weight);
        let x = card.max.x - 10.0 - font::width(&figure, 12.0);
        pen.text_at(Vec2::new(x, y), 12.0, weight, &figure);
    }
}

#[cfg(test)]
mod tests {
    use super::super::testing::{stage, stages, PANES};
    use super::*;

    #[test]
    fn it_stays_on_the_pane_and_off_the_ring_wherever_the_pen_is() {
        for stage in stages() {
            let pane = stage.pane;
            for size in [10.0, 46.0, 160.0] {
                for nx in 0..=20 {
                    for ny in 0..=20 {
                        let at = Vec2::new(
                            pane.min.x + pane.width() * nx as f32 / 20.0,
                            pane.min.y + pane.height() * ny as f32 / 20.0,
                        );
                        let card = place(&stage, at, size, 3);
                        assert!(card.min.x >= pane.min.x && card.max.x <= pane.max.x);
                        assert!(card.min.y >= pane.min.y && card.max.y <= pane.max.y);
                        let clear = card.max.x <= at.x - size || card.min.x >= at.x + size;
                        assert!(clear, "{at:?} {size}");
                    }
                }
            }
            // With room it is on the side the hand is not.
            let card = place(&stage, Vec2::new(700.0, 500.0), 40.0, 3);
            assert_eq!(card.max.x < 700.0, stage.dock.hand == Hand::Right);
            assert!(card.max.y < 500.0);
        }
    }

    #[test]
    fn it_names_three_with_three_places_and_the_painted_one_in_the_accent() {
        let row = |name, weight, painted| CardRow {
            name,
            hue: Rgba::new(0.5, 0.6, 0.9, 1.0),
            weight,
            painted,
        };
        let rows = [
            row("shoulder", 0.8081, true),
            row("clavicle", 0.161, false),
            row("elbow", 0.027, false),
            row("wrist", 0.001, false),
        ];
        let stage = stage(PANES[0], Hand::Right);
        let mut list = DrawList::default();
        draw(&mut list, &stage, Vec2::new(700.0, 500.0), 40.0, &rows);
        assert_eq!(list.text, "shoulder0.808clavicle0.161elbow0.027");
        let accent = list.prims.iter().filter(|p| p.fill == theme::ACTIVE);
        assert_eq!(accent.count(), 2);
        let mut none = DrawList::default();
        draw(&mut none, &stage, Vec2::new(700.0, 500.0), 40.0, &[]);
        assert!(none.prims.is_empty());
    }
}
