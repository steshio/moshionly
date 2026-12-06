//! What can be done with an answer: copy it, ask for it again, and get
//! back to the newest text after scrolling up.

mod chat_support;
mod painted;

use std::sync::Arc;

use egui::{Event, Key, Modifiers, MouseWheelUnit, vec2};
use egui_kittest::{
    Harness,
    kittest::{NodeT as _, Queryable as _},
};
use moshionly_ai::{ChatEvent, ErrorKind};
use moshionly_app::chat::AgentLight;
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
    // The dot is in the normal text colour, not the accent.
    let dots: Vec<_> = painted::painted_circles(harness.output())
        .into_iter()
        .filter(|circle| circle.radius == 3.0)
        .collect();
    assert_eq!(dots.len(), 1, "{dots:?}");
    assert_eq!(dots[0].fill, moshionly_app::theme::Theme::dark().color.text);
}

fn failing(kind: ErrorKind, message: &str) -> ScriptedProvider {
    ScriptedProvider::new(
        "anthropic",
        vec![Step::Event(ChatEvent::Error {
            message: message.into(),
            kind,
        })],
    )
}

#[test]
fn an_error_card_keeps_its_own_buttons_when_the_agent_connection_is_off() {
    // Claude Code with the agent connection off: the banner offers to turn
    // it on, and the card's buttons are still the ones for the failure.
    let failing = ScriptedProvider::new(
        "claude-code",
        vec![Step::Event(ChatEvent::Error {
            message: "529 overloaded_error".into(),
            kind: ErrorKind::Overloaded,
        })],
    );
    let mut harness = harness_sized(
        ready(&["claude-code"]).with_provider(failing),
        Arc::default(),
        vec2(320.0, 700.0),
    );
    harness.state_mut().agents = Some((AgentLight::Off, "Agents cannot connect".to_owned()));
    harness.run_steps(2);
    say(&mut harness, "Fade it");
    assert!(
        harness
            .query_by_label_contains("is busy right now")
            .is_some()
    );
    assert_eq!(harness.query_all_by_label("Try again").count(), 1);
    assert_eq!(
        harness.query_all_by_label("Choose another model").count(),
        1
    );
    // The one place to turn it on is the banner, not the card.
    assert_eq!(harness.query_all_by_label("Turn on…").count(), 1);
}

#[test]
fn a_busy_answer_says_so_in_plain_words_and_the_raw_message_waits_under_details() {
    let mut harness = harness_sized(
        ready(&["anthropic"]).with_provider(failing(
            ErrorKind::Overloaded,
            "529 overloaded_error: servers at capacity",
        )),
        Arc::default(),
        vec2(320.0, 700.0),
    );
    say(&mut harness, "Fade it");
    // The card's advice is text of the card itself.
    assert!(
        harness
            .query_by_label_contains("not a problem with your file")
            .is_some()
    );
    assert!(
        harness
            .query_by_label("Nothing in your file was changed.")
            .is_some()
    );
    assert!(
        harness
            .query_by_label_contains("overloaded_error")
            .is_none(),
        "the raw message is closed"
    );
    harness.get_by_label("Details").click();
    harness.run_steps(3);
    assert!(
        harness
            .query_by_label_contains("overloaded_error")
            .is_some()
    );
    assert!(harness.query_by_label("Copy").is_some());
    harness.get_by_label("Details").click();
    harness.run_steps(3);
    assert!(
        harness
            .query_by_label_contains("overloaded_error")
            .is_none()
    );
}

#[test]
fn choose_another_model_opens_the_sheet() {
    let mut harness = harness_sized(
        ready(&["anthropic"]).with_provider(failing(ErrorKind::ModelUnavailable, "no such model")),
        Arc::default(),
        vec2(320.0, 700.0),
    );
    say(&mut harness, "Fade it");
    assert!(
        harness
            .query_by_label_contains("model button under the box")
            .is_some()
    );
    harness.get_by_label("Choose another model").click();
    harness.run_steps(3);
    assert!(harness.state().chat.is_model_picker_open());
}

#[test]
fn the_buttons_are_only_under_the_newest_answer() {
    let provider = ScriptedProvider::with_scripts(
        "anthropic",
        vec![
            vec![Step::Event(ChatEvent::Error {
                message: "busy".into(),
                kind: ErrorKind::Overloaded,
            })],
            vec![Step::text("Fine now.")],
        ],
    );
    let mut harness = harness_sized(
        ready(&["anthropic"]).with_provider(provider),
        Arc::default(),
        vec2(320.0, 700.0),
    );
    say(&mut harness, "One");
    assert_eq!(
        harness.query_all_by_label("Choose another model").count(),
        1
    );
    say(&mut harness, "Two");
    assert_eq!(
        harness.query_all_by_label("Choose another model").count(),
        0,
        "the old failure keeps its words but not its buttons"
    );
}

#[test]
fn a_failure_after_edits_says_how_many_were_made() {
    // Two edits go through, then the connection drops. The script needs
    // the artboard's id, so it is given once the window exists.
    let source = ready(&["anthropic"]);
    let mut harness = harness_sized(source.clone(), Arc::default(), vec2(320.0, 700.0));
    let artboard = harness.state().artboard.to_string();
    let edit = |x: i32| {
        serde_json::json!({ "operations": [
            { "op": "update", "id": artboard, "set": { "x": x } }
        ]})
    };
    source.set_provider(ScriptedProvider::new(
        "anthropic",
        vec![
            Step::call("c1", "apply_edits", edit(10)),
            Step::call("c2", "apply_edits", edit(20)),
            Step::Event(ChatEvent::Error {
                message: "dropped".into(),
                kind: ErrorKind::Network,
            }),
        ],
    ));
    say(&mut harness, "Move it");
    assert!(
        harness
            .query_by_label("2 changes were made before it stopped.")
            .is_some()
    );
}

#[test]
fn a_failure_with_an_edit_that_never_reported_back_does_not_say_nothing_changed() {
    // The edit began, then the connection dropped before its result came.
    // The agent connection may still have applied it.
    let source = ready(&["anthropic"]).with_provider(ScriptedProvider::new(
        "anthropic",
        vec![
            Step::Event(ChatEvent::ToolCallStarted {
                id: "c1".into(),
                name: "apply_edits".into(),
                input: serde_json::json!({}),
            }),
            Step::Event(ChatEvent::Error {
                message: "dropped".into(),
                kind: ErrorKind::Network,
            }),
        ],
    ));
    let mut harness = harness_sized(source, Arc::default(), vec2(320.0, 700.0));
    say(&mut harness, "Move it");
    assert!(
        harness
            .query_by_label("Nothing in your file was changed.")
            .is_none(),
        "that is not known"
    );
    assert!(
        harness
            .query_by_label(
                "1 change may have been made before it stopped. \
                 Check your file, and undo if something looks wrong."
            )
            .is_some()
    );
}

#[test]
fn how_an_answer_ended_is_announced_once_politely() {
    // Finished.
    let mut harness = talking(&["Done."]);
    assert!(harness.query_by_label("Answer finished").is_none());
    say(&mut harness, "Fade it");
    harness.run_steps(2);
    assert!(harness.query_by_label("Answer finished").is_some());
    let live = harness.get_by_label("Answer finished");
    assert_eq!(live.accesskit_node().live(), egui::accesskit::Live::Polite);

    // Failed: the plain headline.
    let mut harness = harness_sized(
        ready(&["anthropic"]).with_provider(failing(ErrorKind::Overloaded, "busy")),
        Arc::default(),
        vec2(320.0, 700.0),
    );
    say(&mut harness, "Fade it");
    harness.run_steps(2);
    assert!(
        harness
            .query_by_label("Anthropic is busy right now")
            .is_some()
    );

    // Stopped.
    let provider = ScriptedProvider::new("anthropic", vec![Step::text("Hm"), Step::WaitForStop]);
    let mut harness = harness_sized(
        ready(&["anthropic"]).with_provider(provider),
        Arc::default(),
        vec2(320.0, 700.0),
    );
    type_message(&mut harness, "Fade it");
    harness.key_press(Key::Enter);
    settle(&mut harness, |state| {
        state.chat.controller().conversation().messages().len() == 2
            && state.chat.controller().conversation().messages()[1].text() == "Hm"
    });
    harness.get_by_label("Stop").click();
    settle(&mut harness, idle);
    harness.run_steps(2);
    assert!(
        harness
            .query_by_label("Stopped. Partial answer kept.")
            .is_some()
    );
}
