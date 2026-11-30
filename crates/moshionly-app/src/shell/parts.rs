//! Small pieces shared by the parts of the shell.

use egui::{Align, Color32, Layout, Rect, Response, Sense, Stroke, Ui, UiBuilder, pos2};

use crate::{
    commands::{CommandId, CommandRegistry},
    theme::Theme,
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
pub fn floating_panel<R>(
    ui: &mut Ui,
    id_salt: &str,
    rect: Rect,
    add: impl FnOnce(&mut Ui) -> R,
) -> R {
    let theme = Theme::of(ui);
    let c = &theme.color;
    paint::shadows(ui.painter(), rect, theme.radius.lg, &theme.shadow.float);
    paint::panel(
        ui.painter(),
        rect,
        theme.radius.lg,
        c.surface,
        Stroke::new(1.0, c.border),
    );
    // The canvas is full-bleed underneath. This catches clicks on empty
    // panel space so they do not deselect or move a scene.
    let _ = ui.interact(
        rect,
        ui.scope_id().with((id_salt, "block")),
        Sense::click_and_drag(),
    );
    panel(ui, id_salt, rect, Color32::TRANSPARENT, add)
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
/// the command is disabled, with the reason when the pointer rests on it.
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
    let shortcut = id.shortcut_label().unwrap_or_default();
    let mut item = MenuItem::new(commands.label(id));
    if let Some(icon) = id.icon() {
        item = item.icon(icon);
    }
    if let Some(checked) = checked {
        item = item.checked(checked);
    }
    if !shortcut.is_empty() {
        item = item.shortcut(&shortcut);
    }
    let response = ui.add_enabled(commands.is_enabled(id), item);
    match commands.disabled_reason(id) {
        Some(reason) => response.on_disabled_hover_text(reason),
        None => response,
    }
}
