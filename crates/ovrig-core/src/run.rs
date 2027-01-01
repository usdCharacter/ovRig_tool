//! Strokes that a tool keeps in its hand.
//!
//! While a brush works on a shape nothing is written: its strokes gather in
//! a [`Run`], and an undo or a redo moves the mesh in the hand. What ends the
//! tool's work, and whatever needs the stage to have the strokes, writes them
//! first ([`Session::write_run`]): one change of the stage, made away from
//! the thread that draws, with an undo step for each stroke. So they are taken
//! back one by one after it as they were before.
//!
//! Whether the stage will take a stroke is asked right after it
//! ([`Session::untried`]). One it will not take is kept by itself
//! ([`Session::kept`]) and in no history, until the user tries it again or
//! leaves it out, and never holds the others. The history has a stroke's label
//! from when it was made.

use crate::{Commit, Session, Step, Transaction, WorkspaceId};
use ovrig_types::{SculptStroke, SculptTarget};
use std::sync::Arc;

/// A step with a number, later ones with greater.
pub(crate) trait Numbered {
    fn number(&self) -> u64;
}

impl Numbered for (u64, String) {
    fn number(&self) -> u64 {
        self.0
    }
}

impl Numbered for RunStroke {
    fn number(&self) -> u64 {
        self.number
    }
}

/// What there was to put back when a stroke was drawn, by the stroke's number.
/// It is gone with that, unless that and all since it turn out to be refused:
/// then it is to be put back again.
#[derive(Clone, Debug)]
pub(crate) struct Shelves<T>(Vec<(u64, Vec<T>)>);

impl<T> Default for Shelves<T> {
    fn default() -> Shelves<T> {
        Shelves(Vec::new())
    }
}

impl<T: Numbered> Shelves<T> {
    /// Stroke `number` takes the place of these. It is the `first` of a run,
    /// or of all.
    pub(crate) fn put(&mut self, number: u64, undone: Vec<T>, first: bool) {
        if first || self.0.is_empty() || !undone.is_empty() {
            self.0.push((number, undone));
        }
    }

    /// Those can not be put back.
    pub(crate) fn drop_these(&mut self, numbers: &[u64]) {
        for (_, shelf) in &mut self.0 {
            shelf.retain(|step| !numbers.contains(&step.number()));
        }
    }

    /// The stage has these strokes, and nothing to put back from before them.
    pub(crate) fn landed(&mut self, numbers: &[u64]) {
        let last = numbers.iter().max().copied().unwrap_or(0);
        self.0.retain(|(first, _)| *first > last);
    }

    /// Has `undone` be what the strokes took the place of that there are no
    /// more, with none since them.
    pub(crate) fn take_back(&mut self, done: &[T], undone: &mut Vec<T>) {
        while let Some((first, _)) = self.0.last() {
            let since = |steps: &[T]| steps.iter().any(|step| step.number() >= *first);
            if since(done) || since(undone) {
                return;
            }
            undone.extend(self.0.pop().map(|(_, shelf)| shelf).into_iter().flatten());
        }
    }

    fn numbers(&self) -> Vec<u64> {
        let all = self.0.iter().flat_map(|(_, shelf)| shelf);
        all.map(T::number).collect()
    }
}

/// A stroke in the hand.
#[derive(Clone, Debug)]
pub struct RunStroke {
    /// Its undo step's label.
    pub label: String,
    /// What it did.
    pub stroke: Arc<SculptStroke>,
    /// The number of its step in the history.
    number: u64,
    /// The stage is known to take it.
    tried: bool,
}

/// A stroke to ask the stage about, away from the thread that draws.
#[derive(Clone, Debug)]
pub struct Untried {
    /// For [`Session::tried`].
    pub number: u64,
    /// How many strokes of its run come before it.
    pub n: usize,
    /// What it did.
    pub stroke: Arc<SculptStroke>,
}

/// A stroke of a run that the stage would not take.
#[derive(Clone, Debug, PartialEq)]
pub struct LeftOut {
    /// Which of the run, from 0.
    pub n: usize,
    /// What it did.
    pub stroke: Arc<SculptStroke>,
    /// Why.
    pub why: String,
}

/// The strokes made one after the other on one thing in one pose.
#[derive(Clone, Debug)]
pub struct Run {
    /// What they are on, in words.
    pub name: String,
    target: SculptTarget,
    /// Of the rig, when they were made.
    pose: u64,
    /// Where they were made: the panel that has the mesh, and the workspace.
    at: (&'static str, WorkspaceId),
    done: Vec<RunStroke>,
    /// Those taken back, the next to put back last.
    undone: Vec<RunStroke>,
    /// What its strokes took the place of.
    shelves: Shelves<RunStroke>,
    /// What the hand has yet to do to the mesh: strokes, each taken back or
    /// put back.
    owed: Vec<(Arc<SculptStroke>, bool)>,
}

impl Run {
    /// What it is on.
    pub fn target(&self) -> &SculptTarget {
        &self.target
    }

    /// The strokes the mesh in the hand has, oldest first.
    pub fn done(&self) -> &[RunStroke] {
        &self.done
    }

    fn takes(&self, stroke: &SculptStroke) -> bool {
        self.target.same(&stroke.target) && self.pose == stroke.pose
    }
}

/// Strokes the stage would not take.
#[derive(Clone, Debug)]
pub struct Kept {
    /// What they are on, in words.
    pub name: String,
    /// They, oldest first.
    pub strokes: Vec<(String, Arc<SculptStroke>)>,
    /// It is one that was refused for itself: the others are written without
    /// it. All of a run are here where that was refused for something else.
    pub alone: bool,
    /// Why, as the scene says it.
    pub why: String,
}

impl Kept {
    /// Why, and what can be done about it, in words for whoever drew them.
    /// It goes behind the name of what they are on.
    pub fn reason(&self) -> String {
        // What the scene says, by a part of it, and what that means here.
        const KNOWN: [(&str, &str); 7] = [
            (
                "is animated",
                "its offsets are animated. Delete their keys, then try again",
            ),
            (
                "is connected",
                "something else drives its offsets. Disconnect it, then try again",
            ),
            (
                "read-only",
                "the layer you edit is read-only. Edit another layer, then try again",
            ),
            (
                "a stronger layer",
                "a stronger layer has its offsets. Edit that layer, then try again",
            ),
            (
                "moves these points",
                "it cannot move these points in this pose. Leave the stroke out, \
                 and sculpt in another pose",
            ),
            (
                "cannot take the stroke",
                "it cannot take this in this pose. Leave the stroke out, \
                 and sculpt in another pose",
            ),
            (
                "cannot be sculpted in this pose",
                "it cannot be sculpted in this pose. Go to its own pose, then try again",
            ),
        ];
        let known = KNOWN.iter().find(|(part, _)| self.why.contains(part));
        if let Some((_, words)) = known {
            let has = match self.strokes.first().map(|(_, stroke)| &stroke.target) {
                Some(SculptTarget::Points { .. }) => "points",
                Some(SculptTarget::Weights { .. } | SculptTarget::Influence { .. }) => "weights",
                _ => "offsets",
            };
            return words.replace("offsets", has);
        }
        // The calls it came through and the paths are nothing to go by.
        let told = |part: &&str| {
            !part.starts_with('/') && !["commit", "edit"].contains(part) && !part.is_empty()
        };
        let mut said: Vec<&str> = self.why.split(": ").filter(told).collect();
        if said.is_empty() {
            said.push("the stage did not take it");
        }
        let next = match self.alone {
            true => "Try again, or leave it out",
            false => "Try again",
        };
        format!("{}. {next}", said.join(": ").trim_end_matches('.'))
    }
}

impl Session {
    /// Takes a finished stroke, for the stage to have when the tool is done.
    /// `name` is what it is on, in words. It goes there by itself while
    /// something else is on its way, which its step has to come after.
    pub fn stroke(&mut self, label: String, name: &str, stroke: SculptStroke) {
        let alone = self
            .on_their_way()
            .all(|(step, _)| matches!(step, Step::Run { .. }));
        // Of several shapes, one that works on their offsets goes by what
        // the stage has. The others in a live session see only what is there.
        if !alone || !stroke.own.is_empty() || self.live_session.is_some() {
            let transaction = Transaction {
                label,
                commands: vec![crate::Command::Sculpt(Arc::new(stroke))],
            };
            return self.commit(transaction, false);
        }
        if self.run.as_ref().is_some_and(|run| !run.takes(&stroke)) {
            self.write_run();
        }
        let at = (self.mesh_panel, self.workspace);
        let run = self.run.get_or_insert_with(|| Run {
            name: name.into(),
            target: stroke.target.clone(),
            pose: stroke.pose,
            at,
            done: Vec::new(),
            undone: Vec::new(),
            shelves: Shelves::default(),
            owed: Vec::new(),
        });
        let number = self.history.note(label.clone());
        let undone = std::mem::take(&mut run.undone);
        run.shelves.put(number, undone, false);
        run.done.push(RunStroke {
            number,
            tried: false,
            label,
            stroke: Arc::new(stroke),
        });
    }

    /// The strokes in the hand, if there are any.
    pub fn run(&self) -> Option<&Run> {
        self.run.as_ref()
    }

    /// How many strokes the stage does not have and is not being given.
    pub fn unwritten(&self) -> usize {
        self.run.as_ref().map_or(0, |run| run.done.len())
            + self.kept.iter().map(|k| k.strokes.len()).sum::<usize>()
    }

    /// Has the strokes in the hand written, behind what is on its way there.
    /// Returns whether there were any.
    pub fn write_run(&mut self) -> bool {
        let Some(run) = self.run.take() else {
            return false;
        };
        self.history.part(&run.shelves.numbers());
        if run.done.is_empty() && run.undone.is_empty() {
            return false;
        }
        let undone = run.undone.len();
        let all: Vec<RunStroke> = run
            .done
            .into_iter()
            .chain(run.undone.into_iter().rev())
            .collect();
        let labels = all.iter().map(|one| one.label.clone()).collect();
        let numbers = all.iter().map(|one| one.number).collect();
        let strokes = all.into_iter().map(|one| one.stroke);
        self.send_run(run.name, labels, numbers, undone, strokes.collect());
        true
    }

    fn send_run(
        &mut self,
        name: String,
        labels: Vec<String>,
        numbers: Vec<u64>,
        undone: usize,
        strokes: Vec<Arc<SculptStroke>>,
    ) {
        self.asked.edits += 1;
        self.outbox.push(Commit {
            step: Step::Run {
                labels,
                numbers,
                undone,
            },
            transaction: Transaction {
                label: name,
                commands: strokes.into_iter().map(crate::Command::Sculpt).collect(),
            },
            release: false,
            holds: None,
        });
    }

    /// Has them written if the panel or the workspace they were made in is
    /// not there any more, or a live session is open.
    pub fn leave_run(&mut self) {
        let here = (self.mesh_panel, self.workspace);
        let live = self.live_session.is_some();
        if (self.run.as_ref()).is_some_and(|run| live || run.at != here) {
            self.write_run();
        }
    }

    /// Takes back the newest stroke in the hand. Returns whether there was
    /// one.
    pub(crate) fn undo_stroke(&mut self) -> bool {
        let Some(run) = &mut self.run else {
            return false;
        };
        let Some(one) = run.done.pop() else {
            return false;
        };
        run.owed.push((one.stroke.clone(), true));
        run.undone.push(one);
        self.history.back();
        true
    }

    /// Puts back the stroke in the hand last taken back.
    pub(crate) fn redo_stroke(&mut self) {
        let Some(run) = &mut self.run else {
            return;
        };
        if let Some(one) = run.undone.pop() {
            run.owed.push((one.stroke.clone(), false));
            run.done.push(one);
            self.history.forth();
        }
    }

    /// What the hand that has `target` is to do to the mesh, oldest first:
    /// strokes, and whether each is taken back or put back.
    pub fn owed(&mut self, target: &SculptTarget) -> Vec<(Arc<SculptStroke>, bool)> {
        let Some(run) = self.run.as_mut().filter(|run| run.target.same(target)) else {
            return Vec::new();
        };
        let owed = std::mem::take(&mut run.owed);
        self.drop_empty_run();
        owed
    }

    /// With its only stroke refused there is no run, once the hand has that
    /// off the mesh.
    fn drop_empty_run(&mut self) {
        self.run
            .take_if(|run| run.done.is_empty() && run.undone.is_empty() && run.owed.is_empty());
    }

    /// The oldest stroke in the hand that it is not known of whether the stage
    /// will take it.
    pub fn untried(&self) -> Option<Untried> {
        let done = &self.run.as_ref()?.done;
        let n = done.iter().position(|one| !one.tried)?;
        Some(Untried {
            number: done[n].number,
            n,
            stroke: done[n].stroke.clone(),
        })
    }

    /// Whether the stage will take that stroke, or why not: then it is kept,
    /// and the hand is to take it off the mesh. One that has left the hand
    /// meanwhile is the stage's to say.
    pub fn tried(&mut self, number: u64, result: Result<(), String>) {
        let Some(run) = &mut self.run else {
            return;
        };
        let is = |one: &RunStroke| one.number == number;
        let Err(why) = result else {
            let mut all = run.done.iter_mut().chain(&mut run.undone);
            if let Some(one) = all.find(|one| is(one)) {
                one.tried = true;
            }
            return;
        };
        if let Some(at) = run.done.iter().position(is) {
            let one = run.done.remove(at);
            run.owed.push((one.stroke.clone(), true));
            self.kept.push(Kept {
                name: run.name.clone(),
                strokes: vec![(one.label, one.stroke)],
                alone: true,
                why,
            });
        } else {
            run.undone.retain(|one| !is(one));
        }
        run.shelves.drop_these(&[number]);
        run.shelves.take_back(&run.done, &mut run.undone);
        self.drop_empty_run();
        self.history.withdraw(&[number]);
    }

    /// Keeps the strokes of a run on `name` that the stage would not take.
    /// Returns the step of those it took.
    pub fn left_out(&mut self, step: Step, name: &str, left: Vec<LeftOut>) -> Step {
        let Step::Run {
            mut labels,
            mut numbers,
            mut undone,
        } = step
        else {
            return step;
        };
        let done = labels.len() - undone;
        // From the last, so that the places of the others stay.
        let mut kept = Vec::new();
        for one in left.into_iter().rev() {
            let label = labels.remove(one.n);
            if one.n < numbers.len() {
                self.history.withdraw(&[numbers.remove(one.n)]);
            }
            if one.n >= done {
                undone -= 1;
                continue; // it was taken back
            }
            kept.push(Kept {
                name: name.into(),
                strokes: vec![(label, one.stroke)],
                alone: true,
                why: one.why,
            });
        }
        self.kept.extend(kept.into_iter().rev());
        Step::Run {
            labels,
            numbers,
            undone,
        }
    }

    /// The stage would not take a run at all, for no stroke of it.
    pub fn run_refused(&mut self, step: &Step, transaction: Transaction, why: &str) {
        let Step::Run {
            labels,
            numbers,
            undone,
        } = step
        else {
            return;
        };
        self.history.withdraw(numbers);
        let strokes = transaction
            .commands
            .into_iter()
            .filter_map(|command| match command {
                crate::Command::Sculpt(stroke) => Some(stroke),
                _ => None,
            });
        let done = labels.len() - undone;
        let strokes: Vec<_> = labels.iter().cloned().zip(strokes).take(done).collect();
        if !strokes.is_empty() {
            self.kept.push(Kept {
                name: transaction.label,
                strokes,
                alone: false,
                why: why.into(),
            });
        }
    }

    /// The scene took its last step back for good; returns its label. The
    /// strokes it does not have yet are no steps of its.
    pub fn forget_step(&mut self) -> Option<String> {
        let mut own: Vec<u64> = Vec::new();
        for (step, _) in self.on_their_way() {
            if let Step::Run { numbers, .. } = step {
                own.extend(numbers);
            }
        }
        if let Some(run) = &self.run {
            own.extend(run.done.iter().map(|one| one.number));
        }
        self.history.forget(&own)
    }

    /// Tries all kept strokes again.
    pub fn try_kept(&mut self) {
        self.write_run();
        for kept in std::mem::take(&mut self.kept) {
            let (labels, strokes): (Vec<String>, Vec<_>) = kept.strokes.into_iter().unzip();
            // Their steps come behind what is on its way there.
            self.send_run(kept.name, labels, Vec::new(), 0, strokes);
        }
    }

    /// Gives up the kept strokes that the user is told of, the first ones.
    pub fn leave_out(&mut self) {
        if !self.kept.is_empty() {
            self.kept.remove(0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Command;
    use ovrig_types::{PathId, TimeRange};

    fn session() -> Session {
        Session::new(TimeRange::default())
    }

    /// What the stage had to put back is there again once every stroke since
    /// was refused, and gone once one of them landed.
    #[test]
    fn a_refused_stroke_takes_no_redo_with_it() {
        let undone = |session: &Session| -> Vec<String> {
            let undone = session.history.undone();
            undone.map(|(_, label)| label.to_string()).collect()
        };
        let mut session = session();
        session.history.record("a");
        session.history.undo();
        session.stroke("b".into(), "Smile", stroke(1, 0.1));
        session.stroke("c".into(), "Smile", stroke(1, 0.1));
        assert!(undone(&session).is_empty());
        for left in [1, 0] {
            let number = session.untried().unwrap().number;
            session.tried(number, Err("no".into()));
            assert_eq!(undone(&session).len(), usize::from(left == 0));
        }
        assert_eq!(undone(&session), ["a"]);
        // The same of one that the write says it of, with another in the hand
        // by then.
        session.stroke("d".into(), "Smile", stroke(1, 0.1));
        session.write_run();
        let commit = session.outbox.pop().unwrap();
        session.stroke("e".into(), "Smile", stroke(1, 0.1));
        session.run_refused(&commit.step, commit.transaction, "no");
        assert!(undone(&session).is_empty(), "e is there");
        assert!(session.undo_stroke());
        assert_eq!(undone(&session), ["e"]);
        session.redo_stroke();
        let number = session.untried().unwrap().number;
        session.tried(number, Err("no".into()));
        assert_eq!(undone(&session), ["a"]);
        // One that lands is the last of it.
        session.stroke("f".into(), "Smile", stroke(1, 0.1));
        session.write_run();
        let commit = session.outbox.pop().unwrap();
        session.stroke("g".into(), "Smile", stroke(1, 0.1));
        session.stepped(commit.step, String::new());
        let number = session.untried().unwrap().number;
        session.tried(number, Err("no".into()));
        assert!(undone(&session).is_empty());
        assert_eq!(session.history.undo_depth(), 1);
    }

    #[test]
    fn why_a_stroke_is_refused_is_said_without_paths_and_with_what_to_do() {
        let says = |why: &str| {
            let kept = Kept {
                name: "Smile".into(),
                strokes: Vec::new(),
                alone: true,
                why: why.into(),
            };
            kept.reason()
        };
        assert_eq!(
            says("commit: edit: /Biped/Rig/Shapes/body_geo/Smile.offsets: is animated"),
            "its offsets are animated. Delete their keys, then try again"
        );
        assert!(says("edit: no offset of the shape moves these points").contains("another pose"));
        // What is not known is said as it is, but for the calls and paths.
        assert_eq!(
            says("commit: edit: /Biped/Rig: the rig does not evaluate."),
            "the rig does not evaluate. Try again, or leave it out"
        );
        assert_eq!(
            says(""),
            "the stage did not take it. Try again, or leave it out"
        );
        for why in [
            "edit: /A/B.offsets: is connected, so it has no offsets",
            "/A: gone",
        ] {
            assert!(
                !says(why).contains('/') && !says(why).contains("edit:"),
                "{}",
                says(why)
            );
        }
    }

    /// A stroke that moves one point by as much along x.
    fn stroke(on: u32, by: f32) -> SculptStroke {
        SculptStroke {
            target: SculptTarget::Shape {
                mesh: PathId(1),
                samples: vec![PathId(on.into())],
            },
            point_count: 4,
            points: vec![0],
            before: vec![0.0; 3],
            after: vec![by, 0.0, 0.0],
            normalise: false,
            rows: None,
            dabs: 1,
            seconds: 0.0,
            pose: 1,
            own: Vec::new(),
        }
    }

    fn draw(session: &mut Session, names: &[&str]) {
        for name in names {
            session.stroke(name.to_string(), "Smile", stroke(2, 1.0));
        }
    }

    fn done(session: &Session) -> Vec<&str> {
        session.history.done().map(|(_, label)| label).collect()
    }

    fn undone(session: &Session) -> Vec<&str> {
        session.history.undone().map(|(_, label)| label).collect()
    }

    /// The labels of the runs that wait, and how many are undone.
    fn sent(session: &Session) -> Vec<(Vec<String>, usize)> {
        let of = |commit: &Commit| match &commit.step {
            Step::Run { labels, undone, .. } => Some((labels.clone(), *undone)),
            _ => None,
        };
        session.outbox.iter().filter_map(of).collect()
    }

    fn owned(names: &[&str]) -> Vec<String> {
        names.iter().map(|name| name.to_string()).collect()
    }

    #[test]
    fn the_only_stroke_in_the_hand_goes_off_the_mesh_when_it_is_refused() {
        let mut session = session();
        draw(&mut session, &["one"]);
        let number = session.untried().unwrap().number;
        session.tried(number, Err("no".into()));
        let target = stroke(2, 1.0).target;
        let owed = session.owed(&target);
        assert!(owed.len() == 1 && owed[0].1, "it is to be taken back");
        assert!(session.run().is_none(), "and no run is left of it");
        assert_eq!((session.kept.len(), session.unwritten()), (1, 1));
        assert!(!session.write_run() && session.outbox.is_empty());
    }

    #[test]
    fn in_a_live_session_each_stroke_is_written_at_pen_up() {
        let mut session = session();
        draw(&mut session, &["one"]);
        session.live_session = Some("Review".into());
        session.leave_run();
        assert!(session.run().is_none(), "one from before it does not wait");
        assert_eq!(sent(&session), [(owned(&["one"]), 0)]);
        session.outbox.clear();
        draw(&mut session, &["two", "three"]);
        assert!(session.run().is_none());
        let steps = session.outbox.iter();
        let steps = steps.map(|c| (c.step.clone(), c.transaction.label.as_str()));
        let edits = [(Step::Edit, "two"), (Step::Edit, "three")];
        assert!(steps.eq(edits));
        session.outbox.clear();
        session.live_session = None;
        draw(&mut session, &["four"]);
        assert!(session.run().is_some() && session.outbox.is_empty());
    }

    #[test]
    fn strokes_their_undo_and_redo_stay_in_the_hand() {
        let mut session = session();
        let changes = session.history.changes();
        draw(&mut session, &["a", "b", "c"]);
        session.undo();
        session.undo();
        session.redo();
        assert!(session.outbox.is_empty() && !session.unsettled());
        assert_eq!(
            (done(&session), undone(&session)),
            (vec!["a", "b"], vec!["c"])
        );
        assert_eq!(session.history.changes(), changes, "the stage is as it was");
        assert_eq!(session.unwritten(), 2);
        let target = stroke(2, 1.0).target;
        let owed: Vec<bool> = session
            .owed(&target)
            .iter()
            .map(|(_, back)| *back)
            .collect();
        assert_eq!(owed, [true, true, false]);
        assert!(session.owed(&target).is_empty(), "each once");
    }

    #[test]
    fn an_undo_past_the_first_stroke_takes_the_undone_ones_along() {
        let mut session = session();
        session.history.record("before");
        draw(&mut session, &["a", "b"]);
        for _ in 0..3 {
            session.undo();
        }
        assert_eq!(sent(&session), [(owned(&["a", "b"]), 2)]);
        assert_eq!(session.outbox.last().unwrap().step, Step::Undo);
        for commit in std::mem::take(&mut session.outbox) {
            session.stepped(commit.step, commit.transaction.label);
        }
        assert!(done(&session).is_empty());
        assert_eq!(undone(&session), ["b", "a", "before"], "the next one last");
    }

    #[test]
    fn whatever_else_goes_to_the_stage_goes_behind_the_strokes() {
        let mut session = session();
        draw(&mut session, &["a", "b"]);
        session.undo();
        session.commit(
            Transaction {
                label: "New shape".into(),
                commands: Vec::new(),
            },
            false,
        );
        assert_eq!(sent(&session), [(owned(&["a", "b"]), 1)]);
        assert_eq!(session.outbox[1].transaction.label, "New shape");
        // A stroke now has its step after that one, and goes by itself.
        draw(&mut session, &["c"]);
        assert!(session.run().is_none());
        for commit in std::mem::take(&mut session.outbox) {
            session.stepped(commit.step, commit.transaction.label);
        }
        assert_eq!(done(&session), ["a", "New shape", "c"]);
        assert!(undone(&session).is_empty());
    }

    /// The default time is no number, and is the same as itself all the same.
    #[test]
    fn strokes_on_a_meshs_own_points_are_one_run() {
        let mut session = session();
        for _ in 0..2 {
            let target = SculptTarget::Points {
                mesh: PathId(1),
                time: f64::NAN,
            };
            let pose = 0;
            let own = SculptStroke {
                target,
                pose,
                ..stroke(2, 1.0)
            };
            session.stroke("a".into(), "Body", own);
        }
        session.undo();
        let target = session.run().unwrap().target().clone();
        assert_eq!(session.owed(&target).len(), 1);
        session.write_run();
        assert_eq!(sent(&session), [(owned(&["a", "a"]), 1)]);
    }

    #[test]
    fn strokes_on_another_shape_are_another_run() {
        let mut session = session();
        draw(&mut session, &["a"]);
        session.stroke("b".into(), "Frown", stroke(3, 1.0));
        assert_eq!(sent(&session), [(owned(&["a"]), 0)]);
        assert_eq!(session.run().unwrap().done().len(), 1);
        session.mesh_panel = "other";
        session.leave_run();
        assert_eq!(sent(&session).len(), 2);
    }

    /// Has the scene take the run that waits but for these strokes.
    fn land_without(session: &mut Session, left: &[usize]) {
        let commit = session.outbox.remove(0);
        let left = left.iter().map(|n| LeftOut {
            n: *n,
            stroke: match &commit.transaction.commands[*n] {
                Command::Sculpt(stroke) => stroke.clone(),
                other => panic!("{other:?}"),
            },
            why: "no".into(),
        });
        let name = commit.transaction.label.clone();
        let step = session.left_out(commit.step, &name, left.collect());
        session.stepped(step, name);
    }

    #[test]
    fn one_bad_stroke_is_left_out_of_a_run_and_never_holds_the_others() {
        let mut session = session();
        session.history.record("before");
        draw(&mut session, &["a", "b", "c", "d", "e"]);
        session.undo();
        session.undo();
        session.write_run();
        // The fourth had been taken back: nobody misses it.
        land_without(&mut session, &[1, 3]);
        assert_eq!(done(&session), ["before", "a", "c"]);
        assert_eq!(undone(&session), ["e"]);
        assert_eq!(session.unwritten(), 1);
        assert_eq!(session.kept[0].strokes[0].0, "b");
        session.try_kept();
        assert_eq!(sent(&session), [(owned(&["b"]), 0)]);
        land_without(&mut session, &[0]);
        assert_eq!(done(&session), ["before", "a", "c"], "not this time either");
        assert_eq!(session.unwritten(), 1);
        session.leave_out();
        assert_eq!(session.unwritten(), 0);
    }

    #[test]
    fn a_stroke_known_to_be_bad_leaves_the_hand_at_once_from_where_it_stands() {
        let mut session = session();
        draw(&mut session, &["a", "b", "c"]);
        let first = session.untried().unwrap();
        assert_eq!(first.n, 0);
        session.tried(first.number, Ok(()));
        let second = session.untried().unwrap();
        assert_eq!(second.n, 1);
        session.tried(second.number, Err("no".into()));
        assert_eq!(done(&session), ["a", "c"]);
        assert_eq!(session.kept[0].strokes[0].0, "b");
        let owed = session.owed(&second.stroke.target);
        assert!(owed.len() == 1 && owed[0].1, "the mesh is to lose it");
        assert_eq!(session.untried().unwrap().n, 1, "the third is now second");
        session.write_run();
        assert_eq!(sent(&session), [(owned(&["a", "c"]), 0)]);
        // An answer that comes late is the stage's to give.
        session.tried(first.number, Err("no".into()));
        assert_eq!(session.kept.len(), 1);
    }

    #[test]
    fn a_run_refused_for_no_stroke_of_it_is_kept_whole() {
        let mut session = session();
        session.history.record("before");
        draw(&mut session, &["a", "b", "c"]);
        session.undo();
        session.write_run();
        let commit = session.outbox.remove(0);
        session.run_refused(&commit.step, commit.transaction, "locked");
        assert_eq!(done(&session), ["before"]);
        assert!(undone(&session).is_empty());
        assert_eq!(session.unwritten(), 2);
        session.try_kept();
        assert_eq!(sent(&session), [(owned(&["a", "b"]), 0)]);
    }

    #[test]
    fn a_step_taken_back_for_good_is_not_a_stroke_in_the_hand() {
        let mut session = session();
        session.history.record("New shape");
        draw(&mut session, &["a"]);
        assert_eq!(session.forget_step().as_deref(), Some("New shape"));
        session.write_run();
        assert_eq!(session.forget_step(), None);
        assert_eq!(done(&session), ["a"]);
    }
}
