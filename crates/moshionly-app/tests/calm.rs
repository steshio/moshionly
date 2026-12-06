//! The interface is calm: a selected thing is grey, and blue is kept for the
//! few things that need it. These tests read back the colours a frame was
//! painted in.

mod painted;

use egui::{Pos2, Rect, vec2};
use egui_kittest::Harness;
use moshionly_agent::SessionHandle;
use moshionly_app::{
    settings::Settings,
    shell::{InspectorTab, Shell, ShellLayout},
    theme::{self, Theme, icons},
    widgets::IconButton,
};
use moshionly_core::NodeId;
use moshionly_render::{AssetLoader, FontLibrary, Renderer};
use painted::{PaintedRect, fills_in, is_accent_blue, painted_rects, painted_text};

const DEMO: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../moshionly-core/examples/demo.moshi"
);

/// The window the editor is shown in.
const WINDOW: egui::Vec2 = vec2(1440.0, 900.0);

/// The editor on the demo project in `egui_theme`, with the layer `layer`
/// selected.
fn editor_with(egui_theme: egui::Theme, layer: &str) -> Harness<'static, Shell> {
    let session = SessionHandle::open(DEMO).expect("the demo opens");
    let renderer = Renderer::new(FontLibrary::bundled(), AssetLoader::default());
    let mut shell = Shell::headless(Settings::default(), session, renderer);
    shell.editor_mut().selection.select(NodeId::from(layer));
    shell_in(egui_theme, shell)
}

/// The editor with the title layer and its letter-by-letter action selected,
/// and the Animate tab open.
fn editor_with_an_action(egui_theme: egui::Theme) -> Harness<'static, Shell> {
    let session = SessionHandle::open(DEMO).expect("the demo opens");
    let renderer = Renderer::new(FontLibrary::bundled(), AssetLoader::default());
    let mut shell = Shell::headless(Settings::default(), session, renderer);
    shell.inspector_mut().tab = InspectorTab::Animate;
    let editor = shell.editor_mut();
    editor.selection.select(NodeId::from("title"));
    editor.set_actions([NodeId::from("titlein")]);
    shell_in(egui_theme, shell)
}

fn shell_in(egui_theme: egui::Theme, shell: Shell) -> Harness<'static, Shell> {
    let mut harness = Harness::builder()
        .with_size(WINDOW)
        .with_theme(egui_theme)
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

/// Both themes: the egui theme to show and the palette it uses.
fn themes() -> [(egui::Theme, &'static Theme); 2] {
    [
        (egui::Theme::Light, Theme::light()),
        (egui::Theme::Dark, Theme::dark()),
    ]
}

/// Where the layers panel and the timeline are in the window.
fn panels(harness: &Harness<'_, Shell>, theme: &Theme) -> (Rect, Rect) {
    let layout = ShellLayout::arrange(
        Rect::from_min_size(Pos2::ZERO, WINDOW),
        &harness.state().settings().panels,
        &theme.size,
        harness.state().settings().layout,
    );
    (layout.left, layout.timeline)
}

/// The fills that are blue and not a kind's colour.
fn blue_fills(fills: &[PaintedRect], theme: &Theme) -> Vec<PaintedRect> {
    fills
        .iter()
        .copied()
        .filter(|p| is_accent_blue(p.fill, theme))
        .collect()
}

#[test]
fn a_selected_layer_row_is_neutral_grey() {
    for (egui_theme, theme) in themes() {
        let harness = editor_with(egui_theme, "title");
        let (left, _) = panels(&harness, theme);
        let fills = fills_in(harness.output(), left);
        // The row is drawn in the selection grey, the width of the panel
        // less its margins.
        assert!(
            fills
                .iter()
                .any(|p| p.fill == theme.color.selected && p.rect.width() > left.width() - 40.0),
            "no selected row in the layers panel, dark={}",
            theme.dark
        );
        // And nothing in the panel is blue.
        assert!(
            blue_fills(&fills, theme).is_empty(),
            "blue in the layers panel, dark={}: {:?}",
            theme.dark,
            blue_fills(&fills, theme)
        );
    }
}

#[test]
fn a_selected_layer_and_action_in_the_timeline_are_grey() {
    for (egui_theme, theme) in themes() {
        let harness = editor_with_an_action(egui_theme);
        let (_, timeline) = panels(&harness, theme);
        let layout = harness.state().timeline_layout().expect("the timeline");
        // The rows: everything below the header, which has its own test.
        let rows = Rect::from_min_max(layout.labels.min, timeline.max);
        let fills = fills_in(harness.output(), rows);
        let c = &theme.color;
        let dark = theme.dark;

        // The selected action's name has the selection grey, in the label
        // column.
        assert!(
            fills.iter().any(|p| p.fill == c.selected
                && p.rect.left() >= layout.labels.left()
                && p.rect.right() <= layout.labels.right()),
            "no selected row in the label column, dark={dark}"
        );
        // The selected layer's row and the selected action's row each have
        // a faint grey band across the labels and the tracks.
        let bands = fills
            .iter()
            .filter(|p| p.fill == c.selected_band && p.rect.width() >= timeline.width() - 1.0)
            .count();
        assert_eq!(bands, 2, "bands across the rows, dark={dark}");
        // The selected action's bar is grey with the thin accent outline.
        // The layer's summary bar, selected with it, is grey all round.
        let bars: Vec<_> = fills
            .iter()
            .filter(|p| p.fill == c.timeline_bar_selected && p.rect.left() >= layout.tracks.left())
            .collect();
        assert!(
            bars.iter()
                .any(|p| p.stroke.color == c.accent && p.stroke.width == 1.0),
            "no selected bar with an accent outline, dark={dark}"
        );
        assert!(
            bars.iter().any(|p| p.stroke.color == c.text_tertiary),
            "no grey summary bar, dark={dark}"
        );
        assert!(
            bars.iter()
                .all(|p| p.stroke.color == c.accent || p.stroke.color == c.text_tertiary),
            "{bars:?}, dark={dark}"
        );
        // Nothing is filled blue: the accent is an outline here.
        assert!(
            blue_fills(&fills, theme).is_empty(),
            "blue in the timeline, dark={dark}: {:?}",
            blue_fills(&fills, theme)
        );
    }
}

/// Two toggle buttons side by side, the first on and the second off.
fn toggles(egui_theme: egui::Theme) -> Harness<'static, ()> {
    let mut harness = Harness::builder()
        .with_size(vec2(120.0, 60.0))
        .with_theme(egui_theme)
        .with_context_setup(theme::install)
        .build_ui(|ui| {
            ui.horizontal(|ui| {
                ui.add(IconButton::new(icons::REPEAT).selected(true).tooltip("On"));
                ui.add(
                    IconButton::new(icons::MAGNET)
                        .selected(false)
                        .tooltip("Off"),
                );
            });
        });
    harness.run();
    harness
}

#[test]
fn a_toggle_that_is_on_is_a_grey_tile_with_normal_text() {
    for (egui_theme, theme) in themes() {
        let harness = toggles(egui_theme);
        let c = &theme.color;
        let dark = theme.dark;
        let tiles: Vec<_> = painted_rects(harness.output())
            .into_iter()
            .filter(|p| p.fill == c.selected)
            .collect();
        assert_eq!(tiles.len(), 1, "one tile is on, dark={dark}");
        // Its icon is in the normal text colour, and nothing is blue.
        let icons_on_it: Vec<_> = painted_text(harness.output())
            .into_iter()
            .filter(|t| tiles[0].rect.contains(t.pos + vec2(4.0, 4.0)))
            .collect();
        assert!(!icons_on_it.is_empty(), "the icon, dark={dark}");
        assert!(
            icons_on_it.iter().all(|t| t.color == c.text),
            "{icons_on_it:?}, dark={dark}"
        );
        let all = painted_rects(harness.output());
        assert!(
            all.iter().all(|p| !is_accent_blue(p.fill, theme)),
            "blue fill, dark={dark}"
        );
        assert!(
            painted_text(harness.output())
                .iter()
                .all(|t| !is_accent_blue(t.color, theme)),
            "blue icon, dark={dark}"
        );
    }
}
