//! Outlines: SVG path data as anchors, and the rectangles and ellipses that
//! `usvg` has already turned into paths.
//!
//! `usvg` hands over every shape as a path of lines, quadratic and cubic
//! curves. A layer of a plain kind is better to work with when the path is
//! one: a rectangle keeps its corner radius, an ellipse its two radii. So
//! [`recognise`] looks at the geometry, not at where the path came from.

use moshionly_core::Affine;
use moshionly_core::model::{Anchor, FillRule, PathData, Subpath};
use usvg::tiny_skia_path::{Path, PathSegment, Point};

use crate::frame::tidy_fraction;

/// One piece of an outline, ending at a point.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Segment {
    Line([f64; 2]),
    Cubic([f64; 2], [f64; 2], [f64; 2]),
}

impl Segment {
    fn end(self) -> [f64; 2] {
        match self {
            Segment::Line(p) | Segment::Cubic(_, _, p) => p,
        }
    }

    fn map(self, f: impl Fn([f64; 2]) -> [f64; 2]) -> Segment {
        match self {
            Segment::Line(p) => Segment::Line(f(p)),
            Segment::Cubic(a, b, p) => Segment::Cubic(f(a), f(b), f(p)),
        }
    }
}

/// A run of segments from a start point.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Sub {
    pub start: [f64; 2],
    pub segments: Vec<Segment>,
    pub closed: bool,
}

fn point(p: Point) -> [f64; 2] {
    [f64::from(p.x), f64::from(p.y)]
}

/// The pieces of `path`. Quadratic curves become cubic ones; a piece that
/// starts and goes nowhere is left out.
pub(crate) fn subpaths(path: &Path) -> Vec<Sub> {
    let mut subs: Vec<Sub> = Vec::new();
    let mut current: Option<Sub> = None;
    let mut last = [0.0, 0.0];
    for segment in path.segments() {
        match segment {
            PathSegment::MoveTo(p) => {
                subs.extend(current.take().filter(|sub| !sub.segments.is_empty()));
                last = point(p);
                current = Some(Sub {
                    start: last,
                    segments: Vec::new(),
                    closed: false,
                });
            }
            PathSegment::LineTo(p) => {
                if let Some(sub) = &mut current {
                    last = point(p);
                    sub.segments.push(Segment::Line(last));
                }
            }
            PathSegment::QuadTo(c, p) => {
                if let Some(sub) = &mut current {
                    let (c, p) = (point(c), point(p));
                    // A quadratic curve as the cubic that draws the same line.
                    let third = |from: f64, to: f64| from + (to - from) * 2.0 / 3.0;
                    sub.segments.push(Segment::Cubic(
                        [third(last[0], c[0]), third(last[1], c[1])],
                        [third(p[0], c[0]), third(p[1], c[1])],
                        p,
                    ));
                    last = p;
                }
            }
            PathSegment::CubicTo(a, b, p) => {
                if let Some(sub) = &mut current {
                    last = point(p);
                    sub.segments.push(Segment::Cubic(point(a), point(b), last));
                }
            }
            PathSegment::Close => {
                if let Some(sub) = &mut current {
                    sub.closed = true;
                    last = sub.start;
                }
            }
        }
    }
    subs.extend(current.filter(|sub| !sub.segments.is_empty()));
    subs
}

impl Sub {
    /// The same piece with every point moved by `m`.
    pub(crate) fn transformed(&self, m: &Affine) -> Sub {
        let apply = |p: [f64; 2]| {
            let moved = m.apply(moshionly_core::Point::new(p[0], p[1]));
            [moved.x, moved.y]
        };
        Sub {
            start: apply(self.start),
            segments: self.segments.iter().map(|s| s.map(apply)).collect(),
            closed: self.closed,
        }
    }

    fn anchors(&self) -> Vec<Anchor> {
        let mut anchors = vec![Anchor::corner(self.start[0], self.start[1])];
        for segment in &self.segments {
            match *segment {
                Segment::Line(p) => anchors.push(Anchor::corner(p[0], p[1])),
                Segment::Cubic(out, into, p) => {
                    if let Some(last) = anchors.last_mut() {
                        last.handle_out = Some(out);
                    }
                    anchors.push(Anchor {
                        point: p,
                        handle_in: Some(into),
                        handle_out: None,
                    });
                }
            }
        }
        // A closed piece that comes back to where it began has its last
        // anchor on its first: they are one anchor.
        if self.closed && anchors.len() > 2 {
            let (first, last) = (anchors[0].point, anchors[anchors.len() - 1].point);
            if (first[0] - last[0]).abs() < 1e-9 && (first[1] - last[1]).abs() < 1e-9 {
                let last = anchors.pop().expect("there are more than two anchors");
                anchors[0].handle_in = last.handle_in;
            }
        }
        anchors
    }
}

/// The box around every anchor and handle of `subs`, as `(x, y, width,
/// height)`. `None` without any.
pub(crate) fn control_box(subs: &[Sub]) -> Option<(f64, f64, f64, f64)> {
    let mut bounds: Option<(f64, f64, f64, f64)> = None;
    let mut grow = |p: [f64; 2]| {
        bounds = Some(match bounds {
            None => (p[0], p[1], p[0], p[1]),
            Some((x0, y0, x1, y1)) => (x0.min(p[0]), y0.min(p[1]), x1.max(p[0]), y1.max(p[1])),
        });
    };
    for sub in subs {
        grow(sub.start);
        for segment in &sub.segments {
            match *segment {
                Segment::Line(p) => grow(p),
                Segment::Cubic(a, b, p) => {
                    grow(a);
                    grow(b);
                    grow(p);
                }
            }
        }
    }
    bounds.map(|(x0, y0, x1, y1)| (x0, y0, x1 - x0, y1 - y0))
}

/// `subs` as path data in the unit square of the box `(x, y, width,
/// height)`.
pub(crate) fn path_data(
    subs: &[Sub],
    (x, y, width, height): (f64, f64, f64, f64),
    fill_rule: FillRule,
) -> PathData {
    let relative = |p: [f64; 2]| {
        [
            tidy_fraction((p[0] - x) / width),
            tidy_fraction((p[1] - y) / height),
        ]
    };
    PathData {
        subpaths: subs
            .iter()
            .map(|sub| Subpath {
                anchors: sub
                    .anchors()
                    .into_iter()
                    .map(|anchor| Anchor {
                        point: relative(anchor.point),
                        handle_in: anchor.handle_in.map(relative),
                        handle_out: anchor.handle_out.map(relative),
                    })
                    .collect(),
                closed: sub.closed,
            })
            .collect(),
        fill_rule,
    }
}

/// A shape a path turned out to be.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Recognised {
    /// A rectangle `(x, y, width, height)` with its corner radii: top-left,
    /// top-right, bottom-right, bottom-left.
    Rect([f64; 4], [f64; 4]),
    /// An ellipse in the box `(x, y, width, height)`.
    Ellipse([f64; 4]),
}

/// Whether `subs` is one rectangle (with round corners or without) or one
/// ellipse.
pub(crate) fn recognise(subs: &[Sub]) -> Option<Recognised> {
    let [sub] = subs else { return None };
    if !sub.closed {
        return None;
    }
    // Closing draws the last side, when the path stopped short of it.
    let mut segments: Vec<Segment> = sub.segments.clone();
    if segments
        .last()
        .is_some_and(|last| !near(last.end(), sub.start))
    {
        segments.push(Segment::Line(sub.start));
    }
    ellipse(sub.start, &segments).or_else(|| rect(sub.start, &segments))
}

fn near(a: [f64; 2], b: [f64; 2]) -> bool {
    (a[0] - b[0]).abs() < 1e-3 && (a[1] - b[1]).abs() < 1e-3
}

/// Cubic curves only, and every point on the ellipse around them.
fn ellipse(start: [f64; 2], segments: &[Segment]) -> Option<Recognised> {
    if segments.len() < 4 || !segments.iter().all(|s| matches!(s, Segment::Cubic(..))) {
        return None;
    }
    let sub = Sub {
        start,
        segments: segments.to_vec(),
        closed: true,
    };
    // The curves pass through the four extremes, which the box then touches
    // without the handles reaching further.
    let (x, y, width, height) = extremes(&sub);
    if width < 1e-6 || height < 1e-6 {
        return None;
    }
    let (cx, cy, rx, ry) = (x + width / 2.0, y + height / 2.0, width / 2.0, height / 2.0);
    let on_ellipse = |p: [f64; 2]| {
        let value = ((p[0] - cx) / rx).powi(2) + ((p[1] - cy) / ry).powi(2);
        (value - 1.0).abs() < 0.01
    };
    let mut from = start;
    for segment in segments {
        let Segment::Cubic(a, b, to) = *segment else {
            return None;
        };
        let middle = |i: usize| 0.125 * from[i] + 0.375 * a[i] + 0.375 * b[i] + 0.125 * to[i];
        if !on_ellipse(to) || !on_ellipse([middle(0), middle(1)]) {
            return None;
        }
        from = to;
    }
    Some(Recognised::Ellipse([x, y, width, height]))
}

/// The box around the points the curves pass through, handles not counted.
fn extremes(sub: &Sub) -> (f64, f64, f64, f64) {
    let ends: Vec<Sub> = vec![Sub {
        start: sub.start,
        segments: sub
            .segments
            .iter()
            .map(|s| Segment::Line(s.end()))
            .collect(),
        closed: false,
    }];
    control_box(&ends).unwrap_or((0.0, 0.0, 0.0, 0.0))
}

/// Four straight sides, running clockwise from the top, with a curve (or
/// none) at every corner.
fn rect(start: [f64; 2], segments: &[Segment]) -> Option<Recognised> {
    // Run the pieces from the start of the first line, which has to be the
    // top side.
    let first_line = segments
        .iter()
        .position(|s| matches!(s, Segment::Line(_)))?;
    let mut begins = vec![start];
    begins.extend(segments.iter().map(|s| s.end()));
    let rotated: Vec<(Segment, [f64; 2])> = (0..segments.len())
        .map(|i| {
            let at = (first_line + i) % segments.len();
            (segments[at], begins[at])
        })
        .collect();

    // The sides, and how many curves follow each one.
    let mut sides: Vec<([f64; 2], [f64; 2])> = Vec::new();
    let mut curves: Vec<usize> = Vec::new();
    for (segment, from) in &rotated {
        match segment {
            Segment::Line(to) => {
                sides.push((*from, *to));
                curves.push(0);
            }
            Segment::Cubic(..) => *curves.last_mut()? += 1,
        }
    }
    let [top_side, right_side, bottom_side, left_side] = sides[..] else {
        return None;
    };
    let (left, right) = (left_side.0[0], right_side.0[0]);
    let (top, bottom) = (top_side.0[1], bottom_side.0[1]);
    let (width, height) = (right - left, bottom - top);
    if width < 1e-6 || height < 1e-6 {
        return None;
    }
    let tolerance = 1e-3 * width.max(height).max(1.0);
    let at = |a: f64, b: f64| (a - b).abs() <= tolerance;
    // Each side lies on the box and runs the way a clockwise outline does.
    let ok = at(top_side.1[1], top)
        && top_side.1[0] >= top_side.0[0] - tolerance
        && at(right_side.1[0], right)
        && right_side.1[1] >= right_side.0[1] - tolerance
        && at(bottom_side.1[1], bottom)
        && bottom_side.1[0] <= bottom_side.0[0] + tolerance
        && at(left_side.1[0], left)
        && left_side.1[1] <= left_side.0[1] + tolerance;
    if !ok {
        return None;
    }
    // How far each side stops short of a corner is that corner's radius, in
    // both directions: top-left, top-right, bottom-right, bottom-left.
    let reach = [
        (top_side.0[0] - left, left_side.1[1] - top),
        (right - top_side.1[0], right_side.0[1] - top),
        (right - bottom_side.0[0], bottom - right_side.1[1]),
        (bottom_side.1[0] - left, bottom - left_side.0[1]),
    ];
    // Curves come after a side: after the top, the top-right corner's.
    let curved = [curves[3], curves[0], curves[1], curves[2]].map(|n| n > 0);
    let mut radii = [0.0; 4];
    for (i, (rx, ry)) in reach.into_iter().enumerate() {
        if !curved[i] {
            if rx.abs() > tolerance || ry.abs() > tolerance {
                return None;
            }
        } else if rx <= tolerance || (rx - ry).abs() > 0.02 * rx.max(ry) + tolerance {
            // Corners that are not round are left to a path.
            return None;
        } else {
            radii[i] = (rx + ry) / 2.0;
        }
    }
    Some(Recognised::Rect([left, top, width, height], radii))
}

#[cfg(test)]
mod tests {
    use usvg::tiny_skia_path::PathBuilder;

    use super::*;

    fn rect_path(x: f32, y: f32, w: f32, h: f32) -> Path {
        PathBuilder::from_rect(usvg::tiny_skia_path::Rect::from_xywh(x, y, w, h).unwrap())
    }

    #[test]
    fn a_rectangle_path_is_a_rectangle() {
        let subs = subpaths(&rect_path(10.0, 20.0, 100.0, 50.0));
        assert_eq!(
            recognise(&subs),
            Some(Recognised::Rect([10.0, 20.0, 100.0, 50.0], [0.0; 4]))
        );
    }

    #[test]
    fn a_rounded_rectangle_keeps_its_corner_radius() {
        let mut b = PathBuilder::new();
        // What `usvg` draws for a 100 by 50 `rect` with `rx="10"`, with the
        // quarter circles as single curves.
        let k = 0.552_284_8 * 10.0;
        b.move_to(10.0, 0.0);
        b.line_to(90.0, 0.0);
        b.cubic_to(90.0 + k, 0.0, 100.0, 10.0 - k, 100.0, 10.0);
        b.line_to(100.0, 40.0);
        b.cubic_to(100.0, 40.0 + k, 90.0 + k, 50.0, 90.0, 50.0);
        b.line_to(10.0, 50.0);
        b.cubic_to(10.0 - k, 50.0, 0.0, 40.0 + k, 0.0, 40.0);
        b.line_to(0.0, 10.0);
        b.cubic_to(0.0, 10.0 - k, 10.0 - k, 0.0, 10.0, 0.0);
        b.close();
        let subs = subpaths(&b.finish().unwrap());
        assert_eq!(
            recognise(&subs),
            Some(Recognised::Rect([0.0, 0.0, 100.0, 50.0], [10.0; 4]))
        );
    }

    #[test]
    fn a_pill_is_a_rectangle_with_the_largest_radius() {
        let mut b = PathBuilder::new();
        let k = 0.552_284_8 * 20.0;
        // 100 by 40, radius 20: the top and bottom lines are 60 long.
        b.move_to(20.0, 0.0);
        b.line_to(80.0, 0.0);
        b.cubic_to(80.0 + k, 0.0, 100.0, 20.0 - k, 100.0, 20.0);
        b.line_to(100.0, 20.0);
        b.cubic_to(100.0, 20.0 + k, 80.0 + k, 40.0, 80.0, 40.0);
        b.line_to(20.0, 40.0);
        b.cubic_to(20.0 - k, 40.0, 0.0, 20.0 + k, 0.0, 20.0);
        b.line_to(0.0, 20.0);
        b.cubic_to(0.0, 20.0 - k, 20.0 - k, 0.0, 20.0, 0.0);
        b.close();
        let subs = subpaths(&b.finish().unwrap());
        assert_eq!(
            recognise(&subs),
            Some(Recognised::Rect([0.0, 0.0, 100.0, 40.0], [20.0; 4]))
        );
    }

    #[test]
    fn four_curves_around_a_box_are_an_ellipse() {
        let mut b = PathBuilder::new();
        let (cx, cy, rx, ry) = (50.0f32, 30.0f32, 40.0f32, 20.0f32);
        let (kx, ky) = (0.552_284_8 * rx, 0.552_284_8 * ry);
        b.move_to(cx + rx, cy);
        b.cubic_to(cx + rx, cy + ky, cx + kx, cy + ry, cx, cy + ry);
        b.cubic_to(cx - kx, cy + ry, cx - rx, cy + ky, cx - rx, cy);
        b.cubic_to(cx - rx, cy - ky, cx - kx, cy - ry, cx, cy - ry);
        b.cubic_to(cx + kx, cy - ry, cx + rx, cy - ky, cx + rx, cy);
        b.close();
        let subs = subpaths(&b.finish().unwrap());
        assert_eq!(
            recognise(&subs),
            Some(Recognised::Ellipse([10.0, 10.0, 80.0, 40.0]))
        );
    }

    #[test]
    fn a_triangle_is_a_path() {
        let mut b = PathBuilder::new();
        b.move_to(0.0, 0.0);
        b.line_to(10.0, 0.0);
        b.line_to(5.0, 8.0);
        b.close();
        assert_eq!(recognise(&subpaths(&b.finish().unwrap())), None);
    }

    #[test]
    fn a_closed_curve_ends_on_its_first_anchor() {
        let mut b = PathBuilder::new();
        b.move_to(0.0, 0.0);
        b.line_to(10.0, 0.0);
        b.cubic_to(10.0, 5.0, 5.0, 10.0, 0.0, 0.0);
        b.close();
        let subs = subpaths(&b.finish().unwrap());
        let data = path_data(&subs, (0.0, 0.0, 10.0, 10.0), FillRule::NonZero);
        let anchors = &data.subpaths[0].anchors;
        assert_eq!(anchors.len(), 2);
        assert_eq!(anchors[0].handle_in, Some([0.5, 1.0]));
        assert!(data.subpaths[0].closed);
    }
}
