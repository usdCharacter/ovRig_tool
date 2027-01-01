//! Moving and copying keys in time, as a middle drag on the timeline asks.
//!
//! The keys are those the timeline's key lane shows: the keys of the
//! selected controls' channels at the given frames on the active animation
//! layer, or on the avars themselves where the rig has no layers. A key keeps its value and tangents. Nothing moves
//! unless everything can: a key that would land on one that stays refuses
//! the whole edit, as the usdview timeline did.
//!
//! Replaces: timelineKeysModel's MoveKeysBy.

use crate::graph_editor::GraphEditor;
use ovrig_core::{Command, Session, Transaction};
use ovrig_scene::Scene;
use ovrig_types::{AnimLayer, ChannelType, CurveEdit, Error, Key, PathId, Result, Status};

/// The undo label of a move.
pub const MOVE_LABEL: &str = "Move Keys";
/// The undo label of a copy.
pub const COPY_LABEL: &str = "Copy Keys";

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
    let going = |key: &Key| frames.contains(&key.time);
    if !keys.iter().any(going) {
        return None;
    }
    let mut out: Vec<Key> = keys.iter().filter(|k| copy || !going(k)).copied().collect();
    for key in keys.iter().filter(|k| going(k)) {
        let time = key.time + delta;
        if out.iter().any(|k| k.time == time) {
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
    reading: Option<Reading>,
}

/// A selection being read a few controls a frame.
#[derive(Clone, Debug, PartialEq)]
struct Reading {
    of: (Vec<PathId>, u64),
    next: usize,
    layers: Vec<AnimLayer>,
    timed: Vec<PathId>,
    curves: Vec<PathId>,
}

/// Frames before the lane's curves are looked up again with nothing in
/// the undo history to say they moved.
const STALE_FRAMES: u32 = 30;

/// The controls whose curves one frame looks up: with a whole character
/// selected they take longer together than a frame has.
const READ_AT_ONCE: usize = 10;

impl LaneKeys {
    /// The lane's curves for a selection, read now.
    pub fn read(scene: &mut dyn Scene, selection: &[PathId]) -> Self {
        let mut out = Self::default();
        let mut reading = Reading::begin(scene, (selection.to_vec(), 0));
        reading.some(scene, usize::MAX);
        (out.timed, out.curves) = (reading.timed, reading.curves);
        out
    }

    /// Reads the curves again when the selection or the undo history has
    /// moved, or it has been a while. Finding them is too dear for every
    /// frame (each channel of each selected control), and those of many
    /// controls for one: they come over the next frames then, and the lane
    /// keeps what it has until it has them all.
    pub fn refresh(&mut self, scene: &mut dyn Scene, session: &Session) {
        self.renew(scene, session, READ_AT_ONCE);
    }

    /// [`LaneKeys::refresh`] that reads all there is to read.
    pub fn refresh_all(&mut self, scene: &mut dyn Scene, session: &Session) {
        self.renew(scene, session, usize::MAX);
    }

    fn renew(&mut self, scene: &mut dyn Scene, session: &Session, most: usize) {
        self.age += 1;
        let stands = |of: &(Vec<PathId>, u64)| {
            of.0 == session.selection.items() && of.1 == session.history.changes()
        };
        let mut reading = match self.reading.take().filter(|r| stands(&r.of)) {
            Some(reading) => reading,
            None if self.age < STALE_FRAMES && self.seen.as_ref().is_some_and(stands) => return,
            None => {
                let of = (
                    session.selection.items().to_vec(),
                    session.history.changes(),
                );
                Reading::begin(scene, of)
            }
        };
        if !reading.some(scene, most) {
            self.reading = Some(reading);
            return;
        }
        *self = Self {
            timed: reading.timed,
            curves: reading.curves,
            seen: Some(reading.of),
            ..Self::default()
        };
    }
}

impl Reading {
    fn begin(scene: &mut dyn Scene, of: (Vec<PathId>, u64)) -> Reading {
        Reading {
            of,
            next: 0,
            layers: scene.anim_layers(),
            timed: Vec::new(),
            curves: Vec::new(),
        }
    }

    /// Reads the next `most` controls, and says whether those were the last.
    fn some(&mut self, scene: &mut dyn Scene, most: usize) -> bool {
        let selection = &self.of.0;
        let end = self.next.saturating_add(most).min(selection.len());
        for &prim in &selection[self.next..end] {
            let (mut own, mut layer, mut layered) = (Vec::new(), Vec::new(), false);
            for channel in scene.channels(prim) {
                if channel.config || channel.value_type != ChannelType::Float {
                    continue;
                }
                match GraphEditor::layer_curve(scene, &self.layers, channel.attribute) {
                    None if channel.driven => {}
                    None => own.push(channel.attribute),
                    Some(found) => {
                        layered = true;
                        layer.extend(found.map(|(id, _)| id));
                    }
                }
            }
            if layered {
                self.timed.extend(&layer);
                self.curves.extend(layer);
            } else {
                self.timed.push(prim);
                self.curves.extend(own);
            }
        }
        self.next = end;
        end == selection.len()
    }
}

/// What moving, or copying, the keys at `frames` by `delta` frames makes of
/// each of these curves that has one there. The first key that would land on
/// one that stays is the error.
pub fn shifts(
    scene: &dyn Scene,
    curves: &[PathId],
    frames: &[f64],
    delta: f64,
    copy: bool,
) -> Result<Vec<(PathId, CurveEdit)>> {
    if delta == 0.0 || !delta.is_finite() || frames.is_empty() {
        return Ok(Vec::new());
    }
    let mut edits = Vec::new();
    for &attribute in curves {
        if !scene.curve(attribute).is_some_and(|info| info.editable) {
            continue;
        }
        match shifted(&scene.curve_keys(attribute), frames, delta, copy) {
            None => {}
            Some(Err(frame)) => {
                let verb = if copy { "copied" } else { "moved" };
                return Err(Error::new(
                    Status::InvalidArgument,
                    format!("Key not {verb}: frame {frame} already has a key."),
                ));
            }
            Some(Ok(keys)) => edits.push((
                attribute,
                CurveEdit::Replace {
                    keys,
                    pre: None,
                    post: None,
                },
            )),
        }
    }
    Ok(edits)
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
    let curves = LaneKeys::read(scene, session.selection.items()).curves;
    let commands: Vec<Command> = shifts(scene, &curves, frames, delta, copy)?
        .into_iter()
        .map(|(attribute, edit)| Command::EditCurve { attribute, edit })
        .collect();
    if commands.is_empty() {
        return Ok(false);
    }
    let label = if copy { COPY_LABEL } else { MOVE_LABEL }.to_string();
    // The drag's preview of the curves goes as they land.
    session.commit(Transaction { label, commands }, true);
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
    fn the_curves_of_many_controls_come_over_the_next_frames() {
        let mut scene = ovrig_scene::NullScene::new();
        let mut session = Session::new(scene.time_range());
        let rig = scene.rigs()[0];
        let all: Vec<PathId> = scene.movers(rig).iter().map(|m| m.prim).collect();
        assert!(all.len() > 4);
        let mode = ovrig_core::SelectMode::Replace;
        session.selection.apply(mode, &all[..1]);
        let mut lane = LaneKeys::default();
        lane.renew(&mut scene, &session, 2);
        let one = lane.timed.clone();
        assert_eq!(one, LaneKeys::read(&mut scene, &all[..1]).timed);
        session.selection.apply(mode, &all);
        let whole = LaneKeys::read(&mut scene, &all);
        for _ in 0..all.len().div_ceil(2) - 1 {
            lane.renew(&mut scene, &session, 2);
            assert_eq!(lane.timed, one, "what it had, until it has them all");
        }
        lane.renew(&mut scene, &session, 2);
        assert_eq!((&lane.timed, &lane.curves), (&whole.timed, &whole.curves));
        // Another selection meanwhile is begun with.
        session.selection.apply(mode, &all[1..]);
        lane.renew(&mut scene, &session, 2);
        session.selection.apply(mode, &all[..1]);
        lane.renew(&mut scene, &session, 2);
        assert_eq!(lane.timed, one);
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
}
