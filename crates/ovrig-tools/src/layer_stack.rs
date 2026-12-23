//! Layer stack, muting and the edit target.
//!
//! In the Rig: Prim and Layer workspace the root layer's sublayer tree is
//! drawn in the viewport, strongest first, one row per layer indented under
//! the layer that sublayers it. The dot at the left of a row mutes or
//! unmutes the layer and everything it sublayers; tapping the rest of the
//! row makes it the edit target. Muting is session state, not an edit: no
//! layer is written and it is not an undo step, and an edit target that
//! muting turns off moves to the root layer. A dot after a name marks
//! unsaved edits. The marking menu carries the same two acts for pen and
//! touch, and every workspace shows a badge naming the edit target.
//!
//! In the other workspaces that badge is the Edits notch. A tap on it drops
//! the same tree as a list under it, and a tap on a row makes that layer the
//! edit target and closes the list, so edits can be sent to another layer
//! without leaving the workspace. A tap anywhere else closes it. A double
//! tap on the notch opens the edit target as text.
//!
//! New layer, on the same menu, splits work into layers: a form under the
//! tree takes a file name, and a new, empty layer of that name is made
//! beside the edit target's file and sublayered inside it, on top of its
//! other sublayers or, toggled, under them, as one undo step. The new
//! layer becomes the edit target, so what is authored next goes there.
//! A name already in the stack, or a file that is not a USD layer, is
//! refused on the form.
//!
//! Replaces: layerStackModel, layerStackUI.

use crate::{Tool, ToolContext, ToolInfo};
use ovrig_core::{Command, Session, TextOpen, Transaction};
use ovrig_input::{Gesture, TextInput};
use ovrig_overlay::{
    layers, theme, Anchor, FieldHit, Hud, MenuItem, TextField, TextFieldLayout, TextOutcome,
};
use ovrig_scene::Scene;
use ovrig_types::draw::DrawList;
use ovrig_types::{font, LayerInfo, Rect, Result, Rgba, Vec2};
use ovrig_viewport::Viewport;

/// The tool's catalogue entry.
pub const INFO: ToolInfo = ToolInfo {
    id: "layer_stack",
    name: "Layer stack",
    workspaces: &["rig.prim_layer", "animate", "rig.rig", "rig.graph"],
    surface: "Layer tree drawn in the viewport; edit-target badge in every workspace",
    milestone: 2,
    replaces: "layerStackModel, layerStackUI",
};

/// The workspace that shows the tree.
const TREE_WORKSPACE: &str = "rig.prim_layer";
const ROW: f32 = 26.0;
const WIDTH: f32 = 300.0;
const INDENT: f32 = 16.0;
const DOT: f32 = 6.0;
const LAYER: u32 = layers::EDITOR;
/// The notch's list draws over the other tools' panels, under menus.
const PICKER_LAYER: u32 = layers::MENU - 4;

const TARGET: Rgba = Rgba::new(0.95, 0.62, 0.18, 0.3);
const DIM: Rgba = Rgba::new(0.55, 0.56, 0.6, 1.0);
const ON: Rgba = Rgba::new(0.35, 0.75, 0.45, 1.0);

/// The tool.
pub fn tool() -> Box<dyn Tool> {
    Box::new(LayerStack::default())
}

/// What a tap on the tree lands on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hit {
    /// A layer's mute dot.
    Mute(usize),
    /// The rest of a layer's row.
    Row(usize),
    /// The panel, between rows.
    Panel,
}

/// Where the tree panel sits in a pane.
pub fn panel_rect(pane: Rect, rows: usize) -> Rect {
    Rect::from_xywh(
        pane.min.x + 16.0,
        pane.min.y + 48.0,
        WIDTH,
        ROW * rows as f32 + 12.0,
    )
}

fn row_rect(panel: Rect, row: usize) -> Rect {
    Rect::from_xywh(
        panel.min.x + 4.0,
        panel.min.y + 6.0 + ROW * row as f32,
        WIDTH - 8.0,
        ROW,
    )
}

fn dot_center(row: Rect, layer: &LayerInfo) -> Vec2 {
    Vec2::new(
        row.min.x + 12.0 + INDENT * layer.depth as f32,
        row.min.y + ROW * 0.5,
    )
}

/// Where the Edits notch's list of layers drops, under the notch and
/// against the pane's right edge.
pub fn picker_rect(notch: Rect, rows: usize) -> Rect {
    Rect::from_xywh(
        notch.max.x - WIDTH - 8.0,
        notch.max.y + 6.0,
        WIDTH,
        ROW * rows as f32 + 12.0,
    )
}

/// What a point in the pane lands on, for the tree as drawn.
pub fn hit(pane: Rect, layers: &[LayerInfo], point: Vec2) -> Option<Hit> {
    hit_panel(panel_rect(pane, layers.len()), layers, point)
}

fn hit_panel(panel: Rect, layers: &[LayerInfo], point: Vec2) -> Option<Hit> {
    if !panel.contains(point) {
        return None;
    }
    for (i, layer) in layers.iter().enumerate() {
        let row = row_rect(panel, i);
        if !row.contains(point) {
            continue;
        }
        let dot = dot_center(row, layer);
        if (point.x - dot.x).abs() <= DOT + 6.0 {
            return Some(Hit::Mute(i));
        }
        return Some(Hit::Row(i));
    }
    Some(Hit::Panel)
}

/// The edit target's name, for the badge.
pub fn edit_target_name(layers: &[LayerInfo]) -> Option<&str> {
    layers
        .iter()
        .find(|l| l.edit_target)
        .map(|l| l.name.as_str())
}

/// Which layers have edits no save has written: the one's name, or how
/// many there are.
pub fn unsaved(layers: &[LayerInfo]) -> Option<String> {
    let dirty: Vec<&LayerInfo> = layers.iter().filter(|l| l.dirty).collect();
    match dirty.as_slice() {
        [] => None,
        [one] => Some(one.name.clone()),
        many => Some(format!("{} layers", many.len())),
    }
}

/// Mutes the layer if it is on, unmutes it if muted. The root stays on.
pub fn toggle_mute(scene: &mut dyn Scene, layers: &[LayerInfo], index: usize) -> Result<()> {
    let Some(layer) = layers.get(index) else {
        return Ok(());
    };
    if !layer.can_mute() {
        return Ok(());
    }
    scene.set_layer_muted(index as u32, !layer.muted)
}

/// Makes a layer the edit target when the stage composes it.
pub fn target(scene: &mut dyn Scene, session: &mut Session, index: usize) -> Result<()> {
    scene.set_edit_target(index as u32)?;
    session.edit_target = index as u32;
    Ok(())
}

/// The New layer form: the name of a layer to make inside the edit target.
#[derive(Clone, Debug)]
pub struct NewLayer {
    /// The layer it goes in, by its place in the tree: the edit target.
    pub parent: usize,
    parent_name: String,
    /// The name being typed.
    pub field: TextField,
    /// Whether it goes under the parent's other sublayers, not on top.
    pub weakest: bool,
    /// Why the name will not do.
    pub note: Option<String>,
}

/// Where the form's parts sit.
#[derive(Clone, Debug, PartialEq)]
pub struct NewLayerLayout {
    /// The field.
    pub field: TextFieldLayout,
    /// The on top or underneath toggle.
    pub place: Rect,
    /// Cancel.
    pub cancel: Rect,
    /// Add.
    pub add: Rect,
    /// The line for the note.
    pub note: Rect,
    /// Everything.
    pub panel: Rect,
}

/// What a tap on the form lands on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FormHit {
    /// The field.
    Field,
    /// The place toggle.
    Place,
    /// Cancel.
    Cancel,
    /// Add.
    Add,
    /// Elsewhere on the form.
    Panel,
}

const BUTTON: f32 = 70.0;

/// The file name a typed name makes: `.usda` when it has no extension.
/// Refused with the reason when it is no name for a layer of its own, or
/// a layer of that name is in the stack.
pub fn layer_name(typed: &str, layers: &[LayerInfo]) -> std::result::Result<String, String> {
    let typed = typed.trim();
    if typed.is_empty() {
        return Err("Type a name for the layer".into());
    }
    if typed.contains(['/', '\\', ':', '*', '?', '"', '<', '>', '|']) {
        return Err("A layer name cannot hold / \\ : * ? \" < > |".into());
    }
    let name = match typed.rsplit_once('.') {
        Some((stem, kind)) if !stem.is_empty() => {
            if !["usda", "usd", "usdc"].contains(&kind.to_ascii_lowercase().as_str()) {
                return Err("A layer is a .usda, .usd or .usdc file".into());
            }
            typed.to_string()
        }
        _ => format!("{typed}.usda"),
    };
    if layers.iter().any(|l| l.name.eq_ignore_ascii_case(&name)) {
        return Err(format!("{name} is in the stack already"));
    }
    Ok(name)
}

impl NewLayer {
    /// A form for a layer inside `layers[parent]`.
    pub fn new(parent: usize, layers: &[LayerInfo]) -> NewLayer {
        let parent_name = layers.get(parent).map_or(String::new(), |l| l.name.clone());
        NewLayer {
            parent,
            field: TextField::new(&format!("New layer inside {parent_name}"), ""),
            parent_name,
            weakest: false,
            note: None,
        }
    }

    /// Lays the form out under the tree's panel.
    pub fn layout(&self, tree: Rect) -> NewLayerLayout {
        let field = self
            .field
            .layout(Vec2::new(tree.min.x, tree.max.y + 8.0), WIDTH + 60.0);
        let top = field.panel.max.y;
        let x = field.field.min.x;
        let right = field.field.max.x;
        let add = Rect::from_xywh(right - BUTTON, top, BUTTON, ROW + 4.0);
        let cancel = Rect::from_xywh(right - BUTTON * 2.0 - 6.0, top, BUTTON, ROW + 4.0);
        let place = Rect::from_xywh(x, top, cancel.min.x - x - 6.0, ROW + 4.0);
        let note = Rect::from_xywh(x, top + ROW + 8.0, right - x, ROW);
        let bottom = if self.note.is_some() {
            note.max.y
        } else {
            add.max.y
        };
        let panel = Rect::from_xywh(
            field.panel.min.x,
            field.panel.min.y,
            WIDTH + 60.0,
            bottom - field.panel.min.y + 6.0,
        );
        NewLayerLayout {
            field,
            place,
            cancel,
            add,
            note,
            panel,
        }
    }

    /// What `point` lands on.
    pub fn hit(layout: &NewLayerLayout, point: Vec2) -> Option<FormHit> {
        if !layout.panel.contains(point) {
            return None;
        }
        Some(if layout.add.contains(point) {
            FormHit::Add
        } else if layout.cancel.contains(point) {
            FormHit::Cancel
        } else if layout.place.contains(point) {
            FormHit::Place
        } else if matches!(TextField::hit(&layout.field, point), Some(FieldHit::Field)) {
            FormHit::Field
        } else {
            FormHit::Panel
        })
    }

    fn place_text(&self) -> String {
        if self.weakest {
            format!("Under {}'s others", self.parent_name)
        } else {
            "On top (strongest)".to_string()
        }
    }

    fn draw(&self, list: &mut DrawList, layout: &NewLayerLayout) {
        list.rect(layout.panel, 8.0, theme::PANEL, theme::NONE, LAYER);
        self.field.draw(list, &layout.field, LAYER);
        let button = |list: &mut DrawList, rect: Rect, text: &str, colour: Rgba| {
            list.rect(rect, 4.0, theme::NONE, theme::LINE, LAYER + 1);
            let text = font::fit(text, rect.width() - 12.0, 13.0);
            list.text(
                Vec2::new(rect.min.x + 8.0, rect.min.y + 7.0),
                13.0,
                colour,
                &text,
                LAYER + 2,
            );
        };
        button(list, layout.place, &self.place_text(), theme::TEXT);
        button(list, layout.cancel, "Cancel", DIM);
        let colour = if self.note.is_some() {
            DIM
        } else {
            theme::ACTIVE
        };
        button(list, layout.add, "Add", colour);
        if let Some(note) = &self.note {
            let text = font::fit(note, layout.note.width() - 4.0, 12.0);
            list.text(
                Vec2::new(layout.note.min.x + 2.0, layout.note.min.y + 5.0),
                12.0,
                WARN,
                &text,
                LAYER + 2,
            );
        }
    }
}

const WARN: Rgba = Rgba::new(0.95, 0.62, 0.18, 1.0);

/// Makes the layer the form names inside its parent, as one undo step,
/// and makes it the edit target. Refused, with the reason on the form,
/// when the name will not do or the scene cannot make it.
pub fn add_layer(
    form: &mut NewLayer,
    scene: &mut dyn Scene,
    session: &mut Session,
) -> Option<String> {
    let layers = scene.layer_tree();
    let name = match layer_name(form.field.text(), &layers) {
        Ok(name) => name,
        Err(why) => {
            form.note = Some(why);
            return None;
        }
    };
    let label = format!("New layer {name}");
    let applied = scene.apply(&Transaction {
        label: label.clone(),
        commands: vec![Command::AddSublayer {
            layer: form.parent as u32,
            asset: format!("./{name}"),
            weakest: form.weakest,
        }],
    });
    if let Err(error) = applied {
        form.note = Some(error.message);
        return None;
    }
    session.history.record(label);
    let layers = scene.layer_tree();
    if let Some(index) = layers
        .iter()
        .position(|l| l.parent == Some(form.parent) && l.name == name)
    {
        if let Err(error) = target(scene, session, index) {
            session.said = Some(error.message);
        }
    }
    Some(name)
}

/// The tool. The tree is read when the stage's structure changes, after
/// the tool's own acts and every frame the tree shows, since unsaved-edit
/// marks change with any edit.
#[derive(Default)]
struct LayerStack {
    layers: Vec<LayerInfo>,
    /// Where the Edits notch was last drawn, and the last tap on it, for a
    /// double tap.
    notch: Option<Rect>,
    tapped: Option<std::time::Instant>,
    /// Whether the notch's list of layers is open, and where it was last
    /// drawn.
    picking: bool,
    picker: Option<Rect>,
    /// What the layers were read at: the structure, the edits and the
    /// saves, each of which moves a layer's unsaved mark.
    epoch: Option<(u64, u64, u64)>,
    /// The New layer form, while it is open.
    form: Option<NewLayer>,
}

/// The longest between two taps on the Edits notch that open the edit
/// target as text, in seconds.
const DOUBLE_TAP: f64 = 0.4;

impl LayerStack {
    fn open_form(&mut self, session: &mut Session) {
        match self.layers.iter().position(|l| l.edit_target) {
            Some(parent) => self.form = Some(NewLayer::new(parent, &self.layers)),
            None => {
                session.said =
                    Some("A new layer goes inside the edit target, and there is none".into())
            }
        }
    }

    fn submit(&mut self, ctx: &mut ToolContext<'_>) {
        let Some(form) = self.form.as_mut() else {
            return;
        };
        if add_layer(form, ctx.scene, ctx.session).is_some() {
            self.form = None;
        }
        self.refresh(ctx.scene, ctx.session, true);
    }

    fn form_tap(&mut self, ctx: &mut ToolContext<'_>, point: Vec2) -> bool {
        let tree = panel_rect(ctx.view.rect, self.layers.len());
        let Some(form) = self.form.as_mut() else {
            return false;
        };
        match NewLayer::hit(&form.layout(tree), point) {
            None => return false,
            Some(FormHit::Place) => form.weakest = !form.weakest,
            Some(FormHit::Cancel) => self.form = None,
            Some(FormHit::Add) => self.submit(ctx),
            Some(FormHit::Field | FormHit::Panel) => {}
        }
        true
    }

    /// A tap on the Edits notch opens or closes its list of layers; a
    /// second soon after the first opens the layer edits go to in the text
    /// editor instead. While the list is open, a tap on a row makes that
    /// layer the edit target, and any tap closes the list.
    fn notch_gesture(&mut self, ctx: &mut ToolContext<'_>, gesture: &Gesture) -> Result<bool> {
        let Gesture::Tap { position, .. } = gesture else {
            return Ok(false);
        };
        let on_notch = self.notch.is_some_and(|notch| notch.contains(*position));
        if self.picking && !on_notch {
            self.picking = false;
            let chosen = self
                .picker
                .and_then(|list| hit_panel(list, &self.layers, *position));
            if let Some(Hit::Row(i) | Hit::Mute(i)) = chosen {
                if self.layers[i].active() {
                    target(ctx.scene, ctx.session, i)?;
                }
                self.refresh(ctx.scene, ctx.session, true);
            }
            return Ok(true);
        }
        if !on_notch {
            return Ok(false);
        }
        let now = std::time::Instant::now();
        let again = self
            .tapped
            .is_some_and(|at| now.duration_since(at).as_secs_f64() <= DOUBLE_TAP);
        if !again {
            self.tapped = Some(now);
            self.refresh(ctx.scene, ctx.session, true);
            self.picking = !self.picking;
            return Ok(true);
        }
        self.tapped = None;
        self.picking = false;
        if let Some(layer) = self.layers.iter().find(|l| l.edit_target) {
            ctx.session.text_open = Some(TextOpen {
                layer: layer.identifier.clone(),
                spec: String::new(),
            });
        }
        Ok(true)
    }

    fn refresh(&mut self, scene: &mut dyn Scene, session: &Session, always: bool) {
        let epoch = (
            session.structure_epoch,
            session.history.changes(),
            session.saves,
        );
        if always || self.epoch != Some(epoch) {
            self.epoch = Some(epoch);
            self.layers = scene.layer_tree();
        }
    }

    fn draw_tree(&self, list: &mut DrawList, panel: Rect, base: u32) {
        list.rect(panel, 8.0, theme::PANEL, theme::NONE, base);
        for (i, layer) in self.layers.iter().enumerate() {
            let row = row_rect(panel, i);
            if layer.edit_target {
                list.rect(row, 4.0, TARGET, theme::NONE, base + 1);
            }
            let dot = dot_center(row, layer);
            let colour = if layer.active() { ON } else { DIM };
            if layer.muted || layer.missing {
                list.arc(
                    dot,
                    DOT - 1.5,
                    DOT,
                    0.0,
                    std::f32::consts::TAU,
                    colour,
                    base + 2,
                );
            } else {
                list.disc(dot, DOT, colour, base + 2);
            }
            let text = if layer.missing {
                format!("{} (missing)", layer.name)
            } else {
                layer.name.clone()
            };
            let origin = Vec2::new(dot.x + DOT + 8.0, row.min.y + 6.0);
            let colour = if layer.active() { theme::TEXT } else { DIM };
            // A deep sublayer's name is cut at the panel's edge, with room
            // left for the unsaved dot.
            let text = font::fit(&text, row.max.x - origin.x - 16.0, 14.0);
            list.text(origin, 14.0, colour, &text, base + 2);
            if layer.dirty {
                let x = origin.x + font::width(&text, 14.0) + 6.0;
                list.disc(Vec2::new(x, dot.y), 3.0, theme::ACTIVE, base + 2);
            }
        }
    }
}

impl Tool for LayerStack {
    fn info(&self) -> &ToolInfo {
        &INFO
    }

    fn menu_items(&self, session: &Session) -> Vec<MenuItem> {
        if session.workspace != TREE_WORKSPACE || self.layers.is_empty() {
            return Vec::new();
        }
        let targets = self
            .layers
            .iter()
            .enumerate()
            .filter(|(_, l)| l.active())
            .map(|(i, l)| {
                let label = if l.edit_target {
                    format!("{} (current)", l.name)
                } else {
                    l.name.clone()
                };
                MenuItem::new(&format!("layer_stack.target.{i}"), &label)
            })
            .collect();
        let mutes = self
            .layers
            .iter()
            .enumerate()
            .filter(|(_, l)| l.can_mute())
            .map(|(i, l)| {
                let label = if l.muted {
                    format!("Unmute {}", l.name)
                } else {
                    format!("Mute {}", l.name)
                };
                MenuItem::new(&format!("layer_stack.mute.{i}"), &label)
            })
            .collect();
        vec![MenuItem::submenu(
            "layer_stack",
            "Layers",
            vec![
                MenuItem::submenu("layer_stack.target", "Edit target", targets),
                MenuItem::submenu("layer_stack.mute", "Mute", mutes),
                MenuItem::new("layer_stack.new", "New layer\u{2026}"),
            ],
        )]
    }

    fn on_command(&mut self, ctx: &mut ToolContext<'_>, command: &str) -> Result<bool> {
        let Some(rest) = command.strip_prefix("layer_stack.") else {
            return Ok(false);
        };
        if rest == "new" {
            self.refresh(ctx.scene, ctx.session, true);
            self.open_form(ctx.session);
            return Ok(true);
        }
        let (act, index) = match rest.split_once('.') {
            Some((act, index)) => match index.parse::<usize>() {
                Ok(index) => (act, index),
                Err(_) => return Ok(false),
            },
            None => return Ok(false),
        };
        self.refresh(ctx.scene, ctx.session, true);
        match act {
            "target" => target(ctx.scene, ctx.session, index)?,
            "mute" => toggle_mute(ctx.scene, &self.layers, index)?,
            _ => return Ok(false),
        }
        self.refresh(ctx.scene, ctx.session, true);
        Ok(true)
    }

    fn on_gesture(&mut self, ctx: &mut ToolContext<'_>, gesture: &Gesture) -> Result<bool> {
        if ctx.session.workspace != TREE_WORKSPACE {
            return self.notch_gesture(ctx, gesture);
        }
        let Gesture::Tap { position, .. } = gesture else {
            return Ok(false);
        };
        self.refresh(ctx.scene, ctx.session, true);
        if self.form_tap(ctx, *position) {
            return Ok(true);
        }
        match hit(ctx.view.rect, &self.layers, *position) {
            None => return Ok(false),
            Some(Hit::Panel) => {}
            Some(Hit::Mute(i)) => toggle_mute(ctx.scene, &self.layers, i)?,
            Some(Hit::Row(i)) => {
                if self.layers[i].active() {
                    target(ctx.scene, ctx.session, i)?;
                }
            }
        }
        self.refresh(ctx.scene, ctx.session, true);
        Ok(true)
    }

    fn wants_text(&self) -> bool {
        self.form.is_some()
    }

    fn front(&self) -> bool {
        self.picking
    }

    /// The list drops over other tools' panels, such as Subsets, so it
    /// takes taps before them.
    fn over(&self) -> bool {
        self.picking
    }

    fn on_text(&mut self, ctx: &mut ToolContext<'_>, input: &TextInput) -> Result<bool> {
        let Some(form) = self.form.as_mut() else {
            return Ok(false);
        };
        match form.field.apply(input) {
            TextOutcome::Editing => {
                form.note = None;
            }
            TextOutcome::Submitted(_) => self.submit(ctx),
            TextOutcome::Cancelled => self.form = None,
        }
        Ok(true)
    }

    /// `row:NAME` for a layer's row (a tap makes it the edit target),
    /// `dot:NAME` for its mute dot, and on the New layer form `form:name`,
    /// `form:place`, `form:cancel` and `form:add`. Outside Rig: Prim and
    /// Layer, `badge` is the Edits notch and `pick:NAME` a layer's row on
    /// the list it drops.
    fn target(&mut self, pane: Rect, what: &str) -> Option<Vec2> {
        let centre = |r: Rect| Vec2::new((r.min.x + r.max.x) * 0.5, (r.min.y + r.max.y) * 0.5);
        if what == "badge" {
            return self.notch.map(centre);
        }
        if let Some(name) = what.strip_prefix("pick:") {
            let list = self.picker?;
            let index = self.layers.iter().position(|l| l.name == name)?;
            let row = row_rect(list, index);
            return Some(Vec2::new(
                dot_center(row, &self.layers[index]).x + DOT + 60.0,
                centre(row).y,
            ));
        }
        let panel = panel_rect(pane, self.layers.len());
        if let Some(part) = what.strip_prefix("form:") {
            let layout = self.form.as_ref()?.layout(panel);
            return Some(match part {
                "name" => centre(layout.field.field),
                "place" => centre(layout.place),
                "cancel" => centre(layout.cancel),
                "add" => centre(layout.add),
                _ => return None,
            });
        }
        let (kind, name) = what.split_once(':')?;
        let index = self.layers.iter().position(|l| l.name == name)?;
        let row = row_rect(panel, index);
        match kind {
            "row" => Some(Vec2::new(
                dot_center(row, &self.layers[index]).x + DOT + 60.0,
                centre(row).y,
            )),
            "dot" => Some(dot_center(row, &self.layers[index])),
            _ => None,
        }
    }

    /// `target=NAME` (the edit target), `layers=N`, `layer=NAME@DEPTH` for
    /// each, strongest first, `unsaved=NAME` for each with unsaved edits,
    /// and `form=open|none`, with `note=yes` when the form refuses.
    fn describe(&self) -> Option<String> {
        let mut words = vec![
            format!(
                "target={}",
                edit_target_name(&self.layers).unwrap_or("none")
            ),
            format!("layers={}", self.layers.len()),
        ];
        for layer in &self.layers {
            words.push(format!("layer={}@{}", layer.name, layer.depth));
            if layer.dirty {
                words.push(format!("unsaved={}", layer.name));
            }
        }
        words.push(format!(
            "form={}",
            if self.form.is_some() { "open" } else { "none" }
        ));
        words.push(format!(
            "picker={}",
            if self.picking { "open" } else { "none" }
        ));
        if self.form.as_ref().is_some_and(|f| f.note.is_some()) {
            words.push("note=yes".into());
        }
        Some(words.join(" "))
    }

    fn draw(&mut self, ctx: &mut ToolContext<'_>, viewport: &mut Viewport) -> Result<()> {
        let tree = ctx.session.workspace == TREE_WORKSPACE;
        self.refresh(ctx.scene, ctx.session, tree);
        if !tree {
            self.form = None;
        }
        if tree && !self.layers.is_empty() {
            let panel = panel_rect(viewport.rect, self.layers.len());
            let mut list = std::mem::take(&mut viewport.editor_overlay);
            self.draw_tree(&mut list, panel, LAYER);
            if let Some(form) = &self.form {
                let layout = form.layout(panel);
                form.draw(&mut list, &layout);
                viewport.claims.push(layout.panel);
            }
            viewport.editor_overlay = list;
            viewport.claims.push(panel);
            self.notch = None;
            self.picking = false;
            self.picker = None;
            return Ok(());
        }
        // In a live session the edit target is the session's layer, which
        // is no layer of the tree.
        let target = match &ctx.session.live_session {
            Some(_) => Some("live session"),
            None => edit_target_name(&self.layers),
        };
        if let Some(name) = target {
            let mut rows = vec![("layer".to_string(), name.to_string())];
            if let Some(session) = &ctx.session.live_session {
                rows.push(("live".into(), session.clone()));
            }
            if let Some(unsaved) = unsaved(&self.layers) {
                rows.push(("unsaved".into(), unsaved));
            }
            // A notch at the top right; the view cube goes to its left.
            let hud = Hud {
                title: "Edits".into(),
                rows,
                anchor: Anchor::Notch,
            };
            let notch = hud.rect(viewport.rect);
            viewport.claims.push(notch);
            viewport.huds.push(hud);
            self.notch = Some(notch);
        } else {
            self.notch = None;
        }
        // The list drops from the notch. A live session edits its own
        // layer, which no tap here moves.
        if ctx.session.live_session.is_some() || self.layers.is_empty() {
            self.picking = false;
        }
        self.picker = match self.notch {
            Some(notch) if self.picking => {
                let list = picker_rect(notch, self.layers.len());
                let mut overlay = std::mem::take(&mut viewport.editor_overlay);
                self.draw_tree(&mut overlay, list, PICKER_LAYER);
                viewport.editor_overlay = overlay;
                viewport.claims.push(list);
                Some(list)
            }
            _ => {
                self.picking = false;
                None
            }
        };
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ovrig_render::NullRenderer;
    use ovrig_scene::NullScene;
    use ovrig_types::{Modifiers, PointerDevice};

    fn run(
        tool: &mut Box<dyn Tool>,
        scene: &mut NullScene,
        session: &mut Session,
    ) -> (Viewport, Rect) {
        let mut viewport = Viewport::new(Box::new(NullRenderer::new(800, 600)), 800, 600);
        tool.draw(
            &mut ToolContext {
                session,
                scene,
                view: &Default::default(),
            },
            &mut viewport,
        )
        .unwrap();
        let rect = viewport.rect;
        (viewport, rect)
    }

    fn tap(
        tool: &mut Box<dyn Tool>,
        scene: &mut NullScene,
        session: &mut Session,
        pane: Rect,
        at: Vec2,
    ) -> bool {
        let view = ovrig_viewport::ViewState {
            rect: pane,
            ..Default::default()
        };
        tool.on_gesture(
            &mut ToolContext {
                session,
                scene,
                view: &view,
            },
            &Gesture::Tap {
                device: PointerDevice::Pen,
                position: at,
                modifiers: Modifiers::default(),
            },
        )
        .unwrap()
    }

    fn in_tree(scene: &NullScene) -> Session {
        let mut session = Session::new(scene.time_range());
        session.workspace = TREE_WORKSPACE;
        session
    }

    fn row_point(pane: Rect, layers: &[LayerInfo], index: usize, on_dot: bool) -> Vec2 {
        let row = row_rect(panel_rect(pane, layers.len()), index);
        if on_dot {
            dot_center(row, &layers[index])
        } else {
            Vec2::new(row.max.x - 20.0, row.min.y + ROW * 0.5)
        }
    }

    fn command(tool: &mut Box<dyn Tool>, scene: &mut NullScene, session: &mut Session, id: &str) {
        assert!(tool
            .on_command(
                &mut ToolContext {
                    session,
                    scene,
                    view: &Default::default(),
                },
                id,
            )
            .unwrap());
    }

    fn typed(tool: &mut Box<dyn Tool>, scene: &mut NullScene, session: &mut Session, text: &str) {
        let mut ctx = ToolContext {
            session,
            scene,
            view: &Default::default(),
        };
        assert!(tool.wants_text());
        tool.on_text(&mut ctx, &TextInput::Insert(text.into()))
            .unwrap();
    }

    #[test]
    fn a_layer_name_gets_usda_and_must_be_new_to_the_stack() {
        let mut scene = NullScene::new();
        let layers = scene.layer_tree();
        assert_eq!(
            layer_name(" CyborgArm_rig ", &layers).unwrap(),
            "CyborgArm_rig.usda"
        );
        assert_eq!(layer_name("deform.usdc", &layers).unwrap(), "deform.usdc");
        assert!(layer_name("", &layers).is_err());
        assert!(layer_name("rigs/arm", &layers).is_err());
        assert!(layer_name("notes.txt", &layers).is_err());
        assert_eq!(
            layer_name("Anim.usda", &layers).unwrap_err(),
            "Anim.usda is in the stack already"
        );
        assert_eq!(
            layer_name("anim", &layers).unwrap_err(),
            "anim.usda is in the stack already"
        );
    }

    #[test]
    fn new_layer_opens_a_form_under_the_tree_for_the_edit_target() {
        let mut scene = NullScene::new();
        let mut session = in_tree(&scene);
        let mut tool = tool();
        run(&mut tool, &mut scene, &mut session);
        let items = tool.menu_items(&session);
        assert!(items[0].children.iter().any(|i| i.id == "layer_stack.new"));
        command(&mut tool, &mut scene, &mut session, "layer_stack.new");
        assert!(tool.wants_text());
        let line = tool.describe().unwrap();
        assert!(
            line.contains("target=shot.usda") && line.contains("form=open"),
            "{line}"
        );
        assert!(line.contains("layer=rig_face.usda@2"), "{line}");
        let (viewport, pane) = run(&mut tool, &mut scene, &mut session);
        assert_eq!(viewport.claims.len(), 2, "the form claims its panel too");
        let drawn = |viewport: &Viewport| -> Vec<String> {
            let list = &viewport.editor_overlay;
            list.prims
                .iter()
                .filter(|p| p.kind == ovrig_types::draw::PrimKind::Text)
                .map(|p| list.text[p.first as usize..(p.first + p.count) as usize].to_string())
                .collect()
        };
        assert!(drawn(&viewport)
            .iter()
            .any(|t| t == "New layer inside shot.usda"));
        assert!(drawn(&viewport).iter().any(|t| t == "On top (strongest)"));
        // The place toggle flips; a name in the stack is refused on the form.
        let place = tool.target(pane, "form:place").unwrap();
        assert!(tap(&mut tool, &mut scene, &mut session, pane, place));
        let (viewport, _) = run(&mut tool, &mut scene, &mut session);
        assert!(drawn(&viewport)
            .iter()
            .any(|t| t.starts_with("Under shot.usda")));
        typed(&mut tool, &mut scene, &mut session, "anim");
        let add = tool.target(pane, "form:add").unwrap();
        assert!(tap(&mut tool, &mut scene, &mut session, pane, add));
        assert!(tool.describe().unwrap().contains("note=yes"));
        let (viewport, _) = run(&mut tool, &mut scene, &mut session);
        assert!(drawn(&viewport)
            .iter()
            .any(|t| t.contains("in the stack already")));
        // Cancel closes it; so does leaving the workspace.
        let cancel = tool.target(pane, "form:cancel").unwrap();
        assert!(tap(&mut tool, &mut scene, &mut session, pane, cancel));
        assert!(!tool.wants_text());
        command(&mut tool, &mut scene, &mut session, "layer_stack.new");
        session.workspace = "rig.rig";
        run(&mut tool, &mut scene, &mut session);
        assert!(!tool.wants_text());
    }

    #[test]
    fn a_layer_row_and_dot_are_script_targets() {
        let mut scene = NullScene::new();
        let mut session = in_tree(&scene);
        let mut tool = tool();
        let (_, pane) = run(&mut tool, &mut scene, &mut session);
        let row = tool.target(pane, "row:rig_face.usda").unwrap();
        assert!(tap(&mut tool, &mut scene, &mut session, pane, row));
        assert!(tool.describe().unwrap().contains("target=rig_face.usda"));
        let dot = tool.target(pane, "dot:rig.usda").unwrap();
        assert!(tap(&mut tool, &mut scene, &mut session, pane, dot));
        assert!(scene.layer_tree()[2].muted);
        assert!(tool.target(pane, "row:nothing.usda").is_none());
        assert!(
            tool.target(pane, "badge").is_none(),
            "no notch over the tree"
        );
    }

    #[test]
    fn the_edits_notch_is_a_script_target_outside_the_tree() {
        let mut scene = NullScene::new();
        let mut session = Session::new(scene.time_range());
        let mut tool = tool();
        let (viewport, pane) = run(&mut tool, &mut scene, &mut session);
        let notch = viewport.huds[0].rect(pane);
        let badge = tool.target(pane, "badge").unwrap();
        assert!(notch.contains(badge));
        session.workspace = TREE_WORKSPACE;
        run(&mut tool, &mut scene, &mut session);
        assert!(tool.target(pane, "badge").is_none());
    }

    #[test]
    fn the_tree_draws_in_the_layer_workspace_and_claims_its_panel() {
        let mut scene = NullScene::new();
        let mut session = in_tree(&scene);
        let mut tool = tool();
        let (viewport, pane) = run(&mut tool, &mut scene, &mut session);
        assert_eq!(viewport.claims, vec![panel_rect(pane, 5)]);
        assert!(viewport.huds.is_empty());
        assert!(!viewport.editor_overlay.prims.is_empty());
    }

    #[test]
    fn other_workspaces_get_an_edit_target_notch_a_double_tap_opens_as_text() {
        let mut scene = NullScene::new();
        let mut session = Session::new(scene.time_range());
        let mut tool = tool();
        let (viewport, pane) = run(&mut tool, &mut scene, &mut session);
        assert_eq!(viewport.huds.len(), 1);
        assert_eq!(viewport.huds[0].rows[0].1, "shot.usda");
        // A notch on the pane's top right, which the cube keeps clear of.
        let notch = viewport.huds[0].rect(pane);
        assert_eq!(viewport.huds[0].anchor, Anchor::Notch);
        assert_eq!((notch.max.x, notch.min.y), (pane.max.x, pane.min.y));
        assert_eq!(viewport.claims, vec![notch]);
        let inside = Vec2::new(notch.min.x + 20.0, notch.min.y + 10.0);
        assert!(tap(&mut tool, &mut scene, &mut session, pane, inside));
        assert!(
            session.text_open.is_none(),
            "one tap drops the list, no text"
        );
        assert!(tap(&mut tool, &mut scene, &mut session, pane, inside));
        let open = session.text_open.take().expect("two taps open the layer");
        assert_eq!(open.spec, "");
        assert!(open.layer.ends_with("shot.usda"), "{}", open.layer);
        // Off the notch the taps are the viewport's.
        let off = Vec2::new(notch.min.x - 50.0, notch.max.y + 50.0);
        assert!(!tap(&mut tool, &mut scene, &mut session, pane, off));
    }

    #[test]
    fn a_tap_on_the_notch_drops_the_layers_to_pick_the_edit_target_from() {
        let mut scene = NullScene::new();
        let mut session = Session::new(scene.time_range());
        session.workspace = "rig.graph";
        let mut tool = tool();
        let (viewport, pane) = run(&mut tool, &mut scene, &mut session);
        assert_eq!(viewport.claims.len(), 1);
        assert!(tool.target(pane, "pick:rig.usda").is_none(), "no list yet");
        let badge = tool.target(pane, "badge").unwrap();
        assert!(tap(&mut tool, &mut scene, &mut session, pane, badge));
        assert!(tool.describe().unwrap().contains("picker=open"));
        assert!(tool.front(), "the open list takes taps before the rest");
        assert!(tool.over(), "and before the panels it drops over");
        let (viewport, _) = run(&mut tool, &mut scene, &mut session);
        let notch = viewport.huds[0].rect(pane);
        let list = picker_rect(notch, 5);
        assert_eq!(viewport.claims, vec![notch, list]);
        assert!(list.min.y > notch.max.y && list.max.x <= pane.max.x);
        assert!(viewport
            .editor_overlay
            .prims
            .iter()
            .all(|p| p.layer >= PICKER_LAYER));
        // A tap on a row moves edits there and closes the list.
        let row = tool.target(pane, "pick:rig_face.usda").unwrap();
        assert!(list.contains(row));
        assert!(tap(&mut tool, &mut scene, &mut session, pane, row));
        assert!(scene.layer_tree()[3].edit_target);
        assert_eq!(session.edit_target, 3);
        let line = tool.describe().unwrap();
        assert!(
            line.contains("target=rig_face.usda") && line.contains("picker=none"),
            "{line}"
        );
        let (viewport, _) = run(&mut tool, &mut scene, &mut session);
        assert_eq!(viewport.huds[0].rows[0].1, "rig_face.usda");
        assert_eq!(viewport.claims.len(), 1, "the list is gone");
        // A tap off the list closes it and changes nothing. (Past the double
        // tap's time, so this tap opens the list again, not the text.)
        std::thread::sleep(std::time::Duration::from_secs_f64(DOUBLE_TAP + 0.05));
        let badge = tool.target(pane, "badge").unwrap();
        tap(&mut tool, &mut scene, &mut session, pane, badge);
        assert!(tool.describe().unwrap().contains("picker=open"));
        assert!(session.text_open.is_none());
        run(&mut tool, &mut scene, &mut session);
        let off = Vec2::new(pane.min.x + 40.0, pane.max.y - 40.0);
        assert!(tap(&mut tool, &mut scene, &mut session, pane, off));
        assert!(tool.describe().unwrap().contains("picker=none"));
        assert_eq!(session.edit_target, 3);
        // The tree's workspace has no notch and no list.
        std::thread::sleep(std::time::Duration::from_secs_f64(DOUBLE_TAP + 0.05));
        tap(&mut tool, &mut scene, &mut session, pane, badge);
        assert!(tool.front());
        session.workspace = TREE_WORKSPACE;
        run(&mut tool, &mut scene, &mut session);
        assert!(!tool.front());
    }

    #[test]
    fn tapping_a_dot_mutes_the_branch_and_moves_the_edit_target_off_it() {
        let mut scene = NullScene::new();
        let mut session = in_tree(&scene);
        let mut tool = tool();
        let (_, pane) = run(&mut tool, &mut scene, &mut session);
        let layers = scene.layer_tree();

        // Edits to the face rig, then mute the rig layer above it.
        assert!(tap(
            &mut tool,
            &mut scene,
            &mut session,
            pane,
            row_point(pane, &layers, 3, false)
        ));
        assert!(scene.layer_tree()[3].edit_target);
        assert_eq!(session.edit_target, 3);
        assert!(tap(
            &mut tool,
            &mut scene,
            &mut session,
            pane,
            row_point(pane, &layers, 2, true)
        ));
        let after = scene.layer_tree();
        assert!(after[2].muted && after[3].hidden && !after[3].muted);
        assert!(after[0].edit_target, "the root takes edits again");
        assert_eq!(edit_target_name(&after), Some("shot.usda"));
        assert_eq!(
            session.history.undo_depth(),
            0,
            "muting is not an undo step"
        );

        // A hidden row takes no edits; its dot still works for its own state.
        assert!(tap(
            &mut tool,
            &mut scene,
            &mut session,
            pane,
            row_point(pane, &layers, 3, false)
        ));
        assert!(scene.layer_tree()[0].edit_target);
        assert!(tap(
            &mut tool,
            &mut scene,
            &mut session,
            pane,
            row_point(pane, &layers, 2, true)
        ));
        assert!(scene.layer_tree().iter().all(|l| l.active()));
    }

    #[test]
    fn the_edits_hud_names_the_live_session_while_the_stage_is_in_one() {
        let mut scene = NullScene::new();
        let mut session = Session::new(scene.time_range());
        let mut tool = LayerStack::default();
        let mut viewport = Viewport::new(Box::new(NullRenderer::new(800, 600)), 800, 600);
        let mut rows = |scene: &mut NullScene, session: &mut Session| {
            viewport.huds.clear();
            let view = viewport.view().clone();
            let mut ctx = ToolContext {
                session,
                scene,
                view: &view,
            };
            tool.draw(&mut ctx, &mut viewport).unwrap();
            assert_eq!(viewport.huds[0].title, "Edits");
            viewport.huds[0].rows.clone()
        };
        for workspace in ["rig.rig", "animate"] {
            session.workspace = workspace;
            session.live_session = None;
            let plain = rows(&mut scene, &mut session);
            assert!(plain.iter().all(|(key, _)| key != "live"), "{workspace}");
            session.live_session = Some("Review".into());
            let joined = rows(&mut scene, &mut session);
            assert_eq!(
                joined[..2],
                [
                    ("layer".to_string(), "live session".to_string()),
                    ("live".to_string(), "Review".to_string())
                ],
                "{workspace}"
            );
        }
    }

    #[test]
    fn the_edits_hud_names_what_is_unsaved_until_a_save() {
        let mut scene = NullScene::new();
        let mut session = Session::new(scene.time_range());
        session.workspace = "rig.rig";
        let mut tool = LayerStack::default();
        let mut viewport = Viewport::new(Box::new(NullRenderer::new(800, 600)), 800, 600);
        let mut rows = |scene: &mut NullScene, session: &mut Session| {
            viewport.huds.clear();
            let view = viewport.view().clone();
            let mut ctx = ToolContext {
                session,
                scene,
                view: &view,
            };
            tool.draw(&mut ctx, &mut viewport).unwrap();
            viewport.huds[0].rows.clone()
        };
        assert_eq!(rows(&mut scene, &mut session).len(), 1);
        let edit = ovrig_core::Transaction {
            label: "Edit".into(),
            commands: Vec::new(),
        };
        scene.apply(&edit).unwrap();
        session.history.record("Edit");
        let shown = rows(&mut scene, &mut session);
        assert_eq!(shown[1], ("unsaved".to_string(), "shot.usda".to_string()));
        // The File menu's save counts on the session; the mark goes.
        let files: Vec<String> = scene.file_layers().into_iter().map(|l| l.path).collect();
        scene.save_layers(&files).unwrap();
        session.saves += 1;
        assert_eq!(rows(&mut scene, &mut session).len(), 1);
    }

    #[test]
    fn the_root_stays_on_and_taps_off_the_panel_pass_through() {
        let mut scene = NullScene::new();
        let mut session = in_tree(&scene);
        let mut tool = tool();
        let (_, pane) = run(&mut tool, &mut scene, &mut session);
        let layers = scene.layer_tree();
        assert!(tap(
            &mut tool,
            &mut scene,
            &mut session,
            pane,
            row_point(pane, &layers, 0, true)
        ));
        assert!(!scene.layer_tree()[0].muted);
        assert!(!tap(
            &mut tool,
            &mut scene,
            &mut session,
            pane,
            Vec2::new(700.0, 500.0)
        ));
    }

    #[test]
    fn the_marking_menu_targets_and_mutes_layers() {
        let mut scene = NullScene::new();
        let mut session = in_tree(&scene);
        let mut tool = tool();
        run(&mut tool, &mut scene, &mut session);
        let menu = tool.menu_items(&session);
        assert_eq!(menu[0].label, "Layers");
        let targets: Vec<&str> = menu[0].children[0]
            .children
            .iter()
            .map(|i| i.label.as_str())
            .collect();
        assert_eq!(
            targets,
            [
                "shot.usda (current)",
                "anim.usda",
                "rig.usda",
                "rig_face.usda",
                "model.usda"
            ]
        );
        assert_eq!(
            menu[0].children[1].children.len(),
            4,
            "the root cannot be muted"
        );

        let mut ctx = ToolContext {
            session: &mut session,
            scene: &mut scene,
            view: &Default::default(),
        };
        assert!(tool.on_command(&mut ctx, "layer_stack.target.1").unwrap());
        assert!(tool.on_command(&mut ctx, "layer_stack.mute.4").unwrap());
        assert!(!tool.on_command(&mut ctx, "space_switch.1").unwrap());
        let layers = scene.layer_tree();
        assert!(layers[1].edit_target && layers[4].muted);

        session.workspace = "animate";
        assert!(tool.menu_items(&session).is_empty());
    }
}
