//! Small pieces shared by the parts of the shell.

use egui::{
    Align, Color32, Context, LayerId, Layout, Rect, Response, Sense, Shape, Stroke, StrokeKind, Ui,
    UiBuilder, epaint::ClippedShape, layers::ShapeIdx, pos2, vec2,
};

use crate::{
    commands::{CommandId, CommandRegistry},
    theme::{Theme, corner},
    widgets::{MenuItem, paint},
};

/// Fills `rect` and runs `add` in a child that is laid out top to bottom,
/// clipped to the rectangle, with no gaps between items.
pub fn panel<R>(
    ui: &mut Ui,
    id_salt: &str,
    rect: Rect,
    fill: Color32,
    add: impl FnOnce(&mut Ui) -> R,
) -> R {
    ui.painter().rect_filled(rect, 0.0, fill);
    let mut child = ui.new_child(
        UiBuilder::new()
            .id_salt(id_salt)
            .max_rect(rect)
            .layout(Layout::top_down(Align::Min)),
    );
    child.set_clip_rect(rect.intersect(ui.clip_rect()));
    child.spacing_mut().item_spacing.y = 0.0;
    add(&mut child)
}

/// A panel floating over the canvas: rounded, with a shadow and a hairline.
/// What `add` draws stays inside the rounded corners, and the hairline is
/// drawn over it.
pub fn floating_panel<R>(
    ui: &mut Ui,
    id_salt: &str,
    rect: Rect,
    add: impl FnOnce(&mut Ui) -> R,
) -> R {
    let theme = Theme::of(ui);
    let c = &theme.color;
    let radius = theme.radius.lg;
    paint::shadows(ui.painter(), rect, radius, &theme.shadow.float);
    paint::panel(ui.painter(), rect, radius, c.surface, Stroke::NONE);
    // The canvas is full-bleed underneath. This catches clicks on empty
    // panel space so they do not deselect or move a scene.
    let _ = ui.interact(
        rect,
        ui.scope_id().with((id_salt, "block")),
        Sense::click_and_drag(),
    );
    let layer = ui.layer_id();
    let start = ui
        .ctx()
        .graphics(|g| g.get(layer).map_or(0, |list| list.next_idx().0));
    let inner = panel(ui, id_salt, rect, Color32::TRANSPARENT, add);
    keep_inside_corners(ui.ctx(), layer, start, rect, radius);
    ui.painter().rect_stroke(
        rect,
        corner(radius),
        Stroke::new(1.0, c.border),
        StrokeKind::Inside,
    );
    inner
}

/// Keeps the shapes painted on `layer` from index `start` on inside the
/// rounded corners of `rect`. Clipping can only be to rectangles, so a shape
/// that reaches into a corner is drawn once in each of the
/// [`rounded_pieces`] it touches, in its own place in the list, so that
/// what is drawn over what stays the same.
fn keep_inside_corners(ctx: &Context, layer: LayerId, start: usize, rect: Rect, radius: f32) {
    let pieces = rounded_pieces(rect, radius);
    let r = radius.min(rect.width() / 2.0).min(rect.height() / 2.0);
    // A shape that fits across the middle or down between the corners is
    // left as it is.
    let across = rect.shrink2(vec2(0.0, r));
    let down = rect.shrink2(vec2(r, 0.0));
    ctx.graphics_mut(|graphics| {
        let list = graphics.entry(layer);
        let end = list.next_idx().0;
        let mut kept = Vec::with_capacity(end.saturating_sub(start));
        for index in start..end {
            list.mutate_shape(ShapeIdx(index), |slot| {
                let clipped =
                    std::mem::replace(slot, ClippedShape::new(Rect::NOTHING, Shape::Noop));
                let reach = clipped
                    .shape
                    .visual_bounding_rect()
                    .intersect(clipped.clip_rect);
                if !reach.is_positive() || across.contains_rect(reach) || down.contains_rect(reach)
                {
                    kept.push(clipped);
                    return;
                }
                for piece in &pieces {
                    let clip = clipped.clip_rect.intersect(*piece);
                    if clip.intersect(reach).is_positive() {
                        kept.push(ClippedShape {
                            clip_rect: clip,
                            ..clipped.clone()
                        });
                    }
                }
            });
        }
        // Back in order: the slots first, then what did not fit after them.
        let mut kept = kept.into_iter();
        for index in start..end {
            let shape = kept
                .next()
                .unwrap_or_else(|| ClippedShape::new(Rect::NOTHING, Shape::Noop));
            list.mutate_shape(ShapeIdx(index), |slot| *slot = shape);
        }
        for shape in kept {
            let index = list.add(Rect::NOTHING, Shape::Noop);
            list.mutate_shape(index, |slot| *slot = shape);
        }
    });
}

/// Rectangles that together fill `rect` with its corners rounded by
/// `radius`, without overlapping and without reaching outside the curves:
/// the middle, the bands between the corners, and each corner in strips half
/// a point high (a pixel on a Retina screen), each as wide as the curve
/// allows all along it.
fn rounded_pieces(rect: Rect, radius: f32) -> Vec<Rect> {
    const STRIP: f32 = 0.5;
    let r = radius
        .min(rect.width() / 2.0)
        .min(rect.height() / 2.0)
        .max(0.0);
    let (left, top, right, bottom) = (rect.left(), rect.top(), rect.right(), rect.bottom());
    let mut pieces = vec![
        Rect::from_min_max(pos2(left, top + r), pos2(right, bottom - r)),
        Rect::from_min_max(pos2(left + r, top), pos2(right - r, top + r)),
        Rect::from_min_max(pos2(left + r, bottom - r), pos2(right - r, bottom)),
    ];
    let mut near = 0.0;
    while near < r {
        let far = (near + STRIP).min(r);
        let width = (r * r - far * far).max(0.0).sqrt();
        for (x0, x1) in [(left + r - width, left + r), (right - r, right - r + width)] {
            pieces.push(Rect::from_min_max(
                pos2(x0, top + r - far),
                pos2(x1, top + r - near),
            ));
            pieces.push(Rect::from_min_max(
                pos2(x0, bottom - r + near),
                pos2(x1, bottom - r + far),
            ));
        }
        near = far;
    }
    pieces.retain(|piece| piece.is_positive());
    pieces
}

/// Which side of a rectangle a hairline is drawn on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edge {
    /// The first row of the rectangle.
    Top,
    /// The last row.
    Bottom,
    /// The first column.
    Left,
    /// The last column.
    Right,
}

/// Paints a one-point border line just inside one edge of `rect`.
///
/// The line is a filled strip rather than a stroke, so it lands on whole
/// pixels at every scale.
pub fn edge_line(ui: &Ui, rect: Rect, edge: Edge) {
    let color = Theme::of(ui).color.border;
    let strip = match edge {
        Edge::Top => Rect::from_min_max(rect.min, pos2(rect.right(), rect.top() + 1.0)),
        Edge::Bottom => Rect::from_min_max(pos2(rect.left(), rect.bottom() - 1.0), rect.max),
        Edge::Left => Rect::from_min_max(rect.min, pos2(rect.left() + 1.0, rect.bottom())),
        Edge::Right => Rect::from_min_max(pos2(rect.right() - 1.0, rect.top()), rect.max),
    };
    ui.painter().rect_filled(strip, 0.0, color);
}

/// One menu line for a command, with its icon and shortcut, greyed out when
/// the command is disabled, with the reason when the pointer rests on it,
/// or the command's hint (see [`CommandRegistry::hint`]) while it can run.
/// `checked` makes it a checkable item. Returns true when it was clicked.
pub fn command_item(
    ui: &mut Ui,
    id: CommandId,
    commands: &CommandRegistry,
    checked: Option<bool>,
) -> bool {
    command_row(ui, id, commands, checked).clicked()
}

/// [`command_item`], handing back the row's response, for a tooltip of its
/// own.
pub fn command_row(
    ui: &mut Ui,
    id: CommandId,
    commands: &CommandRegistry,
    checked: Option<bool>,
) -> Response {
    command_entry(ui, id, commands, checked, None, false)
}

/// [`command_row`] for a list that is walked with the arrow keys:
/// `highlighted` draws the line as if the pointer were on it.
pub fn command_row_lit(
    ui: &mut Ui,
    id: CommandId,
    commands: &CommandRegistry,
    checked: Option<bool>,
    highlighted: bool,
) -> Response {
    let label = commands.label(id);
    let response = command_line(
        ui,
        id,
        label,
        Look {
            checked,
            danger: false,
            highlighted,
        },
        commands.is_enabled(id),
    );
    explained(response, id, commands)
}

/// [`command_row`] under another `label` than the command's own (when
/// there is one), because the menu says more about what it works on than
/// the command's name does, such as "Delete scene" for Delete. `danger`
/// colours the line as destructive.
pub fn command_entry(
    ui: &mut Ui,
    id: CommandId,
    commands: &CommandRegistry,
    checked: Option<bool>,
    label: Option<&str>,
    danger: bool,
) -> Response {
    let label = label.unwrap_or_else(|| commands.label(id));
    let look = Look {
        checked,
        danger,
        highlighted: false,
    };
    let response = command_line(ui, id, label, look, commands.is_enabled(id));
    explained(response, id, commands)
}

/// `response`, the line of `id`, with the reason it is greyed out as its
/// tooltip, or the command's hint while it can run.
fn explained(response: Response, id: CommandId, commands: &CommandRegistry) -> Response {
    match (commands.disabled_reason(id), commands.hint(id)) {
        (Some(reason), _) => response.on_disabled_hover_text(reason),
        (None, Some(hint)) if commands.is_enabled(id) => response.on_hover_text(hint),
        _ => response,
    }
}

/// A line of a menu for a command that cannot run where the menu is, for a
/// reason of the menu's own: greyed out under `label`, saying `reason` when
/// the pointer rests on it. The command itself may be enabled elsewhere.
pub fn command_entry_blocked(ui: &mut Ui, id: CommandId, label: &str, reason: &str) -> Response {
    command_line(ui, id, label, Look::default(), false).on_disabled_hover_text(reason)
}

/// How a line of a menu looks besides its words.
#[derive(Clone, Copy, Default)]
struct Look {
    /// A check mark for a switch that is on, or none for a switch that is
    /// off; `None` for a line that is not a switch.
    checked: Option<bool>,
    /// Coloured as destructive.
    danger: bool,
    /// Drawn as if the pointer were on it.
    highlighted: bool,
}

/// The line of `id` in a menu, with its icon and shortcut.
fn command_line(ui: &mut Ui, id: CommandId, label: &str, look: Look, enabled: bool) -> Response {
    let shortcut = id.shortcut_label().unwrap_or_default();
    let mut item = MenuItem::new(label)
        .danger(look.danger)
        .highlighted(look.highlighted);
    if let Some(icon) = id.icon() {
        item = item.icon(icon);
    }
    if let Some(checked) = look.checked {
        item = item.checked(checked);
    }
    if !shortcut.is_empty() {
        item = item.shortcut(&shortcut);
    }
    ui.add_enabled(enabled, item)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Whether `point` is inside `rect` with its corners rounded by `r`.
    fn inside_rounded(rect: Rect, r: f32, point: egui::Pos2) -> bool {
        let inner = rect.shrink(r);
        let nearest = pos2(
            point.x.clamp(inner.left(), inner.right()),
            point.y.clamp(inner.top(), inner.bottom()),
        );
        point.distance(nearest) <= r + 0.001
    }

    #[test]
    fn the_rounded_pieces_fill_the_rounded_shape_and_nothing_else() {
        for (rect, r) in [
            (
                Rect::from_min_size(pos2(12.0, 600.0), vec2(1416.0, 248.0)),
                13.0_f32,
            ),
            (Rect::from_min_size(pos2(0.0, 0.0), vec2(20.0, 10.0)), 13.0),
            (Rect::from_min_size(pos2(5.0, 5.0), vec2(100.0, 100.0)), 0.0),
        ] {
            let r = r.min(rect.width() / 2.0).min(rect.height() / 2.0);
            let pieces = rounded_pieces(rect, r);
            for (i, a) in pieces.iter().enumerate() {
                for corner in [
                    a.left_top(),
                    a.right_top(),
                    a.left_bottom(),
                    a.right_bottom(),
                ] {
                    assert!(
                        inside_rounded(rect, r, corner),
                        "{a:?} reaches out of the curve"
                    );
                }
                for b in &pieces[i + 1..] {
                    assert!(!a.intersect(*b).is_positive(), "{a:?} overlaps {b:?}");
                }
            }
            let area: f32 = pieces.iter().map(|p| p.area()).sum();
            let rounded = rect.area() - (4.0 - std::f32::consts::PI) * r * r;
            assert!(area <= rounded + 0.01, "{area} > {rounded}");
            assert!(
                area >= rounded - 4.0 * r * 0.5,
                "{area} leaves gaps in {rounded}"
            );
        }
    }

    #[test]
    fn what_a_floating_panel_draws_stays_inside_its_rounded_corners() {
        let ctx = Context::default();
        crate::theme::install(&ctx);
        let rect = Rect::from_min_size(pos2(40.0, 40.0), vec2(300.0, 200.0));
        let fill = Color32::from_rgb(1, 2, 3);
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            floating_panel(ui, "test", rect, |ui| {
                ui.painter().rect_filled(rect, 0.0, fill);
            });
        });
        output.textures_delta.clear();
        let fills: Vec<Rect> = output
            .shapes
            .iter()
            .filter(|clipped| matches!(&clipped.shape, Shape::Rect(r) if r.fill == fill))
            .map(|clipped| clipped.clip_rect.intersect(rect))
            .collect();
        assert!(fills.len() > 3, "the fill was split over the pieces");
        let r = Theme::light().radius.lg;
        for clip in &fills {
            for corner in [
                clip.left_top(),
                clip.right_top(),
                clip.left_bottom(),
                clip.right_bottom(),
            ] {
                assert!(
                    inside_rounded(rect, r, corner),
                    "{clip:?} pokes out of a corner"
                );
            }
        }
        // The middle and the edges between the corners are still covered.
        for point in [
            rect.center(),
            rect.center_top() + vec2(0.0, 0.5),
            rect.left_center(),
        ] {
            assert!(fills.iter().any(|clip| clip.contains(point)), "{point:?}");
        }
    }
}
