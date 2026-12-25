//! What the scene is held at while a shape is looked at or worked on: its
//! weight, on whatever the rig does or off to see what was there before it,
//! and the controls on their way to its pose. It is a preview
//! ([`Scene::set_overrides`](ovrig_scene::Scene::set_overrides)) and writes
//! nothing.

use crate::ToolContext;
use ovrig_types::{PathId, Result};

/// The values held.
#[derive(Clone, Debug, Default)]
pub struct Pin {
    shown: Vec<(PathId, f64)>,
}

impl Pin {
    /// Has the scene hold these and nothing else, once a frame and never
    /// while an edit is on its way: what it leaves is held until then.
    /// Returns whether that is another pose. A hand on a control takes the
    /// hold over for as long as it is down.
    pub fn show(&mut self, ctx: &mut ToolContext<'_>, to: Vec<(PathId, f64)>) -> Result<bool> {
        let lost = !self.shown.is_empty() && !ctx.scene.overriding();
        if ctx.session.unsettled() || (self.shown == to && !lost) {
            return Ok(false);
        }
        let held: Vec<_> = to.iter().map(|(id, value)| (*id, vec![*value])).collect();
        self.shown = to;
        ctx.scene.set_overrides(&held)?;
        Ok(true)
    }
}
