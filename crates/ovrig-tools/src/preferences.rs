//! Preferences.
//!
//! What a finger and the pencil do ([`ovrig_core::touch`]), for a tablet,
//! which has no mouse buttons and no keys. A panel in the middle of the
//! viewport lists each gesture with what it does now; a tap on one opens a
//! wheel of what it can do instead. A choice is in force at once and is kept
//! for the next run. The File ring opens the panel, as does Ctrl+comma.
//!
//! Replaces: preferences.

use crate::{Tool, ToolContext, ToolInfo};
use ovrig_core::touch::{Setting, TouchSettings};
use ovrig_core::Session;
use ovrig_input::Gesture;
use ovrig_overlay::{close, layers, theme, Closer, Icon, MarkingMenu, MenuItem};
use ovrig_types::draw::DrawList;
use ovrig_types::{font, PointerDevice, Rect, Result, Rgba, Vec2};
use ovrig_viewport::Viewport;

/// The tool's catalogue entry.
pub const INFO: ToolInfo = ToolInfo {
    id: "preferences",
    name: "Preferences",
    workspaces: &["animate", "rig.prim_layer", "rig.rig", "rig.graph"],
    surface: "What each touch and pencil gesture does, in a panel over the viewport",
    milestone: 4,
    replaces: "preferences",
};

/// The tool.
pub fn tool() -> Box<dyn Tool> {
    Box::new(Preferences::default())
}

/// The height of a row: a fingertip.
const ROW: f32 = 44.0;
const HEAD: f32 = 48.0;
const WIDTH: f32 = 460.0;
const PAD: f32 = 8.0;
const LAYER: u32 = layers::EDITOR + 4;
const DIM: Rgba = Rgba::new(0.6, 0.61, 0.65, 1.0);
const UNDER: Rgba = Rgba::new(1.0, 1.0, 1.0, 0.07);

/// The panel.
#[derive(Debug, Default)]
pub struct Preferences {
    shown: bool,
    hover: Option<usize>,
    /// The setting whose wheel is to open, and where.
    asked: Option<(Setting, Vec2)>,
}

/// The panel in `pane`: the settings, and a last row that puts them back.
fn panel(pane: Rect) -> Rect {
    let height = HEAD + ROW * (Setting::ALL.len() + 1) as f32 + PAD;
    let width = WIDTH.min(pane.width() - 2.0 * PAD);
    let x = pane.min.x + (pane.width() - width) * 0.5;
    let y = pane.min.y + ((pane.height() - height) * 0.5).max(0.0);
    Rect::from_xywh(x, y, width, height)
}

fn row(pane: Rect, index: usize) -> Rect {
    let panel = panel(pane);
    let y = panel.min.y + HEAD + ROW * index as f32;
    Rect::from_xywh(panel.min.x + PAD, y, panel.width() - 2.0 * PAD, ROW)
}

fn row_at(pane: Rect, at: Vec2) -> Option<usize> {
    (0..=Setting::ALL.len()).find(|i| row(pane, *i).contains(at))
}

/// The wheel of what `setting` can be, open for a hand that has let go.
fn wheel(setting: Setting, touch: &TouchSettings, at: Vec2, pane: Rect) -> MarkingMenu {
    let now = touch.get(setting);
    let choices = setting.choices().iter().map(|(id, label)| {
        let command = format!("preferences.set.{}.{id}", setting.id());
        let icon = match *id {
            "undo" => Icon::Undo,
            "nothing" => Icon::Cross,
            "camera" | "orbit" => Icon::Rotate,
            "add" => Icon::Plus,
            "menu" => Icon::More,
            _ => Icon::for_command(id),
        };
        let item = MenuItem::new(&command, label);
        item.with_icon(icon).chosen(*id == now)
    });
    let mut menu = MarkingMenu::open(choices.collect(), at);
    menu.title = setting.label().to_string();
    menu.bounds = Some(pane);
    menu.settle();
    menu.handle(&Gesture::MenuRelease { position: at });
    menu
}

impl Preferences {
    fn draw_panel(&self, list: &mut DrawList, pane: Rect, touch: &TouchSettings) {
        let panel = panel(pane);
        list.glass_rect(panel, 14.0, &theme::GLASS_PANE, LAYER);
        let title = Vec2::new(panel.min.x + PAD + 12.0, panel.min.y + 16.0);
        let room = panel.width() - 2.0 * PAD - 12.0 - close::ROOM;
        let name = font::fit("Touch and pencil", room, 15.0);
        list.text(title, 15.0, theme::ACTIVE, &name, LAYER + 2);
        for index in 0..=Setting::ALL.len() {
            let at = row(pane, index);
            if self.hover == Some(index) {
                list.rect(at, 8.0, UNDER, theme::NONE, LAYER + 1);
            }
            let y = at.min.y + ROW * 0.5 - 8.0;
            let left = Vec2::new(at.min.x + 12.0, y);
            let Some(setting) = Setting::ALL.get(index) else {
                list.text(left, 13.0, DIM, "Reset to defaults", LAYER + 2);
                continue;
            };
            let rule = Rect::from_xywh(at.min.x + 12.0, at.max.y, at.width() - 24.0, 1.0);
            list.rect(rule, 0.0, UNDER, theme::NONE, LAYER + 1);
            let end = at.max.x - 26.0;
            let value = font::fit(touch.label(*setting), at.width() * 0.45, 13.0);
            let x = end - font::width(&value, 13.0);
            list.text(Vec2::new(x, y), 13.0, theme::ACTIVE, &value, LAYER + 2);
            let label = font::fit(setting.label(), x - left.x - 12.0, 13.0);
            list.text(left, 13.0, theme::TEXT, &label, LAYER + 2);
            let mid = Vec2::new(end + 12.0, at.min.y + ROW * 0.5);
            let arrow = [
                Vec2::new(mid.x - 2.0, mid.y - 4.0),
                Vec2::new(mid.x + 2.5, mid.y),
                Vec2::new(mid.x - 2.0, mid.y + 4.0),
            ];
            list.polyline(&arrow, 1.6, DIM, LAYER + 2);
        }
    }
}

impl Tool for Preferences {
    fn info(&self) -> &ToolInfo {
        &INFO
    }

    fn on_command(&mut self, ctx: &mut ToolContext<'_>, command: &str) -> Result<bool> {
        let Some(rest) = command.strip_prefix("preferences.") else {
            return Ok(false);
        };
        let touch = &mut ctx.session.touch;
        match rest {
            "toggle" => self.shown = !self.shown,
            // Whether a tap adds, for a hand with no Shift to hold.
            "add" => {
                let adds = touch.get(Setting::Select) == "add";
                touch.set("select", if adds { "only" } else { "add" });
            }
            "reset" => *touch = TouchSettings::default(),
            _ => {
                let set = rest.strip_prefix("set.").and_then(|s| s.split_once('.'));
                return Ok(set.is_some_and(|(setting, choice)| touch.set(setting, choice)));
            }
        }
        Ok(true)
    }

    fn on_gesture(&mut self, ctx: &mut ToolContext<'_>, gesture: &Gesture) -> Result<bool> {
        if !self.shown {
            return Ok(false);
        }
        let pane = ctx.view.rect;
        let on = |at: Vec2| panel(pane).contains(at);
        match gesture {
            Gesture::Hover { device, position } => {
                // A finger that has gone is over nothing.
                self.hover = row_at(pane, *position).filter(|_| *device != PointerDevice::Touch);
                Ok(on(*position))
            }
            Gesture::Tap { position, .. } => {
                match row_at(pane, *position) {
                    Some(index) => match Setting::ALL.get(index) {
                        Some(setting) => self.asked = Some((*setting, *position)),
                        None => ctx.session.touch = TouchSettings::default(),
                    },
                    None => return Ok(on(*position)),
                }
                Ok(true)
            }
            Gesture::DragBegin { point, .. } => Ok(on(point.position)),
            _ => Ok(false),
        }
    }

    fn front(&self) -> bool {
        self.shown
    }

    fn draw(&mut self, ctx: &mut ToolContext<'_>, viewport: &mut Viewport) -> Result<()> {
        if !self.shown {
            return Ok(());
        }
        let (pane, touch) = (ctx.view.rect, ctx.session.touch);
        self.draw_panel(&mut viewport.editor_overlay, pane, &touch);
        let panel = panel(pane);
        viewport.claims.push(panel);
        let x = Closer::new(panel, HEAD, "preferences.toggle", LAYER + 4);
        viewport.closers.push(x);
        if let Some((setting, at)) = self.asked.take() {
            viewport.open_menu(wheel(setting, &touch, at, pane));
        }
        Ok(())
    }

    /// `row:tap_two`, and `row:reset`.
    fn target(&mut self, pane: Rect, what: &str) -> Option<Vec2> {
        let id = what.strip_prefix("row:").filter(|_| self.shown)?;
        let at = Setting::ALL.iter().position(|s| s.id() == id);
        let index = at.or((id == "reset").then_some(Setting::ALL.len()))?;
        let r = row(pane, index);
        Some(Vec2::new(
            (r.min.x + r.max.x) * 0.5,
            (r.min.y + r.max.y) * 0.5,
        ))
    }
}

/// Whether a hand with no Shift to hold adds to the selection: a finger's or
/// the pencil's, when it is set to.
pub fn adds(session: &Session, device: PointerDevice) -> bool {
    device != PointerDevice::Mouse && session.touch.get(Setting::Select) == "add"
}

#[cfg(test)]
mod tests {
    use super::*;
    use ovrig_render::NullRenderer;
    use ovrig_scene::{NullScene, Scene};
    use ovrig_viewport::ViewState;

    #[test]
    fn a_row_opens_a_wheel_and_a_wedge_of_it_sets_the_gesture() {
        let mut scene = NullScene::new();
        let mut session = Session::new(scene.time_range());
        let pane = Rect::from_xywh(0.0, 0.0, 1000.0, 700.0);
        let view = ViewState {
            rect: pane,
            ..ViewState::default()
        };
        let mut viewport = Viewport::new(Box::new(NullRenderer::new(1000, 700)), 1000, 700);
        let mut tool = Preferences::default();
        let mut ctx = ToolContext {
            session: &mut session,
            scene: &mut scene,
            view: &view,
        };
        assert!(tool.target(pane, "row:tap_two").is_none());
        assert!(tool.on_command(&mut ctx, "preferences.toggle").unwrap());
        for setting in Setting::ALL {
            let position = tool.target(pane, &format!("row:{}", setting.id())).unwrap();
            let tap = Gesture::Tap {
                device: PointerDevice::Touch,
                position,
                modifiers: Default::default(),
            };
            assert!(tool.on_gesture(&mut ctx, &tap).unwrap());
            tool.draw(&mut ctx, &mut viewport).unwrap();
            let menu = viewport.describe_menu();
            let name = setting.label().replace(' ', "_");
            assert!(
                menu.starts_with(&format!("open title={name} pinned=true")),
                "{menu}"
            );
            for (id, _) in setting.choices() {
                let command = format!("preferences.set.{}.{id}", setting.id());
                assert!(tool.on_command(&mut ctx, &command).unwrap());
                assert_eq!(ctx.session.touch.get(setting), *id);
            }
        }
        assert!(!tool
            .on_command(&mut ctx, "preferences.set.hold.fly")
            .unwrap());
        assert!(tool.on_command(&mut ctx, "preferences.reset").unwrap());
        assert_eq!(ctx.session.touch, TouchSettings::default());
        assert!(tool.on_command(&mut ctx, "preferences.add").unwrap());
        assert!(adds(ctx.session, PointerDevice::Touch));
        assert!(!adds(ctx.session, PointerDevice::Mouse));
    }
}
