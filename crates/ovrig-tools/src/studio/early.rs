//! What a brush from the wheel is going to need, done while the wheel is
//! open: the skin and the shape under it are opened a frame apart and made
//! ready by workers, so that the brush begins on a mesh that is there.

use super::*;
use std::thread::JoinHandle;
use std::time::Duration;

/// What opening one may take of a frame of the wheel. A rig that takes more
/// has its brush open the mesh.
const MOST: Duration = Duration::from_millis(12);

/// The meshes opened for the wheel.
#[derive(Debug, Default)]
pub(super) struct Early {
    /// What the scene has a worker do first.
    first: Option<JoinHandle<()>>,
    /// The wheel has been seen open.
    open: bool,
    /// Those that were seen to.
    steps: u8,
    pub skin: Option<Box<Paint>>,
    pub shape: Option<Box<Sculpt>>,
    /// Opening one took too long on this stage, the skin or the shape.
    slow: [bool; 2],
}

impl Early {
    /// Begins anew: a wheel opens on `mesh`.
    pub fn begin(&mut self, ctx: &mut ToolContext<'_>, mesh: Option<PathId>) {
        let work = mesh.and_then(|mesh| ctx.scene.sculpt_ahead(mesh));
        *self = Early {
            // Without a thread the brush has it done.
            first: work.and_then(|work| {
                let thread = std::thread::Builder::new().name("ovrig-ahead".into());
                thread.spawn(work).ok()
            }),
            slow: self.slow,
            ..Early::default()
        };
    }
}

#[cfg(test)]
impl Early {
    /// Both were seen to, and what was opened is ready.
    pub fn is_ready(&mut self) -> bool {
        let skin = self.skin.as_mut();
        let shape = self.shape.as_mut();
        self.steps == 2
            && skin.is_none_or(|p| p.pen.hand.ready().is_some())
            && shape.is_none_or(|s| s.pen.hand.ready().is_some())
    }
}

impl Studio {
    /// Opens the next of what the wheel is on, one a frame.
    pub(super) fn open_early(&mut self, ctx: &mut ToolContext<'_>) {
        if !self.menu {
            if self.early.open {
                self.early = Early {
                    slow: self.early.slow,
                    ..Early::default()
                };
            }
            return;
        }
        let was = std::mem::replace(&mut self.early.open, true);
        let busy = ctx.session.unsettled() || ctx.session.playing || ctx.scene.compiling();
        let first = self.early.first.as_ref();
        if !was || busy || self.work.is_some() || first.is_some_and(|t| !t.is_finished()) {
            return;
        }
        let Some(mesh) = self.aimed.mesh else { return };
        while self.early.steps < 2 {
            let step = self.early.steps;
            self.early.steps += 1;
            if self.early.slow[usize::from(step)] {
                continue;
            }
            let began = std::time::Instant::now();
            let opened = match step {
                0 => self.skin_early(ctx, mesh),
                _ => self.shape_early(ctx, mesh),
            };
            if opened {
                self.early.slow[usize::from(step)] = began.elapsed() > MOST;
                return;
            }
        }
    }

    fn skin_early(&mut self, ctx: &mut ToolContext<'_>, mesh: PathId) -> bool {
        let Some(Ok(mover)) = self.aimed.skin else {
            return false;
        };
        if ctx.session.workspace != WORKSPACE {
            return false;
        }
        let want = Want::Joint(0);
        let mut paint = Paint::open(ctx, mover, mesh, want, self.view, &self.locks);
        paint.open_early(ctx);
        self.early.skin = Some(Box::new(paint));
        true
    }

    fn shape_early(&mut self, ctx: &mut ToolContext<'_>, mesh: PathId) -> bool {
        let shape = self.aimed.on.first().map(|on| on.shape);
        // Of a mesh with shapes it is one of them that is sculpted.
        if shape.is_none() && (self.aimed.shapes || ctx.session.workspace != WORKSPACE) {
            return false;
        }
        let mut sculpt = Sculpt::open(ctx, mesh, shape.as_slice());
        if sculpt.open_early(ctx).is_ok() {
            self.early.shape = Some(Box::new(sculpt));
        }
        true
    }
}
