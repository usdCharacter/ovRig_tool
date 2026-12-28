//! What an act costs a character without the app: from the edit to the deformed
//! points, as notes on other tools count it.
//!
//!     cargo run --release -p ovrig-scene --features native --example act_times
//!         -- LAYER MESH [body] [TIMES]
//!
//! With `body` only the mesh's skin and blend shapes are on, and the rest of the
//! rig is not evaluated. Prints a line an act, `act NAME: do P50 / P95 / WORST,
//! undo ..., redo ...`, in milliseconds; the first of each is left out.
//! `tools/speed_gate.py --points` holds them against their budgets.

use ovrig_core::{Command, Transaction};
use ovrig_scene::{NativeScene, Scene};
use ovrig_types::{PathId, Result, Shape, ShapeEdit, SkinEdit};
use std::sync::Arc;
use std::time::Instant;

/// The poses of the acts on 1, 5 and 20 shapes.
const POSES: [&str; 20] = [
    "shoulder_l_up_45",
    "elbow_l_forward_90",
    "thigh_l_forward_90",
    "wrist_l_up_90",
    "knee_l_back_90",
    "ankle_l_down_90",
    "ankle_l_in_55",
    "ankle_l_out_55",
    "ankle_l_up_55",
    "clavicle_l_back_50",
    "clavicle_l_down_25",
    "clavicle_l_forward_50",
    "clavicle_l_up_50",
    "elbow_l_forward_150",
    "knee_l_back_130",
    "knee_l_forward_40",
    "shoulder_l_back_135",
    "shoulder_l_down_135",
    "shoulder_l_down_90",
    "shoulder_l_forward_135",
];
/// Joints to act on: the first alone, then all.
const JOINTS: usize = 20;

type Failure = Box<dyn std::error::Error>;

fn spread(mut all: Vec<f64>) -> String {
    all.remove(0);
    all.sort_by(f64::total_cmp);
    let at = |q: f64| all[((all.len() - 1) as f64 * q).round() as usize];
    format!("{:.1} / {:.1} / {:.1}", at(0.5), at(0.95), at(1.0))
}

struct Bench {
    scene: NativeScene,
    mesh: PathId,
    times: usize,
}

impl Bench {
    /// Runs `step` until the points are there.
    fn time(&mut self, step: impl FnOnce(&mut NativeScene) -> Result<()>) -> Result<f64> {
        let began = Instant::now();
        step(&mut self.scene)?;
        self.scene.take_pose();
        let took = began.elapsed().as_secs_f64() * 1e3;
        // What the app gets ready behind the hand.
        if let Some(ahead) = self.scene.shapes_ahead(self.mesh) {
            ahead();
        }
        Ok(took)
    }

    fn act(&mut self, name: &str, times: usize, command: &Command) {
        let edit = Transaction {
            label: name.to_string(),
            commands: vec![command.clone()],
        };
        let mut all: [Vec<f64>; 3] = Default::default();
        for _ in 0..=times {
            let round = (|| {
                Ok::<_, ovrig_types::Error>([
                    self.time(|s| s.apply(&edit))?,
                    self.time(|s| s.undo())?,
                    self.time(|s| s.redo())?,
                ])
            })();
            match round {
                Ok(round) => (all.iter_mut().zip(round)).for_each(|(to, ms)| to.push(ms)),
                Err(error) => return println!("act {name}: refused, {error}"),
            }
            if let Err(error) = self.time(|s| s.undo()) {
                return println!("act {name}: not undone, {error}");
            }
        }
        let [does, undo, redo] = all.map(spread);
        println!("act {name}: do {does}, undo {undo}, redo {redo}");
    }
}

fn main() -> std::result::Result<(), Failure> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [layer, mesh, rest @ ..] = args.as_slice() else {
        return Err("act_times LAYER MESH [body] [TIMES]".into());
    };
    let body = rest.iter().any(|a| a == "body");
    let times = rest.iter().find_map(|a| a.parse().ok()).unwrap_or(12);
    let mut scene = NativeScene::open(layer)?;
    scene.take_pose();
    let mesh = scene.path_id(mesh)?;
    let skin = |s: &mut NativeScene, m| s.skin_layout(m).is_some_and(|l| l.influence_count > 0);
    let blend = scene.shape_mover(mesh).ok_or("no blend shapes")?;
    let deformers = scene.deformers();
    let skin = (deformers.iter())
        .find(|d| d.mesh == mesh && skin(&mut scene, d.mover))
        .ok_or("no skin")?
        .mover;
    if body {
        let off: Vec<_> = (deformers.iter())
            .filter(|d| d.enabled && d.mover != skin && d.mover != blend)
            .map(|d| (d.mover, false))
            .collect();
        scene.set_deformers_enabled(&off)?;
        println!("{} deformers off", off.len());
        scene.take_pose().ok_or("no pose with the others off")?;
    }
    let shapes = scene.shapes(blend);
    let named = |scene: &NativeScene, name: &str| -> std::result::Result<Shape, Failure> {
        let its = |s: &&Shape| {
            let path = scene.path_text(s.prim).unwrap_or_default();
            path.rsplit('/').next() == Some(name)
        };
        Ok((shapes.iter().find(its))
            .ok_or(format!("no shape {name}"))?
            .clone())
    };
    let set: Vec<Shape> = (POSES.iter())
        .map(|name| named(&scene, name))
        .collect::<std::result::Result<_, _>>()?;
    let pose = set[0].driver.ok_or("its first pose drives nothing")?;
    let mut b = Bench { scene, mesh, times };

    // The rig stands where the first pose is, as for the hand.
    let go = |amount| Command::Shape(ShapeEdit::GoToPose { pose, amount });
    b.scene.settle(&|| false);
    b.act("go", times.min(6), &go(1.0));
    let to = Transaction {
        label: "go".into(),
        commands: vec![go(1.0)],
    };
    b.time(|s| s.apply(&to))?;
    b.act("neutral", times.min(6), &go(0.0));

    let samples =
        |n: usize| -> Vec<PathId> { set[..n].iter().map(|s| s.samples[0].prim).collect() };
    for n in [1, 5, 20] {
        let samples = samples(n);
        let mut acts = vec![
            (
                "clear",
                ShapeEdit::Clear {
                    points: Default::default(),
                    samples: samples.clone(),
                },
            ),
            (
                "scale",
                ShapeEdit::Scale {
                    points: Default::default(),
                    samples: samples.clone(),
                    factor: 1.1,
                },
            ),
            (
                "prune",
                ShapeEdit::Prune {
                    samples: samples.clone(),
                    tolerance: 0.01,
                },
            ),
        ];
        let mut across = Vec::new();
        for shape in &set[..n] {
            let to = shape
                .partner
                .and_then(|p| shapes.iter().find(|s| s.prim == p));
            across.push((shape.samples[0].prim, to.map(|s| s.samples[0].prim)));
        }
        acts.push((
            "mirror",
            ShapeEdit::Mirror {
                samples: across,
                axis: 0,
                flip: false,
                from_positive: true,
            },
        ));
        let began = Instant::now();
        let clips: Vec<_> = (samples.iter())
            .map(|s| b.scene.shape_deltas(*s).map(Arc::new).ok_or("no offsets"))
            .collect::<std::result::Result<_, _>>()?;
        println!("copy {n}: {:.1}", began.elapsed().as_secs_f64() * 1e3);
        // Each gets the next one's, so that something changes.
        let paste = (samples.iter().enumerate())
            .map(|(i, s)| (*s, clips[(i + 1) % n].clone()))
            .collect();
        acts.push((
            "paste",
            ShapeEdit::Paste {
                points: Default::default(),
                samples: paste,
                add: n == 1,
            },
        ));
        for (name, edit) in acts {
            b.act(&format!("{name}_{n}"), times, &Command::Shape(edit));
        }
    }

    let at = |scene: &mut NativeScene| scene.skin_layout(skin).map_or(0, |l| l.influence_count);
    let count = at(&mut b.scene).min(400);
    // Those that have weight, spread over the list.
    let weighty: Vec<u32> = (0..count)
        .filter(|i| {
            let clip = b.scene.skin_clip(skin, &[*i]);
            clip.is_some_and(|c| c != Default::default())
        })
        .take(JOINTS)
        .collect();
    for n in [1, JOINTS.min(weighty.len())] {
        let influences = weighty[..n].to_vec();
        for (name, edit) in [
            ("remove", SkinEdit::Remove),
            ("prune", SkinEdit::Prune { tolerance: 0.05 }),
            (
                "smooth",
                SkinEdit::Smooth {
                    strength: 1.0,
                    iterations: 3,
                },
            ),
        ] {
            let command = Command::Skin {
                mover: skin,
                influences: influences.clone(),
                locked: vec![],
                edit,
            };
            b.act(&format!("joints_{name}_{n}"), times, &command);
        }
    }

    // These have the rig compiled again: one after the first is enough.
    let few = b.times.min(1);
    let prims = |n: usize| -> Vec<PathId> { set[..n].iter().map(|s| s.prim).collect() };
    for (name, edit) in [
        (
            "new_shape",
            ShapeEdit::CreateAtPose {
                mesh,
                driver: None,
                name: "Timed".into(),
            },
        ),
        (
            "duplicate_1",
            ShapeEdit::Duplicate {
                shapes: vec![(prims(1)[0], "Timed".into())],
            },
        ),
        (
            "combine_2",
            ShapeEdit::Create {
                mesh,
                name: "Timed".into(),
                shapes: prims(2),
                minimum: false,
            },
        ),
        ("delete_1", ShapeEdit::Remove { prims: prims(1) }),
        (
            "off_1",
            ShapeEdit::Turn {
                shapes: prims(1),
                on: false,
            },
        ),
    ] {
        b.act(name, few, &Command::Shape(edit));
    }
    for (name, mover) in [("deformer_shapes", blend), ("deformer_skin", skin)] {
        let mut all = [Vec::new(), Vec::new()];
        for _ in 0..=few {
            for (to, on) in all.iter_mut().zip([false, true]) {
                to.push(b.time(|s| s.set_deformers_enabled(&[(mover, on)]))?);
            }
        }
        let [off, on] = all.map(spread);
        println!("act {name}: do {off}, undo {on}, redo {off}");
    }
    Ok(())
}
