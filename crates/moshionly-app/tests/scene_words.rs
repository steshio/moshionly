//! What the person reads says "scene", where the file format says
//! "artboard": the warnings the editor shows when something cannot be done
//! to a scene, driven the way a person would, without a window. The command
//! names are checked in `commands`, the command line's words in `cli`.

use egui::{Key, Modifiers, vec2};
use egui_kittest::{
    Harness,
    kittest::{NodeT as _, Queryable as _},
};
use moshionly_agent::{Session, SessionHandle};
use moshionly_app::{editor::clipboard, settings::Settings, shell::Shell, theme};
use moshionly_core::{Document, NodeId};
use moshionly_render::{AssetLoader, FontLibrary, Renderer};

/// The demo project that comes with the engine.
const DEMO: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../moshionly-core/examples/demo.moshi"
);

/// The editor on `session`, in a 1440 by 900 window.
fn harness(session: SessionHandle) -> Harness<'static, Shell> {
    let renderer = Renderer::new(FontLibrary::bundled(), AssetLoader::default());
    let shell = Shell::headless(Settings::default(), session, renderer);
    let mut harness = Harness::builder()
        .with_size(vec2(1440.0, 900.0))
        .with_step_dt(1.0 / 60.0)
        .with_context_setup(theme::install)
        .build_ui_state(
            |ui, shell: &mut Shell| {
                shell.show(ui);
            },
            shell,
        );
    harness.run();
    harness
}

/// The text of the message shown, which holds `part`.
fn shown(harness: &Harness<'_, Shell>, part: &str) -> String {
    harness
        .get_by_label_contains(part)
        .accesskit_node()
        .label()
        .unwrap_or_default()
        .to_string()
}

#[test]
fn grouping_a_scene_says_so_in_the_scenes_name() {
    let mut harness = harness(SessionHandle::open(DEMO).expect("the demo opens"));
    // A scene and a layer picked together: the group is refused.
    harness
        .state_mut()
        .editor_mut()
        .selection
        .set([NodeId::from("scene"), NodeId::from("card")]);
    harness.run();
    harness.key_press_modifiers(Modifiers::COMMAND, Key::G);
    harness.run();
    let said = shown(&harness, "cannot be put in a group");
    assert_eq!(
        said,
        "The scene “Launch day” cannot be put in a group; only layers can"
    );
    // Neither the file format's word nor the scene's id.
    assert!(!said.to_lowercase().contains("artboard") && !said.contains("\"scene\""));
}

#[test]
fn pasting_layers_with_no_scene_says_to_add_a_scene() {
    let demo = moshionly_core::io::load(DEMO).expect("the demo loads");
    let copied = clipboard::copy(&demo, &[NodeId::from("card")], None).expect("the card copies");
    let empty = SessionHandle::new(Session::new(Document::new("Empty")));
    let mut harness = harness(empty);
    harness.event(egui::Event::Paste(copied));
    harness.run();
    let said = shown(&harness, "first");
    assert_eq!(said, "Layers are pasted into a scene; add a scene first.");
}
