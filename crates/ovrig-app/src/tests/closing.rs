//! Closing the app: with unsaved edits it asks Save, Discard or Cancel.

use super::*;
use std::path::Path;
use std::time::Duration;

fn frame(app: &mut App) {
    app.frame(app.clock + 1.0 / 60.0, 1.0 / 60.0).unwrap();
}

/// Closes as the window's X does, and has the question on show in the very
/// next frame.
fn asked(app: &mut App) {
    assert!(!app.close(), "it closed: {:?}", app.host.describe("file"));
    frame(app);
    assert!(file_says(app, "question=close"), "{}", line(app));
    assert!(!app.may_close());
}

fn line(app: &App) -> String {
    app.host.describe("file").unwrap()
}

/// What the question says.
fn words(app: &mut App) -> String {
    let (session, scene) = (&mut app.session, app.scene.as_mut());
    app.host.draw(session, scene, &mut app.viewport).unwrap();
    let list = std::mem::take(&mut app.viewport.editor_overlay);
    let texts = list.prims.iter().filter_map(|p| {
        let text = p.kind == ovrig_types::draw::PrimKind::Text;
        text.then(|| list.text[p.first as usize..(p.first + p.count) as usize].to_string())
    });
    texts.collect::<Vec<_>>().join(" ")
}

fn closes(app: &mut App) {
    go_until(app, "closed", App::may_close);
}

/// Goes by a number of frames, in which it does not close.
fn stays(app: &mut App) {
    for _ in 0..40 {
        frame(app);
        assert!(!app.may_close());
    }
}

fn edited(name: &str) -> (App, std::path::PathBuf) {
    let (mut app, dir) = started_app(name);
    edit(&mut app);
    app.wait_for_commits().unwrap();
    (app, dir)
}

fn over(dir: &Path) {
    let _ = std::fs::remove_dir_all(dir);
}

/// Whether every file of the stage can be written, on or off.
fn lock(dir: &Path, on: bool) {
    for file in std::fs::read_dir(dir).unwrap().flatten() {
        let mut may = file.metadata().unwrap().permissions();
        may.set_readonly(on);
        std::fs::set_permissions(file.path(), may).unwrap();
    }
}

#[test]
fn with_nothing_unsaved_it_closes_at_once() {
    let (mut app, dir) = started_app("close_clean");
    assert!(app.close());
    over(&dir);
    // Before a stage is up, and with no file at all.
    let mut app = null_app("animate");
    assert!(app.close());
}

#[test]
fn a_saved_edit_is_no_reason_to_ask() {
    let (mut app, dir) = edited("close_saved");
    app.command("file.save").unwrap();
    go_until(&mut app, "saved", |app| {
        app.notice() == Some("Saved 1 layer")
    });
    assert!(app.close());
    over(&dir);
}

#[test]
fn save_writes_the_files_and_then_it_closes() {
    let (mut app, dir) = edited("close_save");
    let before = all_text(&dir);
    asked(&mut app);
    assert!(words(&mut app).contains("Save the edits to shot.usda first?"));
    assert!(words(&mut app).contains("Unsaved: shot.usda. Discard closes ovRig without them."));
    assert_eq!(all_text(&dir), before);
    app.lag = Duration::from_millis(50);
    tap_file(&mut app, "answer:0");
    closes(&mut app);
    assert_ne!(all_text(&dir), before, "nothing was written");
    assert!(!app.busy() && !unsaved(&mut app));
    over(&dir);
}

#[test]
fn discard_closes_and_leaves_the_files_as_they_are() {
    for (name, underway) in [("close_drop", false), ("close_drop_late", true)] {
        let (mut app, dir) = started_app(name);
        let before = all_text(&dir);
        app.lag = Duration::from_millis(if underway { 200 } else { 0 });
        edit(&mut app);
        if underway {
            go_until(&mut app, "underway", |app| app.busy());
        } else {
            app.wait_for_commits().unwrap();
        }
        asked(&mut app);
        tap_file(&mut app, "answer:1");
        frame(&mut app);
        assert!(app.may_close(), "{}", line(&app));
        assert_eq!(all_text(&dir), before);
        over(&dir);
    }
}

#[test]
fn cancel_goes_back_to_everything_as_it_was() {
    let (mut app, dir) = edited("close_cancel");
    browse(&mut app);
    for _ in 0..40 {
        frame(&mut app);
    }
    let before = (line(&app), app.session.history.undo_depth());
    type Way = fn(&mut App);
    let ways: [(&str, Way); 5] = [
        ("the button", |app| {
            // By a finger that is down for some frames.
            let at = app.target("file", "answer:2").unwrap();
            for phase in [PointerPhase::Down, PointerPhase::Move, PointerPhase::Up] {
                let touch = PointerDevice::Touch;
                app.pointer(&PointerSample::new(touch, phase, 3, app.clock, at.x, at.y))
                    .unwrap();
                frame(app);
            }
        }),
        ("Escape", |app| {
            app.key(&KeyChord::plain("escape")).unwrap();
        }),
        ("a tap beside it", |app| {
            tap(app, ovrig_types::Vec2::new(8.0, 300.0)).unwrap()
        }),
        ("its X", |app| {
            let x = app.host.closers().last().unwrap().at;
            tap(app, x).unwrap();
        }),
        ("the keys", |app| {
            for key in ["right", "tab", "enter"] {
                app.key(&KeyChord::plain(key)).unwrap();
            }
        }),
    ];
    for (name, way) in ways {
        asked(&mut app);
        // A second X while it asks is no answer.
        assert!(!app.close());
        frame(&mut app);
        assert!(file_says(&app, "question=close"), "{name}");
        way(&mut app);
        assert!(!app.closing(), "{name}");
        frame(&mut app);
        let after = (line(&app), app.session.history.undo_depth());
        assert_eq!(after, before, "{name}");
        stays(&mut app);
    }
    assert!(unsaved(&mut app));
    // The Open panel is there to be used.
    tap_file(&mut app, "row:next.usda");
    assert!(file_says(&app, "question=unsaved lit=save"));
    over(&dir);
}

#[test]
fn enter_saves_and_the_keys_reach_nothing_behind() {
    let (mut app, dir) = edited("close_keys");
    let before = all_text(&dir);
    asked(&mut app);
    let playing = app.session.playing;
    app.key(&KeyChord::plain("space")).unwrap();
    app.key(&KeyChord::ctrl("z")).unwrap();
    app.command("playback.play").unwrap();
    app.command("file.save").unwrap();
    assert!(file_says(&app, "job=none"));
    assert_eq!(app.session.playing, playing);
    assert!(app.session.outbox.is_empty());
    assert!(!app.wants_text() && !app.wants_keys());
    app.key(&KeyChord::plain("enter")).unwrap();
    closes(&mut app);
    assert_ne!(all_text(&dir), before);
    over(&dir);
}

#[test]
fn quit_asks_as_the_x_does() {
    let (mut app, dir) = edited("close_quit");
    app.key(&KeyChord::ctrl("q")).unwrap();
    frame(&mut app);
    assert!(file_says(&app, "question=close"));
    app.key(&KeyChord::plain("escape")).unwrap();
    // While the scene is away too, and with an editor that takes every key.
    app.lag = Duration::from_millis(200);
    edit(&mut app);
    go_until(&mut app, "underway", |app| app.busy());
    app.command("file.quit").unwrap();
    frame(&mut app);
    assert!(app.busy() && file_says(&app, "question=close"));
    over(&dir);
}

#[test]
fn a_save_that_fails_says_why_and_it_stays_open() {
    let (mut app, dir) = edited("close_locked");
    lock(&dir, true);
    asked(&mut app);
    tap_file(&mut app, "answer:0");
    go_until(&mut app, "refused", |app| !app.closing());
    frame(&mut app);
    assert!(app.notice().unwrap().contains("could not write"));
    assert!(unsaved(&mut app));
    stays(&mut app);
    // It is asked about again, and goes once it can be written.
    lock(&dir, false);
    asked(&mut app);
    tap_file(&mut app, "answer:0");
    closes(&mut app);
    over(&dir);
}

#[test]
fn a_file_changed_on_disk_is_asked_about_as_for_any_save() {
    let (mut app, dir) = edited("close_changed");
    let file = dir.join("shot.usda");
    let theirs = "#usda 1.0\n# theirs, and longer than it was\n";
    std::fs::write(&file, theirs).unwrap();
    for (answer, goes) in [("answer:1", false), ("answer:0", true)] {
        asked(&mut app);
        tap_file(&mut app, "answer:0");
        go_until(&mut app, "asked again", |app| {
            file_says(app, "question=changed")
        });
        tap_file(&mut app, answer);
        if goes {
            closes(&mut app);
            assert_ne!(std::fs::read_to_string(&file).unwrap(), theirs);
        } else {
            go_until(&mut app, "called off", |app| !app.closing());
            assert_eq!(std::fs::read_to_string(&file).unwrap(), theirs);
            assert!(unsaved(&mut app));
        }
    }
    over(&dir);
}

#[test]
fn an_edit_still_on_its_way_counts_and_save_takes_it_along() {
    let (mut app, dir) = started_app("close_landing");
    let before = all_text(&dir);
    app.lag = Duration::from_millis(300);
    edit(&mut app);
    go_until(&mut app, "underway", |app| app.busy());
    asked(&mut app);
    assert!(app.busy(), "it waited for the scene");
    assert!(words(&mut app).contains("edits still on their way"));
    // It is answered at once too.
    tap_file(&mut app, "answer:0");
    assert!(app.busy() && file_says(&app, "panel=closed"));
    closes(&mut app);
    assert_ne!(all_text(&dir), before);
    assert!(!unsaved(&mut app));
    over(&dir);
}

#[test]
fn the_question_follows_what_lands_under_it() {
    let (mut app, dir) = started_app("close_lands");
    app.lag = Duration::from_millis(100);
    edit(&mut app);
    go_until(&mut app, "underway", |app| app.busy());
    asked(&mut app);
    go_until(&mut app, "landed", |app| !app.busy());
    frame(&mut app);
    assert!(words(&mut app).contains("Unsaved: shot.usda. Discard"));
    over(&dir);
}

#[test]
fn a_rig_that_compiles_holds_neither_the_question_nor_the_save_up() {
    static COMPILED: std::sync::OnceLock<Arc<AtomicBool>> = std::sync::OnceLock::new();
    let (mut app, dir) = started_app_by("close_compiles", |layer| {
        let mut scene = NullScene::new();
        scene.keep_files(Path::new(layer).parent().unwrap())?;
        scene.compiles = Some(COMPILED.get_or_init(Default::default).clone());
        Ok(Box::new(scene))
    });
    let before = all_text(&dir);
    edit(&mut app);
    go_until(&mut app, "compiling", |app| app.scene.compiling());
    asked(&mut app);
    tap_file(&mut app, "answer:0");
    for _ in 0..20 {
        frame(&mut app);
    }
    assert!(app.scene.compiling() && app.closing());
    COMPILED.get().unwrap().store(true, Ordering::Relaxed);
    closes(&mut app);
    assert_ne!(all_text(&dir), before);
    over(&dir);
}

#[test]
fn a_save_already_running_is_waited_for_and_never_cut_short() {
    let (mut app, dir) = edited("close_saving");
    let before = all_text(&dir);
    app.lag = Duration::from_millis(200);
    let save = |app: &mut App| {
        app.command("file.save").unwrap();
        go_until(app, "saving", |app| {
            app.flight.as_ref().is_some_and(|f| f.writes)
        });
    };
    save(&mut app);
    asked(&mut app);
    // It is written: nothing is left to ask about.
    closes(&mut app);
    assert!(!app.busy());
    let saved = all_text(&dir);
    assert_ne!(saved, before);
    over(&dir);

    let (mut app, dir) = edited("close_saving_drop");
    app.lag = Duration::from_millis(200);
    save(&mut app);
    asked(&mut app);
    tap_file(&mut app, "answer:1");
    frame(&mut app);
    assert!(!app.may_close(), "the file is being written");
    closes(&mut app);
    assert!(!app.busy());
    over(&dir);
}

#[test]
fn a_save_not_begun_is_not_begun_once_the_edits_are_let_go_of() {
    let (mut app, dir) = edited("close_unbegun");
    let before = all_text(&dir);
    app.lag = Duration::from_millis(100);
    edit(&mut app);
    go_until(&mut app, "underway", |app| app.busy());
    app.session.stage.ask(StageRequest::Save {
        layers: vec![dir.join("shot.usda").to_string_lossy().replace('\\', "/")],
    });
    asked(&mut app);
    tap_file(&mut app, "answer:1");
    for _ in 0..200 {
        frame(&mut app);
        std::thread::sleep(Duration::from_millis(1));
    }
    assert!(app.may_close());
    assert_eq!(all_text(&dir), before);
    over(&dir);
}

#[test]
fn input_that_waits_is_kept_for_cancel_and_never_answers_the_question() {
    let (mut app, dir) = started_app("close_held");
    app.lag = Duration::from_millis(200);
    edit(&mut app);
    go_until(&mut app, "underway", |app| app.busy());
    app.command("playback.play").unwrap();
    app.key(&KeyChord::plain("escape")).unwrap();
    assert_eq!(app.held.len(), 2);
    asked(&mut app);
    go_until(&mut app, "landed", |app| !app.busy());
    for _ in 0..5 {
        frame(&mut app);
    }
    assert!(file_says(&app, "question=close") && !app.session.playing);
    tap_file(&mut app, "answer:2");
    go_until(&mut app, "played", |app| app.session.playing);
    assert!(!app.closing());
    over(&dir);
}

#[test]
fn the_question_waits_for_a_hand_at_work_unless_asked_twice() {
    let (mut app, dir) = edited("close_hand");
    let at = |app: &mut App, phase, x: f32| {
        let sample = PointerSample::new(PointerDevice::Pen, phase, 7, app.clock, x, 300.0);
        app.pointer(&sample).unwrap();
    };
    for twice in [false, true] {
        at(&mut app, PointerPhase::Down, 500.0);
        at(&mut app, PointerPhase::Move, 540.0);
        frame(&mut app);
        assert!(!app.close());
        frame(&mut app);
        assert!(!file_says(&app, "question=close"), "under a hand");
        if twice {
            assert!(!app.close());
        } else {
            at(&mut app, PointerPhase::Up, 540.0);
        }
        frame(&mut app);
        assert!(file_says(&app, "question=close"), "{}", line(&app));
        if twice {
            // Its end is no answer.
            at(&mut app, PointerPhase::Up, 540.0);
            assert!(app.closing());
        }
        app.key(&KeyChord::plain("escape")).unwrap();
        assert!(!app.closing());
        frame(&mut app);
    }
    over(&dir);
}

#[test]
fn a_scene_without_a_file_goes_to_save_as_and_cancel_there_keeps_it_open() {
    let dir = std::env::temp_dir().join(format!("ovrig_app_close_new_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut app = null_app("rig.rig");
    edit(&mut app);
    app.wait_for_commits().unwrap();
    let to_save_as = |app: &mut App| {
        asked(app);
        tap_file(app, "answer:0");
        go_until(app, "asked for a name", |app| {
            file_says(app, "panel=save_as")
        });
    };
    to_save_as(&mut app);
    app.key(&KeyChord::plain("escape")).unwrap();
    go_until(&mut app, "called off", |app| !app.closing());
    assert!(unsaved(&mut app));
    stays(&mut app);

    to_save_as(&mut app);
    tap_file(&mut app, "address");
    let place = dir.to_string_lossy().replace('\\', "/");
    app.text(&TextInput::Insert(place)).unwrap();
    app.text(&TextInput::Submit).unwrap();
    go_until(&mut app, "listed", |app| file_says(app, "listing=ready"));
    tap_file(&mut app, "name");
    app.text(&TextInput::Insert("mine.usda".into())).unwrap();
    tap_file(&mut app, "save");
    closes(&mut app);
    assert!(std::fs::metadata(dir.join("mine.usda")).unwrap().len() > 0);
    over(&dir);
}

#[test]
fn text_that_is_typed_and_not_applied_counts() {
    let (mut app, dir) = edited("close_text");
    app.command("file.save").unwrap();
    go_until(&mut app, "saved", |app| {
        app.notice() == Some("Saved 1 layer")
    });
    let before = all_text(&dir);
    app.command("file.edit_text").unwrap();
    go_until(&mut app, "read", |app| {
        file_says(app, "editor=open keys=editor")
    });
    let type_over = |app: &mut App, find: &str, with: &str| {
        app.key(&KeyChord::ctrl("f")).unwrap();
        app.text(&TextInput::Insert(find.into())).unwrap();
        app.text(&TextInput::Submit).unwrap();
        app.key(&KeyChord::plain("escape")).unwrap();
        app.text(&TextInput::Insert(with.into())).unwrap();
        frame(app);
    };
    // It does not parse: that is said, and the text is still there.
    type_over(&mut app, "= 2", "= = oops");
    asked(&mut app);
    assert!(words(&mut app).contains("what is typed in shot.usda"));
    assert!(!app.wants_keys(), "the editor types under the question");
    tap_file(&mut app, "answer:0");
    go_until(&mut app, "refused", |app| !app.closing());
    frame(&mut app);
    let notice = app.notice().unwrap_or_default().to_string();
    assert!(notice.starts_with("Not saved: shot.usda: "), "{notice}");
    assert!(app.wants_keys() && file_says(&app, "editor=open"));
    assert_eq!(all_text(&dir), before);
    type_over(&mut app, "= = oops", "= 42");
    asked(&mut app);
    tap_file(&mut app, "answer:0");
    closes(&mut app);
    assert_ne!(all_text(&dir), before);
    let tx = app.scene.path_id("/Rig/Arm_L/hand_ctl.avars:tx").unwrap();
    assert_eq!(app.scene.attribute_value(tx), Some(vec![42.0]));
    over(&dir);
}

#[test]
fn the_system_is_told_of_unsaved_edits_without_asking_the_scene() {
    let (mut app, dir) = started_app("close_system");
    for _ in 0..40 {
        frame(&mut app);
    }
    assert!(!app.may_be_unsaved());
    app.lag = Duration::from_millis(100);
    edit(&mut app);
    assert!(app.may_be_unsaved(), "it waits to go");
    go_until(&mut app, "underway", |app| app.busy());
    assert!(app.may_be_unsaved(), "it is on its way");
    go_until(&mut app, "landed", |app| !app.busy());
    for _ in 0..40 {
        assert!(app.may_be_unsaved(), "it has landed");
        frame(&mut app);
    }
    app.command("file.save").unwrap();
    go_until(&mut app, "saved", |app| {
        app.notice() == Some("Saved 1 layer")
    });
    go_until(&mut app, "seen", |app| !app.may_be_unsaved());
    over(&dir);
}

#[test]
fn frames_without_a_window_end_with_edits_unsaved() {
    let (mut app, dir) = edited("close_headless");
    app.run_headless(5).unwrap();
    assert!(!app.closing() && unsaved(&mut app));
    over(&dir);
}

/// Strokes that are in the hand alone are unsaved work: the question names
/// them, Cancel leaves them in the hand, and Save has them in the file.
#[test]
fn strokes_in_the_hand_are_asked_about_and_saved() {
    let body = |layer: &str| -> ovrig_types::Result<_> { Ok(Box::new(over_the_body(layer)?) as _) };
    let (mut app, dir) = app_with_strokes("close_strokes", 2, body);
    let before = all_text(&dir);
    assert!(app.may_be_unsaved());
    asked(&mut app);
    assert!(words(&mut app).contains("2 strokes on"));
    tap_file(&mut app, "answer:2");
    frame(&mut app);
    assert!(!app.closing());
    assert_eq!(app.session.unwritten(), 2, "Cancel wrote or lost them");
    asked(&mut app);
    app.lag = Duration::from_millis(50);
    tap_file(&mut app, "answer:0");
    closes(&mut app);
    assert_eq!(app.session.unwritten(), 0);
    assert!(!unsaved(&mut app) && reach(&mut app) > 0.0);
    assert_ne!(all_text(&dir), before);
    over(&dir);
}

#[test]
fn discard_writes_no_stroke_that_is_in_the_hand() {
    let body = |layer: &str| -> ovrig_types::Result<_> { Ok(Box::new(over_the_body(layer)?) as _) };
    let (mut app, dir) = app_with_strokes("close_strokes_drop", 2, body);
    let (before, landed) = (all_text(&dir), app.commit_log().landed);
    asked(&mut app);
    tap_file(&mut app, "answer:1");
    closes(&mut app);
    assert_eq!(app.commit_log().landed, landed);
    assert_eq!(all_text(&dir), before);
    over(&dir);
}

/// The stage will not take it: Save does not close the app without it, and
/// asks what is to become of it. Closing again asks that at once.
#[test]
fn a_refused_stroke_keeps_the_app_open_until_the_user_lets_go_of_it() {
    static REFUSES: std::sync::OnceLock<Arc<AtomicBool>> = std::sync::OnceLock::new();
    let (mut app, dir) = app_with_strokes("close_refused", 1, |layer| {
        let mut scene = over_the_body(layer)?;
        scene.refuses = Some(REFUSES.get_or_init(Default::default).clone());
        Ok(Box::new(scene))
    });
    REFUSES.get().unwrap().store(true, Ordering::Relaxed);
    asked(&mut app);
    tap_file(&mut app, "answer:0");
    go_until(&mut app, "refused", |app| {
        line(app).contains("question=refused")
    });
    assert!(!app.may_close() && app.session.unwritten() == 1);
    // Cancel, and it is still there.
    tap_file(&mut app, "answer:2");
    frame(&mut app);
    assert!(!app.closing());
    stays(&mut app);
    assert_eq!(app.session.unwritten(), 1);
    assert!(!app.close());
    frame(&mut app);
    assert!(line(&app).contains("question=refused"), "{}", line(&app));
    tap_file(&mut app, "answer:1");
    closes(&mut app);
    over(&dir);
}

/// Left out, the stroke is gone and the app stays, with nothing more to ask.
#[test]
fn a_refused_stroke_left_out_on_closing_leaves_the_app_open() {
    static REFUSES: std::sync::OnceLock<Arc<AtomicBool>> = std::sync::OnceLock::new();
    let (mut app, dir) = app_with_strokes("close_left_out", 1, |layer| {
        let mut scene = over_the_body(layer)?;
        scene.refuses = Some(REFUSES.get_or_init(Default::default).clone());
        Ok(Box::new(scene))
    });
    REFUSES.get().unwrap().store(true, Ordering::Relaxed);
    asked(&mut app);
    tap_file(&mut app, "answer:0");
    go_until(&mut app, "refused", |app| {
        line(app).contains("question=refused")
    });
    tap_file(&mut app, "answer:0");
    frame(&mut app);
    assert!(!app.closing());
    stays(&mut app);
    assert_eq!(app.session.unwritten(), 0);
    app.close();
    closes(&mut app);
    over(&dir);
}

/// A run refused as a whole keeps the file from being saved: Try again saves
/// it with all of them and closes, once the stage takes them.
#[test]
fn a_run_refused_whole_can_be_tried_again_on_closing() {
    for (n, again) in [true, false].into_iter().enumerate() {
        let body =
            |layer: &str| -> ovrig_types::Result<_> { Ok(Box::new(over_the_body(layer)?) as _) };
        let (mut app, dir) = app_with_strokes(&format!("close_whole_{n}"), 2, body);
        let before = all_text(&dir);
        // On its way to the stage, which will have none of it.
        app.session.write_run();
        let run = app.session.outbox.pop().unwrap();
        let why = "the layer is locked";
        app.session.run_refused(&run.step, run.transaction, why);
        assert_eq!(app.session.unwritten(), 2);
        frame(&mut app);
        assert!(!app.close());
        go_until(&mut app, "asked", |app| {
            line(app).contains("question=refused")
        });
        assert!(words(&mut app).contains("the layer is locked"));
        tap_file(&mut app, if again { "answer:0" } else { "answer:1" });
        closes(&mut app);
        assert_eq!(app.session.unwritten(), 0);
        assert_eq!(all_text(&dir) != before, again);
        over(&dir);
    }
}

/// One of three is refused: Save has the other two in the file, and the app
/// stays open with the one.
#[test]
fn save_on_closing_writes_the_good_strokes_and_stays_for_the_refused_one() {
    static REFUSES: std::sync::OnceLock<Arc<AtomicBool>> = std::sync::OnceLock::new();
    let (mut app, dir) = app_with_strokes("close_mixed", 2, |layer| {
        let mut scene = over_the_body(layer)?;
        scene.refuses = Some(REFUSES.get_or_init(Default::default).clone());
        Ok(Box::new(scene))
    });
    let refuses = REFUSES.get().unwrap();
    go_until(&mut app, "known to be good", |app| {
        app.session.untried().is_none()
    });
    let before = all_text(&dir);
    refuses.store(true, Ordering::Relaxed);
    stroke(&mut app, true);
    go_until(&mut app, "told", |app| !app.session.kept.is_empty());
    refuses.store(false, Ordering::Relaxed);
    asked(&mut app);
    tap_file(&mut app, "answer:0");
    go_until(&mut app, "refused", |app| {
        line(app).contains("question=refused")
    });
    assert_eq!(app.session.unwritten(), 1, "only the refused one is left");
    assert!(!unsaved(&mut app) && reach(&mut app) > 0.0);
    assert_ne!(all_text(&dir), before, "the two are not in the file");
    over(&dir);
}

/// What is done while the scene is away, or before a shape is there to be
/// drawn on, is held. The question of closing comes before it is played, and
/// neither Save nor Cancel may lose it, however long the answer takes.
mod held_behind_the_question {
    use super::*;
    use ovrig_tools::avar;
    use ovrig_types::{math, Vec2};
    use std::sync::atomic::AtomicU32;

    #[derive(Clone, Copy, Debug, PartialEq)]
    enum Work {
        Stroke,
        Gizmo,
        Avar,
    }

    /// Save, Discard and Cancel, late and at once.
    /// With no question at all it lands too.
    const CASES: [(&str, bool); 7] = [
        ("", true),
        ("answer:0", true),
        ("answer:0", false),
        ("answer:1", true),
        ("answer:1", false),
        ("answer:2", true),
        ("answer:2", false),
    ];

    const SLOW: Duration = Duration::from_millis(300);

    fn app_with(work: Work, name: &str) -> (App, std::path::PathBuf) {
        let opener: Opener = |layer| {
            let mut scene = NullScene::new();
            scene.keep_files(Path::new(layer).parent().unwrap())?;
            let body = scene.path_id("/Model/Body")?;
            scene.set_mesh_under(Some(ovrig_types::MeshHit {
                mesh: body,
                face: 0,
                point: 0,
                edge: [0, 1],
                position: [0.0; 3],
                distance: 1.0,
            }));
            scene.set_slow_sculpt(SLOW);
            Ok(Box::new(scene))
        };
        let (mut app, dir) = started_app_by(&format!("held_{work:?}_{name}"), opener);
        if work != Work::Stroke {
            let hand = app.scene.path_id("/Rig/Arm_L/hand_ctl").unwrap();
            app.session
                .selection
                .apply(ovrig_core::SelectMode::Replace, &[hand]);
            app.command("workspace.animate").unwrap();
            app.key(&KeyChord::plain("f")).unwrap();
            app.command("gizmo.translate").unwrap();
            for _ in 0..4 {
                frame(&mut app);
            }
        }
        (app, dir)
    }

    fn drag(app: &mut App, from: Vec2) {
        mouse(app, PointerPhase::Down, (from.x, from.y), false);
        for n in 1..=4 {
            let x = from.x + 6.0 * n as f32;
            mouse(app, PointerPhase::Move, (x, from.y), false);
            frame(app);
        }
        mouse(app, PointerPhase::Up, (from.x + 24.0, from.y), false);
    }

    /// The value the drags of a gizmo and of an avar's row change.
    fn tx(app: &mut App) -> f64 {
        let tx = app.scene.path_id("/Rig/Arm_L/hand_ctl.avars:tx").unwrap();
        app.scene.attribute_value(tx).map_or(0.0, |v| v[0])
    }

    /// Where a drag does this work, as found on an app with nothing to wait
    /// for.
    fn place(work: Work) -> Vec2 {
        let (mut app, dir) = app_with(work, "place");
        let hand = app.scene.path_id("/Rig/Arm_L/hand_ctl").unwrap();
        let world = app.scene.control_frame(hand).unwrap().world;
        let centre = app.viewport.view().project(math::translation(&world));
        let mut at = centre.unwrap();
        if work == Work::Avar {
            // The bar of tx, the first row of the panel by the control.
            let rows = app.scene.channels(hand).len();
            let own = avar::panel_rect(app.viewport.rect, None, rows);
            let panels = app.viewport.claims.iter();
            let panels = panels.filter(|panel| (panel.height() - own.height()).abs() < 1.0);
            let bars = panels.flat_map(|panel| {
                let x = panel.min.x + 0.8 * panel.width();
                let downs = (0..panel.height() as u32).map(move |y| (x, panel.min.y + y as f32));
                downs.filter_map(|(x, y)| {
                    let at = Vec2::new(x, y + 6.0);
                    (avar::hit(*panel, rows, at) == Some(avar::Hit::Row(0))).then_some(at)
                })
            });
            at = bars
                .into_iter()
                .next()
                .unwrap_or_else(|| panic!("nowhere {own:?} {:?}", app.viewport.claims));
        }
        let before = tx(&mut app);
        drag(&mut app, at);
        frame(&mut app);
        app.wait_for_commits().unwrap();
        assert_ne!(tx(&mut app), before, "{work:?}: the drag does nothing");
        over(&dir);
        at
    }

    fn kept(work: Work, answer: &str, late: bool) -> bool {
        let case = format!("{work:?}, {answer}, late: {late}");
        let at = (work != Work::Stroke).then(|| place(work));
        let (mut app, dir) = app_with(work, "kept");
        let before = all_text(&dir);
        let steps = match at {
            None => {
                open_menu(&mut app, Vec2::new(900.0, 200.0));
                app.command("studio.shape.select ElbowBulge_L").unwrap();
                app.viewport.close_menu();
                frame(&mut app);
                stroke(&mut app, true);
                1
            }
            Some(at) => {
                app.lag = 5 * SLOW;
                // Of another control, for the hand's gizmo to stay.
                let other = app.scene.path_id("/Rig/Root_ctl.avars:tx").unwrap();
                leave(&mut app, other, 0.5);
                frame(&mut app);
                drag(&mut app, at);
                2
            }
        };
        if app.held.is_empty() {
            over(&dir);
            return false; // what it was to wait for was over already
        }
        assert!(app.session.history.undo_depth() < steps, "{case}");
        if !answer.is_empty() {
            asked(&mut app);
        }
        if late {
            // As a person answers: long after there is anything to wait for.
            let mut still = 0;
            for _ in frames_for(SETTLE) {
                frame(&mut app);
                std::thread::yield_now();
                still = if app.busy() { 0 } else { still + 1 };
                if still > 60 {
                    break;
                }
            }
            assert!(still > 60, "{case}: the scene never came back");
            std::thread::sleep(2 * SLOW);
        }
        if !answer.is_empty() {
            tap_file(&mut app, answer);
        }
        if answer == "answer:1" {
            closes(&mut app);
            assert_eq!(all_text(&dir), before, "{case}: it was let go of");
            over(&dir);
            return true;
        }
        if answer == "answer:0" {
            closes(&mut app);
            assert!(!unsaved(&mut app), "{case}: something is not saved");
        } else {
            for _ in frames_for(SETTLE) {
                frame(&mut app);
                std::thread::yield_now();
                if app.session.history.undo_depth() == steps {
                    break;
                }
            }
            assert!(!app.closing(), "{case}");
        }
        let depth = app.session.history.undo_depth();
        assert_eq!(depth, steps, "{case}: it is lost");
        if work != Work::Stroke {
            app.wait_for_commits().unwrap();
            assert_ne!(tx(&mut app), 0.0, "{case}: it is lost");
        }
        over(&dir);
        true
    }

    /// Each case, set up again where the machine left no time to hold anything.
    fn outlives(work: Work) {
        for (answer, late) in CASES {
            let held = (0..20).any(|_| kept(work, answer, late));
            assert!(held, "{work:?}, {answer}, late: {late}: nothing was held");
        }
    }

    #[test]
    fn a_stroke_held_while_its_shape_opens_outlives_the_question() {
        outlives(Work::Stroke);
    }

    #[test]
    fn a_gizmo_drag_held_while_the_app_is_busy_outlives_the_question() {
        outlives(Work::Gizmo);
    }

    #[test]
    fn an_avar_edit_held_while_the_app_is_busy_outlives_the_question() {
        outlives(Work::Avar);
    }

    /// The question may be a save's own: the file is another on disk. Returns
    /// whether it came while the stroke was held; the shape takes longer to
    /// open with each `go`, for a machine with little time.
    fn kept_while_a_save_asks(answer: &str, go: u32) -> bool {
        static GO: AtomicU32 = AtomicU32::new(1);
        GO.store(go, Ordering::Relaxed);
        let opener: Opener = |layer| {
            let mut scene = over_the_body(layer)?;
            scene.set_slow_sculpt(GO.load(Ordering::Relaxed) * SLOW);
            Ok(Box::new(scene))
        };
        let (mut app, dir) = started_app_by("held_asks", opener);
        edit(&mut app);
        app.wait_for_commits().unwrap();
        // The tool is to know the file as it was opened.
        for _ in 0..20 * go {
            frame(&mut app);
            std::thread::sleep(Duration::from_millis(5));
        }
        if !answer.is_empty() {
            let theirs = "#usda 1.0\n# theirs, and longer than it was\n";
            std::fs::write(dir.join("shot.usda"), theirs).unwrap();
        }
        let steps = app.session.history.undo_depth();
        open_menu(&mut app, Vec2::new(900.0, 200.0));
        app.command("studio.shape.select ElbowBulge_L").unwrap();
        app.viewport.close_menu();
        frame(&mut app);
        app.command("file.save").unwrap();
        stroke(&mut app, true);
        // The question may be there before the pen is up.
        let held = !app.held.is_empty() || !app.aside.is_empty();
        let saved = |app: &App| app.notice().is_some_and(|n| n.starts_with("Saved"));
        go_until(&mut app, "asked or saved", |app| {
            saved(app) || file_says(app, "question=changed")
        });
        let asked = file_says(&app, "question=changed");
        let waits = app.session.history.undo_depth() == steps;
        if asked {
            for _ in 0..60 {
                frame(&mut app);
                std::thread::sleep(Duration::from_millis(10));
            }
            tap_file(&mut app, answer);
        }
        // Whatever came before what, it is not lost.
        go_until(&mut app, "played", |app| {
            app.session.history.undo_depth() == steps + 1
        });
        over(&dir);
        held && (answer.is_empty() || asked && waits)
    }

    #[test]
    fn a_stroke_held_when_a_save_asks_outlives_its_question() {
        // With no question, as a file of its own has none, it lands too.
        for answer in ["", "answer:0", "answer:1"] {
            let came = (1..=20).any(|go| kept_while_a_save_asks(answer, go));
            assert!(came, "{answer}: it never came while the stroke was held");
        }
    }

    /// Returns whether the stroke was held.
    fn kept_if_refused(late: bool) -> bool {
        static REFUSES: std::sync::OnceLock<Arc<AtomicBool>> = std::sync::OnceLock::new();
        let (mut app, dir) = started_app_by(&format!("held_refused_{late}"), |layer| {
            let mut scene = over_the_body(layer)?;
            scene.set_slow_sculpt(SLOW);
            scene.refuses = Some(REFUSES.get_or_init(Default::default).clone());
            Ok(Box::new(scene))
        });
        let refuses = REFUSES.get().unwrap();
        refuses.store(false, Ordering::Relaxed);
        open_menu(&mut app, Vec2::new(900.0, 200.0));
        app.command("studio.shape.select ElbowBulge_L").unwrap();
        app.viewport.close_menu();
        frame(&mut app);
        stroke(&mut app, true);
        if app.held.is_empty() {
            over(&dir);
            return false;
        }
        refuses.store(true, Ordering::Relaxed);
        asked(&mut app);
        if late {
            for _ in 0..60 {
                frame(&mut app);
                std::thread::sleep(Duration::from_millis(10));
            }
        }
        tap_file(&mut app, "answer:0");
        go_until(&mut app, "refused", |app| {
            assert!(!app.may_close(), "late: {late}: it is lost");
            line(app).contains("question=refused")
        });
        assert_eq!(app.session.unwritten(), 1, "late: {late}");
        tap_file(&mut app, "answer:2");
        frame(&mut app);
        stays(&mut app);
        over(&dir);
        true
    }

    /// One the stage then refuses is no less there: it keeps the app open.
    #[test]
    fn a_held_stroke_the_stage_refuses_keeps_the_app_open() {
        for late in [true, false] {
            let held = (0..20).any(|_| kept_if_refused(late));
            assert!(held, "late: {late}: nothing was held");
        }
    }

    /// Open comes after the stroke before it: the panel is not there until that
    /// has landed, and the file to open is asked about.
    fn asked_when_opening(holds: bool) -> bool {
        let opener: Opener = |layer| {
            let mut scene = over_the_body(layer)?;
            scene.set_slow_sculpt(10 * SLOW); // longer than it takes to pick a file
            Ok(Box::new(scene))
        };
        let (mut app, dir) = started_app_by("held_opens", opener);
        std::fs::write(dir.join("next.usda"), "#usda 1.0\n").unwrap();
        let before = all_text(&dir);
        open_menu(&mut app, Vec2::new(900.0, 200.0));
        app.command("studio.shape.select ElbowBulge_L").unwrap();
        app.viewport.close_menu();
        frame(&mut app);
        stroke(&mut app, true);
        if holds && app.held.is_empty() {
            over(&dir);
            return false;
        }
        if !holds {
            go_until(&mut app, "landed", |app| {
                app.session.history.undo_depth() == 1
            });
        }
        app.command("file.open").unwrap();
        go_until(&mut app, "listed", |app| {
            file_says(app, "listing=ready") && file_says(app, "row=next.usda:usd")
        });
        assert_eq!(app.session.history.undo_depth(), 1, "holds: {holds}");
        tap_file(&mut app, "row:next.usda");
        go_until(&mut app, "asked", |app| {
            let gone = file_says(app, "doc=next.usda");
            assert!(!gone, "holds: {holds}: it is lost");
            file_says(app, "question=unsaved")
        });
        tap_file(&mut app, "answer:0");
        go_until(&mut app, "opened", |app| file_says(app, "doc=next.usda"));
        let after = all_text(&dir);
        assert_ne!(after, before, "holds: {holds}: not saved");
        over(&dir);
        true
    }

    #[test]
    fn a_stroke_held_when_another_file_is_opened_is_asked_about() {
        for holds in [false, true] {
            let held = (0..20).any(|_| asked_when_opening(holds));
            assert!(held, "holds: {holds}: nothing was held");
        }
    }
}
