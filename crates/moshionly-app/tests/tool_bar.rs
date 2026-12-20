//! The tool bar at the bottom of the canvas: its tiles, the shapes menu
//! that opens above it, and what choosing from it does, in both layouts.
//! Driven the way a person would, without a window.

use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

use egui::{Key, Rect, vec2};
use egui_kittest::{
    Harness,
    kittest::{NodeT as _, Queryable as _},
};
use moshionly_agent::SessionHandle;
use moshionly_app::{
    dialogs::Dialogs,
    settings::Settings,
    shell::{LayoutStyle, PanelSizes, Shell, ShellLayout, Tool},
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
    harness_with(Settings {
        layout,
        ..Settings::default()
    })
}

/// The editor on the demo project with these settings, in a 1440 by 900
/// window.
fn harness_with(settings: Settings) -> Harness<'static, Shell> {
    let session = SessionHandle::open(DEMO).expect("the demo opens");
    let renderer = Renderer::new(FontLibrary::bundled(), AssetLoader::default());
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

/// Clicks the menu row called `label`, which is the highest of that name.
fn pick(harness: &mut Harness<'_, Shell>, label: &str) {
    let at = all(harness, label)[0].center();
    harness.hover_at(at);
    harness.drag_at(at);
    harness.drop_at(at);
    harness.run();
}

/// A file chooser that cancels, counting how often an image was asked for.
struct CancelsImages(Arc<AtomicUsize>);

impl Dialogs for CancelsImages {
    fn open_project(&self) -> Option<std::path::PathBuf> {
        None
    }

    fn save_project(&self, _suggested_name: &str) -> Option<std::path::PathBuf> {
        None
    }

    fn import_images(&self) -> Option<Vec<std::path::PathBuf>> {
        self.0.fetch_add(1, Ordering::SeqCst);
        None
    }
}

/// The labels of the bar's tiles and the carets of the scene and shapes
/// tiles, left to right, and last the Actions tile.
const TILES: [&str; 8] = [
    "Select",
    "Scene",
    "Scene and frame",
    "Rectangle",
    "Shapes",
    "Pen",
    "Text",
    "Actions",
];

/// The rectangles of the bar's tiles and caret, left to right. Call it while
/// no menu is open: the menu's rows share the names of some tiles.
fn tiles(harness: &Harness<'_, Shell>) -> Vec<Rect> {
    TILES
        .iter()
        .map(|label| harness.get_by_label(label).rect())
        .collect()
}

/// The bar itself: its tiles with the 8 points of padding around them.
fn bar_of(tiles: &[Rect]) -> Rect {
    tiles[0].union(tiles[tiles.len() - 1]).expand(8.0)
}

/// The frame of the open menu: the smallest pop-up that holds its row `label`.
fn menu_frame(harness: &Harness<'_, Shell>, label: &str) -> Rect {
    let row = all(harness, label)[0];
    harness.ctx.memory(|memory| {
        memory
            .areas()
            .visible_layer_ids()
            .into_iter()
            .filter(|layer| layer.order == egui::Order::Foreground)
            .filter_map(|layer| memory.area_rect(layer.id))
            .filter(|frame| frame.contains_rect(row))
            .min_by(|a, b| a.area().total_cmp(&b.area()))
            .expect("the row is in a pop-up")
    })
}

#[test]
fn the_tiles_are_the_tools_in_order_with_no_ask_ai_or_image_button() {
    for layout in LayoutStyle::ALL {
        let harness = harness(layout);
        let tiles = tiles(&harness);
        for pair in tiles.windows(2) {
            assert!(pair[0].right() <= pair[1].left(), "{layout:?}: {pair:?}");
            assert_eq!(pair[0].center().y, pair[1].center().y, "{layout:?}");
        }
        for gone in ["Ask AI", "Image", "Ellipse", "Star"] {
            assert!(harness.query_by_label(gone).is_none(), "{layout:?}: {gone}");
        }
        // Only the scene tile and the shapes tile have a caret.
        assert_eq!(harness.get_all_by_label("Scene and frame").count(), 1);
        assert_eq!(harness.get_all_by_label("Shapes").count(), 1);
        // The bar sits at the bottom of the canvas the panels leave clear.
        let clear = layout_of(&harness).clear;
        let bar = tiles[0].union(tiles[tiles.len() - 1]);
        assert!(clear.contains_rect(bar), "{layout:?}: {bar:?} in {clear:?}");
        assert!(
            (bar.center().x - clear.center().x).abs() < 1.0,
            "{layout:?}"
        );
        assert_eq!(clear.bottom() - 12.0 - 8.0, bar.bottom(), "{layout:?}");
    }
}

#[test]
fn the_actions_tile_is_the_last_one_after_a_hairline() {
    for layout in LayoutStyle::ALL {
        let harness = harness(layout);
        let tiles = tiles(&harness);
        let (actions, text) = (tiles[tiles.len() - 1], tiles[tiles.len() - 2]);
        assert_eq!(actions.size(), vec2(32.0, 32.0), "{layout:?}");
        // Eight points of air, a hairline one point wide, eight more.
        assert_eq!(actions.left() - text.right(), 8.0 + 1.0 + 8.0, "{layout:?}");
        assert_eq!(actions.center().y, text.center().y, "{layout:?}");
        // The bar ends with the tile, and the same padding as at its start.
        let bar = bar_of(&tiles);
        assert_eq!(bar.right() - actions.right(), 8.0, "{layout:?}");
    }
}

#[test]
fn the_actions_tile_is_no_tool_and_has_a_name_and_a_shortcut() {
    let mut harness = harness(LayoutStyle::Docked);
    // A button with a name, not one that is "on" or "off" like a tool.
    let tile = harness.get_by_label("Actions");
    assert_eq!(tile.accesskit_node().toggled(), None);
    assert_eq!(
        harness.get_by_label("Select").accesskit_node().toggled(),
        Some(egui::accesskit::Toggled::True),
        "the Select tile is the active tool"
    );
    // The tooltip says its name and its shortcut.
    let at = tile.rect().center();
    harness.hover_at(at);
    for _ in 0..60 {
        harness.step();
    }
    assert_eq!(
        harness.get_all_by_label("Actions").count(),
        2,
        "name and tip"
    );
    let key = if cfg!(target_os = "macos") {
        "⌘P"
    } else {
        "Ctrl+P"
    };
    harness.get_by_label(key);
    assert_eq!(harness.state().tool(), Tool::Select);
}

#[test]
fn the_shapes_menu_opens_above_the_bar_with_the_current_shape_checked() {
    for layout in LayoutStyle::ALL {
        let mut harness = harness(layout);
        let tiles = tiles(&harness);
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
            assert!(harness.ctx.content_rect().contains_rect(rect), "{row}");
            tops.push(rect.top());
        }
        assert!(tops.is_sorted(), "{layout:?}: in order {tops:?}");

        // The menu's frame sits above the tile, and close above the bar, as
        // in the picture the design follows: no more than 8 points above the
        // bar's top edge. It never covers a tile.
        let frame = menu_frame(&harness, "Ellipse");
        let bar = bar_of(&tiles);
        assert_eq!(bar.height(), 48.0, "{layout:?}");
        assert!(frame.bottom() <= tile.top(), "{layout:?}: {frame:?}");
        assert!(
            frame.bottom() >= bar.top() - 8.0,
            "{layout:?}: the menu ends {} above the bar",
            bar.top() - frame.bottom()
        );
        for covered in &tiles {
            assert!(
                !frame.intersects(*covered),
                "{layout:?}: the menu {frame:?} covers a tile {covered:?}"
            );
        }
        assert!(
            harness.ctx.content_rect().contains_rect(frame),
            "{layout:?}"
        );
        // Left-aligned with the group.
        assert!(
            (frame.left() - tile.left()).abs() < 1.0,
            "{layout:?}: {frame:?}"
        );
        // The check is on the shape the tile shows.
        assert!(checked(&harness, "Rectangle"));
        assert!(!checked(&harness, "Ellipse") && !checked(&harness, "Image"));
    }
}

/// The menu with the timeline dragged up to `timeline` points tall in
/// `layout`; the layout holds it to its limit.
fn menu_with_timeline(layout: LayoutStyle, timeline: f32) -> (Rect, Rect, Vec<Rect>, Rect) {
    let mut harness = harness_with(Settings {
        layout,
        panels: PanelSizes {
            timeline,
            ..PanelSizes::default()
        },
        ..Settings::default()
    });
    let tiles = tiles(&harness);
    let window = harness.ctx.content_rect();
    open_shapes(&mut harness);
    let frame = menu_frame(&harness, "Ellipse");
    // Every row is whole inside the window too.
    for row in [
        "Rectangle",
        "Ellipse",
        "Star",
        "Image",
        "Import video or sound…",
    ] {
        assert!(window.contains_rect(all(&harness, row)[0]), "{row}");
    }
    let bar = bar_of(&tiles);
    (frame, bar, tiles, window)
}

#[test]
fn with_the_timeline_dragged_to_its_limit_the_menu_still_opens_inside_the_window() {
    // A docked canvas can be dragged down to 160 points tall, which leaves
    // less room above the bar than the menu needs. The menu then opens below
    // the bar, over the top of the timeline.
    let (frame, bar, tiles, window) = menu_with_timeline(LayoutStyle::Docked, 10_000.0);
    assert!(window.contains_rect(frame), "{frame:?} in {window:?}");
    assert!(frame.top() >= bar.bottom(), "{frame:?} under {bar:?}");
    for tile in &tiles {
        assert!(!frame.intersects(*tile), "{frame:?} covers {tile:?}");
    }

    // Just short of the limit it is the same, and as soon as there is room
    // above the bar the menu goes back there.
    let mut was_above = None;
    for canvas in [160.0, 166.0, 172.0, 180.0, 200.0, 300.0] {
        let timeline = 900.0 - 44.0 - canvas;
        let (frame, bar, tiles, window) = menu_with_timeline(LayoutStyle::Docked, timeline);
        assert!(window.contains_rect(frame), "{canvas}: {frame:?}");
        for tile in &tiles {
            assert!(!frame.intersects(*tile), "{canvas}: {frame:?} on {tile:?}");
        }
        let above = frame.bottom() <= bar.top();
        let below = frame.top() >= bar.bottom();
        assert!(above || below, "{canvas}: {frame:?} across {bar:?}");
        // Above whenever it fits, and then it stays above.
        if was_above == Some(true) {
            assert!(above, "{canvas}: it went back below");
        }
        was_above = Some(above);
    }
    assert_eq!(was_above, Some(true), "above in a roomy canvas");

    // The floating layout keeps room above the bar at its limit.
    let (frame, bar, _, window) = menu_with_timeline(LayoutStyle::Floating, 10_000.0);
    assert!(window.contains_rect(frame), "{frame:?}");
    assert!(frame.bottom() <= bar.top(), "{frame:?} above {bar:?}");
}

#[test]
fn picking_a_shape_from_the_menu_makes_it_the_tool_and_the_tile() {
    let mut harness = harness(LayoutStyle::Docked);
    open_shapes(&mut harness);
    pick(&mut harness, "Star");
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
fn the_line_and_the_arrow_are_in_the_shapes_menu() {
    let mut harness = harness(LayoutStyle::Docked);
    open_shapes(&mut harness);
    // The rectangle is also the tile, so it is there twice.
    for label in ["Ellipse", "Line", "Arrow", "Star"] {
        assert_eq!(
            all(&harness, label).len(),
            1,
            "{label} is a row of the menu"
        );
    }
    assert_eq!(all(&harness, "Rectangle").len(), 2);
    // In menu order, top to bottom.
    let rows: Vec<f32> = ["Rectangle", "Ellipse", "Line", "Arrow", "Star"]
        .iter()
        .map(|label| all(&harness, label)[0].top())
        .collect();
    assert!(rows.windows(2).all(|pair| pair[0] < pair[1]), "{rows:?}");
    pick(&mut harness, "Arrow");
    assert_eq!(harness.state().tool(), Tool::Arrow);
    // The tile shows it, and the menu checks it.
    assert_eq!(harness.state().shape_tool(), Tool::Arrow);
    open_shapes(&mut harness);
    assert!(checked(&harness, "Arrow") && !checked(&harness, "Line"));
    pick(&mut harness, "Line");
    assert_eq!(harness.state().tool(), Tool::Line);
}

#[test]
fn the_image_entry_opens_the_chooser_and_the_tile_keeps_the_last_shape() {
    let asked = Arc::new(AtomicUsize::new(0));
    let mut harness = harness(LayoutStyle::Docked);
    harness
        .state_mut()
        .set_dialogs(Box::new(CancelsImages(Arc::clone(&asked))));
    // Draw an ellipse first, so that the tile shows it.
    open_shapes(&mut harness);
    pick(&mut harness, "Ellipse");
    assert_eq!(harness.state().tool(), Tool::Ellipse);
    assert!(checked(&harness, "Ellipse"), "the tile is selected");

    // The image entry asks for a file at once. The image tool is never the
    // active tool, so the tile stays on the ellipse and is no longer the
    // selected one.
    open_shapes(&mut harness);
    assert_eq!(asked.load(Ordering::SeqCst), 0);
    pick(&mut harness, "Image");
    assert_eq!(asked.load(Ordering::SeqCst), 1);
    assert_eq!(harness.state().tool(), Tool::Select);
    assert_eq!(harness.state().shape_tool(), Tool::Ellipse);
    assert!(harness.query_by_label("Image").is_none(), "no image tile");
    assert!(!checked(&harness, "Ellipse"), "the tile is not selected");
    assert!(checked(&harness, "Select"), "select is the tool");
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
