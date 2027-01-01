//! How long a hand waits: what each frame took of the app's own work apart
//! from the renderer's, and how long a press goes without an answer.
//!
//! An answer is the first presented frame that shows something else than the
//! one before it, whatever it shows. A press is timed from where the script
//! plays it, at the start of a frame: a hand's comes between two frames, and
//! waits for the next one to begin on top of this.

/// One frame as the shell timed it, in seconds.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Frame {
    /// The script step's input, played before the frame was drawn.
    pub input: f64,
    /// All of it.
    pub total: f64,
    /// What it waited for the renderer: its step and the present.
    pub renderer: f64,
    /// Whether it showed something else than the last one.
    pub changed: bool,
    /// When it was on screen.
    pub end: f64,
}

/// A press and the frame that answered it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Answer {
    /// From the press to the end of that frame, in seconds.
    pub took: f64,
    /// How much of it was the renderer's.
    pub renderer: f64,
    /// How many frames it took: 1 is the next one.
    pub frames: u32,
    /// Nothing changed while the button was down: timed from its release.
    pub on_lift: bool,
    /// The picture was changing before the press, so the change that was
    /// taken for its answer may be another.
    pub unsure: bool,
}

/// The frames and the presses since a script's last `lap`.
#[derive(Debug, Default)]
pub struct Pace {
    input: Vec<f64>,
    ours: Vec<f64>,
    renderer: Vec<f64>,
    answers: Vec<Answer>,
    waiting: Vec<(f64, Answer)>,
    last: Option<Answer>,
    unanswered: usize,
    moving: bool,
    acted: Option<f64>,
    shown: f64,
}

/// The value that `share` of them do not exceed (0 of none).
pub fn percentile(values: &[f64], share: f64) -> f64 {
    let mut sorted = values.to_vec();
    sorted.sort_by(f64::total_cmp);
    let rank = (share * sorted.len() as f64).ceil() as usize;
    sorted.get(rank.max(1) - 1).copied().unwrap_or(0.0)
}

/// `p50 / p95 / worst` of times in seconds, in milliseconds.
fn spread(values: &[f64]) -> String {
    let ms = |share| percentile(values, share) * 1e3;
    format!("{:.2} / {:.2} / {:.2}", ms(0.5), ms(0.95), ms(1.0))
}

impl Pace {
    /// A button, a finger or a key went down, or a command was given.
    pub fn press(&mut self, now: f64) {
        self.acted = Some(now);
        self.last = None;
        let answer = Answer {
            unsure: self.moving,
            ..Answer::default()
        };
        self.waiting.push((now, answer));
    }

    /// It came up. A press nothing has answered is timed from here.
    pub fn lift(&mut self, now: f64) {
        self.acted = Some(now);
        if let Some((since, answer)) = self.waiting.last_mut() {
            *since = now;
            *answer = Answer {
                on_lift: true,
                unsure: answer.unsure,
                ..Answer::default()
            };
        }
    }

    /// A frame is on screen.
    pub fn frame(&mut self, frame: Frame) {
        self.input.push(frame.input);
        self.ours.push((frame.total - frame.renderer).max(0.0));
        self.renderer.push(frame.renderer);
        self.moving = frame.changed;
        self.shown = frame.end;
        for (since, answer) in &mut self.waiting {
            answer.frames += 1;
            answer.renderer += frame.renderer;
            answer.took = frame.end - *since;
        }
        if frame.changed {
            self.last = self.waiting.last().map(|w| w.1).or(self.last);
            let answered = self.waiting.drain(..).map(|(_, answer)| answer);
            self.answers.extend(answered);
        }
    }

    /// From the last press or release to the last frame on screen.
    pub fn since_act(&self) -> Option<f64> {
        self.acted.map(|at| (self.shown - at).max(0.0))
    }

    /// The answer to the last press, once there is one.
    pub fn last_answer(&self) -> Option<Answer> {
        self.last
    }

    /// The lap is over: what it has timed, and a new one begins. A press
    /// that nothing has answered by now never was.
    pub fn lap(&mut self) -> Pace {
        let mut done = std::mem::take(self);
        done.unanswered = done.waiting.len();
        self.moving = done.moving;
        self.acted = done.acted;
        self.last = done.last;
        self.shown = done.shown;
        done
    }

    /// What a `lap` prints of it.
    pub fn lines(&self) -> Vec<String> {
        let mut lines = vec![format!(
            "ms p50 / p95 / worst: ours {}, of that input {}; renderer {}",
            spread(&self.ours),
            spread(&self.input),
            spread(&self.renderer),
        )];
        if !self.answers.is_empty() || self.unanswered > 0 {
            let count = |what: fn(&Answer) -> bool| self.answers.iter().filter(|a| what(a)).count();
            let took: Vec<f64> = self.answers.iter().map(|a| a.took).collect();
            let ours: Vec<f64> = (self.answers.iter())
                .map(|a| (a.took - a.renderer).max(0.0))
                .collect();
            lines.push(format!(
                "ms p50 / p95 / worst: {} presses answered in {}, ours of that {}; {} in the next frame, \
                 {} only on lifting, {} never, {} while the picture was changing anyway",
                self.answers.len(),
                spread(&took),
                spread(&ours),
                count(|a| a.frames == 1 && !a.on_lift),
                count(|a| a.on_lift),
                self.unanswered,
                count(|a| a.unsure),
            ));
        }
        lines
    }

    /// Whether the app's own part of the frames kept to `p95` and `worst`.
    pub fn check_ours(&self, p95: f64, worst: f64) -> Result<String, String> {
        within("the app's own part of a frame", &self.ours, p95, worst)
    }

    /// Whether the script's input kept to `p95`.
    pub fn check_input(&self, p95: f64) -> Result<String, String> {
        within("an input", &self.input, p95, f64::INFINITY)
    }

    /// Whether each press was answered in `below`, on lifting only if
    /// `lift` allows it.
    pub fn check_answer(&self, below: f64, lift: bool) -> Result<String, String> {
        let late = self.answers.iter().filter(|a| a.took * 1e3 > below).count();
        let lifted = self.answers.iter().filter(|a| a.on_lift).count();
        let worst = self.answers.iter().map(|a| a.took).fold(0.0, f64::max) * 1e3;
        let count = self.answers.len() + self.unanswered;
        if count == 0 {
            return Err("nothing was pressed in the last lap".into());
        }
        if late > 0 || self.unanswered > 0 || lifted > 0 && !lift {
            return Err(format!(
                "of {count} presses {late} were answered later than {below} ms (worst {worst:.2}), \
                 {} never and {lifted} only on lifting",
                self.unanswered
            ));
        }
        Ok(format!(
            "{count} presses were answered in {worst:.2} ms at worst"
        ))
    }
}

fn within(what: &str, values: &[f64], p95: f64, worst: f64) -> Result<String, String> {
    if values.is_empty() {
        return Err("no lap was timed".into());
    }
    let found = [
        percentile(values, 0.95) * 1e3,
        percentile(values, 1.0) * 1e3,
    ];
    let said = format!(
        "{what} took {:.2} ms at p95, {:.2} at worst",
        found[0], found[1]
    );
    if found[0] <= p95 && found[1] <= worst {
        Ok(said)
    } else if worst.is_finite() {
        Err(format!("{said}, over {p95} or {worst}"))
    } else {
        Err(format!("{said}, over {p95} at p95"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(pace: &mut Pace, end: f64, changed: bool) {
        pace.frame(Frame {
            input: 0.001,
            total: 0.010,
            renderer: 0.006,
            changed,
            end,
        });
    }

    #[test]
    fn a_percentile_is_one_of_the_values() {
        let values: Vec<f64> = (1..=20).rev().map(f64::from).collect();
        assert_eq!(percentile(&values, 0.5), 10.0);
        assert_eq!(percentile(&values, 0.95), 19.0);
        assert_eq!(percentile(&values, 1.0), 20.0);
        assert_eq!(percentile(&[], 0.95), 0.0);
    }

    #[test]
    fn a_press_is_answered_by_the_first_frame_that_changes() {
        let mut pace = Pace::default();
        pace.press(0.0);
        frame(&mut pace, 0.010, true);
        pace.press(0.010);
        frame(&mut pace, 0.020, false);
        frame(&mut pace, 0.030, false);
        frame(&mut pace, 0.055, true);
        let lap = pace.lap();
        assert_eq!(lap.answers.len(), 2);
        assert_eq!((lap.answers[0].frames, lap.answers[1].frames), (1, 3));
        assert!(!lap.answers[0].unsure && lap.answers[1].unsure);
        assert!((lap.answers[1].took - 0.045).abs() < 1e-9);
        assert!((lap.answers[1].renderer - 0.018).abs() < 1e-9);
        assert!(lap.check_answer(46.0, false).is_ok());
        assert!(lap.check_answer(33.0, false).is_err());
    }

    #[test]
    fn a_press_unanswered_while_down_is_timed_from_its_release() {
        let mut pace = Pace::default();
        pace.press(0.0);
        frame(&mut pace, 0.010, false);
        pace.lift(0.010);
        frame(&mut pace, 0.020, true);
        // A release after the answer waits for nothing.
        pace.lift(0.030);
        let lap = pace.lap();
        assert_eq!(lap.answers.len(), 1);
        assert!((lap.answers[0].took - 0.010).abs() < 1e-9);
        assert!(lap.check_answer(33.0, true).is_ok());
        assert!(lap.check_answer(33.0, false).is_err());
    }

    #[test]
    fn a_press_nothing_answers_fails_and_so_does_a_lap_without_any() {
        let mut pace = Pace::default();
        assert!(pace.lap().check_answer(33.0, true).is_err());
        assert!(pace.lap().check_ours(16.0, 33.0).is_err());
        pace.press(0.0);
        frame(&mut pace, 0.010, false);
        let lap = pace.lap();
        assert!(lap.check_answer(33.0, true).is_err());
        assert!(lap.lines()[1].contains("1 never"));
    }

    #[test]
    fn the_renderers_time_is_not_the_apps() {
        let mut pace = Pace::default();
        frame(&mut pace, 0.010, true);
        assert!(pace.check_ours(4.1, 4.1).is_ok());
        assert!(pace.check_ours(3.9, 33.0).is_err());
        assert!(pace.check_input(1.1).is_ok());
        assert!(pace.check_input(0.9).is_err());
        assert_eq!(pace.since_act(), None);
        pace.press(0.010);
        frame(&mut pace, 0.030, true);
        // What came of the last press outlives the lap it was made in.
        pace.lap();
        assert!((pace.since_act().unwrap() - 0.020).abs() < 1e-9);
    }
}
