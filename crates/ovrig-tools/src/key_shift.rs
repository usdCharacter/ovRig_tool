//! Moving and copying keys in time, as a middle drag on the timeline asks,
//! and deleting them.
//!
//! The keys are those the timeline's key lane shows: the keys of the
//! selected controls' channels at the given frames on the active animation
//! layer, or on the avars themselves where the rig has no layers. A key keeps
//! its value and tangents. Nothing moves unless everything can: a key that
//! would land on one that stays refuses the whole edit, as the usdview
//! timeline did.
//!
//! Replaces: timelineKeysModel's MoveKeysBy.

use crate::graph_editor::GraphEditor;
use ovrig_core::{Command, Session, Transaction};
use ovrig_scene::Scene;
use ovrig_types::{ChannelType, CurveEdit, Error, Key, PathId, Result, Status, ValueSource};

/// The undo label of a move.
pub const MOVE_LABEL: &str = "Move Keys";
/// The undo label of a copy.
pub const COPY_LABEL: &str = "Copy Keys";
/// The undo label of a delete.
pub const DELETE_LABEL: &str = "Delete Keys";
/// How near a frame a key counts as on it.
const ON_FRAME: f64 = 1e-6;

/// One curve's keys after the keys at `frames` go `delta` frames, or the
/// frame a key would land on that already has one. A moved key may land
/// where another moved key was; a copy may not land on any key. `None`
/// when the curve has no key at those frames.
pub fn shifted(
    keys: &[Key],
    frames: &[f64],
    delta: f64,
    copy: bool,
) -> Option<std::result::Result<Vec<Key>, f64>> {
    let same = |a: f64, b: f64| (a - b).abs() < ON_FRAME;
    let going = |key: &Key| frames.iter().any(|f| same(*f, key.time));
    if !keys.iter().any(going) {
        return None;
    }
    let mut out: Vec<Key> = keys.iter().filter(|k| copy || !going(k)).copied().collect();
    for key in keys.iter().filter(|k| going(k)) {
        let time = key.time + delta;
        if out.iter().any(|k| same(k.time, time)) {
            return Some(Err(time));
        }
        out.push(Key { time, ..*key });
    }
    out.sort_by(|a, b| a.time.total_cmp(&b.time));
    Some(Ok(out))
}

/// What the timeline's key lane shows and its drags move: the keys of the
/// selected controls on the active animation layer, and on the avars
/// themselves where a rig has no layers.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LaneKeys {
    /// What to ask the scene's key times of: a control of a rig without
    /// layers whole, and for the others the active layer's curves.
    pub timed: Vec<PathId>,
    /// The curves a key drag edits.
    pub curves: Vec<PathId>,
    seen: Option<(Vec<PathId>, u64)>,
    age: u32,
}

/// Frames before the lane's curves are looked up again with nothing in
/// the undo history to say they moved.
const STALE_FRAMES: u32 = 30;

impl LaneKeys {
    /// The lane's curves for a selection, read now.
    pub fn read(scene: &mut dyn Scene, selection: &[PathId]) -> Self {
        let layers = scene.anim_layers();
        let mut out = Self::default();
        for &prim in selection {
            let (mut own, mut layer, mut layered) = (Vec::new(), Vec::new(), false);
            for channel in scene.channels(prim) {
                if channel.config || channel.value_type != ChannelType::Float {
                    continue;
                }
                match GraphEditor::layer_curve(scene, &layers, channel.attribute) {
                    None if channel.driven => {}
                    None => own.push(channel.attribute),
                    Some(found) => {
                        layered = true;
                        layer.extend(found.map(|(id, _)| id));
                    }
                }
            }
            if layered {
                out.timed.extend(&layer);
                out.curves.extend(layer);
            } else {
                // Whatever else of the prim is animated shows in the lane
                // too: a plain prim's transform, its visibility.
                for property in scene.properties(prim) {
                    let animated = matches!(
                        property.source,
                        ValueSource::Samples | ValueSource::Spline | ValueSource::Clips
                    );
                    if animated
                        && !property.relationship
                        && property.links == 0
                        && !own.contains(&property.path)
                    {
                        own.push(property.path);
                    }
                }
                out.timed.push(prim);
                out.curves.extend(own);
            }
        }
        out
    }

    /// Reads the curves again when the selection or the undo history has
    /// moved, or it has been a while. Finding them is too dear for every
    /// frame (each channel of each selected control).
    pub fn refresh(&mut self, scene: &mut dyn Scene, session: &Session) {
        self.age += 1;
        let fresh = self.age < STALE_FRAMES
            && self.seen.as_ref().is_some_and(|(items, changes)| {
                items == session.selection.items() && *changes == session.history.changes()
            });
        if !fresh {
            let seen = Some((
                session.selection.items().to_vec(),
                session.history.changes(),
            ));
            *self = Self::read(scene, session.selection.items());
            self.seen = seen;
        }
    }
}

fn taken(frame: f64, copy: bool) -> Error {
    let verb = if copy { "copied" } else { "moved" };
    let frame = (frame * 1000.0).round() / 1000.0;
    Error::new(
        Status::InvalidArgument,
        format!("Key not {verb}: frame {frame} already has a key."),
    )
}

/// The move of the keys of an attribute no curve is drawn of, a vector or a
/// token held in time samples, under the rule [`shifted`] keeps.
fn shift_samples(
    scene: &mut dyn Scene,
    attribute: PathId,
    frames: &[f64],
    delta: f64,
    copy: bool,
) -> Result<Option<Command>> {
    let keys: Vec<Key> = scene
        .key_times(&[attribute])
        .into_iter()
        .map(|time| Key {
            time,
            ..Key::default()
        })
        .collect();
    match shifted(&keys, frames, delta, copy) {
        None => Ok(None),
        Some(Err(frame)) => Err(taken(frame, copy)),
        Some(Ok(_)) => Ok(Some(Command::EditCurve {
            attribute,
            edit: CurveEdit::ShiftKeys {
                times: keys
                    .iter()
                    .map(|k| k.time)
                    .filter(|t| frames.iter().any(|f| (f - t).abs() < ON_FRAME))
                    .collect(),
                dt: delta,
                copy,
            },
        })),
    }
}

/// Moves, or copies, the selection's keys at `frames` by `delta` frames as
/// one undo step. `Ok(false)` when there was nothing to move.
pub fn shift_keys(
    scene: &mut dyn Scene,
    session: &mut Session,
    frames: &[f64],
    delta: f64,
    copy: bool,
) -> Result<bool> {
    if delta == 0.0 || !delta.is_finite() || frames.is_empty() {
        return Ok(false);
    }
    let mut commands = Vec::new();
    for attribute in LaneKeys::read(scene, session.selection.items()).curves {
        if !scene.curve(attribute).is_some_and(|info| info.editable) {
            commands.extend(shift_samples(scene, attribute, frames, delta, copy)?);
            continue;
        }
        match shifted(&scene.curve_keys(attribute), frames, delta, copy) {
            None => {}
            Some(Err(frame)) => {
                return Err(taken(frame, copy));
            }
            Some(Ok(keys)) => commands.push(Command::EditCurve {
                attribute,
                edit: CurveEdit::Replace {
                    keys,
                    pre: None,
                    post: None,
                },
            }),
        }
    }
    if commands.is_empty() {
        return Ok(false);
    }
    let label = if copy { COPY_LABEL } else { MOVE_LABEL }.to_string();
    session.commit(Transaction { label, commands }, false);
    Ok(true)
}

/// Deletes the selection's keys at `frames` as one undo step. `Ok(false)`
/// when none of them holds a key that can be edited.
pub fn delete_keys(scene: &mut dyn Scene, session: &mut Session, frames: &[f64]) -> Result<bool> {
    let mut commands = Vec::new();
    for attribute in LaneKeys::read(scene, session.selection.items()).curves {
        let editable = scene.curve(attribute).is_some_and(|info| info.editable);
        let times: Vec<f64> = if editable {
            scene
                .curve_keys(attribute)
                .iter()
                .map(|key| key.time)
                .collect()
        } else {
            scene.key_times(&[attribute])
        };
        let times: Vec<f64> = times
            .into_iter()
            .filter(|time| frames.iter().any(|f| (f - time).abs() < ON_FRAME))
            .collect();
        if !times.is_empty() {
            commands.push(Command::EditCurve {
                attribute,
                edit: CurveEdit::DeleteKeys { times },
            });
        }
    }
    if commands.is_empty() {
        return Ok(false);
    }
    let label = DELETE_LABEL.to_string();
    session.commit(Transaction { label, commands }, false);
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keys(times: &[f64]) -> Vec<Key> {
        times
            .iter()
            .map(|t| Key {
                time: *t,
                value: *t * 2.0,
                ..Key::default()
            })
            .collect()
    }

    fn times(keys: &[Key]) -> Vec<f64> {
        keys.iter().map(|k| k.time).collect()
    }

    #[test]
    fn moved_keys_keep_their_values_and_may_pass_and_replace_each_other() {
        let curve = keys(&[1.0, 2.0, 5.0]);
        let moved = shifted(&curve, &[1.0, 2.0], 1.0, false).unwrap().unwrap();
        // 1 lands where 2 was: both are leaving.
        assert_eq!(times(&moved), vec![2.0, 3.0, 5.0]);
        assert_eq!(moved[0].value, 2.0);
        let past = shifted(&curve, &[1.0], 5.0, false).unwrap().unwrap();
        assert_eq!(times(&past), vec![2.0, 5.0, 6.0]);
        assert!(shifted(&curve, &[3.0], 1.0, false).is_none());
    }

    #[test]
    fn a_key_does_not_land_on_one_that_stays() {
        let curve = keys(&[1.0, 2.0, 5.0]);
        assert_eq!(shifted(&curve, &[2.0], 3.0, false), Some(Err(5.0)));
        // A copy leaves its sources, so it may not land on them either.
        assert_eq!(shifted(&curve, &[1.0, 2.0], 1.0, true), Some(Err(2.0)));
        let copied = shifted(&curve, &[1.0, 2.0], 9.0, true).unwrap().unwrap();
        assert_eq!(times(&copied), vec![1.0, 2.0, 5.0, 10.0, 11.0]);
    }

    #[test]
    fn delete_takes_the_selections_keys_at_the_frames_in_one_step() {
        let mut scene = ovrig_scene::NullScene::new();
        let mut session = Session::new(scene.time_range());
        let control = scene.controls(PathId::INVALID)[0];
        session
            .selection
            .apply(ovrig_core::SelectMode::Replace, &[control]);
        let attribute = LaneKeys::read(&mut scene, &[control]).curves[0];
        for time in [1.0, 5.0, 9.0] {
            let commands = vec![Command::EditCurve {
                attribute,
                edit: CurveEdit::InsertKey { time },
            }];
            let label = "Key".into();
            scene.apply(&Transaction { label, commands }).unwrap();
        }
        assert!(!delete_keys(&mut scene, &mut session, &[3.0]).unwrap());
        assert!(delete_keys(&mut scene, &mut session, &[5.0, 9.0]).unwrap());
        ovrig_scene::land_here(&mut scene, &mut session).unwrap();
        assert_eq!(times(&scene.curve_keys(attribute)), vec![1.0]);
        scene.undo().unwrap();
        assert_eq!(times(&scene.curve_keys(attribute)), vec![1.0, 5.0, 9.0]);
    }
}
