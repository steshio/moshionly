//! The Actions panel: every command of the app, and the projects opened
//! lately, in one place.
//!
//! It opens above the tool bar, from the Actions tile at the bar's end or
//! with ⌘P (⌘K too), and has a search field that has the keyboard as soon as
//! it opens. With nothing typed it reads as the menus of other apps do: the
//! categories on the left and the commands of the highlighted one on the
//! right, with their icons, shortcuts and check marks, greyed out with the
//! reason as a tooltip when they cannot run, and the recent projects under
//! File. With something typed it is a flat list of what matches, commands
//! of every category and projects by their file name, best match first: the
//! arrow keys move through it and Enter runs the highlighted line.
//!
//! Escape, a click outside and choosing a line close it. While it is open
//! the keyboard is its own (see [`Keyboard`](crate::commands::Keyboard)).
//! [`ActionsPanel`] holds what the panel remembers between frames and
//! [`ActionsPanel::show`] draws it and says what was chosen.

use std::path::{Path, PathBuf};

use egui::{
    Align2, Area, Color32, Context, Frame, Id, Key, Modal, Modifiers, Order, Rect, Response,
    ScrollArea, Sense, Ui, UiKind, Vec2, pos2,
};

use super::{LayoutStyle, parts::command_row_lit};
use crate::{
    commands::{Category, CommandId, CommandRegistry},
    theme::{Theme, ThemeMode, icons},
    widgets::{
        MenuItem, TextField, empty_state, menu_heading, menu_separator, popup_frame, tooltip,
    },
};

/// What the search field says while it is empty.
const SEARCH_HINT: &str = "Search actions…";

/// How many recent projects are listed under File when nothing is typed.
const RECENT_SHOWN: usize = 5;

/// Width of the category column.
const CATEGORY_WIDTH: f32 = 128.0;
/// Width of the command column: room for its longest line, a name, a gap and
/// a shortcut ("Switch between Design and Animate", about 284 points). A
/// line wider than the column sticks out of it, and the hover colour and
/// hairlines of the others stop short of it.
const COMMAND_WIDTH: f32 = 288.0;

/// Most rows of the list of matches shown before it scrolls.
const VISIBLE_ROWS: f32 = 9.5;

/// Fewest lines the panel is drawn with, however little room the window
/// leaves: it scrolls rather than shrink below them. Room for every
/// category, which are listed down the left whatever the window.
const LEAST_ROWS: f32 = Category::ALL.len() as f32;

/// Most rows of a category shown before its commands scroll: File with its
/// commands and five recent projects fits, and the panel stays a panel over
/// the canvas rather than a wall across it.
const CATEGORY_ROWS: f32 = 18.0;

/// What the panel needs to know about the window to draw its lines.
pub struct ActionsView<'a> {
    /// Which commands are enabled, and what they are called right now.
    pub commands: &'a CommandRegistry,
    /// Projects opened lately, the most recent first.
    pub recent: &'a [PathBuf],
    /// The theme choice, for the check marks.
    pub theme_mode: ThemeMode,
    /// Said about following the system when the system does not say whether
    /// it is light or dark.
    pub system_theme_hint: Option<&'a str>,
    /// Floating or docked panels, for the check marks.
    pub layout: LayoutStyle,
    /// Whether the rulers are showing.
    pub rulers: bool,
    /// Whether the guides are showing.
    pub guides_shown: bool,
    /// Whether the guides are locked.
    pub guides_locked: bool,
    /// Whether playback loops.
    pub looping: bool,
}

/// What was chosen in the panel.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Chosen {
    /// A command.
    Command(CommandId),
    /// A recent project, to open.
    Recent(PathBuf),
}

/// One line of the list of matches.
#[derive(Clone, Copy)]
enum Entry<'a> {
    Command(CommandId),
    Recent(&'a Path),
}

impl Entry<'_> {
    /// What choosing the line does, or nothing for a command that cannot
    /// run.
    fn chosen(&self, commands: &CommandRegistry) -> Option<Chosen> {
        match self {
            Self::Command(id) => commands.is_enabled(*id).then_some(Chosen::Command(*id)),
            Self::Recent(path) => Some(Chosen::Recent(path.to_path_buf())),
        }
    }
}

/// The Actions panel's state: whether it is open, what is typed, which
/// category and which match is highlighted.
#[derive(Clone, Debug)]
pub struct ActionsPanel {
    open: bool,
    query: String,
    /// The category whose commands show while nothing is typed.
    category: Category,
    /// The highlighted line of the list of matches.
    highlighted: usize,
    /// Give the search field keyboard focus on the next frame.
    focus: bool,
    /// Scroll the highlighted line into view on the next frame.
    reveal: bool,
}

impl Default for ActionsPanel {
    fn default() -> Self {
        Self {
            open: false,
            query: String::new(),
            category: Category::File,
            highlighted: 0,
            focus: false,
            reveal: false,
        }
    }
}

impl ActionsPanel {
    /// Opens the panel with an empty search, on the File commands.
    pub fn open(&mut self) {
        *self = Self {
            open: true,
            focus: true,
            ..Self::default()
        };
    }

    /// Closes the panel.
    pub fn close(&mut self) {
        self.open = false;
    }

    /// Opens the panel if it is closed and closes it if it is open.
    pub fn toggle(&mut self) {
        if self.open {
            self.close();
        } else {
            self.open();
        }
    }

    /// Whether the panel is showing.
    pub fn is_open(&self) -> bool {
        self.open
    }

    /// What is typed into the search field.
    pub fn query(&self) -> &str {
        &self.query
    }

    /// The category whose commands show while nothing is typed.
    pub fn category(&self) -> Category {
        self.category
    }

    /// Whether something is typed, which turns the panel into a list of
    /// matches.
    fn searching(&self) -> bool {
        !self.query.trim().is_empty()
    }

    /// Moves the highlight by `step` lines through `count` matches, wrapping
    /// round at both ends.
    fn step(&mut self, step: isize, count: usize) {
        self.highlighted = wrapped(self.highlighted, step, count);
        self.reveal = true;
    }

    /// Draws the panel if it is open, centred just above the tool bar `bar`
    /// (or just under it, when the window leaves too little room above, as
    /// the menu of a tool group does) and inside `room`, the part of the
    /// window it may cover (not the top bar), and handles its keys: arrows move the highlight, Enter runs the
    /// highlighted match, Escape or a click outside closes. Returns what was
    /// chosen; the panel closes itself when something is.
    pub fn show(
        &mut self,
        ctx: &Context,
        bar: Rect,
        room: Rect,
        view: &ActionsView<'_>,
    ) -> Option<Chosen> {
        if !self.open {
            return None;
        }
        let theme = Theme::of_ctx(ctx);
        let searching = self.searching();
        let results = if searching {
            matches(&self.query, view)
        } else {
            Vec::new()
        };
        self.highlighted = self.highlighted.min(results.len().saturating_sub(1));

        let id = Id::unique("moshionly-actions-panel");
        let field_id = id.with("search");

        // Take the navigation keys before the search field sees them (its
        // Enter would end the typing), but only while the search field has
        // the keyboard. A line reached with Tab keeps its own Enter, as a
        // button does anywhere else, and so do the arrow keys. With nothing
        // typed there is no list to move through, but Enter is still taken
        // so that the field keeps the keyboard.
        let own = ctx.memory(|memory| memory.has_focus(field_id));
        let mut chosen = None;
        if own {
            let (down, up, enter) = ctx.input_mut(|i| {
                (
                    i.count_and_consume_key(Modifiers::NONE, Key::ArrowDown),
                    i.count_and_consume_key(Modifiers::NONE, Key::ArrowUp),
                    i.consume_key(Modifiers::NONE, Key::Enter),
                )
            });
            if searching {
                if down != up {
                    self.step(down as isize - up as isize, results.len());
                }
                if enter {
                    chosen = results
                        .get(self.highlighted)
                        .and_then(|entry| entry.chosen(view.commands));
                }
            }
        }

        // Centred over the bar, its bottom edge a gap above the bar, or under
        // it when the room above is too small for a few lines and the room
        // below is larger. The area keeps it inside the window.
        let gap = theme.space.md;
        let chrome = theme.size.control + column_gap(theme) + theme.space.xs * 2.0;
        let least = chrome + row_height(theme) * LEAST_ROWS;
        let above = bar.top() - gap - room.top();
        let below = room.bottom() - bar.bottom() - gap;
        let beneath = above < least && below > above;
        let (anchor, pivot, available) = if beneath {
            (
                pos2(bar.center().x, bar.bottom() + gap),
                Align2::CENTER_TOP,
                below,
            )
        } else {
            (
                pos2(bar.center().x, bar.top() - gap),
                Align2::CENTER_BOTTOM,
                above,
            )
        };
        let area = Area::new(id)
            .kind(UiKind::Modal)
            .sense(Sense::hover())
            .order(Order::Foreground)
            .interactable(true)
            .pivot(pivot)
            .fixed_pos(anchor)
            .constrain_to(room);
        let modal = Modal::new(id)
            .area(area)
            // A click outside closes the panel and goes no further; the
            // window is left as it is.
            .backdrop_color(Color32::TRANSPARENT)
            .frame(Frame::NONE)
            .show(ctx, |ui| {
                popup_frame(ui).show(ui, |ui| {
                    ui.set_width(CATEGORY_WIDTH + column_gap(theme) + COMMAND_WIDTH);
                    ui.spacing_mut().item_spacing = Vec2::new(0.0, 1.0);
                    self.search_field(ui, field_id);
                    menu_separator(ui);
                    // What the window leaves for the lines, once the search
                    // field and the frame are drawn.
                    let header = ui.cursor().top() - ui.min_rect().top();
                    let lines = (available - theme.space.sm - header - theme.space.xs * 2.0)
                        .max(row_height(theme) * LEAST_ROWS);
                    if searching {
                        self.list_of_matches(ui, view, &results, lines)
                    } else {
                        self.categories(ui, view, lines)
                    }
                })
            });
        let closed = modal.should_close();
        if let Some(picked) = modal.inner.inner {
            chosen = Some(picked);
        }

        if chosen.is_some() || closed {
            // Leave focus on the closed field and Ctrl+Z does nothing until
            // the canvas is clicked.
            ctx.memory_mut(|m| m.surrender_focus(field_id));
            self.close();
        }
        chosen
    }

    /// The search field, with the keyboard focus on the frame the panel
    /// opens.
    fn search_field(&mut self, ui: &mut Ui, field_id: Id) {
        let before = self.query.clone();
        TextField::new(&mut self.query)
            .hint(SEARCH_HINT)
            .icon(icons::MAGNIFYING_GLASS)
            .id(field_id)
            .show(ui);
        if self.query != before {
            self.highlighted = 0;
            self.reveal = true;
        }
        if std::mem::take(&mut self.focus) {
            ui.memory_mut(|m| m.request_focus(field_id));
        }
    }

    /// Nothing typed: the categories on the left, the commands of the
    /// highlighted category on the right and, under File, the recent
    /// projects after the commands. Returns what was chosen.
    fn categories(&mut self, ui: &mut Ui, view: &ActionsView<'_>, room: f32) -> Option<Chosen> {
        let theme = Theme::of(ui);
        let mut active = self.category;
        let mut chosen = None;

        // Tall enough for the longest category, so the panel does not change
        // size as the pointer moves down the categories.
        let row = row_height(theme);
        let longest = Category::ALL
            .iter()
            .map(|category| listed_in(*category).count())
            .max()
            .unwrap_or(0);
        // Room for the recent projects under the File commands too.
        let recent = view.recent.len().min(RECENT_SHOWN);
        let with_recent = if recent > 0 {
            listed_in(Category::File).count() + recent + 2
        } else {
            0
        };
        // A long category, or a window too short for it, scrolls the
        // commands.
        let height = (longest.max(with_recent) as f32 * row)
            .min(CATEGORY_ROWS * row)
            .min(room);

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
            ui.add_space(column_gap(theme));
            ui.vertical(|ui| {
                ui.set_width(COMMAND_WIDTH);
                ScrollArea::vertical()
                    .max_height(height)
                    .id_salt("actions-commands")
                    .show(ui, |ui| {
                        for id in listed_in(active) {
                            let row = command_line(ui, id, view, false);
                            if row.clicked() {
                                chosen = Some(Chosen::Command(id));
                            }
                        }
                        if active == Category::File && !view.recent.is_empty() {
                            menu_separator(ui);
                            menu_heading(ui, "Recent");
                            for path in view.recent.iter().take(RECENT_SHOWN) {
                                if recent_line(ui, path, false).clicked() {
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

        self.category = active;
        chosen
    }

    /// Something typed: a flat list of what matches, commands of every
    /// category and then the projects, with the highlighted line lit.
    fn list_of_matches(
        &mut self,
        ui: &mut Ui,
        view: &ActionsView<'_>,
        results: &[Entry<'_>],
        room: f32,
    ) -> Option<Chosen> {
        let theme = Theme::of(ui);
        if results.is_empty() {
            empty_state(
                ui,
                icons::MAGNIFYING_GLASS,
                "No actions found",
                "Nothing matches what you typed.",
                None,
            );
            return None;
        }
        let mut chosen = None;
        let mut recent_heading = false;
        let reveal = std::mem::take(&mut self.reveal);
        ScrollArea::vertical()
            .max_height((row_height(theme) * VISIBLE_ROWS).min(room))
            .id_salt("actions-matches")
            .show(ui, |ui| {
                for (index, entry) in results.iter().enumerate() {
                    let lit = index == self.highlighted;
                    let response = match entry {
                        Entry::Command(id) => {
                            let response = command_line(ui, *id, view, lit);
                            if response.clicked() {
                                chosen = Some(Chosen::Command(*id));
                            }
                            response
                        }
                        Entry::Recent(path) => {
                            if !std::mem::replace(&mut recent_heading, true) {
                                menu_heading(ui, "Recent");
                            }
                            let response = recent_line(ui, path, lit);
                            if response.clicked() {
                                chosen = Some(Chosen::Recent(path.to_path_buf()));
                            }
                            response
                        }
                    };
                    if lit && reveal {
                        response.scroll_to_me(None);
                    }
                }
            });
        chosen
    }
}

/// Room between the category column and the command column: a hairline with
/// a little air each side.
fn column_gap(theme: &Theme) -> f32 {
    theme.space.xs * 2.0 + 1.0
}

/// Height of a line with the point of space below it.
fn row_height(theme: &Theme) -> f32 {
    theme.size.list_row + 1.0
}

/// Whether the panel lists `id`. Not the Actions command itself: the panel
/// is what it opens, and choosing it would only close the panel and open it
/// again.
fn listed(id: CommandId) -> bool {
    id != CommandId::Actions
}

/// The commands of `category` the panel lists, in menu order.
fn listed_in(category: Category) -> impl Iterator<Item = CommandId> {
    CommandId::ALL
        .iter()
        .copied()
        .filter(move |id| id.category() == category && listed(*id))
}

/// The line of a command: its icon, name and shortcut, a check mark when it
/// is a switch, greyed out with the reason when it cannot run.
fn command_line(ui: &mut Ui, id: CommandId, view: &ActionsView<'_>, lit: bool) -> Response {
    let row = command_row_lit(ui, id, view.commands, checked(id, view), lit);
    match view.system_theme_hint {
        Some(hint) if id == CommandId::ThemeSystem => row.on_hover_text(hint),
        _ if id == CommandId::ShowRulers => row.on_hover_text(
            "Hides only the rulers. Guides stay until you hide them with Show guides.",
        ),
        _ => row,
    }
}

/// The line of a recent project: its file name, and where it is as the
/// tooltip.
fn recent_line(ui: &mut Ui, path: &Path, lit: bool) -> Response {
    let name = file_name(path);
    let response = ui.add(MenuItem::new(&name).icon(icons::FILE).highlighted(lit));
    tooltip(response, &path.display().to_string(), None)
}

/// A project's file name, for its line and for matching what was typed.
fn file_name(path: &Path) -> String {
    path.file_name().map_or_else(
        || path.display().to_string(),
        |name| name.to_string_lossy().into_owned(),
    )
}

/// Whether a command is a switch that is on or off right now, for its check
/// mark: the theme and layout that are chosen, the rulers and guides that
/// show, and playback that loops.
fn checked(id: CommandId, view: &ActionsView<'_>) -> Option<bool> {
    match id {
        CommandId::ThemeSystem => Some(view.theme_mode == ThemeMode::System),
        CommandId::ThemeLight => Some(view.theme_mode == ThemeMode::Light),
        CommandId::ThemeDark => Some(view.theme_mode == ThemeMode::Dark),
        CommandId::LayoutFloating => Some(view.layout == LayoutStyle::Floating),
        CommandId::LayoutDocked => Some(view.layout == LayoutStyle::Docked),
        CommandId::ShowRulers => Some(view.rulers),
        CommandId::ShowGuides => Some(view.guides_shown),
        CommandId::LockGuides => Some(view.guides_locked),
        CommandId::ToggleLoop => Some(view.looping),
        _ => None,
    }
}

/// What matches the words typed: the commands, best match first, then the
/// recent projects whose file names have every word, most recent first.
fn matches<'a>(query: &str, view: &ActionsView<'a>) -> Vec<Entry<'a>> {
    let mut found: Vec<Entry<'a>> = view
        .commands
        .search(query)
        .into_iter()
        .filter(|id| listed(*id))
        .map(Entry::Command)
        .collect();
    let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
    found.extend(
        view.recent
            .iter()
            .filter(|path| {
                let name = file_name(path).to_lowercase();
                words.iter().all(|word| name.contains(word.as_str()))
            })
            .map(|path| Entry::Recent(path.as_path())),
    );
    found
}

fn category_icon(category: Category) -> &'static str {
    match category {
        Category::File => icons::FILE,
        Category::Edit => icons::PEN_NIB,
        Category::Arrange => icons::ALIGN_LEFT,
        Category::View => icons::EYE,
        Category::Playback => icons::PLAY,
        Category::Tools => icons::CURSOR,
        Category::Help => icons::QUESTION,
    }
}

/// The index `step` lines from `index` in a list of `count`, wrapping round.
fn wrapped(index: usize, step: isize, count: usize) -> usize {
    if count == 0 {
        return 0;
    }
    (index as isize + step).rem_euclid(count as isize) as usize
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_highlight_wraps_round_the_list() {
        assert_eq!(wrapped(0, 1, 5), 1);
        assert_eq!(wrapped(4, 1, 5), 0);
        assert_eq!(wrapped(0, -1, 5), 4);
        assert_eq!(wrapped(2, -7, 5), 0);
        assert_eq!(wrapped(3, 1, 0), 0);
    }

    #[test]
    fn opening_starts_a_fresh_search_on_the_file_commands() {
        let mut panel = ActionsPanel::default();
        assert!(!panel.is_open());
        panel.toggle();
        assert!(panel.is_open());
        panel.query.push_str("zoom");
        panel.step(2, 4);
        panel.category = Category::View;
        assert_eq!(panel.highlighted, 2);
        panel.toggle();
        assert!(!panel.is_open());
        panel.open();
        assert_eq!(panel.query(), "");
        assert_eq!(panel.highlighted, 0);
        assert_eq!(panel.category(), Category::File);
    }

    #[test]
    fn spaces_alone_are_not_a_search() {
        let mut panel = ActionsPanel::default();
        panel.open();
        panel.query = "   ".to_owned();
        assert!(!panel.searching());
        panel.query = " zoom".to_owned();
        assert!(panel.searching());
    }

    #[test]
    fn the_panel_does_not_list_the_command_that_opens_it() {
        assert!(!listed(CommandId::Actions));
        assert!(listed_in(Category::View).all(|id| id != CommandId::Actions));
        // Everything else is listed, so nothing the old main menu had is lost.
        let listed_count = Category::ALL
            .iter()
            .map(|category| listed_in(*category).count())
            .sum::<usize>();
        assert_eq!(listed_count, CommandId::ALL.len() - 1);
    }

    #[test]
    fn projects_match_by_file_name_after_the_commands() {
        let commands = CommandRegistry::new();
        let recent = [
            PathBuf::from("/work/Teaser launch.moshi"),
            PathBuf::from("/work/Copy of poster.moshi"),
        ];
        let view = ActionsView {
            commands: &commands,
            recent: &recent,
            theme_mode: ThemeMode::System,
            system_theme_hint: None,
            layout: LayoutStyle::Docked,
            rulers: false,
            guides_shown: true,
            guides_locked: false,
            looping: false,
        };
        let names = |query: &str| -> Vec<String> {
            matches(query, &view)
                .iter()
                .map(|entry| match entry {
                    Entry::Command(id) => id.name().to_owned(),
                    Entry::Recent(path) => file_name(path),
                })
                .collect()
        };
        // Every word has to be in the file name, whatever its case.
        assert_eq!(names("TEASER launch"), ["Teaser launch.moshi"]);
        assert_eq!(names("poster"), ["Copy of poster.moshi"]);
        // "moshi" is in each file name and in no command.
        assert_eq!(
            names("moshi"),
            ["Teaser launch.moshi", "Copy of poster.moshi"]
        );
        // A word that is a command and is in a file name finds the commands
        // first and then the project.
        let found = names("copy");
        assert_eq!(
            found.last().map(String::as_str),
            Some("Copy of poster.moshi")
        );
        assert!(found.len() > 1 && found[0] == "Copy", "{found:?}");
        // The Actions command itself is not offered.
        assert!(names("actions").iter().all(|name| name != "Actions"));
    }
}
