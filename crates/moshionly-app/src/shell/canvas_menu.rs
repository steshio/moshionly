//! The right-click menu of the canvas.
//!
//! What it lists depends on what was right-clicked ([`MenuTarget`]): layers
//! (or the selection they belong to), the empty canvas, or a scene's name.
//! Each kind of target has one list of entries ([`entries`]); adding a
//! command to the menu is adding one line to the list it belongs in.
//!
//! The lines are made from [`CommandId`]s, as the layers panel's and the
//! main menu's are, so a line shows the command's name, icon and shortcut,
//! and is greyed out with the reason in a tooltip when the command cannot
//! run. Choosing a line runs the command like any other.
//!
//! A right click on a layer that is not selected selects it first; on one
//! that is selected, the menu works on the whole selection. Escape and a
//! click elsewhere close the menu and change nothing: Escape does not also
//! deselect, and the click does not also reach the canvas. Actions selected
//! in the Animate tab stay selected until a line of the menu is chosen: the
//! lines work on the layers, and choosing one lets go of the actions.

use egui::{Pos2, Rect, Ui};
use moshionly_core::NodeType;

use super::{
    InspectorTab, Shell,
    inspector::add_menu_items,
    parts::{command_entry, command_entry_blocked},
};
use crate::{
    commands::{CommandId, CommandRegistry},
    editor::actions::{MenuSection, menu_for},
    theme::icons,
    widgets::{MenuItem, menu_at, menu_separator, submenu},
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
    /// A hairline between groups. Doubled ones, and those at the start or
    /// end of the list, are left out, so a group that is not shown leaves
    /// no gap.
    Separator,
}

use Entry::{AddAction, Command, Named, OneScene, Separator};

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
    Command(CommandId::Ungroup),
    Separator,
    Command(CommandId::BringToFront),
    Command(CommandId::BringForward),
    Command(CommandId::SendBackward),
    Command(CommandId::SendToBack),
    Separator,
    Command(CommandId::ToggleHidden),
    Command(CommandId::ToggleLocked),
    Separator,
    Command(CommandId::CreateComponent),
    Command(CommandId::GoToMainComponent),
    Command(CommandId::DetachInstance),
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
        if drawn.chosen.is_some() || (!open && !fresh) {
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
            "Ungroup",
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
