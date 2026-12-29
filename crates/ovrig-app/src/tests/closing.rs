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

/// The stage will not take them: Save does not close the app without them,
/// and says so.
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
        !app.closing() && !app.session.kept.is_empty()
    });
    stays(&mut app);
    assert_eq!(app.session.unwritten(), 1);
    asked(&mut app);
    assert!(words(&mut app).contains("1 stroke on"));
    tap_file(&mut app, "answer:0");
    go_until(&mut app, "refused again", |app| !app.closing());
    assert!(app.notice().is_some_and(|n| n.contains("Not saved")));
    asked(&mut app);
    tap_file(&mut app, "answer:1");
    closes(&mut app);
    over(&dir);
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
    go_until(&mut app, "stays", |app| !app.closing());
    stays(&mut app);
    assert_eq!(app.session.unwritten(), 1, "only the refused one is left");
    assert!(!unsaved(&mut app) && reach(&mut app) > 0.0);
    assert_ne!(all_text(&dir), before, "the two are not in the file");
    over(&dir);
}
