//! A picture of a word set in a family: what a font menu shows beside each
//! name.
//!
//! The picture is white ink on a transparent ground, so one picture serves
//! any text colour: the menu tints it when it draws it. The baseline is
//! always one font size below the top, whatever the font's own ascent and
//! descent, so names set in different fonts line up in a list. It is made without
//! storing anything in the layout cache the canvas uses, so drawing the
//! names of hundreds of fonts leaves the text on the canvas where it was.

use moshionly_core::model::{Font, TextAlign};
use moshionly_core::scene::TextStyle;
use skia_safe as sk;

use crate::fonts::FontLibrary;
use crate::frame::{BYTES_PER_PIXEL, Frame};
use crate::text;

/// How tall a line of a sample is, as a multiple of its font size. Tall
/// enough for the long strokes of most fonts.
const LINE_HEIGHT: f64 = 1.4;

/// Space left on each side of the ink, in points, for its soft edge.
const MARGIN: f64 = 1.0;

impl FontLibrary {
    /// Draws `text` in `family`, regular weight and upright, as white
    /// ink on a transparent ground: one line, `font_size` points tall,
    /// at `scale` pixels to the point, no wider than `max_width` points.
    ///
    /// Returns `None` when the library does not have the family (the
    /// sample would show the default family under another family's name),
    /// when there is nothing to draw, or when the picture would be empty.
    pub fn sample(
        &self,
        family: &str,
        text: &str,
        font_size: f64,
        scale: f64,
        max_width: f64,
    ) -> Option<Frame> {
        let usable = |value: f64| value.is_finite() && value > 0.0;
        if !(usable(font_size) && usable(scale) && usable(max_width))
            || text.trim().is_empty()
            || !self.has_family(family)
        {
            return None;
        }
        let style = TextStyle {
            font: Font {
                family: family.to_owned(),
                ..Font::default()
            },
            font_size,
            line_height: font_size * LINE_HEIGHT,
            letter_spacing: 0.0,
            align: TextAlign::Left,
        };
        // Laid out here and not through `layout`: that one remembers what
        // it lays out, and a menu of every installed font would push the
        // canvas's own texts out of it.
        let block = text::lay_out(&mut self.state(), text, &style, None);
        if !block.width.is_finite() || block.width <= 0.0 {
            return None;
        }

        // Fonts put their baseline at different heights in a line; the
        // picture puts every one a font size from the top.
        let baseline = block
            .runs
            .first()
            .and_then(|run| run.positions.first())
            .map_or(font_size as f32, |position| position.y);
        let wide = (block.width + 2.0 * MARGIN).min(max_width);
        let width = (wide * scale).ceil() as u32;
        let height = (style.line_height * scale).ceil() as u32;
        let mut frame = Frame::new(width, height).ok()?;
        let info = sk::ImageInfo::new(
            (width as i32, height as i32),
            sk::ColorType::RGBA8888,
            sk::AlphaType::Premul,
            None,
        );
        let row_bytes = width as usize * BYTES_PER_PIXEL;
        {
            let mut surface =
                sk::surfaces::wrap_pixels(&info, frame.premultiplied_mut(), row_bytes, None)?;
            let canvas = surface.canvas();
            canvas.scale((scale as f32, scale as f32));
            let mut paint = sk::Paint::default();
            paint.set_anti_alias(true);
            paint.set_color(sk::Color::WHITE);
            let origin = sk::Point::new(MARGIN as f32, font_size as f32 - baseline);
            for run in &block.runs {
                canvas.draw_glyphs_at(
                    &run.glyphs,
                    run.positions.as_slice(),
                    origin,
                    &run.font,
                    &paint,
                );
            }
        }
        Some(frame)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ink(frame: &Frame) -> usize {
        frame
            .premultiplied()
            .as_chunks::<BYTES_PER_PIXEL>()
            .0
            .iter()
            .filter(|pixel| pixel[3] > 0)
            .count()
    }

    #[test]
    fn a_sample_is_white_ink_on_a_clear_ground() {
        let library = FontLibrary::bundled();
        let frame = library
            .sample("Inter", "Inter", 15.0, 2.0, 200.0)
            .expect("Inter is bundled");
        assert_eq!(frame.height(), (15.0_f64 * LINE_HEIGHT * 2.0).ceil() as u32);
        assert!(
            frame.width() > 20 && frame.width() <= 400,
            "{}",
            frame.width()
        );
        assert!(ink(&frame) > 100, "something is drawn");
        // White ink: every colour channel equals the alpha it is premultiplied by.
        for pixel in frame.premultiplied().as_chunks::<BYTES_PER_PIXEL>().0 {
            assert!(pixel[0] == pixel[3] && pixel[1] == pixel[3] && pixel[2] == pixel[3]);
        }
        // The corners are clear.
        assert_eq!(&frame.premultiplied()[..4], &[0, 0, 0, 0]);
    }

    #[test]
    fn the_baseline_is_a_font_size_from_the_top_so_names_line_up() {
        let library = FontLibrary::bundled();
        // An H stands on the baseline: its last row of ink is just above it.
        let frame = library.sample("Inter", "H", 40.0, 1.0, 100.0).unwrap();
        let width = frame.width() as usize;
        let last_inked = frame
            .premultiplied()
            .as_chunks::<BYTES_PER_PIXEL>()
            .0
            .iter()
            .enumerate()
            .filter(|(_, pixel)| pixel[3] > 128)
            .map(|(n, _)| n / width)
            .max()
            .expect("the H has ink");
        assert!((38..=39).contains(&last_inked), "{last_inked}");
        assert!(frame.height() > 40 + 10, "room below it for descenders");
    }

    #[test]
    fn a_sample_is_cut_at_the_width_it_is_given() {
        let library = FontLibrary::bundled();
        let long = "Inter Inter Inter Inter Inter Inter Inter Inter";
        let narrow = library.sample("Inter", long, 15.0, 1.0, 60.0).unwrap();
        assert_eq!(narrow.width(), 60);
        let whole = library.sample("Inter", long, 15.0, 1.0, 600.0).unwrap();
        assert!(whole.width() > 200, "{}", whole.width());
    }

    #[test]
    fn nothing_is_drawn_for_a_family_that_is_not_there_or_a_blank_text() {
        let library = FontLibrary::bundled();
        assert!(
            library
                .sample("No Such Family", "Hello", 15.0, 1.0, 100.0)
                .is_none()
        );
        assert!(library.sample("Inter", "   ", 15.0, 1.0, 100.0).is_none());
        assert!(library.sample("Inter", "Hi", 0.0, 1.0, 100.0).is_none());
        assert!(
            library
                .sample("Inter", "Hi", 15.0, f64::NAN, 100.0)
                .is_none()
        );
        assert!(library.sample("Inter", "Hi", 15.0, 1.0, 0.0).is_none());
        // Names match ignoring case, as fonts are found.
        assert!(library.sample("inter", "Hi", 15.0, 1.0, 100.0).is_some());
    }

    #[test]
    fn samples_do_not_fill_the_canvas_text_cache() {
        let library = FontLibrary::bundled();
        let before = library.state().layouts.len();
        for n in 0..40 {
            let word = format!("Sample {n}");
            library.sample("Inter", &word, 15.0, 1.0, 100.0).unwrap();
        }
        assert_eq!(library.state().layouts.len(), before);
    }
}
