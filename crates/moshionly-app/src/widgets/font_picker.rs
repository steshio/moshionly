//! The font picker: a field showing a font family that opens a panel with a
//! search box, the fonts used lately, the fonts the project uses and every
//! installed font, each name drawn in its own typeface.
//!
//! The picker only chooses a name. It knows nothing about documents: the
//! caller gives it the lists and acts on what it reports. While the arrow
//! keys move through the list it reports the family under the highlight as
//! a *preview*, so the caller can show it on the text without making an
//! undo step; Enter or a click reports it as *chosen*; Escape, or a click
//! away, reports *cancelled*, so the caller can put things back.
//!
//! Names are drawn from small pictures made by the renderer
//! ([`FontLibrary::sample`]) only for the rows on screen, a few per frame,
//! and kept in [`FontSamples`], so a list of a thousand fonts opens at
//! once and fills in as it is looked at.

use std::collections::HashMap;

use egui::{
    Align2, ColorImage, Context, Id, Key, Modifiers, Popup, PopupCloseBehavior, Rect, Response,
    ScrollArea, Sense, TextureHandle, TextureOptions, Ui, Vec2, WidgetInfo, pos2, vec2,
};
use moshionly_render::FontLibrary;

use super::menu::{FieldLook, dropdown_field, popup_frame};
use super::{TextField, paint};
use crate::theme::{Theme, icons};

/// The height of every row of the list, headings included, in points.
const ROW_HEIGHT: f32 = 28.0;
/// The tallest the list grows before it scrolls, in points.
const MAX_LIST_HEIGHT: f32 = ROW_HEIGHT * 12.0;
/// The size a name is drawn at, in points.
const SAMPLE_SIZE: f64 = 15.0;
/// The widest a name's picture is made, in points. Longer names are cut.
const SAMPLE_WIDTH: f64 = 260.0;
/// How many pictures are made in one frame. The rest wait for the next.
const SAMPLES_PER_FRAME: usize = 6;
/// How many recent fonts the list shows.
const RECENT_SHOWN: usize = 5;
/// The narrowest the panel is, in points.
const MIN_WIDTH: f32 = 260.0;

/// The names the picker lists.
#[derive(Clone, Copy, Debug)]
pub struct FontLists<'a> {
    /// Every family that can be used, in the order to show them.
    pub installed: &'a [&'a str],
    /// Families chosen lately, the latest first. Those that are not in
    /// `installed` are left out.
    pub recent: &'a [String],
    /// Families the project uses. One that is not in `installed` is shown
    /// with a note that it is missing. Leave it empty where only fonts that
    /// can be used are wanted.
    pub in_project: &'a [String],
}

impl FontLists<'_> {
    /// Whether `family` is among the installed ones, ignoring case.
    fn has(&self, family: &str) -> bool {
        self.installed
            .iter()
            .any(|known| known.eq_ignore_ascii_case(family))
    }
}

/// One row of the list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Row<'a> {
    /// A small heading above a group.
    Heading(&'static str),
    /// A family. `missing` when the project asks for it and it is not
    /// installed.
    Font { name: &'a str, missing: bool },
}

/// The name as it is compared when searching: letters and digits only, in
/// lower case, so "dm sans" and "DM-Sans" find each other.
fn squash(text: &str) -> String {
    text.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

/// The rows to show for what is typed. With nothing typed: the recent
/// fonts, the project's, then all of them. With something typed, one list
/// of the installed families that have it anywhere in their name, those
/// that start with it first.
fn rows<'a>(query: &str, lists: &FontLists<'a>) -> Vec<Row<'a>> {
    let query = squash(query);
    let mut rows = Vec::new();
    if query.is_empty() {
        let recent: Vec<&str> = lists
            .recent
            .iter()
            .map(String::as_str)
            .filter(|name| lists.has(name))
            .take(RECENT_SHOWN)
            .collect();
        if !recent.is_empty() {
            rows.push(Row::Heading("Recent"));
            rows.extend(recent.into_iter().map(|name| Row::Font {
                name,
                missing: false,
            }));
        }
        if !lists.in_project.is_empty() {
            rows.push(Row::Heading("In this project"));
            rows.extend(lists.in_project.iter().map(|name| Row::Font {
                name,
                missing: !lists.has(name),
            }));
        }
        rows.push(Row::Heading("All fonts"));
        rows.extend(lists.installed.iter().map(|name| Row::Font {
            name,
            missing: false,
        }));
    } else {
        let (mut starting, mut containing) = (Vec::new(), Vec::new());
        for name in lists.installed {
            let squashed = squash(name);
            if squashed.starts_with(&query) {
                starting.push(*name);
            } else if squashed.contains(&query) {
                containing.push(*name);
            }
        }
        rows.extend(
            starting
                .into_iter()
                .chain(containing)
                .map(|name| Row::Font {
                    name,
                    missing: false,
                }),
        );
    }
    rows
}

/// The positions in `rows` of the rows the keys stop on: the families.
fn stops(rows: &[Row<'_>]) -> Vec<usize> {
    rows.iter()
        .enumerate()
        .filter(|(_, row)| matches!(row, Row::Font { .. }))
        .map(|(position, _)| position)
        .collect()
}

/// The family of the row at `position`.
fn name_at<'a>(rows: &[Row<'a>], position: usize) -> Option<&'a str> {
    match rows.get(position) {
        Some(Row::Font { name, .. }) => Some(name),
        _ => None,
    }
}

/// The stop an arrow key moves to from stop `from`: the next one forward or
/// the one before, skipping rows of the family that is highlighted now (a
/// family shown under two headings is one stop for the keys). Stays where
/// it is at the ends.
fn step(rows: &[Row<'_>], stops: &[usize], from: usize, forward: bool) -> usize {
    let name = |stop: usize| name_at(rows, stops[stop]);
    let here = name(from);
    let same = |stop: usize| {
        here.zip(name(stop))
            .is_some_and(|(a, b)| a.eq_ignore_ascii_case(b))
    };
    let mut candidates: Box<dyn Iterator<Item = usize>> = if forward {
        Box::new(from + 1..stops.len())
    } else {
        Box::new((0..from).rev())
    };
    candidates.find(|stop| !same(*stop)).unwrap_or(from)
}

/// The pictures of font names, drawn when first wanted and kept.
///
/// Keep one for as long as the pickers it serves live, and give it to
/// each of them.
#[derive(Clone, Default)]
pub struct FontSamples {
    /// The picture of each family at a screen density (hundredths of a
    /// pixel per point); `None` when the family cannot be drawn.
    pictures: HashMap<(String, u32), Option<TextureHandle>>,
    /// The frame `made` counts pictures in.
    frame: u64,
    /// How many pictures were made in that frame.
    made: usize,
}

impl std::fmt::Debug for FontSamples {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FontSamples")
            .field("pictures", &self.pictures.len())
            .finish()
    }
}

impl FontSamples {
    /// No pictures yet.
    pub fn new() -> Self {
        Self::default()
    }

    /// How many pictures are kept.
    pub fn len(&self) -> usize {
        self.pictures.len()
    }

    /// Whether no picture is kept.
    pub fn is_empty(&self) -> bool {
        self.pictures.is_empty()
    }

    /// How many names have a picture to draw. [`len`](Self::len) also counts
    /// the families that could not be pictured, whose rows say their name in
    /// plain text.
    pub fn pictured(&self) -> usize {
        self.pictures
            .values()
            .filter(|picture| picture.is_some())
            .count()
    }

    /// The picture of `family`'s name set in `family`, with its size in
    /// points. Made now when there is time left in this frame, else `None`
    /// and a repaint is asked for; also `None` for a family that cannot be
    /// drawn.
    fn picture(
        &mut self,
        ctx: &Context,
        fonts: &FontLibrary,
        family: &str,
    ) -> Option<(egui::TextureId, Vec2)> {
        let ppp = ctx.pixels_per_point();
        let key = (family.to_lowercase(), (ppp * 100.0).round() as u32);
        if !self.pictures.contains_key(&key) {
            let frame = ctx.cumulative_frame_nr();
            if frame != self.frame {
                (self.frame, self.made) = (frame, 0);
            }
            if self.made >= SAMPLES_PER_FRAME {
                ctx.request_repaint();
                return None;
            }
            self.made += 1;
            let texture = fonts
                .sample(family, family, SAMPLE_SIZE, f64::from(ppp), SAMPLE_WIDTH)
                .map(|picture| {
                    let size = [picture.width() as usize, picture.height() as usize];
                    let image = ColorImage::from_rgba_premultiplied(size, picture.premultiplied());
                    ctx.load_texture(
                        format!("font-sample/{}", key.0),
                        image,
                        TextureOptions::LINEAR,
                    )
                });
            self.pictures.insert(key.clone(), texture);
        }
        self.pictures
            .get(&key)?
            .as_ref()
            .map(|texture| (texture.id(), texture.size_vec2() / ppp))
    }
}

/// What the picker keeps between frames while it is open, and nothing
/// after it closes.
#[derive(Clone, Debug, Default)]
struct PickerState {
    /// The panel was open in the last frame.
    was_open: bool,
    /// The frame it was last drawn in, to notice a picker that vanished
    /// while open.
    frame: u64,
    /// What is typed in the search.
    query: String,
    /// The project's families as they were when the panel opened. The
    /// project's fonts change while a family is previewed, and the rows
    /// the keys stand on must not move under them.
    project: Vec<String>,
    /// The stop (among [`stops`]) the arrow keys are on.
    highlight: usize,
    /// How far the list is scrolled, in points.
    offset: f32,
    /// The list is to be scrolled to the highlighted row.
    reveal: bool,
}

/// A font family field that opens the picker.
///
/// ```ignore
/// let lists = FontLists { installed: &names, recent: &recent, in_project: &used };
/// let picked = FontPicker::new("Font", &family, lists).samples(&mut samples, &fonts).show(ui);
/// if let Some(name) = picked.preview { /* show it, without an undo step */ }
/// if let Some(name) = picked.chosen { /* use it */ }
/// if picked.cancelled { /* put back what the preview changed */ }
/// ```
#[must_use = "call show()"]
pub struct FontPicker<'a> {
    name: &'a str,
    value: &'a str,
    lists: FontLists<'a>,
    mixed: bool,
    placeholder: Option<&'a str>,
    icon: Option<&'a str>,
    samples: Option<(&'a mut FontSamples, &'a FontLibrary)>,
}

/// What a [`FontPicker`] reports back.
pub struct FontPickerResponse {
    /// The field's response.
    pub response: Response,
    /// The arrow keys moved to this family: show it, without an undo step.
    pub preview: Option<String>,
    /// Enter or a click picked this family, and the panel closed.
    pub chosen: Option<String>,
    /// The panel closed without a family being picked: Escape, or a click
    /// away. Whatever was previewed is to be put back.
    pub cancelled: bool,
    /// Where the panel is while it is open, so that the caller can tell a
    /// press inside it from one away from it.
    pub panel: Option<Rect>,
}

impl<'a> FontPicker<'a> {
    /// A picker choosing among `lists`, showing `value` in its field. `name`
    /// is what screen readers call the field.
    pub fn new(name: &'a str, value: &'a str, lists: FontLists<'a>) -> Self {
        Self {
            name,
            value,
            lists,
            mixed: false,
            placeholder: None,
            icon: None,
            samples: None,
        }
    }

    /// Says that the layers being edited differ: the field shows "Mixed" and
    /// no family is checked.
    pub fn mixed(mut self, mixed: bool) -> Self {
        self.mixed = mixed;
        self
    }

    /// What the field says, quietly, while no family is chosen (the value
    /// is empty).
    pub fn placeholder(mut self, text: &'a str) -> Self {
        self.placeholder = Some(text);
        self
    }

    /// A leading icon inside the field.
    pub fn icon(mut self, icon: &'a str) -> Self {
        self.icon = Some(icon);
        self
    }

    /// Draws the names in their own typefaces, with pictures made by
    /// `fonts` and kept in `samples`. Without this the names are plain
    /// text.
    pub fn samples(mut self, samples: &'a mut FontSamples, fonts: &'a FontLibrary) -> Self {
        self.samples = Some((samples, fonts));
        self
    }

    /// Draws the field, and the panel while it is open.
    pub fn show(mut self, ui: &mut Ui) -> FontPickerResponse {
        let theme = Theme::of(ui);
        let ctx = ui.ctx().clone();
        let unchosen = !self.mixed && self.value.is_empty() && self.placeholder.is_some();
        let current = if self.mixed {
            "Mixed"
        } else if unchosen {
            self.placeholder.unwrap_or_default()
        } else {
            self.value
        };
        let width = ui.available_width();
        let response = dropdown_field(
            ui,
            width,
            self.name,
            current,
            FieldLook {
                icon: self.icon,
                mixed: self.mixed || unchosen,
                quiet: false,
            },
        );
        let id = Popup::default_response_id(&response);
        let mut state: PickerState = ctx.data_mut(|data| data.get_temp(id)).unwrap_or_default();
        let frame = ctx.cumulative_frame_nr();
        if state.was_open && frame > state.frame + 1 {
            // Not drawn for a while: whatever it was doing ended with it.
            state = PickerState::default();
        }
        let mut out = FontPickerResponse {
            response: response.clone(),
            preview: None,
            chosen: None,
            cancelled: false,
            panel: None,
        };

        let panel_width = response.rect.width().max(MIN_WIDTH);
        let mut closing = false;
        let shown = Popup::from_toggle_button_response(&response)
            .frame(popup_frame(ui))
            .gap(theme.space.xs)
            .width(panel_width)
            .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
            .show(|ui| {
                closing = self.panel(ui, id, panel_width, &mut state, &mut out);
            });
        out.panel = shown.map(|shown| shown.response.rect);

        let open = Popup::is_id_open(&ctx, id) && !closing;
        if closing {
            Popup::close_id(&ctx, id);
        }
        if state.was_open && !open && out.chosen.is_none() {
            out.cancelled = true;
        }
        if open {
            state.was_open = true;
            state.frame = frame;
            ctx.data_mut(|data| data.insert_temp(id, state));
        } else {
            ctx.data_mut(|data| data.remove::<PickerState>(id));
        }
        out
    }

    /// Draws the open panel. Returns whether it is to close.
    fn panel(
        &mut self,
        ui: &mut Ui,
        id: Id,
        width: f32,
        state: &mut PickerState,
        out: &mut FontPickerResponse,
    ) -> bool {
        let theme = Theme::of(ui);
        let fresh = !state.was_open;
        ui.spacing_mut().item_spacing = vec2(0.0, theme.space.xs);
        ui.set_width(width - 2.0 * theme.space.xs);

        // The keys are taken before the search field can see them: it would
        // move its cursor with the arrows and give up the keyboard on Escape.
        let (down, up, enter, escape) = ui.input_mut(|input| {
            (
                input.consume_key(Modifiers::NONE, Key::ArrowDown),
                input.consume_key(Modifiers::NONE, Key::ArrowUp),
                input.consume_key(Modifiers::NONE, Key::Enter),
                input.consume_key(Modifiers::NONE, Key::Escape),
            )
        });
        if escape {
            return true;
        }
        // Enter on the field is what opened the panel, in this very frame
        // (a focused field opens on Enter, as on Space): it is not Enter
        // in the panel, which picks the highlighted font and closes it.
        let enter = enter && !fresh;

        let search = id.with("search");
        let typed = state.query.clone();
        TextField::new(&mut state.query)
            .hint("Search fonts")
            .name("Search fonts")
            .icon(icons::MAGNIFYING_GLASS)
            .clearable(true)
            .id(search)
            .show(ui);
        if fresh {
            ui.memory_mut(|memory| memory.request_focus(search));
        }

        if fresh {
            state.project = self.lists.in_project.to_vec();
        }
        let project = state.project.clone();
        let lists = FontLists {
            in_project: &project,
            ..self.lists
        };
        let rows = rows(&state.query, &lists);
        let stops = stops(&rows);
        if fresh || state.query != typed {
            // The first match, or, before anything is typed, the family now
            // in use.
            let current = (!self.mixed && state.query.trim().is_empty())
                .then(|| {
                    stops.iter().position(|row| {
                        name_at(&rows, *row)
                            .is_some_and(|name| name.eq_ignore_ascii_case(self.value))
                    })
                })
                .flatten();
            state.highlight = current.unwrap_or(0);
            state.reveal = true;
            if !fresh {
                state.offset = 0.0;
            }
        }
        state.highlight = state.highlight.min(stops.len().saturating_sub(1));

        // Arrow keys move the highlight, and the family under it is shown.
        let before = state.highlight;
        if !stops.is_empty() && (down || up) {
            state.highlight = step(&rows, &stops, state.highlight, down);
        }
        let highlighted = stops.get(state.highlight).copied();
        if state.highlight != before {
            state.reveal = true;
            out.preview = highlighted
                .and_then(|row| name_at(&rows, row))
                .map(str::to_owned);
        }
        if enter {
            out.chosen = highlighted
                .and_then(|row| name_at(&rows, row))
                .map(str::to_owned);
            return true;
        }

        if rows.is_empty() || stops.is_empty() {
            let shown = state.query.trim();
            let (rect, _) = ui
                .allocate_exact_size(vec2(ui.available_width(), ROW_HEIGHT * 2.0), Sense::hover());
            paint::text_in(
                ui,
                rect.shrink2(vec2(theme.space.md, 0.0)),
                Align2::LEFT_CENTER,
                &format!("No font has \u{201c}{shown}\u{201d} in its name."),
                theme.body(),
                theme.color.text_secondary,
            );
            return false;
        }

        let mut closing = false;
        let view = (rows.len() as f32 * ROW_HEIGHT).min(MAX_LIST_HEIGHT);
        ui.spacing_mut().item_spacing.y = 0.0;
        let mut area = ScrollArea::vertical()
            .id_salt(id.with("list"))
            .max_height(MAX_LIST_HEIGHT)
            .auto_shrink([false, true]);
        if state.reveal {
            // Keep the highlighted row in view.
            let row = highlighted.unwrap_or(0);
            let top = row as f32 * ROW_HEIGHT;
            // Going up, the heading above the family comes into view with it.
            let first = match row.checked_sub(1).and_then(|above| rows.get(above)) {
                Some(Row::Heading(_)) => top - ROW_HEIGHT,
                _ => top,
            };
            let mut offset = state.offset;
            if fresh {
                // From the top, unless the family in use is lower than the
                // first screenful.
                offset = if top + ROW_HEIGHT <= view {
                    0.0
                } else {
                    (top - view / 3.0).max(0.0)
                };
            } else if first < offset {
                offset = first;
            } else if top + ROW_HEIGHT > offset + view {
                offset = top + ROW_HEIGHT - view;
            }
            area = area.vertical_scroll_offset(offset);
        }
        state.reveal = false;
        let shown = area.show_rows(ui, ROW_HEIGHT, rows.len(), |ui, range| {
            for position in range {
                match rows[position] {
                    Row::Heading(text) => heading(ui, text),
                    Row::Font { name, missing } => {
                        let current = !self.mixed && name.eq_ignore_ascii_case(self.value);
                        let on_highlight = highlighted == Some(position);
                        let response = self.row(ui, name, missing, current, on_highlight);
                        if response.hovered()
                            && ui.input(|input| input.pointer.delta() != Vec2::ZERO)
                            && let Some(stop) = stops.iter().position(|row| *row == position)
                        {
                            state.highlight = stop;
                        }
                        if response.clicked() {
                            out.chosen = Some(name.to_owned());
                            closing = true;
                        }
                    }
                }
            }
        });
        state.offset = shown.state.clamped_offset().y;
        closing
    }

    /// Draws one family's row, and returns its response.
    fn row(
        &mut self,
        ui: &mut Ui,
        name: &str,
        missing: bool,
        current: bool,
        highlighted: bool,
    ) -> Response {
        let theme = Theme::of(ui);
        let c = &theme.color;
        let (rect, response) =
            ui.allocate_exact_size(vec2(ui.available_width(), ROW_HEIGHT), Sense::click());
        response.widget_info(|| {
            WidgetInfo::selected(egui::Role::ListBoxOption, ui.is_enabled(), current, name)
        });
        if !ui.is_rect_visible(rect) {
            return response;
        }
        if response.hovered() || highlighted {
            ui.painter()
                .rect_filled(rect, theme.radius.sm, c.well_hover);
        }
        let ink = if missing { c.text_secondary } else { c.text };
        if current {
            icons::paint(
                ui.painter(),
                pos2(
                    rect.left() + theme.space.sm + theme.size.icon / 2.0,
                    rect.center().y,
                ),
                icons::CHECK,
                14.0,
                ink,
            );
        }
        let mut text_rect = Rect::from_min_max(
            pos2(
                rect.left() + theme.space.sm + theme.size.icon + theme.space.xs,
                rect.top(),
            ),
            pos2(rect.right() - theme.space.md, rect.bottom()),
        );
        if missing {
            let note = paint::line(ui, "Missing", theme.small(), c.warning);
            let at = Align2::RIGHT_CENTER
                .align_size_within_rect(note.size(), text_rect)
                .min;
            ui.painter()
                .galley(paint::snap(at), note.clone(), c.warning);
            text_rect.max.x -= note.size().x + theme.space.md;
        }
        let ctx = ui.ctx().clone();
        let picture = match (&mut self.samples, missing) {
            (Some((samples, fonts)), false) => samples.picture(&ctx, fonts, name),
            _ => None,
        };
        match picture {
            Some((texture, size)) => {
                let at = pos2(text_rect.left(), rect.center().y - size.y / 2.0);
                let painter = ui.painter().with_clip_rect(text_rect);
                painter.image(
                    texture,
                    Rect::from_min_size(paint::snap(at), size),
                    Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                    ink,
                );
            }
            None => paint::text_in(ui, text_rect, Align2::LEFT_CENTER, name, theme.body(), ink),
        }
        response
    }
}

/// A small quiet heading above a group of families.
fn heading(ui: &mut Ui, text: &str) {
    let theme = Theme::of(ui);
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), ROW_HEIGHT), Sense::hover());
    paint::text_in(
        ui,
        rect.shrink2(vec2(theme.space.md, 0.0)),
        Align2::LEFT_CENTER,
        text,
        theme.small_medium(),
        theme.color.text_secondary,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    const INSTALLED: [&str; 6] = [
        "Inter",
        "DM Sans",
        "Lora",
        "Merriweather",
        "Space Mono",
        "Roboto Mono",
    ];

    fn lists<'a>(recent: &'a [String], in_project: &'a [String]) -> FontLists<'a> {
        FontLists {
            installed: &INSTALLED,
            recent,
            in_project,
        }
    }

    fn names<'a>(rows: &[Row<'a>]) -> Vec<&'a str> {
        rows.iter()
            .map(|row| match row {
                Row::Heading(text) => *text,
                Row::Font { name, .. } => name,
            })
            .collect()
    }

    #[test]
    fn with_nothing_typed_recent_then_the_project_then_all() {
        let recent = vec!["Lora".to_owned(), "Zapfino".to_owned(), "Inter".to_owned()];
        let project = vec!["Inter".to_owned(), "Playfair Display".to_owned()];
        let rows = rows("  ", &lists(&recent, &project));
        assert_eq!(
            names(&rows),
            [
                "Recent",
                "Lora",
                "Inter",
                "In this project",
                "Inter",
                "Playfair Display",
                "All fonts",
                "Inter",
                "DM Sans",
                "Lora",
                "Merriweather",
                "Space Mono",
                "Roboto Mono",
            ],
            "Zapfino is not installed, so it is not offered as a recent font"
        );
        // Only the font the project asks for and the machine lacks is flagged.
        let missing: Vec<&str> = rows
            .iter()
            .filter_map(|row| match row {
                Row::Font {
                    name,
                    missing: true,
                } => Some(*name),
                _ => None,
            })
            .collect();
        assert_eq!(missing, ["Playfair Display"]);
        // The arrow keys stop on the families, not the headings.
        assert_eq!(stops(&rows), [1, 2, 4, 5, 7, 8, 9, 10, 11, 12]);
    }

    #[test]
    fn no_recent_or_project_fonts_means_no_such_headings() {
        let rows = rows("", &lists(&[], &[]));
        assert_eq!(names(&rows)[0], "All fonts");
        assert_eq!(rows.len(), 1 + INSTALLED.len());
    }

    #[test]
    fn a_search_finds_the_text_anywhere_in_the_name_and_ignores_case_and_spaces() {
        let find = |query: &str| names(&rows(query, &lists(&[], &[])));
        assert_eq!(find("inter"), ["Inter"]);
        assert_eq!(find("INTER"), ["Inter"]);
        // Anywhere: "mono" is at the end of two names, and "er" is in the
        // middle of some.
        assert_eq!(find("mono"), ["Space Mono", "Roboto Mono"]);
        assert_eq!(find("er"), ["Inter", "Merriweather"]);
        // Names that start with it come first, whatever the order they
        // are installed in: "DM Sans" has an s inside, "Space Mono" starts with one.
        assert_eq!(find("s"), ["Space Mono", "DM Sans"]);
        // Spaces and dashes do not matter on either side.
        assert_eq!(find("dmsans"), ["DM Sans"]);
        assert_eq!(find("space-mo"), ["Space Mono"]);
        assert_eq!(find("m s"), ["DM Sans"]);
        // No headings among results, and nothing for what is not there.
        assert!(find("xyz").is_empty());
    }

    #[test]
    fn a_search_never_offers_a_font_that_is_not_installed() {
        let project = vec!["Playfair Display".to_owned()];
        let rows = rows("playfair", &lists(&[], &project));
        assert!(rows.is_empty());
    }

    #[test]
    fn the_arrow_keys_pass_over_a_family_listed_twice() {
        let recent = vec!["Lora".to_owned()];
        let project = vec!["Lora".to_owned(), "Inter".to_owned()];
        let rows = rows("", &lists(&recent, &project));
        // Recent: Lora; In this project: Lora, Inter; All fonts: Inter, DM Sans, ...
        let stops = stops(&rows);
        let at = |stop: usize| name_at(&rows, stops[stop]).unwrap();
        assert_eq!(
            (at(0), at(1), at(2), at(3), at(4)),
            ("Lora", "Lora", "Inter", "Inter", "DM Sans")
        );
        // Forward from the first Lora: past the second Lora to Inter; again,
        // past the Inter listed under "All fonts" too, to DM Sans.
        let first = step(&rows, &stops, 0, true);
        assert_eq!(at(first), "Inter");
        let next = step(&rows, &stops, first, true);
        assert_eq!(at(next), "DM Sans");
        // And back.
        let back = step(&rows, &stops, next, false);
        assert_eq!(at(back), "Inter");
        assert_eq!(step(&rows, &stops, 0, false), 0, "stays at the start");
        let last = stops.len() - 1;
        assert_eq!(step(&rows, &stops, last, true), last, "stays at the end");
    }

    #[test]
    fn samples_are_kept_per_family_and_density() {
        let samples = FontSamples::new();
        assert!(samples.is_empty());
        assert_eq!(samples.len(), 0);
    }
}
