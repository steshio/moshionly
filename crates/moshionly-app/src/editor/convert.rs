//! Convert to path: turning rectangles, ellipses, stars and text into paths
//! whose points can be edited.
//!
//! What a layer draws is turned into anchors and handles by the renderer
//! ([`moshionly_render::outline_of`]), from the very shapes and letters it
//! paints, so the path looks exactly as the layer did. This module swaps the
//! layer for a path layer in the same place:
//!
//! - the parent, the place among its siblings and everything every layer
//!   has (name, box, turn, scale, opacity, effects, blend mode, where it
//!   came from) stay, and so do the fill and the stroke;
//! - the box stays as it was (a text's as it was laid out), so a turn or a
//!   scale still pivots on the same centre, and the path is written
//!   relative to it;
//! - the layer's actions stay (the same actions, now on the path), except
//!   those that a path has no use for: an animation of the corner radius,
//!   and the text animations and counters. They are dropped, and
//!   [`Converted`] says which.
//!
//! The type of a node cannot be patched, and an id that belonged to one type
//! cannot be given to another in the same undo step (undo restores by id).
//! So the path is a new layer with a new id, added just in front of the old
//! one, the actions that still apply are pointed at it, and the old layer
//! goes (taking with it the actions that do not apply): one batch, so one
//! undo step. The selection follows to the new ids.

use std::collections::BTreeSet;

use moshionly_core::build::{self, Place};
use moshionly_core::model::{NodeData, OverrideProperty, PathLayer};
use moshionly_core::scene::SceneNode;
use moshionly_core::validate::animation_applies_to;
use moshionly_core::{Document, Edit, EditError, Family, Node, NodeId, NodeType, evaluate_at_rest};

use super::Editor;
use super::describe::display_name;
use super::selection::is_held;

/// Why a layer was left as it was.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LeftAlone {
    /// It is a path already.
    AlreadyAPath,
    /// It is not a rectangle, an ellipse, a star or text.
    NotAShape,
    /// It is locked.
    Locked,
    /// Nothing of it shows at rest (hidden, invisible, in a hidden group),
    /// so there is no outline to take.
    NotShown,
    /// It draws nothing to make a path of: text without letters, a box
    /// without size.
    Empty,
}

/// What converting did.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Converted {
    /// The layers that were converted, each as the id it had and the id of
    /// the path that took its place.
    pub layers: Vec<(NodeId, NodeId)>,
    /// The layers that were left as they were, and why.
    pub left_alone: Vec<(NodeId, LeftAlone)>,
    /// Actions that a path has no use for, which went with the old layer:
    /// each as the name of the action and of the layer it was on.
    pub dropped: Vec<String>,
    /// Letters left out because they have no outline (colour emoji).
    pub letters_left_out: usize,
    /// How many copies of a component had changed something about a
    /// converted layer that a path cannot show (the words and the font of
    /// a text), which they lose. What a path does show (fill, stroke,
    /// opacity, visibility) moves over to it.
    pub copies_losing_changes: usize,
}

impl LeftAlone {
    /// Why, as the end of a sentence about the layer.
    fn reason(&self) -> &'static str {
        match self {
            Self::AlreadyAPath => "it is a path already",
            Self::NotAShape => "only rectangles, ellipses, stars and text can become paths",
            Self::Locked => "it is locked",
            Self::NotShown => "it is hidden, so show it first",
            Self::Empty => "it has nothing to draw",
        }
    }
}

impl Converted {
    /// What to tell the person about it, in plain sentences: what was left
    /// as it was and why, the actions that went, the letters that could not
    /// come. Nothing when all went to plan.
    pub fn messages(&self, document: &Document) -> Vec<String> {
        let name = |id: &NodeId| {
            document.get(id).map_or_else(
                || id.to_string(),
                |node| format!("“{}”", display_name(node)),
            )
        };
        let mut said = Vec::new();
        match self.left_alone.as_slice() {
            [] => {}
            [(id, why)] => {
                let what = if self.layers.is_empty() {
                    "Nothing was turned into a path"
                } else {
                    "Left as it was"
                };
                said.push(format!(
                    "{what}: {} stays as it is, because {}.",
                    name(id),
                    why.reason()
                ));
            }
            many => {
                let reasons: BTreeSet<&str> = many.iter().map(|(_, why)| why.reason()).collect();
                let reasons: Vec<&str> = reasons.into_iter().collect();
                said.push(format!(
                    "{} layers were left as they were, because {}.",
                    many.len(),
                    reasons.join(", and "),
                ));
            }
        }
        if !self.dropped.is_empty() {
            let shown: Vec<&str> = self.dropped.iter().take(3).map(String::as_str).collect();
            let more = self.dropped.len() - shown.len();
            let mut list = shown.join(", ");
            if more > 0 {
                list.push_str(&format!(" and {more} more"));
            }
            said.push(format!(
                "A path has no use for these actions, so they were removed: {list}."
            ));
        }
        match self.copies_losing_changes {
            0 => {}
            1 => said.push(
                "1 copy had changed the words or the font of what became a path. \
                 Its changes to those are gone."
                    .to_owned(),
            ),
            copies => said.push(format!(
                "{copies} copies had changed the words or the font of what became a path. \
                 Their changes to those are gone."
            )),
        }
        if self.letters_left_out > 0 {
            let (letters, they) = if self.letters_left_out == 1 {
                ("letter is", "it has")
            } else {
                ("letters are", "they have")
            };
            said.push(format!(
                "{} {letters} drawn as a picture (colour emoji, say) and {they} no outline, so {} left out.",
                self.letters_left_out,
                if self.letters_left_out == 1 { "it was" } else { "they were" },
            ));
        }
        said
    }
}

/// Whether a layer of this type can be converted.
pub(super) fn convertible(kind: NodeType) -> bool {
    matches!(
        kind,
        NodeType::Rect | NodeType::Ellipse | NodeType::Star | NodeType::Text
    )
}

/// Why Convert to path cannot run on the selected layers, or `Ok` when it
/// can run on at least one.
pub fn convert_reason(document: &Document, selected: &[NodeId]) -> Result<(), &'static str> {
    if selected.is_empty() {
        return Err("Select a rectangle, ellipse, star or text to turn it into a path.");
    }
    let kinds: Vec<NodeType> = selected
        .iter()
        .filter_map(|id| document.get(id).map(Node::node_type))
        .collect();
    if kinds.iter().any(|kind| convertible(*kind)) {
        let can = selected.iter().any(|id| {
            document
                .get(id)
                .is_some_and(|node| convertible(node.node_type()) && !is_held(document, id))
        });
        return if can {
            Ok(())
        } else {
            Err("Unlock the layer to turn it into a path.")
        };
    }
    if kinds.iter().all(|kind| *kind == NodeType::Path) {
        return Err("This is a path already.");
    }
    Err("Only a rectangle, ellipse, star or text can be turned into a path.")
}

/// The scene node of the layer `id` among `nodes` or inside them, the
/// masks of mask groups included (a scene keeps them apart from the layers
/// they mask).
fn find<'s>(nodes: &'s [SceneNode], id: &NodeId) -> Option<&'s SceneNode> {
    nodes.iter().find_map(|node| {
        if node.id == *id {
            Some(node)
        } else {
            find(node.children(), id).or_else(|| {
                node.mask
                    .as_deref()
                    .and_then(|mask| find(std::slice::from_ref(mask), id))
            })
        }
    })
}

impl Editor {
    /// Turns the selected rectangles, ellipses, stars and text into paths,
    /// as one undo step. Other layers are left as they are; what was done,
    /// and what was not, is in the answer (`layers` is empty, and no undo
    /// step made, when there was nothing to convert).
    pub fn convert_to_path(&mut self) -> Result<Converted, EditError> {
        let selected = self.selection.ids().to_vec();
        let (edits, converted) = plan(self, &selected);
        if edits.is_empty() {
            return Ok(converted);
        }
        let summary = if converted.layers.len() == 1 {
            "Convert to path"
        } else {
            "Convert to paths"
        };
        self.apply(summary, &edits)?;
        // What was selected is the paths now.
        let selected: Vec<NodeId> = selected
            .into_iter()
            .map(|id| {
                converted
                    .layers
                    .iter()
                    .find(|(old, _)| *old == id)
                    .map_or(id, |(_, new)| new.clone())
            })
            .collect();
        self.selection.set(selected);
        Ok(converted)
    }
}

/// The edits that convert `selected`, and what they do.
fn plan(editor: &Editor, selected: &[NodeId]) -> (Vec<Edit>, Converted) {
    let document = editor.document().clone();
    let mut converted = Converted::default();
    let mut edits = Vec::new();
    // One scene for each artboard asked about, as the design is at rest.
    let mut scenes = Vec::new();
    for id in selected {
        let Some(node) = document.get(id) else {
            continue;
        };
        let kind = node.node_type();
        if kind == NodeType::Path {
            converted
                .left_alone
                .push((id.clone(), LeftAlone::AlreadyAPath));
            continue;
        }
        if !convertible(kind) {
            converted
                .left_alone
                .push((id.clone(), LeftAlone::NotAShape));
            continue;
        }
        if is_held(&document, id) {
            converted.left_alone.push((id.clone(), LeftAlone::Locked));
            continue;
        }
        let Some(artboard) = document.artboard_of(id).map(|artboard| artboard.id.clone()) else {
            converted.left_alone.push((id.clone(), LeftAlone::NotShown));
            continue;
        };
        if !scenes.iter().any(|(owner, _)| *owner == artboard) {
            let scene = evaluate_at_rest(&document, &artboard, editor.renderer().fonts()).ok();
            scenes.push((artboard.clone(), scene));
        }
        let scene = scenes
            .iter()
            .find(|(owner, _)| *owner == artboard)
            .and_then(|(_, scene)| scene.as_ref());
        let Some(shown) = scene.and_then(|scene| find(&scene.nodes, id)) else {
            converted.left_alone.push((id.clone(), LeftAlone::NotShown));
            continue;
        };
        let Some(outline) = moshionly_render::outline_of(editor.renderer().fonts(), shown) else {
            converted
                .left_alone
                .push((id.clone(), LeftAlone::NotAShape));
            continue;
        };
        if outline.path.subpaths.is_empty() || shown.width <= 0.0 || shown.height <= 0.0 {
            converted.left_alone.push((id.clone(), LeftAlone::Empty));
            continue;
        }
        let fresh = NodeId::generate();
        let Ok(index) = build::index_at(
            &document,
            node.parent.as_ref(),
            Family::Layer,
            &Place::After(id.clone()),
            None,
        ) else {
            converted.left_alone.push((id.clone(), LeftAlone::NotShown));
            continue;
        };
        let Some(swapped) = swap(node, fresh.clone(), index, shown, outline.path) else {
            converted
                .left_alone
                .push((id.clone(), LeftAlone::NotAShape));
            continue;
        };
        converted.letters_left_out += outline.left_out;
        converted.layers.push((id.clone(), fresh.clone()));
        // The path goes in front of the layer; the actions a path can use
        // are pointed at it; the layer goes, with those it cannot use.
        edits.push(Edit::add(swapped));
        let name = display_name(node);
        for action in document.animations_targeting(id) {
            if animation_applies_to(action.node_type(), NodeType::Path) {
                edits.push(Edit::set(action.id.clone(), "target", fresh.as_str()));
            } else {
                converted
                    .dropped
                    .push(format!("{} on “{name}”", display_name(action)));
            }
        }
        // The copies of a main that changed the layer keep what a path can
        // show of it; they cannot keep the rest.
        let (handed, losing) = build::hand_over_overrides(&document, id, &fresh, &KEPT_BY_A_PATH);
        edits.extend(handed);
        converted.copies_losing_changes += losing;
        edits.push(Edit::remove(id.clone()));
    }
    (edits, converted)
}

/// What a copy of a component can change on a layer that a path has too:
/// the rest (the words and the font of a text) goes when the layer becomes
/// a path.
const KEPT_BY_A_PATH: [OverrideProperty; 4] = [
    OverrideProperty::Visibility,
    OverrideProperty::Opacity,
    OverrideProperty::Fill,
    OverrideProperty::Stroke,
];

/// The path layer `id` that takes the place of `node` (at `index`, just in
/// front of it), which the scene shows as `shown`, with the outline `path`
/// in pixels of its box.
fn swap(
    node: &Node,
    id: NodeId,
    index: String,
    shown: &SceneNode,
    path: moshionly_core::model::PathData,
) -> Option<Node> {
    let (mut layer, fill, stroke) = match &node.data {
        NodeData::Rect(rect) => (rect.layer.clone(), rect.fill.clone(), rect.stroke.clone()),
        NodeData::Ellipse(ellipse) => (
            ellipse.layer.clone(),
            ellipse.fill.clone(),
            ellipse.stroke.clone(),
        ),
        NodeData::Star(star) => (star.layer.clone(), star.fill.clone(), star.stroke.clone()),
        NodeData::Text(text) => (text.layer.clone(), text.fill.clone(), text.stroke.clone()),
        _ => return None,
    };
    // A text's box is what its layout made of it, not what the file says.
    layer.width = shown.width;
    layer.height = shown.height;
    // An unnamed text is listed by its words; keep that, or it becomes "Path".
    if matches!(node.data, NodeData::Text(_)) && layer.name.trim().is_empty() {
        layer.name = display_name(node);
    }
    Some(Node {
        id,
        parent: node.parent.clone(),
        index,
        data: NodeData::Path(PathLayer {
            layer,
            fill,
            stroke,
            path: path.scaled(1.0 / shown.width, 1.0 / shown.height),
        }),
    })
}

#[cfg(test)]
mod tests {
    use moshionly_agent::{Session, SessionHandle};
    use moshionly_core::io;
    use moshionly_render::{AssetLoader, FontLibrary, RenderOptions, Renderer};

    use super::*;

    /// A scene of 400 by 300 with a turned, scaled, stroked, rounded
    /// rectangle that moves and has its corners animated, an ellipse, a
    /// star, text with a text animation, a line, a locked and a hidden
    /// rectangle, a group at twice the size with a rectangle in it, and a
    /// mask group whose mask is a rectangle.
    fn editor() -> Editor {
        editor_from(
            r##"{"format":"moshionly","version":5,"name":"Test","nodes":[
            {"id":"ab","parent":null,"index":"a0","type":"artboard","width":400,"height":300,"fill":"#FFFFFF"},
            {"id":"card","parent":"ab","index":"a0","type":"rect","name":"Card","x":50,"y":50,"width":120,"height":70,
             "rotation":10,"scale":1.2,"opacity":80,"blur":1,"corner_radius":16,"fill":"#3366FF",
             "stroke":{"paint":"#000000","width":4}},
            {"id":"disc","parent":"ab","index":"a1","type":"ellipse","x":220,"y":40,"width":90,"height":60,"fill":"#FF0000"},
            {"id":"badge","parent":"ab","index":"a2","type":"star","x":320,"y":40,"width":60,"height":60,"fill":"#00AA00","points":5},
            {"id":"title","parent":"ab","index":"a3","type":"text","name":"Title","x":20,"y":200,"content":"Hi","font_size":60,"fill":"#000000"},
            {"id":"line","parent":"ab","index":"a4","type":"path","name":"Line","x":200,"y":200,"width":100,"height":1,
             "stroke":{"paint":"#000000","width":3},
             "path":{"subpaths":[{"anchors":[{"point":[0,0]},{"point":[1,0]}]}]}},
            {"id":"locked","parent":"ab","index":"a5","type":"rect","x":320,"y":200,"width":30,"height":30,"locked":true,"fill":"#000000"},
            {"id":"ghost","parent":"ab","index":"a6","type":"rect","x":320,"y":240,"width":30,"height":30,"hidden":true,"fill":"#000000"},
            {"id":"pack","parent":"ab","index":"a7","type":"group","x":150,"y":120,"width":60,"height":60,"scale":2},
            {"id":"inner","parent":"pack","index":"a0","type":"rect","x":10,"y":10,"width":20,"height":20,"fill":"#FF00FF"},
            {"id":"window","parent":"ab","index":"a8","type":"mask_group"},
            {"id":"hole","parent":"window","index":"a0","type":"ellipse","x":250,"y":120,"width":60,"height":60,"fill":"#000000"},
            {"id":"under","parent":"window","index":"a1","type":"rect","x":240,"y":110,"width":80,"height":80,"fill":"#0000FF"},
            {"id":"slide","parent":"ab","index":"a0","type":"move","target":"card","start":0,"end":500,"to":{"x":50}},
            {"id":"round","parent":"ab","index":"a1","type":"corner_radius","target":"card","start":0,"end":500,"to":0},
            {"id":"typein","parent":"ab","index":"a2","type":"text_in","target":"title","start":0,"end":800}
            ]}"##,
        )
    }

    fn editor_from(json: &str) -> Editor {
        let document = io::parse(json).expect("the project parses");
        Editor::new(
            SessionHandle::new(Session::new(document)),
            Renderer::new(FontLibrary::bundled(), AssetLoader::default()),
        )
    }

    fn id(text: &str) -> NodeId {
        NodeId::from(text)
    }

    fn select(editor: &mut Editor, layers: &[&str]) {
        editor.selection.set(layers.iter().map(|layer| id(layer)));
    }

    /// The id of the path that replaced the layer `old`.
    fn new_id(done: &Converted, old: &str) -> NodeId {
        done.layers
            .iter()
            .find(|(was, _)| was.as_str() == old)
            .map(|(_, now)| now.clone())
            .unwrap_or_else(|| panic!("{old} was not converted: {done:?}"))
    }

    fn kind(editor: &Editor, layer: &str) -> NodeType {
        editor.document().get(&id(layer)).unwrap().node_type()
    }

    /// The artboard drawn at rest, as unpremultiplied RGBA.
    fn picture(editor: &mut Editor) -> Vec<u8> {
        let scene = evaluate_at_rest(editor.document(), &id("ab"), editor.renderer().fonts())
            .expect("a scene");
        editor
            .renderer()
            .render(&scene, &RenderOptions::new())
            .expect("a frame")
            .to_unpremultiplied()
    }

    /// How many pixels of two pictures differ by more than the fraction of a
    /// pixel the two ways of drawing a curve (a conic, a cubic) can disagree by:
    /// a quarter of the colour.
    fn differing(a: &[u8], b: &[u8]) -> usize {
        a.chunks(4)
            .zip(b.chunks(4))
            .filter(|(a, b)| a.iter().zip(*b).any(|(a, b)| a.abs_diff(*b) > 64))
            .count()
    }

    #[test]
    fn a_rectangle_becomes_a_path_in_its_place_with_everything_it_had() {
        let mut editor = editor();
        let before = editor.document().clone();
        select(&mut editor, &["card"]);
        let done = editor.convert_to_path().unwrap();
        let card = new_id(&done, "card");
        let (old, new) = (
            before.get(&id("card")).unwrap(),
            editor.document().get(&card).unwrap(),
        );
        let (NodeData::Rect(was), NodeData::Path(now)) = (&old.data, &new.data) else {
            panic!("a rect became a path: {new:?}");
        };
        assert_eq!(
            was.layer, now.layer,
            "name, box, turn, scale, opacity, blur"
        );
        assert_eq!((&was.fill, &was.stroke), (&now.fill, &now.stroke));
        assert_eq!(old.parent, new.parent);
        // The path is where the rectangle was among its siblings.
        let order = editor
            .document()
            .children(&id("ab"), Family::Layer)
            .to_vec();
        assert_eq!(order[0], card);
        assert!(!order.contains(&id("card")), "the rectangle is gone");
        assert_eq!(now.path.subpaths.len(), 1);
        assert_eq!(editor.selection.ids(), [card], "the path is selected");
        assert_eq!(editor.undo_label().as_deref(), Some("Undo Convert to path"));
        // One step undoes all of it, the layer and its actions.
        editor.undo().unwrap();
        assert_eq!(**editor.document(), *before);
    }

    /// A component "card" with a rectangle "r" and a text "t", and two
    /// copies of it: "one" changes the fill and opacity of the rectangle
    /// and the words and fill of the text, "two" only the text's size.
    fn editor_with_copies() -> Editor {
        editor_from(
            r##"{"format":"moshionly","version":6,"name":"Test","nodes":[
            {"id":"ab","parent":null,"index":"a0","type":"artboard","width":400,"height":300,"fill":"#FFFFFF"},
            {"id":"card","parent":"ab","index":"a0","type":"component","width":200,"height":100},
            {"id":"r","parent":"card","index":"a0","type":"rect","width":100,"height":50,"fill":"#3366FF"},
            {"id":"t","parent":"card","index":"a1","type":"text","y":60,"content":"Hi","font_size":30,"fill":"#000000"},
            {"id":"one","parent":"ab","index":"a1","type":"instance","component":"card","x":220,"width":200,"height":100,
             "overrides":{"r":{"fill":"#FF0000","opacity":50},"t":{"content":"Yo","fill":"#00FF00"}}},
            {"id":"two","parent":"ab","index":"a2","type":"instance","component":"card","y":150,"width":200,"height":100,
             "overrides":{"t":{"font_size":40}}}
            ]}"##,
        )
    }

    fn overrides_written(editor: &Editor, copy: &str) -> serde_json::Value {
        serde_json::to_value(editor.document().get(&id(copy)).unwrap().data.overrides()).unwrap()
    }

    #[test]
    fn what_copies_changed_about_a_rectangle_a_path_shows_too_moves_to_the_path() {
        let mut editor = editor_with_copies();
        select(&mut editor, &["r"]);
        let done = editor.convert_to_path().unwrap();
        let path = new_id(&done, "r");
        assert_eq!(done.copies_losing_changes, 0);
        assert!(done.messages(editor.document()).is_empty());
        assert_eq!(
            overrides_written(&editor, "one"),
            serde_json::json!({
                path.to_string(): { "fill": "#FF0000", "opacity": 50.0 },
                "t": { "content": "Yo", "fill": "#00FF00" },
            })
        );
        assert!(editor.document().stale_overrides().is_empty());
        // The copy still draws the path red, as it drew the rectangle.
        let shown = moshionly_core::build::layer_as_shown(editor.document(), &id("one"), &path)
            .expect("the path is a layer of the copy's main");
        assert_eq!(
            serde_json::to_value(shown.data.fill()).unwrap(),
            serde_json::json!("#FF0000")
        );
        // One undo gives the rectangle and the copy's changes back.
        editor.undo().unwrap();
        assert!(editor.document().get(&id("r")).is_some());
        assert_eq!(
            overrides_written(&editor, "one")["r"],
            serde_json::json!({ "fill": "#FF0000", "opacity": 50.0 })
        );
        assert!(editor.document().stale_overrides().is_empty());
    }

    #[test]
    fn the_words_and_font_copies_changed_about_a_text_are_lost_with_a_message() {
        let mut editor = editor_with_copies();
        select(&mut editor, &["t"]);
        let done = editor.convert_to_path().unwrap();
        let path = new_id(&done, "t");
        // The fill moves over; the words of one copy and the size of the
        // other cannot.
        assert_eq!(
            overrides_written(&editor, "one")[path.to_string()],
            serde_json::json!({ "fill": "#00FF00" })
        );
        assert_eq!(
            overrides_written(&editor, "two"),
            serde_json::json!({}),
            "nothing is left for the copy that changed the size"
        );
        assert!(editor.document().stale_overrides().is_empty());
        assert_eq!(done.copies_losing_changes, 2);
        assert_eq!(
            done.messages(editor.document()),
            [
                "2 copies had changed the words or the font of what became a path. \
                 Their changes to those are gone."
            ]
        );
        // One copy says it in the singular.
        let mut editor = editor_with_copies();
        editor
            .apply(
                "Forget",
                &[moshionly_core::Edit::set(
                    "two",
                    "overrides",
                    serde_json::Value::Null,
                )],
            )
            .unwrap();
        select(&mut editor, &["t"]);
        let done = editor.convert_to_path().unwrap();
        assert_eq!(
            done.messages(editor.document()),
            [
                "1 copy had changed the words or the font of what became a path. \
                 Its changes to those are gone."
            ]
        );
    }

    #[test]
    fn its_actions_stay_but_those_a_path_has_no_use_for() {
        let mut editor = editor();
        select(&mut editor, &["card", "title"]);
        let done = editor.convert_to_path().unwrap();
        let document = editor.document();
        assert!(document.contains(&id("slide")), "a move still works");
        assert_eq!(
            document.get(&id("slide")).unwrap().target(),
            Some(&new_id(&done, "card")),
            "on the path now"
        );
        assert!(
            !document.contains(&id("round")),
            "a path has no corners to round"
        );
        assert!(
            !document.contains(&id("typein")),
            "and no letters to animate"
        );
        assert_eq!(done.dropped.len(), 2, "{:?}", done.dropped);
        assert!(done.dropped.iter().all(|name| name.contains(" on ")));
        let said = done.messages(document).join(" ");
        assert!(said.contains("removed"), "{said}");
        assert!(said.contains("Title"), "{said}");
        // One undo brings back the layers and every action.
        editor.undo().unwrap();
        assert!(editor.document().contains(&id("round")));
        assert!(editor.document().contains(&id("typein")));
        assert_eq!(
            editor.document().get(&id("slide")).unwrap().target(),
            Some(&id("card"))
        );
    }

    /// How many pixels of the scene differ after `layers` are converted, and
    /// of how many.
    fn changed_by_converting(layers: &[&str]) -> (usize, usize) {
        let mut editor = editor();
        let before = picture(&mut editor);
        select(&mut editor, layers);
        let done = editor.convert_to_path().unwrap();
        assert_eq!(done.layers.len(), layers.len(), "{done:?}");
        let after = picture(&mut editor);
        (differing(&before, &after), before.len() / 4)
    }

    #[test]
    fn shapes_look_the_same_afterwards() {
        for layer in ["card", "disc", "badge"] {
            let (moved, pixels) = changed_by_converting(&[layer]);
            assert!(
                moved * 5000 < pixels,
                "{layer}: {moved} of {pixels} pixels differ"
            );
        }
        let (moved, pixels) = changed_by_converting(&["card", "disc", "badge", "title"]);
        assert!(moved * 1000 < pixels, "all together: {moved} of {pixels}");
    }

    #[test]
    fn a_text_nobody_named_keeps_the_words_the_layer_list_showed() {
        let mut editor = editor_from(
            r##"{"format":"moshionly","version":5,"name":"Test","nodes":[
            {"id":"ab","parent":null,"index":"a0","type":"artboard","width":400,"height":300,"fill":"#FFFFFF"},
            {"id":"hello","parent":"ab","index":"a0","type":"text","x":20,"y":20,"content":"Welcome\nback","font_size":40,"fill":"#000000"},
            {"id":"named","parent":"ab","index":"a1","type":"text","name":"Title","x":20,"y":100,"content":"Sign in","font_size":40,"fill":"#000000"}
            ]}"##,
        );
        select(&mut editor, &["hello", "named"]);
        let done = editor.convert_to_path().unwrap();
        let name = |old: &str| display_name(editor.document().get(&new_id(&done, old)).unwrap());
        assert_eq!(name("hello"), "Welcome");
        assert_eq!(name("named"), "Title");
    }

    #[test]
    fn text_looks_the_same_afterwards_to_the_eye() {
        let (moved, pixels) = changed_by_converting(&["title"]);
        assert!(moved * 1000 < pixels, "{moved} of {pixels} pixels differ");
    }

    #[test]
    fn ellipses_stars_and_text_become_paths() {
        let mut editor = editor();
        select(&mut editor, &["disc", "badge", "title"]);
        let done = editor.convert_to_path().unwrap();
        for layer in ["disc", "badge", "title"] {
            assert_eq!(
                kind(&editor, new_id(&done, layer).as_str()),
                NodeType::Path,
                "{layer}"
            );
        }
        let NodeData::Path(disc) = &editor.document().get(&new_id(&done, "disc")).unwrap().data
        else {
            panic!("a path");
        };
        assert_eq!(disc.path.subpaths[0].anchors.len(), 4);
        let NodeData::Path(title) = &editor.document().get(&new_id(&done, "title")).unwrap().data
        else {
            panic!("a path");
        };
        assert!(
            title.layer.width > 20.0 && title.layer.height > 20.0,
            "the box is the laid-out text's"
        );
        assert!(
            title.path.subpaths.len() >= 2,
            "H and i are separate outlines"
        );
        assert!(title.fill.is_some());
    }

    #[test]
    fn what_cannot_be_converted_is_left_alone_and_the_rest_goes_ahead() {
        let mut editor = editor();
        select(&mut editor, &["card", "line", "locked", "ghost", "pack"]);
        let done = editor.convert_to_path().unwrap();
        assert_eq!(done.layers.len(), 1);
        assert_eq!(done.layers[0].0, id("card"));
        let why = |layer: &str| {
            done.left_alone
                .iter()
                .find(|(id_, _)| *id_ == id(layer))
                .map(|(_, why)| why.clone())
        };
        assert_eq!(why("line"), Some(LeftAlone::AlreadyAPath));
        assert_eq!(why("locked"), Some(LeftAlone::Locked));
        assert_eq!(why("ghost"), Some(LeftAlone::NotShown));
        assert_eq!(why("pack"), Some(LeftAlone::NotAShape));
        assert_eq!(kind(&editor, "locked"), NodeType::Rect);
        assert_eq!(kind(&editor, "ghost"), NodeType::Rect);
        assert_eq!(kind(&editor, "pack"), NodeType::Group);
        let said = done.messages(editor.document());
        assert!(
            said[0].starts_with("4 layers were left as they were"),
            "{said:?}"
        );
    }

    #[test]
    fn with_nothing_to_convert_nothing_happens_and_it_says_why() {
        let mut editor = editor();
        select(&mut editor, &["line"]);
        let done = editor.convert_to_path().unwrap();
        assert!(done.layers.is_empty());
        assert!(editor.undo_label().is_none(), "no undo step was made");
        let said = done.messages(editor.document());
        assert_eq!(
            said,
            [
                "Nothing was turned into a path: “Line” stays as it is, because it is a path already."
            ]
        );
    }

    #[test]
    fn the_command_says_when_it_cannot_run_and_why() {
        let editor = editor();
        let document = editor.document();
        let reason = |layers: &[&str]| {
            let ids: Vec<NodeId> = layers.iter().map(|layer| id(layer)).collect();
            convert_reason(document, &ids)
        };
        assert_eq!(
            reason(&[]),
            Err("Select a rectangle, ellipse, star or text to turn it into a path.")
        );
        assert_eq!(reason(&["line"]), Err("This is a path already."));
        assert_eq!(
            reason(&["pack"]),
            Err("Only a rectangle, ellipse, star or text can be turned into a path.")
        );
        assert_eq!(
            reason(&["locked"]),
            Err("Unlock the layer to turn it into a path.")
        );
        assert_eq!(reason(&["card"]), Ok(()));
        assert_eq!(reason(&["line", "card"]), Ok(()));
        assert_eq!(reason(&["inner", "title"]), Ok(()));
    }

    #[test]
    fn a_layer_in_a_scaled_group_stays_where_it_was_on_the_scene() {
        let mut editor = editor();
        let before = editor.document().world_transform(&id("inner")).unwrap();
        select(&mut editor, &["inner"]);
        let done = editor.convert_to_path().unwrap();
        let inner = new_id(&done, "inner");
        assert_eq!(kind(&editor, inner.as_str()), NodeType::Path);
        assert_eq!(editor.document().world_transform(&inner).unwrap(), before);
        assert_eq!(
            editor.document().get(&inner).unwrap().parent,
            Some(id("pack"))
        );
    }

    #[test]
    fn a_mask_stays_the_mask() {
        let mut editor = editor();
        select(&mut editor, &["hole"]);
        let done = editor.convert_to_path().unwrap();
        let hole = new_id(&done, "hole");
        let layers = editor
            .document()
            .children(&id("window"), Family::Layer)
            .to_vec();
        assert_eq!(
            layers,
            [hole.clone(), id("under")],
            "the mask is still first"
        );
        assert_eq!(kind(&editor, hole.as_str()), NodeType::Path);
    }
}
