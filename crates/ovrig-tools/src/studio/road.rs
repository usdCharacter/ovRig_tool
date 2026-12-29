//! The way from a rig's rest to a shape's pose: gone along by the scrubber,
//! or all at once.
//!
//! On the way it is a preview; where it ends the controls are written as one
//! step, so the rig is always where it is seen. The engine finds the pose,
//! away from the thread that draws, and how much of the shape is on is read
//! from the rig and never taken for granted: a pose recorded with other
//! values than the rig now needs is not quite reached.

use crate::{munge, ToolContext};
use ovrig_core::{Command, Switch, Transaction};
use ovrig_overlay::studio::{Sample, Scrubber};
use ovrig_types::{PathId, PropertyInfo, ShapeSample};

/// How long going to a pose takes, in seconds: enough to see which way the
/// rig went, and not to be waited for.
const SECONDS: f32 = 0.10;
/// How long the stage stands before the way is found anew for it, in seconds:
/// not between the steps of a run of undos, and well before a hand is back at
/// the button.
const STANDS: f32 = 0.15;
/// A sample is not added this near another, nor where the shape is hardly
/// on.
const APART: f32 = 0.05;
/// Less than this of the shape at its pose is said.
pub const REACHED: f32 = 0.95;
/// And more than this at the pose's rest.
pub const LEFT: f32 = 0.05;

/// A control's channel on the way: at rest, and at the pose.
#[derive(Clone, Copy, Debug, PartialEq)]
struct End {
    attribute: PathId,
    rest: f64,
    goal: f64,
}

/// Where the rig is taken.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum To {
    /// The shape's pose.
    Pose,
    /// Its controls' rest.
    Rest,
}

/// The rig on its way.
#[derive(Clone, Debug)]
struct Going {
    to: To,
    from: Vec<f64>,
    run: f32,
}

/// The way to the pose of the shape in hand.
#[derive(Debug, Default)]
pub struct Road {
    pose: Option<PathId>,
    /// The time the way was found at, and the edits.
    seen: Option<(u64, u64)>,
    /// The edits the stage has stood at, and for how long.
    stood: (u64, f32),
    /// It is being found, for the time and the edits there were then.
    asked: Option<(u64, u64)>,
    ends: Vec<End>,
    /// Why the pose cannot be gone to.
    pub no: Option<String>,
    /// Where the rig is on it, 0 to 1.
    at: f32,
    /// Where the scrubber has it.
    hand: Option<f32>,
    going: Option<Going>,
    /// To go as soon as the way is found.
    then: Option<To>,
    /// A stroke waits for it to be there.
    hurried: bool,
    /// What to write once the scene holds it, and what the step is called.
    ends_at: Option<(Vec<(PathId, f64)>, &'static str)>,
    /// Where it is, or as near as it gets, once that is written.
    arriving: Option<To>,
    /// What the controls were last written to, to see that they hold it.
    wrote: Vec<(PathId, f64)>,
    /// The pose's weight at even steps along the way.
    curve: Vec<f32>,
    /// The shape's samples that weight comes to, by how far along.
    marks: Vec<Sample>,
    /// Which of them a stroke goes into.
    into: usize,
    between: Option<f32>,
    /// A new sample is not to be offered now.
    pub no_between: bool,
}

impl Road {
    /// Whether the rig is on its way, or about to be.
    pub fn moving(&self) -> bool {
        self.hand.is_some() || self.going.is_some() || self.then.is_some()
    }

    /// Takes the rig along: the way is found first where it is not known.
    pub fn go(&mut self, to: To) {
        self.hand = None;
        self.going = None;
        self.then = Some(to);
        self.hurried = false;
    }

    /// Has the rig be where it is going by the next frame, for a stroke that
    /// is to begin there. Returns whether it was going anywhere.
    pub fn hurry(&mut self) -> bool {
        self.hurried = self.going.is_some() || self.then.is_some();
        self.hurried
    }

    /// The scrubber has the rig here, or no longer does.
    pub fn scrub(&mut self, at: Option<f32>) {
        self.then = None;
        self.going = None;
        self.hand = at;
    }

    /// Leaves the rig where the scrubber has it.
    pub fn leave(&mut self, ctx: &mut ToolContext<'_>, at: f32) {
        self.hand = None;
        self.at = at;
        self.wrote = self.values(at);
        write(ctx, &self.wrote, "Scrub to a pose");
    }

    /// Where the rig has just come to.
    pub fn arrived(&mut self) -> Option<To> {
        self.arriving.take()
    }

    /// The first control that is not where it was written to be, once that is
    /// on the stage: something stronger than the edit holds it.
    pub fn held_back(&mut self, ctx: &ToolContext<'_>) -> Option<String> {
        let wrote = std::mem::take(&mut self.wrote);
        let (attribute, _) = wrote.into_iter().find(|(attribute, wanted)| {
            let end = self.ends.iter().find(|end| end.attribute == *attribute);
            let way = end.map_or(1.0, |end| (end.goal - end.rest).abs());
            let near = 1e-3 * way.max(1.0);
            value(ctx, *attribute).is_none_or(|now| (now - wanted).abs() > near)
        })?;
        let path = ctx.scene.path_text(attribute).unwrap_or_default();
        Some(path.rsplit('/').next().unwrap_or(&path).to_string())
    }

    /// The edits since the way was found were strokes, which move no control.
    pub fn still_good(&mut self, ctx: &ToolContext<'_>) {
        if let Some(seen) = &mut self.seen {
            seen.1 = ctx.scene.authored();
        }
    }

    /// Goes on by a frame and has the way found that `pose` needs, while the
    /// scene is `free` for it. Returns what the controls are held at.
    pub fn frame(
        &mut self,
        ctx: &mut ToolContext<'_>,
        dt: f32,
        pose: Option<PathId>,
        free: bool,
    ) -> Vec<(PathId, f64)> {
        if self.pose != pose {
            *self = Road {
                pose,
                then: self.then,
                hurried: self.hurried,
                ..Road::default()
            };
        }
        let Some(pose) = pose else {
            self.then = None;
            return Vec::new();
        };
        let edits = ctx.scene.authored();
        if self.stood.0 != edits || !free || !ctx.session.live.values.is_empty() {
            self.stood = (edits, 0.0);
        } else {
            self.stood.1 += dt;
        }
        if free {
            self.look(ctx, pose);
        }
        let values = match (&mut self.going, self.hand) {
            (_, Some(at)) => self.values(at),
            (Some(going), None) => {
                going.run = match self.hurried {
                    true => 1.0,
                    false => (going.run + dt / SECONDS).min(1.0),
                };
                let eased = f64::from(1.0 - (1.0 - going.run).powi(3));
                let ends = self.ends.iter().zip(&going.from);
                let values: Vec<_> = ends
                    .map(|(end, from)| {
                        let to = match going.to {
                            To::Pose => end.goal,
                            To::Rest => end.rest,
                        };
                        (end.attribute, from + (to - from) * eased)
                    })
                    .collect();
                if going.run >= 1.0 && !ctx.session.unsettled() {
                    let label = match going.to {
                        To::Pose => "Go to pose",
                        To::Rest => "Go to neutral",
                    };
                    self.at = match going.to {
                        To::Pose => 1.0,
                        To::Rest => 0.0,
                    };
                    self.arriving = Some(going.to);
                    self.going = None;
                    self.ends_at = Some((values.clone(), label));
                }
                values
            }
            _ => Vec::new(),
        };
        if let Some(at) = self.hand {
            self.at = at;
        } else if free && self.going.is_none() && self.ends_at.is_none() && !ctx.session.unsettled()
        {
            self.at = self.along(ctx);
        }
        values
    }

    /// Whether the rig has just come to where it was going.
    pub fn ends(&self) -> bool {
        self.ends_at.is_some()
    }

    /// Writes where the rig has come to. The scene has to hold that before:
    /// nothing is held anew while an edit is on its way, and a stroke can
    /// keep this one waiting for as long as the pen is down.
    pub fn end(&mut self, ctx: &mut ToolContext<'_>) {
        if let Some((values, label)) = self.ends_at.take() {
            write(ctx, &values, label);
            self.wrote = values;
        }
    }

    /// Whether the way is being found, and the edits it was found at.
    #[cfg(test)]
    pub fn finding(&self) -> (bool, Option<u64>) {
        (self.asked.is_some(), self.seen.map(|seen| seen.1))
    }

    /// Asks for the way, takes the answer, and sets off.
    fn look(&mut self, ctx: &mut ToolContext<'_>, pose: PathId) {
        let now = (ctx.session.time().to_bits(), ctx.scene.authored());
        let edited = self.seen.is_some_and(|s| s.0 == now.0 && s.1 != now.1);
        if edited && self.asked.is_none() && !self.ends.is_empty() && ctx.scene.pose_known(pose) {
            self.seen = Some(now);
        }
        // One found before an edit that changed it is no answer: finding it
        // here would have the frame wait.
        let answer = self.asked.take();
        if answer.is_some_and(|at| at == now || ctx.scene.pose_known(pose)) {
            self.seen = Some(now);
            self.found(ctx, pose);
        } else if self.seen.is_none_or(|seen| {
            // Edits only matter once the rig is to go there, and by then the
            // way is to be known: it is found while nothing else goes on.
            let wanted = self.then == Some(To::Pose) || self.stood.1 >= STANDS;
            seen.0 != now.0 || (wanted && seen.1 != now.1)
        }) && self.hand.is_none()
            && self.going.is_none()
        {
            self.asked = Some(now);
            ctx.session.switch("Find pose", Switch::FindPose(pose));
            return;
        }
        let Some(to) = self.then.take().filter(|_| !self.ends.is_empty()) else {
            return;
        };
        let now = |end: &End| value(ctx, end.attribute).unwrap_or(end.rest);
        self.going = Some(Going {
            to,
            from: self.ends.iter().map(now).collect(),
            run: 0.0,
        });
    }

    fn found(&mut self, ctx: &mut ToolContext<'_>, pose: PathId) {
        self.ends.clear();
        self.curve.clear();
        self.no = None;
        let ways = ctx.scene.pose_goal(pose, 0.0);
        let ways = ways.and_then(|rest| Ok((rest, ctx.scene.pose_goal(pose, 1.0)?)));
        let (rest, goal) = match ways {
            Ok(ways) => ways,
            Err(error) => {
                self.no = Some(error.message);
                return;
            }
        };
        let ends = rest.values.iter().zip(&goal.values);
        self.ends = ends
            .map(|((attribute, rest), (_, goal))| End {
                attribute: *attribute,
                rest: *rest,
                goal: *goal,
            })
            .collect();
        if self.ends.is_empty() {
            let why = goal.refused.into_iter().next().map(|(_, why)| why);
            self.no = Some(why.unwrap_or_else(|| "no control moves it".into()));
            return;
        }
        self.curve = ctx.scene.pose_weights(pose).unwrap_or_default();
    }

    /// The controls part of the way.
    fn values(&self, at: f32) -> Vec<(PathId, f64)> {
        let at = f64::from(at);
        let ends = self.ends.iter();
        ends.map(|e| (e.attribute, e.rest + (e.goal - e.rest) * at))
            .collect()
    }

    /// How far along the controls are, by the part of the way nearest them.
    fn along(&self, ctx: &ToolContext<'_>) -> f32 {
        let (mut gone, mut whole) = (0.0, 0.0);
        for end in &self.ends {
            let way = end.goal - end.rest;
            let now = value(ctx, end.attribute).unwrap_or(end.rest);
            gone += (now - end.rest) * way;
            whole += way * way;
        }
        if whole > 1e-12 {
            (gone / whole).clamp(0.0, 1.0) as f32
        } else {
            1.0
        }
    }

    /// Takes in how much of the shape is on, and the samples it has.
    pub fn weigh(&mut self, weight: f32, samples: &[ShapeSample], into: Option<ShapeSample>) {
        let clear = samples
            .iter()
            .all(|s| (s.activation - weight).abs() > APART);
        self.between = (clear && weight > APART && weight < 1.0 - APART).then_some(weight);
        let marks = samples.iter().filter_map(|sample| {
            Some(Sample {
                along: reaches(&self.curve, sample.activation)?,
                activation: sample.activation,
            })
        });
        self.marks = marks.collect();
        let into = into.map(|into| into.activation);
        let mut marks = self.marks.iter();
        self.into = marks
            .position(|m| Some(m.activation) == into)
            .unwrap_or(usize::MAX);
    }

    /// The weight a new sample would be at.
    pub fn new_sample(&self) -> Option<f32> {
        self.between
    }

    /// What the strip shows of it, once the way is known.
    pub fn scrubber(&self) -> Option<Scrubber<'_>> {
        (!self.ends.is_empty()).then_some(Scrubber {
            curve: &self.curve,
            samples: &self.marks,
            into: self.into,
            at: self.at,
            in_between: self.between.filter(|_| !self.no_between),
        })
    }
}

fn value(ctx: &ToolContext<'_>, attribute: PathId) -> Option<f64> {
    ctx.scene.attribute_value(attribute)?.first().copied()
}

/// How far along a curve of even steps first comes to a weight, or to within
/// what counts as reached of it. Nothing where it does not.
fn reaches(curve: &[f32], weight: f32) -> Option<f32> {
    let steps = curve.len().checked_sub(1).filter(|n| *n > 0)? as f32;
    if curve[0] >= weight {
        return Some(0.0);
    }
    let up = curve.windows(2).position(|w| w[1] >= weight);
    if let Some(n) = up {
        let (a, b) = (curve[n], curve[n + 1]);
        return Some((n as f32 + (weight - a) / (b - a)) / steps);
    }
    let near = curve.iter().position(|w| *w >= weight * REACHED)?;
    let most = |a: usize, b: usize| if curve[b] > curve[a] { b } else { a };
    Some((near..curve.len()).fold(near, most) as f32 / steps)
}

/// Writes the controls in one step, each as an edit of it by hand is: a key
/// at the current time where it is keyed, which its default would not show
/// through, and its value at every time otherwise.
fn write(ctx: &mut ToolContext<'_>, values: &[(PathId, f64)], label: &str) {
    let mut commands = Vec::with_capacity(values.len());
    for (attribute, value) in values {
        let keyed = property(ctx, *attribute).is_some_and(|p| munge::keys(ctx.session, &p));
        commands.push(Command::SetValues {
            attribute: *attribute,
            time: if keyed { ctx.session.time() } else { f64::NAN },
            values: vec![*value],
        });
    }
    let label = label.into();
    ctx.session.commit(Transaction { label, commands }, false);
}

fn property(ctx: &mut ToolContext<'_>, attribute: PathId) -> Option<PropertyInfo> {
    let path = ctx.scene.path_text(attribute).ok()?;
    let prim = ctx.scene.path_id(path.rsplit_once('.')?.0).ok()?;
    let properties = ctx.scene.properties(prim);
    properties.into_iter().find(|p| p.path == attribute)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sample_is_marked_where_the_weight_first_comes_to_it() {
        let curve = [0.0, 0.2, 0.6, 0.97, 0.9];
        assert_eq!(reaches(&curve, 0.0), Some(0.0));
        assert!((reaches(&curve, 0.4).unwrap() - 0.375).abs() < 1e-6);
        assert_eq!(reaches(&curve, 1.0), Some(0.75), "near enough");
        assert_eq!(reaches(&[0.0, 0.5, 0.79], 1.0), None, "never there");
        assert_eq!(reaches(&[], 1.0), None);
    }
}
