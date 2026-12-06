//! Drives the canvas viewport the way a user would, without a window.

use egui::{Event, Key, MouseWheelUnit, Pos2, TouchPhase, Vec2, pos2, vec2};
use egui_kittest::Harness;
use moshionly_app::{
    theme,
    viewport::{
        Anchor, Camera, GradientHandle, GradientHandles, Handle, LineEnd, OrientedBox, Overlays,
        Viewport, ViewportEvent,
    },
};

/// The viewport fills a window of this size, so its centre is at 200, 150.
const SIZE: Vec2 = vec2(400.0, 300.0);

struct State {
    camera: Camera,
    overlays: Overlays,
    events: Vec<ViewportEvent>,
    handle: Option<Handle>,
}

fn harness(camera: Camera) -> Harness<'static, State> {
    harness_with(camera, Overlays::default())
}

fn harness_with(camera: Camera, overlays: Overlays) -> Harness<'static, State> {
    let mut harness = Harness::builder()
        .with_size(SIZE)
        // Frames a sixtieth of a second apart, as on a screen, so that two
        // quick clicks are a double click.
        .with_step_dt(1.0 / 60.0)
        .with_context_setup(theme::install)
        .build_ui_state(
            |ui, state: &mut State| {
                let rect = ui.ctx().content_rect();
                let output = Viewport::new(&mut state.camera)
                    .overlays(&state.overlays)
                    .show(ui, rect);
                state.events.extend(output.events);
                state.handle = output.handle;
            },
            State {
                camera,
                overlays,
                events: Vec::new(),
                handle: None,
            },
        );
    harness.run();
    harness
}

/// A camera looking at world point 100, 100 at 200%.
fn camera() -> Camera {
    Camera {
        center: pos2(100.0, 100.0),
        zoom: 2.0,
    }
}

fn close(a: Pos2, b: Pos2) -> bool {
    (a - b).length() < 0.01
}

#[test]
fn a_click_reports_the_world_position() {
    let mut harness = harness(camera());
    let at = pos2(250.0, 150.0);
    harness.hover_at(at);
    harness.drag_at(at);
    harness.drop_at(at);
    harness.run();
    let events = &harness.state().events;
    assert_eq!(events.len(), 1, "{events:?}");
    let ViewportEvent::Clicked { world, .. } = events[0] else {
        panic!("expected a click, got {events:?}");
    };
    // 50 points right of the centre at 200% is 25 world units.
    assert!(close(world, pos2(125.0, 100.0)), "{world:?}");
}

#[test]
fn a_drag_reports_where_it_started_went_and_ended() {
    let mut harness = harness(camera());
    let (a, b, c) = (pos2(100.0, 100.0), pos2(140.0, 100.0), pos2(180.0, 130.0));
    harness.hover_at(a);
    harness.drag_at(a);
    harness.hover_at(b);
    harness.hover_at(c);
    harness.drop_at(c);
    harness.run();

    let state = harness.state();
    let world = |screen: Pos2| pos2(100.0, 100.0) + (screen - pos2(200.0, 150.0)) / 2.0;
    let events = &state.events;
    assert!(
        matches!(events.first(), Some(ViewportEvent::DragStarted { world: w, .. }) if close(*w, world(a))),
        "{events:?}"
    );
    assert!(
        matches!(events.last(), Some(ViewportEvent::DragStopped { world: w, .. }) if close(*w, world(c))),
        "{events:?}"
    );
    assert!(events.iter().any(
        |event| matches!(event, ViewportEvent::Dragged { world: w, .. } if close(*w, world(c)))
    ));
    assert!(
        !events
            .iter()
            .any(|event| matches!(event, ViewportEvent::Clicked { .. }))
    );
    // Dragging the content does not move the camera.
    assert_eq!(state.camera, camera());
}

#[test]
fn dragging_with_space_held_pans() {
    let mut harness = harness(camera());
    let (a, b) = (pos2(100.0, 100.0), pos2(160.0, 80.0));
    harness.hover_at(a);
    harness.key_down(Key::Space);
    harness.drag_at(a);
    harness.hover_at(pos2(130.0, 90.0));
    harness.hover_at(b);
    harness.drop_at(b);
    harness.key_up(Key::Space);
    harness.run();

    let state = harness.state();
    assert!(state.events.is_empty(), "{:?}", state.events);
    // The content followed the pointer: 60 right and 20 up on screen is 30
    // and 10 world units, so the camera's centre moved the other way.
    assert!(
        close(state.camera.center, pos2(70.0, 110.0)),
        "{:?}",
        state.camera
    );
    assert_eq!(state.camera.zoom, 2.0);
}

#[test]
fn pinching_zooms_about_the_pointer() {
    let mut harness = harness(camera());
    let pointer = pos2(320.0, 60.0);
    let rect = egui::Rect::from_min_size(Pos2::ZERO, SIZE);
    let under = camera().screen_to_world(rect, pointer);
    harness.hover_at(pointer);
    harness.run();
    harness.event(Event::Zoom(1.5));
    harness.run();

    let state = harness.state();
    assert!((state.camera.zoom - 3.0).abs() < 1e-4, "{:?}", state.camera);
    assert!(close(state.camera.screen_to_world(rect, pointer), under));
}

#[test]
fn scrolling_pans() {
    let mut harness = harness(camera());
    harness.hover_at(pos2(200.0, 150.0));
    harness.run();
    harness.event(Event::MouseWheel {
        unit: MouseWheelUnit::Point,
        delta: vec2(0.0, -40.0),
        phase: TouchPhase::Move,
        source: egui::MouseWheelSource::Unknown,
        modifiers: egui::Modifiers::NONE,
    });
    // Scrolling is smoothed over a few frames.
    harness.run_steps(40);

    let state = harness.state();
    // The content moved up by 40 points, 20 world units: the view moved down.
    assert!(
        (state.camera.center.y - 120.0).abs() < 0.5,
        "{:?}",
        state.camera
    );
    assert!((state.camera.center.x - 100.0).abs() < 0.01);
    assert_eq!(state.camera.zoom, 2.0);
}

/// A selection box that is at 120, 90 to 280, 210 on screen with [`camera`].
fn selection() -> Overlays {
    Overlays {
        selection: Some(OrientedBox::from_rect(egui::Rect::from_min_max(
            pos2(60.0, 70.0),
            pos2(140.0, 130.0),
        ))),
        ..Overlays::default()
    }
}

#[test]
fn dragging_a_corner_of_the_selection_reports_the_handle() {
    let mut harness = harness_with(camera(), selection());
    let (corner, end) = (pos2(280.0, 210.0), pos2(300.0, 240.0));
    harness.hover_at(corner);
    harness.run();
    assert_eq!(
        harness.state().handle,
        Some(Handle::Resize(Anchor::BottomRight))
    );
    harness.drag_at(corner);
    harness.hover_at(pos2(290.0, 225.0));
    harness.hover_at(end);
    harness.drop_at(end);
    harness.run();

    let events = &harness.state().events;
    let handle = Handle::Resize(Anchor::BottomRight);
    assert!(
        matches!(events.first(), Some(ViewportEvent::HandleDragStarted { handle: h, world, .. })
            if *h == handle && close(*world, pos2(140.0, 130.0))),
        "{events:?}"
    );
    assert!(
        matches!(events.last(), Some(ViewportEvent::HandleDragStopped { handle: h, world, .. })
            if *h == handle && close(*world, pos2(150.0, 145.0))),
        "{events:?}"
    );
    assert!(
        events
            .iter()
            .all(|event| !matches!(event, ViewportEvent::DragStarted { .. }))
    );
}

/// The selection box of [`selection`] with a linear gradient's two points on
/// it: the start on the middle of the right edge, 20 world units from the
/// corner's own resize handle, and the end on the corner itself.
fn selection_with_a_gradient() -> Overlays {
    let color = egui::Color32::BLACK;
    Overlays {
        gradient: Some(GradientHandles {
            points: vec![
                (GradientHandle::Start, pos2(140.0, 100.0), color),
                (GradientHandle::End, pos2(140.0, 130.0), color),
            ],
            lines: vec![[pos2(140.0, 100.0), pos2(140.0, 130.0)]],
            ellipse: Vec::new(),
        }),
        ..selection()
    }
}

#[test]
fn a_gradients_points_are_grabbed_before_the_selection_boxs_handles() {
    let mut harness = harness_with(camera(), selection_with_a_gradient());
    // The middle of the right edge, and the corner: both are on the box.
    for (at, expected) in [
        (pos2(280.0, 150.0), GradientHandle::Start),
        (pos2(280.0, 210.0), GradientHandle::End),
    ] {
        harness.hover_at(at);
        harness.run();
        assert_eq!(
            harness.state().handle,
            Some(Handle::Gradient(expected)),
            "hovering {at:?}"
        );
    }
    let (start, end) = (pos2(280.0, 150.0), pos2(250.0, 170.0));
    harness.drag_at(start);
    harness.hover_at(pos2(265.0, 160.0));
    harness.hover_at(end);
    harness.drop_at(end);
    harness.run();
    let events = &harness.state().events;
    let handle = Handle::Gradient(GradientHandle::Start);
    assert!(
        matches!(events.first(), Some(ViewportEvent::HandleDragStarted { handle: h, world, .. })
            if *h == handle && close(*world, pos2(140.0, 100.0))),
        "{events:?}"
    );
    assert!(
        matches!(events.last(), Some(ViewportEvent::HandleDragStopped { handle: h, world, .. })
            if *h == handle && close(*world, pos2(125.0, 110.0))),
        "{events:?}"
    );
    // Off the points the box's own handles still work: its top-left corner.
    harness.hover_at(pos2(120.0, 90.0));
    harness.run();
    assert_eq!(
        harness.state().handle,
        Some(Handle::Resize(Anchor::TopLeft))
    );
}

#[test]
fn dragging_from_just_outside_a_corner_rotates() {
    let mut harness = harness_with(camera(), selection());
    let (start, end) = (pos2(290.0, 220.0), pos2(260.0, 250.0));
    harness.hover_at(start);
    harness.drag_at(start);
    harness.hover_at(pos2(275.0, 235.0));
    harness.hover_at(end);
    harness.drop_at(end);
    harness.run();
    let events = &harness.state().events;
    assert!(
        matches!(
            events.first(),
            Some(ViewportEvent::HandleDragStarted {
                handle: Handle::Rotate(Anchor::BottomRight),
                ..
            })
        ),
        "{events:?}"
    );
}

/// A selected line from world 60, 70 to 140, 130: on screen from 120, 90 to
/// 280, 210 with [`camera`].
fn a_line() -> Overlays {
    Overlays {
        line: Some([pos2(60.0, 70.0), pos2(140.0, 130.0)]),
        ..Overlays::default()
    }
}

#[test]
fn the_two_ends_of_a_selected_line_are_its_handles() {
    let mut harness = harness_with(camera(), a_line());
    // Over the start, the end, and the middle of the line.
    harness.hover_at(pos2(121.0, 91.0));
    harness.run();
    assert_eq!(
        harness.state().handle,
        Some(Handle::LineEnd(LineEnd::Start))
    );
    harness.hover_at(pos2(279.0, 211.0));
    harness.run();
    assert_eq!(harness.state().handle, Some(Handle::LineEnd(LineEnd::End)));
    harness.hover_at(pos2(200.0, 150.0));
    harness.run();
    assert_eq!(
        harness.state().handle,
        None,
        "the line itself is not a handle"
    );
}

#[test]
fn dragging_an_end_of_a_line_reports_that_end() {
    let mut harness = harness_with(camera(), a_line());
    let (end, to) = (pos2(280.0, 210.0), pos2(300.0, 240.0));
    harness.hover_at(end);
    harness.drag_at(end);
    harness.hover_at(pos2(290.0, 225.0));
    harness.hover_at(to);
    harness.drop_at(to);
    harness.run();
    let events = &harness.state().events;
    let handle = Handle::LineEnd(LineEnd::End);
    assert!(
        matches!(events.first(), Some(ViewportEvent::HandleDragStarted { handle: h, world, .. })
            if *h == handle && close(*world, pos2(140.0, 130.0))),
        "{events:?}"
    );
    assert!(
        matches!(events.last(), Some(ViewportEvent::HandleDragStopped { handle: h, world, .. })
            if *h == handle && close(*world, pos2(150.0, 145.0))),
        "{events:?}"
    );
}

#[test]
fn a_drag_inside_the_selection_is_an_ordinary_drag() {
    let mut harness = harness_with(camera(), selection());
    let (start, end) = (pos2(200.0, 150.0), pos2(230.0, 170.0));
    harness.hover_at(start);
    harness.run();
    assert_eq!(harness.state().handle, None);
    harness.drag_at(start);
    harness.hover_at(pos2(215.0, 160.0));
    harness.hover_at(end);
    harness.drop_at(end);
    harness.run();
    let events = &harness.state().events;
    assert!(
        matches!(events.first(), Some(ViewportEvent::DragStarted { .. })),
        "{events:?}"
    );
}

#[test]
fn two_quick_clicks_are_a_double_click() {
    let mut harness = harness(camera());
    let at = pos2(250.0, 150.0);
    harness.hover_at(at);
    harness.run();
    for _ in 0..2 {
        for pressed in [true, false] {
            harness.event(Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            });
        }
        harness.step();
    }
    harness.run();
    let events = &harness.state().events;
    assert!(
        events
            .iter()
            .any(|event| matches!(event, ViewportEvent::DoubleClicked { .. })),
        "{events:?}"
    );
}

#[test]
fn a_press_held_still_reports_no_movement_until_the_pointer_really_moves() {
    let mut harness = harness(camera());
    let a = pos2(100.0, 100.0);
    harness.hover_at(a);
    harness.drag_at(a);
    // Held for a second, trembling by a point or two: egui calls it a drag
    // after a moment, but it has gone nowhere.
    for frame in 0..60 {
        let tremor = if frame % 2 == 0 { 2.0 } else { -2.0 };
        harness.hover_at(a + vec2(tremor, tremor / 2.0));
        harness.step();
    }
    let started = |events: &[ViewportEvent]| {
        events
            .iter()
            .any(|event| matches!(event, ViewportEvent::DragStarted { .. }))
    };
    let moved = |events: &[ViewportEvent]| {
        events
            .iter()
            .any(|event| matches!(event, ViewportEvent::Dragged { .. }))
    };
    assert!(started(&harness.state().events), "the press became a drag");
    assert!(!moved(&harness.state().events), "but nothing moved");
    // Once it moves for real, the drag follows, from where it started.
    harness.hover_at(a + vec2(30.0, 0.0));
    harness.run();
    let events = &harness.state().events;
    assert!(
        events.iter().any(|event| matches!(
            event,
            ViewportEvent::Dragged { world, .. } if close(*world, pos2(65.0, 75.0))
        )),
        "{events:?}"
    );
    // Back near where it started, it still follows.
    harness.state_mut().events.clear();
    harness.hover_at(a + vec2(2.0, 0.0));
    harness.run();
    assert!(moved(&harness.state().events));
    harness.drop_at(a + vec2(2.0, 0.0));
    harness.run();
    // A new press starts from nothing again.
    harness.state_mut().events.clear();
    harness.drag_at(a);
    for _ in 0..60 {
        harness.hover_at(a + vec2(1.0, 1.0));
        harness.step();
    }
    harness.drop_at(a + vec2(1.0, 1.0));
    harness.run();
    assert!(!moved(&harness.state().events));
}
