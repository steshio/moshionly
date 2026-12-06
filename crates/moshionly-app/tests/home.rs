//! Home, the page with the person's projects, and renaming a project or a
//! scene in place. Driven the way a person would, without a window, with
//! folders of each test's own: no test touches the real Documents, cache,
//! settings or Trash.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, SystemTime};

use egui::{Event, Key, Modifiers, Pos2, pos2, vec2};
use egui_kittest::{Harness, kittest::Queryable as _};
use moshionly_agent::SessionHandle;
use moshionly_app::{
    home::{Desktop, HomeAction},
    settings::Settings,
    shell::{Shell, Tool, untitled_session},
    theme,
};
use moshionly_core::{Edit, NodeId, io};
use moshionly_render::{AssetLoader, FontLibrary, Renderer};

/// The demo project that comes with the engine.
const DEMO: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../moshionly-core/examples/demo.moshi"
);

/// A computer of the test's own: a Projects folder, a cache and a Trash in
/// a scratch folder, a file manager that only notes what it was asked to
/// show, and a clock that stands still.
#[derive(Clone)]
struct Desk {
    root: PathBuf,
    now: SystemTime,
    shown: Arc<Mutex<Vec<PathBuf>>>,
    /// What the Trash says instead of taking the file, if it refuses.
    trash_error: Option<String>,
    /// Open while the Trash may answer; closed, it waits (for five seconds
    /// at most) for the test to open it.
    gate: Arc<(Mutex<bool>, Condvar)>,
}

impl Desk {
    /// A desk in a scratch folder of its own, emptied first.
    fn new(name: &str) -> Self {
        let root = std::env::temp_dir().join(format!(
            "moshionly-app-home-test-{name}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("trash")).unwrap();
        Self {
            root,
            now: SystemTime::now(),
            shown: Arc::default(),
            trash_error: None,
            gate: Arc::new((Mutex::new(true), Condvar::new())),
        }
    }

    /// From now on the Trash waits for [`release_trash`](Self::release_trash).
    fn hold_trash(&self) {
        *self.gate.0.lock().unwrap() = false;
    }

    fn release_trash(&self) {
        *self.gate.0.lock().unwrap() = true;
        self.gate.1.notify_all();
    }

    fn projects(&self) -> PathBuf {
        self.root.join("Documents/Moshionly")
    }

    fn trash(&self) -> PathBuf {
        self.root.join("trash")
    }

    /// A project file at `path` with one empty scene, last changed `age`
    /// seconds ago.
    fn project(&self, path: &Path, age: u64) -> PathBuf {
        let mut document = moshionly_app::shell::new_document();
        document.name = path.file_stem().unwrap().to_string_lossy().into_owned();
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        io::save(&document, path).unwrap();
        self.age(path, age);
        path.to_owned()
    }

    /// A project file at `path` that has the name `name` of its own, which
    /// is not its file's, last changed `age` seconds ago.
    fn named_project(&self, path: &Path, name: &str, age: u64) -> PathBuf {
        self.project(path, age);
        let mut document = io::load(path).unwrap();
        document.name = name.to_owned();
        io::save(&document, path).unwrap();
        self.age(path, age);
        path.to_owned()
    }

    /// Makes the file at `path` look last changed `age` seconds ago.
    fn age(&self, path: &Path, age: u64) {
        let file = std::fs::File::options().write(true).open(path).unwrap();
        file.set_modified(self.now - Duration::from_secs(age))
            .unwrap();
    }
}

impl Drop for Desk {
    fn drop(&mut self) {
        // Only the last copy, the one the test holds, cleans up.
        if Arc::strong_count(&self.shown) == 1 {
            let _ = std::fs::remove_dir_all(&self.root);
        }
    }
}

impl Desktop for Desk {
    fn projects_folder(&self) -> Option<PathBuf> {
        Some(self.projects())
    }

    fn cache_folder(&self) -> Option<PathBuf> {
        Some(self.root.join("cache"))
    }

    fn reveal(&self, path: &Path) -> Result<(), String> {
        self.shown.lock().unwrap().push(path.to_owned());
        Ok(())
    }

    fn trash(&self, path: &Path) -> Result<(), String> {
        let (open, changed) = &*self.gate;
        let _ = changed
            .wait_timeout_while(open.lock().unwrap(), Duration::from_secs(5), |open| !*open)
            .unwrap();
        if let Some(why) = &self.trash_error {
            return Err(why.clone());
        }
        std::fs::rename(path, self.trash().join(path.file_name().unwrap()))
            .map_err(|error| error.to_string())
    }

    fn now(&self) -> SystemTime {
        self.now
    }
}

/// A shell on a new, untitled project with `desk` for its computer and
/// `recent` as the projects opened lately.
fn shell(desk: &Desk, recent: Vec<PathBuf>) -> Shell {
    let renderer = Renderer::new(FontLibrary::bundled(), AssetLoader::default());
    let settings = Settings {
        recent,
        ..Settings::default()
    };
    let mut shell = Shell::headless(settings, untitled_session(), renderer);
    shell.set_desktop(Box::new(desk.clone()));
    shell
}

/// The window, 1440 by 900, around `shell`, after a first frame.
fn harness(shell: Shell) -> Harness<'static, Shell> {
    harness_sized(shell, vec2(1440.0, 900.0))
}

/// The window, `size` big, around `shell`, after a first frame.
fn harness_sized(shell: Shell, size: egui::Vec2) -> Harness<'static, Shell> {
    let mut harness = Harness::builder()
        .with_size(size)
        .with_step_dt(1.0 / 60.0)
        // Each thumbnail that arrives asks for a frame, whenever it is made:
        // a run takes as many frames as that needs, never a fixed few.
        .with_max_steps(10_000)
        .with_context_setup(theme::install)
        .build_ui_state(
            |ui, shell: &mut Shell| {
                shell.show(ui);
            },
            shell,
        );
    harness.run();
    harness
}

/// The window started as the app starts it: on `project`, or on Home.
fn started(desk: &Desk, recent: Vec<PathBuf>, project: Option<&Path>) -> Harness<'static, Shell> {
    let mut shell = shell(desk, recent);
    shell.start(project);
    harness(shell)
}

/// File dialogs that answer with the file the test has set: where to open,
/// where to save.
#[derive(Clone, Default)]
struct Chooser {
    open: Arc<Mutex<Option<PathBuf>>>,
    save: Arc<Mutex<Option<PathBuf>>>,
    /// There is no file chooser on this computer: files are typed.
    unavailable: bool,
}

impl moshionly_app::dialogs::Dialogs for Chooser {
    fn open_project(&self) -> Option<PathBuf> {
        self.open.lock().unwrap().clone()
    }

    fn save_project(&self, _suggested_name: &str) -> Option<PathBuf> {
        self.save.lock().unwrap().clone()
    }

    fn import_images(&self) -> Option<Vec<PathBuf>> {
        None
    }

    fn open_project_answer(&self) -> moshionly_app::dialogs::DialogAnswer<PathBuf> {
        use moshionly_app::dialogs::DialogAnswer;
        match (self.unavailable, self.open_project()) {
            (true, _) => DialogAnswer::Unavailable,
            (false, Some(path)) => DialogAnswer::Chosen(path),
            (false, None) => DialogAnswer::Cancelled,
        }
    }

    fn save_project_answer(
        &self,
        suggested_name: &str,
    ) -> moshionly_app::dialogs::DialogAnswer<PathBuf> {
        use moshionly_app::dialogs::DialogAnswer;
        match (self.unavailable, self.save_project(suggested_name)) {
            (true, _) => DialogAnswer::Unavailable,
            (false, Some(path)) => DialogAnswer::Chosen(path),
            (false, None) => DialogAnswer::Cancelled,
        }
    }
}

/// The window started on Home, with `chooser` for its file dialogs.
fn started_choosing(desk: &Desk, chooser: &Chooser) -> Harness<'static, Shell> {
    let mut shell = shell(desk, Vec::new());
    shell.set_dialogs(Box::new(chooser.clone()));
    shell.start(None);
    harness(shell)
}

/// The names on Home's cards, in order.
fn names(harness: &Harness<'_, Shell>) -> Vec<String> {
    harness
        .state()
        .home_projects()
        .iter()
        .map(|project| project.name.clone())
        .collect()
}

/// Types `text` as a keyboard does, one key at a time.
fn type_keys(harness: &mut Harness<'_, Shell>, text: &str) {
    for c in text.chars() {
        let key = match c {
            '.' => Key::Period,
            ',' => Key::Comma,
            ' ' => Key::Space,
            '/' => Key::Slash,
            other => Key::from_name(&other.to_ascii_uppercase().to_string())
                .unwrap_or_else(|| panic!("no key for {other:?}")),
        };
        harness.event(Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        });
        harness.event(Event::Text(c.to_string()));
        harness.event(Event::Key {
            key,
            physical_key: None,
            pressed: false,
            repeat: false,
            modifiers: Modifiers::NONE,
        });
    }
    harness.run();
}

fn press(harness: &mut Harness<'_, Shell>, key: Key) {
    harness.key_press(key);
    harness.run();
}

fn shortcut(harness: &mut Harness<'_, Shell>, modifiers: Modifiers, key: Key) {
    harness.key_press_modifiers(modifiers, key);
    harness.run();
}

/// Two clicks at `at`, a few frames apart: a double click.
fn double_click(harness: &mut Harness<'_, Shell>, at: Pos2) {
    // Half a second after any earlier click, so this is not a triple click.
    for _ in 0..30 {
        harness.step();
    }
    harness.hover_at(at);
    harness.step();
    for _ in 0..2 {
        for pressed in [true, false] {
            harness.event(Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            });
            harness.step();
        }
    }
    harness.run();
}

/// Clicks the card of the project named `name`.
fn click_card(harness: &mut Harness<'_, Shell>, name: &str) {
    harness
        .get_by_label_contains(&format!("{name}, edited"))
        .click();
    harness.run();
}

/// Opens the menu of the card named `name` with a right click and
/// chooses `item` in it.
fn card_menu(harness: &mut Harness<'_, Shell>, name: &str, item: &str) {
    harness
        .get_by_label_contains(&format!("{name}, edited"))
        .click_secondary();
    harness.run();
    harness.get_by_label(item).click();
    harness.run();
}

/// Makes a change to the open project that it would be a pity to lose.
fn change(harness: &mut Harness<'_, Shell>) {
    let shell = harness.state_mut();
    let scene = shell.editor().document().artboards()[0].clone();
    shell
        .editor_mut()
        .apply("Recolour", &[Edit::set(scene, "fill", "#336699")])
        .unwrap();
    harness.run();
    assert!(harness.state().editor().has_unsaved_changes());
}

fn open_path(harness: &Harness<'_, Shell>) -> Option<PathBuf> {
    harness.state().editor().session().path()
}

#[test]
fn starting_without_a_file_shows_home_and_with_one_the_editor() {
    let desk = Desk::new("start");
    let teaser = desk.project(&desk.projects().join("Teaser.moshi"), 60);

    let harness = started(&desk, Vec::new(), None);
    assert!(harness.state().is_home_showing());
    assert_eq!(harness.state().window_title(), "Moshionly");
    assert!(harness.query_by_label("New project").is_some());
    // Nothing behind Home to go back to yet.
    assert!(harness.query_by_label_contains("Back to").is_none());

    let harness = started(&desk, Vec::new(), Some(&teaser));
    assert!(!harness.state().is_home_showing());
    assert_eq!(harness.state().window_title(), "Teaser – Moshionly");

    // A file that cannot be opened: Home, saying why.
    let broken = desk.root.join("broken.moshi");
    std::fs::write(&broken, "not a project").unwrap();
    let harness = started(&desk, Vec::new(), Some(&broken));
    assert!(harness.state().is_home_showing());
}

#[test]
fn home_lists_the_projects_folder_and_recent_files_newest_first() {
    let desk = Desk::new("list");
    desk.project(&desk.projects().join("Old.moshi"), 3 * 86_400);
    desk.project(&desk.projects().join("Fresh.moshi"), 30);
    let elsewhere = desk.project(&desk.root.join("Desktop/Teaser.moshi"), 3 * 3600);
    let gone = desk.root.join("Desktop/Gone.moshi");
    let harness = started(&desk, vec![gone.clone(), elsewhere.clone()], None);
    assert_eq!(names(&harness), ["Fresh", "Teaser", "Old"]);
    // Each card says when it was edited; one from elsewhere says where.
    assert!(harness.query_by_label("Fresh, edited just now").is_some());
    assert!(
        harness
            .query_by_label("Teaser, edited 3 hours ago · Desktop")
            .is_some()
    );
    assert!(harness.query_by_label("Old, edited 3 days ago").is_some());
    // The file that is gone was dropped from the recent list quietly.
    assert_eq!(harness.state().settings().recent, [elsewhere]);
}

#[test]
fn search_filters_by_name_and_says_when_nothing_matches() {
    let desk = Desk::new("search");
    for name in ["Launch teaser", "Logo sting", "Teaser v2"] {
        desk.project(&desk.projects().join(format!("{name}.moshi")), 60);
    }
    let mut harness = started(&desk, Vec::new(), None);
    harness.get_by_label("Search projects").click();
    harness.run();
    // Letters that are the editor's tools only type.
    type_keys(&mut harness, "teaser");
    assert!(
        harness
            .query_by_label_contains("Launch teaser, edited")
            .is_some()
    );
    assert!(
        harness
            .query_by_label_contains("Teaser v2, edited")
            .is_some()
    );
    assert!(
        harness
            .query_by_label_contains("Logo sting, edited")
            .is_none()
    );
    assert_eq!(harness.state().tool(), Tool::Select);
    type_keys(&mut harness, " vrop");
    assert!(harness.query_by_label_contains(", edited").is_none());
    assert!(
        harness
            .query_by_label_contains("No projects found")
            .is_some()
    );
    assert_eq!(harness.state().tool(), Tool::Select);
    assert!(harness.state().is_home_showing());
}

#[test]
fn an_empty_home_offers_a_new_project_and_open() {
    let desk = Desk::new("empty");
    let mut harness = started(&desk, Vec::new(), None);
    assert!(harness.query_by_label_contains("No projects yet").is_some());
    // The header's two buttons, and the same two in the middle.
    assert_eq!(harness.get_all_by_label("New project").count(), 2);
    assert_eq!(harness.get_all_by_label("Open…").count(), 2);
    harness
        .get_all_by_label("New project")
        .last()
        .unwrap()
        .click();
    harness.run();
    assert!(!harness.state().is_home_showing());
    assert_eq!(
        open_path(&harness),
        Some(desk.projects().join("Untitled.moshi"))
    );
}

#[test]
fn new_projects_get_their_file_at_once_and_untouched_ones_go_again() {
    let desk = Desk::new("new");
    let mut harness = started(&desk, Vec::new(), None);
    let untitled = desk.projects().join("Untitled.moshi");
    let second = desk.projects().join("Untitled 2.moshi");

    shortcut(&mut harness, Modifiers::COMMAND, Key::N);
    assert!(!harness.state().is_home_showing());
    assert_eq!(open_path(&harness), Some(untitled.clone()));
    assert_eq!(harness.state().project_name(), "Untitled");
    assert!(untitled.exists());
    // Changed and saved without a question: it has its file.
    change(&mut harness);
    shortcut(&mut harness, Modifiers::COMMAND, Key::S);
    assert!(!harness.state().editor().has_unsaved_changes());
    assert!(!harness.state().is_asking());

    // A second one is "Untitled 2". Left untouched for a third, it goes.
    shortcut(&mut harness, Modifiers::COMMAND, Key::N);
    assert_eq!(open_path(&harness), Some(second.clone()));
    assert_eq!(harness.state().project_name(), "Untitled 2");
    shortcut(&mut harness, Modifiers::COMMAND, Key::N);
    assert_eq!(
        open_path(&harness),
        Some(second.clone()),
        "the name is free again"
    );
    assert!(untitled.exists(), "a changed one stays");

    // Closing the app with it untouched removes it too.
    harness.state_mut().prepare_to_quit();
    assert!(!second.exists());
    assert!(untitled.exists());
    assert!(!harness.state().settings().recent.contains(&second));
}

#[test]
fn a_new_project_stays_unsaved_when_its_file_cannot_be_made() {
    let desk = Desk::new("readonly");
    // A file stands where the Projects folder should be.
    std::fs::create_dir_all(desk.projects().parent().unwrap()).unwrap();
    std::fs::write(desk.projects(), "in the way").unwrap();
    let mut harness = started(&desk, Vec::new(), None);
    shortcut(&mut harness, Modifiers::COMMAND, Key::N);
    assert!(!harness.state().is_home_showing());
    assert_eq!(open_path(&harness), None);
    assert_eq!(harness.state().project_name(), "Untitled");
    assert!(
        harness
            .query_by_label_contains("The new project isn’t saved yet")
            .is_some()
    );
}

#[test]
fn going_home_keeps_the_project_and_back_or_escape_return() {
    let desk = Desk::new("back");
    let teaser = desk.project(&desk.projects().join("Teaser.moshi"), 60);
    let mut harness = started(&desk, Vec::new(), Some(&teaser));
    change(&mut harness);

    harness.get_by_label("All projects").click();
    harness.run();
    assert!(harness.state().is_home_showing());
    assert_eq!(harness.state().window_title(), "Moshionly");
    assert!(harness.state().editor().has_unsaved_changes(), "still open");
    harness.get_by_label("Back to Teaser").click();
    harness.run();
    assert!(!harness.state().is_home_showing());
    assert!(harness.state().editor().has_unsaved_changes());

    harness.state_mut().go_home();
    harness.run();
    press(&mut harness, Key::Escape);
    assert!(!harness.state().is_home_showing());
    // Its own card leads back too, changes and all.
    harness.state_mut().go_home();
    harness.run();
    click_card(&mut harness, "Teaser");
    assert!(!harness.state().is_home_showing());
    assert!(!harness.state().is_asking());
    assert!(harness.state().editor().has_unsaved_changes());
}

#[test]
fn escape_in_the_search_field_does_not_leave_home() {
    let desk = Desk::new("escape-search");
    let teaser = desk.project(&desk.projects().join("Teaser.moshi"), 60);
    let mut harness = started(&desk, Vec::new(), Some(&teaser));
    harness.state_mut().go_home();
    harness.run();
    harness.get_by_label("Search projects").click();
    harness.run();
    type_keys(&mut harness, "tea");
    press(&mut harness, Key::Escape);
    assert!(
        harness.state().is_home_showing(),
        "the Escape was the field's"
    );
    press(&mut harness, Key::Escape);
    assert!(!harness.state().is_home_showing());
}

#[test]
fn opening_another_project_from_home_asks_about_unsaved_changes() {
    let desk = Desk::new("ask");
    let teaser = desk.project(&desk.projects().join("Teaser.moshi"), 60);
    let logo = desk.project(&desk.projects().join("Logo.moshi"), 120);
    let mut harness = started(&desk, Vec::new(), Some(&teaser));
    change(&mut harness);
    harness.state_mut().go_home();
    harness.run();

    click_card(&mut harness, "Logo");
    assert!(harness.state().is_asking());
    assert!(
        harness
            .query_by_label_contains("before opening another project")
            .is_some()
    );
    harness.get_by_label("Cancel").click();
    harness.run();
    assert!(harness.state().is_home_showing(), "stays on Home");
    assert_eq!(open_path(&harness), Some(teaser.clone()));

    click_card(&mut harness, "Logo");
    harness.get_by_label("Don't save").click();
    harness.run();
    assert!(!harness.state().is_home_showing());
    assert_eq!(open_path(&harness), Some(logo));
}

/// What the open project shows that a stray key would change.
fn editor_state(
    harness: &Harness<'_, Shell>,
) -> (Tool, f64, bool, usize, Option<String>, Vec<NodeId>) {
    let shell = harness.state();
    (
        shell.tool(),
        shell.editor().playhead(),
        shell.is_playing(),
        shell.editor().document().len(),
        shell.editor().undo_label(),
        shell.editor().selection.ids().to_vec(),
    )
}

#[test]
fn the_editors_shortcuts_do_nothing_while_home_shows() {
    let desk = Desk::new("keys");
    let demo = desk.projects().join("Demo.moshi");
    std::fs::create_dir_all(desk.projects()).unwrap();
    std::fs::copy(DEMO, &demo).unwrap();
    let mut harness = started(&desk, Vec::new(), Some(&demo));
    let shell = harness.state_mut();
    shell.editor_mut().selection.select(NodeId::from("card"));
    shell
        .editor_mut()
        .apply("Nudge", &[Edit::set("card", "x", 250.0)])
        .unwrap();
    harness.run();
    let before = editor_state(&harness);
    harness.state_mut().go_home();
    harness.run();
    type_keys(&mut harness, "vroptasim.,l");
    for key in [
        Key::Backspace,
        Key::Delete,
        Key::ArrowLeft,
        Key::ArrowUp,
        Key::Home,
        Key::End,
    ] {
        press(&mut harness, key);
    }
    for (modifiers, key) in [
        (Modifiers::COMMAND, Key::Z),
        (Modifiers::COMMAND, Key::D),
        (Modifiers::COMMAND, Key::G),
        (Modifiers::COMMAND, Key::A),
        (Modifiers::COMMAND, Key::K),
        (Modifiers::COMMAND, Key::P),
    ] {
        shortcut(&mut harness, modifiers, key);
    }
    assert!(harness.state().is_home_showing());
    assert_eq!(editor_state(&harness), before, "the project is as it was");
    assert!(!harness.state_mut().actions_mut().is_open());
}

#[test]
fn the_arrow_keys_move_between_cards_and_enter_opens() {
    let desk = Desk::new("arrows");
    for (name, age) in [("One", 10), ("Two", 20), ("Three", 30)] {
        desk.project(&desk.projects().join(format!("{name}.moshi")), age);
    }
    let mut harness = started(&desk, Vec::new(), None);
    press(&mut harness, Key::ArrowRight);
    assert!(harness.get_by_label_contains("One, edited").is_focused());
    press(&mut harness, Key::ArrowRight);
    press(&mut harness, Key::ArrowRight);
    assert!(harness.get_by_label_contains("Three, edited").is_focused());
    press(&mut harness, Key::ArrowLeft);
    assert!(harness.get_by_label_contains("Two, edited").is_focused());
    press(&mut harness, Key::Enter);
    assert!(!harness.state().is_home_showing());
    assert_eq!(open_path(&harness), Some(desk.projects().join("Two.moshi")));
}

#[test]
fn a_card_is_renamed_in_place_and_refuses_what_cannot_be_a_name() {
    let desk = Desk::new("card-rename");
    let teaser = desk.project(&desk.projects().join("Teaser.moshi"), 60);
    desk.project(&desk.projects().join("Logo.moshi"), 120);
    let mut harness = started(&desk, vec![teaser.clone()], None);

    card_menu(&mut harness, "Teaser", "Rename");
    assert!(harness.query_by_label("Project name").is_some());
    // Each refusal keeps the field open, with what was typed, and the file
    // as it was.
    for refused in ["Logo", "a/b"] {
        shortcut(&mut harness, Modifiers::COMMAND, Key::A);
        type_keys(&mut harness, refused);
        press(&mut harness, Key::Enter);
        assert_eq!(
            harness.get_by_label("Project name").value().as_deref(),
            Some(refused)
        );
        assert!(teaser.exists());
    }
    // An empty name.
    for _ in 0..3 {
        harness.key_press(Key::Backspace);
    }
    press(&mut harness, Key::Enter);
    assert!(harness.query_by_label("Project name").is_some());
    assert_eq!(
        harness.state_mut().rename_project(&teaser, "  "),
        Err("Type a name for the project.".to_owned())
    );
    assert_eq!(
        harness.state_mut().rename_project(&teaser, "Logo"),
        Err("Another project in this folder is already called “Logo”.".to_owned())
    );

    type_keys(&mut harness, "Launch");
    press(&mut harness, Key::Enter);
    assert!(harness.query_by_label("Project name").is_none());
    let launch = desk.projects().join("Launch.moshi");
    assert!(launch.exists() && !teaser.exists());
    assert_eq!(io::load(&launch).unwrap().name, "Launch");
    assert_eq!(names(&harness), ["Launch", "Logo"]);
    // The recent list follows the file.
    assert_eq!(harness.state().settings().recent, [launch]);

    // Escape keeps the name.
    card_menu(&mut harness, "Logo", "Rename");
    type_keys(&mut harness, "Other");
    press(&mut harness, Key::Escape);
    assert!(harness.query_by_label("Project name").is_none());
    assert!(
        harness.state().is_home_showing(),
        "the Escape was the field's"
    );
    assert_eq!(names(&harness), ["Launch", "Logo"]);
}

#[test]
fn cards_duplicate_show_and_leave_the_list() {
    let desk = Desk::new("card-menu");
    desk.project(&desk.projects().join("Teaser.moshi"), 60);
    let elsewhere = desk.project(&desk.root.join("Desktop/Logo.moshi"), 120);
    let mut harness = started(&desk, vec![elsewhere.clone()], None);

    card_menu(&mut harness, "Teaser", "Duplicate");
    assert!(desk.projects().join("Teaser 2.moshi").exists());
    card_menu(&mut harness, "Logo", "Duplicate");
    let copy = desk.root.join("Desktop/Logo 2.moshi");
    assert!(copy.exists());
    assert_eq!(names(&harness).len(), 4, "{:?}", names(&harness));

    let reveal = moshionly_app::home::reveal_label();
    card_menu(&mut harness, "Logo", reveal);
    assert_eq!(
        *desk.shown.lock().unwrap(),
        std::slice::from_ref(&elsewhere)
    );

    // Only a project from elsewhere can leave the list; its file stays.
    harness
        .get_by_label_contains("Teaser, edited")
        .click_secondary();
    harness.run();
    assert!(harness.query_by_label("Remove from this list").is_none());
    press(&mut harness, Key::Escape);
    card_menu(&mut harness, "Logo", "Remove from this list");
    assert!(!names(&harness).contains(&"Logo".to_owned()));
    assert!(elsewhere.exists());
    assert!(!harness.state().settings().recent.contains(&elsewhere));
}

#[test]
fn moving_a_project_to_the_trash_asks_first() {
    let desk = Desk::new("trash");
    let teaser = desk.project(&desk.projects().join("Teaser.moshi"), 60);
    let mut harness = started(&desk, Vec::new(), None);
    let trash = format!("Move to {}", moshionly_app::home::trash_name());

    card_menu(&mut harness, "Teaser", &trash);
    assert!(
        harness
            .query_by_label_contains("Move “Teaser” to the")
            .is_some()
    );
    harness.get_by_label("Cancel").click();
    harness.run();
    assert!(teaser.exists(), "cancelled: kept");

    card_menu(&mut harness, "Teaser", &trash);
    harness
        .get_all_by_label(&trash)
        .last()
        .expect("the dialog's button")
        .click();
    harness.run();
    assert!(harness.state_mut().wait_for_trash(Duration::from_secs(10)));
    harness.run();
    assert!(!teaser.exists());
    assert!(
        desk.trash().join("Teaser.moshi").exists(),
        "it can be put back"
    );
    assert!(names(&harness).is_empty());
}

#[test]
fn a_project_the_trash_cannot_take_is_not_deleted() {
    let mut desk = Desk::new("no-trash");
    desk.trash_error = Some("this computer has no Trash".to_owned());
    let teaser = desk.project(&desk.projects().join("Teaser.moshi"), 60);
    let mut harness = started(&desk, Vec::new(), None);
    harness
        .state_mut()
        .home_action(HomeAction::Trash(teaser.clone()));
    harness.run();
    let trash = format!("Move to {}", moshionly_app::home::trash_name());
    harness.get_all_by_label(&trash).last().unwrap().click();
    harness.run();
    assert!(harness.state_mut().wait_for_trash(Duration::from_secs(10)));
    harness.run();
    assert!(teaser.exists());
    assert!(
        harness
            .query_by_label_contains("Nothing was deleted")
            .is_some()
    );
    assert_eq!(names(&harness), ["Teaser"]);
}

#[test]
fn a_drive_without_a_recycle_bin_is_refused_in_one_plain_sentence() {
    let mut desk = Desk::new("no-bin");
    desk.trash_error = Some(moshionly_app::home::NO_RECYCLE_BIN.to_owned());
    let teaser = desk.project(&desk.projects().join("Teaser.moshi"), 60);
    let mut harness = started(&desk, Vec::new(), None);
    harness
        .state_mut()
        .home_action(HomeAction::Trash(teaser.clone()));
    harness.run();
    let trash = format!("Move to {}", moshionly_app::home::trash_name());
    harness.get_all_by_label(&trash).last().unwrap().click();
    harness.run();
    assert!(harness.state_mut().wait_for_trash(Duration::from_secs(10)));
    harness.run();
    assert!(teaser.exists());
    let said = "This drive has no Recycle Bin, so the project was not deleted.";
    assert!(harness.query_by_label_contains(said).is_some());
    assert!(
        harness
            .query_by_label_contains("not deleted. Nothing was deleted")
            .is_none(),
        "said twice"
    );
}

#[test]
fn the_trash_is_asked_off_the_window_thread_and_answers_with_a_message() {
    let desk = Desk::new("trash-thread");
    let teaser = desk.project(&desk.projects().join("Teaser.moshi"), 60);
    let mut harness = started(&desk, Vec::new(), None);
    desk.hold_trash();
    harness
        .state_mut()
        .home_action(HomeAction::Trash(teaser.clone()));
    harness.run();
    let trash = format!("Move to {}", moshionly_app::home::trash_name());
    harness.get_all_by_label(&trash).last().unwrap().click();
    // The Trash is waiting. A window that asked it itself would wait too
    // (here for five seconds) and the file would be gone by now.
    harness.run();
    assert!(teaser.exists());
    assert_eq!(names(&harness), ["Teaser"], "the card shows as it did");
    assert!(harness.query_by_label_contains("Teaser, edited").is_some());
    assert!(harness.query_by_label_contains("Moved").is_none());
    // Asked again meanwhile: not a second time.
    harness
        .state_mut()
        .home_action(HomeAction::Trash(teaser.clone()));
    harness.run();

    desk.release_trash();
    assert!(harness.state_mut().wait_for_trash(Duration::from_secs(10)));
    harness.run();
    assert!(!teaser.exists());
    assert!(desk.trash().join("Teaser.moshi").exists());
    assert!(names(&harness).is_empty(), "the list is made again");
    assert!(
        harness
            .query_by_label_contains("Moved “Teaser” to the")
            .is_some()
    );
}

#[test]
fn trashing_the_open_project_closes_it() {
    let desk = Desk::new("trash-open");
    let teaser = desk.project(&desk.projects().join("Teaser.moshi"), 60);
    let mut harness = started(&desk, Vec::new(), Some(&teaser));
    harness.state_mut().go_home();
    harness.state_mut().trash_project(&teaser);
    assert!(harness.state_mut().wait_for_trash(Duration::from_secs(10)));
    harness.run();
    assert_eq!(open_path(&harness), None);
    assert!(harness.query_by_label_contains("Back to").is_none());
    assert!(desk.trash().join("Teaser.moshi").exists());
}

#[test]
fn thumbnails_arrive_and_a_save_draws_them_again() {
    let desk = Desk::new("thumbs");
    let demo = desk.projects().join("Demo.moshi");
    std::fs::create_dir_all(desk.projects()).unwrap();
    std::fs::copy(DEMO, &demo).unwrap();
    desk.age(&demo, 3600);
    let broken = desk.projects().join("Broken.moshi");
    std::fs::write(&broken, "not a project").unwrap();
    let mut harness = started(&desk, Vec::new(), None);
    let ctx = harness.ctx.clone();
    assert!(
        harness
            .state_mut()
            .wait_for_home_pictures(&ctx, Duration::from_secs(60))
    );
    harness.run();
    let cache = desk.root.join("cache/thumbnails");
    let pictures = |cache: &Path| -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(cache)
            .map(|entries| {
                entries
                    .flatten()
                    .map(|entry| entry.file_name().to_string_lossy().into_owned())
                    .collect()
            })
            .unwrap_or_default();
        names.sort();
        names
    };
    let before = pictures(&cache);
    assert_eq!(before.len(), 1, "one picture: the broken file has none");
    // The broken project has its card too (what it says is in
    // `a_card_with_no_picture_says_why_on_hover_in_plain_words`). The demo
    // card shows the name the demo has in its file, not its file's.
    assert!(harness.query_by_label_contains("Broken, edited").is_some());
    assert!(
        harness
            .query_by_label_contains("Launch day, edited")
            .is_some()
    );

    // Opened, changed and saved: Home draws it again and forgets the old
    // picture.
    click_card(&mut harness, "Launch day");
    change(&mut harness);
    shortcut(&mut harness, Modifiers::COMMAND, Key::S);
    harness.state_mut().go_home();
    harness.run();
    assert!(
        harness
            .state_mut()
            .wait_for_home_pictures(&ctx, Duration::from_secs(60))
    );
    // The thread works in order: the old picture went before the new one
    // was made.
    let after = pictures(&cache);
    assert_eq!(after.len(), 1);
    assert_ne!(after, before);
}

#[test]
fn only_the_cards_on_screen_ask_for_pictures() {
    let desk = Desk::new("many");
    for n in 0..200 {
        desk.project(&desk.projects().join(format!("Project {n}.moshi")), n);
    }
    let mut harness = started(&desk, Vec::new(), None);
    assert_eq!(harness.state().home_projects().len(), 200);
    let ctx = harness.ctx.clone();
    assert!(
        harness
            .state_mut()
            .wait_for_home_pictures(&ctx, Duration::from_secs(60))
    );
    let drawn = std::fs::read_dir(desk.root.join("cache/thumbnails"))
        .unwrap()
        .count();
    assert!(drawn > 0 && drawn < 40, "{drawn} pictures were made");
}

#[test]
fn double_clicking_the_project_name_renames_its_file() {
    let desk = Desk::new("top-bar");
    let teaser = desk.project(&desk.projects().join("Teaser.moshi"), 60);
    let mut harness = started(&desk, Vec::new(), Some(&teaser));
    change(&mut harness);
    let name = harness.get_by_label("Project name: Teaser").rect();
    double_click(&mut harness, name.center());
    assert!(harness.state().is_renaming_project());
    assert!(
        !egui::Popup::is_any_open(&harness.ctx) && !harness.state_mut().actions_mut().is_open(),
        "the double-click left no menu open"
    );

    // Escape cancels.
    type_keys(&mut harness, "Other");
    press(&mut harness, Key::Escape);
    assert!(!harness.state().is_renaming_project());
    assert_eq!(harness.state().project_name(), "Teaser");
    assert!(
        harness.state().editor().has_unsaved_changes(),
        "Escape went to the field"
    );

    // An empty name is refused, with the field left open.
    double_click(&mut harness, name.center());
    harness.key_press(Key::Backspace);
    press(&mut harness, Key::Enter);
    assert!(harness.state().is_renaming_project());

    type_keys(&mut harness, "Launch");
    press(&mut harness, Key::Enter);
    assert!(!harness.state().is_renaming_project());
    let launch = desk.projects().join("Launch.moshi");
    assert!(launch.exists() && !teaser.exists());
    assert_eq!(harness.state().project_name(), "Launch");
    assert_eq!(
        harness.state().window_title(),
        "Launch (edited) – Moshionly"
    );
    assert!(harness.query_by_label("Project name: Launch").is_some());
    assert_eq!(harness.state().settings().recent.first(), Some(&launch));
    // The change is still in the window and still not saved: the file has
    // the new name and nothing else new.
    assert!(harness.state().editor().has_unsaved_changes());
    assert_eq!(io::load(&launch).unwrap().name, "Launch");
    assert!(!std::fs::read_to_string(&launch).unwrap().contains("336699"));
    // Home's card agrees.
    harness.state_mut().go_home();
    harness.run();
    assert_eq!(names(&harness), ["Launch"]);
}

#[test]
fn the_project_name_has_no_menu_and_rename_is_in_the_actions_panel() {
    let desk = Desk::new("menu-rename");
    let teaser = desk.project(&desk.projects().join("Teaser.moshi"), 60);
    let mut harness = started(&desk, Vec::new(), Some(&teaser));
    // A single click on the name opens nothing: it is plain text.
    harness.get_by_label("Project name: Teaser").click();
    harness.run();
    assert!(!egui::Popup::is_any_open(&harness.ctx));
    assert!(!harness.state_mut().actions_mut().is_open());
    assert!(!harness.state().is_renaming_project());
    // Resting on it, the pointer having come from elsewhere, says how to
    // rename.
    let at = harness.get_by_label("Project name: Teaser").rect().center();
    harness.hover_at(pos2(700.0, 500.0));
    harness.run_steps(3);
    harness.hover_at(at);
    for _ in 0..60 {
        harness.step();
    }
    assert!(harness.query_by_label("Double-click to rename").is_some());
    harness.hover_at(pos2(700.0, 500.0));
    harness.run_steps(3);

    // Rename… is under File in the Actions panel.
    shortcut(&mut harness, Modifiers::COMMAND, Key::P);
    harness.get_by_label("Rename…").click();
    harness.run();
    assert!(harness.state().is_renaming_project());
    assert!(!harness.state_mut().actions_mut().is_open());
    assert!(harness.query_by_label("Project name").is_some());
    // Going Home drops the field; renaming again starts with the whole
    // name selected, so typing replaces it.
    harness.state_mut().go_home();
    harness.run();
    press(&mut harness, Key::Escape);
    harness.state_mut().start_project_rename();
    harness.run();
    type_keys(&mut harness, "Fresh");
    press(&mut harness, Key::Enter);
    assert_eq!(harness.state().project_name(), "Fresh");
}

#[test]
fn tab_walks_past_the_project_name_which_has_no_keyboard_action() {
    let desk = Desk::new("tab-name");
    let teaser = desk.project(&desk.projects().join("Teaser.moshi"), 60);
    let mut harness = started(&desk, Vec::new(), Some(&teaser));
    // Tab through the whole window and back to the start: the name is plain
    // text that only a double-click acts on, so it is never a stop that
    // shows nothing and does nothing.
    let mut stops = 0;
    for _ in 0..80 {
        harness.key_press(Key::Tab);
        harness.run();
        let name = harness.get_by_label("Project name: Teaser");
        assert!(!name.is_focused(), "Tab stopped on the project name");
        stops += harness
            .query_all_by_role(egui::accesskit::Role::Button)
            .filter(|button| button.is_focused())
            .count();
    }
    // Tab does reach the buttons around it.
    assert!(stops > 10, "Tab reached only {stops} buttons");
}

#[test]
fn a_project_without_a_file_keeps_its_name_for_its_first_save() {
    let desk = Desk::new("unsaved-rename");
    let renderer = Renderer::new(FontLibrary::bundled(), AssetLoader::default());
    let shell = Shell::headless(
        Settings::default(),
        SessionHandle::from_document(moshionly_app::shell::new_document()),
        renderer,
    );
    let mut harness = harness(shell);
    harness.state_mut().start_project_rename();
    harness.run();
    type_keys(&mut harness, "Launch");
    press(&mut harness, Key::Enter);
    assert_eq!(harness.state().project_name(), "Launch");
    assert_eq!(open_path(&harness), None);
    drop(desk);
}

/// Where the name above the demo's scene is on screen.
fn scene_name(harness: &Harness<'_, Shell>) -> Pos2 {
    let shell = harness.state();
    let scene = NodeId::from("scene");
    let rect = shell.editor().artboard_rect(&scene).unwrap();
    let canvas = shell.canvas_rect().unwrap();
    let corner = shell.camera().world_to_screen(canvas, rect.min);
    pos2(corner.x + 12.0, corner.y - 11.0)
}

fn demo_harness() -> Harness<'static, Shell> {
    let session = SessionHandle::open(DEMO).unwrap();
    let renderer = Renderer::new(FontLibrary::bundled(), AssetLoader::default());
    harness(Shell::headless(Settings::default(), session, renderer))
}

fn scene_state(harness: &Harness<'_, Shell>) -> (String, f64, f64) {
    let document = harness.state().editor().document().clone();
    let node = document.get(&NodeId::from("scene")).unwrap().clone();
    let layer = node.layer().unwrap().clone();
    (node.name().to_owned(), layer.x, layer.y)
}

#[test]
fn double_clicking_a_scene_name_renames_it_in_one_undo_step() {
    let mut harness = demo_harness();
    let (old, x, y) = scene_state(&harness);
    let name = scene_name(&harness);
    double_click(&mut harness, name);
    assert!(harness.query_by_label("Scene name").is_some());
    // Typing goes into the field, not to the tools.
    type_keys(&mut harness, "Opening v2");
    assert_eq!(harness.state().tool(), Tool::Select);
    press(&mut harness, Key::Enter);
    assert!(harness.query_by_label("Scene name").is_none());
    assert_eq!(
        scene_state(&harness),
        ("Opening v2".to_owned(), x, y),
        "not moved"
    );
    // The layers panel says so at once.
    assert!(harness.query_by_label_contains("Opening v2").is_some());
    assert_eq!(
        harness.state().editor().undo_label().as_deref(),
        Some("Undo Rename scene")
    );
    harness.state_mut().editor_mut().undo().unwrap();
    harness.run();
    assert_eq!(scene_state(&harness).0, old);
}

#[test]
fn escape_cancels_a_scene_rename_and_keeps_the_selection() {
    let mut harness = demo_harness();
    let (old, ..) = scene_state(&harness);
    let name = scene_name(&harness);
    double_click(&mut harness, name);
    let selected = harness.state().editor().selection.ids().to_vec();
    assert!(!selected.is_empty(), "the first click selected the scene");
    type_keys(&mut harness, "Nope");
    press(&mut harness, Key::Escape);
    assert!(harness.query_by_label("Scene name").is_none());
    assert_eq!(scene_state(&harness).0, old);
    assert_eq!(
        harness.state().editor().selection.ids(),
        selected.as_slice()
    );
    assert_eq!(harness.state().editor().undo_label(), None);
    // An empty name keeps the old one too.
    let name = scene_name(&harness);
    double_click(&mut harness, name);
    harness.key_press(Key::Backspace);
    press(&mut harness, Key::Enter);
    assert_eq!(scene_state(&harness).0, old);
}

#[test]
fn a_drag_on_a_scene_name_still_moves_the_scene() {
    let mut harness = demo_harness();
    let (_, x, y) = scene_state(&harness);
    let from = scene_name(&harness);
    let to = from + vec2(60.0, 40.0);
    harness.hover_at(from);
    harness.drag_at(from);
    for step in 1..=4 {
        harness.hover_at(from + (to - from) * (step as f32 / 4.0));
        harness.run();
    }
    harness.drop_at(to);
    harness.run();
    let (_, moved_x, moved_y) = scene_state(&harness);
    assert!(moved_x > x && moved_y > y, "{x},{y} -> {moved_x},{moved_y}");
    assert!(harness.query_by_label("Scene name").is_none());
}

/// A file some other program wrote: another project's content under the
/// name of the file at `path`.
fn written_elsewhere(path: &Path, name: &str) {
    let mut document = moshionly_app::shell::new_document();
    document.name = name.to_owned();
    io::save(&document, path).unwrap();
}

#[test]
fn a_new_project_is_not_removed_once_something_else_wrote_to_its_file() {
    let desk = Desk::new("fresh-written");
    let mut harness = started(&desk, Vec::new(), None);
    let untitled = desk.projects().join("Untitled.moshi");
    let second = desk.projects().join("Untitled 2.moshi");

    shortcut(&mut harness, Modifiers::COMMAND, Key::N);
    assert_eq!(open_path(&harness), Some(untitled.clone()));
    // Another program (an agent started with `moshionly mcp --save`, a
    // second window) saves its work into the file. This window never sees
    // it: its project still looks untouched.
    written_elsewhere(&untitled, "Work from elsewhere");
    shortcut(&mut harness, Modifiers::COMMAND, Key::N);
    assert!(untitled.exists(), "not New's to remove");
    assert_eq!(io::load(&untitled).unwrap().name, "Work from elsewhere");
    assert!(harness.state().settings().recent.contains(&untitled));
    assert_eq!(open_path(&harness), Some(second.clone()));

    // Quitting does not remove it either, while the new one goes.
    written_elsewhere(&second, "More work from elsewhere");
    harness.state_mut().prepare_to_quit();
    assert!(second.exists());
    assert_eq!(io::load(&second).unwrap().name, "More work from elsewhere");
}

#[test]
fn an_untouched_new_project_is_removed_when_another_is_opened_from_home() {
    let desk = Desk::new("fresh-open");
    let teaser = desk.project(&desk.projects().join("Teaser.moshi"), 60);
    let mut harness = started(&desk, Vec::new(), None);
    let untitled = desk.projects().join("Untitled.moshi");

    shortcut(&mut harness, Modifiers::COMMAND, Key::N);
    assert!(untitled.exists());
    harness.state_mut().go_home();
    harness.run();
    // Home lists it while it is open; opening another project clears it
    // away, and out of the recent list.
    assert!(names(&harness).contains(&"Untitled".to_owned()));
    click_card(&mut harness, "Teaser");
    assert_eq!(open_path(&harness), Some(teaser.clone()));
    assert!(!untitled.exists(), "an untouched new project must go");
    assert!(!harness.state().settings().recent.contains(&untitled));

    // Opening the same file again keeps it: it is the project in the window.
    shortcut(&mut harness, Modifiers::COMMAND, Key::N);
    assert!(untitled.exists());
    harness.state_mut().open_path(&untitled);
    harness.run();
    assert_eq!(open_path(&harness), Some(untitled.clone()));
    assert!(untitled.exists(), "it was opened again, not left");
    harness.state_mut().open_path(&teaser);
    harness.run();
    assert!(untitled.exists(), "and is no longer New's to remove");
}

#[test]
fn saving_a_new_project_as_another_file_clears_away_the_empty_one() {
    let desk = Desk::new("fresh-save-as");
    let untitled = desk.projects().join("Untitled.moshi");
    let teaser = desk.projects().join("Teaser.moshi");
    let outside = desk.root.join("Desktop/Logo.moshi");
    std::fs::create_dir_all(desk.root.join("Desktop")).unwrap();
    let save_as = Modifiers::COMMAND | Modifiers::SHIFT;

    // Changed, then saved as another file in the same folder.
    let chooser = Chooser::default();
    let mut harness = started_choosing(&desk, &chooser);
    shortcut(&mut harness, Modifiers::COMMAND, Key::N);
    change(&mut harness);
    *chooser.save.lock().unwrap() = Some(teaser.clone());
    shortcut(&mut harness, save_as, Key::S);
    assert_eq!(open_path(&harness), Some(teaser.clone()));
    assert!(teaser.exists());
    assert!(!untitled.exists(), "the empty Untitled stayed behind");
    assert!(!harness.state().settings().recent.contains(&untitled));
    harness.state_mut().go_home();
    harness.run();
    assert_eq!(names(&harness), ["Teaser"]);

    // Not changed at all, saved as a file elsewhere.
    shortcut(&mut harness, Modifiers::COMMAND, Key::N);
    assert!(untitled.exists());
    *chooser.save.lock().unwrap() = Some(outside.clone());
    shortcut(&mut harness, save_as, Key::S);
    assert_eq!(open_path(&harness), Some(outside.clone()));
    assert!(outside.exists());
    assert!(!untitled.exists());

    // Saved with Save first: the file holds the person's work, and stays.
    shortcut(&mut harness, Modifiers::COMMAND, Key::N);
    change(&mut harness);
    shortcut(&mut harness, Modifiers::COMMAND, Key::S);
    *chooser.save.lock().unwrap() = Some(desk.root.join("Desktop/Copy.moshi"));
    shortcut(&mut harness, save_as, Key::S);
    assert!(untitled.exists(), "it holds work the person saved");
    assert!(
        std::fs::read_to_string(&untitled)
            .unwrap()
            .contains("336699")
    );
    // A file something else wrote to is not New's to remove either.
    harness.state_mut().open_path(&teaser);
    shortcut(&mut harness, Modifiers::COMMAND, Key::N);
    let second = desk.projects().join("Untitled 2.moshi");
    assert_eq!(open_path(&harness), Some(second.clone()));
    written_elsewhere(&second, "Work from elsewhere");
    *chooser.save.lock().unwrap() = Some(desk.root.join("Desktop/Other.moshi"));
    shortcut(&mut harness, save_as, Key::S);
    assert!(second.exists(), "another program's work stays");
}

#[test]
fn saving_a_new_project_as_its_own_file_keeps_it() {
    let desk = Desk::new("fresh-same");
    let untitled = desk.projects().join("Untitled.moshi");
    let chooser = Chooser::default();
    let mut harness = started_choosing(&desk, &chooser);
    shortcut(&mut harness, Modifiers::COMMAND, Key::N);
    change(&mut harness);
    *chooser.save.lock().unwrap() = Some(untitled.clone());
    shortcut(&mut harness, Modifiers::COMMAND | Modifiers::SHIFT, Key::S);
    assert_eq!(open_path(&harness), Some(untitled.clone()));
    assert!(untitled.exists());
    shortcut(&mut harness, Modifiers::COMMAND, Key::N);
    assert!(untitled.exists(), "it was saved, and is the person's now");
}

#[test]
fn duplicating_the_open_project_copies_what_is_in_the_window() {
    let desk = Desk::new("duplicate-open");
    let teaser = desk.project(&desk.projects().join("Teaser.moshi"), 60);
    let other = desk.project(&desk.projects().join("Logo.moshi"), 120);
    let mut harness = started(&desk, Vec::new(), Some(&teaser));
    change(&mut harness);
    harness.state_mut().go_home();
    harness.run();

    card_menu(&mut harness, "Teaser", "Duplicate");
    let copy = desk.projects().join("Teaser 2.moshi");
    assert!(
        std::fs::read_to_string(&copy).unwrap().contains("336699"),
        "the copy lost the unsaved change"
    );
    // The file of the open project stays as it was, and so does the window.
    assert!(!std::fs::read_to_string(&teaser).unwrap().contains("336699"));
    assert!(harness.state().editor().has_unsaved_changes());
    assert_eq!(open_path(&harness), Some(teaser));
    // A project that is not open is copied from its file.
    card_menu(&mut harness, "Logo", "Duplicate");
    assert!(desk.projects().join("Logo 2.moshi").exists());
    assert!(!std::fs::read_to_string(other).unwrap().contains("336699"));
    assert_eq!(names(&harness).len(), 4);
}

#[test]
fn the_project_name_field_does_not_outlive_its_project() {
    let desk = Desk::new("field-top-bar");
    let teaser = desk.project(&desk.projects().join("Teaser.moshi"), 60);
    let logo = desk.project(&desk.projects().join("Logo.moshi"), 120);
    let chooser = Chooser::default();
    let mut shell = shell(&desk, Vec::new());
    shell.set_dialogs(Box::new(chooser.clone()));
    shell.start(Some(&teaser));
    let mut harness = harness(shell);

    // New, with the field open: the new project's name is its own.
    harness.state_mut().start_project_rename();
    harness.run();
    type_keys(&mut harness, "Zed");
    shortcut(&mut harness, Modifiers::COMMAND, Key::N);
    assert!(!harness.state().is_renaming_project());
    assert!(harness.query_by_label("Project name").is_none());
    press(&mut harness, Key::Enter);
    assert_eq!(harness.state().project_name(), "Untitled");
    assert!(desk.projects().join("Untitled.moshi").exists());
    assert!(!desk.projects().join("Zed.moshi").exists());

    // Open, with the field open: the project opened keeps its file name.
    harness.state_mut().start_project_rename();
    harness.run();
    type_keys(&mut harness, "Zed");
    *chooser.open.lock().unwrap() = Some(logo.clone());
    shortcut(&mut harness, Modifiers::COMMAND, Key::O);
    assert_eq!(open_path(&harness), Some(logo.clone()));
    assert!(!harness.state().is_renaming_project());
    press(&mut harness, Key::Enter);
    assert!(logo.exists());
    assert!(!desk.projects().join("Zed.moshi").exists());
    assert_eq!(harness.state().project_name(), "Logo");
}

#[test]
fn a_scene_name_field_does_not_outlive_its_document_or_its_scene() {
    // New with the field open: Escape still deselects in the new project.
    let mut harness = demo_harness();
    let name = scene_name(&harness);
    double_click(&mut harness, name);
    assert!(harness.query_by_label("Scene name").is_some());
    shortcut(&mut harness, Modifiers::COMMAND, Key::N);
    assert!(harness.query_by_label("Scene name").is_none());
    assert!(!harness.state().is_renaming_scene());
    let scene = harness.state().editor().document().artboards()[0].clone();
    harness.state_mut().editor_mut().selection.select(scene);
    harness.run();
    press(&mut harness, Key::Escape);
    assert!(
        harness.state().editor().selection.ids().is_empty(),
        "Escape was swallowed by a field that is not there"
    );

    // The scene deleted while its field is open, with another scene to go on
    // with.
    let mut harness = demo_harness();
    let shell = harness.state_mut();
    let document = shell.editor().document().clone();
    let (second, edits) =
        moshionly_core::build::add_artboard(&document, "Scene 2", 400.0, 300.0).unwrap();
    shell.editor_mut().apply("Add scene", &edits).unwrap();
    harness.run();
    let name = scene_name(&harness);
    double_click(&mut harness, name);
    assert!(harness.query_by_label("Scene name").is_some());
    let shell = harness.state_mut();
    let document = shell.editor().document().clone();
    let edits = moshionly_core::build::remove(&document, &[NodeId::from("scene")]);
    shell.editor_mut().apply("Delete scene", &edits).unwrap();
    harness.run();
    assert!(harness.query_by_label("Scene name").is_none());
    assert!(!harness.state().is_renaming_scene());
    harness.state_mut().editor_mut().selection.select(second);
    harness.run();
    press(&mut harness, Key::Escape);
    assert!(
        harness.state().editor().selection.ids().is_empty(),
        "Escape was swallowed by a field for a scene that is gone"
    );
}

#[test]
fn a_cards_name_field_does_not_outlive_its_list() {
    let desk = Desk::new("field-card");
    let teaser = desk.project(&desk.projects().join("Teaser.moshi"), 60);
    let logo = desk.project(&desk.projects().join("Logo.moshi"), 120);
    let mut harness = started(&desk, Vec::new(), None);

    // New with the field open, then back to Home.
    card_menu(&mut harness, "Teaser", "Rename");
    assert!(harness.query_by_label("Project name").is_some());
    shortcut(&mut harness, Modifiers::COMMAND, Key::N);
    assert!(!harness.state().is_home_showing());
    assert!(!harness.state().is_renaming_card(), "closed with Home");
    harness.state_mut().go_home();
    harness.run();
    assert!(harness.query_by_label("Project name").is_none());

    // A name that was refused leaves the field open; opening another
    // project does not bring it back.
    card_menu(&mut harness, "Teaser", "Rename");
    shortcut(&mut harness, Modifiers::COMMAND, Key::A);
    type_keys(&mut harness, "Logo");
    press(&mut harness, Key::Enter);
    assert!(harness.query_by_label("Project name").is_some());
    click_card(&mut harness, "Logo");
    assert_eq!(open_path(&harness), Some(logo.clone()));
    assert!(!harness.state().is_renaming_card());
    harness.state_mut().go_home();
    harness.run();
    assert!(harness.query_by_label("Project name").is_none());

    // The file deleted meanwhile: Escape is not held up by a field that
    // cannot be seen.
    card_menu(&mut harness, "Teaser", "Rename");
    shortcut(&mut harness, Modifiers::COMMAND, Key::N);
    std::fs::remove_file(&teaser).unwrap();
    harness.state_mut().go_home();
    harness.run();
    press(&mut harness, Key::Escape);
    assert!(!harness.state().is_home_showing(), "Escape went back");

    // The list made again, by anything: no field on a card that may be gone.
    harness.state_mut().go_home();
    harness.run();
    card_menu(&mut harness, "Logo", "Rename");
    assert!(harness.query_by_label("Project name").is_some());
    harness
        .state_mut()
        .home_action(HomeAction::Duplicate(logo.clone()));
    harness.run();
    assert!(harness.query_by_label("Project name").is_none());

    // Back to the project, and Home again.
    card_menu(&mut harness, "Logo", "Rename");
    assert!(harness.state().is_renaming_card());
    harness.state_mut().leave_home();
    assert!(!harness.state().is_renaming_card(), "closed with Back");
    harness.state_mut().go_home();
    harness.run();
    assert!(harness.query_by_label("Project name").is_none());
}

#[test]
fn going_home_closes_the_name_fields_of_the_editor() {
    let desk = Desk::new("field-go-home");
    let teaser = desk.project(&desk.projects().join("Teaser.moshi"), 60);
    let mut harness = started(&desk, Vec::new(), Some(&teaser));
    harness.state_mut().start_project_rename();
    harness.run();
    harness.state_mut().go_home();
    assert!(!harness.state().is_renaming_project());

    let mut harness = demo_harness();
    let name = scene_name(&harness);
    double_click(&mut harness, name);
    assert!(harness.state().is_renaming_scene());
    harness.state_mut().go_home();
    assert!(!harness.state().is_renaming_scene());
}

#[test]
fn a_card_shows_the_name_the_editor_shows() {
    let desk = Desk::new("card-names");
    let file = desk.named_project(&desk.projects().join("Untitled.moshi"), "Brand motion", 60);
    let mut harness = started(&desk, Vec::new(), Some(&file));
    assert_eq!(harness.state().project_name(), "Brand motion");
    harness.state_mut().go_home();
    harness.run();
    let ctx = harness.ctx.clone();
    assert!(
        harness
            .state_mut()
            .wait_for_home_pictures(&ctx, Duration::from_secs(60))
    );
    harness.run();
    // The card, its screen reader name and the way back say one name.
    assert!(
        harness
            .query_by_label_contains("Brand motion, edited")
            .is_some()
    );
    assert!(harness.query_by_label("Back to Brand motion").is_some());
    assert!(
        harness
            .query_by_label_contains("Untitled, edited")
            .is_none()
    );

    // It is found by that name, and by its file's.
    harness.get_by_label("Search projects").click();
    harness.run();
    type_keys(&mut harness, "brand");
    assert!(
        harness
            .query_by_label_contains("Brand motion, edited")
            .is_some()
    );
    shortcut(&mut harness, Modifiers::COMMAND, Key::A);
    type_keys(&mut harness, "untitled");
    assert!(
        harness
            .query_by_label_contains("Brand motion, edited")
            .is_some()
    );
    shortcut(&mut harness, Modifiers::COMMAND, Key::A);
    type_keys(&mut harness, "zzz");
    assert!(harness.query_by_label_contains(", edited").is_none());
    shortcut(&mut harness, Modifiers::COMMAND, Key::A);
    press(&mut harness, Key::Backspace);

    // Renaming starts from the name on the card. Typing the file's name
    // is a change: it makes the name inside the file the same.
    card_menu(&mut harness, "Brand motion", "Rename");
    assert_eq!(
        harness.get_by_label("Project name").value().as_deref(),
        Some("Brand motion")
    );
    shortcut(&mut harness, Modifiers::COMMAND, Key::A);
    type_keys(&mut harness, "Untitled");
    press(&mut harness, Key::Enter);
    assert!(!harness.state().is_renaming_card());
    assert_eq!(io::load(&file).unwrap().name, "Untitled");
    assert_eq!(harness.state().project_name(), "Untitled");
    assert!(
        harness
            .query_by_label_contains("Untitled, edited")
            .is_some()
    );
}

#[test]
fn undo_and_redo_stay_put_while_the_project_name_is_typed() {
    let desk = Desk::new("top-bar-width");
    let teaser = desk.project(&desk.projects().join("Teaser.moshi"), 60);
    let mut harness = started(&desk, Vec::new(), Some(&teaser));
    change(&mut harness);
    let undo_at =
        |harness: &Harness<'_, Shell>| harness.get_by_label_contains("Undo").rect().left();

    harness.state_mut().start_project_rename();
    harness.run();
    let opened = undo_at(&harness);
    // A long name, a letter at a time.
    let mut seen = vec![opened];
    for _ in 0..30 {
        type_keys(&mut harness, "w");
        seen.push(undo_at(&harness));
    }
    assert!(
        seen.windows(2).all(|pair| pair[1] >= pair[0]),
        "the field shrank: {seen:?}"
    );
    let mut steps = seen.clone();
    steps.dedup();
    assert!(
        steps.len() <= 4,
        "undo moved with the letters, in {} places: {seen:?}",
        steps.len()
    );
    // Deleting the letters does not move it back and forth.
    let widest = undo_at(&harness);
    for _ in 0..30 {
        press(&mut harness, Key::Backspace);
        assert_eq!(undo_at(&harness), widest);
    }
}

/// The refusals' sentences, as the person is told them.
const CLASH: &str = "Another project in this folder is already called “P1”.";
const EMPTY: &str = "Type a name for the project.";
const CHARACTERS: &str = "A name can’t have / \\ : * ? \" < > or | in it.";
const DOT: &str = "A name can’t start with a dot.";

#[test]
fn a_refused_name_says_why_under_the_field_in_words_a_screen_reader_reads() {
    let desk = Desk::new("note-words");
    let teaser = desk.project(&desk.projects().join("Teaser.moshi"), 60);
    desk.project(&desk.projects().join("P1.moshi"), 120);
    let mut harness = started(&desk, Vec::new(), Some(&teaser));

    // In the top bar.
    harness.state_mut().start_project_rename();
    harness.run();
    assert!(
        harness.query_by_label(EMPTY).is_none(),
        "nothing refused yet"
    );
    for (typed, said) in [("a/b", CHARACTERS), (".x", DOT), ("p1", CLASH)] {
        shortcut(&mut harness, Modifiers::COMMAND, Key::A);
        type_keys(&mut harness, typed);
        press(&mut harness, Key::Enter);
        // "p1" is the same name as "P1" to a file system that ignores case,
        // and a name of its own to one that does not: only say what holds.
        if typed != "p1" || harness.query_by_label(CLASH).is_some() {
            assert!(harness.query_by_label(said).is_some(), "{typed:?}: {said}");
        }
    }
    shortcut(&mut harness, Modifiers::COMMAND, Key::A);
    harness.key_press(Key::Backspace);
    press(&mut harness, Key::Enter);
    assert!(harness.query_by_label(EMPTY).is_some());
    // Typing on takes the note away again.
    type_keys(&mut harness, "Fine");
    assert!(harness.query_by_label(EMPTY).is_none());
    press(&mut harness, Key::Escape);

    // On a card.
    harness.state_mut().go_home();
    harness.run();
    card_menu(&mut harness, "Teaser", "Rename");
    shortcut(&mut harness, Modifiers::COMMAND, Key::A);
    type_keys(&mut harness, "P1");
    press(&mut harness, Key::Enter);
    assert!(harness.query_by_label(CLASH).is_some());
    shortcut(&mut harness, Modifiers::COMMAND, Key::A);
    type_keys(&mut harness, "a/b");
    press(&mut harness, Key::Enter);
    assert!(harness.query_by_label(CHARACTERS).is_some());
    assert!(harness.query_by_label(CLASH).is_none());
}

#[test]
fn a_refused_name_wraps_inside_its_card_and_the_window() {
    for size in [vec2(1440.0, 900.0), vec2(960.0, 600.0)] {
        let desk = Desk::new("note-box");
        for n in 1..=7 {
            desk.project(&desk.projects().join(format!("P{n}.moshi")), n * 10);
        }
        let mut harness = harness_sized(
            {
                let mut shell = shell(&desk, Vec::new());
                shell.start(None);
                shell
            },
            size,
        );
        // The card furthest to the right in the first row.
        let mut cards: Vec<(String, egui::Rect)> = (1..=7)
            .map(|n| {
                let name = format!("P{n}");
                let rect = harness
                    .get_by_label_contains(&format!("{name}, edited"))
                    .rect();
                (name, rect)
            })
            .collect();
        let first_row = cards[0].1.top();
        cards.retain(|(_, rect)| rect.top() == first_row);
        let (name, card) = cards
            .iter()
            .max_by(|a, b| a.1.left().total_cmp(&b.1.left()))
            .unwrap()
            .clone();
        assert!(cards.len() >= 3, "{size:?}: {} cards in a row", cards.len());

        let other = if name == "P1" { "P2" } else { "P1" };
        card_menu(&mut harness, &name, "Rename");
        shortcut(&mut harness, Modifiers::COMMAND, Key::A);
        type_keys(&mut harness, other);
        press(&mut harness, Key::Enter);
        let said = format!("Another project in this folder is already called “{other}”.");
        let note = harness.get_by_label(&said).rect();
        assert!(
            note.right() <= card.right() + 0.5,
            "{size:?}: {note:?} past {card:?}"
        );
        assert!(
            note.right() <= size.x,
            "{size:?}: past the window: {note:?}"
        );
        assert!(note.left() >= 0.0);
        // Words wrapped within that width, as lines under one another: the
        // sentence is longer than the card is wide.
        assert!(note.height() > 45.0, "{size:?}: not wrapped: {note:?}");
    }
}

/// Rests the pointer on the card of `name` until its tooltip shows.
fn hover_card(harness: &mut Harness<'_, Shell>, name: &str) {
    harness
        .get_by_label_contains(&format!("{name}, edited"))
        .hover();
    harness.run_steps(60);
}

#[test]
fn a_card_with_no_picture_says_why_on_hover_in_plain_words() {
    let desk = Desk::new("no-preview");
    desk.project(&desk.projects().join("Fine.moshi"), 10);
    let broken = desk.projects().join("Broken.moshi");
    std::fs::write(&broken, "not a project").unwrap();
    desk.age(&broken, 20);
    // A project that opens, with nothing to draw yet: no scenes.
    let empty = desk.projects().join("Empty.moshi");
    io::save(&moshionly_core::Document::new("Empty"), &empty).unwrap();
    desk.age(&empty, 30);
    let mut harness = started(&desk, Vec::new(), None);
    let ctx = harness.ctx.clone();
    assert!(
        harness
            .state_mut()
            .wait_for_home_pictures(&ctx, Duration::from_secs(60))
    );
    harness.run();

    hover_card(&mut harness, "Broken");
    assert!(
        harness
            .query_by_label("No preview: it is not a Moshionly project.")
            .is_some()
    );
    // The project with no scenes can be opened, and does not say it cannot.
    hover_card(&mut harness, "Empty");
    assert!(
        harness
            .query_by_label("No preview: it has no scenes yet.")
            .is_some()
    );
    assert!(harness.query_by_label_contains("can’t be opened").is_none());
    // A card with a picture has nothing to say.
    hover_card(&mut harness, "Fine");
    assert!(harness.query_by_label_contains("No preview").is_none());

    click_card(&mut harness, "Empty");
    assert_eq!(open_path(&harness), Some(empty));
}

/// Which of `labels` has the keyboard focus, if one does.
fn focused_of<'a>(harness: &Harness<'_, Shell>, labels: &[&'a str]) -> Option<&'a str> {
    labels.iter().copied().find(|label| {
        harness
            .query_all_by_label_contains(label)
            .any(|node| node.is_focused())
    })
}

#[test]
fn tab_goes_along_home_as_it_is_drawn() {
    let desk = Desk::new("tab-order");
    let teaser = desk.project(&desk.projects().join("Teaser.moshi"), 60);
    let mut harness = started(&desk, Vec::new(), Some(&teaser));
    harness.state_mut().go_home();
    harness.run();
    let in_order = [
        "Back to Teaser",
        "Search projects",
        "Open…",
        "New project",
        "Teaser, edited",
    ];
    // Drawn from left to right in that order.
    let lefts: Vec<f32> = in_order[..4]
        .iter()
        .map(|label| harness.get_by_label_contains(label).rect().left())
        .collect();
    assert!(lefts.windows(2).all(|pair| pair[0] < pair[1]), "{lefts:?}");
    // And Tab goes the same way.
    for expected in in_order {
        press(&mut harness, Key::Tab);
        assert_eq!(focused_of(&harness, &in_order), Some(expected));
    }
}

/// A click at `at`, away from anything that takes it.
fn click_at(harness: &mut Harness<'_, Shell>, at: Pos2) {
    harness.hover_at(at);
    harness.step();
    for pressed in [true, false] {
        harness.event(Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        });
        harness.step();
    }
    harness.run();
}

/// An empty spot in the bar along the top of the window, between what is on
/// its left and its right.
fn empty_spot(harness: &Harness<'_, Shell>) -> Pos2 {
    pos2(harness.ctx.content_rect().center().x, 14.0)
}

#[test]
fn clicking_elsewhere_applies_a_name() {
    // A scene's, as one undo step.
    let mut harness = demo_harness();
    let name = scene_name(&harness);
    double_click(&mut harness, name);
    assert!(harness.query_by_label("Scene name").is_some());
    type_keys(&mut harness, "Opening v2");
    let spot = empty_spot(&harness);
    click_at(&mut harness, spot);
    assert!(harness.query_by_label("Scene name").is_none());
    assert_eq!(scene_state(&harness).0, "Opening v2");
    assert_eq!(
        harness.state().editor().undo_label().as_deref(),
        Some("Undo Rename scene")
    );

    // The project's, in the top bar.
    let desk = Desk::new("click-away");
    let teaser = desk.project(&desk.projects().join("Teaser.moshi"), 60);
    let logo = desk.project(&desk.projects().join("Logo.moshi"), 120);
    let mut harness = started(&desk, Vec::new(), Some(&teaser));
    harness.state_mut().start_project_rename();
    harness.run();
    type_keys(&mut harness, "Launch");
    let spot = empty_spot(&harness);
    click_at(&mut harness, spot);
    assert!(!harness.state().is_renaming_project());
    assert!(desk.projects().join("Launch.moshi").exists());
    assert!(!teaser.exists());
    assert_eq!(harness.state().project_name(), "Launch");

    // A card's, on Home.
    harness.state_mut().go_home();
    harness.run();
    card_menu(&mut harness, "Logo", "Rename");
    type_keys(&mut harness, "Sting");
    let spot = empty_spot(&harness);
    click_at(&mut harness, spot);
    assert!(!harness.state().is_renaming_card());
    assert!(desk.projects().join("Sting.moshi").exists());
    assert!(!logo.exists());
}

#[test]
fn the_typed_path_of_a_project_with_no_file_starts_in_the_projects_folder() {
    let desk = Desk::new("typed-base");
    let teaser = desk.project(&desk.projects().join("Teaser.moshi"), 60);
    let chooser = Chooser {
        unavailable: true,
        ..Chooser::default()
    };
    let mut harness = started_choosing(&desk, &chooser);
    assert_eq!(open_path(&harness), None);

    // Save As (which Home has no key for) offers a path in the Projects
    // folder.
    assert!(!harness.state_mut().save_as());
    harness.run();
    let offered = harness.get_by_label("Path").value().unwrap_or_default();
    assert_eq!(
        PathBuf::from(&offered),
        desk.projects().join("Untitled.moshi"),
        "{offered}"
    );
    harness.get_by_label("Cancel").click();
    harness.run();

    // And a name typed without a folder is a project there.
    shortcut(&mut harness, Modifiers::COMMAND, Key::O);
    harness.get_by_label("Path").click();
    harness.run();
    type_keys(&mut harness, "Teaser.moshi");
    harness.get_all_by_label("Open").last().unwrap().click();
    harness.run();
    assert_eq!(open_path(&harness), Some(teaser));
}

#[test]
fn the_more_button_opens_the_cards_menu_by_mouse_and_by_keyboard() {
    let desk = Desk::new("more-button");
    desk.project(&desk.projects().join("Teaser.moshi"), 60);
    let mut harness = started(&desk, Vec::new(), None);
    let more = "More options for Teaser";

    // By mouse: the pointer on the card, then a click on the button.
    harness.get_by_label_contains("Teaser, edited").hover();
    harness.run();
    harness.get_by_label(more).click();
    harness.run();
    assert!(harness.query_by_label("Duplicate").is_some(), "no menu");
    harness.get_by_label("Duplicate").click();
    harness.run();
    assert!(desk.projects().join("Teaser 2.moshi").exists());

    // By keyboard: arrows to the first card (the copy, now the newest),
    // which shows the button; Tab to it, Enter opens the menu.
    let more = "More options for Teaser 2";
    harness.hover_at(pos2(2.0, 2.0));
    harness.run();
    press(&mut harness, Key::ArrowRight);
    assert!(
        harness
            .get_by_label_contains("Teaser 2, edited")
            .is_focused()
    );
    press(&mut harness, Key::Tab);
    assert!(harness.get_by_label(more).is_focused());
    press(&mut harness, Key::Enter);
    assert!(harness.query_by_label("Rename").is_some(), "no menu");
}
