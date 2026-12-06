//! The interface is calm: a selected thing is grey, and blue is kept for the
//! few things that need it. These tests read back the colours a frame was
//! painted in.

mod painted;

use egui::{Key, Modifiers, Pos2, Rect, pos2, vec2};
use egui_kittest::{Harness, kittest::Queryable as _};
use moshionly_agent::SessionHandle;
use moshionly_app::{
    settings::Settings,
    shell::{InspectorTab, Shell, ShellLayout},
    theme::{self, Theme, icons},
    widgets::{Grow, IconButton, ListRow, Slider, Toast, Toasts, row_toggle, splitter, tabs},
};
use moshionly_core::NodeId;
use moshionly_render::{AssetLoader, FontLibrary, Renderer};
use painted::{
    PaintedRect, fills_in, is_accent_blue, painted_circles, painted_lines, painted_rects,
    painted_text,
};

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

/// The colour a row's name, or any other text, was painted in.
fn ink_of(output: &egui::FullOutput, text: &str) -> egui::Color32 {
    painted_text(output)
        .into_iter()
        .find(|t| t.text == text)
        .unwrap_or_else(|| panic!("no text {text:?} was painted"))
        .color
}

#[test]
fn the_name_of_a_hidden_row_that_is_selected_stays_readable() {
    for (egui_theme, theme) in themes() {
        let harness = drawing(egui_theme, |ui| {
            for (label, selected, dimmed) in [
                ("Plain", false, false),
                ("Chosen", true, false),
                ("Hidden", false, true),
                ("Chosen and hidden", true, true),
            ] {
                ListRow::new(label)
                    .selected(selected)
                    .dimmed(dimmed)
                    .show(ui, |_, _| {});
            }
        });
        let (c, dark) = (&theme.color, theme.dark);
        let out = harness.output();
        // A hidden row that is not selected keeps its faded colour.
        assert_eq!(ink_of(out, "Hidden"), c.text_tertiary, "dark={dark}");
        // Selected and hidden is one step up: readable on the grey it sits
        // on, and still weaker than a row that is selected and shown.
        assert_eq!(
            ink_of(out, "Chosen and hidden"),
            c.text_secondary,
            "dark={dark}"
        );
        assert_eq!(ink_of(out, "Chosen"), c.text, "dark={dark}");
        assert_eq!(ink_of(out, "Plain"), c.text, "dark={dark}");
        // That row is the weaker selection grey.
        assert!(
            painted_rects(out)
                .iter()
                .any(|p| p.fill == c.selected_muted),
            "no muted selection fill, dark={dark}"
        );
    }
}

#[test]
fn the_lock_on_a_selected_row_is_drawn_in_the_text_colour() {
    for (egui_theme, theme) in themes() {
        let harness = drawing(egui_theme, |ui| {
            for selected in [true, false] {
                ListRow::new(if selected { "Chosen" } else { "Plain" })
                    .selected(selected)
                    .show(ui, |ui, hovered| {
                        let mut locked = true;
                        row_toggle(
                            ui,
                            &mut locked,
                            icons::LOCK_SIMPLE,
                            icons::LOCK_SIMPLE_OPEN,
                            hovered,
                            selected,
                        );
                    });
            }
        });
        let mut locks: Vec<_> = painted_text(harness.output())
            .into_iter()
            .filter(|t| t.text == icons::LOCK_SIMPLE)
            .collect();
        assert_eq!(locks.len(), 2, "a lock on each row, dark={}", theme.dark);
        locks.sort_by(|a, b| a.pos.y.total_cmp(&b.pos.y));
        // On the selection grey the lock is full strength; on a plain row it
        // keeps its quieter colour.
        assert_eq!(locks[0].color, theme.color.text, "dark={}", theme.dark);
        assert_eq!(
            locks[1].color, theme.color.text_secondary,
            "dark={}",
            theme.dark
        );
    }
}

#[test]
fn the_time_of_a_selected_action_is_drawn_in_the_text_colour() {
    for (egui_theme, theme) in themes() {
        let mut harness = editor_with_an_action(egui_theme);
        let c = &theme.color;
        // The title's letter-by-letter action runs from 0.5 to 1.5 seconds.
        assert_eq!(
            ink_of(harness.output(), "0.5 – 1.5 s"),
            c.text,
            "selected, dark={}",
            theme.dark
        );
        // Not selected, it is back to the quieter colour.
        harness
            .state_mut()
            .editor_mut()
            .set_actions(Vec::<NodeId>::new());
        harness.run();
        assert_eq!(
            ink_of(harness.output(), "0.5 – 1.5 s"),
            c.text_secondary,
            "not selected, dark={}",
            theme.dark
        );
    }
}

#[test]
fn the_count_on_a_selected_component_row_is_drawn_in_the_text_colour() {
    for (egui_theme, theme) in themes() {
        // The demo's card becomes a component (⌥⌘K), and the panel shows
        // the components.
        let mut harness = editor_with(egui_theme, "card");
        harness.key_press_modifiers(Modifiers::COMMAND | Modifiers::ALT, Key::K);
        harness.run();
        harness.get_by_label("Components").click();
        harness.run();
        let c = &theme.color;
        assert_eq!(
            ink_of(harness.output(), "No instances"),
            c.text,
            "selected, dark={}",
            theme.dark
        );
        harness.key_press(Key::Escape);
        harness.run();
        assert_eq!(
            ink_of(harness.output(), "No instances"),
            c.text_tertiary,
            "not selected, dark={}",
            theme.dark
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

/// `add` drawn alone in a small window, in `egui_theme`.
fn drawing(
    egui_theme: egui::Theme,
    mut add: impl FnMut(&mut egui::Ui) + 'static,
) -> Harness<'static, ()> {
    let mut harness = Harness::builder()
        .with_size(vec2(240.0, 120.0))
        .with_theme(egui_theme)
        .with_context_setup(theme::install)
        .build_ui(move |ui| add(ui));
    harness.run();
    harness
}

#[test]
fn the_chosen_tab_is_underlined_in_the_text_colour() {
    for (egui_theme, theme) in themes() {
        let harness = drawing(egui_theme, |ui| {
            let mut tab = 0;
            tabs(ui, &mut tab, &[(0, "Layers"), (1, "Assets")]);
        });
        let lines: Vec<_> = painted_lines(harness.output())
            .into_iter()
            .filter(|line| line.width == 2.0)
            .collect();
        assert_eq!(lines.len(), 1, "one underline, dark={}", theme.dark);
        assert_eq!(lines[0].color, theme.color.text, "dark={}", theme.dark);
    }
}

#[test]
fn a_slider_fills_in_grey() {
    for (egui_theme, theme) in themes() {
        let harness = drawing(egui_theme, |ui| {
            let mut value = 40.0;
            Slider::new(&mut value, "Opacity", 0.0..=100.0).show(ui);
        });
        let rects = painted_rects(harness.output());
        assert!(
            rects.iter().any(|p| p.fill == theme.color.text_secondary),
            "no grey fill, dark={}",
            theme.dark
        );
        assert!(
            rects.iter().all(|p| !is_accent_blue(p.fill, theme)),
            "blue fill, dark={}",
            theme.dark
        );
    }
}

#[test]
fn a_splitter_under_the_pointer_shows_a_grey_line() {
    for (egui_theme, theme) in themes() {
        let mut size = 200.0;
        let mut harness = drawing(egui_theme, move |ui| {
            let edge = Rect::from_min_max(pos2(100.0, 0.0), pos2(100.0, 100.0));
            splitter(
                ui,
                "calm",
                edge,
                Grow::Right,
                &mut size,
                100.0..=300.0,
                200.0,
            );
        });
        harness.hover_at(pos2(100.0, 50.0));
        harness.run();
        let lines = painted_lines(harness.output());
        assert!(
            lines
                .iter()
                .any(|line| line.color == theme.color.text_tertiary),
            "no grey line, dark={}",
            theme.dark
        );
        assert!(
            lines.iter().all(|line| line.color != theme.color.accent),
            "an accent line, dark={}",
            theme.dark
        );
    }
}

#[test]
fn an_info_toast_has_a_grey_icon() {
    for (egui_theme, theme) in themes() {
        let mut toasts = Toasts::default();
        toasts.push(Toast::info("Saved"));
        let mut harness = Harness::builder()
            .with_size(vec2(480.0, 200.0))
            .with_theme(egui_theme)
            .with_context_setup(theme::install)
            .build_ui(move |ui| toasts.show(ui.ctx(), pos2(240.0, 160.0)));
        harness.run();
        let icon: Vec<_> = painted_text(harness.output())
            .into_iter()
            .filter(|text| text.text == icons::INFO)
            .collect();
        assert_eq!(icon.len(), 1, "dark={}", theme.dark);
        assert_eq!(
            icon[0].color, theme.color.text_secondary,
            "dark={}",
            theme.dark
        );
    }
}

/// Where the right panel is in the window.
fn right_panel(harness: &Harness<'_, Shell>, theme: &Theme) -> Rect {
    let layout = ShellLayout::arrange(
        Rect::from_min_size(Pos2::ZERO, WINDOW),
        &harness.state().settings().panels,
        &theme.size,
        harness.state().settings().layout,
    );
    layout.right
}

#[test]
fn the_easing_curve_is_drawn_in_the_text_colour() {
    for (egui_theme, theme) in themes() {
        let harness = editor_with_an_action(egui_theme);
        let right = right_panel(&harness, theme);
        let lines: Vec<_> = painted_lines(harness.output())
            .into_iter()
            .filter(|line| right.contains_rect(line.bounds))
            .collect();
        // The curve is the one 2-point line through many points.
        assert!(
            lines
                .iter()
                .any(|line| line.width == 2.0 && line.color == theme.color.text),
            "no curve in the text colour, dark={}",
            theme.dark
        );
        assert!(
            lines.iter().all(|line| line.color != theme.color.accent),
            "an accent line in the panel, dark={}",
            theme.dark
        );
        let dots = painted_circles(harness.output());
        assert!(
            dots.iter()
                .filter(|dot| right.contains(dot.center))
                .all(|dot| dot.fill != theme.color.accent),
            "an accent dot in the panel, dark={}",
            theme.dark
        );
    }
}

#[test]
fn the_selected_gradient_stop_is_outlined_in_the_text_colour() {
    for (egui_theme, theme) in themes() {
        // The demo's accent bar is filled with a gradient.
        let harness = editor_with(egui_theme, "accent");
        let right = right_panel(&harness, theme);
        let tags: Vec<_> = painted_rects(harness.output())
            .into_iter()
            .filter(|p| right.contains_rect(p.rect) && p.stroke.width == 2.0)
            .collect();
        assert!(
            tags.iter().any(|p| p.stroke.color == theme.color.text),
            "no stop outlined in the text colour, dark={}: {tags:?}",
            theme.dark
        );
        assert!(
            tags.iter().all(|p| p.stroke.color != theme.color.accent),
            "an accent outline, dark={}",
            theme.dark
        );
    }
}

#[test]
fn the_drop_line_of_a_dragged_layer_is_grey() {
    for (egui_theme, theme) in themes() {
        let mut harness = editor_with(egui_theme, "dot");
        let dot = harness.get_all_by_label("Dot").next().unwrap().rect();
        let title = harness.get_all_by_label("Title").next().unwrap().rect();
        // Over the top edge of the Title row: a line above it.
        let to = pos2(title.center().x, title.top() + 2.0);
        harness.hover_at(dot.center());
        harness.drag_at(dot.center());
        for step in 1..=4 {
            let t = step as f32 / 4.0;
            harness.hover_at(dot.center() + (to - dot.center()) * t);
            harness.run();
        }
        let (left, _) = panels(&harness, theme);
        let lines: Vec<_> = painted_lines(harness.output())
            .into_iter()
            .filter(|line| left.contains_rect(line.bounds) && line.width == 2.0)
            .collect();
        assert!(
            lines
                .iter()
                .any(|line| line.color == theme.color.text_secondary),
            "no grey drop line, dark={}: {lines:?}",
            theme.dark
        );
        assert!(
            lines.iter().all(|line| line.color != theme.color.accent),
            "a blue drop line, dark={}",
            theme.dark
        );
    }
}
