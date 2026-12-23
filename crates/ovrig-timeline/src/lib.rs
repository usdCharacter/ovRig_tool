//! The timeline, the one pane beside the viewport.
//!
//! The timeline scrubs and plays the session's time and shows lanes under
//! the ruler: keys for the selection, the frame cache strip, animation
//! layers and, when docked, the graph editor. Along its bottom runs the
//! range bar, read like Maya's range slider: the scene's range at the outer
//! ends, the playback range between two handles that a pen, a finger or the
//! mouse drags, and a drag in the middle slides the playback range whole.
//! The bar runs between the two frames written at its ends, so a handle at
//! the scene's first or last frame is beside its number and not under it.
//! A tap on the scene's first or last frame, at the bar's ends, types a new
//! one: Enter, or a tap away, authors the stage's range; Escape leaves it.
//! Text that is no frame, or a last frame that is not after the first, is
//! refused with the reason. Escape during a drag puts back what it moved.
//!
//! Frames are selected and keys moved as on the usdview timeline it
//! replaces. Shift and a drag select a span of frames, drawn as a band, and
//! a plain press clears it. A middle drag that starts in a span with keys
//! moves those keys, one that starts on a key mark moves that key, and any
//! other scrubs; Shift held at the press copies. Keys land on whole frames
//! and the playhead stays. The timeline only works out the move
//! ([`Timeline::take_key_move`]); its owner authors it.
//! It draws with the same overlay primitives as the viewport, into its own
//! draw list.
//!
//! Replaces: timelineModel, timelineUI, timelineKeysModel, timelineKeysUI,
//! cacheStripModel, cacheStripPanel, cacheStripUI, cacheTimelineOverlay,
//! playbackDriver.

use ovrig_core::{Command, Session, Transaction};
use ovrig_input::{Gesture, TextInput};
use ovrig_overlay::{theme, DrawList, TextField, TextOutcome};
use ovrig_types::{FrameState, Rect, Rgba, Vec2};

/// A lane under the ruler.
#[derive(Clone, Debug, PartialEq)]
pub enum Lane {
    /// Key ticks for the selection.
    Keys(Vec<f64>),
    /// Evaluation cache state per frame of the scene's range, first frame
    /// first.
    CacheStrip(Vec<FrameState>),
    /// One animation layer's keys, with its name and weight.
    AnimLayer {
        /// Layer name.
        name: String,
        /// 0..1.
        weight: f32,
        /// Key times.
        keys: Vec<f64>,
    },
    /// The graph editor docked as a lane (curves drawn by the tool).
    GraphEditor,
}

/// What a drag on the timeline is doing.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Drag {
    Scrub,
    RangeStart,
    RangeEnd,
    /// Slides the playback range; the offset from its start, in frames.
    RangeSlide(f64),
    /// Selects the frames from the anchor to the pointer.
    Select(f64),
    /// Moves or copies keys; what and where is in the timeline's `keys`.
    Keys,
}

/// Keys to move or copy in time, as a finished middle drag asks.
#[derive(Clone, Debug, PartialEq)]
pub struct KeyMove {
    /// The frames whose keys go.
    pub frames: Vec<f64>,
    /// How many frames they go by.
    pub delta: f64,
    /// Leaves the keys and makes copies.
    pub copy: bool,
    /// The keys are those of the selected span, which follows them.
    pub ranged: bool,
}

#[derive(Clone, Debug, PartialEq)]
struct KeyDrag {
    source: f64,
    target: f64,
    frames: Vec<f64>,
    copy: bool,
    ranged: bool,
}

/// An end of the scene's frame range.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RangeEnd {
    /// The first frame, the stage's startTimeCode.
    Start,
    /// The last frame, the stage's endTimeCode.
    End,
}

/// An end of the scene's range being typed.
#[derive(Clone, Debug, PartialEq)]
struct RangeEdit {
    end: RangeEnd,
    field: TextField,
}

/// What a drag on the timeline can change by itself: the time, the
/// playback range and the selected span.
type Before = (f64, (f64, f64), Option<(f64, f64)>);

/// Measures the frame rate playback actually reaches.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Meter {
    last: Option<(f64, f64)>,
    interval: Option<f64>,
}

/// The timeline pane.
#[derive(Clone, Debug)]
pub struct Timeline {
    /// Pane rectangle in window pixels.
    pub rect: Rect,
    /// Lanes, top to bottom.
    pub lanes: Vec<Lane>,
    drag: Option<Drag>,
    /// The time, the playback range and the selected span as a drag found
    /// them, for Escape.
    before: Option<Before>,
    meter: Meter,
    /// The selected span of frames, both ends in it.
    span: Option<(f64, f64)>,
    keys: Option<KeyDrag>,
    moved: Option<KeyMove>,
    edit: Option<RangeEdit>,
}

/// Height of the ruler, pixels.
pub const RULER: f32 = 22.0;
/// Height of a lane, pixels.
pub const LANE: f32 = 16.0;
/// Height of the range bar, pixels.
pub const RANGE_BAR: f32 = 16.0;
/// How near a range handle a drag must start, pixels.
const HANDLE_REACH: f32 = 10.0;
/// Least spacing of ruler labels, pixels.
const LABEL_SPACING: f32 = 44.0;

/// Key tick colour: red, as in Maya and the usdview time slider.
pub const KEY: Rgba = Rgba::new(0.93, 0.33, 0.31, 1.0);
/// The dark edge around a key, which keeps it apart from the playhead.
pub const KEY_OUTLINE: Rgba = Rgba::new(0.08, 0.08, 0.08, 1.0);
/// A key in the selected span.
pub const KEY_SELECTED: Rgba = Rgba::new(1.0, 0.902, 0.471, 1.0);
/// A key that is being moved away, where it still is.
pub const KEY_GHOST: Rgba = Rgba::new(0.886, 0.188, 0.188, 0.353);
/// Where a dragged key would land.
pub const KEY_DRAGGED: Rgba = Rgba::new(1.0, 0.769, 0.251, 1.0);
/// The band over the selected span.
pub const BAND: Rgba = Rgba::new(1.0, 0.769, 0.251, 0.275);
/// The nearest and farthest a press may be from a key mark to take it: half
/// a frame's width between them.
const KEY_HIT: (f32, f32) = (4.0, 10.0);
/// Half the width of a key's diamond. Wider than the playhead, so a key
/// under it (where a key just set always is) still shows on both sides.
pub const KEY_REACH: f32 = 5.0;
/// The plate an end of the scene's range is written on.
const PLATE: Rgba = Rgba::new(0.13, 0.135, 0.15, 1.0);
/// Room between a plate and a playback handle at the scene's end, pixels.
const GRIP_GAP: f32 = 6.0;
/// Space kept clear at each end of the frame axis, so a key on the first
/// or the last frame is drawn whole instead of half off the pane.
pub const EDGE: f32 = 12.0;

/// The cache strip's colour for a frame state: cached green, evaluating
/// blue, stale red, not evaluated dark grey.
pub fn cache_colour(state: FrameState) -> Rgba {
    match state {
        FrameState::Cached => Rgba::new(0.3, 0.69, 0.31, 0.95),
        FrameState::Pending => Rgba::new(0.26, 0.65, 0.96, 0.95),
        FrameState::Stale => Rgba::new(0.94, 0.33, 0.31, 0.95),
        FrameState::Empty => Rgba::new(0.38, 0.38, 0.38, 0.95),
    }
}

/// A ruler step that keeps labels at least `min_pixels` apart.
pub fn ruler_step(frames: f64, width: f32, min_pixels: f32) -> f64 {
    let per_frame = width as f64 / frames.max(1.0);
    let mut magnitude = 1.0;
    loop {
        for step in [1.0, 2.0, 5.0] {
            if step * magnitude * per_frame >= min_pixels as f64 {
                return step * magnitude;
            }
        }
        magnitude *= 10.0;
        if magnitude > 1e9 {
            return magnitude;
        }
    }
}

impl Timeline {
    /// A timeline in `rect` with no lanes.
    pub fn new(rect: Rect) -> Timeline {
        Timeline {
            rect,
            lanes: Vec::new(),
            drag: None,
            before: None,
            meter: Meter::default(),
            span: None,
            keys: None,
            moved: None,
            edit: None,
        }
    }

    /// Frame under an x position.
    pub fn frame_at(&self, session: &Session, x: f32) -> f64 {
        let range = session.range;
        let (left, width) = self.axis();
        let t = ((x - left) / width).clamp(0.0, 1.0) as f64;
        (range.start + t * (range.end - range.start)).round()
    }

    /// X position of a frame.
    pub fn x_at(&self, session: &Session, frame: f64) -> f32 {
        let range = session.range;
        let span = (range.end - range.start).max(1.0);
        let (left, width) = self.axis();
        left + ((frame - range.start) / span) as f32 * width
    }

    /// The frame axis: where the first frame sits, and the width to the
    /// last. It is inset from the pane by [`EDGE`] at both ends.
    fn axis(&self) -> (f32, f32) {
        let width = (self.rect.width() - 2.0 * EDGE).max(1.0);
        (self.rect.min.x + EDGE, width)
    }

    /// The range bar along the bottom.
    pub fn range_bar(&self) -> Rect {
        Rect {
            min: Vec2::new(self.rect.min.x, self.rect.max.y - RANGE_BAR),
            max: self.rect.max,
        }
    }

    /// Where an end of the scene's range is written on the range bar, which
    /// a tap opens to type into.
    pub fn range_label(&self, session: &Session, end: RangeEnd) -> Rect {
        let bar = self.range_bar();
        let text = match (&self.edit, end) {
            (Some(edit), _) if edit.end == end => edit.field.text().to_string(),
            (_, RangeEnd::Start) => frame_text(session.range.start),
            (_, RangeEnd::End) => frame_text(session.range.end),
        };
        let width = plate_width(&text);
        let x = match end {
            RangeEnd::Start => bar.min.x,
            RangeEnd::End => bar.max.x - width,
        };
        Rect::from_xywh(x, bar.min.y, width, bar.height())
    }

    /// The range bar's own frame axis: the first frame just inside the plate
    /// at its left, and the width to the last just inside the one at its
    /// right. What is being typed into a plate does not move it.
    fn bar_axis(&self, session: &Session) -> (f32, f32) {
        let bar = self.range_bar();
        let left = bar.min.x + plate_width(&frame_text(session.range.start)) + GRIP_GAP;
        let right = bar.max.x - plate_width(&frame_text(session.range.end)) - GRIP_GAP;
        (left, (right - left).max(1.0))
    }

    /// X position of a frame on the range bar.
    pub fn bar_x(&self, session: &Session, frame: f64) -> f32 {
        let range = session.range;
        let (left, width) = self.bar_axis(session);
        left + ((frame - range.start) / (range.end - range.start).max(1.0)) as f32 * width
    }

    /// Frame under an x position on the range bar.
    fn bar_frame(&self, session: &Session, x: f32) -> f64 {
        let range = session.range;
        let (left, width) = self.bar_axis(session);
        let t = ((x - left) / width).clamp(0.0, 1.0) as f64;
        (range.start + t * (range.end - range.start)).round()
    }

    /// Whether an end of the scene's range is being typed: the timeline
    /// then takes the keyboard's text ([`Timeline::text`]).
    pub fn editing_range(&self) -> bool {
        self.edit.is_some()
    }

    /// Opens an end of the scene's range to type a frame into.
    pub fn edit_range(&mut self, session: &Session, end: RangeEnd) {
        let frame = match end {
            RangeEnd::Start => session.range.start,
            RangeEnd::End => session.range.end,
        };
        self.edit = Some(RangeEdit {
            end,
            field: TextField::new("", &frame_text(frame)),
        });
    }

    /// Feeds a text edit to the end of the range being typed. Returns
    /// whether it took it. Enter authors the range through the session's
    /// outbox, as one undo step; Escape leaves it as it was.
    pub fn text(&mut self, input: &TextInput, session: &mut Session) -> bool {
        let Some(edit) = self.edit.as_mut() else {
            return false;
        };
        match edit.field.apply(input) {
            TextOutcome::Editing => {}
            TextOutcome::Submitted(_) => {
                // What makes no range stays, to be put right: with the field
                // gone, the next keys would be hotkeys.
                let kept = self.edit.clone();
                if !self.submit_range(session) {
                    self.edit = kept;
                }
            }
            TextOutcome::Cancelled => self.edit = None,
        }
        true
    }

    /// Takes what is typed in an end of the range, as a tap elsewhere does.
    pub fn leave_range(&mut self, session: &mut Session) {
        self.submit_range(session);
    }

    /// Authors what was typed into an end of the range, and closes it. What
    /// makes no range leaves the old one, and says why; returns false for it.
    fn submit_range(&mut self, session: &mut Session) -> bool {
        let Some(edit) = self.edit.take() else {
            return true;
        };
        let range = session.range;
        let text = edit.field.text().trim();
        let shown = match edit.end {
            RangeEnd::Start => range.start,
            RangeEnd::End => range.end,
        };
        if text == frame_text(shown) {
            return true;
        }
        let refused = |why: String| Some(format!("Frame range not changed: {why}"));
        let frame = match text.parse::<f64>() {
            Ok(frame) if frame.is_finite() => frame,
            _ if text.is_empty() => {
                session.said = refused("no frame was typed".into());
                return false;
            }
            _ => {
                session.said = refused(format!("\"{text}\" is not a frame"));
                return false;
            }
        };
        let (start, end) = match edit.end {
            RangeEnd::Start => (frame, range.end),
            RangeEnd::End => (range.start, frame),
        };
        if start >= end {
            session.said = refused(match edit.end {
                RangeEnd::Start => format!(
                    "the first frame has to come before the last, {}",
                    frame_text(end)
                ),
                RangeEnd::End => format!(
                    "the last frame has to come after the first, {}",
                    frame_text(start)
                ),
            });
            return false;
        }
        if (start, end) == (range.start, range.end) {
            return true;
        }
        session.commit(
            Transaction {
                label: "Frame range".into(),
                commands: vec![Command::SetTimeRange { start, end }],
            },
            false,
        );
        true
    }

    /// The frame rate playback reached, measured over the last frames.
    pub fn measured_fps(&self) -> Option<f64> {
        self.meter.interval.filter(|i| *i > 0.0).map(|i| 1.0 / i)
    }

    /// Notes the time once per drawn frame, to measure playback.
    pub fn observe(&mut self, now: f64, session: &Session) {
        if !session.playing {
            self.meter = Meter::default();
            return;
        }
        let time = session.time();
        match self.meter.last {
            Some((_, last_time)) if last_time == time => {}
            Some((last_now, last_time)) => {
                let frames = (time - last_time).abs().max(1.0);
                let interval = (now - last_now) / frames;
                // Smoothed like the old usdview HUD's four-frame average.
                self.meter.interval = Some(match self.meter.interval {
                    Some(prev) => prev + (interval - prev) * 0.25,
                    None => interval,
                });
                self.meter.last = Some((now, time));
            }
            None => self.meter.last = Some((now, time)),
        }
    }

    /// The selected span of frames, both ends in it.
    pub fn span(&self) -> Option<(f64, f64)> {
        self.span
    }

    /// The key lane's frames.
    fn key_frames(&self) -> &[f64] {
        self.lanes
            .iter()
            .find_map(|lane| match lane {
                Lane::Keys(keys) => Some(keys.as_slice()),
                _ => None,
            })
            .unwrap_or(&[])
    }

    /// The keyed frames in the selected span.
    pub fn selected_frames(&self) -> Vec<f64> {
        let Some((low, high)) = self.span else {
            return Vec::new();
        };
        self.key_frames()
            .iter()
            .copied()
            .filter(|f| (low..=high).contains(f))
            .collect()
    }

    /// The move a finished middle drag asked for, once.
    pub fn take_key_move(&mut self) -> Option<KeyMove> {
        self.moved.take()
    }

    /// Moves the selected span with keys that were moved or copied.
    pub fn shift_span(&mut self, delta: f64) {
        if let Some((low, high)) = self.span {
            self.span = Some((low + delta, high + delta));
        }
    }

    /// What a middle press at `p` takes hold of: the span's keys when it
    /// lands in a span that has some, else the key mark under it.
    fn grab_keys(&self, session: &Session, p: Vec2, copy: bool) -> Option<KeyDrag> {
        let pressed = self.frame_at(session, p.x);
        let selected = self.selected_frames();
        if let (Some((low, high)), false) = (self.span, selected.is_empty()) {
            if (low..=high).contains(&pressed) {
                return Some(KeyDrag {
                    source: pressed,
                    target: pressed,
                    frames: selected,
                    copy,
                    ranged: true,
                });
            }
        }
        let slot =
            self.x_at(session, session.range.start + 1.0) - self.x_at(session, session.range.start);
        let reach = (slot * 0.5).clamp(KEY_HIT.0, KEY_HIT.1);
        let mut nearest: Option<(f32, f64)> = None;
        for frame in self.key_frames() {
            let away = (self.x_at(session, *frame) - p.x).abs();
            if away <= reach && !nearest.is_some_and(|(best, _)| away >= best) {
                nearest = Some((away, *frame));
            }
        }
        nearest.map(|(_, frame)| KeyDrag {
            source: frame,
            target: frame,
            frames: vec![frame],
            copy,
            ranged: false,
        })
    }

    /// One line for `--script`: the span, its keys and a key drag.
    pub fn describe(&self) -> String {
        let span = self
            .span
            .map_or("none".to_string(), |(low, high)| format!("{low}..{high}"));
        let drag = self.keys.as_ref().map_or("none".to_string(), |k| {
            format!(
                "{}{:+}",
                if k.copy { "copy" } else { "move" },
                k.target - k.source
            )
        });
        format!(
            "span={span} selected={} drag={drag}",
            self.selected_frames().len()
        )
    }

    /// Whether a press at `p` takes a handle of the playback range.
    pub fn over_handle(&self, session: &Session, p: Vec2) -> bool {
        matches!(self.grab(session, p), Drag::RangeStart | Drag::RangeEnd)
    }

    fn grab(&self, session: &Session, p: Vec2) -> Drag {
        if !self.range_bar().contains(p) {
            return Drag::Scrub;
        }
        let (start, end) = session.play_range();
        let (xs, xe) = (self.bar_x(session, start), self.bar_x(session, end));
        let (ds, de) = ((p.x - xs).abs(), (p.x - xe).abs());
        if ds <= HANDLE_REACH || de <= HANDLE_REACH {
            if ds < de || (ds == de && p.x < xs) {
                Drag::RangeStart
            } else {
                Drag::RangeEnd
            }
        } else if p.x > xs && p.x < xe {
            Drag::RangeSlide(self.bar_frame(session, p.x) - start)
        } else {
            Drag::Scrub
        }
    }

    fn apply_drag(&self, drag: Drag, session: &mut Session, x: f32) {
        let frame = self.bar_frame(session, x);
        let (start, end) = session.play_range();
        match drag {
            Drag::Scrub => session.set_time(self.frame_at(session, x)),
            Drag::Select(_) | Drag::Keys => {}
            Drag::RangeStart => session.set_play_range(frame.min(end), end),
            Drag::RangeEnd => session.set_play_range(start, frame.max(start)),
            Drag::RangeSlide(offset) => {
                let length = end - start;
                let range = session.range;
                let first =
                    (frame - offset).clamp(range.start, (range.end - length).max(range.start));
                session.set_play_range(first, first + length);
            }
        }
    }

    /// Handles a gesture; returns true when the timeline consumed it.
    /// Dragging the ruler or lanes scrubs, a tap jumps; on the range bar a
    /// drag moves a playback-range handle or slides the range.
    pub fn handle(&mut self, gesture: &Gesture, session: &mut Session) -> bool {
        // A press anywhere but the range being typed takes what was typed.
        if let Some(edit) = &self.edit {
            let at = match gesture {
                Gesture::Tap { position, .. } => Some(*position),
                Gesture::DragBegin { point, .. } => Some(point.position),
                _ => None,
            };
            if at.is_some_and(|p| !self.range_label(session, edit.end).contains(p)) {
                self.submit_range(session);
            }
        }
        match gesture {
            Gesture::Tap {
                position,
                modifiers,
                ..
            } if self.rect.contains(*position) => {
                if self.range_bar().contains(*position) {
                    for end in [RangeEnd::Start, RangeEnd::End] {
                        if self.range_label(session, end).contains(*position) {
                            if self.edit.as_ref().map(|e| e.end) != Some(end) {
                                self.edit_range(session, end);
                            }
                            break;
                        }
                    }
                } else {
                    let frame = self.frame_at(session, position.x);
                    if modifiers.shift {
                        // One frame selected; the playhead stays.
                        self.span = Some((frame, frame));
                    } else {
                        self.span = None;
                        session.set_time(frame);
                    }
                }
                true
            }
            Gesture::DragBegin {
                point,
                modifiers,
                buttons,
                ..
            } if self.rect.contains(point.position) => {
                self.before = Some((session.time(), session.play_range(), self.span));
                let mut drag = self.grab(session, point.position);
                if drag == Drag::Scrub && !self.range_bar().contains(point.position) {
                    let frame = self.frame_at(session, point.position.x);
                    if buttons.tertiary {
                        // Keys under a middle press go with it; with none
                        // there it scrubs, and the span is kept.
                        self.keys = self.grab_keys(session, point.position, modifiers.shift);
                        if self.keys.is_some() {
                            drag = Drag::Keys;
                        }
                    } else if modifiers.shift {
                        self.span = Some((frame, frame));
                        drag = Drag::Select(frame);
                    } else {
                        self.span = None;
                    }
                }
                if drag == Drag::Scrub {
                    session.playing = false;
                    self.apply_drag(drag, session, point.position.x);
                }
                self.drag = Some(drag);
                true
            }
            Gesture::Drag { point, .. } => match self.drag {
                Some(drag) => {
                    self.track(drag, session, point.position.x);
                    true
                }
                None => false,
            },
            Gesture::DragEnd { point, .. } => match self.drag.take() {
                Some(drag) => {
                    self.before = None;
                    self.track(drag, session, point.position.x);
                    if let Some(keys) = self.keys.take() {
                        let delta = keys.target - keys.source;
                        if delta != 0.0 {
                            self.moved = Some(KeyMove {
                                frames: keys.frames,
                                delta,
                                copy: keys.copy,
                                ranged: keys.ranged,
                            });
                        }
                    }
                    true
                }
                None => false,
            },
            Gesture::Cancel => {
                self.keys = None;
                let Some(drag) = self.drag.take() else {
                    return false;
                };
                if let Some((time, (start, end), span)) = self.before.take() {
                    match drag {
                        Drag::Scrub => session.set_time(time),
                        Drag::RangeStart | Drag::RangeEnd | Drag::RangeSlide(_) => {
                            session.set_play_range(start, end);
                        }
                        Drag::Select(_) | Drag::Keys => {}
                    }
                    self.span = span;
                }
                true
            }
            _ => false,
        }
    }

    fn track(&mut self, drag: Drag, session: &mut Session, x: f32) {
        let frame = self.frame_at(session, x);
        match drag {
            Drag::Select(anchor) => self.span = Some((anchor.min(frame), anchor.max(frame))),
            Drag::Keys => {
                if let Some(keys) = self.keys.as_mut() {
                    keys.target = frame;
                }
            }
            _ => self.apply_drag(drag, session, x),
        }
    }

    /// Draws the ruler, lanes, range bar and playhead.
    pub fn draw(&self, session: &Session, list: &mut DrawList) {
        list.rect(self.rect, 0.0, theme::PANEL, theme::LINE, 0);
        let range = session.range;
        let (play_start, play_end) = session.play_range();
        let lanes_bottom = self.rect.max.y - RANGE_BAR;

        // Frames outside the playback range are shaded.
        let shade = Rgba::new(0.0, 0.0, 0.0, 0.25);
        let xs = self.x_at(session, play_start);
        let xe = self.x_at(session, play_end);
        if xs > self.rect.min.x {
            let r = Rect {
                min: self.rect.min,
                max: Vec2::new(xs, lanes_bottom),
            };
            list.rect(r, 0.0, shade, theme::NONE, 1);
        }
        if xe < self.rect.max.x {
            let r = Rect {
                min: Vec2::new(xe, self.rect.min.y),
                max: Vec2::new(self.rect.max.x, lanes_bottom),
            };
            list.rect(r, 0.0, shade, theme::NONE, 1);
        }

        // Ruler. While playing, the measured rate sits at the right end and
        // labels under it are left out.
        let readout = match (session.playing, self.measured_fps()) {
            (true, Some(fps)) => Some(format!("{fps:.1} / {:.0} fps", range.fps)),
            _ => None,
        };
        let readout_x =
            self.rect.max.x - 6.0 * readout.as_ref().map_or(0, |r| r.len()) as f32 - 6.0;
        let step = ruler_step(range.end - range.start, self.rect.width(), LABEL_SPACING);
        let mut frame = (range.start / step).ceil() * step;
        while frame <= range.end {
            let x = self.x_at(session, frame);
            let tick = [
                Vec2::new(x, self.rect.min.y),
                Vec2::new(x, self.rect.min.y + 6.0),
            ];
            list.polyline(&tick, 1.0, theme::LINE, 1);
            let label = format!("{frame}");
            if readout.is_none() || x + 6.0 * label.len() as f32 + 8.0 < readout_x {
                list.text(
                    Vec2::new(x + 2.0, self.rect.min.y + 6.0),
                    10.0,
                    theme::TEXT,
                    &label,
                    1,
                );
            }
            frame += step;
        }
        if let Some(readout) = readout {
            let at = Vec2::new(readout_x, self.rect.min.y + 6.0);
            list.text(at, 10.0, theme::ACTIVE, &readout, 3);
        }

        // The selected span: a band half a frame wider than its ends, which
        // follows keys of its own while they are dragged.
        let dragged = self.keys.as_ref().filter(|k| k.target != k.source);
        if let Some((low, high)) = self.span {
            let shift = dragged
                .filter(|k| k.ranged)
                .map_or(0.0, |k| k.target - k.source);
            let (low, high) = (
                (low + shift).max(range.start),
                (high + shift).min(range.end),
            );
            if low <= high {
                let band = Rect {
                    min: Vec2::new(self.x_at(session, low - 0.5), self.rect.min.y),
                    max: Vec2::new(self.x_at(session, high + 0.5), lanes_bottom),
                };
                list.rect(band, 0.0, BAND, theme::NONE, 2);
            }
        }

        // Lanes.
        let mut y = self.rect.min.y + RULER;
        for lane in &self.lanes {
            if y + LANE > lanes_bottom {
                break;
            }
            match lane {
                Lane::Keys(keys) | Lane::AnimLayer { keys, .. } => {
                    let own = matches!(lane, Lane::Keys(_));
                    let mid = y + LANE * 0.5;
                    let reach = KEY_REACH.min(LANE * 0.5 - 1.0);
                    // A diamond, above the playhead: the key under the
                    // playhead is the one just set.
                    let mut mark = |frame: f64, colour: Rgba| {
                        let x = self.x_at(session, frame);
                        let diamond = [
                            Vec2::new(x, mid - reach),
                            Vec2::new(x + reach, mid),
                            Vec2::new(x, mid + reach),
                            Vec2::new(x - reach, mid),
                        ];
                        list.polygon(&diamond, colour, KEY_OUTLINE, 4);
                    };
                    let going = dragged.filter(|_| own);
                    for key in keys {
                        let leaving = going.is_some_and(|k| !k.copy && k.frames.contains(key));
                        let selected = self
                            .span
                            .is_some_and(|(low, high)| (low..=high).contains(key));
                        let colour = if !own {
                            theme::TEXT
                        } else if leaving {
                            KEY_GHOST
                        } else if selected {
                            KEY_SELECTED
                        } else {
                            KEY
                        };
                        mark(*key, colour);
                    }
                    // Where the dragged keys would land.
                    if let Some(k) = going {
                        let delta = k.target - k.source;
                        for frame in &k.frames {
                            let at = frame + delta;
                            if (range.start..=range.end).contains(&at) {
                                mark(at, KEY_DRAGGED);
                            }
                        }
                    }
                    if let Lane::AnimLayer { name, .. } = lane {
                        let at = Vec2::new(self.rect.min.x + 4.0, y);
                        list.text(at, 10.0, theme::TEXT, name, 2);
                    }
                }
                Lane::CacheStrip(states) => {
                    // One cell per frame, centred on the frame.
                    for (i, state) in states.iter().enumerate() {
                        let frame = range.start + i as f64;
                        let x0 = self.x_at(session, frame - 0.5).max(self.rect.min.x);
                        let x1 = self.x_at(session, frame + 0.5).min(self.rect.max.x);
                        if x1 <= x0 {
                            continue;
                        }
                        let cell = Rect::from_xywh(x0, y + 5.0, x1 - x0, LANE - 10.0);
                        list.rect(cell, 0.0, cache_colour(*state), theme::NONE, 2);
                    }
                }
                Lane::GraphEditor => {}
            }
            y += LANE;
        }

        // Range bar: the scene's range at the ends, the playback range
        // between its handles.
        let bar = self.range_bar();
        let (left, width) = self.bar_axis(session);
        let (xs, xe) = (
            self.bar_x(session, play_start),
            self.bar_x(session, play_end),
        );
        let track = Rect::from_xywh(left, bar.min.y + 6.0, width, 4.0);
        list.rect(track, 2.0, theme::LINE, theme::NONE, 1);
        let inner = Rect {
            min: Vec2::new(xs, bar.min.y + 3.0),
            max: Vec2::new(xe.max(xs + 1.0), bar.max.y - 3.0),
        };
        let fill = Rgba::new(theme::TEXT.r, theme::TEXT.g, theme::TEXT.b, 0.22);
        list.rect(inner, 3.0, fill, theme::LINE, 2);
        for (x, active) in [
            (xs, self.drag == Some(Drag::RangeStart)),
            (xe, self.drag == Some(Drag::RangeEnd)),
        ] {
            let colour = if active { theme::ACTIVE } else { theme::TEXT };
            let grip = Rect::from_xywh(x - 2.0, bar.min.y + 1.0, 4.0, RANGE_BAR - 2.0);
            list.rect(grip, 1.0, colour, theme::NONE, 3);
        }
        let label_y = bar.min.y + 3.0;
        // The scene's first and last frames, each on a plate a tap opens to
        // type into.
        for end in [RangeEnd::Start, RangeEnd::End] {
            let plate = self.range_label(session, end);
            let typing = self.edit.as_ref().filter(|e| e.end == end);
            let text = match (typing, end) {
                (Some(edit), _) => edit.field.text().to_string(),
                (None, RangeEnd::Start) => frame_text(range.start),
                (None, RangeEnd::End) => frame_text(range.end),
            };
            let (fill, edge) = match typing {
                Some(_) => (theme::PANEL, theme::ACTIVE),
                None => (PLATE, theme::NONE),
            };
            list.rect(plate, 2.0, fill, edge, 4);
            let width = 6.0 * text.chars().count() as f32;
            let x = plate.min.x + (plate.width() - width) * 0.5;
            let all = typing.is_some_and(|e| e.field.all_selected());
            if all {
                let lit = Rgba::new(theme::ACTIVE.r, theme::ACTIVE.g, theme::ACTIVE.b, 0.35);
                let marked = Rect::from_xywh(x - 1.0, plate.min.y + 2.0, width + 2.0, 12.0);
                list.rect(marked, 2.0, lit, theme::NONE, 4);
            }
            list.text(Vec2::new(x, label_y), 9.0, theme::TEXT, &text, 5);
            if let Some(edit) = typing.filter(|_| !all) {
                let caret = x + 6.0 * edit.field.cursor() as f32;
                list.polyline(
                    &[
                        Vec2::new(caret, plate.min.y + 3.0),
                        Vec2::new(caret, plate.max.y - 3.0),
                    ],
                    1.0,
                    theme::ACTIVE,
                    5,
                );
            }
        }
        if (play_start, play_end) != (range.start, range.end) {
            let text = format!("{play_start} - {play_end}");
            let mid = (xs + xe) * 0.5 - 3.0 * text.len() as f32;
            list.text(Vec2::new(mid, label_y), 9.0, theme::TEXT, &text, 3);
        }

        // Playhead.
        let x = self.x_at(session, session.time());
        let head = [Vec2::new(x, self.rect.min.y), Vec2::new(x, lanes_bottom)];
        list.polyline(&head, 2.0, theme::ACTIVE, 3);
    }
}

/// The width of the plate a frame is written on.
fn plate_width(text: &str) -> f32 {
    6.0 * text.chars().count().max(3) as f32 + 6.0
}

/// A frame as the range bar writes it: whole frames without a point.
fn frame_text(frame: f64) -> String {
    format!("{frame}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use ovrig_input::StrokePoint;
    use ovrig_types::{Modifiers, PointerDevice, TimeRange};

    fn point_at(x: f32, y: f32) -> StrokePoint {
        StrokePoint {
            position: Vec2::new(x, y),
            pressure: 1.0,
            tilt: Vec2::default(),
            contact_size: 0.0,
            time: 0.0,
        }
    }

    fn point(x: f32) -> StrokePoint {
        point_at(x, 610.0)
    }

    #[test]
    fn the_ends_of_the_range_bar_type_the_scenes_range() {
        let mut session = Session::new(TimeRange {
            start: 1.0,
            end: 101.0,
            fps: 24.0,
        });
        let mut timeline = Timeline::new(Rect::from_xywh(0.0, 600.0, 1000.0, 80.0));
        let tap = |timeline: &mut Timeline, session: &mut Session, at: Vec2| {
            timeline.handle(
                &Gesture::Tap {
                    device: PointerDevice::Mouse,
                    position: at,
                    modifiers: Modifiers::default(),
                },
                session,
            )
        };
        let typed = |timeline: &mut Timeline, session: &mut Session, text: &str| {
            assert!(timeline.text(&TextInput::Insert(text.into()), session));
        };
        let mid = |r: Rect| Vec2::new((r.min.x + r.max.x) * 0.5, (r.min.y + r.max.y) * 0.5);
        let range_of = |session: &mut Session| {
            let commits = std::mem::take(&mut session.outbox);
            commits
                .iter()
                .flat_map(|c| c.transaction.commands.clone())
                .collect::<Vec<_>>()
        };
        // A tap on the last frame opens it; what is typed replaces it, and
        // Enter authors the new range.
        let end = mid(timeline.range_label(&session, RangeEnd::End));
        assert!(tap(&mut timeline, &mut session, end));
        assert!(timeline.editing_range());
        typed(&mut timeline, &mut session, "15");
        typed(&mut timeline, &mut session, "0");
        assert!(timeline.text(&TextInput::Submit, &mut session));
        assert!(!timeline.editing_range());
        assert_eq!(
            range_of(&mut session),
            vec![Command::SetTimeRange {
                start: 1.0,
                end: 150.0
            }]
        );
        // A tap away takes what was typed.
        let start = mid(timeline.range_label(&session, RangeEnd::Start));
        assert!(tap(&mut timeline, &mut session, start));
        typed(&mut timeline, &mut session, "20");
        tap(&mut timeline, &mut session, Vec2::new(500.0, 610.0));
        assert_eq!(
            range_of(&mut session),
            vec![Command::SetTimeRange {
                start: 20.0,
                end: 101.0
            }]
        );
        assert!(session.said.is_none());
        // A start past the end, or on it, is refused, and so is an end
        // before the start.
        for (at, text) in [(start, "200"), (start, "101"), (end, "0"), (end, "1")] {
            assert!(tap(&mut timeline, &mut session, at));
            typed(&mut timeline, &mut session, text);
            assert!(timeline.text(&TextInput::Submit, &mut session));
            assert!(range_of(&mut session).is_empty(), "{text}");
            assert!(session.said.take().is_some(), "{text}");
            // It stays to be put right.
            assert!(timeline.editing_range());
            assert!(timeline.text(&TextInput::Cancel, &mut session));
        }
        // Escape, or text that is no frame, changes nothing.
        assert!(tap(&mut timeline, &mut session, start));
        typed(&mut timeline, &mut session, "5");
        assert!(timeline.text(&TextInput::Cancel, &mut session));
        assert!(tap(&mut timeline, &mut session, start));
        assert!(timeline.text(&TextInput::Backspace, &mut session));
        assert!(timeline.text(&TextInput::Submit, &mut session));
        assert!(range_of(&mut session).is_empty());
        assert!(timeline.text(&TextInput::Cancel, &mut session));
        // Letters are no frame, and the refusal names them.
        assert!(tap(&mut timeline, &mut session, start));
        typed(&mut timeline, &mut session, "1x");
        assert!(timeline.text(&TextInput::Submit, &mut session));
        assert!(range_of(&mut session).is_empty());
        assert!(session.said.take().unwrap().contains("\"1x\""));
        assert!(timeline.editing_range());
        assert!(timeline.text(&TextInput::Backspace, &mut session));
        typed(&mut timeline, &mut session, "2");
        assert!(timeline.text(&TextInput::Submit, &mut session));
        assert_eq!(range_of(&mut session).len(), 1);
        assert!(!timeline.editing_range());
    }

    fn drag(timeline: &mut Timeline, session: &mut Session, y: f32, from: f32, to: f32) {
        let device = PointerDevice::Pen;
        assert!(timeline.handle(
            &Gesture::DragBegin {
                device,
                point: point_at(from, y),
                modifiers: Modifiers::default(),
                buttons: Default::default(),
            },
            session
        ));
        let moved = Gesture::Drag {
            device,
            point: point_at(to, y),
        };
        assert!(timeline.handle(&moved, session));
        let end = Gesture::DragEnd {
            device,
            point: point_at(to, y),
        };
        assert!(timeline.handle(&end, session));
    }

    /// A press at `from`, a move to `to` and a release, with the buttons
    /// and modifiers a mouse would hold.
    fn mouse(
        timeline: &mut Timeline,
        session: &mut Session,
        from: f32,
        to: f32,
        middle: bool,
        shift: bool,
    ) {
        let device = PointerDevice::Mouse;
        let begin = Gesture::DragBegin {
            device,
            point: point(from),
            modifiers: Modifiers {
                shift,
                ..Modifiers::default()
            },
            buttons: ovrig_types::Buttons {
                primary: !middle,
                tertiary: middle,
                ..Default::default()
            },
        };
        assert!(timeline.handle(&begin, session));
        let moved = Gesture::Drag {
            device,
            point: point(to),
        };
        assert!(timeline.handle(&moved, session));
        let end = Gesture::DragEnd {
            device,
            point: point(to),
        };
        assert!(timeline.handle(&end, session));
    }

    /// Frames 1 to 101 over a 1000 px pane with keys at 11, 21 and 61.
    fn keyed() -> (Timeline, Session) {
        let session = Session::new(TimeRange {
            start: 1.0,
            end: 101.0,
            fps: 24.0,
        });
        let mut timeline = Timeline::new(Rect::from_xywh(0.0, 600.0, 1000.0, 80.0));
        timeline.lanes = vec![Lane::Keys(vec![11.0, 21.0, 61.0])];
        (timeline, session)
    }

    #[test]
    fn shift_and_a_drag_select_frames_and_a_plain_press_clears_them() {
        let (mut timeline, mut session) = keyed();
        session.set_time(5.0);
        let x = |timeline: &Timeline, session: &Session, f: f64| timeline.x_at(session, f);
        let (a, b) = (x(&timeline, &session, 30.0), x(&timeline, &session, 8.0));
        mouse(&mut timeline, &mut session, a, b, false, true);
        // Either way round, both ends in it, and the playhead stays.
        assert_eq!(timeline.span(), Some((8.0, 30.0)));
        assert_eq!(timeline.selected_frames(), vec![11.0, 21.0]);
        assert_eq!(session.time(), 5.0);
        assert_eq!(timeline.describe(), "span=8..30 selected=2 drag=none");
        // Shift and a click: one frame.
        let tap = |x: f32, shift: bool| Gesture::Tap {
            device: PointerDevice::Mouse,
            position: Vec2::new(x, 610.0),
            modifiers: Modifiers {
                shift,
                ..Modifiers::default()
            },
        };
        let at = x(&timeline, &session, 61.0);
        assert!(timeline.handle(&tap(at, true), &mut session));
        assert_eq!(timeline.span(), Some((61.0, 61.0)));
        assert_eq!(session.time(), 5.0);
        assert!(timeline.handle(&tap(at, false), &mut session));
        assert_eq!(timeline.span(), None);
        assert_eq!(session.time(), 61.0);
    }

    #[test]
    fn a_middle_drag_moves_the_spans_keys_or_the_key_under_it_or_scrubs() {
        let (mut timeline, mut session) = keyed();
        session.set_time(5.0);
        let x = |timeline: &Timeline, session: &Session, f: f64| timeline.x_at(session, f);
        let at = |f: f64| x(&keyed().0, &keyed().1, f);
        mouse(&mut timeline, &mut session, at(8.0), at(30.0), false, true);
        // In the span, off any key: its keys go, and the span with them.
        mouse(&mut timeline, &mut session, at(15.0), at(19.0), true, false);
        let moved = timeline.take_key_move().unwrap();
        assert_eq!(
            moved,
            KeyMove {
                frames: vec![11.0, 21.0],
                delta: 4.0,
                copy: false,
                ranged: true,
            }
        );
        assert_eq!(timeline.take_key_move(), None);
        timeline.shift_span(moved.delta);
        assert_eq!(timeline.span(), Some((12.0, 34.0)));
        assert_eq!(session.time(), 5.0);
        // On a key outside the span, with Shift: a copy of that key alone.
        mouse(
            &mut timeline,
            &mut session,
            at(61.0) + 3.0,
            at(70.0),
            true,
            true,
        );
        assert_eq!(
            timeline.take_key_move(),
            Some(KeyMove {
                frames: vec![61.0],
                delta: 9.0,
                copy: true,
                ranged: false,
            })
        );
        assert_eq!(timeline.span(), Some((12.0, 34.0)));
        // Let go where it began: nothing to do.
        mouse(&mut timeline, &mut session, at(61.0), at(61.0), true, false);
        assert_eq!(timeline.take_key_move(), None);
        // Off every key and outside the span it scrubs, and the span stays.
        mouse(&mut timeline, &mut session, at(80.0), at(90.0), true, false);
        assert_eq!(timeline.take_key_move(), None);
        assert_eq!(session.time(), 90.0);
        assert_eq!(timeline.span(), Some((12.0, 34.0)));
        // A dragged key is drawn where it would land.
        let mut list = DrawList::default();
        timeline.draw(&session, &mut list);
        assert!(!list.prims.is_empty());
    }

    #[test]
    fn scrub_follows_the_pen_and_stops_playback() {
        let mut session = Session::new(TimeRange {
            start: 1.0,
            end: 101.0,
            fps: 24.0,
        });
        session.playing = true;
        let mut timeline = Timeline::new(Rect::from_xywh(0.0, 600.0, 1000.0, 80.0));
        assert!(timeline.handle(
            &Gesture::DragBegin {
                device: PointerDevice::Pen,
                point: point(500.0),
                modifiers: Modifiers::default(),
                buttons: Default::default(),
            },
            &mut session
        ));
        assert!(!session.playing);
        assert_eq!(session.time(), 51.0);
        timeline.handle(
            &Gesture::Drag {
                device: PointerDevice::Pen,
                point: point(1000.0),
            },
            &mut session,
        );
        assert_eq!(session.time(), 101.0);
        assert!(timeline.handle(
            &Gesture::DragEnd {
                device: PointerDevice::Pen,
                point: point(1000.0)
            },
            &mut session
        ));
        assert!(!timeline.handle(
            &Gesture::Drag {
                device: PointerDevice::Pen,
                point: point(10.0)
            },
            &mut session
        ));
    }

    #[test]
    fn the_range_bar_moves_and_slides_the_playback_range() {
        let mut session = Session::new(TimeRange {
            start: 1.0,
            end: 101.0,
            fps: 24.0,
        });
        let mut timeline = Timeline::new(Rect::from_xywh(0.0, 600.0, 1000.0, 80.0));
        let bar = timeline.range_bar().min.y + 4.0;
        // Pull the start handle to frame 21 and the end handle to 61.
        // The axis is inset, so the end frames are whole on the pane.
        assert_eq!(timeline.x_at(&session, 1.0), EDGE);
        assert_eq!(timeline.x_at(&session, 101.0), 1000.0 - EDGE);
        let x = |timeline: &Timeline, session: &Session, frame: f64| timeline.bar_x(session, frame);
        let (first, last) = (x(&timeline, &session, 1.0), x(&timeline, &session, 101.0));
        // The handles there are clear of the numbers at the bar's ends.
        assert!(first - 2.0 > timeline.range_label(&session, RangeEnd::Start).max.x);
        assert!(last + 2.0 < timeline.range_label(&session, RangeEnd::End).min.x);
        // A handle is one down to the window's last row of pixels.
        let on = |x: f32, y: f32| timeline.over_handle(&session, Vec2::new(x, y));
        assert!(on(first, 679.0) && on(last, 676.0));
        assert!(!on(500.0, 679.0) && !on(first, 640.0));
        let to = x(&timeline, &session, 21.0);
        drag(&mut timeline, &mut session, bar, first + 1.0, to);
        let to = x(&timeline, &session, 61.0);
        drag(&mut timeline, &mut session, bar, last - 1.0, to);
        assert_eq!(session.play_range(), (21.0, 61.0));
        // Grab the middle and slide by 10 frames.
        let (from, to) = (x(&timeline, &session, 41.0), x(&timeline, &session, 51.0));
        drag(&mut timeline, &mut session, bar, from, to);
        assert_eq!(session.play_range(), (31.0, 71.0));
        // Sliding stops at the scene's end without shrinking.
        drag(&mut timeline, &mut session, bar, to, 1000.0);
        assert_eq!(session.play_range(), (61.0, 101.0));
        // The range bar never scrubs.
        assert_eq!(session.time(), 1.0);
        // Escape puts the handle back.
        let begin = Gesture::DragBegin {
            device: PointerDevice::Mouse,
            point: point_at(x(&timeline, &session, 61.0), bar),
            modifiers: Modifiers::default(),
            buttons: Default::default(),
        };
        assert!(timeline.handle(&begin, &mut session));
        let moved = Gesture::Drag {
            device: PointerDevice::Mouse,
            point: point_at(x(&timeline, &session, 11.0), bar),
        };
        assert!(timeline.handle(&moved, &mut session));
        assert_eq!(session.play_range(), (11.0, 101.0));
        assert!(timeline.handle(&Gesture::Cancel, &mut session));
        assert_eq!(session.play_range(), (61.0, 101.0));
    }

    #[test]
    fn playback_speed_is_measured_while_playing() {
        let mut session = Session::new(TimeRange::default());
        let mut timeline = Timeline::new(Rect::from_xywh(0.0, 600.0, 1000.0, 80.0));
        session.toggle_play();
        for i in 0..20 {
            let now = i as f64 / 30.0;
            session.advance(if i == 0 { 0.0 } else { 1.0 / 30.0 });
            timeline.observe(now, &session);
        }
        let fps = timeline.measured_fps().unwrap();
        assert!((fps - 24.0).abs() < 3.0, "{fps}");
        session.toggle_play();
        timeline.observe(1.0, &session);
        assert_eq!(timeline.measured_fps(), None);
    }

    #[test]
    fn ruler_labels_keep_their_spacing() {
        assert_eq!(ruler_step(100.0, 1000.0, 44.0), 5.0);
        assert_eq!(ruler_step(1000.0, 1000.0, 44.0), 50.0);
        assert_eq!(ruler_step(10.0, 1000.0, 44.0), 1.0);
    }

    #[test]
    fn taps_outside_are_ignored_and_draw_has_a_playhead() {
        let mut session = Session::new(TimeRange::default());
        let mut timeline = Timeline::new(Rect::from_xywh(0.0, 600.0, 1000.0, 80.0));
        let tap = Gesture::Tap {
            device: PointerDevice::Touch,
            position: Vec2::new(10.0, 10.0),
            modifiers: Modifiers::default(),
        };
        assert!(!timeline.handle(&tap, &mut session));
        timeline.lanes.push(Lane::Keys(vec![1.0, 12.0, 24.0]));
        timeline
            .lanes
            .push(Lane::CacheStrip(vec![FrameState::Cached; 10]));
        let mut list = DrawList::default();
        timeline.draw(&session, &mut list);
        assert!(list.prims.iter().any(|p| p.stroke == theme::ACTIVE));
        // Three keys, each a diamond wider than the playhead and above it.
        let playhead = list.prims.iter().find(|p| p.stroke == theme::ACTIVE);
        let keys: Vec<_> = list.prims.iter().filter(|p| p.fill == KEY).collect();
        assert_eq!(keys.len(), 3);
        for key in &keys {
            assert!(key.bounds[2] > 2.0 * playhead.unwrap().radius_or_width);
            assert!(key.layer > playhead.unwrap().layer);
            assert!(
                key.bounds[0] >= timeline.rect.min.x
                    && key.bounds[0] + key.bounds[2] <= timeline.rect.max.x
            );
        }
        assert!(list
            .prims
            .iter()
            .any(|p| p.fill == cache_colour(FrameState::Cached)));
    }
}
