//! How bars are drawn.

use egui::{Align2, Color32, Painter, Rect, Stroke, Ui, pos2};

use crate::{
    theme::{Theme, icons},
    widgets::paint,
};

/// How a bar looks right now.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct BarLook {
    /// The bar is selected: a stronger grey and the accent outline.
    pub selected: bool,
    /// The pointer is over the bar.
    pub hovered: bool,
    /// The bar's layer is hidden or locked: drawn faded.
    pub faded: bool,
    /// The bar only shows something and cannot be resized: no grips.
    pub fixed: bool,
}

/// Paints one action bar: a neutral rounded tile, a small icon for the
/// action's type, and the action's name. A selected bar is a step darker
/// grey with a thin accent outline; the fill stays neutral.
pub(super) fn paint_bar(
    ui: &Ui,
    painter: &Painter,
    rect: Rect,
    label: &str,
    icon: Option<&str>,
    look: BarLook,
) {
    let theme = Theme::of(ui);
    let c = &theme.color;
    let fade = |color: Color32| {
        if look.faded {
            color.gamma_multiply(0.45)
        } else {
            color
        }
    };
    let (fill, outline, ink) = if look.selected {
        (c.timeline_bar_selected, c.accent, c.text)
    } else if look.hovered {
        (c.timeline_bar, c.text_tertiary, c.text)
    } else {
        (c.timeline_bar, c.timeline_bar_border, c.text)
    };
    paint::panel(
        painter,
        rect,
        theme.radius.sm,
        fade(fill),
        Stroke::new(1.0, fade(outline)),
    );

    // Grip marks, where there is room for them.
    let grip_inset = 5.0;
    let grips = rect.width() >= 28.0 && !look.fixed;
    if grips {
        let grip_ink = fade(if look.selected {
            c.text_secondary
        } else {
            c.timeline_bar_border
        });
        for x in [rect.left() + grip_inset, rect.right() - grip_inset] {
            painter.vline(
                x.floor() + 0.5,
                rect.y_range().shrink(6.0),
                Stroke::new(1.5, grip_ink),
            );
        }
    }

    // The type's icon, then the name when the bar is long enough.
    let mut pad = if grips { grip_inset + 6.0 } else { 6.0 };
    if let Some(icon) = icon {
        let at = pos2(rect.left() + pad + 6.0, rect.center().y);
        icons::paint(painter, at, icon, 12.0, fade(ink));
        pad += 16.0;
    }
    let text_rect = Rect::from_min_max(
        pos2(rect.left() + pad, rect.top()),
        pos2(rect.right() - pad, rect.bottom()),
    );
    if text_rect.width() >= 24.0 {
        let galley = paint::elided(
            ui,
            label,
            theme.small_medium(),
            fade(ink),
            text_rect.width(),
        );
        // A name cut down to its ellipsis says nothing.
        if galley.size().x >= 16.0 {
            let pos = Align2::LEFT_CENTER
                .align_size_within_rect(galley.size(), text_rect)
                .min;
            painter.galley(paint::snap(pos), galley, fade(ink));
        }
    }
}

/// Paints a later play of a repeating action: a faint copy of its bar,
/// with an arrow back when the play runs backwards.
pub(super) fn paint_replay(ui: &Ui, painter: &Painter, rect: Rect, look: BarLook, backwards: bool) {
    let theme = Theme::of(ui);
    let c = &theme.color;
    let faint = |color: Color32| color.gamma_multiply(if look.faded { 0.2 } else { 0.5 });
    let (fill, outline) = if look.selected {
        (c.timeline_bar_selected, c.accent)
    } else {
        (c.timeline_bar, c.timeline_bar_border)
    };
    paint::panel(
        painter,
        rect,
        theme.radius.sm,
        faint(fill),
        Stroke::new(1.0, faint(outline)),
    );
    if backwards && rect.width() >= 20.0 {
        icons::paint(
            painter,
            rect.center(),
            icons::ARROW_LEFT,
            11.0,
            faint(c.text),
        );
    }
}

/// Paints the summary bar of a layer row: a quiet neutral span from the
/// first start to the last end of the layer's actions. Selected, it is a
/// stronger grey with a darker outline, and never the accent.
pub(super) fn paint_summary(ui: &Ui, painter: &Painter, rect: Rect, look: BarLook) {
    let theme = Theme::of(ui);
    let c = &theme.color;
    let fade = if look.faded { 0.45 } else { 1.0 };
    let (fill, outline) = if look.selected {
        (c.timeline_bar_selected, c.text_tertiary)
    } else if look.hovered {
        (c.timeline_bar, c.text_tertiary)
    } else {
        (c.timeline_bar, c.timeline_bar_border)
    };
    // Slimmer than an action bar, so the two kinds of row read differently.
    let slim = rect.shrink2(egui::vec2(0.0, 5.0));
    paint::panel(
        painter,
        slim,
        slim.height() / 2.0,
        fill.gamma_multiply(fade),
        Stroke::new(1.0, outline.gamma_multiply(fade)),
    );
}
