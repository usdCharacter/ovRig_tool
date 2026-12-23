//! How wide the overlay's text is. The renderer draws text in Poppins from a
//! distance-field atlas; layout measures with the same advances, so a panel
//! can centre, right-align and cut text without asking the renderer.

#[path = "font_advances.rs"]
mod advances;

/// The advance of a geometric mark the renderer draws itself.
const MARK: f32 = 0.62;

/// The baseline's offset below a text origin, as a fraction of the text size.
pub const BASELINE: f32 = 0.84;

/// A character's advance in em (the text size). A character the font lacks
/// measures as `?`, which is what the renderer draws for it.
pub fn advance(ch: char) -> f32 {
    match ch {
        ' '..='~' => advances::ADVANCES[ch as usize - 32],
        '\u{2026}' => 3.0 * advance('.'),
        '\u{25cf}' | '\u{25c6}' | '\u{25b8}' | '\u{25be}' => MARK,
        _ => advance('?'),
    }
}

/// The width of `text` at `size` pixels.
pub fn width(text: &str, size: f32) -> f32 {
    size * text.chars().map(advance).sum::<f32>()
}

/// How many leading characters of `text` fit in `width` pixels at `size`.
pub fn fitting(text: &str, width: f32, size: f32) -> usize {
    let mut used = 0.0;
    for (i, ch) in text.chars().enumerate() {
        used += advance(ch) * size;
        if used > width {
            return i;
        }
    }
    text.chars().count()
}

/// `text` cut to `width` pixels at `size`, ending in an ellipsis when cut.
pub fn fit(text: &str, width: f32, size: f32) -> String {
    if self::width(text, size) <= width {
        return text.to_string();
    }
    let dots = advance('\u{2026}') * size;
    let keep = fitting(text, (width - dots).max(0.0), size);
    let mut cut: String = text.chars().take(keep).collect();
    cut.push('\u{2026}');
    cut
}

/// `text` cut to `width` pixels at `size` from its start, beginning with an
/// ellipsis when cut: a long path keeps its last names, which tell paths
/// with the same start apart.
pub fn fit_end(text: &str, width: f32, size: f32) -> String {
    if self::width(text, size) <= width {
        return text.to_string();
    }
    let room = (width - advance('\u{2026}') * size).max(0.0);
    let chars: Vec<char> = text.chars().collect();
    let mut used = 0.0;
    let mut start = chars.len();
    while start > 0 {
        let w = advance(chars[start - 1]) * size;
        if used + w > room {
            break;
        }
        used += w;
        start -= 1;
    }
    let mut cut = String::from('\u{2026}');
    cut.extend(&chars[start..]);
    cut
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_path_cut_from_its_start_keeps_its_last_names() {
        let path =
            "/CyborgArm/Socket/Shoulder/Elbow/Wrist/Middle_Proximal/Middle_Middle/Middle_Distal";
        assert_eq!(fit_end(path, 1000.0, 13.0), path, "what fits is left whole");
        let room = width(path, 13.0) / 2.0;
        let cut = fit_end(path, room, 13.0);
        assert!(
            cut.starts_with('\u{2026}') && cut.ends_with("/Middle_Distal"),
            "{cut}"
        );
        assert!(width(&cut, 13.0) <= room);
        assert_eq!(fit_end(path, 0.0, 13.0), "\u{2026}");
    }

    #[test]
    fn text_measures_by_its_letters_not_their_count() {
        assert!(width("iii", 10.0) < width("mmm", 10.0));
        assert!((width("ab", 20.0) - 2.0 * width("ab", 10.0)).abs() < 1e-4);
        assert_eq!(width("", 12.0), 0.0);
        assert_eq!(
            advance('\u{e9}'),
            advance('?'),
            "a missing glyph draws as ?"
        );
    }

    #[test]
    fn cut_text_fits_and_says_it_was_cut() {
        let cut = fit("unitScaleFactor", 60.0, 13.0);
        assert!(cut.ends_with('\u{2026}'));
        assert!(width(&cut, 13.0) <= 60.0);
        assert_eq!(fit("tx", 60.0, 13.0), "tx");
        assert_eq!(fitting("abc", 0.0, 13.0), 0);
        assert_eq!(fitting("abc", 1.0e6, 13.0), 3);
    }
}
