//! What the scene is held at while a shape is looked at or worked on: its
//! weight, on whatever the rig does or off to see what was there before it,
//! and the controls on their way to its pose. It is a preview
//! ([`Scene::set_overrides`](ovrig_scene::Scene::set_overrides)) and writes
//! nothing.

use crate::ToolContext;
use ovrig_types::{PathId, Result};

/// A shape's prim and its weight.
pub type OffShape = (PathId, PathId);

/// The values held.
#[derive(Clone, Debug, Default)]
pub struct Pin {
    shown: Vec<(PathId, f64)>,
    /// A step on its way has the scene hold something else.
    told: bool,
    /// It was to hold something else in the last frame, and could not.
    late: bool,
}

impl Pin {
    /// Has the scene hold these and nothing else, once a frame and never
    /// while an edit is on its way: what it leaves is held until then.
    /// Returns whether that is another pose. A hand on a control takes the
    /// hold over for as long as it is down.
    pub fn show(&mut self, ctx: &mut ToolContext<'_>, to: Vec<(PathId, f64)>) -> Result<bool> {
        let lost = !self.shown.is_empty() && !ctx.scene.overriding();
        self.late = ctx.session.unsettled() && self.shown != to;
        if ctx.session.unsettled() || (self.shown == to && !lost && !self.told) {
            return Ok(false);
        }
        self.told = false;
        self.shown = to;
        hold(ctx, &self.shown, Vec::new())?;
        Ok(true)
    }

    /// A step was told what is held once it is done, which is to be seen to
    /// when it is.
    pub fn told(&mut self) {
        self.told = true;
    }

    /// Whether something else than the last frame wanted is held.
    pub fn late(&self) -> bool {
        self.late
    }

    /// What it holds, for another to tell one pose from another by.
    pub fn held(&self) -> Vec<(PathId, u64)> {
        let bits = |(id, value): &(PathId, f64)| (*id, value.to_bits());
        self.shown.iter().map(bits).collect()
    }

    /// Shows the pose with these shapes off, in the frame they are asked to
    /// be and before a rig is compiled for it. What it holds goes with the
    /// edit that turns them off, which is to release it.
    pub fn off(&mut self, ctx: &mut ToolContext<'_>, shapes: &[OffShape]) -> Result<()> {
        let theirs = |id: &PathId| shapes.iter().any(|(_, weight)| weight == id);
        if self.shown.iter().any(|(id, _)| theirs(id)) {
            // How much of them is on is asked with none of them held.
            let rest = self.shown.iter().filter(|(id, _)| !theirs(id));
            let rest: Vec<_> = rest.copied().collect();
            self.shown.clone_from(&rest);
            hold(ctx, &rest, Vec::new())?;
        }
        let prims: Vec<PathId> = shapes.iter().map(|(prim, _)| *prim).collect();
        let off = ctx.scene.shapes_off(&prims)?;
        hold(ctx, &self.shown, off)
    }
}

/// Has the scene hold these, and `more`.
fn hold(
    ctx: &mut ToolContext<'_>,
    these: &[(PathId, f64)],
    more: Vec<(PathId, Vec<f64>)>,
) -> Result<()> {
    let these = these.iter().map(|(id, value)| (*id, vec![*value]));
    let held: Vec<_> = these.chain(more).collect();
    ctx.scene.set_overrides(&held)
}
