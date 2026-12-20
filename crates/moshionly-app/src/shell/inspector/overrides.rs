//! The inspector inside a copy of a component.
//!
//! Double-clicking a copy goes into it, and the layers selected there are
//! the main's, shown as the copy shows them. Changing one of their
//! properties changes it in this copy only; the editor makes those
//! changes the copy's overrides (see [`Editor::inside_copy`]). The panel
//! is the Design tab with what a copy can change (visibility, opacity,
//! text, font, fill, stroke, an image's source) and none of what belongs
//! to the main (place, size, effects), and a small grey dot in the margin
//! beside every property the copy has changed. Clicking the dot, or
//! "Reset changes" for a whole layer, makes the property follow the main
//! again.

use std::cell::RefCell;

use egui::{Color32, Frame, Margin, Sense, TextEdit, Ui, pos2};
use moshionly_core::NodeType;
use moshionly_core::model::OverrideProperty;

use super::{Bind, design, text};
use crate::{
    commands::CommandId,
    editor::{inspect::Inspected, overrides::InsideCopy},
    theme::{Theme, icons},
    widgets::{ButtonKind, IconButton, TextButton, control_row, empty_state, padded, tooltip},
};

/// What the copy gone into changes on the selected layers, for the dots
/// that say so. Empty, and drawing nothing, outside a copy.
#[derive(Default)]
pub(super) struct Marks {
    /// Whether the panel is inside a copy.
    inside: bool,
    /// The properties changed on at least one selected layer.
    changed: Vec<OverrideProperty>,
    /// The dots clicked in this frame.
    clicked: RefCell<Vec<OverrideProperty>>,
}

impl Marks {
    /// The marks for the layers selected inside a copy.
    pub(super) fn of(inside: &InsideCopy) -> Self {
        Self {
            inside: true,
            changed: inside.changed.clone(),
            clicked: RefCell::default(),
        }
    }

    /// Whether the panel shows layers inside a copy of a component.
    pub(super) fn is_inside(&self) -> bool {
        self.inside
    }

    /// Whether the copy changes `property` on a selected layer.
    pub(super) fn is_changed(&self, property: OverrideProperty) -> bool {
        self.changed.contains(&property)
    }

    /// Runs `rows`, one row or several, and when the copy changes any of
    /// `properties`, puts a dot in the margin beside the first row, which
    /// resets them when clicked.
    pub(super) fn mark<R>(
        &self,
        ui: &mut Ui,
        properties: &[OverrideProperty],
        rows: impl FnOnce(&mut Ui) -> R,
    ) -> R {
        let changed: Vec<OverrideProperty> = properties
            .iter()
            .copied()
            .filter(|property| self.is_changed(*property))
            .collect();
        if changed.is_empty() {
            return rows(ui);
        }
        let top = ui.cursor().top();
        let result = rows(ui);
        let theme = Theme::of(ui);
        let center = pos2(
            ui.max_rect().left() - theme.space.xl / 2.0,
            top + theme.size.row / 2.0,
        );
        let name = format!("Reset {}", changed[0].label());
        let id = ui.make_persistent_id(("changed in copy", changed[0], top.round() as i32));
        let hit = egui::Rect::from_center_size(center, egui::Vec2::splat(theme.size.icon));
        let response = ui.interact(hit, id, Sense::click());
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &name));
        let ink = if response.hovered() {
            theme.color.text
        } else {
            theme.color.text_secondary
        };
        ui.painter()
            .circle_filled(center, theme.space.sm / 2.0, ink);
        if response.clicked() {
            self.clicked.borrow_mut().extend(changed);
        }
        tooltip(
            response.on_hover_cursor(egui::CursorIcon::PointingHand),
            "Changed in this copy. Click to follow the main component again",
            None,
        );
        result
    }

    /// A small button for the header of a section whose property the copy
    /// changes, that resets it. Nothing when it does not.
    pub(super) fn reset_button(&self, ui: &mut Ui, property: OverrideProperty) {
        if !self.is_changed(property) {
            return;
        }
        let response = ui.add(
            IconButton::new(icons::ARROW_COUNTER_CLOCKWISE)
                .dimmed(true)
                .tooltip("Changed in this copy. Click to follow the main component again"),
        );
        response.widget_info(|| {
            egui::WidgetInfo::labeled(
                egui::Role::Button,
                true,
                format!("Reset {}", property.label()),
            )
        });
        if response.clicked() {
            self.clicked.borrow_mut().push(property);
        }
    }

    /// The properties whose dots were clicked, once each.
    pub(super) fn take_clicked(&self) -> Vec<OverrideProperty> {
        let mut clicked = std::mem::take(&mut *self.clicked.borrow_mut());
        clicked.dedup();
        clicked
    }
}

/// What typing in the text field of a text layer did.
pub(super) struct Typed {
    /// The text as it is now.
    pub text: String,
    /// Whether it was edited in this frame.
    pub changed: bool,
    /// Whether the field was let go of in this frame.
    pub finished: bool,
}

/// The multi-line field holding the text of a text layer: the one place a
/// copy's text is changed, since the canvas does not type into a copy.
pub(super) fn content_field(ui: &mut Ui, current: &str, hint: &str) -> Typed {
    let theme = Theme::of(ui);
    let c = &theme.color;
    let mut buffer = current.to_owned();
    let id = ui.make_persistent_id("copy-text-content");
    let output = Frame::new()
        .fill(c.well)
        .corner_radius(theme.radius.sm)
        .inner_margin(Margin::symmetric(
            theme.space.md as i8,
            theme.space.sm as i8,
        ))
        .show(ui, |ui| {
            TextEdit::multiline(&mut buffer)
                .id(id)
                .hint_text(egui::RichText::new(hint).color(c.text_tertiary))
                .frame(Frame::NONE)
                .margin(Margin::ZERO)
                .font(theme.body())
                .text_color(c.text)
                .background_color(Color32::TRANSPARENT)
                .desired_width(ui.available_width())
                .desired_rows(2)
                .show(ui)
        })
        .inner;
    let response = output.response;
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::Role::MultilineTextInput, true, "Text content")
    });
    Typed {
        changed: response.changed(),
        finished: response.lost_focus(),
        text: buffer,
    }
}

/// The note under the layer's title that says where the panel is, with the
/// buttons to go to the main component and to reset what the copy changed.
pub(super) fn banner(ui: &mut Ui, bind: &mut Bind<'_>, inside: &InsideCopy) {
    let theme = Theme::of(ui);
    ui.add_space(theme.space.xs);
    padded(ui, |ui| {
        super::component::note(
            ui,
            &format!(
                "In a copy of “{}”. Changes here are made to this copy only; \
                 the dots mark what differs from the main component.",
                inside.main_name
            ),
        );
        let (mut go, mut reset) = (false, false);
        control_row(ui, |ui| {
            go = ui
                .add(
                    TextButton::new("Go to main")
                        .kind(ButtonKind::Quiet)
                        .icon(icons::ARROW_SQUARE_OUT),
                )
                .clicked();
            reset = ui
                .add_enabled(
                    bind.commands.is_enabled(CommandId::ResetChanges),
                    TextButton::new("Reset changes")
                        .kind(ButtonKind::Quiet)
                        .icon(icons::ARROW_COUNTER_CLOCKWISE)
                        .tooltip("Make the selected layers follow the main component again"),
                )
                .clicked();
        });
        if go {
            bind.out.commands.push(CommandId::GoToMainComponent);
        }
        if reset {
            bind.out.commands.push(CommandId::ResetChanges);
        }
    });
}

/// The Design tab inside a copy: visibility and opacity, the text, the
/// image, the fill and the stroke of the selected layers, as the copy
/// shows them.
pub(super) fn design_tab(ui: &mut Ui, bind: &mut Bind<'_>, inspected: &Inspected<'_>) {
    design::appearance_section(ui, bind, inspected);
    if inspected.any_of(NodeType::Text) {
        text::text_section(ui, bind, inspected);
    }
    if inspected.any_of(NodeType::Image) {
        text::image_section(ui, bind, inspected);
    }
    design::fill_section(ui, bind, inspected);
    design::stroke_section(ui, bind, inspected);
    bind.reset_clicked();
}

/// The Animate tab inside a copy: actions are the main's, so it says so
/// and offers the way there.
pub(super) fn animate_tab(ui: &mut Ui, bind: &mut Bind<'_>, inside: &InsideCopy) {
    let response = empty_state(
        ui,
        icons::LIGHTNING,
        "Actions belong to the main component",
        &format!(
            "A copy plays the actions of “{}”. Go to the main component to change them.",
            inside.main_name
        ),
        Some("Go to main"),
    );
    if response.is_some_and(|response| response.clicked()) {
        bind.out.commands.push(CommandId::GoToMainComponent);
    }
}

impl Bind<'_> {
    /// Takes off the changes whose dots were clicked, each as one undo
    /// step.
    pub(super) fn reset_clicked(&mut self) {
        for property in self.marks.take_clicked() {
            if let Err(message) = self.editor.reset_property(property) {
                self.out.error = Some(message);
            }
        }
    }
}
