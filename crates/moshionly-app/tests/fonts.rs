//! The font picker, driven the way a person would: clicking the Font
//! field, typing in the search, moving with the arrow keys, and pressing
//! Enter or Escape.

mod font_support;

use egui::{Key, Modifiers};
use egui_kittest::kittest::Queryable as _;
use font_support::{
    family_of, font_of, harness, harness_with_box, open_font_field, press, rows, select, steps,
    undo_label,
};

#[test]
fn typing_in_the_search_and_pressing_enter_picks_the_font_as_one_undo_step() {
    let mut harness = harness(&[("a", "Playfair Display", 400)]);
    select(&mut harness, &["a"], &[]);
    // The file asks for a font this computer lacks; the field says so.
    open_font_field(&mut harness, "Playfair Display");

    harness.get_by_label("Search fonts").type_text("inter");
    harness.run();
    assert_eq!(rows(&harness), 1, "only Inter has that in its name");
    press(&mut harness, Key::Enter);

    assert_eq!(family_of(&harness, "a"), "Inter");
    assert_eq!(undo_label(&harness).as_deref(), Some("Undo Change font"));
    // Closed: no search box any more.
    assert!(harness.query_by_label("Search fonts").is_none());
    // One undo puts the old font back, and there is nothing before it.
    harness.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    harness.run();
    assert_eq!(family_of(&harness, "a"), "Playfair Display");
    assert_eq!(undo_label(&harness), None);
    // The family is among the recent ones, and the window will save it.
    assert_eq!(harness.state().settings().recent_fonts, ["Inter"]);
    assert!(harness.state_mut().take_settings_changed());
}

#[test]
fn the_search_finds_text_anywhere_in_a_name() {
    let mut harness = harness(&[("a", "Inter", 400)]);
    select(
        &mut harness,
        &["a"],
        &["Inter", "Lora", "Space Mono", "Roboto Mono"],
    );
    open_font_field(&mut harness, "Inter");
    harness.get_by_label("Search fonts").type_text("mono");
    harness.run();
    assert_eq!(rows(&harness), 2);
    // Enter takes the first of them.
    press(&mut harness, Key::Enter);
    assert_eq!(family_of(&harness, "a"), "Space Mono");
}

#[test]
fn arrow_keys_show_each_font_without_an_undo_step_and_enter_keeps_one() {
    let mut harness = harness(&[("a", "Inter", 400)]);
    select(&mut harness, &["a"], &["Inter", "Lora", "Space Mono"]);
    open_font_field(&mut harness, "Inter");

    press(&mut harness, Key::ArrowDown);
    assert_eq!(family_of(&harness, "a"), "Lora");
    press(&mut harness, Key::ArrowDown);
    assert_eq!(family_of(&harness, "a"), "Space Mono");
    press(&mut harness, Key::ArrowUp);
    assert_eq!(family_of(&harness, "a"), "Lora");
    // Nothing was recorded, though the layer has changed three times.
    assert_eq!(steps(&harness), 0);
    assert!(harness.state().editor().in_gesture());

    press(&mut harness, Key::Enter);
    assert_eq!(family_of(&harness, "a"), "Lora");
    assert!(!harness.state().editor().in_gesture());
    assert_eq!(undo_label(&harness).as_deref(), Some("Undo Change font"));
    harness.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    harness.run();
    assert_eq!(
        family_of(&harness, "a"),
        "Inter",
        "one undo undoes all of it"
    );
    assert_eq!(undo_label(&harness), None);
}

#[test]
fn escape_puts_every_selected_layer_back_as_it_was() {
    let mut harness = harness(&[("a", "Inter", 400), ("b", "Lora", 700)]);
    select(&mut harness, &["a", "b"], &["Inter", "Lora", "Space Mono"]);
    // The layers differ: the field says so.
    open_font_field(&mut harness, "Mixed");

    // Down through the project's two fonts and then the whole list.
    for _ in 0..4 {
        press(&mut harness, Key::ArrowDown);
    }
    assert_eq!(family_of(&harness, "a"), "Space Mono");
    assert_eq!(family_of(&harness, "b"), "Space Mono");
    assert_eq!(steps(&harness), 0);
    assert!(harness.state().inspector_tab() == moshionly_app::shell::InspectorTab::Design);

    press(&mut harness, Key::Escape);
    assert_eq!(font_of(&harness, "a"), ("Inter".to_owned(), 400));
    assert_eq!(font_of(&harness, "b"), ("Lora".to_owned(), 700));
    assert!(!harness.state().editor().in_gesture());
    assert_eq!(undo_label(&harness), None, "nothing to undo");
    assert!(harness.query_by_label("Search fonts").is_none(), "closed");
    assert!(
        !harness.state_mut().inspector_mut().is_previewing_font(),
        "the picker let go"
    );
}

#[test]
fn clicking_away_closes_the_picker_and_restores_the_font() {
    let mut harness = harness(&[("a", "Inter", 400)]);
    select(&mut harness, &["a"], &["Inter", "Lora"]);
    open_font_field(&mut harness, "Inter");
    press(&mut harness, Key::ArrowDown);
    assert_eq!(family_of(&harness, "a"), "Lora");
    assert_eq!(steps(&harness), 0);

    // On the empty part of the panel, below the sections.
    harness.hover_at(egui::pos2(1300.0, 880.0));
    harness.drag_at(egui::pos2(1300.0, 880.0));
    harness.drop_at(egui::pos2(1300.0, 880.0));
    harness.run();
    assert!(harness.query_by_label("Search fonts").is_none());
    assert_eq!(family_of(&harness, "a"), "Inter");
    assert_eq!(undo_label(&harness), None);
    assert!(!harness.state().editor().in_gesture());
}

#[test]
fn clicking_a_font_picks_it() {
    let mut harness = harness(&[("a", "Inter", 400)]);
    select(&mut harness, &["a"], &["Inter", "Lora", "Space Mono"]);
    open_font_field(&mut harness, "Inter");
    // "Lora" is listed once, under all fonts.
    harness.get_by_label("Lora").click();
    harness.run();
    assert_eq!(family_of(&harness, "a"), "Lora");
    assert_eq!(undo_label(&harness).as_deref(), Some("Undo Change font"));
    assert!(harness.query_by_label("Search fonts").is_none());
}

#[test]
fn a_thousand_fonts_draw_only_the_rows_on_screen_and_only_those_get_pictures() {
    let names: Vec<String> = (0..1500).map(|n| format!("Font {n:04}")).collect();
    let refs: Vec<&str> = names.iter().map(String::as_str).collect();
    let mut harness = harness(&[("a", "Inter", 400)]);
    select(&mut harness, &["a"], &refs);
    open_font_field(&mut harness, "Inter");
    harness.run_steps(8);
    let drawn = rows(&harness);
    assert!(
        (5..=40).contains(&drawn),
        "{drawn} rows are drawn of 1500 fonts"
    );
    // Pictures were only made for what was drawn, a few at a time.
    let pictures = harness.state_mut().inspector_mut().samples_mut().len();
    assert!(pictures <= 60, "{pictures} pictures for {drawn} rows");

    // Moving down far enough scrolls: the row under the keys is drawn.
    for _ in 0..30 {
        harness.key_press(Key::ArrowDown);
        harness.step();
    }
    harness.run_steps(4);
    assert!(rows(&harness) <= 40);
    harness.get_by_label("Font 0029");
}

#[test]
fn the_names_are_drawn_in_their_own_typeface() {
    // Inter is bundled, so its name can be drawn as a picture: after a few
    // frames the picker holds one.
    let mut harness = harness(&[("a", "Inter", 400)]);
    select(&mut harness, &["a"], &[]);
    open_font_field(&mut harness, "Inter");
    harness.run_steps(6);
    let pictures = harness.state_mut().inspector_mut().samples_mut().len();
    assert!(pictures >= 1, "the name of Inter was drawn from a picture");
}

#[test]
fn the_font_stays_shown_while_a_text_layer_and_another_kind_of_layer_are_selected() {
    // The Text section is there for a selection that holds text and a
    // rectangle too, and its font is shown on the text.
    let mut harness = harness_with_box(&[("a", "Inter", 400)]);
    select(
        &mut harness,
        &["a", "box"],
        &["Inter", "Lora", "Space Mono"],
    );
    open_font_field(&mut harness, "Inter");

    press(&mut harness, Key::ArrowDown);
    assert_eq!(family_of(&harness, "a"), "Lora");
    // Frames later nothing has put it back: it is a preview until Enter
    // or Escape.
    harness.run_steps(6);
    assert_eq!(family_of(&harness, "a"), "Lora");
    assert!(harness.state_mut().inspector_mut().is_previewing_font());
    assert!(harness.state().editor().in_gesture());
    harness.get_by_label("Search fonts");
    press(&mut harness, Key::ArrowDown);
    assert_eq!(family_of(&harness, "a"), "Space Mono");
    assert_eq!(steps(&harness), 0);

    // Enter keeps one step for it.
    press(&mut harness, Key::Enter);
    assert_eq!(family_of(&harness, "a"), "Space Mono");
    assert_eq!(undo_label(&harness).as_deref(), Some("Undo Change font"));
    harness.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    harness.run();
    assert_eq!(family_of(&harness, "a"), "Inter");
    assert_eq!(undo_label(&harness), None);
}

#[test]
fn escape_puts_the_text_back_when_another_kind_of_layer_is_selected_with_it() {
    let mut harness = harness_with_box(&[("a", "Inter", 400)]);
    select(
        &mut harness,
        &["a", "box"],
        &["Inter", "Lora", "Space Mono"],
    );
    open_font_field(&mut harness, "Inter");
    press(&mut harness, Key::ArrowDown);
    harness.run_steps(4);
    assert_eq!(family_of(&harness, "a"), "Lora");
    press(&mut harness, Key::Escape);
    assert_eq!(family_of(&harness, "a"), "Inter");
    assert_eq!(undo_label(&harness), None);
    assert!(!harness.state().editor().in_gesture());
}

#[test]
fn enter_on_the_focused_font_field_opens_the_picker_and_chooses_nothing() {
    let mut harness = harness(&[("a", "Inter", 400)]);
    select(&mut harness, &["a"], &["Inter", "Lora"]);
    // The keyboard is on the field, as after tabbing to it.
    harness.get_by_label("Font: Inter").focus();
    harness.run();
    assert!(harness.query_by_label("Search fonts").is_none());

    press(&mut harness, Key::Enter);
    harness.get_by_label("Search fonts");
    assert!(harness.state().settings().recent_fonts.is_empty());
    assert!(!harness.state_mut().take_settings_changed());
    assert_eq!(undo_label(&harness), None);
    assert_eq!(family_of(&harness, "a"), "Inter");

    // In the open panel Enter does choose: the first press only opened it.
    press(&mut harness, Key::ArrowDown);
    press(&mut harness, Key::Enter);
    assert!(harness.query_by_label("Search fonts").is_none());
    assert_eq!(family_of(&harness, "a"), "Lora");
    assert_eq!(harness.state().settings().recent_fonts, ["Lora"]);
}

#[test]
fn space_on_the_focused_font_field_opens_the_picker_too() {
    let mut harness = harness(&[("a", "Inter", 400)]);
    select(&mut harness, &["a"], &["Inter", "Lora"]);
    harness.get_by_label("Font: Inter").focus();
    harness.run();
    press(&mut harness, Key::Space);
    harness.get_by_label("Search fonts");
    assert_eq!(family_of(&harness, "a"), "Inter");
}
