//! Reads back what a frame painted, so a test can say which colour a part of
//! the interface was drawn in without a graphics adapter.

#![allow(dead_code)]

use egui::{Color32, Pos2, Rect, Stroke, epaint::Shape};
use moshionly_app::theme::{Theme, Tone};

/// A rectangle painted in a frame, with its fill and its outline.
#[derive(Clone, Copy, Debug)]
pub struct PaintedRect {
    /// Where it was painted.
    pub rect: Rect,
    /// Its fill; transparent when it has none.
    pub fill: Color32,
    /// Its outline; no stroke when it has none.
    pub stroke: Stroke,
}

/// Every rectangle `output` painted, in the order it painted them.
pub fn painted_rects(output: &egui::FullOutput) -> Vec<PaintedRect> {
    fn walk(shape: &Shape, found: &mut Vec<PaintedRect>) {
        match shape {
            Shape::Rect(rect) => found.push(PaintedRect {
                rect: rect.rect,
                fill: rect.fill,
                stroke: rect.stroke,
            }),
            Shape::Vec(shapes) => shapes.iter().for_each(|shape| walk(shape, found)),
            _ => {}
        }
    }
    let mut found = Vec::new();
    for clipped in &output.shapes {
        walk(&clipped.shape, &mut found);
    }
    found
}

/// The rectangles with a fill (not see-through) that lie in `area`.
pub fn fills_in(output: &egui::FullOutput, area: Rect) -> Vec<PaintedRect> {
    painted_rects(output)
        .into_iter()
        .filter(|painted| painted.fill != Color32::TRANSPARENT && area.contains_rect(painted.rect))
        .collect()
}

/// Whether a colour is clearly blue: its blue channel stands well above its
/// red one. The interface's greys have a cast of a few steps at most.
pub fn is_blue(color: Color32) -> bool {
    // Un-premultiply so a see-through fill is judged by its colour.
    let [r, _, b, a] = color.to_srgba_unmultiplied();
    a > 0 && i32::from(b) - i32::from(r) >= 14
}

/// Whether `color` belongs to a kind of thing rather than to a state: a
/// tone family (component violet, clip sky and the rest), the AI indigo or
/// the app mark. Those stay as they are.
pub fn is_a_kind(color: Color32, theme: &Theme) -> bool {
    let c = &theme.color;
    let tones = Tone::ALL.into_iter().flat_map(|tone| {
        let t = c.tone(tone);
        [t.solid, t.soft, t.outline, t.text, t.on_solid]
    });
    tones
        .chain([c.ai, c.ai_soft, c.ai_text, c.mark, c.mark_pressed])
        .any(|kind| kind == color)
}

/// Whether `color` is blue and not a kind's: the accent, or something
/// blue that is not meant to be.
pub fn is_accent_blue(color: Color32, theme: &Theme) -> bool {
    is_blue(color) && !is_a_kind(color, theme)
}

/// A run of text, or an icon glyph, painted in a frame.
#[derive(Clone, Debug)]
pub struct PaintedText {
    /// The characters.
    pub text: String,
    /// Where its top left corner was.
    pub pos: Pos2,
    /// The colour of its first character.
    pub color: Color32,
}

/// Every run of text `output` painted, in the order it painted them.
pub fn painted_text(output: &egui::FullOutput) -> Vec<PaintedText> {
    fn walk(shape: &Shape, found: &mut Vec<PaintedText>) {
        match shape {
            Shape::Text(text) => {
                let first = text
                    .galley
                    .job
                    .sections
                    .first()
                    .map_or(Color32::PLACEHOLDER, |section| section.format.color);
                found.push(PaintedText {
                    text: text.galley.text().to_owned(),
                    pos: text.pos,
                    color: text
                        .override_text_color
                        .unwrap_or(if first == Color32::PLACEHOLDER {
                            text.fallback_color
                        } else {
                            first
                        }),
                });
            }
            Shape::Vec(shapes) => shapes.iter().for_each(|shape| walk(shape, found)),
            _ => {}
        }
    }
    let mut found = Vec::new();
    for clipped in &output.shapes {
        walk(&clipped.shape, &mut found);
    }
    found
}

/// A filled circle painted in a frame.
#[derive(Clone, Copy, Debug)]
pub struct PaintedCircle {
    /// Its middle.
    pub center: Pos2,
    /// Its radius.
    pub radius: f32,
    /// Its fill.
    pub fill: Color32,
}

/// Every filled circle `output` painted.
pub fn painted_circles(output: &egui::FullOutput) -> Vec<PaintedCircle> {
    fn walk(shape: &Shape, found: &mut Vec<PaintedCircle>) {
        match shape {
            Shape::Circle(circle) => found.push(PaintedCircle {
                center: circle.center,
                radius: circle.radius,
                fill: circle.fill,
            }),
            Shape::Vec(shapes) => shapes.iter().for_each(|shape| walk(shape, found)),
            _ => {}
        }
    }
    let mut found = Vec::new();
    for clipped in &output.shapes {
        walk(&clipped.shape, &mut found);
    }
    found
}

/// A line, or a line through many points, painted in one colour.
#[derive(Clone, Copy, Debug)]
pub struct PaintedLine {
    /// The box around it.
    pub bounds: Rect,
    /// Its thickness.
    pub width: f32,
    /// Its colour.
    pub color: Color32,
}

/// Every line `output` painted in one colour: line segments, and paths such
/// as a spinner's arc.
pub fn painted_lines(output: &egui::FullOutput) -> Vec<PaintedLine> {
    fn walk(shape: &Shape, found: &mut Vec<PaintedLine>) {
        match shape {
            Shape::LineSegment { points, stroke } => found.push(PaintedLine {
                bounds: Rect::from_two_pos(points[0], points[1]),
                width: stroke.width,
                color: stroke.color,
            }),
            Shape::Path(path) => {
                if let egui::epaint::ColorMode::Solid(color) = path.stroke.color {
                    found.push(PaintedLine {
                        bounds: Rect::from_points(&path.points),
                        width: path.stroke.width,
                        color,
                    });
                }
            }
            Shape::Vec(shapes) => shapes.iter().for_each(|shape| walk(shape, found)),
            _ => {}
        }
    }
    let mut found = Vec::new();
    for clipped in &output.shapes {
        walk(&clipped.shape, &mut found);
    }
    found
}
