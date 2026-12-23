//! Edit as text: a layer's usda in an editor docked at the left of the
//! viewport, with the stage still on show beside it.
//!
//! The panel reads and edits through [`ovrig_core::TextRequest`]: a
//! layer's text can be megabytes and applying it recomposes the stage, so
//! the app does both away from the thread that draws. Apply sends the
//! whole text; the scene writes only the specs that differ, as one undo
//! step. Text that does not parse changes nothing: the place is marked,
//! the caret goes there and the message is shown.
//!
//! The panel is not modal. A tap on it gives it the keyboard, and then
//! every key is the editor's (its own undo, not the scene's); a tap on the
//! viewport gives the keyboard back and leaves the panel open. When the
//! layer changes on the stage (an undo, a drag) and the text here was not
//! edited, the text is read again; when both changed, the panel asks which
//! to keep.
//!
//! Live apply is off until asked for: half-typed text rarely parses, and
//! each apply recomposes the stage. On, it applies 0.6 s after the last
//! key and shows a parse error without moving the caret.
//!
//! Text that is on no layer yet is never dropped without a word. When its
//! layer leaves the stage (an undo took out the reference that brought it)
//! the panel stays with the text, says so, and takes up again when the
//! layer is back; Save as moves it to the root layer's new file.
//!
//! Leaving for Animate hides the panel and keeps its text, the unapplied
//! edits too; it is as it was on the way back.
//!
//! A grip runs across the panel's top. Dragged off the panel's place it
//! takes the panel to an OS window of its own, which it fills (see
//! `ovrig-app`'s panels): the viewport gets its room back, and every key
//! pressed in that window is the editor's while the main window's keys
//! are its hotkeys again. That window's grip carried back onto the place,
//! or closing the window, puts it back with its text, caret and folds as
//! they were.

use super::browser::wrap;
use crate::layer_stack::thumb;
use crate::ToolContext;
use ovrig_core::{Panel, Session, TextOpen, TextReply, TextRequest, Undocked};
use ovrig_input::{Gesture, KeyChord, TextInput};
use ovrig_overlay::code::{CodeEditor, CodeLayout, Pos};
use ovrig_overlay::text::{TextField, TextFieldLayout, TextOutcome, ROW as FIELD_ROW};
use ovrig_overlay::{grip, layers, theme};
use ovrig_types::draw::DrawList;
use ovrig_types::{font, PathId, Rect, Rgba, TextError, TextLayer, Vec2};

const LAYER: u32 = layers::EDITOR + 2;
/// Height of a button: a pen's or a finger's target.
const BUTTON: f32 = 40.0;
const PAD: f32 = 8.0;
/// The least kept at either side of a button's word.
const WORD_PAD: f32 = 4.0;
/// The buttons under the layer picker, by the longest word each shows, and
/// how wide each is where there is room.
const BUTTONS: [(&str, f32); 5] = [
    ("Apply", 86.0),
    ("Revert", 86.0),
    ("Find", 72.0),
    ("Save", 72.0),
    ("Live: off", 118.0),
];
const BAR: f32 = 48.0;
const PICK_ROW: f32 = 40.0;
/// Layers a wheel notch scrolls the picker by.
const PICK_WHEEL: f32 = 2.0;
/// The least room a note is worth writing in, in two lines.
const NOTE_ROOM: f32 = 90.0;
/// Frames between two looks at the stage's layers.
const LOOK_EVERY: u32 = 10;
/// How long after the last edit live apply waits, in seconds.
const LIVE_DELAY: f64 = 0.6;

/// The prim of a spec path: `/A/B.attr` is `/A/B`.
fn prim_part(spec: &str) -> String {
    let mut depth = 0;
    for (at, c) in spec.char_indices() {
        match c {
            '{' => depth += 1,
            '}' => depth -= 1,
            '.' if depth == 0 => return spec[..at].to_string(),
            _ => {}
        }
    }
    spec.to_string()
}

/// A prim path with its variant selections taken out, as the text's
/// outline names a prim inside a variant: `/A{look=red}/B` is `/A/B`.
fn without_variants(spec: &str) -> String {
    let mut out = String::with_capacity(spec.len());
    let mut depth = 0;
    for c in spec.chars() {
        match c {
            '{' => depth += 1,
            '}' => depth -= 1,
            _ if depth == 0 => out.push(c),
            _ => {}
        }
    }
    out
}

const BACK: Rgba = Rgba::new(0.07, 0.08, 0.09, 0.97);
const DIM: Rgba = Rgba::new(0.55, 0.56, 0.6, 1.0);
const FAINT: Rgba = Rgba::new(0.38, 0.39, 0.42, 1.0);
const BOX: Rgba = Rgba::new(1.0, 1.0, 1.0, 0.08);
const WRONG: Rgba = Rgba::new(0.97, 0.44, 0.44, 1.0);
const DARK: Rgba = Rgba::new(0.08, 0.09, 0.1, 1.0);

/// What is waiting on the app.
#[derive(Clone, Debug, PartialEq)]
enum Pending {
    Read {
        /// Put the caret back where it was: the same layer, read again.
        keep: Option<Pos>,
    },
    Apply {
        save: bool,
        live: bool,
    },
}

/// Who has the keyboard.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Keys {
    None,
    Editor,
    Find,
}

/// A question on the bar under the text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Ask {
    /// The layer changed on the stage and here.
    Conflict,
    /// Close with unapplied changes.
    Close,
}

/// Something on the panel a tap reaches.
#[derive(Clone, Debug, PartialEq)]
enum Hit {
    Apply,
    Revert,
    Find,
    Save,
    Live,
    Close,
    Picker,
    Pick(usize),
    FindField,
    Next,
    Previous,
    Answer(usize),
    Editor,
    Panel,
}

/// What the File tool does after the panel handled something.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// Nothing.
    None,
    /// The text is applied: now save the layers.
    Save,
}

/// The text editor panel.
pub struct TextPanel {
    open: bool,
    /// Whether the workspace has the outliner, which the panel leaves
    /// room beside.
    narrow: bool,
    keys: Keys,
    editor: CodeEditor,
    layers: Vec<TextLayer>,
    /// The layer on show, by identifier.
    layer: Option<String>,
    name: String,
    writable: bool,
    /// The stage uses the layer no more, and the text here was never
    /// applied to it.
    gone: bool,
    /// The layer's revision the text was read at, or applied to.
    base: u64,
    /// The editor's version that is the stage's content.
    clean: u64,
    /// The next look takes the layer's revision as the base: an apply
    /// just made it.
    adopt: bool,
    pending: Option<Pending>,
    /// A request to send when the session's slot is free.
    queued: Option<(TextRequest, Pending)>,
    picker: bool,
    /// The first layer the picker lists, and what a drag on it began at:
    /// where, and the first layer then.
    pick_top: usize,
    pick_drag: Option<(f32, usize)>,
    /// The close question was answered with Apply: the panel closes once
    /// the text is on the stage.
    closing: bool,
    find: Option<TextField>,
    error: Option<TextError>,
    ask: Option<Ask>,
    live: bool,
    /// The version live apply last saw, and when it first did.
    typed: (u64, f64),
    /// The version live apply last sent, so text that fails is not sent
    /// again until it changes.
    tried: u64,
    note: String,
    /// The find count as last drawn.
    found: (usize, usize),
    looked: u32,
    started: std::time::Instant,
    /// Copies go to the system clipboard. Off in tests, which keep them
    /// here.
    pub system_clipboard: bool,
    clip: String,
    /// The selection's lead the text last went to.
    followed: Option<PathId>,
    /// In a window of its own, which it fills, and not docked down the
    /// left of the viewport.
    undocked: bool,
    /// Who had the keyboard when the panel's window lost it.
    kept_keys: Keys,
    /// The pointer is on the docked panel's grip, or holds it.
    grip_hot: bool,
}

impl Default for TextPanel {
    fn default() -> TextPanel {
        TextPanel::new()
    }
}

fn button(list: &mut DrawList, rect: Rect, label: &str, lit: bool, on: bool) {
    let fill = if lit { theme::ACTIVE } else { BOX };
    let color = match (on, lit) {
        (false, _) => FAINT,
        (true, true) => DARK,
        (true, false) => theme::TEXT,
    };
    list.rect(rect, 6.0, fill, theme::NONE, LAYER + 5);
    let label = font::fit(label, rect.width() - 2.0 * WORD_PAD + 0.1, 13.0);
    let at = Vec2::new(
        rect.min.x + (rect.width() - font::width(&label, 13.0)) / 2.0,
        rect.min.y + (rect.height() - 13.0) / 2.0 - 1.0,
    );
    list.text(at, 13.0, color, &label, LAYER + 6);
}

/// Where everything is, for one frame.
#[derive(Clone, Copy)]
struct Layout {
    /// The panel's room: its place under the grip when docked.
    panel: Rect,
    /// The grip across the top of the docked panel's place.
    grip: Option<Rect>,
    picker: Rect,
    close: Rect,
    apply: Rect,
    revert: Rect,
    find: Rect,
    save: Rect,
    live: Rect,
    code: Rect,
    find_bar: Option<Rect>,
    message: Option<Rect>,
}

impl TextPanel {
    /// A closed panel.
    pub fn new() -> TextPanel {
        TextPanel {
            open: false,
            narrow: false,
            keys: Keys::None,
            editor: CodeEditor::new(""),
            layers: Vec::new(),
            layer: None,
            name: String::new(),
            writable: false,
            gone: false,
            base: 0,
            clean: 0,
            adopt: false,
            pending: None,
            queued: None,
            picker: false,
            pick_top: 0,
            pick_drag: None,
            closing: false,
            find: None,
            error: None,
            ask: None,
            live: false,
            typed: (0, 0.0),
            tried: 0,
            note: String::new(),
            found: (0, 0),
            looked: 0,
            started: std::time::Instant::now(),
            system_clipboard: !cfg!(test),
            clip: String::new(),
            followed: None,
            undocked: false,
            kept_keys: Keys::Editor,
            grip_hot: false,
        }
    }

    /// Whether the panel is on show.
    pub fn is_open(&self) -> bool {
        self.open
    }

    /// Whether the editor or the find field has the keyboard.
    pub fn has_keys(&self) -> bool {
        self.open && self.keys != Keys::None
    }

    /// Whether the text differs from the stage's.
    ///
    /// The app asks before it leaves the stage with some.
    pub fn unapplied(&self) -> bool {
        self.layer.is_some() && self.editor.version() != self.clean
    }

    fn now(&self) -> f64 {
        self.started.elapsed().as_secs_f64()
    }

    /// The panel's place: the whole of its own window when undocked, else
    /// docked down the left of the pane, its whole height.
    pub fn rect(&self, pane: Rect) -> Rect {
        if self.undocked {
            pane
        } else {
            self.docked(pane)
        }
    }

    /// The panel's place in its dock.
    fn docked(&self, pane: Rect) -> Rect {
        let mut width = (pane.width() * 0.45)
            .clamp(520.0, 760.0)
            .min(pane.width() - 80.0);
        if self.narrow {
            // Room is left for the opinions between this and the outliner.
            let room = crate::outliner::beside(pane).width() - 356.0;
            width = width.min(room.max(420.0));
            // In a small window the two overlap; the outliner never does.
            width = width.min(crate::outliner::beside(pane).width());
        }
        // Below the main window's tab, which hangs over the pane's corner.
        let top = grip::TAB_DROP.min(pane.height() / 2.0);
        Rect::from_xywh(pane.min.x, pane.min.y + top, width, pane.height() - top)
    }

    /// Whether the panel is in a window of its own.
    pub fn undocked(&self) -> bool {
        self.undocked
    }

    fn layout(&self, pane: Rect) -> Layout {
        let place = self.rect(pane);
        // Docked, the grip is across the top of the place and the panel is
        // under it; in its own window the window shell draws the grip.
        let (grip, panel) = if self.undocked {
            (None, place)
        } else {
            let (strip, room) = grip::split(place);
            (Some(strip), room)
        };
        let (x, y, w) = (
            panel.min.x + PAD,
            panel.min.y + PAD,
            panel.width() - 2.0 * PAD,
        );
        let close = Rect::from_xywh(x + w - 72.0, y, 72.0, BUTTON);
        let picker = Rect::from_xywh(x, y, w - 72.0 - PAD, BUTTON);
        let row = y + BUTTON + PAD;
        // In a narrow panel each gives up some of its width, but none of
        // what its word needs.
        let need = BUTTONS.map(|(word, _)| font::width(word, 13.0) + 2.0 * WORD_PAD);
        let needed: f32 = need.iter().sum();
        let wanted: f32 = BUTTONS.iter().map(|(_, wide)| wide).sum();
        let gap = ((w - needed) / 4.0).clamp(2.0, PAD);
        let share = ((w - 4.0 * gap - needed) / (wanted - needed)).clamp(0.0, 1.0);
        let mut at = x;
        let [apply, revert, find, save, live] = std::array::from_fn(|i| {
            let width = need[i] + (BUTTONS[i].1 - need[i]) * share;
            let rect = Rect::from_xywh(at, row, width, BUTTON);
            at += width + gap;
            rect
        });
        let top = row + BUTTON + PAD;
        let mut bottom = panel.max.y;
        let message = (self.error.is_some() || self.ask.is_some()).then(|| {
            bottom -= BAR;
            Rect::from_xywh(panel.min.x, bottom, panel.width(), BAR)
        });
        let find_bar = self.find.is_some().then(|| {
            bottom -= BAR;
            Rect::from_xywh(panel.min.x, bottom, panel.width(), BAR)
        });
        Layout {
            panel,
            grip,
            picker,
            close,
            apply,
            revert,
            find,
            save,
            live,
            code: Rect::from_xywh(panel.min.x, top, panel.width(), bottom - top),
            find_bar,
            message,
        }
    }

    fn code_layout(&self, layout: &Layout) -> CodeLayout {
        self.editor.layout(layout.code)
    }

    /// The find bar's field, previous and next.
    fn find_parts(bar: Rect) -> (Rect, Rect, Rect) {
        let y = bar.min.y + (BAR - BUTTON) / 2.0;
        let next = Rect::from_xywh(bar.max.x - PAD - 64.0, y, 64.0, BUTTON);
        let previous = Rect::from_xywh(next.min.x - PAD - 64.0, y, 64.0, BUTTON);
        let field = Rect::from_xywh(
            bar.min.x + PAD,
            y,
            previous.min.x - 96.0 - bar.min.x - 2.0 * PAD,
            BUTTON,
        );
        (field, previous, next)
    }

    fn answers(&self) -> &'static [&'static str] {
        match self.ask {
            Some(Ask::Conflict) => &["Keep mine", "Take stage"],
            Some(Ask::Close) if self.gone => &["Keep editing", "Discard"],
            Some(Ask::Close) => &["Apply", "Discard", "Keep editing"],
            None => &[],
        }
    }

    fn answer_rects(&self, bar: Rect) -> Vec<Rect> {
        let labels = self.answers();
        let y = bar.min.y + (BAR - BUTTON) / 2.0;
        let mut x = bar.max.x - PAD;
        let mut out: Vec<Rect> = labels
            .iter()
            .rev()
            .map(|label| {
                let width = font::width(label, 13.0) + 28.0;
                x -= width;
                let rect = Rect::from_xywh(x, y, width, BUTTON);
                x -= PAD;
                rect
            })
            .collect();
        out.reverse();
        out
    }

    /// How many layers the picker has room for.
    fn picker_room(layout: &Layout) -> usize {
        let room = (layout.panel.max.y - layout.picker.max.y - PAD) / PICK_ROW;
        room.floor().max(1.0) as usize
    }

    /// Scrolls the picker so that it begins at a layer.
    fn pick_from(&mut self, layout: &Layout, top: i64) {
        let last = self.layers.len().saturating_sub(Self::picker_room(layout));
        self.pick_top = top.clamp(0, last as i64) as usize;
    }

    /// The place of the whole list of layers.
    fn picker_list(&self, layout: &Layout) -> Option<Rect> {
        let rows = self.picker_rows(layout);
        let (first, last) = (rows.first()?, rows.last()?);
        let height = last.max.y - first.min.y;
        Some(Rect::from_xywh(
            first.min.x,
            first.min.y,
            first.width(),
            height,
        ))
    }

    /// The places of the layers on show, from `pick_top` on.
    fn picker_rows(&self, layout: &Layout) -> Vec<Rect> {
        (0..self.layers.len().min(Self::picker_room(layout)))
            .map(|i| {
                Rect::from_xywh(
                    layout.picker.min.x,
                    layout.picker.max.y + 2.0 + i as f32 * PICK_ROW,
                    layout.picker.width(),
                    PICK_ROW,
                )
            })
            .collect()
    }

    fn hit(&self, pane: Rect, at: Vec2) -> Option<Hit> {
        let layout = self.layout(pane);
        if !layout.panel.contains(at) {
            return None;
        }
        if self.picker {
            if let Some(index) = self
                .picker_rows(&layout)
                .iter()
                .position(|r| r.contains(at))
            {
                return Some(Hit::Pick(self.pick_top + index));
            }
        }
        let buttons = [
            (layout.picker, Hit::Picker),
            (layout.close, Hit::Close),
            (layout.apply, Hit::Apply),
            (layout.revert, Hit::Revert),
            (layout.find, Hit::Find),
            (layout.save, Hit::Save),
            (layout.live, Hit::Live),
        ];
        if let Some((_, hit)) = buttons.iter().find(|(rect, _)| rect.contains(at)) {
            return Some(hit.clone());
        }
        if let Some(bar) = layout.find_bar.filter(|b| b.contains(at)) {
            let (field, previous, next) = Self::find_parts(bar);
            return Some(if previous.contains(at) {
                Hit::Previous
            } else if next.contains(at) {
                Hit::Next
            } else if field.contains(at) {
                Hit::FindField
            } else {
                Hit::Panel
            });
        }
        if let Some(bar) = layout.message.filter(|b| b.contains(at)) {
            let index = self.answer_rects(bar).iter().position(|r| r.contains(at));
            return Some(index.map_or(Hit::Panel, Hit::Answer));
        }
        if layout.code.contains(at) {
            return Some(Hit::Editor);
        }
        Some(Hit::Panel)
    }

    fn request(&mut self, session: &mut Session, request: TextRequest, pending: Pending) {
        if self.pending.is_some() || session.text_request.is_some() {
            self.queued = Some((request, pending));
            return;
        }
        session.text_request = Some(request);
        session.text_reply = None;
        self.pending = Some(pending);
    }

    fn read(&mut self, session: &mut Session, layer: &str, locate: Option<String>, keep: bool) {
        let keep = keep.then(|| self.editor.caret());
        self.request(
            session,
            TextRequest::Read {
                layer: layer.to_string(),
                locate,
            },
            Pending::Read { keep },
        );
    }

    fn show(&mut self, session: &mut Session, layer: &TextLayer, locate: Option<String>) {
        self.layer = Some(layer.identifier.clone());
        self.name = layer.name.clone();
        self.writable = layer.writable;
        self.gone = false;
        self.editor.read_only = true;
        self.error = None;
        self.ask = None;
        self.picker = false;
        self.read(session, &layer.identifier.clone(), locate, false);
    }

    /// Opens the panel, on the spec a tool asked for when one did, else on
    /// the layer it had, else on the edit target.
    pub fn open(&mut self, ctx: &mut ToolContext<'_>, target: Option<TextOpen>) {
        self.open = true;
        self.keys = Keys::Editor;
        // What another tool asked for wins over the selection, a layer
        // with no spec in it too; with nothing asked for, the text goes to
        // the selection once it is read.
        self.followed = match &target {
            Some(_) => ctx.session.selection.lead(),
            None => None,
        };
        self.layers = ctx.scene.text_layers();
        self.looked = 0;
        let wanted = target.as_ref().map(|t| t.layer.clone());
        let same = wanted.is_none() || wanted == self.layer;
        if self.layer.is_some() && same {
            if let (Some(target), Some(layer)) = (target, self.layer.clone()) {
                if self.unapplied() {
                    ctx.session.said = Some("Apply or revert the text first".into());
                } else if !target.spec.is_empty() {
                    self.read(ctx.session, &layer, Some(target.spec), false);
                }
            }
            return;
        }
        if self.unapplied() {
            ctx.session.said = Some("Apply or revert the text first".into());
            return;
        }
        let layer = match &wanted {
            Some(id) => self.layers.iter().find(|l| l.identifier == *id),
            None => self
                .layers
                .iter()
                .find(|l| l.edit_target)
                .or_else(|| self.layers.iter().find(|l| !l.session))
                .or(self.layers.first()),
        };
        if ctx.scene.is_demo() {
            ctx.session.said = Some(
                "The built-in demo is no file and has no text: only values set on it show here"
                    .into(),
            );
        }
        let Some(layer) = layer.cloned() else {
            self.open = false;
            ctx.session.said = Some("The stage has no layer to show as text".into());
            return;
        };
        let spec = target.map(|t| t.spec).filter(|s| !s.is_empty());
        self.show(ctx.session, &layer, spec);
    }

    /// The name of the layer on show.
    pub fn layer_name(&self) -> &str {
        &self.name
    }

    /// Save as gave the root layer another file: a panel on that layer goes
    /// on under the new name with its text, applied or not.
    pub fn root_moved(&mut self, layers: Vec<TextLayer>) {
        let root = |layers: &[TextLayer]| layers.iter().find(|l| l.layer == Some(0)).cloned();
        let (was, now) = (root(&self.layers), root(&layers));
        if let (Some(was), Some(now)) = (was, now) {
            if self.layer.as_ref() == Some(&was.identifier) {
                self.name = now.name;
                self.layer = Some(now.identifier);
                // Its content is the same one.
                self.adopt = true;
            }
        }
        self.layers = layers;
    }

    /// Puts the panel away and forgets its text.
    pub fn close(&mut self) {
        self.open = false;
        self.keys = Keys::None;
        self.layer = None;
        self.gone = false;
        self.editor.set_text("");
        self.clean = self.editor.version();
        self.error = None;
        self.ask = None;
        self.find = None;
        self.picker = false;
        self.queued = None;
        self.closing = false;
        self.note.clear();
    }

    fn apply(&mut self, session: &mut Session, save: bool, live: bool) {
        let Some(layer) = self.layer.clone() else {
            return;
        };
        if self.gone {
            session.said = Some(self.gone_note());
            return;
        }
        if !self.writable {
            session.said = Some(format!("{} is read-only", self.name));
            return;
        }
        self.tried = self.editor.version();
        self.request(
            session,
            TextRequest::Apply {
                layer,
                text: self.editor.text(),
                label: format!("Edit {} as text", self.name),
            },
            Pending::Apply { save, live },
        );
    }

    fn gone_note(&self) -> String {
        format!(
            "The stage no longer uses {}: its text is kept here, and nothing can apply it",
            self.name
        )
    }

    fn revert(&mut self, session: &mut Session) {
        if self.gone {
            session.said = Some(self.gone_note());
            return;
        }
        if let Some(layer) = self.layer.clone() {
            self.error = None;
            self.ask = None;
            self.read(session, &layer, None, true);
        }
    }

    /// Escape, or Close: the find bar goes first, then a question is
    /// asked when there are unapplied changes.
    fn dismiss(&mut self, escape: bool) {
        if escape && self.picker {
            self.picker = false;
        } else if escape && self.find.is_some() {
            self.close_find();
        } else if escape && self.ask == Some(Ask::Close) {
            self.ask = None;
        } else if self.unapplied() && self.ask != Some(Ask::Close) {
            self.ask = Some(Ask::Close);
        } else if !self.unapplied() {
            self.close();
        }
    }

    fn open_find(&mut self) {
        let seed = self
            .editor
            .copy()
            .filter(|s| !s.contains('\n'))
            .or_else(|| self.find.as_ref().map(|f| f.text().to_string()))
            .unwrap_or_default();
        self.editor.set_query(&seed);
        self.find = Some(TextField::new("", &seed));
        self.keys = Keys::Find;
    }

    fn close_find(&mut self) {
        self.find = None;
        self.editor.set_query("");
        self.keys = Keys::Editor;
    }

    fn copy_out(&mut self, text: Option<String>) {
        if let Some(text) = text {
            if self.system_clipboard {
                ovrig_render::clipboard::write(&text);
            }
            self.clip = text;
        }
    }

    fn clipboard(&self) -> String {
        let system = if self.system_clipboard {
            ovrig_render::clipboard::read()
        } else {
            None
        };
        system.unwrap_or_else(|| self.clip.clone())
    }

    fn act(&mut self, ctx: &mut ToolContext<'_>, hit: Hit) {
        match hit {
            Hit::Apply => self.apply(ctx.session, false, false),
            Hit::Save => self.save(ctx.session),
            Hit::Revert => self.revert(ctx.session),
            Hit::Find => {
                if self.find.is_some() {
                    self.close_find();
                } else {
                    self.open_find();
                }
            }
            Hit::Live => {
                self.live = !self.live;
                self.typed = (self.editor.version(), self.now());
            }
            Hit::Close => self.dismiss(false),
            Hit::Picker => {
                self.layers = ctx.scene.text_layers();
                self.picker = !self.picker;
                // The layer on show is in view, with some before it.
                let here = |l: &TextLayer| Some(&l.identifier) == self.layer.as_ref();
                let at = self.layers.iter().position(here).unwrap_or(0) as i64;
                let layout = self.layout(ctx.view.rect);
                let middle = Self::picker_room(&layout) as i64 / 2;
                self.pick_from(&layout, at - middle);
            }
            Hit::Pick(index) => {
                self.picker = false;
                let Some(layer) = self.layers.get(index).cloned() else {
                    return;
                };
                if Some(&layer.identifier) == self.layer.as_ref() {
                } else if self.unapplied() {
                    ctx.session.said = Some("Apply or revert the text first".into());
                } else {
                    self.show(ctx.session, &layer, None);
                }
            }
            Hit::FindField => self.keys = Keys::Find,
            Hit::Next => {
                self.editor.find_step(true);
            }
            Hit::Previous => {
                self.editor.find_step(false);
            }
            // With its layer gone there is no Apply to offer, so the first
            // answer, the bright one, keeps the text.
            Hit::Answer(index) if self.gone && self.ask == Some(Ask::Close) => {
                self.ask = None;
                if index == 1 {
                    self.close();
                }
            }
            Hit::Answer(index) => match (self.ask.take(), index) {
                (Some(Ask::Conflict), 0) => {}
                (Some(Ask::Conflict), _) => self.revert(ctx.session),
                (Some(Ask::Close), 0) => {
                    self.closing = self.writable;
                    self.apply(ctx.session, false, false);
                }
                (Some(Ask::Close), 1) => self.close(),
                _ => {}
            },
            Hit::Editor | Hit::Panel => {}
        }
    }

    fn save(&mut self, session: &mut Session) {
        if self.unapplied() || self.error.is_some() {
            self.apply(session, true, false);
        } else {
            self.queued = None;
            self.pending = Some(Pending::Apply {
                save: true,
                live: false,
            });
            // Nothing to apply: the answer is made here.
            session.text_reply = Some(TextReply::Applied(Ok(0)));
        }
    }

    /// A tap or a drag began at `position`: off the panel, the keyboard
    /// goes back to the viewport and the panel stays.
    pub fn blur(&mut self, pane: Rect, position: Vec2) {
        // In its own window the window system says who has the keyboard.
        if self.open && !self.undocked && !self.rect(pane).contains(position) {
            self.keys = Keys::None;
            self.picker = false;
        }
    }

    fn in_picker(&self, layout: &Layout, at: Vec2) -> bool {
        self.picker_list(layout).is_some_and(|r| r.contains(at))
    }

    /// A gesture, in the viewport or, with `window`, in the panel's own
    /// window. Returns whether the panel took it.
    pub fn gesture(&mut self, ctx: &mut ToolContext<'_>, gesture: &Gesture, window: bool) -> bool {
        if !self.open || window != self.undocked {
            return false;
        }
        let pane = ctx.view.rect;
        let layout = self.layout(pane);
        let code = self.code_layout(&layout);
        let now = self.now();
        match gesture {
            Gesture::Tap { position, .. } => {
                let Some(hit) = self.hit(pane, *position) else {
                    // A tap on the viewport takes the keyboard back to it
                    // and is the viewport's.
                    self.keys = Keys::None;
                    self.picker = false;
                    return false;
                };
                if hit == Hit::Editor {
                    self.picker = false;
                    self.keys = Keys::Editor;
                    self.editor.gesture(gesture, &code, now);
                } else {
                    if self.keys == Keys::None {
                        self.keys = Keys::Editor;
                    }
                    self.act(ctx, hit);
                }
                true
            }
            Gesture::DragBegin { point, .. } => {
                self.pick_drag = None;
                if self.picker && self.in_picker(&layout, point.position) {
                    self.pick_drag = Some((point.position.y, self.pick_top));
                    return true;
                }
                if self.hit(pane, point.position) == Some(Hit::Editor) && !self.picker {
                    self.keys = Keys::Editor;
                    self.editor.gesture(gesture, &code, now);
                    return true;
                }
                layout.panel.contains(point.position)
            }
            Gesture::Drag { point, .. } | Gesture::DragEnd { point, .. } => {
                let Some((from, top)) = self.pick_drag else {
                    return self.editor.gesture(gesture, &code, now);
                };
                let by = ((from - point.position.y) / PICK_ROW).round() as i64;
                self.pick_from(&layout, top as i64 + by);
                if matches!(gesture, Gesture::DragEnd { .. }) {
                    self.pick_drag = None;
                }
                true
            }
            Gesture::Scroll { position, lines } => {
                if self.picker && self.in_picker(&layout, *position) {
                    let by = (lines * PICK_WHEEL).round() as i64;
                    self.pick_from(&layout, self.pick_top as i64 - by);
                } else if layout.code.contains(*position) {
                    self.editor.gesture(gesture, &code, now);
                }
                layout.panel.contains(*position)
            }
            Gesture::Hover { position, .. } => layout.panel.contains(*position),
            Gesture::Cancel => {
                if let Some((_, top)) = self.pick_drag.take() {
                    self.pick_top = top;
                }
                self.editor.gesture(gesture, &code, now);
                false
            }
            _ => false,
        }
    }

    /// A key press, with the keyboard here.
    pub fn key(&mut self, ctx: &mut ToolContext<'_>, chord: &KeyChord) {
        let plain = !chord.ctrl && !chord.alt;
        match (chord.key.as_str(), chord.ctrl) {
            ("escape", _) => return self.dismiss(true),
            ("enter", true) => return self.apply(ctx.session, false, false),
            ("s", true) => return self.save(ctx.session),
            ("f", true) => return self.open_find(),
            _ => {}
        }
        if self.keys == Keys::Find {
            match chord.key.as_str() {
                "enter" if plain => {
                    self.editor.find_step(!chord.shift);
                }
                "up" => {
                    self.editor.find_step(false);
                }
                "down" => {
                    self.editor.find_step(true);
                }
                "v" if chord.ctrl => {
                    let pasted = self.clipboard();
                    self.type_text(pasted.lines().next().unwrap_or(""));
                }
                "c" | "x" if chord.ctrl => {
                    // A one-line field selects all of its text or none.
                    let taken = self.find.as_ref().filter(|f| f.all_selected());
                    if let Some(text) = taken.map(|f| f.text().to_string()) {
                        self.copy_out(Some(text));
                        if chord.key == "x" {
                            self.edit_find(&TextInput::Delete);
                        }
                    }
                }
                "a" if chord.ctrl => self.edit_find(&TextInput::SelectAll),
                "tab" => {}
                key if plain => {
                    if let Some(input) = TextInput::from_key(key) {
                        self.edit_find(&input);
                    }
                }
                _ => {}
            }
            return;
        }
        match (chord.key.as_str(), chord.ctrl) {
            ("c", true) => {
                let text = self.editor.copy();
                self.copy_out(text);
            }
            ("x", true) => {
                let text = self.editor.cut();
                self.copy_out(text);
            }
            ("v", true) => {
                let text = self.clipboard();
                self.editor.paste(&text);
            }
            _ => {
                self.editor.key(chord);
            }
        }
    }

    fn type_text(&mut self, text: &str) {
        match self.keys {
            Keys::Find => self.edit_find(&TextInput::Insert(text.to_string())),
            Keys::Editor => self.editor.insert(text),
            Keys::None => {}
        }
    }

    /// An edit to the find field; the matches follow what it holds.
    fn edit_find(&mut self, input: &TextInput) {
        let Some(field) = self.find.as_mut() else {
            return;
        };
        let before = field.text().to_string();
        if field.apply(input) == TextOutcome::Editing && field.text() != before {
            let query = field.text().to_string();
            self.editor.set_query(&query);
        }
    }

    /// What the keyboard typed, with the keyboard here.
    pub fn text(&mut self, ctx: &mut ToolContext<'_>, input: &TextInput) {
        let named = |key: &str| KeyChord::plain(key);
        match input {
            TextInput::Insert(text) => self.type_text(text),
            TextInput::Submit => self.key(ctx, &named("enter")),
            TextInput::Cancel => self.key(ctx, &named("escape")),
            TextInput::Backspace => self.key(ctx, &named("backspace")),
            TextInput::Delete => self.key(ctx, &named("delete")),
            TextInput::Left => self.key(ctx, &named("left")),
            TextInput::Right => self.key(ctx, &named("right")),
            TextInput::Home => self.key(ctx, &named("home")),
            TextInput::End => self.key(ctx, &named("end")),
            TextInput::Complete => self.key(ctx, &named("tab")),
            TextInput::Previous => self.key(
                ctx,
                &KeyChord {
                    shift: true,
                    ..named("tab")
                },
            ),
            TextInput::SelectAll => self.key(ctx, &KeyChord::ctrl("a")),
        }
    }

    fn answered(
        &mut self,
        ctx: &mut ToolContext<'_>,
        pending: Pending,
        reply: TextReply,
    ) -> Outcome {
        match (pending, reply) {
            (Pending::Read { keep }, TextReply::Read(Ok(read))) => {
                self.editor.set_text(&read.text);
                self.editor.read_only = !self.writable;
                self.clean = self.editor.version();
                self.tried = self.clean;
                self.base = read.revision;
                self.adopt = false;
                self.error = None;
                self.ask = None;
                if let Some((line, column)) = read.located {
                    let at = Pos::new(
                        line.saturating_sub(1) as usize,
                        column.saturating_sub(1) as usize,
                    );
                    self.editor.jump(at);
                } else if let Some(at) = keep {
                    self.editor.jump(at);
                }
                self.note.clear();
            }
            (Pending::Read { .. }, TextReply::Read(Err(why))) => {
                ctx.session.said = Some(format!("{}: {why}", self.name));
                if self.editor.line_count() <= 1 && self.editor.line(0).is_empty() {
                    self.close();
                }
            }
            (Pending::Apply { save, .. }, TextReply::Applied(Ok(changed))) => {
                let edited = self.unapplied();
                self.clean = self.editor.version();
                // The edit moved the layer's revision; that is no change
                // from elsewhere.
                self.adopt = changed > 0;
                self.looked = LOOK_EVERY;
                self.error = None;
                self.editor.set_error(None);
                if self.ask == Some(Ask::Close) {
                    self.ask = None;
                }
                self.note = match changed {
                    // Text that differs and changes nothing is comments
                    // and spacing, which a layer has no place for.
                    0 if edited => "No changes: comments are not kept".into(),
                    0 => "No changes".into(),
                    1 => "Applied: 1 spec changed".into(),
                    n => format!("Applied: {n} specs changed"),
                };
                if std::mem::take(&mut self.closing) {
                    // Typed since the question was answered: asked again.
                    if self.unapplied() {
                        self.ask = Some(Ask::Close);
                    } else {
                        ctx.session.said = Some(format!("{}: {}", self.name, self.note));
                        self.close();
                    }
                }
                if save {
                    return Outcome::Save;
                }
            }
            (Pending::Apply { live, .. }, TextReply::Applied(Err(error))) => {
                let at = (error.line > 0).then(|| {
                    Pos::new(
                        error.line as usize - 1,
                        error.column.saturating_sub(1) as usize,
                    )
                });
                if let (Some(at), false) = (at, live) {
                    self.editor.jump(at);
                    self.keys = Keys::Editor;
                }
                // The mark goes on after the jump: moving the caret is no
                // edit, so it stays.
                self.editor.set_error(at);
                self.closing = false;
                self.note.clear();
                self.error = Some(error);
            }
            _ => {}
        }
        Outcome::None
    }

    /// Once a frame while a rigging workspace draws: the app's answers,
    /// the stage's changes and live apply.
    pub fn tick(&mut self, ctx: &mut ToolContext<'_>) -> Outcome {
        self.narrow = crate::outliner::shows(ctx.session.workspace)
            && !ctx.session.undocked.contains(Panel::Outliner);
        self.undocked = ctx.session.undocked.contains(Panel::Text);
        if let Some(target) = ctx.session.text_open.take() {
            self.open(ctx, Some(target));
        }
        // In its own window, the panel takes no room from the viewport.
        ctx.session.text_dock = match self.open && !self.undocked {
            true => self.rect(ctx.view.rect).width(),
            false => 0.0,
        };
        let mut outcome = Outcome::None;
        if let Some(pending) = self.pending.clone() {
            if let Some(reply) = ctx.session.text_reply.take() {
                self.pending = None;
                outcome = self.answered(ctx, pending, reply);
            }
        }
        if self.pending.is_none() && ctx.session.text_request.is_none() {
            if let Some((request, pending)) = self.queued.take() {
                self.request(ctx.session, request, pending);
            }
        }
        if !self.open || self.pending.is_some() {
            return outcome;
        }
        if self.editor.error().is_none() && self.error.as_ref().is_some_and(|e| e.line > 0) {
            // The text was edited since: the mark is gone, and so is the
            // message about it.
            self.error = None;
        }
        self.looked += 1;
        if self.looked >= LOOK_EVERY {
            self.looked = 0;
            self.look(ctx);
        }
        if self.pending.is_none() {
            self.follow(ctx);
        }
        if self.live && self.writable && !self.gone && self.unapplied() && self.pending.is_none() {
            let (version, now) = (self.editor.version(), self.now());
            if self.typed.0 != version {
                self.typed = (version, now);
            } else if now - self.typed.1 >= LIVE_DELAY && self.tried != version {
                self.apply(ctx.session, false, true);
            }
        }
        outcome
    }

    /// Goes to the selection: when its lead changes, the caret goes to the
    /// spec that defines or overs it in the layer on show. A layer with no
    /// spec for it gives way to the strongest layer that has one, unless
    /// the text here has unapplied edits.
    fn follow(&mut self, ctx: &mut ToolContext<'_>) {
        let lead = ctx.session.selection.lead();
        if lead == self.followed {
            return;
        }
        self.followed = lead;
        let (Some(prim), Some(layer)) = (lead, self.layer.clone()) else {
            return;
        };
        let Ok(path) = ctx.scene.path_text(prim) else {
            return;
        };
        // The prim's specs, strongest first: every spec has a specifier,
        // `def` or `over`, so that key lists them all in order. Through a
        // reference or a payload a layer holds it at a path of its own.
        let mut specs: Vec<(String, String)> = Vec::new();
        let opinions = ctx.scene.opinion_stacks(prim);
        for opinion in opinions.into_iter().filter(|o| o.key == "specifier") {
            let spec = prim_part(&opinion.spec_path);
            if !opinion.layer_identifier.is_empty()
                && !spec.is_empty()
                && !specs.iter().any(|(l, _)| *l == opinion.layer_identifier)
            {
                specs.push((opinion.layer_identifier, spec));
            }
        }
        let here = specs
            .iter()
            .find(|(l, _)| *l == layer)
            .map_or(path.clone(), |(_, s)| without_variants(s));
        let lines = (0..self.editor.line_count()).map(|i| self.editor.line(i));
        if let Some((line, column)) = ovrig_overlay::usda::locate_prim(lines, &here) {
            self.editor.jump(Pos::new(line, column));
            return;
        }
        let elsewhere = specs.iter().find_map(|(id, spec)| {
            let layer = self.layers.iter().find(|l| l.identifier == *id)?;
            Some((layer.clone(), spec.clone()))
        });
        match elsewhere {
            Some(_) if self.unapplied() => {
                ctx.session.said = Some(format!(
                    "{} has no spec for {path}; apply or revert to go to the layer that does",
                    self.name
                ));
            }
            Some((layer, spec)) => self.show(ctx.session, &layer, Some(spec)),
            None => {
                ctx.session.said = Some(format!("No layer has a spec for {path}"));
            }
        }
    }

    /// Reads which layers there are and whether this one changed.
    fn look(&mut self, ctx: &mut ToolContext<'_>) {
        let layers = ctx.scene.text_layers();
        if layers.is_empty() {
            return;
        }
        self.layers = layers;
        let Some(id) = self.layer.clone() else {
            return;
        };
        let Some(layer) = self.layers.iter().find(|l| l.identifier == id).cloned() else {
            // Another stage is on show, or an undo took the layer out of
            // this one. Text that was never applied is only here, so it
            // stays to be copied or for the layer to come back to.
            if !self.unapplied() {
                self.close();
            } else if !self.gone {
                self.gone = true;
                self.ask = None;
                self.error = None;
                ctx.session.said = Some(self.gone_note());
            }
            return;
        };
        self.gone = false;
        self.writable = layer.writable;
        self.editor.read_only = !layer.writable;
        if std::mem::take(&mut self.adopt) {
            self.base = layer.revision;
        } else if layer.revision != self.base {
            self.base = layer.revision;
            if self.unapplied() {
                self.ask = Some(Ask::Conflict);
            } else {
                self.read(ctx.session, &id, None, true);
            }
        }
    }

    /// Draws the panel, its grip across the top, claims its place in the
    /// viewport and says it is docked there, unless it is in a window of
    /// its own.
    pub fn draw(
        &mut self,
        list: &mut DrawList,
        pane: Rect,
        claims: &mut Vec<Rect>,
        undocked: &mut Undocked,
    ) {
        if !self.open || self.undocked {
            return;
        }
        self.grip_hot = undocked.hot == Some(Panel::Text);
        let layout = self.layout(pane);
        let place = self.rect(pane);
        claims.push(place);
        undocked.show_docked(Panel::Text, place, place);
        self.draw_panel(list, &layout);
    }

    /// Draws the panel over the whole of its own window.
    pub fn draw_window(&mut self, list: &mut DrawList, rect: Rect) {
        if !self.open || !self.undocked {
            return;
        }
        let layout = self.layout(rect);
        self.draw_panel(list, &layout);
    }

    /// The panel's window got or lost the keyboard: the caret shows which.
    pub fn window_focus(&mut self, focused: bool) {
        if focused {
            if self.keys == Keys::None {
                self.keys = self.kept_keys;
            }
        } else if self.keys != Keys::None {
            self.kept_keys = self.keys;
            self.keys = Keys::None;
            self.picker = false;
        }
    }

    /// A key in the panel's own window, which takes every key: one there
    /// is the editor's even when nothing on the panel was tapped.
    pub fn window_key(&mut self, ctx: &mut ToolContext<'_>, chord: &KeyChord) {
        if self.keys == Keys::None {
            self.keys = self.kept_keys;
        }
        self.key(ctx, chord);
    }

    /// What the keyboard typed in the panel's own window.
    pub fn window_text(&mut self, ctx: &mut ToolContext<'_>, input: &TextInput) {
        if self.keys == Keys::None {
            self.keys = self.kept_keys;
        }
        self.text(ctx, input);
    }

    fn draw_panel(&mut self, list: &mut DrawList, layout: &Layout) {
        let layout = *layout;
        list.rect(layout.panel, 0.0, BACK, theme::LINE, LAYER);
        if let Some(strip) = layout.grip {
            let look = grip::Look {
                title: Panel::Text.title(),
                hot: self.grip_hot,
                lift: 0.0,
            };
            grip::draw(list, strip, 0.0, &look, LAYER + 1);
        }
        let code = self.code_layout(&layout);
        let loading = matches!(self.pending, Some(Pending::Read { .. }));
        self.editor
            .draw(list, &code, LAYER + 1, self.keys == Keys::Editor);

        // The layer picker: the name, what the layer is, and the mark of
        // unapplied changes.
        list.rect(layout.picker, 6.0, BOX, theme::NONE, LAYER + 5);
        let current = self
            .layers
            .iter()
            .find(|l| Some(&l.identifier) == self.layer.as_ref());
        let mut x = layout.picker.min.x + 12.0;
        let mid = layout.picker.min.y + (BUTTON - 14.0) / 2.0 - 1.0;
        if self.unapplied() {
            list.disc(
                Vec2::new(x + 4.0, layout.picker.min.y + BUTTON / 2.0),
                4.0,
                theme::ACTIVE,
                LAYER + 6,
            );
            x += 16.0;
        }
        let mut detail = String::new();
        let mut say = |what: &str| {
            if !detail.is_empty() {
                detail.push_str(", ");
            }
            detail.push_str(what);
        };
        if loading {
            say("reading\u{2026}");
        }
        if matches!(self.pending, Some(Pending::Apply { .. })) {
            say("applying\u{2026}");
        }
        if self.unapplied() {
            say("unapplied");
        }
        if self.gone {
            say("no longer used by the stage");
        }
        if let Some(layer) = current {
            if layer.edit_target {
                say("edit target");
            }
            if !layer.writable {
                say("read-only");
            } else if layer.dirty {
                say("unsaved");
            }
            if !layer.local {
                say("referenced");
            }
        }
        // What came of an apply is said beside Live, or here when a narrow
        // panel has no place for it there.
        let beside = layout.panel.max.x - PAD - layout.live.max.x - 12.0;
        if beside < NOTE_ROOM && !self.note.is_empty() && !self.unapplied() {
            detail = self.note.clone();
        }
        let arrow = "\u{25be}";
        let detail = font::fit(&detail, layout.picker.width() * 0.7, 12.0);
        let detail_width = font::width(&detail, 12.0);
        let room = layout.picker.max.x - 34.0 - detail_width - 12.0 - x;
        let name = font::fit(&self.name, room.max(40.0), 14.0);
        list.text(Vec2::new(x, mid), 14.0, theme::TEXT, &name, LAYER + 6);
        list.text(
            Vec2::new(layout.picker.max.x - 30.0 - detail_width, mid + 1.0),
            12.0,
            DIM,
            &detail,
            LAYER + 6,
        );
        list.text(
            Vec2::new(layout.picker.max.x - 20.0, mid),
            14.0,
            DIM,
            arrow,
            LAYER + 6,
        );
        button(list, layout.close, "Close", false, true);
        let can = self.writable && !self.gone && self.pending.is_none();
        button(list, layout.apply, "Apply", self.unapplied() && can, can);
        button(
            list,
            layout.revert,
            "Revert",
            false,
            self.unapplied() && !self.gone,
        );
        button(list, layout.find, "Find", self.find.is_some(), true);
        button(list, layout.save, "Save", false, can);
        let live = if self.live { "Live: on" } else { "Live: off" };
        button(list, layout.live, live, self.live, self.writable);
        if !self.note.is_empty() && beside >= NOTE_ROOM {
            let at = Vec2::new(
                layout.live.max.x + 12.0,
                layout.live.min.y + (BUTTON - 12.0) / 2.0,
            );
            let room = layout.panel.max.x - PAD - at.x;
            // Two lines where one is too short for it.
            let lines = wrap(&self.note, room, 12.0);
            let up = if lines.len() > 1 { 8.0 } else { 0.0 };
            for (n, line) in lines.iter().take(2).enumerate() {
                let at = Vec2::new(at.x, at.y - up + 16.0 * n as f32);
                let line = font::fit(line, room, 12.0);
                list.text(at, 12.0, DIM, &line, LAYER + 6);
            }
        }

        if let (Some(bar), Some(find)) = (layout.find_bar, self.find.clone()) {
            let query = find.text();
            list.rect(bar, 0.0, BACK, theme::LINE, LAYER + 5);
            let (field, previous, next) = Self::find_parts(bar);
            let focused = self.keys == Keys::Find;
            let text_at = Vec2::new(field.min.x + 8.0, field.min.y + (BUTTON - 13.0) / 2.0 - 1.0);
            if focused {
                // The box is the field's own; the bar has no room for the
                // label a field draws above it.
                let top = field.min.y + (BUTTON - FIELD_ROW) / 2.0;
                let place = Rect::from_xywh(field.min.x, top, field.width(), FIELD_ROW);
                let layout = TextFieldLayout {
                    panel: place,
                    field: place,
                    suggestions: Vec::new(),
                };
                find.draw(list, &layout, LAYER + 6);
            } else {
                list.rect(field, 4.0, BOX, theme::LINE, LAYER + 6);
                let shown = font::fit(query, field.width() - 24.0, 13.0);
                list.text(text_at, 13.0, theme::TEXT, &shown, LAYER + 7);
            }
            if query.is_empty() {
                list.text(text_at, 13.0, FAINT, "Find", LAYER + 7);
            }
            let (current, total) = self.editor.find_count();
            self.found = (current, total);
            let count = match (query.is_empty(), total) {
                (true, _) => String::new(),
                (false, 0) => "No match".to_string(),
                (false, _) => format!("{current} of {total}"),
            };
            let colour = if total == 0 { WRONG } else { DIM };
            list.text(
                Vec2::new(field.max.x + 12.0, text_at.y + 1.0),
                12.0,
                colour,
                &count,
                LAYER + 7,
            );
            button(list, previous, "Prev", false, total > 0);
            button(list, next, "Next", false, total > 0);
        }

        if let Some(bar) = layout.message {
            let line = if self.ask.is_some() {
                theme::ACTIVE
            } else {
                WRONG
            };
            list.rect(bar, 0.0, Rgba::new(0.11, 0.12, 0.14, 1.0), line, LAYER + 5);
            let rects = self.answer_rects(bar);
            let text = match (self.ask, &self.error) {
                (Some(Ask::Conflict), _) => "The layer changed on the stage too".to_string(),
                (Some(Ask::Close), _) => "The text has unapplied changes".to_string(),
                (None, Some(error)) if error.line > 0 => {
                    format!(
                        "Line {}, column {}: {}",
                        error.line, error.column, error.message
                    )
                }
                (None, Some(error)) => error.message.clone(),
                (None, None) => String::new(),
            };
            let room = rects.first().map_or(bar.max.x, |r| r.min.x) - bar.min.x - 2.0 * PAD - 6.0;
            let colour = if self.ask.is_some() {
                theme::TEXT
            } else {
                WRONG
            };
            let text = font::fit(&text, room, 13.0);
            let at = Vec2::new(bar.min.x + PAD + 6.0, bar.min.y + (BAR - 13.0) / 2.0 - 1.0);
            list.text(at, 13.0, colour, &text, LAYER + 6);
            for (i, rect) in rects.iter().enumerate() {
                button(list, *rect, self.answers()[i], i == 0, true);
            }
        }

        if self.picker {
            let rows = self.picker_rows(&layout);
            if let Some(all) = self.picker_list(&layout) {
                let fill = Rgba::new(0.12, 0.13, 0.15, 1.0);
                list.rect(all, 6.0, fill, theme::LINE, LAYER + 8);
                if let Some(thumb) = thumb(all, self.layers.len(), rows.len(), self.pick_top) {
                    list.rect(thumb, 1.5, DIM, theme::NONE, LAYER + 10);
                }
            }
            for (rect, layer) in rows.iter().zip(&self.layers[self.pick_top..]) {
                let here = Some(&layer.identifier) == self.layer.as_ref();
                let colour = if here { theme::ACTIVE } else { theme::TEXT };
                let y = rect.min.y + (PICK_ROW - 14.0) / 2.0 - 1.0;
                let what = match (layer.session, layer.local, layer.writable) {
                    (true, _, _) => "session",
                    (_, _, false) => "read-only",
                    (_, false, _) => "referenced",
                    _ if layer.edit_target => "edit target",
                    _ => "",
                };
                let what_width = font::width(what, 12.0);
                let name = font::fit(&layer.name, rect.width() - 36.0 - what_width, 14.0);
                list.text(
                    Vec2::new(rect.min.x + 12.0, y),
                    14.0,
                    colour,
                    &name,
                    LAYER + 9,
                );
                list.text(
                    Vec2::new(rect.max.x - 12.0 - what_width, y + 1.0),
                    12.0,
                    DIM,
                    what,
                    LAYER + 9,
                );
            }
        }
    }

    /// Where something on the panel is, by name, for a script to tap:
    /// `text:apply`, `text:layer:rig.usda`, `text:line:12`.
    pub fn target(&mut self, pane: Rect, what: &str) -> Option<Vec2> {
        let what = what.strip_prefix("text:")?;
        if !self.open {
            return None;
        }
        let layout = self.layout(pane);
        let middle = |r: Rect| Vec2::new((r.min.x + r.max.x) / 2.0, (r.min.y + r.max.y) / 2.0);
        if let Some(name) = what.strip_prefix("layer:") {
            let index = self.layers.iter().position(|l| l.name == name)?;
            // Scrolled into view first, as a hand would.
            if index < self.pick_top || index >= self.pick_top + Self::picker_room(&layout) {
                self.pick_from(&layout, index as i64);
            }
            let row = index - self.pick_top;
            return self.picker_rows(&layout).get(row).map(|r| middle(*r));
        }
        if let Some(line) = what.strip_prefix("line:") {
            let line = line.parse::<usize>().ok()?.checked_sub(1)?;
            let code = self.code_layout(&layout);
            let end = Pos::new(line, self.editor.line(line).len());
            self.editor.jump(end);
            let top = self.editor.top();
            let y = code.text.min.y
                + (line.saturating_sub(top) as f32 + 0.5) * ovrig_overlay::code::ROW;
            let x = self
                .editor
                .place(&code, end)
                .x
                .clamp(code.text.min.x + 2.0, code.text.max.x - 4.0);
            return Some(Vec2::new(x, y));
        }
        let find = layout.find_bar.map(Self::find_parts);
        let answer = |label: &str| {
            let index = self.answers().iter().position(|a| *a == label)?;
            self.answer_rects(layout.message?).get(index).copied()
        };
        let rect = match what {
            "apply" => layout.apply,
            "revert" => layout.revert,
            "find" => layout.find,
            "save" => layout.save,
            "live" => layout.live,
            "close" => layout.close,
            "grip" => layout.grip?,
            "layer" => layout.picker,
            "query" => find?.0,
            "previous" => find?.1,
            "next" => find?.2,
            "keep" => answer("Keep mine")?,
            "take" => answer("Take stage")?,
            "discard" => answer("Discard")?,
            "keep_editing" => answer("Keep editing")?,
            "apply_and_close" => answer("Apply")?,
            _ => return None,
        };
        Some(middle(rect))
    }

    /// The panel's state in `key=value` words, for a script's checks.
    pub fn describe(&self) -> String {
        if !self.open {
            return "editor=closed".into();
        }
        let state = match &self.pending {
            Some(Pending::Read { .. }) => "reading",
            Some(Pending::Apply { .. }) => "applying",
            None => "open",
        };
        let caret = self.editor.caret();
        let keys = match self.keys {
            Keys::None => "none",
            Keys::Editor => "editor",
            Keys::Find => "find",
        };
        let error = match &self.error {
            Some(error) => format!("{}:{}", error.line, error.column),
            None => "none".into(),
        };
        let ask = match self.ask {
            Some(Ask::Conflict) => "conflict",
            Some(Ask::Close) => "close",
            None => "none",
        };
        let found = match &self.find {
            Some(_) => format!("{}/{}", self.found.0, self.found.1),
            None => "off".into(),
        };
        let line: String = self
            .editor
            .line(caret.line)
            .trim()
            .chars()
            .take(60)
            .map(|c| if c.is_whitespace() { '_' } else { c })
            .collect();
        format!(
            "editor={state} layer={} unapplied={} readonly={} lines={} caret={}:{} keys={keys} error={error} ask={ask} found={found} live={} window={} note={} line={line}",
            self.name.replace(' ', "_"),
            u8::from(self.unapplied()),
            u8::from(!self.writable),
            self.editor.line_count(),
            caret.line + 1,
            caret.col + 1,
            if self.live { "on" } else { "off" },
            if self.undocked { "on" } else { "off" },
            self.note.replace(' ', "_"),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ovrig_core::{Command, Transaction};
    use ovrig_scene::{NullScene, Scene};
    use ovrig_types::{Modifiers, PathId, PointerDevice, TimeRange};
    use ovrig_viewport::ViewState;

    const TX: &str = "/Rig/Arm_L/hand_ctl.avars:tx";

    fn pane() -> Rect {
        Rect::from_xywh(0.0, 0.0, 1600.0, 804.0)
    }

    /// The panel over the stand-in scene, with the part of the app that
    /// answers a text request after each frame.
    struct Bench {
        panel: TextPanel,
        scene: NullScene,
        session: Session,
        view: ViewState,
        tx: PathId,
        saves: usize,
    }

    impl Bench {
        /// A scene whose edit target, shot.usda, holds tx = 2.
        fn new() -> Bench {
            let mut scene = NullScene::new();
            let tx = scene.path_id(TX).unwrap();
            let mut session = Session::new(TimeRange::default());
            session.workspace = "rig.rig";
            let mut bench = Bench {
                panel: TextPanel::new(),
                scene,
                session,
                view: ViewState {
                    rect: pane(),
                    ..Default::default()
                },
                tx,
                saves: 0,
            };
            bench.author(2.0);
            bench
        }

        fn author(&mut self, value: f64) {
            self.scene
                .apply(&Transaction {
                    label: "Set tx".into(),
                    commands: vec![Command::SetValues {
                        attribute: self.tx,
                        time: f64::NAN,
                        values: vec![value],
                    }],
                })
                .unwrap();
        }

        fn ctx(&mut self) -> (&mut TextPanel, ToolContext<'_>) {
            (
                &mut self.panel,
                ToolContext {
                    session: &mut self.session,
                    scene: &mut self.scene,
                    view: &self.view,
                },
            )
        }

        fn frame(&mut self) {
            let (panel, mut ctx) = self.ctx();
            if panel.tick(&mut ctx) == Outcome::Save {
                self.saves += 1;
            }
            let mut list = DrawList::default();
            let mut claims = Vec::new();
            self.panel
                .draw(&mut list, pane(), &mut claims, &mut self.session.undocked);
            ovrig_scene::answer_text_here(&mut self.scene, &mut self.session);
        }

        fn frames(&mut self, count: usize) {
            for _ in 0..count {
                self.frame();
            }
        }

        fn open(&mut self) {
            let (panel, mut ctx) = self.ctx();
            panel.open(&mut ctx, None);
            self.frames(3);
        }

        fn key(&mut self, name: &str, ctrl: bool) {
            let chord = KeyChord {
                ctrl,
                ..KeyChord::plain(name)
            };
            let (panel, mut ctx) = self.ctx();
            panel.key(&mut ctx, &chord);
        }

        fn typed(&mut self, text: &str) {
            let (panel, mut ctx) = self.ctx();
            panel.text(&mut ctx, &TextInput::Insert(text.into()));
        }

        fn tap(&mut self, at: Vec2) -> bool {
            let tap = Gesture::Tap {
                device: PointerDevice::Pen,
                position: at,
                modifiers: Modifiers::default(),
            };
            let (panel, mut ctx) = self.ctx();
            panel.gesture(&mut ctx, &tap, false)
        }

        fn tap_on(&mut self, what: &str) {
            let at = self
                .panel
                .target(pane(), what)
                .unwrap_or_else(|| panic!("no {what}"));
            assert!(self.tap(at), "{what} takes its tap");
        }

        /// Selects the first match of `find` and types `with` over it.
        fn replace(&mut self, find: &str, with: &str) {
            self.key("f", true);
            self.typed(find);
            self.key("enter", false);
            self.key("escape", false);
            self.typed(with);
        }

        fn value(&mut self) -> f64 {
            self.scene.attribute_value(self.tx).unwrap()[0]
        }

        fn has(&self, words: &str) -> bool {
            let line = self.panel.describe();
            words
                .split_whitespace()
                .all(|w| line.split(' ').any(|have| have == w))
        }
    }

    #[test]
    fn it_opens_on_the_edit_target_with_the_keyboard_and_beside_the_stage() {
        let mut bench = Bench::new();
        assert!(bench.has("editor=closed"));
        bench.open();
        assert!(
            bench.has("editor=open layer=shot.usda unapplied=0 readonly=0 keys=editor"),
            "{}",
            bench.panel.describe()
        );
        assert!(bench.panel.editor.text().contains("double avars:tx = 2"));
        let rect = bench.panel.rect(pane());
        assert!(rect.width() >= 520.0 && rect.max.x < pane().max.x - 700.0);
        let mut claims = Vec::new();
        bench.panel.draw(
            &mut DrawList::default(),
            pane(),
            &mut claims,
            &mut bench.session.undocked,
        );
        assert_eq!(claims, vec![rect], "the viewport's own HUDs step aside");
        // Docked, it says where it is and where its grip is, across its
        // top; no button undocks it.
        let docked = bench.session.undocked.grip_at(
            Vec2::new(rect.min.x + 100.0, rect.min.y + 10.0),
            grip::HEIGHT,
        );
        assert_eq!(
            docked.map(|d| (d.panel, d.place)),
            Some((Panel::Text, rect))
        );
        assert!(bench.panel.target(pane(), "text:undock").is_none());
        let at = bench.panel.target(pane(), "text:grip").unwrap();
        assert!(at.y < rect.min.y + grip::HEIGHT);
        assert!(
            bench.panel.target(pane(), "text:apply").unwrap().y > rect.min.y + grip::HEIGHT,
            "the toolbar is under the grip"
        );
    }

    #[test]
    fn text_whose_layer_leaves_the_stage_is_kept_until_it_is_discarded() {
        let mut bench = Bench::new();
        bench.open();
        bench.replace("avars:tx = 2", "avars:tx = 7");
        assert!(bench.panel.unapplied());
        // The stage goes on without the layer, as after the undo of the
        // reference that brought it.
        bench.panel.layer = Some("gone.usda".into());
        bench.panel.name = "gone.usda".into();
        bench.frames(LOOK_EVERY as usize + 2);
        assert!(bench.panel.is_open() && bench.panel.gone);
        assert!(bench.panel.editor.text().contains("avars:tx = 7"));
        let said = bench.session.said.take().unwrap_or_default();
        assert!(said.contains("no longer uses gone.usda"), "{said}");
        // Apply says why it cannot, and Close asks.
        bench.key("s", true);
        assert!(bench.panel.unapplied() && bench.panel.is_open());
        bench.tap_on("text:close");
        assert_eq!(bench.panel.answers(), ["Keep editing", "Discard"]);
        bench.tap_on("text:keep_editing");
        assert!(bench.panel.is_open() && bench.panel.unapplied());
        // The layer comes back with a redo: the text can be applied again.
        bench.panel.layer = Some("shot.usda".into());
        bench.frames(LOOK_EVERY as usize + 2);
        assert!(!bench.panel.gone);
        bench.panel.layer = Some("gone.usda".into());
        bench.frames(LOOK_EVERY as usize + 2);
        bench.tap_on("text:close");
        bench.tap_on("text:discard");
        assert!(!bench.panel.is_open());
        // With nothing typed it closes by itself, as before.
        bench.open();
        bench.panel.layer = Some("gone.usda".into());
        bench.frames(LOOK_EVERY as usize + 2);
        assert!(!bench.panel.is_open());
    }

    #[test]
    fn the_find_field_edits_like_any_other_and_ctrl_a_takes_all_of_it() {
        let mut bench = Bench::new();
        bench.open();
        bench.key("f", true);
        bench.typed("avrs");
        bench.key("left", false);
        bench.key("left", false);
        bench.typed("a");
        let find = |bench: &Bench| bench.panel.find.as_ref().unwrap().text().to_string();
        assert_eq!(find(&bench), "avars");
        bench.key("home", false);
        bench.key("delete", false);
        assert_eq!(find(&bench), "vars");
        bench.key("a", true);
        bench.typed("Rig");
        assert_eq!(find(&bench), "Rig", "typed over all of it");
        bench.key("a", true);
        bench.key("backspace", false);
        assert_eq!(find(&bench), "");
    }

    #[test]
    fn docked_in_a_small_window_it_stops_at_the_outliner() {
        let mut bench = Bench::new();
        bench.open();
        for workspace in ["rig.prim_layer", "rig.graph"] {
            bench.session.workspace = workspace;
            bench.frame();
            for (width, height) in [
                (760.0, 410.0),
                (900.0, 560.0),
                (1100.0, 700.0),
                (1600.0, 804.0),
            ] {
                let pane = Rect::from_xywh(0.0, 0.0, width, height);
                let rect = bench.panel.rect(pane);
                let limit = crate::outliner::beside(pane).max.x;
                assert!(rect.max.x <= limit + 0.5, "{width}: {rect:?} over {limit}");
                // Its buttons' words read whole there.
                let layout = bench.panel.layout(pane);
                let buttons = [
                    layout.apply,
                    layout.revert,
                    layout.find,
                    layout.save,
                    layout.live,
                ];
                for (rect, (word, _)) in buttons.iter().zip(BUTTONS) {
                    let room = rect.width() - 2.0 * WORD_PAD + 0.1;
                    assert_eq!(font::fit(word, room, 13.0), word, "{width}");
                    assert!(rect.max.x <= layout.panel.max.x - PAD + 0.1, "{width}");
                }
            }
        }
    }

    #[test]
    fn apply_changes_the_stage_as_one_undo_step_and_the_scenes_undo_refreshes_the_text() {
        let mut bench = Bench::new();
        bench.open();
        let steps = bench.session.history.undo_depth();
        bench.replace("= 2", "= 42");
        assert!(bench.has("unapplied=1 keys=editor found=off"));
        assert_eq!(bench.value(), 2.0, "typing does not touch the stage");
        bench.key("enter", true);
        bench.frames(2);
        assert!(
            bench.has("unapplied=0 error=none note=Applied:_1_spec_changed"),
            "{}",
            bench.panel.describe()
        );
        assert_eq!(bench.value(), 42.0);
        assert_eq!(bench.session.history.undo_depth(), steps + 1);
        bench.key("enter", true);
        bench.frames(2);
        assert_eq!(
            bench.session.history.undo_depth(),
            steps + 1,
            "the same text again is no step"
        );

        // The scene's undo, as Ctrl+Z in the viewport makes it.
        bench.scene.undo().unwrap();
        assert_eq!(bench.value(), 2.0);
        bench.frames(LOOK_EVERY as usize + 3);
        assert!(bench.has("unapplied=0 ask=none"));
        assert!(bench.panel.editor.text().contains("avars:tx = 2\n"));
    }

    #[test]
    fn the_editors_undo_is_its_own() {
        let mut bench = Bench::new();
        bench.open();
        bench.replace("= 2", "= 7");
        bench.key("z", true);
        assert!(bench.has("unapplied=0"), "{}", bench.panel.describe());
        assert_eq!(bench.value(), 2.0);
        assert!(bench.scene.undo().is_ok(), "the scene kept its own step");
    }

    #[test]
    fn text_that_does_not_parse_changes_nothing_and_the_caret_goes_to_the_place() {
        let mut bench = Bench::new();
        bench.open();
        let steps = bench.session.history.undo_depth();
        bench.replace("double", "= = oops");
        bench.key("home", true);
        bench.key("enter", true);
        bench.frames(2);
        assert!(
            bench.has("unapplied=1 error=5:5 caret=5:5 keys=editor"),
            "{}",
            bench.panel.describe()
        );
        assert_eq!(bench.value(), 2.0);
        assert_eq!(bench.session.history.undo_depth(), steps);
        assert!(bench.panel.editor.error().is_some());
        // An edit clears the mark and the message.
        bench.typed("x");
        bench.frame();
        assert!(bench.has("error=none"));
    }

    #[test]
    fn a_change_on_the_stage_under_edited_text_asks_which_to_keep() {
        let mut bench = Bench::new();
        bench.open();
        bench.replace("= 2", "= 5");
        bench.author(9.0);
        bench.frames(LOOK_EVERY as usize + 2);
        assert!(
            bench.has("ask=conflict unapplied=1"),
            "{}",
            bench.panel.describe()
        );
        bench.tap_on("text:keep");
        bench.frames(LOOK_EVERY as usize + 2);
        assert!(bench.has("ask=none unapplied=1"));
        assert!(bench.panel.editor.text().contains("= 5"));

        bench.author(11.0);
        bench.frames(LOOK_EVERY as usize + 2);
        assert!(bench.has("ask=conflict"));
        bench.tap_on("text:take");
        bench.frames(3);
        assert!(
            bench.has("ask=none unapplied=0"),
            "{}",
            bench.panel.describe()
        );
        assert!(bench.panel.editor.text().contains("= 11"));
    }

    #[test]
    fn escape_closes_find_first_and_asks_before_it_drops_unapplied_text() {
        let mut bench = Bench::new();
        bench.open();
        bench.key("f", true);
        bench.typed("tx");
        bench.frame();
        assert!(
            bench.has("keys=find found=0/1"),
            "{}",
            bench.panel.describe()
        );
        bench.key("enter", false);
        bench.frame();
        assert!(bench.has("found=1/1"));
        bench.key("escape", false);
        assert!(bench.has("editor=open found=off keys=editor"));
        bench.typed("zz");
        bench.key("escape", false);
        assert!(bench.has("editor=open ask=close"));
        bench.key("escape", false);
        assert!(
            bench.has("editor=open ask=none unapplied=1"),
            "Escape again keeps editing"
        );
        bench.key("escape", false);
        bench.tap_on("text:discard");
        assert!(bench.has("editor=closed"));
        bench.open();
        bench.key("escape", false);
        assert!(
            bench.has("editor=closed"),
            "with nothing unapplied it closes"
        );
    }

    #[test]
    fn a_tap_on_the_viewport_takes_the_keyboard_and_leaves_the_panel_open() {
        let mut bench = Bench::new();
        bench.open();
        assert!(bench.panel.has_keys());
        assert!(
            !bench.tap(Vec2::new(1200.0, 400.0)),
            "the tap is the viewport's"
        );
        assert!(bench.panel.is_open() && !bench.panel.has_keys());
        bench.tap_on("text:line:5");
        assert!(
            bench.has("keys=editor caret=5:24"),
            "{}",
            bench.panel.describe()
        );
    }

    #[test]
    fn apply_from_the_close_question_closes_and_an_error_keeps_the_panel_open() {
        let mut bench = Bench::new();
        bench.open();
        bench.replace("= 2", "= 4.5");
        bench.tap_on("text:close");
        bench.tap_on("text:apply_and_close");
        bench.frames(3);
        assert!(!bench.panel.is_open(), "applied, then closed");
        assert_eq!(bench.value(), 4.5);
        let said = bench.session.said.clone().unwrap_or_default();
        assert!(said.contains("Applied: 1 spec changed"), "{said}");

        bench.open();
        bench.replace("= 4.5", "= {");
        bench.tap_on("text:close");
        bench.tap_on("text:apply_and_close");
        bench.frames(3);
        assert!(bench.panel.is_open(), "the text did not go on");
        assert!(bench.panel.unapplied());
    }

    #[test]
    fn a_picker_with_more_layers_than_room_scrolls_and_keeps_the_wheel() {
        let mut bench = Bench::new();
        bench.open();
        let one = bench.panel.layers[0].clone();
        bench.panel.layers = (0..40)
            .map(|i| TextLayer {
                identifier: format!("{i}.usda"),
                name: format!("{i}.usda"),
                ..one.clone()
            })
            .collect();
        bench.panel.picker = true;
        let layout = bench.panel.layout(pane());
        let room = TextPanel::picker_room(&layout);
        assert!(room < 40);
        let at = bench.panel.picker_list(&layout).unwrap();
        let wheel = Gesture::Scroll {
            position: Vec2::new(at.min.x + 20.0, at.min.y + 60.0),
            lines: -100.0,
        };
        let (panel, mut ctx) = bench.ctx();
        assert!(panel.gesture(&mut ctx, &wheel, false));
        assert_eq!(panel.pick_top, 40 - room);
        let last = Vec2::new(at.min.x + 20.0, at.max.y - 4.0);
        assert_eq!(panel.hit(pane(), last), Some(Hit::Pick(39)));
    }

    #[test]
    fn save_applies_first_and_then_asks_for_the_files_save() {
        let mut bench = Bench::new();
        bench.open();
        bench.replace("= 2", "= 3");
        bench.key("s", true);
        bench.frames(3);
        assert_eq!((bench.value(), bench.saves), (3.0, 1));
        bench.key("s", true);
        bench.frames(2);
        assert_eq!(bench.saves, 2, "with nothing to apply it saves at once");
    }

    #[test]
    fn the_picker_changes_the_layer_and_another_tools_spec_is_shown() {
        let mut bench = Bench::new();
        bench.open();
        bench.tap_on("text:layer");
        bench.tap_on("text:layer:rig.usda");
        bench.frames(3);
        assert!(
            bench.has("layer=rig.usda unapplied=0"),
            "{}",
            bench.panel.describe()
        );
        bench.session.text_open = Some(TextOpen {
            layer: "shot.usda".into(),
            spec: TX.into(),
        });
        bench.frames(3);
        assert!(
            bench.has("layer=shot.usda caret=5:5 line=double_avars:tx_=_2"),
            "{}",
            bench.panel.describe()
        );
        bench.typed("x");
        bench.tap_on("text:layer");
        bench.tap_on("text:layer:rig.usda");
        assert!(
            bench.has("layer=shot.usda"),
            "unapplied text is not dropped"
        );
        assert!(bench.session.said.is_some());
    }

    #[test]
    fn live_apply_waits_for_a_pause_and_marks_an_error_without_moving_the_caret() {
        let mut bench = Bench::new();
        bench.open();
        bench.tap_on("text:live");
        bench.replace("= 2", "= 6");
        bench.frames(3);
        assert_eq!(bench.value(), 2.0, "not while typing");
        std::thread::sleep(std::time::Duration::from_millis(700));
        bench.frames(3);
        assert_eq!(bench.value(), 6.0);
        bench.key("home", false);
        bench.typed("!");
        let caret = bench.panel.editor.caret();
        bench.frame();
        std::thread::sleep(std::time::Duration::from_millis(700));
        bench.frames(3);
        assert!(bench.panel.error.is_some());
        assert_eq!(bench.panel.editor.caret(), caret);
        assert_eq!(bench.value(), 6.0);
    }
}
