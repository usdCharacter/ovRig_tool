//! The value ruler over the strip, for the brushes that go by a value: Set
//! and Scale.

use ovrig_overlay::ink::{self, Ink, BODY, NONE, TEXT};
use ovrig_overlay::studio::{strip, Change, Contact, Hand, Stage, Subject, Touch};
use ovrig_overlay::{layers, theme};
use ovrig_types::draw::DrawList;
use ovrig_types::{Rect, Vec2};

/// How long a unit is.
const UNIT: f32 = 220.0;
const SIZE: (f32, f32) = (300.0, 44.0);
/// The number's plate, at the ruler's left.
const NUMBER: f32 = 56.0;
/// Over the strip.
const OVER: f32 = 10.0;

/// The ruler: a hand slides the scale under the mark at its middle.
#[derive(Clone, Copy, Debug, Default)]
pub struct Ruler {
    /// The contact on it, where it was last and the value it began at.
    hold: Option<(Contact, f32, f32)>,
}

/// Where it is, over the strip and by the hand that does not draw.
pub fn place(stage: &Stage, subject: &Subject<'_>) -> Rect {
    let under = strip::places(stage, subject).strip;
    let x = match stage.dock.hand {
        Hand::Right => under.min.x,
        Hand::Left => under.max.x - SIZE.0,
    };
    Rect::from_xywh(x, under.min.y - OVER - SIZE.1, SIZE.0, SIZE.1)
}

impl Ruler {
    /// A contact landed on it, at a value. Whether it took it.
    pub fn press(&mut self, touch: Touch, place: Rect, value: f32) -> bool {
        if !place.contains(touch.at) {
            return false;
        }
        if self.hold.is_none() {
            self.hold = Some((touch.contact, touch.at.x, value));
        }
        true
    }

    /// A contact on it moved: the value, which it was, goes with it.
    pub fn moved(&mut self, touch: Touch, value: f32) -> Option<Change<f32>> {
        let (contact, last, _) = self.hold.as_mut()?;
        if *contact != touch.contact {
            return None;
        }
        let by = touch.at.x - std::mem::replace(last, touch.at.x);
        Some(Change::Live(value - by / UNIT))
    }

    /// A contact on it lifted.
    pub fn release(&mut self, touch: Touch, cancelled: bool, value: f32) -> Option<Change<f32>> {
        let (_, _, before) = self.hold.take_if(|hold| hold.0 == touch.contact)?;
        Some(if cancelled {
            Change::Undone(before)
        } else {
            Change::Done(value)
        })
    }

    /// Draws it with a value on it that goes to `most`.
    pub fn draw(&self, list: &mut DrawList, place: Rect, value: f32, most: f32) {
        let mut pen = Ink {
            list,
            alpha: 1.0,
            layer: layers::EDITOR,
        };
        pen.dark_glass(place, 14.0);
        let number = Rect::from_xywh(place.min.x, place.min.y, NUMBER, place.height());
        let scale = Rect::from_xywh(
            place.min.x + NUMBER,
            place.min.y + 5.0,
            place.width() - NUMBER - 6.0,
            place.height() - 10.0,
        );
        let mut pen = pen.over(1, 1.0);
        pen.rect(ink::inset(scale, 0.0), 10.0, ink::faded(BODY, 0.4), NONE);
        pen.ruler(
            scale,
            f64::from(value),
            f64::from(UNIT),
            (Some(0.0), Some(f64::from(most))),
            theme::ACTIVE,
        );
        let at = ink::middle(number);
        let mut pen = pen.over(1, 1.0);
        pen.text_about(Vec2::new(at.x, at.y), 15.0, TEXT, &format!("{value:.2}"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ovrig_types::PointerDevice;

    #[test]
    fn the_value_goes_with_the_hand_and_back_when_it_is_cancelled() {
        let mut ruler = Ruler::default();
        let place = Rect::from_xywh(0.0, 0.0, 300.0, 44.0);
        let touch = |x: f32| Touch {
            contact: (PointerDevice::Touch, 1),
            at: Vec2::new(x, 20.0),
            time: 0.0,
        };
        assert!(!ruler.press(touch(400.0), place, 0.5));
        assert!(ruler.press(touch(200.0), place, 0.5));
        let live = ruler
            .moved(touch(200.0 - UNIT * 0.25), 0.5)
            .unwrap()
            .value();
        assert!((live - 0.75).abs() < 1e-6);
        let after = ruler.release(touch(0.0), true, live);
        assert_eq!(after, Some(Change::Undone(0.5)));
        assert_eq!(ruler.release(touch(0.0), false, live), None);
    }
}
