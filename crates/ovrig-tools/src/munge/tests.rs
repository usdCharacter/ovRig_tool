//! The editor worked by a finger and a pen, with the null scene behind it.

use super::*;
use ovrig_render::NullRenderer;
use ovrig_scene::{land_here, NullScene};
use ovrig_types::{Buttons, MeshHit, MeshTopology, Modifiers};

const PEN: PointerDevice = PointerDevice::Pen;
const FINGER: PointerDevice = PointerDevice::Touch;

/// The editor open on `/Prop` in the Animate workspace.
struct Bench {
    scene: NullScene,
    session: Session,
    view: ViewState,
    viewport: Viewport,
    munge: Munge,
    now: f64,
}

impl Bench {
    fn new(declare: impl FnOnce(&mut NullScene)) -> Bench {
        let mut scene = NullScene::new();
        declare(&mut scene);
        let mut session = Session::new(scene.time_range());
        session.workspace = "animate";
        let prim = scene.path_id("/Prop").unwrap();
        session.selection.apply(SelectMode::Replace, &[prim]);
        let rect = Rect::from_xywh(0.0, 0.0, 1600.0, 900.0);
        let mut view = ViewState {
            rect,
            ..Default::default()
        };
        // Down on the ground from four units up: right is +x and up is -z.
        view.camera.world_from_camera = [
            1.0, 0.0, 0.0, 0.0, 0.0, 0.0, -1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 4.0, 0.0, 1.0,
        ];
        let mut viewport = Viewport::new(Box::<NullRenderer>::default(), 1600, 900);
        viewport.rect = rect;
        let mut bench = Bench {
            scene,
            session,
            view,
            viewport,
            munge: Munge::default(),
            now: 0.0,
        };
        assert!(bench.command("munge.open"));
        bench.settle();
        bench
    }

    fn command(&mut self, command: &str) -> bool {
        let mut ctx = ToolContext {
            session: &mut self.session,
            scene: &mut self.scene,
            view: &self.view,
        };
        self.munge.on_command(&mut ctx, command).unwrap()
    }

    fn frame(&mut self) {
        self.now += 1.0 / 60.0;
        self.viewport.clock = self.now;
        self.viewport.editor_overlay = Default::default();
        self.viewport.claims.clear();
        self.viewport.tap_claims.clear();
        let mut ctx = ToolContext {
            session: &mut self.session,
            scene: &mut self.scene,
            view: &self.view,
        };
        self.munge.draw(&mut ctx, &mut self.viewport).unwrap();
        land_here(&mut self.scene, &mut self.session).unwrap();
    }

    /// Lands what was written and lets everything come to rest.
    fn settle(&mut self) {
        for _ in 0..90 {
            self.frame();
        }
    }

    fn send(&mut self, gesture: Gesture) -> bool {
        let mut ctx = ToolContext {
            session: &mut self.session,
            scene: &mut self.scene,
            view: &self.view,
        };
        self.munge.on_gesture(&mut ctx, &gesture).unwrap()
    }

    fn point(&self, at: Vec2, pressure: f32) -> StrokePoint {
        StrokePoint {
            position: at,
            pressure,
            tilt: Vec2::default(),
            contact_size: 0.0,
            time: self.now,
        }
    }

    fn down(&mut self, device: PointerDevice, at: Vec2, pressure: f32) -> bool {
        let point = self.point(at, pressure);
        self.send(Gesture::DragBegin {
            device,
            point,
            modifiers: Modifiers::default(),
            buttons: Buttons::default(),
        })
    }

    fn to(&mut self, device: PointerDevice, at: Vec2, pressure: f32) {
        let point = self.point(at, pressure);
        self.send(Gesture::Drag { device, point });
        self.frame();
    }

    fn up(&mut self, device: PointerDevice, at: Vec2, pressure: f32) {
        let point = self.point(at, pressure);
        self.send(Gesture::DragEnd { device, point });
    }

    /// A drag of `by` from a place, in steps, let go at the end.
    fn drag(&mut self, device: PointerDevice, from: Vec2, by: Vec2) {
        assert!(self.down(device, from, 0.5), "nothing at {from:?}");
        for n in 1..=8 {
            let t = n as f32 / 8.0;
            self.to(device, Vec2::new(from.x + by.x * t, from.y + by.y * t), 0.5);
        }
        self.up(device, from + by, 0.5);
        self.settle();
    }

    fn tap(&mut self, device: PointerDevice, at: Vec2) -> bool {
        let taken = self.send(Gesture::Tap {
            device,
            position: at,
            modifiers: Modifiers::default(),
        });
        self.settle();
        taken
    }

    fn find(&mut self, what: &str) -> Vec2 {
        self.munge
            .target(self.view.rect, what)
            .unwrap_or_else(|| panic!("no {what} in {:?}", self.munge.describe()))
    }

    /// Opens a property by a tap on its name.
    fn open(&mut self, name: &str) {
        let at = self.find(&format!("name:{name}"));
        assert!(self.tap(FINGER, at));
        assert!(
            self.said().contains(&format!("focus={name}")),
            "{}",
            self.said()
        );
    }

    fn said(&self) -> String {
        self.munge.describe().unwrap()
    }

    fn numbers(&mut self, name: &str) -> Vec<f64> {
        let id = self.scene.path_id(&format!("/Prop.{name}")).unwrap();
        // What is written, whatever is held over it.
        self.scene.value(id, f64::NAN).unwrap().to_vec()
    }

    fn texts(&mut self, name: &str) -> Vec<String> {
        let id = self.scene.path_id(&format!("/Prop.{name}")).unwrap();
        self.scene.value_texts(id).unwrap()
    }

    fn undo(&mut self) {
        self.scene.undo().unwrap();
        self.settle();
    }
}

fn near(a: &[f64], b: &[f64]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-3)
}

fn with(name: &'static str, ty: &'static str, values: &'static [f64]) -> Bench {
    Bench::new(|scene| {
        scene.declare_numbers(&format!("/Prop.{name}"), ty, values.to_vec());
    })
}

/// A flat grid of `n` by `n` quads, two units across, facing up.
fn grid(n: u32) -> (Vec<f32>, MeshTopology) {
    let mut points = Vec::new();
    for row in 0..=n {
        for column in 0..=n {
            points.extend([
                column as f32 / n as f32 * 2.0 - 1.0,
                0.0,
                1.0 - row as f32 / n as f32 * 2.0,
            ]);
        }
    }
    let mut topology = MeshTopology::default();
    for row in 0..n {
        for column in 0..n {
            let a = row * (n + 1) + column;
            topology.counts.push(4);
            topology.indices.extend([a, a + n + 1, a + n + 2, a + 1]);
        }
    }
    (points, topology)
}

#[test]
fn a_drag_along_a_strip_moves_its_number_and_is_one_undo() {
    let mut b = with("size", "double", &[2.0]);
    let at = b.find("strip:size");
    assert!(b.down(FINGER, at, 1.0));
    for n in 1..=10 {
        b.to(FINGER, Vec2::new(at.x + 10.0 * n as f32, at.y), 1.0);
        // Nothing is written while the finger is down.
        assert_eq!(b.numbers("size"), [2.0]);
        assert!(b.session.outbox.is_empty());
    }
    b.up(FINGER, Vec2::new(at.x + 100.0, at.y), 1.0);
    b.settle();
    let moved = b.numbers("size")[0];
    assert!(moved > 2.4, "{moved}");
    b.undo();
    assert_eq!(b.numbers("size"), [2.0]);
}

#[test]
fn a_finger_that_strays_up_moves_the_number_finer() {
    let run = |stray: f32| {
        let mut b = with("size", "double", &[2.0]);
        let at = b.find("strip:size");
        assert!(b.down(PEN, at, 0.4));
        b.to(PEN, Vec2::new(at.x + 12.0, at.y), 0.4);
        b.to(PEN, Vec2::new(at.x + 12.0, at.y + stray), 0.4);
        let from = b.munge.strips[0].pad.numbers[0];
        b.to(PEN, Vec2::new(at.x + 112.0, at.y + stray), 0.4);
        b.munge.strips[0].pad.numbers[0] - from
    };
    let (level, finer, coarser) = (run(0.0), run(-130.0), run(130.0));
    assert!(finer > 0.0 && finer < level * 0.3, "{finer} {level}");
    assert!(coarser > level * 3.0, "{coarser} {level}");
}

#[test]
fn a_firm_press_keeps_to_whole_steps() {
    let mut b = with("size", "double", &[2.13]);
    let at = b.find("strip:size");
    assert!(b.down(PEN, at, 0.95));
    b.to(PEN, Vec2::new(at.x + 60.0, at.y), 0.95);
    b.to(PEN, Vec2::new(at.x + 87.0, at.y), 0.95);
    // The pressure goes before the pen does, and the step stays.
    b.to(PEN, Vec2::new(at.x + 88.0, at.y), 0.4);
    b.up(PEN, Vec2::new(at.x + 89.0, at.y), 0.0);
    b.settle();
    let moved = b.numbers("size")[0];
    assert_ne!(moved, 2.13);
    let tenths = moved * 10.0;
    assert!((tenths - tenths.round()).abs() < 1e-6, "{moved}");
}

#[test]
fn a_drag_that_sets_out_up_scrolls_and_moves_nothing() {
    let mut b = Bench::new(|scene| {
        for n in 0..40 {
            scene.declare_numbers(&format!("/Prop.v{n:02}"), "double", vec![1.0]);
        }
    });
    let at = b.find("strip:v05");
    b.drag(FINGER, at, Vec2::new(4.0, -160.0));
    assert!(b.munge.scroll.at > 100.0, "{}", b.munge.scroll.at);
    assert_eq!(b.numbers("v05"), [1.0]);
    // Past the end it gives, and comes back.
    let at = middle(b.munge.panel);
    assert!(b.down(FINGER, at, 1.0));
    for n in 1..=8 {
        b.to(FINGER, Vec2::new(at.x, at.y + 100.0 * n as f32), 1.0);
    }
    assert!(b.munge.scroll.at < 0.0);
    b.up(FINGER, Vec2::new(at.x, at.y + 800.0), 1.0);
    b.settle();
    assert!(b.munge.scroll.at.abs() < 0.5, "{}", b.munge.scroll.at);
}

#[test]
fn a_flag_is_thrown_and_tapped() {
    let mut b = with("on", "bool", &[0.0]);
    let at = b.find("strip:on");
    b.drag(FINGER, at, Vec2::new(60.0, 0.0));
    assert_eq!(b.numbers("on"), [1.0]);
    let right = Vec2::new(b.munge.value_rect(0.0).max.x - 12.0, at.y);
    b.tap(PEN, right);
    assert_eq!(b.numbers("on"), [0.0]);
}

#[test]
fn whole_numbers_and_limits_are_kept_to() {
    let mut b = Bench::new(|scene| {
        scene.declare_numbers("/Prop.count", "int", vec![3.0]);
        let weight = scene.declare_numbers("/Prop.weight", "float", vec![0.5]);
        scene.limit(weight, 0.0, 1.0);
    });
    let at = b.find("strip:count");
    b.drag(PEN, at, Vec2::new(120.0, 0.0));
    let count = b.numbers("count")[0];
    assert!(count > 3.0 && count.fract() == 0.0, "{count}");
    let at = b.find("strip:weight");
    b.drag(PEN, at, Vec2::new(900.0, 0.0));
    assert_eq!(b.numbers("weight"), [1.0]);
}

#[test]
fn a_typed_number_is_held_to_what_the_rig_takes_and_shows_it() {
    for (strict, typed, kept) in [
        (true, "-0.4", 0.0),
        (true, "7", 1.0),
        (true, "0.25", 0.25),
        (false, "7", 7.0),
    ] {
        let mut b = Bench::new(|scene| {
            let weight = scene.declare_numbers("/Prop.weight", "float", vec![0.5]);
            scene.limit(weight, 0.0, 1.0);
            if strict {
                scene.be_strict(weight);
            }
        });
        b.open("weight");
        let at = b.find("type");
        b.tap(PEN, at);
        assert!(b.munge.wants_text());
        let mut ctx = ToolContext {
            session: &mut b.session,
            scene: &mut b.scene,
            view: &b.view,
        };
        for _ in 0..3 {
            b.munge.on_text(&mut ctx, &TextInput::Backspace).unwrap();
        }
        for input in [TextInput::Insert(typed.into()), TextInput::Submit] {
            b.munge.on_text(&mut ctx, &input).unwrap();
        }
        assert_eq!(b.munge.pad.as_ref().unwrap().numbers, [kept]);
        b.settle();
        assert_eq!(b.numbers("weight"), [kept]);
    }
}

#[test]
fn a_vector_moves_a_lane_at_a_time_or_all_by_its_name() {
    let mut b = with("xformOp:scale", "double3", &[1.0, 1.0, 1.0]);
    b.open("xformOp:scale");
    let at = b.find("lane:1");
    b.drag(PEN, at, Vec2::new(80.0, 0.0));
    let v = b.numbers("xformOp:scale");
    assert!(v[1] > 1.1 && v[0] == 1.0 && v[2] == 1.0, "{v:?}");
    b.undo();
    let at = b.find("name:xformOp:scale");
    b.drag(FINGER, at, Vec2::new(80.0, 0.0));
    let v = b.numbers("xformOp:scale");
    assert!(v[0] > 1.1 && v[0] == v[1] && v[1] == v[2], "{v:?}");
}

#[test]
fn a_place_is_carried_across_the_screen_and_shown_at_once() {
    let (points, topology) = grid(4);
    let mut b = Bench::new(|scene| {
        scene.add_solid("/Prop/Body", &points, topology);
        scene.declare_numbers("/Prop.xformOp:translate", "double3", vec![0.0; 3]);
    });
    b.open("xformOp:translate");
    let at = b.find("figure");
    assert!(b.down(FINGER, at, 1.0));
    b.to(FINGER, Vec2::new(at.x + 90.0, at.y - 60.0), 1.0);
    // The mesh under it is held where it will be.
    assert_eq!(b.session.live.worlds.len(), 1);
    b.up(FINGER, Vec2::new(at.x + 90.0, at.y - 60.0), 1.0);
    b.settle();
    let v = b.numbers("xformOp:translate");
    assert!(v.iter().any(|v| v.abs() > 0.05), "{v:?}");
    assert!(b.session.live.worlds.is_empty());
}

#[test]
fn a_rotation_and_a_quaternion_are_turned_as_a_ball() {
    let mut b = with("xformOp:rotateXYZ", "float3", &[0.0; 3]);
    b.open("xformOp:rotateXYZ");
    let at = b.find("figure");
    b.drag(PEN, at, Vec2::new(40.0, 10.0));
    let v = b.numbers("xformOp:rotateXYZ");
    assert!(v.iter().any(|v| v.abs() > 5.0), "{v:?}");

    let mut b = with("xformOp:orient", "quatf", &[1.0, 0.0, 0.0, 0.0]);
    b.open("xformOp:orient");
    let at = b.find("rim");
    b.drag(FINGER, at, Vec2::new(-20.0, 50.0));
    let q = b.numbers("xformOp:orient");
    let length = q.iter().map(|v| v * v).sum::<f64>().sqrt();
    assert!(q[0] < 0.999 && (length - 1.0).abs() < 1e-3, "{q:?}");
}

#[test]
fn a_matrix_is_turned_moved_and_stretched() {
    let mut b = Bench::new(|scene| {
        scene.declare_numbers("/Prop.xformOp:transform", "matrix4d", IDENTITY.to_vec());
    });
    b.open("xformOp:transform");
    let at = b.find("sizer");
    b.drag(PEN, at, Vec2::new(0.0, -60.0));
    let m = b.numbers("xformOp:transform");
    assert!(m[0] > 1.05 && near(&m[12..15], &[0.0; 3]), "{m:?}");
    let at = b.find("mover");
    b.drag(PEN, at, Vec2::new(60.0, 0.0));
    let m = b.numbers("xformOp:transform");
    assert!(m[12..15].iter().any(|v| v.abs() > 0.01), "{m:?}");
    let before = m.clone();
    let at = b.find("figure");
    b.drag(PEN, at, Vec2::new(30.0, 0.0));
    let m = b.numbers("xformOp:transform");
    assert!((m[0] - before[0]).abs() > 1e-3 || (m[2] - before[2]).abs() > 1e-3);
}

#[test]
fn a_colour_goes_round_its_hues_and_is_picked_off_a_wheel() {
    let mut b = with("tint", "color3f", &[0.8, 0.1, 0.1]);
    let at = b.find("strip:tint");
    b.drag(FINGER, at, Vec2::new(90.0, 0.0));
    let turned = b.numbers("tint");
    assert!(!near(&turned, &[0.8, 0.1, 0.1]), "{turned:?}");
    b.open("tint");
    let at = b.find("figure");
    // The middle of the wheel is grey.
    assert!(b.down(PEN, at, 0.4));
    b.up(PEN, at, 0.4);
    b.settle();
    let grey = b.numbers("tint");
    assert!((grey[0] - grey[1]).abs() < 0.05 && (grey[1] - grey[2]).abs() < 0.05);
}

#[test]
fn a_mesh_s_one_colour_goes_round_on_its_strip() {
    let mut b = with("primvars:displayColor", "color3f[]", &[0.1, 0.2, 0.6]);
    let at = b.find("strip:primvars:displayColor");
    assert!(b.down(FINGER, at, 1.0));
    b.to(FINGER, Vec2::new(at.x + 80.0, at.y), 1.0);
    let shown = b.session.live.values[0].numbers.clone();
    assert!(shown[2] < 0.55 || shown[0] > 0.15, "{shown:?}");
    b.up(FINGER, Vec2::new(at.x + 80.0, at.y), 1.0);
    b.settle();
    let v = b.numbers("primvars:displayColor");
    assert_eq!(v.len(), 3);
    assert!(!near(&v, &[0.1, 0.2, 0.6]), "{v:?}");
    assert!(b.session.live.values.is_empty());
}

#[test]
fn a_token_is_flicked_through_and_a_name_has_its_digits_turned() {
    let mut b = Bench::new(|scene| {
        let choices = ["none", "catmullClark", "loop", "bilinear"];
        scene.declare_texts("/Prop.scheme", "token", &["none"], &choices);
        scene.declare_texts("/Prop.take", "string", &["shot_0041"], &[]);
        scene.declare_texts("/Prop.file", "asset", &["./body_v003.usda"], &[]);
    });
    let at = b.find("strip:scheme");
    b.drag(FINGER, at, Vec2::new(-80.0, 0.0));
    assert_ne!(b.texts("scheme"), ["none"]);
    b.open("scheme");
    let at = b.find("drum");
    let was = b.texts("scheme");
    b.drag(PEN, at, Vec2::new(0.0, -36.0));
    assert_ne!(b.texts("scheme"), was);
    let at = b.find("strip:take");
    b.drag(PEN, at, Vec2::new(45.0, 0.0));
    let take = b.texts("take")[0].clone();
    assert!(take.starts_with("shot_00") && take.len() == 9 && take > "shot_0041".into());
    b.open("file");
    let at = b.find("run:0");
    b.drag(FINGER, at, Vec2::new(0.0, -45.0));
    let file = b.texts("file")[0].clone();
    assert!(
        file.starts_with("./body_v0") && file > "./body_v003.usda".into(),
        "{file}"
    );
}

#[test]
fn a_list_is_put_in_order_flung_from_and_written_to() {
    let mut b = Bench::new(|scene| {
        scene.declare_texts("/Prop.order", "token[]", &["a", "b", "c"], &[]);
    });
    b.open("order");
    let at = b.find("row:0");
    b.drag(FINGER, at, Vec2::new(0.0, 50.0));
    assert_eq!(b.texts("order"), ["b", "a", "c"]);
    let at = b.find("row:2");
    b.drag(FINGER, at, Vec2::new(150.0, 0.0));
    assert_eq!(b.texts("order"), ["b", "a"]);
    let at = b.find("add");
    b.tap(PEN, at);
    assert!(b.munge.wants_text());
    let mut ctx = ToolContext {
        session: &mut b.session,
        scene: &mut b.scene,
        view: &b.view,
    };
    for input in [TextInput::Insert("new".into()), TextInput::Submit] {
        b.munge.on_text(&mut ctx, &input).unwrap();
    }
    b.settle();
    assert_eq!(b.texts("order"), ["b", "a", "new"]);
}

#[test]
fn an_array_is_a_wave_to_pull_and_its_elements_have_their_own_pad() {
    let mut b = Bench::new(|scene| {
        scene.declare_numbers("/Prop.primvars:mask", "float[]", vec![0.5; 200]);
    });
    b.open("primvars:mask");
    let at = b.find("wave");
    b.drag(PEN, at, Vec2::new(0.0, -30.0));
    let v = b.numbers("primvars:mask");
    let raised = v.iter().filter(|v| **v > 0.5001).count();
    assert!(raised > 3 && raised < 100, "{raised}");
    assert_eq!(v.len(), 200);
    // The element under the pen is chosen, and has a ruler.
    let element = b.munge.pad.as_ref().unwrap().element;
    assert!((80..120).contains(&element), "{element}");
    let was = v[element];
    let at = b.find("lane:0");
    b.drag(PEN, at, Vec2::new(60.0, 0.0));
    let after = b.numbers("primvars:mask");
    assert!(after[element] > was);
    assert_eq!(after[element - 1], v[element - 1]);
}

#[test]
fn two_fingers_look_closer_at_a_wave() {
    let mut b = Bench::new(|scene| {
        scene.declare_numbers("/Prop.primvars:mask", "float[]", vec![0.5; 1000]);
    });
    b.open("primvars:mask");
    let at = b.find("wave");
    assert!(b.send(Gesture::Navigate {
        pan: Vec2::default(),
        scale: 4.0,
        rotate: 0.0,
        center: at,
    }));
    let (from, to) = b.munge.pad.as_ref().unwrap().window;
    assert!((to - from - 250.0).abs() < 1.0, "{from} {to}");
}

#[test]
fn a_relationship_takes_a_wire_let_go_over_a_mesh() {
    let mut b = Bench::new(|scene| {
        scene.declare_numbers("/Prop.bind", "rel", vec![]);
        let mesh = scene.path_id("/World/Ball").unwrap();
        scene.set_mesh_under(Some(MeshHit {
            mesh,
            face: 0,
            point: 0,
            edge: [0, 1],
            position: [0.0; 3],
            distance: 1.0,
        }));
    });
    b.open("bind");
    let at = b.find("wire");
    b.drag(FINGER, at, Vec2::new(-700.0, 200.0));
    let bind = b.scene.path_id("/Prop.bind").unwrap();
    let ball = b.scene.path_id("/World/Ball").unwrap();
    assert_eq!(b.scene.property_links(bind), [ball]);
    // Flung aside, it is let go of.
    let at = b.find("row:0");
    b.drag(FINGER, at, Vec2::new(160.0, 0.0));
    assert!(b.scene.property_links(bind).is_empty());
}

#[test]
fn the_points_of_a_mesh_open_into_the_mesh() {
    let (points, topology) = grid(24);
    let mut b = Bench::new(|scene| {
        scene.add_solid("/Prop", &points, topology);
    });
    b.open("points");
    for _ in 0..400 {
        if b.munge.sculpt.as_mut().is_some_and(Sculpt::ready) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
        b.frame();
    }
    let on = b
        .munge
        .sculpt
        .as_ref()
        .and_then(|s| s.on_screen(&b.view, 12 * 25 + 12))
        .expect("the middle point is in view");
    assert!(b.down(PEN, on, 0.5));
    for n in 1..=10 {
        b.to(PEN, Vec2::new(on.x, on.y - 6.0 * n as f32), 0.5);
    }
    // Held in the viewport's own copy, not on the stage.
    assert!(b.session.live.points.is_some());
    assert!(b.numbers("points").chunks(3).all(|p| p[1] == 0.0));
    b.up(PEN, Vec2::new(on.x, on.y - 60.0), 0.5);
    b.settle();
    // The finger is gone, and the ring with it.
    assert!(b.munge.sculpt.as_ref().unwrap().over.is_none());
    let v = b.numbers("points");
    let moved = v
        .chunks(3)
        .zip(points.chunks(3))
        .filter(|(a, b)| {
            a.iter()
                .zip(*b)
                .any(|(a, b)| (a - f64::from(*b)).abs() > 1e-5)
        })
        .count();
    assert!(moved > 4 && moved < 400, "{moved}");
    assert_eq!(b.numbers("points").len(), points.len());
    b.undo();
    assert!(b.numbers("points").chunks(3).all(|p| p[1] == 0.0));
}

/// The mesh is with a worker for a while once its points are open. A pen that
/// comes down on it meanwhile, or a tap, is held and not given to whatever
/// lies behind: a marquee would drop the mesh out of the hand.
#[test]
fn a_press_on_a_mesh_still_being_made_ready_is_held_and_draws() {
    let (points, topology) = grid(24);
    let mut b = Bench::new(|scene| {
        scene.add_solid("/Prop", &points, topology);
        scene.set_slow_sculpt(std::time::Duration::from_millis(300));
        let mesh = scene.path_id("/Prop").unwrap();
        scene.set_mesh_under(Some(MeshHit {
            mesh,
            face: 0,
            point: 0,
            edge: [0, 1],
            position: [0.0; 3],
            distance: 4.0,
        }));
    });
    b.open("points");
    let sculpt = b.munge.sculpt.as_mut().unwrap();
    assert!(!sculpt.ready(), "a worker has it");
    let on = sculpt.on_screen(&b.view, 12 * 25 + 12).unwrap();
    let begin = Gesture::DragBegin {
        device: PEN,
        point: b.point(on, 0.5),
        modifiers: Default::default(),
        buttons: Default::default(),
    };
    let tap = Gesture::Tap {
        device: PEN,
        position: on,
        modifiers: Default::default(),
    };
    let not_yet = |b: &mut Bench, gesture: &Gesture| {
        let mut ctx = ToolContext {
            session: &mut b.session,
            scene: &mut b.scene,
            view: &b.view,
        };
        b.munge.not_yet(&mut ctx, gesture)
    };
    assert!(not_yet(&mut b, &begin) && not_yet(&mut b, &tap));
    let under = b.scene.mesh_under();
    let on_mesh = under.lock().unwrap().take();
    assert!(
        !not_yet(&mut b, &tap),
        "beside the mesh nothing waits for it"
    );
    *under.lock().unwrap() = on_mesh;
    let began = std::time::Instant::now();
    while not_yet(&mut b, &begin) {
        assert!(began.elapsed().as_secs() < 5);
        b.frame();
    }
    assert!(b.send(begin));
    b.to(PEN, Vec2::new(on.x, on.y - 60.0), 0.5);
    b.up(PEN, Vec2::new(on.x, on.y - 60.0), 0.5);
    b.settle();
    assert_eq!(b.session.history.undo_depth(), 1);
    let was: Vec<f64> = points.iter().map(|v| f64::from(*v)).collect();
    assert!(!near(&b.numbers("points"), &was));
}

#[test]
fn a_second_pull_begins_and_moves_points_while_the_first_is_being_written() {
    let (points, topology) = grid(24);
    let mut b = Bench::new(|scene| {
        scene.add_solid("/Prop", &points, topology);
    });
    b.open("points");
    for _ in 0..400 {
        if b.munge.sculpt.as_mut().is_some_and(Sculpt::ready) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
        b.frame();
    }
    let middle = 12 * 25 + 12;
    let on = b
        .munge
        .sculpt
        .as_ref()
        .and_then(|s| s.on_screen(&b.view, middle))
        .expect("the middle point is in view");
    let up = |by: f32| Vec2::new(on.x, on.y - by);
    assert!(b.down(PEN, on, 0.5));
    b.to(PEN, up(40.0), 0.5);
    b.up(PEN, up(40.0), 0.5);
    assert_eq!(b.session.outbox.len(), 1);
    // The scene goes off with it, as the app sends it, and the tool is asked
    // whether it wants one.
    let first = std::mem::take(&mut b.session.outbox);
    b.session.landing = true;
    let mut away = ovrig_scene::Away::new(b.scene.time_range());
    let at = up(40.0);
    let mut ctx = ToolContext {
        session: &mut b.session,
        scene: &mut away,
        view: &b.view,
    };
    let point = |position| StrokePoint {
        position,
        pressure: 0.5,
        tilt: Vec2::default(),
        contact_size: 0.0,
        time: 0.0,
    };
    let begin = Gesture::DragBegin {
        device: PEN,
        point: point(at),
        modifiers: Default::default(),
        buttons: Default::default(),
    };
    assert!(b.munge.goes_on(&mut ctx, &begin));
    let stamp = ctx.session.live.points.as_ref().unwrap().stamp;
    assert!(b.munge.on_gesture(&mut ctx, &begin).unwrap());
    let carry = Gesture::Drag {
        device: PEN,
        point: point(up(80.0)),
    };
    assert!(b.munge.on_gesture(&mut ctx, &carry).unwrap());
    b.munge.sculpts(&mut ctx, 0.0);
    let live = ctx.session.live.points.as_ref().unwrap();
    let moved = live.touched.since(stamp, live.stamp).unwrap().len();
    assert!(moved > 0 && moved < points.len() / 3, "{moved} are told");
    let end = Gesture::DragEnd {
        device: PEN,
        point: point(up(80.0)),
    };
    assert!(b.munge.on_gesture(&mut ctx, &end).unwrap());
    // It is back: both land, in order, and the second on top of the first.
    b.session.landing = false;
    let shown = b.session.live.points.as_ref().unwrap().points.clone();
    b.session.outbox.splice(0..0, first);
    b.settle();
    let v = b.numbers("points");
    assert!(b.session.live.points.is_none());
    let most = v
        .iter()
        .zip(&shown)
        .fold(0.0f64, |m, (a, b)| m.max((a - f64::from(*b)).abs()));
    assert!(most < 1e-4, "{most}");
    b.undo();
    b.undo();
    assert!(b.numbers("points").chunks(3).all(|p| p[1] == 0.0));
}

#[test]
fn a_stroke_that_misses_the_mesh_turns_the_camera_and_keeps_the_mesh() {
    let (points, topology) = grid(6);
    let mut b = Bench::new(|scene| {
        scene.add_solid("/Prop", &points, topology);
    });
    b.open("points");
    for _ in 0..400 {
        if b.munge.sculpt.as_mut().is_some_and(Sculpt::ready) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
        b.frame();
    }
    let beside = Vec2::new(60.0, 840.0);
    assert!(b.down(FINGER, beside, 1.0));
    b.to(FINGER, Vec2::new(100.0, 850.0), 1.0);
    assert_eq!(b.session.turn, Vec2::new(40.0, 10.0));
    b.up(FINGER, Vec2::new(100.0, 850.0), 1.0);
    b.settle();
    assert!(b.said().contains("focus=points"), "{}", b.said());
    assert!(!b.session.selection.is_empty());
}

#[test]
fn a_finger_gives_way_to_the_pen_and_what_it_drew_is_put_back() {
    let (points, topology) = grid(24);
    let mut b = Bench::new(|scene| {
        scene.add_solid("/Prop", &points, topology);
    });
    b.open("points");
    for _ in 0..400 {
        if b.munge.sculpt.as_mut().is_some_and(Sculpt::ready) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
        b.frame();
    }
    let was = b.numbers("points");
    let at = b
        .munge
        .sculpt
        .as_ref()
        .and_then(|s| s.on_screen(&b.view, 12 * 25 + 12))
        .expect("the middle point is in view");
    let up = Vec2::new(at.x, at.y - 60.0);
    // The platform takes a finger's stroke back.
    assert!(b.down(FINGER, at, 1.0));
    b.to(FINGER, up, 1.0);
    b.frame();
    assert_eq!(b.munge.strokes(), Some(FINGER));
    assert!(b.send(Gesture::Cancel));
    b.settle();
    assert_eq!(b.munge.strokes(), None);
    assert_eq!(b.numbers("points"), was);
    assert_eq!(b.session.history.undo_depth(), 0);
    // The pen takes over, and a finger beside it draws nothing.
    assert!(b.down(FINGER, at, 1.0));
    b.to(FINGER, up, 1.0);
    assert!(b.down(PEN, at, 1.0));
    b.up(FINGER, up, 1.0);
    assert!(b.down(FINGER, up, 1.0));
    assert_eq!(b.munge.strokes(), Some(PEN));
    b.to(PEN, up, 1.0);
    b.up(PEN, up, 1.0);
    b.settle();
    assert_ne!(b.numbers("points"), was);
    assert_eq!(b.session.history.undo_depth(), 1);
}

#[test]
fn what_is_dropped_leaves_nothing_behind() {
    let mut b = with("size", "double", &[2.0]);
    let at = b.find("strip:size");
    assert!(b.down(FINGER, at, 1.0));
    b.to(FINGER, Vec2::new(at.x + 80.0, at.y), 1.0);
    assert!(b.send(Gesture::Cancel));
    b.settle();
    assert_eq!(b.numbers("size"), [2.0]);
    assert_eq!(b.munge.strips[0].pad.numbers, [2.0]);
}

#[test]
fn a_tap_elsewhere_opens_the_property_it_was_on() {
    let mut b = with("size", "double", &[2.0]);
    b.command("munge.close");
    b.settle();
    assert!(!b.munge.front());
    b.session.selection.apply(SelectMode::Replace, &[]);
    b.session.munge = Some(b.scene.path_id("/Prop.size").unwrap());
    b.settle();
    assert!(b.said().contains("focus=size"), "{}", b.said());
    assert!(b.session.munge.is_none());
}

#[test]
fn keys_are_written_when_the_diamond_is_on() {
    let mut b = with("size", "double", &[2.0]);
    b.session.set_time(12.0);
    let row = b.find("strip:size");
    let dot = Vec2::new(b.munge.panel.max.x - SIDE - DOT * 0.5, row.y);
    b.tap(FINGER, dot);
    b.drag(FINGER, row, Vec2::new(70.0, 0.0));
    let id = b.scene.path_id("/Prop.size").unwrap();
    assert!(b.scene.value(id, 12.0).is_some_and(|v| v[0] > 2.0));
    assert_eq!(b.scene.value(id, f64::NAN), Some(&[2.0][..]));
}

#[test]
fn every_type_there_is_opens_and_draws() {
    let types = [
        "bool",
        "uchar",
        "int",
        "uint",
        "int64",
        "uint64",
        "half",
        "float",
        "double",
        "timecode",
        "int2",
        "int3",
        "int4",
        "half2",
        "half3",
        "half4",
        "float2",
        "float3",
        "float4",
        "double2",
        "double3",
        "double4",
        "point3h",
        "point3f",
        "point3d",
        "vector3h",
        "vector3f",
        "vector3d",
        "normal3h",
        "normal3f",
        "normal3d",
        "color3h",
        "color3f",
        "color3d",
        "color4h",
        "color4f",
        "color4d",
        "quath",
        "quatf",
        "quatd",
        "matrix2d",
        "matrix3d",
        "matrix4d",
        "frame4d",
        "texCoord2h",
        "texCoord2f",
        "texCoord2d",
        "texCoord3h",
        "texCoord3f",
        "texCoord3d",
    ];
    for ty in types {
        for array in [false, true] {
            let name = if array {
                format!("{ty}[]")
            } else {
                ty.to_string()
            };
            let read = ovrig_types::ValueType::parse(&name);
            let many = if array { 6 } else { 1 };
            let mut b = Bench::new(|scene| {
                let values = (0..read.stride * many).map(|n| (n % 2) as f64).collect();
                scene.declare_numbers("/Prop.v", &name, values);
            });
            b.open("v");
            let (body, _) = pad::surface_of("v", read, 0);
            assert_ne!(body, Body::Blank, "{name} has nothing to move it by");
            assert!(!b.viewport.editor_overlay.prims.is_empty());
            // And a hand on it moves it.
            let part = match body {
                Body::Lever => "lever",
                Body::Cells if read.stride == 16 => "mover",
                Body::Cells => "sizer",
                _ => "lane:0",
            };
            let at = b.find(part);
            let was = b.numbers("v");
            b.drag(PEN, at, Vec2::new(70.0, 0.0));
            assert_ne!(b.numbers("v"), was, "{name}");
        }
    }
}
