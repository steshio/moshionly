//! The right-click menu of the canvas, used the way a person would on the
//! demo project: right-click a layer, the empty canvas or a scene's name,
//! pick a line, or close the menu again.

use egui::{Key, Modifiers, Pos2, pos2, vec2};
use egui_kittest::{
    Harness,
    kittest::{NodeT as _, Queryable as _},
};
use moshionly_agent::SessionHandle;
use moshionly_app::{
    commands::CommandId,
    settings::Settings,
    shell::{InspectorTab, Shell},
    theme,
};
use moshionly_core::{NodeId, NodeType};
use moshionly_render::{AssetLoader, FontLibrary, Renderer};

/// The demo project that comes with the engine.
const DEMO: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../moshionly-core/examples/demo.moshi"
);

/// The editor on the demo project, in a 1440 by 1500 window: tall enough for
/// the whole menu to open below the pointer.
fn harness() -> Harness<'static, Shell> {
    harness_in(Settings::default(), vec2(1440.0, 1500.0))
}

/// The editor on the demo project with `settings`, in a window of `size`.
fn harness_in(settings: Settings, size: egui::Vec2) -> Harness<'static, Shell> {
    let session = SessionHandle::open(DEMO).expect("the demo opens");
    let renderer = Renderer::new(FontLibrary::bundled(), AssetLoader::default());
    let shell = Shell::headless(settings, session, renderer);
    let mut harness = Harness::builder()
        .with_size(size)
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

/// A plain click.
fn click(harness: &mut Harness<'_, Shell>, at: Pos2) {
    harness.hover_at(at);
    harness.drag_at(at);
    harness.drop_at(at);
    harness.run();
}

/// A click with the secondary button, which opens the menu.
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

/// Chooses the line `label` of the open menu.
fn choose(harness: &mut Harness<'_, Shell>, label: &str) {
    harness.get_by_label(label).click();
    harness.run_steps(6);
}

fn selection(harness: &Harness<'_, Shell>) -> Vec<NodeId> {
    harness.state().editor().selection.ids().to_vec()
}

fn undo_label(harness: &Harness<'_, Shell>) -> Option<String> {
    harness.state().editor().undo_label()
}

/// Whether a line called `label` is in the open menu.
fn listed(harness: &Harness<'_, Shell>, label: &str) -> bool {
    harness.query_by_label(label).is_some()
}

/// A spot of the demo's card that no layer inside it covers, where a click
/// selects the card itself.
fn on_card(harness: &Harness<'_, Shell>) -> Pos2 {
    screen(harness, pos2(400.0, 650.0))
}

/// A spot of the demo's scene with nothing on it.
fn on_nothing(harness: &Harness<'_, Shell>) -> Pos2 {
    screen(harness, pos2(100.0, 100.0))
}

/// The name above the demo's scene.
fn scene_name(harness: &Harness<'_, Shell>) -> Pos2 {
    let shell = harness.state();
    let scene = NodeId::from("scene");
    let rect = shell.editor().artboard_rect(&scene).unwrap();
    let corner = screen(harness, rect.min);
    pos2(corner.x + 12.0, corner.y - 11.0)
}

/// The lines the ticket asks of the menu of a layer.
const LAYER_LINES: [&str; 20] = [
    "Cut",
    "Copy",
    "Paste",
    "Paste here",
    "Duplicate",
    "Delete",
    "Group selection",
    "Frame selection",
    "Ungroup",
    "Frame to group",
    "Bring to front",
    "Bring forward",
    "Send backward",
    "Send to back",
    "Hide layer",
    "Lock layer",
    "Create component",
    "Go to main component",
    "Detach instance",
    "Rename layer",
];

#[test]
fn a_right_click_on_a_layer_opens_a_menu_at_the_pointer_and_group_groups_it() {
    // A window tall enough for the whole menu to open below the pointer.
    let mut harness = harness_in(Settings::default(), vec2(1440.0, 1800.0));
    let at = on_card(&harness);
    right_click(&mut harness, at);

    // The layer was selected, and the menu lists what can be done to it.
    assert_eq!(selection(&harness), [NodeId::from("card")]);
    for line in LAYER_LINES {
        assert!(listed(&harness, line), "{line} is not in the menu");
    }
    // It opens where the pointer is.
    let first = harness.get_by_label("Cut").rect();
    assert!(
        (first.left() - at.x).abs() < 40.0 && (first.top() - at.y).abs() < 60.0,
        "the menu is at {first:?}, the pointer at {at:?}"
    );

    choose(&mut harness, "Group selection");
    assert_eq!(undo_label(&harness).as_deref(), Some("Undo Group"));
    let document = harness.state().editor().document().clone();
    let group = selection(&harness)[0].clone();
    assert_ne!(group, NodeId::from("card"));
    assert_eq!(
        document.get(&NodeId::from("card")).unwrap().parent.as_ref(),
        Some(&group),
        "the card is inside the new group"
    );
    assert!(!listed(&harness, "Group selection"), "the menu closed");
}

#[test]
fn the_menu_works_on_the_whole_selection_when_the_layer_is_selected() {
    let mut harness = harness();
    harness
        .state_mut()
        .editor_mut()
        .selection
        .set([NodeId::from("card"), NodeId::from("dot")]);
    harness.run();
    let at = on_card(&harness);
    right_click(&mut harness, at);
    assert_eq!(
        selection(&harness),
        [NodeId::from("card"), NodeId::from("dot")],
        "a right click on a layer that is selected leaves the selection"
    );
    assert!(listed(&harness, "Hide layers"), "named for several");
}

#[test]
fn lines_that_cannot_run_are_greyed_out_and_say_why() {
    let mut harness = harness();
    let at = on_card(&harness);
    right_click(&mut harness, at);
    // The card is a frame: a frame can be taken apart like a group, and
    // turned into a group, and is not a component or an instance.
    let enabled = |harness: &Harness<'_, Shell>, label: &str| {
        !harness.get_by_label(label).accesskit_node().is_disabled()
    };
    assert!(enabled(&harness, "Ungroup"));
    assert!(enabled(&harness, "Frame to group"));
    assert!(enabled(&harness, "Group selection"));
    assert!(enabled(&harness, "Frame selection"));
    assert!(!enabled(&harness, "Go to main component"));
    assert!(!enabled(&harness, "Detach instance"));

    // The pointer resting on a greyed line says why it cannot run.
    let line = harness.get_by_label("Detach instance").rect().center();
    harness.hover_at(line);
    harness.run_steps(40);
    assert!(
        harness
            .query_by_label("Select an instance to detach.")
            .is_some(),
        "the reason shows"
    );

    // A layer that is not a group cannot be taken apart: that is an Edit
    // command, and it says why too.
    let mut harness = self::harness();
    harness
        .state_mut()
        .editor_mut()
        .selection
        .select(NodeId::from("dot"));
    harness.run();
    let dot = screen(&harness, pos2(766.0, 666.0));
    right_click(&mut harness, dot);
    assert_eq!(selection(&harness), [NodeId::from("dot")]);
    assert!(!enabled(&harness, "Ungroup"));
    assert!(!enabled(&harness, "Frame to group"));
    let line = harness.get_by_label("Ungroup").rect().center();
    harness.hover_at(line);
    harness.run_steps(40);
    assert!(
        harness
            .query_by_label("Select a group or a frame to take apart.")
            .is_some(),
        "the reason shows"
    );
}

#[test]
fn escape_closes_the_menu_without_deselecting_and_then_deselects() {
    let mut harness = harness();
    let at = on_card(&harness);
    right_click(&mut harness, at);
    assert!(listed(&harness, "Cut"));
    let before = undo_label(&harness);

    harness.key_press(Key::Escape);
    harness.run_steps(6);
    assert!(!listed(&harness, "Cut"), "the menu closed");
    assert_eq!(
        selection(&harness),
        [NodeId::from("card")],
        "still selected"
    );
    assert_eq!(undo_label(&harness), before, "nothing changed");

    // The next Escape means what it always did.
    harness.key_press(Key::Escape);
    harness.run_steps(6);
    assert!(selection(&harness).is_empty());
}

#[test]
fn a_click_elsewhere_closes_the_menu_and_changes_nothing() {
    let mut harness = harness();
    let at = on_card(&harness);
    right_click(&mut harness, at);
    assert!(listed(&harness, "Cut"));
    let before = undo_label(&harness);

    // A plain click on the empty part of the scene would deselect.
    let elsewhere = on_nothing(&harness);
    click(&mut harness, elsewhere);
    harness.run_steps(6);
    assert!(!listed(&harness, "Cut"), "the menu closed");
    assert_eq!(
        selection(&harness),
        [NodeId::from("card")],
        "still selected"
    );
    assert_eq!(undo_label(&harness), before, "nothing changed");

    // With the menu gone, the next click works as usual.
    click(&mut harness, elsewhere);
    assert!(selection(&harness).is_empty());
}

#[test]
fn a_right_click_elsewhere_moves_the_menu_there() {
    let mut harness = harness();
    let at = on_card(&harness);
    right_click(&mut harness, at);
    assert!(listed(&harness, "Group selection"));
    let elsewhere = on_nothing(&harness);
    right_click(&mut harness, elsewhere);
    assert!(!listed(&harness, "Group selection"));
    assert!(listed(&harness, "Select all"), "the canvas's menu is open");
}

#[test]
fn the_empty_canvas_offers_paste_here_select_all_and_zoom_to_fit() {
    let mut harness = harness();
    let at = on_nothing(&harness);
    right_click(&mut harness, at);
    for line in ["Paste here", "Select all", "Zoom to fit"] {
        assert!(listed(&harness, line), "{line} is not in the menu");
    }
    // Nothing that works on a layer.
    assert!(!listed(&harness, "Group selection"));
    assert!(selection(&harness).is_empty(), "nothing was selected");

    choose(&mut harness, "Select all");
    assert_eq!(
        selection(&harness),
        [NodeId::from("card")],
        "the scene's layers"
    );
}

/// The frame of a layer: `x`, `y`, `width` and `height`.
fn frame(harness: &Harness<'_, Shell>, id: &NodeId) -> (f64, f64, f64, f64) {
    let document = harness.state().editor().document().clone();
    let layer = document.get(id).unwrap().layer().unwrap().clone();
    (layer.x, layer.y, layer.width, layer.height)
}

#[test]
fn paste_here_pastes_at_the_pointer() {
    let mut harness = harness();
    // Copy the card with the keyboard.
    let card = on_card(&harness);
    click(&mut harness, card);
    harness.key_press_modifiers(Modifiers::COMMAND, Key::C);
    harness.run();

    let layers_before = harness.state().editor().document().len();
    let here = pos2(100.0, 100.0);
    let spot = screen(&harness, here);
    right_click(&mut harness, spot);
    choose(&mut harness, "Paste here");

    assert_eq!(undo_label(&harness).as_deref(), Some("Undo Paste here"));
    assert!(harness.state().editor().document().len() > layers_before);
    let pasted = selection(&harness);
    assert_eq!(pasted.len(), 1, "the pasted layer is selected");
    assert_ne!(pasted[0], NodeId::from("card"), "a copy");
    // The 600 by 400 card is centred on the point, in the scene's own
    // coordinates (the scene is at the origin).
    assert_eq!(frame(&harness, &pasted[0]), (-200.0, -100.0, 600.0, 400.0));
    let document = harness.state().editor().document().clone();
    assert_eq!(
        document.get(&pasted[0]).unwrap().parent,
        Some(NodeId::from("scene")),
        "on the scene under the pointer"
    );
}

#[test]
fn paste_from_the_menu_still_pastes_where_the_card_was() {
    // Plain Paste is not changed: beside the selected layer, same place.
    let mut harness = harness();
    let card = on_card(&harness);
    click(&mut harness, card);
    harness.key_press_modifiers(Modifiers::COMMAND, Key::C);
    harness.run();
    right_click(&mut harness, card);
    choose(&mut harness, "Paste");
    assert_eq!(undo_label(&harness).as_deref(), Some("Undo Paste"));
    let pasted = selection(&harness);
    assert_eq!(frame(&harness, &pasted[0]), (240.0, 340.0, 600.0, 400.0));
}

#[test]
fn a_scene_name_has_its_own_menu() {
    let mut harness = harness();
    let at = scene_name(&harness);
    right_click(&mut harness, at);
    for line in [
        "Rename scene",
        "Duplicate scene",
        "Export this scene…",
        "Delete scene",
    ] {
        assert!(listed(&harness, line), "{line} is not in the menu");
    }
    assert!(!listed(&harness, "Group selection"), "not a layer's menu");
    assert_eq!(selection(&harness), [NodeId::from("scene")]);

    choose(&mut harness, "Duplicate scene");
    assert_eq!(harness.state().editor().document().artboards().len(), 2);
    assert_eq!(undo_label(&harness).as_deref(), Some("Undo Duplicate"));
}

#[test]
fn a_scene_can_be_renamed_exported_and_deleted_from_its_menu() {
    // Rename: the name above the scene turns into a field.
    let mut harness = harness();
    let at = scene_name(&harness);
    right_click(&mut harness, at);
    choose(&mut harness, "Rename scene");
    harness.get_by_label("Scene name");

    // Export opens the export dialog for that scene.
    let mut harness = self::harness();
    let at = scene_name(&harness);
    right_click(&mut harness, at);
    choose(&mut harness, "Export this scene…");
    assert!(harness.state().is_export_dialog_open());

    // Delete takes the scene with its layers, and can be undone.
    let mut harness = self::harness();
    let at = scene_name(&harness);
    right_click(&mut harness, at);
    choose(&mut harness, "Delete scene");
    assert!(harness.state().editor().document().artboards().is_empty());
    harness.state_mut().editor_mut().undo().unwrap();
    assert_eq!(harness.state().editor().document().artboards().len(), 1);
}

#[test]
fn hide_and_lock_work_from_the_menu_and_the_lines_say_which_way() {
    let mut harness = harness();
    let at = on_card(&harness);
    let card = NodeId::from("card");
    let is = |harness: &Harness<'_, Shell>, hidden: bool| {
        let document = harness.state().editor().document().clone();
        let layer = document
            .get(&NodeId::from("card"))
            .unwrap()
            .layer()
            .unwrap();
        if hidden { layer.hidden } else { layer.locked }
    };

    right_click(&mut harness, at);
    choose(&mut harness, "Lock layer");
    assert!(is(&harness, false));
    assert_eq!(undo_label(&harness).as_deref(), Some("Undo Lock layer"));

    // The card is locked now, so a click passes through it; its selection
    // box still takes the right click, and the line says Unlock.
    right_click(&mut harness, at);
    assert_eq!(selection(&harness), std::slice::from_ref(&card));
    assert!(listed(&harness, "Unlock layer"));
    choose(&mut harness, "Unlock layer");
    assert!(!is(&harness, false));

    right_click(&mut harness, at);
    choose(&mut harness, "Hide layer");
    assert!(is(&harness, true));
    assert_eq!(undo_label(&harness).as_deref(), Some("Undo Hide layer"));
    assert_eq!(
        harness
            .state_mut()
            .commands_mut()
            .label(CommandId::ToggleHidden),
        "Show layer"
    );
    // One undo step shows it again.
    harness.state_mut().editor_mut().undo().unwrap();
    assert!(!is(&harness, true));
}

#[test]
fn rename_starts_the_field_in_the_layers_panel() {
    let mut harness = harness();
    let at = on_card(&harness);
    right_click(&mut harness, at);
    choose(&mut harness, "Rename layer");
    harness.get_by_label("Layer name").type_text(" two");
    harness.run();
    harness.key_press(Key::Enter);
    harness.run();
    let document = harness.state().editor().document().clone();
    assert_eq!(
        document.get(&NodeId::from("card")).unwrap().name(),
        "Card two"
    );
}

#[test]
fn add_action_is_in_the_menu_of_the_animate_tab_only() {
    // Design: no Add action in the menu (and none in the Design tab).
    let mut harness = harness();
    let at = on_card(&harness);
    right_click(&mut harness, at);
    assert!(listed(&harness, "Cut"));
    assert!(harness.query_all_by_label("Add action").next().is_none());

    // Animate: the same list as the tab's Add action. The tab has its own
    // button of that name, far to the right of the menu.
    let mut harness = self::harness();
    harness.key_press(Key::M);
    harness.run();
    assert_eq!(harness.state().inspector_tab(), InspectorTab::Animate);
    // At two seconds everything has come in, so the card can be picked.
    harness.state_mut().editor_mut().set_playhead(2000.0);
    harness.run();
    let at = on_card(&harness);
    right_click(&mut harness, at);
    let line = harness
        .get_all_by_label("Add action")
        .map(|node| node.rect())
        .min_by(|a, b| (a.left() - at.x).abs().total_cmp(&(b.left() - at.x).abs()))
        .expect("Add action is in the menu");
    assert!(
        (line.left() - at.x).abs() < 40.0,
        "the line is in the menu, not the tab: {line:?}"
    );
    harness.hover_at(line.center());
    harness.run_steps(20);
    assert!(
        listed(&harness, "Shrink in"),
        "the list opened beside the line"
    );
    let targeting = |harness: &Harness<'_, Shell>| {
        harness
            .state()
            .editor()
            .document()
            .animations_targeting(&NodeId::from("card"))
            .into_iter()
            .map(|node| node.node_type())
            .collect::<Vec<_>>()
    };
    let before = targeting(&harness);
    choose(&mut harness, "Shrink in");
    let after = targeting(&harness);
    assert_eq!(after.len(), before.len() + 1, "an action was added");
    assert!(after.contains(&NodeType::ShrinkIn));
    assert!(!listed(&harness, "Cut"), "the menu closed");
}

#[test]
fn the_menu_works_on_the_layer_not_on_actions_selected_in_the_animate_tab() {
    let mut harness = harness();
    harness.key_press(Key::M);
    harness.run();
    harness.state_mut().editor_mut().set_playhead(2000.0);
    {
        // The card is selected, and so is one of its actions, as after a
        // click on its bar on the timeline.
        let editor = harness.state_mut().editor_mut();
        editor.selection.select(NodeId::from("card"));
        editor.set_actions([NodeId::from("cardfade")]);
    }
    harness.run();
    assert_eq!(
        harness.state().editor().actions(),
        [NodeId::from("cardfade")]
    );
    let at = on_card(&harness);
    right_click(&mut harness, at);
    assert_eq!(
        harness.state().editor().actions(),
        [NodeId::from("cardfade")],
        "opening the menu changes nothing"
    );
    choose(&mut harness, "Duplicate");
    // The layer was copied, not the action: the scene holds two cards now.
    let document = harness.state().editor().document().clone();
    let cards = document
        .children(&NodeId::from("scene"), moshionly_core::Family::Layer)
        .len();
    assert_eq!(cards, 2);
    assert_eq!(undo_label(&harness).as_deref(), Some("Undo Duplicate"));
}

#[test]
fn the_arrow_keys_move_between_the_lines_and_do_not_nudge_the_layers() {
    let mut harness = harness();
    let card = NodeId::from("card");
    let at = on_card(&harness);
    right_click(&mut harness, at);
    assert!(listed(&harness, "Cut"));
    let placed = frame(&harness, &card);
    let before = undo_label(&harness);

    harness.key_press(Key::ArrowDown);
    harness.run_steps(6);
    harness.key_press_modifiers(Modifiers::SHIFT, Key::ArrowRight);
    harness.run_steps(6);
    assert_eq!(frame(&harness, &card), placed, "the card did not move");
    assert_eq!(undo_label(&harness), before, "nothing was changed");

    // With the menu closed again the keys nudge, as they always did.
    harness.key_press(Key::Escape);
    harness.run_steps(6);
    assert!(!listed(&harness, "Cut"), "the menu closed");
    harness.key_press(Key::ArrowDown);
    harness.run_steps(6);
    let moved = frame(&harness, &card);
    assert_eq!((moved.0, moved.1), (placed.0, placed.1 + 1.0));
    assert_eq!(undo_label(&harness).as_deref(), Some("Undo Nudge"));
}

/// The demo with its scene copied beside it, and the whole canvas in view.
/// Nothing is selected, and the first scene is the current one. Returns
/// the harness and the ids of the two scenes.
fn two_scenes() -> (Harness<'static, Shell>, NodeId, NodeId) {
    let mut harness = harness();
    let at = scene_name(&harness);
    right_click(&mut harness, at);
    choose(&mut harness, "Duplicate scene");
    let scenes = harness.state().editor().document().artboards().to_vec();
    assert_eq!(scenes.len(), 2);
    let (first, second) = (scenes[0].clone(), scenes[1].clone());
    {
        let editor = harness.state_mut().editor_mut();
        editor.selection.clear();
        editor.set_artboard(Some(first.clone()));
    }
    harness.key_press_modifiers(Modifiers::SHIFT, Key::Num1);
    harness.run();
    (harness, first, second)
}

/// A spot of the scene `id` that nothing covers: a hundred pixels in from
/// its corner.
fn empty_spot_in(harness: &Harness<'_, Shell>, id: &NodeId) -> Pos2 {
    let rect = harness.state().editor().artboard_rect(id).unwrap();
    screen(harness, rect.min + vec2(100.0, 100.0))
}

/// What the layers of `scene` are, as ids.
fn layers_of(harness: &Harness<'_, Shell>, scene: &NodeId) -> Vec<NodeId> {
    harness
        .state()
        .editor()
        .document()
        .children(scene, moshionly_core::Family::Layer)
        .to_vec()
}

#[test]
fn select_all_from_the_empty_canvas_takes_the_layers_of_the_scene_under_the_pointer() {
    // Nothing selected, and the other scene is the current one.
    let (mut harness, first, second) = two_scenes();
    let spot = empty_spot_in(&harness, &second);
    right_click(&mut harness, spot);
    choose(&mut harness, "Select all");
    assert_eq!(selection(&harness), layers_of(&harness, &second));
    assert_ne!(selection(&harness), layers_of(&harness, &first));
    assert_eq!(harness.state().editor().artboard(), Some(&second));

    // A layer of the first scene was selected: the right click is about
    // the scene it is in, not about that layer's.
    let (mut harness, first, second) = two_scenes();
    let layer = layers_of(&harness, &first)[0].clone();
    harness.state_mut().editor_mut().selection.select(layer);
    harness.run();
    let spot = empty_spot_in(&harness, &second);
    right_click(&mut harness, spot);
    choose(&mut harness, "Select all");
    assert_eq!(selection(&harness), layers_of(&harness, &second));
}

#[test]
fn a_right_click_inside_a_scene_makes_it_the_current_one() {
    let (mut harness, first, second) = two_scenes();
    assert_eq!(harness.state().editor().artboard(), Some(&first));
    let spot = empty_spot_in(&harness, &second);
    right_click(&mut harness, spot);
    assert_eq!(harness.state().editor().artboard(), Some(&second));
    assert!(listed(&harness, "Select all"));
}

/// Copies the demo's card with the keyboard.
fn copy_the_card(harness: &mut Harness<'_, Shell>) {
    let card = on_card(harness);
    click(harness, card);
    harness.key_press_modifiers(Modifiers::COMMAND, Key::C);
    harness.run();
    harness.state_mut().editor_mut().selection.clear();
    harness.run();
}

/// Whether the middle of the layer `id` is inside the scene it is in.
fn centred_in_its_scene(harness: &Harness<'_, Shell>, id: &NodeId) -> bool {
    let document = harness.state().editor().document().clone();
    let scene = document.get(id).unwrap().parent.clone().unwrap();
    let rect = harness.state().editor().artboard_rect(&scene).unwrap();
    let (x, y, width, height) = frame(harness, id);
    let middle = pos2((x + width / 2.0) as f32, (y + height / 2.0) as f32);
    egui::Rect::from_min_size(Pos2::ZERO, rect.size()).contains(middle)
}

#[test]
fn paste_here_off_every_scene_puts_the_layers_in_the_scene_where_they_are_drawn() {
    let mut harness = harness();
    copy_the_card(&mut harness);
    // Zoomed out, there is grey canvas left of the scene.
    harness.state_mut().camera_mut().set_zoom(0.3);
    harness.run();
    let grey = screen(&harness, pos2(-700.0, 500.0));
    let canvas = harness.state().canvas_rect().unwrap();
    assert!(canvas.contains(grey), "{grey:?} is not on the canvas");
    right_click(&mut harness, grey);
    choose(&mut harness, "Paste here");

    assert_eq!(undo_label(&harness).as_deref(), Some("Undo Paste here"));
    let pasted = selection(&harness);
    assert_eq!(pasted.len(), 1);
    let document = harness.state().editor().document().clone();
    assert_eq!(
        document.get(&pasted[0]).unwrap().parent,
        Some(NodeId::from("scene"))
    );
    assert!(
        centred_in_its_scene(&harness, &pasted[0]),
        "the layer is outside the scene, where nothing is drawn: {:?}",
        frame(&harness, &pasted[0])
    );
    // It is at the scene's left edge, level with the pointer.
    let (x, y, width, height) = frame(&harness, &pasted[0]);
    assert_eq!((x + width / 2.0, y + height / 2.0), (0.0, 500.0));
}

#[test]
fn paste_here_off_every_scene_goes_into_the_nearest_scene() {
    let (mut harness, first, second) = two_scenes();
    copy_the_card(&mut harness);
    // Below the second scene, a long way from the first.
    let rect = harness.state().editor().artboard_rect(&second).unwrap();
    let grey = screen(&harness, pos2(rect.center().x, rect.bottom() + 200.0));
    let canvas = harness.state().canvas_rect().unwrap();
    assert!(canvas.contains(grey), "{grey:?} is not on the canvas");
    assert_eq!(
        harness.state().editor().artboard(),
        Some(&first),
        "the first scene is the current one"
    );
    right_click(&mut harness, grey);
    choose(&mut harness, "Paste here");

    let pasted = selection(&harness);
    assert_eq!(pasted.len(), 1);
    let document = harness.state().editor().document().clone();
    assert_eq!(
        document.get(&pasted[0]).unwrap().parent.as_ref(),
        Some(&second),
        "the scene next to the pointer, not the current one"
    );
    assert!(centred_in_its_scene(&harness, &pasted[0]));
    // At the middle of its bottom edge.
    let (x, y, width, height) = frame(&harness, &pasted[0]);
    assert_eq!(
        (x + width / 2.0, y + height / 2.0),
        (f64::from(rect.width() / 2.0), f64::from(rect.height()))
    );
}

#[test]
fn paste_and_paste_here_say_so_when_nothing_was_copied() {
    for line in ["Paste", "Paste here"] {
        let mut harness = harness();
        let at = on_card(&harness);
        right_click(&mut harness, at);
        let layers = harness.state().editor().document().len();
        let before = undo_label(&harness);
        assert!(
            harness.query_by_label("Copy something first.").is_none(),
            "{line}: said before it was asked"
        );

        choose(&mut harness, line);
        assert!(
            harness.query_by_label("Copy something first.").is_some(),
            "{line} did nothing and said nothing"
        );
        assert_eq!(harness.state().editor().document().len(), layers);
        assert_eq!(undo_label(&harness), before, "{line} changed nothing");
        assert!(!listed(&harness, "Cut"), "the menu closed");
    }
}

#[test]
fn rename_layer_clears_a_layers_search_that_hides_the_row_and_escape_still_deselects() {
    let mut harness = harness();
    // The search hides every layer.
    harness.get_by_label("Search").click();
    harness.run();
    harness.get_by_label("Search").type_text("zzz");
    harness.run();
    let searching =
        |harness: &Harness<'_, Shell>| harness.get_by_label("Search").accesskit_node().value();
    assert_eq!(searching(&harness).as_deref(), Some("zzz"));
    let at = on_card(&harness);
    right_click(&mut harness, at);
    choose(&mut harness, "Rename layer");

    // The field is in the card's row, which the search no longer hides.
    harness.get_by_label("Layer name");
    assert_eq!(searching(&harness).as_deref(), Some(""));

    // Escape ends the rename, and the next one deselects, as with a row
    // that was in sight.
    harness.key_press(Key::Escape);
    harness.run_steps(6);
    assert!(harness.query_by_label("Layer name").is_none());
    assert_eq!(selection(&harness), [NodeId::from("card")]);
    harness.key_press(Key::Escape);
    harness.run_steps(6);
    assert!(selection(&harness).is_empty());
}

/// The Animate tab with the card selected and one of its actions, as after
/// a click on its bar on the timeline.
fn animating_with_an_action_selected() -> Harness<'static, Shell> {
    let mut harness = harness();
    harness.key_press(Key::M);
    harness.run();
    harness.state_mut().editor_mut().set_playhead(2000.0);
    {
        let editor = harness.state_mut().editor_mut();
        editor.selection.select(NodeId::from("card"));
        editor.set_actions([NodeId::from("cardfade")]);
    }
    harness.run();
    harness
}

#[test]
fn closing_the_menu_keeps_the_actions_selected_in_the_animate_tab() {
    let action = [NodeId::from("cardfade")];
    // Escape.
    let mut harness = animating_with_an_action_selected();
    let at = on_card(&harness);
    right_click(&mut harness, at);
    assert!(listed(&harness, "Cut"));
    harness.key_press(Key::Escape);
    harness.run_steps(6);
    assert!(!listed(&harness, "Cut"), "the menu closed");
    assert_eq!(harness.state().editor().actions(), action);
    assert_eq!(selection(&harness), [NodeId::from("card")]);

    // A click elsewhere.
    let mut harness = animating_with_an_action_selected();
    let at = on_card(&harness);
    right_click(&mut harness, at);
    let elsewhere = on_nothing(&harness);
    click(&mut harness, elsewhere);
    assert!(!listed(&harness, "Cut"), "the menu closed");
    assert_eq!(harness.state().editor().actions(), action);
    assert_eq!(selection(&harness), [NodeId::from("card")]);

    // A line that works on layers lets go of them.
    let mut harness = animating_with_an_action_selected();
    let at = on_card(&harness);
    right_click(&mut harness, at);
    choose(&mut harness, "Bring to front");
    assert!(harness.state().editor().actions().is_empty());
}

#[test]
fn the_lines_are_about_the_layer_while_actions_are_still_selected() {
    let mut harness = harness();
    harness.key_press(Key::M);
    harness.run();
    harness.state_mut().editor_mut().set_playhead(2000.0);
    {
        // A layer that is not a group, and its action.
        let editor = harness.state_mut().editor_mut();
        editor.selection.select(NodeId::from("dot"));
        editor.set_actions([NodeId::from("dotin")]);
    }
    harness.run();
    let dot = screen(&harness, pos2(766.0, 666.0));
    right_click(&mut harness, dot);
    assert_eq!(selection(&harness), [NodeId::from("dot")]);
    assert_eq!(
        harness.state().editor().actions(),
        [NodeId::from("dotin")],
        "still selected"
    );
    // Selected actions can be grouped and taken apart; the dot cannot.
    let enabled = |label: &str| !harness.get_by_label(label).accesskit_node().is_disabled();
    assert!(enabled("Group selection"));
    assert!(!enabled("Ungroup"), "the dot is not a group");
}

#[test]
fn copy_and_paste_from_the_menu_take_the_layer_though_actions_are_selected() {
    // With actions selected, Copy from the keyboard takes the actions; a
    // line of the menu is about the layer, so it takes the layer.
    let mut harness = animating_with_an_action_selected();
    let card = NodeId::from("card");
    let inside = layers_of(&harness, &card).len();
    let at = on_card(&harness);
    right_click(&mut harness, at);
    choose(&mut harness, "Copy");
    assert!(harness.state().editor().actions().is_empty());
    right_click(&mut harness, at);
    choose(&mut harness, "Paste");
    // A copy of the card went into the card, as Paste does.
    assert_eq!(undo_label(&harness).as_deref(), Some("Undo Paste"));
    assert_eq!(layers_of(&harness, &card).len(), inside + 1);
}

#[test]
fn paste_here_with_copied_actions_pastes_them_onto_the_selected_layer() {
    let mut harness = harness();
    harness.key_press(Key::M);
    harness.run();
    harness.state_mut().editor_mut().set_playhead(2000.0);
    {
        let editor = harness.state_mut().editor_mut();
        editor.selection.select(NodeId::from("card"));
        editor.set_actions([NodeId::from("cardfade")]);
    }
    harness.run();
    // The action is what was touched last, so Copy takes it.
    harness.key_press_modifiers(Modifiers::COMMAND, Key::C);
    harness.run();
    let before = harness.state().editor().document().len();

    // What is on the clipboard is actions, so Paste here puts them on the
    // selected layer, not at a point.
    harness
        .state_mut()
        .editor_mut()
        .selection
        .select(NodeId::from("dot"));
    harness.run();
    let dot = screen(&harness, pos2(766.0, 666.0));
    right_click(&mut harness, dot);
    assert_eq!(selection(&harness), [NodeId::from("dot")]);
    choose(&mut harness, "Paste here");
    assert_eq!(undo_label(&harness).as_deref(), Some("Undo Paste action"));
    assert_eq!(harness.state().editor().document().len(), before + 1);
}

#[test]
fn the_menu_of_several_scenes_is_about_scenes_and_offers_only_what_works_on_all() {
    let (mut harness, first, second) = two_scenes();
    harness
        .state_mut()
        .editor_mut()
        .selection
        .set([first.clone(), second.clone()]);
    harness.run();
    // Inside the first scene, which is inside the box around both.
    let spot = empty_spot_in(&harness, &first);
    right_click(&mut harness, spot);
    assert!(listed(&harness, "Duplicate scene"), "the scenes' menu");
    assert_eq!(selection(&harness), [first, second], "both are selected");

    let enabled = |harness: &Harness<'_, Shell>, label: &str| {
        !harness.get_by_label(label).accesskit_node().is_disabled()
    };
    // Rename is for one scene, and says so in words about scenes.
    assert!(!listed(&harness, "Rename layer"));
    assert!(!enabled(&harness, "Rename scene"));
    let line = harness.get_by_label("Rename scene").rect().center();
    harness.hover_at(line);
    harness.run_steps(40);
    assert!(
        harness
            .query_by_label("Select one scene to rename.")
            .is_some(),
        "the reason shows"
    );

    // Export takes one scene.
    assert!(!enabled(&harness, "Export this scene…"));
    let line = harness.get_by_label("Export this scene…").rect().center();
    harness.hover_at(line);
    harness.run_steps(40);
    assert!(
        harness
            .query_by_label("Select one scene to export.")
            .is_some(),
        "the reason shows"
    );
    // Duplicate works on all of them.
    assert!(enabled(&harness, "Duplicate scene"));

    // Clicking the greyed line opens nothing.
    harness.get_by_label("Export this scene…").click();
    harness.run_steps(6);
    assert!(!harness.state().is_export_dialog_open());
}

#[test]
fn a_click_on_a_panel_or_the_tool_bar_while_the_menu_is_open_only_closes_the_menu() {
    use moshionly_app::shell::Tool;

    // The card's left edge, so that the menu stays clear of the tool bar.
    let near_the_left = |harness: &Harness<'_, Shell>| screen(harness, pos2(260.0, 650.0));

    // A tool.
    let mut harness = harness();
    let at = near_the_left(&harness);
    right_click(&mut harness, at);
    assert!(listed(&harness, "Cut"));
    let menu = harness.get_by_label("Cut").rect();
    let pen = harness.get_by_label("Pen").rect();
    assert!(menu.right() < pen.left(), "{menu:?} covers the Pen tool");
    click(&mut harness, pen.center());
    assert!(!listed(&harness, "Cut"), "the menu closed");
    assert_eq!(harness.state().editor().tool, Tool::Select, "no new tool");
    assert_eq!(selection(&harness), [NodeId::from("card")]);
    // With the menu gone, the same click works.
    click(&mut harness, pen.center());
    assert_eq!(harness.state().editor().tool, Tool::Pen);

    // A row of the layers panel.
    let mut harness = self::harness();
    let at = near_the_left(&harness);
    right_click(&mut harness, at);
    assert!(listed(&harness, "Cut"));
    let before = undo_label(&harness);
    let row = harness.get_by_label("Launch day").rect();
    assert!(
        row.right() < harness.get_by_label("Cut").rect().left(),
        "the row is beside the menu"
    );
    click(&mut harness, row.center());
    assert!(!listed(&harness, "Cut"), "the menu closed");
    assert_eq!(selection(&harness), [NodeId::from("card")], "not the scene");
    assert_eq!(undo_label(&harness), before);
    // With the menu gone, the row selects its scene.
    click(&mut harness, row.center());
    assert_eq!(selection(&harness), [NodeId::from("scene")]);

    // A right click on a row closes the menu, and opens no other.
    let mut harness = self::harness();
    let at = near_the_left(&harness);
    right_click(&mut harness, at);
    let row = harness.get_by_label("Launch day").rect();
    right_click(&mut harness, row.center());
    assert!(!listed(&harness, "Cut"), "the menu closed");
    assert!(
        !listed(&harness, "Duplicate"),
        "the row's menu did not open"
    );
    assert_eq!(selection(&harness), [NodeId::from("card")]);
}

#[test]
fn the_menu_works_in_the_floating_layout_and_covers_its_panels_too() {
    use moshionly_app::shell::{LayoutStyle, Tool};

    let settings = Settings {
        layout: LayoutStyle::Floating,
        ..Settings::default()
    };
    let open = || {
        let mut harness = harness_in(settings.clone(), vec2(1440.0, 1300.0));
        let at = screen(&harness, pos2(260.0, 650.0));
        right_click(&mut harness, at);
        harness
    };

    // The menu opens there, and its lines work.
    let mut harness = open();
    assert_eq!(selection(&harness), [NodeId::from("card")]);
    for line in LAYER_LINES {
        assert!(listed(&harness, line), "{line} is not in the menu");
    }
    choose(&mut harness, "Group selection");
    assert_eq!(undo_label(&harness).as_deref(), Some("Undo Group"));

    // A click on the tool bar or a panel only closes it.
    let mut harness = open();
    let pen = harness.get_by_label("Pen").rect();
    click(&mut harness, pen.center());
    assert!(!listed(&harness, "Cut"), "the menu closed");
    assert_eq!(harness.state().editor().tool, Tool::Select);

    let mut harness = open();
    let row = harness.get_by_label("Launch day").rect();
    click(&mut harness, row.center());
    assert!(!listed(&harness, "Cut"), "the menu closed");
    assert_eq!(selection(&harness), [NodeId::from("card")]);
}

#[test]
fn a_menu_taller_than_the_window_scrolls_to_its_last_line() {
    let mut harness = harness_in(Settings::default(), vec2(1440.0, 500.0));
    let at = screen(&harness, pos2(400.0, 500.0));
    right_click(&mut harness, at);
    assert!(listed(&harness, "Cut"));
    // The menu is no taller than the window.
    let top = harness.get_by_label("Cut").rect();
    assert!(top.bottom() < 500.0, "{top:?}");
    // The last line is further down than the window shows: scroll to it.
    assert!(harness.get_by_label("Rename layer").rect().top() > 500.0);
    harness.hover_at(top.center());
    for _ in 0..4 {
        harness.event(egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: vec2(0.0, -400.0),
            modifiers: Modifiers::NONE,
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Wheel,
        });
        harness.run_steps(3);
    }
    let last = harness.get_by_label("Rename layer").rect();
    assert!(last.bottom() <= 500.0, "still out of sight: {last:?}");
    choose(&mut harness, "Rename layer");
    harness.get_by_label("Layer name");
}

#[test]
fn a_shortcut_while_the_menu_is_open_works_on_the_selection_and_closes_it() {
    let mut harness = harness();
    let at = on_card(&harness);
    right_click(&mut harness, at);
    assert!(listed(&harness, "Cut"));
    harness.key_press_modifiers(Modifiers::COMMAND, Key::D);
    harness.run_steps(6);
    assert!(!listed(&harness, "Cut"), "the menu closed");
    assert_eq!(undo_label(&harness).as_deref(), Some("Undo Duplicate"));
    let cards = layers_of(&harness, &NodeId::from("scene")).len();
    assert_eq!(cards, 2);
}

#[test]
fn paste_here_from_the_actions_panel_pastes_in_the_middle_of_the_view() {
    let mut harness = harness();
    copy_the_card(&mut harness);
    let layers = harness.state().editor().document().len();
    harness.key_press_modifiers(Modifiers::COMMAND, Key::P);
    harness.run();
    assert!(harness.state_mut().actions_mut().is_open());
    harness.event(egui::Event::Text("Paste here".to_owned()));
    harness.run_steps(4);
    harness.key_press(Key::Enter);
    harness.run_steps(6);
    assert!(harness.state().editor().document().len() > layers);
    assert_eq!(undo_label(&harness).as_deref(), Some("Undo Paste here"));
}
