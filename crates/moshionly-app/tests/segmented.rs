//! The segmented control with icons: its options are named for the
//! keyboard and screen readers, tooltips say what they do, and a control
//! too narrow for icons and names shows the icons alone.

use egui::vec2;
use egui_kittest::{Harness, kittest::Queryable as _};
use moshionly_app::{
    theme::{self, icons},
    widgets::{
        Segment, WhenNarrow, segmented, segmented_segments, segmented_segments_with,
        width_for_all_labels,
    },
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

/// The three options as the tests share them, for a control that keeps the
/// chosen label.
fn options() -> [Segment<'static, Tab>; 3] {
    [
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
    ]
}

/// The three options in a control exactly `width` wide, in a window with
/// room around it, that drops every label when narrow (`keep` false) or
/// keeps the chosen one (`keep` true).
fn drawn(width: f32, first: Tab, keep: bool) -> Harness<'static, State> {
    let mut harness = Harness::builder()
        .with_size(vec2(width + 100.0, 120.0))
        .with_step_dt(1.0 / 60.0)
        .with_context_setup(theme::install)
        .build_ui_state(
            move |ui, state: &mut State| {
                ui.allocate_ui(vec2(width, 40.0), |ui| {
                    let when = if keep {
                        WhenNarrow::KeepChosenLabel
                    } else {
                        WhenNarrow::AllIcons
                    };
                    let response =
                        segmented_segments_with(ui, &mut state.tab, &options(), false, when);
                    state.changed += usize::from(response.changed());
                });
            },
            State {
                tab: first,
                changed: 0,
            },
        );
    harness.run();
    harness
}

/// How wide a control must be for every label to show.
fn width_for_labels() -> f32 {
    let mut width = 0.0;
    let mut harness = Harness::builder()
        .with_size(vec2(400.0, 100.0))
        .with_context_setup(theme::install)
        .build_ui(|ui| width = width_for_all_labels(ui, &options()));
    harness.run();
    drop(harness);
    width
}

/// Whether the option called `name` shows its label: with the label, the
/// tooltip says what it does; without, it is the name, so two things
/// answer to the name.
fn shows_label(harness: &mut Harness<'_, State>, name: &str, description: &str) -> bool {
    harness.hover_at(egui::pos2(2.0, 110.0));
    harness.run_steps(2);
    hover(harness, name);
    let described = harness.query_by_label(description).is_some();
    let named_twice = harness.query_all_by_label(name).count() == 2;
    assert_ne!(described, named_twice, "{name}: label or icon alone");
    // Pointer away again, so that the tooltip is gone.
    harness.hover_at(egui::pos2(2.0, 110.0));
    harness.run_steps(3);
    described
}

#[test]
fn a_wide_control_shows_every_label_even_when_it_keeps_the_chosen_one() {
    let width = width_for_labels();
    for first in [Tab::Design, Tab::Animate, Tab::Chat] {
        let mut harness = drawn(width.ceil(), first, true);
        assert!(shows_label(&mut harness, "Design", "How layers look"));
        assert!(shows_label(&mut harness, "Animate", "How layers move"));
        assert!(shows_label(&mut harness, "Chat", "Ask the AI"));
    }
}

#[test]
fn a_narrow_control_keeps_the_chosen_label_and_it_follows_the_choice() {
    // One point short of showing every label.
    let width = width_for_labels().floor() - 1.0;
    let mut harness = drawn(width, Tab::Design, true);
    assert!(shows_label(&mut harness, "Design", "How layers look"));
    assert!(!shows_label(&mut harness, "Animate", "How layers move"));
    assert!(!shows_label(&mut harness, "Chat", "Ask the AI"));
    // The shortcut is in the tooltip of an option that shows its icon alone.
    hover(&mut harness, "Chat");
    assert!(harness.query_by_label("⌘J").is_some());
    harness.hover_at(egui::pos2(2.0, 110.0));
    harness.run_steps(3);

    harness.get_by_label("Animate").click();
    harness.run();
    assert_eq!(harness.state().tab, Tab::Animate);
    assert!(!shows_label(&mut harness, "Design", "How layers look"));
    assert!(shows_label(&mut harness, "Animate", "How layers move"));
    assert!(!shows_label(&mut harness, "Chat", "Ask the AI"));

    harness.get_by_label("Chat").click();
    harness.run();
    assert!(!shows_label(&mut harness, "Design", "How layers look"));
    assert!(!shows_label(&mut harness, "Animate", "How layers move"));
    assert!(shows_label(&mut harness, "Chat", "Ask the AI"));
}

#[test]
fn the_default_control_still_drops_every_label_when_narrow() {
    // The same width, with the plain control: every label goes.
    let width = width_for_labels().floor() - 1.0;
    let mut harness = drawn(width, Tab::Design, false);
    for (name, description) in [
        ("Design", "How layers look"),
        ("Animate", "How layers move"),
        ("Chat", "Ask the AI"),
    ] {
        harness.hover_at(egui::pos2(2.0, 110.0));
        harness.run_steps(2);
        hover(&mut harness, name);
        assert!(harness.query_by_label(description).is_none(), "{name}");
        assert_eq!(harness.query_all_by_label(name).count(), 2, "{name}");
    }
}

#[test]
fn too_narrow_even_for_the_chosen_label_every_option_shows_its_icon_alone() {
    let mut harness = drawn(110.0, Tab::Animate, true);
    for (name, description) in [
        ("Design", "How layers look"),
        ("Animate", "How layers move"),
        ("Chat", "Ask the AI"),
    ] {
        assert!(!shows_label(&mut harness, name, description), "{name}");
    }
    // Choosing still works, and all of them stay named for the keyboard.
    harness.get_by_label("Design").click();
    harness.run();
    assert_eq!(harness.state().tab, Tab::Design);
}
