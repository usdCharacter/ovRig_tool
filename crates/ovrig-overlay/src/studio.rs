//! The widgets a brush is worked with: the [`bead`] that is the brush, the
//! [`strip`] that says what it is working on, the [`ring`] on the surface,
//! the [`card`] of weights beside the pen and the [`notice`] that says why
//! a stroke cannot be drawn.
//!
//! They are plain. A tool tells them each frame how things stand (a
//! [`Stage`] and the widget's own state) and hands them the contacts that
//! land on them; they draw, and answer with what the hand did. None of them
//! knows a scene, a brush or a weight.
//!
//! A contact is offered with `press`. One the widget answers
//! [`Answer::Missed`] is not its own; any other stays with it, wherever it
//! goes, until its `release`. A contact the platform cancels is released
//! with `cancelled` set: what it had changed is put back, and nothing it
//! would have done on lifting is done. Contacts are told apart, so one hand
//! can hold a button while the other drags.

use crate::ink::{self, Ink, BODY};
use crate::{layers, theme, Spring};
use ovrig_input::Dwell;
use ovrig_types::draw::DrawList;
use ovrig_types::{PointerDevice, Rect, Rgba, Vec2};

pub mod bead;
pub mod card;
pub mod list;
pub mod notice;
pub mod ring;
pub mod strip;

pub use bead::{Bead, BeadButton, BeadEvent, BeadState, Slot, Wait};
pub use card::CardRow;
pub use list::{Held, List, ListEvent, ListRow, ListState, Switch};
pub use notice::{Fix, Notice};
pub use ring::{BrushRing, RingState};
pub use strip::{
    Group, JointStrip, Sample, Scrubber, ShapeStrip, Strip, StripEvent, StripState, Subject, View,
};

/// What an accent is written on in dark.
const DARK: Rgba = Rgba::new(0.08, 0.09, 0.1, 1.0);
/// How far a contact may wander and still be a tap.
const WANDER: f32 = 8.0;

/// What is touching: a device and its number for this contact.
pub type Contact = (PointerDevice, u32);

/// A contact at a moment.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Touch {
    /// Which contact.
    pub contact: Contact,
    /// Where it is, in pane pixels.
    pub at: Vec2,
    /// When, in seconds.
    pub time: f64,
}

/// What a widget made of a contact.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Answer<E> {
    /// Not the widget's.
    Missed,
    /// The widget's, with nothing to tell.
    Took,
    /// The widget's, and this came of it.
    Did(E),
}

impl<E> Answer<E> {
    /// What came of it, if anything.
    pub fn event(self) -> Option<E> {
        match self {
            Answer::Did(event) => Some(event),
            _ => None,
        }
    }
}

/// A value under a hand.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Change<T> {
    /// It is this for now: show it, write nothing.
    Live(T),
    /// The hand let go at this.
    Done(T),
    /// The contact was cancelled: this is what it was before.
    Undone(T),
}

impl<T> Change<T> {
    /// What the value now is.
    pub fn value(self) -> T {
        match self {
            Change::Live(v) | Change::Done(v) | Change::Undone(v) => v,
        }
    }
}

/// The hand that draws. The widgets sit by the other one.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Hand {
    /// The bead is at the left.
    #[default]
    Right,
    /// The bead is at the right.
    Left,
}

/// Where the user keeps the widgets, remembered between sessions.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Dock {
    /// The hand that draws.
    pub hand: Hand,
    /// How far down the pane the bead is, 0 to 1.
    pub height: f32,
}

impl Default for Dock {
    fn default() -> Dock {
        Dock {
            hand: Hand::Right,
            height: 0.42,
        }
    }
}

/// How things stand round the widgets this frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stage {
    /// The viewport's pane.
    pub pane: Rect,
    /// Where the user keeps the widgets.
    pub dock: Dock,
    /// A brush is in hand. When it is put away the widgets leave.
    pub open: bool,
    /// A marking menu is open: the widgets are out of sight.
    pub menu: bool,
    /// Where the stroke being drawn is: the widgets fade.
    pub stroke: Option<Vec2>,
    /// The user asked for less motion: everything is at once where it goes.
    pub calm: bool,
}

impl Stage {
    /// 1 when the widgets sit at the left, -1 at the right: the way from
    /// them into the pane.
    fn inward(&self) -> f32 {
        match self.dock.hand {
            Hand::Right => 1.0,
            Hand::Left => -1.0,
        }
    }

    /// Whether the widgets can be touched.
    fn reachable(&self) -> bool {
        self.open && !self.menu
    }
}

/// What the brush does to what it goes over. Its colour is never the only
/// sign: the ring carries an icon too.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tone {
    /// Adds, raises, sets.
    #[default]
    Adds,
    /// Takes away.
    Takes,
    /// Smooths.
    Evens,
    /// Cannot be drawn with here.
    Refused,
}

impl Tone {
    /// Its colour.
    pub fn colour(self) -> Rgba {
        match self {
            Tone::Adds => theme::ACTIVE,
            Tone::Takes => Rgba::new(0.4, 0.75, 1.0, 0.95),
            Tone::Evens => theme::TEXT,
            Tone::Refused => ink::GOING,
        }
    }
}

/// A contact a widget holds.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Hold<P> {
    contact: Contact,
    part: P,
    from: Vec2,
    at: Vec2,
    dwell: Dwell,
    moved: f32,
}

impl<P> Hold<P> {
    fn new(touch: Touch, part: P) -> Hold<P> {
        Hold {
            contact: touch.contact,
            part,
            from: touch.at,
            at: touch.at,
            dwell: Dwell::new(touch.time),
            moved: 0.0,
        }
    }

    fn follow(&mut self, at: Vec2) {
        self.at = at;
        self.moved = self.moved.max(at.distance(self.from));
    }
}

/// How the bead and the strip come, go and make way.
#[derive(Clone, Copy, Debug)]
struct Presence {
    shown: Spring,
    aside: Spring,
    hand: Option<Hand>,
}

impl Presence {
    fn new() -> Presence {
        Presence {
            shown: Spring::new(0.0),
            aside: Spring::new(0.0),
            hand: None,
        }
    }

    fn step(&mut self, stage: &Stage, dt: f32) {
        if self.hand.replace(stage.dock.hand) != Some(stage.dock.hand) {
            // On the other side they arrive afresh.
            self.shown.put(0.0);
        }
        // Fading by 0.72 at 1, so a menu's 1.39 is gone altogether.
        let away = match (stage.menu, stage.stroke) {
            (true, _) => 1.39,
            (false, Some(_)) => 1.0,
            (false, None) => 0.0,
        };
        go(&mut self.shown, f32::from(stage.open), dt, stage.calm);
        go(&mut self.aside, away, dt, stage.calm);
    }

    fn alpha(&self) -> f32 {
        self.shown.at.clamp(0.0, 1.0) * (1.0 - 0.72 * self.aside.at).clamp(0.0, 1.0)
    }
}

/// Moves a spring toward `to`, or puts it there when motion is unwanted.
fn go(spring: &mut Spring, to: f32, dt: f32, calm: bool) {
    if calm {
        spring.put(to);
    } else {
        spring.aim(to);
        spring.step(dt);
    }
}

/// The middle of a rectangle.
fn middle(r: Rect) -> Vec2 {
    ink::middle(r)
}

/// A point `by` further right and down.
fn moved(p: Vec2, x: f32, y: f32) -> Vec2 {
    Vec2::new(p.x + x, p.y + y)
}

/// The pen the bead and the strip draw with.
fn pen(list: &mut DrawList, alpha: f32) -> Ink<'_> {
    Ink {
        list,
        alpha,
        layer: layers::EDITOR,
    }
}

#[cfg(test)]
pub(crate) mod testing {
    use super::*;

    /// The two sizes the design is drawn at, less the strip over the
    /// viewport and the timeline under it.
    pub const PANES: [(f32, f32); 2] = [(1600.0, 900.0), (1366.0, 1024.0)];

    /// A stage at rest with a brush in hand.
    pub fn stage(size: (f32, f32), hand: Hand) -> Stage {
        Stage {
            pane: Rect::from_xywh(0.0, 14.0, size.0, size.1 - 110.0),
            dock: Dock {
                hand,
                ..Dock::default()
            },
            open: true,
            menu: false,
            stroke: None,
            calm: false,
        }
    }

    /// Both sizes with either hand.
    pub fn stages() -> impl Iterator<Item = Stage> {
        PANES
            .into_iter()
            .flat_map(|size| [Hand::Right, Hand::Left].map(|hand| stage(size, hand)))
    }

    /// A finger.
    pub const FINGER: Contact = (PointerDevice::Touch, 1);
    /// The pen, numbered as the finger is.
    pub const PEN: Contact = (PointerDevice::Pen, 1);

    /// A contact somewhere at some time.
    pub fn touch(contact: Contact, at: Vec2, time: f64) -> Touch {
        Touch { contact, at, time }
    }

    /// The most opaque thing drawn; 0 when nothing is.
    pub fn strongest(list: &DrawList) -> f32 {
        list.prims
            .iter()
            .fold(0.0, |most, p| most.max(p.fill.a).max(p.stroke.a))
    }
}
