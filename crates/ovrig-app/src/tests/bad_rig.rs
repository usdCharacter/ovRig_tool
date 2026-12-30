//! What is said while a mesh does not follow its rig, and how it goes away.

use super::*;
use ovrig_core::{Command, Transaction};
use ovrig_scene::NativeScene;

const STAND: &str = "so the mesh doesn't follow the rig until";

fn strip(layer: &str) -> Result<Box<dyn Scene + Send>> {
    std::fs::write(layer, include_str!("strip.usda")).unwrap();
    Ok(Box::new(NativeScene::open(layer)?))
}

fn frames(app: &mut App, seconds: f64) {
    for _ in 0..(seconds * 60.0) as u32 {
        app.frame(app.clock + 1.0 / 60.0, 1.0 / 60.0).unwrap();
        app.wait_for_commits().unwrap();
    }
}

fn numbers(attribute: ovrig_types::PathId, at: &[u32], value: f64) -> Transaction {
    Transaction {
        label: "Numbers".into(),
        commands: vec![Command::SetElements {
            attribute,
            time: f64::NAN,
            elements: at.to_vec(),
            values: vec![value; at.len()],
        }],
    }
}

/// The strip in the app, and in a scene of somebody else's that writes what
/// the engine leaves the skin out for.
fn beside_another(name: &str) -> (App, NativeScene, std::path::PathBuf) {
    let (mut app, dir) = started_app_by(name, strip);
    frames(&mut app, 0.5);
    let mut layers = app.scene.file_layers().into_iter();
    let layer = layers.find(|l| l.root).unwrap().path;
    let mut other = NativeScene::open(&layer).unwrap();
    other.evaluate_later();
    (app, other, dir)
}

fn close(app: App, other: NativeScene, dir: &std::path::Path) {
    drop(app);
    drop(other);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_skin_an_edit_broke_says_why_until_it_is_mended() {
    let (mut app, mut other, dir) = beside_another("bad_rig");
    assert_eq!(app.notice(), None);
    let weights = other
        .path_id("/Asset/Rig/Skin.rigExec:jointWeights")
        .unwrap();
    // Two of the first point's and one of the third's.
    other.apply(&numbers(weights, &[0, 1, 4], -0.5)).unwrap();
    frames(&mut app, 0.1);
    let said = format!("Strip: 2 points have invalid skin weights, {STAND} they are fixed");
    assert_eq!(app.notice(), Some(said.as_str()));

    // It stays, and gives way to what else there is to say.
    frames(&mut app, NOTICE_SECONDS * 2.0);
    assert_eq!(app.notice(), Some(said.as_str()));
    app.note("No such thing");
    frames(&mut app, 0.1);
    assert_eq!(app.notice(), Some("No such thing"));
    frames(&mut app, NOTICE_SECONDS * 2.0);
    assert_eq!(app.notice(), Some(said.as_str()));

    other.apply(&numbers(weights, &[0, 4], 1.0)).unwrap();
    frames(&mut app, 0.1);
    let said = format!("Strip: 1 point has invalid skin weights, {STAND} they are fixed");
    assert_eq!(app.notice(), Some(said.as_str()));
    other.apply(&numbers(weights, &[1], 0.0)).unwrap();
    frames(&mut app, 0.1);
    assert_eq!(app.notice(), None);
    assert!(app.scene.bad_rig().is_none());
    close(app, other, &dir);
}

#[test]
fn joints_a_skin_does_not_have_are_told_of_too() {
    let (mut app, mut other, dir) = beside_another("bad_joints");
    let joints = other
        .path_id("/Asset/Rig/Skin.rigExec:jointIndices")
        .unwrap();
    other.apply(&numbers(joints, &[6], 9.0)).unwrap();
    frames(&mut app, 0.1);
    let said = "Strip: 1 point is bound to joints the skin doesn't have, \
                so the mesh doesn't follow the rig";
    assert_eq!(app.notice(), Some(said));
    other.apply(&numbers(joints, &[6], 0.0)).unwrap();
    frames(&mut app, 0.1);
    assert_eq!(app.notice(), None);
    close(app, other, &dir);
}

/// The engine leaves such a skin out, and the rest of the rig moves.
#[test]
fn a_file_with_a_skin_that_is_left_out_says_so() {
    fn short(layer: &str) -> Result<Box<dyn Scene + Send>> {
        let strip = include_str!("strip.usda");
        let list = "float[] rigExec:jointWeights = [1, 0, ";
        assert!(strip.contains(list));
        let short = strip.replacen(list, "float[] rigExec:jointWeights = [", 1);
        std::fs::write(layer, short).unwrap();
        Ok(Box::new(NativeScene::open(layer)?))
    }
    let (mut app, dir) = started_app_by("bad_count", short);
    frames(&mut app, 0.5);
    let said = "Strip: the skin weights don't fit the number of points, \
                so the mesh doesn't follow the rig";
    assert_eq!(app.notice(), Some(said));
    drop(app);
    let _ = std::fs::remove_dir_all(dir);
}
