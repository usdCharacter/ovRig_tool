//! What the assistant asks to have changed of the app's own UI, read from
//! its words. What it does is in [`ovrig_overlay::remodel`]; the host
//! carries it out, since it knows what there is.

use crate::assistant::json::Json;
use ovrig_types::Rgba;

pub use ovrig_overlay::remodel::Side;

/// A change to one thing.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Given {
    /// Take it away, or put it back.
    pub hide: Option<bool>,
    /// What it says.
    pub label: Option<String>,
    /// Its colour.
    pub color: Option<Rgba>,
    /// Its left and top, 0 to 1 of the window.
    pub x: Option<f32>,
    /// Its top.
    pub y: Option<f32>,
    /// The side of the viewport it goes to.
    pub side: Option<Side>,
    /// How many times its own size.
    pub scale: Option<f32>,
    /// A menu item: the item whose ring it goes on, `top` for the wheel.
    pub under: Option<String>,
    /// A menu item: its place on the ring.
    pub place: Option<usize>,
    /// A key, or a new menu item: the command it runs.
    pub command: Option<String>,
}

/// What to do about the app's UI.
#[derive(Clone, Debug, PartialEq)]
pub enum Order {
    /// Say what can be changed and what is.
    Tell,
    /// Put one thing back as it was, or everything.
    Reset(Option<String>),
    /// Change one thing.
    Set(String, Box<Given>),
}

/// A colour as `#rrggbb`.
pub fn colour(text: &str) -> Option<Rgba> {
    let hex = text.trim().trim_start_matches('#');
    if hex.len() != 6 || !hex.is_ascii() {
        return None;
    }
    let part = |at: usize| u8::from_str_radix(&hex[at..at + 2], 16).ok();
    let part = |at| part(at).map(|v| f32::from(v) / 255.0);
    Some(Rgba::new(part(0)?, part(2)?, part(4)?, 1.0))
}

/// Reads what `change_ui` was given.
pub fn read(given: &Json) -> Result<Order, String> {
    let word = |key: &str| {
        let text = given.get(key).str().map(str::trim);
        text.filter(|t| !t.is_empty()).map(str::to_string)
    };
    let number = |key: &str| -> Result<Option<f32>, String> {
        let value = given.get(key);
        if value.is_null() || value.str() == Some("") {
            return Ok(None);
        }
        let number = value.num().or_else(|| value.str()?.trim().parse().ok());
        let number = number.filter(|n| n.is_finite());
        number
            .map(|n| Some(n as f32))
            .ok_or_else(|| format!("{key} is a number."))
    };
    // A small model writes a switch as text at times.
    let switch = |key: &str| {
        let value = given.get(key);
        value.bool().or_else(|| match value.str()?.trim() {
            "true" => Some(true),
            "false" => Some(false),
            _ => None,
        })
    };
    let target = word("target");
    if switch("reset") == Some(true) {
        return Ok(Order::Reset(target.filter(|t| t != "all")));
    }
    let Some(target) = target else {
        return Ok(Order::Tell);
    };
    let color = word("color").map(|text| {
        colour(&text).ok_or_else(|| format!("{text:?} is no colour: write it as #rrggbb."))
    });
    let (x, y) = (number("x")?, number("y")?);
    if [x, y].iter().flatten().any(|v| !(0.0..=1.0).contains(v)) {
        return Err("x and y are 0 to 1: fractions of the window, as look_ui gives them.".into());
    }
    let change = Given {
        hide: switch("hide"),
        label: word("label"),
        color: color.transpose()?,
        x,
        y,
        side: word("side").map(|s| Side::named(&s)).transpose()?,
        scale: number("scale")?,
        under: word("under"),
        place: number("place")?.map(|n| n.max(0.0) as usize),
        command: word("command"),
    };
    if change == Given::default() {
        return Err(format!(
            "Say what to change of {target}: hide, label, color, x and y, side, scale, under, place, command, or reset."
        ));
    }
    Ok(Order::Set(target, Box::new(change)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn orders_are_read() {
        let read = |text: &str| read(&Json::parse(text).unwrap());
        assert_eq!(read("{}"), Ok(Order::Tell));
        assert_eq!(read(r#"{"reset":true}"#), Ok(Order::Reset(None)));
        assert_eq!(
            read(r#"{"target":"file","reset":"true"}"#),
            Ok(Order::Reset(Some("file".into())))
        );
        let Ok(Order::Set(target, given)) =
            read(r##"{"target":"outliner","hide":"true","x":"0.5","color":"#ff0000"}"##)
        else {
            panic!("a change");
        };
        assert_eq!(target, "outliner");
        assert_eq!((given.hide, given.x), (Some(true), Some(0.5)));
        assert_eq!(given.color, Some(Rgba::new(1.0, 0.0, 0.0, 1.0)));
        for wrong in [
            r#"{"target":"outliner"}"#,
            r#"{"target":"outliner","x":40}"#,
            r#"{"target":"outliner","color":"reddish"}"#,
            r#"{"target":"outliner","scale":"big"}"#,
        ] {
            assert!(read(wrong).is_err(), "{wrong}");
        }
    }
}
