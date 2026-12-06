//! Strokes: an outline drawn along the edge of a shape, centred on it,
//! inside it or outside it.
//!
//! Skia only strokes centred on a path. A stroke inside the edge is drawn
//! twice as wide and clipped to the inside of the shape, so only its inner
//! half is left; a stroke outside is clipped to the outside instead. A path
//! that is not closed has no inside, so its stroke is always centred. In a
//! path with closed and open pieces, each piece is stroked as its kind
//! asks.
//!
//! The ends of an open path can carry a marker, an arrowhead or the like.
//! The stroke, which stops short under the marker, and the marker are
//! joined into one shape and filled once, so a see-through stroke is not
//! darker where they meet.

use moshionly_core::ends::Head;
use moshionly_core::model::{StrokeCap, StrokeJoin, StrokePosition};
use moshionly_core::scene::SceneStroke;
use skia_safe as sk;

use super::geometry::Outline;
use super::paint;

/// How far a mitred corner may reach, as a multiple of half the stroke
/// width, before it is cut off square. 4 keeps corners sharp down to about
/// 29 degrees and stops thin spikes on sharper ones.
pub(crate) const MITER_LIMIT: f32 = 4.0;

/// A Skia paint for `stroke` at the width Skia should draw it with, or
/// `None` when there is nothing to see.
///
/// `opacity` (0 to 1) fades the stroke. The width is doubled for strokes
/// that will be clipped to one side of their edge.
pub(crate) fn paint(stroke: &SceneStroke, closed: bool, opacity: f32) -> Option<sk::Paint> {
    if !(stroke.width.is_finite() && stroke.width > 0.0) {
        return None;
    }
    let mut paint = paint::fill(&stroke.paint, opacity)?;
    let width = match side(stroke, closed) {
        Some(_) => stroke.width * 2.0,
        None => stroke.width,
    };
    paint.set_style(sk::PaintStyle::Stroke);
    paint.set_stroke_width(width as f32);
    paint.set_stroke_miter(MITER_LIMIT);
    paint.set_stroke_cap(match stroke.cap {
        StrokeCap::Butt => sk::PaintCap::Butt,
        StrokeCap::Round => sk::PaintCap::Round,
        StrokeCap::Square => sk::PaintCap::Square,
    });
    paint.set_stroke_join(match stroke.join {
        StrokeJoin::Miter => sk::PaintJoin::Miter,
        StrokeJoin::Round => sk::PaintJoin::Round,
        StrokeJoin::Bevel => sk::PaintJoin::Bevel,
    });
    Some(paint)
}

/// The clip that keeps one side of a doubled stroke, or `None` for a
/// stroke drawn centred: `Intersect` keeps the inside, `Difference` the
/// outside.
pub(crate) fn side(stroke: &SceneStroke, closed: bool) -> Option<sk::ClipOp> {
    match stroke.position {
        _ if !closed => None,
        StrokePosition::Center => None,
        StrokePosition::Inside => Some(sk::ClipOp::Intersect),
        StrokePosition::Outside => Some(sk::ClipOp::Difference),
    }
}

/// Strokes `outline` on `canvas`, faded by `opacity`.
pub(crate) fn draw(canvas: &sk::Canvas, outline: &Outline, stroke: &SceneStroke, opacity: f32) {
    if outline.marked.is_some() || (outline.split.is_some() && side(stroke, true).is_some()) {
        // The closed pieces are stroked on one side and the open ones
        // centred, or the stroke has markers. Filling the area it all
        // covers draws it in one go, so a see-through stroke is not doubled
        // where the parts overlap.
        if let (Some(area), Some(paint)) =
            (area(outline, stroke), paint::fill(&stroke.paint, opacity))
        {
            canvas.draw_path(&area, &paint);
        }
        return;
    }
    let Some(paint) = paint(stroke, outline.closed, opacity) else {
        return;
    };
    match side(stroke, outline.closed) {
        None => {
            canvas.draw_path(&outline.path, &paint);
        }
        Some(op) => {
            canvas.save();
            canvas.clip_path(&outline.path, op, true);
            canvas.draw_path(&outline.path, &paint);
            canvas.restore();
        }
    }
}

/// The area a stroke covers, as a filled path in the outline's
/// coordinates. Hit testing and bounds use it, so a stroke is found and
/// measured where it is drawn.
pub(crate) fn area(outline: &Outline, stroke: &SceneStroke) -> Option<sk::Path> {
    let (shaft, heads) = match &outline.marked {
        Some(marked) => (&marked.shaft, marked.heads.as_slice()),
        None => (outline, [].as_slice()),
    };
    shaft
        .parts()
        .filter_map(|part| part_area(part, stroke))
        .chain(heads.iter().map(|head| head_area(head, stroke)))
        .reduce(|all, one| all.op(&one, sk::PathOp::Union).unwrap_or(all))
}

/// The area a marker covers.
fn head_area(head: &Head, stroke: &SceneStroke) -> sk::Path {
    let point = |p: &[f64; 2]| sk::Point::new(p[0] as f32, p[1] as f32);
    match head {
        Head::Polygon(points) => {
            let points: Vec<sk::Point> = points.iter().map(point).collect();
            sk::Path::polygon(&points, true, sk::PathFillType::Winding, None)
        }
        Head::Circle { center, radius } => sk::Path::circle(point(center), *radius as f32, None),
        Head::Line(points) => {
            let points: Vec<sk::Point> = points.iter().map(point).collect();
            let line = sk::Path::polygon(&points, false, sk::PathFillType::Winding, None);
            let mut paint = sk::Paint::default();
            paint.set_style(sk::PaintStyle::Stroke);
            paint.set_stroke_width(stroke.width as f32);
            paint.set_stroke_cap(sk::PaintCap::Round);
            paint.set_stroke_join(sk::PaintJoin::Round);
            let mut builder = sk::PathBuilder::new();
            if sk::path_utils::fill_path_with_paint(&line, &paint, &mut builder, None, None) {
                builder.detach()
            } else {
                sk::Path::default()
            }
        }
    }
}

/// The box around the markers of `outline`, `None` when it has none. A
/// marker's lines are as wide as the stroke, so the box takes half of that
/// on every side.
pub(crate) fn heads_bounds(outline: &Outline, stroke: &SceneStroke) -> Option<sk::Rect> {
    let marked = outline.marked.as_ref()?;
    let half = (stroke.width.max(0.0) / 2.0) as f32;
    marked
        .heads
        .iter()
        .map(|head| *head_area(head, stroke).bounds())
        .map(|bounds| bounds.with_outset((half, half)))
        .reduce(|all, one| {
            sk::Rect::new(
                all.left.min(one.left),
                all.top.min(one.top),
                all.right.max(one.right),
                all.bottom.max(one.bottom),
            )
        })
}

/// The area a stroke covers along an outline whose pieces are all of one
/// kind.
fn part_area(outline: &Outline, stroke: &SceneStroke) -> Option<sk::Path> {
    let paint = paint(stroke, outline.closed, 1.0)?;
    let mut builder = sk::PathBuilder::new();
    if !sk::path_utils::fill_path_with_paint(&outline.path, &paint, &mut builder, None, None) {
        return None;
    }
    let widened = builder.detach();
    Some(match side(stroke, outline.closed) {
        None => widened,
        Some(op) => {
            let keep = match op {
                sk::ClipOp::Intersect => sk::PathOp::Intersect,
                _ => sk::PathOp::Difference,
            };
            widened.op(&outline.path, keep).unwrap_or(widened)
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::draw::geometry;
    use moshionly_core::Color;
    use moshionly_core::model::{Anchor, EndStyle, FillRule, PathData, Subpath};
    use moshionly_core::scene::ScenePaint;

    fn stroke(width: f64, position: StrokePosition) -> SceneStroke {
        SceneStroke {
            paint: ScenePaint::solid(Color::BLACK),
            width,
            position,
            cap: StrokeCap::Butt,
            join: StrokeJoin::Miter,
            start_style: EndStyle::None,
            end_style: EndStyle::None,
        }
    }

    fn square() -> Outline {
        Outline::new(geometry::rect(40.0, 40.0, &[0.0; 4]), true)
    }

    /// The square of [`square`] as a pen path, with an open line under it.
    fn square_and_line() -> Outline {
        let outline = geometry::pen(&PathData {
            subpaths: vec![
                Subpath {
                    anchors: vec![
                        Anchor::corner(0.0, 0.0),
                        Anchor::corner(40.0, 0.0),
                        Anchor::corner(40.0, 40.0),
                        Anchor::corner(0.0, 40.0),
                    ],
                    closed: true,
                },
                Subpath {
                    anchors: vec![Anchor::corner(0.0, 46.0), Anchor::corner(40.0, 46.0)],
                    closed: false,
                },
            ],
            fill_rule: FillRule::NonZero,
        });
        assert!(outline.split.is_some());
        outline
    }

    /// Strokes the outline, offset by 10 so outside strokes fit, and reads
    /// back the alpha along the middle row.
    fn alpha_row(outline: &Outline, stroke: &SceneStroke) -> Vec<u8> {
        let mut surface = sk::surfaces::raster_n32_premul((60, 60)).unwrap();
        let canvas = surface.canvas();
        canvas.translate((10.0, 10.0));
        draw(canvas, outline, stroke, 1.0);
        let image = surface.image_snapshot();
        let pixmap = image.peek_pixels().unwrap();
        (0..60).map(|x| pixmap.get_color((x, 30)).a()).collect()
    }

    #[test]
    fn strokes_sit_on_the_side_of_the_edge_they_ask_for() {
        // The square's left edge is at x = 10 on the surface; the stroke is
        // 4 wide.
        let centre = alpha_row(&square(), &stroke(4.0, StrokePosition::Center));
        assert_eq!(&centre[7..14], [0, 255, 255, 255, 255, 0, 0]);

        let inside = alpha_row(&square(), &stroke(4.0, StrokePosition::Inside));
        assert_eq!(&inside[7..16], [0, 0, 0, 255, 255, 255, 255, 0, 0]);
        assert_eq!(&inside[44..51], [0, 0, 255, 255, 255, 255, 0]);

        let outside = alpha_row(&square(), &stroke(4.0, StrokePosition::Outside));
        assert_eq!(&outside[5..12], [0, 255, 255, 255, 255, 0, 0]);
        assert_eq!(outside[30], 0, "the middle stays empty");
    }

    /// A horizontal line at y = 20 from `from` to `to`, not closed.
    fn open_line(from: f64, to: f64) -> Outline {
        geometry::pen(&PathData {
            subpaths: vec![Subpath {
                anchors: vec![Anchor::corner(from, 20.0), Anchor::corner(to, 20.0)],
                closed: false,
            }],
            fill_rule: FillRule::NonZero,
        })
    }

    #[test]
    fn open_paths_are_stroked_on_their_line() {
        let line = open_line(0.0, 40.0);
        assert!(!line.closed);
        // Asked to be inside, a line that has no inside is centred.
        let mut surface = sk::surfaces::raster_n32_premul((60, 60)).unwrap();
        draw(
            surface.canvas(),
            &line,
            &stroke(4.0, StrokePosition::Inside),
            1.0,
        );
        let image = surface.image_snapshot();
        let pixmap = image.peek_pixels().unwrap();
        let column: Vec<u8> = (16..24).map(|y| pixmap.get_color((20, y)).a()).collect();
        assert_eq!(column, [0, 0, 255, 255, 255, 255, 0, 0]);
    }

    #[test]
    fn closed_pieces_keep_their_side_next_to_open_ones() {
        // The same rows as for the square alone.
        let inside = alpha_row(&square_and_line(), &stroke(4.0, StrokePosition::Inside));
        assert_eq!(&inside[7..16], [0, 0, 0, 255, 255, 255, 255, 0, 0]);
        assert_eq!(&inside[44..51], [0, 0, 255, 255, 255, 255, 0]);
        let outside = alpha_row(&square_and_line(), &stroke(4.0, StrokePosition::Outside));
        assert_eq!(&outside[5..12], [0, 255, 255, 255, 255, 0, 0]);
        assert_eq!(outside[30], 0, "the middle stays empty");

        // The open line is stroked centred on it, and the area says so.
        let area = area(&square_and_line(), &stroke(4.0, StrokePosition::Inside)).unwrap();
        assert!(area.contains((2.0, 20.0)));
        assert!(!area.contains((-1.0, 20.0)));
        assert!(area.contains((20.0, 45.0)) && area.contains((20.0, 47.0)));
        assert!(!area.contains((20.0, 49.0)));
    }

    #[test]
    fn caps_and_joins_change_the_ends_and_corners() {
        let line = open_line(10.0, 50.0);
        let reach = |cap| {
            let mut stroke = stroke(10.0, StrokePosition::Center);
            stroke.cap = cap;
            area(&line, &stroke).unwrap().compute_tight_bounds().left
        };
        assert_eq!(reach(StrokeCap::Butt), 10.0);
        assert_eq!(reach(StrokeCap::Square), 5.0);
        assert!((reach(StrokeCap::Round) - 5.0).abs() < 0.1);

        // A mitred corner reaches the corner of the widened square; a
        // bevelled one cuts it off.
        let corner = |join| {
            let mut stroke = stroke(10.0, StrokePosition::Center);
            stroke.join = join;
            area(&square(), &stroke).unwrap().contains((-4.5, -4.5))
        };
        assert!(corner(StrokeJoin::Miter));
        assert!(!corner(StrokeJoin::Bevel));
        assert!(!corner(StrokeJoin::Round));
    }

    #[test]
    fn stroke_areas_follow_the_position() {
        let inside = area(&square(), &stroke(4.0, StrokePosition::Inside)).unwrap();
        assert!(inside.contains((2.0, 20.0)));
        assert!(!inside.contains((-1.0, 20.0)));
        assert!(!inside.contains((6.0, 20.0)));
        let outside = area(&square(), &stroke(4.0, StrokePosition::Outside)).unwrap();
        assert!(outside.contains((-2.0, 20.0)));
        assert!(!outside.contains((1.0, 20.0)));
        assert!(area(&square(), &stroke(0.0, StrokePosition::Center)).is_none());
        assert!(area(&square(), &stroke(f64::NAN, StrokePosition::Center)).is_none());
    }

    /// The stroke with `end` at the end of the line from 0 to 40 at y 20,
    /// and its outline with the markers.
    fn marked_line(width: f64, end: EndStyle) -> (Outline, SceneStroke) {
        use moshionly_core::ends;
        let path = PathData {
            subpaths: vec![Subpath {
                anchors: vec![Anchor::corner(0.0, 20.0), Anchor::corner(40.0, 20.0)],
                closed: false,
            }],
            fill_rule: FillRule::NonZero,
        };
        let mut line = geometry::pen(&path);
        let mut stroke = stroke(width, StrokePosition::Center);
        stroke.end_style = end;
        let marks = ends::resolve(&path, stroke.start_style, end, width).unwrap();
        line.marked = Some(Box::new(geometry::Marked {
            shaft: geometry::pen(&marks.shaft),
            heads: marks.heads,
        }));
        (line, stroke)
    }

    #[test]
    fn a_triangle_arrow_widens_the_end_and_the_stroke_stops_under_it() {
        // 2 wide: the head is 8 long and 8 wide, tip on the end at x = 40.
        let (line, stroke) = marked_line(2.0, EndStyle::TriangleArrow);
        let area = area(&line, &stroke).unwrap();
        assert!(area.contains((20.0, 20.0)), "the stroke");
        assert!(area.contains((34.0, 23.0)), "a wing of the head");
        assert!(!area.contains((41.0, 20.0)), "nothing past the tip");
        // The stroke's square end does not show past the tip of the head: a
        // pixel beside the tip, where the stroke would still be.
        assert!(!area.contains((39.5, 20.9)));
        // Without the style the same line has no wing.
        let plain = area_of_plain();
        assert!(!plain.contains((34.0, 23.0)));
    }

    fn area_of_plain() -> sk::Path {
        let line = open_line(0.0, 40.0);
        area(&line, &stroke(2.0, StrokePosition::Center)).unwrap()
    }

    #[test]
    fn every_marker_draws_something_beside_the_stroke() {
        // Pixels well clear of the 4 wide band the plain stroke covers.
        let beside = |line: &Outline, stroke: &SceneStroke| {
            let mut surface = sk::surfaces::raster_n32_premul((60, 60)).unwrap();
            draw(surface.canvas(), line, stroke, 1.0);
            let image = surface.image_snapshot();
            let pixmap = image.peek_pixels().unwrap();
            (0..60)
                .flat_map(|x| (0..60).map(move |y| (x, y)))
                .filter(|(_, y)| (*y - 20i32).abs() > 3)
                .filter(|(x, y)| pixmap.get_color((*x, *y)).a() > 128)
                .count()
        };
        let plain = open_line(0.0, 40.0);
        assert_eq!(beside(&plain, &stroke(4.0, StrokePosition::Center)), 0);
        for style in EndStyle::ALL.into_iter().skip(1) {
            let (line, stroke) = marked_line(4.0, style);
            let count = beside(&line, &stroke);
            assert!(count > 20, "{style:?} draws {count} pixels beside the line");
        }
    }

    #[test]
    fn a_see_through_stroke_is_even_where_the_marker_meets_it() {
        let (line, mut stroke) = marked_line(6.0, EndStyle::TriangleArrow);
        stroke.paint = ScenePaint::solid(Color::rgba(0, 0, 0, 128));
        let mut surface = sk::surfaces::raster_n32_premul((60, 60)).unwrap();
        draw(surface.canvas(), &line, &stroke, 1.0);
        let image = surface.image_snapshot();
        let pixmap = image.peek_pixels().unwrap();
        // Along the middle of the line, from the plain stroke into the head,
        // the alpha does not go up where the two overlap.
        let alphas: Vec<u8> = (4..38).map(|x| pixmap.get_color((x, 20)).a()).collect();
        assert!(
            alphas.iter().all(|a| (*a as i32 - 128).abs() <= 1),
            "{alphas:?}"
        );
    }

    #[test]
    fn markers_are_found_and_measured_with_the_stroke() {
        let (line, stroke) = marked_line(2.0, EndStyle::Circle);
        let bounds = heads_bounds(&line, &stroke).unwrap();
        // A circle 8 across centred on the end, and a hair for the edge.
        assert!(bounds.right >= 44.0 && bounds.top <= 16.0 && bounds.bottom >= 24.0);
        let plain = open_line(0.0, 40.0);
        assert!(heads_bounds(&plain, &stroke).is_none());
    }
}
