//! Drives the whole editor on the demo project the way a person would,
//! without a window: clicking, dragging, typing and undoing.

use egui::{Key, Modifiers, Pos2, pos2, vec2};
use egui_kittest::{
    Harness,
    kittest::{NodeT as _, Queryable as _},
};
use moshionly_agent::SessionHandle;
use moshionly_app::{dialogs::DialogAnswer, settings::Settings, shell::Shell, theme};
use moshionly_core::{Color, NodeId};
use moshionly_render::{AssetLoader, FontLibrary, Renderer};

/// The demo project that comes with the engine.
const DEMO: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../moshionly-core/examples/demo.moshi"
);

/// The editor on the demo project, in a 1440 by 900 window.
fn harness() -> Harness<'static, Shell> {
    harness_on(std::path::Path::new(DEMO))
}

/// The editor on the project at `path`, in a 1440 by 900 window.
fn harness_on(path: &std::path::Path) -> Harness<'static, Shell> {
    harness_with(SessionHandle::open(path).expect("the project opens"))
}

/// The editor on `session`, in a 1440 by 900 window.
fn harness_with(session: SessionHandle) -> Harness<'static, Shell> {
    harness_with_settings(session, Settings::default())
}

/// The editor on the demo project with floating panels.
fn floating_harness() -> Harness<'static, Shell> {
    let settings = Settings {
        layout: moshionly_app::shell::LayoutStyle::Floating,
        ..Settings::default()
    };
    harness_with_settings(SessionHandle::open(DEMO).unwrap(), settings)
}

/// The editor on `session` with `settings`, in a 1440 by 900 window.
fn harness_with_settings(session: SessionHandle, settings: Settings) -> Harness<'static, Shell> {
    let renderer = Renderer::new(FontLibrary::bundled(), AssetLoader::default());
    let shell = Shell::headless(settings, session, renderer);
    let mut harness = Harness::builder()
        .with_size(vec2(1440.0, 900.0))
        // Frames a sixtieth of a second apart, so two clicks make a double
        // click.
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

/// Where a point of the canvas is on screen.
fn screen(harness: &Harness<'_, Shell>, world: Pos2) -> Pos2 {
    let shell = harness.state();
    let canvas = shell.canvas_rect().expect("the canvas has been drawn");
    shell.camera().world_to_screen(canvas, world)
}

fn click(harness: &mut Harness<'_, Shell>, at: Pos2) {
    harness.hover_at(at);
    harness.drag_at(at);
    harness.drop_at(at);
    harness.run();
}

/// Presses and lets go of the primary button at `at` with `modifiers`,
/// within one frame.
fn press(harness: &mut Harness<'_, Shell>, at: Pos2, modifiers: Modifiers) {
    harness.event(egui::Event::ModifiersChanged(modifiers));
    for pressed in [true, false] {
        harness.event(egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers,
        });
    }
    harness.event(egui::Event::ModifiersChanged(Modifiers::NONE));
}

fn double_click(harness: &mut Harness<'_, Shell>, at: Pos2) {
    // Half a second after any earlier click, so this is not a triple click.
    for _ in 0..30 {
        harness.step();
    }
    harness.hover_at(at);
    harness.step();
    press(harness, at, Modifiers::NONE);
    harness.step();
    press(harness, at, Modifiers::NONE);
    harness.step();
    harness.run();
}

fn command_click(harness: &mut Harness<'_, Shell>, at: Pos2) {
    harness.hover_at(at);
    harness.step();
    press(harness, at, Modifiers::COMMAND);
    harness.step();
    harness.run();
}

fn drag(harness: &mut Harness<'_, Shell>, from: Pos2, to: Pos2) {
    harness.hover_at(from);
    harness.drag_at(from);
    // A few steps, as a hand would move.
    for step in 1..=4 {
        let t = step as f32 / 4.0;
        harness.hover_at(from + (to - from) * t);
        harness.run();
    }
    harness.drop_at(to);
    harness.run();
}

fn selection(harness: &Harness<'_, Shell>) -> Vec<String> {
    harness
        .state()
        .editor()
        .selection
        .ids()
        .iter()
        .map(|id| id.to_string())
        .collect()
}

/// `x` and `y` of a layer, as the document has them.
fn position(harness: &Harness<'_, Shell>, id: &str) -> (f64, f64) {
    let document = harness.state().editor().document().clone();
    let layer = document
        .get(&NodeId::from(id))
        .unwrap()
        .layer()
        .unwrap()
        .clone();
    (layer.x, layer.y)
}

#[test]
fn a_click_selects_the_outermost_group_under_the_pointer() {
    let mut harness = harness();
    // The card is at 240, 340 and 600 by 400 on the demo's artboard.
    let card = screen(&harness, pos2(400.0, 650.0));
    click(&mut harness, card);
    assert_eq!(selection(&harness), ["card"]);
    // A double click goes into the card and picks what is under it.
    let dot = screen(&harness, pos2(240.0 + 526.0, 340.0 + 326.0));
    double_click(&mut harness, dot);
    assert_eq!(selection(&harness), ["dot"]);
    // Escape lets go.
    harness.key_press(Key::Escape);
    harness.run();
    assert!(selection(&harness).is_empty());
}

#[test]
fn dragging_moves_the_layer_and_one_undo_puts_it_back() {
    let mut harness = harness();
    let before = position(&harness, "card");
    let from = screen(&harness, pos2(400.0, 650.0));
    let to = screen(&harness, pos2(430.0, 610.0));
    drag(&mut harness, from, to);
    assert_eq!(selection(&harness), ["card"]);
    let after = position(&harness, "card");
    assert_ne!(after, before, "the card moved");
    // The drag was one step, whatever it passed through.
    harness.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    harness.run();
    assert_eq!(position(&harness, "card"), before);
}

#[test]
fn typing_in_a_numeric_field_changes_the_layer() {
    let mut harness = harness();
    let card = screen(&harness, pos2(400.0, 650.0));
    click(&mut harness, card);
    harness.get_by_label("X").click();
    harness.run();
    harness.get_by_label("X").type_text("100");
    harness.run();
    harness.key_press(Key::Enter);
    harness.run();
    assert_eq!(position(&harness, "card").0, 100.0);
    assert_eq!(
        harness.state().editor().undo_label().as_deref(),
        Some("Undo Move")
    );
}

#[test]
fn the_layer_list_and_the_canvas_agree_on_the_selection() {
    let mut harness = harness();
    // From the list to the canvas. The timeline names the card too; the
    // list comes first.
    harness
        .get_all_by_label("Card")
        .next()
        .expect("the card's row")
        .click();
    harness.run();
    assert_eq!(selection(&harness), ["card"]);
    // From the canvas to the list: the card's row opens to show the dot.
    harness.key_press(Key::Escape);
    harness.run();
    let dot = screen(&harness, pos2(240.0 + 526.0, 340.0 + 326.0));
    command_click(&mut harness, dot);
    assert_eq!(selection(&harness), ["dot"]);
    // The row shows the selection: egui reports it as toggled on.
    let row = harness
        .get_all_by_label("Dot")
        .next()
        .expect("the dot's row");
    assert_eq!(
        row.accesskit_node().toggled(),
        Some(egui::accesskit::Toggled::True)
    );
}

#[test]
fn layers_inside_a_group_are_picked_and_added_from_the_canvas() {
    let mut harness = harness();
    let dot = screen(&harness, pos2(240.0 + 526.0, 340.0 + 326.0));
    let title = screen(&harness, pos2(240.0 + 60.0, 340.0 + 90.0));
    // A plain click picks the outer group.
    click(&mut harness, dot);
    assert_eq!(selection(&harness), ["card"]);
    harness.key_press(Key::Escape);
    harness.run();
    // ⌘-click (Ctrl-click on Linux and Windows) picks the deepest layer...
    command_click(&mut harness, title);
    assert_eq!(selection(&harness), ["title"]);
    // ...and with Shift as well it adds to what is selected.
    harness.hover_at(dot);
    harness.step();
    press(&mut harness, dot, Modifiers::COMMAND | Modifiers::SHIFT);
    harness.step();
    harness.run();
    assert_eq!(selection(&harness), ["title", "dot"]);
    // Again, not so soon that it is a double click, takes it away.
    for _ in 0..30 {
        harness.step();
    }
    press(&mut harness, dot, Modifiers::COMMAND | Modifiers::SHIFT);
    harness.step();
    harness.run();
    assert_eq!(selection(&harness), ["title"]);
}

#[test]
fn arrow_keys_nudge_and_delete_removes() {
    let mut harness = harness();
    let card = screen(&harness, pos2(400.0, 650.0));
    click(&mut harness, card);
    let before = position(&harness, "card");
    harness.key_press(Key::ArrowRight);
    harness.key_press_modifiers(Modifiers::SHIFT, Key::ArrowDown);
    harness.run();
    assert_eq!(
        position(&harness, "card"),
        (before.0 + 1.0, before.1 + 10.0)
    );
    harness.key_press(Key::Backspace);
    harness.run();
    assert!(
        !harness
            .state()
            .editor()
            .document()
            .contains(&NodeId::from("card"))
    );
    assert!(selection(&harness).is_empty());
    harness.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    harness.run();
    assert!(
        harness
            .state()
            .editor()
            .document()
            .contains(&NodeId::from("card"))
    );
}

#[test]
fn a_marquee_selects_what_it_touches() {
    let mut harness = harness();
    // From the canvas beside the scene, across its empty edge and into the
    // card.
    let from = screen(&harness, pos2(-20.0, 400.0));
    let to = screen(&harness, pos2(400.0, 550.0));
    drag(&mut harness, from, to);
    assert_eq!(selection(&harness), ["card"]);
    assert_eq!(position(&harness, "scene"), (0.0, 0.0), "the scene stayed");
}

#[test]
fn a_drag_inside_a_scene_with_layers_draws_a_marquee() {
    let mut harness = harness();
    // From the empty corner of the scene into the card: the layers it
    // touches are selected, as from outside the scene.
    let from = screen(&harness, pos2(40.0, 40.0));
    let to = screen(&harness, pos2(400.0, 550.0));
    drag(&mut harness, from, to);
    assert_eq!(selection(&harness), ["card"]);
    assert_eq!(position(&harness, "scene"), (0.0, 0.0), "the scene stayed");
    assert_eq!(harness.state().editor().undo_label(), None, "nothing moved");
    // With a layer selected it is the same.
    let from = screen(&harness, pos2(40.0, 900.0));
    let to = screen(&harness, pos2(300.0, 700.0));
    drag(&mut harness, from, to);
    assert_eq!(selection(&harness), ["card"]);
    assert_eq!(position(&harness, "scene"), (0.0, 0.0), "the scene stayed");
    // A plain click there lets go of the selection.
    let corner = screen(&harness, pos2(40.0, 40.0));
    click(&mut harness, corner);
    assert!(selection(&harness).is_empty());
}

/// Where the name above the scene `id` is on screen.
fn scene_name(harness: &Harness<'_, Shell>, id: &str) -> Pos2 {
    let canvas = harness.state().canvas_rect().unwrap();
    let rect = harness
        .state()
        .editor()
        .artboard_rect(&NodeId::from(id))
        .unwrap();
    let on_screen = harness.state().camera().rect_to_screen(canvas, rect);
    pos2(on_screen.left() + 24.0, on_screen.top() - 12.0)
}

/// Whether both numbers are whole.
fn whole((x, y): (f64, f64)) -> bool {
    x.fract() == 0.0 && y.fract() == 0.0
}

#[test]
fn a_selected_scene_moves_by_its_body() {
    let mut harness = harness();
    // A click on the name selects the scene.
    let name = scene_name(&harness, "scene");
    click(&mut harness, name);
    assert_eq!(selection(&harness), ["scene"]);
    let from = screen(&harness, pos2(40.0, 40.0));
    let to = screen(&harness, pos2(90.0, 70.0));
    drag(&mut harness, from, to);
    assert_eq!(selection(&harness), ["scene"]);
    let moved = position(&harness, "scene");
    assert!(
        moved.0 > 20.0 && moved.1 > 10.0,
        "the scene moved: {moved:?}"
    );
    assert!(whole(moved), "on whole pixels: {moved:?}");
    assert_eq!(
        harness.state().editor().undo_label().as_deref(),
        Some("Undo Move")
    );
    harness.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    harness.run();
    assert_eq!(position(&harness, "scene"), (0.0, 0.0));
}

#[test]
fn a_drag_inside_a_selected_locked_scene_draws_a_marquee() {
    let mut harness = harness();
    harness
        .state_mut()
        .editor_mut()
        .apply(
            "Lock",
            &[moshionly_core::Edit::set(
                NodeId::from("scene"),
                "locked",
                true,
            )],
        )
        .unwrap();
    harness.run();
    // A click on the name still selects the locked scene...
    let name = scene_name(&harness, "scene");
    click(&mut harness, name);
    assert_eq!(selection(&harness), ["scene"]);
    // ...but a drag inside it selects layers, as it cannot move.
    let from = screen(&harness, pos2(40.0, 40.0));
    let to = screen(&harness, pos2(400.0, 550.0));
    drag(&mut harness, from, to);
    assert_eq!(selection(&harness), ["card"]);
    assert_eq!(position(&harness, "scene"), (0.0, 0.0), "the scene stayed");
}

#[test]
fn an_empty_scene_moves_by_its_body() {
    let mut harness = harness_with(moshionly_app::shell::untitled_session());
    let scene = harness.state().editor().document().artboards()[0].clone();
    let at = |harness: &Harness<'_, Shell>| {
        let layer = harness
            .state()
            .editor()
            .document()
            .get(&scene)
            .unwrap()
            .layer()
            .unwrap()
            .clone();
        (layer.x, layer.y)
    };
    let from = screen(&harness, pos2(500.0, 500.0));
    let to = screen(&harness, pos2(560.0, 540.0));
    drag(&mut harness, from, to);
    assert_eq!(selection(&harness), [scene.to_string()]);
    let moved = at(&harness);
    assert!(moved.0 > 40.0 && moved.1 > 20.0, "it moved: {moved:?}");
    assert!(whole(moved), "on whole pixels: {moved:?}");
}

#[test]
fn a_scene_moves_by_its_name() {
    let mut harness = harness();
    // The name above the scene, like a frame's title, even while a layer
    // in it is selected.
    let card = screen(&harness, pos2(400.0, 650.0));
    click(&mut harness, card);
    assert_eq!(selection(&harness), ["card"]);
    let name = scene_name(&harness, "scene");
    drag(&mut harness, name, name + vec2(36.0, 20.0));
    assert_eq!(selection(&harness), ["scene"]);
    let by_name = position(&harness, "scene");
    assert!(
        by_name.0 > 10.0 || by_name.1 > 10.0,
        "dragging the name moved it: {by_name:?}"
    );
    assert!(whole(by_name), "on whole pixels: {by_name:?}");
    harness.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    harness.run();
    assert_eq!(position(&harness, "scene"), (0.0, 0.0));
}

#[test]
fn a_press_held_still_moves_nothing() {
    let mut harness = harness();
    let name = scene_name(&harness, "scene");
    click(&mut harness, name);
    // Pressed on the selected scene and held for a second while the hand
    // trembles a little: the press turns into a drag, but nothing moves.
    let at = screen(&harness, pos2(40.0, 40.0));
    harness.hover_at(at);
    harness.drag_at(at);
    for frame in 0..60 {
        let tremor = if frame % 2 == 0 { 2.0 } else { -1.5 };
        harness.hover_at(at + vec2(tremor, -tremor));
        harness.step();
    }
    harness.drop_at(at + vec2(2.0, 1.0));
    harness.run();
    assert_eq!(position(&harness, "scene"), (0.0, 0.0));
    assert_eq!(harness.state().editor().undo_label(), None);
    // The same on its name.
    let name = scene_name(&harness, "scene");
    harness.hover_at(name);
    harness.drag_at(name);
    for _ in 0..60 {
        harness.hover_at(name + vec2(1.0, 2.0));
        harness.step();
    }
    harness.drop_at(name + vec2(1.0, 2.0));
    harness.run();
    assert_eq!(position(&harness, "scene"), (0.0, 0.0));
    assert_eq!(harness.state().editor().undo_label(), None);
}

#[test]
fn a_plain_click_after_command_clicks_selects_only_that_row() {
    let mut harness = harness();
    // Open the card's row, then let go of the selection.
    harness
        .state_mut()
        .editor_mut()
        .selection
        .select(NodeId::from("dot"));
    harness.run();
    harness.key_press(Key::Escape);
    harness.run();
    assert!(selection(&harness).is_empty());
    // The rows of the layer list come before the timeline's.
    let row = |harness: &Harness<'_, Shell>, name: &str| {
        harness
            .get_all_by_label(name)
            .next()
            .unwrap_or_else(|| panic!("no row named {name}"))
            .rect()
            .center()
    };
    let accent = row(&harness, "Accent");
    command_click(&mut harness, accent);
    let title = row(&harness, "Title");
    command_click(&mut harness, title);
    assert_eq!(selection(&harness), ["accent", "title"]);
    // ⌘ is up again: a plain click selects that row alone, and the next
    // one too.
    let raised = row(&harness, "Raised");
    click(&mut harness, raised);
    assert_eq!(selection(&harness), ["raised"]);
    let dot = row(&harness, "Dot");
    click(&mut harness, dot);
    assert_eq!(selection(&harness), ["dot"]);
}

/// Puts `text` in the layer search, in place of what was there.
fn search(harness: &mut Harness<'_, Shell>, text: &str) {
    harness.get_by_label("Search").click();
    harness.run();
    harness.key_press_modifiers(Modifiers::COMMAND, Key::A);
    harness.key_press(Key::Backspace);
    harness.run();
    if !text.is_empty() {
        harness.get_by_label("Search").type_text(text);
        harness.run();
    }
}

#[test]
fn searching_the_layers_after_a_cut_works() {
    let mut harness = harness();
    let rows = |harness: &Harness<'_, Shell>, name: &str| harness.query_all_by_label(name).count();
    let contains = |harness: &Harness<'_, Shell>, id: &str| {
        harness
            .state()
            .editor()
            .document()
            .contains(&NodeId::from(id))
    };
    // Into the card, and the dot cut with ⌘X.
    let dot = screen(&harness, pos2(240.0 + 526.0, 340.0 + 326.0));
    command_click(&mut harness, dot);
    assert_eq!(selection(&harness), ["dot"]);
    harness.key_press_modifiers(Modifiers::COMMAND, Key::X);
    harness.run();
    assert!(!contains(&harness, "dot"), "the dot was cut");
    assert_eq!(
        harness.state().editor().undo_label().as_deref(),
        Some("Undo Delete layer")
    );
    // Then into the layer search: what was cut is not found, the rest is.
    let accents = rows(&harness, "Accent");
    assert!(accents > 0, "the card's row is open");
    search(&mut harness, "dot");
    assert_eq!(rows(&harness, "Dot"), 0);
    assert_eq!(rows(&harness, "Accent"), accents - 1, "only matches show");
    search(&mut harness, "acc");
    assert_eq!(rows(&harness, "Accent"), accents);
    // Undo brings the dot back while the search is open, and it is found.
    harness.key_press(Key::Escape);
    harness.run();
    harness.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    harness.run();
    assert!(contains(&harness, "dot"));
    search(&mut harness, "dot");
    assert!(rows(&harness, "Dot") > 0);

    // The whole card, with its layers and the actions that animate them,
    // and a search that finds what is left.
    search(&mut harness, "");
    harness.key_press(Key::Escape);
    harness.run();
    let card = screen(&harness, pos2(400.0, 650.0));
    click(&mut harness, card);
    assert_eq!(selection(&harness), ["card"]);
    harness.key_press_modifiers(Modifiers::COMMAND, Key::X);
    harness.run();
    assert!(!contains(&harness, "card"));
    search(&mut harness, "a");
    assert_eq!(rows(&harness, "Accent"), 0);
    assert!(rows(&harness, "Launch day") > 0);
}

#[test]
fn shape_shortcuts_update_the_toolbar_shape() {
    let mut harness = harness();
    assert_eq!(harness.state().tool(), moshionly_app::shell::Tool::Select);
    assert_eq!(
        harness.state().shape_tool(),
        moshionly_app::shell::Tool::Rectangle
    );
    harness.key_press(Key::O);
    harness.run();
    assert_eq!(harness.state().tool(), moshionly_app::shell::Tool::Ellipse);
    assert_eq!(
        harness.state().shape_tool(),
        moshionly_app::shell::Tool::Ellipse
    );
    // Back to select: the button keeps the ellipse.
    harness.key_press(Key::V);
    harness.run();
    assert_eq!(harness.state().tool(), moshionly_app::shell::Tool::Select);
    assert_eq!(
        harness.state().shape_tool(),
        moshionly_app::shell::Tool::Ellipse
    );
    // L is the line, and the tile shows it. S is the scene tool, not the
    // star: it leaves the shape the tile shows alone.
    harness.key_press(Key::L);
    harness.run();
    assert_eq!(
        harness.state().shape_tool(),
        moshionly_app::shell::Tool::Line
    );
    harness.key_press(Key::S);
    harness.run();
    assert_eq!(harness.state().tool(), moshionly_app::shell::Tool::Artboard);
    assert_eq!(
        harness.state().shape_tool(),
        moshionly_app::shell::Tool::Line
    );
    harness.key_press(Key::R);
    harness.run();
    assert_eq!(
        harness.state().tool(),
        moshionly_app::shell::Tool::Rectangle
    );
    assert_eq!(
        harness.state().shape_tool(),
        moshionly_app::shell::Tool::Rectangle
    );
}

/// The layers of the demo's artboard of `kind`, by id.
fn layers_of(harness: &Harness<'_, Shell>, kind: moshionly_core::NodeType) -> Vec<NodeId> {
    harness
        .state()
        .editor()
        .document()
        .nodes()
        .filter(|node| node.node_type() == kind)
        .map(|node| node.id.clone())
        .collect()
}

#[test]
fn the_rectangle_tool_draws_and_hands_back_to_select() {
    let mut harness = harness();
    harness.key_press(Key::R);
    harness.run();
    assert_eq!(
        harness.state().tool(),
        moshionly_app::shell::Tool::Rectangle
    );
    let from = screen(&harness, pos2(60.0, 60.0));
    let to = screen(&harness, pos2(200.0, 160.0));
    drag(&mut harness, from, to);
    let rects = layers_of(&harness, moshionly_core::NodeType::Rect);
    // The demo has one rect already: the card's accent.
    assert_eq!(rects.len(), 2);
    assert_eq!(harness.state().tool(), moshionly_app::shell::Tool::Select);
    let new = harness
        .state()
        .editor()
        .selection
        .single()
        .cloned()
        .unwrap();
    assert!(rects.contains(&new));
    let layer = harness
        .state()
        .editor()
        .document()
        .get(&new)
        .unwrap()
        .layer()
        .unwrap()
        .clone();
    assert!((layer.x - 60.0).abs() < 1.0 && (layer.width - 140.0).abs() < 1.0);
}

#[test]
fn the_arrow_tool_draws_an_arrow_whose_ends_can_be_dragged() {
    use moshionly_app::shell::Tool;
    use moshionly_core::model::{EndStyle, NodeData};

    let mut harness = harness();
    // Shift and L is the arrow, as in Figma; L alone is still loop playback.
    harness.key_press_modifiers(Modifiers::SHIFT, Key::L);
    harness.run();
    assert_eq!(harness.state().tool(), Tool::Arrow);
    assert_eq!(harness.state().shape_tool(), Tool::Arrow);

    let from = screen(&harness, pos2(60.0, 60.0));
    let to = screen(&harness, pos2(200.0, 160.0));
    drag(&mut harness, from, to);
    assert_eq!(harness.state().tool(), Tool::Select);
    let id = harness
        .state()
        .editor()
        .selection
        .single()
        .cloned()
        .unwrap();
    let document = harness.state().editor().document().clone();
    let NodeData::Path(path) = &document.get(&id).unwrap().data else {
        panic!("an arrow is a path");
    };
    assert_eq!(
        path.stroke.as_ref().unwrap().end_style,
        EndStyle::TriangleArrow
    );
    let ends = harness.state().editor().selected_line().unwrap();
    assert!((ends.start - pos2(60.0, 60.0)).length() < 1.0, "{ends:?}");
    assert!((ends.end - pos2(200.0, 160.0)).length() < 1.0, "{ends:?}");

    // Dragging its end moves that end; the start stays.
    let grab = screen(&harness, ends.end);
    let drop = screen(&harness, pos2(300.0, 100.0));
    drag(&mut harness, grab, drop);
    let moved = harness.state().editor().selected_line().unwrap();
    assert!((moved.start - ends.start).length() < 0.05, "{moved:?}");
    // Snapping to the edges of the card may pull it a few pixels.
    assert!(
        (moved.end - pos2(300.0, 100.0)).length() < 15.0,
        "{moved:?}"
    );
    assert!(
        (moved.end - ends.end).length() > 50.0,
        "it moved: {moved:?}"
    );
    assert_eq!(
        harness.state().editor().undo_label().as_deref(),
        Some("Undo Move line end")
    );
}

#[test]
fn the_text_tool_places_text_to_type_into() {
    let mut harness = harness();
    harness.key_press(Key::T);
    harness.run();
    let at = screen(&harness, pos2(80.0, 900.0));
    click(&mut harness, at);
    assert!(harness.state().is_editing_text());
    harness.event(egui::Event::Text("Hello".to_owned()));
    harness.run();
    harness.key_press(Key::Escape);
    harness.run();
    assert!(!harness.state().is_editing_text());
    let texts = layers_of(&harness, moshionly_core::NodeType::Text);
    let document = harness.state().editor().document().clone();
    let typed = texts
        .iter()
        .filter_map(|id| moshionly_app::editor::inspect::text_of(document.get(id).unwrap()))
        .any(|text| text.content == "Hello");
    assert!(typed, "the words were kept");
    // Adding and typing were one step.
    assert_eq!(
        harness.state().editor().undo_label().as_deref(),
        Some("Undo Add text")
    );
}

#[test]
fn the_pen_draws_a_path() {
    let mut harness = harness();
    harness.key_press(Key::P);
    harness.run();
    for world in [pos2(100.0, 100.0), pos2(200.0, 50.0), pos2(300.0, 150.0)] {
        let at = screen(&harness, world);
        click(&mut harness, at);
    }
    harness.key_press(Key::Enter);
    harness.run();
    let paths = layers_of(&harness, moshionly_core::NodeType::Path);
    assert_eq!(paths.len(), 1);
    assert_eq!(harness.state().tool(), moshionly_app::shell::Tool::Select);
    let layer = harness
        .state()
        .editor()
        .document()
        .get(&paths[0])
        .unwrap()
        .layer()
        .unwrap()
        .clone();
    assert!((layer.width - 200.0).abs() < 1.0 && (layer.height - 100.0).abs() < 1.0);
}

/// Dialogs that answer with fixed files.
struct FakeDialogs {
    open: Option<std::path::PathBuf>,
    save: Option<std::path::PathBuf>,
}

impl moshionly_app::dialogs::Dialogs for FakeDialogs {
    fn open_project(&self) -> Option<std::path::PathBuf> {
        self.open.clone()
    }

    fn save_project(&self, _suggested_name: &str) -> Option<std::path::PathBuf> {
        self.save.clone()
    }

    fn import_images(&self) -> Option<Vec<std::path::PathBuf>> {
        None
    }
}

/// A folder of its own for one test's files.
fn scratch(name: &str) -> std::path::PathBuf {
    let folder = std::env::temp_dir().join(format!("moshionly-app-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    folder
}

#[test]
fn unsaved_changes_are_asked_about_before_a_new_document() {
    let mut harness = harness();
    let card = screen(&harness, pos2(400.0, 650.0));
    click(&mut harness, card);
    harness.key_press(Key::ArrowRight);
    harness.run();
    assert!(harness.state().editor().has_unsaved_changes());

    // Cancel keeps everything as it was.
    harness.key_press_modifiers(Modifiers::COMMAND, Key::N);
    harness.run();
    assert!(harness.state().is_asking());
    harness.get_by_label("Cancel").click();
    harness.run();
    assert!(!harness.state().is_asking());
    assert!(
        harness
            .state()
            .editor()
            .document()
            .contains(&NodeId::from("card"))
    );

    // Don't save throws the changes away.
    harness.key_press_modifiers(Modifiers::COMMAND, Key::N);
    harness.run();
    harness.get_by_label("Don't save").click();
    harness.run();
    let document = harness.state().editor().document().clone();
    assert_eq!(document.name, "Untitled");
    assert_eq!(document.artboards().len(), 1);
    assert!(!document.contains(&NodeId::from("card")));
    assert_eq!(harness.state().project_name(), "Untitled");

    // The blank document has nothing to lose: another New does not ask,
    // and neither does closing the window.
    assert!(!harness.state().editor().has_unsaved_changes());
    harness.key_press_modifiers(Modifiers::COMMAND, Key::N);
    harness.run();
    assert!(!harness.state().is_asking());
    assert!(harness.state_mut().may_close());
}

#[test]
fn closing_with_unsaved_changes_asks_first() {
    let mut harness = harness();
    // Nothing to lose: the window may close.
    assert!(harness.state_mut().may_close());
    let card = screen(&harness, pos2(400.0, 650.0));
    click(&mut harness, card);
    harness.key_press(Key::ArrowRight);
    harness.run();
    assert!(!harness.state_mut().may_close());
    harness.run();
    assert!(harness.state().is_asking());
    harness.get_by_label("Don't save").click();
    harness.run();
    assert!(harness.state().is_closing(), "the window closes");
    assert!(harness.state_mut().may_close());
}

#[test]
fn closing_while_asked_about_a_new_project_closes_after_dont_save() {
    let mut harness = harness();
    let card = screen(&harness, pos2(400.0, 650.0));
    click(&mut harness, card);
    harness.key_press(Key::ArrowRight);
    harness.run();
    // Asked about the changes before a new project...
    harness.key_press_modifiers(Modifiers::COMMAND, Key::N);
    harness.run();
    assert!(harness.state().is_asking());
    assert!(
        harness
            .query_by_label_contains("before starting a new project")
            .is_some()
    );
    // ...the window is closed: the question is now about closing.
    assert!(!harness.state_mut().may_close());
    harness.run();
    assert!(harness.query_by_label_contains("before closing").is_some());
    harness.get_by_label("Don't save").click();
    harness.run();
    // The window closes; no new, untitled project took its place.
    assert!(harness.state().is_closing());
    assert!(harness.state_mut().may_close());
    assert!(
        harness
            .state()
            .editor()
            .document()
            .contains(&NodeId::from("card"))
    );
    assert_ne!(harness.state().project_name(), "Untitled");
}

#[test]
fn projects_open_and_save_through_the_dialogs() {
    let folder = scratch("files");
    let saved = folder.join("copy.moshi");
    let mut harness = harness();
    harness.state_mut().set_dialogs(Box::new(FakeDialogs {
        open: Some(DEMO.into()),
        save: Some(saved.clone()),
    }));
    // Save as writes the file and makes it the project's.
    harness.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::S);
    harness.run();
    assert!(saved.exists());
    assert!(!harness.state().editor().has_unsaved_changes());
    assert_eq!(harness.state().settings().recent.first(), Some(&saved));
    // A change and a plain save.
    let card = screen(&harness, pos2(400.0, 650.0));
    click(&mut harness, card);
    harness.key_press(Key::ArrowDown);
    harness.run();
    harness.key_press_modifiers(Modifiers::COMMAND, Key::S);
    harness.run();
    assert!(!harness.state().editor().has_unsaved_changes());
    let reread = moshionly_core::io::load(&saved).unwrap();
    let y = reread
        .get(&NodeId::from("card"))
        .unwrap()
        .layer()
        .unwrap()
        .y;
    assert_eq!(y, 341.0);
    // Opening asks for a file and replaces the document.
    harness.key_press_modifiers(Modifiers::COMMAND, Key::O);
    harness.run();
    let y = position(&harness, "card").1;
    assert_eq!(y, 340.0, "the demo as it is on disk");
    assert!(selection(&harness).is_empty());
    let _ = std::fs::remove_dir_all(&folder);
}

/// A project file `file` with one empty artboard, named `name`.
fn named_project(file: &std::path::Path, name: &str) {
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(
        file,
        format!(
            r#"{{"format":"moshionly","version":1,"name":"{name}","nodes":[
            {{"id":"scene","parent":null,"index":"a0","type":"artboard","width":1080,"height":1080}}
            ]}}"#
        ),
    )
    .unwrap();
}

/// Saves the project in `harness` as `file` with Save As, in a folder
/// that is there, as a dialog's is.
fn save_as(harness: &mut Harness<'_, Shell>, file: &std::path::Path) {
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    harness.state_mut().set_dialogs(Box::new(FakeDialogs {
        open: None,
        save: Some(file.to_path_buf()),
    }));
    harness.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::S);
    harness.run();
    assert!(file.exists());
}

#[test]
fn save_as_names_the_project_after_its_new_file_unless_it_has_its_own_name() {
    let folder = scratch("save-as-names");
    let _ = std::fs::remove_dir_all(&folder);
    let title = |harness: &Harness<'_, Shell>| {
        moshionly_app::app::window_title(
            &harness.state().project_name(),
            harness.state().editor().has_unsaved_changes(),
        )
    };
    let saved_name = |file: &std::path::Path| moshionly_core::io::load(file).unwrap().name;

    // Named after its old file, as a project saved once is: it follows
    // the file, in the title, the top bar and the file itself.
    let old = folder.join("q04b_a.moshi");
    named_project(&old, "q04b_a");
    let mut harness = harness_on(&old);
    let new = folder.join("other/b04.moshi");
    save_as(&mut harness, &new);
    assert_eq!(harness.state().project_name(), "b04");
    assert_eq!(title(&harness), "b04 – Moshionly");
    assert!(
        harness.query_by_label("Project name: b04").is_some(),
        "the top bar"
    );
    assert_eq!(saved_name(&new), "b04");
    assert_eq!(
        harness.state().settings().recent.first(),
        Some(&std::path::absolute(&new).unwrap())
    );
    assert!(!harness.state().editor().has_unsaved_changes());

    // A name of its own stays.
    let draft = folder.join("draft.moshi");
    named_project(&draft, "Launch teaser");
    let mut harness = harness_on(&draft);
    let last = folder.join("final.moshi");
    save_as(&mut harness, &last);
    assert_eq!(harness.state().project_name(), "Launch teaser");
    assert_eq!(saved_name(&last), "Launch teaser");

    // A new project takes its first file's name.
    harness.key_press_modifiers(Modifiers::COMMAND, Key::N);
    harness.run();
    assert_eq!(harness.state().project_name(), "Untitled");
    let first = folder.join("teaser.moshi");
    save_as(&mut harness, &first);
    assert_eq!(harness.state().project_name(), "teaser");
    assert_eq!(title(&harness), "teaser – Moshionly");
    assert_eq!(saved_name(&first), "teaser");

    // A Save As that cannot be written (a file stands where its folder
    // should be) leaves the name, the file and the saved state alone.
    let blocked = first.join("trailer.moshi");
    harness.state_mut().set_dialogs(Box::new(FakeDialogs {
        open: None,
        save: Some(blocked.clone()),
    }));
    harness.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::S);
    harness.run();
    assert!(!blocked.exists());
    assert_eq!(harness.state().project_name(), "teaser");
    assert_eq!(title(&harness), "teaser – Moshionly");
    assert!(!harness.state().editor().has_unsaved_changes());
    assert_eq!(
        harness.state().editor().session().path(),
        Some(std::path::absolute(&first).unwrap())
    );
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn a_broken_file_is_refused_in_plain_words() {
    let folder = scratch("broken");
    let broken = folder.join("broken.moshi");
    std::fs::write(&broken, "this is not a project").unwrap();
    let mut harness = harness();
    harness.state_mut().open_path(&broken);
    harness.run();
    // The demo is still open.
    assert!(
        harness
            .state()
            .editor()
            .document()
            .contains(&NodeId::from("card"))
    );
    assert!(!harness.state().settings().recent.contains(&broken));
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn layers_copy_paste_duplicate_and_group() {
    let mut harness = harness();
    let card = screen(&harness, pos2(400.0, 650.0));
    click(&mut harness, card);
    harness.event(egui::Event::Copy);
    harness.step();
    let copied = harness
        .output()
        .platform_output
        .commands
        .iter()
        .find_map(|command| match command {
            egui::OutputCommand::CopyText(text) => Some(text.clone()),
            _ => None,
        })
        .expect("the card went on the clipboard");
    assert!(copied.contains("\"moshionly\":\"clipboard\""));
    harness.run();

    // The card is a frame, and the group made around it a plain group: both
    // are boxes that hold layers.
    let groups = |harness: &Harness<'_, Shell>| {
        let mut boxes = layers_of(harness, moshionly_core::NodeType::Group);
        boxes.extend(layers_of(harness, moshionly_core::NodeType::Frame));
        boxes
    };
    harness.event(egui::Event::Paste(copied));
    harness.run();
    assert_eq!(groups(&harness).len(), 2);
    let pasted = harness
        .state()
        .editor()
        .selection
        .single()
        .cloned()
        .unwrap();
    assert_ne!(pasted, NodeId::from("card"));

    harness.key_press_modifiers(Modifiers::COMMAND, Key::D);
    harness.run();
    assert_eq!(groups(&harness).len(), 3);

    harness.key_press_modifiers(Modifiers::COMMAND, Key::G);
    harness.run();
    assert_eq!(groups(&harness).len(), 4, "a group around the duplicate");
    harness.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::G);
    harness.run();
    assert_eq!(groups(&harness).len(), 3);

    // Text that is not ours is not pasted.
    harness.event(egui::Event::Paste("hello".to_owned()));
    harness.run();
    assert_eq!(groups(&harness).len(), 3);
}

#[test]
fn layers_move_in_the_stacking_order() {
    let mut harness = harness();
    harness
        .state_mut()
        .editor_mut()
        .selection
        .select(NodeId::from("title"));
    harness.run();
    let order = |harness: &Harness<'_, Shell>| -> Vec<String> {
        harness
            .state()
            .editor()
            .document()
            .children(&NodeId::from("card"), moshionly_core::Family::Layer)
            .iter()
            .map(|id| id.to_string())
            .collect()
    };
    assert_eq!(order(&harness), ["accent", "title", "raised", "dot"]);
    harness.key_press_modifiers(Modifiers::COMMAND, Key::CloseBracket);
    harness.run();
    assert_eq!(order(&harness), ["accent", "raised", "title", "dot"]);
    harness.key_press_modifiers(Modifiers::COMMAND | Modifiers::ALT, Key::OpenBracket);
    harness.run();
    assert_eq!(order(&harness), ["title", "accent", "raised", "dot"]);
}

/// The rectangle of the first widget named `label`: in the layer list
/// that is the row, which comes before the timeline's.
fn rect_of(harness: &Harness<'_, Shell>, label: &str) -> egui::Rect {
    harness
        .get_all_by_label(label)
        .next()
        .unwrap_or_else(|| panic!("nothing named {label}"))
        .rect()
}

#[test]
fn a_double_click_renames_a_row() {
    let mut harness = harness();
    let card = rect_of(&harness, "Card").center();
    double_click(&mut harness, card);
    let field = harness.get_by_label("Layer name");
    field.type_text(" front");
    harness.run();
    harness.key_press(Key::Enter);
    harness.run();
    let document = harness.state().editor().document().clone();
    assert_eq!(
        document.get(&NodeId::from("card")).unwrap().name(),
        "Card front"
    );
    assert_eq!(
        harness.state().editor().undo_label().as_deref(),
        Some("Undo Rename")
    );
}

#[test]
fn switching_to_the_components_tab_ends_a_rename() {
    let mut harness = harness();
    let card = rect_of(&harness, "Card").center();
    double_click(&mut harness, card);
    harness.get_by_label("Layer name").type_text(" front");
    harness.run();
    let components = rect_of(&harness, "Components").center();
    click(&mut harness, components);
    // What was typed is kept, as when clicking anywhere else.
    let document = harness.state().editor().document().clone();
    assert_eq!(
        document.get(&NodeId::from("card")).unwrap().name(),
        "Card front"
    );
    // No name field is left open: Escape deselects again.
    assert_eq!(selection(&harness), ["card"]);
    harness.key_press(Key::Escape);
    harness.run();
    assert!(selection(&harness).is_empty());
    // Back on the layers, the field does not come back.
    let layers = rect_of(&harness, "Layers").center();
    click(&mut harness, layers);
    assert!(harness.query_by_label("Layer name").is_none());
}

#[test]
fn dragging_a_row_moves_the_layer_out_of_its_group() {
    let mut harness = harness();
    // Selecting the dot opens the card's row.
    harness
        .state_mut()
        .editor_mut()
        .selection
        .select(NodeId::from("dot"));
    harness.run();
    let dot = rect_of(&harness, "Dot");
    let card = rect_of(&harness, "Card");
    // Onto the top edge of the card's row: just above it, out of it.
    drag(
        &mut harness,
        dot.center(),
        egui::pos2(card.center().x, card.top() + 2.0),
    );
    let document = harness.state().editor().document().clone();
    let dot = document.get(&NodeId::from("dot")).unwrap();
    assert_eq!(dot.parent, Some(NodeId::from("scene")));
    // It stayed where it was on the artboard.
    let layer = dot.layer().unwrap();
    assert_eq!((layer.x, layer.y), (240.0 + 500.0, 340.0 + 300.0));
}

/// The first widget named `name` that is not a slider: a slider and its
/// numeric field share a name.
fn field<'h>(harness: &'h Harness<'_, Shell>, name: &'h str) -> egui_kittest::Node<'h> {
    harness
        .get_all_by_label(name)
        .find(|node| node.accesskit_node().role() != egui::accesskit::Role::Slider)
        .unwrap_or_else(|| panic!("no field named {name}"))
}

/// Types `text` into the numeric field named `name` and presses Enter.
/// The field is clicked through accessibility, so it may be scrolled out of
/// view.
fn type_into(harness: &mut Harness<'_, Shell>, name: &str, text: &str) {
    field(harness, name).click_accesskit();
    harness.run();
    field(harness, name).type_text(text);
    harness.run();
    harness.key_press(Key::Enter);
    harness.run();
}

#[test]
fn the_inspector_edits_text_appearance_and_effects() {
    let mut harness = harness();
    harness
        .state_mut()
        .editor_mut()
        .selection
        .select(NodeId::from("title"));
    harness.run();
    type_into(&mut harness, "Font size", "80");
    type_into(&mut harness, "Opacity", "50");
    let document = harness.state().editor().document().clone();
    let title = document.get(&NodeId::from("title")).unwrap();
    let text = moshionly_app::editor::inspect::text_of(title).unwrap();
    assert_eq!(text.font_size, 80.0);
    assert_eq!(text.layer.opacity, 50.0);
    // Nonsense is refused and changes nothing.
    type_into(&mut harness, "Font size", "big");
    let document = harness.state().editor().document().clone();
    let text =
        moshionly_app::editor::inspect::text_of(document.get(&NodeId::from("title")).unwrap())
            .unwrap();
    assert_eq!(text.font_size, 80.0);
    // A shadow is added from the Effects section's menu and its blur set.
    harness.get_by_label("Add effect").click_accesskit();
    harness.run();
    harness.get_by_label("Add shadow").click_accesskit();
    harness.run();
    type_into(&mut harness, "Shadow blur", "20");
    let document = harness.state().editor().document().clone();
    let shadow = document
        .get(&NodeId::from("title"))
        .unwrap()
        .layer()
        .unwrap()
        .shadow
        .unwrap();
    assert_eq!(shadow.blur, 20.0);
}

#[test]
fn mixed_values_show_as_mixed_and_set_every_layer() {
    let mut harness = harness();
    harness
        .state_mut()
        .editor_mut()
        .selection
        .set([NodeId::from("title"), NodeId::from("raised")]);
    harness.run();
    // The two texts differ in size: the field says so.
    assert!(harness.query_by_label("Font size").is_some());
    let field = harness.get_by_label("Font size");
    assert_eq!(field.accesskit_node().value().as_deref(), Some("Mixed"));
    type_into(&mut harness, "Font size", "30");
    let document = harness.state().editor().document().clone();
    for id in ["title", "raised"] {
        let text =
            moshionly_app::editor::inspect::text_of(document.get(&NodeId::from(id)).unwrap())
                .unwrap();
        assert_eq!(text.font_size, 30.0, "{id}");
    }
}

#[test]
fn a_gradient_filled_layer_can_be_selected() {
    let mut harness = harness();
    // The demo's accent bar has a two-stop gradient. Each stop has a colour
    // field of its own; one shared name used to clash and panic.
    harness
        .state_mut()
        .editor_mut()
        .selection
        .select(NodeId::from("accent"));
    harness.run();
    harness.run();
    assert!(harness.query_by_label("Gradient stop 1 colour").is_some());
    assert!(harness.query_by_label("Gradient stop 2 colour").is_some());
}

/// The fill of a layer, as the document has it.
fn fill_of(harness: &Harness<'_, Shell>, id: &str) -> moshionly_core::model::Paint {
    let document = harness.state().editor().document().clone();
    document
        .get(&NodeId::from(id))
        .unwrap()
        .data
        .fill()
        .cloned()
        .unwrap()
}

#[test]
fn each_gradient_stop_shows_its_position_at_the_narrowest_inspector() {
    let mut harness = harness();
    let narrowest = theme::Theme::of_ctx(&harness.ctx).size.panel_min;
    harness.state_mut().panels_mut().right = narrowest;
    harness
        .state_mut()
        .editor_mut()
        .selection
        .select(NodeId::from("accent"));
    harness.run();
    harness.run();

    let theme = theme::Theme::of_ctx(&harness.ctx);
    let shell = harness.state();
    let inspector = moshionly_app::shell::ShellLayout::arrange(
        harness.ctx.content_rect(),
        &shell.settings().panels,
        &theme.size,
        shell.settings().layout,
    )
    .right;
    assert_eq!(inspector.width(), narrowest);
    // The widest position there is, as the field writes it.
    let widest = harness.ctx.fonts_mut(|fonts| {
        fonts
            .layout_no_wrap("100%".to_owned(), theme.body(), egui::Color32::WHITE)
            .size()
            .x
    });
    for (stop, value) in [(1, 0.0), (2, 100.0)] {
        let name = format!("Gradient stop {stop} position");
        let position = field(&harness, &name);
        assert_eq!(position.accesskit_node().numeric_value(), Some(value));
        let rect = position.rect();
        let colour = harness
            .get_by_label(&format!("Gradient stop {stop} colour"))
            .rect();
        assert!(
            inspector.contains_rect(rect) && inspector.contains_rect(colour),
            "stop {stop} fits in the inspector: {rect:?} {colour:?} in {inspector:?}"
        );
        assert!(
            rect.width() - 2.0 * theme.space.sm >= widest,
            "\"100%\" fits in the position field: {rect:?}"
        );
        assert!(rect.right() < colour.left(), "the position comes first");
    }

    // Typing a position moves the stop; it cannot pass its neighbour.
    type_into(&mut harness, "Gradient stop 1 position", "30");
    let moshionly_core::model::Paint::Gradient(gradient) = fill_of(&harness, "accent") else {
        panic!("still a gradient");
    };
    assert_eq!(gradient.stops()[0].offset, 0.3);
    type_into(&mut harness, "Gradient stop 2 position", "10");
    let moshionly_core::model::Paint::Gradient(gradient) = fill_of(&harness, "accent") else {
        panic!("still a gradient");
    };
    assert_eq!(gradient.stops()[1].offset, 0.3);
}

/// The gradient fill of a layer, as the document has it.
fn gradient_of(harness: &Harness<'_, Shell>, id: &str) -> moshionly_core::model::Gradient {
    let moshionly_core::model::Paint::Gradient(gradient) = fill_of(harness, id) else {
        panic!("{id} has a gradient");
    };
    gradient
}

/// The line of a linear gradient: where it starts and ends.
fn gradient_line(gradient: &moshionly_core::model::Gradient) -> ([f64; 2], [f64; 2]) {
    let moshionly_core::model::Gradient::LinearGradient(line) = gradient else {
        panic!("a linear gradient");
    };
    (line.start, line.end)
}

/// The demo's accent bar selected, with its gradient showing.
fn harness_on_the_accent_bar() -> Harness<'static, Shell> {
    let mut harness = harness();
    harness
        .state_mut()
        .editor_mut()
        .selection
        .select(NodeId::from("accent"));
    harness.run();
    harness.run();
    harness
}

/// `width` and `height` of a layer, as the document has them.
fn size_of(harness: &Harness<'_, Shell>, id: &str) -> (f64, f64) {
    let document = harness.state().editor().document().clone();
    let layer = document.get(&NodeId::from(id)).unwrap().layer().unwrap();
    (layer.width, layer.height)
}

/// The point at `offset` (0 to 1) along the gradient bar, on screen.
fn on_the_bar(harness: &Harness<'_, Shell>, offset: f32) -> Pos2 {
    let bar = harness.get_by_label("Gradient bar").rect();
    pos2(bar.left() + bar.width() * offset, bar.center().y)
}

#[test]
fn clicking_the_gradient_bar_adds_a_stop_in_the_colour_there() {
    let mut harness = harness_on_the_accent_bar();
    let at = on_the_bar(&harness, 0.5);
    click(&mut harness, at);
    let gradient = gradient_of(&harness, "accent");
    let stops = gradient.stops();
    assert_eq!(stops.len(), 3);
    assert!((stops[1].offset - 0.5).abs() < 0.02, "{stops:?}");
    // Between the blue and the violet the demo starts from.
    let (from, to) = (stops[0].color, stops[2].color);
    for (middle, ends) in [
        (stops[1].color.r, (from.r, to.r)),
        (stops[1].color.g, (from.g, to.g)),
        (stops[1].color.b, (from.b, to.b)),
    ] {
        assert!(middle >= ends.0.min(ends.1) && middle <= ends.0.max(ends.1));
    }
    assert!(harness.query_by_label("Gradient stop 3 colour").is_some());
    // One undo step, which takes the stop away again.
    assert_eq!(
        harness.state().editor().undo_label().as_deref(),
        Some("Undo Add gradient stop")
    );
    harness.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    harness.run();
    assert_eq!(gradient_of(&harness, "accent").stops().len(), 2);
}

#[test]
fn the_plus_and_minus_add_and_remove_a_stop_and_two_stay() {
    let mut harness = harness_on_the_accent_bar();
    // A gradient keeps two stops: with two there is nothing to remove.
    assert!(
        harness
            .get_by_label("Remove stop")
            .accesskit_node()
            .is_disabled()
    );
    harness.get_by_label("Add stop").click();
    harness.run();
    let stops = gradient_of(&harness, "accent").stops().to_vec();
    assert_eq!(stops.len(), 3);
    // In the middle of the widest gap, and selected.
    assert_eq!(stops[1].offset, 0.5);
    assert!(
        !harness
            .get_by_label("Remove stop")
            .accesskit_node()
            .is_disabled()
    );
    harness.get_by_label("Remove stop").click();
    harness.run();
    assert_eq!(gradient_of(&harness, "accent").stops().len(), 2);
    assert_eq!(
        harness.state().editor().undo_label().as_deref(),
        Some("Undo Remove gradient stop")
    );
    // With two left the button is out, and nothing is removed.
    harness.get_by_label("Remove stop").click();
    harness.run();
    assert_eq!(gradient_of(&harness, "accent").stops().len(), 2);
    assert_eq!(
        harness.state().editor().undo_label().as_deref(),
        Some("Undo Remove gradient stop"),
        "no step was made"
    );
}

#[test]
fn a_position_typed_and_not_entered_goes_to_its_stop_when_flip_is_clicked() {
    let mut harness = harness_on_the_accent_bar();
    harness.get_by_label("Add stop").click();
    harness.run();
    let last = gradient_of(&harness, "accent").stops()[2].color;
    // The field loses the keyboard on the very click of Flip.
    field(&harness, "Gradient stop 3 position").click_accesskit();
    harness.run();
    field(&harness, "Gradient stop 3 position").type_text("70");
    harness.run();
    harness.get_by_label("Flip colours").click();
    harness.run();
    let stops = gradient_of(&harness, "accent").stops().to_vec();
    let offsets: Vec<f64> = stops.iter().map(|stop| stop.offset).collect();
    assert_eq!(offsets, [0.3, 0.5, 1.0]);
    assert_eq!(stops[0].color, last, "and the colours turned");
}

#[test]
fn delete_takes_the_selected_stop_away_and_not_the_layer() {
    let mut harness = harness_on_the_accent_bar();
    harness.get_by_label("Add stop").click();
    harness.run();
    harness.get_by_label("Gradient bar stop 2").click();
    harness.run();
    harness.key_press(Key::Delete);
    harness.run();
    assert_eq!(gradient_of(&harness, "accent").stops().len(), 2);
    assert_eq!(selection(&harness), ["accent"], "the layer stays");
    assert!(
        harness
            .state()
            .editor()
            .document()
            .get(&NodeId::from("accent"))
            .is_some()
    );
    // The last two stops stay, and still the layer does.
    harness.get_by_label("Gradient bar stop 1").click();
    harness.run();
    harness.key_press(Key::Delete);
    harness.run();
    assert_eq!(gradient_of(&harness, "accent").stops().len(), 2);
    assert!(
        harness
            .state()
            .editor()
            .document()
            .get(&NodeId::from("accent"))
            .is_some()
    );
}

/// Whether the layer `id` is still in the document.
fn has_layer(harness: &Harness<'_, Shell>, id: &str) -> bool {
    let document = harness.state().editor().document().clone();
    document.get(&NodeId::from(id)).is_some()
}

#[test]
fn delete_takes_the_stop_just_added_away_and_not_the_layer() {
    // Added with a click on the bar, or with the plus: the new stop is the
    // selected one, and Delete is for it before any click on its marker.
    for add in ["bar", "plus"] {
        let mut harness = harness_on_the_accent_bar();
        match add {
            "bar" => {
                let at = on_the_bar(&harness, 0.5);
                click(&mut harness, at);
            }
            _ => {
                harness.get_by_label("Add stop").click();
                harness.run();
            }
        }
        assert_eq!(gradient_of(&harness, "accent").stops().len(), 3, "{add}");
        harness.key_press(Key::Delete);
        harness.run();
        assert_eq!(gradient_of(&harness, "accent").stops().len(), 2, "{add}");
        assert!(has_layer(&harness, "accent"), "{add}: the layer stays");
        // The bar keeps the key while it is the thing being edited: with
        // two stops there is nothing to take, and the layer still stays.
        harness.key_press(Key::Delete);
        harness.run();
        assert!(has_layer(&harness, "accent"), "{add}: still there");
    }
}

#[test]
fn delete_keeps_going_to_the_bar_after_it_took_the_last_stop_away() {
    let mut harness = harness_on_the_accent_bar();
    harness.get_by_label("Add stop").click();
    harness.run();
    // The last marker goes: the selection moves to the one before it.
    harness.get_by_label("Gradient bar stop 3").click();
    harness.run();
    harness.key_press(Key::Delete);
    harness.run();
    assert_eq!(gradient_of(&harness, "accent").stops().len(), 2);
    harness.key_press(Key::Delete);
    harness.run();
    assert!(has_layer(&harness, "accent"));
}

#[test]
fn delete_goes_to_the_bar_after_the_minus_button_took_a_stop_away() {
    let mut harness = harness_on_the_accent_bar();
    for _ in 0..2 {
        harness.get_by_label("Add stop").click();
        harness.run();
    }
    assert_eq!(gradient_of(&harness, "accent").stops().len(), 4);
    harness.get_by_label("Remove stop").click();
    harness.run();
    harness.key_press(Key::Delete);
    harness.run();
    assert_eq!(gradient_of(&harness, "accent").stops().len(), 2);
    assert!(has_layer(&harness, "accent"));
}

#[test]
fn dragging_a_marker_moves_its_stop_as_one_step_and_not_past_its_neighbour() {
    let mut harness = harness_on_the_accent_bar();
    harness.get_by_label("Add stop").click();
    harness.run();
    let marker = harness.get_by_label("Gradient bar stop 2").rect().center();
    let target = pos2(on_the_bar(&harness, 0.25).x, marker.y);
    drag(&mut harness, marker, target);
    let stops = gradient_of(&harness, "accent").stops().to_vec();
    assert!((stops[1].offset - 0.25).abs() < 0.02, "{stops:?}");
    assert_eq!(
        harness.state().editor().undo_label().as_deref(),
        Some("Undo Change fill")
    );
    harness.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    harness.run();
    // The whole drag was one step: back to the stop's place before it.
    let stops = gradient_of(&harness, "accent").stops().to_vec();
    assert_eq!(stops.len(), 3);
    assert_eq!(stops[1].offset, 0.5);
    // Pulled past the end stop it stops there.
    let marker = harness.get_by_label("Gradient bar stop 2").rect().center();
    let beyond = pos2(on_the_bar(&harness, 1.0).x + 40.0, marker.y);
    drag(&mut harness, marker, beyond);
    let stops = gradient_of(&harness, "accent").stops().to_vec();
    assert_eq!(stops[1].offset, 1.0);
}

#[test]
fn a_marker_held_off_centre_moves_by_the_distance_dragged() {
    let mut harness = harness_on_the_accent_bar();
    harness.get_by_label("Add stop").click();
    harness.run();
    let width = harness.get_by_label("Gradient bar").rect().width();
    let marker = harness.get_by_label("Gradient bar stop 2").rect().center();
    // Held 5 points right of its middle and pulled 20 further right: the
    // stop does not jump to the pointer first.
    let from = marker + vec2(5.0, 0.0);
    drag(&mut harness, from, from + vec2(20.0, 0.0));
    let offset = gradient_of(&harness, "accent").stops()[1].offset;
    let expected = 0.5 + f64::from(20.0 / width);
    assert!((offset - expected).abs() < 0.005, "{offset} not {expected}");
}

#[test]
fn rotating_and_flipping_turn_the_gradient_and_its_colours() {
    let mut harness = harness_on_the_accent_bar();
    let first = gradient_of(&harness, "accent").stops()[0].color;
    harness.get_by_label("Rotate 90°").click();
    harness.run();
    // The bar was drawn from left to right: a quarter turn clockwise runs
    // it from top to bottom, edge to edge though the bar is so wide.
    let gradient = gradient_of(&harness, "accent");
    assert_eq!(gradient_line(&gradient), ([0.5, 0.0], [0.5, 1.0]));
    assert_eq!(
        harness.state().editor().undo_label().as_deref(),
        Some("Undo Rotate gradient")
    );
    harness.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    harness.run();
    assert_eq!(
        gradient_line(&gradient_of(&harness, "accent")),
        ([0.0, 0.5], [1.0, 0.5])
    );
    // Flipping puts the colours the other way round and leaves the line.
    harness.get_by_label("Flip colours").click();
    harness.run();
    let gradient = gradient_of(&harness, "accent");
    assert_eq!(gradient.stops()[1].color, first);
    assert_eq!(gradient_line(&gradient), ([0.0, 0.5], [1.0, 0.5]));
    // The stops' own rows follow.
    assert_eq!(
        field(&harness, "Gradient stop 2 position")
            .accesskit_node()
            .numeric_value(),
        Some(100.0)
    );
}

#[test]
fn an_angle_typed_gives_the_gradient_that_direction() {
    let mut harness = harness_on_the_accent_bar();
    assert_eq!(
        field(&harness, "Gradient angle")
            .accesskit_node()
            .numeric_value(),
        Some(0.0)
    );
    type_into(&mut harness, "Gradient angle", "90");
    // Top to bottom, edge to edge, on a bar that is much wider than tall.
    let gradient = gradient_of(&harness, "accent");
    assert_eq!(gradient_line(&gradient), ([0.5, 0.0], [0.5, 1.0]));
    assert_eq!(
        harness.state().editor().undo_label().as_deref(),
        Some("Undo Change gradient angle")
    );
    assert_eq!(
        field(&harness, "Gradient angle")
            .accesskit_node()
            .numeric_value(),
        Some(90.0)
    );
}

#[test]
fn changing_the_kind_keeps_the_colours_and_the_direction() {
    let mut harness = harness_on_the_accent_bar();
    type_into(&mut harness, "Gradient angle", "90");
    let colors: Vec<_> = gradient_of(&harness, "accent")
        .stops()
        .iter()
        .map(|stop| stop.color)
        .collect();
    harness
        .get_by_label("Fill paint: Linear gradient")
        .click_accesskit();
    harness.run();
    harness.get_by_label("Radial gradient").click();
    harness.run();
    let gradient = gradient_of(&harness, "accent");
    let moshionly_core::model::Gradient::RadialGradient(radial) = &gradient else {
        panic!("a radial gradient");
    };
    // Turned the way the line ran, round the middle of it.
    assert_eq!(radial.rotation, 90.0);
    assert_eq!(radial.center, [0.5, 0.5]);
    let kept: Vec<_> = gradient.stops().iter().map(|stop| stop.color).collect();
    assert_eq!(kept, colors);
    assert_eq!(
        field(&harness, "Gradient rotation")
            .accesskit_node()
            .numeric_value(),
        Some(90.0)
    );
    // Going back gives the line again, not the default top-to-bottom one.
    harness
        .get_by_label("Fill paint: Radial gradient")
        .click_accesskit();
    harness.run();
    harness.get_by_label("Linear gradient").click();
    harness.run();
    let (start, end) = gradient_line(&gradient_of(&harness, "accent"));
    assert!((start[0] - 0.5).abs() < 1e-3 && (end[0] - 0.5).abs() < 1e-3);
    assert!(start[1] < end[1]);
}

/// Where the demo's accent bar has the end of its gradient on screen: the
/// bar is 600 wide at the card's origin, and its gradient runs along the
/// middle of it.
fn accent_end(harness: &Harness<'_, Shell>, offset: f32) -> Pos2 {
    screen(harness, pos2(240.0 + 600.0 * offset, 346.0))
}

#[test]
fn dragging_a_gradients_end_on_the_canvas_changes_the_gradient_not_the_layer() {
    let mut harness = harness_on_the_accent_bar();
    let width = size_of(&harness, "accent").0;
    // The end sits on the bar's right edge, where the box would resize.
    let (from, to) = (accent_end(&harness, 1.0), accent_end(&harness, 0.5));
    drag(&mut harness, from, to);
    let (start, end) = gradient_line(&gradient_of(&harness, "accent"));
    assert_eq!(start, [0.0, 0.5]);
    assert!(
        (end[0] - 0.5).abs() < 0.02 && (end[1] - 0.5).abs() < 0.1,
        "{end:?}"
    );
    assert_eq!(
        size_of(&harness, "accent").0,
        width,
        "the layer did not resize"
    );
    // One undo step for the whole drag.
    assert_eq!(
        harness.state().editor().undo_label().as_deref(),
        Some("Undo Change fill")
    );
    harness.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    harness.run();
    assert_eq!(
        gradient_line(&gradient_of(&harness, "accent")),
        ([0.0, 0.5], [1.0, 0.5])
    );
    // The field shows the new direction while it is dragged, and again after.
    assert_eq!(
        field(&harness, "Gradient angle")
            .accesskit_node()
            .numeric_value(),
        Some(0.0)
    );
}

#[test]
fn shift_holds_a_dragged_gradient_to_45_degrees() {
    let mut harness = harness_on_the_accent_bar();
    let from = accent_end(&harness, 1.0);
    // Pulled out to a slant of about 40° from the start.
    let to = accent_end(&harness, 0.0) + vec2(60.0, 50.0);
    harness.event(egui::Event::ModifiersChanged(Modifiers::SHIFT));
    drag(&mut harness, from, to);
    harness.event(egui::Event::ModifiersChanged(Modifiers::NONE));
    harness.run();
    let gradient = gradient_of(&harness, "accent");
    let angle = moshionly_app::editor::gradient::angle(&gradient, (600.0, 12.0));
    assert!((angle - 45.0).abs() < 0.5, "{angle}");
    // Without Shift the same drag keeps the slant it was given.
    harness.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    harness.run();
    drag(&mut harness, from, to);
    let gradient = gradient_of(&harness, "accent");
    let angle = moshionly_app::editor::gradient::angle(&gradient, (600.0, 12.0));
    assert!((angle - 45.0).abs() > 2.0, "{angle}");
}

#[test]
fn the_gradients_handles_go_when_its_section_is_closed() {
    let mut harness = harness_on_the_accent_bar();
    harness.state_mut().inspector_mut().set_fill_open(false);
    harness.run();
    let width = size_of(&harness, "accent").0;
    // The same drag now takes hold of the box's edge and resizes the bar.
    let (from, to) = (accent_end(&harness, 1.0), accent_end(&harness, 0.5));
    drag(&mut harness, from, to);
    assert_eq!(
        gradient_line(&gradient_of(&harness, "accent")),
        ([0.0, 0.5], [1.0, 0.5])
    );
    assert!(size_of(&harness, "accent").0 < width);
}

#[test]
fn the_gradients_handles_go_while_the_chat_tab_is_shown() {
    let mut harness = harness_on_the_accent_bar();
    harness.key_press_modifiers(Modifiers::COMMAND, Key::J);
    harness.run();
    assert!(harness.state().is_vibe_showing());
    let width = size_of(&harness, "accent").0;
    // The inspector is not on screen, and the Fill section is only open
    // behind the chat: the same drag takes hold of the box's edge.
    let (from, to) = (accent_end(&harness, 1.0), accent_end(&harness, 0.5));
    drag(&mut harness, from, to);
    assert_eq!(
        gradient_line(&gradient_of(&harness, "accent")),
        ([0.0, 0.5], [1.0, 0.5])
    );
    assert!(size_of(&harness, "accent").0 < width);
}

#[test]
fn a_thin_gradient_layer_can_still_be_resized_from_its_corner_and_its_side() {
    // The bar is 12 high, so only a few points on screen: its gradient's ends,
    // on the middle of its two short sides, are within reach of all of it.
    for (name, at, pull) in [
        ("corner", pos2(240.0, 340.0), vec2(-40.0, -30.0)),
        ("long side", pos2(540.0, 340.0), vec2(0.0, -30.0)),
    ] {
        let mut harness = harness_on_the_accent_bar();
        let (width, height) = size_of(&harness, "accent");
        let from = screen(&harness, at);
        drag(&mut harness, from, from + pull);
        let (wider, taller) = size_of(&harness, "accent");
        assert!(
            wider >= width && taller > height,
            "{name}: {wider} x {taller}"
        );
        assert_eq!(
            gradient_line(&gradient_of(&harness, "accent")),
            ([0.0, 0.5], [1.0, 0.5]),
            "{name}: the gradient stayed"
        );
    }
}

#[test]
fn layers_that_share_a_gradient_are_edited_together_and_others_show_mixed() {
    let mut harness = harness();
    let accent = serde_json::to_value(fill_of(&harness, "accent")).unwrap();
    harness
        .state_mut()
        .editor_mut()
        .apply(
            "Test",
            &[moshionly_core::Edit::set("dot", "fill", accent.clone())],
        )
        .unwrap();
    harness
        .state_mut()
        .editor_mut()
        .selection
        .set([NodeId::from("accent"), NodeId::from("dot")]);
    harness.run();
    harness.run();
    harness.get_by_label("Flip colours").click();
    harness.run();
    for id in ["accent", "dot"] {
        assert_eq!(
            gradient_of(&harness, id).stops()[1].color,
            Color::rgb(0x0D, 0x99, 0xFF)
        );
    }
    // Different gradients: the kind says so, and the rows for one are not
    // offered for both.
    harness
        .state_mut()
        .editor_mut()
        .apply(
            "Test",
            &[moshionly_core::Edit::set("dot", "fill", "#FF0000")],
        )
        .unwrap();
    harness.run();
    harness.run();
    assert!(harness.query_by_label("Fill paint: Mixed").is_some());
    assert!(harness.query_by_label("Flip colours").is_none());
}

#[test]
fn the_angle_says_it_is_judged_on_the_first_layer_when_shapes_differ() {
    let mut harness = harness();
    let accent = serde_json::to_value(fill_of(&harness, "accent")).unwrap();
    harness
        .state_mut()
        .editor_mut()
        .apply(
            "Test",
            &[moshionly_core::Edit::set("dot", "fill", accent.clone())],
        )
        .unwrap();
    let note = "The angle fits the first selected layer's shape.";
    // One layer, or layers of one shape: nothing to say.
    harness
        .state_mut()
        .editor_mut()
        .selection
        .select(NodeId::from("accent"));
    harness.run();
    harness.run();
    assert!(harness.query_by_label(note).is_none());
    // A wide bar and a round dot share the gradient.
    assert_ne!(size_of(&harness, "accent"), size_of(&harness, "dot"));
    harness
        .state_mut()
        .editor_mut()
        .selection
        .set([NodeId::from("accent"), NodeId::from("dot")]);
    harness.run();
    harness.run();
    assert!(harness.query_by_label(note).is_some());
}

#[test]
fn the_gradient_rows_fit_the_narrowest_inspector() {
    let mut harness = harness();
    let narrowest = theme::Theme::of_ctx(&harness.ctx).size.panel_min;
    harness.state_mut().panels_mut().right = narrowest;
    harness
        .state_mut()
        .editor_mut()
        .selection
        .select(NodeId::from("accent"));
    harness.run();
    harness.run();
    let theme = theme::Theme::of_ctx(&harness.ctx);
    let shell = harness.state();
    let inspector = moshionly_app::shell::ShellLayout::arrange(
        harness.ctx.content_rect(),
        &shell.settings().panels,
        &theme.size,
        shell.settings().layout,
    )
    .right;
    let bar = harness.get_by_label("Gradient bar").rect();
    let buttons: Vec<egui::Rect> = ["Add stop", "Remove stop", "Rotate 90°", "Flip colours"]
        .map(|name| harness.get_by_label(name).rect())
        .to_vec();
    let angle = field(&harness, "Gradient angle").rect();
    for rect in buttons.iter().chain([&bar, &angle]) {
        assert!(inspector.contains_rect(*rect), "{rect:?} in {inspector:?}");
    }
    // The bar has room for a marker to be grabbed at each end and the
    // plus and minus follow it.
    assert!(bar.width() >= 80.0, "{bar:?}");
    assert!(bar.right() <= buttons[0].left() && buttons[0].right() <= buttons[1].left());
    // The turn and the flip do not overlap the angle's field.
    assert!(angle.right() <= buttons[2].left().min(buttons[3].left()));
    // The widest angle there is, as the field writes it, fits in it.
    let widest = harness.ctx.fonts_mut(|fonts| {
        fonts
            .layout_no_wrap("-180.0°".to_owned(), theme.body(), egui::Color32::WHITE)
            .size()
            .x
    });
    assert!(angle.width() >= widest + 2.0 * theme.space.sm + theme.size.icon);
}

/// The opacity of a layer, as the document has it.
fn opacity(harness: &Harness<'_, Shell>, id: &str) -> f64 {
    let document = harness.state().editor().document().clone();
    document
        .get(&NodeId::from(id))
        .unwrap()
        .layer()
        .unwrap()
        .opacity
}

#[test]
fn a_click_on_a_slider_is_one_undo_step_of_its_own() {
    let mut harness = harness();
    harness
        .state_mut()
        .editor_mut()
        .selection
        .select(NodeId::from("title"));
    harness.run();
    let slider = harness
        .get_all_by_label("Opacity")
        .find(|node| node.accesskit_node().role() == egui::accesskit::Role::Slider)
        .expect("the opacity slider")
        .rect();
    // A plain click on the track, pressed and let go in separate frames.
    let at = pos2(slider.left() + slider.width() * 0.3, slider.center().y);
    harness.hover_at(at);
    harness.step();
    harness.drag_at(at);
    harness.step();
    harness.drop_at(at);
    harness.run();
    let clicked = opacity(&harness, "title");
    assert!(clicked < 100.0, "the click set the opacity: {clicked}");
    assert!(!harness.state().editor().in_gesture(), "the step is closed");
    assert_eq!(
        harness.state().editor().undo_label().as_deref(),
        Some("Undo Change opacity")
    );
    // An edit of another layer afterwards is a step of its own.
    harness
        .state_mut()
        .editor_mut()
        .selection
        .select(NodeId::from("dot"));
    harness.run();
    type_into(&mut harness, "X", "333");
    assert_eq!(position(&harness, "dot").0, 333.0);
    harness.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    harness.run();
    assert_eq!(position(&harness, "dot").0, 500.0);
    assert_eq!(
        opacity(&harness, "title"),
        clicked,
        "only the move was undone"
    );
}

#[test]
fn undo_in_the_middle_of_a_drag_ends_the_drag_as_one_step() {
    let mut harness = harness();
    let before = position(&harness, "card");
    let from = screen(&harness, pos2(400.0, 650.0));
    harness.hover_at(from);
    harness.drag_at(from);
    for step in 1..=3 {
        harness.hover_at(from + vec2(10.0, -8.0) * step as f32);
        harness.run();
    }
    assert_ne!(position(&harness, "card"), before, "the card follows");
    // Undo with the button still held: the move so far is one step, and
    // it is undone.
    harness.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    harness.run();
    assert_eq!(position(&harness, "card"), before);
    // The rest of the drag does nothing more.
    for step in 4..=8 {
        harness.hover_at(from + vec2(10.0, -8.0) * step as f32);
        harness.run();
    }
    harness.drop_at(from + vec2(80.0, -64.0));
    harness.run();
    assert_eq!(position(&harness, "card"), before);
    let editor = harness.state().editor();
    assert!(!editor.in_gesture());
    assert_eq!(
        editor.undo_label(),
        None,
        "no steps were made after the undo"
    );
    assert_eq!(editor.redo_label().as_deref(), Some("Redo Move"));
}

/// The words of a text layer, as the document has them.
fn content(harness: &Harness<'_, Shell>, id: &str) -> String {
    let document = harness.state().editor().document().clone();
    moshionly_app::editor::inspect::text_of(document.get(&NodeId::from(id)).unwrap())
        .unwrap()
        .content
        .clone()
}

#[test]
fn closing_keeps_words_still_being_typed() {
    let mut harness = harness();
    harness
        .state_mut()
        .editor_mut()
        .selection
        .select(NodeId::from("title"));
    harness.run();
    // The title starts at 288, 412 on the artboard and is about 357 by 77.
    let title = screen(&harness, pos2(288.0 + 100.0, 412.0 + 38.0));
    double_click(&mut harness, title);
    assert!(harness.state().is_editing_text());
    harness.event(egui::Event::Text(" soon".to_owned()));
    harness.run();
    assert!(!harness.state().editor().has_unsaved_changes());
    // The words are kept before deciding: now there is something to save.
    assert!(!harness.state_mut().may_close());
    harness.run();
    assert!(harness.state().is_asking());
    assert!(content(&harness, "title").contains("soon"));
}

#[test]
fn closing_keeps_a_path_still_being_drawn() {
    let mut harness = harness();
    harness.key_press(Key::P);
    harness.run();
    for world in [pos2(100.0, 100.0), pos2(200.0, 50.0)] {
        let at = screen(&harness, world);
        click(&mut harness, at);
    }
    assert!(!harness.state_mut().may_close());
    harness.run();
    assert!(harness.state().is_asking());
    assert_eq!(layers_of(&harness, moshionly_core::NodeType::Path).len(), 1);
}

/// A 2 by 1 PNG.
fn png() -> Vec<u8> {
    let mut bytes = std::io::Cursor::new(Vec::new());
    image::RgbaImage::from_pixel(2, 1, image::Rgba([13, 153, 255, 255]))
        .write_to(&mut bytes, image::ImageFormat::Png)
        .unwrap();
    bytes.into_inner()
}

/// A project in `folder` with one artboard and an image layer `photo`
/// showing `assets/hero.png`, which is there too.
fn project_with_an_image(folder: &std::path::Path) -> std::path::PathBuf {
    std::fs::create_dir_all(folder.join("assets")).unwrap();
    std::fs::write(folder.join("assets/hero.png"), png()).unwrap();
    let file = folder.join("project.moshi");
    std::fs::write(
        &file,
        r#"{"format":"moshionly","version":1,"name":"Photo","nodes":[
        {"id":"scene","parent":null,"index":"a0","type":"artboard","width":1080,"height":1080},
        {"id":"photo","parent":"scene","index":"a0","type":"image","x":100,"y":100,"width":200,"height":100,"source":"assets/hero.png"}
        ]}"#,
    )
    .unwrap();
    file
}

/// The source of an image layer in a document.
fn source_in(document: &moshionly_core::Document, id: &str) -> String {
    moshionly_app::editor::inspect::image_of(document.get(&NodeId::from(id)).unwrap())
        .unwrap()
        .source
        .clone()
}

#[test]
fn saving_in_another_folder_takes_the_images_along() {
    let folder = scratch("save-as-images");
    let _ = std::fs::remove_dir_all(&folder);
    let original = project_with_an_image(&folder.join("a"));
    let copy = folder.join("b/copy.moshi");
    std::fs::create_dir_all(copy.parent().unwrap()).unwrap();
    let mut harness = harness_on(&original);
    harness.state_mut().set_dialogs(Box::new(FakeDialogs {
        open: None,
        save: Some(copy.clone()),
    }));
    harness.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::S);
    harness.run();
    // The image went along, and the saved copy finds it.
    assert_eq!(
        std::fs::read(folder.join("b/assets/hero.png")).unwrap(),
        png()
    );
    let reread = moshionly_core::io::load(&copy).unwrap();
    assert_eq!(source_in(&reread, "photo"), "assets/hero.png");
    assert!(!harness.state().editor().has_unsaved_changes());
    // The editor looks for images next to the new file.
    let editor = harness.state().editor();
    assert_eq!(
        editor.project_file().map(std::path::Path::to_path_buf),
        Some(std::path::absolute(&copy).unwrap())
    );
    std::fs::remove_dir_all(folder.join("a")).unwrap();
    assert_eq!(
        editor.renderer().assets().natural_size("assets/hero.png"),
        Ok((2, 1)),
        "found in the new folder, the old one is gone"
    );
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn an_image_beside_the_old_project_goes_into_assets_too() {
    let folder = scratch("save-as-beside");
    let _ = std::fs::remove_dir_all(&folder);
    // The image sits right next to the old project file, not in assets.
    let original = folder.join("a/project.moshi");
    std::fs::create_dir_all(original.parent().unwrap()).unwrap();
    std::fs::write(folder.join("a/photo.png"), png()).unwrap();
    std::fs::write(
        &original,
        r#"{"format":"moshionly","version":1,"name":"Photo","nodes":[
        {"id":"scene","parent":null,"index":"a0","type":"artboard","width":1080,"height":1080},
        {"id":"photo","parent":"scene","index":"a0","type":"image","x":100,"y":100,"width":200,"height":100,"source":"photo.png"}
        ]}"#,
    )
    .unwrap();
    let mut harness = harness_on(&original);
    let copy = folder.join("b/copy.moshi");
    save_as(&mut harness, &copy);
    assert_eq!(
        std::fs::read(folder.join("b/assets/photo.png")).unwrap(),
        png()
    );
    assert!(!folder.join("b/photo.png").exists(), "not beside the file");
    let reread = moshionly_core::io::load(&copy).unwrap();
    assert_eq!(source_in(&reread, "photo"), "assets/photo.png");

    // A plain save to the same file moves nothing.
    let before: Vec<_> = std::fs::read_dir(folder.join("b/assets"))
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    let card = screen(&harness, pos2(200.0, 150.0));
    click(&mut harness, card);
    harness.key_press(Key::ArrowRight);
    harness.run();
    harness.key_press_modifiers(Modifiers::COMMAND, Key::S);
    harness.run();
    assert!(!harness.state().editor().has_unsaved_changes());
    let after: Vec<_> = std::fs::read_dir(folder.join("b/assets"))
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    assert_eq!(before, after);
    let reread = moshionly_core::io::load(&copy).unwrap();
    assert_eq!(source_in(&reread, "photo"), "assets/photo.png");
    let _ = std::fs::remove_dir_all(&folder);
}

/// A project in `folder` with a component `card` that shows `photo.png`
/// (beside the project file, which is there too) in its image layer `pic`,
/// and a copy of it, `copy`, which shows `shown` in its place when that is
/// given (`other.png` is there too).
fn project_with_a_card_and_a_copy(
    folder: &std::path::Path,
    shown: Option<&str>,
) -> std::path::PathBuf {
    std::fs::create_dir_all(folder).unwrap();
    std::fs::write(folder.join("photo.png"), png()).unwrap();
    std::fs::write(folder.join("other.png"), png()).unwrap();
    let overrides = shown
        .map(|shown| format!(r#","overrides":{{"pic":{{"source":"{shown}","opacity":60}}}}"#))
        .unwrap_or_default();
    let file = folder.join("project.moshi");
    std::fs::write(
        &file,
        format!(
            r#"{{"format":"moshionly","version":6,"name":"Cards","nodes":[
            {{"id":"scene","parent":null,"index":"a0","type":"artboard","width":1080,"height":1080}},
            {{"id":"card","parent":"scene","index":"a0","type":"component","width":200,"height":100}},
            {{"id":"pic","parent":"card","index":"a0","type":"image","width":200,"height":100,"source":"photo.png"}},
            {{"id":"copy","parent":"scene","index":"a1","type":"instance","component":"card","x":300,"width":200,"height":100{overrides}}}
            ]}}"#
        ),
    )
    .unwrap();
    file
}

#[test]
fn saving_as_while_gone_into_a_copy_points_the_main_at_its_images_not_the_copy() {
    let folder = scratch("save-as-inside-a-copy");
    let _ = std::fs::remove_dir_all(&folder);
    let original = project_with_a_card_and_a_copy(&folder.join("a"), None);
    let mut harness = harness_on(&original);
    harness
        .state_mut()
        .editor_mut()
        .selection
        .select_inside(NodeId::from("copy"), [NodeId::from("pic")]);
    harness.run();
    let saved = folder.join("b/copy.moshi");
    save_as(&mut harness, &saved);

    assert_eq!(
        std::fs::read(folder.join("b/assets/photo.png")).unwrap(),
        png()
    );
    let reread = moshionly_core::io::load(&saved).unwrap();
    assert_eq!(source_in(&reread, "pic"), "assets/photo.png", "the main's");
    let copy = reread.get(&NodeId::from("copy")).unwrap();
    assert!(
        copy.data.overrides().unwrap().is_empty(),
        "the copy changed nothing"
    );
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn saving_in_another_folder_takes_along_the_picture_a_copy_shows_instead() {
    let folder = scratch("save-as-copy-picture");
    let _ = std::fs::remove_dir_all(&folder);
    let original = project_with_a_card_and_a_copy(&folder.join("a"), Some("other.png"));
    let mut harness = harness_on(&original);
    let saved = folder.join("b/copy.moshi");
    save_as(&mut harness, &saved);

    // Both pictures are in the new project's assets, and the file finds them.
    assert!(folder.join("b/assets/photo.png").exists());
    assert_eq!(
        std::fs::read(folder.join("b/assets/other.png")).unwrap(),
        png()
    );
    let reread = moshionly_core::io::load(&saved).unwrap();
    assert_eq!(source_in(&reread, "pic"), "assets/photo.png");
    let copy = reread.get(&NodeId::from("copy")).unwrap();
    let change = &copy.data.overrides().unwrap()[&NodeId::from("pic")];
    assert_eq!(change.source.as_deref(), Some("assets/other.png"));
    assert_eq!(change.opacity, Some(60.0), "its other changes are kept");
    // Undo does not point the copy back at names that mean nothing there.
    assert_eq!(harness.state().editor().undo_label(), None);
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn undo_after_saving_elsewhere_does_not_point_images_back() {
    let folder = scratch("save-as-undo");
    let _ = std::fs::remove_dir_all(&folder);
    let original = project_with_an_image(&folder.join("a"));
    // The new folder already has another picture by that name, so the
    // copy is renamed and the layer pointed at it.
    let copy = folder.join("b/copy.moshi");
    std::fs::create_dir_all(folder.join("b/assets")).unwrap();
    std::fs::write(folder.join("b/assets/hero.png"), b"another picture").unwrap();
    let mut harness = harness_on(&original);
    harness.state_mut().set_dialogs(Box::new(FakeDialogs {
        open: None,
        save: Some(copy.clone()),
    }));
    harness.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::S);
    harness.run();
    let renamed = source_in(harness.state().editor().document(), "photo");
    assert_ne!(renamed, "assets/hero.png", "the name was taken");
    assert_eq!(
        std::fs::read(folder.join("b").join(&renamed)).unwrap(),
        png()
    );

    // Repointing the image was part of saving: undo does not reach it.
    assert_eq!(harness.state().editor().undo_label(), None);
    harness.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    harness.run();
    assert_eq!(
        source_in(harness.state().editor().document(), "photo"),
        renamed
    );
    assert!(!harness.state().editor().has_unsaved_changes());
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn a_first_save_copies_images_into_the_project() {
    let folder = scratch("first-save-images");
    let _ = std::fs::remove_dir_all(&folder);
    let downloads = folder.join("downloads");
    std::fs::create_dir_all(&downloads).unwrap();
    let photo = downloads.join("photo.png");
    std::fs::write(&photo, png()).unwrap();
    let saved = folder.join("work/teaser.moshi");
    std::fs::create_dir_all(saved.parent().unwrap()).unwrap();
    let mut harness = harness();
    harness.state_mut().set_dialogs(Box::new(FakeDialogs {
        open: None,
        save: Some(saved.clone()),
    }));
    // A new project, with a photo dropped in from elsewhere.
    harness.key_press_modifiers(Modifiers::COMMAND, Key::N);
    harness.run();
    let (ids, problems) = harness
        .state_mut()
        .editor_mut()
        .import_images(&[photo.as_path()], None);
    assert!(problems.is_empty(), "{problems:?}");
    let id = ids[0].to_string();
    // Unsaved, the photo is used from where it is.
    assert_eq!(
        source_in(harness.state().editor().document(), &id),
        photo.to_string_lossy()
    );
    harness.key_press_modifiers(Modifiers::COMMAND, Key::S);
    harness.run();
    assert!(folder.join("work/assets/photo.png").exists());
    let reread = moshionly_core::io::load(&saved).unwrap();
    assert_eq!(source_in(&reread, &id), "assets/photo.png");
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn an_image_pasted_into_another_project_comes_with_its_file() {
    let folder = scratch("paste-images");
    let _ = std::fs::remove_dir_all(&folder);
    let first = project_with_an_image(&folder.join("a"));
    let second = folder.join("b/other.moshi");
    std::fs::create_dir_all(second.parent().unwrap()).unwrap();
    std::fs::write(
        &second,
        r#"{"format":"moshionly","version":1,"name":"Other","nodes":[
        {"id":"scene","parent":null,"index":"a0","type":"artboard","width":1080,"height":1080}
        ]}"#,
    )
    .unwrap();
    let mut harness = harness_on(&first);
    harness
        .state_mut()
        .editor_mut()
        .selection
        .select(NodeId::from("photo"));
    harness.run();
    harness.event(egui::Event::Copy);
    harness.step();
    let copied = harness
        .output()
        .platform_output
        .commands
        .iter()
        .find_map(|command| match command {
            egui::OutputCommand::CopyText(text) => Some(text.clone()),
            _ => None,
        })
        .expect("the photo went on the clipboard");
    harness.run();
    harness.state_mut().open_path(&second);
    harness.run();
    harness.event(egui::Event::Paste(copied));
    harness.run();
    let pasted = harness
        .state()
        .editor()
        .selection
        .single()
        .cloned()
        .expect("the pasted photo is selected");
    assert_eq!(
        source_in(harness.state().editor().document(), pasted.as_str()),
        "assets/hero.png"
    );
    assert_eq!(
        std::fs::read(folder.join("b/assets/hero.png")).unwrap(),
        png()
    );
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn a_row_let_go_outside_the_list_moves_nothing() {
    let mut harness = harness();
    harness
        .state_mut()
        .editor_mut()
        .selection
        .select(NodeId::from("dot"));
    harness.run();
    let dot = rect_of(&harness, "Dot");
    let title = rect_of(&harness, "Title");
    // Out over the canvas, at the height of another row.
    drag(
        &mut harness,
        dot.center(),
        egui::pos2(800.0, title.center().y),
    );
    let document = harness.state().editor().document().clone();
    assert_eq!(
        document.get(&NodeId::from("dot")).unwrap().parent,
        Some(NodeId::from("card"))
    );
    assert_eq!(harness.state().editor().undo_label(), None);
}

#[test]
fn escape_stops_dragging_a_row() {
    let mut harness = harness();
    harness
        .state_mut()
        .editor_mut()
        .selection
        .select(NodeId::from("dot"));
    harness.run();
    let dot = rect_of(&harness, "Dot");
    let card = rect_of(&harness, "Card");
    let to = egui::pos2(card.center().x, card.top() + 2.0);
    harness.hover_at(dot.center());
    harness.drag_at(dot.center());
    for step in 1..=4 {
        let t = step as f32 / 4.0;
        harness.hover_at(dot.center() + (to - dot.center()) * t);
        harness.run();
    }
    harness.key_press(Key::Escape);
    harness.run();
    harness.drop_at(to);
    harness.run();
    let document = harness.state().editor().document().clone();
    assert_eq!(
        document.get(&NodeId::from("dot")).unwrap().parent,
        Some(NodeId::from("card"))
    );
    assert_eq!(selection(&harness), ["dot"], "Escape did not deselect");
}

#[test]
fn ungrouping_nested_groups_selects_only_what_is_left() {
    let mut harness = harness();
    harness
        .state_mut()
        .editor_mut()
        .selection
        .select(NodeId::from("card"));
    harness.run();
    harness.key_press_modifiers(Modifiers::COMMAND, Key::G);
    harness.run();
    let inner = harness
        .state()
        .editor()
        .selection
        .single()
        .cloned()
        .unwrap();
    harness.key_press_modifiers(Modifiers::COMMAND, Key::G);
    harness.run();
    let outer = harness
        .state()
        .editor()
        .selection
        .single()
        .cloned()
        .unwrap();
    harness
        .state_mut()
        .editor_mut()
        .selection
        .set([outer.clone(), inner.clone()]);
    harness.run();
    harness.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::G);
    harness.run();
    let editor = harness.state().editor();
    assert!(!editor.document().contains(&inner));
    assert!(!editor.document().contains(&outer));
    assert_eq!(selection(&harness), ["card"]);
}

#[test]
fn colours_menus_and_sliders_show_mixed_values_too() {
    use moshionly_core::Edit;
    let mut harness = harness();
    // The title and the raised amount differ in weight and fill already;
    // make their opacity and blend differ, and stroke only the title.
    harness
        .state_mut()
        .editor_mut()
        .apply(
            "Set up",
            &[
                Edit::set("title", "opacity", 50.0),
                Edit::set("raised", "blend_mode", "multiply"),
                Edit::set(
                    "title",
                    "stroke",
                    serde_json::json!({ "paint": "#000000", "width": 2 }),
                ),
            ],
        )
        .unwrap();
    harness
        .state_mut()
        .editor_mut()
        .selection
        .set([NodeId::from("title"), NodeId::from("raised")]);
    harness.run();
    assert!(harness.query_by_label("Weight: Mixed").is_some());
    assert!(harness.query_by_label("Blend mode: Mixed").is_some());
    assert_eq!(
        field(&harness, "Opacity")
            .accesskit_node()
            .value()
            .as_deref(),
        Some("Mixed")
    );
    let fill_hex = || {
        harness
            .get_all_by_label("Hex colour")
            .next()
            .expect("the fill's hex")
            .accesskit_node()
            .value()
            .map(|value| value.to_string())
    };
    assert_eq!(fill_hex().as_deref(), Some("Mixed"));

    // A colour typed into the mixed fill sets both.
    harness
        .get_all_by_label("Hex colour")
        .next()
        .unwrap()
        .click_accesskit();
    harness.run();
    harness
        .get_all_by_label("Hex colour")
        .next()
        .unwrap()
        .type_text("FF0000");
    harness.run();
    harness.key_press(Key::Enter);
    harness.run();
    let document = harness.state().editor().document().clone();
    for id in ["title", "raised"] {
        let fill = document
            .get(&NodeId::from(id))
            .unwrap()
            .data
            .fill()
            .cloned();
        assert_eq!(
            fill,
            Some(moshionly_core::model::Paint::Solid(
                moshionly_core::Color::rgb(255, 0, 0)
            )),
            "{id}"
        );
    }

    // A stroke's width changes where there is a stroke, and adds none.
    type_into(&mut harness, "Stroke width", "4");
    let document = harness.state().editor().document().clone();
    let stroke = |id: &str| {
        document
            .get(&NodeId::from(id))
            .unwrap()
            .data
            .stroke()
            .cloned()
    };
    assert_eq!(stroke("title").map(|s| s.width), Some(4.0));
    assert_eq!(stroke("raised"), None);
}

/// A line from (100, 100) to (200, 100) in the demo's artboard, selected.
fn with_a_selected_line(harness: &mut Harness<'_, Shell>) -> NodeId {
    let editor = harness.state_mut().editor_mut();
    let artboard = editor.artboard_at(pos2(100.0, 100.0)).unwrap();
    let id = editor
        .add_line(
            moshionly_app::shell::Tool::Line,
            pos2(100.0, 100.0),
            pos2(200.0, 100.0),
            Some(&artboard),
        )
        .unwrap();
    editor.selection.select(id.clone());
    harness.run();
    id
}

#[test]
fn a_selected_line_has_a_length_and_an_angle_instead_of_a_size() {
    let mut harness = harness();
    let id = with_a_selected_line(&mut harness);
    for gone in ["Width", "Height", "Rotation"] {
        assert!(harness.query_by_label(gone).is_none(), "{gone}");
    }
    let number = |harness: &Harness<'_, Shell>, name: &str| {
        field(harness, name).accesskit_node().numeric_value()
    };
    assert_eq!(number(&harness, "Length"), Some(100.0));
    assert_eq!(number(&harness, "Angle"), Some(0.0));

    // Typing a length moves the end and keeps the start and the angle.
    type_into(&mut harness, "Length", "250");
    let line = harness.state().editor().line_ends(&id).unwrap();
    assert_eq!(line.start, pos2(100.0, 100.0));
    assert_eq!(line.length(), 250.0);
    assert_eq!(number(&harness, "Length"), Some(250.0));
    // Typing an angle turns the line about its start.
    type_into(&mut harness, "Angle", "90");
    let line = harness.state().editor().line_ends(&id).unwrap();
    assert_eq!(line.start, pos2(100.0, 100.0));
    assert!((line.end - pos2(100.0, 350.0)).length() < 0.01, "{line:?}");
    assert_eq!(number(&harness, "Angle"), Some(90.0));
    assert_eq!(
        harness.state().editor().undo_label().as_deref(),
        Some("Undo Change angle")
    );

    // Other layers keep their width, height and rotation.
    harness
        .state_mut()
        .editor_mut()
        .selection
        .select(NodeId::from("title"));
    harness.run();
    assert!(harness.query_by_label("Rotation").is_some());
    assert!(harness.query_by_label("Length").is_none());
}

#[test]
fn the_stroke_of_an_open_path_has_a_start_and_an_end_style_that_can_be_swapped() {
    use moshionly_core::model::EndStyle;

    let mut harness = harness();
    let id = with_a_selected_line(&mut harness);
    let styles = |harness: &Harness<'_, Shell>| {
        let document = harness.state().editor().document().clone();
        let stroke = document.get(&id).unwrap().data.stroke().cloned().unwrap();
        (stroke.start_style, stroke.end_style)
    };
    assert_eq!(styles(&harness), (EndStyle::None, EndStyle::None));

    // Choose from the end's menu.
    harness
        .get_by_label("End of the line: None")
        .click_accesskit();
    harness.run();
    harness.get_by_label("Triangle arrow").click_accesskit();
    harness.run();
    assert_eq!(styles(&harness), (EndStyle::None, EndStyle::TriangleArrow));
    harness
        .get_by_label("Start of the line: None")
        .click_accesskit();
    harness.run();
    harness.get_by_label("Circle").click_accesskit();
    harness.run();
    assert_eq!(
        styles(&harness),
        (EndStyle::Circle, EndStyle::TriangleArrow)
    );

    // Swapping turns the arrow round, in one undo step.
    harness.get_by_label("Swap start and end").click_accesskit();
    harness.run();
    assert_eq!(
        styles(&harness),
        (EndStyle::TriangleArrow, EndStyle::Circle)
    );
    assert_eq!(
        harness.state().editor().undo_label().as_deref(),
        Some("Undo Swap line ends")
    );
    harness.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    harness.run();
    assert_eq!(
        styles(&harness),
        (EndStyle::Circle, EndStyle::TriangleArrow)
    );

    // A closed shape has no ends to style.
    harness
        .state_mut()
        .editor_mut()
        .selection
        .select(NodeId::from("title"));
    harness.run();
    assert!(harness.query_by_label("Swap start and end").is_none());
    assert!(
        harness
            .query_by_label_contains("Start of the line")
            .is_none()
    );
}

/// The stroke of `id` as the document has it.
fn stroke_of(harness: &Harness<'_, Shell>, id: &NodeId) -> moshionly_core::model::Stroke {
    let document = harness.state().editor().document().clone();
    document.get(id).unwrap().data.stroke().cloned().unwrap()
}

#[test]
fn start_and_end_styles_of_an_arrow_selected_with_a_rectangle_change_only_the_arrow() {
    use moshionly_core::model::EndStyle;

    let mut harness = harness();
    let arrow = with_a_selected_line(&mut harness);
    let dot = NodeId::from("dot");
    let editor = harness.state_mut().editor_mut();
    editor
        .apply(
            "Style",
            &[
                moshionly_core::Edit::set(
                    arrow.clone(),
                    "stroke",
                    serde_json::json!({ "end_style": "triangle_arrow" }),
                ),
                moshionly_core::Edit::set(
                    dot.clone(),
                    "stroke",
                    serde_json::json!({ "paint": "#FF0000", "width": 3 }),
                ),
            ],
        )
        .unwrap();
    let dot_stroke = {
        let document = editor.document().clone();
        document.get(&dot).unwrap().data.stroke().cloned().unwrap()
    };
    editor.selection.set(vec![arrow.clone(), dot.clone()]);
    harness.run();

    // The rows show the arrow's styles: the closed shape has none to mix in.
    harness
        .get_by_label("Start of the line: None")
        .click_accesskit();
    harness.run();
    harness.get_by_label("Diamond").click_accesskit();
    harness.run();
    assert_eq!(stroke_of(&harness, &arrow).start_style, EndStyle::Diamond);
    assert_eq!(
        stroke_of(&harness, &arrow).end_style,
        EndStyle::TriangleArrow
    );
    harness
        .get_by_label("End of the line: Triangle arrow")
        .click_accesskit();
    harness.run();
    harness.get_by_label("Circle").click_accesskit();
    harness.run();
    assert_eq!(stroke_of(&harness, &arrow).end_style, EndStyle::Circle);
    // Swapping turns the arrow round, and leaves the rectangle alone.
    harness.get_by_label("Swap start and end").click_accesskit();
    harness.run();
    let swapped = stroke_of(&harness, &arrow);
    assert_eq!(
        (swapped.start_style, swapped.end_style),
        (EndStyle::Circle, EndStyle::Diamond)
    );
    assert_eq!(stroke_of(&harness, &dot), dot_stroke);
    // The rectangle's width and colour are still changed with the arrow's.
    assert_eq!(
        harness.state().editor().undo_label().as_deref(),
        Some("Undo Swap line ends")
    );
}

#[test]
fn lines_with_different_styles_show_mixed_and_swap_each_on_its_own() {
    use moshionly_core::model::EndStyle;

    let mut harness = harness();
    let first = with_a_selected_line(&mut harness);
    let editor = harness.state_mut().editor_mut();
    let artboard = editor.artboard_at(pos2(100.0, 100.0)).unwrap();
    let second = editor
        .add_line(
            moshionly_app::shell::Tool::Line,
            pos2(100.0, 200.0),
            pos2(200.0, 200.0),
            Some(&artboard),
        )
        .unwrap();
    editor
        .apply(
            "Style",
            &[
                moshionly_core::Edit::set(
                    first.clone(),
                    "stroke",
                    serde_json::json!({ "end_style": "triangle_arrow" }),
                ),
                moshionly_core::Edit::set(
                    second.clone(),
                    "stroke",
                    serde_json::json!({ "start_style": "circle" }),
                ),
            ],
        )
        .unwrap();
    editor.selection.set(vec![first.clone(), second.clone()]);
    harness.run();
    let styles = |harness: &Harness<'_, Shell>, id: &NodeId| {
        let stroke = stroke_of(harness, id);
        (stroke.start_style, stroke.end_style)
    };

    // Both menus say the lines differ.
    assert!(harness.query_by_label("Start of the line: Mixed").is_some());
    assert!(harness.query_by_label("End of the line: Mixed").is_some());
    // Choosing sets it on every line.
    harness
        .get_by_label("Start of the line: Mixed")
        .click_accesskit();
    harness.run();
    harness.get_by_label("Square").click_accesskit();
    harness.run();
    assert_eq!(
        styles(&harness, &first),
        (EndStyle::Square, EndStyle::TriangleArrow)
    );
    assert_eq!(
        styles(&harness, &second),
        (EndStyle::Square, EndStyle::None)
    );
    assert!(
        harness
            .query_by_label("Start of the line: Square")
            .is_some()
    );
    // Swapping exchanges the two ends of each line, not the lines' styles.
    harness.get_by_label("Swap start and end").click_accesskit();
    harness.run();
    assert_eq!(
        styles(&harness, &first),
        (EndStyle::TriangleArrow, EndStyle::Square)
    );
    assert_eq!(
        styles(&harness, &second),
        (EndStyle::None, EndStyle::Square)
    );
}

#[test]
fn the_start_and_end_menus_have_the_whole_width_at_the_narrowest_inspector() {
    let mut harness = harness();
    let narrowest = theme::Theme::of_ctx(&harness.ctx).size.panel_min;
    harness.state_mut().panels_mut().right = narrowest;
    with_a_selected_line(&mut harness);
    harness.run();
    let inspector = {
        let theme = theme::Theme::of_ctx(&harness.ctx);
        let shell = harness.state();
        moshionly_app::shell::ShellLayout::arrange(
            harness.ctx.content_rect(),
            &shell.settings().panels,
            &theme.size,
            shell.settings().layout,
        )
        .right
    };
    assert_eq!(inspector.width(), narrowest);

    let position = harness.get_by_label_contains("Stroke position").rect();
    let start = harness.get_by_label_contains("Start of the line").rect();
    let end = harness.get_by_label_contains("End of the line").rect();
    let swap = harness.get_by_label("Swap start and end").rect();
    // Each menu is as wide as the other menus of the panel, so as much of a
    // style's name shows as the panel allows.
    for (name, menu) in [("start", start), ("end", end)] {
        assert!(
            (menu.width() - position.width()).abs() < 0.5,
            "the {name} menu is as wide as the position menu: {menu:?} {position:?}"
        );
        assert!(inspector.contains_rect(menu), "{name}: {menu:?}");
    }
    // The swap button is in the labels' column, between the two rows, out of
    // the menus' way.
    assert!(inspector.contains_rect(swap), "{swap:?} in {inspector:?}");
    assert!(!swap.intersects(start) && !swap.intersects(end), "{swap:?}");
    assert!(
        start.center().y < swap.center().y && swap.center().y < end.center().y,
        "between the rows: {start:?} {swap:?} {end:?}"
    );
    assert!(swap.right() < start.left(), "a gap short of the menus");
}

#[test]
fn a_hidden_line_that_is_selected_shows_no_handles_and_cannot_be_dragged() {
    let mut harness = harness();
    let id = with_a_selected_line(&mut harness);
    let shown = harness.state().editor().line_ends(&id).unwrap();
    harness
        .state_mut()
        .editor_mut()
        .apply(
            "Hide",
            &[moshionly_core::Edit::set(id.clone(), "hidden", true)],
        )
        .unwrap();
    harness.run();
    // It stays selected, and its length and angle can still be typed.
    assert_eq!(selection(&harness), [id.to_string()]);
    assert_eq!(
        field(&harness, "Length").accesskit_node().numeric_value(),
        Some(100.0)
    );
    // But it is not drawn, and its end is no handle: no drag from where the
    // end was moves it.
    for grab in [shown.end, shown.start] {
        let from = screen(&harness, grab);
        let to = screen(&harness, grab + vec2(90.0, 60.0));
        harness.hover_at(from);
        harness.run();
        assert_eq!(harness.state().editor().line_ends(&id).unwrap(), shown);
        drag(&mut harness, from, to);
        assert_eq!(
            harness.state().editor().line_ends(&id).unwrap(),
            shown,
            "the hidden line did not move"
        );
        assert_ne!(
            harness.state().editor().undo_label().as_deref(),
            Some("Undo Move line end")
        );
        // Selecting it again, since the drag may have started a marquee.
        harness
            .state_mut()
            .editor_mut()
            .selection
            .select(id.clone());
        harness.run();
    }
    // Shown again, the end is a handle again.
    harness
        .state_mut()
        .editor_mut()
        .apply(
            "Show",
            &[moshionly_core::Edit::set(id.clone(), "hidden", false)],
        )
        .unwrap();
    harness.run();
    let from = screen(&harness, shown.end);
    let to = screen(&harness, shown.end + vec2(90.0, 60.0));
    drag(&mut harness, from, to);
    let moved = harness.state().editor().line_ends(&id).unwrap();
    assert!((moved.end - shown.end).length() > 50.0, "{moved:?}");
    assert_eq!(moved.start, shown.start);
}

#[test]
fn a_drag_that_starts_on_the_end_of_the_selected_arrow_draws_the_next_arrow() {
    use moshionly_app::shell::Tool;
    use moshionly_core::NodeType;

    let mut harness = harness();
    harness.key_press_modifiers(Modifiers::SHIFT, Key::L);
    harness.run();
    let from = screen(&harness, pos2(60.0, 60.0));
    let to = screen(&harness, pos2(200.0, 160.0));
    drag(&mut harness, from, to);
    let first = harness
        .state()
        .editor()
        .selection
        .single()
        .cloned()
        .unwrap();
    let tip = harness.state().editor().selected_line().unwrap().end;
    assert_eq!(
        layers_of(&harness, NodeType::Path),
        std::slice::from_ref(&first)
    );

    // The arrow is still selected, its end a handle for the select tool. With
    // the arrow tool armed again, a drag from exactly its tip draws.
    harness.key_press_modifiers(Modifiers::SHIFT, Key::L);
    harness.run();
    assert_eq!(harness.state().tool(), Tool::Arrow);
    let grab = screen(&harness, tip);
    let drop = screen(&harness, pos2(300.0, 100.0));
    drag(&mut harness, grab, drop);
    let paths = layers_of(&harness, NodeType::Path);
    assert_eq!(paths.len(), 2, "a second arrow was drawn: {paths:?}");
    assert_eq!(harness.state().tool(), Tool::Select);
    let second = harness
        .state()
        .editor()
        .selection
        .single()
        .cloned()
        .unwrap();
    assert_ne!(second, first);
    let ends = harness.state().editor().selected_line().unwrap();
    // It starts at the tip (snapping may move it a few pixels) and ends where
    // the pointer let go.
    assert!((ends.start - tip).length() < 8.0, "{ends:?} from {tip:?}");
    assert!((ends.end - pos2(300.0, 100.0)).length() < 20.0, "{ends:?}");
    // The first arrow stayed where it was.
    let kept = harness.state().editor().line_ends(&first).unwrap();
    assert_eq!(kept.end, tip);
    assert_eq!(
        harness.state().editor().undo_label().as_deref(),
        Some("Undo Add arrow")
    );
}

#[test]
fn the_pen_starts_on_the_end_of_the_selected_arrow_too() {
    use moshionly_core::NodeType;

    let mut harness = harness();
    let arrow = with_a_selected_line(&mut harness);
    let tip = harness.state().editor().line_ends(&arrow).unwrap().end;
    harness.key_press(Key::P);
    harness.run();
    // A drag from the tip puts the first anchor there and pulls its handles
    // up and down; two clicks more and Enter make the path.
    let grab = screen(&harness, tip);
    drag(&mut harness, grab, grab + vec2(0.0, 20.0));
    for world in [pos2(300.0, 200.0), pos2(400.0, 120.0)] {
        let at = screen(&harness, world);
        click(&mut harness, at);
    }
    harness.key_press(Key::Enter);
    harness.run();
    let paths = layers_of(&harness, NodeType::Path);
    assert_eq!(paths.len(), 2, "the pen drew a path: {paths:?}");
    let pen_path = paths.iter().find(|id| **id != arrow).unwrap();
    let layer = harness
        .state()
        .editor()
        .document()
        .get(pen_path)
        .unwrap()
        .layer()
        .unwrap()
        .clone();
    assert!(
        (layer.x - f64::from(tip.x)).abs() < 1.0,
        "it starts at the tip: {layer:?}"
    );
}

/// The box a layer is drawn in on the canvas, as an upright rectangle.
fn drawn(harness: &mut Harness<'_, Shell>, id: &str) -> egui::Rect {
    harness
        .state_mut()
        .editor_mut()
        .box_of(&NodeId::from(id))
        .unwrap()
        .bounds()
}

#[test]
fn the_inspector_sizes_text_by_the_box_it_is_drawn_in() {
    let mut harness = harness();
    harness
        .state_mut()
        .editor_mut()
        .selection
        .select(NodeId::from("title"));
    harness.run();
    let before = drawn(&mut harness, "title");
    assert!(before.width() > 300.0, "the title is wide: {before:?}");
    // The field shows the width it is drawn at, not the hint in the file.
    let width = field(&harness, "Width").accesskit_node().numeric_value();
    assert!(
        width.is_some_and(|w| (w - f64::from(before.width())).abs() < 0.5),
        "{width:?}"
    );
    // Setting the height keeps the width that is drawn: no re-wrapping.
    type_into(&mut harness, "Height", "80");
    let after = drawn(&mut harness, "title");
    assert!((after.width() - before.width()).abs() < 0.5, "{after:?}");
    assert!((after.height() - 80.0).abs() < 0.5);
    assert!((after.left() - before.left()).abs() < 0.5);
    let document = harness.state().editor().document().clone();
    let title =
        moshionly_app::editor::inspect::text_of(document.get(&NodeId::from("title")).unwrap())
            .unwrap()
            .clone();
    assert_eq!(title.auto_size, moshionly_core::model::AutoSize::Fixed);
}

#[test]
fn a_fixed_size_chosen_for_text_is_the_size_it_had() {
    let mut harness = harness();
    harness
        .state_mut()
        .editor_mut()
        .selection
        .select(NodeId::from("raised"));
    harness.run();
    let before = drawn(&mut harness, "raised");
    harness
        .get_by_label("Text resizing: Auto width")
        .click_accesskit();
    harness.run();
    harness.get_by_label("Fixed size").click();
    harness.run();
    let after = drawn(&mut harness, "raised");
    assert!(
        (after.size() - before.size()).length() < 0.5,
        "{before:?} {after:?}"
    );
    assert!((after.min - before.min).length() < 0.5);
    assert_eq!(
        harness.state().editor().undo_label().as_deref(),
        Some("Undo Change resizing")
    );
}

#[test]
fn a_group_made_around_text_encloses_the_words() {
    let mut harness = harness();
    let title = drawn(&mut harness, "title");
    let raised = drawn(&mut harness, "raised");
    harness
        .state_mut()
        .editor_mut()
        .selection
        .set([NodeId::from("title"), NodeId::from("raised")]);
    harness.run();
    harness.key_press_modifiers(Modifiers::COMMAND, Key::G);
    harness.run();
    let group = harness
        .state()
        .editor()
        .selection
        .single()
        .cloned()
        .expect("the new group is selected");
    let around = drawn(&mut harness, group.as_str());
    let words = title.union(raised);
    assert!(
        around.expand(0.5).contains_rect(words),
        "{around:?} around {words:?}"
    );
    // The words did not move, and it is one step.
    assert!((drawn(&mut harness, "title").min - title.min).length() < 0.5);
    assert_eq!(
        harness.state().editor().undo_label().as_deref(),
        Some("Undo Group")
    );
}

#[test]
fn a_group_resized_from_a_handle_stretches_its_contents() {
    let mut harness = harness();
    // A plain group around the title and the dot, made with the keyboard.
    harness
        .state_mut()
        .editor_mut()
        .selection
        .set([NodeId::from("raised"), NodeId::from("dot")]);
    harness.run();
    harness.key_press_modifiers(Modifiers::COMMAND, Key::G);
    harness.run();
    let group = harness
        .state()
        .editor()
        .selection
        .single()
        .cloned()
        .unwrap();
    let before = drawn(&mut harness, group.as_str());
    let dot = drawn(&mut harness, "dot");
    // Its bottom-right handle, out by half its width and height.
    let corner = screen(&harness, before.right_bottom());
    let to = screen(&harness, before.right_bottom() + before.size() / 2.0);
    harness.event(egui::Event::ModifiersChanged(Modifiers::CTRL));
    drag(&mut harness, corner, to);
    harness.event(egui::Event::ModifiersChanged(Modifiers::NONE));
    harness.run();
    let after = drawn(&mut harness, group.as_str());
    assert!(
        (after.width() - before.width() * 1.5).abs() < 2.0,
        "{before:?} {after:?}"
    );
    // The dot grew with it, from the group's corner.
    let grown = drawn(&mut harness, "dot");
    assert!(
        (grown.width() - dot.width() * 1.5).abs() < 2.0,
        "{dot:?} {grown:?}"
    );
    // One step.
    assert_eq!(
        harness.state().editor().undo_label().as_deref(),
        Some("Undo Resize")
    );
    // Typing a width does the same.
    let wider = format!("{}", (after.width() * 2.0).round());
    type_into(&mut harness, "Width", &wider);
    let twice = drawn(&mut harness, "dot");
    assert!(
        (twice.width() - grown.width() * 2.0).abs() < 3.0,
        "{grown:?} {twice:?}"
    );

    // The card clips: resizing it leaves what is inside as it was.
    harness
        .state_mut()
        .editor_mut()
        .selection
        .select(NodeId::from("card"));
    harness.run();
    let accent = drawn(&mut harness, "accent");
    type_into(&mut harness, "Width", "900");
    assert_eq!(drawn(&mut harness, "accent"), accent);
}

/// What the window was asked to do in the last frame.
fn window_commands(harness: &Harness<'_, Shell>) -> Vec<egui::ViewportCommand> {
    harness
        .output()
        .viewport_output
        .values()
        .flat_map(|output| output.commands.clone())
        .collect()
}

/// Runs `frames` frames and gathers what the window was asked to do.
fn steps_asking(harness: &mut Harness<'_, Shell>, frames: usize) -> Vec<egui::ViewportCommand> {
    let mut asked = Vec::new();
    for _ in 0..frames {
        harness.step();
        asked.extend(window_commands(harness));
    }
    asked
}

/// Drags from `from` to `to` frame by frame, gathering what the window was
/// asked to do.
fn drag_asking(
    harness: &mut Harness<'_, Shell>,
    from: Pos2,
    to: Pos2,
) -> Vec<egui::ViewportCommand> {
    harness.hover_at(from);
    let mut asked = steps_asking(harness, 1);
    harness.drag_at(from);
    asked.extend(steps_asking(harness, 1));
    for step in 1..=4 {
        harness.hover_at(from + (to - from) * (step as f32 / 4.0));
        asked.extend(steps_asking(harness, 1));
    }
    harness.drop_at(to);
    asked.extend(steps_asking(harness, 2));
    asked
}

#[test]
fn the_top_bar_moves_and_maximises_the_window() {
    let mut harness = harness();
    // The empty middle of the top bar.
    let empty = pos2(720.0, 22.0);
    let moves = |asked: &[egui::ViewportCommand]| {
        asked
            .iter()
            .any(|command| matches!(command, egui::ViewportCommand::StartDrag))
    };
    let maximises = |asked: &[egui::ViewportCommand]| {
        asked
            .iter()
            .any(|command| matches!(command, egui::ViewportCommand::Maximized(true)))
    };
    // Until the app says the bar is the window's title bar, it is not.
    let asked = drag_asking(&mut harness, empty, empty + vec2(40.0, 10.0));
    assert!(!moves(&asked), "{asked:?}");

    // As the app sets it up on every system: no room for window buttons
    // off the Mac, and the bar works as a title bar there too.
    harness
        .state_mut()
        .use_top_bar_as_title_bar(moshionly_app::app::title_bar_inset());
    harness.run();
    let asked = drag_asking(&mut harness, empty, empty + vec2(40.0, 10.0));
    assert!(moves(&asked), "{asked:?}");
    steps_asking(&mut harness, 30);
    harness.hover_at(empty);
    steps_asking(&mut harness, 1);
    // Each press and release in a frame of its own, so that no frame's
    // request is missed.
    let mut asked = Vec::new();
    for _ in 0..2 {
        for pressed in [true, false] {
            harness.input_mut().events.push(egui::Event::PointerButton {
                pos: empty,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            });
            asked.extend(steps_asking(&mut harness, 1));
        }
    }
    assert!(maximises(&asked), "{asked:?}");
}

/// A file dropped on the window.
#[derive(Debug)]
struct Dropped(std::path::PathBuf);

impl egui::DroppedFile for Dropped {
    fn path(&self) -> &std::path::Path {
        &self.0
    }

    fn bytes(&self) -> Result<Vec<u8>, String> {
        std::fs::read(&self.0).map_err(|error| error.to_string())
    }
}

/// The middle of the image layer `id`, in the scene's coordinates.
fn image_center(harness: &Harness<'_, Shell>, id: &NodeId) -> Pos2 {
    let document = harness.state().editor().document().clone();
    let layer = document.get(id).unwrap().layer().unwrap().clone();
    pos2(
        (layer.x + layer.width / 2.0) as f32,
        (layer.y + layer.height / 2.0) as f32,
    )
}

/// Drops `file` on the window with the pointer last seen at `pointer`,
/// or gone when `None`, in one frame. Returns the new image layer.
fn drop_image(
    harness: &mut Harness<'_, Shell>,
    file: &std::path::Path,
    pointer: Option<Pos2>,
) -> NodeId {
    let before = layers_of(harness, moshionly_core::NodeType::Image);
    match pointer {
        Some(at) => harness.hover_at(at),
        None => harness.event(egui::Event::PointerGone),
    }
    harness
        .input_mut()
        .dropped_files
        .push(std::sync::Arc::new(Dropped(file.to_path_buf())));
    harness.run();
    let after = layers_of(harness, moshionly_core::NodeType::Image);
    let added: Vec<NodeId> = after
        .into_iter()
        .filter(|id| !before.contains(id))
        .collect();
    assert_eq!(added.len(), 1, "one image was added");
    added[0].clone()
}

#[test]
fn a_dropped_image_lands_under_the_pointer_when_it_is_known() {
    let folder = scratch("drop-image");
    let file = folder.join("dot.png");
    std::fs::write(&file, png()).unwrap();
    let mut harness = harness();
    // A new project, so that nothing is copied next to the demo.
    harness.key_press_modifiers(Modifiers::COMMAND, Key::N);
    harness.run();
    let artboard = harness.state().editor().artboard().cloned().unwrap();
    let scene = harness.state().editor().artboard_rect(&artboard).unwrap();

    // Over the canvas: centred where it was dropped.
    let target = scene.min + vec2(200.0, 300.0);
    let at = screen(&harness, target);
    let id = drop_image(&mut harness, &file, Some(at));
    let center = image_center(&harness, &id);
    assert!(
        (center - (target - scene.min.to_vec2())).length() < 1.0,
        "{center:?}"
    );

    // The window does not know where the pointer is: the middle of the
    // scene.
    let id = drop_image(&mut harness, &file, None);
    let center = image_center(&harness, &id);
    let middle = pos2(scene.width() / 2.0, scene.height() / 2.0);
    assert!((center - middle).length() < 1.0, "{center:?}");

    // Over a panel, not the canvas: the middle too.
    let panel = harness.get_by_label("Layers").rect().center();
    let id = drop_image(&mut harness, &file, Some(panel));
    let center = image_center(&harness, &id);
    assert!((center - middle).length() < 1.0, "{center:?}");
    let _ = std::fs::remove_dir_all(&folder);
}

/// The edge between the layers panel and the canvas, on screen.
fn left_splitter(harness: &Harness<'_, Shell>) -> Pos2 {
    let theme = theme::Theme::of_ctx(&harness.ctx);
    let shell = harness.state();
    let layout = moshionly_app::shell::ShellLayout::arrange(
        harness.ctx.content_rect(),
        &shell.settings().panels,
        &theme.size,
        shell.settings().layout,
    );
    // Just outside the panel, on the splitter's grab area.
    pos2(layout.left.right() + 2.0, layout.left.center().y)
}

/// Runs one frame and says whether it asked for the settings to be saved.
fn step_and_count_save(harness: &mut Harness<'_, Shell>) -> usize {
    harness.step();
    usize::from(harness.state_mut().take_settings_changed())
}

#[test]
fn a_panel_resize_is_saved_once_when_it_ends() {
    let mut harness = harness();
    let _ = harness.state_mut().take_settings_changed();
    let before = harness.state().settings().panels.left;
    let from = left_splitter(&harness);
    let mut saves = 0;
    harness.hover_at(from);
    saves += step_and_count_save(&mut harness);
    harness.drag_at(from);
    saves += step_and_count_save(&mut harness);
    // Many frames of dragging, as a hand would.
    for frame in 1..=30 {
        harness.hover_at(from + vec2(frame as f32 * 3.0, 0.0));
        saves += step_and_count_save(&mut harness);
    }
    assert_eq!(saves, 0, "nothing is written while the edge moves");
    let to = from + vec2(90.0, 0.0);
    harness.drop_at(to);
    saves += step_and_count_save(&mut harness);
    for _ in 0..5 {
        saves += step_and_count_save(&mut harness);
    }
    assert_eq!(saves, 1, "the new size is written once, when the drag ends");
    let after = harness.state().settings().panels.left;
    assert!(after > before + 60.0, "the panel grew: {before} → {after}");

    // A double click puts the default size back, and that is written too.
    let edge = left_splitter(&harness);
    double_click(&mut harness, edge);
    assert!(harness.state_mut().take_settings_changed());
    assert_eq!(
        harness.state().settings().panels.left,
        moshionly_app::shell::PanelSizes::default().left
    );
}

#[test]
fn the_tool_bar_sits_in_the_clear_part_of_the_canvas_not_under_the_timeline() {
    let harness = harness();
    let theme = theme::Theme::of_ctx(&harness.ctx);
    let shell = harness.state();
    let layout = moshionly_app::shell::ShellLayout::arrange(
        harness.ctx.content_rect(),
        &shell.settings().panels,
        &theme.size,
        shell.settings().layout,
    );
    // The bar is placed in the part of the canvas the panels leave clear,
    // where it can be seen and clicked.
    let bar = harness.get_by_label("Pen").rect();
    assert!(
        layout.clear.contains_rect(bar),
        "{bar:?} is not in {:?}",
        layout.clear
    );
    assert!(bar.bottom() <= layout.timeline.top());
}

#[test]
fn the_floating_timeline_runs_the_whole_width_under_the_side_panels() {
    let harness = floating_harness();
    let theme = theme::Theme::of_ctx(&harness.ctx);
    let shell = harness.state();
    let layout = moshionly_app::shell::ShellLayout::arrange(
        harness.ctx.content_rect(),
        &shell.settings().panels,
        &theme.size,
        shell.settings().layout,
    );
    // What was drawn is what the layout says: from the left gap to the
    // right gap.
    let drawn = shell
        .timeline_layout()
        .expect("the timeline was drawn")
        .rect;
    assert_eq!(drawn, layout.timeline);
    assert_eq!(drawn.left(), moshionly_app::shell::PANEL_GAP);
    assert_eq!(drawn.right(), 1440.0 - moshionly_app::shell::PANEL_GAP);
    // The layers panel and the inspector stop above it, a gap short.
    for panel in [layout.left, layout.right] {
        assert_eq!(
            panel.bottom() + moshionly_app::shell::PANEL_GAP,
            drawn.top()
        );
    }
}

/// Dialogs on a desktop with no file chooser: every question falls back
/// to a typed path.
struct NoChooser;

impl moshionly_app::dialogs::Dialogs for NoChooser {
    fn open_project(&self) -> Option<std::path::PathBuf> {
        None
    }

    fn save_project(&self, _suggested_name: &str) -> Option<std::path::PathBuf> {
        None
    }

    fn import_images(&self) -> Option<Vec<std::path::PathBuf>> {
        None
    }

    fn open_project_answer(&self) -> DialogAnswer<std::path::PathBuf> {
        DialogAnswer::Unavailable
    }

    fn save_project_answer(&self, _suggested_name: &str) -> DialogAnswer<std::path::PathBuf> {
        DialogAnswer::Unavailable
    }

    fn import_images_answer(&self) -> DialogAnswer<Vec<std::path::PathBuf>> {
        DialogAnswer::Unavailable
    }

    fn export_to_answer(
        &self,
        _suggested_name: &str,
        _format: moshionly_export::Format,
    ) -> DialogAnswer<std::path::PathBuf> {
        DialogAnswer::Unavailable
    }
}

/// What the path field offers.
fn offered_path(harness: &Harness<'_, Shell>) -> String {
    harness
        .get_by_label("Path")
        .accesskit_node()
        .value()
        .expect("the path field has text")
        .to_string()
}

/// Replaces what the path field holds with `text` and presses the
/// prompt's `button`.
fn type_path(harness: &mut Harness<'_, Shell>, text: &str, button: &str) {
    harness.get_by_label("Path").click();
    harness.run();
    harness.key_press_modifiers(Modifiers::COMMAND, Key::A);
    harness.run();
    harness.get_by_label("Path").type_text(text);
    harness.run();
    harness.get_by_label(button).click();
    harness.run();
}

/// The demo project copied into a folder of its own, as `name`.
fn demo_in(folder: &std::path::Path, name: &str) -> std::path::PathBuf {
    let project = folder.join(name);
    std::fs::copy(DEMO, &project).unwrap();
    project
}

#[test]
fn typed_project_paths_start_in_the_projects_folder() {
    let folder = scratch("typed-project");
    let project = demo_in(&folder, "teaser.moshi");
    let mut harness = harness_on(&project);
    harness.state_mut().set_dialogs(Box::new(NoChooser));

    // Save as offers the whole path, in the project's folder.
    harness.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::S);
    harness.run();
    let offered = offered_path(&harness);
    assert!(
        offered.starts_with(&folder.display().to_string()) && offered.ends_with(".moshi"),
        "{offered}"
    );
    // A bare name is saved next to the project, with the extension.
    type_path(&mut harness, "copy", "Save");
    let copy = folder.join("copy.moshi");
    assert!(copy.exists(), "saved as {copy:?}");
    assert_eq!(
        harness.state().editor().project_file(),
        Some(copy.as_path())
    );

    // A bare name to open is looked for in the same folder.
    harness.key_press_modifiers(Modifiers::COMMAND, Key::O);
    harness.run();
    type_path(&mut harness, "teaser.moshi", "Open");
    assert_eq!(
        harness.state().editor().project_file(),
        Some(project.as_path())
    );
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn following_a_system_that_does_not_say_light_or_dark_uses_dark() {
    let mut harness = harness();
    let hint = moshionly_app::theme::SYSTEM_THEME_UNKNOWN;
    // Light first, so the change shows.
    moshionly_app::theme::set_mode(&harness.ctx, moshionly_app::theme::ThemeMode::Light);
    harness.run();
    // The Actions panel's View commands; nothing here says light or dark.
    harness.key_press_modifiers(Modifiers::COMMAND, Key::P);
    harness.run();
    let view = harness.get_by_label("View").rect().center();
    harness.hover_at(view);
    harness.run();
    let follow = harness
        .get_by_label("Theme: follow the system")
        .rect()
        .center();
    // Resting on it says what it does here.
    harness.hover_at(follow);
    for _ in 0..60 {
        harness.step();
    }
    harness.run();
    assert!(harness.query_by_label(hint).is_some(), "the hint");
    click(&mut harness, follow);
    assert_eq!(
        harness.state().settings().theme,
        moshionly_app::theme::ThemeMode::System
    );
    assert_eq!(harness.ctx.theme(), egui::Theme::Dark);
    // And choosing it says so too.
    assert!(harness.query_by_label(hint).is_some(), "the message");
}

#[test]
fn a_typed_save_path_asks_before_it_replaces_a_file_and_refuses_a_folder() {
    let folder = scratch("typed-replace");
    let project = demo_in(&folder, "teaser.moshi");
    let other = demo_in(&folder, "other.moshi");
    let before = std::fs::read(&other).unwrap();
    std::fs::create_dir_all(folder.join("exports")).unwrap();
    let mut harness = harness_on(&project);
    harness.state_mut().set_dialogs(Box::new(NoChooser));
    harness.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::S);
    harness.run();

    // A folder is not a file to save to.
    type_path(&mut harness, "exports/", "Save");
    assert!(
        harness
            .query_by_label("That is a folder. Add a file name at the end.")
            .is_some()
    );
    assert_eq!(
        harness.state().editor().project_file(),
        Some(project.as_path())
    );

    // A file that is there is replaced only on a second Save.
    type_path(&mut harness, "other", "Save");
    assert_eq!(std::fs::read(&other).unwrap(), before, "not replaced yet");
    assert!(
        harness
            .query_by_label("“other.moshi” is there already. Press Save again to replace it.")
            .is_some()
    );
    harness.get_by_label("Save").click();
    harness.run();
    assert_eq!(
        harness.state().editor().project_file(),
        Some(other.as_path())
    );
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn a_typed_export_path_is_whole_and_has_its_extension() {
    let folder = scratch("typed-export");
    let project = demo_in(&folder, "teaser.moshi");
    let mut harness = harness_on(&project);
    harness.state_mut().set_dialogs(Box::new(NoChooser));
    harness.state_mut().open_export_dialog();
    harness
        .state_mut()
        .export_setup_mut()
        .unwrap()
        .choices
        .set_format(moshionly_export::Format::Png);
    harness.run();
    harness.get_by_label("Export…").click();
    harness.run();

    // The field offers the scene's name, in the project's folder, as a PNG.
    let offered = offered_path(&harness);
    assert!(
        offered.starts_with(&folder.display().to_string()) && offered.ends_with(".png"),
        "{offered}"
    );
    // A bare name is written next to the project, with the extension.
    type_path(&mut harness, "still", "Save");
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
    while harness.state().is_exporting() {
        assert!(
            std::time::Instant::now() < deadline,
            "the export took too long"
        );
        std::thread::sleep(std::time::Duration::from_millis(10));
        harness.step();
    }
    assert!(folder.join("still.png").exists());
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn the_chat_attaches_a_typed_picture_when_no_chooser_opens() {
    use moshionly_app::chat::testing::{ScriptedSource, statuses};
    let folder = scratch("typed-attach");
    std::fs::write(folder.join("dot.png"), png()).unwrap();
    let project = demo_in(&folder, "teaser.moshi");
    let mut harness = harness_on(&project);
    let registry = moshionly_ai::ProviderRegistry::new(
        moshionly_ai::AiSettings::default(),
        std::sync::Arc::new(moshionly_ai::MemoryKeyStore::new()),
    );
    let source = ScriptedSource::new(statuses(&["anthropic"]));
    let mut chat =
        moshionly_app::chat::Chat::with_source(registry, std::sync::Arc::new(source), None);
    chat.controller_mut().ensure_checked();
    assert!(
        chat.controller_mut()
            .settle(std::time::Duration::from_secs(10))
    );
    harness.state_mut().set_chat(chat);
    harness.state_mut().set_dialogs(Box::new(NoChooser));
    harness.state_mut().panels_mut().chat_open = true;
    harness.run();

    harness.get_by_label("Attach a picture").click();
    harness.run();
    // The picker could not open: the path is asked for, from the project's
    // folder.
    type_path(&mut harness, "dot.png", "Open");
    assert_eq!(harness.query_all_by_label("Remove picture").count(), 1);
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn toasts_name_layers_instead_of_ids() {
    let mut harness = harness();
    // The engine words its messages for agents, with ids.
    let label = harness
        .state()
        .editor()
        .document()
        .get(&NodeId::from("accent"))
        .unwrap()
        .label();
    assert!(label.contains("\"accent\""), "{label}");
    harness
        .state_mut()
        .toast(moshionly_app::widgets::Toast::error(format!(
            "{label} is not a component"
        )));
    harness.run();
    let shown = harness
        .get_by_label_contains("is not a component")
        .accesskit_node()
        .label()
        .unwrap_or_default()
        .to_string();
    assert_eq!(shown, "“Accent” is not a component");
}

#[test]
fn mp4_says_which_formats_can_be_transparent() {
    let mut harness = harness();
    harness.state_mut().open_export_dialog();
    harness
        .state_mut()
        .export_setup_mut()
        .unwrap()
        .choices
        .set_format(moshionly_export::Format::Mp4);
    harness.run();
    let note =
        "MP4 can't be transparent. PNG, PNG sequence, GIF, WebM, ProRes 4444 and Lottie can.";
    assert_eq!(harness.query_all_by_label(note).count(), 1);
    // The way out is kept when WebM can be written here.
    let webm = moshionly_export::availability()
        .iter()
        .any(|a| a.format == moshionly_export::Format::WebM && a.is_available());
    assert_eq!(harness.query_by_label("Switch to WebM").is_some(), webm);
}
