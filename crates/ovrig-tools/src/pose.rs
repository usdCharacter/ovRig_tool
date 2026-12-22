//! What the marking menu and the hotkeys do to the pose of every selected
//! control at once: key it, put its transforms back to rest, zero it, and
//! select the controls on the other side. The usdview plugin's Selection
//! ring had the same four.
//!
//! Replaces: the Selection ring's handlers in markingMenuUI.

use crate::avar::{current, takes_edits, write};
use crate::picker::zero_controls;
use ovrig_core::{Command, SelectMode, Session, Transaction, WORKING};
use ovrig_scene::Scene;
use ovrig_types::{ChannelKind, ChannelType, PathId, Result, RigRole};
use std::collections::HashSet;

/// Every prim an animator poses: the stage's controls, then its rigs'
/// joints.
pub fn posed_prims(scene: &mut dyn Scene) -> Vec<PathId> {
    let mut prims = scene.controls(PathId::INVALID);
    for rig in scene.rigs() {
        let joints = scene.movers(rig).into_iter();
        prims.extend(joints.filter(|m| m.role == RigRole::Joint).map(|m| m.prim));
    }
    prims
}

/// The selected controls and joints. With none, says so of `what`, which
/// there is nothing to do to.
fn selected(scene: &mut dyn Scene, session: &mut Session, what: &str) -> Vec<PathId> {
    let posed = posed_prims(scene);
    let picked: Vec<PathId> = session
        .selection
        .items()
        .iter()
        .copied()
        .filter(|p| posed.contains(p) || scene.control_frame(*p).is_ok())
        .collect();
    if picked.is_empty() {
        session.said = Some(if scene.rigs().is_empty() {
            format!("Nothing to {what}: this file has no rig")
        } else {
            format!("Nothing to {what}: select a control first")
        });
    }
    picked
}

/// The last part of a prim's path.
pub(crate) fn leaf(scene: &dyn Scene, prim: PathId) -> String {
    let path = scene.path_text(prim).unwrap_or_default();
    path.rsplit('/').next().unwrap_or("control").to_string()
}

/// One control's name, or how many there are.
pub(crate) fn who(scene: &dyn Scene, prims: &[PathId]) -> String {
    match prims {
        [one] => leaf(scene, *one),
        many => format!("{} controls", many.len()),
    }
}

/// From how many values on, setting them together takes a big rig long
/// enough to build again that the tool says it is at work.
const MANY: usize = 50;

/// Leaves the edit of a pose for the scene to take away from the thread that
/// draws, and says that it will take a while where it sets that much.
pub(crate) fn commit(session: &mut Session, label: String, commands: Vec<Command>) {
    if commands.len() >= MANY {
        session.said = Some(WORKING.into());
    }
    session.commit(Transaction { label, commands }, false);
}

/// Keys every pose channel of the selected controls at the current time, at
/// the value it shows, as one undo step: the transforms, and with them an
/// IK/FK dial, a space, a foot roll and the rig's own dials, so the frame
/// holds the whole pose. Config channels, channels a mover writes, switches
/// and values that are not numbers are left out.
pub fn key(scene: &mut dyn Scene, session: &mut Session) {
    let time = session.time();
    let prims = selected(scene, session, "key");
    let mut keyed = HashSet::new();
    let mut commands = Vec::new();
    for prim in &prims {
        for channel in scene.channels(*prim) {
            if !takes_edits(&channel) || channel.value_type == ChannelType::Bool {
                continue;
            }
            // A dial that is a proxy is keyed on its source, once.
            let source = scene.avar_source(channel.attribute);
            if !keyed.insert(source) {
                continue;
            }
            commands.push(Command::SetValues {
                attribute: source,
                time,
                values: vec![current(scene, &channel)],
            });
        }
    }
    if commands.is_empty() {
        return;
    }
    commit(session, format!("Key {}", who(scene, &prims)), commands);
}

/// Puts the selected controls' translates, rotates and scales back to rest,
/// keyed at the current time when animating, as one undo step. Their other
/// dials stay: going back to rest does not switch a limb to FK.
pub fn reset(scene: &mut dyn Scene, session: &mut Session) {
    let prims = selected(scene, session, "reset");
    if prims.is_empty() {
        return;
    }
    let mut values = Vec::new();
    for prim in &prims {
        for channel in scene.channels(*prim) {
            let transform = matches!(
                channel.kind,
                ChannelKind::Translate | ChannelKind::Rotate | ChannelKind::Scale
            );
            if transform && takes_edits(&channel) {
                values.push((scene.avar_source(channel.attribute), channel.fallback));
            }
        }
    }
    let name = who(scene, &prims);
    if !write(scene, session, &values, format!("Reset {name} to rest")) {
        session.said = Some(format!("{name}: at rest already"));
    }
}

/// Clears every pose channel of the selected controls back to what the rig
/// says, keys and all, as one undo step, as the picker's Zero Ctrls does.
/// Nothing selected zeroes nothing here, where that button takes the rig.
pub fn zero(scene: &mut dyn Scene, session: &mut Session) -> Result<()> {
    if selected(scene, session, "zero").is_empty() {
        return Ok(());
    }
    let zeroed = zero_controls(scene, session, PathId::INVALID)?;
    session.said = Some(zeroed.text());
    Ok(())
}

/// The name on the other side of `name`, or `None` for one with no side in
/// it. The first marker found is swapped, once: `L_Arm` to `R_Arm`,
/// `eye_l_def` to `eye_r_def`.
pub fn counterpart_name(name: &str) -> Option<String> {
    const SIDES: [(&str, &str); 4] = [("L", "R"), ("R", "L"), ("l", "r"), ("r", "l")];
    const WORDS: [(&str, &str); 4] = [
        ("Left", "Right"),
        ("Right", "Left"),
        ("left", "right"),
        ("right", "left"),
    ];
    let start = |(from, to): &(&str, &str)| {
        let rest = name.strip_prefix(from)?.strip_prefix('_')?;
        Some(format!("{to}_{rest}"))
    };
    let middle = |(from, to): &(&str, &str)| {
        let (before, after) = name.split_once(&format!("_{from}_"))?;
        Some(format!("{before}_{to}_{after}"))
    };
    let end = |(from, to): &(&str, &str)| {
        let rest = name.strip_suffix(from)?.strip_suffix('_')?;
        Some(format!("{rest}_{to}"))
    };
    let word = |(from, to): &(&str, &str)| Some(format!("{to}{}", name.strip_prefix(from)?));
    SIDES
        .iter()
        .find_map(start)
        .or_else(|| SIDES.iter().find_map(middle))
        .or_else(|| SIDES.iter().find_map(end))
        .or_else(|| WORDS.iter().find_map(word))
}

/// The path among `paths` that mirrors `path`: the one beside it, then the
/// one with every sided part of the path mirrored, then any of that name.
fn counterpart(paths: &[(PathId, String)], path: &str) -> Option<PathId> {
    let (parent, name) = path.rsplit_once('/')?;
    let name = counterpart_name(name)?;
    let find = |wanted: &str| paths.iter().find(|(_, p)| p == wanted).map(|(id, _)| *id);
    let mirrored: Vec<String> = path
        .split('/')
        .map(|part| counterpart_name(part).unwrap_or_else(|| part.to_string()))
        .collect();
    find(&format!("{parent}/{name}"))
        .or_else(|| find(&mirrored.join("/")))
        .or_else(|| {
            paths
                .iter()
                .find(|(_, p)| p.rsplit('/').next() == Some(&name))
                .map(|(id, _)| *id)
        })
}

/// Selects the controls on the other side of the selected ones, found by
/// the side in their names, and says which of them have none. When none
/// has, the selection stays.
pub fn select_counterpart(scene: &mut dyn Scene, session: &mut Session) {
    let prims = selected(scene, session, "mirror");
    if prims.is_empty() {
        return;
    }
    let paths: Vec<(PathId, String)> = posed_prims(scene)
        .into_iter()
        .filter_map(|p| Some((p, scene.path_text(p).ok()?)))
        .collect();
    let (mut found, mut alone) = (Vec::new(), Vec::new());
    for prim in prims {
        let path = scene.path_text(prim).unwrap_or_default();
        match counterpart(&paths, &path) {
            Some(other) if !found.contains(&other) => found.push(other),
            Some(_) => {}
            None => alone.push(prim),
        }
    }
    if !alone.is_empty() {
        let name = who(scene, &alone);
        let has = if alone.len() == 1 { "has" } else { "have" };
        session.said = Some(format!("{name} {has} no control on the other side"));
    }
    if !found.is_empty() {
        session.selection.apply(SelectMode::Replace, &found);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ovrig_scene::{land_here, NullScene};

    fn rig(select: &[&str]) -> (NullScene, Session, Vec<PathId>) {
        let mut scene = NullScene::new();
        let mut session = Session::new(scene.time_range());
        session.workspace = "animate";
        session.set_time(10.0);
        scene.set_time(10.0).unwrap();
        let ids: Vec<PathId> = select.iter().map(|p| scene.path_id(p).unwrap()).collect();
        session.selection.apply(SelectMode::Replace, &ids);
        (scene, session, ids)
    }

    /// Gives an attribute a rest value.
    fn author(scene: &mut NullScene, path: &str, value: f64) -> PathId {
        let attribute = scene.path_id(path).unwrap();
        scene
            .apply(&Transaction {
                label: "Rig".into(),
                commands: vec![Command::SetValues {
                    attribute,
                    time: f64::NAN,
                    values: vec![value],
                }],
            })
            .unwrap();
        attribute
    }

    const HAND: &str = "/Rig/Arm_L/hand_ctl";
    const ROOT: &str = "/Rig/Root_ctl";

    #[test]
    fn a_key_takes_the_dials_with_the_transforms_and_leaves_config() {
        let (mut scene, mut session, _) = rig(&[HAND, ROOT]);
        let roll = author(&mut scene, &format!("{ROOT}.foot:roll"), 0.5);
        let space = author(&mut scene, &format!("{ROOT}.spaces:active"), 1.0);
        let order = author(&mut scene, &format!("{ROOT}.avars:rotationOrder"), 2.0);
        let tx = scene.path_id(&format!("{HAND}.avars:tx")).unwrap();
        key(&mut scene, &mut session);
        land_here(&mut scene, &mut session).unwrap();
        assert_eq!(session.history.undo(), Some("Key 2 controls"));
        assert_eq!(scene.value(roll, 10.0), Some(&[0.5][..]));
        assert_eq!(scene.value(space, 10.0), Some(&[1.0][..]));
        assert_eq!(scene.value(tx, 10.0), Some(&[0.0][..]));
        assert_eq!(scene.value(order, 10.0), None);
        // One undo step takes them all.
        scene.undo().unwrap();
        assert_eq!(scene.value(roll, 10.0), None);
        assert_eq!(scene.value(tx, 10.0), None);
    }

    #[test]
    fn reset_takes_every_control_to_rest_and_leaves_its_dials() {
        let (mut scene, mut session, _) = rig(&[HAND, ROOT]);
        let roll = author(&mut scene, &format!("{ROOT}.foot:roll"), 0.5);
        let tx = author(&mut scene, &format!("{HAND}.avars:tx"), 3.0);
        let sx = author(&mut scene, &format!("{ROOT}.avars:sx"), 2.0);
        reset(&mut scene, &mut session);
        land_here(&mut scene, &mut session).unwrap();
        assert_eq!(session.history.undo(), Some("Reset 2 controls to rest"));
        assert_eq!(scene.attribute_value(tx), Some(vec![0.0]));
        assert_eq!(scene.attribute_value(sx), Some(vec![1.0]));
        assert_eq!(scene.attribute_value(roll), Some(vec![0.5]));
        // At rest there is nothing more to do, and it says so.
        let depth = session.history.undo_depth();
        reset(&mut scene, &mut session);
        land_here(&mut scene, &mut session).unwrap();
        assert_eq!(session.history.undo_depth(), depth);
        assert!(session.said.take().unwrap().contains("at rest already"));
    }

    #[test]
    fn zero_clears_the_selected_controls_and_never_the_whole_rig() {
        let (mut scene, mut session, _) = rig(&[HAND, ROOT]);
        let roll = author(&mut scene, &format!("{ROOT}.foot:roll"), 0.5);
        let tx = author(&mut scene, &format!("{HAND}.avars:tx"), 3.0);
        zero(&mut scene, &mut session).unwrap();
        assert_eq!(session.history.undo(), Some("Zero 2 controls"));
        assert_eq!(scene.value(roll, f64::NAN), None);
        assert_eq!(scene.value(tx, f64::NAN), None);
        scene.undo().unwrap();
        session.selection.apply(SelectMode::Replace, &[]);
        zero(&mut scene, &mut session).unwrap();
        assert_eq!(scene.value(tx, f64::NAN), Some(&[3.0][..]));
        assert!(session.said.take().unwrap().contains("select a control"));
    }

    #[test]
    fn a_counterpart_is_found_by_the_side_in_its_name() {
        for (name, other) in [
            ("L_Arm", Some("R_Arm")),
            ("r_foot_ctl", Some("l_foot_ctl")),
            ("eye_l_def", Some("eye_r_def")),
            ("Leg_R", Some("Leg_L")),
            ("LeftHand", Some("RightHand")),
            ("Root_ctl", None),
            ("Lever", None),
        ] {
            assert_eq!(counterpart_name(name).as_deref(), other, "{name}");
        }
        let paths: Vec<(PathId, String)> = [
            "/Rig/R_Shoulder/R_UpArm",
            "/Rig/L_Hand",
            "/Rig/R_Hand",
            "/Rig/Face/R_Brow",
        ]
        .iter()
        .enumerate()
        .map(|(i, p)| (PathId(i as u64 + 1), p.to_string()))
        .collect();
        let of = |path| counterpart(&paths, path).map(|id| id.0);
        assert_eq!(of("/Rig/L_Shoulder/L_UpArm"), Some(1));
        assert_eq!(of("/Rig/L_Hand"), Some(3));
        assert_eq!(of("/Rig/Head/L_Brow"), Some(4));
        assert_eq!(of("/Rig/L_Foot"), None);
        assert_eq!(of("/Rig/Hips"), None);
    }

    #[test]
    fn a_control_with_no_other_side_says_so_and_stays_selected() {
        let (mut scene, mut session, ids) = rig(&[ROOT]);
        select_counterpart(&mut scene, &mut session);
        assert_eq!(session.selection.items(), ids);
        let said = session.said.take().unwrap();
        assert!(said.starts_with("Root_ctl has no control"), "{said}");
    }
}
