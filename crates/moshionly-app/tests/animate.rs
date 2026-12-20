//! Animating with the editor the way a person would, without a window:
//! adding actions from the Animate tab, editing them on the timeline,
//! scrubbing and playing, and making a short animation from scratch.

use egui::{Key, Modifiers, Pos2, pos2, vec2};
use egui_kittest::{
    Harness,
    kittest::{NodeT as _, Queryable as _},
};
use moshionly_agent::SessionHandle;
use moshionly_app::{
    editor::timeline::timeline_groups,
    settings::Settings,
    shell::{InspectorTab, Shell, untitled_session},
    theme,
    timeline::rows,
};
use moshionly_core::{NodeId, NodeType, model::NodeData};
use moshionly_render::{AssetLoader, FontLibrary, Renderer};

/// The demo project that comes with the engine.
const DEMO: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../moshionly-core/examples/demo.moshi"
);

/// The editor on `session` in a 1440 by 900 window, drawing on the test's
/// thread with the bundled fonts.
fn harness_on(session: SessionHandle) -> Harness<'static, Shell> {
    harness_sized(session, vec2(1440.0, 900.0))
}

/// The editor on `session` in a window of `size`.
fn harness_sized(session: SessionHandle, size: egui::Vec2) -> Harness<'static, Shell> {
    let renderer = Renderer::new(FontLibrary::bundled(), AssetLoader::default());
    let shell = Shell::headless(Settings::default(), session, renderer);
    let mut harness = Harness::builder()
        .with_size(size)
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

fn demo() -> Harness<'static, Shell> {
    harness_on(SessionHandle::open(DEMO).expect("the demo opens"))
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

/// Chooses `item` from the Add action menu.
fn add_action(harness: &mut Harness<'_, Shell>, item: &str) {
    harness
        .get_all_by_label("Add action")
        .next()
        .expect("an Add action button")
        .click();
    harness.run();
    harness.get_by_label(item).click();
    harness.run();
}

/// Types `text` into the field named `name` and presses Enter.
fn type_into(harness: &mut Harness<'_, Shell>, name: &str, text: &str) {
    harness.get_by_label(name).click_accesskit();
    harness.run();
    harness.get_by_label(name).type_text(text);
    harness.run();
    harness.key_press(Key::Enter);
    harness.run();
}

/// The actions of `layer`: id, type and span.
fn actions_of(harness: &Harness<'_, Shell>, layer: &str) -> Vec<(NodeId, NodeType, (f64, f64))> {
    let document = harness.state().editor().document();
    document
        .animations_targeting(&NodeId::from(layer))
        .into_iter()
        .map(|node| (node.id.clone(), node.node_type(), node.data.span().unwrap()))
        .collect()
}

/// The middle of the timeline bar of `action` on screen.
fn bar_center(harness: &Harness<'_, Shell>, action: &NodeId) -> Pos2 {
    let shell = harness.state();
    let document = shell.editor().document();
    let artboard = shell.editor().artboard().unwrap().clone();
    let groups = timeline_groups(document, &artboard, &Default::default());
    let shown = rows(&groups);
    let (row, bar) = shown
        .iter()
        .enumerate()
        .find_map(|(index, row)| match *row {
            moshionly_app::timeline::Row::Bar(g, b) if groups[g].bars[b].key == action.as_str() => {
                Some((index, &groups[g].bars[b]))
            }
            _ => None,
        })
        .expect("the action has a bar");
    let layout = shell.timeline_layout().expect("the timeline was drawn");
    layout.bar_rect(row, bar.start, bar.end).center()
}

#[test]
fn a_fade_added_in_the_animate_tab_is_edited_on_the_timeline() {
    let mut harness = demo();
    // The accent strip on the card has no actions of its own.
    harness
        .state_mut()
        .editor_mut()
        .selection
        .select(NodeId::from("accent"));
    harness.run();
    harness.key_press(Key::M);
    harness.run();
    assert_eq!(harness.state().inspector_tab(), InspectorTab::Animate);

    add_action(&mut harness, "Fade in");
    let actions = actions_of(&harness, "accent");
    assert_eq!(actions.len(), 1);
    let (fade, ty, (start, end)) = actions[0].clone();
    assert_eq!(ty, NodeType::FadeIn);
    assert_eq!((start, end), (0.0, 500.0), "at the playhead, half a second");
    assert_eq!(
        harness.state().editor().actions(),
        std::slice::from_ref(&fade)
    );
    // It is on the timeline, under its layer, and selected there too.
    let artboard = harness.state().editor().artboard().unwrap().clone();
    let groups = timeline_groups(
        harness.state().editor().document(),
        &artboard,
        &Default::default(),
    );
    let accent = groups.iter().find(|g| g.key == "accent").expect("a row");
    assert_eq!(accent.bars[0].key, fade.as_str());

    // Dragging its bar to the right moves it in the document.
    let from = bar_center(&harness, &fade);
    let layout = harness.state().timeline_layout().unwrap();
    let to = from + vec2(layout.scale.points_per_ms * 400.0, 0.0);
    drag(&mut harness, from, to);
    let (_, _, (moved_start, moved_end)) = actions_of(&harness, "accent")[0].clone();
    assert!(moved_start > 300.0, "it moved: {moved_start}");
    assert_eq!(moved_end - moved_start, 500.0, "and kept its length");
    assert_eq!(
        harness.state().editor().undo_label().as_deref(),
        Some("Undo Move action")
    );
    // One undo puts it back.
    harness.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    harness.run();
    assert_eq!(actions_of(&harness, "accent")[0].2, (0.0, 500.0));

    // Scrubbing in the ruler shows the strip fading in.
    let layout = harness.state().timeline_layout().unwrap();
    let at = pos2(layout.scale.x(250.0), layout.ruler.center().y);
    click(&mut harness, at);
    let playhead = harness.state().editor().playhead();
    assert!((playhead - 250.0).abs() < 10.0, "{playhead}");
    let scene = harness
        .state_mut()
        .editor_mut()
        .scene(&artboard)
        .expect("a scene");
    let opacity = find(&scene.nodes, "accent").expect("the strip is drawn");
    assert!(opacity > 0.05 && opacity < 0.95, "half faded: {opacity}");
    let picture = harness.state().pictures().picture(&artboard).unwrap();
    assert_eq!(
        picture.key.time,
        Some(playhead),
        "the canvas shows that moment"
    );
}

/// The opacity of the scene node made for layer `id`.
fn find(nodes: &[moshionly_core::SceneNode], id: &str) -> Option<f32> {
    nodes.iter().find_map(|node| {
        if node.id.as_str() == id {
            return Some(node.opacity as f32);
        }
        match &node.content {
            moshionly_core::scene::Content::Group { children } => find(children, id),
            _ => None,
        }
    })
}

#[test]
fn the_loop_button_tooltip_shows_its_key() {
    let mut harness = demo();
    let at = harness.get_by_label("Loop playback").rect().center();
    harness.hover_at(at);
    for _ in 0..60 {
        harness.step();
    }
    let key = if cfg!(target_os = "macos") {
        "⌥L"
    } else {
        "Alt+L"
    };
    assert!(
        harness.query_by_label(key).is_some(),
        "the tooltip names the key of loop playback"
    );
}

#[test]
fn playing_moves_the_playhead_with_the_clock_and_stops_at_the_end() {
    let mut harness = demo();
    harness.key_press(Key::End);
    harness.run();
    assert_eq!(harness.state().editor().playhead(), 4000.0);
    harness.key_press(Key::Home);
    harness.run();
    // Loop playback is Option and L: L is the line tool.
    harness.key_press_modifiers(Modifiers::ALT, Key::L);
    harness.run();
    // Space plays: from the start, a sixtieth of a second a frame.
    harness.key_press(Key::Space);
    for _ in 0..30 {
        harness.step();
    }
    assert!(harness.state().is_playing());
    let time = harness.state().editor().playhead();
    assert!((time - 500.0).abs() < 40.0, "half a second in: {time}");
    // Without a loop it stops at the end.
    for _ in 0..240 {
        harness.step();
    }
    assert!(!harness.state().is_playing());
    assert_eq!(harness.state().editor().playhead(), 4000.0);
    // Period and comma step a frame at a time.
    harness.key_press(Key::Comma);
    harness.run();
    let back = harness.state().editor().playhead();
    assert!((back - (4000.0 - 1000.0 / 60.0)).abs() < 0.01, "{back}");
}

#[test]
fn home_and_end_still_jump_though_the_timeline_has_no_buttons_for_it() {
    let mut harness = demo();
    assert!(harness.query_by_label("Jump to start").is_none());
    assert!(harness.query_by_label("Jump to end").is_none());
    harness.key_press(Key::End);
    harness.run();
    assert_eq!(harness.state().editor().playhead(), 4000.0);
    harness.key_press(Key::Home);
    harness.run();
    assert_eq!(harness.state().editor().playhead(), 0.0);
}

#[test]
fn leaving_the_animate_tab_pauses_playback() {
    let mut harness = demo();
    for leave in ["M", "the Design tab"] {
        harness.key_press(Key::Home);
        harness.run();
        harness.key_press(Key::Space);
        for _ in 0..12 {
            harness.step();
        }
        assert!(harness.state().is_playing());
        assert_eq!(harness.state().inspector_tab(), InspectorTab::Animate);
        if leave == "M" {
            harness.key_press(Key::M);
        } else {
            // What the Design tab button does.
            harness.state_mut().inspector_mut().tab = InspectorTab::Design;
        }
        harness.run_steps(3);
        assert_eq!(harness.state().inspector_tab(), InspectorTab::Design);
        assert!(!harness.state().is_playing(), "{leave} paused it");
        // The playhead stays where playback left it.
        let paused = harness.state().editor().playhead();
        assert!(paused > 0.0, "{paused}");
        for _ in 0..10 {
            harness.step();
        }
        assert_eq!(harness.state().editor().playhead(), paused);
    }
}

/// Clicks the bar of `action` on the timeline: the action and its layer
/// are selected, and the Animate tab shows it.
fn select_action(harness: &mut Harness<'_, Shell>, action: &NodeId) {
    let at = bar_center(harness, action);
    click(harness, at);
    assert_eq!(
        harness.state().editor().actions(),
        std::slice::from_ref(action)
    );
    assert_eq!(harness.state().inspector_tab(), InspectorTab::Animate);
}

#[test]
fn layer_commands_work_on_the_layer_once_the_person_turns_to_it() {
    let mut harness = demo();
    let (dot, dotin) = (NodeId::from("dot"), NodeId::from("dotin"));
    let undo = |harness: &Harness<'_, Shell>| harness.state().editor().undo_label();

    // In the Animate tab, Duplicate works on the selected action.
    select_action(&mut harness, &dotin);
    harness.key_press_modifiers(Modifiers::COMMAND, Key::D);
    harness.run();
    assert_eq!(undo(&harness).as_deref(), Some("Undo Duplicate action"));
    harness.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    harness.run();

    // Switching to the Design tab turns to the layer.
    select_action(&mut harness, &dotin);
    harness.key_press(Key::M);
    harness.run();
    assert!(harness.state().editor().actions().is_empty());
    assert_eq!(
        harness.state().editor().selection.ids(),
        std::slice::from_ref(&dot)
    );
    harness.key_press_modifiers(Modifiers::COMMAND, Key::D);
    harness.run();
    assert_eq!(
        undo(&harness).as_deref(),
        Some("Undo Duplicate"),
        "the layer"
    );
    harness.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    harness.run();

    // So does clicking the layer on the canvas, though it is selected.
    // At two seconds the dot has grown in; a click there picks it, as it
    // is in the card's group, which is open.
    select_action(&mut harness, &dotin);
    harness.state_mut().editor_mut().set_playhead(2000.0);
    harness.run();
    let at = screen(&harness, pos2(240.0 + 526.0, 340.0 + 326.0));
    click(&mut harness, at);
    assert_eq!(
        harness.state().editor().selection.ids(),
        std::slice::from_ref(&dot)
    );
    assert!(harness.state().editor().actions().is_empty());
    harness.key_press_modifiers(Modifiers::COMMAND, Key::G);
    harness.run();
    assert_eq!(undo(&harness).as_deref(), Some("Undo Group"), "the layer");
    harness.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    harness.run();

    // And clicking its row in the layer list.
    select_action(&mut harness, &dotin);
    harness
        .get_all_by_label("Dot")
        .next()
        .expect("the dot's row")
        .click();
    harness.run();
    assert!(harness.state().editor().actions().is_empty());
    harness.key_press(Key::Backspace);
    harness.run();
    assert_eq!(undo(&harness).as_deref(), Some("Undo Delete layer"));
    assert!(!harness.state().editor().document().contains(&dot));
}

#[test]
fn a_folder_header_and_delete_take_the_folder_away() {
    let mut harness = demo();
    // The dot's pop and the count, grouped from the timeline's selection.
    // A folder is listed first, so it is in view.
    let (pop, count) = (NodeId::from("dotin"), NodeId::from("count"));
    select_action(&mut harness, &pop);
    let at = bar_center(&harness, &count);
    harness.hover_at(at);
    harness.event(egui::Event::ModifiersChanged(Modifiers::SHIFT));
    harness.event(egui::Event::PointerButton {
        pos: at,
        button: egui::PointerButton::Primary,
        pressed: true,
        modifiers: Modifiers::SHIFT,
    });
    harness.event(egui::Event::PointerButton {
        pos: at,
        button: egui::PointerButton::Primary,
        pressed: false,
        modifiers: Modifiers::SHIFT,
    });
    harness.event(egui::Event::ModifiersChanged(Modifiers::NONE));
    harness.run();
    assert_eq!(
        harness.state().editor().actions(),
        [pop.clone(), count.clone()]
    );
    harness.key_press_modifiers(Modifiers::COMMAND, Key::G);
    harness.run();
    let folder = harness
        .state()
        .editor()
        .document()
        .parent_of(&pop)
        .unwrap()
        .id
        .clone();

    // A click on the folder's header selects it, with what is in it.
    harness.get_by_label("Folder 1").click();
    harness.run();
    assert_eq!(
        harness.state().editor().actions(),
        [folder.clone(), count.clone(), pop.clone()]
    );
    assert_eq!(harness.state().inspector_tab(), InspectorTab::Animate);
    harness.key_press(Key::Backspace);
    harness.run();
    let document = harness.state().editor().document();
    for gone in [&folder, &pop, &count] {
        assert!(!document.contains(gone), "{gone}");
    }
    for layer in ["dot", "raised"] {
        assert!(document.contains(&NodeId::from(layer)), "{layer}");
    }
    assert!(harness.query_by_label("Folder 1").is_none());
}

#[test]
fn a_resize_shows_the_size_it_keeps_until_one_is_typed() {
    let mut harness = demo();
    // The accent strip is 600 by 12.
    harness
        .state_mut()
        .editor_mut()
        .selection
        .select(NodeId::from("accent"));
    harness.run();
    harness.key_press(Key::M);
    harness.run();
    // Far down the menu: chosen through accessibility, as it may be
    // scrolled out of view.
    harness
        .get_all_by_label("Add action")
        .next()
        .expect("an Add action button")
        .click();
    harness.run();
    harness.get_by_label("Resize").click_accesskit();
    harness.run();
    let resize = harness.state().editor().actions()[0].clone();
    // The width and height written in its `to`, and whether it has one.
    let to = |harness: &Harness<'_, Shell>| {
        let document = harness.state().editor().document();
        let to = document.get(&resize).unwrap().to_value()["to"].clone();
        (to["width"].as_f64(), to["height"].as_f64(), !to.is_null())
    };
    let shown = |harness: &Harness<'_, Shell>, name: &str| {
        harness.get_by_label(name).accesskit_node().numeric_value()
    };

    // A new resize changes the width only: the height shown is the one
    // it keeps, the design's, not 0.
    assert_eq!(to(&harness), (Some(200.0), None, true));
    assert_eq!(shown(&harness, "W"), Some(200.0));
    assert_eq!(shown(&harness, "H"), Some(12.0));

    // Typing a height writes it; its × leaves it out again. The field
    // stays the same field once written, so a scrub or a colour picker
    // that writes a part carries on instead of stopping.
    let field_id = |harness: &Harness<'_, Shell>| harness.get_by_label("H").accesskit_node().id();
    let unwritten = field_id(&harness);
    type_into(&mut harness, "H", "40");
    assert_eq!(to(&harness), (Some(200.0), Some(40.0), true));
    assert_eq!(field_id(&harness), unwritten);
    harness
        .get_by_label("H: end on the design value")
        .click_accesskit();
    harness.run();
    assert_eq!(to(&harness), (Some(200.0), None, true));
    assert_eq!(shown(&harness, "H"), Some(12.0));

    // With the width left out too, nothing is left: the whole value is.
    harness
        .get_by_label("W: end on the design value")
        .click_accesskit();
    harness.run();
    assert_eq!(to(&harness), (None, None, false));
    assert!(harness.query_by_label("Design value").is_some());
}

/// The editor on a box with a fill action whose From and To are both
/// gradients, the action selected in the Animate tab.
fn on_a_fill_action() -> Harness<'static, Shell> {
    let document = moshionly_core::io::parse(
        r##"{"format":"moshionly","version":4,"name":"T","nodes":[
        {"id":"ab","parent":null,"index":"a0","type":"artboard","width":600,"height":400,"duration":2000},
        {"id":"box","parent":"ab","index":"a0","type":"rect","x":100,"y":100,"width":300,"height":200,"fill":"#FF0000"},
        {"id":"tint","parent":"ab","index":"a0","type":"fill","target":"box","start":0,"end":1000,
         "from":{"type":"linear_gradient","stops":[{"offset":0,"color":"#FF0000"},{"offset":1,"color":"#0000FF"}]},
         "to":{"type":"linear_gradient","start":[0,0.5],"end":[1,0.5],"stops":[{"offset":0,"color":"#00FF00"},{"offset":1,"color":"#FFFF00"}]}}
        ]}"##,
    )
    .unwrap();
    let mut harness = harness_on(SessionHandle::from_document(document));
    {
        let shell = harness.state_mut();
        shell.editor_mut().selection.select(NodeId::from("box"));
        shell.editor_mut().set_actions([NodeId::from("tint")]);
        shell.inspector_mut().tab = InspectorTab::Animate;
    }
    harness.run();
    harness.run();
    harness
}

/// The `from` or `to` of the fill action, as the document has it.
fn tint_value(harness: &Harness<'_, Shell>, end: &str) -> serde_json::Value {
    let document = harness.state().editor().document();
    document.get(&NodeId::from("tint")).unwrap().to_value()[end].clone()
}

#[test]
fn a_fill_actions_from_and_to_are_edited_like_the_design_tabs_fill() {
    let mut harness = on_a_fill_action();
    // Each end has the rows of a gradient: a kind, a bar, a direction and its
    // stops.
    assert_eq!(harness.get_all_by_label("Gradient bar").count(), 2);
    assert!(
        harness
            .query_by_label("From fill paint: Linear gradient")
            .is_some()
    );
    assert!(
        harness
            .query_by_label("To fill paint: Linear gradient")
            .is_some()
    );
    assert_eq!(
        tint_value(&harness, "to")["stops"]
            .as_array()
            .unwrap()
            .len(),
        2
    );

    // A stop added to the end changes only the end, as one step.
    // (Clicked through accessibility: the panel is longer than the window.)
    harness
        .get_all_by_label("Add stop")
        .nth(1)
        .unwrap()
        .click_accesskit();
    harness.run();
    assert_eq!(
        tint_value(&harness, "to")["stops"]
            .as_array()
            .unwrap()
            .len(),
        3
    );
    assert_eq!(
        tint_value(&harness, "from")["stops"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    assert_eq!(
        harness.state().editor().undo_label().as_deref(),
        Some("Undo Add gradient stop")
    );

    // Its direction is typed, in the field of its own.
    let angle = harness.get_all_by_label("Gradient angle").nth(1).unwrap();
    assert_eq!(angle.accesskit_node().numeric_value(), Some(0.0));
    angle.click_accesskit();
    harness.run();
    harness
        .get_all_by_label("Gradient angle")
        .nth(1)
        .unwrap()
        .type_text("90");
    harness.run();
    harness.key_press(Key::Enter);
    harness.run();
    // Top to bottom is what a gradient is when its start and end are left out.
    let to = tint_value(&harness, "to");
    assert!(to.get("start").is_none() && to.get("end").is_none(), "{to}");
    assert_eq!(to["type"], "linear_gradient");
    assert!(
        tint_value(&harness, "from").get("start").is_none(),
        "From is as it was"
    );

    // The kind changes at one end and the other keeps its own.
    harness
        .get_by_label("To fill paint: Linear gradient")
        .click_accesskit();
    harness.run();
    harness.get_by_label("Radial gradient").click_accesskit();
    harness.run();
    assert_eq!(tint_value(&harness, "to")["type"], "radial_gradient");
    assert_eq!(tint_value(&harness, "to")["rotation"], 90.0);
    assert_eq!(tint_value(&harness, "from")["type"], "linear_gradient");
}

#[test]
fn the_timeline_context_menu_works_on_the_selected_actions() {
    let mut harness = demo();
    let dot = NodeId::from("dotin");
    let at = bar_center(&harness, &dot);
    click(&mut harness, at);
    assert_eq!(
        harness.state().editor().actions(),
        std::slice::from_ref(&dot)
    );
    assert_eq!(
        harness.state().editor().selection.ids(),
        [NodeId::from("dot")],
        "selecting an action selects its layer"
    );
    harness.hover_at(at);
    harness.event(egui::Event::PointerButton {
        pos: at,
        button: egui::PointerButton::Secondary,
        pressed: true,
        modifiers: Modifiers::NONE,
    });
    harness.event(egui::Event::PointerButton {
        pos: at,
        button: egui::PointerButton::Secondary,
        pressed: false,
        modifiers: Modifiers::NONE,
    });
    harness.run();
    harness.get_by_label("Duplicate").click();
    harness.run();
    let grows: Vec<_> = actions_of(&harness, "dot")
        .into_iter()
        .filter(|(_, ty, _)| *ty == NodeType::GrowIn)
        .collect();
    assert_eq!(grows.len(), 2, "copied");
    // Delete takes away the selected copy, not the layer.
    harness.key_press(Key::Backspace);
    harness.run();
    assert_eq!(actions_of(&harness, "dot").len(), 1);
    assert!(
        harness
            .state()
            .editor()
            .document()
            .contains(&NodeId::from("dot"))
    );
}

/// The text the app put on the system clipboard during the last step.
fn copied_text(harness: &Harness<'_, Shell>) -> String {
    harness
        .output()
        .platform_output
        .commands
        .iter()
        .find_map(|command| match command {
            egui::OutputCommand::CopyText(text) => Some(text.clone()),
            _ => None,
        })
        .expect("something went on the clipboard")
}

/// Brings the row of `action` into view on the timeline, which the rows
/// at the bottom are not at first, by selecting it.
fn scroll_to(harness: &mut Harness<'_, Shell>, action: &NodeId) {
    let shell = harness.state_mut();
    let layer = shell
        .editor()
        .document()
        .get(action)
        .and_then(|node| node.target().cloned())
        .expect("an action on a layer");
    shell.editor_mut().selection.select(layer);
    shell.editor_mut().set_actions([action.clone()]);
    harness.run();
}

/// The entry `label` of the context menu opened at `at`: the one nearest
/// it, as other buttons may have the same name.
fn menu_entry<'a>(
    harness: &'a Harness<'_, Shell>,
    label: &'a str,
    at: Pos2,
) -> egui_kittest::Node<'a> {
    harness
        .get_all_by_label(label)
        .min_by(|a, b| {
            let near = |node: &egui_kittest::Node<'_>| node.rect().center().distance(at);
            near(a).total_cmp(&near(b))
        })
        .expect("the menu has the entry")
}

/// Opens the context menu of the timeline bar of `action`.
fn right_click_bar(harness: &mut Harness<'_, Shell>, action: &NodeId) {
    scroll_to(harness, action);
    let at = bar_center(harness, action);
    harness.hover_at(at);
    for pressed in [true, false] {
        harness.event(egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Secondary,
            pressed,
            modifiers: Modifiers::NONE,
        });
    }
    harness.run();
}

fn easing_of(harness: &Harness<'_, Shell>, action: &str) -> Option<moshionly_core::Easing> {
    harness
        .state()
        .editor()
        .document()
        .get(&NodeId::from(action))
        .and_then(|node| node.data.easing().copied())
}

#[test]
fn a_fade_copied_from_the_timeline_is_pasted_onto_two_layers_in_one_step() {
    let mut harness = demo();
    // Click the card's fade on the timeline and copy it.
    let fade = NodeId::from("cardfade");
    scroll_to(&mut harness, &fade);
    select_action(&mut harness, &fade);
    harness.event(egui::Event::Copy);
    harness.step();
    let copied = copied_text(&harness);
    assert!(copied.contains("\"moshionly\":\"actions\""), "{copied}");
    harness.run();

    // Two other layers, and the playhead at 1.2 seconds.
    harness
        .state_mut()
        .editor_mut()
        .selection
        .set([NodeId::from("title"), NodeId::from("dot")]);
    harness.state_mut().editor_mut().set_playhead(1200.0);
    harness.run();
    harness.event(egui::Event::Paste(copied));
    harness.run();
    for layer in ["title", "dot"] {
        let fades: Vec<_> = actions_of(&harness, layer)
            .into_iter()
            .filter(|(_, ty, _)| *ty == NodeType::FadeIn)
            .collect();
        assert_eq!(fades.len(), 1, "{layer}");
        assert_eq!(fades[0].2, (1200.0, 1700.0), "{layer}: at the playhead");
    }
    // The card kept its fade, and the copies are the selected actions,
    // shown on the timeline.
    assert_eq!(actions_of(&harness, "card")[0].2, (0.0, 500.0));
    assert_eq!(harness.state().editor().actions().len(), 2);
    assert_eq!(harness.state().inspector_tab(), InspectorTab::Animate);
    assert_eq!(
        harness.state().editor().undo_label().as_deref(),
        Some("Undo Paste actions")
    );
    // One undo takes both away.
    harness.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    harness.run();
    for layer in ["title", "dot"] {
        assert!(
            actions_of(&harness, layer)
                .iter()
                .all(|(_, ty, _)| *ty != NodeType::FadeIn),
            "{layer}"
        );
    }
}

/// Clicks the bar of `action` on the timeline, after scrolling it into
/// view.
fn click_bar(harness: &mut Harness<'_, Shell>, action: &NodeId) {
    scroll_to(harness, action);
    select_action(harness, action);
}

#[test]
fn the_timeline_menu_copies_and_pastes_actions_and_easing() {
    let mut harness = demo();
    let (fade, grow, text) = (
        NodeId::from("cardfade"),
        NodeId::from("dotin"),
        NodeId::from("titlein"),
    );
    // With nothing copied there is nothing to paste: the entries are grey.
    click_bar(&mut harness, &grow);
    right_click_bar(&mut harness, &grow);
    let at = bar_center(&harness, &grow);
    for entry in ["Paste actions", "Paste easing"] {
        assert!(
            menu_entry(&harness, entry, at)
                .accesskit_node()
                .is_disabled(),
            "{entry}"
        );
    }
    for entry in ["Copy actions", "Copy easing"] {
        assert!(
            !menu_entry(&harness, entry, at)
                .accesskit_node()
                .is_disabled(),
            "{entry}"
        );
    }
    // Copy the card's fade from its menu, and paste it from the menu of
    // the dot's grow: onto the dot, at the playhead.
    harness.key_press(Key::Escape);
    harness.run();
    right_click_bar(&mut harness, &fade);
    let at = bar_center(&harness, &fade);
    menu_entry(&harness, "Copy actions", at).click();
    harness.run();
    harness.state_mut().editor_mut().set_playhead(2200.0);
    right_click_bar(&mut harness, &grow);
    let at = bar_center(&harness, &grow);
    menu_entry(&harness, "Paste actions", at).click();
    harness.run();
    let fades: Vec<_> = actions_of(&harness, "dot")
        .into_iter()
        .filter(|(_, ty, _)| *ty == NodeType::FadeIn)
        .collect();
    assert_eq!(fades.len(), 1);
    assert_eq!(fades[0].2, (2200.0, 2700.0));

    // The easing of the grow, given to the title's text animation.
    let bounce = moshionly_core::Easing::Bounce { intensity: 70.0 };
    harness
        .state_mut()
        .editor_mut()
        .apply(
            "Bounce",
            &[moshionly_core::Edit::set(
                "dotin",
                "easing",
                serde_json::to_value(bounce).unwrap(),
            )],
        )
        .unwrap();
    right_click_bar(&mut harness, &grow);
    let at = bar_center(&harness, &grow);
    menu_entry(&harness, "Copy easing", at).click();
    harness.run();
    right_click_bar(&mut harness, &text);
    let at = bar_center(&harness, &text);
    menu_entry(&harness, "Paste easing", at).click();
    harness.run();
    assert_eq!(easing_of(&harness, "titlein"), Some(bounce));
    assert_eq!(
        harness.state().editor().undo_label().as_deref(),
        Some("Undo Paste easing")
    );
}

#[test]
fn easing_is_copied_and_pasted_with_the_buttons_and_the_shortcuts() {
    let mut harness = demo();
    let bounce = moshionly_core::Easing::Bounce { intensity: 70.0 };
    harness
        .state_mut()
        .editor_mut()
        .apply(
            "Bounce",
            &[moshionly_core::Edit::set(
                "dotin",
                "easing",
                serde_json::to_value(bounce).unwrap(),
            )],
        )
        .unwrap();
    click_bar(&mut harness, &NodeId::from("dotin"));
    // In the Animate tab's easing section: Paste is grey until something
    // is copied, Copy puts the curve on the clipboard.
    assert!(
        harness
            .get_by_label("Paste easing")
            .accesskit_node()
            .is_disabled()
    );
    harness.get_by_label("Copy easing").click();
    harness.step();
    let text = copied_text(&harness);
    assert!(text.contains("\"moshionly\":\"easing\""), "{text}");
    harness.run();
    click_bar(&mut harness, &NodeId::from("cardslide"));
    harness.get_by_label("Paste easing").click();
    harness.run();
    assert_eq!(easing_of(&harness, "cardslide"), Some(bounce));

    // The shortcuts: ⌥⇧⌘C copies, ⌥⇧⌘V pastes.
    let all = Modifiers::COMMAND | Modifiers::ALT | Modifiers::SHIFT;
    harness.key_press_modifiers(all, Key::C);
    harness.run();
    click_bar(&mut harness, &NodeId::from("cardfade"));
    assert_ne!(easing_of(&harness, "cardfade"), Some(bounce));
    harness.key_press_modifiers(all, Key::V);
    harness.run();
    assert_eq!(easing_of(&harness, "cardfade"), Some(bounce));
    // One undo puts the old easing back.
    harness.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    harness.run();
    assert_ne!(easing_of(&harness, "cardfade"), Some(bounce));
}

/// Opens the Actions panel on its Edit commands (or leaves it open there).
fn open_edit_menu(harness: &mut Harness<'_, Shell>) {
    if harness.query_by_label("Edit").is_none() {
        harness.key_press_modifiers(Modifiers::COMMAND, Key::P);
        harness.run();
    }
    let edit = harness.get_by_label("Edit").rect().center();
    harness.hover_at(edit);
    harness.run();
}

#[test]
fn the_edit_menu_copies_the_actions_of_a_layer_and_pastes_them_onto_another() {
    let mut harness = demo();
    let names = [
        "Copy actions",
        "Paste actions",
        "Copy easing",
        "Paste easing",
    ];
    // Nothing is selected: nothing to copy, and nothing copied to paste.
    open_edit_menu(&mut harness);
    for name in names {
        let entry = harness.get_by_label(name);
        assert!(entry.accesskit_node().is_disabled(), "{name}");
    }

    // A layer with actions: they are copied from the menu.
    harness
        .state_mut()
        .editor_mut()
        .selection
        .select(NodeId::from("card"));
    harness.run();
    open_edit_menu(&mut harness);
    let enabled = |harness: &Harness<'_, Shell>, name: &str| {
        !harness.get_by_label(name).accesskit_node().is_disabled()
    };
    assert!(enabled(&harness, "Copy actions"));
    assert!(!enabled(&harness, "Paste actions"), "nothing copied yet");
    harness.get_by_label("Copy actions").click();
    harness.step();
    let text = copied_text(&harness);
    assert!(text.contains("\"moshionly\":\"actions\""));
    assert!(text.contains("cardfade") && text.contains("cardslide"));
    harness.run();

    // The accent strip has none; the menu pastes both onto it.
    harness
        .state_mut()
        .editor_mut()
        .selection
        .select(NodeId::from("accent"));
    harness.run();
    open_edit_menu(&mut harness);
    assert!(enabled(&harness, "Paste actions"));
    harness.get_by_label("Paste actions").click();
    harness.run();
    let on_accent: Vec<NodeType> = actions_of(&harness, "accent")
        .into_iter()
        .map(|(_, ty, _)| ty)
        .collect();
    assert_eq!(on_accent, [NodeType::FadeIn, NodeType::SlideIn]);
}

#[test]
fn the_layers_menu_and_the_actions_panel_have_the_commands_for_actions() {
    let mut harness = demo();
    // The layer list's menu, on a layer with actions.
    let row = harness
        .get_all_by_label("Card")
        .find(|node| node.rect().center().x < 240.0)
        .expect("the card's row in the layer list")
        .rect()
        .center();
    harness.hover_at(row);
    harness.event(egui::Event::PointerButton {
        pos: row,
        button: egui::PointerButton::Secondary,
        pressed: true,
        modifiers: Modifiers::NONE,
    });
    harness.event(egui::Event::PointerButton {
        pos: row,
        button: egui::PointerButton::Secondary,
        pressed: false,
        modifiers: Modifiers::NONE,
    });
    harness.run();
    assert!(
        !harness
            .get_by_label("Copy actions")
            .accesskit_node()
            .is_disabled()
    );
    harness.get_by_label("Copy actions").click();
    harness.step();
    assert!(copied_text(&harness).contains("\"moshionly\":\"actions\""));
    harness.run();

    // The Actions panel finds all four by what they are called.
    harness.key_press_modifiers(Modifiers::COMMAND, Key::P);
    harness.run();
    harness.get_by_label("Search actions…").type_text("easing");
    harness.run();
    for name in ["Copy easing", "Paste easing"] {
        assert!(harness.query_by_label(name).is_some(), "{name}");
    }
    harness.get_by_label("Search actions…").type_text(" paste");
    harness.run();
    assert!(harness.query_by_label("Copy easing").is_none());
    assert!(harness.query_by_label("Paste easing").is_some());
    harness.key_press(Key::Escape);
    harness.run();
    harness.key_press_modifiers(Modifiers::COMMAND, Key::P);
    harness.run();
    harness.get_by_label("Search actions…").type_text("actions");
    harness.run();
    for name in ["Copy actions", "Paste actions"] {
        assert!(harness.query_by_label(name).is_some(), "{name}");
    }
}

/// Copies with ⌘C and returns the text that went on the clipboard.
fn copy_now(harness: &mut Harness<'_, Shell>) -> String {
    harness.event(egui::Event::Copy);
    harness.step();
    let text = copied_text(harness);
    harness.run();
    text
}

#[test]
fn select_all_after_a_bar_click_copies_the_layers_and_the_bar_clicked_again_the_actions() {
    let mut harness = demo();
    let bar = NodeId::from("titlein");
    click_bar(&mut harness, &bar);
    assert!(copy_now(&mut harness).contains("\"moshionly\":\"actions\""));
    // ⌘A selects every layer; the action's layer is among them and the
    // action is still shown, but the layers were touched last.
    harness.key_press_modifiers(Modifiers::COMMAND, Key::A);
    harness.run();
    assert!(harness.state().editor().selection.ids().len() > 1);
    assert_eq!(
        harness.state().editor().actions(),
        std::slice::from_ref(&bar)
    );
    let text = copy_now(&mut harness);
    assert!(text.contains("\"moshionly\":\"clipboard\""), "{text}");
    // The bar clicked again is about the action once more.
    select_action(&mut harness, &bar);
    assert!(copy_now(&mut harness).contains("\"moshionly\":\"actions\""));
    // On the Design tab, which lets go of actions, Copy is for layers.
    harness.key_press(Key::M);
    harness.run();
    assert_eq!(harness.state().inspector_tab(), InspectorTab::Design);
    assert!(copy_now(&mut harness).contains("\"moshionly\":\"clipboard\""));
}

#[test]
fn a_folder_of_actions_is_copied_and_pasted_as_a_folder_for_each_layer() {
    use moshionly_core::NodeType;
    let mut harness = demo();
    harness.key_press(Key::M);
    harness.run();
    // The card's fade and slide in a folder, selected as a whole.
    let editor = harness.state_mut().editor_mut();
    editor.set_actions([NodeId::from("cardfade"), NodeId::from("cardslide")]);
    let folder = editor.group_actions().expect("the folder is made");
    editor.select_folder(&folder);
    editor.select_targets();
    harness.run();
    let text = copy_now(&mut harness);
    assert!(text.contains("\"moshionly\":\"actions\""), "{text}");
    assert!(text.contains("animation_group"), "{text}");
    let folders = |harness: &Harness<'_, Shell>| {
        let document = harness.state().editor().document();
        document
            .nodes()
            .filter(|node| node.node_type() == NodeType::AnimationGroup)
            .count()
    };
    assert_eq!(folders(&harness), 1);
    harness
        .state_mut()
        .editor_mut()
        .selection
        .set([NodeId::from("title"), NodeId::from("dot")]);
    harness.run();
    harness.event(egui::Event::Paste(text));
    harness.run();
    // A new folder for each layer, each with its own two actions.
    assert_eq!(folders(&harness), 3);
    for layer in ["title", "dot"] {
        let types: Vec<NodeType> = actions_of(&harness, layer)
            .into_iter()
            .map(|(_, ty, _)| ty)
            .filter(|ty| matches!(ty, NodeType::FadeIn | NodeType::SlideIn))
            .collect();
        assert_eq!(types, [NodeType::FadeIn, NodeType::SlideIn], "{layer}");
    }
    harness.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    harness.run();
    assert_eq!(folders(&harness), 1, "one undo takes the folders away");
}

#[test]
fn a_greyed_paste_says_why_in_the_bar_menu_and_the_animate_tab() {
    let mut harness = demo();
    let grow = NodeId::from("dotin");
    click_bar(&mut harness, &grow);
    right_click_bar(&mut harness, &grow);
    let at = bar_center(&harness, &grow);
    let entry = menu_entry(&harness, "Paste actions", at).rect().center();
    harness.hover_at(entry);
    harness.run_steps(60);
    assert!(harness.query_by_label("Copy some actions first.").is_some());
    harness.key_press(Key::Escape);
    harness.run();

    // The easing section's Paste button, which nothing has been copied for.
    click_bar(&mut harness, &grow);
    let paste = harness.get_by_label("Paste easing").rect().center();
    // The pointer comes from the side and rests there.
    harness.hover_at(paste - vec2(30.0, 0.0));
    harness.run_steps(5);
    harness.hover_at(paste);
    harness.run_steps(90);
    assert!(harness.query_by_label("Copy an easing first.").is_some());
}

#[test]
fn the_edit_page_of_the_actions_panel_scrolls_in_a_short_window() {
    let session = SessionHandle::open(DEMO).expect("the demo opens");
    let mut harness = harness_sized(session, vec2(960.0, 600.0));
    open_edit_menu(&mut harness);
    // The last row is below the window until the page is scrolled.
    let panel = harness
        .ctx
        .memory(|memory| memory.area_rect(egui::Id::unique("moshionly-actions-panel")))
        .expect("the panel is open");
    let last = |harness: &Harness<'_, Shell>| {
        harness
            .get_all_by_label("Detach instance")
            .map(|node| node.rect())
            .find(|rect| (panel.left()..panel.right()).contains(&rect.center().x))
            .expect("the page's last row")
    };
    assert!(last(&harness).bottom() > 600.0, "{:?}", last(&harness));
    let over = harness.get_by_label("Cut").rect().center();
    harness.hover_at(over);
    harness.event(egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: vec2(0.0, -800.0),
        phase: egui::TouchPhase::Move,
        modifiers: Modifiers::NONE,
        source: egui::MouseWheelSource::Wheel,
    });
    harness.run_steps(10);
    assert!(last(&harness).bottom() <= 600.0, "{:?}", last(&harness));
}

#[test]
fn dragging_on_the_canvas_while_animating_makes_a_move() {
    let mut harness = demo();
    harness.key_press(Key::M);
    harness.run();
    // At two seconds everything is in. A drag on the dot takes the card,
    // the outermost group under the pointer, which sits at (240, 340).
    harness.state_mut().editor_mut().set_playhead(2000.0);
    harness.run();
    let from = screen(&harness, pos2(766.0, 666.0));
    let to = screen(&harness, pos2(866.0, 666.0));
    drag(&mut harness, from, to);
    let moves: Vec<_> = actions_of(&harness, "card")
        .into_iter()
        .filter(|(_, ty, _)| *ty == NodeType::Move)
        .collect();
    assert_eq!(moves.len(), 1, "a move was made");
    let (id, _, (start, end)) = moves[0].clone();
    assert_eq!(start, 2000.0, "from the playhead");
    assert_eq!(harness.state().editor().playhead(), end, "shown at its end");
    let node = harness
        .state()
        .editor()
        .document()
        .get(&id)
        .unwrap()
        .clone();
    let NodeData::Move(movement) = node.data else {
        panic!("not a move");
    };
    let to = movement.to.unwrap();
    assert!((to.x - 100.0).abs() < 2.0 && to.y.abs() < 2.0, "{to:?}");
    // The card's design did not change.
    let card = harness
        .state()
        .editor()
        .document()
        .get(&NodeId::from("card"))
        .unwrap()
        .clone();
    assert_eq!(card.layer().unwrap().x, 240.0);
    assert_eq!(
        harness.state().editor().undo_label().as_deref(),
        Some("Undo Add move")
    );
}

#[test]
fn a_drag_inside_a_scene_selects_its_layers_while_animating() {
    let mut harness = demo();
    harness.key_press(Key::M);
    harness.run();
    harness.state_mut().editor_mut().set_playhead(2000.0);
    harness.run();
    let scene_at = |harness: &Harness<'_, Shell>| {
        let document = harness.state().editor().document().clone();
        let layer = document
            .get(&NodeId::from("scene"))
            .unwrap()
            .layer()
            .unwrap()
            .clone();
        (layer.x, layer.y)
    };
    // From the empty corner of the scene into the card: a marquee, as in
    // the Design tab.
    let from = screen(&harness, pos2(40.0, 40.0));
    let to = screen(&harness, pos2(400.0, 550.0));
    drag(&mut harness, from, to);
    let selected: Vec<String> = harness
        .state()
        .editor()
        .selection
        .ids()
        .iter()
        .map(ToString::to_string)
        .collect();
    assert_eq!(selected, ["card"]);
    assert_eq!(scene_at(&harness), (0.0, 0.0), "the scene stayed");
    assert_eq!(harness.state().editor().undo_label(), None);

    // Once the scene is selected, by a click on its name, the same drag
    // moves it, on whole pixels.
    let canvas = harness.state().canvas_rect().unwrap();
    let rect = harness
        .state()
        .editor()
        .artboard_rect(&NodeId::from("scene"))
        .unwrap();
    let on_screen = harness.state().camera().rect_to_screen(canvas, rect);
    click(
        &mut harness,
        pos2(on_screen.left() + 24.0, on_screen.top() - 12.0),
    );
    let to = screen(&harness, pos2(90.0, 70.0));
    drag(&mut harness, from, to);
    let moved = scene_at(&harness);
    assert!(moved.0 > 20.0 && moved.1 > 10.0, "it moved: {moved:?}");
    assert!(
        moved.0.fract() == 0.0 && moved.1.fract() == 0.0,
        "{moved:?}"
    );
    assert_eq!(
        harness.state().editor().undo_label().as_deref(),
        Some("Undo Move")
    );
}

#[test]
fn the_points_of_a_custom_curve_are_dragged_in_the_drawing() {
    let mut harness = demo();
    let count = NodeId::from("count");
    let start = moshionly_core::Easing::Bezier {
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
            &[moshionly_core::Edit::set(
                "count",
                "easing",
                serde_json::to_value(start).unwrap(),
            )],
        )
        .unwrap();
    {
        let shell = harness.state_mut();
        shell.editor_mut().selection.select(NodeId::from("raised"));
        shell.editor_mut().set_actions([count.clone()]);
        shell.inspector_mut().tab = InspectorTab::Animate;
    }
    harness.run();
    let points = |harness: &Harness<'_, Shell>| {
        harness
            .state()
            .editor()
            .document()
            .get(&NodeId::from("count"))
            .and_then(|node| node.data.easing().copied())
            .and_then(|easing| easing.control_points())
            .unwrap()
    };
    let field = |harness: &Harness<'_, Shell>| {
        harness
            .get_all_by_label("X")
            .next()
            .unwrap()
            .accesskit_node()
            .numeric_value()
    };

    // The first point, a little right and up, in steps; the field follows
    // as it goes.
    let handle = harness.get_by_label("Curve point 1").rect().center();
    harness.hover_at(handle);
    harness.drag_at(handle);
    harness.step();
    for step in 1..=4 {
        harness.hover_at(handle + vec2(10.0, -4.0) * step as f32);
        harness.step();
    }
    let moving = points(&harness);
    assert!(moving[0] > 0.3 && moving[1] > 0.1, "{moving:?}");
    harness.step();
    assert_eq!(field(&harness), Some(moving[0]), "the field shows it");
    harness.drop_at(handle + vec2(40.0, -16.0));
    harness.run();
    let [x1, y1, x2, y2] = points(&harness);
    assert!(x1 > 0.3 && y1 > 0.1, "{x1} {y1}");
    assert_eq!((x2, y2), (0.25, 1.0), "the other point stayed");
    assert_eq!(x1, (x1 * 100.0).round() / 100.0, "in hundredths");
    // The whole drag is one step.
    assert_eq!(
        harness.state().editor().undo_label().as_deref(),
        Some("Undo Change easing")
    );
    harness.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    harness.run();
    assert_eq!(points(&harness), [0.25, 0.1, 0.25, 1.0]);

    // Far off to the left, the second point stops at the start.
    let handle = harness.get_by_label("Curve point 2").rect().center();
    drag(&mut harness, handle, handle - vec2(800.0, 0.0));
    assert_eq!(points(&harness)[2], 0.0);

    // A click on a point, without a move, changes nothing, even where the
    // point is not on hundredths.
    let odd = moshionly_core::Easing::Bezier {
        x1: 0.333,
        y1: 0.1,
        x2: 0.25,
        y2: 1.0,
    };
    harness
        .state_mut()
        .editor_mut()
        .apply(
            "Odd curve",
            &[moshionly_core::Edit::set(
                "count",
                "easing",
                serde_json::to_value(odd).unwrap(),
            )],
        )
        .unwrap();
    harness.run();
    let handle = harness.get_by_label("Curve point 1").rect().center();
    harness.hover_at(handle);
    harness.drag_at(handle);
    harness.step();
    harness.drop_at(handle);
    harness.run();
    assert_eq!(points(&harness), [0.333, 0.1, 0.25, 1.0]);
    assert_eq!(
        harness.state().editor().undo_label().as_deref(),
        Some("Undo Odd curve"),
        "no undo step for a click"
    );
}

/// Where the animation made from scratch is saved, for rendering frames of
/// it afterwards.
fn scratch_file() -> std::path::PathBuf {
    let dir = std::env::var_os("MOSHIONLY_SNAPSHOT_DIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("snapshots"));
    std::fs::create_dir_all(&dir).unwrap();
    dir.join("from-scratch.moshi")
}

/// Dialogs that save to one file.
struct SaveTo(std::path::PathBuf);

impl moshionly_app::dialogs::Dialogs for SaveTo {
    fn open_project(&self) -> Option<std::path::PathBuf> {
        None
    }

    fn save_project(&self, _suggested_name: &str) -> Option<std::path::PathBuf> {
        Some(self.0.clone())
    }

    fn import_images(&self) -> Option<Vec<std::path::PathBuf>> {
        None
    }
}

/// Types a colour into the first colour field of the Design tab: the fill.
fn set_fill(harness: &mut Harness<'_, Shell>, hex: &str) {
    let field = || {
        harness
            .get_all_by_label("Hex colour")
            .next()
            .expect("a fill")
    };
    field().click_accesskit();
    harness.run();
    harness
        .get_all_by_label("Hex colour")
        .next()
        .expect("a fill")
        .type_text(hex);
    harness.run();
    harness.key_press(Key::Enter);
    harness.run();
}

/// Switches the inspector to `tab` with the M key.
fn switch_to(harness: &mut Harness<'_, Shell>, tab: InspectorTab) {
    if harness.state().inspector_tab() != tab {
        harness.key_press(Key::M);
        harness.run();
    }
    assert_eq!(harness.state().inspector_tab(), tab);
}

/// The one selected layer.
fn selected(harness: &Harness<'_, Shell>) -> NodeId {
    harness
        .state()
        .editor()
        .selection
        .single()
        .cloned()
        .expect("one layer selected")
}

#[test]
fn a_short_animation_is_made_from_scratch_and_saved() {
    let mut harness = harness_on(untitled_session());
    let file = scratch_file();
    harness
        .state_mut()
        .set_dialogs(Box::new(SaveTo(file.clone())));

    // A card: a large dark rectangle with round corners, which slides in.
    harness.key_press(Key::R);
    harness.run();
    let (from, to) = (
        screen(&harness, pos2(140.0, 300.0)),
        screen(&harness, pos2(940.0, 780.0)),
    );
    drag(&mut harness, from, to);
    let card = selected(&harness);
    type_into(&mut harness, "Corner radius", "40");
    set_fill(&mut harness, "1E1E2E");
    switch_to(&mut harness, InspectorTab::Animate);
    add_action(&mut harness, "Slide in");

    // A title in large white letters, which come in one by one.
    harness.key_press(Key::T);
    harness.run();
    let at = screen(&harness, pos2(220.0, 380.0));
    click(&mut harness, at);
    harness.event(egui::Event::Text("Hello, motion".to_owned()));
    harness.run();
    harness.key_press(Key::Escape);
    harness.run();
    let title = selected(&harness);
    switch_to(&mut harness, InspectorTab::Design);
    type_into(&mut harness, "Font size", "96");
    set_fill(&mut harness, "FFFFFF");
    switch_to(&mut harness, InspectorTab::Animate);
    add_action(&mut harness, "Text in");
    type_into(&mut harness, "Start", "0.4");

    // A blue button, which grows in last.
    harness.key_press(Key::R);
    harness.run();
    let (from, to) = (
        screen(&harness, pos2(220.0, 620.0)),
        screen(&harness, pos2(520.0, 700.0)),
    );
    drag(&mut harness, from, to);
    let button = selected(&harness);
    switch_to(&mut harness, InspectorTab::Design);
    type_into(&mut harness, "Corner radius", "40");
    set_fill(&mut harness, "0D99FF");
    switch_to(&mut harness, InspectorTab::Animate);
    add_action(&mut harness, "Grow in");
    type_into(&mut harness, "Start", "1.2");

    harness.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::S);
    harness.run();
    assert!(!harness.state().editor().has_unsaved_changes());

    let saved = moshionly_core::io::load(&file).expect("the file reads back");
    let kind = |layer: &NodeId| -> Vec<(NodeType, f64)> {
        saved
            .animations_targeting(layer)
            .into_iter()
            .map(|node| (node.node_type(), node.data.span().unwrap().0))
            .collect()
    };
    assert_eq!(kind(&card), [(NodeType::SlideIn, 0.0)]);
    assert_eq!(kind(&title), [(NodeType::TextIn, 400.0)]);
    assert_eq!(kind(&button), [(NodeType::GrowIn, 1200.0)]);
    let NodeData::TextIn(text) = &saved.animations_targeting(&title)[0].data else {
        panic!("not a text animation");
    };
    assert_eq!(text.split, moshionly_core::model::TextSplit::Letters);
    let fill = |layer: &NodeId| saved.get(layer).and_then(|node| node.data.fill().cloned());
    assert_eq!(
        fill(&button),
        Some(moshionly_core::model::Paint::Solid(
            moshionly_core::Color::rgb(0x0D, 0x99, 0xFF)
        ))
    );
    println!("saved {}", file.display());
}

#[test]
fn action_times_take_seconds_and_milliseconds() {
    let mut harness = demo();
    harness
        .state_mut()
        .editor_mut()
        .selection
        .select(NodeId::from("accent"));
    harness.run();
    harness.key_press(Key::M);
    harness.run();
    add_action(&mut harness, "Fade in");
    let fade = actions_of(&harness, "accent")[0].0.clone();
    let span = |harness: &Harness<'_, Shell>| {
        actions_of(harness, "accent")
            .into_iter()
            .find(|(id, _, _)| *id == fade)
            .unwrap()
            .2
    };
    type_into(&mut harness, "Start", "250ms");
    assert_eq!(span(&harness), (250.0, 750.0), "the length is kept");
    type_into(&mut harness, "Length", "1.5s");
    assert_eq!(span(&harness), (250.0, 1750.0));
    type_into(&mut harness, "End", "2000ms");
    assert_eq!(span(&harness), (250.0, 2000.0));
    type_into(&mut harness, "Start", "0.5+0.2");
    assert_eq!(span(&harness), (700.0, 2450.0));
}

#[test]
fn delays_and_the_scene_length_take_seconds_and_milliseconds() {
    let mut harness = demo();
    let number = |harness: &Harness<'_, Shell>, id: &str, field: &str| {
        harness
            .state()
            .editor()
            .document()
            .get(&NodeId::from(id))
            .unwrap()
            .to_full_value()[field]
            .as_f64()
    };
    // The delay between letters of the title's action, shown in ms.
    select_action(&mut harness, &NodeId::from("titlein"));
    type_into(&mut harness, "Delay", "0.05s");
    assert_eq!(number(&harness, "titlein", "stagger"), Some(50.0));
    type_into(&mut harness, "Delay", "120ms");
    assert_eq!(number(&harness, "titlein", "stagger"), Some(120.0));

    // The delay between actions added to several layers at once.
    harness
        .state_mut()
        .editor_mut()
        .selection
        .set([NodeId::from("accent"), NodeId::from("dot")]);
    harness.state_mut().editor_mut().set_actions([]);
    harness.run();
    type_into(&mut harness, "Stagger", "0.25s");
    assert_eq!(harness.state_mut().inspector_mut().stagger(), 250.0);

    // The scene's length, in seconds in the Design tab.
    harness.state_mut().editor_mut().set_actions([]);
    harness
        .state_mut()
        .editor_mut()
        .selection
        .select(NodeId::from("scene"));
    harness.run();
    switch_to(&mut harness, InspectorTab::Design);
    type_into(&mut harness, "Duration", "1500ms");
    assert_eq!(number(&harness, "scene", "duration"), Some(1500.0));
    type_into(&mut harness, "Duration", "2.5s");
    assert_eq!(number(&harness, "scene", "duration"), Some(2500.0));
}

/// The timing of `action` in the document.
fn timing_of(harness: &Harness<'_, Shell>, action: &NodeId) -> moshionly_core::model::Timing {
    let document = harness.state().editor().document();
    document
        .get(action)
        .and_then(|node| node.data.timing())
        .cloned()
        .expect("an action with a length")
}

#[test]
fn an_action_is_set_to_repeat_in_the_animate_tab() {
    use moshionly_core::model::Repeat;
    let mut harness = demo();
    // A counter has no settings of its own, so every On and Off is the
    // back and forth switch's.
    let counter = NodeId::from("count");
    select_action(&mut harness, &counter);
    let undo = |harness: &Harness<'_, Shell>| harness.state().editor().undo_label();
    // The Repeat dropdown names what it shows; choosing opens its menu.
    let choose = |harness: &mut Harness<'_, Shell>, now: &str, option: &str| {
        harness.get_by_label(&format!("Repeat: {now}")).click();
        harness.run();
        // The menu is on top of the panel, so its item is the last one.
        harness
            .get_all_by_label(option)
            .last()
            .unwrap_or_else(|| panic!("no {option}"))
            .click();
        harness.run();
    };
    let click_first = |harness: &mut Harness<'_, Shell>, label: &str| {
        harness
            .get_all_by_label(label)
            .next()
            .unwrap_or_else(|| panic!("no {label}"))
            .click();
        harness.run();
    };

    // It plays once, so there is nothing more to set.
    assert_eq!(timing_of(&harness, &counter).repeat, Repeat::Times(1));
    assert!(harness.query_by_label("Repeat: Off").is_some());
    assert!(harness.query_by_label("Plays").is_none());
    assert!(
        harness.query_by_label("On").is_none(),
        "no back and forth yet"
    );
    assert!(harness.query_by_label("Pause between plays").is_none());

    // "Times" starts at two plays and shows how many.
    choose(&mut harness, "Off", "Times");
    assert_eq!(timing_of(&harness, &counter).repeat, Repeat::Times(2));
    assert_eq!(undo(&harness).as_deref(), Some("Undo Change repeat"));
    assert!(harness.query_by_label("On").is_some());
    type_into(&mut harness, "Plays", "5");
    assert_eq!(timing_of(&harness, &counter).repeat, Repeat::Times(5));

    // Back and forth, and a pause of a quarter of a second.
    click_first(&mut harness, "On");
    assert!(timing_of(&harness, &counter).alternate);
    assert_eq!(
        undo(&harness).as_deref(),
        Some("Undo Change back and forth")
    );
    type_into(&mut harness, "Pause between plays", "0.25");
    assert_eq!(timing_of(&harness, &counter).repeat_gap, 250.0);

    // Forever drops the count, and Off plays once again; the rest is kept.
    choose(&mut harness, "Times", "Forever");
    assert_eq!(timing_of(&harness, &counter).repeat, Repeat::Forever);
    assert!(harness.query_by_label("Plays").is_none());
    assert!(harness.query_by_label("Pause between plays").is_some());
    choose(&mut harness, "Forever", "Off");
    let timing = timing_of(&harness, &counter);
    assert_eq!(timing.repeat, Repeat::Times(1));
    assert!(timing.alternate && timing.repeat_gap == 250.0);
    assert!(harness.query_by_label("Pause between plays").is_none());

    // Undo goes back through the changes one by one.
    harness.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    harness.run();
    assert_eq!(timing_of(&harness, &counter).repeat, Repeat::Forever);
    harness.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    harness.run();
    assert_eq!(timing_of(&harness, &counter).repeat, Repeat::Times(5));
    assert_eq!(timing_of(&harness, &counter).repeat_gap, 250.0);
}

#[test]
fn an_action_without_length_says_it_needs_one_to_repeat() {
    let mut harness = demo();
    let counter = NodeId::from("count");
    select_action(&mut harness, &counter);
    let hint = "Give the action a length to repeat it.";
    assert!(harness.query_by_label("Repeat: Off").is_some());
    assert!(harness.query_by_label(hint).is_none());

    // Without a length there is nothing to play again: no Repeat rows, and a
    // line that says what to do.
    let set_end = |harness: &mut Harness<'_, Shell>, end: f64| {
        harness
            .state_mut()
            .editor_mut()
            .apply(
                "Length",
                &[moshionly_core::Edit::set(
                    counter.clone(),
                    "end",
                    serde_json::json!(end),
                )],
            )
            .expect("the edit applies");
        harness.run();
    };
    set_end(&mut harness, 900.0);
    assert!(harness.query_by_label("Repeat: Off").is_none());
    assert!(harness.query_by_label(hint).is_some());

    // With a length again, the row is back.
    set_end(&mut harness, 1900.0);
    assert!(harness.query_by_label("Repeat: Off").is_some());
    assert!(harness.query_by_label(hint).is_none());
}

#[test]
fn a_repeating_action_shows_its_plays_on_the_timeline() {
    let mut harness = demo();
    let (dot, fade) = (NodeId::from("dotin"), NodeId::from("cardfade"));
    // Three plays of the half-second grow with a pause of a quarter of a
    // second between them, back and forth.
    harness
        .state_mut()
        .editor_mut()
        .apply(
            "Repeat",
            &[
                moshionly_core::Edit::set(dot.clone(), "repeat", serde_json::json!(3)),
                moshionly_core::Edit::set(dot.clone(), "alternate", serde_json::json!(true)),
                moshionly_core::Edit::set(dot.clone(), "repeat_gap", serde_json::json!(250)),
            ],
        )
        .expect("the edits apply");
    harness.run();
    let artboard = harness.state().editor().artboard().unwrap().clone();
    let groups = timeline_groups(
        harness.state().editor().document(),
        &artboard,
        &Default::default(),
    );
    let bar = groups
        .iter()
        .flat_map(|group| &group.bars)
        .find(|bar| bar.key == dot.as_str())
        .expect("the action has a bar");
    // The bar is the first play; the others follow it.
    assert_eq!((bar.start, bar.end), (1400.0, 2000.0));
    let replays = bar.replays(10_000.0);
    assert_eq!(
        replays
            .iter()
            .map(|replay| (replay.start, replay.end, replay.backwards))
            .collect::<Vec<_>>(),
        [(2250.0, 2850.0, true), (3100.0, 3700.0, false)]
    );
    // An action that plays once has none.
    let bar = groups
        .iter()
        .flat_map(|group| &group.bars)
        .find(|bar| bar.key == fade.as_str())
        .unwrap();
    assert!(bar.repeats.is_none());

    // Clicking a later play selects the action, as clicking its bar does.
    harness.state_mut().editor_mut().set_actions([fade.clone()]);
    harness.run();
    assert_eq!(harness.state().editor().actions(), [fade]);
    let shown = rows(&groups);
    let row = shown
        .iter()
        .position(|row| {
            matches!(*row, moshionly_app::timeline::Row::Bar(g, b) if groups[g].bars[b].key == dot.as_str())
        })
        .expect("a row for the action");
    let layout = harness.state().timeline_layout().unwrap();
    let at = layout.bar_rect(row, 3100.0, 3700.0).center();
    click(&mut harness, at);
    assert_eq!(
        harness.state().editor().actions(),
        std::slice::from_ref(&dot)
    );

    // Dragging the end of the first play changes how long each play lasts.
    let layout = harness.state().timeline_layout().unwrap();
    let end = layout.bar_rect(row, 1400.0, 2000.0).right() - 2.0;
    let from = pos2(end, layout.bar_rect(row, 1400.0, 2000.0).center().y);
    drag(
        &mut harness,
        from,
        from + vec2(layout.scale.points_per_ms * 200.0, 0.0),
    );
    let timing = timing_of(&harness, &dot);
    let (start, end) = (timing.start, timing.end);
    assert_eq!(start, 1400.0);
    assert!(end > 2100.0, "every play got longer: {end}");
}
