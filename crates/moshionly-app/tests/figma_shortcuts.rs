//! The keys that match Figma's, used the way a person uses them on the demo
//! project: hide, lock, rename and frame the selected layer, set its opacity
//! with the number keys, hide the interface, open the list of shortcuts, and
//! turn snapping off with ⌘ while dragging. The table of keys itself is
//! checked in `commands/mod.rs`; this is that they do what they say.

use egui::{Key, Modifiers, vec2};
use egui_kittest::{Harness, kittest::Queryable as _};
use moshionly_agent::SessionHandle;
use moshionly_app::{settings::Settings, shell::Shell, theme};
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
