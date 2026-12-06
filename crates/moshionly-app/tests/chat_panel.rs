//! Drives the AI chat panel the way a person would, without a window:
//! typing, sending with Enter, stopping an answer, choosing an AI, the
//! settings and their keys, and the buttons under an error.
//!
//! Providers are scripted stand-ins and keys live in memory, so nothing
//! reaches a real AI and the system's keychain is never touched.

mod chat_support;

use std::sync::Arc;
use std::time::Duration;

use egui::{Key, Modifiers, vec2};
use egui_kittest::kittest::Queryable as _;
use moshionly_ai::{
    ChatEvent, ErrorKind, ImageData, KeyStore as _, MemoryKeyStore, ModelInfo, ReadyState,
    StopReason,
};
use moshionly_app::chat::testing::{ScriptedProvider, ScriptedSource, Step, status};
use moshionly_app::chat::{AnswerState, KeyNote, MAX_ATTACHMENTS};

use chat_support::{DIALOG_FRAMES, harness, harness_sized, idle, ready, settle, type_message};

#[test]
fn enter_sends_and_shift_enter_starts_a_new_line() {
    let provider = ScriptedProvider::new("anthropic", vec![Step::text("On it.")]);
    let mut harness = harness(
        ready(&["anthropic"]).with_provider(provider.clone()),
        Arc::default(),
    );
    type_message(&mut harness, "Fade in");
    harness.key_press_modifiers(Modifiers::SHIFT, Key::Enter);
    harness.run_steps(1);
    harness.get_by_label("Message").type_text("the title");
    harness.run_steps(1);
    assert!(provider.requests().is_empty(), "Shift+Enter must not send");

    harness.key_press(Key::Enter);
    settle(&mut harness, |state| {
        idle(state) && !state.chat.controller().conversation().is_empty()
    });
    let requests = provider.requests();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].messages[0].text, "Fade in\nthe title");
    let answer = harness.state().chat.controller().conversation().messages()[1].clone();
    assert_eq!(answer.text(), "On it.");
    assert!(
        harness.query_by_label("On it.").is_some(),
        "the answer is shown"
    );
}

#[test]
fn the_next_message_can_be_typed_as_soon_as_the_answer_is_in() {
    let provider = ScriptedProvider::new("anthropic", vec![Step::text("On it.")]);
    let mut harness = harness(
        ready(&["anthropic"]).with_provider(provider.clone()),
        Arc::default(),
    );
    type_message(&mut harness, "Fade in");
    harness.key_press(Key::Enter);
    settle(&mut harness, |state| {
        idle(state) && state.chat.controller().conversation().messages().len() == 2
    });
    assert!(harness.get_by_label("Message").is_focused());

    // No click: the text goes straight into the box, and Enter sends it.
    harness.get_by_label("Message").type_text("Then move it");
    harness.run_steps(1);
    harness.key_press(Key::Enter);
    settle(&mut harness, |state| {
        idle(state) && state.chat.controller().conversation().messages().len() == 4
    });
    let requests = provider.requests();
    assert_eq!(requests.len(), 2);
    assert_eq!(requests[1].messages.last().unwrap().text, "Then move it");
}

#[test]
fn the_composer_leaves_the_keyboard_alone_after_a_click_elsewhere() {
    let provider = ScriptedProvider::new(
        "anthropic",
        vec![Step::text("Working on it"), Step::WaitForStop],
    );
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

    // The person clicks elsewhere while the answer arrives, then stops it.
    let blank = harness.get_by_label("Working on it").rect().left_bottom() + vec2(0.0, 120.0);
    for pressed in [true, false] {
        harness.event(egui::Event::PointerButton {
            pos: blank,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Modifiers::default(),
        });
    }
    harness.run_steps(1);
    harness.get_by_label("Stop").click();
    settle(&mut harness, idle);
    assert!(!harness.get_by_label("Message").is_focused());
}

#[test]
fn the_box_keeps_the_keyboard_while_the_answer_arrives_and_after() {
    let provider = ScriptedProvider::new(
        "anthropic",
        vec![
            Step::text("Working on it"),
            Step::Pause(Duration::from_millis(300)),
        ],
    );
    let mut harness = harness(
        ready(&["anthropic"]).with_provider(provider.clone()),
        Arc::default(),
    );
    type_message(&mut harness, "Make it bounce");
    harness.key_press(Key::Enter);
    settle(&mut harness, |state| {
        state.chat.controller().conversation().messages().len() == 2
            && state.chat.controller().is_busy()
    });
    // The box was not taken away: it has the keyboard and takes text.
    assert!(harness.get_by_label("Message").is_focused());
    harness.get_by_label("Message").type_text("and then fade");
    harness.run_steps(2);
    assert_eq!(
        harness.state_mut().chat.draft_mut().as_str(),
        "and then fade"
    );

    settle(&mut harness, |state| {
        state.chat.controller().conversation().messages()[1].text() == "Working on it"
            && idle(state)
    });
    assert!(harness.get_by_label("Message").is_focused());
    assert_eq!(
        harness.state_mut().chat.draft_mut().as_str(),
        "and then fade"
    );
}

#[test]
fn stop_ends_a_running_answer() {
    let provider = ScriptedProvider::new(
        "anthropic",
        vec![Step::text("Working on it"), Step::WaitForStop],
    );
    let mut harness = harness(
        ready(&["anthropic"]).with_provider(provider.clone()),
        Arc::default(),
    );
    type_message(&mut harness, "Make it bounce");
    harness.key_press(Key::Enter);
    settle(&mut harness, |state| {
        state.chat.controller().conversation().messages().len() == 2
            && state.chat.controller().conversation().messages()[1].text() == "Working on it"
    });
    assert!(harness.state().chat.controller().is_busy());
    assert!(
        harness.query_by_label("Send").is_none(),
        "Stop takes its place"
    );

    harness.get_by_label("Stop").click();
    settle(&mut harness, idle);
    let answer = &harness.state().chat.controller().conversation().messages()[1];
    assert_eq!(answer.state, AnswerState::Finished(StopReason::Cancelled));
    assert!(provider.was_stopped());
    assert!(harness.query_by_label("Send").is_some());
    assert!(harness.query_by_label("Stop").is_none());
}

#[test]
fn a_starter_fills_the_box_and_waits_for_enter() {
    let provider = ScriptedProvider::new("anthropic", vec![Step::text("It holds one artboard.")]);
    let mut harness = harness(
        ready(&["anthropic"]).with_provider(provider.clone()),
        Arc::default(),
    );
    harness
        .get_by_label("Describe what is on this scene")
        .click();
    harness.run_steps(3);
    // Nothing was sent: the text is in the box, which has the keyboard.
    assert!(provider.requests().is_empty());
    assert_eq!(
        harness.state_mut().chat.draft_mut().as_str(),
        "Describe what is on this scene"
    );
    assert!(harness.get_by_label("Message").is_focused());

    harness.key_press(Key::Enter);
    settle(&mut harness, |state| {
        idle(state) && !state.chat.controller().conversation().is_empty()
    });
    assert_eq!(
        provider.requests()[0].messages[0].text,
        "Describe what is on this scene"
    );
    // The system prompt carries the guide and what the person looks at.
    let prompt = provider.requests()[0].system_prompt.clone().unwrap();
    assert!(prompt.contains("Launch"), "{prompt}");
}

#[test]
fn tool_chips_open_to_show_the_call() {
    let provider = ScriptedProvider::new(
        "anthropic",
        vec![
            Step::call("t1", "get_overview", serde_json::json!({})),
            Step::text("Done."),
        ],
    );
    let mut harness = harness(
        ready(&["anthropic"]).with_provider(provider),
        Arc::default(),
    );
    type_message(&mut harness, "What is here?");
    harness.key_press(Key::Enter);
    settle(&mut harness, |state| {
        idle(state) && !state.chat.controller().conversation().is_empty()
    });
    assert!(harness.query_by_label("get_overview").is_none());
    harness.get_by_label_contains("Overview").click();
    harness.run_steps(2);
    assert!(
        harness.query_by_label("get_overview").is_some(),
        "the tool's name shows"
    );
}

#[test]
fn an_error_offers_settings_and_another_try() {
    let provider = ScriptedProvider::with_scripts(
        "claude-code",
        vec![
            vec![Step::Event(ChatEvent::Error {
                message: "not signed in: please sign in".into(),
                kind: ErrorKind::NotSignedIn,
            })],
            vec![Step::text("Signed in now.")],
        ],
    );
    let mut harness = harness(
        ready(&["claude-code"]).with_provider(provider.clone()),
        Arc::default(),
    );
    type_message(&mut harness, "Fade the title in");
    harness.key_press(Key::Enter);
    settle(&mut harness, |state| {
        idle(state) && !state.chat.controller().conversation().is_empty()
    });
    assert!(
        harness.query_by_label_contains("run claude once").is_some(),
        "the way forward is shown"
    );

    // Signed out: the way forward is to reconnect, which opens the settings.
    harness.get_by_label("Reconnect").click();
    harness.run_steps(DIALOG_FRAMES);
    assert!(harness.state().chat.is_settings_open());
    harness.get_by_label("Done").click();
    harness.run_steps(2);
    assert!(!harness.state().chat.is_settings_open());

    harness.get_by_label("Try again").click();
    settle(&mut harness, |state| {
        idle(state)
            && state.chat.controller().conversation().messages()[1].text() == "Signed in now."
    });
    assert_eq!(provider.requests().len(), 2);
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
fn an_answer_with_nothing_in_it_says_so_and_offers_another_try() {
    // A model that finishes at once, without a word.
    let provider = ScriptedProvider::new("anthropic", Vec::new());
    let mut harness = harness(
        ready(&["anthropic"]).with_provider(provider.clone()),
        Arc::default(),
    );
    type_message(&mut harness, "Fade the title in");
    harness.key_press(Key::Enter);
    settle(&mut harness, |state| {
        idle(state) && !state.chat.controller().conversation().is_empty()
    });
    assert!(
        harness
            .query_by_label("Anthropic finished without a reply")
            .is_some(),
        "the empty answer is shown"
    );

    harness.get_by_label("Try again").click();
    settle(&mut harness, |state| {
        idle(state) && provider.requests().len() == 2
    });
    let messages = harness.state().chat.controller().conversation().messages();
    assert_eq!(messages.len(), 2, "the message was sent again, not added");
    assert_eq!(messages[0].text(), "Fade the title in");
}

#[test]
fn every_attached_picture_can_be_seen_and_removed() {
    let provider = ScriptedProvider::new("anthropic", vec![Step::text("Nice.")]);
    // The panel at its usual width, where four pictures fit in a row.
    let mut harness = harness_sized(
        ready(&["anthropic"]).with_provider(provider.clone()),
        Arc::default(),
        vec2(320.0, 720.0),
    );
    for shade in 0..6 {
        harness.state_mut().chat.attach(ImageData::png(vec![shade]));
    }
    harness.run_steps(2);
    let removes = harness.query_all_by_label("Remove picture").count();
    assert_eq!(removes, 6, "every picture has its remove button");

    // The last one, on the second row, can be removed.
    harness
        .query_all_by_label("Remove picture")
        .last()
        .unwrap()
        .click();
    harness.run_steps(2);
    assert_eq!(harness.query_all_by_label("Remove picture").count(), 5);

    // A message carries eight at most; the rest are refused with a note.
    for shade in 10..15 {
        harness.state_mut().chat.attach(ImageData::png(vec![shade]));
    }
    harness.run_steps(2);
    assert_eq!(
        harness.query_all_by_label("Remove picture").count(),
        MAX_ATTACHMENTS
    );
    assert!(
        harness
            .query_by_label_contains("up to 8 pictures")
            .is_some(),
        "the limit is explained"
    );

    harness.get_by_label("Send").click();
    settle(&mut harness, |state| {
        idle(state) && !state.chat.controller().conversation().is_empty()
    });
    let images: Vec<Vec<u8>> = provider.requests()[0].messages[0]
        .images
        .iter()
        .map(|image| image.data.clone())
        .collect();
    let expected: Vec<Vec<u8>> = [0, 1, 2, 3, 4, 10, 11, 12]
        .into_iter()
        .map(|shade| vec![shade])
        .collect();
    assert_eq!(images, expected, "the pictures in sight are the ones sent");
}

#[test]
fn an_error_keeps_the_advice_of_the_ai_that_failed() {
    let provider = ScriptedProvider::new(
        "claude-code",
        vec![Step::Event(ChatEvent::Error {
            message: "not signed in".into(),
            kind: ErrorKind::NotSignedIn,
        })],
    );
    let source = ready(&["claude-code", "codex"])
        .with_provider(provider)
        .with_provider(ScriptedProvider::new("codex", Vec::new()));
    let mut harness = harness(source, Arc::default());
    type_message(&mut harness, "Fade the title in");
    harness.key_press(Key::Enter);
    settle(&mut harness, |state| {
        idle(state) && !state.chat.controller().conversation().is_empty()
    });
    assert!(harness.query_by_label_contains("run claude once").is_some());

    // Switching to another AI to carry on leaves the advice as it was.
    harness
        .state_mut()
        .chat
        .controller_mut()
        .select_provider("codex");
    harness.run_steps(2);
    assert!(
        harness.query_by_label_contains("run claude once").is_some(),
        "still how to sign in to Claude Code"
    );
    assert!(harness.query_by_label_contains("codex login").is_none());
}

#[test]
fn with_no_ai_ready_the_panel_says_so_and_the_settings_open_only_when_asked_for() {
    let mut harness = harness(ready(&[]), Arc::default());
    harness.run_steps(4);
    assert!(harness.query_by_label("Connect an AI to start").is_some());
    assert!(
        !harness.state().chat.is_settings_open(),
        "nothing opens the settings by itself"
    );
    assert!(harness.query_by_label("Done").is_none());
    harness.run_steps(20);
    assert!(!harness.state().chat.is_settings_open());
    // Both the panel and the box offer it: send becomes "Set up AI".
    assert_eq!(harness.query_all_by_label("Set up AI").count(), 2);
    harness
        .query_all_by_label("Set up AI")
        .next()
        .unwrap()
        .click();
    harness.run_steps(DIALOG_FRAMES);
    assert!(harness.state().chat.is_settings_open());
    harness.get_by_label("Done").click();
    harness.run_steps(2);
    assert!(!harness.state().chat.is_settings_open());
}

#[test]
fn a_key_press_opens_the_settings_only_from_the_button_that_has_the_keyboard() {
    let mut harness = harness(ready(&[]), Arc::default());
    harness.run_steps(4);
    // Keys with nothing focused reach no button.
    for key in [Key::Enter, Key::Space] {
        harness.key_press(key);
        harness.run_steps(3);
        assert!(!harness.state().chat.is_settings_open(), "{key:?}");
    }
    // Enter on the focused button does open them.
    harness
        .query_all_by_label("Set up AI")
        .next()
        .unwrap()
        .focus();
    harness.run_steps(2);
    assert!(!harness.state().chat.is_settings_open(), "focus alone");
    harness.key_press(Key::Enter);
    harness.run_steps(3);
    assert!(harness.state().chat.is_settings_open());
}

#[test]
fn a_key_typed_in_the_settings_goes_to_the_key_store_and_is_not_kept() {
    const KEY: &str = "sk-ant-test-0123456789abcdefghij";
    let keys = Arc::new(MemoryKeyStore::new());
    let source = ScriptedSource::new(vec![
        status("claude-code", ReadyState::Ready, "Ready.").unwrap(),
        status("anthropic", ReadyState::MissingKey, "Add a key.").unwrap(),
    ]);
    let mut harness = harness(source, Arc::clone(&keys));
    harness.state_mut().chat.open_settings();
    harness.run_steps(DIALOG_FRAMES);
    harness.get_by_label("Anthropic: needs a key").click();
    harness.run_steps(DIALOG_FRAMES);

    harness.get_by_label("API key").click();
    harness.run_steps(1);
    harness.get_by_label("API key").type_text(KEY);
    harness.run_steps(1);
    harness.get_by_label("Save").click();
    settle(&mut harness, |state| {
        state.chat.controller().key_note("anthropic") == Some(&KeyNote::Saved)
    });
    assert_eq!(keys.get("anthropic").unwrap().unwrap().expose(), KEY);
    settle(&mut harness, |state| {
        state
            .chat
            .controller()
            .status("anthropic")
            .unwrap()
            .key_stored
    });

    // The key is not in the field, nor anywhere else on screen.
    let field = harness.get_by_label("API key");
    assert!(field.value().is_none_or(|value| value.is_empty()));
    assert!(harness.query_by_label_contains(KEY).is_none());

    harness.get_by_label("Remove").click();
    settle(&mut harness, |state| {
        state.chat.controller().key_note("anthropic") == Some(&KeyNote::Removed)
    });
    assert!(keys.get("anthropic").unwrap().is_none());
}

#[test]
fn turning_a_provider_off_saves_it_in_the_settings() {
    let source = ready(&["claude-code", "anthropic"])
        .with_provider(ScriptedProvider::new("claude-code", Vec::new()))
        .with_provider(ScriptedProvider::new("anthropic", Vec::new()));
    let mut harness = harness(source, Arc::default());
    assert_eq!(
        harness
            .state()
            .chat
            .controller()
            .selected()
            .unwrap()
            .info
            .id,
        "claude-code"
    );
    harness.state_mut().chat.open_settings();
    harness.run_steps(DIALOG_FRAMES);
    harness
        .get_by_label("Offer Claude Code in the chat")
        .click();
    settle(&mut harness, |state| {
        state
            .chat
            .controller()
            .selected()
            .is_some_and(|s| s.info.id == "anthropic")
    });
    assert!(
        !harness
            .state()
            .chat
            .controller()
            .settings()
            .is_enabled("claude-code")
    );
}

#[test]
fn the_model_button_switches_the_ai_and_its_model() {
    let source = ready(&["claude-code", "anthropic"])
        .with_provider(ScriptedProvider::new("claude-code", Vec::new()))
        .with_provider(
            ScriptedProvider::new("anthropic", Vec::new()).with_models(vec![
                ModelInfo::new("claude-opus-5-5", "Opus"),
                ModelInfo::new("claude-sonnet-5-5", "Sonnet"),
            ]),
        );
    let mut harness = harness(source, Arc::default());
    harness.get_by_label_contains("Model: Claude Code").click();
    harness.run_steps(2);
    settle(&mut harness, |state| {
        matches!(
            state.chat.controller().models("anthropic"),
            Some(moshionly_app::chat::ModelList::Loaded(_))
        )
    });
    harness.get_by_label_contains("Sonnet, Anthropic").click();
    settle(&mut harness, |state| {
        state
            .chat
            .controller()
            .selected()
            .is_some_and(|s| s.info.id == "anthropic")
    });
    let settings = harness.state().chat.controller().settings();
    assert_eq!(settings.default_provider(), Some("anthropic"));
    assert_eq!(
        settings.provider("anthropic").model(),
        Some("claude-sonnet-5-5")
    );
    assert!(
        harness
            .query_by_label("Model: Anthropic Sonnet. Change")
            .is_some()
    );
}

#[test]
fn new_chat_starts_over_and_the_panel_has_no_close_button() {
    let provider = ScriptedProvider::new("anthropic", vec![Step::text("Hello.")]);
    let mut harness = harness(
        ready(&["anthropic"]).with_provider(provider),
        Arc::default(),
    );
    assert!(harness.query_by_label("Close chat").is_none());
    type_message(&mut harness, "Hi");
    harness.key_press(Key::Enter);
    settle(&mut harness, |state| {
        idle(state) && !state.chat.controller().conversation().is_empty()
    });
    harness.get_by_label("New chat").click();
    harness.run_steps(2);
    assert!(harness.state().chat.controller().conversation().is_empty());
    assert!(!harness.state().closed);
    assert!(!harness.state().changed);
}
