//! Drawing Home: the header, the grid of project cards, their menu, and
//! what shows when there is nothing to list.
//!
//! The page reports what the person asked for as [`HomeAction`]s; carrying
//! them out (opening, renaming files, the Trash) is the shell's job.

use std::path::{Path, PathBuf};
use std::time::SystemTime;

use egui::{
    Align, Align2, Color32, EventFilter, Id, Key, Layout, Modifiers, Popup, PopupCloseBehavior,
    PopupKind, Rect, RectAlign, Response, Role, ScrollArea, Sense, Stroke, StrokeKind, Ui,
    UiBuilder, Vec2, WidgetInfo, pos2, vec2,
};

use super::{Project, Thumb, Thumbnails, edited_ago, matching, reveal_label, trash_name};
use crate::{
    APP_NAME,
    commands::CommandId,
    theme::{Theme, brand, icons},
    widgets::{
        ButtonKind, MenuItem, NameEdit, TextButton, TextField, empty_state, menu_separator,
        name_field, paint, popup_frame, tooltip,
    },
};

/// What Home shows, and the state it changes as it is used.
pub struct HomeView<'a> {
    /// Every project, newest first.
    pub projects: &'a [Project],
    /// What is typed into the search field.
    pub query: &'a mut String,
    /// The card whose name is being changed, with the name typed so far.
    pub renaming: &'a mut Option<(PathBuf, NameEdit)>,
    /// The name of the project still open behind Home, to go back to.
    pub back_to: Option<&'a str>,
    /// The time now, for "Edited 3 hours ago".
    pub now: SystemTime,
    /// The cards' pictures.
    pub thumbnails: &'a mut Thumbnails,
    /// Room to leave at the header's left edge for the window's buttons.
    pub leading_inset: f32,
    /// Whether the header's empty space moves the window.
    pub drags_window: bool,
}

/// Something the person asked for on Home.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HomeAction {
    /// Start a new project.
    New,
    /// Open this project, or one chosen in a dialog.
    Open(Option<PathBuf>),
    /// Go back to the project that is open.
    Back,
    /// Give the project this name.
    Rename(PathBuf, String),
    /// Make a copy of the project next to it.
    Duplicate(PathBuf),
    /// Show the project in the file manager.
    Reveal(PathBuf),
    /// Take the project off Home, leaving its file.
    Forget(PathBuf),
    /// Move the project to the Trash, once the person agrees.
    Trash(PathBuf),
    /// The header's empty space was dragged.
    DragWindow,
    /// The header's empty space was double-clicked.
    ToggleMaximized,
}

/// The id of a card's menu, which its "more" button and a right click
/// open.
pub fn card_menu_id(path: &Path) -> Id {
    Id::unique(("home-card-menu", path))
}

/// The id of a project's card, which takes the keyboard focus.
fn card_id(path: &Path) -> Id {
    Id::unique(("home-card", path))
}

/// The narrowest a card gets before the grid has one column fewer.
const CARD_MIN_WIDTH: f32 = 232.0;
/// The height of a card's picture frame for its width.
const PICTURE_RATIO: f32 = 10.0 / 16.0;
/// The height of a card's name line.
const NAME_LINE: f32 = 20.0;
/// The height of the line under the name.
const DETAIL_LINE: f32 = 16.0;
/// The longest project name the Back button spells out.
const BACK_NAME_CHARS: usize = 28;
/// The width of the search field.
const SEARCH_WIDTH: f32 = 240.0;

/// Draws Home in `rect` and returns what the person asked for.
pub fn home_page(ui: &mut Ui, rect: Rect, mut view: HomeView<'_>) -> Vec<HomeAction> {
    let theme = Theme::of(ui);
    let mut out = Vec::new();
    ui.painter().rect_filled(rect, 0.0, theme.color.surface);
    let header = Rect::from_min_size(rect.min, vec2(rect.width(), theme.size.top_bar));
    header_bar(ui, header, &mut view, &mut out);
    ui.painter()
        .hline(header.x_range(), header.bottom() - 0.5, theme.hairline());

    let body = Rect::from_min_max(pos2(rect.left(), header.bottom()), rect.max);
    let mut page = ui.new_child(
        UiBuilder::new()
            .id_salt("home-page")
            .max_rect(body)
            .layout(Layout::top_down(Align::Min)),
    );
    page.set_clip_rect(body.intersect(ui.clip_rect()));
    let found = matching(view.projects, view.query, |path| {
        view.thumbnails.title(path).map(str::to_owned)
    });
    if view.projects.is_empty() {
        page.add_space((body.height() * 0.2).max(theme.space.xxl));
        empty_state(
            &mut page,
            icons::FILE_PLUS,
            "No projects yet",
            "Start a new project or open one.",
            None,
        );
        page.add_space(theme.space.md);
        start_buttons(&mut page, &mut out);
    } else if found.is_empty() {
        page.add_space((body.height() * 0.2).max(theme.space.xxl));
        empty_state(
            &mut page,
            icons::MAGNIFYING_GLASS,
            "No projects found",
            &format!("No project name has “{}” in it.", view.query.trim()),
            None,
        );
    } else {
        ScrollArea::vertical()
            .id_salt("home-projects")
            .auto_shrink([false, false])
            .show(&mut page, |ui| grid(ui, &found, &mut view, &mut out));
    }
    out
}

/// The header: the app's mark and name, the way back to the open project,
/// the search field, Open… and New project.
fn header_bar(ui: &mut Ui, rect: Rect, view: &mut HomeView<'_>, out: &mut Vec<HomeAction>) {
    let theme = Theme::of(ui);
    let c = &theme.color;
    // The drag area goes first so every control sits on top of it.
    if view.drags_window {
        let background = ui.interact(
            rect,
            ui.scope_id().with("home-window-drag"),
            Sense::click_and_drag(),
        );
        if background.drag_started() {
            out.push(HomeAction::DragWindow);
        }
        if background.double_clicked() {
            out.push(HomeAction::ToggleMaximized);
        }
    }

    let mut left = ui.new_child(
        UiBuilder::new()
            .id_salt("home-left")
            .max_rect(rect)
            .layout(Layout::left_to_right(Align::Center)),
    );
    left.spacing_mut().item_spacing.x = theme.space.sm;
    left.add_space(view.leading_inset.max(theme.space.lg));
    let (mark, _) = left.allocate_exact_size(Vec2::splat(20.0), Sense::hover());
    brand::paint_mark(left.painter(), mark, theme);
    let title = paint::line(&left, APP_NAME, theme.title(), c.text);
    let (title_rect, _) = left.allocate_exact_size(title.size(), Sense::hover());
    left.painter().galley(title_rect.min, title, c.text);
    if let Some(name) = view.back_to {
        left.add_space(theme.space.md);
        let (line, _) = left.allocate_exact_size(vec2(1.0, 16.0), Sense::hover());
        left.painter()
            .vline(line.center().x, line.y_range(), theme.hairline());
        left.add_space(theme.space.xs);
        let label = format!("Back to {}", shortened(name, BACK_NAME_CHARS));
        let back = left.add(
            TextButton::new(&label)
                .icon(icons::ARROW_LEFT)
                .kind(ButtonKind::Quiet)
                .tooltip("Back to the project you were working on")
                .shortcut("Esc"),
        );
        if back.clicked() {
            out.push(HomeAction::Back);
        }
    }

    // The right side is placed from its controls' own widths, from the edge
    // inwards, and then made from left to right: egui hands out Tab in the
    // order controls are made, so it follows the order they are drawn in.
    let control = theme.size.control;
    let top = rect.center().y - control / 2.0;
    let new_width = button_width(ui, "New project");
    let new_rect = Rect::from_min_size(
        pos2(rect.right() - theme.space.lg - new_width, top),
        vec2(new_width, control),
    );
    let open_width = button_width(ui, "Open…");
    let open_rect = Rect::from_min_size(
        pos2(new_rect.left() - theme.space.md - open_width, top),
        vec2(open_width, control),
    );
    let search_rect = Rect::from_min_size(
        pos2(
            open_rect.left() - theme.space.md - theme.space.xs - SEARCH_WIDTH,
            top,
        ),
        vec2(SEARCH_WIDTH, control),
    );
    let mut search = ui.new_child(
        UiBuilder::new()
            .id_salt("home-search-field")
            .max_rect(search_rect)
            .layout(Layout::left_to_right(Align::Center)),
    );
    TextField::new(view.query)
        .hint("Search projects")
        .name("Search projects")
        .icon(icons::MAGNIFYING_GLASS)
        .clearable(true)
        .width(SEARCH_WIDTH)
        .id(Id::unique("home-search"))
        .show(&mut search);
    let open_shortcut = CommandId::OpenProject.shortcut_label().unwrap_or_default();
    let open = ui.put(
        open_rect,
        TextButton::new("Open…")
            .icon(icons::FOLDER_OPEN)
            .tooltip("Open a project file")
            .shortcut(&open_shortcut),
    );
    if open.clicked() {
        out.push(HomeAction::Open(None));
    }
    let new_shortcut = CommandId::NewProject.shortcut_label().unwrap_or_default();
    let new = ui.put(
        new_rect,
        TextButton::primary("New project")
            .icon(icons::PLUS)
            .tooltip("Start a new project")
            .shortcut(&new_shortcut),
    );
    if new.clicked() {
        out.push(HomeAction::New);
    }
}

/// How wide a button with an icon and `label` draws itself: the label, the
/// icon and the padding.
fn button_width(ui: &Ui, label: &str) -> f32 {
    let theme = Theme::of(ui);
    paint::line(ui, label, theme.body_medium(), Color32::PLACEHOLDER)
        .size()
        .x
        + theme.size.icon
        + theme.space.xs
        + (theme.space.lg - 2.0) * 2.0
}

/// `name`, cut to `most` characters with an ellipsis when longer.
fn shortened(name: &str, most: usize) -> String {
    if name.chars().count() <= most {
        name.to_owned()
    } else {
        let cut: String = name.chars().take(most - 1).collect();
        format!("{}…", cut.trim_end())
    }
}

/// New project and Open…, side by side in the middle: what an empty Home
/// offers.
fn start_buttons(ui: &mut Ui, out: &mut Vec<HomeAction>) {
    let theme = Theme::of(ui);
    let new_width = button_width(ui, "New project");
    let open_width = button_width(ui, "Open…");
    let gap = theme.space.md;
    let (row, _) = ui.allocate_exact_size(
        vec2(ui.available_width(), theme.size.control),
        Sense::hover(),
    );
    let left = row.center().x - (new_width + gap + open_width) / 2.0;
    let new_rect = Rect::from_min_size(pos2(left, row.top()), vec2(new_width, row.height()));
    let open_rect = Rect::from_min_size(
        pos2(new_rect.right() + gap, row.top()),
        vec2(open_width, row.height()),
    );
    if ui
        .put(
            new_rect,
            TextButton::primary("New project").icon(icons::PLUS),
        )
        .clicked()
    {
        out.push(HomeAction::New);
    }
    if ui
        .put(open_rect, TextButton::new("Open…").icon(icons::FOLDER_OPEN))
        .clicked()
    {
        out.push(HomeAction::Open(None));
    }
}

/// "Your projects" and the cards under it, as many to a row as fit.
fn grid(ui: &mut Ui, found: &[&Project], view: &mut HomeView<'_>, out: &mut Vec<HomeAction>) {
    let theme = Theme::of(ui);
    let margin = theme.space.xxxl;
    let gap = theme.space.xxl;
    let row_gap = theme.space.xxl + theme.space.xs;
    let full = ui.available_width();
    let width = (full - margin * 2.0).max(CARD_MIN_WIDTH);
    let columns = (((width + gap) / (CARD_MIN_WIDTH + gap)).floor() as usize).max(1);
    let card_width = ((width - gap * (columns - 1) as f32) / columns as f32).floor();
    let card_height =
        (card_width * PICTURE_RATIO).round() + theme.space.md + NAME_LINE + DETAIL_LINE;
    let rows = found.len().div_ceil(columns);
    let heading = 20.0;
    let top_space = theme.space.xxl;
    let total = top_space
        + heading
        + theme.space.lg
        + rows as f32 * card_height
        + rows.saturating_sub(1) as f32 * row_gap
        + margin;
    let (area, _) = ui.allocate_exact_size(vec2(full, total), Sense::hover());
    paint::text_in(
        ui,
        Rect::from_min_size(
            pos2(area.left() + margin, area.top() + top_space),
            vec2(width, heading),
        ),
        Align2::LEFT_CENTER,
        "Your projects",
        theme.heading(),
        theme.color.text,
    );
    let first_row = area.top() + top_space + heading + theme.space.lg;
    let rects: Vec<Rect> = (0..found.len())
        .map(|n| {
            let (row, column) = (n / columns, n % columns);
            Rect::from_min_size(
                pos2(
                    area.left() + margin + column as f32 * (card_width + gap),
                    first_row + row as f32 * (card_height + row_gap),
                ),
                vec2(card_width, card_height),
            )
        })
        .collect();

    if let Some(next) = arrow_target(ui, found, columns) {
        ui.memory_mut(|m| {
            m.request_focus(card_id(&found[next].path));
            // The move is made: egui is not to move on from there by
            // where the nearest control is.
            m.move_focus(egui::FocusDirection::None);
        });
        ui.scroll_to_rect(rects[next], None);
    }
    for (project, rect) in found.iter().zip(&rects) {
        card(ui, *rect, project, view, out);
    }
}

/// The card the arrow keys pressed this frame move the keyboard to: from
/// the card that has it, one along or one row up or down; from nothing,
/// the first card. `None` when no arrow was pressed, or while something
/// else (a field, a menu) has the keyboard.
fn arrow_target(ui: &Ui, found: &[&Project], columns: usize) -> Option<usize> {
    let focused = found
        .iter()
        .position(|project| ui.memory(|m| m.has_focus(card_id(&project.path))));
    if focused.is_none() && ui.memory(|m| m.focused().is_some()) {
        return None;
    }
    let last = found.len().checked_sub(1)?;
    let mut target = focused;
    ui.input_mut(|input| {
        for (key, step) in [
            (Key::ArrowLeft, -1),
            (Key::ArrowRight, 1),
            (Key::ArrowUp, -(columns as isize)),
            (Key::ArrowDown, columns as isize),
        ] {
            for _ in 0..input.count_and_consume_key(Modifiers::NONE, key) {
                target = Some(match target {
                    None => 0,
                    Some(at) => at.saturating_add_signed(step).min(last),
                });
            }
        }
    });
    target.filter(|target| Some(*target) != focused)
}

/// One project's card: its picture, name and when it was edited, the
/// "more" button and the menu it opens.
fn card(
    ui: &mut Ui,
    rect: Rect,
    project: &Project,
    view: &mut HomeView<'_>,
    out: &mut Vec<HomeAction>,
) {
    let theme = Theme::of(ui);
    let c = &theme.color;
    let id = card_id(&project.path);
    let menu_id = card_menu_id(&project.path);
    let more_id = id.with("more");
    let picture = Rect::from_min_size(
        rect.min,
        vec2(rect.width(), (rect.width() * PICTURE_RATIO).round()),
    );
    let name_line = Rect::from_min_size(
        pos2(rect.left(), picture.bottom() + theme.space.md),
        vec2(rect.width(), NAME_LINE),
    );
    let detail_line = Rect::from_min_size(
        pos2(rect.left(), name_line.bottom()),
        vec2(rect.width(), DETAIL_LINE),
    );
    let more_rect = Rect::from_center_size(
        pos2(
            rect.right() - theme.size.control / 2.0,
            (name_line.top() + detail_line.bottom()) / 2.0,
        ),
        Vec2::splat(theme.size.control),
    );
    let renaming = view
        .renaming
        .as_ref()
        .is_some_and(|(path, _)| *path == project.path);
    // The name the editor shows; the file's until it is read.
    let shown = view
        .thumbnails
        .title(&project.path)
        .map_or_else(|| project.name.clone(), str::to_owned);
    let edited = edited_ago(project.modified, view.now);
    let detail = match &project.folder {
        Some(folder) => format!("{edited} · {folder}"),
        None => edited.clone(),
    };

    let mut response = ui.interact(rect, id, Sense::click());
    // Read as "Teaser, edited 3 hours ago".
    let spoken = format!("{shown}, e{}", detail.strip_prefix('E').unwrap_or(&detail));
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, &spoken));
    if response.has_focus() {
        // The arrow keys move between cards (see `arrow_target`), not by
        // where the nearest control happens to be.
        ui.memory_mut(|m| {
            m.set_focus_lock_filter(
                id,
                EventFilter {
                    horizontal_arrows: true,
                    vertical_arrows: true,
                    ..EventFilter::default()
                },
            );
        });
    }
    let menu_open = Popup::is_id_open(ui.ctx(), menu_id);
    let hovered = ui.rect_contains_pointer(rect);
    let focused = response.has_focus() || ui.memory(|m| m.has_focus(more_id));
    let lit = hovered || menu_open || focused;

    // The picture, in a frame of its own colour.
    let painter = ui.painter().clone();
    painter.rect_filled(picture, theme.radius.md, c.canvas);
    if ui.is_rect_visible(picture) {
        match view
            .thumbnails
            .get(ui.ctx(), &project.path, project.modified)
        {
            Thumb::Ready(texture) => {
                let room = picture.shrink(picture.height() * 0.1);
                let size = texture.size_vec2();
                let scale = (room.width() / size.x).min(room.height() / size.y);
                let shown = Rect::from_center_size(room.center(), size * scale);
                let shown = Rect::from_min_size(paint::snap(shown.min), shown.size());
                painter.add(theme.shadow.artboard.as_shape(shown, 0.0));
                painter.image(
                    texture.id(),
                    shown,
                    Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                    Color32::WHITE,
                );
            }
            Thumb::Waiting => {}
            Thumb::Unreadable(why) => {
                icons::paint(
                    &painter,
                    picture.center(),
                    icons::FILE,
                    theme.size.icon_large + 8.0,
                    c.text_tertiary,
                );
                response = tooltip(response, &format!("No preview: {why}."), None);
            }
        }
    }
    painter.rect_stroke(
        picture,
        theme.radius.md,
        Stroke::new(1.0, if lit { c.border_strong } else { c.border }),
        StrokeKind::Inside,
    );
    if response.has_focus() {
        paint::focus_ring(&painter, picture, theme.radius.md, c.focus_ring);
    }

    // The name, or the field to change it.
    let text_width = rect.width() - theme.size.control - theme.space.xs;
    if renaming {
        if let Some((path, edit)) = view.renaming.as_mut() {
            let field = Rect::from_min_size(
                pos2(name_line.left() - theme.space.xs, name_line.top() - 2.0),
                vec2(rect.width() + theme.space.xs, NAME_LINE + 4.0),
            );
            match name_field(
                ui,
                field,
                edit,
                id.with("rename"),
                "Project name",
                theme.body_medium(),
            ) {
                Some(true) => out.push(HomeAction::Rename(path.clone(), edit.text.clone())),
                Some(false) => *view.renaming = None,
                None => {}
            }
        }
    } else {
        let name = paint::elided(ui, &shown, theme.body_medium(), c.text, text_width);
        paint::galley_in(&painter, name_line, Align2::LEFT_CENTER, name);
    }
    let detail = paint::elided(ui, &detail, theme.small(), c.text_secondary, text_width);
    paint::galley_in(&painter, detail_line, Align2::LEFT_CENTER, detail);

    // The "more" button, drawn on hover and with the keyboard. It is there
    // for the keyboard and screen readers all the time: Tab reaches it from
    // its card (a button that appears only once the card has the keyboard
    // is gone again by the time Tab has moved on), and it is drawn the
    // moment it has the keyboard itself.
    if !renaming {
        let more = ui.interact(more_rect, more_id, Sense::click());
        more.widget_info(|| {
            WidgetInfo::labeled(Role::Button, true, format!("More options for {shown}"))
        });
        let clicked = if lit || menu_open || more.has_focus() {
            let fill = if menu_open || more.is_pointer_button_down_on() {
                c.well_pressed
            } else if more.hovered() {
                c.well_hover
            } else {
                Color32::TRANSPARENT
            };
            painter.rect_filled(more_rect, theme.radius.sm, fill);
            if more.has_focus() {
                paint::focus_ring(&painter, more_rect, theme.radius.sm, c.focus_ring);
            }
            icons::paint(
                &painter,
                more_rect.center(),
                icons::DOTS_THREE,
                theme.size.icon,
                c.text,
            );
            tooltip(more, "More options", None).clicked()
        } else {
            more.clicked()
        };
        if clicked {
            Popup::toggle_id(ui.ctx(), menu_id);
        }
    }
    if response.secondary_clicked() {
        Popup::open_id(ui.ctx(), menu_id);
    }
    if response.clicked() && !renaming {
        out.push(HomeAction::Open(Some(project.path.clone())));
    }
    card_menu(ui, menu_id, more_rect, project, &shown, view.renaming, out);
}

/// The card's menu: open, rename, duplicate, show in the file manager,
/// take off the list, move to the Trash.
fn card_menu(
    ui: &Ui,
    menu_id: Id,
    anchor: Rect,
    project: &Project,
    shown: &str,
    renaming: &mut Option<(PathBuf, NameEdit)>,
    out: &mut Vec<HomeAction>,
) {
    let theme = Theme::of(ui);
    let path = &project.path;
    Popup::new(menu_id, ui.ctx().clone(), anchor, ui.layer_id())
        .open_memory(None)
        .kind(PopupKind::Menu)
        .layout(Layout::top_down_justified(Align::Min))
        .frame(popup_frame(ui))
        .close_behavior(PopupCloseBehavior::CloseOnClick)
        .align(RectAlign::BOTTOM_END)
        .gap(theme.space.xs)
        .width(theme.size.menu_width)
        .show(|ui| {
            ui.spacing_mut().item_spacing = vec2(0.0, 1.0);
            ui.set_width(theme.size.menu_width - theme.space.xs * 2.0);
            let item = |ui: &mut Ui, label: &str, icon: &str| -> Response {
                ui.add(MenuItem::new(label).icon(icon))
            };
            if item(ui, "Open", icons::ARROW_SQUARE_OUT).clicked() {
                out.push(HomeAction::Open(Some(path.clone())));
            }
            if item(ui, "Rename", icons::PENCIL_SIMPLE).clicked() {
                *renaming = Some((path.clone(), NameEdit::new(shown)));
            }
            if item(ui, "Duplicate", icons::COPY).clicked() {
                out.push(HomeAction::Duplicate(path.clone()));
            }
            menu_separator(ui);
            if item(ui, reveal_label(), icons::FOLDER_OPEN).clicked() {
                out.push(HomeAction::Reveal(path.clone()));
            }
            if project.is_elsewhere() && item(ui, "Remove from this list", icons::X).clicked() {
                out.push(HomeAction::Forget(path.clone()));
            }
            menu_separator(ui);
            let trash = format!("Move to {}", trash_name());
            if ui
                .add(MenuItem::new(&trash).icon(icons::TRASH).danger(true))
                .clicked()
            {
                out.push(HomeAction::Trash(path.clone()));
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_names_are_shortened_for_the_back_button() {
        assert_eq!(shortened("Teaser", 28), "Teaser");
        assert_eq!(shortened("abcdefghij", 5), "abcd…");
        assert_eq!(shortened("abc defghij", 5), "abc…");
    }
}
