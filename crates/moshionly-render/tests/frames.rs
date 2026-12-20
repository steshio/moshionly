//! Frames: layers that nest to any depth, cut off what sticks out of them,
//! and draw as exactly what the groups in an old file drew.
//!
//! The pictures are compared pixel for pixel, so a frame may not draw one
//! level differently from what it did before, or from what its group did in a
//! file from before frames existed.

use moshionly_core::build::{self, GroupKind};
use moshionly_core::{Document, NodeId, NodeType, evaluate, io};
use moshionly_render::{AssetLoader, FontLibrary, Frame, RenderOptions, Renderer};

fn render(document: &Document) -> Frame {
    let scene_id: NodeId = document.artboards()[0].clone();
    let fonts = FontLibrary::bundled();
    let renderer = Renderer::new(fonts.clone(), AssetLoader::new(None));
    let scene = evaluate(document, &scene_id, 0.0, &fonts).unwrap();
    renderer.render(&scene, &RenderOptions::new()).unwrap()
}

fn colour(frame: &Frame, x: u32, y: u32) -> [u8; 4] {
    frame.unpremultiplied_pixel(x, y).unwrap()
}

const WHITE: [u8; 4] = [255, 255, 255, 255];
const RED: [u8; 4] = [255, 0, 0, 255];
const GREEN: [u8; 4] = [0, 255, 0, 255];

/// A file from before frames: groups that clip, groups that only paint their
/// box, a group that does both, a plain group, and groups inside groups, with
/// shapes that stick out of every one of them.
const BEFORE_FRAMES: &str = r##"{
  "format": "moshionly",
  "version": 5,
  "name": "Before frames",
  "nodes": [
    {"id":"scene","parent":null,"index":"a0","type":"artboard","width":400,"height":200,"fill":"#FFFFFF"},
    {"id":"clips","parent":"scene","index":"a0","type":"group","x":10,"y":10,"width":80,"height":80,"clip":true},
    {"id":"c1","parent":"clips","index":"a0","type":"rect","x":-20,"y":-20,"width":140,"height":60,"fill":"#FF0000"},
    {"id":"paints","parent":"scene","index":"a1","type":"group","x":110,"y":10,"width":80,"height":80,"fill":"#00FF00","corner_radius":20},
    {"id":"p1","parent":"paints","index":"a0","type":"ellipse","x":50,"y":50,"width":60,"height":60,"fill":"#0000FF"},
    {"id":"both","parent":"scene","index":"a2","type":"group","x":210,"y":10,"width":80,"height":80,"fill":"#FFCC00","corner_radius":[30,0,30,0],"clip":true,"stroke":{"paint":"#000000","width":4}},
    {"id":"b1","parent":"both","index":"a0","type":"ellipse","x":40,"y":40,"width":80,"height":80,"fill":"#FF00FF","opacity":50},
    {"id":"plain","parent":"scene","index":"a3","type":"group","x":310,"y":10,"width":80,"height":80},
    {"id":"q1","parent":"plain","index":"a0","type":"rect","x":-5,"y":50,"width":100,"height":50,"fill":"#00CCCC"},
    {"id":"nest","parent":"scene","index":"a4","type":"group","x":10,"y":110,"width":120,"height":80,"clip":true,"fill":"#EEEEEE"},
    {"id":"nest2","parent":"nest","index":"a0","type":"group","x":60,"y":20,"width":100,"height":100,"clip":true,"corner_radius":16},
    {"id":"n1","parent":"nest2","index":"a0","type":"rect","x":-10,"y":-10,"width":200,"height":200,"fill":"#6600FF"}
  ]
}"##;

#[test]
fn an_old_file_with_clipped_and_filled_groups_draws_exactly_as_it_did_before() {
    // The same file read as version 6 keeps every group a group, with the
    // clip and paint it had: that is how it was drawn before frames.
    let before = io::parse(&BEFORE_FRAMES.replace("\"version\": 5", "\"version\": 6")).unwrap();
    let after = io::parse(BEFORE_FRAMES).unwrap();

    let kind = |document: &Document, id: &str| document.get(&id.into()).unwrap().node_type();
    for id in ["clips", "paints", "both", "nest", "nest2"] {
        assert_eq!(kind(&before, id), NodeType::Group, "{id} before");
        assert_eq!(kind(&after, id), NodeType::Frame, "{id} after");
    }
    assert_eq!(
        kind(&after, "plain"),
        NodeType::Group,
        "a plain group stays one"
    );

    let (old, new) = (render(&before), render(&after));
    assert_eq!(
        (old.width(), old.height()),
        (new.width(), new.height()),
        "the same size"
    );
    assert!(
        old.premultiplied() == new.premultiplied(),
        "the pictures differ pixel for pixel"
    );
    // And the picture is not blank: the clipped red bar and the green
    // rounded box are there.
    assert_eq!(colour(&new, 50, 25), RED);
    assert_eq!(colour(&new, 150, 50), GREEN);
    assert_eq!(
        colour(&new, 5, 25),
        WHITE,
        "the red bar stops at the group's edge"
    );
}

/// A scene with a frame inside a frame inside a frame, each a box with a big
/// shape poking out of it.
const THREE_DEEP: &str = r##"{
  "format": "moshionly",
  "version": 6,
  "name": "Three deep",
  "nodes": [
    {"id":"scene","parent":null,"index":"a0","type":"artboard","width":300,"height":300,"fill":"#FFFFFF"},
    {"id":"one","parent":"scene","index":"a0","type":"frame","x":20,"y":20,"width":200,"height":200,"fill":"#EEEEEE"},
    {"id":"two","parent":"one","index":"a0","type":"frame","x":100,"y":100,"width":150,"height":150,"fill":"#DDDDDD"},
    {"id":"three","parent":"two","index":"a0","type":"frame","x":50,"y":50,"width":150,"height":150},
    {"id":"big","parent":"three","index":"a0","type":"rect","x":-10,"y":-10,"width":400,"height":400,"fill":"#FF0000"}
  ]
}"##;

#[test]
fn frames_nested_three_deep_each_cut_off_what_sticks_out_of_them() {
    let document = io::parse(THREE_DEEP).unwrap();
    document.validate().unwrap();
    let frame = render(&document);
    // The red shape fills the third frame only where all three boxes overlap:
    // the third frame starts at (170, 170) on the scene, and the first frame
    // ends at (220, 220).
    assert_eq!(colour(&frame, 200, 200), RED, "inside all three");
    assert_eq!(
        colour(&frame, 160, 160),
        [221, 221, 221, 255],
        "second frame's own fill, before the third starts"
    );
    assert_eq!(
        colour(&frame, 225, 200),
        WHITE,
        "past the first frame's edge"
    );
    assert_eq!(
        colour(&frame, 200, 225),
        WHITE,
        "past the first frame's bottom edge"
    );
    assert_eq!(
        colour(&frame, 50, 50),
        [238, 238, 238, 255],
        "first frame's own fill"
    );
}

#[test]
fn a_frame_that_does_not_clip_lets_what_is_inside_it_show_past_its_edge() {
    let open = THREE_DEEP.replace(
        r##""id":"one","parent":"scene","index":"a0","type":"frame""##,
        r##""id":"one","parent":"scene","index":"a0","type":"frame","clip":false"##,
    );
    assert_ne!(open, THREE_DEEP);
    let frame = render(&io::parse(&open).unwrap());
    // The second frame still cuts the red shape at its own edge (250, 250 on
    // the scene), but nothing cuts it at the first frame's edge any more.
    assert_eq!(
        colour(&frame, 225, 200),
        RED,
        "past the first frame, inside the second"
    );
    assert_eq!(colour(&frame, 275, 200), WHITE, "past the second frame");
}

#[test]
fn a_frame_with_round_corners_cuts_what_is_inside_it_to_the_corners() {
    let round = r##"{
      "format": "moshionly",
      "version": 6,
      "name": "Round",
      "nodes": [
        {"id":"scene","parent":null,"index":"a0","type":"artboard","width":100,"height":100,"fill":"#FFFFFF"},
        {"id":"card","parent":"scene","index":"a0","type":"frame","x":10,"y":10,"width":80,"height":80,"corner_radius":40},
        {"id":"fill","parent":"card","index":"a0","type":"rect","width":80,"height":80,"fill":"#00FF00"}
      ]
    }"##;
    let frame = render(&io::parse(round).unwrap());
    assert_eq!(colour(&frame, 50, 50), GREEN, "the middle");
    assert_eq!(colour(&frame, 12, 12), WHITE, "the corner is cut round");
}

/// Layers whose look reaches past their own box: a drop shadow and a thick
/// outline.
const REACHING_OUT: &str = r##"{
  "format": "moshionly",
  "version": 6,
  "name": "Reaching out",
  "nodes": [
    {"id":"scene","parent":null,"index":"a0","type":"artboard","width":200,"height":200,"fill":"#FFFFFF"},
    {"id":"card","parent":"scene","index":"a0","type":"rect","x":40,"y":40,"width":60,"height":60,"fill":"#FFFFFF","shadow":{"color":"#000000CC","y":10,"blur":20}},
    {"id":"ring","parent":"scene","index":"a1","type":"rect","x":120,"y":40,"width":40,"height":40,"stroke":{"paint":"#FF0000","width":12}}
  ]
}"##;

#[test]
fn wrapping_layers_in_a_frame_does_not_change_the_picture() {
    // Frame selection must not cut off a shadow or the outer half of an
    // outline: the frame it makes does not clip until it is switched on.
    let before = io::parse(REACHING_OUT).unwrap();
    let layers = [NodeId::from("card"), NodeId::from("ring")];
    let (frame, edits) = build::group(&before, &layers, GroupKind::Frame).unwrap();
    let mut after = before.clone();
    after.apply(&edits).unwrap();
    assert_eq!(after.get(&frame).unwrap().data.clips(), Some(false));
    let (old, new) = (render(&before), render(&after));
    assert!(
        old.premultiplied() == new.premultiplied(),
        "the pictures differ pixel for pixel"
    );
    // The shadow and the outline are there to be lost.
    assert_ne!(colour(&new, 70, 112), WHITE, "the shadow under the card");
    assert_eq!(colour(&new, 118, 60), RED, "the outline outside the box");
}
