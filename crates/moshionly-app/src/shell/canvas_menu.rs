//! The right-click menu of the canvas.
//!
//! What it lists depends on what was right-clicked ([`MenuTarget`]): layers
//! (or the selection they belong to), the empty canvas, or a scene's name.
//! Each kind of target has one list of entries ([`entries`]); adding a
//! command to the menu is adding one line to the list it belongs in.
//!
//! The lines are made from [`CommandId`]s, as the layers panel's and the
//! Actions panel's are, so a line shows the command's name, icon and shortcut,
//! and is greyed out with the reason in a tooltip when the command cannot
//! run. Choosing a line runs the command like any other.
//!
//! A right click on a layer that is not selected selects it first; on one
//! that is selected, the menu works on the whole selection. Escape and a
//! click elsewhere close the menu and change nothing: Escape does not also
//! deselect, and the click does not also reach the canvas. Actions selected
//! in the Animate tab stay selected until a line of the menu is chosen: the
//! lines work on the layers, and choosing one lets go of the actions.

use egui::{Area, Order, Pos2, Rect, Sense, Ui};
use moshionly_core::NodeType;

use super::{
    InspectorTab, Shell,
    arrange_commands::LIST_WIDTH,
    inspector::add_menu_items,
    parts::{command_entry, command_entry_blocked},
    tool_bar::tool_bar_rect,
};
use crate::{
    commands::{CommandId, CommandRegistry},
    editor::actions::{MenuSection, menu_for},
    theme::{Theme, icons},
    widgets::{MenuItem, menu_at, menu_separator, submenu, submenu_of_width},
};

/// What a right click landed on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum MenuTarget {
    /// A layer, or the selection it belongs to.
    Layers,
    /// Nothing: the empty canvas, or the inside of a scene.
    Canvas,
    /// A scene: its name, or the inside of a scene that is selected.
    Scene,
}

/// One line of the menu.
#[derive(Clone, Copy, Debug)]
pub(super) enum Entry {
    /// A command, under its own name.
    Command(CommandId),
    /// A command under another name that says more here: "Delete scene"
    /// for Delete.
    Named(CommandId, &'static str),
    /// A command that works on one scene, under a name for it: greyed out,
    /// saying why, while several scenes are selected: "Export this scene…"
    /// takes the current scene, not all of them.
    OneScene(CommandId, &'static str, &'static str),
    /// Add action, the Animate tab's list of actions to add. It is only
    /// there while the Animate tab is the editing mode.
    AddAction,
    /// Arrange: a further list with the commands of the Arrange menu, to
    /// line the layers up, space them out and tidy them into a grid.
    Arrange,
    /// A hairline between groups. Doubled ones, and those at the start or
    /// end of the list, are left out, so a group that is not shown leaves
    /// no gap.
    Separator,
}

use Entry::{AddAction, Arrange, Command, Named, OneScene, Separator};

/// The menu of a right click on layers: what works on the selection.
const LAYERS: &[Entry] = &[
    AddAction,
    Separator,
    Command(CommandId::Cut),
    Command(CommandId::Copy),
    Command(CommandId::Paste),
    Command(CommandId::PasteHere),
    Command(CommandId::Duplicate),
    Command(CommandId::Delete),
    Separator,
    Command(CommandId::Group),
    Command(CommandId::FrameSelection),
    Command(CommandId::Ungroup),
    Command(CommandId::FrameToGroup),
    Command(CommandId::UseAsMask),
    Command(CommandId::RemoveMask),
    Separator,
    Command(CommandId::EditPoints),
    Command(CommandId::ConvertToPath),
    Separator,
    Command(CommandId::BringToFront),
    Command(CommandId::BringForward),
    Command(CommandId::SendBackward),
    Command(CommandId::SendToBack),
    Separator,
    Arrange,
    Separator,
    Command(CommandId::ToggleHidden),
    Command(CommandId::ToggleLocked),
    Separator,
    Command(CommandId::CreateComponent),
    Command(CommandId::GoToMainComponent),
    Command(CommandId::DetachInstance),
    Command(CommandId::ResetChanges),
    Separator,
    Command(CommandId::RenameLayer),
];

/// The menu of a right click on the empty canvas: what works on the
/// canvas itself.
const CANVAS: &[Entry] = &[
    Command(CommandId::PasteHere),
    Separator,
    Command(CommandId::SelectAll),
    Command(CommandId::ZoomToFit),
];

/// The menu of a right click on a scene's name. The scene is the selection,
/// so the commands of the Edit menu work on it; they are named for it here.
const SCENE: &[Entry] = &[
    Command(CommandId::RenameLayer),
    Named(CommandId::Duplicate, "Duplicate scene"),
    OneScene(
        CommandId::Export,
        "Export this scene…",
        "Select one scene to export.",
    ),
    Separator,
    Named(CommandId::Delete, "Delete scene"),
];

/// The entries of the menu for `target`.
pub(super) fn entries(target: MenuTarget) -> &'static [Entry] {
    match target {
        MenuTarget::Layers => LAYERS,
        MenuTarget::Canvas => CANVAS,
        MenuTarget::Scene => SCENE,
    }
}

/// The entries that are shown: the Animate tab's Add action only while
/// `animating`, and separators only between lines.
fn visible(entries: &[Entry], animating: bool) -> Vec<&Entry> {
    let mut shown: Vec<&Entry> = Vec::new();
    for entry in entries {
        match entry {
            AddAction if !animating => {}
            Separator if matches!(shown.last(), None | Some(Separator)) => {}
            _ => shown.push(entry),
        }
    }
    if matches!(shown.last(), Some(Separator)) {
        shown.pop();
    }
    shown
}

/// An open menu.
pub(super) struct CanvasMenu {
    /// What was right-clicked.
    target: MenuTarget,
    /// Where the menu opens, on screen.
    screen: Pos2,
    /// The same place on the canvas, which "Paste here" pastes at.
    world: Pos2,
    /// Opened in this frame: a right click while another menu is open
    /// closes that one, and must not close this.
    fresh: bool,
    /// Where the menu and its open submenu were drawn in the last frame:
    /// a press anywhere else closes the menu.
    drawn: Vec<Rect>,
}

/// What a line chosen from the menu asks for.
enum Chosen {
    /// A command.
    Command(CommandId),
    /// An action to add to the selected layers.
    AddAction(NodeType),
}

/// What the lines are drawn from.
struct Inputs<'a> {
    /// Which commands are enabled, and their names right now.
    registry: &'a CommandRegistry,
    /// The Animate tab is the editing mode.
    animating: bool,
    /// How many layers or scenes are selected.
    selected: usize,
    /// The actions Add action offers for the selection.
    actions: &'a [(MenuSection, NodeType)],
}

/// What was drawn: the choice made, if any, and where each menu is.
#[derive(Default)]
struct Drawn {
    chosen: Option<Chosen>,
    rects: Vec<Rect>,
}

impl Shell {
    /// Opens the menu for `target` at `screen`. The selection is what the
    /// menu works on, so the caller has already chosen it.
    pub(super) fn open_canvas_menu(&mut self, target: MenuTarget, screen: Pos2) {
        let Some(canvas) = self.canvas else {
            return;
        };
        // The lines are enabled for the selection as it is now, not as it
        // was when the frame began. Actions selected in the Animate tab are
        // kept until a line is chosen (see `show_canvas_menu`), so that
        // closing the menu changes nothing; the lines are about the layers
        // meanwhile (see `Shell::update_commands`).
        self.update_commands();
        self.canvas_menu = Some(CanvasMenu {
            target,
            screen,
            world: self.camera.screen_to_world(canvas, screen),
            fresh: true,
            drawn: Vec::new(),
        });
    }

    /// Closes the menu when a press lands outside it, and has the canvas
    /// ignore that press: it only closed the menu. Call before the canvas
    /// handles the pointer.
    pub(super) fn close_canvas_menu_on_press(&mut self, ctx: &egui::Context) {
        let Some(menu) = &self.canvas_menu else {
            return;
        };
        let pressed = ctx.input(|i| {
            i.pointer
                .primary_pressed()
                .then(|| i.pointer.interact_pos())
                .flatten()
        });
        if pressed.is_some_and(|at| !menu.drawn.iter().any(|rect| rect.contains(at))) {
            self.canvas_menu = None;
            self.menu_swallow = true;
        }
    }

    /// Draws the menu if it is open. Returns the command chosen from it;
    /// an action to add is added here.
    pub(super) fn show_canvas_menu(&mut self, ui: &Ui) -> Option<CommandId> {
        let menu = self.canvas_menu.as_mut()?;
        // A press on a panel or the tool bar only closes the menu: they are
        // covered while it is open, so that the press does not reach them.
        let covered_click =
            cover_all_but_the_canvas(ui, self.clear.unwrap_or_else(|| ui.ctx().content_rect()));
        let target = menu.target;
        let animating = self.inspector.tab == InspectorTab::Animate;
        let actions = if animating && target == MenuTarget::Layers {
            menu_for(self.editor.document(), self.editor.selection.ids())
        } else {
            Vec::new()
        };
        let inputs = Inputs {
            registry: &self.commands,
            animating,
            selected: self.editor.selection.len(),
            actions: &actions,
        };

        let mut open = true;
        let mut drawn = Drawn::default();
        let rect = menu_at(
            ui,
            ui.make_persistent_id("canvas-menu"),
            menu.screen,
            &mut open,
            |ui| {
                add_entries(ui, entries(target), &inputs, &mut drawn);
            },
        );
        drawn.rects.extend(rect);
        menu.drawn = drawn.rects;
        let fresh = std::mem::take(&mut menu.fresh);
        let world = menu.world;
        if drawn.chosen.is_some() || (!open && !fresh) || covered_click {
            self.canvas_menu = None;
        }
        // A line chosen from the menu of layers or of a scene is about
        // them: it lets go of selected actions, which would otherwise be
        // what Duplicate, Delete and Group work on in the Animate tab. The
        // empty canvas's lines are not about either.
        if drawn.chosen.is_some() && target != MenuTarget::Canvas {
            self.editor.set_actions([]);
        }
        match drawn.chosen? {
            Chosen::Command(id) => {
                if id == CommandId::PasteHere {
                    self.paste_at = Some(world);
                }
                Some(id)
            }
            Chosen::AddAction(ty) => {
                self.add_action_from_menu(ty);
                None
            }
        }
    }

    /// Adds an action of type `ty` to the selected layers, as the Animate
    /// tab's Add action does.
    fn add_action_from_menu(&mut self, ty: NodeType) {
        self.end_canvas_drag();
        self.end_timeline_drag();
        let stagger = if self.editor.selection.len() > 1 {
            self.inspector.stagger()
        } else {
            0.0
        };
        if let Err(error) = self.editor.add_actions(ty, stagger) {
            self.toasts
                .push(crate::widgets::Toast::error(error.to_string()));
        }
    }
}

/// Covers the window except the part of the canvas that `clear` is, and the
/// tool bar over it, with layers that take every press, so that a press on
/// a panel or the tool bar while the menu is open does not also reach
/// them. (The canvas takes its own presses, to move the menu or to be
/// ignored: see `Shell::close_canvas_menu_on_press`.) They are drawn before
/// the menu, which stays above them. Returns whether one was right-clicked,
/// which closes the menu as a press does.
fn cover_all_but_the_canvas(ui: &Ui, clear: Rect) -> bool {
    let ctx = ui.ctx();
    let mut covered = around(ctx.content_rect(), clear);
    covered.push(tool_bar_rect(clear, Theme::of(ui)));
    let mut right_clicked = false;
    for (index, rect) in covered.into_iter().enumerate() {
        Area::new(ui.make_persistent_id(("canvas-menu-cover", index)))
            .order(Order::Foreground)
            .fixed_pos(rect.min)
            .constrain(false)
            .show(ctx, |ui| {
                let response = ui.allocate_response(rect.size(), Sense::click_and_drag());
                right_clicked |= response.secondary_clicked();
            });
    }
    right_clicked
}

/// What is left of `outer` when `hole` is taken out of it, as up to four
/// rectangles: above, below, left and right of the hole.
fn around(outer: Rect, hole: Rect) -> Vec<Rect> {
    let hole = hole.intersect(outer);
    if hole.is_negative() {
        return vec![outer];
    }
    [
        Rect::from_min_max(outer.min, egui::pos2(outer.max.x, hole.min.y)),
        Rect::from_min_max(egui::pos2(outer.min.x, hole.max.y), outer.max),
        Rect::from_min_max(
            egui::pos2(outer.min.x, hole.min.y),
            egui::pos2(hole.min.x, hole.max.y),
        ),
        Rect::from_min_max(
            egui::pos2(hole.max.x, hole.min.y),
            egui::pos2(outer.max.x, hole.max.y),
        ),
    ]
    .into_iter()
    .filter(|rect| rect.width() > 0.0 && rect.height() > 0.0)
    .collect()
}

/// Draws `entries`, one line each, into the menu `ui`.
fn add_entries(ui: &mut Ui, entries: &[Entry], inputs: &Inputs<'_>, drawn: &mut Drawn) {
    for entry in visible(entries, inputs.animating) {
        match entry {
            Separator => menu_separator(ui),
            Command(id) => command_line(ui, *id, None, inputs, drawn),
            Named(id, label) => command_line(ui, *id, Some(label), inputs, drawn),
            OneScene(id, label, reason) if inputs.selected > 1 => {
                command_entry_blocked(ui, *id, label, reason);
            }
            OneScene(id, label, _) => command_line(ui, *id, Some(label), inputs, drawn),
            Arrange => arrange_entry(ui, inputs, drawn),
            AddAction => {
                let available = !inputs.actions.is_empty();
                let item = MenuItem::new("Add action").icon(icons::PLUS).submenu(true);
                let line = ui.add_enabled(available, item);
                let line = if available {
                    line
                } else {
                    line.on_disabled_hover_text("Select a layer to add an action to it.")
                };
                let rect = submenu(ui, &line, |ui| {
                    if let Some(ty) = add_menu_items(ui, inputs.actions) {
                        drawn.chosen = Some(Chosen::AddAction(ty));
                    }
                });
                drawn.rects.extend(rect);
            }
        }
    }
}

/// The groups of the Arrange list, with a hairline between them: line up
/// across, line up down, space out, tidy up.
const ARRANGE_GROUPS: [&[CommandId]; 4] = [
    &[
        CommandId::AlignLeft,
        CommandId::AlignHorizontalCenter,
        CommandId::AlignRight,
    ],
    &[
        CommandId::AlignTop,
        CommandId::AlignVerticalCenter,
        CommandId::AlignBottom,
    ],
    &[
        CommandId::DistributeHorizontal,
        CommandId::DistributeVertical,
    ],
    &[CommandId::TidyUp],
];

/// The Arrange line, and its list of commands beside it while the pointer
/// rests on it. The line is greyed out, saying why, when none of its
/// commands can run.
fn arrange_entry(ui: &mut Ui, inputs: &Inputs<'_>, drawn: &mut Drawn) {
    let available = ARRANGE_GROUPS
        .iter()
        .flat_map(|group| group.iter())
        .any(|id| inputs.registry.is_enabled(*id));
    let item = MenuItem::new("Arrange")
        .icon(icons::ALIGN_LEFT)
        .submenu(true);
    let line = ui.add_enabled(available, item);
    let line = match inputs.registry.disabled_reason(CommandId::AlignLeft) {
        Some(reason) if !available => line.on_disabled_hover_text(reason),
        _ => line,
    };
    let rect = submenu_of_width(ui, &line, LIST_WIDTH, |ui| {
        for (at, group) in ARRANGE_GROUPS.iter().enumerate() {
            if at > 0 {
                menu_separator(ui);
            }
            for id in *group {
                command_line(ui, *id, None, inputs, drawn);
            }
        }
    });
    drawn.rects.extend(rect);
}

/// One line for a command.
fn command_line(
    ui: &mut Ui,
    id: CommandId,
    label: Option<&str>,
    inputs: &Inputs<'_>,
    drawn: &mut Drawn,
) {
    let danger = id == CommandId::Delete;
    if command_entry(ui, id, inputs.registry, None, label, danger).clicked() {
        drawn.chosen = Some(Chosen::Command(id));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const EVERY_TARGET: [MenuTarget; 3] =
        [MenuTarget::Layers, MenuTarget::Canvas, MenuTarget::Scene];

    /// The commands of `entries`, those in submenus included.
    fn commands_of(entries: &[Entry]) -> Vec<CommandId> {
        entries
            .iter()
            .flat_map(|entry| match entry {
                Command(id) | Named(id, _) | OneScene(id, ..) => vec![*id],
                Arrange => ARRANGE_GROUPS.concat(),
                AddAction | Separator => Vec::new(),
            })
            .collect()
    }

    #[test]
    fn a_command_is_listed_once_in_each_menu() {
        for target in EVERY_TARGET {
            let commands = commands_of(entries(target));
            let mut seen = std::collections::HashSet::new();
            for id in &commands {
                assert!(seen.insert(*id), "{id:?} twice in the {target:?} menu");
            }
        }
    }

    #[test]
    fn the_layers_menu_lists_what_the_ticket_asks_for() {
        let names: Vec<&str> = commands_of(LAYERS)
            .into_iter()
            .map(CommandId::name)
            .collect();
        for wanted in [
            "Cut",
            "Copy",
            "Paste",
            "Paste here",
            "Duplicate",
            "Delete",
            "Group selection",
            "Frame selection",
            "Ungroup",
            "Frame to group",
            "Bring to front",
            "Bring forward",
            "Send backward",
            "Send to back",
            "Show or hide layer",
            "Lock or unlock layer",
            "Create component",
            "Go to main component",
            "Detach instance",
            "Rename layer",
            "Edit points",
            "Convert to path",
            "Align left",
            "Align horizontal center",
            "Align right",
            "Align top",
            "Align vertical center",
            "Align bottom",
            "Distribute horizontal spacing",
            "Distribute vertical spacing",
            "Tidy up",
        ] {
            assert!(names.contains(&wanted), "{wanted} is missing");
        }
    }

    #[test]
    fn every_line_that_can_be_greyed_out_says_why() {
        // These never are: Paste and Paste here say "Copy something first."
        // in a message when there is nothing to paste (the system's
        // clipboard may hold a design the app cannot see until it is
        // pasted), and Export opens a dialog that explains itself.
        let always_on = [CommandId::Paste, CommandId::PasteHere, CommandId::Export];
        let mut registry = CommandRegistry::new();
        super::super::edit_commands::explain_edit_commands(&mut registry);
        super::super::component_commands::explain_component_commands(&mut registry);
        super::super::arrange_commands::explain_arrange_commands(&mut registry);
        for target in EVERY_TARGET {
            for id in commands_of(entries(target)) {
                if always_on.contains(&id) {
                    continue;
                }
                registry.set_enabled(id, false);
                assert!(
                    registry.disabled_reason(id).is_some(),
                    "{id:?} in the {target:?} menu has no reason to give"
                );
            }
        }
    }

    #[test]
    fn separators_only_stand_between_lines() {
        let all = [
            Separator,
            AddAction,
            Separator,
            Command(CommandId::Cut),
            Separator,
            Separator,
            Command(CommandId::Copy),
            Separator,
        ];
        let kinds = |animating| -> Vec<&'static str> {
            visible(&all, animating)
                .into_iter()
                .map(|entry| match entry {
                    Separator => "-",
                    AddAction => "add",
                    _ => "command",
                })
                .collect()
        };
        assert_eq!(kinds(true), ["add", "-", "command", "-", "command"]);
        // Without the Animate tab the first group is gone, and its
        // separator with it.
        assert_eq!(kinds(false), ["command", "-", "command"]);
    }

    #[test]
    fn add_action_is_only_in_the_layers_menu() {
        let has = |entries: &[Entry]| entries.iter().any(|e| matches!(e, AddAction));
        assert!(has(LAYERS));
        assert!(!has(CANVAS));
        assert!(!has(SCENE));
    }

    #[test]
    fn arrange_is_only_in_the_layers_menu_and_lists_every_arrange_command() {
        let has = |entries: &[Entry]| entries.iter().any(|e| matches!(e, Arrange));
        assert!(has(LAYERS));
        assert!(!has(CANVAS));
        assert!(!has(SCENE));
        let mut listed = ARRANGE_GROUPS.concat();
        listed.sort_by_key(|id| format!("{id:?}"));
        let mut every = super::super::arrange_commands::ARRANGE_COMMANDS.to_vec();
        every.sort_by_key(|id| format!("{id:?}"));
        assert_eq!(listed, every);
    }

    #[test]
    fn what_covers_the_window_is_all_of_it_but_the_hole() {
        let window = Rect::from_min_max(Pos2::ZERO, Pos2::new(1000.0, 800.0));
        let area = |rects: &[Rect]| rects.iter().map(|rect| rect.area()).sum::<f32>();
        for hole in [
            // In the middle, as the canvas is between panels and bars.
            Rect::from_min_max(Pos2::new(200.0, 50.0), Pos2::new(700.0, 600.0)),
            // Reaching an edge, as the canvas does in a docked layout.
            Rect::from_min_max(Pos2::new(0.0, 50.0), Pos2::new(700.0, 800.0)),
            // The whole window, and a hole that is off it.
            window,
            Rect::from_min_max(Pos2::new(2000.0, 0.0), Pos2::new(2100.0, 100.0)),
        ] {
            let covered = around(window, hole);
            let hole_in_window = hole.intersect(window);
            let hole_area = if hole_in_window.is_negative() {
                0.0
            } else {
                hole_in_window.area()
            };
            assert_eq!(area(&covered), window.area() - hole_area, "{hole:?}");
            // And none of them is over the hole, or another.
            for (i, rect) in covered.iter().enumerate() {
                let overlaps = |other: &Rect| {
                    let both = rect.intersect(*other);
                    both.width() > 0.0 && both.height() > 0.0
                };
                assert!(!overlaps(&hole), "{rect:?} is over {hole:?}");
                assert!(
                    covered.iter().skip(i + 1).all(|other| !overlaps(other)),
                    "{rect:?} overlaps another"
                );
            }
        }
    }

    #[test]
    fn what_a_menu_offers_never_calls_a_scene_an_artboard() {
        for target in EVERY_TARGET {
            for entry in entries(target) {
                if let Named(_, label) | OneScene(_, label, _) = entry {
                    assert!(!label.to_lowercase().contains("artboard"), "{label}");
                }
                if let OneScene(_, _, reason) = entry {
                    assert!(!reason.to_lowercase().contains("artboard"), "{reason}");
                }
            }
        }
    }
}
