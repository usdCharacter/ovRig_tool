//! What will be in hand, and held for it, once the steps on their way are
//! done. Each step is told what to hold from then on
//! ([`Commit::holds`](ovrig_core::Commit::holds)), so that the first pose
//! that has it is the one that stays. What is held a frame later would show
//! a copy off, or what it is a copy of still hidden, until then.

use super::handed::{give_back, seek, Copies, Handed};
use super::*;
use ovrig_core::{Held, Step};
use std::collections::BTreeMap;

/// How many steps are known by what shapes they made or removed.
const MOST: usize = 256;

/// The shapes a step made and those it removed.
#[derive(Clone, Debug, Default)]
pub(super) struct Shifts {
    pub made: Vec<PathId>,
    pub removed: Vec<PathId>,
}

/// What is in hand, as far as what is held goes by it.
#[derive(Clone, Debug, Default, PartialEq)]
struct Hand {
    last: Option<Last>,
    /// The step on its way that makes it, by how many were asked for: it has
    /// no names yet.
    made: Option<u64>,
    /// The shapes are held on.
    on: bool,
    /// What the copies in hand are of, hidden for them, and whether what was
    /// in hand before was held on.
    copies: Option<(Vec<PathId>, bool)>,
    hidden: Vec<PathId>,
    /// Before is on, and whether it stays so for the next in hand.
    before: bool,
    kept: bool,
    /// The controls on their way to a pose.
    road: Vec<(PathId, f64)>,
}

/// Shapes to be taken in hand.
enum New {
    Known(Vec<PathId>),
    /// Those a step on its way makes.
    Of(u64),
}

impl Hand {
    fn shapes(&self) -> &[PathId] {
        match &self.last {
            Some(Last::Mesh(_, shapes)) => shapes,
            _ => &[],
        }
    }

    fn holds(&self) -> Vec<(Held, f64)> {
        let mut holds: Vec<_> = (self.road.iter())
            .map(|(id, value)| (Held::Value(*id), *value))
            .collect();
        let shapes = self.shapes();
        if self.before || self.on {
            let to = f64::from(u8::from(!self.before));
            holds.extend(shapes.iter().map(|prim| (Held::Shape(*prim), to)));
            holds.extend(self.made.map(|_| (Held::Made, to)));
        }
        let hidden = self.hidden.iter().filter(|prim| !shapes.contains(prim));
        holds.extend(hidden.map(|prim| (Held::Shape(*prim), 0.0)));
        holds
    }

    /// [`Studio::hold_shapes`].
    fn take(&mut self, mesh: PathId, new: New, renames: bool) {
        let (made, shapes) = match new {
            New::Of(step) => (Some(step), Vec::new()),
            New::Known(shapes) => (None, shapes),
        };
        let same = matches!(&self.last, Some(Last::Mesh(of, _)) if *of == mesh);
        let had = !self.shapes().is_empty() || self.made.is_some();
        if !renames && !self.shapes().iter().any(|prim| shapes.contains(prim)) {
            if let Some((of, on)) = self.copies.take() {
                self.hidden.retain(|prim| !of.contains(prim));
                self.on = on;
            }
        }
        if !same {
            self.hidden.clear();
        }
        self.on &= same && had && (made.is_some() || !shapes.is_empty());
        self.last = Some(Last::Mesh(mesh, shapes));
        self.made = made;
        self.before = self.kept;
        self.road.clear();
    }

    /// [`Studio::hold_copies`].
    fn copy(&mut self, copied: &[PathId], there: &[PathId]) {
        if copied.is_empty() {
            return;
        }
        let of = copied.iter().copied();
        let of: Vec<PathId> = of
            .filter(|prim| there.contains(prim) && !self.hidden.contains(prim))
            .collect();
        self.hidden.extend(&of);
        self.copies = Some((of, std::mem::replace(&mut self.on, true)));
    }

    fn take_up(&mut self, last: Last) {
        match last {
            Last::Mesh(mesh, shapes) => self.take(mesh, New::Known(shapes), false),
            skin => {
                *self = Hand {
                    last: Some(skin),
                    kept: self.kept,
                    ..Hand::default()
                }
            }
        }
    }
}

/// A step as far as it is known.
#[derive(Clone, Debug)]
enum Turn {
    /// One the history has, by its number.
    Known(u64),
    /// One that is on its way: what there is before it and after.
    New(Box<[(Hand, Vec<PathId>); 2]>),
    /// One that changes nothing of it.
    Other,
}

/// All that by the steps asked for so far, from when nothing was on its way.
#[derive(Debug, Default)]
pub(super) struct Coming {
    hand: Hand,
    /// What was in hand when it was last looked at.
    now: Hand,
    there: Vec<PathId>,
    handed: Vec<Handed>,
    done: Vec<Turn>,
    undone: Vec<Turn>,
    /// How many steps had been asked for.
    asked: u64,
    /// What the scene holds after them, if it is known.
    holds: Option<Vec<(Held, f64)>>,
    /// The last step that makes shapes.
    maker: Option<u64>,
    /// Steps have gone unseen, and nothing is known until all are done.
    lost: bool,
}

impl Coming {
    /// Shapes of the mesh in hand come and go.
    fn shift(&mut self, gone: &[PathId], back: &[PathId], renamed: &[[PathId; 2]]) {
        self.there.retain(|prim| !gone.contains(prim));
        self.there.extend(back);
        self.hand.hidden.retain(|prim| !gone.contains(prim));
        let there = self.there.clone();
        let is = |_: PathId, prim: PathId| there.contains(&prim);
        while let Some(again) = give_back(&mut self.handed, &is) {
            if self.hand.last == again.before {
                self.hand.take(again.mesh, New::Known(again.new), false);
                self.hand.copy(&again.copied, &there);
            }
        }
        let Some(Last::Mesh(mesh, shapes)) = self.hand.last.clone() else {
            return;
        };
        let mut left = shapes.clone();
        left.retain(|prim| there.contains(prim));
        if shapes.is_empty() || left.len() == shapes.len() {
            return;
        }
        if !left.is_empty() {
            self.hand.last = Some(Last::Mesh(mesh, left));
            return;
        }
        let is = |prim: PathId| there.contains(&prim);
        match seek(&mut self.handed, renamed, mesh, shapes, &is) {
            Some((last, named)) => match last {
                Last::Mesh(mesh, shapes) => self.hand.take(mesh, New::Known(shapes), named),
                skin => self.hand.take_up(skin),
            },
            None => self.hand = Hand::default(),
        }
    }

    fn turn(&mut self, step: &Step, shifts: &BTreeMap<u64, Shifts>, renamed: &[[PathId; 2]]) {
        let back = *step == Step::Undo;
        let (from, to) = match back {
            true => (&mut self.done, &mut self.undone),
            false => (&mut self.undone, &mut self.done),
        };
        let Some(turn) = from.pop() else { return };
        to.push(turn.clone());
        match turn {
            Turn::Known(step) => {
                if let Some(shifts) = shifts.get(&step) {
                    let (gone, new) = match back {
                        true => (&shifts.made, &shifts.removed),
                        false => (&shifts.removed, &shifts.made),
                    };
                    self.shift(gone, new, renamed);
                }
            }
            Turn::New(sides) => {
                let [before, after] = *sides;
                let (from, to) = if back {
                    (after, before)
                } else {
                    (before, after)
                };
                if self.hand == from.0 {
                    self.hand = to.0;
                }
                self.there = to.1;
            }
            Turn::Other => {}
        }
    }

    /// Strokes that were in a hand go to the stage. They are the newest
    /// steps, which this may have seen already or not.
    fn run(&mut self, labels: &[String], numbers: &[u64], undone: usize) {
        let theirs = |turn: &Turn| matches!(turn, Turn::Known(step) if numbers.contains(step));
        self.done.retain(|turn| !theirs(turn));
        self.undone.clear();
        let mut turns: Vec<Turn> = match numbers {
            [] => vec![Turn::Other; labels.len()],
            some => some.iter().map(|step| Turn::Known(*step)).collect(),
        };
        let back = turns.split_off(turns.len() - undone);
        self.done.extend(turns);
        self.undone.extend(back.into_iter().rev());
    }

    fn edit(&mut self, making: Option<&Making>, renamed: &[[PathId; 2]]) {
        let before = (self.hand.clone(), self.there.clone());
        self.undone.clear();
        let Some(making) = making else {
            return self.done.push(Turn::Other);
        };
        if let Some(mesh) = making.take {
            self.hand
                .take(mesh, New::Of(making.step), making.renames.is_some());
            self.maker = Some(making.step);
            self.hand.copy(&making.copied, &before.1);
        }
        self.shift(&making.removes, &[], renamed);
        let after = (self.hand.clone(), self.there.clone());
        self.done.push(Turn::New(Box::new([before, after])));
    }
}

impl Studio {
    /// What is in hand now.
    fn hand_now(&self) -> Hand {
        let sculpt = self.sculpt();
        Hand {
            last: self.in_hand(),
            made: None,
            on: sculpt.is_some_and(|s| s.held),
            copies: sculpt.and_then(|s| s.copies.as_ref()).map(Copies::of),
            hidden: self.listing.hidden.iter().map(|(prim, _)| *prim).collect(),
            before: self.before(),
            kept: self.hold.kept[Slot::Look as usize],
            road: self.on_road.clone(),
        }
    }

    /// Notes what shapes a step that has landed made and removed.
    pub(super) fn note_shifts(
        &mut self,
        ctx: &ToolContext<'_>,
        making: &Making,
        made: Vec<PathId>,
    ) {
        let removed = making.removes.iter().chain(&making.renames).copied();
        let shifts = Shifts {
            removed: removed.collect(),
            made,
        };
        if shifts.made.is_empty() && shifts.removed.is_empty() {
            return;
        }
        let history = &ctx.session.history;
        let mut steps = history.undone().chain(history.done().rev());
        let step = steps.find(|(step, label)| *step > making.since && *label == making.label);
        if let Some((step, _)) = step {
            self.shifts.insert(step, shifts);
        }
        while self.shifts.len() > MOST {
            self.shifts.pop_first();
        }
    }

    /// The shapes the mesh in hand has. Read once for as long as no prim comes
    /// or goes: a stroke is a step too.
    fn shapes_there(&mut self, ctx: &mut ToolContext<'_>) -> Vec<PathId> {
        let Some(mesh) = self.sculpt().map(|s| s.mesh) else {
            return Vec::new();
        };
        let epoch = ctx.session.structure_epoch;
        match &self.listed {
            Some((of, at, there)) if (*of, *at) == (mesh, epoch) => there.clone(),
            _ => {
                let shapes = shapes_of(ctx, mesh);
                let there: Vec<PathId> = shapes.iter().map(|s| s.prim).collect();
                self.listed = Some((mesh, epoch, there.clone()));
                there
            }
        }
    }

    /// Tells the steps that were asked for since the last frame what is held
    /// once they are done. They leave for the stage after this frame.
    pub(super) fn tell_steps(&mut self, ctx: &mut ToolContext<'_>) {
        if !ctx.session.unsettled() {
            self.coming = None;
            return;
        }
        let asked = ctx.session.asked().all();
        let now = self.hand_now();
        let mut coming = match self.coming.take() {
            Some(coming) => coming,
            None => {
                let history = &ctx.session.history;
                let steps = |(step, _)| Turn::Known(step);
                let (done, undone) = (
                    history.done().map(steps).collect(),
                    history.undone().map(steps).collect(),
                );
                let there = self.shapes_there(ctx);
                Coming {
                    hand: now.clone(),
                    now: now.clone(),
                    there,
                    handed: self.handed.clone(),
                    done,
                    undone,
                    asked: asked - (ctx.session.outbox.len() as u64).min(asked),
                    holds: (!self.pin.late()).then(|| now.holds()),
                    ..Coming::default()
                }
            }
        };
        if coming.now != now {
            // Something else was taken in hand since, or held.
            coming.hand = now.clone();
            coming.now = now;
        }
        let away = ctx.session.on_their_way().count() - ctx.session.outbox.len();
        let steps = ctx.session.on_their_way().map(|(step, _)| step.clone());
        let steps: Vec<Step> = steps.collect();
        let new = (asked - coming.asked) as usize;
        coming.asked = asked;
        coming.lost |= new > steps.len();
        let first = steps.len().saturating_sub(new);
        for (n, step) in steps.iter().enumerate().skip(first) {
            if coming.lost {
                break;
            }
            match step {
                Step::Undo | Step::Redo => coming.turn(step, &self.shifts, &self.renamed),
                Step::Run {
                    labels,
                    numbers,
                    undone,
                } => coming.run(labels, numbers, *undone),
                Step::Edit => {
                    let number = asked - (steps.len() - 1 - n) as u64;
                    let theirs = |m: &&Making| m.step == number && !m.left;
                    coming.edit(self.making.as_ref().filter(theirs), &self.renamed);
                }
                Step::Switch(_) => continue,
            }
            // Only what the last one makes can be told by the scene.
            coming.lost |= coming.hand.made.is_some() && coming.hand.made != coming.maker;
            if coming.lost {
                break;
            }
            let holds = coming.hand.holds();
            let Some(commit) = n
                .checked_sub(away)
                .and_then(|n| ctx.session.outbox.get_mut(n))
            else {
                continue;
            };
            if coming.holds.as_ref() != Some(&holds) || (commit.release && !holds.is_empty()) {
                coming.holds = Some(holds.clone());
                commit.holds = Some(holds);
                self.pin.told();
            }
        }
        self.coming = Some(coming);
    }
}
