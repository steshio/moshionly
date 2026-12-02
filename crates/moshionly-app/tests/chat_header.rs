//! The line at the top of the chat, the light for agents, the banner that
//! says an AI cannot edit yet, the selection chip and copying the chat.

mod chat_support;

use std::sync::Arc;

use egui::{Key, vec2};
use egui_kittest::{
    Harness,
    kittest::{NodeT as _, Queryable as _},
};
use moshionly_agent::Origin;
use moshionly_app::chat::testing::{ScriptedProvider, ScriptedSource, Step};
use moshionly_app::chat::{AgentLight, copy_text};
use moshionly_core::NodeType;

use chat_support::{State, harness, harness_sized, idle, ready, settle, type_message};

/// The words of the title, which is the heading of the header. The empty
/// chat has a heading of its own, which is left out.
fn headings(harness: &Harness<'static, State>) -> Vec<String> {
    harness
        .query_all_by_role(egui::accesskit::Role::Heading)
        .filter_map(|node| node.accesskit_node().label())
        .filter(|label| label != "Design with AI" && label != "Connect an AI to start")
        .collect()
}

fn with_claude() -> ScriptedSource {
    ready(&["claude-code"]).with_provider(ScriptedProvider::new(
        "claude-code",
        vec![Step::text("Done.")],
    ))
}

const RUNNING: &str = "Agents can connect";
const OFF: &str = "Agents cannot connect: turned off";
const BUSY: &str = "Agents cannot connect: port 47821 is busy";

fn agents(harness: &mut Harness<'static, State>, light: AgentLight, headline: &str) {
    harness.state_mut().agents = Some((light, headline.to_owned()));
    harness.run_steps(2);
}

#[test]
fn the_title_is_new_chat_until_the_first_message_then_its_first_words() {
    let mut harness = harness_sized(with_claude(), Arc::default(), vec2(320.0, 700.0));
    assert_eq!(headings(&harness), ["New chat"]);
    type_message(
        &mut harness,
        "Design a focus timer app and animate it as a launch video",
    );
    harness.key_press(Key::Enter);
    settle(&mut harness, |state| {
        idle(state) && !state.chat.controller().conversation().is_empty()
    });
    let title = headings(&harness);
    assert_eq!(title.len(), 1);
    assert!(title[0].starts_with("Design a focus timer app and animate"));
    assert!(
        title[0].ends_with('…') && title[0].chars().count() <= 41,
        "{title:?}"
    );
    // A short first message is the whole title.
    harness.get_by_label("New chat").click();
    harness.run_steps(2);
    assert_eq!(headings(&harness), ["New chat"]);
    type_message(&mut harness, "Fade the title in");
    harness.key_press(Key::Enter);
    settle(&mut harness, |state| {
        idle(state) && !state.chat.controller().conversation().is_empty()
    });
    assert_eq!(headings(&harness), ["Fade the title in"]);
}

#[test]
fn new_chat_works_only_when_there_is_something_to_clear() {
    let mut harness = harness_sized(with_claude(), Arc::default(), vec2(320.0, 700.0));
    let button = harness
        .query_all_by_label("New chat")
        .find(|node| node.accesskit_node().role() == egui::accesskit::Role::Button)
        .expect("a New chat button");
    assert!(button.accesskit_node().is_disabled());
    type_message(&mut harness, "Hello");
    harness.key_press(Key::Enter);
    settle(&mut harness, |state| {
        idle(state) && !state.chat.controller().conversation().is_empty()
    });
    let button = harness
        .query_all_by_label("New chat")
        .find(|node| node.accesskit_node().role() == egui::accesskit::Role::Button)
        .unwrap();
    assert!(!button.accesskit_node().is_disabled());
}

#[test]
fn the_title_goes_first_when_the_panel_is_narrow_and_the_word_agents_from_300() {
    for (width, title, word) in [
        (200.0, false, false),
        (232.0, false, false),
        (240.0, true, false),
        (280.0, true, false),
        (299.0, true, false),
        (300.0, true, true),
        (320.0, true, true),
    ] {
        // The test window insets the panel by eight points on each side.
        let mut harness = harness_sized(with_claude(), Arc::default(), vec2(width + 16.0, 700.0));
        agents(&mut harness, AgentLight::Running, RUNNING);
        assert_eq!(
            headings(&harness).contains(&"New chat".to_owned()),
            title,
            "the title at {width}"
        );
        // The button is there at every width, by its name.
        let chip = harness.get_by_label("Connect an agent. Agents can connect");
        // With the word it is wider than the icon and the light alone.
        let wide = chip.rect().width() > 40.0;
        assert_eq!(wide, word, "the word at {width}");
        // Nothing runs off the panel's right edge.
        assert!(chip.rect().right() <= width + 8.0, "{width}");
    }
}

#[test]
fn the_agents_light_has_a_name_for_each_state_and_a_press_asks_to_connect() {
    let mut harness = harness_sized(with_claude(), Arc::default(), vec2(320.0, 700.0));
    for (light, headline) in [
        (AgentLight::Running, RUNNING),
        (AgentLight::Off, OFF),
        (AgentLight::Unavailable, BUSY),
    ] {
        agents(&mut harness, light, headline);
        let name = format!("Connect an agent. {headline}");
        assert!(harness.query_by_label(&name).is_some(), "{name}");
    }
    let before = harness.state().connect_requests;
    harness
        .get_by_label("Connect an agent. Agents cannot connect: port 47821 is busy")
        .click();
    harness.run_steps(2);
    assert_eq!(harness.state().connect_requests, before + 1, "once");
    harness.run_steps(3);
    assert_eq!(
        harness.state().connect_requests,
        before + 1,
        "for one frame"
    );
}

#[test]
fn without_a_status_for_agents_there_is_nothing_about_them() {
    let mut harness = harness_sized(with_claude(), Arc::default(), vec2(320.0, 700.0));
    assert!(
        harness
            .query_by_label_contains("Connect an agent")
            .is_none()
    );
    assert!(harness.query_by_label("Turn on…").is_none());
    harness.get_by_label("More").click();
    harness.run_steps(3);
    assert!(harness.query_by_label("Connect an agent…").is_none());
    assert!(harness.query_by_label("AI settings…").is_some());
}

#[test]
fn the_banner_shows_for_an_ai_that_needs_the_connection_until_agents_can_connect() {
    let mut harness = harness_sized(with_claude(), Arc::default(), vec2(320.0, 700.0));
    let words =
        "Claude Code can chat, but it cannot edit this file until the agent connection is on.";
    agents(&mut harness, AgentLight::Off, OFF);
    assert!(harness.query_by_label(words).is_some());
    agents(&mut harness, AgentLight::Unavailable, BUSY);
    assert!(harness.query_by_label(words).is_some());
    harness.get_by_label("Turn on…").click();
    harness.run_steps(2);
    assert_eq!(harness.state().connect_requests, 1);
    agents(&mut harness, AgentLight::Running, RUNNING);
    assert!(harness.query_by_label(words).is_none(), "gone once it runs");
    assert!(harness.query_by_label("Turn on…").is_none());
}

#[test]
fn an_ai_that_reaches_the_tools_itself_never_needs_the_banner() {
    let source =
        ready(&["anthropic"]).with_provider(ScriptedProvider::new("anthropic", Vec::new()));
    let mut harness = harness_sized(source, Arc::default(), vec2(320.0, 700.0));
    agents(&mut harness, AgentLight::Off, OFF);
    assert!(
        harness
            .query_by_label_contains("cannot edit this file")
            .is_none()
    );
    assert!(harness.query_by_label("Turn on…").is_none());
}

#[test]
fn the_menu_has_connect_settings_and_copy_chat_and_copy_is_hidden_with_nothing_to_copy() {
    let mut harness = harness_sized(with_claude(), Arc::default(), vec2(320.0, 700.0));
    agents(&mut harness, AgentLight::Off, OFF);
    harness.get_by_label("More").click();
    harness.run_steps(3);
    assert!(harness.query_by_label("Connect an agent…").is_some());
    assert!(harness.query_by_label("AI settings…").is_some());
    assert!(
        harness.query_by_label("Copy chat").is_none(),
        "nothing to copy yet"
    );
    harness.get_by_label("Connect an agent…").click();
    harness.run_steps(3);
    assert_eq!(harness.state().connect_requests, 1);

    // With a chat, it can be copied, and the row says so for a moment.
    type_message(&mut harness, "Hello");
    harness.key_press(Key::Enter);
    settle(&mut harness, |state| {
        idle(state) && !state.chat.controller().conversation().is_empty()
    });
    harness.get_by_label("More").click();
    harness.run_steps(3);
    harness.get_by_label("Copy chat").click();
    // The copy is asked for in the frame of the press; look at each frame.
    let mut copied = None;
    for _ in 0..4 {
        harness.run_steps(1);
        for command in &harness.output().platform_output.commands {
            if let egui::OutputCommand::CopyText(text) = command {
                copied = Some(text.clone());
            }
        }
    }
    assert!(harness.query_by_label("Copied").is_some());
    assert_eq!(copied.as_deref(), Some("You: Hello\n\nClaude Code: Done."));
}

#[test]
fn the_menu_opens_ai_settings_and_escape_gives_the_keyboard_back_to_the_button() {
    let mut harness = harness_sized(with_claude(), Arc::default(), vec2(320.0, 700.0));
    harness.get_by_label("More").click();
    harness.run_steps(3);
    harness.key_press(Key::Escape);
    harness.run_steps(3);
    assert!(harness.query_by_label("AI settings…").is_none(), "closed");
    assert!(harness.get_by_label("More").is_focused());
    harness.get_by_label("More").click();
    harness.run_steps(3);
    harness.get_by_label("AI settings…").click();
    harness.run_steps(6);
    assert!(harness.state().chat.is_settings_open());
}

#[test]
fn closing_the_menu_by_pressing_into_the_box_leaves_the_keyboard_in_the_box() {
    let mut harness = harness_sized(with_claude(), Arc::default(), vec2(320.0, 700.0));
    harness.get_by_label("More").click();
    harness.run_steps(3);
    assert!(harness.query_by_label("AI settings…").is_some());
    // The press that closes the menu is in the box, and the box keeps it.
    harness.get_by_label("Message").click();
    harness.run_steps(3);
    assert!(harness.query_by_label("AI settings…").is_none(), "closed");
    assert!(harness.get_by_label("Message").is_focused());
    assert!(!harness.get_by_label("More").is_focused());
    harness.get_by_label("Message").type_text("typed");
    harness.run_steps(2);
    assert_eq!(harness.state_mut().chat.draft_mut().as_str(), "typed");
}

#[test]
fn copying_the_chat_gives_what_was_said_and_who_said_it() {
    let provider = ScriptedProvider::new("claude-code", vec![Step::text("First answer.")]);
    let mut harness = harness(
        ready(&["claude-code"]).with_provider(provider),
        Arc::default(),
    );
    type_message(&mut harness, "First thing");
    harness.key_press(Key::Enter);
    settle(&mut harness, |state| {
        idle(state) && !state.chat.controller().conversation().is_empty()
    });
    assert_eq!(
        copy_text(harness.state().chat.controller().conversation()),
        "You: First thing\n\nClaude Code: First answer."
    );
}

#[test]
fn the_selection_chip_names_the_layer_or_counts_them() {
    let mut harness = harness_sized(with_claude(), Arc::default(), vec2(320.0, 700.0));
    assert!(harness.query_by_label_contains("Selection").is_none());
    // The test document has only an artboard: layers are added to select.
    let ids = add_layers(&mut harness, 3);
    harness.state_mut().selection = vec![ids[0].clone()];
    harness.run_steps(3);
    assert!(
        harness
            .query_by_label("Selection: Card. Leave it out of the next message")
            .is_some()
    );
    harness.state_mut().selection = ids.clone();
    harness.run_steps(3);
    assert!(
        harness
            .query_by_label("Selection: 3 layers. Leave it out of the next message")
            .is_some()
    );
    harness.state_mut().selection = Vec::new();
    harness.run_steps(3);
    assert!(harness.query_by_label_contains("Selection").is_none());
}

/// Adds `count` rectangles to the artboard; the first is called "Card".
fn add_layers(harness: &mut Harness<'static, State>, count: usize) -> Vec<moshionly_core::NodeId> {
    use moshionly_core::build;
    let state = harness.state_mut();
    let mut ids = Vec::new();
    for index in 0..count {
        let session = state.tools.session().clone();
        let document = session.document();
        let mut node = build::default_layer(NodeType::Rect).unwrap();
        if index == 0
            && let Some(layer) = node.layer_mut()
        {
            layer.name = "Card".to_owned();
        }
        let (id, edits) = build::add_layer(&document, &state.artboard, node).unwrap();
        session.apply(Origin::User, "Add a layer", &edits).unwrap();
        ids.push(id);
    }
    ids
}

#[test]
fn leaving_the_selection_out_lasts_for_one_message() {
    let provider = ScriptedProvider::new("claude-code", vec![Step::text("Done.")]);
    let source = ready(&["claude-code"]).with_provider(provider.clone());
    let mut harness = harness_sized(source, Arc::default(), vec2(320.0, 700.0));
    let ids = add_layers(&mut harness, 1);
    harness.state_mut().selection = ids.clone();
    harness.run_steps(3);
    let selected = "Selection: Card. Leave it out of the next message";
    harness.get_by_label(selected).click();
    harness.run_steps(3);
    assert!(
        harness
            .query_by_label("Selection off. Include it in the next message")
            .is_some()
    );
    type_message(&mut harness, "Make it bounce");
    harness.key_press(Key::Enter);
    settle(&mut harness, |state| {
        idle(state) && !state.chat.controller().conversation().is_empty()
    });
    // The first message went without the selection, the second goes with it.
    type_message(&mut harness, "And again");
    harness.key_press(Key::Enter);
    settle(&mut harness, |state| {
        idle(state) && state.chat.controller().conversation().messages().len() == 4
    });
    let requests = provider.requests();
    let first = requests[0].system_prompt.clone().unwrap();
    let second = requests[1].system_prompt.clone().unwrap();
    assert!(!first.contains("Card"), "the selection was left out");
    assert!(second.contains("Card"), "and is back for the next message");
    assert!(harness.query_by_label(selected).is_some());

    // The chip can be turned back on before the send as well.
    harness.get_by_label(selected).click();
    harness.run_steps(2);
    harness
        .get_by_label("Selection off. Include it in the next message")
        .click();
    harness.run_steps(2);
    assert!(harness.query_by_label(selected).is_some());
    harness.state_mut().chat.draft_mut().clear();
}
