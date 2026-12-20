//! An on and off switch.

use egui::{Color32, Rect, Sense, Ui, pos2};

use super::tooltip::tooltip;
use crate::theme::{Theme, Tone};

/// An on and off switch drawn in `rect`, named `name` for screen readers and
/// its tooltip. Returns true on the frame it was flipped; `on` is flipped
/// already then.
///
/// On is a solid neutral grey and off a stronger border colour: the accent
/// is not for state.
pub fn switch(ui: &mut Ui, rect: Rect, on: &mut bool, name: &str) -> bool {
    let theme = Theme::of(ui);
    let c = &theme.color;
    let response = ui.interact(
        rect.expand(4.0),
        ui.make_persistent_id(("switch", name)),
        Sense::click(),
    );
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Switch, true, *on, name));
    let flipped = response.clicked();
    if flipped {
        *on = !*on;
    }
    let track = if *on {
        c.tone(Tone::Neutral).solid
    } else {
        c.border_strong
    };
    ui.painter().rect_filled(rect, rect.height() / 2.0, track);
    let knob_x = if *on {
        rect.right() - rect.height() / 2.0
    } else {
        rect.left() + rect.height() / 2.0
    };
    ui.painter().circle_filled(
        pos2(knob_x, rect.center().y),
        rect.height() / 2.0 - 2.0,
        Color32::WHITE,
    );
    tooltip(response, name, None);
    flipped
}
