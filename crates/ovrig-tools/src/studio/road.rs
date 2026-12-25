//! The way from a rig's rest to a shape's pose: gone along by the scrubber,
//! or all at once.
//!
//! On the way it is a preview; where it ends the controls are written as one
//! step, so the rig is always where it is seen. The engine finds the pose,
//! away from the thread that draws, and how much of the shape is on is read
//! from the rig and never taken for granted: a pose recorded with other
//! values than the rig now needs is not quite reached.

use crate::ToolContext;
use ovrig_core::{Command, Switch, Transaction};
use ovrig_overlay::studio::{Sample, Scrubber};
use ovrig_types::{PathId, ShapeSample};

/// How long going to a pose takes, in seconds.
const SECONDS: f32 = 0.32;
/// A sample is not added this near another, nor where the shape is hardly
/// on.
const APART: f32 = 0.02;
/// Less than this at its pose is said.
pub const REACHED: f32 = 0.95;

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
    /// It is being found.
    asked: bool,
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
    /// It is at the pose, or as near as it gets, once that is written.
    arriving: bool,
    /// The full sample, once the pose is known to have all of it.
    marks: Vec<Sample>,
    between: Option<f32>,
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
        write(ctx, &self.values(at), "Scrub to a pose");
    }

    /// Whether the rig has just come to the pose.
    pub fn arrived(&mut self) -> bool {
        std::mem::take(&mut self.arriving)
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
                ..Road::default()
            };
        }
        let Some(pose) = pose else {
            self.then = None;
            return Vec::new();
        };
        if free {
            self.look(ctx, pose);
        }
        let values = match (&mut self.going, self.hand) {
            (_, Some(at)) => self.values(at),
            (Some(going), None) => {
                going.run = (going.run + dt / SECONDS).min(1.0);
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
                if going.run >= 1.0 {
                    let label = match going.to {
                        To::Pose => "Go to pose",
                        To::Rest => "Go to neutral",
                    };
                    self.arriving = going.to == To::Pose;
                    self.going = None;
                    write(ctx, &values, label);
                }
                values
            }
            _ => Vec::new(),
        };
        if let Some(at) = self.hand {
            self.at = at;
        } else if free && self.going.is_none() && !ctx.session.unsettled() {
            self.at = self.along(ctx);
        }
        values
    }

    /// Asks for the way, takes the answer, and sets off.
    fn look(&mut self, ctx: &mut ToolContext<'_>, pose: PathId) {
        let now = (ctx.session.time().to_bits(), ctx.scene.authored());
        if std::mem::take(&mut self.asked) {
            self.seen = Some(now);
            self.found(ctx, pose);
        } else if self.seen.is_none_or(|seen| {
            // Edits only matter once the rig is to go there.
            seen.0 != now.0 || (self.then == Some(To::Pose) && seen.1 != now.1)
        }) && self.hand.is_none()
            && self.going.is_none()
        {
            self.asked = true;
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
        self.marks.clear();
        self.no = None;
        let goal = match ctx.scene.pose_goal(pose, 1.0) {
            Ok(goal) => goal,
            Err(error) => {
                self.no = Some(error.message);
                return;
            }
        };
        for (attribute, goal) in &goal.values {
            self.ends.push(End {
                attribute: *attribute,
                rest: rest(ctx, *attribute),
                goal: *goal,
            });
        }
        if self.ends.is_empty() {
            let why = goal.refused.into_iter().next().map(|(_, why)| why);
            self.no = Some(why.unwrap_or_else(|| "no control moves it".into()));
        } else if goal.weight >= REACHED {
            self.marks.push(Sample {
                along: 1.0,
                activation: 1.0,
            });
        }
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

    /// Says where a sample could be added: the shape's weight now, away from
    /// the samples it has.
    pub fn between(&mut self, weight: f32, samples: &[ShapeSample]) {
        let clear = samples
            .iter()
            .all(|s| (s.activation - weight).abs() > APART);
        self.between = (clear && weight > APART && weight < 1.0 - APART).then_some(weight);
    }

    /// The weight a new sample would be at.
    pub fn new_sample(&self) -> Option<f32> {
        self.between
    }

    /// What the strip shows of it, once the way is known.
    pub fn scrubber(&self) -> Option<Scrubber<'_>> {
        (!self.ends.is_empty()).then_some(Scrubber {
            curve: &[],
            samples: &self.marks,
            into: 0,
            at: self.at,
            in_between: self.between,
        })
    }
}

fn value(ctx: &ToolContext<'_>, attribute: PathId) -> Option<f64> {
    ctx.scene.attribute_value(attribute)?.first().copied()
}

/// What a control's channel is at rest.
fn rest(ctx: &mut ToolContext<'_>, attribute: PathId) -> f64 {
    let path = ctx.scene.path_text(attribute).unwrap_or_default();
    let prim = path.rsplit_once('.').map_or("", |(prim, _)| prim);
    let Ok(prim) = ctx.scene.path_id(prim) else {
        return 0.0;
    };
    let channels = ctx.scene.channels(prim);
    let channel = channels.iter().find(|c| c.attribute == attribute);
    channel.map_or(0.0, |c| c.fallback)
}

/// Writes the controls as a rig has them, at every time, in one step.
fn write(ctx: &mut ToolContext<'_>, values: &[(PathId, f64)], label: &str) {
    let commands = values.iter().map(|(attribute, value)| Command::SetValues {
        attribute: *attribute,
        time: f64::NAN,
        values: vec![*value],
    });
    ctx.session.commit(
        Transaction {
            label: label.into(),
            commands: commands.collect(),
        },
        false,
    );
}
