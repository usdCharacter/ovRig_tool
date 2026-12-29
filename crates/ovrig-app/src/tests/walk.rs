//! Random work with the brushes, done twice: with the strokes kept in the
//! hand as the app keeps them, and with each written at pen up. The stage
//! has to end the same, and all of it has to be there to take back.

use super::*;
use ovrig_types::Vec2;
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

/// One thing the user does.
#[derive(Clone, Debug)]
enum Act {
    /// A brush and its size, from a point of the mesh, and how far in pixels.
    Stroke(&'static str, u32, f64, [f32; 2]),
    /// One the stage will not take, which is then left out.
    Refused([f32; 2]),
    Undo,
    Redo,
    /// These shapes of the list.
    Shapes(Vec<usize>),
    /// To the shape's pose or to rest.
    Go(bool),
    Save,
    /// To another workspace and back, where the work is taken up again.
    Away,
    /// Put down and taken up.
    Down,
}

/// What a walk goes over.
struct Ground {
    name: &'static str,
    opener: Opener,
    body: &'static str,
    shapes: &'static [&'static str],
    brushes: &'static [&'static str],
    /// It can be had to take no stroke.
    refuses: bool,
    /// How far two numbers that say the same are apart.
    within: f32,
}

/// Numbers that are the same for a seed on every machine.
struct Dice(u64);

impl Dice {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }

    fn part(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }
}

fn acts(ground: &Ground, seed: u64) -> Vec<Act> {
    let mut dice = Dice(seed);
    let far = |dice: &mut Dice| {
        let one = |dice: &mut Dice| 60.0 * dice.part() as f32 - 30.0;
        [one(dice), one(dice)]
    };
    let many = 6 + dice.below(14);
    let mut acts = Vec::new();
    while acts.len() < many {
        acts.push(match dice.below(20) {
            9 if ground.refuses => Act::Refused(far(&mut dice)),
            0..=9 => {
                let brush = ground.brushes[dice.below(ground.brushes.len())];
                let size = 20 + 10 * dice.below(8) as u32;
                Act::Stroke(brush, size, dice.part(), far(&mut dice))
            }
            10..=12 => Act::Undo,
            13 => Act::Redo,
            14 | 15 => {
                let first = dice.below(ground.shapes.len());
                let mut taken = vec![first];
                taken
                    .extend((0..ground.shapes.len()).filter(|n| *n != first && dice.below(2) == 0));
                Act::Shapes(taken)
            }
            16 => Act::Go(dice.below(3) > 0),
            17 => Act::Save,
            18 => Act::Away,
            _ => Act::Down,
        });
    }
    acts
}

/// What a scene without an engine is told between frames: the hit under every
/// pointer, and whether it takes strokes.
#[derive(Clone)]
struct Reins {
    under: Arc<Mutex<Option<ovrig_types::MeshHit>>>,
    refuses: Arc<AtomicBool>,
}

/// Those of each scene just opened, by its file: an opener is a plain
/// function and has no other way to hand them over.
static REINS: Mutex<Vec<(String, Reins)>> = Mutex::new(Vec::new());

/// Where a stroke begins.
struct Spot {
    pixel: Vec2,
    hit: ovrig_types::MeshHit,
}

struct Walk<'a> {
    app: App,
    dir: std::path::PathBuf,
    ground: &'a Ground,
    reins: Option<Reins>,
    /// What the stage had when it was opened.
    opened: Stage,
    /// Each stroke is written at pen up.
    at_once: bool,
    /// What came of each act, in words.
    log: Vec<String>,
}

/// The offsets a shape has on the stage, by sample and point.
type Stage = BTreeMap<(String, u32), [f32; 3]>;

impl<'a> Walk<'a> {
    fn new(ground: &'a Ground, seed: u64, at_once: bool) -> Walk<'a> {
        let name = format!("walk_{}_{seed}_{at_once}", ground.name);
        let (app, dir) = started_app_by(&name, ground.opener);
        let mine = dir.file_name().unwrap().to_string_lossy().into_owned();
        let mut all = REINS.lock().unwrap();
        let reins = all.iter().position(|(layer, _)| layer.contains(&mine));
        let reins = reins.map(|n| all.swap_remove(n).1);
        drop(all);
        let mut walk = Walk {
            app,
            dir,
            ground,
            reins,
            opened: Stage::new(),
            at_once,
            log: Vec::new(),
        };
        walk.rest();
        walk.opened = walk.stage();
        for name in ["Other", "Third"] {
            if ground.shapes.contains(&name) {
                walk.take(&[ground.shapes[0]]);
                walk.do_(&format!("studio.shape.new {name}"));
                walk.rest();
            }
        }
        walk.take(&[ground.shapes[0]]);
        walk
    }

    /// An undo may have taken away what a command is about: that is said.
    fn do_(&mut self, command: &str) {
        if let Err(error) = self.app.command(command) {
            self.log.push(error.message);
        }
    }

    fn frame(&mut self) {
        self.app.frame(self.app.clock + 0.016, 0.016).unwrap();
    }

    fn said(&self) -> String {
        self.app.host.describe("studio").unwrap_or_default()
    }

    /// Frames until nothing is on its way.
    fn rest(&mut self) {
        let began = std::time::Instant::now();
        let mut calm = 0;
        while calm < 6 {
            self.frame();
            let said = self.said();
            let on_its_way = [
                "state=making",
                "way=moving",
                "state=preparing",
                "pose=finding",
            ];
            let still = !self.app.busy()
                && !self.app.session.unsettled()
                && self.app.held.is_empty()
                && !self.app.scene.compiling()
                && self.app.session.untried().is_none()
                && file_says(&self.app, "job=none")
                && !on_its_way.iter().any(|word| said.contains(word));
            calm = if still { calm + 1 } else { 0 };
            if !still {
                std::thread::yield_now();
            }
            let long = began.elapsed().as_secs() >= 20;
            assert!(!long, "never at rest: {said} {:?}", self.log);
        }
    }

    /// The mesh's point so far along, as it is shown, and the pixel it is at.
    fn spot(&mut self, along: f64) -> Spot {
        let body = self.app.scene.path_id(self.ground.body).unwrap();
        let shown = self.app.shown_points();
        let shown = shown.into_iter().find(|(id, _)| *id == body);
        let points = match shown {
            Some((_, points)) => points.as_chunks::<3>().0.to_vec(),
            None => self.app.scene.mesh_points(body),
        };
        let point = ((points.len() - 1) as f64 * along) as usize;
        let at = points[point].map(f64::from);
        let pixel = self.app.viewport.view().project(at);
        // The body of a scene with reins is under every pointer.
        let anywhere = self.reins.as_ref().map(|_| Vec2::new(900.0, 200.0));
        Spot {
            pixel: anywhere.or(pixel).unwrap(),
            hit: ovrig_types::MeshHit {
                mesh: body,
                face: 0,
                point: point as u32,
                edge: [0, 1],
                position: at,
                distance: 1.0,
            },
        }
    }

    /// Puts the pointer there. Returns where that is.
    fn aim(&mut self, spot: &Spot) -> Vec2 {
        if let Some(reins) = &self.reins {
            *reins.under.lock().unwrap() = Some(spot.hit);
        }
        spot.pixel
    }

    /// Has shapes in hand from the wheel, as when nothing is.
    fn take(&mut self, names: &[&str]) {
        let spot = self.spot(0.4);
        let at = self.aim(&spot);
        open_menu(&mut self.app, at);
        self.do_(&format!("studio.shape.select {}", names.join(" ")));
        self.app.viewport.close_menu();
        self.rest();
    }

    /// A stroke. Returns whether one was drawn.
    fn draw(&mut self, from: Vec2, by: [f32; 2]) -> bool {
        mouse(&mut self.app, PointerPhase::Down, (from.x, from.y), false);
        let at = |n: usize| {
            let part = n as f32 / 4.0;
            (from.x + by[0] * part, from.y + by[1] * part)
        };
        let mut drawn = false;
        for n in 1..=4 {
            mouse(&mut self.app, PointerPhase::Move, at(n), false);
            self.frame();
            drawn |= self.said().contains("stroke=yes");
        }
        mouse(&mut self.app, PointerPhase::Up, at(4), false);
        if self.at_once {
            self.app.session.write_run();
        }
        self.frame();
        drawn
    }

    fn step(&mut self, act: &Act, spot: &Spot) {
        let came = match act {
            Act::Stroke(brush, size, _, by) => {
                self.do_(&format!("studio.sculpt.{brush}"));
                self.do_(&format!("studio.size {size}"));
                let from = self.aim(spot);
                // The picture before what was written came back is the hand's.
                self.rest();
                format!("drawn {}", self.draw(from, *by))
            }
            Act::Refused(by) => {
                let from = self.aim(spot);
                let refuses = self.reins.as_ref().unwrap().refuses.clone();
                refuses.store(true, Ordering::Relaxed);
                let drawn = self.draw(from, *by);
                self.rest();
                refuses.store(false, Ordering::Relaxed);
                self.app.session.leave_out();
                self.rest();
                assert_eq!(
                    self.app.session.unwritten(),
                    self.in_hand(),
                    "{:?}",
                    self.log
                );
                format!("drawn {drawn}")
            }
            Act::Undo => {
                assert!(self.app.key(&KeyChord::ctrl("z")).unwrap());
                String::new()
            }
            Act::Redo => {
                self.app.session.redo();
                String::new()
            }
            Act::Shapes(which) => {
                let names: Vec<&str> = which.iter().map(|n| self.ground.shapes[*n]).collect();
                self.do_(&format!("studio.shape.select {}", names.join(" ")));
                String::new()
            }
            Act::Go(there) => {
                self.do_(["studio.shape.neutral", "studio.shape.go"][usize::from(*there)]);
                String::new()
            }
            Act::Save => {
                self.do_("file.save");
                self.rest();
                assert!(!unsaved(&mut self.app), "saved with strokes in the hand");
                String::new()
            }
            Act::Away => {
                self.do_("workspace.animate");
                self.frame();
                self.do_("workspace.rig.rig");
                self.rest();
                self.do_("studio.resume");
                String::new()
            }
            Act::Down => {
                self.do_("studio.close");
                self.frame();
                self.do_("studio.resume");
                String::new()
            }
        };
        self.rest();
        let history = &self.app.session.history;
        let steps: Vec<&str> = history.done().map(|(_, label)| label).collect();
        self.log.push(format!("{act:?}: {came} {steps:?}"));
    }

    fn in_hand(&self) -> usize {
        self.app.session.run().map_or(0, |run| run.done().len())
    }

    /// What the shapes have on the stage.
    fn stage(&mut self) -> Stage {
        let body = self.app.scene.path_id(self.ground.body).unwrap();
        let mover = self.app.scene.shape_movers(body)[0];
        let mut stage = Stage::new();
        for shape in self.app.scene.shapes(mover) {
            for (n, sample) in shape.samples.iter().enumerate() {
                let of = self.app.scene.shape_deltas(sample.prim).unwrap_or_default();
                for (point, by) in of.points.iter().zip(&of.offsets) {
                    if by.iter().any(|v| *v != 0.0) {
                        stage.insert((format!("{}/{n}", shape.name), *point), *by);
                    }
                }
            }
        }
        stage
    }

    /// Every step taken back, and then put back.
    fn there_and_back(&mut self) -> (Stage, Stage) {
        let steps = self.app.session.history.undo_depth();
        for _ in 0..steps {
            self.app.session.undo();
            self.app.wait_for_commits().unwrap();
        }
        let none = self.stage();
        for _ in 0..steps {
            self.app.session.redo();
            self.app.wait_for_commits().unwrap();
        }
        (none, self.stage())
    }
}

impl Drop for Walk<'_> {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// How far two stages are apart where they are the most.
fn apart(a: &Stage, b: &Stage) -> f32 {
    let gap = |a: &Stage, b: &Stage| {
        let of = |(key, v): (&(String, u32), &[f32; 3])| {
            let other = b.get(key).copied().unwrap_or_default();
            (0..3).map(|k| (v[k] - other[k]).abs()).fold(0.0, f32::max)
        };
        a.iter().map(of).fold(0.0, f32::max)
    };
    gap(a, b).max(gap(b, a))
}

/// Walks one seed both ways. Returns how many strokes were drawn.
fn walk(ground: &Ground, seed: u64) -> usize {
    let acts = acts(ground, seed);
    let mut kept = Walk::new(ground, seed, false);
    let mut each = Walk::new(ground, seed, true);
    let within = ground.within;
    for act in &acts {
        // Both draw at the same pixels, whatever a point is off by.
        let spot = kept.spot(match act {
            Act::Stroke(_, _, along, _) => *along,
            _ => 0.5,
        });
        kept.step(act, &spot);
        each.step(act, &spot);
        let log = (kept.log.last(), each.log.last());
        assert_eq!(log.0, log.1, "seed {seed}: {:#?}", kept.log);
    }
    for walk in [&mut kept, &mut each] {
        walk.do_("studio.close");
        walk.rest();
        assert_eq!(walk.app.session.unwritten(), 0, "seed {seed}");
    }
    let (a, b) = (kept.stage(), each.stage());
    let gap = apart(&a, &b);
    assert!(
        gap <= within,
        "seed {seed}: {gap} apart after {:#?}",
        kept.log
    );
    let (none, all) = kept.there_and_back();
    let gap = apart(&all, &a);
    assert!(
        gap <= within,
        "seed {seed}: {gap} apart, all put back after {:#?}",
        kept.log
    );
    let steps = kept.app.session.history.undo_depth();
    assert_eq!(steps, each.app.session.history.undo_depth(), "seed {seed}");
    let gap = apart(&none, &kept.opened);
    assert!(
        gap <= within,
        "seed {seed}: {gap} left after {:#?}",
        kept.log
    );
    kept.log
        .iter()
        .filter(|line| line.contains("drawn true"))
        .count()
}

/// Walks many seeds, or the one in `OVRIG_WALK`.
fn walk_all(ground: &Ground, seeds: u64) {
    let one = std::env::var("OVRIG_WALK").ok();
    if let Some(seed) = one.and_then(|n| n.parse().ok()) {
        walk(ground, seed);
        return;
    }
    // Most of a walk is waiting for the workers of its two apps.
    let next = std::sync::atomic::AtomicU64::new(0);
    let some = || {
        let seed = || Some(next.fetch_add(1, Ordering::Relaxed)).filter(|n| *n < seeds);
        std::iter::from_fn(seed)
            .map(|n| walk(ground, n))
            .sum::<usize>()
    };
    let drawn: usize = std::thread::scope(|scope| {
        let hands: Vec<_> = (0..4).map(|_| scope.spawn(some)).collect();
        hands.into_iter().map(|hand| hand.join().unwrap()).sum()
    });
    assert!(drawn as u64 > 2 * seeds, "{drawn} strokes");
}

fn null(layer: &str) -> Result<Box<dyn Scene + Send>> {
    let mut scene = over_the_body(layer)?;
    let reins = Reins {
        under: scene.mesh_under(),
        refuses: Arc::default(),
    };
    scene.refuses = Some(reins.refuses.clone());
    REINS.lock().unwrap().push((layer.into(), reins));
    Ok(Box::new(scene))
}

#[test]
fn strokes_kept_in_the_hand_end_as_if_each_was_written_at_pen_up() {
    let ground = Ground {
        name: "null",
        opener: null,
        body: "/Model/Body",
        shapes: &["ElbowBulge_L", "Other", "Third"],
        brushes: &["grab", "inflate", "smooth", "erase_delta"],
        refuses: true,
        within: 1e-3,
    };
    walk_all(&ground, 300);
}

/// The same on a rig, with the engine and every brush it has.
#[cfg(feature = "native-scene")]
#[test]
fn strokes_kept_in_the_hand_end_on_a_rig_as_if_each_was_written_at_pen_up() {
    fn strip(layer: &str) -> Result<Box<dyn Scene + Send>> {
        std::fs::write(layer, include_str!("strip.usda")).unwrap();
        Ok(Box::new(ovrig_scene::NativeScene::open(layer)?))
    }
    let ground = Ground {
        name: "rig",
        opener: strip,
        body: "/Asset/Strip",
        shapes: &["Bend", "Bump", "Lift"],
        #[rustfmt::skip]
        brushes: &[
            "grab", "elastic_grab", "draw", "inflate", "layer", "blob", "crease", "pinch", "clay",
            "flatten", "relax", "smooth", "sharpen", "erase_delta", "smooth_delta", "amplify_delta",
        ],
        refuses: false,
        within: 5e-3,
    };
    walk_all(&ground, 300);
}
