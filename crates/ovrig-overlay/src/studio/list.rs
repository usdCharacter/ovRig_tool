//! The list: what there is to have in hand, in one small card.
//!
//! A circle at the left takes a row or lets it go, and a slide down the
//! circles does it to all it passes over. A switch at the right is the lock
//! of a joint or the eye of a shape, and a slide down those sets them all
//! alike. A tap on the row itself takes it alone, a drag there scrolls, and
//! a hold opens the wheel on what is in hand.
//!
//! The rows are the tool's: the card is told them every frame and answers
//! with what a hand did, by a row's key.

use super::{go, middle, moved, pen, Answer, Contact, Hand, Hold, Presence, Stage, Touch, BODY};
use crate::ink::{faded, Ink, DIM, GOING, SOFT, WELL};
use crate::{theme, Closer, FieldLook, Icon, Spring, TextField};
use ovrig_types::draw::DrawList;
use ovrig_types::{font, PointerDevice, Rect, Rgba, Vec2};

/// How wide the card is where the pane has room.
pub const WIDTH: f32 = 320.0;
/// The most of the pane's height it takes.
const TALLEST: f32 = 0.6;
/// The same for a card with nothing under it.
const ALONE: f32 = 0.8;
/// The title's line, and the one under it with the filters.
const HEAD: f32 = 44.0;
const BAR: f32 = 44.0;
/// A row for a finger or a pen, and for a mouse.
const ROW: f32 = 44.0;
const FINE: f32 = 28.0;
/// The columns of the circles and the switches.
const CIRCLES: f32 = 46.0;
const SWITCHES: f32 = 48.0;
/// The thin bar.
const METER: f32 = 30.0;
/// Under the last row.
const FOOT: f32 = 6.0;
/// The pane's edge by the free hand, which is the bead's.
const BEAD: f32 = 96.0;
/// Between the card and the strip: room for the button over the handle.
const OVER_STRIP: f32 = 62.0;
const SIDE: f32 = 8.0;
/// How long a finger rests on a row for its wheel.
const REST: f64 = 0.45;
/// How far a contact goes before it scrolls.
const SLOP: f32 = 8.0;
/// Within this much of the rows' ends a slide scrolls them, so fast at most.
const EDGE: f32 = 30.0;
const RUSH: f32 = 620.0;

/// How much of a row is in hand: a group can be there in part.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Held {
    /// None of it.
    #[default]
    No,
    /// Some of the group.
    Some,
    /// All of it.
    Yes,
}

/// What is at the right of a row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Switch {
    /// Its weights are kept, or not.
    Lock(bool),
    /// It is shown, or not.
    Eye(bool),
}

impl Switch {
    fn on(self) -> bool {
        match self {
            Switch::Lock(on) | Switch::Eye(on) => on,
        }
    }
}

/// A line of the list.
#[derive(Clone, Debug, PartialEq)]
pub struct ListRow {
    /// Whose it is, for the tool.
    pub key: u64,
    /// Its name.
    pub name: String,
    /// The colour of its circle.
    pub hue: Rgba,
    /// Whether it is in hand.
    pub held: Held,
    /// It leads what is in hand.
    pub leads: bool,
    /// The bar: its share, or its weight, 0 to 1.
    pub share: f32,
    /// What kind it is, said in place of the bar where the name leaves room.
    pub kind: String,
    /// Something of it is not as it was: a dot after its name.
    pub marked: bool,
    /// The switch.
    pub switch: Option<Switch>,
    /// The head of a group, folded or not, and how many are in it.
    pub group: Option<(bool, usize)>,
    /// It is in a group.
    pub inside: bool,
}

/// How the list stands.
#[derive(Clone, Copy, Debug)]
pub struct ListState<'a> {
    /// What it lists: "Joints".
    pub title: &'a str,
    /// How many are in hand, of how many.
    pub count: (usize, usize),
    /// The filters.
    pub filters: &'a [&'a str],
    /// The one that is on.
    pub filter: usize,
    /// What is looked for, while it is, and whether it is being typed.
    pub find: Option<(&'a TextField, bool)>,
    /// The rows.
    pub rows: &'a [ListRow],
    /// What it says with no rows.
    pub empty: &'a str,
}

/// What a hand did with the list.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ListEvent {
    /// Another filter.
    Filter(usize),
    /// Type what to find, or look for nothing.
    Find(bool),
    /// Take this row alone, or with others: a key held says how.
    Only(u64),
    /// Take this row too, or let it go.
    Take(u64, bool),
    /// Turn this row's switch.
    Switch(u64, bool),
    /// Fold a group, or open it.
    Fold(u64),
    /// Open the wheel on this row.
    Act(u64),
}

/// What of the card is touched.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Part {
    Head,
    Filter(usize),
    Find,
    /// The columns, and the row that was touched.
    Circle(usize),
    Switch(usize),
    Row(usize),
    Body,
}

/// What a contact is doing.
#[derive(Clone, Copy, Debug)]
struct Doing {
    hold: Hold<Part>,
    /// What a slide sets all it passes over to, and the row it is on.
    sets: Option<(bool, usize)>,
    /// A drag of the rows: where the list was, or a drag of the card.
    from: f32,
    placed: Vec2,
    /// It has moved the rows, or has done all it will.
    spent: bool,
    /// Where the cross that ends the finding begins.
    cross: f32,
}

/// The card.
#[derive(Clone, Debug)]
pub struct List {
    presence: Presence,
    open: bool,
    /// How far down the rows are.
    scroll: Spring,
    speed: f32,
    /// The row to bring into view, once it is known how many there are.
    seek: Option<u64>,
    /// Where a hand has put it, from where it opens.
    offset: Vec2,
    /// No bead is at the pane's edge, and it stands on the pane's floor.
    alone: bool,
    /// The rows are as tall as a finger needs.
    tall: bool,
    doing: Option<Doing>,
    /// Where a pointer with nothing down is.
    over: Option<Vec2>,
    clock: f64,
}

impl Default for List {
    fn default() -> List {
        List {
            presence: Presence::new(),
            open: false,
            scroll: Spring::new(0.0),
            speed: 0.0,
            seek: None,
            offset: Vec2::new(0.0, 0.0),
            alone: false,
            tall: true,
            doing: None,
            over: None,
            clock: 0.0,
        }
    }
}

impl List {
    /// A card with the pane's side to itself, with no bead or strip by it. It
    /// is placed over [`List::floor`].
    pub fn alone() -> List {
        List {
            alone: true,
            ..List::default()
        }
    }

    /// What a card that is alone stands over.
    pub fn floor(pane: Rect) -> Rect {
        let y = pane.max.y - 2.0 * SIDE + OVER_STRIP;
        Rect::from_xywh(pane.min.x + 2.0 * SIDE, y, WIDTH, 0.0)
    }

    /// Has rows as tall as a mouse needs.
    pub fn fine(&mut self) {
        self.tall &= self.doing.is_some();
    }

    /// Opens it for the device that asked, where it last was.
    pub fn open(&mut self, device: PointerDevice) {
        self.open = true;
        self.tall = device != PointerDevice::Mouse;
        self.scroll.put(0.0);
        self.speed = 0.0;
        self.doing = None;
        // It is there in the frame it is asked for.
        self.presence.shown.put(1.0);
    }

    /// Closes it.
    pub fn close(&mut self) {
        self.open = false;
        self.doing = None;
        self.over = None;
    }

    /// Whether it is open.
    pub fn is_open(&self) -> bool {
        self.open
    }

    /// Whether a slide is taking rows or turning switches.
    pub fn sweeps(&self) -> bool {
        self.doing.is_some_and(|doing| doing.sets.is_some())
    }

    /// Has a row in the middle of those that show, if it is there.
    pub fn reveal(&mut self, key: u64) {
        self.seek = Some(key);
    }

    /// Back to the first row.
    pub fn to_top(&mut self) {
        self.seek = None;
        self.scroll.put(0.0);
        self.speed = 0.0;
    }

    fn row_height(&self) -> f32 {
        if self.tall {
            ROW
        } else {
            FINE
        }
    }

    /// Where the card is, over the strip at `strip`.
    pub fn place(&self, stage: &Stage, strip: Rect, state: &ListState<'_>) -> Rect {
        let pane = stage.pane;
        let wide = WIDTH.min(pane.width() - 2.0 * SIDE);
        let rows = (state.rows.len().max(2) as f32) * self.row_height();
        let tall = (HEAD + BAR + rows + FOOT)
            .min(pane.height() * if self.alone { ALONE } else { TALLEST })
            .max(HEAD + BAR + 2.0 * self.row_height());
        let left = stage.dock.hand == Hand::Left;
        let x = if left {
            strip.max.x - wide
        } else {
            strip.min.x
        };
        // Its foot stays put as the rows come and go.
        let foot = strip.min.y - OVER_STRIP + self.offset.y;
        let bead = if self.alone { SIDE } else { BEAD };
        let (least, most) = if left {
            (pane.min.x + SIDE, pane.max.x - bead - wide)
        } else {
            (pane.min.x + bead, pane.max.x - SIDE - wide)
        };
        let x = (x + self.offset.x).min(most.max(least)).max(least);
        let y = (foot - tall)
            .min(pane.max.y - SIDE - tall)
            .max(pane.min.y + SIDE);
        Rect::from_xywh(x, y, wide, tall)
    }

    /// Where the rows show.
    fn window(card: Rect) -> Rect {
        Rect {
            min: Vec2::new(card.min.x, card.min.y + HEAD + BAR),
            max: Vec2::new(card.max.x, card.max.y - FOOT),
        }
    }

    fn most(&self, card: Rect, rows: usize) -> f32 {
        (rows as f32 * self.row_height() - List::window(card).height()).max(0.0)
    }

    /// Where the filters and the magnifier are.
    fn bar(card: Rect, state: &ListState<'_>) -> (Vec<Rect>, Rect) {
        let y = card.min.y + HEAD;
        let find = Rect::from_xywh(card.max.x - 6.0 - 44.0, y, 44.0, BAR);
        let room = find.min.x - card.min.x - 10.0;
        let words: Vec<f32> = (state.filters.iter())
            .map(|word| font::width(word, 13.0) + 24.0)
            .collect();
        let spare = (room - words.iter().sum::<f32>()).max(0.0) / words.len().max(1) as f32;
        let mut x = card.min.x + 8.0;
        let pills = (words.iter())
            .map(|wide| {
                let at = Rect::from_xywh(x, y, wide + spare.min(10.0), BAR);
                x = at.max.x;
                at
            })
            .collect();
        (pills, find)
    }

    /// Where a row is, if any of it shows.
    fn row_place(&self, card: Rect, n: usize) -> Option<Rect> {
        let window = List::window(card);
        let tall = self.row_height();
        let y = window.min.y + n as f32 * tall - self.scroll.at;
        let shows = y + tall > window.min.y + 0.5 && y < window.max.y - 0.5;
        shows.then(|| Rect::from_xywh(card.min.x, y, card.width(), tall))
    }

    /// The row at a height, clamped to those there are.
    fn row_at(&self, card: Rect, y: f32, rows: usize) -> Option<usize> {
        let window = List::window(card);
        let y = y.clamp(window.min.y, window.max.y - 0.5);
        let n = (y - window.min.y + self.scroll.at) / self.row_height();
        let n = n.max(0.0) as usize;
        (n < rows).then_some(n)
    }

    /// Where a part is, by a word, for a check: `row:NAME`, `circle:NAME`,
    /// `switch:NAME`, `filter:WORD`, `find`, `head` or `close`.
    pub fn target(
        &self,
        what: &str,
        stage: &Stage,
        strip: Rect,
        state: &ListState<'_>,
    ) -> Option<Vec2> {
        let card = self.place(stage, strip, state);
        let (pills, find) = List::bar(card, state);
        let (kind, name) = what.split_once(':').unwrap_or((what, ""));
        let row = || {
            let n = state.rows.iter().position(|row| row.name == name)?;
            let at = self.row_place(card, n)?;
            List::window(card).contains(middle(at)).then_some(at)
        };
        Some(match kind {
            "head" => Vec2::new(card.min.x + 80.0, card.min.y + HEAD * 0.5),
            "find" => middle(find),
            "filter" => {
                let same = |word: &&str| word.eq_ignore_ascii_case(name);
                middle(*pills.get(state.filters.iter().position(same)?)?)
            }
            "row" => middle(row()?),
            "circle" => Vec2::new(card.min.x + CIRCLES * 0.5, middle(row()?).y),
            "switch" => Vec2::new(card.max.x - SWITCHES * 0.5, middle(row()?).y),
            _ => return None,
        })
    }

    fn part(&self, card: Rect, at: Vec2, state: &ListState<'_>) -> Option<Part> {
        if !card.contains(at) {
            return None;
        }
        if at.y < card.min.y + HEAD {
            return Some(Part::Head);
        }
        if at.y < card.min.y + HEAD + BAR {
            let (pills, find) = List::bar(card, state);
            if state.find.is_some() || find.contains(at) {
                return Some(Part::Find);
            }
            let pill = pills.iter().position(|pill| pill.contains(at));
            return Some(pill.map_or(Part::Body, Part::Filter));
        }
        if !List::window(card).contains(at) {
            return Some(Part::Body);
        }
        let Some(n) = self.row_at(card, at.y, state.rows.len()) else {
            return Some(Part::Body);
        };
        Some(if at.x < card.min.x + CIRCLES {
            Part::Circle(n)
        } else if at.x > card.max.x - SWITCHES && state.rows[n].switch.is_some() {
            Part::Switch(n)
        } else {
            Part::Row(n)
        })
    }

    /// Whether a place is the card's.
    pub fn hit(&self, at: Vec2, stage: &Stage, strip: Rect, state: &ListState<'_>) -> bool {
        self.open && stage.reachable() && self.place(stage, strip, state).contains(at)
    }

    /// The row a place is on.
    pub fn row(&self, at: Vec2, stage: &Stage, strip: Rect, state: &ListState<'_>) -> Option<u64> {
        if !self.hit(at, stage, strip, state) {
            return None;
        }
        match self.part(self.place(stage, strip, state), at, state)? {
            Part::Row(n) | Part::Circle(n) | Part::Switch(n) => Some(state.rows[n].key),
            _ => None,
        }
    }

    /// What a slide does to the row it is on now.
    fn sweep(&mut self, card: Rect, y: f32, state: &ListState<'_>, out: &mut Vec<ListEvent>) {
        let now = self.row_at(card, y, state.rows.len());
        let Some((doing, now)) = self.doing.as_mut().zip(now) else {
            return;
        };
        let circle = matches!(doing.hold.part, Part::Circle(_));
        let Some((to, last)) = &mut doing.sets else {
            return;
        };
        // Those between the last sample and this one were passed over too.
        while *last != now {
            *last = if now > *last { *last + 1 } else { *last - 1 };
            let row = &state.rows[*last];
            if circle && (row.held == Held::Yes) != *to {
                out.push(ListEvent::Take(row.key, *to));
            } else if !circle && row.switch.is_some_and(|switch| switch.on() != *to) {
                out.push(ListEvent::Switch(row.key, *to));
            }
        }
    }

    /// A contact landed. A circle or a switch does what it does at once.
    pub fn press(
        &mut self,
        touch: Touch,
        stage: &Stage,
        strip: Rect,
        state: &ListState<'_>,
    ) -> Answer<ListEvent> {
        if !self.hit(touch.at, stage, strip, state) {
            return Answer::Missed;
        }
        if self.doing.is_some() {
            return Answer::Took;
        }
        let card = self.place(stage, strip, state);
        let Some(part) = self.part(card, touch.at, state) else {
            return Answer::Missed;
        };
        self.speed = 0.0;
        let (sets, event) = match part {
            Part::Circle(n) => {
                let to = state.rows[n].held != Held::Yes;
                (Some((to, n)), Some(ListEvent::Take(state.rows[n].key, to)))
            }
            Part::Switch(n) => {
                let to = !state.rows[n].switch.is_some_and(Switch::on);
                (
                    Some((to, n)),
                    Some(ListEvent::Switch(state.rows[n].key, to)),
                )
            }
            _ => (None, None),
        };
        self.doing = Some(Doing {
            hold: Hold::new(touch, part),
            sets,
            from: self.scroll.at,
            placed: self.offset,
            spent: false,
            cross: card.max.x - 50.0,
        });
        event.map_or(Answer::Took, Answer::Did)
    }

    /// Whether a contact is the card's.
    pub fn holds(&self, contact: Contact) -> bool {
        self.doing.is_some_and(|d| d.hold.contact == contact)
    }

    /// A contact the card has moved. What it did to the rows it passed over
    /// is added to `out`.
    pub fn moved(
        &mut self,
        touch: Touch,
        stage: &Stage,
        strip: Rect,
        state: &ListState<'_>,
        out: &mut Vec<ListEvent>,
    ) -> bool {
        if !self.holds(touch.contact) {
            return false;
        }
        let card = self.place(stage, strip, state);
        let most = self.most(card, state.rows.len());
        let Some(doing) = &mut self.doing else {
            return false;
        };
        let last = doing.hold.at;
        doing.hold.follow(touch.at);
        let by = moved(touch.at, -doing.hold.from.x, -doing.hold.from.y);
        match doing.hold.part {
            Part::Circle(_) | Part::Switch(_) => self.sweep(card, touch.at.y, state, out),
            Part::Head if doing.hold.moved > SLOP => {
                self.offset = moved(doing.placed, by.x, by.y);
                // What the pane's edge holds back is not kept.
                let at = self.place(stage, strip, state);
                let foot = strip.min.y - OVER_STRIP;
                let left = stage.dock.hand == Hand::Left;
                let home = if left {
                    strip.max.x - at.width()
                } else {
                    strip.min.x
                };
                self.offset = Vec2::new(at.min.x - home, at.max.y - foot);
            }
            Part::Row(_) | Part::Body if doing.spent || doing.hold.moved > SLOP => {
                doing.spent = true;
                self.scroll.put((doing.from - by.y).clamp(0.0, most));
                self.speed = (last.y - touch.at.y) * 60.0;
            }
            _ => {}
        }
        true
    }

    /// A contact lifted, or was `cancelled` by the platform: rows a slide
    /// has taken stay as they are.
    pub fn release(
        &mut self,
        touch: Touch,
        cancelled: bool,
        state: &ListState<'_>,
    ) -> Answer<ListEvent> {
        let Some(doing) = self.doing.take_if(|d| d.hold.contact == touch.contact) else {
            return Answer::Missed;
        };
        // Taller rows from the next touch on, once a finger has been here.
        self.tall |= touch.contact.0 != PointerDevice::Mouse;
        if cancelled || doing.spent || doing.hold.moved > SLOP {
            return Answer::Took;
        }
        self.speed = 0.0;
        let row = |n: usize| state.rows.get(n);
        match doing.hold.part {
            Part::Filter(n) => Answer::Did(ListEvent::Filter(n)),
            Part::Find => {
                // With nothing typed the cross ends it; anywhere else goes on
                // typing. With something, the field's own X takes the press.
                let empty = state.find.is_some_and(|(find, _)| find.text().is_empty());
                let cross = empty && doing.hold.from.x > doing.cross;
                Answer::Did(ListEvent::Find(!cross))
            }
            Part::Row(n) => match row(n) {
                Some(row) if row.group.is_some() => Answer::Did(ListEvent::Fold(row.key)),
                Some(row) => Answer::Did(ListEvent::Only(row.key)),
                None => Answer::Took,
            },
            _ => Answer::Took,
        }
    }

    /// Lets go of everything, as if it had been cancelled.
    pub fn drop_all(&mut self) {
        self.doing = None;
        self.speed = 0.0;
    }

    /// A mouse's wheel, or two fingers on a pad.
    pub fn wheel(&mut self, lines: f32, stage: &Stage, strip: Rect, state: &ListState<'_>) {
        let card = self.place(stage, strip, state);
        let most = self.most(card, state.rows.len());
        let to = self.scroll.at - lines * 3.0 * FINE;
        self.scroll.put(to.clamp(0.0, most));
        self.speed = 0.0;
    }

    /// Where a pointer with nothing down is.
    pub fn hover(&mut self, at: Option<Vec2>) {
        self.over = at;
    }

    /// Moves what moves by itself on by `dt` seconds. Returns what a slide
    /// held near an end took meanwhile, and the wheel of a row a finger has
    /// rested on.
    pub fn step(
        &mut self,
        dt: f32,
        now: f64,
        stage: &Stage,
        strip: Rect,
        state: &ListState<'_>,
    ) -> Vec<ListEvent> {
        self.clock = now;
        let shown = Stage {
            open: stage.open && self.open,
            ..*stage
        };
        self.presence.step(&shown, dt);
        if shown.open {
            // On the first it is there on whichever side it is.
            self.presence.shown.put(1.0);
        } else if !self.open {
            // Gone at once: what is behind it is what was asked for.
            go(&mut self.presence.shown, 0.0, dt, true);
        }
        let card = self.place(stage, strip, state);
        let most = self.most(card, state.rows.len());
        let seek = self.seek.take().filter(|_| self.doing.is_none());
        if let Some(n) = seek.and_then(|key| state.rows.iter().position(|r| r.key == key)) {
            let above = (List::window(card).height() - self.row_height()) * 0.5;
            let to = n as f32 * self.row_height() - above;
            self.scroll.put(to.clamp(0.0, most));
        }
        let mut out = Vec::new();
        match self.doing {
            Some(doing) if doing.sets.is_some() => {
                let window = List::window(card);
                let y = doing.hold.at.y;
                let into = |past: f32| (past / EDGE).clamp(0.0, 1.0) * RUSH * dt;
                let by = into(y - (window.max.y - EDGE)) - into(window.min.y + EDGE - y);
                // Only once it has gone somewhere: not under a first touch.
                if by != 0.0 && doing.hold.moved > SLOP {
                    self.scroll.put((self.scroll.at + by).clamp(0.0, most));
                    self.sweep(card, y, state, &mut out);
                }
            }
            Some(mut doing) => {
                doing.hold.dwell.pass(now);
                self.doing = Some(doing);
                let rested = doing.hold.dwell.seconds() > REST && doing.hold.moved <= SLOP;
                if let (Part::Row(n), true, false) = (doing.hold.part, rested, doing.spent) {
                    if let Some(row) = state.rows.get(n) {
                        out.push(ListEvent::Act(row.key));
                    }
                    self.doing = None;
                }
            }
            None if self.speed.abs() > 4.0 && !stage.calm => {
                self.scroll.put(self.scroll.at + self.speed * dt);
                self.speed *= (-4.5 * dt).exp();
            }
            None => self.speed = 0.0,
        }
        if self.scroll.at > most || self.scroll.at < 0.0 {
            self.scroll.put(self.scroll.at.clamp(0.0, most));
            self.speed = 0.0;
        }
        out
    }

    /// The X at its corner, which runs `command`.
    pub fn closer(
        &self,
        stage: &Stage,
        strip: Rect,
        state: &ListState<'_>,
        command: &'static str,
        layer: u32,
    ) -> Closer {
        let card = self.place(stage, strip, state);
        let mut closer = Closer::new(card, HEAD, command, layer);
        closer.alpha = self.presence.alpha();
        closer.called("list:close")
    }

    /// Draws the card.
    pub fn draw(&self, list: &mut DrawList, stage: &Stage, strip: Rect, state: &ListState<'_>) {
        let alpha = self.presence.alpha();
        if !self.open || alpha < 0.01 {
            return;
        }
        let card = self.place(stage, strip, state);
        let mut pen = pen(list, alpha);
        let mut pen = pen.over(6, 1.0);
        pen.glass(card, 16.0, &theme::GLASS_PANE);
        pen.rect(
            crate::ink::inset(card, 2.0),
            14.0,
            faded(BODY, 0.82),
            theme::NONE,
        );
        self.draw_head(&mut pen, card, state);
        self.draw_bar(&mut pen, card, state);
        let window = List::window(card);
        let line = [
            Vec2::new(card.min.x + 1.0, window.min.y),
            Vec2::new(card.max.x - 1.0, window.min.y),
        ];
        pen.line(&line, 1.0, theme::LINE);
        if state.rows.is_empty() {
            let at = moved(middle(window), 0.0, -4.0);
            pen.text_about(at, 13.0, SOFT, state.empty);
            return;
        }
        let first = (self.scroll.at / self.row_height()) as usize;
        for (n, row) in state.rows.iter().enumerate().skip(first) {
            let Some(at) = self.row_place(card, n) else {
                break;
            };
            // One the edge would cut fades there instead.
            let shows = at.max.y.min(window.max.y) - at.min.y.max(window.min.y);
            let part = (shows / at.height()).clamp(0.0, 1.0);
            let inside = at.min.y >= window.min.y - 0.5 && at.max.y <= window.max.y + 0.5;
            let light = if inside { 1.0 } else { part * part * 0.8 };
            if part > 0.45 || inside {
                self.draw_row(&mut pen.over(0, light), at, window, row);
            }
        }
        self.draw_scroll(&mut pen, window, state.rows.len());
    }

    fn draw_head(&self, pen: &mut Ink<'_>, card: Rect, state: &ListState<'_>) {
        let y = card.min.y + HEAD * 0.5;
        let title = Vec2::new(card.min.x + 16.0, y);
        pen.text_at(title, 15.0, theme::TEXT, state.title);
        let (in_hand, all) = state.count;
        let count = format!("{in_hand} of {all}");
        let x = title.x + font::width(state.title, 15.0) + 9.0;
        pen.text_at(Vec2::new(x, y), 14.0, SOFT, &count);
        // Where a hand takes it to move it.
        let grip = Rect::from_xywh(middle(card).x - 18.0, card.min.y + 5.0, 36.0, 4.0);
        pen.rect(grip, 2.0, Rgba::new(1.0, 1.0, 1.0, 0.24), theme::NONE);
    }

    fn draw_bar(&self, pen: &mut Ink<'_>, card: Rect, state: &ListState<'_>) {
        let (pills, bar) = List::bar(card, state);
        if let Some((find, typed)) = state.find {
            let field = Rect {
                min: Vec2::new(card.min.x + 10.0, bar.min.y + 5.0),
                max: Vec2::new(card.max.x - 10.0, bar.max.y - 7.0),
            };
            pen.rect(field, 16.0, WELL, faded(theme::ACTIVE, 0.7));
            let y = middle(field).y;
            let glass = Vec2::new(field.min.x + 18.0, y);
            pen.icon(Icon::Search, glass, 16.0, theme::TEXT);
            let empty = find.text().is_empty();
            if empty && !typed {
                let at = Vec2::new(field.min.x + 38.0, y);
                pen.text_at(at, 14.0, DIM, "Find by name");
            }
            let frame = Rect {
                min: Vec2::new(field.min.x + 26.0, field.min.y),
                max: field.max,
            };
            let look = FieldLook {
                size: 14.0,
                typed,
                alpha: pen.alpha,
                layer: pen.layer,
            };
            find.draw_in(pen.list, frame, look);
            if empty {
                let cross = Vec2::new(field.max.x - 14.0, y);
                pen.icon(Icon::Cross, cross, 10.0, SOFT);
            }
            return;
        }
        for (n, (place, word)) in pills.iter().zip(state.filters).enumerate() {
            let at = Rect {
                min: Vec2::new(place.min.x + 2.0, place.min.y + 6.0),
                max: Vec2::new(place.max.x - 2.0, place.max.y - 8.0),
            };
            let on = n == state.filter;
            if on {
                pen.rect(
                    at,
                    15.0,
                    faded(theme::ACTIVE, 0.2),
                    faded(theme::ACTIVE, 0.6),
                );
            }
            if self.doing.is_some_and(|d| d.hold.part == Part::Filter(n)) {
                pen.rect(at, 15.0, Rgba::new(1.0, 1.0, 1.0, 0.1), theme::NONE);
            }
            let colour = if on { theme::ACTIVE } else { SOFT };
            pen.text_about(middle(at), 13.0, colour, word);
        }
        let c = moved(middle(bar), 0.0, -1.0);
        pen.icon(Icon::Search, c, 18.0, theme::TEXT);
    }

    fn draw_row(&self, pen: &mut Ink<'_>, at: Rect, window: Rect, row: &ListRow) {
        let c = middle(at);
        let bed = Rect {
            min: Vec2::new(at.min.x + 5.0, (at.min.y + 1.0).max(window.min.y)),
            max: Vec2::new(at.max.x - 5.0, (at.max.y - 1.0).min(window.max.y)),
        };
        let held = row.held != Held::No && row.group.is_none();
        if held {
            let lit = if row.leads { 0.17 } else { 0.09 };
            pen.rect(bed, 9.0, faded(row.hue, lit), theme::NONE);
        }
        let under = |part: &Part| match part {
            Part::Row(n) => self.row_place(window_card(window), *n) == Some(at),
            _ => false,
        };
        let pressed = self.doing.is_some_and(|d| !d.spent && under(&d.hold.part));
        if pressed || self.over.is_some_and(|p| at.contains(p)) {
            pen.rect(bed, 9.0, Rgba::new(1.0, 1.0, 1.0, 0.06), theme::NONE);
        }
        let ring = Vec2::new(at.min.x + CIRCLES * 0.5, c.y);
        let r = if self.tall { 10.0 } else { 7.5 };
        match row.held {
            Held::No => pen.ring(ring, r, 1.6, faded(row.hue, 0.6)),
            Held::Some => {
                pen.ring(ring, r, 1.6, row.hue);
                pen.disc(ring, r * 0.45, row.hue);
            }
            Held::Yes => {
                pen.disc(ring, r + 0.8, row.hue);
                let tick = [
                    moved(ring, -r * 0.42, r * 0.02),
                    moved(ring, -r * 0.1, r * 0.36),
                    moved(ring, r * 0.46, -r * 0.34),
                ];
                pen.path(tick, 2.0, BODY);
            }
        }
        let shown = !matches!(row.switch, Some(Switch::Eye(false)));
        let ink = if shown { theme::TEXT } else { DIM };
        let mut x = at.min.x + CIRCLES + if row.inside { 8.0 } else { 0.0 };
        if let Some((folded, _)) = row.group {
            let tip = Vec2::new(x + 5.0, c.y);
            let mark = if folded {
                [
                    moved(tip, -2.5, -5.0),
                    moved(tip, 3.0, 0.0),
                    moved(tip, -2.5, 5.0),
                ]
            } else {
                [
                    moved(tip, -5.0, -2.5),
                    moved(tip, 0.0, 3.0),
                    moved(tip, 5.0, -2.5),
                ]
            };
            pen.path(mark, 1.8, SOFT);
            x += 18.0;
        }
        let switches = if row.switch.is_some() { SWITCHES } else { 14.0 };
        let meter = Rect::from_xywh(at.max.x - switches - METER, c.y - 2.0, METER, 4.0);
        let size = if self.tall { 14.0 } else { 13.0 };
        // A kind gives way to the name, and is not cut itself.
        let room = if row.kind.is_empty() {
            meter.min.x
        } else {
            meter.max.x
        };
        let mark = if row.marked { 12.0 } else { 0.0 };
        let name = font::fit_name(&row.name, room - 8.0 - mark - x, size);
        pen.text_at(Vec2::new(x, c.y), size, ink, &name);
        let end = x + font::width(&name, size);
        if row.marked {
            pen.disc(Vec2::new(end + 8.0, c.y), 3.0, theme::ACTIVE);
        }
        if let Some((_, count)) = row.group {
            let said = count.to_string();
            let right = Vec2::new(meter.max.x - font::width(&said, 12.0), c.y);
            pen.text_at(right, 12.0, SOFT, &said);
        } else if !row.kind.is_empty() {
            let right = Vec2::new(meter.max.x - font::width(&row.kind, 12.0), c.y);
            if right.x > end + mark + 10.0 {
                pen.text_at(right, 12.0, DIM, &row.kind);
            }
        } else {
            pen.rect(meter, 2.0, Rgba::new(1.0, 1.0, 1.0, 0.1), theme::NONE);
            let share = row.share.clamp(0.0, 1.0);
            if share > 0.004 {
                let full = Rect::from_xywh(meter.min.x, meter.min.y, METER * share.max(0.05), 4.0);
                pen.rect(full, 2.0, if shown { row.hue } else { DIM }, theme::NONE);
            }
        }
        let place = Vec2::new(at.max.x - SWITCHES * 0.5, c.y);
        let size = if self.tall { 19.0 } else { 16.0 };
        match row.switch {
            Some(Switch::Lock(true)) => pen.icon(Icon::Lock, place, size, GOING),
            Some(Switch::Lock(false)) => pen.icon(Icon::Unlock, place, size, faded(SOFT, 0.55)),
            Some(Switch::Eye(on)) => {
                let colour = if on { theme::TEXT } else { faded(SOFT, 0.55) };
                pen.icon(Icon::Eye, place, size, colour);
                if !on {
                    let r = size * 0.45;
                    let slash = [moved(place, -r, r), moved(place, r, -r)];
                    pen.line(&slash, 2.0, GOING);
                }
            }
            None => {}
        }
    }

    fn draw_scroll(&self, pen: &mut Ink<'_>, window: Rect, rows: usize) {
        let whole = rows as f32 * self.row_height();
        if whole <= window.height() + 0.5 {
            return;
        }
        let run = window.height() - 12.0;
        let tall = (run * window.height() / whole).max(24.0);
        let along = self.scroll.at / (whole - window.height());
        let y = window.min.y + 6.0 + (run - tall) * along.clamp(0.0, 1.0);
        let bar = Rect::from_xywh(window.max.x - 5.0, y, 3.0, tall);
        pen.rect(bar, 1.5, Rgba::new(1.0, 1.0, 1.0, 0.28), theme::NONE);
    }
}

/// The card whose rows show in `window`.
fn window_card(window: Rect) -> Rect {
    Rect {
        min: Vec2::new(window.min.x, window.min.y - HEAD - BAR),
        max: Vec2::new(window.max.x, window.max.y + FOOT),
    }
}

#[cfg(test)]
mod tests {
    use super::super::testing::{stages, touch, FINGER, PEN};
    use super::*;

    const MOUSE: Contact = (PointerDevice::Mouse, 0);

    const LONG: &str = "shoulder_l_down_90_and_a_lot_more_than_fits";

    fn rows(count: usize) -> Vec<ListRow> {
        (0..count)
            .map(|n| ListRow {
                key: n as u64,
                name: format!("joint_{n}"),
                hue: Rgba::new(0.6, 0.7, 0.9, 1.0),
                held: Held::No,
                leads: false,
                share: 0.5,
                kind: String::new(),
                marked: false,
                switch: Some(Switch::Lock(n == 2)),
                group: None,
                inside: false,
            })
            .collect()
    }

    fn state(rows: &[ListRow]) -> ListState<'_> {
        ListState {
            title: "Joints",
            count: (0, rows.len()),
            filters: &["Here", "All", "Chosen", "Locked"],
            filter: 0,
            find: None,
            rows,
            empty: "Nothing here",
        }
    }

    fn strip(stage: &Stage) -> Rect {
        super::super::strip::rect(stage, 584.0)
    }

    fn opened((device, _): Contact) -> List {
        let mut list = List::default();
        list.open(device);
        list
    }

    #[test]
    fn it_is_whole_on_the_pane_clear_of_the_bead_and_the_strip_wherever_it_is_put() {
        for stage in stages() {
            let rows = rows(84);
            let (state, strip) = (state(&rows), strip(&stage));
            for by in [(0.0, 0.0), (-4000.0, -4000.0), (4000.0, 4000.0)] {
                let mut list = opened(FINGER);
                let head = list.target("head", &stage, strip, &state).unwrap();
                list.press(touch(FINGER, head, 0.0), &stage, strip, &state);
                let to = touch(FINGER, moved(head, by.0, by.1), 0.1);
                list.moved(to, &stage, strip, &state, &mut Vec::new());
                let card = list.place(&stage, strip, &state);
                let pane = stage.pane;
                assert!(card.min.x >= pane.min.x + SIDE && card.max.x <= pane.max.x - SIDE);
                assert!(card.min.y >= pane.min.y && card.max.y <= pane.max.y);
                assert!(card.height() <= pane.height() * TALLEST + 0.1);
                let bead = super::super::bead::places(&stage).bead;
                assert!(!card.contains(bead));
                if by.0 == 0.0 {
                    assert!(card.max.y < strip.min.y);
                }
            }
        }
    }

    #[test]
    fn a_slide_down_the_circles_takes_all_it_passes_over_however_fast() {
        for device in [FINGER, PEN, MOUSE] {
            for stage in stages() {
                let mut rows = rows(30);
                rows[3].held = Held::Yes;
                let (state, strip) = (state(&rows), strip(&stage));
                let mut list = opened(device);
                let at = |what: &str| list.target(what, &stage, strip, &state).unwrap();
                let (from, to) = (at("circle:joint_1"), at("circle:joint_5"));
                let first = list.press(touch(device, from, 0.0), &stage, strip, &state);
                assert_eq!(first, Answer::Did(ListEvent::Take(1, true)));
                let mut out = Vec::new();
                list.moved(touch(device, to, 0.05), &stage, strip, &state, &mut out);
                let took = [2, 4, 5].map(|key| ListEvent::Take(key, true));
                assert_eq!(out, took, "one that is in stays so");
                let end = list.release(touch(device, to, 0.1), false, &state);
                assert_eq!(end, Answer::Took);
            }
        }
    }

    #[test]
    fn a_slide_down_the_switches_sets_them_all_as_the_first() {
        let stage = stages().next().unwrap();
        let rows = rows(9);
        let (state, strip) = (state(&rows), strip(&stage));
        let mut list = opened(FINGER);
        let at = |what: &str| list.target(what, &stage, strip, &state).unwrap();
        let (from, to) = (at("switch:joint_0"), at("switch:joint_3"));
        let first = list.press(touch(FINGER, from, 0.0), &stage, strip, &state);
        assert_eq!(first, Answer::Did(ListEvent::Switch(0, true)));
        let mut out = Vec::new();
        list.moved(touch(FINGER, to, 0.05), &stage, strip, &state, &mut out);
        assert_eq!(out, [1, 3].map(|key| ListEvent::Switch(key, true)));
    }

    #[test]
    fn a_row_is_taken_by_a_tap_scrolled_by_a_drag_and_opens_its_wheel_by_a_hold() {
        for stage in stages() {
            let rows = rows(84);
            let (state, strip) = (state(&rows), strip(&stage));
            let mut list = opened(FINGER);
            let row = list.target("row:joint_4", &stage, strip, &state).unwrap();
            list.press(touch(FINGER, row, 0.0), &stage, strip, &state);
            let tap = list.release(touch(FINGER, row, 0.1), false, &state);
            assert_eq!(tap, Answer::Did(ListEvent::Only(4)));
            list.press(touch(FINGER, row, 1.0), &stage, strip, &state);
            let up = touch(FINGER, moved(row, 0.0, -88.0), 1.1);
            list.moved(up, &stage, strip, &state, &mut Vec::new());
            assert_eq!(list.scroll.at, 88.0);
            assert_eq!(list.release(up, false, &state), Answer::Took);
            // It goes on by itself, and never past its end.
            for _ in 0..600 {
                list.step(1.0 / 60.0, 2.0, &stage, strip, &state);
            }
            assert!(list.scroll.at > 88.0);
            list.wheel(-500.0, &stage, strip, &state);
            let last = list.target("row:joint_83", &stage, strip, &state);
            assert!(last.is_some());
            list.reveal(40);
            list.step(0.016, 2.5, &stage, strip, &state);
            let at = list.target("row:joint_40", &stage, strip, &state);
            assert!(at.is_some(), "it is shown when it is asked for");
            list.to_top();
            list.press(touch(FINGER, row, 3.0), &stage, strip, &state);
            let mut until = |from: f64, to: f64| -> Vec<ListEvent> {
                let count = ((to - from) * 60.0).round() as u32;
                let times = (1..=count).map(|n| from + f64::from(n) / 60.0);
                times
                    .flat_map(|now| list.step(0.016, now, &stage, strip, &state))
                    .collect()
            };
            assert!(until(3.0, 3.4).is_empty());
            assert_eq!(until(3.4, 3.5), [ListEvent::Act(4)]);
            let end = list.release(touch(FINGER, row, 3.6), false, &state);
            assert_eq!(end, Answer::Missed, "the hold was all of it");
        }
    }

    #[test]
    fn a_frame_that_hangs_makes_no_hold_of_a_tap_or_a_slide() {
        let stage = stages().next().unwrap();
        let rows = rows(12);
        let (state, strip) = (state(&rows), strip(&stage));
        let pressed = |what: &str| {
            let mut list = opened(FINGER);
            let at = list.target(what, &stage, strip, &state).unwrap();
            list.press(touch(FINGER, at, 0.0), &stage, strip, &state);
            for now in [0.02, 1.02] {
                assert!(list.step(0.016, now, &stage, strip, &state).is_empty());
            }
            (list, at)
        };
        let (mut list, at) = pressed("row:joint_4");
        let up = list.release(touch(FINGER, at, 1.03), false, &state);
        assert_eq!(up, Answer::Did(ListEvent::Only(4)));
        let (mut list, at) = pressed("circle:joint_1");
        let mut out = Vec::new();
        let on = touch(FINGER, moved(at, 0.0, 88.0), 1.03);
        list.moved(on, &stage, strip, &state, &mut out);
        assert!(out.contains(&ListEvent::Take(2, true)), "{out:?}");
        // One that is held goes on being one.
        let (mut list, _) = pressed("row:joint_4");
        let held = (1..=30).flat_map(|n| {
            let now = 1.02 + f64::from(n) / 60.0;
            list.step(0.016, now, &stage, strip, &state)
        });
        assert_eq!(held.collect::<Vec<_>>(), [ListEvent::Act(4)]);
    }

    #[test]
    fn a_slide_held_at_the_foot_goes_on_down_the_list() {
        let stage = stages().next().unwrap();
        let rows = rows(60);
        let (state, strip) = (state(&rows), strip(&stage));
        let mut list = opened(FINGER);
        let from = list
            .target("circle:joint_0", &stage, strip, &state)
            .unwrap();
        list.press(touch(FINGER, from, 0.0), &stage, strip, &state);
        let foot = list.place(&stage, strip, &state).max.y - 8.0;
        let mut out = Vec::new();
        let at = touch(FINGER, Vec2::new(from.x, foot), 0.1);
        list.moved(at, &stage, strip, &state, &mut out);
        for n in 0..120 {
            out.extend(list.step(1.0 / 60.0, f64::from(n) / 60.0, &stage, strip, &state));
        }
        let keys: Vec<u64> = out
            .iter()
            .map(|event| match event {
                ListEvent::Take(key, true) => *key,
                other => panic!("{other:?}"),
            })
            .collect();
        assert!(keys.len() > 25, "{}", keys.len());
        assert!(
            keys.iter().copied().eq(1..=keys.len() as u64),
            "none is left out"
        );
    }

    #[test]
    fn a_mouses_rows_are_lower_and_a_finger_makes_them_tall_for_its_next_touch() {
        let stage = stages().next().unwrap();
        let rows = rows(9);
        let (state, strip) = (state(&rows), strip(&stage));
        let mut list = opened(MOUSE);
        assert_eq!(list.row_height(), FINE);
        let row = list.target("row:joint_1", &stage, strip, &state).unwrap();
        list.press(touch(FINGER, row, 0.0), &stage, strip, &state);
        let tap = list.release(touch(FINGER, row, 0.1), false, &state);
        assert_eq!(tap, Answer::Did(ListEvent::Only(1)));
        assert_eq!(list.row_height(), ROW);
    }

    #[test]
    fn what_it_draws_stays_on_the_card() {
        for stage in stages() {
            let mut rows = rows(300);
            rows[1].name = "a_shape_with_a_name_much_too_long_for_its_row_l".into();
            rows[2].group = Some((false, 12));
            rows[3].inside = true;
            rows[4].switch = Some(Switch::Eye(false));
            let mut state = state(&rows);
            let strip = strip(&stage);
            let mut list = opened(FINGER);
            list.scroll.put(17.0);
            let (blank, long) = (TextField::new("", ""), TextField::new("", LONG));
            for find in [None, Some((&blank, false)), Some((&long, true))] {
                state.find = find;
                list.step(0.1, 0.0, &stage, strip, &state);
                let mut out = DrawList::default();
                list.draw(&mut out, &stage, strip, &state);
                let card = list.place(&stage, strip, &state);
                assert!(out.prims.len() < 260, "only the rows that show");
                for prim in &out.prims {
                    let [x, y, w, h] = prim.bounds;
                    if w == 0.0 {
                        continue;
                    }
                    assert!([x, y, w, h].iter().all(|v| v.is_finite()));
                    assert!(
                        x >= card.min.x - 9.0 && x + w <= card.max.x + 9.0,
                        "{prim:?}"
                    );
                    assert!(
                        y >= card.min.y - 9.0 && y + h <= card.max.y + 14.0,
                        "{prim:?}"
                    );
                }
            }
        }
    }
}
