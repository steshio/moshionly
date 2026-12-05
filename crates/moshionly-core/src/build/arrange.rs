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

/// The direction layers are spread along.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Axis {
    /// From left to right.
    Horizontal,
    /// From top to bottom.
    Vertical,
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

/// Edits that make the gaps between layers equal along `axis`.
///
/// The outermost two stay where they are: the layer that starts first and
/// the layer that ends last. The layers between them are moved so that the
/// same space is left between each layer and the next, taken in the order
/// of their middles. When one layer is both the first and the last, because
/// it holds all the others, it stays and the others are spaced evenly
/// across it. When the layers overlap more than the room allows, the gap is
/// negative, and they overlap evenly.
///
/// Needs three or more layers that are not locked. Returns no edits when
/// the gaps are equal already.
pub fn distribute(
    document: &Document,
    ids: &[NodeId],
    axis: Axis,
) -> Result<Vec<Edit>, BuildError> {
    let parts = participants(document, ids, Arrange::Distribute)?;
    let mut row: Vec<(&Node, Rect)> = parts
        .iter()
        .filter(|part| !part.held)
        .map(|part| (part.node, world_box(document, part)))
        .collect();
    row.sort_by(|(_, a), (_, b)| {
        let (a, b) = (extent(a, axis), extent(b, axis));
        (a.0 + a.1)
            .total_cmp(&(b.0 + b.1))
            .then(a.0.total_cmp(&b.0))
    });
    // The layers are in the order of their middles, so a tie goes by place.
    let start = |at: usize| extent(&row[at].1, axis).0;
    let end = |at: usize| extent(&row[at].1, axis).1;
    let first = (0..row.len())
        .min_by(|&a, &b| start(a).total_cmp(&start(b)).then(a.cmp(&b)))
        .expect("three layers or more");
    let last = (0..row.len())
        .max_by(|&a, &b| end(a).total_cmp(&end(b)).then(a.cmp(&b)))
        .expect("three layers or more");
    let holding = first == last;
    let between: Vec<usize> = (0..row.len())
        .filter(|&at| at != first && at != last)
        .collect();
    let mut used: f64 = between.iter().map(|&at| end(at) - start(at)).sum();
    if !holding {
        used += (end(first) - start(first)) + (end(last) - start(last));
    }
    let gap = (end(last) - start(first) - used) / (between.len() + 1) as f64;

    let mut moves: Vec<(&Node, Point)> = Vec::new();
    let mut at = gap + if holding { start(first) } else { end(first) };
    for &index in &between {
        let (node, _) = &row[index];
        let along = at - start(index);
        let on_scene = match axis {
            Axis::Horizontal => Point::new(along, 0.0),
            Axis::Vertical => Point::new(0.0, along),
        };
        moves.push((node, in_parent(document, node, on_scene)));
        at += (end(index) - start(index)) + gap;
    }
    Ok(move_edits(&moves))
}

/// Edits that arrange layers into a grid with the same space between rows
/// and between columns.
///
/// Layers that sit on about the same line across make a row: one whose
/// middle is above the bottom of the row's first layer is in that row.
/// Each row is taken from left to right, and the layers in the same place
/// of their rows make a column. The grid starts at the top left of the box
/// around the layers; a column is as wide as its widest layer and a row as
/// tall as its tallest, layers sit at the top left of their cell, and the
/// space between cells is what the layers had between them on average,
/// rounded to whole pixels. A single row or a single column is spaced the
/// same way.
///
/// Needs two or more layers that are not locked. Returns no edits when the
/// layers are in the grid already.
pub fn tidy_up(document: &Document, ids: &[NodeId]) -> Result<Vec<Edit>, BuildError> {
    let parts = participants(document, ids, Arrange::TidyUp)?;
    let layers: Vec<(&Node, Rect)> = parts
        .iter()
        .filter(|part| !part.held)
        .map(|part| (part.node, world_box(document, part)))
        .collect();
    let boxes: Vec<Rect> = layers.iter().map(|(_, rect)| *rect).collect();
    let rows = rows_of(&boxes);

    // The space between layers: across within a row, down between rows.
    let across = average(
        rows.iter()
            .flat_map(|row| row.windows(2))
            .map(|pair| boxes[pair[1]].x - boxes[pair[0]].right()),
    );
    let top_of = |row: &Vec<usize>| {
        row.iter()
            .map(|&i| boxes[i].y)
            .fold(f64::INFINITY, f64::min)
    };
    let bottom_of = |row: &Vec<usize>| {
        row.iter()
            .map(|&i| boxes[i].bottom())
            .fold(f64::NEG_INFINITY, f64::max)
    };
    let down = average(
        rows.windows(2)
            .map(|pair| top_of(&pair[1]) - bottom_of(&pair[0])),
    );
    let (across, down) = match (across, down) {
        (Some(across), Some(down)) => (across, down),
        (Some(only), None) | (None, Some(only)) => (only, only),
        (None, None) => (0.0, 0.0),
    };
    let (across, down) = (whole(across.max(0.0)), whole(down.max(0.0)));

    // The cells: a column is as wide as its widest layer, a row as tall as
    // its tallest.
    let columns = rows.iter().map(Vec::len).max().unwrap_or(0);
    let mut widths = vec![0.0_f64; columns];
    for row in &rows {
        for (column, &i) in row.iter().enumerate() {
            widths[column] = widths[column].max(boxes[i].width);
        }
    }
    let all = boxes
        .iter()
        .skip(1)
        .fold(boxes[0], |sum, rect| sum.union(rect));
    let mut lefts = Vec::with_capacity(columns);
    let mut at = all.x;
    for width in &widths {
        lefts.push(at);
        at += width + across;
    }

    let mut moves: Vec<(&Node, Point)> = Vec::new();
    let mut top = all.y;
    for row in &rows {
        for (column, &i) in row.iter().enumerate() {
            let on_scene = Point::new(lefts[column] - boxes[i].x, top - boxes[i].y);
            moves.push((layers[i].0, in_parent(document, layers[i].0, on_scene)));
        }
        let height = row.iter().map(|&i| boxes[i].height).fold(0.0, f64::max);
        top += height + down;
    }
    Ok(move_edits(&moves))
}

/// The rows of a rough grid: the indices of `boxes`, each row from left to
/// right, the rows from top to bottom.
///
/// Boxes are taken from the one whose middle is highest. A box joins the
/// row being made when its middle is not below the bottom of the row's
/// first box, and starts the next row otherwise. Boxes that sit a little
/// off a line, as in a grid placed by eye, still land in the row of the
/// line; a staircase, which none of its steps shares a line with, comes
/// out as a column.
fn rows_of(boxes: &[Rect]) -> Vec<Vec<usize>> {
    let middle = |i: usize| boxes[i].center();
    let mut order: Vec<usize> = (0..boxes.len()).collect();
    order.sort_by(|&a, &b| {
        middle(a)
            .y
            .total_cmp(&middle(b).y)
            .then(middle(a).x.total_cmp(&middle(b).x))
    });
    let mut rows: Vec<Vec<usize>> = Vec::new();
    for i in order {
        match rows.last_mut() {
            Some(row) if middle(i).y <= boxes[row[0]].bottom() => row.push(i),
            _ => rows.push(vec![i]),
        }
    }
    for row in &mut rows {
        row.sort_by(|&a, &b| {
            middle(a)
                .x
                .total_cmp(&middle(b).x)
                .then(middle(a).y.total_cmp(&middle(b).y))
        });
    }
    rows
}

/// The mean of some numbers, or `None` for none.
fn average(values: impl Iterator<Item = f64>) -> Option<f64> {
    let (sum, count) = values.fold((0.0, 0_u32), |(sum, count), value| (sum + value, count + 1));
    (count > 0).then(|| sum / f64::from(count))
}

/// A number rounded to a whole one.
fn whole(value: f64) -> f64 {
    let rounded = value.round();
    if rounded == 0.0 { 0.0 } else { rounded }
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
    if ids.is_empty() {
        return Err(BuildError::Empty);
    }
    // Putting several in order looks at the whole document, which one
    // layer does not need: this is asked of every frame by the menus.
    let top = top_level(document, ids);
    let ids = if top.len() > 1 {
        in_tree_order(document, top)
    } else {
        top
    };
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
        return Err(BuildError::Locked(why_held(document, &parts)));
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
    is_locked(node) || locked_group_of(document, node).is_some()
}

/// Whether a layer is locked itself.
fn is_locked(node: &Node) -> bool {
    node.layer().is_some_and(|layer| layer.locked)
}

/// The nearest group above a layer that is locked, which holds the layer
/// even when the layer itself is not locked. A scene's lock holds only the
/// scene.
fn locked_group_of<'a>(document: &'a Document, node: &Node) -> Option<&'a Node> {
    document
        .ancestors(&node.id)
        .filter(|above| above.node_type() != NodeType::Artboard)
        .find(|above| is_locked(above))
}

/// Why none of `parts` can move, as a clause that starts a sentence: which
/// layer is locked, or which locked group it is inside.
fn why_held(document: &Document, parts: &[Part<'_>]) -> String {
    match parts {
        [only] => match locked_group_of(document, only.node) {
            Some(group) if !is_locked(only.node) => format!(
                "{} is inside the locked {}",
                only.node.label(),
                group.label()
            ),
            _ => format!("{} is locked", only.node.label()),
        },
        _ if parts.iter().all(|part| is_locked(part.node)) => {
            "every one of the layers is locked".to_owned()
        }
        _ => "every one of the layers is locked or inside a locked group".to_owned(),
    }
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

/// The start and the end of `rect` along `axis`.
fn extent(rect: &Rect, axis: Axis) -> (f64, f64) {
    match axis {
        Axis::Horizontal => (rect.x, rect.right()),
        Axis::Vertical => (rect.y, rect.bottom()),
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
