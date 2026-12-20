//! Frames, the way a person meets them: the tool bar's scene menu and the F
//! key, drawing a frame inside the frame under the pointer, wrapping layers
//! in a frame, turning a frame back into a group, going into a frame with a
//! double click, the Clip content switch, and pasting a scene or a Figma
//! design into a scene so that it lands as a frame.
//!
//! The project is one scene with a frame "Outer" (a grey box) holding a frame
//! "Inner" (a darker box with a chip in it) and a badge, and a plain group
//! "Cluster" of a ball and a slab, and a loose rectangle straight in the
//! scene.

use egui::{Key, Modifiers, Pos2, pos2, vec2};
use egui_kittest::{Harness, kittest::Queryable as _};
use moshionly_agent::SessionHandle;
use moshionly_app::{settings::Settings, shell::Shell, shell::Tool, theme};
use moshionly_core::{Document, Family, NodeId, NodeType, io};
use moshionly_render::{AssetLoader, FontLibrary, Renderer};

/// Outer is at 100,100 on the scene and Inner at 150,150, 150 wide and 120
/// tall. The badge is at 400,400.
const PROJECT: &str = r##"{"format":"moshionly","version":6,"name":"Frames","nodes":[
    {"id":"scene","parent":null,"index":"a0","type":"artboard","name":"Home","width":1080,"height":1080,"fill":"#FFFFFF"},
    {"id":"outer","parent":"scene","index":"a0","type":"frame","name":"Outer","x":100,"y":100,"width":500,"height":400,"fill":"#EEEEEE"},
    {"id":"inner","parent":"outer","index":"a0","type":"frame","name":"Inner","x":50,"y":50,"width":150,"height":120,"fill":"#DDDDDD"},
    {"id":"chip","parent":"inner","index":"a0","type":"rect","name":"Chip","x":20,"y":20,"width":40,"height":40,"fill":"#0D99FF"},
    {"id":"badge","parent":"outer","index":"a1","type":"rect","name":"Badge","x":300,"y":300,"width":60,"height":60,"fill":"#FF5A1F"},
    {"id":"cluster","parent":"scene","index":"a1","type":"group","name":"Cluster","x":700,"y":100,"width":200,"height":200},
    {"id":"ball","parent":"cluster","index":"a0","type":"ellipse","name":"Ball","width":100,"height":100,"fill":"#7B61FF"},
    {"id":"slab","parent":"cluster","index":"a1","type":"rect","name":"Slab","x":100,"y":100,"width":100,"height":100,"fill":"#111111"},
    {"id":"loose","parent":"scene","index":"a2","type":"rect","name":"Loose","x":900,"y":700,"width":80,"height":80,"fill":"#CCCCCC"},
    {"id":"chipin","parent":"scene","index":"a0","type":"fade_in","target":"chip","start":0,"end":500}
]}"##;

fn id(text: &str) -> NodeId {
    NodeId::from(text)
}

/// The editor on [`PROJECT`], in a window tall enough for the menus.
fn harness() -> Harness<'static, Shell> {
    let document = io::parse(PROJECT).expect("the project parses");
    let renderer = Renderer::new(FontLibrary::bundled(), AssetLoader::default());
    let shell = Shell::headless(
        Settings::default(),
        SessionHandle::from_document(document),
        renderer,
    );
    let mut harness = Harness::builder()
        .with_size(vec2(1440.0, 1500.0))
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

/// A pause long enough that the next click is not a double click.
fn rest(harness: &mut Harness<'_, Shell>) {
    for _ in 0..30 {
        harness.step();
    }
}

fn click(harness: &mut Harness<'_, Shell>, world: Pos2) {
    rest(harness);
    let at = screen(harness, world);
    harness.hover_at(at);
    harness.drag_at(at);
    harness.drop_at(at);
    harness.run();
}

fn double_click(harness: &mut Harness<'_, Shell>, world: Pos2) {
    rest(harness);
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

fn right_click(harness: &mut Harness<'_, Shell>, world: Pos2) {
    rest(harness);
    let at = screen(harness, world);
    harness.hover_at(at);
    harness.step();
    for pressed in [true, false] {
        harness.event(egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Secondary,
            pressed,
            modifiers: Modifiers::NONE,
        });
        harness.step();
    }
    harness.run_steps(6);
}

/// A right click at a place on the screen.
fn right_click_at(harness: &mut Harness<'_, Shell>, at: Pos2) {
    rest(harness);
    harness.hover_at(at);
    harness.step();
    for pressed in [true, false] {
        harness.event(egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Secondary,
            pressed,
            modifiers: Modifiers::NONE,
        });
        harness.step();
    }
    harness.run_steps(6);
}

/// A drag from one place on the scene to another.
fn drag(harness: &mut Harness<'_, Shell>, from: Pos2, to: Pos2) {
    let (from, to) = (screen(harness, from), screen(harness, to));
    harness.hover_at(from);
    harness.step();
    harness.drag_at(from);
    for step in 1..=4 {
        let t = step as f32 / 4.0;
        harness.hover_at(from + (to - from) * t);
        harness.run();
    }
    harness.drop_at(to);
    harness.run();
}

fn choose(harness: &mut Harness<'_, Shell>, label: &str) {
    harness.get_by_label(label).click();
    harness.run_steps(6);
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

fn document(harness: &Harness<'_, Shell>) -> std::sync::Arc<Document> {
    harness.state().editor().document().clone()
}

fn parent_of(harness: &Harness<'_, Shell>, layer: &str) -> Option<String> {
    document(harness)
        .get(&id(layer))
        .and_then(|node| node.parent.as_ref().map(ToString::to_string))
}

fn type_of(harness: &Harness<'_, Shell>, layer: &str) -> NodeType {
    document(harness).get(&id(layer)).unwrap().node_type()
}

fn undo_label(harness: &Harness<'_, Shell>) -> Option<String> {
    harness.state().editor().undo_label()
}

fn press(harness: &mut Harness<'_, Shell>, modifiers: Modifiers, key: Key) {
    harness.key_press_modifiers(modifiers, key);
    harness.run_steps(4);
}

/// The new layers of `kind` since the project opened.
fn made(harness: &Harness<'_, Shell>, kind: NodeType) -> Vec<NodeId> {
    document(harness)
        .nodes()
        .filter(|node| node.node_type() == kind)
        .map(|node| node.id.clone())
        .filter(|node| !["outer", "inner"].contains(&node.as_str()))
        .collect()
}

#[test]
fn the_f_key_picks_the_frame_tool_and_the_s_key_the_scene_tool() {
    let mut harness = harness();
    assert_eq!(harness.state().tool(), Tool::Select);
    harness.key_press(Key::F);
    harness.run();
    assert_eq!(harness.state().tool(), Tool::Frame);
    assert_eq!(harness.state().scene_tile_tool(), Tool::Frame);
    harness.key_press(Key::S);
    harness.run();
    assert_eq!(harness.state().tool(), Tool::Artboard, "S is the scene");
    assert_eq!(harness.state().scene_tile_tool(), Tool::Artboard);
    // A picks no tool any more.
    harness.key_press(Key::V);
    harness.run();
    harness.key_press(Key::A);
    harness.run();
    assert_eq!(harness.state().tool(), Tool::Select);
}

#[test]
fn the_scene_tile_has_a_menu_with_the_scene_and_the_frame_and_keeps_the_last() {
    let mut harness = harness();
    harness.get_by_label("Scene and frame").click();
    harness.run();
    // Both are listed, the scene first.
    let rows = |label: &str| -> Vec<egui::Rect> {
        let mut rects: Vec<_> = harness
            .get_all_by_label(label)
            .map(|node| node.rect())
            .collect();
        rects.sort_by(|a, b| a.top().total_cmp(&b.top()));
        rects
    };
    let scene = rows("Scene");
    let frame = rows("Frame");
    assert!(!scene.is_empty() && !frame.is_empty(), "the menu is open");
    assert!(scene[0].top() < frame[0].top(), "the scene is listed first");
    let at = frame[0].center();
    harness.hover_at(at);
    harness.drag_at(at);
    harness.drop_at(at);
    harness.run();
    assert_eq!(harness.state().tool(), Tool::Frame);
    assert_eq!(harness.state().scene_tile_tool(), Tool::Frame);

    // Back to select: the tile keeps showing the frame, and its key is F.
    harness.key_press(Key::V);
    harness.run();
    assert_eq!(harness.state().tool(), Tool::Select);
    assert_eq!(harness.state().scene_tile_tool(), Tool::Frame);
}

#[test]
fn the_frame_tool_draws_inside_the_frame_under_the_pointer_and_it_is_one_undo_step() {
    let mut harness = harness();
    // In Outer, below Inner.
    harness.key_press(Key::F);
    harness.run();
    drag(&mut harness, pos2(200.0, 300.0), pos2(260.0, 360.0));
    let drawn = made(&harness, NodeType::Frame);
    assert_eq!(drawn.len(), 1, "one new frame");
    let one = drawn[0].to_string();
    assert_eq!(parent_of(&harness, &one).as_deref(), Some("outer"));
    let layer = document(&harness)
        .get(&drawn[0])
        .unwrap()
        .layer()
        .unwrap()
        .clone();
    assert_eq!(
        (layer.x, layer.y, layer.width, layer.height),
        (100.0, 200.0, 60.0, 60.0),
        "its box is given inside Outer"
    );
    assert_eq!(harness.state().tool(), Tool::Select, "back to select");
    assert_eq!(selection(&harness), std::slice::from_ref(&one));
    assert_eq!(undo_label(&harness).as_deref(), Some("Undo Add frame"));

    // Inside Inner, and so in Inner.
    harness.key_press(Key::F);
    harness.run();
    drag(&mut harness, pos2(180.0, 220.0), pos2(240.0, 260.0));
    let both = made(&harness, NodeType::Frame);
    let two = both
        .iter()
        .find(|node| node.as_str() != one)
        .expect("a second frame")
        .to_string();
    assert_eq!(parent_of(&harness, &two).as_deref(), Some("inner"));

    // One undo takes the last one away, and nothing else.
    harness.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    harness.run();
    assert!(!document(&harness).contains(&id(&two)));
    assert!(document(&harness).contains(&id(&one)));

    // And a frame inside a frame in a frame: the one drawn in the first.
    harness.key_press(Key::F);
    harness.run();
    drag(&mut harness, pos2(215.0, 315.0), pos2(245.0, 345.0));
    let third = made(&harness, NodeType::Frame)
        .into_iter()
        .find(|node| ![one.as_str(), "inner"].contains(&node.as_str()))
        .expect("a third frame");
    assert_eq!(
        parent_of(&harness, third.as_str()).as_deref(),
        Some(one.as_str()),
        "frames nest to any depth"
    );
}

#[test]
fn only_a_scene_has_its_name_on_the_canvas_a_frame_has_none() {
    let mut harness = harness();
    // A scene's name sits just above its top-left corner, and a right click
    // on it offers to rename the scene.
    let above = |harness: &Harness<'_, Shell>, corner: Pos2| {
        let at = screen(harness, corner);
        pos2(at.x + 12.0, at.y - 11.0)
    };
    let name_of_scene = above(&harness, pos2(0.0, 0.0));
    right_click_at(&mut harness, name_of_scene);
    assert!(
        harness.query_by_label("Rename scene").is_some(),
        "the scene has its name on the canvas"
    );

    // The same place above a frame's top-left corner is only the scene's
    // background: the frame has no name there. (A fresh window, so that no
    // menu is open.)
    let mut harness = self::harness();
    let above_frame = above(&harness, pos2(100.0, 100.0));
    right_click_at(&mut harness, above_frame);
    assert!(
        harness.query_by_label("Rename scene").is_none(),
        "a frame has no name drawn above it"
    );
    assert!(
        harness.query_by_label("Select all").is_some(),
        "it is the menu of the empty canvas"
    );
}

#[test]
fn the_scene_tool_draws_a_scene_even_over_a_frame() {
    let mut harness = harness();
    harness.key_press(Key::S);
    harness.run();
    drag(&mut harness, pos2(200.0, 300.0), pos2(260.0, 360.0));
    let scenes = document(&harness).artboards().len();
    assert_eq!(scenes, 2, "a second scene, not a frame");
    assert_eq!(made(&harness, NodeType::Frame).len(), 0);
    let new = harness
        .state()
        .editor()
        .selection
        .single()
        .cloned()
        .unwrap();
    assert_eq!(document(&harness).get(&new).unwrap().parent, None);
}

#[test]
fn a_frame_drawn_where_there_is_no_scene_draws_nothing_and_a_hint_says_where_frames_go() {
    let mut harness = harness();
    let nodes = document(&harness).nodes().count();
    harness.key_press(Key::F);
    harness.run();
    // Left of the scene, on the empty canvas: zoomed out far enough to have
    // some.
    for _ in 0..2 {
        harness.state_mut().camera_mut().zoom_out();
    }
    harness.run();
    let off = pos2(-60.0, 300.0);
    let canvas = harness.state().canvas_rect().unwrap();
    assert!(
        canvas.contains(screen(&harness, off)),
        "the spot is on the canvas"
    );
    drag(&mut harness, off, pos2(-20.0, 340.0));
    assert_eq!(
        document(&harness).nodes().count(),
        nodes,
        "nothing was drawn"
    );
    assert_eq!(undo_label(&harness), None, "and nothing can be undone");
    assert!(
        harness
            .query_by_label_contains("Frames go inside a scene")
            .is_some(),
        "the hint is on screen"
    );
    assert_eq!(harness.state().tool(), Tool::Select);
}

#[test]
fn frame_selection_wraps_layers_in_a_frame_in_one_undo_step() {
    let mut harness = harness();
    // A double click on the badge goes in from Outer to the badge.
    double_click(&mut harness, pos2(430.0, 430.0));
    assert_eq!(selection(&harness), ["badge"]);
    let before = undo_label(&harness);

    right_click(&mut harness, pos2(430.0, 430.0));
    choose(&mut harness, "Frame selection");
    assert_eq!(
        undo_label(&harness).as_deref(),
        Some("Undo Frame selection")
    );
    let wrapper = selection(&harness)[0].clone();
    assert_ne!(wrapper, "badge");
    assert_eq!(type_of(&harness, &wrapper), NodeType::Frame);
    assert_eq!(parent_of(&harness, &wrapper).as_deref(), Some("outer"));
    assert_eq!(parent_of(&harness, "badge"), Some(wrapper.clone()));
    // It does not clip and has no fill of its own, so nothing looks
    // different, not even a shadow that reaches past the badge's box.
    let node = document(&harness).get(&id(&wrapper)).unwrap().clone();
    assert_eq!(node.data.clips(), Some(false));
    assert_eq!(node.to_value().get("fill"), None);

    harness.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    harness.run();
    assert_eq!(parent_of(&harness, "badge").as_deref(), Some("outer"));
    assert!(
        !document(&harness).contains(&id(&wrapper)),
        "one undo does it all"
    );
    assert_eq!(undo_label(&harness), before);
}

#[test]
fn frame_to_group_turns_a_frame_into_a_plain_group_and_keeps_what_is_inside() {
    let mut harness = harness();
    click(&mut harness, pos2(500.0, 200.0));
    assert_eq!(selection(&harness), ["outer"]);
    right_click(&mut harness, pos2(500.0, 200.0));
    choose(&mut harness, "Frame to group");
    assert_eq!(type_of(&harness, "outer"), NodeType::Group);
    let value = document(&harness).get(&id("outer")).unwrap().to_value();
    assert_eq!(value.get("fill"), None, "a group has no background");
    assert_eq!(parent_of(&harness, "inner").as_deref(), Some("outer"));
    assert_eq!(selection(&harness), ["outer"]);
    assert_eq!(undo_label(&harness).as_deref(), Some("Undo Frame to group"));
    // It is the other way round with Frame selection: a group can be framed.
    harness.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    harness.run();
    assert_eq!(type_of(&harness, "outer"), NodeType::Frame);
}

#[test]
fn ungroup_takes_a_frame_apart_like_a_group() {
    let mut harness = harness();
    click(&mut harness, pos2(500.0, 200.0));
    assert_eq!(selection(&harness), ["outer"]);
    press(&mut harness, Modifiers::COMMAND | Modifiers::SHIFT, Key::G);
    assert!(
        !document(&harness).contains(&id("outer")),
        "the frame is gone"
    );
    assert_eq!(parent_of(&harness, "inner").as_deref(), Some("scene"));
    assert_eq!(parent_of(&harness, "badge").as_deref(), Some("scene"));
    // They stay where they were on the scene.
    let inner = document(&harness)
        .get(&id("inner"))
        .unwrap()
        .layer()
        .unwrap()
        .clone();
    assert_eq!((inner.x, inner.y), (150.0, 150.0));
    assert_eq!(selection(&harness).len(), 2, "what was inside is selected");
}

#[test]
fn a_click_on_a_frames_own_fill_selects_it_and_a_double_click_goes_one_level_in() {
    let mut harness = harness();
    // The fill of Outer, where nothing inside it is.
    click(&mut harness, pos2(500.0, 200.0));
    assert_eq!(selection(&harness), ["outer"]);
    // On the chip, a click picks the outermost: Outer.
    click(&mut harness, pos2(190.0, 190.0));
    assert_eq!(selection(&harness), ["outer"]);
    // A double click goes one level in: Inner, not the chip.
    double_click(&mut harness, pos2(190.0, 190.0));
    assert_eq!(selection(&harness), ["inner"]);
    // And one more goes to the chip.
    double_click(&mut harness, pos2(190.0, 190.0));
    assert_eq!(selection(&harness), ["chip"]);
}

#[test]
fn a_group_is_still_picked_and_entered_the_same_way() {
    let mut harness = harness();
    click(&mut harness, pos2(750.0, 150.0));
    assert_eq!(selection(&harness), ["cluster"]);
    double_click(&mut harness, pos2(750.0, 150.0));
    assert_eq!(selection(&harness), ["ball"]);
}

#[test]
fn the_clip_content_switch_belongs_to_a_frame_and_a_plain_group_has_no_fill_to_set() {
    let mut harness = harness();
    click(&mut harness, pos2(500.0, 200.0));
    assert_eq!(selection(&harness), ["outer"]);
    let clips =
        |harness: &Harness<'_, Shell>| document(harness).get(&id("outer")).unwrap().data.clips();
    assert_eq!(
        clips(&harness),
        Some(true),
        "a frame clips unless told not to"
    );
    harness.get_by_label("Clip content").click();
    harness.run_steps(4);
    assert_eq!(clips(&harness), Some(false));
    assert_eq!(undo_label(&harness).as_deref(), Some("Undo Clip content"));
    harness.get_by_label("Clip content").click();
    harness.run_steps(4);
    assert_eq!(clips(&harness), Some(true));

    // A plain group has no Clip content switch and no Fill.
    click(&mut harness, pos2(750.0, 150.0));
    assert_eq!(selection(&harness), ["cluster"]);
    assert!(harness.query_by_label("Clip content").is_none());
    assert!(
        harness.query_by_label("Fill").is_none(),
        "a group has no fill"
    );
}

/// Puts the whole scene on the clipboard, as copying it would, and returns
/// what was copied.
fn copy_the_scene(harness: &mut Harness<'_, Shell>) -> String {
    harness
        .state_mut()
        .editor_mut()
        .selection
        .set([id("scene")]);
    harness.run();
    harness.event(egui::Event::Copy);
    harness.step();
    let text = harness
        .output()
        .platform_output
        .commands
        .iter()
        .find_map(|command| match command {
            egui::OutputCommand::CopyText(text) => Some(text.clone()),
            _ => None,
        })
        .expect("the scene went on the clipboard");
    harness.run();
    text
}

#[test]
fn a_scene_pasted_with_a_layer_selected_goes_into_that_scene_as_a_frame() {
    let mut harness = harness();
    let copied = copy_the_scene(&mut harness);
    assert_eq!(document(&harness).artboards().len(), 1);

    // With a layer selected, the scene is pasted where layers would go: the
    // loose rectangle is in the scene, so into the scene.
    click(&mut harness, pos2(940.0, 740.0));
    assert_eq!(selection(&harness), ["loose"]);
    harness.event(egui::Event::Paste(copied));
    harness.run();
    let document = document(&harness);
    assert_eq!(document.artboards().len(), 1, "no second scene");
    let pasted = harness
        .state()
        .editor()
        .selection
        .single()
        .cloned()
        .unwrap();
    let node = document.get(&pasted).unwrap();
    assert_eq!(node.node_type(), NodeType::Frame);
    assert_eq!(node.parent.as_ref(), Some(&id("scene")));
    assert_eq!(node.name(), "Home", "it keeps the scene's name");
    let size = node.layer().unwrap();
    assert_eq!((size.width, size.height), (1080.0, 1080.0));
    // What was in the scene is in the frame, nested as it was.
    let inside = document.children(&pasted, Family::Layer);
    assert_eq!(
        inside.len(),
        3,
        "the copies of Outer, Cluster and the loose rectangle"
    );
    assert!(
        harness
            .query_by_label_contains("went into this scene as a frame")
            .is_some(),
        "a note says what happened"
    );
    // Its timeline came along: the chip still fades in.
    let fades = document
        .nodes()
        .filter(|node| node.node_type() == NodeType::FadeIn)
        .count();
    assert_eq!(fades, 2, "the original's and the copy's");
    document.validate().unwrap();
}

#[test]
fn a_scene_pasted_with_a_frame_selected_goes_into_that_frame() {
    let mut harness = harness();
    let copied = copy_the_scene(&mut harness);
    click(&mut harness, pos2(500.0, 200.0));
    assert_eq!(selection(&harness), ["outer"]);
    harness.event(egui::Event::Paste(copied));
    harness.run();
    let pasted = harness
        .state()
        .editor()
        .selection
        .single()
        .cloned()
        .unwrap();
    assert_eq!(type_of(&harness, pasted.as_str()), NodeType::Frame);
    assert_eq!(
        parent_of(&harness, pasted.as_str()).as_deref(),
        Some("outer")
    );
    assert_eq!(document(&harness).artboards().len(), 1);
}

#[test]
fn a_scene_pasted_with_the_scene_itself_selected_or_nothing_selected_is_a_new_scene() {
    let mut harness = harness();
    let copied = copy_the_scene(&mut harness);
    // The scene is still selected: a copy of it goes beside it.
    harness.event(egui::Event::Paste(copied.clone()));
    harness.run();
    assert_eq!(document(&harness).artboards().len(), 2, "a second scene");

    harness.state_mut().editor_mut().selection.clear();
    harness.run();
    harness.event(egui::Event::Paste(copied));
    harness.run();
    assert_eq!(document(&harness).artboards().len(), 3, "and a third");
}

/// What the Figma plugin's Copy button puts on the clipboard for a frame
/// with three frames in it, one with a frame of its own.
const FIGMA_DESIGN: &str = r##"{
  "format": "moshionly-import", "version": 1,
  "source": { "app": "figma", "file_name": "Launch", "file_key": "abc" },
  "nodes": [
    { "id": "1:1", "type": "artboard", "name": "Row", "width": 340, "height": 100,
      "fill": "#FFFFFF", "source_id": "figma:abc:1:1" },
    { "id": "1:2", "parent": "1:1", "type": "frame", "name": "One", "x": 0, "y": 0, "width": 100, "height": 100,
      "fill": "#FF0000", "source_id": "figma:abc:1:2" },
    { "id": "1:3", "parent": "1:2", "type": "frame", "name": "One inside", "x": 10, "y": 10, "width": 30, "height": 30,
      "clip": false, "source_id": "figma:abc:1:3" },
    { "id": "1:4", "parent": "1:1", "type": "frame", "name": "Two", "x": 110, "y": 0, "width": 100, "height": 100,
      "fill": "#00FF00", "source_id": "figma:abc:1:4" },
    { "id": "1:5", "parent": "1:1", "type": "frame", "name": "Three", "x": 220, "y": 0, "width": 100, "height": 100,
      "fill": "#0000FF", "source_id": "figma:abc:1:5" }
  ],
  "notes": [],
  "plugin_version": "0.3"
}"##;

#[test]
fn a_figma_frame_with_nested_frames_pasted_into_a_scene_comes_over_as_frames_inside_it() {
    let mut harness = harness();
    click(&mut harness, pos2(940.0, 740.0));
    assert_eq!(selection(&harness), ["loose"]);
    harness.event(egui::Event::Paste(FIGMA_DESIGN.to_owned()));
    harness.run();
    let document = document(&harness);
    assert_eq!(
        document.artboards().len(),
        1,
        "no new scene: it is a frame in this one"
    );
    let frames: Vec<_> = document
        .nodes()
        .filter(|node| node.node_type() == NodeType::Frame)
        .filter(|node| !["outer", "inner"].contains(&node.id.as_str()))
        .collect();
    let named = |name: &str| frames.iter().find(|node| node.name() == name).copied();
    let row = named("Row").expect("the Figma frame is a frame here");
    assert_eq!(row.parent.as_ref(), Some(&id("scene")));
    for name in ["One", "Two", "Three"] {
        assert_eq!(
            named(name)
                .unwrap_or_else(|| panic!("{name} is a frame"))
                .parent
                .as_ref(),
            Some(&row.id),
            "{name} is in the row"
        );
    }
    let inside = named("One inside").expect("a frame in a frame in a frame");
    assert_eq!(inside.parent.as_ref(), Some(&named("One").unwrap().id));
    assert_eq!(inside.data.clips(), Some(false), "Clip content stays off");
    document.validate().unwrap();
}

#[test]
fn a_figma_frame_pasted_with_nothing_selected_is_added_as_a_new_scene() {
    let mut harness = harness();
    harness.state_mut().editor_mut().selection.clear();
    harness.run();
    harness.event(egui::Event::Paste(FIGMA_DESIGN.to_owned()));
    harness.run();
    let document = document(&harness);
    assert_eq!(document.artboards().len(), 2, "a scene of its own");
    // Its three frames are frames inside that scene.
    let inside = document
        .nodes()
        .filter(|node| node.node_type() == NodeType::Frame)
        .filter(|node| ["One", "Two", "Three"].contains(&node.name()))
        .count();
    assert_eq!(inside, 3);
}

#[test]
fn paste_here_over_a_frame_puts_the_layers_in_the_deepest_frame_there_centred_on_the_pointer() {
    let mut harness = harness();
    click(&mut harness, pos2(940.0, 740.0));
    assert_eq!(selection(&harness), ["loose"]);
    harness.key_press_modifiers(Modifiers::COMMAND, Key::C);
    harness.run();
    harness.state_mut().editor_mut().selection.clear();
    harness.run();

    // Inside Inner (at 150,150 on the scene), clear of the chip in it.
    right_click(&mut harness, pos2(230.0, 230.0));
    choose(&mut harness, "Paste here");
    assert_eq!(undo_label(&harness).as_deref(), Some("Undo Paste here"));
    let pasted = selection(&harness);
    assert_eq!(pasted.len(), 1);
    assert_ne!(pasted[0], "loose");
    assert_eq!(parent_of(&harness, &pasted[0]).as_deref(), Some("inner"));
    // The 80 by 80 rectangle is centred where the pointer was: 80 across and
    // down inside Inner.
    let layer = document(&harness)
        .get(&id(&pasted[0]))
        .unwrap()
        .layer()
        .unwrap()
        .clone();
    assert_eq!((layer.x, layer.y), (40.0, 40.0));

    // Over the plain group, which holds nothing of its own, it is the scene
    // that gets it, as before.
    harness.state_mut().editor_mut().selection.clear();
    harness.run();
    right_click(&mut harness, pos2(850.0, 250.0));
    choose(&mut harness, "Paste here");
    let pasted = selection(&harness);
    assert_eq!(parent_of(&harness, &pasted[0]).as_deref(), Some("scene"));
    harness.state_mut().editor_mut().undo().unwrap();
    harness.state_mut().editor_mut().undo().unwrap();
    assert_eq!(parent_of(&harness, "loose").as_deref(), Some("scene"));
}
