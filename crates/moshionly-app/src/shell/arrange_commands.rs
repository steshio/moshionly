//! The Arrange commands: line the selected layers up, space them out
//! evenly, or tidy them into a grid.
//!
//! The rules are core's (see [`moshionly_core::build::align`]); this is
//! what runs them on the selection, and what says when they cannot run and
//! why. A command changes where layers sit at rest, as one undo step. It
//! does that in the Animate tab too: it never adds an action.

use moshionly_core::build::{self, Align, Arrange, Axis};
use moshionly_core::{Edit, NodeId};

use super::{Shell, files::sentence};
use crate::{
    commands::{CommandId, CommandRegistry},
    editor::Editor,
    widgets::Toast,
};

/// What an Arrange command does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Action {
    Align(Align),
    Distribute(Axis),
    TidyUp,
}

/// Every Arrange command, in menu order.
pub(super) const ARRANGE_COMMANDS: [CommandId; 9] = [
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

/// How wide a list of the Arrange commands is, frame included. A line is
/// a name, a gap and a shortcut, and the longest ("Distribute horizontal
/// spacing" with its shortcut) is about 257 points: wider than a menu
/// usually is (220), so a list that is only that wide would have lines that
/// stick out of it while the hairlines and the others stop short.
pub(super) const LIST_WIDTH: f32 = 280.0;

impl Action {
    /// What `id` does, when it is an Arrange command.
    fn of(id: CommandId) -> Option<Self> {
        Some(match id {
            CommandId::AlignLeft => Self::Align(Align::Left),
            CommandId::AlignHorizontalCenter => Self::Align(Align::HorizontalCenter),
            CommandId::AlignRight => Self::Align(Align::Right),
            CommandId::AlignTop => Self::Align(Align::Top),
            CommandId::AlignVerticalCenter => Self::Align(Align::VerticalCenter),
            CommandId::AlignBottom => Self::Align(Align::Bottom),
            CommandId::DistributeHorizontal => Self::Distribute(Axis::Horizontal),
            CommandId::DistributeVertical => Self::Distribute(Axis::Vertical),
            CommandId::TidyUp => Self::TidyUp,
            _ => return None,
        })
    }

    /// Which of core's three rules it is.
    fn arrange(self) -> Arrange {
        match self {
            Self::Align(_) => Arrange::Align,
            Self::Distribute(_) => Arrange::Distribute,
            Self::TidyUp => Arrange::TidyUp,
        }
    }

    /// The edits that do it to `ids` in `document`.
    fn edits(
        self,
        document: &moshionly_core::Document,
        ids: &[NodeId],
    ) -> Result<Vec<Edit>, build::BuildError> {
        match self {
            Self::Align(how) => build::align(document, ids, how),
            Self::Distribute(axis) => build::distribute(document, ids, axis),
            Self::TidyUp => build::tidy_up(document, ids),
        }
    }
}

impl Shell {
    /// Carries out an Arrange command on the selection. Returns false for
    /// commands that are not one.
    pub(super) fn arrange_command(&mut self, id: CommandId) -> bool {
        let Some(action) = Action::of(id) else {
            return false;
        };
        let ids = self.editor.selection.ids().to_vec();
        // Text that hugs its words is given the box it is drawn in first,
        // in the same step, so that layers line up by the words they show.
        let settle = self.editor.settle_edits(&ids, false);
        let mut working = (**self.editor.document()).clone();
        if let Err(error) = working.apply(&settle) {
            self.toasts.push(Toast::error(error.problem.to_string()));
            return true;
        }
        match action.edits(&working, &ids) {
            // Lined up already: nothing to change, so no undo step either.
            Ok(edits) if edits.is_empty() => {}
            Ok(edits) => {
                self.apply_or_toast(id.name(), &[settle, edits].concat());
            }
            Err(error) => self
                .toasts
                .push(Toast::warning(sentence(&error.to_string()))),
        }
        true
    }
}

/// Says why the Arrange commands cannot run when nothing is selected, for
/// the tooltips of their greyed-out lines until the selection says more
/// (see [`enable_arrange_commands`]).
pub(super) fn explain_arrange_commands(registry: &mut CommandRegistry) {
    for id in ARRANGE_COMMANDS {
        if let Some(action) = Action::of(id) {
            registry.set_disabled_reason(id, Some(default_reason(action).to_owned()));
        }
    }
}

/// Enables the Arrange commands that can run on the selection, says why
/// the others cannot, and gives the others a tooltip that says what they
/// do (`animating` is the Animate tab being the editing mode).
pub(super) fn enable_arrange_commands(
    registry: &mut CommandRegistry,
    editor: &Editor,
    animating: bool,
) {
    let document = editor.document();
    let ids = editor.selection.ids();
    let several = ids.len() > 1;
    let some_locked = ids
        .iter()
        .any(|id| crate::editor::selection::is_held(document, id));
    // The three rules are asked once each, not once for each command.
    let verdicts = [Arrange::Align, Arrange::Distribute, Arrange::TidyUp]
        .map(|what| (what, build::check_arrange(document, ids, what)));
    for id in ARRANGE_COMMANDS {
        let Some(action) = Action::of(id) else {
            continue;
        };
        let verdict = &verdicts
            .iter()
            .find(|(what, _)| *what == action.arrange())
            .expect("every rule was asked")
            .1;
        registry.set_enabled(id, verdict.is_ok());
        let reason = match verdict {
            Ok(()) => default_reason(action),
            Err(error) => reason(action, error, some_locked),
        };
        registry.set_disabled_reason(id, Some(reason.to_owned()));
        registry.set_hint(id, hint(id, several, animating));
    }
}

/// Words for what each command does, in the Design tab and the menus, for
/// the tooltip of a line that can run. `several` says that more than one
/// layer is selected, which line up on each other; one lines up in its
/// scene or group. In the Animate tab (`animating`) it adds that the
/// command changes the layers at rest and adds no action.
pub(super) fn hint(id: CommandId, several: bool, animating: bool) -> Option<String> {
    let action = Action::of(id)?;
    let what = match (action, several) {
        (Action::Align(Align::Left), false) => {
            "Move the layer to the left edge of its scene or group."
        }
        (Action::Align(Align::Left), true) => "Line the layers up on the left-most edge.",
        (Action::Align(Align::HorizontalCenter), false) => {
            "Center the layer across its scene or group."
        }
        (Action::Align(Align::HorizontalCenter), true) => {
            "Line the layers up on one center, from left to right."
        }
        (Action::Align(Align::Right), false) => {
            "Move the layer to the right edge of its scene or group."
        }
        (Action::Align(Align::Right), true) => "Line the layers up on the right-most edge.",
        (Action::Align(Align::Top), false) => "Move the layer to the top of its scene or group.",
        (Action::Align(Align::Top), true) => "Line the layers up on the top-most edge.",
        (Action::Align(Align::VerticalCenter), false) => {
            "Center the layer down its scene or group."
        }
        (Action::Align(Align::VerticalCenter), true) => {
            "Line the layers up on one center, from top to bottom."
        }
        (Action::Align(Align::Bottom), false) => {
            "Move the layer to the bottom of its scene or group."
        }
        (Action::Align(Align::Bottom), true) => "Line the layers up on the bottom-most edge.",
        (Action::Distribute(Axis::Horizontal), _) => {
            "Make the gaps between the layers equal, from left to right. The outer two stay put."
        }
        (Action::Distribute(Axis::Vertical), _) => {
            "Make the gaps between the layers equal, from top to bottom. The outer two stay put."
        }
        (Action::TidyUp, _) => "Arrange the layers in an even grid, with equal space between them.",
    };
    Some(if animating {
        format!("{what} {AT_REST}")
    } else {
        what.to_owned()
    })
}

/// What the tooltips say in the Animate tab, where a change of place could
/// be taken for an action.
const AT_REST: &str =
    "In the Animate tab this changes the layers at rest. It does not add an action.";

/// Why `action` cannot run, when nothing says more.
fn default_reason(action: Action) -> &'static str {
    match action.arrange() {
        Arrange::Align => "Select layers to line up.",
        Arrange::Distribute => "Select three or more layers to space out.",
        Arrange::TidyUp => "Select two or more layers to tidy up.",
    }
}

/// Why `action` cannot run on the selection, which `error` says.
/// `some_locked` says that a selected layer is locked, which does not count
/// toward the few that spacing out and tidying up need.
fn reason(action: Action, error: &build::BuildError, some_locked: bool) -> &'static str {
    use build::BuildError;
    match (error, action.arrange(), some_locked) {
        (BuildError::Artboard(..), ..) => "Scenes can't be lined up. Select layers.",
        (BuildError::DifferentArtboards, ..) => "Select layers from one scene.",
        (BuildError::Locked(_), ..) => "Unlock the layers to move them.",
        (BuildError::TooFew { .. }, Arrange::Distribute, true) => {
            "Select three or more layers that are not locked."
        }
        (BuildError::TooFew { .. }, Arrange::TidyUp, true) => {
            "Select two or more layers that are not locked."
        }
        _ => default_reason(action),
    }
}

#[cfg(test)]
mod tests {
    use moshionly_core::io;

    use super::*;

    /// An editor on a scene with a row of four layers, one locked, and a
    /// second scene.
    fn editor() -> Editor {
        let document = io::parse(
            r##"{"format":"moshionly","version":1,"name":"Test","nodes":[
            {"id":"ab","parent":null,"index":"a0","type":"artboard","width":1000,"height":600},
            {"id":"ab2","parent":null,"index":"a1","type":"artboard","x":1200,"width":1000,"height":600},
            {"id":"a","parent":"ab","index":"a0","type":"rect","x":0,"y":10,"width":100,"height":60},
            {"id":"b","parent":"ab","index":"a1","type":"rect","x":130,"y":10,"width":50,"height":60},
            {"id":"c","parent":"ab","index":"a2","type":"rect","x":400,"y":10,"width":100,"height":60,
             "locked":true},
            {"id":"d","parent":"ab","index":"a3","type":"rect","x":700,"y":10,"width":100,"height":60},
            {"id":"e","parent":"ab2","index":"a0","type":"rect","x":0,"y":10,"width":100,"height":60}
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

    /// Whether each command is on for `ids`, and what it says if not.
    fn enabled(editor: &mut Editor, ids: &[&str]) -> Vec<(CommandId, Result<(), String>)> {
        editor.selection.set(ids.iter().map(|id| NodeId::from(*id)));
        let mut registry = CommandRegistry::new();
        enable_arrange_commands(&mut registry, editor, false);
        ARRANGE_COMMANDS
            .into_iter()
            .map(|id| {
                let state = if registry.is_enabled(id) {
                    Ok(())
                } else {
                    let enabled = registry.disabled_reason(id);
                    Err(enabled.unwrap_or("no reason").to_owned())
                };
                (id, state)
            })
            .collect()
    }

    fn on(states: &[(CommandId, Result<(), String>)], id: CommandId) -> bool {
        states
            .iter()
            .any(|(other, state)| *other == id && state.is_ok())
    }

    #[test]
    fn nothing_selected_runs_no_arrange_command_and_says_what_to_select() {
        let mut editor = editor();
        for (id, state) in enabled(&mut editor, &[]) {
            let reason = state.expect_err("nothing to arrange");
            assert!(reason.starts_with("Select"), "{id:?}: {reason}");
        }
    }

    #[test]
    fn how_many_layers_each_command_needs_decides_whether_it_runs() {
        let mut editor = editor();
        let one = enabled(&mut editor, &["a"]);
        assert!(on(&one, CommandId::AlignLeft));
        assert!(!on(&one, CommandId::TidyUp));
        assert!(!on(&one, CommandId::DistributeHorizontal));
        // With nothing locked, what is missing is more layers.
        let said = |id| {
            one.iter()
                .find(|(other, _)| *other == id)
                .unwrap()
                .1
                .clone()
        };
        assert_eq!(
            said(CommandId::DistributeHorizontal).unwrap_err(),
            "Select three or more layers to space out."
        );
        assert_eq!(
            said(CommandId::TidyUp).unwrap_err(),
            "Select two or more layers to tidy up."
        );
        let two = enabled(&mut editor, &["a", "b"]);
        assert!(on(&two, CommandId::TidyUp));
        assert!(!on(&two, CommandId::DistributeVertical));
        let three = enabled(&mut editor, &["a", "b", "d"]);
        assert!(ARRANGE_COMMANDS.iter().all(|id| on(&three, *id)));
    }

    #[test]
    fn locked_layers_do_not_count_toward_the_few_a_command_needs() {
        let mut editor = editor();
        // Three layers, one locked: align can run, distribute cannot.
        let states = enabled(&mut editor, &["a", "b", "c"]);
        assert!(on(&states, CommandId::AlignLeft));
        let (_, distribute) = states
            .iter()
            .find(|(id, _)| *id == CommandId::DistributeHorizontal)
            .unwrap();
        assert_eq!(
            distribute.as_ref().unwrap_err(),
            "Select three or more layers that are not locked."
        );
        // Only a locked layer: nothing can move.
        let states = enabled(&mut editor, &["c"]);
        let (_, align) = states
            .iter()
            .find(|(id, _)| *id == CommandId::AlignTop)
            .unwrap();
        assert_eq!(
            align.as_ref().unwrap_err(),
            "Unlock the layers to move them."
        );
    }

    #[test]
    fn scenes_and_layers_of_two_scenes_cannot_be_lined_up_and_it_says_so() {
        let mut editor = editor();
        let states = enabled(&mut editor, &["ab", "ab2"]);
        let (_, state) = &states[0];
        assert_eq!(
            state.as_ref().unwrap_err(),
            "Scenes can't be lined up. Select layers."
        );
        let states = enabled(&mut editor, &["a", "e"]);
        let (_, state) = &states[0];
        assert_eq!(state.as_ref().unwrap_err(), "Select layers from one scene.");
    }

    #[test]
    fn the_hint_in_the_animate_tab_says_it_adds_no_action() {
        for id in ARRANGE_COMMANDS {
            let design = hint(id, true, false).unwrap();
            let animate = hint(id, true, true).unwrap();
            assert!(!design.contains("action"), "{id:?}: {design}");
            assert!(animate.starts_with(&design), "{id:?}");
            assert!(animate.contains("changes the layers at rest"), "{id:?}");
            assert!(animate.ends_with("It does not add an action."), "{id:?}");
        }
        assert_eq!(hint(CommandId::Copy, true, true), None);
    }

    #[test]
    fn one_layer_is_lined_up_in_its_scene_and_several_on_each_other() {
        let one = hint(CommandId::AlignLeft, false, false).unwrap();
        let several = hint(CommandId::AlignLeft, true, false).unwrap();
        assert!(one.contains("scene or group"), "{one}");
        assert!(several.contains("left-most"), "{several}");
    }
}
