//! What a copy of a component changes on the layers of its main, as the
//! inspector shows it and takes it away.
//!
//! While a copy is gone into (see [`Selection::inside`](super::Selection::inside))
//! the selected layers are the main's, and the copy shows them with its
//! overrides laid over them. The inspector reads them that way
//! ([`Editor::inside_copy`]), edits to them are made to the copy's
//! overrides (see [`Editor::apply_in_copy`]), and a change comes off with a reset:
//! of one property, of the selected layers, or of the whole copy.

use moshionly_core::build::{self, Reset, layer_as_shown};
use moshionly_core::model::{LayerOverride, OverrideProperty};
use moshionly_core::{Node, NodeId, NodeType};

use super::Editor;
use super::describe::display_name;

/// The layers selected inside a copy of a component, as that copy shows
/// them.
#[derive(Clone, Debug, PartialEq)]
pub struct InsideCopy {
    /// The copy.
    pub instance: NodeId,
    /// The main component the copy shows.
    pub main: NodeId,
    /// The main's name, for saying where the layers are.
    pub main_name: String,
    /// The selected layers with what the copy overrides laid over them,
    /// in the order they are selected.
    pub layers: Vec<Node>,
    /// The properties the copy overrides on at least one of those layers,
    /// in the order the inspector lists them.
    pub changed: Vec<OverrideProperty>,
}

impl Editor {
    /// The selected layers as the copy being gone into shows them, with
    /// what it changes on them. `None` unless the selection is inside a
    /// copy.
    pub fn inside_copy(&self) -> Option<InsideCopy> {
        let instance = self.selection.inside()?.clone();
        let main = self.document.get(&instance)?.component()?.clone();
        let layers: Vec<Node> = self
            .selection
            .ids()
            .iter()
            .filter_map(|id| layer_as_shown(&self.document, &instance, id))
            .collect();
        let overrides = self.document.get(&instance)?.data.overrides()?;
        let changes: Vec<&LayerOverride> = layers
            .iter()
            .filter_map(|layer| overrides.get(&layer.id))
            .collect();
        let changed = OverrideProperty::ALL
            .into_iter()
            .filter(|property| changes.iter().any(|change| change.has(*property)))
            .collect();
        Some(InsideCopy {
            main_name: self
                .document
                .get(&main)
                .map(display_name)
                .unwrap_or_default(),
            instance,
            main,
            layers,
            changed,
        })
    }

    /// How many properties the selection has changed from its main: those
    /// of the selected layers while a copy is gone into, and otherwise
    /// those of the selected copies, over all the layers they change.
    pub fn changes_in_selection(&self) -> usize {
        let count = |instance: &NodeId, only: Option<&[NodeId]>| -> usize {
            self.document
                .get(instance)
                .and_then(|node| node.data.overrides())
                .map_or(0, |overrides| {
                    overrides
                        .iter()
                        .filter(|(layer, _)| only.is_none_or(|only| only.contains(layer)))
                        .map(|(_, change)| change.properties().len())
                        .sum()
                })
        };
        match self.selection.inside() {
            Some(instance) => count(instance, Some(self.selection.ids())),
            None => self
                .selection
                .ids()
                .iter()
                .filter(|id| {
                    self.document
                        .get(id)
                        .is_some_and(|node| node.node_type() == NodeType::Instance)
                })
                .map(|id| count(id, None))
                .sum(),
        }
    }

    /// Takes the copy's change to `property` off the selected layers, so
    /// that they follow their main again in it. One undo step. Returns
    /// whether anything was changed.
    pub fn reset_property(&mut self, property: OverrideProperty) -> Result<bool, String> {
        let Some(instance) = self.selection.inside().cloned() else {
            return Ok(false);
        };
        let resets: Vec<Reset> = self
            .selection
            .ids()
            .iter()
            .map(|layer| Reset::Property(layer.clone(), property))
            .collect();
        self.reset(
            &instance,
            &resets,
            &format!("Reset {}", property.label().to_lowercase()),
        )
    }

    /// Takes every change the copy made to the selected layers off them,
    /// or, with no copy gone into, every change the selected copies made.
    /// One undo step. Returns whether anything was changed.
    pub fn reset_changes(&mut self) -> Result<bool, String> {
        if let Some(instance) = self.selection.inside().cloned() {
            let resets: Vec<Reset> = self
                .selection
                .ids()
                .iter()
                .map(|layer| Reset::Layer(layer.clone()))
                .collect();
            return self.reset(&instance, &resets, "Reset changes");
        }
        let copies: Vec<NodeId> = self
            .selection
            .ids()
            .iter()
            .filter(|id| {
                self.document
                    .get(id)
                    .is_some_and(|node| node.node_type() == NodeType::Instance)
            })
            .cloned()
            .collect();
        let mut edits = Vec::new();
        for copy in &copies {
            edits.extend(
                build::reset_overrides(&self.document, copy, &Reset::Instance)
                    .map_err(|error| error.to_string())?,
            );
        }
        self.apply_resets("Reset all changes", &edits)
    }

    /// Edits that take `resets` off `instance`, applied as one step.
    fn reset(
        &mut self,
        instance: &NodeId,
        resets: &[Reset],
        summary: &str,
    ) -> Result<bool, String> {
        let mut edits = Vec::new();
        for reset in resets {
            edits.extend(
                build::reset_overrides(&self.document, instance, reset)
                    .map_err(|error| error.to_string())?,
            );
        }
        self.apply_resets(summary, &edits)
    }

    fn apply_resets(
        &mut self,
        summary: &str,
        edits: &[moshionly_core::Edit],
    ) -> Result<bool, String> {
        self.apply(summary, edits)
            .map_err(|error| error.problem.message)
    }
}

#[cfg(test)]
mod tests {
    use moshionly_core::Edit;
    use serde_json::json;

    use super::super::view::tests::editor_with_a_copy;
    use super::*;

    fn id(text: &str) -> NodeId {
        NodeId::from(text)
    }

    /// The editor of a card with a copy, which has said "Sell", hidden the
    /// bar and made the title see-through, the copy gone into with the
    /// title selected.
    fn changed_copy() -> Editor {
        let mut editor = editor_with_a_copy();
        editor.selection.select_inside(id("copy"), [id("title")]);
        editor
            .apply_in_copy(
                "Change text",
                &[
                    Edit::set("title", "content", "Sell"),
                    Edit::set("title", "opacity", 50.0),
                    Edit::set("bar", "hidden", true),
                ],
            )
            .unwrap();
        editor
    }

    fn overrides(editor: &Editor) -> serde_json::Value {
        serde_json::to_value(
            editor
                .document()
                .get(&id("copy"))
                .unwrap()
                .data
                .overrides()
                .unwrap(),
        )
        .unwrap()
    }

    #[test]
    fn edits_to_the_layers_of_the_main_become_the_overrides_of_the_copy() {
        let editor = changed_copy();
        assert_eq!(
            overrides(&editor),
            json!({
                "title": { "content": "Sell", "opacity": 50.0 },
                "bar": { "hidden": true },
            })
        );
        // The main is as it was.
        let main = editor.document().get(&id("title")).unwrap();
        assert_eq!(display_name(main), "Buy");
        assert_eq!(main.layer().unwrap().opacity, 100.0);
    }

    #[test]
    fn the_inspector_reads_the_layers_as_the_copy_shows_them() {
        let editor = changed_copy();
        let inside = editor.inside_copy().unwrap();
        assert_eq!(inside.instance, id("copy"));
        assert_eq!(inside.main, id("main"));
        assert_eq!(inside.main_name, "Card");
        let [title] = &inside.layers[..] else {
            panic!("one layer is selected")
        };
        assert_eq!(display_name(title), "Sell");
        assert_eq!(title.layer().unwrap().opacity, 50.0);
        assert_eq!(
            inside.changed,
            [OverrideProperty::Opacity, OverrideProperty::Content]
        );
        // Both layers together: the properties of either.
        let mut editor = editor;
        editor
            .selection
            .select_inside(id("copy"), [id("title"), id("bar")]);
        let both = editor.inside_copy().unwrap();
        assert_eq!(
            both.changed,
            [
                OverrideProperty::Visibility,
                OverrideProperty::Opacity,
                OverrideProperty::Content
            ]
        );
        // Outside a copy there is nothing to read.
        editor.selection.select(id("copy"));
        assert_eq!(editor.inside_copy(), None);
    }

    #[test]
    fn one_property_is_reset_on_the_selected_layers_and_nothing_else() {
        let mut editor = changed_copy();
        assert_eq!(editor.reset_property(OverrideProperty::Opacity), Ok(true));
        assert_eq!(
            overrides(&editor),
            json!({ "title": { "content": "Sell" }, "bar": { "hidden": true } })
        );
        // Nothing to reset: no step.
        assert_eq!(editor.reset_property(OverrideProperty::Opacity), Ok(false));
        assert_eq!(editor.undo_label().as_deref(), Some("Undo Reset opacity"));
        editor.undo().unwrap();
        assert_eq!(overrides(&editor)["title"]["opacity"], json!(50.0));
    }

    #[test]
    fn the_selected_layers_are_reset_but_not_the_others() {
        let mut editor = changed_copy();
        assert_eq!(editor.changes_in_selection(), 2);
        assert_eq!(editor.reset_changes(), Ok(true));
        assert_eq!(overrides(&editor), json!({ "bar": { "hidden": true } }));
        assert_eq!(editor.changes_in_selection(), 0);
        assert_eq!(editor.reset_changes(), Ok(false));
        assert_eq!(editor.undo_label().as_deref(), Some("Undo Reset changes"));
    }

    #[test]
    fn a_whole_copy_is_reset_from_outside_it() {
        let mut editor = changed_copy();
        editor.selection.select(id("copy"));
        assert_eq!(editor.changes_in_selection(), 3);
        assert_eq!(editor.reset_changes(), Ok(true));
        assert_eq!(overrides(&editor), json!({}));
        assert_eq!(
            editor.undo_label().as_deref(),
            Some("Undo Reset all changes")
        );
        // What is not a copy has nothing to reset.
        editor.selection.select(id("main"));
        assert_eq!(editor.changes_in_selection(), 0);
        assert_eq!(editor.reset_changes(), Ok(false));
    }

    #[test]
    fn a_copy_cannot_add_or_remove_the_layers_of_its_main() {
        let mut editor = changed_copy();
        let before = editor.document().clone();
        let error = editor
            .apply_in_copy("Delete", &[Edit::remove("bar")])
            .unwrap_err();
        assert!(error.problem.message.contains("main component"));
        assert_eq!(editor.document(), &before, "nothing changed");
        // Nor can it change the size or position of one.
        let error = editor
            .apply_in_copy("Move", &[Edit::set("title", "x", 40.0)])
            .unwrap_err();
        assert!(error.problem.message.contains("main component"));
        assert_eq!(editor.document(), &before);
        // The copy's own place is its own to change, even when it is gone
        // into.
        editor
            .apply_in_copy("Move", &[Edit::set("copy", "x", 520.0)])
            .unwrap();
    }

    #[test]
    fn what_is_not_asked_for_the_copy_changes_the_main_even_while_a_copy_is_gone_into() {
        let mut editor = editor_with_a_copy();
        editor
            .selection
            .select_inside(id("copy"), [id("title"), id("bar")]);
        // The Layers panel's eye, Replace fonts and Save as apply plainly.
        editor
            .apply(
                "Hide",
                &[
                    Edit::set("bar", "hidden", true),
                    Edit::set("title", "font_size", 30.0),
                ],
            )
            .unwrap();
        let bar = editor.document().get(&id("bar")).unwrap();
        assert!(bar.layer().unwrap().hidden, "the main's bar is hidden");
        assert_eq!(
            overrides(&editor),
            json!({}),
            "the copy keeps following the main"
        );
        // The same edit made for the copy is the copy's.
        editor
            .apply_in_copy("Show", &[Edit::set("bar", "hidden", false)])
            .unwrap();
        assert!(
            editor
                .document()
                .get(&id("bar"))
                .unwrap()
                .layer()
                .unwrap()
                .hidden
        );
        assert_eq!(overrides(&editor), json!({ "bar": { "hidden": false } }));
    }

    #[test]
    fn with_no_copy_gone_into_the_two_ways_of_applying_are_one() {
        let mut editor = editor_with_a_copy();
        editor.selection.select(id("bar"));
        editor
            .apply_in_copy("Hide", &[Edit::set("bar", "hidden", true)])
            .unwrap();
        assert!(
            editor
                .document()
                .get(&id("bar"))
                .unwrap()
                .layer()
                .unwrap()
                .hidden
        );
        assert!(!editor.apply_in_copy("Nothing", &[]).unwrap());
    }
}
