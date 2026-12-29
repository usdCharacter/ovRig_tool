//! A one-line text field drawn in the viewport.
//!
//! Asset paths, prim paths, names and values are typed into a field a tool
//! draws where it needs one, never into a dialog. Under the field a short
//! list of suggestions narrows as the text grows, so a pen or a finger can
//! pick a prim path or a layer without a keyboard; Tab takes the first one.
//! The field holds no focus of its own: the tool that draws it says it
//! wants text, and the host sends it every [`TextInput`] until the field is
//! submitted or cancelled.
//!
//! It is edited as any line edit is: a selection, by word, its own undo, and
//! an X at its right end that empties it. A field keeps where it was last
//! drawn, so the app can turn a pointer on it into [`TextInput`]s
//! ([`TextField::part_at`]) for every tool alike; a tool that draws the box
//! itself draws what is in it with [`TextField::draw_in`].

use crate::ink::{self, faded, Ink};
use crate::{theme, Filter, Icon};
use ovrig_input::{CaretMove, TextInput};
use ovrig_types::draw::DrawList;
use ovrig_types::{font, PointerDevice, Rect, Rgba, Vec2};
use std::cell::Cell;

/// Height of the field and of each suggestion row.
pub const ROW: f32 = 26.0;
const SIZE: f32 = 13.0;
const LABEL: Rgba = Rgba::new(0.55, 0.56, 0.6, 1.0);
const BOX: Rgba = Rgba::new(1.0, 1.0, 1.0, 0.08);
/// The room between the box's sides and its text.
const PAD: f32 = 8.0;
/// How far in from the box's right end the middle of the X is.
const CLEAR_IN: f32 = 14.0;
/// The room the X takes from the text.
const CLEAR_ROOM: f32 = 28.0;
/// How far in the middle of a filter's match-case toggle is, and the room
/// it takes. A finger's half of it ends where the X's begins.
const CASE_IN: f32 = 54.0;
const CASE_ROOM: f32 = 70.0;
/// What a filter says while it is empty, which is how it is used.
const EXAMPLE: &str = "Filter: arm*ctrl, leg";
/// Half of what a finger or a pen has to hit, and a mouse.
const HALF_TOUCH: f32 = 22.0;
const HALF_MOUSE: f32 = 13.0;
/// How many edits can be taken back.
const KEPT: usize = 100;

/// What an edit did to the field.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TextOutcome {
    /// Still being typed.
    Editing,
    /// Accepted, with the text.
    Submitted(String),
    /// Left without accepting.
    Cancelled,
}

/// Where a field and its suggestions sit, as [`TextField::layout`] puts
/// them.
#[derive(Clone, Debug, PartialEq)]
pub struct TextFieldLayout {
    /// The whole panel: label, field and suggestions.
    pub panel: Rect,
    /// The box the text is typed into.
    pub field: Rect,
    /// Each suggestion shown, by its index in the completions, and its row.
    pub suggestions: Vec<(usize, Rect)>,
}

/// What a tap on the field lands on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FieldHit {
    /// The text box.
    Field,
    /// A suggestion, by its index in the completions.
    Suggestion(usize),
    /// The panel, between rows.
    Panel,
}

/// What a pointer is on, of a field as it was last drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FieldPart {
    /// The X that empties it.
    Clear,
    /// A filter's toggle for minding case.
    Case,
    /// The text, before this character.
    Text(usize),
}

/// How [`TextField::draw_in`] draws.
#[derive(Clone, Copy, Debug)]
pub struct FieldLook {
    /// The size of the text.
    pub size: f32,
    /// It has the keyboard: the caret and the selection show.
    pub typed: bool,
    /// How much of it shows, 0 to 1.
    pub alpha: f32,
    /// The layer of the selection; the text is on the one above.
    pub layer: u32,
    /// How much of its right end is not the field's to press while it is
    /// empty: the box has something of its own there.
    pub spare: f32,
}

/// Where a field was last drawn.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Drawn {
    frame: Rect,
    /// Where the first character on show begins.
    left: f32,
    /// Where the text has to end.
    right: f32,
    size: f32,
    clear: bool,
    case: bool,
    spare: f32,
}

/// The text with its caret and selection, to go back to.
#[derive(Clone, Debug, PartialEq)]
struct Was {
    text: String,
    cursor: usize,
    anchor: usize,
}

/// What the last edit was, for a run of the same to be one step to undo.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Run {
    #[default]
    Over,
    Typing,
    Erasing,
}

/// A one-line text field with suggestions.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TextField {
    /// What the field asks for, drawn above it.
    pub label: String,
    text: String,
    /// The caret, in characters from the start.
    cursor: usize,
    /// The other end of the selection; where the caret is when there is none.
    anchor: usize,
    completions: Vec<String>,
    /// The completions in lower case, and which of them are suggested.
    lowered: Vec<String>,
    offered: Vec<usize>,
    /// How many suggestions to show at most.
    pub shown: usize,
    /// It is shown as a mark for each character, and is never copied.
    pub secret: bool,
    /// It filters a list: it has a search icon, an example of what may be
    /// typed and a toggle for minding case.
    filters: bool,
    cased: bool,
    filter: Filter,
    undo: Vec<Was>,
    redo: Vec<Was>,
    run: Run,
    /// The first character on show.
    first: Cell<usize>,
    drawn: Cell<Option<Drawn>>,
}

impl TextField {
    /// A field asking for `label`, holding `text` with the caret at its end.
    pub fn new(label: &str, text: &str) -> TextField {
        TextField {
            label: label.to_string(),
            text: text.to_string(),
            cursor: text.chars().count(),
            anchor: text.chars().count(),
            shown: 6,
            ..TextField::default()
        }
    }

    /// An empty field that filters a list ([`TextField::filter`]).
    pub fn for_filter(label: &str) -> TextField {
        TextField {
            filters: true,
            ..TextField::new(label, "")
        }
    }

    /// Whether it is a filter's.
    pub fn filters(&self) -> bool {
        self.filters
    }

    /// What it keeps of its list. A field that is no filter keeps everything.
    pub fn filter(&self) -> &Filter {
        &self.filter
    }

    /// Whether it minds case.
    pub fn cased(&self) -> bool {
        self.cased
    }

    /// The field with everything in it selected: what is typed first takes
    /// its place.
    pub fn selected(mut self) -> TextField {
        self.apply(&TextInput::SelectAll);
        self
    }

    /// The field with its text not to be read ([`TextField::secret`]).
    pub fn kept_secret(mut self) -> TextField {
        self.secret = true;
        self
    }

    /// The text typed so far.
    pub fn text(&self) -> &str {
        &self.text
    }

    /// The caret, in characters from the start.
    pub fn cursor(&self) -> usize {
        self.cursor
    }

    /// What is selected, from and to, in characters. Both are the caret
    /// when nothing is.
    pub fn selection(&self) -> (usize, usize) {
        (self.cursor.min(self.anchor), self.cursor.max(self.anchor))
    }

    /// The text that is selected, to copy. `None` when nothing is, or when
    /// it is not to be read.
    pub fn copied(&self) -> Option<&str> {
        let (from, to) = self.selection();
        (from < to && !self.secret).then(|| &self.text[self.byte(from)..self.byte(to)])
    }

    /// Replaces the text, with the caret at its end. It is another text, not
    /// an edit: there is nothing to undo.
    pub fn set_text(&mut self, text: &str) {
        self.text = text.to_string();
        self.cursor = text.chars().count();
        self.anchor = self.cursor;
        (self.undo, self.redo) = (Vec::new(), Vec::new());
        self.run = Run::Over;
        self.offer();
    }

    /// The candidates suggestions are drawn from, in the caller's order.
    pub fn set_completions(&mut self, completions: Vec<String>) {
        if self.completions != completions {
            self.lowered = completions.iter().map(|c| c.to_lowercase()).collect();
            self.completions = completions;
        }
        self.offer();
    }

    /// The candidates.
    pub fn completions(&self) -> &[String] {
        &self.completions
    }

    /// The suggestions for the text so far, by index in the completions:
    /// those that start with it first, then those that hold it anywhere,
    /// ignoring case, each in the caller's order, at most [`Self::shown`].
    /// A candidate equal to the text is not suggested.
    pub fn suggestions(&self) -> Vec<usize> {
        self.offered.clone()
    }

    /// The text is another: what it suggests and what it keeps.
    fn offer(&mut self) {
        if self.filters {
            self.filter = Filter::new(&self.text, self.cased);
        }
        let needle = self.text.to_lowercase();
        let lowered = &self.lowered;
        let fits = |c: &String| *c != needle;
        let mut out: Vec<usize> = (0..lowered.len())
            .filter(|&i| fits(&lowered[i]) && lowered[i].starts_with(&needle))
            .take(self.shown)
            .collect();
        let room = self.shown - out.len();
        out.extend(
            (0..lowered.len())
                .filter(|&i| fits(&lowered[i]))
                .filter(|&i| !lowered[i].starts_with(&needle) && lowered[i].contains(&needle))
                .take(room),
        );
        self.offered = out;
    }

    /// Takes a suggestion's text, with the caret at its end.
    pub fn pick(&mut self, index: usize) {
        if let Some(text) = self.completions.get(index).cloned() {
            self.anchor = 0;
            self.cursor = self.count();
            self.write(&text, Run::Over);
        }
    }

    fn count(&self) -> usize {
        self.text.chars().count()
    }

    fn byte(&self, chars: usize) -> usize {
        self.text
            .char_indices()
            .nth(chars)
            .map(|(b, _)| b)
            .unwrap_or(self.text.len())
    }

    /// Puts `text` in place of what is selected. Edits of one `run` are one
    /// step to undo.
    fn write(&mut self, text: &str, run: Run) {
        let (from, to) = self.selection();
        if from == to && text.is_empty() {
            return;
        }
        if run == Run::Over || run != self.run {
            self.undo.push(self.was());
            if self.undo.len() > KEPT {
                self.undo.remove(0);
            }
        }
        self.redo.clear();
        self.run = run;
        let bytes = self.byte(from)..self.byte(to);
        self.text.replace_range(bytes, text);
        self.cursor = from + text.chars().count();
        self.anchor = self.cursor;
        self.offer();
    }

    fn was(&self) -> Was {
        Was {
            text: self.text.clone(),
            cursor: self.cursor,
            anchor: self.anchor,
        }
    }

    fn go_back_to(&mut self, was: Was) {
        self.text = was.text;
        (self.cursor, self.anchor) = (was.cursor, was.anchor);
        self.run = Run::Over;
        self.offer();
    }

    fn moved(&self, to: CaretMove) -> usize {
        let chars = || -> Vec<char> {
            // Where the words of a secret end is not shown either.
            let show = |c| if self.secret { '*' } else { c };
            self.text.chars().map(show).collect()
        };
        match to {
            CaretMove::Left => self.cursor.saturating_sub(1),
            CaretMove::Right => (self.cursor + 1).min(self.count()),
            CaretMove::Home => 0,
            CaretMove::End => self.count(),
            CaretMove::WordLeft => {
                let chars = chars();
                let mut at = self.cursor;
                while at > 0 && chars[at - 1].is_whitespace() {
                    at -= 1;
                }
                let kind = at.checked_sub(1).map(|at| kind(chars[at]));
                while at > 0 && Some(self::kind(chars[at - 1])) == kind {
                    at -= 1;
                }
                at
            }
            CaretMove::WordRight => {
                let chars = chars();
                let mut at = self.cursor;
                let kind = chars.get(at).map(|c| kind(*c));
                while at < chars.len() && Some(self::kind(chars[at])) == kind {
                    at += 1;
                }
                while at < chars.len() && chars[at].is_whitespace() {
                    at += 1;
                }
                at
            }
        }
    }

    /// Takes away what is selected, or what is between the caret and where
    /// `to` takes it.
    fn erase(&mut self, to: CaretMove) {
        let run = if self.cursor == self.anchor {
            self.anchor = self.moved(to);
            Run::Erasing
        } else {
            Run::Over
        };
        self.write("", run);
    }

    /// Applies one edit. [`TextInput::Copy`] and [`TextInput::Paste`] are
    /// the app's to do, with [`TextField::copied`].
    pub fn apply(&mut self, input: &TextInput) -> TextOutcome {
        let count = self.count();
        // An arrow leaves a selection at the end it points to.
        let (from, to) = self.selection();
        let put = match input {
            TextInput::Left if from < to => Some(from),
            TextInput::Right if from < to => Some(to),
            TextInput::Left => Some(self.moved(CaretMove::Left)),
            TextInput::Right => Some(self.moved(CaretMove::Right)),
            TextInput::Home => Some(0),
            TextInput::End => Some(count),
            TextInput::Jump(to) => Some(self.moved(*to)),
            TextInput::PutCaret(at) => Some(*at),
            _ => None,
        };
        if let Some(at) = put {
            self.cursor = at.min(count);
            self.anchor = self.cursor;
            self.run = Run::Over;
            return TextOutcome::Editing;
        }
        match input {
            TextInput::Insert(text) => {
                // A field is one line: an input method's newline is not text.
                let clean: String = text.chars().filter(|c| !c.is_control()).collect();
                let one = clean.chars().count() == 1;
                let space = clean.starts_with(char::is_whitespace);
                let run = if one && from == to && !space {
                    Run::Typing
                } else {
                    Run::Over
                };
                self.write(&clean, run);
            }
            TextInput::Backspace => self.erase(CaretMove::Left),
            TextInput::Delete => self.erase(CaretMove::Right),
            TextInput::BackspaceWord => self.erase(CaretMove::WordLeft),
            TextInput::DeleteWord => self.erase(CaretMove::WordRight),
            TextInput::Cut => {
                if self.copied().is_some() {
                    self.write("", Run::Over);
                }
            }
            TextInput::Clear => {
                (self.anchor, self.cursor) = (0, count);
                self.write("", Run::Over);
            }
            TextInput::Extend(to) => {
                self.cursor = self.moved(*to);
                self.run = Run::Over;
            }
            TextInput::SelectTo(at) => {
                self.cursor = (*at).min(count);
                self.run = Run::Over;
            }
            TextInput::SelectAll => {
                (self.anchor, self.cursor) = (0, count);
                self.run = Run::Over;
            }
            TextInput::SelectWord(at) => {
                let chars: Vec<char> = self.text.chars().collect();
                let at = (*at).min(count.saturating_sub(1));
                let Some(it) = chars.get(at).map(|c| kind(*c)) else {
                    return TextOutcome::Editing;
                };
                let other = |c: &char| !self.secret && kind(*c) != it;
                let before = chars[..at].iter().rposition(other).map_or(0, |n| n + 1);
                let after = chars[at..].iter().position(other).map_or(count, |n| at + n);
                (self.anchor, self.cursor) = (before, after);
                self.run = Run::Over;
            }
            TextInput::MatchCase if self.filters => {
                self.cased = !self.cased;
                self.offer();
            }
            TextInput::Undo => {
                if let Some(was) = self.undo.pop() {
                    self.redo.push(self.was());
                    self.go_back_to(was);
                }
            }
            TextInput::Redo => {
                if let Some(was) = self.redo.pop() {
                    self.undo.push(self.was());
                    self.go_back_to(was);
                }
            }
            TextInput::Complete => {
                if let Some(&first) = self.suggestions().first() {
                    self.pick(first);
                }
            }
            TextInput::Submit => return TextOutcome::Submitted(self.text.clone()),
            TextInput::Cancel => return TextOutcome::Cancelled,
            // Copy and Paste need a clipboard; the rest moved the caret.
            _ => {}
        }
        TextOutcome::Editing
    }

    /// Lays the field out with its top-left corner at `origin`, `width`
    /// wide: the label, the box, then the suggestions.
    pub fn layout(&self, origin: Vec2, width: f32) -> TextFieldLayout {
        let field = Rect::from_xywh(origin.x + 6.0, origin.y + 22.0, width - 12.0, ROW);
        let suggestions: Vec<(usize, Rect)> = self
            .suggestions()
            .into_iter()
            .enumerate()
            .map(|(n, i)| {
                let top = field.max.y + 4.0 + ROW * n as f32;
                (
                    i,
                    Rect::from_xywh(field.min.x, top, field.max.x - field.min.x, ROW),
                )
            })
            .collect();
        let bottom = suggestions
            .last()
            .map(|(_, r)| r.max.y)
            .unwrap_or(field.max.y);
        TextFieldLayout {
            panel: Rect::from_xywh(origin.x, origin.y, width, bottom - origin.y + 6.0),
            field,
            suggestions,
        }
    }

    /// What `point` lands on, for the field as laid out.
    pub fn hit(layout: &TextFieldLayout, point: Vec2) -> Option<FieldHit> {
        if !layout.panel.contains(point) {
            return None;
        }
        if layout.field.contains(point) {
            return Some(FieldHit::Field);
        }
        layout
            .suggestions
            .iter()
            .find(|(_, row)| row.contains(point))
            .map(|(i, _)| FieldHit::Suggestion(*i))
            .or(Some(FieldHit::Panel))
    }

    /// The first character to show in `room`: the one there was, moved only
    /// as far as the caret needs, and no room left empty after the text's
    /// end that text before could take.
    fn scrolled(&self, chars: &[char], room: f32, size: f32) -> usize {
        let wide = |c: &char| font::advance(*c) * size;
        let cursor = self.cursor.min(chars.len());
        let mut first = self.first.get().min(cursor);
        let mut used: f32 = chars[first..cursor].iter().map(wide).sum();
        while used > room && first < cursor {
            used -= wide(&chars[first]);
            first += 1;
        }
        let mut rest: f32 = chars[first..].iter().map(wide).sum();
        while first > 0 && rest + wide(&chars[first - 1]) <= room {
            first -= 1;
            rest += wide(&chars[first]);
        }
        self.first.set(first);
        first
    }

    /// Draws what is in the box, which `frame` is: the text as far as it
    /// fits, the caret and what is selected while it is typed in, and the X
    /// while there is something to clear. The text never goes under the X.
    pub fn draw_in(&self, list: &mut DrawList, frame: Rect, look: FieldLook) {
        let size = look.size;
        let mut ink = Ink {
            list,
            alpha: look.alpha,
            layer: look.layer,
        };
        let show = |c| if self.secret { '*' } else { c };
        let chars: Vec<char> = self.text.chars().map(show).collect();
        let clear = !chars.is_empty();
        // The toggle stays where it is as the X comes and goes.
        let case = self.filters && (look.typed || self.cased);
        let lead = if self.filters { size * 1.1 + 6.0 } else { 0.0 };
        let left = frame.min.x + PAD + lead;
        let right = frame.max.x
            - match () {
                _ if case => CASE_ROOM,
                _ if clear => CLEAR_ROOM,
                _ => PAD,
            };
        let room = (right - left).max(size);
        let first = self.scrolled(&chars, room, size);
        self.drawn.set(Some(Drawn {
            frame,
            left,
            right,
            size,
            clear,
            case,
            spare: if clear { 0.0 } else { look.spare },
        }));
        let rest: String = chars[first..].iter().collect();
        let fits = font::fitting(&rest, room + 0.5, size);
        let mut shown: String = rest.chars().take(fits).collect();
        if first > 0 && !look.typed {
            // A long path at rest keeps its end, and says that it goes on.
            shown = shown.chars().skip(1).collect();
            shown.insert(0, '\u{2026}');
        }
        let y = ink::middle(frame).y;
        let tall = (size + 4.0).min(frame.height() - 4.0);
        let x = |at: usize| {
            let before = chars[first..at.clamp(first, first + fits)].iter();
            left + before.map(|c| font::advance(*c) * size).sum::<f32>()
        };
        let (from, to) = self.selection();
        if look.typed && from < to {
            let lit = Rect {
                min: Vec2::new(x(from), y - tall * 0.5),
                max: Vec2::new(x(to), y + tall * 0.5),
            };
            ink.rect(lit, 2.0, faded(theme::ACTIVE, 0.38), theme::NONE);
        }
        let mut over = ink.over(1, 1.0);
        let at = Vec2::new(left, y - size * 0.5 - 0.5);
        over.text(at, size, theme::TEXT, &shown);
        if self.filters {
            let glass = Vec2::new(frame.min.x + PAD + size * 0.55, y);
            over.icon(Icon::Search, glass, size + 1.0, ink::SOFT);
            if chars.is_empty() {
                let example = font::fit(EXAMPLE, room, size);
                over.text(at, size, LABEL, &example);
            }
        }
        if case {
            let at = Vec2::new(frame.max.x - CASE_IN, y);
            let colour = if self.cased {
                let lit = Rect::from_xywh(at.x - 12.0, y - 9.0, 24.0, 18.0);
                over.rect(lit, 4.0, faded(theme::ACTIVE, 0.25), theme::NONE);
                theme::ACTIVE
            } else {
                ink::SOFT
            };
            over.text_about(at, 12.0, colour, "Aa");
        }
        if look.typed {
            let caret = Rect::from_xywh(x(self.cursor), y - tall * 0.5, 1.5, tall);
            over.rect(caret, 0.0, theme::ACTIVE, theme::NONE);
        }
        if clear {
            let at = Vec2::new(frame.max.x - CLEAR_IN, y);
            over.icon(Icon::Cross, at, 10.0, ink::SOFT);
        }
    }

    /// Where on screen a part of the field was last drawn: the middle of the
    /// X, or the place before a character.
    pub fn place_of(&self, part: FieldPart) -> Option<Vec2> {
        let drawn = self.drawn.get()?;
        let y = ink::middle(drawn.frame).y;
        match part {
            FieldPart::Clear => {
                let at = Vec2::new(drawn.frame.max.x - CLEAR_IN, y);
                drawn.clear.then_some(at)
            }
            FieldPart::Case => {
                let at = Vec2::new(drawn.frame.max.x - CASE_IN, y);
                drawn.case.then_some(at)
            }
            FieldPart::Text(at) => {
                let first = self.first.get();
                let show = |c| if self.secret { '*' } else { c };
                let before = self.text.chars().map(show).take(at).skip(first);
                let wide: f32 = before.map(|c| font::advance(c) * drawn.size).sum();
                let x = (drawn.left + wide).min(drawn.right);
                Some(Vec2::new(x, y))
            }
        }
    }

    /// The box, where it was last drawn.
    pub fn frame(&self) -> Option<Rect> {
        self.drawn.get().map(|drawn| drawn.frame)
    }

    /// What a pointer at `at` is on, of the field as last drawn. The X has a
    /// fingertip's room for a finger or a pen.
    pub fn part_at(&self, at: Vec2, device: PointerDevice) -> Option<FieldPart> {
        let drawn = self.drawn.get()?;
        if let Some(x) = self.place_of(FieldPart::Clear) {
            let half = match device {
                PointerDevice::Mouse => HALF_MOUSE,
                _ => HALF_TOUCH,
            };
            if (at.x - x.x).abs() <= half && (at.y - x.y).abs() <= half {
                return Some(FieldPart::Clear);
            }
        }
        if drawn.case && (at.y - ink::middle(drawn.frame).y).abs() <= HALF_TOUCH {
            let from_end = drawn.frame.max.x - at.x;
            let on = match device {
                PointerDevice::Mouse => (from_end - CASE_IN).abs() <= HALF_MOUSE,
                _ => (CLEAR_IN + HALF_TOUCH..CLEAR_IN + 3.0 * HALF_TOUCH).contains(&from_end),
            };
            if on {
                return Some(FieldPart::Case);
            }
        }
        let on = drawn.frame.contains(at) && at.x <= drawn.frame.max.x - drawn.spare;
        on.then(|| FieldPart::Text(self.character_at(at.x)))
    }

    /// The character a caret goes before for a pointer at `x`: past an end
    /// of the box, the next one that way, so a drag held there scrolls.
    pub fn character_at(&self, x: f32) -> usize {
        let Some(drawn) = self.drawn.get() else {
            return self.cursor;
        };
        let first = self.first.get();
        if x < drawn.left - PAD {
            return first.saturating_sub(1);
        }
        let mut edge = drawn.left;
        let mut at = first;
        for c in self.text.chars().skip(first) {
            let wide = font::advance(if self.secret { '*' } else { c }) * drawn.size;
            if x < edge + wide * 0.5 {
                break;
            }
            if edge + wide > drawn.right + 0.5 {
                // The first that does not show.
                return at + usize::from(x > drawn.frame.max.x);
            }
            edge += wide;
            at += 1;
        }
        at
    }

    /// Draws the field as laid out, on `layer` and the two above it.
    pub fn draw(&self, list: &mut DrawList, layout: &TextFieldLayout, layer: u32) {
        list.rect(layout.panel, 8.0, theme::PANEL, theme::NONE, layer);
        list.text(
            Vec2::new(layout.field.min.x + 2.0, layout.panel.min.y + 5.0),
            12.0,
            LABEL,
            &self.label,
            layer + 1,
        );
        list.rect(layout.field, 4.0, BOX, theme::ACTIVE, layer + 1);
        let look = FieldLook {
            size: SIZE,
            typed: true,
            alpha: 1.0,
            layer: layer + 1,
            spare: 0.0,
        };
        self.draw_in(list, layout.field, look);
        for (i, row) in &layout.suggestions {
            list.text(
                Vec2::new(row.min.x + 8.0, row.min.y + 6.0),
                SIZE,
                theme::TEXT,
                &self.completions[*i],
                layer + 2,
            );
            list.rect(
                Rect::from_xywh(row.min.x, row.max.y - 1.0, row.max.x - row.min.x, 1.0),
                0.0,
                theme::LINE,
                theme::NONE,
                layer + 1,
            );
        }
    }
}

/// What kind of character it is: a word is a run of one kind.
fn kind(c: char) -> u8 {
    match c {
        _ if c.is_whitespace() => 0,
        _ if c.is_alphanumeric() || c == '_' => 1,
        _ => 2,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn typed(field: &mut TextField, text: &str) {
        field.apply(&TextInput::Insert(text.into()));
    }

    #[test]
    fn edits_move_the_caret_by_characters() {
        let mut field = TextField::new("Asset", "");
        typed(&mut field, "rig.usd");
        assert_eq!(field.cursor(), 7);
        field.apply(&TextInput::Left);
        field.apply(&TextInput::Left);
        field.apply(&TextInput::Left);
        typed(&mut field, "a");
        assert_eq!(field.text(), "rig.ausd");
        field.apply(&TextInput::Backspace);
        field.apply(&TextInput::Delete);
        assert_eq!(field.text(), "rig.sd");
        field.apply(&TextInput::Home);
        field.apply(&TextInput::Backspace);
        typed(&mut field, "é");
        assert_eq!(field.text(), "érig.sd");
        assert_eq!(field.cursor(), 1);
        field.apply(&TextInput::End);
        field.apply(&TextInput::Right);
        assert_eq!(field.cursor(), 7);
        typed(&mut field, "a\nb");
        assert_eq!(field.text(), "érig.sdab", "a field is one line");
        assert_eq!(
            field.apply(&TextInput::Submit),
            TextOutcome::Submitted("érig.sdab".into())
        );
        assert_eq!(field.apply(&TextInput::Cancel), TextOutcome::Cancelled);
    }

    #[test]
    fn suggestions_narrow_as_the_text_grows() {
        let mut field = TextField::new("Prim", "");
        field.set_completions(vec![
            "/Rig".into(),
            "/Rig/Arm_L".into(),
            "/Model/Arm".into(),
            "/Model".into(),
        ]);
        assert_eq!(field.suggestions(), [0, 1, 2, 3]);
        typed(&mut field, "arm");
        assert_eq!(field.suggestions(), [1, 2], "held anywhere, ignoring case");
        field.set_text("/model");
        assert_eq!(field.suggestions(), [2], "the text itself is not suggested");
        field.set_text("/R");
        field.apply(&TextInput::Complete);
        assert_eq!(field.text(), "/Rig");
        assert_eq!(field.cursor(), 4);
        field.shown = 1;
        field.set_text("");
        assert_eq!(field.suggestions(), [0]);
    }

    #[test]
    fn taps_land_on_the_box_or_a_suggestion() {
        let mut field = TextField::new("Prim", "/R");
        field.set_completions(vec!["/Rig".into(), "/Rig/Arm_L".into()]);
        let layout = field.layout(Vec2::new(100.0, 100.0), 300.0);
        assert_eq!(layout.suggestions.len(), 2);
        let centre = |r: Rect| Vec2::new((r.min.x + r.max.x) * 0.5, (r.min.y + r.max.y) * 0.5);
        assert_eq!(
            TextField::hit(&layout, centre(layout.field)),
            Some(FieldHit::Field)
        );
        assert_eq!(
            TextField::hit(&layout, centre(layout.suggestions[1].1)),
            Some(FieldHit::Suggestion(1))
        );
        assert_eq!(TextField::hit(&layout, Vec2::new(10.0, 10.0)), None);
        field.pick(1);
        assert_eq!(field.text(), "/Rig/Arm_L");

        let mut list = DrawList::default();
        field.draw(&mut list, &field.layout(Vec2::new(0.0, 0.0), 300.0), 10);
        assert!(!list.prims.is_empty());
    }

    fn field(text: &str) -> TextField {
        TextField::new("Name", text)
    }

    #[test]
    fn what_is_selected_is_replaced_removed_and_copied() {
        let mut f = field("left arm");
        f.apply(&TextInput::SelectAll);
        assert_eq!(f.copied(), Some("left arm"));
        typed(&mut f, "r");
        assert_eq!((f.text(), f.cursor()), ("r", 1));
        f.set_text("left arm");
        f.apply(&TextInput::Extend(CaretMove::Left));
        f.apply(&TextInput::Extend(CaretMove::Left));
        assert_eq!(f.copied(), Some("rm"));
        f.apply(&TextInput::Backspace);
        assert_eq!(f.text(), "left a");
        f.apply(&TextInput::Extend(CaretMove::Home));
        f.apply(&TextInput::Cut);
        assert_eq!(f.text(), "");
        assert_eq!(f.copied(), None);
        // An arrow puts the caret at the end of the selection it points to.
        f.set_text("abcd");
        f.apply(&TextInput::PutCaret(1));
        f.apply(&TextInput::SelectTo(3));
        f.apply(&TextInput::Left);
        assert_eq!((f.cursor(), f.selection()), (1, (1, 1)));
        f.apply(&TextInput::SelectTo(3));
        f.apply(&TextInput::Right);
        assert_eq!(f.cursor(), 3);
        assert_eq!(field("abc").selected().selection(), (0, 3));
    }

    #[test]
    fn words_are_gone_over_selected_and_removed() {
        let mut f = field("/Rig/Arm_L  hand");
        f.apply(&TextInput::Jump(CaretMove::WordLeft));
        assert_eq!(f.cursor(), 12);
        f.apply(&TextInput::Jump(CaretMove::WordLeft));
        assert_eq!(f.cursor(), 5);
        f.apply(&TextInput::Jump(CaretMove::WordRight));
        assert_eq!(f.cursor(), 12, "on to the next word");
        f.apply(&TextInput::Extend(CaretMove::WordLeft));
        assert_eq!(f.copied(), Some("Arm_L  "));
        f.apply(&TextInput::SelectWord(7));
        assert_eq!(f.copied(), Some("Arm_L"));
        f.apply(&TextInput::SelectWord(99));
        assert_eq!(f.copied(), Some("hand"));
        f.apply(&TextInput::End);
        f.apply(&TextInput::BackspaceWord);
        assert_eq!(f.text(), "/Rig/Arm_L  ");
        f.apply(&TextInput::Home);
        f.apply(&TextInput::DeleteWord);
        assert_eq!(f.text(), "Rig/Arm_L  ");
        let mut empty = field("");
        empty.apply(&TextInput::SelectWord(0));
        empty.apply(&TextInput::Jump(CaretMove::WordRight));
        empty.apply(&TextInput::BackspaceWord);
        assert_eq!((empty.text(), empty.selection()), ("", (0, 0)));
    }

    #[test]
    fn undo_takes_back_a_run_of_typing_and_redo_brings_it_on() {
        let mut f = field("arm");
        for c in ["_", "i", "k", " ", "o", "n"] {
            typed(&mut f, c);
        }
        f.apply(&TextInput::Clear);
        assert_eq!(f.text(), "");
        let mut back = Vec::new();
        for _ in 0..5 {
            f.apply(&TextInput::Undo);
            back.push(f.text().to_string());
        }
        assert_eq!(back, ["arm_ik on", "arm_ik ", "arm_ik", "arm", "arm"]);
        f.apply(&TextInput::Redo);
        assert_eq!((f.text(), f.cursor()), ("arm_ik", 6));
        typed(&mut f, "s");
        f.apply(&TextInput::Redo);
        assert_eq!(f.text(), "arm_iks", "an edit ends what could be redone");
        for _ in 0..3 {
            f.apply(&TextInput::Backspace);
        }
        f.apply(&TextInput::Undo);
        assert_eq!(f.text(), "arm_iks", "a run of erasing is one step");
        f.set_completions(vec!["arm_iks_L".into()]);
        f.apply(&TextInput::Complete);
        f.apply(&TextInput::Undo);
        assert_eq!(f.text(), "arm_iks");
        f.set_text("leg");
        f.apply(&TextInput::Undo);
        assert_eq!(f.text(), "leg", "another text is no edit");
    }

    #[test]
    fn a_secret_is_neither_shown_nor_copied() {
        let mut f = field("to ken");
        f.secret = true;
        f.apply(&TextInput::SelectWord(1));
        assert_eq!(f.selection(), (0, 6), "nor where its words end");
        assert_eq!(f.copied(), None);
        f.apply(&TextInput::Cut);
        assert_eq!(f.text(), "to ken");
        f.apply(&TextInput::Jump(CaretMove::WordLeft));
        assert_eq!(f.cursor(), 0);
        let mut list = DrawList::default();
        f.draw(&mut list, &f.layout(Vec2::default(), 300.0), 10);
        assert!(!format!("{list:?}").contains("ken"));
    }

    #[test]
    fn the_x_clears_and_text_never_goes_under_it() {
        let mut f = field("");
        let draw = |f: &TextField| {
            let layout = f.layout(Vec2::new(100.0, 100.0), 200.0);
            f.draw(&mut DrawList::default(), &layout, 10);
            layout.field
        };
        let frame = draw(&f);
        assert_eq!(f.place_of(FieldPart::Clear), None, "nothing to clear");
        assert_eq!(
            f.part_at(ink::middle(frame), PointerDevice::Mouse),
            Some(FieldPart::Text(0))
        );
        typed(&mut f, &"wide name ".repeat(12));
        draw(&f);
        let x = f.place_of(FieldPart::Clear).unwrap();
        let caret = f.place_of(FieldPart::Text(f.cursor())).unwrap();
        assert!(caret.x <= x.x - 13.0, "{caret:?} {x:?}");
        for (dx, dy, device, on) in [
            (21.0, 21.0, PointerDevice::Touch, true),
            (-21.0, -21.0, PointerDevice::Pen, true),
            (12.0, 12.0, PointerDevice::Mouse, true),
            (-15.0, 0.0, PointerDevice::Mouse, false),
        ] {
            let at = Vec2::new(x.x + dx, x.y + dy);
            assert_eq!(f.part_at(at, device) == Some(FieldPart::Clear), on);
        }
        f.apply(&TextInput::Clear);
        assert_eq!(f.text(), "");
    }

    #[test]
    fn long_text_scrolls_with_the_caret_and_stays_under_a_pointer() {
        let mut f = field("abcdefghijklmnopqrstuvwxyz0123456789");
        let draw = |f: &TextField| {
            let layout = f.layout(Vec2::default(), 160.0);
            f.draw(&mut DrawList::default(), &layout, 10);
            layout.field
        };
        let frame = draw(&f);
        let first = f.first.get();
        assert!(first > 0, "its end shows");
        // A caret put in what shows moves nothing.
        let at = f.place_of(FieldPart::Text(first + 4)).unwrap();
        let part = f.part_at(at, PointerDevice::Mouse);
        assert_eq!(part, Some(FieldPart::Text(first + 4)));
        f.apply(&TextInput::PutCaret(first + 4));
        draw(&f);
        assert_eq!(f.first.get(), first);
        // A drag held past an end goes on that way.
        assert_eq!(f.character_at(frame.min.x - 5.0), first - 1);
        f.apply(&TextInput::Home);
        draw(&f);
        assert_eq!(f.first.get(), 0);
        let past = f.character_at(frame.max.x + 5.0);
        f.apply(&TextInput::SelectTo(past));
        draw(&f);
        assert!(f.first.get() > 0, "it scrolled on");
        f.apply(&TextInput::End);
        draw(&f);
        f.apply(&TextInput::Clear);
        typed(&mut f, "ab");
        draw(&f);
        assert_eq!(f.first.get(), 0);
    }

    #[test]
    fn a_filters_field_keeps_by_its_text_and_has_a_toggle_for_case() {
        let mut field = TextField::for_filter("Find");
        assert!(field.filter().is_empty());
        typed(&mut field, "Arm, leg");
        assert!(field.filter().keeps("arm_l", "") && field.filter().keeps("legs", ""));
        field.apply(&TextInput::MatchCase);
        assert!(!field.filter().keeps("arm_l", "") && field.filter().keeps("Arm_l", ""));
        field.apply(&TextInput::Undo);
        assert!(field.filter().is_empty() && field.cased());
        field.apply(&TextInput::Redo);

        let frame = Rect::from_xywh(10.0, 10.0, 200.0, 22.0);
        let look = FieldLook {
            size: 12.0,
            typed: true,
            alpha: 1.0,
            layer: 0,
            spare: 0.0,
        };
        field.draw_in(&mut DrawList::default(), frame, look);
        let (case, x) = (
            field.place_of(FieldPart::Case).unwrap(),
            field.place_of(FieldPart::Clear).unwrap(),
        );
        for device in [PointerDevice::Mouse, PointerDevice::Touch] {
            assert_eq!(field.part_at(case, device), Some(FieldPart::Case));
            assert_eq!(field.part_at(x, device), Some(FieldPart::Clear));
        }
        // A finger has 44 of it, up to the X's.
        let half = |by| Vec2::new(frame.max.x - by, case.y + 21.0);
        let finger = PointerDevice::Touch;
        assert_eq!(field.part_at(half(37.0), finger), Some(FieldPart::Case));
        assert_eq!(field.part_at(half(79.0), finger), Some(FieldPart::Case));
        assert_eq!(field.part_at(half(35.0), finger), Some(FieldPart::Clear));
        // The text ends before it.
        field.set_text(&"m".repeat(80));
        field.draw_in(&mut DrawList::default(), frame, look);
        let end = field.place_of(FieldPart::Text(80)).unwrap();
        assert!(end.x <= frame.max.x - CASE_ROOM + 0.5);
    }

    #[test]
    fn the_end_of_an_empty_field_can_be_the_boxs_own() {
        let mut field = TextField::for_filter("Find");
        let frame = Rect::from_xywh(0.0, 0.0, 300.0, 32.0);
        let look = FieldLook {
            size: 14.0,
            typed: true,
            alpha: 1.0,
            layer: 0,
            spare: 36.0,
        };
        let finger = PointerDevice::Touch;
        let (end, case) = (Vec2::new(286.0, 16.0), Vec2::new(246.0, 16.0));
        field.draw_in(&mut DrawList::default(), frame, look);
        assert_eq!(field.part_at(end, finger), None);
        assert_eq!(field.part_at(case, finger), Some(FieldPart::Case));
        typed(&mut field, "arm");
        field.draw_in(&mut DrawList::default(), frame, look);
        assert_eq!(field.part_at(end, finger), Some(FieldPart::Clear));
    }
}
