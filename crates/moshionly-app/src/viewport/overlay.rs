//! What is drawn over the artboards: selection, hover, marquee and guides.
//!
//! The viewport is handed these as plain geometry in world coordinates and
//! draws them at screen scale, so lines stay one point wide and handles stay
//! the same size at every zoom.

use egui::{Align2, Color32, Painter, Pos2, Rect, Shape, Stroke, StrokeKind, Ui, Vec2, pos2};

use super::{
    camera::Camera,
    handles::{Anchor, GradientHandle, OrientedBox},
};
use crate::{
    theme::Theme,
    widgets::{numeric::format_value, paint},
};

/// A distance shown on the canvas: a line between two points with a label.
#[derive(Clone, Debug, PartialEq)]
pub struct Measurement {
    /// One end, in world coordinates.
    pub from: Pos2,
    /// The other end.
    pub to: Pos2,
    /// The text at the middle of the line, usually the distance.
    pub label: String,
}

/// A path being drawn with the pen, in world coordinates.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PenOverlay {
    /// The outline so far, flattened to a polyline, with a line on to the
    /// pointer.
    pub path: Vec<Pos2>,
    /// The anchors.
    pub anchors: Vec<Pos2>,
    /// Handle lines, from an anchor to its handle.
    pub handles: Vec<[Pos2; 2]>,
    /// The pointer is over the first anchor: a click closes the path.
    pub closing: bool,
}

/// How an anchor of a path being edited is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PointState {
    /// Not selected.
    Normal,
    /// Under the pointer: a little larger.
    Hovered,
    /// Selected: filled.
    Selected,
}

/// The points of a path layer being edited, in world coordinates.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PointsOverlay {
    /// The outline, flattened to a polyline for each subpath.
    pub outline: Vec<Vec<Pos2>>,
    /// The anchors, with how each is drawn.
    pub anchors: Vec<(Pos2, PointState)>,
    /// Handles: the line from an anchor to its handle, and whether the
    /// pointer is on it.
    pub handles: Vec<([Pos2; 2], bool)>,
    /// Where a click on the outline under the pointer would add a point.
    pub add_at: Option<Pos2>,
}

/// The handles of a gradient being edited, in world coordinates.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GradientHandles {
    /// The points that can be dragged, each with the colour of the stop it
    /// stands for.
    pub points: Vec<(GradientHandle, Pos2, Color32)>,
    /// Straight lines through the points: a linear gradient's line, a
    /// radial gradient's two radii.
    pub lines: Vec<[Pos2; 2]>,
    /// A radial gradient's ellipse, as a closed outline.
    pub ellipse: Vec<Pos2>,
}

/// Everything the viewport draws over the artboards, in world coordinates.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Overlays {
    /// The box of each selected layer, drawn as a thin outline.
    pub outlines: Vec<OrientedBox>,
    /// The box around the whole selection, drawn with resize handles. Its
    /// handles can be dragged, and just outside its corners it rotates.
    pub selection: Option<OrientedBox>,
    /// A selected straight line: its two ends. Drawn with a handle on each
    /// end instead of a box, and each end can be dragged.
    pub line: Option<[Pos2; 2]>,
    /// Shows the selection's size under its box.
    pub show_size: bool,
    /// The box of the layer under the pointer.
    pub hover: Option<OrientedBox>,
    /// A rubber-band selection in progress.
    pub marquee: Option<Rect>,
    /// Snapping guides: lines from one point to another.
    pub guides: Vec<[Pos2; 2]>,
    /// Distances to show.
    pub measurements: Vec<Measurement>,
    /// A path being drawn with the pen.
    pub pen: Option<PenOverlay>,
    /// The points of a path layer being edited.
    pub points: Option<PointsOverlay>,
    /// A box drawn around text being edited on the canvas.
    pub editing: Option<OrientedBox>,
    /// Paths layers travel while animating: the points of each, with dots
    /// where a move starts or ends.
    pub paths: Vec<(Vec<Pos2>, Vec<Pos2>)>,
    /// The handles of the gradient being edited. They can be dragged, and
    /// are grabbed before the selection box's handles.
    pub gradient: Option<GradientHandles>,
}

impl Overlays {
    /// True when there is nothing to draw.
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

/// Draws `overlays` for a viewport at `viewport` seen through `camera`.
pub(super) fn paint(ui: &Ui, viewport: Rect, camera: &Camera, overlays: &Overlays) {
    let theme = Theme::of(ui);
    let c = &theme.color;
    let painter = ui.painter_at(viewport);
    let accent = Stroke::new(1.0, c.accent);

    if let Some(hover) = overlays.hover
        && overlays.selection != Some(hover)
    {
        outline(
            &painter,
            &hover.to_screen(camera, viewport),
            Stroke::new(1.0, c.accent.gamma_multiply(0.6)),
        );
    }
    for layer in &overlays.outlines {
        outline(
            &painter,
            &layer.to_screen(camera, viewport),
            Stroke::new(1.0, c.accent),
        );
    }

    if let Some([from, to]) = overlays.line {
        let (from, to) = (
            camera.world_to_screen(viewport, from),
            camera.world_to_screen(viewport, to),
        );
        painter.line_segment([from, to], Stroke::new(1.5, c.accent));
        for end in [from, to] {
            painter.circle(end, theme.size.handle / 2.0 + 1.0, c.handle_fill, accent);
        }
    }

    if let Some(selection) = overlays.selection {
        let on_screen = selection.to_screen(camera, viewport);
        outline(&painter, &on_screen, Stroke::new(1.5, c.accent));
        handles(&painter, &on_screen, theme);
        if overlays.show_size {
            size_label(ui, &painter, &on_screen, selection.size);
        }
    }

    if let Some(gradient) = &overlays.gradient {
        paint_gradient(&painter, viewport, camera, gradient, theme);
    }

    for (points, stops) in &overlays.paths {
        let line: Vec<Pos2> = points
            .iter()
            .map(|point| camera.world_to_screen(viewport, *point))
            .collect();
        painter.add(Shape::dashed_line(
            &line,
            Stroke::new(1.5, c.accent),
            6.0,
            4.0,
        ));
        for stop in stops {
            let at = camera.world_to_screen(viewport, *stop);
            painter.circle(at, 3.5, c.surface, Stroke::new(1.5, c.accent));
        }
    }

    if let Some(marquee) = overlays.marquee {
        let rect = crisp(camera.rect_to_screen(viewport, marquee));
        painter.rect(rect, 0.0, c.marquee_fill, accent, StrokeKind::Inside);
    }

    for [from, to] in &overlays.guides {
        painter.line_segment(
            [
                crisp_point(camera.world_to_screen(viewport, *from)),
                crisp_point(camera.world_to_screen(viewport, *to)),
            ],
            Stroke::new(1.0, c.guide),
        );
    }

    if let Some(editing) = overlays.editing {
        outline(&painter, &editing.to_screen(camera, viewport), accent);
    }

    if let Some(pen) = &overlays.pen {
        paint_pen(&painter, viewport, camera, pen, theme);
    }

    if let Some(points) = &overlays.points {
        paint_points(&painter, viewport, camera, points, theme);
    }

    for measurement in &overlays.measurements {
        let from = crisp_point(camera.world_to_screen(viewport, measurement.from));
        let to = crisp_point(camera.world_to_screen(viewport, measurement.to));
        painter.add(Shape::dashed_line(
            &[from, to],
            Stroke::new(1.0, c.measure),
            3.0,
            2.0,
        ));
        // A short bar across each end.
        let along = (to - from).normalized();
        let across = Vec2::new(-along.y, along.x) * 3.0;
        if along != Vec2::ZERO {
            for end in [from, to] {
                painter.line_segment([end - across, end + across], Stroke::new(1.0, c.measure));
            }
        }
        pill(
            ui,
            &painter,
            from + (to - from) / 2.0,
            Align2::CENTER_CENTER,
            &measurement.label,
            c.measure,
        );
    }
}

/// Draws the handles of a gradient: the line or the ellipse it runs along,
/// and a dot at each point that can be dragged, filled with the colour of
/// its stop. Under everything goes a lighter line, so that it shows on any
/// colour.
fn paint_gradient(
    painter: &Painter,
    viewport: Rect,
    camera: &Camera,
    gradient: &GradientHandles,
    theme: &Theme,
) {
    let c = &theme.color;
    let screen = |p: Pos2| camera.world_to_screen(viewport, p);
    let under = Stroke::new(3.0, c.handle_fill.gamma_multiply(0.8));
    let over = Stroke::new(1.0, c.accent);
    let ellipse: Vec<Pos2> = gradient.ellipse.iter().map(|p| screen(*p)).collect();
    for stroke in [under, over] {
        for [from, to] in &gradient.lines {
            painter.line_segment([screen(*from), screen(*to)], stroke);
        }
        if ellipse.len() >= 3 {
            painter.add(Shape::closed_line(ellipse.clone(), stroke));
        }
    }
    for (_, at, color) in &gradient.points {
        let at = screen(*at);
        painter.circle_filled(at, theme.size.handle / 2.0 + 3.0, c.handle_fill);
        painter.circle_filled(at, theme.size.handle / 2.0 + 1.0, *color);
        painter.circle_stroke(
            at,
            theme.size.handle / 2.0 + 3.0,
            Stroke::new(1.0, c.accent),
        );
    }
}

/// Draws a path being drawn with the pen: its outline so far, its handles
/// and its anchors.
fn paint_pen(painter: &Painter, viewport: Rect, camera: &Camera, pen: &PenOverlay, theme: &Theme) {
    let c = &theme.color;
    let screen = |p: Pos2| camera.world_to_screen(viewport, p);
    let accent = Stroke::new(1.5, c.accent);
    if pen.path.len() >= 2 {
        painter.add(Shape::line(
            pen.path.iter().map(|p| screen(*p)).collect(),
            accent,
        ));
    }
    for [anchor, handle] in &pen.handles {
        let (a, h) = (screen(*anchor), screen(*handle));
        painter.line_segment([a, h], Stroke::new(1.0, c.accent));
        painter.circle(h, 3.0, c.handle_fill, Stroke::new(1.0, c.accent));
    }
    for (n, anchor) in pen.anchors.iter().enumerate() {
        let at = screen(*anchor);
        // The first anchor grows when a click there would close the path.
        let side = if n == 0 && pen.closing { 10.0 } else { 7.0 };
        let rect = Rect::from_center_size(at, Vec2::splat(side));
        painter.rect(
            rect,
            1.0,
            c.handle_fill,
            Stroke::new(1.0, c.accent),
            StrokeKind::Inside,
        );
    }
}

/// Draws the points of a path being edited: its outline, the handles of
/// the selected points, and the anchors, which are filled when selected.
/// Points and handles are the canvas's blue, like the selection's.
fn paint_points(
    painter: &Painter,
    viewport: Rect,
    camera: &Camera,
    points: &PointsOverlay,
    theme: &Theme,
) {
    let c = &theme.color;
    let screen = |p: Pos2| camera.world_to_screen(viewport, p);
    let stroke = Stroke::new(1.0, c.accent);
    for line in &points.outline {
        if line.len() >= 2 {
            painter.add(Shape::line(
                line.iter().map(|p| screen(*p)).collect(),
                stroke,
            ));
        }
    }
    for ([anchor, handle], hovered) in &points.handles {
        let (a, h) = (screen(*anchor), screen(*handle));
        painter.line_segment([a, h], stroke);
        let radius = if *hovered { 4.5 } else { 3.5 };
        painter.circle(h, radius, c.handle_fill, stroke);
    }
    if let Some(at) = points.add_at {
        painter.circle(screen(at), 4.0, c.accent, Stroke::new(1.0, c.handle_fill));
    }
    for (anchor, state) in &points.anchors {
        let at = screen(*anchor);
        let (side, fill) = match state {
            PointState::Normal => (7.0, c.handle_fill),
            PointState::Hovered => (9.0, c.handle_fill),
            PointState::Selected => (7.0, c.accent),
        };
        let rect = Rect::from_center_size(at, Vec2::splat(side));
        painter.rect(rect, 1.0, fill, stroke, StrokeKind::Inside);
    }
}

/// Outlines a box. Upright boxes are put on whole pixels so the line is
/// crisp.
fn outline(painter: &Painter, screen_box: &OrientedBox, stroke: Stroke) {
    if screen_box.rotation == 0.0 {
        painter.rect_stroke(crisp(screen_box.bounds()), 0.0, stroke, StrokeKind::Middle);
    } else {
        painter.add(Shape::closed_line(screen_box.corners().to_vec(), stroke));
    }
}

/// Draws the resize handles of the selection box.
fn handles(painter: &Painter, screen_box: &OrientedBox, theme: &Theme) {
    let c = &theme.color;
    let side = theme.size.handle;
    let stroke = Stroke::new(1.0, c.accent);
    // Too small to grab by anything but its corners, or by nothing at all.
    let smallest = screen_box.size.x.min(screen_box.size.y);
    if smallest < side {
        return;
    }
    let upright = screen_box.rotation == 0.0;
    let crisp_box = if upright {
        OrientedBox::from_rect(crisp(screen_box.bounds()))
    } else {
        *screen_box
    };
    for anchor in Anchor::ALL {
        // Edge handles only where the edge is long enough to tell them
        // apart from the corners.
        if !anchor.is_corner() {
            let unit = anchor.unit();
            let length = if unit.x == 0.0 {
                screen_box.size.x
            } else {
                screen_box.size.y
            };
            if length < side * 6.0 {
                continue;
            }
        }
        let center = crisp_box.point(anchor.unit());
        if upright {
            let rect = Rect::from_center_size(center, Vec2::splat(side));
            painter.rect(rect, 1.0, c.handle_fill, stroke, StrokeKind::Inside);
        } else {
            let square = OrientedBox {
                center,
                size: Vec2::splat(side),
                rotation: screen_box.rotation,
            };
            painter.add(Shape::convex_polygon(
                square.corners().to_vec(),
                c.handle_fill,
                stroke,
            ));
        }
    }
}

/// The selection's size in a pill under its box.
fn size_label(ui: &Ui, painter: &Painter, screen_box: &OrientedBox, world_size: Vec2) {
    let theme = Theme::of(ui);
    let text = format!(
        "{} × {}",
        format_value(f64::from(world_size.x), 2),
        format_value(f64::from(world_size.y), 2)
    );
    let bounds = screen_box.bounds();
    pill(
        ui,
        painter,
        pos2(bounds.center().x, bounds.bottom() + theme.space.md),
        Align2::CENTER_TOP,
        &text,
        theme.color.accent,
    );
}

/// A small filled label with light text, placed so that `anchor` of it is at
/// `at`.
fn pill(ui: &Ui, painter: &Painter, at: Pos2, anchor: Align2, text: &str, fill: Color32) {
    let theme = Theme::of(ui);
    let galley = paint::line(ui, text, theme.small_medium(), theme.color.text_on_accent);
    let size = galley.size() + Vec2::new(theme.space.sm * 2.0, theme.space.xxs * 2.0);
    let rect = anchor.anchor_size(paint::snap(at), size);
    painter.rect_filled(rect, theme.radius.xs, fill);
    paint::galley_in(painter, rect, Align2::CENTER_CENTER, galley);
}

/// Moves a rectangle's edges to pixel centres, where a one-point line drawn
/// along them is crisp.
fn crisp(rect: Rect) -> Rect {
    Rect::from_min_max(crisp_point(rect.min), crisp_point(rect.max))
}

fn crisp_point(point: Pos2) -> Pos2 {
    pos2(point.x.floor() + 0.5, point.y.floor() + 0.5)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crisp_points_sit_on_pixel_centres() {
        assert_eq!(crisp_point(pos2(10.2, 20.9)), pos2(10.5, 20.5));
        assert_eq!(crisp_point(pos2(-0.3, 7.0)), pos2(-0.5, 7.5));
        let rect = crisp(Rect::from_min_max(pos2(1.4, 2.6), pos2(9.9, 12.1)));
        assert_eq!(rect, Rect::from_min_max(pos2(1.5, 2.5), pos2(9.5, 12.5)));
    }

    #[test]
    fn empty_overlays_know_they_are_empty() {
        assert!(Overlays::default().is_empty());
        let overlays = Overlays {
            marquee: Some(Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0))),
            ..Overlays::default()
        };
        assert!(!overlays.is_empty());
    }
}
