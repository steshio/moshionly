//! Straight lines and arrows: drawing them, moving an end, and typing a
//! length and an angle.
//!
//! A line is a `path` layer of one open piece with two anchors and no
//! curve handles. There is no layer type of its own, so everything that
//! works on paths (strokes, end styles, animation, export) works on lines.
//! The layer's box is the box around its two ends, at least one pixel across
//! each way, and its anchors sit in that box as fractions.
//!
//! Positions are on the canvas, angles in degrees clockwise from pointing
//! right, as rotation is everywhere else.

use std::f32::consts::{FRAC_1_SQRT_2, FRAC_PI_4};

use egui::{Pos2, Vec2, pos2, vec2};
use moshionly_core::model::{EndStyle, LayerProps, NodeData, PathData, PathLayer, Stroke};
use moshionly_core::{Affine, Color, Document, Edit, EditError, NodeId, Point, build};
use serde_json::{Value, json};

use super::Editor;
use super::create::CreateError;
use super::describe::next_name;
use super::inspect::tidy;
use super::selection::{is_held, is_hidden};
use super::snap::{SnapTargets, snap_point};
use super::transform::Item;
use crate::shell::Tool;

/// Width of the stroke a new line gets.
const STROKE_WIDTH: f64 = 2.0;

/// How long a line placed with a click is.
pub const DEFAULT_LINE: f32 = 100.0;

/// A selected line: where its two ends are on the canvas.
#[derive(Clone, Debug, PartialEq)]
pub struct LineEnds {
    /// The layer.
    pub id: NodeId,
    /// Its first anchor.
    pub start: Pos2,
    /// Its last anchor, which has the arrowhead of an arrow.
    pub end: Pos2,
}

impl LineEnds {
    /// How long the line is.
    pub fn length(&self) -> f64 {
        f64::from((self.end - self.start).length())
    }

    /// The direction from the start to the end, in degrees clockwise from
    /// pointing right, from -180 to 180.
    pub fn angle(&self) -> f64 {
        let along = self.end - self.start;
        f64::from(along.y).atan2(f64::from(along.x)).to_degrees()
    }
}

/// The two ends of `path` in its layer's unit square, when it is a line: a
/// single open piece of two anchors without curve handles.
pub fn line_anchors(path: &PathData) -> Option<[[f64; 2]; 2]> {
    let [piece] = path.subpaths.as_slice() else {
        return None;
    };
    let [first, last] = piece.anchors.as_slice() else {
        return None;
    };
    let straight = first.handle_in.is_none()
        && first.handle_out.is_none()
        && last.handle_in.is_none()
        && last.handle_out.is_none();
    (!piece.closed && straight).then_some([first.point, last.point])
}

/// `end` moved to the nearest of the eight directions from `start` that
/// are 45 degrees apart, at the same distance.
pub fn constrained(start: Pos2, end: Pos2) -> Pos2 {
    const UNITS: [Vec2; 8] = [
        vec2(1.0, 0.0),
        vec2(FRAC_1_SQRT_2, FRAC_1_SQRT_2),
        vec2(0.0, 1.0),
        vec2(-FRAC_1_SQRT_2, FRAC_1_SQRT_2),
        vec2(-1.0, 0.0),
        vec2(-FRAC_1_SQRT_2, -FRAC_1_SQRT_2),
        vec2(0.0, -1.0),
        vec2(FRAC_1_SQRT_2, -FRAC_1_SQRT_2),
    ];
    let along = end - start;
    let length = along.length();
    if length == 0.0 {
        return end;
    }
    let step = (along.y.atan2(along.x) / FRAC_PI_4).round() as i32;
    start + UNITS[step.rem_euclid(8) as usize] * length
}

/// `end` pulled onto the lines of `targets` within `threshold`, and the
/// guides to draw. With `along`, the end stays on the ray from `start`
/// through it (a line held to 45 degrees): it slides along the ray to meet
/// a line instead of leaving it.
pub fn snapped_end(
    start: Pos2,
    end: Pos2,
    targets: &SnapTargets,
    threshold: f32,
    along: bool,
) -> (Pos2, Vec<[Pos2; 2]>) {
    if !along {
        let snapped = snap_point(end, targets, threshold, true, true);
        return (end + snapped.offset, snapped.guides);
    }
    let ray = end - start;
    let across_x = snap_point(end, targets, threshold, ray.x != 0.0, false);
    let across_y = snap_point(end, targets, threshold, false, ray.y != 0.0);
    let (gap_x, gap_y) = (across_x.offset.x.abs(), across_y.offset.y.abs());
    let nearest = match (gap_x > 0.0, gap_y > 0.0) {
        (false, false) => return (end, across_x.guides),
        (true, false) => (across_x, true),
        (false, true) => (across_y, false),
        (true, true) if gap_x <= gap_y => (across_x, true),
        (true, true) => (across_y, false),
    };
    let (snapped, on_x) = nearest;
    let share = if on_x {
        (end.x + snapped.offset.x - start.x) / ray.x
    } else {
        (end.y + snapped.offset.y - start.y) / ray.y
    };
    (start + ray * share, snapped.guides)
}

/// A number for fractions of a box, which keeps a millionth.
fn fraction(value: f64) -> f64 {
    let rounded = (value * 1e6).round() / 1e6;
    if rounded == 0.0 { 0.0 } else { rounded }
}

/// The edit that makes the layer of `item` a line from `start` to `end` on
/// the canvas: its box is the box around them, unturned and unscaled, in
/// the coordinates of its parent.
pub fn line_edit(item: &Item, start: Pos2, end: Pos2) -> Edit {
    let to_parent = |at: Pos2| {
        let in_artboard = Point::new(
            f64::from(at.x) - item.origin.x,
            f64::from(at.y) - item.origin.y,
        );
        item.parent
            .invert()
            .map_or(in_artboard, |inverse| inverse.apply(in_artboard))
    };
    let (a, b) = (to_parent(start), to_parent(end));
    let (left, top) = (a.x.min(b.x), a.y.min(b.y));
    // A flat line has no height (or a plumb one no width): the box gets a
    // pixel, so that the anchors stay fractions of something.
    let (width, height) = ((a.x - b.x).abs().max(1.0), (a.y - b.y).abs().max(1.0));
    let anchor = |p: Point| json!({ "point": [fraction((p.x - left) / width), fraction((p.y - top) / height)] });
    let path: Value = json!({ "subpaths": [{ "anchors": [anchor(a), anchor(b)] }] });
    Edit::update(
        item.id.clone(),
        [
            ("x", Value::from(tidy(left))),
            ("y", Value::from(tidy(top))),
            ("width", Value::from(tidy(width))),
            ("height", Value::from(tidy(height))),
            ("rotation", Value::from(0.0)),
            ("scale", Value::from(1.0)),
            ("path", path),
        ],
    )
}

/// Where the ends of line `id` of `document` are on the canvas, when it is
/// one.
pub fn line_ends_in(document: &Document, id: &NodeId) -> Option<LineEnds> {
    let node = document.get(id)?;
    let NodeData::Path(path) = &node.data else {
        return None;
    };
    let [first, last] = line_anchors(&path.path)?;
    let item = Item::of(document, id)?;
    let layer = Affine::layer(
        item.x,
        item.y,
        item.width,
        item.height,
        item.rotation,
        item.scale,
    );
    let on_canvas = |unit: [f64; 2]| {
        let at = item
            .parent
            .apply(layer.apply(Point::new(unit[0] * item.width, unit[1] * item.height)));
        pos2((at.x + item.origin.x) as f32, (at.y + item.origin.y) as f32)
    };
    Some(LineEnds {
        id: id.clone(),
        start: on_canvas(first),
        end: on_canvas(last),
    })
}

/// The edit that gives line `id` of `document` the length `length`,
/// keeping its start and its angle.
pub fn length_edit(document: &Document, id: &NodeId, length: f64) -> Option<Edit> {
    let line = line_ends_in(document, id)?;
    let angle = line.angle().to_radians();
    let along = vec2(angle.cos() as f32, angle.sin() as f32) * length.max(0.0) as f32;
    Some(line_edit(
        &Item::of(document, id)?,
        line.start,
        line.start + along,
    ))
}

/// The edit that turns line `id` of `document` about its start to point at
/// `angle` degrees, keeping its length.
pub fn angle_edit(document: &Document, id: &NodeId, angle: f64) -> Option<Edit> {
    let line = line_ends_in(document, id)?;
    let angle = angle.to_radians();
    let along = vec2(angle.cos() as f32, angle.sin() as f32) * line.length() as f32;
    Some(line_edit(
        &Item::of(document, id)?,
        line.start,
        line.start + along,
    ))
}

impl Editor {
    /// Where the ends of line `id` are on the canvas, when it is one.
    pub fn line_ends(&self, id: &NodeId) -> Option<LineEnds> {
        line_ends_in(&self.document, id)
    }

    /// The line that is selected alone, if one is and it can be changed:
    /// the one thing that shows end handles instead of a box.
    pub fn selected_line(&self) -> Option<LineEnds> {
        let [id] = self.selection.ids() else {
            return None;
        };
        if is_held(&self.document, id) {
            return None;
        }
        self.line_ends(id)
    }

    /// The line whose ends are drawn and can be dragged: the selected line,
    /// unless it is hidden. A hidden layer stays selected but draws nothing
    /// on the canvas, so it has no handles; its length and angle can still
    /// be typed in the Design panel, which uses
    /// [`selected_line`](Self::selected_line).
    pub fn handled_line(&self) -> Option<LineEnds> {
        self.selected_line()
            .filter(|line| !is_hidden(&self.document, &line.id))
    }

    /// Makes layer `id` a line from `start` to `end` on the canvas.
    pub fn set_line(
        &mut self,
        id: &NodeId,
        start: Pos2,
        end: Pos2,
        summary: &str,
    ) -> Result<bool, EditError> {
        let Some(item) = Item::of(&self.document, id) else {
            return Ok(false);
        };
        self.apply(summary, &[line_edit(&item, start, end)])
    }

    /// Gives the selected line a length, keeping its start and its angle.
    pub fn set_line_length(&mut self, length: f64) -> Result<bool, EditError> {
        let Some(line) = self.selected_line() else {
            return Ok(false);
        };
        let edit = length_edit(&self.document, &line.id, length);
        self.apply("Change length", &edit.into_iter().collect::<Vec<_>>())
    }

    /// Turns the selected line about its start to point at `angle` degrees
    /// clockwise from pointing right, keeping its length.
    pub fn set_line_angle(&mut self, angle: f64) -> Result<bool, EditError> {
        let Some(line) = self.selected_line() else {
            return Ok(false);
        };
        let edit = angle_edit(&self.document, &line.id, angle);
        self.apply("Change angle", &edit.into_iter().collect::<Vec<_>>())
    }

    /// Adds a line or an arrow from `start` to `end` on the canvas, into
    /// `holder`: a scene, or a frame in one. Returns its id. It is drawn in
    /// dark ink, two pixels wide, with no fill, and an arrow has a triangle
    /// at its end.
    pub fn add_line(
        &mut self,
        tool: Tool,
        start: Pos2,
        end: Pos2,
        holder: Option<&NodeId>,
    ) -> Result<NodeId, CreateError> {
        let holder = holder.ok_or(CreateError::NoArtboard)?;
        let scene = self
            .document
            .artboard_of(holder)
            .map(|scene| scene.id.clone())
            .ok_or(CreateError::NoArtboard)?;
        let parent = self
            .document
            .world_transform(holder)
            .ok_or(CreateError::NoArtboard)?;
        let (base, end_style) = match tool {
            Tool::Arrow => ("Arrow", EndStyle::TriangleArrow),
            _ => ("Line", EndStyle::None),
        };
        let names: Vec<&str> = self
            .document
            .nodes_unordered()
            .map(|node| node.name())
            .collect();
        let name = next_name(base, names);
        let layer = PathLayer {
            layer: LayerProps::new(name, 0.0, 0.0, 1.0, 1.0),
            fill: None,
            stroke: Some(Stroke {
                end_style,
                ..Stroke::solid(Color::rgb(0x1E, 0x1E, 0x1E), STROKE_WIDTH)
            }),
            path: PathData::default(),
        };
        let (id, mut edits) = build::add_layer(&self.document, holder, layer)?;
        // Place it like any move of an end: one edit that knows the parent.
        let item = Item {
            id: id.clone(),
            artboard: false,
            x: 0.0,
            y: 0.0,
            width: 1.0,
            height: 1.0,
            rotation: 0.0,
            scale: 1.0,
            origin: {
                let board = self
                    .artboard_rect(&scene)
                    .ok_or(CreateError::NoArtboard)?
                    .min;
                Point::new(f64::from(board.x), f64::from(board.y))
            },
            parent,
            auto_size: None,
            scales_contents: false,
        };
        edits.push(line_edit(&item, start, end));
        self.apply(&format!("Add {}", base.to_lowercase()), &edits)?;
        Ok(id)
    }
}

#[cfg(test)]
mod tests {
    use moshionly_core::model::{Anchor, Subpath};

    use super::super::view::tests::editor;
    use super::*;

    fn line_path(a: [f64; 2], b: [f64; 2]) -> PathData {
        PathData {
            subpaths: vec![Subpath {
                anchors: vec![Anchor::corner(a[0], a[1]), Anchor::corner(b[0], b[1])],
                closed: false,
            }],
            ..PathData::default()
        }
    }

    #[test]
    fn only_a_straight_open_piece_of_two_anchors_is_a_line() {
        assert_eq!(
            line_anchors(&line_path([0.0, 0.0], [1.0, 1.0])),
            Some([[0.0, 0.0], [1.0, 1.0]])
        );
        let mut curved = line_path([0.0, 0.0], [1.0, 1.0]);
        curved.subpaths[0].anchors[0].handle_out = Some([0.5, 0.0]);
        assert_eq!(line_anchors(&curved), None);
        let mut closed = line_path([0.0, 0.0], [1.0, 1.0]);
        closed.subpaths[0].closed = true;
        assert_eq!(line_anchors(&closed), None);
        let mut three = line_path([0.0, 0.0], [1.0, 1.0]);
        three.subpaths[0].anchors.push(Anchor::corner(2.0, 0.0));
        assert_eq!(line_anchors(&three), None);
        assert_eq!(line_anchors(&PathData::default()), None);
    }

    #[test]
    fn shift_holds_the_line_to_steps_of_45_degrees() {
        let start = pos2(100.0, 100.0);
        // A little off the horizontal: it goes flat, at the same length.
        let flat = constrained(start, pos2(200.0, 110.0));
        assert_eq!(flat.y, 100.0);
        assert!((flat.x - 100.0 - 100.5).abs() < 0.1);
        // Close to a diagonal: exactly a diagonal.
        let diagonal = constrained(start, pos2(150.0, 140.0));
        assert!(((diagonal.x - 100.0) - (diagonal.y - 100.0)).abs() < 1e-4);
        // Up and to the left is a direction too.
        let up = constrained(start, pos2(103.0, 40.0));
        assert_eq!(up.x, 100.0);
        assert!(up.y < 40.0);
        let back = constrained(start, pos2(10.0, 98.0));
        assert_eq!(back.y, 100.0);
        assert_eq!(constrained(start, start), start);
    }

    #[test]
    fn a_line_held_to_its_ray_slides_along_it_to_snap() {
        let targets =
            SnapTargets::from_rects([egui::Rect::from_min_max(pos2(0.0, 0.0), pos2(300.0, 300.0))]);
        let start = pos2(100.0, 100.0);
        // A diagonal ray ending 2 short of the edge at x = 300: it slides
        // along the diagonal to land on it, and so is still a diagonal.
        let (end, guides) = snapped_end(start, pos2(298.0, 298.0), &targets, 6.0, true);
        assert_eq!(end, pos2(300.0, 300.0));
        assert!(!guides.is_empty());
        // A horizontal ray only moves along x.
        let (end, _) = snapped_end(start, pos2(297.0, 100.0), &targets, 6.0, true);
        assert_eq!(end, pos2(300.0, 100.0));
        // Free, it snaps each way on its own, and far from anything it stays.
        let (end, _) = snapped_end(start, pos2(298.0, 150.0), &targets, 6.0, false);
        assert_eq!(end.x, 300.0);
        let (end, guides) = snapped_end(start, pos2(250.0, 250.0), &targets, 6.0, false);
        assert_eq!(end, pos2(250.0, 250.0));
        assert!(
            guides
                .iter()
                .all(|[a, b]| a == b || a.x == b.x || a.y == b.y)
        );
    }

    #[test]
    fn a_line_is_added_with_its_ends_where_they_were_given() {
        let mut editor = editor();
        let artboard = editor.artboard_at(pos2(200.0, 500.0)).unwrap();
        let origin = editor.artboard_rect(&artboard).unwrap().min;
        let start = origin + vec2(40.0, 60.0);
        let end = origin + vec2(240.0, 20.0);
        let id = editor
            .add_line(Tool::Arrow, start, end, Some(&artboard))
            .unwrap();
        let node = editor.document().get(&id).unwrap();
        let NodeData::Path(path) = &node.data else {
            panic!("a line is a path");
        };
        assert_eq!(node.name(), "Arrow 1");
        assert!(path.fill.is_none());
        let stroke = path.stroke.as_ref().unwrap();
        assert_eq!(stroke.end_style, EndStyle::TriangleArrow);
        assert_eq!(stroke.start_style, EndStyle::None);
        assert_eq!(
            (
                path.layer.x,
                path.layer.y,
                path.layer.width,
                path.layer.height
            ),
            (40.0, 20.0, 200.0, 40.0)
        );
        // Drawn from the lower left to the upper right: the start is the
        // bottom-left corner of the box.
        let anchors = line_anchors(&path.path).unwrap();
        assert_eq!(anchors, [[0.0, 1.0], [1.0, 0.0]]);
        let ends = editor.line_ends(&id).unwrap();
        assert_eq!((ends.start, ends.end), (start, end));
        assert!((ends.length() - 203.96).abs() < 0.01);
        assert!((ends.angle() + 11.31).abs() < 0.01);
        // The second line takes the next number, the first is untouched.
        let second = editor
            .add_line(Tool::Line, start, end, Some(&artboard))
            .unwrap();
        assert_eq!(editor.document().get(&second).unwrap().name(), "Line 1");
        let stroke = |editor: &Editor, id: &NodeId| match &editor.document().get(id).unwrap().data {
            NodeData::Path(path) => path.stroke.clone().unwrap(),
            _ => panic!(),
        };
        assert_eq!(stroke(&editor, &second).end_style, EndStyle::None);
    }

    #[test]
    fn a_flat_line_has_a_box_one_pixel_high_with_the_line_on_its_top() {
        let mut editor = editor();
        let artboard = editor.artboard_at(pos2(200.0, 500.0)).unwrap();
        let origin = editor.artboard_rect(&artboard).unwrap().min;
        let id = editor
            .add_line(
                Tool::Line,
                origin + vec2(10.0, 30.0),
                origin + vec2(110.0, 30.0),
                Some(&artboard),
            )
            .unwrap();
        let layer = editor.document().get(&id).unwrap().layer().unwrap().clone();
        assert_eq!((layer.y, layer.width, layer.height), (30.0, 100.0, 1.0));
        let ends = editor.line_ends(&id).unwrap();
        assert_eq!(ends.start.y, ends.end.y);
        assert_eq!(ends.length(), 100.0);
        assert_eq!(ends.angle(), 0.0);
    }

    #[test]
    fn typing_a_length_or_an_angle_moves_the_end_and_keeps_the_start() {
        let mut editor = editor();
        let artboard = editor.artboard_at(pos2(200.0, 500.0)).unwrap();
        let origin = editor.artboard_rect(&artboard).unwrap().min;
        let start = origin + vec2(50.0, 50.0);
        let id = editor
            .add_line(Tool::Line, start, start + vec2(100.0, 0.0), Some(&artboard))
            .unwrap();
        editor.selection.select(id.clone());
        assert!(editor.set_line_length(250.0).unwrap());
        let line = editor.selected_line().unwrap();
        assert_eq!(line.start, start);
        assert_eq!(line.length(), 250.0);
        assert_eq!(line.angle(), 0.0);
        assert!(editor.set_line_angle(90.0).unwrap());
        let line = editor.selected_line().unwrap();
        assert!((line.end.x - start.x).abs() < 1e-3);
        assert!((line.end.y - (start.y + 250.0)).abs() < 1e-3);
        assert!((line.angle() - 90.0).abs() < 1e-6);
        // A negative angle points up.
        editor.set_line_angle(-45.0).unwrap();
        assert!(editor.selected_line().unwrap().end.y < start.y);
        // Each is one undo step.
        assert_eq!(editor.undo_label().as_deref(), Some("Undo Change angle"));
        // Only a line has these.
        editor.selection.select(NodeId::from("loose"));
        assert!(editor.selected_line().is_none());
        assert!(!editor.set_line_length(10.0).unwrap());
    }

    /// A line in the demo's card group, which is turned by 30 degrees and
    /// scaled by 1.5 about its box, selected.
    fn with_a_line_in_a_turned_group() -> (Editor, NodeId) {
        let mut editor = editor();
        let card = NodeId::from("card");
        editor
            .apply(
                "Turn the card",
                &[Edit::update(
                    card.clone(),
                    [("rotation", Value::from(30.0)), ("scale", Value::from(1.5))],
                )],
            )
            .unwrap();
        let layer = PathLayer {
            layer: LayerProps::new("Line in the card", 40.0, 60.0, 120.0, 30.0),
            fill: None,
            stroke: Some(Stroke::solid(Color::rgb(0, 0, 0), STROKE_WIDTH)),
            path: line_path([0.0, 0.0], [1.0, 1.0]),
        };
        let (id, edits) = build::add_layer(editor.document(), &card, layer).unwrap();
        editor.apply("Add", &edits).unwrap();
        editor.selection.select(id.clone());
        (editor, id)
    }

    #[test]
    fn dragging_an_end_of_a_line_in_a_turned_and_scaled_group_keeps_the_other_end_put() {
        use crate::viewport::{Handle, LineEnd};
        use egui::Modifiers;

        let (mut editor, id) = with_a_line_in_a_turned_group();
        let before = editor.selected_line().unwrap();
        // The group turns and scales the line: its ends are not where the
        // layer's own numbers say.
        assert!((before.length() - 1.5 * 123.69).abs() < 0.1, "{before:?}");
        for (end, target) in [
            (LineEnd::End, pos2(420.0, 140.0)),
            (LineEnd::Start, pos2(90.0, 330.0)),
        ] {
            let was = editor.selected_line().unwrap();
            let (moving, fixed) = match end {
                LineEnd::Start => (was.start, was.end),
                LineEnd::End => (was.end, was.start),
            };
            let drag = editor
                .begin_handle(Handle::LineEnd(end), moving)
                .expect("the line has handles");
            editor.drag_to(&drag, target, Modifiers::CTRL, 1.0).unwrap();
            editor.end_drag();
            let now = editor.selected_line().unwrap();
            let (moved, stayed) = match end {
                LineEnd::Start => (now.start, now.end),
                LineEnd::End => (now.end, now.start),
            };
            assert!((moved - target).length() < 0.01, "{end:?}: {now:?}");
            assert!((stayed - fixed).length() < 0.01, "{end:?}: {now:?}");
        }
        // Typing a length keeps the start and the angle on the canvas too.
        let was = editor.selected_line().unwrap();
        assert!(editor.set_line_length(200.0).unwrap());
        let now = editor.selected_line().unwrap();
        assert!((now.start - was.start).length() < 0.01, "{now:?}");
        assert!((now.length() - 200.0).abs() < 0.01, "{now:?}");
        assert!((now.angle() - was.angle()).abs() < 0.01, "{now:?}");
        assert!(editor.line_ends(&id).is_some());
    }

    #[test]
    fn a_line_in_a_hidden_group_shows_no_handles() {
        let (mut editor, _) = with_a_line_in_a_turned_group();
        assert!(editor.handled_line().is_some());
        editor
            .apply("Hide", &[Edit::set(NodeId::from("card"), "hidden", true)])
            .unwrap();
        assert!(editor.selected_line().is_some(), "still selected");
        assert!(editor.handled_line().is_none());
    }

    #[test]
    fn a_line_that_is_locked_shows_no_handles() {
        let mut editor = editor();
        let artboard = editor.artboard_at(pos2(200.0, 500.0)).unwrap();
        let origin = editor.artboard_rect(&artboard).unwrap().min;
        let id = editor
            .add_line(
                Tool::Line,
                origin + vec2(10.0, 10.0),
                origin + vec2(60.0, 60.0),
                Some(&artboard),
            )
            .unwrap();
        editor.selection.select(id.clone());
        assert!(editor.selected_line().is_some());
        editor
            .apply("Lock", &[Edit::set(id.clone(), "locked", true)])
            .unwrap();
        assert!(editor.selected_line().is_none());
        assert!(editor.line_ends(&id).is_some(), "it is still a line");
    }
}
