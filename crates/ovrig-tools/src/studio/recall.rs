//! The mesh in hand as it was at each undo step, for an undo or a redo to
//! show in the next frame what it comes to, while the stage works behind.
//!
//! What is kept is what the stage itself had there. It is forgotten as soon
//! as the mesh is another one for any other reason than a step, so what is
//! shown is never a guess: where it is not known nothing is.

use ovrig_core::Asked;
use ovrig_types::PathId;
use std::collections::BTreeMap;

/// How many steps are kept: a dense body is a megabyte each.
const KEPT: usize = 32;
/// How far a point may be from where it was, by the mesh's size, and be the
/// same: posing it again rounds otherwise.
const SAME: f32 = 1e-5;

/// What the points depend on beside the stage's steps: the mesh, the time,
/// and what is held on the rig.
pub type At = (PathId, u64, Vec<(PathId, u64)>);

/// The mesh at the steps it has been seen at.
#[derive(Debug, Default)]
pub struct Recall {
    at: Option<At>,
    steps: BTreeMap<usize, Vec<f32>>,
    /// The step the stage was last at, and what had been asked for by then.
    depth: usize,
    asked: Asked,
    /// The mesh is known to be what is kept for that step.
    known: bool,
    /// The step shown ahead of the stage.
    ahead: Option<usize>,
}

fn same(a: &[f32], b: &[f32]) -> bool {
    let size = a.iter().fold(1.0_f32, |most, v| most.max(v.abs()));
    a.len() == b.len() && a.iter().zip(b).all(|(a, b)| (a - b).abs() <= size * SAME)
}

impl Recall {
    /// Nothing is on its way and the stage is at `depth`. `points` is the
    /// mesh, where it is known to be the stage's own by now.
    pub fn settled(&mut self, at: At, depth: usize, asked: Asked, points: Option<&[f32]>) {
        if self.at.as_ref() != Some(&at) {
            *self = Recall {
                at: Some(at),
                ..Recall::default()
            };
        }
        if self.asked.edits != asked.edits {
            // Above where it came down to they are of other edits.
            let undone = asked.undos - self.asked.undos;
            let least = self.depth.saturating_sub(undone as usize);
            self.steps.retain(|step, _| *step <= least);
        }
        let still = self.known && self.depth == depth && self.asked == asked;
        // It came to what was shown for it.
        self.known = still || self.ahead.take() == Some(depth);
        (self.depth, self.asked, self.ahead) = (depth, asked, None);
        let Some(points) = points else { return };
        self.known = true;
        match self.steps.get(&depth) {
            Some(had) if same(had, points) => return,
            // Not by a step: the others are not what they were either.
            Some(_) => self.steps.clear(),
            None => {}
        }
        self.steps.insert(depth, points.to_vec());
        while self.steps.len() > KEPT {
            self.steps.pop_first();
        }
    }

    /// The mesh as what has been asked for will leave it, once for each time
    /// that is another step.
    pub fn ahead(&mut self, asked: Asked) -> Option<&[f32]> {
        if !self.known || self.asked.edits != asked.edits {
            return None;
        }
        let back = (asked.undos - self.asked.undos) as usize;
        let on = (asked.redos - self.asked.redos) as usize;
        let to = (self.depth + on).checked_sub(back)?;
        if self.ahead.unwrap_or(self.depth) == to || !self.steps.contains_key(&to) {
            return None;
        }
        self.ahead = Some(to);
        self.steps.get(&to).map(Vec::as_slice)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// So many undos less so many redos.
    fn asked(turns: i64, edits: u64) -> Asked {
        Asked {
            undos: turns.min(0).unsigned_abs(),
            redos: turns.max(0) as u64,
            edits,
        }
    }

    fn undone_and_put_back() -> Asked {
        Asked {
            undos: 1,
            redos: 1,
            edits: 2,
        }
    }

    fn at() -> At {
        (PathId(1), 0, Vec::new())
    }

    /// Three steps, each of which moved the point by one.
    fn three() -> Recall {
        let mut recall = Recall::default();
        for n in 0..3_usize {
            let points = [n as f32, 0.0, 0.0];
            recall.settled(at(), n, asked(0, n as u64), None);
            recall.settled(at(), n, asked(0, n as u64), Some(&points));
        }
        recall
    }

    #[test]
    fn steps_asked_for_in_a_row_are_each_shown_once() {
        let mut recall = three();
        assert_eq!(recall.ahead(asked(0, 2)), None);
        assert_eq!(recall.ahead(asked(-1, 2)).unwrap()[0], 1.0);
        assert_eq!(recall.ahead(asked(-1, 2)), None);
        assert_eq!(recall.ahead(asked(-2, 2)).unwrap()[0], 0.0);
        assert_eq!(recall.ahead(asked(-3, 2)), None, "there is no such step");
        // Landed, and not read again yet: what was shown is where it is.
        let mut recall = three();
        recall.ahead(asked(-1, 2)).unwrap();
        recall.settled(at(), 1, asked(-1, 2), None);
        assert_eq!(recall.ahead(undone_and_put_back()).unwrap()[0], 2.0);
    }

    #[test]
    fn nothing_is_shown_that_is_not_known() {
        // An edit after them is on its way.
        assert_eq!(three().ahead(asked(-1, 3)), None);
        // Another time, and something held.
        let mut recall = three();
        recall.settled(
            (PathId(1), 1, Vec::new()),
            2,
            asked(0, 2),
            Some(&[2.0, 0.0, 0.0]),
        );
        assert_eq!(recall.ahead(asked(-1, 2)), None);
        // The mesh moved and no step was taken.
        let mut recall = three();
        recall.settled(at(), 2, asked(0, 2), Some(&[2.5, 0.0, 0.0]));
        assert_eq!(recall.ahead(asked(-1, 2)), None);
        // A step undone and another taken: the old one is not to be put back.
        let mut recall = three();
        recall.settled(at(), 1, asked(-1, 2), Some(&[1.0, 0.0, 0.0]));
        assert_eq!(recall.ahead(undone_and_put_back()).unwrap()[0], 2.0);
        recall.settled(at(), 1, asked(-1, 2), Some(&[1.0, 0.0, 0.0]));
        recall.settled(at(), 3, asked(-1, 4), Some(&[9.0, 0.0, 0.0]));
        assert_eq!(recall.ahead(asked(-2, 4)), None);
        assert_eq!(recall.ahead(asked(-3, 4)).unwrap()[0], 1.0);
        // The same between two frames: two undone and two others taken.
        let mut recall = three();
        recall.settled(at(), 2, asked(-2, 4), Some(&[8.0, 0.0, 0.0]));
        assert_eq!(recall.ahead(asked(-3, 4)), None);
        assert_eq!(recall.ahead(asked(-4, 4)).unwrap()[0], 0.0);
    }
}
