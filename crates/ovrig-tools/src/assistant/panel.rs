//! Panels the assistant builds for the user: sliders, switches and buttons
//! on the stage's own attributes and the app's own commands.
//!
//! A panel is data and not code. What it may hold is checked as it is
//! built, so nothing on it can do what the user could not do by hand. A
//! slider previews as it is dragged and each change is one undo step: a key
//! at the current frame when animating, a default in the rig workspaces.
//!
//! A panel works with the selection too: a button selects, a pick holds the
//! prim the user clicks next, and a slider, switch or button can be on the
//! avar of whatever is selected or picked, found again as that changes.
//!
//! And it works with all else the assistant does: a button makes any edit
//! of the stage (`edits`) or works the app's own UI (`do`), and a slider
//! can be on the camera or the time ([`Dial`]).

use super::json::Json;
use super::toolbox::{self, numbers, prim_at, settable, NEVER_RUN};
use super::{ops, Said};
use crate::avar::{tolerate_unavailable, write_time};
use crate::hand::{self, Dial};
use crate::remodel::{Order, Side};
use crate::{AppRequest, ToolContext};
use ovrig_core::{Command, Panel as Pane, SelectMode, Session, Transaction, Undocked};
use ovrig_input::Gesture;
use ovrig_overlay::{grip, theme};
use ovrig_scene::Scene;
use ovrig_types::draw::DrawList;
use ovrig_types::{font, PathId, Rect, Result, Rgba, Vec2};
use ovrig_viewport::Viewport;

/// The most panels open at once, and the most things on one.
const MOST_PANELS: usize = 4;
const MOST_ITEMS: usize = 14;
const WIDTH: f32 = 264.0;
/// How wide a slider that goes up and down is, and how high with no more
/// room to fill.
const COLUMN: f32 = 72.0;
const UPRIGHT: f32 = 180.0;
/// What a panel at a side leaves free of the pane above and under it: the
/// viewport's buttons are there.
const ENDS: (f32, f32) = (12.0, 60.0);
/// The grip every pane has across its top.
const HEAD: f32 = grip::HEIGHT;
const PAD: f32 = 10.0;
const SIZE: f32 = 13.0;
const DIM: Rgba = Rgba::new(0.58, 0.6, 0.64, 1.0);
const BACK: Rgba = Rgba::new(0.08, 0.09, 0.1, 0.96);
const BOX: Rgba = Rgba::new(1.0, 1.0, 1.0, 0.1);
const DARK: Rgba = Rgba::new(0.08, 0.09, 0.1, 1.0);

/// Which prim something on a panel is about.
#[derive(Clone, Debug, PartialEq)]
enum Whose {
    Prim(PathId),
    /// The lead of the selection, whatever that is now.
    Selected,
    /// What the pick with this label holds.
    Pick(String),
    /// No prim: one of the app's own numbers.
    App(Dial),
}

/// An attribute, and where it is now: invalid while nothing selected or
/// picked has it.
#[derive(Clone, Debug, PartialEq)]
struct Avar {
    whose: Whose,
    name: String,
    id: PathId,
}

/// What one thing on a panel is.
#[derive(Clone, Debug, PartialEq)]
enum What {
    Text,
    /// A value, to read.
    Value(Avar),
    Slider {
        attribute: Avar,
        low: f64,
        high: f64,
        /// It goes up and down.
        upright: bool,
    },
    Switch {
        attribute: Avar,
        off: f64,
        on: f64,
    },
    Command(String),
    Set(Vec<(Avar, Vec<f64>)>),
    /// Edits the stage, as `edit_stage` does, with the paths in it found as
    /// it is pressed.
    Edit(Json),
    /// Works the app's own UI, one act after another, as `use_ui` does.
    Do(Json),
    /// Selects, and then runs a command on it when there is one.
    Select {
        prims: Vec<Whose>,
        mode: SelectMode,
        then: Option<String>,
    },
    /// Holds a prim: pressed, it takes the next one the user selects.
    Pick {
        prim: Option<PathId>,
        waiting: bool,
    },
}

#[derive(Clone, Debug, PartialEq)]
struct Item {
    label: String,
    what: What,
}

impl Item {
    fn height(&self) -> f32 {
        match self.what {
            What::Text | What::Value(_) => 20.0,
            What::Slider { upright: true, .. } => UPRIGHT,
            What::Slider { .. } => 38.0,
            What::Switch { .. } => 28.0,
            _ => 34.0,
        }
    }
}

impl Item {
    fn upright(&self) -> bool {
        matches!(self.what, What::Slider { upright: true, .. })
    }

    /// The picks it is on, by label.
    fn picks(&self) -> Vec<&str> {
        let all: Vec<&Whose> = match &self.what {
            What::Slider { attribute, .. } | What::Switch { attribute, .. } => {
                vec![&attribute.whose]
            }
            What::Value(avar) => vec![&avar.whose],
            What::Set(sets) => sets.iter().map(|(avar, _)| &avar.whose).collect(),
            What::Select { prims, .. } => prims.iter().collect(),
            What::Edit(given) | What::Do(given) => return named(given),
            _ => Vec::new(),
        };
        let label = |whose: &&Whose| matches!(whose, Whose::Pick(_));
        all.into_iter()
            .filter(label)
            .map(|whose| match whose {
                Whose::Pick(label) => label.as_str(),
                _ => "",
            })
            .collect()
    }
}

/// Keys of an edit or an act whose text is never a path.
const WORDS: [&str; 5] = ["text", "name", "label", "value", "key"];

/// Splits `selected.avars:tx` or `pick:Target.avars:tx` into what it is
/// about and the rest; `None` for any other text.
fn stand_in(text: &str) -> Option<(Whose, &str)> {
    let (head, rest) = match text.find(['.', '/']) {
        Some(at) => text.split_at(at),
        None => (text, ""),
    };
    match head.strip_prefix("pick:") {
        Some(label) => Some((Whose::Pick(label.trim().to_string()), rest)),
        None => (head == "selected").then_some((Whose::Selected, rest)),
    }
}

/// Every text in `given` that may be a path, through `change`.
fn paths(given: &Json, change: &mut dyn FnMut(&str) -> Said<String>) -> Said<Json> {
    Ok(match given {
        Json::Str(text) => Json::Str(change(text)?),
        Json::Arr(items) => {
            let items: Said<Vec<Json>> = items.iter().map(|i| paths(i, change)).collect();
            Json::Arr(items?)
        }
        Json::Obj(members) => {
            let mut out = Vec::new();
            for (key, value) in members {
                let word = WORDS.contains(&key.as_str());
                let value = if word {
                    value.clone()
                } else {
                    paths(value, change)?
                };
                out.push((key.clone(), value));
            }
            Json::Obj(out)
        }
        other => other.clone(),
    })
}

/// The labels of the picks an edit or an act names.
fn named(given: &Json) -> Vec<&str> {
    match given {
        Json::Str(text) => {
            let label = text.strip_prefix("pick:").map(|t| t.split(['.', '/']));
            let label = label.and_then(|mut parts| parts.next());
            label.map(str::trim).into_iter().collect()
        }
        Json::Arr(items) => items.iter().flat_map(named).collect(),
        Json::Obj(members) => members
            .iter()
            .filter(|(key, _)| !WORDS.contains(&key.as_str()))
            .flat_map(|(_, value)| named(value))
            .collect(),
        _ => Vec::new(),
    }
}

/// Whether what `given` is about is known only as it is pressed.
fn waits(given: &Json) -> bool {
    let mut found = false;
    let _ = paths(given, &mut |text| {
        found |= stand_in(text).is_some();
        Ok(String::new())
    });
    found
}

/// What the pick with a label holds.
fn held(picks: &[(String, PathId)], label: &str) -> Option<PathId> {
    picks.iter().find(|(l, _)| l == label).map(|(_, id)| *id)
}

#[derive(Clone, Debug)]
struct Panel {
    /// Which of the session's panes it is, as long as it is open.
    id: u8,
    title: String,
    items: Vec<Item>,
    at: Vec2,
    /// The user has put it somewhere.
    moved: bool,
    /// The side of the viewport it is at.
    side: Option<Side>,
    /// It has the frame of the app's own panes: the grip and the x. Without
    /// it there is nothing to pull it out by.
    framed: bool,
}

impl Panel {
    fn pane(&self) -> Pane {
        Pane::Built(self.id)
    }

    /// How high what is over the items is.
    fn head(&self) -> f32 {
        if self.framed {
            HEAD
        } else {
            PAD
        }
    }

    /// The prims its picks hold, by label.
    fn picks(&self) -> Vec<(String, PathId)> {
        let held = |item: &Item| match item.what {
            What::Pick { prim, .. } => Some((item.label.clone(), prim?)),
            _ => None,
        };
        self.items.iter().filter_map(held).collect()
    }

    fn picked(&self, label: &str) -> Option<PathId> {
        held(&self.picks(), label)
    }

    /// A panel with sliders that go up and down is no wider than they and a
    /// short line need.
    fn width(&self) -> f32 {
        let most = self
            .groups()
            .iter()
            .filter(|g| g[0].upright())
            .map(|g| g.len())
            .max();
        let Some(most) = most else {
            return WIDTH;
        };
        let rest = !self.items.iter().all(Item::upright);
        (COLUMN * most as f32).max(if rest { COLUMN * 2.0 } else { 0.0 }) + 2.0 * PAD
    }

    fn height(&self) -> f32 {
        let groups = self.groups();
        self.head() + groups.iter().map(|g| g[0].height()).sum::<f32>() + PAD
    }

    /// The items by row: sliders that go up and down are next to each other.
    fn groups(&self) -> Vec<&[Item]> {
        self.items
            .chunk_by(|a, b| a.upright() && b.upright())
            .collect()
    }

    /// Where it is, in words.
    fn whereabouts(&self) -> String {
        let side = self.side.map(|s| format!(", at the {} side", s.name()));
        side.unwrap_or_default()
    }

    /// Its place in the pane: under the console while that is down, until
    /// it has been moved.
    fn rect(&self, pane: Rect, top: f32) -> Rect {
        let (width, height) = (self.width(), self.height());
        let y = if self.moved {
            self.at.y
        } else {
            self.at.y.max(top + 12.0)
        };
        let x = self.at.x.min(pane.max.x - width).max(pane.min.x);
        let y = y.min(pane.max.y - height).max(pane.min.y);
        Rect::from_xywh(x, y, width, height)
    }

    /// Its place at a side, `used` of which others have: all along it, so a
    /// slider there is as long as the side is.
    fn beside(&self, side: Side, pane: Rect, top: f32, used: f32) -> Rect {
        let top = top.max(pane.min.y);
        match side {
            Side::Left | Side::Right => {
                let width = self.width().min(pane.width());
                let y = top + ENDS.0;
                let room = pane.max.y - ENDS.1 - y;
                let height = match self.items.iter().any(Item::upright) {
                    true => room.max(self.height()),
                    false => self.height(),
                };
                let x = match side {
                    Side::Left => (pane.min.x + used).min(pane.max.x - width),
                    _ => (pane.max.x - used - width).max(pane.min.x),
                };
                let y = y.min(pane.max.y - height).max(pane.min.y);
                Rect::from_xywh(x, y, width, height)
            }
            Side::Top | Side::Bottom => {
                let height = self.height();
                let y = match side {
                    Side::Top => top + used,
                    _ => pane.max.y - used - height,
                };
                let y = y.min(pane.max.y - height).max(pane.min.y);
                Rect::from_xywh(pane.min.x, y, pane.width(), height)
            }
        }
    }

    /// The items, each with its place. Sliders that go up and down share
    /// what height is left over. In a place with less height than they
    /// need, they are in as many columns as fit them; what is left over
    /// even so is not there.
    fn rows(&self, rect: Rect) -> Vec<(&Item, Rect)> {
        let groups = self.groups();
        let room = rect.height() - self.head() - PAD + 0.5;
        // How many columns they take at this height.
        let columns = |room: f32| {
            let (mut columns, mut used) = (1, 0.0);
            for group in &groups {
                let height = group[0].height();
                if used > 0.0 && used + height > room {
                    columns += 1;
                    used = 0.0;
                }
                used += height;
            }
            columns
        };
        let most = ((rect.width() / COLUMN / 1.5) as usize).max(1);
        let columns = columns(room).min(most);
        let tall = groups.iter().filter(|g| g[0].upright()).count().max(1);
        let spare = match columns {
            1 => (rect.height() - self.height()).max(0.0) / tall as f32,
            _ => 0.0,
        };
        let wide = (rect.width() - PAD) / columns as f32 - PAD;
        let top = rect.min.y + self.head();
        let (mut left, mut y, mut column) = (rect.min.x + PAD, top, 1);
        let mut out = Vec::new();
        for group in groups {
            let grow = if group[0].upright() { spare } else { 0.0 };
            let height = group[0].height() + grow;
            if y > top && y + height > top + room && column < columns {
                (left, y, column) = (left + wide + PAD, top, column + 1);
            }
            if y + height > rect.max.y + 1.0 {
                break;
            }
            let each = wide / group.len() as f32;
            for (i, item) in group.iter().enumerate() {
                let x = left + each * i as f32;
                out.push((item, Rect::from_xywh(x, y, each, height)));
            }
            y += height;
        }
        out
    }
}

/// The bar of a slider.
fn bar(row: Rect, upright: bool) -> Rect {
    match upright {
        true => Rect::from_xywh(
            (row.min.x + row.max.x) / 2.0 - 2.0,
            row.min.y + 30.0,
            4.0,
            row.height() - 62.0,
        ),
        false => Rect::from_xywh(row.min.x, row.min.y + 26.0, row.width(), 4.0),
    }
}

/// Whether a slider that goes up and down has its least at the top: time
/// runs down as a page does, and all else grows upwards.
fn falls(avar: &Avar) -> bool {
    matches!(
        avar.whose,
        Whose::App(Dial::Frame | Dial::Start | Dial::End)
    )
}

fn close_box(rect: Rect) -> Rect {
    grip::close(grip::split(rect).0)
}

/// Nowhere: the place of a panel that is not in the window at hand.
const AWAY: Rect = Rect {
    min: Vec2 { x: -1e6, y: -1e6 },
    max: Vec2 { x: -1e6, y: -1e6 },
};

/// A drag on a panel, by the panel's place in the list.
#[derive(Clone, Copy, Debug)]
enum Held {
    Slider {
        panel: usize,
        item: usize,
    },
    /// Anywhere else on it: kept from the scene behind.
    Nothing,
}

/// The panels that are open.
#[derive(Default)]
pub struct Panels {
    open: Vec<Panel>,
    held: Option<Held>,
    /// The bottom of the console, which new panels keep clear of.
    top: f32,
    /// The lead and the stage's structure the avars were last found for.
    found: Option<(Option<PathId>, u64)>,
    /// What the app's dials are, and what they are to be.
    dials: Vec<(Dial, f64)>,
    turned: Vec<(Dial, f64)>,
    /// The panels in windows of their own, and the places of those in
    /// slots.
    out: Vec<Pane>,
    slotted: Vec<(Pane, Rect)>,
    /// The window at hand: the main one, or a panel's.
    window: Option<Pane>,
}

/// Takes a pane out of its window or its slot.
fn go_home(panels: &mut Undocked, pane: Pane) {
    panels.dock(pane);
    panels.set_slot(pane, None);
}

fn word<'a>(item: &'a Json, key: &str) -> Option<&'a str> {
    item.get(key).str().filter(|w| !w.trim().is_empty())
}

fn number(item: &Json, key: &str) -> Option<f64> {
    let value = item.get(key);
    let given = value.num().or_else(|| value.str()?.trim().parse().ok());
    given.filter(|n: &f64| n.is_finite())
}

/// A prim by its path, the word `selected`, or `pick:` and a pick's label.
fn whose(scene: &mut dyn Scene, text: &str) -> Said<Whose> {
    let text = text.trim();
    if text.eq_ignore_ascii_case("selected") || text.eq_ignore_ascii_case("selection") {
        return Ok(Whose::Selected);
    }
    if let Some(label) = text.strip_prefix("pick:") {
        return Ok(Whose::Pick(label.trim().to_string()));
    }
    Ok(Whose::Prim(prim_at(scene, text)?.path))
}

fn mode(item: &Json) -> Said<SelectMode> {
    Ok(match word(item, "mode").unwrap_or("replace") {
        "replace" => SelectMode::Replace,
        "add" => SelectMode::Add,
        "toggle" => SelectMode::Toggle,
        "remove" => SelectMode::Remove,
        other => return Err(format!("there is no mode {other:?}.")),
    })
}

/// The attribute an item is on, by the prim's path and the avar's name.
fn attribute(scene: &mut dyn Scene, item: &Json, count: usize) -> Said<Avar> {
    let path = word(item, "path").ok_or("path is missing.")?;
    if path == "app" {
        let name = word(item, "name").ok_or("name is missing, such as view.yaw.")?;
        return Ok(Avar {
            whose: Whose::App(Dial::named(name)?),
            name: name.to_string(),
            id: PathId::INVALID,
        });
    }
    if !path.starts_with('/') {
        let (path, name) = match word(item, "name") {
            Some(name) => (path, name),
            None => path
                .rsplit_once('.')
                .ok_or("name is missing: the avar or attribute, such as ty.")?,
        };
        let whose = whose(scene, path)?;
        return Ok(Avar {
            whose,
            name: name.to_string(),
            id: PathId::INVALID,
        });
    }
    let name = word(item, "name")
        .or_else(|| path.split_once('.').map(|(_, name)| name))
        .ok_or("name is missing: the avar or attribute, such as ty.")?;
    let prim = path.split('.').next().unwrap_or(path);
    let name = name.rsplit('.').next().unwrap_or(name);
    let id = settable(scene, &format!("{prim}.{name}"), count)?;
    Ok(Avar {
        whose: Whose::Prim(prim_at(scene, prim)?.path),
        name: name.to_string(),
        id,
    })
}

fn now(scene: &dyn Scene, dials: &[(Dial, f64)], avar: &Avar) -> Option<f64> {
    if let Whose::App(dial) = avar.whose {
        return dials.iter().find(|(d, _)| *d == dial).map(|(_, v)| *v);
    }
    if !avar.id.is_valid() {
        return None;
    }
    scene.attribute_value(avar.id)?.first().copied()
}

/// The items of a list, which a small model writes as text at times, or
/// as the one thing that would be on it.
fn listed(item: &Json, key: &str) -> Said<Json> {
    let given = item.get(key);
    let parsed = match given.str() {
        Some(text) => Json::parse(text).map_err(|e| format!("{key}: {e}"))?,
        None => given.clone(),
    };
    Ok(match parsed {
        Json::Obj(_) => vec![parsed].into(),
        other => other,
    })
}

fn read(ctx: &mut ToolContext<'_>, item: &Json) -> Said<Item> {
    let scene = &mut *ctx.scene;
    let kind =
        word(item, "kind").ok_or("kind is missing: slider, switch, button, pick or text.")?;
    let label = word(item, "label").or(word(item, "name")).unwrap_or("");
    let label: String = super::plain(label).trim().chars().take(80).collect();
    let what = match kind {
        "text" if word(item, "path").is_some() => What::Value(attribute(scene, item, 1)?),
        "text" => What::Text,
        "slider" => {
            let attribute = attribute(scene, item, 1)?;
            let (low, high) = match (number(item, "min"), number(item, "max")) {
                (low, high) if matches!(attribute.whose, Whose::App(_)) => {
                    let Whose::App(dial) = attribute.whose else {
                        return Err("path is missing.".into());
                    };
                    // The shot's frames are known, and a model guesses them.
                    let span = dial.span(ctx.session);
                    match dial {
                        Dial::Frame | Dial::Start | Dial::End => span,
                        _ => (low.unwrap_or(span.0), high.unwrap_or(span.1)),
                    }
                }
                (low, high) => {
                    // What will be selected is not known yet.
                    let least = if attribute.id.is_valid() { 1.0 } else { 10.0 };
                    let reach = now(scene, &[], &attribute)
                        .map_or(least, |v| v.abs() * 2.0)
                        .max(least);
                    (low.unwrap_or(-reach), high.unwrap_or(reach))
                }
            };
            if low >= high {
                return Err(format!("min {low} is not under max {high}."));
            }
            let given = item.get("vertical");
            let upright = given.bool().unwrap_or(given.str() == Some("true"));
            What::Slider {
                attribute,
                low,
                high,
                upright,
            }
        }
        "switch" | "toggle" => What::Switch {
            attribute: attribute(scene, item, 1)?,
            off: number(item, "off").unwrap_or(0.0),
            on: number(item, "on").unwrap_or(1.0),
        },
        "pick" => What::Pick {
            prim: match word(item, "path").filter(|p| p.starts_with('/')) {
                Some(path) => Some(prim_at(scene, path)?.path),
                None => None,
            },
            waiting: false,
        },
        "button"
            if ["select", "sets", "edits", "do"]
                .iter()
                .filter(|key| !item.get(key).is_null() && !item.get(key).items().is_empty())
                .count()
                > 1 =>
        {
            return Err("a button has one of sets, select, edits and do.".into());
        }
        "button" if !item.get("edits").is_null() => {
            let edits = listed(item, "edits")?;
            if edits.items().is_empty() {
                return Err("edits is an empty list.".into());
            }
            for edit in edits.items() {
                // What is selected or picked is not known yet, but what is
                // to be done with it is.
                let op = edit.get("op").str().unwrap_or("set");
                let first = ["set", "clear", "connect", "define", "remove", "active"];
                if !waits(edit) || !(first.contains(&op) || ops::fields(op).is_some()) {
                    toolbox::command(scene, edit, &mut Vec::new())?;
                }
            }
            What::Edit(edits)
        }
        "button" if !item.get("do").is_null() => {
            let acts = listed(item, "do")?;
            if acts.items().is_empty() {
                return Err("do is an empty list.".into());
            }
            for act in acts.items() {
                if !waits(act) {
                    hand::read(scene, act)?;
                }
            }
            What::Do(acts)
        }
        "button" if !item.get("select").is_null() => {
            let given = item.get("select");
            let one = given.str().into_iter();
            let many = given.items().iter().filter_map(Json::str);
            let mut prims = Vec::new();
            for path in one.chain(many).filter(|p| !p.trim().is_empty()) {
                prims.push(whose(scene, path)?);
            }
            let then = word(item, "command");
            if let Some(command) = then.filter(|c| NEVER_RUN.contains(c)) {
                return Err(format!("{command} is for the user to run."));
            }
            What::Select {
                prims,
                mode: mode(item)?,
                then: then.map(str::to_string),
            }
        }
        "button" => match (word(item, "command"), item.get("sets").items()) {
            (Some(command), []) if NEVER_RUN.contains(&command) => {
                return Err(format!("{command} is for the user to run."));
            }
            (Some(command), []) => What::Command(command.to_string()),
            (None, sets) if !sets.is_empty() => {
                let mut values = Vec::new();
                for set in sets {
                    let value = numbers(set).ok_or("each of sets has a value.")?;
                    values.push((attribute(scene, set, value.len())?, value));
                }
                What::Set(values)
            }
            _ => {
                return Err(
                    "a button has a command or sets, one of them, or select, edits or do.".into(),
                )
            }
        },
        other => return Err(format!("there is no kind {other:?}.")),
    };
    if label.is_empty() {
        return Err("label is missing.".into());
    }
    Ok(Item { label, what })
}

impl Panels {
    /// Builds a panel, in place of one with its title. Returns the step in
    /// words.
    pub fn build(&mut self, ctx: &mut ToolContext<'_>, arguments: &Json) -> Said<String> {
        let title = word(arguments, "title").ok_or("title is missing.")?;
        let title: String = super::plain(title).trim().chars().take(40).collect();
        // A small model writes the list as text at times.
        let text = arguments.get("items").str().map(Json::parse);
        let listed = match &text {
            Some(parsed) => parsed.as_ref().map_err(|e| format!("items: {e}"))?,
            None => arguments.get("items"),
        };
        let given = listed.items();
        if given.is_empty() || given.len() > MOST_ITEMS {
            return Err(format!("A panel has 1 to {MOST_ITEMS} items."));
        }
        let mut items = Vec::new();
        for (i, item) in given.iter().enumerate() {
            items.push(read(ctx, item).map_err(|why| format!("Item {}: {why}", i + 1))?);
        }
        for item in &items {
            for label in item.picks() {
                let there = |i: &Item| i.label == label && matches!(i.what, What::Pick { .. });
                if !items.iter().any(there) {
                    return Err(format!(
                        "pick:{label} is for an item of kind pick with the label {label}, and there is none."
                    ));
                }
            }
        }
        let count = items.len();
        let side = match word(arguments, "side") {
            Some(side) => Some(Side::named(side)?),
            None => None,
        };
        let framed = arguments.get("frame").bool();
        self.held = None;
        self.found = None;
        if let Some(old) = self.open.iter_mut().find(|p| p.title == title) {
            // What the user has picked stays picked.
            for item in &mut items {
                if let What::Pick { prim, .. } = &mut item.what {
                    *prim = prim.or_else(|| old.picked(&item.label));
                }
            }
            old.items = items;
            old.framed = framed.unwrap_or(old.framed);
            if side.is_some() {
                old.side = side;
                go_home(&mut ctx.session.undocked, old.pane());
            }
            let place = old.whereabouts();
            return Ok(format!("Changed the panel {title} ({count} items){place}"));
        }
        if self.open.len() >= MOST_PANELS {
            return Err(format!(
                "{MOST_PANELS} panels are open already: {}. Close one first.",
                self.titles()
            ));
        }
        let across = (WIDTH + 12.0) * self.open.len() as f32;
        let free = |id: &u8| self.open.iter().all(|p| p.id != *id);
        let id = (0..MOST_PANELS as u8).find(free).unwrap_or(0);
        // Nothing of a closed one's is this one's.
        ctx.session.undocked.forget(Pane::Built(id));
        self.open.push(Panel {
            id,
            framed: framed.unwrap_or(true),
            title,
            items,
            at: Vec2::new(16.0 + across, 48.0),
            moved: false,
            side,
        });
        let panel = &self.open[self.open.len() - 1];
        Ok(format!(
            "Built the panel {} ({count} items){}",
            panel.title,
            panel.whereabouts()
        ))
    }

    /// Keeps up with the selection: a pick that waits takes its lead, and
    /// what is on the selected or the picked prim finds its attribute.
    pub fn follow(&mut self, ctx: &mut ToolContext<'_>) {
        let lead = ctx.session.selection.lead();
        if let Some(lead) = lead {
            for item in self.open.iter_mut().flat_map(|p| &mut p.items) {
                if let What::Pick { prim, waiting } = &mut item.what {
                    if std::mem::take(waiting) {
                        *prim = Some(lead);
                        self.found = None;
                    }
                }
            }
        }
        let key = Some((lead, ctx.session.structure_epoch));
        if self.open.is_empty() || self.found == key {
            return;
        }
        self.found = key;
        for panel in &mut self.open {
            let picks = panel.picks();
            let mut find = |avar: &mut Avar, count: usize| {
                let prim = match &avar.whose {
                    Whose::Prim(_) | Whose::App(_) => return,
                    Whose::Selected => lead,
                    Whose::Pick(label) => held(&picks, label),
                };
                let path = prim.and_then(|p| ctx.scene.path_text(p).ok());
                avar.id = path
                    .and_then(|p| settable(ctx.scene, &format!("{p}.{}", avar.name), count).ok())
                    .unwrap_or(PathId::INVALID);
            };
            for item in &mut panel.items {
                match &mut item.what {
                    What::Slider { attribute, .. } | What::Switch { attribute, .. } => {
                        find(attribute, 1);
                    }
                    What::Value(avar) => find(avar, 1),
                    What::Set(sets) => {
                        for (avar, values) in sets {
                            find(avar, values.len());
                        }
                    }
                    _ => {}
                }
            }
        }
    }

    /// Turns the app's dials as the sliders say, and reads them again for
    /// the next frame.
    pub fn turn(&mut self, session: &mut Session, viewport: &mut Viewport) {
        for (dial, value) in self.turned.drain(..) {
            dial.set(value, session, viewport);
        }
        self.dials.clear();
        if !self.open.is_empty() {
            let now = Dial::ALL.map(|(_, dial)| (dial, dial.get(session, viewport)));
            self.dials.extend(now);
        }
    }

    /// Closes the panel with a title. Returns whether there was one.
    pub fn close(&mut self, title: &str) -> bool {
        let before = self.open.len();
        self.held = None;
        self.open.retain(|p| !p.title.eq_ignore_ascii_case(title));
        self.open.len() < before
    }

    /// Closes them all: their attributes are another stage's.
    pub fn clear(&mut self) {
        self.open.clear();
        self.held = None;
    }

    /// How many are open.
    pub fn count(&self) -> usize {
        self.open.len()
    }

    /// Whether a pane is one of these.
    pub fn shows(&self, pane: Pane) -> bool {
        self.open.iter().any(|p| p.pane() == pane)
    }

    /// The window of the panel with a title, when it is in one.
    pub fn window_of(&self, title: &str) -> Option<Pane> {
        let named = |p: &&Panel| p.title.eq_ignore_ascii_case(title.trim());
        let pane = self.open.iter().find(named)?.pane();
        self.out.contains(&pane).then_some(pane)
    }

    /// Works in a window from here: the main one, or a panel's.
    pub fn work_in(&mut self, window: Option<Pane>) {
        self.window = window;
    }

    /// Reads where the panels are docked from the session, and tells it
    /// their titles and which are gone.
    pub fn settle(&mut self, panels: &mut Undocked, pane: Rect) {
        for id in 0..MOST_PANELS as u8 {
            match self.open.iter().find(|p| p.id == id) {
                Some(panel) => {
                    if !panel.framed {
                        go_home(panels, panel.pane());
                    }
                    panels.set_title(panel.pane(), &panel.title);
                }
                None => panels.forget(Pane::Built(id)),
            }
        }
        let open = || self.open.iter().map(Panel::pane);
        self.out = open().filter(|p| panels.contains(*p)).collect();
        self.slotted = open()
            .filter_map(|p| Some((p, panels.placed(p, pane)?)))
            .collect();
    }

    /// Their titles.
    pub fn titles(&self) -> String {
        let titles: Vec<&str> = self.open.iter().map(|p| p.title.as_str()).collect();
        titles.join(", ")
    }

    /// What is on each, for the assistant to read.
    pub fn describe(&self, scene: &dyn Scene) -> String {
        let path = |id: PathId| scene.path_text(id).unwrap_or_default();
        let name = |avar: &Avar| match &avar.whose {
            Whose::Prim(_) => path(avar.id),
            Whose::Selected => format!("{} of the selected prim", avar.name),
            Whose::Pick(label) => format!("{} of pick:{label}", avar.name),
            Whose::App(_) => format!("{} of app", avar.name),
        };
        let mut out = String::new();
        for panel in &self.open {
            out += &format!("Panel {}{}:\n", panel.title, panel.whereabouts());
            for Item { label, what } in &panel.items {
                out += &match what {
                    What::Text => format!("  text {label}\n"),
                    What::Value(avar) => format!("  text {label}: {}\n", name(avar)),
                    What::Edit(edits) => format!("  button {label}: edits {edits}\n"),
                    What::Do(acts) => format!("  button {label}: does {acts}\n"),
                    What::Slider {
                        attribute,
                        low,
                        high,
                        ..
                    } => format!("  slider {label}: {} {low} to {high}\n", name(attribute)),
                    What::Switch { attribute, off, on } => {
                        format!("  switch {label}: {} {off} or {on}\n", name(attribute))
                    }
                    What::Command(id) => format!("  button {label}: {id}\n"),
                    What::Set(sets) => format!("  button {label}: sets {} values\n", sets.len()),
                    What::Select { prims, .. } => {
                        format!("  button {label}: selects {} prims\n", prims.len())
                    }
                    What::Pick { prim: None, .. } => format!("  pick {label}: nothing yet\n"),
                    What::Pick {
                        prim: Some(prim), ..
                    } => format!("  pick {label}: {}\n", path(*prim)),
                };
            }
        }
        out
    }

    /// Whether a panel is at `at`.
    pub fn holds(&self, pane: Rect, at: Vec2) -> bool {
        self.under(pane, at).is_some()
    }

    /// Where each panel is. Those at one side are next to each other.
    fn rects(&self, pane: Rect) -> Vec<Rect> {
        let mut taken = [0.0f32; 4];
        let place = |panel: &Panel| {
            let own = panel.pane();
            if let Some(window) = self.window {
                // The window's shell draws the grip, over its room.
                let mut whole = pane;
                whole.min.y -= HEAD;
                return if window == own { whole } else { AWAY };
            }
            if self.out.contains(&own) {
                return AWAY;
            }
            if let Some((_, slot)) = self.slotted.iter().find(|(p, _)| *p == own) {
                return *slot;
            }
            let Some(side) = panel.side else {
                return panel.rect(pane, self.top);
            };
            let used = &mut taken[side as usize];
            let rect = panel.beside(side, pane, self.top, *used);
            *used += 6.0
                + match side {
                    Side::Left | Side::Right => rect.width(),
                    Side::Top | Side::Bottom => rect.height(),
                };
            rect
        };
        self.open.iter().map(place).collect()
    }

    fn rect(&self, pane: Rect, panel: usize) -> Rect {
        self.rects(pane)[panel]
    }

    /// Whether `target` is one of these panels, or something on one.
    pub fn has(&self, target: &str) -> bool {
        let name = target.split('/').next().unwrap_or(target).trim();
        self.open.iter().any(|p| p.title.eq_ignore_ascii_case(name))
    }

    /// Changes one of these panels as `change_ui` is asked to, when `target`
    /// names one.
    pub fn change(
        &mut self,
        panels: &mut Undocked,
        pane: Rect,
        target: &str,
        given: &Order,
    ) -> Option<Said<String>> {
        let name = target.split('/').next().unwrap_or(target);
        let index = self
            .open
            .iter()
            .position(|p| p.title.eq_ignore_ascii_case(name.trim()))?;
        if target.contains('/') {
            return Some(Err(format!(
                "{name} is a panel you built: show_panel with its title and all of its items changes what is on it."
            )));
        }
        let rect = self.rect(pane, index);
        let panel = &mut self.open[index];
        let given = match given {
            Order::Set(_, given) => given,
            _ => {
                (panel.side, panel.moved) = (None, false);
                go_home(panels, panel.pane());
                return Some(Ok(format!("{name} is at the top left again.")));
            }
        };
        if given.hide.is_some() || given.color.is_some() || given.scale.is_some() {
            return Some(Err(format!(
                "{name} is a panel you built. It takes side, x, y and label; close_panel takes it away."
            )));
        }
        if let Some(label) = &given.label {
            panel.title = super::plain(label).chars().take(40).collect();
        }
        if given.side.is_some() || given.x.is_some() || given.y.is_some() {
            go_home(panels, panel.pane());
        }
        if given.side.is_some() {
            panel.side = given.side;
        } else if given.x.is_some() || given.y.is_some() {
            let along =
                |v: Option<f32>, lo: f32, size: f32, now: f32| v.map_or(now, |v| lo + v * size);
            panel.at = Vec2::new(
                along(given.x, pane.min.x, pane.width(), rect.min.x),
                along(given.y, pane.min.y, pane.height(), rect.min.y),
            );
            (panel.side, panel.moved) = (None, true);
        }
        self.held = None;
        let panel = &self.open[index];
        Some(Ok(format!(
            "Changed the panel {}{}",
            panel.title,
            panel.whereabouts()
        )))
    }

    fn under(&self, pane: Rect, at: Vec2) -> Option<usize> {
        let rects = self.rects(pane);
        // The last drawn is in front.
        (0..self.open.len()).rev().find(|i| rects[*i].contains(at))
    }

    /// Sets avars as one undo step, and the app's dials, which have none.
    fn put(&mut self, ctx: &mut ToolContext<'_>, label: String, sets: &[(Avar, Vec<f64>)]) {
        let mut rest = Vec::new();
        for (avar, values) in sets {
            match avar.whose {
                Whose::App(dial) => self.turned.extend(values.first().map(|v| (dial, *v))),
                _ => rest.push((avar.id, values.clone())),
            }
        }
        if !rest.is_empty() {
            Self::write(ctx, label, &rest);
        }
    }

    /// `given` with what is selected and picked now in it.
    fn aimed(&self, ctx: &mut ToolContext<'_>, panel: usize, given: &Json) -> Said<Json> {
        let picks = self.open[panel].picks();
        paths(given, &mut |text| {
            let Some((whose, rest)) = stand_in(text) else {
                return Ok(text.to_string());
            };
            let prim = match &whose {
                Whose::Pick(label) => {
                    held(&picks, label).ok_or_else(|| format!("{label} has no prim yet."))?
                }
                _ => ctx
                    .session
                    .selection
                    .lead()
                    .ok_or("Select a prim first: nothing was done.")?,
            };
            let path = ctx.scene.path_text(prim).map_err(|e| e.message)?;
            Ok(path + rest)
        })
    }

    fn write(ctx: &mut ToolContext<'_>, label: String, sets: &[(PathId, Vec<f64>)]) {
        if sets.iter().any(|(id, _)| !id.is_valid()) {
            let why = "Select or pick a prim that has it first: nothing was set.";
            ctx.session.said = Some(why.into());
            return;
        }
        let time = write_time(ctx.session);
        let commands = sets
            .iter()
            .map(|(attribute, values)| Command::SetValues {
                attribute: *attribute,
                time,
                values: values.clone(),
            })
            .collect();
        ctx.session.commit(Transaction { label, commands }, true);
    }

    /// The slider held, and its value with the pointer at `x`.
    fn slid(&self, pane: Rect, panel: usize, item: usize, at: Vec2) -> Option<(String, Avar, f64)> {
        let rect = self.rects(pane).get(panel).copied()?;
        let panel = self.open.get(panel)?;
        let (item, row) = panel.rows(rect).into_iter().nth(item)?;
        let What::Slider {
            attribute,
            low,
            high,
            upright,
        } = &item.what
        else {
            return None;
        };
        let (low, high) = (*low, *high);
        let bar = bar(row, *upright);
        let (t, long) = match upright {
            true => ((at.y - bar.min.y) / bar.height(), bar.height()),
            false => ((at.x - bar.min.x) / bar.width(), bar.width()),
        };
        let t = f64::from(t.clamp(0.0, 1.0));
        let t = if *upright && !falls(attribute) {
            1.0 - t
        } else {
            t
        };
        // As fine as a pixel of the bar, and no finer.
        let step = 10f64.powf(((high - low) / f64::from(long)).log10().floor());
        let value = ((low + t * (high - low)) / step).round() * step;
        Some((
            item.label.clone(),
            attribute.clone(),
            value.clamp(low, high),
        ))
    }

    /// Takes a gesture on a panel. Returns whether it did, and what a
    /// button pressed asks of the app, in order.
    pub fn gesture(
        &mut self,
        ctx: &mut ToolContext<'_>,
        gesture: &Gesture,
    ) -> Result<(bool, Vec<AppRequest>)> {
        let pane = ctx.view.rect;
        let (at, over) = match (gesture, self.held) {
            (Gesture::Drag { point, .. }, Some(held)) => (point.position, Some((held, false))),
            (Gesture::DragEnd { point, .. }, Some(held)) => (point.position, Some((held, true))),
            (Gesture::Cancel, Some(held)) => {
                self.held = None;
                if matches!(held, Held::Slider { .. }) {
                    tolerate_unavailable(ctx.scene.set_overrides(&[]))?;
                }
                return Ok((true, Vec::new()));
            }
            (Gesture::Tap { position, .. }, _) => (*position, None),
            (Gesture::DragBegin { point, .. }, _) => (point.position, None),
            (Gesture::Scroll { position, .. } | Gesture::MenuOpen { position, .. }, _) => {
                return Ok((self.holds(pane, *position), Vec::new()));
            }
            _ => return Ok((false, Vec::new())),
        };
        if let Some((held, over)) = over {
            match held {
                Held::Slider { panel, item } => {
                    if let Some((label, attribute, value)) = self.slid(pane, panel, item, at) {
                        let sets = [(attribute.id, vec![value])];
                        if let Whose::App(dial) = attribute.whose {
                            self.turned.push((dial, value));
                            if over {
                                self.held = None;
                            }
                            return Ok((true, Vec::new()));
                        }
                        if !attribute.id.is_valid() {
                            if over {
                                Self::write(ctx, String::new(), &sets);
                                self.held = None;
                            }
                            return Ok((true, Vec::new()));
                        }
                        // The preview stays until the stage holds the value.
                        tolerate_unavailable(ctx.scene.set_overrides(&sets))?;
                        if over {
                            Self::write(ctx, format!("Set {label}"), &sets);
                        }
                    }
                }
                Held::Nothing => {}
            }
            if over {
                self.held = None;
            }
            return Ok((true, Vec::new()));
        }
        let Some(index) = self.under(pane, at) else {
            return Ok((false, Vec::new()));
        };
        let tap = matches!(gesture, Gesture::Tap { .. });
        let panel = &self.open[index];
        let rect = self.rect(pane, index);
        if panel.framed && close_box(rect).contains(at) {
            if tap {
                self.open.remove(index);
            }
            self.held = (!tap).then_some(Held::Nothing);
            return Ok((true, Vec::new()));
        }
        let hit = panel
            .rows(rect)
            .into_iter()
            .enumerate()
            .find(|(_, (_, row))| row.contains(at))
            .map(|(i, (item, _))| (i, item.clone()));
        if !tap {
            self.held = Some(match hit {
                Some((
                    item,
                    Item {
                        what: What::Slider { .. },
                        ..
                    },
                )) => Held::Slider { panel: index, item },
                _ => Held::Nothing,
            });
            return Ok((true, Vec::new()));
        }
        let Some((place, Item { label, what })) = hit else {
            return Ok((true, Vec::new()));
        };
        match what {
            What::Text | What::Value(_) => {}
            What::Slider { .. } => {
                if let Some((_, attribute, value)) = self.slid(pane, index, place, at) {
                    self.put(ctx, format!("Set {label}"), &[(attribute, vec![value])]);
                }
            }
            What::Switch { attribute, off, on } => {
                let value = now(ctx.scene, &self.dials, &attribute).unwrap_or(off);
                let lit = (value - on).abs() < (value - off).abs();
                let value = if lit { off } else { on };
                self.put(ctx, format!("Switch {label}"), &[(attribute, vec![value])]);
            }
            What::Set(sets) => {
                self.put(ctx, label, &sets);
            }
            What::Edit(edits) => {
                let done = self.aimed(ctx, index, &edits).and_then(|edits| {
                    let label = label.as_str().into();
                    let edit = super::json::obj([("label", label), ("edits", edits)]);
                    toolbox::edit_stage(ctx, &edit)
                });
                if let Err(why) = done {
                    ctx.session.said = Some(why);
                }
            }
            What::Do(acts) => {
                let hands = self.aimed(ctx, index, &acts).and_then(|acts| {
                    let read = |act| hand::read(ctx.scene, act).map(AppRequest::Hand);
                    acts.items().iter().map(read).collect::<Said<Vec<_>>>()
                });
                match hands {
                    Ok(hands) => return Ok((true, hands)),
                    Err(why) => ctx.session.said = Some(why),
                }
            }
            What::Select { prims, mode, then } => {
                let picks = self.open[index].picks();
                let mut ids = Vec::new();
                for whose in &prims {
                    match whose {
                        Whose::Prim(id) => ids.push(*id),
                        Whose::Selected => ids.extend(ctx.session.selection.items()),
                        Whose::App(_) => {}
                        Whose::Pick(label) => match held(&picks, label) {
                            Some(id) => ids.push(id),
                            None => {
                                ctx.session.said = Some(format!("{label} has no prim yet."));
                                return Ok((true, Vec::new()));
                            }
                        },
                    }
                }
                ctx.session.selection.apply(mode, &ids);
                return Ok((true, then.map(AppRequest::Run).into_iter().collect()));
            }
            What::Pick { waiting, .. } => {
                for (i, panel) in self.open.iter_mut().enumerate() {
                    for (j, item) in panel.items.iter_mut().enumerate() {
                        if let What::Pick { waiting: w, .. } = &mut item.what {
                            *w = !waiting && (i, j) == (index, place);
                        }
                    }
                }
                if !waiting {
                    // So that the same prim can be picked again.
                    ctx.session.selection.apply(SelectMode::Replace, &[]);
                }
            }
            What::Command(id) => return Ok((true, vec![AppRequest::Run(id)])),
        }
        Ok((true, Vec::new()))
    }

    /// Where something is, for a script: `item:LABEL`, `close:TITLE` or
    /// `grip:TITLE`.
    pub fn target(&self, pane: Rect, what: &str) -> Option<Rect> {
        let (kind, name) = what.split_once(':')?;
        let rects = self.rects(pane);
        self.open
            .iter()
            .zip(rects)
            .find_map(|(panel, rect)| match kind {
                _ if rect == AWAY => None,
                "close" => (panel.title == name).then(|| close_box(rect)),
                "grip" => (panel.title == name && panel.framed && self.window.is_none())
                    .then(|| grip::split(rect).0),
                "item" => panel
                    .rows(rect)
                    .into_iter()
                    .find(|(item, _)| item.label == name)
                    .map(|(_, row)| row),
                _ => None,
            })
    }

    /// Draws those in the window at hand, in the frame every pane has, and
    /// returns where they are. In the main one it says they are docked
    /// there. `top` is the bottom of the console.
    pub fn draw(
        &mut self,
        list: &mut DrawList,
        scene: &dyn Scene,
        panels: &mut Undocked,
        pane: Rect,
        top: f32,
        layer: u32,
    ) -> Vec<Rect> {
        self.top = top;
        let mut rects = Vec::new();
        for (panel, rect) in self.open.iter().zip(self.rects(pane)) {
            if rect == AWAY {
                continue;
            }
            rects.push(rect);
            let own = panel.pane();
            if self.window.is_some() {
                list.rect(pane, 0.0, BACK, theme::NONE, layer);
            } else {
                list.rect(rect, 8.0, BACK, theme::LINE, layer);
            }
            if self.window.is_none() && panel.framed {
                let look = grip::Look {
                    title: &panel.title,
                    hot: panels.hot == Some(own),
                    lift: 0.0,
                    close: Some(panels.close_hot == Some(own)),
                };
                grip::draw(list, grip::split(rect).0, 8.0, &look, layer);
                panels.show_docked(own, rect, rect);
            }
            for (item, row) in panel.rows(rect) {
                draw_item(
                    list,
                    &|avar| now(scene, &self.dials, avar),
                    scene,
                    item,
                    row,
                    layer,
                );
            }
        }
        rects
    }
}

fn draw_item(
    list: &mut DrawList,
    now: &dyn Fn(&Avar) -> Option<f64>,
    scene: &dyn Scene,
    item: &Item,
    row: Rect,
    layer: u32,
) {
    let text = |list: &mut DrawList, x: f32, color: Rgba, text: &str| {
        list.text(Vec2::new(x, row.min.y + 4.0), SIZE, color, text, layer);
    };
    let fitted = |room: f32| font::fit(&item.label, room, SIZE);
    match &item.what {
        What::Text => text(list, row.min.x, DIM, &fitted(row.width())),
        What::Value(avar) => {
            let shown = now(avar).map_or("-".to_string(), |v| format!("{v:.3}"));
            let wide = font::width(&shown, SIZE);
            text(list, row.min.x, DIM, &fitted(row.width() - wide - 8.0));
            text(list, row.max.x - wide, theme::TEXT, &shown);
        }
        What::Slider {
            attribute,
            low,
            high,
            upright,
        } => {
            let value = now(attribute);
            // Its prim may be gone by now.
            let shown = value.map_or("-".to_string(), |v| {
                let digits = if high - low >= 100.0 { 1 } else { 2 };
                format!("{v:.digits$}")
            });
            let wide = font::width(&shown, SIZE);
            let bar = bar(row, *upright);
            let t = value.map(|v| ((v - low) / (high - low)).clamp(0.0, 1.0) as f32);
            if *upright {
                let middle = (row.min.x + row.max.x) / 2.0;
                let label = fitted(row.width() - 4.0);
                let x = middle - font::width(&label, SIZE) / 2.0;
                text(list, x, theme::TEXT, &label);
                let at = Vec2::new(middle - wide / 2.0, row.max.y - 20.0);
                list.text(at, SIZE, theme::TEXT, &shown, layer);
                list.rect(bar, 2.0, BOX, theme::NONE, layer);
                if let Some(t) = t {
                    let falls = falls(attribute);
                    let y = bar.min.y + bar.height() * if falls { t } else { 1.0 - t };
                    let from = if falls { bar.min.y } else { y };
                    let done = Rect::from_xywh(bar.min.x, from, 4.0, t * bar.height());
                    list.rect(done, 2.0, theme::ACTIVE, theme::NONE, layer);
                    list.disc(Vec2::new(middle, y), 6.0, theme::ACTIVE, layer);
                }
                return;
            }
            text(
                list,
                row.min.x,
                theme::TEXT,
                &fitted(row.width() - wide - 8.0),
            );
            text(list, row.max.x - wide, theme::TEXT, &shown);
            list.rect(bar, 2.0, BOX, theme::NONE, layer);
            if let Some(t) = t {
                let knob = Vec2::new(bar.min.x + t * bar.width(), bar.min.y + 2.0);
                let done = Rect::from_xywh(bar.min.x, bar.min.y, t * bar.width(), 4.0);
                list.rect(done, 2.0, theme::ACTIVE, theme::NONE, layer);
                list.disc(knob, 6.0, theme::ACTIVE, layer);
            }
        }
        What::Switch { attribute, off, on } => {
            let lit = now(attribute).is_some_and(|v| (v - on).abs() < (v - off).abs());
            text(list, row.min.x, theme::TEXT, &fitted(row.width() - 44.0));
            let pill = Rect::from_xywh(row.max.x - 34.0, row.min.y + 4.0, 34.0, 18.0);
            let fill = if lit { theme::ACTIVE } else { BOX };
            list.rect(pill, 9.0, fill, theme::NONE, layer);
            let x = if lit {
                pill.max.x - 9.0
            } else {
                pill.min.x + 9.0
            };
            let ink = if lit { DARK } else { theme::TEXT };
            list.disc(Vec2::new(x, pill.min.y + 9.0), 6.0, ink, layer);
        }
        What::Pick { prim, waiting } => {
            let field = Rect::from_xywh(row.min.x, row.min.y + 3.0, row.width(), 28.0);
            let edge = if *waiting { theme::ACTIVE } else { theme::LINE };
            list.rect(field, 6.0, DARK, edge, layer);
            let path = prim.and_then(|p| scene.path_text(p).ok());
            let shown = match &path {
                _ if *waiting => "click a prim",
                Some(path) => path.rsplit('/').next().unwrap_or(path),
                None => "press to pick",
            };
            let shown = font::fit(shown, field.width() * 0.55, SIZE);
            let wide = font::width(&shown, SIZE);
            let ink = match (*waiting, path.is_some()) {
                (true, _) => theme::ACTIVE,
                (_, true) => theme::TEXT,
                _ => DIM,
            };
            let y = field.min.y + 6.0;
            let at = Vec2::new(field.max.x - 8.0 - wide, y);
            list.text(at, SIZE, ink, &shown, layer);
            let label = fitted(field.width() - wide - 24.0);
            let at = Vec2::new(field.min.x + 8.0, y);
            list.text(at, SIZE, theme::TEXT, &label, layer);
        }
        What::Command(_) | What::Set(_) | What::Edit(_) | What::Do(_) | What::Select { .. } => {
            let key = Rect::from_xywh(row.min.x, row.min.y + 3.0, row.width(), 28.0);
            list.rect(key, 6.0, BOX, theme::NONE, layer);
            let label = fitted(key.width() - 12.0);
            let x = key.min.x + (key.width() - font::width(&label, SIZE)) / 2.0;
            let at = Vec2::new(x, key.min.y + 6.0);
            list.text(at, SIZE, theme::TEXT, &label, layer);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ovrig_core::{Session, Slot};
    use ovrig_input::StrokePoint;
    use ovrig_scene::NullScene;
    use ovrig_types::{Buttons, Modifiers, PointerDevice};
    use ovrig_viewport::ViewState;

    const PANE: Rect = Rect {
        min: Vec2 { x: 0.0, y: 0.0 },
        max: Vec2 { x: 900.0, y: 700.0 },
    };

    struct Bench {
        panels: Panels,
        scene: NullScene,
        session: Session,
        path: String,
    }

    impl Bench {
        fn new() -> Bench {
            let mut scene = NullScene::new();
            let control = scene.controls(PathId::INVALID)[0];
            Bench {
                panels: Panels::default(),
                session: Session::new(scene.time_range()),
                path: scene.path_text(control).unwrap(),
                scene,
            }
        }

        fn build(&mut self, items: &str) -> Said<String> {
            let items = items.replace("CTRL", &self.path);
            let text = format!(r#"{{"title":"Arm","items":[{items}]}}"#);
            let view = ViewState::default();
            let mut ctx = ToolContext {
                session: &mut self.session,
                scene: &mut self.scene,
                view: &view,
            };
            self.panels.build(&mut ctx, &Json::parse(&text).unwrap())
        }

        fn send(&mut self, gesture: &Gesture) -> (bool, Vec<AppRequest>) {
            let view = ViewState {
                rect: PANE,
                ..ViewState::default()
            };
            let mut ctx = ToolContext {
                session: &mut self.session,
                scene: &mut self.scene,
                view: &view,
            };
            self.panels.follow(&mut ctx);
            self.panels.gesture(&mut ctx, gesture).unwrap()
        }

        fn tap(&mut self, what: &str) -> (bool, Vec<AppRequest>) {
            let rect = self.panels.target(PANE, what).unwrap();
            self.send(&Gesture::Tap {
                device: PointerDevice::Pen,
                position: Vec2::new(
                    (rect.min.x + rect.max.x) / 2.0,
                    (rect.min.y + rect.max.y) / 2.0,
                ),
                modifiers: Modifiers::default(),
            })
        }

        fn written(&mut self) -> Vec<f64> {
            let commit = self.session.outbox.pop().expect("a change");
            match &commit.transaction.commands[0] {
                Command::SetValues { values, .. } => values.clone(),
                other => panic!("{other:?}"),
            }
        }
    }

    const SLIDER: &str =
        r#"{"kind":"slider","label":"Height","path":"CTRL","name":"ty","min":0,"max":10}"#;

    #[test]
    fn a_panel_sets_flips_and_runs() {
        let mut bench = Bench::new();
        let step = bench.build(&format!(
            r#"{SLIDER},{{"kind":"switch","label":"Up","path":"CTRL","name":"tx","on":5}},
               {{"kind":"button","label":"Play","command":"playback.play"}},
               {{"kind":"button","label":"Rest","sets":[{{"path":"CTRL","name":"ty","value":0}}]}}"#
        ));
        assert_eq!(step.unwrap(), "Built the panel Arm (4 items)");
        assert!(bench.tap("item:Height").0);
        assert_eq!(bench.written(), [5.0]);
        bench.tap("item:Up");
        assert_eq!(bench.written(), [5.0]);
        bench.tap("item:Rest");
        assert_eq!(bench.written(), [0.0]);
        assert_eq!(
            bench.tap("item:Play").1,
            [AppRequest::Run("playback.play".into())]
        );
        bench.tap("close:Arm");
        assert_eq!(bench.panels.count(), 0);
    }

    fn select(bench: &mut Bench, path: &str) {
        let id = bench.scene.path_id(path).unwrap();
        bench.session.selection.apply(SelectMode::Replace, &[id]);
    }

    #[test]
    fn a_button_selects_and_then_runs_its_command() {
        let mut bench = Bench::new();
        bench
            .build(
                r#"{"kind":"button","label":"Go","select":["CTRL"],"command":"view.frame"},
                   {"kind":"button","label":"None","select":[]}"#,
            )
            .unwrap();
        assert_eq!(
            bench.tap("item:Go").1,
            [AppRequest::Run("view.frame".into())]
        );
        let lead = bench.session.selection.lead().unwrap();
        assert_eq!(bench.scene.path_text(lead).unwrap(), bench.path);
        bench.tap("item:None");
        assert!(bench.session.selection.is_empty());
        assert!(bench.session.outbox.is_empty(), "selecting is no edit");
    }

    #[test]
    fn a_button_edits_what_is_selected_and_works_the_app() {
        let mut bench = Bench::new();
        bench
            .build(
                r#"{"kind":"button","label":"Off","edits":[{"op":"active","path":"selected","active":false}]},
                   {"kind":"button","label":"Press","do":[{"action":"click","on":"Weights"},{"action":"click","on":"selected"}]}"#,
            )
            .unwrap();
        bench.tap("item:Off");
        assert!(bench.session.said.take().is_some(), "nothing is selected");
        assert_eq!(bench.session.history.undo_depth(), 0);
        let path = bench.path.clone();
        select(&mut bench, &path);
        bench.tap("item:Off");
        assert_eq!(bench.session.said, None);
        assert_eq!(bench.session.history.undo_depth(), 1);
        bench.scene.undo().unwrap();
        let asked = bench.tap("item:Press").1;
        let id = bench.scene.path_id(&path).unwrap();
        let on = |request: &AppRequest| match request {
            AppRequest::Hand(hand) => hand.act.clone(),
            other => panic!("{other:?}"),
        };
        assert_eq!(
            asked.iter().map(on).collect::<Vec<_>>(),
            [
                hand::Act::Click(hand::Spot::Label("Weights".into()), 1),
                hand::Act::Click(hand::Spot::Prim(id), 1)
            ]
        );
        for wrong in [
            r#"{"kind":"button","label":"a","edits":[{"op":"explode","path":"selected"}]}"#,
            r#"{"kind":"button","label":"a","do":[{"action":"shake"}]}"#,
            r#"{"kind":"button","label":"a","do":[{"on":"pick:Who"}]}"#,
            r#"{"kind":"slider","label":"a","path":"app","name":"view.roll"}"#,
        ] {
            assert!(bench.build(wrong).is_err(), "{wrong}");
        }
    }

    #[test]
    fn a_slider_on_the_app_turns_the_camera_and_the_time() {
        let mut bench = Bench::new();
        bench
            .build(
                r#"{"kind":"slider","label":"Turn","path":"app","name":"view.yaw","min":0,"max":90},
                   {"kind":"button","label":"Start","sets":[{"path":"app","name":"time.frame","value":3}]}"#,
            )
            .unwrap();
        let renderer = Box::new(ovrig_render::NullRenderer::new(900, 700));
        let mut viewport = Viewport::new(renderer, 900, 700);
        bench.tap("item:Turn");
        bench.tap("item:Start");
        bench.panels.turn(&mut bench.session, &mut viewport);
        assert_eq!(viewport.camera.yaw, 45.0);
        assert_eq!(bench.session.time(), 3.0);
        assert!(bench.session.outbox.is_empty(), "no edit of the stage");
    }

    #[test]
    fn a_switch_follows_the_selection() {
        let mut bench = Bench::new();
        bench
            .build(r#"{"kind":"switch","label":"Up","path":"selected","name":"ty","on":5}"#)
            .unwrap();
        bench.tap("item:Up");
        assert!(bench.session.outbox.is_empty(), "nothing is selected");
        assert!(bench.session.said.take().is_some());
        let path = bench.path.clone();
        select(&mut bench, &path);
        bench.tap("item:Up");
        assert_eq!(bench.written(), [5.0]);
    }

    #[test]
    fn a_pick_takes_the_next_prim_selected_and_keeps_it() {
        let mut bench = Bench::new();
        let items = r#"{"kind":"pick","label":"Target"},
            {"kind":"button","label":"Lift","sets":[{"path":"pick:Target","name":"ty","value":2}]},
            {"kind":"button","label":"Back","select":"pick:Target"}"#;
        bench.build(items).unwrap();
        bench.tap("item:Back");
        assert!(bench.session.said.take().is_some(), "nothing picked yet");
        let path = bench.path.clone();
        select(&mut bench, &path);
        bench.tap("item:Target");
        assert!(bench.session.selection.is_empty(), "it waits for a click");
        select(&mut bench, &path);
        bench.tap("item:Lift");
        assert_eq!(bench.written(), [2.0]);
        // Built anew and with another selection, it still holds the prim.
        bench.build(items).unwrap();
        bench.session.selection.apply(SelectMode::Replace, &[]);
        bench.tap("item:Lift");
        assert_eq!(bench.written(), [2.0]);
        bench.tap("item:Back");
        assert!(bench.session.selection.lead().is_some());
        assert!(bench.panels.describe(&bench.scene).contains(&path));
    }

    #[test]
    fn panels_at_a_side_are_next_to_each_other_and_as_long_as_it_is() {
        let pane = Rect::from_xywh(0.0, 30.0, 1000.0, 700.0);
        let slider = |whose: Whose| Item {
            label: "Frame".into(),
            what: What::Slider {
                attribute: Avar {
                    whose,
                    name: "x".into(),
                    id: PathId::INVALID,
                },
                low: 0.0,
                high: 100.0,
                upright: true,
            },
        };
        let panel = |side: Option<Side>, items: Vec<Item>| Panel {
            id: 0,
            framed: true,
            title: "Time".into(),
            items,
            at: Vec2::new(16.0, 48.0),
            moved: false,
            side,
        };
        let time = || slider(Whose::App(Dial::Frame));
        let mut panels = Panels {
            open: vec![
                panel(Some(Side::Left), vec![time()]),
                panel(Some(Side::Left), vec![time(), slider(Whose::Selected)]),
                panel(Some(Side::Right), vec![time()]),
                panel(Some(Side::Bottom), vec![time()]),
            ],
            ..Panels::default()
        };
        let rects = panels.rects(pane);
        assert_eq!((rects[0].min.x, rects[2].max.x), (0.0, 1000.0));
        assert!(rects[0].height() > 600.0, "{:?}", rects[0]);
        assert!(rects[1].min.x >= rects[0].max.x, "next to it");
        assert_eq!((rects[3].width(), rects[3].max.y), (1000.0, 730.0));
        // Time starts at the top; what is measured grows upwards.
        let at = |panels: &Panels, panel: usize, item: usize, end: bool| {
            let row = panels.open[panel].rows(panels.rect(pane, panel))[item].1;
            let bar = bar(row, true);
            let y = if end { bar.max.y } else { bar.min.y };
            let at = Vec2::new(bar.min.x, y);
            panels.slid(pane, panel, item, at).unwrap().2
        };
        assert_eq!(at(&panels, 0, 0, false), 0.0);
        assert_eq!(at(&panels, 0, 0, true), 100.0);
        assert_eq!(at(&panels, 1, 1, false), 100.0);

        let order = |text: &str| crate::remodel::read(&Json::parse(text).unwrap()).unwrap();
        let mut change =
            |text: &str| panels.change(&mut Undocked::default(), pane, "time", &order(text));
        let moved = change(r#"{"target":"Time","side":"right"}"#);
        assert!(moved.unwrap().unwrap().contains("right"));
        assert!(change(r#"{"target":"Time","hide":true}"#).unwrap().is_err());
        change(r#"{"target":"Time","x":0.5,"y":0.1}"#)
            .unwrap()
            .unwrap();
        assert_eq!(panels.rect(pane, 0).min, Vec2::new(500.0, 100.0));
        let other = panels.change(&mut Undocked::default(), pane, "outliner", &order("{}"));
        assert!(other.is_none(), "one of the app's own");
    }

    #[test]
    fn a_panel_has_the_frame_of_every_pane_and_works_in_a_window() {
        let mut bench = Bench::new();
        bench.build(SLIDER).unwrap();
        let own = Pane::Built(0);
        let mut list = DrawList::default();
        let mut draw = |bench: &mut Bench, window: Option<Pane>, pane: Rect| {
            list.clear();
            bench.panels.settle(&mut bench.session.undocked, PANE);
            bench.panels.work_in(window);
            let undocked = &mut bench.session.undocked;
            undocked.docked.clear();
            let scene = &bench.scene;
            (bench.panels).draw(&mut list, scene, undocked, pane, 0.0, 1)
        };
        let place = draw(&mut bench, None, PANE)[0];
        assert_eq!(bench.session.undocked.docked[0].panel, own);
        assert_eq!(bench.session.undocked.title(own), "Arm");
        // In a slot it fills that, and in a window that.
        bench.session.undocked.set_slot(own, Some(Slot::Left));
        let slot = draw(&mut bench, None, PANE)[0];
        assert!(slot.min.x == 0.0 && slot.height() > place.height());
        bench.session.undocked.undock(own, place);
        assert!(draw(&mut bench, None, PANE).is_empty());
        assert!(bench.panels.target(PANE, "item:Height").is_none());
        assert_eq!(bench.panels.window_of("arm"), Some(own));
        let room = Rect::from_xywh(0.0, 0.0, 300.0, 200.0);
        assert_eq!(draw(&mut bench, Some(own), room).len(), 1);
        let row = bench.panels.target(room, "item:Height").unwrap();
        assert!(row.min.y >= 0.0 && row.max.x < 300.0, "{row:?}");
        // Closed, nothing of it is left for the next.
        bench.panels.close("Arm");
        bench.panels.settle(&mut bench.session.undocked, PANE);
        assert!(!bench.session.undocked.contains(own));
        assert_eq!(bench.session.undocked.slot(own), None);
    }

    #[test]
    fn a_low_panel_has_its_items_in_columns() {
        let mut bench = Bench::new();
        let item = |i: usize| SLIDER.replace("Height", &format!("H{i}"));
        let items: Vec<String> = (0..12).map(item).collect();
        bench.build(&items.join(",")).unwrap();
        let place = Rect::from_xywh(0.0, 0.0, 800.0, 268.0);
        let rows = bench.panels.open[0].rows(place);
        assert_eq!(rows.len(), 12);
        for (i, (_, row)) in rows.iter().enumerate() {
            assert!(row.max.x <= 800.0 && row.max.y <= 268.0, "{i}: {row:?}");
        }
        assert!(rows[11].1.min.x > rows[0].1.max.x);
    }

    #[test]
    fn a_slider_previews_and_writes_once() {
        let mut bench = Bench::new();
        bench.build(SLIDER).unwrap();
        let row = bench.panels.target(PANE, "item:Height").unwrap();
        let device = PointerDevice::Pen;
        let point = |x: f32| StrokePoint {
            position: Vec2::new(x, row.min.y + 20.0),
            pressure: 1.0,
            tilt: Vec2::new(0.0, 0.0),
            contact_size: 1.0,
            time: 0.0,
        };
        bench.send(&Gesture::DragBegin {
            device,
            point: point(row.min.x),
            modifiers: Modifiers::default(),
            buttons: Buttons::default(),
        });
        let quarter = point(row.min.x + row.width() / 4.0);
        bench.send(&Gesture::Drag {
            device,
            point: quarter,
        });
        assert!(bench.scene.overriding() && bench.session.outbox.is_empty());
        let beyond = point(row.max.x + 50.0);
        bench.send(&Gesture::DragEnd {
            device,
            point: beyond,
        });
        assert_eq!(bench.written(), [10.0], "held to its range");
        assert!(bench.session.outbox.is_empty(), "one step");
    }

    #[test]
    fn what_cannot_work_is_not_built() {
        let mut bench = Bench::new();
        for (item, why) in [
            (
                r#"{"kind":"slider","label":"a","path":"/No","name":"ty"}"#,
                "no prim",
            ),
            (
                r#"{"kind":"slider","label":"a","path":"CTRL","name":"nope"}"#,
                "no attribute",
            ),
            (
                r#"{"kind":"button","label":"a","command":"file.save"}"#,
                "for the user",
            ),
            (r#"{"kind":"button","label":"a"}"#, "a command or sets"),
            (r#"{"kind":"dial","label":"a"}"#, "no kind"),
            (
                r#"{"kind":"button","label":"a","select":["/No"]}"#,
                "no prim",
            ),
            (
                r#"{"kind":"button","label":"a","select":["pick:Who"]}"#,
                "there is none",
            ),
        ] {
            let said = bench.build(item).unwrap_err();
            assert!(said.contains(why), "{said}");
        }
        assert_eq!(bench.panels.count(), 0);
        bench.build(SLIDER).unwrap();
        assert!(bench.build(SLIDER).unwrap().starts_with("Changed"));
        assert_eq!(bench.panels.count(), 1);
    }
}
