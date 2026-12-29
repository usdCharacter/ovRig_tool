//! What a pointer does on a text field, and the clipboard.
//!
//! Every field is an [`ovrig_overlay::TextField`] a tool draws, and edits to
//! it are [`TextInput`]s that go to the tool as what the keyboard types does.
//! So this is all there is of pointers for any of them, in the viewport, on
//! the timeline and in a panel's own window: a press puts the caret, a drag
//! selects, two taps take a word and three everything, the X clears and
//! leaves the keyboard in the field, and a right click or a long press opens
//! a menu of what else there is. The tools hear of none of it but the edits.

use crate::panels::PanelInput;
use crate::App;
use ovrig_core::{Panel, Session};
use ovrig_input::{Gesture, TextInput};
use ovrig_overlay::{FieldPart, Icon, MarkingMenu, MenuItem, TextField};
use ovrig_timeline::Timeline;
use ovrig_types::{PointerDevice, PointerPhase, PointerSample, Rect, Result, Vec2};
use ovrig_workspace::Host;

/// How long after a tap another is the second of two, and how far off.
const AGAIN_TIME: f64 = 0.45;
const AGAIN_FAR: f32 = 8.0;
/// The wheel of a field's menu, and the room round it for its labels.
const WHEEL: f32 = 86.0;
const LABELS: Vec2 = Vec2::new(64.0, 44.0);
/// How far a finger moves on before letting go picks from a menu that did
/// not open under it.
const STILL: f32 = 12.0;

/// The hands on the text fields of all windows.
#[derive(Clone, Debug, Default)]
pub(crate) struct FieldHands {
    /// The contact on a field's X or its toggle, which of them, and the
    /// window.
    pressing: Option<(Option<Panel>, (PointerDevice, u32), FieldPart)>,
    /// The device that selects by a drag, unless the drag began on a word
    /// the press took, which stays.
    selecting: Option<(Option<Panel>, PointerDevice, bool)>,
    /// The last press that placed the caret: when, where, and how many there
    /// were at once.
    taps: Option<(f64, Vec2, u32)>,
    /// Where a menu was asked for that opened elsewhere, to have room, and
    /// where it opened.
    aside: Option<(Vec2, Vec2)>,
    /// The menu open in the main window is a field's.
    pub(crate) menu: bool,
    /// What was last copied, where the system's clipboard is not used.
    clip: String,
}

/// A field under a pointer.
pub(crate) struct On {
    /// The tool and its field; none for the timeline's.
    whose: Option<(&'static str, usize)>,
    part: FieldPart,
    typed: bool,
}

impl App {
    /// The text field that has the keyboard, in a window.
    pub(crate) fn typed_field(&self, window: Option<Panel>) -> Option<&TextField> {
        if window.is_none() && self.timeline.text_field().is_some() {
            return self.timeline.text_field();
        }
        let fields = self.host.text_fields(&self.session, window);
        fields.into_iter().find(|f| f.typed).map(|f| f.field)
    }

    fn field_under(&self, window: Option<Panel>, at: Vec2, device: PointerDevice) -> Option<On> {
        field_at(
            &self.host,
            &self.timeline,
            &self.session,
            window,
            (at, device),
        )
    }

    /// Whether a pointer is on a text field, for the shell's cursor.
    pub fn over_text(&self) -> bool {
        let at = self.field_under(None, self.pointer_at, PointerDevice::Mouse);
        at.is_some_and(|on| matches!(on.part, FieldPart::Text(_))) && !self.viewport.menu_open()
    }

    /// An edit to the field of a window, as if it had been typed.
    fn edit_field(&mut self, window: Option<Panel>, input: TextInput) -> Result<()> {
        match window {
            None => self.text(&input).map(|_| ()),
            Some(panel) => self.panel_input(panel, PanelInput::Text(input)).map(|_| ()),
        }
    }

    /// Gives a field on show the keyboard, if it has not got it.
    fn open_field(&mut self, window: Option<Panel>, on: &On) {
        if let (false, Some((tool, at))) = (on.typed, on.whose) {
            self.host.focus_field(window, tool, at);
        }
    }

    /// A pointer sample, before anything else is made of it: a press on a
    /// field's X or its toggle is that one's until it is let go, and a mouse button down in
    /// the text puts the caret there at once. Returns whether the sample goes
    /// nowhere else.
    pub(crate) fn field_pointer(
        &mut self,
        window: Option<Panel>,
        sample: &PointerSample,
    ) -> Result<bool> {
        let (at, contact) = (sample.position, (sample.device, sample.contact));
        let pressing = self.fields.pressing;
        if let Some((_, _, part)) = pressing.filter(|(w, c, _)| (*w, *c) == (window, contact)) {
            match sample.phase {
                PointerPhase::Up => {
                    self.fields.pressing = None;
                    let on = self.field_under(window, at, sample.device);
                    if let Some(on) = on.filter(|on| on.part == part) {
                        self.open_field(window, &on);
                        let does = match part {
                            FieldPart::Case => TextInput::MatchCase,
                            _ => TextInput::Clear,
                        };
                        self.edit_field(window, does)?;
                    }
                }
                PointerPhase::Cancel => self.fields.pressing = None,
                _ => {}
            }
            return Ok(true);
        }
        let plain = !sample.buttons.secondary && !sample.buttons.tertiary && !sample.modifiers.alt;
        if sample.phase != PointerPhase::Down || !plain || self.field_menu_open(window) {
            return Ok(false);
        }
        match self.field_under(window, at, sample.device) {
            Some(On {
                part: part @ (FieldPart::Clear | FieldPart::Case),
                ..
            }) => {
                self.fields.pressing = Some((window, contact, part));
                Ok(true)
            }
            Some(On {
                part: FieldPart::Text(character),
                typed: true,
                ..
            }) if sample.device == PointerDevice::Mouse => {
                let shift = sample.modifiers.shift;
                self.tap_text(window, at, sample.time, character, shift)?;
                Ok(false)
            }
            _ => Ok(false),
        }
    }

    /// Whether a press here is a text field's to make something of, and no
    /// tool's to claim.
    pub(crate) fn field_takes(&self, sample: &PointerSample) -> bool {
        !self.viewport.menu_open()
            && self
                .field_under(None, sample.position, sample.device)
                .is_some_and(|on| on.typed || sample.buttons.secondary)
    }

    /// A tap in the text: the caret, then the word, then everything.
    fn tap_text(
        &mut self,
        window: Option<Panel>,
        at: Vec2,
        now: f64,
        character: usize,
        shift: bool,
    ) -> Result<()> {
        let count = match self.fields.taps {
            Some((then, there, count))
                if now - then <= AGAIN_TIME && at.distance(there) <= AGAIN_FAR && !shift =>
            {
                count % 3 + 1
            }
            _ => 1,
        };
        self.fields.taps = Some((now, at, count));
        let input = match count {
            1 if shift => TextInput::SelectTo(character),
            1 => TextInput::PutCaret(character),
            2 => TextInput::SelectWord(character),
            _ => TextInput::SelectAll,
        };
        self.edit_field(window, input)
    }

    /// A gesture on a text field. Returns whether it was one's.
    pub(crate) fn field_gesture(
        &mut self,
        window: Option<Panel>,
        gesture: &Gesture,
    ) -> Result<bool> {
        if let Some((there, device, keeps)) = self.fields.selecting {
            if there == window {
                match gesture {
                    Gesture::Drag { device: d, point } if *d == device => {
                        let typed = self.typed_field(window).filter(|_| !keeps);
                        let to = typed.map(|field| field.character_at(point.position.x));
                        if let Some(to) = to {
                            self.edit_field(window, TextInput::SelectTo(to))?;
                        }
                        return Ok(true);
                    }
                    Gesture::DragEnd { device: d, .. } | Gesture::DragLost { device: d, .. }
                        if *d == device =>
                    {
                        self.fields.selecting = None;
                        return Ok(true);
                    }
                    // Everyone hears of a cancel.
                    Gesture::Cancel => self.fields.selecting = None,
                    _ => {}
                }
            }
        }
        if let Gesture::MenuRelease { position } = gesture {
            // The menu stands beside what asked for it: let go where it was
            // asked for, nothing is meant yet.
            if let Some((asked, center)) = self.fields.aside.take() {
                let far = position.distance(center) > WHEEL + LABELS.y;
                return Ok(far || position.distance(asked) <= STILL);
            }
        }
        if let Gesture::MenuOpen { device, position } = gesture {
            let Some(on) = self.field_under(window, *position, *device) else {
                return Ok(false);
            };
            self.open_field(window, &on);
            self.open_field_menu(window, *position, on.part)?;
            return Ok(true);
        }
        if self.field_menu_open(window) {
            return Ok(false);
        }
        match gesture {
            Gesture::Tap {
                device,
                position,
                modifiers,
            } => match self.field_under(window, *position, *device) {
                Some(On {
                    part: FieldPart::Text(character),
                    typed: true,
                    ..
                }) => {
                    if *device != PointerDevice::Mouse {
                        let (at, now) = (*position, self.clock);
                        self.tap_text(window, at, now, character, modifiers.shift)?;
                    }
                    Ok(true)
                }
                _ => Ok(false),
            },
            Gesture::DragBegin {
                device,
                point,
                buttons,
                modifiers,
            } if !buttons.tertiary && !modifiers.alt => {
                match self.field_under(window, point.position, *device) {
                    Some(On {
                        part: FieldPart::Text(character),
                        typed: true,
                        ..
                    }) => {
                        let mouse = *device == PointerDevice::Mouse;
                        let word = matches!(self.fields.taps, Some((_, _, n)) if n > 1);
                        self.fields.selecting = Some((window, *device, mouse && word));
                        if !mouse {
                            self.edit_field(window, TextInput::PutCaret(character))?;
                        }
                        Ok(true)
                    }
                    _ => Ok(false),
                }
            }
            _ => Ok(false),
        }
    }

    fn field_menu_open(&self, window: Option<Panel>) -> bool {
        match window {
            None => self.viewport.menu_open(),
            Some(panel) => (self.panels.get(&panel)).is_some_and(|view| view.menu.is_some()),
        }
    }

    /// Opens the menu of the field that has the keyboard.
    fn open_field_menu(
        &mut self,
        window: Option<Panel>,
        asked: Vec2,
        part: FieldPart,
    ) -> Result<()> {
        if let (Some(field), FieldPart::Text(at)) = (self.typed_field(window), part) {
            // Off what is selected the caret goes where the menu was asked
            // for, to paste there.
            let (from, to) = field.selection();
            if from == to || at < from || at > to {
                self.edit_field(window, TextInput::PutCaret(at))?;
            }
        }
        let clip = self.clipboard();
        let Some(field) = self.typed_field(window) else {
            return Ok(());
        };
        let pane = match window {
            None => self.viewport.view().rect,
            Some(panel) => {
                let (width, height) = self.panel_size(panel).unwrap_or_default();
                Rect::from_xywh(0.0, 0.0, width as f32, height as f32)
            }
        };
        // All of the wheel is in the window.
        let within = |at: f32, min: f32, max: f32, room: f32| {
            let (least, most) = (min + room, max - room);
            if least > most {
                (min + max) * 0.5
            } else {
                at.clamp(least, most)
            }
        };
        let center = Vec2::new(
            within(asked.x, pane.min.x, pane.max.x, WHEEL + LABELS.x),
            within(asked.y, pane.min.y, pane.max.y, WHEEL + LABELS.y),
        );
        let aside = center != asked;
        let mut menu = MarkingMenu::open(field_items(field, clip.is_some()), center);
        menu.radius = WHEEL;
        menu.title = field.label.clone();
        menu.bounds = Some(pane);
        if aside {
            menu.handle(&Gesture::MenuRelease { position: center });
        }
        self.fields.aside = aside.then_some((asked, center));
        self.fields.selecting = None;
        self.fields.taps = None;
        match window {
            None => {
                self.viewport.open_menu(menu);
                self.fields.menu = true;
            }
            Some(panel) => {
                if let Some(view) = self.panels.get_mut(&panel) {
                    view.menu = Some(menu);
                }
            }
        }
        Ok(())
    }

    /// Does what was chosen from a field's menu. Returns whether it was from
    /// one.
    pub(crate) fn chosen_for_field(&mut self, window: Option<Panel>, id: &str) -> Result<bool> {
        let input = match id {
            "field.select_all" => TextInput::SelectAll,
            "field.cut" => TextInput::Cut,
            "field.copy" => TextInput::Copy,
            "field.paste" => TextInput::Paste,
            "field.clear" => TextInput::Clear,
            _ => return Ok(false),
        };
        self.edit_field(window, input)?;
        Ok(true)
    }

    /// The part of an edit that is the clipboard's. What is left for the
    /// field, if anything is.
    pub(crate) fn with_clipboard(
        &mut self,
        window: Option<Panel>,
        input: &TextInput,
    ) -> Option<TextInput> {
        match input {
            TextInput::Paste => self.clipboard().map(TextInput::Insert),
            TextInput::Copy | TextInput::Cut => {
                let copied = self.typed_field(window).and_then(TextField::copied);
                let copied = copied.map(str::to_string)?;
                if self.system_clipboard {
                    ovrig_render::clipboard::write(&copied);
                }
                self.fields.clip = copied;
                (*input == TextInput::Cut).then_some(TextInput::Cut)
            }
            _ => Some(input.clone()),
        }
    }

    /// The first line on the clipboard with anything on it.
    fn clipboard(&self) -> Option<String> {
        let system = self.system_clipboard.then(ovrig_render::clipboard::read);
        let text = system.flatten().unwrap_or_else(|| self.fields.clip.clone());
        let line = text.lines().map(str::trim_end).find(|l| !l.is_empty());
        line.map(str::to_string)
    }

    /// Where something of the field that has the keyboard is, for a script:
    /// `x`, `case`, `start`, `end`, or `at:N`, before that character.
    pub(crate) fn field_target(&self, window: Option<Panel>, what: &str) -> Option<Vec2> {
        let field = self.typed_field(window)?;
        field.place_of(match what {
            "x" => FieldPart::Clear,
            "case" => FieldPart::Case,
            "start" => FieldPart::Text(0),
            "end" => FieldPart::Text(field.text().chars().count()),
            _ => FieldPart::Text(what.strip_prefix("at:")?.parse().ok()?),
        })
    }

    /// The field that has the keyboard in words, for a script.
    pub fn describe_field(&self) -> String {
        let Some(field) = self.typed_field(None) else {
            return "none".into();
        };
        let word = |text: &str| text.replace(' ', "_");
        let (from, to) = field.selection();
        let text = if field.secret {
            "*".repeat(field.text().chars().count())
        } else {
            word(field.text())
        };
        format!(
            "text={text} caret={} selected={from}..{to} case={} clip={}",
            field.cursor(),
            field.cased(),
            word(&self.fields.clip)
        )
    }
}

/// The field under a pointer. One that is typed in comes before one behind it
/// that is not.
pub(crate) fn field_at(
    host: &Host,
    timeline: &Timeline,
    session: &Session,
    window: Option<Panel>,
    (at, device): (Vec2, PointerDevice),
) -> Option<On> {
    if let Some(field) = timeline.text_field().filter(|_| window.is_none()) {
        if let Some(part) = field.part_at(at, device) {
            let (whose, typed) = (None, true);
            return Some(On { whose, part, typed });
        }
    }
    let mut found: Option<On> = None;
    for its in host.text_fields(session, window) {
        let Some(part) = its.field.part_at(at, device) else {
            continue;
        };
        if window.is_none() && host.covered(&its, at) {
            continue;
        }
        if found.as_ref().is_none_or(|had| its.typed && !had.typed) {
            found = Some(On {
                whose: Some((its.tool, its.at)),
                part,
                typed: its.typed,
            });
        }
    }
    found
}

fn field_items(field: &TextField, pastes: bool) -> Vec<MenuItem> {
    let (from, to) = field.selection();
    let why = match () {
        _ if field.secret => Some("This is not to be copied"),
        _ if from == to => Some("Nothing is selected"),
        _ => None,
    };
    let empty = field.text().is_empty().then_some("There is no text");
    let paste = (!pastes).then_some("There is no text to paste");
    [
        ("field.select_all", "Select all", Icon::Select, empty),
        ("field.copy", "Copy", Icon::Copy, why),
        ("field.paste", "Paste", Icon::PasteOver, paste),
        ("field.cut", "Cut", Icon::Cut, why),
        ("field.clear", "Clear", Icon::Cross, empty),
    ]
    .into_iter()
    .map(|(id, label, icon, why)| {
        let item = MenuItem::new(id, label).with_icon(icon);
        match why {
            Some(why) => item.refusing(why),
            None => item,
        }
    })
    .collect()
}
