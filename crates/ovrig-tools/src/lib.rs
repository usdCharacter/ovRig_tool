//! Tools: one module per tool retired from the usdview plugins.
//!
//! Every tool implements [`Tool`]. A tool receives gestures and menu
//! commands through a [`ToolContext`], edits the scene only through
//! transactions, and draws only overlay primitives (HUDs, handles, editor
//! overlays) into the viewport. The [`catalogue`] is the parity map in code:
//! `docs/parity.md` lists the same tools, and the workspace registry checks
//! that every workspace's tools exist here.

use ovrig_core::{Panel, Session};
use ovrig_input::{Gesture, KeyChord, TextInput};
use ovrig_overlay::{MarkingMenu, MenuContent, MenuItem, MenuRow, TextField};
use ovrig_scene::Scene;
use ovrig_types::{Rect, Result, Vec2};
use ovrig_viewport::{ViewState, Viewport};

pub mod ahead;
pub mod anim_layers;
pub mod assistant;
pub mod avar;
pub mod composition_arcs;
pub mod control_wires;
pub mod deformer_toggles;
pub mod exec_stack;
pub mod file;
pub mod gizmo;
pub mod graph_editor;
pub mod ikfk;
pub mod key_shift;
mod lasso;
pub mod layer_opinions;
pub mod layer_stack;
mod mesh_in_hand;
mod mesh_loops;
mod mesh_marks;
pub mod munge;
pub mod noodles;
pub mod onion_skin;
pub mod operators;
pub mod outliner;
pub mod picker;
pub mod playblast;
pub mod preferences;
pub mod profiler;
pub mod remembered;
pub mod shape_editor;
pub mod space_switch;
pub mod studio;
pub mod subsets;
pub mod touch_pose;
pub mod weights;

/// A tool's catalogue entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ToolInfo {
    /// Stable id, used by workspaces and menu commands (`<id>.<command>`).
    pub id: &'static str,
    /// Display name.
    pub name: &'static str,
    /// Workspaces that carry the tool.
    pub workspaces: &'static [&'static str],
    /// Where it shows up in the viewport or timeline.
    pub surface: &'static str,
    /// The milestone that brings its full behaviour (docs/architecture.md).
    pub milestone: u8,
    /// The usdview modules it replaces.
    pub replaces: &'static str,
}

/// What a tool works with during one call.
pub struct ToolContext<'a> {
    /// Time, selection, edit target, indexed space, undo labels.
    pub session: &'a mut Session,
    /// The scene; edits go through `Scene::apply`.
    pub scene: &'a mut dyn Scene,
    /// The camera, pane and pose on screen, for turning pointer positions
    /// into world space.
    pub view: &'a ViewState,
}

/// What a brush changes of the mesh in hand ([`Tool::brushes`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Brushed {
    /// How a mover's joints or its own weight share the points.
    Weights,
    /// The points themselves, or a shape's.
    Points,
}

/// A tool.
pub trait Tool {
    /// Catalogue entry.
    fn info(&self) -> &ToolInfo;

    /// Items the tool adds to the marking menu, given the selection.
    fn menu_items(&self, _session: &Session) -> Vec<MenuItem> {
        Vec::new()
    }

    /// Rows the tool adds to the list under the marking menu, given the
    /// selection: what the menu is about and what applies to it. They
    /// dispatch as menu items do.
    fn menu_rows(&self, _session: &Session) -> Vec<MenuRow> {
        Vec::new()
    }

    /// The marking menu is about to open, or to be read again after a
    /// setting changed: the tool reads from the scene what its items and
    /// rows say about the selection, which is what the menu was aimed at.
    fn menu_opening(&mut self, _ctx: &mut ToolContext<'_>) {}

    /// The tool has been kept while another stage took the place of its own:
    /// it lets go of everything that was that stage's.
    fn stage_opened(&mut self) {}

    /// Whether a gesture begins work on what is still being made ready away
    /// from the thread that draws. It is given again a frame later, with all
    /// that came after it, until this says no: nothing waits on that thread,
    /// and nothing the hand did is lost.
    fn not_yet(&mut self, _ctx: &mut ToolContext<'_>, _gesture: &Gesture) -> bool {
        false
    }

    /// Whether the gesture just given to the tool begins work that turned out
    /// not to be ready after all ([`Tool::not_yet`] is asked first, and the
    /// answer can change by the time the work begins): nothing was done, and
    /// it is given again as if that had said so. Tells it once.
    fn put_off(&mut self) -> bool {
        false
    }

    /// Whether a command of the tool's asks for what is still being read away
    /// from the thread that draws. It is given again a frame later, before
    /// anything done after it, until this says no.
    fn not_now(&mut self, _ctx: &mut ToolContext<'_>, _command: &str) -> bool {
        false
    }

    /// The workspace has been left for one without this tool, so nothing the
    /// tool holds ahead of the stage may stay: no drag, stroke or preview.
    /// Asked once a frame until it returns that nothing is left; an edit on
    /// its way to the stage can keep something up until it is there.
    fn put_away(&mut self, ctx: &mut ToolContext<'_>) -> Result<bool> {
        self.on_gesture(ctx, &Gesture::Cancel)?;
        Ok(true)
    }

    /// The tool's own wheel for a menu asked for here, in place of the
    /// workspace's: that of the brush it has in hand, on what the brush
    /// works on.
    fn menu_instead(
        &mut self,
        _ctx: &mut ToolContext<'_>,
        _position: Vec2,
        _device: ovrig_types::PointerDevice,
    ) -> Option<MarkingMenu> {
        None
    }

    /// What the tool's own wheel, which is open, now says: a setting on it
    /// was chosen.
    fn menu_again(&self) -> Option<MenuContent> {
        None
    }

    /// A marking-menu command addressed to this tool. Returns true when the
    /// tool handled it.
    fn on_command(&mut self, _ctx: &mut ToolContext<'_>, _command: &str) -> Result<bool> {
        Ok(false)
    }

    /// A gesture the viewport did not consume. Returns true when consumed.
    fn on_gesture(&mut self, _ctx: &mut ToolContext<'_>, _gesture: &Gesture) -> Result<bool> {
        Ok(false)
    }

    /// Whether a finger, the pen or a button that comes down here is the
    /// tool's own from the first: a button of its panel that is held, say.
    /// The tool is then sent [`Gesture::Press`], [`Gesture::Carry`] as it
    /// moves and, whatever comes between, [`Gesture::Release`], at once and
    /// while a commit has the scene too, so none may need it. Not [`Tool::grabs`], which is asked only as a
    /// drag begins and leaves a finger free to pinch.
    fn claims_press(
        &mut self,
        _ctx: &mut ToolContext<'_>,
        _position: Vec2,
        _device: ovrig_types::PointerDevice,
    ) -> bool {
        false
    }

    /// Whether a hand that comes down here draws from the first, with no way
    /// to go before it is a drag: a brush is in hand, on what it works on,
    /// and a tap would leave a dab too. Asked while a commit has the scene too, so it may not need it.
    fn draws_at(&mut self, _ctx: &mut ToolContext<'_>, _begins: &Gesture) -> bool {
        false
    }

    /// Whether the tool has a stroke under way that a second finger takes
    /// back when it comes within a quarter second of the drag's beginning:
    /// the tool is sent [`Gesture::Cancel`] in place of
    /// [`Gesture::DragEnd`]. For a brush, whose first dabs a hand about to
    /// pinch makes by mistake. Only a finger's stroke ends so.
    fn takes_back(&self) -> bool {
        false
    }

    /// Whose brush stroke is under way, the hand still down. The tool then
    /// takes the drags other hands begin and does nothing with them, so it is
    /// not sent [`Gesture::Cancel`] when the platform takes one of those away.
    fn strokes(&self) -> Option<ovrig_types::PointerDevice> {
        None
    }

    /// What the tool has a mesh in hand for its brushes to change, so that
    /// another stroke is likely at any moment. Work nobody asked for, which
    /// the stroke's commit would wait for, is then left.
    fn brushes(&self) -> Option<Brushed> {
        None
    }

    /// Something is about to happen that has to come after what a hand has
    /// let go of: an undo, a command. A tool that is still at work on such a
    /// thing over the frames finishes it now.
    fn settle(&mut self, _ctx: &mut ToolContext<'_>) -> Result<()> {
        Ok(())
    }

    /// Whether the tool takes this tap or beginning of a drag, and what
    /// comes of it, with nothing asked of the scene. The app then gives it
    /// the gesture while a commit has the scene, and holds every other
    /// until it is back.
    fn goes_on(&mut self, _ctx: &mut ToolContext<'_>, _gesture: &Gesture) -> bool {
        false
    }

    /// Whether a drag begun at `position` would take one of the tool's own
    /// manipulator handles. The host asks every tool before it routes the
    /// drag and puts the answer in `Session::over_handle`, so a tool
    /// earlier in the order can leave what it draws under a handle alone.
    fn grabs(&mut self, _ctx: &mut ToolContext<'_>, _position: ovrig_types::Vec2) -> bool {
        false
    }

    /// Draws HUDs and overlays for this frame.
    fn draw(&mut self, _ctx: &mut ToolContext<'_>, _viewport: &mut Viewport) -> Result<()> {
        Ok(())
    }

    /// Whether the tool has a text field open. While one does, the keyboard
    /// and any input method go to [`Tool::on_text`] instead of the hotkeys.
    fn wants_text(&self) -> bool {
        false
    }

    /// An edit to the tool's open text field. Returns true when handled.
    fn on_text(&mut self, _ctx: &mut ToolContext<'_>, _input: &TextInput) -> Result<bool> {
        Ok(false)
    }

    /// The text fields the tool drew last, in the viewport or in the window
    /// `window` of a panel of its own, each with whether it has the keyboard.
    /// The app edits them by pointer: a press places the caret, a drag
    /// selects, the X clears. One that is on show without the keyboard is
    /// listed for its X, and is opened by [`Tool::focus_field`].
    fn text_fields(&self, _window: Option<Panel>) -> Vec<(&TextField, bool)> {
        Vec::new()
    }

    /// Gives the keyboard to a field that is on show without it, by its
    /// place among [`Tool::text_fields`].
    fn focus_field(&mut self, _window: Option<Panel>, _field: usize) {}

    /// Whether the tool has an editor focused that takes every key: the
    /// arrows, Ctrl chords and the rest go to [`Tool::on_key`] and no
    /// hotkey runs, and what the keyboard types goes to [`Tool::on_text`].
    fn wants_keys(&self) -> bool {
        false
    }

    /// A key press for the tool's focused editor. Keys that type a
    /// character do not come here.
    fn on_key(&mut self, _ctx: &mut ToolContext<'_>, _chord: &KeyChord) -> Result<()> {
        Ok(())
    }

    /// A tap or a drag began at `position` in the pane. A tool whose
    /// focused editor is not under it gives the keyboard up: the viewport
    /// takes a tap on the scene before any tool is offered it.
    fn blur(&mut self, _pane: ovrig_types::Rect, _position: ovrig_types::Vec2) {}

    /// Whether the tool has a panel open in front of the scene and of the
    /// other tools' panels. Such a tool is offered every gesture before
    /// the others, after a modal one, and takes those on its panel.
    fn front(&self) -> bool {
        false
    }

    /// Whether the tool has a panel open that everything else waits
    /// behind. Such a tool is offered every gesture before the others, and
    /// Escape goes to it as the command `dismiss`.
    fn modal(&self) -> bool {
        false
    }

    /// Where on screen something on the tool's panel is, by a name the
    /// tool gives it (`row:shot.usda`), for a `--script` to tap there. The
    /// tool may scroll it into view first.
    fn target(&mut self, _pane: ovrig_types::Rect, _what: &str) -> Option<ovrig_types::Vec2> {
        None
    }

    /// One line on the tool's state, in `key=value` words, for `--script`
    /// checks to read. `None` when the tool has nothing to say.
    fn describe(&self) -> Option<String> {
        None
    }

    // A panel in a window of its own ([`ovrig_core::Undocked`]). The calls
    // below are that window's: `ctx.view.rect` is its client area, from
    // (0, 0), which the panel fills, and nothing else in the view is
    // meaningful. While a panel is in its window the tool neither draws it
    // in the viewport nor claims room there, and leaves the viewport's
    // gestures and keys alone.

    /// The panels the tool can put in windows of their own.
    fn windows(&self) -> &'static [Panel] {
        &[]
    }

    /// Whether `panel`'s window has anything to show: the panel is open.
    /// Its window hides while it does not.
    fn window_shown(&self, _session: &Session, _panel: Panel) -> bool {
        false
    }

    /// Draws `panel` over the whole of its window.
    fn draw_window(
        &mut self,
        _ctx: &mut ToolContext<'_>,
        _panel: Panel,
        _list: &mut ovrig_types::draw::DrawList,
    ) -> Result<()> {
        Ok(())
    }

    /// A gesture in `panel`'s window. Returns true when consumed.
    fn window_gesture(
        &mut self,
        _ctx: &mut ToolContext<'_>,
        _panel: Panel,
        _gesture: &Gesture,
    ) -> Result<bool> {
        Ok(false)
    }

    /// Whether `panel`'s window takes every key, as a focused editor does.
    fn window_keys(&self, _panel: Panel) -> bool {
        false
    }

    /// Whether `panel`'s window has a text field open, which takes what
    /// the keyboard types.
    fn window_wants_text(&self, _panel: Panel) -> bool {
        false
    }

    /// A key pressed in `panel`'s window. Returns whether the panel took
    /// it; one it leaves is the main window's hotkey.
    fn window_key(
        &mut self,
        _ctx: &mut ToolContext<'_>,
        _panel: Panel,
        _chord: &KeyChord,
    ) -> Result<bool> {
        Ok(false)
    }

    /// What the keyboard typed in `panel`'s window. Returns whether taken.
    fn window_text(
        &mut self,
        _ctx: &mut ToolContext<'_>,
        _panel: Panel,
        _input: &TextInput,
    ) -> Result<bool> {
        Ok(false)
    }

    /// `panel`'s window got or lost the keyboard.
    fn window_focus(&mut self, _panel: Panel, _focused: bool) {}

    /// Where something on `panel` is in its window, as [`Tool::target`].
    fn window_target(&mut self, _panel: Panel, _rect: Rect, _what: &str) -> Option<Vec2> {
        None
    }
}

/// A tool whose behaviour has not landed yet: it carries its catalogue
/// entry and does nothing else.
pub struct Planned(pub ToolInfo);

impl Tool for Planned {
    fn info(&self) -> &ToolInfo {
        &self.0
    }
}

/// Every tool, in routing order: gestures go to the first tool that takes
/// them, so the graph editor and the node graph, which cover the viewport
/// while they are open, come first, then the property editor, whose panel
/// is in front of the rest and which draws on a mesh whose points are open,
/// then Shape Studio, which has the whole skin while a brush is in hand,
/// then the picker, the avar HUD and the layer stack,
/// whose panels sit over the scene, then the motion trails, whose dots
/// are small things in front of the character, then the control wires,
/// which take taps on a wire, then touch posing, which takes taps on
/// the character and watches drags start, then the lists a drag scrolls
/// (the shape editor's, the exec stack's, the deformers', the profiler's
/// and the outliner's), then the gizmo, which turns any other drag into a marquee
/// and so has to come after every panel a drag can start on. The list under
/// the marking menu reads in the same order: the tools that apply to a
/// mesh, then its operators.
pub fn catalogue() -> Vec<Box<dyn Tool>> {
    vec![
        graph_editor::tool(),
        noodles::tool(),
        munge::tool(),
        studio::tool(),
        picker::tool(),
        avar::tool(),
        anim_layers::tool(),
        onion_skin::tool(),
        control_wires::tool(),
        touch_pose::tool(),
        weights::tool(),
        subsets::tool(),
        shape_editor::tool(),
        exec_stack::tool(),
        deformer_toggles::tool(),
        operators::tool(),
        profiler::tool(),
        outliner::tool(),
        gizmo::tool(),
        playblast::tool(),
        ikfk::tool(),
        space_switch::tool(),
        layer_stack::tool(),
        layer_opinions::tool(),
        composition_arcs::tool(),
        preferences::tool(),
        file::tool(),
        assistant::tool(),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn a_list_a_drag_scrolls_is_offered_the_drag_before_the_gizmo() {
        // The gizmo takes every drag it is offered, as a marquee.
        let order: Vec<&str> = catalogue().iter().map(|t| t.info().id).collect();
        let at = |id: &str| order.iter().position(|o| *o == id).unwrap();
        for list in [
            "shape_editor",
            "exec_stack",
            "deformer_toggles",
            "profiler",
            "outliner",
        ] {
            assert!(at(list) < at("gizmo"), "{list} comes before the gizmo");
        }
    }

    #[test]
    fn the_hover_picker_takes_a_press_before_any_marquee() {
        // A press on a picker button, tab handle or opacity knob is the
        // picker's: the gizmo and TouchPose would start a marquee with it.
        let order: Vec<&str> = catalogue().iter().map(|t| t.info().id).collect();
        let at = |id: &str| order.iter().position(|o| *o == id).unwrap();
        assert!(at("picker") < at("gizmo"));
        assert!(at("picker") < at("touch_pose"));
    }

    #[test]
    fn catalogue_ids_are_unique_and_every_tool_has_a_workspace() {
        let tools = catalogue();
        let ids: HashSet<_> = tools.iter().map(|t| t.info().id).collect();
        assert_eq!(ids.len(), tools.len());
        for tool in &tools {
            assert!(
                !tool.info().workspaces.is_empty(),
                "{} has no workspace",
                tool.info().id
            );
            assert!(
                !tool.info().replaces.is_empty(),
                "{} replaces nothing",
                tool.info().id
            );
        }
    }

    #[test]
    fn the_four_retired_plugins_are_covered() {
        let replaced: String = catalogue()
            .iter()
            .map(|t| t.info().replaces)
            .collect::<Vec<_>>()
            .join(", ");
        for module in [
            "gizmoModel",
            "touchPoseModel",
            "shapeEditorModel",
            "usdNoodles",
        ] {
            assert!(replaced.contains(module), "nothing replaces {module}");
        }
    }
}
