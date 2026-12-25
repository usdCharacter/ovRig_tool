//! The brush in hand: which it is, how big and how strong, and what a
//! held button or key makes of it.

use ovrig_overlay::icons::Icon;
use ovrig_overlay::studio::{bead, BeadButton, BeadState, Slot, Tone, Wait};
use ovrig_types::{BrushDistance, BrushKind, Modifiers, PointerDevice};

/// The part of the radius that feels all of the brush.
pub const FIRM: f32 = 0.35;

/// What the brushes work on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Task {
    /// A skin's weights.
    #[default]
    Weights,
    /// Points.
    Sculpt,
}

/// The brushes, by what a hand calls them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Kind {
    /// Raises the weight.
    #[default]
    Add,
    /// Lowers it.
    Subtract,
    /// Goes to a value.
    Set,
    /// Multiplies by a value.
    Scale,
    /// Goes to the average of the neighbours.
    Smooth,
    /// Goes away from it.
    Sharpen,
    /// Goes to the average under the brush.
    Average,
    /// Carries the surface with the hand.
    Grab,
    /// The same, giving like soft rubber.
    Elastic,
    /// Raises the surface.
    Draw,
    /// Raises each point along its own normal.
    Inflate,
    /// Raises to one even height.
    Layer,
    /// Swells into a lump.
    Blob,
    /// Cuts a line in.
    Crease,
    /// Draws points together.
    Pinch,
    /// Builds up in strips.
    Clay,
    /// Presses to a plane.
    Flatten,
    /// Evens the spacing and keeps the form.
    Relax,
    /// Evens the surface out.
    SmoothPoints,
    /// Heightens its detail.
    SharpenPoints,
    /// Takes a shape away.
    Erase,
    /// Smooths a shape and not the surface.
    SmoothShape,
    /// Makes more of a shape.
    Amplify,
}

/// All that is said of a brush: its task, its name in a command, which is
/// the engine's own, its name on the wheel, its picture and its engine.
type Entry = (Task, &'static str, &'static str, Icon, BrushKind);

impl Kind {
    /// All of them.
    pub const ALL: [Kind; 23] = [
        Kind::Add,
        Kind::Subtract,
        Kind::Set,
        Kind::Scale,
        Kind::Smooth,
        Kind::Sharpen,
        Kind::Average,
        Kind::Grab,
        Kind::Elastic,
        Kind::Draw,
        Kind::Inflate,
        Kind::Layer,
        Kind::Blob,
        Kind::Crease,
        Kind::Pinch,
        Kind::Clay,
        Kind::Flatten,
        Kind::Relax,
        Kind::SmoothPoints,
        Kind::SharpenPoints,
        Kind::Erase,
        Kind::SmoothShape,
        Kind::Amplify,
    ];

    #[rustfmt::skip]
    fn entry(self) -> Entry {
        use Task::{Sculpt, Weights};
        match self {
            Kind::Add => (Weights, "add", "Add", Icon::WeightAdd, BrushKind::Add),
            Kind::Subtract => (Weights, "subtract", "Subtract", Icon::WeightTake, BrushKind::Subtract),
            Kind::Set => (Weights, "replace", "Set", Icon::WeightSet, BrushKind::Replace),
            Kind::Scale => (Weights, "scale", "Scale", Icon::WeightScale, BrushKind::Scale),
            Kind::Smooth => (Weights, "smooth", "Smooth", Icon::Smooth, BrushKind::Smooth),
            Kind::Sharpen => (Weights, "sharpen", "Sharpen", Icon::Sharpen, BrushKind::Sharpen),
            Kind::Average => (Weights, "average", "Average", Icon::WeightAverage, BrushKind::Average),
            Kind::Grab => (Sculpt, "grab", "Grab", Icon::Grab, BrushKind::Grab),
            Kind::Elastic => (Sculpt, "elastic_grab", "Elastic", Icon::ElasticGrab, BrushKind::ElasticGrab),
            Kind::Draw => (Sculpt, "draw", "Draw", Icon::Draw, BrushKind::Draw),
            Kind::Inflate => (Sculpt, "inflate", "Inflate", Icon::Inflate, BrushKind::Inflate),
            Kind::Layer => (Sculpt, "layer", "Layer", Icon::Layer, BrushKind::Layer),
            Kind::Blob => (Sculpt, "blob", "Blob", Icon::Blob, BrushKind::Blob),
            Kind::Crease => (Sculpt, "crease", "Crease", Icon::Crease, BrushKind::Crease),
            Kind::Pinch => (Sculpt, "pinch", "Pinch", Icon::Pinch, BrushKind::Pinch),
            Kind::Clay => (Sculpt, "clay", "Clay", Icon::Clay, BrushKind::Clay),
            Kind::Flatten => (Sculpt, "flatten", "Flatten", Icon::Flatten, BrushKind::Flatten),
            Kind::Relax => (Sculpt, "relax", "Relax", Icon::RelaxPoints, BrushKind::Relax),
            Kind::SmoothPoints => (Sculpt, "smooth", "Smooth", Icon::Smooth, BrushKind::SmoothPoints),
            Kind::SharpenPoints => (Sculpt, "sharpen", "Sharpen", Icon::Sharpen, BrushKind::SharpenPoints),
            Kind::Erase => (Sculpt, "erase_delta", "Erase", Icon::EraseShape, BrushKind::EraseDelta),
            Kind::SmoothShape => (Sculpt, "smooth_delta", "Smooth shape", Icon::SmoothShape, BrushKind::SmoothDelta),
            Kind::Amplify => (Sculpt, "amplify_delta", "Amplify", Icon::AmplifyShape, BrushKind::AmplifyDelta),
        }
    }

    /// What it works on.
    pub fn task(self) -> Task {
        self.entry().0
    }

    /// Its name in a command.
    pub fn word(self) -> &'static str {
        self.entry().1
    }

    /// The brush of a task a command names.
    pub fn named(task: Task, word: &str) -> Option<Kind> {
        Kind::ALL
            .into_iter()
            .find(|kind| kind.task() == task && kind.word() == word)
    }

    /// Its name on the wheel.
    pub fn label(self) -> &'static str {
        self.entry().2
    }

    /// Its picture.
    pub fn icon(self) -> Icon {
        self.entry().3
    }

    /// What the Smooth button makes of any other of its task.
    fn smooth(self) -> Kind {
        match self.task() {
            Task::Weights => Kind::Smooth,
            Task::Sculpt => Kind::SmoothPoints,
        }
    }

    /// Whether it carries what is under it with the hand.
    pub fn pulls(self) -> bool {
        matches!(self, Kind::Grab | Kind::Elastic)
    }

    /// Whether it is of a shape, and there is none on a mesh itself.
    pub fn of_shape(self) -> bool {
        matches!(self, Kind::Erase | Kind::SmoothShape | Kind::Amplify)
    }

    /// Whether turning it over makes another brush of it.
    fn turns(self) -> bool {
        !matches!(
            self,
            Kind::Set
                | Kind::Scale
                | Kind::Average
                | Kind::Grab
                | Kind::Elastic
                | Kind::Relax
                | Kind::Erase
                | Kind::SmoothShape
        )
    }

    /// The most its value goes to, when it has one.
    pub fn most(self) -> Option<f32> {
        match self {
            Kind::Set => Some(1.0),
            Kind::Scale => Some(2.0),
            _ => None,
        }
    }
}

/// What a stroke begun now would do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Meaning {
    /// The brush.
    pub kind: Kind,
    /// Turned over.
    pub opposite: bool,
}

/// The brush in hand and its settings.
#[derive(Clone, Copy, Debug)]
pub struct Hold {
    /// Which it is.
    pub kind: Kind,
    /// The one before it, which the Smooth button brings back.
    before: Kind,
    /// Its radius, in screen pixels.
    pub size: f32,
    /// 0 to 1, of the brushes that lay something down and of those that
    /// pull, which come all the way with the hand unless told otherwise.
    laying: f32,
    pulling: f32,
    /// What Set goes to and what Scale multiplies by.
    set: f32,
    scale: f32,
    /// The bead's buttons, under a finger and kept on by a tap.
    pub held: [bool; 3],
    /// Kept on by a tap.
    pub kept: [bool; 3],
    /// The keys held with a mouse.
    pub keys: Modifiers,
    /// The key held that picks.
    pub pick: bool,
}

impl Default for Hold {
    fn default() -> Hold {
        Hold {
            kind: Kind::Add,
            before: Kind::Add,
            size: 46.0,
            laying: 0.5,
            pulling: 1.0,
            set: 1.0,
            scale: 0.5,
            held: [false; 3],
            kept: [false; 3],
            keys: Modifiers::default(),
            pick: false,
        }
    }
}

impl Hold {
    /// Takes another brush.
    pub fn take(&mut self, kind: Kind) {
        if kind != self.kind {
            if self.kind.task() != kind.task() {
                self.before = match kind.task() {
                    Task::Weights => Kind::Add,
                    Task::Sculpt => Kind::Grab,
                };
            } else if self.kind != self.kind.smooth() {
                self.before = self.kind;
            }
            self.kind = kind;
        }
        self.kept = [false; 3];
    }

    /// Whether a button is in force.
    pub fn on(&self, slot: Slot) -> bool {
        let n = slot as usize;
        let key = match slot {
            Slot::Smooth => self.keys.shift,
            Slot::Opposite => self.keys.ctrl,
            Slot::Look => self.pick,
        };
        self.held[n] || self.kept[n] || key
    }

    /// What the Smooth button makes of the brush.
    fn other(&self) -> Kind {
        let smooth = self.kind.smooth();
        if self.kind == smooth {
            self.before
        } else {
            smooth
        }
    }

    /// What a stroke begun now would do.
    pub fn meaning(&self) -> Meaning {
        let kind = if self.on(Slot::Smooth) {
            self.other()
        } else {
            self.kind
        };
        Meaning {
            kind,
            opposite: self.on(Slot::Opposite) && kind.turns(),
        }
    }

    /// How strong a brush is.
    pub fn strength(&self, kind: Kind) -> f32 {
        if kind.pulls() {
            self.pulling
        } else {
            self.laying
        }
    }

    /// Has the brush in hand another strength.
    pub fn strengthen(&mut self, strength: f32) {
        let strength = strength.clamp(0.0, 1.0);
        if self.kind.pulls() {
            self.pulling = strength;
        } else {
            self.laying = strength;
        }
    }

    /// The value of a brush that has one.
    pub fn value(&self, kind: Kind) -> f32 {
        match kind {
            Kind::Set => self.set,
            Kind::Scale => self.scale,
            _ => 1.0,
        }
    }

    /// Gives a brush that has one another value.
    pub fn set_value(&mut self, kind: Kind, value: f32) {
        let Some(most) = kind.most() else { return };
        let value = value.clamp(0.0, most);
        match kind {
            Kind::Set => self.set = value,
            _ => self.scale = value,
        }
    }

    /// Another size, kept within what the bead goes through.
    pub fn resize(&mut self, size: f32) {
        self.size = size.clamp(bead::SIZES.0, bead::SIZES.1);
    }

    /// The colour of what it does.
    pub fn tone(&self, meaning: Meaning) -> Tone {
        let evens = |on: bool| if on { Tone::Evens } else { Tone::Adds };
        match (meaning.kind, meaning.opposite) {
            (Kind::Add, false) | (Kind::Subtract, true) | (Kind::Set, _) => Tone::Adds,
            (Kind::Add, true) | (Kind::Subtract, false) => Tone::Takes,
            (Kind::Scale, _) if self.scale < 1.0 => Tone::Takes,
            (Kind::Scale, _) => Tone::Adds,
            (Kind::Sharpen | Kind::SharpenPoints, on) => evens(on),
            (Kind::Smooth | Kind::SmoothPoints, on) => evens(!on),
            (Kind::Average | Kind::Relax | Kind::Flatten | Kind::SmoothShape, _) => Tone::Evens,
            (Kind::Erase, _) => Tone::Takes,
            (_, false) => Tone::Adds,
            (_, true) => Tone::Takes,
        }
    }

    /// The icon on the ring of what a held button makes of the brush.
    pub fn mode(&self) -> Option<Icon> {
        let meaning = self.meaning();
        if meaning.opposite {
            Some(Icon::Flip)
        } else {
            self.on(Slot::Smooth).then(|| meaning.kind.icon())
        }
    }

    /// The bead's state.
    pub fn bead(&self, wait: Wait, refused: bool) -> BeadState<'static> {
        let button = |slot: Slot, icon: Icon, label: &'static str| BeadButton {
            icon,
            label,
            on: self.on(slot),
            kept: self.kept[slot as usize],
        };
        let other = self.other();
        let look = match self.kind.task() {
            Task::Weights => (Icon::Pick, "Pick joint"),
            Task::Sculpt => (Icon::Eye, "Before"),
        };
        BeadState {
            icon: self.kind.icon(),
            size: self.size,
            strength: self.strength(self.kind),
            tone: self.tone(self.meaning()),
            buttons: [
                button(Slot::Smooth, other.icon(), other.label()),
                button(Slot::Opposite, Icon::Flip, "Opposite"),
                button(Slot::Look, look.0, look.1),
            ],
            wait,
            refused,
        }
    }

    /// The engine's brush for a stroke.
    pub fn engine(&self, meaning: Meaning, radius: f64) -> ovrig_types::Brush {
        ovrig_types::Brush {
            distance: BrushDistance::Surface,
            strength: self.strength(meaning.kind),
            hardness: FIRM,
            value: self.value(meaning.kind),
            invert: meaning.opposite,
            // A pull goes with the hand, however lightly it is on.
            pressure_to_strength: if meaning.kind.pulls() { 0.0 } else { 1.0 },
            iterations: match meaning.kind.task() {
                Task::Weights => 1,
                Task::Sculpt => 3,
            },
            ..ovrig_types::Brush::new(meaning.kind.entry().4, radius as f32)
        }
    }
}

/// How hard a stroke presses: the pen from a third to all of it, a finger
/// and a mouse always three quarters.
pub fn pressed(device: PointerDevice, pressure: f32) -> f32 {
    match device {
        PointerDevice::Pen | PointerDevice::Eraser => 0.35 + 0.65 * pressure.clamp(0.0, 1.0),
        _ => 0.75,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_smooth_button_smooths_and_with_smooth_in_hand_brings_the_last_brush_back() {
        let mut hold = Hold::default();
        hold.take(Kind::Set);
        hold.held[Slot::Smooth as usize] = true;
        assert_eq!(hold.meaning().kind, Kind::Smooth);
        hold.take(Kind::Smooth);
        hold.held[Slot::Smooth as usize] = true;
        assert_eq!(hold.meaning().kind, Kind::Set);
    }

    #[test]
    fn each_task_has_its_own_smooth_and_a_pull_its_own_strength() {
        let mut hold = Hold::default();
        hold.take(Kind::Set);
        hold.take(Kind::SmoothPoints);
        hold.held[Slot::Smooth as usize] = true;
        assert_eq!(hold.meaning().kind, Kind::Grab, "no weight brush");
        hold.take(Kind::Clay);
        assert_eq!(hold.meaning().kind, Kind::SmoothPoints);
        hold.strengthen(0.3);
        hold.take(Kind::Grab);
        assert_eq!(hold.strength(hold.kind), 1.0);
        hold.strengthen(0.8);
        assert_eq!(hold.strength(Kind::Elastic), 0.8);
        assert_eq!(hold.strength(Kind::Add), 0.3);
    }

    #[test]
    fn the_opposite_turns_only_a_brush_that_has_one() {
        let mut hold = Hold::default();
        hold.kept[Slot::Opposite as usize] = true;
        assert!(hold.meaning().opposite);
        assert_eq!(hold.tone(hold.meaning()), Tone::Takes);
        hold.take(Kind::Set);
        hold.kept[Slot::Opposite as usize] = true;
        assert!(!hold.meaning().opposite);
    }

    #[test]
    fn a_brush_goes_by_the_names_the_engine_gives_it() {
        for kind in Kind::ALL {
            assert_eq!(Kind::named(kind.task(), kind.word()), Some(kind));
        }
        assert_eq!(Kind::named(Task::Weights, "gradient"), None);
        assert_eq!(Kind::named(Task::Weights, "grab"), None);
    }

    #[test]
    fn a_value_stays_in_the_brushes_range() {
        let mut hold = Hold::default();
        hold.set_value(Kind::Set, 3.0);
        hold.set_value(Kind::Scale, 3.0);
        hold.set_value(Kind::Add, 3.0);
        let values = [Kind::Set, Kind::Scale, Kind::Add].map(|k| hold.value(k));
        assert_eq!(values, [1.0, 2.0, 1.0]);
    }

    #[test]
    fn a_light_pen_still_paints_and_a_finger_has_one_strength() {
        assert_eq!(pressed(PointerDevice::Pen, 0.0), 0.35);
        assert_eq!(pressed(PointerDevice::Pen, 1.0), 1.0);
        assert_eq!(pressed(PointerDevice::Touch, 0.1), 0.75);
    }
}
