//! Segmented control and tabs: pick one of a few options shown side by side.

use egui::{Align2, Color32, Rect, Response, Role, Sense, Stroke, Ui, Vec2, WidgetInfo, pos2};

use super::{paint, tooltip};
use crate::theme::{Theme, icons};

/// One option of a segmented control: its label and, when the control is
/// to show them, an icon, a tooltip and the shortcut the tooltip names.
#[derive(Clone, Copy, Debug)]
pub struct Segment<'a, T> {
    /// What choosing this option sets.
    pub value: T,
    /// The option's name.
    pub label: &'a str,
    /// An icon shown before the label.
    pub icon: Option<&'a str>,
    /// What the option does, shown when the pointer rests on it.
    pub tooltip: Option<&'a str>,
    /// The key that chooses the option, shown in its tooltip.
    pub shortcut: Option<&'a str>,
}

impl<'a, T> Segment<'a, T> {
    /// An option that sets `value` and is called `label`.
    pub fn new(value: T, label: &'a str) -> Self {
        Self {
            value,
            label,
            icon: None,
            tooltip: None,
            shortcut: None,
        }
    }

    /// Shows `icon` before the label.
    pub fn icon(mut self, icon: &'a str) -> Self {
        self.icon = Some(icon);
        self
    }

    /// Says what the option does when the pointer rests on it. When the
    /// control is too narrow for the labels, the tooltip is the name.
    pub fn tooltip(mut self, tooltip: &'a str) -> Self {
        self.tooltip = Some(tooltip);
        self
    }

    /// Names the key that chooses the option in its tooltip.
    pub fn shortcut(mut self, shortcut: &'a str) -> Self {
        self.shortcut = Some(shortcut);
        self
    }
}

/// The room an icon takes in an option, and the gap after it.
const ICON_SIZE: f32 = 14.0;
const ICON_GAP: f32 = 4.0;
/// The least room kept either side of what an option shows.
const CELL_PAD: f32 = 4.0;

/// A segmented control: a grey well with one raised tile on the chosen option.
///
/// Options share the available width equally. Used for the Design / Animate
/// switch of the inspector. Returns a response whose `changed()` is true when
/// the user picked a different option.
pub fn segmented<T: PartialEq + Copy>(
    ui: &mut Ui,
    value: &mut T,
    options: &[(T, &str)],
) -> Response {
    segmented_mixed(ui, value, options, false)
}

/// A [`segmented`] control that can say the layers being edited differ
/// (`mixed`): then no option is raised, and choosing any sets it for all.
pub fn segmented_mixed<T: PartialEq + Copy>(
    ui: &mut Ui,
    value: &mut T,
    options: &[(T, &str)],
    mixed: bool,
) -> Response {
    let segments: Vec<Segment<'_, T>> = options
        .iter()
        .map(|(option, label)| Segment::new(*option, label))
        .collect();
    segmented_segments(ui, value, &segments, mixed)
}

/// A [`segmented`] control whose options can carry an icon, a tooltip and
/// a shortcut. Options with an icon show it before the label; when the
/// control is too narrow for every icon and label, it shows the icons
/// alone and the tooltips carry the names.
pub fn segmented_segments<T: PartialEq + Copy>(
    ui: &mut Ui,
    value: &mut T,
    options: &[Segment<'_, T>],
    mixed: bool,
) -> Response {
    let theme = Theme::of(ui);
    let c = &theme.color;
    let height = theme.size.control + 4.0;
    let (rect, mut response) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), height), Sense::hover());
    if options.is_empty() {
        return response;
    }

    ui.painter()
        .rect_filled(rect, theme.radius.sm + 1.0, c.well);
    let inner = rect.shrink(2.0);
    let width = inner.width() / options.len() as f32;
    let icons_only = icons_only(ui, options, width);
    for (index, option) in options.iter().enumerate() {
        let cell = Rect::from_min_size(
            inner.min + Vec2::new(width * index as f32, 0.0),
            Vec2::new(width, inner.height()),
        );
        let cell_response = ui.interact(cell, response.id.with(index), Sense::click());
        let selected = !mixed && *value == option.value;
        cell_response
            .widget_info(|| WidgetInfo::selected(Role::RadioButton, true, selected, option.label));
        if selected {
            paint::shadows(
                ui.painter(),
                cell,
                theme.radius.sm,
                &theme.shadow.float[..1],
            );
            paint::panel(
                ui.painter(),
                cell,
                theme.radius.sm,
                if theme.dark { c.well_pressed } else { c.raised },
                Stroke::NONE,
            );
        }
        if cell_response.has_focus() {
            paint::focus_ring_inset(ui.painter(), cell, theme.radius.sm, c.focus_ring);
        }
        let (font, ink) = if selected {
            (theme.body_medium(), c.text)
        } else if cell_response.hovered() {
            (theme.body(), c.text)
        } else {
            (theme.body(), c.text_secondary)
        };
        match option.icon {
            Some(icon) if icons_only => {
                icons::paint(ui.painter(), cell.center(), icon, theme.size.icon, ink);
            }
            Some(icon) => {
                let label = paint::line(ui, option.label, font, ink);
                let content = ICON_SIZE + ICON_GAP + label.size().x;
                let left = cell.center().x - content / 2.0;
                icons::paint(
                    ui.painter(),
                    pos2(left + ICON_SIZE / 2.0, cell.center().y),
                    icon,
                    ICON_SIZE,
                    ink,
                );
                let text_cell = Rect::from_min_max(
                    pos2(left + ICON_SIZE + ICON_GAP, cell.top()),
                    pos2(cell.right(), cell.bottom()),
                );
                paint::galley_in(ui.painter(), text_cell, Align2::LEFT_CENTER, label);
            }
            None => paint::text_in(ui, cell, Align2::CENTER_CENTER, option.label, font, ink),
        }
        if cell_response.clicked() && !selected {
            *value = option.value;
            response.mark_changed();
        }
        // With the labels hidden, the tooltip names the option.
        let text = if icons_only {
            Some(option.label)
        } else {
            option.tooltip
        };
        if let Some(text) = text {
            tooltip(cell_response, text, option.shortcut);
        }
    }
    response
}

/// Whether the options, which all have icons, are shown as icons alone
/// because an icon and its label do not fit in a cell `width` wide.
fn icons_only<T>(ui: &Ui, options: &[Segment<'_, T>], width: f32) -> bool {
    if options.iter().any(|option| option.icon.is_none()) {
        return false;
    }
    let theme = Theme::of(ui);
    let widest = options
        .iter()
        .map(|option| {
            paint::line(ui, option.label, theme.body_medium(), Color32::PLACEHOLDER)
                .size()
                .x
        })
        .fold(0.0, f32::max);
    ICON_SIZE + ICON_GAP + widest + 2.0 * CELL_PAD > width
}

/// A row of text tabs: the chosen one in full-strength text with an accent
/// underline, the others quiet. Tabs are as wide as their labels.
///
/// Returns a response whose `changed()` is true when the user switched tab.
pub fn tabs<T: PartialEq + Copy>(ui: &mut Ui, value: &mut T, options: &[(T, &str)]) -> Response {
    let theme = Theme::of(ui);
    let c = &theme.color;
    let height = theme.size.section_header;
    let gap = theme.space.xl;

    let galleys: Vec<_> = options
        .iter()
        .map(|(option, label)| {
            let font = if *value == *option {
                theme.body_strong()
            } else {
                theme.body()
            };
            paint::line(ui, label, font, Color32::PLACEHOLDER)
        })
        .collect();
    let total: f32 = galleys.iter().map(|g| g.size().x).sum::<f32>()
        + gap * options.len().saturating_sub(1) as f32;

    let (rect, mut response) = ui.allocate_exact_size(Vec2::new(total, height), Sense::hover());
    let mut x = rect.left();
    for (index, ((option, label), galley)) in options.iter().zip(galleys).enumerate() {
        let width = galley.size().x;
        let cell = Rect::from_min_size(egui::pos2(x, rect.top()), Vec2::new(width, height));
        let cell_response = ui.interact(
            cell.expand2(Vec2::new(gap / 2.0, 0.0)),
            response.id.with(index),
            Sense::click(),
        );
        let selected = *value == *option;
        cell_response
            .widget_info(|| egui::WidgetInfo::selected(egui::Role::Tab, true, selected, *label));
        let ink = if selected || cell_response.hovered() {
            c.text
        } else {
            c.text_secondary
        };
        let pos = Align2::LEFT_CENTER
            .align_size_within_rect(galley.size(), cell)
            .min;
        ui.painter().galley(paint::snap(pos), galley, ink);
        if selected {
            let y = cell.bottom() - 1.0;
            ui.painter()
                .hline(cell.x_range(), y, Stroke::new(2.0, c.accent));
        }
        if cell_response.clicked() && !selected {
            *value = *option;
            response.mark_changed();
        }
        x += width + gap;
    }
    response
}
