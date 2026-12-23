//! Picker.
//!
//! The rig's control pickers, drawn straight into the viewport. A picker is
//! scene data: `RigExecPicker` prims with one panel per tab and one button
//! per control, read through [`Scene::pickers`]. Each panel is a tab hanging
//! off a small round handle (see [`hover`]); everywhere that is not a
//! button or a handle still belongs to the viewport, so picking, marquees,
//! gizmos and camera moves work around the tabs as usual. A tab draws its
//! buttons and nothing behind them: no frame and no background, so the
//! scene shows through between them.
//!
//! Only buttons whose controls the rig has are drawn, and a limb shows only
//! the half (IK or FK) its dial is driving; between the two, both show.
//! A tap selects the button's controls (Shift toggles, Ctrl or the eraser
//! removes, Alt brings the mirrored button's controls along), a drag that
//! starts on a button box-selects within the tab by intersection, and a
//! switch button steps its attribute to the next named value, keyed in the
//! animate workspace. Buttons whose controls are all selected light up.
//! Zero Ctrls clears the authored pose of the selected controls (the whole
//! rig when none is selected), their keys over the whole timeline with it,
//! as one undo step, and says how much that was. Ctrl Vis hides or shows
//! the rig's controls, ticked while they show.
//!
//! A name too long for its button is drawn smaller, and the button wider
//! where there is room beside it; under the pointer a button says its whole
//! name and what it selects. The wheel over a tab scales the tab.
//!
//! P shows or hides the picker.
//!
//! Replaces: pickerModel, pickerScene, pickerUI, pickerHoverModel, pickerHoverUI.

pub mod hover;

use crate::{ikfk, pose, switch_keys, Tool, ToolContext, ToolInfo};
use hover::{Layout, TabLayout, HANDLE_RADIUS, KNOB_RADIUS};
use ovrig_core::{Command, SelectMode, Session, Transaction};
use ovrig_input::Gesture;
use ovrig_overlay::{layers, theme, MenuItem};
use ovrig_scene::Scene;
use ovrig_types::draw::DrawList;
use ovrig_types::{
    CurveSource, Modifiers, PathId, Picker, PickerButton, PickerButtonKind, PointerDevice, Rect,
    Result, Rgba, Vec2,
};
use ovrig_viewport::Viewport;
use std::collections::HashMap;

/// The tool's catalogue entry.
pub const INFO: ToolInfo = ToolInfo {
    id: "picker",
    name: "Picker",
    workspaces: &["animate"],
    surface: "Tabs of buttons drawn in the viewport, each hanging off a handle; P shows them",
    milestone: 2,
    replaces: "pickerModel, pickerScene, pickerUI, pickerHoverModel, pickerHoverUI",
};

/// The tool.
pub fn tool() -> Box<dyn Tool> {
    Box::new(PickerTool::default())
}

/// Commands the picker runs. A command button naming anything else is
/// drawn faint and does nothing but say so, until its command lands.
pub const IMPLEMENTED_COMMANDS: &[&str] = &["zero_ctrls", "ctrl_vis"];

/// Commands that are toggles, drawn with a box ticked while what they
/// control is on.
pub const TOGGLE_COMMANDS: &[&str] = &["ctrl_vis"];

/// A button's text: its own, or for a command button with none, the
/// command in title case (`zero_ctrls` reads "Zero Ctrls").
pub fn button_text(button: &PickerButton) -> String {
    if !button.text.is_empty() || button.kind != PickerButtonKind::Command {
        return button.text.clone();
    }
    button
        .command
        .split('_')
        .filter(|w| !w.is_empty())
        .map(|w| {
            let mut chars = w.chars();
            chars
                .next()
                .map(|c| c.to_uppercase().chain(chars).collect::<String>())
                .unwrap_or_default()
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// What Zero Ctrls cleared.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Zeroed {
    /// How many controls and joints had something authored to clear.
    pub controls: usize,
    /// The keys that went, over the whole timeline.
    pub keys: usize,
    /// The keys that stay in other layers, under the rest value.
    pub kept: usize,
    /// Nothing was selected, so it was the whole rig.
    pub whole: bool,
}

impl Zeroed {
    /// What the notice says.
    pub fn text(&self) -> String {
        let count = |n: usize, one: &str| match n {
            1 => format!("1 {one}"),
            n => format!("{n} {one}s"),
        };
        let who = if self.whole {
            "the whole rig, as nothing was selected"
        } else {
            "the selection"
        };
        if self.controls == 0 {
            return format!("Nothing to zero on {who}");
        }
        let controls = count(self.controls, "control");
        let mut text = if self.keys == 0 {
            format!("Zeroed {controls} on {who}")
        } else {
            let keys = count(self.keys, "key");
            format!("Zeroed {controls} and removed {keys}, at every frame, on {who}")
        };
        if self.kept > 0 {
            let keys = count(self.kept, "key");
            text.push_str(&format!(
                ". {keys} in other layers no longer show{}",
                if self.kept == 1 { "s" } else { "" }
            ));
        }
        text + ". Undo brings them back"
    }
}

/// Whether the keys an attribute shows are all in layers other than the
/// edit target, so taking it to rest hides them and removes none.
fn kept_elsewhere(scene: &mut dyn Scene, prim: PathId, attribute: PathId) -> bool {
    let Ok(path) = scene.path_text(attribute) else {
        return false;
    };
    let name = path.rsplit('.').next().unwrap_or_default();
    let stacks = scene.opinion_stacks(prim);
    let mut keyed = stacks
        .iter()
        .filter(|o| o.key == name && (o.samples > 0 || o.spline))
        .peekable();
    keyed.peek().is_some() && !keyed.any(|o| o.edit_target)
}

/// Zero Ctrls: clears every authored pose channel of the selected controls
/// and joints, or of every control under `rig` when none of them is
/// selected, as one undo step. Clearing rather than setting zero returns
/// each channel to what the rig says, which is 1 for scale and the rig's
/// own default for a space or a foot roll; a keyed channel loses its keys
/// at every frame. Nothing is recorded when nothing was authored.
pub fn zero_controls(scene: &mut dyn Scene, session: &mut Session, rig: PathId) -> Result<Zeroed> {
    let controls = scene.controls(rig);
    let posed = pose::posed_prims(scene);
    let picked: Vec<PathId> = session
        .selection
        .items()
        .iter()
        .copied()
        .filter(|p| posed.contains(p))
        .collect();
    let mut zeroed = Zeroed {
        whole: picked.is_empty(),
        ..Zeroed::default()
    };
    let prims = if picked.is_empty() { controls } else { picked };
    let mut commands = Vec::new();
    for prim in &prims {
        let channels = scene.pose_channels(*prim, true);
        zeroed.controls += usize::from(!channels.is_empty());
        for attribute in channels {
            let keys = scene
                .curve(attribute)
                .filter(|info| info.source != CurveSource::None)
                .map_or(0, |info| info.key_count as usize);
            if keys > 0 && kept_elsewhere(scene, *prim, attribute) {
                zeroed.kept += keys;
            } else {
                zeroed.keys += keys;
            }
            commands.push(Command::Rest { attribute });
        }
    }
    if commands.is_empty() {
        return Ok(zeroed);
    }
    let label = match zeroed.controls {
        1 => "Zero control".to_string(),
        n => format!("Zero {n} controls"),
    };
    scene.apply(&Transaction {
        label: label.clone(),
        commands,
    })?;
    session.history.record(label);
    Ok(zeroed)
}

/// The smallest a button's text is drawn, in pixels.
const MIN_TEXT: f32 = 6.0;

/// The size a button too narrow for its text is widened for, in pixels.
const READ_TEXT: f32 = 7.0;

/// The size of the label under the pointer, in pixels.
const LABEL_TEXT: f32 = 12.0;

/// Margin around a panel's buttons, in panel units.
pub const CONTENT_MARGIN: f32 = 12.0;

/// Which half of a limb its IK/FK dial is driving.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LimbMode {
    /// The FK half (dial at 0).
    Fk,
    /// The IK half (dial at 1).
    Ik,
    /// Mid-blend: both halves show.
    Blend,
}

/// The mode a dial value means.
pub fn limb_mode(value: f64) -> LimbMode {
    if value >= 0.999 {
        LimbMode::Ik
    } else if value <= 0.001 {
        LimbMode::Fk
    } else {
        LimbMode::Blend
    }
}

/// Each dial the picker's buttons name, with the mode it reads now.
pub type Modes = HashMap<PathId, LimbMode>;

/// Reads every dial the picker's buttons name.
pub fn modes(scene: &dyn Scene, picker: &Picker) -> Modes {
    let mut out = Modes::new();
    for button in &picker.buttons {
        let dial = button.mode_dial;
        if dial.is_valid() && !out.contains_key(&dial) {
            if let Some(value) = scene.attribute_value(dial).and_then(|v| v.first().copied()) {
                out.insert(dial, limb_mode(value));
            }
        }
    }
    out
}

/// True for a button that is drawn and never clicked: a backdrop, or a
/// command the picker does not run yet.
pub fn is_decoration(button: &PickerButton) -> bool {
    match button.kind {
        PickerButtonKind::Decoration => true,
        PickerButtonKind::Command => !IMPLEMENTED_COMMANDS.contains(&button.command.as_str()),
        PickerButtonKind::Select | PickerButtonKind::Switch => false,
    }
}

/// True for a button that names a command the picker does not run.
pub fn is_inert(button: &PickerButton) -> bool {
    button.kind == PickerButtonKind::Command && is_decoration(button)
}

fn shows_half(button: &PickerButton, modes: &Modes) -> bool {
    if button.mode.is_empty() || !button.mode_dial.is_valid() {
        return true;
    }
    match modes.get(&button.mode_dial) {
        Some(LimbMode::Ik) => button.mode == "ik",
        Some(LimbMode::Fk) => button.mode == "fk",
        _ => true,
    }
}

/// Widgets (switches, commands) sit above the depth stack: they are chrome,
/// not anatomy.
fn is_widget(button: &PickerButton) -> bool {
    matches!(
        button.kind,
        PickerButtonKind::Switch | PickerButtonKind::Command
    ) || button.shape == "widgetControl"
}

/// A panel's buttons to draw, in painter order (depth, widgets last).
///
/// Left out: buttons whose controls the rig lacks, the inactive half of a
/// limb, an alternate-state button that carries no mode, and sliders, which
/// are not drawn until they are sliders.
pub fn visible<'a>(picker: &'a Picker, panel: usize, modes: &Modes) -> Vec<&'a PickerButton> {
    let mut out: Vec<&PickerButton> = picker
        .buttons
        .iter()
        .filter(|b| b.panel == panel)
        .filter(|b| !(b.alternate && b.mode.is_empty()))
        .filter(|b| is_decoration(b) || b.live)
        .filter(|b| b.shape != "slider")
        .filter(|b| shows_half(b, modes))
        .collect();
    out.sort_by(|a, b| {
        is_widget(a).cmp(&is_widget(b)).then(
            a.depth
                .partial_cmp(&b.depth)
                .unwrap_or(std::cmp::Ordering::Equal),
        )
    });
    out
}

fn bounds(button: &PickerButton) -> Rect {
    Rect::from_xywh(
        button.position.x,
        button.position.y,
        button.size.x,
        button.size.y,
    )
}

/// The clickable button under a panel-unit point, topmost first. The hit
/// test is the bounding box: a fingertip button can be 6 units across.
pub fn hit<'a>(
    picker: &'a Picker,
    panel: usize,
    modes: &Modes,
    point: Vec2,
) -> Option<&'a PickerButton> {
    visible(picker, panel, modes)
        .into_iter()
        .rev()
        .find(|b| !is_decoration(b) && b.live && bounds(b).contains(point))
}

/// The clickable button under a panel-unit point that is only as wide as
/// that because its text is ([`reach`]). Any button's own box comes first.
fn hit_widened<'a>(
    scene: &dyn Scene,
    picker: &'a Picker,
    panel: usize,
    modes: &Modes,
    point: Vec2,
    scale: f32,
) -> Option<&'a PickerButton> {
    let buttons = visible(picker, panel, modes);
    (0..buttons.len()).rev().find_map(|i| {
        let button = buttons[i];
        let takes = !is_decoration(button)
            && button.live
            && point.y >= button.position.y
            && point.y <= button.position.y + button.size.y;
        (takes && reach(scene, &buttons, i, scale).contains(point)).then_some(button)
    })
}

/// The inert command button under a panel-unit point: a tap on it is no
/// pick of what is behind.
pub fn inert_at<'a>(
    picker: &'a Picker,
    panel: usize,
    modes: &Modes,
    point: Vec2,
) -> Option<&'a PickerButton> {
    visible(picker, panel, modes)
        .into_iter()
        .rev()
        .find(|b| is_inert(b) && bounds(b).contains(point))
}

/// Selecting buttons whose box touches a marquee between two panel-unit
/// corners. Touching, not enclosing, so long thin buttons are easy to catch.
pub fn within<'a>(
    picker: &'a Picker,
    panel: usize,
    modes: &Modes,
    a: Vec2,
    b: Vec2,
) -> Vec<&'a PickerButton> {
    let (lo, hi) = (
        Vec2::new(a.x.min(b.x), a.y.min(b.y)),
        Vec2::new(a.x.max(b.x), a.y.max(b.y)),
    );
    visible(picker, panel, modes)
        .into_iter()
        .filter(|b| b.kind == PickerButtonKind::Select && b.live)
        .filter(|b| {
            let r = bounds(b);
            r.min.x <= hi.x && r.max.x >= lo.x && r.min.y <= hi.y && r.max.y >= lo.y
        })
        .collect()
}

/// Buttons whose controls are all selected: the highlight. All, not any,
/// so a "select every finger" button stays dark when one finger is picked.
pub fn buttons_for<'a>(picker: &'a Picker, selected: &[PathId]) -> Vec<&'a PickerButton> {
    if selected.is_empty() {
        return Vec::new();
    }
    picker
        .buttons
        .iter()
        .filter(|b| !b.controls.is_empty() && b.controls.iter().all(|c| selected.contains(c)))
        .collect()
}

/// The box a panel is drawn in, in panel units: its buttons plus a margin,
/// not its declared size, which a split-out picker often gets wrong.
pub fn content_box(picker: &Picker, panel: usize) -> Rect {
    let mut boxes = picker
        .buttons
        .iter()
        .filter(|b| b.panel == panel)
        .map(bounds);
    let Some(first) = boxes.next() else {
        let size = picker
            .panels
            .get(panel)
            .map_or(Vec2::new(1.0, 1.0), |p| p.size);
        return Rect::from_xywh(0.0, 0.0, size.x.max(1.0), size.y.max(1.0));
    };
    let (lo, hi) = boxes.fold((first.min, first.max), |(lo, hi), r| {
        (
            Vec2::new(lo.x.min(r.min.x), lo.y.min(r.min.y)),
            Vec2::new(hi.x.max(r.max.x), hi.y.max(r.max.y)),
        )
    });
    Rect::from_xywh(
        lo.x - CONTENT_MARGIN,
        lo.y - CONTENT_MARGIN,
        (hi.x - lo.x + 2.0 * CONTENT_MARGIN).max(1.0),
        (hi.y - lo.y + 2.0 * CONTENT_MARGIN).max(1.0),
    )
}

/// The label naming the value a switch's attribute holds: label `i` names
/// value `i`.
pub fn label_for(button: &PickerButton, value: f64) -> Option<&str> {
    let index = value.round();
    if index < 0.0 {
        return None;
    }
    button
        .attribute_labels
        .get(index as usize)
        .map(String::as_str)
}

/// The value a tap on a switch writes, and its label: one step past the
/// value there now, wrapping.
pub fn next_value(button: &PickerButton, value: f64) -> Option<(f64, &str)> {
    let labels = &button.attribute_labels;
    if labels.is_empty() {
        return None;
    }
    let here = label_for(button, value).map_or(0, |label| {
        labels.iter().position(|l| l == label).unwrap_or(0)
    });
    let next = (here + 1) % labels.len();
    Some((next as f64, labels[next].as_str()))
}

/// How a tap or marquee changes the selection: Ctrl or the eraser removes,
/// Shift toggles, otherwise it replaces.
pub fn select_mode(device: PointerDevice, modifiers: Modifiers) -> SelectMode {
    if device == PointerDevice::Eraser || modifiers.ctrl {
        SelectMode::Remove
    } else if modifiers.shift {
        SelectMode::Toggle
    } else {
        SelectMode::Replace
    }
}

/// The button a picker names as another's mirror, where the rig has its
/// controls.
fn twin<'a>(picker: &'a Picker, button: &PickerButton) -> Option<&'a PickerButton> {
    if !button.mirror.is_valid() {
        return None;
    }
    let twin = picker.buttons.iter().find(|b| b.prim == button.mirror)?;
    twin.live.then_some(twin)
}

/// What a button is called in full: the control it selects, or its text
/// where it selects several.
pub fn button_name(scene: &dyn Scene, button: &PickerButton) -> String {
    let leaf = |id: PathId| {
        let path = scene.path_text(id).unwrap_or_default();
        path.rsplit('/').next().unwrap_or("").to_string()
    };
    let text = button_text(button);
    if button.kind == PickerButtonKind::Select {
        return match (&button.controls[..], text.is_empty()) {
            ([control], _) => leaf(*control),
            (_, false) => text,
            (_, true) => leaf(button.prim),
        };
    }
    if text.is_empty() {
        let path = leaf(button.attribute);
        return path.replace(".avars:", " ").replace('.', " ");
    }
    text
}

/// What the label under the pointer says of a button: its text, and what a
/// tap on it does.
fn hover_text(scene: &dyn Scene, button: &PickerButton) -> String {
    let name = button_name(scene, button);
    match button.kind {
        PickerButtonKind::Select => match button.controls.len() {
            1 if button.text.is_empty() || button.text == name => name,
            1 => format!("{}: {name}", button.text),
            n => format!("{name}: {n} controls"),
        },
        PickerButtonKind::Switch => {
            format!("{name}: {}", button.attribute_labels.join(" / "))
        }
        _ => name,
    }
}

/// The controls some buttons select, with their mirrored buttons' controls
/// when `mirror` (Alt) is held.
pub fn targets(picker: &Picker, buttons: &[&PickerButton], mirror: bool) -> Vec<PathId> {
    let mut out: Vec<PathId> = Vec::new();
    let mut push = |ids: &[PathId]| {
        for id in ids {
            if !out.contains(id) {
                out.push(*id);
            }
        }
    };
    for button in buttons {
        push(&button.controls);
        if let Some(twin) = twin(picker, button).filter(|_| mirror) {
            push(&twin.controls);
        }
    }
    out
}

/// The claim of the mark at `handle` that a tab hangs off.
fn mark(handle: Vec2) -> Rect {
    let r = HANDLE_RADIUS + hover::HANDLE_SLOP;
    Rect::from_xywh(handle.x - r, handle.y - r, 2.0 * r, 2.0 * r)
}

/// Whether a claim is that of a tab's mark, by its size: another tool that
/// looks for room leaves the mark in reach.
pub(crate) fn is_mark(claim: &Rect) -> bool {
    let size = mark(Vec2::default());
    let same = |a: f32, b: f32| (a - b).abs() < 0.01;
    same(claim.width(), size.width()) && same(claim.height(), size.height())
}

#[cfg(test)]
pub(crate) fn marks_at(handles: &[Vec2]) -> Vec<Rect> {
    handles.iter().copied().map(mark).collect()
}

/// One tab's geometry this frame.
#[derive(Clone, Debug)]
struct Tab {
    picker: usize,
    panel: usize,
    key: String,
    content: Rect,
}

#[derive(Clone, Debug)]
enum Drag {
    Move {
        key: String,
        start: Vec2,
        from: Vec2,
    },
    Scale {
        key: String,
        start: Vec2,
        from: f32,
    },
    Fade {
        key: String,
        start: Vec2,
        from: f32,
    },
    FadeAll {
        start: Vec2,
        from: f32,
    },
    Marquee {
        picker: usize,
        panel: usize,
        key: String,
        start: Vec2,
        end: Vec2,
        mode: SelectMode,
        mirror: bool,
    },
}

/// What is under a viewport point.
#[derive(Clone, Debug, PartialEq)]
enum Target {
    Knob,
    Handle(String),
    Button {
        picker: usize,
        panel: usize,
        key: String,
        button: usize,
    },
    /// A command button nothing runs, by its name.
    Inert(String),
}

/// The picker tool's state.
#[derive(Debug, Default)]
pub struct PickerTool {
    pickers: Vec<Picker>,
    epoch: Option<u64>,
    /// Where the tabs sit, and whether the picker shows.
    pub layout: Layout,
    drag: Option<Drag>,
    hovered: Option<String>,
    /// The button under the pointer and where the pointer is.
    over: Option<(usize, usize, Vec2)>,
    /// The picker one of whose tabs the pointer was last seen over: it has
    /// the number keys, also after one has folded that tab away.
    pointed: Option<usize>,
    /// What was drawn over the pane ahead of the tabs this frame, the graph
    /// editor's panel: the pointer there is not on a tab behind it.
    covered: Vec<Rect>,
    /// The tool's own claims of the last frame: every other panel is drawn
    /// over the picker, before it or after it.
    own: Vec<Rect>,
    /// Whether each toggle-carrying picker's rig shows its controls, and
    /// the structure epoch, time and edit that was read at.
    shown: HashMap<PathId, bool>,
    shown_at: Option<(u64, u64, u64)>,
}

impl PickerTool {
    /// The pickers as last read from the scene.
    pub fn pickers(&self) -> &[Picker] {
        &self.pickers
    }

    fn refresh(&mut self, scene: &mut dyn Scene, session: &Session) {
        if self.epoch != Some(session.structure_epoch) {
            self.pickers = scene.pickers();
            self.over = None;
            self.pointed = None;
            self.epoch = Some(session.structure_epoch);
        }
    }

    /// Reads, for each picker with a Ctrl Vis button, whether its rig's
    /// controls show, again when the rig's structure or the time changes.
    fn refresh_shown(&mut self, scene: &mut dyn Scene, session: &Session) {
        let at = (
            session.structure_epoch,
            session.time().to_bits(),
            session.history.changes(),
        );
        if self.shown_at == Some(at) {
            return;
        }
        self.shown_at = Some(at);
        self.shown.clear();
        for picker in &self.pickers {
            let toggles = picker.buttons.iter().any(|b| {
                b.kind == PickerButtonKind::Command && TOGGLE_COMMANDS.contains(&b.command.as_str())
            });
            if toggles && !self.shown.contains_key(&picker.rig) {
                self.shown
                    .insert(picker.rig, scene.controls_visible(picker.rig));
            }
        }
    }

    /// The controls Ctrl+A takes: those the pickers' buttons select, less
    /// the half of a limb that is not driving it; in a file with no picker,
    /// every control that is drawn.
    fn live_controls(&mut self, scene: &mut dyn Scene) -> Vec<PathId> {
        if self.pickers.is_empty() {
            let mut controls = scene.controls(PathId::INVALID);
            controls.retain(|c| scene.control_drawn(*c));
            return controls;
        }
        let mut out = Vec::new();
        for picker in &self.pickers {
            let modes = modes(scene, picker);
            for panel in 0..picker.panels.len() {
                let mut buttons = visible(picker, panel, &modes);
                buttons.retain(|b| b.kind == PickerButtonKind::Select && b.live);
                for id in targets(picker, &buttons, false) {
                    if !out.contains(&id) {
                        out.push(id);
                    }
                }
            }
        }
        out
    }

    /// Opens panel `n`, counted from 1, of the picker under the pointer and
    /// folds its others. Returns false with the pointer over none.
    fn show_panel(&mut self, session: &mut Session, n: usize) -> bool {
        let Some(picker) = self.pointed.and_then(|p| self.pickers.get(p)) else {
            return false;
        };
        if !self.layout.enabled {
            return false;
        }
        if n == 0 || n > picker.panels.len() {
            session.said = Some(format!("{} has no panel {n}", picker.label));
            return true;
        }
        for (i, panel) in picker.panels.iter().enumerate() {
            let key = hover::tab_key(&picker.label, &panel.label);
            if let Some(tab) = self.layout.tabs.get_mut(&key) {
                tab.collapsed = i + 1 != n;
            }
        }
        self.over = None;
        true
    }

    fn run(&mut self, ctx: &mut ToolContext<'_>, rig: PathId, command: &str) -> Result<()> {
        match command {
            "zero_ctrls" => {
                let zeroed = zero_controls(ctx.scene, ctx.session, rig)?;
                ctx.session.said = Some(zeroed.text());
            }
            "ctrl_vis" => {
                let shown = ctx.scene.controls_visible(rig);
                ctx.scene.set_controls_visible(rig, !shown)?;
                self.shown.insert(rig, ctx.scene.controls_visible(rig));
                // No undo step, but whatever draws the controls has to read
                // them again.
                ctx.session.history.touch();
            }
            _ => {}
        }
        Ok(())
    }

    /// Lays the tabs out for a viewport `rect`, in viewport-local pixels.
    fn tabs(&mut self, rect: Rect) -> Vec<Tab> {
        let view = Vec2::new(rect.width(), rect.height());
        let mut tabs = Vec::new();
        let mut fresh = Vec::new();
        for (p, picker) in self.pickers.iter().enumerate() {
            for (n, panel) in picker.panels.iter().enumerate() {
                let key = hover::tab_key(&picker.label, &panel.label);
                let content = content_box(picker, n);
                fresh.push((key.clone(), hover::fit_scale(content.height(), view.y)));
                tabs.push(Tab {
                    picker: p,
                    panel: n,
                    key,
                    content,
                });
            }
        }
        self.layout.ensure(&fresh);
        let sizes: HashMap<String, Vec2> = tabs
            .iter()
            .filter_map(|t| {
                self.layout.tabs.get(&t.key).map(|l| {
                    (
                        t.key.clone(),
                        Vec2::new(t.content.width() * l.scale, t.content.height() * l.scale),
                    )
                })
            })
            .collect();
        // While a handle is dragged it goes where the pointer says.
        let dragging = match &self.drag {
            Some(Drag::Move { key, .. }) => Some(key.clone()),
            _ => None,
        };
        for (key, tab) in &mut self.layout.tabs {
            if dragging.as_ref() != Some(key) {
                tab.place(view, sizes.get(key).copied());
            }
        }
        tabs
    }

    fn local(rect: Rect, point: Vec2) -> Vec2 {
        point - rect.min
    }

    /// Whether another tool's panel, drawn before or after the picker, is
    /// over it at `at`.
    fn is_covered(&self, session: &Session, at: Vec2) -> bool {
        let after = session.panels.iter().filter(|r| !self.own.contains(r));
        self.covered.iter().chain(after).any(|r| r.contains(at))
    }

    fn target(&mut self, scene: &dyn Scene, rect: Rect, point: Vec2) -> Option<Target> {
        let local = Self::local(rect, point);
        let tabs = self.tabs(rect);
        let view = Vec2::new(rect.width(), rect.height());
        if !tabs.is_empty() && hover::hits_knob(view, local) {
            return Some(Target::Knob);
        }
        for tab in &tabs {
            if self
                .layout
                .tabs
                .get(&tab.key)
                .is_some_and(|l| l.hits_handle(local))
            {
                return Some(Target::Handle(tab.key.clone()));
            }
        }
        for tab in tabs.iter().rev() {
            let Some(layout) = self.layout.tabs.get(&tab.key) else {
                continue;
            };
            if layout.collapsed {
                continue;
            }
            let picker = &self.pickers[tab.picker];
            let modes = modes(scene, picker);
            let at = layout.to_panel(tab.content.min, local);
            if let Some(button) = hit(picker, tab.panel, &modes, at)
                .or_else(|| hit_widened(scene, picker, tab.panel, &modes, at, layout.scale))
            {
                let index = picker
                    .buttons
                    .iter()
                    .position(|b| std::ptr::eq(b, button))
                    .unwrap_or(0);
                return Some(Target::Button {
                    picker: tab.picker,
                    panel: tab.panel,
                    key: tab.key.clone(),
                    button: index,
                });
            }
            if let Some(button) = inert_at(picker, tab.panel, &modes, at) {
                return Some(Target::Inert(button_text(button)));
            }
        }
        None
    }

    /// The tab whose handle or buttons' box is under a point, the gaps
    /// between the buttons with it: what the wheel goes to. With the place
    /// of its picker.
    fn tab_at(&mut self, rect: Rect, point: Vec2) -> Option<(usize, String)> {
        let local = Self::local(rect, point);
        let tabs = self.tabs(rect);
        tabs.iter().rev().find_map(|tab| {
            let layout = self.layout.tabs.get(&tab.key)?;
            let on = layout.hits_handle(local)
                || (!layout.collapsed
                    && tab
                        .content
                        .contains(layout.to_panel(tab.content.min, local)));
            on.then(|| (tab.picker, tab.key.clone()))
        })
    }

    /// The label naming the button under the pointer, beside it.
    fn draw_label(&self, list: &mut DrawList, scene: &dyn Scene, rect: Rect) {
        let Some((picker, button, at)) = self.over.filter(|_| self.drag.is_none()) else {
            return;
        };
        let Some(button) = self.pickers.get(picker).and_then(|p| p.buttons.get(button)) else {
            return;
        };
        let text = hover_text(scene, button);
        let size = Vec2::new(
            ovrig_types::font::width(&text, LABEL_TEXT) + 12.0,
            LABEL_TEXT + 8.0,
        );
        // Under the pointer, or over it at the foot of the pane.
        let below = at.y + 18.0;
        let y = if below + size.y > rect.max.y {
            at.y - size.y - 6.0
        } else {
            below
        };
        let x = at.x.min(rect.max.x - size.x - 4.0).max(rect.min.x + 4.0);
        let area = Rect::from_xywh(x, y, size.x, size.y);
        list.rect(area, 4.0, theme::PANEL, theme::LINE, layers::HUD + 1);
        list.text(
            Vec2::new(x + 6.0, y + 4.0),
            LABEL_TEXT,
            theme::TEXT,
            &text,
            layers::HUD + 2,
        );
    }

    fn press(
        &mut self,
        ctx: &mut ToolContext<'_>,
        picker: usize,
        button: usize,
        mode: SelectMode,
        mirror: bool,
    ) -> Result<()> {
        let picker = &self.pickers[picker];
        let b = &picker.buttons[button];
        match b.kind {
            PickerButtonKind::Select => {
                let ids = targets(picker, &[b], mirror);
                ctx.session.selection.apply(mode, &ids);
                if mirror && twin(picker, b).is_none() {
                    ctx.session.said = Some(format!("No mirror for {}", button_name(ctx.scene, b)));
                }
            }
            PickerButtonKind::Switch => {
                // An IK/FK dial matches, then switches, as one step, so the
                // limb holds its pose. A rig that published nothing to match
                // with gets the plain toggle below, as the old picker did.
                // A dial that is a proxy names its source, and every limb
                // that source switches switches with it, each matched.
                if b.attribute_labels.len() <= 2 {
                    let source = ctx.scene.avar_source(b.attribute);
                    let limbs: Vec<_> = ctx
                        .scene
                        .limbs()
                        .into_iter()
                        .filter(|l| l.switch_attribute == source)
                        .collect();
                    if !limbs.is_empty()
                        && ikfk::switch_limbs(ctx.scene, ctx.session, &limbs).is_ok()
                    {
                        return Ok(());
                    }
                }
                let now = ctx
                    .scene
                    .attribute_value(b.attribute)
                    .and_then(|v| v.first().copied())
                    .unwrap_or(0.0);
                let Some((value, label)) = next_value(b, now) else {
                    return Ok(());
                };
                let name = if b.text.is_empty() {
                    let path = ctx.scene.path_text(b.attribute).unwrap_or_default();
                    path.rsplit('/').next().unwrap_or("switch").to_string()
                } else {
                    b.text.clone()
                };
                let label = format!("{name}: {label}");
                let switched = switch_keys::Switched {
                    switch: b.attribute,
                    values: vec![(b.attribute, value)],
                };
                let commands = switch_keys::commands(ctx.scene, ctx.session, &[switched]);
                ctx.scene.apply(&Transaction {
                    label: label.clone(),
                    commands,
                })?;
                ctx.session.history.record(label);
            }
            PickerButtonKind::Command => {
                let (rig, command) = (picker.rig, b.command.clone());
                self.run(ctx, rig, &command)?;
            }
            PickerButtonKind::Decoration => {}
        }
        Ok(())
    }

    fn finish_marquee(&mut self, ctx: &mut ToolContext<'_>) {
        let Some(Drag::Marquee {
            picker,
            panel,
            key,
            start,
            end,
            mode,
            mirror,
        }) = self.drag.take()
        else {
            return;
        };
        let Some(layout) = self.layout.tabs.get(&key).copied() else {
            return;
        };
        let rect = ctx.view.rect;
        let picker = &self.pickers[picker];
        let origin = content_box(picker, panel).min;
        let a = layout.to_panel(origin, Self::local(rect, start));
        let b = layout.to_panel(origin, Self::local(rect, end));
        let modes = modes(ctx.scene, picker);
        let found = within(picker, panel, &modes, a, b);
        let ids = targets(picker, &found, mirror);
        ctx.session.selection.apply(mode, &ids);
    }

    fn cancel(&mut self) -> bool {
        let Some(drag) = self.drag.take() else {
            return false;
        };
        match drag {
            Drag::Move { key, from, .. } => {
                if let Some(tab) = self.layout.tabs.get_mut(&key) {
                    tab.handle = from;
                }
            }
            Drag::Scale { key, from, .. } => {
                if let Some(tab) = self.layout.tabs.get_mut(&key) {
                    tab.scale = from;
                }
            }
            Drag::Fade { key, from, .. } => {
                if let Some(tab) = self.layout.tabs.get_mut(&key) {
                    tab.opacity = from;
                }
            }
            Drag::FadeAll { from, .. } => self.layout.opacity = from,
            Drag::Marquee { .. } => {}
        }
        true
    }

    fn drag_to(&mut self, point: Vec2) {
        let Some(drag) = self.drag.as_mut() else {
            return;
        };
        match drag {
            Drag::Move { key, start, from } => {
                if let Some(tab) = self.layout.tabs.get_mut(key) {
                    tab.moved(*from, point - *start);
                }
            }
            Drag::Scale { key, start, from } => {
                if let Some(tab) = self.layout.tabs.get_mut(key) {
                    tab.scaled(*from, point - *start);
                }
            }
            Drag::Fade { key, start, from } => {
                if let Some(tab) = self.layout.tabs.get_mut(key) {
                    tab.faded(*from, point.x - start.x);
                }
            }
            Drag::FadeAll { start, from } => self.layout.faded(*from, point.x - start.x),
            Drag::Marquee { end, .. } => *end = point,
        }
    }

    fn draw_tab(
        &self,
        list: &mut DrawList,
        claims: &mut Vec<Rect>,
        scene: &dyn Scene,
        selected: &[PathId],
        rect: Rect,
        tab: &Tab,
    ) {
        let Some(layout) = self.layout.tabs.get(&tab.key) else {
            return;
        };
        let alpha = self.layout.tab_opacity(&tab.key);
        let screen = |p: Vec2| {
            let l = layout.to_screen(tab.content.min, p);
            Vec2::new(l.x + rect.min.x, l.y + rect.min.y)
        };
        let handle = Vec2::new(layout.handle.x + rect.min.x, layout.handle.y + rect.min.y);
        let hovered = self.hovered.as_deref() == Some(tab.key.as_str());
        let ring = if hovered { theme::ACTIVE } else { theme::TEXT };
        list.disc(handle, HANDLE_RADIUS + 1.5, fade(ring, alpha), layers::HUD);
        list.disc(
            handle,
            HANDLE_RADIUS,
            fade(theme::PANEL, alpha.max(0.6)),
            layers::HUD,
        );
        if !layout.collapsed {
            list.disc(handle, 2.5, fade(theme::TEXT, alpha), layers::HUD);
        }
        claims.push(mark(handle));
        let picker = &self.pickers[tab.picker];
        if hovered {
            let name = match picker.panels.get(tab.panel) {
                Some(panel) if picker.panels.len() > 1 => {
                    format!("{} {}", picker.label, panel.label)
                }
                _ => picker.label.clone(),
            };
            // Beside the handle, or under it where the next tab's is.
            let end = layout.handle.x + HANDLE_RADIUS + 6.0 + ovrig_types::font::width(&name, 12.0);
            let crowded = self.layout.tabs.values().any(|other| {
                other.handle.x > layout.handle.x
                    && other.handle.x - HANDLE_RADIUS < end
                    && (other.handle.y - layout.handle.y).abs() < 2.0 * HANDLE_RADIUS
            });
            let at = if crowded {
                Vec2::new(handle.x - HANDLE_RADIUS, handle.y + HANDLE_RADIUS + 5.0)
            } else {
                Vec2::new(handle.x + HANDLE_RADIUS + 6.0, handle.y - 6.0)
            };
            list.text(at, 12.0, theme::TEXT, &name, layers::HUD);
        }
        if layout.collapsed {
            return;
        }
        // A tab has no background of its own: the panel's colour is for a
        // picker in a window, and here the scene shows between the buttons.
        let modes = modes(scene, picker);
        let lit = buttons_for(picker, selected);
        let buttons = visible(picker, tab.panel, &modes);
        for (index, &button) in buttons.iter().enumerate() {
            let r = reach(scene, &buttons, index, layout.scale);
            let on = lit.iter().any(|b| std::ptr::eq(*b, button));
            let checked = (button.kind == PickerButtonKind::Command
                && TOGGLE_COMMANDS.contains(&button.command.as_str()))
            .then(|| self.shown.get(&picker.rig).copied().unwrap_or(false));
            draw_button(list, scene, button, r, on, checked, alpha, layout, &screen);
            if is_inert(button) || (!is_decoration(button) && button.live) {
                claims.push(Rect {
                    min: screen(r.min),
                    max: screen(r.max),
                });
            }
        }
    }
}

fn fade(colour: Rgba, alpha: f32) -> Rgba {
    Rgba::new(colour.r, colour.g, colour.b, colour.a * alpha)
}

/// A button's outline in panel units, or `None` for a plain or rounded
/// rectangle with no rotation.
fn outline(button: &PickerButton) -> Option<Vec<Vec2>> {
    let (x, y) = (button.position.x, button.position.y);
    let (w, h) = (button.size.x, button.size.y);
    let at = |u: f32, v: f32| Vec2::new(x + u * w, y + v * h);
    let mut points = match button.shape.as_str() {
        "circle" | "ellipse" => (0..32)
            .map(|i| {
                let a = i as f32 / 32.0 * std::f32::consts::TAU;
                at(0.5 + 0.5 * a.cos(), 0.5 + 0.5 * a.sin())
            })
            .collect(),
        "hexagon" => vec![
            at(0.0, 0.5),
            at(0.25, 0.0),
            at(0.75, 0.0),
            at(1.0, 0.5),
            at(0.75, 1.0),
            at(0.25, 1.0),
        ],
        "triangle" => match button.direction.as_str() {
            "bottom" => vec![at(0.0, 0.0), at(1.0, 0.0), at(0.5, 1.0)],
            "left" => vec![at(1.0, 0.0), at(1.0, 1.0), at(0.0, 0.5)],
            "right" => vec![at(0.0, 0.0), at(1.0, 0.5), at(0.0, 1.0)],
            _ => vec![at(0.5, 0.0), at(1.0, 1.0), at(0.0, 1.0)],
        },
        "trapezoid" => {
            let l = button.slope_left.clamp(0.0, 0.5);
            let r = button.slope_right.clamp(0.0, 0.5);
            vec![at(l, 0.0), at(1.0 - r, 0.0), at(1.0, 1.0), at(0.0, 1.0)]
        }
        "polygon" if button.polygon.len() >= 3 => button
            .polygon
            .iter()
            .map(|p| Vec2::new(x + p.x, y + p.y))
            .collect(),
        "bezier" if button.bezier.len() >= 6 => bezier_outline(button),
        _ if button.rotation != 0.0 => {
            vec![at(0.0, 0.0), at(1.0, 0.0), at(1.0, 1.0), at(0.0, 1.0)]
        }
        _ => return None,
    };
    if button.rotation != 0.0 {
        let c = Vec2::new(x + w * 0.5, y + h * 0.5);
        let (s, k) = button.rotation.to_radians().sin_cos();
        for p in &mut points {
            let d = *p - c;
            *p = Vec2::new(c.x + d.x * k - d.y * s, c.y + d.x * s + d.y * k);
        }
    }
    Some(points)
}

/// Flattens `ui:bezier`: knots of three points (on-curve, out-tangent,
/// in-tangent), each span finished by the next knot's in-tangent, closing
/// back to the first.
fn bezier_outline(button: &PickerButton) -> Vec<Vec2> {
    let origin = button.position;
    let p = |v: Vec2| Vec2::new(origin.x + v.x, origin.y + v.y);
    let knots = button.bezier.len() / 3;
    let mut out = Vec::with_capacity(knots * 8);
    for i in 0..knots {
        let j = (i + 1) % knots;
        let (a, b) = (p(button.bezier[3 * i]), p(button.bezier[3 * i + 1]));
        let (c, d) = (p(button.bezier[3 * j + 2]), p(button.bezier[3 * j]));
        for s in 0..8 {
            let t = s as f32 / 8.0;
            let u = 1.0 - t;
            let w = [u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t];
            out.push(Vec2::new(
                w[0] * a.x + w[1] * b.x + w[2] * c.x + w[3] * d.x,
                w[0] * a.y + w[1] * b.y + w[2] * c.y + w[3] * d.y,
            ));
        }
    }
    out
}

/// The text on a button and its colour: a switch says what it is at.
fn caption(scene: &dyn Scene, button: &PickerButton) -> (String, Rgba) {
    if button.kind != PickerButtonKind::Switch {
        return (button_text(button), button.text_color);
    }
    let value = scene
        .attribute_value(button.attribute)
        .and_then(|v| v.first().copied())
        .unwrap_or(0.0);
    let label = label_for(button, value).unwrap_or_default();
    let text = if button.text.is_empty() {
        label.to_string()
    } else {
        format!("{} {label}", button.text)
    };
    (text, button.value_color)
}

/// The box a button is drawn in and taken by, in panel units: its own, or,
/// where its text would be cut to nothing, one as wide as the text needs,
/// as far as the other buttons with text in its row leave room. A tab is
/// drawn small enough that a button for "MAIN" is narrower than the word.
fn reach(scene: &dyn Scene, buttons: &[&PickerButton], index: usize, scale: f32) -> Rect {
    let button = buttons[index];
    let own = bounds(button);
    if scale <= 0.0 || outline(button).is_some() {
        return own;
    }
    let (text, _) = caption(scene, button);
    let wants = |size: f32| (ovrig_types::font::width(&text, size) + 4.0) / scale;
    if text.is_empty() || wants(MIN_TEXT) <= own.width() {
        return own;
    }
    let gap = 1.0 / scale;
    let (mut left, mut right) = (f32::NEG_INFINITY, f32::INFINITY);
    for (i, other) in buttons.iter().enumerate() {
        let r = bounds(other);
        let beside = r.min.y < own.max.y && r.max.y > own.min.y;
        if i == index || !beside || caption(scene, other).0.is_empty() {
            continue;
        }
        if r.max.x <= own.min.x {
            left = left.max(r.max.x + gap);
        } else if r.min.x >= own.max.x {
            right = right.min(r.min.x - gap);
        }
    }
    let width = wants(READ_TEXT).min(right - left).max(own.width());
    let middle = (own.min.x + own.max.x) * 0.5;
    let x = (middle - width * 0.5).min(right - width).max(left);
    Rect::from_xywh(x.min(own.min.x), own.min.y, width, own.height())
}

#[allow(clippy::too_many_arguments)]
fn draw_button(
    list: &mut DrawList,
    scene: &dyn Scene,
    button: &PickerButton,
    r: Rect,
    lit: bool,
    checked: Option<bool>,
    alpha: f32,
    layout: &TabLayout,
    screen: &dyn Fn(Vec2) -> Vec2,
) {
    // Faint, as a menu item that cannot be chosen is.
    let alpha = if is_inert(button) {
        alpha * 0.35
    } else {
        alpha
    };
    let fill = fade(button.fill, alpha);
    let stroke = if lit {
        fade(theme::ACTIVE, alpha)
    } else {
        fade(button.stroke, alpha)
    };
    match outline(button) {
        Some(points) => {
            let points: Vec<Vec2> = points.into_iter().map(screen).collect();
            list.polygon(&points, fill, stroke, layers::HUD);
            if lit {
                let mut closed = points.clone();
                closed.push(points[0]);
                list.polyline(&closed, 2.0, stroke, layers::HUD);
            }
        }
        None => {
            let area = Rect {
                min: screen(r.min),
                max: screen(r.max),
            };
            let radius = if button.shape == "rectangle" {
                0.0
            } else {
                let roundness = if button.roundness > 0.0 {
                    button.roundness
                } else {
                    0.25
                };
                roundness.min(1.0) * 0.5 * area.width().min(area.height())
            };
            list.rect(area, radius, fill, stroke, layers::HUD);
            if lit {
                let inner = Rect {
                    min: Vec2::new(area.min.x + 1.0, area.min.y + 1.0),
                    max: Vec2::new(area.max.x - 1.0, area.max.y - 1.0),
                };
                list.rect(
                    inner,
                    (radius - 1.0).max(0.0),
                    theme::NONE,
                    stroke,
                    layers::HUD,
                );
            }
        }
    }
    let (text, colour) = caption(scene, button);
    let lo = screen(r.min);
    let hi = screen(r.max);
    // A toggle's box sits at its left end and the text starts after it.
    let mut text_left = lo.x + 2.0;
    if let Some(on) = checked {
        let side = (hi.y - lo.y - 4.0).clamp(4.0, 11.0 * layout.scale.max(1.0));
        let top = (lo.y + hi.y - side) * 0.5;
        let left = lo.x + 3.0;
        let area = Rect::from_xywh(left, top, side, side);
        list.rect(
            area,
            0.0,
            fade(theme::PANEL, alpha),
            fade(theme::TEXT, alpha),
            layers::HUD,
        );
        if on {
            let at = |u: f32, v: f32| Vec2::new(left + side * u, top + side * v);
            list.polyline(
                &[at(0.20, 0.52), at(0.44, 0.76), at(0.82, 0.24)],
                1.8,
                fade(theme::ACTIVE, alpha),
                layers::HUD,
            );
        }
        text_left = left + side + 3.0;
    }
    if text.is_empty() {
        return;
    }
    // A name longer than its button is drawn smaller, then cut: run past
    // the edge it is covered by the next button, or covers it.
    let size = (button.font_size.max(4.0) * layout.scale).max(MIN_TEXT);
    let room = hi.x - 2.0 - text_left;
    let width = ovrig_types::font::width(&text, size);
    let size = if width > room {
        (size * room / width).max(MIN_TEXT)
    } else {
        size
    };
    // Drawn smaller it is as wide as the room, give or take the rounding,
    // which is not to cost it its end.
    let text = ovrig_types::font::fit(&text, room + 0.5, size);
    let width = ovrig_types::font::width(&text, size);
    let x = match button.text_align.as_str() {
        "left" => text_left,
        "right" => hi.x - width - 2.0,
        _ => (lo.x + hi.x - width) * 0.5,
    }
    .max(text_left);
    let y = (lo.y + hi.y - size) * 0.5;
    list.text(
        Vec2::new(x, y),
        size,
        fade(colour, alpha),
        &text,
        layers::HUD,
    );
}

impl Tool for PickerTool {
    fn info(&self) -> &ToolInfo {
        &INFO
    }

    fn menu_items(&self, _session: &Session) -> Vec<MenuItem> {
        let show = if self.layout.enabled {
            "Hide picker"
        } else {
            "Show picker"
        };
        vec![MenuItem::submenu(
            "picker",
            "Picker",
            vec![
                MenuItem::new("picker.toggle", show),
                MenuItem::new("picker.opaque", "Full opacity"),
                MenuItem::new("picker.reset", "Reset layout"),
                MenuItem::new("picker.select_all", "Select all"),
                MenuItem::new("picker.select_invert", "Invert selection"),
                MenuItem::new("picker.select_none", "Select none"),
            ],
        )]
    }

    fn on_command(&mut self, ctx: &mut ToolContext<'_>, command: &str) -> Result<bool> {
        let Some(name) = command.strip_prefix("picker.") else {
            return Ok(false);
        };
        match name {
            "toggle" => {
                self.layout.enabled = !self.layout.enabled;
                self.drag = None;
                self.over = None;
                self.pointed = None;
                self.refresh(ctx.scene, ctx.session);
                if self.layout.enabled && self.pickers.is_empty() {
                    ctx.session.said = Some(if ctx.scene.rigs().is_empty() {
                        "No picker to show: this file has no rig".into()
                    } else {
                        "No picker to show: the rig has no picker panels".into()
                    });
                }
            }
            "opaque" => {
                self.layout.opacity = 1.0;
                for tab in self.layout.tabs.values_mut() {
                    tab.opacity = 1.0;
                }
            }
            "reset" => {
                let enabled = self.layout.enabled;
                self.layout = Layout {
                    enabled,
                    ..Layout::default()
                };
            }
            "select_all" | "select_invert" => {
                self.refresh(ctx.scene, ctx.session);
                let mut controls = self.live_controls(ctx.scene);
                if controls.is_empty() {
                    ctx.session.said = Some("This file has no controls to select".into());
                    return Ok(true);
                }
                if name == "select_invert" {
                    let had = ctx.session.selection.items();
                    controls.retain(|c| !had.contains(c));
                }
                ctx.session.selection.apply(SelectMode::Replace, &controls);
            }
            "select_none" => ctx.session.selection.apply(SelectMode::Replace, &[]),
            _ => {
                let Some(n) = name.strip_prefix("panel.").and_then(|n| n.parse().ok()) else {
                    return Ok(false);
                };
                return Ok(self.show_panel(ctx.session, n));
            }
        }
        Ok(true)
    }

    fn on_gesture(&mut self, ctx: &mut ToolContext<'_>, gesture: &Gesture) -> Result<bool> {
        if !self.layout.enabled {
            return Ok(false);
        }
        self.refresh(ctx.scene, ctx.session);
        let rect = ctx.view.rect;
        let under = match gesture {
            Gesture::Hover { position, .. } | Gesture::Tap { position, .. } => Some(*position),
            Gesture::DragBegin { point, .. } => Some(point.position),
            _ => None,
        };
        let covered = under.is_some_and(|at| self.is_covered(ctx.session, at));
        match gesture {
            Gesture::Tap { .. } | Gesture::DragBegin { .. } if covered => Ok(false),
            Gesture::Hover { position, .. } => {
                let (target, tab) = if covered {
                    (None, None)
                } else {
                    let target = self.target(ctx.scene, rect, *position);
                    (target, self.tab_at(rect, *position))
                };
                self.pointed = tab.map(|(picker, _)| picker);
                self.over = match target {
                    Some(Target::Button { picker, button, .. }) => {
                        Some((picker, button, *position))
                    }
                    _ => None,
                };
                self.hovered = match target {
                    Some(Target::Handle(key)) => Some(key),
                    _ => None,
                };
                Ok(false)
            }
            Gesture::Tap {
                device,
                position,
                modifiers,
            } => match self.target(ctx.scene, rect, *position) {
                Some(Target::Knob) => {
                    self.layout.opacity = 1.0;
                    Ok(true)
                }
                Some(Target::Handle(key)) => {
                    if let Some(tab) = self.layout.tabs.get_mut(&key) {
                        tab.collapsed = !tab.collapsed;
                    }
                    Ok(true)
                }
                Some(Target::Button { picker, button, .. }) => {
                    let mode = select_mode(*device, *modifiers);
                    self.press(ctx, picker, button, mode, modifiers.alt)?;
                    Ok(true)
                }
                Some(Target::Inert(name)) => {
                    ctx.session.said = Some(format!("{name} is not a command ovRig runs yet"));
                    Ok(true)
                }
                None => Ok(false),
            },
            Gesture::DragBegin {
                device,
                point,
                modifiers,
                buttons,
            } => {
                let start = point.position;
                let fading = buttons.tertiary;
                let drag = match self.target(ctx.scene, rect, start) {
                    Some(Target::Knob) => Drag::FadeAll {
                        start,
                        from: self.layout.opacity,
                    },
                    Some(Target::Handle(key)) | Some(Target::Button { key, .. }) if fading => {
                        let from = self.layout.tabs.get(&key).map_or(1.0, |t| t.opacity);
                        Drag::Fade { key, start, from }
                    }
                    Some(Target::Handle(key)) if modifiers.shift => {
                        let from = self.layout.tabs.get(&key).map_or(1.0, |t| t.scale);
                        Drag::Scale { key, start, from }
                    }
                    Some(Target::Handle(key)) => {
                        let from = self
                            .layout
                            .tabs
                            .get(&key)
                            .map_or(Vec2::default(), |t| t.handle);
                        Drag::Move { key, start, from }
                    }
                    Some(Target::Button {
                        picker, panel, key, ..
                    }) => Drag::Marquee {
                        picker,
                        panel,
                        key,
                        start,
                        end: start,
                        mode: select_mode(*device, *modifiers),
                        mirror: modifiers.alt,
                    },
                    Some(Target::Inert(_)) => return Ok(true),
                    None => return Ok(false),
                };
                self.drag = Some(drag);
                Ok(true)
            }
            Gesture::Drag { point, .. } if self.drag.is_some() => {
                self.drag_to(point.position);
                Ok(true)
            }
            Gesture::DragEnd { point, .. } if self.drag.is_some() => {
                self.drag_to(point.position);
                match &self.drag {
                    Some(Drag::Marquee { .. }) => self.finish_marquee(ctx),
                    Some(Drag::Move { key, .. }) => {
                        let view = Vec2::new(rect.width(), rect.height());
                        if let Some(tab) = self.layout.tabs.get_mut(key) {
                            tab.anchor(view);
                        }
                        self.drag = None;
                    }
                    _ => self.drag = None,
                }
                Ok(true)
            }
            Gesture::Scroll { position, lines } => {
                let Some((_, key)) = self.tab_at(rect, *position) else {
                    return Ok(false);
                };
                if let Some(tab) = self.layout.tabs.get_mut(&key) {
                    tab.zoomed(*lines);
                }
                self.over = None;
                Ok(true)
            }
            Gesture::Cancel => Ok(self.cancel()),
            _ => Ok(false),
        }
    }

    fn draw(&mut self, ctx: &mut ToolContext<'_>, viewport: &mut Viewport) -> Result<()> {
        if !self.layout.enabled {
            return Ok(());
        }
        self.refresh(ctx.scene, ctx.session);
        self.refresh_shown(ctx.scene, ctx.session);
        let rect = ctx.view.rect;
        let tabs = self.tabs(rect);
        let selected = ctx.session.selection.items().to_vec();
        let mut list = std::mem::take(&mut viewport.editor_overlay);
        let mut claims = std::mem::take(&mut viewport.claims);
        self.covered.clone_from(&claims);
        let first = claims.len();
        for tab in &tabs {
            self.draw_tab(&mut list, &mut claims, ctx.scene, &selected, rect, tab);
        }
        self.draw_label(&mut list, ctx.scene, rect);
        if let Some(Drag::Marquee { start, end, .. }) = &self.drag {
            let area = Rect {
                min: Vec2::new(start.x.min(end.x), start.y.min(end.y)),
                max: Vec2::new(start.x.max(end.x), start.y.max(end.y)),
            };
            let fill = Rgba::new(theme::ACTIVE.r, theme::ACTIVE.g, theme::ACTIVE.b, 0.12);
            list.rect(area, 0.0, fill, theme::ACTIVE, layers::HUD);
        }
        if !tabs.is_empty() {
            let view = Vec2::new(rect.width(), rect.height());
            let c = hover::knob_centre(view);
            let c = Vec2::new(c.x + rect.min.x, c.y + rect.min.y);
            list.disc(c, KNOB_RADIUS, theme::PANEL, layers::HUD);
            list.disc(
                c,
                (KNOB_RADIUS - 2.0) * self.layout.opacity,
                theme::TEXT,
                layers::HUD,
            );
            let r = KNOB_RADIUS + hover::HANDLE_SLOP;
            claims.push(Rect::from_xywh(c.x - r, c.y - r, 2.0 * r, 2.0 * r));
        }
        self.own = claims[first..].to_vec();
        viewport.editor_overlay = list;
        viewport.claims = claims;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ovrig_input::StrokePoint;
    use ovrig_render::NullRenderer;
    use ovrig_scene::NullScene;
    use ovrig_types::Buttons;
    use ovrig_viewport::ViewState;

    struct Rig {
        scene: NullScene,
        session: Session,
        view: ViewState,
    }

    fn rig() -> Rig {
        let scene = NullScene::new();
        let session = Session::new(scene.time_range());
        let view = ViewState {
            rect: Rect::from_xywh(0.0, 0.0, 800.0, 600.0),
            ..ViewState::default()
        };
        Rig {
            scene,
            session,
            view,
        }
    }

    fn ctx(r: &mut Rig) -> ToolContext<'_> {
        ToolContext {
            session: &mut r.session,
            scene: &mut r.scene,
            view: &r.view,
        }
    }

    fn shown(r: &mut Rig) -> PickerTool {
        let mut tool = PickerTool::default();
        assert!(tool.on_command(&mut ctx(r), "picker.toggle").unwrap());
        tool
    }

    fn id(r: &mut Rig, path: &str) -> PathId {
        r.scene.path_id(path).unwrap()
    }

    /// The screen centre of the demo button whose text starts with `name`.
    fn centre(tool: &mut PickerTool, r: &Rig, name: &str) -> Vec2 {
        let tabs = tool.tabs(r.view.rect);
        let tab = &tabs[0];
        let layout = tool.layout.tabs[&tab.key];
        let button = tool.pickers[0]
            .buttons
            .iter()
            .find(|b| button_text(b).starts_with(name))
            .unwrap();
        let mid = Vec2::new(
            button.position.x + button.size.x * 0.5,
            button.position.y + button.size.y * 0.5,
        );
        layout.to_screen(tab.content.min, mid)
    }

    fn tap(position: Vec2, modifiers: Modifiers) -> Gesture {
        Gesture::Tap {
            device: PointerDevice::Mouse,
            position,
            modifiers,
        }
    }

    fn point(position: Vec2) -> StrokePoint {
        StrokePoint {
            position,
            pressure: 0.5,
            tilt: Vec2::default(),
            contact_size: 0.0,
            time: 0.0,
        }
    }

    fn stroke(
        tool: &mut PickerTool,
        r: &mut Rig,
        from: Vec2,
        to: Vec2,
        modifiers: Modifiers,
        buttons: Buttons,
    ) {
        let begin = Gesture::DragBegin {
            device: PointerDevice::Mouse,
            point: point(from),
            modifiers,
            buttons,
        };
        assert!(tool.on_gesture(&mut ctx(r), &begin).unwrap());
        let moved = Gesture::Drag {
            device: PointerDevice::Mouse,
            point: point(to),
        };
        assert!(tool.on_gesture(&mut ctx(r), &moved).unwrap());
        let end = Gesture::DragEnd {
            device: PointerDevice::Mouse,
            point: point(to),
        };
        assert!(tool.on_gesture(&mut ctx(r), &end).unwrap());
    }

    const LEFT: Buttons = Buttons {
        primary: true,
        secondary: false,
        tertiary: false,
    };

    #[test]
    fn modes_choose_a_half_and_blend_shows_both() {
        assert_eq!(limb_mode(1.0), LimbMode::Ik);
        assert_eq!(limb_mode(0.0), LimbMode::Fk);
        assert_eq!(limb_mode(0.5), LimbMode::Blend);
        let mut picker = Picker::default();
        let dial = PathId(7);
        for (name, mode) in [("ik", "ik"), ("fk", "fk"), ("plain", "")] {
            picker.buttons.push(PickerButton {
                kind: PickerButtonKind::Select,
                live: true,
                mode: mode.into(),
                mode_dial: dial,
                text: name.into(),
                controls: vec![PathId(1)],
                ..PickerButton::default()
            });
        }
        let names = |modes: &Modes| -> Vec<String> {
            visible(&picker, 0, modes)
                .iter()
                .map(|b| b.text.clone())
                .collect()
        };
        let mut modes = Modes::new();
        modes.insert(dial, LimbMode::Ik);
        assert_eq!(names(&modes), ["ik", "plain"]);
        modes.insert(dial, LimbMode::Fk);
        assert_eq!(names(&modes), ["fk", "plain"]);
        modes.insert(dial, LimbMode::Blend);
        assert_eq!(names(&modes), ["ik", "fk", "plain"]);
    }

    #[test]
    fn a_tap_on_a_panel_over_the_picker_is_that_panels() {
        let mut r = rig();
        let mut tool = shown(&mut r);
        let at = centre(&mut tool, &r, "Hand");
        let press = tap(at, Modifiers::default());
        r.session.panels = vec![Rect::from_xywh(at.x - 20.0, at.y - 20.0, 40.0, 40.0)];
        assert!(!tool.on_gesture(&mut ctx(&mut r), &press).unwrap());
        assert!(r.session.selection.items().is_empty());
        r.session.panels.clear();
        assert!(tool.on_gesture(&mut ctx(&mut r), &press).unwrap());
        assert_eq!(r.session.selection.items().len(), 1);
    }

    #[test]
    fn dead_alternate_and_slider_buttons_are_left_out_and_widgets_go_on_top() {
        let mut picker = Picker::default();
        let base = PickerButton {
            kind: PickerButtonKind::Select,
            live: true,
            size: Vec2::new(10.0, 10.0),
            controls: vec![PathId(1)],
            ..PickerButton::default()
        };
        picker.buttons = vec![
            PickerButton {
                text: "switch".into(),
                kind: PickerButtonKind::Switch,
                depth: -5.0,
                ..base.clone()
            },
            PickerButton {
                text: "dead".into(),
                live: false,
                ..base.clone()
            },
            PickerButton {
                text: "alt".into(),
                alternate: true,
                ..base.clone()
            },
            PickerButton {
                text: "slider".into(),
                shape: "slider".into(),
                ..base.clone()
            },
            PickerButton {
                text: "top".into(),
                depth: 2.0,
                ..base.clone()
            },
            PickerButton {
                text: "under".into(),
                depth: 1.0,
                ..base.clone()
            },
            PickerButton {
                text: "backdrop".into(),
                kind: PickerButtonKind::Decoration,
                live: false,
                depth: -1.0,
                ..base.clone()
            },
        ];
        let order: Vec<_> = visible(&picker, 0, &Modes::new())
            .iter()
            .map(|b| b.text.clone())
            .collect();
        assert_eq!(order, ["backdrop", "under", "top", "switch"]);
        // The topmost clickable button wins a tap; the backdrop never does.
        let found = hit(&picker, 0, &Modes::new(), Vec2::new(5.0, 5.0)).unwrap();
        assert_eq!(found.text, "switch");
    }

    #[test]
    fn marquee_touches_and_highlight_needs_every_control() {
        let mut picker = Picker::default();
        picker.buttons.push(PickerButton {
            kind: PickerButtonKind::Select,
            live: true,
            size: Vec2::new(10.0, 100.0),
            controls: vec![PathId(1), PathId(2)],
            ..PickerButton::default()
        });
        let found = within(
            &picker,
            0,
            &Modes::new(),
            Vec2::new(5.0, 40.0),
            Vec2::new(30.0, 50.0),
        );
        assert_eq!(found.len(), 1);
        assert!(buttons_for(&picker, &[PathId(1)]).is_empty());
        assert_eq!(buttons_for(&picker, &[PathId(2), PathId(1)]).len(), 1);
        let content = content_box(&picker, 0);
        assert_eq!(content, Rect::from_xywh(-12.0, -12.0, 34.0, 124.0));
    }

    #[test]
    fn switch_labels_cycle() {
        let button = PickerButton {
            attribute_labels: vec!["FK".into(), "IK".into()],
            ..PickerButton::default()
        };
        assert_eq!(label_for(&button, 1.0), Some("IK"));
        assert_eq!(label_for(&button, 0.2), Some("FK"));
        assert_eq!(label_for(&button, 5.0), None);
        assert_eq!(next_value(&button, 0.0), Some((1.0, "IK")));
        assert_eq!(next_value(&button, 1.0), Some((0.0, "FK")));
        let three = PickerButton {
            attribute_labels: vec!["world".into(), "chest".into(), "head".into()],
            ..PickerButton::default()
        };
        assert_eq!(next_value(&three, 2.0), Some((0.0, "world")));
    }

    #[test]
    fn alt_brings_the_mirrored_button_along() {
        let mut picker = Picker::default();
        picker.buttons.push(PickerButton {
            prim: PathId(10),
            kind: PickerButtonKind::Select,
            live: true,
            controls: vec![PathId(1)],
            mirror: PathId(11),
            ..PickerButton::default()
        });
        picker.buttons.push(PickerButton {
            prim: PathId(11),
            kind: PickerButtonKind::Select,
            live: true,
            controls: vec![PathId(2)],
            mirror: PathId(10),
            ..PickerButton::default()
        });
        let first = [&picker.buttons[0]];
        assert_eq!(targets(&picker, &first, false), [PathId(1)]);
        assert_eq!(targets(&picker, &first, true), [PathId(1), PathId(2)]);
    }

    #[test]
    fn hidden_until_p_and_reads_the_scene_picker() {
        let mut r = rig();
        let mut tool = PickerTool::default();
        let anywhere = Vec2::new(400.0, 300.0);
        assert!(!tool
            .on_gesture(&mut ctx(&mut r), &tap(anywhere, Modifiers::default()))
            .unwrap());
        assert!(tool.pickers().is_empty());
        assert!(tool.on_command(&mut ctx(&mut r), "picker.toggle").unwrap());
        assert_eq!(tool.pickers().len(), 1);
        assert_eq!(tool.pickers()[0].label, "Demo");
    }

    #[test]
    fn taps_select_toggle_and_remove_controls() {
        let mut r = rig();
        let mut tool = shown(&mut r);
        let hand = id(&mut r, "/Rig/Arm_L/hand_ctl");
        let root = id(&mut r, "/Rig/Root_ctl");
        let at_hand = centre(&mut tool, &r, "Hand");
        let at_root = centre(&mut tool, &r, "Root");
        let none = Modifiers::default();
        let shift = Modifiers {
            shift: true,
            ..none
        };
        let ctrl = Modifiers { ctrl: true, ..none };
        assert!(tool
            .on_gesture(&mut ctx(&mut r), &tap(at_hand, none))
            .unwrap());
        assert_eq!(r.session.selection.items(), [hand]);
        tool.on_gesture(&mut ctx(&mut r), &tap(at_root, shift))
            .unwrap();
        assert_eq!(r.session.selection.items(), [hand, root]);
        tool.on_gesture(&mut ctx(&mut r), &tap(at_hand, shift))
            .unwrap();
        assert_eq!(r.session.selection.items(), [root]);
        tool.on_gesture(&mut ctx(&mut r), &tap(at_root, ctrl))
            .unwrap();
        assert!(r.session.selection.is_empty());
        // Off the buttons the tap belongs to the viewport.
        assert!(!tool
            .on_gesture(&mut ctx(&mut r), &tap(Vec2::new(600.0, 400.0), none))
            .unwrap());
    }

    #[test]
    fn an_ikfk_dial_matches_then_switches_as_one_undo_step() {
        let mut r = rig();
        let mut tool = shown(&mut r);
        let dial = id(&mut r, "/Rig/Arm_L/ik.avars:ikfk");
        let fk_values = id(&mut r, "/Rig/Arm_L/ikfk_match.outputs:fkValues");
        let upper_rz = id(&mut r, "/Rig/Arm_L/fk_upper_ctl.avars:rz");
        let mut values = vec![0.0; 20];
        values[5] = 35.0;
        r.scene.publish(fk_values, values);
        let at = centre(&mut tool, &r, "Arm");
        tool.on_gesture(&mut ctx(&mut r), &tap(at, Modifiers::default()))
            .unwrap();
        assert_eq!(r.scene.attribute_value(dial), Some(vec![0.0]));
        assert_eq!(r.scene.attribute_value(upper_rz), Some(vec![35.0]));
        assert_eq!(r.session.history.undo(), Some("Switch ik to FK"));
        r.scene.undo().unwrap();
        assert_eq!(r.scene.attribute_value(dial), Some(vec![1.0]));
        assert_eq!(r.scene.attribute_value(upper_rz), None);
    }

    #[test]
    fn a_switch_keys_the_next_value_as_one_undo_step() {
        let mut r = rig();
        let mut tool = shown(&mut r);
        let dial = id(&mut r, "/Rig/Arm_L/ik.avars:ikfk");
        // Nothing to match with: the dial toggles on its own.
        let fk_values = id(&mut r, "/Rig/Arm_L/ikfk_match.outputs:fkValues");
        r.scene.publish(fk_values, Vec::new());
        assert_eq!(r.scene.attribute_value(dial), Some(vec![1.0]));
        let at = centre(&mut tool, &r, "Arm");
        tool.on_gesture(&mut ctx(&mut r), &tap(at, Modifiers::default()))
            .unwrap();
        assert_eq!(r.scene.attribute_value(dial), Some(vec![0.0]));
        assert_eq!(r.session.history.undo(), Some("Arm: FK"));
        // At FK the arm's IK buttons are gone, so the hand is not drawn.
        let picker = &tool.pickers()[0];
        let modes = modes(&r.scene, picker);
        assert!(visible(picker, 0, &modes).iter().all(|b| b.text != "Hand"));
    }

    #[test]
    fn command_buttons_are_named_from_their_command_and_others_stay_inert() {
        let mut r = rig();
        let tool = shown(&mut r);
        let names: Vec<String> = tool.pickers()[0]
            .buttons
            .iter()
            .filter(|b| b.kind == PickerButtonKind::Command)
            .map(button_text)
            .collect();
        assert_eq!(names, ["Zero Ctrls", "Ctrl Vis"]);
        let mut unknown = tool.pickers()[0].buttons[6].clone();
        assert!(!is_decoration(&unknown));
        unknown.command = "bake_selected".into();
        assert!(is_decoration(&unknown));
    }

    fn key(r: &mut Rig, attribute: &str, time: f64, value: f64) -> PathId {
        let attribute = id(r, attribute);
        r.scene
            .apply(&Transaction {
                label: "pose".into(),
                commands: vec![Command::SetValues {
                    attribute,
                    time,
                    values: vec![value],
                }],
            })
            .unwrap();
        attribute
    }

    #[test]
    fn zero_ctrls_clears_the_whole_rig_or_the_selection_as_one_step() {
        let mut r = rig();
        let mut tool = shown(&mut r);
        let root_tx = key(&mut r, "/Rig/Root_ctl.avars:tx", 1001.0, 5.0);
        let root_sx = key(&mut r, "/Rig/Root_ctl.avars:sx", f64::NAN, 2.0);
        let hand_ry = key(&mut r, "/Rig/Arm_L/hand_ctl.avars:ry", f64::NAN, 30.0);
        let dial = id(&mut r, "/Rig/Arm_L/ik.avars:ikfk");
        let zero = centre(&mut tool, &r, "Zero Ctrls");

        // Hand selected: only the hand is zeroed.
        let hand = id(&mut r, "/Rig/Arm_L/hand_ctl");
        r.session.selection.apply(SelectMode::Replace, &[hand]);
        assert!(tool
            .on_gesture(&mut ctx(&mut r), &tap(zero, Modifiers::default()))
            .unwrap());
        assert_eq!(r.scene.attribute_value(hand_ry), None);
        assert_eq!(r.scene.value(root_sx, f64::NAN), Some(&[2.0][..]));
        assert_eq!(r.session.history.undo(), Some("Zero control"));
        r.scene.undo().unwrap();
        assert_eq!(r.scene.attribute_value(hand_ry), Some(vec![30.0]));

        // Nothing selected: every control of the rig, in one step; the
        // solver's IK/FK dial is not a control's pose and stays.
        r.session.selection.apply(SelectMode::Replace, &[]);
        tool.on_gesture(&mut ctx(&mut r), &tap(zero, Modifiers::default()))
            .unwrap();
        for attribute in [root_tx, root_sx, hand_ry] {
            assert_eq!(r.scene.attribute_value(attribute), None);
        }
        assert_eq!(r.scene.attribute_value(dial), Some(vec![1.0]));
        let said = r.session.said.take().unwrap();
        assert!(said.contains("Zeroed 2 controls"), "{said}");
        assert!(
            said.contains("whole rig") && said.contains("Undo"),
            "{said}"
        );
        assert_eq!(r.session.history.undo(), Some("Zero 2 controls"));
        r.scene.undo().unwrap();
        assert_eq!(r.scene.value(root_tx, 1001.0), Some(&[5.0][..]));

        // With nothing authored there is nothing to record.
        let mut fresh = rig();
        let zeroed = zero_controls(&mut fresh.scene, &mut fresh.session, PathId::INVALID);
        assert_eq!(zeroed.unwrap().keys, 0);
        assert_eq!(fresh.session.history.undo(), None);
    }

    #[test]
    fn ctrl_vis_hides_and_shows_the_controls_and_ticks_while_they_show() {
        let mut r = rig();
        let mut tool = shown(&mut r);
        let mut viewport = Viewport::new(Box::new(NullRenderer::new(800, 600)), 800, 600);
        tool.draw(&mut ctx(&mut r), &mut viewport).unwrap();
        let rig_id = tool.pickers()[0].rig;
        assert_eq!(tool.shown.get(&rig_id), Some(&true));
        let ticks = |viewport: &Viewport| {
            viewport
                .editor_overlay
                .prims
                .iter()
                .filter(|p| p.kind == ovrig_types::draw::PrimKind::Polyline)
                .count()
        };
        let ticked = ticks(&viewport);
        let vis = centre(&mut tool, &r, "Ctrl Vis");
        assert!(tool
            .on_gesture(&mut ctx(&mut r), &tap(vis, Modifiers::default()))
            .unwrap());
        assert!(!r.scene.controls_visible(rig_id));
        assert_eq!(tool.shown.get(&rig_id), Some(&false));
        viewport.claims.clear();
        viewport.editor_overlay = DrawList::default();
        tool.draw(&mut ctx(&mut r), &mut viewport).unwrap();
        assert_eq!(ticks(&viewport) + 1, ticked);
        tool.on_gesture(&mut ctx(&mut r), &tap(vis, Modifiers::default()))
            .unwrap();
        assert!(r.scene.controls_visible(rig_id));
        // Showing and hiding is not an undo step.
        assert_eq!(r.session.history.undo(), None);
    }

    #[test]
    fn handle_gestures_collapse_move_scale_and_fade_the_tab() {
        let mut r = rig();
        let mut tool = shown(&mut r);
        tool.tabs(r.view.rect);
        let key = tool.layout.tabs.keys().next().unwrap().clone();
        let handle = tool.layout.tabs[&key].handle;
        let none = Modifiers::default();
        tool.on_gesture(&mut ctx(&mut r), &tap(handle, none))
            .unwrap();
        assert!(tool.layout.tabs[&key].collapsed);
        tool.on_gesture(&mut ctx(&mut r), &tap(handle, none))
            .unwrap();
        assert!(!tool.layout.tabs[&key].collapsed);

        let to = Vec2::new(handle.x + 100.0, handle.y + 200.0);
        stroke(&mut tool, &mut r, handle, to, none, LEFT);
        assert_eq!(tool.layout.tabs[&key].handle, to);

        let scale = tool.layout.tabs[&key].scale;
        let shift = Modifiers {
            shift: true,
            ..none
        };
        stroke(
            &mut tool,
            &mut r,
            to,
            Vec2::new(to.x + 50.0, to.y),
            shift,
            LEFT,
        );
        assert!(tool.layout.tabs[&key].scale > scale);

        let middle = Buttons {
            tertiary: true,
            ..Buttons::default()
        };
        let at = tool.layout.tabs[&key].handle;
        stroke(
            &mut tool,
            &mut r,
            at,
            Vec2::new(at.x - 100.0, at.y),
            none,
            middle,
        );
        assert!((tool.layout.tabs[&key].opacity - 0.5).abs() < 1e-4);
    }

    #[test]
    fn a_drag_from_a_button_box_selects_within_the_tab() {
        let mut r = rig();
        let mut tool = shown(&mut r);
        let hand = id(&mut r, "/Rig/Arm_L/hand_ctl");
        let pole = id(&mut r, "/Rig/Arm_L/pole_ctl");
        let from = centre(&mut tool, &r, "Hand");
        let to = centre(&mut tool, &r, "Pole");
        stroke(&mut tool, &mut r, from, to, Modifiers::default(), LEFT);
        assert_eq!(r.session.selection.items(), [hand, pole]);
    }

    #[test]
    fn the_wheel_zooms_a_tab_over_its_buttons_and_its_gaps() {
        let mut r = rig();
        let mut tool = shown(&mut r);
        let tabs = tool.tabs(r.view.rect);
        let key = tabs[0].key.clone();
        let min = tabs[0].content.min;
        // The corner of the backdrop, where there is no button.
        let corner = Vec2::new(min.x + 2.0, min.y + 2.0);
        let gap = tool.layout.tabs[&key].to_screen(min, corner);
        assert!(tool.target(&r.scene, r.view.rect, gap).is_none());
        let wheel = |position, lines| Gesture::Scroll { position, lines };
        let before = tool.layout.tabs[&key].scale;
        assert!(tool.on_gesture(&mut ctx(&mut r), &wheel(gap, 1.0)).unwrap());
        let zoomed = tool.layout.tabs[&key];
        assert!(zoomed.scale > before);
        // Turned back, it is as it was.
        let place = zoomed.handle;
        tool.on_gesture(&mut ctx(&mut r), &wheel(gap, -1.0))
            .unwrap();
        let back = tool.layout.tabs[&key];
        assert_eq!(back.handle, place);
        assert!((back.scale - before).abs() < 1e-4);
        // Off the tab the wheel is the camera's.
        let off = Vec2::new(795.0, 595.0);
        assert!(!tool.on_gesture(&mut ctx(&mut r), &wheel(off, 1.0)).unwrap());
    }

    #[test]
    fn alt_says_so_where_there_is_no_mirror() {
        let mut r = rig();
        let mut tool = shown(&mut r);
        tool.refresh(&mut r.scene, &r.session);
        for button in &mut tool.pickers[0].buttons {
            button.mirror = PathId::INVALID;
        }
        let at = centre(&mut tool, &r, "Hand");
        let alt = Modifiers {
            alt: true,
            ..Modifiers::default()
        };
        tool.on_gesture(&mut ctx(&mut r), &tap(at, alt)).unwrap();
        let hand = id(&mut r, "/Rig/Arm_L/hand_ctl");
        assert_eq!(r.session.selection.items(), [hand]);
        let said = r.session.said.take().unwrap();
        assert_eq!(said, "No mirror for hand_ctl");
    }

    #[test]
    fn a_name_too_long_for_its_button_takes_the_free_room_beside_it() {
        let scene = NullScene::new();
        let button = |text: &str, x: f32| PickerButton {
            kind: PickerButtonKind::Select,
            live: true,
            text: text.into(),
            position: Vec2::new(x, 0.0),
            size: Vec2::new(10.0, 12.0),
            controls: vec![PathId(1)],
            ..PickerButton::default()
        };
        let (left, name, right) = (button("a", 0.0), button("MAIN", 40.0), button("b", 100.0));
        let row = [&left, &name, &right];
        let wide = reach(&scene, &row, 1, 1.0);
        let own = bounds(&name);
        assert!(wide.width() >= ovrig_types::font::width("MAIN", READ_TEXT));
        assert!(wide.min.x > bounds(&left).max.x && wide.max.x < bounds(&right).min.x);
        assert_eq!((wide.min.y, wide.max.y), (own.min.y, own.max.y));
        // One that fits stays as it is.
        assert_eq!(reach(&scene, &row, 0, 1.0), bounds(&left));
    }

    #[test]
    fn drawing_claims_handles_buttons_and_the_knob() {
        let mut r = rig();
        let mut tool = shown(&mut r);
        let mut viewport = Viewport::new(Box::new(NullRenderer::new(800, 600)), 800, 600);
        tool.draw(&mut ctx(&mut r), &mut viewport).unwrap();
        // The handle, Root, Spine, Hand, Pole, the switch, both commands
        // and the knob; the backdrop claims nothing.
        assert_eq!(viewport.claims.len(), 9);
        assert!(!viewport.editor_overlay.prims.is_empty());
        let at = centre(&mut tool, &r, "Spine");
        assert!(viewport.claims.iter().any(|c| c.contains(at)));
    }

    #[test]
    fn a_command_nothing_runs_says_so_and_keeps_the_selection() {
        let mut r = rig();
        let mut tool = shown(&mut r);
        tool.refresh(&mut r.scene, &r.session);
        let hand = id(&mut r, "/Rig/Arm_L/Hand");
        r.session.selection.apply(SelectMode::Replace, &[hand]);
        let index = tool.pickers[0]
            .buttons
            .iter()
            .position(|b| b.kind == PickerButtonKind::Command)
            .expect("the demo picker has a command");
        tool.pickers[0].buttons[index].command = "body".into();
        tool.pickers[0].buttons[index].text = "Body".into();
        let at = centre(&mut tool, &r, "Body");
        let steps = r.session.history.changes();
        assert!(tool
            .on_gesture(&mut ctx(&mut r), &tap(at, Modifiers::default()))
            .unwrap());
        assert!(r.session.selection.items() == [hand], "still selected");
        assert_eq!(r.session.history.changes(), steps);
        assert!(r.session.said.take().unwrap().starts_with("Body is not"));
    }

    #[test]
    fn all_none_and_the_rest_are_a_key_away() {
        let mut r = rig();
        let mut tool = shown(&mut r);
        let mut run = |r: &mut Rig, name: &str| {
            let command = format!("picker.select_{name}");
            assert!(tool.on_command(&mut ctx(r), &command).unwrap());
            r.session.selection.items().to_vec()
        };
        let all = run(&mut r, "all");
        assert!(all.len() > 1);
        assert!(run(&mut r, "none").is_empty());
        r.session.selection.apply(SelectMode::Replace, &all[..1]);
        assert_eq!(run(&mut r, "invert"), all[1..]);
        assert_eq!(run(&mut r, "invert"), all[..1]);
        // With no picker in the file, every control that is drawn.
        tool.pickers.clear();
        assert!(!tool.live_controls(&mut r.scene).is_empty());
    }

    #[test]
    fn the_number_keys_are_the_pickers_only_over_a_tab() {
        let mut r = rig();
        let mut tool = shown(&mut r);
        assert!(!tool.on_command(&mut ctx(&mut r), "picker.panel.1").unwrap());
        let hover = |position| Gesture::Hover {
            device: PointerDevice::Mouse,
            position,
        };
        let on = centre(&mut tool, &r, "Zero Ctrls");
        tool.on_gesture(&mut ctx(&mut r), &hover(on)).unwrap();
        let folded = |tool: &PickerTool| -> Vec<bool> {
            let picker = &tool.pickers[0];
            let key = |p: &ovrig_types::PickerPanel| hover::tab_key(&picker.label, &p.label);
            let tab = |p| tool.layout.tabs[&key(p)].collapsed;
            picker.panels.iter().map(tab).collect()
        };
        let count = tool.pickers[0].panels.len();
        for n in 1..=count {
            let command = format!("picker.panel.{n}");
            assert!(tool.on_command(&mut ctx(&mut r), &command).unwrap());
            let want: Vec<bool> = (1..=count).map(|i| i != n).collect();
            assert_eq!(folded(&tool), want);
        }
        assert!(tool.on_command(&mut ctx(&mut r), "picker.panel.9").unwrap());
        assert!(r.session.said.take().unwrap().ends_with("no panel 9"));
        // Behind the graph editor's panel the keys are its tangents.
        let mut viewport = Viewport::new(Box::new(NullRenderer::new(800, 600)), 800, 600);
        viewport.claims.push(r.view.rect);
        let mut covered = ctx(&mut r);
        tool.draw(&mut covered, &mut viewport).unwrap();
        tool.on_gesture(&mut covered, &hover(on)).unwrap();
        assert!(!tool.on_command(&mut covered, "picker.panel.1").unwrap());
        tool.covered.clear();
        tool.on_gesture(&mut ctx(&mut r), &hover(Vec2::new(790.0, 300.0)))
            .unwrap();
        assert!(!tool.on_command(&mut ctx(&mut r), "picker.panel.1").unwrap());
    }
}
