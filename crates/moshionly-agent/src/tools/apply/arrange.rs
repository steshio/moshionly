//! The operations that line layers up: `align` and `distribute`.
//!
//! The rules are core's (`moshionly_core::build::align` and `distribute`),
//! the same ones the editor's Arrange commands use, so a model and a person
//! line layers up the same way.

use moshionly_core::build::{self, Align, Axis};
use moshionly_core::model::AutoSize;
use moshionly_core::{NodeData, NodeId};

use super::batch::{Batch, Owner};
use super::place::sentence;
use crate::tool::ToolError;
use crate::tools::args::{Args, closest, short_name};

/// The fields an `align` operation takes.
pub(super) const ALIGN_FIELDS: &[&str] = &["op", "id", "ids", "to"];
/// The fields a `distribute` operation takes.
pub(super) const DISTRIBUTE_FIELDS: &[&str] = &["op", "id", "ids", "axis"];

/// The places layers line up, by the name an operation gives them.
const PLACES: &[(&str, Align)] = &[
    ("left", Align::Left),
    ("horizontal_center", Align::HorizontalCenter),
    ("right", Align::Right),
    ("top", Align::Top),
    ("vertical_center", Align::VerticalCenter),
    ("bottom", Align::Bottom),
];

pub(super) fn align(batch: &mut Batch, args: &Args) -> Result<(), ToolError> {
    let ids = batch.targets(
        args,
        "the id of the layer to line up, or \"ids\" for several",
    )?;
    let to = args.required_string(
        "to",
        "where to line up: left, horizontal_center, right, top, vertical_center or bottom",
    )?;
    let how = place(args, &to)?;
    let edits = build::align(&batch.scratch, &ids, how)
        .map_err(|error| ToolError::Rejected(sentence(&error.to_string())))?;
    warn_about_text(batch, &ids);
    batch.commit(edits, Owner::Operation)?;
    batch.aligned += ids.len();
    Ok(())
}

pub(super) fn distribute(batch: &mut Batch, args: &Args) -> Result<(), ToolError> {
    let ids = batch.targets(
        args,
        "the ids of three or more layers to space out, as \"ids\"",
    )?;
    let axis = args.required_string(
        "axis",
        "the direction to spread along: horizontal or vertical",
    )?;
    let axis = direction(args, &axis)?;
    let edits = build::distribute(&batch.scratch, &ids, axis)
        .map_err(|error| ToolError::Rejected(sentence(&error.to_string())))?;
    warn_about_text(batch, &ids);
    batch.commit(edits, Owner::Operation)?;
    batch.distributed += ids.len();
    Ok(())
}

/// Where `text` says to line up, or why it is not a place.
fn place(args: &Args, text: &str) -> Result<Align, ToolError> {
    let key = text
        .trim()
        .to_lowercase()
        .replace(['-', ' '], "_")
        .replace("centre", "center");
    if let Some((_, how)) = PLACES.iter().find(|(name, _)| *name == key) {
        return Ok(*how);
    }
    let names: Vec<&str> = PLACES.iter().map(|(name, _)| *name).collect();
    let hint = match key.as_str() {
        // Which way is "center" is not for a guess.
        "center" | "centered" | "middle" => {
            " \"horizontal_center\" lines the centers up on one vertical line, \
             \"vertical_center\" on one horizontal line."
                .to_owned()
        }
        _ => closest(&key, &names)
            .map(|close| format!(" Did you mean \"{close}\"?"))
            .unwrap_or_default(),
    };
    Err(ToolError::argument(
        args.field("to"),
        format!(
            "\"{}\" is not a place to line up.{hint} The places are: {}.",
            short_name(text),
            names.join(", ")
        ),
    ))
}

/// The direction `text` names, or why it is not one.
fn direction(args: &Args, text: &str) -> Result<Axis, ToolError> {
    match text.trim().to_lowercase().as_str() {
        "horizontal" | "horizontally" | "x" | "across" => Ok(Axis::Horizontal),
        "vertical" | "vertically" | "y" | "down" => Ok(Axis::Vertical),
        _ => Err(ToolError::argument(
            args.field("axis"),
            format!(
                "\"{}\" is not a direction. Use \"horizontal\" (left to right) or \"vertical\" \
                 (top to bottom).",
                short_name(text)
            ),
        )),
    }
}

/// Says that text that sizes itself to its words was lined up by the box
/// the file stores for it, which is only a hint: the words are measured
/// when the file is drawn. The editor measures them first; a tool cannot.
fn warn_about_text(batch: &mut Batch, ids: &[NodeId]) {
    let hugging: Vec<String> = ids
        .iter()
        .filter_map(|id| batch.scratch.get(id))
        .filter(
            |node| matches!(&node.data, NodeData::Text(text) if text.auto_size != AutoSize::Fixed),
        )
        .map(|node| node.label())
        .collect();
    if !hugging.is_empty() {
        let message = format!(
            "{} sizes its box to its words, so it was lined up by its stored box, which can \
             differ from the box the words are drawn in (get_node gives the measured one). To \
             line it up exactly, give it a fixed size first with update \
             {{\"auto_size\":\"fixed\",\"width\":…,\"height\":…}}.",
            hugging.join(", ")
        );
        batch.warnings.push(message);
    }
}
