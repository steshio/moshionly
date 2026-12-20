use serde_json::{Value, json};

use super::*;
use crate::build::{
    BuildError, Place, clone_subtree, detach, drop_stale_overrides, duplicate, hand_over_overrides,
    move_node, overrides_lost_by_removing, remove, ungroup,
};
use crate::eval::evaluate;
use crate::import::{self, Destination};
use crate::model::{OverrideProperty, Overrides};
use crate::scene::{Content, SceneNode};
use crate::text::MonospaceMeasurer;

fn id(text: &str) -> NodeId {
    NodeId::from(text)
}

fn add(value: Value) -> Edit {
    Edit::add(Node::from_value(value).unwrap())
}

/// A 400 by 300 artboard "ab" with a component "card" holding a text "label"
/// ("Buy"), a frame "box" with a blue rectangle "dot" in it, and a picture
/// "pic"; two instances of it, "one" and "two".
fn sample() -> Document {
    let mut document = Document::new("Overrides");
    document
        .apply(&[
            add(
                json!({ "id": "ab", "index": "a0", "type": "artboard", "width": 400,
                        "height": 300 }),
            ),
            add(
                json!({ "id": "card", "parent": "ab", "index": "a0", "type": "component",
                        "width": 200, "height": 100 }),
            ),
            add(
                json!({ "id": "label", "parent": "card", "index": "a0", "type": "text",
                        "content": "Buy", "width": 100, "height": 20, "fill": "#000000" }),
            ),
            add(
                json!({ "id": "box", "parent": "card", "index": "a1", "type": "frame", "y": 30,
                        "width": 200, "height": 60 }),
            ),
            add(
                json!({ "id": "dot", "parent": "box", "index": "a0", "type": "rect",
                        "width": 50, "height": 50, "fill": "#0000FF" }),
            ),
            add(
                json!({ "id": "pic", "parent": "card", "index": "a2", "type": "image",
                        "x": 120, "width": 40, "height": 20, "source": "main.png" }),
            ),
            add(
                json!({ "id": "one", "parent": "ab", "index": "a1", "type": "instance",
                        "component": "card", "x": 220, "width": 200, "height": 100 }),
            ),
            add(
                json!({ "id": "two", "parent": "ab", "index": "a2", "type": "instance",
                        "component": "card", "y": 150, "width": 200, "height": 100 }),
            ),
        ])
        .unwrap();
    document
}

/// Applies edits to a copy, checks the rules, and checks that the inverse
/// restores the original.
fn applied(document: &Document, edits: &[Edit]) -> Document {
    let mut result = document.clone();
    let inverse = result
        .apply(edits)
        .unwrap_or_else(|error| panic!("{error}"));
    result.validate().unwrap();
    let mut undone = result.clone();
    undone.apply(&inverse).unwrap();
    assert_eq!(&undone, document, "one undo step restores it");
    result
}

fn overrides_of<'a>(document: &'a Document, instance: &str) -> &'a Overrides {
    document
        .get(&id(instance))
        .and_then(|node| node.data.overrides())
        .unwrap()
}

/// The overrides of an instance as the JSON a file has them as.
fn written(document: &Document, instance: &str) -> Value {
    serde_json::to_value(overrides_of(document, instance)).unwrap()
}

fn texts(document: &Document, layer: &str) -> Vec<String> {
    fn walk(node: &SceneNode, found: &mut Vec<String>) {
        if let Content::Text(text) = &node.content {
            found.push(text.text.clone());
        }
        for child in node.children() {
            walk(child, found);
        }
    }
    let scene = evaluate(document, &id("ab"), 0.0, &MonospaceMeasurer::default()).unwrap();
    let mut found = Vec::new();
    walk(scene.find(&id(layer)).unwrap(), &mut found);
    found
}

#[test]
fn changing_the_text_in_a_copy_overrides_it_there_and_leaves_the_main_alone() {
    let document = sample();
    let edits = through_instance(
        &document,
        &id("one"),
        &[Edit::set("label", "content", "Sell")],
    )
    .unwrap();
    let result = applied(&document, &edits);
    assert_eq!(
        written(&result, "one"),
        json!({ "label": { "content": "Sell" } })
    );
    assert!(overrides_of(&result, "two").is_empty());
    assert_eq!(result.get(&id("label")), document.get(&id("label")));
    assert_eq!(texts(&result, "one"), ["Sell"]);
    assert_eq!(texts(&result, "two"), ["Buy"]);
}

#[test]
fn changing_it_back_to_what_the_main_has_takes_the_override_away() {
    let document = sample();
    let edits = through_instance(
        &document,
        &id("one"),
        &[Edit::set("label", "content", "Sell")],
    )
    .unwrap();
    let changed = applied(&document, &edits);
    let edits = through_instance(
        &changed,
        &id("one"),
        &[Edit::set("label", "content", "Buy")],
    )
    .unwrap();
    let back = applied(&changed, &edits);
    assert!(overrides_of(&back, "one").is_empty());
    assert_eq!(back, document, "the file has nothing left of it");
}

#[test]
fn a_layer_keeps_its_other_overrides_when_one_more_is_added() {
    let document = sample();
    let edits = through_instance(
        &document,
        &id("one"),
        &[Edit::set("label", "content", "Sell")],
    )
    .unwrap();
    let document = applied(&document, &edits);
    let edits = through_instance(
        &document,
        &id("one"),
        &[
            Edit::set("label", "fill", "#FF0000"),
            Edit::set("label", "opacity", 40),
        ],
    )
    .unwrap();
    let result = applied(&document, &edits);
    assert_eq!(
        written(&result, "one"),
        json!({ "label": { "content": "Sell", "fill": "#FF0000", "opacity": 40.0 } })
    );
}

#[test]
fn layers_inside_a_frame_and_a_stroke_with_only_some_changes_can_be_overridden() {
    let mut document = sample();
    document
        .apply(&[Edit::set(
            "dot",
            "stroke",
            json!({ "paint": "#00FF00", "width": 3 }),
        )])
        .unwrap();
    let edits = through_instance(
        &document,
        &id("one"),
        &[
            Edit::set("dot", "fill", "#FFFF00"),
            Edit::set("dot", "stroke", json!({ "width": 5 })),
        ],
    )
    .unwrap();
    let result = applied(&document, &edits);
    assert_eq!(
        written(&result, "one"),
        json!({ "dot": { "fill": "#FFFF00", "stroke": { "width": 5.0 } } }),
        "only what differs from the main is kept, the stroke colour follows it"
    );
}

#[test]
fn text_picture_and_visibility_changes_are_overrides_too() {
    let document = sample();
    let edits = through_instance(
        &document,
        &id("two"),
        &[
            Edit::set("pic", "source", "other.png"),
            Edit::set("box", "hidden", true),
            Edit::update(
                "label",
                [
                    ("font", json!({ "weight": 700 })),
                    ("font_size", json!(24)),
                    ("align", json!("center")),
                ],
            ),
        ],
    )
    .unwrap();
    let result = applied(&document, &edits);
    assert_eq!(
        written(&result, "two"),
        json!({
            "pic": { "source": "other.png" },
            "box": { "hidden": true },
            "label": { "font": { "weight": 700 }, "font_size": 24.0, "align": "center" },
        })
    );
}

#[test]
fn something_that_belongs_to_the_main_cannot_be_changed_in_a_copy() {
    let document = sample();
    let Err(BuildError::CannotOverride(message)) =
        through_instance(&document, &id("one"), &[Edit::set("label", "x", 30)])
    else {
        panic!("moving a layer inside a copy should be refused");
    };
    assert!(message.contains("\"x\""), "{message}");
    assert!(message.contains("text \"label\""), "{message}");
    assert!(message.contains("detach"), "it says what to do: {message}");
}

#[test]
fn a_property_a_layer_does_not_have_is_refused_not_ignored() {
    let document = sample();
    let result = through_instance(&document, &id("one"), &[Edit::set("dot", "content", "Hi")]);
    assert!(result.is_err(), "a rectangle has no text: {result:?}");
}

#[test]
fn edits_that_are_not_about_layers_inside_the_main_are_passed_on_as_they_are() {
    let document = sample();
    let own = Edit::set("one", "x", 300);
    let edits = through_instance(
        &document,
        &id("one"),
        &[own.clone(), Edit::set("label", "content", "Sell")],
    )
    .unwrap();
    assert_eq!(edits[0], own);
    assert_eq!(edits.len(), 2);
    applied(&document, &edits);
}

#[test]
fn only_an_instance_can_take_changes() {
    let document = sample();
    let result = through_instance(
        &document,
        &id("card"),
        &[Edit::set("label", "content", "x")],
    );
    assert!(matches!(result, Err(BuildError::NoOverrides(_))));
    let result = reset_overrides(&document, &id("label"), &Reset::Instance);
    assert!(matches!(result, Err(BuildError::NoOverrides(_))));
}

/// "one" with a text, a fill and an opacity overridden on "label" and a
/// hidden "box".
fn changed() -> Document {
    let mut document = sample();
    document
        .apply(&[Edit::set(
            "one",
            "overrides",
            json!({
                "label": { "content": "Sell", "fill": "#FF0000", "opacity": 50 },
                "box": { "hidden": true },
            }),
        )])
        .unwrap();
    document
}

#[test]
fn resetting_one_property_leaves_the_other_overrides_of_the_layer() {
    let document = changed();
    let edits = reset_overrides(
        &document,
        &id("one"),
        &Reset::Property(id("label"), OverrideProperty::Fill),
    )
    .unwrap();
    let result = applied(&document, &edits);
    assert_eq!(
        written(&result, "one"),
        json!({
            "label": { "content": "Sell", "opacity": 50.0 },
            "box": { "hidden": true },
        })
    );
}

#[test]
fn resetting_the_last_property_of_a_layer_takes_the_layer_out_of_the_file() {
    let document = changed();
    let edits = reset_overrides(
        &document,
        &id("one"),
        &Reset::Property(id("box"), OverrideProperty::Visibility),
    )
    .unwrap();
    let result = applied(&document, &edits);
    assert!(!overrides_of(&result, "one").contains_key(&id("box")));
    assert!(overrides_of(&result, "one").contains_key(&id("label")));
}

#[test]
fn resetting_a_layer_takes_all_its_overrides_and_no_others() {
    let document = changed();
    let edits = reset_overrides(&document, &id("one"), &Reset::Layer(id("label"))).unwrap();
    let result = applied(&document, &edits);
    assert_eq!(
        written(&result, "one"),
        json!({ "box": { "hidden": true } })
    );
    assert_eq!(texts(&result, "one"), ["Buy"]);
}

#[test]
fn resetting_an_instance_takes_all_its_overrides_and_no_others() {
    let mut document = changed();
    document
        .apply(&[Edit::set(
            "two",
            "overrides",
            json!({ "label": { "content": "Hi" } }),
        )])
        .unwrap();
    let edits = reset_overrides(&document, &id("one"), &Reset::Instance).unwrap();
    let result = applied(&document, &edits);
    assert!(overrides_of(&result, "one").is_empty());
    assert_eq!(texts(&result, "two"), ["Hi"]);
    assert!(
        !crate::io::to_string(&result).contains("\"label\":{\"content\":\"Sell\""),
        "the file does not keep what was reset"
    );
}

#[test]
fn resetting_what_is_not_overridden_makes_no_edits() {
    let document = changed();
    for reset in [
        Reset::Layer(id("dot")),
        Reset::Property(id("label"), OverrideProperty::Image),
        Reset::Property(id("dot"), OverrideProperty::Fill),
    ] {
        assert!(
            reset_overrides(&document, &id("one"), &reset)
                .unwrap()
                .is_empty(),
            "{reset:?}"
        );
    }
    assert!(
        reset_overrides(&document, &id("two"), &Reset::Instance)
            .unwrap()
            .is_empty()
    );
}

#[test]
fn overrides_that_name_layers_that_are_gone_are_found_and_dropped() {
    let mut document = changed();
    // "other" is a layer, but not one inside the component.
    document
        .apply(&[add(
            json!({ "id": "other", "parent": "ab", "index": "a9", "type": "rect" }),
        )])
        .unwrap();
    document
        .apply(&[
            Edit::set("one", "overrides", json!({ "ghost": { "hidden": true } })),
            Edit::set(
                "two",
                "overrides",
                json!({
                    "ghost": { "hidden": true },
                    "other": { "hidden": true },
                    "label": { "content": "Hi" },
                }),
            ),
        ])
        .unwrap();
    let stale = document.stale_overrides();
    assert_eq!(
        stale,
        [
            crate::validate::StaleOverrides {
                instance: id("one"),
                layers: vec![id("ghost")],
            },
            crate::validate::StaleOverrides {
                instance: id("two"),
                layers: vec![id("ghost"), id("other")],
            },
        ]
    );
    let result = applied(&document, &drop_stale_overrides(&document));
    assert!(result.stale_overrides().is_empty());
    assert_eq!(
        written(&result, "two"),
        json!({ "label": { "content": "Hi" } })
    );
}

#[test]
fn removing_a_layer_of_the_main_takes_the_overrides_on_it_off_the_copies() {
    let document = changed();
    let lost = overrides_lost_by_removing(&document, &[id("box")]);
    assert_eq!(lost.len(), 1);
    assert_eq!(lost[0].instance, id("one"));
    assert_eq!(lost[0].layers, [id("box")]);
    let result = applied(&document, &remove(&document, &[id("box")]));
    assert!(!overrides_of(&result, "one").contains_key(&id("box")));
    assert!(overrides_of(&result, "one").contains_key(&id("label")));
    assert!(result.stale_overrides().is_empty());
}

#[test]
fn removing_a_frame_takes_the_overrides_of_what_was_inside_it_too() {
    let mut document = changed();
    document
        .apply(&[Edit::set(
            "two",
            "overrides",
            json!({ "dot": { "fill": "#FFFF00" } }),
        )])
        .unwrap();
    let lost = overrides_lost_by_removing(&document, &[id("box")]);
    let names: Vec<(&str, Vec<&str>)> = lost
        .iter()
        .map(|lost| {
            (
                lost.instance.as_str(),
                lost.layers.iter().map(NodeId::as_str).collect(),
            )
        })
        .collect();
    assert_eq!(names, [("one", vec!["box"]), ("two", vec!["dot"])]);
    let result = applied(&document, &remove(&document, &[id("box")]));
    assert!(overrides_of(&result, "two").is_empty());
}

#[test]
fn removing_the_copy_or_the_whole_main_is_not_counted_as_losing_overrides() {
    let document = changed();
    assert!(overrides_lost_by_removing(&document, &[id("one")]).is_empty());
    assert!(overrides_lost_by_removing(&document, &[id("card")]).is_empty());
}

#[test]
fn detaching_a_copy_keeps_what_it_changed() {
    let document = changed();
    let (group, edits) = detach(&document, &id("one")).unwrap();
    let result = applied(&document, &edits);
    assert!(!result.contains(&id("one")));
    let find = |name: &str| {
        result
            .walk(&group, crate::model::Family::Layer)
            .map(|(_, node)| node)
            .find(|node| node.name() == name || node.node_type().to_string() == name)
            .cloned()
    };
    let text = find("text").unwrap();
    assert_eq!(text.to_value()["content"], json!("Sell"));
    assert_eq!(text.to_value()["fill"], json!("#FF0000"));
    assert_eq!(text.to_value()["opacity"], json!(50));
    let frame = find("frame").unwrap();
    assert_eq!(frame.to_value()["hidden"], json!(true));
    // The main and the other copy are as they were.
    assert_eq!(result.get(&id("label")), document.get(&id("label")));
    assert_eq!(texts(&result, "two"), ["Buy"]);
}

#[test]
fn a_copy_of_a_component_with_its_instance_overrides_the_copy_of_the_layer() {
    let mut document = changed();
    // "kit" holds the component and one of its copies.
    document
        .apply(&[
            add(json!({ "id": "kit", "parent": "ab", "index": "a9", "type": "group" })),
            Edit::update("card", [("parent", json!("kit")), ("index", json!("a0"))]),
            Edit::update("one", [("parent", json!("kit")), ("index", json!("a1"))]),
        ])
        .unwrap();
    let (edits, ids) = clone_subtree(&document, &id("kit"), &id("ab"), &Place::Last).unwrap();
    let result = applied(&document, &edits);
    let copy = ids[&id("one")].as_str();
    let names: Vec<&NodeId> = overrides_of(&result, copy).keys().collect();
    assert_eq!(names, {
        let mut expected = vec![&ids[&id("label")], &ids[&id("box")]];
        expected.sort();
        expected
    });
    assert!(result.stale_overrides().is_empty());
    assert_eq!(texts(&result, copy), ["Sell"]);
    // The original keeps naming the original layers.
    assert!(overrides_of(&result, "one").contains_key(&id("label")));
}

#[test]
fn a_copy_duplicated_alone_keeps_naming_the_layers_of_the_same_main() {
    let document = changed();
    let (edits, ids) = duplicate(&document, &[id("one")]).unwrap();
    let result = applied(&document, &edits);
    let copy = ids[&id("one")].as_str();
    assert_eq!(overrides_of(&result, copy), overrides_of(&result, "one"));
    assert_eq!(texts(&result, copy), ["Sell"]);
}

#[test]
fn a_component_duplicated_with_its_copy_takes_the_overrides_to_its_own_layers() {
    let document = changed();
    let (edits, ids) = duplicate(&document, &[id("card"), id("one")]).unwrap();
    let result = applied(&document, &edits);
    let copy = ids[&id("one")].as_str();
    assert!(overrides_of(&result, copy).contains_key(&ids[&id("label")]));
    assert!(result.stale_overrides().is_empty());
    assert_eq!(texts(&result, copy), ["Sell"]);
}

#[test]
fn a_design_with_a_component_and_a_copy_that_changes_it_keeps_the_changes() {
    let document = sample();
    let design = import::parse_nodes(&json!([
        { "id": "1", "type": "group", "width": 300, "height": 100 },
        { "id": "2", "parent": "1", "type": "component", "width": 50, "height": 50 },
        { "id": "3", "parent": "2", "type": "text", "content": "Hi", "width": 40, "height": 10 },
        { "id": "4", "parent": "1", "type": "instance", "component": "2", "x": 100,
          "overrides": { "3": { "content": "Yo" } } },
    ]))
    .unwrap();
    let imported = import::insert(&document, &design, &Destination::Into(id("ab"))).unwrap();
    let result = applied(&document, &imported.edits);
    let new = |old: &str| imported.ids[&id(old)].clone();
    let overrides = overrides_of(&result, new("4").as_str());
    assert_eq!(
        overrides.get(&new("3")).and_then(|o| o.content.as_deref()),
        Some("Yo")
    );
    assert!(result.stale_overrides().is_empty());
}

#[test]
fn the_values_of_an_override_are_checked_like_the_ones_of_the_layer() {
    let document = changed();
    for (value, field) in [
        (json!({ "label": { "opacity": 150 } }), "opacity"),
        (json!({ "label": { "font_size": 0 } }), "font_size"),
        (json!({ "label": { "font": { "weight": 0 } } }), "font"),
        (json!({ "pic": { "source": "" } }), "source"),
        (json!({ "dot": { "stroke": { "width": -1 } } }), "stroke"),
    ] {
        let mut broken = document.clone();
        let error = broken
            .apply(&[Edit::set("one", "overrides", value.clone())])
            .unwrap_err();
        assert!(
            error
                .problem
                .field
                .as_deref()
                .is_some_and(|path| path.starts_with("overrides.") && path.contains(field)),
            "{value}: {error}"
        );
    }
}

#[test]
fn an_override_in_a_file_with_a_misspelled_property_is_refused() {
    let mut document = sample();
    let result = document.apply(&[Edit::set(
        "one",
        "overrides",
        json!({ "label": { "contnet": "Sell" } }),
    )]);
    assert!(result.is_err());
}

#[test]
fn a_copy_without_overrides_writes_nothing_about_them() {
    let text = crate::io::to_string(&sample());
    assert!(!text.contains("overrides"), "{text}");
}

#[test]
fn moving_a_layer_out_of_the_main_takes_the_overrides_on_it_off_the_copies() {
    let document = changed();
    let edits = move_node(&document, &id("label"), &id("ab"), &Place::Last, true).unwrap();
    let result = applied(&document, &edits);
    assert!(!overrides_of(&result, "one").contains_key(&id("label")));
    assert!(overrides_of(&result, "one").contains_key(&id("box")));
    assert!(result.stale_overrides().is_empty());
}

#[test]
fn moving_a_layer_inside_the_main_keeps_the_overrides_on_it() {
    let document = changed();
    let edits = move_node(&document, &id("label"), &id("box"), &Place::Last, true).unwrap();
    let result = applied(&document, &edits);
    assert_eq!(overrides_of(&result, "one"), overrides_of(&document, "one"));
}

#[test]
fn putting_a_top_level_layer_of_the_main_before_or_after_another_keeps_the_overrides() {
    let document = changed();
    for place in [
        Place::Before(id("pic")),
        Place::After(id("box")),
        Place::First,
    ] {
        let edits = move_node(&document, &id("label"), &id("card"), &place, true).unwrap();
        let result = applied(&document, &edits);
        assert_eq!(
            overrides_of(&result, "one"),
            overrides_of(&document, "one"),
            "{place:?}"
        );
        assert!(result.stale_overrides().is_empty());
    }
}

#[test]
fn moving_a_layer_out_of_a_frame_to_the_top_of_the_main_keeps_the_overrides_on_it() {
    let mut document = changed();
    document
        .apply(&[Edit::set(
            "two",
            "overrides",
            json!({ "dot": { "fill": "#FFFF00" }, "box": { "opacity": 40 } }),
        )])
        .unwrap();
    let edits = move_node(&document, &id("dot"), &id("card"), &Place::Last, true).unwrap();
    let result = applied(&document, &edits);
    assert_eq!(overrides_of(&result, "two"), overrides_of(&document, "two"));
    assert_eq!(overrides_of(&result, "one"), overrides_of(&document, "one"));
    assert!(result.stale_overrides().is_empty());
}

#[test]
fn moving_a_layer_from_the_top_of_the_main_into_a_frame_of_another_main_takes_the_overrides_off() {
    let mut document = nested();
    document
        .apply(&[Edit::set(
            "two",
            "overrides",
            json!({ "pic": { "source": "other.png" } }),
        )])
        .unwrap();
    // The badge is another main: the picture leaves the card for good.
    let edits = move_node(&document, &id("pic"), &id("badge"), &Place::Last, true).unwrap();
    let result = applied(&document, &edits);
    assert!(!overrides_of(&result, "two").contains_key(&id("pic")));
    assert!(result.stale_overrides().is_empty());
}

/// What a rectangle swapped for another shape has in common with it.
const SHAPE: [OverrideProperty; 4] = [
    OverrideProperty::Visibility,
    OverrideProperty::Opacity,
    OverrideProperty::Fill,
    OverrideProperty::Stroke,
];

#[test]
fn a_layer_swapped_for_another_hands_over_what_the_other_can_show() {
    let mut document = changed();
    document
        .apply(&[
            Edit::set(
                "two",
                "overrides",
                json!({ "label": { "fill": "#00FF00" }, "box": { "opacity": 30 } }),
            ),
            // A third copy that did not change the label.
            add(
                json!({ "id": "three", "parent": "ab", "index": "a3", "type": "instance",
                        "component": "card", "y": 300, "width": 200, "height": 100,
                        "overrides": { "box": { "hidden": true } } }),
            ),
        ])
        .unwrap();
    let (handed, losing) = hand_over_overrides(&document, &id("label"), &id("shape"), &SHAPE);
    assert_eq!(losing, 1, "only the copy that changed the words loses one");
    let mut edits = vec![add(
        json!({ "id": "shape", "parent": "card", "index": "a0V", "type": "rect",
                "width": 100, "height": 20, "fill": "#000000" }),
    )];
    edits.extend(handed);
    edits.push(Edit::remove("label"));
    let result = applied(&document, &edits);
    assert_eq!(
        written(&result, "one"),
        json!({
            "shape": { "fill": "#FF0000", "opacity": 50.0 },
            "box": { "hidden": true },
        })
    );
    assert_eq!(
        written(&result, "two"),
        json!({ "shape": { "fill": "#00FF00" }, "box": { "opacity": 30.0 } })
    );
    assert_eq!(
        written(&result, "three"),
        json!({ "box": { "hidden": true } })
    );
    assert!(result.stale_overrides().is_empty());
    // The copy that changed the fill shows it on the new layer.
    let shown = layer_as_shown(&result, &id("one"), &id("shape")).unwrap();
    assert_eq!(
        serde_json::to_value(shown.data.fill()).unwrap(),
        json!("#FF0000")
    );
}

#[test]
fn a_layer_swapped_for_another_that_shows_none_of_a_copys_changes_loses_them_all() {
    let document = changed();
    let (handed, losing) = hand_over_overrides(&document, &id("label"), &id("shape"), &[]);
    assert_eq!(losing, 1);
    assert_eq!(handed.len(), 1, "taken off, and nothing set on the new one");
    let (nothing, losing) = hand_over_overrides(&document, &id("pic"), &id("shape"), &SHAPE);
    assert!(
        nothing.is_empty() && losing == 0,
        "no copy changed the picture"
    );
}

#[test]
fn dissolving_a_frame_takes_the_overrides_on_the_frame_but_not_on_what_was_in_it() {
    let mut document = changed();
    document
        .apply(&[Edit::set(
            "one",
            "overrides",
            json!({ "dot": { "fill": "#FFFF00" } }),
        )])
        .unwrap();
    let result = applied(&document, &ungroup(&document, &id("box")).unwrap());
    assert!(!overrides_of(&result, "one").contains_key(&id("box")));
    assert!(overrides_of(&result, "one").contains_key(&id("dot")));
    assert!(result.stale_overrides().is_empty());
}

/// "sample" with a component "badge" that holds a copy "inner" of the card,
/// and a copy "outer" of the badge that hides the card's copy.
fn nested() -> Document {
    let mut document = changed();
    document
        .apply(&[
            add(
                json!({ "id": "badge", "parent": "ab", "index": "a8", "type": "component",
                        "y": 400, "width": 200, "height": 100 }),
            ),
            add(
                json!({ "id": "inner", "parent": "badge", "index": "a0", "type": "instance",
                        "component": "card", "width": 200, "height": 100 }),
            ),
            add(
                json!({ "id": "outer", "parent": "ab", "index": "a9", "type": "instance",
                        "component": "badge", "x": 300, "y": 400, "width": 200, "height": 100,
                        "overrides": { "inner": { "hidden": true, "opacity": 50 } } }),
            ),
        ])
        .unwrap();
    document
}

#[test]
fn a_copy_inside_a_main_can_be_hidden_by_the_copies_of_the_main() {
    let document = nested();
    assert_eq!(texts(&document, "badge"), ["Buy"]);
    assert!(texts(&document, "outer").is_empty(), "hidden in this copy");
}

#[test]
fn detaching_a_copy_inside_a_main_moves_what_copies_of_the_main_did_to_it_to_its_group() {
    let document = nested();
    let (group, edits) = detach(&document, &id("inner")).unwrap();
    let result = applied(&document, &edits);
    assert!(result.stale_overrides().is_empty());
    assert_eq!(
        written(&result, "outer"),
        json!({ group.to_string(): { "hidden": true, "opacity": 50.0 } })
    );
    assert!(texts(&result, "outer").is_empty(), "still hidden");
    assert_eq!(texts(&result, "badge"), ["Buy"]);
}

/// Every text the artboard draws, in drawing order.
fn all_texts(document: &Document) -> Vec<String> {
    fn walk(node: &SceneNode, found: &mut Vec<String>) {
        if let Content::Text(text) = &node.content {
            found.push(text.text.clone());
        }
        for child in node.children() {
            walk(child, found);
        }
    }
    let scene = evaluate(document, &id("ab"), 0.0, &MonospaceMeasurer::default()).unwrap();
    let mut found = Vec::new();
    for node in &scene.nodes {
        walk(node, &mut found);
    }
    found
}

#[test]
fn a_document_without_instances_draws_what_the_overrides_showed() {
    let document = nested();
    let (flat, _) = crate::build::without_instances(&document);
    assert!(
        flat.nodes()
            .all(|node| node.node_type() != crate::model::NodeType::Instance)
    );
    assert_eq!(all_texts(&flat), all_texts(&document));
    // "one" says Sell, the card and the badge's copy of it and "two" say Buy,
    // and the copy of the badge hides its copy of the card.
    let mut said = all_texts(&flat);
    said.sort();
    assert_eq!(said, ["Buy", "Buy", "Buy", "Sell"]);
}

#[test]
fn a_layer_as_shown_has_the_overrides_of_that_copy_and_no_others() {
    let document = changed();
    let main_label = document.get(&id("label")).unwrap();
    let one = layer_as_shown(&document, &id("one"), &id("label")).unwrap();
    let other = layer_as_shown(&document, &id("two"), &id("label")).unwrap();
    assert_eq!(&other, main_label);
    assert_ne!(one.data, main_label.data);
    let NodeData::Text(text) = &one.data else {
        panic!("a text");
    };
    assert_eq!(text.content, "Sell");
    assert_eq!(text.layer.opacity, 50.0);
    // A hidden layer reads as hidden; a fill that nobody sees reads as none.
    let boxed = layer_as_shown(&document, &id("one"), &id("box")).unwrap();
    assert!(boxed.layer().unwrap().hidden);
    let invisible = through_instance(
        &document,
        &id("two"),
        &[Edit::set("dot", "fill", Value::Null)],
    )
    .unwrap();
    let result = applied(&document, &invisible);
    let dot = layer_as_shown(&result, &id("two"), &id("dot")).unwrap();
    assert_eq!(dot.data.fill(), None);
    // Not an instance, or not a layer of its main.
    assert!(layer_as_shown(&document, &id("card"), &id("label")).is_none());
    assert!(layer_as_shown(&document, &id("one"), &id("ab")).is_none());
    assert!(layer_as_shown(&document, &id("one"), &id("card")).is_none());
    assert!(layer_as_shown(&document, &id("one"), &id("missing")).is_none());
}
