//! The commands about components: making one from the selection, placing
//! instances of it, going from an instance to its main, detaching an
//! instance into a group or a frame, and taking off what a copy changes in
//! its main's layers.
//!
//! While a copy is gone into (see
//! [`Selection::inside`](crate::editor::Selection::inside)) the selection
//! is layers of the main, seen in the copy, and only what a copy can do
//! with them is on: undo and redo, leaving, going to the main and resetting
//! changes. The rest would change the main (delete, move, group), so it is
//! off there until the main is gone to.

use egui::Pos2;
use moshionly_core::build;
use moshionly_core::{NodeId, Point};

use super::{Shell, files::sentence};
use crate::{
    commands::{Category, CommandId, CommandRegistry},
    editor::{
        Editor,
        components::{instance_at, instance_beside, instances_in, mains_in, shown_main},
    },
    widgets::Toast,
};

impl Shell {
    /// Carries out a component command. Returns false for other commands.
    pub(super) fn component_command(&mut self, id: CommandId) -> bool {
        match id {
            CommandId::CreateComponent => self.create_component(),
            CommandId::InsertInstance => self.insert_instance(),
            CommandId::GoToMainComponent => self.go_to_main(),
            CommandId::DetachInstance => self.detach_instances(),
            CommandId::ResetChanges => self.reset_changes(),
            _ => return false,
        }
        true
    }

    /// Makes the selection a component and selects it: a selected group
    /// becomes one in place, other layers are wrapped in a new one.
    fn create_component(&mut self) {
        let ids = self.editor.selection.ids().to_vec();
        // Text that hugs its words is given the box it is drawn in first,
        // as grouping does, so that the component is made around the words.
        let settle = self.editor.settle_edits(&ids, false);
        let mut working = (**self.editor.document()).clone();
        if let Err(error) = working.apply(&settle) {
            self.toasts.push(Toast::error(error.problem.to_string()));
            return;
        }
        match build::make_component(&working, &ids) {
            Ok((component, edits)) => {
                if self.apply_or_toast("Create component", &[settle, edits].concat()) {
                    self.editor.selection.select(component);
                }
            }
            Err(error) => self
                .toasts
                .push(Toast::warning(sentence(&error.to_string()))),
        }
    }

    /// Places an instance beside each selected main component, and selects
    /// the new instances.
    fn insert_instance(&mut self) {
        let mains = mains_in(self.editor.document(), self.editor.selection.ids());
        let mut working = (**self.editor.document()).clone();
        let mut edits = Vec::new();
        let mut added = Vec::new();
        for main in &mains {
            match instance_beside(&working, main) {
                Ok((instance, more)) => {
                    if working.apply(&more).is_ok() {
                        edits.extend(more);
                        added.push(instance);
                    }
                }
                Err(error) => self.toasts.push(Toast::warning(error.to_string())),
            }
        }
        let summary = if added.len() == 1 {
            "Insert instance"
        } else {
            "Insert instances"
        };
        if self.apply_or_toast(summary, &edits) {
            self.editor.selection.set(added);
        }
    }

    /// Selects the main component the selected instances show, switches to
    /// its artboard and brings it into view. From inside a copy, selects
    /// the same layers in the main instead.
    fn go_to_main(&mut self) {
        if let Some(copy) = self.editor.selection.inside().cloned() {
            let layers = self.editor.selection.ids().to_vec();
            let main = self
                .editor
                .document()
                .get(&copy)
                .and_then(|node| node.component())
                .cloned();
            if let Some(main) = main {
                self.editor.selection.set(layers);
                self.editor.set_actions([]);
                self.editor.follow_selection();
                match (self.canvas, self.editor.selection_box()) {
                    (Some(canvas), Some(found)) => self.fit(canvas, found.bounds()),
                    _ => self.show_main(main),
                }
            }
            return;
        }
        if let Some(main) = shown_main(self.editor.document(), self.editor.selection.ids()) {
            self.show_main(main);
        }
    }

    /// Takes off what the selected copies change in their main's layers, or
    /// from inside a copy, what it changes on the selected layers.
    fn reset_changes(&mut self) {
        match self.editor.reset_changes() {
            Ok(true) => {}
            Ok(false) => self.toasts.push(Toast::info("Nothing is changed here.")),
            Err(message) => self.toasts.push(Toast::error(sentence(&message))),
        }
    }

    /// Leaves the copy that is gone into, and selects the copy.
    pub(super) fn leave_copy(&mut self) {
        if let Some(copy) = self.editor.selection.inside().cloned() {
            self.editor.selection.select(copy);
            self.editor.set_actions([]);
        }
    }

    /// Selects a main component, switches to its artboard and brings it
    /// into view.
    pub(super) fn show_main(&mut self, main: NodeId) {
        if !self.editor.document().contains(&main) {
            return;
        }
        self.editor.selection.select(main.clone());
        self.editor.set_actions([]);
        self.editor.follow_selection();
        if let (Some(canvas), Some(found)) = (self.canvas, self.editor.box_of(&main)) {
            self.fit(canvas, found.bounds());
        }
    }

    /// Turns the selected instances into groups or frames that look the same,
    /// and selects the groups.
    fn detach_instances(&mut self) {
        let instances = instances_in(self.editor.document(), self.editor.selection.ids());
        let mut working = (**self.editor.document()).clone();
        let mut edits = Vec::new();
        let mut groups = Vec::new();
        for instance in &instances {
            match build::detach(&working, instance) {
                Ok((group, more)) => {
                    if working.apply(&more).is_ok() {
                        edits.extend(more);
                        groups.push(group);
                    }
                }
                Err(error) => self.toasts.push(Toast::warning(error.to_string())),
            }
        }
        let summary = if groups.len() == 1 {
            "Detach instance"
        } else {
            "Detach instances"
        };
        if self.apply_or_toast(summary, &edits) {
            // Instances that were not selected keep their selection.
            let kept: Vec<NodeId> = self
                .editor
                .selection
                .ids()
                .iter()
                .filter(|id| !instances.contains(id))
                .cloned()
                .collect();
            self.editor.selection.set(kept.into_iter().chain(groups));
        }
    }

    /// Places an instance of `main` on the artboard under `world` (a point
    /// on the canvas), centred there, or in the middle of the current
    /// artboard when `world` is `None`. Selects it. Says in a toast why not
    /// when it cannot.
    pub(super) fn place_instance(&mut self, main: &NodeId, world: Option<Pos2>) {
        let artboard = match world {
            Some(world) => self.editor.artboard_at(world),
            None => self.editor.artboard().cloned(),
        };
        let Some(artboard) = artboard else {
            let message = if world.is_some() {
                "Drop the component on a scene to place an instance of it."
            } else {
                "Add a scene first: instances are placed on a scene."
            };
            self.toasts.push(Toast::info(message));
            return;
        };
        let Some(board) = self.editor.artboard_rect(&artboard) else {
            return;
        };
        let center = world.unwrap_or(board.center()) - board.min.to_vec2();
        let center = Point::new(f64::from(center.x), f64::from(center.y));
        match instance_at(self.editor.document(), main, &artboard, center) {
            Ok((instance, edits)) => {
                if self.apply_or_toast("Insert instance", &edits) {
                    self.editor.selection.select(instance);
                    self.editor.set_actions([]);
                }
            }
            Err(error) => self.toasts.push(Toast::warning(error.to_string())),
        }
    }
}

/// Enables the component commands that make sense for the selection.
pub(super) fn enable_component_commands(registry: &mut CommandRegistry, editor: &Editor) {
    let document = editor.document();
    let ids = editor.selection.ids();
    registry.set_enabled(
        CommandId::CreateComponent,
        !ids.is_empty() && build::make_component(document, ids).is_ok(),
    );
    registry.set_enabled(
        CommandId::InsertInstance,
        !mains_in(document, ids).is_empty(),
    );
    registry.set_enabled(
        CommandId::GoToMainComponent,
        shown_main(document, ids).is_some(),
    );
    registry.set_enabled(
        CommandId::DetachInstance,
        !instances_in(document, ids).is_empty(),
    );
    registry.set_enabled(CommandId::ResetChanges, editor.changes_in_selection() > 0);
}

/// What still works while a copy is gone into: leaving it is Deselect, and
/// going to the main and resetting its changes are the copy's own. Undo and
/// redo are the document's, and replacing fonts the project's. The number
/// keys that set an opacity work too, as the Design tab's field does.
const KEPT_INSIDE_A_COPY: [CommandId; 6] = [
    CommandId::Undo,
    CommandId::Redo,
    CommandId::Deselect,
    CommandId::ReplaceFonts,
    CommandId::GoToMainComponent,
    CommandId::ResetChanges,
];

/// Turns off the commands that would change the main's layers when a copy
/// is gone into, and turns on going to the main. Returns the commands it
/// turned off, so that they can be turned on again when the copy is left.
/// Nothing is turned off for any other selection.
pub(super) fn disable_inside_a_copy(
    registry: &mut CommandRegistry,
    editor: &Editor,
) -> Vec<CommandId> {
    if editor.selection.inside().is_none() {
        return Vec::new();
    }
    let mut off = Vec::new();
    for id in CommandId::ALL {
        let about_layers = matches!(id.category(), Category::Edit | Category::Arrange);
        // The number keys set an opacity, which a copy can change.
        let kept = KEPT_INSIDE_A_COPY.contains(id) || id.opacity_digit().is_some();
        if about_layers && !kept && registry.is_enabled(*id) {
            registry.set_enabled(*id, false);
            off.push(*id);
        }
    }
    registry.set_enabled(CommandId::GoToMainComponent, true);
    registry.set_enabled(CommandId::ResetChanges, editor.changes_in_selection() > 0);
    off
}

/// Why the component commands cannot run when they cannot, for the
/// tooltip of their greyed-out lines in menus.
pub(super) fn explain_component_commands(registry: &mut CommandRegistry) {
    for (id, reason) in [
        (
            CommandId::CreateComponent,
            "Select layers to make a component of. A scene, a component, or anything inside or holding a component cannot be made into one.",
        ),
        (
            CommandId::InsertInstance,
            "Select a main component to place an instance of.",
        ),
        (
            CommandId::GoToMainComponent,
            "Select an instance to go to its main component.",
        ),
        (CommandId::DetachInstance, "Select an instance to detach."),
        (
            CommandId::ResetChanges,
            "Select a copy, or a layer inside one, that has changes to take off.",
        ),
    ] {
        registry.set_disabled_reason(id, Some(reason.to_owned()));
    }
}

#[cfg(test)]
mod tests {
    use moshionly_core::io;

    use super::*;

    fn editor() -> Editor {
        let document = io::parse(
            r##"{"format":"moshionly","version":2,"name":"Test","nodes":[
            {"id":"ab","parent":null,"index":"a0","type":"artboard","width":1000,"height":1000},
            {"id":"card","parent":"ab","index":"a0","type":"component","width":200,"height":100},
            {"id":"dot","parent":"card","index":"a0","type":"ellipse","width":20,"height":20},
            {"id":"copy","parent":"ab","index":"a1","type":"instance","component":"card","x":300,"width":200,"height":100},
            {"id":"box","parent":"ab","index":"a2","type":"rect"},
            {"id":"bag","parent":"ab","index":"a3","type":"group"},
            {"id":"inner","parent":"bag","index":"a0","type":"rect"}
            ]}"##,
        )
        .unwrap();
        Editor::new(
            moshionly_agent::SessionHandle::from_document(document),
            moshionly_render::Renderer::new(
                moshionly_render::FontLibrary::bundled(),
                moshionly_render::AssetLoader::default(),
            ),
        )
    }

    /// The component commands enabled with `ids` selected.
    fn enabled(editor: &mut Editor, ids: &[&str]) -> Vec<CommandId> {
        editor.selection.set(ids.iter().map(|id| NodeId::from(*id)));
        let mut registry = CommandRegistry::new();
        enable_component_commands(&mut registry, editor);
        [
            CommandId::CreateComponent,
            CommandId::InsertInstance,
            CommandId::GoToMainComponent,
            CommandId::DetachInstance,
        ]
        .into_iter()
        .filter(|id| registry.is_enabled(*id))
        .collect()
    }

    #[test]
    fn create_component_says_why_for_each_selection_it_turns_down() {
        let document = io::parse(
            r##"{"format":"moshionly","version":2,"name":"Test","nodes":[
            {"id":"ab","parent":null,"index":"a0","type":"artboard","width":1000,"height":1000},
            {"id":"main","parent":"ab","index":"a0","type":"component","width":200,"height":100},
            {"id":"dot","parent":"main","index":"a0","type":"ellipse","width":20,"height":20},
            {"id":"bag","parent":"ab","index":"a1","type":"group"},
            {"id":"held","parent":"bag","index":"a0","type":"component","width":50,"height":50}
            ]}"##,
        )
        .unwrap();
        let mut registry = CommandRegistry::new();
        explain_component_commands(&mut registry);
        registry.set_enabled(CommandId::CreateComponent, false);
        let reason = registry
            .disabled_reason(CommandId::CreateComponent)
            .expect("a reason")
            .to_lowercase();
        // Each of these is turned down, and the reason names what it is.
        for (selected, said) in [
            ("ab", "a scene"),
            ("main", "a component"),
            ("dot", "inside"),
            ("bag", "holding a component"),
        ] {
            let ids = [NodeId::from(selected)];
            assert!(
                build::make_component(&document, &ids).is_err(),
                "{selected} can be made into a component"
            );
            assert!(
                reason.contains(said),
                "the reason does not say {said:?} cannot be one: {reason}"
            );
        }
    }

    #[test]
    fn component_commands_follow_the_selection() {
        let mut editor = editor();
        assert!(enabled(&mut editor, &[]).is_empty());
        // Plain layers can become a component; nothing else applies.
        assert_eq!(enabled(&mut editor, &["box"]), [CommandId::CreateComponent]);
        assert_eq!(
            enabled(&mut editor, &["box", "bag"]),
            [CommandId::CreateComponent]
        );
        // A main can have instances, but is a component already.
        assert_eq!(enabled(&mut editor, &["card"]), [CommandId::InsertInstance]);
        // A layer inside a main cannot become another component.
        assert!(enabled(&mut editor, &["dot"]).is_empty());
        // An instance leads to its main and can be detached; wrapping it in
        // a component of its own is fine.
        assert_eq!(
            enabled(&mut editor, &["copy"]),
            [
                CommandId::CreateComponent,
                CommandId::GoToMainComponent,
                CommandId::DetachInstance
            ]
        );
        // Artboards are never components.
        assert!(enabled(&mut editor, &["ab"]).is_empty());
    }

    #[test]
    fn inside_a_copy_only_what_a_copy_can_do_is_on() {
        let mut editor = editor();
        let mut registry = CommandRegistry::new();
        // Selected on the main, as the shell works out each frame.
        editor.selection.set([NodeId::from("copy")]);
        enable_component_commands(&mut registry, &editor);
        registry.set_enabled(CommandId::Undo, true);
        for id in [CommandId::Delete, CommandId::Group, CommandId::Paste] {
            registry.set_enabled(id, true);
        }
        assert!(disable_inside_a_copy(&mut registry, &editor).is_empty());
        assert!(
            registry.is_enabled(CommandId::Delete),
            "not inside: as it was"
        );

        // Inside the copy, looking at the layer of the main there.
        editor
            .selection
            .select_inside(NodeId::from("copy"), [NodeId::from("dot")]);
        let off = disable_inside_a_copy(&mut registry, &editor);
        for id in [
            CommandId::Delete,
            CommandId::Group,
            CommandId::Paste,
            CommandId::Duplicate,
            CommandId::DetachInstance,
            CommandId::AlignLeft,
        ] {
            assert!(!registry.is_enabled(id), "{id:?} changes the main");
        }
        assert!(off.contains(&CommandId::Delete) && off.contains(&CommandId::Paste));
        for id in [
            CommandId::Undo,
            CommandId::GoToMainComponent,
            CommandId::Opacity50,
            CommandId::Opacity100,
        ] {
            assert!(registry.is_enabled(id), "{id:?}");
        }
        // Nothing is changed in the copy yet: nothing to reset.
        assert!(!registry.is_enabled(CommandId::ResetChanges));

        // Once something is, resetting is on.
        editor
            .apply_in_copy("Hide", &[moshionly_core::Edit::set("dot", "hidden", true)])
            .unwrap();
        disable_inside_a_copy(&mut registry, &editor);
        assert!(registry.is_enabled(CommandId::ResetChanges));
    }
}
