//! The strip: what the brush is working on, low over the timeline.
//!
//! Sculpting, it names the shape, shows how much of it is on, and has the
//! way from rest to its pose to scrub along, with a diamond for each of its
//! samples. Painting weights, it names the joint and has a ball that moves
//! it. With several in hand it says how many and names them. List and Mirror
//! end both; the X on its corner puts the brush away ([`Strip::closer`]).
//!
//! A touch belongs to what the strip was about when it landed: a tool that
//! moves on to another shape or joint meanwhile drops them first
//! ([`Strip::drop_all`]).

use super::{go, middle, moved, pen, Answer, Change, Hand, Hold, Presence, Stage};
use super::{Contact, Touch, BODY, DARK};
use crate::ink::{faded, Ink, DIM, GOING, SOFT, WELL};
use crate::{theme, Closer, Icon, Spring};
use ovrig_types::draw::DrawList;
use ovrig_types::{font, Rect, Rgba, Vec2};
use std::f32::consts::PI;

/// How wide the strip is for a shape, where the pane has room.
pub const SHAPE_WIDTH: f32 = 572.0;
/// How wide it is for a joint.
pub const JOINT_WIDTH: f32 = 584.0;
/// How tall it is.
pub const HEIGHT: f32 = 64.0;
/// From the pane's edge by the free hand, clear of the bead.
const EDGE: f32 = 112.0;
/// Over the pane's bottom.
const LIFT: f32 = 12.0;
/// How much higher it sits where it would meet the pucks, and how much of
/// the pane's right they take.
const OVER_PUCKS: f32 = 48.0;
const PUCKS: f32 = 256.0;
/// Kept free at the pane's sides.
const SIDE: f32 = 8.0;
/// Round the cells and between them.
const PAD: f32 = 6.0;
const GAP: f32 = 4.0;
/// A cell with an icon and a word.
const CELL: f32 = 58.0;
/// The narrowest a name and what is beside it get.
const LEAST: f32 = 104.0;
/// The widest the place of a name gets; a longer one is shortened.
const NAME_MOST: f32 = 340.0;
/// The longest thing said under a shape's name, which is never cut.
const LONGEST_STATE: &str = "-0.05 on: too little to sculpt";
/// Said while a touch takes points.
const TAKING: &str = "tap or slide to take";
/// Inside the scrubber's well, at each end.
const SCRUB_PAD: f32 = 12.0;
/// How far the ball goes from its rest.
const BALL_X: f32 = 34.0;
const BALL_Y: f32 = 12.0;
/// A stroke this near sends the strip out of the way.
const NEAR: f32 = 80.0;
/// How far off a cell a finger can lift and still mean it.
const SLACK: f32 = 6.0;
/// The button over the handle.
const PLUS: (f32, f32) = (168.0, 44.0);

/// One of a shape's samples.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sample {
    /// How far along the scrubber the shape's weight reaches it, 0 to 1.
    pub along: f32,
    /// The weight it is the shape at, 0 to 1.
    pub activation: f32,
}

/// The way from rest to a shape's pose.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Scrubber<'a> {
    /// The shape's weight at even steps along the way, 0 to 1.
    pub curve: &'a [f32],
    /// Its samples, in order.
    pub samples: &'a [Sample],
    /// Which of them a stroke goes into.
    pub into: usize,
    /// Where the rig is, 0 to 1.
    pub at: f32,
    /// The weight a new sample would be at, when one can be added here.
    pub in_between: Option<f32>,
}

/// Several in hand, which one act or stroke is for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Group<'a> {
    /// Their names, the leading one first.
    pub names: &'a [String],
    /// The colours of the first three.
    pub hues: [Rgba; 3],
    /// How much of the first three is on, 0 to 1.
    pub weights: [f32; 3],
}

impl Group<'_> {
    /// As many of the names as `width` has room for, and how many more.
    fn said(&self, width: f32) -> String {
        let mut said = String::new();
        for (n, name) in self.names.iter().enumerate() {
            let left = self.names.len() - n - 1;
            let mut more = said.clone();
            if n > 0 {
                more.push_str(", ");
            }
            more.push_str(name);
            let whole = match left {
                0 => more.clone(),
                _ => format!("{more} +{left}"),
            };
            if font::width(&whole, 13.0) > width {
                let rest = self.names.len() - n;
                return match n {
                    0 => font::fit_name(name, width, 13.0),
                    _ => format!("{said} +{rest}"),
                };
            }
            said = more;
        }
        said
    }
}

/// The strip's shape form.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShapeStrip<'a> {
    /// Its name; the mesh's when it has no shape yet.
    pub name: &'a str,
    /// Whether there is a shape at all. Without one the strip offers to
    /// make it.
    pub exists: bool,
    /// How much of it is on, 0 to 1.
    pub weight: f32,
    /// It is held off, to look at what was there before.
    pub before: bool,
    /// It is held on whatever the rig does.
    pub held: bool,
    /// The way to its pose. A shape no pose drives has none, and offers to
    /// be held on instead.
    pub scrub: Option<Scrubber<'a>>,
    /// The shapes in hand, when it leads several.
    pub group: Option<Group<'a>>,
    /// A touch on the skin takes points, and draws nothing.
    pub pointing: bool,
    /// How many points are taken: what acts on offsets goes by them.
    pub points: usize,
}

/// What the weights are shown as.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum View {
    /// Heat, for the joint in hand.
    #[default]
    One,
    /// Each joint in its own colour.
    All,
    /// Heat with lines of equal weight.
    Lines,
}

/// The strip's joint form.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct JointStrip<'a> {
    /// Its name.
    pub name: &'a str,
    /// Its colour among the joints.
    pub hue: Rgba,
    /// How many points it moves.
    pub points: usize,
    /// The joint painted on the other side with it, by its name.
    pub partner: Option<&'a str>,
    /// Its weights are kept as they are; those of all in hand, when it
    /// leads several.
    pub locked: bool,
    /// The hand is choosing: this is the joint it is over.
    pub picking: bool,
    /// How the weights are shown.
    pub view: View,
    /// The joints in hand, when it leads several.
    pub group: Option<Group<'a>>,
    /// How many of those are locked.
    pub locks: usize,
}

/// What the strip is about.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Subject<'a> {
    /// A shape being sculpted.
    Shape(ShapeStrip<'a>),
    /// A joint whose weights are being painted.
    Joint(JointStrip<'a>),
}

/// How the strip stands.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StripState<'a> {
    /// What it is about.
    pub subject: Subject<'a>,
    /// Strokes land on both sides.
    pub mirror: bool,
    /// Why it cannot be drawn on, in a few words.
    pub refused: Option<&'a str>,
    /// The shape is about to be another: what is drawn waits for it.
    pub waits: bool,
    /// The list is open.
    pub list: bool,
    /// How many shapes the list has hidden.
    pub hidden: usize,
}

/// What a hand did with the strip.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum StripEvent {
    /// The name was tapped: open the wheel of what is in hand here.
    Name(Vec2),
    /// The rig goes this far toward the pose, 0 to 1.
    Scrub(Change<f32>),
    /// Add a sample here.
    InBetween,
    /// Make a shape at this pose.
    NewShape,
    /// Hold the shape on, or let it go.
    HoldOn(bool),
    /// The ball is here, each way -1 to 1, nought at rest. A preview,
    /// always: it comes back to rest by itself.
    Wiggle(Vec2),
    /// Show the weights the next way.
    View(View),
    /// Lock the joint's weights, or unlock them.
    Lock(bool),
    /// Open the list, or close it.
    List(bool),
    /// Take points of the mesh, or go back to the brush.
    Points(bool),
    /// Let go of the points taken.
    Unpick,
    /// Draw on both sides, or on one.
    Mirror(bool),
}

/// What of the strip is touched.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StripPart {
    /// The name and what is said under it.
    Name,
    /// The way to the pose.
    Scrub,
    /// The button over the handle.
    InBetween,
    /// The button for a mesh with no shape.
    NewShape,
    /// The button for a shape with no pose.
    HoldOn,
    /// The ball.
    Wiggle,
    /// How the weights are shown.
    View,
    /// The lock.
    Lock,
    /// The list of what there is to choose from.
    List,
    /// The points of the mesh.
    Points,
    /// The X that lets go of them.
    Unpick,
    /// Both sides.
    Mirror,
    /// Nothing in particular: the strip keeps the touch from the scene.
    Body,
}

/// Where the strip's parts are.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StripPlaces {
    /// The strip.
    pub strip: Rect,
    /// The name.
    pub name: Rect,
    /// The scrubber, the button in its place, or the ball.
    pub middle: Rect,
    /// The joint form's view and lock.
    pub view: Option<(Rect, Rect)>,
    /// A shape's points.
    pub points: Option<Rect>,
    /// With some taken, the X that lets go of them.
    pub unpick: Option<Rect>,
    /// The list.
    pub list: Rect,
    /// Both sides.
    pub mirror: Rect,
}

/// Where a strip `width` wide is on a stage, at rest: no wider than the
/// pane, and over the pucks where it would meet them.
pub fn rect(stage: &Stage, width: f32) -> Rect {
    let pane = stage.pane;
    let width = width.min(pane.width() - 2.0 * SIDE).max(0.0);
    let left = stage.dock.hand == Hand::Left;
    let x = if left {
        pane.max.x - EDGE - width
    } else {
        (pane.min.x + EDGE).min(pane.max.x - SIDE - width)
    };
    let x = x.max(pane.min.x + SIDE);
    let lift = if left || x + width > pane.max.x - PUCKS {
        OVER_PUCKS
    } else {
        0.0
    };
    Rect::from_xywh(x, pane.max.y - LIFT - HEIGHT - lift, width, HEIGHT)
}

/// How many points, as short as a cell needs.
fn points_said(count: usize) -> String {
    match count {
        1 => "1 point".into(),
        n if n < 1000 => format!("{n} points"),
        n => format!("{n} pts"),
    }
}

/// The room a name takes, with what is left free after it.
fn words(name: &str) -> f32 {
    font::width(name, 15.0).ceil() + 4.0
}

/// The room for what the strip is about. With several in hand it stays the
/// same whichever leads, so that nothing moves while they are gathered.
fn title(name: &str, several: bool) -> f32 {
    if several {
        return 0.0;
    }
    words(name)
}

/// Where the strip's parts are on a stage, at rest.
pub fn places(stage: &Stage, subject: &Subject<'_>) -> StripPlaces {
    let (full, name, between, cells, said) = match subject {
        Subject::Shape(s) => {
            let least = font::width(LONGEST_STATE, 13.0).ceil() + 4.0;
            (
                SHAPE_WIDTH + if s.exists { CELL + GAP } else { 0.0 },
                200.0,
                232.0,
                if s.exists { 3.0 } else { 2.0 },
                42.0 + title(s.name, s.group.is_some()).max(least),
            )
        }
        Subject::Joint(j) => {
            let name = title(j.name, j.group.is_some());
            (JOINT_WIDTH, 194.0, 116.0, 4.0, 36.0 + name)
        }
    };
    // The strip is as long as the name asks for, within reason.
    let more = (said.min(NAME_MOST) - name).max(0.0);
    let (full, name) = (full + more, name + more);
    let strip = rect(stage, full);
    // Short of room, the name gives way first, then what is beside it, and
    // last the cells, which stay a fingertip wide.
    let mut short = full - strip.width();
    let mut give = |wide: f32, least: f32| {
        let by = short.min(wide - least).max(0.0);
        short -= by;
        wide - by
    };
    let name = give(name, LEAST);
    let between = give(between, LEAST);
    let cell = give(CELL * cells, 44.0 * cells) / cells;
    let mut x = strip.min.x + PAD;
    let mut next = |wide: f32| {
        let at = Rect::from_xywh(x, strip.min.y + PAD, wide, HEIGHT - 2.0 * PAD);
        x += wide + GAP;
        at
    };
    let (name, mut middle) = (next(name), next(between));
    let (points, unpick) = match subject {
        Subject::Shape(shape) if shape.exists => {
            // The X takes its room from the way to the pose, so that nothing
            // else moves when it comes.
            let unpick = (shape.points > 0).then(|| {
                middle.max.x -= cell + GAP;
                Rect::from_xywh(middle.max.x + GAP, middle.min.y, cell, middle.height())
            });
            (Some(next(cell)), unpick)
        }
        _ => (None, None),
    };
    let view = matches!(subject, Subject::Joint(_)).then(|| (next(cell), next(cell)));
    StripPlaces {
        strip,
        name,
        middle,
        view,
        points,
        unpick,
        list: next(cell),
        mirror: next(cell),
    }
}

/// The run the scrubber's handle goes along.
fn track(well: Rect) -> (f32, f32) {
    (well.min.x + SCRUB_PAD, well.width() - 2.0 * SCRUB_PAD)
}

/// Where the button over the handle is, when a sample can be added.
pub fn in_between_place(stage: &Stage, state: &StripState<'_>) -> Option<Rect> {
    let Subject::Shape(shape) = &state.subject else {
        return None;
    };
    let scrub = shape.scrub.filter(|s| s.in_between.is_some())?;
    let places = places(stage, &state.subject);
    let (x0, run) = track(places.middle);
    let x = x0 + run * scrub.at.clamp(0.0, 1.0) - PLUS.0 * 0.5;
    let x = x
        .min(stage.pane.max.x - SIDE - PLUS.0)
        .max(stage.pane.min.x + SIDE);
    Some(Rect::from_xywh(
        x,
        places.strip.min.y - PLUS.1 - 10.0,
        PLUS.0,
        PLUS.1,
    ))
}

/// The strip.
#[derive(Clone, Debug)]
pub struct Strip {
    presence: Presence,
    /// Sliding out of a near stroke's way, until the stroke ends.
    dip: Spring,
    dipped: bool,
    /// The diamond the handle is on, or the joint just chosen, swelling.
    tick: Spring,
    on: Option<usize>,
    /// A sample just added, growing into place.
    born: Spring,
    count: usize,
    /// What the strip was about, to tell a new sample from another shape.
    about: String,
    ball: [Spring; 2],
    /// The ball is off its rest, or the tool has not heard that it is back.
    swinging: bool,
    /// The hold on each contact: at most a hand's worth.
    holds: [Option<(Hold<StripPart>, f32)>; 4],
}

impl Default for Strip {
    fn default() -> Strip {
        Strip {
            presence: Presence::new(),
            dip: Spring::new(0.0),
            dipped: false,
            tick: Spring::new(0.0).lively(),
            on: None,
            born: Spring::new(0.0).lively(),
            count: 0,
            about: String::new(),
            ball: [Spring::new(0.0).slack(); 2],
            swinging: false,
            holds: [None; 4],
        }
    }
}

impl Strip {
    /// What of the strip is at `at`.
    pub fn hit(&self, at: Vec2, stage: &Stage, state: &StripState<'_>) -> Option<StripPart> {
        if !stage.reachable() || self.dipped {
            return None;
        }
        if stage.stroke.is_none()
            && in_between_place(stage, state).is_some_and(|plus| plus.contains(at))
        {
            return Some(StripPart::InBetween);
        }
        let places = places(stage, &state.subject);
        if !places.strip.contains(at) {
            return None;
        }
        // To the strip's own edge, so a finger low on it still lands.
        let column = |r: Rect| at.x >= r.min.x - GAP * 0.5 && at.x <= r.max.x + GAP * 0.5;
        if column(places.mirror) {
            return Some(StripPart::Mirror);
        }
        if column(places.list) {
            return Some(StripPart::List);
        }
        if places.points.is_some_and(column) {
            return Some(StripPart::Points);
        }
        if places.unpick.is_some_and(column) {
            return Some(StripPart::Unpick);
        }
        Some(match &state.subject {
            Subject::Shape(shape) => match (column(places.name), column(places.middle)) {
                (true, _) if shape.exists => StripPart::Name,
                (_, true) if !shape.exists => StripPart::NewShape,
                (_, true) if shape.scrub.is_none() => StripPart::HoldOn,
                (_, true) => StripPart::Scrub,
                _ => StripPart::Body,
            },
            Subject::Joint(_) => match places.view {
                _ if column(places.name) => StripPart::Name,
                _ if column(places.middle) => StripPart::Wiggle,
                Some((view, _)) if column(view) => StripPart::View,
                Some((_, lock)) if column(lock) => StripPart::Lock,
                _ => StripPart::Body,
            },
        })
    }

    /// Whether a contact holds this part.
    fn holds(&self, part: StripPart) -> bool {
        self.holds.iter().flatten().any(|(h, _)| h.part == part)
    }

    /// A contact landed.
    pub fn press(
        &mut self,
        touch: Touch,
        stage: &Stage,
        state: &StripState<'_>,
    ) -> Answer<StripEvent> {
        let Some(part) = self.hit(touch.at, stage, state) else {
            return Answer::Missed;
        };
        if self.holds(part) {
            return Answer::Took;
        }
        let before = match &state.subject {
            Subject::Shape(shape) => shape.scrub.map_or(0.0, |s| s.at),
            Subject::Joint(_) => 0.0,
        };
        let Some(slot) = self.holds.iter_mut().find(|h| h.is_none()) else {
            return Answer::Took;
        };
        *slot = Some((Hold::new(touch, part), before));
        self.drag(part, touch.at, stage, state)
    }

    /// What a contact at `at` makes of a part that follows it.
    fn drag(
        &mut self,
        part: StripPart,
        at: Vec2,
        stage: &Stage,
        state: &StripState<'_>,
    ) -> Answer<StripEvent> {
        let well = places(stage, &state.subject).middle;
        let joint = matches!(state.subject, Subject::Joint(_));
        match part {
            StripPart::Scrub if joint => Answer::Took,
            StripPart::Wiggle if !joint => Answer::Took,
            StripPart::Scrub => {
                let (x0, run) = track(well);
                let to = ((at.x - x0) / run.max(1.0)).clamp(0.0, 1.0);
                Answer::Did(StripEvent::Scrub(Change::Live(to)))
            }
            StripPart::Wiggle => {
                let c = middle(well);
                self.ball[0].put(((at.x - c.x) / BALL_X).clamp(-1.0, 1.0));
                self.ball[1].put(((at.y - c.y) / BALL_Y).clamp(-1.0, 1.0));
                self.swinging = true;
                Answer::Did(StripEvent::Wiggle(self.ball_at()))
            }
            _ => Answer::Took,
        }
    }

    fn ball_at(&self) -> Vec2 {
        Vec2::new(self.ball[0].at, self.ball[1].at)
    }

    fn hold_of(&mut self, contact: Contact) -> Option<&mut Option<(Hold<StripPart>, f32)>> {
        self.holds
            .iter_mut()
            .find(|h| h.is_some_and(|(hold, _)| hold.contact == contact))
    }

    /// A contact the strip has moved.
    pub fn moved(
        &mut self,
        touch: Touch,
        stage: &Stage,
        state: &StripState<'_>,
    ) -> Answer<StripEvent> {
        let Some(Some((hold, _))) = self.hold_of(touch.contact) else {
            return Answer::Missed;
        };
        hold.follow(touch.at);
        let part = hold.part;
        self.drag(part, touch.at, stage, state)
    }

    /// A contact lifted, or was `cancelled` by the platform. A button does
    /// what it does when the finger lifts on it, and nothing when the
    /// finger slid off first.
    pub fn release(
        &mut self,
        touch: Touch,
        cancelled: bool,
        stage: &Stage,
        state: &StripState<'_>,
    ) -> Answer<StripEvent> {
        let Some((hold, before)) = self.hold_of(touch.contact).and_then(Option::take) else {
            return Answer::Missed;
        };
        let part = hold.part;
        match part {
            StripPart::Scrub if cancelled => {
                return Answer::Did(StripEvent::Scrub(Change::Undone(before)));
            }
            StripPart::Scrub => {
                return match self.drag(part, touch.at, stage, state) {
                    Answer::Did(StripEvent::Scrub(to)) => {
                        Answer::Did(StripEvent::Scrub(Change::Done(to.value())))
                    }
                    other => other,
                };
            }
            // The ball swings back by itself; `step` says where it is.
            StripPart::Wiggle => return Answer::Took,
            _ => {}
        }
        let still_on = self.place_of(part, stage, state).is_some_and(|place| {
            Rect::from_xywh(
                place.min.x - SLACK,
                place.min.y - SLACK,
                place.width() + 2.0 * SLACK,
                place.height() + 2.0 * SLACK,
            )
            .contains(touch.at)
        });
        if cancelled || !still_on {
            return Answer::Took;
        }
        let event = match (part, &state.subject) {
            (StripPart::Name, subject) => StripEvent::Name(wheel_place(stage, subject)),
            (StripPart::InBetween, _) => StripEvent::InBetween,
            (StripPart::NewShape, _) => StripEvent::NewShape,
            (StripPart::HoldOn, Subject::Shape(shape)) => StripEvent::HoldOn(!shape.held),
            (StripPart::View, Subject::Joint(joint)) => StripEvent::View(match joint.view {
                View::One => View::All,
                View::All => View::Lines,
                View::Lines => View::One,
            }),
            (StripPart::Lock, Subject::Joint(joint)) => StripEvent::Lock(!joint.locked),
            (StripPart::Mirror, _) => StripEvent::Mirror(!state.mirror),
            (StripPart::List, _) => StripEvent::List(!state.list),
            (StripPart::Points, Subject::Shape(shape)) => StripEvent::Points(!shape.pointing),
            (StripPart::Unpick, _) => StripEvent::Unpick,
            _ => return Answer::Took,
        };
        Answer::Did(event)
    }

    /// Where a button is, if the strip still has it.
    fn place_of(&self, part: StripPart, stage: &Stage, state: &StripState<'_>) -> Option<Rect> {
        let places = places(stage, &state.subject);
        match part {
            StripPart::Name => Some(places.name),
            StripPart::InBetween => in_between_place(stage, state),
            StripPart::Scrub | StripPart::NewShape | StripPart::HoldOn | StripPart::Wiggle => {
                Some(places.middle)
            }
            StripPart::View => places.view.map(|(view, _)| view),
            StripPart::Lock => places.view.map(|(_, lock)| lock),
            StripPart::Mirror => Some(places.mirror),
            StripPart::List => Some(places.list),
            StripPart::Points => places.points,
            StripPart::Unpick => places.unpick,
            StripPart::Body => Some(places.strip),
        }
    }

    /// Lets go of everything, as if each contact had been cancelled.
    pub fn drop_all(&mut self, stage: &Stage, state: &StripState<'_>) -> Vec<StripEvent> {
        self.holds
            .map(|h| h.map(|(hold, _)| hold))
            .into_iter()
            .flatten()
            .filter_map(|hold| {
                let touch = Touch {
                    contact: hold.contact,
                    at: hold.at,
                    time: hold.began,
                };
                self.release(touch, true, stage, state).event()
            })
            .collect()
    }

    /// Moves what moves by itself on by `dt` seconds. Let go of, the ball
    /// swings back to rest, and says where it is on every step until it is
    /// there.
    pub fn step(&mut self, dt: f32, stage: &Stage, state: &StripState<'_>) -> Option<StripEvent> {
        self.presence.step(stage, dt);
        let near = |p: Vec2| {
            let r = places(stage, &state.subject).strip;
            let x = (r.min.x - p.x).max(p.x - r.max.x).max(0.0);
            let y = (r.min.y - p.y).max(p.y - r.max.y).max(0.0);
            x.hypot(y) < NEAR
        };
        // Not from under a finger that is moving the joint meanwhile.
        let held = self.holds.iter().any(Option::is_some);
        self.dipped = stage
            .stroke
            .is_some_and(|p| self.dipped || (!held && near(p)));
        go(&mut self.dip, f32::from(self.dipped), dt, stage.calm);
        self.notice_news(stage, state);
        go(&mut self.tick, 0.0, dt, stage.calm);
        go(&mut self.born, 0.0, dt, stage.calm);
        let joint = matches!(state.subject, Subject::Joint(_));
        if !self.swinging || (joint && self.holds(StripPart::Wiggle)) {
            return None;
        }
        // Without its strip the ball has nothing to swing on.
        let at_once = stage.calm || !joint || !stage.open;
        for ball in &mut self.ball {
            go(ball, 0.0, dt, at_once);
        }
        self.swinging = !self.ball.iter().all(Spring::still);
        Some(StripEvent::Wiggle(self.ball_at()))
    }

    /// Marks a sample reached or added, and a joint changed.
    fn notice_news(&mut self, stage: &Stage, state: &StripState<'_>) {
        let (name, count, on) = match &state.subject {
            Subject::Shape(shape) => {
                let run = track(places(stage, &state.subject).middle).1;
                let on = shape.scrub.and_then(|scrub| {
                    let close = |s: &Sample| (s.along - scrub.at).abs() * run < 5.0;
                    scrub.samples.iter().position(close)
                });
                (shape.name, shape.scrub.map_or(0, |s| s.samples.len()), on)
            }
            Subject::Joint(joint) => (joint.name, 0, None),
        };
        let same = self.about == name;
        if same && count > self.count {
            self.born.put(0.8);
        }
        if (same && on.is_some() && on != self.on) || (!same && !self.about.is_empty()) {
            self.tick.put(1.0);
        }
        (self.on, self.count) = (on, count);
        if !same {
            self.about.clear();
            self.about.push_str(name);
        }
    }

    /// How solid the strip is now, and how far under its place.
    fn stands(&self) -> (f32, f32) {
        let alpha = self.presence.alpha() * (1.0 - self.dip.at).clamp(0.0, 1.0);
        let down = (1.0 - self.presence.shown.at) * 90.0
            + self.presence.aside.at.max(0.0) * 8.0
            + self.dip.at * 40.0;
        (alpha, down)
    }

    /// The X on the strip's corner, which runs `command`.
    pub fn closer(
        &self,
        stage: &Stage,
        state: &StripState<'_>,
        command: &'static str,
        layer: u32,
    ) -> Closer {
        let (alpha, down) = self.stands();
        let r = places(stage, &state.subject).strip;
        let r = Rect::from_xywh(r.min.x, r.min.y + down, r.width(), r.height());
        let mut closer = Closer::bead(r, command, layer);
        closer.alpha = alpha;
        closer
    }

    /// Draws the strip and what floats over it.
    pub fn draw(&self, list: &mut DrawList, stage: &Stage, state: &StripState<'_>) {
        let (alpha, down) = self.stands();
        if alpha < 0.01 {
            return;
        }
        let lower = |r: Rect| Rect::from_xywh(r.min.x, r.min.y + down, r.width(), r.height());
        let at = places(stage, &state.subject);
        let mut pen = pen(list, alpha);
        let body = lower(at.strip);
        pen.glass(body, 16.0, &theme::GLASS_PANE);
        pen.rect(
            crate::ink::inset(body, 2.0),
            14.0,
            faded(BODY, 0.72),
            theme::NONE,
        );
        let (name, well) = (lower(at.name), lower(at.middle));
        match &state.subject {
            Subject::Shape(shape) => {
                if shape.exists {
                    self.lit(&mut pen, StripPart::Name, name);
                }
                self.draw_shape_name(&mut pen, name, shape, stage, (state.refused, state.waits));
                match (&shape.scrub, shape.exists) {
                    (Some(scrub), true) => self.draw_scrubber(&mut pen, well, scrub),
                    (None, true) => {
                        let word = if shape.held { "Held on" } else { "Hold it on" };
                        let look = (Icon::HoldOn, word, shape.held);
                        self.draw_instead(&mut pen, well, StripPart::HoldOn, look);
                    }
                    (_, false) => {
                        let look = (Icon::NewShape, "New shape at this pose", true);
                        self.draw_instead(&mut pen, well, StripPart::NewShape, look);
                    }
                }
                if let Some(points) = at.points {
                    let word = points_said(shape.points);
                    let on = shape.pointing || shape.points > 0;
                    let word = if shape.points > 0 { &word } else { "Points" };
                    let look = (Icon::Points, word, on);
                    self.draw_cell(&mut pen, lower(points), StripPart::Points, look);
                }
                if let Some(unpick) = at.unpick {
                    let look = (Icon::Cross, "None", false);
                    self.draw_cell(&mut pen, lower(unpick), StripPart::Unpick, look);
                }
            }
            Subject::Joint(joint) => {
                self.lit(&mut pen, StripPart::Name, name);
                self.draw_joint_name(&mut pen, name, joint, state.refused);
                self.draw_ball(&mut pen, well);
                if let Some((view, lock)) = at.view {
                    let (icon, word) = match joint.view {
                        View::One if joint.group.is_some() => (Icon::OneJoint, "Together"),
                        View::One => (Icon::OneJoint, "This joint"),
                        View::All => (Icon::AllJoints, "All joints"),
                        View::Lines => (Icon::Contours, "Lines"),
                    };
                    let on = joint.view != View::One;
                    self.draw_cell(&mut pen, lower(view), StripPart::View, (icon, word, on));
                    // A lock on some of them says on how many.
                    let of = joint.group.map_or(0, |group| group.names.len());
                    let some;
                    let word = if joint.locked {
                        "Locked"
                    } else if joint.locks > 0 && of > 0 {
                        some = format!("{} of {of}", joint.locks);
                        &some
                    } else {
                        "Lock"
                    };
                    let look = (Icon::Lock, word, joint.locked);
                    self.draw_cell(&mut pen, lower(lock), StripPart::Lock, look);
                }
            }
        }
        // What is off for as long as somebody looks is said here too.
        let hidden = format!("{} hidden", state.hidden);
        let word = if state.hidden > 0 {
            hidden.as_str()
        } else {
            "List"
        };
        let look = (Icon::List, word, state.list);
        self.draw_cell(&mut pen, lower(at.list), StripPart::List, look);
        let word = if state.mirror { "Both sides" } else { "Mirror" };
        let look = (Icon::Mirror, word, state.mirror);
        self.draw_cell(&mut pen, lower(at.mirror), StripPart::Mirror, look);
        if stage.stroke.is_none() {
            if let Some(plus) = in_between_place(stage, state) {
                self.draw_in_between(&mut pen, lower(plus), lower(at.middle), state);
            }
        }
    }

    /// A breath of light on a part a finger is on.
    fn lit(&self, pen: &mut Ink<'_>, part: StripPart, at: Rect) {
        if self.holds(part) {
            pen.rect(at, 10.0, Rgba::new(1.0, 1.0, 1.0, 0.1), theme::NONE);
        }
    }

    fn draw_cell(
        &self,
        pen: &mut Ink<'_>,
        at: Rect,
        part: StripPart,
        (icon, word, on): (Icon, &str, bool),
    ) {
        if on {
            let lit = faded(theme::ACTIVE, 0.16);
            pen.rect(at, 10.0, lit, theme::NONE);
        }
        self.lit(pen, part, at);
        let c = middle(at);
        let (picture, words) = if on {
            (theme::ACTIVE, theme::ACTIVE)
        } else {
            (theme::TEXT, SOFT)
        };
        pen.icon(icon, moved(c, 0.0, -7.0), 20.0, picture);
        let word = font::fit(word, at.width() + 2.0 * GAP, 12.0);
        pen.text_about(moved(c, 0.0, 16.0), 12.0, words, &word);
    }

    /// The two lines that say what the strip is about.
    fn draw_words(pen: &mut Ink<'_>, at: Rect, from: f32, name: &str, second: (&str, Rgba)) {
        let left = at.min.x + from;
        let room = at.max.x - left - 2.0;
        let name = font::fit_name(name, room, 15.0);
        pen.text_at(Vec2::new(left, at.min.y + 16.0), 15.0, theme::TEXT, &name);
        let said = font::fit_name(second.0, room, 13.0);
        pen.text_at(Vec2::new(left, at.min.y + 37.0), 13.0, second.1, &said);
    }

    fn draw_shape_name(
        &self,
        pen: &mut Ink<'_>,
        at: Rect,
        shape: &ShapeStrip<'_>,
        stage: &Stage,
        (refused, waits): (Option<&str>, bool),
    ) {
        let ring = Vec2::new(at.min.x + 22.0, middle(at).y);
        if let Some(group) = &shape.group {
            // An arc for each of the first three, the leading one outside.
            let shown = group.names.len().min(3);
            for (weight, r) in group.weights.iter().zip([14.0, 9.0, 4.5]).take(shown) {
                pen.ring(ring, r, 3.0, Rgba::new(1.0, 1.0, 1.0, 0.13));
                if *weight > 0.004 {
                    let colour = if shape.before { DIM } else { theme::ACTIVE };
                    pen.sweep(ring, r, 3.0, weight.min(1.0), colour);
                }
            }
            let title = format!("{} shapes", group.names.len());
            let names = group.said(at.width() - 44.0);
            let said = match refused {
                _ if waits => ("a moment...", SOFT),
                Some(why) => (why, GOING),
                None if shape.before => ("before", SOFT),
                None if shape.pointing => (TAKING, SOFT),
                None if shape.held => ("held on", SOFT),
                None => (names.as_str(), SOFT),
            };
            Self::draw_words(pen, at, 42.0, &title, said);
            return;
        }
        pen.ring(ring, 14.0, 4.0, Rgba::new(1.0, 1.0, 1.0, 0.13));
        if shape.weight > 0.004 {
            let colour = if shape.before { DIM } else { theme::ACTIVE };
            pen.sweep(ring, 14.0, 4.0, shape.weight, colour);
        }
        let drawing = stage.stroke.is_some();
        if refused.is_some() {
            pen.icon(Icon::Cross, ring, 10.0, GOING);
        } else if shape.exists {
            let (r, colour) = if drawing {
                (5.5, GOING)
            } else {
                (3.5, theme::TEXT)
            };
            pen.disc(ring, r, colour);
        }
        let several = shape
            .scrub
            .filter(|s| s.samples.len() > 1)
            .and_then(|s| s.samples.get(s.into));
        let said = match (refused, shape.exists) {
            _ if waits => "a moment...".to_string(),
            (Some(why), _) => why.to_string(),
            (_, false) => "no shape yet".to_string(),
            _ if shape.before => "before".to_string(),
            _ if shape.pointing => TAKING.to_string(),
            _ if shape.held => format!("{}, held on", weight_said(shape.weight)),
            _ => match several {
                Some(s) => format!("{} on, into {:.2}", weight_said(shape.weight), s.activation),
                None => format!("{} on", weight_said(shape.weight)),
            },
        };
        let colour = if refused.is_some() && !waits {
            GOING
        } else {
            SOFT
        };
        Self::draw_words(pen, at, 42.0, shape.name, (&said, colour));
    }

    fn draw_joint_name(
        &self,
        pen: &mut Ink<'_>,
        at: Rect,
        joint: &JointStrip<'_>,
        refused: Option<&str>,
    ) {
        let dot = Vec2::new(at.min.x + 17.0, middle(at).y);
        let swell = 1.0 + 0.35 * self.tick.at.max(0.0);
        if let Some(group) = &joint.group {
            // The leading one is over the rest.
            let shown = group.names.len().min(3);
            for n in (0..shown).rev() {
                let r = if n == 0 { 7.0 * swell } else { 7.0 };
                let c = moved(dot, (n as f32 - (shown - 1) as f32 * 0.5) * 7.0, 0.0);
                pen.disc(c, r + 1.5, BODY);
                pen.disc(c, r, group.hues[n]);
            }
            let title = format!("{} joints", group.names.len());
            let names = group.said(at.width() - 38.0);
            let said = match refused {
                Some(why) => (why, GOING),
                None if joint.locked => ("locked", GOING),
                None => (names.as_str(), SOFT),
            };
            Self::draw_words(pen, at, 36.0, &title, said);
            return;
        }
        pen.disc(dot, 8.0 * swell, joint.hue);
        pen.ring(dot, 11.0 * swell, 1.5, Rgba::new(1.0, 1.0, 1.0, 0.35));
        let count;
        let (said, colour) = if let Some(why) = refused {
            (why, GOING)
        } else if joint.picking {
            ("tap or slide to choose", SOFT)
        } else if joint.locked {
            ("locked", GOING)
        } else if let Some(partner) = joint.partner {
            count = format!("with {partner}");
            (count.as_str(), SOFT)
        } else {
            let points = if joint.points == 1 { "point" } else { "points" };
            count = format!("{} {points}", joint.points);
            (count.as_str(), SOFT)
        };
        Self::draw_words(pen, at, 36.0, joint.name, (said, colour));
    }

    fn draw_scrubber(&self, pen: &mut Ink<'_>, well: Rect, scrub: &Scrubber<'_>) {
        let (x0, run) = track(well);
        let base = well.max.y - 9.0;
        let tall = well.height() - 22.0;
        let point = |along: f32, weight: f32| {
            Vec2::new(x0 + run * along, base - tall * weight.clamp(0.0, 1.0))
        };
        pen.rect(well, 12.0, WELL, theme::NONE);
        let at = scrub.at.clamp(0.0, 1.0);
        let steps = scrub.curve.len().saturating_sub(1).max(1) as f32;
        let curve = || {
            let along = move |(n, weight): (usize, &f32)| (n as f32 / steps, *weight);
            scrub.curve.iter().enumerate().map(along)
        };
        // Under the curve as far as the rig has come.
        let mut last = (0.0, 0.0);
        let mut end = 0.0;
        for (along, weight) in curve() {
            end = if along >= at && along > last.0 {
                let t = (at - last.0) / (along - last.0);
                last.1 + (weight - last.1) * t
            } else {
                weight
            };
            if along >= at {
                break;
            }
            last = (along, weight);
        }
        let under = std::iter::once(point(0.0, 0.0))
            .chain(
                curve()
                    .take_while(|(along, _)| *along < at)
                    .map(|(along, weight)| point(along, weight)),
            )
            .chain([point(at, end), point(at, 0.0)]);
        pen.fill(under, Rgba::new(0.95, 0.62, 0.18, 0.26));
        let line = Rgba::new(1.0, 1.0, 1.0, 0.34);
        pen.ribbon(
            curve().map(|(along, weight)| point(along, weight)),
            1.6,
            line,
        );
        pen.path([point(0.0, 0.0), point(1.0, 0.0)], 1.0, theme::LINE);
        for (n, sample) in scrub.samples.iter().enumerate() {
            let mut size = if n == scrub.into { 7.5 } else { 5.5 };
            if n == scrub.into {
                size *= 1.0 + self.born.at.max(0.0);
            }
            if self.on == Some(n) {
                size *= 1.0 + 0.35 * self.tick.at.max(0.0);
            }
            let c = point(sample.along, sample.activation);
            let corners = [
                moved(c, 0.0, -size),
                moved(c, size, 0.0),
                moved(c, 0.0, size),
                moved(c, -size, 0.0),
            ];
            let fill = if n == scrub.into {
                theme::ACTIVE
            } else {
                Rgba::new(0.2, 0.21, 0.23, 1.0)
            };
            pen.fill(corners, fill);
            let outline = corners.into_iter().chain([corners[0]]);
            pen.path(outline, 1.4, theme::TEXT);
        }
        let x = x0 + run * at;
        let handle = [
            Vec2::new(x, well.min.y + 4.0),
            Vec2::new(x, well.max.y - 4.0),
        ];
        pen.path(handle, 2.0, theme::TEXT);
        let foot = Vec2::new(x, base);
        let grown = if self.holds(StripPart::Scrub) {
            8.0
        } else {
            6.0
        };
        pen.disc(foot, grown, theme::TEXT);
        pen.disc(foot, grown * 0.5, DARK);
    }

    /// A button in the scrubber's place.
    fn draw_instead(
        &self,
        pen: &mut Ink<'_>,
        well: Rect,
        part: StripPart,
        (icon, word, lit): (Icon, &str, bool),
    ) {
        let c = middle(well);
        let wide = (font::width(word, 13.0) + 54.0).min(well.width());
        let at = Rect::from_xywh(c.x - wide * 0.5, c.y - 18.0, wide, 36.0);
        if lit {
            pen.lit_glass(at, 18.0);
        } else {
            pen.dark_glass(at, 18.0);
        }
        self.lit(pen, part, at);
        pen.icon(icon, Vec2::new(at.min.x + 22.0, c.y), 18.0, theme::TEXT);
        let word = font::fit(word, wide - 50.0, 13.0);
        pen.text_at(Vec2::new(at.min.x + 38.0, c.y), 13.0, theme::TEXT, &word);
    }

    fn draw_in_between(&self, pen: &mut Ink<'_>, at: Rect, well: Rect, state: &StripState<'_>) {
        let Subject::Shape(ShapeStrip {
            scrub: Some(scrub), ..
        }) = &state.subject
        else {
            return;
        };
        let Some(weight) = scrub.in_between else {
            return;
        };
        let pill = Rect::from_xywh(at.min.x, at.min.y + 4.0, at.width(), 36.0);
        pen.lit_glass(pill, 18.0);
        self.lit(pen, StripPart::InBetween, pill);
        let y = middle(pill).y;
        let icon = Vec2::new(pill.min.x + 22.0, y);
        pen.icon(Icon::InBetween, icon, 18.0, theme::TEXT);
        let word = format!("In-between {weight:.2}");
        pen.text_at(Vec2::new(pill.min.x + 38.0, y), 13.0, theme::TEXT, &word);
        // A tail to the handle it stands over.
        let (x0, run) = track(well);
        let tip = Vec2::new(x0 + run * scrub.at.clamp(0.0, 1.0), pill.max.y + 10.0);
        let tail = [moved(tip, -6.0, -7.0), moved(tip, 6.0, -7.0), tip];
        pen.fill(tail, faded(theme::ACTIVE, 0.75));
    }

    fn draw_ball(&self, pen: &mut Ink<'_>, well: Rect) {
        pen.rect(well, 14.0, WELL, theme::NONE);
        let c = middle(well);
        let foot = Vec2::new(c.x, well.max.y - 5.0);
        let ball = moved(c, self.ball[0].at * BALL_X, self.ball[1].at * BALL_Y);
        for side in [-1.0f32, 1.0] {
            let mid = -PI * 0.5 + side * 0.35;
            let ends = (mid - 0.18, mid + 0.18);
            let faint = Rgba::new(1.0, 1.0, 1.0, 0.22);
            pen.arc(moved(c, 0.0, 30.0), 44.0, 1.4, ends, faint);
        }
        pen.path([foot, ball], 2.0, Rgba::new(1.0, 1.0, 1.0, 0.4));
        pen.disc(foot, 2.4, DIM);
        pen.disc(ball, 14.0, faded(theme::ACTIVE, 0.29));
        pen.disc(ball, 9.5, theme::ACTIVE);
        let glint = Rgba::new(1.0, 1.0, 1.0, 0.75);
        pen.disc(moved(ball, -3.0, -3.0), 2.6, glint);
        if self.ball[0].at.abs() < 0.1 && !self.holds(StripPart::Wiggle) {
            for side in [-1.0, 1.0] {
                let tip = moved(c, side * (well.width() * 0.5 - 14.0), 0.0);
                let mark = [
                    moved(tip, -side * 3.0, -4.0),
                    tip,
                    moved(tip, -side * 3.0, 4.0),
                ];
                pen.path(mark, 1.4, DIM);
            }
        }
    }
}

/// Where the wheel about the name opens: over the strip, whole on the pane.
fn wheel_place(stage: &Stage, subject: &Subject<'_>) -> Vec2 {
    let pane = stage.pane;
    let strip = places(stage, subject).strip;
    let x = (strip.min.x + 110.0)
        .min(pane.max.x - 220.0)
        .max(pane.min.x + 220.0);
    let y = (strip.min.y - 330.0).max(pane.min.y + 210.0);
    Vec2::new(x, y)
}

/// How far a shape is on, in words: a driver's rounding is no `-0.00`.
pub fn weight_said(weight: f32) -> String {
    format!("{:.2}", (weight * 100.0).round() / 100.0 + 0.0)
}

#[cfg(test)]
mod tests {
    #[test]
    fn nothing_is_not_said_to_be_less_than_nothing() {
        let said = [-1e-9, -0.0, 0.966, -0.2].map(super::weight_said);
        assert_eq!(said, ["0.00", "0.00", "0.97", "-0.20"]);
    }

    use super::super::testing::{stage, stages, strongest, touch, FINGER, PANES, PEN};
    use super::*;

    const CURVE: [f32; 5] = [0.0, 0.0, 0.25, 0.75, 1.0];
    const SAMPLES: [Sample; 2] = [
        Sample {
            along: 0.5,
            activation: 0.25,
        },
        Sample {
            along: 1.0,
            activation: 1.0,
        },
    ];

    fn shape(at: f32, in_between: Option<f32>) -> StripState<'static> {
        StripState {
            subject: Subject::Shape(ShapeStrip {
                name: "shoulder_l_up_45",
                exists: true,
                weight: 0.53,
                before: false,
                held: false,
                scrub: Some(Scrubber {
                    curve: &CURVE,
                    samples: &SAMPLES,
                    into: 1,
                    at,
                    in_between,
                }),
                group: None,
                pointing: false,
                points: 0,
            }),
            mirror: false,
            refused: None,
            waits: false,
            list: false,
            hidden: 0,
        }
    }

    fn joint() -> StripState<'static> {
        StripState {
            subject: Subject::Joint(JointStrip {
                name: "shoulderNoTwist_l",
                hue: Rgba::new(0.9, 0.5, 0.4, 1.0),
                points: 952,
                partner: None,
                locked: false,
                picking: false,
                view: View::One,
                group: None,
                locks: 0,
            }),
            mirror: false,
            refused: None,
            waits: false,
            list: false,
            hidden: 0,
        }
    }

    /// `state` with its shape changed.
    fn with(
        mut state: StripState<'static>,
        by: fn(&mut ShapeStrip<'static>),
    ) -> StripState<'static> {
        if let Subject::Shape(shape) = &mut state.subject {
            by(shape);
        }
        state
    }

    fn arrived(stage: &Stage, state: &StripState<'_>) -> Strip {
        let mut strip = Strip::default();
        settle(&mut strip, stage, state);
        strip
    }

    fn settle(strip: &mut Strip, stage: &Stage, state: &StripState<'_>) {
        for _ in 0..90 {
            strip.step(1.0 / 60.0, stage, state);
        }
    }

    fn drawn(strip: &Strip, stage: &Stage, state: &StripState<'_>) -> DrawList {
        let mut list = DrawList::default();
        strip.draw(&mut list, stage, state);
        list
    }

    fn tap(stage: &Stage, state: &StripState<'_>, at: Vec2) -> Option<StripEvent> {
        let mut strip = arrived(stage, state);
        strip.press(touch(FINGER, at, 0.0), stage, state);
        strip
            .release(touch(FINGER, at, 0.1), false, stage, state)
            .event()
    }

    #[test]
    fn it_fits_the_pane_and_clears_the_pucks_and_every_part_takes_a_fingertip() {
        // Down to a narrow window beside the two sizes it is drawn for.
        let narrow = [Hand::Right, Hand::Left].map(|hand| stage((520.0, 760.0), hand));
        for stage in stages().chain(narrow) {
            for state in [shape(0.6, Some(0.4)), joint()] {
                let strip = arrived(&stage, &state);
                let at = places(&stage, &state.subject);
                let pane = stage.pane;
                assert!(at.strip.min.x >= pane.min.x && at.strip.max.x <= pane.max.x);
                assert!(at.mirror.max.x <= at.strip.max.x, "{at:?}");
                let pucks = pane.max.x - PUCKS;
                assert!(at.strip.max.x <= pucks || at.strip.max.y <= pane.max.y - 48.0);
                let mut found: Vec<(StripPart, [f32; 4])> = Vec::new();
                for y in 0..=(pane.max.y as i32) {
                    if (y as f32) < at.strip.min.y - 60.0 {
                        continue;
                    }
                    for x in 0..=(pane.max.x as i32) {
                        let (x, y) = (x as f32, y as f32);
                        let Some(part) = strip.hit(Vec2::new(x, y), &stage, &state) else {
                            continue;
                        };
                        match found.iter_mut().find(|(p, _)| *p == part) {
                            Some((_, b)) => {
                                *b = [b[0].min(x), b[1].min(y), b[2].max(x), b[3].max(y)];
                            }
                            None => found.push((part, [x, y, x, y])),
                        }
                    }
                }
                let parts = 6;
                found.retain(|(part, _)| *part != StripPart::Body);
                assert_eq!(found.len(), parts, "{found:?}");
                for (part, b) in found {
                    assert!(b[2] - b[0] >= 43.0 && b[3] - b[1] >= 43.0, "{part:?} {b:?}");
                }
            }
        }
    }

    #[test]
    fn each_button_says_what_is_to_be_and_a_slip_off_it_nothing() {
        for stage in stages() {
            let at = places(&stage, &joint().subject);
            let (view, lock) = at.view.unwrap();
            for (place, event) in [
                (view, StripEvent::View(View::All)),
                (lock, StripEvent::Lock(true)),
                (at.list, StripEvent::List(true)),
                (at.mirror, StripEvent::Mirror(true)),
            ] {
                assert_eq!(tap(&stage, &joint(), middle(place)), Some(event));
                let mut strip = arrived(&stage, &joint());
                strip.press(touch(FINGER, middle(place), 0.0), &stage, &joint());
                let off = touch(FINGER, moved(middle(place), 0.0, -90.0), 0.1);
                assert_eq!(strip.release(off, false, &stage, &joint()), Answer::Took);
                strip.press(touch(FINGER, middle(place), 0.0), &stage, &joint());
                let up = touch(FINGER, middle(place), 0.1);
                assert_eq!(strip.release(up, true, &stage, &joint()), Answer::Took);
            }
            let Some(StripEvent::Name(wheel)) = tap(&stage, &joint(), middle(at.name)) else {
                panic!("no name");
            };
            assert!(wheel.x > 200.0 && wheel.x < stage.pane.max.x - 200.0);
            assert!(wheel.y - 200.0 > stage.pane.min.y && wheel.y + 200.0 < at.strip.min.y);
            let on = StripState {
                mirror: true,
                ..joint()
            };
            let off = Some(StripEvent::Mirror(false));
            assert_eq!(tap(&stage, &on, middle(at.mirror)), off);
        }
    }

    #[test]
    fn scrubbing_follows_the_finger_past_the_well_and_a_cancel_puts_it_back() {
        for stage in stages() {
            let state = shape(0.8, None);
            let well = places(&stage, &state.subject).middle;
            let mut strip = arrived(&stage, &state);
            let scrub = |c| Answer::Did(StripEvent::Scrub(c));
            let at = |x: f32, dy: f32| Vec2::new(x, middle(well).y + dy);
            let half = touch(FINGER, middle(well), 0.0);
            assert_eq!(strip.press(half, &stage, &state), scrub(Change::Live(0.5)));
            let over = touch(FINGER, at(well.max.x + 300.0, -200.0), 0.1);
            assert_eq!(strip.moved(over, &stage, &state), scrub(Change::Live(1.0)));
            let end = strip.release(half, false, &stage, &state);
            assert_eq!(end, scrub(Change::Done(0.5)));
            strip.press(half, &stage, &state);
            let end = strip.release(half, true, &stage, &state);
            assert_eq!(end, scrub(Change::Undone(0.8)));
            assert_eq!(strip.moved(half, &stage, &state), Answer::Missed);
        }
    }

    #[test]
    fn a_sample_is_offered_over_the_handle_only_when_one_can_be_added() {
        for stage in stages() {
            let state = shape(0.6, Some(0.41));
            let plus = in_between_place(&stage, &state).unwrap();
            assert_eq!(
                tap(&stage, &state, middle(plus)),
                Some(StripEvent::InBetween)
            );
            let strip = arrived(&stage, &state);
            assert!(drawn(&strip, &stage, &state)
                .text
                .contains("In-between 0.41"));
            assert_eq!(in_between_place(&stage, &shape(0.6, None)), None);
            assert_eq!(tap(&stage, &shape(0.6, None), middle(plus)), None);
            // Not while drawing.
            let drawing = Stage {
                stroke: Some(Vec2::new(600.0, 200.0)),
                ..stage
            };
            assert_eq!(strip.hit(middle(plus), &drawing, &state), None);
        }
    }

    #[test]
    fn without_a_shape_or_a_pose_there_is_one_button_in_the_scrubbers_place() {
        for stage in stages() {
            let none = with(shape(0.0, None), |s| {
                (s.exists, s.scrub, s.name, s.weight) = (false, None, "body_geo", 0.0);
            });
            let at = places(&stage, &none.subject);
            let new = Some(StripEvent::NewShape);
            assert_eq!(tap(&stage, &none, middle(at.middle)), new);
            assert_eq!(tap(&stage, &none, middle(at.name)), None, "nothing to name");
            let strip = arrived(&stage, &none);
            let text = drawn(&strip, &stage, &none).text;
            assert!(text.contains("New shape at this pose") && text.contains("no shape yet"));
            let loose = with(shape(0.0, None), |s| s.scrub = None);
            let hold = Some(StripEvent::HoldOn(true));
            assert_eq!(tap(&stage, &loose, middle(at.middle)), hold);
            let held = with(loose, |s| s.held = true);
            let let_go = Some(StripEvent::HoldOn(false));
            assert_eq!(tap(&stage, &held, middle(at.middle)), let_go);
            let text = drawn(&strip, &stage, &held).text;
            assert!(text.contains("Held on") && text.contains("0.53, held on"));
        }
    }

    #[test]
    fn it_says_how_much_is_on_where_a_stroke_goes_and_why_not() {
        let stage = stage(PANES[0], Hand::Right);
        let strip = arrived(&stage, &shape(1.0, None));
        let says = |state: &StripState<'_>, what: &str| {
            let list = drawn(&strip, &stage, state);
            assert!(list.text.contains(what), "{what} in {}", list.text);
        };
        says(&shape(1.0, None), "0.53 on, into 1.00");
        says(&with(shape(1.0, None), |s| s.before = true), "before");
        let mut one = shape(1.0, None);
        if let Subject::Shape(ShapeStrip {
            scrub: Some(scrub), ..
        }) = &mut one.subject
        {
            (scrub.samples, scrub.into) = (&SAMPLES[1..], 0);
        }
        assert!(!drawn(&strip, &stage, &one).text.contains("into"));
        let mut state = joint();
        says(&state, "952 points");
        let Subject::Joint(j) = &mut state.subject else {
            unreachable!()
        };
        j.partner = Some("knee_r");
        says(&state, "with knee_r");
        let Subject::Joint(j) = &mut state.subject else {
            unreachable!()
        };
        (j.locked, j.points, j.view) = (true, 1, View::Lines);
        says(&state, "Locked");
        says(&state, "Lines");
        state.refused = Some("too little here");
        says(&state, "too little here");
        let mut state = joint();
        let Subject::Joint(j) = &mut state.subject else {
            unreachable!()
        };
        j.picking = true;
        says(&state, "tap or slide to choose");
    }

    #[test]
    fn several_are_counted_and_named_as_far_as_there_is_room() {
        let names = [
            "UpArm_l",
            "Clavicle_l",
            "Spine3",
            "a_joint_with_a_long_name",
        ];
        let names = names.map(String::from);
        let grey = Rgba::new(0.5, 0.5, 0.5, 1.0);
        let group = |n: usize| Group {
            names: Box::leak(names[..n].to_vec().into_boxed_slice()),
            hues: [grey; 3],
            weights: [1.0, 0.5, 0.0],
        };
        assert_eq!(group(3).said(400.0), "UpArm_l, Clavicle_l, Spine3");
        let short = group(4).said(150.0);
        assert!(
            short.starts_with("UpArm_l") && short.contains(" +"),
            "{short}"
        );
        assert!(font::width(&short, 13.0) <= 150.0);
        for stage in stages() {
            let mut state = joint();
            let Subject::Joint(j) = &mut state.subject else {
                unreachable!()
            };
            (j.group, j.locks) = (Some(group(3)), 2);
            let strip = arrived(&stage, &state);
            let text = drawn(&strip, &stage, &state).text;
            assert!(
                text.contains("3 joints") && text.contains("2 of 3"),
                "{text}"
            );
            // One lock for them all.
            let lock = middle(places(&stage, &state.subject).view.unwrap().1);
            assert_eq!(tap(&stage, &state, lock), Some(StripEvent::Lock(true)));
            let several = with(shape(0.5, None), |_| {});
            let mut several = several;
            if let Subject::Shape(s) = &mut several.subject {
                s.group = Some(group(4));
            }
            let text = drawn(&strip, &stage, &several).text;
            assert!(
                text.contains("4 shapes") && text.contains("UpArm_l"),
                "{text}"
            );
        }
    }

    #[test]
    fn the_ball_goes_with_the_finger_and_swings_back_to_exactly_nought() {
        for stage in stages() {
            let state = joint();
            let c = middle(places(&stage, &state.subject).middle);
            for cancelled in [false, true] {
                let mut strip = arrived(&stage, &state);
                let at = touch(FINGER, moved(c, 17.0, -6.0), 0.0);
                let half = Answer::Did(StripEvent::Wiggle(Vec2::new(0.5, -0.5)));
                assert_eq!(strip.press(at, &stage, &state), half);
                // Held, it stays: the finger says where it is.
                assert_eq!(strip.step(0.2, &stage, &state), None);
                strip.release(at, cancelled, &stage, &state);
                let mut went = Vec::new();
                while let Some(StripEvent::Wiggle(to)) = strip.step(1.0 / 60.0, &stage, &state) {
                    went.push(to);
                }
                assert!(went.iter().any(|p| p.x < -0.1), "past its rest");
                assert_eq!(went.last(), Some(&Vec2::new(0.0, 0.0)));
                assert!(went.len() < 180, "{}", went.len());
            }
            let calm = Stage {
                calm: true,
                ..stage
            };
            let mut strip = arrived(&calm, &state);
            let at = touch(FINGER, moved(c, 17.0, 0.0), 0.0);
            strip.press(at, &calm, &state);
            strip.release(at, false, &calm, &state);
            let rest = StripEvent::Wiggle(Vec2::new(0.0, 0.0));
            assert_eq!(strip.step(0.01, &calm, &state), Some(rest));
            assert_eq!(strip.step(0.01, &calm, &state), None);
        }
    }

    #[test]
    fn one_thumb_moves_the_joint_while_the_pen_works_the_rest() {
        let stage = stage(PANES[1], Hand::Left);
        let state = joint();
        let at = places(&stage, &state.subject);
        let mut strip = arrived(&stage, &state);
        strip.press(touch(FINGER, middle(at.middle), 0.0), &stage, &state);
        strip.press(touch(PEN, middle(at.mirror), 0.0), &stage, &state);
        let up = touch(PEN, middle(at.mirror), 0.1);
        let both = Answer::Did(StripEvent::Mirror(true));
        assert_eq!(strip.release(up, false, &stage, &state), both);
        let to = touch(FINGER, moved(middle(at.middle), 34.0, 0.0), 0.2);
        let far = Answer::Did(StripEvent::Wiggle(Vec2::new(1.0, 0.0)));
        assert_eq!(strip.moved(to, &stage, &state), far);
        assert!(strip.drop_all(&stage, &state).is_empty());
        assert_eq!(strip.moved(to, &stage, &state), Answer::Missed);
    }

    #[test]
    fn a_stroke_fades_it_and_a_near_one_sends_it_away_until_it_ends() {
        let rest = stage(PANES[0], Hand::Right);
        let state = joint();
        let strip_at = places(&rest, &state.subject).strip;
        let light = |strip: &Strip, stage: &Stage| strongest(&drawn(strip, stage, &state));
        let drawing = |at: Vec2| Stage {
            stroke: Some(at),
            ..rest
        };
        let mut strip = arrived(&rest, &state);
        let far = drawing(Vec2::new(800.0, 200.0));
        settle(&mut strip, &far, &state);
        assert!((light(&strip, &far) - 0.28).abs() < 0.02);
        let near = drawing(moved(strip_at.min, 100.0, -79.0));
        settle(&mut strip, &near, &state);
        assert_eq!(light(&strip, &near), 0.0);
        settle(&mut strip, &far, &state);
        assert_eq!(light(&strip, &far), 0.0, "until the pen lifts");
        assert_eq!(strip.hit(middle(strip_at), &far, &state), None);
        settle(&mut strip, &rest, &state);
        assert!(light(&strip, &rest) > 0.9);
        // Not from under the thumb on the ball.
        let ball = middle(places(&rest, &state.subject).middle);
        strip.press(touch(FINGER, ball, 0.0), &rest, &state);
        settle(&mut strip, &near, &state);
        assert!(light(&strip, &near) > 0.2);
        for gone in [
            Stage { menu: true, ..rest },
            Stage {
                open: false,
                ..rest
            },
        ] {
            settle(&mut strip, &gone, &state);
            assert_eq!(light(&strip, &gone), 0.0);
            assert_eq!(strip.hit(middle(strip_at), &gone, &state), None);
        }
    }

    #[test]
    fn a_diamond_swells_as_the_handle_reaches_it_and_a_new_one_grows_in() {
        let stage = stage(PANES[0], Hand::Right);
        let mut strip = arrived(&stage, &shape(0.6, None));
        assert_eq!((strip.tick.at, strip.born.at), (0.0, 0.0));
        strip.step(1.0 / 120.0, &stage, &shape(0.5, None));
        assert!(strip.tick.at > 0.5 && strip.born.at == 0.0);
        settle(&mut strip, &stage, &shape(0.5, None));
        assert_eq!(strip.tick.at, 0.0, "once");
        let mut one = shape(0.6, None);
        if let Subject::Shape(ShapeStrip {
            scrub: Some(scrub), ..
        }) = &mut one.subject
        {
            (scrub.samples, scrub.into) = (&SAMPLES[1..], 0);
        }
        strip.step(0.01, &stage, &one);
        assert_eq!(strip.born.at, 0.0, "one fewer is no news");
        strip.step(1.0 / 120.0, &stage, &shape(0.6, None));
        assert!(strip.born.at > 0.4);
        // Another shape with more samples is not a new sample.
        settle(&mut strip, &stage, &one);
        let other = with(shape(0.6, None), |s| s.name = "elbow");
        strip.step(1.0 / 120.0, &stage, &other);
        assert_eq!(strip.born.at, 0.0);
    }

    #[test]
    fn a_name_is_whole_where_the_pane_has_room_for_it() {
        for stage in stages() {
            for name in ["Hip", "shoulder_l_down_90", "shoulder_l_driver_rz_135"] {
                for mut state in [shape(0.0, None), joint()] {
                    let from = match &mut state.subject {
                        Subject::Shape(shape) => {
                            shape.name = name;
                            42.0
                        }
                        Subject::Joint(joint) => {
                            joint.name = name;
                            36.0
                        }
                    };
                    let place = places(&stage, &state.subject);
                    assert!(place.mirror.max.x <= place.strip.max.x + 0.1);
                    if stage.pane.width() >= 900.0 {
                        let room = place.name.width() - from - 2.0;
                        assert_eq!(font::fit_name(name, room, 15.0), name);
                    }
                }
            }
        }
    }

    #[test]
    fn whatever_it_is_told_what_it_draws_is_finite_and_long_names_are_cut() {
        for stage in stages() {
            for curve in [&[][..], &[0.4][..], &CURVE[..]] {
                for at in [-1.0, 0.0, 0.33, 1.0, 7.0] {
                    let mut state = with(shape(at, Some(0.5)), |s| {
                        s.name = "a_shape_with_a_name_much_too_long_for_its_place";
                    });
                    if let Subject::Shape(ShapeStrip {
                        scrub: Some(scrub), ..
                    }) = &mut state.subject
                    {
                        (scrub.curve, scrub.into) = (curve, 9);
                    }
                    let strip = arrived(&stage, &state);
                    let list = drawn(&strip, &stage, &state);
                    assert!(list.points.iter().all(|v| v.is_finite()));
                    assert!(list
                        .prims
                        .iter()
                        .all(|p| p.bounds.iter().all(|v| v.is_finite())));
                    let place = places(&stage, &state.subject);
                    let name = list
                        .prims
                        .iter()
                        .find(|p| p.kind == ovrig_types::draw::PrimKind::Text)
                        .unwrap();
                    assert!(name.bounds[0] + name.bounds[2] <= place.name.max.x);
                }
            }
        }
    }
}
