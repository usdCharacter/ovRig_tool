//! The brush in hand: which it is, how big and how strong, and what a
//! held button or key makes of it.

use ovrig_overlay::icons::Icon;
use ovrig_overlay::studio::{bead, BeadButton, BeadState, Slot, Tone, Wait};
use ovrig_types::{BrushDistance, BrushKind, Modifiers, PointerDevice};

/// The part of the radius that feels all of the brush.
pub const FIRM: f32 = 0.35;

/// The weight brushes, by what a hand calls them.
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
}

impl Kind {
    /// All of them.
    pub const ALL: [Kind; 7] = [
        Kind::Add,
        Kind::Subtract,
        Kind::Set,
        Kind::Scale,
        Kind::Smooth,
        Kind::Sharpen,
        Kind::Average,
    ];

    /// Its name in a command: the engine's own.
    pub fn word(self) -> &'static str {
        match self {
            Kind::Add => "add",
            Kind::Subtract => "subtract",
            Kind::Set => "replace",
            Kind::Scale => "scale",
            Kind::Smooth => "smooth",
            Kind::Sharpen => "sharpen",
            Kind::Average => "average",
        }
    }

    /// The brush a command names.
    pub fn named(word: &str) -> Option<Kind> {
        Kind::ALL.into_iter().find(|kind| kind.word() == word)
    }

    /// Its name on the wheel.
    pub fn label(self) -> &'static str {
        match self {
            Kind::Add => "Add",
            Kind::Subtract => "Subtract",
            Kind::Set => "Set",
            Kind::Scale => "Scale",
            Kind::Smooth => "Smooth",
            Kind::Sharpen => "Sharpen",
            Kind::Average => "Average",
        }
    }

    /// Its picture.
    pub fn icon(self) -> Icon {
        match self {
            Kind::Add => Icon::WeightAdd,
            Kind::Subtract => Icon::WeightTake,
            Kind::Set => Icon::WeightSet,
            Kind::Scale => Icon::WeightScale,
            Kind::Smooth => Icon::Smooth,
            Kind::Sharpen => Icon::Sharpen,
            Kind::Average => Icon::WeightAverage,
        }
    }

    fn engine(self) -> BrushKind {
        match self {
            Kind::Add => BrushKind::Add,
            Kind::Subtract => BrushKind::Subtract,
            Kind::Set => BrushKind::Replace,
            Kind::Scale => BrushKind::Scale,
            Kind::Smooth => BrushKind::Smooth,
            Kind::Sharpen => BrushKind::Sharpen,
            Kind::Average => BrushKind::Average,
        }
    }

    /// Whether turning it over makes another brush of it.
    fn turns(self) -> bool {
        matches!(
            self,
            Kind::Add | Kind::Subtract | Kind::Smooth | Kind::Sharpen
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
    /// 0 to 1.
    pub strength: f32,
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
            strength: 0.5,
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
            if self.kind != Kind::Smooth {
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
        if self.kind == Kind::Smooth {
            self.before
        } else {
            Kind::Smooth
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
        match (meaning.kind, meaning.opposite) {
            (Kind::Add, false) | (Kind::Subtract, true) | (Kind::Set, _) => Tone::Adds,
            (Kind::Add, true) | (Kind::Subtract, false) => Tone::Takes,
            (Kind::Scale, _) if self.scale < 1.0 => Tone::Takes,
            (Kind::Scale, _) => Tone::Adds,
            (Kind::Sharpen, false) | (Kind::Smooth, true) => Tone::Adds,
            (Kind::Smooth, false) | (Kind::Sharpen, true) | (Kind::Average, _) => Tone::Evens,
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
        BeadState {
            icon: self.kind.icon(),
            size: self.size,
            strength: self.strength,
            tone: self.tone(self.meaning()),
            buttons: [
                button(Slot::Smooth, other.icon(), other.label()),
                button(Slot::Opposite, Icon::Flip, "Opposite"),
                button(Slot::Look, Icon::Pick, "Pick joint"),
            ],
            wait,
            refused,
        }
    }

    /// The engine's brush for a stroke.
    pub fn engine(&self, meaning: Meaning, radius: f64) -> ovrig_types::Brush {
        ovrig_types::Brush {
            distance: BrushDistance::Surface,
            strength: self.strength,
            hardness: FIRM,
            value: self.value(meaning.kind),
            invert: meaning.opposite,
            pressure_to_strength: 1.0,
            ..ovrig_types::Brush::new(meaning.kind.engine(), radius as f32)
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
            assert_eq!(Kind::named(kind.word()), Some(kind));
        }
        assert_eq!(Kind::named("gradient"), None);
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
