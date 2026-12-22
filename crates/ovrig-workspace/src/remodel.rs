//! The app's own UI as the assistant changed it: what can be changed, and
//! the changes as they are asked for. [`ovrig_overlay::remodel`] puts them
//! in what is drawn.

use crate::{Host, ASSISTANT, FRAME};
use ovrig_core::{Berth, Panel, Session, Slot};
use ovrig_input::{Action, Gesture, InputMap, KeyChord};
use ovrig_overlay::remodel::{
    place_of, words, Change, Fit, MenuChange, Reach, Remodel, Shift, SCALES, THEME, VIEW,
};
use ovrig_overlay::{grip, DrawList};
use ovrig_tools::remodel::{Given, Order, Side};
use ovrig_types::{Rect, Vec2};
use ovrig_viewport::Viewport;
use std::collections::{BTreeMap, BTreeSet};

/// What comes of something, or why nothing did, in words.
type Said<T> = std::result::Result<T, String>;

/// The timeline across the window's bottom, as a thing to change.
pub const TIMELINE: &str = "timeline";
/// The viewport's own buttons and cube.
pub const VIEWPORT: &str = "view";

/// The UI as changed, and how that lies on the last frame.
#[derive(Clone, Debug, Default)]
pub(crate) struct Changed {
    pub model: Remodel,
    /// What each tool drew, by the prims of the overlay, and its panels.
    drawn: BTreeMap<&'static str, (std::ops::Range<usize>, Vec<Rect>)>,
    fits: BTreeMap<&'static str, Fit>,
    windows: BTreeMap<Panel, Fit>,
    /// The labels in each panel's window.
    window_labels: BTreeMap<Panel, BTreeSet<String>>,
    /// How a drag under way is mapped, for each tool offered it.
    drags: BTreeMap<&'static str, Shift>,
}

/// What a tool gets of a gesture.
pub(crate) enum Aim {
    /// This, where it laid its panel out.
    Give(Gesture),
    /// Nothing, and neither does any other tool.
    Take,
    /// Nothing.
    Skip,
}

impl Changed {
    /// Whether a tool is taken away, but for what it has everything wait
    /// behind.
    pub fn hides(&self, tool: &dyn ovrig_tools::Tool) -> bool {
        self.model.hides(tool.info().id) && !tool.modal()
    }

    /// Starts a frame.
    pub fn clear(&mut self) {
        self.drawn.clear();
        self.fits.clear();
    }

    /// Changes what a tool just drew in the viewport.
    pub fn drew(
        &mut self,
        tool: &'static str,
        windows: &[Panel],
        viewport: &mut Viewport,
        session: &mut Session,
        before: (usize, usize, usize),
    ) {
        let (prims, claims, taps) = before;
        // A card has no claim on the pointer: its place is what it drew.
        for hud in std::mem::take(&mut viewport.huds) {
            let list = &mut viewport.editor_overlay;
            hud.draw(list, viewport.rect, ovrig_overlay::layers::HUD);
        }
        let list = &mut viewport.editor_overlay;
        let mut own: Vec<Rect> = viewport.claims[claims..].to_vec();
        if own.is_empty() {
            let backs = list.prims[prims..].iter().filter(|p| {
                use ovrig_types::draw::PrimKind;
                p.layer >= ovrig_overlay::layers::HUD
                    && matches!(p.kind, PrimKind::Rect | PrimKind::RoundedRect)
            });
            own = backs
                .map(|p| Rect::from_xywh(p.bounds[0], p.bounds[1], p.bounds[2], p.bounds[3]))
                .filter(|r| r.width() > 60.0 && r.height() > 20.0)
                .take(1)
                .collect();
        }
        let origin = viewport.rect.min;
        let fit = self
            .model
            .fit(tool, list, prims, &mut own, viewport.rect, origin);
        if fit.hidden() {
            viewport.claims.truncate(claims);
            viewport.tap_claims.truncate(taps);
        }
        for (claim, moved) in viewport.claims[claims..].iter_mut().zip(&own) {
            *claim = *moved;
        }
        // A docked panel's grip goes with it.
        session.undocked.docked.retain_mut(|docked| {
            if windows.contains(&docked.panel) {
                let (place, scale) = fit.place(docked.place);
                (docked.place, docked.scale) = (place, scale);
                docked.opens = Rect::from_xywh(
                    place.min.x,
                    place.min.y,
                    docked.opens.width(),
                    docked.opens.height(),
                );
                return !fit.hidden();
            }
            true
        });
        let end = viewport.editor_overlay.prims.len();
        self.drawn.insert(tool, (prims..end, own));
        self.fits.insert(tool, fit);
    }

    /// Changes what a tool drew in a window of its own.
    pub fn drew_window(&mut self, tool: &str, panel: Panel, list: &mut DrawList, room: Rect) {
        let labels = (0..list.prims.len()).map(|i| words(list, i).to_lowercase());
        let labels = labels.filter(|l| !l.is_empty()).collect();
        self.window_labels.insert(panel, labels);
        let origin = Vec2::new(room.min.x, room.min.y - grip::HEIGHT);
        let fit = self.model.fit(tool, list, 0, &mut [], room, origin);
        self.windows.insert(panel, fit);
        self.model.paint(list, 0);
    }

    /// What `tool` gets of a gesture in the viewport.
    pub fn aim(&mut self, tool: &'static str, gesture: &Gesture) -> Aim {
        match gesture {
            Gesture::DragBegin { .. } => {
                self.drags.remove(tool);
            }
            Gesture::Drag { .. } | Gesture::DragEnd { .. } => {
                let shift = match matches!(gesture, Gesture::DragEnd { .. }) {
                    true => self.drags.remove(tool),
                    false => self.drags.get(tool).copied(),
                };
                return Aim::Give(match shift {
                    Some(shift) => shift.gesture(gesture),
                    None => gesture.clone(),
                });
            }
            _ => {}
        }
        let (aim, shift) = aimed(self.fits.get(tool), gesture);
        if let (Some(shift), Gesture::DragBegin { .. }) = (shift, gesture) {
            self.drags.insert(tool, shift);
        }
        aim
    }

    /// What `tool` gets of a gesture in its panel's own window.
    pub fn aim_window(&mut self, tool: &'static str, panel: Panel, gesture: &Gesture) -> Aim {
        // One pointer, one drag: a window's is told from the viewport's by
        // where it began.
        if matches!(gesture, Gesture::Drag { .. } | Gesture::DragEnd { .. }) {
            return self.aim(tool, gesture);
        }
        self.drags.remove(tool);
        let (aim, shift) = aimed(self.windows.get(&panel), gesture);
        if let (Some(shift), Gesture::DragBegin { .. }) = (shift, gesture) {
            self.drags.insert(tool, shift);
        }
        aim
    }

    /// Where a point of the screen is in a tool's own layout; `None` where
    /// the tool is not.
    pub fn inward(&self, tool: &str, window: Option<Panel>, at: Vec2) -> Option<Vec2> {
        let fit = match window {
            Some(panel) => self.windows.get(&panel),
            None => self.fits.get(tool),
        };
        match fit.map_or(Reach::At(Shift::NONE), |fit| fit.reach(at)) {
            Reach::At(shift) => Some(shift.apply(at)),
            _ => None,
        }
    }

    /// Where a point of a tool's own layout is on the screen.
    pub fn outward(&self, tool: &str, window: Option<Panel>, p: Vec2) -> Option<Vec2> {
        let fit = match window {
            Some(panel) => self.windows.get(&panel),
            None => self.fits.get(tool),
        };
        fit.map_or(Some(p), |fit| fit.shown(p))
    }
}

fn aimed(fit: Option<&Fit>, gesture: &Gesture) -> (Aim, Option<Shift>) {
    let (Some(fit), Some(at)) = (fit, place_of(gesture)) else {
        return (Aim::Give(gesture.clone()), None);
    };
    match fit.reach(at) {
        Reach::At(shift) => (Aim::Give(shift.gesture(gesture)), Some(shift)),
        Reach::Elsewhere => (Aim::Skip, None),
        Reach::Gone if matches!(gesture, Gesture::Hover { .. }) => (Aim::Skip, None),
        Reach::Gone => (Aim::Take, None),
    }
}

/// Whether a hotkey, as the app has them, runs `id`.
pub(crate) fn has_hotkey(id: &str) -> bool {
    InputMap::default()
        .bindings()
        .any(|(_, action)| match action {
            Action::Tool(known) => known == id,
            Action::Tools(known) => known.iter().any(|k| k == id),
            _ => false,
        })
}

/// A chord in words, as `key/` takes it.
pub(crate) fn chord_text(chord: &KeyChord) -> String {
    let held = [
        (chord.ctrl, "Ctrl+"),
        (chord.shift, "Shift+"),
        (chord.alt, "Alt+"),
    ];
    let held: String = held.iter().filter(|h| h.0).map(|h| h.1).collect();
    held + &chord.key
}

/// An action in words: the command, where there is one.
pub(crate) fn action_text(action: &Action) -> String {
    match action {
        Action::Tool(id) => id.clone(),
        Action::Tools(ids) => ids.join(" or "),
        other => format!("{other:?}"),
    }
}

impl Host {
    /// The UI as changed, for what the host does not draw.
    pub fn remodel(&self) -> &Remodel {
        &self.changed.model
    }

    /// The hotkeys as changed.
    pub fn input_map(&self) -> &InputMap {
        &self.keys
    }

    /// Takes the changes of the host this one follows: another stage is
    /// open in the same app.
    pub fn keep_remodel(&mut self, from: &mut Host) {
        self.changed.model = std::mem::take(&mut from.changed.model);
        self.keys = self.changed.model.input_map();
    }

    /// Carries out an order, and says what came of it.
    pub fn order(
        &mut self,
        order: &Order,
        session: &mut Session,
        viewport: &Viewport,
    ) -> Said<String> {
        let mut freed = false;
        if let Order::Reset(target) = order {
            // Its slot is a change too.
            let which = target.as_deref().map(|t| self.pane_named(t));
            for panel in Panel::ALL {
                if which.is_none_or(|w| w == Some(panel)) {
                    freed |= session.undocked.slot(panel).is_some();
                    session.undocked.set_slot(panel, None);
                }
            }
        }
        let done = match order {
            Order::Tell => return Ok(self.tell(session, viewport)),
            Order::Reset(None) => {
                self.changed.model = Remodel::default();
                "The UI is as it was made.".to_string()
            }
            Order::Reset(Some(target)) => match self.reset(target) {
                Err(_) if freed => format!("{target} is at home again."),
                done => done?,
            },
            Order::Set(target, given) => self.set(target, given, session, viewport)?,
        };
        self.keys = self.changed.model.input_map();
        Ok(done)
    }

    /// The pane that is all of the tool a target names.
    fn pane_named(&self, target: &str) -> Option<Panel> {
        let id = self.tool_named(target).ok()?;
        let tool = self.tools.iter().find(|t| t.info().id == id)?;
        match tool.windows() {
            [panel] => Some(*panel),
            _ => None,
        }
    }

    /// Has a pane dock at home or in a slot, where it is then whatever it
    /// was moved to before.
    pub fn berth(&mut self, session: &mut Session, panel: Panel, berth: Berth) {
        let slot = match berth {
            Berth::Slot(slot) => Some(slot),
            Berth::Home => None,
        };
        session.undocked.set_slot(panel, slot);
        let id = self.tools.iter().find(|t| t.windows() == [panel]);
        if let (Some(id), Some(_)) = (id.map(|t| t.info().id), slot) {
            let pieces = &mut self.changed.model.pieces;
            if let Some(change) = pieces.get_mut(id) {
                change.at = None;
            }
            pieces.retain(|_, c| *c != Change::default());
        }
    }

    /// The tool a target names, by its id or its name.
    fn tool_named(&self, name: &str) -> Said<&'static str> {
        let lower = name.trim().to_lowercase();
        let known = |id: &str, title: &str| {
            let plain = |t: &str| t.to_lowercase().replace(['_', '-'], " ");
            plain(id) == plain(&lower) || plain(title) == plain(&lower)
        };
        let windows = |t: &dyn ovrig_tools::Tool| {
            let mut panels = t.windows().iter();
            panels.any(|p| p.name() == lower || p.title().to_lowercase() == lower)
        };
        let tool = self.tools.iter().find(|t| {
            let info = t.info();
            known(info.id, info.name) || windows(t.as_ref())
        });
        match tool.map(|t| t.info().id) {
            Some(ASSISTANT) => {
                Err("The assistant's own console stays as it is: it is the way back.".into())
            }
            Some(id) => Ok(id),
            None => Err(format!(
                "There is no panel {name:?}. change_ui alone lists what there is."
            )),
        }
    }

    /// The key of `tool/label` in the model: the label as the app has it,
    /// by that or by what it was renamed to.
    fn control_named(&self, tool: &str, label: &str, viewport: &Viewport) -> Said<String> {
        let lower = label.trim().to_lowercase();
        let pieces = &self.changed.model.pieces;
        let key = format!("{tool}/{lower}");
        if pieces.contains_key(&key) {
            return Ok(key);
        }
        let renamed = pieces.iter().find(|(name, change)| {
            let now = change.label.as_ref().map(|l| l.to_lowercase());
            name.starts_with(&format!("{tool}/")) && now.as_ref() == Some(&lower)
        });
        if let Some((name, _)) = renamed {
            return Ok(name.clone());
        }
        let there = self.labels(tool, viewport);
        if there.contains(&lower) {
            return Ok(key);
        }
        let some: Vec<String> = there.into_iter().take(40).collect();
        Err(match some.is_empty() {
            true => format!("{tool} shows nothing now: open it first."),
            false => format!("{tool} has no {label:?}. It shows: {}.", some.join(", ")),
        })
    }

    /// The labels a tool has on show.
    fn labels(&self, tool: &str, viewport: &Viewport) -> BTreeSet<String> {
        let list = viewport.shown();
        let range = match tool {
            VIEWPORT | TIMELINE => 0..0,
            _ => self.changed.drawn.get(tool).map_or(0..0, |d| d.0.clone()),
        };
        let range = range.start..range.end.min(list.prims.len());
        let mut out: BTreeSet<String> = range.map(|i| words(list, i).to_lowercase()).collect();
        let windows = self.tools.iter().find(|t| t.info().id == tool);
        for panel in windows.map_or(&[][..], |t| t.windows()) {
            let labels = self.changed.window_labels.get(panel);
            out.extend(labels.into_iter().flatten().cloned());
        }
        out.remove("");
        out
    }

    fn reset(&mut self, target: &str) -> Said<String> {
        let model = &mut self.changed.model;
        let had = match target.split_once('/') {
            Some(("menu", id)) => model.menu.remove(id).is_some(),
            Some(("theme", name)) => model.theme.remove(name).is_some(),
            Some(("key", key)) => {
                let chord = ovrig_tools::hand::chord(key).ok_or("There is no such key.")?;
                model.keys.remove(&chord).is_some()
            }
            Some((VIEWPORT, _)) => model.pieces.remove(target).is_some(),
            _ if target == TIMELINE => model.pieces.remove(target).is_some(),
            Some((tool, label)) => {
                let tool = self.tool_named(tool)?;
                let lower = label.to_lowercase();
                let pieces = &mut self.changed.model.pieces;
                let before = pieces.len();
                pieces.retain(|name, change| {
                    let now = change.label.as_ref().map(|l| l.to_lowercase());
                    let ours = name.strip_prefix(tool).and_then(|n| n.strip_prefix('/'));
                    ours.is_none_or(|l| l != lower && now.as_ref() != Some(&lower))
                });
                pieces.len() < before
            }
            None => {
                // A panel with all that is on it.
                let tool = self.tool_named(target)?;
                let pieces = &mut self.changed.model.pieces;
                let before = pieces.len();
                pieces.retain(|name, _| name.split('/').next() != Some(tool));
                pieces.len() < before
            }
        };
        match had {
            true => Ok(format!("{target} is as it was made.")),
            false => Err(format!("{target} was not changed.")),
        }
    }

    /// What a command given in words runs: its id, or a key whose meaning it
    /// takes over.
    fn action_named(&self, command: &str, session: &Session) -> Said<Action> {
        if let Some(key) = command.strip_prefix("key/") {
            let chord = ovrig_tools::hand::chord(key).ok_or("There is no such key.")?;
            let map = InputMap::default();
            let action = map.action_for_key(&chord).cloned();
            return action.ok_or_else(|| format!("{key} does nothing."));
        }
        let known =
            self.commands(session).iter().any(|(id, _)| id == command) || has_hotkey(command);
        // One of a tool that is not in this workspace is one all the same.
        let tool = command.split_once('.').map(|(tool, _)| tool);
        let tools = || self.tools.iter().any(|t| Some(t.info().id) == tool);
        if !known && !tools() {
            return Err(format!(
                "There is no command {command:?}: list_ui lists them."
            ));
        }
        Ok(match command {
            ovrig_viewport::UNDO => Action::Undo,
            ovrig_viewport::REDO => Action::Redo,
            FRAME => Action::FrameSelection,
            id => Action::Tool(id.to_string()),
        })
    }

    fn set(
        &mut self,
        target: &str,
        given: &Given,
        session: &mut Session,
        viewport: &Viewport,
    ) -> Said<String> {
        let only = |allowed: &[&str]| -> Said<()> {
            let has = [
                ("hide", given.hide.is_some()),
                ("label", given.label.is_some()),
                ("color", given.color.is_some()),
                ("x", given.x.is_some()),
                ("y", given.y.is_some()),
                ("side", given.side.is_some()),
                ("scale", given.scale.is_some()),
                ("under", given.under.is_some()),
                ("place", given.place.is_some()),
                ("command", given.command.is_some()),
            ];
            match has.iter().find(|(n, has)| *has && !allowed.contains(n)) {
                Some((name, _)) => Err(format!(
                    "{target} has no {name}. It takes {}.",
                    allowed.join(", ")
                )),
                None => Ok(()),
            }
        };
        let done = Ok(format!(
            "{target} is changed, until the app closes. The user's /ui reset undoes it."
        ));
        match target.split_once('/') {
            Some(("theme", name)) => {
                only(&["color"])?;
                let name = THEME
                    .iter()
                    .find(|n| **n == name)
                    .ok_or_else(|| format!("There is no colour {name:?}: {}.", THEME.join(", ")))?;
                let color = given.color.ok_or("color is missing, such as #ff8800.")?;
                self.changed.model.theme.insert(name, color);
                return done;
            }
            Some(("key", key)) => {
                only(&["command", "hide"])?;
                let chord = ovrig_tools::hand::chord(key)
                    .ok_or_else(|| format!("There is no key {key:?}."))?;
                let map = InputMap::default();
                let console = matches!(map.action_for_key(&chord),
                    Some(Action::Tool(id)) if id.starts_with(ASSISTANT));
                if console || chord == KeyChord::plain("escape") {
                    return Err(format!("{key} stays as it is: it is the way back."));
                }
                let action = match &given.command {
                    Some(command) => Some(self.action_named(command, session)?),
                    None if given.hide == Some(true) => None,
                    None => return self.reset(target),
                };
                self.changed.model.keys.insert(chord, action);
                return done;
            }
            Some(("menu", id)) => return self.set_menu(id, given, session, only, done),
            _ => {}
        }
        let view = target
            .strip_prefix(VIEWPORT)
            .and_then(|t| t.strip_prefix('/'));
        let key = if let Some(name) = view {
            only(&["hide", "x", "y"])?;
            if !VIEW.contains(&name) {
                return Err(format!("The viewport has: {}.", VIEW.join(", ")));
            }
            target.to_string()
        } else if target == TIMELINE {
            if given.x.is_some() || given.y.is_some() {
                return Err("The timeline docks along a side of the window: give side (left, right, top or bottom), not x and y.".into());
            }
            only(&["hide", "scale", "side"])?;
            return self.set_timeline(given, done);
        } else if let Some((tool, label)) = target.split_once('/') {
            only(&["hide", "label", "color", "x", "y"])?;
            let tool = self.tool_named(tool)?;
            self.control_named(tool, label, viewport)?
        } else {
            only(&["hide", "x", "y", "side", "scale"])?;
            let id = self.tool_named(target)?;
            if let Some(panel) = self.pane_named(target) {
                if let Some(side) = given.side {
                    // A pane docks there, and the others make room.
                    let slot = Slot::named(side.name()).ok_or("There is no such side.")?;
                    session.undocked.dock(panel);
                    self.berth(session, panel, Berth::Slot(slot));
                    if given.hide.is_none() && given.scale.is_none() {
                        return done;
                    }
                } else if given.x.is_some() || given.y.is_some() {
                    session.undocked.set_slot(panel, None);
                }
            }
            id.to_string()
        };
        if let Some(scale) = given.scale {
            if !(SCALES.0..=SCALES.1).contains(&scale) {
                return Err(format!("scale is {} to {}.", SCALES.0, SCALES.1));
            }
        }
        let tool = key.split('/').next().unwrap_or_default();
        let pane = viewport.rect;
        // A panel keeps the one that is not given.
        let claims = self.changed.drawn.get(key.as_str()).map(|d| &d.1);
        let now = claims.and_then(|c| c.first()).map(|c| c.min);
        // x and y are of the window, as look_ui tells them; a side is the
        // viewport's, and a panel is kept in it, so its far side is 1.
        let room = match self.window.width() > 0.0 {
            true => self.window,
            false => pane,
        };
        let given_x = given.x.map(|x| room.min.x + x * room.width());
        let given_y = given.y.map(|y| room.min.y + y * room.height());
        let (x, y) = match given.side {
            Some(Side::Left) => (Some(pane.min.x), given_y),
            Some(Side::Right) => (Some(pane.max.x), given_y),
            Some(Side::Top) => (given_x, Some(pane.min.y)),
            Some(Side::Bottom) => (given_x, Some(pane.max.y)),
            None => (given_x, given_y),
        };
        let spot = match (x, y) {
            _ if given.side.is_some() && self.pane_named(target).is_some() => (None, None),
            (Some(x), None) if now.is_some() => (Some(x), now.map(|n| n.y)),
            (None, Some(y)) if now.is_some() => (now.map(|n| n.x), Some(y)),
            given => given,
        };
        let spot = match spot {
            (None, None) => None,
            (Some(x), Some(y)) => {
                let at = Vec2::new(x, y);
                Some(match key.contains('/') && view.is_none() {
                    false => Vec2::new(
                        (at.x - pane.min.x) / pane.width(),
                        ((at.y - pane.min.y) / pane.height()).min(1.0),
                    ),
                    true => {
                        let claims = self.changed.drawn.get(tool).map(|d| &d.1);
                        let now = claims.and_then(|c| c.first()).ok_or_else(|| {
                            format!("{tool} is not in the viewport now: open it there first.")
                        })?;
                        let scale = self.changed.model.pieces.get(tool);
                        let scale = scale.and_then(|c| c.scale).unwrap_or(1.0);
                        Vec2::new((at.x - now.min.x) / scale, (at.y - now.min.y) / scale)
                    }
                })
            }
            _ => return Err("x and y go together.".into()),
        };
        let change: &mut Change = self.changed.model.pieces.entry(key).or_default();
        if let Some(hide) = given.hide {
            change.hide = hide;
        }
        change.label = given.label.clone().or(change.label.take());
        change.color = given.color.or(change.color);
        change.at = spot.or(change.at);
        change.scale = given.scale.or(change.scale);
        self.changed
            .model
            .pieces
            .retain(|_, c| *c != Change::default());
        done
    }

    /// Docks, sizes, hides or shows the app's own timeline. It keeps all it
    /// does wherever it is; down the left or the right its first frame is at
    /// the top.
    fn set_timeline(&mut self, given: &Given, done: Said<String>) -> Said<String> {
        if let Some(scale) = given.scale {
            if !(SCALES.0..=SCALES.1).contains(&scale) {
                return Err(format!("scale is {} to {}.", SCALES.0, SCALES.1));
            }
        }
        let pieces = &mut self.changed.model.pieces;
        let change: &mut Change = pieces.entry(TIMELINE.to_string()).or_default();
        if let Some(hide) = given.hide {
            change.hide = hide;
        }
        change.scale = given.scale.or(change.scale);
        // Along the bottom is where it starts.
        change.side = match given.side {
            Some(Side::Bottom) => None,
            Some(side) => Some(side),
            None => change.side,
        };
        pieces.retain(|_, c| *c != Change::default());
        let Some(side) = given.side else {
            return done;
        };
        let (place, way) = match side {
            Side::Left => ("down the left", "top to bottom"),
            Side::Right => ("down the right", "top to bottom"),
            Side::Top => ("across the top", "left to right"),
            Side::Bottom => ("across the bottom", "left to right"),
        };
        Ok(format!(
            "The timeline now runs {place} of the window, its frames {way}, and the viewport made room for it. Its keys, scrubbing, range bar and playback are as they were. {}",
            done.unwrap_or_default()
        ))
    }

    fn set_menu(
        &mut self,
        id: &str,
        given: &Given,
        session: &Session,
        only: impl Fn(&[&str]) -> Said<()>,
        done: Said<String>,
    ) -> Said<String> {
        only(&["hide", "label", "under", "place", "command"])?;
        let ids = |items: &[ovrig_overlay::MenuItem]| {
            fn walk(items: &[ovrig_overlay::MenuItem], out: &mut BTreeSet<String>) {
                for item in items {
                    out.insert(item.id.clone());
                    walk(&item.children, out);
                }
            }
            let mut out = BTreeSet::new();
            walk(items, &mut out);
            out
        };
        let mut known = ids(&self.built_menu(session));
        known.extend(self.built_rows(session).into_iter().map(|r| r.id));
        let ours = self.changed.model.menu.get(id);
        let new = ours.is_some_and(|c| c.command.is_some());
        if given.command.is_none() && !new && !known.contains(id) {
            return Err(format!(
                "The menu has no {id:?} now. change_ui alone lists its items; a new one needs a command."
            ));
        }
        let under = match given.under.as_deref() {
            Some("top") => Some(String::new()),
            Some(ring) if known.contains(ring) && ring != id => Some(ring.to_string()),
            Some(ring) => return Err(format!("The menu has no ring {ring:?} now.")),
            None => None,
        };
        if let Some(command) = &given.command {
            if known.contains(id) {
                return Err(format!(
                    "{id} is the app's own: hide it, and add one with another name and that command."
                ));
            }
            let command = match self.action_named(command, session)? {
                Action::Undo | Action::Redo | Action::FrameSelection | Action::Tool(_) => command,
                _ => return Err("A menu item runs a command, not a key.".into()),
            };
            let entry = self.changed.model.menu.entry(id.to_string()).or_default();
            entry.command = Some(command.clone());
        }
        let menu = &mut self.changed.model.menu;
        let change = menu.entry(id.to_string()).or_default();
        if let Some(hide) = given.hide {
            change.hide = hide;
        }
        change.label = given.label.clone().or(change.label.take());
        change.under = under.or(change.under.take());
        change.place = given.place.or(change.place);
        menu.retain(|_, c| *c != MenuChange::default());
        // The wheel folds what is over its wedges under More.
        fn folded(items: &[ovrig_overlay::MenuItem], id: &str) -> bool {
            let most = ovrig_overlay::MAX_WEDGES;
            let at = items.iter().position(|i| i.id == id);
            (items.len() > most && at.is_some_and(|at| at + 1 >= most))
                || items.iter().any(|i| folded(&i.children, id))
        }
        let shown = given.command.as_deref().unwrap_or(id);
        if folded(&self.menu(session), shown) {
            return done.map(|said| {
                format!("{said} The ring is full, so it is under More there: a place from 0 to 6 puts it on the ring.")
            });
        }
        done
    }

    /// What there is to change, and what is changed.
    fn tell(&self, session: &Session, viewport: &Viewport) -> String {
        let model = &self.changed.model;
        let mut out = String::from("Changed now:\n");
        for (name, change) in &model.pieces {
            out += &format!("{name}: {}\n", said(change));
        }
        for (id, change) in &model.menu {
            out += &format!("menu/{id}: {change:?}\n");
        }
        for (chord, action) in &model.keys {
            let does = action.as_ref().map_or("nothing".into(), action_text);
            out += &format!("key/{} does {does}\n", chord_text(chord));
        }
        for name in model.theme.keys() {
            out += &format!("theme/{name}\n");
        }
        if model.is_empty() {
            out += "nothing\n";
        }
        out += "Panels (hide, x and y, side, scale), and on each tool/LABEL (hide, label, color, x and y):\n";
        let active = self.active(session);
        for tool in self.tools.iter().map(|t| t.info()) {
            if tool.id == ASSISTANT || !active.tools.contains(&tool.id) {
                continue;
            }
            let labels: Vec<String> = self.labels(tool.id, viewport).into_iter().collect();
            let shows = match labels.is_empty() {
                true => "not on show".to_string(),
                false => format!("shows {}", labels[..labels.len().min(30)].join(", ")),
            };
            out += &format!("{} - {}: {shows}\n", tool.id, tool.name);
        }
        out += "The viewport's own (hide, x and y): ";
        out += &VIEW.map(|v| format!("{VIEWPORT}/{v}")).join(", ");
        out += "\nThe app's own timeline, with its keys, range bar and playback (hide, scale, side: left or right runs its frames top to bottom): timeline\n";
        out += "Colours (color): ";
        out += &THEME.map(|t| format!("theme/{t}")).join(", ");
        out += "\nHotkeys (command, hide): key/CHORD, such as key/ctrl+d\n";
        out += "The marking menu (hide, label, under, place; with a command a new item):\n";
        fn walk(items: &[ovrig_overlay::MenuItem], above: &str, out: &mut String) {
            for item in items {
                *out += &format!("menu/{} - {above}{}\n", item.id, item.label);
                walk(&item.children, &format!("{above}{} > ", item.label), out);
            }
        }
        walk(&self.menu(session), "", &mut out);
        out
    }
}

fn said(change: &Change) -> String {
    let mut parts = Vec::new();
    if change.hide {
        parts.push("hidden".to_string());
    }
    if let Some(label) = &change.label {
        parts.push(format!("says {label:?}"));
    }
    if change.color.is_some() {
        parts.push("coloured".to_string());
    }
    if change.at.is_some() {
        parts.push("moved".to_string());
    }
    if let Some(scale) = change.scale {
        parts.push(format!("{scale} times its size"));
    }
    parts.join(", ")
}
