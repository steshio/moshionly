//! The model picker: the chip in the box, the sheet it opens, the keys of
//! the sheet, what it picks and what it saves, and the thinking level.

mod chat_support;

use std::sync::Arc;
use std::time::Duration;

use egui::{Event, Key, Modifiers, vec2};
use egui_kittest::{
    Harness,
    kittest::{NodeT as _, Queryable as _},
};
use moshionly_ai::{
    AiSettings, Effort, MemoryKeyStore, ModelInfo, ProviderRegistry, ReadyState, StopReason,
};
use moshionly_app::chat::testing::{
    ScriptedProvider, ScriptedSource, Step, offering_effort, statuses,
};
use moshionly_app::chat::{AnswerState, Chat, ModelList};

use chat_support::{State, harness_with, idle, press_command, settle, type_message};

/// What a model row's name calls the modifier of its number key: the Mac's
/// Command key, the Control key everywhere else.
const KEY: &str = if cfg!(target_os = "macos") {
    "Command"
} else {
    "Control"
};

/// `row` with the number key's words, as a row's name ends.
fn numbered(row: &str, number: u8) -> String {
    format!("{row}, {KEY} {number}")
}

/// A settings file of this test's own.
fn settings_path(name: &str) -> std::path::PathBuf {
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("chat-picker");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(format!("{name}.json"));
    std::fs::remove_file(&path).ok();
    path
}

fn claude() -> ScriptedProvider {
    ScriptedProvider::new("claude-code", vec![Step::text("Hi from Claude Code.")]).with_models(
        vec![
            ModelInfo::new("default", "Default (as set in Claude Code)"),
            ModelInfo::new("opus", "Opus"),
            ModelInfo::new("sonnet", "Sonnet"),
        ],
    )
}

fn api() -> ScriptedProvider {
    ScriptedProvider::new("anthropic", vec![Step::text("Hi from the API.")]).with_models(vec![
        ModelInfo::new("claude-opus-5-5", "Claude Opus 5.5"),
        ModelInfo::new("claude-sonnet-5-5", "Claude Sonnet 5.5"),
        ModelInfo::new("claude-haiku-5-5", "Claude Haiku 5.5"),
    ])
}

fn source(ready: &[&str]) -> ScriptedSource {
    ScriptedSource::new(statuses(ready))
        .with_provider(claude())
        .with_provider(api())
}

/// A chat with settings kept in a file called `name`, in a window of `size`.
fn open_chat(
    source: ScriptedSource,
    name: &str,
    size: egui::Vec2,
) -> (Harness<'static, State>, std::path::PathBuf) {
    let path = settings_path(name);
    let registry = ProviderRegistry::new(AiSettings::default(), Arc::new(MemoryKeyStore::new()));
    let chat = Chat::with_source(registry, Arc::new(source), Some(path.clone()));
    (harness_with(chat, size), path)
}

fn chat(source: ScriptedSource, name: &str) -> (Harness<'static, State>, std::path::PathBuf) {
    open_chat(source, name, vec2(320.0, 700.0))
}

/// Presses the model chip.
fn press_chip(harness: &mut Harness<'static, State>) {
    harness.get_by_label_contains("Model: ").click();
    harness.run_steps(2);
}

fn is_open(harness: &Harness<'static, State>) -> bool {
    harness.state().chat.is_model_picker_open()
}

fn model_chip(harness: &Harness<'static, State>) -> String {
    harness
        .query_all_by_label_contains("Model: ")
        .next()
        .and_then(|node| node.accesskit_node().label())
        .unwrap_or_default()
}

/// The accessible names of the model rows shown, top to bottom.
fn model_rows(harness: &Harness<'static, State>) -> Vec<(f32, String)> {
    let mut rows: Vec<(f32, String)> = harness
        .query_all_by_role(egui::accesskit::Role::Button)
        .filter_map(|node| {
            let label = node.accesskit_node().label()?;
            label
                .contains(&format!("{KEY} "))
                .then(|| (node.rect().top(), label))
        })
        .collect();
    rows.sort_by(|a, b| a.0.total_cmp(&b.0));
    rows
}

fn names(harness: &Harness<'static, State>) -> Vec<String> {
    model_rows(harness)
        .into_iter()
        .map(|(_, label)| label)
        .collect()
}

#[test]
fn the_chip_shows_the_ai_and_model_and_opens_the_sheet_on_the_first_frame() {
    let (mut harness, _) = chat(source(&["claude-code", "anthropic"]), "open");
    // The list of the AI in use comes from the background.
    settle(&mut harness, |state| {
        matches!(
            state.chat.controller().models("claude-code"),
            Some(ModelList::Loaded(_))
        )
    });
    assert_eq!(model_chip(&harness), "Model: Claude Code Default. Change");
    assert!(harness.query_by_label("Search models").is_none());
    harness.get_by_label_contains("Model: ").click();
    harness.run_steps(2);
    assert!(is_open(&harness));
    // Fully drawn: the rows, the search, and the footer, with nothing
    // waiting for a second pass to find its size.
    assert!(harness.query_by_label("Search models").is_some());
    assert!(harness.get_by_label("Search models").is_focused());
    assert!(!model_rows(&harness).is_empty());
    assert!(harness.query_by_label("AI settings…").is_some());
    // The sheet is inside the panel.
    let panel = harness.get_by_label("Search models").rect();
    assert!(panel.left() >= 0.0 && panel.right() <= 320.0);

    // Pressing the chip again closes it.
    harness.get_by_label_contains("Model: ").click();
    harness.run_steps(2);
    assert!(!is_open(&harness));
}

#[test]
fn command_shift_m_opens_and_closes_the_sheet_and_the_search_takes_the_keyboard() {
    let (mut harness, _) = chat(source(&["claude-code", "anthropic"]), "keys");
    harness.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::M);
    harness.run_steps(2);
    assert!(is_open(&harness));
    assert!(harness.get_by_label("Search models").is_focused());
    harness.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::M);
    harness.run_steps(2);
    assert!(!is_open(&harness));
}

#[test]
fn command_l_gives_the_box_the_keyboard_and_a_field_elsewhere_keeps_its_keys() {
    let (mut harness, _) = chat(source(&["claude-code", "anthropic"]), "l");
    assert!(!harness.get_by_label("Message").is_focused());
    press_command(&mut harness, Key::L);
    harness.run_steps(2);
    assert!(harness.get_by_label("Message").is_focused());

    // With the sheet open it closes and the box has the keyboard.
    press_chip(&mut harness);
    assert!(is_open(&harness));
    press_command(&mut harness, Key::L);
    harness.run_steps(2);
    assert!(!is_open(&harness));
    assert!(harness.get_by_label("Message").is_focused());
}

#[test]
fn opening_asks_for_the_models_that_are_missing_and_only_those() {
    let claude = claude();
    let api = api();
    api.hold_models();
    let source = ScriptedSource::new(statuses(&["claude-code", "anthropic"]))
        .with_provider(claude.clone())
        .with_provider(api.clone());
    let (mut harness, _) = chat(source, "load");
    // The AI in use was asked for at the start; the other not yet.
    settle(&mut harness, |_| claude.model_listings() == 1);
    assert_eq!(claude.model_listings(), 1);
    assert_eq!(api.model_listings(), 0);
    press_chip(&mut harness);
    settle(&mut harness, |_| api.model_listings() == 1);
    assert_eq!(
        claude.model_listings(),
        1,
        "a known list is not asked again"
    );
    // Still on its way: opening again does not ask again.
    press_chip(&mut harness);
    press_chip(&mut harness);
    harness.run_steps(3);
    assert_eq!(api.model_listings(), 1);
    // The honest state of a list on its way.
    assert!(harness.query_by_label("Loading models…").is_some());
    api.release_models();
    settle(&mut harness, |state| {
        matches!(
            state.chat.controller().models("anthropic"),
            Some(ModelList::Loaded(_))
        )
    });
    assert!(
        names(&harness)
            .iter()
            .any(|name| name.starts_with("Opus 5.5, Anthropic"))
    );
}

#[test]
fn the_list_has_the_ai_in_use_first_a_check_and_numbers() {
    let (mut harness, _) = chat(source(&["claude-code", "anthropic"]), "order");
    harness.state_mut().chat.controller_mut().toggle_favorite(
        "anthropic",
        Some("claude-sonnet-5-5"),
        "Sonnet 5.5",
    );
    harness.run_steps(2);
    press_chip(&mut harness);
    settle(&mut harness, |state| {
        matches!(
            state.chat.controller().models("anthropic"),
            Some(ModelList::Loaded(_))
        )
    });
    let names = names(&harness);
    let rows = [
        "Sonnet 5.5, Anthropic, favourite",
        "Default, Claude Code, current",
        "Opus, Claude Code",
        "Sonnet, Claude Code",
        "Default, Anthropic",
        "Opus 5.5, Anthropic",
        "Sonnet 5.5, Anthropic, favourite",
        "Haiku 5.5, Anthropic",
    ];
    let expected: Vec<String> = rows
        .iter()
        .zip(1..)
        .map(|(row, number)| numbered(row, number))
        .collect();
    assert_eq!(names, expected);
    // One default row for the command-line AI, not two.
    assert_eq!(
        names
            .iter()
            .filter(|name| name.starts_with("Default, Claude Code"))
            .count(),
        1
    );
}

#[test]
fn a_search_narrows_the_list_across_the_ais_and_escape_clears_before_it_closes() {
    let (mut harness, _) = chat(source(&["claude-code", "anthropic"]), "search");
    press_chip(&mut harness);
    settle(&mut harness, |state| {
        matches!(
            state.chat.controller().models("anthropic"),
            Some(ModelList::Loaded(_))
        )
    });
    harness.get_by_label("Search models").type_text("son");
    harness.run_steps(3);
    assert_eq!(
        names(&harness),
        [
            numbered("Sonnet, Claude Code", 1),
            numbered("Sonnet 5.5, Anthropic", 2)
        ]
    );
    // Numbers follow the filter.
    press_command(&mut harness, Key::Num2);
    harness.run_steps(2);
    assert_eq!(
        harness
            .state()
            .chat
            .controller()
            .settings()
            .provider("anthropic")
            .model(),
        Some("claude-sonnet-5-5")
    );

    // Nothing found: the words, and a way back.
    press_chip(&mut harness);
    harness.get_by_label("Search models").type_text("zzz");
    harness.run_steps(3);
    assert!(harness.query_by_label("No models match “zzz”.").is_some());
    harness.get_by_label("Clear search").click();
    harness.run_steps(3);
    assert!(harness.query_by_label("No models match “zzz”.").is_none());

    // The first Escape clears the search, the second closes the sheet.
    harness.get_by_label("Search models").click();
    harness.run_steps(2);
    harness.get_by_label("Search models").type_text("op");
    harness.run_steps(2);
    harness.key_press(Key::Escape);
    harness.run_steps(3);
    assert!(is_open(&harness), "the first Escape only clears");
    assert!(names(&harness).len() > 2);
    harness.key_press(Key::Escape);
    harness.run_steps(3);
    assert!(!is_open(&harness));
}

#[test]
fn enter_on_the_highlighted_row_picks_with_one_write_and_gives_the_box_the_keyboard() {
    let (mut harness, path) = chat(source(&["claude-code", "anthropic"]), "pick");
    press_chip(&mut harness);
    settle(&mut harness, |state| {
        matches!(
            state.chat.controller().models("anthropic"),
            Some(ModelList::Loaded(_))
        )
    });
    let before = harness.state().chat.controller().settings_saves();
    // The row in use is highlighted; four Downs reach "Opus 5.5".
    for _ in 0..4 {
        harness.key_press(Key::ArrowDown);
    }
    harness.run_steps(2);
    harness.key_press(Key::Enter);
    harness.run_steps(3);
    let controller = harness.state().chat.controller();
    assert_eq!(controller.selected().unwrap().info.id, "anthropic");
    assert_eq!(
        controller.settings().provider("anthropic").model(),
        Some("claude-opus-5-5")
    );
    assert_eq!(controller.settings_saves(), before + 1, "one write");
    let saved = AiSettings::load_from(&path).unwrap();
    assert_eq!(saved.default_provider(), Some("anthropic"));
    assert_eq!(saved.provider("anthropic").model(), Some("claude-opus-5-5"));
    assert!(!is_open(&harness));
    assert!(harness.get_by_label("Message").is_focused());
    assert_eq!(model_chip(&harness), "Model: Anthropic Opus 5.5. Change");
}

#[test]
fn command_3_picks_the_third_numbered_row_and_command_0_does_nothing() {
    let (mut harness, _) = chat(source(&["claude-code", "anthropic"]), "number");
    press_chip(&mut harness);
    settle(&mut harness, |state| {
        matches!(
            state.chat.controller().models("anthropic"),
            Some(ModelList::Loaded(_))
        )
    });
    press_command(&mut harness, Key::Num0);
    harness.run_steps(2);
    assert!(is_open(&harness), "Command 0 is the zoom, not ours");
    press_command(&mut harness, Key::Num3);
    harness.run_steps(3);
    // The third row is Claude Code's "Sonnet".
    assert_eq!(
        harness
            .state()
            .chat
            .controller()
            .settings()
            .provider("claude-code")
            .model(),
        Some("sonnet")
    );
    assert!(!is_open(&harness));
}

#[test]
fn a_star_keeps_the_sheet_open_and_is_saved_and_listed_first() {
    let (mut harness, path) = chat(source(&["claude-code", "anthropic"]), "star");
    press_chip(&mut harness);
    settle(&mut harness, |state| {
        matches!(
            state.chat.controller().models("anthropic"),
            Some(ModelList::Loaded(_))
        )
    });
    harness.get_by_label("Add Opus 5.5 to favourites").click();
    harness.run_steps(3);
    assert!(is_open(&harness), "the star only toggles");
    let saved = AiSettings::load_from(&path).unwrap();
    assert!(saved.is_favorite("anthropic", Some("claude-opus-5-5")));
    assert_eq!(
        names(&harness)[0],
        numbered("Opus 5.5, Anthropic, favourite", 1)
    );
    assert_eq!(
        harness.query_all_by_label("Favourites").count(),
        2,
        "the pill and the heading"
    );

    // ⇧⌘F on the row the keys are on takes the star away again.
    harness.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::F);
    harness.run_steps(3);
    assert!(
        !AiSettings::load_from(&path)
            .unwrap()
            .is_favorite("anthropic", Some("claude-opus-5-5"))
    );
    assert!(is_open(&harness));
}

#[test]
fn a_list_that_could_not_be_loaded_says_so_and_default_still_works() {
    let broken = api();
    broken.fail_models("no answer");
    let source = ScriptedSource::new(statuses(&["claude-code", "anthropic"]))
        .with_provider(claude())
        .with_provider(broken.clone());
    let (mut harness, _) = chat(source, "failed");
    press_chip(&mut harness);
    settle(&mut harness, |state| {
        matches!(
            state.chat.controller().models("anthropic"),
            Some(ModelList::Failed(_))
        )
    });
    assert!(harness.query_by_label("Could not load models.").is_some());
    assert!(harness.query_by_label("Default still works.").is_some());
    // Try again asks again, and the list comes.
    broken.heal_models();
    harness.get_by_label("Try again").click();
    settle(&mut harness, |state| {
        matches!(
            state.chat.controller().models("anthropic"),
            Some(ModelList::Loaded(_))
        )
    });
    assert_eq!(broken.model_listings(), 2);
    assert!(harness.query_by_label("Could not load models.").is_none());

    // With the list still failing, the Default row of that AI picks it.
    let broken = api();
    broken.fail_models("no answer");
    let source = ScriptedSource::new(statuses(&["claude-code", "anthropic"]))
        .with_provider(claude())
        .with_provider(broken);
    let (mut harness, _) = chat(source, "failed-default");
    press_chip(&mut harness);
    settle(&mut harness, |state| {
        matches!(
            state.chat.controller().models("anthropic"),
            Some(ModelList::Failed(_))
        )
    });
    harness
        .get_by_label(&numbered("Default, Anthropic", 4))
        .click();
    harness.run_steps(3);
    assert_eq!(
        harness
            .state()
            .chat
            .controller()
            .selected()
            .unwrap()
            .info
            .id,
        "anthropic"
    );
    assert_eq!(
        harness
            .state()
            .chat
            .controller()
            .settings()
            .provider("anthropic")
            .model(),
        None
    );
}

#[test]
fn an_ai_that_is_not_ready_says_why_leads_to_its_settings_and_is_never_picked() {
    let mut checked = statuses(&["claude-code"]);
    for status in &mut checked {
        if status.info.id == "codex" {
            status.readiness =
                moshionly_ai::Readiness::not_ready(ReadyState::NotSignedIn, "Sign in first.");
        }
    }
    let source = ScriptedSource::new(checked)
        .with_provider(claude())
        .with_provider(api());
    let (mut harness, _) = chat(source, "not-ready");
    press_chip(&mut harness);
    assert!(harness.query_by_label("Not ready yet").is_some());
    assert!(
        harness
            .query_by_label("Codex, Installed. Sign-in needed")
            .is_some()
    );
    assert!(
        harness
            .query_by_label("Gemini CLI, Not installed")
            .is_some()
    );
    // Clicking the row picks nothing.
    harness
        .get_by_label("Codex, Installed. Sign-in needed")
        .click();
    harness.run_steps(2);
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
    assert!(is_open(&harness));
    // Its button opens the settings at that AI.
    harness.get_by_label("Sign in").click();
    harness.run_steps(6);
    assert!(harness.state().chat.is_settings_open());
    assert!(!is_open(&harness), "the settings are all there is to see");
}

#[test]
fn with_no_ai_at_all_the_sheet_offers_only_the_ways_to_get_one() {
    let (mut harness, _) = chat(ScriptedSource::new(statuses(&[])), "no-ai");
    assert!(!harness.state().chat.is_settings_open());
    harness.get_by_label("Choose an AI. Change").click();
    harness.run_steps(2);
    assert!(is_open(&harness));
    assert!(harness.query_by_label("Search models").is_none());
    assert!(harness.query_all_by_label_contains("Not installed").count() >= 3);
    assert!(harness.query_by_label("AI settings…").is_some());
    assert!(harness.query_by_label("Add another AI…").is_some());
}

#[test]
fn while_an_answer_arrives_the_sheet_opens_and_a_pick_applies_from_the_next_message() {
    let claude = ScriptedProvider::with_scripts(
        "claude-code",
        vec![vec![
            Step::text("Working on it"),
            Step::Pause(Duration::from_millis(500)),
        ]],
    )
    .with_models(vec![
        ModelInfo::new("default", "Default (as set in Claude Code)"),
        ModelInfo::new("opus", "Opus"),
    ]);
    let api = ScriptedProvider::new("anthropic", vec![Step::text("From the API.")])
        .with_models(vec![ModelInfo::new("claude-opus-5-5", "Claude Opus 5.5")]);
    let source = ScriptedSource::new(statuses(&["claude-code", "anthropic"]))
        .with_provider(claude.clone())
        .with_provider(api.clone());
    let (mut harness, _) = chat(source, "busy");
    type_message(&mut harness, "Make it bounce");
    harness.key_press(Key::Enter);
    settle(&mut harness, |state| {
        let messages = state.chat.controller().conversation().messages();
        messages.len() == 2 && messages[1].text() == "Working on it"
    });
    press_chip(&mut harness);
    assert!(is_open(&harness));
    assert!(
        harness
            .query_by_label("Applies from your next message.")
            .is_some()
    );
    settle(&mut harness, |state| {
        matches!(
            state.chat.controller().models("anthropic"),
            Some(ModelList::Loaded(_))
        )
    });
    // Stop stays live while the sheet is open, and the answer goes on
    // until it is asked to stop.
    assert!(harness.query_by_label("Stop").is_some());
    harness
        .get_by_label(&numbered("Opus 5.5, Anthropic", 4))
        .click();
    harness.run_steps(3);
    assert!(!is_open(&harness));
    assert_eq!(
        harness
            .state()
            .chat
            .controller()
            .selected()
            .unwrap()
            .info
            .id,
        "anthropic"
    );
    assert!(
        harness.state().chat.controller().is_busy(),
        "the answer was not touched"
    );
    settle(&mut harness, idle);
    let answer = &harness.state().chat.controller().conversation().messages()[1];
    assert_eq!(answer.state, AnswerState::Finished(StopReason::EndTurn));
    assert_eq!(answer.provider.as_deref(), Some("Claude Code"));

    // The next message goes to the new AI and its model.
    type_message(&mut harness, "And fade it");
    harness.key_press(Key::Enter);
    settle(&mut harness, |state| {
        idle(state) && state.chat.controller().conversation().messages().len() == 4
    });
    let requests = api.requests();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].model.as_deref(), Some("claude-opus-5-5"));
}

#[test]
fn switching_ai_in_a_chat_says_that_it_reads_the_chat_as_plain_text() {
    let (mut harness, _) = chat(source(&["claude-code", "anthropic"]), "switch");
    type_message(&mut harness, "Hello");
    harness.key_press(Key::Enter);
    settle(&mut harness, |state| {
        idle(state) && !state.chat.controller().conversation().is_empty()
    });
    press_chip(&mut harness);
    settle(&mut harness, |state| {
        matches!(
            state.chat.controller().models("anthropic"),
            Some(ModelList::Loaded(_))
        )
    });
    harness.get_by_label_contains("Opus 5.5, Anthropic").click();
    harness.run_steps(3);
    assert!(
        harness
            .query_by_label_contains("Switched to Anthropic. It reads this chat as plain text.")
            .is_some()
    );
}

#[test]
fn a_short_panel_still_shows_four_models_and_a_wide_one_has_a_rail() {
    let (mut harness, _) = open_chat(
        source(&["claude-code", "anthropic"]),
        "short",
        vec2(280.0, 380.0),
    );
    harness.state_mut().chat.controller_mut().toggle_favorite(
        "anthropic",
        Some("claude-sonnet-5-5"),
        "Sonnet 5.5",
    );
    press_chip(&mut harness);
    settle(&mut harness, |state| {
        matches!(
            state.chat.controller().models("anthropic"),
            Some(ModelList::Loaded(_))
        )
    });
    harness.run_steps(2);
    // The sheet is inside the panel, and four models are in sight.
    let search = harness.get_by_label("Search models").rect();
    assert!(search.top() >= 0.0 && search.bottom() <= 380.0);
    let toolbar = harness.get_by_label_contains("Model: ").rect();
    assert!(toolbar.bottom() <= 380.0);
    let visible = model_rows(&harness)
        .into_iter()
        .filter(|(top, _)| *top >= search.bottom() && *top + 28.0 <= toolbar.top())
        .count();
    assert!(visible >= 4, "only {visible} models in sight");

    // Wide: the same rows in the same order, with a rail for the pills.
    let narrow = names(&harness);
    let (mut wide, _) = open_chat(
        source(&["claude-code", "anthropic"]),
        "wide",
        vec2(480.0, 700.0),
    );
    wide.state_mut().chat.controller_mut().toggle_favorite(
        "anthropic",
        Some("claude-sonnet-5-5"),
        "Sonnet 5.5",
    );
    press_chip(&mut wide);
    settle(&mut wide, |state| {
        matches!(
            state.chat.controller().models("anthropic"),
            Some(ModelList::Loaded(_))
        )
    });
    wide.run_steps(2);
    let wide_names = names(&wide);
    assert_eq!(
        &wide_names[..narrow.len().min(wide_names.len())],
        &narrow[..narrow.len().min(wide_names.len())]
    );
    assert!(wide.query_by_label("All").is_some());
    assert!(
        wide.query_by_label("Claude Code").is_some(),
        "a rail tile for each AI"
    );
}

#[test]
fn a_press_outside_closes_the_sheet_and_still_acts_and_the_draft_survives() {
    let provider = ScriptedProvider::new("claude-code", vec![Step::text("Hello.")]);
    let source = ScriptedSource::new(statuses(&["claude-code"])).with_provider(provider);
    let (mut harness, _) = chat(source, "outside");
    type_message(&mut harness, "an unfinished thought");
    harness.key_press(Key::Enter);
    settle(&mut harness, |state| {
        idle(state) && !state.chat.controller().conversation().is_empty()
    });
    type_message(&mut harness, "a draft that waits");
    press_chip(&mut harness);
    assert!(is_open(&harness));
    // A press on the header's New chat closes the sheet and starts over.
    harness.get_by_label("New chat").click();
    harness.run_steps(3);
    assert!(!is_open(&harness));
    assert!(harness.state().chat.controller().conversation().is_empty());
    assert_eq!(
        harness.state_mut().chat.draft_mut().as_str(),
        "a draft that waits"
    );

    // A press on the conversation closes it and nothing else happens.
    press_chip(&mut harness);
    let blank = harness.get_by_label("Search models").rect().center() - vec2(0.0, 120.0);
    for pressed in [true, false] {
        harness.event(Event::PointerButton {
            pos: blank,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Modifiers::default(),
        });
    }
    harness.run_steps(3);
    assert!(!is_open(&harness));
    assert_eq!(
        harness.state_mut().chat.draft_mut().as_str(),
        "a draft that waits"
    );
}

#[test]
fn escape_closes_the_sheet_and_never_also_stops_the_answer() {
    let claude = ScriptedProvider::new(
        "claude-code",
        vec![Step::text("Working on it"), Step::WaitForStop],
    );
    let source = ScriptedSource::new(statuses(&["claude-code"])).with_provider(claude.clone());
    let (mut harness, _) = chat(source, "escape");
    type_message(&mut harness, "Make it bounce");
    harness.key_press(Key::Enter);
    settle(&mut harness, |state| {
        state.chat.controller().conversation().messages().len() == 2
            && state.chat.controller().conversation().messages()[1].text() == "Working on it"
    });
    press_chip(&mut harness);
    assert!(is_open(&harness));
    harness.key_press(Key::Escape);
    harness.run_steps(3);
    assert!(!is_open(&harness));
    assert!(harness.state().chat.controller().is_busy());
    assert!(
        !claude.was_stopped(),
        "closing the sheet does not stop the answer"
    );
    // The keyboard is back where it was: the box (it was not on the chip,
    // which the press gave it, so it is the chip).
    harness.get_by_label("Message").click();
    harness.run_steps(2);
    harness.key_press(Key::Escape);
    settle(&mut harness, idle);
    assert!(claude.was_stopped());
}

#[test]
fn the_thinking_level_is_a_row_only_where_it_works_and_a_note_elsewhere() {
    // Claude Code with the flag, and the API with a model that takes a level.
    let ready = offering_effort(statuses(&["claude-code", "anthropic"]), &["claude-code"]);
    let (mut harness, _) = chat(
        ScriptedSource::new(ready)
            .with_provider(claude())
            .with_provider(api()),
        "level-claude",
    );
    press_chip(&mut harness);
    assert!(
        harness.query_by_label("Thinking level High").is_some(),
        "the levels are offered for Claude Code"
    );
    assert!(harness.query_by_label("Thinking level Default").is_some());
    assert!(
        harness
            .query_by_label("Thinking level Extra high")
            .is_some()
    );
    assert!(
        harness
            .query_by_label_contains("does not offer a thinking level")
            .is_none()
    );
}

#[test]
fn where_the_level_is_not_offered_the_row_says_so_without_buttons() {
    // Claude Code whose help did not list the flag.
    let (mut harness, _) = chat(source(&["claude-code", "anthropic"]), "level-none");
    press_chip(&mut harness);
    assert!(
        harness
            .query_by_label("Claude Code does not offer a thinking level.")
            .is_some()
    );
    assert!(harness.query_by_label("Thinking level High").is_none());

    // The API, for a model that does not take one.
    let ready = offering_effort(statuses(&["claude-code", "anthropic"]), &["anthropic"]);
    let (mut harness, _) = chat(
        ScriptedSource::new(ready)
            .with_provider(claude())
            .with_provider(
                ScriptedProvider::new("anthropic", Vec::new()).with_models(vec![
                    ModelInfo::new("claude-sonnet-5-5", "Claude Sonnet 5.5"),
                    ModelInfo::new("claude-haiku-4-5", "Claude Haiku 4.5"),
                ]),
            ),
        "level-old",
    );
    harness
        .state_mut()
        .chat
        .controller_mut()
        .select("anthropic", Some("claude-haiku-4-5".into()));
    harness.run_steps(3);
    press_chip(&mut harness);
    settle(&mut harness, |state| {
        matches!(
            state.chat.controller().models("anthropic"),
            Some(ModelList::Loaded(_))
        )
    });
    // The AI offers levels for other models, so it is this model that does
    // not, and the note says which.
    assert!(
        harness
            .query_by_label("Haiku 4.5 does not offer a thinking level.")
            .is_some()
    );
    assert!(
        harness
            .query_by_label_contains("Anthropic does not offer")
            .is_none()
    );
    assert!(harness.query_by_label("Thinking level High").is_none());
    // A model of the same AI that takes a level brings the choices back.
    harness
        .state_mut()
        .chat
        .controller_mut()
        .select("anthropic", Some("claude-sonnet-5-5".into()));
    harness.run_steps(3);
    assert!(harness.query_by_label("Thinking level High").is_some());
    assert!(
        harness
            .query_by_label_contains("does not offer a thinking level")
            .is_none()
    );

    // A command-line AI the app does not send a level to: a note, even if
    // its status claimed otherwise.
    let ready = offering_effort(statuses(&["codex"]), &["codex"]);
    let source =
        ScriptedSource::new(ready).with_provider(ScriptedProvider::new("codex", Vec::new()));
    let (mut harness, _) = chat(source, "level-codex");
    press_chip(&mut harness);
    assert!(
        harness
            .query_by_label("Codex does not offer a thinking level.")
            .is_some()
    );
    assert!(harness.query_by_label("Thinking level High").is_none());
}

#[test]
fn choosing_a_level_saves_it_keeps_the_sheet_open_and_shows_in_the_chip() {
    let ready = offering_effort(statuses(&["anthropic"]), &["anthropic"]);
    let provider = ScriptedProvider::new("anthropic", vec![Step::text("Done.")]).with_models(vec![
        ModelInfo::new("claude-opus-5-5", "Claude Opus 5.5"),
        ModelInfo::new("claude-sonnet-5-5", "Claude Sonnet 5.5"),
    ]);
    let (mut harness, path) = open_chat(
        ScriptedSource::new(ready).with_provider(provider.clone()),
        "level-pick",
        vec2(320.0, 700.0),
    );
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
    assert_eq!(model_chip(&harness), "Model: Anthropic Sonnet 5.5. Change");
    press_chip(&mut harness);
    let listings = provider.model_listings();
    harness.get_by_label("Thinking level High").click();
    harness.run_steps(3);
    assert!(is_open(&harness), "a level is a setting, not a pick");
    assert_eq!(
        harness
            .state()
            .chat
            .controller()
            .settings()
            .provider("anthropic")
            .effort,
        Some(Effort::High)
    );
    assert_eq!(
        AiSettings::load_from(&path)
            .unwrap()
            .provider("anthropic")
            .effort,
        Some(Effort::High)
    );
    assert_eq!(provider.model_listings(), listings, "the list was kept");
    assert_eq!(
        model_chip(&harness),
        "Model: Anthropic Sonnet 5.5, thinking level High. Change"
    );
    // Back to the AI's own default: nothing is sent, and the chip is plain.
    harness.get_by_label("Thinking level Default").click();
    harness.run_steps(3);
    assert_eq!(
        harness
            .state()
            .chat
            .controller()
            .settings()
            .provider("anthropic")
            .effort,
        None
    );
    assert_eq!(model_chip(&harness), "Model: Anthropic Sonnet 5.5. Change");
}

#[test]
fn the_one_row_stepper_stops_at_the_ends_and_does_not_wrap() {
    let ready = offering_effort(statuses(&["anthropic"]), &["anthropic"]);
    let provider = ScriptedProvider::new("anthropic", Vec::new()).with_models(vec![
        ModelInfo::new("claude-opus-5-5", "Claude Opus 5.5"),
        ModelInfo::new("claude-sonnet-5-5", "Claude Sonnet 5.5"),
    ]);
    // A short tab: the levels take one row, with arrows.
    let (mut harness, _) = open_chat(
        ScriptedSource::new(ready).with_provider(provider),
        "stepper",
        vec2(320.0, 440.0),
    );
    harness
        .state_mut()
        .chat
        .controller_mut()
        .select("anthropic", Some("claude-sonnet-5-5".into()));
    harness.run_steps(3);
    press_chip(&mut harness);
    settle(&mut harness, |state| {
        matches!(
            state.chat.controller().models("anthropic"),
            Some(ModelList::Loaded(_))
        )
    });
    assert!(
        harness.query_by_label("Thinking level High").is_none(),
        "the pills do not fit, the stepper shows"
    );
    let level = |harness: &Harness<'static, State>| {
        harness
            .state()
            .chat
            .controller()
            .settings()
            .provider("anthropic")
            .effort
    };
    assert_eq!(level(&harness), None);

    // Less thinking at Default stays at Default.
    harness.get_by_label("Less thinking").click();
    harness.run_steps(3);
    assert_eq!(level(&harness), None, "it did not wrap round to Max");

    // More thinking walks up through every level and stops at Max.
    let mut seen = Vec::new();
    for _ in 0..7 {
        harness.get_by_label("More thinking").click();
        harness.run_steps(3);
        seen.push(level(&harness));
    }
    assert_eq!(
        seen,
        [
            Some(Effort::Low),
            Some(Effort::Medium),
            Some(Effort::High),
            Some(Effort::XHigh),
            Some(Effort::Max),
            Some(Effort::Max),
            Some(Effort::Max),
        ]
    );
    // And back down to Default.
    for _ in 0..7 {
        harness.get_by_label("Less thinking").click();
        harness.run_steps(3);
    }
    assert_eq!(level(&harness), None);
    assert!(is_open(&harness));
}

#[test]
fn every_part_of_the_sheet_has_a_name() {
    // The harness fails any widget without an accessible name, so opening
    // the sheet in each of its states is the check.
    let ready = offering_effort(statuses(&["claude-code", "anthropic"]), &["claude-code"]);
    let (mut harness, _) = chat(
        ScriptedSource::new(ready)
            .with_provider(claude())
            .with_provider(api()),
        "names",
    );
    harness.state_mut().chat.controller_mut().toggle_favorite(
        "anthropic",
        Some("claude-sonnet-5-5"),
        "Sonnet 5.5",
    );
    press_chip(&mut harness);
    settle(&mut harness, |state| {
        matches!(
            state.chat.controller().models("anthropic"),
            Some(ModelList::Loaded(_))
        )
    });
    harness.run_steps(3);
    harness.get_by_label("Search models").type_text("zzz");
    harness.run_steps(3);
    assert!(is_open(&harness));
}

#[test]
fn the_chats_keys_are_free_in_the_editors_command_list() {
    use egui::{Key, KeyboardShortcut, Modifiers};
    use moshionly_app::commands::CommandId;
    let command = Modifiers::COMMAND;
    let mut chat_keys = vec![
        KeyboardShortcut::new(command, Key::L),
        KeyboardShortcut::new(command | Modifiers::SHIFT, Key::M),
        KeyboardShortcut::new(command | Modifiers::SHIFT, Key::F),
        KeyboardShortcut::new(command, Key::Enter),
    ];
    for key in [
        Key::Num1,
        Key::Num2,
        Key::Num3,
        Key::Num4,
        Key::Num5,
        Key::Num6,
        Key::Num7,
        Key::Num8,
        Key::Num9,
    ] {
        chat_keys.push(KeyboardShortcut::new(command, key));
    }
    for id in CommandId::ALL {
        let taken = id
            .shortcut()
            .into_iter()
            .chain(id.alternate_shortcuts().iter().copied());
        for shortcut in taken {
            assert!(
                !chat_keys.contains(&shortcut),
                "{} uses a key the chat needs",
                id.name()
            );
        }
    }
}

#[test]
fn tab_goes_from_the_search_to_the_rest_of_the_sheet_and_the_rows_are_not_stops() {
    // Every AI the sheet lists as not ready has a button of its own, which
    // is a stop too: with all of them ready the footer is the next one.
    let all = [
        "claude-code",
        "cursor-agent",
        "codex",
        "gemini-cli",
        "grok-build",
        "anthropic",
    ];
    let mut source = ScriptedSource::new(statuses(&all));
    for id in all {
        source = source.with_provider(ScriptedProvider::new(id, Vec::new()));
    }
    let (mut harness, _) = chat(source, "tab");
    press_chip(&mut harness);
    settle(&mut harness, |state| {
        matches!(
            state.chat.controller().models("anthropic"),
            Some(ModelList::Loaded(_))
        )
    });
    harness.run_steps(3);
    assert!(harness.get_by_label("Search models").is_focused());
    harness.key_press(Key::Tab);
    harness.run_steps(2);
    // Not a model row, a pill or a star: the next stop is the footer.
    assert!(harness.get_by_label("AI settings…").is_focused());
    harness.key_press_modifiers(Modifiers::SHIFT, Key::Tab);
    harness.run_steps(2);
    assert!(harness.get_by_label("Search models").is_focused());
}

#[test]
fn enter_with_the_sheet_open_picks_and_never_sends_the_draft() {
    let claude = claude();
    let source = ScriptedSource::new(statuses(&["claude-code"])).with_provider(claude.clone());
    let (mut harness, _) = chat(source, "enter-sheet");
    type_message(&mut harness, "a draft that must wait");
    press_chip(&mut harness);
    assert!(is_open(&harness));
    harness.key_press(Key::Enter);
    harness.run_steps(3);
    assert!(claude.requests().is_empty(), "Enter was for the sheet");
    assert!(!is_open(&harness));
    assert_eq!(
        harness.state_mut().chat.draft_mut().as_str(),
        "a draft that must wait"
    );
    // With the box back and the keyboard in it, Enter sends as usual.
    harness.key_press(Key::Enter);
    settle(&mut harness, |state| {
        idle(state) && !state.chat.controller().conversation().is_empty()
    });
    assert_eq!(claude.requests().len(), 1);
}

/// The model the settings say each AI uses, as `(claude-code, anthropic)`.
fn chosen_models(harness: &Harness<'static, State>) -> (Option<String>, Option<String>) {
    let settings = harness.state().chat.controller().settings();
    (
        settings.provider("claude-code").model().map(str::to_owned),
        settings.provider("anthropic").model().map(str::to_owned),
    )
}

#[test]
fn enter_on_a_focused_button_in_the_sheet_presses_it_and_picks_nothing() {
    let ready = offering_effort(statuses(&["claude-code", "anthropic"]), &["anthropic"]);
    let (mut harness, _) = chat(
        ScriptedSource::new(ready)
            .with_provider(claude())
            .with_provider(api()),
        "enter-button",
    );
    harness
        .state_mut()
        .chat
        .controller_mut()
        .select("anthropic", Some("claude-sonnet-5-5".into()));
    harness.run_steps(3);
    let before = chosen_models(&harness);
    press_chip(&mut harness);
    settle(&mut harness, |state| {
        matches!(
            state.chat.controller().models("anthropic"),
            Some(ModelList::Loaded(_))
        )
    });

    // A thinking level that has the keyboard is set by Enter, and the
    // highlighted row is not picked.
    harness.get_by_label("Thinking level High").focus();
    harness.run_steps(2);
    harness.key_press(Key::Enter);
    harness.run_steps(3);
    assert!(is_open(&harness), "Enter pressed the level, not a row");
    assert_eq!(chosen_models(&harness), before);
    assert_eq!(
        harness
            .state()
            .chat
            .controller()
            .settings()
            .provider("anthropic")
            .effort,
        Some(Effort::High)
    );

    // The footer's button opens the settings with Enter, and nothing is
    // picked.
    harness.get_by_label("AI settings…").focus();
    harness.run_steps(2);
    harness.key_press(Key::Enter);
    harness.run_steps(6);
    assert!(harness.state().chat.is_settings_open());
    assert_eq!(chosen_models(&harness), before);
}

#[test]
fn the_sheets_keys_wait_while_the_actions_panel_or_a_dialog_has_the_keyboard() {
    let (mut harness, _) = chat(source(&["claude-code", "anthropic"]), "palette");
    press_chip(&mut harness);
    settle(&mut harness, |state| {
        matches!(
            state.chat.controller().models("anthropic"),
            Some(ModelList::Loaded(_))
        )
    });
    let before = chosen_models(&harness);

    // The Actions panel is open over the window: it takes the arrows,
    // Enter, Escape and the numbers, and the sheet does nothing with them.
    harness.state_mut().keyboard_elsewhere = true;
    harness.run_steps(2);
    harness.key_press(Key::ArrowDown);
    harness.key_press(Key::Escape);
    harness.key_press(Key::Enter);
    press_command(&mut harness, Key::Num2);
    press_command(&mut harness, Key::Num3);
    harness.run_steps(3);
    assert!(is_open(&harness), "none of the keys was the sheet's");
    assert_eq!(chosen_models(&harness), before);
    harness.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::M);
    harness.run_steps(2);
    assert!(is_open(&harness), "nor was the key that closes it");

    // A dialog over the window is the same.
    harness.state_mut().keyboard_elsewhere = false;
    harness.state_mut().chat.open_settings();
    harness.run_steps(6);
    harness.key_press(Key::ArrowDown);
    harness.key_press(Key::Enter);
    harness.run_steps(3);
    assert!(is_open(&harness));
    assert_eq!(chosen_models(&harness), before);
    harness.state_mut().chat.close_settings();
    harness.run_steps(3);

    // With nothing over the window the same keys are the sheet's again.
    harness.get_by_label("Search models").focus();
    harness.run_steps(2);
    press_command(&mut harness, Key::Num3);
    harness.run_steps(3);
    assert!(!is_open(&harness));
    assert_eq!(
        harness
            .state()
            .chat
            .controller()
            .settings()
            .provider("claude-code")
            .model(),
        Some("sonnet")
    );
}

#[test]
fn a_press_outside_the_sheet_gives_the_keyboard_back_to_where_it_was() {
    let (mut harness, _) = chat(source(&["claude-code"]), "outside-focus");
    let press_blank = |harness: &mut Harness<'static, State>| {
        let blank = harness.get_by_label("Search models").rect().center() - vec2(0.0, 120.0);
        for pressed in [true, false] {
            harness.event(Event::PointerButton {
                pos: blank,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Modifiers::default(),
            });
        }
        harness.run_steps(3);
    };

    // Opened from the box: the box has the keyboard after a press outside.
    press_command(&mut harness, Key::L);
    harness.run_steps(2);
    assert!(harness.get_by_label("Message").is_focused());
    harness.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::M);
    harness.run_steps(2);
    assert!(is_open(&harness));
    press_blank(&mut harness);
    assert!(!is_open(&harness));
    assert!(harness.get_by_label("Message").is_focused());

    // Opened from the chip: the chip has it.
    press_chip(&mut harness);
    assert!(is_open(&harness));
    press_blank(&mut harness);
    assert!(!is_open(&harness));
    assert!(harness.get_by_label_contains("Model: ").is_focused());
}
