//! What a finger and the pencil do, for a tablet with no buttons and no keys.
//!
//! Each [`Setting`] has a few choices, the first of which is what a new user
//! has. They are kept by name, so a list can grow without moving what a user
//! has chosen.

/// A thing the user can set.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Setting {
    /// One finger dragged over nothing.
    Drag,
    /// A tap on something that can be selected.
    Select,
    /// A finger held still.
    Hold,
    /// How long a hold is.
    HoldTime,
    /// Two, three and four fingers tapped together.
    TapTwo,
    /// Three fingers.
    TapThree,
    /// Four fingers.
    TapFour,
    /// A finger on a mesh with a brush in hand.
    Brush,
    /// The pencil held still.
    PencilHold,
}

/// A choice: its name in the file and what the user reads.
pub type Choice = (&'static str, &'static str);

const HOLDS: &[Choice] = &[("menu", "Marking menu"), ("nothing", "Nothing")];

/// What some fingers tapped together can do.
const TAPS: [Choice; 8] = [
    ("undo", "Undo"),
    ("redo", "Redo"),
    ("menu", "Marking menu"),
    ("frame", "Frame selection"),
    ("play", "Play or stop"),
    ("add", "Add to selection"),
    ("touch_pose", "Touch Pose"),
    ("nothing", "Nothing"),
];

impl Setting {
    /// Every setting, in the order they are listed.
    pub const ALL: [Setting; 9] = [
        Setting::Drag,
        Setting::Select,
        Setting::Hold,
        Setting::TapTwo,
        Setting::TapThree,
        Setting::TapFour,
        Setting::Brush,
        Setting::PencilHold,
        Setting::HoldTime,
    ];

    /// Its name in the file and in commands.
    pub fn id(self) -> &'static str {
        match self {
            Setting::Drag => "drag",
            Setting::Select => "select",
            Setting::Hold => "hold",
            Setting::HoldTime => "hold_time",
            Setting::TapTwo => "tap_two",
            Setting::TapThree => "tap_three",
            Setting::TapFour => "tap_four",
            Setting::Brush => "brush",
            Setting::PencilHold => "pencil_hold",
        }
    }

    /// What the user reads.
    pub fn label(self) -> &'static str {
        match self {
            Setting::Drag => "Drag with one finger",
            Setting::Select => "Tap a control",
            Setting::Hold => "Hold a finger still",
            Setting::HoldTime => "How long a hold is",
            Setting::TapTwo => "Tap with two fingers",
            Setting::TapThree => "Tap with three fingers",
            Setting::TapFour => "Tap with four fingers",
            Setting::Brush => "Finger on a mesh with a brush",
            Setting::PencilHold => "Hold the pencil still",
        }
    }

    /// What it can be set to.
    pub fn choices(self) -> &'static [Choice] {
        match self {
            Setting::Drag => &[("box", "Box select"), ("orbit", "Turn the camera")],
            Setting::Select => &[("only", "Selects only it"), ("add", "Adds or removes it")],
            Setting::Hold | Setting::PencilHold => HOLDS,
            Setting::HoldTime => &[("normal", "Normal"), ("short", "Short"), ("long", "Long")],
            Setting::TapTwo | Setting::TapThree | Setting::TapFour => &TAPS,
            Setting::Brush => &[
                ("until_pencil", "Paints until a pencil is used"),
                ("paints", "Always paints"),
                ("camera", "Turns the camera"),
            ],
        }
    }

    /// What a new user has.
    fn at_first(self) -> &'static str {
        match self {
            Setting::TapThree => "redo",
            Setting::TapFour => "nothing",
            other => other.choices()[0].0,
        }
    }
}

/// What every [`Setting`] is set to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TouchSettings([&'static str; Setting::ALL.len()]);

impl Default for TouchSettings {
    fn default() -> TouchSettings {
        TouchSettings(Setting::ALL.map(Setting::at_first))
    }
}

impl TouchSettings {
    fn at(setting: Setting) -> usize {
        let at = Setting::ALL.iter().position(|s| *s == setting);
        at.expect("every setting is listed")
    }

    /// The name of the choice in force.
    pub fn get(&self, setting: Setting) -> &'static str {
        self.0[Self::at(setting)]
    }

    /// What the user reads for it.
    pub fn label(&self, setting: Setting) -> &'static str {
        let now = self.get(setting);
        let choice = setting.choices().iter().find(|(id, _)| *id == now);
        choice.map_or("", |(_, label)| label)
    }

    /// Sets one by the names of the setting and the choice. Returns false,
    /// and changes nothing, for names there are none of.
    pub fn set(&mut self, setting: &str, choice: &str) -> bool {
        let Some(at) = Setting::ALL.iter().position(|s| s.id() == setting) else {
            return false;
        };
        let choices = Setting::ALL[at].choices();
        let Some((id, _)) = choices.iter().find(|(id, _)| *id == choice) else {
            return false;
        };
        self.0[at] = id;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_go_by_name_and_every_choice_can_be_had() {
        let mut touch = TouchSettings::default();
        assert_eq!(touch.get(Setting::TapTwo), "undo");
        assert_eq!(touch.get(Setting::TapThree), "redo");
        for setting in Setting::ALL {
            for (id, label) in setting.choices() {
                assert!(touch.set(setting.id(), id));
                assert_eq!((touch.get(setting), touch.label(setting)), (*id, *label));
            }
        }
        let before = touch;
        assert!(!touch.set("tap_two", "fly") && !touch.set("nose", "undo"));
        assert_eq!(touch, before);
    }
}
