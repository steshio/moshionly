//! The rows that edit a paint: its kind, and its colour or its gradient's
//! bar, direction and stops.
//!
//! The rows only report what the person did, as [`Step`]s. A frame can bring
//! several (a typed position whose field loses focus on the very click that
//! turns the gradient), so [`outcome`] works the paint they make together
//! out from the paint as it was at the start of the frame, and one edit is
//! made from it. The Design tab's Fill section and the From and To of a fill
//! action both use these rows.

use egui::{
    Align, Color32, Key, Layout, Mesh, Modifiers, Pos2, Rect, Sense, Shape, Stroke, StrokeKind, Ui,
    Vec2, WidgetInfo, pos2, vec2,
};
use moshionly_core::Color;
use moshionly_core::model::{Gradient, GradientStop, Paint};

use super::design::rgba;
use crate::{
    editor::{
        gradient::{
            PaintKind, Size, angle, converted, flipped, stop_room, tenths, turned, widest_gap,
            with_angle, with_stop_added, with_stop_color, with_stop_offset, without_stop,
        },
        transform::normal_angle,
    },
    theme::{Theme, icons},
    widgets::{
        ColorField, ColorResponse, Dropdown, IconButton, LABEL_WIDTH, NumericField,
        NumericResponse, Rgba, color::paint_swatch, control_row, paint, pair,
    },
};

/// The kinds of paint, with their names in the menu.
const PAINT_KINDS: [(PaintKind, &str); 3] = [
    (PaintKind::Solid, "Solid"),
    (PaintKind::Linear, "Linear gradient"),
    (PaintKind::Radial, "Radial gradient"),
];

/// How wide a stop's marker is, and how tall the colours of the bar are.
const MARKER: f32 = 12.0;
const STRIP: f32 = 12.0;

/// The id of the marker of stop `at` on the bar `bar_id`.
fn marker_id(bar_id: egui::Id, at: usize) -> egui::Id {
    bar_id.with(("stop", at))
}

/// Gives the keyboard to the marker of stop `at`, so that Delete is for the
/// stop. Called for the stop a click selected, which may not have a marker
/// until the next frame: egui keeps a request for one frame.
fn focus_marker(ui: &Ui, bar_id: egui::Id, at: usize) {
    ui.ctx()
        .memory_mut(|memory| memory.request_focus(marker_id(bar_id, at)));
}

/// One thing the person did to a paint.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Op {
    /// Chose a kind of paint.
    Kind(PaintKind),
    /// Chose a solid colour.
    Solid(Color),
    /// Changed the colour of stop `.0`.
    StopColor(usize, Color),
    /// Moved stop `.0` to offset `.1`, 0 to 1.
    StopOffset(usize, f64),
    /// Added a stop at an offset, 0 to 1.
    AddStop(f64),
    /// Removed stop `.0`.
    RemoveStop(usize),
    /// Gave the gradient a direction, in degrees.
    Angle(f64),
    /// Turned the gradient a quarter turn.
    Turn,
    /// Put the gradient's colours the other way round.
    Flip,
}

impl Op {
    /// `paint` after this, in a box of `size`.
    fn on(self, paint: &Paint, size: Size) -> Paint {
        match (self, paint) {
            (Op::Kind(kind), _) => converted(paint, kind, size),
            (Op::Solid(color), _) => Paint::Solid(color),
            // Nothing but the two above means anything for a solid colour.
            (_, Paint::Solid(_)) => paint.clone(),
            (op, Paint::Gradient(gradient)) => Paint::Gradient(op.on_gradient(gradient, size)),
        }
    }

    fn on_gradient(self, gradient: &Gradient, size: Size) -> Gradient {
        match self {
            Op::StopColor(at, color) => with_stop_color(gradient, at, color),
            Op::StopOffset(at, offset) => with_stop_offset(gradient, at, offset),
            Op::AddStop(offset) => with_stop_added(gradient, offset).0,
            Op::RemoveStop(at) => without_stop(gradient, at),
            Op::Angle(degrees) => with_angle(gradient, size, degrees),
            Op::Turn => turned(gradient, size),
            Op::Flip => flipped(gradient),
            Op::Kind(_) | Op::Solid(_) => gradient.clone(),
        }
    }

    /// Whether this changes the stops themselves or the kind of paint, and
    /// not only what one of them is: a step that names a stop by its place
    /// must be made before any of these.
    fn reshapes(self) -> bool {
        matches!(
            self,
            Op::Kind(_) | Op::AddStop(_) | Op::RemoveStop(_) | Op::Turn | Op::Flip
        )
    }

    /// What the undo menu calls the step this starts.
    fn label(self) -> &'static str {
        match self {
            Op::AddStop(_) => "Add gradient stop",
            Op::RemoveStop(_) => "Remove gradient stop",
            Op::Turn => "Rotate gradient",
            Op::Flip => "Flip gradient",
            Op::Angle(_) => "Change gradient angle",
            _ => "Change fill",
        }
    }
}

/// An [`Op`], and how far along its edit is: it `changed` the paint this
/// frame, and the edit `finished` (a click is both at once, a drag is
/// `changed` every frame and `finished` when it is let go).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Step {
    op: Op,
    changed: bool,
    finished: bool,
}

impl Step {
    /// A step made in one go, such as a click.
    fn once(op: Op) -> Self {
        Self {
            op,
            changed: true,
            finished: true,
        }
    }

    /// A step a colour field made.
    fn color(op: Op, response: ColorResponse) -> Self {
        Self {
            op,
            changed: response.changed,
            finished: response.finished,
        }
    }

    /// A step a number field made. `moved` says that its value is not the
    /// one the paint has: opening a field and leaving it moves nothing.
    fn field(op: Op, response: &NumericResponse, moved: bool) -> Self {
        Self {
            op,
            changed: response.response.changed() && moved,
            finished: response.finished,
        }
    }
}

/// What a frame's steps make of a paint.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Outcome {
    /// The paint now.
    pub paint: Paint,
    /// Whether any step changed it this frame.
    pub changed: bool,
    /// Whether the edit ends.
    pub finished: bool,
    /// What to call the undo step the edit makes.
    pub label: &'static str,
}

/// The paint that `steps` make of `paint` together, or `None` when there
/// are no steps.
///
/// What was typed or picked into a stop or the angle comes first, whatever
/// order the rows pushed their steps in: its field loses focus on the very
/// click of Flip, + or the bar, and the value was meant for the stops as they
/// were before that click.
pub(super) fn outcome(paint: &Paint, size: Size, steps: &[Step]) -> Option<Outcome> {
    let mut steps = steps.to_vec();
    steps.sort_by_key(|step| step.op.reshapes());
    let first = steps.iter().find(|step| step.changed).or(steps.first())?;
    Some(Outcome {
        paint: steps
            .iter()
            .filter(|step| step.changed)
            .fold(paint.clone(), |paint, step| step.op.on(&paint, size)),
        changed: steps.iter().any(|step| step.changed),
        finished: steps.iter().any(|step| step.finished),
        label: first.op.label(),
    })
}

/// The kind of a paint.
fn kind_of(paint: &Paint) -> PaintKind {
    match paint {
        Paint::Solid(_) => PaintKind::Solid,
        Paint::Gradient(Gradient::LinearGradient(_)) => PaintKind::Linear,
        Paint::Gradient(Gradient::RadialGradient(_)) => PaintKind::Radial,
    }
}

/// A colour from the colour widgets as a document colour.
fn color_of(color: Rgba) -> Color {
    Color::rgba(color.r, color.g, color.b, color.a)
}

/// The row choosing a paint's kind; `None` when the layers differ.
pub(super) fn kind_row(ui: &mut Ui, name: &str, kind: Option<PaintKind>, steps: &mut Vec<Step>) {
    let mut chosen = kind.unwrap_or(PaintKind::Solid);
    let label = format!("{name} paint");
    control_row(ui, |ui| {
        if Dropdown::new(&mut chosen, &label, &PAINT_KINDS)
            .icon(icons::PAINT_BUCKET)
            .mixed(kind.is_none())
            .show(ui)
            .changed()
        {
            steps.push(Step::once(Op::Kind(chosen)));
        }
    });
}

/// The rows that edit `paint` on a box of `size`: its kind, and its colour or
/// its gradient. `name` tells this paint's widgets from another's in the
/// same panel. `mixed` says the layers have solid paints of different
/// colours.
pub(super) fn paint_editor(
    ui: &mut Ui,
    name: &str,
    paint: &Paint,
    size: Size,
    mixed: bool,
    steps: &mut Vec<Step>,
) {
    kind_row(ui, name, Some(kind_of(paint)), steps);
    match paint {
        Paint::Solid(color) => {
            let mut picked = rgba(*color);
            let response = control_row(ui, |ui| {
                ColorField::new(&mut picked, name).mixed(mixed).show(ui)
            });
            steps.push(Step::color(Op::Solid(color_of(picked)), response));
        }
        Paint::Gradient(gradient) => gradient_rows(ui, name, gradient, size, steps),
    }
}

/// The rows of a gradient: its bar of stops, which way it runs, and a row
/// of position and colour for each stop.
fn gradient_rows(ui: &mut Ui, name: &str, gradient: &Gradient, size: Size, steps: &mut Vec<Step>) {
    let stops = gradient.stops();
    let theme = Theme::of(ui);
    let gap = theme.space.md;
    let bar_id = ui.make_persistent_id((name, "gradient-bar"));
    // The stop the bar's buttons and the Delete key work on.
    let mut selected = ui
        .data(|data| data.get_temp::<usize>(bar_id))
        .unwrap_or(0)
        .min(stops.len().saturating_sub(1));

    control_row(ui, |ui| {
        let side = theme.size.control;
        let room = (ui.available_width() - 2.0 * (side + gap)).max(MARKER * 3.0);
        steps.extend(gradient_bar(ui, bar_id, gradient, &mut selected, room));
        let add = ui.add(
            IconButton::new(icons::PLUS)
                .dimmed(true)
                .tooltip("Add stop"),
        );
        // A gradient keeps two stops.
        let remove = ui.add_enabled(
            stops.len() > 2,
            IconButton::new(icons::MINUS)
                .dimmed(true)
                .tooltip("Remove stop"),
        );
        if add.clicked() {
            let offset = widest_gap(stops);
            selected = with_stop_added(gradient, offset).1;
            focus_marker(ui, bar_id, selected);
            steps.push(Step::once(Op::AddStop(offset)));
        }
        if remove.clicked() {
            steps.push(Step::once(Op::RemoveStop(selected)));
            selected = selected.min(stops.len().saturating_sub(2));
            focus_marker(ui, bar_id, selected);
        }
    });

    // Which way it runs, and the turn and the flip.
    let field_name = match gradient {
        Gradient::LinearGradient(_) => "Gradient angle",
        Gradient::RadialGradient(_) => "Gradient rotation",
    };
    let now = (normal_angle(angle(gradient, size)) * 10.0).round() / 10.0;
    let mut degrees = now;
    let mut turn = false;
    let mut flip = false;
    let typed = control_row(ui, |ui| {
        let mut typed = None;
        pair(
            ui,
            |ui| {
                let field = NumericField::new(&mut degrees, field_name)
                    .icon(icons::ANGLE)
                    .unit("°")
                    .decimals(1)
                    .id_salt((name, field_name));
                typed = Some(field.show(ui));
            },
            |ui| {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    flip = ui
                        .add(
                            IconButton::new(icons::FLIP_HORIZONTAL)
                                .dimmed(true)
                                .tooltip("Flip colours"),
                        )
                        .clicked();
                    turn = ui
                        .add(
                            IconButton::new(icons::ARROW_CLOCKWISE)
                                .dimmed(true)
                                .tooltip("Rotate 90°"),
                        )
                        .clicked();
                });
            },
        );
        typed
    });
    if let Some(response) = typed {
        let moved = (degrees * 10.0).round() != (now * 10.0).round();
        steps.push(Step::field(Op::Angle(degrees), &response, moved));
    }
    if turn {
        steps.push(Step::once(Op::Turn));
    }
    if flip {
        steps.push(Step::once(Op::Flip));
    }

    for (at, stop) in stops.iter().enumerate() {
        let mut picked = rgba(stop.color);
        let mut percent = stop.offset * 100.0;
        let (low, high) = stop_room(stops, at);
        // Each stop has widgets of its own: one name for all of them
        // would make them share a picker and a hex field.
        let stop_name = format!("Gradient stop {}", at + 1);
        let position_name = format!("Gradient stop {} position", at + 1);
        // The position sits where other rows have their label, so
        // the colours line up with the other fields at any width.
        let (position, color) = control_row(ui, |ui| {
            let position = NumericField::new(&mut percent, &position_name)
                .unit("%")
                .range(low * 100.0..=high * 100.0)
                .decimals(1)
                .width(LABEL_WIDTH - gap)
                .id_salt((name, "gradient-stop-position", at))
                .show(ui);
            let color = ColorField::new(&mut picked, &stop_name)
                .id_salt((name, "gradient-stop", at))
                .show(ui);
            (position, color)
        });
        if position.response.gained_focus() {
            selected = at;
        }
        // The field shows a tenth of a percent: opening it and leaving it
        // again moves nothing.
        let moved = tenths(stop.offset) != tenths(percent / 100.0);
        steps.push(Step::field(
            Op::StopOffset(at, percent / 100.0),
            &position,
            moved,
        ));
        steps.push(Step::color(Op::StopColor(at, color_of(picked)), color));
    }
    ui.data_mut(|data| data.insert_temp(bar_id, selected));
}

/// Paints the colours of `stops` across `strip`, over a checkerboard where
/// they are not opaque.
fn paint_colors(ui: &Ui, strip: Rect, stops: &[GradientStop]) {
    let theme = Theme::of(ui);
    let c = &theme.color;
    let painter = ui.painter().with_clip_rect(strip);
    if stops.iter().any(|stop| stop.color.a < 255) {
        paint::checkerboard(&painter, strip, 4.0, c.checker_light, c.checker_dark);
    }
    let shown = |color: Color| Color32::from_rgba_unmultiplied(color.r, color.g, color.b, color.a);
    // A quad between two stops blends their (premultiplied) colours, as the
    // gradient does; before the first stop and after the last it is flat.
    let mut mesh = Mesh::default();
    let mut column = |offset: f32, color: Color| {
        let x = strip.left() + offset.clamp(0.0, 1.0) * strip.width();
        let at = mesh.vertices.len() as u32;
        mesh.colored_vertex(pos2(x, strip.top()), shown(color));
        mesh.colored_vertex(pos2(x, strip.bottom()), shown(color));
        if at > 0 {
            mesh.add_triangle(at - 2, at - 1, at);
            mesh.add_triangle(at - 1, at, at + 1);
        }
    };
    if let (Some(first), Some(last)) = (stops.first(), stops.last()) {
        column(0.0, first.color);
        for stop in stops {
            column(stop.offset as f32, stop.color);
        }
        column(1.0, last.color);
    }
    painter.add(Shape::mesh(mesh));
    ui.painter().rect_stroke(
        strip,
        theme.radius.xs,
        Stroke::new(1.0, c.border_strong.gamma_multiply(0.6)),
        StrokeKind::Inside,
    );
}

/// The bar of a gradient's stops, `width` wide: its colours, with a marker
/// under each stop. A click on the colours adds a stop there, in the colour
/// the gradient has at that point. A marker is selected by a click and moved
/// by dragging it; Delete takes the selected stop away, so a stop selected
/// any other way (a click on the colours, the buttons) gives its marker the
/// keyboard. `selected` is the marker selected. Returns what was done, if
/// anything.
fn gradient_bar(
    ui: &mut Ui,
    id: egui::Id,
    gradient: &Gradient,
    selected: &mut usize,
    width: f32,
) -> Option<Step> {
    let stops = gradient.stops();
    let theme = Theme::of(ui);
    let c = &theme.color;
    let (row, _) = ui.allocate_exact_size(vec2(width, theme.size.row), Sense::hover());
    // Room either side for half a marker, so the end stops stay inside.
    let strip = Rect::from_min_size(
        row.min + vec2(MARKER / 2.0, theme.space.xxs),
        vec2((row.width() - MARKER).max(1.0), STRIP),
    );
    let at = |x: f32| f64::from(((x - strip.left()) / strip.width()).clamp(0.0, 1.0));
    let mut step = None;
    // The marker to give the keyboard to once the markers are done: they
    // would take it back from one that was asked for before them.
    let mut refocus = None;

    paint_colors(ui, strip, stops);
    let adder = ui.interact(strip, id.with("strip"), Sense::click());
    adder.widget_info(|| WidgetInfo::labeled(egui::Role::Button, true, "Gradient bar"));
    if adder.clicked()
        && let Some(pointer) = adder.interact_pointer_pos()
    {
        let offset = at(pointer.x);
        *selected = with_stop_added(gradient, offset).1;
        refocus = Some(*selected);
        step = Some(Step::once(Op::AddStop(offset)));
    }

    // The selected marker last, so it is on top where markers overlap.
    let mut order: Vec<usize> = (0..stops.len()).filter(|n| n != selected).collect();
    order.extend((*selected < stops.len()).then_some(*selected));
    for n in order {
        let stop = stops[n];
        let x = strip.left() + stop.offset.clamp(0.0, 1.0) as f32 * strip.width();
        let hit = Rect::from_min_max(
            pos2(x - MARKER / 2.0 - 2.0, strip.bottom()),
            pos2(x + MARKER / 2.0 + 2.0, row.bottom()),
        );
        let response = ui.interact(hit, marker_id(id, n), Sense::click_and_drag());
        response.widget_info(|| {
            WidgetInfo::labeled(
                egui::Role::Button,
                true,
                format!("Gradient bar stop {}", n + 1),
            )
        });
        if response.clicked() || response.drag_started() {
            *selected = n;
            response.request_focus();
        }
        // Where on the marker it was held: the stop follows the pointer from
        // there, and does not jump to put its middle under it.
        let grab_id = marker_id(id, n).with("grab");
        if response.drag_started() {
            let held = ui
                .input(|input| input.pointer.press_origin())
                .or(response.interact_pointer_pos());
            let grab = held.map_or(0.0, |held| held.x - x);
            ui.data_mut(|data| data.insert_temp(grab_id, grab));
        }
        if response.dragged()
            && let Some(pointer) = response.interact_pointer_pos()
        {
            let grab = ui.data(|data| data.get_temp::<f32>(grab_id)).unwrap_or(0.0);
            step = Some(Step {
                op: Op::StopOffset(n, at(pointer.x - grab)),
                changed: true,
                finished: false,
            });
        }
        if response.drag_stopped() {
            // The step that ends a drag changes nothing more.
            step = Some(Step {
                op: Op::StopOffset(n, stop.offset),
                changed: false,
                finished: true,
            });
        }
        let current = n == *selected;
        paint_marker(ui, pos2(x, strip.bottom()), stop.color, current);
        if response.has_focus() {
            let rect = Rect::from_center_size(pos2(x, strip.bottom() + 11.0), Vec2::splat(MARKER));
            paint::focus_ring(ui.painter(), rect, theme.radius.xs, c.focus_ring);
        }
        // Delete takes the selected stop away; the key is the bar's while it
        // has a marker, not the layer's.
        if response.has_focus() && current {
            let pressed = ui.input_mut(|input| {
                input.consume_key(Modifiers::NONE, Key::Delete)
                    || input.consume_key(Modifiers::NONE, Key::Backspace)
            });
            if pressed && stops.len() > 2 {
                step = Some(Step::once(Op::RemoveStop(n)));
                // The selection moves to the stop that is left at its place.
                refocus = Some(n.min(stops.len() - 2));
            }
        }
    }
    if let Some(at) = refocus {
        focus_marker(ui, id, at);
    }
    step
}

/// Paints the marker of a stop with its tip at `tip`: a small tag in the
/// stop's colour, outlined in the text colour when it is the selected stop.
fn paint_marker(ui: &Ui, tip: Pos2, color: Color, selected: bool) {
    let theme = Theme::of(ui);
    let c = &theme.color;
    let ink = if selected { c.text } else { c.border_strong };
    let painter = ui.painter();
    painter.add(Shape::convex_polygon(
        vec![
            tip + vec2(0.0, 1.0),
            tip + vec2(-3.5, 5.0),
            tip + vec2(3.5, 5.0),
        ],
        ink,
        Stroke::NONE,
    ));
    let tag = Rect::from_center_size(tip + vec2(0.0, 11.0), Vec2::splat(MARKER));
    painter.rect_filled(tag, theme.radius.xs, c.handle_fill);
    paint_swatch(ui, tag.shrink(2.0), rgba(color));
    painter.rect_stroke(
        tag,
        theme.radius.xs,
        Stroke::new(if selected { 2.0 } else { 1.0 }, ink),
        StrokeKind::Inside,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    const WIDE: Size = (200.0, 100.0);

    fn gradient() -> Paint {
        converted(
            &Paint::Solid(Color::rgb(255, 0, 0)),
            PaintKind::Linear,
            WIDE,
        )
    }

    fn step(op: Op) -> Step {
        Step::once(op)
    }

    #[test]
    fn several_steps_in_a_frame_all_count() {
        // A typed position loses focus on the click that turns the gradient:
        // both are kept.
        let typed = Step {
            op: Op::StopOffset(0, 0.25),
            changed: true,
            finished: true,
        };
        let out = outcome(&gradient(), WIDE, &[typed, step(Op::Turn)]).unwrap();
        let Paint::Gradient(gradient) = &out.paint else {
            panic!("a gradient");
        };
        assert_eq!(gradient.stops()[0].offset, 0.25);
        assert_eq!(angle(gradient, WIDE), 180.0);
        assert!(out.changed && out.finished);
        assert_eq!(out.label, "Change fill");
    }

    #[test]
    fn a_typed_stop_is_made_before_the_steps_that_change_the_stops() {
        let Paint::Gradient(two) = gradient() else {
            panic!("a gradient");
        };
        // Stops at 0, 50% and 100%.
        let three = Paint::Gradient(with_stop_added(&two, 0.5).0);
        let offsets = |paint: &Paint, steps: &[Step]| -> Vec<f64> {
            let Paint::Gradient(gradient) = outcome(paint, WIDE, steps).unwrap().paint else {
                panic!("a gradient");
            };
            gradient.stops().iter().map(|stop| stop.offset).collect()
        };
        // The rows push Flip before the stop rows' steps; the position typed
        // into stop 3 still goes to stop 3.
        let typed = Step::once(Op::StopOffset(2, 0.7));
        assert_eq!(offsets(&three, &[step(Op::Flip), typed]), [0.3, 0.5, 1.0]);
        // And to the stop it named, not the one that took its place.
        let typed = Step::once(Op::StopOffset(1, 0.6));
        assert_eq!(
            offsets(&three, &[step(Op::AddStop(0.1)), typed]),
            [0.0, 0.1, 0.6, 1.0]
        );
        let typed = Step::once(Op::StopOffset(1, 0.4));
        assert_eq!(
            offsets(&three, &[step(Op::RemoveStop(0)), typed]),
            [0.4, 1.0]
        );
    }

    #[test]
    fn a_step_that_changed_nothing_only_ends_the_edit() {
        let end = Step {
            op: Op::StopOffset(0, 0.0),
            changed: false,
            finished: true,
        };
        let out = outcome(&gradient(), WIDE, &[end]).unwrap();
        assert_eq!(out.paint, gradient());
        assert!(!out.changed && out.finished);
        assert_eq!(outcome(&gradient(), WIDE, &[]), None);
    }

    #[test]
    fn steps_for_a_solid_colour_are_the_kind_and_the_colour() {
        let red = Paint::Solid(Color::rgb(255, 0, 0));
        let blue = Color::rgb(0, 0, 255);
        let out = outcome(&red, WIDE, &[step(Op::Solid(blue))]).unwrap();
        assert_eq!(out.paint, Paint::Solid(blue));
        // A gradient step means nothing to a solid.
        assert_eq!(outcome(&red, WIDE, &[step(Op::Flip)]).unwrap().paint, red);
        let out = outcome(&red, WIDE, &[step(Op::Kind(PaintKind::Radial))]).unwrap();
        assert_eq!(kind_of(&out.paint), PaintKind::Radial);
    }

    #[test]
    fn the_steps_are_named_for_the_undo_menu() {
        let label = |op| outcome(&gradient(), WIDE, &[step(op)]).unwrap().label;
        assert_eq!(label(Op::AddStop(0.5)), "Add gradient stop");
        assert_eq!(label(Op::RemoveStop(0)), "Remove gradient stop");
        assert_eq!(label(Op::Turn), "Rotate gradient");
        assert_eq!(label(Op::Flip), "Flip gradient");
        assert_eq!(label(Op::Angle(45.0)), "Change gradient angle");
        assert_eq!(label(Op::StopColor(0, Color::BLACK)), "Change fill");
    }
}
