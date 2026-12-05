//! The notice that fonts are missing while editing, and the Replace fonts
//! dialog it opens.

mod font_support;

use egui::{Key, Modifiers};
use egui_kittest::kittest::Queryable as _;
use font_support::{family_of, font_of, harness, installed, press, undo_label};
use moshionly_app::commands::CommandId;

#[test]
fn a_notice_says_which_fonts_are_missing_while_editing() {
    let mut harness = harness(&[
        ("a", "Playfair Display", 700),
        ("b", "Playfair Display", 400),
        ("c", "Zapfino", 400),
        ("d", "Inter", 400),
    ]);
    harness.get_by_label("2 fonts are missing");
    harness.get_by_label("Replace fonts…");
    assert_eq!(harness.state_mut().missing_font_count(), 2);

    // It can be hidden, and stays hidden while the same fonts are missing.
    harness.get_by_label("Hide this").click();
    harness.run();
    assert!(harness.query_by_label("2 fonts are missing").is_none());
    harness.run();
    assert!(harness.query_by_label("Replace fonts…").is_none());
}

#[test]
fn no_notice_when_every_font_is_there() {
    let harness = harness(&[("a", "Inter", 400), ("b", "inter", 700)]);
    assert!(harness.query_by_label("Replace fonts…").is_none());
    assert!(harness.query_by_label_contains("missing").is_none());
}

#[test]
fn the_replace_fonts_dialog_replaces_every_missing_font_in_one_undo_step() {
    let mut harness = harness(&[
        ("a", "Playfair Display", 700),
        ("b", "Playfair Display", 700),
        ("c", "Zapfino", 400),
        ("d", "Inter", 400),
    ]);
    harness
        .state_mut()
        .inspector_mut()
        .set_families(vec![installed("Inter"), installed("Lora")]);
    harness.run();
    harness.get_by_label("Replace fonts…").click();
    harness.run();
    assert!(harness.state().is_replacing_fonts());

    // Nothing chosen yet: Replace does nothing.
    harness.get_by_label("Replace").click();
    harness.run();
    assert!(harness.state().is_replacing_fonts());
    assert_eq!(undo_label(&harness), None);

    for (missing, typed) in [
        ("Playfair Display, Bold · 700", "inter"),
        ("Zapfino, Regular · 400", "inter"),
    ] {
        harness
            .get_by_label_contains(&format!("Replacement for {missing}"))
            .click();
        harness.run();
        harness.get_by_label("Search fonts").type_text(typed);
        harness.run();
        press(&mut harness, Key::Enter);
    }
    harness.get_by_label("Replace").click();
    harness.run();

    assert!(!harness.state().is_replacing_fonts());
    // Both layers in the missing family took the weight nearest their own.
    assert_eq!(font_of(&harness, "a"), ("Inter".to_owned(), 700));
    assert_eq!(font_of(&harness, "b"), ("Inter".to_owned(), 700));
    assert_eq!(font_of(&harness, "c"), ("Inter".to_owned(), 400));
    assert_eq!(font_of(&harness, "d"), ("Inter".to_owned(), 400));
    assert_eq!(undo_label(&harness).as_deref(), Some("Undo Replace fonts"));
    // The notice has gone with the missing fonts.
    assert_eq!(harness.state_mut().missing_font_count(), 0);
    assert!(harness.query_by_label("Replace fonts…").is_none());

    harness.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    harness.run();
    assert_eq!(family_of(&harness, "a"), "Playfair Display");
    assert_eq!(family_of(&harness, "b"), "Playfair Display");
    assert_eq!(family_of(&harness, "c"), "Zapfino");
    assert_eq!(undo_label(&harness), None, "all of it was one step");
}

#[test]
fn the_replace_fonts_dialog_closes_on_cancel_and_escape_and_changes_nothing() {
    let mut harness = harness(&[("a", "Zapfino", 400)]);
    harness.get_by_label("Replace fonts…").click();
    harness.run();
    assert!(harness.state().is_replacing_fonts());
    harness.get_by_label("Cancel").click();
    harness.run();
    assert!(!harness.state().is_replacing_fonts());

    harness.get_by_label("Replace fonts…").click();
    harness.run();
    press(&mut harness, Key::Escape);
    assert!(!harness.state().is_replacing_fonts());
    assert_eq!(family_of(&harness, "a"), "Zapfino");
    assert_eq!(undo_label(&harness), None);
}

#[test]
fn the_replace_fonts_command_is_there_only_while_fonts_are_missing() {
    let mut harness = harness(&[("a", "Inter", 400)]);
    assert!(
        !harness
            .state_mut()
            .commands_mut()
            .is_enabled(CommandId::ReplaceFonts)
    );

    let mut harness = font_support::harness(&[("a", "Zapfino", 400)]);
    assert!(
        harness
            .state_mut()
            .commands_mut()
            .is_enabled(CommandId::ReplaceFonts)
    );
    // The notice is hidden, and the command still finds the dialog: from
    // the command palette, by name.
    harness.get_by_label("Hide this").click();
    harness.run();
    assert!(harness.query_by_label("Replace fonts…").is_none());
    harness.state_mut().palette_mut().open();
    harness.run();
    harness
        .get_by_label("Search commands")
        .type_text("replace fonts");
    harness.run();
    press(&mut harness, Key::Enter);
    assert!(harness.state().is_replacing_fonts());
}
