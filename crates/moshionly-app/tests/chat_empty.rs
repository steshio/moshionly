//! What the panel says before the first message: ideas to start from, the
//! way to connect an AI when none is ready, and the wait while they are
//! looked for.

mod chat_support;

use std::sync::Arc;
use std::time::Duration;

use egui::{Event, vec2};
use egui_kittest::{Harness, kittest::Queryable as _};
use moshionly_ai::{AiSettings, MemoryKeyStore, ProviderRegistry, ReadyState};
use moshionly_app::chat::testing::{ScriptedProvider, ScriptedSource, Step, statuses};
use moshionly_app::chat::{AgentLight, Chat};

use chat_support::{State, harness_raw, harness_sized, ready, settle, type_message};

const SIZE: egui::Vec2 = vec2(336.0, 700.0);

fn with_agents(harness: &mut Harness<'static, State>, light: AgentLight, headline: &str) {
    harness.state_mut().agents = Some((light, headline.to_owned()));
    harness.run_steps(2);
}

#[test]
fn an_empty_chat_with_an_ai_says_what_it_is_for_and_offers_three_ideas() {
    let provider = ScriptedProvider::new("anthropic", vec![Step::text("Done.")]);
    let mut harness = harness_sized(
        ready(&["anthropic"]).with_provider(provider.clone()),
        Arc::default(),
        SIZE,
    );
    assert!(
        harness
            .query_by_label(
                "Describe a change and the AI makes it in this file. You can undo anything it does."
            )
            .is_some()
    );
    assert!(
        harness
            .query_by_label("Describe what is on this scene")
            .is_some()
    );
    assert!(
        harness
            .query_by_label("Make every layer fade in, one after another")
            .is_some()
    );
    // With layers selected the ideas are about them.
    let artboard = harness.state().artboard.clone();
    harness.state_mut().selection = vec![artboard];
    harness.run_steps(3);
    assert!(
        harness
            .query_by_label("Give the selection a gentle bounce when it appears")
            .is_some()
    );
    assert!(provider.requests().is_empty(), "nothing is sent by itself");
}

#[test]
fn a_starter_fills_an_empty_box_and_goes_below_words_already_typed() {
    let provider = ScriptedProvider::new("anthropic", vec![Step::text("Done.")]);
    let mut harness = harness_sized(
        ready(&["anthropic"]).with_provider(provider.clone()),
        Arc::default(),
        SIZE,
    );
    let starter = "Describe what is on this scene";
    // An empty box: the starter fills it, the box has the keyboard, and
    // nothing is sent.
    harness.get_by_label(starter).click();
    harness.run_steps(3);
    assert_eq!(harness.state_mut().chat.draft_mut().as_str(), starter);
    assert!(harness.get_by_label("Message").is_focused());
    assert!(provider.requests().is_empty());

    // Words typed in the box are not replaced: the starter goes on a new
    // line below them, and the caret is after it.
    harness.state_mut().chat.draft_mut().clear();
    harness.run_steps(2);
    type_message(&mut harness, "Make it feel calm");
    harness.get_by_label(starter).click();
    harness.run_steps(4);
    assert_eq!(
        harness.state_mut().chat.draft_mut().as_str(),
        format!("Make it feel calm\n{starter}")
    );
    assert!(harness.get_by_label("Message").is_focused());
    harness.event(Event::Text("!".to_owned()));
    harness.run_steps(3);
    assert_eq!(
        harness.state_mut().chat.draft_mut().as_str(),
        format!("Make it feel calm\n{starter}!"),
        "the caret was at the end"
    );
    assert!(provider.requests().is_empty());

    // Blank space does not count as words.
    harness.state_mut().chat.draft_mut().clear();
    harness.state_mut().chat.draft_mut().push_str("  \n ");
    harness.run_steps(2);
    harness.get_by_label(starter).click();
    harness.run_steps(3);
    assert_eq!(harness.state_mut().chat.draft_mut().as_str(), starter);
}

#[test]
fn with_no_ai_the_panel_says_what_each_one_needs_and_how_to_set_one_up() {
    let mut checked = statuses(&["gemini-cli"]);
    for status in &mut checked {
        if status.info.id == "codex" {
            status.readiness =
                moshionly_ai::Readiness::not_ready(ReadyState::NotSignedIn, "Sign in first.");
        }
        if status.info.id == "gemini-cli" {
            status.readiness = moshionly_ai::Readiness::not_ready(ReadyState::NotInstalled, "x");
        }
    }
    let registry = ProviderRegistry::new(AiSettings::default(), Arc::new(MemoryKeyStore::new()));
    let chat = Chat::with_source(registry, Arc::new(ScriptedSource::new(checked)), None);
    let mut harness = harness_raw(chat, SIZE, None);
    settle(&mut harness, |state| {
        state.chat.controller().statuses().is_some()
    });
    assert!(
        !harness.state().chat.is_settings_open(),
        "the settings stay closed until asked for"
    );
    assert!(harness.query_by_label("Connect an AI to start").is_some());
    assert!(
        harness
            .query_by_label(
                "Use an assistant already on this computer, or an API key from an AI company."
            )
            .is_some()
    );
    for row in [
        "Claude Code, Not installed",
        "Codex, Installed. Sign-in needed",
        "Anthropic, No key yet",
    ] {
        assert!(harness.query_by_label(row).is_some(), "{row}");
    }
    // One press signs in: the settings open at that AI.
    harness.get_by_label("Sign in").click();
    harness.run_steps(6);
    assert!(harness.state().chat.is_settings_open());
    harness.state_mut().chat.close_settings();
    harness.run_steps(3);

    // The box keeps what is typed, and its chip asks to choose an AI.
    assert!(harness.query_by_label("Choose an AI. Change").is_some());
    harness.get_by_label("Message").click();
    harness.run_steps(2);
    harness.get_by_label("Message").type_text("my idea");
    harness.run_steps(2);
    assert_eq!(harness.state_mut().chat.draft_mut().as_str(), "my idea");

    // Agents: a place of their own, with the light's word.
    assert!(harness.query_by_label("Work from another app").is_none());
    with_agents(
        &mut harness,
        AgentLight::Off,
        "Agents cannot connect: turned off",
    );
    assert!(harness.query_by_label("Work from another app").is_some());
    assert!(
        harness
            .query_by_label("Let an agent in a terminal edit this file.")
            .is_some()
    );
    assert!(harness.query_by_label("Agents: Off").is_some());
    harness.state_mut().agents = Some((AgentLight::Running, "Agents can connect".to_owned()));
    harness.run_steps(3);
    assert!(harness.query_by_label("Agents: On").is_some());
    let before = harness.state().connect_requests;
    // The panel's button, not the header's or the banner's.
    let button = harness
        .query_all_by_label("Connect an agent…")
        .next()
        .unwrap();
    button.click();
    harness.run_steps(2);
    assert_eq!(harness.state().connect_requests, before + 1);
}

#[test]
fn while_the_ais_are_looked_for_there_are_bars_and_after_ten_seconds_a_way_to_try_again() {
    let source = ScriptedSource::new(statuses(&["anthropic"]))
        .with_provider(ScriptedProvider::new("anthropic", Vec::new()));
    source.hold_checks();
    let registry = ProviderRegistry::new(AiSettings::default(), Arc::new(MemoryKeyStore::new()));
    let chat = Chat::with_source(registry, Arc::new(source.clone()), None);
    // Each frame is a tenth of a second after the one before, quick enough
    // for a press and its release to count as a click.
    let mut harness = harness_raw(chat, SIZE, Some(0.1));
    harness.run_steps(2);
    assert!(harness.query_by_label("Looking for your AI…").is_some());
    assert!(harness.query_by_label("This is taking a while.").is_none());
    for _ in 0..95 {
        harness.step();
    }
    assert!(harness.query_by_label("This is taking a while.").is_none());
    for _ in 0..10 {
        harness.step();
    }
    assert!(harness.query_by_label("This is taking a while.").is_some());
    harness.get_by_label("Try again").click();
    harness.run_steps(3);
    assert!(
        harness.query_by_label("This is taking a while.").is_none(),
        "the wait starts again"
    );
    // The check comes in: the welcome replaces the wait.
    source.release_checks();
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    while harness.state().chat.controller().selected().is_none() {
        harness.run_steps(1);
        assert!(std::time::Instant::now() < deadline, "timed out");
        std::thread::sleep(Duration::from_millis(2));
    }
    harness.run_steps(3);
    assert!(harness.query_by_label("Looking for your AI…").is_none());
    assert!(
        harness
            .query_by_label("Describe what is on this scene")
            .is_some()
    );
}
