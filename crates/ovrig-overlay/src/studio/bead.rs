//! The bead: the brush, at the edge by the hand that does not draw.
//!
//! The disc inside is its size, the arc round it its strength. Dragged
//! sideways it changes size, up and down strength; tapped, it asks for the
//! wheel of brushes. Three buttons under it change what drawing means,
//! while held or, tapped, until tapped again. The grip over it moves it
//! along the edge, and across the pane to the other hand.

use super::{go, moved, pen, strip, Answer, Change, Dock, Hand, Hold, Presence, Stage, Tone};
use super::{Touch, BODY, DARK, WANDER};
use crate::ink::{faded, plate_width, Ink, GOING, SOFT};
use crate::{feel, theme, Icon, Spring};
use ovrig_types::draw::DrawList;
use ovrig_types::{Rect, Rgba, Vec2};
use std::f32::consts::{PI, TAU};

/// The bead's radius.
pub const RADIUS: f32 = 34.0;
/// How far from its centre the bead is touched.
pub const REACH: f32 = 38.0;
/// A button's radius.
pub const BUTTON: f32 = 26.0;
/// How far from its centre a button is touched.
pub const BUTTON_REACH: f32 = 30.0;
/// The brush sizes the bead goes through, in screen pixels.
pub const SIZES: (f32, f32) = (10.0, 160.0);
/// From the pane's edge to the bead's centre.
const EDGE: f32 = 54.0;
/// The buttons' centres under the bead's.
const BUTTONS: [f32; 3] = [84.0, 146.0, 208.0];
/// The grip's centre over the bead's, and how far from it it is touched.
const GRIP: f32 = 60.0;
const GRIP_REACH: f32 = 24.0;
/// The grip ends where the bead's own reach begins.
const GRIP_FLOOR: f32 = 40.0;
/// How near the strip the bead comes: its buttons stay clear of it.
const CLEAR: f32 = 246.0;
/// How far a drag goes before it is one, and picks its direction.
const SET_OUT: f32 = 6.0;
/// Size and strength a pixel.
const SIZE_RATE: f32 = 0.012;
const STRENGTH_RATE: f32 = 0.005;
/// A button let go of sooner than this was tapped.
const TAP: f64 = 0.28;
/// How long the names stand the first time.
const NAMES: f32 = 3.2;
/// The heights the grip can take the bead to.
const HEIGHTS: (f32, f32) = (0.2, 0.62);

/// The three buttons, top to bottom.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Slot {
    /// Smooth, or the brush before when Smooth is in hand.
    Smooth,
    /// The opposite of the brush.
    Opposite,
    /// Before when sculpting, Pick when painting weights.
    Look,
}

impl Slot {
    /// All of them, top to bottom.
    pub const ALL: [Slot; 3] = [Slot::Smooth, Slot::Opposite, Slot::Look];
}

/// How one button stands.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BeadButton<'a> {
    /// Its picture.
    pub icon: Icon,
    /// Its name.
    pub label: &'a str,
    /// It is in force, whether a finger, a key or a tap put it there.
    pub on: bool,
    /// It stays in force with nothing held.
    pub kept: bool,
}

/// What the brush is waiting for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Wait {
    /// Nothing.
    #[default]
    None,
    /// What it works on is being opened.
    Opening,
    /// A stroke is being written.
    Landing,
}

impl Wait {
    /// How long it goes on before it is worth showing.
    fn patience(self) -> f32 {
        match self {
            Wait::None => f32::INFINITY,
            Wait::Opening => 0.15,
            Wait::Landing => 0.4,
        }
    }
}

/// How the brush stands.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BeadState<'a> {
    /// The brush's picture.
    pub icon: Icon,
    /// Its radius in screen pixels, within [`SIZES`].
    pub size: f32,
    /// 0 to 1.
    pub strength: f32,
    /// What it does.
    pub tone: Tone,
    /// The buttons, as [`Slot::ALL`].
    pub buttons: [BeadButton<'a>; 3],
    /// What it is waiting for.
    pub wait: Wait,
    /// It cannot be used on this.
    pub refused: bool,
}

/// What a hand did with the bead.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum BeadEvent {
    /// The brush's radius in screen pixels.
    Size(Change<f32>),
    /// The brush's strength.
    Strength(Change<f32>),
    /// Tapped: open the wheel of brushes, pinned, centred here.
    Wheel(Vec2),
    /// A button went down.
    Held(Slot),
    /// A button was let go of.
    LetGo {
        /// Which.
        slot: Slot,
        /// Whether it is to stay in force: turned over by a tap, as it was
        /// after a hold or a cancelled touch.
        kept: bool,
    },
    /// The grip moved the widgets.
    Dock(Change<Dock>),
}

/// What of the bead is touched.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BeadPart {
    /// The pill over it.
    Grip,
    /// The bead itself.
    Bead,
    /// A button.
    Button(Slot),
}

/// Which way a drag on the bead went.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Axis {
    Size,
    Strength,
}

/// A drag on the bead.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Turn {
    axis: Axis,
    before: f32,
    value: f32,
    last: Vec2,
    gear: f32,
}

/// Where the bead's parts are.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BeadPlaces {
    /// The grip's centre.
    pub grip: Vec2,
    /// The bead's centre.
    pub bead: Vec2,
    /// The buttons' centres, as [`Slot::ALL`].
    pub buttons: [Vec2; 3],
}

/// Where the bead's parts are on a stage, at rest.
pub fn places(stage: &Stage) -> BeadPlaces {
    let pane = stage.pane;
    let x = match stage.dock.hand {
        Hand::Right => pane.min.x + EDGE,
        Hand::Left => pane.max.x - EDGE,
    };
    let floor = strip::rect(stage, strip::JOINT_WIDTH).min.y - CLEAR;
    let y = (pane.min.y + pane.height() * stage.dock.height)
        .min(floor)
        .max(pane.min.y + 150.0);
    BeadPlaces {
        grip: Vec2::new(x, y - GRIP),
        bead: Vec2::new(x, y),
        buttons: BUTTONS.map(|down| Vec2::new(x, y + down)),
    }
}

/// The bead.
#[derive(Clone, Debug)]
pub struct Bead {
    presence: Presence,
    /// The brush's icon settling in after a change.
    pop: Spring,
    icon: Option<Icon>,
    /// The wheel's hub on its way to being the bead.
    fly: Spring,
    from: Vec2,
    /// How much longer the names stand.
    names: f32,
    wait: Wait,
    waited: f32,
    /// How far round the arc has turned while waiting.
    round: f32,
    grip: Option<(Hold<()>, Dock)>,
    bead: Option<(Hold<()>, Option<Turn>)>,
    /// A hold on each button, and whether something was drawn meanwhile.
    buttons: [Option<(Hold<()>, bool)>; 3],
}

impl Default for Bead {
    fn default() -> Bead {
        Bead {
            presence: Presence::new(),
            pop: Spring::new(1.0).lively(),
            icon: None,
            fly: Spring::new(1.0),
            from: Vec2::new(0.0, 0.0),
            names: 0.0,
            wait: Wait::None,
            waited: 0.0,
            round: 0.0,
            grip: None,
            bead: None,
            buttons: [None; 3],
        }
    }
}

impl Bead {
    /// The hub of the wheel at `from` becomes the bead.
    pub fn arrive(&mut self, from: Vec2) {
        self.from = from;
        self.fly.put(0.0);
        self.fly.aim(1.0);
    }

    /// Says what everything is for a few seconds: once a session.
    pub fn introduce(&mut self) {
        self.names = NAMES;
    }

    /// Takes the names away: something else is where they stand.
    pub fn hush(&mut self) {
        self.names = 0.0;
    }

    /// A stroke began: a button held through it was held, not tapped,
    /// however soon it is let go of.
    pub fn stroke_began(&mut self) {
        for (_, used) in self.buttons.iter_mut().flatten() {
            *used = true;
        }
    }

    /// What of the bead is at `at`.
    pub fn hit(&self, at: Vec2, stage: &Stage) -> Option<BeadPart> {
        if !stage.reachable() {
            return None;
        }
        let places = places(stage);
        if at.distance(places.grip) <= GRIP_REACH && at.y < places.bead.y - GRIP_FLOOR {
            return Some(BeadPart::Grip);
        }
        if at.distance(places.bead) <= REACH {
            return Some(BeadPart::Bead);
        }
        Slot::ALL
            .into_iter()
            .zip(places.buttons)
            .find(|(_, centre)| at.distance(*centre) <= BUTTON_REACH)
            .map(|(slot, _)| BeadPart::Button(slot))
    }

    /// A contact landed.
    pub fn press(&mut self, touch: Touch, stage: &Stage) -> Answer<BeadEvent> {
        let Some(part) = self.hit(touch.at, stage) else {
            return Answer::Missed;
        };
        let hold = Hold::new(touch, ());
        match part {
            BeadPart::Grip if self.grip.is_none() => self.grip = Some((hold, stage.dock)),
            BeadPart::Bead if self.bead.is_none() => self.bead = Some((hold, None)),
            BeadPart::Button(slot) if self.buttons[slot as usize].is_none() => {
                self.buttons[slot as usize] = Some((hold, false));
                return Answer::Did(BeadEvent::Held(slot));
            }
            // A second finger on what a first one holds: taken, and idle.
            _ => {}
        }
        Answer::Took
    }

    /// A contact the bead has moved.
    pub fn moved(
        &mut self,
        touch: Touch,
        stage: &Stage,
        state: &BeadState<'_>,
    ) -> Answer<BeadEvent> {
        if let Some((hold, before)) = owned(&mut self.grip, touch) {
            hold.follow(touch.at);
            if hold.moved < SET_OUT {
                return Answer::Took;
            }
            // Taken by where the grip was, so it does not jump to the hand.
            let pane = stage.pane;
            let was = places(&Stage {
                dock: *before,
                ..*stage
            });
            let y = was.bead.y + touch.at.y - hold.from.y;
            let height = (y - pane.min.y) / pane.height().max(1.0);
            let dock = Dock {
                hand: if touch.at.x > middle_x(pane) {
                    Hand::Left
                } else {
                    Hand::Right
                },
                height: height.clamp(HEIGHTS.0, HEIGHTS.1),
            };
            if dock == stage.dock {
                return Answer::Took;
            }
            return Answer::Did(BeadEvent::Dock(Change::Live(dock)));
        }
        if let Some((hold, turn)) = owned(&mut self.bead, touch) {
            hold.follow(touch.at);
            let from = hold.from;
            let Some(turn) = turn else {
                if hold.moved > SET_OUT {
                    let go = touch.at - from;
                    let (axis, before) = if go.x.abs() > go.y.abs() {
                        (Axis::Size, state.size)
                    } else {
                        (Axis::Strength, state.strength)
                    };
                    *turn = Some(Turn {
                        axis,
                        before,
                        value: before,
                        last: touch.at,
                        gear: 1.0,
                    });
                }
                return Answer::Took;
            };
            let by = touch.at - turn.last;
            let off = touch.at - from;
            turn.last = touch.at;
            // Off its own line either way the drag is finer.
            let away = match turn.axis {
                Axis::Size => off.y,
                Axis::Strength => off.x,
            };
            turn.gear = feel::gear(-away.abs()) as f32;
            turn.value = match turn.axis {
                Axis::Size => (turn.value * (by.x * stage.inward() * SIZE_RATE * turn.gear).exp())
                    .clamp(SIZES.0, SIZES.1),
                Axis::Strength => (turn.value - by.y * STRENGTH_RATE * turn.gear).clamp(0.0, 1.0),
            };
            return Answer::Did(turn.event(Change::Live));
        }
        for (hold, _) in self.buttons.iter_mut().flatten() {
            if hold.contact == touch.contact {
                hold.follow(touch.at);
                return Answer::Took;
            }
        }
        Answer::Missed
    }

    /// A contact lifted, or was `cancelled` by the platform.
    pub fn release(
        &mut self,
        touch: Touch,
        cancelled: bool,
        stage: &Stage,
        state: &BeadState<'_>,
    ) -> Answer<BeadEvent> {
        if owned(&mut self.grip, touch).is_some() {
            let before = self.grip.take().map_or(stage.dock, |(_, before)| before);
            return match (cancelled, before == stage.dock) {
                (_, true) => Answer::Took,
                (true, _) => Answer::Did(BeadEvent::Dock(Change::Undone(before))),
                (false, _) => Answer::Did(BeadEvent::Dock(Change::Done(stage.dock))),
            };
        }
        if owned(&mut self.bead, touch).is_some() {
            return match self.bead.take().and_then(|(_, turn)| turn) {
                Some(mut turn) if cancelled => {
                    turn.value = turn.before;
                    Answer::Did(turn.event(Change::Undone))
                }
                Some(turn) => Answer::Did(turn.event(Change::Done)),
                None if cancelled => Answer::Took,
                None => Answer::Did(BeadEvent::Wheel(wheel_place(stage))),
            };
        }
        for slot in Slot::ALL {
            let held = &mut self.buttons[slot as usize];
            let Some((hold, used)) = owned(held, touch) else {
                continue;
            };
            hold.follow(touch.at);
            let tapped = !cancelled
                && !*used
                && stage.stroke.is_none()
                && hold.moved < WANDER
                && hold.dwell.at(touch.time) < TAP;
            *held = None;
            // A tap turns it over; anything else leaves it as it was.
            let kept = state.buttons[slot as usize].kept != tapped;
            return Answer::Did(BeadEvent::LetGo { slot, kept });
        }
        Answer::Missed
    }

    /// Lets go of everything, as if each contact had been cancelled: the
    /// window lost the hand, or the brush was put away.
    pub fn drop_all(&mut self, stage: &Stage, state: &BeadState<'_>) -> Vec<BeadEvent> {
        let holds = [
            self.grip.as_ref().map(|(hold, _)| *hold),
            self.bead.as_ref().map(|(hold, _)| *hold),
        ];
        let buttons = self.buttons.map(|b| b.map(|(hold, _)| hold));
        holds
            .into_iter()
            .chain(buttons)
            .flatten()
            .filter_map(|hold| {
                let touch = Touch {
                    contact: hold.contact,
                    at: hold.at,
                    time: 0.0,
                };
                self.release(touch, true, stage, state).event()
            })
            .collect()
    }

    /// A frame at `now` sees the buttons that are down still down.
    pub fn pass(&mut self, now: f64) {
        for (hold, _) in self.buttons.iter_mut().flatten() {
            hold.dwell.pass(now);
        }
    }

    /// Moves what moves by itself on by `dt` seconds.
    pub fn step(&mut self, dt: f32, stage: &Stage, state: &BeadState<'_>) {
        self.presence.step(stage, dt);
        if stage.stroke.is_some() {
            self.stroke_began();
        }
        if self.icon.replace(state.icon) != Some(state.icon) {
            self.pop.put(0.55);
        }
        go(&mut self.pop, 1.0, dt, stage.calm);
        go(&mut self.fly, 1.0, dt, stage.calm);
        self.names = (self.names - dt).max(0.0);
        if self.wait != state.wait {
            (self.wait, self.waited, self.round) = (state.wait, 0.0, 0.0);
        }
        self.waited += dt;
        if self.turning() && !stage.calm {
            self.round = (self.round + dt * 0.45 * TAU) % TAU;
        }
    }

    /// Whether the wait has gone on long enough to show.
    fn turning(&self) -> bool {
        self.waited > self.wait.patience()
    }

    /// Draws the bead, its buttons and its grip.
    pub fn draw(&self, list: &mut DrawList, stage: &Stage, state: &BeadState<'_>) {
        let alpha = self.presence.alpha();
        if alpha < 0.01 {
            return;
        }
        let inward = stage.inward();
        let out = -inward
            * ((1.0 - self.presence.shown.at) * 90.0 + self.presence.aside.at.max(0.0) * 10.0);
        let at = places(stage);
        let grip = moved(at.grip, out, 0.0);
        let bead = moved(at.bead, out, 0.0);
        let mut pen = pen(list, alpha);
        let pill = |half: f32, tall: f32| {
            Rect::from_xywh(grip.x - half, grip.y - tall * 0.5, half * 2.0, tall)
        };
        let held = if self.grip.is_some() { 0.95 } else { 0.6 };
        pen.rect(pill(19.0, 6.0), 3.0, faded(DARK, 0.75), theme::NONE);
        let white = Rgba::new(1.0, 1.0, 1.0, held);
        pen.rect(pill(18.0, 4.0), 2.0, white, theme::NONE);
        self.draw_bead(&mut pen, bead, state);
        for (n, button) in state.buttons.iter().enumerate() {
            let centre = moved(at.buttons[n], out, 0.0);
            self.draw_button(&mut pen, centre, inward, n, button);
        }
        let beside = moved(bead, inward * (RADIUS + 18.0), 0.0);
        if let Some((_, Some(turn))) = &self.bead {
            let text = match turn.axis {
                Axis::Size => format!("Size {:.0}", state.size * 2.0),
                Axis::Strength => format!("Strength {:.0}", state.strength * 100.0),
            };
            plate_beside(&mut pen, beside, inward, 14.0, theme::ACTIVE, &text);
            if let Some(gear) = feel::gear_name(f64::from(turn.gear)) {
                let under = moved(beside, 0.0, 26.0);
                plate_beside(&mut pen, under, inward, 12.0, SOFT, &gear);
            }
        } else if self.names > 0.0 {
            let mut pen = pen.over(0, self.names * 2.0);
            let text = "Drag: size, up for strength";
            plate_beside(&mut pen, beside, inward, 13.0, theme::TEXT, text);
        }
    }

    fn draw_bead(&self, pen: &mut Ink<'_>, at: Vec2, state: &BeadState<'_>) {
        let colour = if state.refused {
            GOING
        } else {
            state.tone.colour()
        };
        pen.bead(at, RADIUS, &theme::GLASS_HUB);
        pen.disc(at, RADIUS - 1.0, faded(BODY, 0.72));
        let part = ((state.size - SIZES.0) / (SIZES.1 - SIZES.0)).clamp(0.0, 1.0);
        let size = 6.0 + (RADIUS - 12.0) * part.sqrt();
        let light = Rgba { a: 0.16, ..colour };
        for share in [1.0, 0.72, 0.44] {
            pen.disc(at, size * share, light);
        }
        pen.ring(at, size, 1.4, Rgba { a: 0.55, ..colour });
        let round = RADIUS + 4.0;
        pen.ring(at, round, 6.0, faded(BODY, 0.6));
        pen.ring(at, round, 4.0, Rgba::new(1.0, 1.0, 1.0, 0.16));
        let strength = state.strength.clamp(0.0, 1.0).max(0.01);
        if self.turning() {
            // Never a whole ring, which would not be seen to turn.
            let long = (strength * TAU).clamp(0.6, 5.0);
            let from = self.round - PI * 0.5;
            pen.arc(at, round, 4.0, (from, from + long), colour);
        } else {
            pen.sweep(at, round, 4.0, strength, colour);
        }
        let fly = self.fly.at.clamp(0.0, 1.0);
        if fly < 0.999 {
            // The wheel's hub on its way over, in a shallow arc.
            let way = at - self.from;
            let x = self.from.x + way.x * fly;
            let y = self.from.y + way.y * fly - (fly * PI).sin() * 40.0;
            let mut pen = Ink {
                list: &mut *pen.list,
                alpha: 1.0,
                layer: pen.layer,
            };
            let hub = Vec2::new(x, y);
            pen.lit_bead(hub, 18.0 + 16.0 * fly);
            pen.icon_haloed(state.icon, hub, 26.0, theme::TEXT);
            return;
        }
        pen.icon_haloed(state.icon, at, 26.0 * self.pop.at, theme::TEXT);
        if state.refused {
            // Not by colour alone.
            let badge = moved(at, 27.0, -27.0);
            pen.disc(badge, 11.0, faded(BODY, 0.9));
            pen.disc(badge, 9.5, GOING);
            pen.icon(Icon::Cross, badge, 10.0, DARK);
        }
    }

    fn draw_button(
        &self,
        pen: &mut Ink<'_>,
        at: Vec2,
        inward: f32,
        n: usize,
        button: &BeadButton<'_>,
    ) {
        let held = self.buttons[n].is_some();
        let on = button.on || held;
        let radius = BUTTON + if held { 3.0 } else { 0.0 };
        if on {
            pen.lit_bead(at, radius);
        } else {
            pen.bead(at, radius, &theme::GLASS_HUB);
            pen.disc(at, radius - 1.0, faded(BODY, 0.72));
        }
        if button.kept {
            pen.ring(at, radius + 3.0, 2.0, theme::ACTIVE);
        }
        pen.icon_haloed(button.icon, at, 21.0, theme::TEXT);
        let light = if on { 1.0 } else { self.names * 2.0 };
        if light > 0.0 {
            let colour = if on { theme::ACTIVE } else { theme::TEXT };
            let beside = moved(at, inward * (radius + 12.0), 0.0);
            let mut pen = pen.over(0, light);
            plate_beside(&mut pen, beside, inward, 13.0, colour, button.label);
        }
    }
}

impl Turn {
    fn event(&self, change: fn(f32) -> Change<f32>) -> BeadEvent {
        match self.axis {
            Axis::Size => BeadEvent::Size(change(self.value)),
            Axis::Strength => BeadEvent::Strength(change(self.value)),
        }
    }
}

/// The hold in `slot`, when it is the contact's.
fn owned<T>(slot: &mut Option<(Hold<()>, T)>, touch: Touch) -> Option<(&mut Hold<()>, &mut T)> {
    slot.as_mut()
        .filter(|(hold, _)| hold.contact == touch.contact)
        .map(|(hold, more)| (hold, more))
}

fn middle_x(pane: Rect) -> f32 {
    (pane.min.x + pane.max.x) * 0.5
}

/// Where the wheel of brushes opens: beside the bead, whole on the pane.
fn wheel_place(stage: &Stage) -> Vec2 {
    let pane = stage.pane;
    let x = match stage.dock.hand {
        Hand::Right => pane.min.x + 230.0,
        Hand::Left => pane.max.x - 230.0,
    };
    let y = places(stage)
        .bead
        .y
        .min(pane.max.y - 330.0)
        .max(pane.min.y + 210.0);
    Vec2::new(x, y)
}

/// A word on a plate that begins at `at` and goes inward.
fn plate_beside(pen: &mut Ink<'_>, at: Vec2, inward: f32, size: f32, colour: Rgba, text: &str) {
    let half = plate_width(text, size) * 0.5;
    pen.plate(moved(at, inward * half, 0.0), size, colour, text);
}

#[cfg(test)]
mod tests {
    use super::super::testing::{stage, stages, strongest, touch, FINGER, PANES, PEN};
    use super::*;

    fn button(label: &str) -> BeadButton<'_> {
        BeadButton {
            icon: Icon::Smooth,
            label,
            on: false,
            kept: false,
        }
    }

    fn state() -> BeadState<'static> {
        BeadState {
            icon: Icon::Grab,
            size: 40.0,
            strength: 0.5,
            tone: Tone::Adds,
            buttons: ["Smooth", "Opposite", "Before"].map(button),
            wait: Wait::None,
            refused: false,
        }
    }

    fn drawn(bead: &Bead, stage: &Stage, state: &BeadState<'_>) -> DrawList {
        let mut list = DrawList::default();
        bead.draw(&mut list, stage, state);
        list
    }

    /// A bead that has arrived.
    fn arrived(stage: &Stage) -> Bead {
        let mut bead = Bead::default();
        for _ in 0..90 {
            bead.step(1.0 / 60.0, stage, &state());
        }
        bead
    }

    /// Presses at `from`, goes through `by`, and answers what each did.
    fn drag(bead: &mut Bead, stage: &Stage, from: Vec2, by: &[(f32, f32)]) -> Vec<BeadEvent> {
        let mut state = state();
        let mut out = Vec::new();
        out.extend(bead.press(touch(FINGER, from, 0.0), stage).event());
        for (x, y) in by {
            let at = touch(FINGER, moved(from, *x, *y), 0.1);
            let event = bead.moved(at, stage, &state).event();
            match event {
                Some(BeadEvent::Size(to)) => state.size = to.value(),
                Some(BeadEvent::Strength(to)) => state.strength = to.value(),
                _ => {}
            }
            out.extend(event);
        }
        out
    }

    #[test]
    fn it_sits_by_the_free_hand_clear_of_the_strip_and_every_part_takes_a_fingertip() {
        for stage in stages() {
            let bead = Bead::default();
            let at = places(&stage);
            let pane = stage.pane;
            let near = (at.bead.x - pane.min.x).min(pane.max.x - at.bead.x);
            assert_eq!(near, 54.0);
            assert_eq!(at.bead.x < 100.0, stage.dock.hand == Hand::Right);
            let strip = strip::rect(&stage, strip::JOINT_WIDTH);
            assert!(at.buttons[2].y + BUTTON_REACH <= strip.min.y);
            assert!(at.grip.y - GRIP_REACH >= pane.min.y);
            // How far each part goes on answering, up and down and across.
            let mut parts = vec![(at.grip, BeadPart::Grip), (at.bead, BeadPart::Bead)];
            parts.extend(
                Slot::ALL
                    .into_iter()
                    .zip(at.buttons)
                    .map(|(slot, c)| (c, BeadPart::Button(slot))),
            );
            for (centre, part) in parts {
                let run = |dx: f32, dy: f32| {
                    (-60..=60)
                        .filter(|n| {
                            let p = moved(centre, dx * *n as f32, dy * *n as f32);
                            bead.hit(p, &stage) == Some(part)
                        })
                        .count()
                };
                assert!(run(1.0, 0.0) >= 44 && run(0.0, 1.0) >= 44, "{part:?}");
            }
            assert_eq!(bead.hit(Vec2::new(700.0, 300.0), &stage), None);
        }
    }

    #[test]
    fn sideways_is_size_away_from_the_edge_and_up_is_strength() {
        for stage in stages() {
            let centre = places(&stage).bead;
            let inward = stage.inward();
            let mut bead = arrived(&stage);
            let did = drag(
                &mut bead,
                &stage,
                centre,
                &[(4.0, 0.0), (inward * 8.0, 1.0), (inward * 58.0, 1.0)],
            );
            let grown = 40.0 * (50.0f32 * 0.012).exp();
            assert_eq!(did.len(), 1, "nothing before it sets out: {did:?}");
            assert!(
                matches!(did[0], BeadEvent::Size(Change::Live(v)) if (v - grown).abs() < 0.01),
                "{did:?}"
            );
            let up = touch(FINGER, centre, 1.0);
            let end = bead.release(up, false, &stage, &state());
            assert!(matches!(end, Answer::Did(BeadEvent::Size(Change::Done(v))) if v > 72.0));
            // Its direction once picked, a wander off it changes no other.
            let did = drag(
                &mut bead,
                &stage,
                centre,
                &[(0.0, -8.0), (20.0, -28.0), (20.0, -48.0)],
            );
            assert_eq!(did.len(), 2);
            assert!(
                matches!(did[1], BeadEvent::Strength(Change::Live(v)) if (v - 0.7).abs() < 1e-4),
                "{did:?}"
            );
        }
    }

    #[test]
    fn off_its_line_a_drag_is_finer_and_both_ends_hold() {
        let stage = stage(PANES[0], Hand::Right);
        let centre = places(&stage).bead;
        let far = 28.0 + 84.0;
        let mut bead = arrived(&stage);
        let did = drag(
            &mut bead,
            &stage,
            centre,
            &[(8.0, 0.0), (8.0, far), (108.0, far)],
        );
        let Some(BeadEvent::Size(Change::Live(fine))) = did.last() else {
            panic!("{did:?}");
        };
        assert!((fine - 40.0 * (0.12f32).exp()).abs() < 0.01, "{fine}");
        let list = drawn(&bead, &stage, &state());
        assert!(list.text.contains("10x finer") && list.text.contains("Size 80"));
        for (by, end) in [((900.0, 0.0), 160.0), ((-900.0, 0.0), 10.0)] {
            let mut bead = arrived(&stage);
            let did = drag(&mut bead, &stage, centre, &[(by.0 * 0.01, 0.0), by]);
            assert_eq!(did.last(), Some(&BeadEvent::Size(Change::Live(end))));
        }
    }

    #[test]
    fn a_tap_asks_for_the_wheel_whole_on_the_pane() {
        for stage in stages() {
            let centre = places(&stage).bead;
            let mut bead = arrived(&stage);
            assert!(drag(&mut bead, &stage, centre, &[(3.0, 2.0)]).is_empty());
            let up = touch(FINGER, moved(centre, 3.0, 2.0), 0.2);
            let Answer::Did(BeadEvent::Wheel(at)) = bead.release(up, false, &stage, &state())
            else {
                panic!("no wheel");
            };
            let pane = stage.pane;
            // Two rings and their labels.
            assert!(at.x - 200.0 > pane.min.x && at.x + 200.0 < pane.max.x);
            assert!(at.y - 200.0 > pane.min.y && at.y + 200.0 < pane.max.y);
        }
    }

    #[test]
    fn a_button_acts_while_held_and_stays_when_tapped() {
        let stage = stage(PANES[1], Hand::Right);
        let at = places(&stage).buttons[1];
        let mut bead = arrived(&stage);
        let mut state = state();
        let mut go = |time: f64, kept: bool, stroke: bool| {
            state.buttons[1].kept = kept;
            let down = bead.press(touch(FINGER, at, 0.0), &stage);
            assert_eq!(down, Answer::Did(BeadEvent::Held(Slot::Opposite)));
            if stroke {
                bead.stroke_began();
            }
            let frames = (time * 60.0) as u32;
            (0..frames).for_each(|n| bead.pass(f64::from(n) / 60.0));
            bead.release(touch(FINGER, at, time), false, &stage, &state)
        };
        let let_go = |kept| {
            Answer::Did(BeadEvent::LetGo {
                slot: Slot::Opposite,
                kept,
            })
        };
        assert_eq!(go(0.1, false, false), let_go(true), "tapped");
        assert_eq!(go(0.1, true, false), let_go(false), "tapped again");
        assert_eq!(go(0.5, false, false), let_go(false), "held");
        assert_eq!(go(0.5, true, false), let_go(true), "held while kept");
        assert_eq!(go(0.1, false, true), let_go(false), "a quick stroke");
        // A frame that hung before the finger was seen to go up.
        bead.press(touch(FINGER, at, 0.0), &stage);
        [0.01, 1.01].iter().for_each(|now| bead.pass(*now));
        state.buttons[1].kept = false;
        let up = bead.release(touch(FINGER, at, 1.02), false, &stage, &state);
        assert_eq!(up, let_go(true), "tapped all the same");
    }

    #[test]
    fn a_cancelled_touch_puts_back_what_it_changed_and_opens_nothing() {
        for stage in stages() {
            let at = places(&stage);
            let gone = |bead: &mut Bead, stage: &Stage| {
                bead.release(touch(FINGER, at.bead, 0.1), true, stage, &state())
            };
            let mut bead = arrived(&stage);
            drag(&mut bead, &stage, at.bead, &[(8.0, 0.0), (50.0, 0.0)]);
            let undone = BeadEvent::Size(Change::Undone(40.0));
            assert_eq!(gone(&mut bead, &stage), Answer::Did(undone));
            drag(&mut bead, &stage, at.bead, &[]);
            assert_eq!(gone(&mut bead, &stage), Answer::Took, "no wheel");
            drag(&mut bead, &stage, at.buttons[0], &[]);
            let kept = BeadEvent::LetGo {
                slot: Slot::Smooth,
                kept: false,
            };
            assert_eq!(gone(&mut bead, &stage), Answer::Did(kept));
            let did = drag(&mut bead, &stage, at.grip, &[(0.0, -40.0)]);
            let Some(BeadEvent::Dock(Change::Live(dock))) = did.last() else {
                panic!("{did:?}");
            };
            let moved = Stage {
                dock: *dock,
                ..stage
            };
            let undone = BeadEvent::Dock(Change::Undone(stage.dock));
            assert_eq!(gone(&mut bead, &moved), Answer::Did(undone));
            assert_eq!(gone(&mut bead, &stage), Answer::Missed, "all let go of");
        }
    }

    #[test]
    fn the_grip_takes_it_along_the_edge_and_across_to_the_other_hand() {
        for size in PANES {
            let mut stage = stage(size, Hand::Right);
            let at = places(&stage);
            let mut bead = arrived(&stage);
            bead.press(touch(FINGER, at.grip, 0.0), &stage);
            let mut to = |stage: &mut Stage, x: f32, y: f32| {
                let event = bead.moved(touch(FINGER, Vec2::new(x, y), 0.1), stage, &state());
                if let Some(BeadEvent::Dock(change)) = event.event() {
                    stage.dock = change.value();
                }
                bead.step(1.0 / 60.0, stage, &state());
                bead.presence.shown.at
            };
            to(&mut stage, at.grip.x, at.grip.y - 60.0);
            assert!((places(&stage).bead.y - (at.bead.y - 60.0)).abs() < 0.01);
            // Far off the pane it stops, with the grip in reach.
            to(&mut stage, at.grip.x, -900.0);
            assert_eq!(stage.dock.height, HEIGHTS.0);
            let shown = to(&mut stage, size.0 * 0.5 + 20.0, at.grip.y);
            assert_eq!(stage.dock.hand, Hand::Left);
            assert!(shown < 0.5, "it arrives afresh on the other side");
            assert_eq!(places(&stage).bead.x, size.0 - 54.0);
            let done = bead.release(touch(FINGER, at.grip, 0.3), false, &stage, &state());
            assert_eq!(done, Answer::Did(BeadEvent::Dock(Change::Done(stage.dock))));
        }
    }

    #[test]
    fn each_contact_has_its_own_part_and_a_second_on_the_same_one_is_idle() {
        let stage = stage(PANES[0], Hand::Right);
        let at = places(&stage);
        let mut bead = arrived(&stage);
        let state = state();
        // A finger and a pen with the same number.
        bead.press(touch(FINGER, at.buttons[0], 0.0), &stage);
        assert_eq!(
            bead.press(touch(PEN, at.buttons[0], 0.0), &stage),
            Answer::Took
        );
        let pen_up = touch(PEN, at.buttons[0], 0.1);
        assert_eq!(bead.release(pen_up, false, &stage, &state), Answer::Missed);
        bead.press(touch(PEN, at.bead, 0.0), &stage);
        for x in [10.0, 30.0] {
            bead.moved(touch(PEN, moved(at.bead, x, 0.0), 0.2), &stage, &state);
        }
        // Everything let go of at once.
        let all = bead.drop_all(&stage, &state);
        assert_eq!(
            all,
            [
                BeadEvent::Size(Change::Undone(40.0)),
                BeadEvent::LetGo {
                    slot: Slot::Smooth,
                    kept: false
                }
            ]
        );
        assert!(bead.drop_all(&stage, &state).is_empty());
    }

    #[test]
    fn it_fades_for_a_stroke_leaves_for_a_menu_and_is_gone_when_put_away() {
        let rest = stage(PANES[0], Hand::Right);
        let mut bead = arrived(&rest);
        assert!(strongest(&drawn(&bead, &rest, &state())) > 0.9);
        let mut settle = |stage: Stage| {
            for _ in 0..60 {
                bead.step(1.0 / 60.0, &stage, &state());
            }
            let light = strongest(&drawn(&bead, &stage, &state()));
            (light, bead.hit(places(&stage).bead, &stage).is_some())
        };
        let (light, there) = settle(Stage {
            stroke: Some(Vec2::new(800.0, 300.0)),
            ..rest
        });
        // The other hand still holds its buttons while this one draws.
        assert!((light - 0.28).abs() < 0.02 && there, "{light}");
        assert_eq!(settle(Stage { menu: true, ..rest }), (0.0, false));
        assert_eq!(
            settle(Stage {
                open: false,
                ..rest
            }),
            (0.0, false)
        );
    }

    #[test]
    fn it_says_it_waits_only_when_the_wait_is_long_and_that_it_is_refused() {
        let stage = stage(PANES[0], Hand::Right);
        let mut bead = arrived(&stage);
        let start = |bead: &Bead, state: &BeadState<'_>| {
            let list = drawn(bead, &stage, state);
            let round = RADIUS + 4.0 - 2.0;
            let arc = |p: &&ovrig_types::draw::Prim| p.bounds[2] == round;
            list.prims.iter().rev().find(arc).unwrap().radius_or_width
        };
        for (wait, soon) in [(Wait::Opening, 0.1), (Wait::Landing, 0.35)] {
            let waiting = BeadState { wait, ..state() };
            bead.step(0.0, &stage, &waiting);
            bead.step(soon, &stage, &waiting);
            assert_eq!(start(&bead, &waiting), -PI * 0.5, "{wait:?}");
            bead.step(0.1, &stage, &waiting);
            bead.step(0.1, &stage, &waiting);
            assert!(start(&bead, &waiting) > -PI * 0.5, "{wait:?}");
        }
        bead.step(0.1, &stage, &state());
        assert_eq!(start(&bead, &state()), -PI * 0.5);
        let refused = BeadState {
            refused: true,
            ..state()
        };
        let marks = |state: &BeadState<'_>| drawn(&bead, &stage, state).prims.len();
        assert!(marks(&refused) > marks(&state()), "a cross as well as red");
    }

    #[test]
    fn the_names_stand_for_a_while_and_a_held_button_says_its_own() {
        let stage = stage(PANES[0], Hand::Left);
        let mut bead = arrived(&stage);
        assert_eq!(drawn(&bead, &stage, &state()).text, "");
        bead.introduce();
        let text = drawn(&bead, &stage, &state()).text;
        assert!(["Smooth", "Opposite", "Before", "Drag"]
            .iter()
            .all(|w| text.contains(w)));
        bead.step(3.3, &stage, &state());
        assert_eq!(drawn(&bead, &stage, &state()).text, "");
        bead.press(touch(FINGER, places(&stage).buttons[2], 0.0), &stage);
        let list = drawn(&bead, &stage, &state());
        assert!(list.text.contains("Before") && !list.text.contains("Smooth"));
        for p in &list.prims {
            assert!(p.bounds[0] + p.bounds[2].min(300.0) <= stage.pane.max.x + 60.0);
        }
    }

    #[test]
    fn with_less_motion_it_is_at_once_where_it_goes() {
        let mut stage = stage(PANES[1], Hand::Right);
        stage.calm = true;
        let mut bead = Bead::default();
        bead.arrive(Vec2::new(700.0, 400.0));
        bead.step(1.0 / 60.0, &stage, &state());
        let now = drawn(&bead, &stage, &state());
        let waiting = BeadState {
            wait: Wait::Opening,
            ..state()
        };
        for _ in 0..60 {
            bead.step(1.0 / 60.0, &stage, &state());
        }
        assert_eq!(now, drawn(&bead, &stage, &state()));
        bead.step(0.2, &stage, &waiting);
        bead.step(0.2, &stage, &waiting);
        let still = drawn(&bead, &stage, &waiting);
        bead.step(0.2, &stage, &waiting);
        assert_eq!(still, drawn(&bead, &stage, &waiting));
        // With motion the hub flies over.
        let moving = Stage {
            calm: false,
            ..stage
        };
        bead.arrive(Vec2::new(700.0, 400.0));
        bead.step(1.0 / 60.0, &moving, &state());
        let hub = |list: &DrawList| list.prims.iter().any(|p| p.bounds[0] > 300.0);
        assert!(hub(&drawn(&bead, &moving, &state())));
    }
}
