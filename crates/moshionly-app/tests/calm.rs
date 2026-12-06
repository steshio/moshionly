//! The interface is calm: a selected thing is grey, and blue is kept for the
//! few things that need it. These tests read back the colours a frame was
//! painted in.

mod painted;

use egui::{Pos2, Rect, vec2};
use egui_kittest::Harness;
use moshionly_agent::SessionHandle;
use moshionly_app::{
    settings::Settings,
    shell::{Shell, ShellLayout},
    theme::{self, Theme},
};
use moshionly_core::NodeId;
use moshionly_render::{AssetLoader, FontLibrary, Renderer};
use painted::{PaintedRect, fills_in, is_blue};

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

fn blue_fills(fills: &[PaintedRect]) -> Vec<PaintedRect> {
    fills.iter().copied().filter(|p| is_blue(p.fill)).collect()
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
            blue_fills(&fills).is_empty(),
            "blue in the layers panel, dark={}: {:?}",
            theme.dark,
            blue_fills(&fills)
        );
    }
}
