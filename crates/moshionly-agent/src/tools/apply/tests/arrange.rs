//! `align` and `distribute` through apply_edits.

use moshionly_core::{Document, NodeId, io};
use serde_json::{Value, json};

use super::{apply, document, refused};
use crate::tools::testing::{call, demo_tools};
use crate::{Host, Origin, SessionHandle, Tools};

/// A scene with a row of rects, one locked, and a group turned a quarter
/// with a rect in it.
const ROW: &str = r##"{
  "format": "moshionly", "version": 1, "name": "Row",
  "nodes": [
    {"id":"scene","parent":null,"index":"a0","type":"artboard","width":1000,"height":1000},
    {"id":"a","parent":"scene","index":"a0","type":"rect","x":0,"y":10,"width":100,"height":60,"fill":"#111111"},
    {"id":"b","parent":"scene","index":"a1","type":"rect","x":130,"y":200,"width":50,"height":60,"fill":"#111111"},
    {"id":"c","parent":"scene","index":"a2","type":"rect","x":400,"y":300,"width":100,"height":60,"fill":"#111111"},
    {"id":"d","parent":"scene","index":"a3","type":"rect","x":700,"y":500,"width":100,"height":60,"fill":"#111111"},
    {"id":"lock","parent":"scene","index":"a4","type":"rect","x":900,"y":700,"width":50,"height":50,"fill":"#111111","locked":true},
    {"id":"turned","parent":"scene","index":"a5","type":"group","x":500,"y":800,"width":200,"height":200,"rotation":90},
    {"id":"inner","parent":"turned","index":"a0","type":"rect","x":0,"y":0,"width":50,"height":50,"fill":"#111111"}
  ]
}"##;

fn row_tools() -> Tools {
    let document: Document = io::parse(ROW).expect("the project parses");
    Tools::new(SessionHandle::from_document(document), Host::new())
}

fn at(tools: &Tools, id: &str) -> (f64, f64) {
    let document = document(tools);
    let layer = document.get(&NodeId::from(id)).unwrap().layer().unwrap();
    (layer.x, layer.y)
}

#[test]
fn align_lines_layers_up_on_the_box_around_them_in_one_undo_step() {
    let tools = row_tools();
    let result = apply(
        &tools,
        json!([{ "op": "align", "ids": ["a", "b", "c", "d"], "to": "bottom" }]),
    );
    assert_eq!(result["applied"], 1);
    assert_eq!(result["summary"], "Align 4 layers");
    // The lowest bottom is d's, 560.
    assert_eq!(at(&tools, "a"), (0.0, 500.0));
    assert_eq!(at(&tools, "b"), (130.0, 500.0));
    assert_eq!(at(&tools, "c"), (400.0, 500.0));
    assert_eq!(at(&tools, "d"), (700.0, 500.0));
    // One step, made by the agent, that undoes the lot.
    let steps = tools
        .session()
        .read(|session| session.undo_steps().to_vec());
    assert_eq!(steps.len(), 1);
    assert_eq!(steps[0].origin, Origin::Agent);
    tools.session().undo().unwrap();
    assert_eq!(at(&tools, "a"), (0.0, 10.0));
    assert_eq!(at(&tools, "c"), (400.0, 300.0));
}

#[test]
fn each_place_lines_up_its_own_way_and_one_layer_goes_to_its_parent() {
    for (to, expected) in [
        ("left", (0.0, 200.0)),
        ("horizontal_center", (475.0, 200.0)),
        ("right", (950.0, 200.0)),
        ("top", (130.0, 0.0)),
        ("vertical_center", (130.0, 470.0)),
        ("bottom", (130.0, 940.0)),
    ] {
        let tools = row_tools();
        apply(&tools, json!([{ "op": "align", "id": "b", "to": to }]));
        assert_eq!(at(&tools, "b"), expected, "{to}");
    }
}

#[test]
fn align_takes_a_temp_id_from_the_same_batch() {
    let tools = row_tools();
    let result = apply(
        &tools,
        json!([
            { "op": "add", "temp_id": "new", "parent": "scene",
              "node": { "type": "rect", "x": 600, "y": 900, "width": 40, "height": 40,
                        "fill": "#FF0000" } },
            { "op": "align", "ids": ["a", "new"], "to": "right" },
        ]),
    );
    assert_eq!(result["summary"], "Add 1 layer and align 2 layers");
    // a is 100 wide at 0, the new rect ends at 640: a's right edge goes there.
    assert_eq!(at(&tools, "a"), (540.0, 10.0));
}

#[test]
fn layers_in_a_turned_group_are_lined_up_as_seen_and_move_in_the_groups_space() {
    let tools = row_tools();
    // "inner" is seen from 650 to 700 across; "a" from 0 to 100.
    apply(
        &tools,
        json!([{ "op": "align", "ids": ["a", "inner"], "to": "left" }]),
    );
    // It moved along its group's y, which runs across the artboard.
    assert_eq!(at(&tools, "inner"), (0.0, 650.0));
    assert_eq!(at(&tools, "a"), (0.0, 10.0));
    let bounds = document(&tools)
        .world_bounds(&NodeId::from("inner"))
        .unwrap();
    assert!(bounds.x.abs() < 0.01, "{bounds:?}");
}

#[test]
fn locked_layers_are_not_moved() {
    let tools = row_tools();
    apply(
        &tools,
        json!([{ "op": "align", "ids": ["a", "lock"], "to": "right" }]),
    );
    assert_eq!(at(&tools, "lock"), (900.0, 700.0));
    assert_eq!(at(&tools, "a"), (850.0, 10.0));
    let error = refused(
        &tools,
        json!([{ "op": "align", "id": "lock", "to": "left" }]),
    );
    assert!(
        error["message"].as_str().unwrap().contains("is locked"),
        "{error}"
    );
}

#[test]
fn distribute_makes_the_gaps_equal_and_keeps_the_outer_two() {
    let tools = row_tools();
    let result = apply(
        &tools,
        json!([{ "op": "distribute", "ids": ["d", "b", "a", "c"], "axis": "horizontal" }]),
    );
    assert_eq!(result["summary"], "Distribute 4 layers");
    // 0 to 800 holds 350 of layers: three gaps of 150.
    assert_eq!(at(&tools, "a"), (0.0, 10.0));
    assert_eq!(at(&tools, "b"), (250.0, 200.0));
    assert_eq!(at(&tools, "c"), (450.0, 300.0));
    assert_eq!(at(&tools, "d"), (700.0, 500.0));
}

#[test]
fn distribute_down_works_on_tops_and_bottoms() {
    let tools = row_tools();
    apply(
        &tools,
        json!([{ "op": "distribute", "ids": ["a", "b", "d"], "axis": "vertical" }]),
    );
    // 10 to 560 holds 180 of layers: gaps of 185, so b starts 185 below a's bottom.
    assert_eq!(at(&tools, "b").1, 255.0);
}

#[test]
fn distribute_needs_three_layers_and_says_so() {
    let tools = row_tools();
    let error = refused(
        &tools,
        json!([{ "op": "distribute", "ids": ["a", "b"], "axis": "horizontal" }]),
    );
    assert_eq!(error["op"], "distribute");
    assert_eq!(
        error["message"],
        "Distributing needs at least 3 layers that can move, and only 2 can."
    );
}

#[test]
fn scenes_cannot_be_lined_up() {
    let tools = row_tools();
    let error = refused(
        &tools,
        json!([{ "op": "align", "id": "scene", "to": "left" }]),
    );
    assert!(
        error["message"]
            .as_str()
            .unwrap()
            .contains("cannot be aligned; only layers can"),
        "{error}"
    );
}

#[test]
fn a_place_or_a_direction_that_is_not_one_says_what_the_choices_are() {
    let tools = row_tools();
    // "center" is not a guess: which way?
    let error = refused(
        &tools,
        json!([{ "op": "align", "id": "a", "to": "center" }]),
    );
    assert_eq!(error["field"], "to");
    let message = error["message"].as_str().unwrap();
    assert!(
        message.contains("\"horizontal_center\" lines the centers up on one vertical line"),
        "{message}"
    );
    assert!(
        message.contains("\"vertical_center\" on one horizontal line"),
        "{message}"
    );
    // A slip gets a suggestion.
    let error = refused(&tools, json!([{ "op": "align", "id": "a", "to": "lft" }]));
    assert!(
        error["message"]
            .as_str()
            .unwrap()
            .contains("Did you mean \"left\"?"),
        "{error}"
    );
    // Nothing to say where.
    let error = refused(&tools, json!([{ "op": "align", "id": "a" }]));
    assert_eq!(error["field"], "to");
    let error = refused(
        &tools,
        json!([{ "op": "distribute", "ids": ["a", "b", "c"], "axis": "diagonal" }]),
    );
    assert_eq!(error["field"], "axis");
    assert!(
        error["message"]
            .as_str()
            .unwrap()
            .contains("\"horizontal\"")
    );
    let error = refused(
        &tools,
        json!([{ "op": "distribute", "ids": ["a", "b", "c"] }]),
    );
    assert_eq!(error["field"], "axis");
}

#[test]
fn the_names_models_reach_for_mean_the_operations() {
    let tools = row_tools();
    let result = apply(
        &tools,
        json!([
            { "op": "line_up", "ids": ["a", "b"], "to": "left" },
            { "op": "space_evenly", "ids": ["a", "b", "d"], "axis": "vertical" },
        ]),
    );
    assert_eq!(result["summary"], "Align 2 layers and distribute 3 layers");
}

#[test]
fn a_dry_run_changes_nothing_and_a_failure_halfway_changes_nothing() {
    let tools = row_tools();
    let result = call(
        &tools,
        "apply_edits",
        json!({ "dry_run": true,
                "operations": [{ "op": "align", "ids": ["a", "b"], "to": "left" }] }),
    );
    assert_eq!(result["valid"], true);
    assert_eq!(at(&tools, "b"), (130.0, 200.0));
    let error = refused(
        &tools,
        json!([
            { "op": "align", "ids": ["a", "b"], "to": "left" },
            { "op": "align", "ids": ["a", "b"], "to": "sideways" },
        ]),
    );
    assert_eq!(error["operation"], 1);
    assert_eq!(
        at(&tools, "b"),
        (130.0, 200.0),
        "the first align was dropped too"
    );
}

#[test]
fn an_operation_only_takes_its_own_fields() {
    let tools = row_tools();
    let error = refused(
        &tools,
        json!([{ "op": "align", "ids": ["a", "b"], "axis": "horizontal", "to": "left" }]),
    );
    assert_eq!(error["field"], "axis");
}

#[test]
fn text_that_sizes_itself_to_its_words_comes_with_a_warning() {
    let tools = demo_tools();
    let result = apply(
        &tools,
        json!([{ "op": "align", "ids": ["title", "badge"], "to": "left" }]),
    );
    let warnings = result["warnings"].as_array().expect("a warning");
    assert!(
        warnings[0]
            .as_str()
            .unwrap()
            .contains("sizes its box to its words"),
        "{result}"
    );
    // Nothing of the kind for layers whose box is what is drawn.
    let tools = row_tools();
    let result = apply(
        &tools,
        json!([{ "op": "align", "ids": ["a", "b"], "to": "left" }]),
    );
    assert!(result.get("warnings").is_none(), "{result}");
}

#[test]
fn the_schema_offers_the_new_operations_and_their_fields() {
    let tools = demo_tools();
    let schema: Value = tools
        .list()
        .into_iter()
        .find(|tool| tool.name == "apply_edits")
        .map(|tool| tool.input_schema)
        .expect("apply_edits is listed");
    let item = &schema["properties"]["operations"]["items"]["properties"];
    let ops: Vec<&str> = item["op"]["enum"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(Value::as_str)
        .collect();
    assert!(
        ops.contains(&"align") && ops.contains(&"distribute"),
        "{ops:?}"
    );
    assert_eq!(item["to"]["enum"].as_array().unwrap().len(), 6);
    assert_eq!(item["axis"]["enum"], json!(["horizontal", "vertical"]));
}
