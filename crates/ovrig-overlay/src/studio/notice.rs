//! The notice: why a stroke cannot be drawn, and what would let it, or what
//! was done, and the way back.

use super::{middle, Answer, Hold, Stage, Touch};
use crate::ink::{Ink, GOING};
use crate::{layers, theme, Icon};
use ovrig_types::draw::DrawList;
use ovrig_types::{font, Rect, Vec2};

/// How long a notice stands, and how much of that it fades for.
const STANDS: f32 = 4.0;
const FADES: f32 = 0.33;
/// How long one that offers to undo stands.
const UNDOES: f32 = 7.0;
/// A button: where a finger lands, 2 pixels more than is drawn above and
/// under it.
const BUTTON: (f32, f32) = (150.0, 44.0);
/// The widest the words get before they take a second line.
const WIDEST: f32 = 560.0;
const LINE: f32 = 19.0;

/// What a notice offers to do about it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fix {
    /// Take the rig to the shape's pose.
    GoToPose,
    /// Hold the shape on where the rig is.
    HoldOn,
    /// Take back what was just done.
    Undo,
    /// Give up what would not go.
    LeaveOut,
    /// Try once more.
    Again,
}

/// The ways to a shape that is not on.
const POSE: &[Fix] = &[Fix::HoldOn, Fix::GoToPose];

/// Why something cannot be done, said at the top of the pane.
#[derive(Clone, Debug, Default)]
pub struct Notice {
    why: String,
    /// What was told, and how many times in a row.
    told: (String, u32),
    fixes: &'static [Fix],
    /// It is news, and not a reason why something was not done.
    news: bool,
    left: f32,
    hold: Option<Hold<Fix>>,
}

impl Notice {
    /// Says why, with the ways out of it as buttons when there are any.
    /// Nothing happens until one is pressed.
    pub fn say(&mut self, why: &str, fixes: bool) {
        self.why.clear();
        self.why.push_str(why);
        self.told.1 = 0;
        self.fixes = if fixes { POSE } else { &[] };
        self.news = false;
        self.left = STANDS;
        self.hold = None;
    }

    /// Says what was done.
    pub fn tell(&mut self, what: &str) {
        self.say(what, false);
        self.news = true;
    }

    /// Says what was done once more. The same as what stands there is
    /// counted: said alike it would look like nothing had been heard.
    pub fn tell_again(&mut self, what: &str) {
        let times = match self.why() {
            Some(_) if self.told.1 > 0 && self.told.0 == what => self.told.1 + 1,
            _ => 1,
        };
        match times {
            1 => self.tell(what),
            many => self.tell(&format!("{what} ({many} times)")),
        }
        self.told = (what.to_string(), times);
    }

    /// Says what was done, with a button that takes it back.
    pub fn did(&mut self, what: &str) {
        self.tell(what);
        self.fixes = &[Fix::Undo];
        self.left = UNDOES;
    }

    /// Whether what it says can be taken back with its button.
    pub fn undoes(&self) -> bool {
        self.left > 0.0 && self.fixes == [Fix::Undo]
    }

    /// Says why strokes that are kept could not be written, until the user
    /// says what becomes of them.
    pub fn keep(&mut self, why: &str) {
        if self.keeps() && self.why == why {
            return;
        }
        self.say(why, false);
        self.fixes = &[Fix::LeaveOut, Fix::Again];
        self.left = f32::INFINITY;
    }

    /// Whether it asks what becomes of strokes.
    pub fn keeps(&self) -> bool {
        self.left > 0.0 && self.fixes.contains(&Fix::LeaveOut)
    }

    /// Says what is being done, until it is and the notice is taken down.
    pub fn wait(&mut self, what: &str) {
        self.say(what, false);
        self.left = f32::INFINITY;
    }

    /// Takes the notice down.
    pub fn clear(&mut self) {
        self.left = 0.0;
        self.hold = None;
    }

    /// What it says, while it stands.
    pub fn why(&self) -> Option<&str> {
        (self.left > 0.0).then_some(self.why.as_str())
    }

    /// The words in at most two lines of a pane.
    fn lines(&self, stage: &Stage) -> (String, Option<String>) {
        let room = WIDEST.min(stage.pane.width() - 76.0).max(40.0);
        if font::width(&self.why, 14.0) <= room {
            return (self.why.clone(), None);
        }
        // The last space the first line can end at.
        let fits = font::fitting(&self.why, room, 14.0);
        let end = self
            .why
            .char_indices()
            .take(fits + 1)
            .filter(|(_, c)| *c == ' ')
            .last()
            .map(|(at, _)| at);
        match end {
            Some(end) => (
                self.why[..end].to_string(),
                Some(font::fit(self.why[end..].trim_start(), room, 14.0)),
            ),
            None => (font::fit(&self.why, room, 14.0), None),
        }
    }

    /// Where a button is touched. Two lines or one, they stay put.
    pub fn place(&self, fix: Fix, stage: &Stage) -> Rect {
        let pane = stage.pane;
        let x = (pane.min.x + pane.max.x) * 0.5;
        let x = match fix {
            Fix::HoldOn | Fix::LeaveOut => x - 4.0 - BUTTON.0,
            Fix::GoToPose | Fix::Again => x + 4.0,
            Fix::Undo => x - BUTTON.0 * 0.5,
        };
        let more = if self.lines(stage).1.is_some() {
            LINE
        } else {
            0.0
        };
        Rect::from_xywh(x, pane.min.y + 60.0 + more, BUTTON.0, BUTTON.1)
    }

    /// Where its buttons are, while it has any.
    pub fn places(&self, stage: &Stage) -> Vec<Rect> {
        let there = self.left > 0.0;
        let fixes = self.fixes.iter().filter(|_| there);
        fixes.map(|fix| self.place(*fix, stage)).collect()
    }

    /// The button at a place.
    pub fn hit(&self, at: Vec2, stage: &Stage) -> Option<Fix> {
        if self.left <= 0.0 || !stage.reachable() {
            return None;
        }
        let mut fixes = self.fixes.iter().copied();
        fixes.find(|fix| self.place(*fix, stage).contains(at))
    }

    /// A contact landed.
    pub fn press(&mut self, touch: Touch, stage: &Stage) -> Answer<Fix> {
        let Some(fix) = self.hit(touch.at, stage) else {
            return Answer::Missed;
        };
        if self.hold.is_none() {
            self.hold = Some(Hold::new(touch, fix));
        }
        Answer::Took
    }

    /// A contact the notice has moved.
    pub fn moved(&mut self, touch: Touch) -> Answer<Fix> {
        match &mut self.hold {
            Some(hold) if hold.contact == touch.contact => {
                hold.follow(touch.at);
                Answer::Took
            }
            _ => Answer::Missed,
        }
    }

    /// A contact lifted, or was `cancelled` by the platform. Lifted on its
    /// button it does what the button says, and the notice is gone.
    pub fn release(&mut self, touch: Touch, cancelled: bool, stage: &Stage) -> Answer<Fix> {
        let Some(hold) = self.hold.filter(|h| h.contact == touch.contact) else {
            return Answer::Missed;
        };
        self.hold = None;
        if cancelled || self.hit(touch.at, stage) != Some(hold.part) {
            return Answer::Took;
        }
        self.clear();
        Answer::Did(hold.part)
    }

    /// Lets the notice run out, but not from under a finger.
    pub fn step(&mut self, dt: f32) {
        if self.hold.is_some() {
            self.left = self.left.max(FADES);
        } else {
            self.left = (self.left - dt).max(0.0);
        }
    }

    /// The words' plate.
    fn plate(&self, stage: &Stage) -> Rect {
        let (first, second) = self.lines(stage);
        let words =
            font::width(&first, 14.0).max(font::width(second.as_deref().unwrap_or(""), 14.0));
        let tall = if second.is_some() { 36.0 + LINE } else { 36.0 };
        let wide = words + 44.0;
        let x = (stage.pane.min.x + stage.pane.max.x - wide) * 0.5;
        Rect::from_xywh(x, stage.pane.min.y + 20.0, wide, tall)
    }

    /// What it covers, buttons and all, while it is drawn.
    pub fn covers(&self, stage: &Stage) -> Option<Rect> {
        if self.left <= 0.0 || !stage.reachable() {
            return None;
        }
        let plate = self.plate(stage);
        let around = |a: Rect, b: Rect| Rect {
            min: Vec2::new(a.min.x.min(b.min.x), a.min.y.min(b.min.y)),
            max: Vec2::new(a.max.x.max(b.max.x), a.max.y.max(b.max.y)),
        };
        Some(self.places(stage).into_iter().fold(plate, around))
    }

    /// Draws the notice.
    pub fn draw(&self, list: &mut DrawList, stage: &Stage) {
        if self.left <= 0.0 || !stage.reachable() {
            return;
        }
        let mut pen = Ink {
            list,
            alpha: (self.left / FADES).min(1.0),
            layer: layers::EDITOR,
        };
        let (first, second) = self.lines(stage);
        let plate = self.plate(stage);
        let x = plate.min.x;
        pen.dark_glass(plate, 18.0);
        let dot = if (self.left.is_finite() || self.keeps()) && !self.news {
            GOING
        } else {
            theme::ACTIVE
        };
        pen.disc(Vec2::new(x + 18.0, plate.min.y + 18.0), 4.0, dot);
        let lines = [Some(first.as_str()), second.as_deref()];
        for (n, line) in lines.into_iter().flatten().enumerate() {
            let at = Vec2::new(x + 30.0, plate.min.y + 18.0 + n as f32 * LINE);
            pen.text_at(at, 14.0, theme::TEXT, line);
        }
        for fix in self.fixes.iter().copied() {
            let at = self.place(fix, stage);
            let at = Rect::from_xywh(at.min.x, at.min.y + 2.0, at.width(), 40.0);
            let (icon, word) = match fix {
                Fix::HoldOn => (Icon::HoldOn, "Hold it on"),
                Fix::GoToPose => (Icon::GoToPose, "Go to pose"),
                Fix::Undo => (Icon::Undo, "Undo"),
                Fix::LeaveOut => (Icon::Cross, "Leave out"),
                Fix::Again => (Icon::Loop, "Try again"),
            };
            if !matches!(fix, Fix::HoldOn | Fix::LeaveOut) {
                pen.lit_glass(at, 20.0);
            } else {
                pen.dark_glass(at, 20.0);
            }
            if self.hold.is_some_and(|h| h.part == fix) {
                let light = ovrig_types::Rgba::new(1.0, 1.0, 1.0, 0.1);
                pen.rect(at, 20.0, light, theme::NONE);
            }
            let y = middle(at).y;
            pen.icon(icon, Vec2::new(at.min.x + 24.0, y), 19.0, theme::TEXT);
            pen.text_at(Vec2::new(at.min.x + 42.0, y), 14.0, theme::TEXT, word);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::testing::{stage, stages, strongest, touch, FINGER, PANES, PEN};
    use super::super::Hand;
    use super::*;

    const WHY: &str = "shoulder_l_up_45 is at 0.01 here: too little to sculpt";

    fn said(why: &str, fixes: bool) -> Notice {
        let mut notice = Notice::default();
        notice.say(why, fixes);
        notice
    }

    fn drawn(notice: &Notice, stage: &Stage) -> DrawList {
        let mut list = DrawList::default();
        notice.draw(&mut list, stage);
        list
    }

    #[test]
    fn a_button_does_what_it_says_once_and_a_cancelled_or_slipped_touch_nothing() {
        for stage in stages() {
            for &fix in POSE {
                let mut notice = said(WHY, true);
                let place = notice.place(fix, &stage);
                assert!(place.width() >= 44.0 && place.height() >= 44.0);
                let at = touch(FINGER, middle(place), 0.0);
                assert_eq!(notice.press(at, &stage), Answer::Took);
                assert_eq!(notice.release(at, true, &stage), Answer::Took);
                assert_eq!(notice.why(), Some(WHY));
                notice.press(at, &stage);
                let off = touch(FINGER, Vec2::new(5.0, 500.0), 0.1);
                assert_eq!(notice.moved(off), Answer::Took);
                assert_eq!(notice.release(off, false, &stage), Answer::Took);
                notice.press(at, &stage);
                let other = touch(PEN, middle(place), 0.1);
                assert_eq!(notice.release(other, false, &stage), Answer::Missed);
                assert_eq!(notice.release(at, false, &stage), Answer::Did(fix));
                assert_eq!(notice.why(), None);
                assert_eq!(notice.press(at, &stage), Answer::Missed);
            }
            let mut plain = said(WHY, false);
            let at = touch(FINGER, middle(plain.place(Fix::HoldOn, &stage)), 0.0);
            assert_eq!(plain.press(at, &stage), Answer::Missed);
        }
    }

    #[test]
    fn the_same_told_again_is_counted_while_it_stands() {
        let mut notice = Notice::default();
        notice.tell_again("Undo: Duplicate");
        assert_eq!(notice.why(), Some("Undo: Duplicate"));
        notice.tell_again("Undo: Duplicate");
        notice.tell_again("Undo: Duplicate");
        assert_eq!(notice.why(), Some("Undo: Duplicate (3 times)"));
        notice.tell_again("Undo: Rename");
        assert_eq!(notice.why(), Some("Undo: Rename"));
        notice.say(WHY, false);
        notice.tell_again("Undo: Rename");
        assert_eq!(notice.why(), Some("Undo: Rename"));
        for _ in 0..5 {
            notice.step(1.0);
        }
        notice.tell_again("Undo: Rename");
        assert_eq!(notice.why(), Some("Undo: Rename"));
    }

    #[test]
    fn it_fades_after_four_seconds_but_not_from_under_a_finger() {
        let stage = stage(PANES[0], Hand::Right);
        let mut notice = said(WHY, true);
        notice.step(3.5);
        assert!(strongest(&drawn(&notice, &stage)) > 0.99);
        let at = touch(FINGER, middle(notice.place(Fix::GoToPose, &stage)), 0.0);
        notice.press(at, &stage);
        for _ in 0..20 {
            notice.step(1.0);
        }
        assert_eq!(
            notice.release(at, false, &stage),
            Answer::Did(Fix::GoToPose)
        );
        let mut notice = said(WHY, true);
        notice.step(3.9);
        let light = strongest(&drawn(&notice, &stage));
        assert!(light > 0.0 && light < 0.5, "{light}");
        notice.step(0.2);
        assert!(drawn(&notice, &stage).prims.is_empty());
        assert_eq!(notice.press(at, &stage), Answer::Missed);
    }

    #[test]
    fn a_long_reason_takes_a_second_line_and_stays_on_the_pane() {
        let long = "body_geo is an instance of /World/Crowd/Prototypes/hero_a, whose layer \
                    is locked by the shot, so the stroke cannot be written there";
        for stage in stages().chain([stage((420.0, 700.0), Hand::Right)]) {
            for why in [long, "x".repeat(400).as_str(), "", WHY] {
                let notice = said(why, true);
                let list = drawn(&notice, &stage);
                for p in list.prims.iter().filter(|p| p.count == 0) {
                    assert!(p.bounds[0] >= stage.pane.min.x);
                    assert!(p.bounds[0] + p.bounds[2] <= stage.pane.max.x);
                }
            }
            let notice = said(long, true);
            let (first, second) = notice.lines(&stage);
            assert!(first.ends_with(char::is_alphanumeric) && second.is_some());
            let words = drawn(&notice, &stage)
                .prims
                .iter()
                .filter(|p| p.extra == 14.0)
                .map(|p| p.bounds[1] + 14.0)
                .fold(0.0, f32::max);
            assert!(words > 0.0);
            let under = said(WHY, true).place(Fix::HoldOn, &stage).min.y;
            assert!(notice.place(Fix::HoldOn, &stage).min.y > under - 0.1);
        }
    }
}
