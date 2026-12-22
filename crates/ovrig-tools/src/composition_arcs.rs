//! Composition arcs.
//!
//! In the Rig: Prim and Layer workspace the selected prim's references,
//! payloads, inherits, specializes and variant sets are drawn at the bottom
//! left of the viewport, grouped by the layer that authors them, each list
//! op in the order it composes. Above them each of the prim's variant sets
//! lists its choices, whatever layer or arc brings the set, with the one the
//! stage shows marked; a tap on another selects it in the edit target, as
//! does the marking menu's Variants. A list longer than its place scrolls,
//! with the wheel or a drag. An arc that is also given a prim or a time
//! offset takes two rows, so neither hides the other, a long path gives up
//! its beginning, and a tap on an arc says it in full. A row's arrows make an arc stronger or
//! weaker within its list op and its cross removes it, each as one undo
//! step in the arc's own layer, whatever the edit target.
//!
//! The marking menu adds an arc to the edit target. Adding opens a short
//! form at the top of the viewport, one field at a time: the asset, with
//! the usd files beside the edit target as suggestions; the prim to
//! compose, with the asset's or the stage's prims as suggestions; then the
//! time offset and scale, or a variant set's variants. The form says what
//! is wrong while it is typed, with the same rules the scene authors by,
//! and asks once more before it keeps an asset that does not open or a
//! prim that is not there. While it is open it is in front of every panel
//! and takes whatever is done on it. Its
//! buttons step, add and cancel for pen and touch; a toggle puts the arc
//! strongest (prepend) or weakest (append) in its list op.
//!
//! Replaces: compositionArcsModel, compositionArcsUI, outlinerArcMenu.
//! Sublayers are on the layer stack's menu. Editing an arc in place and
//! relocates are still to come.

use crate::file::browser::wrap;
use crate::layer_stack::{thumb, Column};
use crate::{Tool, ToolContext, ToolInfo};
use ovrig_core::{Command, Panel, Session, Transaction};
use ovrig_input::{Gesture, TextInput};
use ovrig_overlay::{
    layers, theme, wheel_step, FieldHit, MenuItem, TextField, TextFieldLayout, TextOutcome,
};
use ovrig_scene::Scene;
use ovrig_types::draw::DrawList;
use ovrig_types::{
    font, ArcKind, CompositionArc, NewArc, PathId, Rect, Result, Rgba, Variant, Vec2,
};
use ovrig_viewport::Viewport;

/// The tool's catalogue entry.
pub const INFO: ToolInfo = ToolInfo {
    id: "composition_arcs",
    name: "Composition arcs",
    workspaces: &["rig.prim_layer"],
    surface: "Panel of the selected prim's arcs and an add form in the viewport; arc commands on the marking menu",
    milestone: 2,
    replaces: "compositionArcsModel, compositionArcsUI, outlinerArcMenu",
};

const ROW: f32 = 22.0;
/// The panel's width, in a pane with room for it.
pub const WIDTH: f32 = 360.0;
/// The panel's header, which names the prim.
const HEAD: f32 = 24.0;
const CELL: f32 = 22.0;
pub(crate) const FORM_WIDTH: f32 = 400.0;
pub(crate) const BUTTON: f32 = 64.0;
const LAYER: u32 = layers::EDITOR;
/// The form is in front of every panel, and shows none of them through.
pub(crate) const FORM: u32 = LAYER + 9;
pub(crate) const FORM_BACK: Rgba = Rgba::new(0.1, 0.11, 0.12, 1.0);
/// The height of a line of the form's note, and the most it has.
const NOTE_LINE: f32 = 17.0;
const NOTE_LINES: usize = 4;

pub(crate) const DIM: Rgba = Rgba::new(0.55, 0.56, 0.6, 1.0);
pub(crate) const HEADER: Rgba = Rgba::new(0.95, 0.62, 0.18, 1.0);
pub(crate) const WARN: Rgba = Rgba::new(0.95, 0.45, 0.35, 1.0);

/// The tool.
pub fn tool() -> Box<dyn Tool> {
    Box::new(CompositionArcs::default())
}

/// One line of the panel.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Line {
    /// A layer's name, above its arcs.
    Layer(String),
    /// An arc, by its index in the scene's answer.
    Arc(usize),
    /// The prim and the time offset of the arc above it.
    Place(usize),
    /// A variant set's name, above its choices.
    Set(String),
    /// A choice, by its index in the scene's answer.
    Choice(usize),
}

/// Whether an arc takes a second row: for the prim or the time offset an
/// asset is also given, or the time offset a prim of this stage is, so
/// neither hides the other.
fn has_place(arc: &CompositionArc) -> bool {
    match arc.asset.is_empty() {
        true => !arc.target.is_empty() && !arc.timing().is_empty(),
        false => !arc.place().is_empty(),
    }
}

/// The panel's lines: the variant sets' choices, then the arcs grouped by
/// layer.
pub fn lines(arcs: &[CompositionArc], variants: &[Variant]) -> Vec<Line> {
    let mut out = Vec::new();
    let mut set = None;
    for (i, variant) in variants.iter().enumerate() {
        if set != Some(&variant.set) {
            out.push(Line::Set(variant.set.clone()));
            set = Some(&variant.set);
        }
        out.push(Line::Choice(i));
    }
    let mut last = None;
    for (i, arc) in arcs.iter().enumerate() {
        if last != Some(arc.layer) {
            out.push(Line::Layer(arc.layer_name.clone()));
            last = Some(arc.layer);
        }
        out.push(Line::Arc(i));
        if has_place(arc) {
            out.push(Line::Place(i));
        }
    }
    out
}

/// The end of `text` that fits in `width`, after an ellipsis when some of
/// its beginning is cut: a path's last names say the most.
fn fit_end(text: &str, width: f32) -> String {
    if font::width(text, 13.0) <= width {
        return text.to_string();
    }
    let backwards: String = text.chars().rev().collect();
    let room = (width - font::width("\u{2026}", 13.0)).max(0.0);
    let keep = font::fitting(&backwards, room, 13.0);
    let end: Vec<char> = backwards.chars().take(keep).collect();
    format!("\u{2026}{}", end.into_iter().rev().collect::<String>())
}

/// What an arc's own row says beside its label, in `width`.
fn row_text(arc: &CompositionArc, width: f32) -> String {
    let inside = |open: &str, path: &str, close: &str| {
        let around = font::width(open, 13.0) + font::width(close, 13.0);
        format!("{open}{}{close}", fit_end(path, width - around))
    };
    match arc.kind {
        ArcKind::VariantSet => font::fit(&arc.summary(), width, 13.0),
        _ if !arc.asset.is_empty() => inside("@", &arc.asset, "@"),
        _ if has_place(arc) || arc.timing().is_empty() => inside("<", &arc.target, ">"),
        _ => inside("<", &arc.target, &format!(">{}", arc.timing())),
    }
}

/// What the row under an asset's says, in `width`: the prim, which gives
/// up its beginning first, and the time offset.
fn place_text(arc: &CompositionArc, width: f32) -> String {
    let timing = arc.timing();
    // A prim of this stage is on the row above.
    if arc.target.is_empty() || arc.asset.is_empty() {
        return font::fit(timing.trim_start(), width, 13.0);
    }
    let around = font::width("<>", 13.0) + font::width(&timing, 13.0);
    font::fit(
        &format!("<{}>{timing}", fit_end(&arc.target, width - around)),
        width,
        13.0,
    )
}

/// How many lines the panel has for the lead selection: none when it has
/// no arcs and no variants, and then there is no panel.
pub fn line_count(scene: &mut dyn Scene, session: &Session) -> usize {
    let lead = session.selection.lead();
    lead.map_or(0, |prim| {
        lines(&scene.arcs(prim), &scene.variants(prim)).len()
    })
}

/// How high the panel is with every line on show.
pub fn height(lines: usize) -> f32 {
    match lines {
        0 => 0.0,
        n => HEAD + ROW * n as f32 + 8.0,
    }
}

/// How many lines a panel has room for.
fn room(panel: Rect) -> usize {
    (((panel.height() - HEAD - 8.0 + 0.5) / ROW).floor()).max(1.0) as usize
}

/// The place of a line on the panel, counted from the first shown.
fn line_rect(panel: Rect, line: usize) -> Rect {
    Rect::from_xywh(
        panel.min.x + 4.0,
        panel.min.y + HEAD + ROW * line as f32,
        panel.width() - 8.0,
        ROW,
    )
}

/// A cell at the end of an arc's row, counted from the right.
fn cell(row: Rect, from_right: usize) -> Rect {
    Rect::from_xywh(
        row.max.x - CELL * (from_right + 1) as f32,
        row.min.y,
        CELL,
        ROW,
    )
}

/// What a tap on the panel lands on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hit {
    /// An arc's up arrow, by its index.
    Stronger(usize),
    /// An arc's down arrow.
    Weaker(usize),
    /// An arc's cross.
    Remove(usize),
    /// The rest of an arc's rows.
    Arc(usize),
    /// A variant, by its index.
    Choice(usize),
    /// Anywhere else on the panel.
    Panel,
}

/// What a point lands on, for the arcs and variants listed in `panel` from
/// line `top`.
pub fn hit(
    panel: Rect,
    arcs: &[CompositionArc],
    variants: &[Variant],
    top: usize,
    point: Vec2,
) -> Option<Hit> {
    if !panel.contains(point) {
        return None;
    }
    let shown = lines(arcs, variants)
        .into_iter()
        .skip(top)
        .take(room(panel));
    for (n, line) in shown.enumerate() {
        let row = line_rect(panel, n);
        if !row.contains(point) {
            continue;
        }
        let i = match line {
            Line::Arc(i) => i,
            Line::Place(i) => return Some(Hit::Arc(i)),
            Line::Choice(i) => return Some(Hit::Choice(i)),
            Line::Layer(_) | Line::Set(_) => return Some(Hit::Panel),
        };
        if cell(row, 0).contains(point) {
            return Some(Hit::Remove(i));
        }
        if cell(row, 1).contains(point) {
            return Some(Hit::Weaker(i));
        }
        if cell(row, 2).contains(point) {
            return Some(Hit::Stronger(i));
        }
        return Some(Hit::Arc(i));
    }
    Some(Hit::Panel)
}

/// An edit to an arc the panel or the menu lists.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ArcEdit {
    /// Remove it.
    Remove,
    /// Make it stronger within its list op.
    Stronger,
    /// Make it weaker within its list op.
    Weaker,
}

/// The undo label for an edit to an arc.
pub fn edit_label(arc: &CompositionArc, edit: ArcEdit) -> String {
    let what = format!("{} {}", arc.kind.noun(), arc.summary());
    match edit {
        ArcEdit::Remove => format!("Remove {what} from {}", arc.layer_name),
        ArcEdit::Stronger => format!("Make {what} stronger"),
        ArcEdit::Weaker => format!("Make {what} weaker"),
    }
}

/// Removes or moves one arc in its own layer as one undo step.
pub fn edit_arc(session: &mut Session, prim: PathId, arc: &CompositionArc, edit: ArcEdit) {
    let layer = arc.layer as u32;
    let command = match edit {
        ArcEdit::Remove => Command::RemoveArc {
            layer,
            prim,
            kind: arc.kind,
            arm: arc.arm,
            index: arc.index,
        },
        ArcEdit::Stronger | ArcEdit::Weaker => Command::MoveArc {
            layer,
            prim,
            kind: arc.kind,
            arm: arc.arm,
            index: arc.index,
            stronger: edit == ArcEdit::Stronger,
        },
    };
    session.commit(
        Transaction {
            label: edit_label(arc, edit),
            commands: vec![command],
        },
        false,
    );
}

/// Selects a variant in the edit target as one undo step.
pub fn choose(session: &mut Session, prim: PathId, variant: &Variant) {
    session.commit(
        Transaction {
            label: format!("Set {} to {}", variant.set, variant.name),
            commands: vec![Command::SetVariant {
                prim,
                set: variant.set.clone(),
                variant: variant.name.clone(),
            }],
        },
        false,
    );
}

/// One field of the add form.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// The asset a reference or payload opens; empty for this stage.
    Asset,
    /// The prim to compose, or a variant set's name.
    Target,
    /// A reference's or payload's time offset and scale.
    Offset,
    /// A variant set's variants.
    Variants,
}

/// The fields the form asks for, in order, for a kind of arc.
pub fn steps(kind: ArcKind) -> &'static [Step] {
    match kind {
        ArcKind::Reference | ArcKind::Payload => &[Step::Asset, Step::Target, Step::Offset],
        ArcKind::Inherit | ArcKind::Specialize => &[Step::Target],
        ArcKind::VariantSet => &[Step::Target, Step::Variants],
    }
}

/// What a field asks for.
pub fn prompt(kind: ArcKind, step: Step, has_asset: bool) -> String {
    match (step, kind) {
        (Step::Asset, _) => format!("Asset to {}, or empty for this stage", kind.noun()),
        (Step::Target, ArcKind::VariantSet) => "Variant set name, like lod".into(),
        (Step::Target, ArcKind::Inherit) => "Class prim to inherit".into(),
        (Step::Target, ArcKind::Specialize) => "Prim to specialize".into(),
        (Step::Target, _) if has_asset => "Prim in the asset, or empty for its default".into(),
        (Step::Target, _) => format!("Prim on this stage to {}", kind.noun()),
        (Step::Offset, _) => "Time offset and scale, like 10 or 10 0.5".into(),
        (Step::Variants, _) => "Variants, comma separated; the first is selected".into(),
    }
}

/// A time offset, then a scale when there is one, as typed.
pub(crate) fn parse_timing(text: &str) -> std::result::Result<(f64, f64), String> {
    let mut numbers = Vec::new();
    for word in text.split(|c: char| c == ',' || c.is_whitespace()) {
        if word.is_empty() {
            continue;
        }
        match word.parse::<f64>() {
            Ok(number) if number.is_finite() => numbers.push(number),
            _ => return Err(format!("'{word}' is not a number.")),
        }
    }
    let scale = numbers.get(1).copied().unwrap_or(1.0);
    if numbers.len() > 2 {
        return Err("Give an offset, then a scale if it is not 1.".into());
    }
    if scale <= 0.0 {
        return Err("A scale is above 0.".into());
    }
    Ok((numbers.first().copied().unwrap_or(0.0), scale))
}

/// A button of a form over the panels.
pub(crate) fn form_button(list: &mut DrawList, rect: Rect, text: &str, colour: Rgba) {
    list.rect(rect, 4.0, theme::NONE, theme::LINE, FORM + 1);
    list.text(
        Vec2::new(rect.min.x + 8.0, rect.min.y + 7.0),
        13.0,
        colour,
        &font::fit(text, rect.width() - 12.0, 13.0),
        FORM + 2,
    );
}

/// Puts what was typed into a field into the arc, or says why it does not
/// read.
pub fn store(arc: &mut NewArc, step: Step, text: &str) -> std::result::Result<(), String> {
    match step {
        Step::Asset => arc.asset = text.trim().to_string(),
        Step::Target => arc.target = text.trim().to_string(),
        Step::Offset => {
            (arc.offset, arc.scale) = parse_timing(text)?;
        }
        Step::Variants => {
            arc.variants = text
                .split(',')
                .map(|v| v.trim().to_string())
                .filter(|v| !v.is_empty())
                .collect();
        }
    }
    Ok(())
}

/// The usd files in a layer's folder as assets relative to it, the layer
/// itself left out, sorted.
pub fn asset_files(layer_path: &str, names: &[String]) -> Vec<String> {
    let own = std::path::Path::new(layer_path)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned());
    let mut out: Vec<String> = names
        .iter()
        .filter(|n| Some(n.as_str()) != own.as_deref())
        .filter(|n| {
            n.rsplit_once('.')
                .map(|(_, e)| e.to_ascii_lowercase())
                .is_some_and(|e| matches!(e.as_str(), "usd" | "usda" | "usdc" | "usdz"))
        })
        .map(|n| format!("./{n}"))
        .collect();
    out.sort();
    out
}

fn folder_files(layer_path: &str) -> Vec<String> {
    let Some(folder) = std::path::Path::new(layer_path).parent() else {
        return Vec::new();
    };
    let Ok(entries) = std::fs::read_dir(folder) else {
        return Vec::new();
    };
    let names: Vec<String> = entries
        .flatten()
        .filter(|e| e.file_type().map(|t| t.is_file()).unwrap_or(false))
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    asset_files(layer_path, &names)
}

/// The add form, one field at a time.
#[derive(Clone, Debug)]
pub struct Form {
    /// The prim the arc goes on.
    pub prim: PathId,
    path: String,
    /// The arc so far.
    pub arc: NewArc,
    step: usize,
    /// The field being typed.
    pub field: TextField,
    /// What is wrong with the field, or a warning.
    pub note: Option<String>,
    /// The asset that did not open, or the prim that is not there, once the
    /// form has said so.
    missing: Option<String>,
}

/// Where the form's parts sit.
#[derive(Clone, Debug, PartialEq)]
pub struct FormLayout {
    /// What is being added, to which prim.
    pub title: Rect,
    /// The field and its suggestions.
    pub field: TextFieldLayout,
    /// The strongest or weakest toggle.
    pub strength: Rect,
    /// The cancel button.
    pub cancel: Rect,
    /// The next or add button.
    pub next: Rect,
    /// The line for the note.
    pub note: Rect,
    /// Everything.
    pub panel: Rect,
}

/// What a tap on the form lands on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FormHit {
    /// The field or one of its suggestions.
    Field(FieldHit),
    /// The strength toggle.
    Strength,
    /// Cancel.
    Cancel,
    /// Next, or Add on the last field.
    Next,
    /// Elsewhere on the form.
    Panel,
}

impl Form {
    /// A form adding `kind` to `prim`, at `path`.
    pub fn new(kind: ArcKind, prim: PathId, path: &str) -> Form {
        let first = steps(kind)[0];
        Form {
            prim,
            path: path.to_string(),
            field: TextField::new(&prompt(kind, first, false), ""),
            arc: NewArc {
                kind,
                ..NewArc::default()
            },
            step: 0,
            note: None,
            missing: None,
        }
    }

    /// The field being typed.
    pub fn step(&self) -> Step {
        steps(self.arc.kind)[self.step]
    }

    /// Whether the field being typed is the last.
    pub fn last(&self) -> bool {
        self.step + 1 == steps(self.arc.kind).len()
    }

    /// Why the arc, with what is typed so far, cannot compose. Fields still
    /// to come count as empty, so only what is typed is judged.
    pub fn problem(&self) -> Option<String> {
        let mut arc = self.arc.clone();
        if let Err(why) = store(&mut arc, self.step(), self.field.text()) {
            return Some(why);
        }
        if self.step() == Step::Asset {
            return None;
        }
        if arc.kind == ArcKind::VariantSet && self.step() == Step::Target {
            arc.variants = vec!["placeholder".into()];
        }
        arc.checked(&self.path).err()
    }

    /// The note's lines, as wide as the form.
    fn note_lines(&self, width: f32) -> Vec<String> {
        let note = self.note.as_deref().unwrap_or_default();
        let mut lines = match note {
            "" => Vec::new(),
            note => wrap(note, width, 12.0),
        };
        lines.truncate(NOTE_LINES);
        lines
    }

    /// Lays the form out across the top of the room it has.
    pub fn layout(&self, room: Rect) -> FormLayout {
        let centre = (room.min.x + room.max.x) * 0.5;
        let wide = FORM_WIDTH.min(room.width() - 16.0).max(260.0);
        let title = Rect::from_xywh(centre - wide * 0.5, room.min.y + 48.0, wide, ROW);
        let origin = Vec2::new(title.min.x, title.max.y - 2.0);
        let field = self.field.layout(origin, wide);
        let top = field.panel.max.y;
        let x = field.field.min.x;
        let right = field.field.max.x;
        let next = Rect::from_xywh(right - BUTTON, top, BUTTON, ROW + 4.0);
        let cancel = Rect::from_xywh(right - BUTTON * 2.0 - 6.0, top, BUTTON, ROW + 4.0);
        let strength = Rect::from_xywh(x, top, cancel.min.x - x - 6.0, ROW + 4.0);
        let lines = self.note_lines(right - x - 4.0).len() as f32;
        let note = Rect::from_xywh(x, top + ROW + 10.0, right - x, NOTE_LINE * lines);
        let bottom = if lines > 0.0 { note.max.y } else { next.max.y };
        let panel = Rect::from_xywh(title.min.x, title.min.y, wide, bottom - title.min.y + 6.0);
        FormLayout {
            title,
            field,
            strength,
            cancel,
            next,
            note,
            panel,
        }
    }

    /// What `point` lands on, for the form as laid out.
    pub fn hit(layout: &FormLayout, point: Vec2) -> Option<FormHit> {
        if !layout.panel.contains(point) {
            return None;
        }
        if layout.next.contains(point) {
            return Some(FormHit::Next);
        }
        if layout.cancel.contains(point) {
            return Some(FormHit::Cancel);
        }
        if layout.strength.contains(point) {
            return Some(FormHit::Strength);
        }
        Some(match TextField::hit(&layout.field, point) {
            Some(hit) => FormHit::Field(hit),
            None => FormHit::Panel,
        })
    }

    fn strength_text(&self) -> &'static str {
        if self.arc.append {
            "Weakest (append)"
        } else {
            "Strongest (prepend)"
        }
    }

    fn draw(&self, list: &mut DrawList, layout: &FormLayout) {
        list.rect(layout.panel, 8.0, FORM_BACK, theme::LINE, FORM);
        let title = format!("Add {} to {}", self.arc.kind.noun(), prim_name(&self.path));
        list.text(
            Vec2::new(layout.title.min.x + 8.0, layout.title.min.y + 6.0),
            13.0,
            HEADER,
            &font::fit(&title, layout.title.width() - 16.0, 13.0),
            FORM + 1,
        );
        self.field.draw(list, &layout.field, FORM);
        form_button(list, layout.strength, self.strength_text(), theme::TEXT);
        form_button(list, layout.cancel, "Cancel", DIM);
        let next = if self.last() { "Add" } else { "Next" };
        let colour = if self.note.is_some() && self.missing.is_none() {
            DIM
        } else {
            theme::ACTIVE
        };
        form_button(list, layout.next, next, colour);
        let lines = self.note_lines(layout.note.width() - 4.0);
        for (n, line) in lines.iter().enumerate() {
            list.text(
                Vec2::new(
                    layout.note.min.x + 2.0,
                    layout.note.min.y + 2.0 + NOTE_LINE * n as f32,
                ),
                12.0,
                WARN,
                line,
                FORM + 2,
            );
        }
    }
}

/// The name a prim goes by in an undo label: its last path element.
fn prim_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// Whether the usda file an asset path opens names a default prim: `None`
/// when that cannot be told, as for a binary file.
fn has_default(layer_path: &str, asset: &str) -> Option<bool> {
    let file = std::path::Path::new(layer_path).parent()?.join(asset);
    let text = std::fs::read_to_string(file).ok()?;
    if !text.starts_with("#usda") {
        return None;
    }
    // The layer's own metadata comes before its first prim.
    let head = text
        .lines()
        .take_while(|l| !["def ", "over ", "class "].iter().any(|w| l.starts_with(w)));
    Some(
        head.into_iter()
            .any(|l| l.trim().starts_with("defaultPrim")),
    )
}

/// Why the prim a form names is not there to compose, or `None` when it is
/// or that cannot be told.
fn absent(form: &Form, scene: &mut dyn Scene, edit_layer: Option<&str>) -> Option<String> {
    let target = form.arc.target.as_str();
    let asset = form.arc.asset.as_str();
    if form.arc.kind == ArcKind::VariantSet {
        return None;
    }
    if asset.is_empty() {
        let prim = scene.path_id(target).ok()?;
        return scene
            .prim_info(prim)
            .is_none()
            .then(|| format!("The stage has no prim {target}."));
    }
    if target.is_empty() {
        let named = has_default(edit_layer?, asset)?;
        return (!named).then(|| format!("{asset} names no default prim: give a prim in it."));
    }
    // An asset that did not open was kept already; a long list is cut off.
    let prims = scene.arc_targets(asset, false).ok()?;
    let known = prims.iter().any(|p| p == target) || prims.len() >= 500;
    (!known).then(|| format!("{asset} has no prim {target}."))
}

/// What a submit did to the form.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Submitted {
    /// The form stays open, on the same field or the next.
    Open,
    /// The arc is left for the scene to add, with the undo label.
    Sent(String),
}

/// Accepts the field being typed: on to the next, or the arc is left for
/// the scene to add to the edit target as one undo step.
pub fn submit(form: &mut Form, scene: &mut dyn Scene, session: &mut Session) -> Submitted {
    if let Some(why) = form.problem() {
        form.note = Some(why);
        return Submitted::Open;
    }
    let step = form.step();
    let text = form.field.text().to_string();
    if store(&mut form.arc, step, &text).is_err() {
        return Submitted::Open;
    }
    let edit_layer = scene
        .layer_tree()
        .into_iter()
        .find(|l| l.edit_target)
        .map(|l| l.identifier);
    let again = if form.last() { "Add" } else { "Next" };
    if step == Step::Target {
        // Said once: a prim still to be made may be named ahead of time.
        let named = format!("{}<{}>", form.arc.asset, form.arc.target);
        if form.missing.as_deref() != Some(named.as_str()) {
            if let Some(why) = absent(form, scene, edit_layer.as_deref()) {
                form.note = Some(format!("{why} {again} once more keeps it anyway."));
                form.missing = Some(named);
                return Submitted::Open;
            }
        }
    }
    let mut completions = Vec::new();
    if step == Step::Asset && !form.arc.asset.is_empty() {
        match scene.arc_targets(&form.arc.asset, false) {
            Ok(paths) => completions = paths,
            Err(_) if form.missing.as_deref() == Some(form.arc.asset.as_str()) => {}
            Err(_) => {
                form.note = Some(format!(
                    "{} does not open from {}. Next once more keeps it anyway.",
                    form.arc.asset,
                    edit_layer
                        .as_deref()
                        .and_then(|l| l.rsplit(['/', '\\']).next())
                        .unwrap_or("the edit target")
                ));
                form.missing = Some(form.arc.asset.clone());
                return Submitted::Open;
            }
        }
    }
    if !form.last() {
        form.step += 1;
        let next = form.step();
        if next == Step::Target {
            completions = match form.arc.kind {
                ArcKind::Reference | ArcKind::Payload if !form.arc.asset.is_empty() => completions,
                ArcKind::Inherit => scene.arc_targets("", true).unwrap_or_default(),
                ArcKind::VariantSet => Vec::new(),
                _ => scene.arc_targets("", false).unwrap_or_default(),
            };
            completions.retain(|p| *p != form.path);
        }
        let mut field =
            TextField::new(&prompt(form.arc.kind, next, !form.arc.asset.is_empty()), "");
        field.set_completions(completions);
        form.field = field;
        form.note = None;
        return Submitted::Open;
    }
    let arc = match form.arc.checked(&form.path) {
        Ok(arc) => arc,
        Err(why) => {
            form.note = Some(why);
            return Submitted::Open;
        }
    };
    let label = format!("Add {} to {}", arc.kind.noun(), prim_name(&form.path));
    session.commit(
        Transaction {
            label: label.clone(),
            commands: vec![Command::AddArc {
                prim: form.prim,
                arc,
            }],
        },
        false,
    );
    Submitted::Sent(label)
}

/// The tool. The lead selection's arcs are read every frame the panel
/// shows, since any edit can change them, and after the tool's own acts.
#[derive(Default)]
struct CompositionArcs {
    prim: Option<PathId>,
    arcs: Vec<CompositionArc>,
    variants: Vec<Variant>,
    form: Option<Form>,
    /// The form's arc is on its way to the scene: the undo steps there were
    /// before it.
    sent: Option<usize>,
    /// How many layers the tree above lists, which shares the room.
    layers: usize,
    /// The prim's name, for the header.
    name: String,
    /// The first line shown.
    top: usize,
    /// A drag that scrolls: where it began, and the first line then.
    drag: Option<(f32, usize)>,
    /// A drag that began on the form, which has nothing to drag.
    held: bool,
}

/// The room the form has: beside the docked outliner and text editor.
pub(crate) fn form_room(pane: Rect, session: &Session) -> Rect {
    let room = if session.undocked.contains(Panel::Outliner) {
        pane
    } else {
        crate::outliner::beside(pane)
    };
    let left = room.min.x + session.text_dock;
    // Between two docks there may be no room: then over the pane's middle.
    if room.max.x - left < 280.0 {
        return pane;
    }
    Rect::from_xywh(left, room.min.y, room.max.x - left, room.height())
}

impl CompositionArcs {
    fn refresh(&mut self, scene: &mut dyn Scene, session: &Session) {
        let lead = session.selection.lead();
        if lead != self.prim {
            self.top = 0;
            self.drag = None;
        }
        self.prim = lead;
        self.layers = scene.layer_tree().len();
        self.name = lead
            .and_then(|prim| scene.path_text(prim).ok())
            .map_or(String::new(), |path| prim_name(&path).to_string());
        self.arcs = match self.prim {
            Some(prim) => scene.arcs(prim),
            None => Vec::new(),
        };
        self.variants = match self.prim {
            Some(prim) => scene.variants(prim),
            None => Vec::new(),
        };
    }

    fn lines(&self) -> Vec<Line> {
        lines(&self.arcs, &self.variants)
    }

    /// Shows another variant; the one shown already is left as it is.
    fn choose(&mut self, ctx: &mut ToolContext<'_>, index: usize) {
        if let (Some(prim), Some(variant)) = (self.prim, self.variants.get(index)) {
            if !variant.selected {
                choose(ctx.session, prim, variant);
            }
        }
    }

    /// The panel's place.
    fn panel(&self, pane: Rect, session: &Session) -> Rect {
        Column::new(pane, session, self.layers, self.lines().len()).arcs()
    }

    fn scroll_to(&mut self, panel: Rect, top: i64) {
        let last = self.lines().len().saturating_sub(room(panel)) as i64;
        self.top = top.clamp(0, last) as usize;
    }

    fn edit(&mut self, ctx: &mut ToolContext<'_>, index: usize, edit: ArcEdit) {
        if let (Some(prim), Some(arc)) = (self.prim, self.arcs.get(index)) {
            edit_arc(ctx.session, prim, arc, edit);
        }
    }

    fn open(&mut self, ctx: &mut ToolContext<'_>, kind: ArcKind) -> Result<()> {
        let Some(prim) = ctx.session.selection.lead() else {
            return Ok(());
        };
        let path = ctx.scene.path_text(prim)?;
        let mut form = Form::new(kind, prim, &path);
        let completions = if kind.takes_asset() {
            let target = ctx.session.edit_target as usize;
            let mut assets: Vec<String> = self
                .arcs
                .iter()
                .filter(|a| !a.asset.is_empty())
                .map(|a| a.asset.clone())
                .collect();
            if let Some(layer) = ctx.scene.layer_tree().get(target) {
                assets.extend(folder_files(&layer.identifier));
            }
            let mut seen = std::collections::HashSet::new();
            assets.retain(|a| seen.insert(a.clone()));
            assets
        } else if kind == ArcKind::VariantSet {
            Vec::new()
        } else {
            let classes = kind == ArcKind::Inherit;
            let mut targets = ctx.scene.arc_targets("", classes).unwrap_or_default();
            targets.retain(|p| *p != path);
            targets
        };
        form.field.set_completions(completions);
        self.form = Some(form);
        Ok(())
    }

    fn submit(&mut self, ctx: &mut ToolContext<'_>) {
        let Some(form) = self.form.as_mut() else {
            return;
        };
        let depth = ctx.session.history.undo_depth();
        if let Submitted::Sent(_) = submit(form, ctx.scene, ctx.session) {
            self.sent = Some(depth);
        }
    }

    /// Closes the form once the scene has added its arc. One that was
    /// refused stays to be put right: the notice says why.
    fn arc_landed(&mut self, session: &Session) {
        if !session.outbox.is_empty() {
            return;
        }
        if let Some(depth) = self.sent.take() {
            if session.history.undo_depth() != depth {
                self.form = None;
            }
        }
    }

    /// A gesture while the form is open: everything on it is its own, and
    /// what is off it goes on to the rest.
    fn form_gesture(&mut self, ctx: &mut ToolContext<'_>, gesture: &Gesture) -> bool {
        let Some(form) = &self.form else {
            return false;
        };
        let layout = form.layout(form_room(ctx.view.rect, ctx.session));
        match gesture {
            Gesture::Tap { position, .. } => self.form_tap(ctx, &layout, *position),
            Gesture::DragBegin { point, .. } => {
                self.held = layout.panel.contains(point.position);
                self.held
            }
            Gesture::Drag { .. } => self.held,
            Gesture::DragEnd { .. } => std::mem::take(&mut self.held),
            Gesture::Scroll { position, .. } | Gesture::Hover { position, .. } => {
                layout.panel.contains(*position)
            }
            Gesture::Cancel => {
                self.held = false;
                false
            }
            _ => false,
        }
    }

    fn form_tap(&mut self, ctx: &mut ToolContext<'_>, layout: &FormLayout, point: Vec2) -> bool {
        let Some(form) = self.form.as_mut() else {
            return false;
        };
        match Form::hit(layout, point) {
            None => return false,
            Some(FormHit::Field(FieldHit::Suggestion(i))) => {
                form.field.pick(i);
                form.note = form.problem();
            }
            Some(FormHit::Strength) => form.arc.append = !form.arc.append,
            Some(FormHit::Cancel) => self.form = None,
            Some(FormHit::Next) => self.submit(ctx),
            Some(FormHit::Field(_) | FormHit::Panel) => {}
        }
        true
    }

    fn draw_panel(&self, list: &mut DrawList, panel: Rect, edit_target: u32) {
        let lines = self.lines();
        let shown = room(panel);
        list.rect(panel, 8.0, theme::PANEL, theme::NONE, LAYER);
        let title = format!("Arcs of {}", self.name);
        list.text(
            Vec2::new(panel.min.x + 12.0, panel.min.y + 6.0),
            13.0,
            theme::TEXT,
            &font::fit(&title, panel.width() - 24.0, 13.0),
            LAYER + 1,
        );
        // The targets line up after the longest label.
        let wide = |arc: &CompositionArc| font::width(&arc.label(), 13.0);
        let label = self.arcs.iter().map(wide).fold(0.0, f32::max);
        let track = Rect::from_xywh(
            panel.min.x,
            panel.min.y + HEAD,
            panel.width(),
            panel.height() - HEAD - 8.0,
        );
        if let Some(thumb) = thumb(track, lines.len(), shown, self.top) {
            list.rect(thumb, 1.5, theme::LINE, theme::NONE, LAYER + 1);
        }
        for (n, line) in lines.iter().skip(self.top).take(shown).enumerate() {
            let row = line_rect(panel, n);
            let origin = Vec2::new(row.min.x + 8.0, row.min.y + 4.0);
            match line {
                Line::Layer(name) => {
                    let edits = self
                        .arcs
                        .iter()
                        .any(|a| &a.layer_name == name && a.layer == edit_target as usize);
                    let text = if edits {
                        format!("{name} (edits)")
                    } else {
                        name.clone()
                    };
                    let text = font::fit(&text, row.width() - 16.0, 13.0);
                    list.text(origin, 13.0, HEADER, &text, LAYER + 1);
                }
                Line::Place(i) => {
                    let from = origin.x + 24.0;
                    list.text(
                        Vec2::new(from, origin.y),
                        13.0,
                        theme::TEXT,
                        &place_text(&self.arcs[*i], row.max.x - 8.0 - from),
                        LAYER + 1,
                    );
                }
                Line::Set(name) => {
                    let text = format!("variants of {name}");
                    let text = font::fit(&text, row.width() - 16.0, 13.0);
                    list.text(origin, 13.0, HEADER, &text, LAYER + 1);
                }
                Line::Choice(i) => {
                    let variant = &self.variants[*i];
                    let at = Vec2::new(origin.x + 14.0, row.min.y + ROW * 0.5);
                    let colour = if variant.selected {
                        theme::ACTIVE
                    } else {
                        theme::TEXT
                    };
                    // A ring for each choice, filled for the one shown.
                    let ring = Rect::from_xywh(at.x - 5.0, at.y - 5.0, 10.0, 10.0);
                    list.rect(ring, 5.0, theme::NONE, colour, LAYER + 1);
                    if variant.selected {
                        list.disc(at, 2.6, colour, LAYER + 1);
                    }
                    let from = at.x + 12.0;
                    list.text(
                        Vec2::new(from, origin.y),
                        13.0,
                        colour,
                        &font::fit(&variant.name, row.max.x - 8.0 - from, 13.0),
                        LAYER + 1,
                    );
                }
                Line::Arc(i) => {
                    let arc = &self.arcs[*i];
                    list.text(
                        Vec2::new(origin.x + 8.0, origin.y),
                        13.0,
                        DIM,
                        &arc.label(),
                        LAYER + 1,
                    );
                    let from = origin.x + label + 10.0;
                    let wide = (cell(row, 2).min.x - 4.0 - from).max(20.0);
                    list.text(
                        Vec2::new(from, origin.y),
                        13.0,
                        theme::TEXT,
                        &row_text(arc, wide),
                        LAYER + 1,
                    );
                    for (from_right, glyph) in ["x", "v", "^"].iter().enumerate() {
                        let c = cell(row, from_right);
                        list.text(
                            Vec2::new(c.min.x + 7.0, origin.y),
                            13.0,
                            DIM,
                            glyph,
                            LAYER + 1,
                        );
                    }
                }
            }
        }
    }
}

impl Tool for CompositionArcs {
    fn info(&self) -> &ToolInfo {
        &INFO
    }

    fn menu_items(&self, session: &Session) -> Vec<MenuItem> {
        if session.workspace != INFO.workspaces[0] || session.selection.lead().is_none() {
            return Vec::new();
        }
        let add: Vec<MenuItem> = ArcKind::ALL
            .iter()
            .enumerate()
            .map(|(k, kind)| {
                MenuItem::new(
                    &format!("composition_arcs.add.{k}"),
                    &format!("Add {}...", kind.noun()),
                )
            })
            .collect();
        let mut items = vec![MenuItem::submenu("composition_arcs.add", "Add", add)];
        // Each variant set is a ring of its choices.
        let mut sets: Vec<(&str, Vec<MenuItem>)> = Vec::new();
        for (i, variant) in self.variants.iter().enumerate() {
            let mut label = font::fit(&variant.name, 130.0, 13.0);
            if variant.selected {
                label.push_str(" (current)");
            }
            let choice = MenuItem::new(&format!("composition_arcs.variant.{i}"), &label);
            match sets.last_mut() {
                Some((set, choices)) if *set == variant.set => choices.push(choice),
                _ => sets.push((&variant.set, vec![choice])),
            }
        }
        for (n, (set, choices)) in sets.into_iter().enumerate() {
            let label = format!("Variants of {}", font::fit(set, 100.0, 13.0));
            items.push(MenuItem::submenu(
                &format!("composition_arcs.set.{n}"),
                &label,
                choices,
            ));
        }
        for (i, arc) in self.arcs.iter().enumerate() {
            let edits = [
                ("stronger", "Stronger"),
                ("weaker", "Weaker"),
                ("remove", "Remove"),
            ]
            .iter()
            .map(|(id, label)| MenuItem::new(&format!("composition_arcs.{id}.{i}"), label))
            .collect();
            // Two references into one file differ in their prims, so a label
            // too long for the ring keeps the end of both.
            let mut what = arc.summary();
            if font::width(&what, 13.0) > 130.0 {
                what = match arc.asset.is_empty() || arc.target.is_empty() {
                    true => row_text(arc, 130.0),
                    false => format!("{}<{}>", row_text(arc, 80.0), fit_end(&arc.target, 60.0)),
                };
            }
            let label = format!("{} {what}", arc.kind.noun());
            items.push(MenuItem::submenu(
                &format!("composition_arcs.arc.{i}"),
                &label,
                edits,
            ));
        }
        vec![MenuItem::submenu("composition_arcs", "Arcs", items)]
    }

    fn on_command(&mut self, ctx: &mut ToolContext<'_>, command: &str) -> Result<bool> {
        if command == "dismiss" {
            return Ok(self.form.take().is_some());
        }
        let Some(rest) = command.strip_prefix("composition_arcs.") else {
            return Ok(false);
        };
        let Some((verb, index)) = rest
            .split_once('.')
            .and_then(|(v, i)| Some((v, i.parse::<usize>().ok()?)))
        else {
            return Ok(false);
        };
        self.refresh(ctx.scene, ctx.session);
        match verb {
            "add" => match ArcKind::ALL.get(index) {
                Some(kind) => self.open(ctx, *kind)?,
                None => return Ok(false),
            },
            "stronger" => self.edit(ctx, index, ArcEdit::Stronger),
            "weaker" => self.edit(ctx, index, ArcEdit::Weaker),
            "remove" => self.edit(ctx, index, ArcEdit::Remove),
            "variant" => self.choose(ctx, index),
            _ => return Ok(false),
        }
        Ok(true)
    }

    fn on_gesture(&mut self, ctx: &mut ToolContext<'_>, gesture: &Gesture) -> Result<bool> {
        if ctx.session.workspace != INFO.workspaces[0] {
            return Ok(false);
        }
        if self.form_gesture(ctx, gesture) {
            return Ok(true);
        }
        self.refresh(ctx.scene, ctx.session);
        if self.lines().is_empty() {
            return Ok(false);
        }
        let panel = self.panel(ctx.view.rect, ctx.session);
        let position = match gesture {
            Gesture::Tap { position, .. } => position,
            Gesture::Scroll { position, lines } if panel.contains(*position) => {
                let by = (lines * wheel_step(room(panel))).round();
                self.scroll_to(panel, self.top as i64 - by as i64);
                return Ok(true);
            }
            Gesture::DragBegin { point, .. } if panel.contains(point.position) => {
                self.drag = Some((point.position.y, self.top));
                return Ok(true);
            }
            Gesture::Drag { point, .. } | Gesture::DragEnd { point, .. } => {
                let Some((from, top)) = self.drag else {
                    return Ok(false);
                };
                let by = ((from - point.position.y) / ROW).round() as i64;
                self.scroll_to(panel, top as i64 + by);
                if matches!(gesture, Gesture::DragEnd { .. }) {
                    self.drag = None;
                }
                return Ok(true);
            }
            Gesture::Cancel => {
                let Some((_, top)) = self.drag.take() else {
                    return Ok(false);
                };
                self.top = top;
                return Ok(true);
            }
            _ => return Ok(false),
        };
        let edit = match hit(panel, &self.arcs, &self.variants, self.top, *position) {
            None => return Ok(false),
            Some(Hit::Panel) => return Ok(true),
            Some(Hit::Choice(i)) => {
                self.choose(ctx, i);
                return Ok(true);
            }
            Some(Hit::Arc(i)) => {
                // The row may cut it short: here it is in full.
                if let Some(arc) = self.arcs.get(i) {
                    ctx.session.said = Some(format!("{}: {}", arc.label(), arc.summary()));
                }
                return Ok(true);
            }
            Some(Hit::Stronger(i)) => (i, ArcEdit::Stronger),
            Some(Hit::Weaker(i)) => (i, ArcEdit::Weaker),
            Some(Hit::Remove(i)) => (i, ArcEdit::Remove),
        };
        self.edit(ctx, edit.0, edit.1);
        Ok(true)
    }

    fn draw(&mut self, ctx: &mut ToolContext<'_>, viewport: &mut Viewport) -> Result<()> {
        if ctx.session.workspace != INFO.workspaces[0] {
            self.prim = None;
            self.arcs.clear();
            self.variants.clear();
            self.form = None;
            return Ok(());
        }
        self.arc_landed(ctx.session);
        self.refresh(ctx.scene, ctx.session);
        let pane = viewport.rect;
        let mut list = std::mem::take(&mut viewport.editor_overlay);
        if !self.lines().is_empty() {
            let panel = self.panel(pane, ctx.session);
            self.scroll_to(panel, self.top as i64);
            self.draw_panel(&mut list, panel, ctx.session.edit_target);
            viewport.claims.push(panel);
        }
        if let Some(form) = &self.form {
            let layout = form.layout(form_room(pane, ctx.session));
            form.draw(&mut list, &layout);
            viewport.claims.push(layout.panel);
        }
        viewport.editor_overlay = list;
        Ok(())
    }

    fn wants_text(&self) -> bool {
        self.form.is_some()
    }

    /// The form is in front of whatever panel it opened over.
    fn modal(&self) -> bool {
        self.form.is_some()
    }

    fn on_text(&mut self, ctx: &mut ToolContext<'_>, input: &TextInput) -> Result<bool> {
        self.arc_landed(ctx.session);
        let Some(form) = self.form.as_mut() else {
            return Ok(false);
        };
        match form.field.apply(input) {
            TextOutcome::Editing => form.note = form.problem(),
            TextOutcome::Submitted(_) => self.submit(ctx),
            TextOutcome::Cancelled => self.form = None,
        }
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ovrig_core::SelectMode;
    use ovrig_render::NullRenderer;
    use ovrig_scene::NullScene;
    use ovrig_types::{ArcArm, Modifiers, PointerDevice};
    use ovrig_viewport::ViewState;

    fn pane() -> Rect {
        Rect::from_xywh(0.0, 0.0, 1200.0, 800.0)
    }

    fn view() -> ViewState {
        ViewState {
            rect: pane(),
            ..Default::default()
        }
    }

    /// The demo hand control, selected, in the layer workspace, with edits
    /// going to the rig layer.
    fn hand() -> (NullScene, Session, PathId) {
        let mut scene = NullScene::new();
        let mut session = Session::new(scene.time_range());
        session.workspace = INFO.workspaces[0];
        scene.set_edit_target(2).unwrap();
        session.edit_target = 2;
        let hand = scene.path_id("/Rig/Arm_L/hand_ctl").unwrap();
        session.selection.apply(SelectMode::Replace, &[hand]);
        (scene, session, hand)
    }

    /// Where the panel with `lines` is, under the demo's five layers.
    fn place(pane: Rect, lines: usize) -> Rect {
        let session = Session::new(NullScene::new().time_range());
        Column::new(pane, &session, 5, lines).arcs()
    }

    fn tap(at: Vec2) -> Gesture {
        Gesture::Tap {
            device: PointerDevice::Pen,
            position: at,
            modifiers: Modifiers::default(),
        }
    }

    fn centre(rect: Rect) -> Vec2 {
        Vec2::new(
            (rect.min.x + rect.max.x) * 0.5,
            (rect.min.y + rect.max.y) * 0.5,
        )
    }

    /// What the app does after an edit: lands it, and draws a frame.
    fn landed(tool: &mut Box<dyn Tool>, ctx: &mut ToolContext<'_>) {
        let _ = ovrig_scene::land_here(ctx.scene, ctx.session);
        let mut viewport = Viewport::new(Box::new(NullRenderer::new(1200, 800)), 1200, 800);
        tool.draw(ctx, &mut viewport).unwrap();
    }

    fn typed(tool: &mut Box<dyn Tool>, ctx: &mut ToolContext<'_>, text: &str) {
        tool.on_text(ctx, &TextInput::Insert(text.into())).unwrap();
        tool.on_text(ctx, &TextInput::Submit).unwrap();
    }

    fn arc(layer: usize, name: &str, kind: ArcKind, target: &str) -> CompositionArc {
        CompositionArc {
            layer,
            layer_name: name.into(),
            kind,
            target: target.into(),
            ..CompositionArc::default()
        }
    }

    fn targets(scene: &mut dyn Scene, prim: PathId) -> Vec<String> {
        scene.arcs(prim).into_iter().map(|a| a.target).collect()
    }

    #[test]
    fn lines_group_by_layer() {
        let arcs = [
            arc(0, "shot.usda", ArcKind::Reference, "/A"),
            arc(2, "rig.usda", ArcKind::Inherit, "/B"),
            arc(2, "rig.usda", ArcKind::Inherit, "/C"),
        ];
        assert_eq!(
            lines(&arcs, &[]),
            [
                Line::Layer("shot.usda".into()),
                Line::Arc(0),
                Line::Layer("rig.usda".into()),
                Line::Arc(1),
                Line::Arc(2),
            ]
        );
        assert!(lines(&[], &[]).is_empty());
    }

    #[test]
    fn offsets_read_as_an_offset_then_a_scale() {
        let mut arc = NewArc::default();
        store(&mut arc, Step::Offset, "10 0.5").unwrap();
        assert_eq!((arc.offset, arc.scale), (10.0, 0.5));
        store(&mut arc, Step::Offset, "").unwrap();
        assert_eq!((arc.offset, arc.scale), (0.0, 1.0));
        assert!(store(&mut arc, Step::Offset, "soon").is_err());
        assert!(store(&mut arc, Step::Offset, "1 2 3").is_err());
        store(&mut arc, Step::Variants, "red, blue,,").unwrap();
        assert_eq!(arc.variants, ["red", "blue"]);
    }

    #[test]
    fn asset_files_are_the_usd_files_beside_the_layer() {
        let names: Vec<String> = ["rig.usda", "body.usdc", "notes.txt", "Hand.USD"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        assert_eq!(
            asset_files("/show/rig.usda", &names),
            ["./Hand.USD", "./body.usdc"]
        );
    }

    #[test]
    fn the_panel_lists_the_selected_prims_arcs_in_the_layer_workspace() {
        let (mut scene, mut session, _) = hand();
        let mut tool = tool();
        let view = view();
        let mut ctx = ToolContext {
            session: &mut session,
            scene: &mut scene,
            view: &view,
        };
        let mut viewport = Viewport::new(Box::new(NullRenderer::new(1200, 800)), 1200, 800);
        tool.draw(&mut ctx, &mut viewport).unwrap();
        assert_eq!(viewport.claims, vec![place(viewport.rect, 2)]);
        assert!(!viewport.editor_overlay.prims.is_empty());
        let menu = tool.menu_items(ctx.session);
        assert_eq!(menu[0].label, "Arcs");
        let labels: Vec<&str> = menu[0].children.iter().map(|i| i.label.as_str()).collect();
        assert_eq!(labels, ["Add", "inherit </Rig/_class_Ctrl>"]);

        ctx.session.workspace = "animate";
        let mut viewport = Viewport::new(Box::new(NullRenderer::new(1200, 800)), 1200, 800);
        tool.draw(&mut ctx, &mut viewport).unwrap();
        assert!(viewport.claims.is_empty());
        assert!(tool.menu_items(ctx.session).is_empty());
    }

    #[test]
    fn the_form_adds_an_inherit_as_one_undo_step() {
        let (mut scene, mut session, hand) = hand();
        let mut tool = tool();
        let view = view();
        let mut ctx = ToolContext {
            session: &mut session,
            scene: &mut scene,
            view: &view,
        };
        assert!(tool.on_command(&mut ctx, "composition_arcs.add.2").unwrap());
        assert!(tool.wants_text());
        // A cycle is refused, and Enter leaves the form open.
        typed(&mut tool, &mut ctx, "/Rig");
        assert!(tool.wants_text());
        for _ in 0..4 {
            tool.on_text(&mut ctx, &TextInput::Backspace).unwrap();
        }
        // A class the stage does not have yet is asked about once.
        typed(&mut tool, &mut ctx, "/Rig/_class_Arm");
        assert!(tool.wants_text());
        assert_eq!(targets(ctx.scene, hand), ["/Rig/_class_Ctrl"]);
        typed(&mut tool, &mut ctx, "");
        // A scene that refuses it leaves the form open to be put right.
        assert_eq!(ctx.session.outbox.len(), 1);
        ctx.session.outbox.clear();
        landed(&mut tool, &mut ctx);
        assert!(tool.wants_text());
        typed(&mut tool, &mut ctx, "");
        landed(&mut tool, &mut ctx);
        assert!(!tool.wants_text(), "added and closed");
        assert_eq!(
            targets(ctx.scene, hand),
            ["/Rig/_class_Arm", "/Rig/_class_Ctrl"]
        );
        assert_eq!(ctx.session.history.undo(), Some("Add inherit to hand_ctl"));
    }

    #[test]
    fn the_form_steps_through_a_reference_and_warns_once_about_a_missing_asset() {
        let (mut scene, mut session, _) = hand();
        let body = scene.path_id("/Model/Body").unwrap();
        session.selection.apply(SelectMode::Replace, &[body]);
        let mut form = Form::new(ArcKind::Reference, body, "/Model/Body");
        assert_eq!(form.step(), Step::Asset);

        form.field.set_text("./typo.usda");
        assert_eq!(submit(&mut form, &mut scene, &mut session), Submitted::Open);
        assert_eq!(form.step(), Step::Asset);
        assert!(form.note.as_deref().unwrap().contains("does not open"));

        form.field.set_text("./body.usda");
        submit(&mut form, &mut scene, &mut session);
        assert_eq!(form.step(), Step::Target);
        assert_eq!(form.field.completions(), ["/Body", "/Body/Geom"]);
        form.field.set_text("Body");
        assert!(form.problem().unwrap().contains("from its root"));
        form.field.set_text("/Body/Geom");
        submit(&mut form, &mut scene, &mut session);
        assert_eq!(form.step(), Step::Offset);
        form.field.set_text("10 0");
        assert!(form.problem().is_some(), "a scale of 0 is refused");
        form.field.set_text("10 2");
        form.arc.append = true;
        assert_eq!(
            submit(&mut form, &mut scene, &mut session),
            Submitted::Sent("Add reference to Body".into())
        );
        ovrig_scene::land_here(&mut scene, &mut session).unwrap();
        let added = scene
            .arcs(body)
            .into_iter()
            .find(|a| a.target == "/Body/Geom")
            .unwrap();
        assert_eq!(added.arm, ArcArm::Append);
        assert_eq!((added.offset, added.scale), (10.0, 2.0));
        assert_eq!(session.history.undo(), Some("Add reference to Body"));
    }

    #[test]
    fn pen_taps_toggle_strength_add_pick_and_cancel() {
        let (mut scene, mut session, hand) = hand();
        let mut tool = tool();
        let view = view();
        let mut ctx = ToolContext {
            session: &mut session,
            scene: &mut scene,
            view: &view,
        };
        tool.on_command(&mut ctx, "composition_arcs.add.4").unwrap();
        typed(&mut tool, &mut ctx, "look");
        tool.on_text(&mut ctx, &TextInput::Insert("red, blue".into()))
            .unwrap();
        // The tool's form is on its second field with no suggestions or
        // note, so a twin of it lays out the same.
        let mut twin = Form::new(ArcKind::VariantSet, hand, "/Rig/Arm_L/hand_ctl");
        twin.step = 1;
        let layout = twin.layout(crate::outliner::beside(pane()));
        assert!(tool
            .on_gesture(&mut ctx, &tap(centre(layout.strength)))
            .unwrap());
        assert!(tool
            .on_gesture(&mut ctx, &tap(centre(layout.next)))
            .unwrap());
        landed(&mut tool, &mut ctx);
        assert!(!tool.wants_text());
        let set = ctx
            .scene
            .arcs(hand)
            .into_iter()
            .find(|a| a.kind == ArcKind::VariantSet)
            .unwrap();
        assert_eq!(set.arm, ArcArm::Append);
        assert_eq!(set.summary(), "look = \"red\"");

        tool.on_command(&mut ctx, "composition_arcs.add.3").unwrap();
        let mut twin = Form::new(ArcKind::Specialize, hand, "/Rig/Arm_L/hand_ctl");
        let mut classes = ctx.scene.arc_targets("", false).unwrap();
        classes.retain(|p| p != "/Rig/Arm_L/hand_ctl");
        twin.field.set_completions(classes);
        let (first, row) = twin
            .layout(crate::outliner::beside(pane()))
            .field
            .suggestions[0];
        assert!(tool.on_gesture(&mut ctx, &tap(centre(row))).unwrap());
        assert!(tool.wants_text());
        twin.field.pick(first);
        twin.note = twin.problem();
        let cancel = twin.layout(crate::outliner::beside(pane())).cancel;
        assert!(tool.on_gesture(&mut ctx, &tap(centre(cancel))).unwrap());
        assert!(!tool.wants_text());
        assert_eq!(ctx.scene.arcs(hand).len(), 2, "nothing added on cancel");
    }

    #[test]
    fn the_panel_arrows_and_cross_edit_the_arcs_own_layer() {
        let (mut scene, mut session, hand) = hand();
        scene
            .apply(&Transaction {
                label: "Add".into(),
                commands: vec![Command::AddArc {
                    prim: hand,
                    arc: NewArc {
                        kind: ArcKind::Inherit,
                        target: "/Rig/_class_Arm".into(),
                        ..NewArc::default()
                    },
                }],
            })
            .unwrap();
        session.history.record("Add");
        // Edits now go elsewhere: the panel still edits rig.usda.
        scene.set_edit_target(0).unwrap();
        session.edit_target = 0;
        let mut tool = tool();
        let view = view();
        let arcs = scene.arcs(hand);
        let panel = place(pane(), lines(&arcs, &[]).len());
        let first = line_rect(panel, 1);
        assert_eq!(
            hit(panel, &arcs, &[], 0, centre(cell(first, 1))),
            Some(Hit::Weaker(0))
        );
        let mut ctx = ToolContext {
            session: &mut session,
            scene: &mut scene,
            view: &view,
        };
        assert!(tool
            .on_gesture(&mut ctx, &tap(centre(cell(first, 1))))
            .unwrap());
        ovrig_scene::land_here(ctx.scene, ctx.session).unwrap();
        assert_eq!(
            targets(ctx.scene, hand),
            ["/Rig/_class_Ctrl", "/Rig/_class_Arm"]
        );
        assert!(tool
            .on_gesture(&mut ctx, &tap(centre(cell(first, 0))))
            .unwrap());
        ovrig_scene::land_here(ctx.scene, ctx.session).unwrap();
        assert_eq!(targets(ctx.scene, hand), ["/Rig/_class_Arm"]);
        assert_eq!(
            ctx.session.history.undo(),
            Some("Remove inherit </Rig/_class_Ctrl> from rig.usda")
        );
        // A tap off the panel passes through.
        assert!(!tool
            .on_gesture(&mut ctx, &tap(Vec2::new(900.0, 400.0)))
            .unwrap());
    }

    #[test]
    fn a_tap_on_another_variant_shows_it_and_undo_goes_back() {
        let (mut scene, mut session, hand) = hand();
        let set = NewArc {
            kind: ArcKind::VariantSet,
            target: "look".into(),
            variants: vec!["red".into(), "blue".into()],
            ..NewArc::default()
        };
        scene
            .apply(&Transaction {
                label: "Add".into(),
                commands: vec![Command::AddArc {
                    prim: hand,
                    arc: set,
                }],
            })
            .unwrap();
        session.history.record("Add");
        let shown = |scene: &mut dyn Scene| -> Vec<String> {
            let on = scene.variants(hand).into_iter().filter(|v| v.selected);
            on.map(|v| v.name).collect()
        };
        assert_eq!(shown(&mut scene), ["red"]);
        let mut tool = tool();
        let view = view();
        let count = line_count(&mut scene, &session);
        let panel = place(pane(), count);
        let mut ctx = ToolContext {
            session: &mut session,
            scene: &mut scene,
            view: &view,
        };
        // The set's name, then red, then blue.
        let blue = centre(line_rect(panel, 2));
        assert!(tool.on_gesture(&mut ctx, &tap(blue)).unwrap());
        ovrig_scene::land_here(ctx.scene, ctx.session).unwrap();
        assert_eq!(shown(ctx.scene), ["blue"]);
        assert_eq!(ctx.session.history.undo(), Some("Set look to blue"));
        ctx.scene.undo().unwrap();
        assert_eq!(shown(ctx.scene), ["red"]);
        // The one shown already is no edit: the next undo is an older one.
        let red = centre(line_rect(panel, 1));
        assert!(tool.on_gesture(&mut ctx, &tap(red)).unwrap());
        assert!(ctx.session.outbox.is_empty());
        assert_eq!(ctx.session.history.undo(), Some("Add"));

        let menu = tool.menu_items(ctx.session);
        let ring = menu[0]
            .children
            .iter()
            .find(|i| i.label == "Variants of look")
            .unwrap();
        let labels: Vec<&str> = ring.children.iter().map(|i| i.label.as_str()).collect();
        assert_eq!(labels, ["red (current)", "blue"]);
        assert!(tool.on_command(&mut ctx, &ring.children[1].id).unwrap());
        ovrig_scene::land_here(ctx.scene, ctx.session).unwrap();
        assert_eq!(shown(ctx.scene), ["blue"]);
    }

    #[test]
    fn a_long_asset_leaves_room_for_its_prim_and_offset() {
        let long = CompositionArc {
            asset: "../../assets/characters/biped/rigs/hand_left_v012.usda".into(),
            target: "/Character/Rig/Hands/Hand_L".into(),
            offset: 5.0,
            scale: 2.0,
            ..arc(0, "shot.usda", ArcKind::Reference, "")
        };
        assert_eq!(
            lines(std::slice::from_ref(&long), &[]),
            [
                Line::Layer("shot.usda".into()),
                Line::Arc(0),
                Line::Place(0)
            ]
        );
        let row = row_text(&long, 180.0);
        assert!(row.ends_with("hand_left_v012.usda@"), "{row}");
        assert!(font::width(&row, 13.0) <= 180.0);
        let place = place_text(&long, 240.0);
        assert!(
            place.ends_with("Hand_L> (offset = 5; scale = 2)"),
            "{place}"
        );
        assert!(font::width(&place, 13.0) <= 240.0);
        // A tap on either row says it all.
        let panel = place_of(3);
        let arcs = [long];
        for line in [1, 2] {
            let at = centre(line_rect(panel, line));
            assert_eq!(hit(panel, &arcs, &[], 0, at), Some(Hit::Arc(0)));
        }
    }

    fn place_of(lines: usize) -> Rect {
        place(pane(), lines)
    }

    #[test]
    fn a_target_typed_without_a_slash_is_told_it_needs_one() {
        let inherit = NewArc {
            kind: ArcKind::Inherit,
            target: "_class_Ctrl".into(),
            ..NewArc::default()
        };
        let why = inherit.checked("/Rig/Arm_L/hand_ctl").unwrap_err();
        assert!(why.contains("must start with /"), "{why}");
        assert!(!why.contains("cycle"), "{why}");
        let below = NewArc {
            target: "./Child".into(),
            ..inherit
        };
        let why = below.checked("/Rig/Arm_L/hand_ctl").unwrap_err();
        assert!(why.contains("cycle"), "{why}");
    }
}
