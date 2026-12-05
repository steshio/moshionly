//! Actions that play more than once: a number of times, forever, back and
//! forth, with a pause between.

use serde_json::json;

use super::*;
use crate::model::Repeat;

/// The opacity of the layer at each time.
fn opacity(document: &Document, times: &[f64]) -> Vec<f64> {
    samples(document, Property::Opacity, times)
}

/// A linear fade of a layer at rest, from 0 to 100 over the first second,
/// with the given extra fields (`repeat` and so on).
fn fading(extra: serde_json::Value) -> Document {
    let mut fade = json!({ "type": "opacity", "start": 0, "end": 1000, "from": 0, "to": 100 });
    fade.as_object_mut()
        .unwrap()
        .extend(extra.as_object().unwrap().clone());
    animated(json!({}), json!([fade]))
}

#[test]
fn an_action_plays_the_number_of_times_it_is_told_to() {
    let document = fading(json!({ "repeat": 3 }));
    assert_eq!(
        opacity(
            &document,
            &[0.0, 500.0, 999.0, 1000.0, 1500.0, 2500.0, 3000.0, 9000.0]
        ),
        [0.0, 50.0, 99.9, 0.0, 50.0, 50.0, 100.0, 100.0],
        "each play starts over, and after the last it holds its end"
    );
    // Played once, nothing changes.
    let once = fading(json!({}));
    assert_eq!(opacity(&once, &[1500.0, 2500.0]), [100.0, 100.0]);
    let explicit = fading(json!({ "repeat": 1 }));
    assert_eq!(opacity(&explicit, &[1500.0]), [100.0]);
}

#[test]
fn forever_plays_until_the_end_of_the_scene_and_beyond() {
    let document = fading(json!({ "repeat": "forever" }));
    assert_eq!(
        opacity(&document, &[250.0, 1250.0, 1_000_250.0, 99_999_750.0]),
        [25.0, 25.0, 25.0, 75.0]
    );
}

#[test]
fn back_and_forth_plays_every_other_time_in_reverse() {
    let document = fading(json!({ "repeat": 3, "alternate": true }));
    assert_eq!(
        opacity(
            &document,
            &[
                250.0, 1000.0, 1250.0, 1750.0, 2000.0, 2250.0, 3000.0, 5000.0
            ]
        ),
        [25.0, 100.0, 75.0, 25.0, 0.0, 25.0, 100.0, 100.0]
    );
    // An even number of plays ends where it began.
    let even = fading(json!({ "repeat": 2, "alternate": true }));
    assert_eq!(opacity(&even, &[1500.0, 2000.0, 5000.0]), [50.0, 0.0, 0.0]);
}

#[test]
fn the_way_back_is_the_way_there_played_backwards() {
    // The easing is mirrored with it: a slow start there is a slow end
    // back, so the motion at one moment of a play is that of the moment as
    // far from the turning point on the other side.
    let document = animated(
        json!({}),
        json!([{
            "type": "opacity", "start": 0, "end": 1000, "from": 0, "to": 100,
            "easing": { "type": "accelerate" }, "repeat": 2, "alternate": true
        }]),
    );
    for x in [50.0, 200.0, 500.0, 900.0] {
        let there = opacity(&document, &[1000.0 - x])[0];
        let back = opacity(&document, &[1000.0 + x])[0];
        assert!(close(there, back), "{x}: {there} against {back}");
    }
    let slow_start = opacity(&document, &[100.0])[0];
    assert!(slow_start < 10.0, "accelerate starts slowly: {slow_start}");
    assert!(
        opacity(&document, &[1900.0])[0] < 10.0,
        "and the way back ends slowly"
    );
}

#[test]
fn a_gap_holds_the_end_of_a_play_until_the_next_one_starts() {
    let document = fading(json!({ "repeat": 2, "repeat_gap": 500 }));
    assert_eq!(
        opacity(
            &document,
            &[1000.0, 1250.0, 1499.0, 1500.0, 2000.0, 2500.0, 4000.0]
        ),
        [100.0, 100.0, 100.0, 0.0, 50.0, 100.0, 100.0]
    );
}

#[test]
fn a_missing_start_value_is_picked_up_again_on_every_play() {
    // A layer at 100% fading to 0 and starting over from where it was.
    let document = animated(
        json!({}),
        json!([{ "type": "opacity", "start": 0, "end": 1000, "to": 0, "repeat": 2 }]),
    );
    assert_eq!(
        opacity(&document, &[500.0, 1000.0, 1500.0, 2000.0]),
        [50.0, 100.0, 50.0, 0.0]
    );
}

#[test]
fn a_turn_repeated_three_times_turns_three_times_as_far() {
    let document = animated(
        json!({}),
        json!([{ "type": "rotate", "start": 0, "end": 1000, "to": 360, "repeat": 3 }]),
    );
    let angle = |times: &[f64]| -> Vec<f64> {
        let degrees = samples(&document, Property::Rotation, times);
        degrees.iter().map(|d| (d * 1e6).round() / 1e6).collect()
    };
    assert_eq!(
        angle(&[0.0, 500.0, 1000.0, 1500.0, 2999.0, 3000.0, 9000.0]),
        [0.0, 180.0, 360.0, 540.0, 1079.64, 1080.0, 1080.0],
        "every play carries on from where the one before ended"
    );
    // The turn is steady across the joins: no jump back to 0.
    let before = angle(&[999.9])[0];
    let after = angle(&[1000.1])[0];
    assert!((after - before - 0.2 * 0.36).abs() < 1e-6);

    let forever = animated(
        json!({}),
        json!([{ "type": "rotate", "start": 0, "end": 1000, "to": 360, "repeat": "forever" }]),
    );
    assert_eq!(samples(&forever, Property::Rotation, &[10_500.0]), [3780.0]);
}

#[test]
fn a_move_that_goes_back_and_forth_stays_between_its_ends() {
    let document = animated(
        json!({}),
        json!([{
            "type": "move", "start": 0, "end": 1000, "to": { "x": 100 },
            "repeat": "forever", "alternate": true
        }]),
    );
    assert_eq!(
        samples(
            &document,
            Property::X,
            &[
                0.0,
                500.0,
                1000.0,
                1500.0,
                2000.0,
                2500.0,
                1_000_000.0,
                1_001_500.0
            ]
        ),
        [100.0, 150.0, 200.0, 150.0, 100.0, 150.0, 100.0, 150.0],
        "the layer rests at x of 100, and floats 100 further and back"
    );
}

#[test]
fn a_move_that_starts_over_goes_further_every_time() {
    let document = animated(
        json!({}),
        json!([{
            "type": "move", "start": 0, "end": 1000, "from": { "x": 10 }, "to": { "x": 30 },
            "repeat": 3, "repeat_gap": 1000
        }]),
    );
    // Each play adds 20 on top of the one before; between plays it holds.
    assert_eq!(
        samples(
            &document,
            Property::X,
            &[0.0, 1000.0, 1500.0, 2000.0, 3000.0, 4000.0, 5000.0, 9000.0]
        ),
        [110.0, 130.0, 130.0, 130.0, 150.0, 150.0, 170.0, 170.0]
    );
}

#[test]
fn a_repeating_action_stays_the_latest_started_through_its_plays() {
    // Plays 0..1000, 1000..2000 and so on; another fade starts at 2500.
    let document = animated(
        json!({}),
        json!([
            { "type": "opacity", "start": 0, "end": 1000, "from": 0, "to": 100, "repeat": "forever" },
            { "type": "opacity", "start": 2500, "end": 3000, "to": 10 }
        ]),
    );
    assert_eq!(
        opacity(&document, &[2400.0, 2500.0, 2750.0, 3000.0, 3500.0, 4500.0]),
        [40.0, 50.0, 30.0, 10.0, 10.0, 10.0],
        "the second takes over from where the first was and the first never comes back"
    );
}

#[test]
fn presets_play_again_too() {
    let document = animated(
        json!({}),
        json!([{ "type": "fade_in", "start": 0, "end": 1000, "repeat": 2 }]),
    );
    assert_eq!(
        opacity(&document, &[0.0, 500.0, 1000.0, 1500.0, 2000.0, 4000.0]),
        [0.0, 50.0, 0.0, 50.0, 100.0, 100.0]
    );
    let sliding = animated(
        json!({}),
        json!([{
            "type": "slide_in", "start": 0, "end": 1000, "direction": "left", "distance": 100,
            "fade": false, "repeat": "forever", "alternate": true
        }]),
    );
    assert_eq!(
        samples(&sliding, Property::X, &[0.0, 500.0, 1000.0, 1500.0, 2000.0]),
        [200.0, 150.0, 100.0, 150.0, 200.0],
        "in from the right and out again, round and round"
    );
}

#[test]
fn text_animations_play_again_as_a_whole() {
    // Five letters, 100 apart, each taking 600 of the 1000, two times.
    let document = animated_text(
        json!({}),
        json!([{ "type": "text_in", "start": 0, "end": 1000, "stagger": 100, "repeat": 2 }]),
    );
    let first = pieces(&document, 300.0);
    assert_eq!(
        first,
        [piece("H", 0.5), piece("i", 0.333333), piece("y", 0.166667)]
    );
    assert!(
        pieces(&document, 1000.0).is_empty(),
        "the second play starts with nothing in"
    );
    assert_eq!(pieces(&document, 1300.0), first);
    assert_eq!(pieces(&document, 2000.0), [piece("Hi you", 1.0)]);
    assert_eq!(pieces(&document, 7000.0), [piece("Hi you", 1.0)]);

    // Back and forth: the second play is the first one run in reverse.
    let back = animated_text(
        json!({}),
        json!([{
            "type": "text_in", "start": 0, "end": 1000, "stagger": 100,
            "repeat": 2, "alternate": true
        }]),
    );
    assert_eq!(pieces(&back, 1300.0), pieces(&back, 700.0));
    assert!(pieces(&back, 2000.0).is_empty(), "out again at the end");
}

#[test]
fn a_counter_counts_again_on_every_play() {
    let document = animated_text(
        json!({ "content": "Top 100" }),
        json!([{ "type": "counter", "start": 0, "end": 1000, "from": 0, "repeat": 2 }]),
    );
    let shown = |time: f64| content(&document, time);
    assert_eq!(
        [500.0, 1000.0, 1500.0, 2000.0].map(shown),
        ["Top 50", "Top 0", "Top 50", "Top 100"]
    );
}

#[test]
fn an_action_without_length_cannot_repeat() {
    let document = animated(
        json!({}),
        json!([{
            "type": "opacity", "start": 500, "end": 500, "from": 0, "to": 100,
            "repeat": "forever", "repeat_gap": 100
        }]),
    );
    assert_eq!(
        opacity(&document, &[0.0, 500.0, 5000.0]),
        [0.0, 100.0, 100.0]
    );
}

#[test]
fn only_the_plays_count_as_running() {
    let document = animated(
        json!({}),
        json!([{
            "type": "opacity", "start": 0, "end": 1000, "to": 50, "repeat": 2, "repeat_gap": 500
        }]),
    );
    let running = |time: f64| animations_active_at(&document, &id("ab"), time).len();
    assert_eq!(
        [0.0, 1000.0, 1250.0, 1500.0, 2500.0, 2501.0, 9000.0].map(running),
        [1, 1, 0, 1, 1, 0, 0],
        "not in the pause, and not after the last play"
    );
    let once = fading(json!({}));
    let running = |time: f64| animations_active_at(&once, &id("ab"), time).len();
    assert_eq!([0.0, 1000.0, 1001.0].map(running), [1, 1, 0]);
}

#[test]
fn the_values_of_every_play_stay_in_range() {
    // Plays, mirrored plays and pauses never leave the two ends, and keep
    // reaching them.
    let document = fading(json!({ "repeat": "forever", "alternate": true, "repeat_gap": 100 }));
    let later: Vec<f64> = (0..400)
        .map(|step| 1000.0 + f64::from(step) * 37.0)
        .collect();
    let values = opacity(&document, &later);
    assert!(values.iter().all(|value| (0.0..=100.0).contains(value)));
    assert!(values.iter().any(|value| *value < 5.0));
    assert!(values.iter().any(|value| *value > 95.0));
}

#[test]
fn an_action_can_be_read_as_if_it_played_once_without_copying_the_document() {
    let document = fading(json!({ "repeat": 3 }));
    let layer = id("r");
    let animations = document.animations_targeting(&layer);
    let mut once = animations[0].clone();
    once.data.timing_mut().unwrap().repeat = Repeat::Times(1);
    let opacity_at = |animations: &[&Node], time: f64| match value_among(
        &document,
        &layer,
        animations,
        Property::Opacity,
        time,
    ) {
        Some(PropertyValue::Number(opacity)) => opacity,
        other => panic!("not a number: {other:?}"),
    };
    // The second play starts over at 1000 ms; played once, 1000 ms is the
    // end of the fade.
    assert_eq!(opacity_at(&animations, 1000.0), 0.0);
    assert_eq!(opacity_at(&[&once], 1000.0), 100.0);
    // With none standing in, the layer is at rest; and the document itself
    // is as it was.
    assert_eq!(opacity_at(&[], 1000.0), 100.0);
    assert_eq!(opacity(&document, &[1000.0]), [0.0]);
    assert_eq!(
        effects_among(&document, &layer, &animations, 500.0),
        effects_at(&document, &layer, 500.0)
    );
}

#[test]
fn drawn_frames_in_a_later_play_are_those_of_the_first() {
    // Everything that draws, the renderers and the exports, reads scenes:
    // the scene half way through the third play is the one half way
    // through the first, and the way back mirrors the way there.
    let document = animated(
        json!({}),
        json!([
            { "type": "opacity", "start": 0, "end": 1000, "from": 20, "to": 80, "repeat": 3 },
            { "type": "scale", "start": 0, "end": 1000, "from": 1, "to": 2, "repeat": 3 }
        ]),
    );
    let first = at(&document, 250.0);
    assert_eq!(at(&document, 2250.0).nodes, first.nodes);
    assert_ne!(at(&document, 750.0).nodes, first.nodes);

    let back = animated(
        json!({}),
        json!([{
            "type": "scale", "start": 0, "end": 1000, "from": 1, "to": 2,
            "repeat": 2, "alternate": true
        }]),
    );
    assert_eq!(at(&back, 1250.0).nodes, at(&back, 750.0).nodes);
}
