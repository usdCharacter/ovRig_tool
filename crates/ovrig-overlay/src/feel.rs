//! What a drag feels like whatever it moves: the gear it is in, and how a
//! number reads beside the hand.

/// How far from its line a drag may stray before the gear changes.
pub const STILL: f32 = 28.0;
/// Pixels past the still zone that make ten times the difference.
pub const DECADE: f32 = 84.0;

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

#[cfg(test)]
mod tests {
    use super::*;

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
}
