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
/// The least width of an option that shows its icon alone: roomy enough to
/// hit, and more than the icon and its padding need.
const ICON_CELL_MIN: f32 = 32.0;
/// The grey well's padding all round the cells.
const WELL_PAD: f32 = 2.0;

/// What a control whose options have icons shows when it is too narrow for
/// every icon with its label.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum WhenNarrow {
    /// Every option shows its icon alone, and its tooltip names it.
    #[default]
    AllIcons,
    /// The chosen option keeps its icon and its label, so that the control
    /// never loses all its words, and the others show their icons alone.
    /// When even the chosen label cannot fit next to the other icons, the
    /// chosen option goes icon-only too: text is never cut off.
    KeepChosenLabel,
}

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
    segmented_segments_with(ui, value, options, mixed, WhenNarrow::AllIcons)
}

/// [`segmented_segments`] with a choice of what to show when the control is
/// too narrow for every icon and label: see [`WhenNarrow`]. Options without
/// icons always show their labels.
///
/// Whatever is shown, every option is named for the keyboard and screen
/// readers, and an option that shows its icon alone names itself in its
/// tooltip, with its shortcut.
pub fn segmented_segments_with<T: PartialEq + Copy>(
    ui: &mut Ui,
    value: &mut T,
    options: &[Segment<'_, T>],
    mixed: bool,
    when_narrow: WhenNarrow,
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
    let inner = rect.shrink(WELL_PAD);
    let chosen = if mixed {
        None
    } else {
        options.iter().position(|option| *value == option.value)
    };
    let plan = share(ui, options, chosen, inner.width(), when_narrow);
    let mut left = inner.left();
    for (index, option) in options.iter().enumerate() {
        let width = plan.widths[index];
        let show_label = plan.labels[index];
        let cell = Rect::from_min_size(pos2(left, inner.top()), Vec2::new(width, inner.height()));
        left += width;
        let cell_response = ui.interact(cell, response.id.with(index), Sense::click());
        let selected = chosen == Some(index);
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
            Some(icon) if !show_label => {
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
        // With the label hidden, the tooltip names the option.
        let text = if show_label || option.icon.is_none() {
            option.tooltip
        } else {
            Some(option.label)
        };
        if let Some(text) = text {
            tooltip(cell_response, text, option.shortcut);
        }
    }
    response
}

/// How a control shares its width among its options: each option's width,
/// and whether it shows its label.
#[derive(Clone, Debug, PartialEq)]
struct Shares {
    widths: Vec<f32>,
    labels: Vec<bool>,
}

/// What an option with an icon needs to show the icon and a label
/// `label_width` wide.
fn need_for(label_width: f32) -> f32 {
    ICON_SIZE + ICON_GAP + label_width + 2.0 * CELL_PAD
}

/// Shares `total` among the options, given what each needs to show its icon
/// and label (`needs`, none for an option without an icon).
///
/// With room for the widest option in every equal cell, every label shows.
/// Otherwise `when_narrow` decides: all icons alone in equal cells, or the
/// chosen option keeps its label in a cell as wide as it needs (at least an
/// equal share) and the others share what is left, as icons alone. When
/// that leaves the others less than [`ICON_CELL_MIN`] each, the chosen one
/// goes icon-only too.
fn divide(
    needs: &[Option<f32>],
    chosen: Option<usize>,
    total: f32,
    when_narrow: WhenNarrow,
) -> Shares {
    let count = needs.len();
    let equal = total / count as f32;
    let equal_shares = |labels: bool| Shares {
        widths: vec![equal; count],
        labels: vec![labels; count],
    };
    // Options without an icon are text: they always have their label.
    if needs.iter().any(Option::is_none) {
        return equal_shares(true);
    }
    let needs: Vec<f32> = needs.iter().flatten().copied().collect();
    if needs.iter().all(|need| *need <= equal) {
        return equal_shares(true);
    }
    let Some(chosen) = chosen.filter(|_| when_narrow == WhenNarrow::KeepChosenLabel) else {
        return equal_shares(false);
    };
    let wide = needs[chosen].max(equal);
    let others = (total - wide) / (count - 1).max(1) as f32;
    if count < 2 || others < ICON_CELL_MIN {
        return equal_shares(false);
    }
    let mut shares = Shares {
        widths: vec![others; count],
        labels: vec![false; count],
    };
    shares.widths[chosen] = wide;
    shares.labels[chosen] = true;
    shares
}

/// [`divide`] for `options`, measuring their labels at the weight of the
/// chosen one.
fn share<T>(
    ui: &Ui,
    options: &[Segment<'_, T>],
    chosen: Option<usize>,
    total: f32,
    when_narrow: WhenNarrow,
) -> Shares {
    divide(&option_needs(ui, options), chosen, total, when_narrow)
}

/// What each option needs to show its icon and label; none for an option
/// without an icon.
fn option_needs<T>(ui: &Ui, options: &[Segment<'_, T>]) -> Vec<Option<f32>> {
    let theme = Theme::of(ui);
    options
        .iter()
        .map(|option| {
            option.icon?;
            let label = paint::line(ui, option.label, theme.body_medium(), Color32::PLACEHOLDER);
            Some(need_for(label.size().x))
        })
        .collect()
}

/// The least width of a control with these options in which every option
/// shows its icon and its label: the cells are equal, so it is the widest
/// option's need for each of them, and the well's padding round them.
pub fn width_for_all_labels<T>(ui: &Ui, options: &[Segment<'_, T>]) -> f32 {
    let widest = option_needs(ui, options)
        .into_iter()
        .flatten()
        .fold(0.0, f32::max);
    widest * options.len() as f32 + 2.0 * WELL_PAD
}

/// A row of text tabs: the chosen one in full-strength text with an
/// underline of the same colour, the others quiet. Tabs are as wide as their labels.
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
                .hline(cell.x_range(), y, Stroke::new(2.0, c.text));
        }
        if cell_response.clicked() && !selected {
            *value = *option;
            response.mark_changed();
        }
        x += width + gap;
    }
    response
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Design, Animate and Vibe, as the right panel has them: the middle
    /// label is the longest, the last the shortest.
    fn needs_of_three() -> Vec<Option<f32>> {
        [40.0, 46.0, 26.0]
            .map(|label| Some(need_for(label)))
            .to_vec()
    }

    fn total_of(shares: &Shares) -> f32 {
        shares.widths.iter().sum()
    }

    #[test]
    fn with_room_every_label_shows_in_equal_cells() {
        let needs = needs_of_three();
        let widest = need_for(46.0);
        for when in [WhenNarrow::AllIcons, WhenNarrow::KeepChosenLabel] {
            for chosen in [Some(0), Some(1), Some(2), None] {
                let shares = divide(&needs, chosen, 3.0 * widest, when);
                assert_eq!(shares.labels, [true; 3], "{when:?} {chosen:?}");
                assert_eq!(shares.widths, [widest; 3]);
            }
        }
    }

    #[test]
    fn narrow_the_chosen_label_stays_and_follows_the_choice() {
        let needs = needs_of_three();
        let total = 3.0 * need_for(46.0) - 1.0;
        for chosen in 0..3 {
            let shares = divide(&needs, Some(chosen), total, WhenNarrow::KeepChosenLabel);
            let want: Vec<bool> = (0..3).map(|i| i == chosen).collect();
            assert_eq!(shares.labels, want, "chosen {chosen}");
            assert!((total_of(&shares) - total).abs() < 0.01, "{shares:?}");
            // The chosen cell holds its icon and label.
            assert!(shares.widths[chosen] >= need_for([40.0, 46.0, 26.0][chosen]));
            // The others are as wide as each other, and no narrower than
            // an icon needs.
            let others: Vec<f32> = (0..3)
                .filter(|i| *i != chosen)
                .map(|i| shares.widths[i])
                .collect();
            assert_eq!(others[0], others[1]);
            assert!(others[0] >= ICON_CELL_MIN, "{shares:?}");
        }
    }

    #[test]
    fn narrow_a_control_that_drops_all_labels_drops_the_chosen_one_too() {
        let needs = needs_of_three();
        let total = 3.0 * need_for(46.0) - 1.0;
        for chosen in [Some(0), Some(1), None] {
            let shares = divide(&needs, chosen, total, WhenNarrow::AllIcons);
            assert_eq!(shares.labels, [false; 3]);
            assert_eq!(shares.widths, [total / 3.0; 3]);
        }
    }

    #[test]
    fn when_the_chosen_label_cannot_fit_beside_the_other_icons_nothing_is_cut() {
        let needs = needs_of_three();
        // Room for the chosen label, but less than an icon cell each for
        // the others.
        let total = need_for(46.0) + 2.0 * ICON_CELL_MIN - 1.0;
        let shares = divide(&needs, Some(1), total, WhenNarrow::KeepChosenLabel);
        assert_eq!(shares.labels, [false; 3]);
        assert_eq!(shares.widths, [total / 3.0; 3]);
        // Just enough: the label is back.
        let total = need_for(46.0) + 2.0 * ICON_CELL_MIN;
        let shares = divide(&needs, Some(1), total, WhenNarrow::KeepChosenLabel);
        assert_eq!(shares.labels, [false, true, false]);
        // Nothing at all: no negative or odd widths.
        for total in [0.0, 1.0, 20.0] {
            let shares = divide(&needs, Some(1), total, WhenNarrow::KeepChosenLabel);
            assert!(shares.widths.iter().all(|w| w.is_finite() && *w >= 0.0));
            assert_eq!(shares.labels, [false; 3]);
        }
    }

    #[test]
    fn a_short_chosen_label_does_not_take_more_than_an_equal_share() {
        // Vibe's label is short: in a cell a third of the control it fits
        // at once, so the cells stay equal and only its label shows.
        let needs = needs_of_three();
        let total = 3.0 * need_for(26.0) + 6.0;
        let shares = divide(&needs, Some(2), total, WhenNarrow::KeepChosenLabel);
        assert_eq!(shares.labels, [false, false, true]);
        assert_eq!(shares.widths, [total / 3.0; 3]);
    }

    #[test]
    fn nothing_changes_for_a_mixed_choice_or_for_options_without_icons() {
        let needs = needs_of_three();
        let total = 3.0 * need_for(46.0) - 1.0;
        // No option is chosen: there is no label to keep.
        let shares_mixed = divide(&needs, None, total, WhenNarrow::KeepChosenLabel);
        assert_eq!(shares_mixed.labels, [false; 3]);
        // Plain text options have nothing to drop, however narrow.
        let plain = [None, None];
        for when in [WhenNarrow::AllIcons, WhenNarrow::KeepChosenLabel] {
            let shares = divide(&plain, Some(0), 10.0, when);
            assert_eq!(shares.labels, [true, true]);
            assert_eq!(shares.widths, [5.0, 5.0]);
        }
    }
}
