//! The keys that match Figma's, used the way a person uses them on the demo
//! project: hide, lock, rename and frame the selected layer, set its opacity
//! with the number keys, hide the interface and open the list of shortcuts.
//! The table of keys itself is checked in `commands/mod.rs`, and ⌘ turning
//! snapping off while dragging in `editor/drag.rs`; this is that the keys
//! do what they say.

use egui::{Key, Modifiers, vec2};
use egui_kittest::{
    Harness,
    kittest::{NodeT as _, Queryable as _},
};
use moshionly_agent::SessionHandle;
use moshionly_app::{
    commands::CommandId,
    settings::Settings,
    shell::{Shell, Tool},
    theme,
};
use moshionly_core::{NodeId, NodeType};
use moshionly_render::{AssetLoader, FontLibrary, Renderer};

/// The demo project that comes with the engine.
const DEMO: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../moshionly-core/examples/demo.moshi"
);

const COMMAND_SHIFT: Modifiers = Modifiers::COMMAND.plus(Modifiers::SHIFT);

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

fn id(text: &str) -> NodeId {
    NodeId::from(text)
}

/// Selects the demo's card, a group of layers on the scene.
fn select_the_card(harness: &mut Harness<'_, Shell>) {
    harness.state_mut().editor_mut().selection.set([id("card")]);
    harness.run();
}

fn undo_label(harness: &Harness<'_, Shell>) -> Option<String> {
    harness.state().editor().undo_label()
}

#[test]
fn shift_command_h_hides_the_layer_and_shows_it_again() {
    let mut harness = harness();
    select_the_card(&mut harness);
    let hidden = |harness: &Harness<'_, Shell>| {
        let document = harness.state().editor().document().clone();
        document.get(&id("card")).unwrap().layer().unwrap().hidden
    };
    assert!(!hidden(&harness));
    harness.key_press_modifiers(COMMAND_SHIFT, Key::H);
    harness.run();
    assert!(hidden(&harness));
    assert_eq!(undo_label(&harness).as_deref(), Some("Undo Hide layer"));
    harness.key_press_modifiers(COMMAND_SHIFT, Key::H);
    harness.run();
    assert!(!hidden(&harness));
    assert_eq!(undo_label(&harness).as_deref(), Some("Undo Show layer"));
}

#[test]
fn shift_command_l_locks_the_layer_and_unlocks_it_again() {
    let mut harness = harness();
    select_the_card(&mut harness);
    let locked = |harness: &Harness<'_, Shell>| {
        let document = harness.state().editor().document().clone();
        document.get(&id("card")).unwrap().layer().unwrap().locked
    };
    harness.key_press_modifiers(COMMAND_SHIFT, Key::L);
    harness.run();
    assert!(locked(&harness));
    assert_eq!(undo_label(&harness).as_deref(), Some("Undo Lock layer"));
    harness.key_press_modifiers(COMMAND_SHIFT, Key::L);
    harness.run();
    assert!(!locked(&harness));
    // Plain L is the Line tool, which Shift and Command with it never picks.
    assert_eq!(harness.state().tool(), moshionly_app::shell::Tool::Select);
}

#[test]
fn command_r_starts_renaming_the_layer_in_the_layers_panel() {
    let mut harness = harness();
    select_the_card(&mut harness);
    harness.key_press_modifiers(Modifiers::COMMAND, Key::R);
    harness.run();
    harness.get_by_label("Layer name").type_text(" two");
    harness.run();
    harness.key_press(Key::Enter);
    harness.run();
    let document = harness.state().editor().document().clone();
    assert_eq!(document.get(&id("card")).unwrap().name(), "Card two");
}

#[test]
fn the_layer_keys_do_nothing_with_nothing_selected() {
    let mut harness = harness();
    harness.state_mut().editor_mut().selection.clear();
    harness.run();
    let before = undo_label(&harness);
    for (modifiers, key) in [
        (COMMAND_SHIFT, Key::H),
        (COMMAND_SHIFT, Key::L),
        (Modifiers::COMMAND, Key::R),
        (Modifiers::COMMAND | Modifiers::ALT, Key::G),
    ] {
        harness.key_press_modifiers(modifiers, key);
        harness.run();
    }
    assert_eq!(undo_label(&harness), before);
    assert!(harness.query_by_label("Layer name").is_none());
}

#[test]
fn option_command_g_puts_the_selection_in_a_frame() {
    let mut harness = harness();
    select_the_card(&mut harness);
    harness.key_press_modifiers(Modifiers::COMMAND | Modifiers::ALT, Key::G);
    harness.run();
    assert_eq!(
        undo_label(&harness).as_deref(),
        Some("Undo Frame selection")
    );
    let document = harness.state().editor().document().clone();
    let holder = document.get(&id("card")).unwrap().parent.clone().unwrap();
    assert_eq!(
        document.get(&holder).unwrap().node_type(),
        NodeType::Frame,
        "the card is in a frame now"
    );
    assert_eq!(
        harness.state().editor().selection.ids(),
        std::slice::from_ref(&holder),
        "the frame is what is selected"
    );
    // Group is still ⌘G: it makes a group, not a frame.
    harness.key_press_modifiers(Modifiers::COMMAND, Key::G);
    harness.run();
    let document = harness.state().editor().document().clone();
    let group = harness
        .state()
        .editor()
        .selection
        .single()
        .cloned()
        .unwrap();
    assert_eq!(document.get(&group).unwrap().node_type(), NodeType::Group);
}

/// The opacity of the demo's card, in percent.
fn card_opacity(harness: &Harness<'_, Shell>) -> f64 {
    let document = harness.state().editor().document().clone();
    document.get(&id("card")).unwrap().layer().unwrap().opacity
}

/// Lets longer than the time between two digits of one percentage go by.
fn wait_a_moment(harness: &mut Harness<'_, Shell>) {
    for _ in 0..45 {
        harness.step();
    }
}

#[test]
fn the_number_keys_set_the_opacity_in_tens_and_zero_is_everything() {
    let mut harness = harness();
    select_the_card(&mut harness);
    harness.key_press(Key::Num5);
    harness.run();
    assert_eq!(card_opacity(&harness), 50.0);
    assert_eq!(undo_label(&harness).as_deref(), Some("Undo Change opacity"));
    wait_a_moment(&mut harness);
    harness.key_press(Key::Num1);
    harness.run();
    assert_eq!(card_opacity(&harness), 10.0);
    wait_a_moment(&mut harness);
    harness.key_press(Key::Num0);
    harness.run();
    assert_eq!(card_opacity(&harness), 100.0);
}

#[test]
fn two_quick_presses_make_the_two_digits_and_each_press_is_an_undo_step() {
    let mut harness = harness();
    select_the_card(&mut harness);
    let before = card_opacity(&harness);
    harness.key_press(Key::Num1);
    harness.run();
    harness.key_press(Key::Num5);
    harness.run();
    assert_eq!(card_opacity(&harness), 15.0);
    // A third key right after starts a new percentage.
    harness.key_press(Key::Num2);
    harness.run();
    assert_eq!(card_opacity(&harness), 20.0);
    // 0 then 5 is 5%.
    wait_a_moment(&mut harness);
    harness.key_press(Key::Num0);
    harness.run();
    harness.key_press(Key::Num5);
    harness.run();
    assert_eq!(card_opacity(&harness), 5.0);
    // Each press was a step of its own: undo walks back through them.
    for expected in [100.0, 20.0, 15.0, 10.0] {
        harness.state_mut().editor_mut().undo().unwrap();
        harness.run();
        assert_eq!(card_opacity(&harness), expected);
    }
    harness.state_mut().editor_mut().undo().unwrap();
    harness.run();
    assert_eq!(card_opacity(&harness), before);
}

#[test]
fn the_number_keys_leave_the_opacity_alone_while_typing_and_with_nothing_selected() {
    let mut harness = harness();
    harness.state_mut().editor_mut().selection.clear();
    harness.run();
    let before = undo_label(&harness);
    harness.key_press(Key::Num5);
    harness.run();
    assert_eq!(
        undo_label(&harness),
        before,
        "nothing selected, nothing set"
    );

    // While the name of the layer is typed, a digit is a digit.
    select_the_card(&mut harness);
    let opacity = card_opacity(&harness);
    harness.key_press_modifiers(Modifiers::COMMAND, Key::R);
    harness.run();
    harness.get_by_label("Layer name").focus();
    harness.run();
    for pressed in [true, false] {
        harness.event(egui::Event::Key {
            key: Key::Num5,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: Modifiers::NONE,
        });
        if pressed {
            harness.event(egui::Event::Text("5".to_owned()));
        }
        harness.run();
    }
    assert_eq!(card_opacity(&harness), opacity);
}

#[test]
fn the_number_keys_in_the_animate_tab_set_the_opacity_at_rest() {
    let mut harness = harness();
    select_the_card(&mut harness);
    harness.state_mut().inspector_mut().tab = moshionly_app::shell::InspectorTab::Animate;
    harness.run();
    harness.key_press(Key::Num3);
    harness.run();
    assert_eq!(card_opacity(&harness), 30.0);
}

/// Whether anything of the panels, the timeline or the tool bar is drawn.
fn interface_shown(harness: &Harness<'_, Shell>) -> bool {
    // The timeline's loop button, the tool bar's Actions tile.
    let timeline = harness.query_by_label("Loop playback").is_some();
    let tool_bar = harness.query_by_label("Actions").is_some();
    assert_eq!(
        timeline, tool_bar,
        "the timeline and the tool bar go together"
    );
    timeline
}

#[test]
fn command_backslash_hides_the_panels_and_the_tool_bar_together_and_brings_them_back() {
    let mut harness = harness();
    assert!(interface_shown(&harness));
    let panels = harness.state().canvas_rect().unwrap();
    let zoom = harness.state().camera().zoom;
    harness.key_press_modifiers(Modifiers::COMMAND, Key::Backslash);
    harness.run();
    assert!(harness.state().is_interface_hidden());
    assert!(!interface_shown(&harness));
    // The canvas has the window under the top bar, and keeps its zoom.
    let hidden = harness.state().canvas_rect().unwrap();
    assert!(hidden.width() > panels.width() && hidden.height() > panels.height());
    assert_eq!(hidden.right(), 1440.0);
    assert_eq!(hidden.bottom(), 900.0);
    assert_eq!(harness.state().camera().zoom, zoom);
    // Its name says what it does now.
    assert_eq!(
        harness
            .state_mut()
            .commands_mut()
            .label(moshionly_app::commands::CommandId::ToggleInterface),
        "Show interface"
    );

    harness.key_press_modifiers(Modifiers::COMMAND, Key::Backslash);
    harness.run();
    assert!(!harness.state().is_interface_hidden());
    assert!(interface_shown(&harness));
    assert_eq!(harness.state().canvas_rect().unwrap(), panels);
}

#[test]
fn with_the_interface_hidden_the_keys_and_the_canvas_still_work() {
    let mut harness = harness();
    harness.key_press_modifiers(Modifiers::COMMAND, Key::Backslash);
    harness.run();
    // A tool key picks the tool, a click selects, and the number keys set
    // the opacity of what is selected.
    harness.key_press(Key::R);
    harness.run();
    assert_eq!(
        harness.state().tool(),
        moshionly_app::shell::Tool::Rectangle
    );
    harness.key_press(Key::V);
    harness.run();
    select_the_card(&mut harness);
    harness.key_press(Key::Num4);
    harness.run();
    assert_eq!(card_opacity(&harness), 40.0);
    // The Actions panel opens with ⌘P, finds the command by its name, which
    // says what it does now, and choosing it brings the interface back.
    harness.key_press_modifiers(Modifiers::COMMAND, Key::P);
    harness.run();
    assert!(harness.state_mut().actions_mut().is_open());
    harness
        .get_by_label("Search actions…")
        .type_text("interface");
    harness.run();
    harness.get_by_label("Show interface").click();
    harness.run();
    assert!(!harness.state().is_interface_hidden());
    assert!(interface_shown(&harness));
}

#[test]
fn with_the_interface_hidden_delete_takes_the_layer_not_the_hidden_actions() {
    let mut harness = harness();
    select_the_card(&mut harness);
    harness
        .state_mut()
        .editor_mut()
        .set_actions([id("cardfade")]);
    harness.state_mut().inspector_mut().tab = moshionly_app::shell::InspectorTab::Animate;
    harness.run();
    harness.key_press_modifiers(Modifiers::COMMAND, Key::Backslash);
    harness.run();
    assert!(harness.state().is_interface_hidden());
    harness.key_press(Key::Backspace);
    harness.run();
    let document = harness.state().editor().document().clone();
    assert!(document.get(&id("card")).is_none());
    assert_eq!(undo_label(&harness).as_deref(), Some("Undo Delete layer"));

    // With the interface back, the same key takes the action instead.
    harness.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    harness.run();
    harness.key_press_modifiers(Modifiers::COMMAND, Key::Backslash);
    harness.run();
    harness.state_mut().editor_mut().selection.set([id("card")]);
    harness
        .state_mut()
        .editor_mut()
        .set_actions([id("cardfade")]);
    harness.run();
    harness.key_press(Key::Backspace);
    harness.run();
    let document = harness.state().editor().document().clone();
    assert!(document.get(&id("card")).is_some());
    assert!(document.get(&id("cardfade")).is_none());
}

#[test]
fn hiding_the_interface_ends_a_rename_in_the_layers_list() {
    let mut harness = harness();
    select_the_card(&mut harness);
    harness.key_press_modifiers(Modifiers::COMMAND, Key::R);
    harness.run();
    assert!(harness.query_by_label("Layer name").is_some());
    harness.key_press_modifiers(Modifiers::COMMAND, Key::Backslash);
    harness.run();
    // The field went with the panel, and Escape deselects as it does with
    // nothing open.
    harness.key_press(Key::Escape);
    harness.run();
    assert!(harness.state().editor().selection.is_empty());
}

#[test]
fn a_rename_brings_the_interface_back_to_show_the_field() {
    let mut harness = harness();
    select_the_card(&mut harness);
    harness.key_press_modifiers(Modifiers::COMMAND, Key::Backslash);
    harness.run();
    assert!(harness.state().is_interface_hidden());
    harness.key_press_modifiers(Modifiers::COMMAND, Key::R);
    harness.run();
    assert!(!harness.state().is_interface_hidden());
    assert!(harness.query_by_label("Layer name").is_some());
}

/// What the search field of the list of shortcuts says while it is empty.
const SEARCH: &str = "Search shortcuts…";

/// Presses the keys that open the list of shortcuts, as they are on this
/// computer.
fn press_the_shortcuts_key(harness: &mut Harness<'_, Shell>) {
    let keys = CommandId::ShowShortcuts.shortcut().expect("it has a key");
    harness.key_press_modifiers(keys.modifiers, keys.logical_key);
    harness.run();
}

#[test]
fn the_shortcuts_key_opens_the_list_and_the_same_key_closes_it() {
    let mut harness = harness();
    assert!(!harness.state_mut().shortcuts_mut().is_open());
    assert!(harness.query_by_label(SEARCH).is_none());
    press_the_shortcuts_key(&mut harness);
    assert!(harness.state_mut().shortcuts_mut().is_open());
    assert!(harness.query_by_label(SEARCH).is_some());
    // A command is a line with its key, and a heading is over its lines.
    harness.get_by_label("Rectangle, R");
    harness.get_by_label("Edit");
    press_the_shortcuts_key(&mut harness);
    assert!(!harness.state_mut().shortcuts_mut().is_open());
    assert!(harness.query_by_label(SEARCH).is_none());
}

#[test]
fn escape_and_the_close_button_close_the_list() {
    let mut harness = harness();
    select_the_card(&mut harness);
    press_the_shortcuts_key(&mut harness);
    harness.key_press(Key::Escape);
    harness.run();
    assert!(!harness.state_mut().shortcuts_mut().is_open());
    // Escape did not reach the editor behind it: the card stays selected.
    assert!(!harness.state().editor().selection.is_empty());
    press_the_shortcuts_key(&mut harness);
    harness.get_by_label("Close").click();
    harness.run();
    assert!(!harness.state_mut().shortcuts_mut().is_open());
    assert!(!harness.state().editor().selection.is_empty());
}

#[test]
fn the_list_is_found_in_the_help_menu_of_the_actions_panel() {
    let mut harness = harness();
    harness.key_press_modifiers(Modifiers::COMMAND, Key::P);
    harness.run();
    harness
        .get_by_label("Search actions…")
        .type_text("keyboard");
    harness.run();
    harness.get_by_label("Keyboard shortcuts").click();
    harness.run();
    assert!(harness.state_mut().shortcuts_mut().is_open());
    // The Actions panel closed on choosing it.
    assert!(!harness.state_mut().actions_mut().is_open());
    assert!(harness.query_by_label(SEARCH).is_some());
}

#[test]
fn the_search_narrows_the_list_by_name_heading_or_key() {
    let mut harness = harness();
    press_the_shortcuts_key(&mut harness);
    harness.get_by_label(SEARCH).type_text("opacity");
    harness.run();
    assert_eq!(harness.state_mut().shortcuts_mut().query(), "opacity");
    // The ten opacity commands are one line, with the keys that run them.
    harness.get_by_label_contains("Set opacity (1 is 10%, 0 is 100%), 1 to 9, 0");
    assert!(harness.query_by_label("Rectangle, R").is_none());
    // Nothing matches: it says so.
    harness.get_by_label(SEARCH).type_text("zzzz");
    harness.run();
    assert!(
        harness
            .query_by_label_contains("No shortcuts found")
            .is_some()
    );
}

#[test]
fn the_keys_that_are_not_figmas_are_marked_and_say_why() {
    let mut harness = harness();
    press_the_shortcuts_key(&mut harness);
    harness.get_by_label(SEARCH).type_text("figma");
    harness.run();
    // S, M and the loop key, and nothing else.
    let marked: Vec<String> = harness
        .query_all_by_label_contains("Differs from Figma")
        .map(|node| node.accesskit_node().label().unwrap_or_default())
        .collect();
    assert_eq!(marked.len(), 3, "{marked:?}");
    assert!(marked.iter().any(|label| label.starts_with("Scene, S.")));
    assert!(marked.iter().any(|label| label.contains("Slice")));
    assert!(
        marked
            .iter()
            .any(|label| label.starts_with("Switch between Design and Animate, M."))
    );
    assert!(
        marked
            .iter()
            .any(|label| label.starts_with("Loop playback, "))
    );
}

#[test]
fn the_list_does_not_say_every_unmarked_key_is_figmas() {
    // Export is ⌘E here, Vibe ⌘J and the playback keys are the app's own, and
    // none of them is marked, so the list only says that most are Figma's.
    let mut harness = harness();
    press_the_shortcuts_key(&mut harness);
    harness.get_by_label_contains("Most of these are Figma's. The marked ones are not.");
    assert!(
        harness
            .query_by_label_contains("They are Figma's")
            .is_none()
    );
}

#[test]
fn the_keys_belong_to_the_list_while_it_is_open() {
    let mut harness = harness();
    select_the_card(&mut harness);
    press_the_shortcuts_key(&mut harness);
    // Even with the search field not holding the keyboard, a tool key picks
    // no tool and an opacity key sets no opacity.
    harness.get_by_label("Rectangle, R").click();
    harness.run();
    harness.key_press(Key::R);
    harness.key_press(Key::Num4);
    harness.run();
    assert_eq!(harness.state().tool(), Tool::Select);
    assert_ne!(card_opacity(&harness), 40.0);
    // Closed, they work again.
    harness.key_press(Key::Escape);
    harness.run();
    harness.key_press(Key::R);
    harness.run();
    assert_eq!(harness.state().tool(), Tool::Rectangle);
}

#[test]
fn the_list_opens_with_the_interface_hidden() {
    let mut harness = harness();
    harness.key_press_modifiers(Modifiers::COMMAND, Key::Backslash);
    harness.run();
    press_the_shortcuts_key(&mut harness);
    assert!(harness.query_by_label(SEARCH).is_some());
    assert!(harness.state().is_interface_hidden());
}
