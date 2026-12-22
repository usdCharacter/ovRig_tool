//! The assistant's hand on the app ([`ovrig_tools::hand`]).
//!
//! What it presses, drags, scrolls and types goes through the entry points
//! the shell feeds: [`App::pointer`], [`App::scroll`], [`App::key`],
//! [`App::text`] and [`App::panel_input`]. So it reaches all a user does,
//! the timeline, the marking menu, every tool's panel and the panels in
//! windows of their own, with nothing written for each.
//! `tools/check_connected.py` fails when an entry point is added that is
//! not played here.
//!
//! It finds its way by what is drawn: the text on show is in the overlay's
//! draw list, with where it is. While it works the assistant's own console
//! is not there, so it can neither press nor type in it, and what is only
//! for the user ([`ovrig_tools::Tool::users_own`]), the clipboard and
//! saving are refused.
//!
//! It works between frames ([`App::serve`]), when no drag of the user's is
//! under way, and answers once what it did shows.

use crate::{App, PanelInput};
use ovrig_core::Panel;
use ovrig_input::{KeyChord, TextInput};
use ovrig_overlay::{grip, layers, DrawList};
use ovrig_render::{raster, Image};
use ovrig_tools::hand::{Act, Hand, Spot};
use ovrig_tools::{AppAnswer, AppRequest};
use ovrig_types::draw::PrimKind;
use ovrig_types::{
    math, Buttons, PathId, PointerDevice, PointerPhase, PointerSample, Rect, Result, Vec2,
};

/// What comes of something, or why nothing did, in words.
type Said<T> = std::result::Result<T, String>;

/// The contact its samples carry, which no mouse has.
const CONTACT: u32 = 0x4a1d;
/// The samples of a drag.
const STEPS: u8 = 8;
/// The frames what it did has to show in, and the most a pick has.
const SHOWS: u32 = 3;
const PICKS: u32 = 60;
/// The most labels and marks one look lists, and the most an act tells of.
const LABELS: usize = 240;
const MARKS: usize = 60;
const NEWS: usize = 24;

/// A request being answered.
#[derive(Debug)]
pub(crate) struct Turn {
    request: AppRequest,
    /// The labels, the selection and the note there were before.
    labels: Vec<String>,
    selection: Vec<PathId>,
    notice: Option<String>,
    frames: u32,
}

/// Some text on show.
#[derive(Clone, Debug)]
struct Label {
    text: String,
    rect: Rect,
}

fn middle(rect: Rect) -> Vec2 {
    Vec2::new(
        (rect.min.x + rect.max.x) / 2.0,
        (rect.min.y + rect.max.y) / 2.0,
    )
}

/// The text a draw list shows and the small things beside it that have
/// none: what is under something solid, off the window or on another layer
/// than `on` is left out.
/// Where a point is in a window's room, 0 to 1 across and down it.
fn fraction(room: Rect, at: Vec2) -> (f32, f32) {
    (
        (at.x - room.min.x) / room.width(),
        (at.y - room.min.y) / room.height(),
    )
}

fn read_list(list: &DrawList, window: Rect, on: &dyn Fn(u32) -> bool) -> (Vec<Label>, Vec<Rect>) {
    let bounds = |b: [f32; 4]| Rect::from_xywh(b[0], b[1], b[2], b[3]);
    let shown: Vec<_> = list.prims.iter().enumerate().collect();
    let boxed = |kind| {
        matches!(
            kind,
            PrimKind::Rect | PrimKind::RoundedRect | PrimKind::GlassRect
        )
    };
    let covers: Vec<(usize, u32, Rect)> = shown
        .iter()
        .filter(|(_, p)| boxed(p.kind) && p.fill.a > 0.8 && p.bounds[2] > 40.0)
        .map(|(i, p)| (*i, p.layer, bounds(p.bounds)))
        .filter(|(_, layer, _)| on(*layer))
        .collect();
    let open = |i: usize, layer: u32, at: Vec2| {
        window.contains(at)
            && !covers
                .iter()
                .any(|(j, l, r)| (*l, *j) > (layer, i) && r.contains(at))
    };
    let (mut labels, mut marks) = (Vec::new(), Vec::new());
    for (i, prim) in &shown {
        if !on(prim.layer) {
            continue;
        }
        let rect = bounds(prim.bounds);
        if prim.kind == PrimKind::Text {
            let range = prim.first as usize..(prim.first + prim.count) as usize;
            let text = list.text.get(range).unwrap_or_default().trim();
            if !text.is_empty() && prim.fill.a > 0.05 && open(*i, prim.layer, middle(rect)) {
                labels.push(Label {
                    text: text.to_string(),
                    rect,
                });
            }
        } else if matches!(prim.kind, PrimKind::Disc | PrimKind::Icon) || boxed(prim.kind) {
            let (w, h) = (rect.width(), rect.height());
            let small = (7.0..=46.0).contains(&w) && (7.0..=46.0).contains(&h);
            if small && open(*i, prim.layer, middle(rect)) {
                marks.push(rect);
            }
        }
    }
    // Text with a shadow is drawn twice.
    let mut once: Vec<Label> = Vec::new();
    for label in labels {
        let same =
            |l: &Label| l.text == label.text && middle(l.rect).distance(middle(label.rect)) < 4.0;
        if !once.iter().any(same) {
            once.push(label);
        }
    }
    let labels = once;
    // A button with text in it is its text, and an icon is drawn in parts.
    marks.retain(|m| !labels.iter().any(|l| m.contains(middle(l.rect))));
    let mut kept: Vec<Rect> = Vec::new();
    for mark in marks {
        if !kept
            .iter()
            .any(|k| middle(*k).distance(middle(mark)) < 10.0)
        {
            kept.push(mark);
        }
    }
    (labels, kept)
}

impl App {
    /// Answers what the assistant asks of the app itself, a step a frame.
    pub(crate) fn serve_hand(&mut self) -> Result<()> {
        let Some(request) = self.host.wanted().cloned() else {
            self.turn = None;
            return Ok(());
        };
        let Some(mut turn) = self.turn.take().filter(|t| t.request == request) else {
            return self.begin(request);
        };
        let waits = turn.frames < SHOWS || (self.viewport.picking() && turn.frames < PICKS);
        if waits {
            turn.frames += 1;
            self.turn = Some(turn);
            return Ok(());
        }
        let text = self.came_of(&turn);
        self.answer(Ok(text.into()));
        Ok(())
    }

    fn answer(&mut self, answer: Said<AppAnswer>) {
        self.host.answer_wanted(
            &mut self.session,
            self.scene.as_mut(),
            self.viewport.view(),
            answer,
        );
    }

    fn begin(&mut self, request: AppRequest) -> Result<()> {
        match &request {
            AppRequest::Look(window) => {
                let seen = self.look(*window).map(AppAnswer::from);
                self.answer(seen);
            }
            AppRequest::Picture(window) => {
                let picture = self.picture(*window).map(|image| AppAnswer {
                    text: String::new(),
                    picture: Some(image),
                });
                self.answer(picture);
            }
            AppRequest::Hand(hand) => {
                // The user's own drag, and what it leaves, come first.
                if self.recognizer.touching() || self.grip.is_some() || self.scene.overriding() {
                    return Ok(());
                }
                let hand = hand.clone();
                let labels = self.read(hand.window).map(|(labels, _)| labels);
                let turn = Turn {
                    labels: labels
                        .unwrap_or_default()
                        .into_iter()
                        .map(|l| l.text)
                        .collect(),
                    selection: self.session.selection.items().to_vec(),
                    notice: self.notice().map(str::to_string),
                    frames: 0,
                    request,
                };
                match self.perform(&hand) {
                    Ok(()) => self.turn = Some(turn),
                    Err(why) => self.answer(Err(why)),
                }
            }
            // The host's.
            AppRequest::Survey | AppRequest::Run(_) | AppRequest::Remodel(_) => {}
        }
        Ok(())
    }

    /// The window a hand is in: its size, from (0, 0).
    /// A window's room, in the pixels its pointer works in: the main
    /// window's from the viewport's top-left, which the timeline along the
    /// left or the top puts in from the room's.
    fn room(&self, window: Option<Panel>) -> Said<Rect> {
        let ((width, height), (x, y)) = match window {
            None => (self.size(), self.view_origin()),
            Some(panel) => (
                self.panel_size(panel)
                    .ok_or_else(|| format!("{} is not in a window of its own.", panel.title()))?,
                (0, 0),
            ),
        };
        Ok(Rect::from_xywh(
            -(x as f32),
            -(y as f32),
            width as f32,
            height as f32,
        ))
    }

    /// The pane the tools lay a window out in.
    fn pane(&self, window: Option<Panel>) -> Said<Rect> {
        match window {
            None => Ok(self.viewport.view().rect),
            Some(_) => self.room(window),
        }
    }

    /// Why a hand may not press at `at`, or type when there is no `at`.
    fn guard(&self, window: Option<Panel>, at: Option<Vec2>) -> Said<()> {
        let pane = self.pane(window)?;
        if !self.viewport.menu_open() && self.host.users_own(&self.session, window, pane, at) {
            return Err("That is only for the user: opening, saving and sharing files is theirs to press. Tell them what to do there.".into());
        }
        Ok(())
    }

    fn read(&mut self, window: Option<Panel>) -> Said<(Vec<Label>, Vec<Rect>)> {
        let room = self.room(window)?;
        self.guard(window, None)?;
        if let Some(panel) = window {
            let list = self.panel_list(panel).ok_or("The window is not drawn.")?;
            let (mut labels, marks) = read_list(list, room, &|_| true);
            // The x on the window's grip, over the panel.
            labels.extend(panel.closes().then(|| Label {
                text: "Close panel".into(),
                rect: grip::close_over(room),
            }));
            return Ok((labels, marks));
        }
        // An open menu takes every press, and the assistant's console is
        // not there for its hand.
        let menu = self.viewport.menu_open();
        let on = |layer: u32| match menu {
            true => layer >= layers::MENU,
            false => layer != layers::MENU - 1,
        };
        let (mut labels, mut marks) = read_list(self.viewport.shown(), room, &on);
        if !menu {
            let mut list = DrawList::default();
            if self.timeline_height > 0 {
                self.timeline.draw(&self.session, &mut list);
            }
            let (more, dots) = read_list(&list, room, &|_| true);
            labels.extend(more);
            marks.extend(dots);
        }
        Ok((labels, marks))
    }

    /// What a window shows, in words.
    fn look(&mut self, window: Option<Panel>) -> Said<String> {
        let room = self.room(window)?;
        let (mut labels, marks) = self.read(window)?;
        let row = |r: Rect| (middle(r).y / 6.0) as i32;
        labels.sort_by(|a, b| {
            (row(a.rect), a.rect.min.x)
                .partial_cmp(&(row(b.rect), b.rect.min.x))
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        let place = |at: Vec2| {
            let (x, y) = fraction(room, at);
            format!("{x:.3} {y:.3}")
        };
        let name = window.map_or("main", Panel::name);
        let mut out = format!("Labels in the {name} window, each with x and y for use_ui:\n");
        for label in labels.iter().take(LABELS) {
            out += &format!("{} {}\n", place(middle(label.rect)), label.text);
        }
        if labels.len() > LABELS {
            out += &format!("({} more: give a filter)\n", labels.len() - LABELS);
        }
        if !marks.is_empty() {
            out += "Buttons, boxes and handles without text, and the label nearest on the row:\n";
        }
        for mark in marks.iter().take(MARKS) {
            let at = middle(*mark);
            let beside = labels
                .iter()
                .filter(|l| (middle(l.rect).y - at.y).abs() < 14.0)
                .min_by(|a, b| {
                    let far = |l: &Label| (middle(l.rect).x - at.x).abs();
                    far(a).total_cmp(&far(b))
                });
            let beside = beside.map_or(String::new(), |l| format!(" by {}", l.text));
            out += &format!("{} mark{beside}\n", place(at));
        }
        let others: Vec<&str> = self
            .panel_windows()
            .iter()
            .filter(|w| w.shown)
            .map(|w| w.panel.name())
            .collect();
        if window.is_none() && !others.is_empty() {
            out += &format!("Panels in windows of their own: {}\n", others.join(", "));
        }
        Ok(out)
    }

    fn picture(&mut self, window: Option<Panel>) -> Said<Image> {
        self.guard(window, None)?;
        let room = self.room(window)?;
        let mut image = Image::default();
        match window {
            Some(panel) => {
                image.resize(room.width() as u32, room.height() as u32);
                let list = self.panel_list(panel).ok_or("The window is not drawn.")?;
                raster::backdrop(&mut image);
                raster::draw(&mut image, list);
            }
            None => self
                .present(&mut image)
                .map_err(|e| format!("The window cannot be pictured: {e}"))?,
        }
        Ok(image)
    }

    /// Where a spot is in its window, in the window's points.
    fn find(&mut self, spot: &Spot, window: Option<Panel>) -> Said<Vec2> {
        let room = self.room(window)?;
        let name = match spot {
            Spot::At(at) => {
                return Ok(Vec2::new(
                    room.min.x + (at.x * room.width()).min(room.width() - 1.0),
                    room.min.y + (at.y * room.height()).min(room.height() - 1.0),
                ))
            }
            Spot::Prim(prim) => return self.prim_spot(*prim),
            Spot::Label(name) => name,
        };
        let (labels, _) = self.read(window)?;
        let lower = name.to_lowercase();
        let mut found: Vec<&Label> = labels.iter().filter(|l| l.text == *name).collect();
        if found.is_empty() {
            let same = |l: &&Label| l.text.to_lowercase() == lower;
            found = labels.iter().filter(same).collect();
        }
        if found.is_empty() {
            let holds = |l: &&Label| l.text.to_lowercase().contains(&lower);
            found = labels.iter().filter(holds).collect();
        }
        match found.as_slice() {
            [one] => Ok(middle(one.rect)),
            [] => {
                // What a tool itself names, as a script's `tap` does.
                let named = name.split_once(':').and_then(|(tool, what)| match window {
                    Some(panel) => self
                        .panel_target(panel, name)
                        .or_else(|| self.panel_target(panel, what)),
                    None => self.target(tool, what),
                });
                named.ok_or_else(|| {
                    format!("Nothing on show says {name:?}. look_ui lists what does.")
                })
            }
            many => {
                let places: Vec<String> = many
                    .iter()
                    .take(8)
                    .map(|l| {
                        let (x, y) = fraction(room, middle(l.rect));
                        format!("{} at {x:.3} {y:.3}", l.text)
                    })
                    .collect();
                Err(format!(
                    "{} things on show say {name:?}: {}. Give x and y.",
                    many.len(),
                    places.join("; ")
                ))
            }
        }
    }

    /// Where a prim is in the viewport: its origin, or the middle of its
    /// points.
    fn prim_spot(&self, prim: PathId) -> Said<Vec2> {
        let view = self.viewport.view();
        let points = self.viewport.shown_points().get(&prim);
        let mean = points.filter(|p| p.len() >= 3).map(|points| {
            let mut sum = [0.0f64; 3];
            for p in points.chunks(3) {
                for (s, v) in sum.iter_mut().zip(p) {
                    *s += f64::from(*v);
                }
            }
            sum.map(|s| s / (points.len() / 3) as f64)
        });
        let at = mean
            .or_else(|| view.world.get(&prim).map(math::translation))
            .ok_or("The prim is not drawn in the viewport. select_prims selects it.")?;
        view.project(at)
            .filter(|p| view.rect.contains(*p))
            .ok_or_else(|| {
                "The prim is out of view. Select it and run view.frame first.".to_string()
            })
    }

    /// Does what a hand does, at once.
    fn perform(&mut self, hand: &Hand) -> Said<()> {
        let holds = self.session.holds;
        let claims = self.viewport.claims.clone();
        let panels = self.session.panels.clone();
        let consoles = self.host.consoles().to_vec();
        let pointer_at = self.pointer_at;
        self.host.set_hand(true);
        self.viewport.claims.retain(|c| !consoles.contains(c));
        self.session.panels.retain(|c| !consoles.contains(c));
        self.session.holds = hand.holds;
        let done = self.play(hand);
        self.session.holds = holds;
        self.session.panels = panels;
        self.viewport.claims = claims;
        self.pointer_at = pointer_at;
        self.host.set_hand(false);
        done
    }

    fn play(&mut self, hand: &Hand) -> Said<()> {
        let window = hand.window;
        // Hidden with its workspace, a panel's window takes nothing.
        if let Some(panel) = window {
            let shown = |w: &crate::PanelWindow| w.panel == panel && w.shown;
            // One that is docked can be docked elsewhere.
            let docked = &self.session.undocked.docked;
            let docks = matches!(hand.act, Act::Dock(_)) && docked.iter().any(|d| d.panel == panel);
            if !docks && !self.panel_windows().iter().any(shown) {
                return Err(format!("There is no {} window on show.", panel.name()));
            }
        }
        let spot = |app: &mut App, spot: &Spot| {
            let at = app.find(spot, window)?;
            app.guard(window, Some(at)).map(|()| at)
        };
        let left = Buttons {
            primary: true,
            ..Buttons::default()
        };
        match &hand.act {
            Act::Click(on, times) => {
                let at = spot(self, on)?;
                for _ in 0..*times {
                    self.stroke(hand, &[at], left)?;
                }
            }
            Act::Menu(on) => {
                let at = spot(self, on)?;
                let right = Buttons {
                    secondary: true,
                    ..Buttons::default()
                };
                self.stroke(hand, &[at], right)?;
            }
            Act::Drag(from, to, middle) => {
                let from = spot(self, from)?;
                let to = self.find(to, window)?;
                let along = |i: u8| {
                    let t = f32::from(i) / f32::from(STEPS);
                    Vec2::new(from.x + (to.x - from.x) * t, from.y + (to.y - from.y) * t)
                };
                let path: Vec<Vec2> = (0..=STEPS).map(along).collect();
                let button = match middle {
                    true => Buttons {
                        tertiary: true,
                        ..Buttons::default()
                    },
                    false => left,
                };
                self.stroke(hand, &path, button)?;
            }
            Act::Hover(on) => {
                let at = spot(self, on)?;
                self.sample(hand, PointerPhase::Hover, at, Buttons::default())?;
            }
            Act::Scroll(on, lines) => {
                let at = spot(self, on)?;
                self.sample(hand, PointerPhase::Hover, at, Buttons::default())?;
                let turned = match window {
                    Some(panel) => self
                        .panel_input(panel, PanelInput::Scroll(*lines))
                        .map(|_| ()),
                    None => self.scroll(*lines),
                };
                turned.map_err(|e| e.message)?;
            }
            Act::Type(text, enter) => {
                self.guard(window, None)?;
                let open = match window {
                    Some(panel) => self.panel_wants_text(panel),
                    None => self.wants_text(),
                };
                if !open {
                    return Err("No field is open to type into: click one first.".into());
                }
                self.typed(window, TextInput::Insert(text.clone()))?;
                if *enter {
                    self.press(window, &KeyChord::plain("enter"))?;
                }
            }
            Act::Key(chord) => {
                self.guard(window, None)?;
                // Saving, and the clipboard, which may hold anything.
                if chord.ctrl && ["s", "c", "x", "v"].contains(&chord.key.as_str()) {
                    return Err("Saving and the clipboard are the user's.".into());
                }
                self.press(window, chord)?;
            }
            Act::Dock(berth) => {
                if let Some(panel) = window {
                    self.dock_in(panel, *berth);
                }
            }
        }
        Ok(())
    }

    /// A press that goes along `path` and lets go at its end.
    fn stroke(&mut self, hand: &Hand, path: &[Vec2], buttons: Buttons) -> Said<()> {
        let (Some(first), Some(last)) = (path.first(), path.last()) else {
            return Ok(());
        };
        // What the press before this one left is written first.
        self.wait_for_commits().map_err(|e| e.message)?;
        self.sample(hand, PointerPhase::Hover, *first, Buttons::default())?;
        self.sample(hand, PointerPhase::Down, *first, buttons)?;
        for at in &path[1..] {
            self.sample(hand, PointerPhase::Move, *at, buttons)?;
        }
        self.sample(hand, PointerPhase::Up, *last, Buttons::default())
    }

    fn sample(&mut self, hand: &Hand, phase: PointerPhase, at: Vec2, buttons: Buttons) -> Said<()> {
        let mouse = PointerDevice::Mouse;
        let mut sample = PointerSample::new(mouse, phase, CONTACT, self.clock, at.x, at.y);
        sample.buttons = buttons;
        sample.modifiers = hand.modifiers;
        match hand.window {
            Some(panel) => self
                .panel_input(panel, PanelInput::Pointer(sample))
                .map(|_| ()),
            None => self.pointer(&sample),
        }
        .map_err(|e| e.message)
    }

    fn typed(&mut self, window: Option<Panel>, input: TextInput) -> Said<bool> {
        match window {
            Some(panel) => {
                let focus = self.panel_input(panel, PanelInput::Focus(true));
                focus.and_then(|_| self.panel_input(panel, PanelInput::Text(input)))
            }
            None => self.text(&input),
        }
        .map_err(|e| e.message)
    }

    /// A key as the keyboard sends it: one that types, or that edits the
    /// open field, goes there.
    fn press(&mut self, window: Option<Panel>, chord: &KeyChord) -> Said<()> {
        let plain = !chord.ctrl && !chord.alt;
        let types = match chord.key.as_str() {
            "space" => Some(" ".to_string()),
            key if key.chars().count() == 1 && chord.shift => Some(key.to_uppercase()),
            key if key.chars().count() == 1 => Some(key.to_string()),
            _ => None,
        };
        let types = types.filter(|_| plain);
        let (text, keys) = match window {
            Some(panel) => (self.panel_wants_text(panel), self.panel_wants_keys(panel)),
            None => (self.wants_text(), self.wants_keys()),
        };
        if text && plain {
            let edits = match types {
                Some(types) => Some(TextInput::Insert(types)),
                None if keys => None,
                None => TextInput::from_key(&chord.key),
            };
            if let Some(input) = edits {
                return self.typed(window, input).map(|_| ());
            }
        }
        let taken = match window {
            Some(panel) => self.panel_input(panel, PanelInput::Key(chord.clone())),
            None => self.key(chord),
        }
        .map_err(|e| e.message)?;
        // No key stays down: `with` holds the snap keys for a drag.
        self.key_up(&chord.key);
        match taken {
            true => Ok(()),
            false => Err(format!("{} does nothing here.", chord.key)),
        }
    }

    /// What an act came to, for the assistant: what is new on show, the
    /// selection and what the app said.
    fn came_of(&mut self, turn: &Turn) -> String {
        let mut out = String::from("Done.");
        let window = match &turn.request {
            AppRequest::Hand(hand) => hand.window,
            _ => None,
        };
        if self.session.selection.items() != turn.selection {
            let names = self.selected_names();
            out += &match names.is_empty() {
                true => " Nothing is selected now.".to_string(),
                false => format!(" Selected now: {}.", names.join(", ")),
            };
        }
        if let Some(said) = self.notice().filter(|n| turn.notice.as_deref() != Some(*n)) {
            out += &format!(" The app says: {said}");
        }
        let Ok(room) = self.room(window) else {
            return out;
        };
        if let Ok((labels, _)) = self.read(window) {
            let new: Vec<String> = labels
                .iter()
                .filter(|l| !turn.labels.contains(&l.text))
                .take(NEWS)
                .map(|l| {
                    let (x, y) = fraction(room, middle(l.rect));
                    format!("{x:.3} {y:.3} {}", l.text)
                })
                .collect();
            if !new.is_empty() {
                out += &format!("\nNew on show, with x and y:\n{}", new.join("\n"));
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Backend, Options};
    use ovrig_tools::assistant::json::Json;

    struct Bench {
        app: App,
        clock: f64,
    }

    impl Bench {
        fn new() -> Bench {
            let app = App::new(&Options {
                backend: Backend::Null,
                size: (1280, 720),
                ..Options::default()
            });
            let mut bench = Bench {
                app: app.unwrap(),
                clock: 0.0,
            };
            bench.frames(3);
            bench
        }

        fn frames(&mut self, count: usize) {
            for _ in 0..count {
                self.clock += 0.1;
                self.app.wait_for_commits().unwrap();
                self.app.serve().unwrap();
                self.app.frame(self.clock, 0.1).unwrap();
            }
        }

        fn work(&mut self, act: &str) -> Said<()> {
            let act = Json::parse(act).unwrap();
            let hand = ovrig_tools::hand::read(self.app.scene.as_mut(), &act)?;
            let done = self.app.perform(&hand);
            self.frames(3);
            done
        }

        fn says(&self, tool: &str, word: &str) -> bool {
            let state = self.app.host.describe(tool).unwrap();
            state.split(' ').any(|w| w == word)
        }
    }

    #[test]
    fn it_presses_what_it_reads_on_the_marking_menu() {
        let mut bench = Bench::new();
        bench.work(r#"{"action":"menu","x":0.4,"y":0.5}"#).unwrap();
        assert!(bench.app.viewport.menu_open());
        let seen = bench.app.look(None).unwrap();
        assert!(seen.contains(" More"), "{seen}");
        bench.work(r#"{"on":"More"}"#).unwrap();
        bench.work(r#"{"on":"Playback"}"#).unwrap();
        assert!(!bench.app.session.playing);
        bench.work(r#"{"on":"Play"}"#).unwrap();
        assert!(bench.app.session.playing);
    }

    /// Asks for a change of the UI, as the assistant's `change_ui` does.
    fn change(bench: &mut Bench, given: &str) -> Said<String> {
        let order = ovrig_tools::remodel::read(&Json::parse(given).unwrap())?;
        let app = &mut bench.app;
        let done = app.host.order(&order, &mut app.session, &app.viewport);
        app.viewport.remodel.clone_from(app.host.remodel());
        bench.frames(3);
        done
    }

    fn sees(bench: &mut Bench, label: &str) -> bool {
        let seen = bench.app.look(None).unwrap();
        seen.lines().any(|l| l.ends_with(&format!(" {label}")))
    }

    #[test]
    fn a_built_in_panel_is_moved_worked_there_and_taken_away() {
        let mut bench = Bench::new();
        bench.app.command("file.edit_text").unwrap();
        bench.frames(3);
        assert!(sees(&mut bench, "Apply"));
        let was = bench.app.target("file", "text:close").unwrap();
        change(
            &mut bench,
            r#"{"target":"file","x":0.45,"y":0.2,"scale":0.8}"#,
        )
        .unwrap();
        let now = bench.app.target("file", "text:close").unwrap();
        assert!(now.distance(was) > 50.0, "{was:?} {now:?}");
        // One of the two alone leaves the other.
        change(&mut bench, r#"{"target":"file","x":0.3}"#).unwrap();
        let along = bench.app.target("file", "text:close").unwrap();
        assert!((along.y - now.y).abs() < 1.0 && now.x - along.x > 100.0);
        // Its controls are renamed, and pressed where they are now.
        change(
            &mut bench,
            r##"{"target":"file/Apply","label":"Go","color":"#ff8800"}"##,
        )
        .unwrap();
        assert!(sees(&mut bench, "Go") && !sees(&mut bench, "Apply"));
        // What is the user's to press stays so, wherever it went.
        let moved = r#"{"target":"file/Save to file","label":"Harmless","x":0.5,"y":0.6}"#;
        if change(&mut bench, moved).is_ok() {
            let said = bench.work(r#"{"on":"Harmless"}"#).unwrap_err();
            assert!(said.contains("only for the user"), "{said}");
        }
        change(&mut bench, r#"{"target":"file/Go","hide":true}"#).unwrap();
        assert!(!sees(&mut bench, "Go"));
        // The x is pressed where it went.
        let at = bench.app.target("file", "text:close").unwrap();
        let press = format!(r#"{{"x":{},"y":{}}}"#, at.x / 1280.0, at.y / 720.0);
        bench.work(&press).unwrap();
        assert!(bench.app.target("file", "text:close").is_none(), "shut");

        bench.app.command("file.edit_text").unwrap();
        change(&mut bench, r#"{"target":"file","hide":true}"#).unwrap();
        assert!(bench.app.target("file", "text:close").is_none());
        assert!(
            !bench.app.wants_keys(),
            "nothing types in what is not there"
        );
        change(&mut bench, r#"{"reset":true}"#).unwrap();
        assert_eq!(bench.app.target("file", "text:close"), Some(was));
        assert!(sees(&mut bench, "Apply"));
    }

    #[test]
    fn the_menu_the_hotkeys_and_the_viewport_are_changed() {
        let mut bench = Bench::new();
        for given in [
            r#"{"target":"key/k","command":"playback.play"}"#,
            r#"{"target":"key/space","hide":true}"#,
            r#"{"target":"menu/mine","label":"Roll it","place":0,"command":"playback.play"}"#,
            r#"{"target":"view/undo","hide":true}"#,
            r#"{"target":"view/cube","x":0.1,"y":0.5}"#,
            r##"{"target":"theme/accent","color":"#22cc66"}"##,
        ] {
            change(&mut bench, given).unwrap();
        }
        let press = |bench: &mut Bench, key: &str| {
            let _ = bench.work(&format!(r#"{{"action":"key","key":"{key}"}}"#));
            bench.app.session.playing
        };
        assert!(!press(&mut bench, "space"), "it does nothing now");
        assert!(press(&mut bench, "k"));
        bench.work(r#"{"action":"menu","x":0.4,"y":0.5}"#).unwrap();
        bench.work(r#"{"on":"Roll it"}"#).unwrap();
        assert!(!bench.app.session.playing);
        assert_eq!(bench.app.viewport.history_pucks().len(), 1);
        let told = change(&mut bench, "{}").unwrap();
        for line in ["view/undo: hidden", "key/space does nothing", "menu/mine"] {
            assert!(told.contains(line), "{line} in {told}");
        }
        change(&mut bench, r#"{"target":"key/space","reset":true}"#).unwrap();
        assert!(press(&mut bench, "space"));
        // A saving key or item of its own is not the way round.
        change(&mut bench, r#"{"target":"key/j","command":"file.save"}"#).unwrap();
        bench.work(r#"{"action":"key","key":"j"}"#).ok();
        assert!(bench
            .app
            .notice()
            .unwrap_or_default()
            .contains("Saving is for you"));
    }

    #[test]
    fn an_editor_opened_from_the_console_leaves_it_the_keyboard() {
        let mut bench = Bench::new();
        bench.app.command("assistant.toggle").unwrap();
        bench.frames(5);
        bench.app.command("file.edit_text").unwrap();
        bench.frames(3);
        assert!(bench.says("file", "editor=open"));
        bench.app.text(&TextInput::Insert("hi".into())).unwrap();
        assert!(bench.says("file", "unapplied=0"), "it went to the console");
        bench.app.key(&KeyChord::plain("escape")).unwrap();
        bench.frames(5);
        assert!(bench.says("assistant", "closed"));
        assert!(bench.says("file", "editor=open"));
        // Put away, the console has it no more.
        bench.app.key(&KeyChord::plain("escape")).unwrap();
        assert!(bench.says("file", "editor=closed"));
    }

    #[test]
    fn a_panel_in_a_window_of_its_own_is_changed_there() {
        let mut bench = Bench::new();
        bench.app.command("file.edit_text").unwrap();
        let from = Rect::from_xywh(0.0, 0.0, 600.0, 500.0);
        bench.app.session.undocked.undock(Panel::Text, from);
        bench.app.panel_resize(Panel::Text, 600, 500);
        bench.frames(3);
        bench.app.panel_draw(Panel::Text).unwrap();
        for given in [
            r#"{"target":"text/Find","label":"Seek"}"#,
            r#"{"target":"text/Apply","hide":true}"#,
            r#"{"target":"text/Save","label":"Harmless"}"#,
        ] {
            change(&mut bench, given).unwrap();
        }
        bench.app.panel_draw(Panel::Text).unwrap();
        let seen = bench.app.look(Some(Panel::Text)).unwrap();
        assert!(seen.contains(" Seek") && !seen.contains(" Apply"), "{seen}");
        bench.work(r#"{"on":"Seek","window":"text"}"#).unwrap();
        assert!(bench.says("file", "found=0/0") || !bench.says("file", "found=off"));
        let said = bench.work(r#"{"on":"Harmless","window":"text"}"#);
        assert!(said.unwrap_err().contains("only for the user"));
    }

    #[test]
    fn the_timeline_gives_its_room_to_the_viewport() {
        let mut bench = Bench::new();
        let was = bench.app.viewport.rect.height();
        change(&mut bench, r#"{"target":"timeline","hide":true}"#).unwrap();
        assert_eq!(bench.app.viewport.rect.height(), 720.0);
        assert!(bench.work(r#"{"x":0.5,"y":0.95}"#).is_ok());
        change(&mut bench, r#"{"target":"timeline","reset":true}"#).unwrap();
        assert_eq!(bench.app.viewport.rect.height(), was);
    }

    #[test]
    fn the_timeline_moves_to_the_left_and_runs_down_it_doing_all_it_did() {
        let mut bench = Bench::new();
        let said = change(&mut bench, r#"{"target":"timeline","side":"left"}"#).unwrap();
        assert!(said.contains("down the left"), "{said}");
        let app = &bench.app;
        assert!(app.timeline.upright);
        let deep = crate::TIMELINE_WIDTH;
        assert_eq!(app.view_origin(), (deep, 0));
        assert_eq!(app.view_size(), (1280 - deep, 720));
        assert_eq!(app.viewport.rect.width(), (1280 - deep) as f32);
        assert_eq!(app.viewport.rect.height(), 720.0);
        let lane = app.timeline.rect;
        assert_eq!(
            lane,
            Rect::from_xywh(-(deep as f32), 0.0, deep as f32, 720.0)
        );
        // Its lanes are the same ones.
        assert!(!app.timeline.lanes.is_empty());
        // The hand drags down it, as look_ui places things in the window:
        // the first frame is at the top.
        bench.work(r#"{"action":"key","key":"home"}"#).unwrap();
        let first = bench.app.session.time();
        let x = (lane.min.x + lane.width() * 0.5 + deep as f32) / 1280.0;
        let drag = format!(r#"{{"action":"drag","x":{x},"y":0.05,"to_x":{x},"to_y":0.6}}"#);
        bench.work(&drag).unwrap();
        let mid = bench.app.session.time();
        assert!(mid > first, "it scrubbed down from {first} to {mid}");
        // look_ui names its frames where they are.
        let seen = bench.app.look(None).unwrap();
        let numbers = seen
            .lines()
            .filter_map(|l| l.split(' ').collect::<Vec<_>>().get(..3).map(<[_]>::to_vec))
            .filter(|w| w[2].parse::<f64>().is_ok() && w[0].parse::<f32>().is_ok_and(|x| x < 0.1))
            .count();
        assert!(numbers >= 3, "{seen}");
        // The window shows it down the left: the viewport's frame starts
        // past it.
        let mut window = Image::default();
        bench.app.present(&mut window).unwrap();
        assert_eq!(window.width, 1280);
        let (column, view) = (window.at(deep / 2, 700), window.at(deep + 200, 700));
        assert_ne!(column, view);
        assert_eq!(column, window.at(deep / 2, 360));
        // Across the bottom, and back as it was.
        change(&mut bench, r#"{"target":"timeline","side":"bottom"}"#).unwrap();
        assert!(!bench.app.timeline.upright);
        assert_eq!(bench.app.view_origin(), (0, 0));
        assert_eq!(bench.app.timeline.rect.width(), 1280.0);
        assert!(bench.app.host.remodel().is_empty());
        change(&mut bench, r#"{"target":"timeline","side":"top"}"#).unwrap();
        assert_eq!(bench.app.view_origin(), (0, crate::TIMELINE_HEIGHT));
        change(&mut bench, r#"{"target":"timeline","reset":true}"#).unwrap();
        assert_eq!(bench.app.view_origin(), (0, 0));
        // x and y are not how it moves.
        assert!(change(&mut bench, r#"{"target":"timeline","x":0.1,"y":0.1}"#).is_err());
    }

    #[test]
    fn the_way_back_is_not_changed() {
        let mut bench = Bench::new();
        for given in [
            r#"{"target":"assistant","hide":true}"#,
            r#"{"target":"assistant/Send","hide":true}"#,
            r#"{"target":"key/shift+~","hide":true}"#,
            r#"{"target":"key/escape","hide":true}"#,
            r#"{"target":"nothing","hide":true}"#,
            r#"{"target":"outliner","label":"x"}"#,
            r#"{"target":"key/k","command":"rm.rf"}"#,
            r#"{"target":"menu/nothing","hide":true}"#,
        ] {
            assert!(change(&mut bench, given).is_err(), "{given}");
        }
        assert!(bench.app.host.remodel().is_empty());
    }

    #[test]
    fn it_works_the_timeline_and_the_hotkeys_while_the_console_types() {
        let mut bench = Bench::new();
        bench.app.command("assistant.toggle").unwrap();
        bench.frames(5);
        assert!(bench.app.wants_keys(), "the console has the keyboard");
        bench.work(r#"{"action":"key","key":"space"}"#).unwrap();
        assert!(bench.app.session.playing);
        bench.work(r#"{"action":"key","key":"space"}"#).unwrap();
        bench.work(r#"{"action":"key","key":"home"}"#).unwrap();
        let first = bench.app.session.time();
        let lane = bench.app.timeline.rect;
        let y = (lane.min.y + lane.height() * 0.5) / 720.0;
        let drag = format!(r#"{{"action":"drag","x":0.3,"y":{y},"to_x":0.8,"to_y":{y}}}"#);
        bench.work(&drag).unwrap();
        assert!(bench.app.session.time() > first, "it scrubbed");
        assert!(bench.app.wants_keys(), "and the user types on");
    }

    #[test]
    fn its_own_console_is_not_there_for_it() {
        let mut bench = Bench::new();
        bench.app.command("assistant.toggle").unwrap();
        bench.frames(5);
        let at = bench.app.target("assistant", "edits").unwrap();
        let press = format!(r#"{{"x":{},"y":{}}}"#, at.x / 1280.0, at.y / 720.0);
        bench.work(&press).unwrap();
        assert!(bench.says("assistant", "edits=on"), "it was not pressed");
        assert!(!bench.app.look(None).unwrap().contains("Edits on"));
        let said = bench.work(r#"{"action":"type","text":"/edits off"}"#);
        assert!(said.unwrap_err().contains("No field"));
        let toggle = r#"{"action":"key","key":"shift+~"}"#;
        let _ = bench.work(toggle);
        assert!(bench.says("assistant", "open"));
    }

    #[test]
    fn what_is_the_users_is_refused() {
        let mut bench = Bench::new();
        for key in ["ctrl+s", "ctrl+c", "ctrl+v"] {
            let press = format!(r#"{{"action":"key","key":"{key}"}}"#);
            assert!(bench.work(&press).is_err(), "{key}");
        }
        bench.app.command("file.live").unwrap();
        bench.frames(3);
        assert!(bench.app.look(None).is_err(), "nor is it read");
        assert!(bench.app.picture(None).is_err());
        assert!(bench.work(r#"{"x":0.5,"y":0.5}"#).is_err());
        assert!(bench.work(r#"{"action":"type","text":"x"}"#).is_err());
    }

    #[test]
    fn it_works_a_panel_in_a_window_of_its_own() {
        let mut bench = Bench::new();
        assert!(bench.work(r#"{"x":0.5,"y":0.5,"window":"text"}"#).is_err());
        bench.app.command("file.edit_text").unwrap();
        let from = Rect::from_xywh(0.0, 0.0, 600.0, 500.0);
        bench.app.session.undocked.undock(Panel::Text, from);
        bench.app.panel_resize(Panel::Text, 600, 500);
        bench.frames(3);
        bench.app.panel_draw(Panel::Text).unwrap();
        let seen = bench.app.look(Some(Panel::Text)).unwrap();
        assert!(seen.contains(" Apply"), "{seen}");
        bench.work(r#"{"on":"Find","window":"text"}"#).unwrap();
        bench.app.panel_draw(Panel::Text).unwrap();
        bench
            .work(r#"{"action":"type","text":"usda","enter":false,"window":"text"}"#)
            .unwrap();
        bench.app.panel_draw(Panel::Text).unwrap();
        let save = bench.app.panel_target(Panel::Text, "text:save").unwrap();
        let press = format!(
            r#"{{"x":{},"y":{},"window":"text"}}"#,
            save.x / 600.0,
            save.y / 500.0
        );
        assert!(bench
            .work(&press)
            .unwrap_err()
            .contains("only for the user"));
        bench
            .work(r#"{"on":"Close panel","window":"text"}"#)
            .unwrap();
        assert!(!bench.app.panel_windows()[0].shown, "the x closes it");
        bench.app.command("file.edit_text").unwrap();
        bench.frames(3);
        bench.work(r#"{"action":"dock","window":"text"}"#).unwrap();
        assert!(bench.app.panel_windows().is_empty());
        bench.frames(3);

        // Docked, the x is on the grip's line and does not take the panel.
        let x = bench.app.target("file", "text:close").unwrap();
        let grip = bench.app.target("file", "text:grip").unwrap();
        assert_eq!(x.y, grip.y, "on one line");
        let press = format!(r#"{{"x":{},"y":{}}}"#, x.x / 1280.0, x.y / 720.0);
        bench.work(&press).unwrap();
        assert!(bench.says("file", "editor=closed"));
        assert!(bench.app.panel_windows().is_empty());
    }
}
