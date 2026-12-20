//! Editing the points of a path layer on the canvas.
//!
//! Double-clicking a path (or Enter with one selected) enters this mode:
//! the path shows its anchors, the rest of the canvas dims, and what the
//! pointer and the keys do is about the points ([`PointEdit`] holds which
//! are selected). Escape or Enter leaves it again.
//!
//! The rules are kept apart from the window, as the other editing rules are.
//! [`path_ops`](super::path_ops) holds what can be done to a path; this
//! module turns pointer positions into those operations and writes the
//! result back as edits:
//!
//! - The path is edited in the pixels of its layer's box (its normalised
//!   coordinates times the box's width and height), where a move is a plain
//!   sum, and hit testing is done on the same path carried to the canvas.
//! - A layer's path is stored relative to its box, so after every edit the
//!   box is fitted to the new outline again ([`refit`]): its `x`, `y`,
//!   `width` and `height` change, and the path is written relative to the
//!   new box, so that nothing moves on screen, even when the layer is
//!   turned or scaled, or sits inside a group that is.
//! - A drag opens a gesture and works out every step from the path as the
//!   drag found it; the other edits (a point added, deleted, made smooth) are
//!   one undo step each. A layer's animations are untouched: they name the
//!   layer, and the layer is the same layer.

use std::collections::BTreeSet;
use std::sync::Arc;

use egui::{Modifiers, Pos2, Rect, Vec2, pos2, vec2};
use moshionly_core::model::{LayerProps, NodeData, PathData};
use moshionly_core::{Affine, Document, Edit, EditError, NodeId, Point};
use serde_json::Value;

use super::Editor;
use super::convert::convertible;
use super::drag::{SNAP_DISTANCE, snaps};
use super::path_ops::{self as ops, PointRef, Pt, SegmentHit, Side, anchor_at, handle, points_of};
use super::selection::{Pick, is_held, is_hidden};
use super::snap::{SnapTargets, snap_point};
use super::transform::{Item, locked_to_axis};
use super::view::HIT_REACH;
use crate::viewport::{PointState, PointsOverlay};

/// How near, in screen points, the pointer must come to an anchor or a
/// handle to be on it.
pub const POINT_REACH: f32 = 6.0;

/// The smallest a box side is left, so that the points stay relative to a
/// box with some size: a straight horizontal path is one pixel tall.
const MIN_SIDE: f64 = 1.0;

/// How many pieces a curve is drawn in.
const STEPS: usize = 24;

/// The hit nearest to the pointer, when it is within `reach`.
fn nearest_within(hits: Vec<(f64, PointHit)>, reach: f64) -> Option<PointHit> {
    hits.into_iter()
        .filter(|(distance, _)| *distance <= reach)
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, hit)| hit)
}

/// A layer's box: where it is, how big, and how it is turned and scaled
/// about its centre.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LayerBox {
    /// Left edge in the parent's coordinates.
    pub x: f64,
    /// Top edge in the parent's coordinates.
    pub y: f64,
    /// Width in pixels.
    pub width: f64,
    /// Height in pixels.
    pub height: f64,
    /// Rotation about the centre, in degrees clockwise.
    pub rotation: f64,
    /// Scale about the centre.
    pub scale: f64,
}

impl LayerBox {
    fn of(layer: &LayerProps) -> Self {
        Self {
            x: layer.x,
            y: layer.y,
            width: layer.width,
            height: layer.height,
            rotation: layer.rotation,
            scale: layer.scale,
        }
    }
}

/// A path fitted to a new box.
#[derive(Clone, Debug, PartialEq)]
pub struct Fitted {
    /// The new box.
    pub layer: LayerBox,
    /// The path relative to the new box.
    pub path: PathData,
}

/// Rounds a number to ten thousandths, with no negative zero: boxes are
/// kept to a hundredth of a hundredth of a pixel, which cannot be seen.
fn tenthousandth(value: f64) -> f64 {
    let rounded = (value * 1e4).round() / 1e4;
    if rounded == 0.0 { 0.0 } else { rounded }
}

/// A coordinate relative to a box, kept to a millionth.
fn millionth(value: f64) -> f64 {
    let rounded = (value * 1e6).round() / 1e6;
    if rounded == 0.0 { 0.0 } else { rounded }
}

/// Fits the box of a layer to `path`, which is in the pixels of the layer's
/// box `old`: the box becomes the one around every anchor and handle, and
/// the path is made relative to it. The box is put where the path was, so
/// the points are drawn where they were, whatever the layer's rotation and
/// scale. `None` for a path with no anchor.
pub fn refit(old: &LayerBox, path: &PathData) -> Option<Fitted> {
    let bounds = path.control_bounds()?;
    let (width, height) = (bounds.width.max(MIN_SIDE), bounds.height.max(MIN_SIDE));
    // The box turns and scales about its centre, so a box with another
    // centre needs another position to keep the points where they are.
    let new_centre = Point::new(bounds.x + width / 2.0, bounds.y + height / 2.0);
    let old_centre = Point::new(old.width / 2.0, old.height / 2.0);
    let turn = Affine::rotate(old.rotation) * Affine::scale(old.scale, old.scale);
    let shift = turn.apply_vector(Point::new(
        new_centre.x - old_centre.x,
        new_centre.y - old_centre.y,
    ));
    let layer = LayerBox {
        x: tenthousandth(old.x + old.width / 2.0 + shift.x - width / 2.0),
        y: tenthousandth(old.y + old.height / 2.0 + shift.y - height / 2.0),
        width: tenthousandth(width).max(MIN_SIDE),
        height: tenthousandth(height).max(MIN_SIDE),
        ..*old
    };
    let relative = |p: [f64; 2]| {
        [
            millionth((p[0] - bounds.x) / layer.width),
            millionth((p[1] - bounds.y) / layer.height),
        ]
    };
    let mut fitted = path.clone();
    for sub in &mut fitted.subpaths {
        for anchor in &mut sub.anchors {
            anchor.point = relative(anchor.point);
            anchor.handle_in = anchor.handle_in.map(relative);
            anchor.handle_out = anchor.handle_out.map(relative);
        }
    }
    Some(Fitted {
        layer,
        path: fitted,
    })
}

/// The edit that gives `layer` the box and path of `fitted`.
///
/// The fill rule is written even when it is the default: a patch merges into
/// the path that is there, and a missing rule would leave the old one.
pub fn fit_edit(layer: &NodeId, fitted: &Fitted) -> Edit {
    let mut path = serde_json::to_value(&fitted.path).unwrap_or(Value::Null);
    if let Value::Object(fields) = &mut path {
        fields.insert(
            "fill_rule".to_owned(),
            serde_json::to_value(fitted.path.fill_rule).unwrap_or(Value::Null),
        );
    }
    Edit::update(
        layer.clone(),
        [
            ("x", Value::from(fitted.layer.x)),
            ("y", Value::from(fitted.layer.y)),
            ("width", Value::from(fitted.layer.width)),
            ("height", Value::from(fitted.layer.height)),
            ("path", path),
        ],
    )
}

/// Where a path layer is: how the pixels of its box map onto the canvas.
#[derive(Clone, Debug)]
pub struct Frame {
    layer: LayerBox,
    /// Where the scene's top-left corner is on the canvas.
    origin: Pos2,
    /// From the layer's box to the scene.
    to_scene: Affine,
    /// From the scene back to the layer's box.
    from_scene: Affine,
}

impl Frame {
    /// A point of the layer's box on the canvas.
    fn world(&self, p: Pt) -> Pos2 {
        let at = self.to_scene.apply(Point::new(p[0], p[1]));
        pos2(at.x as f32 + self.origin.x, at.y as f32 + self.origin.y)
    }

    /// A point of the canvas in the layer's box.
    fn local(&self, at: Pos2) -> Pt {
        let scene = Point::new(
            f64::from(at.x - self.origin.x),
            f64::from(at.y - self.origin.y),
        );
        let p = self.from_scene.apply(scene);
        [p.x, p.y]
    }

    /// A step across the canvas as a step in the layer's box.
    fn local_step(&self, step: Vec2) -> Pt {
        let v = self
            .from_scene
            .apply_vector(Point::new(f64::from(step.x), f64::from(step.y)));
        [v.x, v.y]
    }

    /// The path, which is in the layer's box, carried onto the canvas.
    fn world_path(&self, path: &PathData) -> PathData {
        let carry = |p: Pt| {
            let at = self.world(p);
            [f64::from(at.x), f64::from(at.y)]
        };
        let mut carried = path.clone();
        for sub in &mut carried.subpaths {
            for anchor in &mut sub.anchors {
                anchor.point = carry(anchor.point);
                anchor.handle_in = anchor.handle_in.map(carry);
                anchor.handle_out = anchor.handle_out.map(carry);
            }
        }
        carried
    }
}

/// Which points of a path layer are selected, while its points are edited.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PointEdit {
    /// The path layer.
    pub layer: NodeId,
    /// The selected points.
    pub selected: BTreeSet<PointRef>,
}

/// What is under the pointer while points are edited.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PointHit {
    /// An anchor.
    Anchor(PointRef),
    /// A handle of a selected anchor.
    Handle(PointRef, Side),
    /// The outline between two anchors: a click adds a point there.
    Segment {
        /// The subpath.
        subpath: usize,
        /// The segment (see [`path_ops`](super::path_ops)).
        segment: usize,
        /// How far along it.
        t: f64,
        /// The point on the outline, on the canvas.
        at: Pos2,
    },
}

/// A drag while points are edited, from the press to the release.
#[derive(Clone, Debug)]
pub enum PointDrag {
    /// Moving the selected points.
    Move {
        /// Where the pointer went down.
        start: Pos2,
        /// Where the point that was grabbed was.
        grabbed: Pos2,
        /// The points that move.
        points: BTreeSet<PointRef>,
        /// Where the layer was.
        frame: Frame,
        /// The path in the layer's box, as it was.
        path: PathData,
        /// What the grabbed point snaps to.
        targets: SnapTargets,
        /// The document as the drag found it.
        document: Arc<Document>,
    },
    /// Moving a handle.
    Handle {
        /// The point it belongs to.
        at: PointRef,
        /// Which of its handles.
        side: Side,
        /// How far the handle was from the pointer when it was grabbed.
        grab: Vec2,
        /// Where the layer was.
        frame: Frame,
        /// The path in the layer's box, as it was.
        path: PathData,
        /// The document as the drag found it.
        document: Arc<Document>,
    },
    /// A box that selects the points it touches.
    Marquee {
        /// Where the box began.
        start: Pos2,
        /// Where the pointer is.
        current: Pos2,
        /// The points that stay selected (Shift keeps them).
        base: BTreeSet<PointRef>,
    },
}

impl PointDrag {
    /// The box a marquee has drawn so far.
    pub fn marquee(&self) -> Option<Rect> {
        match self {
            Self::Marquee { start, current, .. } => Some(Rect::from_two_pos(*start, *current)),
            _ => None,
        }
    }

    /// Whether the drag holds an undo step open.
    pub fn holds_a_step(&self) -> bool {
        !matches!(self, Self::Marquee { .. })
    }
}

/// What deleting points did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Deleted {
    /// There was nothing selected, or no point to take.
    Nothing,
    /// The points are gone, and the path is what is left.
    Points,
    /// Every point was selected: nothing was changed, and the caller is to
    /// delete the layer instead.
    WholePath,
}

impl Editor {
    /// The path layer whose points are being edited, and which are selected.
    pub fn point_edit(&self) -> Option<&PointEdit> {
        self.points.as_ref()
    }

    /// The path layer that could have its points edited now: the one
    /// selected layer. The reason it cannot be otherwise.
    pub fn points_target(&self) -> Result<NodeId, &'static str> {
        if self.animating {
            return Err("Switch to the Design tab to edit points.");
        }
        if self.selection.inside().is_some() {
            return Err("Go to the main component to edit its points.");
        }
        let Some(id) = self.selection.single() else {
            return Err("Select one path to edit its points.");
        };
        let Some(node) = self.document.get(id) else {
            return Err("Select one path to edit its points.");
        };
        let NodeData::Path(layer) = &node.data else {
            // Only point to Convert to path where it can run.
            return Err(if convertible(node.node_type()) {
                "Only a path has points. Use Convert to path to make this one."
            } else {
                "Only a path has points."
            });
        };
        if is_hidden(&self.document, id) {
            return Err("Show the path to edit its points.");
        }
        if is_held(&self.document, id) {
            return Err("Unlock the path to edit its points.");
        }
        if layer.layer.width < MIN_SIDE / 1e3
            || layer.layer.height < MIN_SIDE / 1e3
            || self.read_path(id).is_none()
        {
            return Err("This path has no room to edit: make it bigger first.");
        }
        Ok(id.clone())
    }

    /// Starts editing the points of the selected path layer. Returns
    /// whether it could.
    pub fn begin_point_edit(&mut self) -> bool {
        let Ok(layer) = self.points_target() else {
            return false;
        };
        self.points = Some(PointEdit {
            layer,
            selected: BTreeSet::new(),
        });
        true
    }

    /// Stops editing points.
    pub fn end_point_edit(&mut self) {
        self.points = None;
    }

    /// Stops editing points when what is selected, the tab or the layer is
    /// no longer what they were edited under, and lets go of points the
    /// path no longer has.
    pub fn check_point_edit(&mut self) {
        let Some(edit) = &self.points else {
            return;
        };
        let layer = edit.layer.clone();
        let still = self.selection.single() == Some(&layer) && self.points_target().is_ok();
        if !still {
            self.points = None;
            return;
        }
        if let Some((_, path)) = self.read_path(&layer)
            && let Some(edit) = &mut self.points
        {
            edit.selected.retain(|at| anchor_at(&path, *at).is_some());
        }
    }

    /// The layer a double click at `world` starts editing the points of:
    /// the path that is the one selected layer and is under the pointer.
    pub fn path_to_edit(&mut self, world: Pos2, zoom: f32) -> Option<NodeId> {
        if self.points.is_some() {
            return None;
        }
        let selected = self.selection.single()?.clone();
        let target = self.layer_at(world, Pick::EnterGroup, zoom)?;
        // Points belong to the main's path: not edited through a copy.
        (target.inside.is_none() && target.id == selected && self.points_target().is_ok())
            .then_some(target.id)
    }

    /// A path layer's box and its path in the pixels of the box.
    fn read_path(&self, id: &NodeId) -> Option<(Frame, PathData)> {
        let node = self.document.get(id)?;
        let NodeData::Path(layer) = &node.data else {
            return None;
        };
        let artboard = self.document.artboard_of(id)?.id.clone();
        let origin = self.artboard_rect(&artboard)?.min;
        let to_scene = self.document.world_transform(id)?;
        let from_scene = to_scene.invert()?;
        let frame = Frame {
            layer: LayerBox::of(&layer.layer),
            origin,
            to_scene,
            from_scene,
        };
        let path = layer.path.scaled(layer.layer.width, layer.layer.height);
        Some((frame, path))
    }

    /// What is under `world` while points are edited. Handles come first
    /// (only those of selected points show), then anchors, then the
    /// outline between them. `zoom` sets how far, on the canvas, a point
    /// may be missed.
    pub fn point_hit(&mut self, world: Pos2, zoom: f32) -> Option<PointHit> {
        let edit = self.points.as_ref()?;
        let (frame, path) = self.read_path(&edit.layer)?;
        let selected = edit.selected.clone();
        let carried = frame.world_path(&path);
        let zoom = f64::from(zoom.max(1e-3));
        let reach = f64::from(POINT_REACH) / zoom;
        let here = [f64::from(world.x), f64::from(world.y)];
        let gap = |p: Pt| (p[0] - here[0]).hypot(p[1] - here[1]);

        let mut handles: Vec<(f64, PointHit)> = Vec::new();
        for at in &selected {
            let Some(anchor) = anchor_at(&carried, *at) else {
                continue;
            };
            for side in [Side::In, Side::Out] {
                if let Some(h) = handle(anchor, side) {
                    handles.push((gap(h), PointHit::Handle(*at, side)));
                }
            }
        }
        if let Some(hit) = nearest_within(handles, reach) {
            return Some(hit);
        }
        let anchors: Vec<(f64, PointHit)> = points_of(&carried)
            .filter_map(|at| {
                let anchor = anchor_at(&carried, at)?;
                Some((gap(anchor.point), PointHit::Anchor(at)))
            })
            .collect();
        if let Some(hit) = nearest_within(anchors, reach) {
            return Some(hit);
        }
        let SegmentHit {
            subpath,
            segment,
            t,
            point,
            distance,
        } = ops::nearest_segment(&carried, here)?;
        (distance <= f64::from(HIT_REACH) / zoom).then(|| PointHit::Segment {
            subpath,
            segment,
            t,
            at: pos2(point[0] as f32, point[1] as f32),
        })
    }

    /// Writes `path`, which is in the pixels of the layer's box `from`, as
    /// the layer's path, and fits its box to it. Returns whether anything
    /// changed.
    fn write_path(
        &mut self,
        summary: &str,
        layer: &NodeId,
        from: &LayerBox,
        path: &PathData,
    ) -> Result<bool, EditError> {
        match refit(from, path) {
            Some(fitted) => self.apply(summary, &[fit_edit(layer, &fitted)]),
            None => Ok(false),
        }
    }

    /// Changes the path being edited with `change`, which gets it in the
    /// pixels of the layer's box and says whether it changed anything, as
    /// one undo step called `summary`.
    fn edit_path(
        &mut self,
        summary: &str,
        change: impl FnOnce(&mut PathData, &mut BTreeSet<PointRef>) -> bool,
    ) -> Result<bool, EditError> {
        let Some(edit) = self.points.clone() else {
            return Ok(false);
        };
        let Some((frame, mut path)) = self.read_path(&edit.layer) else {
            return Ok(false);
        };
        let mut selected = edit.selected;
        if !change(&mut path, &mut selected) {
            return Ok(false);
        }
        let changed = self.write_path(summary, &edit.layer, &frame.layer, &path)?;
        if let Some(edit) = &mut self.points {
            edit.selected = selected;
        }
        self.check_point_edit();
        Ok(changed)
    }

    /// A click at `world` while points are edited. A point is selected (Shift
    /// adds and takes away), a click on the outline adds a point there, and a
    /// click on ⌘ and a point switches it between corner and smooth. A click
    /// on nothing lets go of the points; with none selected, or on another
    /// layer, it leaves the mode and is a click as usual.
    pub fn click_points(
        &mut self,
        world: Pos2,
        modifiers: Modifiers,
        zoom: f32,
    ) -> Result<(), EditError> {
        let Some(layer) = self.points.as_ref().map(|edit| edit.layer.clone()) else {
            return Ok(());
        };
        match self.point_hit(world, zoom) {
            Some(PointHit::Anchor(at)) if modifiers.command => {
                self.toggle_smooth_at(Some(at))?;
            }
            Some(PointHit::Anchor(at)) => {
                if let Some(edit) = &mut self.points {
                    if modifiers.shift {
                        if !edit.selected.remove(&at) {
                            edit.selected.insert(at);
                        }
                    } else {
                        edit.selected = BTreeSet::from([at]);
                    }
                }
            }
            Some(PointHit::Handle(..)) => {}
            Some(PointHit::Segment {
                subpath,
                segment,
                t,
                ..
            }) => {
                self.edit_path("Add point", |path, selected| {
                    match ops::insert_point(path, subpath, segment, t) {
                        Some(added) => {
                            *selected = BTreeSet::from([added]);
                            true
                        }
                        None => false,
                    }
                })?;
            }
            None => {
                let other = self
                    .layer_at(world, Pick::Normal, zoom)
                    .is_some_and(|target| target.id != layer);
                let none_selected = self
                    .points
                    .as_ref()
                    .is_none_or(|edit| edit.selected.is_empty());
                if other || (none_selected && !modifiers.shift) {
                    self.end_point_edit();
                    self.click(world, modifiers, zoom);
                } else if !modifiers.shift
                    && let Some(edit) = &mut self.points
                {
                    edit.selected.clear();
                }
            }
        }
        Ok(())
    }

    /// A double click at `world` while points are edited: a point under it
    /// is switched between corner and smooth.
    pub fn double_click_point(&mut self, world: Pos2, zoom: f32) -> Result<(), EditError> {
        if let Some(PointHit::Anchor(at)) = self.point_hit(world, zoom) {
            self.toggle_smooth_at(Some(at))?;
        }
        Ok(())
    }

    /// Switches `at`, or else the selected points, between corner and
    /// smooth, as one undo step.
    pub fn toggle_smooth_at(&mut self, at: Option<PointRef>) -> Result<bool, EditError> {
        self.edit_path("Corner or smooth", |path, selected| {
            let chosen = match at {
                Some(at) => {
                    *selected = BTreeSet::from([at]);
                    selected.clone()
                }
                None => selected.clone(),
            };
            ops::toggle_smooth(path, &chosen)
        })
    }

    /// Selects every point.
    pub fn select_all_points(&mut self) {
        let Some(layer) = self.points.as_ref().map(|edit| edit.layer.clone()) else {
            return;
        };
        if let Some((_, path)) = self.read_path(&layer)
            && let Some(edit) = &mut self.points
        {
            edit.selected = points_of(&path).collect();
        }
    }

    /// Lets go of every selected point.
    pub fn deselect_points(&mut self) {
        if let Some(edit) = &mut self.points {
            edit.selected.clear();
        }
    }

    /// Takes the selected points away, as one undo step. With `join`, the
    /// points either side are joined, and the path stays whole; without, the
    /// segments that touched them go too and it falls apart. When every point
    /// is selected nothing is changed and [`Deleted::WholePath`] is
    /// returned: a path without points is no layer, and the caller deletes
    /// it.
    pub fn delete_points(&mut self, join: bool) -> Result<Deleted, EditError> {
        let Some(edit) = self.points.clone() else {
            return Ok(Deleted::Nothing);
        };
        if edit.selected.is_empty() {
            return Ok(Deleted::Nothing);
        }
        let Some((_, path)) = self.read_path(&edit.layer) else {
            return Ok(Deleted::Nothing);
        };
        let mut after = path.clone();
        ops::delete_points(&mut after, &edit.selected, join);
        if after.subpaths.is_empty() {
            return Ok(Deleted::WholePath);
        }
        self.edit_path("Delete points", |path, selected| {
            ops::delete_points(path, selected, join);
            selected.clear();
            true
        })?;
        Ok(Deleted::Points)
    }

    /// Closes the open subpaths with a selected point (all of them when
    /// none is selected), as one undo step.
    pub fn close_path(&mut self) -> Result<bool, EditError> {
        self.edit_path("Close path", |path, selected| ops::close(path, selected))
    }

    /// Opens the closed subpaths with a selected point, as one undo step.
    pub fn open_path(&mut self) -> Result<bool, EditError> {
        self.edit_path("Open path", |path, selected| {
            let opened = ops::open(path, selected);
            if opened {
                selected.clear();
            }
            opened
        })
    }

    /// Whether Close path would close something now.
    pub fn can_close_path(&self) -> bool {
        let Some(edit) = &self.points else {
            return false;
        };
        self.read_path(&edit.layer)
            .is_some_and(|(_, path)| ops::can_close(&path, &edit.selected))
    }

    /// Whether Open path would open something now.
    pub fn can_open_path(&self) -> bool {
        let Some(edit) = &self.points else {
            return false;
        };
        self.read_path(&edit.layer).is_some_and(|(_, mut path)| {
            !edit.selected.is_empty() && ops::open(&mut path, &edit.selected)
        })
    }

    /// Moves the selected points by `delta` on the canvas, as one undo step:
    /// what the arrow keys do.
    pub fn nudge_points(&mut self, delta: Vec2) -> Result<bool, EditError> {
        let Some(edit) = self.points.clone() else {
            return Ok(false);
        };
        if edit.selected.is_empty() {
            return Ok(false);
        }
        let Some((frame, _)) = self.read_path(&edit.layer) else {
            return Ok(false);
        };
        let step = frame.local_step(delta);
        self.edit_path("Nudge points", |path, selected| {
            ops::translate(path, selected, step);
            true
        })
    }

    /// What a drag of the selection's points snaps to: the scene and the
    /// other layers' edges and centres, the scene's guides, and the points of
    /// this path that stay where they are.
    fn point_snap_targets(
        &mut self,
        layer: &NodeId,
        frame: &Frame,
        path: &PathData,
        moving: &BTreeSet<PointRef>,
    ) -> SnapTargets {
        let mut targets = match Item::of(&self.document, layer) {
            Some(item) => self.snap_targets(std::slice::from_ref(&item)),
            None => SnapTargets::default(),
        };
        let staying: Vec<Pos2> = points_of(path)
            .filter(|at| !moving.contains(at))
            .filter_map(|at| anchor_at(path, at).map(|anchor| frame.world(anchor.point)))
            .collect();
        targets.add_points(staying);
        targets
    }

    /// Starts a drag at `world` while points are edited: on a handle it
    /// moves the handle, on a point it moves the selected points (the point
    /// is selected first when it was not; Shift adds it), and anywhere else
    /// it draws a box that selects points. Opens a gesture for the first
    /// two.
    pub fn begin_point_drag(
        &mut self,
        world: Pos2,
        modifiers: Modifiers,
        zoom: f32,
    ) -> Option<PointDrag> {
        let layer = self.points.as_ref()?.layer.clone();
        match self.point_hit(world, zoom) {
            Some(PointHit::Handle(at, side)) => {
                let (frame, path) = self.read_path(&layer)?;
                let held = frame.world(handle(anchor_at(&path, at)?, side)?);
                self.begin_gesture("Move handle");
                Some(PointDrag::Handle {
                    at,
                    side,
                    grab: held - world,
                    frame,
                    path,
                    document: Arc::clone(&self.document),
                })
            }
            Some(PointHit::Anchor(at)) => {
                let edit = self.points.as_mut()?;
                if !edit.selected.contains(&at) {
                    if !modifiers.shift {
                        edit.selected.clear();
                    }
                    edit.selected.insert(at);
                }
                let points = edit.selected.clone();
                let (frame, path) = self.read_path(&layer)?;
                let grabbed = frame.world(anchor_at(&path, at)?.point);
                let targets = self.point_snap_targets(&layer, &frame, &path, &points);
                self.begin_gesture("Move points");
                Some(PointDrag::Move {
                    start: world,
                    grabbed,
                    points,
                    frame,
                    path,
                    targets,
                    document: Arc::clone(&self.document),
                })
            }
            _ => {
                let edit = self.points.as_mut()?;
                let base = if modifiers.shift {
                    edit.selected.clone()
                } else {
                    edit.selected.clear();
                    BTreeSet::new()
                };
                Some(PointDrag::Marquee {
                    start: world,
                    current: world,
                    base,
                })
            }
        }
    }

    /// One step of a drag with the pointer at `world`. Returns the snapping
    /// guides to draw. A marquee is updated by the caller keeping it: see
    /// [`PointDrag::Marquee`].
    pub fn drag_points(
        &mut self,
        drag: &mut PointDrag,
        world: Pos2,
        modifiers: Modifiers,
        zoom: f32,
    ) -> Result<Vec<[Pos2; 2]>, EditError> {
        let layer = match &self.points {
            Some(edit) => edit.layer.clone(),
            None => return Ok(Vec::new()),
        };
        let threshold = SNAP_DISTANCE / zoom.max(1e-3);
        match drag {
            PointDrag::Move {
                start,
                grabbed,
                points,
                frame,
                path,
                targets,
                ..
            } => {
                let mut delta = world - *start;
                if modifiers.shift {
                    delta = locked_to_axis(delta);
                }
                let mut guides = Vec::new();
                if snaps(modifiers) {
                    let snapped = snap_point(*grabbed + delta, targets, threshold, true, true);
                    let offset = if modifiers.shift {
                        // Stay on the locked axis.
                        vec2(
                            if delta.y == 0.0 {
                                snapped.offset.x
                            } else {
                                0.0
                            },
                            if delta.x == 0.0 {
                                snapped.offset.y
                            } else {
                                0.0
                            },
                        )
                    } else {
                        snapped.offset
                    };
                    delta += offset;
                    guides = snapped.guides;
                }
                let mut moved = path.clone();
                ops::translate(&mut moved, points, frame.local_step(delta));
                self.write_path("Move points", &layer, &frame.layer, &moved)?;
                Ok(guides)
            }
            PointDrag::Handle {
                at,
                side,
                grab,
                frame,
                path,
                ..
            } => {
                let to = frame.local(world + *grab);
                let moved = ops::move_handle(path, *at, *side, to, modifiers.alt);
                self.write_path("Move handle", &layer, &frame.layer, &moved)?;
                Ok(Vec::new())
            }
            PointDrag::Marquee {
                start,
                current,
                base,
            } => {
                *current = world;
                let rect = Rect::from_two_pos(*start, world);
                let base = base.clone();
                if let Some((frame, path)) = self.read_path(&layer) {
                    let carried = frame.world_path(&path);
                    let inside = ops::points_in(
                        &carried,
                        (
                            [f64::from(rect.min.x), f64::from(rect.min.y)],
                            [f64::from(rect.max.x), f64::from(rect.max.y)],
                        ),
                    );
                    if let Some(edit) = &mut self.points {
                        edit.selected = base;
                        edit.selected.extend(inside);
                    }
                }
                Ok(Vec::new())
            }
        }
    }

    /// Ends a drag: what it changed is one undo step, and a drag that
    /// changed nothing leaves none.
    pub fn end_point_drag(&mut self, drag: &PointDrag) {
        let start = match drag {
            PointDrag::Move { document, .. } | PointDrag::Handle { document, .. } => {
                Arc::clone(document)
            }
            PointDrag::Marquee { .. } => return,
        };
        self.sync();
        if *start == *self.document && self.cancel_gesture().is_ok() {
            return;
        }
        self.commit_gesture();
    }

    /// What is drawn over the canvas while points are edited, with `hover`
    /// the thing under the pointer.
    pub fn points_overlay(&mut self, hover: Option<PointHit>) -> Option<PointsOverlay> {
        let edit = self.points.as_ref()?;
        let (frame, path) = self.read_path(&edit.layer)?;
        let carried = frame.world_path(&path);
        let selected = edit.selected.clone();
        let screen_point = |p: Pt| pos2(p[0] as f32, p[1] as f32);
        let mut overlay = PointsOverlay::default();
        for sub in &carried.subpaths {
            let mut line: Vec<Pos2> = Vec::new();
            for segment in 0..ops::segment_count(sub) {
                if let Some(curve) = ops::curve(sub, segment) {
                    line.extend(ops::flatten(&curve, STEPS).into_iter().map(screen_point));
                }
            }
            overlay.outline.push(line);
        }
        for at in points_of(&carried) {
            let Some(anchor) = anchor_at(&carried, at) else {
                continue;
            };
            let state = if selected.contains(&at) {
                PointState::Selected
            } else if hover == Some(PointHit::Anchor(at)) {
                PointState::Hovered
            } else {
                PointState::Normal
            };
            overlay.anchors.push((screen_point(anchor.point), state));
            if selected.contains(&at) {
                for side in [Side::In, Side::Out] {
                    if let Some(h) = handle(anchor, side) {
                        let hovered = hover == Some(PointHit::Handle(at, side));
                        overlay
                            .handles
                            .push(([screen_point(anchor.point), screen_point(h)], hovered));
                    }
                }
            }
        }
        if let Some(PointHit::Segment { at, .. }) = hover {
            overlay.add_at = Some(at);
        }
        Some(overlay)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use moshionly_agent::{Session, SessionHandle};
    use moshionly_core::io;
    use moshionly_core::model::{Anchor, Subpath};
    use moshionly_render::{AssetLoader, FontLibrary, Renderer};

    use super::*;

    /// A scene of 1000 by 1000 at the canvas's origin with a triangle path
    /// layer 200 by 100 at 100, 100; a turned and scaled copy of it; a
    /// plain rect; and a group of 2 scale holding a path.
    fn editor() -> Editor {
        let triangle = r#""path":{"subpaths":[{"closed":true,"anchors":[
            {"point":[0,1]},{"point":[0.5,0]},{"point":[1,1]}]}]}"#;
        let json = format!(
            r##"{{"format":"moshionly","version":5,"name":"Test","nodes":[
            {{"id":"ab","parent":null,"index":"a0","type":"artboard","width":1000,"height":1000,"fill":"#FFFFFF"}},
            {{"id":"tri","parent":"ab","index":"a0","type":"path","x":100,"y":100,"width":200,"height":100,
              "stroke":{{"paint":"#000000","width":2}},{triangle}}},
            {{"id":"turned","parent":"ab","index":"a1","type":"path","x":500,"y":500,"width":200,"height":100,
              "rotation":90,"scale":2,"stroke":{{"paint":"#000000","width":2}},{triangle}}},
            {{"id":"box","parent":"ab","index":"a2","type":"rect","x":700,"y":100,"width":50,"height":50}},
            {{"id":"pack","parent":"ab","index":"a3","type":"group","x":10,"y":600,"width":100,"height":100,"scale":2}},
            {{"id":"inner","parent":"pack","index":"a0","type":"path","x":20,"y":10,"width":40,"height":20,
              "stroke":{{"paint":"#000000","width":2}},{triangle}}},
            {{"id":"drift","parent":"ab","index":"a4","type":"move","target":"tri","start":0,"end":500,"to":{{"x":50,"y":0}}}}
            ]}}"##
        );
        let document = io::parse(&json).unwrap();
        let session = SessionHandle::new(Session::new(document));
        Editor::new(
            session,
            Renderer::new(FontLibrary::bundled(), AssetLoader::default()),
        )
    }

    fn id(text: &str) -> NodeId {
        NodeId::from(text)
    }

    fn editing(editor: &mut Editor, layer: &str) {
        editor.selection.select(id(layer));
        assert!(editor.begin_point_edit(), "{:?}", editor.points_target());
    }

    fn path_of(editor: &Editor, layer: &str) -> (LayerBox, PathData) {
        match &editor.document().get(&id(layer)).unwrap().data {
            NodeData::Path(path) => (LayerBox::of(&path.layer), path.path.clone()),
            other => panic!("not a path: {other:?}"),
        }
    }

    /// Where every anchor of a path layer is on the canvas.
    fn anchors_on_canvas(editor: &Editor, layer: &str) -> Vec<Pos2> {
        let (frame, path) = editor.read_path(&id(layer)).unwrap();
        frame
            .world_path(&path)
            .subpaths
            .iter()
            .flat_map(|sub| {
                sub.anchors
                    .iter()
                    .map(|a| pos2(a.point[0] as f32, a.point[1] as f32))
            })
            .collect()
    }

    fn close(a: Pos2, b: Pos2) -> bool {
        (a - b).length() < 0.01
    }

    fn all_close(a: &[Pos2], b: &[Pos2]) -> bool {
        a.len() == b.len() && a.iter().zip(b).all(|(a, b)| close(*a, *b))
    }

    #[test]
    fn refitting_puts_the_box_around_the_new_outline_without_moving_it() {
        let old = LayerBox {
            x: 100.0,
            y: 100.0,
            width: 200.0,
            height: 100.0,
            rotation: 0.0,
            scale: 1.0,
        };
        // A triangle in the box's pixels, with its top point pulled up past
        // the box and its right corner in.
        let path = PathData::polygon(&[[0.0, 100.0], [100.0, -50.0], [150.0, 100.0]]);
        let fitted = refit(&old, &path).unwrap();
        assert_eq!(
            (
                fitted.layer.x,
                fitted.layer.y,
                fitted.layer.width,
                fitted.layer.height
            ),
            (100.0, 50.0, 150.0, 150.0)
        );
        let points: Vec<[f64; 2]> = fitted.path.subpaths[0]
            .anchors
            .iter()
            .map(|a| a.point)
            .collect();
        assert_eq!(
            points,
            [[0.0, 1.0], [100.0 / 150.0, 0.0], [1.0, 1.0]]
                .map(|p: [f64; 2]| [millionth(p[0]), millionth(p[1])])
        );
        // Nothing is left to refit in an empty path.
        assert!(refit(&old, &PathData::default()).is_none());
    }

    #[test]
    fn a_flat_path_keeps_a_pixel_of_height() {
        let old = LayerBox {
            x: 0.0,
            y: 0.0,
            width: 100.0,
            height: 100.0,
            rotation: 0.0,
            scale: 1.0,
        };
        let line = PathData {
            subpaths: vec![Subpath {
                anchors: vec![Anchor::corner(10.0, 40.0), Anchor::corner(90.0, 40.0)],
                closed: false,
            }],
            ..PathData::default()
        };
        let fitted = refit(&old, &line).unwrap();
        assert_eq!((fitted.layer.width, fitted.layer.height), (80.0, 1.0));
        assert_eq!(fitted.layer.y, 40.0);
    }

    #[test]
    fn double_clicking_the_path_enters_and_the_rest_waits() {
        let mut editor = editor();
        assert_eq!(
            editor.points_target(),
            Err("Select one path to edit its points.")
        );
        // Not selected yet: the double click only selects, as for text.
        let middle = pos2(150.0, 150.0);
        assert_eq!(editor.path_to_edit(middle, 1.0), None);
        editor.selection.select(id("tri"));
        assert_eq!(
            editor.path_to_edit(pos2(150.0, 150.0), 1.0),
            Some(id("tri"))
        );
        assert!(editor.begin_point_edit());
        assert_eq!(editor.point_edit().unwrap().layer, id("tri"));
        // Already in: a double click is for a point now.
        assert_eq!(editor.path_to_edit(middle, 1.0), None);
        editor.end_point_edit();
        assert!(editor.point_edit().is_none());
        // Other layers have no points to edit, and say so.
        editor.selection.select(id("box"));
        assert!(!editor.begin_point_edit());
        assert!(
            editor
                .points_target()
                .unwrap_err()
                .contains("Convert to path")
        );
        // A group cannot be converted, so it is not sent there.
        editor.selection.select(id("pack"));
        assert_eq!(editor.points_target(), Err("Only a path has points."));
    }

    #[test]
    fn the_mode_ends_when_the_selection_or_the_tab_changes() {
        let mut editor = editor();
        editing(&mut editor, "tri");
        editor.check_point_edit();
        assert!(editor.point_edit().is_some());
        editor.selection.select(id("box"));
        editor.check_point_edit();
        assert!(editor.point_edit().is_none());
        editing(&mut editor, "tri");
        editor.set_animating(true);
        editor.check_point_edit();
        assert!(editor.point_edit().is_none());
        assert!(editor.points_target().is_err());
        editor.set_animating(false);
        // A layer that is locked or gone cannot be edited either.
        editing(&mut editor, "tri");
        editor
            .apply("Lock", &[Edit::set("tri", "locked", true)])
            .unwrap();
        assert!(editor.point_edit().is_none());
        editor.undo().unwrap();
        editing(&mut editor, "tri");
        editor.apply("Remove", &[Edit::remove("tri")]).unwrap();
        assert!(editor.point_edit().is_none());
    }

    #[test]
    fn a_click_selects_a_point_and_shift_adds_and_takes_away() {
        let mut editor = editor();
        editing(&mut editor, "tri");
        // The triangle's corners are on the canvas at 100,200 200,100 300,200.
        let none = Modifiers::NONE;
        editor.click_points(pos2(101.0, 199.0), none, 1.0).unwrap();
        assert_eq!(
            editor.point_edit().unwrap().selected,
            BTreeSet::from([PointRef::new(0, 0)])
        );
        editor
            .click_points(pos2(300.0, 200.0), Modifiers::SHIFT, 1.0)
            .unwrap();
        assert_eq!(editor.point_edit().unwrap().selected.len(), 2);
        editor
            .click_points(pos2(101.0, 199.0), Modifiers::SHIFT, 1.0)
            .unwrap();
        assert_eq!(
            editor.point_edit().unwrap().selected,
            BTreeSet::from([PointRef::new(0, 2)])
        );
        // A plain click on another point picks only it.
        editor.click_points(pos2(200.0, 100.0), none, 1.0).unwrap();
        assert_eq!(
            editor.point_edit().unwrap().selected,
            BTreeSet::from([PointRef::new(0, 1)])
        );
        // Clicking nowhere lets go of the points, and the mode stays.
        editor.click_points(pos2(150.0, 190.0), none, 1.0).unwrap();
        assert!(editor.point_edit().unwrap().selected.is_empty());
        // None selected, a click on the empty scene leaves it.
        editor.click_points(pos2(900.0, 900.0), none, 1.0).unwrap();
        assert!(editor.point_edit().is_none());
        assert!(editor.selection.is_empty());
    }

    #[test]
    fn a_click_on_another_layer_leaves_the_mode_and_picks_it() {
        let mut editor = editor();
        editing(&mut editor, "tri");
        editor
            .click_points(pos2(720.0, 120.0), Modifiers::NONE, 1.0)
            .unwrap();
        assert!(editor.point_edit().is_none());
        assert_eq!(editor.selection.ids(), [id("box")]);
    }

    #[test]
    fn a_click_on_the_outline_adds_a_point_as_one_undo_step() {
        let mut editor = editor();
        editing(&mut editor, "tri");
        let before = editor.document().get(&id("tri")).cloned();
        // On the left edge of the triangle: from 100,200 up to 200,100.
        editor
            .click_points(pos2(150.0, 150.0), Modifiers::NONE, 1.0)
            .unwrap();
        let (_, path) = path_of(&editor, "tri");
        assert_eq!(path.subpaths[0].anchors.len(), 4);
        let here = anchors_on_canvas(&editor, "tri");
        assert!(
            here.iter().any(|p| close(*p, pos2(150.0, 150.0))),
            "{here:?}"
        );
        // The new point is the selected one.
        assert_eq!(
            editor.point_edit().unwrap().selected,
            BTreeSet::from([PointRef::new(0, 1)])
        );
        assert_eq!(editor.undo_label().as_deref(), Some("Undo Add point"));
        editor.undo().unwrap();
        assert_eq!(editor.document().get(&id("tri")).cloned(), before);
    }

    #[test]
    fn dragging_a_point_moves_it_and_the_box_follows_without_moving_the_rest() {
        let mut editor = editor();
        editing(&mut editor, "tri");
        let before = anchors_on_canvas(&editor, "tri");
        let mut drag = editor
            .begin_point_drag(pos2(200.0, 100.0), Modifiers::NONE, 1.0)
            .unwrap();
        for y in [90.0, 70.0, 40.0] {
            editor
                .drag_points(&mut drag, pos2(200.0, y), Modifiers::CTRL, 1.0)
                .unwrap();
        }
        editor.end_point_drag(&drag);
        let after = anchors_on_canvas(&editor, "tri");
        assert!(close(after[1], pos2(200.0, 40.0)), "{after:?}");
        assert!(close(after[0], before[0]) && close(after[2], before[2]));
        // The box now surrounds the whole outline.
        let (layer, _) = path_of(&editor, "tri");
        assert_eq!(
            (layer.x, layer.y, layer.width, layer.height),
            (100.0, 40.0, 200.0, 160.0)
        );
        // Three frames, one undo step.
        assert_eq!(editor.undo_label().as_deref(), Some("Undo Move points"));
        editor.undo().unwrap();
        assert!(all_close(&anchors_on_canvas(&editor, "tri"), &before));
        assert_eq!(editor.undo_label(), None);
    }

    #[test]
    fn a_press_that_never_moves_leaves_no_undo_step() {
        let mut editor = editor();
        editing(&mut editor, "tri");
        let drag = editor
            .begin_point_drag(pos2(200.0, 100.0), Modifiers::NONE, 1.0)
            .unwrap();
        editor.end_point_drag(&drag);
        assert_eq!(editor.undo_label(), None);
        assert!(!editor.in_gesture());
        assert_eq!(editor.point_edit().unwrap().selected.len(), 1);
    }

    #[test]
    fn points_move_on_a_layer_that_is_turned_and_scaled() {
        let mut editor = editor();
        editing(&mut editor, "turned");
        let before = anchors_on_canvas(&editor, "turned");
        // Pull the first corner 30 to the right and 10 up on the canvas.
        let mut drag = editor
            .begin_point_drag(before[0], Modifiers::NONE, 1.0)
            .unwrap();
        editor
            .drag_points(
                &mut drag,
                before[0] + vec2(30.0, -10.0),
                Modifiers::CTRL,
                1.0,
            )
            .unwrap();
        editor.end_point_drag(&drag);
        let after = anchors_on_canvas(&editor, "turned");
        assert!(close(after[0], before[0] + vec2(30.0, -10.0)), "{after:?}");
        assert!(
            close(after[1], before[1]) && close(after[2], before[2]),
            "{after:?}"
        );
    }

    #[test]
    fn points_move_in_a_path_inside_a_scaled_group() {
        let mut editor = editor();
        editing(&mut editor, "inner");
        let before = anchors_on_canvas(&editor, "inner");
        let mut drag = editor
            .begin_point_drag(before[1], Modifiers::NONE, 1.0)
            .unwrap();
        editor
            .drag_points(
                &mut drag,
                before[1] + vec2(-12.0, -8.0),
                Modifiers::CTRL,
                1.0,
            )
            .unwrap();
        editor.end_point_drag(&drag);
        let after = anchors_on_canvas(&editor, "inner");
        assert!(close(after[1], before[1] + vec2(-12.0, -8.0)), "{after:?}");
        assert!(close(after[0], before[0]) && close(after[2], before[2]));
    }

    #[test]
    fn a_dragged_point_snaps_to_a_guide_and_to_the_scene_edge() {
        let mut editor = editor();
        editing(&mut editor, "tri");
        let mut drag = editor
            .begin_point_drag(pos2(200.0, 100.0), Modifiers::NONE, 1.0)
            .unwrap();
        // Three short of the scene's left edge.
        let guides = editor
            .drag_points(&mut drag, pos2(3.0, 100.0), Modifiers::NONE, 1.0)
            .unwrap();
        let after = anchors_on_canvas(&editor, "tri");
        assert!(close(after[1], pos2(0.0, 100.0)), "{after:?}");
        assert!(!guides.is_empty());
        // Control turns snapping off.
        editor
            .drag_points(&mut drag, pos2(3.0, 100.0), Modifiers::CTRL, 1.0)
            .unwrap();
        assert!(close(
            anchors_on_canvas(&editor, "tri")[1],
            pos2(3.0, 100.0)
        ));
        editor.end_point_drag(&drag);
    }

    #[test]
    fn a_dragged_point_snaps_to_another_point_of_the_path() {
        let mut editor = editor();
        editing(&mut editor, "tri");
        // The right corner is at 300,200; bring the top point to 297,150:
        // level with nothing but the corner's x.
        let mut drag = editor
            .begin_point_drag(pos2(200.0, 100.0), Modifiers::NONE, 1.0)
            .unwrap();
        editor
            .drag_points(&mut drag, pos2(297.0, 150.0), Modifiers::NONE, 1.0)
            .unwrap();
        let after = anchors_on_canvas(&editor, "tri");
        assert!(close(after[1], pos2(300.0, 150.0)), "{after:?}");
        editor.end_point_drag(&drag);
    }

    #[test]
    fn a_box_selects_the_points_inside_it() {
        let mut editor = editor();
        editing(&mut editor, "tri");
        let mut drag = editor
            .begin_point_drag(pos2(50.0, 50.0), Modifiers::NONE, 1.0)
            .unwrap();
        assert!(drag.marquee().is_some() && !drag.holds_a_step());
        editor
            .drag_points(&mut drag, pos2(250.0, 250.0), Modifiers::NONE, 1.0)
            .unwrap();
        assert_eq!(
            editor.point_edit().unwrap().selected,
            BTreeSet::from([PointRef::new(0, 0), PointRef::new(0, 1)])
        );
        editor.end_point_drag(&drag);
        // Shift keeps what was selected.
        let mut more = editor
            .begin_point_drag(pos2(280.0, 150.0), Modifiers::SHIFT, 1.0)
            .unwrap();
        editor
            .drag_points(&mut more, pos2(320.0, 250.0), Modifiers::SHIFT, 1.0)
            .unwrap();
        assert_eq!(editor.point_edit().unwrap().selected.len(), 3);
        assert_eq!(editor.undo_label(), None, "selecting is no step");
    }

    #[test]
    fn dragging_a_handle_mirrors_the_other_and_alt_moves_one_alone() {
        let mut editor = editor();
        editing(&mut editor, "tri");
        // Make the top point smooth, then pull its right handle.
        editor.toggle_smooth_at(Some(PointRef::new(0, 1))).unwrap();
        let (frame, path) = editor.read_path(&id("tri")).unwrap();
        let top = frame.world_path(&path).subpaths[0].anchors[1];
        let (h_in, h_out) = (top.handle_in.unwrap(), top.handle_out.unwrap());
        let out = pos2(h_out[0] as f32, h_out[1] as f32);
        let mut drag = editor.begin_point_drag(out, Modifiers::NONE, 1.0).unwrap();
        assert!(matches!(
            drag,
            PointDrag::Handle {
                side: Side::Out,
                ..
            }
        ));
        editor
            .drag_points(&mut drag, out + vec2(0.0, 40.0), Modifiers::NONE, 1.0)
            .unwrap();
        editor.end_point_drag(&drag);
        let (frame, path) = editor.read_path(&id("tri")).unwrap();
        let moved = frame.world_path(&path).subpaths[0].anchors[1];
        let (new_in, new_out) = (moved.handle_in.unwrap(), moved.handle_out.unwrap());
        // The point stays; the handles are still opposite each other.
        assert!(close(
            pos2(moved.point[0] as f32, moved.point[1] as f32),
            pos2(top.point[0] as f32, top.point[1] as f32)
        ));
        assert!((new_in[0] + new_out[0] - 2.0 * moved.point[0]).abs() < 0.05);
        assert!((new_in[1] + new_out[1] - 2.0 * moved.point[1]).abs() < 0.05);
        assert!((new_out[1] - h_out[1] - 40.0).abs() < 0.05);
        assert_ne!(new_in, h_in);
        // With Alt only the handle that was dragged moves.
        let held = pos2(new_out[0] as f32, new_out[1] as f32);
        let mut alone = editor.begin_point_drag(held, Modifiers::NONE, 1.0).unwrap();
        editor
            .drag_points(&mut alone, held + vec2(30.0, 0.0), Modifiers::ALT, 1.0)
            .unwrap();
        editor.end_point_drag(&alone);
        let (frame, path) = editor.read_path(&id("tri")).unwrap();
        let last = frame.world_path(&path).subpaths[0].anchors[1];
        assert_eq!(last.handle_in, Some(new_in));
        assert!((last.handle_out.unwrap()[0] - new_out[0] - 30.0).abs() < 0.05);
    }

    #[test]
    fn only_the_handles_of_selected_points_can_be_grabbed() {
        let mut editor = editor();
        editing(&mut editor, "tri");
        editor.toggle_smooth_at(Some(PointRef::new(0, 1))).unwrap();
        let (frame, path) = editor.read_path(&id("tri")).unwrap();
        let carried = frame.world_path(&path);
        let h = carried.subpaths[0].anchors[1].handle_out.unwrap();
        let handle_at = pos2(h[0] as f32, h[1] as f32);
        assert!(matches!(
            editor.point_hit(handle_at, 1.0),
            Some(PointHit::Handle(..))
        ));
        editor.deselect_points();
        assert!(!matches!(
            editor.point_hit(handle_at, 1.0),
            Some(PointHit::Handle(..))
        ));
    }

    #[test]
    fn a_double_click_on_a_point_switches_it_between_corner_and_smooth() {
        let mut editor = editor();
        editing(&mut editor, "tri");
        editor.double_click_point(pos2(200.0, 100.0), 1.0).unwrap();
        let (_, path) = path_of(&editor, "tri");
        assert!(ops::is_smooth(&path, PointRef::new(0, 1)));
        assert_eq!(
            editor.undo_label().as_deref(),
            Some("Undo Corner or smooth")
        );
        editor.double_click_point(pos2(200.0, 100.0), 1.0).unwrap();
        let (_, path) = path_of(&editor, "tri");
        assert!(!ops::is_smooth(&path, PointRef::new(0, 1)));
        // ⌘-click does the same.
        editor
            .click_points(pos2(200.0, 100.0), Modifiers::COMMAND, 1.0)
            .unwrap();
        let (_, path) = path_of(&editor, "tri");
        assert!(ops::is_smooth(&path, PointRef::new(0, 1)));
        // On the scene, nothing.
        editor.double_click_point(pos2(900.0, 900.0), 1.0).unwrap();
    }

    #[test]
    fn delete_takes_the_selected_points_and_the_path_stays_one_layer() {
        let mut editor = editor();
        editing(&mut editor, "tri");
        assert_eq!(editor.delete_points(true), Ok(Deleted::Nothing));
        editor
            .click_points(pos2(200.0, 100.0), Modifiers::NONE, 1.0)
            .unwrap();
        assert_eq!(editor.delete_points(true), Ok(Deleted::Points));
        let (layer, path) = path_of(&editor, "tri");
        assert_eq!(path.subpaths[0].anchors.len(), 2);
        // The box fits what is left: the base of the triangle.
        assert_eq!(
            (layer.x, layer.y, layer.width, layer.height),
            (100.0, 200.0, 200.0, 1.0)
        );
        assert!(editor.point_edit().unwrap().selected.is_empty());
        assert_eq!(editor.undo_label().as_deref(), Some("Undo Delete points"));
        // Everything selected is the layer's to delete, not the path's.
        editor.select_all_points();
        assert_eq!(editor.delete_points(true), Ok(Deleted::WholePath));
        assert_eq!(path_of(&editor, "tri").1.subpaths[0].anchors.len(), 2);
    }

    #[test]
    fn delete_can_split_the_path_instead() {
        let mut editor = editor();
        editing(&mut editor, "tri");
        // Open the triangle first, then cut at the top point.
        editor
            .click_points(pos2(300.0, 200.0), Modifiers::NONE, 1.0)
            .unwrap();
        assert_eq!(editor.open_path(), Ok(true));
        let (_, path) = path_of(&editor, "tri");
        assert!(!path.subpaths[0].closed);
        // Insert a point so a cut leaves two pieces of two.
        editor
            .click_points(pos2(150.0, 150.0), Modifiers::NONE, 1.0)
            .unwrap();
        editor
            .click_points(pos2(250.0, 150.0), Modifiers::NONE, 1.0)
            .unwrap();
        assert_eq!(path_of(&editor, "tri").1.subpaths[0].anchors.len(), 5);
        editor
            .click_points(pos2(200.0, 100.0), Modifiers::NONE, 1.0)
            .unwrap();
        assert_eq!(editor.delete_points(false), Ok(Deleted::Points));
        assert_eq!(path_of(&editor, "tri").1.subpaths.len(), 2);
    }

    #[test]
    fn a_path_closes_and_opens_again_as_one_step_each() {
        let mut editor = editor();
        editing(&mut editor, "tri");
        assert!(!editor.can_close_path(), "it is closed already");
        assert!(!editor.can_open_path(), "no point is selected");
        editor
            .click_points(pos2(300.0, 200.0), Modifiers::NONE, 1.0)
            .unwrap();
        assert!(editor.can_open_path());
        assert_eq!(editor.open_path(), Ok(true));
        assert_eq!(editor.undo_label().as_deref(), Some("Undo Open path"));
        assert!(editor.can_close_path());
        assert_eq!(editor.close_path(), Ok(true));
        assert!(path_of(&editor, "tri").1.subpaths[0].closed);
        assert_eq!(editor.close_path(), Ok(false));
    }

    #[test]
    fn the_arrow_keys_move_the_selected_points_on_the_canvas() {
        let mut editor = editor();
        editing(&mut editor, "turned");
        let before = anchors_on_canvas(&editor, "turned");
        assert_eq!(
            editor.nudge_points(vec2(1.0, 0.0)),
            Ok(false),
            "none selected"
        );
        editor
            .click_points(before[2], Modifiers::NONE, 1.0)
            .unwrap();
        assert_eq!(editor.nudge_points(vec2(10.0, 0.0)), Ok(true));
        let after = anchors_on_canvas(&editor, "turned");
        assert!(close(after[2], before[2] + vec2(10.0, 0.0)), "{after:?}");
        assert!(close(after[0], before[0]) && close(after[1], before[1]));
        assert_eq!(editor.undo_label().as_deref(), Some("Undo Nudge points"));
    }

    #[test]
    fn the_layers_animations_are_left_as_they_were() {
        let mut editor = editor();
        editing(&mut editor, "tri");
        let animation = editor.document().get(&id("drift")).cloned();
        editor
            .click_points(pos2(150.0, 150.0), Modifiers::NONE, 1.0)
            .unwrap();
        editor.nudge_points(vec2(5.0, 5.0)).unwrap();
        assert_eq!(editor.document().get(&id("drift")).cloned(), animation);
        assert_eq!(
            editor
                .document()
                .get(&id("drift"))
                .and_then(|n| n.target().cloned()),
            Some(id("tri"))
        );
    }

    #[test]
    fn the_overlay_shows_the_outline_the_points_and_the_selected_handles() {
        let mut editor = editor();
        assert!(editor.points_overlay(None).is_none());
        editing(&mut editor, "tri");
        editor.toggle_smooth_at(Some(PointRef::new(0, 1))).unwrap();
        let hover = editor.point_hit(pos2(300.0, 200.0), 1.0);
        let overlay = editor.points_overlay(hover).unwrap();
        assert_eq!(overlay.outline.len(), 1);
        assert_eq!(overlay.anchors.len(), 3);
        assert_eq!(overlay.anchors[1].1, PointState::Selected);
        assert_eq!(overlay.anchors[2].1, PointState::Hovered);
        assert_eq!(overlay.anchors[0].1, PointState::Normal);
        assert_eq!(overlay.handles.len(), 2);
        assert!(overlay.add_at.is_none());
        let on_outline = editor.point_hit(pos2(200.0, 200.0), 1.0);
        assert!(matches!(on_outline, Some(PointHit::Segment { .. })));
        let overlay = editor.points_overlay(on_outline).unwrap();
        assert!(overlay.add_at.is_some());
    }

    #[test]
    fn a_far_click_misses_and_zooming_out_makes_the_reach_wider_on_the_canvas() {
        let mut editor = editor();
        editing(&mut editor, "tri");
        assert!(editor.point_hit(pos2(215.0, 100.0), 1.0).is_none());
        // Zoomed to a tenth, six points on screen are sixty on the canvas.
        assert!(matches!(
            editor.point_hit(pos2(215.0, 100.0), 0.1),
            Some(PointHit::Anchor(_))
        ));
        let _ = Arc::clone(editor.document());
    }

    #[test]
    fn opening_a_version_five_file_with_a_path_still_works() {
        // A path written by the pen in a version 5 file opens and edits as
        // it always did, and is saved as the current version.
        let mut editor = editor();
        editing(&mut editor, "tri");
        editor
            .click_points(pos2(150.0, 150.0), Modifiers::NONE, 1.0)
            .unwrap();
        let json = io::to_string(editor.document());
        assert!(
            json.contains(&format!("\"version\": {}", io::VERSION)),
            "{json}"
        );
        assert!(io::parse(&json).is_ok());
    }
}
