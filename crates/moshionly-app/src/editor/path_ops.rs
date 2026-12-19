//! Editing a path's points: what can be done to the anchors of a
//! [`PathData`], as plain numbers.
//!
//! Everything here works on one path in one coordinate space, whatever its
//! unit (the pixels of a layer's box, or the canvas), and knows nothing of
//! layers, the pointer or undo. [`points`](super::points) turns what a person
//! does on the canvas into these operations and writes the result back.
//!
//! A point is named by its subpath and its place in it ([`PointRef`]). The
//! segment between two anchors is numbered by the anchor it leaves: segment
//! `i` runs from anchor `i` to anchor `i + 1`, and in a closed subpath the
//! last segment runs back to the first.

use std::collections::BTreeSet;

use moshionly_core::model::{Anchor, PathData, Subpath};

/// A position as `[x, y]`, the way a path file writes it.
pub type Pt = [f64; 2];

/// How many steps a curve is cut into to find the nearest point on it.
const SAMPLES: usize = 32;

/// How far apart two directions may be, as the sine of the angle between
/// them, to count as one line: about a degree.
const STRAIGHT: f64 = 0.02;

/// A point of a path: which subpath it is in, and which anchor.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PointRef {
    /// The subpath's place in the path.
    pub subpath: usize,
    /// The anchor's place in the subpath.
    pub anchor: usize,
}

impl PointRef {
    /// Anchor `anchor` of subpath `subpath`.
    pub const fn new(subpath: usize, anchor: usize) -> Self {
        Self { subpath, anchor }
    }
}

/// Which of an anchor's two handles.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    /// The handle shaping the curve that arrives at the anchor.
    In,
    /// The handle shaping the curve that leaves the anchor.
    Out,
}

impl Side {
    /// The other handle.
    pub fn opposite(self) -> Self {
        match self {
            Self::In => Self::Out,
            Self::Out => Self::In,
        }
    }
}

fn sub(a: Pt, b: Pt) -> Pt {
    [a[0] - b[0], a[1] - b[1]]
}

fn add(a: Pt, b: Pt) -> Pt {
    [a[0] + b[0], a[1] + b[1]]
}

fn scale(v: Pt, k: f64) -> Pt {
    [v[0] * k, v[1] * k]
}

fn length(v: Pt) -> f64 {
    v[0].hypot(v[1])
}

fn dist(a: Pt, b: Pt) -> f64 {
    length(sub(a, b))
}

fn lerp(a: Pt, b: Pt, t: f64) -> Pt {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]
}

/// `handle`, or `None` when it sits on its anchor, which is how a path
/// says "no handle".
fn handle_or_none(handle: Pt, anchor: Pt) -> Option<Pt> {
    (dist(handle, anchor) > 1e-9).then_some(handle)
}

/// The handle of `anchor` on `side`.
pub fn handle(anchor: &Anchor, side: Side) -> Option<Pt> {
    match side {
        Side::In => anchor.handle_in,
        Side::Out => anchor.handle_out,
    }
}

fn set_handle(anchor: &mut Anchor, side: Side, to: Option<Pt>) {
    match side {
        Side::In => anchor.handle_in = to,
        Side::Out => anchor.handle_out = to,
    }
}

/// The anchor `at` names, when it is there.
pub fn anchor_at(path: &PathData, at: PointRef) -> Option<&Anchor> {
    path.subpaths.get(at.subpath)?.anchors.get(at.anchor)
}

/// Every point of the path, in order.
pub fn points_of(path: &PathData) -> impl Iterator<Item = PointRef> + '_ {
    path.subpaths.iter().enumerate().flat_map(|(subpath, sub)| {
        (0..sub.anchors.len()).map(move |anchor| PointRef::new(subpath, anchor))
    })
}

/// How many segments a subpath has: one fewer than its anchors, or as many
/// as its anchors when it is closed.
pub fn segment_count(subpath: &Subpath) -> usize {
    let anchors = subpath.anchors.len();
    match anchors {
        0 | 1 => 0,
        _ if subpath.closed => anchors,
        _ => anchors - 1,
    }
}

/// The four control points of segment `segment`: where it starts, the
/// handle leaving there, the handle arriving at the far end, and where it
/// ends. A missing handle is its anchor.
pub fn curve(subpath: &Subpath, segment: usize) -> Option<[Pt; 4]> {
    if segment >= segment_count(subpath) {
        return None;
    }
    let from = &subpath.anchors[segment];
    let to = &subpath.anchors[(segment + 1) % subpath.anchors.len()];
    Some([
        from.point,
        from.handle_out.unwrap_or(from.point),
        to.handle_in.unwrap_or(to.point),
        to.point,
    ])
}

/// The point of a cubic curve at `t`, from 0 to 1.
pub fn point_on(curve: &[Pt; 4], t: f64) -> Pt {
    let u = 1.0 - t;
    let [p0, p1, p2, p3] = *curve;
    let weights = [u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t];
    let mut out = [0.0, 0.0];
    for (point, weight) in [p0, p1, p2, p3].into_iter().zip(weights) {
        out = add(out, scale(point, weight));
    }
    out
}

/// The curve cut at `t` into the part before it and the part after.
fn split_curve(curve: &[Pt; 4], t: f64) -> ([Pt; 4], [Pt; 4]) {
    let [p0, p1, p2, p3] = *curve;
    let a = lerp(p0, p1, t);
    let b = lerp(p1, p2, t);
    let c = lerp(p2, p3, t);
    let d = lerp(a, b, t);
    let e = lerp(b, c, t);
    let m = lerp(d, e, t);
    ([p0, a, d, m], [m, e, c, p3])
}

/// Where on a path a position is nearest.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SegmentHit {
    /// The subpath.
    pub subpath: usize,
    /// The segment of it (see the module docs).
    pub segment: usize,
    /// How far along the segment, from 0 to 1.
    pub t: f64,
    /// The point on the path.
    pub point: Pt,
    /// How far that is from the position asked about.
    pub distance: f64,
}

/// The point of one curve nearest to `q`: its `t`, the point and the
/// distance.
fn nearest_on_curve(curve: &[Pt; 4], q: Pt) -> (f64, Pt, f64) {
    let at = |t: f64| {
        let point = point_on(curve, t);
        (point, dist(point, q))
    };
    let mut best = (0.0, at(0.0));
    for step in 1..=SAMPLES {
        let t = step as f64 / SAMPLES as f64;
        let sample = at(t);
        if sample.1 < best.1.1 {
            best = (t, sample);
        }
    }
    // Narrow it down between the samples either side of the best one.
    let width = 1.0 / SAMPLES as f64;
    let (mut low, mut high) = ((best.0 - width).max(0.0), (best.0 + width).min(1.0));
    for _ in 0..40 {
        let third = (high - low) / 3.0;
        let (m1, m2) = (low + third, high - third);
        if at(m1).1 < at(m2).1 {
            high = m2;
        } else {
            low = m1;
        }
    }
    let t = (low + high) / 2.0;
    let refined = at(t);
    if refined.1 <= best.1.1 {
        (t, refined.0, refined.1)
    } else {
        (best.0, best.1.0, best.1.1)
    }
}

/// The point of the path nearest to `q`, over every segment.
pub fn nearest_segment(path: &PathData, q: Pt) -> Option<SegmentHit> {
    let mut best: Option<SegmentHit> = None;
    for (subpath, sub) in path.subpaths.iter().enumerate() {
        for segment in 0..segment_count(sub) {
            let Some(c) = curve(sub, segment) else {
                continue;
            };
            let (t, point, distance) = nearest_on_curve(&c, q);
            if best.is_none_or(|b| distance < b.distance) {
                best = Some(SegmentHit {
                    subpath,
                    segment,
                    t,
                    point,
                    distance,
                });
            }
        }
    }
    best
}

/// The curve of segment `segment` as a line of `steps` pieces, for drawing.
pub fn flatten(curve: &[Pt; 4], steps: usize) -> Vec<Pt> {
    (0..=steps)
        .map(|step| point_on(curve, step as f64 / steps as f64))
        .collect()
}

/// Adds an anchor on segment `segment` of subpath `subpath`, `t` of the way
/// along it, without changing the shape: a curve is cut in two curves that
/// together follow it exactly, a straight segment gets a corner. Returns the
/// new point.
pub fn insert_point(
    path: &mut PathData,
    subpath: usize,
    segment: usize,
    t: f64,
) -> Option<PointRef> {
    let sub = path.subpaths.get_mut(subpath)?;
    let whole = curve(sub, segment)?;
    let t = t.clamp(0.0, 1.0);
    let straight = dist(whole[1], whole[0]) < 1e-9 && dist(whole[2], whole[3]) < 1e-9;
    let added = if straight {
        // A line stays a line: the new anchor is a corner, and the anchors
        // either side are not touched.
        Anchor {
            point: point_on(&whole, t),
            handle_in: None,
            handle_out: None,
        }
    } else {
        let (before, after) = split_curve(&whole, t);
        let next = (segment + 1) % sub.anchors.len();
        sub.anchors[segment].handle_out = handle_or_none(before[1], before[0]);
        sub.anchors[next].handle_in = handle_or_none(after[2], after[3]);
        Anchor {
            point: before[3],
            handle_in: handle_or_none(before[2], before[3]),
            handle_out: handle_or_none(after[1], after[0]),
        }
    };
    // The new anchor follows the one the segment leaves, which for the
    // closing segment of a closed subpath is the end of the list.
    sub.anchors.insert(segment + 1, added);
    Some(PointRef::new(subpath, segment + 1))
}

/// Moves the points, with their handles, by `delta`.
pub fn translate(path: &mut PathData, points: &BTreeSet<PointRef>, delta: Pt) {
    for at in points {
        let Some(anchor) = path
            .subpaths
            .get_mut(at.subpath)
            .and_then(|sub| sub.anchors.get_mut(at.anchor))
        else {
            continue;
        };
        anchor.point = add(anchor.point, delta);
        anchor.handle_in = anchor.handle_in.map(|h| add(h, delta));
        anchor.handle_out = anchor.handle_out.map(|h| add(h, delta));
    }
}

/// Whether the anchor's two handles lie on one line through it, pointing
/// opposite ways: a smooth point.
fn handles_are_mirrored(anchor: &Anchor) -> bool {
    let (Some(a), Some(b)) = (anchor.handle_in, anchor.handle_out) else {
        return false;
    };
    let (u, v) = (sub(a, anchor.point), sub(b, anchor.point));
    let (lu, lv) = (length(u), length(v));
    if lu < 1e-9 || lv < 1e-9 {
        return false;
    }
    let cross = (u[0] * v[1] - u[1] * v[0]) / (lu * lv);
    let dot = (u[0] * v[0] + u[1] * v[1]) / (lu * lv);
    cross.abs() < STRAIGHT && dot < 0.0
}

/// Moves one handle of a point to `to`, in a copy of `start` (the path as
/// the drag found it, so that the drag never drifts).
///
/// The handle on the other side follows when the point is smooth, that is
/// when its two handles lay on one line through it, and `alone` is false: it
/// turns to stay opposite, and has the same length when it had before, else
/// keeps its own. A handle dragged back onto its point is taken away.
pub fn move_handle(start: &PathData, at: PointRef, side: Side, to: Pt, alone: bool) -> PathData {
    let mut path = start.clone();
    let Some(anchor) = anchor_at(start, at).copied() else {
        return path;
    };
    let mirrors = !alone && handles_are_mirrored(&anchor);
    let Some(target) = path
        .subpaths
        .get_mut(at.subpath)
        .and_then(|sub| sub.anchors.get_mut(at.anchor))
    else {
        return path;
    };
    set_handle(target, side, handle_or_none(to, anchor.point));
    if mirrors && let Some(other) = handle(&anchor, side.opposite()) {
        let held = handle(&anchor, side).map_or(0.0, |h| dist(h, anchor.point));
        let kept = dist(other, anchor.point);
        let equal = (held - kept).abs() <= 0.01 * held.max(kept) + 1e-6;
        let along = sub(anchor.point, to);
        let reach = if equal { dist(to, anchor.point) } else { kept };
        let opposite = if length(along) < 1e-9 {
            None
        } else {
            handle_or_none(
                add(anchor.point, scale(along, reach / length(along))),
                anchor.point,
            )
        };
        set_handle(target, side.opposite(), opposite);
    }
    path
}

/// Whether the point is smooth: its handles mirror each other, or, at the
/// end of an open subpath where only one handle can matter, it has it.
pub fn is_smooth(path: &PathData, at: PointRef) -> bool {
    let (Some(sub), Some(anchor)) = (path.subpaths.get(at.subpath), anchor_at(path, at)) else {
        return false;
    };
    if sub.closed || (at.anchor > 0 && at.anchor + 1 < sub.anchors.len()) {
        return handles_are_mirrored(anchor);
    }
    anchor.handle_in.is_some() || anchor.handle_out.is_some()
}

/// Makes the anchor `at` smooth: mirrored handles along the line between its
/// neighbours, a third of the way to the nearer one. At the end of an open
/// subpath, a handle along its only segment.
fn make_smooth(path: &mut PathData, at: PointRef) {
    let Some(subpath) = path.subpaths.get_mut(at.subpath) else {
        return;
    };
    let count = subpath.anchors.len();
    if at.anchor >= count || count < 2 {
        return;
    }
    let before = if at.anchor > 0 {
        Some(subpath.anchors[at.anchor - 1].point)
    } else if subpath.closed {
        Some(subpath.anchors[count - 1].point)
    } else {
        None
    };
    let after = if at.anchor + 1 < count {
        Some(subpath.anchors[at.anchor + 1].point)
    } else if subpath.closed {
        Some(subpath.anchors[0].point)
    } else {
        None
    };
    let anchor = &mut subpath.anchors[at.anchor];
    let here = anchor.point;
    match (before, after) {
        (Some(before), Some(after)) => {
            let across = direction(before, after);
            let reach = dist(here, before).min(dist(here, after)) / 3.0;
            anchor.handle_out = handle_or_none(add(here, scale(across, reach)), here);
            anchor.handle_in = handle_or_none(sub(here, scale(across, reach)), here);
        }
        (None, Some(after)) => {
            let along = direction(here, after);
            anchor.handle_in = None;
            anchor.handle_out =
                handle_or_none(add(here, scale(along, dist(here, after) / 3.0)), here);
        }
        (Some(before), None) => {
            let along = direction(before, here);
            anchor.handle_out = None;
            anchor.handle_in =
                handle_or_none(sub(here, scale(along, dist(here, before) / 3.0)), here);
        }
        (None, None) => {}
    }
}

/// The unit direction from `a` to `b`, or no direction when they coincide.
fn direction(a: Pt, b: Pt) -> Pt {
    let v = sub(b, a);
    let l = length(v);
    if l < 1e-12 {
        [0.0, 0.0]
    } else {
        scale(v, 1.0 / l)
    }
}

/// Switches points between corner and smooth. If any of them is not smooth
/// they all become smooth, else they all become corners, without handles.
/// Returns whether anything changed.
pub fn toggle_smooth(path: &mut PathData, points: &BTreeSet<PointRef>) -> bool {
    let existing: Vec<PointRef> = points
        .iter()
        .copied()
        .filter(|at| anchor_at(path, *at).is_some())
        .collect();
    if existing.is_empty() {
        return false;
    }
    let before = path.clone();
    if existing.iter().all(|at| is_smooth(path, *at)) {
        for at in &existing {
            if let Some(anchor) = path
                .subpaths
                .get_mut(at.subpath)
                .and_then(|sub| sub.anchors.get_mut(at.anchor))
            {
                anchor.handle_in = None;
                anchor.handle_out = None;
            }
        }
    } else {
        for at in &existing {
            make_smooth(path, *at);
        }
    }
    *path != before
}

/// Closes the open subpaths that hold one of `points`, or every open
/// subpath when `points` is empty, when they have at least three anchors.
/// Returns whether anything changed.
pub fn close(path: &mut PathData, points: &BTreeSet<PointRef>) -> bool {
    let mut changed = false;
    for (index, sub) in path.subpaths.iter_mut().enumerate() {
        let chosen = points.is_empty() || points.iter().any(|at| at.subpath == index);
        if chosen && !sub.closed && sub.anchors.len() >= 3 {
            sub.closed = true;
            changed = true;
        }
    }
    changed
}

/// Whether [`close`] would close something.
pub fn can_close(path: &PathData, points: &BTreeSet<PointRef>) -> bool {
    let mut copy = path.clone();
    close(&mut copy, points)
}

/// Opens the closed subpaths that hold one of `points`: the segment that
/// leaves the point is taken away (when two neighbouring points are chosen,
/// the segment between them), and the point after it becomes the first
/// anchor, the point itself the last. Returns whether anything changed.
pub fn open(path: &mut PathData, points: &BTreeSet<PointRef>) -> bool {
    let mut changed = false;
    for (index, sub) in path.subpaths.iter_mut().enumerate() {
        if !sub.closed || sub.anchors.len() < 2 {
            continue;
        }
        let count = sub.anchors.len();
        let chosen: BTreeSet<usize> = points
            .iter()
            .filter(|at| at.subpath == index && at.anchor < count)
            .map(|at| at.anchor)
            .collect();
        let Some(cut) = chosen
            .iter()
            .copied()
            .find(|anchor| chosen.contains(&((anchor + 1) % count)))
            .or_else(|| chosen.iter().copied().next())
        else {
            continue;
        };
        sub.anchors.rotate_left((cut + 1) % count);
        sub.closed = false;
        if let Some(first) = sub.anchors.first_mut() {
            first.handle_in = None;
        }
        if let Some(last) = sub.anchors.last_mut() {
            last.handle_out = None;
        }
        changed = true;
    }
    changed
}

/// Takes the points away. With `join`, the points either side of a taken one
/// are joined by a segment of their own, and the path stays whole. Without,
/// the segments that touched a taken point go too, and the path falls
/// apart into the pieces that are left. A piece of one anchor has no
/// segment and is dropped, so a path can end up with no subpath at all.
pub fn delete_points(path: &mut PathData, points: &BTreeSet<PointRef>, join: bool) {
    let mut kept = Vec::new();
    for (index, sub) in std::mem::take(&mut path.subpaths).into_iter().enumerate() {
        let gone: BTreeSet<usize> = points
            .iter()
            .filter(|at| at.subpath == index)
            .map(|at| at.anchor)
            .collect();
        if gone.is_empty() {
            kept.push(sub);
        } else if join {
            let anchors: Vec<Anchor> = sub
                .anchors
                .iter()
                .enumerate()
                .filter(|(at, _)| !gone.contains(at))
                .map(|(_, anchor)| *anchor)
                .collect();
            if anchors.len() >= 2 {
                kept.push(ended(Subpath {
                    anchors,
                    closed: sub.closed,
                }));
            }
        } else {
            kept.extend(pieces_without(&sub, &gone));
        }
    }
    path.subpaths = kept;
}

/// The open pieces of `sub` that are left when the anchors in `gone` are
/// taken out with their segments.
fn pieces_without(sub: &Subpath, gone: &BTreeSet<usize>) -> Vec<Subpath> {
    let count = sub.anchors.len();
    // A closed subpath is read round from just after a gone anchor, so that
    // no piece runs over the place it was closed.
    let order: Vec<usize> = match (sub.closed, gone.iter().next()) {
        (true, Some(first)) => (1..=count).map(|step| (first + step) % count).collect(),
        _ => (0..count).collect(),
    };
    let mut pieces = Vec::new();
    let mut current: Vec<Anchor> = Vec::new();
    for at in order {
        if gone.contains(&at) {
            pieces.push(std::mem::take(&mut current));
        } else {
            current.push(sub.anchors[at]);
        }
    }
    pieces.push(current);
    pieces
        .into_iter()
        .filter(|anchors| anchors.len() >= 2)
        .map(|anchors| {
            ended(Subpath {
                anchors,
                closed: false,
            })
        })
        .collect()
}

/// An open subpath with the handles of its two ends that shaped a segment
/// that is no longer there taken off.
fn ended(mut sub: Subpath) -> Subpath {
    if !sub.closed {
        if let Some(first) = sub.anchors.first_mut() {
            first.handle_in = None;
        }
        if let Some(last) = sub.anchors.last_mut() {
            last.handle_out = None;
        }
    }
    sub
}

/// The points of the path inside `rect`, for a box that selects points.
pub fn points_in(path: &PathData, rect: ([f64; 2], [f64; 2])) -> Vec<PointRef> {
    let (low, high) = rect;
    points_of(path)
        .filter(|at| {
            anchor_at(path, *at).is_some_and(|anchor| {
                let [x, y] = anchor.point;
                x >= low[0] && x <= high[0] && y >= low[1] && y <= high[1]
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn corners(points: &[Pt], closed: bool) -> PathData {
        PathData {
            subpaths: vec![Subpath {
                anchors: points.iter().map(|p| Anchor::corner(p[0], p[1])).collect(),
                closed,
            }],
            ..PathData::default()
        }
    }

    fn set(points: &[(usize, usize)]) -> BTreeSet<PointRef> {
        points
            .iter()
            .map(|(subpath, anchor)| PointRef::new(*subpath, *anchor))
            .collect()
    }

    fn positions(path: &PathData, subpath: usize) -> Vec<Pt> {
        path.subpaths[subpath]
            .anchors
            .iter()
            .map(|anchor| anchor.point)
            .collect()
    }

    fn near(a: Pt, b: Pt) -> bool {
        dist(a, b) < 1e-6
    }

    #[test]
    fn a_click_on_a_straight_segment_adds_a_corner() {
        let mut path = corners(&[[0.0, 0.0], [100.0, 0.0], [100.0, 50.0]], false);
        // Where the nearest point to a click is found, whatever `t` it has.
        let hit = nearest_segment(&path, [25.0, 4.0]).unwrap();
        let added = insert_point(&mut path, 0, hit.segment, hit.t).unwrap();
        assert_eq!(added, PointRef::new(0, 1));
        let anchors = positions(&path, 0);
        assert_eq!(anchors.len(), 4);
        assert!(near(anchors[1], [25.0, 0.0]), "{anchors:?}");
        assert_eq!(anchors[2..], [[100.0, 0.0], [100.0, 50.0]]);
        assert!(
            path.subpaths[0]
                .anchors
                .iter()
                .all(|a| a.handle_in.is_none() && a.handle_out.is_none())
        );
    }

    #[test]
    fn a_point_added_on_a_curve_leaves_the_curve_as_it_was() {
        let mut path = PathData {
            subpaths: vec![Subpath {
                anchors: vec![
                    Anchor {
                        point: [0.0, 0.0],
                        handle_in: None,
                        handle_out: Some([0.0, 60.0]),
                    },
                    Anchor {
                        point: [100.0, 0.0],
                        handle_in: Some([100.0, 60.0]),
                        handle_out: None,
                    },
                ],
                closed: false,
            }],
            ..PathData::default()
        };
        let whole = curve(&path.subpaths[0], 0).unwrap();
        let added = insert_point(&mut path, 0, 0, 0.3).unwrap();
        assert_eq!(added.anchor, 1);
        // The new point is on the old curve, and both halves follow it.
        assert!(near(
            path.subpaths[0].anchors[1].point,
            point_on(&whole, 0.3)
        ));
        let first = curve(&path.subpaths[0], 0).unwrap();
        let second = curve(&path.subpaths[0], 1).unwrap();
        for step in 0..=10 {
            let t = step as f64 / 10.0;
            assert!(near(point_on(&first, t), point_on(&whole, 0.3 * t)));
            assert!(near(point_on(&second, t), point_on(&whole, 0.3 + 0.7 * t)));
        }
        // The new anchor is smooth: its handles are on one line through it.
        assert!(is_smooth(&path, added));
    }

    #[test]
    fn the_closing_segment_of_a_closed_path_takes_a_point_too() {
        let mut path = corners(&[[0.0, 0.0], [100.0, 0.0], [100.0, 100.0]], true);
        let added = insert_point(&mut path, 0, 2, 0.5).unwrap();
        assert_eq!(added, PointRef::new(0, 3));
        assert_eq!(positions(&path, 0)[3], [50.0, 50.0]);
        assert_eq!(segment_count(&path.subpaths[0]), 4);
        assert!(insert_point(&mut path, 0, 9, 0.5).is_none());
        assert!(insert_point(&mut path, 4, 0, 0.5).is_none());
    }

    #[test]
    fn the_nearest_segment_is_found_with_how_far_along() {
        let path = corners(&[[0.0, 0.0], [100.0, 0.0], [100.0, 100.0]], false);
        let hit = nearest_segment(&path, [60.0, 3.0]).unwrap();
        assert_eq!((hit.subpath, hit.segment), (0, 0));
        assert!(near(hit.point, [60.0, 0.0]));
        assert!((hit.distance - 3.0).abs() < 1e-6);
        let second = nearest_segment(&path, [104.0, 80.0]).unwrap();
        assert_eq!(second.segment, 1);
        assert!(nearest_segment(&PathData::default(), [0.0, 0.0]).is_none());
        // A curve is searched along its length, not its control points.
        let curved = PathData {
            subpaths: vec![Subpath {
                anchors: vec![
                    Anchor {
                        point: [0.0, 0.0],
                        handle_in: None,
                        handle_out: Some([0.0, 100.0]),
                    },
                    Anchor {
                        point: [100.0, 0.0],
                        handle_in: Some([100.0, 100.0]),
                        handle_out: None,
                    },
                ],
                closed: false,
            }],
            ..PathData::default()
        };
        let top = nearest_segment(&curved, [50.0, 80.0]).unwrap();
        assert!((top.t - 0.5).abs() < 1e-3);
        assert!(near(top.point, [50.0, 75.0]));
    }

    #[test]
    fn deleting_a_point_joins_its_neighbours() {
        let mut path = corners(
            &[[0.0, 0.0], [50.0, 0.0], [100.0, 0.0], [100.0, 50.0]],
            false,
        );
        delete_points(&mut path, &set(&[(0, 1)]), true);
        assert_eq!(
            positions(&path, 0),
            [[0.0, 0.0], [100.0, 0.0], [100.0, 50.0]]
        );
        assert!(!path.subpaths[0].closed);
        // An end can go too; the path is shorter.
        delete_points(&mut path, &set(&[(0, 0)]), true);
        assert_eq!(positions(&path, 0), [[100.0, 0.0], [100.0, 50.0]]);
    }

    #[test]
    fn deleting_the_end_of_a_path_drops_the_handle_of_the_segment_that_went() {
        let mut path = PathData {
            subpaths: vec![Subpath {
                anchors: vec![
                    Anchor::corner(0.0, 0.0),
                    Anchor {
                        point: [50.0, 0.0],
                        handle_in: Some([40.0, 0.0]),
                        handle_out: Some([60.0, 0.0]),
                    },
                    Anchor::corner(100.0, 0.0),
                ],
                closed: false,
            }],
            ..PathData::default()
        };
        delete_points(&mut path, &set(&[(0, 2)]), true);
        let last = path.subpaths[0].anchors[1];
        assert_eq!(last.handle_in, Some([40.0, 0.0]));
        assert_eq!(last.handle_out, None);
    }

    #[test]
    fn a_closed_path_stays_closed_while_it_has_two_points() {
        let mut path = corners(
            &[[0.0, 0.0], [100.0, 0.0], [100.0, 100.0], [0.0, 100.0]],
            true,
        );
        delete_points(&mut path, &set(&[(0, 3)]), true);
        assert!(path.subpaths[0].closed);
        assert_eq!(path.subpaths[0].anchors.len(), 3);
        delete_points(&mut path, &set(&[(0, 0)]), true);
        assert_eq!(path.subpaths[0].anchors.len(), 2);
        delete_points(&mut path, &set(&[(0, 0)]), true);
        assert!(path.subpaths.is_empty(), "one point is no path");
    }

    #[test]
    fn deleting_and_splitting_leaves_the_pieces_either_side() {
        let mut path = corners(
            &[
                [0.0, 0.0],
                [10.0, 0.0],
                [20.0, 0.0],
                [30.0, 0.0],
                [40.0, 0.0],
            ],
            false,
        );
        delete_points(&mut path, &set(&[(0, 2)]), false);
        assert_eq!(path.subpaths.len(), 2);
        assert_eq!(positions(&path, 0), [[0.0, 0.0], [10.0, 0.0]]);
        assert_eq!(positions(&path, 1), [[30.0, 0.0], [40.0, 0.0]]);
        // A piece of one point is not kept.
        let mut short = corners(&[[0.0, 0.0], [10.0, 0.0], [20.0, 0.0]], false);
        delete_points(&mut short, &set(&[(0, 1)]), false);
        assert!(short.subpaths.is_empty());
    }

    #[test]
    fn splitting_a_closed_path_opens_it_at_the_point() {
        let mut path = corners(
            &[[0.0, 0.0], [100.0, 0.0], [100.0, 100.0], [0.0, 100.0]],
            true,
        );
        delete_points(&mut path, &set(&[(0, 0)]), false);
        assert_eq!(path.subpaths.len(), 1);
        assert!(!path.subpaths[0].closed);
        assert_eq!(
            positions(&path, 0),
            [[100.0, 0.0], [100.0, 100.0], [0.0, 100.0]]
        );
        // Two opposite points make two pieces.
        let mut square = corners(
            &[[0.0, 0.0], [100.0, 0.0], [100.0, 100.0], [0.0, 100.0]],
            true,
        );
        delete_points(&mut square, &set(&[(0, 0), (0, 2)]), false);
        assert_eq!(square.subpaths.len(), 0, "each piece is a single point");
        let mut hexagon = corners(
            &[
                [0.0, 0.0],
                [1.0, 0.0],
                [2.0, 0.0],
                [3.0, 0.0],
                [4.0, 0.0],
                [5.0, 0.0],
            ],
            true,
        );
        delete_points(&mut hexagon, &set(&[(0, 0), (0, 3)]), false);
        assert_eq!(hexagon.subpaths.len(), 2);
        assert_eq!(positions(&hexagon, 0), [[1.0, 0.0], [2.0, 0.0]]);
        assert_eq!(positions(&hexagon, 1), [[4.0, 0.0], [5.0, 0.0]]);
    }

    #[test]
    fn points_in_other_subpaths_are_left_alone() {
        let mut path = corners(&[[0.0, 0.0], [10.0, 0.0], [20.0, 0.0]], false);
        path.subpaths.push(
            corners(&[[0.0, 50.0], [10.0, 50.0], [20.0, 50.0]], false)
                .subpaths
                .remove(0),
        );
        delete_points(&mut path, &set(&[(1, 1)]), true);
        assert_eq!(path.subpaths[0].anchors.len(), 3);
        assert_eq!(path.subpaths[1].anchors.len(), 2);
    }

    #[test]
    fn a_corner_becomes_smooth_and_back() {
        let mut path = corners(&[[0.0, 0.0], [100.0, 0.0], [100.0, 100.0]], false);
        let middle = PointRef::new(0, 1);
        assert!(!is_smooth(&path, middle));
        assert!(toggle_smooth(&mut path, &set(&[(0, 1)])));
        assert!(is_smooth(&path, middle));
        let anchor = path.subpaths[0].anchors[1];
        // Along the line between the neighbours (down and to the right, as
        // the neighbours are up-left and down), a third of the nearer gap.
        let (h_in, h_out) = (anchor.handle_in.unwrap(), anchor.handle_out.unwrap());
        assert!(near(
            sub(h_in, anchor.point),
            scale(sub(h_out, anchor.point), -1.0)
        ));
        let reach = dist(h_out, anchor.point);
        assert!((reach - 100.0 / 3.0).abs() < 1e-6);
        // Back again.
        assert!(toggle_smooth(&mut path, &set(&[(0, 1)])));
        assert!(!is_smooth(&path, middle));
        assert_eq!(path.subpaths[0].anchors[1], Anchor::corner(100.0, 0.0));
    }

    #[test]
    fn an_end_point_gets_the_one_handle_it_can_use() {
        let mut path = corners(&[[0.0, 0.0], [90.0, 0.0], [90.0, 90.0]], false);
        assert!(toggle_smooth(&mut path, &set(&[(0, 0)])));
        let first = path.subpaths[0].anchors[0];
        assert_eq!(first.handle_in, None);
        assert_eq!(first.handle_out, Some([30.0, 0.0]));
        assert!(is_smooth(&path, PointRef::new(0, 0)));
        assert!(toggle_smooth(&mut path, &set(&[(0, 2)])));
        let last = path.subpaths[0].anchors[2];
        assert_eq!(last.handle_out, None);
        assert_eq!(last.handle_in, Some([90.0, 60.0]));
    }

    #[test]
    fn a_mixed_selection_becomes_all_smooth_first() {
        let mut path = corners(
            &[[0.0, 0.0], [50.0, 50.0], [100.0, 0.0], [150.0, 50.0]],
            false,
        );
        toggle_smooth(&mut path, &set(&[(0, 1)]));
        assert!(toggle_smooth(&mut path, &set(&[(0, 1), (0, 2)])));
        assert!(is_smooth(&path, PointRef::new(0, 1)));
        assert!(is_smooth(&path, PointRef::new(0, 2)));
        assert!(!toggle_smooth(&mut path, &set(&[(5, 5)])), "no such point");
    }

    #[test]
    fn a_smooth_points_handles_mirror_when_one_is_dragged() {
        let path = PathData {
            subpaths: vec![Subpath {
                anchors: vec![
                    Anchor::corner(0.0, 0.0),
                    Anchor::smooth([50.0, 50.0], [30.0, 50.0], [70.0, 50.0]),
                    Anchor::corner(100.0, 0.0),
                ],
                closed: false,
            }],
            ..PathData::default()
        };
        let at = PointRef::new(0, 1);
        let moved = move_handle(&path, at, Side::Out, [50.0, 90.0], false);
        let anchor = moved.subpaths[0].anchors[1];
        assert_eq!(anchor.handle_out, Some([50.0, 90.0]));
        // Straight opposite, as far away.
        assert!(near(anchor.handle_in.unwrap(), [50.0, 10.0]));
        // Alt moves one alone.
        let alone = move_handle(&path, at, Side::Out, [50.0, 90.0], true);
        let anchor = alone.subpaths[0].anchors[1];
        assert_eq!(anchor.handle_in, Some([30.0, 50.0]));
        assert_eq!(anchor.handle_out, Some([50.0, 90.0]));
        // The path it was made from is not touched.
        assert_eq!(path.subpaths[0].anchors[1].handle_out, Some([70.0, 50.0]));
    }

    #[test]
    fn the_far_handle_keeps_its_length_when_it_was_not_as_long() {
        let path = PathData {
            subpaths: vec![Subpath {
                anchors: vec![
                    Anchor::corner(0.0, 0.0),
                    Anchor::smooth([50.0, 50.0], [40.0, 50.0], [80.0, 50.0]),
                    Anchor::corner(100.0, 0.0),
                ],
                closed: false,
            }],
            ..PathData::default()
        };
        let moved = move_handle(&path, PointRef::new(0, 1), Side::Out, [50.0, 100.0], false);
        let anchor = moved.subpaths[0].anchors[1];
        // Opposite, but still ten long.
        assert!(near(anchor.handle_in.unwrap(), [50.0, 40.0]));
    }

    #[test]
    fn a_corner_with_two_handles_keeps_the_other_where_it_is() {
        let path = PathData {
            subpaths: vec![Subpath {
                anchors: vec![
                    Anchor::corner(0.0, 0.0),
                    Anchor {
                        point: [50.0, 50.0],
                        handle_in: Some([50.0, 10.0]),
                        handle_out: Some([90.0, 50.0]),
                    },
                    Anchor::corner(100.0, 0.0),
                ],
                closed: false,
            }],
            ..PathData::default()
        };
        let moved = move_handle(&path, PointRef::new(0, 1), Side::Out, [60.0, 80.0], false);
        let anchor = moved.subpaths[0].anchors[1];
        assert_eq!(anchor.handle_in, Some([50.0, 10.0]));
        assert_eq!(anchor.handle_out, Some([60.0, 80.0]));
        // Dragged back onto the point, a handle is gone.
        let gone = move_handle(&path, PointRef::new(0, 1), Side::Out, [50.0, 50.0], false);
        assert_eq!(gone.subpaths[0].anchors[1].handle_out, None);
    }

    #[test]
    fn moving_points_takes_their_handles_along() {
        let mut path = PathData {
            subpaths: vec![Subpath {
                anchors: vec![
                    Anchor::corner(0.0, 0.0),
                    Anchor::smooth([50.0, 50.0], [30.0, 50.0], [70.0, 50.0]),
                ],
                closed: false,
            }],
            ..PathData::default()
        };
        translate(&mut path, &set(&[(0, 1)]), [10.0, -5.0]);
        let anchor = path.subpaths[0].anchors[1];
        assert_eq!(anchor.point, [60.0, 45.0]);
        assert_eq!(anchor.handle_in, Some([40.0, 45.0]));
        assert_eq!(anchor.handle_out, Some([80.0, 45.0]));
        assert_eq!(path.subpaths[0].anchors[0], Anchor::corner(0.0, 0.0));
    }

    #[test]
    fn an_open_path_closes_and_a_closed_one_opens() {
        let mut path = corners(
            &[[0.0, 0.0], [100.0, 0.0], [100.0, 100.0], [0.0, 100.0]],
            false,
        );
        assert!(can_close(&path, &set(&[(0, 0)])));
        assert!(close(&mut path, &set(&[(0, 0), (0, 3)])));
        assert!(path.subpaths[0].closed);
        assert!(!close(&mut path, &BTreeSet::new()), "already closed");
        // Opening takes away the segment after the chosen point.
        assert!(open(&mut path, &set(&[(0, 3)])));
        assert!(!path.subpaths[0].closed);
        assert_eq!(
            positions(&path, 0),
            [[0.0, 0.0], [100.0, 0.0], [100.0, 100.0], [0.0, 100.0]]
        );
        assert!(open(&mut close_all(&path), &set(&[(0, 1)])));
    }

    fn close_all(path: &PathData) -> PathData {
        let mut copy = path.clone();
        close(&mut copy, &BTreeSet::new());
        copy
    }

    #[test]
    fn opening_between_two_neighbours_removes_the_segment_between_them() {
        let mut path = corners(
            &[[0.0, 0.0], [100.0, 0.0], [100.0, 100.0], [0.0, 100.0]],
            true,
        );
        assert!(open(&mut path, &set(&[(0, 1), (0, 2)])));
        // The segment from 1 to 2 is gone: the ends are those two points.
        let ends = positions(&path, 0);
        assert_eq!(ends.first(), Some(&[100.0, 100.0]));
        assert_eq!(ends.last(), Some(&[100.0, 0.0]));
        assert!(!open(&mut path, &set(&[(0, 1)])), "already open");
    }

    #[test]
    fn two_points_cannot_close_into_anything() {
        let mut line = corners(&[[0.0, 0.0], [100.0, 0.0]], false);
        assert!(!close(&mut line, &BTreeSet::new()));
        assert!(!can_close(&line, &BTreeSet::new()));
    }

    #[test]
    fn a_box_picks_the_points_inside_it() {
        let path = corners(
            &[[0.0, 0.0], [100.0, 0.0], [100.0, 100.0], [0.0, 100.0]],
            true,
        );
        let picked = points_in(&path, ([50.0, -10.0], [150.0, 110.0]));
        assert_eq!(picked, [PointRef::new(0, 1), PointRef::new(0, 2)]);
        assert!(points_in(&path, ([200.0, 200.0], [300.0, 300.0])).is_empty());
    }
}
