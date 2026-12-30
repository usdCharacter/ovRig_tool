//! The first ray at a mesh finds its search tree made.

use super::*;
use ovrig_core::{Command, Transaction};

use ovrig_scene::NativeScene;
use ovrig_types::math;

/// Meshes that are large and small, near and far, in a touch scope and not,
/// and none where the ray cast while the scene settles goes.
fn stage() -> (String, Vec<(&'static str, math::Vec3)>) {
    let meshes = vec![
        ("Body", [4.0, 0.0, 0.0], 1.0),
        ("Button", [4.0, 3.0, 0.0], 0.001),
        ("Far", [90000.0, 50.0, -70000.0], 2.0),
        ("Behind", [0.0, 0.0, -500.0], 1.0),
        ("Prop", [-7.0, 2.0, 9.0], 0.5),
    ];
    let mut text = String::from("#usda 1.0\n");
    for (name, at, size) in &meshes {
        text += &format!(
            "def Mesh \"{name}\"\n{{\n    \
             double3 xformOp:translate = ({}, {}, {})\n    \
             uniform token[] xformOpOrder = [\"xformOp:translate\"]\n    \
             int[] faceVertexCounts = [4]\n    \
             int[] faceVertexIndices = [0, 1, 2, 3]\n    \
             point3f[] points = [(-{size}, 0, -{size}), (-{size}, 0, {size}), \
             ({size}, 0, {size}), ({size}, 0, -{size})]\n}}\n",
            at[0], at[1], at[2]
        );
    }
    text += "def Scope \"Rig\"\n{\n    def RigExecTouchRegions \"Touch\"\n    {\n        \
             rel rigExec:touch:mesh = </Body>\n        \
             def RigExecTouchRegion \"Front\"\n        {\n            \
             uniform token rigExec:touch:elementType = \"face\"\n            \
             uniform int[] rigExec:touch:faces = [0]\n        }\n    }\n}\n";
    let at = meshes.into_iter().map(|(name, at, _)| (name, at)).collect();
    (text, at)
}

#[test]
fn once_the_scene_has_settled_the_first_ray_at_any_mesh_makes_no_tree() {
    let dir = std::env::temp_dir().join(format!("ovrig_app_trees_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let layer = dir.join("trees.usda");
    let (text, meshes) = stage();
    std::fs::write(&layer, text).unwrap();
    let mut scene = NativeScene::open(layer.to_str().unwrap()).unwrap();
    let count = meshes.len() as u32;
    let trees = scene.touch_trees();
    assert_eq!((trees.meshes, trees.ready), (count, 0), "nothing asked yet");
    for round in ["opened", "edited"] {
        scene.settle(&|| false);
        let trees = scene.touch_trees();
        assert_eq!((trees.meshes, trees.ready), (count, count), "{round}");
        for (name, at) in &meshes {
            let above = math::add(*at, [0.0, 0.5, 0.0]);
            let mesh = scene.path_id(&format!("/{name}")).ok();
            let hit = scene.mesh_cast(above, [0.0, -1.0, 0.0]);
            assert_eq!(hit.map(|hit| hit.mesh), mesh, "{round}: {name}");
            let touched = scene.touch_cast(above, [0.0, -1.0, 0.0]);
            assert_eq!(touched.is_some(), *name == "Body", "{round}: {name}");
            assert_eq!(scene.touch_trees(), trees, "{round}: {name}");
        }
        // Another prim has the meshes read again.
        let more = Command::DefinePrim {
            path: "/More".into(),
            type_name: "Xform".into(),
        };
        scene
            .apply(&Transaction {
                label: "More".into(),
                commands: vec![more],
            })
            .unwrap();
    }
    drop(scene);
    let _ = std::fs::remove_dir_all(&dir);
}
