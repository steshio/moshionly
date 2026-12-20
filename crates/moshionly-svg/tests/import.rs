//! What an SVG becomes, layer by layer: names, kinds, boxes, paints, masks,
//! what is left out, what is refused, and how fast a big drawing goes.

use std::time::{Duration, Instant};

use moshionly_core::import::{self, Destination};
use moshionly_core::model::{CornerRadius, FillRule, Gradient, Paint, StrokeCap, StrokeJoin};
use moshionly_core::{Document, Node, NodeData, build};
use moshionly_svg::{Error, Import, LeftOut, Options, import as import_svg, looks_like_svg};

fn fixture(name: &str) -> Vec<u8> {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(format!("{name}.svg"));
    std::fs::read(path).unwrap()
}

fn read(name: &str) -> Import {
    import_svg(
        &fixture(name),
        &Options {
            name: format!("{name}.svg"),
            ..Options::default()
        },
    )
    .unwrap()
}

fn read_text(svg: &str) -> Result<Import, Error> {
    import_svg(svg.as_bytes(), &Options::default())
}

/// The layer called `name`.
fn layer<'a>(import: &'a Import, name: &str) -> &'a Node {
    import
        .nodes
        .iter()
        .find(|node| node.data.layer().is_some_and(|layer| layer.name == name))
        .unwrap_or_else(|| panic!("no layer called {name}"))
}

fn kind(node: &Node) -> &'static str {
    match &node.data {
        NodeData::Group(_) => "group",
        NodeData::MaskGroup(_) => "mask group",
        NodeData::Rect(_) => "rectangle",
        NodeData::Ellipse(_) => "ellipse",
        NodeData::Path(_) => "path",
        NodeData::Text(_) => "text",
        NodeData::Image(_) => "image",
        _ => "something else",
    }
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-3
}

/// The layers directly in `parent`, in the order they are drawn.
fn children<'a>(import: &'a Import, parent: &Node) -> Vec<&'a Node> {
    import
        .nodes
        .iter()
        .filter(|node| node.parent.as_ref() == Some(&parent.id))
        .collect()
}

#[test]
fn the_group_is_named_after_the_file_and_is_as_big_as_the_view_box() {
    let icon = read("icon");
    let root = &icon.nodes[0];
    assert_eq!(root.parent, None);
    let layer = root.data.layer().unwrap();
    assert_eq!(layer.name, "icon.svg");
    assert_eq!((layer.width, layer.height), (48.0, 48.0));
    assert_eq!((icon.width, icon.height), (48.0, 48.0));
    assert!(matches!(&root.data, NodeData::Group(group) if group.clip));
    assert!(icon.left_out.is_empty());
}

#[test]
fn a_rectangle_with_round_corners_is_a_rectangle_layer_with_its_radius() {
    let icon = read("icon");
    let frame = layer(&icon, "Frame");
    let NodeData::Rect(rect) = &frame.data else {
        panic!("a {}", kind(frame));
    };
    // The 24 unit view box is drawn at 48 pixels, so everything is twice as big.
    assert_eq!(
        (
            rect.layer.x,
            rect.layer.y,
            rect.layer.width,
            rect.layer.height
        ),
        (6.0, 8.0, 36.0, 32.0)
    );
    assert_eq!(rect.corner_radius, CornerRadius::Uniform(6.0));
    let stroke = rect.stroke.as_ref().unwrap();
    assert_eq!(stroke.width, 4.0);
    assert_eq!(
        (stroke.cap, stroke.join),
        (StrokeCap::Round, StrokeJoin::Round)
    );
    assert_eq!(rect.fill, None);
}

#[test]
fn a_circle_is_an_ellipse_and_a_drawn_line_is_a_path() {
    let icon = read("icon");
    let NodeData::Ellipse(dot) = &layer(&icon, "Dot").data else {
        panic!("not an ellipse");
    };
    assert_eq!(
        (dot.layer.x, dot.layer.y, dot.layer.width, dot.layer.height),
        (33.0, 9.0, 6.0, 6.0)
    );
    assert!(dot.stroke.is_none(), "stroke=\"none\" is no stroke");
    let NodeData::Path(check) = &layer(&icon, "Check").data else {
        panic!("not a path");
    };
    let line = &check.path.subpaths[0];
    assert_eq!(line.anchors.len(), 3);
    assert!(!line.closed);
    // The path is normalised to its own box.
    for anchor in &line.anchors {
        assert!((0.0..=1.0).contains(&anchor.point[0]) && (0.0..=1.0).contains(&anchor.point[1]));
    }
    // The line starts 3 of the 5.5 down its box.
    assert!(near(line.anchors[0].point[0], 0.0) && near(line.anchors[0].point[1], 3.0 / 5.5));
}

#[test]
fn a_group_keeps_its_opacity_and_its_layers_in_drawing_order() {
    let logo = read("logo");
    let badge = layer(&logo, "Badge");
    assert_eq!(badge.data.layer().unwrap().opacity, 90.0);
    let names: Vec<&str> = children(&logo, badge)
        .iter()
        .map(|node| node.data.layer().unwrap().name.as_str())
        .collect();
    assert_eq!(names, ["Plate", "Glow", "Ring", "Spark"]);
}

#[test]
fn gradients_are_kept_in_the_unit_square_of_the_layer() {
    let logo = read("logo");
    let NodeData::Rect(plate) = &layer(&logo, "Plate").data else {
        panic!("not a rectangle");
    };
    assert_eq!(plate.corner_radius, CornerRadius::Uniform(16.0));
    let Some(Paint::Gradient(Gradient::LinearGradient(sun))) = &plate.fill else {
        panic!("not a linear gradient");
    };
    // From the corner of the SVG to the opposite corner, in a plate that
    // starts at (10, 10) and is 180 by 100.
    assert!(near(sun.start[0], -10.0 / 180.0) && near(sun.start[1], -10.0 / 100.0));
    assert!(near(sun.end[0], 190.0 / 180.0) && near(sun.end[1], 110.0 / 100.0));
    assert_eq!(sun.stops.len(), 2);
    assert_eq!(sun.stops[0].color.r, 0x6C);

    let NodeData::Ellipse(glow) = &layer(&logo, "Glow").data else {
        panic!("not an ellipse");
    };
    let Some(Paint::Gradient(Gradient::RadialGradient(glow))) = &glow.fill else {
        panic!("not a radial gradient");
    };
    assert!(near(glow.center[0], 0.5) && near(glow.center[1], 0.5));
    assert!(near(glow.radius[0], 0.5) && near(glow.radius[1], 0.5));
    assert_eq!(glow.stops[0].color.a, 230, "0.9 of 255");
    assert_eq!(glow.stops[1].color.a, 0);
}

#[test]
fn the_fill_rule_and_a_stroke_on_an_ellipse_are_kept() {
    let logo = read("logo");
    let NodeData::Path(ring) = &layer(&logo, "Ring").data else {
        panic!("a {}", kind(layer(&logo, "Ring")));
    };
    assert_eq!(ring.path.fill_rule, FillRule::EvenOdd);
    assert_eq!(ring.path.subpaths.len(), 2);
    let NodeData::Ellipse(spark) = &layer(&logo, "Spark").data else {
        panic!("not an ellipse");
    };
    assert_eq!(spark.stroke.as_ref().unwrap().width, 2.0);
}

#[test]
fn a_turn_and_an_even_scale_on_a_group_are_the_layers_own() {
    let transforms = read("transforms");
    let turned = layer(&transforms, "Turned").data.layer().unwrap();
    assert!(near(turned.rotation, 20.0));
    assert!(near(turned.scale, 1.5));
    // Inside, the card is where it was drawn before the turn.
    let card = layer(&transforms, "Card").data.layer().unwrap();
    assert_eq!(
        (card.x, card.y, card.width, card.height),
        (0.0, 0.0, 60.0, 40.0)
    );
}

#[test]
fn a_stretch_is_baked_into_what_is_inside() {
    let transforms = read("transforms");
    let stretched = layer(&transforms, "Stretched");
    let group = stretched.data.layer().unwrap();
    assert_eq!((group.rotation, group.scale), (0.0, 1.0));
    // 30 by 30 scaled by 2 across and 0.5 down.
    assert!(near(group.width, 60.0) && near(group.height, 15.0));
    // A circle squashed to an oval is no longer a circle layer's turn and
    // scale, so it is a path with the squash in its points.
    let squashed = layer(&transforms, "Squashed");
    let NodeData::Path(squashed) = &squashed.data else {
        panic!("a {}", kind(squashed));
    };
    assert!(near(squashed.layer.width, 32.0) && near(squashed.layer.height, 8.0));
}

#[test]
fn a_clip_path_and_a_mask_are_mask_groups_with_the_shape_first() {
    let transforms = read("transforms");
    for (name, shape) in [("Clipped", "Clip path"), ("Masked", "Mask")] {
        let masked = layer(&transforms, name);
        assert_eq!(kind(masked), "mask group", "{name}");
        let inside = children(&transforms, masked);
        let first = inside[0].data.layer().unwrap();
        assert_eq!(first.name, shape);
        assert_eq!(kind(inside[0]), "group");
        assert!(inside.len() >= 2, "the picture follows the shape");
    }
}

#[test]
fn a_luminance_mask_lets_through_as_much_as_it_is_bright() {
    let transforms = read("transforms");
    let mask = layer(&transforms, "Mask");
    let NodeData::Rect(rect) = &children(&transforms, mask)[0].data else {
        panic!("not a rectangle");
    };
    let Some(Paint::Gradient(Gradient::LinearGradient(ramp))) = &rect.fill else {
        panic!("not a gradient");
    };
    // White became opaque black and black became nothing.
    assert_eq!((ramp.stops[0].color.r, ramp.stops[0].color.a), (0, 255));
    assert_eq!(ramp.stops[1].color.a, 0);
}

/// A red square seen through a mask with `content`.
fn masked_by(content: &str, units: &str) -> LeftOut {
    read_text(&format!(
        "<svg xmlns='http://www.w3.org/2000/svg' width='200' height='200'>\
         <mask id='m' maskContentUnits='{units}'>{content}</mask>\
         <rect width='200' height='200' fill='red' mask='url(#m)'/></svg>"
    ))
    .unwrap()
    .left_out
}

#[test]
fn a_dark_shape_cutting_a_hole_in_a_light_one_in_a_luminance_mask_is_counted() {
    let cut_out = "<rect width='200' height='200' fill='white'/>\
                   <rect x='50' y='50' width='100' height='100' fill='black'/>";
    let counted = LeftOut {
        mask_holes: 1,
        ..LeftOut::default()
    };
    assert_eq!(masked_by(cut_out, "userSpaceOnUse"), counted);
    let relative = "<rect width='1' height='1' fill='white'/>\
                    <rect x='.25' y='.25' width='.5' height='.5' fill='black'/>";
    assert_eq!(masked_by(relative, "objectBoundingBox"), counted);
    assert_eq!(counted.message().unwrap(), "1 mask cut-out was left out.");
    // A grey cuts less than black does, and a fade out cuts too.
    let grey = cut_out.replace("black", "#808080");
    assert_eq!(masked_by(&grey, "userSpaceOnUse"), counted);
    let fade = "<linearGradient id='g'><stop stop-color='white'/><stop offset='1' stop-color='black'/></linearGradient>\
                <rect width='200' height='200' fill='white'/>\
                <rect width='200' height='200' fill='url(#g)'/>";
    assert_eq!(masked_by(fade, "userSpaceOnUse"), counted);
}

#[test]
fn a_luminance_mask_that_only_adds_light_has_nothing_to_count() {
    for content in [
        // The dark shape comes first and the light one covers it.
        "<rect x='50' y='50' width='100' height='100' fill='black'/>\
         <rect width='200' height='200' fill='white'/>",
        // The dark shape is somewhere else.
        "<rect width='100' height='200' fill='white'/>\
         <rect x='120' width='60' height='60' fill='black'/>",
        // Light on light, and a faint light.
        "<rect width='200' height='200' fill='white'/>\
         <rect x='50' y='50' width='100' height='100' fill='white' fill-opacity='.5'/>",
        // A dark shape that is not drawn.
        "<rect width='200' height='200' fill='white'/>\
         <rect x='50' y='50' width='100' height='100' fill='black' fill-opacity='0'/>",
        // A mask of one shape.
        "<rect width='200' height='200' fill='#808080'/>",
    ] {
        assert!(masked_by(content, "userSpaceOnUse").is_empty(), "{content}");
    }
}

#[test]
fn text_with_one_style_becomes_a_text_layer_and_the_rest_outlines() {
    let svg = |extra: &str| {
        format!(
            "<svg xmlns='http://www.w3.org/2000/svg' width='200' height='80'>\
             <text id='T' x='10' y='40' font-family='Inter' font-size='20' {extra}>Hello</text></svg>"
        )
    };
    let mut fonts = moshionly_svg::fontdb::Database::new();
    fonts.load_font_data(
        include_bytes!("../../moshionly-render/assets/fonts/Inter-Regular.ttf").to_vec(),
    );
    let options = |outline_text| Options {
        fonts: Some(std::sync::Arc::new(fonts.clone())),
        outline_text,
        ..Options::default()
    };
    let text = import_svg(svg("").as_bytes(), &options(false)).unwrap();
    let NodeData::Text(hello) = &layer(&text, "T").data else {
        panic!("a {}", kind(layer(&text, "T")));
    };
    assert_eq!(hello.content, "Hello");
    assert_eq!(hello.font_size, 20.0);

    let outlined = import_svg(svg("").as_bytes(), &options(true)).unwrap();
    assert_eq!(kind(layer(&outlined, "T")), "group");
    assert!(
        children(&outlined, layer(&outlined, "T"))
            .iter()
            .all(|node| kind(node) == "path")
    );

    // Underlined text has a line a text layer cannot draw.
    let underlined = import_svg(
        svg("text-decoration='underline'").as_bytes(),
        &options(false),
    )
    .unwrap();
    assert_eq!(kind(layer(&underlined, "T")), "group");
}

#[test]
fn filters_patterns_and_dashes_are_counted_and_told_in_a_sentence() {
    let svg = "<svg xmlns='http://www.w3.org/2000/svg' width='100' height='100'>\
        <defs>\
          <filter id='b'><feGaussianBlur stdDeviation='2'/></filter>\
          <pattern id='p' width='4' height='4' patternUnits='userSpaceOnUse'><rect width='2' height='2'/></pattern>\
        </defs>\
        <rect width='10' height='10' filter='url(#b)'/>\
        <rect x='20' width='10' height='10' filter='url(#b)'/>\
        <rect x='40' width='10' height='10' filter='url(#b)'/>\
        <rect y='50' width='10' height='10' fill='url(#p)'/>\
        <rect y='70' width='10' height='10' fill='none' stroke='red' stroke-dasharray='2 2'/>\
        </svg>";
    let import = read_text(svg).unwrap();
    assert_eq!(
        import.left_out,
        LeftOut {
            filters: 3,
            patterns: 1,
            dashes: 1,
            ..LeftOut::default()
        }
    );
    assert_eq!(
        import.left_out.message().unwrap(),
        "3 filters and 1 pattern fill were left out. 1 dashed stroke was drawn solid."
    );
}

#[test]
fn a_shape_filled_with_a_pattern_stays_as_a_layer_without_a_fill() {
    let import = read_text(
        "<svg xmlns='http://www.w3.org/2000/svg' width='20' height='20'>\
         <defs><pattern id='p' width='4' height='4' patternUnits='userSpaceOnUse'>\
         <rect width='2' height='2'/></pattern></defs>\
         <rect id='Swatch' width='10' height='10' fill='url(#p)'/></svg>",
    )
    .unwrap();
    let NodeData::Rect(swatch) = &layer(&import, "Swatch").data else {
        panic!("not a rectangle");
    };
    assert_eq!(swatch.fill, None);
    assert_eq!(import.left_out.patterns, 1);
}

#[test]
fn one_thing_left_out_is_told_in_the_singular_and_nothing_left_out_is_not_told() {
    let left_out = LeftOut {
        filters: 1,
        ..LeftOut::default()
    };
    assert_eq!(left_out.message().unwrap(), "1 filter was left out.");
    assert_eq!(LeftOut::default().message(), None);
}

#[test]
fn a_hidden_shape_is_a_hidden_layer() {
    let import = read_text(
        "<svg xmlns='http://www.w3.org/2000/svg' width='20' height='20'>\
         <rect id='Gone' width='10' height='10' visibility='hidden'/>\
         <rect id='Here' width='10' height='10'/></svg>",
    )
    .unwrap();
    assert!(layer(&import, "Gone").data.layer().unwrap().hidden);
    assert!(!layer(&import, "Here").data.layer().unwrap().hidden);
}

#[test]
fn a_picture_inside_the_svg_is_an_image_layer_and_a_path_outside_is_not_followed() {
    let png = {
        let mut bytes = Vec::new();
        let picture = image::RgbaImage::from_pixel(2, 2, image::Rgba([200, 30, 30, 255]));
        picture
            .write_to(
                &mut std::io::Cursor::new(&mut bytes),
                image::ImageFormat::Png,
            )
            .unwrap();
        bytes
    };
    let uri = moshionly_core::io::data_uri("image/png", &png);
    let svg = format!(
        "<svg xmlns='http://www.w3.org/2000/svg' xmlns:xlink='http://www.w3.org/1999/xlink' \
         width='40' height='40'>\
         <image id='Inside' x='4' y='6' width='20' height='10' href='{uri}'/>\
         <image id='Away' width='10' height='10' href='../secret.png'/>\
         <image id='Absolute' width='10' height='10' href='/etc/hosts'/>\
         </svg>"
    );
    let import = read_text(&svg).unwrap();
    let NodeData::Image(picture) = &layer(&import, "Inside").data else {
        panic!("not an image");
    };
    assert!(picture.source.starts_with("data:image/png;base64,"));
    // A square picture in a wide box is fitted and centred, as an SVG does.
    assert_eq!(
        (
            picture.layer.x,
            picture.layer.y,
            picture.layer.width,
            picture.layer.height
        ),
        (9.0, 6.0, 10.0, 10.0)
    );
    let images = import
        .nodes
        .iter()
        .filter(|node| matches!(node.data, NodeData::Image(_)))
        .count();
    assert_eq!(images, 1, "only the picture inside the file is brought in");
}

#[test]
fn text_that_is_not_an_svg_or_has_nothing_to_draw_is_refused() {
    assert!(matches!(
        read_text("not even markup"),
        Err(Error::NotSvg(_))
    ));
    assert!(matches!(read_text("<html></html>"), Err(Error::NotSvg(_))));
    assert_eq!(
        read_text("<svg xmlns='http://www.w3.org/2000/svg' width='10' height='10'/>").unwrap_err(),
        Error::Empty
    );
    assert_eq!(
        read_text(
            "<svg xmlns='http://www.w3.org/2000/svg' width='10' height='10'>\
             <rect width='5' height='5' fill='none'/></svg>"
        )
        .unwrap_err(),
        Error::Empty,
        "a shape with neither fill nor stroke draws nothing"
    );
}

#[test]
fn an_svg_over_the_size_limit_is_refused_before_it_is_read() {
    let big = vec![b' '; moshionly_svg::MAX_BYTES + 1];
    assert_eq!(
        import_svg(&big, &Options::default()).unwrap_err(),
        Error::TooBig
    );
}

#[test]
fn svg_code_is_told_from_other_text() {
    assert!(looks_like_svg("<svg xmlns='http://www.w3.org/2000/svg'/>"));
    assert!(looks_like_svg(
        "\u{feff}<?xml version='1.0'?>\n<!-- hi -->\n<svg></svg>"
    ));
    assert!(looks_like_svg("  \n<svg viewBox='0 0 1 1'>"));
    assert!(!looks_like_svg("a <svg> in a sentence"));
    assert!(!looks_like_svg("<html><body>no vector here</body></html>"));
    assert!(!looks_like_svg(""));
}

#[test]
fn a_compressed_svg_is_read_like_the_plain_one() {
    // `gzip` of a small SVG, as an .svgz file is.
    let plain = fixture("icon");
    let compressed = {
        use std::io::Write;
        let mut gzip = std::process::Command::new("gzip")
            .arg("-c")
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        let mut stdin = gzip.stdin.take().unwrap();
        let input = plain.clone();
        let writer = std::thread::spawn(move || stdin.write_all(&input).unwrap());
        let output = gzip.wait_with_output().unwrap();
        writer.join().unwrap();
        output.stdout
    };
    assert_ne!(compressed, plain);
    let from_plain = import_svg(&plain, &Options::default()).unwrap();
    let from_compressed = import_svg(&compressed, &Options::default()).unwrap();
    assert_eq!(from_compressed.layer_count(), from_plain.layer_count());
}

#[test]
fn placing_the_import_moves_its_group() {
    let mut icon = read("icon");
    icon.place(120.0, 80.0);
    let root = icon.nodes[0].data.layer().unwrap();
    assert_eq!((root.x, root.y), (120.0, 80.0));
}

/// A drawing of `shapes` rectangles, about as many as a detailed map has.
fn busy_drawing(shapes: usize) -> String {
    use std::fmt::Write;
    let mut svg =
        String::from("<svg xmlns='http://www.w3.org/2000/svg' width='1000' height='1000'>");
    for i in 0..shapes {
        let (x, y) = ((i % 100) * 10, (i / 100) * 10);
        if i % 2 == 0 {
            write!(
                svg,
                "<rect x='{x}' y='{y}' width='8' height='8' fill='#{:06X}'/>",
                i * 7919 % 0xFFFFFF
            )
            .unwrap();
        } else {
            write!(
                svg,
                "<path d='M{x} {y}l8 0l4 6l-4 4l-8 -2z' fill='#336699' stroke='#112233' stroke-width='0.5'/>"
            )
            .unwrap();
        }
    }
    svg.push_str("</svg>");
    svg
}

#[test]
fn thousands_of_shapes_are_brought_in_within_seconds() {
    let svg = busy_drawing(5_000);
    let started = Instant::now();
    let import = read_text(&svg).unwrap();
    let read_in = started.elapsed();
    assert_eq!(import.layer_count(), 5_001);

    // And the document takes them all as one list of edits.
    let mut document = Document::new("Big");
    let (artboard, edits) = build::add_artboard(&document, "Scene", 1000.0, 1000.0).unwrap();
    document.apply(&edits).unwrap();
    let started = Instant::now();
    let imported = import::insert(&document, &import.nodes, &Destination::Into(artboard)).unwrap();
    document.apply(&imported.edits).unwrap();
    let inserted_in = started.elapsed();
    assert_eq!(imported.edits.len(), 5_001);
    assert!(
        read_in + inserted_in < Duration::from_secs(10),
        "5000 shapes took {read_in:?} to read and {inserted_in:?} to add"
    );
}

#[test]
fn a_drawing_with_more_shapes_than_can_be_edited_is_refused() {
    let svg = busy_drawing(moshionly_svg::MAX_LAYERS + 1);
    assert_eq!(read_text(&svg).unwrap_err(), Error::TooMany);
}

/// A rectangle inside `levels` groups, each of which is kept by `usvg`.
fn nested_groups(levels: usize) -> String {
    format!(
        "<svg xmlns='http://www.w3.org/2000/svg' width='10' height='10'>{}<rect width='10' height='10'/>{}</svg>",
        "<g opacity='0.99'>".repeat(levels),
        "</g>".repeat(levels)
    )
}

/// Reads on a thread with the stack the app's import thread has (2 MB). An
/// overflow does not fail a test, it aborts the whole test program.
fn read_on_a_small_stack(svg: String) -> Result<Import, Error> {
    std::thread::Builder::new()
        .stack_size(2 * 1024 * 1024)
        .spawn(move || read_text(&svg))
        .unwrap()
        .join()
        .unwrap()
}

#[test]
fn groups_inside_groups_a_few_hundred_deep_are_refused_not_a_crash() {
    for levels in [400, 1000] {
        assert_eq!(
            read_on_a_small_stack(nested_groups(levels)).unwrap_err(),
            Error::TooDeep,
            "{levels} levels"
        );
    }
}

#[test]
fn groups_nested_as_deep_as_allowed_are_brought_in() {
    // The view box's own group and the root take two levels.
    let levels = moshionly_svg::MAX_DEPTH - 1;
    let import = read_on_a_small_stack(nested_groups(levels)).unwrap();
    assert_eq!(import.layer_count(), levels + 2);
}
