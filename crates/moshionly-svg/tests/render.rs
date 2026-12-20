//! Reference pictures: fixtures turned into layers, drawn with the
//! renderer and the bundled fonts, and compared with PNGs committed under
//! `tests/reference/`.
//!
//! This is how `moshionly-render`'s reference tests work, and
//! `MOSHIONLY_UPDATE_REFERENCES=1 cargo test -p moshionly-svg --test render`
//! writes the pictures again after an intended change. Look at every picture
//! that changed before committing it.
//!
//! Both pictures are averaged over each 3 by 3 neighbourhood before they are
//! compared, so the rounding of edge pixels does not matter while a shape
//! that moved, went missing or changed colour does.

use std::path::PathBuf;

use moshionly_core::import::{self, Destination};
use moshionly_core::{Document, NodeId, build, evaluate};
use moshionly_render::{AssetLoader, FontLibrary, RenderOptions, Renderer};
use moshionly_svg::{Import, Options};

const UPDATE: &str = "MOSHIONLY_UPDATE_REFERENCES";

fn crate_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn read(name: &str) -> Import {
    read_with(name, false)
}

/// The fixture `name`, with its text as outlines or not. Text is laid out
/// with the bundled Inter, so that the result does not depend on what is
/// installed.
fn read_with(name: &str, outline_text: bool) -> Import {
    let path = crate_dir()
        .join("tests/fixtures")
        .join(format!("{name}.svg"));
    let data = std::fs::read(&path).unwrap();
    let mut fonts = moshionly_svg::fontdb::Database::new();
    fonts.load_font_data(
        include_bytes!("../../moshionly-render/assets/fonts/Inter-Regular.ttf").to_vec(),
    );
    moshionly_svg::import(
        &data,
        &Options {
            name: name.to_owned(),
            folder: path.parent().map(ToOwned::to_owned),
            fonts: Some(std::sync::Arc::new(fonts)),
            outline_text,
        },
    )
    .unwrap_or_else(|error| panic!("{name}: {error}"))
}

/// A document with one artboard as big as the SVG and the SVG in it.
fn document_with(import: &Import) -> (Document, NodeId) {
    let mut document = Document::new("SVG");
    let (artboard, edits) = build::add_artboard(
        &document,
        "Scene",
        import.width.ceil(),
        import.height.ceil(),
    )
    .unwrap();
    document.apply(&edits).unwrap();
    let imported = import::insert(
        &document,
        &import.nodes,
        &Destination::Into(artboard.clone()),
    )
    .expect("the layers are valid");
    document.apply(&imported.edits).unwrap();
    (document, artboard)
}

/// Draws the SVG on a white artboard at `scale`.
fn draw(import: &Import, scale: f64) -> image::RgbaImage {
    let (document, artboard) = document_with(import);
    let fonts = FontLibrary::bundled();
    let scene = evaluate(&document, &artboard, 0.0, &fonts).unwrap();
    let renderer = Renderer::new(fonts, AssetLoader::default());
    let frame = renderer
        .render(&scene, &RenderOptions::new().with_scale(scale))
        .unwrap();
    image::load_from_memory(&frame.to_png().unwrap())
        .unwrap()
        .into_rgba8()
}

/// How different two pictures may be: levels of a channel that two averaged
/// pixels may differ by, the share of values that may, and the mean
/// difference of every channel.
#[derive(Clone, Copy)]
struct Tolerance {
    pixel: u8,
    share: f64,
    mean: f64,
}

/// Shapes and gradients: Skia draws them the same on every machine.
const SHAPES: Tolerance = Tolerance {
    pixel: 6,
    share: 0.002,
    mean: 0.5,
};

/// Text, whose edges the system's font code draws.
const TEXT: Tolerance = Tolerance {
    pixel: 24,
    share: 0.004,
    mean: 1.5,
};

/// Checks the picture of fixture `name` against its reference.
fn check(name: &str, scale: f64, tolerance: Tolerance) {
    let actual = draw(&read(name), scale);
    let reference = crate_dir()
        .join("tests/reference")
        .join(format!("{name}.png"));
    if std::env::var_os(UPDATE).is_some() {
        actual.save(&reference).unwrap();
        println!("wrote {}", reference.display());
        return;
    }
    let expected = image::open(&reference)
        .unwrap_or_else(|error| {
            panic!(
                "{}: {error}; run with {UPDATE}=1 to write it",
                reference.display()
            )
        })
        .into_rgba8();
    if let Err(problem) = compare(&actual, &expected, tolerance) {
        let out = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("{name}.actual.png"));
        actual.save(&out).unwrap();
        panic!(
            "{name} differs from {}: {problem}\nwhat was drawn: {}",
            reference.display(),
            out.display()
        );
    }
}

fn compare(
    actual: &image::RgbaImage,
    expected: &image::RgbaImage,
    tolerance: Tolerance,
) -> Result<(), String> {
    if actual.dimensions() != expected.dimensions() {
        return Err(format!(
            "the sizes differ: {:?} drawn, {:?} expected",
            actual.dimensions(),
            expected.dimensions()
        ));
    }
    let (width, height) = actual.dimensions();
    let values = (width * height * 4) as f64;
    let mean = actual
        .as_raw()
        .iter()
        .zip(expected.as_raw())
        .map(|(a, b)| f64::from(a.abs_diff(*b)))
        .sum::<f64>()
        / values;
    let (soft_actual, soft_expected) = (average(actual), average(expected));
    let differing = soft_actual
        .iter()
        .zip(&soft_expected)
        .filter(|(a, b)| a.abs_diff(**b) > tolerance.pixel)
        .count();
    let share = differing as f64 / values;
    if share > tolerance.share || mean > tolerance.mean {
        Err(format!(
            "{:.3}% of the values differ by more than {} (allowed {:.3}%); mean difference \
             {mean:.3} (allowed {})",
            share * 100.0,
            tolerance.pixel,
            tolerance.share * 100.0,
            tolerance.mean
        ))
    } else {
        Ok(())
    }
}

/// Each channel averaged with its 3 by 3 neighbourhood.
fn average(image: &image::RgbaImage) -> Vec<u8> {
    let (width, height) = image.dimensions();
    let pixels = image.as_raw();
    let mut out = vec![0u8; pixels.len()];
    for y in 0..height {
        for x in 0..width {
            let mut sum = [0u32; 4];
            let mut count = 0;
            for ny in y.saturating_sub(1)..=(y + 1).min(height - 1) {
                for nx in x.saturating_sub(1)..=(x + 1).min(width - 1) {
                    let at = ((ny * width + nx) * 4) as usize;
                    for (total, value) in sum.iter_mut().zip(&pixels[at..at + 4]) {
                        *total += u32::from(*value);
                    }
                    count += 1;
                }
            }
            let at = ((y * width + x) * 4) as usize;
            for (channel, total) in out[at..at + 4].iter_mut().zip(sum) {
                *channel = ((total + count / 2) / count) as u8;
            }
        }
    }
    out
}

#[test]
fn an_icon_is_drawn_as_the_svg_draws_it() {
    check("icon", 4.0, SHAPES);
}

#[test]
fn a_logo_with_gradients_is_drawn_as_the_svg_draws_it() {
    check("logo", 2.0, SHAPES);
}

#[test]
fn transforms_clip_paths_and_masks_are_drawn_as_the_svg_draws_them() {
    check("transforms", 2.0, SHAPES);
}

#[test]
fn text_is_drawn_as_the_svg_draws_it() {
    check("words", 2.0, TEXT);
}

/// Letters drawn as text and as outlines differ along their edges, where the
/// system's font code and Skia's path code round differently; a letter that
/// moved or changed size differs far more.
const TEXT_AGAINST_OUTLINES: Tolerance = Tolerance {
    pixel: 48,
    share: 0.02,
    mean: 2.0,
};

#[test]
fn text_layers_sit_where_the_outlines_of_the_same_words_sit() {
    let layers = draw(&read_with("words", false), 3.0);
    let outlines = draw(&read_with("words", true), 3.0);
    compare(&layers, &outlines, TEXT_AGAINST_OUTLINES).unwrap_or_else(|problem| {
        let out = PathBuf::from(env!("CARGO_TARGET_TMPDIR"));
        layers.save(out.join("words.layers.png")).unwrap();
        outlines.save(out.join("words.outlines.png")).unwrap();
        panic!("{problem}; pictures in {}", out.display());
    });

    // The comparison would notice a layer one pixel off.
    let mut moved = read_with("words", false);
    for node in &mut moved.nodes {
        if let moshionly_core::NodeData::Text(text) = &mut node.data {
            text.layer.y += 1.0;
        }
    }
    assert!(compare(&draw(&moved, 3.0), &outlines, TEXT_AGAINST_OUTLINES).is_err());
}
