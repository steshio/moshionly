//! Reads back what a frame painted, so a test can say which colour a part of
//! the interface was drawn in without a graphics adapter.

#![allow(dead_code)]

use egui::{Color32, Pos2, Rect, Stroke, epaint::Shape};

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
