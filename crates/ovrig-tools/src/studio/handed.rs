//! What an act that made shapes has put in hand, and what was in it before:
//! an undo has that in hand again, and a redo what was made.

use super::{shapes_of, Last, Sculpt, Studio, Work};
use crate::ToolContext;
use ovrig_types::PathId;

/// How many acts are remembered.
const MOST: usize = 64;

/// One act.
#[derive(Clone, Debug)]
pub(super) struct Handed {
    pub mesh: PathId,
    /// The shapes made.
    pub new: Vec<PathId>,
    /// What was in hand before.
    pub before: Option<Last>,
    /// The shapes these are copies of.
    pub copied: Vec<PathId>,
    /// It has been undone, with what was in hand before in hand since.
    pub undone: bool,
}

/// Copies in hand, which nothing drives: they are held on, and what they are
/// copies of is hidden meanwhile, so that the mesh is as it was.
#[derive(Clone, Debug)]
pub(super) struct Copies {
    /// The shapes hidden for it, and their weights.
    of: Vec<(PathId, PathId)>,
    /// What was in hand before was held on.
    pub held: bool,
}

impl Copies {
    /// The shapes they are of, and whether what was in hand before was held.
    pub(super) fn of(&self) -> (Vec<PathId>, bool) {
        (self.of.iter().map(|(prim, _)| *prim).collect(), self.held)
    }
}

/// What was in hand before the shapes `gone` from a mesh were: what they were
/// called then, which is said, or what they were made from. `there` says
/// which shapes the mesh has.
pub(super) fn seek(
    handed: &mut [Handed],
    renamed: &[[PathId; 2]],
    mesh: PathId,
    gone: Vec<PathId>,
    there: &dyn Fn(PathId) -> bool,
) -> Option<(Last, bool)> {
    let mut seek = vec![gone];
    let mut n = 0;
    while let Some(gone) = seek.get(n).cloned() {
        n += 1;
        let mut next = Vec::new();
        for [a, b] in renamed.iter().rev() {
            match gone.as_slice() {
                [one] if one == a => next.push((vec![*b], true)),
                [one] if one == b => next.push((vec![*a], true)),
                _ => {}
            }
        }
        let made = |h: &&mut Handed| h.mesh == mesh && gone.iter().any(|p| h.new.contains(p));
        if let Some(handed) = handed.iter_mut().rev().find(made) {
            handed.undone = true;
            match &handed.before {
                Some(Last::Mesh(of, shapes)) if *of == mesh && !shapes.is_empty() => {
                    next.push((shapes.clone(), false));
                }
                Some(last) => return Some((last.clone(), false)),
                None => {}
            }
        }
        for (mut shapes, named) in next {
            let known = seek.contains(&shapes);
            if !known {
                seek.push(shapes.clone());
            }
            shapes.retain(|prim| there(*prim));
            if !known && !shapes.is_empty() {
                // Only the first is just another name.
                return Some((Last::Mesh(mesh, shapes), named && n == 1));
            }
        }
    }
    None
}

/// The first act whose shapes a redo has made again, or an undo has brought
/// back, with those that are there. `there` says which a mesh has.
pub(super) fn give_back(
    handed: &mut [Handed],
    there: &dyn Fn(PathId, PathId) -> bool,
) -> Option<Handed> {
    for handed in handed.iter_mut().filter(|h| h.undone) {
        let mut again = handed.clone();
        again.new.retain(|prim| there(again.mesh, *prim));
        if !again.new.is_empty() {
            handed.undone = false;
            return Some(again);
        }
    }
    None
}

impl Studio {
    /// What is in hand, to be taken up again.
    pub(super) fn in_hand(&self) -> Option<Last> {
        Some(match self.work.as_ref()? {
            Work::Weights(paint) => Last::Skin(paint.mover, paint.mesh, paint.hand().collect()),
            Work::Sculpt(sculpt) => Last::Mesh(sculpt.mesh, sculpt.prims()),
        })
    }

    pub(super) fn take_up(&mut self, ctx: &mut ToolContext<'_>, last: Last) {
        match last {
            Last::Skin(mover, mesh, joints) => self.hold_again(ctx, mover, mesh, &joints),
            Last::Mesh(mesh, shapes) => self.hold_shapes(ctx, mesh, &shapes),
        }
    }

    pub(super) fn note_handed(&mut self, handed: Handed) {
        if self.handed.len() == MOST {
            self.handed.remove(0);
        }
        self.handed.push(handed);
    }

    /// Takes in hand what was before the shapes that are gone, after an undo
    /// or a redo: what they were called then, or what they were made from.
    /// Returns whether there is something.
    pub(super) fn follow(&mut self, ctx: &mut ToolContext<'_>) -> bool {
        let Some((mesh, gone)) = self.sculpt().map(|s| (s.mesh, s.prims())) else {
            return false;
        };
        if gone.is_empty() {
            return false;
        }
        let shapes = shapes_of(ctx, mesh);
        let there = |prim: PathId| shapes.iter().any(|s| s.prim == prim);
        match seek(&mut self.handed, &self.renamed, mesh, gone, &there) {
            Some((Last::Mesh(mesh, shapes), true)) => self.hold_named(ctx, mesh, &shapes),
            Some((last, _)) => self.take_up(ctx, last),
            None => return false,
        }
        true
    }

    /// Takes in hand again what a redo has made again, unless the user has
    /// taken something else since the undo.
    pub(super) fn redone(&mut self, ctx: &mut ToolContext<'_>) {
        let mut lists: Vec<(PathId, Vec<PathId>)> = Vec::new();
        for handed in self.handed.iter().filter(|h| h.undone) {
            if !lists.iter().any(|(mesh, _)| *mesh == handed.mesh) {
                let shapes = shapes_of(ctx, handed.mesh);
                lists.push((handed.mesh, shapes.iter().map(|s| s.prim).collect()));
            }
        }
        let there = |mesh: PathId, prim: PathId| {
            let list = lists.iter().find(|(of, _)| *of == mesh);
            list.is_some_and(|(_, prims)| prims.contains(&prim))
        };
        while let Some(again) = give_back(&mut self.handed, &there) {
            if self.in_hand() == again.before {
                self.hold_shapes(ctx, again.mesh, &again.new);
                self.hold_copies(ctx, &again.copied);
            }
        }
    }

    /// Takes in hand what is there by another name now: a copy stays one.
    pub(super) fn hold_named(
        &mut self,
        ctx: &mut ToolContext<'_>,
        mesh: PathId,
        shapes: &[PathId],
    ) {
        let copies = self.sculpt_mut().and_then(|s| s.copies.take());
        self.hold_shapes(ctx, mesh, shapes);
        if let Some(sculpt) = self.sculpt_mut() {
            sculpt.copies = copies;
        }
    }

    /// Holds the copies in hand on in place of what they are copies of.
    pub(super) fn hold_copies(&mut self, ctx: &mut ToolContext<'_>, copied: &[PathId]) {
        let Some(mesh) = self.sculpt().map(|s| s.mesh).filter(|_| !copied.is_empty()) else {
            return;
        };
        let mut of: Vec<(PathId, PathId)> = shapes_of(ctx, mesh)
            .iter()
            .filter(|s| copied.contains(&s.prim))
            .map(|s| (s.prim, s.weight_attr))
            .collect();
        of.retain(|(prim, _)| !self.listing.hides(*prim));
        if let Some(sculpt) = self.sculpt_mut() {
            let held = std::mem::replace(&mut sculpt.held, true);
            sculpt.copies = Some(Copies { of, held });
        }
        self.hide_copied(true);
    }

    /// Hides what the copies in hand are of, or shows it again.
    pub(super) fn hide_copied(&mut self, hide: bool) {
        let Some(copies) = self.sculpt().and_then(|s| s.copies.clone()) else {
            return;
        };
        let theirs = |prim: PathId| copies.of.iter().any(|(p, _)| *p == prim);
        self.listing.hidden.retain(|(prim, _)| !theirs(*prim));
        if hide {
            self.listing.hidden.extend(&copies.of);
        }
        self.listing.unpinned = true;
        self.listing.marks += 1;
    }

    /// The hand is about to have these: without a copy among them all is as
    /// before the copies were made.
    pub(super) fn leave_copies(&mut self, shapes: &[PathId]) {
        let goes = |s: &Sculpt| !s.shapes().any(|of| shapes.contains(&of.shape.prim));
        if !self.sculpt().is_some_and(goes) {
            return;
        }
        self.hide_copied(false);
        if let Some(sculpt) = self.sculpt_mut() {
            if let Some(copies) = sculpt.copies.take() {
                sculpt.held = copies.held;
            }
        }
    }
}
