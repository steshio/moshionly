//! Shapes and text as pen paths: the outline a layer draws, written as
//! [`PathData`] that anyone can edit point by point.
//!
//! [`outline_of`] is the one place that turns what the renderer draws into
//! anchors and handles. A rectangle, an ellipse, an arc, a ring and a star
//! are built from the very paths that are painted (see `draw::geometry`),
//! and text from the glyph outlines of the fonts that draw it, so the path
//! is the shape as it looks, not an approximation of its settings.
//! [`path_data`] is the Skia half of it, for the other things that end up
//! as a path (a Flatten that joins several shapes, say).
//!
//! The paths are in pixels, in the layer's own coordinates, like
//! [`Content::Path`]; dividing by the layer's width and height gives what a
//! layer stores.

use moshionly_core::model::{Anchor, FillRule, PathData, Subpath};
use moshionly_core::scene::{Content, SceneNode};
use skia_safe as sk;

use crate::draw::geometry;
use crate::fonts::FontLibrary;

/// Two points closer than this, in pixels, are the same point.
const SAME: f64 = 1e-3;

/// A layer's outline as a pen path.
#[derive(Debug, Clone, PartialEq)]
pub struct Outlined {
    /// The outline, in pixels in the layer's own coordinates.
    pub path: PathData,
    /// Letters left out because they have no outline: those drawn as
    /// pictures, such as colour emoji. Always 0 for a shape.
    pub left_out: usize,
}

/// The outline of the shape or text a scene node draws, as a path: a
/// rectangle (rounded or not), an ellipse (an arc or a ring too), a star, a
/// path (as it is) or text (every letter's outline). `None` for what has
/// no outline of its own: groups, images and video.
///
/// Fill and stroke are not part of the outline; they stay with the layer.
pub fn outline_of(fonts: &FontLibrary, node: &SceneNode) -> Option<Outlined> {
    let shape = |path: sk::Path| Outlined {
        path: path_data(&path),
        left_out: 0,
    };
    Some(match &node.content {
        Content::Rect { radii, .. } => shape(geometry::rect(node.width, node.height, radii)),
        Content::Ellipse {
            start_angle,
            sweep,
            inner_radius,
            ..
        } => shape(geometry::ellipse(
            node.width,
            node.height,
            *start_angle,
            *sweep,
            *inner_radius,
        )),
        Content::Star {
            points,
            inner_radius,
            ..
        } => shape(geometry::star(
            node.width,
            node.height,
            *points,
            *inner_radius,
        )),
        Content::Path { path, .. } => Outlined {
            path: path.clone(),
            left_out: 0,
        },
        Content::Text(text) => glyphs(fonts, text),
        Content::Group { .. } | Content::Image { .. } | Content::Video { .. } => return None,
    })
}

/// The outlines of the letters of `text`, laid out as the renderer lays
/// them out, in the node's coordinates.
fn glyphs(fonts: &FontLibrary, text: &moshionly_core::scene::TextContent) -> Outlined {
    let block = fonts.layout(&text.text, &text.style, text.wrap_width);
    // Glyph positions are relative to the top of the text, which sits
    // `offset_y` below the top of the box.
    let (dx, dy) = (0.0, text.offset_y as f32);
    let mut path = PathData::default();
    let mut left_out = 0;
    for run in &block.runs {
        for ((glyph, position), ink) in run.glyphs.iter().zip(&run.positions).zip(&run.bounds) {
            match run.font.get_path(*glyph) {
                Some(outline) => append(&mut path, &outline, position.x + dx, position.y + dy),
                // A space has no outline and is not missing: only a letter
                // that is drawn without one is left out.
                None if !ink.is_empty() => left_out += 1,
                None => {}
            }
        }
    }
    Outlined { path, left_out }
}

/// A Skia path as pen path data, in the same units.
///
/// Lines join anchors without handles; quadratic curves and conics (what
/// Skia draws circles and rounded corners with) become the cubic curves a
/// pen path has, a conic as the cubic that best follows the arc it is. A
/// contour that ends where it began and is closed has no repeated anchor.
/// The fill rule is Skia's, kept.
pub fn path_data(path: &sk::Path) -> PathData {
    let mut data = PathData {
        subpaths: Vec::new(),
        fill_rule: match path.fill_type() {
            sk::PathFillType::EvenOdd | sk::PathFillType::InverseEvenOdd => FillRule::EvenOdd,
            sk::PathFillType::Winding | sk::PathFillType::InverseWinding => FillRule::NonZero,
        },
    };
    append(&mut data, path, 0.0, 0.0);
    data
}

/// Adds the contours of `path`, moved by `(dx, dy)`, to `data`.
fn append(data: &mut PathData, path: &sk::Path, dx: f32, dy: f32) {
    let at = |point: sk::Point| [f64::from(point.x + dx), f64::from(point.y + dy)];
    let mut open: Option<Subpath> = None;
    for record in path.iter() {
        let points = record.points();
        match record.verb() {
            sk::PathVerb::Move => {
                finish(data, open.take());
                let start = at(points[0]);
                open = Some(Subpath {
                    anchors: vec![Anchor::corner(start[0], start[1])],
                    closed: false,
                });
            }
            sk::PathVerb::Line => {
                let subpath = continue_from(&mut open, at(points[0]));
                let end = at(points[1]);
                // A line that goes nowhere adds nothing.
                if !same(last(subpath).point, end) || last(subpath).handle_out.is_some() {
                    subpath.anchors.push(Anchor::corner(end[0], end[1]));
                }
            }
            sk::PathVerb::Quad => {
                let subpath = continue_from(&mut open, at(points[0]));
                let (start, control, end) = (at(points[0]), at(points[1]), at(points[2]));
                let two_thirds = |from: [f64; 2]| {
                    [
                        from[0] + (control[0] - from[0]) * 2.0 / 3.0,
                        from[1] + (control[1] - from[1]) * 2.0 / 3.0,
                    ]
                };
                curve(subpath, two_thirds(start), two_thirds(end), end);
            }
            sk::PathVerb::Conic => {
                let subpath = continue_from(&mut open, at(points[0]));
                let (start, control, end) = (at(points[0]), at(points[1]), at(points[2]));
                // The cubic with the handles of the circular arc a conic of
                // weight w is: each a share 4w / 3(1 + w) of the way from an
                // end to the corner (0.5523 for a quarter of a circle).
                let weight = f64::from(record.conic_weight());
                let share = 4.0 * weight / (3.0 * (1.0 + weight));
                let along = |from: [f64; 2]| {
                    [
                        from[0] + (control[0] - from[0]) * share,
                        from[1] + (control[1] - from[1]) * share,
                    ]
                };
                curve(subpath, along(start), along(end), end);
            }
            sk::PathVerb::Cubic => {
                let subpath = continue_from(&mut open, at(points[0]));
                curve(subpath, at(points[1]), at(points[2]), at(points[3]));
            }
            sk::PathVerb::Close => {
                if let Some(subpath) = &mut open {
                    subpath.closed = true;
                }
                finish(data, open.take());
            }
        }
    }
    finish(data, open.take());
}

/// The contour being drawn, or a new one that starts at `from`: a verb
/// after a close carries on from where the contour began.
fn continue_from(open: &mut Option<Subpath>, from: [f64; 2]) -> &mut Subpath {
    open.get_or_insert_with(|| Subpath {
        anchors: vec![Anchor::corner(from[0], from[1])],
        closed: false,
    })
}

fn last(subpath: &Subpath) -> &Anchor {
    subpath
        .anchors
        .last()
        .expect("a contour starts with a point")
}

fn same(a: [f64; 2], b: [f64; 2]) -> bool {
    (a[0] - b[0]).abs() < SAME && (a[1] - b[1]).abs() < SAME
}

/// A cubic curve from the last anchor to `end`.
fn curve(subpath: &mut Subpath, out: [f64; 2], into: [f64; 2], end: [f64; 2]) {
    if let Some(start) = subpath.anchors.last_mut() {
        start.handle_out = Some(out);
    }
    subpath.anchors.push(Anchor {
        point: end,
        handle_in: Some(into),
        handle_out: None,
    });
}

/// Keeps a finished contour: closed ones lose a last anchor that only
/// repeats the first, and a single point that was never joined to anything
/// is no outline.
fn finish(data: &mut PathData, contour: Option<Subpath>) {
    let Some(mut subpath) = contour else {
        return;
    };
    if subpath.closed
        && subpath.anchors.len() > 1
        && same(subpath.anchors[0].point, last(&subpath).point)
    {
        // The curve that came back to the start arrives at the first anchor.
        let repeated = subpath.anchors.pop().expect("there are two or more");
        subpath.anchors[0].handle_in = repeated.handle_in;
    }
    if subpath.anchors.len() > 1 {
        data.subpaths.push(subpath);
    }
}

#[cfg(test)]
mod tests {
    use moshionly_core::{Document, NodeId, evaluate_at_rest, io};

    use super::*;
    use crate::draw::geometry::pen;

    fn fonts() -> FontLibrary {
        FontLibrary::bundled()
    }

    /// The outline of the layer `id` of a scene of 400 by 300 holding `layers`.
    fn outlined(layers: &str, id: &str) -> Outlined {
        let json = format!(
            r##"{{"format":"moshionly","version":5,"name":"T","nodes":[
            {{"id":"ab","parent":null,"index":"a0","type":"artboard","width":400,"height":300}},
            {layers}]}}"##
        );
        let document: Document = io::parse(&json).expect("the project parses");
        let fonts = fonts();
        let scene = evaluate_at_rest(&document, &NodeId::from("ab"), &fonts).expect("a scene");
        let node = scene
            .nodes
            .iter()
            .find(|node| node.id.as_str() == id)
            .expect("the layer is in the scene");
        outline_of(&fonts, node).expect("it has an outline")
    }

    /// The share of the points of a grid over `width` by `height` that one
    /// path covers and the other does not.
    fn disagreement(a: &sk::Path, b: &sk::Path, width: f32, height: f32) -> f64 {
        let (mut differ, mut total) = (0_u32, 0_u32);
        let mut y = 0.37;
        while y < height {
            let mut x = 0.41;
            while x < width {
                total += 1;
                if a.contains((x, y)) != b.contains((x, y)) {
                    differ += 1;
                }
                x += 3.0;
            }
            y += 3.0;
        }
        f64::from(differ) / f64::from(total)
    }

    #[test]
    fn a_rectangle_is_four_corners_with_no_handles() {
        let result = outlined(
            r##"{"id":"r","parent":"ab","index":"a0","type":"rect","x":10,"y":10,"width":200,"height":100,"fill":"#FF0000"}"##,
            "r",
        );
        assert_eq!(result.left_out, 0);
        let [subpath] = result.path.subpaths.as_slice() else {
            panic!("one contour: {:?}", result.path);
        };
        assert!(subpath.closed);
        let corners: Vec<[f64; 2]> = subpath.anchors.iter().map(|a| a.point).collect();
        assert_eq!(corners.len(), 4, "{corners:?}");
        for corner in [[0.0, 0.0], [200.0, 0.0], [200.0, 100.0], [0.0, 100.0]] {
            assert!(corners.contains(&corner), "{corner:?} in {corners:?}");
        }
        assert!(
            subpath
                .anchors
                .iter()
                .all(|a| a.handle_in.is_none() && a.handle_out.is_none())
        );
    }

    #[test]
    fn a_rounded_rectangle_draws_where_it_did() {
        let result = outlined(
            r##"{"id":"r","parent":"ab","index":"a0","type":"rect","width":200,"height":100,"fill":"#FF0000","corner_radius":30}"##,
            "r",
        );
        let was = geometry::rect(200.0, 100.0, &[30.0; 4]);
        let now = pen(&result.path).path;
        assert!(disagreement(&was, &now, 200.0, 100.0) < 0.002);
        // Eight anchors: where each corner's curve starts and ends.
        assert_eq!(result.path.subpaths[0].anchors.len(), 8);
        assert!(
            result.path.subpaths[0]
                .anchors
                .iter()
                .any(|a| a.handle_out.is_some())
        );
    }

    #[test]
    fn an_ellipse_is_four_smooth_points_that_draw_where_it_did() {
        let result = outlined(
            r##"{"id":"e","parent":"ab","index":"a0","type":"ellipse","width":160,"height":90,"fill":"#00FF00"}"##,
            "e",
        );
        let [subpath] = result.path.subpaths.as_slice() else {
            panic!("one contour: {:?}", result.path);
        };
        assert!(subpath.closed);
        assert_eq!(subpath.anchors.len(), 4, "{subpath:?}");
        assert!(
            subpath
                .anchors
                .iter()
                .all(|a| a.handle_in.is_some() && a.handle_out.is_some())
        );
        let was = geometry::ellipse(160.0, 90.0, 0.0, 360.0, 0.0);
        assert!(disagreement(&was, &pen(&result.path).path, 160.0, 90.0) < 0.002);
    }

    #[test]
    fn a_ring_keeps_its_hole_and_a_pie_slice_its_corner() {
        let ring = outlined(
            r##"{"id":"e","parent":"ab","index":"a0","type":"ellipse","width":120,"height":120,"fill":"#00FF00","inner_radius":0.5}"##,
            "e",
        );
        assert_eq!(ring.path.subpaths.len(), 2, "the outside and the hole");
        let was = geometry::ellipse(120.0, 120.0, 0.0, 360.0, 0.5);
        assert!(disagreement(&was, &pen(&ring.path).path, 120.0, 120.0) < 0.003);
        assert!(
            !pen(&ring.path).path.contains((60.0, 60.0)),
            "the hole is open"
        );

        let pie = outlined(
            r##"{"id":"e","parent":"ab","index":"a0","type":"ellipse","width":120,"height":120,"fill":"#00FF00","start_angle":0,"sweep":90}"##,
            "e",
        );
        let was = geometry::ellipse(120.0, 120.0, 0.0, 90.0, 0.0);
        assert!(disagreement(&was, &pen(&pie.path).path, 120.0, 120.0) < 0.003);
        assert!(pie.path.subpaths[0].closed);
    }

    #[test]
    fn a_star_is_its_corners_in_order() {
        let result = outlined(
            r##"{"id":"s","parent":"ab","index":"a0","type":"star","width":100,"height":100,"fill":"#0000FF","points":5}"##,
            "s",
        );
        let [subpath] = result.path.subpaths.as_slice() else {
            panic!("one contour: {:?}", result.path);
        };
        assert!(subpath.closed);
        assert_eq!(subpath.anchors.len(), 10);
        // The first point is at the top, in the middle.
        assert!((subpath.anchors[0].point[0] - 50.0).abs() < 1e-3);
        assert!(subpath.anchors[0].point[1].abs() < 1e-3);
    }

    #[test]
    fn a_path_is_returned_as_it_is_in_pixels() {
        let result = outlined(
            r##"{"id":"p","parent":"ab","index":"a0","type":"path","width":200,"height":100,
              "path":{"subpaths":[{"anchors":[{"point":[0,1]},{"point":[0.5,0]},{"point":[1,1]}]}]}}"##,
            "p",
        );
        let points: Vec<[f64; 2]> = result.path.subpaths[0]
            .anchors
            .iter()
            .map(|a| a.point)
            .collect();
        assert_eq!(points, [[0.0, 100.0], [100.0, 0.0], [200.0, 100.0]]);
    }

    #[test]
    fn text_is_the_outlines_of_its_letters_above_its_baseline() {
        let result = outlined(
            r##"{"id":"t","parent":"ab","index":"a0","type":"text","x":20,"y":20,"content":"HO","font_size":80,"fill":"#000000"}"##,
            "t",
        );
        assert_eq!(result.left_out, 0);
        // H is one contour, O has a counter: three in all.
        assert_eq!(
            result.path.subpaths.len(),
            3,
            "{:?}",
            result.path.subpaths.len()
        );
        let bounds = result
            .path
            .control_bounds()
            .expect("the text has an outline");
        assert!(bounds.width > 60.0 && bounds.height > 40.0, "{bounds:?}");
        // The letters sit inside the text's box, top down.
        assert!(bounds.y >= -1.0 && bounds.x >= -1.0, "{bounds:?}");
        // The curves of the O are curves.
        assert!(
            result
                .path
                .subpaths
                .iter()
                .flat_map(|s| &s.anchors)
                .any(|a| a.handle_out.is_some())
        );
    }

    #[test]
    fn text_that_is_only_spaces_is_an_empty_outline_and_nothing_is_missing() {
        let result = outlined(
            r##"{"id":"t","parent":"ab","index":"a0","type":"text","content":"   ","font_size":40,"fill":"#000000"}"##,
            "t",
        );
        assert!(result.path.subpaths.is_empty());
        assert_eq!(result.left_out, 0);
    }

    #[test]
    fn conics_and_quads_become_cubics_that_follow_them() {
        let mut builder = sk::PathBuilder::new();
        builder.move_to((0.0, 0.0));
        builder.quad_to((50.0, 100.0), (100.0, 0.0));
        builder.conic_to((150.0, -50.0), (200.0, 0.0), 0.5);
        builder.close();
        let path = builder.detach();
        let data = path_data(&path);
        let was = path.compute_tight_bounds();
        let now = pen(&data).path.compute_tight_bounds();
        for (a, b) in [
            (was.left, now.left),
            (was.right, now.right),
            (was.top, now.top),
            (was.bottom, now.bottom),
        ] {
            assert!((a - b).abs() < 1.0, "{was:?} against {now:?}");
        }
    }
}
