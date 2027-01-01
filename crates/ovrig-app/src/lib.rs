//! The ovRig app, as a library the binary and its tests share.
//!
//! [`App`] wires the pieces: the scene, the session, the viewport over the
//! chosen renderer, the timeline and the workspace host. The [`shell`]
//! (feature `window`) owns the window: it turns platform events into
//! [`PointerSample`]s and [`KeyChord`]s, drives [`App::frame`] from the
//! clock and presents through the renderer's own window presenter
//! ([`App::present_window`]), or [`App::present`]'s pixels where there is
//! none. [`App::run_headless`]
//! drives frames without a window, which is what CI and the tests use.

use ovrig_core::{
    Commit, Cover, CoverAsk, Leave, Reading, Session, StageAsk, StageRequest, Stamp, Stamps, Step,
    TextReply, TextRequest,
};
use ovrig_input::{Action, Gesture, GestureRecognizer, InputMap, KeyChord, TextInput, QUIT};
use ovrig_overlay::DrawList;
use ovrig_render::{raster, Backend, Image, NativeWindow, PresentApi, PresentOptions};
use ovrig_scene::{Away, Landed, Left, Memo, NullScene, Recording, Scene, ShapesCopy, TakenBack};
use ovrig_timeline::Timeline;
use ovrig_tools::{preferences, remembered::Remembered, Brushed};
use ovrig_types::{
    BadRig, Change, Error, PointerPhase, PointerSample, PosePacket, Rect, Result, RigFault, Status,
};
use ovrig_viewport::Viewport;
use ovrig_workspace::{Host, MATERIALS};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

pub use ovrig_core::Panel;
pub use panels::{PanelInput, PanelWindow, Pulled};

#[cfg(feature = "window")]
mod chrome;
pub mod drawn;
mod fields;
pub mod hand;
pub mod icon;
#[cfg(feature = "window")]
#[allow(unsafe_code)]
mod native;
pub mod pace;
mod panels;
pub mod script;
#[cfg(feature = "window")]
pub mod shell;

/// Start-up options.
#[derive(Clone, Debug, PartialEq)]
pub struct Options {
    /// Root layer to open.
    pub layer: Option<String>,
    /// Requested backend.
    pub backend: Backend,
    /// Window size.
    pub size: (u32, u32),
    /// Starting workspace id.
    pub workspace: String,
    /// How the window is presented.
    pub present: Present,
    /// Wait for vertical blank when presenting on the GPU.
    pub vsync: bool,
    /// Close the window after timing this many frames (after a warm-up)
    /// and print the timings.
    pub window_frames: Option<u32>,
    /// Compare a GPU-presented frame with the CPU composite, then close.
    pub check_present: bool,
    /// Lend the scene to a thread of its own for the length of a drag that
    /// previews values, which evaluates the pose there ([`App::lends`]): a
    /// gizmo's drag of controls and a number of the avar panel. On unless
    /// `--no-pose-worker` or `OVRIG_POSE_WORKER=0` says otherwise.
    pub pose_worker: bool,
    /// Input to play into the window after the warm-up ([`script`]).
    pub script: Option<String>,
    /// How many pixels a point takes in the window (`--ui-scale`); by
    /// by default as many as the system gives its own points (2 on a Retina
    /// display).
    pub ui_scale: Option<f32>,
}

/// How the window shows the viewport.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Present {
    /// The renderer's GPU presenter with this API where it has one, else
    /// the CPU.
    Gpu(PresentApi),
    /// Copy every frame to the CPU and present it through softbuffer.
    Cpu,
}

impl Default for Options {
    fn default() -> Options {
        Options {
            layer: None,
            backend: Backend::platform_default(),
            size: (1600, 900),
            workspace: "animate".into(),
            present: Present::Gpu(PresentApi::Auto),
            vsync: true,
            window_frames: None,
            check_present: false,
            // On, unless it is turned off (--no-pose-worker, or
            // OVRIG_POSE_WORKER=0). A test asks for it in its options, or
            // has every drag of a run lent with OVRIG_TEST_POSE_WORKER.
            pose_worker: pose_worker_asked()
                .unwrap_or(!cfg!(test) || std::env::var_os("OVRIG_TEST_POSE_WORKER").is_some()),
            script: None,
            ui_scale: None,
        }
    }
}

impl Options {
    /// Parses `--layer`, `--backend`, `--size WxH`, `--workspace`,
    /// `--present gpu|d3d12|vulkan|metal|cpu`, `--no-vsync`, `--window-frames N` and
    /// `--check-present`, `--pose-worker`, `--script FILE` and `--ui-scale N`.
    pub fn parse(args: impl IntoIterator<Item = String>) -> std::result::Result<Options, String> {
        let mut options = Options::default();
        let mut args = args.into_iter();
        while let Some(arg) = args.next() {
            let mut value = || args.next().ok_or_else(|| format!("{arg} needs a value"));
            match arg.as_str() {
                "--layer" => options.layer = Some(value()?),
                "--backend" => {
                    options.backend = match value()?.as_str() {
                        "null" => Backend::Null,
                        "ovrtx" => Backend::Ovrtx,
                        "metal" => Backend::Metal,
                        other => return Err(format!("unknown backend {other}")),
                    }
                }
                "--size" => {
                    let text = value()?;
                    let (w, h) = text.split_once('x').ok_or("size is WIDTHxHEIGHT")?;
                    options.size = (
                        w.parse().map_err(|_| "bad width")?,
                        h.parse().map_err(|_| "bad height")?,
                    );
                }
                "--workspace" => options.workspace = value()?,
                "--present" => {
                    options.present = match value()?.as_str() {
                        "gpu" => Present::Gpu(PresentApi::Auto),
                        "d3d12" => Present::Gpu(PresentApi::D3D12),
                        "vulkan" => Present::Gpu(PresentApi::Vulkan),
                        "metal" => Present::Gpu(PresentApi::Metal),
                        "cpu" => Present::Cpu,
                        other => return Err(format!("unknown present mode {other}")),
                    }
                }
                "--no-vsync" => options.vsync = false,
                "--window-frames" => {
                    options.window_frames = Some(value()?.parse().map_err(|_| "bad frame count")?)
                }
                "--check-present" => options.check_present = true,
                "--pose-worker" => options.pose_worker = true,
                "--no-pose-worker" => options.pose_worker = false,
                "--script" => options.script = Some(value()?),
                "--ui-scale" => {
                    let scale: f32 = value()?.parse().map_err(|_| "bad ui scale")?;
                    if !(scale.is_finite() && (0.5..=4.0).contains(&scale)) {
                        return Err("the ui scale is between 0.5 and 4".into());
                    }
                    options.ui_scale = Some(scale);
                }
                other => return Err(format!("unknown argument {other}")),
            }
        }
        Ok(options)
    }
}

/// Writes an image as a binary PPM.
pub fn write_ppm(image: &Image, path: &str) -> std::io::Result<()> {
    use std::io::Write;
    let mut bytes = format!("P6\n{} {}\n255\n", image.width, image.height).into_bytes();
    for pixel in &image.pixels {
        bytes.extend_from_slice(&[(pixel >> 16) as u8, (pixel >> 8) as u8, *pixel as u8]);
    }
    std::fs::File::create(path)?.write_all(&bytes)
}

/// Height of the timeline pane.
pub const TIMELINE_HEIGHT: u32 = 96;

/// The scene and how its commits went, as the commit thread hands them
/// back.
struct Flight {
    scene: Box<dyn Scene + Send>,
    errand: Errand,
    authored: u64,
    /// What changed on the stage.
    changes: Vec<Change>,
    /// The stage flattened, for a renderer that has to be handed it again.
    usda: Option<Result<String>>,
}

/// What the scene was sent away for, and how that went.
#[derive(Default)]
struct Errand {
    landed: Vec<Landed>,
    /// How the File menu's request went, when that was the errand.
    stage: Option<(StageAsk, std::result::Result<(), String>)>,
    /// The stage's files as they are after that.
    stamps: Option<Stamps>,
    /// What the text editor asked and how it went, when that was.
    text: Option<(TextRequest, TextReply)>,
    /// The errand was leaving a live session.
    left_live: bool,
    /// The compile of the edits before is over, and what came of it.
    compiled: bool,
    taken_back: Option<TakenBack>,
    /// The scene that is back is another stage, which has taken the place
    /// of the one sent, and why that still has the edits let go of.
    opened: Option<(Arrival, Option<String>)>,
    /// How many undos that went with it were of those edits, and are done
    /// by that.
    told: u32,
}

/// A stage to put on show: what [`App::show`] needs beside the scene.
struct Arrival {
    bounds: Option<([f64; 3], [f64; 3])>,
    layer: String,
    since: std::time::Instant,
    asked: Option<StageAsk>,
    stamps: Stamps,
}

/// Drops from what waits the undos of steps that are gone without them, and
/// the redos of those undos: the scene would take back the step before in
/// their place. The last `gone` steps before the ones that `landed` were
/// taken back, and of those the scene has the ones it did not refuse.
fn forget_undos(waits: &mut Vec<ovrig_core::Commit>, gone: u32, landed: &[Landed]) {
    let mut stack = ovrig_scene::Stack::new(gone as usize);
    for one in landed {
        stack.step(&one.step, one.result.is_ok(), &one.left);
    }
    waits.retain(|commit| {
        let there = stack.there(&commit.step);
        stack.step(&commit.step, there, &[]);
        there
    });
}

/// The scene while it is away.
struct Flying {
    handle: std::thread::JoinHandle<Flight>,
    since: std::time::Instant,
    /// Raised when a hand wants the scene: the thread then leaves the
    /// reading ahead it does after the writing.
    wanted: Arc<AtomicBool>,
    /// What was asked of the stand-in that it could not do.
    left: Arc<Mutex<Left>>,
    /// Whether the stand-in has answers, so frames go on being drawn.
    recalls: bool,
    /// It writes files, which are not to be left half written.
    writes: bool,
    /// It is lent for a drag ([`App::launch_pose`]): the drag goes on with
    /// the stand-in, and the thread evaluates the values it leaves there.
    poses: bool,
    /// When it was first asked back, for the trace of a loan.
    called: std::cell::Cell<Option<std::time::Instant>>,
    /// What a loan passes besides values and poses.
    loan: Arc<Mutex<Loan>>,
    /// The drag it was lent for has ended, and its commits land where it
    /// is ([`App::release_on_loan`]).
    released: bool,
    /// Another stage comes back in place of the one sent.
    replaces: bool,
}

/// How often the device of a timing run reports (`OVRIG_DEVICE_HZ`), as the
/// time between two reports.
fn device_period() -> Option<std::time::Duration> {
    static PERIOD: std::sync::OnceLock<Option<std::time::Duration>> = std::sync::OnceLock::new();
    *PERIOD.get_or_init(|| {
        let hz = std::env::var("OVRIG_DEVICE_HZ").ok()?.parse::<f64>().ok()?;
        (hz > 0.0).then(|| std::time::Duration::from_secs_f64(1.0 / hz))
    })
}

/// Whether a loan says on stderr what it did (`OVRIG_POSE_LOG`).
fn pose_log() -> bool {
    std::env::var_os("OVRIG_POSE_LOG").is_some()
}

/// Whether each pose of a drag says when it was taken, made and on screen
/// (`OVRIG_POSE_TIMES`), each counted from when the hand gave its values.
fn pose_times() -> bool {
    static LOG: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *LOG.get_or_init(|| std::env::var_os("OVRIG_POSE_TIMES").is_some())
}

/// An evaluation of a drag's pose that takes longer than this is said so:
/// the pose is then well behind the hand, whose handles stay with it.
const POSE_LATE_MS: f64 = 50.0;

/// What a scene that is away has of where it came from.
struct Home {
    wanted: Arc<AtomicBool>,
    left: Arc<Mutex<Left>>,
    loan: Arc<Mutex<Loan>>,
}

/// What OVRIG_POSE_WORKER says of lending the scene in a drag, which is on
/// when nothing is said: 0 turns it off and anything else on, as
/// --no-pose-worker and --pose-worker do, which come after it. A test goes
/// by its own options.
fn pose_worker_asked() -> Option<bool> {
    let asked = std::env::var_os("OVRIG_POSE_WORKER").filter(|_| !cfg!(test))?;
    Some(asked != "0")
}

/// What goes between this thread and the one a scene is lent to
/// ([`App::launch_pose`]), besides the values and the poses.
#[derive(Default)]
struct Loan {
    /// The drag has ended: the commits it made, for that thread to land
    /// once it has shown the last pose. It need not come home first.
    after: Option<Vec<Commit>>,
    /// What the wires ask ([`CoverAsk`]), and the newest answer.
    cover_ask: Option<CoverAsk>,
    cover: Option<Cover>,
    /// A question of theirs is out and not answered yet: no other is put.
    asking: bool,
    /// What the scene refused there, to be said when it is back.
    failed: Vec<String>,
    /// That thread panicked, and why. It caught it and gave the scene
    /// back: nothing is lent again in this run of the app.
    broke: Option<String>,
    /// The commits were taken to land: a panic from here on may have left
    /// them half on the stage.
    landing: bool,
    /// A test has it panic at its next pose, or once the drag has ended,
    /// before its commits land.
    trip: bool,
    trip_after: bool,
}

/// OVRIG_POSE_PANIC=N has the thread a scene is lent to panic at its Nth
/// pose, in every loan: to see that the scene comes back and can be saved.
fn pose_panic_at() -> Option<u32> {
    std::env::var("OVRIG_POSE_PANIC").ok()?.parse().ok()
}

impl Home {
    /// Whether it is wanted back.
    fn calls(&self) -> bool {
        self.wanted.load(Ordering::Relaxed)
    }

    /// Says which segments of the wires the character hides in the pose the
    /// scene stands at, which is of the values of that number: before the
    /// pose is shown, so the two are never of different poses.
    ///
    /// `worlds` has where the poses made so far put each control, as the
    /// window has it of them. A control none of them moved is asked of the
    /// scene once and kept: asking for every wire's took several times as
    /// long as a pose, and no pose was made meanwhile.
    fn cover(&self, scene: &mut dyn Scene, number: u64, ask: &CoverAsk, worlds: &mut Worlds) {
        let placing = std::time::Instant::now();
        let middles = ask.middles(|c| {
            if let Some(world) = worlds.get(&c) {
                return Some(*world);
            }
            let world = scene.control_frame(c).ok()?.world;
            worlds.insert(c, world);
            Some(world)
        });
        let Some(middles) = middles else {
            return;
        };
        let placed = placing.elapsed().as_secs_f64() * 1e3;
        let began = std::time::Instant::now();
        let hidden = scene.touch_occluded(ask.eye, &middles);
        if pose_times() {
            let took = began.elapsed().as_secs_f64() * 1e3;
            let wires = ask.lines.len();
            eprintln!(
                "ovrig: the covering of pose {number} made in {took:.2} ms, \
                 its {wires} wires placed in {placed:.2} ms"
            );
        }
        if let Ok(mut loan) = self.loan.lock() {
            loan.cover = Some(Cover {
                number,
                eye: ask.eye,
                hidden,
            });
        }
    }

    /// Has a pose shown before it is back.
    fn show(&self, pose: PosePacket) {
        self.show_of(pose, None, None);
    }

    /// The same, of the values of that number, which the hand gave at
    /// `given`.
    fn show_of(&self, pose: PosePacket, given: Option<std::time::Instant>, number: Option<u64>) {
        if let Ok(mut left) = self.left.lock() {
            left.pose = Some(pose);
            left.pose_given = given.or(left.pose_given);
            left.pose_number = number.or(left.pose_number);
        }
    }
}

/// Where the poses of a loan have put the controls.
type Worlds = std::collections::HashMap<ovrig_types::PathId, ovrig_types::Matrix4>;

/// Opens the stage in a file. A test puts a stand-in here.
type Opener = fn(&str) -> Result<Box<dyn Scene + Send>>;

/// A stage that is open, and the box around what it draws.
struct Opened {
    scene: Box<dyn Scene + Send>,
    bounds: Option<([f64; 3], [f64; 3])>,
    /// It shares layers with the stage on show, and has the unsaved edits
    /// in them which the user let go of. It is not made ready then.
    edited: bool,
    /// The files it was read from.
    stamps: Stamps,
}

/// Opens the stage in `layer`, and notes the files it was read from. `shown`
/// are those of the stage on show.
fn open_noted(
    opener: Opener,
    layer: &str,
    shown: &Stamps,
) -> Result<(Box<dyn Scene + Send>, Stamps)> {
    let reading = Reading::begin(layer);
    let mut scene = opener(layer)?;
    let files = scene.file_layers();
    let files = files.iter().map(|l| (l.path.as_str(), l.root));
    let stamps = reading.end(files, shown);
    Ok((scene, stamps))
}

impl Opened {
    /// Begins the rigs' compile and reads the lists, on the thread the
    /// stage was opened on: the first question about them would do it on
    /// the one that draws.
    fn ready(mut scene: Box<dyn Scene + Send>, stamps: Stamps) -> Opened {
        // Where the session begins: what is read at no time yet, the first
        // frame would read again.
        let session = Session::new(scene.time_range().working());
        let _ = scene.set_time(session.time());
        scene.settle(&|| false);
        let bounds = scene.bounds();
        // The meshes stand at rest until the rig is compiled.
        scene.drawn_meshes();
        scene.read_first();
        Opened {
            scene,
            bounds,
            edited: false,
            stamps,
        }
    }
}

/// A stage being opened on a thread of its own.
struct Opening {
    handle: std::thread::JoinHandle<Result<Opened>>,
    /// The file it is in.
    layer: String,
    since: std::time::Instant,
    /// The File menu's request and what it says of unsaved edits
    /// ([`StageRequest::Open`]). None for the stage the app starts with,
    /// which nobody waits to be answered about.
    asked: Option<(StageAsk, u64)>,
}

/// Input that arrived while the scene was away, to play when it is back.
enum Held {
    Pointer(PointerSample),
    Gesture(Gesture),
    Key(KeyChord),
    Text(TextInput),
    Scroll(f32),
    Command(String),
    Panel(Panel, PanelInput),
}

impl Held {
    /// Whether what comes after it waits behind it: where a pointer rested
    /// on the way is of no use later.
    fn first(&self) -> bool {
        !matches!(self, Held::Gesture(Gesture::Hover { .. }))
    }
}

/// What has become of the commits tools left on the session's outbox.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CommitLog {
    /// Transactions applied, away from the thread that draws.
    pub landed: u64,
    /// Transactions the scene refused.
    pub refused: u64,
    /// Frames presented from the last pose while the scene was away.
    pub held_frames: u64,
    /// Those of them drawn anew, with the camera, the panels and the
    /// overlay as they then were, and not the last one again.
    pub live_frames: u64,
    /// What those frames asked that nothing had been said to.
    pub missed: u64,
    /// The longest the scene was away, in seconds.
    pub longest: f64,
    /// How many times the scene was lent for a drag's poses.
    pub lent: u64,
    /// Drags that ended while lent whose commits landed on the thread that
    /// had the scene, with no way home in between.
    pub ended_lent: u64,
    /// Times a scene lent for a drag was called home by the app itself
    /// ([`App::call_home`]): no drag that may be lent was in hand any more,
    /// a frame or the release asked the stand-in what it could not say, or
    /// a step needed the scene. A release that lands where the scene is,
    /// is none of them.
    pub called_home: u64,
    /// Frames after a lent drag's release that were not put on screen
    /// because the scene had not said yet where things are in the new
    /// pose: the frame before stood for each.
    pub kept_back: u64,
}

/// The end of a drag for a camera that is turned: it stays where it is, also
/// when the platform took the contact away.
fn ended(gesture: Gesture) -> Gesture {
    match gesture {
        Gesture::DragLost { device, point } => Gesture::DragEnd { device, point },
        other => other,
    }
}

/// How long shapes are kept ready once the brush for them is away and their
/// mesh no longer selected, in seconds: the rig they are on is as large as the
/// scene's.
const KEEP_SHAPES: f64 = 30.0;

/// The most a frame spends copying the rig for a shape that is sculpted next,
/// in milliseconds. Some steps of it take a few more.
const COPY_BUDGET_MS: f64 = 3.0;

/// The most a frame spends sampling inputs for the background workers that
/// warm the frames around the playhead, in milliseconds.
const WARM_BUDGET_MS: f64 = 2.0;

/// While playing, a frame that has taken longer than this by the time it
/// would sample, in milliseconds, samples nothing: it had its own pose to
/// work out, and one sample is several milliseconds that cannot be cut short.
const WARM_ROOM_MS: f64 = 6.0;

/// Preparing the rigs for those workers in less than this, in milliseconds,
/// is not felt: a press that comes meanwhile is answered in the next frame.
const WARM_UNFELT_MS: f64 = 16.0;

/// How long the pointer and the keys have to be still before the scene is
/// taken away for work nobody asked for, in seconds.
const STILL_SECONDS: f64 = 0.5;

/// How long input may wait for the scene before it is said that it does, in
/// seconds: the scene is mostly back sooner, and a word then only flickers.
const WAIT_SECONDS: f64 = 0.5;

/// How long a note about a declined input stays up, in seconds.
pub const NOTICE_SECONDS: f64 = 5.0;

/// How long a note stays on show.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Until {
    /// Until it is taken down.
    Gone,
    /// It has been drawn this often. Its time begins with the second
    /// frame: the first can be long, as a new stage's is, and nobody has
    /// seen the note before it ends.
    Shown(u32),
    /// Until this time of the clock.
    Clock(f64),
    /// For as long as input waits for the scene.
    Turned,
    /// Until the rig it is about evaluates.
    Mended,
}

/// A declined input's message as the viewport shows it: the reason
/// without the status and the calls it came through, cut to one line.
fn notice_text(error: &str) -> String {
    let mut text = error.to_string();
    for lead in [
        "InvalidArgument: ",
        "NotFound: ",
        "Error: ",
        "commit: ",
        "edit: ",
    ] {
        text = text.replace(lead, "");
    }
    // A path is its last prim and property: the rest is in the log.
    text = text
        .split(' ')
        .map(|word| match word.rsplit_once('/') {
            Some((_, last)) if word.starts_with('/') => last,
            _ => word,
        })
        .collect::<Vec<_>>()
        .join(" ");
    if text.chars().count() > 150 {
        text = text.chars().take(147).collect::<String>() + "...";
    }
    text
}

/// Why nothing moves, or a mesh does not, in the words of whoever has to mend
/// it.
fn bad_rig_text(scene: &dyn Scene, bad: &BadRig) -> String {
    let name = |id| {
        let path = scene.path_text(id).unwrap_or_default();
        path.rsplit('/').next().unwrap_or_default().to_string()
    };
    let what = match bad.stands {
        true => "the rig can't move",
        false => "the mesh doesn't follow the rig",
    };
    match bad.fault {
        RigFault::SkinWeights { mesh, points } => {
            let which = match points {
                1 => "1 point has".to_string(),
                _ => format!("{points} points have"),
            };
            let mesh = name(mesh);
            format!("{mesh}: {which} invalid skin weights, so {what} until they are fixed")
        }
        RigFault::SkinJoints { mesh, points } => {
            let which = match points {
                1 => "1 point is".to_string(),
                _ => format!("{points} points are"),
            };
            let mesh = name(mesh);
            format!("{mesh}: {which} bound to joints the skin doesn't have, so {what}")
        }
        RigFault::SkinCount { mesh } => {
            let mesh = name(mesh);
            format!("{mesh}: the skin weights don't fit the number of points, so {what}")
        }
        RigFault::Mover { mover } => {
            let reason = bad.reason.trim_end_matches(';');
            notice_text(&format!(
                "{}: The rig does without it. {reason}",
                name(mover)
            ))
        }
        RigFault::Other { mesh } => {
            let of = name(if mesh.0 == 0 { bad.rig } else { mesh });
            let reason = bad.reason.trim_end_matches(';');
            let mut said = what.to_string();
            said[..1].make_ascii_uppercase();
            notice_text(&format!("{of}: {said}. {reason}"))
        }
    }
}

/// The running app.
pub struct App {
    /// The scene. While a commit has it this is a stand-in that knows
    /// nothing ([`App::busy`]).
    pub scene: Box<dyn Scene + Send>,
    /// The commit thread, while the scene is with it.
    flight: Option<Flying>,
    /// Whether a drag that previews values has the scene lent to a thread
    /// that evaluates them ([`App::launch_pose`]).
    pose_worker: bool,
    /// The drag under way asked the stand-in what it could not say, so the
    /// scene stays here for the rest of it.
    loan_spent: bool,
    /// Whether a pose of the drag in hand was made here. Its first is:
    /// the frame after a press shows it, where a scene lent at once has
    /// its first pose on screen a frame or two later.
    posed_here: bool,
    /// The last number given to values left with a stand-in.
    numbered: u64,
    /// How many contacts dragged when [`App::net`] last looked.
    drags: usize,
    /// When the hand last moved, when it gave the values of the pose that
    /// is being drawn, and how long after that each pose of a drag was on
    /// screen, in milliseconds, since [`App::take_freshness`].
    moved_at: Option<std::time::Instant>,
    moved_last: Option<std::time::Instant>,
    fresh: Option<std::time::Instant>,
    freshness: Vec<f64>,
    moves: u32,
    /// The poses of a drag shown since then, and when the hand gave the
    /// values of the last of them.
    fresh_poses: u32,
    fresh_before: Option<std::time::Instant>,
    held: Vec<Held>,
    /// What was held when a panel came up that everything waits behind: it is
    /// for what lies under that, and played once that is gone.
    aside: Vec<Held>,
    /// Such a panel is on show, and what is held is for it.
    behind: bool,
    /// The user has asked to close twice, and a hand still down is not waited
    /// for.
    insisted: bool,
    /// The tool with a stroke it began without the scene, and what draws it.
    going: Option<(&'static str, ovrig_types::PointerDevice)>,
    /// What a hand does on a text field.
    fields: fields::FieldHands,
    /// Text is copied to the system's clipboard and pasted from it. Off, it
    /// stays in the app: a script leaves what the user has copied alone.
    pub system_clipboard: bool,
    /// What drags on the timeline.
    scrubs: Option<ovrig_types::PointerDevice>,
    /// The contacts that are down and a tool's own, and whose.
    claimed: Vec<((ovrig_types::PointerDevice, u32), &'static str)>,
    /// The scene's count of edits made on this thread, as of when it left.
    authored: u64,
    /// The edits the commit threads have made.
    authored_away: u64,
    /// This thread's edits to the stages open before this one.
    authored_before: u64,
    /// The stage the File menu asked for, while it loads.
    opening: Option<Opening>,
    /// The stage on show has just come and is not drawn yet.
    swapped: bool,
    /// Whether the stage the app was started with is still to come or its
    /// rigs to be compiled.
    starting: bool,
    /// How a stage is opened.
    pub opener: Opener,
    backend: Backend,
    /// The window the renderer presents into, to give the next stage's.
    window: Option<(NativeWindow, PresentOptions)>,
    /// How much longer every errand of the scene's takes than it has to, for
    /// a test or a script to stand in for a heavy stage.
    pub lag: std::time::Duration,
    /// For a test: the next gesture is let through to a tool that is not
    /// ready for it, as when that changes right after it was asked.
    #[cfg(test)]
    let_through: bool,
    /// Frames the scene's background workers have delivered.
    warmed: u64,
    commits: CommitLog,
    /// Session state.
    pub session: Session,
    /// How the view is set, kept for the next run.
    remembered: Option<Remembered>,
    /// The viewport pane.
    pub viewport: Viewport,
    /// The timeline pane.
    pub timeline: Timeline,
    // What the key lane shows of the selection.
    key_lane: ovrig_tools::key_shift::LaneKeys,
    /// A handle was just given back for a tap on what lies beneath it.
    through: bool,
    /// The contact that is on one of the timeline's buttons.
    transport: Option<(ovrig_types::PointerDevice, u32)>,
    /// How far the keys a drag on the timeline has in hand are shown gone.
    key_preview: Option<f64>,
    /// The thread that frees the rig shapes were sculpted on.
    freeing: Option<std::thread::JoinHandle<()>>,
    /// What was selected when a brush for points was last up, and when that
    /// was, or it still was selected.
    shapes_of: Option<ovrig_types::PathId>,
    shapes_seen: f64,
    /// The workspaces and tools.
    pub host: Host,
    recognizer: GestureRecognizer,
    /// The touch settings the recognizer and the input map go by.
    touch_set: ovrig_core::touch::TouchSettings,
    /// Where the pointer last was, which is where the wheel scrolls.
    pointer_at: ovrig_types::Vec2,
    /// When the pointer, the wheel or a key was last heard from.
    touched_at: f64,
    input_map: InputMap,
    /// Why the requested renderer was not used, for the status corner.
    pub renderer_note: Option<String>,
    /// Pixels to a point in the window ([`App::set_ui_scale`]).
    ui_scale: f32,
    /// The app's room: the window under the strip.
    size: (u32, u32),
    view_image: Image,
    timeline_list: DrawList,
    /// The strip the shell draws across the window's top, over the app's
    /// room, in window pixels, and how high it is: none, headless.
    strip: DrawList,
    strip_height: u32,
    /// What is drawn over the window: the strip, and the timeline moved
    /// under it.
    chrome_list: DrawList,
    chrome_changes: u64,
    /// Whether drawing the timeline again would leave the window's pixels as
    /// they are.
    timeline_rests: bool,
    /// The last input the app declined and when the note about it goes.
    notice: Option<(String, Until)>,
    /// The note is a tool's word on what it did, not a refusal.
    notice_calm: bool,
    /// The time of the clock since when the scene has been away, or input
    /// has waited for something else. A loan for a drag does not count.
    waits_since: Option<f64>,
    /// The rig that does not evaluate, and what is said of it.
    bad_rig: Option<(BadRig, String)>,
    clock: f64,
    /// Marks where fingers and pens are, once it is asked to.
    touches: hand::Touches,
    /// The panels in windows of their own, as the app keeps them.
    panels: std::collections::BTreeMap<Panel, panels::PanelView>,
    /// A panel's window carried over the main one: where the panel would
    /// dock, and how strongly to show it.
    dock_hint: Option<(Panel, f32)>,
    /// A docked panel's grip the pointer holds in the main window.
    grip: Option<panels::GripHold>,
}

fn timeline_rect(width: u32, height: u32) -> Rect {
    let view_height = view_height(height);
    Rect::from_xywh(
        0.0,
        view_height as f32,
        width as f32,
        height.saturating_sub(view_height) as f32,
    )
}

/// Why a stage is not opened over edits nobody let go of.
const EDITED: &str = "The stage has been edited since: open again to save or discard that";

/// Closes a stage, which takes a while, away from this thread.
fn close_beside(scene: Box<dyn Scene + Send>) {
    let _ = std::thread::Builder::new()
        .name("ovrig-close".into())
        .spawn(move || drop(scene));
}

/// What a key does on a panel that everything waits behind, as a command
/// for the panel's tool.
fn on_a_question(chord: &KeyChord) -> Option<&'static str> {
    if chord.ctrl || chord.alt {
        return None;
    }
    match (chord.key.as_str(), chord.shift) {
        ("escape", _) => Some("dismiss"),
        ("enter", _) => Some("answer.enter"),
        ("right", _) | ("tab", false) => Some("answer.next"),
        ("left", _) | ("tab", true) => Some("answer.previous"),
        _ => None,
    }
}

/// The end of a drag held without one: the rest of it went elsewhere.
fn unended(held: &[Held]) -> Option<Held> {
    let mut going = None;
    for held in held {
        match held {
            Held::Gesture(Gesture::DragBegin { device, point, .. }) => {
                going = Some((*device, *point));
            }
            Held::Gesture(Gesture::Drag { device, point }) => {
                going = going.map(|_| (*device, *point));
            }
            Held::Gesture(Gesture::DragEnd { .. } | Gesture::DragLost { .. } | Gesture::Cancel) => {
                going = None
            }
            _ => {}
        }
    }
    going.map(|(device, point)| Held::Gesture(Gesture::DragEnd { device, point }))
}

/// What of the input made while a stage loaded is for that stage: all but
/// what was for the panels of the one before, over which it was pressed or
/// typed. A contact that was down before then is no press on the new one.
fn for_the_next(held: Vec<Held>, panels: &[ovrig_types::Rect], modal: bool) -> Vec<Held> {
    let mut down = std::collections::HashSet::new();
    let ours = |held: &Held| match held {
        Held::Pointer(sample) => {
            let contact = (sample.device, sample.contact);
            match sample.phase {
                PointerPhase::Hover => true,
                PointerPhase::Down => {
                    let theirs = panels.iter().any(|panel| panel.contains(sample.position));
                    !theirs && down.insert(contact)
                }
                PointerPhase::Move => down.contains(&contact),
                PointerPhase::Up | PointerPhase::Cancel => down.remove(&contact),
            }
        }
        Held::Key(_) => !modal,
        Held::Scroll(_) | Held::Command(_) => true,
        Held::Gesture(_) | Held::Text(_) | Held::Panel(..) => false,
    };
    held.into_iter().filter(ours).collect()
}

fn view_height(height: u32) -> u32 {
    height.saturating_sub(TIMELINE_HEIGHT).max(1)
}

fn open_scene(layer: Option<&str>) -> Result<Box<dyn Scene + Send>> {
    match layer {
        #[cfg(feature = "native-scene")]
        Some(layer) => Ok(Box::new(ovrig_scene::NativeScene::open(layer)?)),
        #[cfg(not(feature = "native-scene"))]
        Some(_) => Err(ovrig_types::Error::new(
            ovrig_types::Status::Unavailable,
            "opening a stage needs the `native-scene` feature (an OpenUSD build of the C++ tree)",
        )),
        None => Ok(Box::new(NullScene::new())),
    }
}

impl App {
    /// Builds the app with its stage open.
    pub fn new(options: &Options) -> Result<App> {
        let layer = options.layer.as_deref();
        let opener: Opener = match layer {
            Some(_) => |layer| open_scene(Some(layer)),
            None => |_| open_scene(None),
        };
        let layer = layer.unwrap_or("");
        let (scene, stamps) = open_noted(opener, layer, &Stamps::default())?;
        let mut app = App::with(options, scene, layer)?;
        app.session.stamps = stamps;
        Ok(app)
    }

    /// Builds the app with nothing on show yet and its stage on the way, on a
    /// thread of its own: a window can draw at once. The rigs are compiled
    /// after that, behind what the stage lists.
    pub fn start(options: &Options) -> Result<App> {
        App::start_by(options, |layer| open_scene(Some(layer)))
    }

    fn start_by(options: &Options, opener: Opener) -> Result<App> {
        let Some(layer) = options.layer.clone() else {
            return App::new(options);
        };
        let nothing = Box::new(ovrig_scene::Nothing);
        let mut app = App::with(options, nothing, "")?;
        let name = layer.rsplit(['/', '\\']).next().unwrap_or(&layer);
        app.notice = Some((format!("Opening {name}\u{2026}"), Until::Gone));
        app.notice_calm = true;
        app.starting = true;
        app.opener = opener;
        app.open_beside(layer, None)?;
        Ok(app)
    }

    /// Has the view as the user last had it, and keeps what they change.
    pub fn remember(&mut self, remembered: Remembered) {
        remembered.restore(&mut self.session);
        self.remembered = Some(remembered);
    }

    /// Whether a stage is on its way and not in the window yet.
    pub fn opens(&self) -> bool {
        self.opening.is_some()
    }

    /// Whether the stage the app was started with is not yet posed.
    pub fn starting(&self) -> bool {
        self.starting
    }

    fn with(options: &Options, scene: Box<dyn Scene + Send>, layer: &str) -> Result<App> {
        let (width, height) = options.size;
        let view_height = view_height(height);
        let (renderer, renderer_note) =
            ovrig_render::open(options.backend, width, view_height, layer);
        let mut session = Session::new(scene.time_range().working());
        let mut host = Host::new(scene.as_ref())?;
        host.switch(&mut session, &options.workspace)?;
        session.materials_offered = renderer.takes_solids();
        session.ghosts_offered = renderer.draws_ghosts();
        let timeline = Timeline::new(timeline_rect(width, height));
        let mut viewport = Viewport::new(renderer, width, view_height);
        viewport.frame_first_pose = !layer.is_empty();
        viewport.stage_comes = true;
        Ok(App {
            scene,
            flight: None,
            pose_worker: options.pose_worker,
            loan_spent: false,
            posed_here: false,
            numbered: 0,
            drags: 0,
            moved_at: None,
            moved_last: None,
            fresh: None,
            freshness: Vec::new(),
            moves: 0,
            fresh_poses: 0,
            fresh_before: None,
            held: Vec::new(),
            aside: Vec::new(),
            behind: false,
            insisted: false,
            going: None,
            scrubs: None,
            claimed: Vec::new(),
            transport: None,
            through: false,
            authored: 0,
            authored_away: 0,
            authored_before: 0,
            opening: None,
            swapped: false,
            starting: false,
            opener: |layer| open_scene(Some(layer)),
            backend: options.backend,
            window: None,
            lag: std::time::Duration::ZERO,
            #[cfg(test)]
            let_through: false,
            warmed: 0,
            commits: CommitLog::default(),
            session,
            remembered: None,
            viewport,
            timeline,
            key_lane: Default::default(),
            key_preview: None,
            freeing: None,
            shapes_of: None,
            shapes_seen: 0.0,
            host,
            recognizer: GestureRecognizer::default(),
            pointer_at: ovrig_types::Vec2::new(0.0, 0.0),
            touched_at: 0.0,
            input_map: InputMap::default(),
            touch_set: Default::default(),
            renderer_note,
            ui_scale: 1.0,
            size: (width, height),
            view_image: Image::default(),
            timeline_list: DrawList::default(),
            strip: DrawList::default(),
            strip_height: 0,
            chrome_list: DrawList::default(),
            chrome_changes: 0,
            timeline_rests: false,
            notice: None,
            notice_calm: false,
            waits_since: None,
            bad_rig: None,
            clock: 0.0,
            touches: hand::Touches::default(),
            panels: Default::default(),
            dock_hint: None,
            fields: fields::FieldHands::default(),
            system_clipboard: false,
            grip: None,
        })
    }

    /// Whether the scene is away with a commit. Input is then held and
    /// frames show the last pose; [`App::frame`] takes the scene back
    /// when the commit is done, without waiting for it.
    pub fn busy(&self) -> bool {
        self.flight.is_some()
    }

    /// What has become of the commits so far.
    pub fn commit_log(&self) -> CommitLog {
        self.commits
    }

    /// How many times this thread has written to the stage: the scene's
    /// count without the commits applied away from it. A drag should end
    /// without raising it.
    pub fn authored_here(&self) -> u64 {
        if self.busy() {
            self.authored
        } else {
            self.scene.authored() - self.authored_away + self.authored_before
        }
    }

    /// Whether nothing is on its way to the stage: no commit waits for the
    /// frame that sends it, and none is away or being compiled. One that waits for a hand to
    /// let go is not on its way yet.
    pub fn settled(&self) -> bool {
        !self.busy()
            && !self.scene.compiling()
            && (self.session.outbox.is_empty() || self.in_hand())
    }

    /// Whether a drag the tools have is under way. The scene stays while
    /// one is: it previews what the hand does. One that waits for the scene
    /// has it do nothing yet, and what it waits for has to get there.
    fn in_hand(&self) -> bool {
        let waits = |held: &Held| matches!(held, Held::Gesture(Gesture::DragBegin { .. }));
        self.recognizer.dragging() && !self.viewport.steering() && !self.held.iter().any(waits)
            || self.panels_in_hand()
    }

    /// Has the compiled rig copied, a little a frame, for the first shape that
    /// is sculpted: while the hand is still in a rigging workspace, of the mesh
    /// that is selected or whose shapes are, and in any frame once a shape is
    /// in hand and waits for it. Compiling it instead takes seconds.
    fn copy_for_shapes(&mut self) {
        let rests = self.session.workspace.starts_with("rig.")
            && self.is_still()
            && !self.recognizer.pressed()
            && !self.session.playing;
        let lead = self.session.selection.lead().filter(|_| rests);
        let copy = self.scene.shapes_copy(lead, COPY_BUDGET_MS);
        // Kept as long as one a brush had made, not made again and again.
        if lead.is_some() && copy != ShapesCopy::None {
            (self.shapes_of, self.shapes_seen) = (lead, self.clock);
        }
    }

    /// Lets go of the rig that sculpted shapes are measured on, some time
    /// after the last brush for one. A brush has it compiled when it is picked
    /// up, on a thread of its own, and nothing does before: that takes seconds
    /// on a character, and a commit that comes meanwhile waits until it could
    /// be stopped and cleared away.
    fn let_go_of_shapes(&mut self, now: f64) {
        if self.away() || self.freeing.as_ref().is_some_and(|t| !t.is_finished()) {
            return;
        }
        self.freeing = None;
        let lead = self.session.selection.lead();
        if self.host.brushes(&self.session) == Some(Brushed::Points) {
            self.shapes_of = lead;
            self.shapes_seen = now;
        } else if lead.is_some() && self.shapes_of == lead {
            self.shapes_seen = now;
        } else if now - self.shapes_seen > KEEP_SHAPES {
            // Without a thread it is freed here.
            self.freeing = self.scene.shapes_done().and_then(|work| {
                (std::thread::Builder::new().name("ovrig-shapes".into()))
                    .spawn(work)
                    .ok()
            });
        }
    }

    /// Whether something waits for the scene to be sent away with it.
    fn errands(&self) -> bool {
        if self.scene.compiling() {
            // What is asked for meanwhile goes together, once it is done.
            return self.scene.compile_done();
        }
        !self.session.outbox.is_empty()
            || self.session.text_request.is_some()
            || self.session.stage.next().is_some()
            || self.viewport.wants_stage()
            || self.warms()
    }

    /// Whether to have the rigs prepared for the workers that warm frames.
    /// The scene is away for that as long as for an edit, so it is left until
    /// the hand has been still a while and has no brush, whose every stroke
    /// makes it due again. Copying a character's program takes a third of a
    /// second after each edit and more the first time, and the next press
    /// would wait for it: one that would be felt is not copied, and its
    /// frames are evaluated here as they are shown.
    fn warms(&self) -> bool {
        self.scene.warm_due()
            && !self.recognizer.pressed()
            && self.is_still()
            && self.scene.warm_cost() < WARM_UNFELT_MS
            && self.host.brushes(&self.session).is_none()
    }

    /// A hand has touched something: what nobody waits for gives way.
    fn touched(&mut self) {
        self.touched_at = self.clock;
        self.viewport.renderer_mut().give_way();
    }

    /// Whether the pointer and the keys have been still for a while.
    fn is_still(&self) -> bool {
        self.clock - self.touched_at >= STILL_SECONDS
    }

    /// Sends the scene to a thread of its own with `work`. `memo` is what it
    /// said while the last frame was drawn, for the frames until it is back.
    /// Then what changed is read there, and the stage flattened for a
    /// renderer that needs it whole.
    fn send(
        &mut self,
        name: &str,
        memo: Option<Memo>,
        work: impl FnOnce(&mut dyn Scene, &Home) -> Errand + Send + 'static,
    ) -> Result<()> {
        self.send_whole(name, memo, move |mut scene, home| {
            let errand = work(scene.as_mut(), home);
            (scene, errand)
        })
    }

    /// As [`App::send`], for work that may bring another scene back.
    fn send_whole(
        &mut self,
        name: &str,
        memo: Option<Memo>,
        work: impl FnOnce(Box<dyn Scene + Send>, &Home) -> (Box<dyn Scene + Send>, Errand)
            + Send
            + 'static,
    ) -> Result<()> {
        self.authored = self.authored_here();
        let recalls = memo.is_some();
        let away = Away::recalling(self.scene.time_range(), memo.unwrap_or_default());
        let left = away.left();
        let wanted = Arc::new(AtomicBool::new(false));
        let loan = Arc::new(Mutex::new(Loan::default()));
        let home = Home {
            wanted: wanted.clone(),
            left: left.clone(),
            loan: loan.clone(),
        };
        let restages = self.viewport.restages();
        let stage_due = self.viewport.wants_stage();
        let lag = self.lag;
        let mut scene = std::mem::replace(&mut self.scene, Box::new(away));
        let handle = std::thread::Builder::new()
            .name(name.into())
            .spawn(move || {
                // In a live session this thread is now the one that edits.
                scene.pump_live();
                std::thread::sleep(lag);
                let before = scene.authored();
                let (mut scene, errand) = work(scene, &home);
                let authored = match errand.opened {
                    Some(_) => 0,
                    None => scene.authored() - before,
                };
                let changes = scene.poll_changes();
                let usda = restages
                    .filter(|due| stage_due || changes.iter().any(|c| due(scene.as_ref(), c)))
                    .map(|_| scene.flattened_text());
                Flight {
                    scene,
                    errand,
                    authored,
                    changes,
                    usda,
                }
            })
            .map_err(|e| Error::new(Status::Error, format!("no thread for {name}: {e}")))?;
        self.session.landing = true;
        self.flight = Some(Flying {
            handle,
            since: std::time::Instant::now(),
            wanted,
            left,
            recalls,
            writes: false,
            poses: false,
            called: std::cell::Cell::new(None),
            loan,
            released: false,
            replaces: false,
        });
        Ok(())
    }

    /// Whether the scene may be lent for the drag under way: the option is
    /// on, a tool's drag in the viewport has values up as a preview, and
    /// nothing else wants the scene or plays. A drag that asked the
    /// stand-in what it could not say is not lent to again.
    fn lends(&self) -> bool {
        self.pose_worker
            && !self.loan_spent
            && self.lendable()
            && self.going.is_none()
            && self.scrubs.is_none()
            && !self.scene.compiling()
            && self.scene.overriding()
            && !self.scene.live_joined()
            && !self.errands()
            && !self.freeing.as_ref().is_some_and(|t| !t.is_finished())
    }

    /// Whether a drag is in hand for which the scene may be away with a
    /// thread that poses: one its tool has said it can end without the
    /// scene ([`Session::lendable`]: a gizmo on controls, a number of the
    /// avar panel), with nothing held behind it, no question to close up,
    /// nothing playing, and no ghosts or trails, which a frame without the
    /// scene does not renew. Every other drag keeps the scene here.
    fn lendable(&self) -> bool {
        self.unlendable().is_none()
    }

    /// Why the scene may not be away with a thread that poses, if it may
    /// not ([`App::lendable`]).
    fn unlendable(&self) -> Option<&'static str> {
        let onion = &self.session.onion;
        let whys = [
            (self.recognizer.drags() == 0, "no drag is in hand"),
            (self.recognizer.drags() > 1, "more than one drag is in hand"),
            (
                self.session.lendable.is_none(),
                "the drag is not one that is lent",
            ),
            (self.viewport.steering(), "the camera is steered"),
            // Where a pointer rested on the way is not worth the scene.
            (
                self.held.iter().any(Held::first),
                "input waits for the scene",
            ),
            (self.session.playing, "it plays"),
            (self.asks_to_close() || self.insisted, "closing is asked"),
            (onion.enabled, "ghosts are on"),
            (onion.trails, "trails are on"),
        ];
        whys.iter().find(|(is, _)| *is).map(|(_, why)| *why)
    }

    /// Calls a scene home that is lent for a drag's poses, and says why:
    /// never without a word, as the drag goes on at the pace of one that
    /// was not lent, or its release waits for the scene.
    fn call_home(&mut self, why: &str) {
        let lent = |f: &Flying| f.poses && !f.wanted.load(Ordering::Relaxed);
        if self.flight.as_ref().is_some_and(lent) {
            self.commits.called_home += 1;
            if pose_log() {
                eprintln!("ovrig: the lent scene is called home: {why}");
            }
        }
        self.hurry();
    }

    /// The net under a loan: whenever no such drag is in hand, the scene
    /// is called home, whatever the reason. Returns whether it is lent
    /// with nobody having called it, which must not be once this has run.
    fn net(&mut self) -> bool {
        // One drag fewer than before: what was said of the drag in hand
        // may have been said of the one that ended.
        let drags = self.recognizer.drags();
        if drags < std::mem::replace(&mut self.drags, drags) || drags == 0 {
            self.session.lendable = None;
        }
        let called = |f: &Flying| f.wanted.load(Ordering::Relaxed);
        let lent = self.flight.as_ref().is_some_and(|f| f.poses);
        let why = self.unlendable().filter(|_| lent);
        if let Some(why) = why {
            self.loan_spent = true;
            self.call_home(why);
        }
        why.is_some() && !self.flight.as_ref().is_some_and(called)
    }

    /// Lends the scene to a thread of its own for the rest of a drag. The
    /// drag goes on here with the stand-in, which keeps the values it is
    /// given last; the thread takes the newest of them, evaluates and shows
    /// the pose, and takes the newest again, so the picture is one
    /// evaluation behind the hand at most and nothing queues up. This
    /// thread evaluates nothing. It is the scene's own evaluator, so the
    /// pose is the one it would have made here.
    ///
    /// The scene comes back when it is wanted: for the release, which
    /// commits on it as ever, for any other input, and for a frame that
    /// asked the stand-in what it had no answer to. Values left since its
    /// last evaluation are put up on it then ([`App::catch_up`]).
    fn launch_pose(&mut self, memo: Option<Memo>) -> Result<()> {
        let Some(memo) = memo else {
            return Ok(());
        };
        // The first values of this loan have a number of their own.
        self.numbered = self.session.previews;
        self.send("ovrig-pose", Some(memo), |scene, home| {
            // A panic here must not take the scene with it: it is caught,
            // and the scene goes back as it is, to be saved.
            let trips = pose_panic_at();
            let posed = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                // From here to the end of the loan only this thread evaluates.
                scene.lend(true);
                let (mut slow, mut poses) = (0u32, 0u32);
                // Which values the scene now stands at, and what the wires ask
                // at every pose of a run that compares them.
                let (mut at, mut standing): (Option<u64>, Option<CoverAsk>) = (None, None);
                let mut covered: Option<u64> = None;
                let mut worlds = Worlds::new();
                let after = loop {
                    // The drag has ended and left its commits: after the pose
                    // of its last values, which are still to be seen.
                    // They stay where they are until they land: whatever
                    // happens to this thread before, they are not lost
                    // with it ([`App::land`] puts them back).
                    let after = home.loan.lock().is_ok_and(|loan| loan.after.is_some());
                    if !after && home.calls() {
                        // Called home: values still waiting are put up there
                        // ([`App::catch_up`]), which is sooner than a pose of
                        // them made here first.
                        break false;
                    }
                    let next = home.left.lock().ok().and_then(|mut left| {
                        // Not before they are numbered ([`App::number_left`]).
                        let number = left.number.take()?;
                        let given = left.given.take();
                        Some((left.overrides.take(), left.curves.take(), given, number))
                    });
                    let asked = home
                        .loan
                        .lock()
                        .ok()
                        .and_then(|mut loan| loan.cover_ask.take());
                    if ovrig_core::wires_every() {
                        standing = asked.clone().or(standing);
                    }
                    // One that stands is answered once for each pose.
                    let asked = asked.or_else(|| standing.clone().filter(|_| covered != at));
                    let Some((values, curves, given, number)) = next else {
                        if after {
                            break after;
                        }
                        match (asked, at) {
                            // Held still: of the pose on show.
                            (Some(ask), Some(number)) => {
                                home.cover(&mut *scene, number, &ask, &mut worlds);
                                covered = at;
                            }
                            // Not before a pose was made here.
                            (Some(ask), None) => {
                                if let Ok(mut loan) = home.loan.lock() {
                                    loan.cover_ask.get_or_insert(ask);
                                }
                                std::thread::sleep(std::time::Duration::from_micros(200));
                            }
                            (None, _) => std::thread::sleep(std::time::Duration::from_micros(200)),
                        }
                        continue;
                    };
                    let began = std::time::Instant::now();
                    // A scene that refuses the values is no scene to go on
                    // posing with: it is called home, and what it said is said.
                    let put = (values
                        .map(|(values, key_time)| scene.set_overrides_keyed(&values, key_time)))
                    .unwrap_or(Ok(()))
                    .and(curves.map_or(Ok(()), |curves| scene.preview_curves(&curves)));
                    if let Err(error) = put.or_else(|e| match e.status {
                        Status::Unavailable => Ok(()),
                        _ => Err(e),
                    }) {
                        if let Ok(mut loan) = home.loan.lock() {
                            loan.failed.push(error.to_string());
                        }
                        home.wanted.store(true, Ordering::Relaxed);
                    }
                    let trip = home.loan.lock().is_ok_and(|loan| loan.trip);
                    if trip || trips.is_some_and(|n| n == poses + 1) {
                        panic!("asked to, at pose {}", poses + 1);
                    }
                    if let Some(pose) = scene.take_pose() {
                        at = Some(number);
                        worlds.extend(pose.xforms.iter().copied());
                        if let Some(ask) = asked {
                            home.cover(&mut *scene, number, &ask, &mut worlds);
                            covered = at;
                        }
                        home.show_of(pose, given, Some(number));
                        poses += 1;
                    } else if let Some(ask) = asked {
                        if let Ok(mut loan) = home.loan.lock() {
                            loan.cover_ask.get_or_insert(ask);
                        }
                    }
                    // A pose this late is not one frame behind the hand.
                    let took = began.elapsed().as_secs_f64() * 1e3;
                    if pose_times() {
                        let since = given.map_or(f64::NAN, |g| g.elapsed().as_secs_f64() * 1e3);
                        eprintln!(
                            "ovrig: pose {number}: taken {:.2} ms after the hand, made in {took:.2} ms",
                            since - took
                        );
                    }
                    if took > POSE_LATE_MS {
                        slow += 1;
                        if slow == 1 || pose_log() {
                            eprintln!("ovrig: a pose of a drag took {took:.1} ms to evaluate");
                        }
                    }
                    if after {
                        break after;
                    }
                };
                // Nobody else has the scene, so nobody else can have: said, and
                // in a debug build not let pass, if the scene counts otherwise.
                let breaches = scene.lend(false);
                if pose_log() {
                    eprintln!("ovrig: the scene was lent for {poses} poses");
                }
                if breaches > 0 {
                    eprintln!(
                        "ovrig: the scene was evaluated from elsewhere while lent ({breaches})"
                    );
                }
                debug_assert_eq!(breaches, 0);
                // The drag's commits land here, as they would on a thread of
                // their own ([`App::launch`]), with no way home in between.
                if !after {
                    return Errand::default();
                }
                if home.loan.lock().is_ok_and(|loan| loan.trip_after) {
                    panic!("asked to, after the release");
                }
                // What a frame asks once the drag has ended, it did not ask
                // during it. One that has asked already is told what the
                // scene says in the last pose; nothing waits for one that
                // has not, as the commits would land that much later and a
                // press right after the release wait for them. A frame
                // that is not told is not put on screen ([`App::still`]).
                let asked =
                    (home.left.lock()).map_or(Vec::new(), |mut l| std::mem::take(&mut l.asked));
                if !asked.is_empty() && !home.calls() {
                    let began = std::time::Instant::now();
                    let memo = Memo::default();
                    asked.iter().for_each(|ask| ask.answer(&mut *scene, &memo));
                    if let Ok(mut left) = home.left.lock() {
                        left.answers.get_or_insert_with(Memo::default).absorb(memo);
                    }
                    if pose_log() {
                        let took = began.elapsed().as_secs_f64() * 1e3;
                        let count = asked.len();
                        eprintln!(
                            "ovrig: the lent scene answered {count} questions in {took:.2} ms"
                        );
                    }
                }
                // Taken only now, with nothing between this and their
                // landing.
                let commits = home.loan.lock().ok().and_then(|mut loan| {
                    loan.landing = loan.after.is_some();
                    loan.after.take()
                });
                let Some(commits) = commits else {
                    return Errand::default();
                };
                let landed = ovrig_scene::land(
                    scene,
                    commits,
                    &|| home.calls(),
                    Some(&|pose| home.show(pose)),
                );
                Errand {
                    landed,
                    ..Errand::default()
                }
            }));
            posed.unwrap_or_else(|panic| {
                let why = (panic.downcast_ref::<&str>().map(|s| s.to_string()))
                    .or_else(|| panic.downcast_ref::<String>().cloned())
                    .unwrap_or_else(|| "no reason given".into());
                scene.lend(false);
                if let Ok(mut loan) = home.loan.lock() {
                    loan.broke = Some(why);
                }
                Errand::default()
            })
        })?;
        if let Some(flying) = &mut self.flight {
            flying.poses = true;
        }
        self.session.lent = true;
        self.commits.lent += 1;
        Ok(())
    }

    /// The frame is on screen: a pose of a drag in it is as late as this.
    ///
    /// A script moves the hand once a frame, at its start, which is the
    /// kindest a hand can be: a mouse or a pen reports at any time, many
    /// times a frame, and a report waits for the frame that takes it. With
    /// `OVRIG_DEVICE_HZ` the reports such a device would have sent since
    /// the pose before are counted too, each from its own time: the same
    /// times whoever evaluates, so two runs can be held against each other.
    pub fn presented(&mut self) {
        let Some(given) = self.fresh.take() else {
            return;
        };
        let now = std::time::Instant::now();
        let late = |at: std::time::Instant| now.duration_since(at).as_secs_f64() * 1e3;
        self.fresh_poses += 1;
        if pose_times() {
            eprintln!(
                "ovrig: a pose is on screen {:.2} ms after the hand",
                late(given)
            );
        }
        let before = self.fresh_before.replace(given);
        let Some((period, before)) = device_period().zip(before) else {
            self.freshness.push(late(given));
            return;
        };
        // The newest report is half a period old on average; none is of
        // before the pose before, or of longer ago than a drag pauses.
        let mut back = period / 2;
        let most = std::time::Duration::from_millis(100);
        while let Some(at) = given
            .checked_sub(back)
            .filter(|at| *at > before && back < most)
        {
            self.freshness.push(late(at));
            back += period;
        }
    }

    /// How long after the hand gave its values each pose of a drag was on
    /// screen, in milliseconds, how many times the hand moved and how many
    /// poses were shown, since this was last asked.
    pub fn take_freshness(&mut self) -> (Vec<f64>, u32, u32) {
        (
            std::mem::take(&mut self.freshness),
            std::mem::take(&mut self.moves),
            std::mem::take(&mut self.fresh_poses),
        )
    }

    /// Numbers the values a tool has just left with the stand-in, so the
    /// thread that has the scene takes them: the pose it makes of them says
    /// that number, and when the hand gave them.
    ///
    /// A tool that counts its values has raised [`Session::previews`] for
    /// them; for any other it is raised here, so that every set of values
    /// has a number of its own and the wires can tell a newer pose.
    fn number_left(&mut self) {
        let moved_at = self.moved_at.take();
        let Some(mut left) = self.flight.as_ref().and_then(|f| f.left.lock().ok()) else {
            return;
        };
        if (left.overrides.is_some() || left.curves.is_some()) && left.number.is_none() {
            if self.session.previews == self.numbered {
                self.session.previews += 1;
            }
            self.numbered = self.session.previews;
            left.number = Some(self.numbered);
            left.given = moved_at.or(left.given);
        }
    }

    /// Passes on what the wires ask of a lent scene, and its newest answer
    /// to them.
    fn pass_cover(&mut self) {
        let Some(flying) = self.flight.as_ref().filter(|f| f.poses) else {
            return;
        };
        if let Ok(mut loan) = flying.loan.lock() {
            if let Some(cover) = loan.cover.take() {
                if pose_times() {
                    eprintln!("ovrig: the covering of pose {} is here", cover.number);
                }
                self.session.cover = Some(cover);
                loan.asking = false;
            }
            let asked = self.session.cover_ask.take();
            if pose_times() && asked.is_some() {
                let how = if loan.asking {
                    "not passed, one is open"
                } else {
                    "passed on"
                };
                eprintln!("ovrig: the wires ask for a covering: {how}");
            }
            if let Some(ask) = asked.filter(|_| !loan.asking) {
                loan.cover_ask = Some(ask);
                loan.asking = true;
            }
        }
    }

    /// A drag ends while the scene is lent for it, and the tools have made
    /// their commits of it with the stand-in. The thread that has the
    /// scene lands them once it has shown the pose of the last values: the
    /// scene does not come home in between, which cost a frame. Anything
    /// but plain edits, or a stand-in that was asked what it could not
    /// say, has the scene called home as before, and the commits leave
    /// from here.
    fn release_on_loan(&mut self) {
        let Some(flying) = self.flight.as_mut().filter(|f| f.poses) else {
            return;
        };
        let missed = flying.left.lock().map_or(true, |l| !l.missed.is_empty());
        let outbox = &self.session.outbox;
        let plain = !outbox.is_empty() && outbox.iter().all(|c| c.step == Step::Edit);
        let called = flying.wanted.load(Ordering::Relaxed);
        if missed || !plain || called {
            let why = match (missed, plain) {
                (true, _) => "the release asked what the stand-in could not say",
                (_, false) => "the release left more than plain edits",
                _ => "it was called before the release",
            };
            self.call_home(why);
            return;
        }
        let commits = std::mem::take(&mut self.session.outbox);
        let leaves = commits.iter();
        let leaves = leaves.map(|c| (c.step.clone(), c.transaction.label.clone()));
        self.session.underway = leaves.collect();
        if let Ok(mut loan) = flying.loan.lock() {
            loan.after = Some(commits);
        }
        if let Ok(mut left) = flying.left.lock() {
            left.answering = true;
            left.renewed = true;
        }
        // A commit's flight from here on.
        self.commits.ended_lent += 1;
        flying.released = true;
        flying.poses = false;
        flying.since = std::time::Instant::now();
        self.session.lent = false;
        self.session.cover = None;
        self.session.cover_ask = None;
    }

    /// Has a scene that is lent for a drag come back. Whatever needs the
    /// scene itself and is not input, which calls it back as it is held,
    /// asks so: a script's step, which reads it. The rest of that drag
    /// keeps the scene here, or the step would wait for ever on a scene
    /// that is lent again as soon as it is back.
    pub fn call_back(&mut self) {
        if self.flight.as_ref().is_some_and(|f| f.poses) {
            self.loan_spent = true;
            self.call_home("a step needs the scene");
        }
    }

    /// A gesture while the scene is lent for a drag: the drag's own moves
    /// go to the tools, which give the stand-in their values. Returns
    /// whether it was one; anything else waits for the scene, which is
    /// called back for it.
    fn drag_on_loan(&mut self, gesture: &Gesture) -> Result<bool> {
        let lent = self.flight.as_ref().is_some_and(|f| f.poses && f.recalls);
        // Of the contact it is lent for, and of no other: that one's drag
        // is the only one, or has just ended with none left.
        let (ends, device, others) = match gesture {
            Gesture::Drag { device, .. } => (false, Some(*device), 1),
            Gesture::DragEnd { device, .. } => (true, Some(*device), 0),
            _ => (false, None, 0),
        };
        let its = device.is_some()
            && device == self.session.lendable
            && self.recognizer.drags() == others;
        if !lent || !its || self.held.iter().any(Held::first) {
            return Ok(false);
        }
        let nothing = |_: &Session| ovrig_overlay::MenuContent::default();
        let events = self.viewport.handle(gesture, &self.session, &nothing)?;
        let given = self.host.dispatch(
            events,
            &mut self.session,
            self.scene.as_mut(),
            self.viewport.view(),
        );
        self.number_left();
        if let Err(error) = given {
            // The tool wanted the scene itself.
            self.call_home("a tool's drag wanted the scene itself");
            if ends {
                // A release that could not be done is not passed over.
                self.note(&error.to_string());
            }
        } else if ends {
            self.release_on_loan();
        }
        Ok(true)
    }

    /// Hands the scene and the waiting commits to a thread of their own, or
    /// has it end there the compile of the ones before.
    fn launch(&mut self, memo: Option<Memo>) -> Result<()> {
        let compiled = self.scene.compiling();
        if self.busy() || self.session.outbox.is_empty() && !compiled {
            return Ok(());
        }
        let mut commits = std::mem::take(&mut self.session.outbox);
        // Strokes go behind an edit once its rig has compiled, or they would
        // be taken back with it if that fails.
        let edit = commits.iter().position(|c| c.step == Step::Edit);
        let runs = commits
            .iter()
            .enumerate()
            .skip(edit.unwrap_or(commits.len()));
        if let Some((at, _)) = { runs }.find(|(_, c)| matches!(c.step, Step::Run { .. })) {
            self.session.outbox = commits.split_off(at);
        }
        let leaves = commits.iter();
        let leaves = leaves.map(|c| (c.step.clone(), c.transaction.label.clone()));
        self.session.underway = leaves.collect();
        self.send("ovrig-commit", memo, move |scene, home| {
            let taken_back = compiled.then(|| scene.compiled()).flatten();
            let mut told = 0;
            for _ in 0..taken_back.as_ref().map_or(0, |back| back.steps) {
                // An undo asked for since was of what is gone already.
                if let Some(n) = commits.iter().position(|c| c.step == Step::Undo) {
                    commits.remove(n);
                    told += 1;
                }
            }
            Errand {
                landed: ovrig_scene::land(
                    scene,
                    commits,
                    &|| home.calls(),
                    Some(&|pose| home.show(pose)),
                ),
                compiled,
                taken_back,
                told,
                ..Errand::default()
            }
        })
    }

    /// Reads or edits a layer's text for the text editor, away from this
    /// thread: the text can be megabytes and an edit recomposes the stage.
    /// The scene goes with the request as it does with a commit.
    fn launch_text(&mut self, memo: Option<Memo>) -> Result<()> {
        if self.away() || self.session.text_request.is_none() {
            return Ok(());
        }
        // It is to read and to edit what the hand has made too.
        if self.session.write_run() || !self.session.outbox.is_empty() {
            return Ok(());
        }
        let Some(request) = self.session.text_request.take() else {
            return Ok(());
        };
        self.send("ovrig-text", memo, move |scene, _| {
            let reply = ovrig_scene::answer_text(scene, &request);
            Errand {
                text: Some((request, reply)),
                ..Errand::default()
            }
        })
    }

    /// Sends the scene to be flattened for a renderer that could not take an
    /// edit any other way.
    fn launch_restage(&mut self, memo: Option<Memo>) -> Result<()> {
        if self.away() || !self.viewport.wants_stage() {
            return Ok(());
        }
        self.send("ovrig-flatten", memo, |_, _| Errand::default())
    }

    /// Has the rigs prepared for the workers that warm frames, which would
    /// hold up a frame drawn here.
    fn launch_warm(&mut self, memo: Option<Memo>) -> Result<()> {
        if self.away() || !self.warms() {
            return Ok(());
        }
        self.send("ovrig-warm", memo, |scene, home| {
            while scene.warm_due() && !home.calls() {
                scene.prepare_warm();
            }
            Errand::default()
        })
    }

    /// Takes what a live session has for the stage: the other
    /// participants' edits arrive here, between this thread's own calls
    /// into the scene, and views that go by the history read again.
    fn pump_live(&mut self) {
        if self.scene.pump_live() > 0 {
            // What a hand holds is from before what somebody else did.
            self.session.write_run();
            self.session.history.touch();
        }
    }

    /// Whether input waits: the scene is away, or the stage on show is
    /// about to be replaced by the one loading.
    fn away(&self) -> bool {
        self.busy() || self.opening.is_some()
    }

    /// Whether input waits behind other input that does, or for the scene.
    fn queues(&self) -> bool {
        self.waits() || self.queued()
    }

    /// Whether there is input that what is done now has to wait behind.
    fn queued(&self) -> bool {
        self.held.iter().any(Held::first)
            || !self.aside.is_empty() && !self.host.modal(&self.session)
    }

    /// Whether anything done by hand waits, wherever that is: an edit nobody
    /// has seen to yet.
    fn holds_input(&self) -> bool {
        self.held.iter().any(Held::first) || !self.aside.is_empty()
    }

    /// Called once the tools are drawn: puts what is held aside when a panel
    /// came up over it, and back when that is gone. A panel takes what is in
    /// its place until a frame was drawn without it.
    fn see_behind(&mut self) {
        let modal = self.host.modal(&self.session);
        if modal && !self.behind && self.held.iter().any(Held::first) {
            if self.recognizer.pressed() {
                return; // what the hand goes on with belongs to it
            }
            self.aside.append(&mut self.held);
            self.aside.extend(unended(&self.aside));
        } else if !modal && !self.behind && !self.aside.is_empty() {
            self.aside.append(&mut self.held);
            std::mem::swap(&mut self.aside, &mut self.held);
        }
        self.behind = modal;
    }

    /// Whether input waits for the scene. While a rig is compiled it does
    /// but for where shapes and weights are worked on: no tool there writes
    /// to the stage from this thread, which would wait for the compile.
    fn waits(&self) -> bool {
        self.away()
            || self.leaving()
            || self.scene.compiling() && self.session.workspace != "rig.rig"
    }

    /// Whether a gesture begins work on the scene that an undo or a redo
    /// still on its way has to come before, or that a tool is not ready for.
    fn too_soon(&mut self, gesture: &Gesture) -> bool {
        let soon = self.asks_too_soon(gesture);
        #[cfg(test)]
        let soon = soon && !std::mem::take(&mut self.let_through);
        soon
    }

    fn asks_too_soon(&mut self, gesture: &Gesture) -> bool {
        self.viewport.leaves(gesture)
            && self.input_map.action_for_gesture(gesture).is_none()
            && (self.session.reverting()
                || self.host.not_yet(
                    gesture,
                    &mut self.session,
                    self.scene.as_mut(),
                    self.viewport.view(),
                ))
    }

    /// Plays the input held while the scene was away. What has to wait again
    /// has all after it wait behind it.
    fn replay(&mut self) {
        // A stage's first frame has the File panel put away and says where
        // things are: what was pressed meanwhile is for the one after it.
        if self.waits() || self.asks_to_close() || std::mem::take(&mut self.swapped) {
            return;
        }
        // Nor is it for a panel that has come up since.
        if self.host.modal(&self.session) && !self.behind {
            return;
        }
        for held in std::mem::take(&mut self.held) {
            if self.queues() {
                self.held.push(held);
                continue;
            }
            let played = match held {
                Held::Pointer(sample) => self.pointer(&sample),
                Held::Gesture(gesture) => self.route(vec![gesture]),
                Held::Key(chord) => self.key(&chord).map(|_| ()),
                Held::Text(input) => self.text(&input).map(|_| ()),
                Held::Scroll(lines) => self.scroll(lines),
                Held::Command(id) => self.command(&id),
                Held::Panel(panel, input) => self.panel_input(panel, input).map(|_| ()),
            };
            self.declined(played);
        }
    }

    /// Carries out what the File menu asked for, away from this thread. A
    /// save takes the scene with it as a commit does; a stage to open is
    /// loaded beside the one on show, which keeps drawing. Called once the
    /// frame that says so ("Saving...") is drawn.
    fn launch_stage(&mut self, memo: Option<Memo>) -> Result<()> {
        if self.busy() || self.opening.is_some() {
            return Ok(());
        }
        if self.session.stage.next().is_some()
            && (self.session.write_run() || !self.session.outbox.is_empty())
        {
            // The strokes in a hand go to the stage first.
            return Ok(());
        }
        let Some((ask, request)) = self.session.stage.take() else {
            return Ok(());
        };
        let whole = !matches!(
            request,
            StageRequest::Open { .. } | StageRequest::Adopt { .. }
        );
        let run = self.session.kept.iter().find(|kept| !kept.alone);
        if let Some(kept) = run.filter(|_| whole) {
            // What is to have everything would be without them.
            let why = format!(
                "Strokes on {} could not be written: {}",
                kept.name,
                kept.reason()
            );
            self.session.stage.answer(ask, Err(why));
            return Ok(());
        }
        if let StageRequest::Open { layer, agreed } = request {
            if self.forsakes(agreed) {
                self.session.stage.answer(ask, Err(EDITED.into()));
                return Ok(());
            }
            return self.open_beside(layer, Some((ask, agreed)));
        }
        let mut stamps = self.session.stamps.clone();
        self.send("ovrig-save", memo, move |scene, _| {
            let done = match &request {
                StageRequest::Save { layers } => {
                    let done = scene.save_layers(layers);
                    ovrig_scene::stamp_saved(scene, &mut stamps, layers);
                    done
                }
                StageRequest::Export { to, anchor } => scene.export_root(to, anchor),
                StageRequest::Adopt { path } => {
                    let done = scene.adopt_root(path);
                    if done.is_ok() {
                        ovrig_scene::stamp_adopted(scene, &mut stamps);
                    }
                    done
                }
                StageRequest::Open { .. } => Ok(()),
                // Opening a session's layer waits for the service.
                StageRequest::JoinLive { layer_uri, create } => {
                    scene.join_live(&ovrig_scene::LiveJoin {
                        layer_uri: layer_uri.clone(),
                        create: *create,
                        stand_in: false,
                        without_curves: false,
                    })
                }
                StageRequest::LeaveLive => scene.leave_live(),
            };
            Errand {
                stage: Some((ask, done.map_err(|e| e.message))),
                left_live: request == StageRequest::LeaveLive,
                stamps: Some(stamps),
                ..Errand::default()
            }
        })?;
        if let Some(flying) = &mut self.flight {
            flying.writes = true;
        }
        Ok(())
    }

    /// Asks to close the app, as the window's X, Alt+F4, the taskbar and
    /// Quit do. With nothing unsaved it may go at once; otherwise the user is
    /// asked, and [`App::may_close`] says when it may. Asked again while the
    /// question is on show, nothing happens.
    pub fn close(&mut self) -> bool {
        if self.session.closing.leave == Leave::Asked {
            // The hand it waits for may never come up again.
            self.insisted = true;
        }
        self.viewport.close_menu();
        self.see_closing();
        let asked = self.host.command(
            QUIT,
            &mut self.session,
            self.scene.as_mut(),
            self.viewport.view(),
        );
        if matches!(asked, Ok(false)) {
            // No tool here asks.
            self.session.closing.leave = Leave::Agreed;
        }
        self.declined(asked);
        self.hurry();
        self.may_close()
    }

    /// Whether the app may go now.
    pub fn may_close(&self) -> bool {
        self.session.closing.leave == Leave::Agreed
            && !self.flight.as_ref().is_some_and(|f| f.writes)
    }

    /// Whether the app is on its way out: the user is being asked, or what
    /// they saved is being written.
    pub fn closing(&self) -> bool {
        self.session.closing.leave != Leave::Not
    }

    /// Whether something may be unsaved, without asking the scene: for the
    /// system, which wants to know at once.
    pub fn may_be_unsaved(&self) -> bool {
        self.session.closing.unsaved
            || self.session.holds_work()
            || self.holds_input()
            || self.closing()
    }

    /// Tells the question what only the app knows.
    fn see_closing(&mut self) {
        let hand = self.recognizer.pressed() && !self.viewport.steering() || self.in_hand();
        let held = self.holds_input();
        let closing = &mut self.session.closing;
        self.insisted &= closing.leave != Leave::Not;
        closing.held = held;
        // Once the question is on show, a hand down is answering it.
        let before = matches!(closing.leave, Leave::Not | Leave::Asked | Leave::Saving);
        closing.hand = hand && before && !self.insisted;
    }

    /// Whether what a hand does now is for the question of closing alone.
    fn asks_to_close(&self) -> bool {
        self.session.closing.asks()
    }

    /// Runs a command on the question of closing, with the scene or without.
    fn answer_close(&mut self, command: &str) -> Result<()> {
        self.host.command_modal(
            command,
            &mut self.session,
            self.scene.as_mut(),
            self.viewport.view(),
        )?;
        Ok(())
    }

    /// Whether the stage on show has unsaved edits that were made after the
    /// user had let go of those there were. A stroke in a hand is one: those
    /// from before are written by then.
    fn forsakes(&mut self, agreed: u64) -> bool {
        if self.session.run().is_some() {
            return true;
        }
        self.scene.authored() != agreed && self.scene.file_layers().iter().any(|l| l.dirty)
    }

    /// Whether the stage on show is about to go, and nothing is to be begun
    /// on it: another loads, or will once the scene is free for it. What a
    /// hand has begun it finishes first.
    fn leaving(&self) -> bool {
        self.replacing()
            || matches!(self.session.stage.next(), Some(StageRequest::Open { .. }))
                && !self.recognizer.pressed()
                && !self.in_hand()
    }

    /// Opens the stage in `layer` on a thread of its own, for
    /// [`App::reopen`].
    fn open_beside(&mut self, layer: String, asked: Option<(StageAsk, u64)>) -> Result<()> {
        let (opener, path) = (self.opener, layer.clone());
        let beside = asked.is_some();
        let shown = self.session.stamps.clone();
        let handle = std::thread::Builder::new()
            .name("ovrig-open".into())
            .spawn(move || {
                let (mut scene, stamps) = open_noted(opener, &path, &shown)?;
                if !beside || !scene.file_layers().iter().any(|l| l.dirty) {
                    return Ok(Opened::ready(scene, stamps));
                }
                // While the stage on show can still stay.
                scene.revert_layers(true)?;
                Ok(Opened {
                    scene,
                    bounds: None,
                    edited: true,
                    stamps,
                })
            })
            .map_err(|e| Error::new(Status::Error, format!("no thread for the stage: {e}")))?;
        self.opening = Some(Opening {
            handle,
            layer,
            since: std::time::Instant::now(),
            asked,
        });
        Ok(())
    }

    /// Puts the stage that finished loading in place of the one on show:
    /// a renderer for it, a new session and tools. The File tool comes
    /// along, with its storage. Never waits for the load; making the
    /// renderer is the part that holds this thread.
    fn reopen(&mut self) -> Result<()> {
        let done = |o: &Opening| o.handle.is_finished();
        if self.busy()
            || !self.session.outbox.is_empty()
            || !self.opening.as_ref().is_some_and(done)
        {
            return Ok(());
        }
        let Some(Opening {
            handle,
            layer,
            since,
            asked,
        }) = self.opening.take()
        else {
            return Ok(());
        };
        let opened = handle
            .join()
            .unwrap_or_else(|_| Err(Error::new(Status::Error, "the stage's thread died")));
        let opened = match (opened, asked) {
            (Err(error), None) => return Err(error),
            // The stage on show stays, and what was done to it meanwhile
            // is done now.
            (Err(error), Some((ask, _))) => {
                self.session.stage.answer(ask, Err(error.message));
                self.replay();
                return Ok(());
            }
            (Ok(opened), Some((ask, agreed))) if self.forsakes(agreed) => {
                self.session.stage.answer(ask, Err(EDITED.into()));
                close_beside(opened.scene);
                self.replay();
                return Ok(());
            }
            (Ok(opened), _) => opened,
        };
        let asked = asked.map(|(ask, _)| ask);
        if opened.edited {
            return self.reopen_as_saved(opened, layer, since, asked);
        }
        self.authored = self.authored_here();
        let arrival = Arrival {
            bounds: opened.bounds,
            layer,
            since,
            asked,
            stamps: opened.stamps,
        };
        self.show(opened.scene, arrival)
    }

    /// Opens `layer` once more as its files are, without the unsaved edits
    /// that `edited`, open on it, shares with the stage on show. That one
    /// is closed first, or it would be composed again for each layer put
    /// back; the last picture of it stays.
    fn reopen_as_saved(
        &mut self,
        edited: Opened,
        layer: String,
        since: std::time::Instant,
        asked: Option<StageAsk>,
    ) -> Result<()> {
        let opener = self.opener;
        let Opened {
            scene: mut edited,
            mut stamps,
            ..
        } = edited;
        self.send_whole("ovrig-reopen", None, move |old, _| {
            drop(old);
            let files = edited.file_layers().into_iter().filter(|l| l.dirty);
            let files: Vec<_> = files.map(|l| (Stamp::of(&l.path), l.path)).collect();
            let mut why = edited.revert_layers(false).err().map(|e| e.message);
            for (before, path) in files {
                stamps.read(&path, before);
            }
            // Should the file have gone since, the stage already open on it
            // is the one there is.
            let opened = match open_noted(opener, &layer, &stamps) {
                Ok((scene, stamps)) => {
                    drop(edited);
                    Opened::ready(scene, stamps)
                }
                Err(error) => {
                    why.get_or_insert(error.message);
                    Opened::ready(edited, stamps)
                }
            };
            let arrival = Arrival {
                bounds: opened.bounds,
                layer,
                since,
                asked,
                stamps: opened.stamps,
            };
            let errand = Errand {
                opened: Some((arrival, why)),
                ..Errand::default()
            };
            (opened.scene, errand)
        })?;
        if let Some(flying) = &mut self.flight {
            flying.replaces = true;
        }
        Ok(())
    }

    /// Whether the stage on show is being replaced: another loads beside
    /// it, or is read again with it gone.
    fn replacing(&self) -> bool {
        self.opening.is_some() || self.flight.as_ref().is_some_and(|f| f.replaces)
    }

    /// Puts `scene` on show in place of the one there.
    fn show(&mut self, scene: Box<dyn Scene + Send>, arrival: Arrival) -> Result<()> {
        let Arrival {
            bounds,
            layer,
            since,
            asked,
            stamps,
        } = arrival;
        let loaded = since.elapsed().as_secs_f64();
        let swap = std::time::Instant::now();
        let pane = self.viewport.rect;
        let (width, height) = self.size;
        let view_height = view_height(height);
        // The old renderer goes before the next is made, so the GPU never
        // holds two stages.
        let (null, _) = ovrig_render::open(Backend::Null, width, view_height, "");
        self.viewport = Viewport::new(null, width, view_height);
        let (renderer, note) = ovrig_render::open(self.backend, width, view_height, &layer);
        self.renderer_note = note;
        self.viewport = Viewport::new(renderer, width, view_height);
        self.viewport.frame_first_pose = true;
        self.viewport.stage_comes = true;
        if let Some(bounds) = bounds {
            self.viewport.frame_ahead(bounds);
        }
        if let Some((window, options)) = self.window {
            let (width, height) = self.window_size();
            let attached = self
                .viewport
                .renderer_mut()
                .attach_window(window, width, height, options);
            if let Err(error) = attached {
                eprintln!("ovrig: presenting on the CPU: {error}");
            } else if let Err(error) = self.viewport.renderer_mut().set_ui_scale(self.ui_scale) {
                eprintln!("ovrig: scaling the window: {error}");
            }
        }
        self.authored_before = self.authored;
        let old = std::mem::replace(&mut self.scene, scene);
        self.authored_away = self.scene.authored();
        close_beside(old);
        let mut session = Session::new(self.scene.time_range().working());
        let mut host = Host::new(self.scene.as_ref())?;
        host.switch(&mut session, self.session.workspace)?;
        session.materials = self.session.materials;
        session.touch = self.session.touch;
        session.materials_offered = self.session.materials_offered;
        session.ghosts_offered = self.session.ghosts_offered;
        // The File panel is one of the old host's until the tool moves.
        let modal = self.host.modal(&self.session);
        host.keep_tool(&mut self.host, "file");
        host.keep_tool(&mut self.host, ovrig_tools::studio::INFO.id);
        // What was asked of the files goes on, and this one is answered.
        session.stage = std::mem::take(&mut self.session.stage);
        session.closing = self.session.closing;
        session.stamps = stamps;
        if let Some(ask) = asked {
            session.stage.answer(ask, Ok(()));
        }
        let mut held = std::mem::take(&mut self.aside);
        held.append(&mut self.held);
        self.behind = false;
        // One that everything waits behind claims the view whole: the panel
        // itself is where its X is.
        let panels = self.host.closers().iter().map(|x| x.panel);
        let docked = self.session.panels.iter().copied();
        let panels: Vec<_> = panels.chain(docked.filter(|p| *p != pane)).collect();
        self.held = for_the_next(held, &panels, modal);
        self.swapped = true;
        self.session = session;
        self.host = host;
        self.timeline = Timeline::new(timeline_rect(width, height));
        self.key_lane = Default::default();
        self.key_preview = None;
        self.shapes_of = None;
        self.recognizer = GestureRecognizer::new(hand::config(&self.session.touch));
        self.going = None;
        self.claimed.clear();
        // The new session has every panel docked.
        self.panels.clear();
        self.warmed = 0;
        self.notice = None;
        // What was held for it is done next, so it no longer waits.
        self.waits_since = None;
        self.bad_rig = None;
        eprintln!(
            "ovrig: opened {layer}: the stage in {:.0} ms on a thread of its own, the swap in {:.0} ms on the window's",
            loaded * 1e3,
            swap.elapsed().as_secs_f64() * 1e3
        );
        Ok(())
    }

    /// Takes the scene back if its commit is done, records what landed and
    /// plays the input held meanwhile. Never waits.
    fn land(&mut self) -> Result<()> {
        if !self.flight.as_ref().is_some_and(|f| f.handle.is_finished()) {
            return Ok(());
        }
        let Some(flying) = self.flight.take() else {
            return Ok(());
        };
        let flight = flying
            .handle
            .join()
            .map_err(|_| Error::new(Status::Error, "the commit thread died with the scene"))?;
        self.session.landing = false;
        self.session.lent = false;
        self.session.cover = None;
        self.session.cover_ask = None;
        let underway = std::mem::take(&mut self.session.underway);
        // A drag's commits its thread was called home before it took.
        let after = flying
            .loan
            .lock()
            .ok()
            .and_then(|mut loan| loan.after.take());
        if let Some(mut commits) = after {
            commits.append(&mut self.session.outbox);
            self.session.outbox = commits;
        }
        let (failed, broke, landing) =
            (flying.loan.lock()).map_or((Vec::new(), None, false), |mut loan| {
                let failed = std::mem::take(&mut loan.failed);
                (failed, loan.broke.take(), loan.landing)
            });
        // Not lent again to be refused again, for the rest of this drag.
        self.loan_spent |= !failed.is_empty();
        for text in failed {
            self.note(&text);
        }
        if let Some(why) = broke {
            // The scene is back as that thread left it. Nothing is lent
            // again: drags are posed here, as they are without lending.
            self.pose_worker = false;
            self.loan_spent = true;
            // Edits that were landing when it happened may be half on the
            // stage, and the history does not know of them.
            let names: Vec<_> = underway.iter().map(|(_, label)| label.as_str()).collect();
            let unsure = match landing && !names.is_empty() {
                true => format!(
                    " \"{}\" may be missing or cannot be undone: look before you save.",
                    names.join("\", \"")
                ),
                false => String::new(),
            };
            self.note(&format!(
                "Posing a drag failed ({why}). The scene is back and drags go on without \
                 it.{unsure} Save your work and start ovRig again."
            ));
        }
        if let Some((arrival, why)) = flight.errand.opened {
            self.show(flight.scene, arrival)?;
            if let Some(why) = why {
                self.note(&why);
            }
            return Ok(());
        }
        self.scene = flight.scene;
        if !self.scene.compiling() {
            // The next time it is away is counted anew.
            self.waits_since = None;
        }
        self.authored_away += flight.authored;
        self.viewport.scene_back();
        self.viewport.arrived(flight.changes);
        if let Some(usda) = flight.usda {
            self.viewport.restage(usda);
        }
        // Back on this thread, which edits from here on.
        self.pump_live();
        let errand = flight.errand;
        if errand.left_live {
            // The scene dropped its steps with the session's layer.
            self.session.history.clear();
        }
        if let Some(stamps) = errand.stamps {
            self.session.stamps = stamps;
        }
        if let Some((ask, reply)) = errand.stage {
            self.session.stage.answer(ask, reply);
        }
        if let Some((request, reply)) = errand.text {
            ovrig_scene::text_answered(&mut self.session, &request, reply);
        }
        if errand.compiled {
            // What the tools read while it compiled was of the rig before.
            self.session.structure_epoch += 1;
            self.session.history.touch();
        }
        let gone = errand.taken_back.as_ref().map_or(0, |back| back.steps);
        forget_undos(
            &mut self.session.outbox,
            gone.saturating_sub(errand.told),
            &errand.landed,
        );
        if let Some(back) = errand.taken_back {
            // In the order they were made, so the first is told of last.
            for _ in 0..back.steps {
                let label = self.session.forget_step().unwrap_or_default();
                self.turn_down(&Step::Edit, &label, &back.why);
            }
        }
        if flying.poses {
            // As long as the drag was, and no commit.
            let missed = flying
                .left
                .lock()
                .map_or(true, |left| !left.missed.is_empty());
            self.loan_spent |= missed || !flying.recalls;
            if let Some(called) = flying.called.get().filter(|_| pose_log()) {
                let back = called.elapsed().as_secs_f64() * 1e3;
                eprintln!("ovrig: the lent scene was back {back:.2} ms after it was called");
            }
        } else {
            self.commits.longest = self
                .commits
                .longest
                .max(flying.since.elapsed().as_secs_f64());
        }
        for Landed {
            step,
            label,
            result,
            left,
            back,
        } in errand.landed
        {
            self.session.over(&step);
            match result {
                Ok(()) => {
                    for one in &left {
                        self.turn_down(&step, &label, &one.why);
                    }
                    let step = self.session.left_out(step, &label, left);
                    self.session.stepped(step, label);
                    self.commits.landed += 1;
                }
                // Nothing to undo is no news to whoever asked.
                Err(error)
                    if matches!(step, Step::Undo | Step::Redo)
                        && error.status == Status::NotFound => {}
                Err(error) => {
                    if let Some(transaction) = back {
                        let why = notice_text(&error.to_string());
                        self.session.run_refused(&step, transaction, &why);
                    }
                    self.turn_down(&step, &label, &error.to_string());
                }
            }
        }
        self.catch_up(&flying.left);
        self.replay();
        Ok(())
    }

    /// Says that the scene would not have a step, and why.
    fn turn_down(&mut self, step: &Step, label: &str, why: &str) {
        self.session.turned_down(step, label, &notice_text(why));
        self.note(&format!("{label}: {why}"));
        self.commits.refused += 1;
    }

    /// Shows the pose the scene has made of its commits while it is away
    /// with them.
    fn show_early(&mut self) -> Result<()> {
        let left = self.flight.as_ref().map(|f| f.left.clone());
        let pose = left.and_then(|left| {
            let mut left = left.lock().ok()?;
            let pose = left.pose.take()?;
            Some((pose, left.pose_given.take(), left.pose_number.take()))
        });
        let Some((pose, given, number)) = pose else {
            return Ok(());
        };
        self.fresh = given.or(self.fresh);
        self.viewport.posed(pose, number, &self.session)
    }

    /// Does on the scene what was asked of its stand-in, and has what was
    /// drawn without an answer ask again.
    fn catch_up(&mut self, left: &Mutex<Left>) {
        let Ok(mut left) = left.lock() else {
            return;
        };
        if let Some(pose) = left.pose.take() {
            let shown = self
                .viewport
                .posed(pose, left.pose_number.take(), &self.session);
            self.declined(shown);
        }
        if let Some((values, key_time)) = left.overrides.take() {
            let shown = self.scene.set_overrides_keyed(&values, key_time);
            self.declined(shown.or_else(|e| match e.status {
                Status::Unavailable => Ok(()),
                _ => Err(e),
            }));
        }
        if let Some(curves) = left.curves.take() {
            let shown = self.scene.preview_curves(&curves);
            self.declined(shown);
        }
        if !left.missed.is_empty() {
            self.commits.missed += left.missed.len() as u64;
            if std::env::var_os("OVRIG_RECALL_LOG").is_some() {
                eprintln!("ovrig: drawn without an answer: {:?}", left.missed);
            }
            self.session.history.touch();
        }
    }

    /// Reports an input the app could not carry out and carries on: on
    /// stderr, and for [`NOTICE_SECONDS`] at the top of the viewport. A
    /// command that fails (a key no layer can take, an edit target that
    /// is muted) leaves the stage as it was.
    pub fn declined<T>(&mut self, result: Result<T>) {
        if let Err(error) = result {
            self.note(&error.to_string());
        }
    }

    fn note(&mut self, text: &str) {
        eprintln!("ovrig: {text}");
        self.notice = Some((notice_text(text), Until::Shown(0)));
        self.notice_calm = false;
    }

    /// Shows what a tool has to say that is no refusal.
    fn say(&mut self, text: &str) {
        eprintln!("ovrig: {text}");
        self.notice = Some((text.to_string(), Until::Shown(0)));
        self.notice_calm = true;
    }

    /// The note on show about a declined input.
    pub fn notice(&self) -> Option<&str> {
        self.notice.as_ref().map(|(text, _)| text.as_str())
    }

    /// What to say of a press that waits, or of an undo on its way, once
    /// the scene has been away for [`WAIT_SECONDS`]: nothing else shows that
    /// it was taken.
    fn waiting(&mut self) -> Option<&'static str> {
        let lent = self.flight.as_ref().is_some_and(|f| f.poses && !f.released);
        // Also while the scene is here and its rig compiles.
        if lent || !(self.waits() || self.scene.compiling() || self.queued()) {
            self.waits_since = None;
            return None;
        }
        let since = *self.waits_since.get_or_insert(self.clock);
        if self.clock - since < WAIT_SECONDS {
            return None;
        }
        match self.held.iter().rfind(|held| held.first()) {
            Some(Held::Gesture(Gesture::Tap { .. })) => Some("Click waits for the scene"),
            Some(Held::Gesture(
                Gesture::DragBegin { .. } | Gesture::Drag { .. } | Gesture::DragEnd { .. },
            )) => Some("Drag waits for the scene"),
            Some(_) => Some("Input waits for the scene"),
            None if self.session.reverting() => Some("Updating the scene"),
            None => None,
        }
    }

    /// Says that input waits, which nothing else shows. An undo or a redo
    /// says so at once: what it takes back can itself still wait for the
    /// rig, a stroke on a shape that is being made.
    fn say_turns(&mut self) {
        let waiting = self.waiting();
        let action = |held: &Held| match held {
            Held::Key(chord) => self.input_map.action_for_key(chord).cloned(),
            Held::Gesture(gesture) => self.action_of(gesture),
            _ => None,
        };
        let turns = self.held.iter().filter_map(action);
        let turns: Vec<_> = turns
            .filter(|a| matches!(a, Action::Undo | Action::Redo))
            .collect();
        let what = match turns.last() {
            Some(Action::Redo) => "Redo",
            Some(_) => "Undo",
            None => {
                let Some(text) = waiting else {
                    self.notice.take_if(|(_, until)| *until == Until::Turned);
                    return;
                };
                // What is being opened, or was declined, is not talked over.
                let free = match &self.notice {
                    None | Some((_, Until::Turned | Until::Mended)) => true,
                    Some((_, until)) => self.notice_calm && *until != Until::Gone,
                };
                if free {
                    self.notice = Some((text.to_string(), Until::Turned));
                    self.notice_calm = true;
                }
                return;
            }
        };
        // Why something was declined is not talked over.
        let stands = |(_, until): &(String, Until)| *until != Until::Mended;
        if self.notice.as_ref().is_some_and(stands) && !self.notice_calm {
            return;
        }
        let text = match turns.len() {
            1 => format!("{what} waits for the rig"),
            many => format!("{what} waits for the rig ({many} steps)"),
        };
        self.notice = Some((text, Until::Turned));
        self.notice_calm = true;
    }

    /// Says that a rig stands still because it does not evaluate, which an
    /// edit from outside or a file can bring about, for as long as it does.
    /// Whatever else there is to say goes before it.
    fn say_bad_rig(&mut self) {
        let bad = self.scene.bad_rig();
        if bad != self.bad_rig.as_ref().map(|(bad, _)| bad.clone()) {
            self.bad_rig = bad.map(|bad| {
                let text = bad_rig_text(self.scene.as_ref(), &bad);
                eprintln!("ovrig: {text}");
                (bad, text)
            });
            self.notice.take_if(|(_, until)| *until == Until::Mended);
        }
        if let (Some((_, text)), None) = (&self.bad_rig, &self.notice) {
            self.notice = Some((text.clone(), Until::Mended));
            self.notice_calm = false;
        }
    }

    fn draw_notice(&mut self) {
        self.say_turns();
        let Some((text, until)) = &mut self.notice else {
            return;
        };
        match *until {
            Until::Gone | Until::Turned | Until::Mended => {}
            Until::Shown(0) => *until = Until::Shown(1),
            Until::Shown(_) => *until = Until::Clock(self.clock + NOTICE_SECONDS),
            Until::Clock(end) if self.clock > end => {
                self.notice = None;
                return;
            }
            Until::Clock(_) => {}
        }
        // One a tool has up is about what the hand is on: this goes under
        // it, and not at all where it says the same.
        let above = self.session.notice.as_ref();
        if above
            .is_some_and(|(_, said)| said.contains(text.as_str()) || text.contains(said.as_str()))
        {
            self.notice = None;
            return;
        }
        let under = above.map(|(rect, _)| rect.max.y + 8.0);
        let mut pane = self.viewport.view().rect;
        // A panel docked down the pane's left has the place under it.
        let top = pane.min.y + 25.0;
        let docked = |c: &&ovrig_types::Rect| {
            c.min.x <= pane.min.x + 1.0 && c.min.y <= top && c.max.y > top && c.max.x < pane.max.x
        };
        if let Some(dock) = self.viewport.claims.iter().find(docked) {
            pane.min.x = dock.max.x;
        }
        // The box is as wide as its text and no wider than the pane; text
        // too long for that is cut to fit inside it.
        let room = (pane.width() - 32.0 - 24.0).max(0.0);
        let text = &ovrig_types::font::fit(text, room, 13.0);
        let width = ovrig_types::font::width(text, 13.0) + 24.0;
        let rect = ovrig_types::Rect::from_xywh(
            (pane.min.x + pane.max.x - width) / 2.0,
            under.unwrap_or(pane.min.y + 12.0),
            width,
            26.0,
        );
        let list = &mut self.viewport.editor_overlay;
        let line = if self.notice_calm {
            ovrig_overlay::theme::LINE
        } else {
            ovrig_types::Rgba::new(0.85, 0.37, 0.42, 1.0)
        };
        let layer = ovrig_overlay::layers::HUD + 20;
        list.rect(rect, 6.0, ovrig_overlay::theme::PANEL, line, layer);
        let at = ovrig_types::Vec2::new(rect.min.x + 12.0, rect.min.y + 6.0);
        list.text(at, 13.0, ovrig_overlay::theme::TEXT, text, layer + 1);
    }

    /// Waits for the commits in flight and the ones waiting to land. For
    /// tests and headless runs, which have no frames to spend: a window
    /// never calls this.
    pub fn wait_for_commits(&mut self) -> Result<()> {
        loop {
            self.launch(None)?;
            if !self.busy() {
                return Ok(());
            }
            if self.flight.as_ref().is_some_and(|f| f.poses) {
                // Lent for a drag: it comes back when it is called.
                self.hurry();
            }
            while !self.flight.as_ref().is_some_and(|f| f.handle.is_finished()) {
                std::thread::yield_now();
            }
            self.land()?;
        }
    }

    /// Waits for what the File menu asked of the stage, as
    /// [`App::wait_for_commits`] does for commits: for tests only.
    pub fn wait_for_stage(&mut self) -> Result<()> {
        self.wait_for_commits()?;
        self.launch_text(None)?;
        while self
            .flight
            .as_ref()
            .is_some_and(|f| !f.handle.is_finished())
        {
            std::thread::yield_now();
        }
        self.land()?;
        self.launch_stage(None)?;
        while self
            .flight
            .as_ref()
            .is_some_and(|f| !f.handle.is_finished())
            || self
                .opening
                .as_ref()
                .is_some_and(|o| !o.handle.is_finished())
        {
            std::thread::yield_now();
        }
        self.land()?;
        self.reopen()
    }

    /// The viewport's size in pixels: the app's room above the timeline.
    pub fn view_size(&self) -> (u32, u32) {
        (self.size.0, view_height(self.size.1))
    }

    /// One line on the state a script checks: the time, the workspace, the
    /// selection by prim name and how much there is to undo.
    pub fn report(&self) -> String {
        let selected = self.selected_names();
        format!(
            "time {}, workspace {}, {} selected [{}], {} steps to undo",
            self.session.time(),
            self.session.workspace,
            selected.len(),
            selected.join(", "),
            self.session.history.undo_depth()
        )
    }

    /// The selection by prim name, in the order it was made.
    pub fn selected_names(&self) -> Vec<String> {
        self.session
            .selection
            .items()
            .iter()
            .map(|id| {
                self.scene.path_text(*id).map_or_else(
                    |_| format!("{id:?}"),
                    |path| path.rsplit('/').next().unwrap_or("").to_string(),
                )
            })
            .collect()
    }

    /// Whether the last frame's camera stands outside the box around
    /// everything drawn with every corner of the box in the viewport: what
    /// it saw when so, and what is wrong otherwise.
    pub fn framed(&mut self) -> std::result::Result<String, String> {
        let (lo, hi) = self.scene.bounds().ok_or("the scene draws nothing")?;
        let view = self.viewport.view().clone();
        let eye = view.eye();
        if (0..3).all(|k| lo[k] <= eye[k] && eye[k] <= hi[k]) {
            return Err(format!(
                "the camera at {eye:.2?} is inside {lo:.2?}..{hi:.2?}"
            ));
        }
        for corner in 0..8 {
            let pick = |k: usize| if corner >> k & 1 == 0 { lo[k] } else { hi[k] };
            let at = [pick(0), pick(1), pick(2)];
            let seen = view.project(at).is_some_and(|p| view.rect.contains(p));
            if !seen {
                return Err(format!("the corner {at:.2?} is out of view"));
            }
        }
        let size = ovrig_types::math::length(ovrig_types::math::sub(hi, lo));
        let away = ovrig_types::math::length(ovrig_types::math::sub(
            eye,
            ovrig_types::math::scaled(ovrig_types::math::add(lo, hi), 0.5),
        ));
        Ok(format!(
            "framed: {size:.2} across, seen from {away:.2} away"
        ))
    }

    /// The size the panes are laid out in: the window under its strip.
    /// Pointer samples are in these pixels, from its top-left.
    pub fn size(&self) -> (u32, u32) {
        self.size
    }

    /// The whole window's size: the app's room and the strip over it.
    pub fn window_size(&self) -> (u32, u32) {
        (self.size.0, self.size.1 + self.strip_height)
    }

    /// Lays the panes out for a new window size: under the strip, the
    /// viewport above and the timeline across the bottom.
    pub fn resize(&mut self, width: u32, height: u32) -> Result<()> {
        let width = width.max(1);
        let room = height.saturating_sub(self.strip_height).max(1);
        self.viewport.resize(width, view_height(room))?;
        self.viewport
            .renderer_mut()
            .resize_window(width, room + self.strip_height)?;
        self.timeline.rect = timeline_rect(width, room);
        self.size = (width, room);
        Ok(())
    }

    /// The strip the shell draws across the main window's top, `height`
    /// pixels high, over the app's room: drawn with the window, the
    /// viewport and the timeline under it. A new height lays the panes out
    /// again in the same window.
    pub fn set_strip(&mut self, height: u32, list: &DrawList) -> Result<()> {
        if height != self.strip_height {
            let (width, window) = self.window_size();
            self.strip_height = height;
            self.resize(width, window)?;
        }
        if self.strip != *list {
            self.strip.clone_from(list);
        }
        Ok(())
    }

    /// How high the strip over the app's room is.
    pub fn strip_height(&self) -> u32 {
        self.strip_height
    }

    /// The strip and the timeline under it, in window pixels.
    fn draw_chrome(&mut self) {
        self.timeline_list.clear();
        self.timeline.draw(&self.session, &mut self.timeline_list);
        let before = std::mem::take(&mut self.chrome_list);
        let top = ovrig_types::Vec2::new(0.0, self.strip_height as f32);
        self.chrome_list
            .append(&self.strip, ovrig_types::Vec2::new(0.0, 0.0));
        self.chrome_list.append(&self.timeline_list, top);
        self.chrome_changes += u64::from(self.chrome_list != before);
    }

    /// Feeds one key press from the shell. Returns whether it was bound.
    pub fn key(&mut self, chord: &KeyChord) -> Result<bool> {
        self.touched();
        if self.input_map.action_for_key(chord) == Some(&Action::Tool(QUIT.into())) {
            self.close();
            return Ok(true);
        }
        if self.asks_to_close() {
            if let Some(command) = on_a_question(chord) {
                self.answer_close(command)?;
            }
            return Ok(true);
        }
        // A focused editor takes every key. One that types a character
        // is left for the shell to send as text.
        if self.host.wants_keys(&self.session) {
            let types = !chord.ctrl
                && !chord.alt
                && (chord.key == "space" || chord.key.chars().count() == 1);
            if types {
                return Ok(false);
            }
            if self.queues() {
                self.wait_with(Held::Key(chord.clone()));
                return Ok(true);
            }
            self.host.key(
                chord,
                &mut self.session,
                self.scene.as_mut(),
                self.viewport.view(),
            )?;
            return Ok(true);
        }
        // A field that is typed in has the keys that edit, and none of those
        // reaches the scene.
        if self.wants_text() {
            if let Some(input) = TextInput::from_chord(chord) {
                self.text(&input)?;
                return Ok(true);
            }
        }
        self.hotkey(chord)
    }

    /// Runs what a key is bound to.
    fn hotkey(&mut self, chord: &KeyChord) -> Result<bool> {
        // A held key is in force at once, whatever else is going on.
        if let Some(ovrig_input::Action::Hold(hold)) = self.input_map.action_for_key(chord) {
            let hold = *hold;
            self.hold(hold, true);
            return Ok(true);
        }
        if self.queues() {
            let action = self.input_map.action_for_key(chord).cloned();
            if !self.turn_now(action)? {
                self.wait_with(Held::Key(chord.clone()));
            }
            return Ok(true);
        }
        // Escape puts a menu away before it means anything else.
        if *chord == KeyChord::plain("escape") && self.viewport.close_menu() {
            return Ok(true);
        }
        // A panel everything waits behind takes the keys: Escape puts it
        // away and the others do nothing under it.
        if self.host.modal(&self.session) {
            if let Some(command) = on_a_question(chord) {
                self.answer_close(command)?;
            }
            return Ok(true);
        }
        // In the node graph Tab makes a node, as it did in UsdNoodles.
        let creates = *chord == KeyChord::plain("tab") && self.session.workspace == "rig.graph";
        let action = if creates {
            ovrig_input::Action::Tool("noodles.create".into())
        } else {
            let Some(action) = self.input_map.action_for_key(chord).cloned() else {
                return Ok(false);
            };
            action
        };
        // Nothing to undo is not an error worth stopping the frame.
        let _ = self.run_action(&action);
        Ok(true)
    }

    fn hold(&mut self, hold: ovrig_input::Hold, down: bool) {
        match hold {
            ovrig_input::Hold::StepSnap => self.session.holds.step = down,
            ovrig_input::Hold::GridSnap => self.session.holds.grid = down,
            ovrig_input::Hold::Pick => self.session.holds.pick = down,
        }
    }

    /// A key let go, by its name: what it held is over. The modifiers it
    /// went down with may have gone first, so they do not count.
    pub fn key_up(&mut self, key: &str) {
        if let Some(ovrig_input::Action::Hold(hold)) =
            self.input_map.action_for_key(&KeyChord::plain(key))
        {
            let hold = *hold;
            self.hold(hold, false);
        }
    }

    /// Lets go of every held key: the window lost the keyboard and will
    /// not hear them come up.
    pub fn release_holds(&mut self) {
        self.session.holds = ovrig_core::Holds::default();
    }

    /// Whether a tool has a text field open. The shell then sends the
    /// keyboard and the input method to [`App::text`] instead of
    /// [`App::key`].
    pub fn wants_text(&self) -> bool {
        !self.asks_to_close()
            && (self.timeline.editing_range() || self.host.wants_text(&self.session))
    }

    /// Whether a tool's editor is focused and takes every key. The shell
    /// then sends each key press to [`App::key`], repeats too, and to
    /// [`App::text`] what that leaves.
    pub fn wants_keys(&self) -> bool {
        !self.asks_to_close() && self.host.wants_keys(&self.session)
    }

    /// Feeds one text edit from the shell. Returns whether a field took it.
    pub fn text(&mut self, input: &TextInput) -> Result<bool> {
        self.touched();
        if self.asks_to_close() {
            return Ok(true);
        }
        // Escape puts the field's menu away before it leaves the field.
        if *input == TextInput::Cancel && self.viewport.close_menu() {
            return Ok(true);
        }
        if self.queues() && *input != TextInput::Paste {
            self.wait_with(Held::Text(input.clone()));
            return Ok(true);
        }
        let Some(input) = &self.with_clipboard(None, input) else {
            return Ok(true);
        };
        if self.queues() {
            self.wait_with(Held::Text(input.clone()));
            return Ok(true);
        }
        // An end of the timeline's range being typed takes the keyboard.
        if self.timeline.text(input, &mut self.session) {
            return Ok(true);
        }
        self.host.text(
            input,
            &mut self.session,
            self.scene.as_mut(),
            self.viewport.view(),
        )
    }

    /// A scroll wheel or trackpad scroll. A panel under the pointer that
    /// scrolls takes it; over the scene, lines up dolly in. An open menu
    /// holds the view still and scrolls its list.
    pub fn scroll(&mut self, lines: f32) -> Result<()> {
        self.touched();
        if self.asks_to_close() {
            return Ok(());
        }
        if self.busy() && self.held.is_empty() && self.over_scene(self.pointer_at) {
            // The camera needs no scene.
            self.viewport.camera.dolly(1.1f32.powf(lines));
            return Ok(());
        }
        if self.queues() {
            self.wait_with(Held::Scroll(lines));
            return Ok(());
        }
        if lines == 0.0 {
            return Ok(());
        }
        let wheel = Gesture::Scroll {
            position: self.pointer_at,
            lines,
        };
        if self.viewport.menu_open() {
            // The open menu's list takes the wheel.
            return self.route(vec![wheel]);
        }
        let declined = self.host.dispatch(
            vec![ovrig_viewport::ViewportEvent::Gesture(wheel)],
            &mut self.session,
            self.scene.as_mut(),
            self.viewport.view(),
        )?;
        if !declined.is_empty() {
            self.viewport.camera.dolly(1.1f32.powf(lines));
        }
        Ok(())
    }

    /// Whether nothing is between the pointer and the scene: no panel, menu
    /// or timeline.
    fn over_scene(&self, at: ovrig_types::Vec2) -> bool {
        self.viewport.view().rect.contains(at)
            && !self.viewport.claimed_at(at)
            && !self.viewport.menu_open()
            && !self.host.modal(&self.session)
    }

    /// Composes the window's pixels: the strip across the top, and under
    /// it the viewport's frame above the timeline. A backend that presents
    /// to its own surface leaves the viewport area as the backdrop; its own
    /// swapchain covers it.
    pub fn present(&mut self, window: &mut Image) -> Result<()> {
        let (width, height) = self.window_size();
        let anew = window.width != width || window.height != height;
        if anew {
            window.resize(width, height);
        }
        // Straight into its rows of the window where the renderer can.
        let top = self.strip_height;
        let read = (self.viewport).read_color_at(window, top, &mut self.view_image);
        let rows = match read {
            Ok(rows) => rows,
            Err(error) if error.status == ovrig_types::Status::Unavailable => {
                raster::backdrop(window);
                self.view_image.height
            }
            Err(error) => return Err(error),
        };
        let before = self.chrome_changes;
        self.draw_chrome();
        // The strip and the timeline are drawn over what they left in the
        // image, which they let through, so they settle over a few frames.
        // Once the timeline has, it stays until something changes: only the
        // rows down to it are drawn, for the strip hangs over the viewport
        // and the timeline's edge reaches a row into it.
        let edge = self.strip_height + rows;
        if !anew && self.chrome_changes == before && self.timeline_rests {
            raster::draw_rows(window, &self.chrome_list, 0..edge);
        } else {
            let first = (edge as usize * window.width as usize).min(window.pixels.len());
            let under = window.pixels[first..].to_vec();
            raster::draw(window, &self.chrome_list);
            self.timeline_rests = window.pixels[first..] == under;
        }
        Ok(())
    }

    /// How many of the window's pixels a point takes: the app lays out in
    /// points and the renderer draws the viewport, its overlay and the
    /// chrome that many times as large. Lay the window out again
    /// ([`App::resize`]) at its size in points after.
    pub fn set_ui_scale(&mut self, scale: f32) -> Result<()> {
        self.viewport.renderer_mut().set_ui_scale(scale)?;
        self.ui_scale = self.viewport.renderer_mut().ui_scale();
        Ok(())
    }

    /// What [`App::set_ui_scale`] set: 1 until a window presents.
    pub fn ui_scale(&self) -> f32 {
        self.ui_scale
    }

    /// Hands the shell's window to the renderer's GPU presenter. Fails with
    /// `Unavailable` when the renderer has none; the shell then presents
    /// [`App::present`]'s pixels instead.
    pub fn attach_window(&mut self, window: NativeWindow, options: PresentOptions) -> Result<()> {
        let (width, height) = self.window_size();
        self.viewport
            .renderer_mut()
            .attach_window(window, width, height, options)?;
        self.window = Some((window, options));
        Ok(())
    }

    /// Where something on a tool's panel is, for a script to tap there
    /// ([`ovrig_tools::Tool::target`]).
    pub fn target(&mut self, tool: &str, what: &str) -> Option<ovrig_types::Vec2> {
        if tool == "field" {
            return self.field_target(None, what);
        }
        if tool == "menu" {
            return self.viewport.menu_target(what);
        }
        if tool == "view" {
            return self.viewport.target(what);
        }
        if tool == "timeline" {
            let named = |b: &ovrig_timeline::Transport| b.name() == what;
            let button = ovrig_timeline::Transport::ALL.into_iter().find(named)?;
            let rect = self.timeline.transport(button)?;
            let middle = |a: f32, b: f32| (a + b) * 0.5;
            return Some(ovrig_types::Vec2::new(
                middle(rect.min.x, rect.max.x),
                middle(rect.min.y, rect.max.y),
            ));
        }
        let pane = self.viewport.view().rect;
        self.host.target(tool, pane, what)
    }

    /// Whether the renderer has a weight field's mesh to draw.
    pub fn heat_shown(&self) -> bool {
        self.viewport.heat_shown()
    }

    /// Whether the renderer presents into the window itself.
    pub fn presents_window(&self) -> bool {
        self.viewport.renderer().presents_window()
    }

    /// Presents the strip, the viewport's frame under it and the timeline
    /// into the attached window on the GPU: the same picture as
    /// [`App::present`]. With `read_back`, keeps a copy for
    /// [`App::read_presented`].
    pub fn present_window(&mut self, read_back: bool) -> Result<()> {
        self.draw_chrome();
        self.viewport.renderer_mut().present_window(
            (0, self.strip_height),
            &self.chrome_list,
            read_back,
        )
    }

    /// The frames in the timeline's key lane, or none when the workspace
    /// has no such lane.
    pub fn lane_keys(&self) -> Vec<f64> {
        self.timeline
            .lanes
            .iter()
            .find_map(|lane| match lane {
                ovrig_timeline::Lane::Keys(keys) => Some(keys.clone()),
                _ => None,
            })
            .unwrap_or_default()
    }

    /// What the renderer has shown so far and how long it was waited for.
    pub fn shown(&self) -> ovrig_render::Shown {
        let mut shown = self.viewport.renderer().shown();
        shown.changes += self.chrome_changes;
        shown
    }

    /// The world points of every mesh the renderer draws, for a script to
    /// compare frame by frame. A renderer that reads the stage itself has
    /// what it was last given of a rig's pose.
    pub fn drawn_meshes(&self) -> drawn::Meshes {
        if self.viewport.renderer().takes_solids() {
            return self.viewport.renderer().solid_points();
        }
        let mut meshes: Vec<_> = self.viewport.drawn_points().into_iter().collect();
        meshes.sort_by_key(|(id, _)| id.0);
        meshes.into_iter().map(|(_, points)| points).collect()
    }

    /// What the last [`App::present_window`] with `read_back` showed.
    pub fn read_presented(&mut self, image: &mut Image) -> Result<()> {
        self.viewport.renderer_mut().read_presented(image)
    }

    /// Runs a tool or menu command by id, as its hotkey or marking-menu item
    /// would (`gizmo.rotate`, `workspace.rig.rig`, `playback.play`).
    pub fn command(&mut self, id: &str) -> Result<()> {
        self.touched();
        if id == QUIT {
            self.close();
            return Ok(());
        }
        if self.asks_to_close() {
            // Only what answers it.
            return match id == "dismiss" || id.starts_with("answer.") {
                true => self.answer_close(id),
                false => Ok(()),
            };
        }
        if id == MATERIALS {
            // It asks nothing of the scene.
            self.session.materials = !self.session.materials;
            return Ok(());
        }
        if self.queues() || self.not_now(id) {
            self.wait_with(Held::Command(id.to_string()));
            return Ok(());
        }
        self.run_action(&Action::Tool(id.to_string()))
    }

    /// Whether a tool is to be given a command a frame later.
    fn not_now(&mut self, id: &str) -> bool {
        let view = self.viewport.view();
        let (session, scene) = (&mut self.session, self.scene.as_mut());
        self.host.not_now(id, session, scene, view)
    }

    /// Mover prims whose name is `name`, in every rig.
    pub fn movers_named(&self, name: &str) -> Vec<ovrig_types::PathId> {
        let mut found = Vec::new();
        for rig in self.scene.rigs() {
            for mover in self.scene.movers(rig) {
                let named = self
                    .scene
                    .path_text(mover.prim)
                    .is_ok_and(|path| path.rsplit('/').next() == Some(name));
                if named && !found.contains(&mover.prim) {
                    found.push(mover.prim);
                }
            }
        }
        found
    }

    /// The world position of the first mover named `name`, from the newest
    /// published pose.
    pub fn probe(&self, name: &str) -> Option<[f64; 3]> {
        let prim = *self.movers_named(name).first()?;
        let world = match self.scene.control_frame(prim) {
            Ok(frame) => frame.world,
            Err(_) => *self.viewport.view().world.get(&prim)?,
        };
        Some(ovrig_types::math::translation(&world))
    }

    /// Every mesh's points as the renderer was last given them, with those a
    /// hand has ahead of the stage, for a script to check that a rig still
    /// deforms what is drawn.
    pub fn shown_points(&self) -> Vec<(ovrig_types::PathId, Vec<f32>)> {
        let mut meshes = self.stage_points();
        if let Some(live) = &self.session.live.points {
            let shown = meshes.iter_mut().find(|(id, _)| *id == live.mesh);
            if let Some((_, points)) = shown {
                points.clone_from(&live.points);
            }
        }
        meshes
    }

    /// The same as the stage has them, without what a hand has.
    pub fn stage_points(&self) -> Vec<(ovrig_types::PathId, Vec<f32>)> {
        let posed = self.viewport.shown_points().iter();
        let mut meshes: Vec<_> = posed.map(|(id, p)| (*id, p.to_vec())).collect();
        meshes.sort_by_key(|(id, _)| id.0);
        meshes
    }

    /// An attribute's value at the current time, previews included: of the
    /// first mover named `prim`, or of the prim at `prim` when that is a
    /// path. `None` when there is no such attribute or it is not numeric.
    pub fn value(&mut self, prim: &str, attribute: &str) -> Option<Vec<f64>> {
        let path = if prim.starts_with('/') {
            prim.to_string()
        } else {
            let mover = *self.movers_named(prim).first()?;
            self.scene.path_text(mover).ok()?
        };
        let id = self.scene.path_id(&format!("{path}.{attribute}")).ok()?;
        self.scene.attribute_value(id)
    }

    /// The first number of an attribute a hand holds ahead of the stage, as
    /// the renderer was handed it: of a prim by its name or its path.
    pub fn ahead(&self, prim: &str, attribute: &str) -> Option<f64> {
        self.session
            .live
            .values
            .iter()
            .filter(|held| held.name == attribute)
            .find(|held| {
                self.scene
                    .path_text(held.prim)
                    .is_ok_and(|path| path == prim || path.rsplit('/').next() == Some(prim))
            })
            .and_then(|held| held.numbers.first().copied())
    }

    fn run_action(&mut self, action: &Action) -> Result<()> {
        let view = self.viewport.view();
        self.host
            .settle(&mut self.session, self.scene.as_mut(), view)?;
        match action {
            // With the commits, away from here: an undo recomposes and
            // evaluates as much as the edit did.
            Action::Undo => {
                self.host
                    .undo(&mut self.session, self.scene.as_mut(), self.viewport.view())?
            }
            Action::Redo => self.session.redo(),
            Action::TogglePlay => self.session.toggle_play(),
            Action::SetKey => {
                ovrig_workspace::set_key(&mut self.session, self.scene.as_mut())?;
            }
            Action::Step(frames) => self.session.step(*frames),
            Action::FirstFrame => {
                self.session.playing = false;
                self.session.set_time(self.session.play_range().0);
            }
            Action::LastFrame => {
                self.session.playing = false;
                self.session.set_time(self.session.play_range().1);
            }
            Action::NextKey | Action::PrevKey => {
                // A scene away on a commit has no layers to tell of.
                if !self.busy() {
                    self.key_lane
                        .refresh_all(self.scene.as_mut(), &self.session);
                }
                let keys = self.scene.key_times(&self.key_lane.timed);
                let now = self.session.time();
                let next = if *action == Action::NextKey {
                    keys.iter().copied().find(|k| *k > now + 1e-6)
                } else {
                    keys.iter().rev().copied().find(|k| *k < now - 1e-6)
                };
                if let Some(time) = next {
                    self.session.playing = false;
                    self.session.set_time(time);
                }
            }
            Action::FrameSelection => {
                // The graph editor frames its selected keys while it is
                // open, the node graph its selected nodes and the subsets
                // panel what its active subset holds.
                let mut taken = false;
                for command in [
                    "graph_editor.frame_selected",
                    "noodles.frame_selected",
                    "subsets.frame_selected",
                ] {
                    taken = taken
                        || self.host.command(
                            command,
                            &mut self.session,
                            self.scene.as_mut(),
                            self.viewport.view(),
                        )?;
                }
                if !taken {
                    self.viewport
                        .frame_selection(self.scene.as_mut(), &self.session);
                }
            }
            Action::WorkspaceRing => {
                // The hotkey steps round the ring, as a flick on it would.
                let ids: Vec<&'static str> = self.host.workspaces().iter().map(|w| w.id).collect();
                let at = ids.iter().position(|id| *id == self.session.workspace);
                let next = ids[at.map_or(0, |i| (i + 1) % ids.len())];
                self.host.switch(&mut self.session, next)?;
            }
            Action::Tool(command) if command == "view.touches" => {
                self.touches.on = !self.touches.on;
            }
            Action::Tool(command) if self.viewport.command(command) => {}
            Action::Tool(command) => {
                self.host.dispatch(
                    vec![ovrig_viewport::ViewportEvent::MenuChosen(command.clone())],
                    &mut self.session,
                    self.scene.as_mut(),
                    self.viewport.view(),
                )?;
            }
            Action::Tools(commands) => {
                for command in commands {
                    let taken = self.host.command(
                        command,
                        &mut self.session,
                        self.scene.as_mut(),
                        self.viewport.view(),
                    )?;
                    if taken {
                        break;
                    }
                }
            }
            _ => {}
        }
        Ok(())
    }

    /// Feeds one pointer sample from the shell. While the scene is away the
    /// camera and the panels' grips still go by it; what a tool is to have
    /// of it waits.
    pub fn pointer(&mut self, sample: &PointerSample) -> Result<()> {
        if sample.phase == PointerPhase::Move && self.recognizer.pressed() {
            let now = std::time::Instant::now();
            // A hand that rested sent nothing meanwhile.
            let rested = std::time::Duration::from_millis(50);
            if (self.moved_last.replace(now)).is_some_and(|last| now - last > rested) {
                self.fresh_before = None;
            }
            self.moved_at = Some(now);
            self.moves += 1;
        } else if sample.phase == PointerPhase::Down {
            self.fresh_before = None;
            if self.flight.as_ref().is_some_and(|f| f.poses) {
                // The drag it is lent for is down already: this is another
                // contact, and whatever it is on has the scene at home
                // before it is handled.
                self.loan_spent = true;
                self.call_home("another contact came down");
            }
        }
        let asks = self.asks_to_close();
        if self.leaving() && !asks {
            self.held.push(Held::Pointer(*sample));
            return Ok(());
        }
        self.pointer_at = sample.position;
        self.session.modifiers = sample.modifiers;
        if sample.phase == PointerPhase::Hover {
            // It changes nothing, and may go on for as long as one looks.
            self.touched_at = self.clock;
        } else {
            self.touched();
        }
        self.touches.feed(sample);
        // The X on a panel takes the pointer before anything else, then a
        // docked panel's grip, then a text field.
        if self.closer_pointer(sample)?
            || !asks && self.grip_pointer(sample)
            || !asks && self.transport_pointer(sample)?
        {
            return Ok(());
        }
        if !asks && self.field_pointer(None, sample)? {
            return Ok(());
        }
        if asks {
            let gestures = self.recognizer.feed(sample);
            return self.route(gestures);
        }
        if sample.phase == PointerPhase::Down && self.busy() {
            let begins = Gesture::DragBegin {
                device: sample.device,
                point: ovrig_input::StrokePoint::from_sample(sample),
                modifiers: sample.modifiers,
                buttons: sample.buttons,
            };
            if !self.viewport.steers(&begins) && self.going_on(&begins).is_none() {
                // A hand is about to need the scene.
                self.hurry();
            }
        }
        let typed = sample.phase == PointerPhase::Down && self.field_takes(sample);
        let claims = sample.phase == PointerPhase::Down && !typed && self.claim(sample);
        if sample.phase == PointerPhase::Down {
            let takes_back = self.host.takes_back(&self.session);
            self.recognizer.takes_back(takes_back);
        }
        let gestures = if claims {
            self.recognizer.claim(sample)
        } else if !typed && self.draws(sample) {
            self.recognizer.draw(sample)
        } else if !typed && self.grips(sample) {
            self.recognizer.grip(sample)
        } else {
            self.recognizer.feed(sample)
        };
        self.route(gestures)
    }

    /// A pointer sample for the X on a panel: a press on one takes it, and
    /// let go on it the panel closes, also while the scene is away unless
    /// it takes the scene to close it. Returns whether the X took the
    /// sample, which then goes nowhere else.
    fn closer_pointer(&mut self, sample: &PointerSample) -> Result<bool> {
        let contact = (sample.device, sample.contact);
        let at = sample.position;
        if self.host.holds_closer(contact) {
            let cancelled = sample.phase == PointerPhase::Cancel;
            if !cancelled && sample.phase != PointerPhase::Up {
                self.host.carry_closer(at);
                return Ok(true);
            }
            let Some(closer) = self.host.release_closer(at, cancelled) else {
                return Ok(true);
            };
            if closer.needs_scene {
                self.command(&closer.command)?;
            } else {
                let view = self.viewport.view();
                let (session, scene) = (&mut self.session, self.scene.as_mut());
                self.host.command(&closer.command, session, scene, view)?;
            }
            return Ok(true);
        }
        self.host.point(at, sample.device);
        let begins = sample.phase == PointerPhase::Down
            && !sample.buttons.secondary
            && !sample.buttons.tertiary
            && !self.viewport.menu_open()
            && !self.viewport.steering();
        Ok(begins && self.host.press_closer(&self.session, at, contact))
    }

    /// A pointer sample for a button of the timeline's: a press lights it,
    /// also while the scene is away, and let go on it its command runs, as a
    /// key for it would. Returns whether a button took the sample.
    fn transport_pointer(&mut self, sample: &PointerSample) -> Result<bool> {
        let contact = (sample.device, sample.contact);
        if self.transport == Some(contact) {
            match sample.phase {
                PointerPhase::Up | PointerPhase::Cancel => {
                    self.transport = None;
                    self.timeline.carry_transport(sample.position);
                    let button = self.timeline.release_transport();
                    if let (Some(button), PointerPhase::Up) = (button, sample.phase) {
                        self.command(button.command())?;
                    }
                }
                _ => self.timeline.carry_transport(sample.position),
            }
            return Ok(true);
        }
        let begins = sample.phase == PointerPhase::Down
            && self.transport.is_none()
            && !sample.buttons.secondary
            && !sample.buttons.tertiary
            && !self.viewport.menu_open()
            && !self.viewport.steering()
            && !self.host.modal(&self.session);
        let at = sample.position;
        if !begins || !self.timeline.press_transport(at, &mut self.session) {
            return Ok(false);
        }
        // An editor with the keyboard lets go of it, as for any press off it.
        let pane = self.viewport.view().rect;
        self.host.blur(&self.session, pane, at);
        self.transport = Some(contact);
        Ok(true)
    }

    /// Whether a mouse or a pen comes down on a tool's handle: its drag
    /// begins with the press, as a brush's does, and the handle follows the
    /// first move, not the one that has gone far enough to tell a drag from
    /// a tap. A finger keeps that way to go: it lands less surely, and a tap
    /// that misses the control beside a handle must not nudge the pose.
    /// Let go at once where it was pressed, it was a tap on what lies beneath.
    fn grips(&mut self, sample: &PointerSample) -> bool {
        let begins = Gesture::DragBegin {
            device: sample.device,
            point: ovrig_input::StrokePoint::from_sample(sample),
            modifiers: sample.modifiers,
            buttons: sample.buttons,
        };
        sample.phase == PointerPhase::Down
            && matches!(
                sample.device,
                ovrig_types::PointerDevice::Mouse | ovrig_types::PointerDevice::Pen
            )
            && !sample.buttons.secondary
            && !sample.buttons.tertiary
            && !sample.modifiers.alt
            && !self.session.holds.pick
            && self.viewport.leaves(&begins)
            && self.host.grabs_at(
                sample.position,
                &mut self.session,
                self.scene.as_mut(),
                self.viewport.view(),
            )
    }

    /// Whether a contact comes down with a brush in hand where that draws.
    fn draws(&mut self, sample: &PointerSample) -> bool {
        let begins = Gesture::DragBegin {
            device: sample.device,
            point: ovrig_input::StrokePoint::from_sample(sample),
            modifiers: sample.modifiers,
            buttons: sample.buttons,
        };
        // What a tap would pick here is not painted over.
        let taps = Gesture::Tap {
            device: sample.device,
            position: sample.position,
            modifiers: sample.modifiers,
        };
        sample.phase == PointerPhase::Down
            && !sample.buttons.secondary
            && !sample.buttons.tertiary
            && !sample.modifiers.alt
            && !self.session.holds.pick
            && self.viewport.leaves(&begins)
            && self.viewport.leaves(&taps)
            && self.host.draws_at(
                &begins,
                &mut self.session,
                self.scene.as_mut(),
                self.viewport.view(),
            )
    }

    /// Notes the tool a contact that comes down is claimed by, if one does.
    fn claim(&mut self, sample: &PointerSample) -> bool {
        if self.viewport.menu_open() || self.viewport.steering() {
            return false;
        }
        let tool = self.host.claims_press(
            sample.position,
            sample.device,
            &mut self.session,
            self.scene.as_mut(),
            self.viewport.view(),
        );
        let contact = (sample.device, sample.contact);
        self.claimed.retain(|(down, _)| *down != contact);
        self.claimed.extend(tool.map(|tool| (contact, tool)));
        tool.is_some()
    }

    /// Tells the tool a contact is claimed by that it is down, has moved or
    /// is up again. None waits for anything. Returns whether the gesture was such.
    fn press(&mut self, gesture: &Gesture) -> Result<bool> {
        let (down, ends) = match gesture {
            Gesture::Press {
                contact, device, ..
            }
            | Gesture::Carry {
                contact, device, ..
            } => ((*device, *contact), false),
            Gesture::Release {
                contact, device, ..
            } => ((*device, *contact), true),
            _ => return Ok(false),
        };
        let Some(n) = self.claimed.iter().position(|(c, _)| *c == down) else {
            return Ok(true);
        };
        let tool = self.claimed[n].1;
        if ends {
            self.claimed.remove(n);
        }
        let view = self.viewport.view();
        let (session, scene) = (&mut self.session, self.scene.as_mut());
        self.host.give(tool, gesture, session, scene, view)?;
        Ok(true)
    }

    /// Asks for the scene back as soon as it has written what it left with.
    fn hurry(&self) {
        if let Some(flying) = &self.flight {
            flying.wanted.store(true, Ordering::Relaxed);
            if flying.called.get().is_none() {
                flying.called.set(Some(std::time::Instant::now()));
            }
        }
    }

    /// Holds input that needs the scene until it is back.
    fn wait_with(&mut self, input: Held) {
        if std::env::var_os("OVRIG_RECALL_LOG").is_some() {
            match &input {
                Held::Gesture(gesture) => eprintln!("ovrig: waits for the scene: {gesture:?}"),
                Held::Pointer(sample) => {
                    eprintln!("ovrig: waits for the scene: {:?}", sample.phase)
                }
                _ => eprintln!("ovrig: waits for the scene: a key or a command"),
            }
        }
        self.hurry();
        if !self.queued() {
            self.behind = self.host.modal(&self.session);
        }
        self.held.push(input);
    }

    /// The tool that takes a tap or a drag begun now without the scene, if
    /// nothing done before it still waits.
    fn going_on(&mut self, gesture: &Gesture) -> Option<&'static str> {
        if self.replacing()
            || self.queued()
            || self.session.reverting()
            || !self.viewport.leaves(gesture)
            || self.input_map.action_for_gesture(gesture).is_some()
        {
            return None;
        }
        self.host.goes_on(
            gesture,
            &mut self.session,
            self.scene.as_mut(),
            self.viewport.view(),
        )
    }

    /// Gives a tool that needs no scene what it takes without one: a stroke
    /// begins, goes on and ends while the one before it lands. Returns
    /// whether the gesture was such.
    fn go_on(&mut self, gesture: &Gesture) -> Result<bool> {
        let (device, begins, ends) = match gesture {
            Gesture::Tap {
                device, position, ..
            } => (Some(*device), Some(*position), true),
            Gesture::DragBegin { device, point, .. } => {
                (Some(*device), Some(point.position), false)
            }
            Gesture::Drag { device, .. } => (Some(*device), None, false),
            Gesture::DragEnd { device, .. } | Gesture::DragLost { device, .. } => {
                (Some(*device), None, true)
            }
            Gesture::Cancel => (None, None, true),
            _ => return Ok(false),
        };
        if let Some(at) = begins {
            if self.going.is_some() {
                // Another hand, while the first still draws.
                return Ok(false);
            }
            self.going = self.going_on(gesture).zip(device);
            if self.going.is_some() {
                let pane = self.viewport.view().rect;
                self.host.blur(&self.session, pane, at);
            }
        }
        let Some((tool, with)) = self.going else {
            return Ok(false);
        };
        if device.is_some_and(|device| device != with) {
            return Ok(false);
        }
        if ends {
            self.going = None;
        }
        // Where the pointer was before the stroke is old news by now.
        self.held
            .retain(|held| !matches!(held, Held::Gesture(Gesture::Hover { .. })));
        if let Gesture::DragLost { device, .. } = gesture {
            self.take_back(*device)?;
            return Ok(true);
        }
        let taken = self.host.give(
            tool,
            gesture,
            &mut self.session,
            self.scene.as_mut(),
            self.viewport.view(),
        );
        let off = self.host.put_off(gesture);
        if begins.is_some() && (off || !matches!(taken, Ok(true))) {
            self.going = None;
        }
        taken.map(|taken| taken && !off)
    }

    /// A gesture made while the scene is away: one that moves the camera
    /// does and one a tool takes without the scene goes to it, unless
    /// something before it still waits, and any other waits.
    fn route_away(&mut self, gesture: Gesture) -> Result<()> {
        if self.drag_on_loan(&gesture)? {
            return Ok(());
        }
        let first = !self
            .held
            .iter()
            .any(|held| matches!(held, Held::Gesture(g) if !matches!(g, Gesture::Hover { .. })));
        if first && self.viewport.steers(&gesture) {
            let gesture = ended(gesture);
            let nothing = |_: &Session| ovrig_overlay::MenuContent::default();
            self.viewport.handle(&gesture, &self.session, &nothing)?;
            return Ok(());
        }
        let action = self.action_of(&gesture);
        if !self.turn_now(action)? && !self.go_on(&gesture)? {
            self.wait_gesture(gesture);
        }
        Ok(())
    }

    /// What a gesture asks for: a tap of some fingers, or of a history puck.
    fn action_of(&self, gesture: &Gesture) -> Option<Action> {
        match self.viewport.history_puck(gesture) {
            Some(ovrig_viewport::UNDO) => Some(Action::Undo),
            Some(_) => Some(Action::Redo),
            None => self.input_map.action_for_gesture(gesture),
        }
    }

    /// Asks for an undo or a redo without the scene: it goes behind the
    /// steps on their way, and what it comes to can be shown at once. With a
    /// hand at work, something before it that waits, or a stage about to go,
    /// it waits too. Returns whether it was asked for.
    fn turn_now(&mut self, action: Option<Action>) -> Result<bool> {
        let Some(action) = action.filter(|a| matches!(a, Action::Undo | Action::Redo)) else {
            return Ok(false);
        };
        if self.leaving()
            || self.queued()
            || self.in_hand()
            || self.viewport.menu_open()
            || self.host.modal(&self.session)
        {
            return Ok(false);
        }
        self.hurry();
        // Nothing to undo is not an error worth stopping the frame.
        let _ = self.run_action(&action);
        Ok(true)
    }

    /// The platform took away the contact that was making a drag while
    /// another goes on: whoever has the drag puts it back, as for a cancel.
    /// Returns whether anybody but the camera had it.
    fn take_back(&mut self, device: ovrig_types::PointerDevice) -> Result<bool> {
        if self.scrubs == Some(device) {
            self.scrubs = None;
            self.timeline.handle(&Gesture::Cancel, &mut self.session);
            self.preview_timeline_keys();
            return Ok(true);
        }
        self.host.take_back(
            device,
            &mut self.session,
            self.scene.as_mut(),
            self.viewport.view(),
        )
    }

    /// Holds a gesture until the scene is back.
    fn wait_gesture(&mut self, gesture: Gesture) {
        if matches!(gesture, Gesture::Hover { .. }) {
            // Only where the pointer ended up is of use later.
            self.held
                .retain(|held| !matches!(held, Held::Gesture(Gesture::Hover { .. })));
            self.held.push(Held::Gesture(gesture));
        } else {
            self.wait_with(Held::Gesture(gesture));
        }
    }

    /// Authors the key move a middle drag on the timeline finished with. A
    /// selected span follows its keys; a refused move is noted.
    fn move_timeline_keys(&mut self) {
        let Some(moved) = self.timeline.take_key_move() else {
            return;
        };
        let done = ovrig_tools::key_shift::shift_keys(
            self.scene.as_mut(),
            &mut self.session,
            &moved.frames,
            moved.delta,
            moved.copy,
        );
        match done {
            // The preview stays up until the edit has landed.
            Ok(true) => {
                self.key_preview = None;
                if moved.ranged {
                    self.timeline.shift_span(moved.delta);
                }
            }
            Ok(false) => {}
            Err(error) => self.note(&error.to_string()),
        }
    }

    /// Shows the pose a middle drag on the timeline makes as its keys go:
    /// the rigs read the moved curves in place of the stage's, frame by
    /// frame of the drag. A place the keys cannot go shows none.
    fn preview_timeline_keys(&mut self) {
        let delta = self.timeline.key_drag().map(|drag| drag.delta);
        if delta == self.key_preview {
            return;
        }
        let edits = self.timeline.key_drag().and_then(|drag| {
            ovrig_tools::key_shift::shifts(
                self.scene.as_ref(),
                &self.key_lane.curves,
                &drag.frames,
                drag.delta,
                drag.copy,
            )
            .ok()
        });
        self.key_preview = delta;
        let shown = self.scene.preview_curves(&edits.unwrap_or_default());
        self.declined(shown.or_else(|e| match e.status {
            Status::Unavailable => Ok(()),
            _ => Err(e),
        }));
    }

    fn route(&mut self, gestures: Vec<Gesture>) -> Result<()> {
        let pane = self.viewport.view().rect;
        for mut gesture in gestures {
            // A finger set to add to the selection taps as with Shift, but
            // for a brush, to which Shift means something else.
            if let Gesture::Tap {
                device, modifiers, ..
            } = &mut gesture
            {
                let brush = !self.session.mesh_panel.is_empty();
                modifiers.shift |= !brush && preferences::adds(&self.session, *device);
            }
            if matches!(gesture, Gesture::DragBegin { .. }) {
                // Its tool has not said yet that the scene may be lent.
                self.session.lendable = None;
            }
            if self.press(&gesture)? {
                continue;
            }
            if self.asks_to_close() {
                let view = self.viewport.view();
                let (session, scene) = (&mut self.session, self.scene.as_mut());
                self.host.give("file", &gesture, session, scene, view)?;
                continue;
            }
            if self.field_gesture(None, &gesture)? {
                continue;
            }
            if self.away() {
                self.route_away(gesture)?;
                continue;
            }
            if self.queues() || self.too_soon(&gesture) {
                // The camera has nothing to wait for.
                self.route_away(gesture)?;
                continue;
            }
            // A handle let go at once comes with a tap on what lies beneath:
            // with nothing there, what is selected stays in hand.
            let through = std::mem::take(&mut self.through);
            self.session.through_handle = through && matches!(gesture, Gesture::Tap { .. });
            if let Gesture::DragLost { device, .. } = gesture {
                self.through = true;
                if self.take_back(device)? {
                    continue;
                }
            }
            let gesture = ended(gesture);
            if matches!(gesture, Gesture::DragEnd { .. } | Gesture::Cancel) {
                self.going = None;
            }
            if let Some(action) = self.input_map.action_for_gesture(&gesture) {
                // Nothing to undo is not an error worth stopping the frame.
                let _ = self.run_action(&action);
                continue;
            }
            // What another hand draws is none of a scrub's.
            let beside = matches!(gesture, Gesture::Drag { device, .. } | Gesture::DragEnd { device, .. }
                if self.scrubs.is_some_and(|with| with != device));
            if !beside
                && !self.viewport.menu_open()
                && self.timeline.handle(&gesture, &mut self.session)
            {
                match gesture {
                    Gesture::DragBegin { device, .. } => self.scrubs = Some(device),
                    Gesture::DragEnd { .. } | Gesture::Cancel => self.scrubs = None,
                    _ => {}
                }
                self.move_timeline_keys();
                self.preview_timeline_keys();
                continue;
            }
            // A tap or a drag off a tool's focused editor takes the
            // keyboard from it, whoever the gesture then goes to.
            let on_a_field = self.fields.menu && self.viewport.menu_open();
            self.fields.menu = on_a_field;
            match &gesture {
                // What is chosen from a field's menu is for that field.
                _ if on_a_field => {}
                Gesture::Tap { position, .. } => self.host.blur(&self.session, pane, *position),
                Gesture::DragBegin { point, .. } => {
                    self.host.blur(&self.session, pane, point.position)
                }
                _ => {}
            }
            // No menu opens over a panel everything waits behind.
            if matches!(gesture, Gesture::MenuOpen { .. }) && self.host.modal(&self.session) {
                continue;
            }
            if self.tool_menu(&gesture) {
                continue;
            }
            // A menu is about what the pen is over when it opens.
            let aimed = match &gesture {
                Gesture::MenuOpen { position, .. } if self.viewport.offers_menu(*position) => {
                    Some(self.aim_menu(*position))
                }
                _ => None,
            };
            if aimed.is_some() {
                self.host.menu_opening(
                    &mut self.session,
                    self.scene.as_mut(),
                    self.viewport.view(),
                );
            }
            let host = &self.host;
            let menu = |session: &Session| host.menu_content(session);
            let mut events = self.viewport.handle(&gesture, &self.session, &menu)?;
            // From the brush's own wheel to the one it stood in for, at the
            // same place.
            let mut edits = Vec::new();
            events.retain(|e| match e {
                ovrig_viewport::ViewportEvent::MenuChosen(id) if on_a_field => {
                    edits.push(id.clone());
                    false
                }
                _ => true,
            });
            for id in edits {
                self.chosen_for_field(None, &id)?;
            }
            let asks = |e: &ovrig_viewport::ViewportEvent| {
                matches!(e, ovrig_viewport::ViewportEvent::MenuChosen(id)
                    if id == ovrig_tools::studio::RIG_MENU)
            };
            if events.iter().any(asks) {
                events.retain(|e| !asks(e));
                self.rig_menu()?;
            }
            // What was chosen before its tool can have it waits, and all
            // that comes after it.
            let mut later = Vec::new();
            events.retain(|e| match e {
                ovrig_viewport::ViewportEvent::MenuChosen(id) if self.not_now(id) => {
                    later.push(id.clone());
                    false
                }
                _ => true,
            });
            for id in later {
                self.wait_with(Held::Command(id));
            }
            if let Some((title, kept)) = aimed {
                self.viewport.title_menu(&title);
                if let Some(selection) = kept {
                    self.session.selection = selection;
                }
            }
            let declined = self.host.dispatch(
                events,
                &mut self.session,
                self.scene.as_mut(),
                self.viewport.view(),
            )?;
            for gesture in &declined {
                self.viewport.decline(gesture, &self.session)?;
            }
            if self.host.put_off(&gesture) {
                // Back to wait, with all that comes after it.
                self.wait_gesture(gesture);
            }
            if self.viewport.menu_stale() {
                let content = if self.viewport.menu_of_tool() {
                    self.host.menu_again(&self.session)
                } else {
                    self.host.menu_opening(
                        &mut self.session,
                        self.scene.as_mut(),
                        self.viewport.view(),
                    );
                    self.host.menu_content(&self.session)
                };
                self.viewport.relabel_menu(content);
            }
        }
        Ok(())
    }

    /// Opens the wheel of the brush in hand where a menu is asked for on
    /// what it works on. Returns whether there was one.
    fn tool_menu(&mut self, gesture: &Gesture) -> bool {
        let Gesture::MenuOpen { device, position } = gesture else {
            return false;
        };
        if !self.viewport.offers_menu(*position) && !self.viewport.on_panel(*position) {
            return false;
        }
        let menu = self.host.menu_instead(
            *position,
            *device,
            &mut self.session,
            self.scene.as_mut(),
            self.viewport.view(),
        );
        self.session.menu_at = menu.is_some().then_some(*position);
        let own = menu.is_some();
        if let Some(menu) = menu {
            self.viewport.open_menu(menu);
        }
        own
    }

    /// Opens the workspace's wheel, pinned, where the brush's own was.
    fn rig_menu(&mut self) -> Result<()> {
        let Some(at) = self.session.menu_at else {
            return Ok(());
        };
        let (title, kept) = self.aim_menu(at);
        self.host
            .menu_opening(&mut self.session, self.scene.as_mut(), self.viewport.view());
        let host = &self.host;
        let menu = |session: &Session| host.menu_content(session);
        let open = Gesture::MenuOpen {
            device: ovrig_types::PointerDevice::Mouse,
            position: at,
        };
        for gesture in [open, Gesture::MenuRelease { position: at }] {
            self.viewport.handle(&gesture, &self.session, &menu)?;
        }
        self.viewport.title_menu(&title);
        if let Some(selection) = kept {
            self.session.selection = selection;
        }
        Ok(())
    }

    /// The control under a window position, picked as a click there picks:
    /// the control whose wire is under it, then the control whose touch
    /// region on the character is under it. Only
    /// off every region is it the nearest control whose origin is drawn
    /// within reach, since an origin near the pen can belong to a control
    /// buried in the limb, or to one behind it.
    pub fn control_under(&mut self, position: ovrig_types::Vec2) -> Option<ovrig_types::PathId> {
        const REACH: f32 = 28.0;
        let view = self.viewport.view().clone();
        let wired = ovrig_tools::control_wires::control_at(
            self.scene.as_mut(),
            &self.session,
            &view,
            position,
        );
        if wired.is_some() {
            return wired;
        }
        let touched = self.touched_control(position);
        if touched.is_some() {
            return touched;
        }
        let mut best: Option<(f32, ovrig_types::PathId)> = None;
        for rig in self.scene.rigs() {
            for mover in self.scene.movers(rig) {
                if mover.role != ovrig_types::RigRole::Control
                    || self.session.hidden.contains(&mover.prim)
                {
                    continue;
                }
                let Some(world) = view.world.get(&mover.prim) else {
                    continue;
                };
                let origin = ovrig_types::math::translation(world);
                let Some(at) = view.project(origin) else {
                    continue;
                };
                let far = at.distance(position);
                if far <= REACH
                    && !best.is_some_and(|(d, _)| far >= d)
                    && self.scene.control_drawn(mover.prim)
                {
                    best = Some((far, mover.prim));
                }
            }
        }
        best.map(|(_, prim)| prim)
    }

    /// The control whose touch region on the character is under a window
    /// position.
    fn touched_control(&mut self, position: ovrig_types::Vec2) -> Option<ovrig_types::PathId> {
        let (origin, direction) = self.viewport.view().ray(position);
        let hit = self.scene.touch_cast(origin, direction)?;
        let regions = self.scene.touch_regions();
        (regions.iter())
            .find(|r| r.region == hit.region)
            .map(|r| r.control)
            .filter(|c| c.is_valid() && !self.session.hidden.contains(c))
    }

    /// Aims the menu about to open at what is under `position`. Over a
    /// control the menu is that control's: it becomes the selection unless
    /// it is already part of it, so the menu acts on what it was opened on.
    /// In a rigging workspace it is the same for the mesh under the pen,
    /// and the mesh comes first, but for a touch region while Touch Pose is
    /// on there: the menu is about what a click at the same place selects. Over anything else
    /// the menu is the scene's, and the selection is set aside while the
    /// items are gathered; it is handed back to put in place again.
    /// Returns the menu's title too.
    fn aim_menu(&mut self, position: ovrig_types::Vec2) -> (String, Option<ovrig_core::Selection>) {
        self.session.menu_at = Some(position);
        // With Touch Pose on there, a click on a region is its control's.
        let touching =
            self.session.workspace != "animate" && ovrig_tools::touch_pose::active(&self.session);
        let touched = touching.then(|| self.touched_control(position)).flatten();
        let under = touched
            .or_else(|| self.mesh_under(position))
            .or_else(|| self.control_under(position));
        match under {
            Some(prim) => (self.aim_at(prim), None),
            None => {
                let kept = std::mem::take(&mut self.session.selection);
                ("Scene".to_string(), Some(kept))
            }
        }
    }

    /// Makes `prim` what the menu acts on, unless it is already part of
    /// the selection, and returns the menu's title: its name and how many
    /// more are selected with it. A selected operator of the mesh under
    /// the pen stays selected, since the menu on its mesh is about it
    /// still, and the title names both.
    fn aim_at(&mut self, prim: ovrig_types::PathId) -> String {
        let leaf = |scene: &dyn Scene, prim: ovrig_types::PathId| {
            scene
                .path_text(prim)
                .ok()
                .and_then(|path| path.rsplit('/').next().map(str::to_string))
                .unwrap_or_default()
        };
        let operator = self.session.selection.lead().filter(|lead| {
            self.scene
                .deformers()
                .iter()
                .any(|d| d.mover == *lead && d.mesh == prim)
        });
        if let Some(operator) = operator {
            return format!(
                "{} on {}",
                leaf(self.scene.as_ref(), operator),
                leaf(self.scene.as_ref(), prim)
            );
        }
        if !self.session.selection.items().contains(&prim) {
            self.session
                .selection
                .apply(ovrig_core::SelectMode::Replace, &[prim]);
        }
        let name = leaf(self.scene.as_ref(), prim);
        let more = self.session.selection.items().len().saturating_sub(1);
        if more > 0 {
            format!("{name} +{more}")
        } else {
            name
        }
    }

    /// The drawn mesh under a window position, as posed, in the rigging
    /// workspaces, where a menu is about the mesh under the pen. `None` in
    /// Animate, where a menu off every control stays the scene's.
    pub fn mesh_under(&mut self, position: ovrig_types::Vec2) -> Option<ovrig_types::PathId> {
        if !self.session.workspace.starts_with("rig.") {
            return None;
        }
        let (origin, direction) = self.viewport.view().ray(position);
        self.scene
            .mesh_cast(origin, direction)
            .map(|hit| hit.mesh)
            .filter(|mesh| mesh.is_valid() && !self.session.hidden.contains(mesh))
    }

    /// Advances time and renders one frame.
    pub fn frame(&mut self, now: f64, dt: f64) -> Result<()> {
        let began = std::time::Instant::now();
        self.clock = now;
        if self.touch_set != self.session.touch {
            self.touch_set = self.session.touch;
            self.recognizer.configure(hand::config(&self.touch_set));
            hand::bind(&mut self.input_map, &self.touch_set);
        }
        if let Some(remembered) = &mut self.remembered {
            remembered.follow(&self.session);
        }
        self.land()?;
        self.reopen()?;
        self.starting &= self.opening.is_some() || !self.settled();
        self.see_closing();
        if self.busy() {
            return self.still(now);
        }
        self.viewport.clock = now;
        self.replay();
        self.see_closing();
        self.pump_live();
        // The text editor, an undo or a live participant can move the
        // stage's startTimeCode or endTimeCode; the timeline follows.
        self.session.set_range(self.scene.time_range().working());
        let held = self.held_still(now);
        self.route(held)?;
        self.see_panels(now)?;
        self.session.advance(dt);
        self.timeline.observe(now, &self.session);
        // The scene leaves at the end of a frame that was drawn with what
        // it is to do, and never from under a hand: what it says to this
        // frame is what the next ones go by until it is back.
        // Nothing is begun, a save least of all, once the edits are let go of.
        let let_go = self.session.closing.leave > Leave::Saving;
        if !let_go {
            self.session.leave_run();
        }
        let leaves = self.errands() && !self.in_hand() && !let_go;
        self.loan_spent &= self.recognizer.dragging();
        self.posed_here &= self.recognizer.dragging();
        self.net();
        let lends = !leaves && self.lends();
        // This frame draws the pose of what the hand last gave.
        let moved_at = self.moved_at.take();
        if self.recognizer.dragging() && self.scene.overriding() {
            self.fresh = self.fresh.or(moved_at);
            self.posed_here |= moved_at.is_some();
        }
        // The pose first, so the wires and handles are drawn where it has them.
        self.viewport
            .follow(self.scene.as_mut(), &mut self.session)?;
        self.say_bad_rig();
        // The docked panels say where they are, and their grips, as they
        // draw.
        self.session.undocked.docked.clear();
        let memo = if leaves || lends {
            let mut asked = Recording::new(self.scene.as_mut());
            self.host
                .draw(&mut self.session, &mut asked, &mut self.viewport)?;
            Some(asked.into_memo()).filter(Memo::holds)
        } else {
            self.host
                .draw(&mut self.session, self.scene.as_mut(), &mut self.viewport)?;
            None
        };
        self.draw_over(now);
        let events = self
            .viewport
            .frame(self.scene.as_mut(), &mut self.session)?;
        // A pick changes what the tools ask: they are drawn with it first.
        let events_none = events.is_empty();
        let leaves = leaves && events_none;
        self.host.dispatch(
            events,
            &mut self.session,
            self.scene.as_mut(),
            self.viewport.view(),
        )?;
        self.key_lane.refresh(self.scene.as_mut(), &self.session);
        // The inputs of one frame can take many times the budget, so none are
        // sampled under a hand, or while one turns the wheel or types, or in
        // a frame of playback that was not kept and is late as it is: those
        // it plays are kept as they are shown.
        let room = began.elapsed().as_secs_f64() * 1e3 < WARM_ROOM_MS;
        let idle = !self.recognizer.pressed() && self.is_still();
        if self.session.playing && room || !self.session.playing && idle {
            self.warmed = self.scene.warm(self.session.range, WARM_BUDGET_MS);
        }
        self.host.configure_timeline(
            &self.session,
            self.scene.as_ref(),
            &self.key_lane.timed,
            &mut self.timeline,
        );
        // Not before the drag's first pose, which this thread makes.
        if lends && events_none && self.posed_here {
            return self.launch_pose(memo);
        }
        if !leaves {
            self.let_go_of_shapes(now);
            self.copy_for_shapes();
            return Ok(());
        }
        // One errand at a time: the commits, then what waited behind them.
        if !self.session.outbox.is_empty() || self.scene.compiling() {
            self.launch(memo)
        } else if self.session.text_request.is_some() && !self.away() {
            self.launch_text(memo)
        } else if self.session.stage.next().is_some() {
            self.launch_stage(memo)
        } else if self.viewport.wants_stage() {
            self.launch_restage(memo)
        } else {
            self.launch_warm(memo)
        }
    }

    /// What contacts that are held still come to: a menu over the scene, or
    /// that of a text field.
    fn held_still(&mut self, now: f64) -> Vec<Gesture> {
        let (host, timeline, session) = (&self.host, &self.timeline, &self.session);
        let viewport = &self.viewport;
        self.recognizer.tick(now, |at| {
            let on = (at, ovrig_types::PointerDevice::Touch);
            !viewport.claimed_at(at) && !timeline.rect.contains(at)
                || fields::field_at(host, timeline, session, None, on).is_some()
        })
    }

    /// Draws a frame while the scene is away: the picture as it was, from
    /// where the camera now is, under the panels and handles drawn from what
    /// the scene last said.
    fn still(&mut self, now: f64) -> Result<()> {
        self.commits.held_frames += 1;
        self.show_early()?;
        self.pass_cover();
        let gestures = self.held_still(now);
        self.route(gestures)?;
        self.see_closing();
        let slipped = self.net();
        debug_assert!(!slipped, "lent with no drag that may be, and not called");
        if !self.flight.as_ref().is_some_and(|f| f.recalls) {
            return self.viewport.hold();
        }
        self.viewport.clock = now;
        self.session.undocked.docked.clear();
        // What this frame asks of a scene whose drag has ended, and is not
        // told: only its own questions count.
        let released = self.flight.as_ref().filter(|f| f.released);
        if let Some(mut left) = released.and_then(|f| f.left.lock().ok()) {
            left.asked.clear();
        }
        let drawn = self
            .host
            .draw(&mut self.session, self.scene.as_mut(), &mut self.viewport);
        // Values a tool put up as it drew are a drag's too.
        self.number_left();
        self.pass_cover();
        // The frames after a drag that ended while lent ask what the
        // drag's frames did not: where the handles are in the pose it left.
        // The thread that has the scene tells what it was asked before the
        // commits land; a frame with a question still open is not put on
        // screen, and the one before stands, with the handles where the
        // hand left them, until the scene is home.
        if let Some(flying) = self.flight.as_ref().filter(|f| f.released) {
            let open = flying.left.lock().is_ok_and(|left| !left.asked.is_empty());
            if drawn.is_ok() && open {
                self.commits.kept_back += 1;
                if pose_log() {
                    eprintln!("ovrig: a frame after the release is kept back");
                }
                return self.viewport.hold();
            }
        }
        if let Err(error) = drawn {
            // It wanted what the scene had not said. The last frame stands
            // until the scene can say it.
            eprintln!("ovrig: a frame without the scene: {error}");
            if let Some(flying) = &mut self.flight {
                flying.recalls = false;
            }
            self.hurry();
            return self.viewport.hold();
        }
        self.draw_over(now);
        self.commits.live_frames += 1;
        // A frame of a loan that asked what the stand-in could not say has
        // the scene back for the next.
        let missed = |f: &Flying| f.poses && f.left.lock().map_or(true, |l| !l.missed.is_empty());
        if self.flight.as_ref().is_some_and(missed) {
            self.call_home("a frame asked what the stand-in could not say");
        }
        self.viewport.still(&mut self.session)
    }

    /// What the app itself draws over the tools.
    fn draw_over(&mut self, now: f64) {
        self.see_behind();
        if let Some(text) = self.session.said.take() {
            self.say(&text);
        }
        self.draw_notice();
        self.draw_dock_hint();
        self.touches.draw(&mut self.viewport.editor_overlay, now);
    }

    /// How many frames the scene's background workers have warmed.
    pub fn warmed(&self) -> u64 {
        self.warmed
    }

    /// Runs `frames` frames at the scene's frame rate with playback on.
    pub fn run_headless(&mut self, frames: u32) -> Result<()> {
        let dt = 1.0 / self.session.range.fps.max(1.0);
        self.session.playing = true;
        for i in 0..frames {
            self.wait_for_commits()?;
            self.frame(i as f64 * dt, dt)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ovrig_types::{PointerDevice, PointerPhase};

    #[cfg(feature = "native-scene")]
    mod bad_rig;
    mod closing;
    mod fields;
    #[cfg(feature = "native-scene")]
    mod trees;
    mod walk;
    #[cfg(feature = "native-scene")]
    mod wire;

    #[test]
    fn the_strip_and_the_timeline_look_as_if_drawn_every_frame() {
        use ovrig_types::{Rgba, Vec2};
        let mut app = null_app("animate");
        let mut kept = Image::default();
        let mut each = Image::default();
        let mut rested = 0;
        for i in 0..60 {
            let mut strip = DrawList::default();
            let ink = Rgba::new(0.9, 0.3, 0.2, 0.5);
            let x = 30.0 * (i / 20) as f32;
            strip.disc(Vec2::new(x, 14.0), 9.0, ink, 0);
            app.set_strip(28, &strip).unwrap();
            app.frame(f64::from(i) / 60.0, 1.0 / 60.0).unwrap();
            rested += u32::from(app.timeline_rests);
            app.present(&mut kept).unwrap();
            let (width, height) = app.window_size();
            if each.width != width || each.height != height {
                each.resize(width, height);
            }
            let mut view = Image::default();
            app.viewport.read_color(&mut view).unwrap();
            raster::blit(&mut each, &view, 0, app.strip_height);
            raster::draw(&mut each, &app.chrome_list);
            assert!(kept == each, "frame {i}");
        }
        assert!(rested > 20, "drawn anew in all but {rested} of 60 frames");
    }

    #[test]
    fn a_rig_that_does_not_evaluate_is_told_from_a_skin_left_out() {
        let mut scene = NullScene::new();
        let mesh = scene.path_id("/Shot/HeroArm").unwrap();
        let said = |stands| {
            let bad = BadRig {
                rig: mesh,
                stands,
                fault: RigFault::SkinWeights { mesh, points: 3 },
                reason: String::new(),
            };
            bad_rig_text(&scene, &bad)
        };
        let why = "HeroArm: 3 points have invalid skin weights, so";
        assert_eq!(
            said(true),
            format!("{why} the rig can't move until they are fixed")
        );
        assert_eq!(
            said(false),
            format!("{why} the mesh doesn't follow the rig until they are fixed")
        );
    }

    #[test]
    fn a_notice_is_the_reason_without_the_plumbing() {
        assert_eq!(
            notice_text(
                "Set rz on ElbowFK: InvalidArgument: commit: edit: /Shot/Rig/Controls/ElbowFK.avars:rz is not keyed: layer Base is locked"
            ),
            "Set rz on ElbowFK: ElbowFK.avars:rz is not keyed: layer Base is locked"
        );
        let mut app = null_app("animate");
        assert_eq!(app.notice(), None);
        app.declined::<()>(Err(Error::new(Status::InvalidArgument, "no such thing")));
        assert_eq!(app.notice(), Some("no such thing"));
        app.frame(1.0, 1.0 / 60.0).unwrap();
        assert!(app.notice().is_some());
        // The first frame with it took this long, and it was not yet seen.
        app.frame(1.0 + NOTICE_SECONDS * 2.0, 1.0 / 60.0).unwrap();
        assert!(app.notice().is_some());
        app.frame(1.0 + NOTICE_SECONDS * 3.0, 1.0 / 60.0).unwrap();
        app.frame(2.0 + NOTICE_SECONDS * 3.0, 1.0 / 60.0).unwrap();
        assert_eq!(app.notice(), None);
    }

    fn null_app(workspace: &str) -> App {
        let options = Options {
            backend: Backend::Null,
            size: (1280, 720),
            workspace: workspace.into(),
            ..Options::default()
        };
        App::new(&options).unwrap()
    }

    #[test]
    fn the_wires_go_where_the_body_goes_in_the_same_frame() {
        let mut app = null_app("animate");
        let shot = |app: &mut App, at: f64| {
            app.frame(at, 0.0).unwrap();
            let mut view = Image::default();
            app.viewport.read_color(&mut view).unwrap();
            view
        };
        for i in 0..5 {
            shot(&mut app, f64::from(i));
        }
        let before = shot(&mut app, 5.0);
        app.run_action(&Action::LastFrame).unwrap();
        let first = shot(&mut app, 5.1);
        let mut rested = shot(&mut app, 5.2);
        for i in 0..30 {
            rested = shot(&mut app, 6.0 + f64::from(i));
        }
        // Which pieces of the wires the body hides may be a few frames old
        // while the time runs; where they are may not.
        let off = |view: &Image| {
            let both = view.pixels.iter().zip(&rested.pixels);
            both.filter(|(a, b)| a != b).count()
        };
        let (moved, late) = (off(&before), off(&first));
        assert!(moved > 2000, "the jump moves the rig: {moved} pixels");
        assert!(
            late * 8 < moved,
            "{late} of {moved} pixels came a frame late"
        );
    }

    #[test]
    fn input_while_a_commit_has_the_scene_is_held_and_played_when_it_is_back() {
        let mut app = null_app("animate");
        let hand = app.scene.path_id("/Rig/Arm_L/hand_ctl").unwrap();
        app.session
            .selection
            .apply(ovrig_core::SelectMode::Replace, &[hand]);
        app.frame(0.0, 1.0 / 60.0).unwrap();
        let tx = app.scene.path_id("/Rig/Arm_L/hand_ctl.avars:tx").unwrap();
        let before = app.scene.attribute_value(tx);
        app.session.commit(
            ovrig_core::Transaction {
                label: "Move hand_ctl".into(),
                commands: vec![ovrig_core::Command::SetValues {
                    attribute: tx,
                    time: f64::NAN,
                    values: vec![2.5],
                }],
            },
            false,
        );
        app.command("gizmo.rotate").unwrap();
        app.frame(0.1, 1.0 / 60.0).unwrap();
        assert!(app.busy());
        // The scene is away: an undo waits for it rather than fail.
        assert!(app.key(&KeyChord::ctrl("z")).unwrap());
        assert_eq!(app.session.history.undo_depth(), 0);
        app.wait_for_commits().unwrap();
        assert!(!app.busy());
        // Landed, then undone by the key that was held.
        assert_eq!(app.commit_log().landed, 2);
        assert_eq!(app.session.history.undo_depth(), 0);
        assert_eq!(app.session.history.redo_depth(), 1);
        assert_eq!(app.scene.attribute_value(tx), before);
    }

    /// The app over a demo rig whose edits compile until the flag is up, and
    /// refuse the first if told why.
    fn compiling_app(breaks: Option<&str>) -> (App, ovrig_types::PathId, Arc<AtomicBool>) {
        let mut app = null_app("rig.rig");
        let done = Arc::new(AtomicBool::new(false));
        let mut scene = NullScene::new();
        scene.compiles = Some(done.clone());
        scene.breaks = breaks.map(str::to_string);
        let tx = scene.path_id("/Rig/Arm_L/hand_ctl.avars:tx").unwrap();
        app.scene = Box::new(scene);
        (app, tx, done)
    }

    /// Draws frames until the scene is back.
    fn until_home(app: &mut App) {
        app.frame(1.0, 1.0 / 60.0).unwrap();
        while app.busy() {
            app.frame(1.0, 1.0 / 60.0).unwrap();
        }
    }

    #[test]
    fn a_compile_leaves_the_scene_here_and_what_is_edited_meanwhile_goes_together() {
        let (mut app, tx, done) = compiling_app(None);
        leave(&mut app, tx, 1.0);
        until_home(&mut app);
        assert!(app.scene.compiling() && !app.settled());
        assert_eq!(app.commit_log().landed, 1);
        assert_eq!(app.scene.attribute_value(tx), Some(vec![1.0]));
        for value in [2.0, 3.0] {
            leave(&mut app, tx, value);
            app.frame(2.0, 1.0 / 60.0).unwrap();
            assert!(!app.busy(), "the scene stays, and the edit waits");
        }
        assert_eq!(app.commit_log().landed, 1);
        let read = app.session.structure_epoch;
        done.store(true, Ordering::Relaxed);
        until_home(&mut app);
        assert_eq!(app.commit_log().landed, 3);
        assert!(app.session.structure_epoch > read, "tools read it again");
        assert_eq!(app.scene.attribute_value(tx), Some(vec![3.0]));
        app.wait_for_commits().unwrap();
        assert!(app.settled() && !app.scene.compiling());
        assert_eq!(app.session.history.undo_depth(), 3);
    }

    #[test]
    fn an_edit_a_rig_does_not_evaluate_with_is_taken_back_and_an_undo_of_it_is_done() {
        let (mut app, tx, done) = compiling_app(Some("edit: a loop"));
        let before = app.scene.attribute_value(tx);
        leave(&mut app, tx, 1.0);
        until_home(&mut app);
        assert_eq!(app.session.history.undo_depth(), 1);
        app.session.undo();
        done.store(true, Ordering::Relaxed);
        app.wait_for_commits().unwrap();
        assert_eq!(app.scene.attribute_value(tx), before);
        assert_eq!(app.session.history.undo_depth(), 0);
        assert_eq!(app.session.history.redo_depth(), 0);
        assert_eq!(app.notice(), Some("Set tx: a loop"));
    }

    #[test]
    fn an_undo_waits_while_the_stage_is_about_to_go() {
        let mut app = null_app("rig.rig");
        let mut scene = NullScene::new();
        let tx = scene.path_id("/Rig/Arm_L/hand_ctl.avars:tx").unwrap();
        app.scene = Box::new(scene);
        app.lag = std::time::Duration::from_millis(100);
        leave(&mut app, tx, 1.0);
        app.frame(1.0, 1.0 / 60.0).unwrap();
        assert!(app.busy());
        // It opens once the scene is back. An undo now would be an edit of
        // the stage that goes, and nobody agreed to lose one.
        let agreed = app.scene.authored();
        let layer = "next.usda".to_string();
        app.session.stage.ask(StageRequest::Open { layer, agreed });
        assert!(app.leaving());
        app.key(&KeyChord::ctrl("z")).unwrap();
        assert!(app.session.outbox.is_empty());
        assert_eq!(app.held.len(), 1);
    }

    #[test]
    fn undos_of_a_refused_step_go_with_it_and_not_to_the_one_before() {
        let commit = |step: &Step| ovrig_core::Commit {
            step: step.clone(),
            transaction: ovrig_core::Transaction {
                label: String::new(),
                commands: Vec::new(),
            },
            release: false,
            holds: None,
        };
        let left = |waits: &[Step], gone: u32, landed: &[(Step, bool)]| {
            let mut waits: Vec<ovrig_core::Commit> = waits.iter().map(commit).collect();
            let landed: Vec<Landed> = landed
                .iter()
                .map(|(step, taken)| Landed {
                    left: Vec::new(),
                    back: None,
                    step: step.clone(),
                    label: String::new(),
                    result: match taken {
                        true => Ok(()),
                        false => Err(Error::new(Status::InvalidArgument, "no")),
                    },
                })
                .collect();
            forget_undos(&mut waits, gone, &landed);
            waits.into_iter().map(|c| c.step).collect::<Vec<_>>()
        };
        use Step::{Edit, Redo, Undo};
        assert_eq!(left(&[Undo], 0, &[(Edit, true)]), [Undo]);
        assert_eq!(left(&[Undo], 0, &[(Edit, false)]), []);
        assert_eq!(left(&[Undo, Redo], 0, &[(Edit, false)]), []);
        assert_eq!(left(&[Undo, Undo], 0, &[(Edit, false)]), [Undo]);
        assert_eq!(
            left(&[Undo, Undo], 0, &[(Edit, false), (Edit, true)]),
            [Undo]
        );
        // One of an edit made since is that one's.
        assert_eq!(left(&[Edit, Undo], 0, &[(Edit, false)]), [Edit, Undo]);
        assert_eq!(left(&[Undo, Undo], 1, &[]), [Undo]);
        assert_eq!(left(&[Undo], 1, &[(Edit, true)]), [Undo]);
        assert_eq!(left(&[Undo, Redo], 0, &[]), [Undo, Redo]);
    }

    #[test]
    fn materials_are_switched_while_the_scene_is_away_and_stay_so() {
        let mut app = app_painting();
        assert!(app.session.materials && app.session.materials_offered);
        let steps = app.session.history.undo_depth();
        app.lag = std::time::Duration::from_millis(200);
        stroke(&mut app, true);
        app.frame(app.clock + 0.016, 0.016).unwrap();
        assert!(app.busy());
        app.command(MATERIALS).unwrap();
        assert!(app.held.is_empty() && !app.session.materials);
        app.wait_for_commits().unwrap();
        assert_eq!(app.session.history.undo_depth(), steps + 1, "it is no edit");

        // Another stage, and the next run, are shown the same way.
        let (mut app, dir) = file_app("materials");
        app.remember(Remembered::under(&dir.join("state")));
        app.command(MATERIALS).unwrap();
        std::fs::write(dir.join("next.usda"), "#usda 1.0\n").unwrap();
        until_file(&mut app, "storage=files doc=shot.usda");
        app.command("file.open").unwrap();
        until_file(&mut app, "panel=open listing=ready row=next.usda:usd");
        let row = app.target("file", "row:next.usda").unwrap();
        tap(&mut app, row).unwrap();
        until_file(&mut app, "doc=next.usda panel=closed job=none");
        assert!(!app.session.materials && app.session.materials_offered);
        drop(app);
        let mut app = null_app("animate");
        app.remember(Remembered::under(&dir.join("state")));
        assert!(!app.session.materials);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn an_undo_is_asked_for_while_the_scene_is_away() {
        let two = |app: &mut App| {
            app.route(vec![Gesture::MultiTap { fingers: 2 }]).unwrap();
        };
        let key = |app: &mut App| {
            app.key(&KeyChord::ctrl("z")).unwrap();
        };
        for ask in [&key as &dyn Fn(&mut App), &two] {
            let mut app = app_painting();
            let before = weight(&mut app);
            for _ in 0..2 {
                stroke(&mut app, true);
                app.wait_for_commits().unwrap();
            }
            let twice = weight(&mut app);
            assert_ne!(twice, before);
            app.lag = std::time::Duration::from_millis(200);
            // The second and the third are asked for while the ones before
            // are carried out.
            ask(&mut app);
            app.frame(app.clock + 0.016, 0.016).unwrap();
            assert!(app.busy());
            ask(&mut app);
            assert!(app.busy() && app.held.is_empty(), "it does not wait");
            assert_eq!(app.session.outbox.len(), 1);
            app.key(&KeyChord::ctrl("y")).unwrap();
            app.wait_for_commits().unwrap();
            assert_ne!(weight(&mut app), before);
            assert_ne!(weight(&mut app), twice);
            app.key(&KeyChord::ctrl("z")).unwrap();
            app.wait_for_commits().unwrap();
            assert_eq!(weight(&mut app), before);
        }
    }

    #[test]
    fn an_undo_pressed_while_a_step_lands_that_is_refused_leaves_the_one_before() {
        // Refused at once, and once the rig is compiled for it.
        for compiles in [false, true] {
            let mut app = null_app("rig.rig");
            let mut scene = NullScene::new();
            let tx = scene.path_id("/Rig/Arm_L/hand_ctl.avars:tx").unwrap();
            app.scene = Box::new(scene);
            leave(&mut app, tx, 1.0);
            app.wait_for_commits().unwrap();
            let lag = std::time::Duration::from_millis(100);
            if compiles {
                let done = Arc::new(AtomicBool::new(false));
                let mut scene = NullScene::new();
                scene
                    .apply(&ovrig_core::Transaction {
                        label: "Set tx".into(),
                        commands: vec![ovrig_core::Command::SetValues {
                            attribute: tx,
                            time: f64::NAN,
                            values: vec![1.0],
                        }],
                    })
                    .unwrap();
                scene.compiles = Some(done.clone());
                scene.breaks = Some("edit: a loop".into());
                app.scene = Box::new(scene);
                leave(&mut app, tx, 2.0);
                until_home(&mut app);
                assert!(app.scene.compiling());
                assert_eq!(app.session.history.undo_depth(), 2);
                app.lag = lag;
                done.store(true, Ordering::Relaxed);
            } else {
                app.lag = lag;
                leave(&mut app, ovrig_types::PathId::INVALID, 2.0);
            }
            app.frame(1.0, 1.0 / 60.0).unwrap();
            assert!(app.busy(), "compiles: {compiles}");
            app.key(&KeyChord::ctrl("z")).unwrap();
            assert!(app.held.is_empty());
            app.wait_for_commits().unwrap();
            assert_eq!(app.scene.attribute_value(tx), Some(vec![1.0]));
            assert_eq!(app.session.history.undo_depth(), 1, "compiles: {compiles}");
            assert_eq!(app.session.history.redo_depth(), 0);
        }
    }

    #[test]
    fn an_undo_is_asked_for_while_a_rig_compiles_wherever_one_is() {
        for workspace in ["rig.rig", "rig.graph", "animate"] {
            let (mut app, tx, done) = compiling_app(None);
            let before = app.scene.attribute_value(tx);
            app.session.workspace = "rig.rig";
            leave(&mut app, tx, 1.0);
            until_home(&mut app);
            assert!(app.scene.compiling());
            app.session.workspace = workspace;
            app.key(&KeyChord::ctrl("z")).unwrap();
            assert!(app.held.is_empty(), "{workspace}");
            done.store(true, Ordering::Relaxed);
            app.wait_for_commits().unwrap();
            assert_eq!(app.scene.attribute_value(tx), before, "{workspace}");
            assert_eq!(app.session.history.undo_depth(), 0);
        }
    }

    #[test]
    fn input_waits_for_a_compile_where_a_tool_would_write_at_once() {
        for workspace in ["rig.rig", "rig.graph", "animate"] {
            let (mut app, tx, done) = compiling_app(None);
            app.session.workspace = "rig.rig";
            leave(&mut app, tx, 1.0);
            until_home(&mut app);
            app.session.workspace = workspace;
            app.command("playback.play").ok();
            assert_eq!(app.held.is_empty(), workspace == "rig.rig", "{workspace}");
            done.store(true, Ordering::Relaxed);
            app.wait_for_commits().unwrap();
            app.frame(1.0, 1.0 / 60.0).unwrap();
            assert!(app.held.is_empty(), "{workspace}");
        }
    }

    /// A drag's first pose is made here, in the frame after the press, and
    /// the scene is lent then: lent at once, its first pose was on screen
    /// later than that of a drag that is not lent.
    #[test]
    fn a_drag_is_lent_once_its_first_pose_was_made_here() {
        use ovrig_types::math;
        let options = Options {
            backend: Backend::Null,
            size: (1280, 720),
            workspace: "animate".into(),
            pose_worker: true,
            ..Options::default()
        };
        let mut app = App::new(&options).unwrap();
        let hand = app.scene.path_id("/Rig/Arm_L/hand_ctl").unwrap();
        app.session
            .selection
            .apply(ovrig_core::SelectMode::Replace, &[hand]);
        app.key(&KeyChord::plain("f")).unwrap();
        app.frame(0.0, 0.0).unwrap();
        let at = math::translation(&app.scene.control_frame(hand).unwrap().world);
        let centre = app.viewport.view().project(at).unwrap();
        let put = |app: &mut App, phase, dx: f32| {
            let clock = app.clock + 0.016;
            let mut sample = PointerSample::new(
                PointerDevice::Mouse,
                phase,
                1,
                clock,
                centre.x + dx,
                centre.y,
            );
            sample.pressure = if phase == PointerPhase::Up { 0.0 } else { 0.6 };
            app.pointer(&sample).unwrap();
            app.frame(clock, 0.016).unwrap();
        };
        put(&mut app, PointerPhase::Down, 0.0);
        let mut lent_at = None;
        for step in 1..=6 {
            let made = app.posed_here;
            put(&mut app, PointerPhase::Move, 10.0 * step as f32);
            let lent = app.commit_log().lent;
            assert!(lent == 0 || app.posed_here, "lent with no pose made here");
            if lent == 1 && lent_at.is_none() {
                assert!(!made, "lent in the frame that made the first pose");
                lent_at = Some(step);
            }
        }
        assert!(lent_at.is_some(), "{:?}", app.notice());
        assert_eq!(app.commit_log().lent, 1);
        put(&mut app, PointerPhase::Up, 60.0);
        for _ in 0..3 {
            app.wait_for_commits().unwrap();
            app.frame(app.clock + 1.0, 0.016).unwrap();
        }
        assert!(!app.posed_here, "the next drag begins here again");
        assert_eq!(app.session.history.undo_depth(), 1, "one step");
    }

    /// A drag made while the scene is away is played when it is back, all
    /// its moves in one frame. That frame poses the rig for the last
    /// of them: no tool has the scene evaluate for a move it is given. (The
    /// shape editor read its weights for every gesture, and a drag of 30
    /// moves was 32 poses in one frame, a third of a second on a biped.)
    #[test]
    fn a_held_drag_is_played_without_a_pose_for_each_move() {
        use ovrig_types::math;
        let mut app = null_app("rig.rig");
        let scene = NullScene::new();
        let posed = scene.posed.clone();
        app.scene = Box::new(scene);
        let hand = app.scene.path_id("/Rig/Arm_L/hand_ctl").unwrap();
        app.session
            .selection
            .apply(ovrig_core::SelectMode::Replace, &[hand]);
        app.key(&KeyChord::plain("f")).unwrap();
        for n in 0..4 {
            app.frame(f64::from(n) / 60.0, 1.0 / 60.0).unwrap();
        }
        let tx = app.scene.path_id("/Rig/Arm_L/hand_ctl.avars:tx").unwrap();
        let before = math::translation(&app.scene.control_frame(hand).unwrap().world);
        let centre = app.viewport.view().project(before).unwrap();
        // An edit takes the scene away for a while.
        app.lag = std::time::Duration::from_millis(300);
        leave(&mut app, tx, 0.0);
        app.frame(1.0, 1.0 / 60.0).unwrap();
        assert!(app.busy());
        app.lag = std::time::Duration::ZERO;
        let put = |app: &mut App, phase, dx: f32| {
            let clock = app.clock + 0.004;
            let mut sample = PointerSample::new(
                PointerDevice::Mouse,
                phase,
                1,
                clock,
                centre.x + dx,
                centre.y,
            );
            sample.pressure = if phase == PointerPhase::Up { 0.0 } else { 0.6 };
            app.pointer(&sample).unwrap();
        };
        put(&mut app, PointerPhase::Down, 0.0);
        for step in 1..=30 {
            put(&mut app, PointerPhase::Move, 3.0 * step as f32);
        }
        put(&mut app, PointerPhase::Up, 90.0);
        assert!(app.busy(), "the drag was made while the scene was away");
        assert!(app.held.len() >= 30, "{} held", app.held.len());
        let (was, depth) = (
            posed.load(Ordering::Relaxed),
            app.session.history.undo_depth(),
        );
        // The scene comes back, and the frame it comes back in plays them.
        let began = std::time::Instant::now();
        while app.busy() && app.session.history.undo_depth() == depth {
            assert!(began.elapsed().as_secs() < 20, "never back");
            app.frame(app.clock + 0.016, 0.016).unwrap();
        }
        let poses = posed.load(Ordering::Relaxed) - was;
        for _ in 0..3 {
            app.wait_for_commits().unwrap();
            app.frame(app.clock + 1.0, 0.016).unwrap();
        }
        assert!(app.held.is_empty());
        // The edit that had the scene, and the drag as one step.
        assert_eq!(app.session.history.undo_depth(), depth + 2);
        let after = math::translation(&app.scene.control_frame(hand).unwrap().world);
        assert!(
            math::length(math::sub(after, before)) > 0.01,
            "the hand moved"
        );
        // One for what the drag put up, one for its end taking that down.
        assert!(poses <= 2, "{poses} poses for one frame's held moves");
    }

    /// An app over the demo rig with its hand selected and every errand of
    /// the scene's taking a while.
    fn slow_app(workspace: &str) -> (App, ovrig_types::PathId) {
        let mut app = null_app(workspace);
        let hand = app.scene.path_id("/Rig/Arm_L/hand_ctl").unwrap();
        app.session
            .selection
            .apply(ovrig_core::SelectMode::Replace, &[hand]);
        app.key(&KeyChord::plain("f")).unwrap();
        for n in 0..4 {
            app.frame(f64::from(n) / 60.0, 1.0 / 60.0).unwrap();
        }
        app.lag = std::time::Duration::from_millis(1500);
        let tx = app.scene.path_id("/Rig/Arm_L/hand_ctl.avars:tx").unwrap();
        (app, tx)
    }

    /// Leaves an edit for the scene to take, as the end of a drag does.
    fn leave(app: &mut App, attribute: ovrig_types::PathId, value: f64) {
        app.session.commit(
            ovrig_core::Transaction {
                label: "Set tx".into(),
                commands: vec![ovrig_core::Command::SetValues {
                    attribute,
                    time: f64::NAN,
                    values: vec![value],
                }],
            },
            true,
        );
    }

    fn mouse(app: &mut App, phase: PointerPhase, at: (f32, f32), alt: bool) {
        let mut sample = PointerSample::new(PointerDevice::Mouse, phase, 0, app.clock, at.0, at.1);
        sample.modifiers.alt = alt;
        sample.buttons.primary = true;
        app.pointer(&sample).unwrap();
    }

    #[test]
    fn the_camera_goes_on_while_a_commit_has_the_scene() {
        let (mut app, tx) = slow_app("animate");
        leave(&mut app, tx, 2.5);
        app.frame(0.1, 1.0 / 60.0).unwrap();
        assert!(app.busy(), "the frame after the edit sends the scene off");
        let eye = |app: &App| app.viewport.view().camera.world_from_camera;
        let before = eye(&app);
        // An orbit begins, goes and ends with the scene away all along.
        mouse(&mut app, PointerPhase::Down, (600.0, 200.0), true);
        for n in 1..=6 {
            let x = 600.0 + 15.0 * n as f32;
            mouse(&mut app, PointerPhase::Move, (x, 200.0), true);
            app.frame(0.1 + f64::from(n) / 60.0, 1.0 / 60.0).unwrap();
        }
        mouse(&mut app, PointerPhase::Up, (690.0, 200.0), true);
        let distance = app.viewport.camera.distance;
        app.scroll(2.0).unwrap();
        assert_ne!(app.viewport.camera.distance, distance, "the wheel too");
        assert!(app.busy(), "none of it waited for the scene");
        assert_ne!(eye(&app), before, "and all of it is on screen");
        assert!(app.held.is_empty());
        let log = app.commit_log();
        assert_eq!((log.live_frames, log.missed), (6, 0));
        app.wait_for_commits().unwrap();
        assert_eq!(app.scene.attribute_value(tx), Some(vec![2.5]));
    }

    #[test]
    fn the_rigs_are_prepared_for_warming_elsewhere_and_once_the_hand_is_still() {
        let unprepared = |cost| {
            let mut app = null_app("animate");
            let mut scene = NullScene::new();
            scene.unprepared = true;
            scene.warm_cost = cost;
            app.scene = Box::new(scene);
            app
        };
        let mut app = unprepared(WARM_UNFELT_MS / 2.0);
        // A press that has yet to become a drag, then a hand just gone.
        mouse(&mut app, PointerPhase::Down, (600.0, 200.0), false);
        app.frame(1.0, 1.0 / 60.0).unwrap();
        app.frame(2.0, 1.0 / 60.0).unwrap();
        assert!(!app.busy() && app.scene.warm_due());
        mouse(&mut app, PointerPhase::Up, (600.0, 200.0), false);
        app.frame(2.1, 1.0 / 60.0).unwrap();
        assert!(!app.busy() && app.scene.warm_due());
        app.frame(2.0 + STILL_SECONDS, 1.0 / 60.0).unwrap();
        assert!(app.busy(), "nothing is waiting for the scene now");
        app.wait_for_commits().unwrap();
        assert!(!app.scene.warm_due());
        app.frame(4.0, 1.0 / 60.0).unwrap();
        assert!(!app.busy(), "and once is enough");
        // A press or playback would wait for it: only one that takes no time
        // is prepared, however long the hand is still.
        for (workspace, playing) in [("animate", false), ("animate", true), ("rig.rig", false)] {
            for (cost, waits) in [(WARM_UNFELT_MS, true), (WARM_UNFELT_MS / 2.0, false)] {
                let mut app = unprepared(cost);
                app.session.workspace = workspace;
                app.session.playing = playing;
                for t in [4.0, 6.0, 8.0] {
                    app.frame(t, 1.0 / 60.0).unwrap();
                    app.wait_for_commits().unwrap();
                }
                assert_eq!(app.scene.warm_due(), waits, "{workspace}: {cost} ms");
            }
        }
    }

    #[test]
    fn a_switch_is_made_away_from_this_thread_and_is_no_undo_step() {
        let mut app = null_app("rig.rig");
        let first = app.scene.deformers()[1].clone();
        app.frame(0.0, 1.0 / 60.0).unwrap();
        let here = app.authored_here();
        let turned = ovrig_core::Switch::Deformers(vec![(first.mover, !first.enabled)]);
        app.session.switch("Turn a deformer off", turned);
        assert_eq!(app.session.switched(first.mover), Some(!first.enabled));
        app.frame(0.1, 1.0 / 60.0).unwrap();
        assert!(app.busy());
        app.wait_for_commits().unwrap();
        assert_eq!(app.scene.deformers()[1].enabled, !first.enabled);
        assert_eq!(app.session.switched(first.mover), None);
        assert_eq!(app.session.history.undo_depth(), 0);
        assert_eq!(app.authored_here(), here);
        // One the scene refuses is said, and no longer shown as on its way.
        let none = ovrig_types::PathId(999_999);
        app.session.switch(
            "Turn off",
            ovrig_core::Switch::Deformers(vec![(none, true)]),
        );
        app.frame(0.2, 1.0 / 60.0).unwrap();
        app.wait_for_commits().unwrap();
        assert!(app.notice().is_some_and(|n| n.contains("Turn off")));
        assert!(app.session.switches().is_empty());
    }

    /// What a frame drawn without the scene shows is what the one before it
    /// did, whichever tools draw it: they ask nothing they were not told.
    #[test]
    fn a_frame_without_the_scene_is_the_frame_before_it_in_every_workspace() {
        let ids: Vec<&str> = {
            let app = null_app("animate");
            app.host.workspaces().iter().map(|w| w.id).collect()
        };
        for id in ids {
            let (mut app, tx) = slow_app(id);
            // It is not to come back, however long the frames take here.
            app.lag = std::time::Duration::from_secs(600);
            let value = app.scene.attribute_value(tx).map_or(0.0, |v| v[0]);
            // Time enough for whatever still moves by itself to rest.
            for n in 0..120 {
                app.frame(0.1 + f64::from(n) / 60.0, 1.0 / 60.0).unwrap();
            }
            leave(&mut app, tx, value);
            app.frame(3.0, 1.0 / 60.0).unwrap();
            assert!(app.busy(), "{id}");
            let mut with = Image::default();
            app.present(&mut with).unwrap();
            // As many as it takes every panel to look at the stage again of
            // its own accord.
            for n in 1..=40 {
                app.frame(3.0 + f64::from(n) / 60.0, 1.0 / 60.0).unwrap();
            }
            assert!(app.busy(), "{id}");
            let mut without = Image::default();
            app.present(&mut without).unwrap();
            let left = app.flight.as_ref().unwrap().left.clone();
            let missed = left.lock().unwrap().missed.clone();
            assert!(missed.is_empty(), "{id} was not told {missed:?}");
            assert_eq!(app.commit_log().live_frames, 40, "{id}");
            assert!(with == without, "{id} is drawn otherwise");
        }
    }

    #[test]
    fn a_hand_that_comes_down_gets_the_scene_back_soon_and_loses_nothing() {
        let (mut app, tx) = slow_app("animate");
        let hand = app.session.selection.lead().unwrap();
        let at = ovrig_types::math::translation(&app.scene.control_frame(hand).unwrap().world);
        let at = app.viewport.view().project(at).unwrap();
        leave(&mut app, tx, 0.0);
        app.frame(0.1, 1.0 / 60.0).unwrap();
        assert!(app.busy());
        let wanted = |app: &App| {
            let flying = app.flight.as_ref().unwrap();
            flying.wanted.load(Ordering::Relaxed)
        };
        assert!(!wanted(&app));
        mouse(&mut app, PointerPhase::Down, (at.x, at.y), false);
        assert!(wanted(&app), "the reading ahead is cut short");
        for n in 1..=3 {
            let x = at.x + 20.0 * n as f32;
            mouse(&mut app, PointerPhase::Move, (x, at.y), false);
            app.frame(0.1 + f64::from(n) / 60.0, 1.0 / 60.0).unwrap();
        }
        assert!(!app.held.is_empty(), "the drag waits for the scene");
        app.wait_for_commits().unwrap();
        assert!(app.held.is_empty());
        app.frame(0.6, 1.0 / 60.0).unwrap();
        assert!(app.scene.overriding(), "and is where the hand is now");
        // Nothing leaves from under it, even what is asked meanwhile.
        leave(&mut app, tx, 9.0);
        app.frame(0.7, 1.0 / 60.0).unwrap();
        // Lent for the drag, it is away for that and nothing else.
        assert!(app.session.lent || !app.busy() && app.settled());
        mouse(&mut app, PointerPhase::Up, (at.x + 60.0, at.y), false);
        app.frame(0.8, 1.0 / 60.0).unwrap();
        assert!(app.busy());
        app.wait_for_commits().unwrap();
        assert_eq!(app.commit_log().refused, 0);
    }

    #[test]
    fn a_middle_drag_of_keys_shows_the_pose_it_makes_before_it_writes() {
        let (mut app, _) = slow_app("animate");
        app.lag = std::time::Duration::ZERO;
        let settle = |app: &mut App| {
            app.frame(0.0, 0.0).unwrap();
            app.wait_for_commits().unwrap();
            app.frame(0.0, 0.0).unwrap();
        };
        let first = app.session.time();
        let key = app
            .scene
            .path_id("/Rig/AnimLayers/Polish/Arm_L_hand_ctl__tx.inputs:value")
            .unwrap();
        for (time, value) in [(first, 0.0), (first + 10.0, 1.0)] {
            app.session.commit(
                ovrig_core::Transaction {
                    label: "Key".into(),
                    commands: vec![ovrig_core::Command::SetValues {
                        attribute: key,
                        time,
                        values: vec![value],
                    }],
                },
                false,
            );
        }
        settle(&mut app);
        app.command("anim_layers.active.0").unwrap();
        settle(&mut app);
        let steps = app.session.history.undo_depth();
        let y = app.timeline.rect.min.y + 30.0;
        let drag = |app: &mut App, phase, frame: f64| {
            let x = app.timeline.x_at(&app.session, frame);
            let mut sample = PointerSample::new(PointerDevice::Mouse, phase, 0, 0.0, x, y);
            sample.buttons.tertiary = true;
            app.pointer(&sample).unwrap();
        };
        drag(&mut app, PointerPhase::Down, first + 10.0);
        drag(&mut app, PointerPhase::Move, first + 13.0);
        assert_eq!(app.key_preview, Some(3.0));
        assert!(app.scene.overriding(), "the rigs read the curve in hand");
        let keys = |app: &App| -> Vec<f64> {
            let keys = app.scene.curve_keys(key);
            keys.iter().map(|k| k.time - first).collect()
        };
        assert_eq!(keys(&app), [0.0, 10.0], "and the stage has its own");
        // Onto the key that stays: nowhere to go, and nothing to show.
        drag(&mut app, PointerPhase::Move, first);
        assert!(!app.scene.overriding());
        drag(&mut app, PointerPhase::Move, first + 15.0);
        drag(&mut app, PointerPhase::Up, first + 15.0);
        assert!(app.scene.overriding(), "it stands until the stage has it");
        settle(&mut app);
        assert!(!app.scene.overriding());
        assert_eq!(keys(&app), [0.0, 15.0]);
        assert_eq!(app.session.history.undo_depth(), steps + 1);
    }

    #[test]
    fn options_parse() {
        let options = Options::parse(
            [
                "--backend",
                "null",
                "--size",
                "800x600",
                "--workspace",
                "rig.graph",
            ]
            .map(String::from),
        )
        .unwrap();
        assert_eq!(options.backend, Backend::Null);
        assert_eq!(options.size, (800, 600));
        assert!(Options::parse(["--bogus".to_string()]).is_err());
    }

    #[test]
    fn an_opened_stage_is_framed_before_its_first_pose_renders() {
        let mut app = null_app("animate");
        app.viewport.frame_first_pose = true;
        let before = app.viewport.camera.target;
        app.frame(0.0, 0.0).unwrap();
        assert!(!app.viewport.frame_first_pose);
        assert_ne!(app.viewport.camera.target, before);
        assert_eq!(
            ovrig_types::math::translation(&app.viewport.view().camera.world_from_camera),
            ovrig_types::math::translation(&app.viewport.camera.camera().world_from_camera),
            "the framed camera is the one that rendered"
        );
        let framed = app.viewport.camera.target;
        app.viewport.camera.target = before;
        app.frame(0.0, 0.0).unwrap();
        assert_eq!(app.viewport.camera.target, before, "framed only once");
        assert_ne!(framed, before);
    }

    #[test]
    fn headless_playback_publishes_a_pose_per_frame() {
        let mut app = null_app("animate");
        app.run_headless(12).unwrap();
        assert_eq!(app.viewport.renderer().published_generation(), Some(12));
        assert!(app.session.time() > app.session.range.start);
    }

    #[test]
    fn scrubbing_the_timeline_with_a_pen_moves_time() {
        let mut app = null_app("animate");
        let y = app.timeline.rect.min.y + 20.0;
        let x = app.timeline.rect.max.x;
        for (phase, t, px) in [
            (PointerPhase::Down, 0.0, 120.0),
            (PointerPhase::Move, 0.05, x),
            (PointerPhase::Up, 0.1, x),
        ] {
            app.pointer(&PointerSample::new(PointerDevice::Pen, phase, 1, t, px, y))
                .unwrap();
        }
        assert_eq!(app.session.time(), app.session.range.end);
    }

    #[test]
    fn the_timelines_buttons_play_stop_and_go_to_the_ends() {
        let mut app = null_app("animate");
        let at = |app: &mut App, what| app.target("timeline", what).unwrap();
        let range = app.session.play_range();
        let last = at(&mut app, "last");
        tap(&mut app, last).unwrap();
        assert_eq!(app.session.time(), range.1);
        let first = at(&mut app, "first");
        tap(&mut app, first).unwrap();
        assert_eq!(app.session.time(), range.0);
        let play = at(&mut app, "play");
        tap(&mut app, play).unwrap();
        assert!(app.session.playing);
        tap(&mut app, play).unwrap();
        assert!(!app.session.playing);
        // Let go beside the button, a finger has changed its mind, and it
        // has scrubbed nothing on the way.
        let time = app.session.time();
        let away = ovrig_types::Vec2::new(play.x + 400.0, play.y);
        for (phase, p) in [
            (PointerPhase::Down, play),
            (PointerPhase::Move, away),
            (PointerPhase::Up, away),
        ] {
            app.pointer(&PointerSample::new(
                PointerDevice::Touch,
                phase,
                1,
                0.0,
                p.x,
                p.y,
            ))
            .unwrap();
        }
        assert!(!app.session.playing && app.transport.is_none());
        assert_eq!(app.session.time(), time);
    }

    #[test]
    fn a_mouse_drag_on_the_gizmo_moves_a_control_as_one_undo_step() {
        use ovrig_core::SelectMode;
        use ovrig_types::math;
        let mut app = null_app("animate");
        let hand = app.scene.path_id("/Rig/Arm_L/hand_ctl").unwrap();
        app.session.selection.apply(SelectMode::Replace, &[hand]);
        app.key(&KeyChord::plain("f")).unwrap();
        app.frame(0.0, 0.0).unwrap();
        let before = math::translation(&app.scene.control_frame(hand).unwrap().world);
        let centre = app.viewport.view().project(before).unwrap();
        for (phase, t, dx) in [
            (PointerPhase::Down, 0.0, 0.0),
            (PointerPhase::Move, 0.05, 30.0),
            (PointerPhase::Move, 0.1, 60.0),
            (PointerPhase::Up, 0.15, 60.0),
        ] {
            let sample =
                PointerSample::new(PointerDevice::Mouse, phase, 0, t, centre.x + dx, centre.y);
            app.pointer(&sample).unwrap();
        }
        // The release leaves the commit to a thread of its own, which has
        // it once the frame the drag ended in is drawn.
        assert!(!app.busy() && !app.settled());
        app.frame(0.2, 0.0).unwrap();
        assert!(app.busy());
        app.wait_for_commits().unwrap();
        assert_eq!(app.commit_log().landed, 1);
        assert_eq!(app.authored_here(), 0);
        let after = math::translation(&app.scene.control_frame(hand).unwrap().world);
        assert!(math::length(math::sub(after, before)) > 1e-3);
        assert_eq!(app.session.history.undo_depth(), 1);
        app.key(&KeyChord::ctrl("z")).unwrap();
        app.wait_for_commits().unwrap();
        assert_eq!(app.authored_here(), 0, "nor does an undo write here");
        let undone = math::translation(&app.scene.control_frame(hand).unwrap().world);
        assert!(math::length(math::sub(undone, before)) < 1e-9);
    }

    /// With a knot of a trail picked the gizmo stands over the dots beside
    /// it: a tap there picks a dot, and a drag still has the handle.
    #[test]
    fn a_trails_dot_under_a_handle_is_tapped_and_the_handle_dragged() {
        use ovrig_core::SelectMode;
        use ovrig_types::math;
        for device in [PointerDevice::Mouse, PointerDevice::Pen] {
            let mut app = null_app("animate");
            let hand = app.scene.path_id("/Rig/Arm_L/hand_ctl").unwrap();
            app.session.selection.apply(SelectMode::Replace, &[hand]);
            app.key(&KeyChord::plain("f")).unwrap();
            app.session.onion.trails = true;
            for i in 0..80 {
                app.frame(f64::from(i) / 60.0, 1.0 / 60.0).unwrap();
            }
            let world = app.scene.control_frame(hand).unwrap().world;
            let centre = app.viewport.view().project(math::translation(&world));
            let centre = centre.unwrap();
            let point = |app: &mut App, phase, t: f64, dx: f32| {
                let mut sample = PointerSample::new(device, phase, 1, t, centre.x + dx, centre.y);
                sample.pressure = if phase == PointerPhase::Up { 0.0 } else { 0.6 };
                app.pointer(&sample).unwrap();
            };
            assert_eq!(app.session.edit_frame, None);
            point(&mut app, PointerPhase::Down, 2.0, 0.0);
            point(&mut app, PointerPhase::Up, 2.05, 0.0);
            assert!(app.session.edit_frame.is_some(), "{device:?}: no dot");
            app.session.edit_frame = None;
            app.frame(2.1, 0.0).unwrap();
            point(&mut app, PointerPhase::Hover, 2.15, 0.0);
            point(&mut app, PointerPhase::Down, 2.2, 0.0);
            point(&mut app, PointerPhase::Move, 2.25, 20.0);
            let gizmo = app.host.describe("gizmo").unwrap();
            assert!(!gizmo.contains("drag=none"), "{device:?}: {gizmo}");
        }
    }

    /// The CPU's renderer draws no ghosts: turned on, the onion skin says so,
    /// and no pose is worked out for them.
    #[test]
    fn onion_skin_says_that_a_renderer_draws_no_ghosts() {
        let mut app = null_app("animate");
        app.command("onion_skin.toggle").unwrap();
        for i in 0..30 {
            app.frame(f64::from(i) / 60.0, 1.0 / 60.0).unwrap();
        }
        let notice = app.notice().unwrap_or_default();
        assert_eq!(notice, "Onion skin isn't drawn on this renderer yet");
        let line = app.host.describe("onion_skin").unwrap();
        assert!(line.contains("onion=on") && line.contains("offered=no"));
        assert!(line.contains("ghosts=0 drawn=0"), "{line}");
    }

    /// A click on a handle picks the control beneath it, and one over nothing
    /// leaves the selection as it was. Neither writes anything.
    #[test]
    fn a_click_on_a_handle_picks_the_control_beneath_it() {
        use ovrig_core::SelectMode;
        use ovrig_types::math;
        for beneath in [None, Some("/Rig/Arm_R/hand_ctl")] {
            let mut app = null_app("rig.rig");
            let mut renderer = ovrig_render::NullRenderer::new(1, 1);
            let hit = |path: &str| ovrig_render::PickHit {
                prim_path: path.into(),
                world_position: [0.0; 3],
            };
            renderer.scripted_hits = beneath.map(hit).into_iter().collect();
            let (width, height) = app.view_size();
            app.viewport = Viewport::new(Box::new(renderer), width, height);
            let hand = app.scene.path_id("/Rig/Arm_L/hand_ctl").unwrap();
            app.session.selection.apply(SelectMode::Replace, &[hand]);
            app.key(&KeyChord::plain("f")).unwrap();
            app.frame(0.0, 0.0).unwrap();
            let world = app.scene.control_frame(hand).unwrap().world;
            let centre = app.viewport.view().project(math::translation(&world));
            let centre = centre.unwrap();
            for (phase, t) in [(PointerPhase::Down, 1.0), (PointerPhase::Up, 1.05)] {
                let sample =
                    PointerSample::new(PointerDevice::Mouse, phase, 0, t, centre.x, centre.y);
                app.pointer(&sample).unwrap();
            }
            for i in 0..3 {
                app.frame(1.1 + f64::from(i) / 60.0, 1.0 / 60.0).unwrap();
            }
            let selected = beneath.map_or(hand, |path| app.scene.path_id(path).unwrap());
            assert_eq!(app.session.selection.items(), [selected], "{beneath:?}");
            assert!(!app.scene.overriding());
            assert_eq!(app.commit_log().landed, 0);
            assert_eq!(app.session.history.undo_depth(), 0);
        }
    }

    #[test]
    fn a_mouse_or_a_pen_pulls_a_handle_from_the_press_and_a_finger_does_not() {
        use ovrig_core::SelectMode;
        use ovrig_types::math;
        use PointerDevice::{Mouse, Pen, Touch};
        for (device, from_the_press) in [(Mouse, true), (Pen, true), (Touch, false)] {
            let mut app = null_app("animate");
            let hand = app.scene.path_id("/Rig/Arm_L/hand_ctl").unwrap();
            app.session.selection.apply(SelectMode::Replace, &[hand]);
            app.key(&KeyChord::plain("f")).unwrap();
            app.frame(0.0, 0.0).unwrap();
            let before = math::translation(&app.scene.control_frame(hand).unwrap().world);
            let centre = app.viewport.view().project(before).unwrap();
            let point = |app: &mut App, phase, t: f64, dx: f32| {
                let mut sample = PointerSample::new(device, phase, 1, t, centre.x + dx, centre.y);
                sample.pressure = if phase == PointerPhase::Up { 0.0 } else { 0.6 };
                app.pointer(&sample).unwrap();
            };
            // Pressed and let go where it was: nothing is authored and
            // there is no step to undo, whatever pressed.
            point(&mut app, PointerPhase::Down, 0.0, 0.0);
            point(&mut app, PointerPhase::Up, 0.05, 0.0);
            app.frame(0.1, 0.0).unwrap();
            app.wait_for_commits().unwrap();
            assert_eq!(app.commit_log().landed, 0, "{device:?}");
            assert_eq!(app.authored_here(), 0);
            assert_eq!(app.session.history.undo_depth(), 0, "{device:?}");
            assert!(!app.scene.overriding(), "{device:?}");
            // A move too short to tell a drag from a tap: the handle goes
            // with it for a mouse and a pen, and waits for more of a finger.
            point(&mut app, PointerPhase::Down, 1.0, 0.0);
            point(&mut app, PointerPhase::Move, 1.02, 2.0);
            assert_eq!(app.scene.overriding(), from_the_press, "{device:?}");
            point(&mut app, PointerPhase::Move, 1.05, 40.0);
            assert!(app.scene.overriding(), "{device:?}");
            point(&mut app, PointerPhase::Up, 1.1, 40.0);
            app.frame(1.2, 0.0).unwrap();
            app.wait_for_commits().unwrap();
            assert_eq!(app.session.history.undo_depth(), 1, "{device:?}");
        }
    }

    #[test]
    fn a_drag_with_the_scene_lent_ends_as_one_without_and_evaluates_away() {
        use ovrig_core::SelectMode;
        use ovrig_types::math;
        // The place the hand ends at, the steps to undo and the loans made.
        let run = |workspace: &str, pose_worker: bool| {
            let options = Options {
                backend: Backend::Null,
                size: (1280, 720),
                workspace: workspace.into(),
                pose_worker,
                ..Options::default()
            };
            let mut app = App::new(&options).unwrap();
            let hand = app.scene.path_id("/Rig/Arm_L/hand_ctl").unwrap();
            app.session.selection.apply(SelectMode::Replace, &[hand]);
            app.key(&KeyChord::plain("f")).unwrap();
            app.frame(0.0, 0.0).unwrap();
            let before = math::translation(&app.scene.control_frame(hand).unwrap().world);
            let centre = app.viewport.view().project(before).unwrap();
            let put = |app: &mut App, phase, dx: f32| {
                let clock = app.clock + 0.016;
                let mut sample = PointerSample::new(
                    PointerDevice::Mouse,
                    phase,
                    1,
                    clock,
                    centre.x + dx,
                    centre.y,
                );
                sample.pressure = if phase == PointerPhase::Up { 0.0 } else { 0.6 };
                app.pointer(&sample).unwrap();
                app.frame(clock, 0.016).unwrap();
            };
            put(&mut app, PointerPhase::Down, 0.0);
            put(&mut app, PointerPhase::Move, 10.0);
            let lent = app.flight.as_ref().is_some_and(|f| f.poses);
            assert_eq!(lent, pose_worker, "lent once values are up");
            let here = app.authored_here();
            for step in 2..=8 {
                put(&mut app, PointerPhase::Move, 10.0 * step as f32);
            }
            if pose_worker {
                // The hand went on with the stand-in, and the poses of its
                // values came from the thread that has the scene.
                assert!(app.busy(), "still lent ({:?})", app.commit_log());
                let shown = |app: &App| app.viewport.view().world.get(&hand).copied();
                let until = std::time::Instant::now() + std::time::Duration::from_secs(20);
                let mut at = shown(&app);
                // MSRV 1.75: no Option::is_none_or.
                while !at.is_some_and(|m| (m[12] - before[0]).abs() >= 1e-6) {
                    assert!(std::time::Instant::now() < until, "no pose from the loan");
                    std::thread::yield_now();
                    app.frame(app.clock + 0.016, 0.016).unwrap();
                    at = shown(&app);
                }
                assert_eq!(app.authored_here(), here, "nothing written meanwhile");
            }
            put(&mut app, PointerPhase::Up, 80.0);
            app.wait_for_commits().unwrap();
            app.frame(app.clock + 1.0, 0.016).unwrap();
            app.wait_for_commits().unwrap();
            assert!(!app.scene.overriding());
            let after = math::translation(&app.scene.control_frame(hand).unwrap().world);
            // A breach of the loan, or any panic where it is lent, turns
            // lending off and is only said: not in a test that passes.
            assert_eq!(app.pose_worker, pose_worker, "{:?}", app.notice());
            let log = app.commit_log();
            let label = app
                .session
                .history
                .done()
                .last()
                .map(|(_, l)| l.to_string());
            (
                after,
                (app.session.history.undo_depth(), label),
                log.landed,
                (log.lent, log.ended_lent, log.called_home),
            )
        };
        // Where rigs are made no tool asks for the control's name in every
        // frame: the step is named from what the drag read as it began.
        for workspace in ["animate", "rig.rig"] {
            let (here, steps, landed, lent) = run(workspace, false);
            assert_eq!((steps.0, landed, lent), (1, 1, (0, 0, 0)), "{workspace}");
            let named = steps.1.as_deref().unwrap_or_default();
            assert!(named.ends_with("hand_ctl"), "{workspace}: {named}");
            let (away, named, landed, (lent, ended, called)) = run(workspace, true);
            assert_eq!(
                called, 0,
                "{workspace}: an ordinary drag is not called home"
            );
            assert_eq!(
                (&named, landed),
                (&steps, 1),
                "{workspace}: one step, as without"
            );
            assert!(lent >= 1, "{workspace}");
            assert_eq!(
                ended, 1,
                "{workspace}: its commit landed where the scene was"
            );
            assert_eq!(away, here, "{workspace}: the same pose, bit for bit");
        }
    }

    /// A drag whose tool has not said it can end without the scene keeps
    /// the scene: the influence bar asks for its attribute at the release,
    /// which a stand-in could not say, and the edit was lost.
    #[test]
    fn the_influence_bar_keeps_the_scene_and_its_edit_with_lending_on() {
        use ovrig_core::SelectMode;
        let run = |pose_worker: bool| {
            let options = Options {
                backend: Backend::Null,
                size: (1280, 720),
                workspace: "animate".into(),
                pose_worker,
                ..Options::default()
            };
            let mut app = App::new(&options).unwrap();
            let hand = app.scene.path_id("/Rig/Arm_L/hand_ctl").unwrap();
            app.session.selection.apply(SelectMode::Replace, &[hand]);
            app.frame(0.0, 0.0).unwrap();
            app.wait_for_commits().unwrap();
            app.frame(0.016, 0.016).unwrap();
            let all = app.scene.anim_layers();
            let layers = all.iter().filter(|l| l.stack == all[0].stack).count();
            assert!((all[0].influence - 1.0).abs() < 1e-9, "full to begin with");
            let pane = app.viewport.view().rect;
            let from = ovrig_tools::anim_layers::influence_bar(pane, layers, 0);
            let put = |app: &mut App, phase, dx: f32| {
                let clock = app.clock + 0.016;
                let at = (from.x + dx, from.y);
                let sample = PointerSample::new(PointerDevice::Mouse, phase, 1, clock, at.0, at.1);
                app.pointer(&sample).unwrap();
                app.frame(clock, 0.016).unwrap();
            };
            let quarter = -ovrig_tools::anim_layers::INFLUENCE_PIXELS * 0.25;
            put(&mut app, PointerPhase::Down, 0.0);
            for step in 1..=5 {
                put(&mut app, PointerPhase::Move, quarter * step as f32 / 5.0);
                assert!(!app.flight.as_ref().is_some_and(|f| f.poses), "not lent");
            }
            assert!(app.scene.overriding(), "the bar previews");
            put(&mut app, PointerPhase::Up, quarter);
            app.wait_for_commits().unwrap();
            app.frame(app.clock + 1.0, 0.016).unwrap();
            app.wait_for_commits().unwrap();
            app.frame(app.clock + 1.0, 0.016).unwrap();
            assert!(!app.scene.overriding(), "the preview is let go of");
            let log = app.commit_log();
            let depth = app.session.history.undo_depth();
            (
                app.scene.anim_layers()[0].influence,
                depth,
                log.landed,
                log.lent,
            )
        };
        let (influence, steps, landed, lent) = run(true);
        assert!((influence - 0.75).abs() < 1e-6, "on the stage: {influence}");
        assert_eq!((steps, landed, lent), (1, 1, 0), "one step, and never lent");
        assert_eq!(run(false), (influence, steps, landed, lent), "as without");
    }

    /// The net under a loan: whatever takes the drag away from the tool it
    /// was lent for has the scene called home, and the app goes on as it
    /// does without lending.
    #[test]
    fn a_lent_scene_comes_home_whenever_its_drag_is_no_longer_in_hand() {
        use ovrig_core::SelectMode;
        use ovrig_types::math;
        #[derive(Clone, Copy, Debug, PartialEq)]
        enum Act {
            CloseTwice,
            Cancelled,
            Tool,
            Ghosts,
        }
        let run = |act: Act, pose_worker: bool| {
            let options = Options {
                backend: Backend::Null,
                size: (1280, 720),
                workspace: "animate".into(),
                pose_worker,
                ..Options::default()
            };
            let mut app = App::new(&options).unwrap();
            let hand = app.scene.path_id("/Rig/Arm_L/hand_ctl").unwrap();
            app.session.selection.apply(SelectMode::Replace, &[hand]);
            app.key(&KeyChord::plain("f")).unwrap();
            app.frame(0.0, 0.0).unwrap();
            let before = math::translation(&app.scene.control_frame(hand).unwrap().world);
            let centre = app.viewport.view().project(before).unwrap();
            let sample = |app: &App, phase, dx: f32| {
                let clock = app.clock + 0.016;
                let (x, y) = (centre.x + dx, centre.y);
                PointerSample::new(PointerDevice::Mouse, phase, 1, clock, x, y)
            };
            let put = |app: &mut App, phase, dx: f32| {
                let sample = sample(app, phase, dx);
                app.pointer(&sample).unwrap();
                app.frame(sample.time, 0.016).unwrap();
            };
            put(&mut app, PointerPhase::Down, 0.0);
            for step in 1..=4 {
                put(&mut app, PointerPhase::Move, 10.0 * step as f32);
            }
            let lent = app.flight.as_ref().is_some_and(|f| f.poses);
            assert_eq!(lent, pose_worker, "{act:?}: lent once values are up");
            let loans = app.commit_log().lent;
            match act {
                Act::CloseTwice => {
                    // The question, then asked again with the button down.
                    app.close();
                    app.close();
                }
                Act::Cancelled => {
                    let lost = sample(&app, PointerPhase::Cancel, 40.0);
                    app.pointer(&lost).unwrap();
                }
                Act::Tool => app.command("gizmo.rotate").unwrap(),
                Act::Ghosts => app.session.onion.enabled = true,
            }
            // It is home within frames, with nobody waiting for it. Another
            // mode of the gizmo leaves its drag in hand, which may have the
            // scene lent again in the frame it is back in.
            let again = |app: &App| act == Act::Tool && app.commit_log().lent > loans;
            let until = std::time::Instant::now() + std::time::Duration::from_secs(20);
            while app.flight.as_ref().is_some_and(|f| f.poses) && !again(&app) {
                assert!(std::time::Instant::now() < until, "{act:?}: never home");
                std::thread::yield_now();
                app.frame(app.clock + 0.016, 0.016).unwrap();
            }
            assert!(app.held.is_empty(), "{act:?}: what waited for it is done");
            put(&mut app, PointerPhase::Up, 40.0);
            for _ in 0..4 {
                app.frame(app.clock + 0.016, 0.016).unwrap();
            }
            if act == Act::CloseTwice {
                // Back to the stage: the question is put away.
                app.command("dismiss").unwrap();
            }
            app.wait_for_commits().unwrap();
            app.frame(app.clock + 1.0, 0.016).unwrap();
            app.wait_for_commits().unwrap();
            assert!(!app.busy() && !app.session.lent, "{act:?}");
            let after = math::translation(&app.scene.control_frame(hand).unwrap().world);
            let depth = app.session.history.undo_depth();
            (after, depth, app.scene.overriding())
        };
        for act in [Act::CloseTwice, Act::Cancelled, Act::Tool, Act::Ghosts] {
            assert_eq!(
                run(act, true),
                run(act, false),
                "{act:?}: as without lending"
            );
        }
    }

    /// Lending is off with ghosts or trails on show, which a frame without
    /// the scene does not renew.
    #[test]
    fn a_drag_is_not_lent_with_ghosts_or_trails_on() {
        use ovrig_core::SelectMode;
        use ovrig_types::math;
        for (ghosts, trails) in [(true, false), (false, true)] {
            let options = Options {
                backend: Backend::Null,
                size: (1280, 720),
                workspace: "animate".into(),
                pose_worker: true,
                ..Options::default()
            };
            let mut app = App::new(&options).unwrap();
            let hand = app.scene.path_id("/Rig/Arm_L/hand_ctl").unwrap();
            app.session.selection.apply(SelectMode::Replace, &[hand]);
            app.session.onion.enabled = ghosts;
            app.session.onion.trails = trails;
            app.key(&KeyChord::plain("f")).unwrap();
            app.frame(0.0, 0.0).unwrap();
            let before = math::translation(&app.scene.control_frame(hand).unwrap().world);
            let centre = app.viewport.view().project(before).unwrap();
            for (phase, dx) in [
                (PointerPhase::Down, 0.0),
                (PointerPhase::Move, 10.0),
                (PointerPhase::Move, 20.0),
                (PointerPhase::Move, 30.0),
            ] {
                let clock = app.clock + 0.016;
                let (x, y) = (centre.x + dx, centre.y);
                let sample = PointerSample::new(PointerDevice::Mouse, phase, 1, clock, x, y);
                app.pointer(&sample).unwrap();
                app.frame(clock, 0.016).unwrap();
                assert!(!app.flight.as_ref().is_some_and(|f| f.poses), "not lent");
            }
            assert!(app.scene.overriding(), "it previews here");
            assert_eq!(app.commit_log().lent, 0);
        }
    }

    /// Two contacts: a finger on the influence bar and the pen on the
    /// gizmo. Whichever comes up first, the bar's release has the scene
    /// itself, and both edits are kept.
    #[test]
    fn a_second_contact_has_the_scene_at_home_and_both_edits_are_kept() {
        use ovrig_core::SelectMode;
        use ovrig_types::math;
        use PointerDevice::{Pen, Touch};
        #[derive(Clone, Copy, Debug)]
        enum Order {
            BarThenPen,
            PenThenBar,
        }
        let run = |first_down: Order, first_up: Order, pose_worker: bool| {
            let options = Options {
                backend: Backend::Null,
                size: (1280, 720),
                workspace: "animate".into(),
                pose_worker,
                ..Options::default()
            };
            let mut app = App::new(&options).unwrap();
            let hand = app.scene.path_id("/Rig/Arm_L/hand_ctl").unwrap();
            app.session.selection.apply(SelectMode::Replace, &[hand]);
            app.key(&KeyChord::plain("f")).unwrap();
            app.frame(0.0, 0.0).unwrap();
            app.wait_for_commits().unwrap();
            app.frame(0.016, 0.016).unwrap();
            let before = math::translation(&app.scene.control_frame(hand).unwrap().world);
            let centre = app.viewport.view().project(before).unwrap();
            let all = app.scene.anim_layers();
            let layers = all.iter().filter(|l| l.stack == all[0].stack).count();
            let pane = app.viewport.view().rect;
            let bar = ovrig_tools::anim_layers::influence_bar(pane, layers, 0);
            let quarter = -ovrig_tools::anim_layers::INFLUENCE_PIXELS * 0.25;
            // The finger is contact 1 and the pen contact 2.
            let put = |app: &mut App, device, phase, dx: f32| {
                let clock = app.clock + 0.016;
                let (id, from) = match device {
                    Touch => (1, bar),
                    _ => (2, centre),
                };
                let mut sample = PointerSample::new(device, phase, id, clock, from.x + dx, from.y);
                sample.pressure = if phase == PointerPhase::Up { 0.0 } else { 0.6 };
                app.pointer(&sample).unwrap();
                app.frame(clock, 0.016).unwrap();
            };
            let (a, b) = match first_down {
                Order::BarThenPen => (Touch, Pen),
                Order::PenThenBar => (Pen, Touch),
            };
            let far = |device| if device == Touch { quarter } else { 40.0 };
            put(&mut app, a, PointerPhase::Down, 0.0);
            for step in 1..=4 {
                put(&mut app, a, PointerPhase::Move, far(a) * step as f32 / 8.0);
            }
            put(&mut app, b, PointerPhase::Down, 0.0);
            for step in 1..=8 {
                put(&mut app, b, PointerPhase::Move, far(b) * step as f32 / 8.0);
                put(
                    &mut app,
                    a,
                    PointerPhase::Move,
                    far(a) * (4 + step.min(4)) as f32 / 8.0,
                );
                let lent = app.flight.as_ref().is_some_and(|f| f.poses);
                let called = app
                    .flight
                    .as_ref()
                    .is_some_and(|f| f.wanted.load(Ordering::Relaxed));
                assert!(!lent || called, "two in hand: not lent, or on its way home");
            }
            let (up, then) = match first_up {
                Order::BarThenPen => (Touch, Pen),
                Order::PenThenBar => (Pen, Touch),
            };
            put(&mut app, up, PointerPhase::Up, far(up));
            for _ in 0..3 {
                put(&mut app, then, PointerPhase::Move, far(then));
            }
            put(&mut app, then, PointerPhase::Up, far(then));
            for _ in 0..3 {
                app.wait_for_commits().unwrap();
                app.frame(app.clock + 1.0, 0.016).unwrap();
            }
            app.wait_for_commits().unwrap();
            assert!(!app.scene.overriding(), "no preview is left up");
            let after = math::translation(&app.scene.control_frame(hand).unwrap().world);
            let influence = app.scene.anim_layers()[0].influence;
            (after, influence, app.session.history.undo_depth())
        };
        use Order::{BarThenPen, PenThenBar};
        for down in [BarThenPen, PenThenBar] {
            for up in [BarThenPen, PenThenBar] {
                let without = run(down, up, false);
                let (_, influence, steps) = without;
                assert!(
                    (influence - 0.75).abs() < 1e-6,
                    "{down:?} {up:?}: {influence}"
                );
                assert_eq!(steps, 2, "{down:?} {up:?}: both edits");
                assert_eq!(run(down, up, true), without, "{down:?} {up:?}: as without");
            }
        }
    }

    /// A finger or the palm lands on the gizmo while the pen drags it: the
    /// pen's drag stays the pen's, and its edit lands whole, as one step.
    #[test]
    fn a_palm_on_the_gizmo_in_mid_pen_drag_leaves_the_pens_edit_whole() {
        use ovrig_core::SelectMode;
        use ovrig_types::math;
        use PointerDevice::{Pen, Touch};
        let run = |palm: bool, pose_worker: bool| {
            let options = Options {
                backend: Backend::Null,
                size: (1280, 720),
                workspace: "animate".into(),
                pose_worker,
                ..Options::default()
            };
            let mut app = App::new(&options).unwrap();
            let hand = app.scene.path_id("/Rig/Arm_L/hand_ctl").unwrap();
            app.session.selection.apply(SelectMode::Replace, &[hand]);
            app.key(&KeyChord::plain("f")).unwrap();
            app.frame(0.0, 0.0).unwrap();
            let before = math::translation(&app.scene.control_frame(hand).unwrap().world);
            let centre = app.viewport.view().project(before).unwrap();
            let put = |app: &mut App, device, phase, dx: f32| {
                let clock = app.clock + 0.016;
                let id = if device == Touch { 1 } else { 2 };
                let mut sample =
                    PointerSample::new(device, phase, id, clock, centre.x + dx, centre.y);
                sample.pressure = if phase == PointerPhase::Up { 0.0 } else { 0.6 };
                app.pointer(&sample).unwrap();
                app.frame(clock, 0.016).unwrap();
            };
            put(&mut app, Pen, PointerPhase::Down, 0.0);
            for step in 1..=4 {
                put(&mut app, Pen, PointerPhase::Move, 10.0 * step as f32);
            }
            if palm {
                // On the handle the pen began on, and dragged a little.
                put(&mut app, Touch, PointerPhase::Down, 0.0);
                put(&mut app, Touch, PointerPhase::Move, 12.0);
                put(&mut app, Touch, PointerPhase::Move, 24.0);
            }
            for step in 5..=8 {
                put(&mut app, Pen, PointerPhase::Move, 10.0 * step as f32);
            }
            if palm {
                put(&mut app, Touch, PointerPhase::Up, 24.0);
            }
            put(&mut app, Pen, PointerPhase::Up, 80.0);
            for _ in 0..3 {
                app.wait_for_commits().unwrap();
                app.frame(app.clock + 1.0, 0.016).unwrap();
            }
            app.wait_for_commits().unwrap();
            assert!(!app.scene.overriding(), "no preview is left up");
            let after = math::translation(&app.scene.control_frame(hand).unwrap().world);
            let selected = app.session.selection.lead();
            (after, app.session.history.undo_depth(), selected)
        };
        let alone = run(false, false);
        assert_eq!(alone.1, 1);
        assert_ne!(alone.0, [0.0; 3]);
        assert_eq!(
            run(true, false),
            alone,
            "with a palm on it: the pen's edit, whole"
        );
        assert_eq!(run(true, true), alone, "and with lending on");
        assert_eq!(run(false, true), alone);
    }

    /// A panic on the thread a scene is lent to does not take the scene
    /// with it: the scene comes back, it is said, nothing is lent again,
    /// and the drag goes on and ends as one that was never lent.
    #[test]
    fn a_panic_where_the_scene_is_lent_gives_the_scene_back() {
        use ovrig_core::SelectMode;
        use ovrig_types::math;
        // Mid-drag, or once the drag has ended and before its commits land.
        let run = |panics: Option<bool>| {
            let after = panics == Some(true);
            let panics = panics.is_some();
            let options = Options {
                backend: Backend::Null,
                size: (1280, 720),
                workspace: "animate".into(),
                pose_worker: panics,
                ..Options::default()
            };
            let mut app = App::new(&options).unwrap();
            let hand = app.scene.path_id("/Rig/Arm_L/hand_ctl").unwrap();
            app.session.selection.apply(SelectMode::Replace, &[hand]);
            app.key(&KeyChord::plain("f")).unwrap();
            app.frame(0.0, 0.0).unwrap();
            let before = math::translation(&app.scene.control_frame(hand).unwrap().world);
            let centre = app.viewport.view().project(before).unwrap();
            let put = |app: &mut App, phase, dx: f32| {
                let clock = app.clock + 0.016;
                let (x, y) = (centre.x + dx, centre.y);
                let mut sample = PointerSample::new(PointerDevice::Mouse, phase, 1, clock, x, y);
                sample.pressure = if phase == PointerPhase::Up { 0.0 } else { 0.6 };
                app.pointer(&sample).unwrap();
                app.frame(clock, 0.016).unwrap();
            };
            put(&mut app, PointerPhase::Down, 0.0);
            put(&mut app, PointerPhase::Move, 10.0);
            if panics {
                let flying = app.flight.as_ref().expect("lent once values are up");
                assert!(flying.poses);
                let mut loan = flying.loan.lock().unwrap();
                (loan.trip, loan.trip_after) = (!after, after);
            }
            let until = std::time::Instant::now() + std::time::Duration::from_secs(20);
            let mut step = 2;
            while app.busy() && !after || step <= 8 {
                assert!(
                    std::time::Instant::now() < until,
                    "the scene never came back"
                );
                put(&mut app, PointerPhase::Move, 10.0 * step.min(8) as f32);
                step += 1;
                std::thread::yield_now();
            }
            let said = |app: &App| {
                let notice = app.notice().unwrap_or_default().to_string();
                assert!(notice.starts_with("Posing a drag failed"), "{notice}");
                assert!(!notice.contains("may be missing"), "none landing: {notice}");
                assert!(!app.pose_worker, "nothing is lent again");
            };
            if panics && !after {
                said(&app);
                put(&mut app, PointerPhase::Move, 80.0);
                assert!(!app.busy(), "the drag goes on with the scene here");
            }
            put(&mut app, PointerPhase::Up, 80.0);
            if after {
                // The release was handed to that thread, which then failed:
                // its commits are not lost with it.
                assert_eq!(app.commit_log().ended_lent, 1);
                while app.pose_worker {
                    assert!(std::time::Instant::now() < until, "it never failed");
                    std::thread::yield_now();
                    app.frame(app.clock + 0.016, 0.016).unwrap();
                }
                said(&app);
            }
            app.wait_for_commits().unwrap();
            app.frame(app.clock + 1.0, 0.016).unwrap();
            app.wait_for_commits().unwrap();
            assert!(!app.scene.overriding());
            let after = math::translation(&app.scene.control_frame(hand).unwrap().world);
            // What a save would write of it: the control's own values.
            let values: Vec<_> = ["tx", "ty", "tz"]
                .iter()
                .map(|channel| {
                    let path = format!("/Rig/Arm_L/hand_ctl.avars:{channel}");
                    let id = app.scene.path_id(&path).unwrap();
                    app.scene.attribute_value(id)
                })
                .collect();
            (after, app.session.history.undo_depth(), values)
        };
        let without = run(None);
        assert_eq!(without.1, 1);
        assert!(without
            .2
            .iter()
            .any(|v| v.as_ref().is_some_and(|v| v[0] != 0.0)));
        assert_eq!(run(Some(false)), without, "mid-drag: the stage is the same");
        assert_eq!(
            run(Some(true)),
            without,
            "after the release: one step, the same"
        );
    }

    #[test]
    fn a_gizmo_drag_the_platform_takes_back_is_put_back() {
        use ovrig_core::SelectMode;
        use ovrig_types::math;
        use PointerDevice::{Pen, Touch};
        for with_pen in [false, true] {
            let mut app = null_app("animate");
            let hand = app.scene.path_id("/Rig/Arm_L/hand_ctl").unwrap();
            app.session.selection.apply(SelectMode::Replace, &[hand]);
            app.key(&KeyChord::plain("f")).unwrap();
            app.frame(0.0, 0.0).unwrap();
            let before = math::translation(&app.scene.control_frame(hand).unwrap().world);
            let c = app.viewport.view().project(before).unwrap();
            let put = |app: &mut App, device, phase, x: f32, y: f32| {
                app.pointer(&PointerSample::new(device, phase, 1, app.clock, x, y))
                    .unwrap();
                app.frame(app.clock + 0.016, 0.016).unwrap();
            };
            put(&mut app, Touch, PointerPhase::Down, c.x, c.y);
            put(&mut app, Touch, PointerPhase::Move, c.x + 30.0, c.y);
            put(&mut app, Touch, PointerPhase::Move, c.x + 60.0, c.y);
            if with_pen {
                put(&mut app, Pen, PointerPhase::Down, c.x + 300.0, c.y + 200.0);
                put(&mut app, Pen, PointerPhase::Move, c.x + 340.0, c.y + 200.0);
            }
            put(&mut app, Touch, PointerPhase::Cancel, c.x + 60.0, c.y);
            app.wait_for_commits().unwrap();
            if with_pen {
                put(&mut app, Pen, PointerPhase::Up, c.x + 340.0, c.y + 200.0);
            }
            app.frame(app.clock + 0.016, 0.016).unwrap();
            app.wait_for_commits().unwrap();
            let after = math::translation(&app.scene.control_frame(hand).unwrap().world);
            let moved = math::length(math::sub(after, before));
            assert_eq!(app.commit_log().landed, 0);
            assert!(moved < 1e-9, "{moved}");
        }
    }

    #[test]
    fn a_scrub_the_platform_takes_back_is_over_and_the_pen_goes_on() {
        use PointerDevice::{Pen, Touch};
        let mut app = app_painting();
        let bar = app.timeline.rect;
        let y = (bar.min.y + bar.max.y) * 0.5;
        contact(&mut app, Touch, PointerPhase::Down, 700.0, y);
        contact(&mut app, Touch, PointerPhase::Move, 760.0, y);
        let time = app.session.time();
        touches(&mut app, Pen, 900.0);
        contact(&mut app, Touch, PointerPhase::Cancel, 760.0, y);
        assert!(says(&app, "stroke=on"), "the pen's stroke is its own");
        contact(&mut app, Pen, PointerPhase::Up, 900.0, 240.0);
        app.wait_for_commits().unwrap();
        assert_eq!(app.session.time(), time);
        assert_eq!(weight(&mut app), 0.5);
        // The timeline has let go too.
        touches(&mut app, Pen, 900.0);
        assert!(says(&app, "stroke=on"));
    }

    #[test]
    fn a_tap_on_a_touch_region_goes_to_touch_pose_first() {
        use ovrig_core::SelectMode;
        use ovrig_types::{math, Modifiers};
        let mut app = null_app("animate");
        let hand = app.scene.path_id("/Rig/Arm_L/hand_ctl").unwrap();
        let region = app.scene.path_id("/Rig/TouchPose/Hand_touch").unwrap();
        app.session.selection.apply(SelectMode::Replace, &[hand]);
        app.key(&KeyChord::plain("f")).unwrap();
        app.session.selection.apply(SelectMode::Replace, &[]);
        app.frame(0.0, 0.0).unwrap();
        let view = app.viewport.view().clone();
        let eye = view.eye();
        let face = app
            .scene
            .touch_faces(region)
            .into_iter()
            .find(|f| math::dot(f.normal, math::sub(f.center, eye)) < 0.0)
            .unwrap();
        let at = view.project(face.center).unwrap();
        let tap = |app: &mut App, modifiers: Modifiers| {
            app.route(vec![Gesture::Tap {
                device: PointerDevice::Pen,
                position: at,
                modifiers,
            }])
            .unwrap();
            app.frame(0.0, 0.0).unwrap();
        };
        tap(&mut app, Modifiers::default());
        assert_eq!(app.session.selection.items(), [hand]);
        // Shift toggles, in the picker and in the viewport alike.
        let shift = Modifiers {
            shift: true,
            ..Modifiers::default()
        };
        tap(&mut app, shift);
        assert!(app.session.selection.is_empty());
    }

    /// Presses and lets go of the right button at one spot.
    fn open_menu(app: &mut App, at: ovrig_types::Vec2) {
        for phase in [PointerPhase::Down, PointerPhase::Up] {
            let mut sample = PointerSample::new(PointerDevice::Mouse, phase, 0, 0.0, at.x, at.y);
            sample.buttons.primary = false;
            sample.buttons.secondary = phase == PointerPhase::Down;
            app.pointer(&sample).unwrap();
        }
    }

    #[test]
    fn a_snap_key_holds_while_it_is_down() {
        let mut app = null_app("animate");
        assert!(app.key(&KeyChord::plain("x")).unwrap());
        assert!(app.session.holds.grid && !app.session.holds.step);
        assert!(app.key(&KeyChord::plain("j")).unwrap());
        app.key_up("x");
        assert!(!app.session.holds.grid && app.session.holds.step);
        // A key that holds nothing coming up changes nothing.
        app.key_up("w");
        assert!(app.session.holds.step);
        // The window losing the keyboard lets go of them all.
        app.release_holds();
        assert_eq!(app.session.holds, ovrig_core::Holds::default());
    }

    #[test]
    fn a_menu_is_about_the_control_under_the_pen() {
        use ovrig_core::SelectMode;
        let mut app = null_app("animate");
        app.frame(0.0, 0.0).unwrap();
        let hand = app.scene.path_id("/Rig/Arm_L/hand_ctl").unwrap();
        let world = app.viewport.view().world[&hand];
        let on_hand = app
            .viewport
            .view()
            .project(ovrig_types::math::translation(&world))
            .unwrap();
        assert_eq!(app.control_under(on_hand), Some(hand));
        // Over the control: it becomes the selection and titles the menu.
        open_menu(&mut app, on_hand);
        assert!(app.viewport.menu_open());
        assert_eq!(app.session.selection.items(), &[hand]);
        let mut list = DrawList::default();
        app.viewport.draw_menu(&mut list);
        assert!(
            list.text.contains("hand_ctl"),
            "the wheel names its control"
        );
        assert!(app.key(&KeyChord::plain("escape")).unwrap());
        assert!(!app.viewport.menu_open(), "Escape puts the menu away");
        // Over nothing: the scene's menu, and the selection is left alone.
        let corner = ovrig_types::Vec2::new(3.0, 3.0);
        assert_eq!(app.control_under(corner), None);
        app.session.selection.apply(SelectMode::Replace, &[hand]);
        open_menu(&mut app, corner);
        assert!(app.viewport.menu_open());
        assert_eq!(app.session.selection.items(), &[hand]);
        let mut list = DrawList::default();
        app.viewport.draw_menu(&mut list);
        assert!(list.text.contains("Scene"));
    }

    /// An app whose scene answers every mesh cast with the body.
    fn app_over_the_body(workspace: &str) -> (App, ovrig_types::PathId) {
        app_with_the_body(workspace, ovrig_scene::NullScene::new())
    }

    fn app_with_the_body(
        workspace: &str,
        mut scene: ovrig_scene::NullScene,
    ) -> (App, ovrig_types::PathId) {
        let mut app = null_app(workspace);
        let body = scene.path_id("/Model/Body").unwrap();
        scene.set_mesh_under(Some(ovrig_types::MeshHit {
            mesh: body,
            face: 0,
            point: 0,
            edge: [0, 1],
            position: [0.0; 3],
            distance: 1.0,
        }));
        app.scene = Box::new(scene);
        app.frame(0.0, 0.0).unwrap();
        (app, body)
    }

    /// An app with a painted layer on the body and the brush up, set to take
    /// weight off.
    fn app_painting() -> App {
        app_painting_in(ovrig_scene::NullScene::new())
    }

    fn app_painting_in(scene: ovrig_scene::NullScene) -> App {
        let (mut app, _) = app_with_the_body("rig.rig", scene);
        app.command("weights.open.0").unwrap();
        for what in ["add:painted", "brush:subtract"] {
            app.frame(app.clock + 0.02, 0.02).unwrap();
            let at = app.target("weights", what).unwrap();
            tap(&mut app, at).unwrap();
            app.frame(app.clock + 0.02, 0.02).unwrap();
            app.wait_for_commits().unwrap();
        }
        app.frame(app.clock + 0.02, 0.02).unwrap();
        assert!(says(&app, "paint=on") && says(&app, "brush=subtract"));
        until_ready(&mut app);
        app
    }

    /// Frames until a brush would take a stroke: a worker has the mesh
    /// before that, for as long as it likes.
    fn until_ready(app: &mut App) {
        let begins = Gesture::Tap {
            device: PointerDevice::Mouse,
            position: ovrig_types::Vec2::new(900.0, 200.0),
            modifiers: Default::default(),
        };
        let began = std::time::Instant::now();
        // The first frame sends for it.
        for _ in 0..2 {
            app.frame(app.clock + 0.016, 0.016).unwrap();
        }
        let opening = |app: &App| {
            let studio = app.host.describe("studio");
            studio.is_some_and(|s| s.contains("state=opening"))
        };
        while app.away() || opening(app) || app.too_soon(&begins) {
            assert!(began.elapsed().as_secs() < 10, "it is never ready");
            // The app's clock stands: the hand has not been still for long.
            app.frame(app.clock, 0.0).unwrap();
        }
    }

    #[test]
    fn a_brush_in_hand_keeps_the_scene_until_it_is_put_down() {
        let unprepared = || {
            let mut scene = ovrig_scene::NullScene::new();
            scene.unprepared = true;
            app_painting_in(scene)
        };
        let mut app = unprepared();
        assert!(app.scene.warm_due());
        let still = |app: &mut App| {
            for _ in 0..2 {
                app.frame(app.clock + 2.0 * STILL_SECONDS, 0.02).unwrap();
            }
        };
        still(&mut app);
        assert!(!app.busy() && app.scene.warm_due(), "a stroke may be next");
        app.session.playing = true;
        still(&mut app);
        assert!(!app.busy() && app.scene.warm_due(), "it would stand still");

        let mut app = unprepared();
        app.command("workspace.animate").unwrap();
        // What the brush had a thread do may still be on its way.
        for _ in 0..2 {
            still(&mut app);
            app.wait_for_commits().unwrap();
        }
        assert!(
            !app.scene.warm_due(),
            "nothing is waiting for the scene now"
        );
    }

    fn says(app: &App, word: &str) -> bool {
        app.host
            .describe("weights")
            .is_some_and(|line| line.split(' ').any(|w| w == word))
    }

    /// A stroke down the pane, a frame a sample. `ends` lifts the button.
    fn stroke(app: &mut App, ends: bool) {
        mouse(app, PointerPhase::Down, (900.0, 200.0), false);
        for n in 1..=4 {
            mouse(
                app,
                PointerPhase::Move,
                (900.0, 200.0 + 10.0 * n as f32),
                false,
            );
            app.frame(app.clock + 0.016, 0.016).unwrap();
        }
        if ends {
            mouse(app, PointerPhase::Up, (900.0, 240.0), false);
            app.frame(app.clock + 0.016, 0.016).unwrap();
        }
    }

    /// The painted layer's weight on the point under the brush.
    fn weight(app: &mut App) -> f32 {
        let mover = app.scene.path_id("/Rig/Deform/bulge").unwrap();
        let node = app.scene.path_id("/Rig/Weights/bulge_painted").unwrap();
        app.scene.weight_field(mover, Some(node)).unwrap()[0]
    }

    #[test]
    fn a_stroke_begins_and_draws_while_the_one_before_it_lands() {
        let mut app = app_painting();
        let landed = app.commit_log().landed;
        app.lag = std::time::Duration::from_millis(1500);
        stroke(&mut app, true);
        assert!(app.busy(), "the first is on its way");
        let first = app.session.heat.clone().unwrap();
        let frames = app.commit_log().live_frames;
        stroke(&mut app, false);
        assert!(app.busy() && says(&app, "stroke=on"));
        assert!(app.held.is_empty(), "nothing waits for the scene");
        let flying = app.flight.as_ref().unwrap();
        assert!(!flying.wanted.load(Ordering::Relaxed), "nor hurries it");
        let second = app.session.heat.clone().unwrap();
        assert_ne!(first.colors[..3], second.colors[..3]);
        assert_eq!(app.commit_log().live_frames, frames + 4);
        assert_eq!(app.commit_log().missed, 0);
        mouse(&mut app, PointerPhase::Up, (900.0, 240.0), false);
        app.frame(app.clock + 0.016, 0.016).unwrap();
        assert_eq!(app.session.outbox.len(), 1, "the second waits its turn");
        app.wait_for_commits().unwrap();
        assert_eq!(app.commit_log().landed, landed + 2);
        assert_eq!(weight(&mut app), 0.0, "half off, twice");
        app.lag = std::time::Duration::ZERO;
        for left in [0.5, 1.0] {
            assert!(app.key(&KeyChord::ctrl("z")).unwrap());
            app.frame(app.clock + 0.016, 0.016).unwrap();
            app.wait_for_commits().unwrap();
            assert_eq!(weight(&mut app), left);
        }
    }

    #[test]
    fn a_stroke_under_way_when_the_one_before_it_lands_goes_on() {
        let mut app = app_painting();
        app.lag = std::time::Duration::from_millis(100);
        stroke(&mut app, true);
        stroke(&mut app, false);
        // The scene comes back under the hand, which has more to do.
        while app.busy() {
            app.frame(app.clock + 0.016, 0.016).unwrap();
        }
        assert!(says(&app, "stroke=on"));
        assert_eq!(weight(&mut app), 0.5);
        for n in 0..3 {
            let y = 245.0 + n as f32;
            mouse(&mut app, PointerPhase::Move, (900.0, y), false);
            app.frame(app.clock + 0.016, 0.016).unwrap();
        }
        mouse(&mut app, PointerPhase::Up, (900.0, 248.0), false);
        app.frame(app.clock + 0.016, 0.016).unwrap();
        app.wait_for_commits().unwrap();
        assert_eq!(weight(&mut app), 0.0);
    }

    #[test]
    fn an_undo_pressed_while_a_stroke_lands_comes_before_the_next_stroke() {
        let mut app = app_painting();
        app.lag = std::time::Duration::from_millis(300);
        stroke(&mut app, true);
        assert!(app.key(&KeyChord::ctrl("z")).unwrap());
        // The next is held behind the undo, or it would take that one back.
        stroke(&mut app, true);
        assert!(app.busy() && !app.held.is_empty());
        app.wait_for_commits().unwrap();
        app.frame(app.clock + 0.016, 0.016).unwrap();
        app.wait_for_commits().unwrap();
        assert_eq!(weight(&mut app), 0.5, "one stroke is left of two");
    }

    /// Nothing waits on the thread that draws for a mesh a worker still has:
    /// the stroke is held, whole, and Mirror is found when it can be.
    #[test]
    fn a_stroke_on_a_mesh_not_yet_ready_is_held_and_no_frame_waits_for_it() {
        let slow = std::time::Duration::from_millis(500);
        let mut made = Vec::new();
        // The last is let through to the brush all the same: it was asked
        // whether the mesh is ready just before that was to be read again.
        for (slow, through) in [(Default::default(), false), (slow, false), (slow, true)] {
            let mut app = null_app("rig.rig");
            let mut scene = ovrig_scene::NullScene::new();
            let body = scene.path_id("/Model/Body").unwrap();
            scene.set_mesh_under(Some(ovrig_types::MeshHit {
                mesh: body,
                face: 0,
                point: 0,
                edge: [0, 1],
                position: [0.0; 3],
                distance: 1.0,
            }));
            scene.set_slow_sculpt(slow);
            app.scene = Box::new(scene);
            app.frame(0.0, 0.0).unwrap();
            let shown = |app: &App| app.session.live.points.as_ref().map(|p| p.points.clone());
            open_menu(&mut app, ovrig_types::Vec2::new(900.0, 200.0));
            app.command("studio.sculpt.itself").unwrap();
            app.command("studio.sculpt.grab").unwrap();
            app.viewport.close_menu();
            let began = std::time::Instant::now();
            app.frame(app.clock + 0.016, 0.016).unwrap();
            if slow.is_zero() {
                while !app.host.describe("studio").unwrap().contains("state=ready") {
                    app.frame(app.clock + 0.016, 0.016).unwrap();
                }
            }
            app.command("studio.mirror on").unwrap();
            app.let_through = through;
            stroke(&mut app, true);
            assert!(!app.let_through, "it was asked");
            if !slow.is_zero() {
                assert!(began.elapsed() < slow, "it was drawn meanwhile");
                assert!(!app.held.is_empty(), "and is held");
            }
            // What the stroke came to, held until it lands.
            app.lag = std::time::Duration::from_millis(20);
            let mut now = shown(&app);
            while app.session.history.undo_depth() == 0 || app.session.unwritten() > 0 {
                app.session.write_run();
                now = shown(&app).or(now);
                let said = app.host.describe("studio");
                assert!(began.elapsed().as_secs() < 10, "it never landed: {said:?}");
                app.frame(app.clock + 0.016, 0.016).unwrap();
            }
            assert!(now.is_some(), "it moved nothing");
            assert_eq!(app.session.history.undo_depth(), 1, "it landed once");
            made.push(now);
            // The stand-in's body has no other side, and says so.
            let said = app.host.describe("studio").unwrap();
            assert!(said.contains(" mirror=off "), "{said}");
        }
        assert_eq!(made[0], made[1], "nothing of the stroke is lost");
        assert_eq!(made[0], made[2], "nor of one let through too soon");
    }

    /// A press that a brush is given before its mesh is ready goes back to
    /// wait for it. The stroke goes on under a pen that is still down, and a
    /// short one the pen has lifted from is drawn all the same.
    #[test]
    fn a_press_let_through_to_a_mesh_not_ready_waits_for_it_after_all() {
        for lifts in [false, true] {
            let mut scene = ovrig_scene::NullScene::new();
            scene.set_slow_sculpt(std::time::Duration::from_millis(300));
            let (mut app, _) = app_with_the_body("rig.rig", scene);
            open_menu(&mut app, ovrig_types::Vec2::new(900.0, 200.0));
            app.command("studio.shape.select ElbowBulge_L").unwrap();
            app.viewport.close_menu();
            app.frame(app.clock + 0.016, 0.016).unwrap();
            app.let_through = true;
            let up = lifts.then_some((PointerPhase::Up, 220.0));
            let down = [(PointerPhase::Down, 200.0), (PointerPhase::Move, 220.0)];
            for (phase, y) in down.into_iter().chain(up) {
                let mut sample =
                    PointerSample::new(PointerDevice::Pen, phase, 0, app.clock, 900.0, y);
                sample.buttons.primary = phase != PointerPhase::Up;
                app.pointer(&sample).unwrap();
            }
            assert!(!app.let_through, "it was asked");
            assert!(app.queued(), "it waits");
            let began = std::time::Instant::now();
            let said = |app: &App| app.host.describe("studio").unwrap();
            while app.session.unwritten() == 0 && !said(&app).contains("stroke=yes") {
                assert!(began.elapsed().as_secs() < 5, "{lifts}: {}", said(&app));
                app.frame(app.clock + 0.016, 0.016).unwrap();
            }
            let made = usize::from(lifts);
            assert_eq!(app.session.unwritten(), made, "{}", said(&app));
            assert!(!app.queued(), "all of it was played");
            for _ in 0..40 {
                app.frame(app.clock + 0.016, 0.016).unwrap();
            }
            assert_eq!(app.session.unwritten(), made, "and once");
        }
    }

    /// What is refused for a reason that stays is said, and does not wait.
    #[test]
    fn a_press_refused_for_good_says_why_and_is_not_held() {
        let mut scene = ovrig_scene::NullScene::new();
        let mesh = scene.path_id("/Model/Body").unwrap();
        let mover = scene.shape_movers(mesh)[0];
        let shape = scene.shapes(mover).remove(0);
        assert_eq!(shape.name, "ElbowBulge_L");
        let commands = vec![ovrig_core::Command::SetValues {
            attribute: shape.weight_attr,
            time: f64::NAN,
            values: vec![0.01],
        }];
        let label = "Weigh".into();
        scene
            .apply(&ovrig_core::Transaction { label, commands })
            .unwrap();
        let (mut app, _) = app_with_the_body("rig.rig", scene);
        open_menu(&mut app, ovrig_types::Vec2::new(900.0, 200.0));
        app.command("studio.shape.select ElbowBulge_L").unwrap();
        app.viewport.close_menu();
        until_ready(&mut app);
        stroke(&mut app, true);
        let said = app.host.describe("studio").unwrap();
        assert!(
            said.contains("refused=\"ElbowBulge_L_is_at_0.01_here"),
            "{said}"
        );
        assert!(!app.queued() && app.session.unwritten() == 0);
    }

    /// A stroke begun while the rig is shown on its way to a pose does not
    /// wait for the way: the rig is there at once, and it is drawn there.
    #[test]
    fn a_stroke_on_the_way_to_a_pose_has_the_rig_there_at_once() {
        let (mut app, _) = app_over_the_body("rig.rig");
        open_menu(&mut app, ovrig_types::Vec2::new(900.0, 200.0));
        app.command("studio.shape.select ElbowBulge_L").unwrap();
        app.viewport.close_menu();
        until_ready(&mut app);
        for _ in 0..8 {
            app.frame(app.clock + 0.016, 0.016).unwrap();
            app.wait_for_commits().unwrap();
        }
        let before = offsets(&mut app, "ElbowBulge_L");
        let depth = app.session.history.undo_depth();
        let said = |app: &App| app.host.describe("studio").unwrap();
        let landed = app.commit_log().landed;
        app.command("studio.shape.go").unwrap();
        while !app.scene.overriding() {
            app.frame(app.clock + 0.001, 0.001).unwrap();
        }
        assert!(said(&app).contains("way=moving"), "{}", said(&app));
        stroke(&mut app, true);
        // Five frames of 16 ms: the way itself would not be over yet.
        let lands = app.busy() || app.commit_log().landed > landed;
        assert!(lands, "{}", said(&app));
        let began = std::time::Instant::now();
        while app.session.history.undo_depth() < depth + 2 {
            assert!(began.elapsed().as_secs() < 10, "{}", said(&app));
            app.frame(app.clock + 0.0001, 0.0001).unwrap();
        }
        // Made once the pose is written, it is still in the hand.
        app.session.write_run();
        app.wait_for_commits().unwrap();
        assert_ne!(offsets(&mut app, "ElbowBulge_L"), before);
        app.frame(app.clock + 0.016, 0.016).unwrap();
        assert!(said(&app).contains("way=1.00"), "{}", said(&app));
    }

    /// The write of the pose waits for as long as the pen is down. The rig
    /// is seen and drawn on at the pose all that time, not part of the way.
    #[test]
    fn a_stroke_on_the_way_to_a_pose_is_drawn_at_the_pose_while_the_pen_is_down() {
        let (mut app, _) = app_over_the_body("rig.rig");
        open_menu(&mut app, ovrig_types::Vec2::new(900.0, 200.0));
        app.command("studio.shape.select ElbowBulge_L").unwrap();
        app.viewport.close_menu();
        until_ready(&mut app);
        for _ in 0..8 {
            app.frame(app.clock + 0.016, 0.016).unwrap();
            app.wait_for_commits().unwrap();
        }
        let body = app.scene.path_id("/Model/Body").unwrap();
        let mover = app.scene.shape_mover(body).unwrap();
        let shapes = app.scene.shapes(mover);
        let shape = shapes.iter().find(|s| s.name == "ElbowBulge_L").unwrap();
        let goal = app.scene.pose_goal(shape.driver.unwrap(), 1.0).unwrap();
        let goal = goal.values;
        let at = |app: &App| -> Vec<_> {
            let now = |id| app.scene.attribute_value(id).map_or(0.0, |v| v[0]);
            goal.iter().map(|(id, _)| (*id, now(*id))).collect()
        };
        assert_ne!(at(&app), goal);
        app.command("studio.shape.go").unwrap();
        while !app.scene.overriding() {
            app.frame(app.clock + 0.001, 0.001).unwrap();
        }
        assert_ne!(at(&app), goal, "on the way");
        stroke(&mut app, false);
        let said = |app: &App| app.host.describe("studio").unwrap();
        // The pose is found on a thread, for as long as that takes.
        let mut drawn = 0;
        for _ in frames_for(SETTLE) {
            drawn += usize::from(said(&app).contains("stroke=yes"));
            if drawn > 60 {
                break;
            }
            if !app.busy() && said(&app).contains("stroke=yes") {
                assert_eq!(at(&app), goal, "{}", said(&app));
                assert!(said(&app).contains("way=1.00"), "{}", said(&app));
            }
            app.frame(app.clock + 0.016, 0.016).unwrap();
        }
        assert!(said(&app).contains("stroke=yes"), "{}", said(&app));
    }

    /// What is drawn under the pen is the mesh at the pose too: the points a
    /// stroke shows are those of one begun once the rig had come there.
    #[test]
    fn a_stroke_on_the_way_to_a_pose_shows_the_points_of_the_pose() {
        let shown = |wait: bool| {
            let mut scene = ovrig_scene::NullScene::new();
            scene.set_shapes_follow(true);
            let (mut app, _) = app_with_the_body("rig.rig", scene);
            open_menu(&mut app, ovrig_types::Vec2::new(900.0, 200.0));
            app.command("studio.shape.select ElbowBulge_L").unwrap();
            app.viewport.close_menu();
            until_ready(&mut app);
            let settle = |app: &mut App| {
                for _ in 0..20 {
                    app.frame(app.clock + 0.016, 0.016).unwrap();
                    app.wait_for_commits().unwrap();
                }
            };
            settle(&mut app);
            // The shape does something to the mesh, by how far it is on.
            app.command("studio.shape.go").unwrap();
            settle(&mut app);
            stroke(&mut app, true);
            // Both strokes are held while a worker makes the mesh ready.
            let began = std::time::Instant::now();
            while offsets(&mut app, "ElbowBulge_L").is_none_or(|d| d.offsets.is_empty()) {
                assert!(began.elapsed().as_secs() < 10, "no stroke");
                app.session.write_run();
                settle(&mut app);
            }
            // Part of the way there, where the mesh is in hand as it is.
            let body = app.scene.path_id("/Model/Body").unwrap();
            let mover = app.scene.shape_mover(body).unwrap();
            let shapes = app.scene.shapes(mover);
            let shape = shapes.iter().find(|s| s.name == "ElbowBulge_L").unwrap();
            let goal = app.scene.pose_goal(shape.driver.unwrap(), 0.6).unwrap();
            let set = |(attribute, value): (_, f64)| ovrig_core::Command::SetValues {
                attribute,
                time: f64::NAN,
                values: vec![value],
            };
            let commands = goal.values.into_iter().map(set).collect();
            let label = "part of the way".into();
            app.session
                .commit(ovrig_core::Transaction { label, commands }, false);
            settle(&mut app);
            app.command("studio.shape.go").unwrap();
            while !app.scene.overriding() {
                app.frame(app.clock + 0.001, 0.001).unwrap();
            }
            if wait {
                settle(&mut app);
            }
            // The write of the pose is on its way for a while.
            app.lag = std::time::Duration::from_millis(100);
            stroke(&mut app, false);
            let began = std::time::Instant::now();
            while !app.host.describe("studio").unwrap().contains("stroke=yes") {
                assert!(began.elapsed().as_secs() < 10, "no stroke");
                app.frame(app.clock + 0.016, 0.016).unwrap();
            }
            for _ in 0..60 {
                app.frame(app.clock + 0.016, 0.016).unwrap();
            }
            let live = app.session.live.points.as_ref();
            live.expect("points under the pen").points.clone()
        };
        let (there, on_the_way) = (shown(true), shown(false));
        assert_eq!(there.len(), on_the_way.len());
        let off = there.iter().zip(&on_the_way).map(|(a, b)| (a - b).abs());
        assert!(off.fold(0.0, f32::max) < 1e-4, "{there:?} {on_the_way:?}");
    }

    /// A shape chosen from the wheel before the mesh's are listed is in hand
    /// once they are, with no more input, and what was done after it comes
    /// after it. No frame waits for the list.
    #[test]
    fn a_shape_chosen_before_they_are_listed_is_taken_once_they_are() {
        let mut scene = ovrig_scene::NullScene::new();
        let listing = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
        scene.set_listing(listing.clone());
        let (mut app, _) = app_with_the_body("rig.rig", scene);
        let said = |app: &App| app.host.describe("studio").unwrap();
        let nothing = said(&app);
        open_menu(&mut app, ovrig_types::Vec2::new(900.0, 200.0));
        app.command("studio.shape.select ElbowBulge_L").unwrap();
        app.viewport.close_menu();
        stroke(&mut app, true);
        for _ in 0..5 {
            app.frame(app.clock + 0.016, 0.016).unwrap();
        }
        assert_eq!(said(&app), nothing, "nothing is opened meanwhile");
        assert!(matches!(&app.held[0], Held::Command(id) if id.contains("select")));
        assert!(app.held.len() > 1, "the stroke is behind it");
        listing.store(false, Ordering::Relaxed);
        let began = std::time::Instant::now();
        while app.session.history.undo_depth() == 0 {
            assert!(began.elapsed().as_secs() < 10, "{}", said(&app));
            app.frame(app.clock + 0.016, 0.016).unwrap();
        }
        assert!(app.held.is_empty());
        assert!(said(&app).contains("ElbowBulge_L"), "{}", said(&app));
    }

    /// The same for a row that is tapped on the wheel itself.
    #[test]
    fn a_brush_tapped_on_the_wheel_waits_for_the_list() {
        let mut scene = ovrig_scene::NullScene::new();
        let listing = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
        scene.set_listing(listing.clone());
        let (mut app, _) = app_with_the_body("rig.rig", scene);
        let said = |app: &App| app.host.describe("studio").unwrap();
        let nothing = said(&app);
        open_menu(&mut app, ovrig_types::Vec2::new(900.0, 400.0));
        let menu = app.viewport.describe_menu();
        let row = app.target("menu", "row:Sculpt_the_mesh_itself");
        tap(&mut app, row.unwrap_or_else(|| panic!("{menu}"))).unwrap();
        assert!(!app.viewport.menu_open(), "the wheel is gone at once");
        app.frame(app.clock + 0.016, 0.016).unwrap();
        assert_eq!(said(&app), nothing, "nothing is opened meanwhile");
        assert_eq!(app.held.len(), 1);
        listing.store(false, Ordering::Relaxed);
        app.frame(app.clock + 0.016, 0.016).unwrap();
        assert!(app.held.is_empty());
        assert_ne!(said(&app), nothing);
    }

    /// In another pose the mesh is made ready anew. A pen that comes down
    /// meanwhile and hardly moves draws all the same, and has no menu open
    /// under it, however long after "go" it was.
    #[test]
    fn a_pen_that_comes_down_on_the_way_to_a_pose_draws() {
        for (rest, after) in [(1, 0), (1, 2), (1, 9), (4, 1), (30, 0), (30, 2), (30, 9)] {
            let mut scene = ovrig_scene::NullScene::new();
            scene.set_slow_sculpt(std::time::Duration::from_millis(60));
            let (mut app, _) = app_with_the_body("rig.rig", scene);
            open_menu(&mut app, ovrig_types::Vec2::new(900.0, 200.0));
            app.command("studio.shape.select ElbowBulge_L").unwrap();
            app.viewport.close_menu();
            app.lag = std::time::Duration::from_millis(20);
            let frames = |app: &mut App, many: usize| {
                for _ in 0..many {
                    app.frame(app.clock + 0.016, 0.016).unwrap();
                    std::thread::sleep(std::time::Duration::from_millis(1));
                }
            };
            let said = |app: &App| app.host.describe("studio").unwrap();
            while !said(&app).contains("state=ready") {
                frames(&mut app, 1);
            }
            for (go, there) in [("go", "way=1.00"), ("neutral", "way=0.00")] {
                app.command(&format!("studio.shape.{go}")).unwrap();
                let began = std::time::Instant::now();
                frames(&mut app, 1);
                while !said(&app).contains(there) {
                    assert!(began.elapsed().as_secs() < 5, "{}", said(&app));
                    frames(&mut app, 1);
                }
            }
            frames(&mut app, rest);
            app.command("studio.shape.go").unwrap();
            frames(&mut app, after);
            for (phase, y) in [(PointerPhase::Down, 200.0), (PointerPhase::Move, 198.0)] {
                let mut sample =
                    PointerSample::new(PointerDevice::Pen, phase, 0, app.clock, 900.0, y);
                sample.buttons.primary = true;
                app.pointer(&sample).unwrap();
            }
            let began = std::time::Instant::now();
            while !said(&app).contains("stroke=yes") {
                let said = said(&app);
                assert!(!app.viewport.menu_open(), "{rest} {after}: a menu, {said}");
                assert!(
                    began.elapsed().as_secs() < 5,
                    "{rest} {after}: {said}; held {}, busy {}, dragging {}, away {}",
                    app.held.len(),
                    app.busy(),
                    app.recognizer.dragging(),
                    app.flight.is_some(),
                );
                frames(&mut app, 1);
            }
        }
    }

    /// The way to a pose is found anew after an edit, and not only once the
    /// rig is to go: it sets off in the next frame.
    #[test]
    fn the_rig_sets_off_in_the_next_frame_after_an_undo_too() {
        let (mut app, _) = app_over_the_body("rig.rig");
        open_menu(&mut app, ovrig_types::Vec2::new(900.0, 200.0));
        app.command("studio.shape.select ElbowBulge_L").unwrap();
        app.viewport.close_menu();
        until_ready(&mut app);
        let settle = |app: &mut App, frames: usize| {
            for _ in 0..frames {
                app.frame(app.clock + 0.016, 0.016).unwrap();
                app.wait_for_commits().unwrap();
            }
        };
        settle(&mut app, 30);
        app.command("studio.shape.go").unwrap();
        settle(&mut app, 30);
        app.session.undo();
        settle(&mut app, 30);
        assert!(!app.scene.overriding());
        app.command("studio.shape.go").unwrap();
        app.frame(app.clock + 0.016, 0.016).unwrap();
        assert!(app.scene.overriding(), "it is on its way");
    }

    /// A click made while the scene is away is seen to have been taken, once
    /// that lasts, until the scene is back. Nothing is said when nobody asks.
    #[test]
    fn a_click_that_waits_for_the_scene_says_so_in_every_workspace() {
        let ids: Vec<&str> = {
            let app = null_app("animate");
            app.host.workspaces().iter().map(|w| w.id).collect()
        };
        for id in ids {
            let (mut app, tx) = slow_app(id);
            leave(&mut app, tx, 1.0);
            app.frame(3.0, 0.016).unwrap();
            app.frame(3.02, 0.016).unwrap();
            app.frame(3.6, 0.016).unwrap();
            assert!(app.busy(), "{id}");
            assert_eq!(app.notice(), None, "{id}: nobody waits");
            let position = ovrig_types::Vec2::new(900.0, 420.0);
            app.wait_gesture(Gesture::Hover {
                position,
                device: PointerDevice::Mouse,
            });
            app.frame(3.62, 0.016).unwrap();
            assert_eq!(app.notice(), None, "{id}: a pointer at rest");
            app.waits_since = Some(3.62);
            app.wait_with(Held::Key(KeyChord::plain("t")));
            app.frame(3.7, 0.016).unwrap();
            assert_eq!(app.notice(), None, "{id}: not at once");
            let mut before = Image::default();
            app.present(&mut before).unwrap();
            app.frame(4.2, 0.016).unwrap();
            assert!(app.busy(), "{id}");
            assert_eq!(app.notice(), Some("Input waits for the scene"), "{id}");
            let mut after = Image::default();
            app.present(&mut after).unwrap();
            assert!(before != after, "{id}: it is on screen");
            app.wait_for_commits().unwrap();
            app.frame(4.3, 0.016).unwrap();
            app.frame(4.4, 0.016).unwrap();
            assert_eq!(app.notice(), None, "{id}: it was done");
        }
        // A click and a drag by the hand itself are named.
        for (drags, text) in [
            (false, "Click waits for the scene"),
            (true, "Drag waits for the scene"),
        ] {
            let (mut app, tx) = slow_app("animate");
            leave(&mut app, tx, 1.0);
            app.frame(3.0, 0.016).unwrap();
            app.frame(3.02, 0.016).unwrap();
            app.frame(3.6, 0.016).unwrap();
            mouse(&mut app, PointerPhase::Down, (900.0, 420.0), false);
            if drags {
                mouse(&mut app, PointerPhase::Move, (960.0, 460.0), false);
            } else {
                mouse(&mut app, PointerPhase::Up, (900.0, 420.0), false);
            }
            assert!(!app.held.is_empty(), "{text}");
            app.frame(3.62, 0.016).unwrap();
            assert!(app.busy());
            assert_eq!(app.notice(), Some(text), "in the next frame");
        }
        // An undo asked for meanwhile does not wait, but takes as long.
        let (mut app, tx) = slow_app("animate");
        leave(&mut app, tx, 1.0);
        app.frame(3.0, 0.016).unwrap();
        app.key(&KeyChord::ctrl("z")).unwrap();
        assert!(app.busy() && app.held.is_empty());
        app.frame(3.02, 0.016).unwrap();
        app.frame(3.6, 0.016).unwrap();
        assert_eq!(app.notice(), Some("Updating the scene"));
    }

    /// A rig that compiles for seconds has the scene here meanwhile, where
    /// weights are painted. A click that waits then says so all along.
    #[test]
    fn a_click_that_waits_for_the_scene_says_so_while_its_rig_compiles() {
        let (mut app, tx, done) = compiling_app(None);
        leave(&mut app, tx, 1.0);
        until_home(&mut app);
        assert!(app.scene.compiling() && !app.waits());
        app.key(&KeyChord::ctrl("z")).unwrap();
        app.frame(1.1, 0.016).unwrap();
        assert_eq!(app.notice(), None, "not at once");
        app.frame(1.7, 0.016).unwrap();
        assert_eq!(app.notice(), Some("Updating the scene"));
        mouse(&mut app, PointerPhase::Down, (900.0, 420.0), false);
        mouse(&mut app, PointerPhase::Up, (900.0, 420.0), false);
        for n in 0..20 {
            app.frame(1.72 + 0.1 * f64::from(n), 0.016).unwrap();
            assert!(!app.held.is_empty() && app.scene.compiling());
            assert_eq!(app.notice(), Some("Click waits for the scene"), "{n}");
        }
        done.store(true, Ordering::Relaxed);
        until_home(&mut app);
        app.wait_for_commits().unwrap();
        app.frame(5.0, 0.016).unwrap();
        app.frame(5.1, 0.016).unwrap();
        assert!(app.held.is_empty() && app.settled());
        assert_eq!(app.notice(), None);
    }

    /// Edits that land as quickly as they mostly do say nothing, in no
    /// frame, with a click behind each and however many follow each other.
    #[test]
    fn a_click_behind_an_ordinary_edit_never_says_that_it_waits() {
        let (mut app, tx) = slow_app("animate");
        app.lag = std::time::Duration::from_millis(100);
        let (began, mut behind) = (app.clock, 0);
        for n in 0..12 {
            // The next is there when this one lands, so no frame between.
            leave(&mut app, tx, f64::from(n));
            let landed = app.commit_log().landed;
            for frame in 0.. {
                assert!(frame < 200, "edit {n} does not land");
                app.frame(app.clock + 0.016, 0.016).unwrap();
                assert_eq!(app.notice(), None, "edit {n}, frame {frame}");
                if app.commit_log().landed > landed {
                    break;
                }
                if frame == 1 {
                    mouse(&mut app, PointerPhase::Down, (900.0, 420.0), false);
                    mouse(&mut app, PointerPhase::Up, (900.0, 420.0), false);
                    behind += usize::from(!app.held.is_empty());
                    leave(&mut app, tx, 100.0 + f64::from(n));
                }
                std::thread::sleep(std::time::Duration::from_millis(16));
            }
        }
        assert!(behind > 6, "{behind} clicks waited");
        assert!(app.clock - began > 2.0 * WAIT_SECONDS);
    }

    /// An undo behind a stroke that waits for the rig is not lost, and says
    /// so in the next frame.
    #[test]
    fn an_undo_behind_a_stroke_that_waits_says_so_and_is_done() {
        let (mut app, _) = app_over_the_body("rig.rig");
        open_menu(&mut app, ovrig_types::Vec2::new(900.0, 200.0));
        app.command("studio.shape.select ElbowBulge_L").unwrap();
        app.viewport.close_menu();
        until_ready(&mut app);
        app.frame(app.clock + 0.016, 0.016).unwrap();
        let steps = app.session.history.undo_depth();
        app.lag = std::time::Duration::from_millis(200);
        app.command("studio.shape.new Other").unwrap();
        app.frame(app.clock + 0.016, 0.016).unwrap();
        app.session.over_handle = true;
        stroke(&mut app, true);
        assert!(!app.held.is_empty(), "it waits");
        let undo = KeyChord {
            ctrl: true,
            ..KeyChord::plain("z")
        };
        app.key(&undo).unwrap();
        app.frame(app.clock + 0.016, 0.016).unwrap();
        assert_eq!(app.notice(), Some("Undo waits for the rig"));
        app.key(&undo).unwrap();
        app.frame(app.clock + 0.016, 0.016).unwrap();
        assert_eq!(app.notice(), Some("Undo waits for the rig (2 steps)"));
        app.lag = Default::default();
        let began = std::time::Instant::now();
        while app.busy() || !app.held.is_empty() || app.session.unsettled() {
            assert!(began.elapsed().as_secs() < 10, "{}", app.held.len());
            app.frame(app.clock + 0.016, 0.016).unwrap();
        }
        app.frame(app.clock + 0.016, 0.016).unwrap();
        // The stroke and the shape, both done and both taken back.
        assert_eq!(app.session.history.undo_depth(), steps);
        assert_eq!(app.session.history.undone().count(), 2);
        assert_eq!(app.notice(), None);
    }

    /// The offsets of a shape of the stand-in's body, by its name.
    fn offsets(app: &mut App, name: &str) -> Option<ovrig_types::ShapeDeltas> {
        app.wait_for_commits().unwrap();
        let body = app.scene.path_id("/Model/Body").unwrap();
        let mover = app.scene.shape_mover(body).unwrap();
        let shapes = app.scene.shapes(mover);
        let shape = shapes.iter().find(|shape| shape.name == name).unwrap();
        app.scene.shape_deltas(shape.samples[0].prim)
    }

    /// A shape takes seconds to make on a character: a stroke drawn in them
    /// is the new shape's, not the one's that was in hand.
    #[test]
    fn a_stroke_drawn_while_a_shape_is_made_goes_to_that_shape() {
        for (edit, takes) in [
            ("duplicate", "ElbowBulge_L_copy"),
            ("new Other", "Other"),
            ("rename Other", "Other"),
        ] {
            let (mut app, _) = app_over_the_body("rig.rig");
            open_menu(&mut app, ovrig_types::Vec2::new(900.0, 200.0));
            app.command("studio.shape.select ElbowBulge_L").unwrap();
            app.viewport.close_menu();
            until_ready(&mut app);
            app.frame(app.clock + 0.016, 0.016).unwrap();
            let before = offsets(&mut app, "ElbowBulge_L");
            app.lag = std::time::Duration::from_millis(200);
            app.command(&format!("studio.shape.{edit}")).unwrap();
            app.frame(app.clock + 0.016, 0.016).unwrap();
            assert!(app.busy());
            // The drag before this one was the gizmo's.
            app.session.over_handle = true;
            stroke(&mut app, true);
            assert!(!app.held.is_empty(), "{edit}: it waits");
            app.lag = Default::default();
            let began = std::time::Instant::now();
            // The stand-in's copy is off, which the stroke is told.
            let refused = |app: &App| {
                let said = app.host.describe("studio").unwrap();
                app.held.is_empty() && said.contains("state=refused") && takes.ends_with("_copy")
            };
            while app.session.history.undo_depth() < 2 && !refused(&app) {
                let said = app.host.describe("studio");
                assert!(began.elapsed().as_secs() < 10, "{edit}: lost, {said:?}");
                app.frame(app.clock + 0.016, 0.016).unwrap();
            }
            app.session.write_run();
            app.wait_for_commits().unwrap();
            if !takes.ends_with("_copy") {
                assert_ne!(offsets(&mut app, takes), before, "{edit}: drawn there");
            }
            if !edit.starts_with("rename") {
                assert_eq!(offsets(&mut app, "ElbowBulge_L"), before, "{edit}");
            }
        }
    }

    /// A stroke and its points belong to the workspace whose tool made them,
    /// whether it is still being drawn or on its way to the stage.
    #[test]
    fn nothing_of_a_brush_stays_when_its_workspace_is_left() {
        for lands in [false, true] {
            let (mut app, _) = app_over_the_body("rig.rig");
            open_menu(&mut app, ovrig_types::Vec2::new(900.0, 200.0));
            app.command("studio.sculpt.itself").unwrap();
            app.command("studio.sculpt.grab").unwrap();
            app.viewport.close_menu();
            until_ready(&mut app);
            for _ in 0..4 {
                app.frame(app.clock + 0.016, 0.016).unwrap();
            }
            app.lag = std::time::Duration::from_millis(60);
            stroke(&mut app, lands);
            assert!(app.session.live.points.is_some(), "a stroke is seen");
            app.command("workspace.animate").unwrap();
            for _ in 0..4 {
                app.wait_for_commits().unwrap();
                app.frame(app.clock + 0.016, 0.016).unwrap();
            }
            assert!(app.session.live.points.is_none(), "landing: {lands}");
            let said = app.host.describe("studio").unwrap_or_default();
            assert!(said.contains("task=none"), "{said}");
        }
    }

    /// What the brush is on begins from what an undo leaves, whether the undo
    /// still waits for its frame, is being carried out, or came just before.
    #[test]
    fn a_stroke_after_an_undo_begins_from_what_the_undo_leaves() {
        for away in [false, true] {
            let mut app = app_painting();
            // One that sets the weight: over what is set already it does
            // nothing, which is what a stroke begun too soon came to.
            let at = app.target("weights", "brush:replace").unwrap();
            tap(&mut app, at).unwrap();
            app.frame(app.clock + 0.02, 0.02).unwrap();
            let before = weight(&mut app);
            stroke(&mut app, true);
            app.wait_for_commits().unwrap();
            let once = weight(&mut app);
            assert_ne!(once, before);
            app.lag = std::time::Duration::from_millis(100);
            assert!(app.key(&KeyChord::ctrl("z")).unwrap());
            if away {
                app.frame(app.clock + 0.016, 0.016).unwrap();
                assert!(app.busy(), "the undo is being carried out");
            }
            stroke(&mut app, true);
            // A second undo comes after the stroke it was pressed after.
            for _ in 0..4 {
                app.wait_for_commits().unwrap();
                app.frame(app.clock + 0.016, 0.016).unwrap();
            }
            app.wait_for_commits().unwrap();
            assert!(app.held.is_empty(), "nothing is left waiting");
            assert_eq!(weight(&mut app), once, "away: {away}");
            assert!(app.key(&KeyChord::ctrl("z")).unwrap());
            app.wait_for_commits().unwrap();
            assert_ne!(weight(&mut app), once);
        }
    }

    #[test]
    fn what_comes_after_a_stroke_that_waits_for_an_undo_waits_behind_it() {
        let mut app = app_painting();
        stroke(&mut app, true);
        app.wait_for_commits().unwrap();
        let once = weight(&mut app);
        // All before the frame that sends the undo away.
        assert!(app.key(&KeyChord::ctrl("z")).unwrap());
        mouse(&mut app, PointerPhase::Down, (900.0, 200.0), false);
        for n in 1..=4 {
            mouse(
                &mut app,
                PointerPhase::Move,
                (900.0, 200.0 + 10.0 * n as f32),
                false,
            );
        }
        assert!(!app.held.is_empty(), "the stroke waits");
        app.frame(app.clock + 0.016, 0.016).unwrap();
        assert!(app.busy(), "and the undo not for the hand to let go");
        mouse(&mut app, PointerPhase::Up, (900.0, 240.0), false);
        assert!(app.key(&KeyChord::ctrl("z")).unwrap());
        for _ in 0..6 {
            app.wait_for_commits().unwrap();
            app.frame(app.clock + 0.016, 0.016).unwrap();
        }
        assert_ne!(weight(&mut app), once, "both strokes are taken back");
        assert!(app.key(&KeyChord::ctrl("y")).unwrap());
        app.wait_for_commits().unwrap();
        assert_eq!(weight(&mut app), once, "and the last comes back");
    }

    #[test]
    fn an_undo_in_the_middle_of_a_stroke_takes_the_one_before_it() {
        let mut app = app_painting();
        stroke(&mut app, true);
        app.wait_for_commits().unwrap();
        assert_eq!(weight(&mut app), 0.5);
        stroke(&mut app, false);
        assert!(app.key(&KeyChord::ctrl("z")).unwrap());
        app.frame(app.clock + 0.016, 0.016).unwrap();
        assert!(!app.busy() && says(&app, "stroke=on"), "the hand has it");
        mouse(&mut app, PointerPhase::Up, (900.0, 240.0), false);
        app.frame(app.clock + 0.016, 0.016).unwrap();
        app.wait_for_commits().unwrap();
        // What the second took off is taken off what the undo left.
        assert_eq!(weight(&mut app), 0.5);
        app.frame(app.clock + 0.016, 0.016).unwrap();
        assert!(says(&app, "least=0.500"), "and that is what is shown");
    }

    #[test]
    fn a_second_finger_ends_a_stroke_of_a_tool_that_does_not_give_it_up() {
        let mut app = app_painting();
        let touch = |app: &mut App, phase, contact, x: f32, y: f32| {
            let sample = PointerSample::new(PointerDevice::Touch, phase, contact, app.clock, x, y);
            app.pointer(&sample).unwrap();
        };
        touch(&mut app, PointerPhase::Down, 1, 900.0, 200.0);
        for n in 1..=4 {
            touch(
                &mut app,
                PointerPhase::Move,
                1,
                900.0,
                200.0 + 10.0 * n as f32,
            );
            app.frame(app.clock + 0.016, 0.016).unwrap();
        }
        assert!(says(&app, "stroke=on"));
        touch(&mut app, PointerPhase::Down, 2, 1000.0, 240.0);
        app.frame(app.clock + 0.016, 0.016).unwrap();
        app.wait_for_commits().unwrap();
        assert_eq!(
            weight(&mut app),
            0.5,
            "early as it came, the stroke is kept"
        );
    }

    #[test]
    fn a_stroke_the_workspace_leaves_or_the_platform_cancels_writes_nothing() {
        let mut app = app_painting();
        let landed = app.commit_log().landed;
        for leave in [true, false] {
            stroke(&mut app, false);
            if leave {
                app.command("workspace.animate").unwrap();
                app.frame(app.clock + 0.016, 0.016).unwrap();
                mouse(&mut app, PointerPhase::Up, (900.0, 240.0), false);
                app.frame(app.clock + 0.016, 0.016).unwrap();
                app.command("workspace.rig.rig").unwrap();
                mouse(&mut app, PointerPhase::Hover, (900.0, 240.0), false);
            } else {
                mouse(&mut app, PointerPhase::Cancel, (900.0, 240.0), false);
            }
            app.frame(app.clock + 0.016, 0.016).unwrap();
            assert!(says(&app, "stroke=off") && says(&app, "least=1.000"));
        }
        app.wait_for_commits().unwrap();
        assert_eq!(app.commit_log().landed, landed);
        // And the brush is as ready as it was.
        stroke(&mut app, true);
        app.wait_for_commits().unwrap();
        assert_eq!(weight(&mut app), 0.5);
    }

    #[test]
    fn a_brush_dabs_as_it_comes_down_and_a_finger_that_rests_has_the_menu() {
        use PointerDevice::{Mouse, Pen, Touch};
        for device in [Pen, Mouse, Touch] {
            let mut app = app_painting();
            contact(&mut app, device, PointerPhase::Down, 900.0, 220.0);
            assert!(
                says(&app, "stroke=on") && says(&app, "least=0.500"),
                "{device:?}: {:?}",
                app.host.describe("weights")
            );
            let landed = app.commit_log().landed;
            for _ in 0..40 {
                app.frame(app.clock + 0.016, 0.016).unwrap();
            }
            let rests = device == Touch;
            assert_eq!(app.viewport.menu_open(), rests, "{device:?}");
            assert_eq!(says(&app, "stroke=off"), rests, "{device:?}");
            contact(&mut app, device, PointerPhase::Up, 900.0, 220.0);
            app.wait_for_commits().unwrap();
            let (left, more) = if rests { (1.0, 0) } else { (0.5, 1) };
            assert_eq!(weight(&mut app), left, "{device:?}");
            assert_eq!(app.commit_log().landed - landed, more, "{device:?}");
        }
    }

    #[test]
    fn two_fingers_that_land_on_the_skin_leave_no_dab() {
        let mut app = app_painting();
        let landed = app.commit_log().landed;
        contact(
            &mut app,
            PointerDevice::Touch,
            PointerPhase::Down,
            900.0,
            220.0,
        );
        app.frame(app.clock + 0.3, 0.3).unwrap();
        assert!(says(&app, "stroke=on"));
        let (finger, clock) = (PointerDevice::Touch, app.clock);
        let second = PointerSample::new(finger, PointerPhase::Down, 2, clock, 950.0, 220.0);
        app.pointer(&second).unwrap();
        app.frame(app.clock + 0.016, 0.016).unwrap();
        assert!(says(&app, "stroke=off") && says(&app, "least=1.000"));
        app.wait_for_commits().unwrap();
        assert_eq!(app.commit_log().landed, landed);
    }

    /// A finger's stroke down the pane from `x`, not lifted, a frame a sample.
    fn touches(app: &mut App, device: PointerDevice, x: f32) {
        contact(app, device, PointerPhase::Down, x, 200.0);
        for n in 1..=4 {
            contact(app, device, PointerPhase::Move, x, 200.0 + 10.0 * n as f32);
            app.frame(app.clock + 0.016, 0.016).unwrap();
        }
    }

    fn contact(app: &mut App, device: PointerDevice, phase: PointerPhase, x: f32, y: f32) {
        let sample = PointerSample::new(device, phase, 1, app.clock, x, y);
        app.pointer(&sample).unwrap();
        app.frame(app.clock + 0.016, 0.016).unwrap();
    }

    /// A palm draws before the platform knows it for one. What the pen does
    /// meanwhile is not lost, and nothing of the palm's is kept, with the
    /// scene here or away with the commit before.
    #[test]
    fn a_finger_the_platform_takes_back_leaves_nothing_and_the_pen_goes_on() {
        use PointerDevice::{Pen, Touch};
        for away in [false, true] {
            for order in [
                "finger",
                "finger, pen",
                "pen, finger",
                "both, pen lifts first",
            ] {
                let mut app = app_painting();
                if away {
                    app.lag = std::time::Duration::from_millis(400);
                    stroke(&mut app, true);
                    assert!(app.busy());
                }
                let before = app.commit_log().landed;
                let pen = order.contains("pen");
                if order == "pen, finger" {
                    touches(&mut app, Pen, 900.0);
                }
                touches(&mut app, Touch, 900.0);
                if pen && order != "pen, finger" {
                    touches(&mut app, Pen, 900.0);
                }
                if order == "both, pen lifts first" {
                    contact(&mut app, Pen, PointerPhase::Up, 900.0, 240.0);
                }
                contact(&mut app, Touch, PointerPhase::Cancel, 900.0, 240.0);
                if pen && order != "both, pen lifts first" {
                    contact(&mut app, Pen, PointerPhase::Up, 900.0, 240.0);
                }
                app.lag = std::time::Duration::ZERO;
                for _ in 0..4 {
                    app.wait_for_commits().unwrap();
                    app.frame(app.clock + 0.016, 0.016).unwrap();
                }
                // Each takes half off.
                let left = |strokes: i32| (1.0 - 0.5 * strokes as f32).max(0.0);
                let strokes = i32::from(away) + i32::from(pen);
                let case = format!("{order}, away {away}: {:?}", app.host.describe("weights"));
                assert!(says(&app, "stroke=off"), "{case}");
                assert_eq!(weight(&mut app), left(strokes), "{case}");
                assert_eq!(app.commit_log().landed - before, strokes as u64, "{case}");
                // And the next stroke is taken as ever.
                touches(&mut app, Pen, 900.0);
                contact(&mut app, Pen, PointerPhase::Up, 900.0, 240.0);
                app.wait_for_commits().unwrap();
                assert_eq!(weight(&mut app), left(strokes + 1), "{case}");
            }
        }
    }

    #[test]
    fn a_finger_taken_back_while_the_pen_scrubs_leaves_nothing() {
        use PointerDevice::{Pen, Touch};
        let mut app = app_painting();
        let landed = app.commit_log().landed;
        let bar = app.timeline.rect;
        let y = (bar.min.y + bar.max.y) * 0.5;
        touches(&mut app, Touch, 900.0);
        contact(&mut app, Pen, PointerPhase::Down, 700.0, y);
        contact(&mut app, Pen, PointerPhase::Move, 760.0, y);
        assert!(says(&app, "stroke=on") && says(&app, "least=0.500"));
        contact(&mut app, Touch, PointerPhase::Cancel, 900.0, 240.0);
        assert!(says(&app, "stroke=off") && says(&app, "least=1.000"));
        let time = app.session.time();
        contact(&mut app, Pen, PointerPhase::Move, 800.0, y);
        assert_ne!(app.session.time(), time, "the pen still scrubs");
        contact(&mut app, Pen, PointerPhase::Up, 800.0, y);
        app.wait_for_commits().unwrap();
        assert_eq!(app.commit_log().landed, landed);
    }

    #[test]
    fn a_stroke_whose_mesh_or_stage_goes_is_dropped() {
        let mut app = app_painting();
        stroke(&mut app, false);
        // The layer goes from under it, as another's edit would have it.
        app.scene.undo().unwrap();
        app.frame(app.clock + 0.016, 0.016).unwrap();
        assert!(says(&app, "stroke=off") && says(&app, "nodes=0"));
        mouse(&mut app, PointerPhase::Up, (900.0, 240.0), false);
        app.frame(app.clock + 0.016, 0.016).unwrap();
        assert!(app.settled());
        // Another stage asked for in the middle of one waits for the hand,
        // and takes the mesh in it away with the tools.
        let mut app = app_painting();
        app.opener = |_| Ok(Box::new(ovrig_scene::NullScene::new()));
        stroke(&mut app, false);
        app.session.stage.ask(StageRequest::Open {
            layer: "other.usda".into(),
            agreed: app.scene.authored(),
        });
        app.frame(app.clock + 0.016, 0.016).unwrap();
        assert!(app.opening.is_none() && says(&app, "stroke=on"));
        mouse(&mut app, PointerPhase::Cancel, (900.0, 240.0), false);
        app.frame(app.clock + 0.016, 0.016).unwrap();
        assert!(app.opening.is_some());
        app.wait_for_stage().unwrap();
        assert!(says(&app, "open=none"));
    }

    fn tap(app: &mut App, at: ovrig_types::Vec2) -> Result<()> {
        for phase in [PointerPhase::Down, PointerPhase::Up] {
            app.pointer(&PointerSample::new(
                PointerDevice::Mouse,
                phase,
                0,
                0.0,
                at.x,
                at.y,
            ))?;
        }
        Ok(())
    }

    /// A point on the open menu's list line `n`, counted from the first
    /// one shown, `along` of the way across the list.
    fn list_line(app: &App, n: usize, along: f32) -> ovrig_types::Vec2 {
        let line = app.viewport.describe_menu();
        let list = line
            .split(' ')
            .find_map(|word| word.strip_prefix("list="))
            .expect("the menu has a list");
        let at: Vec<f32> = list.split(',').map(|v| v.parse().unwrap()).collect();
        let pane = app.viewport.rect.min;
        ovrig_types::Vec2::new(
            pane.x + at[0] + at[2] * along,
            pane.y + at[1] + 4.0 + (n as f32 + 0.5) * 28.0,
        )
    }

    #[test]
    fn the_panels_about_a_mesh_make_way_for_the_brush_on_it() {
        let (mut app, body) = app_over_the_body("rig.rig");
        let select = ovrig_core::SelectMode::Replace;
        app.session.selection.apply(select, &[body]);
        let mut claims = |panel: &'static str| {
            app.session.mesh_panel = panel;
            app.frame(0.0, 0.016).unwrap();
            app.session.panels.len()
        };
        let before = claims("");
        assert!(claims("studio") < before);
        assert_eq!(claims(""), before);
    }

    /// The renderer without a GPU, that counts how often it is told to stop
    /// what nobody waits for.
    struct GivesWay(
        ovrig_render::NullRenderer,
        Arc<std::sync::atomic::AtomicUsize>,
    );

    impl ovrig_render::Renderer for GivesWay {
        fn backend(&self) -> ovrig_render::Backend {
            self.0.backend()
        }
        fn resize(&mut self, width: u32, height: u32) -> Result<()> {
            self.0.resize(width, height)
        }
        fn set_mode(&mut self, mode: ovrig_render::Mode) -> Result<()> {
            self.0.set_mode(mode)
        }
        fn set_camera(&mut self, camera: &ovrig_types::Camera) -> Result<()> {
            self.0.set_camera(camera)
        }
        fn bind_paths(&mut self, paths: &[(ovrig_types::PathId, String)]) -> Result<()> {
            self.0.bind_paths(paths)
        }
        fn publish_pose(&mut self, packet: &ovrig_types::PosePacket) -> Result<()> {
            self.0.publish_pose(packet)
        }
        fn published_generation(&self) -> Option<ovrig_types::Generation> {
            self.0.published_generation()
        }
        fn notify_edits(&mut self, prims: &[String], structural: bool) -> Result<()> {
            self.0.notify_edits(prims, structural)
        }
        fn set_overlay(&mut self, overlay: &DrawList) -> Result<()> {
            self.0.set_overlay(overlay)
        }
        fn set_selection(&mut self, group: u32, prims: &[String]) -> Result<()> {
            self.0.set_selection(group, prims)
        }
        fn enqueue_pick(
            &mut self,
            min: ovrig_types::Vec2,
            max: ovrig_types::Vec2,
        ) -> Result<ovrig_render::PickTicket> {
            self.0.enqueue_pick(min, max)
        }
        fn fetch_pick(
            &mut self,
            ticket: ovrig_render::PickTicket,
        ) -> Result<Vec<ovrig_render::PickHit>> {
            self.0.fetch_pick(ticket)
        }
        fn frame(&mut self) -> Result<()> {
            self.0.frame()
        }
        fn give_way(&mut self) {
            self.1.fetch_add(1, Ordering::Relaxed);
        }
    }

    #[test]
    fn the_renderer_gives_way_to_a_hand_but_not_to_one_that_hovers() {
        let mut app = App::new(&Options::default()).unwrap();
        let count = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let renderer = GivesWay(ovrig_render::NullRenderer::new(1280, 720), count.clone());
        app.viewport = Viewport::new(Box::new(renderer), 1280, 720);
        let mut gives = |act: &dyn Fn(&mut App)| {
            let before = count.load(Ordering::Relaxed);
            act(&mut app);
            count.load(Ordering::Relaxed) > before
        };
        let point = |phase| {
            move |app: &mut App| {
                let mouse = ovrig_types::PointerDevice::Mouse;
                let sample = PointerSample::new(mouse, phase, 0, app.clock, 600.0, 300.0);
                app.pointer(&sample).unwrap();
            }
        };
        assert!(!gives(&point(PointerPhase::Hover)));
        assert!(gives(&point(PointerPhase::Down)));
        assert!(gives(&point(PointerPhase::Move)));
        assert!(gives(&point(PointerPhase::Up)));
        assert!(gives(&|app| app.scroll(1.0).unwrap()));
        assert!(gives(&|app| {
            app.key(&KeyChord::plain("q")).unwrap();
        }));
    }

    /// A mesh that is only selected has no rig compiled for its shapes, which
    /// the next commit would wait for. One a brush had compiled is kept while
    /// the mesh is selected, and a while after.
    #[test]
    fn a_rig_for_shapes_is_not_made_for_a_selection_and_is_kept_after_a_brush() {
        let (mut app, body) = app_over_the_body("rig.rig");
        let select = ovrig_core::SelectMode::Replace;
        app.session.selection.apply(select, &[body]);
        for _ in 0..4 {
            app.frame(app.clock + 10.0, 0.016).unwrap();
            assert!(app.freeing.is_none());
        }
        let compile = app.scene.shapes_ahead(body).expect("nothing made it ready");
        compile();
        // As a brush that was put away leaves it.
        (app.shapes_of, app.shapes_seen) = (Some(body), app.clock);
        for _ in 0..4 {
            app.frame(app.clock + 10.0, 0.016).unwrap();
        }
        assert!(
            app.scene.shapes_ahead(body).is_none(),
            "kept while selected"
        );
        app.session.selection = Default::default();
        app.frame(app.clock + KEEP_SHAPES - 1.0, 0.016).unwrap();
        assert!(app.freeing.is_none(), "and a while after");
        app.frame(app.clock + 2.0, 0.016).unwrap();
        app.freeing.take().unwrap().join().unwrap();
        assert!(app.scene.shapes_ahead(body).is_some(), "then it is freed");
    }

    /// The rig is copied for the shapes of what is selected, but not from under
    /// a hand, nor where nobody sculpts.
    #[test]
    fn the_rig_is_copied_for_shapes_while_the_hand_is_still() {
        let copy = |workspace: &str, apart: f64, frames: usize| {
            let (mut app, body) = app_over_the_body(workspace);
            app.session
                .selection
                .apply(ovrig_core::SelectMode::Replace, &[body]);
            app.touched_at = app.clock;
            for _ in 0..frames {
                app.frame(app.clock + apart, 0.016).unwrap();
            }
            let kept = app.shapes_of == Some(body);
            (app.scene.shapes_copy(Some(body), 1.0), kept)
        };
        assert_eq!(copy("rig.rig", 1.0, 4), (ShapesCopy::Made, true));
        assert_eq!(copy("rig.rig", 0.01, 4), (ShapesCopy::Coming, false));
        assert_eq!(copy("animate", 1.0, 4), (ShapesCopy::Coming, false));
    }

    /// The settings are in force at once: a finger over nothing turns the
    /// camera, two that tap open the menu, and a tap adds to the selection.
    #[test]
    fn a_finger_does_what_the_preferences_say() {
        use PointerDevice::Touch;
        let (mut app, _) = app_over_the_body("animate");
        let mut time = 0.0;
        let mut put = |app: &mut App, phase, contact, x: f32, y: f32| {
            time += 0.01;
            let sample = PointerSample::new(Touch, phase, contact, time, x, y);
            app.pointer(&sample).unwrap();
        };
        let mut slide = |app: &mut App| {
            let before = app.viewport.camera;
            put(app, PointerPhase::Down, 1, 100.0, 300.0);
            for i in 1..5 {
                put(app, PointerPhase::Move, 1, 100.0 + 20.0 * i as f32, 300.0);
            }
            put(app, PointerPhase::Up, 1, 180.0, 300.0);
            app.viewport.camera != before
        };
        assert!(!slide(&mut app), "a box to select with");
        for set in ["drag.orbit", "tap_two.menu"] {
            app.command(&format!("preferences.set.{set}")).unwrap();
        }
        app.frame(app.clock + 0.02, 0.02).unwrap();
        assert!(slide(&mut app), "the camera turns");
        assert!(!app.viewport.menu_open());
        put(&mut app, PointerPhase::Down, 1, 300.0, 300.0);
        put(&mut app, PointerPhase::Down, 2, 360.0, 300.0);
        put(&mut app, PointerPhase::Up, 1, 300.0, 300.0);
        put(&mut app, PointerPhase::Up, 2, 360.0, 300.0);
        assert!(app.viewport.menu_open());
        assert!(app.viewport.describe_menu().contains(" pinned=true "));
    }

    #[test]
    fn a_rig_menu_is_about_the_mesh_under_the_pen() {
        let (mut app, body) = app_over_the_body("rig.rig");
        let spot = ovrig_types::Vec2::new(640.0, 200.0);
        assert_eq!(app.mesh_under(spot), Some(body));
        open_menu(&mut app, spot);
        assert_eq!(app.session.selection.items(), &[body]);
        let menu = app.viewport.describe_menu();
        assert!(menu.starts_with("open title=Body pinned=true"), "{menu}");
        assert!(
            menu.contains(" wedges=studio.sculpt,operators.add,studio.weights,"),
            "{menu}"
        );
        assert!(menu.contains(",file,"), "{menu}");
        assert!(!menu.contains("header=Tools"), "{menu}");
        assert!(
            menu.contains(
                " row=Properties row=New_shape_at_this_pose row=Sculpt_the_mesh_itself \
                 row=Subsets:none row=Picker:off row=Touch_Pose:off row=Materials:on \
                 header=Operators_on_Body row=skin:Matrix:on:shut row=bulge:BlendShape:off:shut"
            ),
            "{menu}"
        );

        // The wheel over the open menu moves its list, not the camera.
        let eye = app.viewport.camera;
        assert!(menu.contains(" rows=11 lines=10 top=0 shown=9 "), "{menu}");
        app.scroll(-1.0).unwrap();
        assert_eq!(app.viewport.camera, eye);
        app.scroll(1.0).unwrap();

        // The skin's row is the eighth line, under the mesh's own rows and
        // the operators' title: its label selects the
        // operator and opens it on its tools, its dot turns it off, and
        // the menu stays up for both.
        let skin = app.scene.path_id("/Rig/Deform/skin").unwrap();
        let row = list_line(&app, 7, 0.5);
        tap(&mut app, row).unwrap();
        assert_eq!(app.session.selection.items(), &[skin]);
        assert!(app.viewport.menu_open());
        let menu = app.viewport.describe_menu();
        assert!(
            menu.contains(" row=skin:Matrix:on:open sub=Weights row=bulge"),
            "{menu}"
        );
        let dot = list_line(&app, 7, 0.06);
        tap(&mut app, dot).unwrap();
        let menu = app.viewport.describe_menu();
        assert!(menu.contains(" row=skin:Matrix:off:open "), "{menu}");
        assert_eq!(
            app.session.history.undo_depth(),
            0,
            "a toggle is no undo step"
        );
    }

    #[test]
    fn adding_an_operator_from_the_menu_is_one_undo_step() {
        let (mut app, body) = app_over_the_body("rig.rig");
        open_menu(&mut app, ovrig_types::Vec2::new(640.0, 200.0));
        let on_body = |app: &mut App| {
            app.scene
                .deformers()
                .iter()
                .filter(|d| d.mesh == body)
                .count()
        };
        assert_eq!(on_body(&mut app), 3);
        app.command("operators.add.RigExecSmoothMover").unwrap();
        app.wait_for_commits().unwrap();
        app.frame(0.1, 0.1).unwrap();
        assert_eq!(on_body(&mut app), 4);
        let added = app.scene.path_id("/Rig/Deform/Body_smooth").unwrap();
        assert_eq!(app.session.selection.items(), &[added]);
        assert_eq!(app.session.history.undo_depth(), 1);
        app.key(&KeyChord::ctrl("z")).unwrap();
        app.wait_for_commits().unwrap();
        assert_eq!(on_body(&mut app), 3);
    }

    #[test]
    fn a_menu_on_a_selected_operators_own_mesh_leaves_the_operator_selected() {
        use ovrig_core::SelectMode;
        let (mut app, body) = app_over_the_body("rig.rig");
        let on_body = ovrig_types::Vec2::new(640.0, 200.0);
        let skin = app.scene.path_id("/Rig/Deform/skin").unwrap();
        app.session.selection.apply(SelectMode::Replace, &[skin]);
        open_menu(&mut app, on_body);
        assert_eq!(app.session.selection.items(), &[skin]);
        let menu = app.viewport.describe_menu();
        assert!(menu.starts_with("open title=skin_on_Body "), "{menu}");
        // The menu is the mesh's all the same.
        assert!(
            menu.contains(" row=Subsets:none row=Picker:off row=Touch_Pose:off row=Materials:on header=Operators_on_Body "),
            "{menu}"
        );
        // Anything else selected gives way to the mesh, as before.
        assert!(app.viewport.close_menu());
        let hand = app.scene.path_id("/Rig/Arm_L/hand_ctl").unwrap();
        app.session.selection.apply(SelectMode::Replace, &[hand]);
        open_menu(&mut app, on_body);
        assert_eq!(app.session.selection.items(), &[body]);
        let menu = app.viewport.describe_menu();
        assert!(menu.starts_with("open title=Body "), "{menu}");
    }

    #[test]
    fn an_armed_lasso_owns_a_drag_begun_on_a_gizmo_and_the_control_stays_put() {
        use ovrig_core::SelectMode;
        let (mut app, _body) = app_over_the_body("rig.rig");
        let press = |app: &mut App, what: &str| {
            let at = app.target("weights", what).expect(what);
            tap(app, at).unwrap();
            app.wait_for_commits().unwrap();
            app.frame(0.1, 0.1).unwrap();
        };
        let drag = |app: &mut App, from: ovrig_types::Vec2| {
            for (phase, dx) in [
                (PointerPhase::Down, 0.0),
                (PointerPhase::Move, 30.0),
                (PointerPhase::Move, 60.0),
                (PointerPhase::Move, 90.0),
                (PointerPhase::Up, 90.0),
            ] {
                let (x, y) = (from.x + dx, from.y + dx * 0.5);
                app.pointer(&PointerSample::new(
                    PointerDevice::Mouse,
                    phase,
                    0,
                    0.0,
                    x,
                    y,
                ))
                .unwrap();
            }
            app.wait_for_commits().unwrap();
            app.frame(0.1, 0.1).unwrap();
        };
        app.command("weights.open.0").unwrap();
        app.frame(0.1, 0.1).unwrap();
        press(&mut app, "add:painted");
        press(&mut app, "select");
        // A control with the move gizmo on it, as it may be left selected.
        let hand = app.scene.path_id("/Rig/Arm_L/hand_ctl").unwrap();
        app.session.selection.apply(SelectMode::Replace, &[hand]);
        app.command("gizmo.translate").unwrap();
        app.frame(0.1, 0.1).unwrap();
        let line = app.host.describe("gizmo").unwrap();
        let centre: Vec<f32> = line
            .split(' ')
            .find_map(|word| word.strip_prefix("centre="))
            .expect("the gizmo is drawn")
            .split(',')
            .map(|v| v.parse().unwrap())
            .collect();
        let on_gizmo = ovrig_types::Vec2::new(centre[0], centre[1]);
        let weights = |app: &App| app.host.describe("weights").unwrap();
        assert!(weights(&app).contains(" select=on "), "{}", weights(&app));

        // The brush leaves a drag begun on the gizmo to the gizmo.
        let before = app.probe("hand_ctl").unwrap();
        drag(&mut app, on_gizmo);
        let moved = app.probe("hand_ctl").unwrap();
        assert_ne!(moved, before, "the gizmo moves the control");
        let steps = app.session.history.undo_depth();

        // Armed, the lasso has the same drag, and the control stays put.
        press(&mut app, "lasso");
        assert!(weights(&app).contains(" lasso=on "));
        app.frame(0.1, 0.1).unwrap();
        let line = app.host.describe("gizmo").unwrap();
        assert!(
            line.contains(" centre="),
            "the gizmo is still drawn: {line}"
        );
        drag(&mut app, on_gizmo);
        assert_eq!(app.probe("hand_ctl").unwrap(), moved);
        assert_eq!(app.session.history.undo_depth(), steps);
        assert_eq!(app.session.selection.items(), &[hand]);
        assert!(weights(&app).contains(" lasso_ms="), "{}", weights(&app));
        assert!(
            !weights(&app).contains(" lasso_ms=none "),
            "an outline was applied"
        );
    }

    #[test]
    fn an_animate_menu_off_every_control_stays_the_scenes() {
        use ovrig_core::SelectMode;
        let (mut app, _body) = app_over_the_body("animate");
        let hand = app.scene.path_id("/Rig/Arm_L/hand_ctl").unwrap();
        app.session.selection.apply(SelectMode::Replace, &[hand]);
        let corner = ovrig_types::Vec2::new(3.0, 3.0);
        assert_eq!(app.mesh_under(corner), None);
        open_menu(&mut app, corner);
        assert_eq!(app.session.selection.items(), &[hand]);
        let menu = app.viewport.describe_menu();
        assert!(menu.starts_with("open title=Scene "), "{menu}");
        assert!(
            menu.contains(" rows=1 ") && menu.ends_with(" row=Materials:on"),
            "{menu}"
        );
        // The scene's ring in Animate: File saves there too, and no
        // rigging tool's wedge is on it.
        assert!(menu.contains(",file,"), "{menu}");
        assert!(!menu.contains("operators"), "{menu}");
    }

    #[test]
    fn a_menu_picks_the_touched_control_not_the_nearest_origin() {
        use ovrig_types::math;
        let mut app = null_app("animate");
        app.frame(0.0, 0.0).unwrap();
        let hand = app.scene.path_id("/Rig/Arm_L/hand_ctl").unwrap();
        let root = app.scene.path_id("/Rig/Root_ctl").unwrap();
        let at = |app: &App, id| math::translation(&app.viewport.view().world[&id]);
        let (hand_at, root_at) = (at(&app, hand), at(&app, root));
        // Look at the root's origin through the hand's touch box, a little
        // off the hand's own origin: the root is the origin nearest the
        // middle of the pane, and the hand is what the pen is on.
        let through = math::add(hand_at, [0.0, 0.2, 0.0]);
        let back = math::sub(through, root_at);
        let reach = math::length(back);
        assert!(reach > 1.0, "the demo's hand is away from its root");
        let back = math::scaled(back, 1.0 / reach);
        app.viewport.camera.target = root_at;
        app.viewport.camera.yaw = back[0].atan2(back[2]).to_degrees();
        app.viewport.camera.pitch = back[1].asin().to_degrees();
        app.viewport.camera.distance = reach + 4.0;
        app.frame(0.0, 0.0).unwrap();
        let view = app.viewport.view().clone();
        let middle = view.project(root_at).unwrap();
        let hand_px = view.project(hand_at).unwrap();
        assert!(
            middle.distance(hand_px) > 1.0,
            "the root's origin is nearer"
        );
        // A click there selects the hand...
        let (origin, direction) = view.ray(middle);
        let hit = app.scene.touch_cast(origin, direction).unwrap();
        let clicked = app
            .scene
            .touch_regions()
            .into_iter()
            .find(|r| r.region == hit.region)
            .unwrap()
            .control;
        assert_eq!(clicked, hand);
        // ...and so the menu opened there is the hand's.
        assert_eq!(app.control_under(middle), Some(hand));
        open_menu(&mut app, middle);
        assert_eq!(app.session.selection.items(), &[hand]);
        let mut list = DrawList::default();
        app.viewport.draw_menu(&mut list);
        assert!(list.text.contains("hand_ctl"));
    }

    #[test]
    fn ctrl_tab_steps_round_the_workspaces() {
        let mut app = null_app("animate");
        let ids: Vec<&str> = app.host.workspaces().iter().map(|w| w.id).collect();
        for expected in ids.iter().cycle().skip(1).take(ids.len()) {
            assert!(app.key(&KeyChord::ctrl("tab")).unwrap());
            assert_eq!(app.session.workspace, *expected);
        }
        assert_eq!(app.session.workspace, "animate");
    }

    #[test]
    fn shift_tab_steps_round_the_workspaces_through_the_node_graph() {
        let mut app = null_app("animate");
        let shift_tab = KeyChord {
            shift: true,
            ..KeyChord::plain("tab")
        };
        let ids: Vec<&str> = app.host.workspaces().iter().map(|w| w.id).collect();
        assert!(ids.contains(&"rig.graph"));
        for expected in ids.iter().cycle().skip(1).take(ids.len()) {
            assert!(app.key(&shift_tab).unwrap());
            assert_eq!(app.session.workspace, *expected);
        }
    }

    #[test]
    fn keys_step_and_jump_between_keys() {
        use ovrig_core::SelectMode;
        use ovrig_timeline::Lane;
        let mut app = null_app("animate");
        let hand = app.scene.path_id("/Rig/Arm_L/hand_ctl").unwrap();
        app.session.selection.apply(SelectMode::Replace, &[hand]);
        let first = app.session.time();
        // Key at the first frame and ten frames on.
        assert!(app.key(&KeyChord::plain("s")).unwrap());
        for _ in 0..10 {
            app.key(&KeyChord::plain("right")).unwrap();
        }
        app.key(&KeyChord::plain("s")).unwrap();
        app.wait_for_commits().unwrap();
        assert_eq!(app.session.history.undo_depth(), 2);
        app.frame(0.0, 0.0).unwrap();
        // The rig has layers and the active one, Base, does not move the
        // hand: the avars' own keys are not the lane's.
        assert!(app.timeline.lanes.contains(&Lane::Keys(Vec::new())));
        // Polish does, and its keys are.
        let polish = app
            .scene
            .path_id("/Rig/AnimLayers/Polish/Arm_L_hand_ctl__tx.inputs:value")
            .unwrap();
        for time in [first, first + 10.0] {
            app.session.commit(
                ovrig_core::Transaction {
                    label: "Key".into(),
                    commands: vec![ovrig_core::Command::SetValues {
                        attribute: polish,
                        time,
                        values: vec![1.0],
                    }],
                },
                false,
            );
        }
        let settle = |app: &mut App| {
            app.frame(0.0, 0.0).unwrap();
            while app.busy() {
                std::thread::yield_now();
                app.frame(0.0, 0.0).unwrap();
            }
        };
        settle(&mut app);
        app.command("anim_layers.active.0").unwrap();
        settle(&mut app);
        app.frame(0.0, 0.0).unwrap();
        assert!(app
            .timeline
            .lanes
            .contains(&Lane::Keys(vec![first, first + 10.0])));
        app.key(&KeyChord::plain(",")).unwrap();
        assert_eq!(app.session.time(), first);
        app.key(&KeyChord::plain(".")).unwrap();
        assert_eq!(app.session.time(), first + 10.0);
        app.key(&KeyChord::plain("end")).unwrap();
        assert_eq!(app.session.time(), app.session.play_range().1);
        // Back on Base the lane is empty again.
        app.key(&KeyChord::ctrl("z")).unwrap();
        settle(&mut app);
        app.frame(0.0, 0.0).unwrap();
        assert!(app.timeline.lanes.contains(&Lane::Keys(Vec::new())));
    }

    #[test]
    fn graph_workspace_draws_the_noodles_overlay() {
        let mut app = null_app("rig.graph");
        app.frame(0.0, 0.0).unwrap();
        assert!(app.viewport.dim_scene > 0.0);
    }

    #[test]
    fn resize_lays_out_the_viewport_above_the_timeline() {
        let mut app = null_app("animate");
        app.resize(800, 500).unwrap();
        assert_eq!(app.viewport.rect.height(), (500 - TIMELINE_HEIGHT) as f32);
        assert_eq!(app.timeline.rect.min.y, (500 - TIMELINE_HEIGHT) as f32);
        assert_eq!(app.timeline.rect.width(), 800.0);
    }

    #[test]
    fn space_toggles_playback() {
        let mut app = null_app("animate");
        assert!(!app.session.playing);
        assert!(app.key(&KeyChord::plain("space")).unwrap());
        assert!(app.session.playing);
        assert!(!app.key(&KeyChord::plain("k")).unwrap());
    }

    #[test]
    fn present_fills_the_window() {
        let mut app = null_app("animate");
        app.resize(320, 240).unwrap();
        app.frame(0.0, 0.0).unwrap();
        let mut window = Image::default();
        app.present(&mut window).unwrap();
        assert_eq!(window.pixels.len(), 320 * 240);
        // The viewport's backdrop and the timeline's panel differ.
        assert_ne!(window.at(160, 10), window.at(160, 239));
    }

    #[test]
    fn the_strip_goes_over_the_apps_room_in_the_same_window() {
        let shown = |strip: Option<&DrawList>| {
            let mut app = null_app("animate");
            if let Some(strip) = strip {
                app.set_strip(20, strip).unwrap();
            }
            app.resize(320, 240).unwrap();
            app.frame(0.0, 0.0).unwrap();
            let mut window = Image::default();
            app.present(&mut window).unwrap();
            (app, window)
        };
        let (_, bare) = shown(None);
        let mut strip = DrawList::default();
        let red = ovrig_types::Rgba::new(1.0, 0.0, 0.0, 1.0);
        let none = ovrig_types::Rgba::new(0.0, 0.0, 0.0, 0.0);
        strip.rect(Rect::from_xywh(0.0, 0.0, 320.0, 20.0), 0.0, red, none, 0);
        let (app, window) = shown(Some(&strip));
        // The window is as big as it was; the app's room is under the strip.
        assert_eq!(app.window_size(), (320, 240));
        assert_eq!(app.size(), (320, 220));
        assert_eq!(app.view_size(), (320, 220 - TIMELINE_HEIGHT));
        assert_eq!(app.timeline.rect.min.y, (220 - TIMELINE_HEIGHT) as f32);
        assert_eq!((window.width, window.height), (320, 240));
        assert_eq!(window.at(160, 5), 0x00ff_0000, "the strip");
        // The timeline is as it was across the window's bottom, moved down
        // from the app's room under the strip.
        let rows = (240 - TIMELINE_HEIGHT) as usize * 320..;
        assert!(window.pixels[rows.clone()] == bare.pixels[rows]);
    }

    #[test]
    fn a_script_checks_what_it_did() {
        use crate::script::{Check, Ledger};
        use ovrig_core::SelectMode;
        let mut app = null_app("animate");
        app.frame(0.0, 0.0).unwrap();
        let mut ledger = Ledger::default();
        let value = |value: f64| Check::Value {
            prim: "hand_ctl".into(),
            attribute: "avars:tx".into(),
            value,
            tolerance: 1e-3,
        };
        assert_eq!(app.value("hand_ctl", "avars:tx"), None);
        let tx = app.scene.path_id("/Rig/Arm_L/hand_ctl.avars:tx").unwrap();
        app.scene.set_overrides(&[(tx, vec![2.5])]).unwrap();
        let at = app.value("hand_ctl", "avars:tx").unwrap()[0];
        assert_eq!(at, 2.5);
        assert!(ledger.check(&mut app, &value(at)).is_ok());
        assert!(ledger.check(&mut app, &value(at + 1.0)).is_err());
        assert!(ledger.keep(&app, "hand_ctl"));
        assert!(ledger
            .check(&mut app, &Check::Same("hand_ctl".into(), 1e-6))
            .is_ok());
        assert!(ledger
            .check(&mut app, &Check::Moved("hand_ctl".into(), 0.1))
            .is_err());
        assert!(ledger
            .check(&mut app, &Check::Same("nobody".into(), 1.0))
            .is_err());
        assert!(!ledger.keep(&app, "nobody"));
        let at = |position, tolerance| Check::At {
            name: "hand_ctl".into(),
            position,
            tolerance,
        };
        let hand_at = app.probe("hand_ctl").unwrap();
        assert!(ledger.check(&mut app, &at(hand_at, 1e-9)).is_ok());
        let off = ovrig_types::math::add(hand_at, [0.0, 0.5, 0.0]);
        assert!(ledger.check(&mut app, &at(off, 0.6)).is_ok());
        assert!(ledger.check(&mut app, &at(off, 0.4)).is_err());
        let hand = app.scene.path_id("/Rig/Arm_L/hand_ctl").unwrap();
        app.session.selection.apply(SelectMode::Replace, &[hand]);
        let selected =
            |names: &[&str]| Check::Selected(names.iter().map(|n| n.to_string()).collect());
        assert!(ledger.check(&mut app, &selected(&["hand_ctl"])).is_ok());
        assert!(ledger.check(&mut app, &selected(&[])).is_err());
        // The demo scene draws nothing, so nothing is framed.
        assert!(ledger.check(&mut app, &Check::Framed).is_err());
        assert_eq!(ledger.failed, 7);
    }

    #[test]
    fn scrolling_dollies_in() {
        let mut app = null_app("animate");
        let before = app.viewport.camera.distance;
        app.scroll(2.0).unwrap();
        assert!(app.viewport.camera.distance < before);
    }

    #[test]
    fn the_wheel_over_the_deformer_panel_scrolls_it_and_not_the_camera() {
        use ovrig_core::SelectMode;
        let mut app = null_app("rig.rig");
        let smooth = app.scene.path_id("/Rig/Deform/smooth").unwrap();
        app.session.selection.apply(SelectMode::Replace, &[smooth]);
        app.frame(0.0, 0.0).unwrap();
        let hover = |app: &mut App, x: f32, y: f32| {
            let sample =
                PointerSample::new(PointerDevice::Mouse, PointerPhase::Hover, 0, 0.0, x, y);
            app.pointer(&sample).unwrap();
        };
        let before = app.viewport.camera.distance;
        // On the panel, at the left of the viewport: the camera stays put.
        let row = app.target("deformer_toggles", "row:smooth").unwrap();
        hover(&mut app, row.x, row.y);
        app.scroll(-2.0).unwrap();
        assert_eq!(app.viewport.camera.distance, before);
        // Off it, the wheel dollies as it always did.
        hover(&mut app, 900.0, 300.0);
        app.scroll(-2.0).unwrap();
        assert!(app.viewport.camera.distance > before);
    }

    /// A directory of the test's own, with a rig workspace's app over
    /// stand-in layers kept in it.
    /// How long a test lets the scene's own thread finish what it was sent.
    /// Bounded by time, not by a count of frames: a frame of the null app
    /// takes microseconds, so on a busy machine any fixed count can run out
    /// before that thread is scheduled at all.
    const SETTLE: std::time::Duration = std::time::Duration::from_secs(20);

    /// Frame numbers from 0 until `limit` has passed.
    fn frames_for(limit: std::time::Duration) -> impl Iterator<Item = u32> {
        let deadline = std::time::Instant::now() + limit;
        (0..).take_while(move |_| std::time::Instant::now() < deadline)
    }

    fn file_app(name: &str) -> (App, std::path::PathBuf) {
        let dir = std::env::temp_dir().join(format!("ovrig_app_{name}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut app = null_app("rig.rig");
        let mut scene = NullScene::new();
        scene.keep_files(&dir).unwrap();
        for file in scene.file_layers() {
            app.session.stamps.written(&file.path);
        }
        app.scene = Box::new(scene);
        app.opener = |_| Ok(Box::new(NullScene::new()));
        (app, dir)
    }

    /// Frames go by, without waiting in one, until the File tool's line
    /// has these words. `storage=files` also stands for `storage=fallback`:
    /// a native ovrigStorage built without the ovstorage SDK serves the
    /// same local files and says why.
    fn until_file(app: &mut App, words: &str) {
        for frame in frames_for(SETTLE) {
            app.wait_for_stage().unwrap();
            app.frame(frame as f64 / 60.0, 1.0 / 60.0).unwrap();
            let line = app.host.describe("file").unwrap();
            let line = line.replace("storage=fallback", "storage=files");
            let has: Vec<&str> = line.split(' ').collect();
            if words.split(' ').all(|w| has.contains(&w)) {
                return;
            }
            std::thread::yield_now();
        }
        panic!("never {words}: {:?}", app.host.describe("file"));
    }

    /// Whether the File tool's line has these words.
    fn file_says(app: &App, words: &str) -> bool {
        let line = app.host.describe("file").unwrap();
        let line = line.replace("storage=fallback", "storage=files");
        let has: Vec<&str> = line.split(' ').collect();
        words.split(' ').all(|w| has.contains(&w))
    }

    /// Frames as the shell has them go by, which wait for nothing.
    fn go_until(app: &mut App, what: &str, done: impl Fn(&App) -> bool) {
        for _ in frames_for(SETTLE) {
            app.frame(app.clock + 1.0 / 60.0, 1.0 / 60.0).unwrap();
            if done(app) {
                return;
            }
            std::thread::yield_now();
        }
        panic!(
            "never {what}: {:?}, {:?}",
            app.notice(),
            app.host.describe("file")
        );
    }

    /// An app started with its stage in a file, the way the user's is, with
    /// `next.usda` beside it to open.
    fn started_app(name: &str) -> (App, std::path::PathBuf) {
        started_app_by(name, |layer| {
            let mut scene = NullScene::new();
            scene.keep_files(std::path::Path::new(layer).parent().unwrap())?;
            Ok(Box::new(scene))
        })
    }

    /// The stage's files, not just written: one that is while the stage is
    /// read may be somebody else's.
    fn written_long_ago(dir: &std::path::Path) {
        NullScene::new().keep_files(dir).unwrap();
        let then = std::time::SystemTime::now() - std::time::Duration::from_secs(3600);
        for file in std::fs::read_dir(dir).unwrap() {
            let file = std::fs::File::options()
                .write(true)
                .open(file.unwrap().path());
            file.unwrap().set_modified(then).unwrap();
        }
    }

    fn started_app_by(name: &str, opener: Opener) -> (App, std::path::PathBuf) {
        let dir = std::env::temp_dir().join(format!("ovrig_app_{name}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("next.usda"), "#usda 1.0\n").unwrap();
        written_long_ago(&dir);
        let options = Options {
            layer: Some(dir.join("shot.usda").to_string_lossy().replace('\\', "/")),
            backend: Backend::Null,
            size: (1280, 720),
            workspace: "rig.rig".into(),
            ..Options::default()
        };
        let mut app = App::start_by(&options, opener).unwrap();
        app.opener = |_| Ok(Box::new(NullScene::new()));
        go_until(&mut app, "started", |app| {
            !app.starting() && file_says(app, "storage=files doc=shot.usda")
        });
        (app, dir)
    }

    /// An edit such as any tool makes.
    fn edit(app: &mut App) {
        let tx = app.scene.path_id("/Rig/Arm_L/hand_ctl.avars:tx").unwrap();
        let commands = vec![ovrig_core::Command::SetValues {
            attribute: tx,
            time: f64::NAN,
            values: vec![2.0],
        }];
        let label = "Edit".into();
        app.session
            .commit(ovrig_core::Transaction { label, commands }, false);
    }

    fn unsaved(app: &mut App) -> bool {
        app.scene.file_layers().iter().any(|l| l.dirty)
    }

    fn tap_file(app: &mut App, what: &str) {
        let at = app.target("file", what).unwrap();
        tap(app, at).unwrap();
    }

    /// The rows of the stage's own directory, on the open panel.
    fn browse(app: &mut App) {
        app.command("file.open").unwrap();
        go_until(app, "listed", |app| {
            file_says(app, "panel=open listing=ready row=next.usda:usd")
        });
    }

    fn all_text(dir: &std::path::Path) -> String {
        let mut files: Vec<_> = std::fs::read_dir(dir).unwrap().flatten().collect();
        files.sort_by_key(|f| f.path());
        files
            .iter()
            .filter_map(|f| std::fs::read_to_string(f.path()).ok())
            .collect()
    }

    /// An app with a shape in hand in a stage that has a file, and strokes
    /// drawn on it that nothing has written.
    fn app_with_strokes(name: &str, strokes: usize, opener: Opener) -> (App, std::path::PathBuf) {
        let (mut app, dir) = started_app_by(name, opener);
        open_menu(&mut app, ovrig_types::Vec2::new(900.0, 200.0));
        app.command("studio.shape.select ElbowBulge_L").unwrap();
        app.viewport.close_menu();
        until_ready(&mut app);
        for _ in 0..8 {
            app.frame(app.clock + 0.016, 0.016).unwrap();
            app.wait_for_commits().unwrap();
        }
        // What those landed may have had the mesh opened anew, on a thread.
        until_ready(&mut app);
        for _ in 0..strokes {
            stroke(&mut app, true);
        }
        (app, dir)
    }

    /// A scene with files, and its body under every pointer.
    fn over_the_body(layer: &str) -> ovrig_types::Result<NullScene> {
        let mut scene = NullScene::new();
        scene.keep_files(std::path::Path::new(layer).parent().unwrap())?;
        let body = scene.path_id("/Model/Body")?;
        scene.set_mesh_under(Some(ovrig_types::MeshHit {
            mesh: body,
            face: 0,
            point: 0,
            edge: [0, 1],
            position: [0.0; 3],
            distance: 1.0,
        }));
        Ok(scene)
    }

    /// What the shape in hand has on the stage, as far as its strokes went.
    fn reach(app: &mut App) -> f32 {
        let of = offsets(app, "ElbowBulge_L").unwrap_or_default();
        of.offsets.iter().flatten().map(|v| v.abs()).sum()
    }

    fn drawn(app: &App) -> Vec<f32> {
        app.session.live.points.as_ref().unwrap().points.clone()
    }

    #[test]
    fn strokes_on_a_shape_write_nothing_until_the_tool_is_done() {
        let (mut app, dir) =
            app_with_strokes("run", 0, |layer| Ok(Box::new(over_the_body(layer)?)));
        let (authored, landed) = (app.authored_here(), app.commit_log().landed);
        let steps = app.session.history.undo_depth();
        let none = reach(&mut app);
        let mut states = Vec::new();
        for _ in 0..3 {
            stroke(&mut app, true);
            states.push(drawn(&app));
        }
        assert!(states[0] != states[1] && states[1] != states[2]);
        assert_eq!(app.session.history.undo_depth(), steps + 3);
        for back in [1, 0] {
            assert!(app.key(&KeyChord::ctrl("z")).unwrap());
            app.frame(app.clock + 0.016, 0.016).unwrap();
            assert_eq!(drawn(&app), states[back], "shown in the same frame");
        }
        app.session.redo();
        app.frame(app.clock + 0.016, 0.016).unwrap();
        assert_eq!(drawn(&app), states[1]);
        assert!(!app.busy() && !app.session.unsettled());
        assert_eq!(
            (app.authored_here(), app.commit_log().landed),
            (authored, landed),
            "nothing was written"
        );
        assert_eq!(reach(&mut app), none);
        // Put down, it is one landing and a step each.
        app.command("studio.close").unwrap();
        app.frame(app.clock + 0.016, 0.016).unwrap();
        app.wait_for_commits().unwrap();
        assert_eq!(app.commit_log().landed, landed + 1);
        let two = reach(&mut app);
        assert!(two > none);
        app.session.redo();
        app.wait_for_commits().unwrap();
        let three = reach(&mut app);
        assert!(three > two, "the one taken back in the hand comes back");
        for less in [two, (none + two) / 2.0, none] {
            app.session.undo();
            app.wait_for_commits().unwrap();
            assert!((reach(&mut app) - less).abs() < 1e-3 * three);
        }
        assert_eq!(app.session.history.undo_depth(), steps);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_save_right_after_strokes_has_all_of_them() {
        let (mut app, dir) =
            app_with_strokes("run_save", 3, |layer| Ok(Box::new(over_the_body(layer)?)));
        app.lag = std::time::Duration::from_secs(1);
        app.command("file.save").unwrap();
        let mut longest = std::time::Duration::ZERO;
        for _ in frames_for(SETTLE) {
            let began = std::time::Instant::now();
            app.frame(app.clock + 1.0 / 60.0, 1.0 / 60.0).unwrap();
            longest = longest.max(began.elapsed());
            if app.notice() == Some("Saved 1 layer") {
                break;
            }
            std::thread::yield_now();
        }
        assert_eq!(app.notice(), Some("Saved 1 layer"));
        assert!(longest < app.lag, "no frame waited for it: {longest:?}");
        assert_eq!(app.session.unwritten(), 0);
        assert!(!unsaved(&mut app) && reach(&mut app) > 0.0);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_save_while_a_rig_compiles_waits_for_it_and_has_the_strokes() {
        static COMPILED: std::sync::OnceLock<Arc<AtomicBool>> = std::sync::OnceLock::new();
        let (mut app, dir) = app_with_strokes("run_compile", 0, |layer| {
            let mut scene = over_the_body(layer)?;
            scene.compiles = Some(COMPILED.get_or_init(Default::default).clone());
            Ok(Box::new(scene))
        });
        let compiled = COMPILED.get().unwrap();
        edit(&mut app);
        go_until(&mut app, "compiling", |app| app.scene.compiling());
        stroke(&mut app, true);
        stroke(&mut app, true);
        app.command("file.save").unwrap();
        app.command("studio.close").unwrap();
        for _ in 0..100 {
            app.frame(app.clock + 1.0 / 60.0, 1.0 / 60.0).unwrap();
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        compiled.store(true, Ordering::Relaxed);
        go_until(&mut app, "saved", |app| {
            app.notice().is_some_and(|n| n.starts_with("Saved"))
        });
        assert!(!unsaved(&mut app) && reach(&mut app) > 0.0);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn an_undo_pressed_while_a_run_is_on_its_way_takes_back_its_last_stroke() {
        let (mut app, dir) =
            app_with_strokes("run_undo", 2, |layer| Ok(Box::new(over_the_body(layer)?)));
        let steps = app.session.history.undo_depth();
        app.lag = std::time::Duration::from_millis(100);
        app.command("studio.close").unwrap();
        app.frame(app.clock + 0.016, 0.016).unwrap();
        app.frame(app.clock + 0.016, 0.016).unwrap();
        assert!(app.busy(), "it is on its way");
        assert!(app.key(&KeyChord::ctrl("z")).unwrap());
        app.frame(app.clock + 0.016, 0.016).unwrap();
        app.wait_for_commits().unwrap();
        assert_eq!(app.session.history.undo_depth(), steps - 1);
        let one = reach(&mut app);
        app.session.redo();
        app.wait_for_commits().unwrap();
        assert!(one > 0.0 && reach(&mut app) > one);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// An artist hears of a stroke that cannot be written right after it,
    /// and not at the end of the work: it goes from the mesh by itself, and
    /// the others neither wait for it nor for the user's word.
    #[test]
    fn a_stroke_the_stage_will_not_take_is_told_at_once_and_holds_no_other() {
        static REFUSES: std::sync::OnceLock<Arc<AtomicBool>> = std::sync::OnceLock::new();
        let (mut app, dir) = app_with_strokes("run_trial", 0, |layer| {
            let mut scene = over_the_body(layer)?;
            scene.refuses = Some(REFUSES.get_or_init(Default::default).clone());
            Ok(Box::new(scene))
        });
        let steps = app.session.history.undo_depth();
        let refuses = REFUSES.get().unwrap();
        stroke(&mut app, true);
        go_until(&mut app, "known to be good", |app| {
            let there = app.session.history.undo_depth() == steps + 1;
            assert!(!there || app.session.live.points.is_some());
            there && app.session.untried().is_none()
        });
        let one = drawn(&app);
        refuses.store(true, Ordering::Relaxed);
        stroke(&mut app, true);
        go_until(&mut app, "told", |app| {
            // A stroke in the hand is on the mesh in every frame.
            assert!(app.session.live.points.is_some());
            !app.session.kept.is_empty()
        });
        app.frame(app.clock + 0.016, 0.016).unwrap();
        assert_eq!(drawn(&app), one, "the mesh is without it");
        assert_eq!(app.session.history.undo_depth(), steps + 1);
        assert_eq!(app.commit_log().refused, 0, "nothing was written for it");
        let leave = app.target("studio", "fix:leave").expect("a button");
        refuses.store(false, Ordering::Relaxed);
        stroke(&mut app, true);
        app.command("file.save").unwrap();
        go_until(&mut app, "saved", |app| {
            app.notice()
                .is_some_and(|n| n.starts_with("Saved 1 layer, without 1 stroke on"))
        });
        assert_eq!(app.session.history.undo_depth(), steps + 2);
        assert_eq!(app.session.unwritten(), 1, "it is still there to be tried");
        tap(&mut app, leave).unwrap();
        app.frame(app.clock + 0.016, 0.016).unwrap();
        assert_eq!(app.session.unwritten(), 0);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_hundred_strokes_are_one_landing_and_a_hundred_steps() {
        let (mut app, dir) =
            app_with_strokes("run_long", 100, |layer| Ok(Box::new(over_the_body(layer)?)));
        let (steps, landed) = (app.session.history.undo_depth(), app.commit_log().landed);
        assert_eq!(app.session.unwritten(), 100);
        let authored = app.scene.authored();
        assert!(
            app.forsakes(authored),
            "another stage must not take its place"
        );
        app.command("studio.close").unwrap();
        app.wait_for_commits().unwrap();
        assert_eq!(app.commit_log().landed, landed + 1);
        let all = reach(&mut app);
        for _ in 0..100 {
            app.session.undo();
        }
        app.wait_for_commits().unwrap();
        assert_eq!(app.session.history.undo_depth(), steps - 100);
        assert!(reach(&mut app) < 1e-3 * all);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn strokes_the_stage_will_not_take_are_kept_and_no_save_goes_without_them() {
        static REFUSES: std::sync::OnceLock<Arc<AtomicBool>> = std::sync::OnceLock::new();
        let (mut app, dir) = app_with_strokes("run_refused", 2, |layer| {
            let mut scene = over_the_body(layer)?;
            scene.refuses = Some(REFUSES.get_or_init(Default::default).clone());
            Ok(Box::new(scene))
        });
        let steps = app.session.history.undo_depth();
        let refuses = REFUSES.get().unwrap();
        refuses.store(true, Ordering::Relaxed);
        app.command("file.save").unwrap();
        go_until(&mut app, "refused", |app| {
            !app.busy() && file_says(app, "job=none")
        });
        assert_eq!(app.session.unwritten(), 2, "both are kept");
        assert_eq!(app.session.history.undo_depth(), steps - 2);
        assert!(!app.notice().is_some_and(|n| n.starts_with("Saved")));
        // An undo now is of nothing of theirs, and they are not lost by it.
        refuses.store(false, Ordering::Relaxed);
        app.session.try_kept();
        app.wait_for_commits().unwrap();
        assert_eq!(app.session.unwritten(), 0);
        assert_eq!(app.session.history.undo_depth(), steps);
        assert!(reach(&mut app) > 0.0);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn the_first_save_is_done_when_it_says_so() {
        let (mut app, dir) = started_app("first_save");
        edit(&mut app);
        app.wait_for_commits().unwrap();
        let before = all_text(&dir);
        app.lag = std::time::Duration::from_millis(200);
        app.command("file.save").unwrap();
        go_until(&mut app, "saved", |app| {
            app.notice() == Some("Saved 1 layer")
        });
        assert!(!app.busy(), "the scene is still away with it");
        assert_ne!(all_text(&dir), before, "the file is as it was");
        assert!(!unsaved(&mut app));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_first_save_that_fails_says_so_and_the_edit_stays_unsaved() {
        let (mut app, dir) = started_app("failed_save");
        edit(&mut app);
        app.wait_for_commits().unwrap();
        let files: Vec<_> = std::fs::read_dir(&dir).unwrap().flatten().collect();
        let locked = |on: bool| {
            for file in &files {
                let mut may = file.metadata().unwrap().permissions();
                may.set_readonly(on);
                std::fs::set_permissions(file.path(), may).unwrap();
            }
        };
        locked(true);
        app.command("file.save").unwrap();
        go_until(&mut app, "answered", |app| {
            app.notice()
                .is_some_and(|n| n.starts_with("Saved") || n.contains("could not write"))
        });
        assert!(app.notice().unwrap().contains("could not write"));
        assert!(unsaved(&mut app));
        locked(false);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_save_is_not_replaced_by_the_stage_opened_after_it() {
        static COMPILED: std::sync::OnceLock<Arc<AtomicBool>> = std::sync::OnceLock::new();
        let (mut app, dir) = started_app_by("save_then_open", |layer| {
            let mut scene = NullScene::new();
            scene.keep_files(std::path::Path::new(layer).parent().unwrap())?;
            scene.compiles = Some(COMPILED.get_or_init(Default::default).clone());
            Ok(Box::new(scene))
        });
        let compiled = COMPILED.get().unwrap();
        let before = all_text(&dir);
        edit(&mut app);
        go_until(&mut app, "compiling", |app| app.scene.compiling());
        browse(&mut app);
        tap_file(&mut app, "row:next.usda");
        tap_file(&mut app, "answer:0");
        // The rig still compiles, for longer than any of it takes.
        for _ in 0..200 {
            app.frame(app.clock + 1.0 / 60.0, 1.0 / 60.0).unwrap();
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        assert!(file_says(&app, "doc=shot.usda"), "nothing is opened yet");
        compiled.store(true, Ordering::Relaxed);
        go_until(&mut app, "opened", |app| {
            app.opening.is_none() && file_says(app, "doc=next.usda job=none")
        });
        assert_ne!(all_text(&dir), before, "it was never saved");
        assert_eq!(app.notice(), Some("Opened next.usda"));
        let _ = std::fs::remove_dir_all(dir);
    }

    /// On a character they take several frames' time.
    #[test]
    fn what_an_opened_stage_shows_first_is_not_read_by_the_thread_that_draws() {
        type By = Arc<std::sync::OnceLock<std::thread::ThreadId>>;
        static GUIDES: std::sync::OnceLock<By> = std::sync::OnceLock::new();
        static POSES: std::sync::OnceLock<By> = std::sync::OnceLock::new();
        static AT: std::sync::OnceLock<Arc<std::sync::OnceLock<Option<f64>>>> =
            std::sync::OnceLock::new();
        let (mut app, dir) = started_app("read_first");
        app.opener = |_| {
            let mut scene = NullScene::new();
            scene.guides_built_by = GUIDES.get_or_init(Default::default).clone();
            scene.poses_read_by = POSES.get_or_init(Default::default).clone();
            scene.opened_at = AT.get_or_init(Default::default).clone();
            Ok(Box::new(scene))
        };
        browse(&mut app);
        tap_file(&mut app, "row:next.usda");
        go_until(&mut app, "opened", |app| {
            app.opening.is_none() && file_says(app, "doc=next.usda job=none")
        });
        app.frame(app.clock + 1.0 / 60.0, 1.0 / 60.0).unwrap();
        let at = AT.get().unwrap().get();
        assert_eq!(at, Some(&Some(app.session.time())), "it is all read again");
        for by in [&GUIDES, &POSES] {
            let by = by.get().unwrap().get();
            assert!(by.is_some(), "nobody asked for them");
            assert_ne!(by, Some(&std::thread::current().id()));
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_stage_does_not_go_with_edits_nobody_let_go_of() {
        let (mut app, dir) = started_app("late_edit");
        app.opener = |_| {
            std::thread::sleep(std::time::Duration::from_millis(100));
            Ok(Box::new(NullScene::new()))
        };
        browse(&mut app);
        tap_file(&mut app, "row:next.usda");
        go_until(&mut app, "opening", |app| app.opening.is_some());
        // No hand can make one now. Should anything else:
        edit(&mut app);
        go_until(&mut app, "answered", |app| {
            app.opening.is_none() && file_says(app, "job=none")
        });
        assert!(file_says(&app, "doc=shot.usda panel=open error=true"));
        assert!(unsaved(&mut app), "the edit is still there to save");
        // Now it is asked about, and goes when it is let go of.
        tap_file(&mut app, "row:next.usda");
        assert!(file_says(&app, "doc=shot.usda job=none"));
        tap_file(&mut app, "answer:1");
        go_until(&mut app, "opened", |app| {
            app.opening.is_none() && file_says(app, "doc=next.usda job=none panel=closed")
        });
        assert!(!unsaved(&mut app));
        let _ = std::fs::remove_dir_all(dir);
    }

    /// An edit is let go of and `opens` is opened, whose stage shares the
    /// edited layer when that is so of the files.
    fn discarded(name: &str, opens: &str) {
        type Shared = std::sync::Mutex<std::collections::HashMap<String, Arc<AtomicBool>>>;
        static SHARED: std::sync::OnceLock<Shared> = std::sync::OnceLock::new();
        let opener: Opener = |layer| {
            let dir = std::path::Path::new(layer).parent().unwrap();
            let key = dir.to_string_lossy().to_string();
            let mut scene = NullScene::new();
            scene.keep_files(dir)?;
            let shared = SHARED.get_or_init(Default::default);
            scene.shared = Some(shared.lock().unwrap().entry(key).or_default().clone());
            Ok(Box::new(scene))
        };
        let (mut app, dir) = started_app_by(name, opener);
        app.opener = opener;
        edit(&mut app);
        app.wait_for_commits().unwrap();
        assert!(unsaved(&mut app));
        browse(&mut app);
        tap_file(&mut app, &format!("row:{opens}"));
        // Its file cannot be read: the stage and the edit stay.
        let shot = dir.join("shot.usda");
        app.opener = |layer| {
            let opener = SHARED.get().unwrap().lock().unwrap();
            let dir = std::path::Path::new(layer).parent().unwrap();
            let mut scene = NullScene::new();
            scene.keep_files(dir)?;
            std::fs::remove_file(dir.join("shot.usda")).unwrap();
            scene.shared = Some(opener[&dir.to_string_lossy().to_string()].clone());
            Ok(Box::new(scene))
        };
        tap_file(&mut app, "answer:1");
        go_until(&mut app, "refused", |app| {
            app.opening.is_none() && file_says(app, "job=none error=true")
        });
        assert!(file_says(&app, "doc=shot.usda"));
        assert!(unsaved(&mut app));
        assert!(!shot.exists());
        std::fs::write(&shot, "#usda 1.0\n").unwrap();
        // It can: the edit is gone, and what is pressed meanwhile is not.
        app.opener = opener;
        tap_file(&mut app, &format!("row:{opens}"));
        tap_file(&mut app, "answer:1");
        app.lag = std::time::Duration::from_millis(100);
        go_until(&mut app, "read again", |app| {
            app.flight.as_ref().is_some_and(|f| f.replaces)
        });
        app.command("playback.play").unwrap();
        go_until(&mut app, "opened", |app| {
            !app.busy() && file_says(app, &format!("doc={opens} job=none panel=closed"))
        });
        assert!(!unsaved(&mut app), "the edit is still there");
        go_until(&mut app, "played", |app| app.session.playing);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn discard_on_the_file_already_open_drops_the_edits() {
        discarded("discard_same", "shot.usda");
    }

    #[test]
    fn discard_drops_the_edits_from_another_stage_that_shares_the_layer() {
        discarded("discard_other", "next.usda");
    }

    #[test]
    fn the_first_stage_that_does_not_open_leaves_the_name_of_the_one_on_show() {
        let (mut app, dir) = started_app("failed_open");
        app.opener = |layer| Err(Error::new(Status::Error, format!("{layer} is broken")));
        browse(&mut app);
        tap_file(&mut app, "row:next.usda");
        go_until(&mut app, "answered", |app| {
            app.opening.is_none() && file_says(app, "job=none")
        });
        assert!(file_says(&app, "doc=shot.usda panel=open error=true"));
        assert_ne!(app.notice(), Some("Opened next.usda"));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn the_first_save_as_keeps_what_was_written() {
        let (mut app, dir) = started_app("first_save_as");
        app.lag = std::time::Duration::from_millis(100);
        app.command("file.save_as").unwrap();
        go_until(&mut app, "listed", |app| {
            file_says(app, "panel=save_as listing=ready")
        });
        tap_file(&mut app, "name");
        app.text(&TextInput::Insert("mine.usda".into())).unwrap();
        tap_file(&mut app, "save");
        go_until(&mut app, "answered", |app| {
            file_says(app, "job=none") && !app.busy()
        });
        assert!(file_says(&app, "panel=closed"), "{:?}", app.notice());
        assert!(!app.busy());
        let kept = std::fs::read_dir(&dir).unwrap().flatten().any(|f| {
            f.file_name().to_string_lossy().contains("mine")
                && f.metadata().is_ok_and(|m| m.len() > 0)
        });
        assert!(kept);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn what_is_pressed_while_a_stage_loads_is_done_on_that_stage() {
        let (mut app, dir) = started_app("pressed");
        browse(&mut app);
        app.opener = |_| {
            std::thread::sleep(std::time::Duration::from_millis(100));
            Ok(Box::new(NullScene::new()))
        };
        tap_file(&mut app, "row:next.usda");
        go_until(&mut app, "opening", |app| app.opening.is_some());
        // One press on the panel that is still there, and a menu beside it.
        let free = (0..1280)
            .map(|x| ovrig_types::Vec2::new(x as f32, 300.0))
            .find(|at| !app.host.closers().iter().any(|x| x.panel.contains(*at)))
            .unwrap();
        open_menu(&mut app, free);
        assert!(!app.viewport.menu_open());
        assert_ne!(app.notice(), Some("Opened next.usda"));
        go_until(&mut app, "opened", |app| app.opening.is_none());
        assert_eq!(app.notice(), Some("Opened next.usda"));
        for _ in 0..3 {
            app.frame(app.clock + 1.0 / 60.0, 1.0 / 60.0).unwrap();
        }
        assert!(app.viewport.menu_open(), "the menu was lost");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn the_file_menu_saves_away_from_the_frame_and_not_as_an_undo_step() {
        let (mut app, dir) = file_app("save");
        until_file(&mut app, "storage=files doc=shot.usda");
        let edit = ovrig_core::Transaction {
            label: "Edit".into(),
            commands: Vec::new(),
        };
        app.scene.apply(&edit).unwrap();
        let (authored, steps) = (app.authored_here(), app.session.history.changes());
        app.command("file.save").unwrap();
        // The frame that asks for the save draws; the next ones show the
        // last picture while the scene is away.
        let mut away = false;
        for frame in frames_for(SETTLE) {
            app.frame(frame as f64, 0.0).unwrap();
            away = away || app.busy();
            if app.notice() == Some("Saved 1 layer") {
                break;
            }
            std::thread::yield_now();
        }
        assert!(away, "the scene left the thread that draws to save");
        assert_eq!(app.notice(), Some("Saved 1 layer"));
        assert!(app.scene.file_layers().iter().all(|l| !l.dirty));
        assert_eq!(app.authored_here(), authored, "a save is no edit");
        assert_eq!(app.session.history.changes(), steps, "nor an undo step");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_live_session_is_joined_and_left_away_from_the_frame() {
        let (mut app, dir) = file_app("live");
        until_file(&mut app, "storage=files doc=shot.usda");
        app.session.history.record("Before");
        let ask = |app: &mut App, request: StageRequest| {
            let ask = app.session.stage.ask(request);
            let mut reply = None;
            let mut away = false;
            for frame in frames_for(SETTLE) {
                app.frame(frame as f64, 0.0).unwrap();
                away = away || app.busy();
                reply = app.session.stage.reply(ask);
                if reply.is_some() {
                    break;
                }
                std::thread::yield_now();
            }
            assert!(away, "the scene left the thread that draws");
            reply
        };
        let join = StageRequest::JoinLive {
            layer_uri: "live://fake/s1/root.live".into(),
            create: true,
        };
        assert_eq!(ask(&mut app, join.clone()), Some(Ok(())));
        assert!(app.scene.live_joined());
        assert_eq!(
            app.session.history.undo_depth(),
            1,
            "a join keeps the steps"
        );
        let again = ask(&mut app, join);
        assert!(matches!(again, Some(Err(_))), "one session at a time");
        assert_eq!(ask(&mut app, StageRequest::LeaveLive), Some(Ok(())));
        assert!(!app.scene.live_joined());
        assert_eq!(
            app.session.history.undo_depth(),
            0,
            "the steps go with the session's layer, as the scene's do"
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Somebody else saves the file as soon as the stage has read it, long
    /// before the storage is up.
    #[test]
    fn a_file_saved_by_another_right_after_it_was_opened_is_asked_about() {
        const THEIRS: &str = "#usda 1.0\n# theirs, and longer than it was\n";
        let (mut app, dir) = started_app_by("just_opened", |layer| {
            let mut scene = NullScene::new();
            scene.keep_files(std::path::Path::new(layer).parent().unwrap())?;
            std::fs::write(layer, THEIRS).unwrap();
            Ok(Box::new(scene))
        });
        let theirs = |dir: &std::path::Path| {
            std::fs::read_to_string(dir.join("shot.usda")).unwrap() == THEIRS
        };
        edit(&mut app);
        app.wait_for_commits().unwrap();
        app.command("file.save").unwrap();
        go_until(&mut app, "asked", |app| {
            assert!(theirs(&dir), "it is written over");
            file_says(app, "question=changed")
        });
        let overwrite = app.target("file", "answer:0").unwrap();
        tap(&mut app, overwrite).unwrap();
        go_until(&mut app, "saved", |app| app.session.saves == 1);
        assert!(!theirs(&dir));
        // Its own save is not another's.
        edit(&mut app);
        app.wait_for_commits().unwrap();
        app.command("file.save").unwrap();
        go_until(&mut app, "saved again", |app| {
            assert!(!file_says(app, "question=changed"));
            app.session.saves == 2
        });
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn the_file_menu_opens_a_stage_in_place_of_the_one_on_show() {
        let (mut app, dir) = file_app("open");
        std::fs::write(dir.join("next.usda"), "#usda 1.0\n").unwrap();
        until_file(&mut app, "storage=files doc=shot.usda");
        app.session.history.record("Before");
        let authored = app.authored_here();
        app.command("file.open").unwrap();
        until_file(&mut app, "panel=open listing=ready row=next.usda:usd");
        // Under the panel a hotkey does nothing.
        let time = app.session.time();
        app.key(&KeyChord::plain("right")).unwrap();
        assert_eq!(app.session.time(), time);
        let row = app.target("file", "row:next.usda").unwrap();
        tap(&mut app, row).unwrap();
        until_file(&mut app, "doc=next.usda panel=closed job=none");
        assert_eq!(app.notice(), Some("Opened next.usda"));
        assert_eq!(app.session.workspace, "rig.rig");
        assert_eq!(
            app.session.history.changes(),
            0,
            "the new stage starts afresh"
        );
        assert_eq!(app.authored_here(), authored, "opening is no edit");
        assert!(app.viewport.frame_first_pose || app.clock > 0.0);
        // A stage that will not open leaves the one on show.
        app.opener = |layer| Err(Error::new(Status::Error, format!("{layer} is broken")));
        app.command("file.open").unwrap();
        until_file(&mut app, "panel=open listing=ready");
        let field = app.target("file", "address").unwrap();
        tap(&mut app, field).unwrap();
        assert!(app.wants_text());
        let path = dir.join("next.usda").to_string_lossy().to_string();
        app.text(&TextInput::Insert(path)).unwrap();
        app.text(&TextInput::Submit).unwrap();
        until_file(&mut app, "panel=open error=true job=none");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn escape_puts_the_file_panel_away_in_every_workspace() {
        let mut app = null_app("rig.rig");
        app.frame(0.0, 0.0).unwrap();
        app.command("file.save_as").unwrap();
        assert!(app.host.modal(&app.session));
        assert!(app.key(&KeyChord::plain("escape")).unwrap());
        assert!(!app.host.modal(&app.session));
        // Animate has the File wedge too, to save the animation, without
        // the opinion debugger's Opinions.
        let mut app = null_app("animate");
        app.frame(0.0, 0.0).unwrap();
        let wedges = app.host.menu(&app.session);
        let file = wedges
            .iter()
            .find(|i| i.id == "file")
            .expect("a File wedge");
        assert!(file.children.iter().any(|i| i.id == "file.save"));
        assert!(!file.children.iter().any(|i| i.id == "file.opinions"));
        app.command("file.save_as").unwrap();
        assert!(app.host.modal(&app.session));
        assert!(app.key(&KeyChord::plain("escape")).unwrap());
        assert!(!app.host.modal(&app.session));
    }

    #[test]
    fn opening_a_stage_needs_the_native_scene() {
        if cfg!(feature = "native-scene") {
            return;
        }
        let options = Options {
            layer: Some("shot.usda".into()),
            backend: Backend::Null,
            ..Options::default()
        };
        assert!(App::new(&options).is_err());
    }

    #[test]
    fn a_window_draws_before_its_stage_is_open() {
        let options = Options {
            layer: Some("shows/shot.usda".into()),
            backend: Backend::Null,
            workspace: "rig.rig".into(),
            ..Options::default()
        };
        let mut app = App::start_by(&options, |_| {
            std::thread::sleep(std::time::Duration::from_millis(100));
            Ok(Box::new(NullScene::new()))
        })
        .unwrap();
        let mut window = Image::default();
        app.frame(0.0, 0.0).unwrap();
        app.present(&mut window).unwrap();
        assert!(app.starting() && app.opening.is_some());
        assert_eq!(app.notice(), Some("Opening shot.usda\u{2026}"));
        assert!(app.scene.rigs().is_empty());
        // What is pressed meanwhile is for the stage.
        app.key(&KeyChord::plain("right")).unwrap();
        for frame in frames_for(SETTLE) {
            app.frame(1.0 + frame as f64 / 60.0, 1.0 / 60.0).unwrap();
            app.present(&mut window).unwrap();
            if !app.starting() {
                break;
            }
            std::thread::yield_now();
        }
        assert!(!app.starting());
        assert_eq!(app.scene.rigs().len(), 1);
        assert_eq!(app.session.workspace, "rig.rig");
        assert_eq!(app.notice(), None);

        // One that will not open ends the app, as it always has.
        let mut app = App::start_by(&options, |layer| {
            Err(Error::new(Status::Error, format!("{layer} is broken")))
        })
        .unwrap();
        let ended = frames_for(SETTLE).any(|_| {
            std::thread::yield_now();
            app.frame(0.0, 0.0).is_err()
        });
        assert!(ended);
    }

    #[test]
    fn a_focused_text_editor_takes_the_keys_and_a_tap_on_the_viewport_gives_them_back() {
        let mut app = null_app("rig.rig");
        let tx = app.scene.path_id("/Rig/Arm_L/hand_ctl.avars:tx").unwrap();
        app.scene
            .apply(&ovrig_core::Transaction {
                label: "Set tx".into(),
                commands: vec![ovrig_core::Command::SetValues {
                    attribute: tx,
                    time: f64::NAN,
                    values: vec![2.0],
                }],
            })
            .unwrap();
        app.session.history.record("Set tx");
        app.command("file.edit_text").unwrap();
        until_file(&mut app, "editor=open layer=shot.usda keys=editor");
        assert!(app.wants_keys() && app.wants_text());
        // A key that types is the shell's to send as text; J holds nothing.
        assert!(!app.key(&KeyChord::plain("j")).unwrap());
        assert!(!app.session.holds.step);
        let playing = app.session.playing;
        assert!(!app.key(&KeyChord::plain("space")).unwrap());
        assert_eq!(
            app.session.playing, playing,
            "no hotkey runs under the editor"
        );

        // Find the value, type over it and apply with Ctrl+Enter.
        app.key(&KeyChord::ctrl("f")).unwrap();
        app.text(&TextInput::Insert("= 2".into())).unwrap();
        app.text(&TextInput::Submit).unwrap();
        app.key(&KeyChord::plain("escape")).unwrap();
        app.text(&TextInput::Insert("= 42".into())).unwrap();
        let authored = app.authored_here();
        let steps = app.session.history.undo_depth();
        app.key(&KeyChord::ctrl("enter")).unwrap();
        until_file(
            &mut app,
            "editor=open unapplied=0 note=Applied:_1_spec_changed",
        );
        assert_eq!(app.scene.attribute_value(tx), Some(vec![42.0]));
        assert_eq!(app.session.history.undo_depth(), steps + 1);
        assert_eq!(
            app.authored_here(),
            authored,
            "the edit was made away from the thread that draws"
        );

        // Ctrl+Z here is the editor's: the stage keeps its value.
        app.key(&KeyChord::ctrl("z")).unwrap();
        app.wait_for_commits().unwrap();
        assert_eq!(app.scene.attribute_value(tx), Some(vec![42.0]));
        app.key(&KeyChord::ctrl("y")).unwrap();

        // A tap on the viewport takes the keyboard back; the panel stays,
        // and Ctrl+Z is the scene's undo, which the text then follows.
        let (width, height) = app.view_size();
        tap(
            &mut app,
            ovrig_types::Vec2::new(width as f32 - 200.0, height as f32 / 2.0),
        )
        .unwrap();
        assert!(!app.wants_keys());
        until_file(&mut app, "editor=open keys=none");
        app.key(&KeyChord::ctrl("z")).unwrap();
        app.wait_for_commits().unwrap();
        assert_eq!(app.scene.attribute_value(tx), Some(vec![2.0]));
        until_file(&mut app, "editor=open unapplied=0 note=");
        assert!(app.host.describe("file").unwrap().contains("keys=none"));

        // Every workspace has the File tool: the panel stays open in
        // Animate and on the way back.
        app.host.switch(&mut app.session, "animate").unwrap();
        app.frame(1.0, 0.0).unwrap();
        assert!(!app.wants_keys());
        let panel = ovrig_tools::file::text_editor::TextPanel::new().rect(app.viewport.view().rect);
        assert!(app.viewport.claims.contains(&panel));
        app.host.switch(&mut app.session, "rig.rig").unwrap();
        app.frame(1.1, 0.0).unwrap();
        assert!(app.viewport.claims.contains(&panel));
        assert!(app.host.describe("file").unwrap().contains("editor=open"));
    }

    #[test]
    fn no_menu_opens_over_the_file_browser() {
        let (mut app, dir) = file_app("menu_over");
        until_file(&mut app, "storage=files doc=shot.usda");
        app.command("file.open").unwrap();
        until_file(&mut app, "panel=open listing=ready");
        open_menu(&mut app, ovrig_types::Vec2::new(60.0, 60.0));
        assert!(!app.viewport.menu_open());
        open_menu(&mut app, ovrig_types::Vec2::new(640.0, 360.0));
        assert!(!app.viewport.menu_open());
        assert!(app.host.describe("file").unwrap().contains("panel=open"));
        app.key(&KeyChord::plain("escape")).unwrap();
        until_file(&mut app, "panel=closed");
        open_menu(&mut app, ovrig_types::Vec2::new(60.0, 360.0));
        assert!(
            app.viewport.menu_open(),
            "with the panel away the menu opens"
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn input_while_a_stage_loads_waits_for_the_stage() {
        let (mut app, dir) = file_app("held_open");
        std::fs::write(dir.join("next.usda"), "#usda 1.0\n").unwrap();
        until_file(&mut app, "storage=files doc=shot.usda");
        app.opener = |_| {
            std::thread::sleep(std::time::Duration::from_millis(300));
            Ok(Box::new(NullScene::new()))
        };
        app.command("file.open").unwrap();
        until_file(&mut app, "panel=open listing=ready row=next.usda:usd");
        let row = app.target("file", "row:next.usda").unwrap();
        tap(&mut app, row).unwrap();
        let mut frame = 0;
        while app.opening.is_none() {
            frame += 1;
            assert!(frame < 20_000, "the stage never began to load");
            app.frame(frame as f64 / 60.0, 1.0 / 60.0).unwrap();
        }
        // The stage on show is about to go: an edit to it would be lost.
        assert!(app.key(&KeyChord::plain("space")).unwrap());
        app.command("playback.play").unwrap();
        assert!(!app.session.playing, "held, not played");
        assert_eq!(app.held.len(), 2);
        until_file(&mut app, "doc=next.usda panel=closed job=none");
        app.frame(app.clock + 1.0 / 60.0, 1.0 / 60.0).unwrap();
        assert!(app.held.is_empty());
        // The key was for the panel that was up; the command is the stage's.
        assert!(app.session.playing, "and then done, once");
        app.command("playback.play").unwrap();

        // A stage that fails to load leaves the one on show, and what was
        // done to it meanwhile is done then.
        app.opener = |layer| {
            std::thread::sleep(std::time::Duration::from_millis(300));
            Err(Error::new(Status::Error, format!("{layer} is broken")))
        };
        app.command("file.open").unwrap();
        until_file(&mut app, "panel=open listing=ready row=next.usda:usd");
        let row = app.target("file", "row:next.usda").unwrap();
        tap(&mut app, row).unwrap();
        while app.opening.is_none() {
            frame += 1;
            assert!(frame < 40_000, "the stage never began to load");
            app.frame(frame as f64 / 60.0, 1.0 / 60.0).unwrap();
        }
        app.key(&KeyChord::plain("escape")).unwrap();
        assert_eq!(app.held.len(), 1);
        assert!(app.host.describe("file").unwrap().contains("panel=open"));
        until_file(&mut app, "panel=closed job=none doc=next.usda");
        assert!(app.held.is_empty(), "played once the load had failed");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_refused_undo_or_redo_is_told_and_can_be_asked_for_again() {
        let locked = Arc::new(AtomicBool::new(false));
        let mut scene = ovrig_scene::NullScene::new();
        scene.locked = Some(locked.clone());
        let mut app = app_painting_in(scene);
        let depths = |app: &App| {
            let history = &app.session.history;
            (history.undo_depth(), history.redo_depth())
        };
        let (steps, _) = depths(&app);
        assert!(steps > 0);
        let refused = |app: &mut App, ask: fn(&mut ovrig_core::Session)| {
            let was = depths(app);
            locked.store(true, Ordering::Relaxed);
            app.notice = None;
            ask(&mut app.session);
            app.wait_for_commits().unwrap();
            let said = app.notice().unwrap_or_default().to_string();
            assert!(said.contains("does not take Body.points"), "{said}");
            assert_eq!(depths(app), was, "the step is still the next");
            locked.store(false, Ordering::Relaxed);
            ask(&mut app.session);
            app.wait_for_commits().unwrap();
        };
        refused(&mut app, ovrig_core::Session::undo);
        assert_eq!(depths(&app), (steps - 1, 1));
        refused(&mut app, ovrig_core::Session::redo);
        assert_eq!(depths(&app), (steps, 0));
    }

    #[test]
    fn the_apps_notice_goes_under_a_tools_and_does_not_say_it_twice() {
        let mut app = null_app("rig.rig");
        let theirs = ovrig_types::Rect::from_xywh(400.0, 60.0, 300.0, 80.0);
        let boxes = |app: &mut App| {
            app.viewport.editor_overlay = Default::default();
            app.draw_notice();
            let prims = &app.viewport.editor_overlay.prims;
            prims.iter().map(|p| p.bounds).collect::<Vec<_>>()
        };
        app.note("the layer is locked");
        app.session.notice = Some((theirs, "too little to sculpt".into()));
        let drawn = boxes(&mut app);
        assert!(!drawn.is_empty());
        assert!(drawn.iter().all(|b| b[1] >= theirs.max.y), "{drawn:?}");
        app.session.notice = Some((theirs, "The layer is locked".into()));
        for said in ["The layer is locked", "Rename it: The layer is locked"] {
            app.note(said);
            assert!(boxes(&mut app).is_empty() && app.notice().is_none());
        }
    }

    #[test]
    fn a_notice_box_is_as_wide_as_its_text_and_long_text_is_cut_to_fit() {
        let mut app = null_app("animate");
        let boxed = |app: &mut App, text: &str| {
            app.say(text);
            app.viewport.editor_overlay.clear();
            app.draw_notice();
            let prims = &app.viewport.editor_overlay.prims;
            let rect = prims[prims.len() - 2].bounds;
            let label = prims[prims.len() - 1].bounds;
            (rect, label)
        };
        let (rect, label) = boxed(&mut app, "Opened ArmShotAnim.usda");
        assert!(label[0] >= rect[0] + 12.0 - 0.01);
        assert!(label[0] + label[2] <= rect[0] + rect[2] - 12.0 + 0.01);
        let long = "A very long note about a file. ".repeat(12);
        let (rect, label) = boxed(&mut app, &long);
        let pane = app.viewport.view().rect;
        assert!(
            rect[0] >= pane.min.x + 16.0 - 0.01 && rect[0] + rect[2] <= pane.max.x - 16.0 + 0.01
        );
        assert!(label[0] >= rect[0] + 12.0 - 0.01);
        assert!(label[0] + label[2] <= rect[0] + rect[2] - 12.0 + 0.01);
    }
}
