//! Copying and pasting layers, within a document and between documents.
//!
//! The clipboard carries Moshionly's own JSON: a small envelope around the
//! copied nodes as they are written to files. Copying a layer takes
//! everything inside it and every animation that targets it or something
//! inside it; copying an artboard takes all of it. Pasting gives every node
//! a fresh id, so the same clipboard can be pasted again and again.
//!
//! ```json
//! { "moshionly": "clipboard", "version": 1, "nodes": [ ... ] }
//! ```
//!
//! Actions and easing have envelopes of their own, with other markers:
//! copying actions takes the selected animations (a folder with the actions
//! in it) and leaves their layers behind. Pasting them aims a copy at each
//! layer it is pasted onto, with the earliest at the playhead and the others
//! keeping their distance from it; the ones that do not work on a layer are
//! left out for that layer. Copying an easing takes just the curve.
//!
//! ```json
//! { "moshionly": "actions", "version": 1, "nodes": [ ... ] }
//! { "moshionly": "easing", "version": 1, "easing": { "type": "bounce", "intensity": 50 } }
//! ```
//!
//! A scene pasted among layers is pasted as a scene, to the right of the
//! others, unless the caller asks for [`scenes_as_frames`]: then each scene
//! is a frame in the layers' scene instead, with what was in it nested in
//! it, and its timeline is added to the end of that scene's own.
//!
//! A main component pasted with its instances is a new main that the
//! pasted instances show. An instance copied without its main keeps
//! showing it, which works wherever that main is. For a document that does
//! not have it, the clipboard also carries `"detached"`: the same nodes
//! with those instances detached into groups or frames that look the same,
//! which are pasted instead, so that nothing is left pointing nowhere.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use moshionly_core::build::{self, ARTBOARD_GAP, Place};
use moshionly_core::import::scene_as_frame;
use moshionly_core::model::AnimationGroup;
use moshionly_core::validate::animation_applies_to;
use moshionly_core::{Document, Easing, Edit, Family, Node, NodeData, NodeId, NodeType};
use serde_json::{Value, json};

use super::actions::{in_list_order, new_start};
use super::assets;

/// The marker that says a text is Moshionly's clipboard of layers.
pub const MARKER: &str = "clipboard";

/// The marker of a clipboard of actions.
pub const ACTIONS_MARKER: &str = "actions";

/// The marker of a clipboard that holds one easing.
pub const EASING_MARKER: &str = "easing";

/// The version of the clipboard format, which every kind shares.
pub const VERSION: u64 = 1;

/// Why a clipboard could not be pasted.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PasteError {
    /// The text is not Moshionly's clipboard.
    #[error("The clipboard holds no Moshionly layers.")]
    NotOurs,
    /// The clipboard is Moshionly's but cannot be read.
    #[error("The copied layers cannot be read: {0}")]
    Broken(String),
    /// There is nowhere to paste layers.
    #[error("Layers are pasted into a scene; add a scene first.")]
    NoArtboard,
    /// The document refused the pasted nodes.
    #[error("{0}")]
    Refused(String),
    /// A clipboard of actions with no action in it.
    #[error("There are no actions in the clipboard.")]
    NoActions,
}

/// The nodes `ids` with everything that belongs to them, in tree order:
/// their insides, and the animations that target them or their insides.
/// Nodes inside another listed node are taken once, with it.
pub fn copied_nodes(document: &Document, ids: &[NodeId]) -> Vec<Node> {
    let roots: Vec<&NodeId> = ids
        .iter()
        .filter(|id| document.contains(id))
        .filter(|id| !ids.iter().any(|other| document.is_ancestor(other, id)))
        .collect();
    let mut taken: HashSet<NodeId> = HashSet::new();
    let mut nodes = Vec::new();
    let mut take = |node: &Node, nodes: &mut Vec<Node>| {
        if taken.insert(node.id.clone()) {
            nodes.push(node.clone());
        }
    };
    for root in &roots {
        let Some(node) = document.get(root) else {
            continue;
        };
        take(node, &mut nodes);
        for (_, child) in document.walk(root, Family::Layer) {
            take(child, &mut nodes);
        }
        if node.node_type() == NodeType::Artboard {
            for (_, animation) in document.walk(root, Family::Animation) {
                take(animation, &mut nodes);
            }
        }
    }
    // Animations of copied layers, from their artboards' timelines.
    let layers: HashSet<NodeId> = nodes
        .iter()
        .filter(|node| node.is_layer())
        .map(|node| node.id.clone())
        .collect();
    for artboard in document.artboards() {
        for (_, animation) in document.walk(artboard, Family::Animation) {
            if animation
                .target()
                .is_some_and(|target| layers.contains(target))
            {
                take(animation, &mut nodes);
            }
        }
    }
    nodes
}

/// The main components that instances among `nodes` show and that are
/// not among `nodes` themselves.
fn outside_mains(nodes: &[Node]) -> HashSet<&NodeId> {
    let ids: HashSet<&NodeId> = nodes.iter().map(|node| &node.id).collect();
    nodes
        .iter()
        .filter_map(Node::component)
        .filter(|main| !ids.contains(main))
        .collect()
}

/// The nodes [`copied_nodes`] takes for `ids`, with every instance whose
/// main is not taken along detached into a group or a frame, in a scratch copy
/// of `document`. `None` when no instance needs that.
fn detached_nodes(document: &Document, ids: &[NodeId]) -> Option<Vec<Node>> {
    let mut nodes = copied_nodes(document, ids);
    if outside_mains(&nodes).is_empty() {
        return None;
    }
    let mut scratch = document.clone();
    let mut roots = ids.to_vec();
    // Detaching copies the main's layers, which may hold instances of
    // other mains; those are detached in turn.
    for _ in 0..document.len() * 4 + 16 {
        let outside = outside_mains(&nodes);
        let Some(next) = nodes
            .iter()
            .find(|node| node.component().is_some_and(|main| outside.contains(main)))
            .map(|node| node.id.clone())
        else {
            return Some(nodes);
        };
        let (group, edits) = build::detach(&scratch, &next).ok()?;
        scratch.apply(&edits).ok()?;
        for root in &mut roots {
            if *root == next {
                *root = group.clone();
            }
        }
        nodes = copied_nodes(&scratch, &roots);
    }
    None
}

/// The clipboard text for `ids` of `document`, saved as `project_file`
/// (or never saved). Image sources are written as full paths, so that the
/// images can be found from whatever project they are pasted into.
pub fn copy(document: &Document, ids: &[NodeId], project_file: Option<&Path>) -> Option<String> {
    let mut nodes = copied_nodes(document, ids);
    if nodes.is_empty() {
        return None;
    }
    assets::absolute_sources(&mut nodes, project_file);
    let values: Vec<Value> = nodes.iter().map(Node::to_value).collect();
    let mut text = json!({ "moshionly": MARKER, "version": VERSION, "nodes": values });
    if let Some(mut detached) = detached_nodes(document, ids) {
        assets::absolute_sources(&mut detached, project_file);
        let values: Vec<Value> = detached.iter().map(Node::to_value).collect();
        text["detached"] = Value::from(values);
    }
    Some(text.to_string())
}

/// What a clipboard text holds.
#[derive(Clone, Debug, PartialEq)]
pub struct Clipboard {
    /// The copied nodes.
    pub nodes: Vec<Node>,
    /// The same nodes with the instances whose main was not copied along
    /// detached into groups or frames, when there are such instances.
    pub detached: Option<Vec<Node>>,
}

impl Clipboard {
    /// The nodes to paste into `document`: the copied nodes when the
    /// document has every main component their instances show, and
    /// otherwise the ones with those instances detached.
    pub fn nodes_for(self, document: &Document) -> Vec<Node> {
        let missing = outside_mains(&self.nodes).into_iter().any(|main| {
            document
                .get(main)
                .is_none_or(|node| node.node_type() != NodeType::Component)
        });
        match self.detached {
            Some(detached) if missing => detached,
            _ => self.nodes,
        }
    }
}

/// What kind of thing a clipboard text holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Layers, with the animations that belong to them.
    Layers,
    /// Actions, aimed at no layer in particular.
    Actions,
    /// One easing curve.
    Easing,
}

/// What a clipboard text holds, of whatever kind.
#[derive(Clone, Debug, PartialEq)]
pub enum Pasted {
    /// Layers.
    Layers(Clipboard),
    /// Actions.
    Actions(ActionsClipboard),
    /// An easing.
    Easing(Easing),
}

impl Pasted {
    /// Which kind of clipboard this is.
    pub fn kind(&self) -> Kind {
        match self {
            Self::Layers(_) => Kind::Layers,
            Self::Actions(_) => Kind::Actions,
            Self::Easing(_) => Kind::Easing,
        }
    }
}

/// The nodes in a clipboard of layers. Text that is another kind of
/// Moshionly clipboard is not layers.
pub fn read(text: &str) -> Result<Clipboard, PasteError> {
    match read_any(text)? {
        Pasted::Layers(copied) => Ok(copied),
        _ => Err(PasteError::NotOurs),
    }
}

/// What is in a clipboard text, whichever kind of Moshionly clipboard it
/// is.
pub fn read_any(text: &str) -> Result<Pasted, PasteError> {
    let value: Value = serde_json::from_str(text.trim()).map_err(|_| PasteError::NotOurs)?;
    let marker = value.get("moshionly").and_then(Value::as_str);
    if ![MARKER, ACTIONS_MARKER, EASING_MARKER]
        .iter()
        .any(|known| Some(*known) == marker)
    {
        return Err(PasteError::NotOurs);
    }
    let version = value.get("version").and_then(Value::as_u64).unwrap_or(0);
    if version != VERSION {
        return Err(PasteError::Broken(format!(
            "they were copied by a version of Moshionly that writes clipboard version {version}"
        )));
    }
    let list = |values: &Value| -> Result<Vec<Node>, PasteError> {
        values
            .as_array()
            .ok_or_else(|| PasteError::Broken("there are no nodes in it".to_owned()))?
            .iter()
            .map(|node| {
                Node::from_value(node.clone())
                    .map_err(|error| PasteError::Broken(error.to_string()))
            })
            .collect()
    };
    match marker {
        Some(ACTIONS_MARKER) => {
            let nodes = list(value.get("nodes").unwrap_or(&Value::Null))?;
            Ok(Pasted::Actions(ActionsClipboard { nodes }))
        }
        Some(EASING_MARKER) => {
            let easing = value.get("easing").cloned().unwrap_or(Value::Null);
            serde_json::from_value(easing)
                .map(Pasted::Easing)
                .map_err(|error| PasteError::Broken(error.to_string()))
        }
        _ => {
            let nodes = list(value.get("nodes").unwrap_or(&Value::Null))?;
            let detached = value.get("detached").map(list).transpose()?;
            Ok(Pasted::Layers(Clipboard { nodes, detached }))
        }
    }
}

/// The actions copying `ids` takes, in timeline order: each action among
/// them, and every action in a folder among them along with the folder. A
/// folder that would hold no action is left out, and so are sound clips,
/// which change no layer. Actions keep the layer they were aimed at, which
/// pasting replaces.
pub fn copied_actions(document: &Document, ids: &[NodeId]) -> Vec<Node> {
    let mut wanted: HashSet<&NodeId> = HashSet::new();
    let mut inside: Vec<&NodeId> = Vec::new();
    for id in ids {
        let Some(node) = document.get(id).filter(|node| node.is_animation()) else {
            continue;
        };
        wanted.insert(&node.id);
        if node.node_type() == NodeType::AnimationGroup {
            inside.extend(document.walk(id, Family::Animation).map(|(_, n)| &n.id));
        }
    }
    wanted.extend(inside);
    let mut nodes: Vec<Node> = Vec::new();
    for artboard in document.artboards() {
        nodes.extend(
            document
                .walk(artboard, Family::Animation)
                .map(|(_, node)| node)
                .filter(|node| wanted.contains(&node.id))
                .filter(|node| {
                    node.node_type() == NodeType::AnimationGroup || node.target().is_some()
                })
                .cloned(),
        );
    }
    // A folder with none of its actions taken has nothing to bring.
    let aimed: Vec<NodeId> = nodes
        .iter()
        .filter(|node| node.target().is_some())
        .map(|node| node.id.clone())
        .collect();
    nodes.retain(|node| {
        node.node_type() != NodeType::AnimationGroup
            || document
                .walk(&node.id, Family::Animation)
                .any(|(_, inner)| aimed.contains(&inner.id))
    });
    nodes
}

/// The clipboard text for the actions among `ids`, or `None` when none of
/// them can be copied.
pub fn copy_actions(document: &Document, ids: &[NodeId]) -> Option<String> {
    let nodes = copied_actions(document, ids);
    if !nodes.iter().any(|node| node.target().is_some()) {
        return None;
    }
    let values: Vec<Value> = nodes.iter().map(Node::to_value).collect();
    Some(json!({ "moshionly": ACTIONS_MARKER, "version": VERSION, "nodes": values }).to_string())
}

/// The clipboard text for an easing curve.
pub fn copy_easing(easing: &Easing) -> String {
    json!({ "moshionly": EASING_MARKER, "version": VERSION, "easing": easing }).to_string()
}

/// The actions in a clipboard: the nodes [`copied_actions`] took.
#[derive(Clone, Debug, PartialEq)]
pub struct ActionsClipboard {
    /// The copied actions and the folders that came with them.
    pub nodes: Vec<Node>,
}

impl ActionsClipboard {
    /// The actions themselves, without the folders, in timeline order.
    pub fn actions(&self) -> impl Iterator<Item = &Node> {
        self.nodes.iter().filter(|node| node.target().is_some())
    }

    /// How many actions there are.
    pub fn len(&self) -> usize {
        self.actions().count()
    }

    /// Whether there is no action to paste.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// The earliest start and the latest end of the actions, in
    /// milliseconds.
    pub fn span(&self) -> Option<(f64, f64)> {
        self.actions()
            .filter_map(|node| node.data.span())
            .reduce(|(start, end), (from, to)| (start.min(from), end.max(to)))
    }
}

/// What pasting actions did, and what it left out.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ActionsPasted {
    /// The edits that add the copies and the folders made for them.
    pub edits: Vec<Edit>,
    /// The new actions and folders, in timeline order.
    pub added: Vec<NodeId>,
    /// How many actions were put on layers, counting one for each layer.
    pub pasted: usize,
    /// How many copies were left out because the action does not work on
    /// that layer, counting one for each layer.
    pub skipped: usize,
}

/// A layer's actions moved `by` milliseconds, later when positive.
fn shift_times(data: &mut NodeData, by: f64) {
    let later = |time: &mut f64| *time = (*time + by).max(0.0);
    match data {
        NodeData::Show(instant) | NodeData::Hide(instant) => {
            later(&mut instant.start);
            if let Some(end) = &mut instant.end {
                later(end);
            }
        }
        other => {
            if let Some(timing) = other.timing_mut() {
                later(&mut timing.start);
                later(&mut timing.end);
            }
        }
    }
}

/// The edits that paste the actions in `copied` onto each of `layers`.
///
/// Each layer gets a copy of every action that works on it (the rules are
/// the ones that adding an action follows), at the bottom of its scene's
/// timeline. The earliest copied action starts at `playhead` and the others
/// keep their distance from it, so the same motion plays on every layer; at
/// the end of a scene the copies end there instead, so that they can be
/// seen. A folder is pasted as a new folder for each layer, holding the
/// copies of its actions, and not at all for a layer where none of them
/// fits. Layers come in the order of the layer list.
pub fn paste_actions(
    document: &Document,
    copied: &ActionsClipboard,
    layers: &[NodeId],
    playhead: f64,
) -> Result<ActionsPasted, PasteError> {
    let Some((earliest, latest)) = copied.span() else {
        return Err(PasteError::NoActions);
    };
    let refused = |error: &dyn std::fmt::Display| PasteError::Refused(error.to_string());
    let mut scratch = document.clone();
    let mut out = ActionsPasted::default();
    for layer in in_list_order(document, layers) {
        let Some(node) = document.get(&layer).filter(|node| node.is_layer()) else {
            continue;
        };
        let Some(artboard) = document.artboard_of(&layer).map(|node| node.id.clone()) else {
            continue;
        };
        let scene = moshionly_core::eval::duration_of(document, &artboard).unwrap_or(0.0);
        let shift = new_start(playhead, latest - earliest, scene) - earliest;
        let mut folders: HashMap<NodeId, NodeId> = HashMap::new();
        for original in copied.actions() {
            if !animation_applies_to(original.node_type(), node.node_type()) {
                out.skipped += 1;
                continue;
            }
            let mut data = original.data.clone();
            data.set_target(layer.clone());
            shift_times(&mut data, shift);
            // The folder it was in, made when its first action lands.
            let folder = match original.parent.as_ref().filter(|parent| {
                copied
                    .nodes
                    .iter()
                    .any(|node| node.id == **parent && node.node_type() == NodeType::AnimationGroup)
            }) {
                Some(folder) => Some(folder_for(
                    &mut scratch,
                    copied,
                    folder,
                    &artboard,
                    &mut folders,
                    &mut out,
                    0,
                )?),
                None => None,
            };
            let (id, step) = build::add_animation(&scratch, data, folder.as_ref())
                .map_err(|error| refused(&error))?;
            scratch
                .apply(&step)
                .map_err(|error| refused(&error.problem))?;
            out.edits.extend(step);
            out.added.push(id);
            out.pasted += 1;
        }
    }
    Ok(out)
}

/// The new folder for the copied folder `original`, made on the timeline of
/// `artboard` the first time it is asked for, inside the new folder of its
/// own folder when that was copied too. `depth` counts the folders being
/// made inside one another: clipboard text is not trusted, and folders that
/// hold themselves or each other are broken.
fn folder_for(
    scratch: &mut Document,
    copied: &ActionsClipboard,
    original: &NodeId,
    artboard: &NodeId,
    made: &mut HashMap<NodeId, NodeId>,
    out: &mut ActionsPasted,
    depth: usize,
) -> Result<NodeId, PasteError> {
    if let Some(folder) = made.get(original) {
        return Ok(folder.clone());
    }
    if depth > copied.nodes.len() {
        return Err(PasteError::Broken("its folders hold each other".to_owned()));
    }
    let refused = |error: &dyn std::fmt::Display| PasteError::Refused(error.to_string());
    let source = copied
        .nodes
        .iter()
        .find(|node| node.id == *original)
        .ok_or_else(|| PasteError::Broken("a folder is missing from it".to_owned()))?;
    let holder = match source.parent.as_ref().filter(|parent| {
        copied
            .nodes
            .iter()
            .any(|node| node.id == **parent && node.node_type() == NodeType::AnimationGroup)
    }) {
        Some(outer) => folder_for(scratch, copied, outer, artboard, made, out, depth + 1)?,
        None => artboard.clone(),
    };
    let taken: Vec<String> = scratch
        .nodes()
        .filter(|node| node.node_type() == NodeType::AnimationGroup)
        .map(|node| node.name().to_owned())
        .collect();
    let name = build::unique_copy_name(source.name(), &taken);
    let index = build::last_index(scratch, Some(&holder), Family::Animation)
        .map_err(|error| refused(&error))?;
    let folder = Node::new(AnimationGroup { name })
        .with_parent(holder)
        .with_index(index);
    let id = folder.id.clone();
    let step = vec![Edit::add(folder)];
    scratch
        .apply(&step)
        .map_err(|error| refused(&error.problem))?;
    out.edits.extend(step);
    out.added.push(id.clone());
    made.insert(original.clone(), id.clone());
    Ok(id)
}

/// `nodes` with every scene among them turned into a frame, for pasting the
/// copied scenes into another scene instead of beside it.
///
/// A scene keeps its name, size and background as a frame, with its layers
/// nested in it, and it is at the corner of what it is pasted into. Its
/// timeline has no scene to belong to any more: its animations and folders
/// are left without a parent, as animations of layers copied without their
/// scene are, and [`paste`] adds them to the end of the timeline of the
/// scene the frame lands in. An animation that targeted the scene targets
/// the frame, which has the same id.
pub fn scenes_as_frames(nodes: &[Node]) -> Vec<Node> {
    let scenes: HashSet<&NodeId> = nodes
        .iter()
        .filter(|node| node.node_type() == NodeType::Artboard)
        .map(|node| &node.id)
        .collect();
    nodes
        .iter()
        .map(|node| {
            if node.node_type() == NodeType::Artboard {
                return scene_as_frame(node);
            }
            let mut copy = node.clone();
            if node.is_animation() && node.parent.as_ref().is_some_and(|p| scenes.contains(p)) {
                copy.parent = None;
            }
            copy
        })
        .collect()
}

/// The edits that paste `nodes` into `document`.
///
/// Layers go into `parent` (an artboard or a group) at `place`, keeping
/// their positions; their animations go to the end of the timeline of
/// `parent`'s artboard. Artboards are pasted whole to the right of the
/// others. Pasted instances show the pasted copy of their main when it is
/// pasted with them, and otherwise the main they showed. Returns the edits
/// and the ids of the pasted top-level nodes.
pub fn paste(
    document: &Document,
    nodes: &[Node],
    parent: Option<&NodeId>,
    place: &Place,
) -> Result<(Vec<Edit>, Vec<NodeId>), PasteError> {
    let ids: HashSet<&NodeId> = nodes.iter().map(|node| &node.id).collect();
    let fresh: HashMap<NodeId, NodeId> = nodes
        .iter()
        .map(|node| (node.id.clone(), NodeId::generate()))
        .collect();
    let renamed = |id: &NodeId| fresh.get(id).cloned().unwrap_or_else(|| id.clone());
    // Roots: nodes whose parent was not copied.
    let is_root = |node: &&Node| node.parent.as_ref().is_none_or(|p| !ids.contains(p));
    let layer_roots: Vec<&Node> = nodes
        .iter()
        .filter(|n| n.is_layer() && n.node_type() != NodeType::Artboard)
        .filter(is_root)
        .collect();
    let artboard_roots: Vec<&Node> = nodes
        .iter()
        .filter(|n| n.node_type() == NodeType::Artboard)
        .collect();
    let loose_animations: Vec<&Node> = nodes
        .iter()
        .filter(|n| n.is_animation())
        .filter(is_root)
        .collect();

    let mut edits = Vec::new();
    let mut roots = Vec::new();

    // Artboards go to the right of the others, in a row.
    if !artboard_roots.is_empty() {
        let indices = build::indices_at(
            document,
            None,
            Family::Layer,
            &Place::Last,
            artboard_roots.len(),
            &[],
        )
        .map_err(|error| PasteError::Refused(error.to_string()))?;
        let mut x = document
            .artboards()
            .iter()
            .filter_map(|id| document.get(id)?.layer())
            .map(|layer| layer.x + layer.width + ARTBOARD_GAP)
            .fold(0.0_f64, f64::max);
        let y = document
            .artboards()
            .first()
            .and_then(|id| document.get(id)?.layer())
            .map_or(0.0, |layer| layer.y);
        for (node, index) in artboard_roots.iter().zip(indices) {
            let mut copy = (*node).clone();
            copy.id = renamed(&node.id);
            copy.index = index;
            if let Some(layer) = copy.data.layer_mut() {
                layer.x = x;
                layer.y = y;
                x += layer.width + ARTBOARD_GAP;
            }
            roots.push(copy.id.clone());
            edits.push(Edit::add(copy));
        }
    }

    if !layer_roots.is_empty() || !loose_animations.is_empty() {
        let parent = parent.ok_or(PasteError::NoArtboard)?;
        let artboard = document
            .artboard_of(parent)
            .map(|node| node.id.clone())
            .ok_or(PasteError::NoArtboard)?;
        if !layer_roots.is_empty() {
            let indices = build::indices_at(
                document,
                Some(parent),
                Family::Layer,
                place,
                layer_roots.len(),
                &[],
            )
            .map_err(|error| PasteError::Refused(error.to_string()))?;
            for (node, index) in layer_roots.iter().zip(indices) {
                let mut copy = (*node).clone();
                copy.id = renamed(&node.id);
                copy.parent = Some(parent.clone());
                copy.index = index;
                roots.push(copy.id.clone());
                edits.push(Edit::add(copy));
            }
        }
        // Animations whose folder was not copied go to the end of the
        // artboard's timeline, in order.
        if !loose_animations.is_empty() {
            let indices = build::indices_at(
                document,
                Some(&artboard),
                Family::Animation,
                &Place::Last,
                loose_animations.len(),
                &[],
            )
            .map_err(|error| PasteError::Refused(error.to_string()))?;
            for (node, index) in loose_animations.iter().zip(indices) {
                let mut copy = (*node).clone();
                copy.id = renamed(&node.id);
                copy.parent = Some(artboard.clone());
                copy.index = index;
                if let Some(target) = node.target() {
                    copy.data.set_target(renamed(target));
                }
                edits.push(Edit::add(copy));
            }
        }
    }

    // Everything else keeps its place under its copied parent.
    for node in nodes.iter().filter(|node| !is_root(node)) {
        let mut copy = node.clone();
        copy.id = renamed(&node.id);
        copy.parent = node.parent.as_ref().map(renamed);
        if let Some(target) = node.target() {
            copy.data.set_target(renamed(target));
        }
        edits.push(Edit::add(copy));
    }
    // A pasted main is a new main, which the instances pasted with it show:
    // what they override is overridden in the layers of the new one. An
    // instance pasted without its main keeps the layers it names.
    for edit in &mut edits {
        if let Edit::Add { node } = edit
            && let Some(main) = node.component().and_then(|main| fresh.get(main)).cloned()
        {
            node.data.set_component(main);
            node.data
                .rename_overridden(|layer| fresh.get(layer).cloned());
        }
    }
    Ok((edits, roots))
}

#[cfg(test)]
mod tests {
    use moshionly_core::io;

    use super::*;

    fn document() -> Document {
        io::parse(
            r##"{"format":"moshionly","version":1,"name":"Test","nodes":[
            {"id":"ab","parent":null,"index":"a0","type":"artboard","width":500,"height":500},
            {"id":"card","parent":"ab","index":"a0","type":"group","x":10,"y":10,"width":200,"height":200},
            {"id":"dot","parent":"card","index":"a0","type":"ellipse","x":5,"y":5,"width":20,"height":20},
            {"id":"loose","parent":"ab","index":"a1","type":"rect","x":300,"y":300},
            {"id":"fade","parent":"ab","index":"a0","type":"fade_in","target":"card","start":0,"end":500},
            {"id":"folder","parent":"ab","index":"a1","type":"animation_group","name":"Dots"},
            {"id":"pop","parent":"folder","index":"a0","type":"grow_in","target":"dot","start":100,"end":600},
            {"id":"other","parent":"ab","index":"a2","type":"fade_in","target":"loose","start":0,"end":500}
            ]}"##,
        )
        .unwrap()
    }

    fn ids(nodes: &[Node]) -> Vec<String> {
        nodes.iter().map(|node| node.id.to_string()).collect()
    }

    #[test]
    fn a_copied_layer_brings_its_insides_and_animations() {
        let doc = document();
        let nodes = copied_nodes(&doc, &[NodeId::from("card"), NodeId::from("dot")]);
        assert_eq!(ids(&nodes), ["card", "dot", "fade", "pop"]);
        let whole = copied_nodes(&doc, &[NodeId::from("ab")]);
        assert_eq!(whole.len(), 8);
    }

    #[test]
    fn the_clipboard_text_round_trips() {
        let doc = document();
        let text = copy(&doc, &[NodeId::from("loose")], None).unwrap();
        assert!(text.contains("\"moshionly\":\"clipboard\""));
        let nodes = read(&text).unwrap().nodes;
        assert_eq!(ids(&nodes), ["loose", "other"]);
        assert_eq!(read("hello"), Err(PasteError::NotOurs));
        assert_eq!(read("{\"nodes\":[]}"), Err(PasteError::NotOurs));
        assert!(matches!(
            read("{\"moshionly\":\"clipboard\",\"version\":99,\"nodes\":[]}"),
            Err(PasteError::Broken(_))
        ));
        assert!(copy(&doc, &[NodeId::from("missing")], None).is_none());
    }

    #[test]
    fn pasting_makes_fresh_copies_with_their_animations() {
        let mut doc = document();
        let nodes = read(&copy(&doc, &[NodeId::from("card")], None).unwrap())
            .unwrap()
            .nodes;
        let (edits, roots) = paste(&doc, &nodes, Some(&NodeId::from("ab")), &Place::Last).unwrap();
        doc.apply(&edits).unwrap();
        assert_eq!(roots.len(), 1);
        let copy = doc.get(&roots[0]).unwrap();
        assert_ne!(copy.id, NodeId::from("card"));
        assert_eq!(copy.layer().unwrap().x, 10.0, "same place");
        // In front of everything, with its dot and both animations.
        assert_eq!(
            doc.children(&NodeId::from("ab"), Family::Layer).last(),
            Some(&roots[0])
        );
        assert_eq!(doc.children(&roots[0], Family::Layer).len(), 1);
        assert_eq!(doc.animations_targeting(&roots[0]).len(), 1);
        let dot = doc.children(&roots[0], Family::Layer)[0].clone();
        assert_eq!(doc.animations_targeting(&dot).len(), 1);
        // Pasting again makes another copy.
        let (edits, again) = paste(&doc, &nodes, Some(&NodeId::from("ab")), &Place::Last).unwrap();
        doc.apply(&edits).unwrap();
        assert_ne!(again, roots);
    }

    #[test]
    fn a_scene_pasted_into_a_scene_becomes_a_frame_with_what_was_in_it() {
        let source = document();
        let mut target = io::parse(
            r##"{"format":"moshionly","version":1,"name":"Other","nodes":[
            {"id":"main","parent":null,"index":"a0","type":"artboard","width":800,"height":600},
            {"id":"hero","parent":"main","index":"a0","type":"rect","width":50,"height":50},
            {"id":"intro","parent":"main","index":"a0","type":"fade_in","target":"hero","start":0,"end":300}
            ]}"##,
        )
        .unwrap();
        let copied = read(&copy(&source, &[NodeId::from("ab")], None).unwrap())
            .unwrap()
            .nodes;
        let as_frames = scenes_as_frames(&copied);
        assert!(
            as_frames
                .iter()
                .all(|node| node.node_type() != NodeType::Artboard),
            "no scene is left to paste"
        );
        let (edits, roots) = paste(
            &target,
            &as_frames,
            Some(&NodeId::from("main")),
            &Place::Last,
        )
        .unwrap();
        target.apply(&edits).unwrap();
        target.validate().unwrap();

        // One frame in the scene, with the same size, and what was in it.
        let [frame] = &roots[..] else {
            panic!("one frame is pasted")
        };
        let node = target.get(frame).unwrap();
        assert_eq!(node.node_type(), NodeType::Frame);
        assert_eq!(node.parent.as_ref(), Some(&NodeId::from("main")));
        let layer = node.layer().unwrap();
        assert_eq!((layer.width, layer.height), (500.0, 500.0));
        assert_eq!(
            (layer.x, layer.y),
            (0.0, 0.0),
            "at the corner of the scene it went into"
        );
        let inside = target.children(frame, Family::Layer);
        assert_eq!(inside.len(), 2, "the card and the loose rectangle");
        assert_eq!(target.artboards().len(), 1, "no new scene");

        // The scene's timeline joined the end of the one it went into.
        let timeline = target.children(&NodeId::from("main"), Family::Animation);
        assert_eq!(timeline.len(), 1 + 3, "its own fade and the pasted ones");
        let card = inside
            .iter()
            .find(|id| target.get(id).unwrap().node_type() == NodeType::Group)
            .unwrap();
        assert_eq!(
            target.animations_targeting(card).len(),
            1,
            "the card still fades in"
        );
    }

    #[test]
    fn layers_among_the_copied_nodes_are_not_touched_when_scenes_become_frames() {
        let doc = document();
        let layers = copied_nodes(&doc, &[NodeId::from("card")]);
        assert_eq!(scenes_as_frames(&layers), layers);
    }

    #[test]
    fn a_pasted_animation_keeps_its_repeat_settings() {
        let mut doc = document();
        doc.apply(&[Edit::update(
            NodeId::from("fade"),
            [
                ("repeat", serde_json::json!("forever")),
                ("alternate", serde_json::json!(true)),
                ("repeat_gap", serde_json::json!(200)),
            ],
        )])
        .unwrap();
        let nodes = read(&copy(&doc, &[NodeId::from("card")], None).unwrap())
            .unwrap()
            .nodes;
        let (edits, roots) = paste(&doc, &nodes, Some(&NodeId::from("ab")), &Place::Last).unwrap();
        doc.apply(&edits).unwrap();
        let pasted = doc.animations_targeting(&roots[0])[0]
            .data
            .timing()
            .unwrap();
        assert_eq!(pasted.repeat, moshionly_core::model::Repeat::Forever);
        assert!(pasted.alternate);
        assert_eq!(pasted.repeat_gap, 200.0);
    }

    #[test]
    fn layers_paste_into_another_document_and_artboards_beside_the_others() {
        let source = document();
        let mut target = io::parse(
            r##"{"format":"moshionly","version":1,"name":"Other","nodes":[
            {"id":"main","parent":null,"index":"a0","type":"artboard","width":800,"height":600}
            ]}"##,
        )
        .unwrap();
        let layers = read(&copy(&source, &[NodeId::from("loose")], None).unwrap())
            .unwrap()
            .nodes;
        let (edits, roots) =
            paste(&target, &layers, Some(&NodeId::from("main")), &Place::Last).unwrap();
        target.apply(&edits).unwrap();
        assert_eq!(
            target.get(&roots[0]).unwrap().parent,
            Some(NodeId::from("main"))
        );
        assert_eq!(target.animations_targeting(&roots[0]).len(), 1);

        let artboard = read(&copy(&source, &[NodeId::from("ab")], None).unwrap())
            .unwrap()
            .nodes;
        let (edits, roots) = paste(&target, &artboard, None, &Place::Last).unwrap();
        target.apply(&edits).unwrap();
        let pasted = target.get(&roots[0]).unwrap().layer().unwrap();
        assert_eq!(pasted.x, 800.0 + ARTBOARD_GAP);
        assert_eq!(target.artboards().len(), 2);
        assert_eq!(target.descendants(&roots[0], Family::Animation).len(), 4);
        // Layers with nowhere to go are refused, in the person's words.
        let refused = paste(&Document::new("Empty"), &layers, None, &Place::Last);
        assert_eq!(refused, Err(PasteError::NoArtboard));
        assert_eq!(
            PasteError::NoArtboard.to_string(),
            "Layers are pasted into a scene; add a scene first."
        );
    }

    /// A three second scene with a card, a headline and a badge, and an
    /// empty second scene of one second. The card has a fade and a slide;
    /// "Pops" is a folder with a grow on the dot and a text animation on the
    /// headline; the dot shows at 200 ms; and there is a sound.
    fn motion() -> Document {
        io::parse(
            r##"{"format":"moshionly","version":1,"name":"Motion","nodes":[
            {"id":"ab","parent":null,"index":"a0","type":"artboard","width":500,"height":500,"duration":3000},
            {"id":"card","parent":"ab","index":"a0","type":"group","width":200,"height":200},
            {"id":"dot","parent":"card","index":"a0","type":"ellipse","width":20,"height":20},
            {"id":"head","parent":"ab","index":"a1","type":"text","content":"Hi"},
            {"id":"badge","parent":"ab","index":"a2","type":"rect","width":40,"height":40},
            {"id":"fade","parent":"ab","index":"a0","type":"fade_in","target":"card","start":400,"end":900},
            {"id":"slide","parent":"ab","index":"a1","type":"slide_in","target":"card","start":600,"end":1400},
            {"id":"pops","parent":"ab","index":"a2","type":"animation_group","name":"Pops"},
            {"id":"grow","parent":"pops","index":"a0","type":"grow_in","target":"dot","start":1000,"end":1500},
            {"id":"type","parent":"pops","index":"a1","type":"text_in","target":"head","start":1200,"end":2000},
            {"id":"shown","parent":"ab","index":"a3","type":"show","target":"dot","start":200},
            {"id":"music","parent":"ab","index":"a4","type":"audio","source":"song.mp3","start":0,"end":3000},
            {"id":"ab2","parent":null,"index":"a1","type":"artboard","x":600,"width":300,"height":300,"duration":1000},
            {"id":"box","parent":"ab2","index":"a0","type":"rect","width":50,"height":50}
            ]}"##,
        )
        .unwrap()
    }

    fn node_ids(ids: &[&str]) -> Vec<NodeId> {
        ids.iter().map(|id| NodeId::from(*id)).collect()
    }

    /// The actions of `layer` after a paste, by start time: type, start, end.
    fn actions_on(document: &Document, layer: &str) -> Vec<(NodeType, f64, f64)> {
        document
            .animations_targeting(&NodeId::from(layer))
            .iter()
            .map(|node| {
                let (start, end) = node.data.span().unwrap();
                (node.node_type(), start, end)
            })
            .collect()
    }

    /// The pasted actions that act on `layer`, by start time: type, start,
    /// end.
    fn pasted_on(
        document: &Document,
        pasted: &ActionsPasted,
        layer: &str,
    ) -> Vec<(NodeType, f64, f64)> {
        let mut found: Vec<(NodeType, f64, f64)> = pasted
            .added
            .iter()
            .filter_map(|id| document.get(id))
            .filter(|node| node.target() == Some(&NodeId::from(layer)))
            .map(|node| {
                let (start, end) = node.data.span().unwrap();
                (node.node_type(), start, end)
            })
            .collect();
        found.sort_by(|a, b| a.1.total_cmp(&b.1));
        found
    }

    fn pasted_actions(
        document: &mut Document,
        text: &str,
        layers: &[&str],
        playhead: f64,
    ) -> ActionsPasted {
        let Pasted::Actions(copied) = read_any(text).unwrap() else {
            panic!("not actions");
        };
        let pasted = paste_actions(document, &copied, &node_ids(layers), playhead).unwrap();
        document.apply(&pasted.edits).unwrap();
        pasted
    }

    #[test]
    fn copied_actions_come_in_timeline_order_without_sound_or_layers() {
        let doc = motion();
        // Whatever the order they were selected in, and with a layer and
        // the sound among them.
        let taken = copied_actions(&doc, &node_ids(&["slide", "card", "music", "fade"]));
        assert_eq!(ids(&taken), ["fade", "slide"]);
        // A folder brings what is in it, and a folder taken whole is
        // copied once.
        let taken = copied_actions(&doc, &node_ids(&["pops", "grow", "type"]));
        assert_eq!(ids(&taken), ["pops", "grow", "type"]);
        // One action of a folder comes without it.
        let taken = copied_actions(&doc, &node_ids(&["type"]));
        assert_eq!(ids(&taken), ["type"]);
        assert!(copied_actions(&doc, &node_ids(&["card", "music"])).is_empty());
        assert!(copy_actions(&doc, &node_ids(&["music", "badge"])).is_none());
    }

    #[test]
    fn the_actions_clipboard_is_a_kind_of_its_own() {
        let doc = motion();
        let text = copy_actions(&doc, &node_ids(&["fade", "pops"])).unwrap();
        assert!(text.contains("\"moshionly\":\"actions\""));
        let Pasted::Actions(copied) = read_any(&text).unwrap() else {
            panic!("not actions");
        };
        assert_eq!(copied.len(), 3);
        assert_eq!(ids(&copied.nodes), ["fade", "pops", "grow", "type"]);
        assert_eq!(copied.span(), Some((400.0, 2000.0)));
        assert_eq!(read_any(&text).unwrap().kind(), Kind::Actions);
        // Layers are not actions, and actions are not layers.
        assert_eq!(read(&text), Err(PasteError::NotOurs));
        let layers = copy(&doc, &[NodeId::from("badge")], None).unwrap();
        assert_eq!(read_any(&layers).unwrap().kind(), Kind::Layers);
        // A clipboard of actions with none in it has nothing to paste.
        let empty = ActionsClipboard { nodes: Vec::new() };
        assert!(empty.is_empty() && empty.span().is_none());
        assert_eq!(
            paste_actions(&doc, &empty, &node_ids(&["card"]), 0.0),
            Err(PasteError::NoActions)
        );
        assert!(matches!(
            read_any("{\"moshionly\":\"actions\",\"version\":9,\"nodes\":[]}"),
            Err(PasteError::Broken(_))
        ));
    }

    #[test]
    fn actions_paste_onto_each_layer_with_the_earliest_at_the_playhead() {
        let mut doc = motion();
        let text = copy_actions(&doc, &node_ids(&["fade", "slide"])).unwrap();
        let pasted = pasted_actions(&mut doc, &text, &["badge", "head"], 1000.0);
        assert_eq!((pasted.pasted, pasted.skipped), (4, 0));
        // The fade, the earliest, lands at the playhead; the slide keeps
        // its 200 ms behind it and its length.
        for layer in ["badge", "head"] {
            assert_eq!(
                pasted_on(&doc, &pasted, layer),
                [
                    (NodeType::FadeIn, 1000.0, 1500.0),
                    (NodeType::SlideIn, 1200.0, 2000.0)
                ],
                "{layer}"
            );
        }
        // The originals stay where they were, and the copies are new
        // rows at the bottom of the scene's timeline.
        assert_eq!(
            actions_on(&doc, "card")[0],
            (NodeType::FadeIn, 400.0, 900.0)
        );
        let rows = doc
            .children(&NodeId::from("ab"), Family::Animation)
            .to_vec();
        assert_eq!(rows.len(), 5 + 4);
        assert_eq!(&rows[5..], pasted.added.as_slice());
        assert!(!pasted.added.contains(&NodeId::from("fade")));
        // Pasting again makes more copies.
        let again = pasted_actions(&mut doc, &text, &["badge"], 0.0);
        assert_eq!(actions_on(&doc, "badge").len(), 4);
        assert_eq!(actions_on(&doc, "badge")[0], (NodeType::FadeIn, 0.0, 500.0));
        assert_eq!(again.pasted, 2);
    }

    #[test]
    fn what_does_not_fit_a_layer_is_skipped_and_counted() {
        let mut doc = motion();
        // The pops: a grow, which fits anything, and a text animation,
        // which fits only text.
        let text = copy_actions(&doc, &node_ids(&["pops"])).unwrap();
        let pasted = pasted_actions(&mut doc, &text, &["badge", "head"], 0.0);
        assert_eq!((pasted.pasted, pasted.skipped), (3, 1));
        assert_eq!(
            pasted_on(&doc, &pasted, "badge"),
            [(NodeType::GrowIn, 0.0, 500.0)]
        );
        assert_eq!(
            pasted_on(&doc, &pasted, "head"),
            [
                (NodeType::GrowIn, 0.0, 500.0),
                (NodeType::TextIn, 200.0, 1000.0)
            ]
        );
        // The same rules as adding by hand: a fill fits no instance and a
        // scene takes only a fill.
        let fade = copy_actions(&doc, &node_ids(&["fade"])).unwrap();
        let Pasted::Actions(copied) = read_any(&fade).unwrap() else {
            panic!("not actions");
        };
        let onto_scene = paste_actions(&doc, &copied, &node_ids(&["ab"]), 0.0).unwrap();
        assert_eq!((onto_scene.pasted, onto_scene.skipped), (0, 1));
        assert!(onto_scene.edits.is_empty());
        // Ids that are not layers are passed over without a word.
        let nothing = paste_actions(&doc, &copied, &node_ids(&["fade", "gone"]), 0.0).unwrap();
        assert_eq!((nothing.pasted, nothing.skipped), (0, 0));
    }

    #[test]
    fn a_folder_pastes_as_a_new_folder_for_each_layer() {
        let mut doc = motion();
        let text = copy_actions(&doc, &node_ids(&["pops"])).unwrap();
        let pasted = pasted_actions(&mut doc, &text, &["head", "badge"], 500.0);
        // One folder for each layer, named apart, with the copies in it.
        // The front layer, the badge, comes first, as in the layer list.
        let folders: Vec<&Node> = doc
            .children(&NodeId::from("ab"), Family::Animation)
            .iter()
            .filter_map(|id| doc.get(id))
            .filter(|node| node.node_type() == NodeType::AnimationGroup)
            .collect();
        let names: Vec<&str> = folders.iter().map(|node| node.name()).collect();
        assert_eq!(names, ["Pops", "Pops 1", "Pops 2"]);
        assert_eq!(pasted.added.len(), 2 + 3);
        let held = |folder: &Node| doc.children(&folder.id, Family::Animation).len();
        assert_eq!([held(folders[1]), held(folders[2])], [1, 2]);
        // A folder none of whose actions fit is not made.
        let mut other = motion();
        let only_text = copy_actions(&other, &node_ids(&["type"])).unwrap();
        pasted_actions(&mut other, &only_text, &["badge"], 0.0);
        let only_in_folder = copy_actions(&other, &node_ids(&["pops"])).unwrap();
        let before = other.len();
        let none = {
            let Pasted::Actions(copied) = read_any(&only_in_folder).unwrap() else {
                panic!("not actions");
            };
            let mut text_only = copied.clone();
            text_only
                .nodes
                .retain(|node| node.id != NodeId::from("grow"));
            paste_actions(&other, &text_only, &node_ids(&["badge"]), 0.0).unwrap()
        };
        assert_eq!((none.pasted, none.skipped), (0, 1));
        assert!(none.added.is_empty());
        assert_eq!(other.len(), before);
    }

    #[test]
    fn folders_that_hold_themselves_or_each_other_are_broken_and_not_pasted() {
        let doc = motion();
        let text = copy_actions(&doc, &node_ids(&["pops"])).unwrap();
        let mut crafted: Value = serde_json::from_str(&text).unwrap();
        let nodes = crafted["nodes"].as_array_mut().unwrap();
        let folder = nodes
            .iter()
            .position(|node| node["type"] == "animation_group")
            .unwrap();
        // A folder in itself.
        nodes[folder]["parent"] = nodes[folder]["id"].clone();
        let selfish = crafted.to_string();
        // Two folders in each other, the first holding the action.
        let nodes = crafted["nodes"].as_array_mut().unwrap();
        nodes[folder]["parent"] = json!("twin");
        nodes.push(json!({"id": "twin", "parent": "pops", "index": "a0",
            "type": "animation_group", "name": "Twin"}));
        let twins = crafted.to_string();
        for (what, text) in [("itself", selfish), ("each other", twins)] {
            let Pasted::Actions(copied) = read_any(&text).unwrap() else {
                panic!("not actions");
            };
            let result = paste_actions(&doc, &copied, &node_ids(&["head"]), 0.0);
            assert!(matches!(result, Err(PasteError::Broken(_))), "{what}");
        }
    }

    #[test]
    fn actions_paste_into_another_scene_and_another_project() {
        let source = motion();
        let text = copy_actions(&source, &node_ids(&["fade", "slide"])).unwrap();
        // Another scene of the same project: on that scene's timeline.
        let mut doc = motion();
        let pasted = pasted_actions(&mut doc, &text, &["box"], 100.0);
        assert_eq!(pasted.pasted, 2);
        let on_box = doc.animations_targeting(&NodeId::from("box"));
        assert_eq!(on_box[0].parent, Some(NodeId::from("ab2")));
        assert_eq!(actions_on(&doc, "box")[0], (NodeType::FadeIn, 100.0, 600.0));
        // At the end of a one second scene, the copies end there so that
        // they can be seen.
        let mut late = motion();
        pasted_actions(&mut late, &text, &["box"], 1000.0);
        let spans = actions_on(&late, "box");
        assert_eq!(spans[1].2, 1000.0, "ends with the scene");
        assert_eq!(spans[0].1, 0.0, "as long as the scene: it starts at 0");
        // Another project that has none of the source's layers.
        let mut other = io::parse(
            r##"{"format":"moshionly","version":1,"name":"Other","nodes":[
            {"id":"main","parent":null,"index":"a0","type":"artboard","width":800,"height":600},
            {"id":"logo","parent":"main","index":"a0","type":"ellipse","width":50,"height":50}
            ]}"##,
        )
        .unwrap();
        pasted_actions(&mut other, &text, &["logo"], 250.0);
        assert_eq!(
            actions_on(&other, "logo"),
            [
                (NodeType::FadeIn, 250.0, 750.0),
                (NodeType::SlideIn, 450.0, 1250.0)
            ]
        );
    }

    #[test]
    fn an_instant_moves_with_the_rest() {
        let mut doc = motion();
        let text = copy_actions(&doc, &node_ids(&["shown", "fade"])).unwrap();
        pasted_actions(&mut doc, &text, &["badge"], 700.0);
        // The show at 200 is the earliest: at the playhead; the fade, 200
        // ms later, keeps its distance.
        assert_eq!(
            actions_on(&doc, "badge"),
            [
                (NodeType::Show, 700.0, 700.0),
                (NodeType::FadeIn, 900.0, 1400.0)
            ]
        );
    }

    #[test]
    fn an_easing_goes_on_the_clipboard_as_one_curve() {
        let bounce = Easing::Bounce { intensity: 80.0 };
        let text = copy_easing(&bounce);
        assert!(text.contains("\"moshionly\":\"easing\""));
        assert_eq!(read_any(&text), Ok(Pasted::Easing(bounce)));
        let custom = Easing::Bezier {
            x1: 0.2,
            y1: 1.4,
            x2: 0.4,
            y2: 1.0,
        };
        assert_eq!(read_any(&copy_easing(&custom)), Ok(Pasted::Easing(custom)));
        assert_eq!(read_any(&text).unwrap().kind(), Kind::Easing);
        assert_eq!(read(&text), Err(PasteError::NotOurs));
        assert!(matches!(
            read_any("{\"moshionly\":\"easing\",\"version\":1,\"easing\":{\"type\":\"wobble\"}}"),
            Err(PasteError::Broken(_))
        ));
    }

    /// A card component with a dot that fades in, and two instances of it
    /// on another artboard, one in a group.
    fn components() -> Document {
        io::parse(
            r##"{"format":"moshionly","version":2,"name":"Test","nodes":[
            {"id":"home","parent":null,"index":"a0","type":"artboard","width":500,"height":500},
            {"id":"card","parent":"home","index":"a0","type":"component","name":"Card","width":200,"height":100,"fill":"#FF0000"},
            {"id":"dot","parent":"card","index":"a0","type":"ellipse","width":20,"height":20},
            {"id":"pop","parent":"home","index":"a0","type":"fade_in","target":"dot","start":0,"end":500},
            {"id":"away","parent":null,"index":"a1","type":"artboard","x":600,"width":500,"height":500},
            {"id":"copy","parent":"away","index":"a0","type":"instance","component":"card","x":10,"width":200,"height":100},
            {"id":"bag","parent":"away","index":"a1","type":"group","width":300,"height":300},
            {"id":"inner","parent":"bag","index":"a0","type":"instance","component":"card","width":200,"height":100}
            ]}"##,
        )
        .unwrap()
    }

    fn pasted_into(document: &mut Document, text: &str, parent: &str) -> Vec<NodeId> {
        let nodes = read(text).unwrap().nodes_for(document);
        let (edits, roots) =
            paste(document, &nodes, Some(&NodeId::from(parent)), &Place::Last).unwrap();
        document.apply(&edits).unwrap();
        roots
    }

    #[test]
    fn an_instance_pasted_in_its_file_keeps_its_main() {
        let mut doc = components();
        let text = copy(&doc, &[NodeId::from("copy")], None).unwrap();
        let roots = pasted_into(&mut doc, &text, "home");
        let pasted = doc.get(&roots[0]).unwrap();
        assert_eq!(pasted.node_type(), NodeType::Instance);
        assert_eq!(pasted.component(), Some(&NodeId::from("card")));
        assert_eq!(doc.instances_of(&NodeId::from("card")).len(), 3);
    }

    #[test]
    fn an_instance_pasted_where_its_main_is_missing_is_detached() {
        let source = components();
        let text = copy(&source, &[NodeId::from("bag")], None).unwrap();
        let mut other = io::parse(
            r##"{"format":"moshionly","version":2,"name":"Other","nodes":[
            {"id":"main","parent":null,"index":"a0","type":"artboard","width":800,"height":600}
            ]}"##,
        )
        .unwrap();
        let roots = pasted_into(&mut other, &text, "main");
        // The group came with a frame in the place of the instance (the main
        // is red, which a group cannot be), which has the main's look, its
        // dot and the dot's fade.
        let bag = &roots[0];
        assert_eq!(other.get(bag).unwrap().node_type(), NodeType::Group);
        let inside = other.children(bag, Family::Layer).to_vec();
        assert_eq!(inside.len(), 1);
        let detached = other.get(&inside[0]).unwrap();
        assert_eq!(detached.node_type(), NodeType::Frame);
        assert_eq!(
            detached.data.fill().and_then(|fill| fill.as_solid()),
            Some(moshionly_core::Color::rgb(0xFF, 0, 0))
        );
        let dot = other.children(&inside[0], Family::Layer)[0].clone();
        assert_eq!(other.animations_targeting(&dot).len(), 1);
        assert!(other.nodes().all(|node| node.component().is_none()));
        // Copied without instances, nothing is detached.
        assert!(
            !copy(&source, &[NodeId::from("dot")], None)
                .unwrap()
                .contains("detached")
        );
    }

    #[test]
    fn a_main_pasted_with_its_instances_is_a_new_main_they_show() {
        let mut doc = components();
        let text = copy(&doc, &[NodeId::from("home"), NodeId::from("away")], None).unwrap();
        assert!(!text.contains("detached"), "every main came along");
        let roots = paste(
            &doc,
            &read(&text).unwrap().nodes_for(&doc),
            None,
            &Place::Last,
        )
        .map(|(edits, roots)| {
            doc.apply(&edits).unwrap();
            roots
        })
        .unwrap();
        let new_main = doc
            .walk(&roots[0], Family::Layer)
            .find(|(_, node)| node.node_type() == NodeType::Component)
            .map(|(_, node)| node.id.clone())
            .unwrap();
        assert_ne!(new_main, NodeId::from("card"));
        assert_eq!(doc.instances_of(&new_main).len(), 2);
        assert_eq!(doc.instances_of(&NodeId::from("card")).len(), 2);
    }

    /// A card component with a title, and a copy of it on another artboard
    /// that says "Sell" and is hidden in its dot.
    fn worded() -> Document {
        io::parse(
            r##"{"format":"moshionly","version":6,"name":"Test","nodes":[
            {"id":"home","parent":null,"index":"a0","type":"artboard","width":500,"height":500},
            {"id":"card","parent":"home","index":"a0","type":"component","name":"Card","width":200,"height":100},
            {"id":"title","parent":"card","index":"a0","type":"text","content":"Buy","width":100,"height":20,"fill":"#000000"},
            {"id":"dot","parent":"card","index":"a1","type":"ellipse","x":150,"width":20,"height":20},
            {"id":"away","parent":null,"index":"a1","type":"artboard","x":600,"width":500,"height":500},
            {"id":"copy","parent":"away","index":"a0","type":"instance","component":"card","width":200,"height":100,
             "overrides":{"title":{"content":"Sell"},"dot":{"hidden":true}}}
            ]}"##,
        )
        .unwrap()
    }

    fn overridden_layers(document: &Document, instance: &NodeId) -> Vec<String> {
        document
            .get(instance)
            .and_then(|node| node.data.overrides())
            .map(|overrides| overrides.keys().map(|layer| layer.to_string()).collect())
            .unwrap_or_default()
    }

    #[test]
    fn a_copy_pasted_in_its_file_keeps_what_it_overrides() {
        let mut doc = worded();
        let text = copy(&doc, &[NodeId::from("copy")], None).unwrap();
        let roots = pasted_into(&mut doc, &text, "home");
        let pasted = doc.get(&roots[0]).unwrap();
        assert_eq!(pasted.component(), Some(&NodeId::from("card")));
        assert_eq!(
            pasted.data.overrides(),
            doc.get(&NodeId::from("copy")).unwrap().data.overrides()
        );
        assert_eq!(overridden_layers(&doc, &roots[0]), ["dot", "title"]);
        doc.validate().unwrap();
    }

    #[test]
    fn a_main_pasted_with_its_copy_has_the_copy_override_the_new_layers() {
        let mut doc = worded();
        let text = copy(&doc, &[NodeId::from("home"), NodeId::from("away")], None).unwrap();
        let roots = paste(
            &doc,
            &read(&text).unwrap().nodes_for(&doc),
            None,
            &Place::Last,
        )
        .map(|(edits, roots)| {
            doc.apply(&edits).unwrap();
            roots
        })
        .unwrap();
        let new_main = doc
            .walk(&roots[0], Family::Layer)
            .find(|(_, node)| node.node_type() == NodeType::Component)
            .map(|(_, node)| node.id.clone())
            .unwrap();
        let pasted_copy = doc.instances_of(&new_main)[0].id.clone();
        // The pasted copy changes the pasted main's layers, not the first
        // main's.
        let layers = overridden_layers(&doc, &pasted_copy);
        assert_eq!(layers.len(), 2);
        assert!(
            layers
                .iter()
                .all(|layer| doc.is_ancestor(&new_main, &NodeId::from(layer.as_str())))
        );
        assert!(doc.stale_overrides().is_empty());
        assert_eq!(
            overridden_layers(&doc, &NodeId::from("copy")),
            ["dot", "title"]
        );
    }

    #[test]
    fn a_copy_pasted_where_its_main_is_missing_is_detached_with_its_changes_in() {
        let source = worded();
        let text = copy(&source, &[NodeId::from("copy")], None).unwrap();
        let mut other = io::parse(
            r##"{"format":"moshionly","version":6,"name":"Other","nodes":[
            {"id":"main","parent":null,"index":"a0","type":"artboard","width":800,"height":600}
            ]}"##,
        )
        .unwrap();
        let roots = pasted_into(&mut other, &text, "main");
        let detached = other.get(&roots[0]).unwrap();
        assert_ne!(detached.node_type(), NodeType::Instance);
        let mut texts = other
            .walk(&roots[0], Family::Layer)
            .filter_map(|(_, node)| match &node.data {
                moshionly_core::model::NodeData::Text(text) => Some(text.content.clone()),
                _ => None,
            });
        assert_eq!(texts.next().as_deref(), Some("Sell"));
        assert!(other.nodes().all(|node| node.component().is_none()));
        other.validate().unwrap();
    }
}
