//! Arrowheads and other markers at the ends of open strokes.
//!
//! The renderer, hit testing, bounds and the Lottie export all need the
//! same shapes, so they are worked out here once, as plain numbers in the
//! coordinates of the path (pixels in the layer's space):
//!
//! - [`resolve`] gives the markers as [`Head`]s, and the path the stroke
//!   itself follows, which stops short of a marker that would otherwise
//!   show the square end of the stroke past its tip.
//! - The shortened path ("shaft") keeps every anchor, so a path that is
//!   animated keeps the same structure from frame to frame: anchors beyond
//!   the cut are folded onto the cut.

use crate::model::{Anchor, EndStyle, PathData, Subpath};

/// How many times the stroke width a marker is long (a circle: wide).
pub const HEAD_SCALE: f64 = 4.0;

/// Half the angle between the two lines of a line arrow, in degrees.
const ARROW_HALF_ANGLE: f64 = 35.0;

/// Steps a curve is cut into to measure it.
const STEPS: usize = 32;

/// One marker at the end of a path, as plain shapes.
#[derive(Debug, Clone, PartialEq)]
pub enum Head {
    /// A closed shape to fill with the stroke's paint.
    Polygon(Vec<[f64; 2]>),
    /// A disc to fill with the stroke's paint.
    Circle {
        /// Centre.
        center: [f64; 2],
        /// Radius.
        radius: f64,
    },
    /// An open line to stroke with the stroke's paint, at the stroke's
    /// width, with round ends and corners.
    Line(Vec<[f64; 2]>),
}

/// What the ends of a path's open subpaths turn into.
#[derive(Debug, Clone, PartialEq)]
pub struct Ends {
    /// The path the stroke follows: the path with each marked end pulled
    /// back so that it hides under its marker.
    pub shaft: PathData,
    /// The markers, in the order of the subpaths: the start's before the
    /// end's.
    pub heads: Vec<Head>,
}

/// How far the stroke is pulled back from the end point for a marker of
/// `style` on a stroke `width` wide.
pub fn setback(style: EndStyle, width: f64) -> f64 {
    let size = HEAD_SCALE * width;
    match style {
        EndStyle::None | EndStyle::LineArrow | EndStyle::ReversedTriangle => 0.0,
        // Halfway down the triangle it is as wide as the stroke twice over.
        EndStyle::TriangleArrow => size / 2.0,
        EndStyle::Circle | EndStyle::Square | EndStyle::Diamond => size / 4.0,
    }
}

/// The marker for `style` at `tip`, where the path runs out in direction
/// `out` (a unit vector pointing away from the path).
fn head(style: EndStyle, tip: [f64; 2], out: [f64; 2], width: f64) -> Option<Head> {
    let size = HEAD_SCALE * width;
    let across = [-out[1], out[0]];
    // `along` is measured outward from the tip, `side` to the left of it.
    let at = |along: f64, side: f64| {
        [
            tip[0] + out[0] * along + across[0] * side,
            tip[1] + out[1] * along + across[1] * side,
        ]
    };
    Some(match style {
        EndStyle::None => return None,
        EndStyle::LineArrow => {
            let angle = ARROW_HALF_ANGLE.to_radians();
            let (back, side) = (size * angle.cos(), size * angle.sin());
            Head::Line(vec![at(-back, side), tip, at(-back, -side)])
        }
        EndStyle::TriangleArrow => {
            Head::Polygon(vec![tip, at(-size, size / 2.0), at(-size, -size / 2.0)])
        }
        EndStyle::ReversedTriangle => Head::Polygon(vec![
            at(0.0, size / 2.0),
            at(-size, 0.0),
            at(0.0, -size / 2.0),
        ]),
        EndStyle::Circle => Head::Circle {
            center: tip,
            radius: size / 2.0,
        },
        EndStyle::Square => {
            let half = size * 0.4;
            Head::Polygon(vec![
                at(-half, -half),
                at(half, -half),
                at(half, half),
                at(-half, half),
            ])
        }
        EndStyle::Diamond => {
            let half = size / 2.0;
            Head::Polygon(vec![
                at(half, 0.0),
                at(0.0, half),
                at(-half, 0.0),
                at(0.0, -half),
            ])
        }
    })
}

/// The markers and the shortened path for `path` stroked `width` wide with
/// `start` and `end` styles, or `None` when there is nothing to add: no
/// style, no open subpath with two anchors, or a stroke that cannot be seen.
///
/// Closed subpaths and subpaths of a single anchor are left as they are. The
/// number of markers depends only on the styles and on how many subpaths
/// are open, never on where the anchors are.
pub fn resolve(path: &PathData, start: EndStyle, end: EndStyle, width: f64) -> Option<Ends> {
    if (start == EndStyle::None && end == EndStyle::None) || !(width.is_finite() && width > 0.0) {
        return None;
    }
    let mut heads = Vec::new();
    let subpaths = path
        .subpaths
        .iter()
        .map(|subpath| {
            if subpath.closed || subpath.anchors.len() < 2 {
                return subpath.clone();
            }
            let curve = Curve::of(subpath);
            // A path that goes nowhere points to the right, so that the
            // markers of a line being drawn out from nothing are there from
            // the first frame and keep their number.
            let from = curve.start_direction().unwrap_or([1.0, 0.0]);
            let to = curve.end_direction().unwrap_or([1.0, 0.0]);
            let first = subpath.anchors[0].point;
            let last = subpath.anchors[subpath.anchors.len() - 1].point;
            heads.extend(head(start, first, [-from[0], -from[1]], width));
            heads.extend(head(end, last, to, width));
            curve.shortened(setback(start, width), setback(end, width), subpath)
        })
        .collect();
    (!heads.is_empty()).then_some(Ends {
        shaft: PathData {
            subpaths,
            fill_rule: path.fill_rule,
        },
        heads,
    })
}

/// One piece of a path: a cubic curve, which is a straight line when
/// `straight`.
#[derive(Debug, Clone, Copy)]
struct Piece {
    points: [[f64; 2]; 4],
    straight: bool,
}

impl Piece {
    fn at(&self, t: f64) -> [f64; 2] {
        let [p0, p1, p2, p3] = self.points;
        let u = 1.0 - t;
        let weights = [u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t];
        let mix = |axis: usize| {
            p0[axis] * weights[0]
                + p1[axis] * weights[1]
                + p2[axis] * weights[2]
                + p3[axis] * weights[3]
        };
        [mix(0), mix(1)]
    }

    /// The part of the piece between `from` and `to`, each from 0 to 1.
    fn between(&self, from: f64, to: f64) -> Piece {
        let split = |points: [[f64; 2]; 4], t: f64| {
            let lerp =
                |a: [f64; 2], b: [f64; 2]| [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t];
            let [p0, p1, p2, p3] = points;
            let (a, b, c) = (lerp(p0, p1), lerp(p1, p2), lerp(p2, p3));
            let (d, e) = (lerp(a, b), lerp(b, c));
            let f = lerp(d, e);
            ([p0, a, d, f], [f, e, c, p3])
        };
        // Cut at `to` first, then cut what is left at `from`'s share of it.
        let (head, _) = split(self.points, to);
        let points = if to > 0.0 {
            split(head, (from / to).clamp(0.0, 1.0)).1
        } else {
            head
        };
        Piece {
            points,
            straight: self.straight,
        }
    }

    /// The direction of travel at the start, if it has one.
    fn start_direction(&self) -> Option<[f64; 2]> {
        let [p0, p1, p2, p3] = self.points;
        [p1, p2, p3]
            .into_iter()
            .find_map(|p| unit([p[0] - p0[0], p[1] - p0[1]]))
    }

    /// The direction of travel at the end, if it has one.
    fn end_direction(&self) -> Option<[f64; 2]> {
        let [p0, p1, p2, p3] = self.points;
        [p2, p1, p0]
            .into_iter()
            .find_map(|p| unit([p3[0] - p[0], p3[1] - p[1]]))
    }
}

fn unit(v: [f64; 2]) -> Option<[f64; 2]> {
    let length = v[0].hypot(v[1]);
    (length > 1e-9).then(|| [v[0] / length, v[1] / length])
}

/// An open subpath as pieces, with the length along it measured.
struct Curve {
    pieces: Vec<Piece>,
    /// For each piece, the distance at the end of each of its steps from
    /// the start of the whole curve.
    marks: Vec<Vec<f64>>,
}

impl Curve {
    fn of(subpath: &Subpath) -> Curve {
        let pieces: Vec<Piece> = subpath
            .anchors
            .windows(2)
            .map(|pair| {
                let (from, to) = (&pair[0], &pair[1]);
                let straight = from.handle_out.is_none() && to.handle_in.is_none();
                // Handles a third of the way along make the curve of a
                // straight piece run at an even pace, so a share of its
                // parameter is the same share of its length.
                let third = |axis: usize, nth: f64| {
                    from.point[axis] + (to.point[axis] - from.point[axis]) * nth / 3.0
                };
                let (c1, c2) = if straight {
                    (
                        [third(0, 1.0), third(1, 1.0)],
                        [third(0, 2.0), third(1, 2.0)],
                    )
                } else {
                    (
                        from.handle_out.unwrap_or(from.point),
                        to.handle_in.unwrap_or(to.point),
                    )
                };
                Piece {
                    points: [from.point, c1, c2, to.point],
                    straight,
                }
            })
            .collect();
        let mut travelled = 0.0;
        let marks = pieces
            .iter()
            .map(|piece| {
                let steps = if piece.straight { 1 } else { STEPS };
                let mut before = piece.points[0];
                (1..=steps)
                    .map(|step| {
                        let now = piece.at(step as f64 / steps as f64);
                        travelled += (now[0] - before[0]).hypot(now[1] - before[1]);
                        before = now;
                        travelled
                    })
                    .collect()
            })
            .collect();
        Curve { pieces, marks }
    }

    fn length(&self) -> f64 {
        self.marks
            .last()
            .and_then(|marks| marks.last())
            .copied()
            .unwrap_or(0.0)
    }

    /// The direction the path leaves its first anchor in.
    fn start_direction(&self) -> Option<[f64; 2]> {
        self.pieces.iter().find_map(Piece::start_direction)
    }

    /// The direction the path arrives at its last anchor in.
    fn end_direction(&self) -> Option<[f64; 2]> {
        self.pieces.iter().rev().find_map(Piece::end_direction)
    }

    /// Where `distance` along the curve is: the piece, and how far along
    /// the piece from 0 to 1.
    fn locate(&self, distance: f64) -> (usize, f64) {
        let mut before = 0.0;
        for (index, marks) in self.marks.iter().enumerate() {
            let steps = marks.len();
            for (step, mark) in marks.iter().enumerate() {
                if distance <= *mark || (index + 1 == self.marks.len() && step + 1 == steps) {
                    let span = mark - before;
                    let share = if span > 0.0 {
                        ((distance - before) / span).clamp(0.0, 1.0)
                    } else {
                        1.0
                    };
                    return (index, (step as f64 + share) / steps as f64);
                }
                before = *mark;
            }
        }
        (0, 0.0)
    }

    /// The subpath with `at_start` taken off its start and `at_end` off its
    /// end. Keeps every anchor: those beyond the cuts sit on them.
    fn shortened(&self, at_start: f64, at_end: f64, original: &Subpath) -> Subpath {
        if at_start == 0.0 && at_end == 0.0 {
            return original.clone();
        }
        let length = self.length();
        // Over-long markers meet in the middle, leaving no shaft at all.
        let scale = if at_start + at_end > length {
            length / (at_start + at_end)
        } else {
            1.0
        };
        let (from, to) = (at_start * scale, length - at_end * scale);
        let ((first, t_from), (last, t_to)) = (self.locate(from), self.locate(to));
        let cut_from = self.pieces[first].at(t_from);
        let cut_to = self.pieces[last].at(t_to);

        let kept: Vec<Piece> = self
            .pieces
            .iter()
            .enumerate()
            .map(|(index, piece)| {
                let folded = |at: [f64; 2]| Piece {
                    points: [at; 4],
                    straight: true,
                };
                if index < first {
                    folded(cut_from)
                } else if index > last {
                    folded(cut_to)
                } else {
                    let lo = if index == first { t_from } else { 0.0 };
                    let hi = if index == last { t_to } else { 1.0 };
                    piece.between(lo.min(hi), hi)
                }
            })
            .collect();

        let mut anchors = Vec::with_capacity(kept.len() + 1);
        anchors.push(Anchor {
            point: kept[0].points[0],
            handle_in: None,
            handle_out: (!kept[0].straight).then_some(kept[0].points[1]),
        });
        for (index, piece) in kept.iter().enumerate() {
            let next = kept.get(index + 1);
            anchors.push(Anchor {
                point: piece.points[3],
                handle_in: (!piece.straight).then_some(piece.points[2]),
                handle_out: next
                    .filter(|next| !next.straight)
                    .map(|next| next.points[1]),
            });
        }
        Subpath {
            anchors,
            closed: false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(from: [f64; 2], to: [f64; 2]) -> PathData {
        PathData {
            subpaths: vec![Subpath {
                anchors: vec![
                    Anchor::corner(from[0], from[1]),
                    Anchor::corner(to[0], to[1]),
                ],
                closed: false,
            }],
            ..PathData::default()
        }
    }

    fn near(a: [f64; 2], b: [f64; 2]) -> bool {
        (a[0] - b[0]).abs() < 1e-6 && (a[1] - b[1]).abs() < 1e-6
    }

    fn length_of(path: &PathData) -> f64 {
        Curve::of(&path.subpaths[0]).length()
    }

    #[test]
    fn nothing_to_add_means_nothing() {
        let path = line([0.0, 0.0], [100.0, 0.0]);
        assert!(resolve(&path, EndStyle::None, EndStyle::None, 2.0).is_none());
        assert!(resolve(&path, EndStyle::None, EndStyle::TriangleArrow, 0.0).is_none());
        let closed = PathData::polygon(&[[0.0, 0.0], [10.0, 0.0], [10.0, 10.0]]);
        assert!(resolve(&closed, EndStyle::Circle, EndStyle::Circle, 2.0).is_none());
        let single = PathData {
            subpaths: vec![Subpath {
                anchors: vec![Anchor::corner(5.0, 5.0)],
                closed: false,
            }],
            ..PathData::default()
        };
        assert!(resolve(&single, EndStyle::Circle, EndStyle::Circle, 2.0).is_none());
    }

    #[test]
    fn a_line_with_no_length_keeps_its_markers() {
        // So that a line that grows from nothing has them in every frame.
        let dot = line([5.0, 5.0], [5.0, 5.0]);
        let ends = resolve(&dot, EndStyle::Circle, EndStyle::TriangleArrow, 2.0).unwrap();
        assert_eq!(ends.heads.len(), 2);
        assert_eq!(ends.shaft.subpaths[0].anchors.len(), 2);
    }

    #[test]
    fn a_triangle_arrow_has_its_tip_on_the_end_and_pulls_the_stroke_back() {
        let path = line([0.0, 0.0], [100.0, 0.0]);
        let ends = resolve(&path, EndStyle::None, EndStyle::TriangleArrow, 2.0).unwrap();
        // Size is four times the width: 8 long and 8 wide.
        let Head::Polygon(points) = &ends.heads[0] else {
            panic!("a triangle is a polygon");
        };
        assert!(near(points[0], [100.0, 0.0]));
        assert!(near(points[1], [92.0, 4.0]));
        assert!(near(points[2], [92.0, -4.0]));
        let anchors = &ends.shaft.subpaths[0].anchors;
        assert_eq!(anchors.len(), 2, "no anchor is lost");
        assert!(near(anchors[0].point, [0.0, 0.0]));
        assert!(near(anchors[1].point, [96.0, 0.0]));
    }

    #[test]
    fn the_start_points_the_other_way() {
        let path = line([10.0, 10.0], [10.0, 110.0]);
        let ends = resolve(&path, EndStyle::ReversedTriangle, EndStyle::None, 1.0).unwrap();
        // Going down, so the start's outward direction is up: the flat side
        // of the reversed triangle is at the start point, its point below.
        let Head::Polygon(points) = &ends.heads[0] else {
            panic!("a triangle is a polygon");
        };
        assert!(points.iter().any(|p| near(*p, [10.0, 14.0])), "{points:?}");
        assert_eq!(
            points.iter().filter(|p| (p[1] - 10.0).abs() < 1e-6).count(),
            2
        );
        // A reversed triangle hides nothing: the stroke is not pulled back.
        assert_eq!(ends.shaft, path);
    }

    #[test]
    fn every_style_has_the_shape_it_is_named_for() {
        let path = line([0.0, 0.0], [100.0, 0.0]);
        let head_of = |style| resolve(&path, EndStyle::None, style, 2.0).unwrap().heads;
        let Head::Line(arms) = &head_of(EndStyle::LineArrow)[0] else {
            panic!("a line arrow is a line");
        };
        assert_eq!(arms.len(), 3);
        assert!(near(arms[1], [100.0, 0.0]), "the tip is on the end");
        assert!(
            (arms[0][1] + arms[2][1]).abs() < 1e-9,
            "the arms are mirrored"
        );
        assert!(arms[0][0] < 100.0);
        assert_eq!(
            head_of(EndStyle::Circle),
            [Head::Circle {
                center: [100.0, 0.0],
                radius: 4.0
            }]
        );
        let Head::Polygon(square) = &head_of(EndStyle::Square)[0] else {
            panic!("a square is a polygon");
        };
        assert_eq!(square.len(), 4);
        assert!(near(square[0], [96.8, -3.2]) && near(square[2], [103.2, 3.2]));
        let Head::Polygon(diamond) = &head_of(EndStyle::Diamond)[0] else {
            panic!("a diamond is a polygon");
        };
        assert!(near(diamond[0], [104.0, 0.0]) && near(diamond[2], [96.0, 0.0]));
    }

    #[test]
    fn a_curve_is_cut_at_the_right_distance_and_keeps_its_anchors() {
        let curved = PathData {
            subpaths: vec![Subpath {
                anchors: vec![
                    Anchor::smooth([0.0, 0.0], [0.0, 0.0], [0.0, 60.0]),
                    Anchor::smooth([100.0, 100.0], [40.0, 100.0], [100.0, 100.0]),
                    Anchor::corner(200.0, 100.0),
                ],
                closed: false,
            }],
            ..PathData::default()
        };
        let before = length_of(&curved);
        let ends = resolve(&curved, EndStyle::Circle, EndStyle::TriangleArrow, 4.0).unwrap();
        let after = length_of(&ends.shaft);
        // Markers are 16 across at this width: the circle takes a quarter
        // of that off the start and the triangle half off the end.
        let expected = before - 4.0 - 8.0;
        assert!((after - expected).abs() < 0.1, "{after} vs {expected}");
        assert_eq!(ends.shaft.subpaths[0].anchors.len(), 3);
        assert_eq!(ends.heads.len(), 2);
    }

    #[test]
    fn markers_longer_than_the_path_leave_no_stroke_and_no_stray_anchors() {
        let path = line([0.0, 0.0], [10.0, 0.0]);
        let ends = resolve(&path, EndStyle::TriangleArrow, EndStyle::TriangleArrow, 4.0).unwrap();
        assert!(length_of(&ends.shaft) < 1e-6);
        assert_eq!(ends.shaft.subpaths[0].anchors.len(), 2);
        assert_eq!(ends.heads.len(), 2);
    }

    #[test]
    fn anchors_past_a_cut_fold_onto_it() {
        // The last piece is shorter than the cut, so the cut falls in the
        // piece before it and the last anchor sits on the cut.
        let path = PathData {
            subpaths: vec![Subpath {
                anchors: vec![
                    Anchor::corner(0.0, 0.0),
                    Anchor::corner(100.0, 0.0),
                    Anchor::corner(104.0, 0.0),
                ],
                closed: false,
            }],
            ..PathData::default()
        };
        let ends = resolve(&path, EndStyle::None, EndStyle::TriangleArrow, 2.0).unwrap();
        let anchors = &ends.shaft.subpaths[0].anchors;
        assert_eq!(anchors.len(), 3);
        assert!(near(anchors[1].point, [100.0, 0.0]));
        assert!(
            near(anchors[2].point, [100.0, 0.0]),
            "{:?}",
            anchors[2].point
        );
    }

    #[test]
    fn closed_subpaths_beside_open_ones_stay_as_they_are() {
        let mut path = line([0.0, 0.0], [50.0, 0.0]);
        let square = PathData::polygon(&[[0.0, 10.0], [10.0, 10.0], [10.0, 20.0]]);
        path.subpaths.push(square.subpaths[0].clone());
        let ends = resolve(&path, EndStyle::None, EndStyle::Circle, 2.0).unwrap();
        assert_eq!(ends.shaft.subpaths[1], square.subpaths[0]);
        assert_eq!(ends.heads.len(), 1);
    }
}
