//! The Keyboard shortcuts panel (Help, ⌃⇧?): every command by category with
//! its key, searchable, and marked where the key is not Figma's.
//!
//! The list itself is the [`ShortcutList`] widget, fed by
//! [`shortcut_entries`], which reads the command table: it is the one list,
//! and the settings window and the editable version of it use the same two.
//! This file is the dialog around it: whether it is open, what is typed in
//! its search field, and the keys that close it. While it is open the
//! keyboard is its own, as for the Actions panel (see
//! [`Keyboard`](crate::commands::Keyboard)).

use egui::{Context, Id, RichText};

use crate::{
    commands::{Category, CommandId},
    theme::Theme,
    widgets::{ModalFrame, ShortcutEntry, ShortcutList},
};

/// The panel's width, in a window that has the room.
const WIDTH: f32 = 560.0;

/// What the panel says over the list.
const INTRO: &str = "These are the keys of the editor. They are Figma's, except the ones marked.";

/// The one entry of the ten commands that set the opacity, instead of ten
/// lines: the keys 1 to 9 and 0 (two quick presses make 15%, 25% and so on).
const OPACITY_NAME: &str = "Set opacity (1 is 10%, 0 is 100%)";
const OPACITY_KEYS: &str = "1 to 9, 0";

/// Every command as a line of the list, by category in menu order, with its
/// key as written on this computer. A command that has no key is listed
/// too, so that it can be looked for; the ten that set the opacity are one
/// line, and the ones whose key is not Figma's say why (see
/// [`CommandId::figma_difference`]).
pub fn shortcut_entries() -> Vec<ShortcutEntry> {
    let mut entries = Vec::new();
    for category in Category::ALL {
        for id in CommandId::ALL
            .iter()
            .copied()
            .filter(|id| id.category() == category)
        {
            let (name, keys) = if id.opacity_digit().is_some() {
                // The first of them stands for all ten.
                if id != CommandId::Opacity10 {
                    continue;
                }
                (OPACITY_NAME.to_owned(), Some(OPACITY_KEYS.to_owned()))
            } else {
                (id.name().to_owned(), id.shortcut_label())
            };
            entries.push(ShortcutEntry {
                category: category.label(),
                name,
                keys,
                differs: id.figma_difference().map(str::to_owned),
            });
        }
    }
    entries
}

/// The Keyboard shortcuts panel: whether it is open and what is typed into
/// its search field.
#[derive(Clone, Debug, Default)]
pub struct ShortcutsPanel {
    open: bool,
    query: String,
    /// Give the search field the keyboard focus on the next frame.
    focus: bool,
}

impl ShortcutsPanel {
    /// Opens the panel with an empty search.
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

    /// Whether the panel is showing.
    pub fn is_open(&self) -> bool {
        self.open
    }

    /// What is typed into the search field.
    pub fn query(&self) -> &str {
        &self.query
    }

    /// Puts `query` in the search field, as if it was typed.
    pub fn set_query(&mut self, query: &str) {
        query.clone_into(&mut self.query);
    }

    /// Draws the panel if it is open, centred over the window. The close
    /// button, Escape, a click outside it and its own key close it.
    pub fn show(&mut self, ctx: &Context, entries: &[ShortcutEntry]) {
        if !self.open {
            return;
        }
        let theme = Theme::of_ctx(ctx);
        let search = Id::unique("moshionly-shortcuts-search");
        let window = ctx.content_rect();
        let width = WIDTH.min((window.width() - theme.space.xxxl * 2.0).max(280.0));
        // The list takes what the window leaves under the title, the search
        // field and the margins, but never less than a few lines.
        let height = (window.height() - 260.0).clamp(140.0, 520.0);

        // The key that opens it closes it. A shortcut does not run while
        // the panel has the keyboard, so it is read here.
        let key = CommandId::ShowShortcuts.shortcut();
        let mut toggled = key.is_some_and(|key| ctx.input_mut(|i| i.consume_shortcut(&key)));

        let response = ModalFrame::new("Keyboard shortcuts")
            .width(width)
            .show(ctx, |ui| {
                ui.label(
                    RichText::new(INTRO)
                        .font(theme.small())
                        .color(theme.color.text_secondary),
                );
                ShortcutList::new(entries, &mut self.query)
                    .search_id(search)
                    .max_height(height)
                    .show(ui);
            });
        if std::mem::take(&mut self.focus) {
            ctx.memory_mut(|memory| memory.request_focus(search));
        }
        toggled |= response.close_requested;
        if toggled {
            // Leave focus on the closed field and Ctrl+Z does nothing until
            // the canvas is clicked.
            ctx.memory_mut(|memory| memory.surrender_focus(search));
            self.close();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_command_is_listed_by_category_in_menu_order() {
        let entries = shortcut_entries();
        // Every command is a line, the ten of the opacity are one.
        assert_eq!(entries.len(), CommandId::ALL.len() - 9);
        // The headings follow the menus, each once.
        let mut headings: Vec<&str> = Vec::new();
        for entry in &entries {
            if headings.last() != Some(&entry.category) {
                assert!(!headings.contains(&entry.category), "{}", entry.category);
                headings.push(entry.category);
            }
        }
        let expected: Vec<&str> = Category::ALL.iter().map(|c| c.label()).collect();
        assert_eq!(headings, expected);
    }

    #[test]
    fn the_keys_are_written_as_the_menus_write_them() {
        let entries = shortcut_entries();
        let line = |name: &str| entries.iter().find(|entry| entry.name == name).unwrap();
        assert_eq!(
            line("Undo").keys,
            CommandId::Undo.shortcut_label(),
            "the same text as the menus"
        );
        assert_eq!(line("Star").keys, None, "no key, still listed");
        assert_eq!(line(OPACITY_NAME).keys.as_deref(), Some("1 to 9, 0"));
        assert!(
            line("Keyboard shortcuts")
                .keys
                .as_deref()
                .is_some_and(|keys| keys.ends_with('?'))
        );
    }

    #[test]
    fn the_keys_that_are_not_figmas_are_marked_and_say_why() {
        let entries = shortcut_entries();
        let mut marked: Vec<&str> = entries
            .iter()
            .filter(|entry| entry.differs.is_some())
            .map(|entry| entry.name.as_str())
            .collect();
        marked.sort_unstable();
        assert_eq!(
            marked,
            [
                "Loop playback",
                "Scene",
                "Switch between Design and Animate"
            ]
        );
        for entry in entries.iter().filter(|entry| entry.differs.is_some()) {
            assert!(entry.differs.as_deref().is_some_and(|why| !why.is_empty()));
        }
    }
}
