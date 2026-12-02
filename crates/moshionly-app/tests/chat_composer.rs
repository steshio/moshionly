//! The message box grows with what is typed and scrolls past its cap, and
//! the line being typed stays in view.
//!
//! These drive the real panel without a window and read what the box
//! reports about itself after each frame.

mod chat_support;

use std::sync::Arc;

use egui::{Event, Key, Modifiers, vec2};
use egui_kittest::{Harness, kittest::Queryable as _};
use moshionly_ai::ImageData;
use moshionly_app::chat::testing::{ScriptedProvider, Step};
use moshionly_app::chat::{AgentLight, ComposerReport};

use chat_support::{State, add_layers, harness_sized, idle, ready, settle, type_message};

/// The panel in a window of `size`, with the box focused.
fn focused(size: egui::Vec2) -> Harness<'static, State> {
    let mut harness = harness_sized(ready(&["anthropic"]), Arc::default(), size);
    harness.get_by_label("Message").click();
    harness.run_steps(2);
    harness
}

fn report(harness: &Harness<'static, State>) -> ComposerReport {
    harness.state().chat.composer_report()
}

fn text_h(harness: &Harness<'static, State>) -> f32 {
    report(harness).layout.expect("the box was drawn").text_h
}

/// A line of about `chars` characters made of short words, so that it
/// wraps in many places.
fn words(chars: usize) -> String {
    let mut text = String::new();
    let mut n = 0;
    while text.len() < chars {
        text.push_str(["fade", "the", "title", "in", "slowly"][n % 5]);
        text.push(' ');
        n += 1;
    }
    text.truncate(chars);
    text
}

/// Frames the box needs to take in a change and scroll to the caret: the
/// text is taken in, then the box is as big as the text, then it scrolls.
const SETTLE: usize = 5;

fn paste(harness: &mut Harness<'static, State>, text: &str) {
    harness.event(Event::Paste(text.to_owned()));
    harness.run_steps(SETTLE);
}

fn caret_is_in_view(harness: &Harness<'static, State>, what: &str) {
    let report = report(harness);
    assert!(
        report.caret_in_view,
        "the caret is out of sight after {what}: {report:?}"
    );
    // The part of the text that scrolls is exactly the box's text area. An
    // area that believes it is taller than that never scrolls to the
    // lines it cannot show.
    let text_h = report.layout.unwrap().text_h;
    assert!(
        (report.viewport_h - text_h).abs() < 0.5,
        "the scrolled part is {} tall in a text area {text_h} tall",
        report.viewport_h
    );
}

#[test]
fn an_empty_box_shows_two_lines() {
    let harness = focused(vec2(320.0, 700.0));
    let report = report(&harness);
    let layout = report.layout.unwrap();
    assert_eq!((layout.rows, layout.text_h), (2, 40.0));
    assert_eq!(layout.row_h, 20.0);
    // The field itself is that tall too, so a click anywhere in it types.
    let field = harness.get_by_label("Message").rect();
    assert!((field.height() - 40.0).abs() < 1.0, "{field:?}");
}

#[test]
fn a_long_line_without_a_line_break_grows_the_box() {
    let mut harness = focused(vec2(320.0, 700.0));
    let before = text_h(&harness);
    paste(&mut harness, &words(200));
    let report = report(&harness);
    let layout = report.layout.unwrap();
    assert!(
        layout.text_h > before,
        "200 characters wrap onto more than two lines: {layout:?}"
    );
    // The box has exactly the lines the text field laid the text out in.
    assert_eq!(layout.rows, report.galley_rows.clamp(2, layout.max_rows));
    caret_is_in_view(&harness, "a long paste");
}

#[test]
fn forty_lines_stop_at_the_cap_and_scroll() {
    let mut harness = focused(vec2(320.0, 700.0));
    let lines: Vec<String> = (1..=40).map(|n| format!("line {n}")).collect();
    paste(&mut harness, &lines.join("\n"));
    let report = report(&harness);
    assert_eq!(report.layout.unwrap().text_h, 160.0, "{report:?}");
    assert!(report.scroll_offset > 0.0, "the text scrolls: {report:?}");
    assert!(report.content_h > report.viewport_h);
    caret_is_in_view(&harness, "pasting forty lines");
}

#[test]
fn shift_enter_never_pushes_the_box_past_its_cap() {
    let mut harness = focused(vec2(320.0, 700.0));
    harness.get_by_label("Message").type_text("start");
    harness.run_steps(2);
    for press in 1..=12 {
        harness.key_press_modifiers(Modifiers::SHIFT, Key::Enter);
        harness.run_steps(SETTLE);
        assert!(text_h(&harness) <= 160.0, "after {press} presses");
        caret_is_in_view(&harness, &format!("Shift+Enter number {press}"));
    }
    assert_eq!(text_h(&harness), 160.0);
    assert!(report(&harness).scroll_offset > 0.0);
}

#[test]
fn typing_at_the_end_of_long_text_keeps_the_end_in_view() {
    let mut harness = focused(vec2(320.0, 700.0));
    paste(&mut harness, &words(900));
    for piece in ["and then", " more words", " at the end"] {
        harness.get_by_label("Message").type_text(piece);
        harness.run_steps(SETTLE);
        let report = report(&harness);
        assert!(
            report.scroll_offset + report.viewport_h >= report.content_h - 1.0,
            "the end is in view after typing {piece:?}: {report:?}"
        );
        caret_is_in_view(&harness, "typing");
    }
}

#[test]
fn typing_in_the_middle_of_long_text_keeps_the_caret_in_view_and_does_not_jump_to_the_end() {
    let mut harness = focused(vec2(320.0, 700.0));
    // About sixty lines: far more than the eight the box shows.
    paste(&mut harness, &words(3000));
    let at_the_end = report(&harness);
    assert!(at_the_end.scroll_offset > 0.0, "{at_the_end:?}");
    // Up to the start, then a little way down, in the middle of the text.
    harness.key_press_modifiers(Modifiers::COMMAND, Key::ArrowUp);
    harness.run_steps(SETTLE);
    for _ in 0..20 {
        harness.key_press(Key::ArrowDown);
    }
    harness.key_press(Key::Home);
    harness.run_steps(SETTLE);
    let before = report(&harness);
    assert!(
        before.scroll_offset + before.viewport_h < before.content_h - 1.0,
        "the caret is in the middle, not at the end: {before:?}"
    );
    caret_is_in_view(&harness, "moving into the middle");

    harness.get_by_label("Message").type_text("xyz");
    harness.run_steps(SETTLE);
    caret_is_in_view(&harness, "typing in the middle");
    let after = report(&harness);
    assert!(
        harness.state_mut().chat.draft_mut().contains("xyz"),
        "the text was typed"
    );
    // The box did not jump to the end of the text to show what was typed.
    assert!(
        after.scroll_offset + after.viewport_h < after.content_h - 1.0,
        "the box jumped to the end: {after:?}"
    );
    assert!(
        after.scroll_offset < at_the_end.scroll_offset,
        "still near where the caret is: {after:?}"
    );
    // The box is as tall as it was: it is capped already.
    assert_eq!(text_h(&harness), 160.0);

    // More typing keeps the caret in sight at every key.
    for piece in ["a", "b", "c", " d"] {
        harness.get_by_label("Message").type_text(piece);
        harness.run_steps(SETTLE);
        caret_is_in_view(&harness, &format!("typing {piece:?} in the middle"));
    }
}

#[test]
fn the_box_shrinks_and_scrolls_back_when_text_is_deleted() {
    let mut harness = focused(vec2(320.0, 700.0));
    let lines: Vec<String> = (1..=40).map(|n| format!("line {n}")).collect();
    paste(&mut harness, &lines.join("\n"));
    let full = report(&harness);
    assert_eq!(full.layout.unwrap().text_h, 160.0, "{full:?}");
    assert!(full.scroll_offset > 0.0, "{full:?}");

    // Select the last thirty-five lines by key and delete them: five are
    // left, so the box is five lines tall and the text no longer scrolls.
    for _ in 0..35 {
        harness.key_press_modifiers(Modifiers::SHIFT, Key::ArrowUp);
    }
    harness.run_steps(SETTLE);
    harness.key_press(Key::Backspace);
    harness.run_steps(SETTLE);
    let fewer = report(&harness);
    let layout = fewer.layout.unwrap();
    assert!(
        layout.text_h < 160.0 && layout.rows >= 2,
        "the box did not shrink: {fewer:?}"
    );
    assert_eq!(layout.rows, fewer.galley_rows.clamp(2, layout.max_rows));
    assert!(
        fewer.scroll_offset < 0.5,
        "a stale scroll offset is left: {fewer:?}"
    );
    caret_is_in_view(&harness, "deleting most of the lines");

    // Everything: two lines, nothing scrolled.
    harness.key_press_modifiers(Modifiers::COMMAND, Key::A);
    harness.key_press(Key::Backspace);
    harness.run_steps(SETTLE);
    let none = report(&harness);
    assert_eq!(none.layout.unwrap().text_h, 40.0, "{none:?}");
    assert!(none.scroll_offset < 0.5, "{none:?}");
    caret_is_in_view(&harness, "deleting everything");
}

#[test]
fn moving_the_caret_by_key_keeps_it_in_view() {
    let mut harness = focused(vec2(320.0, 700.0));
    let lines: Vec<String> = (1..=40).map(|n| format!("line {n}")).collect();
    paste(&mut harness, &lines.join("\n"));
    let at_the_end = report(&harness).scroll_offset;
    for (what, modifiers, key) in [
        ("Command and Up", Modifiers::COMMAND, Key::ArrowUp),
        ("Command and Down", Modifiers::COMMAND, Key::ArrowDown),
        ("Home", Modifiers::NONE, Key::Home),
        ("End", Modifiers::NONE, Key::End),
        ("Up", Modifiers::NONE, Key::ArrowUp),
        ("Command and Up", Modifiers::COMMAND, Key::ArrowUp),
        ("Down", Modifiers::NONE, Key::ArrowDown),
    ] {
        harness.key_press_modifiers(modifiers, key);
        harness.run_steps(SETTLE);
        caret_is_in_view(&harness, what);
    }
    // Going up to the start really scrolled back.
    harness.key_press_modifiers(Modifiers::COMMAND, Key::ArrowUp);
    harness.run_steps(SETTLE);
    assert!(report(&harness).scroll_offset < at_the_end);
}

#[test]
fn a_short_panel_still_scrolls_to_the_caret() {
    // On a short tab with something above the text the box is at most three
    // lines: 60 points, less than the 64 an unconfigured scroll area
    // assumes it needs, which once hid the lines past the second.
    let mut harness = focused(vec2(280.0, 380.0));
    harness.state_mut().chat.attach(ImageData::png(vec![1]));
    harness.run_steps(SETTLE);
    harness.get_by_label("Message").click();
    harness.run_steps(2);
    let lines: Vec<String> = (1..=6).map(|n| format!("line {n}")).collect();
    paste(&mut harness, &lines.join("\n"));
    let six = report(&harness);
    let layout = six.layout.unwrap();
    assert_eq!((layout.max_rows, layout.text_h), (3, 60.0), "{six:?}");
    assert!(six.scroll_offset > 0.0, "{six:?}");
    caret_is_in_view(&harness, "six lines on a short panel");

    // Three lines fit the three lines of the box: nothing scrolls.
    let mut harness = focused(vec2(280.0, 380.0));
    paste(&mut harness, "one\ntwo\nthree");
    let three = report(&harness);
    assert_eq!(three.layout.unwrap().rows, 3);
    assert!(
        three.caret_in_view && three.scroll_offset < 0.5,
        "{three:?}"
    );
}

#[test]
fn the_measured_height_is_the_height_drawn_at_every_width() {
    for width in [200.0, 280.0, 320.0, 480.0] {
        let mut harness = focused(vec2(width, 700.0));
        for chars in [10, 80, 200, 600] {
            paste(&mut harness, &words(chars));
            let drawn = report(&harness);
            let layout = drawn.layout.unwrap();
            assert_eq!(
                layout.rows,
                drawn.galley_rows.clamp(2, layout.max_rows),
                "{chars} characters at {width} wide: {drawn:?}"
            );
            harness.key_press_modifiers(Modifiers::COMMAND, Key::A);
            harness.key_press(Key::Backspace);
            harness.run_steps(SETTLE);
            // Everything gone: back to two lines, scrolled to the top.
            let after = report(&harness);
            assert_eq!(
                after.layout.unwrap().text_h,
                40.0,
                "{chars} characters deleted at {width} wide: {after:?}"
            );
            assert!(after.scroll_offset < 0.5, "{after:?}");
            caret_is_in_view(&harness, "deleting it all");
        }
    }
}

#[test]
fn a_draft_ending_in_a_line_break_counts_the_empty_line() {
    let mut harness = focused(vec2(320.0, 700.0));
    paste(&mut harness, "one\ntwo\nthree\n");
    let report = report(&harness);
    assert_eq!(report.galley_rows, 4, "{report:?}");
    assert_eq!(report.layout.unwrap().rows, 4);
    caret_is_in_view(&harness, "a trailing line break");
}

#[test]
fn pictures_above_the_text_take_their_own_room() {
    let mut harness = focused(vec2(320.0, 700.0));
    let without = report(&harness).layout.unwrap();
    harness.state_mut().chat.attach(ImageData::png(vec![1]));
    harness.run_steps(SETTLE);
    let with = report(&harness).layout.unwrap();
    assert_eq!(without.ctx_h, 0.0);
    assert_eq!(with.ctx_h, 44.0);
    assert_eq!(with.total_h - without.total_h, 44.0);
    assert_eq!(with.text_h, without.text_h);
}

#[test]
fn the_box_is_still_two_lines_after_sending() {
    let provider = ScriptedProvider::new("anthropic", vec![Step::text("On it.")]);
    let mut harness = harness_sized(
        ready(&["anthropic"]).with_provider(provider),
        Arc::default(),
        vec2(320.0, 700.0),
    );
    type_message(&mut harness, &words(300));
    harness.run_steps(SETTLE);
    assert!(text_h(&harness) > 40.0);
    harness.key_press(Key::Enter);
    settle(&mut harness, |state| {
        idle(state) && !state.chat.controller().conversation().is_empty()
    });
    assert_eq!(text_h(&harness), 40.0);
    assert!(
        harness
            .state()
            .chat
            .controller()
            .conversation()
            .messages()
            .len()
            == 2
    );
}

/// A panel `size` big, in Claude Code with the agent connection off, a layer
/// selected, an answer arriving, one message waiting, a note above the box and
/// forty lines drafted: every extra the box can carry.
fn loaded(size: egui::Vec2) -> Harness<'static, State> {
    let provider = ScriptedProvider::new(
        "claude-code",
        vec![Step::text("Working on it"), Step::WaitForStop],
    );
    let mut harness = harness_sized(
        ready(&["claude-code"]).with_provider(provider),
        Arc::default(),
        size,
    );
    harness.state_mut().agents = Some((
        AgentLight::Off,
        "Agents cannot connect: turned off".to_owned(),
    ));
    let ids = add_layers(&mut harness, 1);
    harness.state_mut().selection = ids;
    harness.run_steps(3);
    type_message(&mut harness, "Make it bounce");
    harness.key_press(Key::Enter);
    settle(&mut harness, |state| {
        let messages = state.chat.controller().conversation().messages();
        messages.len() == 2 && messages[1].text() == "Working on it"
    });
    // One message waits, and a second Enter says so.
    type_message(&mut harness, "Then fade it out");
    harness.key_press(Key::Enter);
    harness.run_steps(2);
    type_message(&mut harness, "And one more thing");
    harness.key_press(Key::Enter);
    harness.run_steps(2);
    let lines: Vec<String> = (1..=40).map(|n| format!("line {n}")).collect();
    paste(&mut harness, &lines.join("\n"));
    harness
}

#[test]
fn a_tall_tab_shows_every_extra_the_box_can_carry() {
    let harness = loaded(vec2(280.0, 700.0));
    assert!(harness.state().chat.queued().is_some());
    assert!(
        harness
            .query_by_label_contains("cannot edit this file until the agent connection is on")
            .is_some(),
        "the banner"
    );
    assert!(harness.query_by_label_contains("Selection: Card").is_some());
    assert!(
        harness
            .query_by_label_contains("Next message: Then fade it out")
            .is_some(),
        "the waiting message"
    );
    assert!(
        harness
            .query_by_label_contains("One message is already waiting.")
            .is_some(),
        "the note"
    );
    assert!(
        harness.query_by_label("Working…").is_some(),
        "the status line"
    );
    assert!(harness.state().chat.conversation_height() >= 96.0);
}

#[test]
fn a_short_tab_with_every_extra_keeps_the_conversation_and_the_buttons_in_sight() {
    // 280 by 380 with all of them showing.
    let harness = loaded(vec2(280.0, 380.0));
    let layout = report(&harness).layout.unwrap();
    assert_eq!(layout.max_rows, 3, "{layout:?}");
    let conversation = harness.state().chat.conversation_height();
    assert!(
        conversation >= 96.0,
        "the conversation is only {conversation} tall"
    );
    // The row of buttons is inside the panel: Stop, and the model button.
    let panel = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), vec2(280.0, 380.0));
    let stop = harness.get_by_label("Stop").rect();
    assert!(panel.contains_rect(stop), "Stop is outside: {stop:?}");
    let chip = harness.get_by_label_contains("Model: ").rect();
    assert!(
        panel.contains_rect(chip),
        "the model button is outside: {chip:?}"
    );
    let text = report(&harness).viewport;
    assert!(panel.contains_rect(text), "the text is outside: {text:?}");
    // What was held back is still held, whether or not its card shows.
    assert!(harness.state().chat.queued().is_some());
}

#[test]
fn what_hangs_on_the_box_gives_way_in_order_as_the_tab_gets_shorter() {
    let mut seen = Vec::new();
    for height in [700.0, 520.0, 440.0, 380.0, 300.0] {
        let harness = loaded(vec2(280.0, height));
        let layout = report(&harness).layout.unwrap();
        let panel = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), vec2(280.0, height));
        let stop = harness.get_by_label("Stop").rect();
        assert!(
            panel.contains_rect(stop),
            "{height}: Stop is outside: {stop:?}"
        );
        // Whatever the tab, the conversation keeps its least height while
        // the box can still shorten, or the box is as short as it gets.
        let conversation = harness.state().chat.conversation_height();
        assert!(
            conversation >= 96.0 || layout.rows == 2,
            "{height}: conversation {conversation} with {} rows",
            layout.rows
        );
        seen.push((
            height,
            harness.query_by_label("Working…").is_some(),
            harness
                .query_by_label_contains("cannot edit this file")
                .is_some(),
            harness
                .query_by_label_contains("One message is already waiting.")
                .is_some(),
            harness.query_by_label_contains("Next message").is_some(),
        ));
    }
    // (height, status line, banner, note, waiting card): each goes before
    // the next, and none comes back on a shorter tab.
    for pair in seen.windows(2) {
        let (taller, shorter) = (pair[0], pair[1]);
        for (was, is) in [
            (taller.1, shorter.1),
            (taller.2, shorter.2),
            (taller.3, shorter.3),
            (taller.4, shorter.4),
        ] {
            assert!(was || !is, "something came back on a shorter tab: {seen:?}");
        }
    }
}
