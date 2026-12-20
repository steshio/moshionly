//! Factories and helpers that turn an intention into edits.
//!
//! Nothing here changes a document. Every helper reads the document and
//! returns the [`Edit`]s that would do the job; the caller applies them
//! through [`History::apply`](crate::History::apply) (or
//! [`Document::apply`]), so that the change is validated and can be undone
//! like any other.

mod arrange;
mod component;
mod overrides;

use std::collections::{HashMap, HashSet};

use serde_json::{Map, Value, json};

pub use arrange::{Align, Arrange, Axis, align, check_arrange, distribute, tidy_up};
pub(crate) use component::detach_instances_of;
pub use component::{
    DetachLoss, add_instance, detach, detach_losses, drop_stale_overrides, hand_over_overrides,
    instances_follow_mains, make_component, overrides_lost_by_removing, without_instances,
};
pub use overrides::{Reset, layer_as_shown, reset_overrides, through_instance};

use crate::color::Color;
use crate::document::Document;
use crate::easing::Easing;
use crate::edit::Edit;
use crate::geometry::{Affine, Point, Rect};
use crate::id::NodeId;
use crate::index::{self, IndexError};
use crate::model::{
    AnimationGroup, Artboard, Audio, BlurAnimation, BlurPreset, ClipTiming, Component,
    CornerRadius, CornerRadiusAnimation, CounterAnimation, Direction, DirectionalBlurAnimation,
    DirectionalBlurChange, EllipseLayer, FadePreset, Family, FillAnimation, FrameLayer,
    GlowAnimation, GlowChange, Group, GrowIn, GrowOut, ImageFit, ImageLayer, Instance,
    InstantAnimation, LayerProps, MaskGroup, MoveAnimation, Node, NodeData, NodeType,
    NoiseAnimation, NoiseChange, Offset, OpacityAnimation, Overrides, Paint, PathData, PathLayer,
    RectLayer, ResizeAnchor, ResizeAnimation, RevealPreset, RotateAnimation, ScaleAnimation,
    ShadowAnimation, ShadowChange, ShrinkIn, ShrinkOut, SizeChange, SlidePreset, SpinPreset,
    StarLayer, StrokeAnimation, StrokeChange, TextAnimation, TextLayer, Timing, VideoLayer,
};
use crate::validate::animation_applies_to;

/// Why a helper could not produce edits.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum BuildError {
    /// An id that was passed in does not exist.
    #[error("there is no node with the id \"{0}\"")]
    UnknownNode(NodeId),
    /// The operation needs a layer and got something else.
    #[error("{0} is not a layer, and only layers can be used here")]
    NotALayer(String),
    /// The operation needs an animation and got something else.
    #[error("{0} is not an animation, and only animations can be used here")]
    NotAnAnimation(String),
    /// The operation does not work on scenes (the file format's artboards).
    /// The text names the scene the way a person does, by its name, as
    /// `scene_label` writes it.
    #[error("{0} cannot be {1}; only layers can")]
    Artboard(String, &'static str),
    /// The operation needs a group and got something else.
    #[error(
        "{0} is not a frame, a group, a mask_group or an animation_group, so there is nothing to ungroup"
    )]
    NotAGroup(String),
    /// The operation needs a frame and got something else.
    #[error("{0} is not a frame")]
    NotAFrame(String),
    /// No ids were passed in.
    #[error("no nodes were given, so there is nothing to do")]
    Empty,
    /// The layers to line up cannot move: they are locked, or inside a
    /// locked group. The text says which, as a clause that starts a
    /// sentence: `rect "a" is locked`, or `rect "a" is inside the locked
    /// group "g"`.
    #[error("{0}, so nothing can be moved")]
    Locked(String),
    /// Fewer layers can move than lining them up needs.
    #[error("{action} needs at least {needed} layers that can move, and only {found} can")]
    TooFew {
        /// What was asked, as a gerund: "distributing".
        action: &'static str,
        /// How many layers it needs.
        needed: usize,
        /// How many of those given can move.
        found: usize,
    },
    /// The nodes passed in are spread over several scenes.
    #[error("the nodes are in different scenes; pick nodes from one scene")]
    DifferentArtboards,
    /// The nodes passed in are a mix of layers and animations.
    #[error("the nodes are a mix of layers and animations; pick one kind")]
    MixedFamilies,
    /// The parent cannot hold the node.
    #[error("{child} cannot be placed in {parent}: {rule}")]
    CannotHold {
        /// The node that was to be placed.
        child: String,
        /// The node it was to be placed in.
        parent: String,
        /// What the parent may hold.
        rule: &'static str,
    },
    /// A node would be moved into itself or into one of its descendants.
    #[error("{0} cannot be moved inside itself")]
    IntoItself(String),
    /// The place refers to a node that is not among the siblings.
    #[error("\"{0}\" is not a child of the chosen parent, so nothing can be placed next to it")]
    NotASibling(NodeId),
    /// The animation type cannot target the layer.
    #[error("a {animation} animation does not work on {target}")]
    WrongTarget {
        /// The animation type.
        animation: NodeType,
        /// The layer it was aimed at.
        target: String,
    },
    /// The type is not one the helper can make.
    #[error("{0} is not a {1} type")]
    WrongType(NodeType, &'static str),
    /// The operation needs a component and got something else.
    #[error("{0} is not a component")]
    NotAComponent(String),
    /// The operation needs an instance and got something else.
    #[error("{0} is not an instance, so there is nothing to detach")]
    NotAnInstance(String),
    /// The operation needs an instance, which holds the overrides, and got
    /// something else.
    #[error("{0} is not an instance, so it has no overrides")]
    NoOverrides(String),
    /// A change to a layer in a copy of a component cannot be an override.
    #[error("{0}")]
    CannotOverride(String),
    /// The layer is a component already.
    #[error("{0} is a component already")]
    AlreadyAComponent(String),
    /// The result would have a component inside another component.
    #[error(
        "{0}, and a component cannot be inside another component; put an instance of it there instead"
    )]
    NestedComponent(String),
    /// An instance would end up inside the component it shows, directly or
    /// through other components.
    #[error(
        "an instance of {component} cannot go in {place}: that is inside {component}, or inside a component that {component} shows, so it would show itself forever"
    )]
    ComponentLoop {
        /// The component the instance would show.
        component: String,
        /// Where the instance was to go.
        place: String,
    },
    /// No fractional index could be made.
    #[error(transparent)]
    Index(#[from] IndexError),
}

/// Where a node goes among the children of its parent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Place {
    /// Before every sibling: at the back for layers, the top row for animations.
    First,
    /// After every sibling: in front for layers, the bottom row for animations.
    Last,
    /// Just before this sibling.
    Before(NodeId),
    /// Just after this sibling.
    After(NodeId),
}

/// A step in the order of siblings.
///
/// "Front" is the end of the sibling list: on top for layers, the bottom
/// row for animations.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reorder {
    /// After every sibling.
    ToFront,
    /// One place toward the front.
    Forward,
    /// One place toward the back.
    Backward,
    /// Before every sibling.
    ToBack,
}

/// Which kind of group [`group`] makes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GroupKind {
    /// A plain `group`.
    Group,
    /// A `frame`: a box with a look of its own. It does not clip what is
    /// inside it, so that wrapping layers in it leaves a shadow or an outline
    /// that reaches past their boxes showing; Clip content turns clipping on.
    Frame,
    /// A `mask_group`: the backmost of the grouped layers masks the others.
    Mask,
    /// A `component`: a group whose look and layers instances can show.
    Component,
}

/// Space left between artboards that are laid out next to each other.
pub const ARTBOARD_GAP: f64 = 100.0;

/// A transparent 1 by 1 pixel PNG, used as the source of a new image layer
/// until a real image is chosen.
pub const PLACEHOLDER_IMAGE: &str = "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAAC0lEQVR42mNgAAIAAAUAAen63NgAAAAASUVORK5CYII=";

/// The component a new instance from [`default_layer`] points at until a
/// real one is chosen. No node has this id, so such an instance is refused
/// until `component` is set; [`add_instance`] makes a ready one.
pub const PLACEHOLDER_COMPONENT: &str = "COMPONENT_ID";

/// The file a new video layer from [`default_layer`] plays until a real
/// one is chosen. Core cannot read files, so it is accepted; until there is
/// a video at that path the layer draws a placeholder.
pub const PLACEHOLDER_VIDEO: &str = "assets/video.mp4";

/// Fill of a new shape or frame: a neutral grey.
const SHAPE_FILL: Color = Color::rgb(0xD9, 0xD9, 0xD9);

/// A layer of the given type with sensible starting properties: shapes are
/// 100 by 100 and grey, text says "Text" in black, an artboard is 1080 by
/// 1080 and white, a frame is 100 by 100 and grey like a shape (so it shows
/// on a white scene) and clips what is in it, a path is a triangle, an image
/// shows a transparent pixel, a component is an empty box, an instance points at
/// [`PLACEHOLDER_COMPONENT`], and a 320 by 180 video plays
/// [`PLACEHOLDER_VIDEO`] for the first 4 seconds.
///
/// `None` when `ty` is not a layer type.
pub fn default_layer(ty: NodeType) -> Option<NodeData> {
    let fill = Some(Paint::Solid(SHAPE_FILL));
    Some(match ty {
        NodeType::Artboard => Artboard {
            layer: LayerProps::new("Artboard", 0.0, 0.0, 1080.0, 1080.0),
            duration: 4000.0,
            fill: Some(Paint::Solid(Color::WHITE)),
            guides: Vec::new(),
        }
        .into(),
        NodeType::Frame => FrameLayer {
            fill,
            ..FrameLayer::default()
        }
        .into(),
        NodeType::Group => Group::default().into(),
        NodeType::MaskGroup => MaskGroup::default().into(),
        NodeType::Rect => RectLayer {
            fill,
            ..RectLayer::default()
        }
        .into(),
        NodeType::Ellipse => EllipseLayer {
            fill,
            ..EllipseLayer::default()
        }
        .into(),
        NodeType::Star => StarLayer {
            fill,
            ..StarLayer::default()
        }
        .into(),
        NodeType::Path => PathLayer {
            fill,
            path: PathData::polygon(&[[0.5, 0.0], [1.0, 1.0], [0.0, 1.0]]),
            ..PathLayer::default()
        }
        .into(),
        NodeType::Text => TextLayer {
            layer: LayerProps::new("", 0.0, 0.0, 100.0, 58.0),
            fill: Some(Paint::Solid(Color::BLACK)),
            content: "Text".to_owned(),
            ..TextLayer::default()
        }
        .into(),
        NodeType::Image => ImageLayer {
            layer: LayerProps::default(),
            source: PLACEHOLDER_IMAGE.to_owned(),
            fit: ImageFit::default(),
            stroke: None,
            corner_radius: CornerRadius::default(),
        }
        .into(),
        NodeType::Component => Component::default().into(),
        NodeType::Instance => Instance {
            layer: LayerProps::default(),
            component: NodeId::from(PLACEHOLDER_COMPONENT),
            time_offset: 0.0,
            overrides: Overrides::default(),
        }
        .into(),
        NodeType::Video => VideoLayer {
            layer: LayerProps::new("", 0.0, 0.0, 320.0, 180.0),
            source: PLACEHOLDER_VIDEO.to_owned(),
            fit: ImageFit::default(),
            stroke: None,
            corner_radius: CornerRadius::default(),
            clip: ClipTiming::new(0.0, 4000.0),
        }
        .into(),
        _ => return None,
    })
}

/// How long a new animation of the given type lasts, in milliseconds.
/// 0 for `show`, `hide`, `audio` (which lasts as long as its file) and
/// types that are not animations.
pub fn default_duration(ty: NodeType) -> f64 {
    use NodeType as T;
    match ty {
        T::Show | T::Hide | T::AnimationGroup | T::Audio => 0.0,
        T::FadeIn | T::FadeOut => 500.0,
        T::GrowIn | T::GrowOut | T::ShrinkIn | T::ShrinkOut => 600.0,
        T::SlideIn | T::SlideOut | T::BlurIn | T::BlurOut | T::RevealIn | T::RevealOut => 700.0,
        T::SpinIn | T::SpinOut => 900.0,
        T::TextIn | T::TextOut => 1000.0,
        T::Counter => 1500.0,
        _ if ty.family() == Family::Animation => 800.0,
        _ => 0.0,
    }
}

/// The easing a new animation of the given type starts with: things that
/// arrive brake into place, things that leave accelerate away, and changes
/// in between ease both ways.
pub fn default_easing(ty: NodeType) -> Easing {
    if ty.is_entrance() || matches!(ty, NodeType::TextIn | NodeType::Counter) {
        Easing::slow_down()
    } else if ty.is_exit() || ty == NodeType::TextOut {
        Easing::accelerate()
    } else {
        Easing::smooth()
    }
}

/// An animation of the given type on `target`, starting at `start`, with a
/// duration, an easing and settings that give a visible result straight away.
///
/// Property animations get a `to` value to move toward (a `move` goes 100
/// pixels right, an `opacity` fades to 0, a `scale` grows to 1.5 and so on)
/// and no `from`, so they start from wherever the layer is.
///
/// `None` when `ty` is not an animation type, or is `animation_group` or
/// `audio`, which have no target; [`add_audio`] adds sound.
pub fn default_animation(ty: NodeType, target: &NodeId, start: f64) -> Option<NodeData> {
    use NodeType as T;
    let start = start.max(0.0);
    let timing =
        Timing::new(target, start, start + default_duration(ty)).with_easing(default_easing(ty));
    let instant = || InstantAnimation::new(target, start);
    Some(match ty {
        T::Move => MoveAnimation {
            timing,
            from: None,
            to: Some(Offset::new(100.0, 0.0)),
        }
        .into(),
        T::Rotate => RotateAnimation {
            timing,
            from: None,
            to: Some(90.0),
        }
        .into(),
        T::Scale => ScaleAnimation {
            timing,
            from: None,
            to: Some(1.5),
        }
        .into(),
        T::Opacity => OpacityAnimation {
            timing,
            from: None,
            to: Some(0.0),
        }
        .into(),
        T::Resize => ResizeAnimation {
            timing,
            from: None,
            to: Some(SizeChange {
                width: Some(200.0),
                height: None,
            }),
            anchor: ResizeAnchor::default(),
        }
        .into(),
        T::Fill => FillAnimation {
            timing,
            from: None,
            to: Some(Paint::Solid(Color::rgb(0x0D, 0x99, 0xFF))),
        }
        .into(),
        T::Stroke => StrokeAnimation {
            timing,
            from: None,
            to: Some(StrokeChange {
                paint: Some(Paint::Solid(Color::BLACK)),
                width: Some(4.0),
            }),
        }
        .into(),
        T::CornerRadius => CornerRadiusAnimation {
            timing,
            from: None,
            to: Some(CornerRadius::Uniform(40.0)),
        }
        .into(),
        T::Blur => BlurAnimation {
            timing,
            from: None,
            to: Some(20.0),
        }
        .into(),
        T::Shadow => ShadowAnimation {
            timing,
            from: None,
            to: Some(ShadowChange {
                color: Some(Color::rgba(0, 0, 0, 0x66)),
                x: Some(0.0),
                y: Some(16.0),
                blur: Some(32.0),
            }),
        }
        .into(),
        T::Glow => GlowAnimation {
            timing,
            from: None,
            to: Some(GlowChange {
                color: Some(Color::rgba(0x0D, 0x99, 0xFF, 0xCC)),
                radius: Some(32.0),
                spread: None,
            }),
        }
        .into(),
        T::Noise => NoiseAnimation {
            timing,
            from: None,
            to: Some(NoiseChange {
                amount: Some(0.3),
                size: None,
            }),
        }
        .into(),
        T::DirectionalBlur => DirectionalBlurAnimation {
            timing,
            from: None,
            to: Some(DirectionalBlurChange {
                amount: Some(30.0),
                angle: None,
            }),
        }
        .into(),
        T::Show => NodeData::Show(instant()),
        T::Hide => NodeData::Hide(instant()),
        T::FadeIn => NodeData::FadeIn(FadePreset { timing }),
        T::FadeOut => NodeData::FadeOut(FadePreset { timing }),
        T::SlideIn | T::SlideOut => {
            let preset = SlidePreset {
                timing,
                direction: Direction::default(),
                distance: 100.0,
                fade: true,
            };
            if ty == T::SlideIn {
                NodeData::SlideIn(preset)
            } else {
                NodeData::SlideOut(preset)
            }
        }
        T::GrowIn => GrowIn {
            timing,
            scale: 0.5,
            fade: true,
        }
        .into(),
        T::GrowOut => GrowOut {
            timing,
            scale: 1.5,
            fade: true,
        }
        .into(),
        T::ShrinkIn => ShrinkIn {
            timing,
            scale: 1.5,
            fade: true,
        }
        .into(),
        T::ShrinkOut => ShrinkOut {
            timing,
            scale: 0.5,
            fade: true,
        }
        .into(),
        T::SpinIn | T::SpinOut => {
            let preset = SpinPreset {
                timing,
                angle: 180.0,
                fade: false,
            };
            if ty == T::SpinIn {
                NodeData::SpinIn(preset)
            } else {
                NodeData::SpinOut(preset)
            }
        }
        T::BlurIn => NodeData::BlurIn(BlurPreset { timing, blur: 20.0 }),
        T::BlurOut => NodeData::BlurOut(BlurPreset { timing, blur: 20.0 }),
        T::RevealIn | T::RevealOut => {
            let preset = RevealPreset {
                timing,
                direction: Direction::Right,
            };
            if ty == T::RevealIn {
                NodeData::RevealIn(preset)
            } else {
                NodeData::RevealOut(preset)
            }
        }
        T::TextIn => NodeData::TextIn(TextAnimation::new(timing)),
        T::TextOut => NodeData::TextOut(TextAnimation::new(timing)),
        T::Counter => CounterAnimation {
            timing,
            from: Some(0.0),
            to: None,
        }
        .into(),
        _ => return None,
    })
}

/// The siblings a new child of `parent` would join, without `skip`.
fn siblings_without<'a>(
    document: &'a Document,
    parent: Option<&NodeId>,
    family: Family,
    skip: &[&NodeId],
) -> Vec<&'a Node> {
    document
        .child_list(parent, family)
        .iter()
        .filter(|id| !skip.contains(id))
        .filter_map(|id| document.get(id))
        .collect()
}

/// `count` fresh indices, in order, for nodes that go to `place` among the
/// children of `parent` (`None` for artboards) in one family.
///
/// When the nodes being placed are already children of that parent, list
/// them in `moving` so their current indices do not count as neighbours.
pub fn indices_at(
    document: &Document,
    parent: Option<&NodeId>,
    family: Family,
    place: &Place,
    count: usize,
    moving: &[&NodeId],
) -> Result<Vec<String>, BuildError> {
    let siblings = siblings_without(document, parent, family, moving);
    let position = |id: &NodeId| {
        siblings
            .iter()
            .position(|sibling| &sibling.id == id)
            .ok_or_else(|| BuildError::NotASibling(id.clone()))
    };
    let (before, after): (Option<&Node>, Option<&Node>) = match place {
        Place::First => (None, siblings.first().copied()),
        Place::Last => (siblings.last().copied(), None),
        Place::Before(id) => {
            let at = position(id)?;
            (
                at.checked_sub(1).and_then(|i| siblings.get(i).copied()),
                siblings.get(at).copied(),
            )
        }
        Place::After(id) => {
            let at = position(id)?;
            (siblings.get(at).copied(), siblings.get(at + 1).copied())
        }
    };
    Ok(index::keys_between(
        before.map(|node| node.index.as_str()),
        after.map(|node| node.index.as_str()),
        count,
    )?)
}

/// A fresh index for one node that goes to `place`. See [`indices_at`].
pub fn index_at(
    document: &Document,
    parent: Option<&NodeId>,
    family: Family,
    place: &Place,
    moving: Option<&NodeId>,
) -> Result<String, BuildError> {
    let moving: Vec<&NodeId> = moving.into_iter().collect();
    let mut indices = indices_at(document, parent, family, place, 1, &moving)?;
    Ok(indices.pop().unwrap_or_else(|| index::FIRST.to_owned()))
}

/// The index that makes a new node the last child of `parent` in its
/// family: the front layer, or the bottom timeline row. Pass `None` as the
/// parent for a new artboard.
pub fn last_index(
    document: &Document,
    parent: Option<&NodeId>,
    family: Family,
) -> Result<String, BuildError> {
    index_at(document, parent, family, &Place::Last, None)
}

fn existing<'a>(document: &'a Document, id: &NodeId) -> Result<&'a Node, BuildError> {
    document
        .get(id)
        .ok_or_else(|| BuildError::UnknownNode(id.clone()))
}

/// How a message names a scene: by its name, the way the person sees it,
/// as in `the scene “Scene 1”`, and not by the file format's word and id. A
/// scene with no name is `a scene`.
fn scene_label(node: &Node) -> String {
    match node.name().trim() {
        "" => "a scene".to_owned(),
        name => format!("the scene “{name}”"),
    }
}

fn layer_of<'a>(document: &'a Document, id: &NodeId) -> Result<&'a Node, BuildError> {
    let node = existing(document, id)?;
    if node.is_layer() {
        Ok(node)
    } else {
        Err(BuildError::NotALayer(node.label()))
    }
}

/// Checks that `parent` may hold a node of type `child`.
fn check_holds(parent: &Node, child: NodeType, child_label: String) -> Result<(), BuildError> {
    let (holds, rule) = match child.family() {
        _ if child == NodeType::Artboard => (false, "an artboard is a root and has no parent"),
        Family::Layer => (
            parent.node_type().holds_layers(),
            "layers go in an artboard, a frame, a group, a mask_group or a component",
        ),
        Family::Animation => (
            parent.node_type().holds_animations(),
            "animations go in an artboard or an animation_group",
        ),
    };
    if holds {
        Ok(())
    } else {
        Err(BuildError::CannotHold {
            child: child_label,
            parent: parent.label(),
            rule,
        })
    }
}

/// Edits that add a new artboard to the right of the existing ones.
///
/// Returns the id of the artboard with the edits.
pub fn add_artboard(
    document: &Document,
    name: &str,
    width: f64,
    height: f64,
) -> Result<(NodeId, Vec<Edit>), BuildError> {
    let mut artboard = Artboard {
        layer: LayerProps::new(name, 0.0, 0.0, width, height),
        duration: 4000.0,
        fill: Some(Paint::Solid(Color::WHITE)),
        guides: Vec::new(),
    };
    (artboard.layer.x, artboard.layer.y) = free_canvas_spot(document);
    let node = Node::new(artboard).with_index(last_index(document, None, Family::Layer)?);
    Ok((node.id.clone(), vec![Edit::add(node)]))
}

/// A name for a copy that does not collide with `taken`. An empty name
/// stays empty. `"Scene 1"` with `"Scene 1"` already taken becomes
/// `"Scene 2"`; a name with no number, `"Hero"`, becomes `"Hero 1"`.
pub fn unique_copy_name(name: &str, taken: &[String]) -> String {
    if name.is_empty() || !taken.iter().any(|other| other == name) {
        return name.to_owned();
    }
    let base = match name.rsplit_once(' ') {
        Some((base, suffix)) if !base.is_empty() && suffix.parse::<u32>().is_ok() => base,
        _ => name,
    };
    let highest = taken
        .iter()
        .filter_map(|other| {
            other
                .strip_prefix(base)?
                .strip_prefix(' ')?
                .parse::<u32>()
                .ok()
        })
        .max()
        .unwrap_or(0);
    format!("{base} {}", highest + 1)
}

/// Where the next artboard goes on the canvas: right of the rightmost one,
/// level with the first.
pub(crate) fn free_canvas_spot(document: &Document) -> (f64, f64) {
    let frames: Vec<Rect> = document
        .artboards()
        .iter()
        .filter_map(|id| document.get(id)?.layer())
        .map(LayerProps::frame)
        .collect();
    match frames.first() {
        None => (0.0, 0.0),
        Some(first) => {
            let right = frames.iter().map(Rect::right).fold(f64::MIN, f64::max);
            (right + ARTBOARD_GAP, first.y)
        }
    }
}

/// Edits that add a layer as the front child of `parent`.
///
/// Returns the id of the new layer with the edits. Use [`default_layer`] to
/// get `data` for a type, or build it by hand.
pub fn add_layer(
    document: &Document,
    parent: &NodeId,
    data: impl Into<NodeData>,
) -> Result<(NodeId, Vec<Edit>), BuildError> {
    let data = data.into();
    let parent_node = existing(document, parent)?;
    let node = Node::new(data).with_parent(parent);
    if !node.is_layer() {
        return Err(BuildError::NotALayer(node.label()));
    }
    check_holds(parent_node, node.node_type(), node.label())?;
    let node = node.with_index(last_index(document, Some(parent), Family::Layer)?);
    Ok((node.id.clone(), vec![Edit::add(node)]))
}

/// Edits that add an animation as the bottom row of its target's artboard,
/// or of the animation group `folder` when one is given.
///
/// Returns the id of the new animation with the edits. Use
/// [`default_animation`] to get `data` for a type, or build it by hand.
pub fn add_animation(
    document: &Document,
    data: impl Into<NodeData>,
    folder: Option<&NodeId>,
) -> Result<(NodeId, Vec<Edit>), BuildError> {
    let node = Node::new(data);
    let Some(target_id) = node.target() else {
        return Err(BuildError::NotAnAnimation(node.label()));
    };
    let target = layer_of(document, target_id)?;
    if !animation_applies_to(node.node_type(), target.node_type()) {
        return Err(BuildError::WrongTarget {
            animation: node.node_type(),
            target: target.label(),
        });
    }
    let parent = match folder {
        Some(folder) => {
            check_holds(existing(document, folder)?, node.node_type(), node.label())?;
            folder.clone()
        }
        None => document
            .artboard_of(target_id)
            .map(|artboard| artboard.id.clone())
            .ok_or_else(|| BuildError::UnknownNode(target_id.clone()))?,
    };
    let index = last_index(document, Some(&parent), Family::Animation)?;
    let node = node.with_parent(parent).with_index(index);
    Ok((node.id.clone(), vec![Edit::add(node)]))
}

/// Edits that add an audio item as the bottom row of the timeline of
/// `place`: an artboard, or an animation group in one.
///
/// Returns the id of the new item with the edits.
pub fn add_audio(
    document: &Document,
    place: &NodeId,
    audio: Audio,
) -> Result<(NodeId, Vec<Edit>), BuildError> {
    let node = Node::new(audio);
    check_holds(existing(document, place)?, node.node_type(), node.label())?;
    let index = last_index(document, Some(place), Family::Animation)?;
    let node = node.with_parent(place).with_index(index);
    Ok((node.id.clone(), vec![Edit::add(node)]))
}

/// Rounds away the noise that trigonometry leaves behind, so that files do
/// not fill up with values like `89.99999999999999`.
fn tidy(value: f64) -> f64 {
    let rounded = (value * 1e6).round() / 1e6;
    if rounded == 0.0 { 0.0 } else { rounded }
}

/// The `x`, `y`, `rotation` and `scale` that give a `width` by `height`
/// layer the transform `local` in its parent's coordinates.
///
/// Layer transforms only ever turn, scale evenly and move, and so do their
/// products, so this is exact.
fn placement(local: Affine, width: f64, height: f64) -> Map<String, Value> {
    let [a, b, ..] = local.0;
    let center = local.apply(Point::new(width / 2.0, height / 2.0));
    let mut fields = Map::new();
    fields.insert("x".into(), json!(tidy(center.x - width / 2.0)));
    fields.insert("y".into(), json!(tidy(center.y - height / 2.0)));
    fields.insert("rotation".into(), json!(tidy(b.atan2(a).to_degrees())));
    fields.insert("scale".into(), json!(tidy(a.hypot(b))));
    fields
}

/// The transform that takes artboard coordinates into the coordinates of
/// `parent`'s children. Identity when the parent is flattened to nothing.
fn into_parent(document: &Document, parent: &NodeId) -> Affine {
    document
        .world_transform(parent)
        .and_then(|world| world.invert())
        .unwrap_or(Affine::IDENTITY)
}

/// Drops ids that are inside another listed node, and repeats.
fn top_level<'a>(document: &Document, ids: &'a [NodeId]) -> Vec<&'a NodeId> {
    let listed: HashSet<&NodeId> = ids.iter().collect();
    let mut seen = HashSet::new();
    ids.iter()
        .filter(|id| seen.insert(*id))
        .filter(|id| {
            !document
                .ancestors(id)
                .any(|ancestor| listed.contains(&ancestor.id))
        })
        .collect()
}

/// Sorts ids into tree order: back to front for layers.
fn in_tree_order<'a>(document: &Document, ids: Vec<&'a NodeId>) -> Vec<&'a NodeId> {
    let position: HashMap<&NodeId, usize> = document
        .nodes()
        .enumerate()
        .map(|(position, node)| (&node.id, position))
        .collect();
    let mut ids = ids;
    ids.sort_by_key(|id| position.get(id).copied().unwrap_or(usize::MAX));
    ids
}

/// Edits that change the place of a node among its siblings.
///
/// Returns no edits when the node is already there.
pub fn reorder(document: &Document, id: &NodeId, step: Reorder) -> Result<Vec<Edit>, BuildError> {
    let node = existing(document, id)?;
    let siblings = document.siblings(id);
    let Some(at) = siblings.iter().position(|sibling| sibling == id) else {
        return Ok(Vec::new());
    };
    let place = match step {
        Reorder::ToFront if at + 1 < siblings.len() => Place::Last,
        Reorder::ToBack if at > 0 => Place::First,
        Reorder::Forward if at + 1 < siblings.len() => Place::After(siblings[at + 1].clone()),
        Reorder::Backward if at > 0 => Place::Before(siblings[at - 1].clone()),
        _ => return Ok(Vec::new()),
    };
    let index = index_at(
        document,
        node.parent.as_ref(),
        node.family(),
        &place,
        Some(id),
    )?;
    Ok(vec![Edit::set(id, "index", index)])
}

/// Edits that move a node under `parent` at `place`.
///
/// With `keep_position`, a layer keeps its place, turn and size on the
/// artboard: its `x`, `y`, `rotation` and `scale` are rewritten for the new
/// parent. Without it those fields are left alone and the layer jumps.
///
/// When a layer moves to another artboard, the animations that target it or
/// its descendants move to the end of that artboard's timeline with it. A
/// layer that moves out of its component stops being overridden by the
/// copies of it.
pub fn move_node(
    document: &Document,
    id: &NodeId,
    parent: &NodeId,
    place: &Place,
    keep_position: bool,
) -> Result<Vec<Edit>, BuildError> {
    let node = existing(document, id)?;
    let parent_node = existing(document, parent)?;
    if node.node_type() == NodeType::Artboard {
        return Err(BuildError::Artboard(
            scene_label(node),
            "moved into another node",
        ));
    }
    check_holds(parent_node, node.node_type(), node.label())?;
    if id == parent || document.is_ancestor(id, parent) {
        return Err(BuildError::IntoItself(node.label()));
    }
    let mut patch = Map::new();
    let index = index_at(document, Some(parent), node.family(), place, Some(id))?;
    if node.parent.as_ref() != Some(parent) {
        patch.insert("parent".into(), json!(parent));
    }
    patch.insert("index".into(), json!(index));
    if keep_position
        && node.parent.as_ref() != Some(parent)
        && let (Some(layer), Some(world)) = (node.layer(), document.world_transform(id))
    {
        let local = into_parent(document, parent) * world;
        patch.extend(placement(local, layer.width, layer.height));
    }
    // A layer that leaves its component is no longer one of the layers the
    // copies of the component override.
    let mut edits = component::forget_overrides_moving(document, id, parent);
    edits.push(Edit::update(id, patch));

    // Animations cannot reach into another artboard, so they come along.
    let from = document.artboard_of(id).map(|artboard| &artboard.id);
    let to = document.artboard_of(parent).map(|artboard| &artboard.id);
    if let (true, Some(from), Some(to)) = (node.is_layer(), from, to)
        && from != to
    {
        let mut moved: HashSet<&NodeId> = HashSet::from([id]);
        moved.extend(document.walk(id, Family::Layer).map(|(_, node)| &node.id));
        let followers: Vec<&Node> = document
            .walk(from, Family::Animation)
            .map(|(_, node)| node)
            .filter(|node| node.target().is_some_and(|target| moved.contains(target)))
            .collect();
        let indices = indices_at(
            document,
            Some(to),
            Family::Animation,
            &Place::Last,
            followers.len(),
            &[],
        )?;
        for (follower, index) in followers.into_iter().zip(indices) {
            edits.push(Edit::update(
                &follower.id,
                [("parent", json!(to)), ("index", json!(index))],
            ));
        }
    }
    Ok(edits)
}

/// Edits that wrap layers in a new group.
///
/// The group takes the place of the frontmost of the layers, and its box is
/// the smallest one around all of them. The layers keep their place on the
/// artboard and their order. Layers inside another listed layer come along
/// with it. Returns the id of the group with the edits.
pub fn group(
    document: &Document,
    ids: &[NodeId],
    kind: GroupKind,
) -> Result<(NodeId, Vec<Edit>), BuildError> {
    let ids = in_tree_order(document, top_level(document, ids));
    let front = *ids.last().ok_or(BuildError::Empty)?;
    let mut artboards = HashSet::new();
    for id in &ids {
        let node = layer_of(document, id)?;
        if node.node_type() == NodeType::Artboard {
            let what = if kind == GroupKind::Frame {
                "put in a frame"
            } else {
                "put in a group"
            };
            return Err(BuildError::Artboard(scene_label(node), what));
        }
        artboards.insert(document.artboard_of(id).map(|artboard| &artboard.id));
    }
    if artboards.len() > 1 {
        return Err(BuildError::DifferentArtboards);
    }
    let front_node = existing(document, front)?;
    let parent = front_node
        .parent
        .clone()
        .ok_or_else(|| BuildError::UnknownNode(front.clone()))?;

    // The box around every layer, measured in the new parent's coordinates.
    let to_parent = into_parent(document, &parent);
    let corners = ids.iter().flat_map(|id| {
        let world = document.world_transform(id).unwrap_or(Affine::IDENTITY);
        let size = document
            .get(id)
            .and_then(Node::layer)
            .map_or(Rect::default(), |layer| {
                Rect::new(0.0, 0.0, layer.width, layer.height)
            });
        size.corners()
            .map(|corner| (to_parent * world).apply(corner))
    });
    let frame = Rect::bounding(corners).unwrap_or_default();
    let frame = Rect::new(
        tidy(frame.x),
        tidy(frame.y),
        tidy(frame.width),
        tidy(frame.height),
    );

    let (name, data): (&str, NodeData) = match kind {
        GroupKind::Group => ("Group", Group::default().into()),
        GroupKind::Frame => (
            "Frame",
            FrameLayer {
                clip: false,
                ..FrameLayer::default()
            }
            .into(),
        ),
        GroupKind::Mask => ("Mask group", MaskGroup::default().into()),
        GroupKind::Component => ("Component", Component::default().into()),
    };
    let mut node = Node::new(data)
        .with_parent(parent)
        .with_index(front_node.index.clone());
    if let Some(layer) = node.data.layer_mut() {
        *layer = LayerProps::new(name, frame.x, frame.y, frame.width, frame.height);
    }
    let group_id = node.id.clone();
    let mut edits = vec![Edit::add(node)];

    let into_group = Affine::translate(-frame.x, -frame.y) * to_parent;
    let indices = index::keys_between(None, None, ids.len())?;
    for (id, index) in ids.into_iter().zip(indices) {
        let mut patch = Map::new();
        patch.insert("parent".into(), json!(group_id));
        patch.insert("index".into(), json!(index));
        if let (Some(layer), Some(world)) = (
            document.get(id).and_then(Node::layer),
            document.world_transform(id),
        ) {
            patch.extend(placement(into_group * world, layer.width, layer.height));
        }
        edits.push(Edit::update(id, patch));
    }
    Ok((group_id, edits))
}

/// Edits that put animations in a new timeline folder.
///
/// The folder takes the row of the first of the animations. Returns the id
/// of the folder with the edits.
pub fn group_animations(
    document: &Document,
    ids: &[NodeId],
    name: &str,
) -> Result<(NodeId, Vec<Edit>), BuildError> {
    let ids = in_tree_order(document, top_level(document, ids));
    let first = *ids.first().ok_or(BuildError::Empty)?;
    let mut artboards = HashSet::new();
    for id in &ids {
        let node = existing(document, id)?;
        if !node.is_animation() {
            return Err(BuildError::NotAnAnimation(node.label()));
        }
        artboards.insert(document.artboard_of(id).map(|artboard| &artboard.id));
    }
    if artboards.len() > 1 {
        return Err(BuildError::DifferentArtboards);
    }
    let first_node = existing(document, first)?;
    let parent = first_node
        .parent
        .clone()
        .ok_or_else(|| BuildError::UnknownNode(first.clone()))?;
    let folder = Node::new(AnimationGroup {
        name: name.to_owned(),
    })
    .with_parent(parent)
    .with_index(first_node.index.clone());
    let folder_id = folder.id.clone();
    let mut edits = vec![Edit::add(folder)];
    let indices = index::keys_between(None, None, ids.len())?;
    for (id, index) in ids.into_iter().zip(indices) {
        edits.push(Edit::update(
            id,
            [("parent", json!(folder_id)), ("index", json!(index))],
        ));
    }
    Ok((folder_id, edits))
}

/// Edits that dissolve a frame, a group, a mask group or an animation
/// folder.
///
/// The children take the group's place among its siblings, in their order.
/// Layers keep their place, turn and size on the artboard. What the group
/// itself added is lost with it: its opacity, effects, fill, stroke, clip
/// and mask, the animations that targeted it, and what copies of its
/// component overrode on it. Dissolving a frame is what Figma's Ungroup
/// does to one.
pub fn ungroup(document: &Document, id: &NodeId) -> Result<Vec<Edit>, BuildError> {
    let node = existing(document, id)?;
    let family = match node.node_type() {
        NodeType::Frame | NodeType::Group | NodeType::MaskGroup => Family::Layer,
        NodeType::AnimationGroup => Family::Animation,
        _ => return Err(BuildError::NotAGroup(node.label())),
    };
    let parent = node
        .parent
        .clone()
        .ok_or_else(|| BuildError::UnknownNode(id.clone()))?;
    let children: Vec<&Node> = document.child_nodes(id, family).collect();
    let indices = indices_at(
        document,
        Some(&parent),
        family,
        &Place::After(id.clone()),
        children.len(),
        &[],
    )?;
    let group_transform = node.layer().map(LayerProps::transform);
    let mut edits = component::forget_overrides_of(document, id);
    edits.reserve(children.len() + 1);
    for (child, index) in children.into_iter().zip(indices) {
        let mut patch = Map::new();
        patch.insert("parent".into(), json!(parent));
        patch.insert("index".into(), json!(index));
        if let (Some(layer), Some(outer)) = (child.layer(), group_transform) {
            patch.extend(placement(
                outer * layer.transform(),
                layer.width,
                layer.height,
            ));
        }
        edits.push(Edit::update(&child.id, patch));
    }
    edits.push(Edit::remove(id));
    Ok(edits)
}

/// Edits that turn a frame into a plain group in place.
///
/// The group keeps the frame's name, box, place in the tree, effects and
/// animations, and everything inside it stays where it is. What only a frame
/// has is dropped: its fill, stroke, rounded corners and clipping.
pub fn frame_to_group(document: &Document, id: &NodeId) -> Result<Vec<Edit>, BuildError> {
    let node = existing(document, id)?;
    let NodeData::Frame(frame) = &node.data else {
        return Err(BuildError::NotAFrame(node.label()));
    };
    let group = Group {
        layer: frame.layer.clone(),
        ..Group::default()
    };
    // Type changes between group-like layers go through a patch, as an
    // update from an agent does.
    let mut patch = Map::new();
    patch.insert("type".into(), json!("group"));
    patch.insert("fill".into(), Value::Null);
    patch.insert("stroke".into(), Value::Null);
    patch.insert("corner_radius".into(), json!(group.corner_radius));
    patch.insert("clip".into(), json!(group.clip));
    Ok(vec![Edit::update(id, patch)])
}

/// Edits that remove nodes, leaving out the ones that go anyway because a
/// listed node contains them or is their target.
///
/// A component that goes, listed or inside a listed node, first has its
/// instances detached (see [`detach`]), so that they keep their look as
/// plain groups. Instances that overrode a layer that goes lose that
/// override (see [`overrides_lost_by_removing`]). It all happens in the one
/// batch.
pub fn remove(document: &Document, ids: &[NodeId]) -> Vec<Edit> {
    remove_with_losses(document, ids).0
}

/// [`remove`], with what detaching cannot keep of the look of each
/// instance of `document` it detaches, in the order they are detached
/// (see [`detach_losses`]): nothing for those that look the same.
/// Detaching an instance can copy instances of other components that go
/// out of its component, which are detached too; they are part of the
/// group that takes its place, so what is lost there counts toward it.
pub fn remove_with_losses(
    document: &Document,
    ids: &[NodeId],
) -> (Vec<Edit>, Vec<(NodeId, Vec<DetachLoss>)>) {
    let listed: HashSet<&NodeId> = ids.iter().collect();
    let removed: Vec<&NodeId> = top_level(document, ids)
        .into_iter()
        .filter(|id| document.contains(id))
        .filter(|id| {
            // An animation goes with its target, or with a listed layer
            // that contains its target.
            document
                .get(id)
                .and_then(Node::target)
                .is_none_or(|target| {
                    !listed.contains(target)
                        && !document
                            .ancestors(target)
                            .any(|ancestor| listed.contains(&ancestor.id))
                })
        })
        .collect();
    // The copies that overrode a layer that goes forget it, before it goes.
    let mut edits: Vec<Edit> = overrides_lost_by_removing(document, ids)
        .iter()
        .map(|lost| component::clear_overrides(&lost.instance, &lost.layers))
        .collect();
    let (detached, losses) = component::detach_orphans(document, &removed);
    edits.extend(detached);
    edits.extend(removed.into_iter().map(Edit::remove));
    (edits, losses)
}

/// A copy of `node` under a fresh id, recorded in `ids`.
fn copy_of(node: &Node, ids: &mut HashMap<NodeId, NodeId>) -> Node {
    let copy = node.clone().with_id(NodeId::generate());
    ids.insert(node.id.clone(), copy.id.clone());
    copy
}

/// Edits that copy a layer with everything in it and every animation that
/// targets the layer or something in it.
///
/// A component that is copied becomes a new component, and the instances
/// copied with it show the new one; an instance copied without its
/// component shows the same component as before.
///
/// The copy of `root` goes under `parent` at `place` (for an artboard both
/// are ignored: the copy is placed to the right of the existing artboards).
/// Copied animations go to the end of the timeline of the copy's artboard;
/// when a whole artboard is copied its timeline is copied as it is, folders
/// included.
///
/// Returns the edits with a map from every copied node's id to the id of
/// its copy.
pub fn clone_subtree(
    document: &Document,
    root: &NodeId,
    parent: &NodeId,
    place: &Place,
) -> Result<(Vec<Edit>, HashMap<NodeId, NodeId>), BuildError> {
    let source = layer_of(document, root)?;
    let mut ids = HashMap::new();
    let mut copies = Vec::new();

    let mut top = copy_of(source, &mut ids);
    if source.node_type() == NodeType::Artboard {
        top.index = last_index(document, None, Family::Layer)?;
        if let Some(layer) = top.data.layer_mut() {
            (layer.x, layer.y) = free_canvas_spot(document);
            // A second "Scene 1" is how two scenes end up with the same
            // name. The copy takes the next free number.
            let taken: Vec<String> = document
                .artboards()
                .iter()
                .filter_map(|id| Some(document.get(id)?.name().to_owned()))
                .collect();
            layer.name = unique_copy_name(&layer.name, &taken);
        }
    } else {
        check_holds(existing(document, parent)?, top.node_type(), source.label())?;
        top.parent = Some(parent.clone());
        top.index = index_at(document, Some(parent), Family::Layer, place, None)?;
    }
    copies.push(top);
    for (_, layer) in document.walk(root, Family::Layer) {
        copies.push(copy_of(layer, &mut ids));
    }

    if source.node_type() == NodeType::Artboard {
        for (_, animation) in document.walk(root, Family::Animation) {
            copies.push(copy_of(animation, &mut ids));
        }
    } else {
        let artboard = |id: &NodeId| document.artboard_of(id).map(|artboard| artboard.id.clone());
        let (Some(from), Some(to)) = (artboard(root), artboard(parent)) else {
            return Err(BuildError::UnknownNode(parent.clone()));
        };
        let followers: Vec<&Node> = document
            .walk(&from, Family::Animation)
            .map(|(_, node)| node)
            .filter(|node| node.target().is_some_and(|target| ids.contains_key(target)))
            .collect();
        let indices = indices_at(
            document,
            Some(&to),
            Family::Animation,
            &Place::Last,
            followers.len(),
            &[],
        )?;
        for (follower, index) in followers.into_iter().zip(indices) {
            let mut copy = copy_of(follower, &mut ids);
            copy.parent = Some(to.clone());
            copy.index = index;
            copies.push(copy);
        }
    }

    // Point every copy at the copies of its parent and target. The top copy
    // has its parent set already, and that parent is not a copy.
    for copy in copies.iter_mut().skip(1) {
        if let Some(parent) = copy.parent.as_ref().and_then(|parent| ids.get(parent)) {
            copy.parent = Some(parent.clone());
        }
    }
    for copy in &mut copies {
        if let Some(target) = copy.target().and_then(|target| ids.get(target)) {
            copy.data.set_target(target.clone());
        }
        // A copied component is a new component, and the instances copied
        // with it show the copy. Instances of components that were not
        // copied keep showing the same one.
        if let Some(component) = copy.component().and_then(|component| ids.get(component)) {
            copy.data.set_component(component.clone());
        }
        // What an instance overrides in a copied component is overridden
        // in the copy of it. An instance of a component that was not
        // copied keeps the layers it names.
        copy.data.rename_overridden(|layer| ids.get(layer).cloned());
    }
    Ok((copies.into_iter().map(Edit::add).collect(), ids))
}

/// Edits that duplicate nodes in place.
///
/// A layer is copied with everything in it and with the animations that
/// target it, and the copy sits just in front of the original. An artboard
/// is copied whole, to the right of the others. An animation is copied onto
/// the next timeline row, aimed at the same layer; a folder is copied with
/// its animations. Nodes inside another listed node are copied once, with it.
/// The copies of instances show the copy of their component when it is
/// duplicated along with them, and the same component otherwise.
///
/// Returns the edits with a map from every copied node's id to the id of
/// its copy.
pub fn duplicate(
    document: &Document,
    ids: &[NodeId],
) -> Result<(Vec<Edit>, HashMap<NodeId, NodeId>), BuildError> {
    let mut edits = Vec::new();
    let mut map = HashMap::new();
    // Work on a scratch copy so that each duplicate sees the ones before it,
    // which keeps their indices and canvas spots from colliding.
    let mut scratch = document.clone();
    for id in top_level(document, ids) {
        let node = existing(&scratch, id)?;
        let (step, step_map) = match (node.family(), node.parent.clone()) {
            (Family::Layer, None) => clone_subtree(&scratch, id, id, &Place::Last)?,
            (Family::Layer, Some(parent)) => {
                clone_subtree(&scratch, id, &parent, &Place::After(id.clone()))?
            }
            (Family::Animation, parent) => duplicate_animation(&scratch, node, parent.as_ref())?,
        };
        // The helpers above only ever produce valid batches.
        if scratch.apply(&step).is_ok() {
            edits.extend(step);
            map.extend(step_map);
        }
    }
    if edits.is_empty() && ids.is_empty() {
        return Err(BuildError::Empty);
    }
    // A component duplicated in the same step as its instances is a new
    // component, and the copies of those instances show it, as when they
    // are copied in one group.
    for edit in &mut edits {
        if let Edit::Add { node } = edit
            && let Some(main) = node.component().and_then(|main| map.get(main)).cloned()
        {
            node.data.set_component(main);
            node.data.rename_overridden(|layer| map.get(layer).cloned());
        }
    }
    Ok((edits, map))
}

/// Copies an animation, or a folder with what is in it, onto the next row.
fn duplicate_animation(
    document: &Document,
    node: &Node,
    parent: Option<&NodeId>,
) -> Result<(Vec<Edit>, HashMap<NodeId, NodeId>), BuildError> {
    let mut ids = HashMap::new();
    let mut top = copy_of(node, &mut ids);
    if let NodeData::AnimationGroup(group) = &mut top.data {
        let taken: Vec<String> = document
            .nodes()
            .filter(|other| other.node_type() == NodeType::AnimationGroup)
            .map(|other| other.name().to_owned())
            .collect();
        group.name = unique_copy_name(&group.name, &taken);
    }
    top.index = index_at(
        document,
        parent,
        Family::Animation,
        &Place::After(node.id.clone()),
        None,
    )?;
    let mut copies = vec![top];
    for (_, inner) in document.walk(&node.id, Family::Animation) {
        let mut copy = copy_of(inner, &mut ids);
        copy.parent = copy.parent.and_then(|parent| ids.get(&parent).cloned());
        copies.push(copy);
    }
    Ok((copies.into_iter().map(Edit::add).collect(), ids))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(text: &str) -> NodeId {
        NodeId::from(text)
    }

    fn add(value: Value) -> Edit {
        Edit::add(Node::from_value(value).unwrap())
    }

    /// One artboard: a turned group "card" with two rects, a loose rect in
    /// front of it, a fade on "r1", a move on "card" in a folder. A second,
    /// empty artboard.
    fn sample() -> Document {
        let mut document = Document::new("Sample");
        document
            .apply(&[
                add(json!({ "id": "ab", "index": "a0", "type": "artboard", "width": 800, "height": 600 })),
                add(json!({ "id": "ab2", "index": "a1", "type": "artboard", "x": 900, "width": 400, "height": 300 })),
                add(json!({ "id": "card", "parent": "ab", "index": "a0", "type": "group",
                            "x": 100, "y": 100, "width": 200, "height": 200, "rotation": 90 })),
                add(json!({ "id": "r1", "parent": "card", "index": "a0", "type": "rect",
                            "x": 0, "y": 0, "width": 100, "height": 50 })),
                add(json!({ "id": "r2", "parent": "card", "index": "a1", "type": "rect",
                            "x": 50, "y": 75, "width": 100, "height": 50, "scale": 2 })),
                add(json!({ "id": "loose", "parent": "ab", "index": "a1", "type": "rect",
                            "x": 500, "y": 400, "width": 60, "height": 40 })),
                add(json!({ "id": "fade", "parent": "ab", "index": "a0", "type": "fade_in",
                            "target": "r1", "start": 0, "end": 500 })),
                add(json!({ "id": "folder", "parent": "ab", "index": "a1", "type": "animation_group", "name": "Intro" })),
                add(json!({ "id": "move", "parent": "folder", "index": "a0", "type": "move",
                            "target": "card", "start": 0, "end": 500, "to": { "x": 100 } })),
            ])
            .unwrap();
        document
    }

    /// Applies edits to a copy and checks that they undo cleanly.
    fn applied(document: &Document, edits: &[Edit]) -> Document {
        let mut result = document.clone();
        let inverse = result.apply(edits).unwrap();
        result.validate().unwrap();
        let mut undone = result.clone();
        undone.apply(&inverse).unwrap();
        assert_eq!(&undone, document);
        result
    }

    fn close(a: Affine, b: Affine) -> bool {
        a.0.iter().zip(b.0).all(|(a, b)| (a - b).abs() < 1e-4)
    }

    fn order(document: &Document, parent: &str, family: Family) -> Vec<String> {
        document
            .children(&id(parent), family)
            .iter()
            .map(NodeId::to_string)
            .collect()
    }

    #[test]
    fn a_new_frame_shows_on_a_new_white_scene() {
        // A white frame on a white scene looks like nothing was drawn.
        let scene = default_layer(NodeType::Artboard).unwrap();
        let frame = default_layer(NodeType::Frame).unwrap();
        let (Some(scene), Some(frame)) = (scene.fill(), frame.fill()) else {
            panic!("a new scene and a new frame both have a fill");
        };
        assert_ne!(scene, frame);
        assert_eq!(frame.as_solid(), Some(SHAPE_FILL));
    }

    #[test]
    fn every_layer_type_has_a_valid_default() {
        let mut document = sample();
        let mut component = None;
        for ty in NodeType::ALL
            .iter()
            .filter(|ty| ty.family() == Family::Layer)
        {
            let mut data = default_layer(*ty).unwrap();
            assert_eq!(data.node_type(), *ty);
            // An instance needs a real component: the one added before it.
            if let (NodeData::Instance(instance), Some(component)) = (&mut data, &component) {
                assert_eq!(instance.component, id(PLACEHOLDER_COMPONENT));
                instance.component = NodeId::clone(component);
            }
            let (new, edits) = if *ty == NodeType::Artboard {
                add_artboard(&document, "Next", 640.0, 360.0).unwrap()
            } else {
                add_layer(&document, &id("ab"), data).unwrap()
            };
            if *ty == NodeType::Component {
                component = Some(new);
            }
            document = applied(&document, &edits);
        }
        assert!(default_layer(NodeType::FadeIn).is_none());
        // Each new layer went in front of the one before.
        let layers = document.children(&id("ab"), Family::Layer);
        assert_eq!(layers.len(), 2 + 12);
        assert_eq!(layers[..2], [id("card"), id("loose")]);
    }

    #[test]
    fn every_animation_type_has_a_valid_default() {
        let mut document = sample();
        let (text, edits) =
            add_layer(&document, &id("ab"), default_layer(NodeType::Text).unwrap()).unwrap();
        document = applied(&document, &edits);
        for ty in NodeType::ALL
            .iter()
            .filter(|ty| ty.family() == Family::Animation)
        {
            if matches!(ty, NodeType::AnimationGroup | NodeType::Audio) {
                assert!(default_animation(*ty, &text, 0.0).is_none());
                continue;
            }
            let target = if animation_applies_to(*ty, NodeType::Text) {
                text.clone()
            } else {
                id("r1")
            };
            let data = default_animation(*ty, &target, 250.0).unwrap();
            assert_eq!(data.node_type(), *ty);
            let (start, end) = data.span().unwrap();
            assert_eq!(start, 250.0);
            assert_eq!(end - start, default_duration(*ty));
            let (new, edits) = add_animation(&document, data, None).unwrap();
            document = applied(&document, &edits);
            assert_eq!(
                document.children(&id("ab"), Family::Animation).last(),
                Some(&new)
            );
        }
        assert!(default_animation(NodeType::Rect, &text, 0.0).is_none());
        assert_eq!(default_easing(NodeType::SlideIn), Easing::slow_down());
        assert_eq!(default_easing(NodeType::SlideOut), Easing::accelerate());
        assert_eq!(default_easing(NodeType::Move), Easing::smooth());
        assert_eq!(default_duration(NodeType::Show), 0.0);
    }

    #[test]
    fn audio_goes_on_the_bottom_row_of_a_timeline() {
        let document = sample();
        let audio = Audio {
            name: "Music".into(),
            source: "assets/music.mp3".into(),
            clip: ClipTiming::new(0.0, 3000.0),
        };
        let (new, edits) = add_audio(&document, &id("ab"), audio.clone()).unwrap();
        let document = applied(&document, &edits);
        assert_eq!(
            document.children(&id("ab"), Family::Animation).last(),
            Some(&new)
        );
        assert_eq!(document.get(&new).unwrap().data.span(), Some((0.0, 3000.0)));
        // Not inside a layer.
        assert!(matches!(
            add_audio(&document, &id("r1"), audio),
            Err(BuildError::CannotHold { .. })
        ));
    }

    #[test]
    fn adding_checks_parents_and_targets() {
        let document = sample();
        let rect = || default_layer(NodeType::Rect).unwrap();
        assert!(matches!(
            add_layer(&document, &id("r1"), rect()),
            Err(BuildError::CannotHold { .. })
        ));
        assert!(matches!(
            add_layer(&document, &id("nope"), rect()),
            Err(BuildError::UnknownNode(_))
        ));
        assert!(matches!(
            add_layer(
                &document,
                &id("ab"),
                default_animation(NodeType::FadeIn, &id("r1"), 0.0).unwrap()
            ),
            Err(BuildError::NotALayer(_))
        ));
        assert!(matches!(
            add_animation(&document, rect(), None),
            Err(BuildError::NotAnAnimation(_))
        ));
        let on = |ty: NodeType, target: &str| default_animation(ty, &id(target), 0.0).unwrap();
        assert!(matches!(
            add_animation(&document, on(NodeType::TextIn, "r1"), None),
            Err(BuildError::WrongTarget { .. })
        ));
        assert!(matches!(
            add_animation(&document, on(NodeType::FadeIn, "fade"), None),
            Err(BuildError::NotALayer(_))
        ));
        assert!(matches!(
            add_animation(&document, on(NodeType::FadeIn, "r1"), Some(&id("card"))),
            Err(BuildError::CannotHold { .. })
        ));
        let (_, edits) =
            add_animation(&document, on(NodeType::FadeIn, "r1"), Some(&id("folder"))).unwrap();
        let result = applied(&document, &edits);
        assert_eq!(result.children(&id("folder"), Family::Animation).len(), 2);
    }

    #[test]
    fn new_artboards_line_up_to_the_right() {
        let document = sample();
        let (new, edits) = add_artboard(&document, "Third", 500.0, 500.0).unwrap();
        let result = applied(&document, &edits);
        let layer = result.get(&new).unwrap().layer().unwrap();
        assert_eq!((layer.x, layer.y), (900.0 + 400.0 + ARTBOARD_GAP, 0.0));
        assert_eq!(result.artboards().last(), Some(&new));

        let (_, edits) = add_artboard(&Document::new("Empty"), "First", 500.0, 500.0).unwrap();
        let Edit::Add { node } = &edits[0] else {
            panic!()
        };
        assert_eq!((node.layer().unwrap().x, node.index.as_str()), (0.0, "a0"));
    }

    #[test]
    fn indices_land_at_the_requested_place() {
        let document = sample();
        let at = |place: Place| {
            index_at(&document, Some(&id("card")), Family::Layer, &place, None).unwrap()
        };
        assert_eq!(at(Place::First), "Zz");
        assert_eq!(at(Place::Last), "a2");
        assert_eq!(at(Place::Before(id("r2"))), "a0V");
        assert_eq!(at(Place::After(id("r1"))), "a0V");
        assert_eq!(at(Place::After(id("r2"))), "a2");
        assert_eq!(last_index(&document, None, Family::Layer).unwrap(), "a2");
        assert_eq!(
            last_index(&document, Some(&id("r1")), Family::Layer).unwrap(),
            "a0"
        );
        assert_eq!(
            indices_at(
                &document,
                Some(&id("card")),
                Family::Layer,
                &Place::Last,
                3,
                &[]
            )
            .unwrap(),
            ["a2", "a3", "a4"]
        );
        assert!(matches!(
            index_at(
                &document,
                Some(&id("card")),
                Family::Layer,
                &Place::After(id("loose")),
                None
            ),
            Err(BuildError::NotASibling(_))
        ));
        // A node that is being moved does not count as its own neighbour.
        assert_eq!(
            index_at(
                &document,
                Some(&id("card")),
                Family::Layer,
                &Place::Last,
                Some(&id("r2"))
            )
            .unwrap(),
            "a1"
        );
    }

    #[test]
    fn reorder_steps_through_the_siblings() {
        let mut document = sample();
        let (third, edits) = add_layer(
            &document,
            &id("card"),
            default_layer(NodeType::Star).unwrap(),
        )
        .unwrap();
        document = applied(&document, &edits);
        let third = third.to_string();
        let step = |document: &Document, target: &str, step: Reorder| {
            let edits = reorder(document, &id(target), step).unwrap();
            (applied(document, &edits), edits.len())
        };
        assert_eq!(
            order(&document, "card", Family::Layer),
            ["r1", "r2", third.as_str()]
        );

        let (document, _) = step(&document, "r1", Reorder::Forward);
        assert_eq!(
            order(&document, "card", Family::Layer),
            ["r2", "r1", third.as_str()]
        );
        let (document, _) = step(&document, "r1", Reorder::ToFront);
        assert_eq!(
            order(&document, "card", Family::Layer),
            ["r2", third.as_str(), "r1"]
        );
        let (document, changes) = step(&document, "r1", Reorder::Forward);
        assert_eq!(changes, 0, "already in front");
        let (document, _) = step(&document, "r1", Reorder::Backward);
        assert_eq!(
            order(&document, "card", Family::Layer),
            ["r2", "r1", third.as_str()]
        );
        let (document, _) = step(&document, &third, Reorder::ToBack);
        assert_eq!(
            order(&document, "card", Family::Layer),
            [third.as_str(), "r2", "r1"]
        );
        let (document, changes) = step(&document, &third, Reorder::ToBack);
        assert_eq!(changes, 0);
        // Timeline rows reorder the same way, and so do artboards.
        let (document, _) = step(&document, "fade", Reorder::ToFront);
        assert_eq!(
            order(&document, "ab", Family::Animation),
            ["folder", "fade"]
        );
        let (document, _) = step(&document, "ab", Reorder::Forward);
        assert_eq!(document.artboards(), [id("ab2"), id("ab")]);
        assert!(reorder(&document, &id("nope"), Reorder::ToFront).is_err());
    }

    #[test]
    fn moving_with_keep_position_preserves_the_world_transform() {
        let document = sample();
        let before = document.world_transform(&id("r2")).unwrap();
        let edits = move_node(&document, &id("r2"), &id("ab"), &Place::Last, true).unwrap();
        let moved = applied(&document, &edits);
        assert_eq!(order(&moved, "ab", Family::Layer), ["card", "loose", "r2"]);
        assert!(close(moved.world_transform(&id("r2")).unwrap(), before));
        let layer = moved.get(&id("r2")).unwrap().layer().unwrap();
        assert_eq!((layer.rotation, layer.scale), (90.0, 2.0));

        // And back into the turned group.
        let edits = move_node(&moved, &id("r2"), &id("card"), &Place::First, true).unwrap();
        let back = applied(&moved, &edits);
        assert!(close(back.world_transform(&id("r2")).unwrap(), before));
        assert_eq!(order(&back, "card", Family::Layer), ["r2", "r1"]);

        // Without keep_position the fields are left alone.
        let edits = move_node(&document, &id("r2"), &id("ab"), &Place::Last, false).unwrap();
        let jumped = applied(&document, &edits);
        assert_eq!(jumped.get(&id("r2")).unwrap().layer().unwrap().x, 50.0);
    }

    #[test]
    fn moving_within_a_parent_only_changes_the_index() {
        let document = sample();
        let edits = move_node(&document, &id("r2"), &id("card"), &Place::First, true).unwrap();
        assert_eq!(edits.len(), 1);
        let Edit::Update { patch, .. } = &edits[0] else {
            panic!()
        };
        assert_eq!(patch.keys().collect::<Vec<_>>(), ["index"]);
        let moved = applied(&document, &edits);
        assert_eq!(order(&moved, "card", Family::Layer), ["r2", "r1"]);
    }

    #[test]
    fn moving_to_another_artboard_takes_the_animations_along() {
        let document = sample();
        let edits = move_node(&document, &id("card"), &id("ab2"), &Place::Last, false).unwrap();
        let moved = applied(&document, &edits);
        assert_eq!(moved.artboard_of(&id("r1")).unwrap().id, id("ab2"));
        // Both the fade on "r1" (inside the card) and the move on the card
        // follow; the emptied folder stays behind.
        assert_eq!(order(&moved, "ab2", Family::Animation), ["fade", "move"]);
        assert_eq!(order(&moved, "ab", Family::Animation), ["folder"]);
    }

    #[test]
    fn moves_that_make_no_sense_are_refused() {
        let document = sample();
        let attempt = |node: &str, parent: &str| {
            move_node(&document, &id(node), &id(parent), &Place::Last, true).unwrap_err()
        };
        assert!(matches!(attempt("card", "card"), BuildError::IntoItself(_)));
        assert!(matches!(attempt("ab", "ab2"), BuildError::Artboard(..)));
        assert!(matches!(
            attempt("r1", "loose"),
            BuildError::CannotHold { .. }
        ));
        assert!(matches!(
            attempt("fade", "card"),
            BuildError::CannotHold { .. }
        ));
        assert!(matches!(
            attempt("r1", "folder"),
            BuildError::CannotHold { .. }
        ));
        assert!(matches!(attempt("nope", "ab"), BuildError::UnknownNode(_)));
        let mut nested = document.clone();
        let (inner, edits) = add_layer(
            &document,
            &id("card"),
            default_layer(NodeType::Group).unwrap(),
        )
        .unwrap();
        nested.apply(&edits).unwrap();
        assert!(matches!(
            move_node(&nested, &id("card"), &inner, &Place::Last, true),
            Err(BuildError::IntoItself(_))
        ));
        // An animation can move into a folder.
        let edits = move_node(&document, &id("fade"), &id("folder"), &Place::First, true).unwrap();
        let moved = applied(&document, &edits);
        assert_eq!(order(&moved, "folder", Family::Animation), ["fade", "move"]);
    }

    #[test]
    fn grouping_keeps_layers_where_they_are() {
        let document = sample();
        let world =
            |document: &Document, layer: &str| document.world_transform(&id(layer)).unwrap();
        let (group_id, edits) =
            group(&document, &[id("loose"), id("r2")], GroupKind::Group).unwrap();
        let grouped = applied(&document, &edits);

        // The group replaces the frontmost layer, "loose", in the artboard.
        assert_eq!(
            order(&grouped, "ab", Family::Layer),
            ["card", group_id.as_str()]
        );
        assert_eq!(
            order(&grouped, group_id.as_str(), Family::Layer),
            ["r2", "loose"]
        );
        for layer in ["r2", "loose"] {
            assert!(
                close(world(&grouped, layer), world(&document, layer)),
                "{layer}"
            );
        }
        // Its box wraps both: "r2" covers x 150..250, y 100..300 on the
        // artboard (turned and doubled), "loose" 500..560, 400..440.
        let frame = grouped.get(&group_id).unwrap().layer().unwrap().frame();
        assert_eq!(frame, Rect::new(150.0, 100.0, 410.0, 340.0));
        assert_eq!(grouped.get(&group_id).unwrap().name(), "Group");
    }

    #[test]
    fn grouping_inside_a_turned_parent_measures_in_that_parent() {
        let document = sample();
        let before = document.world_transform(&id("r1")).unwrap();
        let (group_id, edits) = group(&document, &[id("r1")], GroupKind::Mask).unwrap();
        let grouped = applied(&document, &edits);
        assert_eq!(
            grouped.get(&group_id).unwrap().node_type(),
            NodeType::MaskGroup
        );
        assert_eq!(grouped.get(&group_id).unwrap().parent, Some(id("card")));
        assert_eq!(
            grouped.get(&group_id).unwrap().layer().unwrap().frame(),
            Rect::new(0.0, 0.0, 100.0, 50.0)
        );
        assert!(close(grouped.world_transform(&id("r1")).unwrap(), before));
        // The fade still finds its target.
        assert_eq!(grouped.animations_targeting(&id("r1")).len(), 1);
    }

    #[test]
    fn what_is_said_about_scenes_says_scene_and_names_it_by_its_name() {
        let mut document = sample();
        let said = |error: BuildError| error.to_string();
        // A scene without a name is just "a scene", not the file format's
        // word with an id.
        assert_eq!(
            said(group(&document, &[id("ab")], GroupKind::Group).unwrap_err()),
            "a scene cannot be put in a group; only layers can"
        );
        document
            .apply(&[Edit::set("ab", "name", "Scene 1")])
            .unwrap();
        let messages = [
            said(group(&document, &[id("ab")], GroupKind::Group).unwrap_err()),
            said(move_node(&document, &id("ab"), &id("ab2"), &Place::Last, true).unwrap_err()),
            said(make_component(&document, &[id("ab")]).unwrap_err()),
        ];
        assert_eq!(
            messages,
            [
                "the scene “Scene 1” cannot be put in a group; only layers can",
                "the scene “Scene 1” cannot be moved into another node; only layers can",
                "the scene “Scene 1” cannot be made into a component; only layers can",
            ]
        );
        // Framing says frame.
        assert_eq!(
            said(group(&document, &[id("ab")], GroupKind::Frame).unwrap_err()),
            "the scene “Scene 1” cannot be put in a frame; only layers can"
        );
        // The scene's id is not in the words.
        for message in &messages {
            assert!(!message.contains("\"ab\"") && !message.contains("artboard"));
        }
        let (far, edits) = add_layer(
            &document,
            &id("ab2"),
            default_layer(NodeType::Rect).unwrap(),
        )
        .unwrap();
        document.apply(&edits).unwrap();
        assert_eq!(
            said(group(&document, &[id("r1"), far.clone()], GroupKind::Group).unwrap_err()),
            "the nodes are in different scenes; pick nodes from one scene"
        );
    }

    #[test]
    fn grouping_refuses_odd_selections() {
        let document = sample();
        assert_eq!(
            group(&document, &[], GroupKind::Group).unwrap_err(),
            BuildError::Empty
        );
        assert!(matches!(
            group(&document, &[id("ab")], GroupKind::Group),
            Err(BuildError::Artboard(..))
        ));
        assert!(matches!(
            group(&document, &[id("fade")], GroupKind::Group),
            Err(BuildError::NotALayer(_))
        ));
        let mut two = document.clone();
        let (far, edits) = add_layer(
            &document,
            &id("ab2"),
            default_layer(NodeType::Rect).unwrap(),
        )
        .unwrap();
        two.apply(&edits).unwrap();
        assert_eq!(
            group(&two, &[id("r1"), far], GroupKind::Group).unwrap_err(),
            BuildError::DifferentArtboards
        );
        // A layer listed together with its parent is grouped once, with it.
        let (group_id, edits) = group(
            &document,
            &[id("r1"), id("card"), id("card")],
            GroupKind::Group,
        )
        .unwrap();
        let grouped = applied(&document, &edits);
        assert_eq!(order(&grouped, group_id.as_str(), Family::Layer), ["card"]);
        assert_eq!(grouped.get(&id("r1")).unwrap().parent, Some(id("card")));
    }

    #[test]
    fn ungrouping_puts_children_in_the_groups_place() {
        let document = sample();
        let world =
            |document: &Document, layer: &str| document.world_transform(&id(layer)).unwrap();
        let edits = ungroup(&document, &id("card")).unwrap();
        let flat = applied(&document, &edits);
        assert_eq!(order(&flat, "ab", Family::Layer), ["r1", "r2", "loose"]);
        for layer in ["r1", "r2"] {
            assert!(
                close(world(&flat, layer), world(&document, layer)),
                "{layer}"
            );
        }
        assert_eq!(flat.get(&id("r2")).unwrap().layer().unwrap().rotation, 90.0);
        assert!(!flat.contains(&id("card")));
        assert!(!flat.contains(&id("move")), "the move targeted the group");
        assert!(flat.contains(&id("fade")));

        // Grouping and ungrouping again is a round trip for the layers.
        let (group_id, edits) =
            group(&document, &[id("loose"), id("card")], GroupKind::Group).unwrap();
        let grouped = applied(&document, &edits);
        let again = applied(&grouped, &ungroup(&grouped, &group_id).unwrap());
        assert_eq!(order(&again, "ab", Family::Layer), ["card", "loose"]);
        for layer in ["card", "loose", "r1"] {
            assert!(
                close(world(&again, layer), world(&document, layer)),
                "{layer}"
            );
        }
        assert!(matches!(
            ungroup(&document, &id("r1")),
            Err(BuildError::NotAGroup(_))
        ));
    }

    /// The sample with the turned card made a frame with a fill, a radius and
    /// a frame of its own inside it.
    fn framed() -> Document {
        let mut document = sample();
        document
            .apply(&[
                Edit::update(
                    "card",
                    [
                        ("type", json!("frame")),
                        ("fill", json!("#FFFFFF")),
                        ("corner_radius", json!(12)),
                    ],
                ),
                add(
                    json!({ "id": "inner", "parent": "card", "index": "a2", "type": "frame",
                            "x": 20, "y": 20, "width": 80, "height": 80, "clip": false }),
                ),
                add(
                    json!({ "id": "deep", "parent": "inner", "index": "a0", "type": "rect",
                            "x": 5, "y": 5, "width": 20, "height": 20 }),
                ),
            ])
            .unwrap();
        document
    }

    #[test]
    fn a_frame_wraps_layers_like_a_group_does_without_clipping_them() {
        let document = sample();
        let world =
            |document: &Document, layer: &str| document.world_transform(&id(layer)).unwrap();
        let (frame_id, edits) =
            group(&document, &[id("loose"), id("r2")], GroupKind::Frame).unwrap();
        let framed = applied(&document, &edits);
        let frame = framed.get(&frame_id).unwrap();
        assert_eq!(frame.node_type(), NodeType::Frame);
        assert_eq!(frame.name(), "Frame");
        assert_eq!(
            frame.data.clips(),
            Some(false),
            "a shadow or an outline past a layer's box still shows"
        );
        assert!(
            frame.data.fill().is_none(),
            "the look of the layers is not covered"
        );
        assert_eq!(
            frame.layer().unwrap().frame(),
            Rect::new(150.0, 100.0, 410.0, 340.0),
            "the box around the layers"
        );
        // Same place in the tree as a group takes, and the layers do not move.
        assert_eq!(
            order(&framed, "ab", Family::Layer),
            ["card", frame_id.as_str()]
        );
        assert_eq!(
            order(&framed, frame_id.as_str(), Family::Layer),
            ["r2", "loose"]
        );
        for layer in ["r2", "loose"] {
            assert!(
                close(world(&framed, layer), world(&document, layer)),
                "{layer}"
            );
        }
        // It nests: frame the frame, inside a frame.
        let (outer, edits) =
            group(&framed, std::slice::from_ref(&frame_id), GroupKind::Frame).unwrap();
        let nested = applied(&framed, &edits);
        assert_eq!(nested.get(&frame_id).unwrap().parent, Some(outer));
    }

    #[test]
    fn a_frame_in_a_frame_in_a_frame_is_a_valid_document() {
        let document = framed();
        assert_eq!(document.artboard_of(&id("deep")).unwrap().id, id("ab"));
        let ancestors: Vec<String> = document
            .ancestors(&id("deep"))
            .map(|node| node.id.to_string())
            .collect();
        assert_eq!(ancestors, ["inner", "card", "ab"]);
        // A frame is never a root.
        let mut loose = document.clone();
        let error = loose
            .apply(&[add(json!({ "id": "root", "index": "a9", "type": "frame" }))])
            .unwrap_err();
        assert!(
            error.to_string().contains("only artboards are roots"),
            "{error}"
        );
        // And what works on a group works on a frame.
        let mut animated = document.clone();
        for ty in [
            NodeType::Move,
            NodeType::FadeIn,
            NodeType::Fill,
            NodeType::Stroke,
            NodeType::CornerRadius,
            NodeType::Resize,
            NodeType::Blur,
        ] {
            let (_, edits) = add_animation(
                &animated,
                default_animation(ty, &id("inner"), 0.0).unwrap(),
                None,
            )
            .unwrap();
            animated = applied(&animated, &edits);
        }
        assert_eq!(animated.animations_targeting(&id("inner")).len(), 7);
    }

    #[test]
    fn ungrouping_a_frame_leaves_its_layers_where_they_were() {
        let document = framed();
        let world =
            |document: &Document, layer: &str| document.world_transform(&id(layer)).unwrap();
        let edits = ungroup(&document, &id("card")).unwrap();
        let flat = applied(&document, &edits);
        assert_eq!(
            order(&flat, "ab", Family::Layer),
            ["r1", "r2", "inner", "loose"]
        );
        for layer in ["r1", "r2", "inner", "deep"] {
            assert!(
                close(world(&flat, layer), world(&document, layer)),
                "{layer}"
            );
        }
        assert!(!flat.contains(&id("card")));
        assert!(!flat.contains(&id("move")), "the move targeted the frame");
        assert_eq!(flat.get(&id("deep")).unwrap().parent, Some(id("inner")));
        assert_eq!(flat.get(&id("inner")).unwrap().node_type(), NodeType::Frame);
    }

    #[test]
    fn a_frame_turns_into_a_plain_group_in_place() {
        let document = framed();
        let edits = frame_to_group(&document, &id("card")).unwrap();
        let plain = applied(&document, &edits);
        let card = plain.get(&id("card")).unwrap();
        assert_eq!(card.node_type(), NodeType::Group);
        let value = card.to_value();
        assert!(
            value.get("fill").is_none()
                && value.get("corner_radius").is_none()
                && value.get("clip").is_none(),
            "what only a frame has is gone: {value}"
        );
        assert_eq!(card.layer(), document.get(&id("card")).unwrap().layer());
        // Everything in it stays where it is, and the animation on it stays.
        assert_eq!(order(&plain, "card", Family::Layer), ["r1", "r2", "inner"]);
        assert_eq!(plain.animations_targeting(&id("card")).len(), 1);
        assert_eq!(
            plain.get(&id("inner")).unwrap().node_type(),
            NodeType::Frame
        );
        // Only a frame can.
        assert!(matches!(
            frame_to_group(&document, &id("r1")),
            Err(BuildError::NotAFrame(_))
        ));
    }

    #[test]
    fn timeline_folders_group_and_ungroup() {
        let document = sample();
        let (folder, edits) =
            group_animations(&document, &[id("move"), id("fade")], "Both").unwrap();
        let grouped = applied(&document, &edits);
        assert_eq!(
            order(&grouped, "ab", Family::Animation),
            [folder.as_str(), "folder"]
        );
        assert_eq!(
            order(&grouped, folder.as_str(), Family::Animation),
            ["fade", "move"]
        );
        assert_eq!(grouped.get(&folder).unwrap().name(), "Both");

        let flat = applied(&document, &ungroup(&document, &id("folder")).unwrap());
        assert_eq!(order(&flat, "ab", Family::Animation), ["fade", "move"]);
        assert!(matches!(
            group_animations(&document, &[id("r1")], "x"),
            Err(BuildError::NotAnAnimation(_))
        ));
        assert_eq!(
            group_animations(&document, &[], "x").unwrap_err(),
            BuildError::Empty
        );
    }

    #[test]
    fn removing_skips_what_goes_anyway() {
        let document = sample();
        let edits = remove(
            &document,
            &[
                id("r1"),
                id("card"),
                id("fade"),
                id("move"),
                id("loose"),
                id("nope"),
            ],
        );
        let removed: Vec<&str> = edits.iter().map(|edit| edit.node_id().as_str()).collect();
        assert_eq!(removed, ["card", "loose"]);
        let result = applied(&document, &edits);
        assert_eq!(result.len(), 3);
        // An animation whose target stays is removed on its own.
        assert_eq!(remove(&document, &[id("fade")]), [Edit::remove("fade")]);
    }

    #[test]
    fn cloning_copies_layers_and_their_animations() {
        let document = sample();
        let (edits, map) = clone_subtree(&document, &id("card"), &id("ab"), &Place::Last).unwrap();
        let result = applied(&document, &edits);
        assert_eq!(map.len(), 5, "card, r1, r2, fade, move");
        let copy = |original: &str| result.get(&map[&id(original)]).unwrap();

        assert_eq!(
            order(&result, "ab", Family::Layer).last().unwrap(),
            map[&id("card")].as_str()
        );
        assert_eq!(copy("r1").parent, Some(map[&id("card")].clone()));
        assert_eq!(copy("r2").index, "a1");
        assert_eq!(copy("fade").target(), Some(&map[&id("r1")]));
        assert_eq!(copy("move").target(), Some(&map[&id("card")]));
        // Copied animations go to the end of the artboard's timeline.
        assert_eq!(
            order(&result, "ab", Family::Animation),
            [
                "fade",
                "folder",
                map[&id("fade")].as_str(),
                map[&id("move")].as_str()
            ]
        );
        // Apart from ids and placement the copies are identical.
        let strip = |node: &Node| {
            let mut value = node.to_value();
            for field in ["id", "parent", "index", "target"] {
                value.as_object_mut().unwrap().remove(field);
            }
            value
        };
        for original in ["card", "r1", "r2", "fade", "move"] {
            assert_eq!(
                strip(copy(original)),
                strip(document.get(&id(original)).unwrap())
            );
        }
        // The originals keep their animations.
        assert_eq!(result.animations_targeting(&id("r1")).len(), 1);
    }

    #[test]
    fn cloning_into_another_artboard_brings_the_animations() {
        let document = sample();
        let (edits, map) =
            clone_subtree(&document, &id("card"), &id("ab2"), &Place::First).unwrap();
        let result = applied(&document, &edits);
        assert_eq!(result.artboard_of(&map[&id("r1")]).unwrap().id, id("ab2"));
        assert_eq!(result.children(&id("ab2"), Family::Animation).len(), 2);
        assert!(matches!(
            clone_subtree(&document, &id("fade"), &id("ab"), &Place::Last),
            Err(BuildError::NotALayer(_))
        ));
        assert!(matches!(
            clone_subtree(&document, &id("card"), &id("r1"), &Place::Last),
            Err(BuildError::CannotHold { .. })
        ));
    }

    #[test]
    fn duplicating_places_copies_next_to_the_originals() {
        let document = sample();
        let (edits, map) = duplicate(&document, &[id("r1"), id("loose")]).unwrap();
        let result = applied(&document, &edits);
        assert_eq!(
            order(&result, "card", Family::Layer),
            ["r1", map[&id("r1")].as_str(), "r2"]
        );
        assert_eq!(
            order(&result, "ab", Family::Layer),
            ["card", "loose", map[&id("loose")].as_str()]
        );
        assert_eq!(result.animations_targeting(&map[&id("r1")]).len(), 1);
        assert!(duplicate(&document, &[]).is_err());
        assert!(duplicate(&document, &[id("nope")]).is_err());
    }

    #[test]
    fn duplicating_an_artboard_copies_its_whole_timeline() {
        let document = sample();
        let (edits, map) = duplicate(&document, &[id("ab"), id("r1")]).unwrap();
        let result = applied(&document, &edits);
        assert_eq!(map.len(), 8, "r1 is inside the artboard and copied with it");
        let copy = &map[&id("ab")];
        assert_eq!(result.artboards(), [id("ab"), id("ab2"), copy.clone()]);
        assert_eq!(
            result.get(copy).unwrap().layer().unwrap().x,
            1300.0 + ARTBOARD_GAP
        );
        // The folder structure is kept.
        assert_eq!(
            order(&result, copy.as_str(), Family::Animation),
            [map[&id("fade")].as_str(), map[&id("folder")].as_str()]
        );
        let moved = result.get(&map[&id("move")]).unwrap();
        assert_eq!(moved.parent, Some(map[&id("folder")].clone()));
        assert_eq!(moved.target(), Some(&map[&id("card")]));
    }

    #[test]
    fn duplicating_animations_and_folders() {
        let document = sample();
        let (edits, map) = duplicate(&document, &[id("fade"), id("folder")]).unwrap();
        let result = applied(&document, &edits);
        assert_eq!(
            order(&result, "ab", Family::Animation),
            [
                "fade",
                map[&id("fade")].as_str(),
                "folder",
                map[&id("folder")].as_str()
            ]
        );
        let copied_move = result.get(&map[&id("move")]).unwrap();
        assert_eq!(copied_move.parent, Some(map[&id("folder")].clone()));
        assert_eq!(
            copied_move.target(),
            Some(&id("card")),
            "same target as the original"
        );
        assert_eq!(result.animations_targeting(&id("r1")).len(), 2);
    }

    #[test]
    fn duplicating_a_scene_takes_the_next_name() {
        let mut document = Document::new("Names");
        let (first, edits) = add_artboard(&document, "Scene 1", 200.0, 200.0).unwrap();
        document.apply(&edits).unwrap();
        let (edits, map) = duplicate(&document, std::slice::from_ref(&first)).unwrap();
        document.apply(&edits).unwrap();
        let second = map[&first].clone();
        assert_eq!(document.get(&second).unwrap().name(), "Scene 2");
        let (edits, map) = duplicate(&document, std::slice::from_ref(&second)).unwrap();
        document.apply(&edits).unwrap();
        assert_eq!(document.get(&map[&second]).unwrap().name(), "Scene 3");

        // A name that is not numbered still gets a number once it collides.
        let (hero, edits) = add_artboard(&document, "Hero", 200.0, 200.0).unwrap();
        document.apply(&edits).unwrap();
        let (edits, map) = duplicate(&document, std::slice::from_ref(&hero)).unwrap();
        document.apply(&edits).unwrap();
        assert_eq!(document.get(&map[&hero]).unwrap().name(), "Hero 1");
    }
}
