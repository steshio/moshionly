//! Going into a copy of a component and changing a layer of its main in
//! that copy only, the way a person would: a double click on the copy, the
//! Design panel, the dots that mark what differs, and the resets.
//!
//! The demo's card is made a component and a copy of it is placed beside
//! it. The copy's accent bar is at (940, 345) on the canvas, its title is
//! about (1000, 450), and the dot is off the artboard.

use egui::{Key, Modifiers, Pos2, pos2, vec2};
use egui_kittest::{Harness, kittest::Queryable as _};
use moshionly_agent::SessionHandle;
use moshionly_app::{settings::Settings, shell::Shell, theme};
use moshionly_core::model::NodeData;
use moshionly_core::{Edit, NodeId, NodeType, SceneNode};
use moshionly_render::{AssetLoader, FontLibrary, Renderer};
use serde_json::{Value, json};

/// The demo project that comes with the engine.
const DEMO: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../moshionly-core/examples/demo.moshi"
);

/// Where the copy's accent bar and title are on the canvas.
const BAR: (f32, f32) = (950.0, 345.0);
const TITLE: (f32, f32) = (1000.0, 450.0);

/// The editor on the demo project, in a 1440 by 900 window.
fn harness() -> Harness<'static, Shell> {
    let session = SessionHandle::open(DEMO).expect("the demo opens");
    let renderer = Renderer::new(FontLibrary::bundled(), AssetLoader::default());
    let shell = Shell::headless(Settings::default(), session, renderer);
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

fn screen(harness: &Harness<'_, Shell>, world: (f32, f32)) -> Pos2 {
    let shell = harness.state();
    let canvas = shell.canvas_rect().expect("the canvas has been drawn");
    shell
        .camera()
        .world_to_screen(canvas, pos2(world.0, world.1))
}

fn click(harness: &mut Harness<'_, Shell>, at: Pos2) {
    harness.hover_at(at);
    harness.drag_at(at);
    harness.drop_at(at);
    harness.run();
}

fn double_click(harness: &mut Harness<'_, Shell>, at: Pos2) {
    // A pause after any earlier click, so this is not a triple click.
    for _ in 0..30 {
        harness.step();
    }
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

fn press_button(harness: &mut Harness<'_, Shell>, label: &str) {
    harness.get_by_label(label).click();
    harness.run();
}

fn selection(harness: &Harness<'_, Shell>) -> Vec<NodeId> {
    harness.state().editor().selection.ids().to_vec()
}

fn inside(harness: &Harness<'_, Shell>) -> Option<NodeId> {
    harness.state().editor().selection.inside().cloned()
}

fn id(text: &str) -> NodeId {
    NodeId::from(text)
}

/// The demo's card made a component with a copy of it placed beside it.
/// Returns the copy, which is selected.
fn card_and_a_copy(harness: &mut Harness<'_, Shell>) -> NodeId {
    let card = screen(harness, (400.0, 650.0));
    click(harness, card);
    harness.key_press_modifiers(Modifiers::COMMAND | Modifiers::ALT, Key::K);
    harness.run();
    press_button(harness, "Insert instance");
    let added = selection(harness);
    assert_eq!(added.len(), 1, "the new copy is selected");
    added[0].clone()
}

/// Goes into the copy with a double click at `at`, which selects the layer
/// of the main that is there.
fn go_into(harness: &mut Harness<'_, Shell>, copy: &NodeId, at: (f32, f32)) {
    let point = screen(harness, at);
    click(harness, point);
    assert_eq!(selection(harness), std::slice::from_ref(copy));
    double_click(harness, point);
}

/// What the copy overrides, as the file writes it.
fn overrides_of(harness: &Harness<'_, Shell>, copy: &NodeId) -> Value {
    let document = harness.state().editor().document().clone();
    let held = document.get(copy).unwrap().data.overrides().unwrap();
    serde_json::to_value(held).unwrap()
}

/// What the canvas draws for `layer` on the demo's artboard now.
fn drawn(harness: &mut Harness<'_, Shell>, layer: &NodeId) -> SceneNode {
    let scene = harness
        .state_mut()
        .editor_mut()
        .scene(&id("scene"))
        .expect("the artboard is drawn");
    scene.find(layer).expect("the layer is drawn").clone()
}

/// The words in everything drawn under `layer`.
fn words(node: &SceneNode) -> Vec<String> {
    let mut found = Vec::new();
    let mut stack = vec![node];
    while let Some(node) = stack.pop() {
        if let moshionly_core::scene::Content::Text(text) = &node.content {
            found.push(text.text.clone());
        }
        stack.extend(node.children());
    }
    found.sort();
    found
}

fn title_words(harness: &Harness<'_, Shell>, layer: &str) -> String {
    match &harness
        .state()
        .editor()
        .document()
        .get(&id(layer))
        .unwrap()
        .data
    {
        NodeData::Text(text) => text.content.clone(),
        _ => panic!("{layer} is not text"),
    }
}

/// Types `text` after what the text field of the layer holds, and leaves
/// the field (a press on the panel's title, which selects nothing).
fn type_words(harness: &mut Harness<'_, Shell>, text: &str) {
    harness.get_by_role(egui::Role::MultilineTextInput).focus();
    harness.run();
    harness
        .get_by_role(egui::Role::MultilineTextInput)
        .type_text(text);
    harness.run();
    // Another widget takes the focus: the field is let go of.
    harness.get_by_label("Visible").focus();
    harness.run();
}

#[test]
fn a_double_click_goes_into_a_copy_and_escape_comes_out() {
    let mut harness = harness();
    let copy = card_and_a_copy(&mut harness);
    go_into(&mut harness, &copy, BAR);
    assert_eq!(selection(&harness), [id("accent")]);
    assert_eq!(inside(&harness), Some(copy.clone()));
    assert!(
        harness.query_by_label_contains("In a copy of").is_some(),
        "the panel says where it is"
    );
    // The outline is where this copy draws the bar, not where the main does.
    let bar = harness
        .state_mut()
        .editor_mut()
        .box_of(&id("accent"))
        .unwrap();
    assert!((bar.center.x - (880.0 + 300.0)).abs() < 1.0, "{bar:?}");

    // Escape goes out to the copy, and again to nothing.
    harness.key_press(Key::Escape);
    harness.run();
    assert_eq!(selection(&harness), std::slice::from_ref(&copy));
    assert_eq!(inside(&harness), None);
    harness.key_press(Key::Escape);
    harness.run();
    assert!(selection(&harness).is_empty());

    // A double click on the card's own white (no layer of the main is
    // there) does not go in.
    let white = screen(&harness, (1000.0, 600.0));
    click(&mut harness, white);
    double_click(&mut harness, white);
    assert_eq!(selection(&harness), std::slice::from_ref(&copy));
    assert_eq!(inside(&harness), None);
}

#[test]
fn typing_new_words_inside_a_copy_changes_that_copy_only() {
    let mut harness = harness();
    let copy = card_and_a_copy(&mut harness);
    go_into(&mut harness, &copy, TITLE);
    assert_eq!(selection(&harness), [id("title")]);
    assert_eq!(overrides_of(&harness, &copy), json!({}));
    assert!(harness.query_by_label("Reset text").is_none(), "no dot yet");

    type_words(&mut harness, " sold out");
    assert_eq!(
        overrides_of(&harness, &copy),
        json!({ "title": { "content": "Launch day sold out" } })
    );
    // The main keeps its words and the copy shows the new ones.
    assert_eq!(title_words(&harness, "title"), "Launch day");
    assert!(words(&drawn(&mut harness, &copy)).contains(&"Launch day sold out".to_owned()));
    // The dot says so.
    assert!(harness.query_by_label("Reset text").is_some());
    // One undo takes the words back.
    harness.state_mut().editor_mut().undo().unwrap();
    harness.run();
    assert_eq!(overrides_of(&harness, &copy), json!({}));
}

#[test]
fn a_number_key_inside_a_copy_sets_the_opacity_of_that_copy_only() {
    let mut harness = harness();
    let copy = card_and_a_copy(&mut harness);
    go_into(&mut harness, &copy, TITLE);
    assert_eq!(selection(&harness), [id("title")]);
    harness.key_press(Key::Num5);
    harness.run();
    assert_eq!(
        overrides_of(&harness, &copy),
        json!({ "title": { "opacity": 50.0 } })
    );
    // The main keeps its own opacity.
    let document = harness.state().editor().document().clone();
    assert_eq!(
        document.get(&id("title")).unwrap().layer().unwrap().opacity,
        100.0
    );
    assert!(harness.query_by_label("Reset opacity").is_some());
}

#[test]
fn a_dot_beside_a_changed_property_resets_it_and_only_it() {
    let mut harness = harness();
    let copy = card_and_a_copy(&mut harness);
    go_into(&mut harness, &copy, TITLE);
    type_words(&mut harness, " sold out");
    // Hide it with the switch.
    harness.get_by_label("Visible").click();
    harness.run();
    assert_eq!(
        overrides_of(&harness, &copy),
        json!({ "title": { "content": "Launch day sold out", "hidden": true } })
    );
    assert!(harness.query_by_label("Reset visibility").is_some());

    press_button(&mut harness, "Reset visibility");
    assert_eq!(
        overrides_of(&harness, &copy),
        json!({ "title": { "content": "Launch day sold out" } })
    );
    assert!(harness.query_by_label("Reset visibility").is_none());
    assert!(harness.query_by_label("Reset text").is_some());
    assert_eq!(
        harness.state().editor().undo_label().as_deref(),
        Some("Undo Reset visibility")
    );
}

#[test]
fn a_whole_layer_and_a_whole_copy_are_reset_with_their_buttons() {
    let mut harness = harness();
    let copy = card_and_a_copy(&mut harness);
    // Two layers changed in the copy.
    go_into(&mut harness, &copy, TITLE);
    type_words(&mut harness, " sold out");
    let bar = screen(&harness, BAR);
    click(&mut harness, bar);
    assert_eq!(selection(&harness), [id("accent")]);
    assert_eq!(inside(&harness), Some(copy.clone()));
    harness.get_by_label("Visible").click();
    harness.run();
    assert_eq!(
        overrides_of(&harness, &copy),
        json!({ "title": { "content": "Launch day sold out" }, "accent": { "hidden": true } })
    );

    // "Reset changes" in the panel takes off the selected layer's.
    press_button(&mut harness, "Reset changes");
    assert_eq!(
        overrides_of(&harness, &copy),
        json!({ "title": { "content": "Launch day sold out" } })
    );

    // Out at the copy, the Component section resets the rest.
    harness.key_press(Key::Escape);
    harness.run();
    assert_eq!(selection(&harness), std::slice::from_ref(&copy));
    press_button(&mut harness, "Reset all changes");
    assert_eq!(overrides_of(&harness, &copy), json!({}));
    assert_eq!(
        harness.state().editor().undo_label().as_deref(),
        Some("Undo Reset all changes")
    );
}

#[test]
fn a_layer_the_copy_hides_is_reached_again_from_the_list_under_the_copy() {
    let mut harness = harness();
    let copy = card_and_a_copy(&mut harness);
    // The copy says new words, and hides the accent bar, which the canvas
    // cannot pick any more.
    go_into(&mut harness, &copy, TITLE);
    type_words(&mut harness, " sold out");
    let bar = screen(&harness, BAR);
    click(&mut harness, bar);
    harness.get_by_label("Visible").click();
    harness.run();
    assert_eq!(
        overrides_of(&harness, &copy),
        json!({ "title": { "content": "Launch day sold out" }, "accent": { "hidden": true } })
    );
    // Out of the copy and away from it, then back to the copy alone.
    harness.key_press(Key::Escape);
    harness.run();
    harness.key_press(Key::Escape);
    harness.run();
    let title = screen(&harness, TITLE);
    click(&mut harness, title);
    assert_eq!(selection(&harness), std::slice::from_ref(&copy));
    assert_eq!(inside(&harness), None);

    // The panel lists the layers this copy changes, by their names.
    harness.get_by_label_contains("Reset changes to Title");
    harness.get_by_label_contains("Reset changes to Accent");
    // Picking the hidden bar goes into the copy with it selected, and its
    // switch is the way back.
    harness
        .get_by_role_and_label(egui::accesskit::Role::Button, "Accent")
        .click();
    harness.run();
    assert_eq!(selection(&harness), [id("accent")]);
    assert_eq!(inside(&harness), Some(copy.clone()));
    harness.get_by_label("Visible").click();
    harness.run();
    assert_eq!(
        overrides_of(&harness, &copy),
        json!({ "title": { "content": "Launch day sold out" } }),
        "shown again, so the copy follows the main there"
    );
}

#[test]
fn a_layer_the_copy_changes_is_reset_from_the_list_without_going_into_the_copy() {
    let mut harness = harness();
    let copy = card_and_a_copy(&mut harness);
    go_into(&mut harness, &copy, TITLE);
    type_words(&mut harness, " sold out");
    let bar = screen(&harness, BAR);
    click(&mut harness, bar);
    harness.get_by_label("Visible").click();
    harness.run();
    harness.key_press(Key::Escape);
    harness.run();
    assert_eq!(selection(&harness), std::slice::from_ref(&copy));

    press_button(&mut harness, "Reset changes to Accent");
    assert_eq!(
        overrides_of(&harness, &copy),
        json!({ "title": { "content": "Launch day sold out" } })
    );
    // Still at the copy, not inside it, and one undo step brings it back.
    assert_eq!(selection(&harness), std::slice::from_ref(&copy));
    assert_eq!(inside(&harness), None);
    assert!(harness.query_by_label("Reset changes to Accent").is_none());
    harness.state_mut().editor_mut().undo().unwrap();
    harness.run();
    assert_eq!(
        overrides_of(&harness, &copy),
        json!({ "title": { "content": "Launch day sold out" }, "accent": { "hidden": true } })
    );
}

#[test]
fn the_main_updates_every_copy_except_what_a_copy_changed() {
    let mut harness = harness();
    let copy = card_and_a_copy(&mut harness);
    harness
        .state_mut()
        .editor_mut()
        .selection
        .select(id("card"));
    harness.run();
    press_button(&mut harness, "Insert instance");
    let other = selection(&harness)[0].clone();
    assert_ne!(other, copy);
    go_into(&mut harness, &copy, TITLE);
    type_words(&mut harness, " sold out");

    // The main's title is changed in the main, which every copy follows,
    // except that this one keeps its own words.
    harness
        .state_mut()
        .editor_mut()
        .selection
        .select(id("title"));
    harness
        .state_mut()
        .editor_mut()
        .apply(
            "Change title",
            &[
                Edit::set("title", "content", "Opening night"),
                Edit::set("title", "fill", "#00C853"),
            ],
        )
        .unwrap();
    harness.run();
    let ours = drawn(&mut harness, &copy);
    let theirs = drawn(&mut harness, &other);
    assert_eq!(words(&ours), ["$12,480 raised", "Launch day sold out"]);
    assert_eq!(words(&theirs), ["$12,480 raised", "Opening night"]);
    // The colour the copy did not change follows the main.
    let colour = |node: &SceneNode| {
        let mut stack = vec![node];
        while let Some(node) = stack.pop() {
            if let moshionly_core::scene::Content::Text(text) = &node.content
                && text.text != "$12,480 raised"
            {
                return format!("{:?}", text.fill);
            }
            stack.extend(node.children());
        }
        panic!("no title drawn");
    };
    assert_eq!(colour(&ours), colour(&theirs));
}

#[test]
fn nothing_inside_a_copy_moves_resizes_deletes_or_groups_the_main() {
    let mut harness = harness();
    let copy = card_and_a_copy(&mut harness);
    go_into(&mut harness, &copy, BAR);
    let before = harness.state().editor().document().clone();

    // Dragging the layer does not move the main's.
    let from = screen(&harness, BAR);
    let to = screen(&harness, (BAR.0 + 80.0, BAR.1 + 60.0));
    harness.hover_at(from);
    harness.drag_at(from);
    harness.step();
    harness.hover_at(to);
    harness.step();
    harness.drop_at(to);
    harness.run();
    // The arrow keys, Delete and ⌘G do nothing either.
    for (modifiers, key) in [
        (Modifiers::NONE, Key::ArrowRight),
        (Modifiers::NONE, Key::Backspace),
        (Modifiers::COMMAND, Key::G),
        (Modifiers::COMMAND, Key::D),
    ] {
        harness.key_press_modifiers(modifiers, key);
        harness.run();
    }
    assert_eq!(
        harness.state().editor().document(),
        &before,
        "the file is as it was"
    );
    assert_eq!(inside(&harness), Some(copy));
}

#[test]
fn go_to_main_from_inside_a_copy_selects_the_same_layer_in_the_main() {
    let mut harness = harness();
    let copy = card_and_a_copy(&mut harness);
    go_into(&mut harness, &copy, BAR);
    press_button(&mut harness, "Go to main");
    assert_eq!(selection(&harness), [id("accent")]);
    assert_eq!(inside(&harness), None);
    assert!(
        harness.query_by_label_contains("In a copy of").is_none(),
        "the panel is the main's"
    );
}

#[test]
fn a_copy_pasted_duplicated_or_detached_takes_its_changes_along() {
    let mut harness = harness();
    let copy = card_and_a_copy(&mut harness);
    go_into(&mut harness, &copy, TITLE);
    type_words(&mut harness, " sold out");
    harness.key_press(Key::Escape);
    harness.run();
    assert_eq!(selection(&harness), std::slice::from_ref(&copy));

    // ⌘D: a second copy that says the same.
    harness.key_press_modifiers(Modifiers::COMMAND, Key::D);
    harness.run();
    let duplicate = selection(&harness)[0].clone();
    assert_ne!(duplicate, copy);
    assert_eq!(
        overrides_of(&harness, &duplicate),
        json!({ "title": { "content": "Launch day sold out" } })
    );

    // ⌘C, ⌘V: and a third.
    harness
        .state_mut()
        .editor_mut()
        .selection
        .select(copy.clone());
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
        .expect("the copy went on the clipboard");
    harness.run();
    harness.event(egui::Event::Paste(copied));
    harness.run();
    let pasted = selection(&harness)[0].clone();
    assert!(![&copy, &duplicate].contains(&&pasted));
    assert_eq!(
        overrides_of(&harness, &pasted),
        json!({ "title": { "content": "Launch day sold out" } })
    );

    // Detaching builds the changes in: a plain frame that says "Launch day sold out".
    harness.key_press_modifiers(Modifiers::COMMAND | Modifiers::ALT, Key::B);
    harness.run();
    let detached = selection(&harness)[0].clone();
    let document = harness.state().editor().document().clone();
    assert_eq!(
        document.get(&detached).map(|node| node.node_type()),
        Some(NodeType::Frame)
    );
    let said: Vec<String> = document
        .walk(&detached, moshionly_core::Family::Layer)
        .filter_map(|(_, node)| match &node.data {
            NodeData::Text(text) => Some(text.content.clone()),
            _ => None,
        })
        .collect();
    assert!(said.contains(&"Launch day sold out".to_owned()), "{said:?}");
    // The main and the other copies are as they were.
    assert_eq!(title_words(&harness, "title"), "Launch day");
    assert_eq!(
        overrides_of(&harness, &copy),
        json!({ "title": { "content": "Launch day sold out" } })
    );
}

#[test]
fn the_animate_tab_inside_a_copy_says_the_actions_are_the_mains() {
    let mut harness = harness();
    let copy = card_and_a_copy(&mut harness);
    go_into(&mut harness, &copy, BAR);
    press_button(&mut harness, "Animate");
    assert!(
        harness
            .query_by_label_contains("Actions belong to the main component")
            .is_some()
    );
    press_button(&mut harness, "Go to main");
    assert_eq!(inside(&harness), None);
}

#[test]
fn taking_the_fill_off_inside_a_copy_is_a_change_of_that_copy_with_its_own_reset() {
    let mut harness = harness();
    let copy = card_and_a_copy(&mut harness);
    go_into(&mut harness, &copy, BAR);
    assert_eq!(selection(&harness), [id("accent")]);
    assert!(harness.query_by_label("Reset fill").is_none());

    press_button(&mut harness, "Remove fill");
    let changed = overrides_of(&harness, &copy);
    assert!(
        changed["accent"].get("fill").is_some(),
        "the copy says what its fill is now: {changed}"
    );
    // The main's bar still has its gradient.
    let document = harness.state().editor().document().clone();
    assert!(document.get(&id("accent")).unwrap().data.fill().is_some());
    // The copy draws it with no fill, and the panel marks the change in
    // the Fill header.
    assert!(harness.query_by_label("Reset fill").is_some());

    press_button(&mut harness, "Reset fill");
    assert_eq!(overrides_of(&harness, &copy), json!({}));
    assert!(harness.query_by_label("Reset fill").is_none());
}

#[test]
fn deleting_a_layer_of_the_main_that_a_copy_changed_says_so_and_undo_brings_the_change_back() {
    let mut harness = harness();
    let copy = card_and_a_copy(&mut harness);
    go_into(&mut harness, &copy, BAR);
    harness.get_by_label("Visible").click();
    harness.run();
    assert_eq!(
        overrides_of(&harness, &copy),
        json!({ "accent": { "hidden": true } })
    );

    // In the main, the same layer is selected: delete it.
    press_button(&mut harness, "Go to main");
    assert_eq!(selection(&harness), [id("accent")]);
    harness.key_press(Key::Backspace);
    harness.run();
    assert!(
        harness
            .query_by_label("1 copy had changed what was deleted. Its changes are gone.")
            .is_some()
    );
    assert_eq!(overrides_of(&harness, &copy), json!({}));
    assert!(
        harness
            .state()
            .editor()
            .document()
            .get(&id("accent"))
            .is_none()
    );

    // One undo brings back the layer and what the copy had done to it.
    harness.state_mut().editor_mut().undo().unwrap();
    assert_eq!(
        overrides_of(&harness, &copy),
        json!({ "accent": { "hidden": true } })
    );
}
