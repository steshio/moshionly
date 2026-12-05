//! Rulers along the top and left of the canvas: shown with Shift+R, kept
//! between runs, and in the right place whichever way the panels are laid
//! out.

use egui::{Key, Modifiers, Rect, vec2};
use egui_kittest::{Harness, kittest::Queryable as _};
use moshionly_agent::SessionHandle;
use moshionly_app::{
    commands::{Category, CommandId, CommandRegistry},
    settings::Settings,
    shell::{LayoutStyle, Shell},
    theme::{self, Theme},
};
use moshionly_render::{AssetLoader, FontLibrary, Renderer};

/// The demo project that comes with the engine.
const DEMO: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../moshionly-core/examples/demo.moshi"
);

/// The editor on the demo project in a 1440 by 900 window, with `settings`.
fn harness(settings: Settings) -> Harness<'static, Shell> {
    let renderer = Renderer::new(FontLibrary::bundled(), AssetLoader::default());
    let session = SessionHandle::open(DEMO).expect("the demo opens");
    let shell = Shell::headless(settings, session, renderer);
    let mut harness = Harness::builder()
        .with_size(vec2(1440.0, 900.0))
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

fn with_rulers(layout: LayoutStyle) -> Settings {
    let mut settings = Settings {
        layout,
        ..Settings::default()
    };
    settings.view.rulers = true;
    settings
}

fn top_ruler(harness: &Harness<'_, Shell>) -> Option<Rect> {
    harness
        .query_by_label("Ruler along the top")
        .map(|node| node.rect())
}

fn left_ruler(harness: &Harness<'_, Shell>) -> Option<Rect> {
    harness
        .query_by_label("Ruler down the left side")
        .map(|node| node.rect())
}

#[test]
fn rulers_are_off_until_shift_r_shows_them_and_it_hides_them_again() {
    let mut harness = harness(Settings::default());
    assert!(!harness.state().settings().view.rulers);
    assert!(top_ruler(&harness).is_none() && left_ruler(&harness).is_none());

    harness.key_press_modifiers(Modifiers::SHIFT, Key::R);
    harness.run();
    assert!(harness.state().settings().view.rulers);
    assert!(top_ruler(&harness).is_some() && left_ruler(&harness).is_some());
    // It was not taken for the rectangle tool.
    assert_eq!(harness.state().tool(), moshionly_app::shell::Tool::Select);

    harness.key_press_modifiers(Modifiers::SHIFT, Key::R);
    harness.run();
    assert!(!harness.state().settings().view.rulers);
    assert!(top_ruler(&harness).is_none());

    // The plain key is still the rectangle tool.
    harness.key_press(Key::R);
    harness.run();
    assert_eq!(
        harness.state().tool(),
        moshionly_app::shell::Tool::Rectangle
    );
    assert!(!harness.state().settings().view.rulers);
}

#[test]
fn the_choice_is_saved_for_the_next_launch() {
    let mut harness = harness(Settings::default());
    assert!(!harness.state_mut().take_settings_changed());
    harness.key_press_modifiers(Modifiers::SHIFT, Key::R);
    harness.run();
    assert!(
        harness.state_mut().take_settings_changed(),
        "the settings are to be written"
    );
    let saved = harness.state().settings().clone();
    assert!(saved.view.rulers);

    // A new window with those settings starts with the rulers showing.
    let again = self::harness(saved);
    assert!(top_ruler(&again).is_some() && left_ruler(&again).is_some());
}

#[test]
fn rulers_run_along_the_top_and_left_edges_of_the_docked_canvas() {
    let harness = harness(with_rulers(LayoutStyle::Docked));
    let canvas = harness.state().canvas_rect().expect("the canvas is drawn");
    let thickness = Theme::light().size.canvas_ruler;
    let top = top_ruler(&harness).expect("a ruler along the top");
    let left = left_ruler(&harness).expect("a ruler down the left side");
    // Along the top edge, from beside the corner to the right edge.
    assert_eq!(top.top(), canvas.top());
    assert_eq!(top.height(), thickness);
    assert_eq!(top.left(), canvas.left() + thickness);
    assert_eq!(top.right(), canvas.right());
    // Down the left edge, from under the corner to the bottom.
    assert_eq!(left.left(), canvas.left());
    assert_eq!(left.width(), thickness);
    assert_eq!(left.top(), canvas.top() + thickness);
    assert_eq!(left.bottom(), canvas.bottom());
}

#[test]
fn floating_panels_leave_the_rulers_in_the_gap_between_them() {
    let harness = harness(with_rulers(LayoutStyle::Floating));
    let canvas = harness.state().canvas_rect().expect("the canvas is drawn");
    let top = top_ruler(&harness).expect("a ruler along the top");
    let left = left_ruler(&harness).expect("a ruler down the left side");
    // The canvas runs under the panels, so the rulers are not at its edges.
    assert!(top.left() > canvas.left() + 100.0, "{top:?} in {canvas:?}");
    assert!(
        top.right() < canvas.right() - 100.0,
        "{top:?} in {canvas:?}"
    );
    assert!(
        left.left() > canvas.left() + 100.0,
        "{left:?} in {canvas:?}"
    );
    // They meet at a corner, and stay clear of the panels beside them.
    assert_eq!(top.left(), left.right());
    assert_eq!(top.bottom() - top.top(), left.width());
    assert_eq!(left.top(), top.bottom());
}

#[test]
fn the_view_menu_and_palette_know_show_rulers() {
    let id = CommandId::ShowRulers;
    assert_eq!(id.name(), "Show rulers");
    assert_eq!(id.category(), Category::View);
    let shortcut = if cfg!(target_os = "macos") {
        "⇧R"
    } else {
        "Shift+R"
    };
    assert_eq!(id.shortcut_label().as_deref(), Some(shortcut));
    assert!(id.icon().is_some());
    let registry = CommandRegistry::new();
    assert!(registry.search("rulers").contains(&id));
    assert!(registry.search("show ruler").contains(&id));
}

#[test]
fn show_guides_reads_as_the_key_it_is() {
    let shortcut = if cfg!(target_os = "macos") {
        "⌘;"
    } else {
        "Ctrl+;"
    };
    assert_eq!(
        CommandId::ShowGuides.shortcut_label().as_deref(),
        Some(shortcut)
    );
}
