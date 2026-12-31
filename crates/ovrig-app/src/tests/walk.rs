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
    /// The mesh itself.
    Itself,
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
    /// The mesh's own points are worked on too.
    itself: bool,
    /// It can be had to take no stroke.
    refuses: bool,
    /// How far two numbers that say the same are apart.
    within: f32,
    /// How long it may take to come to rest.
    patience: std::time::Duration,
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
            14 | 15 if ground.itself && dice.below(2) == 0 => Act::Itself,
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

/// The offsets a shape has on the stage, by sample and point, and the mesh's
/// own points.
type Stage = BTreeMap<(String, u32), [f32; 3]>;

impl<'a> Walk<'a> {
    fn new(ground: &'a Ground, seed: &str, at_once: bool) -> Walk<'a> {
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
        // Openers write the file they open: that was nobody else.
        for file in walk.app.scene.file_layers() {
            walk.app.session.stamps.written(&file.path);
        }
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
                "state=opening",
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
            let long = began.elapsed() >= self.ground.patience;
            assert!(!long, "never at rest: {said} {:?}", self.log);
        }
    }

    /// The mesh's point so far along, as it is shown, and a pixel on it. That
    /// is within a triangle: whether one of a point of the outline is on the
    /// mesh is for the last digit to say.
    fn spot(&mut self, along: f64) -> Spot {
        let body = self.app.scene.path_id(self.ground.body).unwrap();
        let shown = self.app.shown_points();
        let shown = shown.into_iter().find(|(id, _)| *id == body);
        let points = match shown {
            Some((_, points)) => points.as_chunks::<3>().0.to_vec(),
            None => self.app.scene.mesh_points(body),
        };
        let point = ((points.len() - 1) as f64 * along) as usize;
        let mut at = points[point].map(f64::from);
        if let Some(faces) = self.app.scene.mesh_topology(body) {
            let quads = faces.indices.as_chunks::<4>().0;
            let quad = quads[((quads.len() - 1) as f64 * along) as usize];
            let corner = |n: usize, k: usize| f64::from(points[quad[n] as usize][k]);
            at = [0, 1, 2].map(|k| (0..3).map(|n| corner(n, k)).sum::<f64>() / 3.0);
        }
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
            Act::Itself => {
                self.do_("studio.sculpt.itself");
                String::new()
            }
            Act::Go(there) => {
                self.do_(["studio.shape.neutral", "studio.shape.go"][usize::from(*there)]);
                String::new()
            }
            Act::Save => {
                self.do_("file.save");
                self.rest();
                let asked = self.app.host.describe("file").unwrap_or_default();
                assert!(!unsaved(&mut self.app), "nothing is unsaved: {asked}");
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
        let own = format!("{}.points", self.ground.body);
        let own = self.app.scene.path_id(&own).unwrap();
        let own = self.app.scene.attribute_value(own).unwrap_or_default();
        for (n, at) in own.as_chunks::<3>().0.iter().enumerate() {
            stage.insert(("itself".into(), n as u32), at.map(|v| v as f32));
        }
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
        let more = self.app.scene.undo();
        assert!(more.is_err(), "the stage has a step more: {:#?}", self.log);
        for _ in 0..steps {
            self.app.session.redo();
            self.app.wait_for_commits().unwrap();
        }
        let all = self.stage();
        let known = self.app.session.history.redo_depth();
        let more = (0..).take_while(|_| self.app.scene.redo().is_ok()).count();
        assert_eq!(more, known, "steps to put back: {:#?}", self.log);
        (none, all)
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

/// Does these acts both ways. Returns how many strokes were drawn.
fn walk(ground: &Ground, seed: &str, acts: &[Act]) -> usize {
    let mut kept = Walk::new(ground, seed, false);
    let mut each = Walk::new(ground, seed, true);
    let within = ground.within;
    for act in acts {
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
/// `failed` are walks that went wrong once. They are written out, so that they
/// stay what they were when the dice or the brushes change.
fn walk_all(ground: &Ground, failed: &[(&str, Vec<Act>)], seeds: u64) {
    let one = std::env::var("OVRIG_WALK").ok();
    if let Some(seed) = one.and_then(|n| n.parse::<u64>().ok()) {
        walk(ground, &seed.to_string(), &acts(ground, seed));
        return;
    }
    for (name, acts) in failed {
        walk(ground, name, acts);
    }
    // Most of a walk is waiting for the workers of its two apps.
    let next = std::sync::atomic::AtomicU64::new(0);
    let some = || {
        let seed = || Some(next.fetch_add(1, Ordering::Relaxed)).filter(|n| *n < seeds);
        std::iter::from_fn(seed)
            .map(|n| walk(ground, &n.to_string(), &acts(ground, n)))
            .sum::<usize>()
    };
    let drawn: usize = std::thread::scope(|scope| {
        let hands: Vec<_> = (0..4).map(|_| scope.spawn(some)).collect();
        hands.into_iter().map(|hand| hand.join().unwrap()).sum()
    });
    assert!(drawn as u64 > 2 * seeds, "{drawn} strokes");
}

/// A brush on each shape's own offsets while strokes were in the hand: its
/// stroke was lost.
fn eraser_on_several() -> Vec<Act> {
    vec![
        Act::Stroke("inflate", 90, 0.216, [8.2, -21.9]),
        Act::Undo,
        Act::Stroke("smooth", 60, 0.712, [-1.2, -9.8]),
        Act::Undo,
        Act::Away,
        Act::Undo,
        Act::Save,
        Act::Stroke("inflate", 40, 0.936, [10.2, -18.5]),
        Act::Stroke("inflate", 60, 0.121, [8.5, 22.3]),
        Act::Refused([13.5, -18.7]),
        Act::Stroke("erase_delta", 40, 0.473, [10.2, -7.3]),
        Act::Stroke("erase_delta", 20, 0.707, [21.4, -11.0]),
        Act::Down,
        Act::Shapes(vec![1, 0, 2]),
        Act::Stroke("erase_delta", 30, 0.54, [-5.1, -4.3]),
    ]
}

/// The same with a stroke taken back before it.
fn eraser_after_undo() -> Vec<Act> {
    vec![
        Act::Undo,
        Act::Shapes(vec![1, 0, 2]),
        Act::Save,
        Act::Undo,
        Act::Stroke("grab", 70, 0.155, [1.7, 5.0]),
        Act::Undo,
        Act::Down,
        Act::Stroke("grab", 30, 0.825, [-0.3, 28.9]),
        Act::Redo,
        Act::Shapes(vec![2, 1]),
        Act::Stroke("grab", 60, 0.493, [-15.2, -10.7]),
        Act::Undo,
        Act::Stroke("erase_delta", 40, 0.267, [-20.0, 5.2]),
        Act::Stroke("grab", 80, 0.16, [25.9, 21.7]),
    ]
}

/// The only stroke in the hand was refused and stayed on the mesh.
fn only_one_refused() -> Vec<Act> {
    vec![
        Act::Refused([-26.0, 0.2]),
        Act::Stroke("erase_delta", 40, 0.081, [-11.1, -6.9]),
        Act::Stroke("inflate", 50, 0.391, [-25.5, 14.3]),
        Act::Go(true),
        Act::Shapes(vec![2, 0, 1]),
        Act::Stroke("smooth", 40, 0.711, [9.7, 22.4]),
        Act::Down,
        Act::Refused([7.9, 14.8]),
        Act::Stroke("smooth", 20, 0.441, [26.6, 4.7]),
        Act::Down,
        Act::Refused([7.9, -6.0]),
    ]
}

/// A redo after a refused stroke put back on the stage what the history no
/// longer had.
fn redo_after_refused() -> Vec<Act> {
    vec![
        Act::Stroke("grab", 60, 0.89, [-17.1, -22.7]),
        Act::Save,
        Act::Undo,
        Act::Refused([-18.7, 23.9]),
        Act::Redo,
    ]
}

/// In the hand it was gone for good.
fn redo_in_hand_after_refused() -> Vec<Act> {
    vec![
        Act::Stroke("grab", 60, 0.89, [-17.1, -22.7]),
        Act::Undo,
        Act::Refused([-18.7, 23.9]),
        Act::Redo,
    ]
}

/// Long strokes on two shapes: the two walks once began them at other points.
#[cfg(feature = "native-scene")]
fn one_place_for_both() -> Vec<Act> {
    vec![
        Act::Save,
        Act::Save,
        Act::Undo,
        Act::Undo,
        Act::Stroke("clay", 80, 0.61, [27.9, 5.3]),
        Act::Stroke("inflate", 80, 0.686, [-7.1, -13.1]),
        Act::Shapes(vec![2, 0]),
        Act::Stroke("relax", 90, 0.314, [9.7, -20.6]),
        Act::Stroke("relax", 30, 0.021, [-29.6, 27.7]),
        Act::Stroke("inflate", 30, 0.691, [28.1, 13.4]),
        Act::Stroke("crease", 30, 0.172, [6.0, -5.6]),
        Act::Stroke("grab", 50, 0.324, [-9.9, -27.7]),
        Act::Stroke("inflate", 80, 0.248, [2.1, -14.1]),
        Act::Stroke("flatten", 50, 0.86, [-0.4, -11.7]),
        Act::Save,
    ]
}

/// The next stroke began at a pixel of the outline of what a blob folded over.
#[cfg(feature = "native-scene")]
fn begun_on_the_outline() -> Vec<Act> {
    vec![
        Act::Stroke("draw", 80, 0.852, [-21.9, -4.3]),
        Act::Shapes(vec![2]),
        Act::Shapes(vec![0, 1, 2]),
        Act::Undo,
        Act::Stroke("blob", 90, 0.55, [-5.3, -21.5]),
        Act::Stroke("sharpen", 50, 0.509, [-16.7, -20.0]),
        Act::Shapes(vec![2, 0]),
        Act::Stroke("elastic_grab", 90, 0.538, [-5.8, 15.0]),
        Act::Stroke("smooth_delta", 80, 0.793, [-21.6, -4.8]),
        Act::Shapes(vec![1, 2]),
        Act::Stroke("crease", 90, 0.26, [9.2, -21.7]),
        Act::Stroke("grab", 20, 0.575, [-22.0, -14.7]),
        Act::Down,
        Act::Stroke("sharpen", 50, 0.788, [-16.0, -12.9]),
        Act::Stroke("flatten", 50, 0.856, [-20.7, -11.2]),
        Act::Down,
        Act::Undo,
        Act::Stroke("elastic_grab", 80, 0.179, [19.5, 10.4]),
    ]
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

fn plain() -> Ground {
    Ground {
        name: "null",
        opener: null,
        body: "/Model/Body",
        shapes: &["ElbowBulge_L", "Other", "Third"],
        brushes: &["grab", "inflate", "smooth", "erase_delta"],
        itself: false,
        refuses: true,
        within: 1e-3,
        patience: std::time::Duration::from_secs(20),
    }
}

#[test]
fn strokes_kept_in_the_hand_end_as_if_each_was_written_at_pen_up() {
    let ground = plain();
    let failed = [
        ("eraser_on_several", eraser_on_several()),
        ("eraser_after_undo", eraser_after_undo()),
        ("only_one_refused", only_one_refused()),
        ("redo_after_refused", redo_after_refused()),
        ("redo_in_hand_after_refused", redo_in_hand_after_refused()),
    ];
    walk_all(&ground, &failed, 300);
}

/// The same on a rig, with the engine and every brush it has.
#[cfg(feature = "native-scene")]
fn rig() -> Ground {
    fn strip(layer: &str) -> Result<Box<dyn Scene + Send>> {
        std::fs::write(layer, include_str!("strip.usda")).unwrap();
        Ok(Box::new(ovrig_scene::NativeScene::open(layer)?))
    }
    Ground {
        name: "rig",
        opener: strip,
        body: "/Asset/Strip",
        shapes: &["Bend", "Bump", "Lift"],
        #[rustfmt::skip]
        brushes: &[
            "grab", "elastic_grab", "draw", "inflate", "layer", "blob", "crease", "pinch", "clay",
            "flatten", "relax", "smooth", "sharpen", "erase_delta", "smooth_delta", "amplify_delta",
        ],
        itself: false,
        refuses: false,
        within: 5e-3,
        // How a shape stands is found again and again, up to 8 s apart, while
        // other walks edit: they share one lock, as one app's scenes do.
        patience: std::time::Duration::from_secs(90),
    }
}

/// One of the walks on a rig at a time. Every edit of one has the others' work
/// aside begin again, and three at once on a small machine never came to rest.
#[cfg(feature = "native-scene")]
fn alone() -> std::sync::MutexGuard<'static, ()> {
    static RIGS: Mutex<()> = Mutex::new(());
    // One that failed says so by itself.
    RIGS.lock().unwrap_or_else(|failed| failed.into_inner())
}

#[cfg(feature = "native-scene")]
#[test]
fn strokes_kept_in_the_hand_end_on_a_rig_as_if_each_was_written_at_pen_up() {
    let _alone = alone();
    let ground = rig();
    let failed = [
        ("one_place_for_both", one_place_for_both()),
        ("begun_on_the_outline", begun_on_the_outline()),
    ];
    walk_all(&ground, &failed, 300);
}

/// The same with strokes on the mesh's own points between them.
#[test]
fn strokes_on_the_mesh_itself_end_as_if_each_was_written_at_pen_up() {
    let ground = Ground {
        name: "null_itself",
        itself: true,
        ..plain()
    };
    walk_all(&ground, &[], 100);
}

#[cfg(feature = "native-scene")]
#[test]
fn strokes_on_the_mesh_itself_end_on_a_rig_as_if_each_was_written_at_pen_up() {
    let _alone = alone();
    let ground = Ground {
        name: "rig_itself",
        itself: true,
        ..rig()
    };
    let failed = [("begun_on_what_was_drawn", begun_on_what_was_drawn())];
    walk_all(&ground, &failed, 300);
}

/// Of a strip that the rig bends, its own points: the second stroke once began
/// where the first was drawn, and not where the rig put it.
#[cfg(feature = "native-scene")]
fn begun_on_what_was_drawn() -> Vec<Act> {
    vec![
        Act::Itself,
        Act::Stroke("crease", 80, 0.585, [-29.8, -26.5]),
        Act::Stroke("smooth", 60, 0.554, [-3.7, -22.4]),
    ]
}

/// And of one that the rig leaves as it is, until a shape has offsets. Its own
/// strokes stay in the hand.
#[cfg(feature = "native-scene")]
#[test]
fn strokes_on_a_mesh_at_rest_end_on_a_rig_as_if_each_was_written_at_pen_up() {
    let _alone = alone();
    fn straight(layer: &str) -> Result<Box<dyn Scene + Send>> {
        let strip = include_str!("strip.usda");
        let bent = "double avars:rz = 90";
        assert!(strip.contains(bent));
        std::fs::write(layer, strip.replace(bent, "double avars:rz = 0")).unwrap();
        Ok(Box::new(ovrig_scene::NativeScene::open(layer)?))
    }
    let ground = Ground {
        name: "rig_at_rest",
        opener: straight,
        itself: true,
        ..rig()
    };
    walk_all(&ground, &[], 300);
}
