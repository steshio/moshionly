//! The number keys that set the opacity of the selected layers, as in
//! Figma: 1 to 9 are 10% to 90% and 0 is 100%. Two keys pressed one right
//! after the other make the two digits of a percentage: 1 then 5 is 15%,
//! 0 then 5 is 5%.
//!
//! Each key press is one undo step, named as the Design tab's opacity field
//! names its own ("Change opacity"). While a copy of a component is gone
//! into, the change is made to that copy only, as the Design tab does. The
//! keys never act while something is being typed into (see
//! [`Keyboard`](crate::commands::Keyboard)). In the Animate tab they change
//! the opacity at rest and add no action, which the tooltips say.

use moshionly_core::{NodeId, NodeType};

use super::{Shell, files::sentence};
use crate::{
    commands::{CommandId, CommandRegistry},
    editor::{Editor, inspect::set_all},
    widgets::Toast,
};

/// How long after a number key another one still counts as the second digit
/// of the same percentage, in seconds.
const SECOND_DIGIT_WITHIN: f64 = 0.5;

/// Every opacity command.
const OPACITY_COMMANDS: [CommandId; 10] = [
    CommandId::Opacity10,
    CommandId::Opacity20,
    CommandId::Opacity30,
    CommandId::Opacity40,
    CommandId::Opacity50,
    CommandId::Opacity60,
    CommandId::Opacity70,
    CommandId::Opacity80,
    CommandId::Opacity90,
    CommandId::Opacity100,
];

/// Said while the Animate tab shows, where a change of opacity could be
/// taken for an action.
const AT_REST: &str =
    "In the Animate tab this changes the opacity at rest. It does not add an action.";

/// The percentage the number key `digit` makes: with no key pressed just
/// before (`first`) 1 to 9 are tens and 0 is 100%; after one they are the
/// two digits, so 1 then 5 is 15 and 0 then 5 is 5.
pub(super) fn percent(first: Option<u8>, digit: u8) -> u8 {
    match first {
        Some(first) => first * 10 + digit,
        None if digit == 0 => 100,
        None => digit * 10,
    }
}

impl Shell {
    /// Carries out an opacity command on the selected layers. Returns false
    /// for commands that are not one.
    pub(super) fn opacity_command(&mut self, id: CommandId) -> bool {
        let Some(digit) = id.opacity_digit() else {
            return false;
        };
        // A second key right after the first finishes the percentage; the
        // key after that starts a new one.
        let first = self
            .opacity_key
            .take()
            .filter(|(_, at)| self.now - at <= SECOND_DIGIT_WITHIN)
            .map(|(first, _)| first);
        if first.is_none() {
            self.opacity_key = Some((digit, self.now));
        }
        let percent = percent(first, digit);
        let ids = opacity_targets(&self.editor);
        let edits = set_all(&ids, "opacity", f64::from(percent));
        if let Err(error) = self.editor.apply_in_copy("Change opacity", &edits) {
            self.toasts
                .push(Toast::error(sentence(&error.problem.to_string())));
        }
        true
    }
}

/// The selected layers that have an opacity: not scenes, which have none.
fn opacity_targets(editor: &Editor) -> Vec<NodeId> {
    let document = editor.document();
    editor
        .selection
        .ids()
        .iter()
        .filter(|id| {
            document.get(id).is_some_and(|node| {
                node.node_type() != NodeType::Artboard && node.layer().is_some()
            })
        })
        .cloned()
        .collect()
}

/// Says why the opacity commands cannot run until the selection says more.
pub(super) fn explain_opacity_commands(registry: &mut CommandRegistry) {
    for id in OPACITY_COMMANDS {
        registry.set_disabled_reason(id, Some("Select a layer to change its opacity.".to_owned()));
    }
}

/// Enables the opacity commands when a layer that has an opacity is
/// selected, and in the Animate tab (`animating`) says what they do there.
pub(super) fn enable_opacity_commands(
    registry: &mut CommandRegistry,
    editor: &Editor,
    animating: bool,
) {
    let any = !opacity_targets(editor).is_empty();
    for id in OPACITY_COMMANDS {
        registry.set_enabled(id, any);
        registry.set_hint(id, animating.then(|| AT_REST.to_owned()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_key_is_tens_and_zero_is_everything() {
        let tens: Vec<u8> = (1..=9).map(|digit| percent(None, digit)).collect();
        assert_eq!(tens, [10, 20, 30, 40, 50, 60, 70, 80, 90]);
        assert_eq!(percent(None, 0), 100);
    }

    #[test]
    fn two_keys_in_a_row_are_the_two_digits() {
        assert_eq!(percent(Some(1), 5), 15);
        assert_eq!(percent(Some(2), 5), 25);
        assert_eq!(percent(Some(9), 9), 99);
        assert_eq!(percent(Some(1), 0), 10);
        // A zero first is a zero tens: 0 then 5 is 5%, and 0 then 0 is none.
        assert_eq!(percent(Some(0), 5), 5);
        assert_eq!(percent(Some(0), 0), 0);
    }

    #[test]
    fn every_opacity_command_is_listed() {
        let digits: Vec<Option<u8>> = OPACITY_COMMANDS
            .iter()
            .map(|id| id.opacity_digit())
            .collect();
        assert_eq!(digits.len(), 10);
        assert!(digits.iter().all(Option::is_some));
        let all = CommandId::ALL
            .iter()
            .filter(|id| id.opacity_digit().is_some())
            .count();
        assert_eq!(all, OPACITY_COMMANDS.len());
    }
}
