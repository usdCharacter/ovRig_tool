//! Points taken for what acts on offsets.

use super::several::three;
use super::*;

/// With Points on, and a brush that reaches only the point it is on.
fn pointing() -> Rig {
    let mut r = three();
    r.command("studio.size 1");
    r.tap("points");
    assert!(r.says("mode=points") && r.says("points=0"), "{}", r.said());
    r
}

fn taken(r: &Rig) -> Vec<u32> {
    let picked = r.session.picked_points.as_ref();
    picked.map_or(Vec::new(), |(_, points)| points.clone())
}

#[test]
fn a_touch_takes_points_and_a_second_lets_go_of_them() {
    let mut r = pointing();
    let undos = r.session.history.undo_depth();
    r.aim(2.0);
    r.tap_skin(PEN);
    r.aim(5.0);
    r.tap_skin(PEN);
    assert_eq!(taken(&r), [2, 5]);
    assert!(r.says("points=2"));
    r.aim(2.0);
    r.tap_skin(PEN);
    assert_eq!(taken(&r), [5]);
    assert_eq!(r.session.history.undo_depth(), undos, "nothing is edited");
    // They stay when the brush draws again, and so does the way to let go.
    r.tap("points");
    assert!(!r.says("mode=points") && r.says("points=1"), "{}", r.said());
    r.tap("unpick");
    assert!(r.says("points=0") && taken(&r).is_empty());
    assert!(r.tool.target(PANE, "unpick").is_none());
}

#[test]
fn a_drag_takes_what_it_passes_and_a_cancelled_one_nothing() {
    let mut r = pointing();
    r.aim(1.0);
    assert!(r.begin(PEN));
    for x in [2.0, 3.0] {
        r.aim(x);
        r.drag(PEN, Vec2::new(700.0 + 10.0 * x as f32, 400.0));
        r.frame();
    }
    assert!(r.says("points=3"), "shown on the way: {}", r.said());
    r.end(PEN);
    assert_eq!(taken(&r), [1, 2, 3]);
    // One begun on a taken point lets go, all the way.
    r.aim(3.0);
    r.begin(PEN);
    r.aim(4.0);
    r.drag(PEN, Vec2::new(760.0, 400.0));
    r.command("undo");
    r.frame();
    assert_eq!(taken(&r), [1, 2, 3], "taken back");
    assert!(r.says("points=3"), "{}", r.said());
}

#[test]
fn points_taken_elsewhere_are_here_too_and_those_of_another_mesh_are_not() {
    let mut r = three();
    let body = r.scene.path_id("/Model/Body").unwrap();
    r.session.picked_points = Some((body, vec![3, 4]));
    r.frame();
    assert!(r.says("points=2"));
    let other = r.scene.path_id("/Model").unwrap();
    r.session.picked_points = Some((other, vec![3]));
    r.frame();
    assert!(r.says("points=0"));
}

#[test]
fn a_mesh_with_no_shape_in_hand_has_no_points_to_take() {
    let mut r = Rig::new();
    r.open_menu();
    r.command("studio.sculpt.itself");
    r.settle();
    assert!(r.tool.target(PANE, "points").is_none());
    let (mut ctx, tool) = r.ctx();
    assert!(tool.on_command(&mut ctx, "studio.points on").is_err());
}

/// The points the leading shape has offsets for.
fn offsets(r: &mut Rig) -> Vec<u32> {
    let mesh = r.scene.path_id("/Model/Body").unwrap();
    let mover = r.scene.shape_mover(mesh).unwrap();
    let shapes = r.scene.shapes(mover);
    let shape = shapes.iter().find(|s| s.name == "ElbowBulge_L").unwrap();
    let sample = shape.samples.last().unwrap().prim;
    r.scene.shape_deltas(sample).unwrap().points
}

#[test]
fn clearing_is_of_the_points_taken_and_says_so() {
    let mut r = three();
    // A second stroke, on another point than that of the first.
    r.settle();
    r.aim(5.0);
    assert!(r.begin(PEN));
    r.drag(PEN, Vec2::new(740.0, 400.0));
    r.end(PEN);
    frames(&mut r, 6);
    r.settle();
    let before = offsets(&mut r);
    assert!(before.len() > 1, "{before:?}");
    let body = r.scene.path_id("/Model/Body").unwrap();
    r.session.picked_points = Some((body, vec![before[0]]));
    r.frame();
    let rows = r.tool.shape_content().rows;
    let clear = rows.iter().find(|row| row.id == "studio.shape.clear");
    assert_eq!(clear.unwrap().label, "Clear offsets on 1 point");
    r.command("studio.shape.clear");
    frames(&mut r, 6);
    assert_eq!(offsets(&mut r), before[1..]);
    assert!(
        r.said().contains("Cleared_3_shapes_on_1_point"),
        "{}",
        r.said()
    );
    assert!(r.says("points=1"), "they stay taken, and counted");
    r.tap("fix:undo");
    frames(&mut r, 6);
    assert_eq!(offsets(&mut r), before);
    // Let go of, it is the whole shape again.
    r.command("studio.points none");
    r.frame();
    r.command("studio.shape.clear");
    frames(&mut r, 6);
    assert!(offsets(&mut r).is_empty());
}
