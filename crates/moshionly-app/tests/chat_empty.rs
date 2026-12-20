//! What the panel says before the first message: ideas to start from, the
//! way to connect an AI when none is ready, and the wait while they are
//! looked for.

mod chat_support;

use std::sync::Arc;
use std::time::Duration;

use egui::{Event, Rect, vec2};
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
    // Tall enough for the whole list: five AIs and the Anthropic key row.
    let mut harness = harness_raw(chat, vec2(SIZE.x, 800.0), None);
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

/// A chat on a computer where Claude Code and Cursor Agent are installed but
/// not signed in, and nothing else is set up.
fn installed_but_not_signed_in() -> Chat {
    let mut checked = statuses(&[]);
    for status in &mut checked {
        if matches!(status.info.id.as_str(), "claude-code" | "cursor-agent") {
            status.readiness = moshionly_ai::Readiness::not_ready(
                ReadyState::NotSignedIn,
                "Installed but not signed in.",
            );
        }
    }
    let registry = ProviderRegistry::new(AiSettings::default(), Arc::new(MemoryKeyStore::new()));
    Chat::with_source(registry, Arc::new(ScriptedSource::new(checked)), None)
}

#[test]
fn the_set_up_button_sits_below_the_list_and_covers_no_row_at_any_width() {
    for width in [200.0, 320.0, 480.0] {
        let mut harness = harness_raw(installed_but_not_signed_in(), vec2(width, 900.0), None);
        harness.state_mut().agents = Some((AgentLight::Running, "Agents can connect".to_owned()));
        settle(&mut harness, |state| {
            state.chat.controller().statuses().is_some()
        });
        harness.run_steps(4);
        assert!(!harness.state().chat.is_settings_open(), "{width} px");

        // The rows of the list: one for each AI that is not ready.
        let rows: Vec<Rect> = [
            ", Installed. Sign-in needed",
            ", Not installed",
            ", No key yet",
        ]
        .into_iter()
        .flat_map(|reason| harness.query_all_by_label_contains(reason))
        .map(|row| row.rect())
        .collect();
        assert_eq!(rows.len(), 6, "{width} px: one row for each AI");
        let mut by_top = rows.clone();
        by_top.sort_by(|a, b| a.top().total_cmp(&b.top()));
        for pair in by_top.windows(2) {
            assert!(
                pair[1].top() >= pair[0].bottom() - 0.5,
                "{width} px: the rows {:?} and {:?} overlap",
                pair[0],
                pair[1]
            );
        }
        let list_bottom = rows.iter().map(|row| row.bottom()).fold(0.0, f32::max);

        // The panel's button, not the one by the message box.
        let button = harness
            .query_all_by_label("Set up AI")
            .map(|node| node.rect())
            .min_by(|a, b| a.top().total_cmp(&b.top()))
            .expect("the panel has a Set up AI button");
        for row in &rows {
            assert!(
                !row.intersects(button),
                "{width} px: Set up AI {button:?} covers the row {row:?}"
            );
        }
        assert!(
            button.top() >= list_bottom,
            "{width} px: the button {button:?} is below the list, which ends at {list_bottom}"
        );

        // Each Sign in button stays inside its own row.
        for sign_in in harness.query_all_by_label("Sign in") {
            let rect = sign_in.rect();
            assert!(
                rows.iter().any(|row| row.contains_rect(rect)),
                "{width} px: Sign in {rect:?} is inside a row"
            );
        }

        // What follows the button starts below it.
        let heading = harness.get_by_label("Work from another app").rect();
        assert!(
            heading.top() >= button.bottom(),
            "{width} px: the next part {heading:?} starts below the button {button:?}"
        );
        // Nothing on the panel is wider than the panel.
        assert!(button.right() <= width && button.left() >= 0.0);
    }
}

#[test]
fn at_the_narrowest_width_each_sign_in_button_below_its_words_opens_the_settings() {
    let mut harness = harness_raw(installed_but_not_signed_in(), vec2(200.0, 900.0), None);
    settle(&mut harness, |state| {
        state.chat.controller().statuses().is_some()
    });
    harness.run_steps(4);
    assert!(!harness.state().chat.is_settings_open());

    // Both AIs that only need a sign-in have their button below their words:
    // under the row's label, inside the row, at the row's left.
    let rows: Vec<Rect> = harness
        .query_all_by_label_contains(", Installed. Sign-in needed")
        .map(|row| row.rect())
        .collect();
    let buttons: Vec<Rect> = harness
        .query_all_by_label("Sign in")
        .map(|button| button.rect())
        .collect();
    assert_eq!((rows.len(), buttons.len()), (2, 2));
    for (row, button) in rows.iter().zip(&buttons) {
        assert!(row.contains_rect(*button), "{button:?} is inside {row:?}");
        assert!(
            button.width() < row.width() / 2.0 && button.left() < row.center().x,
            "{button:?} is at the left of {row:?}, under the words"
        );
        assert!(
            button.bottom() < row.bottom(),
            "{button:?} ends above the foot of {row:?}"
        );
    }

    // A click on each one opens the settings; nothing else did before.
    for index in 0..buttons.len() {
        harness
            .query_all_by_label("Sign in")
            .nth(index)
            .expect("the button is still there")
            .click();
        harness.run_steps(6);
        assert!(
            harness.state().chat.is_settings_open(),
            "the button {index} opens the settings"
        );
        harness.state_mut().chat.close_settings();
        harness.run_steps(3);
        assert!(!harness.state().chat.is_settings_open());
    }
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
