//! The brush widgets' words and buttons read over the brightest scene. The
//! test is here because it needs the overlay and the rasteriser both.

use ovrig_overlay::studio::*;
use ovrig_overlay::{theme, Icon};
use ovrig_render::raster::{self, Image};
use ovrig_types::draw::{DrawList, PrimKind};
use ovrig_types::{Rect, Rgba, Vec2};

/// The contrast of a colour with a pixel, as WCAG 2 measures it.
fn contrast(ink: Rgba, under: [u8; 3]) -> f32 {
    let linear = |v: f32| {
        if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    let light = |c: [f32; 3]| {
        let [r, g, b] = c.map(linear);
        0.2126 * r + 0.7152 * g + 0.0722 * b
    };
    let a = light([ink.r, ink.g, ink.b]);
    let b = light(under.map(|v| f32::from(v) / 255.0));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

/// Every text of `list` with the least contrast it has with what is under
/// it, over white.
fn words(list: &DrawList) -> Vec<(String, Rgba, f32)> {
    let mut bare = list.clone();
    bare.prims.retain(|p| p.kind != PrimKind::Text);
    let mut image = Image::new(1366, 1024);
    image.pixels.fill(0x00ff_ffff);
    raster::draw(&mut image, &bare);
    // Not the halo behind a word, which is no word.
    let texts = list
        .prims
        .iter()
        .filter(|p| p.kind == PrimKind::Text && p.fill != theme::HALO);
    texts
        .map(|p| {
            let [x, y, w, h] = p.bounds;
            let mut least = f32::MAX;
            for row in (y as u32 + 2)..(y + h) as u32 - 1 {
                for column in x as u32..(x + w) as u32 {
                    least = least.min(contrast(p.fill, image.rgb(column, row)));
                }
            }
            let (from, to) = (p.first as usize, (p.first + p.count) as usize);
            (list.text[from..to].to_string(), p.fill, least)
        })
        .collect()
}

fn stage() -> Stage {
    Stage {
        pane: Rect::from_xywh(0.0, 14.0, 1366.0, 914.0),
        dock: Dock::default(),
        open: true,
        menu: false,
        stroke: None,
        calm: true,
    }
}

fn check(list: &DrawList) {
    let all = words(list);
    assert!(!all.is_empty());
    for (word, ink, least) in all {
        // What is being worked on as plainly as print, the rest as WCAG
        // asks of any text.
        let name = ink == theme::TEXT && word.starts_with("shoulder");
        let need = if name { 7.0 } else { 4.5 };
        assert!(least >= need, "{word:?} is {least:.1}:1 over white");
    }
}

#[test]
fn words_read_over_white() {
    let stage = stage();
    let button = |on| BeadButton {
        icon: Icon::Smooth,
        label: "Smooth",
        on,
        kept: on,
    };
    let state = BeadState {
        icon: Icon::Grab,
        size: 46.0,
        strength: 0.5,
        tone: Tone::Adds,
        buttons: [button(true), button(false), button(false)],
        wait: Wait::None,
        refused: false,
    };
    let mut bead = Bead::default();
    bead.step(0.1, &stage, &state);
    bead.introduce();
    let mut list = DrawList::default();
    bead.draw(&mut list, &stage, &state);
    check(&list);

    let shape = |exists, refused| StripState {
        subject: Subject::Shape(ShapeStrip {
            name: "shoulder_l_up_45",
            exists,
            weight: 0.5,
            before: false,
            held: false,
            scrub: exists.then_some(Scrubber {
                curve: &[0.0, 0.5, 1.0],
                samples: &[],
                into: 0,
                at: 0.5,
                in_between: Some(0.5),
            }),
            group: None,
            pointing: false,
            points: 0,
        }),
        mirror: exists,
        refused,
        waits: false,
        list: false,
        hidden: 0,
    };
    let joint = StripState {
        subject: Subject::Joint(JointStrip {
            name: "shoulder_l",
            hue: theme::TEXT,
            points: 952,
            partner: None,
            locked: true,
            picking: false,
            view: View::All,
            group: None,
            locks: 0,
        }),
        mirror: false,
        refused: None,
        waits: false,
        list: false,
        hidden: 0,
    };
    for state in [
        shape(true, None),
        shape(true, Some("too little here")),
        shape(false, None),
        joint,
    ] {
        let mut strip = Strip::default();
        strip.step(0.1, &stage, &state);
        let mut list = DrawList::default();
        strip.draw(&mut list, &stage, &state);
        check(&list);
    }

    let mut notice = Notice::default();
    notice.say("too little to sculpt", true);
    let mut list = DrawList::default();
    notice.draw(&mut list, &stage);
    check(&list);

    let row = |painted| CardRow {
        name: "shoulder_l",
        hue: theme::TEXT,
        weight: 0.5,
        painted,
    };
    let mut list = DrawList::default();
    let at = Vec2::new(700.0, 500.0);
    card::draw(&mut list, &stage, at, 46.0, &[row(true), row(false)]);
    check(&list);
}
