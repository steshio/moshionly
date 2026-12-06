//! Autosave and getting work back after a crash, driven the way a person
//! would, without a window. Every test has folders and a clock of its own:
//! none touches the real Documents, app folders or settings, and time only
//! moves when the test moves it.
//!
//! A crash is a window dropped without being closed: its lock is let go by
//! the system and its recovery copy stays, as after a real one.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

use egui::{Key, Modifiers, vec2};
use egui_kittest::{
    Harness,
    kittest::{NodeT as _, Queryable as _},
};
use moshionly_agent::{Origin, Session, SessionHandle};
use moshionly_app::{
    home::Desktop,
    settings::Settings,
    shell::{Shell, untitled_session},
    theme,
};
use moshionly_core::{Edit, io};
use moshionly_render::{AssetLoader, FontLibrary, Renderer};

/// A computer of the test's own: a Projects folder and a recovery folder in
/// a scratch folder, and a clock that only moves when told to.
#[derive(Clone)]
struct Desk {
    root: PathBuf,
    clock: Arc<Mutex<SystemTime>>,
    /// Whether there is a Projects folder: without one a new project stays
    /// unsaved.
    projects: bool,
}

impl Desk {
    fn new(name: &str) -> Self {
        let root = std::env::temp_dir().join(format!(
            "moshionly-app-autosave-test-{name}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        Self {
            root,
            clock: Arc::new(Mutex::new(SystemTime::now())),
            projects: true,
        }
    }

    /// Time passes.
    fn advance(&self, seconds: f64) {
        *self.clock.lock().unwrap() += Duration::from_secs_f64(seconds);
    }

    fn recovery(&self) -> PathBuf {
        self.root.join("recovery")
    }

    fn projects(&self) -> PathBuf {
        self.root.join("Documents/Moshionly")
    }

    /// A project file named `name`, with one scene, last changed a minute
    /// ago.
    fn project(&self, name: &str) -> PathBuf {
        let path = self.projects().join(format!("{name}.moshi"));
        let mut document = moshionly_app::shell::new_document();
        document.name = name.to_owned();
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        io::save(&document, &path).unwrap();
        touch(&path, SystemTime::now() - Duration::from_secs(60));
        path
    }

    /// The recovery copies on disk now.
    fn copies(&self) -> Vec<PathBuf> {
        let mut found: Vec<PathBuf> = std::fs::read_dir(self.recovery())
            .map(|entries| {
                entries
                    .flatten()
                    .map(|entry| entry.path())
                    .filter(|path| path.extension().is_some_and(|e| e == "moshi"))
                    .collect()
            })
            .unwrap_or_default();
        found.sort();
        found
    }

    /// Every file in the recovery folder: locks, copies and notes.
    fn recovery_files(&self) -> usize {
        std::fs::read_dir(self.recovery()).map_or(0, Iterator::count)
    }
}

impl Drop for Desk {
    fn drop(&mut self) {
        // Only the last copy, the one the test holds, cleans up.
        if Arc::strong_count(&self.clock) == 1 {
            let _ = std::fs::remove_dir_all(&self.root);
        }
    }
}

impl Desktop for Desk {
    fn projects_folder(&self) -> Option<PathBuf> {
        self.projects.then(|| self.projects())
    }

    fn cache_folder(&self) -> Option<PathBuf> {
        Some(self.root.join("cache"))
    }

    fn recovery_folder(&self) -> Option<PathBuf> {
        Some(self.recovery())
    }

    fn reveal(&self, _path: &Path) -> Result<(), String> {
        Err("no file manager in a test".to_owned())
    }

    fn trash(&self, _path: &Path) -> Result<(), String> {
        Err("no Trash in a test".to_owned())
    }

    fn now(&self) -> SystemTime {
        *self.clock.lock().unwrap()
    }
}

/// Makes `path` look last changed at `time`.
fn touch(path: &Path, time: SystemTime) {
    std::fs::File::options()
        .write(true)
        .open(path)
        .unwrap()
        .set_modified(time)
        .unwrap();
}

/// The window as the app starts it: on `project`, or on Home. A shell made
/// again on the same desk is a launch after the one before.
fn started(desk: &Desk, project: Option<&Path>) -> Harness<'static, Shell> {
    started_with(desk, Settings::default(), project)
}

fn started_with(
    desk: &Desk,
    settings: Settings,
    project: Option<&Path>,
) -> Harness<'static, Shell> {
    launched(desk, settings, project, None)
}

/// File dialogs that answer with `answer` and count how often they were
/// asked.
#[derive(Clone, Default)]
struct Chooser {
    asked: Arc<AtomicUsize>,
    answer: Arc<Mutex<Option<PathBuf>>>,
}

impl moshionly_app::dialogs::Dialogs for Chooser {
    fn open_project(&self) -> Option<PathBuf> {
        self.asked.fetch_add(1, Ordering::SeqCst);
        self.answer.lock().unwrap().clone()
    }

    fn save_project(&self, _suggested_name: &str) -> Option<PathBuf> {
        None
    }

    fn import_images(&self) -> Option<Vec<PathBuf>> {
        None
    }
}

fn launched(
    desk: &Desk,
    settings: Settings,
    project: Option<&Path>,
    dialogs: Option<Box<dyn moshionly_app::dialogs::Dialogs>>,
) -> Harness<'static, Shell> {
    let renderer = Renderer::new(FontLibrary::bundled(), AssetLoader::default());
    let mut shell = Shell::headless(settings, untitled_session(), renderer);
    if let Some(dialogs) = dialogs {
        shell.set_dialogs(dialogs);
    }
    shell.set_desktop(Box::new(desk.clone()));
    shell.start(project);
    let mut harness = Harness::builder()
        .with_size(vec2(1440.0, 900.0))
        .with_step_dt(1.0 / 60.0)
        .with_max_steps(10_000)
        .with_context_setup(theme::install)
        .build_ui_state(
            |ui, shell: &mut Shell| {
                shell.show(ui);
            },
            shell,
        );
    harness.run_steps(3);
    harness
}

/// Recolours the scene, as a person would change something.
fn change(harness: &mut Harness<'_, Shell>, colour: &str) {
    let shell = harness.state_mut();
    let scene = shell.editor().document().artboards()[0].clone();
    shell
        .editor_mut()
        .apply("Recolour", &[Edit::set(scene, "fill", colour)])
        .unwrap();
    harness.run_steps(2);
}

/// `seconds` pass and the window draws: a copy that has become due starts
/// being written. Waits for it to finish, as the window never does.
fn pass(desk: &Desk, harness: &mut Harness<'_, Shell>, seconds: f64) {
    desk.advance(seconds);
    harness.run_steps(2);
    assert!(
        harness
            .state_mut()
            .wait_for_autosave(Duration::from_secs(10)),
        "the copy was never written"
    );
    harness.run_steps(2);
}

fn read(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap()
}

fn key(harness: &mut Harness<'_, Shell>, modifiers: Modifiers, key: Key) {
    harness.key_press_modifiers(modifiers, key);
    harness.run_steps(3);
}

// Timing

#[test]
fn a_change_is_copied_after_a_quiet_moment_and_not_before() {
    let desk = Desk::new("quiet");
    let teaser = desk.project("Teaser");
    let mut harness = started(&desk, Some(&teaser));
    assert!(desk.copies().is_empty(), "nothing changed, nothing copied");

    change(&mut harness, "#336699");
    desk.advance(1.0);
    harness.run_steps(2);
    assert!(!harness.state().is_autosaving());
    assert!(desk.copies().is_empty(), "one second is not a quiet moment");

    pass(&desk, &mut harness, 1.5);
    let copies = desk.copies();
    assert_eq!(copies.len(), 1);
    assert!(read(&copies[0]).contains("336699"));
    assert!(harness.state().has_recovery_copy());
}

#[test]
fn work_that_never_pauses_is_copied_every_half_minute() {
    let desk = Desk::new("half-minute");
    let teaser = desk.project("Teaser");
    let mut harness = started(&desk, Some(&teaser));
    // A change every second: never two quiet ones in a row.
    let mut copied_at = None;
    for second in 1..=40 {
        desk.advance(1.0);
        change(&mut harness, &format!("#33{second:02}99"));
        if harness.state().is_autosaving() {
            copied_at = Some(second);
            break;
        }
    }
    let at = copied_at.expect("work without a pause was never copied");
    assert!((30..=32).contains(&at), "copied after {at} seconds");
}

#[test]
fn nothing_is_copied_in_the_middle_of_a_drag_and_it_is_as_soon_as_the_drag_ends() {
    let desk = Desk::new("gesture");
    let teaser = desk.project("Teaser");
    let mut harness = started(&desk, Some(&teaser));
    let session = harness.state().editor().session().clone();
    let scene = harness.state().editor().document().artboards()[0].clone();

    // A drag is open, and the document is half way through it.
    session.write(|s| s.begin_gesture(Origin::User, "Drag"));
    session
        .apply(Origin::User, "Drag", &[Edit::set(scene, "fill", "#112233")])
        .unwrap();
    harness.run_steps(2);
    desk.advance(120.0);
    harness.run_steps(4);
    assert!(!harness.state().is_autosaving());
    assert!(desk.copies().is_empty(), "never half a drag");

    session.write(|s| s.commit_gesture());
    pass(&desk, &mut harness, 0.0);
    let copies = desk.copies();
    assert_eq!(copies.len(), 1, "right after the drag");
    assert!(read(&copies[0]).contains("112233"));
}

// What autosave writes, and what it leaves alone

#[test]
fn the_project_file_is_only_ever_written_by_save_and_save_clears_the_copy() {
    let desk = Desk::new("save");
    let teaser = desk.project("Teaser");
    let before = std::fs::read(&teaser).unwrap();
    let mut harness = started(&desk, Some(&teaser));
    change(&mut harness, "#336699");
    pass(&desk, &mut harness, 3.0);
    assert_eq!(desk.copies().len(), 1);
    assert_eq!(std::fs::read(&teaser).unwrap(), before, "never the file");

    // The file still lacks the change, and the window still says so.
    assert!(harness.state().editor().has_unsaved_changes());
    assert!(harness.state().window_title().contains("(edited)"));

    key(&mut harness, Modifiers::COMMAND, Key::S);
    assert!(read(&teaser).contains("336699"), "Save writes the file");
    assert!(!harness.state().editor().has_unsaved_changes());
    assert!(desk.copies().is_empty(), "and the copy is not needed");
    assert!(!harness.state().has_recovery_copy());
}

#[test]
fn undo_goes_on_working_after_a_copy_was_written() {
    let desk = Desk::new("undo");
    let teaser = desk.project("Teaser");
    let mut harness = started(&desk, Some(&teaser));
    change(&mut harness, "#336699");
    change(&mut harness, "#990033");
    pass(&desk, &mut harness, 3.0);
    assert_eq!(desk.copies().len(), 1);

    assert_eq!(
        harness.state().editor().undo_label().as_deref(),
        Some("Undo Recolour")
    );
    harness.state_mut().editor_mut().undo().unwrap();
    harness.run_steps(2);
    assert!(harness.state().editor().undo_label().is_some(), "two steps");
    assert!(harness.state().editor().redo_label().is_some());
    // The undone state is the next copy.
    pass(&desk, &mut harness, 3.0);
    let copy = read(&desk.copies()[0]);
    assert!(copy.contains("336699") && !copy.contains("990033"));
}

#[test]
fn an_agent_editing_from_another_thread_is_copied_too() {
    let desk = Desk::new("agent");
    let teaser = desk.project("Teaser");
    let mut harness = started(&desk, Some(&teaser));
    let session = harness.state().editor().session().clone();
    let scene = harness.state().editor().document().artboards()[0].clone();

    // The way an MCP request reaches the document: on a thread of its own.
    std::thread::spawn(move || {
        session
            .apply(
                Origin::Agent,
                "Agent edit",
                &[Edit::set(scene, "fill", "#AA5500")],
            )
            .unwrap();
    })
    .join()
    .unwrap();
    harness.run_steps(2);
    pass(&desk, &mut harness, 3.0);
    let copies = desk.copies();
    assert_eq!(copies.len(), 1);
    assert!(read(&copies[0]).contains("AA5500"));
}

#[test]
fn an_agent_editing_while_the_window_is_hidden_is_copied_without_a_frame_being_drawn() {
    let desk = Desk::new("hidden");
    let teaser = desk.project("Teaser");
    // No harness and no `show`: the window is minimized, and only the app's
    // `logic` runs, which calls `keep_autosaving`.
    let renderer = Renderer::new(FontLibrary::bundled(), AssetLoader::default());
    let mut shell = Shell::headless(Settings::default(), untitled_session(), renderer);
    shell.set_desktop(Box::new(desk.clone()));
    shell.start(Some(&teaser));
    let ctx = egui::Context::default();
    shell.keep_autosaving(&ctx);

    let session = shell.editor().session().clone();
    let scene = shell.editor().document().artboards()[0].clone();
    std::thread::spawn(move || {
        session
            .apply(
                Origin::Agent,
                "Agent edit",
                &[Edit::set(scene, "fill", "#AA5500")],
            )
            .unwrap();
    })
    .join()
    .unwrap();

    // Not yet a quiet moment: nothing is written.
    desk.advance(1.0);
    shell.keep_autosaving(&ctx);
    assert!(!shell.is_autosaving());
    desk.advance(3.0);
    // The timer's wake-up and the thread's report each run `logic` again.
    let started = std::time::Instant::now();
    while !shell.has_recovery_copy() {
        shell.keep_autosaving(&ctx);
        assert!(
            started.elapsed() < Duration::from_secs(10),
            "never copied while hidden"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(!shell.is_autosaving(), "the report was taken too");
    let copies = desk.copies();
    assert_eq!(copies.len(), 1);
    assert!(read(&copies[0]).contains("AA5500"));
    shell.prepare_to_quit();
}

#[test]
fn a_design_sent_from_figma_is_copied_too() {
    let desk = Desk::new("figma");
    let teaser = desk.project("Teaser");
    let mut harness = started(&desk, Some(&teaser));
    let envelope = include_str!("fixtures/figma-hero.json");
    let pending = moshionly_agent::import::read_envelope(envelope.as_bytes()).unwrap();
    assert!(harness.state_mut().import_design(&pending));
    harness.run_steps(2);
    pass(&desk, &mut harness, 3.0);
    let copies = desk.copies();
    assert_eq!(copies.len(), 1);
    assert!(
        read(&copies[0]).contains("figma:"),
        "the imported layers are in the copy"
    );
}

#[test]
fn a_copy_that_cannot_be_written_is_reported_once_and_tried_again() {
    let desk = Desk::new("failing");
    let teaser = desk.project("Teaser");
    let mut harness = started(&desk, Some(&teaser));
    // The folder disappears under the running app.
    std::fs::remove_dir_all(desk.recovery()).unwrap();
    change(&mut harness, "#336699");
    pass(&desk, &mut harness, 3.0);
    assert!(desk.copies().is_empty());
    assert!(
        harness
            .query_by_label_contains("Autosave couldn’t keep a copy")
            .is_some(),
        "the person is told"
    );
    assert!(harness.state().editor().has_unsaved_changes());

    // Not at once again and again, but after a while, and quietly.
    desk.advance(3.0);
    harness.run_steps(2);
    assert!(!harness.state().is_autosaving(), "not before the wait");
    std::fs::create_dir_all(desk.recovery()).unwrap();
    pass(&desk, &mut harness, 12.0);
    assert_eq!(desk.copies().len(), 1, "and then it works");
}

/// How many messages about a copy that could not be kept are showing.
fn copy_trouble_messages(harness: &Harness<'_, Shell>) -> usize {
    harness
        .query_all_by_label_contains("Autosave couldn’t keep a copy")
        .count()
}

#[test]
fn a_copy_that_keeps_failing_is_reported_once_not_every_time() {
    let desk = Desk::new("failing-twice");
    let teaser = desk.project("Teaser");
    let mut harness = started(&desk, Some(&teaser));
    std::fs::remove_dir_all(desk.recovery()).unwrap();
    change(&mut harness, "#336699");
    pass(&desk, &mut harness, 3.0);
    assert_eq!(copy_trouble_messages(&harness), 1, "told the first time");

    // Tried again after the wait, and it fails again: no second message.
    pass(&desk, &mut harness, 12.0);
    pass(&desk, &mut harness, 12.0);
    assert!(desk.copies().is_empty());
    assert!(harness.state().editor().has_unsaved_changes());
    assert_eq!(copy_trouble_messages(&harness), 1, "and not again");
}

#[test]
fn a_copy_that_fails_again_after_the_work_was_saved_is_reported_again() {
    let desk = Desk::new("failing-after-save");
    let teaser = desk.project("Teaser");
    let mut harness = started(&desk, Some(&teaser));
    std::fs::remove_dir_all(desk.recovery()).unwrap();
    change(&mut harness, "#336699");
    pass(&desk, &mut harness, 3.0);
    assert_eq!(copy_trouble_messages(&harness), 1);

    // Saved: nothing is unsaved, the trouble does not matter any more.
    key(&mut harness, Modifiers::COMMAND, Key::S);
    assert!(!harness.state().editor().has_unsaved_changes());
    // New work, and the folder is still not there: that is news again.
    change(&mut harness, "#990033");
    pass(&desk, &mut harness, 3.0);
    assert_eq!(copy_trouble_messages(&harness), 2, "told again");
}

#[test]
fn the_unsaved_dot_says_a_copy_is_kept_once_there_is_one() {
    let desk = Desk::new("dot");
    let teaser = desk.project("Teaser");
    let mut harness = started(&desk, Some(&teaser));
    change(&mut harness, "#336699");
    // Just right of the project's name, where the dot is.
    let name = harness.get_by_label_contains("Main menu:").rect();
    let dot = egui::pos2(name.right() + 9.0, name.center().y);
    let rest_on_dot = |harness: &mut Harness<'_, Shell>| {
        harness.hover_at(dot);
        for _ in 0..90 {
            harness.step();
        }
    };
    rest_on_dot(&mut harness);
    assert!(harness.query_by_label("Unsaved changes").is_some());
    assert!(harness.query_by_label_contains("Autosave keeps").is_none());

    harness.hover_at(egui::pos2(700.0, 500.0));
    harness.run_steps(3);
    pass(&desk, &mut harness, 3.0);
    rest_on_dot(&mut harness);
    assert!(
        harness
            .query_by_label_contains("Autosave keeps a copy safe")
            .is_some()
    );
}

// Turning it off

#[test]
fn autosave_is_off_from_the_file_menu_and_back_on_from_the_palette() {
    let desk = Desk::new("switch");
    let teaser = desk.project("Teaser");
    let mut harness = started(&desk, Some(&teaser));
    assert!(harness.state().autosave_on());
    change(&mut harness, "#336699");
    pass(&desk, &mut harness, 3.0);
    assert_eq!(desk.copies().len(), 1);

    harness.get_by_label("Main menu: Teaser").click();
    harness.run_steps(3);
    harness.get_by_label("Turn autosave off").click();
    harness.run_steps(3);
    assert!(!harness.state().autosave_on());
    assert!(harness.state_mut().take_settings_changed(), "remembered");
    assert!(!harness.state().settings().autosave);
    assert!(desk.copies().is_empty(), "the copy goes with it");

    // Changes while it is off are not copied.
    change(&mut harness, "#990033");
    desk.advance(60.0);
    harness.run_steps(4);
    assert!(!harness.state().is_autosaving());
    assert!(desk.copies().is_empty());

    // The command palette finds it by name, and says what it will do.
    harness.state_mut().palette_mut().open();
    harness.run_steps(3);
    harness
        .get_by_label("Search commands")
        .type_text("autosave");
    harness.run_steps(3);
    assert!(
        harness
            .query_by_label_contains("Turn autosave on")
            .is_some()
    );
    harness.key_press(Key::Enter);
    harness.run_steps(3);
    assert!(harness.state().autosave_on());
    // And what changed meanwhile is copied once it is on.
    pass(&desk, &mut harness, 3.0);
    assert!(read(&desk.copies()[0]).contains("990033"));
}

#[test]
fn a_launch_with_autosave_off_still_offers_what_a_crash_left() {
    let desk = Desk::new("off-offers");
    let teaser = desk.project("Teaser");
    let mut harness = started(&desk, Some(&teaser));
    change(&mut harness, "#336699");
    pass(&desk, &mut harness, 3.0);
    drop(harness);

    let off = Settings {
        autosave: false,
        ..Settings::default()
    };
    let harness = started_with(&desk, off, None);
    assert_eq!(harness.state().recovery_offers(), 1);
    assert!(harness.query_by_label("Recover").is_some());
}

// Getting work back

#[test]
fn after_a_crash_recover_puts_the_work_back_unsaved_and_leaves_the_file_alone() {
    let desk = Desk::new("recover");
    let teaser = desk.project("Teaser");
    let mut harness = started(&desk, Some(&teaser));
    change(&mut harness, "#336699");
    pass(&desk, &mut harness, 3.0);
    drop(harness); // the app crashes
    let before = std::fs::read(&teaser).unwrap();

    let mut harness = started(&desk, None);
    assert_eq!(harness.state().recovery_offers(), 1);
    assert!(
        harness
            .query_by_label_contains("Moshionly closed unexpectedly")
            .is_some()
    );
    assert!(harness.query_by_label_contains("“Teaser”").is_some());
    assert!(harness.query_by_label("Discard").is_some());
    harness.get_by_label("Recover").click();
    harness.run_steps(3);

    let shell = harness.state();
    assert_eq!(shell.recovery_offers(), 0);
    assert!(!shell.is_home_showing(), "the project is open");
    assert_eq!(shell.editor().session().path(), Some(teaser.clone()));
    assert!(shell.editor().has_unsaved_changes());
    assert!(shell.window_title().contains("(edited)"));
    let scene = shell.editor().document().artboards()[0].clone();
    let fill = shell.editor().document().get(&scene).unwrap().to_value();
    assert!(fill.to_string().contains("336699"), "{fill}");
    assert_eq!(std::fs::read(&teaser).unwrap(), before, "not yet saved");

    // Save keeps it, and then nothing is left to offer.
    key(&mut harness, Modifiers::COMMAND, Key::S);
    assert!(read(&teaser).contains("336699"));
    // The copy of the recovered work may still be being written: let it
    // finish and be cleared away, as the next frame would.
    assert!(
        harness
            .state_mut()
            .wait_for_autosave(Duration::from_secs(10))
    );
    harness.run_steps(2);
    drop(harness);
    let harness = started(&desk, None);
    assert_eq!(harness.state().recovery_offers(), 0);
}

#[test]
fn recovering_with_autosave_off_keeps_the_old_copy_until_the_work_is_saved() {
    let desk = Desk::new("recover-off");
    let teaser = desk.project("Teaser");
    let mut harness = started(&desk, Some(&teaser));
    change(&mut harness, "#336699");
    pass(&desk, &mut harness, 3.0);
    drop(harness);

    // The next launch has autosave off, and the person recovers the work.
    let off = Settings {
        autosave: false,
        ..Settings::default()
    };
    let mut harness = started_with(&desk, off.clone(), None);
    harness.get_by_label("Recover").click();
    harness.run_steps(5);
    assert!(harness.state().editor().has_unsaved_changes());
    desk.advance(60.0);
    harness.run_steps(4);
    assert_eq!(desk.copies().len(), 1, "the only copy of the work stays");
    drop(harness); // a second crash

    let mut harness = started_with(&desk, off.clone(), None);
    assert_eq!(harness.state().recovery_offers(), 1, "still there to ask");
    harness.get_by_label("Recover").click();
    harness.run_steps(5);
    // Saved: now the old copy is of no use.
    key(&mut harness, Modifiers::COMMAND, Key::S);
    assert!(read(&teaser).contains("336699"));
    assert!(desk.copies().is_empty());
    drop(harness);
    let harness = started_with(&desk, off, None);
    assert_eq!(harness.state().recovery_offers(), 0);
}

#[test]
fn quitting_without_the_question_after_recovering_with_autosave_off_keeps_the_old_copy() {
    let desk = Desk::new("recover-off-quit");
    let teaser = desk.project("Teaser");
    let mut harness = started(&desk, Some(&teaser));
    change(&mut harness, "#336699");
    pass(&desk, &mut harness, 3.0);
    drop(harness);

    let off = Settings {
        autosave: false,
        ..Settings::default()
    };
    let mut harness = started_with(&desk, off.clone(), None);
    harness.get_by_label("Recover").click();
    harness.run_steps(5);
    // The system's own Quit asks nothing, and nothing else holds the work.
    harness.state_mut().prepare_to_quit();
    drop(harness);

    let harness = started_with(&desk, off, None);
    assert_eq!(harness.state().recovery_offers(), 1);
}

#[test]
fn discard_throws_the_work_away_for_good() {
    let desk = Desk::new("discard");
    let teaser = desk.project("Teaser");
    let mut harness = started(&desk, Some(&teaser));
    change(&mut harness, "#336699");
    pass(&desk, &mut harness, 3.0);
    drop(harness);
    let before = std::fs::read(&teaser).unwrap();

    let mut harness = started(&desk, None);
    harness.get_by_label("Discard").click();
    harness.run_steps(3);
    assert_eq!(harness.state().recovery_offers(), 0);
    assert!(harness.query_by_label("Recover").is_none());
    assert!(harness.state().is_home_showing(), "nothing was opened");
    assert_eq!(std::fs::read(&teaser).unwrap(), before);
    assert_eq!(desk.copies().len(), 0);
    drop(harness);
    let harness = started(&desk, None);
    assert_eq!(harness.state().recovery_offers(), 0, "asked once");
}

/// A click at `at`, on whatever is there.
fn click_at(harness: &mut Harness<'_, Shell>, at: egui::Pos2) {
    harness.hover_at(at);
    harness.step();
    for pressed in [true, false] {
        harness.event(egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        });
        harness.step();
    }
    harness.run_steps(3);
}

/// A desk where an earlier run crashed with unsaved work on `Teaser`.
fn crashed_on_teaser(name: &str) -> (Desk, PathBuf) {
    let desk = Desk::new(name);
    let teaser = desk.project("Teaser");
    let mut harness = started(&desk, Some(&teaser));
    change(&mut harness, "#336699");
    pass(&desk, &mut harness, 3.0);
    drop(harness);
    (desk, teaser)
}

#[test]
fn closing_the_question_decides_nothing_and_it_is_asked_again_at_the_next_launch() {
    let (desk, _teaser) = crashed_on_teaser("later");

    // Escape and the close button are the same: not now.
    let mut harness = started(&desk, None);
    assert!(harness.query_by_label("Recover").is_some());
    harness.key_press(Key::Escape);
    harness.run_steps(3);
    assert!(harness.query_by_label("Recover").is_none(), "put off");
    assert!(
        harness
            .query_by_label_contains("open a project, then choose File, Recover unsaved changes")
            .is_some(),
        "Home has no File menu: the person is told to open a project first"
    );
    assert_eq!(harness.state().recovery_offers(), 1, "and kept");
    assert_eq!(desk.copies().len(), 1, "nothing was thrown away");
    drop(harness);

    let mut harness = started(&desk, None);
    assert_eq!(harness.state().recovery_offers(), 1, "asked again");
    harness.get_by_label("Close").click();
    harness.run_steps(3);
    assert!(harness.query_by_label("Recover").is_none());
    assert_eq!(harness.state().recovery_offers(), 1);
    assert_eq!(desk.copies().len(), 1);
}

#[test]
fn an_older_copy_of_the_same_project_is_asked_about_too_not_dropped() {
    // One crash left work on Teaser; the next launch put the question off,
    // opened Teaser from its file, worked on it, and crashed too.
    let (desk, teaser) = crashed_on_teaser("two-copies");
    desk.advance(60.0);
    let mut harness = started(&desk, None);
    harness.key_press(Key::Escape);
    harness.run_steps(3);
    harness.state_mut().open_path(&teaser);
    change(&mut harness, "#990033");
    pass(&desk, &mut harness, 3.0);
    assert_eq!(desk.copies().len(), 2, "both are on disk");
    drop(harness);

    let mut harness = started(&desk, None);
    assert_eq!(harness.state().recovery_offers(), 2, "both are offered");
    assert_eq!(desk.copies().len(), 2, "and none was removed unasked");
    assert!(
        harness.query_by_label_contains("earlier copy").is_none(),
        "the newest first"
    );
    harness.get_by_label("Discard").click();
    harness.run_steps(3);
    assert!(
        harness.query_by_label_contains("earlier copy").is_some(),
        "then the older one, and it says what it is"
    );
    harness.get_by_label("Recover").click();
    harness.run_steps(3);
    let scene = harness.state().editor().document().artboards()[0].clone();
    let fill = harness.state().editor().document().get(&scene).unwrap();
    assert!(fill.to_value().to_string().contains("336699"));
    assert_eq!(harness.state().recovery_offers(), 0);
}

#[test]
fn a_click_beside_the_question_is_not_an_answer_and_does_not_close_it() {
    let (desk, _teaser) = crashed_on_teaser("stray-click");
    let mut harness = started(&desk, None);
    assert!(harness.query_by_label("Recover").is_some());

    // Beside the question: on the dimmed window around it.
    for spot in [egui::pos2(40.0, 40.0), egui::pos2(1400.0, 860.0)] {
        click_at(&mut harness, spot);
        assert!(
            harness.query_by_label("Recover").is_some(),
            "still asking after a click at {spot:?}"
        );
        assert_eq!(harness.state().recovery_offers(), 1);
    }
    assert!(
        harness.state().is_home_showing(),
        "and nothing behind it was hit"
    );
    assert_eq!(desk.copies().len(), 1, "nothing was thrown away");
}

#[test]
fn after_closing_the_question_file_recover_unsaved_changes_asks_again() {
    let (desk, _teaser) = crashed_on_teaser("way-back");
    let launch = desk.project("Launch");
    let mut harness = started(&desk, Some(&launch));
    assert!(harness.query_by_label("Recover").is_some());
    harness.key_press(Key::Escape);
    harness.run_steps(3);
    assert!(harness.query_by_label("Recover").is_none());
    assert!(
        harness
            .query_by_label_contains("To be asked again, choose File, Recover unsaved changes")
            .is_some(),
        "the person is told the way back"
    );

    harness.get_by_label("Main menu: Launch").click();
    harness.run_steps(3);
    harness.get_by_label("Recover unsaved changes…").click();
    harness.run_steps(3);
    assert!(harness.query_by_label("Recover").is_some(), "asked again");
    assert!(harness.query_by_label_contains("“Teaser”").is_some());
    harness.get_by_label("Recover").click();
    harness.run_steps(3);
    assert_eq!(harness.state().recovery_offers(), 0);
    assert!(harness.state().editor().has_unsaved_changes());
}

#[test]
fn the_file_menu_has_nothing_to_recover_when_nothing_waits() {
    let desk = Desk::new("nothing-waits");
    let teaser = desk.project("Teaser");
    let mut harness = started(&desk, Some(&teaser));
    harness.get_by_label("Main menu: Teaser").click();
    harness.run_steps(3);
    let item = harness.get_by_label("Recover unsaved changes…");
    assert!(item.accesskit_node().is_disabled());
}

#[test]
fn saving_the_project_a_closed_question_is_about_asks_again_first() {
    let (desk, teaser) = crashed_on_teaser("save-asks");
    let launch = desk.project("Launch");
    let mut harness = started(&desk, None);
    harness.key_press(Key::Escape);
    harness.run_steps(3);
    assert!(harness.query_by_label("Recover").is_none());

    // Another project saved: the work on Teaser is not in the way.
    harness.state_mut().open_path(&launch);
    change(&mut harness, "#990033");
    key(&mut harness, Modifiers::COMMAND, Key::S);
    assert!(read(&launch).contains("990033"));
    assert!(harness.query_by_label("Recover").is_none(), "not asked");
    assert_eq!(harness.state().recovery_offers(), 1);

    // Teaser itself saved: its copy would be older than the file, and gone
    // at the next launch without anyone having decided. Asked now.
    harness.state_mut().open_path(&teaser);
    change(&mut harness, "#112233");
    assert!(
        harness.query_by_label("Recover").is_none(),
        "unsaved work first"
    );
    key(&mut harness, Modifiers::COMMAND, Key::S);
    assert!(read(&teaser).contains("112233"));
    assert!(harness.query_by_label("Recover").is_some(), "asked first");
    assert!(harness.query_by_label_contains("“Teaser”").is_some());
    assert_eq!(harness.state().recovery_offers(), 1);
}

#[test]
fn recovered_work_is_copied_again_at_once_so_a_second_crash_loses_nothing() {
    let desk = Desk::new("twice");
    let teaser = desk.project("Teaser");
    let mut harness = started(&desk, Some(&teaser));
    change(&mut harness, "#336699");
    pass(&desk, &mut harness, 3.0);
    drop(harness);

    let mut harness = started(&desk, None);
    harness.get_by_label("Recover").click();
    harness.run_steps(3);
    // No time has passed, and the next crash comes at once.
    assert!(
        harness
            .state_mut()
            .wait_for_autosave(Duration::from_secs(10))
    );
    harness.run_steps(2);
    assert!(
        harness.state().has_recovery_copy(),
        "copied without waiting"
    );
    drop(harness);

    let harness = started(&desk, None);
    assert_eq!(harness.state().recovery_offers(), 1, "still there to ask");
    assert!(read(&desk.copies()[0]).contains("336699"));
}

#[test]
fn work_on_a_project_that_never_had_a_file_comes_back_as_an_unsaved_project() {
    let mut desk = Desk::new("untitled");
    desk.projects = false;
    let mut harness = started(&desk, None);
    harness
        .state_mut()
        .request(moshionly_app::shell::FileAction::New);
    harness.run_steps(3);
    assert_eq!(harness.state().editor().session().path(), None);
    change(&mut harness, "#336699");
    pass(&desk, &mut harness, 3.0);
    drop(harness);

    let mut harness = started(&desk, None);
    assert_eq!(harness.state().recovery_offers(), 1);
    assert!(harness.query_by_label_contains("“Untitled”").is_some());
    harness.get_by_label("Recover").click();
    harness.run_steps(3);
    assert_eq!(harness.state().editor().session().path(), None);
    assert!(harness.state().editor().has_unsaved_changes());
}

#[test]
fn work_on_a_project_whose_file_was_removed_still_comes_back() {
    let desk = Desk::new("removed");
    let teaser = desk.project("Teaser");
    let mut harness = started(&desk, Some(&teaser));
    change(&mut harness, "#336699");
    pass(&desk, &mut harness, 3.0);
    drop(harness);
    std::fs::remove_file(&teaser).unwrap();

    let mut harness = started(&desk, None);
    harness.get_by_label("Recover").click();
    harness.run_steps(3);
    assert_eq!(harness.state().editor().session().path(), None);
    assert!(harness.state().editor().has_unsaved_changes());
    assert!(!teaser.exists(), "the file is not made behind the back");
}

#[test]
fn a_copy_older_than_its_project_file_is_not_offered() {
    let desk = Desk::new("older");
    let teaser = desk.project("Teaser");
    let mut harness = started(&desk, Some(&teaser));
    change(&mut harness, "#336699");
    pass(&desk, &mut harness, 3.0);
    drop(harness);
    // Another program saved the file after the copy was written.
    touch(&teaser, SystemTime::now() + Duration::from_secs(120));

    let harness = started(&desk, None);
    assert_eq!(harness.state().recovery_offers(), 0);
    assert_eq!(desk.copies().len(), 0, "and the copy is cleared away");
}

#[test]
fn work_of_a_window_that_is_still_open_is_not_offered_to_another() {
    let desk = Desk::new("two-windows");
    let teaser = desk.project("Teaser");
    let mut first = started(&desk, Some(&teaser));
    change(&mut first, "#336699");
    pass(&desk, &mut first, 3.0);

    let second = started(&desk, None);
    assert_eq!(second.state().recovery_offers(), 0);
    assert_eq!(desk.copies().len(), 1, "and the first one's copy is kept");
}

#[test]
fn a_second_copy_waits_until_the_first_recovered_work_is_dealt_with() {
    let desk = Desk::new("queue");
    let teaser = desk.project("Teaser");
    let launch = desk.project("Launch");
    // Two crashes, each with different work.
    let mut harness = started(&desk, Some(&teaser));
    change(&mut harness, "#336699");
    pass(&desk, &mut harness, 3.0);
    drop(harness);
    desk.advance(60.0);
    let mut harness = started(&desk, None);
    assert_eq!(harness.state().recovery_offers(), 1, "asked, not answered");
    harness.state_mut().open_path(&launch);
    change(&mut harness, "#990033");
    pass(&desk, &mut harness, 3.0);
    drop(harness);

    let mut harness = started(&desk, None);
    assert_eq!(harness.state().recovery_offers(), 2);
    assert!(
        harness.query_by_label_contains("“Launch”").is_some(),
        "newest"
    );
    assert!(harness.query_by_label_contains("1 more project").is_some());
    harness.get_by_label("Recover").click();
    harness.run_steps(3);
    // Launch is in the window, unsaved: the other must not take its place.
    assert_eq!(harness.state().recovery_offers(), 1);
    assert!(harness.query_by_label("Recover").is_none(), "not asked yet");
    key(&mut harness, Modifiers::COMMAND, Key::S);
    harness.run_steps(3);
    assert!(harness.query_by_label_contains("“Teaser”").is_some(), "now");
    harness.get_by_label("Discard").click();
    harness.run_steps(3);
    assert_eq!(harness.state().recovery_offers(), 0);
    assert!(read(&launch).contains("990033"));
}

#[test]
fn the_question_says_how_many_more_projects_wait_in_the_right_plural() {
    let desk = Desk::new("plural");
    // Three launches, each ending in a crash with work on another project,
    // the earlier ones left unanswered.
    for name in ["Teaser", "Launch", "Logo"] {
        let project = desk.project(name);
        let mut harness = started(&desk, None);
        harness.state_mut().open_path(&project);
        change(&mut harness, "#336699");
        pass(&desk, &mut harness, 3.0);
        drop(harness);
        desk.advance(60.0);
    }

    let mut harness = started(&desk, None);
    assert_eq!(harness.state().recovery_offers(), 3);
    assert!(
        harness
            .query_by_label_contains("2 more projects to ask about")
            .is_some(),
        "two wait behind this one"
    );
    harness.get_by_label("Discard").click();
    harness.run_steps(3);
    assert!(
        harness
            .query_by_label_contains("1 more project to ask about")
            .is_some(),
        "one waits behind this one"
    );
    harness.get_by_label("Discard").click();
    harness.run_steps(3);
    assert!(harness.query_by_label_contains("more project").is_none());
}

#[test]
fn a_copy_that_cannot_be_read_says_so_and_is_cleared_away() {
    let (desk, teaser) = crashed_on_teaser("unreadable");
    let before = std::fs::read(&teaser).unwrap();
    // The copy was damaged after it was written.
    std::fs::write(&desk.copies()[0], "this is not a project").unwrap();

    let mut harness = started(&desk, None);
    assert_eq!(harness.state().recovery_offers(), 1);
    harness.get_by_label("Recover").click();
    harness.run_steps(3);
    assert!(
        harness
            .query_by_label_contains("Couldn’t recover the unsaved changes to “Teaser”")
            .is_some(),
        "the person is told"
    );
    assert_eq!(harness.state().recovery_offers(), 0, "not asked again");
    assert!(harness.state().is_home_showing(), "nothing was opened");
    assert!(
        desk.copies().is_empty(),
        "the unusable copy is cleared away"
    );
    assert_eq!(std::fs::read(&teaser).unwrap(), before);
}

#[test]
fn new_and_open_wait_while_the_question_is_up_on_home() {
    let (desk, _teaser) = crashed_on_teaser("home-keys");
    let launch = desk.project("Launch");
    let chooser = Chooser::default();
    *chooser.answer.lock().unwrap() = Some(launch.clone());
    let mut harness = launched(
        &desk,
        Settings::default(),
        None,
        Some(Box::new(chooser.clone())),
    );
    assert!(harness.state().is_home_showing());
    assert!(harness.query_by_label("Recover").is_some());

    key(&mut harness, Modifiers::COMMAND, Key::N);
    key(&mut harness, Modifiers::COMMAND, Key::O);
    assert_eq!(chooser.asked.load(Ordering::SeqCst), 0, "no file chooser");
    assert!(
        !desk.projects().join("Untitled.moshi").exists(),
        "no new project behind the question"
    );
    assert!(harness.state().is_home_showing());
    assert!(harness.query_by_label("Recover").is_some(), "still asking");
    assert_eq!(harness.state().recovery_offers(), 1);

    // Answered, the same keys work.
    harness.get_by_label("Discard").click();
    harness.run_steps(3);
    key(&mut harness, Modifiers::COMMAND, Key::O);
    assert_eq!(chooser.asked.load(Ordering::SeqCst), 1);
    assert_eq!(harness.state().editor().session().path(), Some(launch));
    key(&mut harness, Modifiers::COMMAND, Key::N);
    assert!(desk.projects().join("Untitled.moshi").exists());
}

#[test]
fn renaming_a_project_and_crashing_at_once_brings_the_work_back_as_an_unsaved_project() {
    let desk = Desk::new("rename-crash");
    let teaser = desk.project("Teaser");
    let mut harness = started(&desk, Some(&teaser));
    change(&mut harness, "#336699");
    pass(&desk, &mut harness, 3.0);
    // The file is renamed, and the app crashes before the next copy, which
    // would know the new name.
    harness
        .state_mut()
        .rename_open_project("Teaser Final")
        .unwrap();
    let renamed = desk.projects().join("Teaser Final.moshi");
    assert!(renamed.exists() && !teaser.exists());
    drop(harness);

    let mut harness = started(&desk, None);
    assert_eq!(harness.state().recovery_offers(), 1, "the work is not lost");
    harness.get_by_label("Recover").click();
    harness.run_steps(3);
    assert!(harness.state().editor().has_unsaved_changes());
    assert_eq!(
        harness.state().editor().session().path(),
        None,
        "the old file is gone, so Save will ask where"
    );
    let scene = harness.state().editor().document().artboards()[0].clone();
    let fill = harness.state().editor().document().get(&scene).unwrap();
    assert!(fill.to_value().to_string().contains("336699"));
}

#[test]
fn renaming_a_project_and_waiting_for_the_next_copy_brings_the_work_back_at_the_new_file() {
    let desk = Desk::new("rename-wait");
    let teaser = desk.project("Teaser");
    let mut harness = started(&desk, Some(&teaser));
    change(&mut harness, "#336699");
    harness
        .state_mut()
        .rename_open_project("Teaser Final")
        .unwrap();
    // The rename is a change too: the copy that follows has the new name.
    harness.run_steps(2);
    pass(&desk, &mut harness, 3.0);
    let renamed = desk.projects().join("Teaser Final.moshi");
    drop(harness);

    let mut harness = started(&desk, None);
    assert!(harness.query_by_label_contains("“Teaser Final”").is_some());
    harness.get_by_label("Recover").click();
    harness.run_steps(3);
    assert_eq!(harness.state().editor().session().path(), Some(renamed));
    assert!(harness.state().editor().has_unsaved_changes());
}

// Closing

#[test]
fn closing_the_window_on_purpose_leaves_nothing_to_offer() {
    let desk = Desk::new("close");
    let teaser = desk.project("Teaser");
    let mut harness = started(&desk, Some(&teaser));
    change(&mut harness, "#336699");
    pass(&desk, &mut harness, 3.0);
    assert!(desk.recovery_files() > 0);

    // The question about unsaved changes, answered "Don't save".
    assert!(!harness.state_mut().may_close());
    harness.run_steps(3);
    harness.get_by_label("Don't save").click();
    harness.run_steps(3);
    assert!(harness.state().is_closing());
    harness.state_mut().prepare_to_quit();
    assert_eq!(desk.recovery_files(), 0, "not even a lock file");
    drop(harness);
    let harness = started(&desk, None);
    assert_eq!(harness.state().recovery_offers(), 0);
}

#[test]
fn closing_after_save_leaves_nothing_to_offer() {
    let desk = Desk::new("close-saved");
    let teaser = desk.project("Teaser");
    let mut harness = started(&desk, Some(&teaser));
    change(&mut harness, "#336699");
    pass(&desk, &mut harness, 3.0);
    key(&mut harness, Modifiers::COMMAND, Key::S);
    assert!(harness.state_mut().may_close());
    harness.state_mut().prepare_to_quit();
    assert_eq!(desk.recovery_files(), 0);
}

#[test]
fn quitting_without_the_question_keeps_the_unsaved_work_for_the_next_launch() {
    let desk = Desk::new("quit");
    let teaser = desk.project("Teaser");
    let mut harness = started(&desk, Some(&teaser));
    // Changed a moment ago: no copy is due yet when the app is quit from
    // the system's own menu, which asks nothing.
    change(&mut harness, "#336699");
    assert!(desk.copies().is_empty());
    harness.state_mut().prepare_to_quit();
    assert_eq!(desk.copies().len(), 1, "written on the way out");
    drop(harness);

    let harness = started(&desk, None);
    assert_eq!(harness.state().recovery_offers(), 1);
}

// Home

#[test]
fn a_new_project_nobody_touched_makes_no_copy_and_is_still_removed() {
    let desk = Desk::new("fresh");
    let mut harness = started(&desk, None);
    key(&mut harness, Modifiers::COMMAND, Key::N);
    let untitled = desk.projects().join("Untitled.moshi");
    assert!(untitled.exists());
    desk.advance(120.0);
    harness.run_steps(4);
    assert!(desk.copies().is_empty(), "nothing to keep");
    harness.state_mut().prepare_to_quit();
    assert!(!untitled.exists(), "the empty project goes as before");
    assert_eq!(desk.recovery_files(), 0);
}

#[test]
fn a_new_project_that_was_changed_is_kept_and_its_work_comes_back() {
    let desk = Desk::new("fresh-changed");
    let mut harness = started(&desk, None);
    key(&mut harness, Modifiers::COMMAND, Key::N);
    let untitled = desk.projects().join("Untitled.moshi");
    change(&mut harness, "#336699");
    pass(&desk, &mut harness, 3.0);
    assert_eq!(desk.copies().len(), 1);
    drop(harness);

    let mut harness = started(&desk, None);
    harness.get_by_label("Recover").click();
    harness.run_steps(3);
    assert_eq!(harness.state().editor().session().path(), Some(untitled));
    assert!(harness.state().editor().has_unsaved_changes());
}

// Big projects

/// A project of `nodes` rectangles in one scene, as the text of a file.
fn big_project(nodes: usize) -> String {
    let mut text =
        String::from("{\"format\":\"moshionly\",\"version\":4,\"name\":\"Big\",\"nodes\":[\n");
    text.push_str(
        "{\"id\":\"ab\",\"parent\":null,\"index\":\"a0\",\"type\":\"artboard\",\
         \"name\":\"Scene 1\",\"width\":1080,\"height\":1080,\"fill\":\"#FFFFFF\"}",
    );
    for i in 0..nodes {
        text.push_str(&format!(
            ",\n{{\"id\":\"r{i:07}\",\"parent\":\"ab\",\"index\":\"a0\",\"type\":\"rect\",\
             \"name\":\"Layer {i}\",\"x\":{},\"y\":{},\"width\":40,\"height\":30,\
             \"fill\":\"#0D99FF\",\"corner_radius\":4}}",
            i % 1000,
            (i / 1000) % 1000
        ));
    }
    text.push_str("\n]}\n");
    text
}

#[test]
fn a_copy_of_a_twenty_megabyte_project_takes_a_fraction_of_a_second() {
    // About 130,000 layers: 20 MB of JSON, the size of a very large project.
    let document = io::parse(&big_project(130_000)).unwrap();
    let size = io::to_string(&document).len();
    assert!(size > 19_000_000, "{size} bytes");

    let folder = std::env::temp_dir().join(format!("moshionly-big-copy-{}", std::process::id()));
    let (recovery, _) = moshionly_app::recovery::Recovery::start(&folder).unwrap();
    let started = std::time::Instant::now();
    recovery
        .slot()
        .write(&document, None, SystemTime::now())
        .unwrap();
    let took = started.elapsed();
    eprintln!("a copy of {size} bytes took {took:?}");
    // Generous: it is about a quarter of a second here, and under load
    // nowhere near this. The window never waits for it either way.
    assert!(took < Duration::from_secs(5), "took {took:?}");
    recovery.finish(false);
    let _ = std::fs::remove_dir_all(folder);
}

/// A shell on a very large project, with a desk of its own.
fn shell_on_big_project(desk: &Desk) -> Shell {
    let document = io::parse(&big_project(130_000)).unwrap();
    let mut session = Session::new(document);
    session.mark_clean();
    let renderer = Renderer::new(FontLibrary::bundled(), AssetLoader::default());
    let mut shell = Shell::headless(Settings::default(), SessionHandle::new(session), renderer);
    shell.set_desktop(Box::new(desk.clone()));
    shell
}

fn recolour(shell: &mut Shell, colour: &str) {
    let scene = shell.editor().document().artboards()[0].clone();
    shell
        .editor_mut()
        .apply("Recolour", &[Edit::set(scene, "fill", colour)])
        .unwrap();
}

#[test]
fn starting_a_copy_of_a_twenty_megabyte_project_does_not_hold_the_window_up() {
    let desk = Desk::new("big-frame");
    let mut shell = shell_on_big_project(&desk);
    let ctx = egui::Context::default();
    shell.keep_autosaving(&ctx);
    recolour(&mut shell, "#336699");
    shell.keep_autosaving(&ctx);
    desk.advance(3.0);

    // This is what autosave adds to the frame that starts a copy.
    let started = std::time::Instant::now();
    shell.keep_autosaving(&ctx);
    let starting = started.elapsed();
    assert!(shell.is_autosaving(), "the copy is written on a thread");
    assert!(desk.copies().is_empty(), "and is not written yet");

    // The writing takes what it takes, off the window's thread.
    let waited = std::time::Instant::now();
    assert!(shell.wait_for_autosave(Duration::from_secs(30)));
    let writing = starting + waited.elapsed();
    eprintln!("starting a copy took {starting:?}, writing it took {writing:?}");
    assert_eq!(desk.copies().len(), 1);
    assert!(
        starting * 4 < writing,
        "starting took {starting:?} of the {writing:?} the copy needs"
    );

    // An edit made while a copy is being written does not wait for it. It
    // does copy the whole document, as every edit does at this size (the
    // editor holds the last version, so the session copies it before
    // changing it), and so costs the same with or without a copy going on.
    let plain = std::time::Instant::now();
    recolour(&mut shell, "#778899");
    let plain_edit = plain.elapsed();
    shell.keep_autosaving(&ctx);
    desk.advance(3.0);
    shell.keep_autosaving(&ctx);
    assert!(shell.wait_for_autosave(Duration::from_secs(30)));
    recolour(&mut shell, "#990033");
    shell.keep_autosaving(&ctx);
    desk.advance(3.0);
    shell.keep_autosaving(&ctx);
    assert!(shell.is_autosaving());
    let first = std::time::Instant::now();
    recolour(&mut shell, "#112233");
    let during_write = first.elapsed();
    eprintln!("an edit {plain_edit:?}; the first edit during a write {during_write:?}");
    assert!(
        during_write * 2 < writing,
        "an edit during a write took {during_write:?}, the write {writing:?}"
    );
    assert!(shell.wait_for_autosave(Duration::from_secs(30)));
    shell.prepare_to_quit();
}
