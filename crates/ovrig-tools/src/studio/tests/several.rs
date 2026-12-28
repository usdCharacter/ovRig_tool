//! The list, and what is done to several joints or shapes at once.

use super::*;

/// What the list says its rows are.
fn listed(r: &Rig) -> String {
    let said = r.said();
    let from = said.find("listed=[").expect(&said) + 8;
    said[from..].split(']').next().unwrap().to_string()
}

/// Slides a finger from one part of the list to another.
fn sweep(r: &mut Rig, from: &str, to: &str) {
    let to = r.tool.target(PANE, to).unwrap();
    r.press(from);
    r.gesture(Gesture::Carry {
        contact: 9,
        device: FINGER,
        point: Studio::tapped(to),
    });
    r.release(false);
    r.frame();
}

#[test]
fn the_list_is_there_in_the_frame_it_is_asked_for_and_goes_the_same_way() {
    let mut r = Rig::at(0.0);
    assert!(r.says("list=closed"));
    r.press("list");
    r.release(false);
    assert!(r.says("list=here"), "{}", r.said());
    assert_eq!(listed(&r), "*Hip", "who moves the point it was opened on");
    let viewport = r.frame();
    assert_eq!(viewport.closers.len(), 2);
    assert_eq!(viewport.closers[1].command, "studio.list off");
    let claims = |at: Vec2| viewport.claims.iter().any(|c| c.contains(at));
    let row = r.tool.target(PANE, "list:row:Hip").unwrap();
    assert!(claims(row), "nothing behind it is touched");
    r.command("studio.list off");
    assert!(r.says("list=closed"));
    r.command("studio.list on");
    r.command("studio.close");
    r.frame();
    r.command("studio.resume");
    assert!(r.says("list=closed"), "it goes with the brush");
}

#[test]
fn rows_are_taken_alone_and_circles_are_added_or_let_go() {
    let mut r = Rig::at(0.0);
    r.tap("list");
    r.tap("list:filter:All");
    assert!(listed(&r).starts_with("*Hip Chest Head"), "{}", listed(&r));
    r.tap("list:row:Chest");
    assert!(listed(&r).starts_with("Hip *Chest Head"), "{}", listed(&r));
    sweep(&mut r, "list:circle:Hip", "list:circle:Head");
    assert!(r.says("many=3") && r.says("lead=Head"), "{}", r.said());
    r.tap("list:circle:Chest");
    assert!(listed(&r).starts_with("+Hip Chest *Head"), "{}", listed(&r));
    r.tap("list:filter:In hand");
    assert_eq!(listed(&r), "*Head +Hip");
    // What is let go of leaves the list once the hand is up.
    r.press("list:circle:Hip");
    assert_eq!(listed(&r), "*Head Hip");
    r.release(false);
    r.frame();
    assert_eq!(listed(&r), "*Head");
    r.tap("list:circle:Head");
    assert_eq!(listed(&r), "*Head", "the last one stays");
}

#[test]
fn a_key_held_adds_a_row_or_takes_all_up_to_it() {
    let mut r = Rig::at(0.0);
    r.tap("list");
    r.command("studio.list.filter all");
    r.frame();
    r.tap("list:row:Hip");
    r.session.modifiers.shift = true;
    r.tap("list:row:Head");
    assert!(r.says("many=3") && r.says("lead=Head"), "{}", r.said());
    r.session.modifiers = Modifiers {
        ctrl: true,
        ..Modifiers::default()
    };
    r.tap("list:row:Chest");
    assert!(r.says("many=2") && r.says("lead=Head"), "{}", r.said());
}

#[test]
fn a_switch_locks_a_row_all_it_slides_over_or_all_in_hand() {
    let mut r = Rig::at(0.0);
    r.tap("list");
    r.command("studio.list.filter all");
    r.frame();
    r.tap("list:switch:Chest");
    assert!(listed(&r).starts_with("*Hip !Chest Head"), "{}", listed(&r));
    sweep(&mut r, "list:switch:Hip", "list:switch:Head");
    let all = "*!Hip !Chest !Head";
    assert!(listed(&r).starts_with(all), "{}", listed(&r));
    r.command("studio.gather Hip Head");
    r.frame();
    r.tap("list:switch:Head");
    assert!(
        listed(&r).starts_with("*Hip !Chest +Head"),
        "{}",
        listed(&r)
    );
    r.command("studio.list.filter locked");
    r.frame();
    assert_eq!(listed(&r), "!Chest");
}

#[test]
fn a_name_is_looked_for_among_all_and_the_keyboard_goes_with_a_tap_elsewhere() {
    let mut r = Rig::at(0.0);
    r.tap("list");
    r.tap("list:find");
    assert!(r.tool.wants_text());
    {
        let (mut ctx, tool) = r.ctx();
        tool.on_text(&mut ctx, &TextInput::Insert("he".into()))
            .unwrap();
    }
    r.frame();
    assert_eq!(listed(&r), "Chest Head");
    r.tool.blur(PANE, SKIN);
    assert!(!r.tool.wants_text());
    assert_eq!(listed(&r), "Chest Head", "what was found stays");
    let cross = r.tool.target(PANE, "list:find").unwrap();
    r.gesture(Gesture::Press {
        contact: 9,
        position: cross,
        device: FINGER,
    });
    r.release(false);
    r.frame();
    assert_eq!(listed(&r), "*Hip");
}

#[test]
fn a_shape_is_hidden_to_look_and_nothing_is_written() {
    let mut r = shaped();
    r.settle();
    let authored = r.scene.authored();
    let name = said_of(&r, " shape=");
    r.tap("list");
    r.command("studio.list.filter all");
    r.frame();
    let row = format!("list:switch:{name}");
    r.tap(&row);
    frames(&mut r, 6);
    assert!(r.says("hidden=1") && r.says("weight=0.000"), "{}", r.said());
    r.command("studio.list off");
    r.frame();
    assert!(
        r.says("hidden=1"),
        "the strip says it is, with the list away"
    );
    r.command("studio.list on");
    r.frame();
    r.tap(&row);
    r.settle();
    assert!(
        r.says("hidden=0") && !r.says("weight=0.000"),
        "{}",
        r.said()
    );
    r.tap(&row);
    r.command("studio.close");
    frames(&mut r, 3);
    assert!(!r.scene.overriding(), "it is back when the brush is away");
    assert_eq!(r.scene.authored(), authored);
}

#[test]
fn a_right_press_or_a_hold_on_a_row_acts_on_what_is_in_hand() {
    let mut r = Rig::at(0.0);
    r.command("studio.gather Hip Chest");
    r.tap("list");
    r.command("studio.list.filter all");
    r.frame();
    let at = r.tool.target(PANE, "list:row:Chest").unwrap();
    {
        let (mut ctx, tool) = r.ctx();
        assert!(tool
            .menu_instead(&mut ctx, at, PointerDevice::Mouse)
            .is_some());
    }
    assert!(r.says("many=2"), "one that is in brings the others");
    r.press("list:row:Head");
    let mut viewport = r.frame();
    for _ in 0..40 {
        viewport = r.frame();
        if viewport.menu_open() {
            break;
        }
    }
    assert!(viewport.menu_open(), "a finger that rests opens it");
    assert!(r.says("many=1") && r.says("lead=Head"), "{}", r.said());
}
