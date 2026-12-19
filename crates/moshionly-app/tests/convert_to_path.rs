//! Convert to path, asked for the way a person would: from the Actions
//! panel and from the canvas's right-click menu, on a small project of a
//! rectangle, an ellipse, a star, some text and a line.

use egui::{Key, Modifiers, Pos2, pos2, vec2};
use egui_kittest::{
    Harness,
    kittest::{NodeT as _, Queryable as _},
};
use moshionly_agent::SessionHandle;
use moshionly_app::{settings::Settings, shell::Shell, theme};
use moshionly_core::{Document, NodeId, NodeType, io, model::NodeData};
use moshionly_render::{AssetLoader, FontLibrary, Renderer};

/// A scene of 1080 by 1080. The rectangle fades in and has its corners
/// animated; the text is animated letter by letter.
const PROJECT: &str = r##"{"format":"moshionly","version":5,"name":"Shapes","nodes":[
    {"id":"scene","parent":null,"index":"a0","type":"artboard","width":1080,"height":1080},
    {"id":"card","parent":"scene","index":"a0","type":"rect","name":"Card","x":100,"y":100,"width":200,"height":120,"corner_radius":24,"fill":"#3366FF"},
    {"id":"disc","parent":"scene","index":"a1","type":"ellipse","name":"Disc","x":400,"y":100,"width":150,"height":150,"fill":"#FF0000"},
    {"id":"badge","parent":"scene","index":"a2","type":"star","name":"Badge","x":650,"y":100,"width":150,"height":150,"fill":"#00AA00"},
    {"id":"title","parent":"scene","index":"a3","type":"text","name":"Title","x":100,"y":400,"content":"Hello","font_size":96,"fill":"#000000"},
    {"id":"rule","parent":"scene","index":"a4","type":"path","name":"Rule","x":100,"y":700,"width":400,"height":1,
     "stroke":{"paint":"#000000","width":6},
     "path":{"subpaths":[{"anchors":[{"point":[0,0]},{"point":[1,0]}]}]}},
    {"id":"in","parent":"scene","index":"a0","type":"fade_in","target":"card","start":0,"end":500},
    {"id":"round","parent":"scene","index":"a1","type":"corner_radius","target":"card","start":0,"end":500,"to":0},
    {"id":"letters","parent":"scene","index":"a2","type":"text_in","target":"title","start":0,"end":800}
]}"##;

fn id(text: &str) -> NodeId {
    NodeId::from(text)
}

fn harness() -> Harness<'static, Shell> {
    let document: Document = io::parse(PROJECT).expect("the project parses");
    let renderer = Renderer::new(FontLibrary::bundled(), AssetLoader::default());
    let shell = Shell::headless(
        Settings::default(),
        SessionHandle::from_document(document),
        renderer,
    );
    // Tall enough for the whole right-click menu to open below the pointer.
    let mut harness = Harness::builder()
        .with_size(vec2(1440.0, 1500.0))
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

fn document(harness: &Harness<'_, Shell>) -> std::sync::Arc<Document> {
    harness.state().editor().document().clone()
}

fn kind(harness: &Harness<'_, Shell>, layer: &NodeId) -> Option<NodeType> {
    document(harness).get(layer).map(|node| node.node_type())
}

fn selection(harness: &Harness<'_, Shell>) -> Vec<NodeId> {
    harness.state().editor().selection.ids().to_vec()
}

fn screen(harness: &Harness<'_, Shell>, world: Pos2) -> Pos2 {
    let shell = harness.state();
    let canvas = shell.canvas_rect().expect("the canvas has been drawn");
    shell.camera().world_to_screen(canvas, world)
}

fn click(harness: &mut Harness<'_, Shell>, world: Pos2) {
    let at = screen(harness, world);
    harness.hover_at(at);
    harness.drag_at(at);
    harness.drop_at(at);
    harness.run_steps(6);
}

fn right_click(harness: &mut Harness<'_, Shell>, world: Pos2) {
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

/// Runs the first command the Actions panel finds for `words`.
fn from_actions(harness: &mut Harness<'_, Shell>, words: &str) {
    harness.key_press_modifiers(Modifiers::COMMAND, Key::P);
    harness.run_steps(4);
    harness.get_by_label("Search actions…").type_text(words);
    harness.run_steps(4);
    harness.key_press(Key::Enter);
    harness.run_steps(6);
}

fn undo_label(harness: &Harness<'_, Shell>) -> Option<String> {
    harness.state().editor().undo_label()
}

/// The path that took the place of the layer called `name`, when it did.
fn path_called(harness: &Harness<'_, Shell>, name: &str) -> Option<NodeId> {
    let document = document(harness);
    document
        .nodes()
        .find(|node| node.node_type() == NodeType::Path && node.name() == name)
        .map(|node| node.id.clone())
}

#[test]
fn convert_to_path_in_the_actions_panel_turns_the_selected_shape_into_a_path() {
    let mut harness = harness();
    click(&mut harness, pos2(200.0, 160.0));
    assert_eq!(selection(&harness), [id("card")]);
    from_actions(&mut harness, "Convert to path");

    let path = path_called(&harness, "Card").expect("the card is a path now");
    assert_eq!(kind(&harness, &id("card")), None, "the rectangle is gone");
    assert_eq!(
        selection(&harness),
        std::slice::from_ref(&path),
        "and the path is selected"
    );
    let after = document(&harness);
    let NodeData::Path(layer) = &after.get(&path).unwrap().data else {
        panic!("a path");
    };
    assert_eq!(
        (
            layer.layer.x,
            layer.layer.y,
            layer.layer.width,
            layer.layer.height
        ),
        (100.0, 100.0, 200.0, 120.0)
    );
    assert!(layer.fill.is_some(), "the fill stays");
    assert_eq!(
        undo_label(&harness).as_deref(),
        Some("Undo Convert to path")
    );
    // The fade follows it; the corner animation has no use any more.
    assert_eq!(after.get(&id("in")).unwrap().target(), Some(&path));
    assert!(!after.contains(&id("round")));

    // Its points can be edited now: Enter goes in.
    harness.key_press(Key::Enter);
    harness.run_steps(4);
    assert!(harness.state().editor().point_edit().is_some());

    // One undo brings the rectangle back with its actions.
    harness.key_press(Key::Escape);
    harness.run_steps(2);
    harness.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    harness.run_steps(4);
    assert_eq!(kind(&harness, &id("card")), Some(NodeType::Rect));
    assert!(document(&harness).contains(&id("round")));
    assert!(path_called(&harness, "Card").is_none());
}

#[test]
fn an_ellipse_a_star_and_text_can_be_converted_together() {
    let mut harness = harness();
    harness
        .state_mut()
        .editor_mut()
        .selection
        .set([id("disc"), id("badge"), id("title")]);
    harness.run_steps(4);
    from_actions(&mut harness, "Convert to path");
    for name in ["Disc", "Badge", "Title"] {
        assert!(
            path_called(&harness, name).is_some(),
            "{name} is a path now"
        );
    }
    assert_eq!(selection(&harness).len(), 3, "all three stay selected");
    assert_eq!(
        undo_label(&harness).as_deref(),
        Some("Undo Convert to paths")
    );
    // The letters' animation went with the text.
    assert!(!document(&harness).contains(&id("letters")));
}

#[test]
fn the_right_click_menu_of_a_shape_offers_it_and_that_of_a_path_says_why_not() {
    let mut harness = harness();
    right_click(&mut harness, pos2(475.0, 175.0));
    assert_eq!(selection(&harness), [id("disc")]);
    let line = harness.get_by_label("Convert to path");
    assert!(!line.accesskit_node().is_disabled());
    line.click();
    harness.run_steps(6);
    assert_eq!(kind(&harness, &id("disc")), None);
    let path = path_called(&harness, "Disc").expect("the disc is a path now");

    // On the path the line is there, greyed out.
    right_click(&mut harness, pos2(475.0, 175.0));
    assert_eq!(selection(&harness), [path]);
    let line = harness.get_by_label("Convert to path");
    assert!(line.accesskit_node().is_disabled(), "it is a path already");
}

#[test]
fn a_line_is_a_path_already_and_the_command_says_so() {
    let mut harness = harness();
    click(&mut harness, pos2(300.0, 700.0));
    assert_eq!(selection(&harness), [id("rule")]);
    harness.run_steps(2);
    let reason = harness
        .state_mut()
        .commands_mut()
        .disabled_reason(moshionly_app::commands::CommandId::ConvertToPath)
        .map(str::to_owned);
    assert_eq!(reason.as_deref(), Some("This is a path already."));
    assert_eq!(undo_label(&harness), None);
}
