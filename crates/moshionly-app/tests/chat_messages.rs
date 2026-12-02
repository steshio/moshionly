//! What can be done with an answer: copy it, ask for it again, and get
//! back to the newest text after scrolling up.

mod chat_support;

use std::sync::Arc;

use egui::{Event, Key, Modifiers, MouseWheelUnit, vec2};
use egui_kittest::{Harness, kittest::Queryable as _};
use moshionly_ai::{ChatEvent, ErrorKind};
use moshionly_app::chat::testing::{ScriptedProvider, Step};

use chat_support::{State, harness_sized, idle, ready, settle, type_message};

fn say(harness: &mut Harness<'static, State>, text: &str) {
    type_message(harness, text);
    harness.key_press(Key::Enter);
    settle(harness, |state| {
        idle(state) && !state.chat.controller().conversation().is_empty()
    });
    let want = harness
        .state()
        .chat
        .controller()
        .conversation()
        .messages()
        .len();
    settle(harness, |state| {
        idle(state) && state.chat.controller().conversation().messages().len() >= want
    });
}

/// A chat whose AI answers with `answers`, one for each message.
fn talking(answers: &[&str]) -> Harness<'static, State> {
    let scripts = answers.iter().map(|text| vec![Step::text(text)]).collect();
    let provider = ScriptedProvider::with_scripts("anthropic", scripts);
    harness_sized(
        ready(&["anthropic"]).with_provider(provider),
        Arc::default(),
        vec2(320.0, 700.0),
    )
}

/// The text copied since the last look, from this frame's commands.
fn copied(harness: &Harness<'static, State>) -> Option<String> {
    harness
        .output()
        .platform_output
        .commands
        .iter()
        .find_map(|command| match command {
            egui::OutputCommand::CopyText(text) => Some(text.clone()),
            _ => None,
        })
}

#[test]
fn every_answer_can_be_copied_and_only_the_newest_can_be_asked_for_again() {
    let mut harness = talking(&["First answer.", "Second answer."]);
    say(&mut harness, "One");
    say(&mut harness, "Two");
    assert_eq!(harness.query_all_by_label("Copy answer").count(), 2);
    assert_eq!(
        harness.query_all_by_label("Try again").count(),
        1,
        "only under the newest answer"
    );
    // Copying the first answer puts its words on the clipboard, and the
    // button shows a check for a moment.
    let first = harness.query_all_by_label("Copy answer").next().unwrap();
    first.click();
    let mut text = None;
    for _ in 0..4 {
        harness.run_steps(1);
        text = text.or_else(|| copied(&harness));
    }
    assert_eq!(text.as_deref(), Some("First answer."));
}

#[test]
fn try_again_asks_for_the_newest_answer_once_more() {
    let provider = ScriptedProvider::with_scripts(
        "anthropic",
        vec![
            vec![Step::text("An answer.")],
            vec![Step::text("A better answer.")],
        ],
    );
    let mut harness = harness_sized(
        ready(&["anthropic"]).with_provider(provider.clone()),
        Arc::default(),
        vec2(320.0, 700.0),
    );
    say(&mut harness, "Fade it");
    harness.get_by_label("Try again").click();
    settle(&mut harness, |state| {
        idle(state)
            && state.chat.controller().conversation().messages()[1].text() == "A better answer."
    });
    assert_eq!(provider.requests().len(), 2);
    // The message was sent again, not added.
    assert_eq!(
        harness
            .state()
            .chat
            .controller()
            .conversation()
            .messages()
            .len(),
        2
    );
}

#[test]
fn a_failed_answer_has_the_error_cards_buttons_and_no_second_try_again() {
    let provider = ScriptedProvider::new(
        "anthropic",
        vec![Step::Event(ChatEvent::Error {
            message: "busy".into(),
            kind: ErrorKind::Overloaded,
        })],
    );
    let mut harness = harness_sized(
        ready(&["anthropic"]).with_provider(provider),
        Arc::default(),
        vec2(320.0, 700.0),
    );
    say(&mut harness, "Fade it");
    assert_eq!(harness.query_all_by_label("Try again").count(), 1);
}

#[test]
fn scrolling_up_stops_following_and_the_pill_takes_the_conversation_back_down() {
    let long = (1..=60)
        .map(|n| format!("Line {n} of a long answer."))
        .collect::<Vec<_>>()
        .join("\n\n");
    let mut harness = talking(&[&long, "A later answer."]);
    say(&mut harness, "Tell me everything");
    // At the bottom nothing is offered.
    assert!(harness.query_by_label("Jump to latest").is_none());
    let over_the_list = harness.get_by_label("Message").rect().center() - vec2(0.0, 200.0);

    // A little way up is still following: no pill.
    harness.hover_at(over_the_list);
    harness.event(Event::MouseWheel {
        unit: MouseWheelUnit::Point,
        delta: vec2(0.0, 30.0),
        modifiers: Modifiers::NONE,
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Wheel,
    });
    harness.run_steps(3);
    assert!(harness.query_by_label("Jump to latest").is_none());

    // Well up: the pill shows.
    harness.event(Event::MouseWheel {
        unit: MouseWheelUnit::Point,
        delta: vec2(0.0, 900.0),
        modifiers: Modifiers::NONE,
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Wheel,
    });
    harness.run_steps(3);
    assert!(harness.query_by_label("Jump to latest").is_some());

    // Pressing it goes to the bottom and the pill is gone.
    harness.get_by_label("Jump to latest").click();
    harness.run_steps(5);
    assert!(harness.query_by_label("Jump to latest").is_none());
    assert!(
        harness
            .query_by_label_contains("Line 60 of a long answer.")
            .is_some()
    );

    // Sending follows too, from wherever the list was.
    harness.hover_at(over_the_list);
    harness.event(Event::MouseWheel {
        unit: MouseWheelUnit::Point,
        delta: vec2(0.0, 900.0),
        modifiers: Modifiers::NONE,
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Wheel,
    });
    harness.run_steps(3);
    assert!(harness.query_by_label("Jump to latest").is_some());
    say(&mut harness, "And now this");
    harness.run_steps(5);
    assert!(harness.query_by_label("Jump to latest").is_none());
}

#[test]
fn the_pill_says_when_new_text_arrived_while_the_list_was_scrolled_up() {
    let long = (1..=60)
        .map(|n| format!("Line {n} of a long answer."))
        .collect::<Vec<_>>()
        .join("\n\n");
    let provider = ScriptedProvider::new(
        "anthropic",
        vec![
            Step::text(&long),
            Step::Pause(std::time::Duration::from_millis(400)),
            Step::text("\n\nAnd then more text arrives."),
        ],
    );
    let mut harness = harness_sized(
        ready(&["anthropic"]).with_provider(provider),
        Arc::default(),
        vec2(320.0, 700.0),
    );
    type_message(&mut harness, "Tell me everything");
    harness.key_press(Key::Enter);
    settle(&mut harness, |state| {
        state.chat.controller().conversation().messages().len() == 2
            && state.chat.controller().conversation().messages()[1]
                .text()
                .contains("Line 60")
    });
    let over_the_list = harness.get_by_label("Message").rect().center() - vec2(0.0, 200.0);
    harness.hover_at(over_the_list);
    harness.event(Event::MouseWheel {
        unit: MouseWheelUnit::Point,
        delta: vec2(0.0, 900.0),
        modifiers: Modifiers::NONE,
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Wheel,
    });
    harness.run_steps(3);
    assert!(harness.query_by_label("Jump to latest").is_some());
    assert!(
        harness
            .query_by_label("Jump to latest. New text arrived")
            .is_none()
    );
    settle(&mut harness, idle);
    harness.run_steps(3);
    assert!(
        harness
            .query_by_label("Jump to latest. New text arrived")
            .is_some(),
        "a dot says that there is more"
    );
}
