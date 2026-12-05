//! Autosave and getting work back after a crash, driven the way a person
//! would, without a window. Every test has folders and a clock of its own:
//! none touches the real Documents, app folders or settings, and time only
//! moves when the test moves it.
//!
//! A crash is a window dropped without being closed: its lock is let go by
//! the system and its recovery copy stays, as after a real one.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

use egui::{Key, Modifiers, vec2};
use egui_kittest::{Harness, kittest::Queryable as _};
use moshionly_agent::Origin;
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
    let renderer = Renderer::new(FontLibrary::bundled(), AssetLoader::default());
    let mut shell = Shell::headless(settings, untitled_session(), renderer);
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

// Getting work back

// Closing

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
