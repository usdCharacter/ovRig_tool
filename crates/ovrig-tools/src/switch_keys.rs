//! Keys for a switch that must not change the frames before it.
//!
//! An IK/FK or a space switch puts new values on a control's channels at the
//! current frame. A key there alone would reach back: a channel with no
//! other key would take the new value at every frame, and one with an
//! earlier key would blend toward it. So each channel is first keyed on the
//! frame before at what it shows there, and the curve before that keeps its
//! shape. Two plain keys do for a channel with nothing before them to bend.
//! A curve that would bend is written whole, which on a heavy rig takes far
//! longer to undo, and is held from the frame before to the switch.

use crate::graph_editor::GraphEditor;
use ovrig_core::{Command, Session};
use ovrig_scene::Scene;
use ovrig_types::{CurveEdit, Interp, Key, PathId};

/// Two keys closer than this are one key.
const SAME_FRAME: f64 = 1e-6;

/// The commands that author a switch's values: rest values in the rig
/// workspaces, and in the others keys at the current frame with the frames
/// before it left as they were.
pub(crate) fn commands(
    scene: &mut dyn Scene,
    session: &Session,
    values: &[(PathId, f64)],
) -> Vec<Command> {
    let set = |attribute: PathId, time: f64, value: f64| Command::SetValues {
        attribute,
        time,
        values: vec![value],
    };
    if session.workspace.starts_with("rig") {
        return values
            .iter()
            .map(|(attribute, value)| set(*attribute, f64::NAN, *value))
            .collect();
    }
    let time = session.time();
    let mut out = Vec::new();
    if time > session.range.start {
        let layers = scene.anim_layers();
        let mut unheld = Vec::new();
        for (attribute, _) in values {
            // The curve the key goes on: the active animation layer's,
            // where the rig has layers.
            let curve = match GraphEditor::layer_curve(scene, &layers, *attribute) {
                None => Some(*attribute),
                Some(found) => found.map(|(id, _)| id),
            };
            let Some(curve) = curve else {
                unheld.push(*attribute);
                continue;
            };
            let Some(info) = scene.curve(curve).filter(|info| info.editable) else {
                continue;
            };
            let shown = scene
                .curve_values(curve, time - 1.0, time, 2)
                .first()
                .copied()
                .unwrap_or(f64::NAN);
            let keys = scene.curve_keys(curve);
            if let Some(needed) = plain(&keys, time, shown) {
                if needed {
                    out.push(set(curve, time - 1.0, shown));
                }
            } else if let Some(keys) = held_before(&keys, time, shown, info.hermite) {
                out.push(Command::EditCurve {
                    attribute: curve,
                    edit: CurveEdit::Replace {
                        keys,
                        pre: None,
                        post: None,
                    },
                });
            }
        }
        // The active layer has no curve for these yet, and the first key
        // makes one. What they show at the frame before is the mix of the
        // layers there, which only the scene at that frame can say.
        if !unheld.is_empty() && scene.set_time(time - 1.0).is_ok() {
            for attribute in unheld {
                let shown = scene
                    .attribute_value(attribute)
                    .and_then(|v| v.first().copied());
                if let Some(value) = shown.filter(|v| v.is_finite()) {
                    out.push(set(attribute, time - 1.0, value));
                }
            }
            // The scene was at this time a moment ago.
            let _ = scene.set_time(time);
        }
    }
    out.extend(values.iter().map(|(a, value)| set(*a, time, *value)));
    out
}

/// Whether plain keys on the frame before `time` and at it leave the curve
/// before them as it is, with whether the first of the two is needed: a key
/// may be there. `None` when a plain key would bend the curve.
fn plain(keys: &[Key], time: f64, shown: f64) -> Option<bool> {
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
    // Past the last key the curve runs level, and an automatic tangent stays
    // level toward a key of the same value.
    let level = last
        && earlier.next_interp == Interp::Curve
        && earlier.post_auto
        && earlier.pre_slope.abs() < SAME_FRAME
        && (shown - earlier.value).abs() < SAME_FRAME;
    (earlier.next_interp == Interp::Held || level).then_some(true)
}

/// A curve's keys with one on the frame before `time`, held up to one at
/// `time`, and the curve before them as it was. `shown` is its value on the
/// frame before; the value of a new key at `time` is for the switch to set.
/// `None` when the curve shows nothing there to hold.
fn held_before(keys: &[Key], time: f64, shown: f64, hermite: bool) -> Option<Vec<Key>> {
    let before = time - 1.0;
    let at = |t: f64| keys.iter().position(|k| (k.time - t).abs() < SAME_FRAME);
    let mut out: Vec<Key> = keys
        .iter()
        .filter(|k| k.time < before - SAME_FRAME)
        .copied()
        .collect();
    let previous = out.last().copied();
    let next = keys.iter().find(|k| k.time > before + SAME_FRAME);
    let mut hold = match at(before) {
        // A key that is there keeps its value; only its shape is settled.
        Some(i) => settled(keys[i]),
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
            if let (Some(from), Some(to)) = (previous, next) {
                if from.next_interp == Interp::Curve {
                    let (cut, slope, width) = split(&from, to, before, hermite);
                    if let Some(last) = out.last_mut() {
                        *last = cut;
                    }
                    key.pre_slope = slope;
                    key.pre_width = width;
                }
            }
            key
        }
    };
    hold.next_interp = Interp::Held;
    out.push(hold);
    // The key at the switch carries the segment it splits, so what follows
    // is as straight, stepped or curved as it was.
    out.push(match at(time) {
        Some(i) => keys[i],
        None => Key {
            time,
            value: shown,
            pre_value: shown,
            next_interp: match (previous, next, at(before)) {
                (_, Some(_), Some(i)) => keys[i].next_interp,
                (Some(from), Some(_), None) => from.next_interp,
                _ => Interp::Curve,
            },
            pre_auto: true,
            post_auto: true,
            ..Key::default()
        },
    });
    if !out.iter().all(|k| k.value.is_finite()) {
        return None;
    }
    out.extend(keys.iter().filter(|k| k.time > time + SAME_FRAME));
    Some(out)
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

/// Cuts the curved segment between two keys at a frame: the first key with
/// its out tangent shortened to the part before the cut, and the slope and
/// length the in tangent of a key there needs. The curve up to the cut does
/// not change.
fn split(from: &Key, to: &Key, at: f64, hermite: bool) -> (Key, f64, f64) {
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
    let halves = |u: f64| {
        let (a, b, c) = (
            mix(points[0], points[1], u),
            mix(points[1], points[2], u),
            mix(points[2], points[3], u),
        );
        let (d, e) = (mix(a, b, u), mix(b, c, u));
        (a, d, mix(d, e, u))
    };
    // Time only rises along the segment, so halving finds the frame.
    let (mut low, mut high) = (0.0, 1.0);
    for _ in 0..60 {
        let middle = (low + high) * 0.5;
        if halves(middle).2[0] < at {
            low = middle;
        } else {
            high = middle;
        }
    }
    let (first, second, cut) = halves((low + high) * 0.5);
    let width = cut[0] - second[0];
    let slope = if width > SAME_FRAME {
        (cut[1] - second[1]) / width
    } else {
        0.0
    };
    let key = Key {
        post_width: first[0] - from.time,
        ..settled(*from)
    };
    (key, slope, width.max(0.0))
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
        let keys = held_before(&[], 10.0, 2.5, false).unwrap();
        assert_eq!(keys.len(), 2);
        assert_eq!((keys[0].time, keys[0].value), (9.0, 2.5));
        assert_eq!(keys[0].next_interp, Interp::Held);
        assert_eq!(keys[1].time, 10.0);
        // Nothing to hold where the channel shows no value.
        assert!(held_before(&[], 10.0, f64::NAN, false).is_none());
    }

    #[test]
    fn plain_keys_do_where_nothing_before_them_bends() {
        // No key at all, only later ones, and a stepped curve.
        assert_eq!(plain(&[], 10.0, 2.5), Some(true));
        let later = [key(20.0, 1.0, Interp::Curve)];
        assert_eq!(plain(&later, 10.0, 1.0), Some(true));
        let stepped = [key(1.0, 0.0, Interp::Held), key(20.0, 1.0, Interp::Held)];
        assert_eq!(plain(&stepped, 10.0, 0.0), Some(true));
        // A second switch: the first left the last key level.
        let mut last = key(5.0, 1.0, Interp::Curve);
        (last.pre_auto, last.post_auto) = (true, true);
        assert_eq!(plain(&[last], 10.0, 1.0), Some(true));
        // Between two keys the curve would bend.
        let eased = [last, key(20.0, 4.0, Interp::Curve)];
        assert_eq!(plain(&eased, 10.0, 2.0), None);
        // A key already there is enough, unless its tangent would turn.
        let mut there = key(9.0, 2.0, Interp::Curve);
        assert_eq!(plain(&[last, there], 10.0, 2.0), Some(false));
        there.pre_auto = true;
        assert_eq!(plain(&[last, there], 10.0, 2.0), None);
    }

    #[test]
    fn the_curve_before_a_switch_keeps_its_shape() {
        let mut from = key(1.0, 0.0, Interp::Curve);
        (from.post_slope, from.post_width, from.post_auto) = (1.5, 6.0, true);
        let mut to = key(21.0, 8.0, Interp::Curve);
        (to.pre_slope, to.pre_width) = (-0.5, 7.0);
        let old = [from, to];
        for time in [3.0, 11.0, 20.0, 21.0] {
            let new = held_before(&old, time, value_at(&old, time - 1.0), false).unwrap();
            same_before(&old, &new, time);
            assert!(!new[0].post_auto, "its tangent no longer eases");
        }
        for interp in [Interp::Linear, Interp::Held] {
            let old = [key(1.0, 0.0, interp), key(21.0, 8.0, interp)];
            let new = held_before(&old, 11.0, value_at(&old, 10.0), false).unwrap();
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
        let new = held_before(&old, 10.0, 4.0, false).unwrap();
        let times: Vec<f64> = new.iter().map(|k| k.time).collect();
        assert_eq!(times, [1.0, 9.0, 10.0, 20.0]);
        assert_eq!(new[1].value, 4.0);
        assert_eq!(new[1].next_interp, Interp::Held);
        assert_eq!(new[2].next_interp, Interp::Linear);
    }
}
