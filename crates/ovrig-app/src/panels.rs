//! Panels in windows of their own.
//!
//! The text editor, the opinion debugger and the outliner can leave the
//! main window ([`ovrig_core::Undocked`]). Each has a grip across its top,
//! docked or not ([`ovrig_overlay::grip`]). A press on a docked panel's
//! grip is the app's before any tool's or the viewport's; once the pointer
//! has moved a few pixels with it held, the panel comes away: it goes on
//! the session's list, and the window shell opens an OS window for it,
//! sized and placed where the panel was, and carries that window with the
//! pointer still held ([`App::take_pull`]), as it carries a window taken
//! by its own grip. A press that does not move does nothing. The app keeps, for
//! each such window, its size, its own gesture recognizer and the picture
//! last drawn in it; the panel's tool lays the panel out over the window's
//! client area and is the only thing its input reaches.
//!
//! A window is drawn again only when what its panel draws changed:
//! [`App::panel_draw`] builds the panel's draw list, which costs
//! microseconds, compares it with the last one and hands it back only
//! when it differs, and the shell rasterizes and presents just those. The
//! shell draws a window at once after input to it, so a key in an
//! undocked editor shows without waiting for the main window's next
//! frame.
//!
//! A window carried by its grip over the main one can dock in any of its
//! slots ([`ovrig_core::Slot`]): a bar across the viewport's top has a
//! tile for each and one for the panel's home, and the viewport's sides
//! and the home itself take it too ([`App::dock_target`]). Where it would
//! go lights up, and let go there it docks ([`App::dock_in`]). Closing the
//! window docks the panel where it last was ([`App::dock`]).

use crate::{App, Held};
use ovrig_core::{Berth, Panel, Slot};
use ovrig_input::{Gesture, GestureRecognizer, KeyChord, TextInput};
use ovrig_overlay::grip;
use ovrig_types::draw::DrawList;
use ovrig_types::{PointerSample, Rect, Result, Rgba, Vec2};
use ovrig_viewport::ViewState;

/// Input for a panel's window.
#[derive(Clone, Debug, PartialEq)]
pub enum PanelInput {
    /// A pointer sample in the window's pixels.
    Pointer(PointerSample),
    /// The wheel, in lines, where the pointer last was.
    Scroll(f32),
    /// A key press.
    Key(KeyChord),
    /// What the keyboard typed.
    Text(TextInput),
    /// The window got or lost the keyboard.
    Focus(bool),
}

/// A panel window as the shell should have it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PanelWindow {
    /// The panel.
    pub panel: Panel,
    /// Whether the panel is open in the workspace on show; its window hides
    /// while it is not.
    pub shown: bool,
    /// Where the panel was in the main window when it left, in its pixels,
    /// its grip across the top: where its window first opens, the window's
    /// grip over the panel's.
    pub from: Rect,
}

/// How far, in pixels, the pointer takes a docked panel's grip before the
/// panel comes away from its place.
const PULL_SLOP: f32 = 6.0;

/// A tile of the dock bar, and the room between two.
const TILE: Vec2 = Vec2 { x: 50.0, y: 32.0 };
const GAP: f32 = 8.0;
/// How far the bar is from the viewport's top.
const BAR_TOP: f32 = 14.0;
/// How near a side of the viewport docks along that side, and how near a
/// panel's home docks it there.
const SIDE: f32 = 28.0;
const NEAR_HOME: f32 = 24.0;

/// Where a carried panel would dock.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DockTarget {
    /// The place.
    pub berth: Berth,
    /// The pointer is on the bar, and not on the place itself.
    pub by_bar: bool,
}

/// The tiles of the dock bar: home first, then the slots.
fn berths() -> impl Iterator<Item = Berth> {
    std::iter::once(Berth::Home).chain(Slot::ALL.map(Berth::Slot))
}

fn grown(r: Rect, by: f32) -> Rect {
    Rect::from_xywh(
        r.min.x - by,
        r.min.y - by,
        r.width() + 2.0 * by,
        r.height() + 2.0 * by,
    )
}

/// A docked panel's grip held in the main window.
#[derive(Clone, Copy, Debug)]
pub(crate) struct GripHold {
    panel: Panel,
    /// The panel's place, and where its window opens.
    place: Rect,
    opens: Rect,
    /// Where the grip was taken, and where the pointer is now, in the main
    /// window's pixels.
    from: Vec2,
    at: Vec2,
    /// The panel came away: it is undocked, and its window is the shell's
    /// to carry.
    out: bool,
    /// The pointer still holds it.
    held: bool,
}

/// A panel pulled out of its place by its grip, for the shell to carry.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pulled {
    /// The panel.
    pub panel: Panel,
    /// The point of its window the pointer holds, at full size: where the
    /// grip was taken, in the window's pixels.
    pub grab: Vec2,
    /// Where the pointer is, in the main window's pixels.
    pub at: Vec2,
    /// The pointer still holds it; otherwise it was let go already, and
    /// the window stays where it opened.
    pub held: bool,
}

/// What the app keeps of a panel's window.
#[derive(Debug, Default)]
pub(crate) struct PanelView {
    size: (u32, u32),
    recognizer: GestureRecognizer,
    pointer_at: Vec2,
    /// What was last handed to the shell to draw.
    list: DrawList,
    /// The draw list being built, kept for its allocations.
    scratch: DrawList,
    /// The next draw is handed over even when it is the last one: the
    /// window is new or was sized.
    fresh: bool,
}

impl PanelView {
    fn view(&self) -> ViewState {
        ViewState {
            rect: Rect::from_xywh(0.0, 0.0, self.size.0 as f32, self.size.1 as f32),
            ..ViewState::default()
        }
    }
}

/// Whether a key chord types a character, which goes to a panel as text.
fn types(chord: &KeyChord) -> bool {
    !chord.ctrl && !chord.alt && (chord.key == "space" || chord.key.chars().count() == 1)
}

fn on_close(docked: &ovrig_core::Docked, at: Vec2) -> bool {
    let (place, scale) = (docked.place, docked.scale);
    let laid = Rect::from_xywh(0.0, 0.0, place.width() / scale, place.height() / scale);
    let at = Vec2::new((at.x - place.min.x) / scale, (at.y - place.min.y) / scale);
    docked.panel.closes() && grip::close(grip::split(laid).0).contains(at)
}

impl App {
    /// The panels that should have windows of their own, in the order they
    /// left the main window.
    pub fn panel_windows(&self) -> Vec<PanelWindow> {
        self.session
            .undocked
            .panels()
            .map(|panel| PanelWindow {
                panel,
                shown: self.host.window_shown(&self.session, panel),
                from: self.session.undocked.from(panel).unwrap_or_default(),
            })
            .collect()
    }

    /// A panel whose window should come to the front, once.
    pub fn take_raise(&mut self) -> Option<Panel> {
        self.session.undocked.raise.take()
    }

    /// The client size of a panel's window: the shell calls this when it
    /// opens the window and whenever it is sized.
    pub fn panel_resize(&mut self, panel: Panel, width: u32, height: u32) {
        let view = self.panels.entry(panel).or_default();
        let size = (width.max(1), height.max(1));
        if view.size != size {
            view.size = size;
            view.fresh = true;
        }
    }

    /// What a panel's window showed last.
    pub(crate) fn panel_list(&self, panel: Panel) -> Option<&DrawList> {
        self.panels.get(&panel).map(|v| &v.list)
    }

    /// The size the app has for a panel's window, if it has one.
    pub fn panel_size(&self, panel: Panel) -> Option<(u32, u32)> {
        self.panels.get(&panel).map(|v| v.size)
    }

    /// A pointer sample in the main window, for a docked panel's grip: a
    /// press on one takes it, a move past [`PULL_SLOP`] pulls the panel out
    /// of its place, and a hover lights the grip under it. Returns whether
    /// the grip took the sample, which then goes nowhere else.
    pub(crate) fn grip_pointer(&mut self, sample: &PointerSample) -> bool {
        use ovrig_types::PointerPhase;
        let at = sample.position;
        let ended = matches!(sample.phase, PointerPhase::Up | PointerPhase::Cancel);
        if let Some(mut hold) = self.grip {
            hold.at = at;
            if hold.out {
                // Out of its place: the shell carries its window from here.
                hold.held &= !ended;
            } else if ended {
                // Let go where it was taken: nothing happens.
                self.grip = None;
                self.session.undocked.hot = self.grip_under(at);
                return true;
            } else if sample.phase == PointerPhase::Move
                && (at.x - hold.from.x).hypot(at.y - hold.from.y) > PULL_SLOP
            {
                let panels = &mut self.session.undocked;
                panels.undock(hold.panel, hold.opens);
                if panels.slot(hold.panel).is_none() {
                    panels.set_home(hold.panel, hold.place);
                }
                self.session.undocked.hot = None;
                hold.out = true;
            }
            self.grip = Some(hold);
            return true;
        }
        match sample.phase {
            PointerPhase::Down if !sample.buttons.secondary && !sample.buttons.tertiary => {
                let Some(docked) = self.grip_free(at) else {
                    return false;
                };
                // A window narrower than the place opens under the pointer.
                let (place, mut opens) = (docked.place, docked.opens);
                let spare = (place.width() - opens.width()).max(0.0);
                let along = (at.x - place.min.x) / place.width().max(1.0);
                opens.min.x += spare * along;
                opens.max.x += spare * along;
                self.grip = Some(GripHold {
                    panel: docked.panel,
                    place,
                    opens,
                    from: at,
                    at,
                    out: false,
                    held: true,
                });
                self.session.undocked.hot = Some(docked.panel);
                true
            }
            PointerPhase::Hover => {
                self.session.undocked.hot = self.grip_under(at);
                self.session.undocked.close_hot = self.close_under(at);
                false
            }
            _ => false,
        }
    }

    /// The docked panel whose grip is under `at`, when nothing is over it.
    fn grip_free(&self, at: Vec2) -> Option<ovrig_core::Docked> {
        if self.viewport.menu_open() || self.host.modal(&self.session) {
            return None;
        }
        let docked = self.session.undocked.grip_at(at, grip::HEIGHT)?;
        // The x on it is the panel's own.
        (!on_close(&docked, at)).then_some(docked)
    }

    /// The docked panel whose x is under `at`, when nothing is over it.
    fn close_under(&self, at: Vec2) -> Option<Panel> {
        if self.viewport.menu_open() || self.host.modal(&self.session) {
            return None;
        }
        let docked = self.session.undocked.grip_at(at, grip::HEIGHT)?;
        on_close(&docked, at).then_some(docked.panel)
    }

    fn grip_under(&self, at: Vec2) -> Option<Panel> {
        self.grip_free(at).map(|d| d.panel)
    }

    /// Whether the pointer is on a docked panel's grip, or holds one: the
    /// shell shows a hand.
    pub fn over_grip(&self) -> bool {
        self.session.undocked.hot.is_some() || self.grip.is_some()
    }

    /// A panel pulled out of its place by its grip, once its window is
    /// open: the shell carries that window from here, the point taken
    /// under the pointer.
    pub fn take_pull(&mut self) -> Option<Pulled> {
        let hold = self.grip.filter(|h| h.out)?;
        self.grip = None;
        Some(Pulled {
            panel: hold.panel,
            grab: Vec2::new(
                hold.from.x - hold.opens.min.x,
                hold.from.y - hold.opens.min.y,
            ),
            at: hold.at,
            held: hold.held,
        })
    }

    /// Puts a panel back in the main window: its window was closed.
    pub fn dock(&mut self, panel: Panel) {
        if self.grip.is_some_and(|h| h.panel == panel) {
            self.grip = None;
        }
        self.session.undocked.dock(panel);
        self.panels.remove(&panel);
        if self.dock_hint.is_some_and(|(p, _)| p == panel) {
            self.dock_hint = None;
        }
    }

    /// Puts a panel back in the main window, in a slot or at home.
    pub fn dock_in(&mut self, panel: Panel, berth: Berth) {
        self.host.berth(&mut self.session, panel, berth);
        self.dock(panel);
    }

    /// Forgets the window of a panel that is no longer undocked.
    pub fn panel_closed(&mut self, panel: Panel) {
        self.panels.remove(&panel);
    }

    /// Whether a panel's window takes every key (an editor) or has a field
    /// open: the keyboard then types into it.
    pub fn panel_wants_text(&self, panel: Panel) -> bool {
        self.host.window_keys(&self.session, panel)
            || self.host.window_wants_text(&self.session, panel)
    }

    /// Whether a panel's window takes every key, repeats too.
    pub fn panel_wants_keys(&self, panel: Panel) -> bool {
        self.host.window_keys(&self.session, panel)
    }

    /// Feeds input from a panel's window to its panel. A key the panel
    /// does not take is the main window's hotkey. Returns whether it was
    /// taken; a key that types a character into a panel that takes every
    /// key is not, and the shell sends it as text.
    pub fn panel_input(&mut self, panel: Panel, input: PanelInput) -> Result<bool> {
        if !self.panels.contains_key(&panel) {
            return Ok(false);
        }
        if let PanelInput::Key(chord) = &input {
            if self.host.window_keys(&self.session, panel) && types(chord) {
                return Ok(false);
            }
        }
        if self.away() {
            self.held.push(Held::Panel(panel, input));
            return Ok(true);
        }
        let Some(view) = self.panels.get_mut(&panel) else {
            return Ok(false);
        };
        let state = view.view();
        let taken = match input {
            PanelInput::Pointer(sample) => {
                view.pointer_at = sample.position;
                let gestures = view.recognizer.feed(&sample);
                let mut taken = false;
                for gesture in gestures {
                    taken |= self.host.window_gesture(
                        panel,
                        &gesture,
                        &mut self.session,
                        self.scene.as_mut(),
                        &state,
                    )?;
                }
                taken
            }
            PanelInput::Scroll(lines) => {
                let wheel = Gesture::Scroll {
                    position: view.pointer_at,
                    lines,
                };
                self.host.window_gesture(
                    panel,
                    &wheel,
                    &mut self.session,
                    self.scene.as_mut(),
                    &state,
                )?
            }
            PanelInput::Key(chord) => {
                let taken = self.host.window_key(
                    panel,
                    &chord,
                    &mut self.session,
                    self.scene.as_mut(),
                    &state,
                )?;
                // Ctrl+Z, Space, F and the rest work from a panel's window
                // as they do from the main one.
                taken || self.key(&chord)?
            }
            PanelInput::Text(text) => self.host.window_text(
                panel,
                &text,
                &mut self.session,
                self.scene.as_mut(),
                &state,
            )?,
            PanelInput::Focus(focused) => {
                self.host.window_focus(&self.session, panel, focused);
                true
            }
        };
        self.launch()?;
        Ok(taken)
    }

    /// What a panel's window shows, when it differs from what it showed
    /// last: `None` when nothing changed and the window keeps its picture.
    pub fn panel_draw(&mut self, panel: Panel) -> Result<Option<&DrawList>> {
        let Some(view) = self.panels.get_mut(&panel) else {
            return Ok(None);
        };
        let state = view.view();
        let mut list = std::mem::take(&mut view.scratch);
        list.clear();
        self.host.draw_window(
            panel,
            &mut self.session,
            self.scene.as_mut(),
            &state,
            &mut list,
        )?;
        let Some(view) = self.panels.get_mut(&panel) else {
            return Ok(None);
        };
        if list == view.list && !view.fresh {
            view.scratch = list;
            return Ok(None);
        }
        view.fresh = false;
        view.scratch = std::mem::replace(&mut view.list, list);
        Ok(Some(&view.list))
    }

    /// Shows where a panel carried over the main window can dock, and what
    /// of that the pointer is on. `None` shows nothing.
    pub fn set_dock_hint(&mut self, hint: Option<(Panel, Option<Berth>)>) {
        self.dock_hint = hint.filter(|(panel, _)| self.session.undocked.contains(*panel));
    }

    /// Where a panel is when it is docked, in the main window's pixels.
    pub fn dock_place(&self, panel: Panel, berth: Berth) -> Option<Rect> {
        let panels = &self.session.undocked;
        match berth {
            Berth::Home => panels.home(panel).or_else(|| panels.from(panel)),
            Berth::Slot(slot) => panels.would_be(panel, slot, self.viewport.view().rect),
        }
    }

    /// The bar with the dock's tiles, at the top of the viewport.
    pub fn dock_bar(&self) -> Rect {
        let pane = self.viewport.view().rect;
        let count = berths().count() as f32;
        let width = count * (TILE.x + GAP) + GAP;
        let x = (pane.min.x + pane.max.x - width) / 2.0;
        Rect::from_xywh(x, pane.min.y + BAR_TOP, width, TILE.y + 2.0 * GAP)
    }

    /// Where the tile of a place is on the bar.
    pub fn dock_tile(&self, berth: Berth) -> Rect {
        let bar = self.dock_bar();
        let index = berths().position(|b| b == berth).unwrap_or(0) as f32;
        let x = bar.min.x + GAP + index * (TILE.x + GAP);
        Rect::from_xywh(x, bar.min.y + GAP, TILE.x, TILE.y)
    }

    /// Where a panel carried with the pointer at `at` would dock: by the
    /// bar's tiles, else at its home, else along the side the pointer is
    /// at.
    pub fn dock_target(&self, panel: Panel, at: Vec2) -> Option<DockTarget> {
        if grown(self.dock_bar(), GAP / 2.0).contains(at) {
            let on = |b: &Berth| grown(self.dock_tile(*b), GAP / 2.0).contains(at);
            let berth = berths().find(on)?;
            return Some(DockTarget {
                berth,
                by_bar: true,
            });
        }
        let to = |berth| {
            Some(DockTarget {
                berth,
                by_bar: false,
            })
        };
        let pane = self.viewport.view().rect;
        // A home that is most of the viewport would leave nowhere to carry
        // a window to: that one is on the bar only.
        let home = self.dock_place(panel, Berth::Home);
        let home = home
            .filter(|h| h.width() < pane.width() * 0.8 || h.height() < pane.height() * 0.8)
            .filter(|h| grown(*h, NEAR_HOME).contains(at));
        if home.is_some() {
            return to(Berth::Home);
        }
        if !grown(pane, 8.0).contains(at) {
            return None;
        }
        let sides = [
            (at.x - pane.min.x, Slot::Left),
            (pane.max.x - at.x, Slot::Right),
            (pane.max.y - at.y, Slot::Bottom),
        ];
        let near = sides.into_iter().filter(|(d, _)| *d < SIDE);
        let slot = near.min_by(|a, b| a.0.total_cmp(&b.0))?.1;
        to(Berth::Slot(slot))
    }

    /// Draws where a carried panel can dock, over the viewport: the bar,
    /// and the place the pointer is on.
    pub(crate) fn draw_dock_hint(&mut self) {
        let Some((panel, on)) = self.dock_hint else {
            return;
        };
        let accent = ovrig_overlay::theme::ACTIVE;
        let ink = |alpha: f32| Rgba::new(accent.r, accent.g, accent.b, alpha);
        let none = ovrig_overlay::theme::NONE;
        // Over all that is docked: the place is where this one goes,
        // whatever is there now.
        let layer = ovrig_overlay::layers::MENU + 5;
        let pane = self.viewport.view().rect;
        let bar = self.dock_bar();
        let mut list = std::mem::take(&mut self.viewport.editor_overlay);
        if let Some(place) = on.and_then(|berth| self.dock_place(panel, berth)) {
            let rect = grown(place, -3.0);
            list.rect(rect, 12.0, ink(0.14), ink(0.95), layer);
            let name = match on {
                Some(Berth::Slot(slot)) => slot.name().replace('_', " "),
                _ => "in its own place".into(),
            };
            let label = format!("Dock {} {name}", self.session.undocked.title(panel));
            let size = 14.0;
            let width = ovrig_types::font::width(&label, size) + 28.0;
            let pill = Rect::from_xywh(
                (rect.min.x + rect.max.x - width) / 2.0,
                ((rect.min.y + rect.max.y) / 2.0 - 16.0).max(bar.max.y + 8.0),
                width,
                32.0,
            );
            let back = ovrig_overlay::theme::PANEL;
            list.rect(pill, 16.0, back, ink(0.95), layer + 1);
            let text = Rgba::new(1.0, 1.0, 1.0, 0.95);
            let at = Vec2::new(pill.min.x + 14.0, pill.min.y + 16.0 - size / 2.0 - 1.0);
            list.text(at, size, text, &label, layer + 2);
        }
        let back = Rgba::new(0.08, 0.09, 0.1, 0.96);
        let line = Rgba::new(1.0, 1.0, 1.0, 0.28);
        list.rect(bar, 10.0, back, line, layer + 3);
        for berth in berths() {
            // Each tile is the viewport, with the place lit in it.
            let tile = self.dock_tile(berth);
            let lit = on == Some(berth);
            let edge = if lit { ink(0.95) } else { line };
            let dim = Rgba::new(1.0, 1.0, 1.0, 0.06);
            list.rect(tile, 4.0, dim, edge, layer + 4);
            let Some(place) = self.dock_place(panel, berth) else {
                continue;
            };
            let across = |x: f32| ((x - pane.min.x) / pane.width()).clamp(0.0, 1.0);
            let down = |y: f32| ((y - pane.min.y) / pane.height()).clamp(0.0, 1.0);
            let (w, h) = (tile.width() - 4.0, tile.height() - 4.0);
            let mini = Rect {
                min: Vec2::new(
                    tile.min.x + 2.0 + across(place.min.x) * w,
                    tile.min.y + 2.0 + down(place.min.y) * h,
                ),
                max: Vec2::new(
                    tile.min.x + 2.0 + across(place.max.x) * w,
                    tile.min.y + 2.0 + down(place.max.y) * h,
                ),
            };
            let fill = match (lit, berth) {
                (true, _) => ink(0.95),
                (_, Berth::Home) => ink(0.45),
                _ => Rgba::new(1.0, 1.0, 1.0, 0.4),
            };
            list.rect(mini, 2.0, fill, none, layer + 5);
        }
        self.viewport.editor_overlay = list;
    }

    /// Where something on a panel is in its window, for a script to tap.
    pub fn panel_target(&mut self, panel: Panel, what: &str) -> Option<Vec2> {
        let (width, height) = self.panels.get(&panel)?.size;
        let rect = Rect::from_xywh(0.0, 0.0, width as f32, height as f32);
        self.host.window_target(&self.session, panel, rect, what)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Backend, Options};
    use ovrig_types::{PointerDevice, PointerPhase};

    fn app() -> App {
        let options = Options {
            backend: Backend::Null,
            size: (1280, 720),
            workspace: "rig.prim_layer".into(),
            ..Options::default()
        };
        App::new(&options).unwrap()
    }

    fn tap(app: &mut App, panel: Panel, at: Vec2) {
        for phase in [PointerPhase::Down, PointerPhase::Up] {
            let sample = PointerSample::new(PointerDevice::Mouse, phase, 0, 0.0, at.x, at.y);
            app.panel_input(panel, PanelInput::Pointer(sample)).unwrap();
        }
    }

    fn mouse(app: &mut App, phase: PointerPhase, at: Vec2) {
        let sample = PointerSample::new(PointerDevice::Mouse, phase, 0, 0.0, at.x, at.y);
        app.pointer(&sample).unwrap();
    }

    /// Drags a docked panel out of its place by its grip, as the shell
    /// would: the window opens and the shell takes the pull over.
    fn pull_out(app: &mut App, tool: &str, grip: &str) -> Pulled {
        let at = app.target(tool, grip).unwrap();
        mouse(app, PointerPhase::Down, at);
        let away = Vec2::new(at.x - 40.0, at.y + 30.0);
        mouse(app, PointerPhase::Move, away);
        let pulled = app.take_pull().expect("the panel came away");
        assert_eq!(pulled.at, away);
        assert!(pulled.held);
        // The point taken is the same point of the window.
        let from = app.panel_windows().last().unwrap().from;
        assert_eq!(pulled.grab, Vec2::new(at.x - from.min.x, at.y - from.min.y));
        assert!(pulled.grab.y < grip::HEIGHT, "taken by the grip");
        pulled
    }

    #[test]
    fn a_press_on_a_docked_grip_that_does_not_move_leaves_the_panel_docked() {
        let mut app = app();
        app.frame(0.0, 1.0 / 60.0).unwrap();
        let at = app.target("outliner", "grip").unwrap();
        mouse(&mut app, PointerPhase::Hover, at);
        assert!(app.over_grip());
        mouse(&mut app, PointerPhase::Down, at);
        mouse(&mut app, PointerPhase::Move, Vec2::new(at.x + 2.0, at.y));
        mouse(&mut app, PointerPhase::Up, Vec2::new(at.x + 2.0, at.y));
        assert!(app.take_pull().is_none());
        app.frame(0.1, 1.0 / 60.0).unwrap();
        assert!(app.panel_windows().is_empty());
        assert_eq!(
            app.selected_names(),
            Vec::<String>::new(),
            "nothing under it was picked"
        );
        mouse(&mut app, PointerPhase::Hover, Vec2::new(at.x, at.y + 200.0));
        assert!(!app.over_grip());
    }

    #[test]
    fn the_outliner_leaves_for_a_window_and_comes_back() {
        let mut app = app();
        app.frame(0.0, 1.0 / 60.0).unwrap();
        assert!(app.panel_windows().is_empty());
        let docked = app.viewport.claims.clone();
        pull_out(&mut app, "outliner", "grip");
        app.frame(0.1, 1.0 / 60.0).unwrap();
        let windows = app.panel_windows();
        assert_eq!(windows.len(), 1);
        assert_eq!(windows[0].panel, Panel::Outliner);
        assert!(windows[0].shown);
        assert!(windows[0].from.width() > 100.0, "it opens where it was");
        // Its place in the viewport is free, and the viewport no longer
        // reaches it.
        assert!(app.viewport.claims.len() < docked.len());
        assert_eq!(app.target("outliner", "grip"), None);

        // The window draws once, and again only when something changed.
        app.panel_resize(Panel::Outliner, 700, 800);
        assert!(app.panel_draw(Panel::Outliner).unwrap().is_some());
        assert!(app.panel_draw(Panel::Outliner).unwrap().is_none());
        app.frame(0.2, 1.0 / 60.0).unwrap();
        assert!(app.panel_draw(Panel::Outliner).unwrap().is_none());

        // A tap on a row in the window selects its prim.
        let row = app.panel_target(Panel::Outliner, "row:Rig").unwrap();
        tap(&mut app, Panel::Outliner, row);
        assert_eq!(app.selected_names(), ["Rig"]);
        app.frame(0.3, 1.0 / 60.0).unwrap();
        assert!(
            app.panel_draw(Panel::Outliner).unwrap().is_some(),
            "the row lit up"
        );

        // Docked again, it has its grip in the main window once more.
        assert_eq!(app.panel_target(Panel::Outliner, "undock"), None);
        app.dock(Panel::Outliner);
        app.frame(0.4, 1.0 / 60.0).unwrap();
        assert!(app.panel_windows().is_empty());
        assert!(app.target("outliner", "grip").is_some());
    }

    fn describe(app: &App) -> String {
        app.host.describe("file").unwrap()
    }

    #[test]
    fn the_text_editor_in_its_window_takes_the_keys_there_and_keeps_its_text_when_docked() {
        let mut app = app();
        app.frame(0.0, 1.0 / 60.0).unwrap();
        app.command("file.edit_text").unwrap();
        app.frame(0.1, 1.0 / 60.0).unwrap();
        app.wait_for_stage().unwrap();
        app.frame(0.2, 1.0 / 60.0).unwrap();
        assert!(describe(&app).contains("editor=open"), "{}", describe(&app));
        assert!(app.session.text_dock > 0.0);
        pull_out(&mut app, "file", "text:grip");
        app.frame(0.3, 1.0 / 60.0).unwrap();
        assert_eq!(app.panel_windows()[0].panel, Panel::Text);
        assert_eq!(app.session.text_dock, 0.0, "the viewport has its room back");
        assert!(describe(&app).contains("window=on"));
        app.panel_resize(Panel::Text, 640, 800);
        // The main window's keys are its hotkeys again; the window's are
        // the editor's, and a character there is typed.
        assert!(!app.wants_keys());
        assert!(app.panel_wants_keys(Panel::Text));
        assert!(!app
            .panel_input(Panel::Text, PanelInput::Key(KeyChord::plain("x")))
            .unwrap());
        app.panel_input(Panel::Text, PanelInput::Key(KeyChord::plain("end")))
            .unwrap();
        app.panel_input(Panel::Text, PanelInput::Text(TextInput::Insert("x".into())))
            .unwrap();
        assert!(describe(&app).contains("unapplied=1"), "{}", describe(&app));
        let drawn = app.panel_draw(Panel::Text).unwrap().cloned().unwrap();
        assert!(!drawn.prims.is_empty());
        // Losing the keyboard shows in the window.
        app.panel_input(Panel::Text, PanelInput::Focus(false))
            .unwrap();
        assert!(describe(&app).contains("keys=none"));
        assert!(app.panel_draw(Panel::Text).unwrap().is_some());
        app.panel_input(Panel::Text, PanelInput::Focus(true))
            .unwrap();
        assert!(describe(&app).contains("keys=editor"));
        // Docked by closing the window, the edit is still there.
        let caret = describe(&app)
            .split(' ')
            .find(|w| w.starts_with("caret="))
            .unwrap()
            .to_string();
        app.dock(Panel::Text);
        app.frame(0.4, 1.0 / 60.0).unwrap();
        let after = describe(&app);
        assert!(
            after.contains("unapplied=1") && after.contains("window=off"),
            "{after}"
        );
        assert!(after.contains(&caret), "{after}");
        assert!(app.session.text_dock > 0.0);
    }

    #[test]
    fn closing_a_window_docks_its_panel_and_a_workspace_without_it_hides_it() {
        let mut app = app();
        app.frame(0.0, 1.0 / 60.0).unwrap();
        pull_out(&mut app, "outliner", "grip");
        app.frame(0.1, 1.0 / 60.0).unwrap();
        app.command("workspace.animate").unwrap();
        app.frame(0.2, 1.0 / 60.0).unwrap();
        assert!(!app.panel_windows()[0].shown, "Animate has no outliner");
        app.command("workspace.rig.prim_layer").unwrap();
        app.frame(0.3, 1.0 / 60.0).unwrap();
        assert!(app.panel_windows()[0].shown);
        app.dock(Panel::Outliner);
        app.frame(0.4, 1.0 / 60.0).unwrap();
        assert!(app.panel_windows().is_empty());
        assert!(app.target("outliner", "grip").is_some());
    }

    #[test]
    fn a_carried_panel_docks_in_any_slot_and_makes_the_others_way() {
        let mut app = app();
        app.frame(0.0, 1.0 / 60.0).unwrap();
        let home = app.session.undocked.docked[0].place;
        pull_out(&mut app, "outliner", "grip");
        app.frame(0.1, 1.0 / 60.0).unwrap();
        let panel = Panel::Outliner;
        let middle = |r: Rect| Vec2::new((r.min.x + r.max.x) / 2.0, (r.min.y + r.max.y) / 2.0);
        assert_eq!(app.dock_place(panel, Berth::Home), Some(home));
        for berth in berths() {
            let on = app.dock_target(panel, middle(app.dock_tile(berth)));
            assert_eq!(on.unwrap().berth, berth);
            assert!(on.unwrap().by_bar);
        }
        let pane = app.viewport.view().rect;
        let on = |app: &App, x, y| app.dock_target(panel, Vec2::new(x, y)).map(|t| t.berth);
        assert_eq!(on(&app, 5.0, 300.0), Some(Berth::Slot(Slot::Left)));
        let low = pane.max.y - 5.0;
        assert_eq!(on(&app, 300.0, low), Some(Berth::Slot(Slot::Bottom)));
        assert_eq!(on(&app, 300.0, 300.0), None);
        assert_eq!(on(&app, middle(home).x, 300.0), Some(Berth::Home));

        // The hint draws, and the panel is where it said.
        let to = Berth::Slot(Slot::Left);
        app.set_dock_hint(Some((panel, Some(to))));
        app.frame(0.2, 1.0 / 60.0).unwrap();
        let said = app.dock_place(panel, to).unwrap();
        app.dock_in(panel, to);
        app.frame(0.3, 1.0 / 60.0).unwrap();
        app.frame(0.4, 1.0 / 60.0).unwrap();
        let docked = app.session.undocked.docked.iter();
        let at = docked.clone().find(|d| d.panel == panel).unwrap().place;
        assert_eq!(at, said);
        // Out again, closing the window puts it back in its slot.
        pull_out(&mut app, "outliner", "grip");
        app.dock(panel);
        assert_eq!(app.session.undocked.slot(panel), Some(Slot::Left));
        app.dock_in(panel, Berth::Home);
        assert!(app.session.undocked.at_home(panel));
    }

    #[test]
    fn the_graph_editor_leaves_by_its_grip_and_docks_in_a_slot() {
        let options = Options {
            backend: Backend::Null,
            size: (1280, 720),
            workspace: "animate".into(),
            ..Options::default()
        };
        let mut app = App::new(&options).unwrap();
        app.command("graph_editor.toggle").unwrap();
        app.frame(0.0, 1.0 / 60.0).unwrap();
        let pulled = pull_out(&mut app, "graph_editor", "grip");
        assert_eq!(pulled.panel, Panel::Graph);
        app.panel_resize(Panel::Graph, 700, 400);
        app.frame(0.1, 1.0 / 60.0).unwrap();
        assert_eq!(app.viewport.editor_overlay.dim_scene, 0.0);
        assert!(app.panel_draw(Panel::Graph).unwrap().is_some());
        // Floating it covers the viewport, which is no place to aim for.
        let middle = Vec2::new(640.0, 300.0);
        assert_eq!(app.dock_target(Panel::Graph, middle), None);
        app.dock_in(Panel::Graph, Berth::Slot(Slot::Bottom));
        app.frame(0.2, 1.0 / 60.0).unwrap();
        assert!(app.target("graph_editor", "grip").is_some());
        // Its x closes it.
        let close = app.target("graph_editor", "close").unwrap();
        mouse(&mut app, PointerPhase::Down, close);
        mouse(&mut app, PointerPhase::Up, close);
        app.frame(0.3, 1.0 / 60.0).unwrap();
        assert!(app.target("graph_editor", "grip").is_none());
    }

    #[test]
    fn the_assistant_docks_a_pane_by_its_side_and_by_hand() {
        use ovrig_tools::remodel::{Given, Order, Side};
        let mut app = app();
        app.frame(0.0, 1.0 / 60.0).unwrap();
        let order = |app: &mut App, order: Order| {
            let done = app.host.order(&order, &mut app.session, &app.viewport);
            done.unwrap();
            app.session.undocked.slot(Panel::Outliner)
        };
        let to = |side| Given {
            side: Some(side),
            ..Given::default()
        };
        let left = Order::Set("outliner".into(), Box::new(to(Side::Left)));
        assert_eq!(order(&mut app, left), Some(Slot::Left));
        app.frame(0.1, 1.0 / 60.0).unwrap();
        let docked = app.session.undocked.docked.iter();
        let place = docked.clone().find(|d| d.panel == Panel::Outliner);
        assert_eq!(place.unwrap().place.min.x, 0.0);
        let back = Order::Reset(Some("outliner".into()));
        assert_eq!(order(&mut app, back), None);
    }
}
