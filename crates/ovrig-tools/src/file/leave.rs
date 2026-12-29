//! The question on the way out: closing ovRig with unsaved edits asks Save,
//! Discard or Cancel, on the panel the File menu's own questions are on.
//!
//! The app says that it is to close ([`Leave::Asked`]). This finds out what
//! is unsaved, asks, has everything written when the answer is Save, and
//! says when the app may go ([`Leave::Agreed`]). Whatever the File tool had
//! open stays as it was under the question, for Cancel to go back to.
//!
//! Strokes that the stage would not take are asked about apart, once all else
//! is saved or when they keep it from being: leave them out and stay, or try
//! a run refused as a whole again, close without them, or Cancel.

use super::*;
use ovrig_core::Leave;

/// How a question's answers stand on the panel.
const DISCARD: usize = 1;
const CANCEL: usize = 2;

/// What there is to go by between the question and the end.
#[derive(Default)]
pub(super) struct WayOut {
    /// The question, while it is on show.
    pub(super) question: Option<Browser>,
    /// It is about strokes the stage would not take. This is settled as it
    /// comes up: no button turns into another under a finger.
    refused: bool,
    /// The scene was away the last time the question was looked at.
    away: bool,
    ticks: u32,
    /// The text editor's text was sent to the stage.
    applied: bool,
    sent: Option<Sent>,
}

/// A save asked for on the way out.
struct Sent {
    /// [`Session::saves`] before it.
    saves: u64,
    /// It gives the stage a file of its own, and says nothing yet of the
    /// layers under it.
    root_only: bool,
}

impl File {
    /// What has unsaved edits, by the names of the layers: what every
    /// question about unsaved edits goes by. The scene has to be home.
    pub(super) fn unsaved(&mut self, ctx: &mut ToolContext<'_>) -> Vec<String> {
        self.look(ctx.scene, ctx.session);
        self.unsaved_seen(ctx.session)
    }

    /// The same as last seen, with nothing asked of the scene.
    fn unsaved_seen(&self, session: &Session) -> Vec<String> {
        let dirty = self.layers.iter().filter(|l| l.dirty);
        let mut names: Vec<String> = dirty.map(|l| l.name.clone()).collect();
        // A scene without a file has no layer that says so.
        if !self.layers.iter().any(|l| l.root) && session.history.undo_depth() > 0 {
            names.push("the scene, which has no file".into());
        }
        names
    }

    /// Whether something may be unsaved, by what is known without asking.
    pub(super) fn may_be_unsaved(&self, session: &Session) -> bool {
        self.seen != session.history.changes()
            || self.text.unapplied()
            || !self.unsaved_seen(session).is_empty()
    }

    /// Whether what the user saved is still being written.
    fn writes(&self) -> bool {
        match &self.job {
            Job::SaveCheck { .. }
            | Job::Settling(Next::Save(_))
            | Job::Saving { .. }
            | Job::Exporting { .. }
            | Job::Putting { .. }
            | Job::Adopting { .. } => true,
            Job::None | Job::Settling(Next::Open(_)) => false,
            Job::Fetching { .. } | Job::Opening { .. } => false,
        }
    }

    /// One frame of closing, if the app is to close.
    pub(super) fn tick_leave(&mut self, ctx: &mut ToolContext<'_>) {
        match ctx.session.closing.leave {
            Leave::Not => self.way_out = WayOut::default(),
            // The question comes when the hand is done.
            Leave::Asked if ctx.session.closing.hand => {}
            Leave::Asked | Leave::Asking => self.ask_to_leave(ctx),
            Leave::Saving => self.save_and_leave(ctx),
            // A file half written is no file.
            Leave::Discarding if matches!(self.job, Job::Putting { .. }) => {}
            Leave::Discarding => ctx.session.closing.leave = Leave::Agreed,
            Leave::Agreed => {}
        }
    }

    /// Asks when something is unsaved, or may be once it has landed, and
    /// agrees when nothing is. While the question is on show it follows what
    /// lands under it.
    fn ask_to_leave(&mut self, ctx: &mut ToolContext<'_>) {
        let away = ctx.session.landing;
        let back = std::mem::replace(&mut self.way_out.away, away) && !away;
        let first = ctx.session.closing.leave == Leave::Asked;
        let looks = !away && (first || back || self.way_out.ticks == 0);
        self.way_out.ticks = (self.way_out.ticks + 1) % LOOK_EVERY;
        let mut left = match looks {
            true => self.unsaved(ctx),
            false => self.unsaved_seen(ctx.session),
        };
        if self.text.unapplied() {
            left.push(format!("what is typed in {}", self.text.name()));
        }
        if let Some(run) = ctx.session.run().filter(|run| !run.done().is_empty()) {
            left.push(format!(
                "{} on {}",
                count(run.done().len(), "stroke"),
                run.name
            ));
        }
        let underway = ctx.session.on_their_way().next().is_some();
        if first {
            let known = looks || self.seen == ctx.session.history.changes();
            let moves = underway || ctx.session.closing.held || self.writes();
            let alone = left.is_empty() && known && !moves && !self.text.applying();
            self.way_out.refused |= alone;
        }
        self.way_out.refused &= !ctx.session.kept.is_empty();
        if self.way_out.refused {
            let question = refused_strokes(&ctx.session.kept, "Close without them");
            return self.show_leave(ctx.session, question);
        }
        left.extend(ctx.session.kept.iter().map(strokes_on));
        if underway || ctx.session.closing.held || self.text.applying() {
            left.push("edits still on their way".into());
        } else if left.is_empty() && self.writes() {
            left.push("what is being saved".into());
        }
        if left.is_empty() {
            // With the scene away the last look will do, if nothing was
            // done since.
            if looks || self.seen == ctx.session.history.changes() {
                ctx.session.closing.leave = Leave::Agreed;
                self.way_out.question = None;
            } else if first {
                // The scene is away with nothing of the user's, and says
                // what there is as soon as it is back.
                ctx.session.said = Some("Closing\u{2026}".into());
            }
            return;
        }
        let question = Question {
            kind: "close",
            text: match self.doc.name.as_str() {
                "" => "Save the edits first?".into(),
                name => format!("Save the edits to {name} first?"),
            },
            detail: format!(
                "Unsaved: {}. Discard closes ovRig without them.",
                listed(&left)
            ),
            answers: vec!["Save", "Discard", "Cancel"],
        };
        self.show_leave(ctx.session, question);
    }

    fn show_leave(&mut self, session: &mut Session, question: Question) {
        let panel = self.way_out.question.take();
        let mut panel = panel.unwrap_or_else(|| Browser::new(Purpose::Ask));
        panel.question = Some(question);
        self.way_out.question = Some(panel);
        session.closing.leave = Leave::Asking;
    }

    /// The answer to the question.
    pub(super) fn answer_leave(&mut self, session: &mut Session, index: usize) {
        let refused = std::mem::take(&mut self.way_out).refused;
        session.closing.leave = match index {
            // As with the same button at the brush, the app stays.
            0 if refused && session.kept.iter().all(|kept| kept.alone) => {
                session.kept.clear();
                Leave::Not
            }
            0 if refused => {
                session.try_kept();
                Leave::Saving
            }
            // Save was the answer before: what is left to save still is.
            DISCARD if refused => {
                session.kept.clear();
                Leave::Saving
            }
            0 => {
                // The File panels are in the way of the questions a save asks.
                self.close();
                Leave::Saving
            }
            DISCARD => Leave::Discarding,
            _ => Leave::Not,
        };
    }

    /// Cancel, Escape, the X or a tap beside it.
    pub(super) fn cancel_leave(&mut self, session: &mut Session) {
        self.answer_leave(session, CANCEL);
    }

    /// Stays open: a save that failed has said why, or `why` does.
    fn stay(&mut self, session: &mut Session, why: Option<String>) {
        self.way_out = WayOut::default();
        session.closing.leave = Leave::Not;
        if why.is_some() {
            session.said = why;
        }
    }

    /// Asks what becomes of the strokes the stage would not take.
    fn ask_of_refused(&mut self, session: &mut Session) {
        self.way_out = WayOut {
            refused: true,
            ..WayOut::default()
        };
        session.closing.leave = Leave::Asked;
    }

    /// Save was the answer: once all that was done has reached the stage it
    /// is saved as File > Save does, or as Save as does for a stage without
    /// a file, and the app may go when nothing is unsaved after it.
    fn save_and_leave(&mut self, ctx: &mut ToolContext<'_>) {
        let closing = ctx.session.closing;
        let waits = closing.held || closing.hand || self.busy() || self.text.applying();
        // A question of the save's own, or the Save as panel, is on show.
        if waits || self.browser.is_some() || ctx.session.write_work() {
            return;
        }
        if self.text.unapplied() {
            if self.way_out.applied {
                let why = match self.text.trouble() {
                    Some(why) => format!("Not saved: {}: {why}", self.text.name()),
                    None => format!("Not saved: apply the text of {} first", self.text.name()),
                };
                return self.stay(ctx.session, Some(why));
            }
            self.way_out.applied = true;
            return self.text.apply(ctx.session, false, false);
        }
        if ctx.session.kept.iter().any(|kept| !kept.alone) {
            // No file is written without a whole run.
            return self.ask_of_refused(ctx.session);
        }
        let sent = self.way_out.sent.take();
        if sent.as_ref().is_some_and(|s| s.saves == ctx.session.saves) {
            return self.stay(ctx.session, None);
        }
        let clean = self.unsaved(ctx).is_empty();
        if clean && !ctx.session.kept.is_empty() {
            return self.ask_of_refused(ctx.session);
        }
        if clean {
            ctx.session.closing.leave = Leave::Agreed;
            return;
        }
        if sent.is_some_and(|s| !s.root_only) {
            // Edits made meanwhile, or a layer that cannot be written.
            ctx.session.closing.leave = Leave::Asked;
            return;
        }
        let root = self.layers.iter().find(|l| l.root).map(|l| l.path.clone());
        let known = self.doc.known && self.doc.stats.is_empty();
        if !matches!(self.desk, Desk::Open(_)) || root.is_some() && !known {
            return;
        }
        let etag = root.as_ref().and_then(|path| self.doc.etags.get(path));
        let homeless = root.is_none() || etag.is_some_and(String::is_empty);
        self.way_out.sent = Some(Sent {
            saves: ctx.session.saves,
            root_only: homeless || self.doc.remote,
        });
        if homeless {
            self.open_panel(Purpose::SaveAs);
        } else {
            self.start_save(ctx, None);
        }
    }

    /// Runs `answer.next`, `answer.previous` and `answer.enter`, which the
    /// keys ask for, on the question on show. Returns whether there is one.
    pub(super) fn key_answer(&mut self, ctx: &mut ToolContext<'_>, command: &str) -> bool {
        let panel = self.way_out.question.as_mut().or(self.browser.as_mut());
        let Some(panel) = panel.filter(|panel| panel.question.is_some()) else {
            return false;
        };
        match command {
            "answer.next" => panel.turn_answer(1),
            "answer.previous" => panel.turn_answer(-1),
            _ => {
                let index = panel.lit;
                match self.way_out.question.is_some() {
                    true => self.answer_leave(ctx.session, index),
                    false => self.answer(ctx, index),
                }
            }
        }
        true
    }
}

/// Names as a sentence has room for.
pub(super) fn listed(names: &[String]) -> String {
    const ROOM: usize = 4;
    match names.len() {
        0..=ROOM => names.join(", "),
        n => format!("{} and {} more", names[..ROOM - 1].join(", "), n + 1 - ROOM),
    }
}
