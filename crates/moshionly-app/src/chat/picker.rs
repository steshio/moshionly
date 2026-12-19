//! The model picker: a chip in the box's row of buttons and, when it is
//! pressed, a sheet that grows the box upward inside the panel.
//!
//! The sheet is drawn in the panel's own space in one frame. It is not a
//! popup, so it never covers the canvas and needs no frame to find its
//! size. It lists the models of every AI that is ready, with the ones in
//! use and the starred ones first, a search, and, where the AI can honour
//! it, the thinking level.

use std::collections::BTreeSet;

use egui::{
    Align, Align2, Color32, Key, KeyboardShortcut, Layout, Modifiers, Pos2, Rect, ScrollArea,
    Sense, Shape, Stroke, TextEdit, Ui, UiBuilder, Vec2, pos2,
};
use moshionly_ai::{Effort, ProviderStatus, offers_effort};

use super::catalog::{self, Catalog, ModelRow, Pill, Query, Row};
use super::controller::Controller;
use super::panel::PanelAction;
use crate::commands::shortcut_text;
use crate::theme::{Theme, Tone, corner, icons};
use crate::widgets::{ButtonKind, TextButton, paint, tooltip};

/// The height of the search row.
const SEARCH_H: f32 = 44.0;
/// The height of the row of pills above the list.
const PILLS_H: f32 = 30.0;
/// The height of the line at the bottom of the sheet.
const FOOTER_H: f32 = 32.0;
/// The height of the note about the next message.
const BUSY_H: f32 = 22.0;
/// The width of the rail that stands in for the pills in a wide panel.
const RAIL_W: f32 = 44.0;
/// From this panel width the pills become a rail.
const RAIL_FROM: f32 = 440.0;
/// The tallest the box and its sheet grow to.
pub const BOX_MAX_H: f32 = 504.0;
/// The tab height under which the thinking level takes one row.
const SHORT_TAB: f32 = 460.0;
/// The room the list keeps before the thinking level may take any: four
/// models and the headings above them.
const KEEP_ROWS: f32 = 6.0 * 28.0;

/// Where the keyboard was when the sheet opened, to give it back when the
/// sheet closes.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Origin {
    /// Nowhere in particular.
    #[default]
    Nowhere,
    /// In the message box.
    Box,
    /// On the model chip.
    Chip,
}

/// What the sheet remembers while it is open, and nothing after it closes.
#[derive(Debug, Default)]
pub struct PickerState {
    /// Whether the sheet is open.
    pub open: bool,
    /// What was typed in the search.
    pub search: String,
    /// The row the arrow keys are on, counted among the rows they stop on.
    pub highlight: usize,
    /// Which AIs the list shows.
    pub pill: Pill,
    /// The groups opened with "Show N more".
    pub expanded: BTreeSet<String>,
    /// Where the keyboard goes back to.
    pub origin: Origin,
    /// The sheet opened in this frame: the search takes the keyboard and
    /// the row in use is brought into view.
    fresh: bool,
    /// The highlighted row is to be brought into view.
    scroll_to_highlight: bool,
    /// The search as it was in the last frame.
    last_search: String,
}

impl PickerState {
    /// Opens the sheet. `origin` is where the keyboard is now.
    pub fn open(&mut self, origin: Origin) {
        if self.open {
            return;
        }
        *self = Self {
            open: true,
            origin,
            fresh: true,
            ..Self::default()
        };
    }

    /// Closes the sheet and forgets the search and the rest. Says where the
    /// keyboard goes back to.
    pub fn close(&mut self) -> Origin {
        let origin = self.origin;
        *self = Self::default();
        origin
    }
}

/// The number keys that pick the first nine rows, with the command key.
const NUMBER_KEYS: [Key; 9] = [
    Key::Num1,
    Key::Num2,
    Key::Num3,
    Key::Num4,
    Key::Num5,
    Key::Num6,
    Key::Num7,
    Key::Num8,
    Key::Num9,
];

/// A key of the sheet as the platform writes it, as the rest of the editor
/// does: `⇧⌘M` on a Mac, `Ctrl+Shift+M` elsewhere.
fn key_hint(modifiers: Modifiers, key: Key) -> String {
    key_hint_for(cfg!(target_os = "macos"), modifiers, key)
}

/// [`key_hint`] for a Mac (`mac`) or another system.
fn key_hint_for(mac: bool, modifiers: Modifiers, key: Key) -> String {
    shortcut_text(&KeyboardShortcut::new(modifiers, key), mac)
}

/// How a screen reader says the command key: Command on a Mac, Control on
/// the other systems.
const fn command_word(mac: bool) -> &'static str {
    if mac { "Command" } else { "Control" }
}

/// The id of the model chip. It is the same wherever it is asked for.
pub fn chip_id(_ui: &Ui) -> egui::Id {
    egui::Id::unique("chat-model-chip")
}

/// The id of the search field in the sheet. It is the same wherever it is
/// asked for.
pub fn search_id(_ui: &Ui) -> egui::Id {
    egui::Id::unique("chat-picker-search")
}

/// The thinking levels as people read them.
pub fn level_label(effort: Effort) -> &'static str {
    match effort {
        Effort::Low => "Low",
        Effort::Medium => "Medium",
        Effort::High => "High",
        Effort::XHigh => "Extra high",
        Effort::Max => "Max",
    }
}

/// The level in as few letters as read at all, for a narrow chip.
fn short_level(effort: Effort) -> &'static str {
    match effort {
        Effort::Low => "Low",
        Effort::Medium => "Med",
        Effort::High => "High",
        Effort::XHigh => "XH",
        Effort::Max => "Max",
    }
}

/// One plain sentence about a level; `None` is the AI's own choice.
pub fn level_help(effort: Option<Effort>) -> &'static str {
    match effort {
        None => "Default: the AI decides how long to think.",
        Some(Effort::Low) => "Low: fastest. Best for small changes.",
        Some(Effort::Medium) => "Medium: balanced.",
        Some(Effort::High) => {
            "High: thinks longer. Best for big or tricky changes. It costs more and answers more slowly."
        }
        Some(Effort::XHigh) => "Extra high: thinks even longer. Use for hard problems.",
        Some(Effort::Max) => "Max: the most thinking. Slowest and most costly.",
    }
}

/// The letter and colour that stand for an AI where there is no logo.
fn mark(id: &str, name: &str) -> (char, Tone) {
    match id {
        "claude-code" => ('C', Tone::Amber),
        "anthropic" => ('A', Tone::Violet),
        "codex" => ('X', Tone::Teal),
        "gemini-cli" => ('G', Tone::Sky),
        "cursor-agent" => ('U', Tone::Neutral),
        "grok-build" => ('K', Tone::Neutral),
        _ => (
            name.chars()
                .next()
                .unwrap_or('?')
                .to_uppercase()
                .next()
                .unwrap_or('?'),
            Tone::Neutral,
        ),
    }
}

/// A small tile with an AI's letter, `side` points wide, centred on `center`.
pub fn tile(ui: &Ui, center: Pos2, side: f32, id: &str, name: &str) {
    let theme = Theme::of(ui);
    let (letter, tone) = mark(id, name);
    let tone = theme.color.tone(tone);
    let rect = Rect::from_center_size(center, Vec2::splat(side));
    paint::panel(
        ui.painter(),
        rect,
        theme.radius.xs + 1.0,
        tone.soft,
        Stroke::new(1.0, tone.outline),
    );
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        letter,
        egui::FontId::new(side * 0.6, theme.body_strong().family),
        tone.text,
    );
}

/// What the chip says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChipLabel {
    /// The AI that answers, for its tile: its id and name.
    pub provider: Option<(String, String)>,
    /// The model's short name, or what to say with no AI.
    pub name: String,
    /// The thinking level chosen, when it is offered.
    pub level: Option<Effort>,
    /// What screen readers call the chip.
    pub accessible: String,
    /// The tooltip.
    pub tip: String,
}

/// The chip's label for what is chosen now.
pub fn chip_label(controller: &Controller) -> ChipLabel {
    let Some(status) = controller.selected() else {
        let name = if controller.statuses().is_none() {
            "Looking for your AI…"
        } else {
            "Choose an AI"
        };
        return ChipLabel {
            provider: None,
            name: name.to_owned(),
            level: None,
            accessible: format!("{name}. Change"),
            tip: "Choose an AI".to_owned(),
        };
    };
    let id = status.info.id.as_str();
    let chosen = controller.settings().provider(id).model();
    let list = controller.models(id);
    let name = match chosen.filter(|model| *model != "default") {
        Some(model) => catalog::model_name(list, model).unwrap_or_else(|| model.to_owned()),
        // The first model an API lists is the one it uses by default, and a
        // command-line AI's first entry says "Default". That holds only
        // for a list asked for with no model chosen; with any other the
        // chip says "Default" and no more.
        None => controller.default_model(id).map_or_else(
            || "Default".to_owned(),
            |model| catalog::short_name(&model.name),
        ),
    };
    let level = controller
        .settings()
        .provider(id)
        .effort
        .filter(|_| offers_effort(status, chosen));
    let thinking = level.map_or_else(String::new, |level| {
        format!(", thinking level {}", level_label(level))
    });
    ChipLabel {
        provider: Some((id.to_owned(), status.info.name.clone())),
        accessible: format!("Model: {} {name}{thinking}. Change", status.info.name),
        tip: format!("Model: {} · {name}", status.info.name),
        name,
        level,
    }
}

/// How wide the chip's text can be, drawn in `room` points, and the text:
/// the name and the level, then the name and the level in fewer letters,
/// then the name alone cut short.
fn chip_text(ui: &Ui, label: &ChipLabel, room: f32) -> String {
    let theme = Theme::of(ui);
    let fits = |text: &str| {
        paint::line(ui, text, theme.body_medium(), Color32::PLACEHOLDER)
            .size()
            .x
            <= room
    };
    if let Some(level) = label.level {
        for text in [
            format!("{} · {}", label.name, level_label(level)),
            format!("{} · {}", label.name, short_level(level)),
        ] {
            if fits(&text) {
                return text;
            }
        }
    }
    label.name.clone()
}

/// Draws the chip at `left` in `toolbar`, at most `max_w` wide, and says
/// whether it was pressed.
pub fn chip(
    ui: &mut Ui,
    toolbar: Rect,
    left: f32,
    max_w: f32,
    label: &ChipLabel,
    open: bool,
) -> egui::Response {
    let theme = Theme::of(ui);
    let c = &theme.color;
    let height = 24.0;
    let tile_w = 16.0;
    let caret_w = 10.0;
    let (pad_left, pad_right, gap) = (5.0, 6.0, 5.0);
    let chrome = pad_left + tile_w + gap + gap + caret_w + pad_right;
    let room = (max_w - chrome).max(0.0);
    let text = chip_text(ui, label, room);
    let galley = paint::elided(ui, &text, theme.body_medium(), c.text, room);
    let width = (chrome + galley.size().x).clamp(40.0, max_w.max(40.0));
    let rect = Rect::from_min_size(
        pos2(left, toolbar.center().y - height / 2.0),
        Vec2::new(width, height),
    );
    let response = ui.interact(rect, chip_id(ui), Sense::click());
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::Role::Button, true, label.accessible.as_str())
    });
    let no_ai = label.provider.is_none();
    let fill = if open || response.is_pointer_button_down_on() {
        c.well_pressed
    } else if response.hovered() {
        c.well_hover
    } else if no_ai {
        c.ai_soft
    } else {
        Color32::TRANSPARENT
    };
    ui.painter().rect_filled(rect, theme.radius.sm, fill);
    if open {
        ui.painter().rect_stroke(
            rect,
            corner(theme.radius.sm),
            Stroke::new(1.0, c.border_strong),
            egui::StrokeKind::Inside,
        );
    }
    if response.has_focus() {
        paint::focus_ring(ui.painter(), rect, theme.radius.sm, c.focus_ring);
    }
    let center_y = rect.center().y;
    let mut x = rect.left() + pad_left;
    match &label.provider {
        Some((id, name)) => tile(ui, pos2(x + tile_w / 2.0, center_y), tile_w, id, name),
        None => icons::paint(
            ui.painter(),
            pos2(x + tile_w / 2.0, center_y),
            icons::SPARKLE,
            14.0,
            c.ai_text,
        ),
    }
    x += tile_w + gap;
    let ink = if no_ai { c.ai_text } else { c.text };
    let galley = paint::elided(
        ui,
        &text,
        theme.body_medium(),
        ink,
        (rect.right() - pad_right - caret_w - gap - x).max(0.0),
    );
    paint::galley_in(
        ui.painter(),
        Rect::from_min_max(
            pos2(x, rect.top()),
            pos2(x + galley.size().x, rect.bottom()),
        ),
        Align2::LEFT_CENTER,
        galley,
    );
    icons::paint(
        ui.painter(),
        pos2(rect.right() - pad_right - caret_w / 2.0, center_y),
        if open {
            icons::CARET_UP
        } else {
            icons::CARET_DOWN
        },
        caret_w,
        c.text_secondary,
    );
    tooltip(
        response,
        &label.tip,
        Some(&key_hint(Modifiers::COMMAND | Modifiers::SHIFT, Key::M)),
    )
}

/// Something the person did in the sheet.
enum Event {
    Pick(ModelRow),
    Star(ModelRow),
    Expand(String),
    Retry(String),
    Settings(Option<String>),
    ClearSearch,
    Pill(Pill),
}

/// What the sheet needs besides the controller.
pub struct SheetView {
    /// The height of the whole tab, which decides how much the sheet
    /// gives up for the thinking level.
    pub tab_h: f32,
    /// Whether an answer is arriving.
    pub busy: bool,
    /// Whether the sheet may take its own keys this frame. They are the
    /// search field's: not while another field, a window or the Actions panel has
    /// the keyboard, and not while a button in the sheet has it, which takes
    /// Enter itself.
    pub keys: bool,
}

/// Draws the sheet in `rect`, which is the box without its row of
/// buttons, and reports what was done.
pub fn sheet(
    ui: &mut Ui,
    rect: Rect,
    state: &mut PickerState,
    controller: &Controller,
    view: &SheetView,
    actions: &mut Vec<PanelAction>,
) {
    let theme = Theme::of(ui);
    let c = &theme.color;
    let _ = c;
    let lookup = |id: &str| controller.models(id);
    let catalog = Catalog {
        statuses: controller.statuses(),
        selected: controller.selected().map(|status| status.info.id.as_str()),
        settings: controller.settings(),
        models: &lookup,
    };
    let no_ai = !controller
        .statuses()
        .unwrap_or_default()
        .iter()
        .any(ProviderStatus::is_usable);

    // The models of the AIs that are ready are asked for.
    for status in controller.statuses().unwrap_or_default() {
        if status.is_usable() && controller.models(&status.info.id).is_none() {
            actions.push(PanelAction::LoadModels(status.info.id.clone()));
        }
    }

    let pills = if no_ai {
        Vec::new()
    } else {
        catalog::pills(&catalog)
    };
    // A pill that is gone (its AI went away) falls back to all.
    if !pills.is_empty() && !pills.contains(&state.pill) {
        state.pill = Pill::All;
    }
    let rows = catalog::rows(
        &catalog,
        Query {
            search: &state.search,
            pill: &state.pill,
            expanded: &state.expanded,
        },
    );
    let stops = catalog::selectable(&rows).len();
    if state.search != state.last_search {
        state.last_search.clone_from(&state.search);
        state.highlight = 0;
        state.scroll_to_highlight = true;
    }
    if state.fresh {
        state.fresh = false;
        state.highlight = catalog::current_index(&rows).unwrap_or(0);
        state.scroll_to_highlight = true;
        ui.memory_mut(|m| m.request_focus(search_id(ui)));
    }
    state.highlight = state.highlight.min(stops.saturating_sub(1));

    let mut events: Vec<Event> = Vec::new();
    if !no_ai && view.keys {
        keys(ui, state, &rows, &pills, &mut events);
    }

    // The room: search, pills, list, thinking level, note, footer.
    let wide = rect.width() >= RAIL_FROM - 24.0;
    let search_h = if no_ai { 0.0 } else { SEARCH_H };
    let pills_h = if pills.is_empty() || wide {
        0.0
    } else {
        PILLS_H
    };
    let busy_h = if view.busy { BUSY_H } else { 0.0 };
    let selected = controller.selected();
    let chosen =
        selected.and_then(|status| controller.settings().provider(&status.info.id).model());
    let offered = selected.is_some_and(|status| offers_effort(status, chosen));
    let list_room = rect.height() - search_h - pills_h - busy_h - FOOTER_H;
    let thinking = if no_ai || selected.is_none() {
        Thinking::Hidden
    } else {
        thinking_layout(offered, list_room, rect.width(), view.tab_h)
    };
    let thinking_h = thinking.height();
    let list_h = (list_room - thinking_h).max(0.0);

    let mut y = rect.top();
    let band = |top: f32, height: f32| {
        Rect::from_min_size(pos2(rect.left(), top), Vec2::new(rect.width(), height))
    };
    if !no_ai {
        search(ui, band(y, search_h), state);
        y += search_h;
    }
    if pills_h > 0.0 {
        pill_row(ui, band(y, pills_h), &pills, state, controller, &mut events);
        y += pills_h;
    }
    let list_rect = band(y, list_h);
    let (rail_rect, list_rect) = if wide && !pills.is_empty() {
        (
            Some(Rect::from_min_size(
                list_rect.min,
                Vec2::new(RAIL_W, list_rect.height()),
            )),
            Rect::from_min_max(
                pos2(list_rect.left() + RAIL_W, list_rect.top()),
                list_rect.max,
            ),
        )
    } else {
        (None, list_rect)
    };
    if let Some(rail) = rail_rect {
        rail_strip(ui, rail, &pills, state, controller, &mut events);
    }
    list(ui, list_rect, &rows, state, &mut events);
    y += list_h;
    if thinking_h > 0.0 {
        thinking_section(
            ui,
            band(y, thinking_h),
            thinking,
            controller,
            selected,
            offered,
            actions,
        );
        y += thinking_h;
    }
    if view.busy {
        let note = band(y, busy_h);
        let response = ui.interact(
            note,
            ui.make_persistent_id("chat-applies-later"),
            Sense::hover(),
        );
        response.widget_info(|| {
            egui::WidgetInfo::labeled(egui::Role::Label, true, "Applies from your next message.")
        });
        paint::text_in(
            ui,
            note.shrink2(Vec2::new(theme.space.lg, 0.0)),
            Align2::LEFT_CENTER,
            "Applies from your next message.",
            theme.small(),
            theme.color.text_secondary,
        );
        y += busy_h;
    }
    footer(ui, band(y, FOOTER_H), rect.width(), &mut events);

    for event in events {
        match event {
            Event::Pick(row) => actions.push(PanelAction::Pick {
                provider: row.provider,
                model: row.model,
            }),
            Event::Star(row) => actions.push(PanelAction::ToggleFavorite {
                provider: row.provider,
                model: row.model,
                name: row.name,
            }),
            Event::Expand(group) => {
                state.expanded.insert(group);
            }
            Event::Retry(provider) => actions.push(PanelAction::RetryModels(provider)),
            Event::Settings(provider) => actions.push(PanelAction::OpenSettings(provider)),
            Event::ClearSearch => state.search.clear(),
            Event::Pill(pill) => {
                state.pill = pill;
                state.highlight = 0;
            }
        }
    }
}

/// The keys of the sheet. The search keeps the keyboard, so these are taken
/// before it sees them.
fn keys(
    ui: &mut Ui,
    state: &mut PickerState,
    rows: &[Row],
    pills: &[Pill],
    events: &mut Vec<Event>,
) {
    let selectable = catalog::selectable(rows);
    let stops = selectable.len();
    let none = Modifiers::NONE;
    let (down, up, home, end, enter, command_enter) = ui.input_mut(|input| {
        (
            input.consume_key(none, Key::ArrowDown),
            input.consume_key(none, Key::ArrowUp),
            input.consume_key(none, Key::Home),
            input.consume_key(none, Key::End),
            input.consume_key(none, Key::Enter),
            input.consume_key(Modifiers::COMMAND, Key::Enter),
        )
    });
    if stops > 0 {
        let mut moved = true;
        if down {
            state.highlight = (state.highlight + 1) % stops;
        } else if up {
            state.highlight = (state.highlight + stops - 1) % stops;
        } else if home {
            state.highlight = 0;
        } else if end {
            state.highlight = stops - 1;
        } else {
            moved = false;
        }
        state.scroll_to_highlight |= moved;
    }
    if (enter || command_enter)
        && let Some(row) = selectable.get(state.highlight)
    {
        match row {
            Row::Model(model) => events.push(Event::Pick(model.clone())),
            Row::ShowMore { group, .. } => events.push(Event::Expand(group.clone())),
            _ => {}
        }
    }
    // The command key and 1 to 9 pick the numbered rows.
    for (index, key) in NUMBER_KEYS.into_iter().enumerate() {
        if ui.input_mut(|input| input.consume_key(Modifiers::COMMAND, key)) {
            let number = index as u8 + 1;
            if let Some(Row::Model(model)) = rows
                .iter()
                .find(|row| matches!(row, Row::Model(model) if model.number == Some(number)))
            {
                events.push(Event::Pick(model.clone()));
            }
        }
    }
    // The command key, Shift and F star or unstar the row the keys are on.
    if ui.input_mut(|input| input.consume_key(Modifiers::COMMAND | Modifiers::SHIFT, Key::F))
        && let Some(Row::Model(model)) = selectable.get(state.highlight)
    {
        events.push(Event::Star(model.clone()));
    }
    // Alt and the side arrows move between the pills.
    let alt = Modifiers::ALT;
    let (left, right) = ui.input_mut(|input| {
        (
            input.consume_key(alt, Key::ArrowLeft),
            input.consume_key(alt, Key::ArrowRight),
        )
    });
    if (left || right) && pills.len() > 1 {
        let at = pills
            .iter()
            .position(|pill| *pill == state.pill)
            .unwrap_or(0);
        let next = if right {
            (at + 1) % pills.len()
        } else {
            (at + pills.len() - 1) % pills.len()
        };
        events.push(Event::Pill(pills[next].clone()));
    }
}

/// Handles Escape for the sheet: it clears the search first, then closes
/// the sheet. Says whether the sheet is to close. Called before anything
/// else takes the key, so closing the sheet never also stops the answer.
pub fn escape(ui: &mut Ui, state: &mut PickerState) -> bool {
    if !ui.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Escape)) {
        return false;
    }
    if state.search.is_empty() {
        true
    } else {
        state.search.clear();
        false
    }
}

/// The search field.
fn search(ui: &mut Ui, band: Rect, state: &mut PickerState) {
    let theme = Theme::of(ui);
    let c = &theme.color;
    let field = Rect::from_min_max(
        pos2(band.left() + theme.space.md, band.top() + theme.space.md),
        pos2(
            band.right() - theme.space.md,
            band.top() + theme.space.md + 28.0,
        ),
    );
    let id = search_id(ui);
    let focused = ui.memory(|m| m.has_focus(id));
    paint::panel(
        ui.painter(),
        field,
        theme.radius.sm,
        c.surface,
        Stroke::new(
            1.0,
            if focused {
                c.focus_ring
            } else {
                c.border_strong
            },
        ),
    );
    icons::paint(
        ui.painter(),
        pos2(field.left() + 14.0, field.center().y),
        icons::MAGNIFYING_GLASS,
        14.0,
        c.text_secondary,
    );
    let inner = Rect::from_min_max(
        pos2(field.left() + 28.0, field.top()),
        pos2(field.right() - 8.0, field.bottom()),
    );
    let mut child = ui.new_child(
        UiBuilder::new()
            .max_rect(inner)
            .layout(Layout::left_to_right(Align::Center)),
    );
    let edit = TextEdit::singleline(&mut state.search)
        .id(id)
        .hint_text(egui::RichText::new("Search models").color(c.text_secondary))
        .frame(egui::Frame::NONE)
        .margin(egui::Margin::ZERO)
        .font(theme.body())
        .text_color(c.text)
        .desired_width(inner.width())
        .min_size(inner.size())
        .align(Align2::LEFT_CENTER);
    // Escape is the sheet's, not the field's: it must not take the keyboard.
    let mut filter = edit.get_event_filter();
    filter.escape = true;
    let output = edit.event_filter(filter).show(&mut child);
    output.response.response.accessible_name("Search models");
}

/// The row of pills above the list, in a narrow panel.
fn pill_row(
    ui: &mut Ui,
    band: Rect,
    pills: &[Pill],
    state: &PickerState,
    controller: &Controller,
    events: &mut Vec<Event>,
) {
    let theme = Theme::of(ui);
    let c = &theme.color;
    let mut x = band.left() + theme.space.md;
    let y = band.center().y;
    for pill in pills {
        let (name, width) = match pill {
            Pill::All => ("All".to_owned(), 34.0),
            Pill::Favourites => ("Favourites".to_owned(), 24.0),
            Pill::Provider(id) => (provider_name(controller, id), 24.0),
        };
        let rect = Rect::from_min_size(pos2(x, y - 12.0), Vec2::new(width, 24.0));
        x += width + theme.space.xs;
        if x > band.right() {
            break;
        }
        let active = *pill == state.pill;
        let response = ui.interact(
            rect,
            ui.make_persistent_id(("chat-pill", &name)),
            // Alt and the side arrows move between them, so Tab goes from
            // the search straight on to the rest of the sheet.
            Sense::CLICK,
        );
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name.as_str()));
        let fill = if active {
            c.well_pressed
        } else if response.hovered() {
            c.well_hover
        } else {
            Color32::TRANSPARENT
        };
        paint::panel(
            ui.painter(),
            rect,
            theme.radius.full,
            fill,
            Stroke::new(1.0, if active { c.border_strong } else { c.border }),
        );
        if response.has_focus() {
            paint::focus_ring(ui.painter(), rect, 12.0, c.focus_ring);
        }
        match pill {
            Pill::All => paint::text_in(
                ui,
                rect,
                Align2::CENTER_CENTER,
                "All",
                theme.small_medium(),
                c.text,
            ),
            Pill::Favourites => star_icon(ui, rect.center(), 13.0, c.text_secondary),
            Pill::Provider(id) => tile(ui, rect.center(), 14.0, id, &name),
        }
        let clicked = response.clicked();
        tooltip(response, &name, None);
        if clicked {
            events.push(Event::Pill(pill.clone()));
        }
    }
}

/// The rail in a wide panel: the same choices, one under another.
fn rail_strip(
    ui: &mut Ui,
    rail: Rect,
    pills: &[Pill],
    state: &PickerState,
    controller: &Controller,
    events: &mut Vec<Event>,
) {
    let theme = Theme::of(ui);
    let c = &theme.color;
    ui.painter()
        .vline(rail.right(), rail.y_range(), Stroke::new(1.0, c.border));
    let mut y = rail.top() + theme.space.sm;
    for pill in pills {
        let name = match pill {
            Pill::All => "All".to_owned(),
            Pill::Favourites => "Favourites".to_owned(),
            Pill::Provider(id) => provider_name(controller, id),
        };
        let rect = Rect::from_min_size(
            pos2(rail.left() + 6.0, y),
            Vec2::new(rail.width() - 12.0, 28.0),
        );
        y += 32.0;
        let active = *pill == state.pill;
        let response = ui.interact(
            rect,
            ui.make_persistent_id(("chat-rail", &name)),
            Sense::CLICK,
        );
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name.as_str()));
        if active {
            ui.painter()
                .rect_filled(rect, theme.radius.sm, c.well_pressed);
            ui.painter().rect_filled(
                Rect::from_min_size(pos2(rail.left(), rect.top() + 4.0), Vec2::new(2.0, 20.0)),
                1.0,
                c.text,
            );
        } else if response.hovered() {
            ui.painter()
                .rect_filled(rect, theme.radius.sm, c.well_hover);
        }
        if response.has_focus() {
            paint::focus_ring(ui.painter(), rect, theme.radius.sm, c.focus_ring);
        }
        match pill {
            Pill::All => icons::paint(ui.painter(), rect.center(), icons::STACK, 16.0, c.text),
            Pill::Favourites => star_icon(ui, rect.center(), 14.0, c.text_secondary),
            Pill::Provider(id) => tile(ui, rect.center(), 16.0, id, &name),
        }
        let clicked = response.clicked();
        tooltip(response, &name, None);
        if clicked {
            events.push(Event::Pill(pill.clone()));
        }
    }
    // The AIs that are not ready are there too, dimmed, so the rail does
    // not look as if they did not exist.
    for status in controller.statuses().unwrap_or_default() {
        if status.is_usable()
            || !(status.info.kind == moshionly_ai::ProviderKind::Subscription
                || status.info.id == "anthropic")
        {
            continue;
        }
        let rect = Rect::from_min_size(
            pos2(rail.left() + 6.0, y),
            Vec2::new(rail.width() - 12.0, 28.0),
        );
        y += 32.0;
        if rect.bottom() > rail.bottom() {
            break;
        }
        let response = ui.interact(
            rect,
            ui.make_persistent_id(("chat-rail-off", &status.info.id)),
            Sense::hover(),
        );
        let name = format!("{}, not ready yet", status.info.name);
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, false, name.as_str()));
        let painter = ui.painter().with_clip_rect(rect);
        let _ = painter;
        ui.scope_builder(UiBuilder::new().max_rect(rect), |ui| {
            ui.set_opacity(0.4);
            tile(ui, rect.center(), 16.0, &status.info.id, &status.info.name);
        });
        tooltip(response, &name, None);
    }
}

fn provider_name(controller: &Controller, id: &str) -> String {
    controller
        .status(id)
        .map_or_else(|| id.to_owned(), |status| status.info.name.clone())
}

/// An outline star.
fn star_icon(ui: &Ui, center: Pos2, size: f32, color: Color32) {
    icons::paint(ui.painter(), center, icons::STAR, size, color);
}

/// A solid star: the Phosphor set has the outline only.
fn solid_star(ui: &Ui, center: Pos2, radius: f32, color: Color32) {
    let mut points = Vec::with_capacity(10);
    for point in 0..10 {
        let angle = (point as f32 * 36.0 - 90.0).to_radians();
        let r = if point % 2 == 0 {
            radius
        } else {
            radius * 0.45
        };
        points.push(center + Vec2::angled(angle) * r);
    }
    ui.painter()
        .add(Shape::convex_polygon(points, color, Stroke::NONE));
}

/// The list of rows, scrolling, with a fade where more is below.
fn list(ui: &mut Ui, rect: Rect, rows: &[Row], state: &mut PickerState, events: &mut Vec<Event>) {
    let theme = Theme::of(ui);
    let c = &theme.color;
    let mut child = ui.new_child(UiBuilder::new().max_rect(rect));
    child.set_clip_rect(rect.intersect(ui.clip_rect()));
    // The sheet draws its own fade, in its own colour.
    child.style_mut().spacing.scroll.fade.strength = 0.0;
    let scroll_to = std::mem::take(&mut state.scroll_to_highlight);
    let output = ScrollArea::vertical()
        .id_salt("chat-picker-list")
        .max_height(rect.height())
        .min_scrolled_height(0.0)
        .auto_shrink([false, false])
        .show(&mut child, |ui| {
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            // The place of each row among the ones the arrow keys stop on.
            let mut stops = rows.iter().scan(0, |stops, row| {
                let at = *stops;
                *stops += usize::from(row.selectable());
                Some(at)
            });
            for (index, row) in rows.iter().enumerate() {
                let (rect, _) = ui.allocate_exact_size(
                    Vec2::new(ui.available_width(), row.height()),
                    Sense::hover(),
                );
                let stop = stops.next().unwrap_or_default();
                let highlighted = row.selectable() && stop == state.highlight;
                draw_row(ui, rect, index, row, highlighted, scroll_to, events);
            }
        });
    let scrolled = output.state.clamped_offset().y;
    if scrolled + output.inner_rect.height() < output.content_size.y - 1.0 {
        fade_bottom(ui, output.inner_rect, c.raised);
    }
}

/// Paints a short fade from nothing to `fill` at the bottom of `rect`.
fn fade_bottom(ui: &Ui, rect: Rect, fill: Color32) {
    let height = 24.0_f32.min(rect.height() / 2.0);
    let bottom = Rect::from_min_max(pos2(rect.left(), rect.bottom() - height), rect.max);
    let mut mesh = egui::Mesh::default();
    let clear = Color32::TRANSPARENT;
    mesh.colored_vertex(bottom.left_top(), clear);
    mesh.colored_vertex(bottom.right_top(), clear);
    mesh.colored_vertex(bottom.right_bottom(), fill);
    mesh.colored_vertex(bottom.left_bottom(), fill);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    ui.painter().add(Shape::mesh(mesh));
}

/// The accessible name of a model row, such as "Sonnet 5.5, current,
/// favourite, Command 1" (Control 1 off the Mac).
pub fn row_name(row: &ModelRow) -> String {
    row_name_for(cfg!(target_os = "macos"), row)
}

/// [`row_name`] for a Mac (`mac`) or another system.
fn row_name_for(mac: bool, row: &ModelRow) -> String {
    let mut name = if row.provider_name.is_empty() {
        row.name.clone()
    } else {
        format!("{}, {}", row.name, row.provider_name)
    };
    if row.current {
        name.push_str(", current");
    }
    if row.favourite {
        name.push_str(", favourite");
    }
    if let Some(number) = row.number {
        name.push_str(&format!(", {} {number}", command_word(mac)));
    }
    name
}

#[allow(clippy::too_many_arguments)]
fn draw_row(
    ui: &mut Ui,
    rect: Rect,
    index: usize,
    row: &Row,
    highlighted: bool,
    scroll_to: bool,
    events: &mut Vec<Event>,
) {
    // Rows can repeat (a starred model is listed twice), so each has its
    // own place in the list for an id.
    let row_id = ui.make_persistent_id(("chat-row", index));
    let theme = Theme::of(ui);
    let c = &theme.color;
    let pad = theme.space.lg;
    match row {
        Row::Group {
            provider,
            name,
            note,
            ..
        } => {
            let heading = match note {
                Some(note) => format!("{name}, {note}"),
                None => name.clone(),
            };
            let response = ui.interact(rect, row_id.with("group"), Sense::hover());
            response.widget_info(|| {
                egui::WidgetInfo::labeled(egui::Role::Heading, true, heading.as_str())
            });
            let id = provider.as_deref();
            match id {
                Some(id) => tile(
                    ui,
                    pos2(rect.left() + pad + 8.0, rect.center().y),
                    16.0,
                    id,
                    name,
                ),
                None => solid_star(
                    ui,
                    pos2(rect.left() + pad + 8.0, rect.center().y),
                    7.0,
                    c.tone(Tone::Amber).solid,
                ),
            }
            let text_left = rect.left() + pad + 24.0;
            let note_w = note.as_ref().map_or(0.0, |note| {
                paint::line(ui, note, theme.small(), Color32::PLACEHOLDER)
                    .size()
                    .x
            });
            paint::text_in(
                ui,
                Rect::from_min_max(
                    pos2(text_left, rect.top()),
                    pos2(
                        (rect.right() - pad - note_w - 8.0).max(text_left),
                        rect.bottom(),
                    ),
                ),
                Align2::LEFT_CENTER,
                name,
                theme.small_medium(),
                c.text,
            );
            if let Some(note) = note {
                paint::text_in(
                    ui,
                    Rect::from_min_max(
                        pos2(rect.right() - pad - note_w, rect.top()),
                        pos2(rect.right() - pad, rect.bottom()),
                    ),
                    Align2::RIGHT_CENTER,
                    note,
                    theme.small(),
                    c.text_secondary,
                );
            }
        }
        Row::Model(model) => model_row(ui, rect, row_id, model, highlighted, scroll_to, events),
        Row::ShowMore { group, hidden } => {
            let label = format!("Show {hidden} more");
            let response = ui.interact(rect, row_id.with("more"), Sense::CLICK);
            response.widget_info(|| {
                egui::WidgetInfo::labeled(egui::Role::Button, true, label.as_str())
            });
            if highlighted || response.hovered() {
                ui.painter().rect_filled(
                    rect.shrink2(Vec2::new(4.0, 0.0)),
                    theme.radius.sm,
                    c.well_hover,
                );
            }
            if highlighted && scroll_to {
                response.scroll_to_me(Some(Align::Center));
            }
            paint::text_in(
                ui,
                rect.shrink2(Vec2::new(pad, 0.0)),
                Align2::LEFT_CENTER,
                &label,
                theme.small(),
                c.text_secondary,
            );
            if response.clicked() {
                events.push(Event::Expand(group.clone()));
            }
        }
        Row::Loading => {
            for (index, width) in [0.7_f32, 0.45].into_iter().enumerate() {
                let bar = Rect::from_min_size(
                    pos2(rect.left() + pad, rect.top() + 8.0 + index as f32 * 12.0),
                    Vec2::new((rect.width() - pad * 2.0) * width, 6.0),
                );
                ui.painter().rect_filled(bar, 3.0, c.well_hover);
            }
            let response = ui.interact(rect, row_id.with("loading"), Sense::hover());
            response.widget_info(|| {
                egui::WidgetInfo::labeled(egui::Role::Label, true, "Loading models…")
            });
        }
        Row::Failed { provider } => {
            let label = "Could not load models.";
            let response = ui.interact(rect, row_id.with("failed"), Sense::hover());
            response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, label));
            paint::text_in(
                ui,
                rect.shrink2(Vec2::new(pad, 0.0)),
                Align2::LEFT_CENTER,
                label,
                theme.small(),
                c.text_secondary,
            );
            let text_w = paint::line(ui, label, theme.small(), Color32::PLACEHOLDER)
                .size()
                .x;
            let button = Rect::from_min_size(
                pos2(rect.left() + pad + text_w + 8.0, rect.center().y - 11.0),
                Vec2::new(70.0, 22.0),
            );
            let clicked = ui
                .put(
                    button,
                    TextButton::new("Try again").kind(ButtonKind::Secondary),
                )
                .clicked();
            if clicked {
                events.push(Event::Retry(provider.clone()));
            }
        }
        Row::DefaultStillWorks => {
            let label = "Default still works.";
            let response = ui.interact(rect, row_id.with("default-works"), Sense::hover());
            response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, label));
            paint::text_in(
                ui,
                rect.shrink2(Vec2::new(pad, 0.0)),
                Align2::LEFT_CENTER,
                label,
                theme.small(),
                c.text_secondary,
            );
        }
        Row::NoMatch(text) => {
            let label = format!("No models match “{text}”.");
            let response = ui.interact(rect, row_id.with("no-match"), Sense::hover());
            response
                .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, label.as_str()));
            paint::text_in(
                ui,
                Rect::from_min_size(
                    pos2(rect.left() + pad, rect.top() + 4.0),
                    Vec2::new(rect.width() - pad * 2.0, 20.0),
                ),
                Align2::LEFT_CENTER,
                &label,
                theme.small(),
                c.text_secondary,
            );
            let button = Rect::from_min_size(
                pos2(rect.left() + pad, rect.top() + 28.0),
                Vec2::new(96.0, 24.0),
            );
            if ui
                .put(
                    button,
                    TextButton::new("Clear search").kind(ButtonKind::Secondary),
                )
                .clicked()
            {
                events.push(Event::ClearSearch);
            }
        }
        Row::KeepTyping => {
            let label = "Keep typing to narrow the list.";
            let response = ui.interact(rect, row_id.with("keep-typing"), Sense::hover());
            response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, label));
            paint::text_in(
                ui,
                rect.shrink2(Vec2::new(pad, 0.0)),
                Align2::LEFT_CENTER,
                label,
                theme.small(),
                c.text_secondary,
            );
        }
        Row::Checking => {
            let label = "Checking…";
            let response = ui.interact(rect, row_id.with("checking"), Sense::hover());
            response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, label));
            paint::text_in(
                ui,
                rect.shrink2(Vec2::new(pad, 0.0)),
                Align2::LEFT_CENTER,
                label,
                theme.small(),
                c.text_secondary,
            );
        }
        Row::NotReadyGroup => {
            let response = ui.interact(rect, row_id.with("not-ready-group"), Sense::hover());
            response.widget_info(|| {
                egui::WidgetInfo::labeled(egui::Role::Heading, true, "Not ready yet")
            });
            paint::text_in(
                ui,
                rect.shrink2(Vec2::new(pad, 0.0)),
                Align2::LEFT_CENTER,
                "Not ready yet",
                theme.small_medium(),
                c.text,
            );
        }
        Row::NotReady(not_ready) => {
            let name = format!("{}, {}", not_ready.name, not_ready.reason);
            let response = ui.interact(rect, row_id.with("not-ready"), Sense::hover());
            response
                .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, name.as_str()));
            tile(
                ui,
                pos2(rect.left() + pad + 8.0, rect.center().y),
                16.0,
                &not_ready.provider,
                &not_ready.name,
            );
            let text_left = rect.left() + pad + 24.0;
            let button_w = not_ready.button.map_or(0.0, |label| {
                paint::line(ui, label, theme.body_medium(), Color32::PLACEHOLDER)
                    .size()
                    .x
                    + 20.0
            });
            let text_right = rect.right() - pad - button_w - 8.0;
            paint::text_in(
                ui,
                Rect::from_min_max(
                    pos2(text_left, rect.top() + 3.0),
                    pos2(text_right, rect.center().y + 2.0),
                ),
                Align2::LEFT_CENTER,
                &not_ready.name,
                theme.body_medium(),
                c.text,
            );
            paint::text_in(
                ui,
                Rect::from_min_max(
                    pos2(text_left, rect.center().y),
                    pos2(text_right, rect.bottom() - 3.0),
                ),
                Align2::LEFT_CENTER,
                not_ready.reason,
                theme.small(),
                c.text_secondary,
            );
            if let Some(label) = not_ready.button {
                let button = Rect::from_min_size(
                    pos2(rect.right() - pad - button_w, rect.center().y - 12.0),
                    Vec2::new(button_w, 24.0),
                );
                if ui
                    .put(button, TextButton::new(label).kind(ButtonKind::Secondary))
                    .clicked()
                {
                    events.push(Event::Settings(Some(not_ready.provider.clone())));
                }
            }
        }
        Row::AddAnother => {
            let label = "Add another AI…";
            let response = ui.interact(rect, row_id.with("add-another"), Sense::CLICK);
            response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
            if response.hovered() {
                ui.painter().rect_filled(
                    rect.shrink2(Vec2::new(4.0, 0.0)),
                    theme.radius.sm,
                    c.well_hover,
                );
            }
            icons::paint(
                ui.painter(),
                pos2(rect.left() + pad + 8.0, rect.center().y),
                icons::PLUS,
                14.0,
                c.text_secondary,
            );
            paint::text_in(
                ui,
                Rect::from_min_max(pos2(rect.left() + pad + 24.0, rect.top()), rect.max),
                Align2::LEFT_CENTER,
                label,
                theme.small(),
                c.text_secondary,
            );
            if response.clicked() {
                events.push(Event::Settings(None));
            }
        }
    }
}

/// A model: its name with a check when it is the one in use, its star and
/// its number key.
fn model_row(
    ui: &mut Ui,
    rect: Rect,
    row_id: egui::Id,
    model: &ModelRow,
    highlighted: bool,
    scroll_to: bool,
    events: &mut Vec<Event>,
) {
    let theme = Theme::of(ui);
    let c = &theme.color;
    let pad = theme.space.lg;
    let name = row_name(model);
    let response = ui.interact(rect, row_id.with("model"), Sense::CLICK);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name.as_str()));
    let inset = rect.shrink2(Vec2::new(4.0, 0.0));
    if highlighted {
        ui.painter()
            .rect_filled(inset, theme.radius.sm, c.well_hover);
    } else if response.hovered() {
        ui.painter()
            .rect_filled(inset, theme.radius.sm, c.well_hover.gamma_multiply(0.6));
    }
    if highlighted && scroll_to {
        response.scroll_to_me(Some(Align::Center));
    }

    // The star, at the right of the number key's name.
    let number_key = model
        .number
        .and_then(|number| NUMBER_KEYS.get(usize::from(number).checked_sub(1)?))
        .map(|key| key_hint(Modifiers::COMMAND, *key));
    let number_w = number_key.as_ref().map_or(0.0, |text| {
        paint::line(ui, text, theme.caption(), Color32::PLACEHOLDER)
            .size()
            .x
            + 10.0
    });
    let star_rect = Rect::from_center_size(
        pos2(rect.right() - pad - number_w - 12.0, rect.center().y),
        Vec2::splat(24.0),
    );
    let star = ui.interact(star_rect, row_id.with("star"), Sense::CLICK);
    let star_name = if model.favourite {
        format!("Remove {} from favourites", model.name)
    } else {
        format!("Add {} to favourites", model.name)
    };
    star.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, star_name.as_str()));
    if model.favourite {
        solid_star(ui, star_rect.center(), 6.5, c.tone(Tone::Amber).solid);
    } else if highlighted || response.hovered() || star.hovered() {
        star_icon(ui, star_rect.center(), 13.0, c.text_secondary);
    }
    if let Some(text) = &number_key {
        paint::text_in(
            ui,
            Rect::from_min_max(
                pos2(rect.right() - pad - number_w, rect.top()),
                pos2(rect.right() - pad, rect.bottom()),
            ),
            Align2::RIGHT_CENTER,
            text,
            theme.caption(),
            c.text_secondary,
        );
    }

    // The tile (for a starred model, which can be of any AI), the name,
    // the tag and the check.
    let mut x = rect.left() + pad;
    if model.in_favourites {
        tile(
            ui,
            pos2(x + 8.0, rect.center().y),
            16.0,
            &model.provider,
            &model.provider_name,
        );
        x += 24.0;
    }
    let font = if model.current {
        theme.body_strong()
    } else {
        theme.body()
    };
    let right_edge = star_rect.left() - 4.0;
    let tag = model.tag.as_deref();
    let check_w = if model.current { 18.0 } else { 0.0 };
    let tag_w = tag.map_or(0.0, |tag| {
        paint::line(ui, tag, theme.caption(), Color32::PLACEHOLDER)
            .size()
            .x
            + 12.0
    });
    let name_room = (right_edge - x - check_w - tag_w - 6.0).max(20.0);
    let galley = paint::elided(ui, &model.name, font, c.text, name_room);
    let name_size = galley.size();
    paint::galley_in(
        ui.painter(),
        Rect::from_min_size(pos2(x, rect.top()), Vec2::new(name_size.x, rect.height())),
        Align2::LEFT_CENTER,
        galley,
    );
    x += name_size.x;
    if model.current {
        icons::paint(
            ui.painter(),
            pos2(x + 11.0, rect.center().y),
            icons::CHECK,
            12.0,
            c.text,
        );
        x += check_w;
    }
    if let Some(tag) = tag {
        let tag_rect = Rect::from_min_size(
            pos2(x + 6.0, rect.center().y - 8.0),
            Vec2::new(tag_w.min((right_edge - x - 6.0).max(0.0)), 16.0),
        );
        if tag_rect.width() > 16.0 {
            paint::panel(
                ui.painter(),
                tag_rect,
                theme.radius.xs,
                c.well,
                Stroke::NONE,
            );
            paint::text_in(
                ui,
                tag_rect,
                Align2::CENTER_CENTER,
                tag,
                theme.caption(),
                c.text_secondary,
            );
        }
    }

    if star.clicked() {
        events.push(Event::Star(model.clone()));
    } else if response.clicked() {
        events.push(Event::Pick(model.clone()));
    }
    if star.hovered() {
        tooltip(
            star,
            "Favourite",
            Some(&key_hint(Modifiers::COMMAND | Modifiers::SHIFT, Key::F)),
        );
    }
}

/// The line at the bottom: the settings, and the keys.
fn footer(ui: &mut Ui, band: Rect, width: f32, events: &mut Vec<Event>) {
    let theme = Theme::of(ui);
    let c = &theme.color;
    ui.painter()
        .hline(band.x_range(), band.top(), Stroke::new(1.0, c.border));
    let button = Rect::from_min_size(
        pos2(band.left() + theme.space.xs, band.center().y - 12.0),
        Vec2::new(110.0, 24.0),
    );
    if ui
        .put(
            button,
            TextButton::new("AI settings…")
                .kind(ButtonKind::Quiet)
                .icon(icons::SLIDERS_HORIZONTAL),
        )
        .clicked()
    {
        events.push(Event::Settings(None));
    }
    let hint = if width >= RAIL_FROM - 24.0 {
        "Up, Down move · Enter pick · Esc close"
    } else {
        "Esc close"
    };
    paint::text_in(
        ui,
        Rect::from_min_max(
            pos2(band.left() + 124.0, band.top()),
            pos2(band.right() - theme.space.lg, band.bottom()),
        ),
        Align2::RIGHT_CENTER,
        hint,
        theme.caption(),
        c.text_secondary,
    );
}

/// How the thinking level is drawn in the sheet.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Thinking {
    /// Not at all.
    Hidden,
    /// The levels as pills, with a sentence about the one chosen.
    Full(f32),
    /// The levels one at a time, with arrows, on a short tab.
    Stepper,
    /// A line saying the AI has none.
    Note,
}

impl Thinking {
    fn height(self) -> f32 {
        match self {
            Self::Hidden => 0.0,
            Self::Full(height) => height,
            Self::Stepper => 36.0,
            Self::Note => 28.0,
        }
    }
}

/// Decides how much room the thinking level takes: the pills and the
/// sentence when the list keeps four models in sight, one row on a short
/// tab, and nothing where it would squeeze the list.
fn thinking_layout(offered: bool, list_room: f32, width: f32, tab_h: f32) -> Thinking {
    if !offered {
        return if list_room - Thinking::Note.height() >= KEEP_ROWS {
            Thinking::Note
        } else {
            Thinking::Hidden
        };
    }
    // Two lines of pills when the sheet is narrow.
    let pills = if width >= 330.0 { 28.0 } else { 56.0 };
    let full = 8.0 + 20.0 + pills + 36.0;
    if tab_h >= SHORT_TAB && list_room - full >= KEEP_ROWS {
        Thinking::Full(full)
    } else if list_room - Thinking::Stepper.height() >= KEEP_ROWS {
        Thinking::Stepper
    } else {
        Thinking::Hidden
    }
}

/// The levels, the one the AI chooses by itself first.
fn levels() -> [Option<Effort>; 6] {
    [
        None,
        Some(Effort::Low),
        Some(Effort::Medium),
        Some(Effort::High),
        Some(Effort::XHigh),
        Some(Effort::Max),
    ]
}

/// What the note says where there is no thinking level to choose. Where the
/// AI offers one for other models, it is this model that does not; where it
/// offers none at all, it is the AI.
fn no_thinking_note(controller: &Controller, status: &ProviderStatus) -> String {
    let id = status.info.id.as_str();
    let model = controller.settings().provider(id).model();
    let name = match model {
        Some(model) if offers_effort(status, None) => Some(
            catalog::model_name(controller.models(id), model).unwrap_or_else(|| model.to_owned()),
        ),
        _ => None,
    };
    format!(
        "{} does not offer a thinking level.",
        name.as_deref().unwrap_or(&status.info.name)
    )
}

/// The thinking level: a choice where the AI can honour it, a note where
/// it cannot.
fn thinking_section(
    ui: &mut Ui,
    band: Rect,
    layout: Thinking,
    controller: &Controller,
    selected: Option<&ProviderStatus>,
    offered: bool,
    actions: &mut Vec<PanelAction>,
) {
    let theme = Theme::of(ui);
    let c = &theme.color;
    let Some(status) = selected else {
        return;
    };
    ui.painter()
        .hline(band.x_range(), band.top(), Stroke::new(1.0, c.border));
    let pad = theme.space.lg;
    if layout == Thinking::Note || !offered {
        let note = no_thinking_note(controller, status);
        let response = ui.interact(
            band,
            ui.make_persistent_id("chat-no-thinking"),
            Sense::hover(),
        );
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, note.as_str()));
        paint::text_in(
            ui,
            band.shrink2(Vec2::new(pad, 0.0)),
            Align2::LEFT_CENTER,
            &note,
            theme.small(),
            c.text_secondary,
        );
        return;
    }
    let current = controller.settings().provider(&status.info.id).effort;
    let all = levels();
    let at = all.iter().position(|level| *level == current).unwrap_or(0);
    let name_of = |level: Option<Effort>| level.map_or("Default", level_label);
    let mut choose = None;
    if layout == Thinking::Stepper {
        paint::text_in(
            ui,
            Rect::from_min_max(
                pos2(band.left() + pad, band.top()),
                pos2(band.left() + 120.0, band.bottom()),
            ),
            Align2::LEFT_CENTER,
            "Thinking level",
            theme.small_medium(),
            c.text,
        );
        let right = band.right() - pad;
        let next = Rect::from_center_size(pos2(right - 12.0, band.center().y), Vec2::splat(24.0));
        let prev = Rect::from_center_size(
            pos2(right - 12.0 - 24.0 - 76.0, band.center().y),
            Vec2::splat(24.0),
        );
        let label = Rect::from_min_max(
            pos2(prev.right(), band.top()),
            pos2(next.left(), band.bottom()),
        );
        paint::text_in(
            ui,
            label,
            Align2::CENTER_CENTER,
            name_of(current),
            theme.body_medium(),
            c.text,
        );
        let tip = level_help(current);
        // The steps stop at the ends: Default, then Low up to Max.
        let less = at.checked_sub(1).map(|at| all[at]);
        let more = all.get(at + 1).copied();
        let step = |ui: &mut Ui,
                    rect: Rect,
                    icon: &'static str,
                    tooltip: &'static str,
                    to: Option<Option<Effort>>| {
            ui.add_enabled_ui(to.is_some(), |ui| {
                ui.put(
                    rect,
                    crate::widgets::IconButton::new(icon)
                        .size(24.0)
                        .dimmed(true)
                        .tooltip(tooltip),
                )
                .on_hover_text(tip)
                .clicked()
            })
            .inner
            .then_some(to)
            .flatten()
        };
        if let Some(level) = step(ui, prev, icons::CARET_LEFT, "Less thinking", less) {
            choose = Some(level);
        }
        if let Some(level) = step(ui, next, icons::CARET_RIGHT, "More thinking", more) {
            choose = Some(level);
        }
    } else {
        let name = controller
            .settings()
            .provider(&status.info.id)
            .model()
            .and_then(|model| catalog::model_name(controller.models(&status.info.id), model))
            .unwrap_or_else(|| status.info.name.clone());
        paint::text_in(
            ui,
            Rect::from_min_max(
                pos2(band.left() + pad, band.top() + 8.0),
                pos2(band.left() + 160.0, band.top() + 28.0),
            ),
            Align2::LEFT_CENTER,
            "Thinking level",
            theme.small_medium(),
            c.text,
        );
        paint::text_in(
            ui,
            Rect::from_min_max(
                pos2(band.left() + 160.0, band.top() + 8.0),
                pos2(band.right() - pad, band.top() + 28.0),
            ),
            Align2::RIGHT_CENTER,
            &name,
            theme.small(),
            c.text_secondary,
        );
        // The pills wrap onto a second line when the sheet is narrow.
        let mut x = band.left() + pad;
        let mut y = band.top() + 32.0;
        let mut bottom = y;
        for level in all {
            let label = name_of(level);
            let width = paint::line(ui, label, theme.small_medium(), Color32::PLACEHOLDER)
                .size()
                .x
                + 18.0;
            if x + width > band.right() - pad + 0.5 {
                x = band.left() + pad;
                y += 28.0;
            }
            let rect = Rect::from_min_size(pos2(x, y), Vec2::new(width, 24.0));
            x += width + 4.0;
            bottom = rect.bottom();
            let active = level == current;
            let response = ui.interact(
                rect,
                ui.make_persistent_id(("chat-level", label)),
                Sense::click(),
            );
            response.widget_info(|| {
                egui::WidgetInfo::labeled(
                    egui::Role::Button,
                    true,
                    format!("Thinking level {label}"),
                )
            });
            let fill = if active {
                c.selected
            } else if response.hovered() {
                c.well_hover
            } else {
                c.well
            };
            paint::panel(
                ui.painter(),
                rect,
                theme.radius.sm,
                fill,
                Stroke::new(1.0, if active { c.border_strong } else { c.border }),
            );
            if response.has_focus() {
                paint::focus_ring(ui.painter(), rect, theme.radius.sm, c.focus_ring);
            }
            paint::text_in(
                ui,
                rect,
                Align2::CENTER_CENTER,
                label,
                theme.small_medium(),
                c.text,
            );
            if response.clicked() {
                choose = Some(level);
            }
        }
        let help = paint::wrapped(
            ui,
            level_help(current),
            theme.small(),
            c.text_secondary,
            band.width() - pad * 2.0,
            3,
        );
        ui.painter().galley(
            pos2(band.left() + pad, bottom + 6.0),
            help,
            c.text_secondary,
        );
    }
    if let Some(level) = choose {
        actions.push(PanelAction::SetEffort(level));
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::time::Duration;

    use moshionly_ai::{AiSettings, MemoryKeyStore, ModelInfo, ProviderRegistry};

    use super::*;
    use crate::chat::testing::{ScriptedProvider, ScriptedSource, offering_effort, statuses};

    /// Each AI that runs on the person's computer gets a tile of its own:
    /// no two share a letter, and Grok Build is not mistaken for Gemini CLI.
    #[test]
    fn every_subscription_ai_has_its_own_letter_on_its_tile() {
        let all = [
            ("claude-code", "Claude Code"),
            ("cursor-agent", "Cursor Agent"),
            ("codex", "Codex"),
            ("gemini-cli", "Gemini CLI"),
            ("grok-build", "Grok Build"),
        ];
        let letters: Vec<char> = all.iter().map(|(id, name)| mark(id, name).0).collect();
        let mut distinct = letters.clone();
        distinct.sort_unstable();
        distinct.dedup();
        assert_eq!(distinct.len(), letters.len(), "{letters:?}");
        assert_eq!(mark("grok-build", "Grok Build").0, 'K');
    }

    fn controller() -> Controller {
        controller_with(AiSettings::default())
    }

    fn controller_with(settings: AiSettings) -> Controller {
        let ready = offering_effort(statuses(&["claude-code", "anthropic"]), &["anthropic"]);
        let source = ScriptedSource::new(ready)
            .with_provider(
                ScriptedProvider::new("claude-code", Vec::new()).with_models(vec![
                    ModelInfo::new("default", "Default (as set in Claude Code)"),
                    ModelInfo::new("opus", "Opus"),
                ]),
            )
            .with_provider(
                ScriptedProvider::new("anthropic", Vec::new()).with_models(vec![
                    ModelInfo::new("claude-opus-5-5", "Claude Opus 5.5"),
                    ModelInfo::new("claude-sonnet-5-5", "Claude Sonnet 5.5"),
                    ModelInfo::new("claude-haiku-4-5", "Claude Haiku 4.5"),
                ]),
            );
        let registry = ProviderRegistry::new(settings, Arc::new(MemoryKeyStore::new()));
        let mut controller = Controller::new(registry, Arc::new(source), None);
        controller.ensure_checked();
        assert!(controller.settle(Duration::from_secs(10)));
        controller
    }

    #[test]
    fn the_chip_names_the_model_and_the_level_only_where_it_applies() {
        let mut controller = controller();
        // A command-line AI with no model chosen says "Default".
        let label = chip_label(&controller);
        assert_eq!(label.name, "Default");
        assert_eq!(label.level, None);
        assert_eq!(label.accessible, "Model: Claude Code Default. Change");

        controller.select("anthropic", Some("claude-sonnet-5-5".into()));
        assert!(controller.settle(Duration::from_secs(10)));
        controller.set_effort("anthropic", Some(Effort::High));
        let label = chip_label(&controller);
        assert_eq!(label.name, "Sonnet 5.5");
        assert_eq!(label.level, Some(Effort::High));
        assert_eq!(
            label.accessible,
            "Model: Anthropic Sonnet 5.5, thinking level High. Change"
        );

        // A model that takes no level shows none, whatever is saved.
        controller.select("anthropic", Some("claude-haiku-4-5".into()));
        let label = chip_label(&controller);
        assert_eq!(label.name, "Haiku 4.5");
        assert_eq!(label.level, None);

        // A level saved for an AI that cannot honour it is not shown.
        controller.select("claude-code", None);
        controller.set_effort("claude-code", Some(Effort::Max));
        assert_eq!(chip_label(&controller).level, None);
    }

    #[test]
    fn the_chip_never_names_a_model_that_is_not_the_default() {
        let settle =
            |controller: &mut Controller| assert!(controller.settle(Duration::from_secs(10)));
        // A list asked for with no model chosen says which model is the
        // default: the first it lists.
        let mut fresh = controller();
        fresh.select("anthropic", None);
        settle(&mut fresh);
        assert_eq!(chip_label(&fresh).name, "Opus 5.5");

        // With a model saved (the normal second launch) each AI leads its
        // list with that model, which says nothing about the default.
        let mut saved = AiSettings::default();
        saved.provider_mut("anthropic").model = Some("claude-sonnet-5-5".into());
        saved.provider_mut("claude-code").model = Some("opus".into());
        let mut controller = controller_with(saved);
        controller.select("anthropic", Some("claude-sonnet-5-5".into()));
        settle(&mut controller);
        assert_eq!(chip_label(&controller).name, "Sonnet 5.5");
        // Back to the default: the chip says "Default", not the model that
        // led the list.
        controller.select("anthropic", None);
        assert_eq!(chip_label(&controller).name, "Default");
        // The same for a command-line AI.
        controller.select("claude-code", Some("opus".into()));
        settle(&mut controller);
        assert_eq!(chip_label(&controller).name, "Opus");
        controller.select("claude-code", None);
        assert_eq!(chip_label(&controller).name, "Default");
    }

    #[test]
    fn key_hints_are_written_as_the_platform_writes_them() {
        let model_keys = Modifiers::COMMAND | Modifiers::SHIFT;
        // A Mac: symbols, in Apple's order.
        assert_eq!(key_hint_for(true, model_keys, Key::M), "⇧⌘M");
        assert_eq!(key_hint_for(true, model_keys, Key::F), "⇧⌘F");
        assert_eq!(key_hint_for(true, Modifiers::COMMAND, Key::Num1), "⌘1");
        // Everywhere else the words, and no Mac symbol at all.
        assert_eq!(key_hint_for(false, model_keys, Key::M), "Ctrl+Shift+M");
        assert_eq!(key_hint_for(false, model_keys, Key::F), "Ctrl+Shift+F");
        for (index, key) in NUMBER_KEYS.into_iter().enumerate() {
            let hint = key_hint_for(false, Modifiers::COMMAND, key);
            assert_eq!(hint, format!("Ctrl+{}", index + 1));
            assert!(!hint.contains(['⌘', '⇧', '⌥']), "{hint}");
        }
        // The number's label is measured, so "Ctrl+9" is never cut short.
        let ctx = egui::Context::default();
        crate::theme::install(&ctx);
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            let theme = Theme::of(ui);
            let wide = paint::line(ui, "Ctrl+9", theme.caption(), Color32::PLACEHOLDER);
            let narrow = paint::line(ui, "⌘9", theme.caption(), Color32::PLACEHOLDER);
            assert!(wide.size().x > 28.0 && narrow.size().x < wide.size().x);
        });
        output.shapes.clear();
        output.drop_without_applying_deltas();
    }

    #[test]
    fn a_row_name_says_the_modifier_the_system_has() {
        let row = ModelRow {
            provider: "anthropic".into(),
            provider_name: "Anthropic".into(),
            model: Some("claude-opus-5-5".into()),
            name: "Opus 5.5".into(),
            tag: None,
            current: true,
            favourite: false,
            in_favourites: false,
            number: Some(3),
        };
        assert_eq!(
            row_name_for(true, &row),
            "Opus 5.5, Anthropic, current, Command 3"
        );
        let elsewhere = row_name_for(false, &row);
        assert_eq!(elsewhere, "Opus 5.5, Anthropic, current, Control 3");
        assert!(!elsewhere.contains("Command"));
    }

    #[test]
    fn the_chip_without_an_ai_asks_to_choose_one() {
        let source = ScriptedSource::new(statuses(&[]));
        let registry =
            ProviderRegistry::new(AiSettings::default(), Arc::new(MemoryKeyStore::new()));
        let mut controller = Controller::new(registry, Arc::new(source), None);
        assert_eq!(chip_label(&controller).name, "Looking for your AI…");
        controller.ensure_checked();
        assert!(controller.settle(Duration::from_secs(10)));
        let label = chip_label(&controller);
        assert_eq!(label.name, "Choose an AI");
        assert_eq!(label.provider, None);
    }

    /// The width of `text` as the chip draws it.
    fn width(ui: &Ui, text: &str) -> f32 {
        let theme = Theme::of(ui);
        paint::line(ui, text, theme.body_medium(), Color32::PLACEHOLDER)
            .size()
            .x
    }

    #[test]
    fn the_level_word_is_shortened_then_dropped_so_the_chip_fits_at_every_width() {
        let ctx = egui::Context::default();
        crate::theme::install(&ctx);
        let output = ctx.run_ui(egui::RawInput::default(), |ui| {
            let label = ChipLabel {
                provider: Some(("anthropic".into(), "Anthropic".into())),
                name: "Sonnet 5.5".into(),
                level: Some(Effort::XHigh),
                accessible: String::new(),
                tip: String::new(),
            };
            let full = "Sonnet 5.5 · Extra high";
            let short = "Sonnet 5.5 · XH";
            assert!(width(ui, short) < width(ui, full));
            // Room for everything: the level in words.
            assert_eq!(chip_text(ui, &label, width(ui, full) + 1.0), full);
            // Less room: the level in fewer letters.
            assert_eq!(chip_text(ui, &label, width(ui, short) + 1.0), short);
            // Less still: the name alone.
            assert_eq!(chip_text(ui, &label, width(ui, short) - 1.0), "Sonnet 5.5");
            // No level: always the name.
            let plain = ChipLabel {
                level: None,
                ..label.clone()
            };
            assert_eq!(chip_text(ui, &plain, 400.0), "Sonnet 5.5");

            // At the narrowest panel the whole chip, drawn in the room
            // the toolbar leaves, is never wider than that room: 200
            // points wide, a box of 176, the buttons and gaps taken off.
            let room: f32 = 176.0 - 8.0 - 28.0 - 28.0 - 6.0 - 2.0 - 4.0;
            let chrome = 5.0 + 16.0 + 5.0 + 5.0 + 10.0 + 6.0;
            let text = chip_text(ui, &label, (room - chrome).max(0.0));
            let drawn = paint::elided(
                ui,
                &text,
                Theme::of(ui).body_medium(),
                Color32::WHITE,
                (room - chrome).max(0.0),
            );
            assert!(chrome + drawn.size().x <= room + 0.5);
        });
        output.drop_without_applying_deltas();
    }

    #[test]
    fn the_levels_have_plain_words_and_one_sentence_each() {
        assert_eq!(level_label(Effort::XHigh), "Extra high");
        assert_eq!(level_label(Effort::Low), "Low");
        for level in Effort::ALL {
            let help = level_help(Some(level));
            assert!(help.starts_with(level_label(level)), "{help}");
            assert!(help.ends_with('.'));
        }
        assert!(level_help(None).starts_with("Default"));
        // Words kept off the surface.
        for level in levels() {
            let help = level_help(level).to_lowercase();
            for word in ["effort", "token", "provider", "endpoint", "mcp"] {
                assert!(!help.contains(word), "{help}");
            }
        }
    }

    #[test]
    fn the_thinking_level_gives_way_to_the_list_on_short_tabs() {
        // A tall tab: the pills and the sentence.
        assert!(matches!(
            thinking_layout(true, 400.0, 296.0, 700.0),
            Thinking::Full(_)
        ));
        // A short tab: one row, or nothing where even that would squeeze
        // the list under six rows.
        assert_eq!(
            thinking_layout(true, 250.0, 296.0, 440.0),
            Thinking::Stepper
        );
        assert_eq!(thinking_layout(true, 173.0, 256.0, 380.0), Thinking::Hidden);
        // Where the AI has no level, a note that never costs the list its
        // rows.
        assert_eq!(thinking_layout(false, 250.0, 296.0, 700.0), Thinking::Note);
        assert_eq!(
            thinking_layout(false, 173.0, 256.0, 380.0),
            Thinking::Hidden
        );
    }
}
