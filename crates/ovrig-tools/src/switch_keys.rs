//! Keys for a switch that changes only the frames it is for.
//!
//! An IK/FK or a space switch puts new values on a control's channels at the
//! current frame. A key there alone would reach both ways. Before it, a
//! channel with no other key would take the new value at every frame, and
//! one with an earlier key would blend toward it: so each channel is first
//! keyed on the frame before at what it shows there. After it, the switch
//! would blend toward its own next key, and a channel with no key there
//! would keep the new value when the switch goes back: so the switch and the
//! channels hold to the switch's next key, where each is keyed at what it
//! showed. A key a channel already has before that one is the animator's
//! and stays. With no later key on the switch, it holds from here on.
//!
//! Plain keys do for a channel whose curve they would not bend. A curve
//! that would bend is written whole, which on a heavy rig takes far longer
//! to undo.

use crate::graph_editor::GraphEditor;
use ovrig_core::{Command, Session};
use ovrig_scene::Scene;
use ovrig_types::{
    AnimLayer, CurveEdit, CurveInfo, CurveSource, Extrapolation, Interp, Key, PathId,
};

/// Two keys closer than this are one key.
const SAME_FRAME: f64 = 1e-6;

/// One switch and the values that go with it, the switch's own among them.
pub(crate) struct Switched {
    /// The attribute that switches.
    pub(crate) switch: PathId,
    /// Every channel's new value.
    pub(crate) values: Vec<(PathId, f64)>,
}

fn set(attribute: PathId, time: f64, value: f64) -> Command {
    Command::SetValues {
        attribute,
        time,
        values: vec![value],
    }
}

/// The curve a key on a channel goes on: the active animation layer's,
/// where the rig has layers. `None` when that layer has none for it yet.
fn keyed_curve(scene: &mut dyn Scene, layers: &[AnimLayer], attribute: PathId) -> Option<PathId> {
    match GraphEditor::layer_curve(scene, layers, attribute) {
        None => Some(attribute),
        Some(found) => found.map(|(id, _)| id),
    }
}

/// What a curve shows at a frame, `NAN` for nothing.
fn shown_at(scene: &dyn Scene, curve: PathId, time: f64) -> f64 {
    scene
        .curve_values(curve, time, time + 1.0, 2)
        .first()
        .copied()
        .unwrap_or(f64::NAN)
}

/// The commands that author switches' values: rest values in the rig
/// workspaces, and in the others keys at the current frame that hold to
/// each switch's next key, with the frames before and after left as they
/// were.
pub(crate) fn commands(
    scene: &mut dyn Scene,
    session: &Session,
    switched: &[Switched],
) -> Vec<Command> {
    let values = || switched.iter().flat_map(|s| s.values.iter().copied());
    if session.workspace.starts_with("rig") {
        return values()
            .map(|(attribute, value)| set(attribute, f64::NAN, value))
            .collect();
    }
    let time = session.time();
    let before = (time > session.range.start).then_some(time - 1.0);
    let mut out = Vec::new();
    let layers = scene.anim_layers();
    let mut unheld = Vec::new();
    for one in switched {
        let until = keyed_curve(scene, &layers, one.switch).and_then(|curve| {
            scene
                .curve_keys(curve)
                .iter()
                .map(|k| k.time)
                .find(|t| *t > time + SAME_FRAME)
        });
        for &(attribute, value) in &one.values {
            let Some(curve) = keyed_curve(scene, &layers, attribute) else {
                unheld.push((attribute, value, until));
                continue;
            };
            let Some(info) = scene.curve(curve).filter(|info| info.editable) else {
                continue;
            };
            let span = Span {
                time,
                before: before.map(|at| (at, shown_at(scene, curve, at))),
                until: until.map(|at| (at, shown_at(scene, curve, at))),
            };
            let keys = scene.curve_keys(curve);
            if let Some(plain) = plain(&keys, &span, &info) {
                if let Some((at, shown)) = span.before.filter(|_| plain.before) {
                    out.push(set(curve, at, shown));
                }
                if let Some((at, shown)) = span.until {
                    if plain.hold {
                        out.push(set(attribute, at - 1.0, value));
                    }
                    if plain.until {
                        out.push(set(curve, at, shown));
                    }
                }
            } else if let Some(keys) = held(&keys, &span, info.hermite) {
                out.push(Command::EditCurve {
                    attribute: curve,
                    edit: CurveEdit::Replace {
                        keys,
                        pre: None,
                        post: None,
                    },
                });
                // Samples join up in straight lines and cannot hold.
                if let Some((at, _)) = span.until.filter(|_| info.source == CurveSource::Samples) {
                    let own = scene
                        .curve_keys(curve)
                        .iter()
                        .any(|k| k.time > time + SAME_FRAME && k.time < at - SAME_FRAME);
                    if !own && at - 1.0 > time + SAME_FRAME {
                        out.push(set(attribute, at - 1.0, value));
                    }
                }
            }
        }
    }
    // The active layer has no curve for these yet, and the first key makes
    // one. What they show at a frame is the mix of the layers there, which
    // only the scene at that frame can say.
    let mut frames: Vec<f64> = Vec::new();
    if !unheld.is_empty() {
        frames.extend(before);
        frames.extend(unheld.iter().filter_map(|(_, _, until)| *until));
        frames.sort_by(f64::total_cmp);
        frames.dedup();
    }
    for &at in &frames {
        if scene.set_time(at).is_err() {
            continue;
        }
        for &(attribute, value, until) in &unheld {
            if Some(at) != before && Some(at) != until {
                continue;
            }
            let shown = scene
                .attribute_value(attribute)
                .and_then(|v| v.first().copied());
            let Some(shown) = shown.filter(|v| v.is_finite()) else {
                continue;
            };
            if Some(at) == until && at - 1.0 > time + SAME_FRAME {
                out.push(set(attribute, at - 1.0, value));
            }
            out.push(set(attribute, at, shown));
        }
    }
    if !frames.is_empty() {
        // The scene was at this time a moment ago.
        let _ = scene.set_time(time);
    }
    out.extend(values().map(|(attribute, value)| set(attribute, time, value)));
    out
}

/// The frames a switch is for on one curve, and what the curve shows
/// outside them.
struct Span {
    /// The switch's frame.
    time: f64,
    /// The frame before and the curve's value there; `None` at the start
    /// of the range, which has nothing before it to keep.
    before: Option<(f64, f64)>,
    /// The switch's next key and the curve's value there.
    until: Option<(f64, f64)>,
}

/// Which keys beside the switch's own a curve needs, where plain ones do.
#[derive(Debug, PartialEq)]
struct Plain {
    /// One on the frame before.
    before: bool,
    /// One at the new value on the frame before the switch's next key.
    hold: bool,
    /// One at the switch's next key.
    until: bool,
}

/// The plain keys that leave the curve outside the span as it is, or `None`
/// when they would bend it.
fn plain(keys: &[Key], span: &Span, info: &CurveInfo) -> Option<Plain> {
    let before = match span.before {
        Some((_, shown)) => plain_before(keys, span.time, shown)?,
        None => false,
    };
    let (hold, until) = match span.until {
        Some((at, shown)) => plain_until(keys, span.time, at, shown, info)?,
        None => (false, false),
    };
    Some(Plain {
        before,
        hold,
        until,
    })
}

/// Whether a key's own out tangent turns when it gets a new key before it.
fn turns(keys: &[Key], i: usize) -> bool {
    keys[i].post_auto && keys[i].next_interp == Interp::Curve && i + 1 < keys.len()
}

/// Whether plain keys from `time` on hold to the switch's next key at
/// `until`, where the curve shows `shown`, and leave the curve from there as
/// it is: with whether the hold needs a key of its own on the frame before
/// `until`, and whether `until` needs one. `None` when they would not.
fn plain_until(
    keys: &[Key],
    time: f64,
    until: f64,
    shown: f64,
    info: &CurveInfo,
) -> Option<(bool, bool)> {
    let next = keys.iter().position(|k| k.time > time + SAME_FRAME);
    if next.is_some_and(|i| turns(keys, i)) {
        return None;
    }
    // A key of the channel's own comes first: from it on nothing changes.
    if next.is_some_and(|i| keys[i].time < until - SAME_FRAME) {
        return Some((false, false));
    }
    let there = next.is_some_and(|i| (keys[i].time - until).abs() < SAME_FRAME);
    let last = keys.iter().rfind(|k| k.time <= time + SAME_FRAME);
    let held = match last {
        Some(key) if key.next_interp == Interp::Held => true,
        // The switch's own key is there already, with tangents of its own.
        Some(key) if (key.time - time).abs() < SAME_FRAME => return None,
        // Beyond the last key the curve runs level or it bends.
        Some(key) if next.is_some() || !level(key, shown) => return None,
        _ => false,
    };
    if !there
        && next.is_none()
        && !keys.is_empty()
        && info.post_extrapolation != Extrapolation::Constant
    {
        return None;
    }
    if !there
        && last.is_none()
        && !keys.is_empty()
        && info.pre_extrapolation != Extrapolation::Constant
    {
        return None;
    }
    if !there && !shown.is_finite() {
        return None;
    }
    Some((!held && until - 1.0 > time + SAME_FRAME, !there))
}

/// Whether a curve's last key runs level at `shown`: past the last key the
/// curve does, and an automatic tangent stays level toward a key of the
/// same value.
fn level(key: &Key, shown: f64) -> bool {
    key.next_interp == Interp::Curve
        && key.post_auto
        && key.pre_slope.abs() < SAME_FRAME
        && (shown - key.value).abs() < SAME_FRAME
}

/// Whether plain keys on the frame before `time` and at it leave the curve
/// before them as it is, with whether the first of the two is needed: a key
/// may be there. `None` when a plain key would bend the curve.
fn plain_before(keys: &[Key], time: f64, shown: f64) -> Option<bool> {
    let before = time - 1.0;
    let earlier = keys.iter().rfind(|k| k.time < before - SAME_FRAME);
    if let Some(key) = keys.iter().find(|k| (k.time - before).abs() < SAME_FRAME) {
        // Its automatic tangents turn to the switch's key.
        let turns = earlier.is_some_and(|k| k.next_interp == Interp::Curve) && key.pre_auto;
        return (!turns).then_some(false);
    }
    if !shown.is_finite() {
        return None;
    }
    let Some(earlier) = earlier else {
        return Some(true);
    };
    let last = !keys.iter().any(|k| k.time > before + SAME_FRAME);
    (earlier.next_interp == Interp::Held || (last && level(earlier, shown))).then_some(true)
}

/// A curve's keys with the switch's own at `span.time`, held to the switch's
/// next key, and the curve outside the span as it was. The value of a new
/// key at `span.time` is for the switch to set. `None` when the curve shows
/// nothing there to hold.
fn held(keys: &[Key], span: &Span, hermite: bool) -> Option<Vec<Key>> {
    let time = span.time;
    let at = |t: f64| keys.iter().position(|k| (k.time - t).abs() < SAME_FRAME);
    let next = keys.iter().find(|k| k.time > time + SAME_FRAME);
    let shown = [span.before, span.until]
        .into_iter()
        .flatten()
        .map(|(_, shown)| shown)
        .find(|v| v.is_finite())?;
    // The key at the switch carries the segment it splits, so what follows
    // is as straight, stepped or curved as it was.
    let mut own = match at(time) {
        Some(i) => keys[i],
        None => Key {
            time,
            value: shown,
            pre_value: shown,
            next_interp: match (keys.iter().rfind(|k| k.time < time), next) {
                (Some(from), Some(_)) => from.next_interp,
                _ => Interp::Curve,
            },
            pre_auto: true,
            post_auto: true,
            ..Key::default()
        },
    };
    let mut out = match span.before {
        Some((before, shown)) => held_before(keys, before, shown, hermite)?,
        None => keys
            .iter()
            .filter(|k| k.time < time - SAME_FRAME)
            .copied()
            .collect(),
    };
    let after = match span.until {
        Some((until, shown)) => {
            let holds = next.is_none_or(|k| k.time > until - SAME_FRAME);
            if holds {
                own.next_interp = Interp::Held;
            }
            held_after(keys, time, (until, shown), holds, hermite)
        }
        None => keys
            .iter()
            .filter(|k| k.time > time + SAME_FRAME)
            .copied()
            .collect(),
    };
    out.push(own);
    out.extend(after);
    out.iter().all(|k| k.value.is_finite()).then_some(out)
}

/// The keys up to one on the frame `before` a switch, held up to it, and the
/// curve before that as it was. `shown` is the curve's value there. `None`
/// when it shows nothing there to hold.
fn held_before(keys: &[Key], before: f64, shown: f64, hermite: bool) -> Option<Vec<Key>> {
    let mut out: Vec<Key> = keys
        .iter()
        .filter(|k| k.time < before - SAME_FRAME)
        .copied()
        .collect();
    let mut hold = match keys.iter().find(|k| (k.time - before).abs() < SAME_FRAME) {
        // A key that is there keeps its value; only its shape is settled.
        Some(key) => settled(*key),
        None => {
            if !shown.is_finite() {
                return None;
            }
            let mut key = Key {
                time: before,
                value: shown,
                pre_value: shown,
                ..Key::default()
            };
            if let (Some(from), Some(to)) = (
                out.last_mut(),
                keys.iter().find(|k| k.time > before + SAME_FRAME),
            ) {
                if from.next_interp == Interp::Curve {
                    let cut = split(from, to, before, hermite);
                    *from = cut.from;
                    (key.pre_slope, key.pre_width) = (cut.slope, cut.into);
                }
            }
            key
        }
    };
    hold.next_interp = Interp::Held;
    out.push(hold);
    Some(out)
}

/// The keys after a switch at `time`, with one at the switch's next key,
/// `until`, where the curve shows its value, when the new value `holds` to
/// there. The curve from there on, or from an earlier key of its own, is as
/// it was.
fn held_after(
    keys: &[Key],
    time: f64,
    (until, shown): (f64, f64),
    holds: bool,
    hermite: bool,
) -> Vec<Key> {
    let first = keys.iter().position(|k| k.time > time + SAME_FRAME);
    let mut out: Vec<Key> = first.map(|i| keys[i..].to_vec()).unwrap_or_default();
    if let Some(i) = first {
        if turns(keys, i) {
            out[0] = settled(out[0]);
        }
    }
    let there = out.first().is_some_and(|k| k.time < until + SAME_FRAME);
    if !holds || there || !shown.is_finite() {
        return out;
    }
    let from = keys.iter().rfind(|k| k.time <= time + SAME_FRAME);
    let mut key = Key {
        time: until,
        value: shown,
        pre_value: shown,
        next_interp: from.map_or(Interp::Linear, |k| k.next_interp),
        ..Key::default()
    };
    match (from, out.first_mut()) {
        (Some(from), Some(to)) if from.next_interp == Interp::Curve => {
            let cut = split(from, to, until, hermite);
            key.pre_slope = cut.slope;
            (key.post_slope, key.post_width) = (cut.slope, cut.out);
            to.pre_width = cut.to;
            *to = settled(*to);
        }
        // Past the last key the curve goes on as it did.
        (Some(from), None) => {
            key.post_slope = from.post_slope;
            key.post_width = from.post_width;
            key.post_auto = from.post_auto;
            key.pre_auto = from.post_auto;
        }
        _ => {}
    }
    out.insert(0, key);
    out
}

/// A key whose automatic tangents are the ones it shows now, so a new
/// neighbour does not turn them.
fn settled(key: Key) -> Key {
    Key {
        pre_auto: false,
        post_auto: false,
        ..key
    }
}

/// A curved segment cut at a frame: what its two keys and one at the cut
/// need for the curve to keep its shape.
struct Cut {
    /// The first key, its out tangent shortened to the part before the cut.
    from: Key,
    /// The slope at the cut.
    slope: f64,
    /// The length of the in tangent at the cut.
    into: f64,
    /// The length of the out tangent there.
    out: f64,
    /// The length left to the second key's in tangent.
    to: f64,
}

/// Cuts the curved segment between two keys at a frame.
fn split(from: &Key, to: &Key, at: f64, hermite: bool) -> Cut {
    let span = to.time - from.time;
    let (out, into) = if hermite {
        (span / 3.0, span / 3.0)
    } else {
        (from.post_width, to.pre_width)
    };
    let arrives = if to.dual { to.pre_value } else { to.value };
    let points = [
        [from.time, from.value],
        [from.time + out, from.value + from.post_slope * out],
        [to.time - into, arrives - to.pre_slope * into],
        [to.time, arrives],
    ];
    let mix =
        |a: [f64; 2], b: [f64; 2], u: f64| [a[0] + (b[0] - a[0]) * u, a[1] + (b[1] - a[1]) * u];
    // The control points either side of the cut, and the cut.
    let halves = |u: f64| {
        let (a, b, c) = (
            mix(points[0], points[1], u),
            mix(points[1], points[2], u),
            mix(points[2], points[3], u),
        );
        let (d, e) = (mix(a, b, u), mix(b, c, u));
        [a, d, mix(d, e, u), e, c]
    };
    // Time only rises along the segment, so halving finds the frame.
    let (mut low, mut high) = (0.0, 1.0);
    for _ in 0..60 {
        let middle = (low + high) * 0.5;
        if halves(middle)[2][0] < at {
            low = middle;
        } else {
            high = middle;
        }
    }
    let [first, before, cut, after, last] = halves((low + high) * 0.5);
    let run = after[0] - before[0];
    let slope = if run > SAME_FRAME {
        (after[1] - before[1]) / run
    } else {
        0.0
    };
    Cut {
        from: Key {
            post_width: first[0] - from.time,
            ..settled(*from)
        },
        slope,
        into: (cut[0] - before[0]).max(0.0),
        out: (after[0] - cut[0]).max(0.0),
        to: (to.time - last[0]).max(0.0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(time: f64, value: f64, next_interp: Interp) -> Key {
        Key {
            time,
            value,
            pre_value: value,
            next_interp,
            ..Key::default()
        }
    }

    /// The curve's value at a time: what the scene evaluates.
    fn value_at(keys: &[Key], time: f64) -> f64 {
        let Some(i) = keys.iter().rposition(|k| k.time <= time) else {
            return keys[0].value;
        };
        let from = &keys[i];
        let Some(to) = keys.get(i + 1).filter(|_| from.time < time) else {
            return from.value;
        };
        match from.next_interp {
            Interp::Held => from.value,
            Interp::Curve => {
                let x = [
                    from.time,
                    from.time + from.post_width,
                    to.time - to.pre_width,
                    to.time,
                ];
                let y = [
                    from.value,
                    from.value + from.post_slope * from.post_width,
                    to.value - to.pre_slope * to.pre_width,
                    to.value,
                ];
                let at = |p: &[f64; 4], u: f64| {
                    let v = 1.0 - u;
                    v.powi(3) * p[0]
                        + 3.0 * v * v * u * p[1]
                        + 3.0 * v * u * u * p[2]
                        + u.powi(3) * p[3]
                };
                let (mut low, mut high) = (0.0, 1.0);
                for _ in 0..60 {
                    let u = (low + high) * 0.5;
                    if at(&x, u) < time {
                        low = u;
                    } else {
                        high = u;
                    }
                }
                at(&y, low)
            }
            _ => from.value + (to.value - from.value) * (time - from.time) / (to.time - from.time),
        }
    }

    /// A switch at a frame with no later key.
    fn before(time: f64, shown: f64) -> Span {
        Span {
            time,
            before: Some((time - 1.0, shown)),
            until: None,
        }
    }

    /// One from `time` to the switch's next key, on a curve.
    fn between(old: &[Key], time: f64, until: f64) -> Span {
        Span {
            until: Some((until, value_at(old, until))),
            ..before(time, value_at(old, time - 1.0))
        }
    }

    /// The new value is held from the switch up to the last frame before
    /// `until`, and the curve is as it was from there on.
    fn holds(old: &[Key], new: &[Key], time: f64, until: f64) {
        let own = value_at(new, time);
        let mut t = time;
        while t < until - 0.25 {
            assert_eq!(value_at(new, t), own, "frame {t}");
            t += 0.5;
        }
        while t < until + 30.0 {
            let (a, b) = (value_at(old, t), value_at(new, t));
            assert!((a - b).abs() < 1e-6, "frame {t}: {a} became {b}");
            t += 0.5;
        }
    }

    fn same_before(old: &[Key], new: &[Key], time: f64) {
        let mut t = old[0].time - 3.0;
        while t <= time - 1.0 {
            let (a, b) = (value_at(old, t), value_at(new, t));
            assert!((a - b).abs() < 1e-6, "frame {t}: {a} became {b}");
            t += 0.5;
        }
    }

    #[test]
    fn a_channel_with_no_key_holds_its_value_up_to_the_switch() {
        let keys = held(&[], &before(10.0, 2.5), false).unwrap();
        assert_eq!(keys.len(), 2);
        assert_eq!((keys[0].time, keys[0].value), (9.0, 2.5));
        assert_eq!(keys[0].next_interp, Interp::Held);
        assert_eq!(keys[1].time, 10.0);
        // Nothing to hold where the channel shows no value.
        assert!(held(&[], &before(10.0, f64::NAN), false).is_none());
    }

    #[test]
    fn plain_keys_do_where_nothing_before_them_bends() {
        // No key at all, only later ones, and a stepped curve.
        assert_eq!(plain_before(&[], 10.0, 2.5), Some(true));
        let later = [key(20.0, 1.0, Interp::Curve)];
        assert_eq!(plain_before(&later, 10.0, 1.0), Some(true));
        let stepped = [key(1.0, 0.0, Interp::Held), key(20.0, 1.0, Interp::Held)];
        assert_eq!(plain_before(&stepped, 10.0, 0.0), Some(true));
        // A second switch: the first left the last key level.
        let mut last = key(5.0, 1.0, Interp::Curve);
        (last.pre_auto, last.post_auto) = (true, true);
        assert_eq!(plain_before(&[last], 10.0, 1.0), Some(true));
        // Between two keys the curve would bend.
        let eased = [last, key(20.0, 4.0, Interp::Curve)];
        assert_eq!(plain_before(&eased, 10.0, 2.0), None);
        // A key already there is enough, unless its tangent would turn.
        let mut there = key(9.0, 2.0, Interp::Curve);
        assert_eq!(plain_before(&[last, there], 10.0, 2.0), Some(false));
        there.pre_auto = true;
        assert_eq!(plain_before(&[last, there], 10.0, 2.0), None);
    }

    #[test]
    fn the_curve_before_a_switch_keeps_its_shape() {
        let mut from = key(1.0, 0.0, Interp::Curve);
        (from.post_slope, from.post_width, from.post_auto) = (1.5, 6.0, true);
        let mut to = key(21.0, 8.0, Interp::Curve);
        (to.pre_slope, to.pre_width) = (-0.5, 7.0);
        let old = [from, to];
        for time in [3.0, 11.0, 20.0, 21.0] {
            let new = held(&old, &before(time, value_at(&old, time - 1.0)), false).unwrap();
            same_before(&old, &new, time);
            assert!(!new[0].post_auto, "its tangent no longer eases");
        }
        for interp in [Interp::Linear, Interp::Held] {
            let old = [key(1.0, 0.0, interp), key(21.0, 8.0, interp)];
            let new = held(&old, &before(11.0, value_at(&old, 10.0)), false).unwrap();
            same_before(&old, &new, 11.0);
            // What follows the switch is joined as it was.
            assert_eq!(new[2].next_interp, interp);
            assert_eq!(new[3], old[1]);
        }
    }

    #[test]
    fn a_key_already_on_the_frame_before_keeps_its_value() {
        let old = [
            key(1.0, 0.0, Interp::Linear),
            key(9.0, 4.0, Interp::Linear),
            key(20.0, 6.0, Interp::Linear),
        ];
        let new = held(&old, &before(10.0, 4.0), false).unwrap();
        let times: Vec<f64> = new.iter().map(|k| k.time).collect();
        assert_eq!(times, [1.0, 9.0, 10.0, 20.0]);
        assert_eq!(new[1].value, 4.0);
        assert_eq!(new[1].next_interp, Interp::Held);
        assert_eq!(new[2].next_interp, Interp::Linear);
    }

    #[test]
    fn a_switch_holds_to_its_next_key_and_gives_the_curve_back() {
        // The switch's own curve, and a channel keyed at the same frames.
        for interp in [Interp::Curve, Interp::Linear, Interp::Held] {
            let old = [key(1.0, 0.0, interp), key(39.0, 1.0, interp)];
            let new = held(&old, &between(&old, 20.0, 39.0), false).unwrap();
            same_before(&old, &new, 20.0);
            holds(&old, &new, 20.0, 39.0);
        }
        // A channel whose own next key is further on is given one there,
        // and its curve from it bends as it did.
        let mut from = key(1.0, 0.0, Interp::Curve);
        (from.post_slope, from.post_width) = (1.5, 9.0);
        let mut to = key(61.0, 8.0, Interp::Curve);
        (to.pre_slope, to.pre_width, to.post_auto) = (-0.5, 12.0, true);
        let old = [from, to];
        for time in [1.0, 2.0, 20.0, 38.0] {
            let new = held(&old, &between(&old, time, 39.0), false).unwrap();
            holds(&old, &new, time, 39.0);
        }
        // One past its last key as well.
        let new = held(&old, &between(&old, 70.0, 80.0), false).unwrap();
        same_before(&old, &new, 70.0);
        holds(&old, &new, 70.0, 80.0);
    }

    #[test]
    fn a_channels_own_key_before_the_switch_goes_back_stays() {
        let mut middle = key(30.0, 5.0, Interp::Curve);
        (middle.post_slope, middle.post_width, middle.post_auto) = (0.5, 4.0, true);
        let old = [
            key(1.0, 0.0, Interp::Linear),
            middle,
            key(60.0, 9.0, Interp::Linear),
        ];
        let new = held(&old, &between(&old, 20.0, 39.0), false).unwrap();
        let times: Vec<f64> = new.iter().map(|k| k.time).collect();
        assert_eq!(times, [1.0, 19.0, 20.0, 30.0, 60.0]);
        assert!(!new[3].post_auto, "the curve after it does not turn");
    }

    #[test]
    fn plain_keys_do_where_nothing_after_the_switch_bends() {
        let info = CurveInfo::default();
        // No key at all: one to hold to, and one at the switch's next.
        assert_eq!(plain_until(&[], 10.0, 20.0, 1.0, &info), Some((true, true)));
        assert_eq!(
            plain_until(&[], 10.0, 11.0, 1.0, &info),
            Some((false, true))
        );
        // A stepped curve holds by itself.
        let stepped = [key(1.0, 0.0, Interp::Held), key(20.0, 1.0, Interp::Held)];
        assert_eq!(
            plain_until(&stepped, 10.0, 20.0, 1.0, &info),
            Some((false, false))
        );
        // The next key's tangent would turn, or the curve blends to it.
        let mut next = key(20.0, 1.0, Interp::Curve);
        next.post_auto = true;
        let eased = [next, key(30.0, 4.0, Interp::Curve)];
        assert_eq!(plain_until(&eased, 10.0, 20.0, 1.0, &info), None);
        let straight = [
            key(1.0, 0.0, Interp::Linear),
            key(20.0, 1.0, Interp::Linear),
        ];
        assert_eq!(plain_until(&straight, 10.0, 20.0, 1.0, &info), None);
    }
}
