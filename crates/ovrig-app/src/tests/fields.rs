//! Text fields under a hand and under the keyboard, in the real app.

use super::*;
use crate::panels::PanelInput;
use ovrig_core::Panel;
use ovrig_types::{Buttons, Modifiers, Vec2};

/// The app with the exec stack's find open, and the frame it is at.
struct Bench {
    app: App,
    now: f64,
}

impl Bench {
    fn new() -> Bench {
        let mut bench = Bench {
            app: null_app("rig.rig"),
            now: 1.0,
        };
        bench.frame();
        bench.app.command("exec_stack.find").unwrap();
        bench.frame();
        assert!(bench.app.wants_text());
        bench
    }

    fn frame(&mut self) {
        self.now += 1.0 / 60.0;
        self.app.frame(self.now, 1.0 / 60.0).unwrap();
    }

    fn typed(&mut self, text: &str) {
        self.app.text(&TextInput::Insert(text.into())).unwrap();
        self.frame();
    }

    fn at(&self, what: &str) -> Vec2 {
        let there = self.app.field_target(None, what);
        there.unwrap_or_else(|| panic!("no {what}: {}", self.app.describe_field()))
    }

    fn sample(&mut self, device: PointerDevice, phase: PointerPhase, at: Vec2, right: bool) {
        let mut sample = PointerSample::new(device, phase, 0, self.now, at.x, at.y);
        let down = phase != PointerPhase::Up;
        sample.buttons = Buttons {
            primary: down && !right,
            secondary: down && right,
            ..Buttons::default()
        };
        self.app.pointer(&sample).unwrap();
    }

    fn tap(&mut self, device: PointerDevice, at: Vec2) {
        self.sample(device, PointerPhase::Down, at, false);
        self.sample(device, PointerPhase::Up, at, false);
        self.frame();
    }

    fn ask(&mut self, at: Vec2) {
        self.sample(PointerDevice::Mouse, PointerPhase::Down, at, true);
        self.frame();
        self.sample(PointerDevice::Mouse, PointerPhase::Up, at, true);
        self.frame();
    }

    fn choose(&mut self, id: &str) {
        let at = self.app.target("menu", &format!("wedge:{id}")).unwrap();
        self.tap(PointerDevice::Mouse, at);
    }

    fn key(&mut self, chord: KeyChord) {
        assert!(self.app.key(&chord).unwrap());
        self.frame();
    }

    fn has(&self, words: &str) {
        let line = self.app.describe_field();
        for word in words.split(' ') {
            assert!(line.split(' ').any(|w| w == word), "no {word} in {line}");
        }
    }

    fn rest(&mut self) {
        self.now += 1.0;
        self.frame();
    }
}

#[test]
fn a_mouse_puts_the_caret_selects_a_word_everything_and_by_a_drag() {
    let mut b = Bench::new();
    b.typed("arm_L hand");
    let at = b.at("at:3");
    b.sample(PointerDevice::Mouse, PointerPhase::Down, at, false);
    b.has("caret=3 selected=3..3");
    b.sample(PointerDevice::Mouse, PointerPhase::Up, at, false);
    b.frame();
    b.tap(PointerDevice::Mouse, at);
    b.has("selected=0..5");
    b.tap(PointerDevice::Mouse, at);
    b.has("selected=0..10");
    b.tap(PointerDevice::Mouse, at);
    b.has("selected=3..3");
    b.rest();
    let end = b.at("end");
    let from = b.at("at:6");
    b.sample(PointerDevice::Mouse, PointerPhase::Down, from, false);
    b.sample(PointerDevice::Mouse, PointerPhase::Move, at, false);
    b.has("selected=3..6");
    b.sample(PointerDevice::Mouse, PointerPhase::Move, end, false);
    b.has("selected=6..10");
    b.sample(PointerDevice::Mouse, PointerPhase::Up, end, false);
    b.typed("x");
    b.has("text=arm_L_x selected=7..7");
}

#[test]
fn a_finger_puts_the_caret_selects_by_a_drag_and_holds_for_the_menu() {
    let mut b = Bench::new();
    b.typed("arm_L hand");
    let (start, at, end) = (b.at("start"), b.at("at:3"), b.at("end"));
    let finger = PointerDevice::Touch;
    b.tap(finger, at);
    b.has("caret=3");
    b.sample(finger, PointerPhase::Down, start, false);
    b.sample(finger, PointerPhase::Move, end, false);
    b.sample(finger, PointerPhase::Up, end, false);
    b.has("selected=0..10");
    b.sample(finger, PointerPhase::Down, at, false);
    for _ in 0..40 {
        b.frame();
    }
    assert!(b.app.viewport.menu_open());
    b.sample(finger, PointerPhase::Up, at, false);
    b.frame();
    assert!(b.app.viewport.menu_open(), "it stays to be looked at");
    b.has("selected=0..10");
    b.choose("field.copy");
    assert!(!b.app.viewport.menu_open());
    b.has("clip=arm_L_hand text=arm_L_hand");
}

#[test]
fn the_x_clears_and_the_keyboard_stays() {
    let mut b = Bench::new();
    b.typed("wrist");
    let x = b.at("x");
    b.tap(PointerDevice::Touch, Vec2::new(x.x + 15.0, x.y - 15.0));
    b.has("text= caret=0");
    assert!(b.app.field_target(None, "x").is_none());
    // Slid off it, nothing is cleared.
    b.typed("wrist");
    b.sample(PointerDevice::Mouse, PointerPhase::Down, x, false);
    let off = Vec2::new(x.x - 90.0, x.y);
    b.sample(PointerDevice::Mouse, PointerPhase::Up, off, false);
    b.has("text=wrist");
    // Kept in the closed box, what is looked for has its X too.
    b.app.text(&TextInput::Submit).unwrap();
    b.frame();
    assert!(!b.app.wants_text());
    let fields = b.app.host.text_fields(&b.app.session, None);
    let find = fields.iter().find(|f| f.tool == "exec_stack").unwrap();
    assert!(!find.typed);
    let x = find.field.place_of(ovrig_overlay::FieldPart::Clear);
    b.tap(PointerDevice::Mouse, x.unwrap());
    b.has("text= caret=0");
}

#[test]
fn a_press_on_a_panel_over_a_resting_fields_x_is_that_panels() {
    let mut b = Bench::new();
    b.typed("wrist");
    b.app.text(&TextInput::Submit).unwrap();
    b.app.command("shape_editor.find").unwrap();
    b.app.text(&TextInput::Insert("elbow".into())).unwrap();
    b.app.text(&TextInput::Submit).unwrap();
    b.frame();
    let x = |b: &Bench, tool: &str| {
        let fields = b.app.host.text_fields(&b.app.session, None);
        let field = fields.iter().find(|f| f.tool == tool).unwrap();
        let x = field.field.place_of(ovrig_overlay::FieldPart::Clear);
        (x.unwrap(), field.field.text().to_string())
    };
    // The exec stack is carried over the shape editor's field, and is drawn
    // after it: its summary line, which moves it, is where the X was.
    let (under, _) = x(&b, "shape_editor");
    let panel = |b: &Bench| {
        let panels = b.app.host.panels().iter();
        let mut its = panels.filter(|(tool, _)| *tool == "exec_stack");
        its.next().unwrap().1
    };
    let from = Vec2::new(panel(&b).min.x + 30.0, panel(&b).min.y + 6.0);
    let left = panel(&b).min;
    let to = Vec2::new(from.x, from.y + under.y - left.y - 8.0);
    b.sample(PointerDevice::Mouse, PointerPhase::Down, from, false);
    b.sample(PointerDevice::Mouse, PointerPhase::Move, to, false);
    b.sample(PointerDevice::Mouse, PointerPhase::Up, to, false);
    b.rest();
    assert!(panel(&b).contains(under), "{:?} {under:?}", panel(&b));
    for device in [PointerDevice::Mouse, PointerDevice::Touch] {
        b.tap(device, under);
        assert_eq!(x(&b, "shape_editor").1, "elbow");
        b.rest();
    }
    // Its own field on top of the other's is still pressed.
    let (over, _) = x(&b, "exec_stack");
    b.tap(PointerDevice::Mouse, over);
    b.has("text=");
}

#[test]
fn a_right_click_opens_the_menu_and_what_it_offers_is_done_in_the_field() {
    let mut b = Bench::new();
    b.typed("arm_L hand");
    let at = b.at("at:8");
    b.ask(at);
    assert!(b.app.viewport.menu_open());
    let words = b.app.viewport.describe_menu();
    assert!(
        words.contains("wedges=field.select_all,field.copy,field.paste,field.cut,field.clear"),
        "{words}"
    );
    b.has("caret=8");
    // Nothing is selected: Cut is refused and the menu stays.
    b.choose("field.cut");
    assert!(b.app.viewport.menu_open());
    b.choose("field.select_all");
    b.has("selected=0..10");
    b.ask(at);
    b.has("selected=0..10");
    b.choose("field.cut");
    b.has("text= clip=arm_L_hand");
    b.ask(b.at("start"));
    b.choose("field.paste");
    b.has("text=arm_L_hand caret=10");
    b.ask(b.at("start"));
    b.app.text(&TextInput::Cancel).unwrap();
    assert!(!b.app.viewport.menu_open(), "Escape closes the menu");
    assert!(b.app.wants_text(), "and not yet the field");
    b.ask(b.at("start"));
    b.choose("field.clear");
    b.has("text=");
}

#[test]
fn a_fields_chords_do_not_reach_the_scene() {
    let mut b = Bench::new();
    let all = b.app.scene.controls(ovrig_types::PathId::INVALID);
    let kept = ovrig_core::SelectMode::Replace;
    b.app.session.selection.apply(kept, &all[..1]);
    b.typed("arm hand");
    b.key(KeyChord::ctrl("a"));
    b.has("selected=0..8");
    b.key(KeyChord::ctrl("c"));
    b.key(KeyChord::plain("end"));
    b.key(KeyChord::ctrl("v"));
    b.has("text=arm_handarm_hand");
    let undo = b.app.session.history.undo_depth();
    b.key(KeyChord::ctrl("z"));
    b.has("text=arm_hand");
    b.key(KeyChord::ctrl("y"));
    b.has("text=arm_handarm_hand");
    b.key(KeyChord::plain("delete"));
    b.key(KeyChord::ctrl("a"));
    b.key(KeyChord::ctrl("x"));
    b.has("text= clip=arm_handarm_hand");
    assert_eq!(b.app.session.selection.items(), &all[..1]);
    assert_eq!(b.app.session.history.undo_depth(), undo);
}

#[test]
fn an_end_of_the_range_is_a_field_too() {
    let mut b = Bench::new();
    b.app.text(&TextInput::Cancel).unwrap();
    let session = &b.app.session;
    b.app
        .timeline
        .edit_range(session, ovrig_timeline::RangeEnd::End);
    b.frame();
    b.app.draw_chrome();
    b.typed("12x3");
    b.has("text=123");
    b.app.draw_chrome();
    b.tap(PointerDevice::Mouse, b.at("at:1"));
    b.typed("0");
    b.has("text=1023");
    b.ask(b.at("start"));
    assert!(b.app.viewport.menu_open());
    b.choose("field.clear");
    b.has("text=");
    let modifiers = Modifiers::default();
    assert_eq!(b.app.session.modifiers, modifiers);
}

#[test]
fn a_field_in_a_window_of_its_own_has_a_menu_there() {
    let mut b = Bench::new();
    b.app.command("workspace.rig.prim_layer").unwrap();
    let hand = b.app.scene.path_id("/Rig/Arm_L/hand_ctl").unwrap();
    let tx = b.app.scene.path_id("/Rig/Arm_L/hand_ctl.avars:tx").unwrap();
    let one = ovrig_core::Command::SetValues {
        attribute: tx,
        time: f64::NAN,
        values: vec![1.0],
    };
    let set = ovrig_core::Transaction {
        label: "Set".into(),
        commands: vec![one],
    };
    b.app.scene.apply(&set).unwrap();
    let kept = ovrig_core::SelectMode::Replace;
    b.app.session.selection.apply(kept, &[hand]);
    b.frame();
    let from = Rect::from_xywh(900.0, 60.0, 340.0, 600.0);
    b.app.session.undocked.undock(Panel::Outliner, from);
    b.app.panel_resize(Panel::Outliner, 340, 600);
    b.frame();
    b.app.panel_draw(Panel::Outliner).unwrap();
    let at = b.app.panel_target(Panel::Outliner, "value:avars:tx");
    let at = at.unwrap_or_else(|| panic!("{:?}", b.app.host.describe("outliner")));
    let send = |b: &mut Bench, phase, at: Vec2, right: bool| {
        let mut sample = PointerSample::new(PointerDevice::Mouse, phase, 0, b.now, at.x, at.y);
        sample.buttons.primary = !right;
        sample.buttons.secondary = right;
        let input = PanelInput::Pointer(sample);
        b.app.panel_input(Panel::Outliner, input).unwrap();
        b.frame();
        b.app.panel_draw(Panel::Outliner).unwrap();
    };
    send(&mut b, PointerPhase::Down, at, false);
    send(&mut b, PointerPhase::Up, at, false);
    assert!(b.app.panel_wants_text(Panel::Outliner));
    let typed = |b: &App| b.typed_field(Some(Panel::Outliner)).unwrap().clone();
    let all = PanelInput::Key(KeyChord::ctrl("a"));
    b.app.panel_input(Panel::Outliner, all).unwrap();
    assert!(typed(&b.app).selection().1 > 0);
    let text = PanelInput::Text(TextInput::Insert("12.5".into()));
    b.app.panel_input(Panel::Outliner, text).unwrap();
    assert_eq!(typed(&b.app).text(), "12.5");
    b.app.panel_draw(Panel::Outliner).unwrap();
    let at = b.app.panel_target(Panel::Outliner, "field:start").unwrap();
    send(&mut b, PointerPhase::Down, at, true);
    send(&mut b, PointerPhase::Up, at, true);
    let wedge = |b: &mut Bench| {
        let menu = b.app.panels.get_mut(&Panel::Outliner).unwrap();
        let menu = menu.menu.as_mut().expect("the menu is open");
        menu.target("wedge:field.clear").unwrap()
    };
    let at = wedge(&mut b);
    assert!(at.x > 0.0 && at.x < 340.0 && at.y > 0.0, "{at:?}");
    send(&mut b, PointerPhase::Down, at, false);
    send(&mut b, PointerPhase::Up, at, false);
    assert_eq!(typed(&b.app).text(), "");
    assert!(b.app.panels[&Panel::Outliner].menu.is_none());
}
