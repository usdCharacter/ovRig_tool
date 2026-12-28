//! The X at the top right corner of every panel: one look, one place and
//! one way of closing, whichever tool the panel is of.
//!
//! A tool says it has a panel on show with a [`Closer`], as it draws the
//! panel. The workspace host draws the X, takes the press on it before any
//! tool does, and runs the closer's command when the pointer is let go on
//! it. Slid off first, nothing happens.

use crate::ink::Ink;
use crate::theme;
use ovrig_types::draw::DrawList;
use ovrig_types::{PointerDevice, Rect, Rgba, Vec2};
use std::borrow::Cow;

/// The room a header leaves free at its right for the X.
pub const ROOM: f32 = 30.0;
/// How far the X reaches from its middle, each way.
const ARM: f32 = 5.5;
/// Half of what a mouse, and a finger or a pen, has to hit.
const HALF: f32 = 14.0;
const HALF_TOUCH: f32 = 22.0;

/// The way back to a panel that was closed.
#[derive(Clone, Debug, PartialEq)]
pub struct Back {
    /// The command that shows it again.
    pub command: Cow<'static, str>,
    /// What the menu's row calls the panel.
    pub name: Cow<'static, str>,
}

/// One panel's X, of the frame being drawn.
#[derive(Clone, Debug, PartialEq)]
pub struct Closer {
    /// The panel's tool. The host fills it in.
    pub tool: &'static str,
    /// What a script calls it on that tool: `close` unless the tool can
    /// have more than one panel up.
    pub what: Cow<'static, str>,
    /// The panel.
    pub panel: Rect,
    /// The middle of the X.
    pub at: Vec2,
    /// The command that closes the panel.
    pub command: Cow<'static, str>,
    /// How to show it again, for a panel that nothing else in the menu
    /// brings back.
    pub back: Option<Back>,
    /// The command needs the scene, and waits while the scene is away.
    pub needs_scene: bool,
    /// The X is a bead on the panel's corner, for a panel with no header.
    pub bead: bool,
    /// How much of it shows, 0 to 1. One all but gone cannot be pressed.
    pub alpha: f32,
    /// The layer it is drawn on.
    pub layer: u32,
}

impl Closer {
    /// The X of `panel`, in the middle of the right end of a header
    /// `header` tall.
    pub fn new(
        panel: Rect,
        header: f32,
        command: impl Into<Cow<'static, str>>,
        layer: u32,
    ) -> Closer {
        let in_from = (header * 0.5).clamp(HALF, 26.0);
        Closer {
            tool: "",
            what: "close".into(),
            panel,
            at: Vec2::new(panel.max.x - in_from, panel.min.y + in_from),
            command: command.into(),
            back: None,
            needs_scene: false,
            bead: false,
            alpha: 1.0,
            layer,
        }
    }

    /// The X as a bead on the corner of `panel`.
    pub fn bead(panel: Rect, command: impl Into<Cow<'static, str>>, layer: u32) -> Closer {
        let mut closer = Closer::new(panel, 0.0, command, layer);
        closer.at = Vec2::new(panel.max.x - 5.0, panel.min.y + 5.0);
        closer.bead = true;
        closer
    }

    /// The panel stays away until its row in the menu, `name`, is chosen:
    /// that runs the same command again.
    pub fn shown_by(mut self, name: impl Into<Cow<'static, str>>) -> Closer {
        self.back = Some(Back {
            command: self.command.clone(),
            name: name.into(),
        });
        self
    }

    /// What a script calls it.
    pub fn called(mut self, what: impl Into<Cow<'static, str>>) -> Closer {
        self.what = what.into();
        self
    }

    /// Its command needs the scene.
    pub fn with_scene(mut self) -> Closer {
        self.needs_scene = true;
        self
    }

    /// Whether `at` is on it, for what points there: a finger or a pen has
    /// more to hit than a mouse.
    pub fn hit(&self, at: Vec2, device: PointerDevice) -> bool {
        let half = match device {
            PointerDevice::Mouse => HALF,
            _ => HALF_TOUCH,
        };
        self.alpha > 0.5 && (at.x - self.at.x).abs() <= half && (at.y - self.at.y).abs() <= half
    }

    /// Draws it: brighter under a pointer, and more so while pressed.
    pub fn draw(&self, list: &mut DrawList, hot: bool, pressed: bool) {
        if self.alpha < 0.01 {
            return;
        }
        let mut ink = Ink {
            list,
            alpha: self.alpha,
            layer: self.layer,
        };
        let white = |a: f32| Rgba::new(1.0, 1.0, 1.0, a);
        let under = match (pressed, hot) {
            (true, _) => 0.26,
            (_, true) => 0.14,
            _ => 0.0,
        };
        if self.bead {
            ink.disc(self.at, 14.0, Rgba::new(0.13, 0.14, 0.16, 0.96));
            ink.ring(self.at, 13.5, 1.2, white(0.34));
        }
        if under > 0.0 {
            ink.disc(self.at, 13.0, white(under));
        }
        let colour = if hot || pressed {
            theme::TEXT
        } else {
            Rgba::new(0.92, 0.93, 0.95, 0.72)
        };
        let corner = |x: f32, y: f32| Vec2::new(self.at.x + x * ARM, self.at.y + y * ARM);
        ink.path([corner(-1.0, -1.0), corner(1.0, 1.0)], 2.0, colour);
        ink.path([corner(-1.0, 1.0), corner(1.0, -1.0)], 2.0, colour);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_is_in_the_top_right_corner_and_a_finger_has_more_to_hit() {
        let panel = Rect::from_xywh(100.0, 50.0, 300.0, 200.0);
        for header in [20.0, 28.0, 52.0] {
            let x = Closer::new(panel, header, "a.toggle", 20);
            assert!(panel.contains(x.at));
            for (dx, dy) in [(-13.0, -13.0), (13.0, 13.0)] {
                let at = Vec2::new(x.at.x + dx, x.at.y + dy);
                assert!(x.hit(at, PointerDevice::Mouse), "{header}");
                assert!(panel.contains(at), "a mouse's part is all on the panel");
            }
            let near = Vec2::new(x.at.x - 20.0, x.at.y + 20.0);
            assert!(x.hit(near, PointerDevice::Touch) && x.hit(near, PointerDevice::Pen));
            assert!(!x.hit(near, PointerDevice::Mouse));
        }
    }

    #[test]
    fn one_that_fades_away_cannot_be_pressed() {
        let panel = Rect::from_xywh(0.0, 0.0, 300.0, 60.0);
        let mut x = Closer::bead(panel, "studio.close", 20);
        assert!(x.hit(x.at, PointerDevice::Touch));
        x.alpha = 0.3;
        assert!(!x.hit(x.at, PointerDevice::Touch));
        x.alpha = 0.0;
        let mut list = DrawList::default();
        x.draw(&mut list, true, true);
        assert!(list.prims.is_empty());
    }
}
