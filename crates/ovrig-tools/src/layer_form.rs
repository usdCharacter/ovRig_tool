//! The form that adds a sublayer or gives one another time, for the layer
//! stack's menu.
//!
//! Adding asks for the file, with the usd files beside the parent layer as
//! suggestions, then for its time offset and scale. A file that is not there
//! is made, empty, once the form has said so. The form works as the arcs'
//! add form does: it is in front of every panel, says what is wrong while it
//! is typed, and its buttons do what Enter and Escape do.

use crate::composition_arcs::{asset_files, form_button, form_room, parse_timing};
use crate::composition_arcs::{BUTTON, DIM, FORM, FORM_BACK, FORM_WIDTH, HEADER, WARN};
use crate::file::browser::wrap;
use ovrig_core::{Command, Session, Transaction};
use ovrig_overlay::{theme, FieldHit, TextField, TextFieldLayout};
use ovrig_types::draw::DrawList;
use ovrig_types::{font, LayerInfo, Rect, SublayerEdit, Vec2};
use std::path::{Path, PathBuf};

const ROW: f32 = 22.0;
const NOTE_LINE: f32 = 17.0;
const NOTE_LINES: usize = 4;

/// What the form is for.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Ask {
    /// The file of a new sublayer.
    Path,
    /// The time of the new sublayer, whose file is given.
    NewTiming(String),
    /// The time of a sublayer already there.
    Timing,
}

/// The form.
#[derive(Clone, Debug)]
pub struct LayerForm {
    /// The parent to add to, or the sublayer to give another time.
    layer: u32,
    /// Its name.
    name: String,
    /// Its file.
    file: String,
    ask: Ask,
    /// The field being typed.
    pub field: TextField,
    /// What is wrong with it, or a warning.
    pub note: Option<String>,
    /// The file that was not there, once the form has said so.
    missing: Option<String>,
}

/// Where the form's parts sit.
#[derive(Clone, Debug, PartialEq)]
pub struct Layout {
    title: Rect,
    /// The field and its suggestions.
    pub field: TextFieldLayout,
    /// The cancel button.
    pub cancel: Rect,
    /// The next, add or set button.
    pub next: Rect,
    note: Rect,
    /// Everything.
    pub panel: Rect,
}

/// What a tap on the form does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tapped {
    /// Nothing more: a suggestion was taken, or the tap was on the form.
    Taken,
    /// Close it.
    Cancel,
    /// Accept the field.
    Next,
}

/// What a submit did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Submitted {
    /// The form stays open.
    Open,
    /// The edit is left for the scene; what to say once it lands.
    Sent(String),
}

/// A layer's offset and scale as the form takes them, empty for none.
fn typed(layer: &LayerInfo) -> String {
    match (layer.offset, layer.scale) {
        (o, s) if o == 0.0 && s == 1.0 => String::new(),
        (o, 1.0) => format!("{o}"),
        (o, s) => format!("{o} {s}"),
    }
}

const TIMING: &str = "Time offset and scale, like 10 or 10 0.5";

/// The path a sublayer list holds for what was typed: with `/`, and one
/// beside the layer said to be so, since a bare name is searched for too.
fn listed(text: &str) -> String {
    let path = text.trim().replace('\\', "/");
    let plain = path.starts_with('.') || path.contains(':') || Path::new(&path).is_absolute();
    match plain || path.is_empty() || path.starts_with('/') {
        true => path,
        false => format!("./{path}"),
    }
}

/// Makes an empty layer with the stage's frame rate, so its keys are not
/// scaled by another. An existing file is never written over.
fn create(file: &Path, fps: f64) -> std::io::Result<()> {
    use std::io::Write;
    let mut out = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(file)?;
    write!(
        out,
        "#usda 1.0\n(\n    framesPerSecond = {fps}\n    timeCodesPerSecond = {fps}\n)\n"
    )
}

impl LayerForm {
    /// A form adding a sublayer to `layer`, at `index`.
    pub fn add(index: usize, layer: &LayerInfo) -> LayerForm {
        let names: Vec<String> = Path::new(&layer.identifier)
            .parent()
            .and_then(|folder| std::fs::read_dir(folder).ok())
            .into_iter()
            .flatten()
            .flatten()
            .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        let mut field = TextField::new("USD file, or the name of a new one", "");
        field.set_completions(asset_files(&layer.identifier, &names));
        LayerForm {
            layer: index as u32,
            name: layer.name.clone(),
            file: layer.identifier.clone(),
            ask: Ask::Path,
            field,
            note: None,
            missing: None,
        }
    }

    /// A form giving the sublayer at `index` another offset and scale.
    pub fn retime(index: usize, layer: &LayerInfo) -> LayerForm {
        LayerForm {
            layer: index as u32,
            name: layer.name.clone(),
            file: layer.identifier.clone(),
            ask: Ask::Timing,
            field: TextField::new(TIMING, &typed(layer)),
            note: None,
            missing: None,
        }
    }

    /// Where a listed path is on disk, when that can be told.
    fn on_disk(&self, path: &str) -> Option<PathBuf> {
        let path = Path::new(path);
        if path.is_absolute() {
            return Some(path.to_path_buf());
        }
        // A layer never saved is nowhere to look from.
        if self.file.starts_with("anon:") {
            return None;
        }
        Some(Path::new(&self.file).parent()?.join(path))
    }

    /// Why what is typed so far cannot be taken.
    pub fn problem(&self) -> Option<String> {
        if self.ask != Ask::Path {
            return parse_timing(self.field.text()).err();
        }
        let path = listed(self.field.text());
        if !path.is_empty() && self.on_disk(&path).is_none() {
            return Some(format!(
                "{} is not saved yet: save it first, or give the whole path.",
                self.name
            ));
        }
        None
    }

    /// Accepts the field: on to the timing, or the edit is left for the
    /// scene as one undo step. `fps` is what a new layer is made with.
    pub fn submit(&mut self, session: &mut Session, fps: f64) -> Submitted {
        if let Some(why) = self.problem() {
            self.note = Some(why);
            return Submitted::Open;
        }
        let text = self.field.text().to_string();
        match self.ask.clone() {
            Ask::Path => {
                let path = listed(&text);
                if path.is_empty() {
                    self.note = Some("Give the file's name, like take2.usda.".into());
                    return Submitted::Open;
                }
                let there = self.on_disk(&path).is_some_and(|file| file.is_file());
                if !there {
                    let ending = path.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase());
                    if !matches!(ending.as_deref(), Some("usda" | "usd")) {
                        self.note = Some(format!(
                            "There is no {path}, and a new layer's name ends in .usda or .usd."
                        ));
                        return Submitted::Open;
                    }
                    if self.missing.as_deref() != Some(path.as_str()) {
                        self.note = Some(format!(
                            "There is no {path} yet. Next once more makes it, empty."
                        ));
                        self.missing = Some(path);
                        return Submitted::Open;
                    }
                }
                self.ask = Ask::NewTiming(path);
                self.field = TextField::new(TIMING, "");
                self.note = None;
                Submitted::Open
            }
            Ask::NewTiming(path) => {
                let (offset, scale) = parse_timing(&text).unwrap_or((0.0, 1.0));
                let mut made = "";
                if let Some(file) = self.on_disk(&path).filter(|file| !file.exists()) {
                    if let Err(why) = create(&file, fps) {
                        self.note = Some(format!("{path} could not be made: {why}"));
                        return Submitted::Open;
                    }
                    made = "new layer ";
                }
                let file = path.rsplit('/').next().unwrap_or(&path).to_string();
                self.send(
                    session,
                    format!("Add sublayer {file}"),
                    SublayerEdit::Add {
                        path,
                        offset,
                        scale,
                    },
                );
                Submitted::Sent(format!(
                    "Added {made}{file} as the strongest sublayer of {}",
                    self.name
                ))
            }
            Ask::Timing => {
                let (offset, scale) = parse_timing(&text).unwrap_or((0.0, 1.0));
                self.send(
                    session,
                    format!("Time {}", self.name),
                    SublayerEdit::Time { offset, scale },
                );
                let layer = LayerInfo {
                    offset,
                    scale,
                    ..LayerInfo::default()
                };
                Submitted::Sent(match crate::layer_stack::timing(&layer) {
                    None => format!("{} plays at its own time", self.name),
                    Some(timing) => format!("{} plays at {timing}", self.name),
                })
            }
        }
    }

    fn send(&self, session: &mut Session, label: String, edit: SublayerEdit) {
        session.commit(
            Transaction {
                label,
                commands: vec![Command::Sublayer {
                    layer: self.layer,
                    edit,
                }],
            },
            false,
        );
    }

    fn note_lines(&self, width: f32) -> Vec<String> {
        let mut lines = match self.note.as_deref().unwrap_or_default() {
            "" => Vec::new(),
            note => wrap(note, width, 12.0),
        };
        lines.truncate(NOTE_LINES);
        lines
    }

    /// Lays the form out across the top of the pane.
    pub fn layout(&self, pane: Rect, session: &Session) -> Layout {
        let room = form_room(pane, session);
        let centre = (room.min.x + room.max.x) * 0.5;
        let wide = FORM_WIDTH.min(room.width() - 16.0).max(260.0);
        let title = Rect::from_xywh(centre - wide * 0.5, room.min.y + 48.0, wide, ROW);
        let field = self
            .field
            .layout(Vec2::new(title.min.x, title.max.y - 2.0), wide);
        let (x, right) = (field.field.min.x, field.field.max.x);
        let top = field.panel.max.y;
        let next = Rect::from_xywh(right - BUTTON, top, BUTTON, ROW + 4.0);
        let cancel = Rect::from_xywh(right - BUTTON * 2.0 - 6.0, top, BUTTON, ROW + 4.0);
        let lines = self.note_lines(right - x - 4.0).len() as f32;
        let note = Rect::from_xywh(x, top + ROW + 10.0, right - x, NOTE_LINE * lines);
        let bottom = if lines > 0.0 { note.max.y } else { next.max.y };
        Layout {
            title,
            field,
            cancel,
            next,
            note,
            panel: Rect::from_xywh(title.min.x, title.min.y, wide, bottom - title.min.y + 6.0),
        }
    }

    /// A tap at `point`, or `None` when it is off the form.
    pub fn tap(&mut self, layout: &Layout, point: Vec2) -> Option<Tapped> {
        if !layout.panel.contains(point) {
            return None;
        }
        if layout.next.contains(point) {
            return Some(Tapped::Next);
        }
        if layout.cancel.contains(point) {
            return Some(Tapped::Cancel);
        }
        if let Some(FieldHit::Suggestion(i)) = TextField::hit(&layout.field, point) {
            self.field.pick(i);
            self.note = self.problem();
        }
        Some(Tapped::Taken)
    }

    /// Draws the form as laid out.
    pub fn draw(&self, list: &mut DrawList, layout: &Layout) {
        list.rect(layout.panel, 8.0, FORM_BACK, theme::LINE, FORM);
        let (title, next) = match &self.ask {
            Ask::Path => (format!("Add a sublayer to {}", self.name), "Next"),
            Ask::NewTiming(path) => (format!("Add {path} to {}", self.name), "Add"),
            Ask::Timing => (format!("When {} plays", self.name), "Set"),
        };
        list.text(
            Vec2::new(layout.title.min.x + 8.0, layout.title.min.y + 6.0),
            13.0,
            HEADER,
            &font::fit(&title, layout.title.width() - 16.0, 13.0),
            FORM + 1,
        );
        self.field.draw(list, &layout.field, FORM);
        form_button(list, layout.cancel, "Cancel", DIM);
        let ready = self.note.is_none() || self.missing.is_some();
        let colour = if ready { theme::ACTIVE } else { DIM };
        form_button(list, layout.next, next, colour);
        let lines = self.note_lines(layout.note.width() - 4.0);
        for (n, line) in lines.iter().enumerate() {
            let y = layout.note.min.y + 2.0 + NOTE_LINE * n as f32;
            let at = Vec2::new(layout.note.min.x + 2.0, y);
            list.text(at, 12.0, WARN, line, FORM + 2);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session() -> Session {
        Session::new(ovrig_types::TimeRange {
            start: 1.0,
            end: 48.0,
            fps: 30.0,
        })
    }

    fn type_in(form: &mut LayerForm, text: &str) {
        form.field.set_text(text);
        form.note = form.problem();
    }

    #[test]
    fn a_new_layer_is_made_once_the_form_has_said_so() {
        let folder = std::env::temp_dir().join(format!("ovrig-form-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let root = folder.join("shot.usda");
        std::fs::write(&root, "#usda 1.0\n").unwrap();
        std::fs::write(folder.join("walk.usda"), "#usda 1.0\n").unwrap();
        let layer = LayerInfo {
            identifier: root.to_string_lossy().into_owned(),
            name: "shot.usda".into(),
            scale: 1.0,
            ..LayerInfo::default()
        };
        let mut session = session();
        let mut form = LayerForm::add(0, &layer);
        assert_eq!(form.field.completions(), ["./walk.usda"]);
        assert_eq!(form.submit(&mut session, 30.0), Submitted::Open);
        assert!(form.note.is_some(), "a file is asked for");
        type_in(&mut form, "run.txt");
        form.submit(&mut session, 30.0);
        assert!(form.note.as_deref().unwrap().contains(".usda"));
        type_in(&mut form, "run.usda");
        form.submit(&mut session, 30.0);
        assert!(form.note.as_deref().unwrap().contains("once more"));
        assert!(!folder.join("run.usda").exists());
        form.submit(&mut session, 30.0);
        assert!(!folder.join("run.usda").exists(), "not before it is added");
        type_in(&mut form, "24 x");
        assert_eq!(form.submit(&mut session, 30.0), Submitted::Open);
        type_in(&mut form, "24 0.5");
        assert!(matches!(
            form.submit(&mut session, 30.0),
            Submitted::Sent(_)
        ));
        let text = std::fs::read_to_string(folder.join("run.usda")).unwrap();
        assert!(text.contains("timeCodesPerSecond = 30\n"), "{text}");
        assert_eq!(
            session.outbox[0].transaction.commands,
            [Command::Sublayer {
                layer: 0,
                edit: SublayerEdit::Add {
                    path: "./run.usda".into(),
                    offset: 24.0,
                    scale: 0.5,
                },
            }]
        );
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn a_layer_never_saved_has_no_place_to_name_files_from() {
        let layer = LayerInfo {
            identifier: "anon:0x1:untitled.usda".into(),
            name: "untitled.usda".into(),
            ..LayerInfo::default()
        };
        let mut form = LayerForm::add(0, &layer);
        type_in(&mut form, "walk.usda");
        assert!(form.note.as_deref().unwrap().contains("save it first"));
    }

    #[test]
    fn retiming_starts_from_the_time_it_has() {
        let layer = LayerInfo {
            name: "walk.usda".into(),
            offset: 10.0,
            scale: 0.5,
            ..LayerInfo::default()
        };
        let mut session = session();
        let mut form = LayerForm::retime(3, &layer);
        assert_eq!(form.field.text(), "10 0.5");
        type_in(&mut form, "");
        assert_eq!(
            form.submit(&mut session, 24.0),
            Submitted::Sent("walk.usda plays at its own time".into())
        );
        assert_eq!(
            session.outbox[0].transaction.commands,
            [Command::Sublayer {
                layer: 3,
                edit: SublayerEdit::Time {
                    offset: 0.0,
                    scale: 1.0
                },
            }]
        );
        type_in(&mut form, "0 0");
        assert!(form.note.is_some(), "a scale is above 0");
    }
}
