//! The notice that fonts are missing while editing, and the Replace fonts
//! dialog it opens.

mod font_support;

use egui::{Key, Modifiers, Rect, pos2, vec2};
use egui_kittest::kittest::Queryable as _;
use font_support::{family_of, font_of, harness, harness_in, installed, press, scene, undo_label};
use moshionly_agent::SessionHandle;
use moshionly_app::{
    commands::CommandId,
    settings::Settings,
    shell::{LayoutStyle, PanelSizes, ShellLayout},
    theme::Theme,
};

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

/// Where the notice is: the strip's rectangle in the last frame.
fn notice_rect(harness: &egui_kittest::Harness<'_, moshionly_app::shell::Shell>) -> Rect {
    harness
        .ctx
        .memory(|memory| memory.area_rect(egui::Id::unique("missing-fonts-notice")))
        .expect("the notice has been drawn")
}

/// Where the first scene's name is: just above the scene's top left corner,
/// as far as a name of `reach` points reaches.
fn scene_name_rect(
    harness: &egui_kittest::Harness<'_, moshionly_app::shell::Shell>,
    reach: f32,
) -> Rect {
    let shell = harness.state();
    let canvas = shell.canvas_rect().expect("the canvas has been drawn");
    let corner = shell.camera().world_to_screen(canvas, pos2(0.0, 0.0));
    Rect::from_min_max(corner - vec2(0.0, 20.0), corner + vec2(reach, 0.0))
}

#[test]
fn the_notice_keeps_clear_of_the_name_of_a_narrow_scene_in_either_layout_and_window() {
    for style in [LayoutStyle::Docked, LayoutStyle::Floating] {
        // The window the app opens in, a smaller one, and the least it can be.
        for window in [vec2(1440.0, 900.0), vec2(1100.0, 720.0), vec2(960.0, 600.0)] {
            // A scene narrower than the notice, which fitting to the window
            // puts in the middle of the canvas: its name is where a notice
            // along the top of the canvas would be.
            let document = scene(&[("a", "Zapfino", 400)], false, 300);
            let settings = Settings {
                layout: style,
                ..Settings::default()
            };
            let harness = harness_in(SessionHandle::from_document(document), settings, window);
            harness.get_by_label("1 font is missing");

            let notice = notice_rect(&harness);
            let name = scene_name_rect(&harness, 45.0);
            let bar = harness.get_by_label("Select").rect().top();
            let what = format!("{style:?} in {window:?}: notice {notice:?}, name {name:?}");
            assert!(!notice.intersects(name), "covers the scene's name: {what}");
            assert!(notice.bottom() <= bar, "covers the tool bar: {what}");

            // And it is inside the part of the canvas the panels leave clear.
            let area = Rect::from_min_size(egui::Pos2::ZERO, window);
            let layout =
                ShellLayout::arrange(area, &PanelSizes::default(), &Theme::light().size, style);
            assert!(
                layout.clear.expand(0.5).contains_rect(notice),
                "outside the clear part {:?}: {what}",
                layout.clear
            );
        }
    }
}

#[test]
fn a_message_stacks_above_the_notice_and_not_over_it() {
    let mut harness = font_support::harness(&[("a", "Zapfino", 400)]);
    let notice = notice_rect(&harness);
    harness
        .state_mut()
        .toast(moshionly_app::widgets::Toast::info("Saved to the folder"));
    harness.run_steps(4);
    let toast = harness.get_by_label_contains("Saved to the folder").rect();
    assert!(
        toast.bottom() <= notice.top() + 0.5,
        "the message {toast:?} is over the notice {notice:?}"
    );
}
