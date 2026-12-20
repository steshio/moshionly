//! SVG import: an SVG file or its text, as layers.
//!
//! [`import`] reads an SVG with `usvg` (which resolves styles, `use`,
//! transforms, shapes and gradients) and makes a design in the shape that
//! `moshionly_core::import::insert` takes: a list of nodes whose first node
//! is a group with everything else inside it.
//!
//! - The group is named after the file and is as big as the SVG's view box.
//! - Each SVG group is a group layer; its transform becomes the layer's
//!   position, turn and scale when it can, and is baked into what is inside
//!   when it stretches or leans (see [`convert`]).
//! - Paths become path layers, normalised to their box. A path that is a
//!   rectangle (round corners included) or an ellipse becomes a rectangle or
//!   an ellipse layer.
//! - Fills and strokes keep their colour, opacity, width, caps, joins,
//!   fill rule and linear and radial gradients.
//! - Clip paths and masks become mask groups: the first child is the shape,
//!   the rest is what shows through it. A luminance mask is turned into the
//!   alpha mask that lets the same through.
//! - Text becomes a text layer when it is one style on straight lines, and
//!   outlines otherwise. Pictures inside the SVG become image layers.
//!
//! What has no equivalent is counted in [`LeftOut`], to be told to the person
//! in one sentence.
//!
//! Nothing here touches the document, and nothing reads files other than
//! pictures the SVG refers to by a path inside its own folder (when a folder
//! is given).

mod convert;
mod frame;
mod paint;
mod shape;
mod text;

use std::fmt;
use std::path::PathBuf;
use std::sync::Arc;

use moshionly_core::Node;
use moshionly_core::model::{Group, LayerProps};

use convert::Converter;

/// The biggest SVG file read, in bytes.
pub const MAX_BYTES: usize = 64 * 1024 * 1024;

/// The most layers one SVG may make. A drawing with more is no longer
/// something to animate shape by shape.
pub const MAX_LAYERS: usize = 100_000;

/// How many groups (clip paths and masks count too) may be inside one
/// another. The import runs on a thread with a small stack, and every level
/// uses some of it. Real drawings nest a dozen or two.
pub const MAX_DEPTH: usize = 200;

pub use usvg::fontdb;

/// How to read an SVG.
#[derive(Debug, Clone, Default)]
pub struct Options {
    /// The name of the group that holds the layers: the file's name, or
    /// "Pasted SVG".
    pub name: String,
    /// The folder the SVG is in, so that a picture it refers to by a relative
    /// path can be found. Without it only pictures that are inside the SVG
    /// itself are used.
    pub folder: Option<PathBuf>,
    /// The fonts text is laid out with. Without them, the fonts installed on
    /// this computer are used, and only looked for when the SVG has text.
    pub fonts: Option<Arc<fontdb::Database>>,
    /// Whether to draw all text as outlines, instead of as text layers where
    /// that is possible.
    pub outline_text: bool,
}

/// An SVG turned into layers.
#[derive(Debug, Clone)]
pub struct Import {
    /// The design: the group first, and below it every layer, each after the
    /// layer it is inside. Layers of one parent are in the order they are
    /// drawn, back to front. Ids are fresh; indices are left empty for
    /// `moshionly_core::import::insert` to fill.
    pub nodes: Vec<Node>,
    /// The width of the SVG's view box, in pixels.
    pub width: f64,
    /// The height of the SVG's view box, in pixels.
    pub height: f64,
    /// What could not be brought over.
    pub left_out: LeftOut,
}

impl Import {
    /// How many layers there are, the group included.
    pub fn layer_count(&self) -> usize {
        self.nodes.len()
    }

    /// Moves the group so that its top-left corner is at `(x, y)` in the
    /// layer it will be put in.
    pub fn place(&mut self, x: f64, y: f64) {
        if let Some(layer) = self
            .nodes
            .first_mut()
            .and_then(|node| node.data.layer_mut())
        {
            layer.x = x;
            layer.y = y;
        }
    }
}

/// What an SVG has that layers cannot show, by kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct LeftOut {
    /// Filters: blurs, shadows and the like. The layers are drawn without.
    pub filters: usize,
    /// Pattern fills. Shapes that had one are filled with nothing.
    pub patterns: usize,
    /// Dashed strokes, which are drawn solid.
    pub dashes: usize,
    /// Pictures that are SVGs themselves.
    pub svg_images: usize,
    /// Pictures that are stretched or leaning, which a picture cannot be.
    pub pictures: usize,
    /// Shapes in a luminance mask that are darker than what they are drawn
    /// over, so they cut a hole in it. An alpha mask can only add, so the
    /// hole is not cut.
    pub mask_holes: usize,
}

impl LeftOut {
    /// Whether nothing was left out.
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    /// What was left out, told in a sentence or two such as "3 filters were
    /// left out."; `None` when nothing was. Dashed strokes are only changed,
    /// so they are told as drawn solid.
    pub fn message(&self) -> Option<String> {
        let left_out = say(
            &[
                (self.filters, "filter", "filters"),
                (self.patterns, "pattern fill", "pattern fills"),
                (self.svg_images, "SVG picture", "SVG pictures"),
                (self.pictures, "skewed picture", "skewed pictures"),
                (self.mask_holes, "mask cut-out", "mask cut-outs"),
            ],
            "was left out",
            "were left out",
        );
        let solid = say(
            &[(self.dashes, "dashed stroke", "dashed strokes")],
            "was drawn solid",
            "were drawn solid",
        );
        let sentences: Vec<String> = [left_out, solid].into_iter().flatten().collect();
        (!sentences.is_empty()).then(|| sentences.join(" "))
    }
}

/// "2 filters and 1 pattern fill were left out." for the counts that are not
/// zero; `None` when all are.
fn say(counts: &[(usize, &str, &str)], one_verb: &str, many_verb: &str) -> Option<String> {
    let parts: Vec<String> = counts
        .iter()
        .filter(|(n, ..)| *n > 0)
        .map(|&(n, one, many)| format!("{n} {}", if n == 1 { one } else { many }))
        .collect();
    let listed = match parts.as_slice() {
        [] => return None,
        [only] => only.clone(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    };
    let total: usize = counts.iter().map(|(n, ..)| n).sum();
    Some(format!(
        "{listed} {}.",
        if total == 1 { one_verb } else { many_verb }
    ))
}

/// Why an SVG could not be used.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    /// The data is not an SVG `usvg` can read.
    NotSvg(String),
    /// The SVG draws nothing.
    Empty,
    /// The SVG is bigger than [`MAX_BYTES`].
    TooBig,
    /// The SVG would make more than [`MAX_LAYERS`] layers.
    TooMany,
    /// The SVG has groups inside groups more than [`MAX_DEPTH`] deep.
    TooDeep,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::NotSvg(reason) => write!(f, "this is not an SVG that can be read: {reason}"),
            Error::Empty => f.write_str("this SVG has nothing to draw"),
            Error::TooBig => write!(
                f,
                "this SVG is bigger than {} MB, which is more than can be brought in",
                MAX_BYTES / (1024 * 1024)
            ),
            Error::TooMany => write!(
                f,
                "this SVG has more than {MAX_LAYERS} shapes, which is more than can be brought in"
            ),
            Error::TooDeep => write!(
                f,
                "this SVG has groups more than {MAX_DEPTH} levels deep, which is more than can be brought in"
            ),
        }
    }
}

impl std::error::Error for Error {}

/// Whether `text` looks like SVG code: markup that has an `<svg` element,
/// possibly after an XML declaration, a comment or a doctype.
pub fn looks_like_svg(text: &str) -> bool {
    let text = text.trim_start_matches('\u{feff}').trim_start();
    text.starts_with('<') && text.contains("<svg")
}

/// Reads `data`, an SVG (or an SVGZ, which is one compressed), as layers.
pub fn import(data: &[u8], options: &Options) -> Result<Import, Error> {
    if data.len() > MAX_BYTES {
        return Err(Error::TooBig);
    }
    let usvg_options = usvg::Options {
        resources_dir: options.folder.clone(),
        ..usvg::Options::default()
    };
    let fonts = match &options.fonts {
        Some(database) => {
            let database = Arc::clone(database);
            usvg::FontdbResolver::new(move || database)
        }
        None => usvg::FontdbResolver::system(),
    };
    let resolvers = usvg::Resolvers {
        image_href: images_in(options.folder.is_some()),
        font: &fonts,
    };
    let tree = usvg::Tree::from_data(data, &usvg_options, &resolvers)
        .map_err(|error| Error::NotSvg(error.to_string()))?;
    let (width, height) = (
        f64::from(tree.size().width()),
        f64::from(tree.size().height()),
    );

    let mut converter = Converter::new(options.outline_text);
    let mut group = LayerProps::new(
        if options.name.trim().is_empty() {
            "SVG"
        } else {
            options.name.trim()
        },
        0.0,
        0.0,
        frame::tidy(width),
        frame::tidy(height),
    );
    group.opacity = frame::tidy(f64::from(tree.root().opacity().get()) * 100.0);
    let root = converter.push(
        None,
        Group {
            layer: group,
            // What is outside the view box is not part of the picture.
            clip: true,
            ..Group::default()
        },
    );
    // `usvg` puts the view box's transform on a group of its own, which
    // would be a layer that holds everything and is nothing.
    let (mut inside, mut to_local) = (tree.root(), frame::affine(tree.root().transform()));
    while let [usvg::Node::Group(only)] = inside.children()
        && only.id().is_empty()
        && is_plain(only)
    {
        to_local = to_local * frame::affine(only.transform());
        inside = only;
    }
    converter.children(&root, inside.children(), &to_local);
    if converter.too_many {
        return Err(Error::TooMany);
    }
    if converter.too_deep {
        return Err(Error::TooDeep);
    }
    if converter.nodes.len() < 2 {
        return Err(Error::Empty);
    }
    Ok(Import {
        nodes: converter.nodes,
        width,
        height,
        left_out: converter.left_out,
    })
}

/// Whether a group does nothing but move what is in it.
pub(crate) fn is_plain(group: &usvg::Group) -> bool {
    group.opacity().get() == 1.0
        && group.blend_mode() == usvg::BlendMode::Normal
        && group.clip_path().is_none()
        && group.mask().is_none()
        && group.filters().is_empty()
}

/// How pictures the SVG refers to are found: the ones inside it as `data:`
/// addresses, and, when there is a folder, files below it. Other paths and
/// web addresses are not followed.
fn images_in(has_folder: bool) -> usvg::ImageHrefResolver<'static> {
    let files = usvg::ImageHrefResolver::default_string_resolver();
    usvg::ImageHrefResolver {
        resolve_data: usvg::ImageHrefResolver::default_data_resolver(),
        resolve_string: Box::new(move |href, options, resolvers| {
            let path = std::path::Path::new(href);
            let below = path.is_relative()
                && path
                    .components()
                    .all(|part| matches!(part, std::path::Component::Normal(_)));
            if has_folder && below {
                files(href, options, resolvers)
            } else {
                None
            }
        }),
    }
}
