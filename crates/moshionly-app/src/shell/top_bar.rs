//! The bar across the top of the window.
//!
//! Left to right: the app mark (a button to Home, "All projects"), the
//! project name (plain text, which turns into a field to rename the project
//! when double-clicked), undo and redo; then, from the right edge inwards,
//! Export, play, and the zoom menu. The chat and connecting an agent are not
//! here: the chat is the Vibe tab of the right panel, and every command,
//! "Connect an agent…" and the recent projects included, is in the Actions
//! panel above the tool bar (⌘P). When the bar doubles as the window's title
//! area, its empty space drags the window and a double-click there maximises
//! it.

use egui::{
    Align, Align2, Color32, FontId, Layout, Popup, Rect, Response, Sense, Ui, UiBuilder, Vec2, pos2,
};

use super::parts::command_item;
use crate::{
    commands::{CommandId, CommandRegistry},
    theme::{Theme, brand, icons},
    widgets::{IconButton, NameEdit, TextButton, name_field, paint, popup_frame},
};

/// What the top bar shows.
pub struct TopBar<'a> {
    /// The project's name.
    pub project_name: &'a str,
    /// Whether the project has changes that are not saved.
    pub unsaved: bool,
    /// Whether autosave holds a recovery copy of those changes.
    pub autosaved: bool,
    /// The canvas zoom, where 1 is 100%.
    pub zoom: f32,
    /// Whether the animation is playing.
    pub playing: bool,
    /// Which commands are enabled.
    pub commands: &'a CommandRegistry,
    /// Room to leave at the left edge for the window's own buttons.
    pub leading_inset: f32,
    /// Whether the bar's empty space drags the window.
    pub drags_window: bool,
}

/// What happened in the top bar this frame.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TopBarOutput {
    /// Commands chosen from buttons and menus.
    pub commands: Vec<CommandId>,
    /// The user began dragging the bar's empty space.
    pub drag_window: bool,
    /// The user double-clicked the bar's empty space.
    pub toggle_maximized: bool,
    /// The project's name was double-clicked: time to rename it.
    pub start_rename: bool,
    /// Renaming ended: `Some(true)` to use the name typed, `Some(false)`
    /// when it was cancelled.
    pub rename: Option<bool>,
}

/// Draws the top bar in `rect`. While `renaming` holds a name, a field to
/// change the project's name takes the place of the name.
pub fn top_bar(
    ui: &mut Ui,
    rect: Rect,
    bar: &TopBar<'_>,
    renaming: &mut Option<NameEdit>,
) -> TopBarOutput {
    let theme = Theme::of(ui);
    let mut out = TopBarOutput::default();

    // The drag area goes first so every button sits on top of it.
    if bar.drags_window {
        let background = ui.interact(
            rect,
            ui.scope_id().with("window-drag"),
            Sense::click_and_drag(),
        );
        out.drag_window = background.drag_started();
        out.toggle_maximized = background.double_clicked();
    }

    let run = |id: CommandId, clicked: bool, out: &mut TopBarOutput| {
        if clicked {
            out.commands.push(id);
        }
    };

    // Left group.
    let mut left = ui.new_child(
        UiBuilder::new()
            .id_salt("left")
            .max_rect(rect)
            .layout(Layout::left_to_right(Align::Center)),
    );
    left.spacing_mut().item_spacing.x = theme.space.xxs;
    // The mark sits where it always did; the button around it is larger.
    let pad = 4.0;
    left.add_space(bar.leading_inset.max(theme.space.lg) - pad);
    if home_button(&mut left, 20.0 + pad * 2.0).clicked() {
        out.commands.push(CommandId::GoHome);
    }
    left.add_space(theme.space.sm - pad);

    let file = match renaming {
        Some(edit) => {
            // As wide as the name needs, plus room; then growing only, a
            // step at a time, so undo and redo stay where they are while
            // the name is typed.
            let typed = paint::line(&left, &edit.text, theme.title(), theme.color.text);
            let width = edit.steady_width(
                typed.size().x + theme.space.xxxl,
                theme.space.xxxl * 2.0,
                160.0,
                280.0,
            );
            let (field, _) = left
                .allocate_exact_size(Vec2::new(width, theme.size.control + 2.0), Sense::hover());
            let id = left.make_persistent_id("project-name");
            out.rename = name_field(&mut left, field, edit, id, "Project name", theme.title());
            None
        }
        None => Some(project_name(&mut left, bar.project_name)),
    };
    if bar.unsaved {
        let (dot, response) = left.allocate_exact_size(Vec2::splat(10.0), Sense::hover());
        left.painter()
            .circle_filled(dot.center(), 3.0, theme.color.text_secondary);
        let note = if bar.autosaved {
            "Not saved to its file yet. Autosave keeps a copy safe meanwhile."
        } else {
            "Unsaved changes"
        };
        crate::widgets::tooltip(response, note, None);
    }
    if file.is_some_and(|name| name.double_clicked()) {
        out.start_rename = true;
    }

    left.add_space(theme.space.md);
    for id in [CommandId::Undo, CommandId::Redo] {
        let clicked = command_button(&mut left, id, bar.commands).clicked();
        run(id, clicked, &mut out);
    }

    // Right group, from the edge inwards.
    let mut right = ui.new_child(
        UiBuilder::new()
            .id_salt("right")
            .max_rect(rect)
            .layout(Layout::right_to_left(Align::Center)),
    );
    right.spacing_mut().item_spacing.x = theme.space.md;
    right.add_space(theme.space.lg);

    let export = right.add_enabled(
        bar.commands.is_enabled(CommandId::Export),
        TextButton::primary("Export")
            .icon(icons::EXPORT)
            .tooltip("Export this scene")
            .shortcut(&CommandId::Export.shortcut_label().unwrap_or_default()),
    );
    run(CommandId::Export, export.clicked(), &mut out);

    let play = right.add(
        IconButton::new(if bar.playing {
            icons::PAUSE
        } else {
            icons::PLAY
        })
        .tooltip(if bar.playing { "Pause" } else { "Play" })
        .shortcut(&CommandId::PlayPause.shortcut_label().unwrap_or_default()),
    );
    run(CommandId::PlayPause, play.clicked(), &mut out);

    let zoom = caret_button(&mut right, &zoom_text(bar.zoom), theme.body(), "Zoom");
    Popup::menu(&zoom)
        .frame(popup_frame(&right))
        .gap(theme.space.xs)
        .show(|ui| {
            ui.spacing_mut().item_spacing = Vec2::new(0.0, 1.0);
            ui.set_min_width(theme.size.menu_width - theme.space.xs * 2.0);
            for id in [
                CommandId::ZoomIn,
                CommandId::ZoomOut,
                CommandId::ZoomToFit,
                CommandId::ZoomTo100,
            ] {
                if command_item(ui, id, bar.commands, None) {
                    out.commands.push(id);
                }
            }
        });

    out
}

/// The zoom as the percentage shown on the zoom button.
pub fn zoom_text(zoom: f32) -> String {
    let percent = zoom * 100.0;
    if !percent.is_finite() {
        "100%".to_owned()
    } else if percent < 10.0 {
        format!("{percent:.1}%")
    } else {
        format!("{percent:.0}%")
    }
}

/// An icon button for a command, with its name and shortcut as the tooltip,
/// disabled when the command is.
fn command_button(ui: &mut Ui, id: CommandId, commands: &CommandRegistry) -> Response {
    let shortcut = id.shortcut_label().unwrap_or_default();
    ui.add_enabled(
        commands.is_enabled(id),
        IconButton::new(id.icon().unwrap_or(icons::QUESTION))
            .tooltip(commands.label(id))
            .shortcut(&shortcut),
    )
}

/// The app's mark as a button that goes to Home.
fn home_button(ui: &mut Ui, side: f32) -> Response {
    let theme = Theme::of(ui);
    let c = &theme.color;
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(side), Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "All projects"));
    let fill = if response.is_pointer_button_down_on() {
        c.well_pressed
    } else if response.hovered() {
        c.well_hover
    } else {
        Color32::TRANSPARENT
    };
    ui.painter().rect_filled(rect, theme.radius.sm, fill);
    if response.has_focus() {
        paint::focus_ring(ui.painter(), rect, theme.radius.sm, c.focus_ring);
    }
    brand::paint_mark(
        ui.painter(),
        Rect::from_center_size(rect.center(), Vec2::splat(20.0)),
        theme,
    );
    crate::widgets::tooltip(response, "All projects", None)
}

/// A quiet button made of a text and a small caret, used to open a menu.
fn caret_button(ui: &mut Ui, text: &str, font: FontId, name: &str) -> Response {
    let theme = Theme::of(ui);
    let c = &theme.color;
    let label = paint::elided(ui, text, font, c.text, 240.0);
    let caret = 14.0;
    let pad = theme.space.md;
    let width = pad + label.size().x + theme.space.xxs + caret + pad - 4.0;
    // `Sense::click()` would also make it a stop for Tab, with no focus ring
    // and nothing to do on Enter: only the double-click acts on it.
    let (rect, response) =
        ui.allocate_exact_size(Vec2::new(width, theme.size.control + 4.0), Sense::CLICK);
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::Role::Button, true, format!("{name}: {text}"))
    });

    let open = Popup::is_id_open(ui.ctx(), Popup::default_response_id(&response));
    let fill = if open || response.is_pointer_button_down_on() {
        c.well_pressed
    } else if response.hovered() {
        c.well_hover
    } else {
        Color32::TRANSPARENT
    };
    ui.painter().rect_filled(rect, theme.radius.sm, fill);
    let text_rect = Rect::from_min_max(pos2(rect.left() + pad, rect.top()), rect.max);
    let label_width = label.size().x;
    paint::galley_in(ui.painter(), text_rect, Align2::LEFT_CENTER, label);
    icons::paint(
        ui.painter(),
        pos2(
            text_rect.left() + label_width + theme.space.xxs + caret / 2.0,
            rect.center().y + 0.5,
        ),
        icons::CARET_DOWN,
        10.0,
        c.text_secondary,
    );
    response
}

/// The project's name as plain text: no caret and no menu. A double-click
/// on it renames the project, which its tooltip says.
fn project_name(ui: &mut Ui, text: &str) -> Response {
    let theme = Theme::of(ui);
    let label = paint::elided(ui, text, theme.title(), theme.color.text, 240.0);
    // The text sits where the old button had it; the room right of it is
    // only for the double-click to land on.
    let width = theme.space.md + label.size().x + theme.space.xs;
    // `Sense::click()` would also make it a stop for Tab, with no focus ring
    // and nothing to do on Enter: only the double-click acts on it.
    let (rect, response) =
        ui.allocate_exact_size(Vec2::new(width, theme.size.control + 4.0), Sense::CLICK);
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::Role::Label, true, format!("Project name: {text}"))
    });
    let text_rect = Rect::from_min_max(pos2(rect.left() + theme.space.md, rect.top()), rect.max);
    paint::galley_in(ui.painter(), text_rect, Align2::LEFT_CENTER, label);
    crate::widgets::tooltip(response, "Double-click to rename", None)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zoom_reads_as_a_percentage() {
        assert_eq!(zoom_text(1.0), "100%");
        assert_eq!(zoom_text(0.5), "50%");
        assert_eq!(zoom_text(0.874), "87%");
        assert_eq!(zoom_text(0.051), "5.1%");
        assert_eq!(zoom_text(32.0), "3200%");
        assert_eq!(zoom_text(f32::NAN), "100%");
    }
}
