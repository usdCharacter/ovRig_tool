//! What a mesh in hand was at each undo step, for an undo or a redo to show
//! in the next frame what it comes to, while the stage works behind: its
//! points, or the weights of a skin.
//!
//! What is kept is what the stage itself had there. It is forgotten as soon
//! as the mesh is another one for any other reason than a step, so what is
//! shown is never a guess: where it is not known nothing is.
//!
//! Of a step only the points it changed are kept, as they were before and
//! after. The oldest steps go when they are too much together, and one that
//! is too much alone is not kept at all.

use ovrig_core::Asked;
use ovrig_types::PathId;
use std::collections::BTreeMap;

/// A slot of a skin's table that has nothing in it, as [`SkinRecall`] keeps one:
/// the influence and its weight.
pub const FREE: [f32; 2] = [-1.0, 0.0];
/// How many steps are kept, and how many bytes of them.
const KEPT: usize = 32;
const MOST: usize = 16 << 20;
/// How far a point may be from where it was, by the mesh's size, and be the
/// same: posing it again rounds otherwise.
const SAME: f32 = 1e-5;

/// What the points depend on beside the stage's steps: the mesh, the time,
/// and what is held on the rig.
pub type At = (PathId, u64, Vec<(PathId, u64)>);

/// The points that are others at a step than at the one kept below it.
#[derive(Debug, Default)]
struct Change {
    points: Vec<u32>,
    below: Vec<f32>,
    here: Vec<f32>,
}

impl Change {
    /// What is another from `below` to `here`, by whole points of `wide`
    /// numbers.
    fn between(below: &[f32], here: &[f32], wide: usize) -> Change {
        let mut change = Change::default();
        let pairs = below.chunks_exact(wide).zip(here.chunks_exact(wide));
        for (point, (a, b)) in (0u32..).zip(pairs) {
            if a != b {
                change.points.push(point);
                change.below.extend_from_slice(a);
                change.here.extend_from_slice(b);
            }
        }
        change
    }

    fn bytes(&self) -> usize {
        4 * (self.points.len() + self.below.len() + self.here.len())
    }
}

/// Whether two are more than rounding apart. No number is ever near one.
fn apart(a: &[f32], b: &[f32], near: f32) -> bool {
    !a.iter().zip(b).all(|(a, b)| (a - b).abs() <= near)
}

/// The mesh at the steps it has been seen at.
#[derive(Debug)]
pub struct Recall {
    /// How many numbers a point has.
    wide: usize,
    /// They are what they are, and not places that rounding moves.
    exact: bool,
    at: Option<At>,
    /// The mesh as it was at the step `on`.
    now: Vec<f32>,
    on: usize,
    /// The steps kept, each with what it has other than the one below.
    steps: BTreeMap<usize, Change>,
    /// The step the stage was last at, and what had been asked for by then.
    depth: usize,
    asked: Asked,
    /// The mesh is known to be what is kept for that step.
    known: bool,
    /// The step shown ahead of the stage.
    ahead: Option<usize>,
}

impl Default for Recall {
    fn default() -> Recall {
        Recall::new(3, false)
    }
}

impl Recall {
    /// Of a mesh with so many numbers a point, exact ones or places.
    pub fn new(wide: usize, exact: bool) -> Recall {
        Recall {
            wide: wide.max(1),
            exact,
            at: None,
            now: Vec::new(),
            on: 0,
            steps: BTreeMap::new(),
            depth: 0,
            asked: Asked::default(),
            known: false,
            ahead: None,
        }
    }

    /// How many numbers a point has.
    pub fn wide(&self) -> usize {
        self.wide
    }

    /// The mesh as [`Recall::ahead`] left it.
    pub fn values(&self) -> &[f32] {
        &self.now
    }

    /// It may have moved for another reason than a step, and is not known
    /// until it is read again.
    pub fn doubt(&mut self) {
        self.known = false;
    }

    /// Nothing is on its way and the stage is at `depth`. `points` is the
    /// mesh, where it is known to be the stage's own by now.
    pub fn settled(&mut self, at: At, depth: usize, asked: Asked, points: Option<&[f32]>) {
        if self.at.as_ref() != Some(&at) {
            *self = Recall {
                at: Some(at),
                ..Recall::new(self.wide, self.exact)
            };
        }
        if self.asked.edits != asked.edits {
            // Above where it came down to they are of other edits.
            let undone = asked.undos - self.asked.undos;
            self.forget_above(self.depth.saturating_sub(undone as usize));
        }
        let still = self.known && self.depth == depth && self.asked == asked;
        // It came to what was shown for it.
        self.known = still || self.ahead.take() == Some(depth);
        (self.depth, self.asked, self.ahead) = (depth, asked, None);
        let Some(points) = points else { return };
        self.known = true;
        if self.steps.contains_key(&depth) {
            self.walk(depth);
            if self.now.len() == points.len() && !apart(&self.now, points, self.near(points)) {
                return;
            }
            // Not by a step: the others are not what they were either.
            self.steps.clear();
        }
        self.keep(depth, points);
    }

    /// Goes to the mesh as what has been asked for will leave it, once for
    /// each time that is another step. Says which points that changes.
    pub fn ahead(&mut self, asked: Asked) -> Option<Vec<u32>> {
        let to = self.step(asked)?;
        if self.ahead.unwrap_or(self.depth) == to {
            return None;
        }
        self.ahead = Some(to);
        Some(self.walk(to))
    }

    /// The step that what has been asked for comes to, if the mesh is known
    /// there.
    pub fn step(&self, asked: Asked) -> Option<usize> {
        if !self.known || self.asked.edits != asked.edits {
            return None;
        }
        let back = (asked.undos - self.asked.undos) as usize;
        let on = (asked.redos - self.asked.redos) as usize;
        let to = (self.depth + on).checked_sub(back)?;
        self.steps.contains_key(&to).then_some(to)
    }

    /// Has a point be more numbers, those it has and then `free` ones over
    /// and over: a skin has got more slots.
    fn widen(&mut self, wide: usize, free: &[f32]) {
        let was = std::mem::replace(&mut self.wide, wide);
        let widened = |values: &[f32]| -> Vec<f32> {
            let filled = |point: &[f32]| {
                let free = free.iter().copied().cycle();
                let point: Vec<f32> = point.iter().copied().chain(free).take(wide).collect();
                point
            };
            values.chunks_exact(was).flat_map(filled).collect()
        };
        self.now = widened(&self.now);
        for change in self.steps.values_mut() {
            change.below = widened(&change.below);
            change.here = widened(&change.here);
        }
    }

    fn near(&self, points: &[f32]) -> f32 {
        if self.exact {
            return 0.0;
        }
        SAME * points.iter().fold(1.0_f32, |most, v| most.max(v.abs()))
    }

    /// Goes from the step it is on to another that is kept. Returns the
    /// points that are others there, each once.
    fn walk(&mut self, to: usize) -> Vec<u32> {
        if to == self.on {
            return Vec::new();
        }
        let (down, from) = (to < self.on, self.on);
        let between = to.min(from) + 1..=to.max(from);
        let mut changes: Vec<&Change> = self.steps.range(between).map(|(_, c)| c).collect();
        if down {
            changes.reverse();
        }
        let mut moved: Vec<u32> = Vec::new();
        for change in changes {
            let values = if down { &change.below } else { &change.here };
            for (point, value) in change.points.iter().zip(values.chunks_exact(self.wide)) {
                let at = *point as usize * self.wide;
                if let Some(now) = self.now.get_mut(at..at + self.wide) {
                    now.copy_from_slice(value);
                }
            }
            moved.extend_from_slice(&change.points);
        }
        self.on = to;
        moved.sort_unstable();
        moved.dedup();
        moved
    }

    /// Forgets the steps above one.
    fn forget_above(&mut self, least: usize) {
        if self.on > least {
            match self
                .steps
                .range(..=least)
                .next_back()
                .map(|(step, _)| *step)
            {
                Some(step) => {
                    self.walk(step);
                }
                None => self.steps.clear(),
            }
        }
        self.steps.retain(|step, _| *step <= least);
    }

    /// Keeps the mesh as it is at a step that is not kept.
    fn keep(&mut self, depth: usize, points: &[f32]) {
        if self.now.len() != points.len() {
            self.steps.clear();
        }
        let above = self.steps.range(depth..).next().map(|(step, _)| *step);
        let below = self.steps.range(..depth).next_back().map(|(step, _)| *step);
        let over = above.map(|step| {
            self.walk(step);
            (step, Change::between(points, &self.now, self.wide))
        });
        let own = below.map(|step| {
            self.walk(step);
            Change::between(&self.now, points, self.wide)
        });
        self.steps.extend(over);
        self.steps.insert(depth, own.unwrap_or_default());
        self.now.clear();
        self.now.extend_from_slice(points);
        self.on = depth;
        self.trim();
    }

    /// Lets go of the oldest while they are too many or too much.
    fn trim(&mut self) {
        let mut bytes: usize = self.steps.values().map(Change::bytes).sum();
        while self.steps.len() > 1 && (self.steps.len() > KEPT || bytes > MOST) {
            // Undone to the oldest, it is what is left to put back that goes.
            if self.steps.keys().next() == Some(&self.on) {
                bytes -= self.steps.pop_last().map_or(0, |(_, last)| last.bytes());
                continue;
            }
            self.steps.pop_first();
            // The one above it has nothing below it now.
            if let Some(mut next) = self.steps.first_entry() {
                bytes -= next.insert(Change::default()).bytes();
            }
        }
    }
}

/// What says that the stage is as it was: what was asked for, the undo steps,
/// the edits, the structure, the time and whether anything is previewed on it.
type Rest = (Asked, usize, u64, u64, u64, bool);

/// The same for a skin: its table of weights, and its mesh as posed by it.
#[derive(Debug)]
pub struct SkinRecall {
    /// Each slot's influence and weight.
    pub table: Recall,
    pub posed: Recall,
    /// The last frame's.
    seen: Option<Rest>,
    /// Those the table and the pose were read at.
    read: (Option<Rest>, Option<Rest>),
    /// Something is previewed on the rig, so the mesh is not where the
    /// weights alone have it.
    held: bool,
    /// It has a mesh that a rig poses.
    poses: bool,
}

impl Default for SkinRecall {
    fn default() -> SkinRecall {
        SkinRecall {
            table: Recall::new(2, true),
            posed: Recall::default(),
            seen: None,
            read: (None, None),
            held: false,
            poses: false,
        }
    }
}

impl SkinRecall {
    /// Nothing is on its way. `table` reads the weights with at least so many
    /// numbers a point, once they are the stage's; `points` are the mesh's in
    /// the pose drawn last, which is the stage's from the second frame on that
    /// nothing has changed.
    pub fn settled(
        &mut self,
        (skin, mesh): (PathId, PathId),
        rest: Rest,
        compiling: bool,
        table: impl FnOnce(usize) -> Option<(usize, Vec<f32>)>,
        points: Option<&[f32]>,
    ) {
        let (asked, depth, .., time, held) = rest;
        let seen = self.seen.replace(rest);
        let still = seen == Some(rest) && !compiling;
        (self.held, self.poses) = (held, points.is_some());
        let other = |seen: Rest| seen != rest && (seen.0, seen.1) == (asked, depth);
        if seen.is_some_and(other) {
            // Not by a step. A rig that only compiles comes to what is known.
            self.table.doubt();
            self.posed.doubt();
        }
        let read = (still && self.read.0 != Some(rest)).then(|| table(self.table.wide));
        let read = read.flatten();
        if let Some((wide, _)) = &read {
            self.read.0 = Some(rest);
            if *wide > self.table.wide {
                self.table.widen(*wide, &FREE);
            }
        }
        let read = read.as_ref().map(|(_, table)| table.as_slice());
        self.table
            .settled((skin, 0, Vec::new()), depth, asked, read);
        if held {
            self.posed.doubt();
        }
        let points = points.filter(|_| still && !held && self.read.1 != Some(rest));
        if points.is_some() {
            self.read.1 = Some(rest);
        }
        let at = (mesh, time, Vec::new());
        self.posed.settled(at, depth, asked, points);
    }

    /// Goes to where what was asked for will leave them, both or, with
    /// something previewed on the rig, the weights alone. Says which points
    /// of each are others, or nothing where it is not known.
    pub fn ahead(&mut self, asked: Asked) -> Option<(Vec<u32>, Vec<u32>)> {
        let to = self.table.step(asked)?;
        let poses = self.poses && !self.held;
        if poses && self.posed.step(asked) != Some(to) {
            return None;
        }
        let table = self.table.ahead(asked).unwrap_or_default();
        let posed = poses.then(|| self.posed.ahead(asked)).flatten();
        Some((table, posed.unwrap_or_default()))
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

    /// Where the point is that a step ahead shows.
    fn shown(recall: &mut Recall, asked: Asked) -> Option<f32> {
        recall.ahead(asked)?;
        Some(recall.values()[0])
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
        assert_eq!(shown(&mut recall, asked(-1, 2)), Some(1.0));
        assert_eq!(recall.ahead(asked(-1, 2)), None);
        assert_eq!(shown(&mut recall, asked(-2, 2)), Some(0.0));
        assert_eq!(recall.ahead(asked(-3, 2)), None, "there is no such step");
        // Landed, and not read again yet: what was shown is where it is.
        let mut recall = three();
        recall.ahead(asked(-1, 2)).unwrap();
        recall.settled(at(), 1, asked(-1, 2), None);
        assert_eq!(shown(&mut recall, undone_and_put_back()), Some(2.0));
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
        assert_eq!(shown(&mut recall, undone_and_put_back()), Some(2.0));
        recall.settled(at(), 1, asked(-1, 2), Some(&[1.0, 0.0, 0.0]));
        recall.settled(at(), 3, asked(-1, 4), Some(&[9.0, 0.0, 0.0]));
        assert_eq!(recall.ahead(asked(-2, 4)), None);
        assert_eq!(shown(&mut recall, asked(-3, 4)), Some(1.0));
        // The same between two frames: two undone and two others taken.
        let mut recall = three();
        recall.settled(at(), 2, asked(-2, 4), Some(&[8.0, 0.0, 0.0]));
        assert_eq!(recall.ahead(asked(-3, 4)), None);
        assert_eq!(shown(&mut recall, asked(-4, 4)), Some(0.0));
    }

    /// Points of a mesh of `count`, all alike but for a few at `at`.
    fn mesh(count: usize, at: std::ops::Range<usize>, value: f32) -> Vec<f32> {
        let of = |p: usize| if at.contains(&p) { value } else { 1.0 };
        (0..count).flat_map(|p| [of(p); 3]).collect()
    }

    #[test]
    fn of_a_step_only_what_it_changed_is_kept_and_said() {
        let mut recall = Recall::default();
        let steps = [
            mesh(1000, 0..0, 0.0),
            mesh(1000, 4..7, 2.0),
            mesh(1000, 6..9, 3.0),
        ];
        for (n, points) in steps.iter().enumerate() {
            recall.settled(at(), n, asked(0, n as u64), Some(points));
        }
        let bytes: usize = recall.steps.values().map(Change::bytes).sum();
        assert_eq!(bytes, (3 + 5) * (4 + 24));
        assert_eq!(recall.ahead(asked(-1, 2)).unwrap(), [4, 5, 6, 7, 8]);
        assert_eq!(recall.values(), steps[1]);
        assert_eq!(recall.ahead(asked(-2, 2)).unwrap(), [4, 5, 6]);
        assert_eq!(recall.values(), steps[0]);
        // Two at once say what either changed.
        let both = Asked {
            undos: 2,
            redos: 2,
            edits: 2,
        };
        assert_eq!(recall.ahead(both).unwrap(), [4, 5, 6, 7, 8]);
        assert_eq!(recall.values(), steps[2]);
    }

    #[test]
    fn a_step_first_seen_on_the_way_back_fits_between_the_others() {
        let mut recall = Recall::default();
        recall.settled(at(), 0, asked(0, 0), Some(&[0.0; 3]));
        recall.settled(at(), 2, asked(0, 2), Some(&[2.0; 3]));
        assert_eq!(recall.ahead(asked(-1, 2)), None, "it was never seen");
        recall.settled(at(), 1, asked(-1, 2), Some(&[1.0; 3]));
        assert_eq!(shown(&mut recall, asked(-2, 2)), Some(0.0));
        assert_eq!(shown(&mut recall, asked(-1, 2)), Some(1.0));
        assert_eq!(shown(&mut recall, undone_and_put_back()), Some(2.0));
    }

    #[test]
    fn what_is_too_much_is_let_go_of_the_oldest_first() {
        // Each step is a little over a third of what there is room for.
        let count = MOST / 28 / 5 * 2;
        let mut recall = Recall::default();
        for n in 0..4 {
            let points = mesh(count, 0..count, n as f32 + 2.0);
            recall.settled(at(), n, asked(0, n as u64), Some(&points));
        }
        assert_eq!(shown(&mut recall, asked(-1, 3)), Some(4.0));
        assert_eq!(shown(&mut recall, asked(-2, 3)), Some(3.0));
        assert_eq!(shown(&mut recall, asked(-3, 3)), None);
        // One that is too much alone is as if it had never been seen.
        let count = MOST / 28 + 1;
        let mut recall = Recall::default();
        for n in 0..2 {
            let points = mesh(count, 0..count, n as f32 + 2.0);
            recall.settled(at(), n, asked(0, n as u64), Some(&points));
        }
        assert_eq!(recall.ahead(asked(-1, 1)), None);
    }

    #[test]
    fn weights_are_told_apart_however_little_and_places_are_not() {
        for (exact, there) in [(true, None), (false, Some(0.25))] {
            let mut recall = Recall::new(2, exact);
            recall.settled(at(), 0, asked(0, 0), Some(&[0.25, 200.0]));
            recall.settled(at(), 1, asked(0, 1), Some(&[0.5, 200.0]));
            // Read again at the same step, a little off.
            recall.settled(at(), 1, asked(0, 1), Some(&[0.500_01, 200.0]));
            assert_eq!(shown(&mut recall, asked(-1, 1)), there);
        }
    }

    #[test]
    fn a_skin_that_gets_more_slots_keeps_its_steps() {
        let skin = (PathId(1), PathId(2));
        let mut recall = SkinRecall::default();
        let tables = [vec![0.0, 1.0], vec![0.0, 0.5, 1.0, 0.5]];
        for (n, table) in tables.iter().enumerate() {
            let rest = (asked(0, n as u64), n, n as u64, 0, 0, false);
            for _ in 0..2 {
                let read = |least: usize| Some((table.len().max(least), table.clone()));
                recall.settled(skin, rest, false, read, Some(&[n as f32; 3]));
            }
        }
        let moved = (vec![0], vec![0]);
        assert_eq!(recall.ahead(asked(-1, 1)), Some(moved));
        assert_eq!(recall.table.values(), [0.0, 1.0, -1.0, 0.0]);
        assert_eq!(recall.posed.values(), [0.0; 3]);
    }

    #[test]
    fn a_skin_shows_both_or_neither_and_its_weights_alone_under_a_preview() {
        let skin = (PathId(1), PathId(2));
        let settled = |recall: &mut SkinRecall, n: usize, points: bool, held: bool| {
            let rest = (asked(0, n as u64), n, n as u64, 0, 0, held);
            let place = [n as f32; 3];
            for _ in 0..2 {
                let read = |_| Some((2, vec![0.0, n as f32]));
                recall.settled(skin, rest, false, read, points.then_some(place.as_slice()));
            }
        };
        // The mesh has never been seen at the first step.
        let mut recall = SkinRecall::default();
        settled(&mut recall, 0, false, false);
        settled(&mut recall, 1, true, false);
        assert_eq!(recall.ahead(asked(-1, 1)), None);
        // It is bent by a preview now.
        let mut recall = SkinRecall::default();
        settled(&mut recall, 0, true, false);
        settled(&mut recall, 1, true, true);
        assert_eq!(recall.ahead(asked(-1, 1)), Some((vec![0], Vec::new())));
        // Another has written there, and it has not been read again.
        let mut recall = SkinRecall::default();
        settled(&mut recall, 0, true, false);
        settled(&mut recall, 1, true, false);
        let rest = (asked(0, 1), 1, 9, 0, 0, false);
        recall.settled(skin, rest, false, |_| None, Some(&[1.0; 3]));
        assert_eq!(recall.ahead(asked(-1, 1)), None);
        // One undo is there and the rig compiles for it, as the next is asked.
        let mut recall = SkinRecall::default();
        (0..3).for_each(|n| settled(&mut recall, n, true, false));
        assert!(recall.ahead(asked(-1, 2)).is_some());
        let rest = (asked(-1, 2), 1, 3, 0, 0, false);
        for _ in 0..3 {
            recall.settled(skin, rest, true, |_| None, Some(&[1.0; 3]));
        }
        assert_eq!(recall.ahead(asked(-2, 2)), Some((vec![0], vec![0])));
    }
}
