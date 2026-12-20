//! Text: a text layer when the words are drawn the way a text layer draws
//! them, outlines when they are not.
//!
//! `usvg` has already laid the text out with the fonts it found, and gives
//! the letters as outlines and the box around them. When every letter has
//! the same style and nothing moves them off their line, that box is where a
//! text layer goes: its first line is as tall as the font's own height, and
//! the renderer centres the font's height in the line, so the layer's box
//! starts exactly where the first line does.
//!
//! The outlines are used for everything else: several styles in a line,
//! letters moved or turned one by one, text on a path, spacing stretched to
//! a length, small capitals and underlines.

use moshionly_core::model::{Font, LayerProps, StrokePosition, TextAlign, TextLayer};
use moshionly_core::{Affine, NodeId};

use crate::convert::{Converter, name};
use crate::frame::{Similarity, place, tidy, unit};
use crate::paint::Frame;

impl Converter {
    pub(crate) fn text(&mut self, parent: &NodeId, text: &usvg::Text, to_local: &Affine) {
        if self.outline_text || !self.text_layer(parent, text, to_local) {
            let label = outline_name(text);
            self.group_as(parent, text.flattened(), to_local, label);
        }
    }

    /// Adds a text layer for `text`, when it can be one. Returns whether it
    /// did.
    fn text_layer(&mut self, parent: &NodeId, text: &usvg::Text, to_local: &Affine) -> bool {
        let Some(similarity) = Similarity::of(to_local) else {
            return false;
        };
        let Some(style) = Style::of(text) else {
            return false;
        };
        let chunks = text.chunks();
        let lines: Vec<&str> = chunks.iter().map(usvg::TextChunk::text).collect();
        if lines.iter().all(|line| line.trim().is_empty()) {
            return false;
        }
        let size = f64::from(style.size);
        let bounds = text.bounding_box();
        let (box_x, box_width) = (f64::from(bounds.x()), f64::from(bounds.width()));
        let (bounds_top, bounds_height) = (f64::from(bounds.y()), f64::from(bounds.height()));

        // Where the baselines are, and so how tall a line is.
        let (line_height, top) = if chunks.len() == 1 {
            (bounds_height, bounds_top)
        } else {
            let first = chunks[0].y().map(f64::from);
            let last = chunks[chunks.len() - 1].y().map(f64::from);
            let (Some(first), Some(last)) = (first, last) else {
                return false;
            };
            let step = (last - first) / (chunks.len() - 1) as f64;
            let even = chunks.windows(2).all(|pair| {
                matches!((pair[0].y(), pair[1].y()), (Some(a), Some(b))
                    if (f64::from(b) - f64::from(a) - step).abs() < 0.01 * size.max(1.0))
            });
            // All lines start on one edge, as the box needs.
            let x = chunks[0].x();
            let aligned = chunks.iter().all(|chunk| chunk.x() == x);
            if step <= 0.0 || !even || !aligned {
                return false;
            }
            let font_height = bounds_height - step * (chunks.len() - 1) as f64;
            (step, bounds_top - (step - font_height) / 2.0)
        };
        if line_height <= 0.0 || size <= 0.0 || box_width <= 0.0 {
            return false;
        }
        let scale = similarity.scale;
        let (width, height) = (box_width * scale, line_height * chunks.len() as f64 * scale);
        let to_parent =
            *to_local * Affine::translate(box_x, top) * Affine::scale(1.0 / scale, 1.0 / scale);
        let (x, y, rotation, _) = place(&to_parent, width, height);
        let mut layer = LayerProps::new(
            name(text.id(), &lines.join(" ")),
            tidy(x),
            tidy(y),
            tidy(width),
            tidy(height),
        );
        layer.rotation = tidy(rotation);
        layer.hidden = !style.visible;

        let frame = Frame {
            to_box: Affine::scale(scale, scale) * Affine::translate(-box_x, -top),
            width,
            height,
        };
        let fill = style.fill.and_then(|fill| self.fill(fill, &frame));
        let stroke = style.stroke.and_then(|stroke| {
            let mut stroke = self.stroke(stroke, unit(to_local), &frame)?;
            stroke.position = StrokePosition::Center;
            Some(stroke)
        });
        if fill.is_none() && stroke.is_none() {
            return false;
        }
        self.push(
            Some(parent),
            TextLayer {
                layer,
                fill,
                stroke,
                content: lines.join("\n"),
                font: Font {
                    family: style.family,
                    weight: style.weight,
                    italic: style.italic,
                },
                font_size: tidy(size * scale),
                line_height: tidy(line_height / size * 100.0),
                letter_spacing: tidy(f64::from(style.letter_spacing) / size * 100.0),
                align: style.align,
                ..TextLayer::default()
            },
        );
        true
    }
}

/// What every letter of a text has in common.
struct Style<'a> {
    family: String,
    weight: u16,
    italic: bool,
    size: f32,
    letter_spacing: f32,
    align: TextAlign,
    fill: Option<&'a usvg::Fill>,
    stroke: Option<&'a usvg::Stroke>,
    visible: bool,
}

impl<'a> Style<'a> {
    /// The style of `text`, when it is one style set on lines that run
    /// straight across, and a text layer can draw it.
    fn of(text: &'a usvg::Text) -> Option<Self> {
        let moves = |values: &[f32]| values.iter().any(|v| *v != 0.0);
        if text.writing_mode() != usvg::WritingMode::LeftToRight
            || moves(text.dx())
            || moves(text.dy())
            || moves(text.rotate())
        {
            return None;
        }
        let mut spans = text
            .chunks()
            .iter()
            .flat_map(|chunk| chunk.spans().iter().map(move |span| (chunk, span)));
        let (first_chunk, first) = spans.next()?;
        let usvg::FontFamily::Named(family) = first.font().families().first()? else {
            // "sans-serif" and the like name no font to ask for.
            return None;
        };
        let plain = |span: &usvg::TextSpan| {
            !span.small_caps()
                && span.baseline_shift().is_empty()
                && span.text_length().is_none()
                && span.word_spacing() == 0.0
                && span.decoration().underline().is_none()
                && span.decoration().overline().is_none()
                && span.decoration().line_through().is_none()
        };
        let same_paint = |a: Option<&usvg::Fill>, b: Option<&usvg::Fill>| match (a, b) {
            (None, None) => true,
            (Some(a), Some(b)) => a.paint() == b.paint() && a.opacity() == b.opacity(),
            _ => false,
        };
        let same_stroke = |a: Option<&usvg::Stroke>, b: Option<&usvg::Stroke>| match (a, b) {
            (None, None) => true,
            (Some(a), Some(b)) => {
                a.paint() == b.paint() && a.opacity() == b.opacity() && a.width() == b.width()
            }
            _ => false,
        };
        let mut every = std::iter::once((first_chunk, first)).chain(spans);
        if !every.all(|(chunk, span)| {
            plain(span)
                && chunk.anchor() == first_chunk.anchor()
                && matches!(chunk.text_flow(), usvg::TextFlow::Linear)
                && span.font() == first.font()
                && span.font_size() == first.font_size()
                && span.letter_spacing() == first.letter_spacing()
                && span.is_visible() == first.is_visible()
                && same_paint(span.fill(), first.fill())
                && same_stroke(span.stroke(), first.stroke())
                // One span covers the whole of its chunk's text.
                && span.start() == 0
                && span.end() == chunk.text().len()
        }) {
            return None;
        }
        Some(Style {
            family: family.clone(),
            weight: first.font().weight(),
            italic: first.font().style() != usvg::FontStyle::Normal,
            size: first.font_size().get(),
            letter_spacing: first.letter_spacing(),
            align: match first_chunk.anchor() {
                usvg::TextAnchor::Start => TextAlign::Left,
                usvg::TextAnchor::Middle => TextAlign::Center,
                usvg::TextAnchor::End => TextAlign::Right,
            },
            fill: first.fill(),
            stroke: first.stroke(),
            visible: first.is_visible(),
        })
    }
}

/// The name of the group that holds a text's outlines: the text itself.
fn outline_name(text: &usvg::Text) -> String {
    let words: String = text
        .chunks()
        .iter()
        .map(usvg::TextChunk::text)
        .collect::<Vec<_>>()
        .join(" ");
    name(text.id(), words.trim()).chars().take(60).collect()
}
