//! The row at the top of the Design tab that lines the selected layers up.
//!
//! Six buttons align them (left, horizontal center, right, top, vertical
//! center, bottom) and a seventh opens a short menu with the commands that
//! space layers out and tidy them into a grid. They are the commands of
//! the Arrange menu: a button asks for its command, and the shell carries
//! it out, so a button, a shortcut and a menu line do the same thing.

use egui::{Align2, Popup, PopupCloseBehavior, Rect, RectAlign, Sense, Ui, Vec2};
use moshionly_core::NodeType;

use super::Bind;
use crate::{
    commands::CommandId,
    editor::inspect::Inspected,
    shell::parts::command_entry,
    theme::{Theme, icons},
    widgets::{IconButton, padded, popup_frame},
};

/// The buttons of the row, left to right.
pub(super) const ALIGN_BUTTONS: [CommandId; 6] = [
    CommandId::AlignLeft,
    CommandId::AlignHorizontalCenter,
    CommandId::AlignRight,
    CommandId::AlignTop,
    CommandId::AlignVerticalCenter,
    CommandId::AlignBottom,
];

/// What the seventh button's menu offers.
const MORE: [CommandId; 3] = [
    CommandId::DistributeHorizontal,
    CommandId::DistributeVertical,
    CommandId::TidyUp,
];

/// The width of the menu under the seventh button.
const MENU_WIDTH: f32 = 280.0;

/// The row of buttons, when the selection has layers to line up: not when
/// only scenes are selected, which are not lined up.
pub(super) fn arrange_row(ui: &mut Ui, bind: &mut Bind<'_>, inspected: &Inspected<'_>) {
    if inspected.all_of(NodeType::Artboard) {
        return;
    }
    let theme = Theme::of(ui);
    ui.add_space(theme.space.md);
    padded(ui, |ui| {
        let side = theme.size.control;
        let (row, _) =
            ui.allocate_exact_size(Vec2::new(ui.available_width(), side), Sense::hover());
        // Seven equal slots across the panel, a button in the middle of
        // each: a panel at its narrowest has room for just the buttons.
        let slot = row.width() / (ALIGN_BUTTONS.len() + 1) as f32;
        let cell = |at: usize| {
            let middle = row.left() + slot * (at as f32 + 0.5);
            Rect::from_center_size(egui::pos2(middle, row.center().y), Vec2::splat(side))
        };
        for (at, id) in ALIGN_BUTTONS.into_iter().enumerate() {
            let enabled = bind.commands.is_enabled(id);
            let name = id.name();
            let shortcut = id.shortcut_label().unwrap_or_default();
            let icon = id.icon().unwrap_or(icons::ALIGN_LEFT);
            let response = ui.put(cell(at), |ui: &mut Ui| {
                ui.add_enabled(
                    enabled,
                    IconButton::new(icon).tooltip(name).shortcut(&shortcut),
                )
            });
            let reason = bind.commands.disabled_reason(id).unwrap_or_default();
            let response = response.on_disabled_hover_text(format!("{name}. {reason}"));
            if response.clicked() {
                bind.out.commands.push(id);
            }
        }
        more_menu(ui, bind, cell(ALIGN_BUTTONS.len()));
    });
    ui.add_space(theme.space.md);
}

/// The seventh button, and its menu of the commands that space layers out
/// and tidy them up.
fn more_menu(ui: &mut Ui, bind: &mut Bind<'_>, cell: Rect) {
    let theme = Theme::of(ui);
    let button = ui.put(cell, |ui: &mut Ui| {
        ui.add(IconButton::new(icons::DOTS_THREE).tooltip("Space out and tidy up"))
    });
    let mut chosen = None;
    Popup::menu(&button)
        .frame(popup_frame(ui))
        .align(RectAlign {
            parent: Align2::RIGHT_BOTTOM,
            child: Align2::RIGHT_TOP,
        })
        .gap(theme.space.xs)
        .width(MENU_WIDTH)
        .close_behavior(PopupCloseBehavior::CloseOnClick)
        .show(|ui| {
            ui.spacing_mut().item_spacing = Vec2::new(0.0, 1.0);
            ui.set_min_width(MENU_WIDTH - theme.space.xs * 2.0);
            for id in MORE {
                if command_entry(ui, id, bind.commands, None, None, false).clicked() {
                    chosen = Some(id);
                }
            }
        });
    if let Some(id) = chosen {
        bind.out.commands.push(id);
    }
}
