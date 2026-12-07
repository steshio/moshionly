//! Guides: pulled out of the rulers, moved, removed, locked and hidden, the
//! way a person would, on the demo project.

use egui::{Key, Modifiers, Pos2, pos2, vec2};
use egui_kittest::{Harness, kittest::Queryable as _};
use moshionly_agent::SessionHandle;
use moshionly_app::{
    settings::Settings,
    shell::{LayoutStyle, Shell},
    theme,
};
use moshionly_core::{NodeId, model::GuideAxis};
use moshionly_render::{AssetLoader, FontLibrary, Renderer};

/// The demo project: one scene of 1080 by 1080 with a card in it.
const DEMO: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../moshionly-core/examples/demo.moshi"
);

fn harness_in(layout: LayoutStyle) -> Harness<'static, Shell> {
    let mut settings = Settings {
        layout,
        ..Settings::default()
    };
    settings.view.rulers = true;
    let renderer = Renderer::new(FontLibrary::bundled(), AssetLoader::default());
    let shell = Shell::headless(
        settings,
        SessionHandle::open(DEMO).expect("the demo opens"),
        renderer,
    );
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

fn harness() -> Harness<'static, Shell> {
    harness_in(LayoutStyle::Docked)
}

fn scene() -> NodeId {
    NodeId::from("scene")
}

/// The guides of the scene, as direction and distance.
fn guides(harness: &Harness<'_, Shell>) -> Vec<(GuideAxis, f64)> {
    harness
        .state()
        .editor()
        .guides_of(&scene())
        .iter()
        .map(|guide| (guide.axis, guide.position))
        .collect()
}

/// Where a point of the canvas is on screen.
fn screen(harness: &Harness<'_, Shell>, world: Pos2) -> Pos2 {
    let shell = harness.state();
    let canvas = shell.canvas_rect().expect("the canvas has been drawn");
    shell.camera().world_to_screen(canvas, world)
}

fn top_ruler(harness: &Harness<'_, Shell>) -> Pos2 {
    harness.get_by_label("Ruler along the top").rect().center()
}

fn left_ruler(harness: &Harness<'_, Shell>) -> Pos2 {
    harness
        .get_by_label("Ruler down the left side")
        .rect()
        .center()
}

fn drag(harness: &mut Harness<'_, Shell>, from: Pos2, to: Pos2) {
    harness.hover_at(from);
    harness.drag_at(from);
    for step in 1..=4 {
        let t = step as f32 / 4.0;
        harness.hover_at(from + (to - from) * t);
        harness.run();
    }
    harness.drop_at(to);
    harness.run();
}

fn click(harness: &mut Harness<'_, Shell>, at: Pos2) {
    harness.hover_at(at);
    harness.drag_at(at);
    harness.drop_at(at);
    harness.run();
}

/// Clicks where the canvas point `world` is.
fn click_world(harness: &mut Harness<'_, Shell>, world: Pos2) {
    let at = screen(harness, world);
    click(harness, at);
}

/// Drags from the screen position `from` to where the canvas point `world`
/// is.
fn drag_to_world(harness: &mut Harness<'_, Shell>, from: Pos2, world: Pos2) {
    let to = screen(harness, world);
    drag(harness, from, to);
}

/// Runs a command from the Actions panel, by what is typed into it.
fn command(harness: &mut Harness<'_, Shell>, words: &str) {
    harness.key_press_modifiers(Modifiers::COMMAND, Key::P);
    harness.run();
    harness.event(egui::Event::Text(words.to_owned()));
    harness.run();
    harness.key_press(Key::Enter);
    harness.run();
}

/// Pulls a vertical guide out of the left ruler to the world x `x`.
fn pull_vertical(harness: &mut Harness<'_, Shell>, x: f32) {
    let to = screen(harness, pos2(x, 500.0));
    let from = left_ruler(harness);
    drag(harness, from, to);
}

/// Pulls a horizontal guide out of the top ruler to the world y `y`.
fn pull_horizontal(harness: &mut Harness<'_, Shell>, y: f32) {
    let to = screen(harness, pos2(500.0, y));
    let from = top_ruler(harness);
    drag(harness, from, to);
}

#[test]
fn pulling_out_of_the_left_ruler_makes_a_vertical_guide_and_the_top_one_a_horizontal() {
    let mut harness = harness();
    assert!(guides(&harness).is_empty());
    pull_vertical(&mut harness, 150.0);
    assert_eq!(guides(&harness), [(GuideAxis::Vertical, 150.0)]);
    pull_horizontal(&mut harness, 120.0);
    assert_eq!(
        guides(&harness),
        [(GuideAxis::Vertical, 150.0), (GuideAxis::Horizontal, 120.0)]
    );
    // Nothing else was changed, such as what is selected.
    assert!(harness.state().editor().selection.is_empty());
}

#[test]
fn undo_takes_a_new_guide_away_in_one_step_and_redo_brings_it_back() {
    let mut harness = harness();
    pull_vertical(&mut harness, 150.0);
    assert_eq!(
        harness.state().editor().undo_label().as_deref(),
        Some("Undo Add guide")
    );
    harness.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    harness.run();
    assert!(guides(&harness).is_empty());
    harness.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::Z);
    harness.run();
    assert_eq!(guides(&harness), [(GuideAxis::Vertical, 150.0)]);
}

#[test]
fn letting_go_on_the_ruler_makes_no_guide() {
    let mut harness = harness();
    let from = left_ruler(&harness);
    // Out onto the canvas and back to the ruler before letting go.
    let out = screen(&harness, pos2(300.0, 500.0));
    harness.hover_at(from);
    harness.drag_at(from);
    harness.hover_at(out);
    harness.run();
    assert_eq!(guides(&harness).len(), 1, "it follows the pointer");
    harness.hover_at(from + vec2(2.0, 30.0));
    harness.run();
    harness.drop_at(from + vec2(2.0, 30.0));
    harness.run();
    assert!(guides(&harness).is_empty());
    assert_eq!(harness.state().editor().undo_label(), None, "no step");
}

#[test]
fn a_guide_is_dragged_by_its_line_and_the_drag_is_one_step() {
    let mut harness = harness();
    pull_vertical(&mut harness, 150.0);
    let from = screen(&harness, pos2(150.0, 600.0));
    let to = screen(&harness, pos2(700.0, 600.0));
    drag(&mut harness, from, to);
    assert_eq!(guides(&harness), [(GuideAxis::Vertical, 700.0)]);
    assert_eq!(
        harness.state().editor().undo_label().as_deref(),
        Some("Undo Move guide")
    );
    harness.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    harness.run();
    assert_eq!(guides(&harness), [(GuideAxis::Vertical, 150.0)]);
}

#[test]
fn dragging_a_guide_back_onto_the_ruler_removes_it() {
    let mut harness = harness();
    pull_horizontal(&mut harness, 200.0);
    let from = screen(&harness, pos2(400.0, 200.0));
    let to = top_ruler(&harness);
    drag(&mut harness, from, to);
    assert!(guides(&harness).is_empty());
    assert_eq!(
        harness.state().editor().undo_label().as_deref(),
        Some("Undo Remove guide")
    );
    harness.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    harness.run();
    assert_eq!(guides(&harness), [(GuideAxis::Horizontal, 200.0)]);
}

#[test]
fn a_guide_dragged_off_leaves_no_other_guide_selected_to_delete() {
    let mut harness = harness();
    for y in [200.0, 300.0, 400.0] {
        pull_horizontal(&mut harness, y);
    }
    let before = guides(&harness);
    assert_eq!(before.len(), 3);
    let from = screen(&harness, pos2(400.0, 200.0));
    let to = top_ruler(&harness);
    drag(&mut harness, from, to);
    assert_eq!(guides(&harness), before[1..], "the first one is gone");
    assert!(
        harness.state().selected_guide().is_none(),
        "the guide that moved up into its place is not selected"
    );
    harness.key_press(Key::Delete);
    harness.run();
    assert_eq!(guides(&harness).len(), 2, "so Delete takes nothing away");
}

#[test]
fn undo_lets_go_of_a_selected_guide() {
    let mut harness = harness();
    for y in [200.0, 300.0, 400.0] {
        pull_horizontal(&mut harness, y);
    }
    let from = screen(&harness, pos2(400.0, 200.0));
    let to = top_ruler(&harness);
    drag(&mut harness, from, to);
    // The guide at 300 is first in the list now.
    click_world(&mut harness, pos2(700.0, 300.0));
    assert_eq!(harness.state().selected_guide().map(|g| g.index), Some(0));
    // Undoing brings the guide at 200 back in front of it.
    harness.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    harness.run();
    assert_eq!(guides(&harness).len(), 3);
    assert!(harness.state().selected_guide().is_none());
}

#[test]
fn a_clicked_guide_is_selected_and_delete_removes_it() {
    let mut harness = harness();
    pull_vertical(&mut harness, 150.0);
    pull_horizontal(&mut harness, 200.0);
    // Something else is selected first: the guide takes its place.
    harness
        .state_mut()
        .editor_mut()
        .selection
        .select(NodeId::from("title"));
    harness.run();
    click_world(&mut harness, pos2(150.0, 700.0));
    let selected = harness.state().selected_guide().cloned().expect("selected");
    assert_eq!((selected.scene.as_str(), selected.index), ("scene", 0));
    assert!(harness.state().editor().selection.is_empty());
    harness.key_press(Key::Delete);
    harness.run();
    assert_eq!(guides(&harness), [(GuideAxis::Horizontal, 200.0)]);
    assert!(harness.state().selected_guide().is_none());
    assert_eq!(
        harness.state().editor().undo_label().as_deref(),
        Some("Undo Remove guide")
    );
    harness.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    harness.run();
    assert_eq!(guides(&harness).len(), 2);
}

#[test]
fn clicking_elsewhere_lets_go_of_a_selected_guide() {
    let mut harness = harness();
    pull_vertical(&mut harness, 150.0);
    click_world(&mut harness, pos2(150.0, 700.0));
    assert!(harness.state().selected_guide().is_some());
    click_world(&mut harness, pos2(900.0, 900.0));
    assert!(harness.state().selected_guide().is_none());
    assert_eq!(guides(&harness).len(), 1, "the guide itself stays");
    // Escape lets go of it too.
    click_world(&mut harness, pos2(150.0, 700.0));
    assert!(harness.state().selected_guide().is_some());
    harness.key_press(Key::Escape);
    harness.run();
    assert!(harness.state().selected_guide().is_none());
}

#[test]
fn locked_guides_cannot_be_made_moved_or_removed() {
    let mut harness = harness();
    pull_vertical(&mut harness, 150.0);
    click_world(&mut harness, pos2(150.0, 700.0));
    assert!(harness.state().selected_guide().is_some());
    command(&mut harness, "lock guides");
    assert!(harness.state().guides_locked());
    assert!(
        harness.state().selected_guide().is_none(),
        "nothing is selected in a locked set"
    );
    let steps = harness.state().editor().undo_label();

    // The ruler pulls nothing out, and the guide stays where it is.
    pull_vertical(&mut harness, 400.0);
    pull_horizontal(&mut harness, 400.0);
    assert_eq!(guides(&harness), [(GuideAxis::Vertical, 150.0)]);
    let from = screen(&harness, pos2(150.0, 700.0));
    drag_to_world(&mut harness, from, pos2(600.0, 700.0));
    assert_eq!(guides(&harness), [(GuideAxis::Vertical, 150.0)]);
    click(&mut harness, from);
    assert!(harness.state().selected_guide().is_none());
    assert_eq!(harness.state().editor().undo_label(), steps, "no step");
    // Clearing waits for the unlock.
    command(&mut harness, "clear guides");
    assert_eq!(guides(&harness).len(), 1);
    // The Actions panel stays open on a command that cannot run: close it.
    assert!(harness.state_mut().actions_mut().is_open());
    harness.key_press(Key::Escape);
    harness.run();

    // Unlocked, they can be moved again.
    command(&mut harness, "lock guides");
    assert!(!harness.state().guides_locked());
    drag_to_world(&mut harness, from, pos2(600.0, 700.0));
    assert_eq!(guides(&harness), [(GuideAxis::Vertical, 600.0)]);
}

#[test]
fn hidden_guides_are_not_grabbed_and_a_new_one_shows_them_again() {
    let mut harness = harness();
    pull_vertical(&mut harness, 150.0);
    harness.key_press_modifiers(Modifiers::COMMAND, Key::Semicolon);
    harness.run();
    assert!(!harness.state().guides_shown());
    // A drag where the guide is does not move it.
    let from = screen(&harness, pos2(150.0, 700.0));
    drag_to_world(&mut harness, from, pos2(600.0, 700.0));
    assert_eq!(guides(&harness), [(GuideAxis::Vertical, 150.0)]);
    // Pulling a new one out of a ruler shows them all again.
    pull_horizontal(&mut harness, 300.0);
    assert!(harness.state().guides_shown());
    assert_eq!(guides(&harness).len(), 2);
    // The shortcut hides and shows them.
    harness.key_press_modifiers(Modifiers::COMMAND, Key::Semicolon);
    harness.run();
    assert!(!harness.state().guides_shown());
    harness.key_press_modifiers(Modifiers::COMMAND, Key::Semicolon);
    harness.run();
    assert!(harness.state().guides_shown());
}

#[test]
fn clear_guides_takes_every_guide_of_the_scene_in_one_step() {
    let mut harness = harness();
    pull_vertical(&mut harness, 150.0);
    pull_horizontal(&mut harness, 300.0);
    pull_vertical(&mut harness, 900.0);
    assert_eq!(guides(&harness).len(), 3);
    command(&mut harness, "clear guides");
    assert!(guides(&harness).is_empty());
    assert_eq!(
        harness.state().editor().undo_label().as_deref(),
        Some("Undo Clear guides")
    );
    harness.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    harness.run();
    assert_eq!(guides(&harness).len(), 3);
}

#[test]
fn guides_can_be_pulled_out_when_the_panels_float() {
    let mut harness = harness_in(LayoutStyle::Floating);
    pull_vertical(&mut harness, 150.0);
    pull_horizontal(&mut harness, 300.0);
    assert_eq!(
        guides(&harness),
        [(GuideAxis::Vertical, 150.0), (GuideAxis::Horizontal, 300.0)]
    );
}

#[test]
fn a_press_on_a_ruler_does_not_reach_the_canvas_under_it() {
    let mut harness = harness();
    harness
        .state_mut()
        .editor_mut()
        .selection
        .select(NodeId::from("title"));
    harness.run();
    // A click on the ruler, which would have cleared the selection had it
    // gone through to the canvas, and a drag along it.
    let ruler = top_ruler(&harness);
    click(&mut harness, ruler);
    assert_eq!(harness.state().editor().selection.ids().len(), 1);
    assert!(guides(&harness).is_empty());
}

#[test]
fn the_canvas_still_works_next_to_the_rulers() {
    let mut harness = harness();
    // A click on the card selects it, with the rulers showing.
    let card = screen(&harness, pos2(300.0, 400.0));
    click(&mut harness, card);
    assert_eq!(harness.state().editor().selection.ids().len(), 1);
    assert!(guides(&harness).is_empty());
}

/// The `x` of a layer, as the document has it.
fn layer_x(harness: &Harness<'_, Shell>, id: &str) -> f64 {
    harness
        .state()
        .editor()
        .document()
        .get(&NodeId::from(id))
        .and_then(|node| node.layer())
        .map(|layer| layer.x)
        .expect("the layer is there")
}

#[test]
fn a_layer_dragged_near_a_guide_snaps_to_it() {
    let mut harness = harness();
    pull_vertical(&mut harness, 150.0);
    // Select the card, which starts at 240, and drag it 87 to the left: its
    // edge would be 3 from the guide.
    click_world(&mut harness, pos2(300.0, 400.0));
    assert_eq!(harness.state().editor().selection.ids().len(), 1);
    let from = screen(&harness, pos2(540.0, 540.0));
    drag_to_world(&mut harness, from, pos2(540.0 - 87.0, 540.0));
    assert_eq!(layer_x(&harness, "card"), 150.0);
    // One step for the move, and the guide is still where it was.
    assert_eq!(
        harness.state().editor().undo_label().as_deref(),
        Some("Undo Move")
    );
    assert_eq!(guides(&harness), [(GuideAxis::Vertical, 150.0)]);
}

#[test]
fn hidden_guides_do_not_pull_layers() {
    let mut harness = harness();
    pull_vertical(&mut harness, 150.0);
    harness.key_press_modifiers(Modifiers::COMMAND, Key::Semicolon);
    harness.run();
    assert!(!harness.state().guides_shown());
    // The drag that snapped in the test above leaves the card three short.
    click_world(&mut harness, pos2(300.0, 400.0));
    let from = screen(&harness, pos2(540.0, 540.0));
    drag_to_world(&mut harness, from, pos2(540.0 - 87.0, 540.0));
    let x = layer_x(&harness, "card");
    assert!((x - 153.0).abs() < 1.5 && x != 150.0, "{x}");
}

#[test]
fn hiding_the_rulers_leaves_the_guides_drawn_grabbable_and_snapping() {
    // Shift+R hides only the strips; Show guides hides the lines. The
    // README says so, and this keeps the two apart.
    let mut harness = harness();
    pull_vertical(&mut harness, 150.0);
    harness.key_press_modifiers(Modifiers::SHIFT, Key::R);
    harness.run();
    assert!(!harness.state().settings().view.rulers);
    assert!(harness.state().guides_shown());

    click_world(&mut harness, pos2(150.0, 700.0));
    assert!(harness.state().selected_guide().is_some(), "still grabbed");

    click_world(&mut harness, pos2(300.0, 400.0));
    assert_eq!(harness.state().editor().selection.ids().len(), 1);
    let from = screen(&harness, pos2(540.0, 540.0));
    drag_to_world(&mut harness, from, pos2(540.0 - 87.0, 540.0));
    assert_eq!(layer_x(&harness, "card"), 150.0, "still snapping");
}
