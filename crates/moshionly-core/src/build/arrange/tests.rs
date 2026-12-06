use std::collections::HashMap;

use serde_json::{Value, json};

use super::*;

fn id(text: &str) -> NodeId {
    NodeId::from(text)
}

fn ids(texts: &[&str]) -> Vec<NodeId> {
    texts.iter().map(|text| id(text)).collect()
}

/// A document from a list of nodes in tree order; each gets the next index
/// among its siblings.
fn document(nodes: Value) -> Document {
    let mut counts: HashMap<String, usize> = HashMap::new();
    let mut edits = Vec::new();
    for mut node in nodes.as_array().expect("a list of nodes").clone() {
        let parent = node["parent"].as_str().unwrap_or_default().to_owned();
        let at = counts.entry(parent).or_default();
        node["index"] = json!(format!("a{at}"));
        *at += 1;
        edits.push(Edit::add(Node::from_value(node).expect("a node")));
    }
    let mut document = Document::new("Test");
    document.apply(&edits).expect("the nodes fit together");
    document
}

/// Three rects on a scene, the way they sit when drawn by eye.
fn three() -> Document {
    document(json!([
        { "id": "ab", "type": "artboard", "width": 800, "height": 600 },
        { "id": "a", "parent": "ab", "type": "rect", "x": 100, "y": 50, "width": 60, "height": 40 },
        { "id": "b", "parent": "ab", "type": "rect", "x": 300, "y": 200, "width": 100, "height": 100 },
        { "id": "c", "parent": "ab", "type": "rect", "x": 500, "y": 400, "width": 40, "height": 20 }
    ]))
}

/// Applies edits to a copy, checks that the result is a valid document and
/// that the edits undo cleanly, and returns it.
fn applied(document: &Document, edits: &[Edit]) -> Document {
    let mut result = document.clone();
    let inverse = result.apply(edits).expect("the edits apply");
    result.validate().expect("the result is valid");
    let mut undone = result.clone();
    undone.apply(&inverse).expect("the edits undo");
    assert_eq!(&undone, document);
    result
}

fn lined_up(document: &Document, names: &[&str], how: Align) -> Document {
    let edits = align(document, &ids(names), how).expect("they can be lined up");
    applied(document, &edits)
}

/// A layer's own `x` and `y`.
fn at(document: &Document, name: &str) -> (f64, f64) {
    let layer = document.get(&id(name)).and_then(Node::layer).expect(name);
    (layer.x, layer.y)
}

/// The box around a layer on its scene.
fn seen(document: &Document, name: &str) -> Rect {
    document.world_bounds(&id(name)).expect(name)
}

#[track_caller]
fn close(a: f64, b: f64) {
    assert!((a - b).abs() < 0.011, "{a} is not {b}");
}

#[track_caller]
fn at_is(document: &Document, name: &str, x: f64, y: f64) {
    let (ax, ay) = at(document, name);
    assert!(
        (ax - x).abs() < 0.011 && (ay - y).abs() < 0.011,
        "{name} is at ({ax}, {ay}), not ({x}, {y})"
    );
}

#[test]
fn several_layers_line_up_on_the_box_around_all_of_them() {
    let document = three();
    // The box around them is 100 to 540 across and 50 to 420 down.
    let every = ["a", "b", "c"];
    let left = lined_up(&document, &every, Align::Left);
    at_is(&left, "a", 100.0, 50.0);
    at_is(&left, "b", 100.0, 200.0);
    at_is(&left, "c", 100.0, 400.0);

    let right = lined_up(&document, &every, Align::Right);
    at_is(&right, "a", 480.0, 50.0);
    at_is(&right, "b", 440.0, 200.0);
    at_is(&right, "c", 500.0, 400.0);

    let middle = lined_up(&document, &every, Align::HorizontalCenter);
    at_is(&middle, "a", 290.0, 50.0);
    at_is(&middle, "b", 270.0, 200.0);
    at_is(&middle, "c", 300.0, 400.0);

    let top = lined_up(&document, &every, Align::Top);
    at_is(&top, "a", 100.0, 50.0);
    at_is(&top, "b", 300.0, 50.0);
    at_is(&top, "c", 500.0, 50.0);

    let bottom = lined_up(&document, &every, Align::Bottom);
    at_is(&bottom, "a", 100.0, 380.0);
    at_is(&bottom, "b", 300.0, 320.0);
    at_is(&bottom, "c", 500.0, 400.0);

    let between = lined_up(&document, &every, Align::VerticalCenter);
    at_is(&between, "a", 100.0, 215.0);
    at_is(&between, "b", 300.0, 185.0);
    at_is(&between, "c", 500.0, 225.0);
}

#[test]
fn only_the_one_axis_changes_and_layers_in_place_have_no_edit() {
    let document = three();
    let edits = align(&document, &ids(&["a", "b", "c"]), Align::Left).unwrap();
    // "a" is on the line already: no edit for it. The others change x only.
    assert_eq!(edits.len(), 2);
    for edit in &edits {
        let Edit::Update { patch, .. } = edit else {
            panic!("{edit:?}");
        };
        assert_eq!(patch.keys().collect::<Vec<_>>(), ["x"]);
    }
    // Lined up already: nothing to do.
    let done = applied(&document, &edits);
    assert!(
        align(&done, &ids(&["a", "b", "c"]), Align::Left)
            .unwrap()
            .is_empty()
    );
}

#[test]
fn one_layer_lines_up_inside_its_scene() {
    let document = three();
    let only = |how| {
        let edits = align(&document, &ids(&["b"]), how).unwrap();
        applied(&document, &edits)
    };
    // "b" is 100 across and down, on a scene of 800 by 600.
    at_is(&only(Align::Left), "b", 0.0, 200.0);
    at_is(&only(Align::Right), "b", 700.0, 200.0);
    at_is(&only(Align::HorizontalCenter), "b", 350.0, 200.0);
    at_is(&only(Align::Top), "b", 300.0, 0.0);
    at_is(&only(Align::Bottom), "b", 300.0, 500.0);
    at_is(&only(Align::VerticalCenter), "b", 300.0, 250.0);
}

#[test]
fn one_layer_lines_up_inside_its_group_not_the_scene() {
    let document = document(json!([
        { "id": "ab", "type": "artboard", "width": 800, "height": 600 },
        { "id": "g", "parent": "ab", "type": "group", "x": 100, "y": 100, "width": 300, "height": 200 },
        { "id": "c", "parent": "g", "type": "rect", "x": 10, "y": 20, "width": 50, "height": 40 }
    ]));
    let to = |how| {
        let edits = align(&document, &ids(&["c"]), how).unwrap();
        applied(&document, &edits)
    };
    at_is(&to(Align::Right), "c", 250.0, 20.0);
    at_is(&to(Align::Bottom), "c", 10.0, 160.0);
    at_is(&to(Align::HorizontalCenter), "c", 125.0, 20.0);
    // The group itself lines up in the scene.
    let edits = align(&document, &ids(&["g"]), Align::Right).unwrap();
    at_is(&applied(&document, &edits), "g", 500.0, 100.0);
}

#[test]
fn one_layer_in_a_turned_group_lines_up_in_the_groups_own_space() {
    // Turned a quarter, the group's right is the scene's bottom: the layer
    // goes to the group's right, which is where the group's own x grows.
    let document = document(json!([
        { "id": "ab", "type": "artboard", "width": 800, "height": 600 },
        { "id": "g", "parent": "ab", "type": "group", "x": 100, "y": 100, "width": 300, "height": 200,
          "rotation": 90 },
        { "id": "c", "parent": "g", "type": "rect", "x": 10, "y": 20, "width": 50, "height": 40 }
    ]));
    let edits = align(&document, &ids(&["c"]), Align::Right).unwrap();
    let done = applied(&document, &edits);
    at_is(&done, "c", 250.0, 20.0);
}

#[test]
fn a_turned_layer_lines_up_by_the_box_it_is_seen_in() {
    // 100 by 50, turned a quarter at (10, 10): seen from 35 to 85 across and
    // from -15 to 85 down.
    let document = document(json!([
        { "id": "ab", "type": "artboard", "width": 400, "height": 300 },
        { "id": "r", "parent": "ab", "type": "rect", "x": 10, "y": 10, "width": 100, "height": 50,
          "rotation": 90 }
    ]));
    let seen_at = |how| {
        let edits = align(&document, &ids(&["r"]), how).unwrap();
        seen(&applied(&document, &edits), "r")
    };
    close(seen_at(Align::Left).x, 0.0);
    close(seen_at(Align::Top).y, 0.0);
    close(seen_at(Align::Right).right(), 400.0);
    close(seen_at(Align::Bottom).bottom(), 300.0);
    close(seen_at(Align::HorizontalCenter).center().x, 200.0);
    close(seen_at(Align::VerticalCenter).center().y, 150.0);
    // It is the turned box that touches the edge, not the one it started as:
    // x is -25, not 0.
    let edits = align(&document, &ids(&["r"]), Align::Left).unwrap();
    at_is(&applied(&document, &edits), "r", -25.0, 10.0);
}

#[test]
fn turned_and_upright_layers_line_up_by_what_is_seen() {
    // "r" is seen from 125 to 175 across and 75 to 175 down.
    let document = document(json!([
        { "id": "ab", "type": "artboard", "width": 800, "height": 600 },
        { "id": "r", "parent": "ab", "type": "rect", "x": 100, "y": 100, "width": 100, "height": 50,
          "rotation": 90 },
        { "id": "s", "parent": "ab", "type": "rect", "x": 300, "y": 300, "width": 50, "height": 50 }
    ]));
    let both = ["r", "s"];
    let left = lined_up(&document, &both, Align::Left);
    close(seen(&left, "s").x, 125.0);
    at_is(&left, "r", 100.0, 100.0);
    let top = lined_up(&document, &both, Align::Top);
    close(seen(&top, "s").y, 75.0);
    let right = lined_up(&document, &both, Align::Right);
    close(seen(&right, "r").right(), 350.0);
    close(seen(&right, "s").right(), 350.0);
    let bottom = lined_up(&document, &both, Align::Bottom);
    close(seen(&bottom, "r").bottom(), 350.0);
}

#[test]
fn layers_in_different_groups_each_move_in_their_own_groups_space() {
    // "a" is in an upright group and is seen from 100 to 150 across. "b" is
    // in a group turned a quarter, and is seen from 650 to 700 across, 100
    // to 150 down.
    let document = document(json!([
        { "id": "ab", "type": "artboard", "width": 1000, "height": 1000 },
        { "id": "g1", "parent": "ab", "type": "group", "x": 100, "y": 100, "width": 200, "height": 200 },
        { "id": "a", "parent": "g1", "type": "rect", "x": 0, "y": 0, "width": 50, "height": 50 },
        { "id": "g2", "parent": "ab", "type": "group", "x": 500, "y": 100, "width": 200, "height": 200,
          "rotation": 90 },
        { "id": "b", "parent": "g2", "type": "rect", "x": 0, "y": 0, "width": 50, "height": 50 }
    ]));
    close(seen(&document, "a").x, 100.0);
    close(seen(&document, "b").x, 650.0);
    let done = lined_up(&document, &["a", "b"], Align::Left);
    // On the scene they are on one line.
    close(seen(&done, "a").x, 100.0);
    close(seen(&done, "b").x, 100.0);
    // "b" moved along its group's own y, which runs across the scene.
    at_is(&done, "b", 0.0, 550.0);
    at_is(&done, "a", 0.0, 0.0);
    // And on the other axis too.
    let done = lined_up(&document, &["a", "b"], Align::Bottom);
    close(seen(&done, "a").bottom(), 150.0);
    close(seen(&done, "b").bottom(), 150.0);
}

#[test]
fn layers_that_are_locked_stay_but_still_count_in_the_box() {
    let mut document = three();
    document.apply(&[Edit::set("b", "locked", true)]).unwrap();
    // To the right: "c" is the right-most, and "b" stays where it is.
    let right = lined_up(&document, &["a", "b", "c"], Align::Right);
    at_is(&right, "a", 480.0, 50.0);
    at_is(&right, "b", 300.0, 200.0);
    at_is(&right, "c", 500.0, 400.0);
    // A locked layer can be what the others line up with.
    let left = lined_up(&document, &["b", "a", "c"], Align::Left);
    at_is(&left, "a", 100.0, 50.0);
    at_is(&left, "b", 300.0, 200.0);
    at_is(&left, "c", 100.0, 400.0);
    // All locked: refused, saying so.
    document.apply(&[Edit::set("a", "locked", true)]).unwrap();
    document.apply(&[Edit::set("c", "locked", true)]).unwrap();
    let error = align(&document, &ids(&["a", "b", "c"]), Align::Left).unwrap_err();
    assert!(matches!(error, BuildError::Locked(_)), "{error}");
    let error = align(&document, &ids(&["b"]), Align::Left).unwrap_err();
    assert!(error.to_string().contains("is locked"), "{error}");
}

#[test]
fn layers_inside_a_locked_group_are_not_moved_either() {
    let document = document(json!([
        { "id": "ab", "type": "artboard", "width": 800, "height": 600 },
        { "id": "g", "parent": "ab", "type": "group", "x": 300, "y": 100, "width": 200, "height": 200,
          "locked": true },
        { "id": "inside", "parent": "g", "type": "rect", "x": 0, "y": 0, "width": 50, "height": 50 },
        { "id": "loose", "parent": "ab", "type": "rect", "x": 100, "y": 400, "width": 50, "height": 50 }
    ]));
    // The loose one is further left than the one in the group, which would
    // have to move to line up with it; it is held by its group.
    let done = lined_up(&document, &["inside", "loose"], Align::Left);
    at_is(&done, "inside", 0.0, 0.0);
    at_is(&done, "loose", 100.0, 400.0);
    // Lined up the other way, the held one is what the loose one lines up with.
    let done = lined_up(&document, &["inside", "loose"], Align::Right);
    at_is(&done, "inside", 0.0, 0.0);
    at_is(&done, "loose", 300.0, 400.0);
}

#[test]
fn a_layer_in_a_locked_group_says_the_group_is_what_is_locked() {
    let mut document = document(json!([
        { "id": "ab", "type": "artboard", "width": 800, "height": 600 },
        { "id": "g", "parent": "ab", "type": "group", "name": "Logo", "x": 300, "y": 100,
          "width": 200, "height": 200, "locked": true },
        { "id": "inner", "parent": "g", "type": "group", "x": 0, "y": 0, "width": 100, "height": 100 },
        { "id": "deep", "parent": "inner", "type": "rect", "x": 0, "y": 0, "width": 50, "height": 50 },
        { "id": "inside", "parent": "g", "type": "rect", "x": 100, "y": 100, "width": 50, "height": 50 },
        { "id": "free", "parent": "ab", "type": "rect", "x": 0, "y": 0, "width": 50, "height": 50 }
    ]));
    // The layer is not locked; its group is, and the text says so.
    let error = align(&document, &ids(&["inside"]), Align::Left).unwrap_err();
    assert_eq!(
        error.to_string(),
        "rect \"inside\" is inside the locked group \"g\" (Logo), so nothing can be moved"
    );
    // A group between the layer and the locked one is not the one named.
    let error = align(&document, &ids(&["deep"]), Align::Top).unwrap_err();
    assert!(
        error
            .to_string()
            .contains("is inside the locked group \"g\" (Logo)"),
        "{error}"
    );
    // Several that are all held, not locked themselves.
    let error = align(&document, &ids(&["inside", "deep"]), Align::Left).unwrap_err();
    assert_eq!(
        error.to_string(),
        "every one of the layers is locked or inside a locked group, so nothing can be moved"
    );
    // Spacing out and tidying up say the same.
    let error = tidy_up(&document, &ids(&["inside"])).unwrap_err();
    assert!(
        error.to_string().contains("is inside the locked group"),
        "{error}"
    );
    // A layer that is locked itself is said to be locked, even in a locked group.
    document
        .apply(&[Edit::set("inside", "locked", true)])
        .unwrap();
    let error = align(&document, &ids(&["inside"]), Align::Left).unwrap_err();
    assert_eq!(
        error.to_string(),
        "rect \"inside\" is locked, so nothing can be moved"
    );
    // And several that are each locked themselves are said to be.
    document
        .apply(&[Edit::set("deep", "locked", true)])
        .unwrap();
    let error = align(&document, &ids(&["inside", "deep"]), Align::Left).unwrap_err();
    assert_eq!(
        error.to_string(),
        "every one of the layers is locked, so nothing can be moved"
    );
}

#[test]
fn a_layer_listed_with_a_layer_it_is_in_moves_with_it() {
    let document = document(json!([
        { "id": "ab", "type": "artboard", "width": 800, "height": 600 },
        { "id": "g", "parent": "ab", "type": "group", "x": 300, "y": 100, "width": 200, "height": 200 },
        { "id": "inside", "parent": "g", "type": "rect", "x": 20, "y": 20, "width": 50, "height": 50 },
        { "id": "loose", "parent": "ab", "type": "rect", "x": 100, "y": 400, "width": 50, "height": 50 }
    ]));
    let done = lined_up(&document, &["inside", "g", "loose"], Align::Left);
    // The group and the loose layer line up; what is in the group does not
    // move inside it.
    at_is(&done, "g", 100.0, 100.0);
    at_is(&done, "inside", 20.0, 20.0);
    at_is(&done, "loose", 100.0, 400.0);
}

#[test]
fn what_cannot_be_lined_up_is_refused_with_the_reason() {
    let document = document(json!([
        { "id": "ab", "type": "artboard", "name": "One", "width": 800, "height": 600 },
        { "id": "ab2", "type": "artboard", "x": 1000, "width": 800, "height": 600 },
        { "id": "a", "parent": "ab", "type": "rect", "x": 0, "y": 0, "width": 50, "height": 50 },
        { "id": "b", "parent": "ab2", "type": "rect", "x": 0, "y": 0, "width": 50, "height": 50 },
        { "id": "fade", "parent": "ab", "type": "fade_in", "target": "a", "start": 0, "end": 500 }
    ]));
    let error = align(&document, &[], Align::Left).unwrap_err();
    assert_eq!(error, BuildError::Empty);
    let error = align(&document, &ids(&["ab"]), Align::Left).unwrap_err();
    assert_eq!(
        error,
        BuildError::Artboard("the scene “One”".to_owned(), "aligned")
    );
    let error = align(&document, &ids(&["a", "b"]), Align::Left).unwrap_err();
    assert_eq!(error, BuildError::DifferentArtboards);
    let error = align(&document, &ids(&["fade"]), Align::Left).unwrap_err();
    assert!(matches!(error, BuildError::NotALayer(_)), "{error}");
    let error = align(&document, &ids(&["nothing"]), Align::Left).unwrap_err();
    assert!(matches!(error, BuildError::UnknownNode(_)), "{error}");
    // The same questions, asked without working out the answer.
    assert_eq!(
        check_arrange(&document, &ids(&["a", "b"]), Arrange::Align),
        Err(BuildError::DifferentArtboards)
    );
    assert_eq!(
        check_arrange(&document, &ids(&["a"]), Arrange::Align),
        Ok(())
    );
}

/// Four rects in a row, unevenly spaced. Each is 100 wide, except "b", 50.
fn row() -> Document {
    document(json!([
        { "id": "ab", "type": "artboard", "width": 1000, "height": 600 },
        { "id": "a", "parent": "ab", "type": "rect", "x": 0, "y": 10, "width": 100, "height": 60 },
        { "id": "b", "parent": "ab", "type": "rect", "x": 130, "y": 200, "width": 50, "height": 60 },
        { "id": "c", "parent": "ab", "type": "rect", "x": 400, "y": 300, "width": 100, "height": 60 },
        { "id": "d", "parent": "ab", "type": "rect", "x": 700, "y": 500, "width": 100, "height": 60 }
    ]))
}

#[test]
fn distribute_makes_the_gaps_equal_and_keeps_the_outermost_two() {
    let document = row();
    // 0 to 800 holds 350 of layers: three gaps of 150.
    let edits = distribute(&document, &ids(&["a", "b", "c", "d"]), Axis::Horizontal).unwrap();
    let done = applied(&document, &edits);
    at_is(&done, "a", 0.0, 10.0);
    at_is(&done, "b", 250.0, 200.0);
    at_is(&done, "c", 450.0, 300.0);
    at_is(&done, "d", 700.0, 500.0);
    // Only "b" and "c" had to move, and only across.
    assert_eq!(edits.len(), 2);
    // The order they were listed in does not matter.
    let shuffled = distribute(&document, &ids(&["d", "b", "a", "c"]), Axis::Horizontal).unwrap();
    assert_eq!(applied(&document, &shuffled), done);
    // Done already: nothing more to do.
    assert!(
        distribute(&done, &ids(&["a", "b", "c", "d"]), Axis::Horizontal)
            .unwrap()
            .is_empty()
    );
}

#[test]
fn distribute_down_spaces_by_the_tops_and_bottoms() {
    let document = document(json!([
        { "id": "ab", "type": "artboard", "width": 600, "height": 1000 },
        { "id": "a", "parent": "ab", "type": "rect", "x": 10, "y": 0, "width": 60, "height": 100 },
        { "id": "b", "parent": "ab", "type": "rect", "x": 200, "y": 130, "width": 60, "height": 50 },
        { "id": "c", "parent": "ab", "type": "rect", "x": 300, "y": 400, "width": 60, "height": 100 },
        { "id": "d", "parent": "ab", "type": "rect", "x": 500, "y": 700, "width": 60, "height": 100 }
    ]));
    let edits = distribute(&document, &ids(&["a", "b", "c", "d"]), Axis::Vertical).unwrap();
    let done = applied(&document, &edits);
    at_is(&done, "b", 200.0, 250.0);
    at_is(&done, "c", 300.0, 450.0);
    at_is(&done, "a", 10.0, 0.0);
    at_is(&done, "d", 500.0, 700.0);
}

#[test]
fn distribute_takes_layers_in_the_order_of_their_middles() {
    // Listed, and in the tree, in another order than they sit.
    let document = document(json!([
        { "id": "ab", "type": "artboard", "width": 1000, "height": 600 },
        { "id": "far", "parent": "ab", "type": "rect", "x": 900, "y": 0, "width": 100, "height": 50 },
        { "id": "near", "parent": "ab", "type": "rect", "x": 0, "y": 0, "width": 100, "height": 50 },
        { "id": "mid", "parent": "ab", "type": "rect", "x": 100, "y": 0, "width": 100, "height": 50 }
    ]));
    let edits = distribute(&document, &ids(&["far", "near", "mid"]), Axis::Horizontal).unwrap();
    at_is(&applied(&document, &edits), "mid", 450.0, 0.0);
}

#[test]
fn distribute_keeps_the_layer_that_reaches_furthest_where_it_is() {
    // "wide" reaches furthest across, but its middle is before "small"'s:
    // by middles it would be taken as a middle layer and moved.
    let document = document(json!([
        { "id": "ab", "type": "artboard", "width": 1000, "height": 600 },
        { "id": "a", "parent": "ab", "type": "rect", "x": 0, "y": 0, "width": 10, "height": 50 },
        { "id": "wide", "parent": "ab", "type": "rect", "x": 100, "y": 0, "width": 300, "height": 50 },
        { "id": "small", "parent": "ab", "type": "rect", "x": 210, "y": 0, "width": 90, "height": 50 }
    ]));
    let edits = distribute(&document, &ids(&["a", "wide", "small"]), Axis::Horizontal).unwrap();
    let done = applied(&document, &edits);
    // 0 to 400 holds 400 of layers: no gap, and "small" is the one between.
    at_is(&done, "a", 0.0, 0.0);
    at_is(&done, "wide", 100.0, 0.0);
    at_is(&done, "small", 10.0, 0.0);
    assert_eq!(edits.len(), 1);
    // The same down the scene.
    let down = document_of_columns();
    let edits = distribute(&down, &ids(&["a", "tall", "short"]), Axis::Vertical).unwrap();
    let done = applied(&down, &edits);
    at_is(&done, "a", 0.0, 0.0);
    at_is(&done, "tall", 0.0, 100.0);
    at_is(&done, "short", 0.0, 10.0);
    assert_eq!(edits.len(), 1);
}

/// The layers of the test above, turned to run down the scene.
fn document_of_columns() -> Document {
    document(json!([
        { "id": "ab", "type": "artboard", "width": 600, "height": 1000 },
        { "id": "a", "parent": "ab", "type": "rect", "x": 0, "y": 0, "width": 50, "height": 10 },
        { "id": "tall", "parent": "ab", "type": "rect", "x": 0, "y": 100, "width": 50, "height": 300 },
        { "id": "short", "parent": "ab", "type": "rect", "x": 0, "y": 210, "width": 50, "height": 90 }
    ]))
}

#[test]
fn distribute_spaces_layers_across_the_one_that_holds_them_all() {
    // "card" starts first and ends last: it stays, and the three on it are
    // spaced evenly across it, not moved off it.
    let document = document(json!([
        { "id": "ab", "type": "artboard", "width": 1000, "height": 600 },
        { "id": "card", "parent": "ab", "type": "rect", "x": 0, "y": 0, "width": 400, "height": 200 },
        { "id": "one", "parent": "ab", "type": "rect", "x": 100, "y": 20, "width": 50, "height": 50 },
        { "id": "two", "parent": "ab", "type": "rect", "x": 200, "y": 20, "width": 50, "height": 50 },
        { "id": "three", "parent": "ab", "type": "rect", "x": 300, "y": 20, "width": 50, "height": 50 }
    ]));
    let ids = ids(&["three", "card", "one", "two"]);
    let edits = distribute(&document, &ids, Axis::Horizontal).unwrap();
    let done = applied(&document, &edits);
    // 400 across for 150 of layers: four gaps of 62.5.
    at_is(&done, "card", 0.0, 0.0);
    at_is(&done, "one", 62.5, 20.0);
    at_is(&done, "two", 175.0, 20.0);
    at_is(&done, "three", 287.5, 20.0);
    // Done already: nothing more to do.
    assert!(
        distribute(&done, &ids, Axis::Horizontal)
            .unwrap()
            .is_empty()
    );
}

#[test]
fn layers_that_overlap_too_much_are_spread_with_an_equal_overlap() {
    let document = document(json!([
        { "id": "ab", "type": "artboard", "width": 1000, "height": 600 },
        { "id": "a", "parent": "ab", "type": "rect", "x": 0, "y": 0, "width": 100, "height": 50 },
        { "id": "b", "parent": "ab", "type": "rect", "x": 10, "y": 0, "width": 100, "height": 50 },
        { "id": "c", "parent": "ab", "type": "rect", "x": 100, "y": 0, "width": 100, "height": 50 }
    ]));
    // 200 across for 300 of layers: a gap of -50 each.
    let edits = distribute(&document, &ids(&["a", "b", "c"]), Axis::Horizontal).unwrap();
    at_is(&applied(&document, &edits), "b", 50.0, 0.0);
}

#[test]
fn distribute_leaves_locked_layers_out_of_the_spacing() {
    let mut document = row();
    document.apply(&[Edit::set("c", "locked", true)]).unwrap();
    // Without "c": "a", "b" and "d" with two gaps of 275.
    let edits = distribute(&document, &ids(&["a", "b", "c", "d"]), Axis::Horizontal).unwrap();
    let done = applied(&document, &edits);
    at_is(&done, "b", 375.0, 200.0);
    at_is(&done, "c", 400.0, 300.0);
    // Three layers with one locked leave two to move, too few.
    let error = distribute(&document, &ids(&["a", "b", "c"]), Axis::Horizontal).unwrap_err();
    assert_eq!(
        error,
        BuildError::TooFew {
            action: "distributing",
            needed: 3,
            found: 2
        }
    );
}

#[test]
fn distribute_needs_three_layers() {
    let document = row();
    for list in [vec!["a", "b"], vec!["a"]] {
        let error = distribute(&document, &ids(&list), Axis::Horizontal).unwrap_err();
        assert!(matches!(error, BuildError::TooFew { .. }), "{error}");
    }
    let message = distribute(&document, &ids(&["a", "b"]), Axis::Horizontal)
        .unwrap_err()
        .to_string();
    assert_eq!(
        message,
        "distributing needs at least 3 layers that can move, and only 2 can"
    );
    assert_eq!(
        check_arrange(&document, &ids(&["a", "b", "c"]), Arrange::Distribute),
        Ok(())
    );
}

#[test]
fn distribute_spaces_layers_of_a_turned_group_as_seen_on_the_scene() {
    // Turned a quarter, a layer's x in the group is its y on the scene.
    let document = document(json!([
        { "id": "ab", "type": "artboard", "width": 800, "height": 800 },
        { "id": "g", "parent": "ab", "type": "group", "x": 0, "y": 0, "width": 300, "height": 300,
          "rotation": 90 },
        { "id": "p1", "parent": "g", "type": "rect", "x": 0, "y": 0, "width": 50, "height": 50 },
        { "id": "p2", "parent": "g", "type": "rect", "x": 70, "y": 0, "width": 50, "height": 50 },
        { "id": "p3", "parent": "g", "type": "rect", "x": 250, "y": 0, "width": 50, "height": 50 }
    ]));
    let edits = distribute(&document, &ids(&["p1", "p2", "p3"]), Axis::Vertical).unwrap();
    let done = applied(&document, &edits);
    // Gaps of 75 down the scene: the middle one is at 125.
    at_is(&done, "p2", 125.0, 0.0);
    let (first, middle, last) = (seen(&done, "p1"), seen(&done, "p2"), seen(&done, "p3"));
    close(middle.y - first.bottom(), last.y - middle.bottom());
}

/// A grid of 3 by 2 cells of 100 by 80, put where a hand would.
fn rough_grid() -> Document {
    document(json!([
        { "id": "ab", "type": "artboard", "width": 1000, "height": 800 },
        { "id": "a", "parent": "ab", "type": "rect", "x": 10, "y": 12, "width": 100, "height": 80 },
        { "id": "b", "parent": "ab", "type": "rect", "x": 140, "y": 5, "width": 100, "height": 80 },
        { "id": "c", "parent": "ab", "type": "rect", "x": 265, "y": 20, "width": 100, "height": 80 },
        { "id": "d", "parent": "ab", "type": "rect", "x": 8, "y": 200, "width": 100, "height": 80 },
        { "id": "e", "parent": "ab", "type": "rect", "x": 150, "y": 190, "width": 100, "height": 80 },
        { "id": "f", "parent": "ab", "type": "rect", "x": 270, "y": 210, "width": 100, "height": 80 }
    ]))
}

const GRID: [&str; 6] = ["a", "b", "c", "d", "e", "f"];

#[test]
fn tidy_up_makes_a_rough_grid_an_even_one() {
    let document = rough_grid();
    let edits = tidy_up(&document, &ids(&GRID)).unwrap();
    let done = applied(&document, &edits);
    // The gaps across were 30, 25, 42 and 20: 29 on average. Down, the
    // rows were 90 apart. The grid starts at the top left of the box
    // around them, 8 across and 5 down.
    at_is(&done, "a", 8.0, 5.0);
    at_is(&done, "b", 137.0, 5.0);
    at_is(&done, "c", 266.0, 5.0);
    at_is(&done, "d", 8.0, 175.0);
    at_is(&done, "e", 137.0, 175.0);
    at_is(&done, "f", 266.0, 175.0);
    // Tidied once, tidy: doing it again changes nothing.
    assert!(tidy_up(&done, &ids(&GRID)).unwrap().is_empty());
}

#[test]
fn tidy_up_takes_the_layers_in_any_order() {
    let document = rough_grid();
    let one = tidy_up(&document, &ids(&GRID)).unwrap();
    let other = tidy_up(&document, &ids(&["f", "c", "a", "e", "d", "b"])).unwrap();
    assert_eq!(applied(&document, &one), applied(&document, &other));
}

#[test]
fn tidy_up_gives_a_row_equal_gaps_and_a_common_top() {
    let document = document(json!([
        { "id": "ab", "type": "artboard", "width": 1000, "height": 600 },
        { "id": "a", "parent": "ab", "type": "rect", "x": 0, "y": 0, "width": 50, "height": 50 },
        { "id": "b", "parent": "ab", "type": "rect", "x": 80, "y": 10, "width": 50, "height": 50 },
        { "id": "c", "parent": "ab", "type": "rect", "x": 200, "y": 5, "width": 50, "height": 50 }
    ]));
    let edits = tidy_up(&document, &ids(&["a", "b", "c"])).unwrap();
    let done = applied(&document, &edits);
    // Gaps of 30 and 70: 50 each.
    at_is(&done, "a", 0.0, 0.0);
    at_is(&done, "b", 100.0, 0.0);
    at_is(&done, "c", 200.0, 0.0);
}

#[test]
fn tidy_up_gives_a_column_equal_gaps_and_a_common_left() {
    let document = document(json!([
        { "id": "ab", "type": "artboard", "width": 600, "height": 1000 },
        { "id": "a", "parent": "ab", "type": "rect", "x": 0, "y": 0, "width": 80, "height": 40 },
        { "id": "b", "parent": "ab", "type": "rect", "x": 5, "y": 60, "width": 80, "height": 40 },
        { "id": "c", "parent": "ab", "type": "rect", "x": 10, "y": 150, "width": 80, "height": 40 }
    ]));
    let edits = tidy_up(&document, &ids(&["a", "b", "c"])).unwrap();
    let done = applied(&document, &edits);
    // Gaps of 20 and 50: 35 each.
    at_is(&done, "a", 0.0, 0.0);
    at_is(&done, "b", 0.0, 75.0);
    at_is(&done, "c", 0.0, 150.0);
}

#[test]
fn tidy_up_makes_each_column_as_wide_as_its_widest_layer() {
    let document = document(json!([
        { "id": "ab", "type": "artboard", "width": 1000, "height": 600 },
        { "id": "a", "parent": "ab", "type": "rect", "x": 0, "y": 0, "width": 50, "height": 40 },
        { "id": "b", "parent": "ab", "type": "rect", "x": 80, "y": 0, "width": 50, "height": 40 },
        { "id": "c", "parent": "ab", "type": "rect", "x": 0, "y": 100, "width": 90, "height": 40 },
        { "id": "d", "parent": "ab", "type": "rect", "x": 130, "y": 100, "width": 50, "height": 40 }
    ]));
    let edits = tidy_up(&document, &ids(&["a", "b", "c", "d"])).unwrap();
    let done = applied(&document, &edits);
    // Across: gaps of 30 and 40, 35 on average. The first column is 90
    // wide because of "c": the second starts at 90 + 35 = 125 (rounded
    // from 35).
    at_is(&done, "a", 0.0, 0.0);
    at_is(&done, "c", 0.0, 100.0);
    at_is(&done, "b", 125.0, 0.0);
    at_is(&done, "d", 125.0, 100.0);
}

#[test]
fn tidy_up_leaves_locked_layers_where_they_are_and_out_of_the_grid() {
    let mut document = rough_grid();
    document.apply(&[Edit::set("b", "locked", true)]).unwrap();
    let edits = tidy_up(&document, &ids(&GRID)).unwrap();
    let done = applied(&document, &edits);
    at_is(&done, "b", 140.0, 5.0);
    // The others are a grid of their own.
    let without_b: Vec<&str> = GRID.into_iter().filter(|name| *name != "b").collect();
    let again = tidy_up(&done, &ids(&without_b)).unwrap();
    assert!(again.is_empty(), "{again:?}");
}

#[test]
fn tidy_up_needs_two_layers() {
    let document = rough_grid();
    let error = tidy_up(&document, &ids(&["a"])).unwrap_err();
    assert_eq!(
        error,
        BuildError::TooFew {
            action: "tidying up",
            needed: 2,
            found: 1
        }
    );
    assert_eq!(
        check_arrange(&document, &ids(&["a", "b"]), Arrange::TidyUp),
        Ok(())
    );
    let error = tidy_up(&document, &ids(&["ab"])).unwrap_err();
    assert!(matches!(error, BuildError::Artboard(_, "tidied up")));
}

#[test]
fn rows_are_found_by_the_middles_of_the_layers() {
    let rect = |x, y, width, height| Rect::new(x, y, width, height);
    // A grid put by eye: three and three.
    let grid = [
        rect(10.0, 12.0, 100.0, 80.0),
        rect(140.0, 5.0, 100.0, 80.0),
        rect(265.0, 20.0, 100.0, 80.0),
        rect(8.0, 200.0, 100.0, 80.0),
        rect(150.0, 190.0, 100.0, 80.0),
        rect(270.0, 210.0, 100.0, 80.0),
    ];
    assert_eq!(rows_of(&grid), [vec![0, 1, 2], vec![3, 4, 5]]);
    // A staircase has no two steps on a line: a column.
    let stairs = [
        rect(0.0, 0.0, 50.0, 50.0),
        rect(60.0, 60.0, 50.0, 50.0),
        rect(120.0, 120.0, 50.0, 50.0),
    ];
    assert_eq!(rows_of(&stairs), [vec![0], vec![1], vec![2]]);
    // Taken from the left in each row, whatever the order they come in.
    let jumbled = [grid[2], grid[0], grid[1]];
    assert_eq!(rows_of(&jumbled), [vec![1, 2, 0]]);
}

#[test]
fn tidy_up_works_on_the_box_that_is_seen_for_turned_layers() {
    // Two squares, one turned an eighth: seen as a larger box. The row is
    // spaced by the boxes that are seen.
    let document = document(json!([
        { "id": "ab", "type": "artboard", "width": 1000, "height": 600 },
        { "id": "a", "parent": "ab", "type": "rect", "x": 0, "y": 0, "width": 100, "height": 100 },
        { "id": "b", "parent": "ab", "type": "rect", "x": 300, "y": 0, "width": 100, "height": 100,
          "rotation": 45 },
        { "id": "c", "parent": "ab", "type": "rect", "x": 400, "y": 0, "width": 100, "height": 100 }
    ]));
    let edits = tidy_up(&document, &ids(&["a", "b", "c"])).unwrap();
    let done = applied(&document, &edits);
    let (a, b, c) = (seen(&done, "a"), seen(&done, "b"), seen(&done, "c"));
    close(a.y, b.y);
    close(b.y, c.y);
    close(b.x - a.right(), c.x - b.right());
}

#[test]
fn a_layer_moves_in_whole_hundredths() {
    // 100 across at a third of a pixel: the turn leaves noise that is
    // rounded away.
    let document = document(json!([
        { "id": "ab", "type": "artboard", "width": 400, "height": 300 },
        { "id": "r", "parent": "ab", "type": "rect", "x": 10.5, "y": 10, "width": 100, "height": 50,
          "rotation": 33 }
    ]));
    let edits = align(&document, &ids(&["r"]), Align::Left).unwrap();
    let Edit::Update { patch, .. } = &edits[0] else {
        panic!("{edits:?}");
    };
    let x = patch["x"].as_f64().unwrap();
    assert_eq!((x * 100.0).round(), x * 100.0, "{x}");
}
