//! The tool bar at the bottom of the canvas: its tiles, the shapes menu
//! that opens above it, and what choosing from it does, in both layouts.
//! Driven the way a person would, without a window.

use egui::{Key, Rect, vec2};
use egui_kittest::{
    Harness,
    kittest::{NodeT as _, Queryable as _},
};
use moshionly_agent::SessionHandle;
use moshionly_app::{
    settings::Settings,
    shell::{LayoutStyle, Shell, ShellLayout, Tool},
    theme,
};
use moshionly_render::{AssetLoader, FontLibrary, Renderer};

/// The demo project that comes with the engine.
const DEMO: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../moshionly-core/examples/demo.moshi"
);

/// The editor on the demo project in `layout`, in a 1440 by 900 window.
fn harness(layout: LayoutStyle) -> Harness<'static, Shell> {
    let session = SessionHandle::open(DEMO).expect("the demo opens");
    let renderer = Renderer::new(FontLibrary::bundled(), AssetLoader::default());
    let settings = Settings {
        layout,
        ..Settings::default()
    };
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

fn layout_of(harness: &Harness<'_, Shell>) -> ShellLayout {
    let theme = theme::Theme::of_ctx(&harness.ctx);
    let shell = harness.state();
    ShellLayout::arrange(
        harness.ctx.content_rect(),
        &shell.settings().panels,
        &theme.size,
        shell.settings().layout,
    )
}

/// The rectangles of everything called `label`, top to bottom.
fn all(harness: &Harness<'_, Shell>, label: &str) -> Vec<Rect> {
    let mut rects: Vec<Rect> = harness
        .get_all_by_label(label)
        .map(|node| node.rect())
        .collect();
    rects.sort_by(|a, b| a.top().total_cmp(&b.top()));
    rects
}

/// Whether the menu row called `label` is the checked one.
fn checked(harness: &Harness<'_, Shell>, label: &str) -> bool {
    harness
        .get_all_by_label(label)
        .any(|node| node.accesskit_node().toggled() == Some(egui::accesskit::Toggled::True))
}

fn open_shapes(harness: &mut Harness<'_, Shell>) {
    harness.get_by_label("Shapes").click();
    harness.run();
}

#[test]
fn the_tiles_are_the_tools_in_order_with_no_ask_ai_or_image_button() {
    for layout in LayoutStyle::ALL {
        let harness = harness(layout);
        let tiles: Vec<Rect> = ["Select", "Artboard", "Rectangle", "Shapes", "Pen", "Text"]
            .iter()
            .map(|label| harness.get_by_label(label).rect())
            .collect();
        for pair in tiles.windows(2) {
            assert!(pair[0].right() <= pair[1].left(), "{layout:?}: {pair:?}");
            assert_eq!(pair[0].center().y, pair[1].center().y, "{layout:?}");
        }
        for gone in ["Ask AI", "Image", "Ellipse", "Star"] {
            assert!(harness.query_by_label(gone).is_none(), "{layout:?}: {gone}");
        }
        // Only the shapes have a caret.
        assert_eq!(harness.get_all_by_label("Shapes").count(), 1);
        // The bar sits at the bottom of the canvas the panels leave clear.
        let clear = layout_of(&harness).clear;
        let bar = tiles[0].union(tiles[5]);
        assert!(clear.contains_rect(bar), "{layout:?}: {bar:?} in {clear:?}");
        assert!(
            (bar.center().x - clear.center().x).abs() < 1.0,
            "{layout:?}"
        );
        assert_eq!(clear.bottom() - 12.0 - 8.0, bar.bottom(), "{layout:?}");
    }
}

#[test]
fn the_shapes_menu_opens_above_the_bar_with_the_current_shape_checked() {
    for layout in LayoutStyle::ALL {
        let mut harness = harness(layout);
        let tile = harness.get_by_label("Rectangle").rect();
        open_shapes(&mut harness);
        let rows = [
            "Rectangle",
            "Ellipse",
            "Star",
            "Image",
            "Import video or sound…",
        ];
        let mut tops = Vec::new();
        for row in rows {
            // The menu's row is the highest of that name.
            let rect = all(&harness, row)[0];
            assert!(
                rect.bottom() <= tile.top() - 8.0,
                "{layout:?}: {row} {rect:?}"
            );
            assert!(harness.ctx.content_rect().contains_rect(rect), "{row}");
            tops.push(rect.top());
        }
        assert!(tops.is_sorted(), "{layout:?}: in order {tops:?}");
        // Left-aligned with the group, inside the menu's hairline and its 4
        // points of margin.
        let menu_left = all(&harness, "Rectangle")[0].left() - 5.0;
        assert!(
            (menu_left - tile.left()).abs() < 1.0,
            "{layout:?}: {menu_left}"
        );
        // The check is on the shape the tile shows.
        assert!(checked(&harness, "Rectangle"));
        assert!(!checked(&harness, "Ellipse") && !checked(&harness, "Image"));
    }
}

#[test]
fn picking_a_shape_from_the_menu_makes_it_the_tool_and_the_tile() {
    let mut harness = harness(LayoutStyle::Docked);
    open_shapes(&mut harness);
    let star = all(&harness, "Star")[0].center();
    harness.hover_at(star);
    harness.drag_at(star);
    harness.drop_at(star);
    harness.run();
    assert_eq!(harness.state().tool(), Tool::Star);
    assert_eq!(harness.state().shape_tool(), Tool::Star);
    // The menu closed, and the tile shows the star.
    assert_eq!(all(&harness, "Star").len(), 1);
    assert!(harness.query_by_label("Rectangle").is_none());
    // Back to select: the tile keeps the star, and the menu checks it.
    harness.key_press(Key::V);
    harness.run();
    assert_eq!(harness.state().tool(), Tool::Select);
    assert!(harness.query_by_label("Star").is_some());
    open_shapes(&mut harness);
    assert!(checked(&harness, "Star") && !checked(&harness, "Rectangle"));
}

#[test]
fn escape_closes_the_menu_and_does_nothing_else() {
    let mut harness = harness(LayoutStyle::Docked);
    harness
        .state_mut()
        .editor_mut()
        .selection
        .select(moshionly_core::NodeId::from("card"));
    harness.run();
    open_shapes(&mut harness);
    assert!(
        harness.query_by_label("Ellipse").is_some(),
        "the menu is open"
    );
    harness.key_press(Key::Escape);
    harness.run();
    assert!(
        harness.query_by_label("Ellipse").is_none(),
        "the menu closed"
    );
    assert_eq!(harness.state().tool(), Tool::Select);
    assert_eq!(
        harness.state().editor().selection.ids(),
        [moshionly_core::NodeId::from("card")]
    );
}
