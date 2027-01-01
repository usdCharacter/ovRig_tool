use super::*;
use ovrig_core::{Command, SelectMode, Transaction};
use ovrig_render::NullRenderer;
use ovrig_scene::{land_here, NullScene, Scene};
use ovrig_types::MeshHit;
use ovrig_viewport::ViewState;

mod holding;
mod points;
mod several;

const PANE: Rect = Rect {
    min: Vec2::new(0.0, 0.0),
    max: Vec2::new(1280.0, 800.0),
};
const SKIN: Vec2 = Vec2::new(700.0, 400.0);
const FINGER: PointerDevice = PointerDevice::Touch;
const PEN: PointerDevice = PointerDevice::Pen;

/// The demo body with a skin on it, whose weights go from the hip at its
/// first point to the chest at its last.
struct Rig {
    scene: NullScene,
    session: Session,
    tool: Studio,
    view: ViewState,
    clock: f64,
}

impl Rig {
    fn new() -> Rig {
        let mut scene = NullScene::new();
        let mut session = Session::new(scene.time_range());
        session.workspace = WORKSPACE;
        let mesh = scene.path_id("/Model/Body").unwrap();
        session.commit(
            Transaction {
                label: "Add skin".into(),
                commands: vec![Command::AddOperator {
                    path: "/Rig/Deform/joints".into(),
                    type_name: "RigExecSkinMover".into(),
                    mesh,
                    after: None,
                }],
            },
            false,
        );
        let joints = ["Hip", "Chest"].map(|name| {
            let joint = scene.path_id(&format!("/Rig/Joints/{name}")).unwrap();
            (joint, ovrig_types::IDENTITY)
        });
        let mut rig = Rig {
            scene,
            session,
            tool: Studio::default(),
            view: ViewState {
                rect: PANE,
                world: joints.into_iter().collect(),
                ..Default::default()
            },
            clock: 0.0,
        };
        rig.frame();
        rig
    }

    /// With the Add brush flicked for on the body's point `x`.
    fn at(x: f64) -> Rig {
        let mut rig = Rig::new();
        rig.aim(x);
        rig.open_menu();
        assert!(rig.command("studio.weight.add"));
        rig.settle();
        rig
    }

    fn ctx(&mut self) -> (ToolContext<'_>, &mut Studio) {
        (
            ToolContext {
                session: &mut self.session,
                scene: &mut self.scene,
                view: &self.view,
            },
            &mut self.tool,
        )
    }

    /// Has the wheel opened on the skin.
    fn open_menu(&mut self) {
        let mesh = self.scene.path_id("/Model/Body").unwrap();
        self.session.selection.apply(SelectMode::Replace, &[mesh]);
        self.session.menu_at = Some(SKIN);
        let (mut ctx, tool) = self.ctx();
        tool.menu_opening(&mut ctx);
    }

    /// Has the wheel stand open until what is under it is ready.
    fn look_at_the_wheel(&mut self) {
        self.open_menu();
        self.tool.menu = true;
        for _ in 0..2000 {
            let (mut ctx, tool) = self.ctx();
            tool.open_early(&mut ctx);
            if self.tool.early.is_ready() {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        panic!("the wheel never had them ready");
    }

    fn command(&mut self, id: &str) -> bool {
        let (mut ctx, tool) = self.ctx();
        tool.on_command(&mut ctx, id).unwrap()
    }

    fn gesture(&mut self, gesture: Gesture) -> bool {
        let (mut ctx, tool) = self.ctx();
        tool.on_gesture(&mut ctx, &gesture).unwrap()
    }

    /// A frame with the scene away: nothing lands.
    fn draw(&mut self) -> Viewport {
        self.clock += 1.0 / 60.0;
        let mut viewport = Viewport::new(Box::new(NullRenderer::new(1280, 800)), 1280, 800);
        viewport.clock = self.clock;
        let (mut ctx, tool) = self.ctx();
        tool.draw(&mut ctx, &mut viewport).unwrap();
        viewport
    }

    fn frame(&mut self) -> Viewport {
        land_here(&mut self.scene, &mut self.session).unwrap();
        self.draw()
    }

    /// Frames until the skin has been prepared.
    fn settle(&mut self) {
        for _ in 0..2000 {
            self.frame();
            if self.says("state=ready") {
                self.frame();
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        panic!("never ready: {}", self.said());
    }

    /// Puts the body's point `x` under every ray.
    fn aim(&mut self, x: f64) {
        let mesh = self.scene.path_id("/Model/Body").unwrap();
        self.scene.set_mesh_under(Some(MeshHit {
            mesh,
            face: 0,
            point: x as u32,
            edge: [0, 1],
            position: [x, 0.0, 0.0],
            distance: 1.0,
        }));
    }

    fn begin(&mut self, device: PointerDevice) -> bool {
        self.gesture(Gesture::DragBegin {
            device,
            point: Studio::tapped(SKIN),
            modifiers: Modifiers::default(),
            buttons: Default::default(),
        })
    }

    fn drag(&mut self, device: PointerDevice, to: Vec2) {
        let point = Studio::tapped(to);
        assert!(self.gesture(Gesture::Drag { device, point }));
    }

    fn end(&mut self, device: PointerDevice) {
        let point = Studio::tapped(SKIN);
        assert!(self.gesture(Gesture::DragEnd { device, point }));
    }

    fn tap_skin(&mut self, device: PointerDevice) {
        self.gesture(Gesture::Tap {
            device,
            position: SKIN,
            modifiers: Modifiers::default(),
        });
        self.frame();
    }

    fn press(&mut self, what: &str) {
        let at = self.tool.target(PANE, what).unwrap();
        let (mut ctx, tool) = self.ctx();
        assert!(tool.claims_press(&mut ctx, at, FINGER), "{what}");
        self.gesture(Gesture::Press {
            contact: 9,
            position: at,
            device: FINGER,
        });
    }

    fn release(&mut self, cancelled: bool) {
        self.gesture(Gesture::Release {
            contact: 9,
            device: FINGER,
            cancelled,
        });
    }

    fn tap(&mut self, what: &str) {
        self.press(what);
        self.release(false);
        self.frame();
    }

    fn said(&self) -> String {
        self.tool.describe().unwrap()
    }

    fn says(&self, word: &str) -> bool {
        self.said().split(' ').any(|w| w == word)
    }

    fn weights(&mut self, influence: u32) -> Vec<f32> {
        let mover = self.scene.path_id("/Rig/Deform/joints").unwrap();
        self.scene.skin_weights(mover, influence).unwrap()
    }

    fn sums_to_one(&mut self) -> bool {
        let mover = self.scene.path_id("/Rig/Deform/joints").unwrap();
        let totals = self.scene.skin_totals(mover).unwrap();
        totals.iter().all(|t| (t - 1.0).abs() < 1e-5)
    }

    fn undo(&mut self) {
        let (mut ctx, tool) = self.ctx();
        if !tool.on_command(&mut ctx, "undo").unwrap() {
            self.session.undo();
        }
        self.frame();
        self.frame();
    }
}

#[test]
fn a_mesh_offers_both_and_says_so_when_none_of_its_shapes_is_on() {
    let mut r = Rig::new();
    r.open_menu();
    let items = r.tool.menu_items(&r.session);
    let ids: Vec<&str> = items.iter().map(|i| i.id.as_str()).collect();
    assert_eq!(ids, WEDGES);
    assert!(items.iter().all(|item| item.refused.is_none()));
    weigh(&mut r, 0.0);
    r.open_menu();
    let items = r.tool.menu_items(&r.session);
    assert_eq!(items[0].refused.as_deref(), Some(NONE_ON));
    let rows = r.tool.menu_rows(&r.session);
    let ids: Vec<&str> = rows.iter().map(|row| row.id.as_str()).collect();
    let round = ["studio.shape.new", "studio.sculpt.itself"];
    assert_eq!(ids, round, "ways round it");
    // Straight right on both rings is Add.
    assert_eq!(items[1].children[2].id, "studio.weight.add");
    assert_eq!(items[1].children.len(), 8);
    // Off every mesh there is nothing.
    r.session.selection = Default::default();
    let (mut ctx, tool) = r.ctx();
    tool.menu_opening(&mut ctx);
    assert!(r.tool.menu_items(&r.session).is_empty());
}

#[test]
fn a_mesh_with_no_skin_says_so_on_the_wedge() {
    let mut r = Rig::new();
    let skin = r.scene.path_id("/Rig/Deform/joints").unwrap();
    r.scene.undo().unwrap();
    assert!(r.scene.skin_influences(skin).is_empty());
    r.open_menu();
    let items = r.tool.menu_items(&r.session);
    assert_eq!(
        items[1].refused.as_deref(),
        Some("This mesh has no skin to paint")
    );
    assert!(items[1].children.is_empty());
}

#[test]
fn the_brush_paints_the_joint_that_owns_the_skin_it_was_flicked_for_on() {
    let r = Rig::at(0.0);
    assert!(r.says("joint=Hip") && r.says("brush=add"), "{}", r.said());
    assert!(r.session.heat.is_some());
    assert_eq!(r.session.mesh_panel, "studio");
    let r = Rig::at(7.0);
    assert!(r.says("joint=Chest"), "{}", r.said());
}

#[test]
fn a_stroke_shows_as_it_goes_and_is_one_step_that_keeps_the_sums() {
    for device in [PEN, FINGER, PointerDevice::Mouse] {
        let mut r = Rig::at(0.0);
        r.aim(6.0);
        let (steps, authored) = (r.session.history.undo_depth(), r.scene.authored());
        let before = r.weights(0);
        let stamp = r.session.heat.as_ref().unwrap().stamp;
        assert!(r.begin(device));
        assert!(r.says("state=drawing"));
        assert!(r.session.heat.as_ref().unwrap().stamp > stamp);
        r.drag(device, Vec2::new(720.0, 400.0));
        r.frame();
        assert_eq!(r.scene.authored(), authored, "nothing is written yet");
        r.end(device);
        assert_eq!(r.session.outbox.len(), 1);
        r.frame();
        r.frame();
        assert_eq!(r.session.history.undo_depth(), steps + 1);
        assert!(r.weights(0)[6] > before[6] && r.sums_to_one());
        assert!(r.says("sum_error=0.000000"), "{}", r.said());
        r.undo();
        assert_eq!(r.weights(0), before);
    }
}

#[test]
fn a_locked_joint_refuses_the_pen_and_writes_nothing() {
    let mut r = Rig::at(0.0);
    r.tap("lock");
    assert!(r.says("locked=yes"));
    assert!(
        r.begin(PEN),
        "the skin takes the drag, so nothing else does"
    );
    assert!(r.said().contains("refused=\"Hip_is_locked"), "{}", r.said());
    assert!(!r.tool.put_off(), "and does not have it given again");
    r.end(PEN);
    assert!(r.session.outbox.is_empty());
    r.tap("lock");
    assert!(r.begin(PEN) && r.says("state=drawing"));
}

#[test]
fn a_mirrored_stroke_paints_the_joint_across_in_the_same_step() {
    let mut r = Rig::at(0.0);
    let (hip, head) = (r.weights(0), r.weights(2));
    r.tap("mirror");
    assert!(
        r.says("mirror=on") && r.says("partner=Head"),
        "{}",
        r.said()
    );
    r.aim(3.0);
    assert!(r.begin(PEN));
    r.end(PEN);
    r.frame();
    r.frame();
    assert_eq!(r.session.history.undo_depth(), 2);
    assert!(r.weights(0) != hip && r.weights(2) != head && r.sums_to_one());
    r.undo();
    assert_eq!((r.weights(0), r.weights(2)), (hip, head));
    // The joint in the middle is its own partner.
    r.command("studio.joint Chest");
    r.frame();
    assert!(r.says("partner=none") && r.says("mirror=on"));
    r.tap("mirror");
    assert!(r.says("mirror=off"));
}

#[test]
fn a_finger_draws_until_a_pen_is_seen_and_then_turns_the_camera() {
    let mut r = Rig::at(0.0);
    assert!(r.begin(FINGER) && r.says("stroke=yes"));
    r.end(FINGER);
    r.frame();
    r.gesture(Gesture::Hover {
        device: PEN,
        position: SKIN,
    });
    assert!(r.begin(FINGER) && r.says("stroke=no"));
    r.drag(FINGER, Vec2::new(730.0, 410.0));
    assert_eq!(r.session.turn, Vec2::new(30.0, 10.0));
    r.end(FINGER);
    // A tap of a finger dabs nothing either.
    let tap = Gesture::Tap {
        device: FINGER,
        position: SKIN,
        modifiers: Modifiers::default(),
    };
    assert!(r.gesture(tap) && r.session.outbox.is_empty());
}

#[test]
fn a_drag_off_the_skin_turns_the_camera() {
    let mut r = Rig::at(0.0);
    r.scene.set_mesh_under(None);
    assert!(r.begin(PEN) && r.says("stroke=no"));
    r.drag(PEN, Vec2::new(690.0, 400.0));
    assert_eq!(r.session.turn, Vec2::new(-10.0, 0.0));
}

#[test]
fn a_stroke_cancelled_or_undone_midway_leaves_no_trace() {
    for by in ["cancel", "undo", "gizmo.cancel"] {
        let mut r = Rig::at(0.0);
        r.aim(6.0);
        let (heat, steps) = (r.session.heat.clone(), r.session.history.undo_depth());
        assert!(r.begin(PEN));
        r.drag(PEN, Vec2::new(720.0, 400.0));
        r.frame();
        if by == "cancel" {
            r.gesture(Gesture::Cancel);
        } else {
            assert!(r.command(by));
        }
        assert!(r.says("stroke=no") && r.says("state=ready"));
        let colours = |h: &Option<ovrig_core::Heat>| h.as_ref().unwrap().colors.clone();
        assert_eq!(colours(&r.session.heat), colours(&heat));
        // The hand is still down, and does nothing more.
        r.drag(PEN, Vec2::new(740.0, 400.0));
        r.end(PEN);
        r.frame();
        assert_eq!(r.session.history.undo_depth(), steps, "{by}");
    }
}

#[test]
fn a_button_let_go_of_in_a_stroke_changes_nothing_about_it() {
    for cancelled in [false, true] {
        let mut r = Rig::at(0.0);
        r.aim(1.0);
        r.press("opposite");
        r.frame();
        assert!(r.says("mode=opposite"));
        assert!(r.begin(PEN));
        r.release(cancelled);
        r.drag(PEN, SKIN);
        r.frame();
        assert!(r.says("mode=opposite") && r.says("stroke=yes"));
        r.end(PEN);
        r.frame();
        assert!(r.says("mode=none"), "{}", r.said());
        assert_eq!(r.session.history.undo_depth(), 2);
        let mut history = r.session.history.clone();
        assert_eq!(history.undo(), Some("Take weight from Hip"));
    }
}

#[test]
fn a_tap_on_a_button_keeps_it_on_until_the_next() {
    let mut r = Rig::at(0.0);
    r.tap("smooth");
    assert!(r.says("mode=smooth") && r.says("brush=add"));
    r.tap("smooth");
    assert!(r.says("mode=none"));
}

#[test]
fn a_joint_is_picked_for_as_long_as_the_button_is_on_or_held() {
    let mut r = Rig::at(0.0);
    r.tap("pick");
    assert!(r.says("mode=pick") && r.says("view=all"));
    r.aim(7.0);
    assert!(r.begin(PEN) && r.says("lit=Chest"));
    r.end(PEN);
    r.frame();
    assert!(r.says("joint=Chest") && r.says("mode=pick"), "{}", r.said());
    r.tap("pick");
    assert!(r.says("mode=none") && r.says("view=one"));
    assert!(r.session.outbox.is_empty(), "nothing was painted");
    r.press("pick");
    r.aim(0.0);
    assert!(r.begin(PEN));
    r.end(PEN);
    assert!(r.says("joint=Hip") && r.says("mode=pick"), "{}", r.said());
    r.release(false);
    r.frame();
    assert!(r.says("mode=none") && r.says("lit=none"), "{}", r.said());
}

/// The body under the ray at every place: its point goes by where across the
/// pane the hand is.
fn slide(r: &mut Rig, device: PointerDevice, points: &[f64]) {
    r.aim(points[0]);
    assert!(r.begin(device));
    for (n, point) in points.iter().enumerate().skip(1) {
        r.aim(*point);
        r.drag(device, Vec2::new(SKIN.x + 40.0 * n as f32, SKIN.y));
    }
    r.end(device);
    r.frame();
}

#[test]
fn a_slide_with_pick_on_takes_every_joint_it_passes_over() {
    for device in [PEN, FINGER, PointerDevice::Mouse] {
        let mut r = Rig::at(0.0);
        r.tap("pick");
        slide(&mut r, device, &[0.0, 7.0]);
        assert!(r.says("many=2") && r.says("joint=Chest"), "{}", r.said());
        assert!(r.says("mode=pick"), "it stays on until it is tapped again");
        // One that is in comes off, and the last one stays.
        r.aim(7.0);
        r.tap_skin(device);
        assert!(r.says("many=1") && r.says("lead=Hip"), "{}", r.said());
        r.aim(0.0);
        r.tap_skin(device);
        assert!(r.says("many=1") && r.says("lead=Hip"), "{}", r.said());
        // With Pick on again the next touch chooses anew.
        r.command("studio.gather Hip Chest");
        r.frame();
        r.tap("pick");
        r.tap("pick");
        r.aim(7.0);
        r.tap_skin(device);
        assert!(r.says("many=1") && r.says("lead=Chest"), "{}", r.said());
    }
}

#[test]
fn a_slide_taken_back_leaves_what_was_in_hand() {
    let mut r = Rig::at(0.0);
    r.tap("pick");
    r.aim(0.0);
    assert!(r.begin(PEN));
    r.aim(7.0);
    r.drag(PEN, Vec2::new(740.0, 400.0));
    assert!(r.says("many=2"));
    r.gesture(Gesture::Cancel);
    assert!(r.says("many=1") && r.says("lead=Hip"), "{}", r.said());
}

#[test]
fn a_lasso_off_the_skin_takes_the_joints_whose_dots_it_goes_round() {
    let mut r = Rig::at(0.0);
    for (n, joint) in ["Hip", "Chest"].into_iter().enumerate() {
        let joint = r.scene.path_id(&format!("/Rig/Joints/{joint}")).unwrap();
        let mut at = ovrig_types::IDENTITY;
        (at[13], at[14]) = (n as f64 * 0.5, -10.0);
        r.view.world.insert(joint, at);
    }
    r.press("pick");
    r.frame();
    let dots: Vec<Vec2> = r.tool.dots.iter().map(|dot| dot.at).collect();
    assert!(dots.len() > 1);
    let (mut min, mut max) = (dots[0], dots[0]);
    for at in &dots {
        (min.x, min.y) = (min.x.min(at.x), min.y.min(at.y));
        (max.x, max.y) = (max.x.max(at.x), max.y.max(at.y));
    }
    r.scene.set_mesh_under(None);
    let corners = [
        Vec2::new(min.x - 60.0, min.y - 60.0),
        Vec2::new(max.x + 60.0, min.y - 60.0),
        Vec2::new(max.x + 60.0, max.y + 60.0),
        Vec2::new(min.x - 60.0, max.y + 60.0),
    ];
    let turn = r.session.turn;
    assert!(r.gesture(Gesture::DragBegin {
        device: PEN,
        point: Studio::tapped(corners[0]),
        modifiers: Modifiers::default(),
        buttons: Default::default(),
    }));
    for at in &corners[1..] {
        r.drag(PEN, *at);
    }
    let point = Studio::tapped(corners[3]);
    r.gesture(Gesture::DragEnd { device: PEN, point });
    r.frame();
    let many = format!("many={}", dots.len());
    assert!(r.says(&many), "{many}: {}", r.said());
    assert_eq!(r.session.turn, turn, "it does not turn the camera");
}

#[test]
fn several_joints_are_locked_together_and_stay_so_when_the_brush_is_away() {
    let mut r = Rig::at(0.0);
    r.command("studio.lock Hip");
    r.command("studio.gather Chest Hip");
    r.settle();
    assert!(
        r.says("lead=Chest") && r.says("locked=some"),
        "{}",
        r.said()
    );
    r.aim(3.0);
    assert!(r.begin(PEN) && r.says("state=drawing"), "{}", r.said());
    r.gesture(Gesture::Cancel);
    r.tap("lock");
    assert!(r.says("locked=yes"));
    assert!(r.begin(PEN));
    assert!(r.said().contains("All_of_these_are_locked"), "{}", r.said());
    r.end(PEN);
    r.command("studio.close");
    r.frame();
    r.command("studio.resume");
    r.settle();
    assert!(r.says("many=2") && r.says("locked=yes"), "{}", r.said());
    r.tap("lock");
    assert!(r.says("locked=no"));
}

#[test]
fn all_none_and_the_rest_are_gathered_by_command() {
    let mut r = Rig::at(0.0);
    let count = r.tool.paint().unwrap().joints.len();
    r.command("studio.gather_all");
    assert!(r.says(&format!("many={count}")), "{}", r.said());
    r.command("studio.gather_none");
    assert!(r.says("many=1"));
    r.command("studio.gather_invert");
    assert!(r.says(&format!("many={}", count - 1)));
    r.command("studio.gather_add Hip Chest");
    r.command("studio.gather_drop Chest");
    assert!(r.says("lead=Hip"), "{}", r.said());
    let (mut ctx, tool) = r.ctx();
    assert!(tool.on_command(&mut ctx, "studio.gather Nobody").is_err());
}

#[test]
fn the_next_stroke_and_joint_need_no_scene() {
    let mut r = Rig::at(0.0);
    r.aim(6.0);
    assert!(r.begin(PEN));
    r.end(PEN);
    r.session.landing = true;
    let again = Gesture::DragBegin {
        device: PEN,
        point: Studio::tapped(SKIN),
        modifiers: Modifiers::default(),
        buttons: Default::default(),
    };
    let (mut ctx, tool) = r.ctx();
    assert!(tool.goes_on(&mut ctx, &again));
    let authored = r.scene.authored();
    assert!(r.command("studio.joint Chest"));
    assert!(r.begin(PEN) && r.says("joint=Chest") && r.says("stroke=yes"));
    r.draw();
    r.end(PEN);
    assert_eq!(r.scene.authored(), authored);
    assert_eq!(r.session.outbox.len(), 2);
    r.session.landing = false;
    r.frame();
    r.frame();
    assert!(r.sums_to_one() && r.says("landing=no"));
    assert_eq!(r.session.history.undo_depth(), 3);
}

#[test]
fn the_wiggle_writes_nothing_and_goes_back_exactly() {
    let mut r = Rig::at(0.0);
    let authored = r.scene.authored();
    let ball = r.tool.target(PANE, "ball").unwrap();
    r.press("ball");
    let point = Studio::tapped(Vec2::new(ball.x + 30.0, ball.y));
    r.gesture(Gesture::Carry {
        contact: 9,
        device: FINGER,
        point,
    });
    r.frame();
    assert!(r.says("wiggle=on") && r.scene.overriding(), "{}", r.said());
    r.release(false);
    for _ in 0..600 {
        r.frame();
    }
    assert!(r.says("wiggle=off") && !r.scene.overriding());
    assert_eq!(r.scene.authored(), authored);
}

#[test]
fn putting_the_brush_away_lets_go_of_everything_and_it_comes_back() {
    let mut r = Rig::at(7.0);
    r.command("studio.wiggle 0.5");
    r.frame();
    assert!(r.scene.overriding());
    r.command("studio.close");
    r.frame();
    assert!(r.says("task=none") && !r.scene.overriding());
    assert!(r.session.heat.is_none() && r.session.mesh_panel.is_empty());
    // A key with no brush in hand is not the tool's.
    assert!(!r.command("studio.bigger") && !r.command("gizmo.cancel"));
    // The scene's own menu has the way back.
    r.tool.aimed = Aimed::default();
    assert_eq!(r.tool.menu_rows(&r.session)[0].id, "studio.resume");
    assert!(r.command("studio.resume"));
    r.settle();
    assert!(r.says("joint=Chest"));
}

#[test]
fn another_stage_keeps_the_brush_and_nothing_of_the_last_one() {
    let mut r = Rig::at(7.0);
    r.command("studio.size 80");
    r.command("studio.hand left");
    r.gesture(Gesture::Hover {
        device: PEN,
        position: SKIN,
    });
    r.tool.stage_opened();
    assert!(r.says("task=none") && r.tool.last.is_none());
    r.session.mesh_panel = "";
    r.open_menu();
    r.command("studio.weight.add");
    r.settle();
    assert!(r.says("size=80") && r.says("hand=left") && r.says("pen=yes"));
}

#[test]
fn another_panel_that_takes_the_mesh_puts_the_brush_away() {
    let mut r = Rig::at(0.0);
    r.session.mesh_panel = "weights";
    r.frame();
    assert!(r.says("task=none"));
    assert_eq!(r.session.mesh_panel, "weights");
}

#[test]
fn a_brush_from_its_own_wheel_keeps_the_joint_and_the_bead_opens_it_pinned() {
    let mut r = Rig::at(7.0);
    r.tap("bead");
    r.press("bead");
    r.release(false);
    let viewport = r.draw();
    assert!(viewport.menu_open() && viewport.menu_of_tool());
    assert!(viewport.describe_menu().contains("pinned=true"));
    assert!(r.command("studio.weight.replace"));
    r.frame();
    assert!(r.says("brush=replace") && r.says("joint=Chest"));
    // Set goes by a value, which its ruler slides.
    let at = r.tool.target(PANE, "value").unwrap();
    r.press("value");
    r.gesture(Gesture::Carry {
        contact: 9,
        device: FINGER,
        point: Studio::tapped(Vec2::new(at.x + 110.0, at.y)),
    });
    r.release(false);
    assert!(r.says("value=0.50"), "{}", r.said());
}

#[test]
fn a_right_press_on_the_skin_is_the_brushes_wheel_and_elsewhere_the_rigs() {
    let mut r = Rig::at(0.0);
    let (mut ctx, tool) = r.ctx();
    let menu = tool.menu_instead(&mut ctx, SKIN, PointerDevice::Mouse);
    let menu = menu.unwrap();
    assert_eq!(menu.wedges().len(), 8);
    assert_eq!(menu.rows().last().unwrap().id, RIG_MENU);
    r.scene.set_mesh_under(None);
    let (mut ctx, tool) = r.ctx();
    assert!(tool
        .menu_instead(&mut ctx, SKIN, PointerDevice::Mouse)
        .is_none());
}

#[test]
fn the_widgets_stand_on_the_side_of_the_hand_that_does_not_draw() {
    let mut r = Rig::at(0.0);
    assert!(r.tool.target(PANE, "bead").unwrap().x < 200.0);
    assert!(r.command("studio.hand left"));
    assert!(r.tool.target(PANE, "bead").unwrap().x > 1080.0);
    assert!(r.command("studio.view") && r.says("view=all"));
    assert!(r.command("studio.size 500") && r.says("size=160"));
}

/// Every point as the viewport is shown them, while something is held ahead
/// of the stage.
fn shown(r: &Rig) -> Option<Vec<f32>> {
    r.session.live.points.as_ref().map(|p| p.points.clone())
}

fn sculpting(x: f64, kind: &str) -> Rig {
    let mut r = Rig::new();
    r.aim(x);
    r.open_menu();
    assert!(r.command("studio.sculpt.itself"));
    assert!(r.command(&format!("studio.sculpt.{kind}")));
    r.settle();
    r
}

#[test]
fn a_brush_from_a_wheel_that_was_looked_at_is_ready_in_the_next_frame() {
    for (command, says) in [
        ("studio.weight.add", "task=weights"),
        ("studio.sculpt.grab", "task=sculpt"),
    ] {
        let mut r = shaped();
        // The wheel is on a shape that moves the skin under it.
        assert!(r.begin(PEN));
        r.drag(PEN, Vec2::new(740.0, 400.0));
        r.end(PEN);
        r.settle();
        r.command("studio.close");
        r.frame();
        r.look_at_the_wheel();
        assert!(r.session.heat.is_none(), "nothing is shown of them");
        assert!(r.command(command));
        r.frame();
        assert!(r.says("state=ready") && r.says(says), "{}", r.said());
        assert!(r.tool.early.skin.is_none() && r.tool.early.shape.is_none());
    }
}

#[test]
fn what_a_wheel_had_ready_is_let_go_of_with_it() {
    let mut r = Rig::new();
    r.aim(7.0);
    r.look_at_the_wheel();
    r.frame();
    assert!(r.tool.early.skin.is_none() && r.tool.early.shape.is_none());
    assert!(r.says("task=none"));
}

#[test]
fn what_a_wheel_had_ready_follows_an_edit_made_since() {
    let mut r = Rig::at(0.0);
    r.aim(6.0);
    let before = r.weights(1);
    assert!(r.begin(PEN));
    r.drag(PEN, Vec2::new(720.0, 400.0));
    r.frame();
    r.end(PEN);
    r.settle();
    assert_ne!(r.weights(1), before);
    r.command("studio.close");
    r.frame();
    r.look_at_the_wheel();
    r.undo();
    assert_eq!(r.weights(1), before);
    assert!(r.command("studio.weight.add"));
    r.frame();
    r.settle();
    let joint = r.tool.paint().unwrap().joint;
    let there = r.weights(joint as u32);
    assert_eq!(r.tool.paint().unwrap().values(), there);
}

#[test]
fn the_wheel_has_the_straight_flicks_where_a_hand_looks_for_them() {
    let wheel = Studio::sculpt_wheel(false);
    assert_eq!(wheel.len(), 8);
    let id = |n: usize| wheel[n].id.as_str();
    assert_eq!(id(0), "studio.sculpt.grab");
    assert_eq!(id(2), "studio.sculpt.clay");
    assert_eq!(id(4), "studio.sculpt.smooth");
    assert_eq!(id(7), "studio.sculpt.elastic_grab");
    // The one in line with a ring's wedge is a short way further.
    let straight = |ring: usize| {
        let items = &wheel[ring].children;
        let along = ring as f32 / 8.0 * items.len() as f32;
        items[along.round() as usize].label.clone()
    };
    assert_eq!(straight(1), "Inflate");
    assert_eq!(straight(3), "Relax");
    // What a mesh with no shape in hand has no use for says so.
    for n in [5, 6] {
        assert_eq!(wheel[n].refused.as_deref(), Some(NO_SHAPE));
    }
    for item in wheel.iter().flat_map(|i| &i.children) {
        let word = item.id.strip_prefix("studio.sculpt.").unwrap();
        assert!(Kind::named(Task::Sculpt, word).is_some(), "{word}");
    }
}

#[test]
fn a_mesh_is_sculpted_ahead_of_the_stage_and_lands_as_one_step() {
    for device in [PEN, FINGER, PointerDevice::Mouse] {
        let mut r = sculpting(3.0, "grab");
        assert!(r.says("task=sculpt") && r.says("brush=grab") && r.says("shape=none"));
        assert!(r.session.heat.is_none() && shown(&r).is_none());
        let (steps, authored) = (r.session.history.undo_depth(), r.scene.authored());
        assert!(r.begin(device));
        let before = shown(&r).unwrap();
        r.drag(device, Vec2::new(740.0, 400.0));
        r.frame();
        assert_ne!(shown(&r).unwrap(), before, "it goes with the hand");
        assert!(r.says("stroke=yes"));
        assert_eq!(r.scene.authored(), authored, "nothing is written yet");
        let drawn = shown(&r).unwrap();
        r.end(device);
        r.frame();
        r.frame();
        assert!(r.session.outbox.is_empty() && r.scene.authored() == authored);
        assert_eq!(shown(&r).unwrap(), drawn, "and stays in the hand");
        // An undo and a redo move it there.
        r.session.undo();
        r.frame();
        assert_eq!(shown(&r).unwrap(), before);
        r.session.redo();
        r.frame();
        assert_eq!(shown(&r).unwrap(), drawn);
        r.session.write_run();
        assert!(shown(&r).is_some(), "and stands until the stage has it");
        r.frame();
        r.frame();
        assert!(shown(&r).is_none() && r.says("landing=no"));
        assert_eq!(r.session.history.undo_depth(), steps + 1);
        assert_eq!(r.session.history.clone().undo(), Some("Grab on Body"));
    }
}

#[test]
fn a_sculpting_stroke_undone_or_cancelled_midway_leaves_no_trace() {
    for by in ["cancel", "undo", "gizmo.cancel"] {
        let mut r = sculpting(3.0, "grab");
        let steps = r.session.history.undo_depth();
        assert!(r.begin(PEN));
        r.drag(PEN, Vec2::new(740.0, 400.0));
        r.frame();
        if by == "cancel" {
            r.gesture(Gesture::Cancel);
        } else {
            assert!(r.command(by));
        }
        assert!(r.says("stroke=no") && shown(&r).is_none(), "{by}");
        r.drag(PEN, Vec2::new(760.0, 400.0));
        r.end(PEN);
        r.frame();
        assert_eq!(r.session.history.undo_depth(), steps, "{by}");
    }
}

#[test]
fn a_stroke_that_changes_nothing_says_so_and_a_pull_that_never_left_does_not() {
    let mut r = sculpting(3.0, "grab");
    assert!(r.begin(PEN));
    r.end(PEN);
    assert!(!r.said().contains("refused="), "{}", r.said());
    // Nothing is left to add where the joint has it all.
    let mut r = Rig::at(0.0);
    r.command("studio.weight.replace");
    r.command("studio.value 1");
    r.command("studio.strength 1");
    for _ in 0..40 {
        assert!(r.begin(PEN));
        r.end(PEN);
        r.frame();
        r.frame();
        if r.said().contains("refused=") {
            break;
        }
    }
    assert!(r.said().contains("refused=\"That_stroke_changed_nothing"));
}

#[test]
fn the_brush_goes_from_weights_to_points_and_back() {
    let mut r = Rig::at(7.0);
    assert!(r.session.heat.is_some());
    r.open_menu();
    assert!(r.command("studio.sculpt.itself"));
    r.settle();
    assert!(r.says("task=sculpt") && r.session.heat.is_none());
    // Before is of a shape.
    r.tap("pick");
    assert!(r.said().contains("refused=\"This_works_on_a_shape"));
    assert!(r.says("mode=none"));
    r.command("studio.close");
    assert!(r.command("studio.resume"));
    r.settle();
    assert!(r.says("task=sculpt") && r.says("mesh=Body"));
    r.open_menu();
    assert!(r.command("studio.weight.add"));
    r.settle();
    assert!(r.says("task=weights") && r.session.heat.is_some());
}

#[test]
fn a_mesh_put_away_with_its_last_stroke_on_the_way_is_let_go_once_it_lands() {
    let mut r = sculpting(3.0, "grab");
    assert!(r.begin(PEN));
    r.drag(PEN, Vec2::new(740.0, 400.0));
    r.end(PEN);
    r.command("studio.close");
    r.draw();
    assert!(shown(&r).is_some());
    r.frame();
    r.frame();
    assert!(shown(&r).is_none());
}

/// With the body's one shape in hand, which is on.
fn shaped() -> Rig {
    let mut r = Rig::new();
    r.aim(3.0);
    r.open_menu();
    assert!(r.command("studio.shape.select ElbowBulge_L"));
    r.settle();
    r
}

fn weigh(r: &mut Rig, weight: f64) {
    let mesh = r.scene.path_id("/Model/Body").unwrap();
    let mover = r.scene.shape_mover(mesh).unwrap();
    let attribute = r.scene.shapes(mover)[0].weight_attr;
    r.session.commit(
        Transaction {
            label: "Weigh".into(),
            commands: vec![Command::SetValues {
                attribute,
                time: f64::NAN,
                values: vec![weight],
            }],
        },
        false,
    );
    for _ in 0..6 {
        r.frame();
    }
}

#[test]
fn a_shape_is_sculpted_and_the_wheel_finds_it_by_the_skin_it_moves() {
    let mut r = shaped();
    assert!(
        r.says("shape=ElbowBulge_L") && r.says("weight=1.000") && r.says("sample=1.00"),
        "{}",
        r.said()
    );
    assert!(r.begin(PEN) && r.says("stroke=yes"), "{}", r.said());
    r.drag(PEN, Vec2::new(740.0, 400.0));
    r.frame();
    assert!(shown(&r).is_some());
    r.end(PEN);
    r.frame();
    r.frame();
    assert!(r.says("undo=2") && r.says("strokes=1"), "{}", r.said());
    assert!(shown(&r).is_some(), "it stays in the hand");
    assert_eq!(
        r.session.history.clone().undo(),
        Some("Grab on ElbowBulge_L")
    );
    // Now that it moves this skin, a flick on it takes it.
    r.command("studio.close");
    r.frame();
    r.frame();
    assert!(r.session.unwritten() == 0 && shown(&r).is_none());
    r.open_menu();
    let rows = r.tool.menu_rows(&r.session);
    assert_eq!(rows[0].label, "Shapes here");
    assert_eq!(
        (rows[1].label.as_str(), rows[1].weight),
        ("ElbowBulge_L", Some(1.0))
    );
    let items = r.tool.menu_items(&r.session);
    assert!(items[0].refused.is_none());
    assert!(items[0].children.iter().all(|item| item.refused.is_none()));
    assert!(r.command("studio.sculpt.erase_delta"));
    r.settle();
    assert!(r.says("shape=ElbowBulge_L") && r.says("brush=erase_delta"));
}

#[test]
fn a_shape_too_little_on_offers_to_be_held_on_and_nothing_moves_by_itself() {
    let mut r = shaped();
    weigh(&mut r, 0.01);
    assert!(r.says("weight=0.010"), "{}", r.said());
    assert!(r.begin(PEN) && r.says("stroke=no"));
    r.end(PEN);
    assert!(
        r.said().contains("refused=\"ElbowBulge_L_is_at_0.01_here"),
        "{}",
        r.said()
    );
    assert!(!r.scene.overriding());
    let authored = r.scene.authored();
    let at = r.tool.target(PANE, "fix:hold").unwrap();
    let (mut ctx, tool) = r.ctx();
    assert!(tool.claims_press(&mut ctx, at, FINGER));
    r.gesture(Gesture::Press {
        contact: 9,
        position: at,
        device: FINGER,
    });
    r.release(false);
    r.settle();
    frames(&mut r, 6);
    assert!(r.says("held=yes") && r.says("weight=1.000") && r.scene.overriding());
    assert_eq!(r.scene.authored(), authored, "it is a preview");
    assert!(r.begin(PEN) && r.says("stroke=yes"), "{}", r.said());
    r.end(PEN);
    // Put away, the rig is as it was.
    r.command("studio.close");
    r.frame();
    assert!(!r.scene.overriding());
}

#[test]
fn before_shows_the_mesh_without_the_shape_and_refuses_the_pen() {
    let mut r = shaped();
    r.press("pick");
    r.frame();
    assert!(r.says("mode=before") && r.scene.overriding());
    assert!(r.begin(PEN) && r.says("stroke=no"));
    r.end(PEN);
    assert!(r.said().contains("refused=\"Before_shows"), "{}", r.said());
    assert!(!r.tool.put_off());
    r.release(true);
    r.settle();
    assert!(r.says("mode=none") && !r.scene.overriding());
    assert!(r.begin(PEN) && r.says("stroke=yes"), "{}", r.said());
}

#[test]
fn the_strips_name_opens_the_shapes_wheel_and_a_mesh_itself_has_none() {
    let mut r = shaped();
    r.press("name");
    r.release(false);
    let viewport = r.draw();
    let menu = viewport.describe_menu();
    assert!(menu.contains("title=ElbowBulge_L"), "{menu}");
    assert!(menu.contains("wedges=studio.shape.go,studio.shape.inbetween,"));
    assert!(r.command("studio.shape.hold"));
    r.settle();
    assert!(r.says("held=yes"));
    assert!(r.command("studio.shape.hold off"));
    r.settle();
    assert!(!r.scene.overriding());
    // Erase has nothing to take from the mesh itself.
    let mut r = sculpting(3.0, "grab");
    let (mut ctx, tool) = r.ctx();
    let refused = tool.on_command(&mut ctx, "studio.sculpt.erase_delta");
    assert_eq!(refused.unwrap_err().message, NO_SHAPE);
    assert!(r.says("brush=grab"));
}

/// What a `key=` of the tool's words is.
fn said_of(r: &Rig, key: &str) -> String {
    let said = r.said();
    let at = said.find(key).unwrap_or_else(|| panic!("{key} in {said}"));
    said[at + key.len()..].split(' ').next().unwrap().into()
}

/// Frames after an edit, which the workspace says may have changed what is
/// on the stage.
fn frames(r: &mut Rig, count: usize) {
    r.frame();
    r.session.structure_epoch += 1;
    for _ in 0..count {
        r.frame();
    }
}

/// With the shape in hand, driven by its weight's pose and not by a value.
fn on_its_way() -> Rig {
    let mut r = shaped();
    frames(&mut r, 8);
    assert_ne!(said_of(&r, "way="), "none", "{}", r.said());
    r
}

#[test]
fn going_to_a_pose_shows_it_on_the_way_and_writes_one_step() {
    let mut r = on_its_way();
    let depth = r.session.history.undo_depth();
    assert!(r.command("studio.shape.go"));
    frames(&mut r, 3);
    assert_eq!(said_of(&r, "way="), "moving");
    // There 0.10 s after it was first seen to move, and written.
    frames(&mut r, 6);
    assert_ne!(said_of(&r, "way="), "moving", "{}", r.said());
    frames(&mut r, 60);
    assert_eq!(said_of(&r, "way="), "1.00", "{}", r.said());
    assert!(!r.scene.overriding(), "it is written");
    assert_eq!(r.session.history.undo_depth(), depth + 1, "{}", r.said());
    assert_eq!(r.session.history.clone().undo(), Some("Go to pose"));
    assert!(r.command("studio.shape.neutral"));
    frames(&mut r, 60);
    assert_eq!(said_of(&r, "way="), "0.00", "{}", r.said());
    assert_eq!(r.session.history.undo_depth(), depth + 2);
}

#[test]
fn the_scrubber_previews_while_it_is_held_and_a_cancel_leaves_the_rig() {
    let mut r = on_its_way();
    let authored = r.scene.authored();
    r.press("scrub");
    frames(&mut r, 2);
    assert!(r.scene.overriding(), "{}", r.said());
    assert_eq!(r.scene.authored(), authored);
    r.release(true);
    frames(&mut r, 3);
    assert!(!r.scene.overriding());
    assert_eq!(r.scene.authored(), authored);
    r.press("scrub");
    frames(&mut r, 2);
    r.release(false);
    frames(&mut r, 10);
    assert!(!r.scene.overriding());
    assert_ne!(r.scene.authored(), authored);
    let at: f32 = said_of(&r, "way=").parse().unwrap();
    assert!((at - 0.5).abs() < 0.1, "{at}");
}

#[test]
fn a_pose_not_reached_is_said_to_be_as_near_as_the_rig_gets() {
    let mut r = on_its_way();
    weigh(&mut r, 0.62);
    r.command("studio.shape.go");
    frames(&mut r, 60);
    let said = r.said();
    assert!(said.contains("weight=0.620"), "{said}");
    assert!(said.contains("0.62_on:_as_near"), "{said}");
}

#[test]
fn an_in_between_goes_where_the_shape_is_partly_on_and_strokes_go_into_it() {
    let mut r = on_its_way();
    let (mut ctx, tool) = r.ctx();
    let refused = tool.on_command(&mut ctx, "studio.shape.inbetween");
    assert!(refused.is_err(), "all of it is on, where it has a sample");
    weigh(&mut r, 0.5);
    let depth = r.session.history.undo_depth();
    r.press("inbetween");
    r.release(false);
    frames(&mut r, 10);
    assert_eq!(r.session.history.undo_depth(), depth + 1, "{}", r.said());
    assert!(r.says("sample=0.50"), "{}", r.said());
    let (mut ctx, tool) = r.ctx();
    assert!(tool.on_command(&mut ctx, "studio.shape.inbetween").is_err());
}

#[test]
fn shapes_are_made_combined_copied_and_deleted_in_one_step_each() {
    let mut r = on_its_way();
    let depth = r.session.history.undo_depth();
    assert!(r.command("studio.shape.new Raise"));
    frames(&mut r, 10);
    assert!(
        r.says("shape=Raise"),
        "the new one is in hand: {}",
        r.said()
    );
    assert_eq!(r.session.history.undo_depth(), depth + 1);
    assert!(r.command("studio.shape.combine"));
    frames(&mut r, 10);
    assert!(r.says("shape=Raise_ElbowBulge_L"), "{}", r.said());
    assert_eq!(r.session.history.undo_depth(), depth + 2);
    assert!(r.command("studio.shape.duplicate"));
    frames(&mut r, 10);
    assert!(r.says("shape=Raise_ElbowBulge_L_copy"), "{}", r.said());
    assert!(r.command("studio.shape.rename Both"));
    frames(&mut r, 10);
    assert!(r.says("shape=Both"), "{}", r.said());
    // A name that is taken is refused, and the shape stays in hand.
    assert!(r.command("studio.shape.rename Raise"));
    assert!(land_here(&mut r.scene, &mut r.session).is_err());
    frames(&mut r, 10);
    assert!(r.says("shape=Both") && r.said().contains("refused="));
    assert!(r.command("studio.shape.delete"));
    frames(&mut r, 10);
    assert!(r.said().is_empty() || !r.said().contains("shape=Both"));
}

#[test]
fn a_new_shape_that_throws_another_off_says_so_where_it_is_plain_to_see() {
    for (by, told) in [(-1.0, false), (0.3, false), (3.11, true)] {
        let mut r = on_its_way();
        let depth = r.session.history.undo_depth();
        r.scene.throws_off = by;
        r.command("studio.shape.new Raise");
        frames(&mut r, 10);
        let said = r.said();
        assert_eq!(said.contains("throws_Arm_up_off"), told, "{by}: {said}");
        assert!(!said.contains("3.11"), "a number says nothing: {said}");
        assert!(said.contains("shape=Raise"), "{said}");
        assert_eq!(r.session.history.undo_depth(), depth + 1);
    }
}

#[test]
fn a_shape_is_mirrored_to_the_one_named_for_the_other_side() {
    let mut r = on_its_way();
    let (mut ctx, tool) = r.ctx();
    let none = tool
        .on_command(&mut ctx, "studio.shape.mirror")
        .unwrap_err();
    assert_eq!(none.message, "There is no ElbowBulge_R to mirror to");
    r.command("studio.shape.new ElbowBulge_R");
    frames(&mut r, 10);
    r.command("studio.shape.select ElbowBulge_L");
    frames(&mut r, 10);
    let depth = r.session.history.undo_depth();
    assert!(r.command("studio.shape.mirror"));
    frames(&mut r, 4);
    assert_eq!(r.session.history.undo_depth(), depth + 1);
    assert_eq!(
        r.session.history.clone().undo(),
        Some("Mirror ElbowBulge_L to ElbowBulge_R")
    );
    assert!(
        r.said().contains("Mirrored_ElbowBulge_L_to_ElbowBulge_R"),
        "{}",
        r.said()
    );
    // So does the strip: a shape of one side has the other in its partner.
    r.tap("mirror");
    frames(&mut r, 4);
    assert!(r.says("mirror=off") && r.says("shape=ElbowBulge_L"));
    assert_eq!(r.session.history.undo_depth(), depth + 2, "{}", r.said());
    assert!(r.said().contains("Mirrored_ElbowBulge_L_to_ElbowBulge_R"));
    for (name, other) in [
        ("shoulder_l_up_45", Some("shoulder_r_up_45")),
        ("R_Shldr", Some("L_Shldr")),
        ("jaw_open", None),
    ] {
        assert_eq!(other_side(name).as_deref(), other);
    }
}

#[test]
fn offsets_are_copied_from_one_shape_and_pasted_in_another() {
    let mut r = on_its_way();
    let paste = |r: &mut Rig| {
        let (mut ctx, tool) = r.ctx();
        tool.on_command(&mut ctx, "studio.shape.paste_add")
    };
    assert_eq!(paste(&mut r).unwrap_err().message, "Nothing is copied yet");
    assert!(r.begin(PEN));
    r.drag(PEN, Vec2::new(740.0, 400.0));
    r.end(PEN);
    frames(&mut r, 6);
    assert!(r.command("studio.shape.copy"));
    r.command("studio.shape.new Other");
    frames(&mut r, 10);
    assert!(paste(&mut r).unwrap());
    frames(&mut r, 4);
    let did = |r: &Rig| r.session.history.clone().undo().map(str::to_string);
    assert_eq!(did(&r).as_deref(), Some("Add ElbowBulge_L to Other"));
    for (edit, label) in [
        ("paste_over", "Paste ElbowBulge_L to Other"),
        ("prune", "Drop tiny offsets of Other"),
    ] {
        assert!(r.command(&format!("studio.shape.{edit}")));
        frames(&mut r, 4);
        assert_eq!(did(&r).as_deref(), Some(label));
    }
}

/// A palm that draws gives way to the pen, and one beside the pen draws
/// nothing.
#[test]
fn a_finger_gives_way_to_the_pen_and_its_stroke_is_put_back() {
    let mut r = sculpting(3.0, "grab");
    assert!(r.begin(PointerDevice::Touch));
    r.drag(PointerDevice::Touch, Vec2::new(740.0, 400.0));
    r.frame();
    assert_eq!(r.tool.strokes(), Some(PointerDevice::Touch));
    assert!(r.begin(PEN));
    assert_eq!(r.tool.strokes(), Some(PEN));
    r.end(PointerDevice::Touch);
    assert!(r.begin(PointerDevice::Touch) && r.says("stroke=yes"));
    assert_eq!(r.tool.strokes(), Some(PEN));
    r.drag(PEN, Vec2::new(740.0, 400.0));
    r.end(PEN);
    assert_eq!(r.session.unwritten(), 1);
    assert_eq!(r.tool.strokes(), None);
}

/// Studio turned the beginning of the drag down, and then took the rest of
/// it: the gizmo's drag never ended.
#[test]
fn a_drag_left_to_another_tool_is_left_to_it_until_it_ends() {
    let mut r = sculpting(3.0, "grab");
    let point = Studio::tapped(Vec2::new(720.0, 400.0));
    let on = |device| Gesture::Drag { device, point };
    let end = |device| Gesture::DragEnd { device, point };
    r.session.over_handle = true;
    assert!(!r.begin(PEN));
    r.session.over_handle = false;
    assert!(!r.gesture(on(PEN)) && !r.gesture(end(PEN)));
    // The middle button's, too, and one from before the brush was in hand.
    let middle = Gesture::DragBegin {
        device: PointerDevice::Mouse,
        point,
        modifiers: Modifiers::default(),
        buttons: ovrig_types::Buttons {
            tertiary: true,
            ..Default::default()
        },
    };
    assert!(!r.gesture(middle));
    assert!(!r.gesture(on(PointerDevice::Mouse)) && !r.gesture(end(PointerDevice::Mouse)));
    // The next of either is the brush's again.
    assert!(r.begin(PEN) && r.gesture(on(PEN)) && r.gesture(end(PEN)));
}

#[test]
fn a_mesh_put_down_while_its_stroke_lands_is_let_go_of() {
    for word in [
        "studio.weight.add",
        "studio.shape.select ElbowBulge_L",
        "studio.close",
    ] {
        let mut r = sculpting(3.0, "grab");
        assert!(r.begin(PEN));
        r.drag(PEN, Vec2::new(740.0, 400.0));
        r.end(PEN);
        assert!(shown(&r).is_some(), "it is held until it lands");
        r.open_menu();
        r.command(word);
        for _ in 0..20 {
            r.frame();
        }
        assert!(shown(&r).is_none(), "{word}: {}", r.said());
    }
}

#[test]
fn a_preview_goes_with_the_workspace() {
    let mut wiggled = Rig::at(0.0);
    wiggled.command("studio.wiggle 0.5");
    let mut held = shaped();
    held.command("studio.shape.hold on");
    for mut r in [wiggled, held] {
        r.settle();
        frames(&mut r, 6);
        assert!(r.scene.overriding(), "{}", r.said());
        // An edit on its way holds the scene as it is until it is there.
        r.session.landing = true;
        let (mut ctx, tool) = r.ctx();
        assert!(!tool.put_away(&mut ctx).unwrap(), "it is asked again");
        r.session.landing = false;
        let (mut ctx, tool) = r.ctx();
        assert!(tool.put_away(&mut ctx).unwrap());
        assert!(!r.scene.overriding() && r.says("task=none"));
    }
}

/// The control the demo's pose goes by, keyed twice.
fn key_the_control(r: &mut Rig) -> PathId {
    let of = r.tool.shape().unwrap().shape.clone();
    let goal = r.scene.pose_goal(of.driver.unwrap(), 1.0).unwrap();
    let (control, _) = goal.values[0];
    let key = |time: f64| Command::SetValues {
        attribute: control,
        time,
        values: vec![0.0],
    };
    let commands = vec![key(1.0), key(20.0)];
    let label = "Key".into();
    r.session.commit(Transaction { label, commands }, false);
    frames(r, 8);
    control
}

#[test]
fn a_keyed_control_goes_to_the_pose_by_a_key() {
    let mut r = on_its_way();
    let control = key_the_control(&mut r);
    assert!(r.command("studio.shape.go"));
    frames(&mut r, 60);
    assert_eq!(said_of(&r, "way="), "1.00", "{}", r.said());
    assert!(!r.scene.overriding());
    let time = r.session.time();
    // It is a key: the ones it had are as they were.
    r.session.set_time(20.0);
    r.scene.set_time(20.0).unwrap();
    assert_eq!(r.scene.attribute_value(control), Some(vec![0.0]));
    r.scene.set_time(time).unwrap();
}

#[test]
fn a_way_that_an_edit_overtook_is_found_again_and_not_in_a_frame() {
    let mut r = on_its_way();
    key_the_control(&mut r);
    frames(&mut r, 30);
    let still = r.scene.authored();
    assert_eq!(r.tool.road.finding(), (false, Some(still)));
    r.session.undo();
    for _ in 0..30 {
        r.frame();
        if r.tool.road.finding().0 {
            break;
        }
    }
    assert!(r.tool.road.finding().0, "it is found once the stage stands");
    // It lands behind the answer, and before the tool has looked.
    r.session.redo();
    r.frame();
    assert_ne!(r.scene.authored(), still);
    assert_eq!(r.tool.road.finding(), (false, Some(still)), "not taken");
    frames(&mut r, 30);
    let now = r.scene.authored();
    assert_eq!(r.tool.road.finding(), (false, Some(now)));
}

#[test]
fn a_control_that_does_not_hold_the_pose_is_named() {
    let mut r = on_its_way();
    let control = key_the_control(&mut r);
    // Told to write its default, which its keys are stronger than.
    r.session.edit_keys.insert(control, false);
    assert!(r.command("studio.shape.go"));
    frames(&mut r, 60);
    assert_eq!(said_of(&r, "way="), "0.00", "{}", r.said());
    assert!(r.said().contains("did_not_go_there"), "{}", r.said());
}

#[test]
fn an_edit_of_shapes_goes_by_its_own_result_and_not_by_the_steps_there_are() {
    let mut r = on_its_way();
    // Taken back before the tool looks: the depth is as it was, and nothing
    // was refused.
    r.command("studio.shape.new Both");
    land_here(&mut r.scene, &mut r.session).unwrap();
    r.session.undo();
    frames(&mut r, 6);
    assert!(!r.said().contains("refused="), "{}", r.said());
    assert!(r.says("shape=ElbowBulge_L"), "{}", r.said());
}

/// What a brush can hold ahead of the stage.
fn holding(what: &str) -> Rig {
    let mut r = match what {
        "wiggle" => Rig::at(0.0),
        _ => shaped(),
    };
    match what {
        "stroke" => {
            assert!(r.begin(PEN) && r.says("stroke=yes"));
            r.drag(PEN, Vec2::new(740.0, 400.0));
        }
        "wiggle" => assert!(r.command("studio.wiggle 0.5")),
        "hold" => assert!(r.command("studio.shape.hold on")),
        _ => assert!(r.command("studio.before on")),
    }
    r.session.landing = what == "stroke";
    for _ in 0..6 {
        r.draw();
    }
    r.session.landing = false;
    assert!(holds(&r), "{what}: {}", r.said());
    r
}

fn holds(r: &Rig) -> bool {
    r.scene.overriding() || shown(r).is_some()
}

const HOLDINGS: [&str; 4] = ["stroke", "wiggle", "hold", "before"];

#[test]
fn another_selection_leaves_what_is_in_hand_and_done_takes_it_all_away() {
    for what in HOLDINGS {
        let mut r = holding(what);
        let other = r.scene.path_id("/Rig/Arm_L/hand_ctl").unwrap();
        r.session.selection.apply(SelectMode::Replace, &[other]);
        frames(&mut r, 3);
        assert!(holds(&r) && !r.says("task=none"), "{what}: {}", r.said());
        r.command("studio.close");
        frames(&mut r, 3);
        assert!(!holds(&r) && r.says("task=none"), "{what}: {}", r.said());
        assert_eq!(r.session.selection.items(), [other]);
    }
}

#[test]
fn a_mesh_or_shape_that_is_gone_takes_all_that_was_held_with_it() {
    for what in HOLDINGS {
        let mut r = holding(what);
        // The skin's making is undone; the shape is deleted by another tool.
        match r.tool.shape().map(|of| of.shape.prim) {
            Some(prim) => r.session.commit(
                Transaction {
                    label: "Delete".into(),
                    commands: vec![Command::Shape(ShapeEdit::Remove { prims: vec![prim] })],
                },
                false,
            ),
            None => r.session.undo(),
        }
        r.session.structure_epoch += 1;
        frames(&mut r, 6);
        assert!(!holds(&r) && r.says("task=none"), "{what}: {}", r.said());
    }
}

#[test]
fn a_reload_of_the_stage_keeps_the_brush_and_leaves_nothing_behind_it() {
    for what in HOLDINGS {
        let mut r = holding(what);
        // The scene is built again: what it held is gone, and the rig is
        // another as far as anyone can tell.
        r.scene.set_overrides(&[]).unwrap();
        r.session.structure_epoch += 1;
        frames(&mut r, 6);
        assert!(!r.says("task=none"), "{what}: {}", r.said());
        if what == "hold" || what == "before" {
            assert!(r.scene.overriding(), "it is held on still: {what}");
        }
        r.command("studio.close");
        frames(&mut r, 3);
        assert!(!holds(&r), "{what}: {}", r.said());
    }
}

#[test]
fn another_file_starts_with_nothing_held() {
    for what in HOLDINGS {
        let mut r = holding(what);
        // As the app does it: another scene and session, the tool kept.
        r.scene = NullScene::new();
        r.session = Session::new(r.scene.time_range());
        r.session.workspace = WORKSPACE;
        r.tool.stage_opened();
        frames(&mut r, 6);
        assert!(!holds(&r) && r.says("task=none"), "{what}: {}", r.said());
        assert_eq!(r.scene.authored(), NullScene::new().authored());
    }
}

#[test]
fn a_shape_is_named_in_a_field_over_its_name() {
    let mut r = shaped();
    assert!(!r.tool.wants_text());
    r.command("studio.shape.rename");
    assert!(r.tool.wants_text());
    let typed = |r: &mut Rig, input: TextInput| {
        let (mut ctx, tool) = r.ctx();
        assert!(tool.on_text(&mut ctx, &input).unwrap());
    };
    // A tap beside it leaves the name as it is, one on it does not.
    let place = r.tool.naming_place(&r.tool.stage(PANE)).unwrap().field;
    r.tool.blur(PANE, place.min + Vec2::new(4.0, 4.0));
    assert!(r.tool.wants_text());
    r.tool.blur(PANE, SKIN);
    assert!(!r.tool.wants_text());
    r.command("studio.shape.rename");
    typed(&mut r, TextInput::Insert("_2".into()));
    typed(&mut r, TextInput::Submit);
    frames(&mut r, 8);
    assert!(r.says("shape=ElbowBulge_L_2"), "{}", r.said());
    assert_eq!(
        r.session.history.clone().undo(),
        Some("Rename ElbowBulge_L to ElbowBulge_L_2")
    );
}

#[test]
fn the_shape_under_the_pen_is_fixed_from_animate() {
    // A shape that moves the skin there.
    let mut r = shaped();
    assert!(r.begin(PEN));
    r.drag(PEN, Vec2::new(740.0, 400.0));
    r.end(PEN);
    frames(&mut r, 6);
    r.command("studio.close");
    r.session.workspace = "animate";
    r.tool.aimed = Aimed::default();
    assert!(
        r.tool.menu_rows(&r.session).is_empty(),
        "nothing is aimed at"
    );
    // The press on the skin selected the control behind it.
    let control = r.scene.path_id("/Rig/Arm_L/hand_ctl").unwrap();
    r.session.selection.apply(SelectMode::Replace, &[control]);
    r.session.menu_at = Some(SKIN);
    let (mut ctx, tool) = r.ctx();
    tool.menu_opening(&mut ctx);
    let rows = r.tool.menu_rows(&r.session);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].label, "Fix the shape here");
    let id = rows[0].id.clone();
    assert!(r.command(&id));
    assert_eq!(r.session.workspace, WORKSPACE);
    let mesh = r.scene.path_id("/Model/Body").unwrap();
    assert_eq!(r.session.selection.items(), [mesh], "no gizmo in the way");
    r.settle();
    assert!(r.says("shape=ElbowBulge_L") && r.says("brush=grab"));
}

#[test]
fn a_shape_being_made_is_said_at_once_and_holds_the_pen() {
    let mut r = shaped();
    for edit in ["new Other", "duplicate"] {
        assert!(r.command(&format!("studio.shape.{edit}")));
        r.session.landing = true;
        for _ in 0..600 {
            r.draw();
        }
        assert_eq!(r.tool.notice.why(), Some("Making the shape..."), "{edit}");
        assert!(r.says("state=making"), "{}", r.said());
        let begins = Gesture::Tap {
            device: PEN,
            position: SKIN,
            modifiers: Modifiers::default(),
        };
        let (mut ctx, tool) = r.ctx();
        assert!(!tool.goes_on(&mut ctx, &begins), "it is for the new one");
        r.session.landing = false;
        let (mut ctx, tool) = r.ctx();
        assert!(tool.not_yet(&mut ctx, &begins));
        frames(&mut r, 4);
        assert_eq!(r.tool.notice.why(), None);
        for _ in 0..2000 {
            if !r.says("state=opening") {
                break;
            }
            r.frame();
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        let (mut ctx, tool) = r.ctx();
        assert!(!tool.not_yet(&mut ctx, &begins));
    }
}

#[test]
fn an_undo_of_a_name_keeps_the_shape_in_hand() {
    let mut r = shaped();
    r.command("studio.shape.rename Bulge");
    frames(&mut r, 6);
    assert!(r.says("shape=Bulge"), "{}", r.said());
    for name in ["ElbowBulge_L", "Bulge", "ElbowBulge_L"] {
        match name {
            "Bulge" => r.session.redo(),
            _ => r.session.undo(),
        }
        frames(&mut r, 6);
        assert!(r.says(&format!("shape={name}")), "{}", r.said());
        assert_eq!(r.session.said, None);
    }
}

#[test]
fn an_in_between_a_combo_and_a_mirror_hold_the_pen_too() {
    let mut r = on_its_way();
    r.command("studio.shape.new ElbowBulge_R");
    frames(&mut r, 10);
    for edit in ["combine", "mirror", "inbetween"] {
        r.command("studio.shape.select ElbowBulge_L");
        weigh(&mut r, if edit == "inbetween" { 0.5 } else { 1.0 });
        frames(&mut r, 10);
        r.settle();
        let begins = Gesture::Tap {
            device: PEN,
            position: SKIN,
            modifiers: Modifiers::default(),
        };
        let (mut ctx, tool) = r.ctx();
        assert!(!tool.not_yet(&mut ctx, &begins), "{edit}: ready before");
        let depth = r.session.history.undo_depth();
        assert!(r.command(&format!("studio.shape.{edit}")));
        let (mut ctx, tool) = r.ctx();
        assert!(tool.not_yet(&mut ctx, &begins), "{edit}");
        frames(&mut r, 10);
        assert_eq!(r.session.history.undo_depth(), depth + 1, "{edit}");
    }
}

#[test]
fn a_stroke_for_a_shape_that_is_refused_is_not_drawn_on_the_one_in_hand() {
    let mut r = on_its_way();
    assert!(r.command("studio.shape.duplicate"));
    frames(&mut r, 10);
    assert!(r.command("studio.shape.select ElbowBulge_L"));
    frames(&mut r, 10);
    r.settle();
    assert!(r.says("shape=ElbowBulge_L"), "{}", r.said());
    assert!(r.command("studio.shape.rename ElbowBulge_L_copy"));
    let mut point = Studio::tapped(SKIN);
    point.time = r.clock;
    assert!(land_here(&mut r.scene, &mut r.session).is_err());
    frames(&mut r, 4);
    let depth = r.session.history.undo_depth();
    for late in [false, true] {
        if late {
            point.time = r.clock;
        }
        let begins = Gesture::DragBegin {
            device: PEN,
            point,
            modifiers: Modifiers::default(),
            buttons: Default::default(),
        };
        r.gesture(begins);
        assert_eq!(r.says("stroke=yes"), late, "{}", r.said());
    }
    assert_eq!(r.session.history.undo_depth(), depth);
}

/// Whether a tap of the pen on the skin waits, and whether it goes on.
fn pen_waits(r: &mut Rig) -> [bool; 2] {
    let begins = Gesture::Tap {
        device: PEN,
        position: SKIN,
        modifiers: Modifiers::default(),
    };
    let (mut ctx, tool) = r.ctx();
    [
        tool.not_yet(&mut ctx, &begins),
        tool.goes_on(&mut ctx, &begins),
    ]
}

#[test]
fn what_is_chosen_while_a_shape_is_made_stays_in_hand() {
    for edit in ["new Other", "duplicate", "combine", "rename Other"] {
        let mut r = on_its_way();
        r.command("studio.shape.new Third");
        frames(&mut r, 10);
        assert!(r.says("shape=Third"), "{}", r.said());
        r.command(&format!("studio.shape.{edit}"));
        assert_eq!(pen_waits(&mut r), [true, false], "{edit}");
        r.command("studio.shape.select ElbowBulge_L");
        for _ in 0..2000 {
            r.draw();
            if r.says("state=ready") {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        assert_eq!(pen_waits(&mut r), [false, true], "{edit}: drawn there");
        frames(&mut r, 10);
        assert!(r.says("shape=ElbowBulge_L"), "{edit}: {}", r.said());
    }
}

#[test]
fn a_brush_put_away_while_a_shape_is_made_stays_away() {
    for edit in ["new Other", "duplicate", "rename Other"] {
        let mut r = shaped();
        r.command(&format!("studio.shape.{edit}"));
        r.command("studio.close");
        frames(&mut r, 10);
        assert!(!r.tool.open(), "{edit}: {}", r.said());
    }
    // With none out, the first shape made brings it.
    let mut r = Rig::new();
    r.aim(3.0);
    r.open_menu();
    r.command("studio.shape.new Other");
    frames(&mut r, 10);
    assert!(r.says("shape=Other"), "{}", r.said());
}

#[test]
fn a_shape_chosen_while_it_is_changed_still_holds_the_pen() {
    let mut r = shaped();
    r.command("studio.shape.rename Other");
    r.command("studio.shape.select ElbowBulge_L");
    assert_eq!(pen_waits(&mut r), [true, false]);
    frames(&mut r, 10);
    assert!(r.says("shape=Other"), "{}", r.said());
}
