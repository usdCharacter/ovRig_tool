//! How a hand's travel becomes a number.
//!
//! One drag has two directions to work with. Along the value's own line it
//! moves the number; away from that line it changes the gear, as on a
//! slide rule: up for finer, down for coarser, a decade for every
//! [`DECADE`] pixels past a still zone the hand can wander in. Travel is
//! added up as it happens, so a change of gear never makes the value jump,
//! and what is written is tidied to the smallest step that gear can feel.

use ovrig_types::{ValueForm, ValueInfo, ValueType, Vec2};

/// How far from its line a drag may stray before the gear changes.
pub const STILL: f32 = 28.0;
/// Pixels past the still zone that make ten times the difference.
pub const DECADE: f32 = 84.0;
/// Pen pressure that holds a drag to steps, as it does the gizmo.
pub const FIRM: f32 = 0.9;
/// How much of its travel a drag keeps past the end of a range.
const STRETCH: f64 = 0.22;
/// Pixels to cross a range from end to end.
const ACROSS: f64 = 280.0;

/// The gear a drag `away` pixels from its line is in, down being positive:
/// 1 in the still zone, a hundredth at the most and a thousandth at the
/// least.
pub fn gear(away: f32) -> f64 {
    let past = (away.abs() - STILL).max(0.0) * away.signum();
    10f64.powf(f64::from(past / DECADE)).clamp(1e-3, 1e2)
}

/// What a gear is called beside the value.
pub fn gear_name(gear: f64) -> Option<String> {
    if (0.97..1.03).contains(&gear) {
        return None;
    }
    let word = if gear < 1.0 { "finer" } else { "coarser" };
    let times = if gear < 1.0 { 1.0 / gear } else { gear };
    Some(if times < 9.95 {
        format!("{times:.1}x {word}")
    } else {
        format!("{times:.0}x {word}")
    })
}

/// How a value answers a drag.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Feel {
    /// Change a pixel in the first gear.
    pub rate: f64,
    /// Only whole numbers.
    pub whole: bool,
    /// The step a firm press or a held J keeps to.
    pub step: f64,
    /// The ends of the value's range, past which it pulls back.
    pub low: Option<f64>,
    /// The upper end.
    pub high: Option<f64>,
}

/// Whether a property's name says it is an angle in degrees.
pub fn is_angle(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    ["rotate", "angle", "degrees"]
        .iter()
        .any(|word| name.contains(word))
}

/// Whether a property's name says it runs from nothing to one.
fn is_share(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    [
        "opacity",
        "roughness",
        "metallic",
        "clearcoat",
        "occlusion",
        "weight",
        "specular",
    ]
    .iter()
    .any(|word| name.contains(word))
}

impl Feel {
    /// The feel of a property from its type, its name, its limits and the
    /// size of what it holds: a degree every two pixels, a frame every
    /// eight, a range from end to end in a hand's width, and anything else
    /// a two-hundredth of itself.
    pub fn of(name: &str, ty: ValueType, value: f64, info: &ValueInfo) -> Feel {
        let mut feel = Feel {
            rate: 0.0,
            whole: ty.whole,
            step: 1.0,
            low: info.low,
            high: info.high,
        };
        let size = value.abs();
        let own = if size == 0.0 { 1.0 } else { size.max(0.1) };
        feel.rate = match (info.low, info.high) {
            (Some(low), Some(high)) if high > low => (high - low) / ACROSS,
            _ if ty.whole => (size / 400.0).max(1.0 / 12.0),
            _ if ty.form == ValueForm::Time => 1.0 / 8.0,
            _ if is_angle(name) => 0.5,
            _ if is_share(name) && size <= 1.0 => 1.0 / ACROSS,
            _ if ty.form == ValueForm::Colour => 1.0 / ACROSS,
            _ if ty.form == ValueForm::Quaternion => 1.0 / 200.0,
            _ => own / 200.0,
        };
        if is_angle(name) {
            feel.step = 15.0;
        } else if !ty.whole && feel.rate < 0.02 {
            feel.step = 0.1;
        }
        feel
    }

    /// `value`, or the end of the range it is past.
    fn within(&self, value: f64) -> f64 {
        let value = self.high.map_or(value, |high| value.min(high));
        self.low.map_or(value, |low| value.max(low))
    }

    /// The number nearest `value` that a drag in this gear can feel.
    pub fn tidy(&self, value: f64, gear: f64) -> f64 {
        if self.whole {
            return value.round();
        }
        let step = 10f64.powf((self.rate * gear).abs().max(1e-12).log10().floor());
        // One over the step where it is a fraction, so 0.1 stays 0.1.
        if step < 1.0 {
            let per = (1.0 / step).round();
            (value * per).round() / per
        } else {
            (value / step).round() * step
        }
    }
}

/// One number in a hand.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Scrub {
    /// How it answers.
    pub feel: Feel,
    /// The gear now.
    pub gear: f64,
    /// The number now, as it would be written.
    pub value: f64,
    start: f64,
    raw: f64,
    from: Vec2,
    last: Vec2,
}

impl Scrub {
    /// Takes hold of `value` at `at`.
    pub fn new(feel: Feel, value: f64, at: Vec2) -> Scrub {
        Scrub {
            feel,
            gear: 1.0,
            value,
            start: value,
            raw: value,
            from: at,
            last: at,
        }
    }

    /// Follows the hand to `at`; `firm` holds the number to whole steps.
    pub fn drag(&mut self, at: Vec2, firm: bool) -> f64 {
        self.gear = gear(at.y - self.from.y);
        let travel = f64::from(at.x - self.last.x) * self.feel.rate * self.gear;
        self.last = at;
        self.raw = stretched(self.raw, travel, self.feel.low, self.feel.high);
        // Back where it was picked up is where it was, untidied.
        let felt = self.feel.rate * self.gear * 0.5;
        self.value = if firm {
            (self.raw / self.feel.step).round() * self.feel.step
        } else if (self.raw - self.start).abs() < felt {
            // Even one that was out of its range to start with.
            self.value = self.start;
            return self.value;
        } else {
            self.feel.tidy(self.raw, self.gear)
        };
        self.value = self.feel.within(self.value);
        self.value
    }

    /// How far the hand has pulled past the end of the range.
    pub fn past(&self) -> f64 {
        self.raw - self.feel.within(self.raw)
    }

    /// Pixels to one unit in the gear now.
    pub fn pixels(&self) -> f64 {
        1.0 / (self.feel.rate * self.gear)
    }
}

/// `raw` moved by `travel`, giving only [`STRETCH`] of the way past either
/// end of a range and coming back at full speed.
fn stretched(raw: f64, travel: f64, low: Option<f64>, high: Option<f64>) -> f64 {
    let to = raw + travel;
    if let Some(high) = high {
        if travel > 0.0 && to > high {
            let past = to - raw.max(high);
            return raw.max(high) + past * STRETCH;
        }
    }
    if let Some(low) = low {
        if travel < 0.0 && to < low {
            let past = to - raw.min(low);
            return raw.min(low) + past * STRETCH;
        }
    }
    to
}

/// A number as a value reads: as many places as say something, and no
/// trailing noughts.
pub fn show(value: f64) -> String {
    if value == 0.0 {
        return "0".into();
    }
    let size = value.abs();
    if !value.is_finite() || !(1e-6..1e7).contains(&size) {
        return format!("{value:.3e}");
    }
    let places = if size >= 1000.0 {
        1
    } else if size >= 100.0 {
        2
    } else if size >= 1.0 {
        3
    } else {
        (3.0 - size.log10().ceil()).clamp(3.0, 8.0) as usize
    };
    let text = format!("{value:.places$}");
    let text = if text.contains('.') {
        text.trim_end_matches('0').trim_end_matches('.')
    } else {
        &text
    };
    if text == "-0" {
        "0".into()
    } else {
        text.into()
    }
}

/// The runs of digits in a text, as character ranges: what of
/// `shot_010.v3` a hand can turn.
pub fn runs(text: &str) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut from = None;
    for (i, c) in text.chars().chain(std::iter::once(' ')).enumerate() {
        match (c.is_ascii_digit(), from) {
            (true, None) => from = Some(i),
            (false, Some(start)) => {
                // Longer than a frame number is an id, not a count.
                if i - start <= 9 {
                    out.push((start, i));
                }
                from = None;
            }
            _ => {}
        }
    }
    out
}

/// `text` with the run of digits `run` moved by `by`, never below nought
/// and as wide as it was: `010` and 1 is `011`.
pub fn turned(text: &str, run: (usize, usize), by: i64) -> String {
    let chars: Vec<char> = text.chars().collect();
    let digits: String = chars[run.0..run.1].iter().collect();
    let value = (digits.parse::<i64>().unwrap_or(0) + by).max(0);
    let mut out: String = chars[..run.0].iter().collect();
    out.push_str(&format!("{value:0width$}", width = run.1 - run.0));
    out.extend(&chars[run.1..]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn feel(name: &str, ty: &str, value: f64) -> Feel {
        Feel::of(name, ValueType::parse(ty), value, &ValueInfo::default())
    }

    fn at(x: f32, y: f32) -> Vec2 {
        Vec2::new(x, y)
    }

    #[test]
    fn up_is_finer_down_is_coarser_and_wandering_is_neither() {
        assert_eq!(gear(0.0), 1.0);
        assert_eq!(gear(STILL), 1.0);
        assert_eq!(gear(-STILL), 1.0);
        assert!((gear(-STILL - DECADE) - 0.1).abs() < 1e-6);
        assert!((gear(STILL + DECADE) - 10.0).abs() < 1e-4);
        assert_eq!(gear(-4000.0), 1e-3);
        assert_eq!(gear(4000.0), 1e2);
        assert_eq!(gear_name(1.0), None);
        assert_eq!(gear_name(0.1).as_deref(), Some("10x finer"));
        assert_eq!(gear_name(2.0).as_deref(), Some("2.0x coarser"));
    }

    #[test]
    fn a_change_of_gear_moves_nothing_and_coming_back_gives_the_value_back() {
        let mut scrub = Scrub::new(feel("inputs:gain", "double", 2.0), 2.0, at(0.0, 0.0));
        assert!((scrub.drag(at(100.0, 0.0), false) - 3.0).abs() < 1e-9);
        // Straight up: finer from here on, and the value stays.
        let before = scrub.value;
        assert!((scrub.drag(at(100.0, -200.0), false) - before).abs() < 1e-3);
        let fine = scrub.drag(at(200.0, -200.0), false) - before;
        assert!(fine > 0.0 && fine < 0.02, "{fine}");
        let mut odd = Scrub::new(feel("x", "double", 1.23456), 1.23456, at(0.0, 0.0));
        odd.drag(at(40.0, 0.0), false);
        assert_eq!(odd.drag(at(0.0, 0.0), false), 1.23456, "untidied");
    }

    #[test]
    fn values_answer_by_what_they_are() {
        // A degree every two pixels, held to 15 by a firm press.
        let mut turn = Scrub::new(feel("xformOp:rotateX", "float", 0.0), 0.0, at(0.0, 0.0));
        assert_eq!(turn.drag(at(90.0, 0.0), false), 45.0);
        assert_eq!(turn.drag(at(100.0, 0.0), true), 45.0);
        assert_eq!(turn.drag(at(106.0, 0.0), true), 60.0);
        // Whole numbers land on whole numbers, one a dozen pixels.
        let mut count = Scrub::new(feel("ids", "int", 3.0), 3.0, at(0.0, 0.0));
        assert_eq!(count.drag(at(24.0, 0.0), false), 5.0);
        assert_eq!(count.drag(at(29.0, 0.0), false), 5.0);
        // A frame every eight.
        let mut time = Scrub::new(feel("t", "timecode", 10.0), 10.0, at(0.0, 0.0));
        assert_eq!(time.drag(at(16.0, 0.0), false), 12.0);
        // A small number moves by its own size, a nought by one.
        assert!(feel("w", "float", 0.2).rate < feel("w", "float", 0.0).rate);
    }

    #[test]
    fn a_range_is_a_hand_wide_and_pulls_back_past_its_end() {
        let info = ValueInfo {
            low: Some(0.0),
            high: Some(10.0),
            ..ValueInfo::default()
        };
        let feel = Feel::of("x", ValueType::parse("double"), 5.0, &info);
        let mut scrub = Scrub::new(feel, 5.0, at(0.0, 0.0));
        let to = scrub.drag(at(140.0, 0.0), false);
        assert!((to - 10.0).abs() < 1e-6, "{to}");
        assert_eq!(scrub.drag(at(240.0, 0.0), false), 10.0);
        let past = scrub.past();
        assert!(past > 0.0 && past < 1.0, "{past}");
        // And straight back in at full speed.
        assert!(scrub.drag(at(210.0, 0.0), false) < 10.0);
    }

    #[test]
    fn numbers_read_with_the_places_that_say_something() {
        for (value, text) in [
            (0.0, "0"),
            (1.5, "1.5"),
            (-2.0, "-2"),
            (0.001234, "0.00123"),
            (123.456, "123.46"),
            (48_000.0, "48000"),
            (0.1 + 0.2, "0.3"),
        ] {
            assert_eq!(show(value), text);
        }
    }

    #[test]
    fn digits_in_a_text_turn_and_keep_their_width() {
        assert_eq!(runs("shot_010.v3"), vec![(5, 8), (10, 11)]);
        assert_eq!(runs("none"), vec![]);
        assert_eq!(turned("shot_010.v3", (5, 8), 15), "shot_025.v3");
        assert_eq!(turned("shot_010.v3", (10, 11), -9), "shot_010.v0");
        assert_eq!(turned("v9", (1, 2), 1), "v10");
    }
}
