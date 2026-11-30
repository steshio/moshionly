//! Keys go only to what has the keyboard: the command palette while it is
//! open, a text or number field while it is being typed into, and the
//! editor's shortcuts otherwise. Driven the way a person would, without a
//! window.

use egui::{Event, Key, Modifiers, Pos2, pos2, vec2};
use egui_kittest::{Harness, kittest::Queryable as _};
use moshionly_agent::SessionHandle;
use moshionly_app::{
    settings::Settings,
    shell::{Shell, Tool},
    theme,
};
use moshionly_core::NodeId;
use moshionly_render::{AssetLoader, FontLibrary, Renderer};

/// The demo project that comes with the engine.
const DEMO: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../moshionly-core/examples/demo.moshi"
);

/// The editor on the demo project, in a 1440 by 900 window.
fn harness() -> Harness<'static, Shell> {
    let session = SessionHandle::open(DEMO).expect("the demo opens");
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
    // Partway through and zoomed out, so that a stray key that moves the
    // playhead or zooms shows.
    let shell = harness.state_mut();
    shell.editor_mut().set_playhead(1000.0);
    shell.camera_mut().zoom = 0.3;
    harness.run();
    harness
}

/// Where a point of the canvas is on screen.
fn screen(harness: &Harness<'_, Shell>, world: Pos2) -> Pos2 {
    let shell = harness.state();
    let canvas = shell.canvas_rect().expect("the canvas has been drawn");
    shell.camera().world_to_screen(canvas, world)
}

fn click(harness: &mut Harness<'_, Shell>, at: Pos2) {
    harness.hover_at(at);
    harness.drag_at(at);
    harness.drop_at(at);
    harness.run();
}

/// The key a character is typed with.
fn key_of(c: char) -> Key {
    match c {
        '.' => Key::Period,
        ',' => Key::Comma,
        ' ' => Key::Space,
        '<' => Key::Comma,
        '!' => Key::Exclamationmark,
        other => Key::from_name(&other.to_ascii_uppercase().to_string())
            .unwrap_or_else(|| panic!("no key for {other:?}")),
    }
}

/// Types `text` as a keyboard does: each key goes down, types its
/// character and comes back up, all in one frame. The frames run only at
/// the end, as when someone types fast.
fn type_keys(harness: &mut Harness<'_, Shell>, text: &str) {
    for c in text.chars() {
        let modifiers = if matches!(c, '<' | '!') {
            Modifiers::SHIFT
        } else {
            Modifiers::NONE
        };
        let key = key_of(c);
        for pressed in [true, false] {
            if pressed {
                harness.event(Event::Key {
                    key,
                    physical_key: None,
                    pressed,
                    repeat: false,
                    modifiers,
                });
                harness.event(Event::Text(c.to_string()));
            } else {
                harness.event(Event::Key {
                    key,
                    physical_key: None,
                    pressed,
                    repeat: false,
                    modifiers,
                });
            }
        }
    }
}

/// Presses a key with modifiers and runs a frame for it.
fn shortcut(harness: &mut Harness<'_, Shell>, modifiers: Modifiers, key: Key) {
    harness.key_press_modifiers(modifiers, key);
    harness.step();
}

fn position(harness: &Harness<'_, Shell>, id: &str) -> (f64, f64) {
    let document = harness.state().editor().document().clone();
    let layer = document
        .get(&NodeId::from(id))
        .unwrap()
        .layer()
        .unwrap()
        .clone();
    (layer.x, layer.y)
}

/// What the editor shows that a stray key would change: the tool, the
/// playhead, whether it plays, the zoom, the layers and the undo history.
#[derive(Debug, PartialEq)]
struct Shown {
    tool: Tool,
    playhead: f64,
    playing: bool,
    zoom: f32,
    layers: usize,
    undo: Option<String>,
}

fn shown(harness: &Harness<'_, Shell>) -> Shown {
    let shell = harness.state();
    Shown {
        tool: shell.tool(),
        playhead: shell.editor().playhead(),
        playing: shell.is_playing(),
        zoom: shell.camera().zoom,
        layers: shell.editor().document().len(),
        undo: shell.editor().undo_label(),
    }
}

/// Every key that means something to the editor when nothing else has the
/// keyboard, as typed text: tools, playback, zoom to fit, delete.
const STRAY_KEYS: &str = "vroptm.,l< !";

#[test]
fn keys_typed_right_after_opening_the_palette_go_into_it() {
    let mut harness = harness();
    let before = shown(&harness);
    shortcut(&mut harness, Modifiers::COMMAND, Key::K);
    assert!(harness.state_mut().palette_mut().is_open());
    // The very next frame, before anything else had a chance to run.
    type_keys(&mut harness, "rot");
    harness.step();
    harness.run();
    assert_eq!(harness.state_mut().palette_mut().query(), "rot");
    assert_eq!(shown(&harness), before, "no shortcut ran");
}

#[test]
fn keys_typed_into_the_open_palette_run_no_shortcuts() {
    let mut harness = harness();
    let before = shown(&harness);
    shortcut(&mut harness, Modifiers::COMMAND, Key::K);
    harness.run();
    type_keys(&mut harness, STRAY_KEYS);
    harness.key_press(Key::Backspace);
    harness.run();
    assert!(harness.state_mut().palette_mut().is_open());
    assert_eq!(shown(&harness), before, "no shortcut ran");
}

#[test]
fn after_escape_closes_the_palette_undo_works_at_once() {
    let mut harness = harness();
    let card = screen(&harness, pos2(400.0, 650.0));
    click(&mut harness, card);
    let before = position(&harness, "card");
    harness.key_press(Key::ArrowRight);
    harness.run();
    assert_eq!(position(&harness, "card").0, before.0 + 1.0);

    shortcut(&mut harness, Modifiers::COMMAND, Key::K);
    harness.run();
    type_keys(&mut harness, "zoom");
    harness.run();
    harness.key_press(Key::Escape);
    harness.run();
    assert!(!harness.state_mut().palette_mut().is_open());
    // No click on the canvas first.
    shortcut(&mut harness, Modifiers::COMMAND, Key::Z);
    harness.run();
    assert_eq!(position(&harness, "card"), before, "the nudge was undone");
}

#[test]
fn keys_typed_into_the_layer_search_run_no_shortcuts() {
    let mut harness = harness();
    let card = screen(&harness, pos2(400.0, 650.0));
    click(&mut harness, card);
    let before = shown(&harness);
    harness.get_by_label("Search").click();
    harness.run();
    type_keys(&mut harness, STRAY_KEYS);
    harness.key_press(Key::Backspace);
    harness.key_press(Key::Delete);
    harness.key_press(Key::ArrowLeft);
    harness.key_press(Key::Home);
    harness.run();
    assert_eq!(shown(&harness), before, "no shortcut ran");
    assert_eq!(position(&harness, "card"), (240.0, 340.0));
}

#[test]
fn keys_typed_into_a_number_field_go_into_it() {
    let mut harness = harness();
    let card = screen(&harness, pos2(400.0, 650.0));
    click(&mut harness, card);
    let before = shown(&harness);
    harness.get_by_label("X").click();
    harness.run();
    type_keys(&mut harness, STRAY_KEYS);
    harness.key_press(Key::Backspace);
    harness.key_press(Key::ArrowLeft);
    harness.run();
    assert_eq!(shown(&harness), before, "no shortcut ran");
    assert_eq!(position(&harness, "card"), (240.0, 340.0));
}
