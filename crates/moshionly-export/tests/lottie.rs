//! Lottie export: the file parses, has what players need, converts every
//! kind of layer, and its keyframes land on Moshionly's own values.

mod common;

use std::fs;
use std::sync::Arc;
use std::time::{Duration, Instant};

use moshionly_core::eval::{Property, PropertyValue, value_at};
use moshionly_core::{Document, Easing, NodeId, ease, io};
use moshionly_export::{
    CancelToken, ExportError, ExportJob, Exported, Format, FrameRate, LottieImages, Phase, Settings,
};
use moshionly_render::{AssetLoader, FontLibrary, Renderer};
use serde_json::Value;

/// Exports `document` as Lottie with `settings` and returns the parsed
/// file and what the export reported.
fn export_document(document: Arc<Document>, settings: Settings) -> (Value, Exported) {
    export_with_fonts(document, settings, FontLibrary::bundled())
}

/// Exports `document` as Lottie with `settings`, drawing text with `fonts`.
fn export_with_fonts(
    document: Arc<Document>,
    settings: Settings,
    fonts: FontLibrary,
) -> (Value, Exported) {
    let dir = tempfile::tempdir().unwrap();
    let destination = dir.path().join("animation.json");
    let artboard = document.artboards()[0].clone();
    let job = ExportJob::new(document, artboard, Format::Lottie, &destination)
        .with_project_file(common::demo_path())
        .with_settings(settings)
        .with_renderer(Renderer::new(
            fonts,
            AssetLoader::new(Some(common::demo_path())),
        ));
    let (result, reports) = common::run(&job);
    let exported = result.expect("the document exports as Lottie");
    assert!(!reports.is_empty(), "progress is reported");
    let text = fs::read_to_string(&destination).unwrap();
    assert_eq!(exported.bytes, text.len() as u64, "the size is reported");
    let lottie = serde_json::from_str(&text).expect("the file is JSON");
    (lottie, exported)
}

/// Exports the demo as Lottie with `settings`.
fn export(settings: Settings) -> (Value, Exported) {
    export_document(common::demo(), settings)
}

/// A document from its nodes, on a 1000 by 600 artboard lasting
/// `duration` milliseconds.
fn document(duration: f64, nodes: &str) -> Arc<Document> {
    let text = format!(
        r##"{{"format":"moshionly","version":1,"name":"Test","nodes":[
            {{"id":"board","parent":null,"index":"a0","type":"artboard","name":"Board",
              "width":1000,"height":600,"duration":{duration},"fill":"#FFFFFF"}}
            {nodes}
        ]}}"##
    );
    Arc::new(io::parse(&text).expect("the test document is valid"))
}

/// The layer named `name` in a list of Lottie layers.
fn layer<'a>(layers: &'a Value, name: &str) -> &'a Value {
    layers
        .as_array()
        .unwrap()
        .iter()
        .find(|layer| layer["nm"] == name)
        .unwrap_or_else(|| panic!("a layer named {name}"))
}

/// A Lottie property's value at `frame`, worked out the way players do.
fn evaluate(property: &Value, frame: f64) -> Vec<f64> {
    let numbers = |value: &Value| -> Vec<f64> {
        match value {
            Value::Array(items) => items.iter().map(|v| v.as_f64().unwrap()).collect(),
            number => vec![number.as_f64().unwrap()],
        }
    };
    if property["a"] != 1 {
        return numbers(&property["k"]);
    }
    let keys = property["k"].as_array().unwrap();
    let time = |key: &Value| key["t"].as_f64().unwrap();
    let next = keys.partition_point(|key| time(key) <= frame);
    if next == 0 {
        return numbers(&keys[0]["s"]);
    }
    if next == keys.len() {
        return numbers(&keys[keys.len() - 1]["s"]);
    }
    let (key, after) = (&keys[next - 1], &keys[next]);
    let from = numbers(&key["s"]);
    if key["h"] == 1 {
        return from;
    }
    let to = numbers(&after["s"]);
    let handle = |side: &str, axis: &str| key[side][axis].as_f64().unwrap();
    let easing = Easing::Bezier {
        x1: handle("o", "x"),
        y1: handle("o", "y"),
        x2: handle("i", "x"),
        y2: handle("i", "y"),
    };
    let progress = ease(&easing, (frame - time(key)) / (time(after) - time(key)));
    from.iter()
        .zip(&to)
        .map(|(from, to)| from + (to - from) * progress)
        .collect()
}

/// A layer's position at `frame`, joined or split.
fn position(layer: &Value, frame: f64) -> [f64; 2] {
    let p = &layer["ks"]["p"];
    if p["s"] == true {
        [evaluate(&p["x"], frame)[0], evaluate(&p["y"], frame)[0]]
    } else if p.is_null() {
        [0.0, 0.0]
    } else {
        let value = evaluate(p, frame);
        [value[0], value[1]]
    }
}

/// A transform value of a layer at `frame`, or `default` when it is left
/// out.
fn transform(layer: &Value, key: &str, frame: f64, default: f64) -> f64 {
    let property = &layer["ks"][key];
    if property.is_null() {
        default
    } else {
        evaluate(property, frame)[0]
    }
}

fn number(document: &Document, layer: &str, property: Property, ms: f64) -> f64 {
    match value_at(document, &NodeId::from(layer), property, ms) {
        Some(PropertyValue::Number(value)) => value,
        other => panic!("{layer} {property:?}: {other:?}"),
    }
}

#[test]
fn the_file_has_what_players_need() {
    let (lottie, exported) = export(Settings::default());
    assert_eq!(lottie["v"].as_str().map(|v| v.starts_with('5')), Some(true));
    assert_eq!(lottie["fr"], 30);
    assert_eq!(lottie["ip"], 0);
    assert_eq!(lottie["op"], 120, "four seconds at 30 frames per second");
    assert_eq!(
        (lottie["w"].clone(), lottie["h"].clone()),
        (1080.into(), 1080.into())
    );
    assert!(lottie["layers"].is_array());
    assert!(lottie["assets"].is_array());
    for layer in lottie["layers"].as_array().unwrap() {
        for key in ["ty", "ind", "ks", "ip", "op", "st"] {
            assert!(!layer[key].is_null(), "every layer has {key}: {layer}");
        }
    }
    assert_eq!(exported.frames, 120);
    assert_eq!(exported.duration_ms, Some(4000.0));
}

#[test]
fn the_range_and_rate_are_kept() {
    let settings = Settings::default()
        .with_frame_rate(FrameRate::FPS_60)
        .with_range(Some(1000.0), Some(2000.0));
    let (lottie, _) = export(settings);
    assert_eq!(lottie["fr"], 60);
    assert_eq!(lottie["op"], 60);
}

/// Every easing, by the name of the layer that uses it.
fn easings() -> Vec<(&'static str, Easing)> {
    vec![
        ("linear", Easing::Linear),
        ("smooth", Easing::smooth()),
        ("natural", Easing::natural()),
        ("slow_down", Easing::slow_down()),
        ("accelerate", Easing::accelerate()),
        ("overshoot", Easing::Overshoot { intensity: 100.0 }),
        ("elastic", Easing::Elastic { intensity: 100.0 }),
        ("bounce", Easing::Bounce { intensity: 100.0 }),
        (
            "bezier",
            Easing::Bezier {
                x1: 0.7,
                y1: -0.6,
                x2: 0.2,
                y2: 1.5,
            },
        ),
    ]
}

#[test]
fn keyframes_land_on_the_values_of_every_easing_at_every_frame() {
    let mut nodes = String::new();
    for (index, (name, easing)) in easings().iter().enumerate() {
        let easing = serde_json::to_string(easing).unwrap();
        nodes.push_str(&format!(
            r##",{{"id":"{name}","parent":"board","index":"a{index}","type":"rect","name":"{name}",
                 "x":20,"y":{y},"width":40,"height":40,"fill":"#0D99FF"}}
               ,{{"id":"{name}m","parent":"board","index":"a{index}","type":"move","target":"{name}",
                 "start":300,"end":1700,"easing":{easing},"to":{{"x":800,"y":-10}}}}
               ,{{"id":"{name}o","parent":"board","index":"b{index}","type":"opacity","target":"{name}",
                 "start":500,"end":1500,"easing":{easing},"from":10}}"##,
            y = 40 + index * 60,
        ));
    }
    let document = document(2000.0, &nodes);
    let (lottie, exported) = export_document(document.clone(), Settings::default());
    assert!(exported.warnings.is_empty(), "{:?}", exported.warnings);
    for (name, easing) in easings() {
        let layer = layer(&lottie["layers"], name);
        let keyframes = layer["ks"]["p"]["k"].as_array().map_or(0, Vec::len);
        if easing.control_points().is_some() {
            assert!(keyframes <= 4, "{name}: {keyframes} keyframes");
        }
        for frame in 0..=60 {
            let ms = f64::from(frame) * 1000.0 / 30.0;
            let x = number(&document, name, Property::X, ms) + 20.0;
            let y = number(&document, name, Property::Y, ms) + 20.0;
            let [px, py] = position(layer, f64::from(frame));
            assert!(
                (px - x).abs() <= 0.11 && (py - y).abs() <= 0.11,
                "{name} at frame {frame}: ({px}, {py}) instead of ({x}, {y})"
            );
            let opacity = number(&document, name, Property::Opacity, ms);
            let got = transform(layer, "o", f64::from(frame), 100.0);
            assert!(
                (got - opacity).abs() <= 0.1,
                "{name} at frame {frame}: opacity {got} instead of {opacity}"
            );
        }
    }
}

#[test]
fn combined_animations_land_on_the_values_at_every_frame() {
    // Two moves that add up, a fade cut off by another, a scale that
    // replaces another and a hide and show.
    let nodes = r##",{"id":"box","parent":"board","index":"a0","type":"rect","name":"Box",
            "x":100,"y":100,"width":80,"height":60,"fill":"#0D99FF","rotation":10}
        ,{"id":"m1","parent":"board","index":"a0","type":"move","target":"box",
            "start":0,"end":1200,"easing":{"type":"smooth"},"to":{"x":400,"y":0}}
        ,{"id":"m2","parent":"board","index":"a1","type":"move","target":"box",
            "start":600,"end":1800,"easing":{"type":"elastic"},"to":{"x":0,"y":300}}
        ,{"id":"o1","parent":"board","index":"a2","type":"opacity","target":"box",
            "start":0,"end":1000,"easing":{"type":"linear"},"from":0,"to":100}
        ,{"id":"o2","parent":"board","index":"a3","type":"opacity","target":"box",
            "start":500,"end":1500,"easing":{"type":"bounce"},"to":20}
        ,{"id":"s1","parent":"board","index":"a4","type":"scale","target":"box",
            "start":200,"end":900,"easing":{"type":"overshoot"},"to":2}
        ,{"id":"s2","parent":"board","index":"a5","type":"scale","target":"box",
            "start":700,"end":1600,"easing":{"type":"slow_down"},"to":0.5}
        ,{"id":"r1","parent":"board","index":"a6","type":"spin_in","target":"box",
            "start":0,"end":800,"easing":{"type":"natural"},"angle":180}
        ,{"id":"h1","parent":"board","index":"a7","type":"hide","target":"box","start":1100}
        ,{"id":"h2","parent":"board","index":"a8","type":"show","target":"box","start":1300}"##;
    let document = document(2000.0, nodes);
    for fps in [FrameRate::FPS_30, FrameRate::FPS_24, FrameRate::FPS_60] {
        let settings = Settings::default().with_frame_rate(fps);
        let (lottie, _) = export_document(document.clone(), settings);
        let layer = layer(&lottie["layers"], "Box");
        let frames = (2.0 * fps.fps()) as u32;
        for frame in 0..frames {
            let ms = fps.time_of(u64::from(frame));
            let x = number(&document, "box", Property::X, ms) + 40.0;
            let y = number(&document, "box", Property::Y, ms) + 30.0;
            let [px, py] = position(layer, f64::from(frame));
            assert!(
                (px - x).abs() <= 0.11 && (py - y).abs() <= 0.11,
                "at frame {frame} of {fps}: ({px}, {py}) instead of ({x}, {y})"
            );
            let visible = matches!(
                value_at(&document, &NodeId::from("box"), Property::Visible, ms),
                Some(PropertyValue::Flag(true))
            );
            let opacity = if visible {
                number(&document, "box", Property::Opacity, ms)
            } else {
                0.0
            };
            let got = transform(layer, "o", f64::from(frame), 100.0);
            assert!(
                (got - opacity).abs() <= 0.1,
                "at frame {frame} of {fps}: opacity {got} instead of {opacity}"
            );
            let scale = 100.0 * number(&document, "box", Property::Scale, ms);
            let got = transform(layer, "s", f64::from(frame), 100.0);
            assert!(
                (got - scale).abs() <= 0.04,
                "at frame {frame} of {fps}: scale {got} instead of {scale}"
            );
            let rotation = number(&document, "box", Property::Rotation, ms);
            let got = transform(layer, "r", f64::from(frame), 0.0);
            assert!(
                (got - rotation).abs() <= 0.02,
                "at frame {frame} of {fps}: rotation {got} instead of {rotation}"
            );
        }
    }
}

/// The number of keyframes of a Lottie property; 0 when it is fixed.
fn keyframes(property: &Value) -> usize {
    property["k"]
        .as_array()
        .filter(|_| property["a"] == 1)
        .map_or(0, Vec::len)
}

#[test]
fn repeating_actions_land_on_the_values_at_every_frame() {
    // A fade that plays three times with pauses, a turn that never stops,
    // a move that goes back and forth with a decelerating curve, a scale
    // that goes back and forth five times with an accelerating one and a
    // spring that goes back and forth forever, which has no cubic form.
    let nodes = r##",{"id":"box","parent":"board","index":"a0","type":"rect","name":"Box",
            "x":100,"y":100,"width":80,"height":60,"fill":"#0D99FF"}
        ,{"id":"o1","parent":"board","index":"a0","type":"opacity","target":"box",
            "start":0,"end":800,"easing":{"type":"linear"},"from":0,"to":100,
            "repeat":3,"repeat_gap":250}
        ,{"id":"r1","parent":"board","index":"a1","type":"rotate","target":"box",
            "start":0,"end":1000,"easing":{"type":"linear"},"to":360,"repeat":"forever"}
        ,{"id":"m1","parent":"board","index":"a2","type":"move","target":"box",
            "start":200,"end":900,"easing":{"type":"slow_down"},"to":{"x":300,"y":40},
            "repeat":"forever","alternate":true,"repeat_gap":100}
        ,{"id":"s1","parent":"board","index":"a3","type":"scale","target":"box",
            "start":0,"end":500,"easing":{"type":"accelerate"},"from":1,"to":2,
            "repeat":5,"alternate":true}
        ,{"id":"spring","parent":"board","index":"a1","type":"ellipse","name":"Spring",
            "x":100,"y":400,"width":50,"height":50,"fill":"#FF5733"}
        ,{"id":"m2","parent":"board","index":"a4","type":"move","target":"spring",
            "start":0,"end":900,"easing":{"type":"elastic"},"to":{"x":500},
            "repeat":"forever","alternate":true}"##;
    let document = document(3000.0, nodes);
    let (lottie, exported) = export_document(document.clone(), Settings::default());
    assert!(exported.warnings.is_empty(), "{:?}", exported.warnings);
    let layer_box = layer(&lottie["layers"], "Box");
    let spring = layer(&lottie["layers"], "Spring");
    for frame in 0..90 {
        let ms = f64::from(frame) * 1000.0 / 30.0;
        let frame = f64::from(frame);
        for (layer, id, centre) in [
            (layer_box, "box", (40.0, 30.0)),
            (spring, "spring", (25.0, 25.0)),
        ] {
            let x = number(&document, id, Property::X, ms) + centre.0;
            let y = number(&document, id, Property::Y, ms) + centre.1;
            let [px, py] = position(layer, frame);
            assert!(
                (px - x).abs() <= 0.11 && (py - y).abs() <= 0.11,
                "{id} at frame {frame}: ({px}, {py}) instead of ({x}, {y})"
            );
        }
        let opacity = number(&document, "box", Property::Opacity, ms);
        let got = transform(layer_box, "o", frame, 100.0);
        assert!(
            (got - opacity).abs() <= 0.1,
            "at frame {frame}: opacity {got} instead of {opacity}"
        );
        let scale = 100.0 * number(&document, "box", Property::Scale, ms);
        let got = transform(layer_box, "s", frame, 100.0);
        assert!(
            (got - scale).abs() <= 0.04,
            "at frame {frame}: scale {got} instead of {scale}"
        );
        let rotation = number(&document, "box", Property::Rotation, ms);
        let got = transform(layer_box, "r", frame, 0.0);
        assert!(
            (got - rotation).abs() <= 0.02,
            "at frame {frame}: rotation {got} instead of {rotation}"
        );
    }
    // The turn is one steady line for the whole export, from 0 to 1080
    // degrees in three seconds; it does not need a keyframe per turn.
    let turn = &layer_box["ks"]["r"];
    assert!(keyframes(turn) <= 3, "{} keyframes", keyframes(turn));
    assert!((evaluate(turn, 90.0)[0] - 1080.0).abs() < 0.05);
    // The fade has a keyframe or two for each of its three plays, and
    // starts over each time: half way through the first, then 100 in the
    // pause, then 0 as the second starts at 1050 ms, then half way again,
    // and 100 once the third is over at 2900 ms.
    let fade = &layer_box["ks"]["o"];
    assert!(keyframes(fade) <= 12);
    let at = |ms: f64| evaluate(fade, ms * 0.03)[0];
    assert_eq!(
        [400.0, 900.0, 1049.0, 1450.0, 2500.0, 2950.0].map(|ms| at(ms).round()),
        [50.0, 100.0, 100.0, 50.0, 50.0, 100.0]
    );
    // The scale goes up and down five times: a keyframe pair for each play,
    // not a keyframe for every little piece of its accelerating curve.
    let scale = &layer_box["ks"]["s"];
    assert!(keyframes(scale) <= 8, "{} keyframes", keyframes(scale));
    assert_eq!(evaluate(scale, 15.0), [200.0, 200.0], "up at 500 ms");
    assert_eq!(evaluate(scale, 30.0), [100.0, 100.0], "and back at 1000 ms");
    assert_eq!(
        evaluate(scale, 75.0),
        [200.0, 200.0],
        "the fifth play goes up"
    );
}

#[test]
fn letters_that_come_in_again_and_again_land_on_the_values_at_every_frame() {
    let nodes = r##",{"id":"para","parent":"board","index":"a0","type":"text","name":"Paragraph",
            "x":50,"y":50,"content":"Hi you","font_size":48,"fill":"#111111"}
        ,{"id":"in","parent":"board","index":"a1","type":"text_in","target":"para",
            "start":0,"end":1000,"effect":"slide_up","split":"letters","stagger":100,
            "repeat":3,"alternate":true,"repeat_gap":200}"##;
    let document = document(4000.0, nodes);
    let settings = Settings::default().with_frame_rate(FrameRate::FPS_60);
    let (lottie, exported) = export_document(document.clone(), settings);
    assert!(exported.warnings.is_empty(), "{:?}", exported.warnings);
    assert_letters_land(&document, &lottie, "Hi you", 1, (0.5, 240.0));
    // Each play of a letter is a keyframe pair, not a string of pieces.
    for group in layer(&lottie["layers"], "Paragraph")["shapes"]
        .as_array()
        .unwrap()
    {
        let piece = group["it"].as_array().unwrap().last().unwrap();
        assert!(keyframes(&piece["o"]) <= 10, "{}", keyframes(&piece["o"]));
        assert!(keyframes(&piece["p"]) <= 15, "{}", keyframes(&piece["p"]));
    }
}

#[test]
fn every_shape_and_paint_converts() {
    let nodes = r##",{"id":"r1","parent":"board","index":"a0","type":"rect","name":"Rounded",
            "width":200,"height":120,"corner_radius":24,"fill":"#0D99FF",
            "stroke":{"paint":"#111111","width":8,"position":"inside"}}
        ,{"id":"r2","parent":"board","index":"a1","type":"rect","name":"Corners",
            "width":200,"height":120,"corner_radius":[0,40,10,60],
            "fill":{"type":"linear_gradient","start":[0,0],"end":[1,1],"stops":[
                {"offset":0,"color":"#FF5A5F"},{"offset":1,"color":"#06D6A080"}]}}
        ,{"id":"e1","parent":"board","index":"a2","type":"ellipse","name":"Ring",
            "inner_radius":0.5,"sweep":270,
            "fill":{"type":"radial_gradient","center":[0.5,0.5],"radius":[0.5,0.5],"stops":[
                {"offset":0,"color":"#7B61FF"},{"offset":1,"color":"#0D99FF"}]}}
        ,{"id":"e2","parent":"board","index":"a3","type":"ellipse","name":"Dot","fill":"#118AB2",
            "blend_mode":"multiply"}
        ,{"id":"s1","parent":"board","index":"a4","type":"star","name":"Star","fill":"#FFB703"}
        ,{"id":"p1","parent":"board","index":"a5","type":"path","name":"Wave",
            "path":{"subpaths":[{"anchors":[{"point":[0,0.5],"out":[0.25,0]},
                {"point":[1,0.5],"in":[0.75,1]}],"closed":false}]},
            "stroke":{"paint":"#EF476F","width":10,"cap":"round","join":"round"}}
        ,{"id":"gone","parent":"board","index":"a6","type":"rect","name":"Hidden","hidden":true}"##;
    let (lottie, exported) = export_document(document(1000.0, nodes), Settings::default());
    assert!(exported.warnings.is_empty(), "{:?}", exported.warnings);
    let layers = &lottie["layers"];
    let kinds = |name: &str| -> String { layer(layers, name)["shapes"].to_string() };
    assert!(kinds("Rounded").contains(r#""ty":"rc""#));
    assert!(
        kinds("Rounded").contains(r#""s":{"a":0,"k":[192,112]}"#),
        "an inside stroke sits inside"
    );
    assert!(
        kinds("Corners").contains(r#""ty":"sh""#),
        "corners of their own need a path"
    );
    assert!(kinds("Corners").contains(r#""ty":"gf""#) && kinds("Corners").contains(r#""t":1"#));
    assert!(kinds("Ring").contains(r#""ty":"sh""#) && kinds("Ring").contains(r#""t":2"#));
    assert!(kinds("Dot").contains(r#""ty":"el""#));
    assert_eq!(layer(layers, "Dot")["bm"], 1, "multiply");
    assert!(kinds("Star").contains(r#""ty":"sh""#));
    assert!(kinds("Wave").contains(r#""lc":2"#) && kinds("Wave").contains(r#""lj":2"#));
    assert!(
        layers
            .as_array()
            .unwrap()
            .iter()
            .all(|layer| layer["nm"] != "Hidden"),
        "hidden layers are left out"
    );
    assert_eq!(layer(layers, "Background")["shapes"][1]["ty"], "fl");
}

#[test]
fn arrowheads_are_shapes_and_the_stroke_stops_under_them() {
    let nodes = r##",{"id":"a1","parent":"board","index":"a0","type":"path","name":"Arrow",
            "x":100,"y":100,"width":200,"height":1,
            "path":{"subpaths":[{"anchors":[{"point":[0,0]},{"point":[1,0]}]}]},
            "stroke":{"paint":"#222222","width":6,"start_style":"circle","end_style":"triangle_arrow"}}
        ,{"id":"a2","parent":"board","index":"a1","type":"path","name":"Open arrow",
            "x":100,"y":200,"width":200,"height":1,
            "path":{"subpaths":[{"anchors":[{"point":[0,0]},{"point":[1,0]}]}]},
            "stroke":{"paint":"#222222","width":6,"end_style":"line_arrow"}}
        ,{"id":"a3","parent":"board","index":"a2","type":"path","name":"Growing arrow",
            "x":100,"y":300,"width":200,"height":1,
            "path":{"subpaths":[{"anchors":[{"point":[0,0]},{"point":[1,0]}]}]},
            "stroke":{"paint":"#222222","width":6,"end_style":"triangle_arrow"}}
        ,{"id":"grow","parent":"board","index":"a0","type":"resize","target":"a3",
            "start":0,"end":500,"from":{"width":0},"to":{"width":200}}
        ,{"id":"thin","parent":"board","index":"a1","type":"stroke","target":"a3",
            "start":0,"end":500,"from":{"width":0},"to":{"width":6}}"##;
    let (lottie, exported) = export_document(document(1000.0, nodes), Settings::default());
    assert!(exported.warnings.is_empty(), "{:?}", exported.warnings);
    let layers = &lottie["layers"];
    let groups = |name: &str| -> Vec<Value> {
        layer(layers, name)["shapes"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|item| item["ty"] == "gr")
            .cloned()
            .collect()
    };
    let kinds = |group: &Value| -> Vec<String> {
        group["it"]
            .as_array()
            .unwrap()
            .iter()
            .map(|item| item["ty"].as_str().unwrap().to_owned())
            .collect()
    };
    let vertices = |group: &Value, shape: usize| -> Vec<Vec<f64>> {
        group["it"][shape]["ks"]["k"]["v"]
            .as_array()
            .unwrap()
            .iter()
            .map(|point| {
                point
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|n| n.as_f64().unwrap())
                    .collect()
            })
            .collect()
    };

    // The stroke, and one group with a disc at the start and a triangle at
    // the end, filled with the stroke's colour.
    let arrow = groups("Arrow");
    assert_eq!(arrow.len(), 2, "{arrow:?}");
    assert_eq!(kinds(&arrow[0]), ["sh", "st", "tr"]);
    // 6 wide: the head is 24 long and the stroke stops 12 short of the tip,
    // and 6 short of the start under the disc.
    assert_eq!(vertices(&arrow[0], 0), [[6.0, 0.0], [188.0, 0.0]]);
    assert_eq!(kinds(&arrow[1]), ["sh", "sh", "fl", "tr"]);
    assert_eq!(vertices(&arrow[1], 0).len(), 4, "a disc is four curves");
    let tip = vertices(&arrow[1], 1);
    assert_eq!(tip.len(), 3);
    assert_eq!(tip[0], [200.0, 0.0]);

    // A line arrow is open and stroked with round ends and corners.
    let open = groups("Open arrow");
    assert_eq!(open.len(), 2);
    assert_eq!(kinds(&open[1]), ["sh", "st", "tr"]);
    assert_eq!(open[1]["it"][1]["lc"], 2);
    assert_eq!(open[1]["it"][1]["lj"], 2);
    assert_eq!(open[1]["it"][0]["ks"]["k"]["c"], false);

    // A line that grows from nothing keeps its markers and its points in
    // every frame, so the shapes can be animated.
    let growing = groups("Growing arrow");
    assert_eq!(growing.len(), 2);
    for group in &growing {
        let path = &group["it"][0]["ks"];
        assert_eq!(path["a"], 1, "the shape changes: {path}");
        let counts: Vec<usize> = path["k"]
            .as_array()
            .unwrap()
            .iter()
            .map(|key| key["s"][0]["v"].as_array().unwrap().len())
            .collect();
        assert!(
            counts.windows(2).all(|pair| pair[0] == pair[1]),
            "{counts:?}"
        );
    }
}

/// The precomposition with id `id` among the file's assets.
fn asset<'a>(lottie: &'a Value, id: &Value) -> &'a Value {
    lottie["assets"]
        .as_array()
        .unwrap()
        .iter()
        .find(|asset| &asset["id"] == id)
        .unwrap_or_else(|| panic!("an asset {id}"))
}

#[test]
fn groups_clips_and_masks_keep_their_structure() {
    let nodes = r##",{"id":"plain","parent":"board","index":"a0","type":"group","name":"Plain",
            "x":10,"y":10,"width":200,"height":100}
        ,{"id":"p1","parent":"plain","index":"a0","type":"rect","name":"In plain","fill":"#111111"}
        ,{"id":"faded","parent":"board","index":"a1","type":"group","name":"Faded",
            "x":300,"y":10,"width":200,"height":100,"opacity":50}
        ,{"id":"f1","parent":"faded","index":"a0","type":"rect","name":"In faded","fill":"#111111"}
        ,{"id":"clip","parent":"board","index":"a2","type":"group","name":"Clip",
            "x":10,"y":200,"width":200,"height":100,"clip":true,"corner_radius":20}
        ,{"id":"c1","parent":"clip","index":"a0","type":"ellipse","name":"In clip",
            "x":-50,"y":-50,"width":300,"height":300,"fill":"#0D99FF"}
        ,{"id":"mask","parent":"board","index":"a3","type":"mask_group","name":"Mask",
            "x":300,"y":200,"width":200,"height":200}
        ,{"id":"m1","parent":"mask","index":"a0","type":"ellipse","name":"Shape","fill":"#000000"}
        ,{"id":"m2","parent":"mask","index":"a1","type":"rect","name":"Masked","fill":"#FF0000"}
        ,{"id":"shown","parent":"board","index":"a4","type":"rect","name":"Shown","x":600,"y":10}
        ,{"id":"wipe","parent":"board","index":"a0","type":"reveal_in","target":"shown",
            "start":0,"end":500,"direction":"down"}"##;
    let (lottie, exported) = export_document(document(1000.0, nodes), Settings::default());
    assert!(exported.warnings.is_empty(), "{:?}", exported.warnings);
    let layers = &lottie["layers"];

    // A group that only moves its children is a null layer they follow.
    let plain = layer(layers, "Plain");
    assert_eq!(plain["ty"], 3);
    assert_eq!(layer(layers, "In plain")["parent"], plain["ind"]);

    // A faded group draws its children together, in a composition.
    let faded = layer(layers, "Faded");
    assert_eq!(faded["ty"], 0);
    assert_eq!(faded["ks"]["o"]["k"], 50);
    let inside = &asset(&lottie, &faded["refId"])["layers"];
    assert_eq!(layer(inside, "In faded")["ty"], 4);

    // A clipping group is masked by its rounded box.
    let clip = layer(layers, "Clip");
    assert_eq!(clip["hasMask"], true);
    assert_eq!(clip["masksProperties"][0]["mode"], "a");
    assert_eq!(
        clip["masksProperties"][0]["pt"]["k"]["v"]
            .as_array()
            .unwrap()
            .len(),
        8
    );

    // A mask group is a track matte: the mask just above what it masks.
    let mask = layer(layers, "Mask");
    let pair = asset(&lottie, &mask["refId"])["layers"].as_array().unwrap();
    assert_eq!(pair.len(), 2);
    assert_eq!(
        (pair[0]["nm"].as_str(), pair[0]["td"].as_i64()),
        (Some("Shape"), Some(1))
    );
    assert_eq!(pair[1]["tt"], 1);
    let masked = &asset(&lottie, &pair[1]["refId"])["layers"];
    assert_eq!(layer(masked, "Masked")["ty"], 4);

    // A reveal is a mask that grows.
    let shown = layer(layers, "Shown");
    assert_eq!(shown["masksProperties"][0]["pt"]["a"], 1);

    // Every precomposition is large enough for what is seen of it.
    for name in ["Faded", "Clip", "Mask"] {
        let layer = layer(layers, name);
        assert!(layer["w"].as_f64().unwrap() >= 200.0 && layer["h"].as_f64().unwrap() >= 100.0);
    }
}

/// The corners of a layer's mask, as the box they span on the scene:
/// `[left, top, right, bottom]`.
fn mask_box(layer: &Value) -> [f64; 4] {
    let vertices = layer["masksProperties"][0]["pt"]["k"]["v"]
        .as_array()
        .expect("a mask with points");
    let mut spans = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
    for vertex in vertices {
        let (x, y) = (vertex[0].as_f64().unwrap(), vertex[1].as_f64().unwrap());
        spans = [
            spans[0].min(x),
            spans[1].min(y),
            spans[2].max(x),
            spans[3].max(y),
        ];
    }
    spans
}

#[test]
fn frames_inside_frames_each_clip_inside_the_one_above() {
    let nodes = r##",{"id":"outer","parent":"board","index":"a0","type":"frame","name":"Outer",
            "x":10,"y":10,"width":200,"height":200,"fill":"#EEEEEE"}
        ,{"id":"inner","parent":"outer","index":"a0","type":"frame","name":"Inner",
            "x":100,"y":100,"width":200,"height":100,"corner_radius":10}
        ,{"id":"deep","parent":"inner","index":"a0","type":"frame","name":"Deep",
            "x":10,"y":10,"width":50,"height":50,"clip":false}
        ,{"id":"dot","parent":"deep","index":"a0","type":"ellipse","name":"Dot",
            "x":-20,"y":-20,"width":300,"height":300,"fill":"#0D99FF"}"##;
    let (lottie, exported) = export_document(document(1000.0, nodes), Settings::default());
    assert!(exported.warnings.is_empty(), "{:?}", exported.warnings);

    // The outer frame is cut to its box, and holds the layers inside it.
    let outer = layer(&lottie["layers"], "Outer");
    assert_eq!(outer["hasMask"], true);
    assert_eq!(mask_box(outer), [10.0, 10.0, 210.0, 210.0]);
    let in_outer = &asset(&lottie, &outer["refId"])["layers"];

    // The frame inside it is cut to its own, smaller box.
    let inner = layer(in_outer, "Inner");
    assert_eq!(inner["hasMask"], true);
    assert_eq!(
        mask_box(inner),
        [110.0, 110.0, 310.0, 210.0],
        "where the inner frame is on the scene: the outer frame's corner plus its own"
    );
    let in_inner = &asset(&lottie, &inner["refId"])["layers"];

    // A frame told not to clip adds no mask, so its content is cut only by
    // the frames around it.
    let deep = layer(in_inner, "Deep");
    assert_ne!(deep["hasMask"], true);
    let dot = if deep["ty"] == 0 {
        layer(&asset(&lottie, &deep["refId"])["layers"], "Dot")
    } else {
        layer(in_inner, "Dot")
    };
    assert_eq!(dot["ty"], 4);
}

#[test]
fn instances_bring_their_components_content_and_animations() {
    let nodes = r##",{"id":"main","parent":"board","index":"a0","type":"component","name":"Main",
            "x":10,"y":10,"width":200,"height":100}
        ,{"id":"dot","parent":"main","index":"a0","type":"rect","name":"Dot",
            "width":50,"height":50,"fill":"#FF0000"}
        ,{"id":"copy","parent":"board","index":"a1","type":"instance","name":"Copy",
            "component":"main","x":500,"y":10,"width":200,"height":100,"time_offset":500}
        ,{"id":"wide","parent":"board","index":"a2","type":"instance","name":"Wide",
            "component":"main","x":10,"y":300,"width":400,"height":100}
        ,{"id":"go","parent":"board","index":"a0","type":"move","target":"dot",
            "start":0,"end":1000,"to":{"x":100},"easing":{"type":"linear"}}"##;
    let (lottie, exported) = export_document(document(2000.0, nodes), Settings::default());
    let said = exported.warnings.join("\n");
    assert!(
        said.contains("\"Wide\" is an instance resized out of proportion"),
        "{said}"
    );
    assert_eq!(exported.warnings.len(), 1, "{said}");

    // The component, and each instance as a group of its own copies.
    let layers = all_layers(&lottie);
    let dots: Vec<&Value> = layers
        .iter()
        .copied()
        .filter(|layer| layer["nm"] == "Dot")
        .collect();
    assert_eq!(dots.len(), 3);
    let dot_in = |group: &str| {
        let index = &any_layer(&lottie, group)["ind"];
        *dots
            .iter()
            .find(|dot| dot["parent"] == *index)
            .unwrap_or_else(|| panic!("no dot in {group}"))
    };
    let fps = lottie["fr"].as_f64().unwrap();
    let moved = |dot: &Value, ms: f64| position(dot, ms / 1000.0 * fps)[0] - position(dot, 0.0)[0];
    let (main, copy) = (dot_in("Main"), dot_in("Copy"));
    assert!((moved(main, 1000.0) - 100.0).abs() < 0.5);
    // The copy plays 500 ms later.
    assert!(moved(copy, 500.0).abs() < 0.5);
    assert!((moved(copy, 1000.0) - 50.0).abs() < 0.5);
    assert!((moved(copy, 1500.0) - 100.0).abs() < 0.5);
}

#[test]
fn an_instance_that_starts_part_way_through_its_animations_is_warned_about() {
    // "Early" starts 500 ms into the move; by the time "Late" starts, 1500
    // ms in, the move is over.
    let nodes = r##",{"id":"main","parent":"board","index":"a0","type":"component","name":"Main",
            "x":10,"y":10,"width":200,"height":100}
        ,{"id":"dot","parent":"main","index":"a0","type":"rect","name":"Dot",
            "width":50,"height":50,"fill":"#FF0000"}
        ,{"id":"early","parent":"board","index":"a1","type":"instance","name":"Early",
            "component":"main","x":500,"y":10,"width":200,"height":100,"time_offset":-500}
        ,{"id":"late","parent":"board","index":"a2","type":"instance","name":"Late",
            "component":"main","x":10,"y":300,"width":200,"height":100,"time_offset":-1500}
        ,{"id":"go","parent":"board","index":"a0","type":"move","target":"dot",
            "start":0,"end":1000,"to":{"x":100},"easing":{"type":"linear"}}"##;
    let (_, exported) = export_document(document(2000.0, nodes), Settings::default());
    let said = exported.warnings.join("\n");
    assert!(said.contains("\"Early\" is an instance"), "{said}");
    assert!(said.contains("squeezed"), "{said}");
    assert_eq!(exported.warnings.len(), 1, "{said}");
}

#[test]
fn a_copy_exports_what_it_changed_and_the_others_keep_the_look_of_the_main() {
    let nodes = r##",{"id":"main","parent":"board","index":"a0","type":"component","name":"Main",
            "x":10,"y":10,"width":200,"height":100}
        ,{"id":"dot","parent":"main","index":"a0","type":"rect","name":"Dot",
            "width":50,"height":50,"fill":"#FF0000"}
        ,{"id":"tag","parent":"main","index":"a1","type":"rect","name":"Tag",
            "x":100,"width":50,"height":50,"fill":"#0000FF"}
        ,{"id":"copy","parent":"board","index":"a1","type":"instance","name":"Copy",
            "component":"main","x":500,"y":10,"width":200,"height":100,
            "overrides":{"dot":{"fill":"#00FF00","opacity":40},"tag":{"hidden":true}}}
        ,{"id":"plain","parent":"board","index":"a2","type":"instance","name":"Plain",
            "component":"main","x":500,"y":300,"width":200,"height":100}"##;
    let (lottie, exported) = export_document(document(1000.0, nodes), Settings::default());
    assert!(exported.warnings.is_empty(), "{:?}", exported.warnings);
    let layers = all_layers(&lottie);
    let in_group = |name: &str, group: &str| -> Option<&Value> {
        let index = &any_layer(&lottie, group)["ind"];
        layers
            .iter()
            .copied()
            .find(|layer| layer["nm"] == name && layer["parent"] == *index)
    };
    let colour = |layer: &Value| -> Vec<f64> {
        let fill = layer["shapes"]
            .as_array()
            .unwrap()
            .iter()
            .find(|item| item["ty"] == "fl")
            .expect("a fill");
        fill["c"]["k"]
            .as_array()
            .unwrap()
            .iter()
            .map(|part| part.as_f64().unwrap())
            .collect()
    };
    let green = colour(in_group("Dot", "Copy").unwrap());
    assert_eq!(green[..3], [0.0, 1.0, 0.0], "the copy's own fill");
    let red = colour(in_group("Dot", "Plain").unwrap());
    assert_eq!(red[..3], [1.0, 0.0, 0.0], "the other copy follows the main");
    assert_eq!(colour(in_group("Dot", "Main").unwrap())[..3], red[..3]);
    let see_through = in_group("Dot", "Copy").unwrap()["ks"]["o"]["k"]
        .as_f64()
        .unwrap();
    assert!(
        (see_through - 40.0).abs() < 0.01,
        "the copy's own opacity: {see_through}"
    );
    assert!(
        in_group("Tag", "Copy").is_none(),
        "hidden in this copy only"
    );
    assert!(in_group("Tag", "Plain").is_some());
}

#[test]
fn video_and_sound_are_left_out_and_named() {
    let nodes = r##",{"id":"film","parent":"board","index":"a0","type":"video","name":"Film",
            "source":"film.mp4","width":320,"height":180,"start":0,"end":1000}
        ,{"id":"box","parent":"board","index":"a1","type":"rect","name":"Box",
            "width":50,"height":50,"fill":"#FF0000"}
        ,{"id":"music","parent":"board","index":"a0","type":"audio","name":"Music",
            "source":"music.mp3","start":0,"end":2000}"##;
    let (lottie, exported) = export_document(document(2000.0, nodes), Settings::default());
    let said = exported.warnings.join("\n");
    assert!(said.contains("\"Film\" is a video"), "{said}");
    assert!(said.contains("\"Music\" is sound"), "{said}");
    assert_eq!(exported.warnings.len(), 2, "{said}");
    // The rest is there.
    assert_eq!(layer(&lottie["layers"], "Box")["ty"], 4);
    assert_eq!(
        lottie["layers"].as_array().unwrap().len(),
        2,
        "the box and the background"
    );
}

/// The layer named `name` anywhere in the file: at the top or in a
/// precomposition.
fn any_layer<'a>(lottie: &'a Value, name: &str) -> &'a Value {
    let top = lottie["layers"].as_array().unwrap().iter();
    let inside = lottie["assets"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|asset| asset["layers"].as_array())
        .flatten();
    top.chain(inside)
        .find(|layer| layer["nm"] == name)
        .unwrap_or_else(|| panic!("a layer named {name}"))
}

/// Every point of every path in a list of shape items, recursively.
fn points(items: &Value, into: &mut Vec<[f64; 2]>) {
    for item in items.as_array().into_iter().flatten() {
        match item["ty"].as_str() {
            Some("gr") => points(&item["it"], into),
            Some("sh") => {
                for point in item["ks"]["k"]["v"].as_array().into_iter().flatten() {
                    into.push([point[0].as_f64().unwrap(), point[1].as_f64().unwrap()]);
                }
            }
            _ => {}
        }
    }
}

#[test]
fn text_becomes_outlines_moved_piece_by_piece() {
    let (lottie, exported) = export(Settings::default());
    assert!(exported.warnings.is_empty(), "{:?}", exported.warnings);
    // "Launch day" comes in letter by letter: a group for each of its nine
    // letters, each with its own keyframes.
    let title = any_layer(&lottie, "Title");
    let groups = title["shapes"].as_array().unwrap();
    assert_eq!(groups.len(), 9);
    for group in groups {
        let items = group["it"].as_array().unwrap();
        assert!(items.iter().any(|item| item["ty"] == "sh"));
        assert!(items.iter().any(|item| item["ty"] == "fl"));
        let transform = items.last().unwrap();
        assert_eq!(transform["ty"], "tr");
        assert_eq!(transform["o"]["a"], 1, "each letter fades in");
        assert_eq!(transform["p"]["a"], 1, "each letter slides up");
    }
    // The outlines sit where the renderer puts the text: inside the box the
    // text is measured into, 64 pixels tall.
    let mut all = Vec::new();
    points(&title["shapes"], &mut all);
    let anchor = &title["ks"]["a"]["k"];
    let (width, height) = (
        2.0 * anchor[0].as_f64().unwrap(),
        2.0 * anchor[1].as_f64().unwrap(),
    );
    assert!(all.len() > 50);
    for [x, y] in all {
        assert!((-2.0..width + 2.0).contains(&x), "{x} in {width}");
        assert!((-2.0..height + 2.0).contains(&y), "{y} in {height}");
    }

    // The counter shows each value in turn, from letters drawn once.
    let raised = any_layer(&lottie, "Raised");
    assert_eq!(raised["ty"], 0);
    let shown = lottie["assets"]
        .as_array()
        .unwrap()
        .iter()
        .find(|asset| asset["id"] == raised["refId"])
        .unwrap()["layers"]
        .as_array()
        .unwrap();
    let letters = lottie["assets"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|asset| asset["id"].as_str().unwrap().starts_with("letter"))
        .count();
    assert!(
        shown.len() > 5 * letters,
        "{} placed, {letters} drawn",
        shown.len()
    );
    assert!(
        shown
            .iter()
            .all(|letter| letter["ip"].as_f64() < letter["op"].as_f64())
    );
    // The file stays small.
    assert!(exported.bytes < 200_000, "{} bytes", exported.bytes);
}

/// A small PNG as a `data:` URI.
fn png_uri(width: u32, height: u32) -> String {
    let picture = image::RgbaImage::from_pixel(width, height, image::Rgba([13, 153, 255, 255]));
    let mut bytes = std::io::Cursor::new(Vec::new());
    picture
        .write_to(&mut bytes, image::ImageFormat::Png)
        .unwrap();
    io::data_uri("image/png", &bytes.into_inner())
}

fn image_document() -> Arc<Document> {
    let nodes = format!(
        r##",{{"id":"pic","parent":"board","index":"a0","type":"image","name":"Photo",
            "x":10,"y":10,"width":200,"height":100,"fit":"cover","corner_radius":12,
            "source":"{}"}}
        ,{{"id":"gone","parent":"board","index":"a1","type":"image","name":"Missing",
            "source":"nowhere/missing.png"}}"##,
        png_uri(40, 30)
    );
    document(1000.0, &nodes)
}

#[test]
fn images_are_embedded_and_fitted_to_their_box() {
    let (lottie, exported) = export_document(image_document(), Settings::default());
    let photo = layer(&lottie["layers"], "Photo");
    assert_eq!(photo["ty"], 2);
    let asset = asset(&lottie, &photo["refId"]);
    assert_eq!(
        (asset["w"].clone(), asset["h"].clone()),
        (40.into(), 30.into())
    );
    assert_eq!(asset["e"], 1);
    assert!(
        asset["p"]
            .as_str()
            .unwrap()
            .starts_with("data:image/png;base64,")
    );
    // Covering a 200 by 100 box, a 40 by 30 picture is scaled 5 times
    // and cut to the box's rounded corners.
    assert_eq!(photo["ks"]["s"]["k"], serde_json::json!([500, 500]));
    assert_eq!(photo["hasMask"], true);
    // A picture that cannot be found is left out, and said so.
    assert!(
        lottie["layers"]
            .as_array()
            .unwrap()
            .iter()
            .all(|layer| layer["nm"] != "Missing")
    );
    assert_eq!(exported.warnings.len(), 1, "{:?}", exported.warnings);
    assert!(exported.warnings[0].starts_with("\"Missing\" is left out"));
}

#[test]
fn images_can_go_beside_the_file() {
    let dir = tempfile::tempdir().unwrap();
    let destination = dir.path().join("launch.json");
    let document = image_document();
    let artboard = document.artboards()[0].clone();
    let settings = Settings::default().with_lottie_images(LottieImages::Files);
    let job = ExportJob::new(document, artboard, Format::Lottie, &destination)
        .with_settings(settings)
        .with_renderer(Renderer::new(
            FontLibrary::bundled(),
            AssetLoader::default(),
        ));
    let (result, _) = common::run(&job);
    result.unwrap();
    let lottie: Value = serde_json::from_str(&fs::read_to_string(&destination).unwrap()).unwrap();
    let asset = &lottie["assets"][0];
    assert_eq!(
        (asset["u"].as_str(), asset["e"].as_i64()),
        (Some("launch_images/"), Some(0))
    );
    let file = dir
        .path()
        .join("launch_images")
        .join(asset["p"].as_str().unwrap());
    assert!(fs::read(&file).unwrap().starts_with(b"\x89PNG"));
    assert_eq!(
        common::names_in(&dir.path().join("launch_images")),
        ["image_0.png"]
    );
    assert_eq!(
        common::names_in(dir.path()),
        ["launch.json", "launch_images"]
    );
}

#[test]
fn shadows_and_blurs_become_effects() {
    let nodes = r##",{"id":"card","parent":"board","index":"a0","type":"rect","name":"Card",
            "width":200,"height":100,"fill":"#FFFFFF","blur":6,
            "shadow":{"color":"#00000040","x":0,"y":16,"blur":40}}
        ,{"id":"clip","parent":"board","index":"a1","type":"group","name":"Clip",
            "x":300,"width":200,"height":100,"clip":true,"corner_radius":20,
            "shadow":{"color":"#00000040","y":8,"blur":20}}
        ,{"id":"inside","parent":"clip","index":"a0","type":"ellipse","name":"Inside",
            "width":300,"height":300,"fill":"#0D99FF"}"##;
    let (lottie, exported) = export_document(document(1000.0, nodes), Settings::default());
    assert!(exported.warnings.is_empty(), "{:?}", exported.warnings);
    let card = layer(&lottie["layers"], "Card");
    let effects = card["ef"].as_array().unwrap();
    assert_eq!(
        (effects[0]["ty"].as_i64(), effects[1]["ty"].as_i64()),
        (Some(25), Some(29))
    );
    let values = |effect: &Value| -> Vec<Value> {
        effect["ef"]
            .as_array()
            .unwrap()
            .iter()
            .map(|value| value["v"]["k"].clone())
            .collect()
    };
    // Opacity out of 255, pointing down, 16 away, softness twice the blur.
    assert_eq!(
        values(&effects[0])[1..],
        [
            Value::from(64),
            Value::from(180),
            Value::from(16),
            Value::from(80)
        ]
    );
    assert_eq!(values(&effects[1])[0], 10, "blurriness is 5/3 of the blur");
    // A clipping group keeps its shadow off its mask: the clip goes on the
    // composition of its children inside.
    let clip = layer(&lottie["layers"], "Clip");
    assert!(clip["ef"].is_array() && clip["hasMask"].is_null());
    let inside = &asset(&lottie, &clip["refId"])["layers"];
    assert!(
        inside
            .as_array()
            .unwrap()
            .iter()
            .any(|layer| layer["hasMask"] == true)
    );
}

#[test]
fn glows_and_directional_blurs_become_effects_and_grain_is_named() {
    let nodes = r##",{"id":"card","parent":"board","index":"a0","type":"rect","name":"Card",
            "width":200,"height":100,"fill":"#FFFFFF","blur":6,
            "glow":{"color":"#FF000080","radius":12,"spread":4},
            "shadow":{"color":"#00000040","y":16,"blur":40},
            "directional_blur":{"amount":30,"angle":30},
            "noise":{"amount":0.3}}
        ,{"id":"bar","parent":"board","index":"a1","type":"rect","name":"Bar",
            "x":300,"width":100,"height":100,"fill":"#0D99FF",
            "directional_blur":{"amount":12,"angle":90}}
        ,{"id":"halo","parent":"board","index":"a2","type":"ellipse","name":"Halo",
            "x":600,"width":100,"height":100,"fill":"#0D99FF"}
        ,{"id":"in","parent":"board","index":"a0","type":"glow","target":"halo",
            "start":0,"end":500,"to":{"color":"#FFFFFF","radius":20}}"##;
    let (lottie, exported) = export_document(document(1000.0, nodes), Settings::default());
    let values = |effect: &Value| -> Vec<Value> {
        effect["ef"]
            .as_array()
            .unwrap()
            .iter()
            .map(|value| value["v"]["k"].clone())
            .collect()
    };
    let kinds = |layer: &Value| -> Vec<(i64, String)> {
        layer["ef"]
            .as_array()
            .unwrap()
            .iter()
            .map(|effect| {
                let name = effect["nm"].as_str().unwrap().to_owned();
                (effect["ty"].as_i64().unwrap(), name)
            })
            .collect()
    };
    let card = layer(&lottie["layers"], "Card");
    assert_eq!(
        kinds(card),
        [
            (25, "Glow".to_owned()),
            (25, "Drop Shadow".to_owned()),
            (29, "Gaussian Blur".to_owned()),
            (29, "Directional Blur".to_owned())
        ]
    );
    let effects = card["ef"].as_array().unwrap();
    // The glow: half-transparent red, no distance, softness twice its radius.
    let glow = values(&effects[0]);
    assert_eq!(glow[0], serde_json::json!([1, 0, 0, 1]));
    assert_eq!(
        glow[1..],
        [
            Value::from(128),
            Value::from(180),
            Value::from(0),
            Value::from(24)
        ]
    );
    // The directional blur at 30 degrees is mostly across: dimension 2.
    let smear = values(&effects[3]);
    assert_eq!(
        (smear[0].clone(), smear[1].clone()),
        (Value::from(50), Value::from(2))
    );
    assert_eq!(values(&effects[2])[1], 1, "the plain blur goes both ways");
    let bar = layer(&lottie["layers"], "Bar");
    assert_eq!(
        values(&bar["ef"][0])[1],
        3,
        "a blur at 90 degrees goes down"
    );
    // A glow that only an animation brings is there, fading in.
    let halo = layer(&lottie["layers"], "Halo");
    assert_eq!(kinds(halo), [(25, "Glow".to_owned())]);
    assert!(
        halo["ef"][0]["ef"][1]["v"]["a"] == 1,
        "the opacity is animated"
    );

    let said = exported.warnings.join("\n");
    for expected in [
        "\"Card\" has film grain (noise), which Lottie cannot show; it is left out.",
        "\"Card\" has a glow with a spread",
        "\"Card\" has a glow and a shadow",
        "\"Card\" has a directional blur at 30 degrees, but Lottie blurs only across or down; \
         it is drawn across.",
    ] {
        assert!(said.contains(expected), "{expected}\n{said}");
    }
    assert_eq!(exported.warnings.len(), 4, "{said}");
}

#[test]
fn grain_is_named_on_every_kind_of_layer() {
    // Neither the picture nor the group has an effect Lottie draws, so
    // neither goes through the layer effects: the grain is named anyway.
    let nodes = format!(
        r##",{{"id":"pic","parent":"board","index":"a0","type":"image","name":"Photo",
            "width":200,"height":100,"source":"{}","noise":{{"amount":0.5}}}}
        ,{{"id":"set","parent":"board","index":"a1","type":"group","name":"Set",
            "x":300,"width":200,"height":100,"noise":{{"amount":0.5}}}}
        ,{{"id":"dot","parent":"set","index":"a0","type":"ellipse","name":"Dot",
            "width":50,"height":50,"fill":"#0D99FF"}}
        ,{{"id":"box","parent":"board","index":"a2","type":"rect","name":"Box",
            "x":600,"width":100,"height":100,"fill":"#0D99FF","noise":{{"amount":0.5}}}}"##,
        png_uri(40, 30)
    );
    let (_, exported) = export_document(document(1000.0, &nodes), Settings::default());
    let said = exported.warnings.join("\n");
    for name in ["Photo", "Set", "Box"] {
        let expected =
            format!("\"{name}\" has film grain (noise), which Lottie cannot show; it is left out.");
        let times = exported
            .warnings
            .iter()
            .filter(|warning| **warning == expected)
            .count();
        assert_eq!(times, 1, "{expected}\n{said}");
    }
    assert_eq!(exported.warnings.len(), 3, "{said}");
}

#[test]
fn a_glow_with_a_reveal_is_warned_about_like_a_shadow() {
    let nodes = r##",{"id":"halo","parent":"board","index":"a0","type":"ellipse","name":"Halo",
            "width":100,"height":100,"fill":"#0D99FF","glow":{"radius":20}}
        ,{"id":"wipe","parent":"board","index":"a0","type":"reveal_in","target":"halo",
            "start":0,"end":500,"direction":"down"}"##;
    let (_, exported) = export_document(document(1000.0, nodes), Settings::default());
    assert_eq!(
        exported.warnings,
        [
            "\"Halo\" has a glow and a reveal; Lottie players differ in whether the reveal also \
          cuts the glow, as Moshionly does, so some show the glow past the edge that wipes."
        ]
    );
}

#[test]
fn what_cannot_be_exported_exactly_is_said_layer_by_layer() {
    let nodes = r##",{"id":"star","parent":"board","index":"a0","type":"star","name":"Badge",
            "width":200,"height":100,"stroke":{"paint":"#000000","width":4,"position":"inside"},
            "fill":{"type":"radial_gradient","center":[0.5,0.5],"radius":[0.5,0.5],
                "stops":[{"offset":0,"color":"#FFFFFF"},{"offset":1,"color":"#000000"}]}}
        ,{"id":"words","parent":"board","index":"a1","type":"text","name":"Words",
            "content":"Soft words","font_size":40}
        ,{"id":"in","parent":"board","index":"a0","type":"text_in","target":"words",
            "start":0,"end":800,"effect":"blur","split":"words"}"##;
    let (lottie, exported) = export_document(document(1000.0, nodes), Settings::default());
    let said = exported.warnings.join("\n");
    assert!(
        said.contains("\"Badge\" has a stretched radial gradient"),
        "{said}"
    );
    assert!(
        said.contains("\"Badge\" has a stroke inside or outside its edge"),
        "{said}"
    );
    assert!(said.contains("\"Words\" has letters that blur"), "{said}");
    assert_eq!(exported.warnings.len(), 3, "{said}");
    // Everything is still exported.
    assert_eq!(
        layer(&lottie["layers"], "Words")["shapes"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    assert_eq!(layer(&lottie["layers"], "Badge")["ty"], 4);
}

#[test]
fn size_and_background_settings_are_kept() {
    use moshionly_export::Background;
    // Twice the size: the composition doubles, and one layer that draws
    // nothing scales everything.
    let (lottie, exported) = export(Settings::default().with_scale(2.0));
    assert_eq!((exported.width, exported.height), (2160, 2160));
    assert_eq!(
        (lottie["w"].as_u64(), lottie["h"].as_u64()),
        (Some(2160), Some(2160))
    );
    let size = layer(&lottie["layers"], "Size");
    assert_eq!(size["ty"], 3);
    assert_eq!(size["ks"]["s"]["k"], serde_json::json!([200, 200]));
    for layer in lottie["layers"].as_array().unwrap() {
        if layer["nm"] != "Size" {
            assert_eq!(layer["parent"], size["ind"], "{}", layer["nm"]);
        }
    }
    // The artboard's fill is the bottom layer, unless the export is clear.
    let (lottie, _) = export(Settings::default());
    let last = lottie["layers"].as_array().unwrap().last().unwrap().clone();
    assert_eq!(last["nm"], "Background");
    let (lottie, _) = export(Settings::default().with_background(Background::Transparent));
    assert!(
        lottie["layers"]
            .as_array()
            .unwrap()
            .iter()
            .all(|layer| layer["nm"] != "Background")
    );
}

/// Every layer in the file: at the top and in every precomposition.
fn all_layers(lottie: &Value) -> Vec<&Value> {
    let top = lottie["layers"].as_array().unwrap().iter();
    let inside = lottie["assets"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|asset| asset["layers"].as_array())
        .flatten();
    top.chain(inside).collect()
}

/// The position of `key` among the keys of `object`, which keep the order
/// they were written in.
fn key_position(object: &Value, key: &str) -> Option<usize> {
    object.as_object()?.keys().position(|k| k == key)
}

#[test]
fn every_layer_is_flat_before_its_transform() {
    // rlottie reads a layer without "ddd" as 3D and then ignores its "r",
    // and it reads keys in order, so "ddd" must come before "ks". The demo
    // at twice the size has every kind of layer the exporter makes: the
    // size null, the background, text, a counter's letters and groups.
    let (lottie, _) = export(Settings::default().with_scale(2.0));
    let layers = all_layers(&lottie);
    assert!(layers.len() > 20, "{} layers", layers.len());
    for layer in layers {
        assert_eq!(layer["ddd"], 0, "{}", layer["nm"]);
        assert!(
            key_position(layer, "ddd") < key_position(layer, "ks"),
            "{}",
            layer["nm"]
        );
    }
}

/// Every shape item in a list, and in the groups inside it.
fn shape_items<'a>(items: &'a Value, into: &mut Vec<&'a Value>) {
    for item in items.as_array().into_iter().flatten() {
        into.push(item);
        shape_items(&item["it"], into);
    }
}

#[test]
fn every_shape_item_starts_with_its_kind() {
    // rlottie skips the keys of a shape item that come before "ty", so a
    // group transform written with "ty" last lost its animation there. The
    // demo has text that comes in letter by letter, in moving groups.
    let (lottie, _) = export(Settings::default());
    let mut items = Vec::new();
    for layer in all_layers(&lottie) {
        shape_items(&layer["shapes"], &mut items);
    }
    assert!(
        items
            .iter()
            .any(|item| item["ty"] == "tr" && item["p"]["a"] == 1)
    );
    for item in items {
        assert_eq!(key_position(item, "ty"), Some(0), "{item}");
    }
}

/// Every property in a part of the file: each object with a value `k`,
/// except a gradient's colours, whose `k` is a property itself.
fn properties<'a>(value: &'a Value, into: &mut Vec<&'a Value>) {
    match value {
        Value::Object(map) => {
            if map.contains_key("k") && !map.contains_key("p") {
                into.push(value);
            }
            for child in map.values() {
                properties(child, into);
            }
        }
        Value::Array(items) => {
            for item in items {
                properties(item, into);
            }
        }
        _ => {}
    }
}

#[test]
fn every_property_says_whether_it_is_animated() {
    // The Lottie specification's schema requires "a" on every property:
    // 0 for a fixed value, 1 for keyframes. The demo has every kind of
    // layer and paint; the shadow test adds effects and a clip.
    let mut found = Vec::new();
    let (demo, demo_export) = export(Settings::default());
    properties(&demo, &mut found);
    let nodes = r##",{"id":"card","parent":"board","index":"a0","type":"rect","name":"Card",
            "width":200,"height":100,"fill":"#FFFFFF","blur":6,
            "shadow":{"color":"#00000040","x":0,"y":16,"blur":40}}
        ,{"id":"clip","parent":"board","index":"a1","type":"group","name":"Clip",
            "x":300,"width":200,"height":100,"clip":true,"corner_radius":[20,0,0,0]}
        ,{"id":"inside","parent":"clip","index":"a0","type":"ellipse","name":"Inside",
            "width":300,"height":300,
            "fill":{"type":"linear_gradient","start":[0,0],"end":[1,1],"stops":[
                {"offset":0,"color":"#FF5A5F"},{"offset":1,"color":"#06D6A080"}]}}"##;
    let settings = Settings::default().with_background(moshionly_export::Background::Over(
        moshionly_core::Color::rgb(10, 20, 30),
    ));
    let (effects, _) = export_document(document(1000.0, nodes), settings);
    properties(&effects, &mut found);
    assert!(found.len() > 100, "{} properties", found.len());
    for property in found {
        let a = property["a"].as_i64();
        assert!(a == Some(0) || a == Some(1), "{property}");
        assert_eq!(
            a == Some(1),
            property["k"][0]["t"].is_number(),
            "{property}"
        );
    }
    // Saying so costs little.
    assert!(demo_export.bytes < 200_000, "{} bytes", demo_export.bytes);
}

/// The alpha of a colour from 0 to 255, from a property of `layer` at
/// `ms`: its fill, its stroke or its shadow.
fn alpha(document: &Document, layer: &str, property: Property, ms: f64) -> f64 {
    let color = match value_at(document, &NodeId::from(layer), property, ms) {
        Some(PropertyValue::Paint(Some(paint))) => paint.as_solid(),
        Some(PropertyValue::Stroke(Some(stroke))) => stroke.paint.as_solid(),
        Some(PropertyValue::Shadow(Some(shadow))) => Some(shadow.color),
        _ => None,
    };
    color.map_or(0.0, |color| f64::from(color.a))
}

#[test]
fn colours_that_fade_take_few_keyframes() {
    // Colours are 8-bit, so a fade is a staircase of 255 steps. Following
    // each step took hundreds of keyframes for a two-keyframe change. The
    // stroke's end cuts the shadow's fade, which then starts on a step.
    let nodes = r##",{"id":"card","parent":"board","index":"a0","type":"rect","name":"Card",
            "width":200,"height":100,"fill":"#0D99FF",
            "stroke":{"paint":"#111111","width":4},
            "shadow":{"color":"#000000C0","y":16,"blur":20}}
        ,{"id":"f","parent":"board","index":"a0","type":"fill","target":"card",
            "start":0,"end":1000,"easing":{"type":"linear"},"to":"#0D99FF00"}
        ,{"id":"s","parent":"board","index":"a1","type":"stroke","target":"card",
            "start":200,"end":1400,"to":{"paint":"#11111100"}}
        ,{"id":"d","parent":"board","index":"a2","type":"shadow","target":"card",
            "start":0,"end":2000,"to":{"color":"#00000000"}}
        ,{"id":"words","parent":"board","index":"a1","type":"text","name":"Words",
            "y":300,"content":"Fading","font_size":40,"fill":"#222222"}
        ,{"id":"t","parent":"board","index":"a3","type":"fill","target":"words",
            "start":500,"end":1500,"to":"#22222200"}"##;
    let document = document(2000.0, nodes);
    let settings = Settings::default().with_frame_rate(FrameRate::FPS_60);
    let (lottie, _) = export_document(document.clone(), settings);
    let layers = &lottie["layers"];
    let card = layer(layers, "Card");
    let item = |layer: &Value, ty: &str| -> Value {
        layer["shapes"]
            .as_array()
            .unwrap()
            .iter()
            .find(|item| item["ty"] == ty)
            .unwrap_or_else(|| panic!("a {ty} item"))
            .clone()
    };
    // Each alpha in Lottie's units, and Moshionly's own from 0 to 255.
    let tracks = [
        ("card", Property::Fill, item(card, "fl")["o"].clone(), 2.55),
        (
            "card",
            Property::Stroke,
            item(card, "st")["o"].clone(),
            2.55,
        ),
        (
            "card",
            Property::Shadow,
            card["ef"][0]["ef"][1]["v"].clone(),
            1.0,
        ),
        (
            "words",
            Property::Fill,
            item(layer(layers, "Words"), "fl")["o"].clone(),
            2.55,
        ),
    ];
    for (id, property, track, to_255) in tracks {
        let count = track["k"].as_array().map_or(0, Vec::len);
        assert!(
            (2..10).contains(&count),
            "{id} {property:?}: {count} keyframes: {track}"
        );
        // Within one and a half of the 255 steps, the tolerance, at every
        // frame and between frames.
        for step in 0..=480 {
            let frame = f64::from(step) / 4.0;
            let ms = frame * 1000.0 / 60.0;
            let got = evaluate(&track, frame)[0] * to_255;
            let want = alpha(&document, id, property, ms);
            assert!(
                (got - want).abs() <= 1.5,
                "{id} {property:?} at frame {frame}: {got} instead of {want}"
            );
        }
    }
}

#[test]
fn colour_emoji_left_out_of_text_are_said() {
    let nodes = r##",{"id":"smile","parent":"board","index":"a0","type":"text","name":"Smile",
            "x":40,"y":40,"content":"Hi 😀","font_size":80,"fill":"#000000"}"##;
    let document = document(1000.0, nodes);
    let said = |fonts: FontLibrary| -> String {
        let (_, exported) = export_with_fonts(document.clone(), Settings::default(), fonts);
        exported.warnings.join("\n")
    };
    // The bundled fonts have no emoji and draw a box, which has an outline
    // and is exported as drawn.
    assert!(!said(FontLibrary::bundled()).contains("pictures"));

    // A colour emoji font draws a picture, which Lottie text leaves out.
    let renderer = Renderer::new(FontLibrary::with_system_fonts(), AssetLoader::default());
    let artboard = document.artboards()[0].clone();
    let scene = moshionly_core::evaluate(&document, &artboard, 0.0, renderer.fonts()).unwrap();
    let frame = renderer
        .render(&scene, &moshionly_render::RenderOptions::default())
        .unwrap();
    let colourful = frame.to_unpremultiplied().chunks(4).any(|pixel| {
        let (low, high) = (pixel[..3].iter().min(), pixel[..3].iter().max());
        high.unwrap() - low.unwrap() > 80
    });
    if !colourful {
        eprintln!("skipped: this machine has no colour emoji font");
        return;
    }
    let said = said(FontLibrary::with_system_fonts());
    assert!(
        said.contains("\"Smile\" has characters drawn as pictures, such as colour emoji"),
        "{said}"
    );
}

#[test]
fn counting_letters_have_room_for_their_stroke() {
    // Each letter of a counter is a composition, which players cut at its
    // edges. A wide stroke reaches half its width past the outline, and a
    // mitred corner up to four times that.
    let nodes = r##",{"id":"score","parent":"board","index":"a0","type":"text","name":"Score",
            "x":40,"y":40,"content":"0","font_size":140,"fill":"#FFB703",
            "stroke":{"paint":"#111111","width":16,"join":"miter"}}
        ,{"id":"count","parent":"board","index":"a1","type":"counter","target":"score",
            "start":0,"end":1000,"from":0,"to":25}"##;
    let (lottie, exported) = export_document(document(1000.0, nodes), Settings::default());
    assert!(exported.warnings.is_empty(), "{:?}", exported.warnings);
    let score = layer(&lottie["layers"], "Score");
    let placed = asset(&lottie, &score["refId"])["layers"]
        .as_array()
        .unwrap();
    assert!(placed.len() > 10, "{} letters placed", placed.len());
    let room = 16.0 / 2.0 * 4.0;
    for letter in placed {
        let (width, height) = (letter["w"].as_f64().unwrap(), letter["h"].as_f64().unwrap());
        let drawn = asset(&lottie, &letter["refId"]);
        let mut all = Vec::new();
        points(&drawn["layers"][0]["shapes"], &mut all);
        assert!(!all.is_empty());
        for [x, y] in all {
            assert!(
                (room..=width - room).contains(&x) && (room..=height - room).contains(&y),
                "({x}, {y}) in {width} by {height}"
            );
        }
    }
}

#[test]
fn blurred_groups_keep_what_their_blur_draws_from() {
    // A full-bleed blurred background: a rect wider than the artboard in a
    // blurred group. Players that cut a precomposition at its edges before
    // blurring it need the rect past the artboard's edge, as far as the
    // blur reaches: three standard deviations, 1.5 times the blur.
    let nodes = r##",{"id":"back","parent":"board","index":"a0","type":"group","name":"Back",
            "width":1000,"height":600,"blur":30,"opacity":90}
        ,{"id":"wide","parent":"back","index":"a0","type":"rect","name":"Wide",
            "x":-200,"y":-100,"width":1400,"height":800,"fill":"#0D99FF"}"##;
    let (lottie, _) = export_document(document(1000.0, nodes), Settings::default());
    let back = layer(&lottie["layers"], "Back");
    assert_eq!(back["ty"], 0);
    let reach = 1.5 * 30.0;
    let (width, height) = (back["w"].as_f64().unwrap(), back["h"].as_f64().unwrap());
    assert!(width >= 1000.0 + 2.0 * reach, "{width}");
    assert!(height >= 600.0 + 2.0 * reach, "{height}");
    // The group's own space still lands where it was.
    let anchor = &back["ks"]["a"]["k"];
    let position = position(back, 0.0);
    assert_eq!(anchor[0].as_f64().unwrap() - position[0], reach);
    assert_eq!(anchor[1].as_f64().unwrap() - position[1], reach);
}

/// A paragraph of `letters` characters that comes in letter by letter
/// over eight seconds, on an artboard ten seconds long, at 60 frames a
/// second; and its text.
fn long_text(letters: usize) -> (Arc<Document>, String) {
    paragraph(letters, 28.0, 10_000.0, 20.0)
}

/// A paragraph of `letters` characters in `font_size` pixel type that
/// comes in letter by letter, `stagger` milliseconds apart, until two
/// seconds before the end of an artboard `duration` milliseconds long;
/// and its text.
fn paragraph(
    letters: usize,
    font_size: f64,
    duration: f64,
    stagger: f64,
) -> (Arc<Document>, String) {
    let words = "Every letter of this paragraph rises into place on its own ";
    let text: String = words.chars().cycle().take(letters).collect();
    let end = duration - 2000.0;
    let nodes = format!(
        r##",{{"id":"para","parent":"board","index":"a0","type":"text","name":"Paragraph",
            "x":50,"y":50,"width":900,"height":400,"auto_size":"height","content":"{text}",
            "font_size":{font_size},"fill":"#111111"}}
        ,{{"id":"in","parent":"board","index":"a1","type":"text_in","target":"para",
            "start":0,"end":{end},"effect":"slide_up","split":"letters","stagger":{stagger}}}"##
    );
    (document(duration, &nodes), text)
}

/// Checks that every `every`th letter of the paragraph `text` in `lottie`
/// lands where Moshionly puts it, every `step` frames up to frame `last`
/// at 60 frames a second.
fn assert_letters_land(
    document: &Document,
    lottie: &Value,
    text: &str,
    every: usize,
    (step, last): (f64, f64),
) {
    // A group per letter, which lands where Moshionly puts the letter.
    let groups = layer(&lottie["layers"], "Paragraph")["shapes"]
        .as_array()
        .unwrap()
        .clone();
    let letters: Vec<usize> = text
        .char_indices()
        .filter(|(_, c)| !c.is_whitespace())
        .map(|(at, _)| at)
        .collect();
    assert_eq!(groups.len(), letters.len());
    let fonts = FontLibrary::bundled();
    let artboard = document.artboards()[0].clone();
    for n in 0..=(last / step).round() as u32 {
        let frame = f64::from(n) * step;
        let scene =
            moshionly_core::evaluate(document, &artboard, frame * 1000.0 / 60.0, &fonts).unwrap();
        let Some(moshionly_core::scene::Content::Text(content)) =
            scene.find(&NodeId::from("para")).map(|node| &node.content)
        else {
            panic!("the text is drawn");
        };
        for (group, at) in groups.iter().zip(&letters).step_by(every) {
            let unit = content
                .units
                .iter()
                .find(|unit| unit.start <= *at && *at < unit.end);
            let (opacity, [e, f]) = unit.map_or((0.0, [0.0, 0.0]), |unit| {
                let [_, _, _, _, e, f] = unit.transform.0;
                (unit.opacity * 100.0, [e, f])
            });
            let piece = group["it"].as_array().unwrap().last().unwrap();
            let got = evaluate(&piece["o"], frame)[0];
            assert!(
                (got - opacity).abs() <= 0.08,
                "letter at {at}, frame {frame}: opacity {got} instead of {opacity}"
            );
            if opacity > 0.0 {
                let got = evaluate(&piece["p"], frame);
                assert!(
                    (got[0] - e).abs() <= 0.1 && (got[1] - f).abs() <= 0.1,
                    "letter at {at}, frame {frame}: {got:?} instead of {e}, {f}"
                );
            }
        }
    }
}

#[test]
fn long_text_that_comes_in_letter_by_letter_exports_quickly() {
    // Each letter's keyframes are fitted from many moments; every moment
    // is now evaluated once for all letters. This took minutes.
    let (document, text) = long_text(288);
    let settings = Settings::default().with_frame_rate(FrameRate::FPS_60);
    let started = Instant::now();
    let (lottie, exported) = export_document(document.clone(), settings);
    let took = started.elapsed();
    assert!(took < Duration::from_secs(20), "took {took:?}");
    assert!(exported.warnings.is_empty(), "{:?}", exported.warnings);
    assert_letters_land(&document, &lottie, &text, 1, (0.5, 600.0));
}

#[test]
fn letters_that_each_move_for_long_export_quickly() {
    // Each letter moves for most of twenty seconds, so its keyframes are
    // fitted from about nine thousand moments, and the letters after it
    // look at much the same ones. Those are kept for them, within limits;
    // when there were more than the limit, every letter evaluated them
    // all again, and this took minutes.
    let (document, text) = paragraph(300, 16.0, 20_000.0, 5.0);
    let settings = Settings::default().with_frame_rate(FrameRate::FPS_60);
    let started = Instant::now();
    let (lottie, exported) = export_document(document.clone(), settings);
    let took = started.elapsed();
    assert!(took < Duration::from_secs(30), "took {took:?}");
    assert!(exported.warnings.is_empty(), "{:?}", exported.warnings);
    assert_letters_land(&document, &lottie, &text, 7, (2.5, 1200.0));
}

#[test]
fn cancelling_stops_in_the_middle_of_a_long_text() {
    let (document, _) = long_text(288);
    let dir = tempfile::tempdir().unwrap();
    let destination = dir.path().join("animation.json");
    let artboard = document.artboards()[0].clone();
    let job = ExportJob::new(document, artboard, Format::Lottie, &destination)
        .with_settings(Settings::default().with_frame_rate(FrameRate::FPS_60))
        .with_renderer(Renderer::new(
            FontLibrary::bundled(),
            AssetLoader::default(),
        ));
    let token = CancelToken::new();
    let mut cancelled: Option<(Instant, u64)> = None;
    let mut after = 0;
    let result = job.run(
        |progress| {
            if progress.phase != Phase::Rendering {
                return;
            }
            match cancelled {
                Some(_) => after += 1,
                // The only layer is a third converted: its letters' keyframes
                // are being fitted.
                None if progress.frames_done * 3 >= progress.frames_total => {
                    token.cancel();
                    cancelled = Some((Instant::now(), progress.frames_done));
                }
                None => {}
            }
        },
        &token,
    );
    let (at, done) = cancelled.expect("progress is reported within the layer");
    let took = at.elapsed();
    assert!(matches!(result, Err(ExportError::Cancelled)), "{result:?}");
    assert!(done < 600, "cancelled before the layer was done, at {done}");
    assert!(after <= 1, "{after} reports after cancelling");
    assert!(took < Duration::from_secs(2), "took {took:?} to stop");
    assert!(!destination.exists());
}

#[test]
fn a_long_count_shows_progress_and_can_be_cancelled() {
    // A counter shows a new text for every value; a long count has
    // thousands, converted one after another within one layer.
    let nodes = r##",{"id":"total","parent":"board","index":"a0","type":"text","name":"Total",
            "content":"0","font_size":40,"fill":"#111111"}
        ,{"id":"count","parent":"board","index":"a1","type":"counter","target":"total",
            "start":0,"end":60000,"easing":{"type":"linear"},"from":0,"to":100000}"##;
    let document = document(60_000.0, nodes);
    let dir = tempfile::tempdir().unwrap();
    let destination = dir.path().join("animation.json");
    let artboard = document.artboards()[0].clone();
    let job = ExportJob::new(document, artboard, Format::Lottie, &destination).with_renderer(
        Renderer::new(FontLibrary::bundled(), AssetLoader::default()),
    );
    let token = CancelToken::new();
    let mut seen = Vec::new();
    let result = job.run(
        |progress| {
            if progress.phase == Phase::Rendering && progress.frames_done > 0 {
                seen.push(progress.frames_done);
                token.cancel();
            }
        },
        &token,
    );
    assert!(matches!(result, Err(ExportError::Cancelled)), "{result:?}");
    // The one layer reported progress before it was done, and stopped.
    assert_eq!(seen.len(), 1, "{seen:?}");
    assert!(seen[0] < 1800, "{seen:?}");
}
