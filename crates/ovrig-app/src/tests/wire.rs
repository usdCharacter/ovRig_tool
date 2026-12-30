//! A wire has its place along the curve only for the points its weight lists:
//! painting others, and a wire whose places do not fit its weight.

use super::*;
use ovrig_core::{Command, Transaction};
use ovrig_scene::NativeScene;
use ovrig_types::{PathId, WeightEdit};

const WIRE: &str = "/Asset/Rig/Movers/Wire";
const WEIGHT: &str = "/Asset/Rig/Weights/Painted";
const PAINTED: [f32; 12] = [
    0.0, 0.0, 0.5, 0.0, 0.25, 1.0, 0.75, 0.5, 0.125, 0.0, 0.0, 0.0,
];

fn weight(scene: &mut dyn Scene, edit: WeightEdit) -> Transaction {
    let node = (edit != WeightEdit::Bind).then(|| scene.path_id(WEIGHT).unwrap());
    Transaction {
        label: "Weight".into(),
        commands: vec![Command::Weight {
            mover: scene.path_id(WIRE).unwrap(),
            node,
            edit,
        }],
    }
}

fn rest(scene: &mut dyn Scene, value: f64) -> Transaction {
    let attribute = scene.path_id(&format!("{WEIGHT}.rigExec:defaultWeight"));
    Transaction {
        label: "Rest".into(),
        commands: vec![Command::SetValues {
            attribute: attribute.unwrap(),
            time: f64::NAN,
            values: vec![value],
        }],
    }
}

fn strip(scene: &mut dyn Scene) -> PathId {
    scene.path_id("/Asset/Strip").unwrap()
}

/// The scene's text as the stage writes it: a checkout may have given the
/// file the line ends of its system.
fn written() -> String {
    include_str!("wire.usda").replace("\r\n", "\n")
}

/// The scene as it is written, its wire not bound to anything.
fn unbound(layer: &str) -> Result<Box<dyn Scene + Send>> {
    std::fs::write(layer, written()).unwrap();
    Ok(Box::new(NativeScene::open(layer)?))
}

fn bound(layer: &str) -> Result<Box<dyn Scene + Send>> {
    let mut scene = unbound(layer)?;
    let bind = weight(scene.as_mut(), WeightEdit::Bind);
    scene.apply(&bind)?;
    scene.save_layers(&[layer.to_string()])?;
    drop(scene);
    Ok(Box::new(NativeScene::open(layer)?))
}

fn folder(name: &str) -> (std::path::PathBuf, String) {
    let dir = std::env::temp_dir().join(format!("ovrig_wire_{name}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let layer = dir.join("shot.usda").to_string_lossy().replace('\\', "/");
    (dir, layer)
}

fn saved(scene: &mut dyn Scene, layer: &str) -> String {
    scene.save_layers(&[layer.to_string()]).unwrap();
    std::fs::read_to_string(layer).unwrap()
}

#[test]
fn a_stroke_past_a_wires_points_is_one_step_there_and_back() {
    let (dir, layer) = folder("stroke");
    let mut scene = bound(&layer).unwrap();
    let mesh = strip(scene.as_mut());
    let before = (scene.mesh_points(mesh), saved(scene.as_mut(), &layer));
    let stroke = weight(scene.as_mut(), WeightEdit::Values(PAINTED.to_vec()));
    scene.apply(&stroke).unwrap();
    let after = (scene.mesh_points(mesh), saved(scene.as_mut(), &layer));
    for at in [2, 6, 8] {
        assert_ne!(before.0[at], after.0[at], "point {at} follows its weight");
    }
    for at in [0, 1, 3, 4, 5, 7, 9, 10, 11] {
        assert_eq!(before.0[at], after.0[at], "point {at} was not painted");
    }

    for _ in 0..2 {
        scene.undo().unwrap();
        assert_eq!(scene.mesh_points(mesh), before.0);
        assert_eq!(saved(scene.as_mut(), &layer), before.1);
        scene.redo().unwrap();
        assert_eq!(scene.mesh_points(mesh), after.0);
        assert_eq!(saved(scene.as_mut(), &layer), after.1);
    }
    drop(scene);
    let mut again = NativeScene::open(&layer).unwrap();
    let mesh = strip(&mut again);
    assert_eq!(again.mesh_points(mesh), after.0);
    drop(again);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn an_edit_a_wire_does_not_run_with_is_not_kept() {
    let (dir, layer) = folder("refused");
    let mut scene = bound(&layer).unwrap();
    let mesh = strip(scene.as_mut());
    let before = (scene.mesh_points(mesh), saved(scene.as_mut(), &layer));
    // Compiled beside the hand, as the app does. The rest of the weight
    // reaches points the wire has no place for, which leaves the wire out
    // alone: the rig runs on without it.
    scene.evaluate_later();
    let inside = vec![(4, 0.5), (5, 1.0), (6, 1.0), (7, 0.5)];
    let mut edit = weight(
        scene.as_mut(),
        WeightEdit::Sparse {
            points: inside,
            rest: 0.0,
        },
    );
    edit.commands.extend(rest(scene.as_mut(), 0.5).commands);
    scene.apply(&edit).unwrap();
    scene.compile();
    let back = scene.compiled().expect("it was taken back");
    assert_eq!(back.steps, 1);
    assert!(back.why.contains("do without Wire"), "{}", back.why);
    assert_eq!(scene.mesh_points(mesh), before.0);
    assert_eq!(saved(scene.as_mut(), &layer), before.1);
    drop(scene);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_weight_taken_out_comes_back_with_the_wires_places() {
    let (dir, layer) = folder("remove");
    let mut scene = bound(&layer).unwrap();
    let mesh = strip(scene.as_mut());
    let before = (scene.mesh_points(mesh), saved(scene.as_mut(), &layer));
    let remove = weight(scene.as_mut(), WeightEdit::Remove);
    scene.apply(&remove).unwrap();
    assert_eq!(scene.bad_rig(), None);
    let after = (scene.mesh_points(mesh), saved(scene.as_mut(), &layer));
    // The whole mesh follows the wire, with places for all of it, and those
    // are held outside of the rig.
    assert_ne!(after.0[0], before.0[0]);
    for _ in 0..2 {
        scene.undo().unwrap();
        assert_eq!(scene.mesh_points(mesh), before.0);
        assert_eq!(saved(scene.as_mut(), &layer), before.1);
        scene.redo().unwrap();
        assert_eq!(scene.mesh_points(mesh), after.0);
        assert_eq!(saved(scene.as_mut(), &layer), after.1);
    }
    drop(scene);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_wire_that_does_not_fit_its_weight_is_bound_again() {
    let (dir, layer) = folder("bind");
    let mut scene = unbound(&layer).unwrap();
    let mesh = strip(scene.as_mut());
    let points = scene.mesh_points(mesh);
    // It was so when the file was opened, which is told of too.
    let wire = scene.path_id(WIRE).unwrap();
    let bad = scene.bad_rig().unwrap();
    assert_eq!(bad.fault, RigFault::Mover { mover: wire });
    let before = (points, saved(scene.as_mut(), &layer));
    let bind = weight(scene.as_mut(), WeightEdit::Bind);
    scene.apply(&bind).unwrap();
    assert_eq!(scene.bad_rig(), None);
    let after = scene.mesh_points(mesh);
    assert_ne!(before.0[5], after[5]);
    assert_eq!(before.0[0], after[0]);
    scene.undo().unwrap();
    assert_eq!(scene.mesh_points(mesh), before.0);
    assert_eq!(saved(scene.as_mut(), &layer), before.1);
    assert!(scene.bad_rig().is_some());
    scene.redo().unwrap();
    assert_eq!(scene.mesh_points(mesh), after);
    drop(scene);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_wire_an_edit_broke_says_why_until_it_is_mended() {
    let (mut app, dir) = started_app_by("bad_wire", bound);
    let frames = |app: &mut App, count| {
        for _ in 0..count {
            app.frame(app.clock + 1.0 / 60.0, 1.0 / 60.0).unwrap();
            app.wait_for_commits().unwrap();
        }
    };
    frames(&mut app, 30);
    assert_eq!(app.notice(), None);
    let layer = app.scene.file_layers().remove(0).path;
    let mut other = NativeScene::open(&layer).unwrap();
    other.evaluate_later();
    // Now it reaches points it has no place for.
    let broken = rest(&mut other, 0.5);
    other.apply(&broken).unwrap();
    frames(&mut app, 6);
    let said = app.notice().unwrap_or_default().to_string();
    assert!(
        said.starts_with("Wire: The rig does without it. "),
        "{said}"
    );
    assert!(!said.contains("warning"), "{said}");
    let mended = rest(&mut other, 0.0);
    other.apply(&mended).unwrap();
    frames(&mut app, 6);
    assert_eq!(app.notice(), None);
    drop(app);
    drop(other);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_strict_weights_rest_goes_from_nothing_to_one() {
    let (dir, layer) = folder("range");
    let mut scene = bound(&layer).unwrap();
    let range = |scene: &mut dyn Scene| {
        let attribute = scene.path_id(&format!("{WEIGHT}.rigExec:defaultWeight"));
        let info = scene.value_info(attribute.unwrap()).unwrap();
        (info.low, info.high, info.strict)
    };
    assert_eq!(range(scene.as_mut()), (Some(0.0), Some(1.0), true));
    drop(scene);
    let clamped = std::fs::read_to_string(&layer).unwrap().replacen(
        "uniform token rigExec:representation",
        "uniform token rigExec:rangePolicy = \"clamp\"\n                uniform token rigExec:representation",
        1,
    );
    std::fs::write(&layer, clamped).unwrap();
    let mut scene = NativeScene::open(&layer).unwrap();
    assert_eq!(range(&mut scene), (None, None, false));
    drop(scene);
    let _ = std::fs::remove_dir_all(dir);
}
