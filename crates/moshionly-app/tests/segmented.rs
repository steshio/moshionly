//! The segmented control with icons: its options are named for the
//! keyboard and screen readers, tooltips say what they do, and a control
//! too narrow for icons and names shows the icons alone.

use egui::vec2;
use egui_kittest::{Harness, kittest::Queryable as _};
use moshionly_app::{
    theme::{self, icons},
    widgets::{Segment, segmented, segmented_segments},
};

#[derive(Clone, Copy, Debug, PartialEq)]
enum Tab {
    Design,
    Animate,
    Chat,
}

struct State {
    tab: Tab,
    changed: usize,
}

/// A three-option control, `width` wide.
fn harness(width: f32) -> Harness<'static, State> {
    let mut harness = Harness::builder()
        .with_size(vec2(width, 120.0))
        .with_step_dt(1.0 / 60.0)
        .with_context_setup(theme::install)
        .build_ui_state(
            |ui, state: &mut State| {
                let response = segmented_segments(
                    ui,
                    &mut state.tab,
                    &[
                        Segment::new(Tab::Design, "Design")
                            .icon(icons::PALETTE)
                            .tooltip("How layers look"),
                        Segment::new(Tab::Animate, "Animate")
                            .icon(icons::WAVE_SINE)
                            .tooltip("How layers move"),
                        Segment::new(Tab::Chat, "Chat")
                            .icon(icons::CHAT_TEARDROP_TEXT)
                            .tooltip("Ask the AI")
                            .shortcut("⌘J"),
                    ],
                    false,
                );
                state.changed += usize::from(response.changed());
            },
            State {
                tab: Tab::Design,
                changed: 0,
            },
        );
    harness.run();
    harness
}

/// Rests the pointer on the option called `name` until its tooltip shows.
fn hover(harness: &mut Harness<'_, State>, name: &str) {
    let at = harness.get_by_label(name).rect().center();
    harness.hover_at(at);
    for _ in 0..60 {
        harness.step();
    }
}

#[test]
fn options_are_named_and_choosing_one_changes_the_value_once() {
    let mut harness = harness(400.0);
    for name in ["Design", "Animate", "Chat"] {
        assert!(harness.query_by_label(name).is_some(), "{name}");
    }
    harness.get_by_label("Animate").click();
    harness.run();
    assert_eq!(harness.state().tab, Tab::Animate);
    assert_eq!(harness.state().changed, 1);
    // The chosen one again is not a change.
    harness.get_by_label("Animate").click();
    harness.run();
    assert_eq!(harness.state().changed, 1);
    harness.get_by_label("Chat").click();
    harness.run();
    assert_eq!(harness.state().tab, Tab::Chat);
}

#[test]
fn a_control_without_icons_works_as_before() {
    let mut harness = Harness::builder()
        .with_size(vec2(300.0, 100.0))
        .with_context_setup(theme::install)
        .build_ui_state(
            |ui, tab: &mut bool| {
                segmented(ui, tab, &[(true, "On"), (false, "Off")]);
            },
            true,
        );
    harness.run();
    harness.get_by_label("Off").click();
    harness.run();
    assert!(!*harness.state());
}

#[test]
fn with_room_a_tooltip_says_what_the_option_does_and_names_its_key() {
    let mut harness = harness(400.0);
    hover(&mut harness, "Chat");
    assert!(harness.query_by_label("Ask the AI").is_some());
    assert!(harness.query_by_label("⌘J").is_some());
    // Only the option itself is called Chat.
    assert_eq!(harness.query_all_by_label("Chat").count(), 1);
}

#[test]
fn too_narrow_for_icons_and_names_the_icons_stand_alone_and_the_tooltip_names_them() {
    let mut harness = harness(150.0);
    hover(&mut harness, "Animate");
    // The option and its tooltip are both called Animate; the longer
    // description is not shown.
    assert_eq!(harness.query_all_by_label("Animate").count(), 2);
    assert!(harness.query_by_label("How layers move").is_none());
    // Choosing still works.
    harness.get_by_label("Chat").click();
    harness.run();
    assert_eq!(harness.state().tab, Tab::Chat);
}
