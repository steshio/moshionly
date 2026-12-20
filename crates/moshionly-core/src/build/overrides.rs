//! Changing the layers of a component through one of its instances, and
//! undoing such changes: the edits behind "this label is different in this
//! copy" and "reset changes".

use std::collections::BTreeMap;

use serde_json::{Map, Value};

use super::{BuildError, existing};
use crate::document::Document;
use crate::edit::{Edit, patched};
use crate::id::NodeId;
use crate::model::{LayerOverride, Node, NodeData, OverrideProperty};

/// Whether `id` is a layer inside the component `main`, at any depth.
fn inside(document: &Document, main: &NodeId, id: &NodeId) -> bool {
    id != main && document.is_ancestor(main, id)
}

/// A layer's data as an instance shows it at rest. A fill nobody can see
/// and a stroke with no width are no fill and no stroke, as they are in the
/// picture.
fn shown(data: &NodeData) -> NodeData {
    let mut data = data.clone();
    if let Some(fill) = data.fill_mut()
        && fill
            .as_ref()
            .is_some_and(|paint| paint.as_solid().is_some_and(|color| color.a == 0))
    {
        *fill = None;
    }
    if let Some(stroke) = data.stroke_mut()
        && stroke.as_ref().is_some_and(|stroke| stroke.width <= 0.0)
    {
        *stroke = None;
    }
    data
}

/// A layer of the component `instance` shows, as that instance shows it at
/// rest: the layer with what the instance overrides laid over it. A fill
/// nobody can see and a stroke with no width read as none. `None` when
/// `instance` is not an instance, or `layer` is not a layer inside its
/// component.
pub fn layer_as_shown(document: &Document, instance: &NodeId, layer: &NodeId) -> Option<Node> {
    let held = match &document.get(instance)?.data {
        NodeData::Instance(held) => held,
        _ => return None,
    };
    if !inside(document, &held.component, layer) {
        return None;
    }
    let mut shown_layer = document.get(layer)?.clone();
    if let Some(change) = held.overrides.get(layer) {
        change.apply_to(&mut shown_layer.data);
    }
    shown_layer.data = shown(&shown_layer.data);
    Some(shown_layer)
}

/// Edits that make changes to layers inside the component `instance` shows,
/// as that instance shows them, changes of the instance's overrides.
///
/// `edits` are meant for the layers as the instance draws them: the layers
/// of the component with what the instance overrides laid over them. An
/// update of such a layer is applied to that, and the overrides that make
/// the instance show the result replace those of the layer. A property that
/// is changed back to what the component has stops being overridden. The
/// other edits are returned as they are.
///
/// Only the properties an instance can override (text, font, fill, stroke,
/// opacity, visibility, an image's source) can be changed this way; the
/// rest belongs to the component.
pub fn through_instance(
    document: &Document,
    instance: &NodeId,
    edits: &[Edit],
) -> Result<Vec<Edit>, BuildError> {
    let node = existing(document, instance)?;
    let NodeData::Instance(held) = &node.data else {
        return Err(BuildError::NoOverrides(node.label()));
    };
    let main = existing(document, &held.component)?;
    let mut changed: BTreeMap<NodeId, Node> = BTreeMap::new();
    let mut kept = Vec::new();
    for edit in edits {
        match edit {
            Edit::Update { id, patch } if inside(document, &main.id, id) => {
                let current = match changed.get(id) {
                    Some(current) => current.clone(),
                    None => {
                        let mut layer = existing(document, id)?.clone();
                        if let Some(change) = held.overrides.get(id) {
                            change.apply_to(&mut layer.data);
                        }
                        layer
                    }
                };
                let after = patched(&current, patch)
                    .map_err(|problem| BuildError::CannotOverride(problem.message))?;
                changed.insert(id.clone(), after);
            }
            other => kept.push(other.clone()),
        }
    }
    let mut cleared = Vec::new();
    let mut set = Map::new();
    for (id, after) in changed {
        let layer = existing(document, &id)?;
        let (was, now) = (shown(&layer.data), shown(&after.data));
        let found = LayerOverride::between(&was, &now);
        // Whatever is not overridable has to be what the component has.
        let mut expected = was.clone();
        found.apply_to(&mut expected);
        if shown(&expected) != now {
            let mut wanted = after.clone();
            wanted.data = expected;
            let field = first_difference(&wanted, &after);
            return Err(BuildError::CannotOverride(format!(
                "{}: \"{field}\" is a property of the main component, so it cannot be changed in \
                 a copy of it. A copy can change text, font, fill, stroke, opacity, visibility \
                 and an image's source; change the rest in the main component, or detach the copy.",
                layer.label()
            )));
        }
        if held.overrides.contains_key(&id) {
            cleared.push(id.clone());
        }
        if !found.is_empty() {
            set.insert(
                id.to_string(),
                serde_json::to_value(&found).unwrap_or(Value::Null),
            );
        }
    }
    // A merge patch merges objects, so what a layer overrode before is
    // cleared first, and the new overrides are set whole.
    if !cleared.is_empty() {
        kept.push(super::component::clear_overrides(instance, &cleared));
    }
    if !set.is_empty() {
        kept.push(Edit::set(instance, "overrides", Value::Object(set)));
    }
    Ok(kept)
}

/// The name of the first field in which two nodes differ, for messages.
fn first_difference(a: &Node, b: &Node) -> String {
    let (Value::Object(a), Value::Object(b)) = (a.to_value(), b.to_value()) else {
        return "value".to_owned();
    };
    let mut names: Vec<&String> = a.keys().chain(b.keys()).collect();
    names.sort();
    names.dedup();
    names
        .into_iter()
        .find(|name| a.get(*name) != b.get(*name))
        .cloned()
        .unwrap_or_else(|| "value".to_owned())
}

/// What a reset takes away.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reset {
    /// Every override of the instance.
    Instance,
    /// Every override of one layer of the component.
    Layer(NodeId),
    /// One property of one layer of the component.
    Property(NodeId, OverrideProperty),
}

/// Edits that take away overrides of `instance`, so that what they changed
/// follows the main component again. No edits when nothing is overridden
/// there.
pub fn reset_overrides(
    document: &Document,
    instance: &NodeId,
    reset: &Reset,
) -> Result<Vec<Edit>, BuildError> {
    let node = existing(document, instance)?;
    let NodeData::Instance(held) = &node.data else {
        return Err(BuildError::NoOverrides(node.label()));
    };
    Ok(match reset {
        Reset::Instance if held.overrides.is_empty() => Vec::new(),
        Reset::Instance => vec![Edit::set(instance, "overrides", Value::Null)],
        Reset::Layer(layer) if !held.overrides.contains_key(layer) => Vec::new(),
        Reset::Layer(layer) => vec![super::component::clear_overrides(
            instance,
            std::slice::from_ref(layer),
        )],
        Reset::Property(layer, property) => {
            let Some(change) = held.overrides.get(layer).filter(|c| c.has(*property)) else {
                return Ok(Vec::new());
            };
            let mut change = change.clone();
            change.reset(*property);
            let cleared = super::component::clear_overrides(instance, std::slice::from_ref(layer));
            if change.is_empty() {
                vec![cleared]
            } else {
                let value = serde_json::to_value(&change).unwrap_or(Value::Null);
                let mut set = Map::new();
                set.insert(layer.to_string(), value);
                vec![
                    cleared,
                    Edit::set(instance, "overrides", Value::Object(set)),
                ]
            }
        }
    })
}

#[cfg(test)]
mod tests;
