//! A hand on the app that is not the user's: presses, drags, typing and
//! keys that a tool asks for ([`crate::AppRequest::Hand`]).
//!
//! The app plays them through the entry points the platform's own input
//! takes, so whatever a user can reach in any panel, on the timeline or in
//! the viewport a hand can too, and a new tool is reachable with nothing
//! written for it. What is only for the user stays so: the assistant's own
//! console, the clipboard, saving, and the file and live panels
//! ([`crate::Tool::users_own`]).

use crate::assistant::json::Json;
use crate::assistant::toolbox::prim_at;
use ovrig_core::{Berth, Holds, Panel, Session, Slot};
use ovrig_input::KeyChord;
use ovrig_scene::Scene;
use ovrig_types::{Modifiers, PathId, Vec2};
use ovrig_viewport::Viewport;

/// Where a hand goes.
#[derive(Clone, Debug, PartialEq)]
pub enum Spot {
    /// A fraction of the window, from its top left.
    At(Vec2),
    /// The middle of some text on show, or something a tool names
    /// (`weights:field:strength`).
    Label(String),
    /// A prim, where it is in the viewport.
    Prim(PathId),
}

/// What a hand does.
#[derive(Clone, Debug, PartialEq)]
pub enum Act {
    /// Presses and lets go, this many times.
    Click(Spot, u8),
    /// Opens the marking menu, pinned.
    Menu(Spot),
    /// Presses, moves and lets go; with the middle button when true.
    Drag(Spot, Spot, bool),
    /// Moves there without a button.
    Hover(Spot),
    /// Turns the wheel there, in lines: down is below zero.
    Scroll(Spot, f32),
    /// Types into the open field, and enters it when true.
    Type(String, bool),
    /// Presses a key.
    Key(KeyChord),
    /// Puts a panel's window back in the main one.
    Dock(Berth),
}

/// Something a hand does, and how.
#[derive(Clone, Debug, PartialEq)]
pub struct Hand {
    /// What.
    pub act: Act,
    /// The modifiers held.
    pub modifiers: Modifiers,
    /// The snap keys held.
    pub holds: Holds,
    /// The panel's window it is in; none is the main window.
    pub window: Option<Panel>,
}

/// The keys of a chord as written: `ctrl+z`, `space`.
pub fn chord(text: &str) -> Option<KeyChord> {
    let lower = text.trim().to_lowercase();
    let (held, key) = match lower.rsplit_once('+') {
        Some((held, key)) if !key.is_empty() => (held, key),
        _ => ("", lower.as_str()),
    };
    let mut out = KeyChord::plain(match key {
        "esc" => "escape",
        "return" => "enter",
        " " => "space",
        key => key,
    });
    for word in held.split('+').filter(|w| !w.is_empty()) {
        match word.trim() {
            "shift" => out.shift = true,
            "ctrl" | "cmd" => out.ctrl = true,
            "alt" => out.alt = true,
            _ => return None,
        }
    }
    (!out.key.is_empty()).then_some(out)
}

fn number(value: &Json) -> Option<f32> {
    let given = value.num().or_else(|| value.str()?.trim().parse().ok());
    given.filter(|n| n.is_finite()).map(|n| n as f32)
}

fn spot(scene: &mut dyn Scene, given: &Json, on: &str, x: &str, y: &str) -> Result<Spot, String> {
    if let Some(on_what) = given.get(on).str().filter(|w| !w.trim().is_empty()) {
        if on_what.starts_with('/') {
            return Ok(Spot::Prim(prim_at(scene, on_what)?.path));
        }
        return Ok(Spot::Label(on_what.trim().to_string()));
    }
    match (number(given.get(x)), number(given.get(y))) {
        (Some(x), Some(y)) if (0.0..=1.0).contains(&x) && (0.0..=1.0).contains(&y) => {
            Ok(Spot::At(Vec2::new(x, y)))
        }
        (Some(_), Some(_)) => Err(format!(
            "{x} and {y} are 0 to 1: fractions, as look_ui gives them."
        )),
        _ => Err(format!(
            "Say where: {on}, a label on the screen or a prim's path, or {x} and {y} from look_ui."
        )),
    }
}

/// A hand's act as the assistant writes it.
pub fn read(scene: &mut dyn Scene, given: &Json) -> Result<Hand, String> {
    let on = |scene: &mut dyn Scene| spot(scene, given, "on", "x", "y");
    let text = |key: &str| given.get(key).str();
    let act = match text("action").unwrap_or("click") {
        "click" => Act::Click(on(scene)?, 1),
        "double_click" => Act::Click(on(scene)?, 2),
        "menu" => Act::Menu(on(scene)?),
        "drag" | "middle_drag" => Act::Drag(
            on(scene)?,
            spot(scene, given, "to", "to_x", "to_y")?,
            text("action") == Some("middle_drag"),
        ),
        "hover" => Act::Hover(on(scene)?),
        "scroll" => Act::Scroll(
            on(scene)?,
            number(given.get("lines")).ok_or("lines is missing: below 0 scrolls down.")?,
        ),
        "type" => Act::Type(
            text("text").ok_or("text is missing.")?.to_string(),
            given.get("enter").bool().unwrap_or(true),
        ),
        "key" => Act::Key(
            text("key")
                .and_then(chord)
                .ok_or("key is missing: such as space, f or ctrl+z.")?,
        ),
        "dock" => Act::Dock(match text("to").filter(|t| !["", "home"].contains(t)) {
            Some(name) => {
                Berth::Slot(Slot::named(name).ok_or_else(|| format!("There is no slot {name:?}."))?)
            }
            None => Berth::Home,
        }),
        other => return Err(format!("There is no action {other:?}.")),
    };
    let mut hand = Hand {
        act,
        modifiers: Modifiers::default(),
        holds: Holds::default(),
        window: match text("window").filter(|w| !w.is_empty() && *w != "main") {
            Some(name) => {
                Some(Panel::named(name).ok_or_else(|| format!("There is no window {name:?}."))?)
            }
            None => None,
        },
    };
    let held = given.get("with");
    let held = held
        .str()
        .into_iter()
        .chain(held.items().iter().filter_map(Json::str));
    for word in held.flat_map(|w| w.split(['+', ' ', ','])) {
        match word {
            "" => {}
            "shift" => hand.modifiers.shift = true,
            "ctrl" => hand.modifiers.ctrl = true,
            "alt" => hand.modifiers.alt = true,
            "step" => hand.holds.step = true,
            "grid" => hand.holds.grid = true,
            other => return Err(format!("{other:?} cannot be held.")),
        }
    }
    if matches!(hand.act, Act::Dock(_)) && hand.window.is_none() {
        return Err("window is missing: the one to dock.".into());
    }
    Ok(hand)
}

/// A setting of the app's that is a number: the camera and the time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dial {
    /// Degrees round the scene.
    Yaw,
    /// Degrees above the horizon.
    Pitch,
    /// From what the camera looks at.
    Distance,
    /// The vertical field of view in degrees.
    Fov,
    /// The point looked at.
    X,
    /// ... up.
    Y,
    /// ... toward the viewer at yaw 0.
    Z,
    /// The current frame.
    Frame,
    /// The first frame played.
    Start,
    /// The last frame played.
    End,
}

impl Dial {
    /// Every dial, with its name.
    pub const ALL: [(&'static str, Dial); 10] = [
        ("view.yaw", Dial::Yaw),
        ("view.pitch", Dial::Pitch),
        ("view.distance", Dial::Distance),
        ("view.fov", Dial::Fov),
        ("view.x", Dial::X),
        ("view.y", Dial::Y),
        ("view.z", Dial::Z),
        ("time.frame", Dial::Frame),
        ("time.start", Dial::Start),
        ("time.end", Dial::End),
    ];

    /// The dial with a name.
    pub fn named(name: &str) -> Result<Dial, String> {
        let found = Dial::ALL.iter().find(|(n, _)| *n == name);
        found.map(|(_, dial)| *dial).ok_or_else(|| {
            let names = Dial::ALL.map(|(n, _)| n).join(", ");
            format!("The app has no {name:?}. It has: {names}.")
        })
    }

    /// What it is now.
    pub fn get(self, session: &Session, viewport: &Viewport) -> f64 {
        let camera = &viewport.camera;
        match self {
            Dial::Yaw => camera.yaw,
            Dial::Pitch => camera.pitch,
            Dial::Distance => camera.distance,
            Dial::Fov => camera.fov,
            Dial::X => camera.target[0],
            Dial::Y => camera.target[1],
            Dial::Z => camera.target[2],
            Dial::Frame => session.time(),
            Dial::Start => session.play_range().0,
            Dial::End => session.play_range().1,
        }
    }

    /// Turns it, as far as it goes.
    pub fn set(self, value: f64, session: &mut Session, viewport: &mut Viewport) {
        if !value.is_finite() {
            return;
        }
        let camera = &mut viewport.camera;
        match self {
            Dial::Yaw => camera.yaw = value,
            Dial::Pitch => camera.pitch = value.clamp(-89.0, 89.0),
            Dial::Distance => camera.distance = value.clamp(0.05, 1.0e5),
            Dial::Fov => camera.fov = value.clamp(5.0, 120.0),
            Dial::X => camera.target[0] = value,
            Dial::Y => camera.target[1] = value,
            Dial::Z => camera.target[2] = value,
            Dial::Frame => {
                session.playing = false;
                session.set_time(value);
            }
            Dial::Start => session.set_play_range(value, session.play_range().1),
            Dial::End => session.set_play_range(session.play_range().0.min(value), value),
        }
    }

    /// The ends a slider on it has when it is given none.
    pub fn span(self, session: &Session) -> (f64, f64) {
        match self {
            Dial::Yaw => (-180.0, 180.0),
            Dial::Pitch => (-89.0, 89.0),
            Dial::Distance => (0.5, 50.0),
            Dial::Fov => (10.0, 100.0),
            Dial::X | Dial::Y | Dial::Z => (-10.0, 10.0),
            Dial::Frame | Dial::Start | Dial::End => (session.range.start, session.range.end),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ovrig_scene::NullScene;

    #[test]
    fn an_act_is_read_as_a_small_model_writes_it() {
        let mut scene = NullScene::new();
        let mut act = |text: &str| read(&mut scene, &Json::parse(text).unwrap());
        assert_eq!(
            act(r#"{"on":"Apply"}"#).unwrap().act,
            Act::Click(Spot::Label("Apply".into()), 1)
        );
        let drag =
            act(r#"{"action":"drag","x":"0.1","y":0.2,"to_x":0.3,"to_y":0.4,"with":"shift+step"}"#);
        let drag = drag.unwrap();
        assert!(drag.modifiers.shift && drag.holds.step && !drag.holds.grid);
        assert_eq!(
            act(r#"{"action":"key","key":"Ctrl+Z"}"#).unwrap().act,
            Act::Key(KeyChord::ctrl("z"))
        );
        for wrong in [
            "{}",
            r#"{"x":300,"y":20}"#,
            r#"{"on":"/No/Prim"}"#,
            r#"{"action":"dock"}"#,
            r#"{"action":"shake"}"#,
        ] {
            assert!(act(wrong).is_err(), "{wrong}");
        }
    }
}
