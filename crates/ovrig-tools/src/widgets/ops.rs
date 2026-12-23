//! The ops a widget's callback names.
//!
//! A callback is a list of these, run in order. The first reads the gesture
//! and gives a change for each avar the grabbed handle holds; each one after
//! maps the changes. An op is registered here and nowhere else, and reads
//! nothing but the drag and its own settings, so the same rig gives the same
//! values wherever the ops are registered.
//!
//! | Op | Does | Settings |
//! | --- | --- | --- |
//! | `grabPoint` | solves for the values that keep the grabbed point under the pointer | |
//! | `angleDelta` | the angle the pointer sweeps about the handle's pivot, in degrees | |
//! | `slideDelta` | the way along the handle's track, over the avar's range | |
//! | `falloff` | spreads the handle's change to its neighbours | `width` |
//! | `ramp` | weights each change by its place in the list | `power` |
//! | `snap` | rounds each value | `step` |
//! | `clamp` | holds each value to its avar's own limits | |
//! | `reset` | returns each avar to its default | |

use super::kinds::Handle;
use crate::gizmo::{screen_angle, wrap};
use ovrig_scene::Scene;
use ovrig_types::math::{self, Vec3};
use ovrig_types::{Channel, PathId, Vec2, WidgetCallback};
use ovrig_viewport::ViewState;

/// Where an op may stand.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    /// Reads a drag: first, and in a drag's callback only.
    Reads,
    /// Maps the changes so far: after the first.
    Maps,
    /// Needs no gesture and no change: anywhere.
    Either,
}

/// A registered op.
pub struct Op {
    /// The name a callback lists.
    pub name: &'static str,
    /// Where it may stand.
    pub role: Role,
    /// Its settings and what each is when the callback leaves it out.
    pub settings: &'static [(&'static str, f64)],
    /// Why it cannot work on a handle, if it cannot.
    fits: fn(&Handle) -> Option<&'static str>,
    run: fn(&mut Run<'_>, &Settings<'_>),
}

/// Every op. Registration is the only way to add one.
pub fn ops() -> &'static [Op] {
    &[
        Op {
            name: "grabPoint",
            role: Role::Reads,
            settings: &[],
            fits: |h| h.source.is_none().then_some("needs a widget in a frame"),
            run: grab_point,
        },
        Op {
            name: "angleDelta",
            role: Role::Reads,
            settings: &[],
            fits: |h| h.arm.is_none().then_some("needs a widget that turns"),
            run: angle_delta,
        },
        Op {
            name: "slideDelta",
            role: Role::Reads,
            settings: &[],
            fits: |h| h.track.is_none().then_some("needs a widget with a track"),
            run: slide_delta,
        },
        Op {
            name: "falloff",
            role: Role::Maps,
            settings: &[("width", 1.0)],
            fits: |_| None,
            run: falloff,
        },
        Op {
            name: "ramp",
            role: Role::Maps,
            settings: &[("power", 1.0)],
            fits: |_| None,
            run: ramp,
        },
        Op {
            name: "snap",
            role: Role::Maps,
            settings: &[("step", 1.0)],
            fits: |_| None,
            run: snap,
        },
        Op {
            name: "clamp",
            role: Role::Maps,
            settings: &[],
            fits: |_| None,
            run: clamp,
        },
        Op {
            name: "reset",
            role: Role::Either,
            settings: &[],
            fits: |_| None,
            run: reset,
        },
    ]
}

/// The op a callback names.
pub fn find(name: &str) -> Option<&'static Op> {
    ops().iter().find(|op| op.name == name)
}

/// Why a callback cannot run on a handle: running only part of its list
/// would give a wrong value, so it does not run at all. `None` when it can.
pub fn refusal(callback: &WidgetCallback, handle: &Handle) -> Option<String> {
    if callback.ops.is_empty() {
        return Some(format!("its {} names no op", callback.event));
    }
    for (i, name) in callback.ops.iter().enumerate() {
        let Some(op) = find(name) else {
            return Some(format!("no op named {name}"));
        };
        if op.role == Role::Reads && callback.event != "drag" {
            return Some(format!("{name} reads a drag, not a {}", callback.event));
        }
        if op.role == Role::Reads && i > 0 {
            return Some(format!("{name} reads the drag, so it comes first"));
        }
        if op.role == Role::Maps && i == 0 {
            return Some(format!("{name} has no change to map when it is first"));
        }
        if let Some(why) = (op.fits)(handle) {
            return Some(format!("{name} {why}"));
        }
    }
    None
}

/// A setting the callback gives that its ops do not have: most likely a
/// misspelling, since the op then runs with its default.
pub fn stray_setting(callback: &WidgetCallback) -> Option<String> {
    callback.settings.iter().find_map(|(name, _)| {
        let known = name.split_once(':').is_some_and(|(op, setting)| {
            callback.ops.iter().any(|o| o == op)
                && find(op).is_some_and(|o| o.settings.iter().any(|(s, _)| *s == setting))
        });
        (!known).then(|| format!("no op reads inputs:{name}"))
    })
}

/// One op's settings.
struct Settings<'a> {
    op: &'a Op,
    given: &'a [(String, f64)],
}

impl Settings<'_> {
    /// A setting's value, as the callback gives it or by default.
    fn get(&self, setting: &str) -> f64 {
        let name = format!("{}:{setting}", self.op.name);
        let given = self.given.iter().find(|(n, _)| *n == name).map(|g| g.1);
        given.filter(|v| v.is_finite()).unwrap_or_else(|| {
            let default = self.op.settings.iter().find(|(s, _)| *s == setting);
            default.map_or(0.0, |d| d.1)
        })
    }
}

/// An avar a widget drives, as it stood when the drag began.
#[derive(Clone, Debug)]
pub struct Drive {
    /// The avar's channel: its attribute, limits and default.
    pub channel: Channel,
    /// Its value at the press.
    pub start: f64,
}

/// A callback at work on a drag.
pub struct Run<'a> {
    /// The scene, for the ops that ask the rig where a value puts things.
    pub scene: &'a mut dyn Scene,
    /// The camera and pane.
    pub view: &'a ViewState,
    /// The avars, in the widget's order.
    pub drives: &'a [Drive],
    /// The handle held.
    pub handle: &'a Handle,
    /// Where the pointer went down, and where it is.
    pub from: Vec2,
    /// See `from`.
    pub to: Vec2,
    /// Which way a positive change of the avar turns on screen, 1 for
    /// counter-clockwise and -1 for clockwise.
    pub turn: f64,
    /// The point held, for `grabPoint`.
    pub grabbed: Option<&'a mut Grabbed>,
    /// The change of each avar so far.
    pub change: Vec<f64>,
}

impl Run<'_> {
    /// Runs the callback and gives each avar's new value. The callback is
    /// one [`refusal`] let through.
    pub fn values(mut self, callback: &WidgetCallback) -> Vec<f64> {
        self.change = vec![0.0; self.drives.len()];
        for op in callback.ops.iter().filter_map(|name| find(name)) {
            let settings = Settings {
                op,
                given: &callback.settings,
            };
            (op.run)(&mut self, &settings);
        }
        self.drives
            .iter()
            .zip(&self.change)
            .map(|(d, c)| d.start + c)
            .collect()
    }

    fn give(&mut self, change: f64) {
        for i in &self.handle.drives {
            self.change[*i] = change;
        }
    }

    fn map(&mut self, value: impl Fn(&Drive, f64) -> f64) {
        for (drive, change) in self.drives.iter().zip(self.change.iter_mut()) {
            *change = value(drive, drive.start + *change) - drive.start;
        }
    }
}

fn grab_point(run: &mut Run<'_>, _: &Settings<'_>) {
    let delta = Vec2::new(run.to.x - run.from.x, run.to.y - run.from.y);
    if let Some(grabbed) = run.grabbed.as_mut() {
        run.change = grabbed.follow(run.scene, run.view, run.drives, delta);
    }
}

fn angle_delta(run: &mut Run<'_>, _: &Settings<'_>) {
    let Some(arm) = run.handle.arm else {
        return;
    };
    // The arm's end moves with the pointer, from where the arm ends and not
    // from where the pointer took it, so nothing jumps at the press.
    let end = Vec2::new(
        arm.end.x + run.to.x - run.from.x,
        arm.end.y + run.to.y - run.from.y,
    );
    let swept = wrap(screen_angle(end, arm.pivot) - screen_angle(arm.end, arm.pivot));
    let turn = run.turn;
    run.give(swept * turn);
}

fn slide_delta(run: &mut Run<'_>, _: &Settings<'_>) {
    let Some((low, high)) = run.handle.track else {
        return;
    };
    let (dx, dy) = ((high.x - low.x) as f64, (high.y - low.y) as f64);
    let length = dx * dx + dy * dy;
    if length <= 0.0 {
        return;
    }
    let moved = (run.to.x - run.from.x) as f64 * dx + (run.to.y - run.from.y) as f64 * dy;
    for i in &run.handle.drives {
        let (low, high) = span(&run.drives[*i]);
        run.change[*i] = moved / length * (high - low);
    }
}

/// The avar's range as its widgets draw it: its limits, or the range the
/// avar HUD gives it, widened to hold where it started.
pub fn span(drive: &Drive) -> (f64, f64) {
    drive.channel.range(drive.start)
}

fn falloff(run: &mut Run<'_>, settings: &Settings<'_>) {
    let width = settings.get("width").max(0.05);
    let Some(held) = run.handle.drives.first().copied() else {
        return;
    };
    let change = run.change[held];
    for (i, c) in run.change.iter_mut().enumerate() {
        let far = (i as f64 - held as f64) / width;
        *c = change * (-far * far).exp();
    }
}

fn ramp(run: &mut Run<'_>, settings: &Settings<'_>) {
    let power = settings.get("power").max(0.0);
    let n = run.change.len() as f64;
    for (i, c) in run.change.iter_mut().enumerate() {
        *c *= ((i + 1) as f64 / n).powf(power);
    }
}

fn snap(run: &mut Run<'_>, settings: &Settings<'_>) {
    let step = settings.get("step");
    if step > 0.0 {
        // An avar the drag leaves alone is not moved onto a step.
        run.map(|drive, value| {
            if (value - drive.start).abs() > 1e-9 {
                (value / step).round() * step
            } else {
                value
            }
        });
    }
}

fn clamp(run: &mut Run<'_>, _: &Settings<'_>) {
    run.map(|drive, value| {
        // An avar already past its limits is not pulled in by a drag that
        // leaves it alone.
        if (value - drive.start).abs() > 1e-9 {
            drive.channel.limit(value)
        } else {
            value
        }
    });
}

fn reset(run: &mut Run<'_>, _: &Settings<'_>) {
    run.map(|drive, _| drive.channel.fallback);
}

/// How close to the pointer, in pixels, the held point has to come.
const CLOSE: f64 = 0.4;
/// Poses evaluated for one move of the pointer, at most: a rig that takes
/// milliseconds a pose still keeps up, and the next move goes on from here.
const POSES: usize = 10;

/// A point held under the pointer by posing the rig.
///
/// The rig is asked, not assumed: the driven avars are nudged one at a time
/// and the held point is looked at on screen, which gives how it moves with
/// each. The values then step toward the pointer by damped least squares, and
/// each pose seen on the way corrects that estimate (Broyden's update), so
/// most moves of the pointer cost a pose or two and not one an avar.
#[derive(Clone, Debug)]
pub struct Grabbed {
    source: PathId,
    /// The point, in the source's frame.
    local: Vec3,
    /// Where it was on screen at the press.
    home: Vec2,
    /// The change of each avar, as a share of its range.
    share: Vec<f64>,
    /// How far on screen each avar's whole range would take the point, by
    /// the rate it moves at here.
    rates: Option<Vec<[f64; 2]>>,
}

impl Grabbed {
    /// Takes hold of a world point carried by `source`. `None` when the
    /// source has no pose or the point is behind the camera.
    pub fn new(
        scene: &mut dyn Scene,
        view: &ViewState,
        source: PathId,
        world: Vec3,
        drives: usize,
    ) -> Option<Grabbed> {
        let frame = scene.posed_world(source)?;
        Some(Grabbed {
            source,
            local: math::transform_point(&math::inverse(&frame)?, world),
            home: view.project(world)?,
            share: vec![0.0; drives],
            rates: None,
        })
    }

    /// Where the values put the point, in pixels from where it was at the
    /// press.
    fn see(
        &self,
        scene: &mut dyn Scene,
        view: &ViewState,
        drives: &[Drive],
        share: &[f64],
    ) -> Option<[f64; 2]> {
        let held: Vec<(PathId, Vec<f64>)> = drives
            .iter()
            .zip(changes(drives, share))
            .map(|(d, c)| (d.channel.attribute, vec![d.start + c]))
            .collect();
        scene.set_overrides(&held).ok()?;
        let frame = scene.posed_world(self.source)?;
        let at = view.project(math::transform_point(&frame, self.local))?;
        Some([(at.x - self.home.x) as f64, (at.y - self.home.y) as f64])
    }

    /// The rates at `share`, whose pose is seen at `here`: one pose an avar.
    fn measure(
        &self,
        scene: &mut dyn Scene,
        view: &ViewState,
        drives: &[Drive],
        share: &[f64],
        here: [f64; 2],
    ) -> Option<Vec<[f64; 2]>> {
        // Small enough to be a rate, large enough to be seen over the
        // rounding of a pixel position.
        const NUDGE: f64 = 2e-3;
        (0..drives.len())
            .map(|i| {
                let mut nudged = share.to_vec();
                nudged[i] += NUDGE;
                let there = self.see(scene, view, drives, &nudged)?;
                Some([(there[0] - here[0]) / NUDGE, (there[1] - here[1]) / NUDGE])
            })
            .collect()
    }

    /// The change of each avar that brings the point to `delta` pixels from
    /// where it was, or as near as the avars can bring it.
    pub fn follow(
        &mut self,
        scene: &mut dyn Scene,
        view: &ViewState,
        drives: &[Drive],
        delta: Vec2,
    ) -> Vec<f64> {
        let goal = [delta.x as f64, delta.y as f64];
        let off = |at: [f64; 2]| [goal[0] - at[0], goal[1] - at[1]];
        let far = |e: [f64; 2]| e[0].hypot(e[1]);
        let mut poses = 1;
        let Some(mut at) = self.see(scene, view, drives, &self.share) else {
            return changes(drives, &self.share);
        };
        let mut fresh = false;
        while far(off(at)) > CLOSE && poses < POSES {
            if self.rates.is_none() {
                self.rates = self.measure(scene, view, drives, &self.share, at);
                poses += drives.len();
                fresh = true;
            }
            let Some(rates) = self.rates.as_mut() else {
                break;
            };
            let step = step(rates, off(at));
            if step.iter().all(|s| s.abs() < 1e-6) {
                break;
            }
            let next: Vec<f64> = self.share.iter().zip(&step).map(|(a, b)| a + b).collect();
            poses += 1;
            // `see` borrows self; the rates go back in below.
            let mut rates = std::mem::take(rates);
            let Some(there) = self.see(scene, view, drives, &next) else {
                self.rates = None;
                break;
            };
            // What the step did, less what the rates said it would.
            let size: f64 = step.iter().map(|s| s * s).sum();
            for axis in 0..2 {
                let said: f64 = rates.iter().zip(&step).map(|(r, s)| r[axis] * s).sum();
                let wrong = there[axis] - at[axis] - said;
                for (rate, s) in rates.iter_mut().zip(&step) {
                    rate[axis] += wrong * s / size;
                }
            }
            if far(off(there)) < far(off(at)) {
                self.share = next;
                at = there;
                self.rates = Some(rates);
                fresh = false;
            } else if fresh {
                // The rates are this pose's own and still lead away: the
                // point is as near as it goes.
                self.rates = Some(rates);
                break;
            } else {
                self.rates = None;
            }
        }
        changes(drives, &self.share)
    }
}

/// Shares of the avars' ranges as changes of their values.
fn changes(drives: &[Drive], share: &[f64]) -> Vec<f64> {
    drives
        .iter()
        .zip(share)
        .map(|(drive, s)| {
            let (low, high) = span(drive);
            s * (high - low)
        })
        .collect()
}

/// The shares that move the point by `off` pixels at these rates, damped so
/// an avar that barely moves it is not sent far, and held to a tenth of a
/// range, over which the rates are still about right.
fn step(rates: &[[f64; 2]], off: [f64; 2]) -> Vec<f64> {
    let sum = |a: usize, b: usize| rates.iter().map(|r| r[a] * r[b]).sum::<f64>();
    let damping = 1e-3 * (sum(0, 0) + sum(1, 1)) + 1e-9;
    let (a, b, d) = (sum(0, 0) + damping, sum(0, 1), sum(1, 1) + damping);
    let det = a * d - b * b;
    let push = [
        (d * off[0] - b * off[1]) / det,
        (a * off[1] - b * off[0]) / det,
    ];
    let step: Vec<f64> = rates
        .iter()
        .map(|r| r[0] * push[0] + r[1] * push[1])
        .collect();
    let most = step.iter().fold(0.0_f64, |m, s| m.max(s.abs()));
    let scale = if most > 0.1 { 0.1 / most } else { 1.0 };
    step.iter().map(|s| s * scale).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::widgets::kinds::{Arm, Reach};
    use ovrig_scene::NullScene;

    fn drives(n: usize) -> Vec<Drive> {
        (0..n)
            .map(|i| Drive {
                channel: Channel {
                    attribute: PathId(i as u64 + 1),
                    limited: true,
                    minimum: -75.0,
                    maximum: 75.0,
                    fallback: 5.0,
                    ..Channel::default()
                },
                start: 10.0,
            })
            .collect()
    }

    fn handle(drives: Vec<usize>) -> Handle {
        Handle {
            drives,
            at: Vec2::new(100.0, 100.0),
            reach: Reach::Knob(8.0),
            source: None,
            arm: Some(Arm {
                pivot: Vec2::new(100.0, 100.0),
                end: Vec2::new(200.0, 100.0),
            }),
            track: Some((Vec2::new(0.0, 0.0), Vec2::new(150.0, 0.0))),
        }
    }

    fn callback(event: &str, ops: &[&str], settings: &[(&str, f64)]) -> WidgetCallback {
        WidgetCallback {
            event: event.to_string(),
            ops: ops.iter().map(|o| o.to_string()).collect(),
            settings: settings.iter().map(|(n, v)| (n.to_string(), *v)).collect(),
            ..WidgetCallback::default()
        }
    }

    fn run(call: &WidgetCallback, held: Vec<usize>, count: usize, to: Vec2) -> Vec<f64> {
        let mut scene = NullScene::new();
        let view = ViewState::default();
        let drives = drives(count);
        let handle = handle(held);
        assert_eq!(refusal(call, &handle), None);
        Run {
            scene: &mut scene,
            view: &view,
            drives: &drives,
            handle: &handle,
            from: Vec2::new(0.0, 0.0),
            to,
            turn: 1.0,
            grabbed: None,
            change: Vec::new(),
        }
        .values(call)
    }

    fn near(a: &[f64], b: &[f64]) {
        assert!(
            a.len() == b.len() && a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-6),
            "{a:?} is not {b:?}"
        );
    }

    #[test]
    fn a_track_covers_the_avars_range() {
        // A pixel a degree: the track is 150 long and the limits 150 apart.
        let call = callback("drag", &["slideDelta"], &[]);
        near(
            &run(&call, vec![1], 3, Vec2::new(20.0, 90.0)),
            &[10.0, 30.0, 10.0],
        );
    }

    #[test]
    fn an_angle_is_swept_counter_clockwise_from_the_arm() {
        let call = callback("drag", &["angleDelta"], &[]);
        // The arm's end goes from right of the pivot to straight up.
        near(&run(&call, vec![0], 1, Vec2::new(-100.0, -100.0)), &[100.0]);
    }

    #[test]
    fn falloff_spreads_the_held_change_and_ramp_weights_it() {
        let to = Vec2::new(20.0, 0.0);
        let call = callback(
            "drag",
            &["slideDelta", "falloff"],
            &[("falloff:width", 1.2)],
        );
        let side = 20.0 * (-(1.0_f64 / 1.2).powi(2)).exp();
        near(
            &run(&call, vec![1], 3, to),
            &[10.0 + side, 30.0, 10.0 + side],
        );
        let call = callback("drag", &["slideDelta", "ramp"], &[("ramp:power", 2.0)]);
        near(&run(&call, vec![0, 1], 2, to), &[10.0 + 20.0 * 0.25, 30.0]);
    }

    #[test]
    fn snap_and_clamp_hold_values_and_leave_the_untouched_alone() {
        let call = callback(
            "drag",
            &["slideDelta", "snap", "clamp"],
            &[("snap:step", 15.0)],
        );
        near(&run(&call, vec![0], 2, Vec2::new(33.0, 0.0)), &[45.0, 10.0]);
        near(
            &run(&call, vec![0], 2, Vec2::new(300.0, 0.0)),
            &[75.0, 10.0],
        );
    }

    #[test]
    fn a_click_resets_every_avar() {
        let call = callback("click", &["reset"], &[]);
        near(&run(&call, vec![0], 3, Vec2::new(0.0, 0.0)), &[5.0; 3]);
    }

    #[test]
    fn a_list_that_cannot_run_whole_says_why() {
        let held = handle(vec![0]);
        let screen = Handle {
            track: None,
            ..handle(vec![0])
        };
        for (event, ops, handle, why) in [
            ("drag", &[][..], &held, "its drag names no op"),
            (
                "drag",
                &["slideDelta", "wobble"][..],
                &held,
                "no op named wobble",
            ),
            (
                "drag",
                &["clamp", "slideDelta"][..],
                &held,
                "clamp has no change to map when it is first",
            ),
            (
                "drag",
                &["slideDelta", "angleDelta"][..],
                &held,
                "angleDelta reads the drag, so it comes first",
            ),
            (
                "click",
                &["slideDelta"][..],
                &held,
                "slideDelta reads a drag, not a click",
            ),
            (
                "drag",
                &["grabPoint"][..],
                &held,
                "grabPoint needs a widget in a frame",
            ),
            (
                "drag",
                &["slideDelta"][..],
                &screen,
                "slideDelta needs a widget with a track",
            ),
        ] {
            assert_eq!(
                refusal(&callback(event, ops, &[]), handle).as_deref(),
                Some(why)
            );
        }
    }

    #[test]
    fn a_setting_no_op_reads_is_named() {
        let call = callback(
            "drag",
            &["slideDelta", "falloff"],
            &[("falloff:widht", 2.0)],
        );
        assert_eq!(
            stray_setting(&call).as_deref(),
            Some("no op reads inputs:falloff:widht")
        );
        let call = callback(
            "drag",
            &["slideDelta", "falloff"],
            &[("falloff:width", 2.0)],
        );
        assert_eq!(stray_setting(&call), None);
    }

    #[test]
    fn op_names_are_unique() {
        for op in ops() {
            assert_eq!(ops().iter().filter(|o| o.name == op.name).count(), 1);
        }
    }

    #[test]
    fn a_step_goes_where_the_rates_say_and_no_further_than_a_tenth() {
        let rates = [[1000.0, 0.0], [0.0, 1000.0]];
        let small = step(&rates, [10.0, -20.0]);
        assert!((small[0] - 0.01).abs() < 1e-4 && (small[1] + 0.02).abs() < 1e-4);
        let large = step(&rates, [1000.0, 0.0]);
        assert!((large[0] - 0.1).abs() < 1e-9 && large[1].abs() < 1e-9);
        // An avar that does not move the point is left where it is.
        let idle = step(&[[1000.0, 0.0], [0.0, 0.0]], [10.0, 0.0]);
        assert_eq!(idle[1], 0.0);
    }
}
