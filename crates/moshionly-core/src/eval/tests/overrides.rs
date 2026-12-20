//! Overrides: what an instance changes on the layers inside its main,
//! drawn in that instance and nowhere else.

use serde_json::{Value, json};

use super::*;
use crate::edit::Edit;
use crate::geometry::Point;

/// A 200 by 100 component "m" with a text "t", a frame "box" holding a
/// rectangle "r", and a picture "pic"; two instances of it, "i1" and "i2";
/// plus what `more` adds.
fn with_card(more: Value) -> Document {
    let mut nodes = vec![
        json!({ "id": "m", "type": "component", "x": 10, "y": 10, "width": 200, "height": 100 }),
        json!({ "id": "t", "parent": "m", "index": "a0", "type": "text", "content": "Buy",
                "width": 100, "height": 20, "font_size": 10, "fill": "#000000" }),
        json!({ "id": "box", "parent": "m", "index": "a1", "type": "frame", "y": 30,
                "width": 200, "height": 60 }),
        json!({ "id": "r", "parent": "box", "index": "a0", "type": "rect", "width": 50, "height": 50,
                "fill": "#0000FF", "stroke": { "paint": "#00FF00", "width": 3 } }),
        json!({ "id": "pic", "parent": "m", "index": "a2", "type": "image", "x": 120,
                "width": 40, "height": 20, "source": "main.png" }),
        json!({ "id": "i1", "type": "instance", "component": "m", "x": 220, "width": 200, "height": 100 }),
        json!({ "id": "i2", "type": "instance", "component": "m", "y": 150, "width": 200, "height": 100 }),
    ];
    nodes.extend(more.as_array().unwrap().iter().cloned());
    document(Value::Array(nodes))
}

fn overridden(document: &mut Document, instance: &str, overrides: Value) {
    document
        .apply(&[Edit::set(instance, "overrides", overrides)])
        .unwrap();
}

/// Every scene node under `node`, itself included.
fn flatten<'a>(node: &'a SceneNode, found: &mut Vec<&'a SceneNode>) {
    found.push(node);
    if let Some(mask) = &node.mask {
        flatten(mask, found);
    }
    for child in node.children() {
        flatten(child, found);
    }
}

fn texts(scene: &Scene, layer: &str) -> Vec<String> {
    let mut all = Vec::new();
    flatten(node(scene, layer), &mut all);
    all.iter()
        .filter_map(|node| match &node.content {
            Content::Text(text) => Some(text.text.clone()),
            _ => None,
        })
        .collect()
}

fn text_nodes<'a>(scene: &'a Scene, layer: &str) -> Vec<&'a TextContent> {
    let mut all = Vec::new();
    flatten(node(scene, layer), &mut all);
    all.into_iter()
        .filter_map(|node| match &node.content {
            Content::Text(text) => Some(text),
            _ => None,
        })
        .collect()
}

/// The fills and strokes of the rectangles under `layer`, in order: the
/// rectangle of a layer inside, and not the component's own.
fn shapes(scene: &Scene, layer: &str) -> Vec<(Option<ScenePaint>, Option<SceneStroke>)> {
    let mut all = Vec::new();
    flatten(node(scene, layer), &mut all);
    all.iter()
        .filter_map(|node| match &node.content {
            Content::Rect { fill, stroke, .. } => Some((fill.clone(), stroke.clone())),
            _ => None,
        })
        .collect()
}

fn images(scene: &Scene, layer: &str) -> Vec<String> {
    let mut all = Vec::new();
    flatten(node(scene, layer), &mut all);
    all.iter()
        .filter_map(|node| match &node.content {
            Content::Image { source, .. } => Some(source.clone()),
            _ => None,
        })
        .collect()
}

#[test]
fn a_copy_shows_its_own_text_while_the_main_and_other_copies_keep_theirs() {
    let mut document = with_card(json!([]));
    overridden(&mut document, "i1", json!({ "t": { "content": "Sell" } }));
    let scene = at(&document, 0.0);
    assert_eq!(texts(&scene, "i1"), ["Sell"]);
    assert_eq!(texts(&scene, "i2"), ["Buy"]);
    assert_eq!(texts(&scene, "m"), ["Buy"]);
}

#[test]
fn a_copy_can_change_a_fill_a_stroke_and_an_opacity() {
    let mut document = with_card(json!([]));
    overridden(
        &mut document,
        "i1",
        json!({
            "r": { "fill": "#FF0000", "stroke": { "paint": "#FFFF00" }, "opacity": 40 },
        }),
    );
    let scene = at(&document, 0.0);
    // The rectangle in the frame: its fill and stroke colour are the
    // copy's, and the stroke keeps the main's width.
    let (fill, stroke) = shapes(&scene, "i1").pop().unwrap();
    assert_eq!(fill, solid("#FF0000"));
    let stroke = stroke.expect("the stroke stays");
    assert_eq!(
        stroke.paint,
        ScenePaint::solid(Color::parse("#FFFF00").unwrap())
    );
    assert_eq!(stroke.width, 3.0);
    let mut all = Vec::new();
    flatten(node(&scene, "i1"), &mut all);
    assert!(
        all.iter().any(|node| close(node.opacity, 0.4)),
        "the layer is drawn at 40%"
    );
    // Another copy and the main are as they were.
    for layer in ["i2", "m"] {
        let (fill, stroke) = shapes(&scene, layer).pop().unwrap();
        assert_eq!(fill, solid("#0000FF"), "{layer}");
        assert_eq!(stroke.unwrap().width, 3.0, "{layer}");
    }
}

#[test]
fn a_fill_can_be_taken_away_and_a_stroke_given_a_width_of_nothing() {
    let mut document = with_card(json!([]));
    overridden(
        &mut document,
        "i1",
        json!({ "r": { "fill": "#00000000", "stroke": { "width": 0 } } }),
    );
    let scene = at(&document, 0.0);
    assert_eq!(shapes(&scene, "i1").pop().unwrap(), (None, None));
    assert_eq!(shapes(&scene, "i2").pop().unwrap().0, solid("#0000FF"));
}

#[test]
fn a_copy_can_hide_a_layer_inside_a_frame() {
    let mut document = with_card(json!([]));
    overridden(&mut document, "i1", json!({ "r": { "hidden": true } }));
    let scene = at(&document, 0.0);
    assert!(
        shapes(&scene, "i1").is_empty(),
        "the rectangle is not drawn"
    );
    assert_eq!(shapes(&scene, "i2").len(), 1);
    assert_eq!(shapes(&scene, "m").len(), 1);
}

#[test]
fn a_copy_can_change_the_font_and_the_look_of_its_text() {
    let mut document = with_card(json!([]));
    overridden(
        &mut document,
        "i1",
        json!({ "t": {
            "font": { "weight": 700 }, "font_size": 20, "line_height": 150, "letter_spacing": 10,
            "align": "center", "case": "upper",
        } }),
    );
    let scene = at(&document, 0.0);
    let [text] = text_nodes(&scene, "i1")[..] else {
        panic!("one text");
    };
    assert_eq!(text.text, "BUY");
    assert_eq!(text.style.font.weight, 700);
    assert_eq!(
        text.style.font.family, "Inter",
        "the family follows the main"
    );
    assert_eq!(text.style.font_size, 20.0);
    assert_eq!(text.style.line_height, 30.0);
    assert_eq!(text.style.letter_spacing, 2.0);
    assert_eq!(text.style.align, crate::model::TextAlign::Center);
    let [original] = text_nodes(&scene, "i2")[..] else {
        panic!("one text");
    };
    assert_eq!(original.style.font.weight, 400);
    assert_eq!(original.style.font_size, 10.0);
}

#[test]
fn a_copy_can_show_another_picture() {
    let mut document = with_card(json!([]));
    overridden(
        &mut document,
        "i1",
        json!({ "pic": { "source": "other.png" } }),
    );
    let scene = at(&document, 0.0);
    assert_eq!(images(&scene, "i1"), ["other.png"]);
    assert_eq!(images(&scene, "i2"), ["main.png"]);
}

#[test]
fn what_a_layer_does_not_have_is_not_overridden() {
    let mut document = with_card(json!([]));
    // A text on a rectangle, a fill on a picture.
    overridden(
        &mut document,
        "i1",
        json!({ "r": { "content": "x", "source": "x.png" }, "pic": { "fill": "#FF0000" } }),
    );
    let scene = at(&document, 0.0);
    assert_eq!(texts(&scene, "i1"), ["Buy"]);
    assert_eq!(images(&scene, "i1"), ["main.png"]);
    assert_eq!(shapes(&scene, "i1").pop().unwrap().0, solid("#0000FF"));
}

#[test]
fn editing_the_main_updates_every_copy_except_what_a_copy_overrides() {
    let mut document = with_card(json!([]));
    overridden(
        &mut document,
        "i1",
        json!({ "t": { "content": "Sell" }, "r": { "fill": "#FF0000" } }),
    );
    document
        .apply(&[
            Edit::set("t", "content", "Rent"),
            Edit::set("t", "fill", "#00AA00"),
            Edit::set("r", "fill", "#222222"),
            Edit::set("r", "stroke", json!({ "width": 5 })),
        ])
        .unwrap();
    let scene = at(&document, 0.0);
    // The copy keeps its text and its fill, and follows the main's text
    // colour and stroke.
    assert_eq!(texts(&scene, "i1"), ["Sell"]);
    let [text] = text_nodes(&scene, "i1")[..] else {
        panic!("one text");
    };
    assert_eq!(text.fill, solid("#00AA00"));
    let (fill, stroke) = shapes(&scene, "i1").pop().unwrap();
    assert_eq!(fill, solid("#FF0000"));
    assert_eq!(stroke.unwrap().width, 5.0);
    // The other copy follows the main in everything.
    assert_eq!(texts(&scene, "i2"), ["Rent"]);
    assert_eq!(shapes(&scene, "i2").pop().unwrap().0, solid("#222222"));
}

#[test]
fn the_mains_animations_play_on_the_overridden_values() {
    let mut document = with_card(json!([
        { "id": "in", "type": "fade_in", "target": "t", "start": 0, "end": 1000, "easing": linear() },
        { "id": "type", "type": "text_in", "target": "t", "start": 0, "end": 1000, "stagger": 100 },
        { "id": "tint", "type": "fill", "target": "r", "start": 0, "end": 1000, "from": "#FFFFFF",
          "easing": linear() },
        { "id": "dim", "type": "opacity", "target": "r", "start": 0, "end": 1000, "from": 0,
          "easing": linear() },
    ]));
    overridden(
        &mut document,
        "i1",
        json!({ "t": { "content": "Sell it", "opacity": 50 },
                "r": { "fill": "#FF0000", "opacity": 80 } }),
    );
    // Halfway the label is half way up its overridden 50%, and the
    // rectangle is half way from white to its overridden red.
    let scene = at(&document, 500.0);
    let [text] = text_nodes(&scene, "i1")[..] else {
        panic!("one text");
    };
    assert_eq!(text.text, "Sell it", "the text that types in is the copy's");
    let mut all = Vec::new();
    flatten(node(&scene, "i1"), &mut all);
    let faded: Vec<f64> = all.iter().map(|node| node.opacity).collect();
    assert!(
        faded.iter().any(|opacity| close(*opacity, 0.25)),
        "{faded:?}"
    );
    let Some(ScenePaint::Solid { color }) = shapes(&scene, "i1").pop().unwrap().0 else {
        panic!("a solid fill");
    };
    assert!(
        color.r == 255 && (125..=135).contains(&color.g),
        "half way from white to red: {color:?}"
    );
    // At the end, the animations have arrived at the overridden values.
    let scene = at(&document, 1500.0);
    assert_eq!(shapes(&scene, "i1").pop().unwrap().0, solid("#FF0000"));
    let mut all = Vec::new();
    flatten(node(&scene, "i1"), &mut all);
    assert!(
        all.iter().any(|node| close(node.opacity, 0.5)),
        "the label ends at the copy's 50%"
    );
    assert!(
        all.iter().any(|node| close(node.opacity, 0.8)),
        "the rectangle ends at the copy's 80%"
    );
    // The main and the other copy arrive at theirs.
    assert_eq!(shapes(&scene, "i2").pop().unwrap().0, solid("#0000FF"));
    assert_eq!(shapes(&scene, "m").pop().unwrap().0, solid("#0000FF"));
}

#[test]
fn overrides_with_no_layer_to_change_do_nothing() {
    let mut document = with_card(json!([]));
    overridden(
        &mut document,
        "i1",
        json!({ "gone": { "content": "x", "hidden": true }, "ab": { "hidden": true } }),
    );
    let scene = at(&document, 0.0);
    assert_eq!(texts(&scene, "i1"), ["Buy"]);
    assert_eq!(shapes(&scene, "i1").len(), 1);
}

#[test]
fn a_copy_can_hide_an_instance_inside_the_main() {
    // The main shows another component's copy: that layer is overridable too.
    let mut document = with_card(json!([
        { "id": "n", "type": "component", "x": 600, "width": 50, "height": 50 },
        { "id": "dot", "parent": "n", "index": "a0", "type": "rect", "width": 10, "height": 10,
          "fill": "#123456" },
        { "id": "inner", "parent": "m", "index": "a3", "type": "instance", "component": "n",
          "x": 150, "y": 50, "width": 50, "height": 50 },
    ]));
    overridden(&mut document, "i1", json!({ "inner": { "hidden": true } }));
    let scene = at(&document, 0.0);
    let dots = |layer: &str| {
        shapes(&scene, layer)
            .iter()
            .filter(|(fill, _)| *fill == solid("#123456"))
            .count()
    };
    assert_eq!(dots("i1"), 0);
    assert_eq!(dots("i2"), 1);
}

#[test]
fn a_copy_of_a_copy_applies_each_instances_own_overrides() {
    // "n" shows "m"; "i" shows "n". Each overrides its own layer.
    let mut document = with_card(json!([
        { "id": "n", "type": "component", "x": 600, "width": 200, "height": 100 },
        { "id": "inside", "parent": "n", "index": "a0", "type": "instance", "component": "m",
          "width": 200, "height": 100 },
        { "id": "i", "type": "instance", "component": "n", "y": 300, "width": 200, "height": 100 },
    ]));
    overridden(
        &mut document,
        "inside",
        json!({ "t": { "content": "Inner" } }),
    );
    let scene = at(&document, 0.0);
    assert_eq!(texts(&scene, "i"), ["Inner"]);
    assert_eq!(texts(&scene, "i1"), ["Buy"]);
}

#[test]
fn opening_an_instance_tells_its_layers_apart_without_changing_the_picture() {
    let mut document = with_card(json!([]));
    overridden(&mut document, "i1", json!({ "t": { "content": "Sell" } }));
    let measurer = crate::text::MonospaceMeasurer::default();
    let plain = evaluate(&document, &id("ab"), 0.0, &measurer).unwrap();
    let opened = evaluate_opened(&document, &id("ab"), Some(0.0), &measurer, &id("i1")).unwrap();

    // The layers inside the opened copy have ids of their own, which no
    // node of the document has; the copy's look still has the copy's.
    let text = inside_id(&id("i1"), &id("t"));
    assert_eq!(text.as_str(), "i1/t");
    assert_eq!(
        split_inside_id(&text),
        Some((id("i1"), id("t"))),
        "and the id can be taken apart again"
    );
    assert_eq!(split_inside_id(&id("t")), None);
    assert!(opened.find(&text).is_some());
    assert!(opened.find(&inside_id(&id("i1"), &id("r"))).is_some());
    assert!(opened.find(&id("i1")).is_some());
    // The other copy and the main are as before: still one layer, and the
    // main's own layers keep their ids.
    assert!(opened.find(&inside_id(&id("i2"), &id("t"))).is_none());
    assert!(opened.find(&id("t")).is_some(), "the main's own text");
    // Same picture: only the ids differ.
    let mut a = Vec::new();
    let mut b = Vec::new();
    for node in &plain.nodes {
        flatten(node, &mut a);
    }
    for node in &opened.nodes {
        flatten(node, &mut b);
    }
    assert_eq!(a.len(), b.len());
    for (a, b) in a.iter().zip(&b) {
        // Groups hold the nodes, which differ in their ids; the nodes
        // inside are compared as they come.
        if !matches!(a.content, Content::Group { .. }) {
            assert_eq!(a.content, b.content);
        }
        assert_eq!(a.transform, b.transform);
        assert_eq!((a.width, a.height), (b.width, b.height));
    }

    // A point on the copy's text finds the text inside it, where it hit
    // only the copy before. The text is at the copy's top-left corner
    // (220, 0), 24 wide; the picture is 120 from the left.
    let on_text = Point::new(225.0, 5.0);
    assert_eq!(plain.hit_test(on_text).last(), Some(&id("i1")));
    assert_eq!(opened.hit_test(on_text).last(), Some(&text));
    let on_picture = Point::new(345.0, 5.0);
    assert_eq!(plain.hit_test(on_picture).last(), Some(&id("i1")));
    assert_eq!(
        opened.hit_test(on_picture).last(),
        Some(&inside_id(&id("i1"), &id("pic")))
    );
}

#[test]
fn what_the_component_draws_itself_is_the_copy_when_it_is_opened() {
    let mut document = with_card(json!([]));
    document
        .apply(&[Edit::set("m", "fill", "#EEEEEE")])
        .unwrap();
    let measurer = crate::text::MonospaceMeasurer::default();
    let opened = evaluate_opened(&document, &id("ab"), None, &measurer, &id("i1")).unwrap();
    let empty = Point::new(400.0, 95.0);
    assert_eq!(opened.hit_test(empty).last(), Some(&id("i1")));
    // No node of the opened scene is the main's own look.
    assert!(
        opened.find(&id("m")).is_some(),
        "the main itself, elsewhere"
    );
    let copy = opened.find(&id("i1")).unwrap();
    let mut all = Vec::new();
    flatten(copy, &mut all);
    assert!(all.iter().all(|node| node.id != id("m")));
}
