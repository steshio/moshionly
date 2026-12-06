//! The font picker, driven the way a person would: clicking the Font
//! field, typing in the search, moving with the arrow keys, and pressing
//! Enter or Escape.

mod font_support;

use egui::{Key, Modifiers, Pos2, pos2};
use egui_kittest::kittest::Queryable as _;
use font_support::{
    family_of, font_of, harness, harness_with_box, open_font_field, press, rows, select, steps,
    undo_label,
};
use moshionly_app::shell::InspectorTab;
use moshionly_core::{Edit, NodeId, model::NodeData};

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
    // Inter is the one family here that the renderer can draw; the rest
    // are names it has never heard of, which a row says in plain text.
    let names: Vec<String> = (0..1500).map(|n| format!("Font {n:04}")).collect();
    let mut refs: Vec<&str> = vec!["Inter"];
    refs.extend(names.iter().map(String::as_str));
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
    let samples = harness.state_mut().inspector_mut().samples_mut();
    let (pictures, pictured) = (samples.len(), samples.pictured());
    assert!(pictures <= 60, "{pictures} pictures for {drawn} rows");
    assert!(
        pictured >= 1,
        "the rows have pictures to draw, not just text"
    );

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
    // Counted by the pictures that exist: a family that cannot be pictured
    // is kept too, and its row says its name in plain text.
    let pictured = harness.state_mut().inspector_mut().samples_mut().pictured();
    assert!(pictured >= 1, "the name of Inter was drawn from a picture");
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

/// A text layer "a" in Inter selected, its Font field open and Lora shown
/// on it by the arrow key.
fn previewing_lora() -> egui_kittest::Harness<'static, moshionly_app::shell::Shell> {
    let mut harness = harness(&[("a", "Inter", 400)]);
    select(&mut harness, &["a"], &["Inter", "Lora", "Space Mono"]);
    open_font_field(&mut harness, "Inter");
    press(&mut harness, Key::ArrowDown);
    assert_eq!(family_of(&harness, "a"), "Lora");
    assert!(harness.state_mut().inspector_mut().is_previewing_font());
    harness
}

/// The preview is gone: the font is back, nothing is open or recorded, and
/// the next edit is a step of its own, not part of the preview's.
fn assert_put_back(harness: &mut egui_kittest::Harness<'_, moshionly_app::shell::Shell>) {
    assert_eq!(family_of(harness, "a"), "Inter");
    assert!(!harness.state_mut().inspector_mut().is_previewing_font());
    assert!(!harness.state().editor().in_gesture());
    assert_eq!(steps(harness), 0);
    assert_eq!(undo_label(harness), None);
    assert!(harness.state().settings().recent_fonts.is_empty());
    harness
        .state_mut()
        .editor_mut()
        .apply("Change opacity", &[Edit::set("a", "opacity", 0.5)])
        .expect("the edit applies");
    harness.run();
    assert_eq!(steps(harness), 1, "its own step");
    assert_eq!(undo_label(harness).as_deref(), Some("Undo Change opacity"));
}

#[test]
fn switching_to_the_animate_tab_puts_the_previewed_font_back() {
    let mut harness = previewing_lora();
    harness.get_by_label("Animate").click();
    harness.run();
    assert_eq!(harness.state().inspector_tab(), InspectorTab::Animate);
    // Back on Design the picker is not still open on a font that is gone.
    harness.get_by_label("Design").click();
    harness.run();
    assert_eq!(harness.state().inspector_tab(), InspectorTab::Design);
    assert!(harness.query_by_label("Search fonts").is_none());
    assert_put_back(&mut harness);
}

#[test]
fn a_tab_that_changes_without_a_click_puts_the_previewed_font_back_too() {
    // A shortcut or a command shows the Animate tab: nothing was pressed
    // away from the picker, it just stops being drawn.
    let mut harness = previewing_lora();
    harness.state_mut().inspector_mut().tab = InspectorTab::Animate;
    harness.run();
    harness.run_steps(3);
    assert_eq!(family_of(&harness, "a"), "Inter");
    harness.state_mut().inspector_mut().tab = InspectorTab::Design;
    harness.run();
    assert!(harness.query_by_label("Search fonts").is_none());
    assert_put_back(&mut harness);
}

#[test]
fn folding_the_text_section_puts_the_previewed_font_back() {
    let mut harness = previewing_lora();
    // The section's title is above its first row, the Font field.
    let field = harness.get_by_label("Font: Lora").rect();
    harness.hover_at(pos2(field.left() + 8.0, field.top() - 22.0));
    harness.drag_at(pos2(field.left() + 8.0, field.top() - 22.0));
    harness.drop_at(pos2(field.left() + 8.0, field.top() - 22.0));
    harness.run();
    assert!(
        harness.query_by_label_contains("Font: ").is_none(),
        "the section is folded"
    );
    // Unfolded again: the picker is closed and the font is the old one.
    harness.hover_at(pos2(field.left() + 8.0, field.top() - 22.0));
    harness.drag_at(pos2(field.left() + 8.0, field.top() - 22.0));
    harness.drop_at(pos2(field.left() + 8.0, field.top() - 22.0));
    harness.run();
    harness.get_by_label("Font: Inter");
    assert!(harness.query_by_label("Search fonts").is_none());
    assert_put_back(&mut harness);
}

/// Where a point of the canvas is on screen.
fn on_screen(
    harness: &egui_kittest::Harness<'_, moshionly_app::shell::Shell>,
    world: Pos2,
) -> Pos2 {
    let shell = harness.state();
    let canvas = shell.canvas_rect().expect("the canvas has been drawn");
    shell.camera().world_to_screen(canvas, world)
}

fn position_of(harness: &egui_kittest::Harness<'_, moshionly_app::shell::Shell>) -> (f64, f64) {
    let document = harness.state().editor().document();
    match &document.get(&NodeId::from("a")).expect("the layer").data {
        NodeData::Text(text) => (text.layer.x, text.layer.y),
        _ => panic!("a is not text"),
    }
}

#[test]
fn dragging_on_the_canvas_puts_the_previewed_font_back_and_moves_the_layer() {
    let mut harness = previewing_lora();
    let (x, y) = position_of(&harness);
    // The selected text, "Hello" at the top left of the scene.
    let from = on_screen(&harness, pos2(x as f32 + 8.0, y as f32 + 8.0));
    harness.hover_at(from);
    harness.drag_at(from);
    for step in 1..=4 {
        harness.hover_at(from + egui::vec2(15.0, 10.0) * step as f32);
        harness.run();
    }
    harness.drop_at(from + egui::vec2(60.0, 40.0));
    harness.run();
    let (moved_x, _) = position_of(&harness);
    assert!(moved_x > x + 20.0, "the layer moved: {x} to {moved_x}");

    // The move is the only step: the font was never kept.
    assert_eq!(family_of(&harness, "a"), "Inter");
    assert!(!harness.state_mut().inspector_mut().is_previewing_font());
    assert!(!harness.state().editor().in_gesture());
    assert_eq!(steps(&harness), 1);
    assert_eq!(undo_label(&harness).as_deref(), Some("Undo Move"));
    assert!(harness.query_by_label("Search fonts").is_none());
    harness.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    harness.run();
    assert_eq!(position_of(&harness), (x, y));
    assert_eq!(family_of(&harness, "a"), "Inter");
    assert_eq!(undo_label(&harness), None);
}

#[test]
fn pressing_in_the_panel_keeps_the_preview_and_a_click_on_a_font_keeps_one_step() {
    let mut harness = previewing_lora();
    // A press on the search box is inside the panel.
    harness.get_by_label("Search fonts").click();
    harness.run();
    assert_eq!(family_of(&harness, "a"), "Lora");
    assert!(harness.state_mut().inspector_mut().is_previewing_font());
    assert_eq!(steps(&harness), 0);
    harness.get_by_label("Space Mono").click();
    harness.run();
    assert_eq!(family_of(&harness, "a"), "Space Mono");
    assert_eq!(steps(&harness), 1);
    assert_eq!(undo_label(&harness).as_deref(), Some("Undo Change font"));
    harness.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    harness.run();
    assert_eq!(family_of(&harness, "a"), "Inter");
    assert_eq!(undo_label(&harness), None);
}

#[test]
fn a_search_that_finds_nothing_says_so_and_enter_puts_the_font_back() {
    let mut harness = harness(&[("a", "Inter", 400)]);
    select(&mut harness, &["a"], &["Inter", "Lora", "Space Mono"]);
    open_font_field(&mut harness, "Inter");
    press(&mut harness, Key::ArrowDown);
    assert_eq!(family_of(&harness, "a"), "Lora");

    harness.get_by_label("Search fonts").type_text("zzzz");
    harness.run();
    assert_eq!(rows(&harness), 0, "no font has that in its name");
    harness.get_by_label("Search fonts");

    // A click on the empty panel does nothing: the panel is still open and
    // the font is still the one being shown.
    let search = harness.get_by_label("Search fonts").rect();
    let on_the_message = search.center() + egui::vec2(0.0, 50.0);
    harness.hover_at(on_the_message);
    harness.drag_at(on_the_message);
    harness.drop_at(on_the_message);
    harness.run();
    harness.get_by_label("Search fonts");
    assert_eq!(family_of(&harness, "a"), "Lora");
    assert_eq!(steps(&harness), 0);

    // Enter has nothing to choose: it closes the panel as Escape does.
    press(&mut harness, Key::Enter);
    assert!(harness.query_by_label("Search fonts").is_none());
    assert_eq!(family_of(&harness, "a"), "Inter");
    assert_eq!(undo_label(&harness), None);
    assert!(!harness.state().editor().in_gesture());
    assert!(harness.state().settings().recent_fonts.is_empty());
    assert!(!harness.state_mut().take_settings_changed());
}

#[test]
fn enter_on_a_search_that_finds_nothing_changes_nothing_when_nothing_was_shown() {
    let mut harness = harness(&[("a", "Inter", 400)]);
    select(&mut harness, &["a"], &["Inter", "Lora"]);
    open_font_field(&mut harness, "Inter");
    harness.get_by_label("Search fonts").type_text("zzzz");
    harness.run();
    press(&mut harness, Key::Enter);
    assert!(harness.query_by_label("Search fonts").is_none());
    assert_eq!(family_of(&harness, "a"), "Inter");
    assert_eq!(undo_label(&harness), None);
    assert!(harness.state().settings().recent_fonts.is_empty());
}
