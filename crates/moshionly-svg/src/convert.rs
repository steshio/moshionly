//! Walking the `usvg` tree and making layers.
//!
//! Every SVG group becomes a group layer whose box is the box around what is
//! in it. When the group's transform only moves, turns and scales evenly, the
//! group layer carries it as its x, y, rotation and scale, so it can be
//! animated like any other group. A transform that stretches or leans cannot
//! be a layer's, so it is baked into what is inside: groups get a box that
//! fits the result, paths get their points moved, and rectangles and
//! ellipses are turned into paths.
//!
//! `to_local` is the transform that takes the coordinates of what is being
//! converted into the coordinates inside the layer it is going into (origin
//! at that layer's top-left corner).

use moshionly_core::model::{
    BlendMode, CornerRadius, EllipseLayer, Group, ImageLayer, LayerProps, MaskGroup, Paint,
    PathLayer, RectLayer,
};
use moshionly_core::{Affine, Node, NodeData, NodeId};

use crate::frame::{Similarity, affine, place, tidy, unit};
use crate::paint::Frame;
use crate::shape::{self, Recognised, Sub};
use crate::{LeftOut, MAX_DEPTH, MAX_LAYERS};

/// What a walk of the tree collects.
pub(crate) struct Converter {
    /// The layers made so far: a group's layers follow it, and layers of one
    /// parent are in the order they are drawn.
    pub nodes: Vec<Node>,
    pub left_out: LeftOut,
    /// Whether what is being made is the inside of a luminance mask, where a
    /// colour counts for how bright it is.
    pub luminance: bool,
    /// Set when the limit on layers was reached.
    pub too_many: bool,
    /// How many groups and masks deep the walk is.
    depth: usize,
    /// Set when groups were nested deeper than [`MAX_DEPTH`].
    pub too_deep: bool,
    /// Whether all text is drawn as outlines.
    pub outline_text: bool,
    /// The shapes of the luminance mask being made so far: where each is, and
    /// the most it lets through.
    pub mask_shapes: Vec<(usvg::Rect, f64)>,
}

impl Converter {
    pub(crate) fn new(outline_text: bool) -> Self {
        Self {
            nodes: Vec::new(),
            left_out: LeftOut::default(),
            luminance: false,
            too_many: false,
            depth: 0,
            too_deep: false,
            outline_text,
            mask_shapes: Vec::new(),
        }
    }

    /// Adds a layer under `parent`, and returns its id. Siblings keep the
    /// order they are added in, so the index is left for the insert to fill.
    pub(crate) fn push(&mut self, parent: Option<&NodeId>, data: impl Into<NodeData>) -> NodeId {
        let id = NodeId::generate();
        self.nodes.push(Node {
            id: id.clone(),
            parent: parent.cloned(),
            index: String::new(),
            data: data.into(),
        });
        id
    }

    /// Makes the layers for `nodes`, the children of a group.
    pub(crate) fn children(&mut self, parent: &NodeId, nodes: &[usvg::Node], to_local: &Affine) {
        // Every group, clip path and mask goes through here, and each is a
        // few calls deep: past the limit the thread's stack would run out,
        // which ends the whole program.
        if self.depth >= MAX_DEPTH {
            self.too_deep = true;
            return;
        }
        self.depth += 1;
        for node in nodes {
            if self.nodes.len() >= MAX_LAYERS {
                self.too_many = true;
                break;
            }
            match node {
                usvg::Node::Group(group) => self.group(parent, group, to_local),
                usvg::Node::Path(path) => self.path(parent, path, to_local),
                usvg::Node::Image(image) => {
                    self.image(parent, image, to_local, name(image.id(), "Image"));
                }
                usvg::Node::Text(text) => self.text(parent, text, to_local),
            }
        }
        self.depth -= 1;
    }

    fn group(&mut self, parent: &NodeId, group: &usvg::Group, to_local: &Affine) {
        // `<image>` is a group around a picture that places it; the picture
        // alone is the layer.
        if let [usvg::Node::Image(image)] = group.children()
            && crate::is_plain(group)
        {
            let to_local = *to_local * affine(group.transform());
            self.image(parent, image, &to_local, name(group.id(), "Image"));
            return;
        }
        self.group_as(parent, group, to_local, name(group.id(), "Group"));
    }

    /// A group layer, named `label`, for `group` and what is in it.
    pub(crate) fn group_as(
        &mut self,
        parent: &NodeId,
        group: &usvg::Group,
        to_local: &Affine,
        label: String,
    ) {
        let Some(content) = group.stroke_bounding_box() else {
            return;
        };
        self.left_out.filters += group.filters().len();
        let m = *to_local * affine(group.transform());
        let content = (
            f64::from(content.x()),
            f64::from(content.y()),
            f64::from(content.width()),
            f64::from(content.height()),
        );
        let (to_parent, inside, width, height) = if Similarity::of(&m).is_some() {
            let (x, y, w, h) = content;
            (m * Affine::translate(x, y), Affine::translate(-x, -y), w, h)
        } else {
            // Stretched or leaning: the group is the box around the result.
            let r = m.bounds_of(&moshionly_core::Rect::new(
                content.0, content.1, content.2, content.3,
            ));
            (
                Affine::translate(r.x, r.y),
                Affine::translate(-r.x, -r.y) * m,
                r.width,
                r.height,
            )
        };
        let (x, y, rotation, scale) = place(&to_parent, width, height);
        let mut layer = LayerProps::new(label, tidy(x), tidy(y), tidy(width), tidy(height));
        layer.rotation = tidy(rotation);
        layer.scale = (scale * 1e6).round() / 1e6;
        layer.opacity = tidy(f64::from(group.opacity().get()) * 100.0);
        layer.blend_mode = blend_mode(group.blend_mode());

        // Each clip path and mask is a mask group around what it covers: the
        // first child is the shape, and the rest is what shows through it.
        let mut maskers: Vec<Masker<'_>> = Vec::new();
        if let Some(clip) = group.clip_path() {
            maskers.push(Masker::Clip(clip));
            if let Some(more) = clip.clip_path() {
                maskers.push(Masker::Clip(more));
            }
        }
        if let Some(mask) = group.mask() {
            maskers.push(Masker::Mask(mask));
            if let Some(more) = mask.mask() {
                maskers.push(Masker::Mask(more));
            }
        }
        let mut holder = parent.clone();
        let mut outer = Some(layer);
        for masker in maskers {
            let mut layer = outer
                .take()
                .unwrap_or_else(|| LayerProps::new("Masked", 0.0, 0.0, tidy(width), tidy(height)));
            if layer.name.is_empty() {
                layer.name = "Masked".to_owned();
            }
            holder = self.push(Some(&holder), MaskGroup { layer });
            self.masker(&holder, masker, &inside, width, height);
        }
        if let Some(layer) = outer {
            holder = self.push(
                Some(&holder),
                Group {
                    layer,
                    ..Group::default()
                },
            );
        }
        self.children(&holder, group.children(), &inside);
    }

    /// The shape of a clip path or mask, as the first child of a mask group.
    fn masker(
        &mut self,
        parent: &NodeId,
        masker: Masker<'_>,
        inside: &Affine,
        width: f64,
        height: f64,
    ) {
        let (root, to_user, luminance, label) = match masker {
            Masker::Clip(clip) => (clip.root(), affine(clip.transform()), false, "Clip path"),
            Masker::Mask(mask) => (
                mask.root(),
                Affine::IDENTITY,
                mask.kind() == usvg::MaskType::Luminance,
                "Mask",
            ),
        };
        let holder = self.push(
            Some(parent),
            Group {
                layer: LayerProps::new(label, 0.0, 0.0, tidy(width), tidy(height)),
                ..Group::default()
            },
        );
        let before = std::mem::replace(&mut self.luminance, luminance);
        let shapes = std::mem::take(&mut self.mask_shapes);
        self.children(
            &holder,
            root.children(),
            &(*inside * to_user * affine(root.transform())),
        );
        self.mask_shapes = shapes;
        self.luminance = before;
    }

    fn path(&mut self, parent: &NodeId, path: &usvg::Path, to_local: &Affine) {
        if path.fill().is_none() && path.stroke().is_none() {
            return;
        }
        let subs = shape::subpaths(path.data());
        if subs.is_empty() {
            return;
        }
        self.note_mask_shape(path);
        let label = name(path.id(), "");
        let hidden = !path.is_visible();
        let units = unit(to_local);
        let recognised =
            Similarity::of(to_local).and_then(|s| shape::recognise(&subs).map(|shape| (s, shape)));

        if let Some((similarity, recognised)) = recognised {
            // A rectangle or an ellipse, in a box turned by the transform.
            let scale = similarity.scale;
            let (x, y, w, h) = match recognised {
                Recognised::Rect(r, _) | Recognised::Ellipse(r) => (r[0], r[1], r[2], r[3]),
            };
            let (width, height) = (w * scale, h * scale);
            let to_parent =
                *to_local * Affine::translate(x, y) * Affine::scale(1.0 / scale, 1.0 / scale);
            let (px, py, rotation, _) = place(&to_parent, width, height);
            let mut layer = LayerProps::new(
                if label.is_empty() {
                    match recognised {
                        Recognised::Rect(..) => "Rectangle".to_owned(),
                        Recognised::Ellipse(_) => "Ellipse".to_owned(),
                    }
                } else {
                    label
                },
                tidy(px),
                tidy(py),
                tidy(width),
                tidy(height),
            );
            layer.rotation = tidy(rotation);
            layer.hidden = hidden;
            let frame = Frame {
                to_box: Affine::scale(scale, scale) * Affine::translate(-x, -y),
                width,
                height,
            };
            let (fill, stroke) = self.paints(path, units, &frame);
            let data: NodeData = match recognised {
                Recognised::Rect(_, radii) => RectLayer {
                    layer,
                    fill,
                    stroke,
                    corner_radius: CornerRadius::from_radii(radii.map(|r| tidy(r * scale))),
                }
                .into(),
                Recognised::Ellipse(_) => EllipseLayer {
                    layer,
                    fill,
                    stroke,
                    ..EllipseLayer::default()
                }
                .into(),
            };
            self.push(Some(parent), data);
            return;
        }

        // Any other outline: the points are moved by the transform, and the
        // layer is the box around them.
        let moved: Vec<Sub> = subs.iter().map(|sub| sub.transformed(to_local)).collect();
        let Some((x, y, w, h)) = shape::control_box(&moved) else {
            return;
        };
        // A straight line has no width or height; a pixel keeps the numbers
        // finite, as drawing with the pen does.
        let (width, height) = (w.max(1.0), h.max(1.0));
        let frame = Frame {
            to_box: Affine::translate(-x, -y) * *to_local,
            width,
            height,
        };
        let (fill, stroke) = self.paints(path, units, &frame);
        let rule = match path.fill().map(usvg::Fill::rule) {
            Some(usvg::FillRule::EvenOdd) => moshionly_core::model::FillRule::EvenOdd,
            _ => moshionly_core::model::FillRule::NonZero,
        };
        let mut layer = LayerProps::new(
            if label.is_empty() {
                "Path".to_owned()
            } else {
                label
            },
            tidy(x),
            tidy(y),
            tidy(width),
            tidy(height),
        );
        layer.hidden = hidden;
        self.push(
            Some(parent),
            PathLayer {
                layer,
                fill,
                stroke,
                path: shape::path_data(&moved, (x, y, width, height), rule),
            },
        );
    }

    /// The fill and stroke of `path`.
    fn paints(
        &mut self,
        path: &usvg::Path,
        units: f64,
        frame: &Frame,
    ) -> (Option<Paint>, Option<moshionly_core::model::Stroke>) {
        let fill = path.fill().and_then(|fill| self.fill(fill, frame));
        let stroke = path
            .stroke()
            .and_then(|stroke| self.stroke(stroke, units, frame));
        (fill, stroke)
    }

    fn image(&mut self, parent: &NodeId, image: &usvg::Image, to_local: &Affine, label: String) {
        let (media_type, bytes) = match image.kind() {
            usvg::ImageKind::PNG(bytes) => ("image/png", bytes),
            usvg::ImageKind::JPEG(bytes) => ("image/jpeg", bytes),
            usvg::ImageKind::GIF(bytes) => ("image/gif", bytes),
            usvg::ImageKind::WEBP(bytes) => ("image/webp", bytes),
            usvg::ImageKind::SVG(_) => {
                self.left_out.svg_images += 1;
                return;
            }
        };
        let size = image.size();
        let (w, h) = (f64::from(size.width()), f64::from(size.height()));
        let Some(similarity) = Similarity::of(to_local) else {
            // A picture cannot be stretched into a parallelogram.
            self.left_out.pictures += 1;
            return;
        };
        let (width, height) = (w * similarity.scale, h * similarity.scale);
        let to_parent = *to_local * Affine::scale(1.0 / similarity.scale, 1.0 / similarity.scale);
        let (x, y, rotation, _) = place(&to_parent, width, height);
        let mut layer = LayerProps::new(label, tidy(x), tidy(y), tidy(width), tidy(height));
        layer.rotation = tidy(rotation);
        layer.hidden = !image.is_visible();
        self.push(
            Some(parent),
            ImageLayer {
                layer,
                source: moshionly_core::io::data_uri(media_type, bytes),
                fit: moshionly_core::model::ImageFit::Stretch,
                stroke: None,
                corner_radius: CornerRadius::default(),
            },
        );
    }
}

/// A clip path or a mask.
#[derive(Clone, Copy)]
enum Masker<'a> {
    Clip(&'a usvg::ClipPath),
    Mask(&'a usvg::Mask),
}

/// A layer's name from an SVG id; `fallback` when the SVG has none.
pub(crate) fn name(id: &str, fallback: &str) -> String {
    let id = id.trim();
    if id.is_empty() {
        fallback.to_owned()
    } else {
        id.chars().take(120).collect()
    }
}

fn blend_mode(mode: usvg::BlendMode) -> BlendMode {
    use usvg::BlendMode as Svg;
    match mode {
        Svg::Normal => BlendMode::Normal,
        Svg::Multiply => BlendMode::Multiply,
        Svg::Screen => BlendMode::Screen,
        Svg::Overlay => BlendMode::Overlay,
        Svg::Darken => BlendMode::Darken,
        Svg::Lighten => BlendMode::Lighten,
        Svg::ColorDodge => BlendMode::ColorDodge,
        Svg::ColorBurn => BlendMode::ColorBurn,
        Svg::HardLight => BlendMode::HardLight,
        Svg::SoftLight => BlendMode::SoftLight,
        Svg::Difference => BlendMode::Difference,
        Svg::Exclusion => BlendMode::Exclusion,
        Svg::Hue => BlendMode::Hue,
        Svg::Saturation => BlendMode::Saturation,
        Svg::Color => BlendMode::Color,
        Svg::Luminosity => BlendMode::Luminosity,
        // Adding light is closest to screening it.
        Svg::PlusLighter => BlendMode::Screen,
    }
}
