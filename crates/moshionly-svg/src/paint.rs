//! Fills and strokes: colours, gradients, widths, caps and joins.

use moshionly_core::model::{
    Gradient, GradientStop, LinearGradient, Paint, RadialGradient, Stroke, StrokeCap, StrokeJoin,
};
use moshionly_core::{Affine, Color, Point};

use crate::convert::Converter;
use crate::frame::{affine, tidy, tidy_fraction};

/// Where a layer's box is, as a paint sees it: a gradient is laid out in the
/// unit square of the box.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Frame {
    /// Takes the shape's own coordinates (where `usvg` put the gradient) to
    /// pixels from the top-left corner of the layer's box.
    pub to_box: Affine,
    pub width: f64,
    pub height: f64,
}

/// How much of the colour a mask lets through is its brightness, as the eye
/// sees it, times its alpha.
fn brightness(color: Color) -> f64 {
    (0.2126 * f64::from(color.r) + 0.7152 * f64::from(color.g) + 0.0722 * f64::from(color.b))
        / 255.0
}

/// The colours a paint draws, with the opacity each is drawn at, leaving out
/// the ones that are not seen.
fn shown(paint: &usvg::Paint, opacity: f32) -> Vec<(Color, f64)> {
    let stops = match paint {
        usvg::Paint::Color(color) => {
            return if opacity > 0.0 {
                vec![(opaque(*color), f64::from(opacity))]
            } else {
                Vec::new()
            };
        }
        usvg::Paint::LinearGradient(gradient) => gradient.stops(),
        usvg::Paint::RadialGradient(gradient) => gradient.stops(),
        usvg::Paint::Pattern(_) => return Vec::new(),
    };
    stops
        .iter()
        .map(|stop| {
            (
                opaque(stop.color()),
                f64::from(stop.opacity().get() * opacity),
            )
        })
        .filter(|(_, alpha)| *alpha > 0.0)
        .collect()
}

fn opaque(color: usvg::Color) -> Color {
    Color::rgb(color.red, color.green, color.blue)
}

fn opacity_byte(opacity: f32) -> u8 {
    (opacity.clamp(0.0, 1.0) * 255.0).round() as u8
}

impl Converter {
    /// A colour with the opacity it is drawn at. In a luminance mask the
    /// colour becomes the black whose alpha is how much it lets through.
    fn colour(&self, color: usvg::Color, opacity: f32) -> Color {
        let colour = Color::rgba(color.red, color.green, color.blue, opacity_byte(opacity));
        if self.luminance {
            Color::BLACK.with_alpha((brightness(colour) * colour.alpha() * 255.0).round() as u8)
        } else {
            colour
        }
    }

    /// Counts `path` when, in a luminance mask, it is darker than a shape it
    /// is drawn over. In the mask the converted layers make (colour turned
    /// into alpha, which only adds), that shape cannot cut its hole.
    pub(crate) fn note_mask_shape(&mut self, path: &usvg::Path) {
        if !self.luminance || !path.is_visible() {
            return;
        }
        let paints = [
            path.fill().map(|fill| (fill.paint(), fill.opacity().get())),
            path.stroke()
                .map(|stroke| (stroke.paint(), stroke.opacity().get())),
        ];
        let colours: Vec<(Color, f64)> = paints
            .into_iter()
            .flatten()
            .flat_map(|(paint, opacity)| shown(paint, opacity))
            .collect();
        let Some(bounds) = path.abs_stroke_bounding_box() else {
            return;
        };
        if colours.is_empty() {
            return;
        }
        let darkest = colours
            .iter()
            .map(|(colour, _)| brightness(*colour))
            .fold(f64::INFINITY, f64::min);
        let most = colours
            .iter()
            .map(|(colour, alpha)| brightness(*colour) * alpha)
            .fold(0.0, f64::max);
        let cuts = self.mask_shapes.iter().any(|(under, through)| {
            let overlap = bounds.left() < under.right()
                && under.left() < bounds.right()
                && bounds.top() < under.bottom()
                && under.top() < bounds.bottom();
            overlap && darkest + 0.02 < *through
        });
        if cuts {
            self.left_out.mask_holes += 1;
        }
        self.mask_shapes.push((bounds, most));
    }

    /// The paint for `paint` drawn at `opacity` on a layer with this `frame`.
    /// `None` for what has no equivalent: patterns, which are counted as left
    /// out.
    pub(crate) fn paint(
        &mut self,
        paint: &usvg::Paint,
        opacity: f32,
        frame: &Frame,
    ) -> Option<Paint> {
        match paint {
            usvg::Paint::Color(color) => Some(Paint::Solid(self.colour(*color, opacity))),
            usvg::Paint::LinearGradient(gradient) => {
                let stops = self.stops(gradient.stops(), opacity);
                let to_box = frame.to_box * affine(gradient.transform());
                let end = |x: f32, y: f32| to_box.apply(Point::new(f64::from(x), f64::from(y)));
                let (from, to) = (
                    end(gradient.x1(), gradient.y1()),
                    end(gradient.x2(), gradient.y2()),
                );
                if (from.x - to.x).abs() < 1e-9 && (from.y - to.y).abs() < 1e-9 {
                    return stops.last().map(|stop| Paint::Solid(stop.color));
                }
                let unit = |p: Point| {
                    [
                        tidy_fraction(p.x / frame.width),
                        tidy_fraction(p.y / frame.height),
                    ]
                };
                gradient_or_colour(stops, |stops| {
                    Gradient::LinearGradient(LinearGradient {
                        start: unit(from),
                        end: unit(to),
                        stops,
                    })
                })
            }
            usvg::Paint::RadialGradient(gradient) => {
                let stops = self.stops(gradient.stops(), opacity);
                let r = f64::from(gradient.r().get());
                let to_box = frame.to_box * affine(gradient.transform());
                let centre = to_box.apply(Point::new(
                    f64::from(gradient.cx()),
                    f64::from(gradient.cy()),
                ));
                // The circle of radius `r` becomes an ellipse. Its axes are
                // the singular values of the transform and its turn is the
                // way the longer one points.
                let [a, b, c, d, _, _] = to_box.0;
                let (e, f) = ((a + d) / 2.0, (a - d) / 2.0);
                let (g, h) = ((b + c) / 2.0, (b - c) / 2.0);
                let (q, s) = (e.hypot(h), f.hypot(g));
                let (long, short) = ((q + s) * r, (q - s).abs() * r);
                let turn = ((h.atan2(e) + g.atan2(f)) / 2.0).to_degrees();
                if long < 1e-9 || short < 1e-9 {
                    return stops.last().map(|stop| Paint::Solid(stop.color));
                }
                gradient_or_colour(stops, |stops| {
                    Gradient::RadialGradient(RadialGradient {
                        center: [
                            tidy_fraction(centre.x / frame.width),
                            tidy_fraction(centre.y / frame.height),
                        ],
                        radius: [
                            tidy_fraction(long / frame.width),
                            tidy_fraction(short / frame.height),
                        ],
                        rotation: tidy(turn),
                        stops,
                    })
                })
            }
            usvg::Paint::Pattern(_) => {
                self.left_out.patterns += 1;
                None
            }
        }
    }

    /// The stops of a gradient, at `opacity`, with offsets that only grow.
    fn stops(&self, stops: &[usvg::Stop], opacity: f32) -> Vec<GradientStop> {
        let mut reached = 0.0f64;
        stops
            .iter()
            .map(|stop| {
                reached = reached.max(f64::from(stop.offset().get()));
                GradientStop::new(
                    tidy_fraction(reached.clamp(0.0, 1.0)),
                    self.colour(stop.color(), stop.opacity().get() * opacity),
                )
            })
            .collect()
    }

    /// The outline of a shape drawn with this stroke, when it has one. `unit`
    /// is how much bigger the shape's own units are than the layer's.
    pub(crate) fn stroke(
        &mut self,
        stroke: &usvg::Stroke,
        unit: f64,
        frame: &Frame,
    ) -> Option<Stroke> {
        let paint = self.paint(stroke.paint(), stroke.opacity().get(), frame)?;
        if stroke.dasharray().is_some() {
            self.left_out.dashes += 1;
        }
        Some(Stroke {
            paint,
            width: tidy(f64::from(stroke.width().get()) * unit),
            cap: match stroke.linecap() {
                usvg::LineCap::Butt => StrokeCap::Butt,
                usvg::LineCap::Round => StrokeCap::Round,
                usvg::LineCap::Square => StrokeCap::Square,
            },
            join: match stroke.linejoin() {
                usvg::LineJoin::Miter | usvg::LineJoin::MiterClip => StrokeJoin::Miter,
                usvg::LineJoin::Round => StrokeJoin::Round,
                usvg::LineJoin::Bevel => StrokeJoin::Bevel,
            },
            ..Stroke::default()
        })
    }

    /// The fill of a shape, when it has one.
    pub(crate) fn fill(&mut self, fill: &usvg::Fill, frame: &Frame) -> Option<Paint> {
        self.paint(fill.paint(), fill.opacity().get(), frame)
    }
}

/// The gradient `make` builds from `stops`, or the colour when there is just
/// one, or nothing when there are none.
fn gradient_or_colour(
    stops: Vec<GradientStop>,
    make: impl FnOnce(Vec<GradientStop>) -> Gradient,
) -> Option<Paint> {
    match stops.as_slice() {
        [] => None,
        [only] => Some(Paint::Solid(only.color)),
        _ => Some(Paint::Gradient(make(stops))),
    }
}
