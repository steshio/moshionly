//! The easing of the selected action: a picker of curve types, a drawing
//! of the curve, and its intensity (or, for a custom curve, its two
//! control points).
//!
//! The drawing's maths is kept in plain functions: [`curve`] samples an
//! easing, [`value_range`] says how much room the drawing needs above and
//! below for curves that overshoot, [`to_screen`] places a point of the
//! curve in the drawing and [`from_screen`] finds the point under the
//! pointer. A custom curve's two control points can be dragged there.

use std::ops::RangeInclusive;

use egui::{CursorIcon, Pos2, Rect, Sense, Shape, Stroke, Ui, Vec2, pos2};
use moshionly_core::{Easing, Edit, Node, ease};

use super::Bind;
use crate::shell::edit_commands::COPY_EASING_FIRST;
use crate::{
    commands::CommandId,
    theme::{Theme, icons},
    widgets::{
        Dropdown, IconButton, NumericField, NumericResponse, pair, property_row, section,
        slider_with_value,
    },
};

/// The kinds of easing, as the picker lists them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum EasingKind {
    Linear,
    Smooth,
    Natural,
    SlowDown,
    Accelerate,
    Overshoot,
    Elastic,
    Bounce,
    Bezier,
}

/// Every kind with its name, in picker order.
pub(super) const KINDS: [(EasingKind, &str); 9] = [
    (EasingKind::Smooth, "Smooth"),
    (EasingKind::SlowDown, "Slow down"),
    (EasingKind::Accelerate, "Speed up"),
    (EasingKind::Natural, "Natural"),
    (EasingKind::Overshoot, "Overshoot"),
    (EasingKind::Elastic, "Elastic"),
    (EasingKind::Bounce, "Bounce"),
    (EasingKind::Linear, "Linear"),
    (EasingKind::Bezier, "Custom curve"),
];

/// How many straight pieces the drawn curve is made of.
const SAMPLES: usize = 96;

/// The height of the drawing, in points.
const PREVIEW_HEIGHT: f32 = 84.0;

/// How far a control point of a custom curve may go across: from the
/// start to the end of the action.
const POINT_X: RangeInclusive<f64> = 0.0..=1.0;

/// How far a control point may go up and down, in values: well past both
/// ends, for curves that overshoot.
const POINT_Y: RangeInclusive<f64> = -2.0..=3.0;

/// The size of the spot around a control point that grabs it, in points.
const HANDLE_REACH: f32 = 14.0;

impl EasingKind {
    /// The kind of an easing.
    pub(super) fn of(easing: &Easing) -> Self {
        match easing {
            Easing::Linear => Self::Linear,
            Easing::Smooth { .. } => Self::Smooth,
            Easing::Natural { .. } => Self::Natural,
            Easing::SlowDown { .. } => Self::SlowDown,
            Easing::Accelerate { .. } => Self::Accelerate,
            Easing::Overshoot { .. } => Self::Overshoot,
            Easing::Elastic { .. } => Self::Elastic,
            Easing::Bounce { .. } => Self::Bounce,
            Easing::Bezier { .. } => Self::Bezier,
        }
    }

    /// An easing of this kind that keeps what it can of `previous`: its
    /// intensity, or for a custom curve the shape `previous` had.
    pub(super) fn with(self, previous: &Easing) -> Easing {
        let intensity = previous.intensity().unwrap_or(50.0);
        match self {
            Self::Linear => Easing::Linear,
            Self::Smooth => Easing::Smooth { intensity },
            Self::Natural => Easing::Natural { intensity },
            Self::SlowDown => Easing::SlowDown { intensity },
            Self::Accelerate => Easing::Accelerate { intensity },
            Self::Overshoot => Easing::Overshoot { intensity },
            Self::Elastic => Easing::Elastic { intensity },
            Self::Bounce => Easing::Bounce { intensity },
            Self::Bezier => {
                let [x1, y1, x2, y2] = previous.control_points().unwrap_or([0.25, 0.1, 0.25, 1.0]);
                Easing::Bezier { x1, y1, x2, y2 }
            }
        }
    }
}

/// The easing with another intensity, for the kinds that have one.
pub(super) fn with_intensity(easing: &Easing, intensity: f64) -> Easing {
    let intensity = intensity.clamp(0.0, 100.0);
    match *easing {
        Easing::Smooth { .. } => Easing::Smooth { intensity },
        Easing::Natural { .. } => Easing::Natural { intensity },
        Easing::SlowDown { .. } => Easing::SlowDown { intensity },
        Easing::Accelerate { .. } => Easing::Accelerate { intensity },
        Easing::Overshoot { .. } => Easing::Overshoot { intensity },
        Easing::Elastic { .. } => Easing::Elastic { intensity },
        Easing::Bounce { .. } => Easing::Bounce { intensity },
        other => other,
    }
}

/// The curve of an easing as `samples + 1` points `(progress, value)`,
/// from `(0, 0)` to `(1, 1)`.
pub(super) fn curve(easing: &Easing, samples: usize) -> Vec<(f64, f64)> {
    let samples = samples.max(1);
    (0..=samples)
        .map(|n| {
            let t = n as f64 / samples as f64;
            (t, ease(easing, t))
        })
        .collect()
}

/// The values a drawing of `points` must show, bottom to top: always 0 to
/// 1, widened to take in values that go past either end, with a little
/// room beyond them.
pub(super) fn value_range(points: &[(f64, f64)]) -> (f64, f64) {
    let low = points.iter().map(|(_, v)| *v).fold(0.0, f64::min);
    let high = points.iter().map(|(_, v)| *v).fold(1.0, f64::max);
    let margin = |beyond: f64| {
        if beyond > 0.0 {
            beyond * 0.15 + 0.02
        } else {
            0.0
        }
    };
    (low - margin(-low), high + margin(high - 1.0))
}

/// Where the point `(progress, value)` goes in `rect` when the drawing
/// shows the values in `range`: progress runs left to right, values bottom
/// to top.
pub(super) fn to_screen(rect: Rect, range: (f64, f64), (t, v): (f64, f64)) -> Pos2 {
    let (low, high) = range;
    let span = (high - low).max(f64::EPSILON);
    let x = rect.left() + rect.width() * t as f32;
    let y = rect.bottom() - rect.height() * ((v - low) / span) as f32;
    pos2(x, y)
}

/// The point `(progress, value)` at `pos` in `rect` when the drawing shows
/// the values in `range`: the reverse of [`to_screen`].
pub(super) fn from_screen(rect: Rect, range: (f64, f64), pos: Pos2) -> (f64, f64) {
    let (low, high) = range;
    let across = f64::from((pos.x - rect.left()) / rect.width().max(f32::EPSILON));
    let up = f64::from((rect.bottom() - pos.y) / rect.height().max(f32::EPSILON));
    (across, low + (high - low) * up)
}

/// The values the drawing of `easing` shows: those of its curve, `points`,
/// and for a custom curve its control points too, so that they can always
/// be seen and grabbed.
fn drawn_range(easing: &Easing, points: &[(f64, f64)]) -> (f64, f64) {
    match *easing {
        Easing::Bezier { x1, y1, x2, y2 } => {
            let mut all = points.to_vec();
            all.extend([(x1, y1), (x2, y2)]);
            value_range(&all)
        }
        _ => value_range(points),
    }
}

/// A control point put where the pointer is: kept within the ranges the
/// Point fields take, and rounded to the hundredths they show.
pub(super) fn control_point((x, y): (f64, f64)) -> (f64, f64) {
    let hundredths = |value: f64| (value * 100.0).round() / 100.0;
    (
        hundredths(x.clamp(*POINT_X.start(), *POINT_X.end())),
        hundredths(y.clamp(*POINT_Y.start(), *POINT_Y.end())),
    )
}

/// A control point of a custom curve being dragged, remembered while the
/// drag lasts.
#[derive(Clone, Copy, Debug)]
struct Held {
    /// The values the drawing showed when the drag began. It keeps showing
    /// them until the drag ends, so that the point stays under the pointer
    /// however the curve grows.
    range: (f64, f64),
    /// Where the point was from the pointer when it was grabbed.
    grab: Vec2,
    /// Where the pointer went down. Until it leaves this spot the curve
    /// stays as it is, so a click on a point changes nothing.
    press: Pos2,
}

/// What was done in the drawing of a custom curve.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct CurveDrag {
    /// The curve with a control point where it was dragged, on a frame
    /// it moved.
    pub moved: Option<Easing>,
    /// A drag of a control point ended.
    pub finished: bool,
}

/// Draws the curve of `easing` across the available width. A custom
/// curve's two control points can be dragged; returns what that did.
pub(super) fn curve_preview(ui: &mut Ui, easing: &Easing) -> CurveDrag {
    let theme = Theme::of(ui);
    let c = &theme.color;
    let id = ui.make_persistent_id("curve-preview");
    let (outer, _) = ui.allocate_exact_size(
        Vec2::new(ui.available_width(), PREVIEW_HEIGHT),
        Sense::hover(),
    );
    let rect = outer.shrink2(Vec2::new(theme.space.lg, theme.space.md));
    let held: Option<Held> = ui.data(|d| d.get_temp(id));
    let range = held.map_or_else(
        || drawn_range(easing, &curve(easing, SAMPLES)),
        |held| held.range,
    );
    // On the drawing's edge when it is beyond it, so it can be seen.
    let place = |point| to_screen(rect, range, point).clamp(outer.min, outer.max);

    // The control points first: where they are dragged is what is drawn.
    let mut out = CurveDrag::default();
    let mut shown = *easing;
    let mut active = [false; 2];
    // A point is being dragged, or its drag ends, on this frame.
    let mut holding = false;
    if let Easing::Bezier { x1, y1, x2, y2 } = *easing {
        let mut controls = [(x1, y1), (x2, y2)];
        for (which, control) in [(x1, y1), (x2, y2)].into_iter().enumerate() {
            let at = place(control);
            let name = ["Curve point 1", "Curve point 2"][which];
            let response = ui
                .interact(
                    Rect::from_center_size(at, Vec2::splat(HANDLE_REACH)),
                    id.with(which),
                    Sense::drag(),
                )
                .on_hover_cursor(CursorIcon::Grab);
            response.widget_info(|| {
                egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), name)
            });
            if response.drag_started()
                && let Some(pointer) = response.interact_pointer_pos()
            {
                let grab = at - pointer;
                let held = Held {
                    range,
                    grab,
                    press: pointer,
                };
                ui.data_mut(|d| d.insert_temp(id, held));
            }
            let grabbed: Option<Held> = ui.data(|d| d.get_temp(id));
            if response.dragged() {
                ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
            }
            if response.dragged()
                && let (Some(pointer), Some(grabbed)) = (response.interact_pointer_pos(), grabbed)
                && pointer != grabbed.press
            {
                let to = control_point(from_screen(rect, grabbed.range, pointer + grabbed.grab));
                if to != control {
                    controls[which] = to;
                    let [(x1, y1), (x2, y2)] = controls;
                    shown = Easing::Bezier { x1, y1, x2, y2 };
                    out.moved = Some(shown);
                }
            }
            if response.drag_stopped() {
                ui.data_mut(|d| d.remove::<Held>(id));
                out.finished = true;
            }
            holding |= response.dragged() || response.drag_stopped();
            active[which] = response.hovered() || response.dragged();
        }
    }
    // A drag that ended unseen (the action was deleted or deselected while
    // the button was down) leaves nothing behind to freeze the next curve.
    if !holding {
        ui.data_mut(|d| d.remove::<Held>(id));
    }

    let painter = ui.painter_at(outer);
    painter.rect_filled(outer, theme.radius.sm, c.well);
    let points = curve(&shown, SAMPLES);

    // The start and end values, and the straight line between them.
    let guide = Stroke::new(1.0, c.border_strong);
    for value in [0.0, 1.0] {
        let y = place((0.0, value)).y;
        painter.hline(rect.x_range(), y, guide);
    }
    painter.line_segment(
        [place((0.0, 0.0)), place((1.0, 1.0))],
        Stroke::new(1.0, c.border),
    );
    if let Easing::Bezier { x1, y1, x2, y2 } = shown {
        let handle = Stroke::new(1.0, c.text_tertiary);
        let pairs = [((0.0, 0.0), (x1, y1)), ((1.0, 1.0), (x2, y2))];
        for ((anchor, control), active) in pairs.into_iter().zip(active) {
            painter.line_segment([place(anchor), place(control)], handle);
            let (radius, ink) = if active {
                (4.5, c.accent)
            } else {
                (3.5, c.text_secondary)
            };
            painter.circle_filled(place(control), radius, ink);
        }
    }
    let line: Vec<Pos2> = points.iter().copied().map(place).collect();
    painter.add(Shape::line(line, Stroke::new(2.0, c.accent)));
    for end in [(0.0, 0.0), (1.0, 1.0)] {
        painter.circle_filled(place(end), 3.0, c.accent);
    }
    out
}

/// The easing section of the selected action `node`.
pub(super) fn easing_section(ui: &mut Ui, bind: &mut Bind<'_>, node: &Node) {
    let Some(easing) = node.data.easing().copied() else {
        return;
    };
    let mut open = bind.state.open.easing;
    let mut picked: Option<Easing> = None;
    let mut dragged = CurveDrag::default();
    let mut fields: Vec<(NumericResponse, Easing)> = Vec::new();
    let mut asked: Vec<CommandId> = Vec::new();
    let can_paste = bind.state.easing_copied;
    section(
        ui,
        "Easing",
        &mut open,
        |ui| {
            // Right to left: paste, then copy.
            let paste_shortcut = CommandId::PasteEasing.shortcut_label().unwrap_or_default();
            let paste = ui
                .add_enabled(
                    can_paste,
                    IconButton::new(icons::CLIPBOARD)
                        .tooltip("Paste easing")
                        .shortcut(&paste_shortcut),
                )
                .on_disabled_hover_text(COPY_EASING_FIRST);
            let copy_shortcut = CommandId::CopyEasing.shortcut_label().unwrap_or_default();
            // Not the glyph of Duplicate action, which is a few rows up.
            let copy = ui.add(
                IconButton::new(icons::BEZIER_CURVE)
                    .tooltip("Copy easing")
                    .shortcut(&copy_shortcut),
            );
            if paste.clicked() {
                asked.push(CommandId::PasteEasing);
            }
            if copy.clicked() {
                asked.push(CommandId::CopyEasing);
            }
        },
        |ui| {
            let mut kind = EasingKind::of(&easing);
            property_row(ui, "Curve", |ui| {
                if Dropdown::new(&mut kind, "Easing", &KINDS)
                    .show(ui)
                    .changed()
                {
                    picked = Some(kind.with(&easing));
                }
            });
            let theme = Theme::of(ui);
            ui.add_space(theme.space.xs);
            dragged = curve_preview(ui, &picked.unwrap_or(easing));
            ui.add_space(theme.space.xs);
            // The fields show a dragged point at once.
            let easing = dragged.moved.unwrap_or(easing);
            if let Some(intensity) = easing.intensity() {
                let mut value = intensity;
                let response = property_row(ui, "Intensity", |ui| {
                    slider_with_value(ui, &mut value, "Intensity", 0.0..=100.0, "")
                });
                fields.push((response, with_intensity(&easing, value)));
            }
            if let Easing::Bezier { x1, y1, x2, y2 } = easing {
                let mut points = [x1, y1, x2, y2];
                let mut responses: Vec<NumericResponse> = Vec::new();
                for (row, label) in ["Point 1", "Point 2"].into_iter().enumerate() {
                    let (mut x, mut y) = (points[row * 2], points[row * 2 + 1]);
                    let (mut x_response, mut y_response) = (None, None);
                    property_row(ui, label, |ui| {
                        pair(
                            ui,
                            |ui| {
                                x_response = Some(
                                    NumericField::new(&mut x, "X")
                                        .label("X")
                                        .range(POINT_X)
                                        .step(0.01)
                                        .decimals(2)
                                        .id_salt(("bezier-x", row))
                                        .show(ui),
                                );
                            },
                            |ui| {
                                y_response = Some(
                                    NumericField::new(&mut y, "Y")
                                        .label("Y")
                                        .range(POINT_Y)
                                        .step(0.01)
                                        .decimals(2)
                                        .id_salt(("bezier-y", row))
                                        .show(ui),
                                );
                            },
                        );
                    });
                    points[row * 2] = x;
                    points[row * 2 + 1] = y;
                    responses.extend(x_response);
                    responses.extend(y_response);
                }
                let [x1, y1, x2, y2] = points;
                let curve = Easing::Bezier { x1, y1, x2, y2 };
                fields.extend(responses.into_iter().map(|response| (response, curve)));
            }
        },
    );
    bind.state.open.easing = open;
    bind.out.commands.extend(asked);
    let id = node.id.clone();
    let edit = |easing: &Easing| {
        vec![Edit::set(
            id.clone(),
            "easing",
            serde_json::to_value(easing).unwrap_or_default(),
        )]
    };
    if let Some(easing) = picked {
        bind.apply("Change easing", &edit(&easing));
    }
    // A whole drag of a control point is one undo step.
    bind.continuous(
        dragged.moved.is_some(),
        dragged.finished,
        "Change easing",
        || {
            dragged
                .moved
                .map(|easing| edit(&easing))
                .unwrap_or_default()
        },
    );
    for (response, easing) in fields {
        bind.field(&response, "Change easing", || edit(&easing));
    }
}

#[cfg(test)]
mod tests {
    use egui::vec2;

    use super::*;

    #[test]
    fn a_curve_runs_from_rest_to_the_end() {
        let points = curve(&Easing::smooth(), 4);
        assert_eq!(points.len(), 5);
        assert_eq!(points[0], (0.0, 0.0));
        assert_eq!(points[4], (1.0, 1.0));
        assert_eq!(points[2].0, 0.5);
        // Smooth is symmetric: halfway in time is halfway there.
        assert!((points[2].1 - 0.5).abs() < 1e-6);
        assert_eq!(curve(&Easing::Linear, 0).len(), 2);
    }

    #[test]
    fn the_drawing_makes_room_for_overshoot() {
        assert_eq!(value_range(&curve(&Easing::Linear, 8)), (0.0, 1.0));
        let (low, high) = value_range(&curve(&Easing::overshoot(), 64));
        assert_eq!(low, 0.0);
        // Overshoot at 50 goes about 12% past the end.
        assert!(high > 1.1 && high < 1.2, "{high}");
        let (low, _) = value_range(&[(0.0, 0.0), (0.3, -0.2), (1.0, 1.0)]);
        assert!(low < -0.2);
    }

    #[test]
    fn points_land_in_the_drawing() {
        let rect = Rect::from_min_size(pos2(10.0, 20.0), vec2(100.0, 50.0));
        assert_eq!(to_screen(rect, (0.0, 1.0), (0.0, 0.0)), pos2(10.0, 70.0));
        assert_eq!(to_screen(rect, (0.0, 1.0), (1.0, 1.0)), pos2(110.0, 20.0));
        assert_eq!(to_screen(rect, (0.0, 1.0), (0.5, 0.5)), pos2(60.0, 45.0));
        // With room for overshoot, 1 sits below the top.
        let top = to_screen(rect, (0.0, 1.25), (1.0, 1.0));
        assert_eq!(top, pos2(110.0, 30.0));
    }

    #[test]
    fn the_pointer_finds_the_point_under_it() {
        let rect = Rect::from_min_size(pos2(10.0, 20.0), vec2(100.0, 50.0));
        for range in [(0.0, 1.0), (-0.4, 1.6)] {
            for point in [(0.0, 0.0), (0.25, 0.1), (1.0, 1.0), (0.5, 1.5)] {
                let (t, v) = from_screen(rect, range, to_screen(rect, range, point));
                assert!((t - point.0).abs() < 1e-4 && (v - point.1).abs() < 1e-4);
            }
        }
        // Beyond the drawing, the values go on.
        let (t, v) = from_screen(rect, (0.0, 1.0), pos2(160.0, -5.0));
        assert!(t > 1.0 && v > 1.0);
    }

    #[test]
    fn a_dragged_control_point_stays_within_what_the_fields_take() {
        assert_eq!(control_point((0.256, 0.104)), (0.26, 0.1));
        assert_eq!(control_point((-0.3, 7.0)), (0.0, 3.0));
        assert_eq!(control_point((1.4, -5.0)), (1.0, -2.0));
    }

    #[test]
    fn the_drawing_of_a_custom_curve_shows_its_control_points() {
        let curve_of = |easing: &Easing| curve(easing, 32);
        let high = Easing::Bezier {
            x1: 0.2,
            y1: 2.5,
            x2: 0.8,
            y2: -1.0,
        };
        let (low, top) = drawn_range(&high, &curve_of(&high));
        assert!(low < -1.0 && top > 2.5, "{low} {top}");
        // Other kinds show their curve only.
        let smooth = Easing::smooth();
        assert_eq!(
            drawn_range(&smooth, &curve_of(&smooth)),
            value_range(&curve_of(&smooth))
        );
    }

    #[test]
    fn switching_kinds_keeps_the_intensity() {
        let strong = Easing::SlowDown { intensity: 80.0 };
        assert_eq!(
            EasingKind::Bounce.with(&strong),
            Easing::Bounce { intensity: 80.0 }
        );
        assert_eq!(EasingKind::Linear.with(&strong), Easing::Linear);
        assert_eq!(
            EasingKind::Smooth.with(&Easing::Linear),
            Easing::Smooth { intensity: 50.0 }
        );
        // A custom curve starts from the shape the easing had.
        let custom = EasingKind::Bezier.with(&Easing::smooth());
        assert_eq!(
            custom.control_points(),
            Easing::smooth().control_points(),
            "same shape"
        );
        for (kind, _) in KINDS {
            assert_eq!(EasingKind::of(&kind.with(&strong)), kind);
        }
        assert_eq!(
            with_intensity(&Easing::elastic(), 140.0),
            Easing::Elastic { intensity: 100.0 }
        );
        assert_eq!(with_intensity(&Easing::Linear, 10.0), Easing::Linear);
    }
}
