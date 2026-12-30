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
fn the_strips_button_opens_the_list_and_closes_it() {
    let mut r = Rig::at(0.0);
    r.tap("list");
    assert!(!r.says("list=closed"), "{}", r.said());
    r.tap("list");
    assert!(r.says("list=closed"), "{}", r.said());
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
    // Its X empties it first, which the app does; the cross then ends it.
    r.tool.focus_field(None, 0);
    {
        let (mut ctx, tool) = r.ctx();
        tool.on_text(&mut ctx, &TextInput::Clear).unwrap();
    }
    r.frame();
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
fn enter_takes_a_joint_only_when_one_is_looked_for_and_found() {
    let mut r = Rig::at(0.0);
    r.tap("list");
    r.tap("list:find");
    for (text, lead) in [
        ("", "Hip"),
        ("*, ", "Hip"),
        ("nobody", "Hip"),
        ("he", "Chest"),
    ] {
        r.tool.listing.find = Some(TextField::for_filter(""));
        r.tool.focus_field(None, 0);
        for input in [TextInput::Insert(text.into()), TextInput::Submit] {
            let (mut ctx, tool) = r.ctx();
            tool.on_text(&mut ctx, &input).unwrap();
            r.frame();
        }
        assert!(r.says(&format!("lead={lead}")), "{text:?}: {}", r.said());
    }
}

#[test]
fn a_shape_that_is_looked_for_keeps_the_head_it_is_under() {
    let mut r = shaped();
    r.settle();
    r.tap("list");
    r.command("studio.list.filter all");
    r.frame();
    r.tap("list:find");
    let typed = |r: &mut Rig, input: TextInput| {
        let (mut ctx, tool) = r.ctx();
        tool.on_text(&mut ctx, &input).unwrap();
        r.frame();
    };
    typed(&mut r, TextInput::Insert("nothing[".into()));
    assert_eq!(listed(&r), "");
    typed(&mut r, TextInput::Insert(", bulge*l".into()));
    assert_eq!(listed(&r), "+ElbowSwing_L *ElbowBulge_L");
    typed(&mut r, TextInput::Submit);
    assert!(!r.tool.wants_text());
    assert!(r.says("lead=ElbowBulge_L"), "{}", r.said());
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

/// The names of the joints that are locked.
fn locked(r: &Rig) -> Vec<String> {
    let paint = r.tool.paint().unwrap();
    let locked = paint.joints.iter().filter(|j| j.locked);
    locked.map(|j| j.name().to_string()).collect()
}

fn last_step(r: &Rig) -> Option<String> {
    r.session.history.clone().undo().map(str::to_string)
}

#[test]
fn locks_are_set_for_all_round_what_is_in_hand() {
    let mut r = Rig::at(3.0);
    let all = r.tool.paint().unwrap().joints.len();
    r.command("studio.gather Hip Chest");
    r.command("studio.joints.lock_others");
    r.frame();
    let shut = locked(&r);
    assert_eq!(shut.len(), all - 2);
    assert!(!shut.iter().any(|j| j == "Hip" || j == "Chest"));
    assert!(r.said().contains("only_2_joints_are_free"), "{}", r.said());
    r.command("studio.joints.unlock_others");
    assert!(locked(&r).is_empty());
    r.command("studio.joints.lock");
    assert_eq!(locked(&r).len(), 2);
    r.command("studio.joints.unlock_all");
    assert!(locked(&r).is_empty());
    // Those that move the skin where the hand last was, or beside these.
    r.command("studio.joints.unlock_here");
    assert_eq!(locked(&r).len(), all - 2, "{}", r.said());
    r.command("studio.gather Hip");
    r.command("studio.joints.unlock_near");
    let shut = locked(&r);
    assert!(shut.len() < all && !shut.iter().any(|j| j == "Hip" || j == "Chest"));
    assert!(r.session.outbox.is_empty(), "locks are written nowhere");
}

#[test]
fn joints_are_taken_off_the_skin_in_one_step_that_its_notice_undoes() {
    let mut r = Rig::at(3.0);
    let (hip, chest) = (r.weights(0), r.weights(1));
    let depth = r.session.history.undo_depth();
    r.command("studio.joints.remove");
    frames(&mut r, 6);
    assert_eq!(r.session.history.undo_depth(), depth + 1);
    assert!(r.said().contains("Removed_"), "{}", r.said());
    assert!(r.sums_to_one());
    assert_ne!((r.weights(0), r.weights(1)), (hip.clone(), chest.clone()));
    r.tap("fix:undo");
    frames(&mut r, 6);
    assert_eq!((r.weights(0), r.weights(1)), (hip, chest));
    assert!(!r.said().contains("refused="), "{}", r.said());
    // Once it is all locked nothing is done, and it says why.
    r.command("studio.lock");
    let (mut ctx, tool) = r.ctx();
    let why = tool.on_command(&mut ctx, "studio.joints.smooth");
    assert!(why.unwrap_err().message.contains("is locked"));
}

#[test]
fn weights_are_copied_and_pasted_and_the_notice_goes_with_the_next_step() {
    let mut r = Rig::at(0.0);
    let hip = r.weights(0);
    r.command("studio.joints.copy");
    r.command("studio.gather Head");
    r.command("studio.joints.paste");
    frames(&mut r, 6);
    assert_eq!(last_step(&r).as_deref(), Some("Paste Hip on Head"));
    assert!(r.weights(2) != vec![0.0; hip.len()] && r.sums_to_one());
    assert!(r.tool.notice.undoes());
    r.command("studio.joints.prune");
    frames(&mut r, 6);
    r.undo();
    r.undo();
    assert!(!r.tool.notice.undoes(), "it was undone another way");
    assert_eq!(r.weights(0), hip);
}

/// Three shapes in hand, the first with a stroke in it and the last off.
pub(super) fn three() -> Rig {
    let mut r = on_its_way();
    assert!(r.begin(PEN));
    r.drag(PEN, Vec2::new(740.0, 400.0));
    r.end(PEN);
    frames(&mut r, 6);
    for name in ["ElbowBulge_R", "Up"] {
        r.command(&format!("studio.shape.new {name}"));
        frames(&mut r, 10);
    }
    r.command("studio.shape.select ElbowBulge_L ElbowBulge_R Up");
    frames(&mut r, 6);
    assert!(
        r.says("many=3") && r.says("lead=ElbowBulge_L"),
        "{}",
        r.said()
    );
    r
}

/// How many points the shapes of the body move, by their names.
pub(super) fn moves(r: &mut Rig) -> Vec<(String, usize)> {
    let mesh = r.scene.path_id("/Model/Body").unwrap();
    let mover = r.scene.shape_mover(mesh).unwrap();
    let shapes = r.scene.shapes(mover);
    let count = |s: &Shape, scene: &mut NullScene| {
        let deltas = s.samples.iter().filter_map(|s| scene.shape_deltas(s.prim));
        deltas.map(|d| d.points.len()).sum()
    };
    (shapes.iter())
        .map(|s| (s.name.clone(), count(s, &mut r.scene)))
        .collect()
}

#[test]
fn shapes_are_cleared_together_and_come_back_by_the_button() {
    let mut r = three();
    let (before, depth) = (moves(&mut r), r.session.history.undo_depth());
    assert!(before.iter().any(|(_, n)| *n > 0));
    r.command("studio.shape.clear");
    frames(&mut r, 6);
    assert!(moves(&mut r).iter().all(|(_, n)| *n == 0));
    assert_eq!(r.session.history.undo_depth(), depth + 1);
    assert!(r.said().contains("Cleared_"), "{}", r.said());
    r.tap("fix:undo");
    frames(&mut r, 6);
    assert_eq!(moves(&mut r), before);
    assert!(r.says("many=3"));
}

#[test]
fn shapes_deleted_in_hand_are_in_hand_again_once_that_is_undone() {
    let mut r = three();
    r.command("studio.shape.delete");
    frames(&mut r, 6);
    assert!(r.says("state=away"), "{}", r.said());
    assert!(r.tool.notice.why().unwrap().starts_with("Deleted 3 shapes"));
    // The brush is away, and its notice is still there to be pressed.
    let stage = r.tool.stage(PANE);
    let at = ovrig_overlay::ink::middle(r.tool.notice.places(&stage)[0]);
    let (mut ctx, tool) = r.ctx();
    assert!(tool.claims_press(&mut ctx, at, FINGER));
    r.gesture(Gesture::Press {
        contact: 9,
        position: at,
        device: FINGER,
    });
    r.release(false);
    frames(&mut r, 6);
    assert!(
        r.says("many=3") && r.says("lead=ElbowBulge_L"),
        "{}",
        r.said()
    );
}

#[test]
fn a_mirror_of_several_does_those_that_have_a_side_and_names_the_others() {
    let mut r = three();
    r.command("studio.shape.mirror");
    frames(&mut r, 6);
    // The right one is where the left one went, and does not go back.
    let said = r.said();
    assert!(
        said.contains("Mirrored_ElbowBulge_L_to_ElbowBulge_R;_Up_has"),
        "{said}"
    );
    let content = r.tool.shape_content();
    assert_eq!(content.items[3].label, "Mirror 2 of 3");
    assert!(
        content.items[1].refused.is_some(),
        "an in-between is for one"
    );
}

#[test]
fn several_shapes_are_combined_copied_and_duplicated_as_they_are_held() {
    let mut r = three();
    r.command("studio.shape.combine");
    frames(&mut r, 10);
    let combo = "ElbowBulge_L_ElbowBulge_R_Up";
    assert!(r.says(&format!("shape={combo}")), "{}", r.said());
    r.command("studio.shape.select ElbowBulge_L Up");
    r.command("studio.shape.duplicate");
    frames(&mut r, 10);
    assert!(
        r.says("many=2") && r.says("lead=ElbowBulge_L_copy"),
        "{}",
        r.said()
    );
    // As many as were copied are pasted in, or one in all.
    r.command("studio.shape.copy");
    r.command("studio.shape.select ElbowBulge_L ElbowBulge_R Up");
    frames(&mut r, 4);
    let (mut ctx, tool) = r.ctx();
    let why = tool.on_command(&mut ctx, "studio.shape.paste_over");
    assert!(why.unwrap_err().message.contains("2 were copied and 3"));
    r.command("studio.shape.select ElbowBulge_L");
    r.command("studio.shape.copy");
    r.command("studio.shape.select ElbowBulge_R Up");
    r.command("studio.shape.paste_over");
    frames(&mut r, 6);
    let all = moves(&mut r);
    let of = |name: &str| all.iter().find(|(n, _)| n == name).unwrap().1;
    assert!(of("Up") > 0 && of("Up") == of("ElbowBulge_L"), "{all:?}");
}

#[test]
fn a_ruler_shows_offsets_longer_and_writes_them_when_it_is_let_go_of() {
    let mut r = three();
    r.settle();
    r.command("studio.shape.scale");
    r.frame();
    let place = r.tool.target(PANE, "value").unwrap();
    let (depth, authored) = (r.session.history.undo_depth(), r.scene.authored());
    r.press("value");
    let carry = |r: &mut Rig, x: f32| {
        r.gesture(Gesture::Carry {
            contact: 9,
            device: FINGER,
            point: Studio::tapped(place + Vec2::new(x, 0.0)),
        });
        r.draw();
    };
    let still = r
        .tool
        .sculpt()
        .unwrap()
        .pen
        .hand
        .get()
        .unwrap()
        .values()
        .to_vec();
    carry(&mut r, -110.0);
    assert_eq!(r.tool.scaling, Some(1.5));
    let live = shown(&r).expect("it is shown as it goes");
    assert_ne!(live, still);
    assert_eq!(r.scene.authored(), authored, "nothing is written yet");
    r.release(false);
    frames(&mut r, 6);
    assert_eq!(r.session.history.undo_depth(), depth + 1);
    assert_eq!(last_step(&r).as_deref(), Some("Scale 3 shapes by 1.50"));
    assert!(r.tool.scaling.is_none() && shown(&r).is_none());
    r.tap("fix:undo");
    // Put away without a change it leaves nothing.
    r.command("studio.shape.scale");
    r.tap("value");
    r.command("studio.shape.scale off");
    frames(&mut r, 3);
    assert_eq!(r.session.history.undo_depth(), depth);
    assert!(shown(&r).is_none());
}

#[test]
fn a_stroke_on_several_goes_into_each_and_one_that_is_off_too() {
    for device in [PEN, FINGER, PointerDevice::Mouse] {
        let mut r = three();
        r.settle();
        let (before, depth) = (moves(&mut r), r.session.history.undo_depth());
        r.tool.pen_seen = false;
        r.aim(5.0);
        assert!(r.begin(device) && r.says("state=drawing"), "{}", r.said());
        r.drag(device, Vec2::new(700.0, 340.0));
        r.end(device);
        frames(&mut r, 6);
        assert_eq!(last_step(&r).as_deref(), Some("Grab on 3 shapes"));
        assert_eq!(r.session.history.undo_depth(), depth + 1);
        let after = moves(&mut r);
        let more = after.iter().zip(&before).filter(|(a, b)| a.1 > b.1);
        assert_eq!(more.count(), 3, "{before:?} {after:?}");
        r.undo();
        assert_eq!(moves(&mut r), before);
    }
}

#[test]
fn a_brush_on_each_ones_own_offsets_waits_for_the_stroke_before_it() {
    let mut r = three();
    r.settle();
    r.command("studio.sculpt.erase_delta");
    r.frame();
    assert!(r.begin(PEN) && r.says("state=drawing"), "{}", r.said());
    r.drag(PEN, Vec2::new(720.0, 400.0));
    r.end(PEN);
    assert!(!r.said().contains("changed_nothing"), "{}", r.said());
    assert_eq!(r.session.outbox.len(), 1);
    let begin = Gesture::DragBegin {
        device: PEN,
        point: Studio::tapped(SKIN),
        modifiers: Modifiers::default(),
        buttons: Default::default(),
    };
    let (mut ctx, tool) = r.ctx();
    assert!(tool.not_yet(&mut ctx, &begin), "it is held, not refused");
    assert!(!tool.goes_on(&mut ctx, &begin));
    frames(&mut r, 6);
    let (mut ctx, tool) = r.ctx();
    assert!(!tool.not_yet(&mut ctx, &begin));
}

#[test]
fn a_brush_on_each_ones_own_offsets_has_the_strokes_in_the_hand_written_first() {
    for undone in [false, true] {
        let mut r = three();
        r.settle();
        assert!(r.begin(PEN), "{}", r.said());
        r.drag(PEN, Vec2::new(700.0, 340.0));
        r.end(PEN);
        r.frame();
        assert!(r.session.run().is_some(), "{}", r.said());
        if undone {
            r.undo();
        }
        let depth = r.session.history.undo_depth();
        // Not even a frame lies between the brush and its stroke.
        r.command("studio.sculpt.erase_delta");
        let begin = Gesture::DragBegin {
            device: PEN,
            point: Studio::tapped(SKIN),
            modifiers: Modifiers::default(),
            buttons: Default::default(),
        };
        let (mut ctx, tool) = r.ctx();
        assert!(tool.not_yet(&mut ctx, &begin) && !tool.goes_on(&mut ctx, &begin));
        r.draw();
        assert!(r.session.run().is_none(), "it is on its way to the stage");
        frames(&mut r, 6);
        assert_eq!(r.session.history.undo_depth(), depth);
        assert!(r.begin(PEN) && r.says("state=drawing"), "{}", r.said());
        r.drag(PEN, Vec2::new(720.0, 400.0));
        r.end(PEN);
        frames(&mut r, 6);
        assert_eq!(r.session.history.undo_depth(), depth + 1);
    }
}

#[test]
fn several_joints_are_painted_as_one_and_a_locked_one_keeps_its_own() {
    for device in [PEN, FINGER, PointerDevice::Mouse] {
        let mut r = Rig::at(0.0);
        r.command("studio.lock Chest");
        r.command("studio.gather Hip Chest Head");
        r.settle();
        r.aim(4.0);
        let was = [0, 1, 2].map(|j| r.weights(j)[4]);
        assert!(r.begin(device) && r.says("state=drawing"), "{}", r.said());
        r.drag(device, Vec2::new(720.0, 400.0));
        r.end(device);
        frames(&mut r, 6);
        let now = [0, 1, 2].map(|j| r.weights(j)[4]);
        assert!((now[1] - was[1]).abs() < 1e-6, "{was:?} {now:?}");
        assert!(now.iter().sum::<f32>() <= 1.0 + 1e-5 && r.sums_to_one());
    }
}

/// Lands what is asked for, with a compile behind it that goes on.
fn compiling(r: &mut Rig) -> Arc<std::sync::atomic::AtomicBool> {
    let done = Arc::new(std::sync::atomic::AtomicBool::new(false));
    r.scene.compiles = Some(done.clone());
    done
}

/// Lands what waits, and draws. The compile behind it goes on.
fn land_behind(r: &mut Rig) {
    let commits = std::mem::take(&mut r.session.outbox);
    for landed in ovrig_scene::land(&mut r.scene, commits, &|| false, None) {
        landed.result.unwrap();
        r.session.stepped(landed.step, landed.label);
    }
    r.draw();
}

#[test]
fn shapes_turned_off_are_off_in_the_frame_of_the_press_until_the_rig_is_compiled() {
    let mut r = three();
    let done = compiling(&mut r);
    r.command("studio.shape.off");
    r.draw();
    assert!(r.said().contains("Turned_off_3_shapes"), "{}", r.said());
    assert!(r.session.outbox.is_empty(), "said first");
    r.draw();
    assert!(
        r.scene.overriding(),
        "seen without them before it is written"
    );
    assert!(r.session.outbox[0].release);
    land_behind(&mut r);
    assert!(r.scene.compiling());
    let mesh = r.scene.path_id("/Model/Body").unwrap();
    let mover = r.scene.shape_mover(mesh).unwrap();
    assert!(r.scene.shapes(mover).iter().filter(|s| !s.on).count() >= 3);
    done.store(true, std::sync::atomic::Ordering::Relaxed);
    r.scene.compiled();
    r.frame();
    assert!(!r.scene.overriding());
}

#[test]
fn a_stroke_stays_in_front_of_a_pose_from_before_it() {
    let mut r = sculpting(3.0, "grab");
    let done = compiling(&mut r);
    assert!(r.begin(PEN));
    r.drag(PEN, Vec2::new(740.0, 400.0));
    r.end(PEN);
    r.session.write_run();
    land_behind(&mut r);
    assert!(r.scene.compiling() && shown(&r).is_some());
    r.draw();
    assert!(shown(&r).is_some());
    done.store(true, std::sync::atomic::Ordering::Relaxed);
    r.scene.compiled();
    r.frame();
    r.frame();
    assert!(shown(&r).is_none());
}

#[test]
fn an_undo_is_named_in_the_frame_it_is_asked_for_and_comes_after_a_turning_off() {
    let mut r = three();
    r.command("studio.shape.off");
    let (mut ctx, tool) = r.ctx();
    tool.settle(&mut ctx).unwrap();
    assert_eq!(
        r.session.outbox.len(),
        1,
        "it does not wait for a frame now"
    );
    r.session.undo();
    r.draw();
    let said = r.said();
    assert!(said.contains("Undo:_Turn_off_3_shapes"), "{said}");
    r.frame();
    r.session.redo();
    r.draw();
    let said = r.said();
    assert!(said.contains("Redo:_Turn_off_3_shapes"), "{said}");
}

#[test]
fn an_edit_undone_on_its_way_says_nothing_once_it_is_there() {
    let mut r = three();
    r.command("studio.shape.off");
    r.draw();
    r.draw();
    r.session.landing = true;
    r.draw();
    r.session.undo();
    r.draw();
    let said = r.said();
    assert!(said.contains("Undo:_Turn_off_3_shapes"), "{said}");
    r.session.landing = false;
    r.frame();
    assert!(!r.said().contains("Turned_off"), "{}", r.said());
}

/// Asks for a step back or on, draws one frame, and gives the points shown
/// in it, before the stage has done anything.
fn at_once(r: &mut Rig, redo: bool) -> Option<Vec<f32>> {
    if redo {
        r.session.redo();
    } else {
        r.session.undo();
    }
    r.draw();
    assert!(r.session.unsettled(), "the stage has yet to do it");
    shown(r).map(|points| points.to_vec())
}

fn near(a: &[f32], b: &[f32]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-4)
}

#[test]
fn an_undo_and_a_redo_show_what_they_come_to_in_the_next_frame() {
    let mut r = three();
    let staged = |r: &mut Rig| {
        // The mesh is prepared on a thread of its own.
        frames(r, 2);
        for _ in 0..2000 {
            r.frame();
            let sculpt = r.tool.sculpt().unwrap();
            if let (None, Some(points)) = (shown(r), sculpt.as_staged()) {
                return points.to_vec();
            }
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        panic!("never the stage's own: {}", r.said());
    };
    let first = staged(&mut r);
    assert!(r.begin(PEN));
    r.drag(PEN, Vec2::new(740.0, 400.0));
    r.end(PEN);
    let drawn = staged(&mut r);
    assert!(!near(&first, &drawn));
    r.command("studio.shape.clear");
    let cleared = staged(&mut r);
    assert!(!near(&drawn, &cleared));

    // One after the other, faster than the stage.
    assert!(near(&at_once(&mut r, false).unwrap(), &drawn));
    assert!(near(&at_once(&mut r, false).unwrap(), &first));
    assert!(near(&at_once(&mut r, true).unwrap(), &drawn));
    assert!(near(&staged(&mut r), &drawn), "and that is what it came to");
    assert!(near(&at_once(&mut r, true).unwrap(), &cleared));
    assert!(near(&staged(&mut r), &cleared));
}

/// Frames until the skin in hand is the stage's own, the view having it as
/// its weights pose it: the joint `j` moves a point by `j + 1`. Returns the
/// colours of its weights and where its points are.
fn posed(r: &mut Rig) -> (Vec<f32>, Vec<f32>) {
    let mesh = r.scene.path_id("/Model/Body").unwrap();
    for _ in 0..2000 {
        r.frame();
        let mover = r.scene.path_id("/Rig/Deform/joints").unwrap();
        let count = r.scene.skin_influences(mover).len() as u32;
        let mut points = vec![0.0; r.weights(0).len() * 3];
        for joint in 0..count {
            for (p, w) in r.weights(joint).iter().enumerate() {
                points[p * 3] += w * (joint + 1) as f32;
            }
        }
        r.view.points.insert(mesh, points.clone().into());
        if r.says("state=ready") && r.tool.paint().unwrap().as_staged(0).is_some() {
            frames(r, 3);
            assert!(shown(r).is_none(), "the view has it: {}", r.said());
            return (r.session.heat.as_ref().unwrap().colors.clone(), points);
        }
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    panic!("never the stage's own: {}", r.said());
}

#[test]
fn weights_undone_and_put_back_show_their_colours_and_the_skin_in_the_next_frame() {
    let acts = ["stroke", "prune", "smooth", "mirror", "remove"];
    for (many, act) in [false, true]
        .into_iter()
        .flat_map(|m| acts.map(|act| (m, act)))
    {
        let mut r = Rig::at(0.0);
        r.aim(6.0);
        if many {
            r.command("studio.gather_add Head");
        }
        let mut kept = vec![posed(&mut r)];
        for step in ["stroke", act] {
            let depth = r.session.history.undo_depth();
            if step == "stroke" {
                assert!(r.begin(PEN), "{}", r.said());
                r.drag(PEN, Vec2::new(740.0, 400.0));
                r.end(PEN);
            } else {
                r.command(&format!("studio.joints.{step}"));
            }
            kept.push(posed(&mut r));
            let steps = r.session.history.undo_depth() - depth;
            assert_eq!(steps, 1, "{act} with several: {many}: {}", r.said());
        }
        let what = format!("{act} with several: {many}");
        let undone = |r: &mut Rig, redo: bool, to: usize| {
            let (colours, points) = &kept[to];
            let before = r.session.heat.as_ref().unwrap().colors.clone();
            let skin = at_once(r, redo);
            let heat = r.session.heat.as_ref().unwrap();
            assert_eq!(&heat.colors, colours, "{what}");
            // Where nothing is another nothing has to be shown.
            let same = before == *colours;
            assert!(
                skin.as_ref() == Some(points) || skin.is_none() && same,
                "{what}"
            );
        };
        undone(&mut r, false, 1);
        undone(&mut r, false, 0);
        undone(&mut r, true, 1);
        assert_eq!(
            posed(&mut r),
            kept[1],
            "{what}: and that is what it came to"
        );
    }
}

#[test]
fn an_undo_of_what_was_made_has_what_was_before_in_hand_and_a_redo_the_new() {
    for (edit, new) in [
        ("new Other", "shape=Other"),
        ("duplicate", "shape=ElbowBulge_L_copy"),
        ("inbetween", "shape=ElbowBulge_L"),
    ] {
        let mut r = on_its_way();
        if edit == "inbetween" {
            weigh(&mut r, 0.5);
            frames(&mut r, 10);
        }
        r.tap("list");
        r.command(&format!("studio.shape.{edit}"));
        frames(&mut r, 10);
        for _ in 0..2 {
            assert!(r.says(new), "{edit}: {}", r.said());
            r.session.undo();
            frames(&mut r, 6);
            assert!(r.says("shape=ElbowBulge_L"), "{edit}: {}", r.said());
            assert!(r.says("held=no") && r.says("hidden=0"), "{}", r.said());
            assert!(!r.says("list=closed"), "{edit}: {}", r.said());
            assert_eq!(r.session.said, None, "{edit}");
            r.session.redo();
            frames(&mut r, 6);
        }
        assert!(r.says(new), "{edit}: {}", r.said());
    }
}

#[test]
fn an_undo_of_what_several_became_has_the_several_in_hand() {
    for (edit, new) in [("combine", "many=1"), ("duplicate", "many=3")] {
        let mut r = three();
        r.command(&format!("studio.shape.{edit}"));
        frames(&mut r, 10);
        assert!(r.says(new), "{edit}: {}", r.said());
        assert!(!r.says("lead=ElbowBulge_L"), "{edit}: {}", r.said());
        r.session.undo();
        frames(&mut r, 6);
        assert!(
            r.says("many=3") && r.says("lead=ElbowBulge_L"),
            "{edit}: {}",
            r.said()
        );
        r.session.redo();
        frames(&mut r, 6);
        assert!(!r.says("lead=ElbowBulge_L"), "{edit}: {}", r.said());
        // Two at once, a name given between them.
        r.command("studio.shape.new Other");
        frames(&mut r, 10);
        r.command("studio.shape.rename Another");
        frames(&mut r, 10);
        assert!(r.says("shape=Another"), "{edit}: {}", r.said());
        (0..3).for_each(|_| r.session.undo());
        frames(&mut r, 6);
        assert!(r.says("many=3"), "{edit}: {}", r.said());
    }
}

#[test]
fn only_a_shape_made_with_nothing_in_hand_takes_the_brush_away_with_it() {
    let mut r = Rig::new();
    r.aim(3.0);
    r.open_menu();
    r.command("studio.shape.new Other");
    frames(&mut r, 10);
    assert!(r.says("shape=Other"), "{}", r.said());
    r.session.undo();
    frames(&mut r, 6);
    assert!(!r.tool.open(), "{}", r.said());
    r.session.redo();
    frames(&mut r, 6);
    assert!(r.says("shape=Other"), "{}", r.said());
    // What the user has taken since stays in hand over a redo.
    r.command("studio.shape.duplicate");
    frames(&mut r, 10);
    r.session.undo();
    frames(&mut r, 6);
    r.command("studio.shape.select ElbowBulge_L");
    r.session.redo();
    frames(&mut r, 6);
    assert!(r.says("shape=ElbowBulge_L"), "{}", r.said());
}

#[test]
fn a_copy_is_sculpted_at_once_in_place_of_what_it_is_a_copy_of() {
    let mut r = on_its_way();
    r.command("studio.shape.duplicate");
    frames(&mut r, 10);
    assert!(r.says("held=yes") && r.says("hidden=1"), "{}", r.said());
    assert!(!r.said().contains("too_little"), "{}", r.said());
    r.settle();
    assert!(r.begin(PEN), "{}", r.said());
    r.drag(PEN, Vec2::new(740.0, 400.0));
    r.end(PEN);
    frames(&mut r, 6);
    assert!(moves(&mut r)
        .iter()
        .any(|(name, n)| name == "ElbowBulge_L_copy" && *n > 0));
    // Let go of, both are as the rig has them.
    r.command("studio.shape.hold off");
    frames(&mut r, 4);
    assert!(r.says("held=no") && r.says("hidden=0"), "{}", r.said());
    r.command("studio.shape.hold on");
    frames(&mut r, 4);
    assert!(r.says("hidden=1"), "{}", r.said());
    r.command("studio.shape.select ElbowBulge_L");
    frames(&mut r, 4);
    assert!(r.says("hidden=0"), "{}", r.said());
}
