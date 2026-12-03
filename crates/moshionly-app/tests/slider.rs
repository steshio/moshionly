//! The slider-and-number row stays inside the space the row gives it.
//!
//! The right panel can be dragged as narrow as 200 points. An inspector row
//! then has 96 points for its controls, and the opacity row's slider and
//! number must fit in that, so the number lines up with the other rows.

use egui::{Rect, pos2, vec2};
use egui_kittest::Harness;
use moshionly_app::{
    theme,
    widgets::{LABEL_WIDTH, property_row, slider_with_value_mixed},
};

/// Where the row's controls were allowed to go, and where the number ended.
#[derive(Default)]
struct Seen {
    allowed: Option<Rect>,
    number: Option<Rect>,
}

/// Draws one opacity-style row in a column `width` points wide.
fn row_in(width: f32) -> Seen {
    let mut harness = Harness::builder()
        .with_size(vec2(width + 40.0, 80.0))
        .with_context_setup(theme::install)
        .build_ui_state(
            move |ui, seen: &mut Seen| {
                ui.allocate_ui(vec2(width, 40.0), |ui| {
                    let column = ui.max_rect();
                    seen.allowed = Some(Rect::from_min_max(
                        pos2(column.left() + LABEL_WIDTH, column.top()),
                        column.right_bottom(),
                    ));
                    let mut value = 100.0;
                    property_row(ui, "Opacity", |ui| {
                        let number = slider_with_value_mixed(
                            ui,
                            &mut value,
                            "Opacity",
                            0.0..=100.0,
                            "%",
                            false,
                        );
                        seen.number = Some(number.response.rect);
                    });
                });
            },
            Seen::default(),
        );
    harness.run();
    std::mem::take(harness.state_mut())
}

#[test]
fn the_opacity_row_fits_at_the_narrowest_panel() {
    // 200 points of panel less a 16-point gutter on each side.
    let seen = row_in(200.0 - 32.0);
    let (allowed, number) = (seen.allowed.unwrap(), seen.number.unwrap());
    assert!(
        number.right() <= allowed.right() + 0.5,
        "the number ends at {} but the row's controls end at {}",
        number.right(),
        allowed.right()
    );
    // And the slider still has a track to drag: at least 24 points, then the
    // 8-point gap, before the number starts.
    let slider_and_gap = number.left() - allowed.left();
    assert!(
        slider_and_gap >= 24.0 + 8.0,
        "the slider shrank to {} points",
        slider_and_gap - 8.0
    );
}

#[test]
fn the_opacity_row_fits_at_the_default_panel_too() {
    let seen = row_in(320.0 - 32.0);
    let (allowed, number) = (seen.allowed.unwrap(), seen.number.unwrap());
    assert!(
        (number.right() - allowed.right()).abs() <= 0.5,
        "the number ends at {} but the row's controls end at {}",
        number.right(),
        allowed.right()
    );
}
