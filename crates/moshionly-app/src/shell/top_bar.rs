//! The bar across the top of the window.
//!
//! Left to right: the app mark (a button to Home, "All projects"), the
//! project name (which opens the main menu, and turns into a field to
//! rename the project when double-clicked), undo and redo; then, from the
//! right edge inwards, Export, play, and the zoom menu. The chat and
//! connecting an agent are not here: the chat is the Vibe tab of the right
//! panel, and "Connect an agent…" is in the main menu and the command
//! palette. When the bar doubles as the window's title area, its empty
//! space drags the window and a double-click there maximises it.

use egui::{
    Align, Align2, Color32, FontId, Layout, Popup, PopupCloseBehavior, Rect, Response, Sense, Ui,
    UiBuilder, Vec2, pos2,
};

use super::LayoutStyle;
use super::parts::{command_item, command_row};
use crate::{
    commands::{Category, CommandId, CommandRegistry},
    theme::{Theme, ThemeMode, brand, icons},
    widgets::{IconButton, MenuItem, NameEdit, TextButton, name_field, paint, popup_frame},
};

/// What the top bar shows.
pub struct TopBar<'a> {
    /// The project's name.
    pub project_name: &'a str,
    /// Whether the project has changes that are not saved.
    pub unsaved: bool,
    /// Whether autosave holds a recovery copy of those changes.
    pub autosaved: bool,
    /// Projects opened lately, the most recent first.
    pub recent: &'a [std::path::PathBuf],
    /// The canvas zoom, where 1 is 100%.
    pub zoom: f32,
    /// Whether the animation is playing.
    pub playing: bool,
    /// The theme choice, for the check marks in the menu.
    pub theme_mode: ThemeMode,
    /// Said about following the system when the system does not say
    /// whether it is light or dark.
    pub system_theme_hint: Option<&'a str>,
    /// Floating or docked panels, for the check marks in the menu.
    pub layout: LayoutStyle,
    /// Whether the rulers are showing, for the check mark in the menu.
    pub rulers: bool,
    /// Whether the guides are showing.
    pub guides_shown: bool,
    /// Whether the guides are locked.
    pub guides_locked: bool,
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
    /// A recent project was chosen from the menu.
    pub open_recent: Option<std::path::PathBuf>,
    /// The project's name was double-clicked: time to rename it.
    pub start_rename: bool,
    /// Renaming ended: `Some(true)` to use the name typed, `Some(false)`
    /// when it was cancelled.
    pub rename: Option<bool>,
}

/// Draws the top bar in `rect`. While `renaming` holds a name, a field to
/// change the project's name takes the place of its menu button.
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
        None => Some(caret_button(
            &mut left,
            bar.project_name,
            theme.title(),
            "Main menu",
        )),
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
    match file {
        // A double-click renames, and leaves no menu open behind it.
        Some(file) if file.double_clicked() => {
            Popup::close_id(left.ctx(), Popup::default_response_id(&file));
            out.start_rename = true;
        }
        Some(file) => {
            Popup::menu(&file)
                .frame(popup_frame(&left))
                .gap(theme.space.xs)
                .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
                .show(|ui| match main_menu(ui, bar) {
                    Some(Chosen::Command(id)) => {
                        out.commands.push(id);
                        ui.close();
                    }
                    Some(Chosen::Recent(path)) => {
                        out.open_recent = Some(path);
                        ui.close();
                    }
                    None => {}
                });
        }
        None => {}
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
    let (rect, response) =
        ui.allocate_exact_size(Vec2::new(width, theme.size.control + 4.0), Sense::click());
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

/// How many recent projects the main menu lists.
const RECENT_SHOWN: usize = 5;

/// Width of the category column of the main menu.
const CATEGORY_WIDTH: f32 = 128.0;
/// Width of the command column of the main menu: room for its longest
/// line, a name, a gap and a shortcut ("Switch between Design and Animate",
/// about 284 points). A line wider than the column sticks out of it, and
/// the hover colour and hairlines of the others stop short of it.
const COMMAND_WIDTH: f32 = 288.0;

/// What was chosen in the main menu.
enum Chosen {
    /// A command.
    Command(CommandId),
    /// A recent project.
    Recent(std::path::PathBuf),
}

/// The main menu: categories on the left, the commands of the category under
/// the pointer on the right. Under File, the recent projects follow the
/// commands. Returns what was chosen.
fn main_menu(ui: &mut Ui, bar: &TopBar<'_>) -> Option<Chosen> {
    let theme = Theme::of(ui);
    let memory = ui.scope_id().with("category");
    let mut active: Category = ui.data(|d| d.get_temp(memory)).unwrap_or(Category::File);
    let mut chosen = None;

    // Tall enough for the longest category, so the menu does not change
    // size as the pointer moves down the categories.
    let row = theme.size.list_row + 1.0;
    let longest = Category::ALL
        .iter()
        .map(|category| {
            CommandId::ALL
                .iter()
                .filter(|id| id.category() == *category)
                .count()
        })
        .max()
        .unwrap_or(0);
    // Room for the recent projects under the File commands too.
    let files = CommandId::ALL
        .iter()
        .filter(|id| id.category() == Category::File)
        .count();
    let recent = bar.recent.len().min(RECENT_SHOWN);
    let with_recent = if recent > 0 {
        files + recent + 2
    } else {
        files
    };
    // A window too short for the whole list scrolls the commands.
    let room =
        (ui.ctx().content_rect().bottom() - ui.cursor().top() - theme.space.lg).max(row * 6.0);
    let height = (longest.max(with_recent) as f32 * row).min(room);

    ui.spacing_mut().item_spacing = Vec2::new(0.0, 1.0);
    let columns = ui.horizontal_top(|ui| {
        ui.vertical(|ui| {
            ui.set_width(CATEGORY_WIDTH);
            ui.set_min_height(height);
            for category in Category::ALL {
                let item = ui.add(
                    MenuItem::new(category.label())
                        .icon(category_icon(category))
                        .submenu(true)
                        .highlighted(category == active),
                );
                if item.hovered() || item.clicked() {
                    active = category;
                }
            }
        });
        ui.add_space(theme.space.xs * 2.0 + 1.0);
        ui.vertical(|ui| {
            ui.set_width(COMMAND_WIDTH);
            egui::ScrollArea::vertical()
                .max_height(room)
                .id_salt("main-menu-commands")
                .show(ui, |ui| {
                    for id in CommandId::ALL
                        .iter()
                        .copied()
                        .filter(|id| id.category() == active)
                    {
                        let checked = match id {
                            CommandId::ThemeSystem => Some(bar.theme_mode == ThemeMode::System),
                            CommandId::ThemeLight => Some(bar.theme_mode == ThemeMode::Light),
                            CommandId::ThemeDark => Some(bar.theme_mode == ThemeMode::Dark),
                            CommandId::LayoutFloating => Some(bar.layout == LayoutStyle::Floating),
                            CommandId::LayoutDocked => Some(bar.layout == LayoutStyle::Docked),
                            CommandId::ShowRulers => Some(bar.rulers),
                            CommandId::ShowGuides => Some(bar.guides_shown),
                            CommandId::LockGuides => Some(bar.guides_locked),
                            _ => None,
                        };
                        let row = command_row(ui, id, bar.commands, checked);
                        let row = match bar.system_theme_hint {
                            Some(hint) if id == CommandId::ThemeSystem => row.on_hover_text(hint),
                            _ if id == CommandId::ShowRulers => row.on_hover_text(
                                "Hides only the rulers. Guides stay until you hide them with Show guides.",
                            ),
                            _ => row,
                        };
                        if row.clicked() {
                            chosen = Some(Chosen::Command(id));
                        }
                    }
                    if active == Category::File && !bar.recent.is_empty() {
                        crate::widgets::menu_separator(ui);
                        crate::widgets::menu_heading(ui, "Recent");
                        for path in bar.recent.iter().take(RECENT_SHOWN) {
                            let name = path.file_name().map_or_else(
                                || path.display().to_string(),
                                |n| n.to_string_lossy().into_owned(),
                            );
                            let item = ui
                                .add(MenuItem::new(&name).icon(icons::FILE))
                                .on_hover_text(path.display().to_string());
                            if item.clicked() {
                                chosen = Some(Chosen::Recent(path.clone()));
                            }
                        }
                    }
                });
        });
    });
    let rect = columns.response.rect;
    ui.painter().vline(
        rect.left() + CATEGORY_WIDTH + theme.space.xs + 0.5,
        rect.y_range(),
        theme.hairline(),
    );

    ui.data_mut(|d| d.insert_temp(memory, active));
    chosen
}

fn category_icon(category: Category) -> &'static str {
    match category {
        Category::File => icons::FILE,
        Category::Edit => icons::PEN_NIB,
        Category::Arrange => icons::ALIGN_LEFT,
        Category::View => icons::EYE,
        Category::Playback => icons::PLAY,
        Category::Tools => icons::CURSOR,
    }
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
