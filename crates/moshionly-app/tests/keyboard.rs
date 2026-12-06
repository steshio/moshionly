//! Keys go only to what has the keyboard: the Actions panel while it is
//! open, a text or number field while it is being typed into, and the
//! editor's shortcuts otherwise. Driven the way a person would, without a
//! window.

use egui::{Event, Key, Modifiers, Pos2, pos2, vec2};
use egui_kittest::{Harness, kittest::Queryable as _};
use moshionly_agent::SessionHandle;
use moshionly_app::{
    settings::Settings,
    shell::{InspectorTab, Shell, Tool},
    theme,
};
use moshionly_core::{Easing, Edit, NodeId};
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

/// Two clicks at `at`, a few frames apart: a double click.
fn double_click(harness: &mut Harness<'_, Shell>, at: Pos2) {
    // Half a second after any earlier click, so this is not a triple click.
    for _ in 0..30 {
        harness.step();
    }
    harness.hover_at(at);
    harness.step();
    for _ in 0..2 {
        for pressed in [true, false] {
            harness.event(Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            });
            harness.step();
        }
    }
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
    tab: InspectorTab,
    playhead: f64,
    playing: bool,
    looping: bool,
    zoom: f32,
    layers: usize,
    undo: Option<String>,
}

fn shown(harness: &Harness<'_, Shell>) -> Shown {
    let shell = harness.state();
    Shown {
        tool: shell.tool(),
        tab: shell.inspector_tab(),
        playhead: shell.editor().playhead(),
        playing: shell.is_playing(),
        looping: shell.is_looping(),
        zoom: shell.camera().zoom,
        layers: shell.editor().document().len(),
        undo: shell.editor().undo_label(),
    }
}

/// Every key that means something to the editor when nothing else has the
/// keyboard, as typed text: tools, the Design and Animate tabs, playback,
/// looping, zoom to fit.
const STRAY_KEYS: &str = "vroptasim.,l< !";

#[test]
fn keys_typed_right_after_opening_the_actions_panel_go_into_it() {
    let mut harness = harness();
    let before = shown(&harness);
    shortcut(&mut harness, Modifiers::COMMAND, Key::P);
    assert!(harness.state_mut().actions_mut().is_open());
    // The very next frame, before anything else had a chance to run.
    type_keys(&mut harness, "rot");
    harness.step();
    harness.run();
    assert_eq!(harness.state_mut().actions_mut().query(), "rot");
    assert_eq!(shown(&harness), before, "no shortcut ran");
}

#[test]
fn keys_typed_into_the_open_actions_panel_run_no_shortcuts() {
    let mut harness = harness();
    // A selected layer, so Delete and the arrow keys would have something
    // to act on.
    let card = screen(&harness, pos2(400.0, 650.0));
    click(&mut harness, card);
    let before = shown(&harness);
    shortcut(&mut harness, Modifiers::COMMAND, Key::P);
    harness.run();
    type_keys(&mut harness, STRAY_KEYS);
    harness.key_press(Key::Backspace);
    harness.key_press(Key::Delete);
    harness.key_press(Key::ArrowLeft);
    harness.key_press(Key::ArrowRight);
    harness.run();
    assert!(harness.state_mut().actions_mut().is_open());
    assert_eq!(shown(&harness), before, "no shortcut ran");
    assert_eq!(position(&harness, "card"), (240.0, 340.0));
}

#[test]
fn after_escape_closes_the_actions_panel_undo_works_at_once() {
    let mut harness = harness();
    let card = screen(&harness, pos2(400.0, 650.0));
    click(&mut harness, card);
    let before = position(&harness, "card");
    harness.key_press(Key::ArrowRight);
    harness.run();
    assert_eq!(position(&harness, "card").0, before.0 + 1.0);

    // ⌘K, the second key for the Actions panel, opens it too.
    shortcut(&mut harness, Modifiers::COMMAND, Key::K);
    harness.run();
    type_keys(&mut harness, "zoom");
    harness.run();
    harness.key_press(Key::Escape);
    harness.run();
    assert!(!harness.state_mut().actions_mut().is_open());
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

#[test]
fn a_double_click_on_a_number_field_types_into_it() {
    let mut harness = harness();
    let card = screen(&harness, pos2(400.0, 650.0));
    click(&mut harness, card);
    let before = shown(&harness);
    // Anywhere on the field: its middle, and its label at the left edge.
    for (at, typed, x) in [(0.5, "120", 120.0), (0.08, "90", 90.0)] {
        let rect = harness.get_by_label("X").rect();
        let point = pos2(rect.left() + rect.width() * at, rect.center().y + 5.0);
        double_click(&mut harness, point);
        type_keys(&mut harness, typed);
        harness.run();
        harness.key_press(Key::Enter);
        harness.run();
        assert_eq!(position(&harness, "card").0, x, "double click at {at}");
    }
    let after = shown(&harness);
    assert_eq!(after.tool, before.tool);
    assert_eq!(after.playhead, before.playhead);
}

#[test]
fn escape_in_a_number_field_cancels_the_typing_and_keeps_the_selection() {
    let mut harness = harness();
    let card = screen(&harness, pos2(400.0, 650.0));
    click(&mut harness, card);
    let selected = harness.state().editor().selection.ids().to_vec();
    assert!(!selected.is_empty());
    let rect = harness.get_by_label("X").rect();
    double_click(&mut harness, pos2(rect.center().x, rect.center().y + 5.0));
    type_keys(&mut harness, "500");
    harness.run();
    harness.key_press(Key::Escape);
    harness.run();
    assert_eq!(
        position(&harness, "card"),
        (240.0, 340.0),
        "the typing was dropped"
    );
    assert_eq!(
        harness.state().editor().selection.ids(),
        selected.as_slice(),
        "the layer is still selected"
    );
    // Another Escape, now that nothing is typed into, clears the selection.
    harness.key_press(Key::Escape);
    harness.run();
    assert!(harness.state().editor().selection.ids().is_empty());
}

#[test]
fn escape_in_the_layer_search_keeps_the_selection() {
    let mut harness = harness();
    let card = screen(&harness, pos2(400.0, 650.0));
    click(&mut harness, card);
    let selected = harness.state().editor().selection.ids().to_vec();
    harness.get_by_label("Search").click();
    harness.run();
    type_keys(&mut harness, "dot");
    harness.run();
    harness.key_press(Key::Escape);
    harness.run();
    assert_eq!(
        harness.state().editor().selection.ids(),
        selected.as_slice()
    );
}

/// Selects the action `id` and shows the Animate tab.
fn select_action(harness: &mut Harness<'_, Shell>, id: &str) {
    let shell = harness.state_mut();
    let editor = shell.editor_mut();
    let action = NodeId::from(id);
    let target = editor
        .document()
        .get(&action)
        .and_then(|node| node.target().cloned())
        .expect("the action animates a layer");
    editor.selection.select(target);
    editor.set_actions([action]);
    shell.inspector_mut().tab = InspectorTab::Animate;
    harness.run();
}

#[test]
fn a_double_click_on_a_curve_point_types_into_it() {
    let mut harness = harness();
    // The count-up action, with a custom curve.
    let curve = Easing::Bezier {
        x1: 0.25,
        y1: 0.1,
        x2: 0.25,
        y2: 1.0,
    };
    harness
        .state_mut()
        .editor_mut()
        .apply(
            "Custom curve",
            &[Edit::set(
                "count",
                "easing",
                serde_json::to_value(curve).unwrap(),
            )],
        )
        .unwrap();
    select_action(&mut harness, "count");
    let before = shown(&harness);
    let rect = harness
        .get_all_by_label("X")
        .next()
        .expect("the first point's X")
        .rect();
    double_click(&mut harness, pos2(rect.center().x, rect.center().y + 6.0));
    type_keys(&mut harness, "0.2");
    harness.run();
    harness.key_press(Key::Enter);
    harness.run();
    let after = shown(&harness);
    assert_eq!(after.playhead, before.playhead, "the playhead stayed");
    assert_eq!(after.tool, before.tool);
    let node = harness
        .state()
        .editor()
        .document()
        .get(&NodeId::from("count"))
        .unwrap()
        .clone();
    assert_eq!(
        node.data.easing().and_then(Easing::control_points),
        Some([0.2, 0.1, 0.25, 1.0])
    );
}

#[test]
fn a_double_click_on_an_action_time_types_into_it() {
    let mut harness = harness();
    select_action(&mut harness, "count");
    let before = shown(&harness);
    let rect = harness.get_by_label("Length").rect();
    double_click(&mut harness, pos2(rect.center().x, rect.bottom() - 3.0));
    type_keys(&mut harness, "1.5");
    harness.run();
    harness.key_press(Key::Enter);
    harness.run();
    let after = shown(&harness);
    assert_eq!(after.playhead, before.playhead, "the playhead stayed");
    let node = harness
        .state()
        .editor()
        .document()
        .get(&NodeId::from("count"))
        .unwrap()
        .clone();
    let (start, end) = node.data.span().unwrap();
    assert_eq!(end - start, 1500.0);
}
