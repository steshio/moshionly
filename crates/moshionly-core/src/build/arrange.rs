//! Lining layers up: align, distribute and tidy up.
//!
//! These rules are shared by the editor's commands and the agents'
//! `apply_edits` operations, so that both line layers up the same way.
//!
//! Layers are lined up by the box a person sees: the upright box around the
//! layer as it is drawn at rest, with its own turn and scale and those of
//! the groups around it, in the coordinates of the scene (see
//! [`Document::world_bounds`]). A turned layer is therefore lined up by its
//! corners, not by the box it was turned from.
//!
//! What moves is the layer's `x` and `y` in its own parent. A layer inside
//! a turned or scaled group is moved by the amount that makes it move the
//! right way on the scene, so layers in different groups each move in
//! their own group's space and still end up on one line.
//!
//! Layers inside another listed layer move with it and take no part of
//! their own. Locked layers, and layers inside a locked group, are never
//! moved. They still count as part of the box that [`align`] lines up on
//! (something locked can be what the others line up with), but
//! [`distribute`] and [`tidy_up`] leave them out altogether.

use std::collections::HashSet;

use serde_json::{Map, Value};

use super::{BuildError, in_tree_order, into_parent, layer_of, scene_label, top_level};
use crate::document::Document;
use crate::edit::Edit;
use crate::geometry::{Point, Rect};
use crate::id::NodeId;
use crate::model::{Node, NodeType};

/// Where layers line up.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Align {
    /// Their left edges.
    Left,
    /// Their middles, from left to right: the centres line up on one
    /// vertical line.
    HorizontalCenter,
    /// Their right edges.
    Right,
    /// Their top edges.
    Top,
    /// Their middles, from top to bottom: the centres line up on one
    /// horizontal line.
    VerticalCenter,
    /// Their bottom edges.
    Bottom,
}

/// The three ways of lining layers up, for asking whether a selection is
/// fit for one (see [`check_arrange`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Arrange {
    /// [`align`].
    Align,
    /// [`distribute`].
    Distribute,
    /// [`tidy_up`].
    TidyUp,
}

impl Arrange {
    /// The fewest layers that can move for it to have something to do.
    pub fn fewest(self) -> usize {
        match self {
            Arrange::Align => 1,
            Arrange::TidyUp => 2,
            Arrange::Distribute => 3,
        }
    }

    /// What is done to a scene that is refused: "aligned".
    fn done(self) -> &'static str {
        match self {
            Arrange::Align => "aligned",
            Arrange::Distribute => "distributed",
            Arrange::TidyUp => "tidied up",
        }
    }

    /// What it is called in a message: "aligning".
    fn doing(self) -> &'static str {
        match self {
            Arrange::Align => "aligning",
            Arrange::Distribute => "distributing",
            Arrange::TidyUp => "tidying up",
        }
    }
}

/// Whether the layers `ids` can be lined up the way `what` says, without
/// working out where they would go: the answer to "why is this greyed
/// out?". [`align`], [`distribute`] and [`tidy_up`] fail in the same ways.
///
/// - Nothing listed: [`BuildError::Empty`].
/// - A scene, or something that is not a layer: [`BuildError::Artboard`],
///   [`BuildError::NotALayer`].
/// - Layers of several scenes: [`BuildError::DifferentArtboards`].
/// - Everything locked: [`BuildError::Locked`].
/// - Too few that can move for the arrangement: [`BuildError::TooFew`].
pub fn check_arrange(document: &Document, ids: &[NodeId], what: Arrange) -> Result<(), BuildError> {
    participants(document, ids, what).map(|_| ())
}

/// Edits that line the layers up on their left edges, centres, right edges,
/// top edges, middles or bottom edges.
///
/// Several layers line up on the box around all of them. One layer lines up
/// inside its parent, a group or the scene: on its left edge, its middle or
/// its right edge, and so on.
///
/// Returns no edits when every layer is lined up already.
pub fn align(document: &Document, ids: &[NodeId], how: Align) -> Result<Vec<Edit>, BuildError> {
    let parts = participants(document, ids, Arrange::Align)?;
    let mut moves: Vec<(&Node, Point)> = Vec::new();
    if let [only] = parts.as_slice() {
        // Inside its parent, in the parent's own coordinates: no matter
        // how the parent is turned, "left" is the parent's left.
        if let (Some(layer), Some(parent)) = (
            only.node.layer(),
            only.node.parent.as_ref().and_then(|id| document.get(id)),
        ) && let Some(parent) = parent.layer()
        {
            let size = Rect::new(0.0, 0.0, layer.width, layer.height);
            let own = layer.transform().bounds_of(&size);
            let within = Rect::new(0.0, 0.0, parent.width, parent.height);
            moves.push((only.node, shift_to(how, &own, &within)));
        }
    } else {
        let boxes: Vec<Rect> = parts.iter().map(|part| world_box(document, part)).collect();
        let all = boxes
            .iter()
            .skip(1)
            .fold(boxes[0], |sum, rect| sum.union(rect));
        for (part, rect) in parts.iter().zip(&boxes) {
            if !part.held {
                let on_scene = shift_to(how, rect, &all);
                moves.push((part.node, in_parent(document, part.node, on_scene)));
            }
        }
    }
    Ok(move_edits(&moves))
}

/// A layer that takes part, and whether it stays where it is.
struct Part<'a> {
    node: &'a Node,
    /// Locked, or inside a locked group.
    held: bool,
}

/// The layers that take part when `ids` are lined up: the listed layers
/// that are not inside another listed one, back to front, or the reason
/// they cannot be lined up.
fn participants<'a>(
    document: &'a Document,
    ids: &'a [NodeId],
    what: Arrange,
) -> Result<Vec<Part<'a>>, BuildError> {
    let ids = in_tree_order(document, top_level(document, ids));
    if ids.is_empty() {
        return Err(BuildError::Empty);
    }
    let mut scenes = HashSet::new();
    let mut parts = Vec::with_capacity(ids.len());
    for id in ids {
        let node = layer_of(document, id)?;
        if node.node_type() == NodeType::Artboard {
            return Err(BuildError::Artboard(scene_label(node), what.done()));
        }
        scenes.insert(document.artboard_of(id).map(|scene| &scene.id));
        parts.push(Part {
            node,
            held: is_held(document, node),
        });
    }
    if scenes.len() > 1 {
        return Err(BuildError::DifferentArtboards);
    }
    let movable = parts.iter().filter(|part| !part.held).count();
    if movable == 0 {
        return Err(BuildError::Locked(match parts.as_slice() {
            [only] => format!("{} is locked", only.node.label()),
            _ => "every one of the layers is locked".to_owned(),
        }));
    }
    if movable < what.fewest() {
        return Err(BuildError::TooFew {
            action: what.doing(),
            needed: what.fewest(),
            found: movable,
        });
    }
    Ok(parts)
}

/// Whether a layer stays where it is: it is locked, or a group above it is.
/// A scene's lock holds only the scene.
fn is_held(document: &Document, node: &Node) -> bool {
    let locked = |node: &Node| node.layer().is_some_and(|layer| layer.locked);
    locked(node)
        || document
            .ancestors(&node.id)
            .filter(|above| above.node_type() != NodeType::Artboard)
            .any(locked)
}

/// The box around a layer as drawn, in the coordinates of its scene.
fn world_box(document: &Document, part: &Part<'_>) -> Rect {
    document.world_bounds(&part.node.id).unwrap_or_default()
}

/// How far `rect` moves, along the axis that `how` is about, to line up
/// with `target`.
fn shift_to(how: Align, rect: &Rect, target: &Rect) -> Point {
    match how {
        Align::Left => Point::new(target.x - rect.x, 0.0),
        Align::HorizontalCenter => Point::new(target.center().x - rect.center().x, 0.0),
        Align::Right => Point::new(target.right() - rect.right(), 0.0),
        Align::Top => Point::new(0.0, target.y - rect.y),
        Align::VerticalCenter => Point::new(0.0, target.center().y - rect.center().y),
        Align::Bottom => Point::new(0.0, target.bottom() - rect.bottom()),
    }
}

/// A move on the scene as the move of `node`'s `x` and `y` that makes it:
/// in its parent's coordinates, which may be turned or scaled.
fn in_parent(document: &Document, node: &Node, on_scene: Point) -> Point {
    match &node.parent {
        Some(parent) => into_parent(document, parent).apply_vector(on_scene),
        None => on_scene,
    }
}

/// The edits that move each layer by the amount beside it, in its parent's
/// coordinates. A layer keeps a hundredth of a pixel. One that has nothing
/// to move on an axis keeps its number as it is, and one that moves on
/// neither has no edit.
fn move_edits(moves: &[(&Node, Point)]) -> Vec<Edit> {
    let mut edits = Vec::new();
    for (node, by) in moves {
        let Some(layer) = node.layer() else {
            continue;
        };
        let mut patch = Map::new();
        for (field, now, by) in [("x", layer.x, by.x), ("y", layer.y, by.y)] {
            if by.abs() >= 0.005 {
                patch.insert(field.to_owned(), Value::from(hundredth(now + by)));
            }
        }
        if !patch.is_empty() {
            edits.push(Edit::update(&node.id, patch));
        }
    }
    edits
}

/// A number rounded to a hundredth, without a negative zero.
fn hundredth(value: f64) -> f64 {
    let rounded = (value * 100.0).round() / 100.0;
    if rounded == 0.0 { 0.0 } else { rounded }
}

#[cfg(test)]
mod tests;
