//! Typing while the AI works: Enter holds one message back until the
//! answer ends, Stop and Escape never send it, and the keys that send.

mod chat_support;

use std::sync::Arc;
use std::time::Duration;

use egui::{Event, ImeEvent, Key, Modifiers, vec2};
use egui_kittest::{Harness, kittest::Queryable as _};
use moshionly_ai::{ChatEvent, ErrorKind, ImageData, StopReason};
use moshionly_app::chat::testing::{ScriptedProvider, Step};
use moshionly_app::chat::{AnswerState, ChatInputs, Focus, SendError};

use chat_support::{State, harness, harness_sized, idle, ready, settle, type_message};

/// A first answer that takes its time, then a second that is quick.
fn slow_then_quick() -> ScriptedProvider {
    ScriptedProvider::with_scripts(
        "anthropic",
        vec![
            vec![
                Step::text("Working on it"),
                Step::Pause(Duration::from_millis(600)),
            ],
            vec![Step::text("And done.")],
        ],
    )
}

/// A first answer that never ends by itself.
fn hanging() -> ScriptedProvider {
    ScriptedProvider::with_scripts(
        "anthropic",
        vec![
            vec![Step::text("Working on it"), Step::WaitForStop],
            vec![Step::text("And done.")],
        ],
    )
}

/// The chat with `provider`, with its first message sent and its answer
/// arriving.
fn busy(provider: &ScriptedProvider) -> Harness<'static, State> {
    let mut harness = harness(
        ready(&["anthropic"]).with_provider(provider.clone()),
        Arc::default(),
    );
    type_message(&mut harness, "Make it bounce");
    harness.key_press(Key::Enter);
    settle(&mut harness, |state| {
        let messages = state.chat.controller().conversation().messages();
        messages.len() == 2 && messages[1].text() == "Working on it"
    });
    assert!(harness.state().chat.controller().is_busy());
    harness
}

/// Types `text` and presses Enter, while an answer arrives.
fn queue(harness: &mut Harness<'static, State>, text: &str) {
    type_message(harness, text);
    harness.key_press(Key::Enter);
    harness.run_steps(2);
}

fn draft(harness: &mut Harness<'static, State>) -> String {
    harness.state_mut().chat.draft_mut().clone()
}

/// The Send button of the waiting message's card, above the box.
fn card_send<'a>(harness: &'a Harness<'static, State>) -> egui_kittest::Node<'a> {
    harness
        .query_all_by_label("Send")
        .min_by(|a, b| a.rect().top().total_cmp(&b.rect().top()))
        .expect("a Send button")
}

#[test]
fn enter_while_the_ai_works_holds_one_message_back() {
    let provider = slow_then_quick();
    let mut harness = busy(&provider);
    queue(&mut harness, "Then fade it out");
    let queued = harness.state().chat.queued().expect("the message waits");
    assert_eq!(queued.text, "Then fade it out");
    assert_eq!(draft(&mut harness), "", "the box is empty again");
    assert!(
        harness
            .query_by_label_contains("Next message: Then fade it out")
            .is_some()
    );
    assert_eq!(provider.requests().len(), 1, "nothing is sent yet");

    // A second Enter keeps its text in the box and says why.
    queue(&mut harness, "And a third thing");
    assert_eq!(draft(&mut harness), "And a third thing");
    assert_eq!(
        harness.state().chat.queued().unwrap().text,
        "Then fade it out"
    );
    assert!(
        harness
            .query_by_label_contains("One message is already waiting.")
            .is_some()
    );
}

#[test]
fn the_waiting_message_goes_when_the_answer_ends_well() {
    let provider = slow_then_quick();
    let mut harness = busy(&provider);
    queue(&mut harness, "Then fade it out");
    settle(&mut harness, |state| {
        idle(state) && state.chat.controller().conversation().messages().len() == 4
    });
    let requests = provider.requests();
    assert_eq!(requests.len(), 2);
    assert_eq!(
        requests[1].messages.last().unwrap().text,
        "Then fade it out"
    );
    assert!(harness.state().chat.queued().is_none());
    assert!(harness.query_by_label_contains("Next message").is_none());
}

#[test]
fn the_waiting_message_goes_when_the_answer_ends_while_the_panel_is_hidden() {
    let provider = slow_then_quick();
    let mut harness = busy(&provider);
    queue(&mut harness, "Then fade it out");
    assert_eq!(provider.requests().len(), 1, "nothing is sent yet");
    // Another tab shows: the window only polls the chat.
    harness.state_mut().hidden = true;
    settle(&mut harness, |state| {
        idle(state) && state.chat.controller().conversation().messages().len() == 4
    });
    let requests = provider.requests();
    assert_eq!(requests.len(), 2, "the waiting message was sent");
    assert_eq!(
        requests[1].messages.last().unwrap().text,
        "Then fade it out"
    );
    assert!(harness.state().chat.queued().is_none());
    // Back on the panel nothing waits and nothing is sent a second time.
    harness.state_mut().hidden = false;
    harness.run_steps(3);
    assert_eq!(provider.requests().len(), 2);
    assert!(harness.query_by_label_contains("Next message").is_none());
}

#[test]
fn stop_while_the_panel_is_hidden_never_sends_the_waiting_message() {
    let provider = hanging();
    let mut harness = busy(&provider);
    queue(&mut harness, "Then fade it out");
    harness.state_mut().hidden = true;
    harness.run_steps(2);
    harness.state_mut().chat.controller_mut().stop();
    settle(&mut harness, idle);
    harness.run_steps(5);
    assert_eq!(provider.requests().len(), 1, "it was not sent");
    assert!(harness.state().chat.queued().is_some(), "it still waits");
}

#[test]
fn stop_never_sends_the_waiting_message() {
    let provider = hanging();
    let mut harness = busy(&provider);
    queue(&mut harness, "Then fade it out");
    harness.get_by_label("Stop").click();
    settle(&mut harness, idle);
    harness.run_steps(3);
    assert_eq!(provider.requests().len(), 1, "it was not sent");
    assert!(harness.state().chat.queued().is_some());
    // The card offers to send it by hand.
    assert_eq!(harness.query_all_by_label("Send").count(), 2);
    let send = card_send(&harness);
    send.click();
    settle(&mut harness, |state| {
        idle(state) && state.chat.controller().conversation().messages().len() == 4
    });
    assert_eq!(provider.requests().len(), 2);
    assert!(harness.state().chat.queued().is_none());
}

#[test]
fn escape_in_the_box_stops_the_answer_and_never_sends_the_waiting_message() {
    let provider = hanging();
    let mut harness = busy(&provider);
    queue(&mut harness, "Then fade it out");
    harness.get_by_label("Message").click();
    harness.run_steps(2);
    harness.key_press(Key::Escape);
    settle(&mut harness, idle);
    harness.run_steps(3);
    let answer = &harness.state().chat.controller().conversation().messages()[1];
    assert_eq!(answer.state, AnswerState::Finished(StopReason::Cancelled));
    assert!(provider.was_stopped());
    assert_eq!(provider.requests().len(), 1);
    assert!(harness.state().chat.queued().is_some());
    // Escape was spent on the answer: the box still has the keyboard.
    assert!(harness.get_by_label("Message").is_focused());
}

/// A click on the blank part of the panel: the box loses the keyboard.
fn click_blank(harness: &mut Harness<'static, State>) {
    let blank = harness.get_by_label("Working on it").rect().left_bottom() + vec2(0.0, 60.0);
    for pressed in [true, false] {
        harness.event(Event::PointerButton {
            pos: blank,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Modifiers::default(),
        });
    }
    harness.run_steps(2);
    assert!(!harness.get_by_label("Message").is_focused());
}

#[test]
fn escape_stops_the_answer_even_when_the_box_does_not_have_the_keyboard() {
    let provider = hanging();
    let mut harness = busy(&provider);
    queue(&mut harness, "Then fade it out");
    click_blank(&mut harness);
    // The line under the box says Escape stops it, and it does.
    harness.key_press(Key::Escape);
    settle(&mut harness, idle);
    harness.run_steps(3);
    assert!(provider.was_stopped());
    let answer = &harness.state().chat.controller().conversation().messages()[1];
    assert_eq!(answer.state, AnswerState::Finished(StopReason::Cancelled));
    assert_eq!(provider.requests().len(), 1, "the waiting message waits");
    assert!(harness.state().chat.queued().is_some());
}

#[test]
fn escape_leaves_the_answer_alone_while_something_else_has_the_keyboard() {
    let provider = hanging();
    let mut harness = busy(&provider);
    click_blank(&mut harness);
    // A menu, the command palette or a dialog is open: Escape is theirs.
    harness.state_mut().keyboard_elsewhere = true;
    harness.run_steps(2);
    harness.key_press(Key::Escape);
    harness.run_steps(3);
    assert!(harness.state().chat.controller().is_busy());
    assert!(!provider.was_stopped());
    // With nothing else in the way the same key stops it.
    harness.state_mut().keyboard_elsewhere = false;
    harness.run_steps(2);
    harness.key_press(Key::Escape);
    settle(&mut harness, idle);
    assert!(provider.was_stopped());
}

#[test]
fn escape_in_the_box_with_nothing_running_does_nothing_but_leave_it() {
    let provider = ScriptedProvider::new("anthropic", vec![Step::text("Hi.")]);
    let mut harness = harness(
        ready(&["anthropic"]).with_provider(provider.clone()),
        Arc::default(),
    );
    type_message(&mut harness, "Not sent yet");
    harness.key_press(Key::Escape);
    harness.run_steps(2);
    assert!(provider.requests().is_empty());
    assert_eq!(draft(&mut harness), "Not sent yet");
    assert!(!harness.get_by_label("Message").is_focused());
}

#[test]
fn an_error_never_sends_the_waiting_message() {
    let provider = ScriptedProvider::with_scripts(
        "anthropic",
        vec![
            vec![
                Step::Pause(Duration::from_millis(400)),
                Step::Event(ChatEvent::Error {
                    message: "busy".into(),
                    kind: ErrorKind::Overloaded,
                }),
            ],
            vec![Step::text("And done.")],
        ],
    );
    let mut harness = harness(
        ready(&["anthropic"]).with_provider(provider.clone()),
        Arc::default(),
    );
    type_message(&mut harness, "Make it bounce");
    harness.key_press(Key::Enter);
    settle(&mut harness, |state| state.chat.controller().is_busy());
    queue(&mut harness, "Then fade it out");
    settle(&mut harness, idle);
    harness.run_steps(3);
    assert_eq!(provider.requests().len(), 1);
    assert!(harness.state().chat.queued().is_some());
}

#[test]
fn edit_puts_the_message_back_before_what_is_in_the_box_and_remove_forgets_it() {
    let provider = hanging();
    let mut harness = busy(&provider);
    queue(&mut harness, "first thought");
    type_message(&mut harness, "second thought");
    harness.get_by_label("Edit queued message").click();
    harness.run_steps(3);
    assert!(harness.state().chat.queued().is_none());
    assert_eq!(draft(&mut harness), "first thought\n\nsecond thought");
    assert!(harness.get_by_label("Message").is_focused());

    // Queue it again and remove it.
    harness.state_mut().chat.draft_mut().clear();
    queue(&mut harness, "third thought");
    harness.get_by_label("Remove queued message").click();
    harness.run_steps(3);
    assert!(harness.state().chat.queued().is_none());
    assert!(harness.query_by_label_contains("Next message").is_none());
}

#[test]
fn new_chat_clears_the_waiting_message_and_stops_the_answer() {
    let provider = hanging();
    let mut harness = busy(&provider);
    queue(&mut harness, "Then fade it out");
    harness.get_by_label("New chat").click();
    harness.run_steps(3);
    assert!(harness.state().chat.queued().is_none());
    assert!(harness.state().chat.controller().conversation().is_empty());
    settle(&mut harness, idle);
    assert_eq!(provider.requests().len(), 1);
}

#[test]
fn pictures_travel_with_the_waiting_message() {
    let provider = slow_then_quick();
    let mut harness = busy(&provider);
    harness.state_mut().chat.attach(ImageData::png(vec![7]));
    queue(&mut harness, "Use this one");
    assert_eq!(harness.state().chat.queued().unwrap().images.len(), 1);
    assert_eq!(harness.query_all_by_label("Remove picture").count(), 0);
    settle(&mut harness, |state| {
        idle(state) && state.chat.controller().conversation().messages().len() == 4
    });
    let requests = provider.requests();
    let sent = &requests[1].messages.last().unwrap().images;
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].data, vec![7]);
}

#[test]
fn the_line_under_the_box_says_working_until_the_ai_begins_to_change_the_file() {
    // Talking, or only looking, is not editing.
    let provider = hanging();
    let mut harness = busy(&provider);
    assert!(harness.query_by_label("Working…").is_some());
    assert!(harness.query_by_label_contains("Editing").is_none());
    harness.get_by_label("Stop").click();
    settle(&mut harness, idle);
    assert!(harness.query_by_label("Working…").is_none());

    // Once an edit has begun it names the artboard.
    let editing = ScriptedProvider::with_scripts(
        "anthropic",
        vec![vec![
            Step::text("Working on it"),
            Step::Event(ChatEvent::ToolCallStarted {
                id: "c1".into(),
                name: "apply_edits".into(),
                input: serde_json::json!({}),
            }),
            Step::WaitForStop,
        ]],
    );
    let mut harness = busy(&editing);
    assert!(harness.query_by_label("Editing “Launch”").is_some());
    assert!(harness.query_by_label("Working…").is_none());
    harness.get_by_label("Stop").click();
    settle(&mut harness, idle);
    assert!(harness.query_by_label("Editing “Launch”").is_none());
}

#[test]
fn the_keys_under_the_box_are_shown_in_an_empty_chat_only() {
    let provider = ScriptedProvider::new("anthropic", vec![Step::text("Hi.")]);
    let mut harness = harness(
        ready(&["anthropic"]).with_provider(provider),
        Arc::default(),
    );
    assert!(
        harness
            .query_by_label_contains("Shift+Enter for a new line")
            .is_some()
    );
    type_message(&mut harness, "Hello");
    harness.key_press(Key::Enter);
    settle(&mut harness, |state| {
        idle(state) && !state.chat.controller().conversation().is_empty()
    });
    assert!(
        harness
            .query_by_label_contains("Shift+Enter for a new line")
            .is_none()
    );
}

#[test]
fn a_short_panel_drops_the_line_under_the_box_before_the_conversation_shrinks() {
    let provider = hanging();
    let mut harness = harness_sized(
        ready(&["anthropic"]).with_provider(provider.clone()),
        Arc::default(),
        vec2(280.0, 260.0),
    );
    type_message(&mut harness, "Make it bounce");
    harness.key_press(Key::Enter);
    settle(&mut harness, |state| state.chat.controller().is_busy());
    harness.run_steps(2);
    assert!(
        harness.query_by_label("Working…").is_none(),
        "no room for it"
    );
}

#[test]
fn enter_command_enter_and_blank_enter() {
    let provider = ScriptedProvider::new("anthropic", vec![Step::text("Done.")]);
    let mut harness = harness(
        ready(&["anthropic"]).with_provider(provider.clone()),
        Arc::default(),
    );
    // Blank: nothing goes.
    type_message(&mut harness, "   ");
    harness.key_press(Key::Enter);
    harness.run_steps(2);
    assert!(provider.requests().is_empty());

    // Shift+Enter is a new line, not a send.
    harness.get_by_label("Message").type_text("one");
    harness.key_press_modifiers(Modifiers::SHIFT, Key::Enter);
    harness.run_steps(2);
    assert!(provider.requests().is_empty());

    // ⌘Enter sends.
    harness.key_press_modifiers(Modifiers::COMMAND, Key::Enter);
    settle(&mut harness, |state| {
        idle(state) && !state.chat.controller().conversation().is_empty()
    });
    assert_eq!(provider.requests().len(), 1);
    assert_eq!(provider.requests()[0].messages[0].text, "one");
}

#[test]
fn enter_while_an_input_method_composes_neither_sends_nor_breaks_the_line() {
    let provider = ScriptedProvider::new("anthropic", vec![Step::text("Done.")]);
    let mut harness = harness(
        ready(&["anthropic"]).with_provider(provider.clone()),
        Arc::default(),
    );
    type_message(&mut harness, "hello ");
    harness.event(Event::Ime(ImeEvent::Preedit {
        text: "ne".into(),
        active_range_chars: None,
    }));
    harness.run_steps(2);
    // Enter chooses the candidate: it belongs to the input method.
    harness.key_press(Key::Enter);
    harness.run_steps(2);
    assert!(provider.requests().is_empty(), "no send during composing");
    assert!(!draft(&mut harness).contains('\n'), "no new line either");

    harness.event(Event::Ime(ImeEvent::Preedit {
        text: String::new(),
        active_range_chars: None,
    }));
    harness.event(Event::Ime(ImeEvent::Commit("né".into())));
    harness.run_steps(2);
    harness.key_press(Key::Enter);
    settle(&mut harness, |state| {
        idle(state) && !state.chat.controller().conversation().is_empty()
    });
    assert_eq!(provider.requests().len(), 1);
    assert!(provider.requests()[0].messages[0].text.contains("né"));
}

#[test]
fn a_message_that_cannot_be_sent_goes_back_in_the_box_with_its_pictures() {
    let provider = hanging();
    let mut harness = busy(&provider);
    harness.state_mut().chat.attach(ImageData::png(vec![3]));
    let State {
        chat,
        tools,
        artboard,
        ..
    } = harness.state_mut();
    let selection = [];
    let inputs = ChatInputs {
        tools,
        mcp_url: None,
        focus: Focus {
            artboard: Some(artboard),
            selection: &selection,
            time_ms: None,
        },
        dialogs: None,
        agents: None,
        keyboard_elsewhere: false,
    };
    assert_eq!(chat.send("Again", &inputs), Err(SendError::Busy));
    harness.run_steps(2);
    assert_eq!(draft(&mut harness), "Again", "the text is back in the box");
    assert_eq!(
        harness.query_all_by_label("Remove picture").count(),
        1,
        "the picture is still attached"
    );
    assert!(
        harness
            .query_by_label_contains("ait for the answer")
            .is_some(),
        "and a note says why"
    );
}
