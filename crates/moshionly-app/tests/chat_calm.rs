//! The chat is calm too: the person's own message, the model sheet and the
//! selection chip are grey, not blue. These tests read back the colours a
//! frame was painted in.

mod chat_support;
mod painted;

use std::sync::Arc;

use egui::vec2;
use egui_kittest::{
    Harness,
    kittest::{NodeT as _, Queryable as _},
};
use moshionly_ai::{AiSettings, MemoryKeyStore, ModelInfo, ProviderRegistry};
use moshionly_app::chat::testing::{
    ScriptedProvider, ScriptedSource, Step, offering_effort, statuses,
};
use moshionly_app::chat::{Chat, ModelList};
use moshionly_app::theme::{Theme, Tone, icons};
use moshionly_core::NodeType;

use chat_support::{State, harness_sized, harness_with, idle, ready, settle, type_message};
use painted::{is_accent_blue, painted_lines, painted_rects, painted_text};

/// The chat is drawn in the dark theme, which a window with no word from
/// the system gets.
fn theme() -> &'static Theme {
    Theme::dark()
}

#[test]
fn the_persons_own_message_sits_on_a_grey_bubble() {
    let provider = ScriptedProvider::new("anthropic", vec![Step::text("An answer.")]);
    let mut harness = harness_sized(
        ready(&["anthropic"]).with_provider(provider),
        Arc::default(),
        vec2(320.0, 700.0),
    );
    type_message(&mut harness, "Fade it in");
    harness.key_press(egui::Key::Enter);
    settle(&mut harness, |state| {
        idle(state) && state.chat.controller().conversation().messages().len() >= 2
    });
    // The words appear twice: as the chat's title, and in the message.
    let rects = painted_rects(harness.output());
    let bubble = painted_text(harness.output())
        .into_iter()
        .filter(|text| text.text == "Fade it in")
        .find_map(|words| {
            rects
                .iter()
                .find(|p| p.fill == theme().color.well && p.rect.contains(words.pos))
        })
        .expect("the message has a bubble of the grey well");
    assert!(bubble.rect.width() < 320.0, "a bubble, not the whole row");
    let blue: Vec<_> = painted_rects(harness.output())
        .into_iter()
        .filter(|p| is_accent_blue(p.fill, theme()))
        .collect();
    assert!(blue.is_empty(), "blue in the chat: {blue:?}");
}

/// The model sheet open on Sonnet, with the thinking levels offered.
fn open_sheet() -> Harness<'static, State> {
    let ready = offering_effort(statuses(&["anthropic"]), &["anthropic"]);
    let provider = ScriptedProvider::new("anthropic", vec![Step::text("Done.")]).with_models(vec![
        ModelInfo::new("claude-opus-5-5", "Claude Opus 5.5"),
        ModelInfo::new("claude-sonnet-5-5", "Claude Sonnet 5.5"),
    ]);
    let registry = ProviderRegistry::new(AiSettings::default(), Arc::new(MemoryKeyStore::new()));
    let chat = Chat::with_source(
        registry,
        Arc::new(ScriptedSource::new(ready).with_provider(provider)),
        None,
    );
    let mut harness = harness_with(chat, vec2(320.0, 700.0));
    harness
        .state_mut()
        .chat
        .controller_mut()
        .select("anthropic", Some("claude-sonnet-5-5".into()));
    settle(&mut harness, |state| {
        matches!(
            state.chat.controller().models("anthropic"),
            Some(ModelList::Loaded(_))
        )
    });
    harness.get_by_label_contains("Model: ").click();
    harness.run_steps(3);
    harness.get_by_label("Thinking level High").click();
    harness.run_steps(3);
    harness
}

#[test]
fn the_model_sheet_marks_the_current_model_and_level_in_grey() {
    let harness = open_sheet();
    let c = &theme().color;
    // The check beside the model in use is in the normal text colour.
    let checks: Vec<_> = painted_text(harness.output())
        .into_iter()
        .filter(|text| text.text == icons::CHECK)
        .collect();
    assert!(!checks.is_empty(), "the model in use has a check");
    assert!(checks.iter().all(|text| text.color == c.text), "{checks:?}");
    // The chosen thinking level is a grey tile with an outline a step up.
    let chosen: Vec<_> = painted_rects(harness.output())
        .into_iter()
        .filter(|p| p.fill == c.selected)
        .collect();
    assert_eq!(chosen.len(), 1, "one level is chosen");
    assert_eq!(chosen[0].stroke.color, c.border_strong);
    // Nothing in the sheet is blue.
    let blue: Vec<_> = painted_rects(harness.output())
        .into_iter()
        .filter(|p| is_accent_blue(p.fill, theme()))
        .collect();
    assert!(blue.is_empty(), "blue in the sheet: {blue:?}");
    assert!(
        painted_text(harness.output())
            .iter()
            .all(|text| !is_accent_blue(text.color, theme())),
        "blue text in the sheet"
    );
}

#[test]
fn the_selection_chip_is_grey() {
    let source = ready(&["claude-code"]).with_provider(ScriptedProvider::new(
        "claude-code",
        vec![Step::text("Done.")],
    ));
    let mut harness = harness_sized(source, Arc::default(), vec2(320.0, 700.0));
    // One layer on the artboard, selected.
    let state = harness.state_mut();
    let session = state.tools.session().clone();
    let document = session.document();
    let node = moshionly_core::build::default_layer(NodeType::Rect).unwrap();
    let (id, edits) = moshionly_core::build::add_layer(&document, &state.artboard, node).unwrap();
    session
        .apply(moshionly_agent::Origin::User, "Add a layer", &edits)
        .unwrap();
    state.selection = vec![id];
    harness.run_steps(3);
    let chip = harness
        .get_by_label_contains("Selection: ")
        .accesskit_node()
        .label()
        .is_some();
    assert!(chip);
    let grey = theme().color.tone(Tone::Neutral);
    assert!(
        painted_rects(harness.output())
            .iter()
            .any(|p| p.fill == grey.soft && p.stroke.color == grey.outline),
        "the chip is the neutral tone"
    );
    assert!(
        painted_rects(harness.output())
            .iter()
            .all(|p| !is_accent_blue(p.fill, theme())),
        "blue beside the message box"
    );
}

#[test]
fn the_working_spinner_is_grey() {
    let provider = ScriptedProvider::new(
        "anthropic",
        vec![
            Step::Pause(std::time::Duration::from_millis(600)),
            Step::text("Done."),
        ],
    );
    let mut harness = harness_sized(
        ready(&["anthropic"]).with_provider(provider),
        Arc::default(),
        vec2(320.0, 700.0),
    );
    type_message(&mut harness, "Fade it in");
    harness.key_press(egui::Key::Enter);
    settle(&mut harness, |state| state.chat.controller().is_busy());
    harness.run_steps(3);
    let c = &theme().color;
    // A spinner is an arc 3 points thick, in a box of 12.
    let spinners: Vec<_> = painted_lines(harness.output())
        .into_iter()
        .filter(|line| line.width == 3.0)
        .collect();
    assert!(!spinners.is_empty(), "the chat shows that it is working");
    assert!(
        spinners.iter().all(|line| line.color == c.text_secondary),
        "{spinners:?}"
    );
}

#[test]
fn the_starter_cards_have_the_ai_colour_sparkle_not_the_accent() {
    let harness = harness_sized(
        ready(&["anthropic"]).with_provider(ScriptedProvider::new("anthropic", Vec::new())),
        Arc::default(),
        vec2(320.0, 700.0),
    );
    let sparkles: Vec<_> = painted_text(harness.output())
        .into_iter()
        .filter(|text| text.text == icons::SPARKLE)
        .collect();
    assert!(!sparkles.is_empty(), "the welcome offers things to try");
    assert!(
        sparkles
            .iter()
            .all(|text| text.color == theme().color.ai_text),
        "{sparkles:?}"
    );
}

#[test]
fn a_switch_that_is_on_is_a_solid_grey_track() {
    let source = ready(&["claude-code"]).with_provider(ScriptedProvider::new(
        "claude-code",
        vec![Step::text("Done.")],
    ));
    // Wide enough for the settings window.
    let mut harness = chat_support::harness(source, Arc::default());
    harness.get_by_label("More").click();
    harness.run_steps(3);
    harness.get_by_label("AI settings…").click();
    harness.run_steps(6);
    assert!(harness.state().chat.is_settings_open());
    let c = &theme().color;
    // Every AI that is offered in the chat has a switch, 28 by 16, on.
    let switches: Vec<_> = painted_rects(harness.output())
        .into_iter()
        .filter(|p| p.rect.size() == vec2(28.0, 16.0))
        .collect();
    assert!(!switches.is_empty(), "the settings list the AIs");
    let grey = c.tone(Tone::Neutral).solid;
    assert!(
        switches.iter().any(|p| p.fill == grey),
        "no switch is on: {switches:?}"
    );
    assert!(
        switches.iter().all(|p| !is_accent_blue(p.fill, theme())),
        "{switches:?}"
    );
}
