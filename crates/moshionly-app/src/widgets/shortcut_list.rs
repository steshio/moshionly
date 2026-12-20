//! The list of keyboard shortcuts: a search field and, under it, every
//! command by category with its key.
//!
//! It is the one list of keys. The Keyboard shortcuts panel shows it, and the
//! settings window and the editable version of the list build on it, so none
//! of them draws a second one. Like every widget here it knows nothing about
//! commands: it is given [`ShortcutEntry`] lines, in the order to show them,
//! and the text being searched for, and it paints them. This version only
//! reads; an entry that differs from Figma's key is marked, with the reason
//! under its name.

use egui::{
    Align2, Color32, Id, Rect, Response, Role, ScrollArea, Sense, Stroke, Ui, Vec2, WidgetInfo,
    pos2,
};

use super::{TextField, empty_state, paint};
use crate::theme::{Theme, corner, icons};

/// What the mark on an entry that differs from Figma says.
pub const DIFFERS_FROM_FIGMA: &str = "Differs from Figma";

/// One line of the list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShortcutEntry {
    /// The heading it is listed under, such as "Edit".
    pub category: &'static str,
    /// What it does, such as "Group selection".
    pub name: String,
    /// Its key as written on this computer, such as `⇧⌘G`, or `None` for a
    /// command that has no key.
    pub keys: Option<String>,
    /// Why its key is not Figma's, when it is not: a sentence. The entry is
    /// marked and the sentence is written under its name.
    pub differs: Option<String>,
}

impl ShortcutEntry {
    /// Whether every word of the search is in the entry's name, heading or
    /// key (or, for the entries that differ from Figma, in the words of the
    /// mark, so that "figma" lists them).
    fn matches(&self, words: &[String]) -> bool {
        let mut text = format!(
            "{} {} {}",
            self.name,
            self.category,
            self.keys.as_deref().unwrap_or_default()
        );
        if self.differs.is_some() {
            text.push(' ');
            text.push_str(DIFFERS_FROM_FIGMA);
        }
        let text = text.to_lowercase();
        words.iter().all(|word| text.contains(word.as_str()))
    }
}

/// The entries that match what was typed, in their order. Nothing typed
/// matches them all.
pub fn matching<'a>(entries: &'a [ShortcutEntry], query: &str) -> Vec<&'a ShortcutEntry> {
    let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
    entries
        .iter()
        .filter(|entry| entry.matches(&words))
        .collect()
}

/// A search field over the list of shortcuts, by category.
///
/// ```ignore
/// ShortcutList::new(&entries, &mut query).max_height(480.0).show(ui);
/// ```
#[must_use = "call show()"]
pub struct ShortcutList<'a> {
    entries: &'a [ShortcutEntry],
    query: &'a mut String,
    search_id: Option<Id>,
    max_height: f32,
}

/// What a [`ShortcutList`] reports back.
pub struct ShortcutListResponse {
    /// The search field's response.
    pub search: Response,
    /// How many entries match what was typed and are listed.
    pub shown: usize,
}

impl<'a> ShortcutList<'a> {
    /// The list of `entries`, filtered by `query`, which the search field
    /// edits.
    pub fn new(entries: &'a [ShortcutEntry], query: &'a mut String) -> Self {
        Self {
            entries,
            query,
            search_id: None,
            max_height: 420.0,
        }
    }

    /// A stable id for the search field, to move the keyboard focus to it
    /// from outside.
    pub fn search_id(mut self, id: Id) -> Self {
        self.search_id = Some(id);
        self
    }

    /// How tall the list may be before it scrolls. It keeps this height
    /// while the search narrows it, so the window around it holds still.
    pub fn max_height(mut self, height: f32) -> Self {
        self.max_height = height;
        self
    }

    /// Draws the search field and the list.
    pub fn show(self, ui: &mut Ui) -> ShortcutListResponse {
        let theme = Theme::of(ui);
        let mut field = TextField::new(self.query)
            .hint("Search shortcuts…")
            .icon(icons::MAGNIFYING_GLASS)
            .clearable(true);
        if let Some(id) = self.search_id {
            field = field.id(id);
        }
        let search = field.show(ui).response;
        ui.add_space(theme.space.xs);

        let found = matching(self.entries, self.query);
        let shown = found.len();
        ScrollArea::vertical()
            .id_salt("shortcut-list")
            .max_height(self.max_height)
            .min_scrolled_height(self.max_height)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                if found.is_empty() {
                    empty_state(
                        ui,
                        icons::MAGNIFYING_GLASS,
                        "No shortcuts found",
                        "Nothing matches what you typed.",
                        None,
                    );
                    return;
                }
                let mut heading = None;
                for entry in found {
                    if heading != Some(entry.category) {
                        heading = Some(entry.category);
                        category_heading(ui, entry.category);
                    }
                    entry_row(ui, entry);
                }
            });
        ShortcutListResponse { search, shown }
    }
}

/// The heading of a category.
fn category_heading(ui: &mut Ui, text: &str) {
    let theme = Theme::of(ui);
    let (rect, response) = ui.allocate_exact_size(
        Vec2::new(ui.available_width(), theme.size.control + theme.space.sm),
        Sense::hover(),
    );
    response.widget_info(|| WidgetInfo::labeled(Role::Heading, true, text));
    paint::text_in(
        ui,
        Rect::from_min_max(
            pos2(rect.left() + theme.space.md, rect.top() + theme.space.sm),
            rect.max,
        ),
        Align2::LEFT_CENTER,
        text,
        theme.small_medium(),
        theme.color.text_secondary,
    );
}

/// One entry: its name, the mark when it differs from Figma, the key at the
/// right edge, and the reason under the name.
fn entry_row(ui: &mut Ui, entry: &ShortcutEntry) {
    let theme = Theme::of(ui);
    let c = &theme.color;
    let width = ui.available_width();
    let pad = theme.space.md;

    let keys = paint::line(
        ui,
        entry.keys.as_deref().unwrap_or("–"),
        theme.small(),
        Color32::PLACEHOLDER,
    );
    let keys_ink = if entry.keys.is_some() {
        c.text_secondary
    } else {
        c.text_tertiary
    };
    let mark = entry.differs.as_ref().map(|_| {
        paint::line(
            ui,
            DIFFERS_FROM_FIGMA,
            theme.caption(),
            Color32::PLACEHOLDER,
        )
    });
    // The room the name and the mark have, before the key.
    let text_width = (width - pad * 2.0 - keys.size().x - theme.space.xl).max(40.0);
    let reason = entry.differs.as_ref().map(|reason| {
        paint::wrapped(
            ui,
            reason,
            theme.small(),
            Color32::PLACEHOLDER,
            text_width,
            3,
        )
    });
    let height = theme.size.list_row
        + reason
            .as_ref()
            .map_or(0.0, |galley| galley.size().y + theme.space.sm);

    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
    let name = match &entry.keys {
        Some(keys) => format!("{}, {keys}", entry.name),
        None => format!("{}, no key", entry.name),
    };
    response.widget_info(|| {
        let name = match &entry.differs {
            Some(reason) => format!("{name}. {DIFFERS_FROM_FIGMA}: {reason}"),
            None => name.clone(),
        };
        WidgetInfo::labeled(Role::ListItem, true, name)
    });
    if !ui.is_rect_visible(rect) {
        return;
    }

    let first_line = Rect::from_min_size(rect.min, Vec2::new(width, theme.size.list_row));
    // The key, at the right edge.
    let key_area = Rect::from_min_max(
        first_line.min,
        pos2(first_line.right() - pad, first_line.bottom()),
    );
    let key_at = Align2::RIGHT_CENTER
        .align_size_within_rect(keys.size(), key_area)
        .min;
    ui.painter().galley(paint::snap(key_at), keys, keys_ink);

    // The name, cut short if it would run into the mark or the key.
    let mark_room = mark.as_ref().map_or(0.0, |galley| {
        galley.size().x + theme.space.md * 2.0 + theme.space.sm
    });
    let name_galley = paint::elided(
        ui,
        &entry.name,
        theme.body(),
        c.text,
        (text_width - mark_room).max(40.0),
    );
    let name_size = name_galley.size();
    paint::galley_in(
        ui.painter(),
        Rect::from_min_max(
            pos2(first_line.left() + pad, first_line.top()),
            pos2(first_line.right() - pad, first_line.bottom()),
        ),
        Align2::LEFT_CENTER,
        name_galley,
    );

    // The mark: a small neutral label after the name.
    if let Some(mark) = mark {
        let size = mark.size() + Vec2::new(theme.space.md * 2.0, theme.space.xxs * 2.0);
        let at = pos2(
            first_line.left() + pad + name_size.x + theme.space.sm,
            first_line.center().y - size.y / 2.0,
        );
        let pill = Rect::from_min_size(at, size);
        ui.painter().rect(
            pill,
            corner(theme.radius.full),
            c.well,
            Stroke::new(1.0, c.border),
            egui::StrokeKind::Inside,
        );
        ui.painter().galley(
            paint::snap(pill.center() - mark.size() / 2.0),
            mark,
            c.text_secondary,
        );
    }

    // The reason, under the name.
    if let Some(reason) = reason {
        ui.painter().galley(
            paint::snap(pos2(
                first_line.left() + pad,
                first_line.bottom() - theme.space.xxs,
            )),
            reason,
            c.text_secondary,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(category: &'static str, name: &str, keys: Option<&str>) -> ShortcutEntry {
        ShortcutEntry {
            category,
            name: name.to_owned(),
            keys: keys.map(str::to_owned),
            differs: None,
        }
    }

    fn names(entries: &[&ShortcutEntry]) -> Vec<String> {
        entries.iter().map(|entry| entry.name.clone()).collect()
    }

    #[test]
    fn nothing_typed_lists_every_entry_in_order() {
        let entries = [
            entry("Edit", "Undo", Some("⌘Z")),
            entry("View", "Zoom in", None),
        ];
        assert_eq!(names(&matching(&entries, "")), ["Undo", "Zoom in"]);
        assert_eq!(names(&matching(&entries, "   ")), ["Undo", "Zoom in"]);
    }

    #[test]
    fn the_search_needs_every_word_in_the_name_the_heading_or_the_key() {
        let entries = [
            entry("Edit", "Group selection", Some("⌘G")),
            entry("Edit", "Ungroup", Some("⇧⌘G")),
            entry("View", "Zoom in", Some("⌘+")),
        ];
        // The name, whatever the case.
        assert_eq!(
            names(&matching(&entries, "GROUP")),
            ["Group selection", "Ungroup"]
        );
        assert_eq!(names(&matching(&entries, "group sel")), ["Group selection"]);
        // The heading.
        assert_eq!(names(&matching(&entries, "view")), ["Zoom in"]);
        // The key.
        assert_eq!(names(&matching(&entries, "⇧⌘g")), ["Ungroup"]);
        assert!(matching(&entries, "no such thing").is_empty());
    }

    #[test]
    fn figma_lists_the_entries_that_differ_from_it() {
        let mut scene = entry("Tools", "Scene", Some("S"));
        scene.differs = Some("S is the Slice tool in Figma.".to_owned());
        let entries = [entry("Tools", "Select", Some("V")), scene];
        assert_eq!(names(&matching(&entries, "figma")), ["Scene"]);
    }
}
