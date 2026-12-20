//! Lining layers up: align, distribute and tidy up, asked for with the
//! keyboard, the buttons at the top of the Design tab, the Arrange page of the
//! Actions panel, its search and the canvas's right-click menu, the way a
//! person would, on a small project of rectangles.

use egui::{Key, Modifiers, Pos2, pos2, vec2};
use egui_kittest::{
    Harness,
    kittest::{NodeT as _, Queryable as _},
};
use moshionly_agent::SessionHandle;
use moshionly_app::{
    commands::CommandId,
    settings::Settings,
    shell::{InspectorTab, Shell, Tool},
    theme,
};
use moshionly_core::{Document, NodeId, io};
use moshionly_render::{AssetLoader, FontLibrary, Renderer};

/// A scene with three rectangles in a rough row and a fourth that is locked.
const ROW: &str = r##"{"format":"moshionly","version":4,"name":"Row","nodes":[
    {"id":"scene","parent":null,"index":"a0","type":"artboard","width":1080,"height":1080},
    {"id":"r1","parent":"scene","index":"a0","type":"rect","x":100,"y":100,"width":100,"height":100},
    {"id":"r2","parent":"scene","index":"a1","type":"rect","x":300,"y":220,"width":60,"height":60},
    {"id":"r3","parent":"scene","index":"a2","type":"rect","x":700,"y":160,"width":100,"height":100},
    {"id":"r4","parent":"scene","index":"a3","type":"rect","x":850,"y":300,"width":50,"height":50,
     "locked":true}
]}"##;

/// Four rectangles in a rough grid of two by two.
const GRID: &str = r##"{"format":"moshionly","version":4,"name":"Grid","nodes":[
    {"id":"scene","parent":null,"index":"a0","type":"artboard","width":1080,"height":1080},
    {"id":"a","parent":"scene","index":"a0","type":"rect","x":100,"y":104,"width":100,"height":80},
    {"id":"b","parent":"scene","index":"a1","type":"rect","x":260,"y":96,"width":100,"height":80},
    {"id":"c","parent":"scene","index":"a2","type":"rect","x":96,"y":300,"width":100,"height":80},
    {"id":"d","parent":"scene","index":"a3","type":"rect","x":270,"y":310,"width":100,"height":80}
]}"##;

/// Three rectangles one above another, unevenly spaced.
const COLUMN: &str = r##"{"format":"moshionly","version":4,"name":"Column","nodes":[
    {"id":"scene","parent":null,"index":"a0","type":"artboard","width":1080,"height":1080},
    {"id":"c1","parent":"scene","index":"a0","type":"rect","x":100,"y":100,"width":100,"height":100},
    {"id":"c2","parent":"scene","index":"a1","type":"rect","x":100,"y":250,"width":100,"height":50},
    {"id":"c3","parent":"scene","index":"a2","type":"rect","x":100,"y":600,"width":100,"height":100}
]}"##;

/// The demo project that comes with the engine, which has text that hugs
/// its words.
const DEMO: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../moshionly-core/examples/demo.moshi"
);

fn harness_on(session: SessionHandle) -> Harness<'static, Shell> {
    let renderer = Renderer::new(FontLibrary::bundled(), AssetLoader::default());
    let shell = Shell::headless(Settings::default(), session, renderer);
    let mut harness = Harness::builder()
        .with_size(vec2(1440.0, 1100.0))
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

fn harness_of(json: &str) -> Harness<'static, Shell> {
    let document: Document = io::parse(json).expect("the project parses");
    harness_on(SessionHandle::from_document(document))
}

/// The row of rectangles, with `ids` selected.
fn row(ids: &[&str]) -> Harness<'static, Shell> {
    let mut harness = harness_of(ROW);
    select(&mut harness, ids);
    harness
}

fn select(harness: &mut Harness<'_, Shell>, ids: &[&str]) {
    harness
        .state_mut()
        .editor_mut()
        .selection
        .set(ids.iter().map(|id| NodeId::from(*id)));
    harness.run_steps(4);
}

/// A layer's own `x` and `y`.
fn at(harness: &Harness<'_, Shell>, id: &str) -> (f64, f64) {
    let document = harness.state().editor().document().clone();
    let layer = document.get(&NodeId::from(id)).unwrap().layer().unwrap();
    (layer.x, layer.y)
}

fn undo_label(harness: &Harness<'_, Shell>) -> Option<String> {
    harness.state().editor().undo_label()
}

/// Presses a shortcut and lets the frames run.
fn press(harness: &mut Harness<'_, Shell>, modifiers: Modifiers, key: Key) {
    harness.key_press_modifiers(modifiers, key);
    harness.run_steps(4);
}

/// The modifiers of an Arrange command's shortcut, as the platform has them.
fn keys(id: CommandId) -> (Modifiers, Key) {
    let shortcut = id.shortcut().expect("it has a shortcut");
    (shortcut.modifiers, shortcut.logical_key)
}

fn run_command(harness: &mut Harness<'_, Shell>, id: CommandId) {
    let (modifiers, key) = keys(id);
    press(harness, modifiers, key);
}

/// Where a point of the canvas is on screen.
fn screen(harness: &Harness<'_, Shell>, world: Pos2) -> Pos2 {
    let shell = harness.state();
    let canvas = shell.canvas_rect().expect("the canvas has been drawn");
    shell.camera().world_to_screen(canvas, world)
}

fn right_click(harness: &mut Harness<'_, Shell>, at: Pos2) {
    harness.hover_at(at);
    harness.step();
    for pressed in [true, false] {
        harness.event(egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Secondary,
            pressed,
            modifiers: Modifiers::NONE,
        });
        harness.step();
    }
    harness.run_steps(6);
}

fn click(harness: &mut Harness<'_, Shell>, at: Pos2) {
    harness.hover_at(at);
    harness.drag_at(at);
    harness.drop_at(at);
    harness.run_steps(6);
}

/// Whether the line or button called `label` is greyed out.
fn greyed(harness: &Harness<'_, Shell>, label: &str) -> bool {
    harness.get_by_label(label).accesskit_node().is_disabled()
}

/// Opens the Actions panel with ⌘P.
fn open_actions(harness: &mut Harness<'_, Shell>) {
    press(harness, Modifiers::COMMAND, Key::P);
    assert!(harness.state_mut().actions_mut().is_open());
}

/// The line of an open menu called `label` that is nearest `near`: the
/// buttons at the top of the Design tab have the same names as the lines of
/// the menus.
fn line_near<'a>(
    harness: &'a Harness<'_, Shell>,
    label: &'a str,
    near: Pos2,
) -> egui_kittest::Node<'a> {
    harness
        .get_all_by_label(label)
        .min_by(|a, b| {
            let distance = |node: &egui_kittest::Node<'_>| node.rect().center().distance(near);
            distance(a).total_cmp(&distance(b))
        })
        .unwrap_or_else(|| panic!("no line called {label}"))
}

#[test]
fn option_a_lines_the_layers_up_on_the_left_in_one_undo_step() {
    let mut harness = row(&["r1", "r2", "r3"]);
    press(&mut harness, Modifiers::ALT, Key::A);
    assert_eq!(at(&harness, "r1"), (100.0, 100.0));
    assert_eq!(at(&harness, "r2"), (100.0, 220.0));
    assert_eq!(at(&harness, "r3"), (100.0, 160.0));
    assert_eq!(undo_label(&harness).as_deref(), Some("Undo Align left"));
    // The tool key A did not switch to the scene tool.
    assert_eq!(harness.state().tool(), Tool::Select);
    // One step puts all three back.
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    assert_eq!(at(&harness, "r1"), (100.0, 100.0));
    assert_eq!(at(&harness, "r2"), (300.0, 220.0));
    assert_eq!(at(&harness, "r3"), (700.0, 160.0));
    assert_eq!(undo_label(&harness), None, "nothing else was recorded");
}

#[test]
fn each_align_shortcut_lines_the_layers_up_its_own_way() {
    // The box around them: 100 to 800 across, 100 to 280 down.
    for (id, expected) in [
        (
            CommandId::AlignLeft,
            [(100.0, 100.0), (100.0, 220.0), (100.0, 160.0)],
        ),
        (
            CommandId::AlignRight,
            [(700.0, 100.0), (740.0, 220.0), (700.0, 160.0)],
        ),
        (
            CommandId::AlignHorizontalCenter,
            [(400.0, 100.0), (420.0, 220.0), (400.0, 160.0)],
        ),
        (
            CommandId::AlignTop,
            [(100.0, 100.0), (300.0, 100.0), (700.0, 100.0)],
        ),
        (
            CommandId::AlignBottom,
            [(100.0, 180.0), (300.0, 220.0), (700.0, 180.0)],
        ),
        (
            CommandId::AlignVerticalCenter,
            [(100.0, 140.0), (300.0, 160.0), (700.0, 140.0)],
        ),
    ] {
        let mut harness = row(&["r1", "r2", "r3"]);
        run_command(&mut harness, id);
        for (name, spot) in ["r1", "r2", "r3"].into_iter().zip(expected) {
            assert_eq!(at(&harness, name), spot, "{id:?} on {name}");
        }
        assert_eq!(
            undo_label(&harness),
            Some(format!("Undo {}", id.name())),
            "{id:?}"
        );
        assert_eq!(harness.state().tool(), Tool::Select, "{id:?} kept the tool");
    }
}

#[test]
fn one_layer_lines_up_inside_its_scene() {
    let mut harness = row(&["r2"]);
    run_command(&mut harness, CommandId::AlignRight);
    assert_eq!(at(&harness, "r2"), (1020.0, 220.0));
    run_command(&mut harness, CommandId::AlignVerticalCenter);
    assert_eq!(at(&harness, "r2"), (1020.0, 510.0));
}

#[test]
fn locked_layers_stay_where_they_are() {
    let mut harness = row(&["r1", "r3", "r4"]);
    // The locked one is the right-most: the others line up with it.
    run_command(&mut harness, CommandId::AlignRight);
    assert_eq!(at(&harness, "r1"), (800.0, 100.0));
    assert_eq!(at(&harness, "r3"), (800.0, 160.0));
    assert_eq!(at(&harness, "r4"), (850.0, 300.0));
}

#[test]
fn distribute_spaces_the_layers_out_and_keeps_the_outer_two() {
    let mut harness = row(&["r1", "r2", "r3"]);
    run_command(&mut harness, CommandId::DistributeHorizontal);
    // 100 to 800 holds 260 of layers: two gaps of 220.
    assert_eq!(at(&harness, "r1"), (100.0, 100.0));
    assert_eq!(at(&harness, "r2"), (420.0, 220.0));
    assert_eq!(at(&harness, "r3"), (700.0, 160.0));
    assert_eq!(
        undo_label(&harness).as_deref(),
        Some("Undo Distribute horizontal spacing")
    );
}

#[test]
fn distribute_down_spaces_by_the_tops_and_bottoms() {
    let mut harness = harness_of(COLUMN);
    select(&mut harness, &["c1", "c2", "c3"]);
    run_command(&mut harness, CommandId::DistributeVertical);
    // 100 to 700 holds 250 of layers: two gaps of 175.
    assert_eq!(at(&harness, "c1"), (100.0, 100.0));
    assert_eq!(at(&harness, "c2"), (100.0, 375.0));
    assert_eq!(at(&harness, "c3"), (100.0, 600.0));
    assert_eq!(
        undo_label(&harness).as_deref(),
        Some("Undo Distribute vertical spacing")
    );
}

#[test]
fn tidy_up_makes_a_rough_grid_an_even_one() {
    let mut harness = harness_of(GRID);
    select(&mut harness, &["a", "b", "c", "d"]);
    run_command(&mut harness, CommandId::TidyUp);
    // Gaps across: 60 and 74, 67 on average. The rows go from 96 to 184 and
    // from 300 to 390: 116 apart. The grid starts at the top left of the
    // box around the four, 96 across and 96 down.
    assert_eq!(at(&harness, "a"), (96.0, 96.0));
    assert_eq!(at(&harness, "b"), (263.0, 96.0));
    assert_eq!(at(&harness, "c"), (96.0, 292.0));
    assert_eq!(at(&harness, "d"), (263.0, 292.0));
    assert_eq!(undo_label(&harness).as_deref(), Some("Undo Tidy up"));
}

#[test]
fn nothing_is_recorded_when_the_layers_are_lined_up_already() {
    let mut harness = row(&["r1", "r2", "r3"]);
    run_command(&mut harness, CommandId::AlignTop);
    let after_first = undo_label(&harness);
    run_command(&mut harness, CommandId::AlignTop);
    assert_eq!(undo_label(&harness), after_first);
    // And with only one undo step in the history, one undo undoes it all.
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    assert_eq!(undo_label(&harness), None);
}

#[test]
fn the_shortcuts_do_nothing_while_a_number_field_is_being_typed_in() {
    let mut harness = row(&["r1", "r2", "r3"]);
    harness.get_by_label("X").click();
    harness.run_steps(4);
    for id in [
        CommandId::AlignLeft,
        CommandId::DistributeHorizontal,
        CommandId::TidyUp,
    ] {
        run_command(&mut harness, id);
    }
    assert_eq!(at(&harness, "r2"), (300.0, 220.0));
    assert_eq!(undo_label(&harness), None);
}

#[test]
fn the_buttons_at_the_top_of_the_design_tab_line_layers_up() {
    let mut harness = row(&["r1", "r2", "r3"]);
    harness.get_by_label("Align right").click();
    harness.run_steps(6);
    assert_eq!(at(&harness, "r1"), (700.0, 100.0));
    assert_eq!(at(&harness, "r2"), (740.0, 220.0));
    assert_eq!(undo_label(&harness).as_deref(), Some("Undo Align right"));
    for name in [
        "Align left",
        "Align horizontal center",
        "Align top",
        "Align vertical center",
        "Align bottom",
    ] {
        assert!(!greyed(&harness, name), "{name}");
    }
}

#[test]
fn the_row_is_not_there_for_scenes_and_has_nothing_to_do_with_nothing_selected() {
    let mut harness = row(&["scene"]);
    assert!(harness.query_by_label("Align left").is_none());
    select(&mut harness, &[]);
    assert!(harness.query_by_label("Align left").is_none());
    // A layer: it is there.
    select(&mut harness, &["r1"]);
    assert!(harness.query_by_label("Align left").is_some());
}

#[test]
fn the_more_menu_spaces_out_and_greys_out_what_cannot_run_saying_why() {
    // One layer: it can be lined up, not spaced out.
    let mut harness = row(&["r1"]);
    harness.get_by_label("Space out and tidy up").click();
    harness.run_steps(6);
    assert!(greyed(&harness, "Distribute horizontal spacing"));
    assert!(greyed(&harness, "Tidy up"));
    let line = harness
        .get_by_label("Distribute vertical spacing")
        .rect()
        .center();
    harness.hover_at(line);
    harness.run_steps(40);
    assert!(
        harness
            .query_by_label("Select three or more layers to space out.")
            .is_some(),
        "the reason"
    );

    // Three: the line runs.
    let mut harness = row(&["r1", "r2", "r3"]);
    harness.get_by_label("Space out and tidy up").click();
    harness.run_steps(6);
    harness
        .get_by_label("Distribute horizontal spacing")
        .click();
    harness.run_steps(6);
    assert_eq!(at(&harness, "r2"), (420.0, 220.0));
}

#[test]
fn a_disabled_button_says_what_it_needs() {
    let mut harness = row(&["r4"]);
    // Only a locked layer is selected.
    assert!(greyed(&harness, "Align left"));
    let button = harness.get_by_label("Align left").rect().center();
    harness.hover_at(button);
    harness.run_steps(40);
    assert!(
        harness
            .query_by_label("Align left. Unlock the layers to move them.")
            .is_some(),
        "the reason"
    );
}

#[test]
fn the_actions_panel_finds_the_arrange_commands() {
    let mut harness = row(&["r1", "r2", "r3"]);
    harness.key_press_modifiers(Modifiers::COMMAND, Key::P);
    harness.run_steps(4);
    harness.get_by_label("Search actions…").type_text("tidy");
    harness.run_steps(4);
    harness.key_press(Key::Enter);
    harness.run_steps(6);
    assert_eq!(undo_label(&harness).as_deref(), Some("Undo Tidy up"));
}

#[test]
fn the_arrange_menu_lists_the_commands_with_their_shortcuts() {
    let mut harness = row(&["r1", "r2", "r3"]);
    open_actions(&mut harness);
    let arrange = harness.get_by_label("Arrange").rect().center();
    harness.hover_at(arrange);
    harness.run_steps(6);
    // The panel is over the middle of the window, the Design tab's buttons
    // at the right.
    for id in [
        CommandId::AlignLeft,
        CommandId::AlignHorizontalCenter,
        CommandId::AlignRight,
        CommandId::AlignTop,
        CommandId::AlignVerticalCenter,
        CommandId::AlignBottom,
        CommandId::DistributeHorizontal,
        CommandId::DistributeVertical,
        CommandId::TidyUp,
    ] {
        let line = line_near(&harness, id.name(), arrange);
        assert!(!line.accesskit_node().is_disabled(), "{id:?}");
    }
    let line = line_near(&harness, "Align bottom", arrange).rect().center();
    click(&mut harness, line);
    assert_eq!(undo_label(&harness).as_deref(), Some("Undo Align bottom"));
    assert_eq!(at(&harness, "r1"), (100.0, 180.0));
}

#[test]
fn the_canvas_menu_of_layers_has_an_arrange_list() {
    let mut harness = row(&["r1", "r2", "r3"]);
    let on_r1 = screen(&harness, pos2(150.0, 150.0));
    right_click(&mut harness, on_r1);
    // The right click left the selection, which the menu works on.
    assert_eq!(harness.state().editor().selection.len(), 3);
    let line = harness.get_by_label("Arrange").rect().center();
    harness.hover_at(line);
    harness.run_steps(10);
    for name in ["Align left", "Distribute horizontal spacing", "Tidy up"] {
        let line = line_near(&harness, name, on_r1);
        assert!(!line.accesskit_node().is_disabled(), "{name}");
    }
    let left = line_near(&harness, "Align left", on_r1).rect().center();
    click(&mut harness, left);
    assert_eq!(at(&harness, "r2"), (100.0, 220.0));
    assert_eq!(undo_label(&harness).as_deref(), Some("Undo Align left"));
    assert!(
        harness.query_by_label("Arrange").is_none(),
        "the menu closed"
    );
}

/// The nine commands of the Arrange menu, by the names of their lines.
const ARRANGE_LINES: [CommandId; 9] = [
    CommandId::AlignLeft,
    CommandId::AlignHorizontalCenter,
    CommandId::AlignRight,
    CommandId::AlignTop,
    CommandId::AlignVerticalCenter,
    CommandId::AlignBottom,
    CommandId::DistributeHorizontal,
    CommandId::DistributeVertical,
    CommandId::TidyUp,
];

#[test]
fn the_arrange_list_of_the_canvas_menu_has_rows_of_one_width_that_hold_their_shortcuts() {
    let mut harness = row(&["r1", "r2", "r3"]);
    let on_r1 = screen(&harness, pos2(150.0, 150.0));
    right_click(&mut harness, on_r1);
    let line = harness.get_by_label("Arrange").rect().center();
    harness.hover_at(line);
    harness.run_steps(10);
    let rows: Vec<egui::Rect> = ARRANGE_LINES
        .iter()
        .map(|id| line_near(&harness, id.name(), on_r1).rect())
        .collect();
    // Every row starts and ends where the first does, so the hover colour,
    // the hairlines between the groups and the column of shortcuts all meet
    // the same edges.
    for (id, rect) in ARRANGE_LINES.iter().zip(&rows) {
        assert!(
            (rect.min.x - rows[0].min.x).abs() < 0.5 && (rect.max.x - rows[0].max.x).abs() < 0.5,
            "{id:?} is from {} to {}, and {:?} from {} to {}",
            rect.min.x,
            rect.max.x,
            ARRANGE_LINES[0],
            rows[0].min.x,
            rows[0].max.x
        );
    }
    // The list is as wide as its longest line asks, with room to spare:
    // the longest line is 257 points, and a list at the width of the
    // menu it opens from is 212.
    assert!(rows[0].width() >= 270.0, "{} points", rows[0].width());
}

#[test]
fn every_page_of_the_actions_panel_has_rows_of_one_width() {
    let mut harness = row(&["r1", "r2", "r3"]);
    open_actions(&mut harness);
    let search = harness.get_by_label("Search actions…").rect();
    let arrange = harness.get_by_label("Arrange").rect().center();
    harness.hover_at(arrange);
    harness.run_steps(6);
    // Where the commands' column starts.
    let column = line_near(&harness, "Align left", arrange).rect().min.x;
    for category in moshionly_app::commands::Category::ALL {
        let heading = harness.get_by_label(category.label()).rect().center();
        harness.hover_at(heading);
        harness.run_steps(6);
        // The lines of the page: buttons in the column, under the search.
        let rows: Vec<egui::Rect> = harness
            .get_all_by_role(egui::accesskit::Role::Button)
            .map(|node| node.rect())
            .filter(|rect| {
                (rect.min.x - column).abs() < 0.5
                    && rect.min.y > search.max.y
                    && rect.width() > 100.0
            })
            .collect();
        // Three rows at least, or all there are in a short page such as Help.
        let listed = moshionly_app::commands::CommandId::ALL
            .iter()
            .filter(|id| id.category() == category)
            .count();
        assert!(
            rows.len() >= listed.min(3),
            "{category:?} has {} rows",
            rows.len()
        );
        for rect in &rows {
            assert!(
                (rect.max.x - rows[0].max.x).abs() < 0.5,
                "a row of {category:?} ends at {}, and another at {}",
                rect.max.x,
                rows[0].max.x
            );
        }
    }
}

#[test]
fn the_canvas_menu_greys_out_what_one_layer_cannot_do_and_says_why() {
    let mut harness = row(&["r1"]);
    let on_r1 = screen(&harness, pos2(150.0, 150.0));
    right_click(&mut harness, on_r1);
    let line = harness.get_by_label("Arrange").rect().center();
    harness.hover_at(line);
    harness.run_steps(10);
    assert!(
        !line_near(&harness, "Align left", on_r1)
            .accesskit_node()
            .is_disabled()
    );
    assert!(greyed(&harness, "Tidy up"));
    let tidy = harness.get_by_label("Tidy up").rect().center();
    harness.hover_at(tidy);
    harness.run_steps(40);
    assert!(
        harness
            .query_by_label("Select two or more layers to tidy up.")
            .is_some(),
        "the reason"
    );
}

#[test]
fn the_canvas_menu_greys_out_arrange_when_no_command_can_run_and_says_why() {
    // Only a locked layer is selected: none of the Arrange commands can run.
    let mut harness = row(&["r4"]);
    // A click passes through a locked layer, but the box around the
    // selection takes the right click, and the menu is the layers'.
    let on_r4 = screen(&harness, pos2(875.0, 325.0));
    right_click(&mut harness, on_r4);
    assert_eq!(harness.state().editor().selection.len(), 1);
    assert!(
        harness.query_by_label("Cut").is_some(),
        "the menu of layers is open"
    );
    assert!(greyed(&harness, "Arrange"));
    let line = harness.get_by_label("Arrange").rect().center();
    harness.hover_at(line);
    harness.run_steps(40);
    assert!(
        harness
            .query_by_label("Unlock the layers to move them.")
            .is_some(),
        "the reason"
    );
    // A greyed-out line opens no list.
    assert!(
        harness
            .query_by_label("Distribute horizontal spacing")
            .is_none(),
        "no list beside it"
    );
    assert_eq!(undo_label(&harness), None);
}

#[test]
fn in_the_animate_tab_aligning_changes_the_layers_at_rest_and_adds_no_action() {
    let mut harness = row(&["r1", "r2", "r3"]);
    // The Animate tab, with the playhead partway.
    press(&mut harness, Modifiers::NONE, Key::M);
    assert_eq!(harness.state().inspector_tab(), InspectorTab::Animate);
    harness.state_mut().editor_mut().set_playhead(1000.0);
    harness.run_steps(4);
    let nodes = harness.state().editor().document().len();

    run_command(&mut harness, CommandId::AlignLeft);
    assert_eq!(at(&harness, "r2"), (100.0, 220.0));
    assert_eq!(
        harness.state().editor().document().len(),
        nodes,
        "no action was added"
    );
    assert_eq!(undo_label(&harness).as_deref(), Some("Undo Align left"));
    assert_eq!(harness.state().inspector_tab(), InspectorTab::Animate);

    // And the tooltip of the menu line says so.
    open_actions(&mut harness);
    let arrange = harness.get_by_label("Arrange").rect().center();
    harness.hover_at(arrange);
    harness.run_steps(6);
    let left = harness.get_by_label("Align left").rect().center();
    harness.hover_at(left);
    harness.run_steps(40);
    assert!(
        harness
            .query_by_label_contains("changes the layers at rest. It does not add an action.")
            .is_some(),
        "the tooltip"
    );
}

#[test]
fn in_the_design_tab_the_tooltip_does_not_mention_actions() {
    let mut harness = row(&["r1", "r2", "r3"]);
    let on_r1 = screen(&harness, pos2(150.0, 150.0));
    right_click(&mut harness, on_r1);
    let line = harness.get_by_label("Arrange").rect().center();
    harness.hover_at(line);
    harness.run_steps(10);
    let left = line_near(&harness, "Align left", on_r1).rect().center();
    harness.hover_at(left);
    harness.run_steps(40);
    assert!(
        harness
            .query_by_label("Line the layers up on the left-most edge.")
            .is_some(),
        "the tooltip"
    );
    assert!(
        harness
            .query_by_label_contains("does not add an action")
            .is_none()
    );
}

#[test]
fn text_that_hugs_its_words_lines_up_by_the_words_it_shows() {
    let session = SessionHandle::open(DEMO).expect("the demo opens");
    let mut harness = harness_on(session);
    let (title, raised) = (NodeId::from("title"), NodeId::from("raised"));
    harness
        .state_mut()
        .editor_mut()
        .selection
        .set([title.clone(), raised.clone()]);
    harness.run_steps(4);
    // The demo has no history, so what is undone below is all of it.
    assert_eq!(undo_label(&harness), None);
    // What is stored for a text: where it is and the box it has.
    let stored = |harness: &Harness<'_, Shell>, id: &NodeId| {
        let document = harness.state().editor().document().clone();
        let layer = document.get(id).unwrap().layer().unwrap();
        (layer.x, layer.y, layer.width, layer.height)
    };
    let before = (stored(&harness, &title), stored(&harness, &raised));
    run_command(&mut harness, CommandId::AlignRight);
    // Whatever width the words have, the right edges of what is drawn meet.
    let editor = harness.state_mut().editor_mut();
    let right = |editor: &mut moshionly_app::editor::Editor, id: &NodeId| {
        let frame = editor.frame_at_rest(id).expect("the text is drawn");
        frame.x + frame.width
    };
    let (a, b) = (right(editor, &title), right(editor, &raised));
    assert!((a - b).abs() < 0.02, "the right edges are {a} and {b}");
    assert_eq!(undo_label(&harness).as_deref(), Some("Undo Align right"));
    // The step did both: the words were given the box they are drawn in,
    // and a layer moved.
    let after = (stored(&harness, &title), stored(&harness, &raised));
    assert_ne!(
        (after.0.2, after.0.3),
        (before.0.2, before.0.3),
        "the title was given its box"
    );
    assert_ne!(after.1.0, before.1.0, "the other text moved");
    // The settling and the move are one step: one undo takes back both, and
    // leaves nothing to undo.
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    assert_eq!(undo_label(&harness), None);
    assert_eq!(
        (stored(&harness, &title), stored(&harness, &raised)),
        before
    );
}
