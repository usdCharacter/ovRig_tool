//! A shape's weight held at a value while it is looked at or worked on: on
//! whatever the rig does, or off to see what was there before it. It is a
//! preview ([`Scene::set_overrides`](ovrig_scene::Scene::set_overrides)) and
//! writes nothing.

use crate::ToolContext;
use ovrig_types::{PathId, Result};

/// The weight held.
#[derive(Clone, Copy, Debug, Default)]
pub struct Pin {
    shown: Option<(PathId, f64)>,
}

impl Pin {
    /// Has the scene hold an attribute at a value, or let it go, once a frame
    /// and never while the scene is away. Returns whether that is another
    /// pose. A hand on a control takes the hold over for as long as it is
    /// down.
    pub fn show(&mut self, ctx: &mut ToolContext<'_>, to: Option<(PathId, f64)>) -> Result<bool> {
        let lost = self.shown.is_some() && !ctx.scene.overriding();
        if ctx.session.landing || (self.shown == to && !lost) {
            return Ok(false);
        }
        self.shown = to;
        let held = to.map(|(attribute, value)| (attribute, vec![value]));
        ctx.scene.set_overrides(held.as_slice())?;
        Ok(true)
    }
}
