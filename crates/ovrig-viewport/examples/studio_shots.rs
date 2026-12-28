//! Draws every state of the brush widgets over dark and bright scenes with
//! the renderer's own rasteriser, and times building their draw lists:
//!
//! ```text
//! cargo run --release -p ovrig-viewport --example studio_shots -- <folder>
//! ```
//!
//! Each picture is a PPM file, as `--script`'s `save` writes. It lives in
//! this crate because this is the lowest one that sees both the overlay and
//! the rasteriser.

use ovrig_overlay::ink::SOFT;
use ovrig_overlay::studio::*;
use ovrig_overlay::{layers, theme, Icon, MarkingMenu, MenuItem, MenuRow};
use ovrig_render::raster::{self, Image};
use ovrig_types::draw::DrawList;
use ovrig_types::{PointerDevice, Rect, Rgba, Vec2};
use std::time::Instant;

const SIZES: [(u32, u32); 2] = [(1600, 900), (1366, 1024)];
/// The timeline's height and the strip's over the viewport.
const TIMELINE: f32 = 96.0;
const TOP: f32 = 14.0;

const CURVE: [f32; 17] = [
    0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.02, 0.08, 0.22, 0.42, 0.65, 0.84, 0.96, 1.0,
];
const POSE: Sample = Sample {
    along: 1.0,
    activation: 1.0,
};
const HALFWAY: Sample = Sample {
    along: 0.78,
    activation: 0.53,
};

/// Everything the widgets are told for one picture.
#[derive(Clone)]
struct Scene {
    stage: Stage,
    bead: BeadState<'static>,
    strip: StripState<'static>,
    ring: Option<(Tone, Option<Icon>)>,
    card: bool,
    notice: Option<(&'static str, bool)>,
    names: bool,
    /// Presses held while the picture is taken, by where they are.
    held: Vec<Vec2>,
    /// How long it has been standing, in seconds.
    age: f32,
    fly: Option<Vec2>,
}

fn bead(icon: Icon, tone: Tone, look: (Icon, &'static str)) -> BeadState<'static> {
    let button = |icon, label| BeadButton {
        icon,
        label,
        on: false,
        kept: false,
    };
    BeadState {
        icon,
        size: 46.0,
        strength: 0.5,
        tone,
        buttons: [
            button(Icon::Smooth, "Smooth"),
            button(Icon::Flip, "Opposite"),
            button(look.0, look.1),
        ],
        wait: Wait::None,
        refused: false,
    }
}

fn shape(at: f32, weight: f32, samples: &'static [Sample], plus: bool) -> StripState<'static> {
    StripState {
        subject: Subject::Shape(ShapeStrip {
            name: "shoulder_l_up_45",
            exists: true,
            weight,
            before: false,
            held: false,
            scrub: Some(Scrubber {
                curve: &CURVE,
                samples,
                into: 0,
                at,
                in_between: plus.then_some(weight),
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

fn joint() -> JointStrip<'static> {
    JointStrip {
        name: "shoulderNoTwist_l",
        hue: Rgba::new(0.87, 0.55, 0.47, 1.0),
        points: 952,
        partner: None,
        locked: false,
        picking: false,
        view: View::One,
        group: None,
        locks: 0,
    }
}

fn weights(joint: JointStrip<'static>) -> StripState<'static> {
    StripState {
        subject: Subject::Joint(joint),
        mirror: false,
        refused: None,
        waits: false,
        list: false,
        hidden: 0,
    }
}

fn scenes(stage: Stage) -> Vec<(&'static str, Scene)> {
    let sculpt = Scene {
        stage,
        bead: bead(Icon::Grab, Tone::Adds, (Icon::Eye, "Before")),
        strip: shape(1.0, 1.0, &[POSE], false),
        ring: Some((Tone::Adds, None)),
        card: false,
        notice: None,
        names: false,
        held: Vec::new(),
        age: 2.0,
        fly: None,
    };
    let paint = Scene {
        bead: bead(Icon::WeightAdd, Tone::Adds, (Icon::Pick, "Pick joint")),
        strip: weights(joint()),
        card: true,
        ..sculpt.clone()
    };
    let at = bead::places(&stage);
    let mut out = Vec::new();
    let mut add = |name, base: &Scene, change: &dyn Fn(&mut Scene)| {
        let mut scene = base.clone();
        change(&mut scene);
        out.push((name, scene));
    };
    add("sculpt-rest", &sculpt, &|_| {});
    add("sculpt-names", &sculpt, &|s| s.names = true);
    add("sculpt-points", &sculpt, &|s| {
        if let Subject::Shape(shape) = &mut s.strip.subject {
            (shape.pointing, shape.points) = (true, 214);
        }
    });
    add("sculpt-drawing", &sculpt, &|s| {
        s.stage.stroke = Some(pen_at(&stage));
    });
    add("sculpt-size", &sculpt, &|s| {
        s.held = vec![at.bead, Vec2::new(at.bead.x + 9.0, at.bead.y + 60.0)];
        s.bead.size = 80.0;
    });
    add("sculpt-smooth-held", &sculpt, &|s| {
        s.held = vec![at.buttons[0]];
        s.bead.buttons[0].on = true;
        s.bead.tone = Tone::Evens;
        s.bead.icon = Icon::Smooth;
        s.ring = Some((Tone::Evens, Some(Icon::Smooth)));
    });
    add("sculpt-opposite-kept", &sculpt, &|s| {
        (s.bead.buttons[1].on, s.bead.buttons[1].kept) = (true, true);
        s.bead.tone = Tone::Takes;
        s.ring = Some((Tone::Takes, Some(Icon::Flip)));
        s.strip.mirror = true;
    });
    add("sculpt-opening", &sculpt, &|s| {
        s.bead.wait = Wait::Opening;
        s.age = 0.7;
    });
    add("sculpt-arriving", &sculpt, &|s| {
        s.fly = Some(pen_at(&stage));
        s.age = 0.09;
    });
    add("scrub-in-between", &sculpt, &|s| {
        s.strip = shape(0.78, 0.53, &[POSE], true);
    });
    add("scrub-two-samples", &sculpt, &|s| {
        s.strip = shape(0.78, 0.53, &[HALFWAY, POSE], false);
    });
    add("no-shape", &sculpt, &|s| {
        if let Subject::Shape(shape) = &mut s.strip.subject {
            (shape.exists, shape.scrub, shape.weight) = (false, None, 0.0);
            shape.name = "body_geo";
        }
    });
    add("no-pose", &sculpt, &|s| {
        if let Subject::Shape(shape) = &mut s.strip.subject {
            (shape.scrub, shape.weight) = (None, 0.0);
        }
    });
    add("refused", &sculpt, &|s| {
        s.strip = shape(0.52, 0.01, &[POSE], false);
        s.strip.refused = Some("too little here");
        s.bead.refused = true;
        s.ring = Some((Tone::Refused, None));
        let why = "shoulder_l_up_45 is at 0.01 here: too little to sculpt";
        s.notice = Some((why, true));
    });
    add("refused-long", &sculpt, &|s| {
        s.bead.refused = true;
        s.ring = None;
        let why = "body_geo is an instance of /World/Crowd/Prototypes/hero_a, whose layer \
                   the shot has locked, so the stroke cannot be written there";
        s.notice = Some((why, false));
    });
    add("weights-rest", &paint, &|_| {});
    add("weights-wiggle", &paint, &|s| {
        let ball = strip::places(&stage, &s.strip.subject).middle;
        let c = Vec2::new(
            (ball.min.x + ball.max.x) * 0.5 + 16.0,
            (ball.min.y + ball.max.y) * 0.5 - 4.0,
        );
        s.held = vec![c];
    });
    add("weights-locked-lines", &paint, &|s| {
        s.strip = weights(JointStrip {
            locked: true,
            view: View::Lines,
            ..joint()
        });
        s.strip.mirror = true;
        s.card = false;
        s.ring = Some((Tone::Refused, None));
    });
    add("weights-picking", &paint, &|s| {
        s.strip = weights(JointStrip {
            name: "elbow_l",
            hue: Rgba::new(0.65, 0.47, 0.9, 1.0),
            picking: true,
            view: View::All,
            ..joint()
        });
        s.held = vec![at.buttons[2]];
        s.bead.buttons[2].on = true;
        (s.card, s.ring) = (false, None);
    });
    out
}

/// Where the pen is in the pictures.
fn pen_at(stage: &Stage) -> Vec2 {
    Vec2::new(stage.pane.width() * 0.45, stage.pane.min.y + 290.0)
}

/// The widgets, as a tool holds them.
#[derive(Default)]
struct Widgets {
    bead: Bead,
    strip: Strip,
    ring: BrushRing,
    notice: Notice,
    outer: Vec<Vec2>,
    inner: Vec<Vec2>,
}

fn ellipse(at: Vec2, radius: f32) -> Vec<Vec2> {
    let round = |n| {
        let (s, c) = (n as f32 / 48.0 * std::f32::consts::TAU).sin_cos();
        let (x, y) = (c * radius, s * radius * 0.78);
        Vec2::new(at.x + x * 0.95 - y * 0.3, at.y + y * 0.95 + x * 0.3)
    };
    (0..=48).map(round).collect()
}

impl Widgets {
    fn of(scene: &Scene) -> Widgets {
        let at = pen_at(&scene.stage);
        let mut w = Widgets {
            outer: ellipse(at, scene.bead.size),
            inner: ellipse(at, scene.bead.size * 0.35),
            ..Widgets::default()
        };
        if let Some(from) = scene.fly {
            w.bead.arrive(from);
        }
        let mut left = scene.age;
        while left > 0.0 {
            w.step(1.0 / 120.0, scene);
            left -= 1.0 / 120.0;
        }
        if scene.names {
            w.bead.introduce();
        }
        if let Some((why, fixes)) = scene.notice {
            w.notice.say(why, fixes);
        }
        if let Some(first) = scene.held.first() {
            let mut touch = Touch {
                contact: (PointerDevice::Touch, 1),
                at: *first,
                time: 0.0,
            };
            let _ = w.bead.press(touch, &scene.stage);
            let _ = w.strip.press(touch, &scene.stage, &scene.strip);
            for at in &scene.held[1..] {
                touch.at = Vec2::new(first.x + 8.0, first.y);
                let _ = w.bead.moved(touch, &scene.stage, &scene.bead);
                touch.at = *at;
                let _ = w.bead.moved(touch, &scene.stage, &scene.bead);
            }
        }
        w
    }

    fn step(&mut self, dt: f32, scene: &Scene) {
        self.bead.step(dt, &scene.stage, &scene.bead);
        self.strip.step(dt, &scene.stage, &scene.strip);
        self.ring.step(dt, &scene.stage);
        self.notice.step(dt);
    }

    fn draw_ring(&self, list: &mut DrawList, scene: &Scene) {
        if let Some((tone, mode)) = scene.ring {
            let at = pen_at(&scene.stage);
            let state = RingState {
                reach: &self.outer,
                firm: &self.inner,
                centre: at,
                tone,
                mode,
                pulled_from: scene
                    .stage
                    .stroke
                    .map(|_| Vec2::new(at.x + 6.0, at.y + 34.0)),
            };
            self.ring.draw(list, &scene.stage, &state);
        }
    }

    fn draw_card(&self, list: &mut DrawList, scene: &Scene) {
        if scene.card {
            let row = |name, r, g, b, weight, painted| CardRow {
                name,
                hue: Rgba::new(r, g, b, 1.0),
                weight,
                painted,
            };
            let rows = [
                row("shoulderNoTwist_l", 0.87, 0.55, 0.47, 0.808, true),
                row("clavicle_trans_l", 0.5, 0.5, 0.9, 0.161, false),
                row("elbowTwist_l", 0.55, 0.85, 0.5, 0.027, false),
            ];
            let at = pen_at(&scene.stage);
            card::draw(list, &scene.stage, at, scene.bead.size, &rows);
        }
    }

    fn draw(&self, list: &mut DrawList, scene: &Scene) {
        self.draw_ring(list, scene);
        self.draw_card(list, scene);
        self.bead.draw(list, &scene.stage, &scene.bead);
        self.strip.draw(list, &scene.stage, &scene.strip);
        self.notice.draw(list, &scene.stage);
    }
}

/// The app's backdrop, or skin close up in a bright light with a fold.
fn background(size: (u32, u32), bright: bool) -> Image {
    let mut image = Image::new(size.0, size.1);
    raster::backdrop(&mut image);
    if !bright {
        return image;
    }
    for y in 0..size.1 {
        for x in 0..size.0 {
            let (u, v) = (x as f32 / size.0 as f32, y as f32 / size.1 as f32);
            let fold = (-((u - 0.2 - v * 0.15) * 18.0).powi(2)).exp() * 0.3;
            let light = 0.9 - 0.18 * u - fold + 0.05 * (v * 9.0).sin();
            let byte = |k: f32| ((light * k).clamp(0.0, 1.0) * 255.0) as u32;
            let at = (y * size.0 + x) as usize;
            image.pixels[at] = byte(1.0) << 16 | byte(0.99) << 8 | byte(0.98);
        }
    }
    image
}

/// The pucks' and the timeline's places, to see what the widgets clear.
fn surroundings(list: &mut DrawList, stage: &Stage, size: (u32, u32)) {
    let y = stage.pane.max.y - 30.0;
    for n in [0.0, 1.0, 2.0, 3.5, 4.5] {
        let at = Vec2::new(stage.pane.max.x - 30.0 - n * 44.0, y);
        list.disc(at, 18.0, theme::PANEL, layers::HUD);
    }
    let dark = Rgba::new(0.08, 0.09, 0.1, 1.0);
    let under = Rect::from_xywh(0.0, stage.pane.max.y, size.0 as f32, TIMELINE);
    list.rect(under, 0.0, dark, theme::NONE, layers::HUD);
}

fn save(folder: &str, name: &str, image: &Image) {
    let mut bytes = format!("P6\n{} {}\n255\n", image.width, image.height).into_bytes();
    for p in &image.pixels {
        bytes.extend([(p >> 16) as u8, (p >> 8) as u8, *p as u8]);
    }
    let path = format!("{folder}/{name}.ppm");
    if let Err(why) = std::fs::write(&path, bytes) {
        eprintln!("{path}: {why}");
    }
}

fn menu(stage: &Stage) -> MarkingMenu {
    let wedge = |icon, label| MenuItem::new("x", label).with_icon(icon);
    let even = [
        wedge(Icon::Flatten, "Flatten"),
        wedge(Icon::Fill, "Fill"),
        wedge(Icon::RelaxPoints, "Relax"),
        wedge(Icon::Scrape, "Scrape"),
        wedge(Icon::Sharpen, "Sharpen"),
    ];
    let ring = |icon, label| MenuItem::submenu("x", label, even.to_vec()).with_icon(icon);
    let items = vec![
        wedge(Icon::Grab, "Grab"),
        ring(Icon::Draw, "Build"),
        wedge(Icon::Clay, "Clay"),
        ring(Icon::Flatten, "Even"),
        wedge(Icon::Smooth, "Smooth"),
        ring(Icon::AmplifyShape, "Shape"),
        wedge(Icon::EraseShape, "Erase").refusing("Nothing to erase: the shape is at rest here"),
        ring(Icon::Nudge, "Move"),
    ];
    let mut menu = MarkingMenu::open(items, pen_at(stage)).sized_for(PointerDevice::Touch);
    menu.bounds = Some(stage.pane);
    menu.title = "shoulder_l_up_45".into();
    menu.set_rows(vec![
        MenuRow::header("Shapes here"),
        MenuRow::new("a", "shoulder_l_up_45")
            .weight(1.0)
            .detail("1.00"),
        MenuRow::new("b", "shoulder_l_up_0")
            .weight(0.35)
            .detail("0.35"),
        MenuRow::new("c", "New shape at this pose").with_icon(Icon::NewShape),
        MenuRow::new("d", "Put the brush away").with_icon(Icon::Cross),
    ]);
    menu
}

/// Every new icon, large and at the size a wedge draws it.
fn icons(list: &mut DrawList) {
    let all = [
        Icon::Grab,
        Icon::ElasticGrab,
        Icon::Thumb,
        Icon::SnakeHook,
        Icon::Nudge,
        Icon::Twist,
        Icon::Resize,
        Icon::Draw,
        Icon::Layer,
        Icon::Clay,
        Icon::Inflate,
        Icon::Blob,
        Icon::Crease,
        Icon::Pinch,
        Icon::Smooth,
        Icon::Flatten,
        Icon::Fill,
        Icon::Scrape,
        Icon::RelaxPoints,
        Icon::Sharpen,
        Icon::EraseShape,
        Icon::SmoothShape,
        Icon::AmplifyShape,
        Icon::CloneShape,
        Icon::Mask,
        Icon::Unmask,
        Icon::SmoothMask,
        Icon::WeightAdd,
        Icon::WeightTake,
        Icon::WeightSet,
        Icon::WeightScale,
        Icon::WeightAverage,
        Icon::WeightRamp,
        Icon::Flip,
        Icon::Pick,
        Icon::Mirror,
        Icon::Wiggle,
        Icon::GoToPose,
        Icon::Neutral,
        Icon::InBetween,
        Icon::Combine,
        Icon::HoldOn,
        Icon::NewShape,
        Icon::Copy,
        Icon::PasteAdd,
        Icon::PasteOver,
        Icon::Stray,
        Icon::Normalise,
        Icon::OneJoint,
        Icon::AllJoints,
        Icon::Contours,
        Icon::OtherHand,
        Icon::Rename,
    ];
    for (n, icon) in all.into_iter().enumerate() {
        let at = Vec2::new(
            70.0 + (n % 11) as f32 * 120.0,
            80.0 + (n / 11) as f32 * 150.0,
        );
        icon.draw(list, at, 56.0, theme::TEXT, 1);
        icon.draw(list, Vec2::new(at.x + 46.0, at.y), 22.0, theme::TEXT, 1);
        let name = format!("{icon:?}");
        list.text(Vec2::new(at.x - 28.0, at.y + 40.0), 12.0, SOFT, &name, 1);
    }
}

fn stage(size: (u32, u32), hand: Hand) -> Stage {
    Stage {
        pane: Rect::from_xywh(0.0, TOP, size.0 as f32, size.1 as f32 - TOP - TIMELINE),
        dock: Dock {
            hand,
            ..Dock::default()
        },
        open: true,
        menu: false,
        stroke: None,
        calm: false,
    }
}

/// Microseconds to do something, the median of many goes.
fn median(mut what: impl FnMut()) -> (f64, f64) {
    let mut goes: Vec<f64> = (0..4000)
        .map(|_| {
            let from = Instant::now();
            what();
            from.elapsed().as_secs_f64() * 1e6
        })
        .collect();
    goes.sort_by(f64::total_cmp);
    (goes[goes.len() / 2], goes[goes.len() * 99 / 100])
}

fn main() {
    let Some(folder) = std::env::args().nth(1) else {
        eprintln!("usage: studio_shots <folder>");
        std::process::exit(2);
    };
    if let Err(why) = std::fs::create_dir_all(&folder) {
        eprintln!("{folder}: {why}");
        std::process::exit(1);
    }
    for size in SIZES {
        for bright in [false, true] {
            let ground = background(size, bright);
            let tone = if bright { "bright" } else { "dark" };
            for hand in [Hand::Right, Hand::Left] {
                let stage = stage(size, hand);
                for (name, scene) in scenes(stage) {
                    // The other hand is a mirror of this one: four will do.
                    let few = ["sculpt-names", "sculpt-points", "weights-wiggle", "refused"];
                    if hand == Hand::Left && !few.contains(&name) {
                        continue;
                    }
                    let mut list = DrawList::default();
                    surroundings(&mut list, &stage, size);
                    Widgets::of(&scene).draw(&mut list, &scene);
                    let mut image = ground.clone();
                    raster::draw(&mut image, &list);
                    let side = if hand == Hand::Left { "-left" } else { "" };
                    save(&folder, &format!("{name}{side}-{}-{tone}", size.0), &image);
                }
            }
            let stage = stage(size, Hand::Right);
            for (name, to) in [("menu-pinned", None), ("menu-ring", Some((100.0, 100.0)))] {
                let mut menu = menu(&stage);
                let from = pen_at(&stage);
                menu.list_when_pinned = to.is_some();
                if let Some((x, y)) = to {
                    let position = Vec2::new(from.x + x, from.y + y);
                    menu.handle(&ovrig_input::Gesture::MenuTrack { position });
                } else {
                    let position = Vec2::new(from.x - 60.0, from.y);
                    menu.handle(&ovrig_input::Gesture::MenuRelease { position });
                }
                let mut list = DrawList::default();
                menu.draw(&mut list, layers::MENU);
                let mut image = ground.clone();
                raster::draw(&mut image, &list);
                save(&folder, &format!("{name}-{}-{tone}", size.0), &image);
            }
        }
    }
    let mut sheet = Image::new(1340, 800);
    raster::backdrop(&mut sheet);
    let mut list = DrawList::default();
    icons(&mut list);
    raster::draw(&mut sheet, &list);
    save(&folder, "icons", &sheet);

    println!("building, microseconds a frame (median, 99th in 100), and prims:");
    let stage = stage(SIZES[0], Hand::Right);
    let mut list = DrawList::default();
    for (name, scene) in scenes(stage) {
        let mut w = Widgets::of(&scene);
        let (mid, high) = median(|| {
            list.clear();
            w.step(1.0 / 120.0, &scene);
            w.draw(&mut list, &scene);
        });
        println!("  {name:22} {mid:6.1} {high:6.1}  {}", list.prims.len());
    }
    let mut all = scenes(stage);
    let at = all.iter().position(|(name, _)| *name == "weights-rest");
    let (_, scene) = all.swap_remove(at.unwrap_or(0));
    let w = Widgets::of(&scene);
    type Part<'a> = (&'a str, &'a dyn Fn(&mut DrawList));
    let parts: [Part<'_>; 4] = [
        ("bead", &|l| w.bead.draw(l, &scene.stage, &scene.bead)),
        ("strip", &|l| w.strip.draw(l, &scene.stage, &scene.strip)),
        ("ring", &|l| w.draw_ring(l, &scene)),
        ("card", &|l| w.draw_card(l, &scene)),
    ];
    for (name, part) in parts {
        let (mid, high) = median(|| {
            list.clear();
            part(&mut list);
        });
        println!("  {name:22} {mid:6.1} {high:6.1}  {}", list.prims.len());
    }
}
