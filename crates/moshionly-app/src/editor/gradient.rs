//! Editing gradients: the stops, the direction, and the handles on the
//! canvas.
//!
//! A gradient's geometry is kept in the unit square of its layer's box, but
//! what a person judges is the box as drawn, so lengths and angles are
//! worked out with the box's [`Size`]: a gradient at 45° looks like 45° in a
//! box of any shape. Layers that share a gradient share its unit-square
//! geometry, so the angle is right for the one box it was worked out on (the
//! first selected layer's) and only about right for a box of another shape.
//! Everything here is plain numbers, so it can be tested without a window.
//!
//! Angles are in degrees, clockwise from pointing right, as in a document.

use egui::{Color32, Pos2, vec2};
use moshionly_core::model::{Gradient, GradientStop, LinearGradient, Paint, RadialGradient};
use moshionly_core::{Color, EditError, Node, NodeId, NodeType, schema};

use super::{
    Editor,
    inspect::{Shared, set_all, shared, tidy},
    selection,
    transform::normal_angle,
};
use crate::viewport::{GradientHandle, GradientHandles, OrientedBox};

/// The width and height of a layer's box, in pixels.
pub type Size = (f64, f64);

/// The kinds of paint a fill can be.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PaintKind {
    /// One colour.
    Solid,
    /// Colours along a line.
    Linear,
    /// Colours outward from a centre.
    Radial,
}

/// The smallest a box side or a radius is taken to be, so that nothing
/// divides by zero or collapses where it can no longer be grabbed.
const LEAST: f64 = 1e-3;

/// A step across the unit square as the pixels it covers in the box.
fn pixels(step: [f64; 2], (width, height): Size) -> (f64, f64) {
    (step[0] * width, step[1] * height)
}

/// A step of pixels in the box as a step across the unit square.
fn unit((x, y): (f64, f64), (width, height): Size) -> [f64; 2] {
    [x / width.max(LEAST), y / height.max(LEAST)]
}

fn minus(a: [f64; 2], b: [f64; 2]) -> [f64; 2] {
    [a[0] - b[0], a[1] - b[1]]
}

fn middle(a: [f64; 2], b: [f64; 2]) -> [f64; 2] {
    [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0]
}

/// A point of the unit square kept to four decimals: the noise of the
/// arithmetic is not written into the file.
fn neat(point: [f64; 2]) -> [f64; 2] {
    point.map(|part| {
        let rounded = (part * 1e4).round() / 1e4;
        if rounded == 0.0 { 0.0 } else { rounded }
    })
}

/// The stops of a gradient.
fn stops_mut(gradient: &mut Gradient) -> &mut Vec<GradientStop> {
    match gradient {
        Gradient::LinearGradient(g) => &mut g.stops,
        Gradient::RadialGradient(g) => &mut g.stops,
    }
}

/// How far stop `at` may move, from 0 to 1: between the stops either side
/// of it, so the stops keep their order while one is dragged.
pub fn stop_room(stops: &[GradientStop], at: usize) -> (f64, f64) {
    let low = at
        .checked_sub(1)
        .and_then(|before| stops.get(before))
        .map_or(0.0, |stop| stop.offset)
        .clamp(0.0, 1.0);
    let high = stops
        .get(at + 1)
        .map_or(1.0, |stop| stop.offset)
        .clamp(low, 1.0);
    (low, high)
}

/// A stop's offset in tenths of a percent, as its field shows it.
pub fn tenths(offset: f64) -> i64 {
    (offset * 1000.0).round() as i64
}

/// `gradient` with the colour of stop `at` changed.
pub fn with_stop_color(gradient: &Gradient, at: usize, color: Color) -> Gradient {
    let mut changed = gradient.clone();
    if let Some(stop) = stops_mut(&mut changed).get_mut(at) {
        stop.color = color;
    }
    changed
}

/// `gradient` with stop `at` moved to `offset`, kept between its
/// neighbours.
pub fn with_stop_offset(gradient: &Gradient, at: usize, offset: f64) -> Gradient {
    let mut changed = gradient.clone();
    let stops = stops_mut(&mut changed);
    let (low, high) = stop_room(stops, at);
    if let Some(stop) = stops.get_mut(at) {
        // A tenth of a percent, as the field shows it, and then between the
        // neighbours, so that rounding never puts a stop past one.
        stop.offset = (tenths(offset) as f64 / 1000.0).clamp(low, high);
    }
    changed
}

/// The colour a gradient has at `offset`: blended between the stops either
/// side of it, and the end stops' colours beyond them.
pub fn color_at(stops: &[GradientStop], offset: f64) -> Color {
    let after = stops.partition_point(|stop| stop.offset <= offset);
    match (
        after.checked_sub(1).and_then(|n| stops.get(n)),
        stops.get(after),
    ) {
        (Some(before), Some(next)) => {
            let span = next.offset - before.offset;
            let t = if span > 0.0 {
                (offset - before.offset) / span
            } else {
                0.0
            };
            before.color.lerp(next.color, t)
        }
        (Some(only), None) | (None, Some(only)) => only.color,
        (None, None) => Color::BLACK,
    }
}

/// Where a new stop goes when nobody says: the middle of the widest gap
/// between stops, the two ends of the bar counting as stops.
pub fn widest_gap(stops: &[GradientStop]) -> f64 {
    let edges: Vec<f64> = std::iter::once(0.0)
        .chain(stops.iter().map(|stop| stop.offset.clamp(0.0, 1.0)))
        .chain(std::iter::once(1.0))
        .collect();
    edges
        .windows(2)
        .max_by(|a, b| (a[1] - a[0]).total_cmp(&(b[1] - b[0])))
        .map_or(0.5, |gap| (gap[0] + gap[1]) / 2.0)
}

/// `gradient` with a new stop at `offset`, in the colour the gradient has
/// there, and the new stop's place in the list.
pub fn with_stop_added(gradient: &Gradient, offset: f64) -> (Gradient, usize) {
    let offset = tenths(offset.clamp(0.0, 1.0)) as f64 / 1000.0;
    let mut changed = gradient.clone();
    let stops = stops_mut(&mut changed);
    let color = color_at(stops, offset);
    // After any stop at the same place, so that it lands beside it.
    let at = stops.partition_point(|stop| stop.offset <= offset);
    stops.insert(at, GradientStop::new(offset, color));
    (changed, at)
}

/// `gradient` without stop `at`. A gradient keeps at least two stops: with
/// two it is returned as it is.
pub fn without_stop(gradient: &Gradient, at: usize) -> Gradient {
    let mut changed = gradient.clone();
    let stops = stops_mut(&mut changed);
    if stops.len() > 2 && at < stops.len() {
        stops.remove(at);
    }
    changed
}

/// `gradient` with its colours the other way round: the first stop's colour
/// where the last was, and the other stops mirrored.
pub fn flipped(gradient: &Gradient) -> Gradient {
    let mut changed = gradient.clone();
    let stops = stops_mut(&mut changed);
    stops.reverse();
    for stop in stops {
        stop.offset = ((1.0 - stop.offset) * 1e6).round() / 1e6;
    }
    changed
}

/// How far a line at `degrees` must run to go from corner to corner across
/// a box, so that the corners it points at get the first and last colour.
fn reach(degrees: f64, (width, height): Size) -> f64 {
    let (sin, cos) = degrees.to_radians().sin_cos();
    (width * cos).abs() + (height * sin).abs()
}

/// Which way `gradient` runs: the direction of a linear gradient's line, as
/// drawn on the box, or the turn of a radial gradient's ellipse.
pub fn angle(gradient: &Gradient, size: Size) -> f64 {
    match gradient {
        Gradient::LinearGradient(g) => {
            let (x, y) = pixels(minus(g.end, g.start), size);
            y.atan2(x).to_degrees()
        }
        Gradient::RadialGradient(g) => g.rotation,
    }
}

/// `gradient` turned to run at `degrees`. A line turns about its middle and
/// keeps the share of the box it covers: a line from edge to edge still goes
/// from edge to edge. An ellipse turns about its centre.
pub fn with_angle(gradient: &Gradient, size: Size, degrees: f64) -> Gradient {
    match gradient {
        Gradient::LinearGradient(g) => {
            let (x, y) = pixels(minus(g.end, g.start), size);
            let was = reach(angle(gradient, size), size);
            let share = if x.hypot(y) > 0.0 && was > 0.0 {
                x.hypot(y) / was
            } else {
                1.0
            };
            let half = share * reach(degrees, size) / 2.0;
            let (sin, cos) = degrees.to_radians().sin_cos();
            let along = unit((half * cos, half * sin), size);
            let at = middle(g.start, g.end);
            Gradient::LinearGradient(LinearGradient {
                start: neat(minus(at, along)),
                end: neat([at[0] + along[0], at[1] + along[1]]),
                stops: g.stops.clone(),
            })
        }
        Gradient::RadialGradient(g) => Gradient::RadialGradient(RadialGradient {
            rotation: tidy(normal_angle(degrees)),
            ..g.clone()
        }),
    }
}

/// `gradient` turned a quarter turn clockwise.
pub fn turned(gradient: &Gradient, size: Size) -> Gradient {
    with_angle(gradient, size, angle(gradient, size) + 90.0)
}

/// `paint` as a paint of `kind`. A gradient keeps its colours and, as far as
/// the other kind can say it, its direction: a line becomes a circle round
/// its middle that reaches the line's ends, turned the way the line ran,
/// and the circle becomes the line through its centre along its turn that
/// reaches its rim. A solid colour starts a gradient that fades it out, from
/// the top down or from the middle out.
pub fn converted(paint: &Paint, kind: PaintKind, size: Size) -> Paint {
    let gradient = match paint {
        Paint::Gradient(gradient) => Some(gradient),
        Paint::Solid(_) => None,
    };
    let stops = match paint {
        Paint::Solid(color) => vec![
            GradientStop::new(0.0, *color),
            GradientStop::new(1.0, color.with_alpha(0)),
        ],
        Paint::Gradient(gradient) => gradient.stops().to_vec(),
    };
    let centred = |stops| {
        Gradient::RadialGradient(RadialGradient {
            center: [0.5, 0.5],
            radius: [0.5, 0.5],
            rotation: 0.0,
            stops,
        })
    };
    Paint::Gradient(match (kind, gradient) {
        (PaintKind::Solid, _) => {
            return Paint::Solid(stops.first().map_or(Color::BLACK, |stop| stop.color));
        }
        (PaintKind::Linear, Some(Gradient::RadialGradient(g))) => {
            let (sin, cos) = g.rotation.to_radians().sin_cos();
            let reach = g.radius[0] * size.0;
            let along = unit((reach * cos, reach * sin), size);
            Gradient::LinearGradient(LinearGradient {
                start: neat(minus(g.center, along)),
                end: neat([g.center[0] + along[0], g.center[1] + along[1]]),
                stops,
            })
        }
        (PaintKind::Radial, Some(Gradient::LinearGradient(g))) => {
            let (x, y) = pixels(minus(g.end, g.start), size);
            let radius = x.hypot(y) / 2.0;
            if radius < LEAST {
                return Paint::Gradient(centred(stops));
            }
            Gradient::RadialGradient(RadialGradient {
                center: neat(middle(g.start, g.end)),
                radius: neat(unit((radius, radius), size)),
                rotation: tidy(y.atan2(x).to_degrees()),
                stops,
            })
        }
        // The kind it already is, or a solid colour.
        (PaintKind::Linear, Some(same @ Gradient::LinearGradient(_)))
        | (PaintKind::Radial, Some(same @ Gradient::RadialGradient(_))) => same.clone(),
        (PaintKind::Linear, None) => Gradient::LinearGradient(LinearGradient {
            start: [0.5, 0.0],
            end: [0.5, 1.0],
            stops,
        }),
        (PaintKind::Radial, None) => centred(stops),
    })
}

/// Where each handle of `gradient` is, as a point of the unit square: the
/// two ends of a line, or the centre of an ellipse and the ends of its
/// two radii.
pub fn handle_points(gradient: &Gradient, size: Size) -> Vec<(GradientHandle, [f64; 2])> {
    match gradient {
        Gradient::LinearGradient(g) => vec![
            (GradientHandle::Start, g.start),
            (GradientHandle::End, g.end),
        ],
        Gradient::RadialGradient(g) => {
            let (sin, cos) = g.rotation.to_radians().sin_cos();
            let across = g.radius[0] * size.0;
            let down = g.radius[1] * size.1;
            let [ax, ay] = unit((across * cos, across * sin), size);
            let [dx, dy] = unit((-down * sin, down * cos), size);
            let at = g.center;
            vec![
                (GradientHandle::Center, at),
                (GradientHandle::RadiusX, [at[0] + ax, at[1] + ay]),
                (GradientHandle::RadiusY, [at[0] + dx, at[1] + dy]),
            ]
        }
    }
}

/// A step of pixels turned to the nearest multiple of 45°, with its length.
fn snapped((x, y): (f64, f64)) -> (f64, f64) {
    let turn = (y.atan2(x).to_degrees() / 45.0).round() * 45.0;
    let (sin, cos) = turn.to_radians().sin_cos();
    let length = x.hypot(y);
    (length * cos, length * sin)
}

/// `gradient` with `handle` dragged to `to`, a point of the box in pixels
/// from its top-left corner. With `snap`, a line, or the turn of an
/// ellipse, goes to the nearest multiple of 45°. A handle the gradient
/// does not have changes nothing.
pub fn dragged(
    gradient: &Gradient,
    handle: GradientHandle,
    to: (f64, f64),
    size: Size,
    snap: bool,
) -> Gradient {
    let point = neat(unit(to, size));
    match (gradient, handle) {
        (Gradient::LinearGradient(g), GradientHandle::Start | GradientHandle::End) => {
            let starts = handle == GradientHandle::Start;
            let fixed = if starts { g.end } else { g.start };
            let moved = if snap {
                let step = snapped(pixels(minus(point, fixed), size));
                let step = unit(step, size);
                neat([fixed[0] + step[0], fixed[1] + step[1]])
            } else {
                point
            };
            let (start, end) = if starts {
                (moved, fixed)
            } else {
                (fixed, moved)
            };
            Gradient::LinearGradient(LinearGradient {
                start,
                end,
                stops: g.stops.clone(),
            })
        }
        (Gradient::RadialGradient(g), GradientHandle::Center) => {
            Gradient::RadialGradient(RadialGradient {
                center: point,
                ..g.clone()
            })
        }
        (Gradient::RadialGradient(g), GradientHandle::RadiusX) => {
            let centre = pixels(g.center, size);
            let step = (to.0 - centre.0, to.1 - centre.1);
            let step = if snap { snapped(step) } else { step };
            let radius = neat([step.0.hypot(step.1) / size.0.max(LEAST), 0.0])[0];
            Gradient::RadialGradient(RadialGradient {
                radius: [radius.max(LEAST), g.radius[1]],
                rotation: tidy(normal_angle(step.1.atan2(step.0).to_degrees())),
                ..g.clone()
            })
        }
        (Gradient::RadialGradient(g), GradientHandle::RadiusY) => {
            let centre = pixels(g.center, size);
            let (sin, cos) = g.rotation.to_radians().sin_cos();
            // How far the pointer is along the ellipse's own down.
            let down = (to.0 - centre.0) * -sin + (to.1 - centre.1) * cos;
            let radius = neat([0.0, down.abs() / size.1.max(LEAST)])[1];
            Gradient::RadialGradient(RadialGradient {
                radius: [g.radius[0], radius.max(LEAST)],
                ..g.clone()
            })
        }
        _ => gradient.clone(),
    }
}

/// Points round the ellipse of a radial gradient, as points of the unit
/// square, `count` of them.
pub fn ellipse_points(gradient: &RadialGradient, size: Size, count: usize) -> Vec<[f64; 2]> {
    let (sin, cos) = gradient.rotation.to_radians().sin_cos();
    let (across, down) = (gradient.radius[0] * size.0, gradient.radius[1] * size.1);
    (0..count)
        .map(|n| {
            let (s, c) = (std::f64::consts::TAU * n as f64 / count as f64).sin_cos();
            let (x, y) = (across * c, down * s);
            let [dx, dy] = unit((x * cos - y * sin, x * sin + y * cos), size);
            [gradient.center[0] + dx, gradient.center[1] + dy]
        })
        .collect()
}

/// Whether the node has a fill that a gradient can be: any layer that has
/// one, but not a scene, whose background is not edited here.
fn has_fill(node: &Node) -> bool {
    node.node_type() != NodeType::Artboard
        && schema::field_names(node.node_type())
            .iter()
            .any(|name| name == "fill")
}

/// A drag of one of a gradient's handles on the canvas, as it began.
#[derive(Clone, Debug)]
pub struct GradientDrag {
    /// The layers that have the gradient.
    ids: Vec<NodeId>,
    /// The handle being dragged.
    handle: GradientHandle,
    /// The gradient before the drag.
    gradient: Gradient,
    /// The box the gradient is in, on the canvas, before the drag.
    frame: OrientedBox,
}

/// The first stop's colour as the canvas paints it, and the last's.
fn shown(color: Color) -> Color32 {
    Color32::from_rgba_unmultiplied(color.r, color.g, color.b, color.a)
}

impl Editor {
    /// The gradient that all the selected layers that have a fill have, and
    /// which layers those are, when they share one and none is locked.
    fn shared_gradient(&self) -> Option<(Vec<NodeId>, Gradient)> {
        // Inside a copy of a component, the canvas does not draw handles:
        // the gradient there is the main's, which is changed in the main.
        if self.selection.inside().is_some() {
            return None;
        }
        let document = &self.document;
        let ids: Vec<NodeId> = self
            .selection
            .ids()
            .iter()
            .filter(|id| document.get(id).is_some_and(has_fill))
            .cloned()
            .collect();
        if ids.iter().any(|id| selection::is_held(document, id)) {
            return None;
        }
        let fills = shared(
            ids.iter()
                .map(|id| document.get(id).and_then(|node| node.data.fill().cloned())),
        );
        let Some(Shared::Same(Some(Paint::Gradient(gradient)))) = fills else {
            return None;
        };
        Some((ids, gradient))
    }

    /// The layer whose box the gradient's handles are drawn on: the first
    /// of `ids` that is drawn, and its box on the canvas.
    fn gradient_frame(&mut self, ids: &[NodeId]) -> Option<OrientedBox> {
        let id = ids
            .iter()
            .find(|id| !selection::is_hidden(&self.document, id))?;
        self.box_of(id)
    }

    /// The handles of the gradient the selected layers share, to draw on the
    /// canvas and to drag, or `None` when they do not share one, the canvas
    /// shows the playhead's moment rather than the design at rest, or the
    /// layers are inside a copy of a component.
    pub fn gradient_handles(&mut self) -> Option<GradientHandles> {
        if self.is_animating() {
            return None;
        }
        let (ids, gradient) = self.shared_gradient()?;
        let frame = self.gradient_frame(&ids)?;
        let size = (f64::from(frame.size.x), f64::from(frame.size.y));
        let world = |point: [f64; 2]| {
            frame.point(vec2(
                2.0 * point[0] as f32 - 1.0,
                2.0 * point[1] as f32 - 1.0,
            ))
        };
        let stops = gradient.stops();
        let (first, last) = (stops.first()?.color, stops.last()?.color);
        let points = handle_points(&gradient, size);
        let colored: Vec<(GradientHandle, Pos2, Color32)> = points
            .iter()
            .map(|(handle, at)| {
                let color = match handle {
                    GradientHandle::Start | GradientHandle::Center => first,
                    _ => last,
                };
                (*handle, world(*at), shown(color))
            })
            .collect();
        let (lines, ellipse) = match &gradient {
            Gradient::LinearGradient(_) => (vec![[colored[0].1, colored[1].1]], Vec::new()),
            Gradient::RadialGradient(radial) => (
                vec![[colored[0].1, colored[1].1], [colored[0].1, colored[2].1]],
                ellipse_points(radial, size, 64)
                    .into_iter()
                    .map(world)
                    .collect(),
            ),
        };
        Some(GradientHandles {
            points: colored,
            lines,
            ellipse,
        })
    }

    /// Starts dragging `handle` of the selected layers' gradient. Opens the
    /// gesture, so the drag is one undo step.
    pub fn begin_gradient_drag(&mut self, handle: GradientHandle) -> Option<GradientDrag> {
        let (ids, gradient) = self.shared_gradient()?;
        let frame = self.gradient_frame(&ids)?;
        self.begin_gesture("Change fill");
        Some(GradientDrag {
            ids,
            handle,
            gradient,
            frame,
        })
    }

    /// Applies one step of a drag with the pointer at `world`. With `snap`
    /// (Shift) a line, or the turn of an ellipse, goes to the nearest
    /// multiple of 45°. Each step is worked out from where the drag began,
    /// so a drag never drifts.
    pub fn drag_gradient(
        &mut self,
        drag: &GradientDrag,
        world: Pos2,
        snap: bool,
    ) -> Result<(), EditError> {
        let size = drag.frame.size;
        let local = drag.frame.to_local(world);
        let to = (
            f64::from(local.x + size.x / 2.0),
            f64::from(local.y + size.y / 2.0),
        );
        let gradient = dragged(
            &drag.gradient,
            drag.handle,
            to,
            (f64::from(size.x), f64::from(size.y)),
            snap,
        );
        let value = serde_json::to_value(Paint::Gradient(gradient)).unwrap_or_default();
        self.apply("Change fill", &set_all(&drag.ids, "fill", value))
            .map(|_| ())
    }

    /// Ends a drag: whatever it changed is one undo step.
    pub fn end_gradient_drag(&mut self) {
        self.commit_gesture();
    }
}

#[cfg(test)]
mod tests {
    use egui::pos2;
    use moshionly_agent::{Session, SessionHandle};
    use moshionly_core::io;
    use moshionly_render::{AssetLoader, FontLibrary, Renderer};

    use super::*;

    const BLACK: Color = Color::BLACK;
    const WHITE: Color = Color::WHITE;
    const WIDE: Size = (200.0, 100.0);

    fn two_stops() -> Vec<GradientStop> {
        vec![GradientStop::new(0.0, BLACK), GradientStop::new(1.0, WHITE)]
    }

    fn linear(start: [f64; 2], end: [f64; 2]) -> Gradient {
        Gradient::LinearGradient(LinearGradient {
            start,
            end,
            stops: two_stops(),
        })
    }

    fn radial(center: [f64; 2], radius: [f64; 2], rotation: f64) -> Gradient {
        Gradient::RadialGradient(RadialGradient {
            center,
            radius,
            rotation,
            stops: two_stops(),
        })
    }

    /// Equal to a hundredth of a degree or pixel: positions are kept to
    /// four decimals of the box, which on a box this size is about that.
    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 0.05
    }

    fn line(gradient: &Gradient) -> ([f64; 2], [f64; 2]) {
        match gradient {
            Gradient::LinearGradient(g) => (g.start, g.end),
            Gradient::RadialGradient(_) => panic!("a line"),
        }
    }

    #[test]
    fn a_new_stop_takes_the_colour_the_gradient_has_there() {
        let (gradient, at) = with_stop_added(&linear([0.5, 0.0], [0.5, 1.0]), 0.5);
        assert_eq!(at, 1);
        let stops = gradient.stops();
        assert_eq!(stops.len(), 3);
        assert_eq!(stops[1].offset, 0.5);
        assert!((i16::from(stops[1].color.r) - 128).abs() <= 1);
        // Beside a stop it joins the list after it; offsets keep their order.
        let (again, at) = with_stop_added(&gradient, 0.5);
        assert_eq!(at, 2);
        assert!(again.stops().windows(2).all(|w| w[0].offset <= w[1].offset));
        // Past the ends it takes their colours, at the end of the bar.
        let (end, at) = with_stop_added(&gradient, 7.0);
        assert_eq!((at, end.stops()[at].offset), (3, 1.0));
        assert_eq!(color_at(&two_stops(), -1.0), BLACK);
    }

    #[test]
    fn a_stop_added_without_a_place_goes_in_the_widest_gap() {
        assert_eq!(widest_gap(&two_stops()), 0.5);
        let at = |offset| GradientStop::new(offset, BLACK);
        assert_eq!(widest_gap(&[at(0.0), at(0.5), at(1.0)]), 0.75);
        assert_eq!(widest_gap(&[at(0.2), at(0.4)]), 0.7);
        assert_eq!(widest_gap(&[]), 0.5);
    }

    #[test]
    fn a_gradient_keeps_two_stops() {
        let (three, _) = with_stop_added(&linear([0.5, 0.0], [0.5, 1.0]), 0.5);
        let two = without_stop(&three, 1);
        assert_eq!(two.stops(), two_stops().as_slice());
        assert_eq!(without_stop(&two, 0), two);
        assert_eq!(without_stop(&three, 9), three);
    }

    #[test]
    fn flipping_swaps_the_colours_end_for_end() {
        let (three, _) = with_stop_added(&linear([0.5, 0.0], [0.5, 1.0]), 0.25);
        let flipped = flipped(&three);
        let stops = flipped.stops();
        assert_eq!(stops[0].color, WHITE);
        assert_eq!(stops[2].color, BLACK);
        assert_eq!(stops[1].offset, 0.75);
        // The line itself stays where it was.
        assert_eq!(line(&flipped), ([0.5, 0.0], [0.5, 1.0]));
    }

    #[test]
    fn a_line_has_the_angle_it_is_drawn_at() {
        let down = linear([0.5, 0.0], [0.5, 1.0]);
        assert!(close(angle(&down, WIDE), 90.0));
        assert!(close(angle(&linear([0.0, 0.5], [1.0, 0.5]), WIDE), 0.0));
        // Corner to corner of a wide box is not 45°.
        let slant = angle(&linear([0.0, 0.0], [1.0, 1.0]), WIDE);
        assert!(close(slant, (100.0f64 / 200.0).atan().to_degrees()));
        assert!(close(angle(&radial([0.5; 2], [0.5; 2], 30.0), WIDE), 30.0));
    }

    #[test]
    fn turning_runs_the_line_across_the_box_again() {
        let down = linear([0.5, 0.0], [0.5, 1.0]);
        // A quarter turn clockwise points the line left, edge to edge.
        let left = turned(&down, WIDE);
        assert_eq!(line(&left), ([1.0, 0.5], [0.0, 0.5]));
        let up = turned(&left, WIDE);
        assert_eq!(line(&up), ([0.5, 1.0], [0.5, 0.0]));
        assert_eq!(line(&turned(&turned(&up, WIDE), WIDE)), line(&down));
        // A short line stays as short, in the same share of the box.
        let short = linear([0.5, 0.25], [0.5, 0.75]);
        assert_eq!(line(&turned(&short, WIDE)), ([0.75, 0.5], [0.25, 0.5]));
        // An ellipse turns about its centre.
        let ellipse = turned(&radial([0.3, 0.6], [0.2, 0.4], 0.0), WIDE);
        assert_eq!(ellipse, radial([0.3, 0.6], [0.2, 0.4], 90.0));
    }

    #[test]
    fn an_angle_typed_runs_corner_to_corner() {
        let square = (100.0, 100.0);
        let slant = with_angle(&linear([0.5, 0.0], [0.5, 1.0]), square, 45.0);
        assert_eq!(line(&slant), ([0.0, 0.0], [1.0, 1.0]));
        assert!(close(angle(&slant, square), 45.0));
        // In a wide box the line still reads as the angle asked for, and the
        // corners pointed at get the first and last colour.
        let wide = with_angle(&linear([0.5, 0.0], [0.5, 1.0]), WIDE, 45.0);
        assert!(close(angle(&wide, WIDE), 45.0));
        let (start, end) = line(&wide);
        assert!(close(
            (end[0] - start[0]) * WIDE.0,
            (end[1] - start[1]) * WIDE.1
        ));
        assert!(close(
            ((end[0] - start[0]) * WIDE.0).hypot((end[1] - start[1]) * WIDE.1),
            reach(45.0, WIDE)
        ));
        // Where it sits is kept: it turns about its middle.
        assert!(close(start[0] + end[0], 1.0) && close(start[1] + end[1], 1.0));
    }

    #[test]
    fn changing_kind_keeps_the_direction_and_the_colours() {
        let slanted = Paint::Gradient(linear([0.2, 0.3], [0.8, 0.9]));
        let size = (300.0, 150.0);
        let Paint::Gradient(round) = converted(&slanted, PaintKind::Radial, size) else {
            panic!("a gradient");
        };
        let Gradient::RadialGradient(circle) = &round else {
            panic!("a radial gradient");
        };
        // Round the middle of the line, reaching its ends, turned as it ran.
        assert_eq!(circle.center, [0.5, 0.6]);
        assert!(close(circle.radius[0] * size.0, circle.radius[1] * size.1));
        assert!(close(
            circle.rotation,
            angle(&linear([0.2, 0.3], [0.8, 0.9]), size)
        ));
        assert_eq!(round.stops(), two_stops().as_slice());
        // And back again: the line it was.
        let Paint::Gradient(back) = converted(&Paint::Gradient(round), PaintKind::Linear, size)
        else {
            panic!("a gradient");
        };
        let (start, end) = line(&back);
        assert!(close(start[0], 0.2) && close(start[1], 0.3));
        assert!(close(end[0], 0.8) && close(end[1], 0.9));
        // The kind it is already stays as it is, whatever its geometry.
        let own = Paint::Gradient(linear([0.1, 0.1], [0.9, 0.2]));
        assert_eq!(converted(&own, PaintKind::Linear, size), own);
        // A colour starts from the usual place; a line with no length too.
        let red = Paint::Solid(Color::rgb(255, 0, 0));
        let Paint::Gradient(fresh) = converted(&red, PaintKind::Radial, size) else {
            panic!("a gradient");
        };
        let Gradient::RadialGradient(fresh) = fresh else {
            panic!("a radial gradient");
        };
        assert_eq!(
            (fresh.center, fresh.radius, fresh.rotation),
            ([0.5; 2], [0.5; 2], 0.0)
        );
        assert_eq!(fresh.stops[1].color, Color::rgba(255, 0, 0, 0));
        let flat = Paint::Gradient(linear([0.4, 0.4], [0.4, 0.4]));
        let Paint::Gradient(from_flat) = converted(&flat, PaintKind::Radial, size) else {
            panic!("a gradient");
        };
        assert_eq!(from_flat.stops(), two_stops().as_slice());
        assert!(matches!(from_flat, Gradient::RadialGradient(_)));
    }

    #[test]
    fn the_handles_are_where_the_gradient_starts_and_ends() {
        let down = linear([0.5, 0.0], [0.5, 1.0]);
        assert_eq!(
            handle_points(&down, WIDE),
            [
                (GradientHandle::Start, [0.5, 0.0]),
                (GradientHandle::End, [0.5, 1.0])
            ]
        );
        // The ellipse's first radius runs along its turn, the second across.
        let ellipse = radial([0.5, 0.5], [0.25, 0.4], 90.0);
        let points = handle_points(&ellipse, WIDE);
        assert_eq!(points[0], (GradientHandle::Center, [0.5, 0.5]));
        let (_, [x, y]) = points[1];
        assert!(close(x, 0.5) && close(y, 0.5 + 0.25 * 200.0 / 100.0));
        let (_, [x, y]) = points[2];
        assert!(close(x, 0.5 - 0.4 * 100.0 / 200.0) && close(y, 0.5));
    }

    #[test]
    fn dragging_an_end_moves_only_that_end() {
        let down = linear([0.5, 0.0], [0.5, 1.0]);
        let moved = dragged(&down, GradientHandle::End, (150.0, 50.0), WIDE, false);
        assert_eq!(line(&moved), ([0.5, 0.0], [0.75, 0.5]));
        let moved = dragged(&down, GradientHandle::Start, (20.0, 10.0), WIDE, false);
        assert_eq!(line(&moved), ([0.1, 0.1], [0.5, 1.0]));
        // Not a handle it has: nothing changes.
        assert_eq!(
            dragged(&down, GradientHandle::Center, (1.0, 1.0), WIDE, false),
            down
        );
    }

    #[test]
    fn shift_snaps_a_line_to_45_degrees_keeping_its_length() {
        let down = linear([0.5, 0.5], [0.5, 1.0]);
        // Pulled to about 40° below the line's start, at 80 pixels.
        let (sin, cos) = 40.0f64.to_radians().sin_cos();
        let to = (100.0 + 80.0 * cos, 50.0 + 80.0 * sin);
        let free = dragged(&down, GradientHandle::End, to, WIDE, false);
        assert!(close(angle(&free, WIDE), 40.0));
        let snapped = dragged(&down, GradientHandle::End, to, WIDE, true);
        assert!(close(angle(&snapped, WIDE), 45.0));
        let (start, end) = line(&snapped);
        let length = ((end[0] - start[0]) * WIDE.0).hypot((end[1] - start[1]) * WIDE.1);
        assert!(close(length, 80.0));
        // The end that stays put stays, whichever end is held.
        assert_eq!(start, [0.5, 0.5]);
        let from_start = dragged(
            &linear([0.5, 0.5], [0.0, 0.0]),
            GradientHandle::Start,
            (150.0, 50.0),
            WIDE,
            true,
        );
        assert_eq!(line(&from_start).1, [0.0, 0.0]);
    }

    #[test]
    fn radial_handles_set_the_centre_the_radii_and_the_turn() {
        let round = radial([0.5, 0.5], [0.25, 0.5], 0.0);
        let moved = dragged(&round, GradientHandle::Center, (20.0, 80.0), WIDE, false);
        assert_eq!(moved, radial([0.1, 0.8], [0.25, 0.5], 0.0));
        // The first radius sets its own length and the turn.
        let wider = dragged(&round, GradientHandle::RadiusX, (100.0, 150.0), WIDE, false);
        let Gradient::RadialGradient(wider) = wider else {
            panic!("a radial gradient");
        };
        assert_eq!(wider.radius, [0.5, 0.5]);
        assert!(close(wider.rotation, 90.0));
        // With Shift the turn goes to a multiple of 45°.
        let off = dragged(
            &round,
            GradientHandle::RadiusX,
            (100.0 + 70.0, 50.0 + 60.0),
            WIDE,
            true,
        );
        let Gradient::RadialGradient(off) = off else {
            panic!("a radial gradient");
        };
        assert!(close(off.rotation, 45.0));
        // The second radius changes only itself, along the ellipse's own down.
        let taller = dragged(&round, GradientHandle::RadiusY, (130.0, 70.0), WIDE, false);
        assert_eq!(taller, radial([0.5, 0.5], [0.25, 0.2], 0.0));
        let turned = radial([0.5, 0.5], [0.25, 0.5], 90.0);
        let shorter = dragged(&turned, GradientHandle::RadiusY, (80.0, 50.0), WIDE, false);
        assert_eq!(shorter, radial([0.5, 0.5], [0.25, 0.2], 90.0));
    }

    #[test]
    fn a_radius_never_collapses() {
        let round = radial([0.5, 0.5], [0.25, 0.5], 0.0);
        let Gradient::RadialGradient(x) =
            dragged(&round, GradientHandle::RadiusX, (100.0, 50.0), WIDE, false)
        else {
            panic!("a radial gradient");
        };
        assert!(x.radius[0] > 0.0);
        let Gradient::RadialGradient(y) =
            dragged(&round, GradientHandle::RadiusY, (100.0, 50.0), WIDE, false)
        else {
            panic!("a radial gradient");
        };
        assert!(y.radius[1] > 0.0);
    }

    #[test]
    fn stops_move_only_between_their_neighbours() {
        let gradient = Gradient::LinearGradient(LinearGradient {
            start: [0.0, 0.5],
            end: [1.0, 0.5],
            stops: vec![
                GradientStop::new(0.0, BLACK),
                GradientStop::new(0.4, BLACK),
                GradientStop::new(1.0, BLACK),
            ],
        });
        let stops = gradient.stops();
        assert_eq!(stop_room(stops, 0), (0.0, 0.4));
        assert_eq!(stop_room(stops, 1), (0.0, 1.0));
        assert_eq!(stop_room(stops, 2), (0.4, 1.0));
        let moved = with_stop_offset(&gradient, 1, 0.25);
        assert_eq!(moved.stops()[1].offset, 0.25);
        // Past a neighbour it stops at the neighbour.
        assert_eq!(with_stop_offset(&gradient, 2, 0.1).stops()[2].offset, 0.4);
        assert_eq!(with_stop_offset(&gradient, 0, 0.9).stops()[0].offset, 0.4);
        // A tenth of a percent is kept, nothing finer.
        assert_eq!(
            with_stop_offset(&gradient, 1, 0.33333).stops()[1].offset,
            0.333
        );
        // Rounding never takes a stop past a neighbour that is closer.
        let close = Gradient::LinearGradient(LinearGradient {
            start: [0.0, 0.5],
            end: [1.0, 0.5],
            stops: vec![
                GradientStop::new(0.1234, BLACK),
                GradientStop::new(0.1236, BLACK),
            ],
        });
        assert_eq!(with_stop_offset(&close, 0, 1.0).stops()[0].offset, 0.1236);
        assert_eq!(with_stop_offset(&close, 1, 0.0).stops()[1].offset, 0.1234);
        // Stops out of order in a file do not trip the limits.
        let odd = [GradientStop::new(0.8, BLACK), GradientStop::new(0.2, BLACK)];
        assert_eq!(stop_room(&odd, 1), (0.8, 1.0));
        assert_eq!(stop_room(&odd, 0), (0.0, 0.2));
        // A stop's colour changes on its own.
        let blue = with_stop_color(&gradient, 1, Color::rgb(0, 0, 255));
        assert_eq!(blue.stops()[1].color, Color::rgb(0, 0, 255));
        assert_eq!(blue.stops()[0].color, BLACK);
    }

    /// A wide rect, the same turned a quarter, a solid one, a round one with
    /// a radial gradient and a locked one with a gradient.
    fn editor() -> Editor {
        let linear = r##"{"type":"linear_gradient","stops":[{"offset":0,"color":"#000000"},{"offset":1,"color":"#FFFFFF"}]}"##;
        let radial = r##"{"type":"radial_gradient","radius":[0.5,0.3],"stops":[{"offset":0,"color":"#FFFFFF"},{"offset":1,"color":"#000000"}]}"##;
        let document = io::parse(&format!(
            r##"{{"format":"moshionly","version":1,"name":"Test","nodes":[
            {{"id":"ab","parent":null,"index":"a0","type":"artboard","width":1000,"height":1000,"fill":"#FFFFFF"}},
            {{"id":"wide","parent":"ab","index":"a0","type":"rect","x":100,"y":200,"width":200,"height":100,"fill":{linear}}},
            {{"id":"turned","parent":"ab","index":"a1","type":"rect","x":600,"y":600,"width":200,"height":100,"rotation":90,"fill":{linear}}},
            {{"id":"flat","parent":"ab","index":"a2","type":"rect","x":0,"y":0,"width":50,"height":50,"fill":"#FF0000"}},
            {{"id":"round","parent":"ab","index":"a3","type":"ellipse","x":400,"y":0,"width":100,"height":100,"fill":{radial}}},
            {{"id":"held","parent":"ab","index":"a4","type":"rect","x":0,"y":500,"width":50,"height":50,"locked":true,"fill":{linear}}}
            ]}}"##
        ))
        .unwrap();
        Editor::new(
            SessionHandle::new(Session::new(document)),
            Renderer::new(FontLibrary::bundled(), AssetLoader::default()),
        )
    }

    fn id(text: &str) -> NodeId {
        NodeId::from(text)
    }

    fn gradient_of(editor: &Editor, name: &str) -> Gradient {
        match editor
            .document()
            .get(&id(name))
            .and_then(|node| node.data.fill().cloned())
        {
            Some(Paint::Gradient(gradient)) => gradient,
            other => panic!("{name} has a gradient, not {other:?}"),
        }
    }

    fn near(a: Pos2, b: Pos2) -> bool {
        (a - b).length() < 0.05
    }

    #[test]
    fn a_linear_gradient_has_a_handle_at_each_end_on_the_canvas() {
        let mut editor = editor();
        assert!(editor.gradient_handles().is_none(), "nothing is selected");
        editor.selection.select(id("wide"));
        let handles = editor.gradient_handles().unwrap();
        let [(start, at_start, _), (end, at_end, _)] = handles.points[..] else {
            panic!("two points: {:?}", handles.points);
        };
        assert_eq!((start, end), (GradientHandle::Start, GradientHandle::End));
        // The middle of the top edge and of the bottom edge of the box.
        assert!(near(at_start, pos2(200.0, 200.0)), "{at_start:?}");
        assert!(near(at_end, pos2(200.0, 300.0)), "{at_end:?}");
        assert_eq!(handles.lines, [[at_start, at_end]]);
        // Their colours are the first and the last stop's.
        assert_eq!(handles.points[0].2, Color32::BLACK);
        assert_eq!(handles.points[1].2, Color32::WHITE);
        // On a turned layer they turn with it.
        editor.selection.select(id("turned"));
        let handles = editor.gradient_handles().unwrap();
        assert!(near(handles.points[0].1, pos2(750.0, 650.0)));
        assert!(near(handles.points[1].1, pos2(650.0, 650.0)));
    }

    #[test]
    fn a_radial_gradient_has_a_centre_two_radii_and_an_ellipse() {
        let mut editor = editor();
        editor.selection.select(id("round"));
        let handles = editor.gradient_handles().unwrap();
        let kinds: Vec<_> = handles.points.iter().map(|(handle, ..)| *handle).collect();
        assert_eq!(
            kinds,
            [
                GradientHandle::Center,
                GradientHandle::RadiusX,
                GradientHandle::RadiusY
            ]
        );
        assert!(near(handles.points[0].1, pos2(450.0, 50.0)));
        assert!(near(handles.points[1].1, pos2(500.0, 50.0)));
        assert!(near(handles.points[2].1, pos2(450.0, 80.0)));
        assert_eq!(handles.lines.len(), 2);
        // The ellipse runs through the ends of the two radii: as wide as the
        // box, and three tenths of it either side of the centre.
        assert!(handles.ellipse.len() >= 16);
        assert!(handles.ellipse.iter().all(|p| p.x >= 399.9 && p.x <= 500.1));
        assert!(handles.ellipse.iter().all(|p| p.y >= 19.9 && p.y <= 80.1));
        assert!(handles.ellipse.iter().any(|p| near(*p, pos2(450.0, 80.0))));
        assert!(handles.ellipse.iter().any(|p| near(*p, pos2(500.0, 50.0))));
    }

    #[test]
    fn only_a_gradient_that_the_selection_shares_has_handles() {
        let mut editor = editor();
        editor.selection.select(id("flat"));
        assert!(editor.gradient_handles().is_none(), "a colour has none");
        editor.selection.select(id("held"));
        assert!(
            editor.gradient_handles().is_none(),
            "a locked layer is left alone"
        );
        editor.selection.set([id("wide"), id("turned")]);
        assert!(editor.gradient_handles().is_some(), "the same gradient");
        editor.selection.set([id("wide"), id("round")]);
        assert!(editor.gradient_handles().is_none(), "different gradients");
        editor.selection.set([id("wide"), id("flat")]);
        assert!(
            editor.gradient_handles().is_none(),
            "a colour and a gradient"
        );
        editor.selection.select(id("ab"));
        assert!(editor.gradient_handles().is_none(), "a scene's background");
        // The playhead's moment is not the design at rest.
        editor.selection.select(id("wide"));
        editor.set_animating(true);
        assert!(editor.gradient_handles().is_none());
    }

    #[test]
    fn a_handle_dragged_is_one_undo_step() {
        let mut editor = editor();
        editor.selection.select(id("wide"));
        let drag = editor.begin_gradient_drag(GradientHandle::End).unwrap();
        for to in [pos2(210.0, 280.0), pos2(250.0, 260.0), pos2(300.0, 250.0)] {
            editor.drag_gradient(&drag, to, false).unwrap();
        }
        editor.end_gradient_drag();
        // The middle of the box's right edge.
        let Gradient::LinearGradient(line) = gradient_of(&editor, "wide") else {
            panic!("a linear gradient");
        };
        assert_eq!((line.start, line.end), ([0.5, 0.0], [1.0, 0.5]));
        assert_eq!(editor.undo_label().as_deref(), Some("Undo Change fill"));
        editor.undo().unwrap();
        let Gradient::LinearGradient(line) = gradient_of(&editor, "wide") else {
            panic!("a linear gradient");
        };
        assert_eq!((line.start, line.end), ([0.5, 0.0], [0.5, 1.0]));
        assert_eq!(editor.undo_label(), None, "one step, not three");
    }

    #[test]
    fn a_handle_pressed_and_let_go_without_moving_leaves_no_step() {
        let mut editor = editor();
        editor.selection.select(id("wide"));
        editor.begin_gradient_drag(GradientHandle::Start).unwrap();
        editor.end_gradient_drag();
        assert_eq!(editor.undo_label(), None);
    }

    #[test]
    fn dragging_on_a_turned_layer_follows_the_layer() {
        let mut editor = editor();
        editor.selection.select(id("turned"));
        let drag = editor.begin_gradient_drag(GradientHandle::End).unwrap();
        // Straight below the layer's centre is, in the layer's own terms, along
        // its box to the right: a quarter turn changes which way is which.
        editor
            .drag_gradient(&drag, pos2(700.0, 700.0), false)
            .unwrap();
        editor.end_gradient_drag();
        let Gradient::LinearGradient(line) = gradient_of(&editor, "turned") else {
            panic!("a linear gradient");
        };
        assert_eq!(line.end, [0.75, 0.5]);
        assert_eq!(line.start, [0.5, 0.0]);
    }

    #[test]
    fn layers_that_share_a_gradient_are_dragged_together() {
        let mut editor = editor();
        editor.selection.set([id("wide"), id("turned")]);
        let drag = editor.begin_gradient_drag(GradientHandle::Start).unwrap();
        // The handle is on the first layer's box: its top-left corner.
        editor
            .drag_gradient(&drag, pos2(100.0, 200.0), false)
            .unwrap();
        editor.end_gradient_drag();
        for name in ["wide", "turned"] {
            let Gradient::LinearGradient(line) = gradient_of(&editor, name) else {
                panic!("a linear gradient");
            };
            assert_eq!(line.start, [0.0, 0.0], "{name}");
        }
        assert_eq!(editor.undo_label().as_deref(), Some("Undo Change fill"));
        editor.undo().unwrap();
        assert_eq!(editor.undo_label(), None, "both in one step");
    }

    #[test]
    fn a_stop_dragged_on_a_layer_is_not_a_handle_it_has() {
        let mut editor = editor();
        editor.selection.select(id("round"));
        let drag = editor.begin_gradient_drag(GradientHandle::End).unwrap();
        editor
            .drag_gradient(&drag, pos2(450.0, 80.0), false)
            .unwrap();
        editor.end_gradient_drag();
        assert_eq!(editor.undo_label(), None, "the gradient has no such handle");
    }
}
