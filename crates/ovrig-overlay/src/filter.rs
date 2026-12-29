//! What a filter field keeps of a list.
//!
//! One set of rules for every list, those of the nxt editor's: what is typed
//! is found anywhere in a name, whatever its case, `*` stands for anything,
//! and commas part terms any of which may match. `|` parts them too, as in
//! mix. Every other character is itself: a `.` or a `[` is common in names,
//! and a half-typed pattern never empties a list. A term with a `/` is looked
//! for in the whole path.

/// What a filter's text keeps.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Filter {
    terms: Vec<Term>,
    cased: bool,
}

/// One of the terms: what has to be there, in this order.
#[derive(Clone, Debug, PartialEq)]
struct Term {
    parts: Vec<String>,
    path: bool,
}

impl Filter {
    /// The filter `text` is, minding case when `cased`. One of nothing but
    /// `*`, separators and spaces keeps everything.
    pub fn new(text: &str, cased: bool) -> Filter {
        let term = |term: &str| {
            let parts = term.trim().split('*').filter(|part| !part.is_empty());
            let fold = |part: &str| match cased {
                true => part.to_string(),
                false => part.to_lowercase(),
            };
            let parts: Vec<String> = parts.map(fold).collect();
            let path = term.contains('/');
            (!parts.is_empty()).then_some(Term { parts, path })
        };
        Filter {
            terms: text.split([',', '|']).filter_map(term).collect(),
            cased,
        }
    }

    /// Whether it keeps everything.
    pub fn is_empty(&self) -> bool {
        self.terms.is_empty()
    }

    /// Whether something with this name, at this path, is kept.
    pub fn keeps(&self, name: &str, path: &str) -> bool {
        self.keeps_any([name], [path])
    }

    /// Whether something is kept that goes by any of these names and paths.
    pub fn keeps_any<'a>(
        &self,
        names: impl IntoIterator<Item = &'a str> + Clone,
        paths: impl IntoIterator<Item = &'a str> + Clone,
    ) -> bool {
        self.is_empty()
            || self.terms.iter().any(|term| match term.path {
                true => paths.clone().into_iter().any(|p| self.has(p, term)),
                false => names.clone().into_iter().any(|n| self.has(n, term)),
            })
    }

    fn has(&self, text: &str, term: &Term) -> bool {
        if self.cased {
            return in_order(text, &term.parts, |text, part| text.find(part));
        }
        if text.is_ascii() {
            return in_order(text, &term.parts, find_ascii);
        }
        let folded = text.to_lowercase();
        in_order(&folded, &term.parts, |text, part| text.find(part))
    }
}

/// Whether `text` has all the parts, each after the one before it.
fn in_order(text: &str, parts: &[String], find: impl Fn(&str, &str) -> Option<usize>) -> bool {
    let mut rest = text;
    parts.iter().all(|part| match find(rest, part) {
        Some(at) => {
            rest = &rest[at + part.len()..];
            true
        }
        None => false,
    })
}

/// Where `part`, in lower case, is in `text`, which is ASCII. It makes no
/// copy: a list of thousands is gone through between two frames.
fn find_ascii(text: &str, part: &str) -> Option<usize> {
    let mut windows = text.as_bytes().windows(part.len());
    windows.position(|w| w.eq_ignore_ascii_case(part.as_bytes()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kept<'a>(text: &str, cased: bool, of: &[&'a str]) -> Vec<&'a str> {
        let filter = Filter::new(text, cased);
        let name = |path: &str| path.rsplit('/').next().unwrap_or_default().to_string();
        let keeps = |path: &&&str| filter.keeps(&name(path), path);
        of.iter().filter(keeps).copied().collect()
    }

    const ALL: [&str; 5] = [
        "/Rig/Arm_L/hand_ctl",
        "/Rig/Arm_L",
        "/Rig/leg.L[2]",
        "/Rig/spine_ctl",
        "/Rig/\u{c9}paule",
    ];

    #[test]
    fn a_term_is_found_anywhere_in_a_name_whatever_its_case() {
        assert_eq!(kept("CTL", false, &ALL), [ALL[0], ALL[3]]);
        assert_eq!(kept("arm", false, &ALL), [ALL[1]], "not in a parent's name");
        assert_eq!(kept("\u{e9}pa", false, &ALL), [ALL[4]]);
        assert_eq!(kept("arm", true, &ALL), [""; 0]);
        assert_eq!(kept("Arm", true, &ALL), [ALL[1]]);
    }

    #[test]
    fn a_star_is_anything_and_commas_or_bars_part_terms() {
        assert_eq!(kept("h*ctl", false, &ALL), [ALL[0]]);
        assert_eq!(kept("ctl*h", false, &ALL), [""; 0], "in that order");
        assert_eq!(kept("ll*l", false, &["ball", "ball_l"]), ["ball_l"]);
        assert_eq!(kept("hand , leg", false, &ALL), [ALL[0], ALL[2]]);
        assert_eq!(kept("hand|leg", false, &ALL), [ALL[0], ALL[2]]);
        assert_eq!(kept("hand,", false, &ALL), [ALL[0]]);
    }

    #[test]
    fn a_term_with_a_slash_is_of_the_whole_path() {
        assert_eq!(kept("arm_l/", false, &ALL), [ALL[0]]);
        assert_eq!(kept("/rig/*ctl", false, &ALL), [ALL[0], ALL[3]]);
    }

    #[test]
    fn nothing_typed_is_a_pattern_that_empties_a_list() {
        for blank in ["", "  ", "*", "*,*", " , |", "**"] {
            assert!(Filter::new(blank, false).is_empty(), "{blank:?}");
            assert_eq!(kept(blank, false, &ALL), ALL);
        }
        assert_eq!(kept("leg.l[", false, &ALL), [ALL[2]]);
        assert_eq!(kept("leg.*2]", false, &ALL), [ALL[2]]);
        assert_eq!(kept("(", false, &["a(b"]), ["a(b"]);
    }
}
