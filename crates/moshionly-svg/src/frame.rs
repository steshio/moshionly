//! Moving between SVG's transforms and a layer's x, y, rotation and scale.
//!
//! A layer can be turned and scaled evenly about the middle of its box, and
//! nothing else. An SVG transform can also stretch one way or lean over. So
//! every transform here is either *read* as a position, a turn and an even
//! scale (a similarity), or *baked* into the points of what it moves.

use moshionly_core::Affine;

/// A transform from `usvg`'s own type, widened to the engine's.
pub(crate) fn affine(transform: usvg::Transform) -> Affine {
    Affine([
        f64::from(transform.sx),
        f64::from(transform.ky),
        f64::from(transform.kx),
        f64::from(transform.sy),
        f64::from(transform.tx),
        f64::from(transform.ty),
    ])
}

/// How much `m` makes things bigger, as one number: the square root of its
/// area factor. A stroke's width is multiplied by it.
pub(crate) fn unit(m: &Affine) -> f64 {
    let [a, b, c, d, _, _] = m.0;
    (a * d - b * c).abs().sqrt()
}

/// What turning and scaling evenly looks like in `m`, or `None` when `m` is
/// more than that: stretched, leaning, flipped or flattened.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Similarity {
    /// How many times bigger things get.
    pub scale: f64,
    /// The turn, in degrees clockwise.
    pub rotation: f64,
}

impl Similarity {
    pub(crate) fn of(m: &Affine) -> Option<Self> {
        let [a, b, c, d, _, _] = m.0;
        let scale = a.hypot(b);
        // Tolerates what 32-bit numbers leave behind.
        let slack = 1e-4 * scale;
        let even = (a - d).abs() <= slack && (b + c).abs() <= slack;
        (scale > 1e-9 && scale.is_finite() && even).then(|| Self {
            scale,
            rotation: b.atan2(a).to_degrees(),
        })
    }
}

/// Where a layer sits when `to_parent` takes the layer's own coordinates (the
/// origin at its top-left corner) into its parent's, and its box is
/// `width` by `height`: `(x, y, rotation, scale)`.
///
/// `to_parent` has to be a [`Similarity`] with a positive scale.
pub(crate) fn place(to_parent: &Affine, width: f64, height: f64) -> (f64, f64, f64, f64) {
    let similarity = Similarity::of(to_parent).unwrap_or(Similarity {
        scale: 1.0,
        rotation: 0.0,
    });
    let middle = to_parent.apply(moshionly_core::Point::new(width / 2.0, height / 2.0));
    (
        middle.x - width / 2.0,
        middle.y - height / 2.0,
        similarity.rotation,
        similarity.scale,
    )
}

/// A number with the noise of 32-bit arithmetic taken off, for pixels.
pub(crate) fn tidy(value: f64) -> f64 {
    if value.is_finite() {
        (value * 1000.0).round() / 1000.0 + 0.0
    } else {
        0.0
    }
}

/// A number with the noise of 32-bit arithmetic taken off, for fractions of
/// a layer's box.
pub(crate) fn tidy_fraction(value: f64) -> f64 {
    if value.is_finite() {
        (value * 1_000_000.0).round() / 1_000_000.0 + 0.0
    } else {
        0.0
    }
}

#[cfg(test)]
mod tests {
    use moshionly_core::Point;

    use super::*;

    fn close(a: Point, b: Point) -> bool {
        (a.x - b.x).abs() < 1e-6 && (a.y - b.y).abs() < 1e-6
    }

    #[test]
    fn a_turn_and_an_even_scale_are_read_back() {
        let m = Affine::translate(10.0, 20.0) * Affine::rotate(30.0) * Affine::scale(2.0, 2.0);
        let similarity = Similarity::of(&m).unwrap();
        assert!((similarity.scale - 2.0).abs() < 1e-9);
        assert!((similarity.rotation - 30.0).abs() < 1e-9);
    }

    #[test]
    fn stretching_leaning_and_flipping_are_not_similarities() {
        assert!(Similarity::of(&Affine::scale(2.0, 1.0)).is_none());
        assert!(Similarity::of(&Affine::scale(-1.0, 1.0)).is_none());
        assert!(Similarity::of(&Affine([1.0, 0.0, 0.5, 1.0, 0.0, 0.0])).is_none());
        assert!(Similarity::of(&Affine::scale(0.0, 0.0)).is_none());
    }

    #[test]
    fn placing_a_layer_gives_the_same_transform_as_the_engine() {
        let to_parent =
            Affine::translate(40.0, 30.0) * Affine::rotate(25.0) * Affine::scale(1.5, 1.5);
        let (x, y, rotation, scale) = place(&to_parent, 80.0, 50.0);
        let layer = Affine::layer(x, y, 80.0, 50.0, rotation, scale);
        for corner in [Point::ZERO, Point::new(80.0, 0.0), Point::new(80.0, 50.0)] {
            assert!(close(layer.apply(corner), to_parent.apply(corner)));
        }
    }
}
