//! The right panel's three tabs (Design, Animate and Vibe, the chat) and
//! the timeline that runs the whole width, driven the way a person would,
//! without a window.
//!
//! The chat's AI is a scripted stand-in and its keys live in memory, so
//! nothing reaches a real AI.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use egui::{Key, Modifiers, Pos2, pos2, vec2};
use egui_kittest::{Harness, kittest::Queryable as _};
use moshionly_agent::SessionHandle;
use moshionly_app::{
    chat::{
        Chat,
        testing::{ScriptedProvider, ScriptedSource, Step, statuses},
    },
    commands::CommandId,
    editor::timeline::timeline_groups,
    settings::{STORAGE_KEY, Settings},
    shell::{InspectorTab, LayoutStyle, PanelSizes, SIDE_PANEL_MIN_HEIGHT, Shell, ShellLayout},
    theme,
    timeline::rows,
};
use moshionly_core::{NodeId, NodeType};
use moshionly_render::{AssetLoader, FontLibrary, Renderer};

/// The demo project that comes with the engine.
const DEMO: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../moshionly-core/examples/demo.moshi"
);

/// A chat whose only AI is a scripted stand-in that answers `script`.
fn chat(script: Vec<Step>) -> (Chat, ScriptedProvider) {
    let provider = ScriptedProvider::new("anthropic", script);
    let source = ScriptedSource::new(statuses(&["anthropic"])).with_provider(provider.clone());
    let registry = moshionly_ai::ProviderRegistry::new(
        moshionly_ai::AiSettings::default(),
        Arc::new(moshionly_ai::MemoryKeyStore::new()),
    );
    let mut chat = Chat::with_source(registry, Arc::new(source), None);
    chat.controller_mut().ensure_checked();
    assert!(
        chat.controller_mut().settle(Duration::from_secs(10)),
        "the stand-in AI was not checked"
    );
    (chat, provider)
}

/// The demo in a window of `size`, with a chat that answers `script`.
fn harness_in(
    settings: Settings,
    size: egui::Vec2,
    script: Vec<Step>,
) -> (Harness<'static, Shell>, ScriptedProvider) {
    let session = SessionHandle::open(DEMO).expect("the demo opens");
    let renderer = Renderer::new(FontLibrary::bundled(), AssetLoader::default());
    let mut shell = Shell::headless(settings, session, renderer);
    let (chat, provider) = chat(script);
    shell.set_chat(chat);
    let mut harness = Harness::builder()
        .with_size(size)
        // Frames a sixtieth of a second apart, so a pause makes tooltips.
        .with_step_dt(1.0 / 60.0)
        .with_context_setup(theme::install)
        .build_ui_state(
            |ui, shell: &mut Shell| {
                shell.show(ui);
            },
            shell,
        );
    harness.run();
    (harness, provider)
}

/// Settings with floating panels.
fn floating() -> Settings {
    Settings {
        layout: LayoutStyle::Floating,
        ..Settings::default()
    }
}

/// The demo in a 1440 by 900 window, floating panels, the chat saying
/// nothing.
fn harness() -> Harness<'static, Shell> {
    harness_in(floating(), vec2(1440.0, 900.0), Vec::new()).0
}

/// The same with docked panels.
fn docked() -> Harness<'static, Shell> {
    let settings = Settings {
        layout: LayoutStyle::Docked,
        ..Settings::default()
    };
    harness_in(settings, vec2(1440.0, 900.0), Vec::new()).0
}

fn layout_of(harness: &Harness<'_, Shell>) -> ShellLayout {
    let theme = theme::Theme::of_ctx(&harness.ctx);
    let shell = harness.state();
    ShellLayout::arrange(
        harness.ctx.content_rect(),
        &shell.settings().panels,
        &theme.size,
        shell.settings().layout,
    )
}

/// Whether the chat is what the right panel shows: its message box is.
fn chat_shown(harness: &Harness<'_, Shell>) -> bool {
    harness.query_by_label("Message").is_some()
}

/// Whether the inspector is what the right panel shows, with a layer
/// selected: its Width field is.
fn inspector_shown(harness: &Harness<'_, Shell>) -> bool {
    harness.query_by_label("Width").is_some()
}

fn select(harness: &mut Harness<'_, Shell>, id: &str) {
    harness
        .state_mut()
        .editor_mut()
        .selection
        .select(NodeId::from(id));
    harness.run();
}

fn cmd_j(harness: &mut Harness<'_, Shell>) {
    harness.key_press_modifiers(Modifiers::COMMAND, Key::J);
    harness.run();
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

/// The middle of the timeline bar of `action` on screen.
fn bar_center(harness: &Harness<'_, Shell>, action: &str) -> Pos2 {
    let shell = harness.state();
    let document = shell.editor().document();
    let artboard = shell.editor().artboard().unwrap().clone();
    let groups = timeline_groups(document, &artboard, &Default::default());
    let shown = rows(&groups);
    let (row, bar) = shown
        .iter()
        .enumerate()
        .find_map(|(index, row)| match *row {
            moshionly_app::timeline::Row::Bar(g, b) if groups[g].bars[b].key == action => {
                Some((index, &groups[g].bars[b]))
            }
            _ => None,
        })
        .expect("the action has a bar");
    let layout = shell.timeline_layout().expect("the timeline was drawn");
    layout.bar_rect(row, bar.start, bar.end).center()
}

#[test]
fn the_three_tabs_show_their_names_whichever_is_showing() {
    for mut harness in [harness(), docked()] {
        for step in ["Design", "Animate", "Vibe"] {
            harness.get_by_label(step).click();
            harness.run();
            for name in ["Design", "Animate", "Vibe"] {
                assert!(
                    harness.query_by_label(name).is_some(),
                    "{name} while {step} shows"
                );
            }
        }
    }
}

#[test]
fn clicking_vibe_shows_the_chat_and_clicking_design_shows_the_inspector() {
    for mut harness in [harness(), docked()] {
        select(&mut harness, "accent");
        assert!(inspector_shown(&harness) && !chat_shown(&harness));
        harness.get_by_label("Vibe").click();
        harness.run();
        assert!(harness.state().is_vibe_showing());
        assert!(chat_shown(&harness) && !inspector_shown(&harness));

        harness.get_by_label("Design").click();
        harness.run();
        assert!(!harness.state().is_vibe_showing());
        assert!(inspector_shown(&harness) && !chat_shown(&harness));
        assert_eq!(harness.state().inspector_tab(), InspectorTab::Design);

        // Animate from Vibe shows the inspector on its Animate tab.
        harness.get_by_label("Vibe").click();
        harness.run();
        harness.get_by_label("Animate").click();
        harness.run();
        assert!(!harness.state().is_vibe_showing() && !chat_shown(&harness));
        assert_eq!(harness.state().inspector_tab(), InspectorTab::Animate);
    }
}

#[test]
fn the_chat_that_is_not_set_up_says_so_under_vibe() {
    let session = SessionHandle::open(DEMO).expect("the demo opens");
    let renderer = Renderer::new(FontLibrary::bundled(), AssetLoader::default());
    let shell = Shell::headless(Settings::default(), session, renderer);
    let mut harness = Harness::builder()
        .with_size(vec2(1440.0, 900.0))
        .with_context_setup(theme::install)
        .build_ui_state(
            |ui, shell: &mut Shell| {
                shell.show(ui);
            },
            shell,
        );
    harness.run();
    harness.get_by_label("Vibe").click();
    harness.run();
    assert!(harness.state().is_vibe_showing());
    assert!(!chat_shown(&harness), "there is no message box");
    // The tabs stay, and the close button goes back.
    assert!(harness.query_by_label("Design").is_some());
    harness.get_by_label("Close Vibe").click();
    harness.run();
    assert!(!harness.state().is_vibe_showing());
}

/// The demo in a window with a chat none of whose AIs is ready, as on a
/// computer that never had one set up: Claude Code and Cursor Agent are
/// installed but not signed in. The check for AIs has not run yet.
fn harness_with_no_ai_ready() -> Harness<'static, Shell> {
    let mut checked = statuses(&[]);
    for status in &mut checked {
        if matches!(status.info.id.as_str(), "claude-code" | "cursor-agent") {
            status.readiness = moshionly_ai::Readiness::not_ready(
                moshionly_ai::ReadyState::NotSignedIn,
                "Installed but not signed in.",
            );
        }
    }
    let registry = moshionly_ai::ProviderRegistry::new(
        moshionly_ai::AiSettings::default(),
        Arc::new(moshionly_ai::MemoryKeyStore::new()),
    );
    let chat = Chat::with_source(registry, Arc::new(ScriptedSource::new(checked)), None);
    let session = SessionHandle::open(DEMO).expect("the demo opens");
    let renderer = Renderer::new(FontLibrary::bundled(), AssetLoader::default());
    let mut shell = Shell::headless(floating(), session, renderer);
    shell.set_chat(chat);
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
    harness.run_steps(3);
    harness
}

/// Frames until the chat has looked for its AIs, and a few more.
fn wait_for_the_check(harness: &mut Harness<'_, Shell>) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while harness
        .state()
        .chat()
        .is_some_and(|chat| chat.controller().statuses().is_none())
    {
        harness.run_steps(1);
        assert!(Instant::now() < deadline, "the AIs were not checked");
        std::thread::sleep(Duration::from_millis(2));
    }
    harness.run_steps(10);
}

#[test]
fn opening_vibe_with_no_ai_set_up_leaves_the_ai_settings_closed() {
    // Command J and a click on the Vibe tab both open Vibe.
    for how in ["command j", "the tab"] {
        let mut harness = harness_with_no_ai_ready();
        match how {
            "command j" => cmd_j(&mut harness),
            _ => {
                harness.get_by_label("Vibe").click();
                harness.run_steps(2);
            }
        }
        assert!(harness.state().is_vibe_showing(), "{how}");
        wait_for_the_check(&mut harness);
        assert!(
            harness.query_by_label("Connect an AI to start").is_some(),
            "{how}: the panel says an AI is needed"
        );
        let chat = harness.state().chat().expect("the window has a chat");
        assert!(
            !chat.is_settings_open(),
            "{how}: the AI settings stayed closed"
        );
        assert!(
            harness.query_by_label("Done").is_none(),
            "{how}: no settings window over the canvas"
        );
        // Going away and coming back changes nothing.
        cmd_j(&mut harness);
        cmd_j(&mut harness);
        harness.run_steps(5);
        assert!(!harness.state().chat().unwrap().is_settings_open(), "{how}");
    }
}

#[test]
fn command_j_shows_vibe_and_goes_back_to_the_last_tab() {
    for start in [InspectorTab::Animate, InspectorTab::Design] {
        let mut harness = harness();
        select(&mut harness, "accent");
        harness.state_mut().inspector_mut().tab = start;
        harness.run();
        cmd_j(&mut harness);
        assert!(harness.state().is_vibe_showing() && chat_shown(&harness));
        // The editing mode did not move.
        assert_eq!(harness.state().inspector_tab(), start);
        cmd_j(&mut harness);
        assert!(!harness.state().is_vibe_showing() && !chat_shown(&harness));
        assert_eq!(harness.state().inspector_tab(), start);
    }
}

/// Whether the layer `id` is locked.
fn locked(harness: &Harness<'_, Shell>, id: &str) -> bool {
    let document = harness.state().editor().document().clone();
    document
        .get(&NodeId::from(id))
        .unwrap()
        .layer()
        .unwrap()
        .locked
}

#[test]
fn shift_command_l_locks_the_layer_while_the_chat_shows_and_plain_command_l_goes_to_the_chat() {
    let mut harness = harness();
    select(&mut harness, "accent");
    cmd_j(&mut harness);
    assert!(chat_shown(&harness));
    assert!(!harness.get_by_label("Message").is_focused());

    // Lock layer is ⇧⌘L: it locks, and the box does not take the keyboard.
    harness.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::L);
    harness.run_steps(2);
    assert!(locked(&harness, "accent"));
    assert!(!harness.get_by_label("Message").is_focused());

    // ⌘L alone is still the chat's.
    harness.key_press_modifiers(Modifiers::COMMAND, Key::L);
    harness.run_steps(2);
    assert!(harness.get_by_label("Message").is_focused());
}

/// Runs Ask AI from the Actions panel.
fn ask_ai(harness: &mut Harness<'_, Shell>) {
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::P);
    harness.run();
    harness.event(egui::Event::Text("ask ai".to_owned()));
    harness.run();
    harness.key_press(egui::Key::Enter);
    harness.run();
}

#[test]
fn ask_ai_is_not_on_the_tool_bar_and_still_shows_vibe() {
    for mut harness in [harness(), docked()] {
        assert!(harness.query_by_label("Ask AI").is_none());
        ask_ai(&mut harness);
        assert!(harness.state().is_vibe_showing() && chat_shown(&harness));
        // Again: it is showing already.
        ask_ai(&mut harness);
        assert!(harness.state().is_vibe_showing());
    }
}

#[test]
fn the_chat_has_no_close_button_the_tab_strip_leaves_it() {
    let mut harness = harness();
    harness.state_mut().inspector_mut().tab = InspectorTab::Animate;
    cmd_j(&mut harness);
    assert!(
        harness.query_by_label("Close chat").is_none(),
        "the tab strip shows and hides the chat"
    );
    // Command J goes back to the last Design or Animate tab.
    cmd_j(&mut harness);
    assert!(!harness.state().is_vibe_showing());
    assert_eq!(harness.state().inspector_tab(), InspectorTab::Animate);
}

#[test]
fn the_mode_key_switches_design_and_animate_and_shows_the_inspector() {
    let mut harness = harness();
    cmd_j(&mut harness);
    assert_eq!(harness.state().inspector_tab(), InspectorTab::Design);
    harness.key_press(Key::M);
    harness.run();
    assert!(!harness.state().is_vibe_showing());
    assert_eq!(harness.state().inspector_tab(), InspectorTab::Animate);
    // From the inspector it still just switches.
    harness.key_press(Key::M);
    harness.run();
    assert_eq!(harness.state().inspector_tab(), InspectorTab::Design);
}

#[test]
fn while_vibe_shows_the_canvas_behaves_as_in_the_last_tab() {
    let mut harness = harness();
    harness.key_press(Key::M);
    harness.run();
    harness.state_mut().editor_mut().set_playhead(2000.0);
    cmd_j(&mut harness);
    assert!(harness.state().is_vibe_showing());
    // As in the Animate tab, a drag on the card makes a move rather than
    // moving the card.
    let from = screen(&harness, pos2(766.0, 666.0));
    let to = screen(&harness, pos2(866.0, 666.0));
    drag(&mut harness, from, to);
    let document = harness.state().editor().document().clone();
    let moves = document
        .animations_targeting(&NodeId::from("card"))
        .into_iter()
        .filter(|node| node.node_type() == NodeType::Move)
        .count();
    assert_eq!(moves, 1, "a move was made");
    assert_eq!(
        document
            .get(&NodeId::from("card"))
            .unwrap()
            .layer()
            .unwrap()
            .x,
        240.0
    );
    // Making it did not take the chat away.
    assert!(harness.state().is_vibe_showing() && chat_shown(&harness));
    assert_eq!(harness.state().inspector_tab(), InspectorTab::Animate);
}

#[test]
fn while_vibe_shows_after_design_the_canvas_still_moves_layers() {
    let mut harness = harness();
    cmd_j(&mut harness);
    let from = screen(&harness, pos2(766.0, 666.0));
    let to = screen(&harness, pos2(866.0, 666.0));
    drag(&mut harness, from, to);
    let document = harness.state().editor().document().clone();
    assert_eq!(
        document
            .animations_targeting(&NodeId::from("card"))
            .into_iter()
            .filter(|node| node.node_type() == NodeType::Move)
            .count(),
        0
    );
    let x = document
        .get(&NodeId::from("card"))
        .unwrap()
        .layer()
        .unwrap()
        .x;
    assert!((x - 340.0).abs() < 2.0, "the card moved by 100: {x}");
}

#[test]
fn activating_a_timeline_bar_while_vibe_shows_leaves_vibe_for_animate() {
    let mut harness = harness();
    cmd_j(&mut harness);
    assert!(harness.state().is_vibe_showing());
    assert_eq!(harness.state().inspector_tab(), InspectorTab::Design);
    let at = bar_center(&harness, "titlein");
    click(&mut harness, at);
    assert!(!harness.state().is_vibe_showing());
    assert_eq!(harness.state().inspector_tab(), InspectorTab::Animate);
    assert!(!chat_shown(&harness));
    assert_eq!(
        harness.state().editor().actions(),
        [NodeId::from("titlein")]
    );
}

#[test]
fn a_plain_change_of_selection_keeps_vibe() {
    let mut harness = harness();
    cmd_j(&mut harness);
    select(&mut harness, "accent");
    assert!(harness.state().is_vibe_showing() && chat_shown(&harness));
    // A click on a layer's name in the list is a change of selection too.
    let list = layout_of(&harness).left;
    let row = harness
        .get_all_by_label("Title")
        .map(|node| node.rect())
        .find(|rect| list.contains_rect(*rect))
        .expect("the layer's row");
    click(&mut harness, row.center());
    assert_eq!(
        harness.state().editor().selection.ids(),
        [NodeId::from("title")]
    );
    assert!(harness.state().is_vibe_showing() && chat_shown(&harness));
}

#[test]
fn opening_a_document_leaves_vibe_as_it_is() {
    let mut harness = harness();
    harness.state_mut().inspector_mut().tab = InspectorTab::Animate;
    cmd_j(&mut harness);
    harness.state_mut().open_path(std::path::Path::new(DEMO));
    harness.run();
    // The editing mode starts from Design again; the panel stays on Vibe.
    assert_eq!(harness.state().inspector_tab(), InspectorTab::Design);
    assert!(harness.state().is_vibe_showing() && chat_shown(&harness));
}

/// A point on the edge between the canvas and the right panel, where its
/// splitter is.
fn right_splitter(harness: &Harness<'_, Shell>) -> Pos2 {
    let right = layout_of(harness).right;
    pos2(right.left() - 2.0, right.center().y)
}

/// Runs one frame and says whether it asked for the settings to be saved.
fn step_and_count_save(harness: &mut Harness<'_, Shell>) -> usize {
    harness.step();
    usize::from(harness.state_mut().take_settings_changed())
}

/// The three tabs, with what the tooltip of each says when it shows its
/// name.
const TABS: [(&str, &str); 3] = [
    ("Design", "How layers look"),
    ("Animate", "How layers move"),
    ("Vibe", "Ask the AI for changes"),
];

/// Where the tab strip puts each tab, in the order of [`TABS`].
fn tab_cells(harness: &Harness<'_, Shell>) -> [egui::Rect; 3] {
    TABS.map(|(name, _)| harness.get_by_label(name).rect())
}

/// Whether tab `index` of [`TABS`] shows its name beside its icon. Resting
/// the pointer on a tab says what it is for when it does; as an icon alone,
/// the tooltip is its name, so two things answer to it.
fn tab_shows_its_name(harness: &mut Harness<'_, Shell>, index: usize) -> bool {
    let (name, description) = TABS[index];
    // Away first, so that no tooltip of another tab is in the way.
    harness.hover_at(pos2(5.0, 500.0));
    harness.run_steps(3);
    let at = harness.get_by_label(name).rect().center();
    harness.hover_at(at);
    for _ in 0..60 {
        harness.step();
    }
    let described = harness.query_by_label(description).is_some();
    let named_twice = harness.query_all_by_label(name).count() == 2;
    assert_ne!(described, named_twice, "{name}: its name or an icon alone");
    harness.hover_at(pos2(5.0, 500.0));
    harness.run_steps(3);
    described
}

/// Shows tab `index` of [`TABS`] by clicking it.
fn show_tab(harness: &mut Harness<'_, Shell>, index: usize) {
    harness.hover_at(pos2(5.0, 500.0));
    harness.run_steps(3);
    harness.get_by_label(TABS[index].0).click();
    harness.run();
}

#[test]
fn at_the_default_width_every_tab_shows_its_name_whichever_is_showing() {
    for style in LayoutStyle::ALL {
        let settings = Settings {
            layout: style,
            ..Settings::default()
        };
        let (mut harness, _) = harness_in(settings, vec2(1440.0, 900.0), Vec::new());
        for showing in [0, 1, 2, 0] {
            show_tab(&mut harness, showing);
            for (index, (name, _)) in TABS.iter().enumerate() {
                assert!(
                    tab_shows_its_name(&mut harness, index),
                    "{style:?}: {} while {} shows",
                    name,
                    TABS[showing].0
                );
            }
        }
    }
}

#[test]
fn at_the_narrowest_only_the_tab_showing_keeps_its_name_and_it_follows_the_tab() {
    let least = theme::Theme::light().size.panel_min;
    for style in LayoutStyle::ALL {
        let settings = Settings {
            layout: style,
            panels: PanelSizes {
                right: least,
                ..PanelSizes::default()
            },
            ..Settings::default()
        };
        let (mut harness, _) = harness_in(settings, vec2(1440.0, 900.0), Vec::new());
        assert_eq!(layout_of(&harness).right.width(), least);
        for showing in [0, 1, 2, 0, 2, 1] {
            show_tab(&mut harness, showing);
            for (index, (name, _)) in TABS.iter().enumerate() {
                assert_eq!(
                    tab_shows_its_name(&mut harness, index),
                    index == showing,
                    "{style:?}: {} while {} shows",
                    name,
                    TABS[showing].0
                );
            }
            // Whatever shows, the strip is the same width: a name only
            // moves the cell edges inside it.
            let cells = tab_cells(&harness);
            let strip = cells[2].right() - cells[0].left();
            // (16 points of padding and the well's 2 either side.)
            assert!((strip - (least - 36.0)).abs() < 0.01, "{strip}");
        }
    }
}

#[test]
fn a_panel_squeezed_by_a_small_window_shows_icons_alone_and_cuts_no_name() {
    // 300 points wide docked: the layers panel and the right panel are
    // squeezed, and the right one has about 100 left, too little for even
    // the chosen name beside two icons.
    for showing in [0, 1, 2] {
        let (mut harness, _) = harness_in(Settings::default(), vec2(300.0, 600.0), Vec::new());
        let panel = layout_of(&harness).right;
        assert!(panel.width() < 130.0, "{panel:?}");
        show_tab(&mut harness, showing);
        for (index, (name, _)) in TABS.iter().enumerate() {
            assert!(
                !tab_shows_its_name(&mut harness, index),
                "{} while {} shows",
                name,
                TABS[showing].0
            );
        }
        // Choosing still works from the icons.
        let other = (showing + 1) % 3;
        show_tab(&mut harness, other);
        assert_eq!(harness.state().is_vibe_showing(), other == 2);
    }
}

#[test]
fn the_right_panel_is_where_it_was_whichever_tab_shows() {
    for style in LayoutStyle::ALL {
        let settings = Settings {
            layout: style,
            ..Settings::default()
        };
        let (mut harness, _) = harness_in(settings, vec2(1440.0, 900.0), Vec::new());
        let first = layout_of(&harness).right;
        let first_cells = tab_cells(&harness);
        assert_eq!(first.width(), PanelSizes::default().right, "{style:?}");
        for (name, _) in [TABS[1], TABS[2], TABS[0], TABS[2]] {
            harness.get_by_label(name).click();
            harness.run();
            // Away from the strip, so a tooltip is not in the way.
            harness.hover_at(pos2(5.0, 500.0));
            harness.run();
            assert_eq!(layout_of(&harness).right, first, "{style:?} {name}");
            assert_eq!(tab_cells(&harness), first_cells, "{style:?} {name}");
        }
    }
}

#[test]
fn the_tab_strip_has_the_width_the_default_is_measured_for() {
    // The measurement of the default width (in `shell::inspector`) takes the
    // strip to be the panel less 16 points of padding either side and the
    // well's 2 points round the cells. This is what is drawn, in both
    // layouts.
    for style in LayoutStyle::ALL {
        let settings = Settings {
            layout: style,
            ..Settings::default()
        };
        let (harness, _) = harness_in(settings, vec2(1440.0, 900.0), Vec::new());
        let panel = layout_of(&harness).right;
        let cells = tab_cells(&harness);
        let drawn = cells[2].right() - cells[0].left();
        let theme = theme::Theme::of_ctx(&harness.ctx);
        let assumed = panel.width() - 2.0 * theme.space.xl - 4.0;
        assert!(
            (drawn - assumed).abs() < 0.01,
            "{style:?}: {drawn}, {assumed}"
        );
        assert_eq!(cells[0].left() - panel.left(), theme.space.xl + 2.0);
    }
}

#[test]
fn resizing_the_right_panel_on_any_tab_sets_the_width_for_all() {
    for style in LayoutStyle::ALL {
        let settings = Settings {
            layout: style,
            ..Settings::default()
        };
        let (mut harness, _) = harness_in(settings, vec2(1440.0, 900.0), Vec::new());
        let defaults = PanelSizes::default();
        assert_eq!(layout_of(&harness).right.width(), defaults.right);

        // Wider in Design.
        let from = right_splitter(&harness);
        drag(&mut harness, from, from - vec2(60.0, 0.0));
        let designed = harness.state().settings().panels.right;
        assert!(designed > defaults.right + 40.0, "{style:?} {designed}");

        // Vibe has the same width, not a width of its own.
        cmd_j(&mut harness);
        assert_eq!(layout_of(&harness).right.width(), designed, "{style:?}");
        // Narrower in Vibe.
        let from = right_splitter(&harness);
        drag(&mut harness, from, from + vec2(50.0, 0.0));
        let chatted = harness.state().settings().panels.right;
        assert!(chatted < designed - 30.0, "{style:?} {chatted}");
        assert_eq!(layout_of(&harness).right.width(), chatted, "{style:?}");

        // Back in Design, and in Animate, it is what Vibe left.
        cmd_j(&mut harness);
        assert_eq!(layout_of(&harness).right.width(), chatted, "{style:?}");
        harness.get_by_label("Animate").click();
        harness.run();
        assert_eq!(layout_of(&harness).right.width(), chatted, "{style:?}");
    }
}

#[test]
fn a_vibe_resize_is_saved_once_when_it_ends() {
    let mut harness = harness();
    cmd_j(&mut harness);
    let _ = harness.state_mut().take_settings_changed();
    let from = right_splitter(&harness);
    let mut saves = 0;
    harness.hover_at(from);
    saves += step_and_count_save(&mut harness);
    harness.drag_at(from);
    saves += step_and_count_save(&mut harness);
    for frame in 1..=30 {
        harness.hover_at(from - vec2(frame as f32 * 2.0, 0.0));
        saves += step_and_count_save(&mut harness);
    }
    assert_eq!(saves, 0, "nothing is written while the edge moves");
    harness.drop_at(from - vec2(60.0, 0.0));
    saves += step_and_count_save(&mut harness);
    for _ in 0..5 {
        saves += step_and_count_save(&mut harness);
    }
    assert_eq!(
        saves, 1,
        "the new width is written once, when the drag ends"
    );
    assert!(harness.state().settings().panels.right > PanelSizes::default().right + 40.0);
}

#[test]
fn showing_and_hiding_vibe_is_saved_once_each() {
    let mut harness = harness();
    let _ = harness.state_mut().take_settings_changed();
    let mut saves = 0;
    harness.key_press_modifiers(Modifiers::COMMAND, Key::J);
    for _ in 0..4 {
        saves += step_and_count_save(&mut harness);
    }
    assert_eq!(saves, 1);
    assert!(harness.state().settings().panels.chat_open);
    harness.key_press_modifiers(Modifiers::COMMAND, Key::J);
    for _ in 0..4 {
        saves += step_and_count_save(&mut harness);
    }
    assert_eq!(saves, 2);
    assert!(!harness.state().settings().panels.chat_open);
}

#[derive(Default)]
struct MemoryStorage(HashMap<String, String>);

impl eframe::Storage for MemoryStorage {
    fn get_string(&self, key: &str) -> Option<String> {
        self.0.get(key).cloned()
    }

    fn set_string(&mut self, key: &str, value: String) {
        self.0.insert(key.to_owned(), value);
    }

    fn remove_string(&mut self, key: &str) {
        self.0.remove(key);
    }

    fn flush(&mut self) {}
}

#[test]
fn settings_saved_with_the_chat_open_open_on_vibe() {
    // As written when the chat had a panel of its own and a width of its own.
    use eframe::Storage as _;
    let mut storage = MemoryStorage::default();
    storage.set_string(
        STORAGE_KEY,
        "(panels: (left: 248.0, right: 264.0, chat: 340.0, timeline: 248.0, chat_open: true))"
            .to_owned(),
    );
    let (harness, _) = harness_in(
        Settings::load(Some(&storage)),
        vec2(1440.0, 900.0),
        Vec::new(),
    );
    assert!(harness.state().is_vibe_showing());
    assert!(chat_shown(&harness));
    assert_eq!(layout_of(&harness).right.width(), 340.0);
    // And without it, on the inspector.
    let (harness, _) = harness_in(Settings::default(), vec2(1440.0, 900.0), Vec::new());
    assert!(!harness.state().is_vibe_showing() && !chat_shown(&harness));
}

#[test]
fn the_top_bar_has_no_chat_or_agent_buttons_and_the_menu_still_connects() {
    let mut harness = harness();
    for gone in ["Show chat", "Hide chat"] {
        assert!(harness.query_by_label(gone).is_none(), "{gone}");
    }
    assert!(
        harness
            .query_by_label_contains("Connect an agent")
            .is_none(),
        "no agents button"
    );
    // The other buttons are where they were: Play is on the top bar and
    // on the timeline.
    assert_eq!(harness.query_all_by_label("Play").count(), 2);

    // The Actions panel lists it under Tools.
    harness.key_press_modifiers(Modifiers::COMMAND, Key::P);
    harness.run();
    let tools = harness.get_by_label("Tools").rect().center();
    harness.hover_at(tools);
    harness.run();
    let item = harness.get_by_label("Connect an agent…").rect().center();
    click(&mut harness, item);
    assert!(harness.state().is_connect_dialog_open());
}

#[test]
fn the_actions_panel_still_finds_connect_an_agent_and_the_vibe_command() {
    let mut harness = harness();
    harness.key_press_modifiers(Modifiers::COMMAND, Key::P);
    harness.run();
    harness
        .get_by_label("Search actions…")
        .type_text("connect an agent");
    harness.run();
    harness.key_press(Key::Enter);
    harness.run();
    assert!(harness.state().is_connect_dialog_open());

    // The chat command is named for Vibe now, and the old word still
    // finds it.
    assert_eq!(CommandId::ToggleChat.name(), "Show or hide Vibe chat");
    let registry = moshionly_app::commands::CommandRegistry::new();
    for word in ["chat", "vibe"] {
        assert!(
            registry.search(word).contains(&CommandId::ToggleChat),
            "searching for {word:?}"
        );
    }
}

#[test]
fn the_agents_light_is_still_worked_out_for_the_chat() {
    use moshionly_app::shell::AgentLight;
    let mut harness = harness();
    let (light, words) = harness.state().agent_status();
    assert_eq!(light, AgentLight::Off);
    assert_eq!(words, "Agents cannot connect: turned off");
    harness.state_mut().serve_agents(0);
    let (light, words) = harness.state().agent_status();
    assert_eq!(light, AgentLight::Running);
    assert_eq!(words, "Agents can connect");
}

#[test]
fn the_timeline_runs_the_whole_width_and_the_side_panels_stop_above_it() {
    let harness = harness();
    let layout = layout_of(&harness);
    // What was drawn is what the layout says.
    let drawn = harness.state().timeline_layout().unwrap().rect;
    assert_eq!(drawn, layout.timeline);
    assert_eq!(drawn.left(), 12.0);
    assert_eq!(drawn.right(), 1440.0 - 12.0);
    assert!(layout.left.bottom() + 12.0 <= drawn.top());
    assert!(layout.right.bottom() + 12.0 <= drawn.top());
    // The tool bar is in the clear part above the timeline, not under it.
    let pen = harness.get_by_label("Pen").rect();
    assert!(pen.bottom() <= layout.timeline.top(), "{pen:?}");
    assert!(
        layout.clear.contains_rect(pen),
        "{pen:?} in {:?}",
        layout.clear
    );
}

#[test]
fn a_short_window_keeps_the_floating_side_panels_usable() {
    let settings = Settings {
        panels: PanelSizes {
            timeline: 900.0,
            ..PanelSizes::default()
        },
        ..floating()
    };
    let (harness, _) = harness_in(settings, vec2(960.0, 600.0), Vec::new());
    let layout = layout_of(&harness);
    assert_eq!(layout.left.height(), SIDE_PANEL_MIN_HEIGHT);
    assert_eq!(layout.right.height(), SIDE_PANEL_MIN_HEIGHT);
    assert_eq!(
        harness.state().timeline_layout().unwrap().rect,
        layout.timeline
    );
    // The panels still draw: the layers panel's search box and the tabs.
    assert!(harness.query_by_label("Design").is_some());
}

#[test]
fn a_tiny_window_draws_in_both_layouts_with_either_tab() {
    for layout in LayoutStyle::ALL {
        for vibe in [false, true] {
            for size in [vec2(600.0, 400.0), vec2(200.0, 120.0), vec2(40.0, 30.0)] {
                let settings = Settings {
                    layout,
                    panels: PanelSizes {
                        chat_open: vibe,
                        ..PanelSizes::default()
                    },
                    ..Settings::default()
                };
                let (mut harness, _) = harness_in(settings, size, Vec::new());
                harness.run_steps(2);
                let what = format!("{layout:?}, vibe {vibe}, {size:?}");
                assert_eq!(harness.state().is_vibe_showing(), vibe, "{what}");
                let l = layout_of(&harness);
                for (name, rect) in [
                    ("top bar", l.top_bar),
                    ("layers", l.left),
                    ("canvas", l.canvas),
                    ("right", l.right),
                    ("timeline", l.timeline),
                    ("clear", l.clear),
                ] {
                    assert!(
                        rect.width() >= 0.0 && rect.height() >= 0.0,
                        "{name} is {rect:?} ({what})"
                    );
                }
                // What was drawn is what the layout says.
                if let Some(timeline) = harness.state().timeline_layout() {
                    assert_eq!(timeline.rect, l.timeline, "{what}");
                }
            }
        }
    }
}

#[test]
fn a_narrow_panel_shows_the_other_tabs_as_icons_and_the_tooltip_names_them() {
    // At the default width the names are shown, and the tooltip says what
    // the tab is for, with Vibe's key.
    let mut harness = harness();
    let vibe = harness.get_by_label("Vibe").rect().center();
    harness.hover_at(vibe);
    for _ in 0..60 {
        harness.step();
    }
    assert!(harness.query_by_label("Ask the AI for changes").is_some());
    let key = CommandId::ToggleChat.shortcut_label().unwrap();
    assert!(harness.query_by_label(&key).is_some(), "the shortcut {key}");

    // At the narrowest the tab that is not showing has its icon alone: the
    // tooltip is the name, so there are two things called Vibe, the tab and
    // its tooltip.
    harness.state_mut().panels_mut().right = theme::Theme::of_ctx(&harness.ctx).size.panel_min;
    harness.hover_at(pos2(5.0, 500.0));
    harness.run();
    let vibe = harness.get_by_label("Vibe").rect().center();
    harness.hover_at(vibe);
    for _ in 0..60 {
        harness.step();
    }
    assert_eq!(harness.query_all_by_label("Vibe").count(), 2);
    assert!(harness.query_by_label("Ask the AI for changes").is_none());
    assert!(harness.query_by_label(&key).is_some(), "the shortcut {key}");
}

#[test]
fn switching_tabs_leaves_no_stale_focus() {
    let mut harness = harness();
    select(&mut harness, "accent");
    // A field of the inspector has the keyboard.
    harness.get_by_label("Width").click();
    harness.run();
    assert!(harness.ctx.text_edit_focused());
    // ⌘J works while typing, and the field does not keep the keyboard
    // after it is gone.
    cmd_j(&mut harness);
    harness.run_steps(3);
    assert!(chat_shown(&harness));
    assert!(!harness.ctx.text_edit_focused(), "no field is typed into");

    // The message box has it now; the mode key types there.
    harness.get_by_label("Message").click();
    harness.run();
    assert!(harness.ctx.text_edit_focused());
    harness.get_by_label("Message").type_text("m");
    harness.run();
    assert_eq!(harness.state().inspector_tab(), InspectorTab::Design);
    assert_eq!(
        harness.get_by_label("Message").value().as_deref(),
        Some("m")
    );

    // ⌘J out of the message box: the box does not keep the keyboard, so
    // the mode key works at once.
    cmd_j(&mut harness);
    harness.run_steps(3);
    assert!(!chat_shown(&harness));
    assert!(!harness.ctx.text_edit_focused());
    harness.key_press(Key::M);
    harness.run();
    assert_eq!(harness.state().inspector_tab(), InspectorTab::Animate);
}

#[test]
fn switching_to_vibe_ends_an_open_field_edit_as_one_step() {
    let mut harness = harness();
    select(&mut harness, "accent");
    harness.get_by_label("Width").click();
    harness.run();
    // An arrow key steps the value and leaves the edit open: the field has
    // not been told the end of it.
    harness.key_press(Key::ArrowUp);
    harness.run();
    assert!(
        harness.state().editor().in_gesture(),
        "the arrow key leaves an undo step open"
    );
    cmd_j(&mut harness);
    harness.run_steps(2);
    assert!(harness.state().is_vibe_showing());
    assert!(!harness.state().editor().in_gesture());
    assert!(harness.state().editor().undo_label().is_some());
}

#[test]
fn an_answer_goes_on_while_another_tab_shows() {
    let (mut harness, provider) = harness_in(
        Settings::default(),
        vec2(1440.0, 900.0),
        vec![
            Step::Pause(Duration::from_millis(200)),
            Step::text("On it."),
        ],
    );
    cmd_j(&mut harness);
    harness.get_by_label("Message").click();
    harness.run();
    harness.get_by_label("Message").type_text("Fade in");
    harness.run();
    harness.key_press(Key::Enter);
    // A spinner keeps asking for frames while the answer comes, so run a
    // few by hand.
    harness.run_steps(2);
    // The person goes back to the design while the answer comes.
    harness.get_by_label("Design").click();
    harness.run_steps(2);
    assert!(!harness.state().is_vibe_showing());

    // The answer is taken in while the chat is not on screen.
    let answered = |harness: &Harness<'_, Shell>| {
        let chat = harness.state().chat().unwrap();
        let messages = chat.controller().conversation().messages();
        messages.len() == 2 && messages[1].text() == "On it."
    };
    let deadline = Instant::now() + Duration::from_secs(10);
    while !answered(&harness) {
        assert!(Instant::now() < deadline, "the answer never came");
        harness.step();
        std::thread::sleep(Duration::from_millis(2));
    }
    assert_eq!(provider.requests().len(), 1);
    assert!(
        !harness.state().is_vibe_showing(),
        "it stayed out of the way"
    );
    // Back in Vibe, the answer is there. (The turn may be ending still,
    // and a spinner keeps asking for frames.)
    harness.key_press_modifiers(Modifiers::COMMAND, Key::J);
    harness.run_steps(3);
    assert!(harness.query_by_label("On it.").is_some());
}

#[test]
fn a_message_held_back_goes_when_the_answer_ends_while_another_tab_shows() {
    let (mut harness, provider) = harness_in(
        Settings::default(),
        vec2(1440.0, 900.0),
        vec![
            Step::Pause(Duration::from_millis(400)),
            Step::text("On it."),
        ],
    );
    cmd_j(&mut harness);
    harness.get_by_label("Message").click();
    harness.run();
    harness.get_by_label("Message").type_text("Fade in");
    harness.run();
    harness.key_press(Key::Enter);
    harness.run_steps(2);
    // A second message waits for the first answer to end.
    harness.get_by_label("Message").click();
    harness.run_steps(2);
    harness.get_by_label("Message").type_text("Then bounce");
    harness.run_steps(2);
    harness.key_press(Key::Enter);
    harness.run_steps(2);
    let held = |harness: &Harness<'_, Shell>| {
        harness
            .state()
            .chat()
            .and_then(|chat| chat.queued())
            .map(|queued| queued.text.clone())
    };
    assert_eq!(held(&harness).as_deref(), Some("Then bounce"));
    // The first request leaves on another thread: give a busy computer time.
    let deadline = Instant::now() + Duration::from_secs(10);
    while provider.requests().is_empty() {
        assert!(Instant::now() < deadline, "the first message never went");
        harness.step();
        std::thread::sleep(Duration::from_millis(2));
    }
    assert_eq!(provider.requests().len(), 1);

    // The person goes to watch the design while the answer comes.
    harness.get_by_label("Design").click();
    harness.run_steps(2);
    assert!(!harness.state().is_vibe_showing());
    let sent_both = |harness: &Harness<'_, Shell>| {
        let chat = harness.state().chat().unwrap();
        chat.controller().conversation().messages().len() == 4 && !chat.controller().is_busy()
    };
    let deadline = Instant::now() + Duration::from_secs(10);
    while !sent_both(&harness) {
        assert!(Instant::now() < deadline, "the held message was never sent");
        harness.step();
        std::thread::sleep(Duration::from_millis(2));
    }
    assert!(
        !harness.state().is_vibe_showing(),
        "it stayed out of the way"
    );
    let requests = provider.requests();
    assert_eq!(requests.len(), 2, "the held message went by itself");
    assert_eq!(requests[1].messages.last().unwrap().text, "Then bounce");
    assert_eq!(held(&harness), None);
}

#[test]
fn the_chats_agent_button_opens_the_connect_window() {
    let mut harness = harness();
    cmd_j(&mut harness);
    assert!(!harness.state().is_connect_dialog_open());
    // The chat asks for the agents' light in the header, and its press
    // opens the same window as the "Connect an agent…" command.
    harness
        .get_by_label_contains("Connect an agent. Agents")
        .click();
    harness.run();
    assert!(harness.state().is_connect_dialog_open());
}

#[test]
fn the_chats_keys_work_only_while_vibe_shows() {
    let mut harness = harness();
    let picker_open = |harness: &Harness<'_, Shell>| {
        harness
            .state()
            .chat()
            .is_some_and(|chat| chat.is_model_picker_open())
    };
    // On the Design tab the chat is not drawn and its keys do nothing.
    harness.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::M);
    harness.run();
    assert!(!picker_open(&harness));

    cmd_j(&mut harness);
    assert!(chat_shown(&harness));
    harness.key_press_modifiers(Modifiers::COMMAND, Key::L);
    harness.run();
    assert!(harness.get_by_label("Message").is_focused());
    harness.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::M);
    harness.run();
    assert!(picker_open(&harness));
    harness.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::M);
    harness.run();
    assert!(!picker_open(&harness));
}

#[test]
fn the_chats_keys_leave_another_field_alone() {
    let mut harness = harness();
    cmd_j(&mut harness);
    // The Actions panel's field has the keyboard.
    harness.key_press_modifiers(Modifiers::COMMAND, Key::P);
    harness.run();
    let picker_open = |harness: &Harness<'_, Shell>| {
        harness
            .state()
            .chat()
            .is_some_and(|chat| chat.is_model_picker_open())
    };
    harness.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::M);
    harness.run();
    assert!(
        !picker_open(&harness),
        "Command Shift M is not for the chat now"
    );
    harness.key_press_modifiers(Modifiers::COMMAND, Key::L);
    harness.run();
    assert!(!harness.get_by_label("Message").is_focused());
}

#[test]
fn the_sheets_keys_leave_the_actions_panel_its_arrows_enter_and_escape() {
    let mut harness = harness();
    cmd_j(&mut harness);
    let picker_open = |harness: &Harness<'_, Shell>| {
        harness
            .state()
            .chat()
            .is_some_and(|chat| chat.is_model_picker_open())
    };
    let chosen = |harness: &Harness<'_, Shell>| {
        harness
            .state()
            .chat()
            .and_then(|chat| chat.controller().settings().provider("anthropic").model())
            .map(str::to_owned)
    };
    harness.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::M);
    harness.run();
    assert!(picker_open(&harness));
    // The Actions panel opens over the open sheet and takes the keyboard.
    harness.key_press_modifiers(Modifiers::COMMAND, Key::P);
    harness.run();
    assert!(harness.state_mut().actions_mut().is_open());

    // Escape is the Actions panel's: it closes, and the sheet stays.
    harness.key_press(Key::Escape);
    harness.run();
    assert!(!harness.state_mut().actions_mut().is_open());
    assert!(
        picker_open(&harness),
        "Escape closed the Actions panel only"
    );

    // Down and Enter run the Actions panel's command. They are not a pick.
    harness.key_press_modifiers(Modifiers::COMMAND, Key::P);
    harness.run();
    harness.event(egui::Event::Text("zoom".to_owned()));
    harness.run();
    harness.key_press(Key::ArrowDown);
    harness.key_press(Key::Enter);
    harness.run();
    assert!(
        !harness.state_mut().actions_mut().is_open(),
        "Enter ran the highlighted command"
    );
    assert!(picker_open(&harness), "and left the sheet as it was");
    assert_eq!(chosen(&harness), None);

    // The number keys, typed into the Actions panel's field, are not a pick.
    harness.key_press_modifiers(Modifiers::COMMAND, Key::P);
    harness.run();
    harness.key_press_modifiers(Modifiers::COMMAND, Key::Num1);
    harness.run();
    assert!(picker_open(&harness));
    assert_eq!(chosen(&harness), None);
}

#[test]
fn escape_stops_the_answer_while_vibe_shows_and_keeps_the_selection() {
    let (mut harness, provider) = harness_in(
        Settings::default(),
        vec2(1440.0, 900.0),
        vec![Step::text("On it."), Step::WaitForStop],
    );
    select(&mut harness, "accent");
    cmd_j(&mut harness);
    harness.get_by_label("Message").click();
    harness.run();
    harness.get_by_label("Message").type_text("Fade in");
    harness.run();
    harness.key_press(Key::Enter);
    let busy = |harness: &Harness<'_, Shell>| {
        harness
            .state()
            .chat()
            .is_some_and(|chat| chat.controller().is_busy())
    };
    let deadline = Instant::now() + Duration::from_secs(10);
    while !harness.query_by_label("On it.").is_some() {
        assert!(Instant::now() < deadline, "the answer never came");
        harness.step();
        std::thread::sleep(Duration::from_millis(2));
    }
    assert!(busy(&harness));
    // The keyboard is not in the box: the model button has it.
    harness.get_by_label_contains("Model: ").focus();
    harness.run_steps(2);
    assert!(!harness.get_by_label("Message").is_focused());

    // The Actions panel opens over it: Escape is the Actions panel's.
    harness.key_press_modifiers(Modifiers::COMMAND, Key::P);
    harness.run_steps(2);
    assert!(harness.state_mut().actions_mut().is_open());
    harness.key_press(Key::Escape);
    harness.run_steps(3);
    assert!(!harness.state_mut().actions_mut().is_open());
    assert!(busy(&harness), "Escape closed the Actions panel only");
    assert!(!provider.was_stopped());

    // Nothing else has the keyboard: Escape does what the line under the
    // box says, and is spent on it, so the selection stays.
    harness.key_press(Key::Escape);
    let deadline = Instant::now() + Duration::from_secs(10);
    while busy(&harness) {
        assert!(Instant::now() < deadline, "Escape did not stop it");
        harness.step();
        std::thread::sleep(Duration::from_millis(2));
    }
    assert!(provider.was_stopped());
    harness.run_steps(2);
    assert!(!harness.state().editor().selection.ids().is_empty());
    // With nothing running, Escape is the editor's again.
    harness.key_press(Key::Escape);
    harness.run_steps(3);
    assert!(harness.state().editor().selection.ids().is_empty());
}

/// Sends a message from the Vibe tab with "accent" selected and waits
/// until the answer has begun. The keyboard is then moved off the box.
fn answer_running(script: Vec<Step>) -> (Harness<'static, Shell>, ScriptedProvider) {
    let (mut harness, provider) = harness_in(Settings::default(), vec2(1440.0, 900.0), script);
    select(&mut harness, "accent");
    cmd_j(&mut harness);
    harness.get_by_label("Message").click();
    harness.run();
    harness.get_by_label("Message").type_text("Fade in");
    harness.run();
    harness.key_press(Key::Enter);
    let deadline = Instant::now() + Duration::from_secs(10);
    while harness.query_by_label("On it.").is_none() {
        assert!(Instant::now() < deadline, "the answer never came");
        harness.step();
        std::thread::sleep(Duration::from_millis(2));
    }
    harness.get_by_label_contains("Model: ").focus();
    harness.run_steps(2);
    (harness, provider)
}

fn answering(harness: &Harness<'_, Shell>) -> bool {
    harness
        .state()
        .chat()
        .is_some_and(|chat| chat.controller().is_busy())
}

#[test]
fn escape_that_closes_a_menu_or_leaves_a_field_does_not_also_stop_the_ai() {
    let (mut harness, provider) = answer_running(vec![Step::text("On it."), Step::WaitForStop]);

    // The Actions panel closes on Escape in the same frame it is pressed,
    // before the chat is drawn. The Escape was the panel's.
    // (Frames are stepped by hand: the answer keeps the window busy.)
    harness.key_press_modifiers(Modifiers::COMMAND, Key::P);
    harness.run_steps(3);
    assert!(harness.state_mut().actions_mut().is_open(), "it is open");
    harness.key_press(Key::Escape);
    harness.run_steps(3);
    assert!(!harness.state_mut().actions_mut().is_open());
    assert!(answering(&harness), "Escape closed the panel only");
    assert!(!provider.was_stopped());

    // A field drawn before the chat (the layer search) loses the keyboard
    // on Escape before the chat asks who has it. The Escape was the field's.
    harness.get_by_label("Search").click();
    harness.run_steps(2);
    harness.get_by_label("Search").type_text("acc");
    harness.run_steps(2);
    harness.key_press(Key::Escape);
    harness.run_steps(3);
    assert!(answering(&harness), "Escape left the field only");
    assert!(!provider.was_stopped());
    assert!(!harness.state().editor().selection.ids().is_empty());

    // The next Escape is the chat's.
    harness.key_press(Key::Escape);
    let deadline = Instant::now() + Duration::from_secs(10);
    while answering(&harness) {
        assert!(Instant::now() < deadline, "Escape did not stop it");
        harness.step();
        std::thread::sleep(Duration::from_millis(2));
    }
    assert!(provider.was_stopped());
}

#[test]
fn a_second_escape_while_the_ai_stops_is_spent_and_keeps_the_selection() {
    let (mut harness, provider) = answer_running(vec![
        Step::text("On it."),
        Step::SlowStop(Duration::from_millis(600)),
    ]);
    harness.key_press(Key::Escape);
    harness.run_steps(2);
    let stopping = |harness: &Harness<'_, Shell>| {
        harness
            .state()
            .chat()
            .is_some_and(|chat| chat.controller().is_stopping())
    };
    assert!(stopping(&harness), "the first Escape asked it to stop");
    // Pressed again because the answer has not ended yet: spent on the
    // chat, so the editor does not take it to clear the selection.
    harness.key_press(Key::Escape);
    harness.run_steps(2);
    assert!(stopping(&harness));
    assert!(!harness.state().editor().selection.ids().is_empty());
    let deadline = Instant::now() + Duration::from_secs(10);
    while answering(&harness) {
        assert!(Instant::now() < deadline, "the answer never ended");
        harness.step();
        std::thread::sleep(Duration::from_millis(2));
    }
    assert!(provider.was_stopped());
    assert!(!harness.state().editor().selection.ids().is_empty());
}

#[test]
fn escape_in_the_box_leaves_the_field_and_keeps_the_selection() {
    let mut harness = harness();
    select(&mut harness, "accent");
    cmd_j(&mut harness);
    harness.key_press_modifiers(Modifiers::COMMAND, Key::L);
    harness.run();
    assert!(harness.get_by_label("Message").is_focused());
    harness.key_press(Key::Escape);
    harness.run();
    assert!(!harness.get_by_label("Message").is_focused());
    assert!(
        !harness.state().editor().selection.ids().is_empty(),
        "Escape ended the typing and did not clear the selection"
    );
    // A second Escape, outside any field, is the editor's: it clears.
    harness.key_press(Key::Escape);
    harness.run();
    assert!(harness.state().editor().selection.ids().is_empty());
}
