//! Making a mask in the editor: Use as mask and Remove mask, asked for with
//! the keyboard, the Edit menu, the Actions panel, the layers panel's
//! right-click menu and the canvas's, the way a person would, on a small
//! project of four layers in a row.

use egui::{Key, Modifiers, Pos2, pos2, vec2};
use egui_kittest::{
    Harness,
    kittest::{NodeT as _, Queryable as _},
};
use moshionly_agent::SessionHandle;
use moshionly_app::{commands::CommandId, settings::Settings, shell::Shell, theme};
use moshionly_core::{Document, Family, NodeId, NodeType, Point, io};
use moshionly_render::{AssetLoader, FontLibrary, Renderer};

/// A scene with four layers side by side, back to front: a backdrop, a
/// window, a photo and a caption. The photo moves.
const ROW: &str = r##"{"format":"moshionly","version":4,"name":"Row","nodes":[
    {"id":"scene","parent":null,"index":"a0","type":"artboard","width":1080,"height":1080},
    {"id":"backdrop","parent":"scene","index":"a0","type":"rect","name":"Backdrop","x":100,"y":100,"width":100,"height":100},
    {"id":"window","parent":"scene","index":"a1","type":"ellipse","name":"Window","x":300,"y":100,"width":100,"height":100},
    {"id":"photo","parent":"scene","index":"a2","type":"rect","name":"Photo","x":500,"y":100,"width":100,"height":100},
    {"id":"caption","parent":"scene","index":"a3","type":"rect","name":"Caption","x":700,"y":100,"width":100,"height":100},
    {"id":"slide","parent":"scene","index":"a0","type":"move","target":"photo","start":0,"end":500,"to":{"x":50}}
]}"##;

/// A scene with a backdrop, a card group of three layers (a sticker, a
/// label and a badge) and a caption in front of the card.
const NESTED: &str = r##"{"format":"moshionly","version":4,"name":"Nested","nodes":[
    {"id":"scene","parent":null,"index":"a0","type":"artboard","width":1080,"height":1080},
    {"id":"backdrop","parent":"scene","index":"a0","type":"rect","name":"Backdrop","x":100,"y":100,"width":100,"height":100},
    {"id":"card","parent":"scene","index":"a1","type":"group","name":"Card","x":300,"y":100,"width":400,"height":100},
    {"id":"sticker","parent":"card","index":"a0","type":"rect","name":"Sticker","x":0,"y":0,"width":100,"height":100},
    {"id":"label","parent":"card","index":"a1","type":"ellipse","name":"Label","x":150,"y":0,"width":100,"height":100},
    {"id":"badge","parent":"card","index":"a2","type":"rect","name":"Badge","x":300,"y":0,"width":100,"height":100},
    {"id":"caption","parent":"scene","index":"a2","type":"rect","name":"Caption","x":800,"y":100,"width":100,"height":100}
]}"##;

fn id(text: &str) -> NodeId {
    NodeId::from(text)
}

fn harness_of(json: &str) -> Harness<'static, Shell> {
    let document: Document = io::parse(json).expect("the project parses");
    let renderer = Renderer::new(FontLibrary::bundled(), AssetLoader::default());
    let shell = Shell::headless(
        Settings::default(),
        SessionHandle::from_document(document),
        renderer,
    );
    let mut harness = Harness::builder()
        .with_size(vec2(1440.0, 1100.0))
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

/// The row of layers, with `ids` selected.
fn row(ids: &[&str]) -> Harness<'static, Shell> {
    let mut harness = harness_of(ROW);
    select(&mut harness, ids);
    harness
}

/// The scene with the card group, with `ids` selected.
fn nested(ids: &[&str]) -> Harness<'static, Shell> {
    let mut harness = harness_of(NESTED);
    select(&mut harness, ids);
    harness
}

fn select(harness: &mut Harness<'_, Shell>, ids: &[&str]) {
    harness
        .state_mut()
        .editor_mut()
        .selection
        .set(ids.iter().map(|text| id(text)));
    harness.run_steps(4);
}

fn document(harness: &Harness<'_, Shell>) -> std::sync::Arc<Document> {
    harness.state().editor().document().clone()
}

fn selection(harness: &Harness<'_, Shell>) -> Vec<NodeId> {
    harness.state().editor().selection.ids().to_vec()
}

fn undo_label(harness: &Harness<'_, Shell>) -> Option<String> {
    harness.state().editor().undo_label()
}

/// The layers of `parent`, back to front.
fn layers(harness: &Harness<'_, Shell>, parent: &str) -> Vec<NodeId> {
    document(harness)
        .children(&id(parent), Family::Layer)
        .to_vec()
}

/// Where a layer's top left corner is on the scene.
fn on_scene(harness: &Harness<'_, Shell>, layer: &str) -> Point {
    let document = document(harness);
    document
        .world_transform(&id(layer))
        .expect("the layer is there")
        .apply(Point::ZERO)
}

/// Presses a shortcut and lets the frames run.
fn press(harness: &mut Harness<'_, Shell>, modifiers: Modifiers, key: Key) {
    harness.key_press_modifiers(modifiers, key);
    harness.run_steps(4);
}

/// Presses the shortcut of `command`, as the platform has it.
fn run_shortcut(harness: &mut Harness<'_, Shell>, command: CommandId) {
    let shortcut = command.shortcut().expect("it has a shortcut");
    press(harness, shortcut.modifiers, shortcut.logical_key);
}

/// Where a point of the canvas is on screen.
fn screen(harness: &Harness<'_, Shell>, world: Pos2) -> Pos2 {
    let shell = harness.state();
    let canvas = shell.canvas_rect().expect("the canvas has been drawn");
    shell.camera().world_to_screen(canvas, world)
}

fn right_click(harness: &mut Harness<'_, Shell>, at: Pos2) {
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

fn click(harness: &mut Harness<'_, Shell>, at: Pos2) {
    harness.hover_at(at);
    harness.drag_at(at);
    harness.drop_at(at);
    harness.run_steps(6);
}

/// Whether the line called `label` is greyed out.
fn greyed(harness: &Harness<'_, Shell>, label: &str) -> bool {
    harness.get_by_label(label).accesskit_node().is_disabled()
}

/// Right-clicks the row called `name` in the layers panel. The timeline has
/// rows of the same names, lower down.
fn right_click_row(harness: &mut Harness<'_, Shell>, name: &str) {
    let at = harness
        .get_all_by_role_and_label(egui::accesskit::Role::ListItem, name)
        .min_by(|a, b| a.rect().top().total_cmp(&b.rect().top()))
        .unwrap_or_else(|| panic!("no row called {name}"))
        .rect()
        .center();
    right_click(harness, at);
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

/// Makes a mask group of the window and the layers in front of it.
fn masked(ids: &[&str]) -> Harness<'static, Shell> {
    let mut harness = row(ids);
    run_shortcut(&mut harness, CommandId::UseAsMask);
    harness
}

#[test]
fn control_command_m_makes_the_bottom_selected_layer_the_mask_in_one_undo_step() {
    // Selected front first: the layer behind still becomes the mask.
    let mut harness = row(&["photo", "window"]);
    let before = on_scene(&harness, "window");
    run_shortcut(&mut harness, CommandId::UseAsMask);

    let group = selection(&harness);
    assert_eq!(group.len(), 1, "the new group is selected");
    let document = document(&harness);
    let node = document.get(&group[0]).unwrap();
    assert_eq!(node.node_type(), NodeType::MaskGroup);
    assert_eq!(
        layers(&harness, group[0].as_str()),
        [id("window"), id("photo")],
        "the layer behind is the first child, which is the mask"
    );
    // The group sits where the front layer was, between what was behind and
    // in front of them, and the layers did not move on the scene.
    assert_eq!(
        layers(&harness, "scene"),
        [id("backdrop"), group[0].clone(), id("caption")]
    );
    assert_eq!(on_scene(&harness, "window"), before);
    // The photo's animation is kept.
    assert_eq!(
        document.get(&id("slide")).and_then(|node| node.target()),
        Some(&id("photo"))
    );

    assert_eq!(undo_label(&harness).as_deref(), Some("Undo Use as mask"));
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    assert_eq!(
        layers(&harness, "scene"),
        [id("backdrop"), id("window"), id("photo"), id("caption")]
    );
    assert_eq!(undo_label(&harness), None, "one step put it all back");
}

#[test]
fn one_selected_layer_masks_the_layers_in_front_of_it() {
    let harness = masked(&["window"]);
    let group = selection(&harness)[0].clone();
    assert_eq!(
        layers(&harness, group.as_str()),
        [id("window"), id("photo"), id("caption")]
    );
    // What was behind it stays behind.
    assert_eq!(layers(&harness, "scene"), [id("backdrop"), group]);
    // The group is open in the layers panel, where the mask has its mark.
    assert!(
        harness
            .query_by_role_and_label(egui::accesskit::Role::ListItem, "Window")
            .is_some(),
        "the mask's row shows"
    );
}

#[test]
fn a_layer_with_nothing_in_front_of_it_cannot_be_a_mask_and_says_why() {
    let mut harness = row(&["caption"]);
    right_click_row(&mut harness, "Caption");
    assert!(greyed(&harness, "Use as mask"));
    let line = harness.get_by_label("Use as mask").rect().center();
    harness.hover_at(line);
    harness.run_steps(40);
    assert!(
        harness
            .query_by_label(
                "Nothing is in front of this layer. The layer furthest back becomes the mask, so select it with the layers in front of it, or send it backward first."
            )
            .is_some(),
        "the reason shows"
    );
    // The shortcut does nothing either.
    run_shortcut(&mut harness, CommandId::UseAsMask);
    assert_eq!(undo_label(&harness), None);

    // A scene cannot be a mask, nor can nothing.
    for ids in [&["scene"][..], &[][..]] {
        let mut harness = row(ids);
        run_shortcut(&mut harness, CommandId::UseAsMask);
        assert_eq!(undo_label(&harness), None, "{ids:?}");
    }
}

#[test]
fn the_shortcut_does_nothing_while_a_number_field_is_being_typed_in() {
    let mut harness = row(&["window", "photo"]);
    harness.get_by_label("X").click();
    harness.run_steps(4);
    run_shortcut(&mut harness, CommandId::UseAsMask);
    assert_eq!(undo_label(&harness), None);
}

#[test]
fn remove_mask_turns_the_group_back_into_layers_and_selects_them() {
    let mut harness = masked(&["window", "photo"]);
    from_actions(&mut harness, "remove mask");
    assert_eq!(
        layers(&harness, "scene"),
        [id("backdrop"), id("window"), id("photo"), id("caption")]
    );
    assert_eq!(selection(&harness), [id("window"), id("photo")]);
    assert_eq!(undo_label(&harness).as_deref(), Some("Undo Remove mask"));
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    assert_eq!(
        document(&harness).get(&id("window")).unwrap().node_type(),
        NodeType::Ellipse
    );
    assert_eq!(layers(&harness, "scene").len(), 3, "the mask group is back");
}

#[test]
fn remove_mask_works_from_the_mask_layer_but_not_from_a_masked_one() {
    let mut harness = masked(&["window", "photo"]);
    let group = selection(&harness)[0].clone();

    // The photo is masked, not the mask: nothing to remove for it.
    select(&mut harness, &["photo"]);
    right_click_row(&mut harness, "Photo");
    assert!(greyed(&harness, "Remove mask"));
    harness.key_press(Key::Escape);
    harness.run_steps(4);

    // The window is the mask: its group goes.
    select(&mut harness, &["window"]);
    from_actions(&mut harness, "remove mask");
    assert!(!document(&harness).contains(&group));
    assert_eq!(
        layers(&harness, "scene"),
        [id("backdrop"), id("window"), id("photo"), id("caption")]
    );
}

#[test]
fn remove_mask_leaves_plain_groups_alone() {
    let mut harness = row(&["window", "photo"]);
    press(&mut harness, Modifiers::COMMAND, Key::G);
    let group = selection(&harness)[0].clone();
    assert_eq!(
        document(&harness).get(&group).unwrap().node_type(),
        NodeType::Group
    );
    from_actions(&mut harness, "remove mask");
    assert!(document(&harness).contains(&group), "still a group");
    assert_eq!(undo_label(&harness).as_deref(), Some("Undo Group"));
}

#[test]
fn the_edit_menu_lists_both_commands_with_the_shortcut() {
    let mut harness = row(&["window", "photo"]);
    harness.key_press_modifiers(Modifiers::COMMAND, Key::P);
    harness.run();
    let edit = harness.get_by_label("Edit").rect().center();
    harness.hover_at(edit);
    harness.run_steps(6);
    assert!(!greyed(&harness, "Use as mask"));
    assert!(greyed(&harness, "Remove mask"), "no mask is selected");
    // The page is long: scroll it until the line is inside the panel.
    let over = harness.get_by_label("Cut").rect().center();
    harness.hover_at(over);
    harness.event(egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: egui::vec2(0.0, -200.0),
        phase: egui::TouchPhase::Move,
        modifiers: Modifiers::NONE,
        source: egui::MouseWheelSource::Wheel,
    });
    harness.run_steps(10);
    let line = harness.get_by_label("Use as mask").rect().center();
    click(&mut harness, line);
    assert_eq!(undo_label(&harness).as_deref(), Some("Undo Use as mask"));
    assert_eq!(
        CommandId::UseAsMask.shortcut_label().as_deref(),
        Some(if cfg!(target_os = "macos") {
            "⌃⌘M"
        } else {
            "Ctrl+Alt+M"
        })
    );
}

#[test]
fn the_actions_panel_finds_both_commands() {
    let mut harness = row(&["window", "photo"]);
    from_actions(&mut harness, "mask");
    assert_eq!(undo_label(&harness).as_deref(), Some("Undo Use as mask"));
    // The caption has nothing in front of it: the first line, Use as mask,
    // cannot run, and Enter on it does nothing.
    select(&mut harness, &["caption"]);
    from_actions(&mut harness, "mask");
    assert_eq!(undo_label(&harness).as_deref(), Some("Undo Use as mask"));
    assert_eq!(layers(&harness, "scene").len(), 3);
}

#[test]
fn the_layers_panel_menu_makes_and_removes_masks() {
    let mut harness = row(&["window", "photo"]);
    right_click_row(&mut harness, "Window");
    assert!(greyed(&harness, "Remove mask"));
    harness.get_by_label("Use as mask").click();
    harness.run_steps(6);
    assert_eq!(undo_label(&harness).as_deref(), Some("Undo Use as mask"));

    // The group is selected: its row's menu takes the mask off again.
    let group = selection(&harness)[0].clone();
    right_click_row(&mut harness, "Mask group");
    assert!(!greyed(&harness, "Remove mask"));
    harness.get_by_label("Remove mask").click();
    harness.run_steps(6);
    assert_eq!(undo_label(&harness).as_deref(), Some("Undo Remove mask"));
    assert!(!document(&harness).contains(&group));
}

#[test]
fn the_canvas_menu_makes_and_removes_masks() {
    let mut harness = row(&["window", "photo"]);
    let on_photo = screen(&harness, pos2(550.0, 150.0));
    right_click(&mut harness, on_photo);
    assert_eq!(selection(&harness), [id("window"), id("photo")], "kept");
    assert!(!greyed(&harness, "Use as mask"));
    assert!(greyed(&harness, "Remove mask"));
    harness.get_by_label("Use as mask").click();
    harness.run_steps(6);
    let group = selection(&harness)[0].clone();
    assert_eq!(
        layers(&harness, group.as_str()),
        [id("window"), id("photo")]
    );

    // A right click on the group: its menu offers Remove mask.
    let on_group = screen(&harness, pos2(550.0, 150.0));
    right_click(&mut harness, on_group);
    assert_eq!(selection(&harness), std::slice::from_ref(&group));
    assert!(!greyed(&harness, "Remove mask"));
    harness.get_by_label("Remove mask").click();
    harness.run_steps(6);
    assert!(!document(&harness).contains(&group));
    assert_eq!(selection(&harness), [id("window"), id("photo")]);
}

#[test]
fn a_group_and_a_layer_inside_it_are_two_layers_and_nothing_in_front_is_masked() {
    let mut harness = nested(&["card", "label"]);
    // The group alone would mask the caption in front of it; with its own
    // layer selected too, that is no longer what is asked for.
    right_click_row(&mut harness, "Card");
    assert!(greyed(&harness, "Use as mask"));
    harness.key_press(Key::Escape);
    harness.run_steps(4);
    run_shortcut(&mut harness, CommandId::UseAsMask);
    assert_eq!(undo_label(&harness), None, "nothing changed");
    assert_eq!(
        layers(&harness, "scene"),
        [id("backdrop"), id("card"), id("caption")]
    );
}

#[test]
fn a_layer_that_is_already_a_mask_cannot_be_made_one_again_and_says_why() {
    // The window masks the photo and the caption in a group.
    let mut harness = masked(&["window"]);
    let group = selection(&harness)[0].clone();
    let before = layers(&harness, group.as_str());
    assert_eq!(before, [id("window"), id("photo"), id("caption")]);

    // Selected, the mask has Remove mask but not Use as mask.
    select(&mut harness, &["window"]);
    right_click_row(&mut harness, "Window");
    assert!(greyed(&harness, "Use as mask"));
    assert!(!greyed(&harness, "Remove mask"));
    let line = harness.get_by_label("Use as mask").rect().center();
    harness.hover_at(line);
    harness.run_steps(40);
    assert!(
        harness
            .query_by_label("This layer is already a mask. Use Remove mask to take it off.")
            .is_some(),
        "the reason shows"
    );
    harness.key_press(Key::Escape);
    harness.run_steps(4);

    // The shortcut does nothing: still the one step that made the group,
    // and the group still holds the mask and what it masks.
    run_shortcut(&mut harness, CommandId::UseAsMask);
    assert_eq!(undo_label(&harness).as_deref(), Some("Undo Use as mask"));
    assert_eq!(layers(&harness, group.as_str()), before);
    assert_eq!(layers(&harness, "scene"), [id("backdrop"), group]);
}

#[test]
fn a_mask_among_several_selected_layers_stops_use_as_mask_too() {
    // All the layers of the group: taking them into a new group would leave
    // the group a mask with nothing to mask.
    let mut harness = masked(&["window"]);
    let group = selection(&harness)[0].clone();
    select(&mut harness, &["window", "photo", "caption"]);
    run_shortcut(&mut harness, CommandId::UseAsMask);
    assert_eq!(undo_label(&harness).as_deref(), Some("Undo Use as mask"));
    assert_eq!(
        layers(&harness, group.as_str()),
        [id("window"), id("photo"), id("caption")]
    );

    // Some of them: the mask's group would get a new group for a mask.
    select(&mut harness, &["window", "photo"]);
    right_click_row(&mut harness, "Window");
    assert!(greyed(&harness, "Use as mask"));
    let line = harness.get_by_label("Use as mask").rect().center();
    harness.hover_at(line);
    harness.run_steps(40);
    assert!(
        harness
            .query_by_label(
                "One of the selected layers is already a mask. Use Remove mask to take it off."
            )
            .is_some(),
        "the reason shows"
    );
    harness.key_press(Key::Escape);
    harness.run_steps(4);
    run_shortcut(&mut harness, CommandId::UseAsMask);
    assert_eq!(
        layers(&harness, group.as_str()),
        [id("window"), id("photo"), id("caption")]
    );
}

#[test]
fn one_selected_layer_inside_a_group_masks_only_the_layers_in_front_of_it_there() {
    let mut harness = nested(&["label"]);
    let before = on_scene(&harness, "label");
    run_shortcut(&mut harness, CommandId::UseAsMask);

    let mask = selection(&harness)[0].clone();
    assert_eq!(
        document(&harness).get(&mask).unwrap().node_type(),
        NodeType::MaskGroup
    );
    // The mask group is in the card, in front of what is behind the label,
    // and holds the label and the badge, the one layer in front of it.
    assert_eq!(layers(&harness, "card"), [id("sticker"), mask.clone()]);
    assert_eq!(layers(&harness, mask.as_str()), [id("label"), id("badge")]);
    // What is outside the card is not masked, nor does it move.
    assert_eq!(
        layers(&harness, "scene"),
        [id("backdrop"), id("card"), id("caption")]
    );
    assert_eq!(
        document(&harness).get(&id("card")).unwrap().node_type(),
        NodeType::Group
    );
    assert_eq!(on_scene(&harness, "label"), before);

    assert_eq!(undo_label(&harness).as_deref(), Some("Undo Use as mask"));
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    assert_eq!(
        layers(&harness, "card"),
        [id("sticker"), id("label"), id("badge")]
    );
}
