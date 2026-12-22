//! Writing a token, a string or an asset path on an attribute.
//!
//! The scene's own value edit carries numbers. A text value goes in through
//! the layer's text instead, as Edit as text would write it: the one line
//! that gives the value is changed or added in the edit target's text, and
//! the text is applied, which touches only the specs that differ and is one
//! undo step.

use ovrig_scene::Scene;
use ovrig_types::{Error, PropertyInfo, Result, Status, ValueSource};

/// The most text of a layer this rewrites: a layer of caches takes longer
/// to write out and read back than a value is worth.
const LIMIT: usize = 24 << 20;

/// Whether an attribute's value is one text: a token, a string or an asset
/// path, and no array of them.
pub fn is_text(type_name: &str) -> bool {
    matches!(type_name, "token" | "string" | "asset")
}

/// The values a schema token takes, for the ones every scene has. The scene
/// does not report a token's allowed values.
pub fn known_values(name: &str) -> &'static [&'static str] {
    match name {
        "visibility" => &["inherited", "invisible"],
        "purpose" => &["default", "render", "proxy", "guide"],
        _ => &[],
    }
}

/// A value as the scene prints it (`"red"`, `@tex/a.png@`) without what
/// wraps it. `None` when the print was cut short, so the rest is unknown.
pub fn unwrapped(shown: &str) -> Option<String> {
    if shown.is_empty() {
        return Some(String::new());
    }
    [("\"", "\""), ("@", "@")]
        .iter()
        .find_map(|(open, close)| {
            shown
                .strip_prefix(open)
                .and_then(|rest| rest.strip_suffix(close))
        })
        .map(str::to_string)
}

/// A typed value as usda writes it.
fn literal(type_name: &str, typed: &str) -> std::result::Result<String, String> {
    if type_name == "asset" {
        let path = typed.trim().trim_matches('@');
        if path.contains('@') {
            return Err("An asset path has no @".into());
        }
        return Ok(format!("@{path}@"));
    }
    let mut out = String::from("\"");
    for c in typed.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c => out.push(c),
        }
    }
    out.push('"');
    Ok(out)
}

/// The byte after what starts at `at` when that is a comment, a string or
/// an asset path; `at` itself otherwise.
fn skipped(text: &str, at: usize) -> usize {
    let rest = &text[at..];
    let until = |from: usize, close: &str| {
        rest[from..]
            .find(close)
            .map_or(text.len(), |n| at + from + n + close.len())
    };
    if rest.starts_with('#') {
        return at + rest.find('\n').unwrap_or(rest.len());
    }
    if rest.starts_with("/*") {
        return until(2, "*/");
    }
    if rest.starts_with("@@@") {
        return until(3, "@@@");
    }
    if rest.starts_with('@') {
        return until(1, "@");
    }
    for quote in ["\"\"\"", "'''", "\"", "'"] {
        if !rest.starts_with(quote) {
            continue;
        }
        let bytes = rest.as_bytes();
        let mut i = quote.len();
        while i < bytes.len() {
            if bytes[i] == b'\\' {
                i += 2;
            } else if bytes[i..].starts_with(quote.as_bytes()) {
                return at + i + quote.len();
            } else {
                i += 1;
            }
        }
        return text.len();
    }
    at
}

/// Where the body of the prim whose spec starts at `from` opens and closes:
/// the byte of its `{` and of the `}` that matches it, past the prim's
/// metadata.
fn body(text: &str, from: usize) -> Option<(usize, usize)> {
    let bytes = text.as_bytes();
    let (mut round, mut curly) = (0, 0);
    let mut open = None;
    let mut at = from;
    while at < bytes.len() {
        if !text.is_char_boundary(at) {
            at += 1;
            continue;
        }
        let next = skipped(text, at);
        if next != at {
            at = next;
            continue;
        }
        match bytes[at] {
            b'(' => round += 1,
            b')' => round -= 1,
            b'{' if round == 0 => {
                open = open.or(Some(at));
                curly += 1;
            }
            b'}' if round == 0 => {
                curly -= 1;
                if curly == 0 {
                    return open.map(|open| (open, at));
                }
            }
            _ => {}
        }
        at += 1;
    }
    None
}

fn byte_of(text: &str, (line, column): (u32, u32)) -> Option<usize> {
    let mut start = 0;
    for _ in 1..line {
        start += text[start..].find('\n')? + 1;
    }
    let at = start + column.saturating_sub(1) as usize;
    text.is_char_boundary(at).then_some(at)
}

fn line_start(text: &str, at: usize) -> usize {
    text[..at].rfind('\n').map_or(0, |n| n + 1)
}

fn indent_of(text: &str, at: usize) -> String {
    text[line_start(text, at)..]
        .chars()
        .take_while(|c| *c == ' ' || *c == '\t')
        .collect()
}

/// Gives the property whose spec is on the line at `at` a value: the value
/// it has there is replaced, else one is added.
fn with_value(text: &str, at: usize, name: &str, literal: &str) -> Option<String> {
    let line = line_start(text, at);
    let end = text[line..].find('\n').map_or(text.len(), |n| line + n);
    // The name, whole: not the end of a longer one.
    let after = text[line..end].match_indices(name).find_map(|(n, _)| {
        let before = text[..line + n].chars().next_back();
        let after = line + n + name.len();
        let next = text[after..].chars().next();
        (before.is_none_or(char::is_whitespace)
            && next.is_none_or(|c| c.is_whitespace() || matches!(c, '.' | '=' | '(')))
        .then_some(after)
    })?;
    let rest = &text[after..];
    if rest.starts_with('.') {
        // The line gives its keys or its connection: the default goes on a
        // line of its own before it.
        let declared = &text[line..after];
        return Some(format!(
            "{}{declared} = {literal}\n{}",
            &text[..line],
            &text[line..]
        ));
    }
    let gap = rest.len() - rest.trim_start_matches([' ', '\t']).len();
    if !rest[gap..].starts_with('=') {
        return Some(format!("{} = {literal}{rest}", &text[..after]));
    }
    let value = after + gap + 1;
    let value = value + (text[value..].len() - text[value..].trim_start().len());
    let mut stop = skipped(text, value);
    if stop == value {
        // `None`, a blocked value.
        stop += text[value..]
            .find(|c: char| !c.is_alphanumeric())
            .unwrap_or(text.len() - value);
    }
    Some(format!("{}{literal}{}", &text[..value], &text[stop..]))
}

/// Adds `over`s down to a prim at `names` under the prim whose spec is at
/// `from`, or at the end of the layer, holding one property line.
fn with_property(text: &str, from: Option<usize>, names: &[&str], line: &str) -> Option<String> {
    let step = "    ";
    let (at, outer, lead) = match from {
        None => (text.len(), String::new(), "\n"),
        Some(from) => {
            let (open, close) = body(text, from)?;
            let inner = indent_of(text, from) + step;
            if names.is_empty() {
                // The prim itself: at the top of its body.
                return Some(format!(
                    "{}\n{inner}{line}{}",
                    &text[..=open],
                    &text[open + 1..]
                ));
            }
            // A prim under it: last, so its siblings keep their order.
            (line_start(text, close).max(open + 1), inner, "\n")
        }
    };
    let mut block = String::new();
    let mut indent = outer;
    for name in names {
        block += &format!("{indent}over \"{name}\"\n{indent}{{\n");
        indent += step;
    }
    block += &format!("{indent}{line}\n");
    for _ in names {
        indent.truncate(indent.len() - step.len());
        block += &format!("{indent}}}\n");
    }
    Some(format!("{}{lead}{block}{}", &text[..at], &text[at..]))
}

/// Writes `typed` on a token, string or asset attribute, in the edit target
/// and as its default, as one undo step named `label`. The caller records
/// the step. Returns whether anything changed.
pub fn write(
    scene: &mut dyn Scene,
    property: &PropertyInfo,
    typed: &str,
    label: &str,
) -> Result<bool> {
    let refused = |why: String| Error::new(Status::InvalidArgument, why);
    if matches!(
        property.source,
        ValueSource::Samples | ValueSource::Clips | ValueSource::Spline
    ) {
        return Err(refused(format!(
            "{} is keyed: change its keys in File > Edit as text",
            property.name
        )));
    }
    let literal = literal(&property.type_name, typed).map_err(refused)?;
    let Some(layer) = scene.text_layers().into_iter().find(|l| l.edit_target) else {
        return Err(refused("There is no layer to edit".into()));
    };
    let path = scene.path_text(property.path)?;
    let prim = path.split('.').next().unwrap_or(&path).to_string();
    let read = scene.layer_text(&layer.identifier, Some(&path))?;
    let too_long = |text: &str| {
        (text.len() > LIMIT).then(|| {
            refused(format!(
                "{} is too big to write a text value into",
                layer.name
            ))
        })
    };
    if let Some(error) = too_long(&read.text) {
        return Err(error);
    }
    let odd = || refused(format!("{} could not be edited", layer.name));
    let text = match read.located.and_then(|at| byte_of(&read.text, at)) {
        Some(at) => with_value(&read.text, at, &property.name, &literal).ok_or_else(odd)?,
        None => {
            // Of the schemas' own text attributes, purpose is a uniform one.
            let kind = match property.name.as_str() {
                "purpose" => "uniform ",
                _ if property.custom => "custom ",
                _ => "",
            };
            let line = format!("{kind}{} {} = {literal}", property.type_name, property.name);
            // The deepest of the prim and its ancestors the layer has a
            // spec for takes the new one.
            let names: Vec<&str> = prim.split('/').skip(1).collect();
            let mut found = None;
            for depth in (1..=names.len()).rev() {
                let at = format!("/{}", names[..depth].join("/"));
                let here = scene.layer_text(&layer.identifier, Some(&at))?;
                if let Some(at) = here.located.and_then(|at| byte_of(&read.text, at)) {
                    found = Some((depth, at));
                    break;
                }
            }
            let (depth, from) = found.map_or((0, None), |(d, at)| (d, Some(at)));
            with_property(&read.text, from, &names[depth..], &line).ok_or_else(odd)?
        }
    };
    let changed = scene
        .apply_layer_text(&layer.identifier, &text, label)
        .map_err(|error| refused(error.message))?;
    scene.settle();
    Ok(changed > 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    const LAYER: &str = r#"#usda 1.0
def Xform "A" (
    doc = "a { brace ( in words"
)
{
    uniform token mode = "slow" (
        doc = "how"
    )
    token look
    asset tex.timeSamples = {
        1: @a.png@,
    }
    def Scope "B"
    {
    }
}
"#;

    fn at(what: &str) -> usize {
        LAYER.find(what).unwrap()
    }

    #[test]
    fn a_value_is_replaced_or_added_where_its_property_is() {
        let out = with_value(LAYER, at("mode"), "mode", "\"fast\"").unwrap();
        assert_eq!(out, LAYER.replace("\"slow\"", "\"fast\""));
        let out = with_value(LAYER, at("look"), "look", "\"red\"").unwrap();
        assert_eq!(out, LAYER.replace("token look", "token look = \"red\""));
        let out = with_value(LAYER, at("tex.time"), "tex", "@b.png@").unwrap();
        assert!(
            out.contains("    asset tex = @b.png@\n    asset tex.timeSamples = {"),
            "{out}"
        );
    }

    #[test]
    fn a_property_new_to_the_layer_goes_in_the_deepest_prim_it_has() {
        let out = with_property(LAYER, Some(at("def Xform")), &[], "token v = \"x\"").unwrap();
        assert!(
            out.contains(")\n{\n    token v = \"x\"\n    uniform"),
            "{out}"
        );
        let out = with_property(LAYER, Some(at("def Scope")), &["C"], "token v = \"x\"").unwrap();
        assert!(
            out.contains(
                "    def Scope \"B\"\n    {\n\n        over \"C\"\n        {\n            \
                 token v = \"x\"\n        }\n    }\n}"
            ),
            "{out}"
        );
        let out = with_property(LAYER, None, &["Z", "Y"], "token v = \"x\"").unwrap();
        assert!(
            out.ends_with(
                "\nover \"Z\"\n{\n    over \"Y\"\n    {\n        token v = \"x\"\n    }\n}\n"
            ),
            "{out}"
        );
    }

    #[test]
    fn typed_text_is_quoted_and_a_shown_value_unwrapped() {
        assert_eq!(literal("string", "a \"b\" \\").unwrap(), r#""a \"b\" \\""#);
        assert_eq!(literal("asset", "@x.png@").unwrap(), "@x.png@");
        assert!(literal("asset", "a@b").is_err());
        assert_eq!(unwrapped("\"red\"").as_deref(), Some("red"));
        assert_eq!(unwrapped("@./t.png@").as_deref(), Some("./t.png"));
        assert_eq!(unwrapped("").as_deref(), Some(""));
        assert_eq!(unwrapped("\"long and cut..."), None);
    }
}
