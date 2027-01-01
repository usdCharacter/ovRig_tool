//! What a script plays with besides a mouse, and showing it.
//!
//! A script's pointer steps come from a mouse unless a `hand` line says a
//! finger, a pen or its eraser; `stroke` draws the way a hand does, easing
//! into and out of every turn, and `pinch` puts two fingers down. `film`
//! writes every frame it plays, a fixed step of the clock apart, so what a
//! script does can be watched afterwards at the speed it was drawn for,
//! whatever the machine that drew it.
//!
//! [`Touches`] shows where fingers and pens are on the glass, for a
//! recording or someone looking on: the command `view.touches` turns it on
//! and off.

use crate::script::Step;
use ovrig_core::touch::{Setting, TouchSettings};
use ovrig_input::{Action, GestureConfig, InputMap};
use ovrig_overlay::{layers, theme::NONE, Spring};
use ovrig_types::draw::DrawList;
use ovrig_types::{PointerDevice, PointerPhase, PointerSample, Rgba, Vec2};
use std::fs::File;
use std::io::{BufWriter, Write};

/// The settings for several fingers tapped together, and how many.
const TAPS: [(u32, Setting); 3] = [
    (2, Setting::TapTwo),
    (3, Setting::TapThree),
    (4, Setting::TapFour),
];

/// How contacts are told apart, by the user's settings.
pub(crate) fn config(touch: &TouchSettings) -> GestureConfig {
    let menus = TAPS.iter().filter(|(_, tap)| touch.get(*tap) == "menu");
    let normal = GestureConfig::default();
    GestureConfig {
        finger_holds: touch.get(Setting::Hold) == "menu",
        pen_holds: touch.get(Setting::PencilHold) == "menu",
        menu_taps: menus.fold(0, |bits, (fingers, _)| bits | 1 << fingers),
        long_press_time: match touch.get(Setting::HoldTime) {
            "short" => 0.32,
            "long" => 0.8,
            _ => normal.long_press_time,
        },
        ..normal
    }
}

/// Gives several fingers tapped together what they are set to do. The menu
/// is the recognizer's to open.
pub(crate) fn bind(map: &mut InputMap, touch: &TouchSettings) {
    for (fingers, tap) in TAPS {
        let tool = |id: &str| Some(Action::Tool(id.into()));
        let action = match touch.get(tap) {
            "undo" => Some(Action::Undo),
            "redo" => Some(Action::Redo),
            "frame" => Some(Action::FrameSelection),
            "play" => Some(Action::TogglePlay),
            "add" => tool("preferences.add"),
            "touch_pose" => tool("touch_pose.toggle"),
            _ => None,
        };
        map.bind_tap(fingers, action);
    }
}

/// What the pointer steps after it are made by.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hand {
    /// A mouse, a finger, a pen or its eraser.
    pub device: PointerDevice,
    /// How a pen presses, 0 to 1.
    pub pressure: f32,
}

impl Default for Hand {
    fn default() -> Hand {
        Hand {
            device: PointerDevice::Mouse,
            pressure: 1.0,
        }
    }
}

impl Hand {
    /// A sample of its own at a place in the viewport.
    pub fn sample(&self, phase: PointerPhase, now: f64, x: f32, y: f32) -> PointerSample {
        let mut sample = PointerSample::new(self.device, phase, 0, now, x, y);
        if matches!(self.device, PointerDevice::Pen | PointerDevice::Eraser) {
            sample.pressure = if phase == PointerPhase::Up {
                0.0
            } else {
                self.pressure
            };
        }
        sample
    }
}

/// A frame of two fingers on something a tool's panel names, side by side
/// about its middle.
#[derive(Clone, Debug, PartialEq)]
pub struct Pinch {
    /// The tool's id.
    pub tool: String,
    /// The tool's name for what is pinched.
    pub what: String,
    /// Down, move or up.
    pub phase: PointerPhase,
    /// How far apart the fingers are, as a fraction of the viewport's
    /// width.
    pub apart: f32,
    /// How far their middle has gone, as fractions of the viewport.
    pub by: [f32; 2],
}

impl Pinch {
    /// The two fingers' samples, `from` being the middle of what was named
    /// when they came down.
    pub fn samples(&self, from: Vec2, size: Vec2, now: f64) -> [PointerSample; 2] {
        [(1, -0.5), (2, 0.5)].map(|(contact, side)| {
            let x = from.x + (self.by[0] + self.apart * side) * size.x;
            let y = from.y + self.by[1] * size.y;
            PointerSample::new(PointerDevice::Touch, self.phase, contact, now, x, y)
        })
    }
}

/// How far along a turn a hand is, `t` of the way through its time: slow
/// away and slow to land.
fn eased(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * t * (t * (t * 6.0 - 15.0) + 10.0)
}

/// `hand finger`, `hand pen 0.4`, `hand eraser 0.5` or `hand mouse`.
pub(crate) fn parse_hand(words: &[&str]) -> Result<Step, String> {
    let device = match words.first() {
        Some(&"mouse") => PointerDevice::Mouse,
        Some(&"finger") => PointerDevice::Touch,
        Some(&"pen") => PointerDevice::Pen,
        Some(&"eraser") => PointerDevice::Eraser,
        _ => return Err("hand needs mouse, finger, pen or eraser".into()),
    };
    let pressure = match words.get(1) {
        Some(word) => word
            .parse::<f32>()
            .ok()
            .filter(|p| (0.0..=1.0).contains(p))
            .ok_or_else(|| format!("not a pressure, from 0 to 1: {word}"))?,
        None => 0.5,
    };
    Ok(Step::Hand(Hand { device, pressure }))
}

fn count_of(word: Option<&&str>) -> Result<u32, String> {
    let word = word.ok_or("how many steps is missing")?;
    word.parse::<u32>()
        .ok()
        .filter(|n| *n > 0)
        .ok_or_else(|| format!("not a count of steps: {word}"))
}

fn fractions(words: &[&str]) -> Result<Vec<f32>, String> {
    words
        .iter()
        .map(|w| w.parse::<f32>().map_err(|_| format!("bad fraction {w}")))
        .collect()
}

/// `lift TOOL WHAT DX DY`: the end of a stroke that was left held there;
/// or, as `cancel`, the system taking the contact away.
pub(crate) fn parse_lift(words: &[&str], phase: PointerPhase) -> Result<Step, String> {
    let (Some(tool), Some(what)) = (words.first(), words.get(1)) else {
        return Err("lift needs a tool and what the stroke began on".into());
    };
    let &[dx, dy] = &fractions(&words[2..])?[..] else {
        return Err("lift needs where the hand is, two fractions".into());
    };
    Ok(Step::PullOn {
        tool: tool.to_string(),
        what: what.to_string(),
        phase,
        dx,
        dy,
    })
}

/// `stroke TOOL WHAT STEPS DX DY [DX DY ...] [held]`: a drag through places
/// given from where it began, in so many steps to each; with `held` the hand
/// stays down where it ends, until a `lift`.
pub(crate) fn parse_stroke(words: &[&str], steps: &mut Vec<Step>) -> Result<(), String> {
    let (words, held) = match words {
        [rest @ .., "held"] => (rest, true),
        _ => (words, false),
    };
    let (Some(tool), Some(what)) = (words.first(), words.get(1)) else {
        return Err("stroke needs a tool and what to draw from on it".into());
    };
    let count = count_of(words.get(2))?;
    let through = fractions(&words[3..])?;
    if through.is_empty() || through.len() % 2 != 0 {
        return Err("stroke needs places, two fractions each".into());
    }
    let mut sample = |phase, dx: f32, dy: f32| {
        steps.push(Step::PullOn {
            tool: tool.to_string(),
            what: what.to_string(),
            phase,
            dx,
            dy,
        });
    };
    sample(PointerPhase::Down, 0.0, 0.0);
    let (mut x, mut y) = (0.0, 0.0);
    for to in through.as_chunks::<2>().0.iter() {
        for n in 1..=count {
            let t = eased(n as f32 / count as f32);
            sample(PointerPhase::Move, x + (to[0] - x) * t, y + (to[1] - y) * t);
        }
        (x, y) = (to[0], to[1]);
    }
    if !held {
        sample(PointerPhase::Up, x, y);
    }
    steps.push(Step::Wait);
    Ok(())
}

/// `pinch TOOL WHAT STEPS FROM TO [DX DY]`: two fingers set down so far
/// apart, and brought so far apart, their middle going along if it is told
/// to.
pub(crate) fn parse_pinch(words: &[&str], steps: &mut Vec<Step>) -> Result<(), String> {
    let (Some(tool), Some(what)) = (words.first(), words.get(1)) else {
        return Err("pinch needs a tool and what to pinch on it".into());
    };
    let count = count_of(words.get(2))?;
    let (from, to, along) = match fractions(&words[3..])?[..] {
        [from, to] => (from, to, [0.0, 0.0]),
        [from, to, dx, dy] => (from, to, [dx, dy]),
        _ => return Err("pinch needs how far apart the fingers start and end".into()),
    };
    let mut sample = |phase, t: f32| {
        steps.push(Step::Pinch(Pinch {
            tool: tool.to_string(),
            what: what.to_string(),
            phase,
            apart: from + (to - from) * t,
            by: [along[0] * t, along[1] * t],
        }));
    };
    sample(PointerPhase::Down, 0.0);
    for n in 1..=count {
        sample(PointerPhase::Move, eased(n as f32 / count as f32));
    }
    sample(PointerPhase::Up, 1.0);
    steps.push(Step::Wait);
    Ok(())
}

/// `film FILE [FRAMES A SECOND]` or `film off`.
pub(crate) fn parse_film(words: &[&str]) -> Result<Step, String> {
    match words {
        ["off"] => Ok(Step::Film(None)),
        [path] => Ok(Step::Film(Some((path.to_string(), 60)))),
        [path, rate] => rate
            .parse::<u32>()
            .ok()
            .filter(|r| (1..=240).contains(r))
            .map(|r| Step::Film(Some((path.to_string(), r))))
            .ok_or_else(|| format!("not a frame rate: {rate}")),
        _ => Err("film needs a file, or off".into()),
    }
}

/// A film being written: frames one after another as PPMs in one file,
/// which may be a pipe another program reads.
pub(crate) struct Film {
    out: BufWriter<File>,
    step: f64,
    /// The clock the frames are drawn by.
    pub(crate) now: f64,
    frames: u64,
    bytes: Vec<u8>,
}

impl Film {
    /// Opens the file, the clock starting at `now`.
    pub(crate) fn new(path: &str, rate: u32, now: f64) -> std::io::Result<Film> {
        let out = File::options()
            .write(true)
            .create(true)
            .truncate(true)
            .open(path)?;
        Ok(Film {
            out: BufWriter::with_capacity(1 << 20, out),
            step: 1.0 / f64::from(rate),
            now,
            frames: 0,
            bytes: Vec::new(),
        })
    }

    /// Writes a frame, pixels as `0RGB`, and moves the clock on.
    pub(crate) fn frame(&mut self, width: u32, height: u32, pixels: &[u32]) -> std::io::Result<()> {
        write!(self.out, "P6\n{width} {height}\n255\n")?;
        self.bytes.clear();
        self.bytes.extend(
            pixels
                .iter()
                .flat_map(|p| [(p >> 16) as u8, (p >> 8) as u8, *p as u8]),
        );
        self.out.write_all(&self.bytes)?;
        self.now += self.step;
        self.frames += 1;
        Ok(())
    }

    /// Ends the film. Returns how many frames it has.
    pub(crate) fn end(mut self) -> std::io::Result<u64> {
        self.out.flush()?;
        Ok(self.frames)
    }
}

/// How long a mark takes to fade once its finger has lifted.
const FADE: f64 = 0.28;
/// A fingertip's mark, in points.
const TIP: f32 = 23.0;
/// Over everything else.
const LAYER: u32 = layers::MENU + 40;

/// A finger or a pen on the glass, or just off it.
#[derive(Debug)]
struct Touch {
    contact: u32,
    device: PointerDevice,
    at: Vec2,
    pressure: f32,
    /// How far down it is.
    down: Spring,
    /// When it lifted.
    left: Option<f64>,
}

/// Marks where fingers and pens are.
#[derive(Debug, Default)]
pub struct Touches {
    /// Whether they are drawn.
    pub on: bool,
    held: Vec<Touch>,
    clock: f64,
}

impl Touches {
    /// Takes in a sample.
    pub fn feed(&mut self, sample: &PointerSample) {
        if !self.on || sample.device == PointerDevice::Mouse {
            return;
        }
        let known = self
            .held
            .iter()
            .position(|t| t.contact == sample.contact && t.left.is_none());
        match (known, sample.phase) {
            (Some(n), PointerPhase::Up | PointerPhase::Cancel) => {
                self.held[n].at = sample.position;
                self.held[n].left = Some(self.clock);
            }
            (Some(n), _) => {
                self.held[n].at = sample.position;
                self.held[n].pressure = sample.pressure;
            }
            (None, PointerPhase::Down) => self.held.push(Touch {
                contact: sample.contact,
                device: sample.device,
                at: sample.position,
                pressure: sample.pressure,
                down: Spring::new(0.0).lively(),
                left: None,
            }),
            _ => {}
        }
    }

    /// Draws them as they are at `clock`.
    pub fn draw(&mut self, list: &mut DrawList, clock: f64) {
        let dt = (clock - self.clock).clamp(0.0, 0.25) as f32;
        self.clock = clock;
        self.held
            .retain(|t| !t.left.is_some_and(|left| clock - left >= FADE));
        for touch in &mut self.held {
            touch.down.aim(1.0);
            touch.down.step(dt);
            let gone = touch
                .left
                .map_or(0.0, |left| ((clock - left) / FADE) as f32);
            let light = (1.0 - gone).clamp(0.0, 1.0) * touch.down.at.clamp(0.0, 1.0);
            let white = |a: f32| Rgba::new(1.0, 1.0, 1.0, a * light);
            let dark = |a: f32| Rgba::new(0.0, 0.0, 0.0, a * light);
            let at = touch.at;
            if touch.device == PointerDevice::Touch {
                // The ring closes on the glass and opens as it lifts.
                let r = TIP * (1.45 - 0.45 * touch.down.at + 0.5 * gone);
                list.disc(at, r + 1.5, dark(0.28), LAYER);
                list.disc(at, r, white(0.34), LAYER + 1);
                list.disc(at, r * 0.62, white(0.2), LAYER + 2);
                continue;
            }
            // A pen leans to the right, out of its own way.
            let lift = gone * 14.0 + (1.0 - touch.down.at) * 14.0;
            let tip = Vec2::new(at.x + lift * 0.45, at.y + lift);
            let (along, side) = (Vec2::new(0.44, 0.898), Vec2::new(0.898, -0.44));
            let on = |far: f32, off: f32| {
                Vec2::new(
                    tip.x + along.x * far + side.x * off,
                    tip.y + along.y * far + side.y * off,
                )
            };
            let ring = 7.0 + 15.0 * touch.pressure;
            list.disc(at, ring, white(0.22), LAYER);
            let body = touch.device == PointerDevice::Eraser;
            let barrel = if body {
                Rgba::new(0.86, 0.5, 0.52, 0.96 * light)
            } else {
                Rgba::new(0.93, 0.94, 0.96, 0.96 * light)
            };
            list.polygon(
                &[
                    on(14.0, -7.5),
                    on(14.0, 7.5),
                    on(152.0, 7.5),
                    on(152.0, -7.5),
                ],
                dark(0.3),
                NONE,
                LAYER + 1,
            );
            list.polygon(
                &[
                    on(16.0, -5.5),
                    on(16.0, 5.5),
                    on(150.0, 5.5),
                    on(150.0, -5.5),
                ],
                barrel,
                NONE,
                LAYER + 2,
            );
            list.polygon(
                &[on(0.0, 0.0), on(16.0, 5.5), on(16.0, -5.5)],
                Rgba::new(0.2, 0.21, 0.24, light),
                NONE,
                LAYER + 3,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::script::parse;

    #[test]
    fn a_stroke_goes_through_its_places_and_eases_at_each() {
        let steps = parse("hand pen 0.4\nstroke munge lane:0 10 0.1 0 0.1 -0.2").unwrap();
        assert!(matches!(
            steps[0],
            Step::Hand(Hand {
                device: PointerDevice::Pen,
                pressure
            }) if pressure == 0.4
        ));
        let way: Vec<(PointerPhase, f32, f32)> = steps
            .iter()
            .filter_map(|s| match s {
                Step::PullOn { phase, dx, dy, .. } => Some((*phase, *dx, *dy)),
                _ => None,
            })
            .collect();
        assert_eq!(way.len(), 22);
        assert_eq!(way[0], (PointerPhase::Down, 0.0, 0.0));
        assert_eq!(way[10], (PointerPhase::Move, 0.1, 0.0));
        assert_eq!(way[21], (PointerPhase::Up, 0.1, -0.2));
        // Slow away, quick in the middle.
        assert!(way[1].1 < 0.002 && way[5].1 - way[4].1 > 0.015, "{way:?}");
        for bad in [
            "hand foot",
            "hand pen 2",
            "stroke munge lane:0 10 0.1",
            "stroke munge lane:0 0 0.1 0",
            "pinch munge wave 10 0.1",
            "film a.ppm 0",
        ] {
            assert!(parse(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_pinch_is_two_fingers_either_side_of_what_it_is_on() {
        let steps = parse("pinch munge wave 4 0.1 0.3").unwrap();
        let Step::Pinch(last) = &steps[4] else {
            panic!("{steps:?}")
        };
        let [a, b] = last.samples(Vec2::new(500.0, 300.0), Vec2::new(1000.0, 600.0), 1.0);
        assert_ne!(a.contact, b.contact);
        assert_eq!(a.device, PointerDevice::Touch);
        assert!((b.position.x - a.position.x - 300.0).abs() < 1e-3);
        assert_eq!((a.position.y, b.position.y), (300.0, 300.0));
    }

    #[test]
    fn a_film_is_frames_one_after_another_and_its_clock_goes_by_them() {
        let path = std::env::temp_dir().join(format!("ovrig_film_{}.ppm", std::process::id()));
        let mut film = Film::new(path.to_str().unwrap(), 50, 2.0).unwrap();
        film.frame(2, 1, &[0x0001_0203, 0x00ff_0000]).unwrap();
        film.frame(2, 1, &[0, 0]).unwrap();
        assert!((film.now - 2.04).abs() < 1e-9);
        assert_eq!(film.end().unwrap(), 2);
        let bytes = std::fs::read(&path).unwrap();
        std::fs::remove_file(&path).unwrap();
        assert_eq!(&bytes[..17], b"P6\n2 1\n255\n\x01\x02\x03\xff\x00\x00");
        assert_eq!(bytes.len(), 34);
    }

    #[test]
    fn touches_are_shown_while_they_are_down_and_fade_when_they_lift() {
        let sample = |phase, x| PointerSample::new(PointerDevice::Touch, phase, 3, 0.0, x, 50.0);
        let mut touches = Touches::default();
        touches.feed(&sample(PointerPhase::Down, 10.0));
        let mut list = DrawList::default();
        touches.draw(&mut list, 0.0);
        assert!(list.prims.is_empty(), "off until it is asked for");
        touches.on = true;
        touches.feed(&sample(PointerPhase::Down, 10.0));
        touches.feed(&sample(PointerPhase::Move, 40.0));
        touches.draw(&mut list, 0.1);
        assert!(!list.prims.is_empty());
        touches.feed(&sample(PointerPhase::Up, 40.0));
        list.clear();
        touches.draw(&mut list, 0.2);
        assert!(!list.prims.is_empty());
        list.clear();
        touches.draw(&mut list, 1.0);
        assert!(list.prims.is_empty());
    }
}
