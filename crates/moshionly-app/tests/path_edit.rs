//! Editing the points of a path after it is drawn, the way a person would:
//! going in with a double click or Enter, selecting, dragging and nudging
//! points, adding and taking them away, smoothing them, and coming out
//! again.
//!
//! The project is one scene with a V-shaped open path ("wave") that moves,
//! a rectangle ("box") to snap to, and a closed triangle ("tri").

use egui::{Key, Modifiers, Pos2, pos2, vec2};
use egui_kittest::{Harness, kittest::Queryable as _};
use moshionly_agent::SessionHandle;
use moshionly_app::{commands::CommandId, settings::Settings, shell::Shell, theme};
use moshionly_core::{Document, NodeId, NodeType, io, model::NodeData};
use moshionly_render::{AssetLoader, FontLibrary, Renderer};

/// The wave's three points are at 200,400, 400,200 and 600,400 on the scene.
const PROJECT: &str = r##"{"format":"moshionly","version":5,"name":"Points","nodes":[
    {"id":"scene","parent":null,"index":"a0","type":"artboard","width":1080,"height":1080},
    {"id":"wave","parent":"scene","index":"a0","type":"path","name":"Wave","x":200,"y":200,"width":400,"height":200,
     "stroke":{"paint":"#000000","width":6},
     "path":{"subpaths":[{"closed":false,"anchors":[
        {"point":[0,1]},{"point":[0.5,0]},{"point":[1,1]}]}]}},
    {"id":"box","parent":"scene","index":"a1","type":"rect","name":"Box","x":700,"y":500,"width":100,"height":100,"fill":"#3366FF"},
    {"id":"tri","parent":"scene","index":"a2","type":"path","name":"Triangle","x":200,"y":700,"width":200,"height":100,
     "fill":"#FF0000",
     "path":{"subpaths":[{"closed":true,"anchors":[
        {"point":[0,1]},{"point":[0.5,0]},{"point":[1,1]}]}]}},
    {"id":"drift","parent":"scene","index":"a3","type":"move","target":"wave","start":0,"end":500,"to":{"x":50,"y":0}}
]}"##;

fn id(text: &str) -> NodeId {
    NodeId::from(text)
}

/// The editor on [`PROJECT`], in a 1440 by 900 window.
fn harness() -> Harness<'static, Shell> {
    let document: Document = io::parse(PROJECT).expect("the project parses");
    let renderer = Renderer::new(FontLibrary::bundled(), AssetLoader::default());
    let shell = Shell::headless(
        Settings::default(),
        SessionHandle::from_document(document),
        renderer,
    );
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

/// Where a point of the scene is on screen.
fn screen(harness: &Harness<'_, Shell>, world: Pos2) -> Pos2 {
    let shell = harness.state();
    let canvas = shell.canvas_rect().expect("the canvas has been drawn");
    shell.camera().world_to_screen(canvas, world)
}

/// A click, with `modifiers` held.
fn click_with(harness: &mut Harness<'_, Shell>, world: Pos2, modifiers: Modifiers) {
    // Long enough after any click before that this is not a double click.
    for _ in 0..30 {
        harness.step();
    }
    let at = screen(harness, world);
    harness.hover_at(at);
    harness.step();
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
    harness.step();
    harness.run();
}

fn click(harness: &mut Harness<'_, Shell>, world: Pos2) {
    click_with(harness, world, Modifiers::NONE);
}

fn double_click(harness: &mut Harness<'_, Shell>, world: Pos2) {
    for _ in 0..30 {
        harness.step();
    }
    let at = screen(harness, world);
    harness.hover_at(at);
    harness.step();
    for _ in 0..2 {
        for pressed in [true, false] {
            harness.event(egui::Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            });
        }
        harness.step();
    }
    harness.run();
}

/// A drag from one place on the scene to another, with `modifiers` held.
fn drag_with(harness: &mut Harness<'_, Shell>, from: Pos2, to: Pos2, modifiers: Modifiers) {
    let (from, to) = (screen(harness, from), screen(harness, to));
    harness.hover_at(from);
    harness.event(egui::Event::ModifiersChanged(modifiers));
    harness.step();
    harness.drag_at(from);
    for step in 1..=4 {
        let t = step as f32 / 4.0;
        harness.hover_at(from + (to - from) * t);
        harness.run();
    }
    harness.drop_at(to);
    harness.run();
    harness.event(egui::Event::ModifiersChanged(Modifiers::NONE));
    harness.run();
}

fn drag(harness: &mut Harness<'_, Shell>, from: Pos2, to: Pos2) {
    drag_with(harness, from, to, Modifiers::NONE);
}

fn press(harness: &mut Harness<'_, Shell>, modifiers: Modifiers, key: Key) {
    harness.key_press_modifiers(modifiers, key);
    harness.run_steps(4);
}

fn document(harness: &Harness<'_, Shell>) -> std::sync::Arc<Document> {
    harness.state().editor().document().clone()
}

/// The points of a path layer, on the scene.
fn points(harness: &Harness<'_, Shell>, layer: &str) -> Vec<Pos2> {
    let document = document(harness);
    let node = document.get(&id(layer)).expect("the layer is there");
    let NodeData::Path(path) = &node.data else {
        panic!("{layer} is not a path");
    };
    let to_scene = document.world_transform(&id(layer)).expect("it is placed");
    path.path.subpaths[0]
        .anchors
        .iter()
        .map(|anchor| {
            let at = to_scene.apply(moshionly_core::Point {
                x: anchor.point[0] * path.layer.width,
                y: anchor.point[1] * path.layer.height,
            });
            pos2(at.x as f32, at.y as f32)
        })
        .collect()
}

/// How many points the path has.
fn count(harness: &Harness<'_, Shell>, layer: &str) -> usize {
    points(harness, layer).len()
}

fn editing(harness: &Harness<'_, Shell>) -> bool {
    harness.state().editor().point_edit().is_some()
}

fn selected_points(harness: &Harness<'_, Shell>) -> usize {
    harness
        .state()
        .editor()
        .point_edit()
        .map_or(0, |edit| edit.selected.len())
}

fn undo_label(harness: &Harness<'_, Shell>) -> Option<String> {
    harness.state().editor().undo_label()
}

fn near(a: Pos2, b: Pos2) -> bool {
    (a - b).length() < 0.01
}

/// The wave selected and its points being edited.
fn editing_the_wave() -> Harness<'static, Shell> {
    let mut harness = harness();
    // A point on the stroke, away from the three points.
    click(&mut harness, pos2(300.0, 300.0));
    assert_eq!(selection(&harness), ["wave"]);
    press(&mut harness, Modifiers::NONE, Key::Enter);
    assert!(editing(&harness), "Enter goes in to the points");
    harness
}

fn selection(harness: &Harness<'_, Shell>) -> Vec<String> {
    harness
        .state()
        .editor()
        .selection
        .ids()
        .iter()
        .map(ToString::to_string)
        .collect()
}

#[test]
fn a_double_click_on_a_selected_path_goes_in_to_its_points_and_escape_comes_out() {
    let mut harness = harness();
    click(&mut harness, pos2(300.0, 300.0));
    assert!(!editing(&harness), "one click only selects");
    double_click(&mut harness, pos2(300.0, 300.0));
    assert!(editing(&harness));
    assert_eq!(selection(&harness), ["wave"]);
    press(&mut harness, Modifiers::NONE, Key::Escape);
    assert!(!editing(&harness));
    assert_eq!(
        selection(&harness),
        ["wave"],
        "Escape came out of the points and did not let go of the layer"
    );
    // The next Escape is the canvas's again.
    press(&mut harness, Modifiers::NONE, Key::Escape);
    assert!(selection(&harness).is_empty());
}

#[test]
fn enter_goes_in_and_enter_comes_out_again() {
    let mut harness = editing_the_wave();
    press(&mut harness, Modifiers::NONE, Key::Enter);
    assert!(!editing(&harness));
    assert_eq!(selection(&harness), ["wave"]);
    press(&mut harness, Modifiers::NONE, Key::Enter);
    assert!(editing(&harness), "and in again");
}

#[test]
fn enter_does_nothing_for_layers_that_are_not_paths_and_the_command_says_why() {
    let mut harness = harness();
    click(&mut harness, pos2(750.0, 550.0));
    assert_eq!(selection(&harness), ["box"]);
    press(&mut harness, Modifiers::NONE, Key::Enter);
    assert!(!editing(&harness));
    let reason = harness
        .state_mut()
        .commands_mut()
        .disabled_reason(CommandId::EditPoints)
        .map(str::to_owned);
    assert_eq!(
        reason.as_deref(),
        Some("Only a path has points. Use Convert to path to make this one.")
    );
}

#[test]
fn enter_that_finishes_typing_in_a_field_does_not_go_in_to_the_points() {
    let mut harness = harness();
    click(&mut harness, pos2(300.0, 300.0));
    harness.get_by_label("X").click();
    harness.run();
    harness.get_by_label("X").type_text("250");
    harness.run();
    harness.key_press(Key::Enter);
    harness.run_steps(4);
    assert!(!editing(&harness), "that Enter was the field's");
    let wave = document(&harness)
        .get(&id("wave"))
        .unwrap()
        .layer()
        .unwrap()
        .x;
    assert_eq!(wave, 250.0);
    // The next one is the canvas's.
    press(&mut harness, Modifiers::NONE, Key::Enter);
    assert!(editing(&harness));
}

#[test]
fn escape_belongs_to_a_dialog_that_opens_over_the_points() {
    let mut harness = editing_the_wave();
    harness.state_mut().open_export_dialog();
    harness.run_steps(3);
    assert!(harness.state().is_export_dialog_open());
    press(&mut harness, Modifiers::NONE, Key::Escape);
    assert!(
        !harness.state().is_export_dialog_open(),
        "the first Escape closes the dialog"
    );
    assert!(editing(&harness), "and leaves the points alone");
    press(&mut harness, Modifiers::NONE, Key::Escape);
    assert!(!editing(&harness), "the next is the points'");
}

#[test]
fn points_are_not_edited_in_the_animate_tab() {
    let mut harness = editing_the_wave();
    harness.state_mut().inspector_mut().tab = moshionly_app::shell::InspectorTab::Animate;
    harness.run_steps(3);
    assert!(!editing(&harness), "the Design tab is where the points are");
    press(&mut harness, Modifiers::NONE, Key::Enter);
    assert!(!editing(&harness));
}

#[test]
fn clicking_a_point_selects_it_and_shift_adds_another() {
    let mut harness = editing_the_wave();
    click(&mut harness, pos2(400.0, 200.0));
    assert_eq!(selected_points(&harness), 1);
    click_with(&mut harness, pos2(200.0, 400.0), Modifiers::SHIFT);
    assert_eq!(selected_points(&harness), 2);
    // Shift on a selected point takes it away again.
    click_with(&mut harness, pos2(400.0, 200.0), Modifiers::SHIFT);
    assert_eq!(selected_points(&harness), 1);
    // A click on a point alone selects only that one.
    click(&mut harness, pos2(600.0, 400.0));
    assert_eq!(selected_points(&harness), 1);
    assert!(undo_label(&harness).is_none(), "selecting changes nothing");
}

#[test]
fn a_box_around_points_selects_them() {
    let mut harness = editing_the_wave();
    drag(&mut harness, pos2(150.0, 150.0), pos2(450.0, 450.0));
    // The left point and the peak, not the right one.
    assert_eq!(selected_points(&harness), 2);
    assert!(editing(&harness));
    assert!(undo_label(&harness).is_none());
}

#[test]
fn dragging_a_point_moves_only_it_and_one_undo_puts_it_back() {
    let mut harness = editing_the_wave();
    let before = document(&harness);
    drag(&mut harness, pos2(400.0, 200.0), pos2(420.0, 150.0));
    let after = points(&harness, "wave");
    assert!(near(after[1], pos2(420.0, 150.0)), "the peak is {after:?}");
    // Nothing else moved on the scene, though the layer's box changed.
    assert!(near(after[0], pos2(200.0, 400.0)));
    assert!(near(after[2], pos2(600.0, 400.0)));
    assert_eq!(undo_label(&harness).as_deref(), Some("Undo Move points"));
    // The animation is still there and still on the wave.
    let drift = document(&harness).get(&id("drift")).cloned().unwrap();
    assert_eq!(drift.node_type(), NodeType::Move);
    assert_eq!(drift.target().map(NodeId::as_str), Some("wave"));
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    assert_eq!(*document(&harness), *before, "one step undid the drag");
    assert!(editing(&harness), "and it is still the path's points");
}

#[test]
fn a_dragged_point_snaps_to_the_edge_of_another_layer() {
    let mut harness = editing_the_wave();
    // The box's left edge is at 700; two points short of it is near enough.
    drag(&mut harness, pos2(400.0, 200.0), pos2(698.0, 260.0));
    let peak = points(&harness, "wave")[1];
    assert!((peak.x - 700.0).abs() < 0.01, "snapped, at {peak:?}");
}

#[test]
fn the_arrow_keys_move_the_selected_points_by_one_or_ten_with_shift() {
    let mut harness = editing_the_wave();
    click(&mut harness, pos2(400.0, 200.0));
    press(&mut harness, Modifiers::NONE, Key::ArrowRight);
    assert!(near(points(&harness, "wave")[1], pos2(401.0, 200.0)));
    press(&mut harness, Modifiers::SHIFT, Key::ArrowDown);
    assert!(near(points(&harness, "wave")[1], pos2(401.0, 210.0)));
    // The layer itself did not move: the others stay where they were.
    assert!(near(points(&harness, "wave")[0], pos2(200.0, 400.0)));
    // With no point selected the arrow keys leave the path alone.
    let before = points(&harness, "wave");
    click(&mut harness, pos2(100.0, 100.0));
    assert!(
        editing(&harness),
        "a click on nothing only lets go of points"
    );
    assert_eq!(selected_points(&harness), 0);
    press(&mut harness, Modifiers::NONE, Key::ArrowRight);
    assert_eq!(points(&harness, "wave"), before);
}

#[test]
fn a_click_on_the_outline_adds_a_point_there() {
    let mut harness = editing_the_wave();
    click(&mut harness, pos2(300.0, 300.0));
    let all = points(&harness, "wave");
    assert_eq!(all.len(), 4);
    assert!(
        near(all[1], pos2(300.0, 300.0)),
        "added in between: {all:?}"
    );
    assert_eq!(selected_points(&harness), 1, "and selected");
    assert_eq!(undo_label(&harness).as_deref(), Some("Undo Add point"));
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    assert_eq!(count(&harness, "wave"), 3);
}

#[test]
fn delete_takes_the_selected_point_away_and_joins_its_neighbours() {
    let mut harness = editing_the_wave();
    click(&mut harness, pos2(400.0, 200.0));
    press(&mut harness, Modifiers::NONE, Key::Backspace);
    assert_eq!(count(&harness, "wave"), 2);
    assert!(editing(&harness), "the layer stays and so does the mode");
    assert_eq!(undo_label(&harness).as_deref(), Some("Undo Delete points"));
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    assert_eq!(count(&harness, "wave"), 3);
}

#[test]
fn deleting_every_point_deletes_the_layer_in_one_step() {
    let mut harness = editing_the_wave();
    press(&mut harness, Modifiers::COMMAND, Key::A);
    assert_eq!(selected_points(&harness), 3);
    press(&mut harness, Modifiers::NONE, Key::Backspace);
    assert!(!editing(&harness));
    assert!(document(&harness).get(&id("wave")).is_none());
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    assert!(document(&harness).get(&id("wave")).is_some());
    assert_eq!(count(&harness, "wave"), 3);
}

#[test]
fn a_double_click_on_a_point_makes_it_smooth_and_again_makes_it_a_corner() {
    let mut harness = editing_the_wave();
    let smooth = |harness: &Harness<'_, Shell>| {
        let document = document(harness);
        let NodeData::Path(path) = &document.get(&id("wave")).unwrap().data else {
            panic!("a path");
        };
        let anchor = path.path.subpaths[0].anchors[1];
        anchor.handle_in.is_some() && anchor.handle_out.is_some()
    };
    assert!(!smooth(&harness));
    double_click(&mut harness, pos2(400.0, 200.0));
    assert!(smooth(&harness), "the peak is smooth now");
    double_click(&mut harness, pos2(400.0, 200.0));
    assert!(!smooth(&harness), "and a corner again");
}

#[test]
fn a_smooth_points_handles_move_together_and_alt_moves_one_alone() {
    let mut harness = editing_the_wave();
    double_click(&mut harness, pos2(400.0, 200.0));
    let handles = |harness: &Harness<'_, Shell>| {
        let document = document(harness);
        let NodeData::Path(path) = &document.get(&id("wave")).unwrap().data else {
            panic!("a path");
        };
        let to_scene = document.world_transform(&id("wave")).unwrap();
        let anchor = path.path.subpaths[0].anchors[1];
        let on_scene = |p: [f64; 2]| {
            let at = to_scene.apply(moshionly_core::Point {
                x: p[0] * path.layer.width,
                y: p[1] * path.layer.height,
            });
            pos2(at.x as f32, at.y as f32)
        };
        (
            on_scene(anchor.point),
            on_scene(anchor.handle_in.unwrap()),
            on_scene(anchor.handle_out.unwrap()),
        )
    };
    let (peak, handle_in, handle_out) = handles(&harness);
    // A smooth point's handles are opposite each other.
    assert!(near(peak + (peak - handle_in), handle_out));
    // Pulling the outgoing one up and over drags the other round.
    drag(&mut harness, handle_out, handle_out + vec2(10.0, -30.0));
    let (_, now_in, now_out) = handles(&harness);
    assert!(near(now_out, handle_out + vec2(10.0, -30.0)));
    assert!(
        near(peak + (peak - now_in), now_out),
        "mirrored: {now_in:?}"
    );
    assert_eq!(undo_label(&harness).as_deref(), Some("Undo Move handle"));
    // With Alt held the other one stays.
    drag_with(
        &mut harness,
        now_out,
        now_out + vec2(30.0, 10.0),
        Modifiers::ALT,
    );
    let (_, alone_in, alone_out) = handles(&harness);
    assert!(near(alone_out, now_out + vec2(30.0, 10.0)));
    assert!(near(alone_in, now_in), "the other handle stayed");
}

/// Runs the first command the Actions panel finds for `words`.
fn from_actions(harness: &mut Harness<'_, Shell>, words: &str) {
    harness.key_press_modifiers(Modifiers::COMMAND, Key::P);
    harness.run_steps(4);
    harness.get_by_label("Search actions…").type_text(words);
    harness.run_steps(4);
    harness.key_press(Key::Enter);
    harness.run_steps(6);
}

/// Whether the wave is closed.
fn closed(harness: &Harness<'_, Shell>) -> bool {
    let document = document(harness);
    let NodeData::Path(path) = &document.get(&id("wave")).unwrap().data else {
        panic!("a path");
    };
    path.path.subpaths[0].closed
}

#[test]
fn close_path_and_open_path_are_commands_that_work_on_the_selected_points() {
    let mut harness = editing_the_wave();
    // Nothing is selected, so neither has anything to do.
    harness.run_steps(2);
    let registry = harness.state_mut().commands_mut();
    assert!(!registry.is_enabled(CommandId::OpenPath));
    click(&mut harness, pos2(200.0, 400.0));
    from_actions(&mut harness, "Close path");
    assert!(closed(&harness));
    assert_eq!(undo_label(&harness).as_deref(), Some("Undo Close path"));
    assert!(editing(&harness), "closing does not leave the points");
    // The closing segment can be taken away again from a point of it.
    click(&mut harness, pos2(200.0, 400.0));
    from_actions(&mut harness, "Open path");
    assert!(!closed(&harness));
    assert_eq!(undo_label(&harness).as_deref(), Some("Undo Open path"));
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    assert!(closed(&harness));
}

#[test]
fn the_rest_of_the_canvas_dims_while_points_are_edited() {
    let mut harness = harness();
    let scene = id("scene");
    let focus = |harness: &Harness<'_, Shell>| {
        harness
            .state()
            .pictures()
            .requested(&scene)
            .and_then(|key| key.focus.clone())
    };
    click(&mut harness, pos2(300.0, 300.0));
    assert_eq!(focus(&harness), None);
    press(&mut harness, Modifiers::NONE, Key::Enter);
    assert_eq!(focus(&harness), Some(id("wave")));
    press(&mut harness, Modifiers::NONE, Key::Escape);
    assert_eq!(focus(&harness), None, "everything is as it was drawn again");
}

#[test]
fn clicking_another_layer_comes_out_and_selects_it() {
    let mut harness = editing_the_wave();
    click(&mut harness, pos2(750.0, 550.0));
    assert!(!editing(&harness));
    assert_eq!(selection(&harness), ["box"]);
}

#[test]
fn a_project_saved_before_this_still_opens_with_its_paths_editable() {
    // A version 5 file with a path in it still opens, and is saved as the
    // current version with the path as it was.
    let document = io::parse(PROJECT).expect("opens");
    assert!(document.get(&id("wave")).is_some());
    assert!(PROJECT.contains("\"version\":5"));
    let saved = io::to_string(&document);
    assert!(saved.contains(&format!("\"version\": {}", io::VERSION)));
    let reopened = io::parse(&saved).expect("opens again");
    assert_eq!(reopened.get(&id("wave")), document.get(&id("wave")));
}
