//! What is held changes with the step that it is for: the first pose an act
//! comes to is the one that stays.

use super::several::three;
use super::*;

/// How much of each shape is on in the pose the scene has now.
fn on(r: &mut Rig) -> Vec<(String, f32)> {
    let mesh = r.scene.path_id("/Model/Body").unwrap();
    let (mut ctx, _) = r.ctx();
    let shapes = shapes_of(&mut ctx, mesh);
    shapes.into_iter().map(|s| (s.name, s.weight)).collect()
}

/// Lands what was asked for and says how the pose it comes to differs from
/// those of the frames after it.
fn lands(r: &mut Rig, what: &str) -> std::result::Result<(), String> {
    // The frames until the act is on its way: what turns a shape off shows
    // the mesh without it for one before.
    for _ in 0..4 {
        r.draw();
        if !r.session.outbox.is_empty() {
            break;
        }
    }
    assert!(!r.session.outbox.is_empty(), "{what}");
    land_here(&mut r.scene, &mut r.session).unwrap();
    r.session.structure_epoch += 1;
    let first = on(r);
    for frame in 0..8 {
        r.draw();
        let now = on(r);
        if now != first {
            return Err(format!(
                "{what}, frame {frame}: {first:?}, then {now:?}; {}",
                r.said()
            ));
        }
        land_here(&mut r.scene, &mut r.session).unwrap();
    }
    Ok(())
}

/// Does these and compares after each.
fn all(r: &mut Rig, steps: &[&str]) -> Vec<String> {
    let mut wrong = Vec::new();
    for (n, step) in steps.iter().enumerate() {
        for step in step.split('+') {
            match step {
                "undo" => r.session.undo(),
                "redo" => r.session.redo(),
                command => assert!(
                    r.command(command),
                    "{n} {command} of {steps:?}: {}",
                    r.said()
                ),
            }
        }
        wrong.extend(lands(r, &format!("{n} {step}")).err());
    }
    wrong
}

const ACTS: [&str; 7] = [
    "studio.shape.duplicate",
    "studio.shape.delete",
    "studio.shape.new Other",
    "studio.shape.combine",
    "studio.shape.off",
    "studio.shape.rename Named",
    "studio.shape.paste_over",
];

#[test]
fn an_act_its_undo_and_its_redo_come_to_the_pose_that_stays() {
    let mut wrong = Vec::new();
    for several in [false, true] {
        for held in ["", "studio.shape.hold", "studio.shape.duplicate"] {
            for act in ACTS {
                if several && act.contains("rename") {
                    continue;
                }
                let mut r = three();
                if !several {
                    r.command("studio.shape.select ElbowBulge_L");
                }
                r.command("studio.shape.copy");
                frames(&mut r, 6);
                if !held.is_empty() {
                    r.command(held);
                    frames(&mut r, 6);
                }
                let found = all(&mut r, &[act, "undo", "redo", "undo", "redo"]);
                let name = |w| format!("several={several} held={held:?} {act}: {w}");
                wrong.extend(found.into_iter().map(name));
            }
        }
    }
    assert!(
        wrong.is_empty(),
        "{} wrong:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}

/// One landing for all that was asked for in a row, and one for each while
/// the one before is still under way.
#[test]
fn several_steps_in_a_row_come_to_the_pose_that_stays() {
    let rows: [&[&str]; 7] = [
        &[
            "studio.shape.duplicate",
            "undo+redo",
            "undo+redo+undo",
            "redo",
        ],
        &["studio.shape.duplicate+undo", "redo", "undo"],
        &[
            "studio.shape.duplicate",
            "studio.shape.duplicate",
            "undo+undo",
            "redo+redo",
        ],
        &[
            "studio.shape.duplicate",
            "studio.shape.delete",
            "undo+undo",
            "redo+redo",
        ],
        &[
            "studio.shape.delete",
            "undo",
            "studio.resume+studio.shape.duplicate",
            "undo+undo",
            "redo",
        ],
        &[
            "studio.shape.new Other",
            "studio.shape.duplicate",
            "undo+undo+redo+redo",
        ],
        &[
            "studio.shape.duplicate",
            "studio.sculpt.itself+undo",
            "redo",
        ],
    ];
    let mut wrong = Vec::new();
    for before in ["", "studio.before on"] {
        for hidden in [false, true] {
            for row in rows {
                // This scene has no prim for a mesh, so one that is in hand
                // itself is taken to be gone, with what is hidden on it.
                if hidden && row.iter().any(|step| step.contains("itself")) {
                    continue;
                }
                let mut r = three();
                r.command("studio.shape.select ElbowBulge_L");
                frames(&mut r, 6);
                if hidden {
                    let mesh = r.scene.path_id("/Model/Body").unwrap();
                    let (mut ctx, tool) = r.ctx();
                    let up = shapes_of(&mut ctx, mesh)
                        .into_iter()
                        .find(|s| s.name == "Up");
                    tool.hide(&mut ctx, &[up.unwrap().prim], true);
                }
                r.command(before);
                frames(&mut r, 6);
                let name = |w| format!("{before} hidden={hidden} {row:?}: {w}");
                wrong.extend(all(&mut r, row).into_iter().map(name));
            }
        }
    }
    assert!(
        wrong.is_empty(),
        "{} wrong:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}

/// The first of what is under way lands with the others asked for since.
#[test]
fn a_step_asked_for_while_one_is_under_way_goes_by_what_that_comes_to() {
    for turns in [
        ["studio.shape.duplicate", "undo", "redo"],
        ["studio.shape.duplicate", "undo", "studio.shape.duplicate"],
        ["studio.shape.delete", "undo", "redo"],
    ] {
        let mut r = three();
        r.command("studio.shape.select ElbowBulge_L");
        frames(&mut r, 6);
        // What has left for the stage and is not back.
        let mut away: Vec<ovrig_core::Commit> = Vec::new();
        for turn in turns {
            match turn {
                "undo" => r.session.undo(),
                "redo" => r.session.redo(),
                command => {
                    r.command(command);
                }
            }
            for _ in 0..3 {
                r.draw();
                if away.is_empty() && !r.session.outbox.is_empty() {
                    away = std::mem::take(&mut r.session.outbox);
                    let steps = away.iter();
                    let steps = steps.map(|c| (c.step.clone(), c.transaction.label.clone()));
                    r.session.underway = steps.collect();
                    r.session.landing = true;
                }
            }
        }
        let waits = std::mem::replace(&mut r.session.outbox, away);
        r.session.landing = false;
        r.session.underway.clear();
        land_here(&mut r.scene, &mut r.session).unwrap();
        r.session.structure_epoch += 1;
        r.session.outbox = waits;
        lands(&mut r, &format!("{turns:?}")).unwrap();
    }
}
