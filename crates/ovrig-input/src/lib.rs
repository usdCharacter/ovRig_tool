//! Device-independent input.
//!
//! The shell turns platform events into [`PointerSample`]s; the
//! [`GestureRecognizer`] turns samples into [`Gesture`]s. Tools and overlays
//! only ever see gestures, so one tool works with pen, touch and mouse alike.
//! Pen and touch are first-class: pressure, tilt and contact size ride along
//! on every stroke, and the marking menu opens from a barrel button, a long
//! press or the right mouse button.

use ovrig_types::{Buttons, Modifiers, PointerDevice, PointerPhase, PointerSample, Vec2};
use std::collections::BTreeMap;

/// Tunables for the recognizer, in pixels and seconds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GestureConfig {
    /// Movement under this is still a tap.
    pub tap_slop: f32,
    /// A pen or finger held down longer than this is no tap. A mouse button
    /// has no long press to tell a click from, so a click takes as long as
    /// the hand does.
    pub tap_time: f64,
    /// A still contact held this long opens the marking menu.
    pub long_press_time: f64,
    /// Touch slop is larger: fingers wobble more than pen tips.
    pub touch_slop_scale: f32,
}

impl Default for GestureConfig {
    fn default() -> GestureConfig {
        GestureConfig {
            tap_slop: 6.0,
            tap_time: 0.3,
            long_press_time: 0.45,
            touch_slop_scale: 2.0,
        }
    }
}

/// One point of a stroke, with the pen and touch data tools use.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StrokePoint {
    /// Viewport pixels.
    pub position: Vec2,
    /// 0..1.
    pub pressure: f32,
    /// Pen tilt in degrees, x and y.
    pub tilt: Vec2,
    /// Touch contact diameter in pixels.
    pub contact_size: f32,
    /// Seconds.
    pub time: f64,
}

impl StrokePoint {
    fn from_sample(sample: &PointerSample) -> StrokePoint {
        StrokePoint {
            position: sample.position,
            pressure: sample.pressure,
            tilt: sample.tilt,
            contact_size: sample.contact_size,
            time: sample.time,
        }
    }
}

/// What the user did.
#[derive(Clone, Debug, PartialEq)]
pub enum Gesture {
    /// The pointer moved without contact (pen hover, mouse move).
    Hover {
        /// Device.
        device: PointerDevice,
        /// Where.
        position: Vec2,
    },
    /// A short contact that barely moved.
    Tap {
        /// Device.
        device: PointerDevice,
        /// Where.
        position: Vec2,
        /// Held modifiers.
        modifiers: Modifiers,
    },
    /// A stroke began (tip, finger or left button moved past the slop).
    DragBegin {
        /// Device.
        device: PointerDevice,
        /// Where the contact first landed.
        point: StrokePoint,
        /// Held modifiers.
        modifiers: Modifiers,
        /// Held buttons: mouse buttons, or the pen tip and barrel.
        buttons: Buttons,
    },
    /// The stroke moved.
    Drag {
        /// Device.
        device: PointerDevice,
        /// The newest point.
        point: StrokePoint,
    },
    /// The stroke ended.
    DragEnd {
        /// Device.
        device: PointerDevice,
        /// The last point.
        point: StrokePoint,
    },
    /// Open the marking menu here: pen barrel, long press, right button.
    MenuOpen {
        /// Device.
        device: PointerDevice,
        /// Where.
        position: Vec2,
    },
    /// The pointer moved while the menu was held open.
    MenuTrack {
        /// Where.
        position: Vec2,
    },
    /// The menu gesture ended here; the menu picks the item under it.
    MenuRelease {
        /// Where.
        position: Vec2,
    },
    /// Two fingers moved: pan by `pan`, scale by `scale`, rotate by `rotate`
    /// radians, about `center`.
    Navigate {
        /// Centroid.
        center: Vec2,
        /// Centroid motion in pixels.
        pan: Vec2,
        /// Pinch ratio this step.
        scale: f32,
        /// Twist this step, radians.
        rotate: f32,
    },
    /// Several fingers tapped together: two is undo, three is redo.
    MultiTap {
        /// Finger count.
        fingers: u32,
    },
    /// The wheel turned, or two fingers slid on a trackpad, with the
    /// pointer here. The recognizer never makes one: the shell's wheel
    /// events become it, for whatever is under the pointer to scroll.
    Scroll {
        /// Where the pointer is.
        position: Vec2,
        /// Wheel lines; positive is the wheel turned away from the user.
        lines: f32,
    },
    /// The platform cancelled input; drop any stroke in progress.
    Cancel,
}

#[derive(Clone, Copy, Debug)]
struct Contact {
    device: PointerDevice,
    down: StrokePoint,
    last: StrokePoint,
    modifiers: Modifiers,
    buttons: Buttons,
    dragging: bool,
    menu: bool,
    /// The last frame that saw it still down.
    seen: f64,
}

/// Turns pointer samples into gestures. Feed every sample in order and call
/// [`GestureRecognizer::tick`] once per frame for long presses.
#[derive(Debug, Default)]
pub struct GestureRecognizer {
    config: GestureConfig,
    contacts: BTreeMap<(u8, u32), Contact>,
    max_touch_fingers: u32,
    touch_moved: bool,
}

fn key(sample: &PointerSample) -> (u8, u32) {
    (sample.device as u8, sample.contact)
}

impl GestureRecognizer {
    /// A recognizer with the given tunables.
    pub fn new(config: GestureConfig) -> GestureRecognizer {
        GestureRecognizer {
            config,
            ..GestureRecognizer::default()
        }
    }

    fn slop(&self, device: PointerDevice) -> f32 {
        if device == PointerDevice::Touch {
            self.config.tap_slop * self.config.touch_slop_scale
        } else {
            self.config.tap_slop
        }
    }

    fn touches(&self) -> Vec<Contact> {
        self.contacts
            .values()
            .filter(|c| c.device == PointerDevice::Touch)
            .copied()
            .collect()
    }

    /// Feeds one sample.
    pub fn feed(&mut self, sample: &PointerSample) -> Vec<Gesture> {
        let mut out = Vec::new();
        let point = StrokePoint::from_sample(sample);
        match sample.phase {
            PointerPhase::Hover => {
                out.push(Gesture::Hover {
                    device: sample.device,
                    position: sample.position,
                });
            }
            // The right button on top of the one that drags calls the drag
            // off, and opens no menu.
            PointerPhase::Down
                if sample.buttons.secondary
                    && (sample.buttons.primary || sample.buttons.tertiary)
                    && self.contacts.contains_key(&key(sample)) =>
            {
                out.extend(self.abandon());
            }
            PointerPhase::Down => {
                // Alt with the right button is a dolly, as in Maya; without
                // Alt the right button (or pen barrel) opens the menu.
                let menu = sample.buttons.secondary
                    && sample.device != PointerDevice::Touch
                    && !(sample.device == PointerDevice::Mouse && sample.modifiers.alt);
                self.contacts.insert(
                    key(sample),
                    Contact {
                        device: sample.device,
                        down: point,
                        last: point,
                        modifiers: sample.modifiers,
                        buttons: sample.buttons,
                        dragging: false,
                        menu,
                        seen: point.time,
                    },
                );
                if sample.device == PointerDevice::Touch {
                    let fingers = self.touches().len() as u32;
                    if fingers == 1 {
                        self.max_touch_fingers = 1;
                        self.touch_moved = false;
                    }
                    self.max_touch_fingers = self.max_touch_fingers.max(fingers);
                }
                if menu {
                    out.push(Gesture::MenuOpen {
                        device: sample.device,
                        position: sample.position,
                    });
                }
            }
            PointerPhase::Move => out.extend(self.on_move(sample, point)),
            PointerPhase::Up => out.extend(self.on_up(sample, point)),
            PointerPhase::Cancel => {
                self.contacts.clear();
                self.max_touch_fingers = 0;
                out.push(Gesture::Cancel);
            }
        }
        out
    }

    /// Gives up the drag in progress, as Escape, the right button or a
    /// change of workspace does: the samples left of it, its release too, are nothing more.
    /// `None` when nothing is being dragged.
    pub fn abandon(&mut self) -> Option<Gesture> {
        if !self.contacts.values().any(|c| c.dragging && !c.menu) {
            return None;
        }
        self.contacts.clear();
        self.max_touch_fingers = 0;
        Some(Gesture::Cancel)
    }

    fn on_move(&mut self, sample: &PointerSample, point: StrokePoint) -> Vec<Gesture> {
        let mut out = Vec::new();
        let touches_before = self.touches();
        if sample.device == PointerDevice::Touch && touches_before.len() >= 2 {
            // Two-finger navigation from the first two contacts.
            let (a, b) = (touches_before[0], touches_before[1]);
            let before_center = midpoint(a.last.position, b.last.position);
            let before_span = b.last.position - a.last.position;
            if let Some(contact) = self.contacts.get_mut(&key(sample)) {
                contact.last = point;
            }
            let after = self.touches();
            let (a2, b2) = (after[0], after[1]);
            let center = midpoint(a2.last.position, b2.last.position);
            let span = b2.last.position - a2.last.position;
            let scale = if before_span.length() > 0.0 {
                span.length() / before_span.length()
            } else {
                1.0
            };
            let rotate = span.y.atan2(span.x) - before_span.y.atan2(before_span.x);
            self.touch_moved = true;
            out.push(Gesture::Navigate {
                center,
                pan: center - before_center,
                scale,
                rotate,
            });
            return out;
        }
        let slop = self.slop(sample.device);
        let Some(contact) = self.contacts.get_mut(&key(sample)) else {
            return out;
        };
        contact.last = point;
        if contact.menu {
            out.push(Gesture::MenuTrack {
                position: point.position,
            });
            return out;
        }
        if !contact.dragging && point.position.distance(contact.down.position) > slop {
            contact.dragging = true;
            if contact.device == PointerDevice::Touch {
                self.touch_moved = true;
            }
            out.push(Gesture::DragBegin {
                device: contact.device,
                point: contact.down,
                modifiers: contact.modifiers,
                buttons: contact.buttons,
            });
        }
        if contact.dragging {
            out.push(Gesture::Drag {
                device: contact.device,
                point,
            });
        }
        out
    }

    /// Whether a contact let go of without a stroke was a tap. A sample is
    /// stamped as it is read, so after a frame that stalled the release of a
    /// quick tap reads late: how long the contact was down goes by the frames
    /// that saw it down. Alt with the mouse waits for the menu as a pen does.
    fn is_tap(&self, contact: &Contact) -> bool {
        let click = contact.device == PointerDevice::Mouse && !contact.modifiers.alt;
        click || contact.seen - contact.down.time <= self.config.tap_time
    }

    fn on_up(&mut self, sample: &PointerSample, point: StrokePoint) -> Vec<Gesture> {
        let mut out = Vec::new();
        let Some(contact) = self.contacts.remove(&key(sample)) else {
            return out;
        };
        let was_multi = sample.device == PointerDevice::Touch && self.max_touch_fingers >= 2;
        if was_multi {
            if self.touches().is_empty() {
                if !self.touch_moved {
                    out.push(Gesture::MultiTap {
                        fingers: self.max_touch_fingers,
                    });
                }
                self.max_touch_fingers = 0;
            }
            return out;
        }
        if contact.menu {
            out.push(Gesture::MenuRelease {
                position: point.position,
            });
        } else if contact.dragging {
            out.push(Gesture::DragEnd {
                device: contact.device,
                point,
            });
        } else if self.is_tap(&contact) {
            out.push(Gesture::Tap {
                device: contact.device,
                position: point.position,
                modifiers: contact.modifiers,
            });
        }
        out
    }

    /// Call once per frame: a still, held contact past the long-press time
    /// opens the marking menu.
    pub fn tick(&mut self, now: f64) -> Vec<Gesture> {
        let mut out = Vec::new();
        let single_touch = self.touches().len() <= 1;
        for contact in self.contacts.values_mut() {
            contact.seen = contact.seen.max(now);
            let eligible = contact.device != PointerDevice::Mouse || contact.modifiers.alt;
            if eligible
                && single_touch
                && !contact.menu
                && !contact.dragging
                && now - contact.down.time >= self.config.long_press_time
            {
                contact.menu = true;
                out.push(Gesture::MenuOpen {
                    device: contact.device,
                    position: contact.last.position,
                });
            }
        }
        out
    }
}

fn midpoint(a: Vec2, b: Vec2) -> Vec2 {
    Vec2::new((a.x + b.x) * 0.5, (a.y + b.y) * 0.5)
}

/// An edit to the text field a tool has focused. While a field is focused
/// the shell sends the keyboard here instead of to the hotkeys, and an
/// input method's committed text (an on-screen keyboard, a pen's
/// handwriting panel) arrives as [`TextInput::Insert`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TextInput {
    /// Text typed or committed at the cursor.
    Insert(String),
    /// Remove the character before the cursor.
    Backspace,
    /// Remove the character after the cursor.
    Delete,
    /// Move the cursor one character back.
    Left,
    /// Move the cursor one character on.
    Right,
    /// Move the cursor to the start.
    Home,
    /// Move the cursor to the end.
    End,
    /// Accept the text (Enter).
    Submit,
    /// Leave the field without accepting (Escape).
    Cancel,
    /// Take the next suggestion, or go on to the next field (Tab).
    Complete,
    /// Go back to the field before (Shift+Tab).
    Previous,
    /// Select the whole text, for the next edit to replace (Ctrl+A).
    SelectAll,
}

impl TextInput {
    /// The edit a named key makes, by the names [`KeyChord`] uses.
    pub fn from_key(key: &str) -> Option<TextInput> {
        Some(match key {
            "backspace" => TextInput::Backspace,
            "delete" => TextInput::Delete,
            "left" => TextInput::Left,
            "right" => TextInput::Right,
            "home" => TextInput::Home,
            "end" => TextInput::End,
            "enter" => TextInput::Submit,
            "escape" => TextInput::Cancel,
            "tab" => TextInput::Complete,
            _ => return None,
        })
    }
}

/// Named actions a hotkey or gesture can run. Tools register more by name.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Action {
    /// Undo one step.
    Undo,
    /// Redo one step.
    Redo,
    /// Start or stop playback.
    TogglePlay,
    /// Key the selection at the current time.
    SetKey,
    /// Step the current time by whole frames (negative steps back).
    Step(i32),
    /// Jump to the playback range's first frame.
    FirstFrame,
    /// Jump to the playback range's last frame.
    LastFrame,
    /// Jump to the selection's next key.
    NextKey,
    /// Jump to the selection's previous key.
    PrevKey,
    /// Frame the selection.
    FrameSelection,
    /// Step to the next workspace.
    WorkspaceRing,
    /// Step to the workspace before this one.
    WorkspaceBack,
    /// Open the marking menu at the pointer.
    MarkingMenu,
    /// A tool's own action, by id.
    Tool(String),
    /// The first of these tool actions that a tool takes: a key that means
    /// one thing in an open editor and another in the viewport.
    Tools(Vec<String>),
    /// In force for as long as the key is down.
    Hold(Hold),
}

/// What a held key turns on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Hold {
    /// Drags snap to steps.
    StepSnap,
    /// Moves snap to the world grid.
    GridSnap,
}

/// A key with modifiers, as the shell reports it.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct KeyChord {
    /// Key name ("z", "space", "f").
    pub key: String,
    /// Shift held.
    pub shift: bool,
    /// Ctrl (Command on macOS) held.
    pub ctrl: bool,
    /// Alt held.
    pub alt: bool,
}

impl KeyChord {
    /// A chord with no modifiers.
    pub fn plain(key: &str) -> KeyChord {
        KeyChord {
            key: key.to_string(),
            shift: false,
            ctrl: false,
            alt: false,
        }
    }

    /// The same key with Ctrl.
    pub fn ctrl(key: &str) -> KeyChord {
        KeyChord {
            ctrl: true,
            ..KeyChord::plain(key)
        }
    }
}

/// What a key does in the node graph, over what it does everywhere else, as
/// in UsdNoodles: Tab makes a node, L lays the graph out, `[` and `]` walk
/// along the wires.
pub fn graph_key(chord: &KeyChord) -> Option<Action> {
    let command = match chord.key.as_str() {
        "tab" => "noodles.create",
        "l" => "noodles.layout",
        "[" => "noodles.back",
        "]" => "noodles.ahead",
        _ => return None,
    };
    (*chord == KeyChord::plain(&chord.key)).then(|| Action::Tool(command.into()))
}

/// Hotkeys and multi-finger taps to actions. The bindings are the ones
/// below: there is no way yet to change them in the app
/// ([`InputMap::bind`] is what one would use).
#[derive(Clone, Debug)]
pub struct InputMap {
    keys: BTreeMap<KeyChord, Action>,
}

impl Default for InputMap {
    fn default() -> InputMap {
        let mut keys = BTreeMap::new();
        keys.insert(KeyChord::ctrl("z"), Action::Undo);
        keys.insert(
            KeyChord {
                shift: true,
                ..KeyChord::ctrl("z")
            },
            Action::Redo,
        );
        // Shift+Z and Ctrl+Y redo too, as in the usdview plugin.
        keys.insert(
            KeyChord {
                shift: true,
                ..KeyChord::plain("z")
            },
            Action::Redo,
        );
        keys.insert(KeyChord::ctrl("y"), Action::Redo);
        keys.insert(KeyChord::plain("space"), Action::TogglePlay);
        keys.insert(KeyChord::plain("s"), Action::SetKey);
        // Frame stepping and key jumps, as in Maya and usdview.
        keys.insert(KeyChord::plain("right"), Action::Step(1));
        keys.insert(KeyChord::plain("left"), Action::Step(-1));
        keys.insert(KeyChord::plain("home"), Action::FirstFrame);
        keys.insert(KeyChord::plain("end"), Action::LastFrame);
        keys.insert(KeyChord::plain("."), Action::NextKey);
        keys.insert(KeyChord::plain(","), Action::PrevKey);
        keys.insert(KeyChord::plain("f"), Action::FrameSelection);
        keys.insert(KeyChord::plain("tab"), Action::WorkspaceRing);
        // Tab makes a node in the node graph, so Shift+Tab and Ctrl+Tab step
        // the ring from every workspace.
        keys.insert(KeyChord::ctrl("tab"), Action::WorkspaceRing);
        keys.insert(
            KeyChord {
                shift: true,
                ..KeyChord::plain("tab")
            },
            Action::WorkspaceBack,
        );
        keys.insert(
            KeyChord {
                shift: true,
                ..KeyChord::ctrl("tab")
            },
            Action::WorkspaceBack,
        );
        // The File tool's, where no focused editor takes them first.
        keys.insert(KeyChord::ctrl("s"), Action::Tool("file.save".into()));
        keys.insert(KeyChord::ctrl("o"), Action::Tool("file.open".into()));
        keys.insert(
            KeyChord {
                shift: true,
                ..KeyChord::ctrl("s")
            },
            Action::Tool("file.save_as".into()),
        );
        // P shows or hides the picker, as the usdview plugin's shortcut did.
        keys.insert(KeyChord::plain("p"), Action::Tool("picker.toggle".into()));
        // Every control, the ones that are not selected, and none, as in the
        // plugin's picker.
        keys.insert(
            KeyChord::ctrl("a"),
            Action::Tool("picker.select_all".into()),
        );
        keys.insert(
            KeyChord::ctrl("i"),
            Action::Tool("picker.select_invert".into()),
        );
        keys.insert(
            KeyChord {
                shift: true,
                ..KeyChord::ctrl("a")
            },
            Action::Tool("picker.select_none".into()),
        );
        // The gizmo's keys, the usdview plugin's: select, move, rotate,
        // scale, L between world and local axes, Escape to cancel a drag,
        // +/- for handle size and Shift+P to cycle the group pivot. J held
        // snaps a drag to steps and X held snaps a move to the world grid.
        for (key, command) in [
            ("q", "gizmo.select"),
            ("w", "gizmo.translate"),
            ("e", "gizmo.rotate"),
            ("r", "gizmo.scale"),
            ("l", "gizmo.space"),
            ("escape", "gizmo.cancel"),
            ("=", "gizmo.bigger"),
            ("+", "gizmo.bigger"),
            ("-", "gizmo.smaller"),
        ] {
            keys.insert(KeyChord::plain(key), Action::Tool(command.into()));
        }
        // A keyboard's + is Shift and =, which arrives either way.
        for key in ["+", "="] {
            keys.insert(
                KeyChord {
                    shift: true,
                    ..KeyChord::plain(key)
                },
                Action::Tool("gizmo.bigger".into()),
            );
        }
        keys.insert(KeyChord::plain("j"), Action::Hold(Hold::StepSnap));
        keys.insert(KeyChord::plain("x"), Action::Hold(Hold::GridSnap));
        keys.insert(
            KeyChord {
                shift: true,
                ..KeyChord::plain("p")
            },
            Action::Tool("gizmo.pivot".into()),
        );
        // Shift+V shows or hides the view cube.
        keys.insert(
            KeyChord {
                shift: true,
                ..KeyChord::plain("v")
            },
            Action::Tool("view.cube".into()),
        );
        // As Maya grows and shrinks a selection, > and <: the points taken
        // on the weights panel first, then the subsets panel's. A keyboard
        // sends them as Shift with . and , or as themselves.
        for (keys_of, command) in [([".", ">"], "grow"), ([",", "<"], "shrink")] {
            let action = Action::Tools(vec![
                format!("weights.{command}"),
                format!("subsets.{command}"),
            ]);
            for key in keys_of {
                let chord = KeyChord {
                    shift: true,
                    ..KeyChord::plain(key)
                };
                keys.insert(chord, action.clone());
            }
            keys.insert(KeyChord::plain(keys_of[1]), action);
        }
        // The graph editor's: G opens and closes it; while it is open, A
        // frames every curve, I keys them at the current frame and Delete
        // removes the selected keys (F frames them through FrameSelection).
        for (key, command) in [
            ("g", "graph_editor.toggle"),
            ("a", "graph_editor.frame_all"),
            ("i", "graph_editor.insert"),
        ] {
            keys.insert(KeyChord::plain(key), Action::Tool(command.into()));
        }
        // With no editor to take them, the selected controls' keys go: those
        // of the timeline's selected span, or at the current frame.
        for key in ["delete", "backspace"] {
            keys.insert(
                KeyChord::plain(key),
                Action::Tools(vec![
                    "graph_editor.delete".into(),
                    "timeline.delete_keys".into(),
                ]),
            );
        }
        // Tangents, as on the usdview plugin's motion trails: 1 to 5 make
        // them auto, spline, linear, flat or stepped and B breaks or
        // unifies them, on the graph editor's selected keys while it is
        // open and else on the trail knot's key. T steps the graph editor's
        // to the next type; on a trail it breaks too, as the plugin's did.
        // With the pointer over a tab of the picker 1 to 9 show its panels
        // instead.
        for (key, command) in [
            ("1", "tangent.auto"),
            ("2", "tangent.spline"),
            ("3", "tangent.linear"),
            ("4", "tangent.flat"),
            ("5", "tangent.step"),
            ("b", "break_toggle"),
        ] {
            let mut commands = vec![
                format!("graph_editor.{command}"),
                format!("onion_skin.{command}"),
            ];
            if key != "b" {
                commands.insert(0, format!("picker.panel.{key}"));
            }
            keys.insert(KeyChord::plain(key), Action::Tools(commands));
        }
        for key in ["6", "7", "8", "9"] {
            let command = format!("picker.panel.{key}");
            keys.insert(KeyChord::plain(key), Action::Tool(command));
        }
        keys.insert(
            KeyChord::plain("t"),
            Action::Tools(vec![
                "graph_editor.tangent_cycle".into(),
                "onion_skin.break_toggle".into(),
            ]),
        );
        InputMap { keys }
    }
}

impl InputMap {
    /// The action bound to a chord.
    pub fn action_for_key(&self, chord: &KeyChord) -> Option<&Action> {
        self.keys.get(chord)
    }

    /// Binds a chord, replacing any earlier binding.
    pub fn bind(&mut self, chord: KeyChord, action: Action) {
        self.keys.insert(chord, action);
    }

    /// The action for a gesture that is a command by itself.
    pub fn action_for_gesture(&self, gesture: &Gesture) -> Option<Action> {
        match gesture {
            Gesture::MultiTap { fingers: 2 } => Some(Action::Undo),
            Gesture::MultiTap { fingers: 3 } => Some(Action::Redo),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ovrig_types::PointerSample as S;

    #[test]
    fn the_node_graph_has_its_own_plain_keys() {
        let graph = |chord: KeyChord| graph_key(&chord);
        let tool = |command: &str| Some(Action::Tool(command.into()));
        assert_eq!(graph(KeyChord::plain("tab")), tool("noodles.create"));
        assert_eq!(graph(KeyChord::plain("l")), tool("noodles.layout"));
        assert_eq!(graph(KeyChord::plain("[")), tool("noodles.back"));
        assert_eq!(graph(KeyChord::plain("]")), tool("noodles.ahead"));
        // Ctrl+Tab still goes round the workspaces, and other keys are not
        // the graph's.
        assert_eq!(graph(KeyChord::ctrl("tab")), None);
        assert_eq!(graph(KeyChord::plain("a")), None);
    }

    fn sample(
        device: PointerDevice,
        phase: PointerPhase,
        contact: u32,
        time: f64,
        x: f32,
        y: f32,
    ) -> S {
        S::new(device, phase, contact, time, x, y)
    }

    #[test]
    fn pen_tap_and_stroke() {
        let mut rec = GestureRecognizer::default();
        rec.feed(&sample(
            PointerDevice::Pen,
            PointerPhase::Down,
            1,
            0.0,
            10.0,
            10.0,
        ));
        let up = rec.feed(&sample(
            PointerDevice::Pen,
            PointerPhase::Up,
            1,
            0.1,
            11.0,
            10.0,
        ));
        assert!(matches!(
            up[0],
            Gesture::Tap {
                device: PointerDevice::Pen,
                ..
            }
        ));

        rec.feed(&sample(
            PointerDevice::Pen,
            PointerPhase::Down,
            1,
            1.0,
            10.0,
            10.0,
        ));
        let mut moved = sample(PointerDevice::Pen, PointerPhase::Move, 1, 1.05, 40.0, 10.0);
        moved.pressure = 0.4;
        let drag = rec.feed(&moved);
        assert!(matches!(drag[0], Gesture::DragBegin { .. }));
        match &drag[1] {
            Gesture::Drag { point, .. } => assert_eq!(point.pressure, 0.4),
            other => panic!("expected a drag, got {other:?}"),
        }
        let end = rec.feed(&sample(
            PointerDevice::Pen,
            PointerPhase::Up,
            1,
            1.1,
            40.0,
            10.0,
        ));
        assert!(matches!(end[0], Gesture::DragEnd { .. }));
    }

    #[test]
    fn a_slow_click_of_the_mouse_is_still_a_click() {
        let press = |device, alt| {
            let mut rec = GestureRecognizer::default();
            let mut down = sample(device, PointerPhase::Down, 0, 0.0, 10.0, 10.0);
            down.modifiers.alt = alt;
            rec.feed(&down);
            for tick in 1..=40 {
                assert!(rec.tick(tick as f64 * 0.01).is_empty());
            }
            rec.feed(&sample(device, PointerPhase::Up, 0, 0.41, 11.0, 10.0))
        };
        let slow = press(PointerDevice::Mouse, false);
        assert!(matches!(slow[..], [Gesture::Tap { .. }]));
        // A pen or finger held that long is on its way to the menu.
        assert!(press(PointerDevice::Pen, false).is_empty());
        assert!(press(PointerDevice::Touch, false).is_empty());
        assert!(press(PointerDevice::Mouse, true).is_empty());

        // However long the button is down, it opens no menu.
        let mut rec = GestureRecognizer::default();
        let mouse = PointerDevice::Mouse;
        rec.feed(&sample(mouse, PointerPhase::Down, 0, 0.0, 10.0, 10.0));
        assert!(rec.tick(5.0).is_empty());
        let up = rec.feed(&sample(mouse, PointerPhase::Up, 0, 5.1, 10.0, 10.0));
        assert!(matches!(up[..], [Gesture::Tap { .. }]));
    }

    #[test]
    fn a_quick_tap_is_a_tap_after_a_frame_that_stalled() {
        // The release is read, and stamped, when the frame is through.
        for device in [
            PointerDevice::Pen,
            PointerDevice::Touch,
            PointerDevice::Mouse,
        ] {
            let mut rec = GestureRecognizer::default();
            rec.feed(&sample(device, PointerPhase::Down, 0, 0.0, 10.0, 10.0));
            assert!(rec.tick(0.02).is_empty());
            let up = rec.feed(&sample(device, PointerPhase::Up, 0, 0.8, 10.0, 10.0));
            assert!(matches!(up[..], [Gesture::Tap { .. }]), "{device:?}");
        }
    }

    #[test]
    fn an_abandoned_drag_ends_there() {
        let mut rec = GestureRecognizer::default();
        let mut feed = |phase, x| {
            let mut s = sample(PointerDevice::Mouse, phase, 0, 0.0, x, 0.0);
            s.buttons.primary = true;
            rec.feed(&s)
        };
        feed(PointerPhase::Down, 0.0);
        let begun = feed(PointerPhase::Move, 60.0);
        assert!(matches!(begun[0], Gesture::DragBegin { .. }));
        assert_eq!(rec.abandon(), Some(Gesture::Cancel));
        assert_eq!(rec.abandon(), None);
        let mut feed = |phase, x| rec.feed(&sample(PointerDevice::Mouse, phase, 0, 0.0, x, 0.0));
        assert!(feed(PointerPhase::Move, 90.0).is_empty());
        assert!(feed(PointerPhase::Up, 90.0).is_empty());
        // A press that has not moved is still a click.
        feed(PointerPhase::Down, 0.0);
        assert_eq!(rec.abandon(), None);
    }

    #[test]
    fn the_right_button_on_top_of_a_drag_calls_it_off() {
        let mut rec = GestureRecognizer::default();
        let mut feed = |phase, x, primary, secondary| {
            let mut s = sample(PointerDevice::Mouse, phase, 0, 0.0, x, 0.0);
            s.buttons.primary = primary;
            s.buttons.secondary = secondary;
            rec.feed(&s)
        };
        feed(PointerPhase::Down, 0.0, true, false);
        feed(PointerPhase::Move, 60.0, true, false);
        assert_eq!(
            feed(PointerPhase::Down, 60.0, true, true),
            vec![Gesture::Cancel],
            "and no menu opens"
        );
        // What is left of both buttons is nothing more.
        assert!(feed(PointerPhase::Move, 90.0, true, true).is_empty());
        assert!(feed(PointerPhase::Move, 95.0, false, true).is_empty());
        assert!(feed(PointerPhase::Up, 95.0, false, true).is_empty());
        // On top of a press that has not moved it is nothing.
        feed(PointerPhase::Down, 0.0, true, false);
        assert!(feed(PointerPhase::Down, 0.0, true, true).is_empty());
        assert!(matches!(
            feed(PointerPhase::Up, 0.0, true, false)[0],
            Gesture::Tap { .. }
        ));
    }

    #[test]
    fn long_press_opens_the_menu_and_release_picks() {
        let mut rec = GestureRecognizer::default();
        rec.feed(&sample(
            PointerDevice::Touch,
            PointerPhase::Down,
            7,
            0.0,
            50.0,
            50.0,
        ));
        assert!(rec.tick(0.2).is_empty());
        assert!(matches!(
            rec.tick(0.5)[0],
            Gesture::MenuOpen {
                device: PointerDevice::Touch,
                ..
            }
        ));
        let track = rec.feed(&sample(
            PointerDevice::Touch,
            PointerPhase::Move,
            7,
            0.6,
            90.0,
            50.0,
        ));
        assert!(matches!(track[0], Gesture::MenuTrack { .. }));
        let release = rec.feed(&sample(
            PointerDevice::Touch,
            PointerPhase::Up,
            7,
            0.7,
            90.0,
            50.0,
        ));
        assert_eq!(
            release,
            vec![Gesture::MenuRelease {
                position: Vec2::new(90.0, 50.0)
            }]
        );
    }

    #[test]
    fn right_button_and_barrel_open_the_menu_at_once() {
        let mut rec = GestureRecognizer::default();
        let mut down = sample(PointerDevice::Pen, PointerPhase::Down, 1, 0.0, 5.0, 5.0);
        down.buttons.secondary = true;
        assert!(matches!(rec.feed(&down)[0], Gesture::MenuOpen { .. }));
    }

    #[test]
    fn two_finger_pinch_navigates_and_two_finger_tap_undoes() {
        let mut rec = GestureRecognizer::default();
        rec.feed(&sample(
            PointerDevice::Touch,
            PointerPhase::Down,
            1,
            0.0,
            100.0,
            100.0,
        ));
        rec.feed(&sample(
            PointerDevice::Touch,
            PointerPhase::Down,
            2,
            0.0,
            200.0,
            100.0,
        ));
        let nav = rec.feed(&sample(
            PointerDevice::Touch,
            PointerPhase::Move,
            2,
            0.05,
            300.0,
            100.0,
        ));
        match nav[0] {
            Gesture::Navigate { scale, .. } => assert!((scale - 2.0).abs() < 1e-5),
            ref other => panic!("expected navigation, got {other:?}"),
        }
        rec.feed(&sample(
            PointerDevice::Touch,
            PointerPhase::Up,
            1,
            0.1,
            100.0,
            100.0,
        ));
        assert!(rec
            .feed(&sample(
                PointerDevice::Touch,
                PointerPhase::Up,
                2,
                0.1,
                300.0,
                100.0
            ))
            .is_empty());

        rec.feed(&sample(
            PointerDevice::Touch,
            PointerPhase::Down,
            3,
            1.0,
            100.0,
            100.0,
        ));
        rec.feed(&sample(
            PointerDevice::Touch,
            PointerPhase::Down,
            4,
            1.0,
            200.0,
            100.0,
        ));
        rec.feed(&sample(
            PointerDevice::Touch,
            PointerPhase::Up,
            3,
            1.1,
            100.0,
            100.0,
        ));
        let tap = rec.feed(&sample(
            PointerDevice::Touch,
            PointerPhase::Up,
            4,
            1.1,
            200.0,
            100.0,
        ));
        assert_eq!(tap, vec![Gesture::MultiTap { fingers: 2 }]);
        assert_eq!(
            InputMap::default().action_for_gesture(&tap[0]),
            Some(Action::Undo)
        );
    }

    #[test]
    fn default_hotkeys() {
        let map = InputMap::default();
        assert_eq!(
            map.action_for_key(&KeyChord::ctrl("z")),
            Some(&Action::Undo)
        );
        assert_eq!(
            map.action_for_key(&KeyChord::plain("s")),
            Some(&Action::SetKey)
        );
        assert_eq!(
            map.action_for_key(&KeyChord::plain("left")),
            Some(&Action::Step(-1))
        );
        assert_eq!(
            map.action_for_key(&KeyChord::plain(".")),
            Some(&Action::NextKey)
        );
        assert_eq!(
            map.action_for_key(&KeyChord::plain("g")),
            Some(&Action::Tool("graph_editor.toggle".into()))
        );
        // P is the picker's; Shift+P cycles the gizmo's pivot.
        assert_eq!(
            map.action_for_key(&KeyChord::plain("p")),
            Some(&Action::Tool("picker.toggle".into()))
        );
    }

    #[test]
    fn the_usdview_plugins_keys_are_bound() {
        let map = InputMap::default();
        let shifted = |key: &str| KeyChord {
            shift: true,
            ..KeyChord::plain(key)
        };
        // Redo three ways.
        for chord in [
            shifted("z"),
            KeyChord::ctrl("y"),
            KeyChord {
                shift: true,
                ..KeyChord::ctrl("z")
            },
        ] {
            assert_eq!(map.action_for_key(&chord), Some(&Action::Redo), "{chord:?}");
        }
        // J and X hold snaps; they toggle nothing.
        assert_eq!(
            map.action_for_key(&KeyChord::plain("j")),
            Some(&Action::Hold(Hold::StepSnap))
        );
        assert_eq!(
            map.action_for_key(&KeyChord::plain("x")),
            Some(&Action::Hold(Hold::GridSnap))
        );
        // + is Shift and = on most keyboards.
        for chord in [KeyChord::plain("="), shifted("="), shifted("+")] {
            assert_eq!(
                map.action_for_key(&chord),
                Some(&Action::Tool("gizmo.bigger".into())),
                "{chord:?}"
            );
        }
        assert_eq!(
            map.action_for_key(&KeyChord::plain("l")),
            Some(&Action::Tool("gizmo.space".into()))
        );
        // A keyboard sends > with Shift held or as itself.
        for chord in [KeyChord::plain(">"), shifted(">"), shifted(".")] {
            assert_eq!(
                map.action_for_key(&chord),
                Some(&Action::Tools(vec![
                    "weights.grow".into(),
                    "subsets.grow".into()
                ])),
                "{chord:?}"
            );
        }
        // The picker's selection keys, and its panels on the number keys,
        // which it leaves to the tangents unless the pointer is over it.
        let both = KeyChord {
            shift: true,
            ..KeyChord::ctrl("a")
        };
        for (chord, command) in [
            (KeyChord::ctrl("a"), "picker.select_all"),
            (KeyChord::ctrl("i"), "picker.select_invert"),
            (both, "picker.select_none"),
            (KeyChord::plain("9"), "picker.panel.9"),
        ] {
            assert_eq!(
                map.action_for_key(&chord),
                Some(&Action::Tool(command.into()))
            );
        }
        // Tangent keys go to the graph editor first, then the trail.
        assert_eq!(
            map.action_for_key(&KeyChord::plain("4")),
            Some(&Action::Tools(vec![
                "picker.panel.4".into(),
                "graph_editor.tangent.flat".into(),
                "onion_skin.tangent.flat".into()
            ]))
        );
        assert_eq!(
            map.action_for_key(&KeyChord::plain("b")),
            Some(&Action::Tools(vec![
                "graph_editor.break_toggle".into(),
                "onion_skin.break_toggle".into()
            ]))
        );
        assert_eq!(
            map.action_for_key(&KeyChord::plain("t")),
            Some(&Action::Tools(vec![
                "graph_editor.tangent_cycle".into(),
                "onion_skin.break_toggle".into()
            ]))
        );
        // Delete goes to an editor first, then to the timeline's keys.
        assert_eq!(
            map.action_for_key(&KeyChord::plain("delete")),
            Some(&Action::Tools(vec![
                "graph_editor.delete".into(),
                "timeline.delete_keys".into()
            ]))
        );
    }
    #[test]
    fn named_keys_edit_text_and_others_do_not() {
        assert_eq!(TextInput::from_key("enter"), Some(TextInput::Submit));
        assert_eq!(TextInput::from_key("escape"), Some(TextInput::Cancel));
        assert_eq!(TextInput::from_key("tab"), Some(TextInput::Complete));
        assert_eq!(TextInput::from_key("backspace"), Some(TextInput::Backspace));
        assert_eq!(TextInput::from_key("space"), None, "space arrives as text");
        assert_eq!(TextInput::from_key("pageup"), None);
    }
}
