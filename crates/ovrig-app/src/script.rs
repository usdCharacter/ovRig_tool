//! `--script FILE`: input played into the window, one step a frame.
//!
//! A script drives the real window, renderer and presenter through the same
//! entry points the platform events use ([`App::pointer`](crate::App::pointer)
//! and [`App::key`](crate::App::key)), without moving the system cursor or
//! touching the keyboard, so it can run on a desktop someone is using. It
//! exists to exercise tools on real rigs and catch what breaks.
//!
//! One command a line; `#` starts a comment. Positions are fractions of the
//! viewport (0..1, from its top left), so a script works at any size.
//!
//! ```text
//! wait 30                 # let 30 frames go by
//! rest 0.6                # let frames go by for 0.6 seconds
//! click 0.5 0.4           # press and release the left button
//! click 0.5 0.4 shift     # ... with Shift held (shift, ctrl, alt), or the
//!                         # middle button (middle)
//! drag 0.2 0.2 0.6 0.7    # press, move in 12 steps, release
//! drag 0.2 0.2 0.6 0.7 30 # ... in 30 steps
//! press 0.2 0.2          # a drag a step at a time: the button goes down,
//! move 0.4 0.5            # ... the pointer moves with it held,
//! release 0.4 0.5         # ... and it comes up, each in a frame of its own
//! hover 0.5 0.5           # move without a button
//! together 4              # the next 4 steps in one frame, as a hand sends
//!                         # several samples between two frames
//! live on                 # steps play while a commit has the scene, as a
//!                         # hand keeps moving; `live off` waits for it again
//! lag 300                 # every commit takes 300 ms longer than it has to,
//!                         # as on a heavy stage; `lag 0` is back to normal
//! scroll 0.1 0.3 -3       # turn the wheel there: 3 lines toward the user
//! menu 0.5 0.5 0.5 0.4    # right button: open the pie menu, let go on a wedge
//! menu 0.5 0.5            # ... let go on the spot, which pins the menu open
//! key p                   # a key chord: p, shift+p, ctrl+z, space, escape
//! keydown x               # a key going down and staying down (a held
//! keyup x                 # snap key), and coming up again
//! type 12.5               # text into the open field, then Enter
//! type 12.5 nosubmit      # ... without Enter
//! write double x = 1      # the rest of the line as typed, spaces and all, no Enter
//! command gizmo.rotate    # a tool or menu command, as its hotkey or menu item runs it
//! workspace rig.rig       # the workspace ring's item: command workspace.rig.rig
//! resize 1200 700         # ask the window system for a new size
//! report                  # print the selection and the time
//! probe L_Hand            # print a mover's world position
//! value L_Arm avars:ikfk  # print an attribute of a mover, or of a prim by path
//! select L_Hand R_Hand    # set the selection by mover name, or by the path
//!                         # of any prim (setup, not input)
//! save shot.ppm           # save the window as the presenter shows it
//! tap file row:shot.usda  # press and release on something a tool's panel
//!                         # names: the file browser's rows, `up`, `places`,
//!                         # `address`, `name`, `save`, `close`, `answer:0`
//! tap menu wedge:file     # ... or the open marking menu: a wedge of its
//!                         # ring by id, `row:Label` in its list and
//!                         # `dot:Label` for that row's dot
//! tap view undo           # ... or the viewport's own: the `undo` and
//!                         # `redo` pucks beside the camera's
//! tap field x             # ... or the text field that has the keyboard: its
//!                         # `x`, a filter's `case`, the text's `start` or
//!                         # `end`, or `at:3`, before that character
//! ask field end           # the right button on such a thing, let go there
//! tap chrome maximize     # ... or a button of the strip across the main
//!                         # window's top: `minimize`, `maximize` (which
//!                         # puts a maximized window back) or `close`
//! pull weights field:strength -0.05 0  # a drag from something a panel
//!                         # names, by fractions of the viewport
//! pull weights field:strength -0.05 0 30  # ... in 30 steps
//! hand finger             # what the steps after this play with: a finger,
//!                         # `pen 0.4` pressing that hard, `eraser`, or
//!                         # `mouse` again
//! stroke munge lane:0 30 0.1 0 0.1 -0.15  # a drag from something a panel
//!                         # names through places given from where it began,
//!                         # 30 steps to each, easing as a hand does
//! stroke munge lane:0 30 0.1 0 held  # ... that stays down at its end
//! lift munge lane:0 0.1 0 # ... and lets go there
//! cancel munge lane:0 0.1 0 # ... or the system takes the contact away
//! pinch munge wave 30 0.05 0.2  # two fingers set down on it that far
//!                         # apart, and brought that far apart
//! film out.ppm 60         # write every frame from here on into one file or
//!                         # pipe, as PPMs one after another (ffmpeg reads
//!                         # them with `-f image2pipe`), with the clock going
//!                         # 1/60 of a second a frame; `film off` ends it
//! command view.touches    # mark fingers and pens on the glass, or stop
//! scratch $TMP/ovrig_x    # make an empty directory, under the system's
//!                         # temporary directory and nowhere else
//! copy a.usda $TMP/ovrig_x/a.usda  # copy a file into such a directory
//! pull outliner grip -0.4 0.1  # drag a docked panel out of its place by
//!                         # the grip across its top (`file text:grip`,
//!                         # `layer_opinions grip`, `outliner grip`): its
//!                         # window opens there and goes with the pointer
//! window text             # the steps after this go to the window of an
//!                         # undocked panel (`text`, `opinions`,
//!                         # `outliner`): click, drag, scroll, key, type,
//!                         # tap, pull, resize, save and sample, with
//!                         # fractions of that window
//! close                   # ... close it, as its title bar's button does
//! grab                    # ... take it up by the grip across its top
//! carry 0.85 0.5          # ... carry it, the pointer at a fraction of
//!                         # the main window (outside 0..1 is off it):
//!                         # over the panel's place it lifts, shrinks and
//!                         # the place lights up
//! drop                    # ... let go: on its place it flies in and
//!                         # docks, elsewhere it springs back to its size
//! window main             # back to the main window
//! shutdown waits          # Windows asks whether it may shut down, and is
//!                         # told to wait (`goes_on`: that it may)
//! closed                  # the app closes now, by the answer to its
//!                         # question or for want of one; the steps after
//!                         # this are `expect file`, played once the window
//!                         # and the event loop are gone
//! ```
//!
//! A script can check what it did, which makes it a regression test on a
//! real rig. A check that does not hold prints `ovrig: FAILED:` and the run
//! exits with an error once the script is done.
//!
//! ```text
//! keep wrist_l_def                     # remember a mover's world position
//! expect same wrist_l_def 0.01         # ... it is still within 0.01 of that
//! expect moved wrist_l_def 5           # ... it is at least 5 from that
//! keep points                          # remember every mesh point the
//!                                      # renderer was last given
//! expect points moved 0.5              # ... one of them is at least 0.5
//!                                      # from that
//! expect points same 0.001             # ... all are within 0.001 of that
//! keep heat                            # remember the colours of the weight
//!                                      # field drawn on the mesh
//! expect heat changed 0.2              # ... one of them is at least 0.2
//!                                      # from that, of 1, in some channel
//! expect heat same                     # ... none has changed
//! expect heat on                       # a field is drawn (`off`: none is)
//! expect at Wrist 3.46 16 0            # a mover's world position, within 0.001
//! expect at Wrist 3.46 16 0 0.01       # ... within 0.01
//! expect value L_Arm avars:ikfk 1      # an attribute's value, within 0.001
//! expect value L_Arm avars:ikfk 1 0.1  # ... within 0.1
//! expect selected L_ArmIK              # the selection, by prim name, in order
//! expect selected                      # ... is empty
//! expect framed                        # the camera is outside everything
//!                                      # drawn and sees all of it
//! expect keys 1001 1024 1048           # the timeline's key lane holds these
//!                                      # frames and no others
//! expect keys                          # ... is empty
//! expect range 1 48                    # the timeline runs and plays over 1..48
//! expect range 1 48 10 20              # ... and plays over 10..20
//! expect cached 48                     # this many of the timeline's frames
//!                                      # are ready in the frame cache
//! expect warmed 40                     # the background workers have
//!                                      # delivered at least this many frames
//! expect tool graph_editor open keys=3 # a tool's line on its own state has
//!                                      # each of these words
//! expect tool studio !sample=1.00      # ... has not this word
//! expect tool field text=arm selected=0..3 # ... as has the text field that has
//!                                      # the keyboard: its text, the caret,
//!                                      # what is selected and what was copied
//! expect tool menu title=body_geo      # ... as has the open marking menu's:
//!                                      # its title, wedges and list rows
//! expect notice locked                 # the note about a declined input has
//!                                      # each of these words
//! expect notice                        # ... no note is up
//! expect file $TMP/x/a.usda has avars:tx = 2 # a file under the temporary
//!                                      # directory has this text in it, as
//!                                      # it is on disk (or `lacks` it)
//! sample bare 0.17 0.07                # remember the window's colour there
//! expect colour bare 0.17 0.07 same    # the colour there now is that one,
//!                                      # within 8 of 255 a channel
//! expect colour bare 0.3 0.1 differs 40 # ... is more than 40 from it
//! lap                                  # start timing frames afresh
//! lap drag                             # print the frames since the last lap:
//!                                      # their count, mean and worst time
//! expect lap 25                        # that lap's mean frame was under 25 ms
//! expect worst 40                      # ... and its slowest under 40 ms
//! expect commit away                   # since the last such check an edit
//!                                      # landed, and none of it was written
//!                                      # on the thread that draws
//! expect live frames 5                 # ... and 5 frames or more were drawn
//!                                      # anew with the scene away: put it
//!                                      # before `expect commit away`
//! expect scene away                    # a thread of its own has the scene
//!                                      # now (or `here`)
//! until scene settled                   # no edit is on its way and no rig is
//!                                      # being compiled
//! expect ahead /World/Lamp inputs:intensity 80 5 # a value under a hand is
//!                                      # in the picture and not on the stage
//! keep camera                          # remember where the camera is
//! expect camera moved                  # ... it is not there now (or `same`)
//! until tool file job=none             # let frames go by until a check
//!                                      # holds, for 30 seconds at most:
//!                                      # what waits on a disk or a network
//! require tool file doc=copy.usda      # as `until`, and the script ends
//!                                      # here when it never holds: for a
//!                                      # step the rest would do harm without
//! stop tool onion_skin offered=no # the script ends here, and well, when a
//!                                      # check holds: what follows is not
//!                                      # for this renderer or machine
//! expect window text open              # an undocked panel's window is on
//!                                      # show (`hidden`: made but hidden,
//!                                      # `closed`: there is none,
//!                                      # `lifted`: carried over its place)
//! expect latency 16                    # in the last lap, input to a
//!                                      # panel's window was on screen in
//!                                      # under 16 ms, on average
//! expect ours 16 33                    # in the last lap the app's own part
//!                                      # of a frame, without the renderer's
//!                                      # step and the present, was 16 ms at
//!                                      # most in 95 of 100 and 33 in all
//! expect input 2                       # ... and playing a step's input took
//!                                      # 2 ms at most in 95 of 100
//! expect answer 33                     # ... and each press, tap, key and
//!                                      # command changed what the window
//!                                      # shows in 33 ms at most
//! expect answer 33 lift                # ... or from when it was let go
//! took lock_20                         # print, under a name, when the last
//!                                      # press was first answered and when
//!                                      # what the last `until` waited for
//!                                      # was on screen
//! expect took 100                      # what the last `until` waited for
//!                                      # was on screen 100 ms at most after
//!                                      # the last press or release
//! drawn lock_20                        # print, under a name, when the last
//!                                      # frame came that moved a mesh, and
//!                                      # the last that changed anything
//! expect drawn 100                     # the last frame that moved a mesh came
//!                                      # 100 ms at most after the last press
//!                                      # or release: put it after a wait
//! expect drawn right                   # every frame since the last `lap` drew
//!                                      # the meshes as they were then or as
//!                                      # they are now
//! keep drawn                           # ... or as they are here
//! ```
//!
//! A line `NAME = text` names some text, and `$NAME` on a later line stands
//! for it, which keeps long prim paths out of the checks:
//!
//! ```text
//! L = /Shot/HeroArm/Rig/AnimLayers
//! expect value $L/Wave rigExec:mute 1
//! ```
//!
//! The lines between `repeat 5` and `end` are played five times over, for a
//! time that is one of several.
//!
//! `$TMP` is the system's temporary directory, with `/` between its parts.
//!
//! The window closes after the last step and the shell prints what each
//! `report` saw.

use crate::hand::{self, Hand, Pinch};
use crate::App;
use ovrig_input::{KeyChord, TextInput};
use ovrig_types::{math, Modifiers, PointerPhase};
use std::collections::HashMap;

/// Something a script expects of the app.
#[derive(Clone, Debug, PartialEq)]
pub enum Check {
    /// The mover is within this distance of where `keep` saw it.
    Same(String, f64),
    /// The mover is at least this far from where `keep` saw it.
    Moved(String, f64),
    /// The mover is at this world position, within the tolerance.
    At {
        /// The mover's name.
        name: String,
        /// Where it should be.
        position: math::Vec3,
        /// How far off it may be.
        tolerance: f64,
    },
    /// The attribute of a mover, or of a prim by path, has this first
    /// value, within the tolerance.
    Value {
        /// The mover's name or the prim's path.
        prim: String,
        /// The attribute's name.
        attribute: String,
        /// What it should be.
        value: f64,
        /// How far off it may be.
        tolerance: f64,
    },
    /// The selection is these prims, by name, in order.
    Selected(Vec<String>),
    /// The camera is outside the box around everything drawn, and every
    /// corner of the box is in the viewport.
    Framed,
    /// Some point of a mesh the renderer was given is at least this far
    /// from where `keep points` saw it.
    PointsMoved(f64),
    /// The same of the points the stage has, without what a hand has of them.
    StageMoved(f64),
    /// Every point the renderer was given is within this distance of
    /// where `keep points` saw it.
    PointsSame(f64),
    /// The same of the points the stage has, without what a hand has of them.
    StageSame(f64),
    /// Some colour of the weight field drawn on the mesh is at least this
    /// far, in a channel, from what `keep heat` saw.
    HeatChanged(f64),
    /// The weight field is drawn as `keep heat` saw it.
    HeatSame,
    /// A weight field is drawn on a mesh, or none is.
    HeatOn(bool),
    /// The last lap's mean frame took less than this many milliseconds.
    Lap(f64),
    /// The last lap's slowest frame took less than this many milliseconds.
    Worst(f64),
    /// Since the last such check, transactions landed, none was refused
    /// and all of them were applied away from the thread that draws, whose
    /// frames meanwhile asked the scene nothing it had not said.
    CommitAway,
    /// The scene is on another thread now, with a commit or the warming of
    /// frames, or it is here.
    SceneAway(bool),
    /// Nothing is on its way to the stage and no rig is being compiled: the
    /// picture is the stage's own.
    SceneSettled,
    /// An attribute's value held ahead of the stage, which the renderer has
    /// been handed.
    Ahead {
        /// Prim name or path.
        prim: String,
        /// Attribute name.
        attribute: String,
        /// Its first number.
        value: f64,
        /// How far off it may be.
        tolerance: f64,
    },
    /// At least this many frames were drawn anew while the scene was away,
    /// since the last `expect commit away`.
    LiveFrames(u64),
    /// The camera is where it was at the last `keep camera`, or is not.
    Camera(bool),
    /// The timeline's key lane holds exactly these frames.
    Keys(Vec<f64>),
    /// The timeline runs over this frame range, and plays over this one.
    Range([f64; 2], [f64; 2]),
    /// Exactly this many frames of the timeline are ready in the cache.
    Cached(usize),
    /// The background workers have delivered at least this many frames.
    Warmed(u64),
    /// A tool's line on its state has every one of these words.
    Tool(String, Vec<String>),
    /// The note about a declined input has every one of these words; with
    /// none, no note is up.
    Notice(Vec<String>),
    /// A file under the temporary directory has this text in it, or has
    /// not.
    File(String, bool, String),
    /// An undocked panel's window is on show, made but hidden, or not
    /// there.
    Window(ovrig_core::Panel, WindowState),
    /// Since the last lap, input to a panel's window was presented in it
    /// in less than this many milliseconds on average.
    Latency(f64),
    /// In the last lap, the app's own part of a frame took at most the
    /// first many milliseconds in 95 of 100 and the second in all.
    Ours(f64, f64),
    /// In the last lap, playing the input of a step took at most this many
    /// milliseconds in 95 of 100.
    Input(f64),
    /// In the last lap, each press changed what is shown in at most this
    /// many milliseconds: from its release, when that is allowed.
    Answer(f64, bool),
    /// What the last `until` waited for was shown at most this many
    /// milliseconds after the last press or release.
    Took(f64),
    /// The last frame that moved a drawn mesh came this soon after the last
    /// press or release, in milliseconds.
    DrawnIn(f64),
    /// Every frame since the last `lap` drew the meshes as they were then,
    /// as they are now, or as at a `keep drawn` since.
    DrawnRight,
    /// The window's colour at a viewport fraction, against a `sample`.
    Colour {
        /// The sample's name.
        name: String,
        /// Fraction of the viewport width.
        x: f32,
        /// Fraction of the viewport height.
        y: f32,
        /// Whether the colour should match the sample, or differ from it.
        same: bool,
        /// The largest difference in a channel that still matches, of 255.
        tolerance: u8,
    },
}

/// Whether an undocked panel's window is there, for [`Check::Window`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WindowState {
    /// Made and on show.
    Open,
    /// Made, and hidden while its panel is not open.
    Hidden,
    /// Not there.
    Closed,
    /// Carried by its grip over its place in the main window.
    Lifted,
}

/// Every mesh's points, xyz after xyz.
type Points = Vec<(ovrig_types::PathId, Vec<f32>)>;

/// What a script has remembered and how its checks have gone.
#[derive(Debug, Default)]
pub struct Ledger {
    kept: HashMap<String, math::Vec3>,
    points: Points,
    heat: Vec<f32>,
    colours: HashMap<String, [u8; 3]>,
    /// The mean frame time of the last `lap`, in milliseconds.
    pub lap_ms: Option<f64>,
    /// The slowest frame of the last `lap`, in milliseconds.
    pub worst_ms: Option<f64>,
    /// What the last `lap` timed of the frames and the presses.
    pub pace: crate::pace::Pace,
    /// From the last press or release to what the last `until` waited for,
    /// in milliseconds.
    pub took_ms: Option<f64>,
    /// The meshes drawn since the last `lap`, when the script asks.
    pub drawn: crate::drawn::Drawn,
    /// The commit log and this thread's stage writes, as of the last
    /// `expect commit away`.
    commits: (crate::CommitLog, u64),
    /// Where the camera was at the last `keep camera`.
    camera: Option<ovrig_types::Matrix4>,
    /// Checks that did not hold.
    pub failed: u32,
}

/// Whether a file under the temporary directory has these words.
fn file_check(path: &str, has: bool, words: &str) -> Result<String, String> {
    let text = std::fs::read(under_temp(path)?).map_err(|e| format!("{path}: {e}"))?;
    let found = String::from_utf8_lossy(&text).contains(words);
    let line = format!("{path} {} {words}", if found { "has" } else { "lacks" });
    if found == has {
        Ok(line)
    } else {
        Err(line)
    }
}

/// Plays what is left of a script when the app has closed: what is after
/// `closed`. Returns how many of its checks failed.
pub fn after_closed(left: &[Step]) -> u32 {
    let waits = left.iter().take_while(|s| matches!(s, Step::Wait)).count();
    let left = &left[waits..];
    let Some((Step::Closed, checks)) = left.split_first() else {
        if left.is_empty() {
            return 0;
        }
        println!("ovrig: FAILED: the app closed {} steps early", left.len());
        return 1;
    };
    println!("ovrig: the app has closed");
    let mut failed = 0;
    for step in checks {
        let found = match step {
            Step::Expect(Check::File(path, has, words)) => file_check(path, *has, words),
            _ => Err("only `expect file` can be played once the app has closed".into()),
        };
        match found {
            Ok(line) => println!("ovrig: ok: {line}"),
            Err(why) => {
                println!("ovrig: FAILED: {why}");
                failed += 1;
            }
        }
    }
    println!("ovrig: script done");
    failed
}

impl Ledger {
    /// Remembers where the camera is.
    pub fn keep_camera(&mut self, app: &App) {
        self.camera = Some(app.viewport.view().camera.world_from_camera);
    }

    /// Remembers where a mover is. False when there is no such mover.
    pub fn keep(&mut self, app: &App, name: &str) -> bool {
        match app.probe(name) {
            Some(at) => {
                self.kept.insert(name.to_string(), at);
                true
            }
            None => {
                self.failed += 1;
                false
            }
        }
    }

    /// Looks whether a check holds yet, without counting it against the
    /// run when it does not.
    pub fn holds(&mut self, app: &mut App, check: &Check) -> Result<String, String> {
        self.outcome(app, check)
    }

    /// Runs one check: what it found when it holds, why not otherwise.
    pub fn check(&mut self, app: &mut App, check: &Check) -> Result<String, String> {
        let outcome = self.outcome(app, check);
        if outcome.is_err() {
            self.failed += 1;
        }
        outcome
    }

    /// Remembers a colour the window showed.
    pub fn sample(&mut self, name: &str, colour: [u8; 3]) {
        self.colours.insert(name.to_string(), colour);
    }

    /// Runs a [`Check::Colour`] against the colour the window shows there.
    pub fn check_colour(&mut self, check: &Check, shown: [u8; 3]) -> Result<String, String> {
        let outcome = self.colour_outcome(check, shown);
        if outcome.is_err() {
            self.failed += 1;
        }
        outcome
    }

    fn colour_outcome(&self, check: &Check, shown: [u8; 3]) -> Result<String, String> {
        let Check::Colour {
            name,
            x,
            y,
            same,
            tolerance,
        } = check
        else {
            return Err("not a colour check".into());
        };
        let kept = self
            .colours
            .get(name)
            .ok_or(format!("{name} was never sampled"))?;
        let far = (0..3)
            .map(|i| kept[i].abs_diff(shown[i]))
            .max()
            .unwrap_or(0);
        let found = format!("{shown:?} at {x} {y} is {far} from {name} {kept:?}");
        match (*same, far <= *tolerance) {
            (true, true) | (false, false) => Ok(found),
            (true, false) => Err(format!("{found}, more than {tolerance}")),
            (false, true) => Err(format!("{found}, not more than {tolerance}")),
        }
    }

    /// Remembers every mesh point the renderer was last given. Returns
    /// how many there are.
    pub fn keep_points(&mut self, app: &App) -> usize {
        self.points = app.shown_points();
        self.points.iter().map(|(_, p)| p.len() / 3).sum()
    }

    /// Remembers the colours of the weight field drawn on the mesh.
    /// Returns how many points it colours.
    pub fn keep_heat(&mut self, app: &App) -> usize {
        self.heat = app
            .session
            .heat
            .as_ref()
            .map(|heat| heat.colors.clone())
            .unwrap_or_default();
        self.heat.len() / 3
    }

    /// How far, in a channel, the colour that changed most is from what
    /// `keep_heat` saw.
    fn heat_changed(&self, app: &App) -> Result<f64, String> {
        if self.heat.is_empty() {
            return Err("no weight field was kept".into());
        }
        let now = app
            .session
            .heat
            .as_ref()
            .map(|heat| &heat.colors)
            .filter(|colors| colors.len() == self.heat.len())
            .ok_or("the kept weight field is no longer drawn on the same points")?;
        Ok(self
            .heat
            .iter()
            .zip(now)
            .map(|(a, b)| f64::from((a - b).abs()))
            .fold(0.0, f64::max))
    }

    /// How far the mesh point that moved most is from where `keep_points`
    /// saw it, and how many points were compared.
    fn points_travelled(&self, now: Points) -> Result<(f64, usize), String> {
        if self.points.is_empty() {
            return Err("no mesh points were kept".into());
        }
        let (mut far, mut count) = (0.0f64, 0);
        for (id, kept) in &self.points {
            let shown = now
                .iter()
                .find(|(other, _)| other == id)
                .map(|(_, points)| points)
                .filter(|points| points.len() == kept.len())
                .ok_or("a kept mesh is no longer drawn with the same points")?;
            for (a, b) in kept.chunks(3).zip(shown.chunks(3)) {
                let d = (0..3)
                    .map(|k| f64::from(a[k] - b[k]).powi(2))
                    .sum::<f64>()
                    .sqrt();
                far = far.max(d);
                count += 1;
            }
        }
        Ok((far, count))
    }

    fn travelled(&self, app: &App, name: &str) -> Result<f64, String> {
        let kept = self
            .kept
            .get(name)
            .ok_or(format!("{name} was never kept"))?;
        let now = app.probe(name).ok_or(format!("no mover named {name}"))?;
        Ok(math::length(math::sub(now, *kept)))
    }

    fn outcome(&mut self, app: &mut App, check: &Check) -> Result<String, String> {
        match check {
            Check::Same(name, within) => {
                let far = self.travelled(app, name)?;
                if far <= *within {
                    Ok(format!("{name} is where it was (moved {far:.5})"))
                } else {
                    Err(format!("{name} moved {far:.5}, more than {within}"))
                }
            }
            Check::Moved(name, least) => {
                let far = self.travelled(app, name)?;
                if far >= *least {
                    Ok(format!("{name} moved {far:.4}"))
                } else {
                    Err(format!("{name} moved {far:.5}, less than {least}"))
                }
            }
            Check::At {
                name,
                position,
                tolerance,
            } => {
                let now = app.probe(name).ok_or(format!("no mover named {name}"))?;
                let far = math::length(math::sub(now, *position));
                let [x, y, z] = now;
                if far <= *tolerance {
                    Ok(format!("{name} is at {x:.4} {y:.4} {z:.4}"))
                } else {
                    Err(format!(
                        "{name} is at {x:.4} {y:.4} {z:.4}, {far:.5} from {position:?}"
                    ))
                }
            }
            Check::Value {
                prim,
                attribute,
                value,
                tolerance,
            } => {
                let found = app
                    .value(prim, attribute)
                    .and_then(|values| values.first().copied())
                    .ok_or(format!("{prim}.{attribute} has no value"))?;
                if (found - value).abs() <= *tolerance {
                    Ok(format!("{prim}.{attribute} is {found:.4}"))
                } else {
                    Err(format!("{prim}.{attribute} is {found:.4}, not {value}"))
                }
            }
            Check::Selected(names) => {
                let selected = app.selected_names();
                if selected == *names {
                    Ok(format!("selected [{}]", selected.join(", ")))
                } else {
                    Err(format!(
                        "selected [{}], not [{}]",
                        selected.join(", "),
                        names.join(", ")
                    ))
                }
            }
            Check::Framed => app.framed(),
            Check::Keys(frames) => {
                let keys = app.lane_keys();
                if keys == *frames {
                    Ok(format!("key lane holds {keys:?}"))
                } else {
                    Err(format!("key lane holds {keys:?}, not {frames:?}"))
                }
            }
            Check::Range(range, play) => {
                let r = app.session.range;
                let (ps, pe) = app.session.play_range();
                let seen = format!("range {}..{}, playing {ps}..{pe}", r.start, r.end);
                if [r.start, r.end] == *range && [ps, pe] == *play {
                    Ok(seen)
                } else {
                    Err(format!(
                        "{seen}, not {}..{} playing {}..{}",
                        range[0], range[1], play[0], play[1]
                    ))
                }
            }
            Check::Cached(count) => {
                let ready = app
                    .scene
                    .frame_states(app.session.range)
                    .iter()
                    .filter(|s| **s == ovrig_types::FrameState::Cached)
                    .count();
                if ready == *count {
                    Ok(format!("{ready} frames are cached"))
                } else {
                    Err(format!("{ready} frames are cached, not {count}"))
                }
            }
            Check::Warmed(least) => {
                let warmed = app.warmed();
                if warmed >= *least {
                    Ok(format!("{warmed} frames warmed"))
                } else {
                    Err(format!("{warmed} frames warmed, fewer than {least}"))
                }
            }
            Check::Notice(words) => {
                let line = app.notice().unwrap_or("");
                match words.iter().find(|w| !line.contains(w.as_str())) {
                    None if !words.is_empty() || line.is_empty() => Ok(format!("notice: {line}")),
                    None => Err(format!("a notice is up: {line}")),
                    Some(word) => Err(format!("the notice has no {word}: {line}")),
                }
            }
            Check::File(path, has, words) => file_check(path, *has, words),
            Check::Tool(id, words) => {
                let line = if id == "timeline" {
                    format!(
                        "{} time={} playing={}",
                        app.timeline.describe(),
                        app.session.time(),
                        if app.session.playing { "yes" } else { "no" }
                    )
                } else if id == "view_cube" {
                    app.viewport.describe_cube()
                } else if id == "field" {
                    app.describe_field()
                } else if id == "menu" {
                    app.viewport.describe_menu()
                } else {
                    app.host
                        .describe(id)
                        .ok_or(format!("the tool {id} says nothing about itself"))?
                };
                let has: Vec<&str> = line.split(' ').collect();
                match words.iter().find(|word| !says(&has, word)) {
                    None => Ok(format!("{id}: {line}")),
                    Some(word) => Err(format!("{id} has no {word}: {line}")),
                }
            }
            Check::Lap(below) => {
                let mean = self.lap_ms.ok_or("no lap was timed")?;
                if mean < *below {
                    Ok(format!("the lap's frames took {mean:.2} ms each"))
                } else {
                    Err(format!(
                        "the lap's frames took {mean:.2} ms each, not under {below}"
                    ))
                }
            }
            Check::PointsMoved(least) | Check::StageMoved(least) => {
                let now = match check {
                    Check::StageMoved(_) => app.stage_points(),
                    _ => app.shown_points(),
                };
                let (far, count) = self.points_travelled(now)?;
                if far >= *least {
                    Ok(format!("of {count} mesh points one moved {far:.4}"))
                } else {
                    Err(format!(
                        "of {count} mesh points none moved more than {far:.5}, less than {least}"
                    ))
                }
            }
            Check::HeatChanged(least) => {
                let far = self.heat_changed(app)?;
                if far >= *least {
                    Ok(format!("a colour of the weight field changed by {far:.3}"))
                } else {
                    Err(format!(
                        "no colour of the weight field changed by more than {far:.4}, less than {least}"
                    ))
                }
            }
            Check::HeatSame => match self.heat_changed(app)? {
                far if far <= 1e-6 => Ok("the weight field is drawn as it was".into()),
                far => Err(format!("a colour of the weight field changed by {far:.4}")),
            },
            Check::HeatOn(on) => {
                let (asked, shown) = (app.session.heat.is_some(), app.heat_shown());
                match (*on, asked, shown) {
                    (true, true, true) => Ok("a weight field is drawn on the mesh".into()),
                    (false, _, false) => Ok("no weight field is drawn".into()),
                    _ => Err(format!(
                        "a weight field is {} and the renderer {} one",
                        if asked { "asked for" } else { "not asked for" },
                        if shown { "draws" } else { "does not draw" }
                    )),
                }
            }
            Check::PointsSame(within) | Check::StageSame(within) => {
                let now = match check {
                    Check::StageSame(_) => app.stage_points(),
                    _ => app.shown_points(),
                };
                let (far, count) = self.points_travelled(now)?;
                if far <= *within {
                    Ok(format!(
                        "{count} mesh points are where they were (moved {far:.5})"
                    ))
                } else {
                    Err(format!("a mesh point moved {far:.5}, more than {within}"))
                }
            }
            Check::Worst(below) => {
                let worst = self.worst_ms.ok_or("no lap was timed")?;
                if worst < *below {
                    Ok(format!("the lap's slowest frame took {worst:.2} ms"))
                } else {
                    Err(format!(
                        "the lap's slowest frame took {worst:.2} ms, not under {below}"
                    ))
                }
            }
            Check::SceneAway(away) => match (app.busy(), *away) {
                (true, true) => Ok("the scene is away".into()),
                (false, false) => Ok("the scene is here".into()),
                (true, false) => Err("the scene is away".into()),
                (false, true) => Err("the scene is here".into()),
            },
            Check::SceneSettled => match app.settled() {
                true => Ok("the scene is settled".into()),
                false => Err("an edit is on its way or a rig is being compiled".into()),
            },
            Check::CommitAway => {
                let (was, wrote) = self.commits;
                let (now, writes) = (app.commit_log(), app.authored_here());
                self.commits = (now, writes);
                let landed = now.landed - was.landed;
                let here = writes - wrote;
                let missed = now.missed - was.missed;
                let found = format!(
                    "{landed} landed away from this thread over {} frames, {} of \
                     them drawn anew with {missed} questions unanswered, \
                     {} refused, {here} written on this thread",
                    now.held_frames - was.held_frames,
                    now.live_frames - was.live_frames,
                    now.refused - was.refused,
                );
                if landed > 0 && now.refused == was.refused && here == 0 && missed == 0 {
                    Ok(format!("commits: {found}"))
                } else {
                    Err(format!(
                        "a commit blocked this thread or did not land: {found}"
                    ))
                }
            }
            Check::LiveFrames(least) => {
                let drawn = app.commit_log().live_frames - self.commits.0.live_frames;
                if drawn >= *least {
                    Ok(format!(
                        "{drawn} frames were drawn anew with the scene away"
                    ))
                } else {
                    Err(format!(
                        "{drawn} frames were drawn anew with the scene away, not {least}"
                    ))
                }
            }
            Check::Camera(moves) => {
                let now = app.viewport.view().camera.world_from_camera;
                let moved = Some(now) != self.camera;
                if moved == *moves {
                    Ok(format!(
                        "the camera {}",
                        if moved { "moved" } else { "stayed" }
                    ))
                } else {
                    Err(format!(
                        "the camera {}",
                        if moved { "moved" } else { "stayed" }
                    ))
                }
            }
            Check::Ahead {
                prim,
                attribute,
                value,
                tolerance,
            } => {
                let held = app.ahead(prim, attribute);
                match held {
                    Some(found) if (found - value).abs() <= *tolerance => {
                        Ok(format!("{prim}.{attribute} is shown at {found:.4}"))
                    }
                    Some(found) => Err(format!(
                        "{prim}.{attribute} is shown at {found:.4}, not {value}"
                    )),
                    None => Err(format!("{prim}.{attribute} is not held in the picture")),
                }
            }
            Check::Colour { .. } => Err("a colour check needs the presented window".into()),
            Check::Ours(p95, worst) => self.pace.check_ours(*p95, *worst),
            Check::Input(p95) => self.pace.check_input(*p95),
            Check::Answer(below, lift) => self.pace.check_answer(*below, *lift),
            Check::Took(below) => match self.took_ms {
                Some(took) if took <= *below => Ok(format!("that took {took:.2} ms")),
                Some(took) => Err(format!("that took {took:.2} ms, over {below}")),
                None => Err("no `until` has followed a press".into()),
            },
            Check::DrawnIn(below) => self.drawn.check_rest(*below),
            Check::DrawnRight => self.drawn.check_right(),
            Check::Window(..) | Check::Latency(_) => {
                Err("that check needs the window shell".into())
            }
        }
    }
}

/// One frame's worth of a script.
#[derive(Clone, Debug, PartialEq)]
pub enum Step {
    /// Nothing; a frame goes by.
    Wait,
    /// Nothing for this many seconds, however many frames that is.
    Rest(f64),
    /// The next steps of this count are played in one frame, as a hand
    /// sends several samples between two frames.
    Together(u32),
    /// Whether steps are played while a commit has the scene, as a hand
    /// keeps moving, and not held until it is back.
    Live(bool),
    /// Every errand of the scene's takes this many milliseconds longer than
    /// it has to, as on a heavy stage.
    Lag(u32),
    /// A mouse sample at a viewport fraction.
    Pointer {
        /// Down, move or up.
        phase: PointerPhase,
        /// Fraction of the viewport width.
        x: f32,
        /// Fraction of the viewport height.
        y: f32,
        /// Held modifiers.
        modifiers: Modifiers,
        /// Whether it is the right button (the pen's barrel), which opens
        /// the menu, and not the left.
        menu: bool,
        /// The middle button, and not the left.
        middle: bool,
    },
    /// What the pointer steps after it are made by.
    Hand(Hand),
    /// A frame of two fingers on something a tool's panel names.
    Pinch(Pinch),
    /// Write every frame from here on into a file, so many to a second of
    /// the clock, or stop.
    Film(Option<(String, u32)>),
    /// The wheel turned this many lines where the pointer is.
    Scroll(f32),
    /// A key chord pressed and let go.
    Key(KeyChord),
    /// A key chord going down, to hold.
    KeyDown(KeyChord),
    /// A held key coming up, by its name.
    KeyUp(String),
    /// Text for the open field.
    Text(TextInput),
    /// A tool or menu command by id.
    Command(String),
    /// A new window size to ask for.
    Resize(u32, u32),
    /// Print a mover's world position.
    Probe(String),
    /// Print an attribute's value: the mover's name or a prim's path, then
    /// the attribute's name.
    Value(String, String),
    /// Replace the selection with the movers of these names.
    Select(Vec<String>),
    /// Remember a mover's world position.
    Keep(String),
    /// Remember every mesh point the renderer was last given.
    KeepPoints,
    /// Have the strokes in a hand written, as a save would.
    WriteStrokes,
    /// What the meshes are drawn as now is right, for `expect drawn right`.
    KeepDrawn,
    /// Print when the drawn meshes last moved, under a name.
    Drawn(String),
    /// Remember where the camera is.
    KeepCamera,
    /// Remember the colours of the weight field drawn on the mesh.
    KeepHeat,
    /// Check something, and count it against the run when it does not hold.
    Expect(Check),
    /// Print the frame times since the last lap under this label, or just
    /// start timing afresh when there is none.
    Lap(Option<String>),
    /// Print how long the last press waited, under this name.
    Took(String),
    /// Remember the window's colour at a viewport fraction, under a name.
    Sample(String, f32, f32),
    /// Print the selection and the time.
    Report,
    /// Save the window to a PPM file.
    Save(String),
    /// A mouse sample on something a tool's panel names: the tool's id,
    /// the tool's name for it, and down or up.
    TapOn(String, String, PointerPhase),
    /// The same with the mouse's right button.
    AskOn(String, String, PointerPhase),
    /// A mouse sample of a drag that began on something a tool's panel
    /// names: this far from where it began, as fractions of the viewport.
    PullOn {
        /// The tool's id.
        tool: String,
        /// The tool's name for what the drag begins on.
        what: String,
        /// Down where it begins, then moves, then up.
        phase: PointerPhase,
        /// How far along from the start, as a fraction of the width.
        dx: f32,
        /// How far down from the start, as a fraction of the height.
        dy: f32,
    },
    /// Frames go by until the check holds, for this many seconds at most.
    /// With `true`, the script ends when it never does.
    Until(Check, f64, bool),
    /// The script ends here when the check holds: the rest is not for this
    /// renderer or machine.
    Stop(Check),
    /// Make an empty directory under the temporary directory.
    Scratch(String),
    /// Copy a file to a place under the temporary directory.
    Copy(String, String),
    /// The steps after this go to an undocked panel's window, or with
    /// `None` to the main window.
    Window(Option<ovrig_core::Panel>),
    /// Close the window the steps go to, as its title bar's button does.
    Close,
    /// The system asks whether it may shut down, and is told to wait, or
    /// not.
    Shutdown(bool),
    /// The app closes by itself now. What is after it is checked once it
    /// has: the files on disk.
    Closed,
    /// Take the window the steps go to up by its grip.
    Grab,
    /// Carry it with the pointer at fractions of the main window.
    Carry(f32, f32),
    /// Let go of it.
    Drop,
}

/// What a step is to a hand that waits for an answer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Act {
    /// A button, a finger or a key goes down, or a command is given.
    Press,
    /// It comes up.
    Lift,
}

impl Step {
    /// Whether the step asks the app for an answer.
    /// Whether the script compares the meshes drawn, which takes keeping
    /// them.
    pub fn compares(&self) -> bool {
        matches!(
            self,
            Step::KeepDrawn | Step::Drawn(_) | Step::Expect(Check::DrawnIn(_) | Check::DrawnRight)
        )
    }

    /// What it does to a press, if anything.
    pub fn act(&self) -> Option<Act> {
        let phase = match self {
            Step::Pointer { phase, .. }
            | Step::TapOn(_, _, phase)
            | Step::AskOn(_, _, phase)
            | Step::PullOn { phase, .. }
            | Step::Pinch(Pinch { phase, .. }) => *phase,
            Step::Key(_) | Step::KeyDown(_) | Step::Text(_) => return Some(Act::Press),
            Step::Command(_) | Step::Scroll(_) => return Some(Act::Press),
            _ => return None,
        };
        match phase {
            PointerPhase::Down => Some(Act::Press),
            PointerPhase::Up => Some(Act::Lift),
            _ => None,
        }
    }
}

/// How long `until` waits, in seconds.
pub const UNTIL_SECONDS: f64 = 30.0;

/// The system's temporary directory as scripts write it: `$TMP`.
pub fn temp_dir() -> String {
    let dir = std::env::temp_dir().to_string_lossy().replace('\\', "/");
    dir.trim_end_matches('/').to_string()
}

/// A path a script may write to: one below the temporary directory, with
/// no way back up out of it.
pub fn under_temp(path: &str) -> Result<std::path::PathBuf, String> {
    let path = path.replace('\\', "/");
    let inside = path
        .strip_prefix(&temp_dir())
        .and_then(|rest| rest.strip_prefix('/'))
        .filter(|rest| !rest.is_empty() && !rest.split('/').any(|part| part == ".."));
    match inside {
        Some(_) => Ok(std::path::PathBuf::from(path)),
        None => Err(format!("{path} is not under $TMP")),
    }
}

/// Steps per `drag` when the line gives none.
const DRAG_STEPS: u32 = 12;

/// The script's lines with their places, those between `repeat N` and `end`
/// as many times over.
fn repeated(text: &str) -> Result<Vec<(usize, &str)>, String> {
    let mut lines = Vec::new();
    let mut open: Option<(u32, usize)> = None;
    for (index, raw) in text.lines().enumerate() {
        let words: Vec<&str> = (raw.split('#').next().unwrap_or(""))
            .split_whitespace()
            .collect();
        let wrong = |why: &str| format!("line {}: {why}: {raw}", index + 1);
        match (words.as_slice(), open) {
            (["repeat", count], None) => {
                let count = count.parse().map_err(|_| wrong("not a count"))?;
                open = Some((count, lines.len()));
            }
            (["repeat", ..], _) => return Err(wrong("repeat needs a count, and not in another")),
            (["end"], Some((count, from))) => {
                let round = lines.split_off(from);
                for _ in 0..count {
                    lines.extend_from_slice(&round);
                }
                open = None;
            }
            (["end"], None) => return Err(wrong("end without a repeat")),
            _ => lines.push((index, raw)),
        }
    }
    match open {
        Some(_) => Err("a repeat has no end".into()),
        None => Ok(lines),
    }
}

/// Parses a script into one step per frame.
pub fn parse(text: &str) -> Result<Vec<Step>, String> {
    let mut steps = Vec::new();
    // Names and the text they stand for, longest name first so that `$AB`
    // is never read as `$A` followed by a B.
    let mut names: Vec<(String, String)> = vec![("TMP".to_string(), temp_dir())];
    for (index, raw) in repeated(text)? {
        let mut line = raw.split('#').next().unwrap_or("").trim().to_string();
        if line.is_empty() {
            continue;
        }
        for (name, value) in &names {
            line = line.replace(&format!("${name}"), value);
        }
        let words: Vec<&str> = line.split_whitespace().collect();
        if let [name, "=", value @ ..] = words.as_slice() {
            names.retain(|(known, _)| known != name);
            names.push((name.to_string(), value.join(" ")));
            names.sort_by_key(|(name, _)| std::cmp::Reverse(name.len()));
            continue;
        }
        parse_line(&line, &mut steps)
            .map_err(|why| format!("line {}: {why}: {line}", index + 1))?;
    }
    Ok(steps)
}

fn parse_line(line: &str, steps: &mut Vec<Step>) -> Result<(), String> {
    let words: Vec<&str> = line.split_whitespace().collect();
    let numbers = |from: usize, count: usize| -> Result<Vec<f32>, String> {
        (from..from + count)
            .map(|i| {
                words
                    .get(i)
                    .ok_or("too few numbers")?
                    .parse::<f32>()
                    .map_err(|_| "not a number".to_string())
            })
            .collect()
    };
    let modifiers = |from: usize| -> Result<Modifiers, String> {
        let mut held = Modifiers::default();
        for word in words.iter().skip(from) {
            match *word {
                "middle" => {}
                "shift" => held.shift = true,
                "ctrl" => held.ctrl = true,
                "alt" => held.alt = true,
                _ => return Err(format!("unknown modifier {word}")),
            }
        }
        Ok(held)
    };
    let middle = words.contains(&"middle");
    let pointer = |phase, x, y, modifiers| Step::Pointer {
        phase,
        x,
        y,
        modifiers,
        menu: false,
        middle,
    };
    let barrel = |phase, x, y| Step::Pointer {
        phase,
        x,
        y,
        modifiers: Modifiers::default(),
        menu: true,
        middle: false,
    };
    match words[0] {
        "wait" => {
            let frames: u32 = words
                .get(1)
                .ok_or("wait needs a frame count")?
                .parse()
                .map_err(|_| "bad frame count")?;
            steps.extend((0..frames).map(|_| Step::Wait));
        }
        "rest" => {
            let seconds = words.get(1).and_then(|w| w.parse::<f64>().ok());
            let seconds = seconds.filter(|s| (0.0..=60.0).contains(s));
            steps.push(Step::Rest(seconds.ok_or("rest needs seconds, up to 60")?));
        }
        "together" => {
            let count: u32 = words
                .get(1)
                .ok_or("together needs a step count")?
                .parse()
                .map_err(|_| "bad step count")?;
            steps.push(Step::Together(count));
        }
        "lag" => {
            let ms = words
                .get(1)
                .ok_or("lag needs milliseconds")?
                .parse::<u32>()
                .map_err(|_| "bad milliseconds")?;
            steps.push(Step::Lag(ms));
        }
        "live" => match words.get(1) {
            Some(&"on") => steps.push(Step::Live(true)),
            Some(&"off") => steps.push(Step::Live(false)),
            _ => return Err("live needs on or off".into()),
        },
        "click" => {
            let p = numbers(1, 2)?;
            let held = modifiers(3)?;
            steps.push(pointer(PointerPhase::Down, p[0], p[1], held));
            steps.push(pointer(PointerPhase::Up, p[0], p[1], held));
            steps.push(Step::Wait);
        }
        "menu" => {
            // Opens the menu at the first point; lets go at the second, or
            // on the spot (which pins the menu open) when there is none.
            let from = numbers(1, 2)?;
            let to = if words.len() > 3 {
                numbers(3, 2)?
            } else {
                from.clone()
            };
            steps.push(barrel(PointerPhase::Down, from[0], from[1]));
            steps.push(Step::Wait);
            steps.push(barrel(PointerPhase::Move, to[0], to[1]));
            steps.push(Step::Wait);
            steps.push(barrel(PointerPhase::Up, to[0], to[1]));
            steps.push(Step::Wait);
        }
        "hover" => {
            let p = numbers(1, 2)?;
            steps.push(pointer(
                PointerPhase::Hover,
                p[0],
                p[1],
                Modifiers::default(),
            ));
        }
        "scroll" => {
            let p = numbers(1, 3)?;
            steps.push(pointer(
                PointerPhase::Hover,
                p[0],
                p[1],
                Modifiers::default(),
            ));
            steps.push(Step::Scroll(p[2]));
        }
        "drag" => {
            let p = numbers(1, 4)?;
            let (count, held) = match words.get(5).map(|w| w.parse::<u32>()) {
                Some(Ok(n)) => (n.max(1), modifiers(6)?),
                _ => (DRAG_STEPS, modifiers(5)?),
            };
            steps.push(pointer(PointerPhase::Down, p[0], p[1], held));
            for i in 1..=count {
                let t = i as f32 / count as f32;
                let (x, y) = (p[0] + (p[2] - p[0]) * t, p[1] + (p[3] - p[1]) * t);
                steps.push(pointer(PointerPhase::Move, x, y, held));
            }
            steps.push(pointer(PointerPhase::Up, p[2], p[3], held));
            steps.push(Step::Wait);
        }
        "press" | "move" | "release" => {
            let p = numbers(1, 2)?;
            let phase = match words[0] {
                "press" => PointerPhase::Down,
                "move" => PointerPhase::Move,
                _ => PointerPhase::Up,
            };
            steps.push(pointer(phase, p[0], p[1], modifiers(3)?));
        }
        "key" => {
            let chord = words.get(1).ok_or("key needs a chord")?;
            steps.push(Step::Key(chord_from(chord)?));
        }
        "keydown" => {
            let chord = words.get(1).ok_or("keydown needs a chord")?;
            steps.push(Step::KeyDown(chord_from(chord)?));
        }
        "keyup" => {
            let chord = chord_from(words.get(1).ok_or("keyup needs a key")?)?;
            steps.push(Step::KeyUp(chord.key));
        }
        "type" => {
            let text = words.get(1).ok_or("type needs text")?;
            steps.push(Step::Text(TextInput::Insert(text.to_string())));
            match words.get(2) {
                None => steps.push(Step::Text(TextInput::Submit)),
                Some(&"nosubmit") => {}
                Some(other) => return Err(format!("unknown option {other}")),
            }
        }
        "write" => {
            let text = line
                .strip_prefix("write")
                .map(str::trim)
                .filter(|text| !text.is_empty())
                .ok_or("write needs text")?;
            steps.push(Step::Text(TextInput::Insert(text.to_string())));
        }
        "command" => {
            words.get(1).ok_or("command needs an id")?;
            steps.push(Step::Command(words[1..].join(" ")));
        }
        "workspace" => steps.push(Step::Command(format!(
            "workspace.{}",
            words.get(1).ok_or("workspace needs an id")?
        ))),
        "resize" => {
            let size: Vec<u32> = words
                .iter()
                .skip(1)
                .map(|w| w.parse::<u32>().map_err(|_| "bad size".to_string()))
                .collect::<Result<_, _>>()?;
            match size[..] {
                [w, h] if w > 0 && h > 0 => steps.push(Step::Resize(w, h)),
                _ => return Err("resize needs a width and a height".into()),
            }
        }
        "probe" => steps.push(Step::Probe(
            words.get(1).ok_or("probe needs a name")?.to_string(),
        )),
        "value" => match words[1..] {
            [prim, attribute] => steps.push(Step::Value(prim.into(), attribute.into())),
            _ => return Err("value needs a mover or prim path and an attribute".into()),
        },
        "select" => steps.push(Step::Select(
            words.iter().skip(1).map(|w| w.to_string()).collect(),
        )),
        "put" if words[1..] == ["strokes"] => steps.push(Step::WriteStrokes),
        "keep" if words.get(1) == Some(&"points") => steps.push(Step::KeepPoints),
        "keep" if words.get(1) == Some(&"drawn") => steps.push(Step::KeepDrawn),
        "keep" if words.get(1) == Some(&"camera") => steps.push(Step::KeepCamera),
        "keep" if words.get(1) == Some(&"heat") => steps.push(Step::KeepHeat),
        "keep" => steps.push(Step::Keep(
            words.get(1).ok_or("keep needs a name")?.to_string(),
        )),
        "expect" => steps.push(Step::Expect(expectation(&words[1..])?)),
        "lap" => steps.push(Step::Lap(words.get(1).map(|w| w.to_string()))),
        "drawn" => steps.push(Step::Drawn(
            words.get(1).ok_or("drawn needs a name")?.to_string(),
        )),
        "took" => steps.push(Step::Took(
            words.get(1).ok_or("took needs a name")?.to_string(),
        )),
        "sample" => {
            let name = words.get(1).ok_or("sample needs a name")?;
            let p = numbers(2, 2)?;
            steps.push(Step::Sample(name.to_string(), p[0], p[1]));
        }
        "report" => steps.push(Step::Report),
        "save" => steps.push(Step::Save(
            words.get(1).ok_or("save needs a file")?.to_string(),
        )),
        "tap" => match words[1..] {
            [tool, what] => {
                for phase in [PointerPhase::Down, PointerPhase::Up] {
                    steps.push(Step::TapOn(tool.into(), what.into(), phase));
                }
                steps.push(Step::Wait);
            }
            _ => return Err("tap needs a tool and what to tap on it".into()),
        },
        "ask" => match words[1..] {
            [tool, what] => {
                for phase in [PointerPhase::Down, PointerPhase::Up] {
                    steps.push(Step::AskOn(tool.into(), what.into(), phase));
                    steps.push(Step::Wait);
                }
            }
            _ => return Err("ask needs a tool and what to ask about on it".into()),
        },
        "pull" => {
            let (Some(tool), Some(what)) = (words.get(1), words.get(2)) else {
                return Err("pull needs a tool, what to pull on it and how far".into());
            };
            let by = numbers(3, 2)?;
            let count = match words.get(5) {
                Some(word) => word
                    .parse::<u32>()
                    .map_err(|_| format!("not a count of steps: {word}"))?
                    .max(1),
                None => DRAG_STEPS,
            };
            let step = |phase, t: f32| Step::PullOn {
                tool: tool.to_string(),
                what: what.to_string(),
                phase,
                dx: by[0] * t,
                dy: by[1] * t,
            };
            steps.push(step(PointerPhase::Down, 0.0));
            for i in 1..=count {
                steps.push(step(PointerPhase::Move, i as f32 / count as f32));
            }
            steps.push(step(PointerPhase::Up, 1.0));
            steps.push(Step::Wait);
        }
        "hand" => steps.push(hand::parse_hand(&words[1..])?),
        "stroke" => hand::parse_stroke(&words[1..], steps)?,
        "lift" => steps.push(hand::parse_lift(&words[1..], PointerPhase::Up)?),
        "cancel" => steps.push(hand::parse_lift(&words[1..], PointerPhase::Cancel)?),
        "pinch" => hand::parse_pinch(&words[1..], steps)?,
        "film" => steps.push(hand::parse_film(&words[1..])?),
        "until" | "require" => steps.push(Step::Until(
            expectation(&words[1..])?,
            UNTIL_SECONDS,
            words[0] == "require",
        )),
        "stop" => steps.push(Step::Stop(expectation(&words[1..])?)),
        "scratch" => {
            let dir = words.get(1).ok_or("scratch needs a directory")?;
            under_temp(dir)?;
            steps.push(Step::Scratch(dir.to_string()));
        }
        "copy" => match words[1..] {
            [from, to] => {
                under_temp(to)?;
                steps.push(Step::Copy(from.into(), to.into()));
            }
            _ => return Err("copy needs a file and where to put it".into()),
        },
        "window" => match words.get(1) {
            Some(&"main") => steps.push(Step::Window(None)),
            Some(name) => steps.push(Step::Window(Some(
                ovrig_core::Panel::named(name).ok_or(format!("no panel named {name}"))?,
            ))),
            None => return Err("window needs a panel's name or main".into()),
        },
        "close" => {
            steps.push(Step::Close);
            steps.push(Step::Wait);
        }
        "shutdown" => match words.get(1) {
            Some(&"waits") => steps.push(Step::Shutdown(true)),
            Some(&"goes_on") => steps.push(Step::Shutdown(false)),
            _ => return Err("shutdown needs waits or goes_on".into()),
        },
        "closed" => steps.push(Step::Closed),
        "grab" => steps.push(Step::Grab),
        "drop" => steps.push(Step::Drop),
        "carry" => {
            let at: Vec<f32> = words
                .iter()
                .skip(1)
                .map(|w| w.parse::<f32>().map_err(|_| format!("bad fraction {w}")))
                .collect::<Result<_, _>>()?;
            match at[..] {
                [x, y] => steps.push(Step::Carry(x, y)),
                _ => return Err("carry needs where, as fractions of the main window".into()),
            }
        }
        other => return Err(format!("unknown command {other}")),
    }
    Ok(())
}

fn expectation(words: &[&str]) -> Result<Check, String> {
    let number = |word: &str| {
        word.parse::<f64>()
            .map_err(|_| format!("{word} is not a number"))
    };
    match words {
        ["same", name, within] => Ok(Check::Same(name.to_string(), number(within)?)),
        ["moved", name, least] => Ok(Check::Moved(name.to_string(), number(least)?)),
        ["at", name, x, y, z, rest @ ..] if rest.len() <= 1 => Ok(Check::At {
            name: name.to_string(),
            position: [number(x)?, number(y)?, number(z)?],
            tolerance: match rest.first() {
                Some(word) => number(word)?,
                None => 1e-3,
            },
        }),
        ["value", prim, attribute, value, rest @ ..] if rest.len() <= 1 => Ok(Check::Value {
            prim: prim.to_string(),
            attribute: attribute.to_string(),
            value: number(value)?,
            tolerance: match rest.first() {
                Some(word) => number(word)?,
                None => 1e-3,
            },
        }),
        ["selected", names @ ..] => Ok(Check::Selected(
            names.iter().map(|n| n.to_string()).collect(),
        )),
        ["framed"] => Ok(Check::Framed),
        ["lap", below] => Ok(Check::Lap(number(below)?)),
        ["points", "moved", least] => Ok(Check::PointsMoved(number(least)?)),
        ["stage", "moved", least] => Ok(Check::StageMoved(number(least)?)),
        ["stage", "same", within] => Ok(Check::StageSame(number(within)?)),
        ["points", "same", within] => Ok(Check::PointsSame(number(within)?)),
        ["heat", "changed", least] => Ok(Check::HeatChanged(number(least)?)),
        ["heat", "same"] => Ok(Check::HeatSame),
        ["heat", "on"] => Ok(Check::HeatOn(true)),
        ["heat", "off"] => Ok(Check::HeatOn(false)),
        ["worst", below] => Ok(Check::Worst(number(below)?)),
        ["commit", "away"] => Ok(Check::CommitAway),
        ["scene", "away"] => Ok(Check::SceneAway(true)),
        ["scene", "here"] => Ok(Check::SceneAway(false)),
        ["scene", "settled"] => Ok(Check::SceneSettled),
        ["live", "frames", least] => Ok(Check::LiveFrames(number(least)? as u64)),
        ["camera", "moved"] => Ok(Check::Camera(true)),
        ["camera", "same"] => Ok(Check::Camera(false)),
        ["ahead", prim, attribute, value, rest @ ..] if rest.len() <= 1 => Ok(Check::Ahead {
            prim: prim.to_string(),
            attribute: attribute.to_string(),
            value: number(value)?,
            tolerance: match rest.first() {
                Some(word) => number(word)?,
                None => 1e-3,
            },
        }),
        ["keys", frames @ ..] => Ok(Check::Keys(
            frames.iter().map(|f| number(f)).collect::<Result<_, _>>()?,
        )),
        // The play range defaults to the whole range.
        ["range", start, end, rest @ ..] if rest.is_empty() || rest.len() == 2 => {
            let range = [number(start)?, number(end)?];
            let play = match rest {
                [ps, pe] => [number(ps)?, number(pe)?],
                _ => range,
            };
            Ok(Check::Range(range, play))
        }
        ["cached", count] => Ok(Check::Cached(number(count)? as usize)),
        ["window", name, state] => Ok(Check::Window(
            ovrig_core::Panel::named(name).ok_or(format!("no panel named {name}"))?,
            match *state {
                "open" => WindowState::Open,
                "hidden" => WindowState::Hidden,
                "closed" => WindowState::Closed,
                "lifted" => WindowState::Lifted,
                other => {
                    return Err(format!(
                        "a window is open, hidden, closed or lifted, not {other}"
                    ))
                }
            },
        )),
        ["latency", below] => Ok(Check::Latency(number(below)?)),
        ["ours", p95, worst] => Ok(Check::Ours(number(p95)?, number(worst)?)),
        ["input", p95] => Ok(Check::Input(number(p95)?)),
        ["answer", below] => Ok(Check::Answer(number(below)?, false)),
        ["answer", below, "lift"] => Ok(Check::Answer(number(below)?, true)),
        ["drawn", "right"] => Ok(Check::DrawnRight),
        ["drawn", below] => Ok(Check::DrawnIn(number(below)?)),
        ["took", below] => Ok(Check::Took(number(below)?)),
        ["warmed", least] => Ok(Check::Warmed(number(least)? as u64)),
        ["notice", words @ ..] => Ok(Check::Notice(words.iter().map(|w| w.to_string()).collect())),
        ["file", path, how @ ("has" | "lacks"), words @ ..] if !words.is_empty() => Ok(
            Check::File(path.to_string(), *how == "has", words.join(" ")),
        ),
        ["tool", id, words @ ..] if !words.is_empty() => Ok(Check::Tool(
            id.to_string(),
            words.iter().map(|w| w.to_string()).collect(),
        )),
        ["colour", name, x, y, how, rest @ ..] if rest.len() <= 1 => Ok(Check::Colour {
            name: name.to_string(),
            x: number(x)? as f32,
            y: number(y)? as f32,
            same: match *how {
                "same" => true,
                "differs" => false,
                other => return Err(format!("colour needs same or differs, not {other}")),
            },
            tolerance: match rest.first() {
                Some(word) => word
                    .parse::<u8>()
                    .map_err(|_| format!("{word} is not 0 to 255"))?,
                None => 8,
            },
        }),
        _ => Err(
            "expect needs same, moved, at, value, selected, framed, keys, range, colour or lap"
                .into(),
        ),
    }
}

fn chord_from(text: &str) -> Result<KeyChord, String> {
    let mut parts: Vec<&str> = text.split('+').collect();
    let key = parts.pop().filter(|k| !k.is_empty()).ok_or("empty key")?;
    let mut chord = KeyChord::plain(&key.to_lowercase());
    for part in parts {
        match part {
            "shift" => chord.shift = true,
            "ctrl" => chord.ctrl = true,
            "alt" => chord.alt = true,
            _ => return Err(format!("unknown modifier {part}")),
        }
    }
    Ok(chord)
}

/// Whether a line's words have `word`, or have it not when it begins with `!`.
fn says(has: &[&str], word: &str) -> bool {
    match word.strip_prefix('!') {
        Some(not) => !has.contains(&not),
        None => has.contains(&word),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_script_checks_how_long_a_hand_waited() {
        let steps = parse(
            "expect ours 16 33\nexpect input 2\nexpect answer 33\nexpect answer 33 lift\n\
             expect took 100\ntap studio list\nkey ctrl+z",
        )
        .unwrap();
        let checks = [
            Check::Ours(16.0, 33.0),
            Check::Input(2.0),
            Check::Answer(33.0, false),
            Check::Answer(33.0, true),
            Check::Took(100.0),
        ];
        assert_eq!(steps[..5], checks.map(Step::Expect));
        let acts: Vec<_> = steps[5..].iter().map(Step::act).collect();
        assert_eq!(
            acts,
            [Some(Act::Press), Some(Act::Lift), None, Some(Act::Press)]
        );
        assert!(parse("expect ours 16").is_err());
        assert!(parse("expect answer 33 up").is_err());
    }

    #[test]
    fn lines_are_played_over_and_over() {
        let steps = parse("report\nrepeat 3 # times\nkey z\nlap a\nend\nreport").unwrap();
        assert_eq!(steps.len(), 8);
        assert_eq!(steps[1..3], steps[5..7]);
        assert_eq!(steps[7], Step::Report);
        for wrong in [
            "repeat 2\nreport",
            "end",
            "repeat x\nend",
            "repeat 2\nrepeat 2\nend",
            "rest",
            "rest -1",
        ] {
            assert!(parse(wrong).is_err(), "{wrong}");
        }
    }

    #[test]
    fn commands_expand_to_one_step_a_frame() {
        let steps =
            parse("wait 2\nclick 0.5 0.25 shift # pick\n\nkey ctrl+z\nreport\nsave a.ppm").unwrap();
        assert_eq!(steps.len(), 2 + 3 + 3);
        assert_eq!(steps[0], Step::Wait);
        match &steps[2] {
            Step::Pointer {
                phase,
                x,
                y,
                modifiers,
                ..
            } => {
                assert_eq!((*phase, *x, *y), (PointerPhase::Down, 0.5, 0.25));
                assert!(modifiers.shift && !modifiers.ctrl);
            }
            other => panic!("{other:?}"),
        }
        assert_eq!(
            steps[5],
            Step::Key(KeyChord {
                ctrl: true,
                ..KeyChord::plain("z")
            })
        );
        assert_eq!(steps[6], Step::Report);
        assert_eq!(steps[7], Step::Save("a.ppm".into()));
    }

    #[test]
    fn a_drag_moves_in_steps_and_ends_where_it_was_asked() {
        let steps = parse("drag 0 0 1 0.5 4 alt").unwrap();
        assert_eq!(steps.len(), 1 + 4 + 1 + 1);
        let Step::Pointer {
            phase,
            x,
            y,
            modifiers,
            ..
        } = &steps[4]
        else {
            panic!()
        };
        assert_eq!((*phase, *x, *y), (PointerPhase::Move, 1.0, 0.5));
        assert!(modifiers.alt);
        assert!(matches!(
            steps[5],
            Step::Pointer {
                phase: PointerPhase::Up,
                ..
            }
        ));
    }

    #[test]
    fn commands_workspaces_and_setup_steps() {
        let steps = parse(
            "command gizmo.rotate\nworkspace rig.rig\nresize 800 600\nprobe L_Hand\nselect a b",
        )
        .unwrap();
        assert_eq!(
            steps,
            vec![
                Step::Command("gizmo.rotate".into()),
                Step::Command("workspace.rig.rig".into()),
                Step::Resize(800, 600),
                Step::Probe("L_Hand".into()),
                Step::Select(vec!["a".into(), "b".into()]),
            ]
        );
        assert_eq!(
            parse("type 1.5").unwrap(),
            vec![
                Step::Text(TextInput::Insert("1.5".into())),
                Step::Text(TextInput::Submit)
            ]
        );
        assert_eq!(parse("type x nosubmit").unwrap().len(), 1);
        assert_eq!(
            parse("value L_Arm avars:ikfk").unwrap(),
            vec![Step::Value("L_Arm".into(), "avars:ikfk".into())]
        );
        assert!(parse("value L_Arm").is_err());
        assert_eq!(
            parse("keep a\nexpect same a 0.01\nexpect moved a 5\nexpect framed").unwrap(),
            vec![
                Step::Keep("a".into()),
                Step::Expect(Check::Same("a".into(), 0.01)),
                Step::Expect(Check::Moved("a".into(), 5.0)),
                Step::Expect(Check::Framed),
            ]
        );
        assert_eq!(
            parse("expect value /A/B x 2\nexpect value c y 0.5 0.1\nexpect selected\nexpect selected a b").unwrap(),
            vec![
                Step::Expect(Check::Value {
                    prim: "/A/B".into(),
                    attribute: "x".into(),
                    value: 2.0,
                    tolerance: 1e-3
                }),
                Step::Expect(Check::Value {
                    prim: "c".into(),
                    attribute: "y".into(),
                    value: 0.5,
                    tolerance: 0.1
                }),
                Step::Expect(Check::Selected(Vec::new())),
                Step::Expect(Check::Selected(vec!["a".into(), "b".into()])),
            ]
        );
        assert_eq!(
            parse("expect at w 1 2 3\nexpect at w 1 2 3 0.5").unwrap(),
            vec![
                Step::Expect(Check::At {
                    name: "w".into(),
                    position: [1.0, 2.0, 3.0],
                    tolerance: 1e-3
                }),
                Step::Expect(Check::At {
                    name: "w".into(),
                    position: [1.0, 2.0, 3.0],
                    tolerance: 0.5
                }),
            ]
        );
        assert!(parse("expect at w 1 2").is_err());
        assert_eq!(
            parse("R = /A/Rig\nRig2 = $R/Two\nprobe $Rig2\nvalue $R/B x # the rig's").unwrap(),
            vec![
                Step::Probe("/A/Rig/Two".into()),
                Step::Value("/A/Rig/B".into(), "x".into()),
            ]
        );
        for bad in [
            "expect",
            "expect same a",
            "expect moved a x",
            "expect value a b",
            "keep",
        ] {
            assert!(parse(bad).is_err(), "{bad}");
        }
        let wheel = parse("scroll 0.1 0.3 -3").unwrap();
        assert!(matches!(
            wheel[0],
            Step::Pointer {
                phase: PointerPhase::Hover,
                ..
            }
        ));
        assert_eq!(wheel[1], Step::Scroll(-3.0));
        assert!(parse("scroll 0.1 0.3").is_err());
        assert!(parse("resize 800").is_err());
        assert!(parse("resize 0 10").is_err());
    }

    #[test]
    fn a_menu_is_the_right_button_held_from_one_point_to_another() {
        let steps = parse("menu 0.5 0.5 0.5 0.4\nmenu 0.2 0.3").unwrap();
        let held: Vec<(PointerPhase, f32, f32, bool)> = steps
            .iter()
            .filter_map(|step| match step {
                Step::Pointer {
                    phase, x, y, menu, ..
                } => Some((*phase, *x, *y, *menu)),
                _ => None,
            })
            .collect();
        assert_eq!(
            held,
            vec![
                (PointerPhase::Down, 0.5, 0.5, true),
                (PointerPhase::Move, 0.5, 0.4, true),
                (PointerPhase::Up, 0.5, 0.4, true),
                (PointerPhase::Down, 0.2, 0.3, true),
                (PointerPhase::Move, 0.2, 0.3, true),
                (PointerPhase::Up, 0.2, 0.3, true),
            ]
        );
        assert!(parse("menu 0.5").is_err());
    }

    #[test]
    fn a_hand_sends_several_samples_a_frame_and_does_not_wait() {
        assert_eq!(
            parse("live on\ntogether 2\nlive off\nkeep points\nexpect points moved 1\nexpect points same 0.5").unwrap(),
            vec![
                Step::Live(true),
                Step::Together(2),
                Step::Live(false),
                Step::KeepPoints,
                Step::Expect(Check::PointsMoved(1.0)),
                Step::Expect(Check::PointsSame(0.5)),
            ]
        );
        assert_eq!(
            parse("expect stage moved 1\nexpect stage same 0\nput strokes\nwrite strokes").unwrap(),
            vec![
                Step::Expect(Check::StageMoved(1.0)),
                Step::Expect(Check::StageSame(0.0)),
                Step::WriteStrokes,
                Step::Text(TextInput::Insert("strokes".into())),
            ]
        );
        assert!(parse("live").is_err());
        assert!(parse("together").is_err());
    }

    #[test]
    fn a_weight_field_is_kept_and_checked_and_a_panel_is_pulled_by_name() {
        assert_eq!(
            parse("keep heat\nexpect heat changed 0.2\nexpect heat same\nexpect heat on\nexpect heat off")
                .unwrap(),
            vec![
                Step::KeepHeat,
                Step::Expect(Check::HeatChanged(0.2)),
                Step::Expect(Check::HeatSame),
                Step::Expect(Check::HeatOn(true)),
                Step::Expect(Check::HeatOn(false)),
            ]
        );
        let pull = |phase, dx: f32| Step::PullOn {
            tool: "weights".into(),
            what: "field:strength".into(),
            phase,
            dx,
            dy: 0.0,
        };
        assert_eq!(
            parse("pull weights field:strength -0.1 0 2").unwrap(),
            vec![
                pull(PointerPhase::Down, 0.0),
                pull(PointerPhase::Move, -0.05),
                pull(PointerPhase::Move, -0.1),
                pull(PointerPhase::Up, -0.1),
                Step::Wait,
            ]
        );
        assert!(parse("pull weights field:strength").is_err());
        assert!(parse("pull weights field:strength 0.1 0 many").is_err());
    }

    #[test]
    fn mistakes_name_their_line() {
        assert!(parse("wait 1\nclick 0.5")
            .unwrap_err()
            .starts_with("line 2"));
        assert!(parse("jump").unwrap_err().contains("unknown command"));
        assert!(parse("key shift+").is_err());
    }

    #[test]
    fn a_word_can_be_asked_to_be_absent() {
        let has = ["sample=0.59", "undo=6"];
        assert!(says(&has, "undo=6") && says(&has, "!sample=1.00"));
        assert!(!says(&has, "!undo=6") && !says(&has, "sample=1.00"));
    }
}
