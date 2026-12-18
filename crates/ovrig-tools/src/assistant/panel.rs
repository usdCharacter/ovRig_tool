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
use crate::{AppRequest, ToolContext};
use ovrig_core::{Command, SelectMode, Session, Transaction};
use ovrig_input::Gesture;
use ovrig_overlay::theme;
use ovrig_scene::Scene;
use ovrig_types::draw::DrawList;
use ovrig_types::{font, PathId, Rect, Result, Rgba, Vec2};
use ovrig_viewport::Viewport;

/// The most panels open at once, and the most things on one.
const MOST_PANELS: usize = 4;
const MOST_ITEMS: usize = 14;
const WIDTH: f32 = 264.0;
const HEAD: f32 = 28.0;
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
            What::Slider { .. } => 38.0,
            What::Switch { .. } => 28.0,
            _ => 34.0,
        }
    }
}

impl Item {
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
    title: String,
    items: Vec<Item>,
    at: Vec2,
    /// The user has put it somewhere.
    moved: bool,
}

impl Panel {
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

    fn height(&self) -> f32 {
        HEAD + self.items.iter().map(Item::height).sum::<f32>() + PAD
    }

    /// Where it is, kept under `top` until the user moves it, and always
    /// within reach.
    fn rect(&self, pane: Rect, top: f32) -> Rect {
        let height = self.height();
        let y = if self.moved {
            self.at.y
        } else {
            self.at.y.max(top + 12.0)
        };
        let x = self.at.x.min(pane.max.x - WIDTH).max(pane.min.x);
        let y = y.min(pane.max.y - height).max(pane.min.y);
        Rect::from_xywh(x, y, WIDTH, height)
    }

    fn rows(&self, rect: Rect) -> impl Iterator<Item = (&Item, Rect)> {
        let mut y = rect.min.y + HEAD;
        self.items.iter().map(move |item| {
            let row = Rect::from_xywh(rect.min.x + PAD, y, WIDTH - 2.0 * PAD, item.height());
            y = row.max.y;
            (item, row)
        })
    }
}

fn close_box(rect: Rect) -> Rect {
    Rect::from_xywh(rect.max.x - HEAD, rect.min.y, HEAD, HEAD)
}

/// A drag on a panel, by the panel's place in the list.
#[derive(Clone, Copy, Debug)]
enum Held {
    Title {
        panel: usize,
        grip: Vec2,
    },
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
            What::Slider {
                attribute,
                low,
                high,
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
            return Ok(format!("Changed the panel {title} ({count} items)"));
        }
        if self.open.len() >= MOST_PANELS {
            return Err(format!(
                "{MOST_PANELS} panels are open already: {}. Close one first.",
                self.titles()
            ));
        }
        let step = format!("Built the panel {title} ({count} items)");
        let across = (WIDTH + 12.0) * self.open.len() as f32;
        self.open.push(Panel {
            title,
            items,
            at: Vec2::new(16.0 + across, 48.0),
            moved: false,
        });
        Ok(step)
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
            out += &format!("Panel {}:\n", panel.title);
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

    fn under(&self, pane: Rect, at: Vec2) -> Option<usize> {
        // The last drawn is in front.
        (0..self.open.len())
            .rev()
            .find(|i| self.open[*i].rect(pane, self.top).contains(at))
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
    fn slid(&self, pane: Rect, panel: usize, item: usize, x: f32) -> Option<(String, Avar, f64)> {
        let panel = self.open.get(panel)?;
        let (item, row) = panel.rows(panel.rect(pane, self.top)).nth(item)?;
        let What::Slider {
            attribute,
            low,
            high,
        } = &item.what
        else {
            return None;
        };
        let (low, high) = (*low, *high);
        let t = f64::from(((x - row.min.x) / row.width()).clamp(0.0, 1.0));
        // As fine as a pixel of the bar, and no finer.
        let step = 10f64.powf(((high - low) / f64::from(row.width())).log10().floor());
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
                Held::Title { panel, grip } => {
                    if let Some(panel) = self.open.get_mut(panel) {
                        panel.moved = true;
                        panel.at = Vec2::new(at.x - grip.x, at.y - grip.y);
                    }
                }
                Held::Slider { panel, item } => {
                    if let Some((label, attribute, value)) = self.slid(pane, panel, item, at.x) {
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
        let rect = panel.rect(pane, self.top);
        if close_box(rect).contains(at) {
            if tap {
                self.open.remove(index);
            }
            self.held = (!tap).then_some(Held::Nothing);
            return Ok((true, Vec::new()));
        }
        let hit = panel
            .rows(rect)
            .enumerate()
            .find(|(_, (_, row))| row.contains(at))
            .map(|(i, (item, _))| (i, item.clone()));
        if !tap {
            self.held = Some(match hit {
                _ if at.y < rect.min.y + HEAD => Held::Title {
                    panel: index,
                    grip: Vec2::new(at.x - rect.min.x, at.y - rect.min.y),
                },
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
                if let Some((_, attribute, value)) = self.slid(pane, index, place, at.x) {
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

    /// Where something is, for a script: `item:LABEL`, or `close:TITLE`.
    pub fn target(&self, pane: Rect, what: &str) -> Option<Rect> {
        let (kind, name) = what.split_once(':')?;
        self.open.iter().find_map(|panel| {
            let rect = panel.rect(pane, self.top);
            match kind {
                "close" => (panel.title == name).then(|| close_box(rect)),
                "item" => panel
                    .rows(rect)
                    .find(|(item, _)| item.label == name)
                    .map(|(_, row)| row),
                _ => None,
            }
        })
    }

    /// Draws them and returns where they are. `top` is the bottom of the
    /// console.
    pub fn draw(
        &mut self,
        list: &mut DrawList,
        scene: &dyn Scene,
        pane: Rect,
        top: f32,
        layer: u32,
    ) -> Vec<Rect> {
        self.top = top;
        let mut rects = Vec::new();
        for panel in &self.open {
            let rect = panel.rect(pane, top);
            rects.push(rect);
            list.rect(rect, 8.0, BACK, theme::LINE, layer);
            let title = font::fit(&panel.title, WIDTH - HEAD - PAD, SIZE);
            let at = Vec2::new(rect.min.x + PAD, rect.min.y + 6.0);
            list.text(at, SIZE, theme::ACTIVE, &title, layer);
            let close = close_box(rect);
            let at = Vec2::new(close.min.x + 10.0, close.min.y + 6.0);
            list.text(at, SIZE, DIM, "x", layer);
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
        } => {
            let value = now(attribute);
            // Its prim may be gone by now.
            let shown = value.map_or("-".to_string(), |v| {
                let digits = if high - low >= 100.0 { 1 } else { 2 };
                format!("{v:.digits$}")
            });
            let wide = font::width(&shown, SIZE);
            text(
                list,
                row.min.x,
                theme::TEXT,
                &fitted(row.width() - wide - 8.0),
            );
            text(list, row.max.x - wide, theme::TEXT, &shown);
            let bar = Rect::from_xywh(row.min.x, row.min.y + 26.0, row.width(), 4.0);
            list.rect(bar, 2.0, BOX, theme::NONE, layer);
            if let Some(value) = value {
                let t = ((value - low) / (high - low)).clamp(0.0, 1.0) as f32;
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
    use ovrig_core::Session;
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
