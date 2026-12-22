//! Layer stack, muting and the edit target.
//!
//! In the Rig: Prim and Layer workspace the root layer's sublayer tree is
//! drawn in the viewport, strongest first, one row per layer indented under
//! the layer that sublayers it. The dot at the left of a row mutes or
//! unmutes the layer and everything it sublayers; tapping the rest of the
//! row makes it the edit target. Muting is session state, not an edit: no
//! layer is written and it is not an undo step, and an edit target that
//! muting turns off moves to the root layer. A dot after a name marks
//! unsaved edits. A tree with more layers than its place has room for
//! scrolls, with the wheel or a drag. A sublayer that plays at another time
//! than its own says its offset and scale after its name.
//!
//! The marking menu carries the same two acts for pen and touch, and what
//! changes the stack, each as one undo step: a sublayer is added to the edit
//! target by its file, a new one is made, and one is taken out, moved past
//! its neighbour or given another time. Sublayers never add up in USD, the
//! strongest one that animates an attribute wins at every frame, so Append
//! take joins a layer's keys to the ones the stage shows without it and
//! writes both to the edit target. Every workspace shows a badge naming the
//! edit target.
//!
//! Replaces: layerStackModel, layerStackUI.

use crate::layer_form::{LayerForm, Submitted, Tapped};
use crate::{Tool, ToolContext, ToolInfo};
use ovrig_core::{Command, Panel, Session, TextOpen, Transaction};
use ovrig_input::{Gesture, TextInput};
use ovrig_overlay::{layers, theme, wheel_step, Anchor, Hud, MenuItem, TextOutcome};
use ovrig_scene::Scene;
use ovrig_types::draw::DrawList;
use ovrig_types::{font, FileLayer, LayerInfo, Rect, Result, Rgba, SublayerEdit, Vec2};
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

/// The room at the left of the pane, beside the outliner when it is docked,
/// that the tree, the opinions and the arcs share: the tree at the top left,
/// the arcs at the bottom left, and the opinions to their right, or between
/// them when the room is too narrow for that.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Column {
    room: Rect,
    /// How high the tree and the arcs may be, as they stand.
    tree: f32,
    arcs: f32,
    /// The opinions go between the two.
    pub stacked: bool,
}

/// Margins of the shared room and the gap between its panels.
const EDGE: f32 = 16.0;
const TOP: f32 = 48.0;
const GAP: f32 = 8.0;
/// The least of the pane's width the opinions can be read in.
const OPINIONS: f32 = 300.0;

impl Column {
    /// Shares the room out between a tree of `rows` layers and `lines` of
    /// arcs. Each gets what it needs when both fit; a panel that does not
    /// gets half, or what the other leaves, and scrolls.
    pub fn new(pane: Rect, session: &Session, rows: usize, lines: usize) -> Column {
        let room = if session.undocked.contains(Panel::Outliner) {
            pane
        } else {
            crate::outliner::beside(pane)
        };
        let stacked = room.width() < EDGE + crate::composition_arcs::WIDTH + 2.0 * GAP + OPINIONS;
        let tree = ROW * rows as f32 + 12.0;
        let arcs = crate::composition_arcs::height(lines);
        let high = (room.height() - TOP - EDGE).max(0.0);
        let (tree, arcs) = if stacked {
            let most = (high - 2.0 * GAP) / 3.0;
            (tree.min(most), arcs.min(most))
        } else if tree + GAP + arcs <= high || lines == 0 {
            (tree.min(high), arcs)
        } else {
            let half = (high - GAP) * 0.5;
            let tree = tree.min(half.max(high - GAP - arcs));
            (tree, arcs.min(high - GAP - tree))
        };
        Column {
            room,
            tree,
            arcs,
            stacked,
        }
    }

    fn wide(&self, want: f32) -> f32 {
        want.min(self.room.width() - EDGE - GAP).max(120.0)
    }

    /// The tree's place.
    pub fn tree(&self) -> Rect {
        Rect::from_xywh(
            self.room.min.x + EDGE,
            self.room.min.y + TOP,
            self.wide(WIDTH),
            self.tree,
        )
    }

    /// The arcs' place.
    pub fn arcs(&self) -> Rect {
        Rect::from_xywh(
            self.room.min.x + EDGE,
            self.room.max.y - EDGE - self.arcs,
            self.wide(crate::composition_arcs::WIDTH),
            self.arcs,
        )
    }

    /// The most room the opinions have: beside the tree and the arcs, or
    /// between them.
    pub fn opinions(&self) -> Rect {
        if !self.stacked {
            let left = self.room.min.x + EDGE + crate::composition_arcs::WIDTH + GAP;
            return Rect::from_xywh(
                left,
                self.room.min.y + TOP,
                self.room.max.x - GAP - left,
                self.room.height() - TOP - 72.0,
            );
        }
        let above = if self.tree > 0.0 {
            self.tree + GAP
        } else {
            0.0
        };
        let below = if self.arcs > 0.0 {
            self.arcs + GAP
        } else {
            0.0
        };
        let top = self.room.min.y + TOP + above;
        Rect::from_xywh(
            self.room.min.x + EDGE,
            top,
            self.room.width() - EDGE - GAP,
            (self.room.max.y - EDGE - below - top).max(0.0),
        )
    }
}

/// How many rows a panel has room for.
fn room(panel: Rect) -> usize {
    (((panel.height() - 12.0 + 0.5) / ROW).floor()).max(1.0) as usize
}

/// The place of a line on the panel, counted from the first shown.
fn row_rect(panel: Rect, line: usize) -> Rect {
    Rect::from_xywh(
        panel.min.x + 4.0,
        panel.min.y + 6.0 + ROW * line as f32,
        panel.width() - 8.0,
        ROW,
    )
}

/// The thumb of a list `total` long that shows `shown` from `top`, at the
/// right edge of `track`; none when it all shows.
pub(crate) fn thumb(track: Rect, total: usize, shown: usize, top: usize) -> Option<Rect> {
    if total <= shown {
        return None;
    }
    let tall = (track.height() * shown as f32 / total as f32).clamp(14.0, track.height());
    let at = (track.height() - tall) * top as f32 / (total - shown) as f32;
    Some(Rect::from_xywh(
        track.max.x - 5.0,
        track.min.y + at,
        3.0,
        tall,
    ))
}

fn dot_center(row: Rect, layer: &LayerInfo) -> Vec2 {
    Vec2::new(
        row.min.x + 12.0 + INDENT * layer.depth as f32,
        row.min.y + ROW * 0.5,
    )
}

/// What a point lands on, for the tree drawn in `panel` from layer `top`.
pub fn hit(panel: Rect, layers: &[LayerInfo], top: usize, point: Vec2) -> Option<Hit> {
    if !panel.contains(point) {
        return None;
    }
    for (i, layer) in layers.iter().enumerate().skip(top).take(room(panel)) {
        let row = row_rect(panel, i - top);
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
/// many there are. A referenced file's count as a sublayer's do.
pub fn unsaved(layers: &[LayerInfo], files: &[FileLayer]) -> Option<String> {
    let mut dirty: Vec<&str> = layers
        .iter()
        .filter(|l| l.dirty)
        .map(|l| l.name.as_str())
        .collect();
    let listed = |file: &FileLayer| {
        let path = file.path.as_str();
        layers
            .iter()
            .any(|l| l.identifier.replace('\\', "/") == path)
    };
    dirty.extend(
        files
            .iter()
            .filter(|f| f.dirty && !f.root && !listed(f))
            .map(|f| f.name.as_str()),
    );
    match dirty.as_slice() {
        [] => None,
        [one] => Some(one.to_string()),
        many => Some(format!("{} layers", many.len())),
    }
}

/// When a sublayer plays, `+24 x0.5`: how many frames later than its own
/// times and by what they are scaled. `None` for one at its own.
pub fn timing(layer: &LayerInfo) -> Option<String> {
    // As many digits as say something: an offset is worked out from others.
    let number = |n: f64| (n * 1000.0).round() / 1000.0;
    let (offset, scale) = (number(layer.offset), number(layer.scale));
    let offset = match offset == 0.0 {
        true => None,
        false => Some(format!("{offset:+}")),
    };
    let scale = (scale != 1.0).then(|| format!("x{scale}"));
    match (offset, scale) {
        (None, None) => None,
        (Some(one), None) | (None, Some(one)) => Some(one),
        (Some(offset), Some(scale)) => Some(format!("{offset} {scale}")),
    }
}

/// Leaves the layer for the scene to mute if it is on, to unmute if muted.
/// The root stays on.
pub fn toggle_mute(session: &mut Session, layers: &[LayerInfo], index: usize) {
    if let Some(layer) = layers.get(index).filter(|layer| layer.can_mute()) {
        session.mute_layer(index as u32, !layer.muted);
    }
}

/// Makes a layer the edit target when the stage composes it.
pub fn target(scene: &mut dyn Scene, session: &mut Session, index: usize) -> Result<()> {
    scene.set_edit_target(index as u32)?;
    session.edit_target = index as u32;
    Ok(())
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
    /// What the layers were read at: the structure, the edits and the
    /// saves, each of which moves a layer's unsaved mark.
    epoch: Option<(u64, u64, u64)>,
    /// The first layer shown.
    top: usize,
    /// A drag that scrolls: where it began, and the first layer then.
    drag: Option<(f32, usize)>,
    /// The edit target the tree was last scrolled to.
    shown: Option<usize>,
    /// Files that no layer of the tree is, which can hold unsaved edits.
    files: Vec<FileLayer>,
    /// Adding a sublayer, or giving one another time.
    form: Option<LayerForm>,
    /// A drag that began on the form, which has nothing to drag.
    held: bool,
    /// An edit on its way to the scene: the undo steps there were before
    /// it, and what to say once it lands.
    sent: Option<(usize, String)>,
    /// The root layer when the tree was last read, and the layer edits went
    /// to: its identifier and its name.
    aimed: Option<(String, String, String)>,
    /// While every layer is brought back: how many have been so far, and
    /// how many times the tree was gone through.
    unmuting: Option<(usize, usize)>,
}

/// The longest between two taps on the Edits notch that open the edit
/// target as text, in seconds.
const DOUBLE_TAP: f64 = 0.4;

impl LayerStack {
    /// A tap on the Edits notch is its own; a second soon after the first
    /// opens the layer edits go to in the text editor.
    fn notch_gesture(&mut self, ctx: &mut ToolContext<'_>, gesture: &Gesture) -> Result<bool> {
        let Gesture::Tap { position, .. } = gesture else {
            return Ok(false);
        };
        if !self.notch.is_some_and(|notch| notch.contains(*position)) {
            return Ok(false);
        }
        let now = std::time::Instant::now();
        let again = self
            .tapped
            .is_some_and(|at| now.duration_since(at).as_secs_f64() <= DOUBLE_TAP);
        if !again {
            self.tapped = Some(now);
            return Ok(true);
        }
        self.tapped = None;
        if let Some(layer) = self.layers.iter().find(|l| l.edit_target) {
            // At what the layer says of the selection, if it says anything.
            let lead = ctx.session.selection.lead();
            ctx.session.text_open = Some(TextOpen {
                layer: layer.identifier.clone(),
                spec: lead
                    .and_then(|prim| ctx.scene.path_text(prim).ok())
                    .unwrap_or_default(),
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
            // The files are every one the stage uses: a badge's worth, not
            // a frame's.
            if self.epoch != Some(epoch) {
                self.files = scene.file_layers();
            }
            self.epoch = Some(epoch);
            self.layers = scene.layer_tree();
        }
    }

    /// The tree's place.
    fn panel(&self, ctx: &mut ToolContext<'_>, pane: Rect) -> Rect {
        let lines = crate::composition_arcs::line_count(ctx.scene, ctx.session);
        Column::new(pane, ctx.session, self.layers.len(), lines).tree()
    }

    fn scroll_to(&mut self, panel: Rect, top: i64) {
        let last = self.layers.len().saturating_sub(room(panel)) as i64;
        self.top = top.clamp(0, last) as usize;
    }

    fn draw_tree(&self, list: &mut DrawList, panel: Rect) {
        list.rect(panel, 8.0, theme::PANEL, theme::NONE, LAYER);
        let shown = room(panel);
        let track = Rect::from_xywh(
            panel.min.x,
            panel.min.y + 6.0,
            panel.width(),
            panel.height() - 12.0,
        );
        // Under the docked text editor, which starts a layer above.
        if let Some(thumb) = thumb(track, self.layers.len(), shown, self.top) {
            list.rect(thumb, 1.5, theme::LINE, theme::NONE, LAYER + 1);
        }
        for (i, layer) in self.layers.iter().enumerate().skip(self.top).take(shown) {
            let row = row_rect(panel, i - self.top);
            if layer.edit_target {
                list.rect(row, 4.0, TARGET, theme::NONE, LAYER + 1);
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
                    LAYER + 2,
                );
            } else {
                list.disc(dot, DOT, colour, LAYER + 2);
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
            let mut right = row.max.x - 16.0;
            if let Some(timing) = timing(layer) {
                right -= font::width(&timing, 12.0) + 6.0;
                let at = Vec2::new(right + 14.0, row.min.y + 7.0);
                list.text(at, 12.0, DIM, &timing, LAYER + 2);
            }
            let text = font::fit(&text, right - origin.x, 14.0);
            list.text(origin, 14.0, colour, &text, LAYER + 2);
            if layer.dirty {
                let x = origin.x + font::width(&text, 14.0) + 6.0;
                list.disc(Vec2::new(x, dot.y), 3.0, theme::ACTIVE, LAYER + 2);
            }
        }
    }
}

impl LayerStack {
    /// Follows the edit target: an undo, a mute or a removal can move it
    /// with nobody having asked, which is said.
    fn follow(&mut self, session: &mut Session) {
        if session.live_session.is_some() || !session.outbox.is_empty() {
            return;
        }
        let Some(at) = self.layers.iter().position(|l| l.edit_target) else {
            return;
        };
        session.edit_target = at as u32;
        let now = &self.layers[at];
        let root = self.layers[0].identifier.clone();
        let was = self
            .aimed
            .replace((root.clone(), now.identifier.clone(), now.name.clone()));
        // Another root is another stage, or this one saved under a new name.
        let Some((_, identifier, name)) =
            was.filter(|(under, id, _)| *under == root && *id != now.identifier)
        else {
            return;
        };
        let why = match self.layers.iter().find(|l| l.identifier == identifier) {
            None => " as it's out of the stack",
            Some(layer) if layer.muted => " while it's muted",
            Some(layer) if !layer.active() => " while it's off",
            // It could still take them: somebody chose another.
            Some(_) => return,
        };
        let moved = format!("Edits go to {} now, not {name},{why}", now.name);
        session.said = Some(match session.said.take() {
            Some(said) => format!("{said}. {moved}"),
            None => moved,
        });
    }

    /// Leaves one change to the stack for the scene, to be spoken of once
    /// it has landed.
    fn send(&mut self, session: &mut Session, label: String, command: Command, said: String) {
        self.sent = Some((session.history.undo_depth(), said));
        let commands = vec![command];
        session.commit(Transaction { label, commands }, false);
    }

    /// Says what the last edit did, and closes the form it came from. One
    /// that was refused leaves the form open; the notice says why.
    fn landed(&mut self, session: &mut Session) {
        if !session.outbox.is_empty() {
            return;
        }
        if let Some((depth, said)) = self.sent.take() {
            if session.history.undo_depth() != depth {
                session.said = Some(said);
                self.form = None;
            }
        }
    }

    /// Joins a layer's animation to what the stage shows without it.
    fn append(&mut self, ctx: &mut ToolContext<'_>, index: usize, here: bool) {
        let Some(layer) = self.layers.get(index).cloned() else {
            return;
        };
        let time = here.then_some(ctx.session.time());
        let plan = match ctx.scene.append_plan(index as u32, time) {
            Ok(plan) => plan,
            Err(why) => {
                ctx.session.said = Some(why.reason());
                return;
            }
        };
        let to = edit_target_name(&self.layers).unwrap_or("the edit target");
        let frame = |t: f64| (t * 100.0).round() / 100.0;
        let mut said = format!(
            "Joined {} to {to}: frames {} to {}, {} {}",
            layer.name,
            frame(plan.start),
            frame(plan.end),
            plan.channels,
            if plan.channels == 1 {
                "channel"
            } else {
                "channels"
            },
        );
        if plan.skipped > 0 {
            said.push_str(&format!(
                ". {} left out: their prims are not on the stage",
                plan.skipped
            ));
        }
        match plan.arrays {
            0 => {}
            1 => said.push_str(". 1 array with no keys left out"),
            n => said.push_str(&format!(". {n} arrays with no keys left out")),
        }
        let command = Command::AppendLayer {
            layer: index as u32,
            time,
        };
        self.send(ctx.session, format!("Append {}", layer.name), command, said);
    }

    /// Takes a sublayer out, or moves it past its neighbour.
    fn arrange(&mut self, session: &mut Session, index: usize, edit: SublayerEdit) {
        let Some(layer) = self.layers.get(index).filter(|l| l.parent.is_some()) else {
            return;
        };
        let name = &layer.name;
        let (label, said) = match edit {
            SublayerEdit::Remove => (
                format!("Remove sublayer {name}"),
                format!("Removed {name}; its file stays"),
            ),
            SublayerEdit::Stronger => (
                format!("Make {name} stronger"),
                format!("{name} is one place stronger"),
            ),
            _ => (
                format!("Make {name} weaker"),
                format!("{name} is one place weaker"),
            ),
        };
        let command = Command::Sublayer {
            layer: index as u32,
            edit,
        };
        self.send(session, label, command, said);
    }

    fn submit(&mut self, session: &mut Session) {
        let fps = session.range.fps;
        let depth = session.history.undo_depth();
        if let Some(Submitted::Sent(said)) = self.form.as_mut().map(|f| f.submit(session, fps)) {
            self.sent = Some((depth, said));
        }
    }

    /// A gesture while the form is open: everything on it is its own, and
    /// what is off it goes on to the rest.
    fn form_gesture(&mut self, ctx: &mut ToolContext<'_>, gesture: &Gesture) -> bool {
        let Some(form) = self.form.as_mut() else {
            return false;
        };
        let layout = form.layout(ctx.view.rect, ctx.session);
        match gesture {
            Gesture::Tap { position, .. } => match form.tap(&layout, *position) {
                None => return false,
                Some(Tapped::Taken) => {}
                Some(Tapped::Cancel) => self.form = None,
                Some(Tapped::Next) => self.submit(ctx.session),
            },
            Gesture::DragBegin { point, .. } => {
                self.held = layout.panel.contains(point.position);
                return self.held;
            }
            Gesture::Drag { .. } => return self.held,
            Gesture::DragEnd { .. } => return std::mem::take(&mut self.held),
            Gesture::Scroll { position, .. } | Gesture::Hover { position, .. } => {
                return layout.panel.contains(*position)
            }
            _ => return false,
        }
        true
    }

    /// The marking menu's rings that change the stack.
    fn stack_items(&self) -> Vec<MenuItem> {
        let name = |l: &LayerInfo| font::fit(&l.name, 130.0, 13.0);
        let subs = || {
            self.layers
                .iter()
                .enumerate()
                .filter(|(_, l)| l.parent.is_some())
        };
        let acts = |id: &str, i: usize, acts: &[(&str, &str)]| {
            acts.iter()
                .map(|(act, label)| MenuItem::new(&format!("{id}.{act}.{i}"), label))
                .collect::<Vec<_>>()
        };
        // The layer edits go to is the one the rest are joined to; those
        // that sublayer it already have its keys.
        let mut into = Vec::new();
        let mut up = self.layers.iter().position(|l| l.edit_target);
        while let Some(i) = up {
            into.push(i);
            up = self.layers[i].parent;
        }
        let takes: Vec<MenuItem> = subs()
            .filter(|(i, l)| !l.missing && !into.contains(i))
            .map(|(i, l)| {
                let when = [
                    ("append", "After the last key"),
                    ("append_here", "At this frame"),
                ];
                MenuItem::submenu(
                    &format!("layer_stack.take.{i}"),
                    &name(l),
                    acts("layer_stack", i, &when),
                )
            })
            .collect();
        let arrange: Vec<MenuItem> = subs()
            .map(|(i, l)| {
                let last = !self
                    .layers
                    .iter()
                    .any(|o| o.parent == l.parent && o.place > l.place);
                let mut edits = Vec::new();
                if l.place > 0 {
                    edits.push(("stronger", "Stronger"));
                }
                if !last {
                    edits.push(("weaker", "Weaker"));
                }
                edits.push(("time", "Time offset..."));
                edits.push(("remove", "Remove"));
                MenuItem::submenu(
                    &format!("layer_stack.arrange.{i}"),
                    &name(l),
                    acts("layer_stack", i, &edits),
                )
            })
            .collect();
        let mut items = Vec::new();
        if !takes.is_empty() {
            items.push(MenuItem::submenu("layer_stack.takes", "Append take", takes));
        }
        if let Some((i, l)) = self.layers.iter().enumerate().find(|(_, l)| l.edit_target) {
            items.push(MenuItem::new(
                &format!("layer_stack.add.{i}"),
                &format!("Add sublayer to {}...", name(l)),
            ));
        }
        if !arrange.is_empty() {
            items.push(MenuItem::submenu("layer_stack.arrange", "Arrange", arrange));
        }
        items
    }

    /// Leaves every muted layer for the scene to bring back, and says how
    /// many once none is left. A layer back on can bring sublayers of its
    /// own into the tree, which come in the next round.
    fn unmute_all(&mut self, session: &mut Session) {
        let Some((count, rounds)) = self.unmuting else {
            return;
        };
        let muted: Vec<usize> = (0..self.layers.len())
            .filter(|&i| self.layers[i].muted)
            .collect();
        // Never round for ever on one that stays muted.
        if muted.is_empty() || rounds > 20 {
            self.unmuting = None;
            session.said = Some(match count {
                0 => "No layer is muted".into(),
                1 => "Unmuted 1 layer".into(),
                n => format!("Unmuted {n} layers"),
            });
            return;
        }
        // The last first: what it brings goes in after it, and the ones
        // before keep their places.
        for &index in muted.iter().rev() {
            session.mute_layer(index as u32, false);
        }
        self.unmuting = Some((count + muted.len(), rounds + 1));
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
        let mut items = vec![
            MenuItem::submenu("layer_stack.target", "Edit target", targets),
            MenuItem::submenu("layer_stack.mute", "Mute", mutes),
            MenuItem::new("layer_stack.unmute_all", "Unmute all"),
        ];
        // A live session's edits are its own: the stack stays as it is.
        if session.live_session.is_none() {
            items.extend(self.stack_items());
        }
        vec![MenuItem::submenu("layer_stack", "Layers", items)]
    }

    fn on_command(&mut self, ctx: &mut ToolContext<'_>, command: &str) -> Result<bool> {
        if command == "dismiss" {
            return Ok(self.form.take().is_some());
        }
        let Some(rest) = command.strip_prefix("layer_stack.") else {
            return Ok(false);
        };
        if rest == "unmute_all" {
            if ctx.session.workspace != TREE_WORKSPACE {
                return Ok(false);
            }
            self.refresh(ctx.scene, ctx.session, true);
            self.unmuting = Some((0, 0));
            self.unmute_all(ctx.session);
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
            "mute" => toggle_mute(ctx.session, &self.layers, index),
            "append" => self.append(ctx, index, false),
            "append_here" => self.append(ctx, index, true),
            "stronger" => self.arrange(ctx.session, index, SublayerEdit::Stronger),
            "weaker" => self.arrange(ctx.session, index, SublayerEdit::Weaker),
            "remove" => self.arrange(ctx.session, index, SublayerEdit::Remove),
            "add" => self.form = self.layers.get(index).map(|l| LayerForm::add(index, l)),
            "time" => {
                let layer = self.layers.get(index).filter(|l| l.parent.is_some());
                self.form = layer.map(|l| LayerForm::retime(index, l));
            }
            _ => return Ok(false),
        }
        self.refresh(ctx.scene, ctx.session, true);
        Ok(true)
    }

    fn on_gesture(&mut self, ctx: &mut ToolContext<'_>, gesture: &Gesture) -> Result<bool> {
        if ctx.session.workspace != TREE_WORKSPACE {
            return self.notch_gesture(ctx, gesture);
        }
        if self.form_gesture(ctx, gesture) {
            return Ok(true);
        }
        self.refresh(ctx.scene, ctx.session, true);
        let panel = self.panel(ctx, ctx.view.rect);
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
        match hit(panel, &self.layers, self.top, *position) {
            None => return Ok(false),
            Some(Hit::Panel) => {}
            Some(Hit::Mute(i)) => toggle_mute(ctx.session, &self.layers, i),
            Some(Hit::Row(i)) => {
                if self.layers[i].active() {
                    target(ctx.scene, ctx.session, i)?;
                }
            }
        }
        self.refresh(ctx.scene, ctx.session, true);
        Ok(true)
    }

    fn draw(&mut self, ctx: &mut ToolContext<'_>, viewport: &mut Viewport) -> Result<()> {
        let tree = ctx.session.workspace == TREE_WORKSPACE;
        self.refresh(ctx.scene, ctx.session, tree);
        self.landed(ctx.session);
        self.follow(ctx.session);
        if !tree {
            self.form = None;
        }
        if self.unmuting.is_some() && ctx.session.outbox.is_empty() {
            self.refresh(ctx.scene, ctx.session, true);
            self.unmute_all(ctx.session);
        }
        if tree && !self.layers.is_empty() {
            let panel = self.panel(ctx, viewport.rect);
            // A new edit target is scrolled into view.
            let target = self.layers.iter().position(|l| l.edit_target);
            let mut top = self.top as i64;
            if target != self.shown {
                self.shown = target;
                if let Some(at) = target.map(|at| at as i64) {
                    top = top.clamp(at + 1 - room(panel) as i64, at);
                }
            }
            self.scroll_to(panel, top);
            let mut list = std::mem::take(&mut viewport.editor_overlay);
            self.draw_tree(&mut list, panel);
            viewport.claims.push(panel);
            if let Some(form) = &self.form {
                let layout = form.layout(viewport.rect, ctx.session);
                form.draw(&mut list, &layout);
                viewport.claims.push(layout.panel);
            }
            viewport.editor_overlay = list;
            viewport.notch = None;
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
            if let Some(unsaved) = unsaved(&self.layers, &self.files) {
                rows.push(("unsaved".into(), unsaved));
            }
            // The outliner docked in Rig: Graph begins right under the first
            // row: the title says there what the others would.
            let mut title = "Edits".to_string();
            let under = ctx.session.workspace == "rig.graph"
                && !ctx.session.undocked.contains(Panel::Outliner);
            if under && rows.len() > 1 {
                if rows.iter().any(|(key, _)| key == "unsaved") {
                    title = "Unsaved".into();
                }
                if rows[1].0 == "live" {
                    rows.swap(0, 1);
                }
                rows.truncate(1);
            }
            // A notch at the top right; the view cube goes to its left.
            let hud = Hud {
                title,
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
        viewport.notch = self.notch;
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
        self.landed(ctx.session);
        let Some(form) = self.form.as_mut() else {
            return Ok(false);
        };
        match form.field.apply(input) {
            TextOutcome::Editing => form.note = form.problem(),
            TextOutcome::Submitted(_) => self.submit(ctx.session),
            TextOutcome::Cancelled => self.form = None,
        }
        Ok(true)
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
        let taken = tool
            .on_gesture(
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
            .unwrap();
        // The app lands what a tap leaves.
        ovrig_scene::land_here(scene, session).unwrap();
        taken
    }

    fn in_tree(scene: &NullScene) -> Session {
        let mut session = Session::new(scene.time_range());
        session.workspace = TREE_WORKSPACE;
        session
    }

    fn place(pane: Rect, rows: usize) -> Rect {
        let session = Session::new(NullScene::new().time_range());
        Column::new(pane, &session, rows, 0).tree()
    }

    #[test]
    fn the_tree_the_arcs_and_the_opinions_never_overlap() {
        let session = Session::new(NullScene::new().time_range());
        for (width, height) in [(1600.0, 760.0), (1280.0, 600.0), (900.0, 420.0)] {
            let pane = Rect::from_xywh(0.0, 0.0, width, height);
            for rows in [1, 5, 45] {
                for lines in [0, 3, 22] {
                    let column = Column::new(pane, &session, rows, lines);
                    let (tree, arcs) = (column.tree(), column.arcs());
                    let opinions = column.opinions();
                    let said = format!("{width}x{height}, {rows} layers, {lines} lines");
                    assert!(tree.max.y <= arcs.min.y, "{said}: tree over arcs");
                    assert!(arcs.max.y <= pane.max.y, "{said}");
                    assert!(
                        opinions.min.x >= tree.max.x.max(arcs.max.x)
                            || opinions.min.y >= tree.max.y && opinions.max.y <= arcs.min.y,
                        "{said}: opinions over the others"
                    );
                    let outliner = crate::outliner::panel_rect(pane);
                    assert!(opinions.max.x <= outliner.min.x, "{said}: outliner");
                }
            }
        }
    }

    #[test]
    fn a_tree_with_more_layers_than_room_scrolls() {
        let layers = vec![LayerInfo::default(); 40];
        let mut tool = LayerStack {
            layers: layers.clone(),
            ..LayerStack::default()
        };
        let panel = place(Rect::from_xywh(0.0, 0.0, 1600.0, 700.0), 40);
        let last = row_rect(panel, room(panel) - 1);
        assert!(last.max.y <= panel.max.y);
        tool.scroll_to(panel, 100);
        assert_eq!(tool.top + room(panel), 40);
        let at = Vec2::new(last.max.x - 20.0, last.min.y + 4.0);
        assert_eq!(hit(panel, &layers, tool.top, at), Some(Hit::Row(39)));
        tool.scroll_to(panel, -3);
        assert_eq!(tool.top, 0);
    }

    fn row_point(pane: Rect, layers: &[LayerInfo], index: usize, on_dot: bool) -> Vec2 {
        let row = row_rect(place(pane, layers.len()), index);
        if on_dot {
            dot_center(row, &layers[index])
        } else {
            Vec2::new(row.max.x - 20.0, row.min.y + ROW * 0.5)
        }
    }

    #[test]
    fn the_tree_draws_in_the_layer_workspace_and_claims_its_panel() {
        let mut scene = NullScene::new();
        let mut session = in_tree(&scene);
        let mut tool = tool();
        let (viewport, pane) = run(&mut tool, &mut scene, &mut session);
        assert_eq!(viewport.claims, vec![place(pane, 5)]);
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
        assert!(session.text_open.is_none(), "one tap opens nothing");
        assert!(tap(&mut tool, &mut scene, &mut session, pane, inside));
        let open = session.text_open.take().expect("two taps open the layer");
        assert_eq!(open.spec, "", "nothing is selected");
        assert!(open.layer.ends_with("shot.usda"), "{}", open.layer);
        // Off the notch the taps are the viewport's.
        let off = Vec2::new(notch.min.x - 50.0, notch.max.y + 50.0);
        assert!(!tap(&mut tool, &mut scene, &mut session, pane, off));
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
    fn an_edit_target_that_moved_by_itself_is_named_but_not_for_another_root() {
        let mut scene = NullScene::new();
        let mut session = in_tree(&scene);
        let mut stack = LayerStack::default();
        let aim = |stack: &mut LayerStack, at: usize| {
            for (i, layer) in stack.layers.iter_mut().enumerate() {
                layer.edit_target = i == at;
            }
        };
        stack.layers = scene.layer_tree();
        aim(&mut stack, 1);
        stack.follow(&mut session);
        assert_eq!(session.said, None);

        // The layer edits went to left the stack.
        stack.layers.remove(1);
        aim(&mut stack, 0);
        stack.follow(&mut session);
        let said = session.said.take().unwrap();
        assert!(
            said.starts_with("Edits go to shot.usda now, not anim.usda"),
            "{said}"
        );

        // Save as and Open put another root there, and say so themselves.
        stack.layers[0].identifier = "/shots/take2.usda".into();
        stack.layers[0].name = "take2.usda".into();
        session.said = Some("Saved as take2.usda".into());
        stack.follow(&mut session);
        assert_eq!(session.said.as_deref(), Some("Saved as take2.usda"));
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
        let dir = std::env::temp_dir().join(format!("ovrig_edits_hud_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        scene.keep_files(&dir).unwrap();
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
            let hud = &viewport.huds[0];
            let titled = hud.title != "Edits";
            let title = titled.then(|| ("title".to_string(), hud.title.clone()));
            title
                .into_iter()
                .chain(hud.rows.clone())
                .collect::<Vec<_>>()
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
        // Over the outliner of Rig: Graph there is room for one row.
        session.workspace = "rig.graph";
        assert_eq!(
            rows(&mut scene, &mut session)[0],
            ("title".to_string(), "Unsaved".to_string())
        );
        assert_eq!(rows(&mut scene, &mut session).len(), 2);
        session.workspace = "rig.rig";
        // The File menu's save counts on the session; the mark goes.
        let files: Vec<String> = scene.file_layers().into_iter().map(|l| l.path).collect();
        scene.save_layers(&files).unwrap();
        session.saves += 1;
        assert_eq!(rows(&mut scene, &mut session).len(), 1);
        let _ = std::fs::remove_dir_all(&dir);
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
    fn the_append_ring_offers_every_layer_but_the_one_edits_go_to() {
        let mut scene = NullScene::new();
        let mut session = in_tree(&scene);
        let mut tool = tool();
        run(&mut tool, &mut scene, &mut session);
        let takes = |tool: &dyn Tool, session: &Session| -> Vec<String> {
            let menu = tool.menu_items(session);
            let ring = menu[0].children.iter().find(|i| i.label == "Append take");
            ring.expect("the ring is there")
                .children
                .iter()
                .map(|i| i.label.clone())
                .collect()
        };
        assert_eq!(
            takes(tool.as_ref(), &session),
            ["anim.usda", "rig.usda", "rig_face.usda", "model.usda"]
        );
        let mut ctx = ToolContext {
            session: &mut session,
            scene: &mut scene,
            view: &Default::default(),
        };
        assert!(tool.on_command(&mut ctx, "layer_stack.target.1").unwrap());
        ovrig_scene::land_here(&mut scene, &mut session).unwrap();
        run(&mut tool, &mut scene, &mut session);
        assert_eq!(
            takes(tool.as_ref(), &session),
            ["rig.usda", "rig_face.usda", "model.usda"]
        );
        // Nor one that sublayers it: rig.usda has the face layer's keys.
        let mut ctx = ToolContext {
            session: &mut session,
            scene: &mut scene,
            view: &Default::default(),
        };
        assert!(tool.on_command(&mut ctx, "layer_stack.target.3").unwrap());
        ovrig_scene::land_here(&mut scene, &mut session).unwrap();
        run(&mut tool, &mut scene, &mut session);
        assert_eq!(takes(tool.as_ref(), &session), ["anim.usda", "model.usda"]);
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
        ovrig_scene::land_here(&mut scene, &mut session).unwrap();
        let layers = scene.layer_tree();
        assert!(layers[1].edit_target && layers[4].muted);

        // Unmute all brings every one back, whatever it was muted under.
        let mut ctx = ToolContext {
            session: &mut session,
            scene: &mut scene,
            view: &Default::default(),
        };
        assert!(tool.on_command(&mut ctx, "layer_stack.mute.2").unwrap());
        ovrig_scene::land_here(ctx.scene, ctx.session).unwrap();
        assert!(tool.on_command(&mut ctx, "layer_stack.unmute_all").unwrap());
        assert_eq!(session.said, None, "said once they are back");
        for _ in 0..3 {
            ovrig_scene::land_here(&mut scene, &mut session).unwrap();
            run(&mut tool, &mut scene, &mut session);
        }
        assert_eq!(session.said.take().as_deref(), Some("Unmuted 2 layers"));
        assert!(scene.layer_tree().iter().all(|l| l.active()));
        let mut ctx = ToolContext {
            session: &mut session,
            scene: &mut scene,
            view: &Default::default(),
        };
        tool.on_command(&mut ctx, "layer_stack.unmute_all").unwrap();
        assert_eq!(session.said.take().as_deref(), Some("No layer is muted"));

        session.workspace = "animate";
        assert!(tool.menu_items(&session).is_empty());
    }
}
