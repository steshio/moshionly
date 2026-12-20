//! The Actions panel: the tile at the end of the tool bar, ⌘P and ⌘K, the
//! categories and the search, the check marks, the recent projects, and the
//! keys that belong to the panel while it is open. Driven the way a person
//! would, without a window.

use std::path::PathBuf;

use egui::{Id, Key, Modifiers, Rect, pos2, vec2};
use egui_kittest::{
    Harness,
    kittest::{NodeT as _, Queryable as _},
};
use moshionly_agent::SessionHandle;
use moshionly_app::{
    commands::{Category, CommandId},
    settings::Settings,
    shell::{LayoutStyle, Shell, Tool},
    theme::{self, ThemeMode},
};
use moshionly_core::NodeId;
use moshionly_render::{AssetLoader, FontLibrary, Renderer};

/// The demo project that comes with the engine.
const DEMO: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../moshionly-core/examples/demo.moshi"
);

/// What the search field says while it is empty.
const SEARCH: &str = "Search actions…";

/// The editor on the demo project in a 1440 by 900 window.
fn harness() -> Harness<'static, Shell> {
    harness_with(Settings::default(), vec2(1440.0, 900.0))
}

/// The editor on the demo project with these settings, in a window of
/// `size`.
fn harness_with(settings: Settings, size: egui::Vec2) -> Harness<'static, Shell> {
    let session = SessionHandle::open(DEMO).expect("the demo opens");
    let renderer = Renderer::new(FontLibrary::bundled(), AssetLoader::default());
    let shell = Shell::headless(settings, session, renderer);
    let mut harness = Harness::builder()
        .with_size(size)
        .with_step_dt(1.0 / 60.0)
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

fn is_open(harness: &mut Harness<'_, Shell>) -> bool {
    harness.state_mut().actions_mut().is_open()
}

/// Presses ⌘P, or the other key with ⌘ on it.
fn command(harness: &mut Harness<'_, Shell>, key: Key) {
    harness.key_press_modifiers(Modifiers::COMMAND, key);
    harness.run();
}

/// Opens the panel with the key a person would use.
fn open(harness: &mut Harness<'_, Shell>) {
    command(harness, Key::P);
    assert!(is_open(harness), "⌘P did not open the Actions panel");
}

/// Types into the search field as a person would.
fn search(harness: &mut Harness<'_, Shell>, text: &str) {
    harness.get_by_label(SEARCH).type_text(text);
    harness.run();
}

/// The line or category called `label` in the panel, if there is one. The
/// window has buttons of the same names (Undo, Loop playback) elsewhere.
fn in_panel<'h>(harness: &'h Harness<'_, Shell>, label: &'h str) -> Option<egui_kittest::Node<'h>> {
    let panel = panel_rect(harness);
    harness
        .query_all_by_label(label)
        .find(|node| panel.contains(node.rect().center()))
}

/// [`in_panel`] for a line that has to be there.
fn line<'h>(harness: &'h Harness<'_, Shell>, label: &'h str) -> egui_kittest::Node<'h> {
    in_panel(harness, label).unwrap_or_else(|| panic!("no {label} in the panel"))
}

/// Moves the pointer onto the category called `label` and rests there.
fn category(harness: &mut Harness<'_, Shell>, label: &str) {
    let at = line(harness, label).rect().center();
    harness.hover_at(at);
    // A tooltip left from the line the pointer was on asks for frames.
    harness.run_steps(5);
}

/// Clicks the line called `label`.
fn choose(harness: &mut Harness<'_, Shell>, label: &str) {
    let at = line(harness, label).rect().center();
    harness.hover_at(at);
    harness.drag_at(at);
    harness.drop_at(at);
    harness.run();
}

/// The names of the lines the open page of the panel has, found by scrolling
/// from its top to its bottom: a page longer than the panel is cut, and what
/// is cut off is not on screen.
fn page_labels(harness: &mut Harness<'_, Shell>) -> Vec<String> {
    let panel = panel_rect(harness);
    harness.hover_at(pos2(panel.right() - 40.0, panel.center().y));
    harness.run_steps(4);
    let mut seen = Vec::new();
    for _ in 0..8 {
        for node in harness.query_all_by_role(egui::accesskit::Role::Button) {
            if let Some(label) = node.accesskit_node().label()
                && panel.contains(node.rect().center())
            {
                seen.push(label.to_string());
            }
        }
        harness.event(egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: vec2(0.0, -250.0),
            phase: egui::TouchPhase::Move,
            modifiers: Modifiers::NONE,
            source: egui::MouseWheelSource::Wheel,
        });
        // The pointer rests on a line: its tooltip keeps asking for frames.
        harness.run_steps(4);
    }
    seen
}

/// Whether the line called `label` has its check mark.
fn checked(harness: &Harness<'_, Shell>, label: &str) -> bool {
    line(harness, label)
        .accesskit_node()
        .toggled()
        .unwrap_or_else(|| panic!("{label} has no check mark to show"))
        == egui::accesskit::Toggled::True
}

/// Where the panel is, as drawn in the last frame.
fn panel_rect(harness: &Harness<'_, Shell>) -> Rect {
    harness
        .ctx
        .memory(|memory| memory.area_rect(Id::unique("moshionly-actions-panel")))
        .expect("the panel has been drawn")
}

/// The tool bar, from the left edge of its first tile to the right edge of
/// its last, with the padding around the tiles.
fn tool_bar(harness: &Harness<'_, Shell>) -> Rect {
    harness
        .get_by_label("Select")
        .rect()
        .union(harness.get_by_label("Actions").rect())
        .expand(8.0)
}

#[test]
fn the_tile_opens_the_panel_above_the_bar_inside_the_window() {
    for layout in LayoutStyle::ALL {
        let mut harness = harness_with(
            Settings {
                layout,
                ..Settings::default()
            },
            vec2(1440.0, 900.0),
        );
        let bar = tool_bar(&harness);
        harness.get_by_label("Actions").click();
        harness.run();
        assert!(is_open(&mut harness), "{layout:?}");
        // The search field has the keyboard at once.
        harness.get_by_label(SEARCH);
        assert!(
            harness.get_by_label(SEARCH).is_focused(),
            "{layout:?}: no focus"
        );

        let panel = panel_rect(&harness);
        let window = harness.ctx.content_rect();
        assert!(window.contains_rect(panel), "{layout:?}: {panel:?}");
        // Just above the bar, never over it, and centred on it.
        assert!(panel.bottom() <= bar.top(), "{layout:?}: {panel:?}");
        assert!(panel.bottom() >= bar.top() - 12.0, "{layout:?}: {panel:?}");
        assert!(
            (panel.center().x - bar.center().x).abs() < 1.0,
            "{layout:?}: {panel:?} over {bar:?}"
        );
        // Wide enough for the two columns.
        assert!(panel.width() >= 128.0 + 288.0, "{layout:?}: {panel:?}");

        // The tile is no tool: the active tool is as it was.
        assert_eq!(harness.state().tool(), Tool::Select, "{layout:?}");

        // A click on the tile, which the panel covers, closes it again.
        harness.get_by_label("Actions").click();
        harness.run();
        assert!(!is_open(&mut harness), "{layout:?}");
        assert_eq!(harness.state().tool(), Tool::Select, "{layout:?}");
    }
}

#[test]
fn command_p_opens_and_closes_it_and_never_picks_the_pen() {
    let mut harness = harness();
    open(&mut harness);
    assert_eq!(harness.state().tool(), Tool::Select, "⌘P is not P");
    command(&mut harness, Key::P);
    assert!(!is_open(&mut harness));
    assert_eq!(harness.state().tool(), Tool::Select);
}

#[test]
fn command_k_opens_it_too() {
    let mut harness = harness();
    command(&mut harness, Key::K);
    assert!(is_open(&mut harness));
    command(&mut harness, Key::K);
    assert!(!is_open(&mut harness));
}

#[test]
fn p_alone_picks_the_pen_but_a_p_typed_in_the_search_is_a_letter() {
    let mut harness = harness();
    harness.key_press(Key::P);
    harness.run();
    assert_eq!(harness.state().tool(), Tool::Pen);
    harness.key_press(Key::V);
    harness.run();
    assert_eq!(harness.state().tool(), Tool::Select);

    open(&mut harness);
    search(&mut harness, "p");
    harness.key_press(Key::P);
    harness.run();
    assert_eq!(harness.state_mut().actions_mut().query(), "p");
    assert_eq!(harness.state().tool(), Tool::Select, "no Pen from typing");
    // Closed again, the key picks the Pen as before.
    command(&mut harness, Key::P);
    assert!(!is_open(&mut harness));
    harness.key_press(Key::P);
    harness.run();
    assert_eq!(harness.state().tool(), Tool::Pen);
}

#[test]
fn what_is_typed_while_it_is_open_runs_no_shortcut() {
    let mut harness = harness();
    let looping = harness.state().is_looping();
    open(&mut harness);
    // Every key that means something to the editor on its own.
    search(&mut harness, "vroptasim.,l< !");
    assert!(is_open(&mut harness));
    assert_eq!(harness.state().tool(), Tool::Select);
    assert_eq!(harness.state().is_looping(), looping);
    assert_eq!(harness.state().editor().playhead(), 0.0);
}

#[test]
fn a_command_chosen_from_a_category_runs_and_closes_the_panel() {
    let mut harness = harness();
    assert_eq!(harness.state().settings().layout, LayoutStyle::Docked);
    open(&mut harness);
    category(&mut harness, "View");
    choose(&mut harness, "Layout: floating panels");
    assert_eq!(harness.state().settings().layout, LayoutStyle::Floating);
    assert!(!is_open(&mut harness), "choosing a line closes the panel");
}

#[test]
fn a_typed_search_finds_a_command_of_another_category_and_enter_runs_it() {
    let mut harness = harness();
    open(&mut harness);
    // It opened on File; the theme is under View.
    assert_eq!(harness.state_mut().actions_mut().category(), Category::File);
    search(&mut harness, "theme dark");
    harness.key_press(Key::Enter);
    harness.run();
    assert_eq!(harness.state().settings().theme, ThemeMode::Dark);
    assert!(!is_open(&mut harness));
}

#[test]
fn the_arrow_keys_move_through_the_matches_and_best_match_comes_first() {
    let mut harness = harness();
    open(&mut harness);
    search(&mut harness, "layout");
    // Docked comes before floating, and Enter alone would choose it.
    harness.key_press(Key::ArrowDown);
    harness.run();
    harness.key_press(Key::Enter);
    harness.run();
    assert_eq!(harness.state().settings().layout, LayoutStyle::Floating);

    // Up from the first match wraps to the last.
    open(&mut harness);
    search(&mut harness, "layout");
    harness.key_press(Key::ArrowUp);
    harness.run();
    harness.key_press(Key::Enter);
    harness.run();
    assert_eq!(harness.state().settings().layout, LayoutStyle::Floating);
    open(&mut harness);
    search(&mut harness, "layout");
    harness.key_press(Key::Enter);
    harness.run();
    assert_eq!(harness.state().settings().layout, LayoutStyle::Docked);
}

#[test]
fn a_command_that_cannot_run_is_greyed_out_and_enter_leaves_the_panel_open() {
    let mut harness = harness();
    open(&mut harness);
    search(&mut harness, "undo");
    assert!(
        line(&harness, "Undo").accesskit_node().is_disabled(),
        "nothing to undo yet"
    );
    harness.key_press(Key::Enter);
    harness.run();
    assert!(is_open(&mut harness));
    // With nothing typed Enter does nothing either.
    search_clear(&mut harness);
    harness.key_press(Key::Enter);
    harness.run();
    assert!(is_open(&mut harness));
    assert_eq!(harness.state().settings().theme, ThemeMode::System);
}

/// Empties the search field with the keyboard.
fn search_clear(harness: &mut Harness<'_, Shell>) {
    harness.key_press_modifiers(Modifiers::COMMAND, Key::A);
    harness.key_press(Key::Backspace);
    harness.run();
    assert_eq!(harness.state_mut().actions_mut().query(), "");
}

#[test]
fn nothing_found_says_so() {
    let mut harness = harness();
    open(&mut harness);
    search(&mut harness, "qzxv");
    // No line at all, not even the first command, and Enter chooses nothing.
    assert!(in_panel(&harness, "New project").is_none());
    harness.key_press(Key::Enter);
    harness.run();
    assert!(is_open(&mut harness));
}

#[test]
fn escape_closes_the_panel_and_leaves_the_selection_alone() {
    let mut harness = harness();
    harness
        .state_mut()
        .editor_mut()
        .selection
        .select(NodeId::from("card"));
    harness.run();
    open(&mut harness);
    search(&mut harness, "save");
    harness.key_press(Key::Escape);
    harness.run();
    assert!(!is_open(&mut harness));
    assert_eq!(
        harness.state().editor().selection.ids(),
        [NodeId::from("card")],
        "Escape was the panel's, not the canvas's"
    );
    // The next Escape is the canvas's again.
    harness.key_press(Key::Escape);
    harness.run();
    assert!(harness.state().editor().selection.ids().is_empty());
}

#[test]
fn a_click_outside_closes_the_panel_and_goes_no_further() {
    let mut harness = harness();
    let card = NodeId::from("card");
    // On the empty canvas, left of where the panel opens: with the panel
    // closed a click there lets go of the selection.
    let empty = pos2(300.0, 120.0);
    let click = |harness: &mut Harness<'_, Shell>| {
        harness.hover_at(empty);
        harness.drag_at(empty);
        harness.drop_at(empty);
        harness.run();
    };
    harness
        .state_mut()
        .editor_mut()
        .selection
        .select(card.clone());
    harness.run();
    click(&mut harness);
    assert!(harness.state().editor().selection.ids().is_empty());

    harness
        .state_mut()
        .editor_mut()
        .selection
        .select(card.clone());
    harness.run();
    open(&mut harness);
    assert!(!panel_rect(&harness).contains(empty));
    click(&mut harness);
    assert!(!is_open(&mut harness));
    assert_eq!(harness.state().editor().selection.ids(), [card]);
}

#[test]
fn the_check_marks_follow_the_settings() {
    let mut harness = harness();
    let rulers = harness.state().settings().view.rulers;
    let guides = harness.state().guides_shown();
    open(&mut harness);
    category(&mut harness, "View");
    assert!(checked(&harness, "Theme: follow the system"));
    assert!(!checked(&harness, "Theme: light") && !checked(&harness, "Theme: dark"));
    assert!(checked(&harness, "Layout: docked panels"));
    assert!(!checked(&harness, "Layout: floating panels"));
    assert_eq!(checked(&harness, "Show rulers"), rulers);
    assert_eq!(checked(&harness, "Show guides"), guides);
    assert!(!checked(&harness, "Lock guides"));

    // Each choice turns the mark of what it chose, and only that.
    choose(&mut harness, "Theme: dark");
    open(&mut harness);
    category(&mut harness, "View");
    assert!(checked(&harness, "Theme: dark"));
    assert!(!checked(&harness, "Theme: follow the system"));
    choose(&mut harness, "Layout: floating panels");
    open(&mut harness);
    category(&mut harness, "View");
    assert!(checked(&harness, "Layout: floating panels"));
    assert!(!checked(&harness, "Layout: docked panels"));
    choose(&mut harness, "Show rulers");
    open(&mut harness);
    category(&mut harness, "View");
    assert_eq!(checked(&harness, "Show rulers"), !rulers);
    choose(&mut harness, "Lock guides");
    open(&mut harness);
    category(&mut harness, "View");
    assert!(checked(&harness, "Lock guides"));
    choose(&mut harness, "Show guides");
    open(&mut harness);
    category(&mut harness, "View");
    assert_eq!(checked(&harness, "Show guides"), !guides);

    // Loop playback is a switch too, in its own category and in a search.
    let looping = harness.state().is_looping();
    category(&mut harness, "Playback");
    assert_eq!(checked(&harness, "Loop playback"), looping);
    choose(&mut harness, "Loop playback");
    assert_eq!(harness.state().is_looping(), !looping);
    open(&mut harness);
    category(&mut harness, "Playback");
    assert_eq!(checked(&harness, "Loop playback"), !looping);
    search(&mut harness, "loop");
    assert_eq!(checked(&harness, "Loop playback"), !looping);
}

#[test]
fn every_category_lists_every_command_it_had_in_the_main_menu() {
    let mut harness = harness();
    open(&mut harness);
    for category_of in Category::ALL {
        category(&mut harness, category_of.label());
        let page = page_labels(&mut harness);
        for id in CommandId::ALL
            .iter()
            .copied()
            .filter(|id| id.category() == category_of && *id != CommandId::Actions)
        {
            let label = harness.state_mut().commands_mut().label(id).to_owned();
            assert!(
                page.contains(&label),
                "{id:?} ({label}) is not under {}",
                category_of.label()
            );
        }
    }
    // "Connect an agent…" is among the tools.
    category(&mut harness, "Tools");
    assert!(page_labels(&mut harness).contains(&"Connect an agent…".to_owned()));
    // The panel does not offer to open itself.
    for category_of in Category::ALL {
        category(&mut harness, category_of.label());
        assert!(!page_labels(&mut harness).contains(&"Actions".to_owned()));
    }
}

#[test]
fn a_disabled_line_says_why_when_the_pointer_rests_on_it() {
    let mut harness = harness();
    harness
        .state_mut()
        .commands_mut()
        .set_disabled_reason(CommandId::ImportMedia, Some("Needs ffmpeg".to_owned()));
    open(&mut harness);
    let import = line(&harness, "Import video or sound…");
    assert!(import.accesskit_node().is_disabled());
    let at = import.rect().center();
    harness.hover_at(at);
    for _ in 0..60 {
        harness.step();
    }
    harness.get_by_label_contains("Needs ffmpeg");
}

#[test]
fn it_scrolls_instead_of_leaving_a_short_window() {
    // Short: the longest page, File, is taller than the room above the bar.
    // The panel keeps a row for each of the seven categories, so the window
    // is as tall as that and the bar's room above it need.
    let mut harness = harness_with(Settings::default(), vec2(960.0, 640.0));
    let bar = tool_bar(&harness);
    open(&mut harness);
    let panel = panel_rect(&harness);
    let window = harness.ctx.content_rect();
    assert!(window.contains_rect(panel), "{panel:?} in {window:?}");
    assert!(panel.bottom() <= bar.top(), "{panel:?} over {bar:?}");
    // Not over the top bar.
    assert!(panel.top() >= 44.0, "{panel:?}");
    // The longest page is File with its commands; the window cannot show
    // them all, and the panel is cut at the window's top.
    category(&mut harness, "File");
    assert!(panel.top() >= window.top());
    assert!(panel_rect(&harness).bottom() <= bar.top());
}

#[test]
fn in_the_smallest_window_it_opens_under_the_bar_and_stays_inside_the_window() {
    // 960 by 600 is the smallest window the app allows (`app.rs`). The panel
    // keeps a row for each of its seven categories, which the room above the
    // bar does not have there, so it opens under the bar, over the timeline.
    let mut harness = harness_with(Settings::default(), vec2(960.0, 600.0));
    let bar = tool_bar(&harness);
    open(&mut harness);
    let panel = panel_rect(&harness);
    let window = harness.ctx.content_rect();
    assert!(window.contains_rect(panel), "{panel:?} in {window:?}");
    assert!(panel.top() >= bar.bottom(), "{panel:?} under {bar:?}");
    // Not over the top bar.
    assert!(panel.top() >= 44.0, "{panel:?}");
    // Every category is still there to pick.
    for category in Category::ALL {
        assert!(
            in_panel(&harness, category.label()).is_some(),
            "{category:?}"
        );
    }
}

/// A scratch folder of the test's own with a project in it for each of
/// `names`, and the paths of the files.
struct Projects {
    root: PathBuf,
    files: Vec<PathBuf>,
}

impl Projects {
    fn new(test: &str, names: &[&str]) -> Self {
        let root = std::env::temp_dir().join(format!(
            "moshionly-app-actions-test-{test}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let files = names
            .iter()
            .map(|name| {
                let mut document = moshionly_app::shell::new_document();
                document.name = (*name).to_owned();
                let path = root.join(format!("{name}.moshi"));
                moshionly_core::io::save(&document, &path).unwrap();
                path
            })
            .collect();
        Self { root, files }
    }

    /// The demo window with these projects as the ones opened lately.
    fn harness(&self) -> Harness<'static, Shell> {
        harness_with(
            Settings {
                recent: self.files.clone(),
                ..Settings::default()
            },
            vec2(1440.0, 900.0),
        )
    }
}

impl Drop for Projects {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

#[test]
fn a_recent_project_opens_from_the_file_page() {
    let projects = Projects::new("recent", &["Teaser", "Launch"]);
    let mut harness = projects.harness();
    open(&mut harness);
    choose(&mut harness, "Launch.moshi");
    assert!(!is_open(&mut harness));
    assert_eq!(harness.state().project_name(), "Launch");
}

#[test]
fn a_project_is_found_by_its_file_name_too() {
    let projects = Projects::new("by-name", &["Teaser", "Launch"]);
    let mut harness = projects.harness();
    open(&mut harness);
    search(&mut harness, "teas");
    // No command has "teas" in it: the project is the best match.
    line(&harness, "Teaser.moshi");
    assert!(in_panel(&harness, "Launch.moshi").is_none());
    harness.key_press(Key::Enter);
    harness.run();
    assert!(!is_open(&mut harness));
    assert_eq!(harness.state().project_name(), "Teaser");
}

#[test]
fn only_the_most_recent_projects_are_listed_but_a_search_finds_all() {
    let names = ["P1", "P2", "P3", "P4", "P5", "P6", "P7"];
    let projects = Projects::new("many", &names);
    let mut harness = projects.harness();
    open(&mut harness);
    for shown in &names[..5] {
        line(&harness, &format!("{shown}.moshi"));
    }
    assert!(in_panel(&harness, "P6.moshi").is_none());
    search(&mut harness, "p6");
    line(&harness, "P6.moshi");
}

#[test]
fn with_no_room_above_the_bar_it_opens_under_it_like_a_tool_menu() {
    // The docked timeline dragged up to its limit leaves the canvas 160
    // points tall, and the bar no room above it for the panel.
    let squeezed = Settings {
        panels: moshionly_app::shell::PanelSizes {
            timeline: 10_000.0,
            ..moshionly_app::shell::PanelSizes::default()
        },
        ..Settings::default()
    };
    let mut harness = harness_with(squeezed, vec2(1440.0, 900.0));
    let bar = tool_bar(&harness);
    open(&mut harness);
    let panel = panel_rect(&harness);
    let window = harness.ctx.content_rect();
    assert!(window.contains_rect(panel), "{panel:?} in {window:?}");
    assert!(panel.top() >= bar.bottom(), "{panel:?} under {bar:?}");
    // Nothing of the bar is covered: the tile is there to close it with.
    assert!(!panel.intersects(bar));
    harness.get_by_label("Actions").click();
    harness.run();
    assert!(!is_open(&mut harness));

    // The floating layout at the same limit: above or below, the panel is
    // whole inside the window and never over the bar.
    let floating = Settings {
        layout: LayoutStyle::Floating,
        panels: moshionly_app::shell::PanelSizes {
            timeline: 10_000.0,
            ..moshionly_app::shell::PanelSizes::default()
        },
        ..Settings::default()
    };
    let mut harness = harness_with(floating, vec2(1440.0, 900.0));
    let bar = tool_bar(&harness);
    open(&mut harness);
    let panel = panel_rect(&harness);
    assert!(harness.ctx.content_rect().contains_rect(panel), "{panel:?}");
    assert!(!panel.intersects(bar), "{panel:?} over {bar:?}");
}

/// Presses Tab until the line called `label` has the keyboard focus.
fn tab_to(harness: &mut Harness<'_, Shell>, label: &str) {
    for _ in 0..60 {
        if in_panel(harness, label).is_some_and(|node| node.is_focused()) {
            return;
        }
        harness.key_press(Key::Tab);
        harness.run();
    }
    panic!("Tab never reached {label}");
}

#[test]
fn a_line_reached_with_tab_runs_on_enter() {
    let projects = Projects::new("tab-enter", &["Teaser", "Launch"]);
    let mut harness = projects.harness();
    open(&mut harness);
    // Nothing typed: the lines are the categories and the File commands, and
    // the recent projects after them.
    tab_to(&mut harness, "Launch.moshi");
    harness.key_press(Key::Enter);
    harness.run();
    assert_eq!(harness.state().project_name(), "Launch");
    assert!(!is_open(&mut harness), "choosing a line closes the panel");
}

#[test]
fn enter_on_a_line_reached_with_tab_runs_it_and_not_the_lit_match() {
    let mut harness = harness();
    assert_eq!(harness.state().settings().layout, LayoutStyle::Docked);
    open(&mut harness);
    search(&mut harness, "layout");
    // The docked layout is the best match and lit, but Tab went on to the
    // floating one.
    tab_to(&mut harness, "Layout: floating panels");
    harness.key_press(Key::Enter);
    harness.run();
    assert_eq!(harness.state().settings().layout, LayoutStyle::Floating);
    assert!(!is_open(&mut harness));
}

#[test]
fn enter_with_nothing_typed_leaves_the_search_field_its_keyboard() {
    let mut harness = harness();
    open(&mut harness);
    harness.key_press(Key::Enter);
    harness.run();
    assert!(is_open(&mut harness));
    assert!(
        harness.get_by_label(SEARCH).is_focused(),
        "Enter took the keyboard from the search field"
    );
    search(&mut harness, "zoom");
    assert_eq!(harness.state_mut().actions_mut().query(), "zoom");
}
