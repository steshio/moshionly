//! The message box: its size, the text area that grows and scrolls, and
//! the row of buttons under it.
//!
//! The size of the box is worked out once a frame, in [`ComposerLayout`],
//! and the same numbers size it and draw it. The text is measured with the
//! very function the text field lays itself out with, so the box is exactly
//! as tall as the wrapped text needs, up to a cap, and then the text
//! scrolls inside it with the line being typed in view.

use std::sync::Arc;

use egui::{
    Align, Align2, Color32, Event, Frame, Galley, ImeEvent, InputState, Key, Layout, Margin, Pos2,
    Rect, RichText, ScrollArea, Sense, Shape, Stroke, TextBuffer, TextEdit, Ui, UiBuilder, Vec2,
    pos2,
    text::{CCursor, CCursorRange, LayoutJob},
};
use moshionly_ai::ImageData;

use super::Queued;
use super::images::ImageCache;
use super::panel::PanelAction;
use crate::theme::{Theme, Tone, icons};
use crate::widgets::{ButtonKind, IconButton, TextButton, paint, tooltip};

/// The height of one line of text in the box, in points.
pub const ROW_H: f32 = 20.0;
/// The fewest lines the box shows.
pub const MIN_ROWS: usize = 2;
/// The most lines the box grows to before it scrolls.
pub const MAX_ROWS: usize = 8;
/// The height of the row of buttons under the text.
pub const TOOLBAR_H: f32 = 40.0;
/// The space between the context row (or the top edge) and the text.
pub const TEXT_GAP: f32 = 8.0;
/// The space between the box and the panel's edges, above and below it.
pub const MARGIN: f32 = 12.0;
/// The side of a button in the row under the text.
pub const BUTTON: f32 = 28.0;

/// The line at the edge of the box.
const BORDER: f32 = 1.0;
/// Space left of the text.
const PAD_LEFT: f32 = 12.0;
/// Space right of the text, before the scroll bar's lane.
const PAD_RIGHT: f32 = 4.0;
/// The lane the scroll bar uses at the right of the text.
const GUTTER: f32 = 8.0;
/// The side of an attached picture's thumbnail.
pub const TILE: f32 = 40.0;
/// The space between thumbnails.
const TILE_GAP: f32 = 6.0;

/// Everything about the box's size, worked out once a frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ComposerLayout {
    /// The height of one line of text.
    pub row_h: f32,
    /// The width the text wraps at.
    pub text_w: f32,
    /// How tall the whole draft is when wrapped at `text_w`.
    pub wrapped_h: f32,
    /// The most lines the box shows before it scrolls.
    pub max_rows: usize,
    /// The lines the box shows now.
    pub rows: usize,
    /// The height of the text area: `rows` lines.
    pub text_h: f32,
    /// The height of what sits above the text: the selection chip and
    /// the thumbnails. Nothing when there are none.
    pub ctx_h: f32,
    /// The height of the whole box.
    pub total_h: f32,
}

impl ComposerLayout {
    /// The width the text wraps at in a box `box_w` wide.
    pub fn text_width(box_w: f32) -> f32 {
        (box_w - BORDER * 2.0 - PAD_LEFT - PAD_RIGHT - GUTTER).max(24.0)
    }

    /// The most lines the box may show in a panel `panel_h` tall with
    /// `ctx_h` above the text: 40 % of the panel, between three and eight
    /// lines.
    pub fn max_rows_for(panel_h: f32, ctx_h: f32, row_h: f32) -> usize {
        let room = 0.4 * panel_h - TOOLBAR_H - ctx_h - TEXT_GAP;
        let room = room.clamp(3.0 * row_h, MAX_ROWS as f32 * row_h);
        ((room / row_h).floor() as usize).clamp(3, MAX_ROWS)
    }

    /// The layout for a draft that wraps to `wrapped_h` in a box `box_w`
    /// wide in a panel `panel_h` tall.
    pub fn from_wrapped(box_w: f32, panel_h: f32, wrapped_h: f32, ctx_h: f32) -> Self {
        let row_h = ROW_H;
        let max_rows = Self::max_rows_for(panel_h, ctx_h, row_h);
        // A little under a whole line counts as that line, so that rounding
        // never adds one.
        let wanted = ((wrapped_h / row_h) - 0.001).ceil().max(0.0) as usize;
        let rows = wanted.clamp(MIN_ROWS, max_rows);
        let text_h = rows as f32 * row_h;
        Self {
            row_h,
            text_w: Self::text_width(box_w),
            wrapped_h,
            max_rows,
            rows,
            text_h,
            ctx_h,
            total_h: ctx_h + TEXT_GAP + text_h + TOOLBAR_H,
        }
    }

    /// This layout with the text area at most `rows` lines tall (never under
    /// two): the box scrolls inside itself sooner, and is shorter.
    pub fn with_at_most(&self, rows: usize) -> Self {
        let max_rows = rows.max(MIN_ROWS).min(self.max_rows);
        let rows = self.rows.min(max_rows);
        let text_h = rows as f32 * self.row_h;
        Self {
            max_rows,
            rows,
            text_h,
            total_h: self.ctx_h + TEXT_GAP + text_h + TOOLBAR_H,
            ..*self
        }
    }

    /// The layout of `draft` in a box `box_w` wide in a panel `panel_h`
    /// tall, measured with the font the text field uses.
    pub fn compute(ui: &Ui, box_w: f32, panel_h: f32, draft: &str, ctx_h: f32) -> Self {
        let text_w = Self::text_width(box_w);
        let wrapped_h = galley(ui, draft, text_w).size().y;
        Self::from_wrapped(box_w, panel_h, wrapped_h, ctx_h)
    }
}

/// The text of the box laid out at `wrap_width`. The text field uses this
/// to draw itself and [`ComposerLayout`] uses it to measure, so the two
/// always agree.
fn galley(ui: &Ui, text: &str, wrap_width: f32) -> Arc<Galley> {
    let theme = Theme::of(ui);
    let mut job = LayoutJob::simple(
        text.to_owned(),
        theme.body(),
        Color32::PLACEHOLDER,
        wrap_width,
    );
    // The caret can sit after a space at the end of a line.
    job.keep_trailing_whitespace = true;
    for section in &mut job.sections {
        section.format.line_height = Some(ROW_H);
    }
    ui.fonts_mut(|fonts| fonts.layout_job(job))
}

/// What the box did last frame, for tests and for finding out why it looks
/// the way it does.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ComposerReport {
    /// The size the box was given.
    pub layout: Option<ComposerLayout>,
    /// The lines the text field itself laid the draft out in.
    pub galley_rows: usize,
    /// How far the text is scrolled.
    pub scroll_offset: f32,
    /// How tall the part of the text that shows is.
    pub viewport_h: f32,
    /// How tall all the text is.
    pub content_h: f32,
    /// Whether the line with the caret is inside the part that shows.
    pub caret_in_view: bool,
    /// Where the caret is on screen.
    pub caret: Option<Rect>,
    /// Where the part of the text that shows is on screen.
    pub viewport: Rect,
    /// Whether the box has the keyboard.
    pub focused: bool,
}

/// The id of the text field. It is the same wherever it is asked for.
pub fn text_id(_ui: &Ui) -> egui::Id {
    egui::Id::unique("chat-composer")
}

impl Default for ComposerReport {
    fn default() -> Self {
        Self {
            layout: None,
            galley_rows: 0,
            scroll_offset: 0.0,
            viewport_h: 0.0,
            content_h: 0.0,
            caret_in_view: true,
            caret: None,
            viewport: Rect::NOTHING,
            focused: false,
        }
    }
}

/// What the person did in the box this frame.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct BoxEvents {
    /// Enter (or ⌘Enter) was pressed in the box.
    pub enter: bool,
    /// The selection chip was pressed.
    pub toggle_selection: bool,
    /// The box has the keyboard.
    pub focused: bool,
}

/// What the box needs from the panel.
pub struct BoxInputs<'a> {
    /// The text being written.
    pub draft: &'a mut String,
    /// What the field says while it is empty.
    pub hint: &'a str,
    /// Pictures waiting to be sent.
    pub attachments: &'a [ImageData],
    /// Whether an answer is arriving. The box can be typed in all the
    /// same, and Escape (taken by the panel) then stops the answer instead
    /// of leaving the box.
    pub busy: bool,
    /// Gives the box the keyboard this frame.
    pub focus: bool,
    /// Puts the caret after the last character this frame.
    pub caret_to_end: bool,
    /// The selection chip above the text, when something is selected.
    pub selection: Option<&'a SelectionView>,
}

/// Draws the box in `rect` (its exact size, from `layout`) and returns
/// what happened in it. `report` is filled in.
pub fn draw_box(
    ui: &mut Ui,
    rect: Rect,
    layout: &ComposerLayout,
    inputs: BoxInputs<'_>,
    images: &mut ImageCache,
    actions: &mut Vec<PanelAction>,
    report: &mut ComposerReport,
) -> BoxEvents {
    let theme = Theme::of(ui);
    let c = &theme.color;
    let id = text_id(ui);
    if inputs.focus {
        ui.memory_mut(|m| m.request_focus(id));
    }
    if inputs.caret_to_end {
        let mut state = TextEdit::load_state(ui.ctx(), id).unwrap_or_default();
        let end = CCursor::new(inputs.draft.chars().count());
        state.cursor.set_char_range(Some(CCursorRange::one(end)));
        state.store(ui.ctx(), id);
    }
    let focused = ui.memory(|m| m.has_focus(id));
    let radius = theme.radius.md;

    paint::panel(
        ui.painter(),
        rect,
        radius,
        c.well,
        Stroke::new(
            BORDER,
            if focused {
                c.focus_ring
            } else {
                c.border_strong
            },
        ),
    );
    if focused {
        // The ring is one line thicker than the box.
        ui.painter().rect_stroke(
            rect.expand(1.0),
            crate::theme::corner(radius + 1.0),
            Stroke::new(1.0, c.focus_ring.gamma_multiply(0.35)),
            egui::StrokeKind::Inside,
        );
    }

    let left = rect.left() + BORDER + PAD_LEFT;
    let mut toggle_selection = false;
    if let Some(selection) = inputs.selection {
        toggle_selection = selection_chip(ui, pos2(left, rect.top() + theme.space.xs), selection);
    }
    if !inputs.attachments.is_empty() {
        let width = rect.width() - BORDER * 2.0 - PAD_LEFT * 2.0;
        let above = if inputs.selection.is_some() {
            CHIP_ROW_H
        } else {
            theme.space.xs
        };
        let strip = Rect::from_min_size(
            pos2(left, rect.top() + above),
            Vec2::new(width, strip_height(inputs.attachments.len(), width)),
        );
        attachment_strip(ui, strip, inputs.attachments, images, actions);
    }

    // The text, in an area that grows with it and scrolls past its cap.
    let text_rect = Rect::from_min_size(
        pos2(left, rect.top() + layout.ctx_h + TEXT_GAP),
        Vec2::new(layout.text_w + GUTTER, layout.text_h),
    );
    let mut enter = false;
    {
        let mut child = ui.new_child(UiBuilder::new().max_rect(text_rect));
        // The area's own fade is painted in the panel's colour, not the
        // box's: the box draws its own, in its own.
        child.style_mut().spacing.scroll.fade.strength = 0.0;
        // Every line is `ROW_H` high, whatever the font's own height is.
        let font_row = child.fonts_mut(|f| f.row_height(&theme.body()));
        child.spacing_mut().extra_text_line_spacing = (ROW_H - font_row).max(0.0);
        // An input method that is composing owns Enter, in this frame and
        // the next ones, until it commits.
        let composing_id = id.with("composing");
        let was_composing = child
            .data(|d| d.get_temp::<bool>(composing_id))
            .unwrap_or(false);
        if focused {
            let (found, composing) = child.input_mut(|input| take_enter(input, was_composing));
            child.data_mut(|d| d.insert_temp(composing_id, composing));
            enter = found;
        }
        let mut layouter =
            |ui: &Ui, text: &dyn TextBuffer, wrap_width: f32| galley(ui, text.as_str(), wrap_width);
        let scrolled = ScrollArea::vertical()
            .id_salt("chat-composer-scroll")
            .max_height(layout.text_h)
            // Without this the area believes it is at least 64 points tall,
            // sees text that fits in that, and never scrolls.
            .min_scrolled_height(0.0)
            .auto_shrink([false, false])
            .show(&mut child, |ui| {
                let edit = TextEdit::multiline(inputs.draft)
                    .id(id)
                    .hint_text(RichText::new(inputs.hint).color(c.text_secondary))
                    .frame(Frame::NONE)
                    .margin(Margin::ZERO)
                    .font(theme.body())
                    .text_color(c.text)
                    .background_color(Color32::TRANSPARENT)
                    .desired_width(layout.text_w)
                    .desired_rows(layout.rows)
                    .layouter(&mut layouter);
                let mut filter = edit.get_event_filter();
                filter.escape = inputs.busy;
                let edit = edit.event_filter(filter);
                let output = edit.show(ui);
                let response = output.response.response.clone();
                response.clone().accessible_name("Message");
                // The text field sizes itself before it takes in this
                // frame's keys, so a frame that changes the text or the
                // caret scrolls to the caret in the next one, when the area
                // is as big as the text.
                let pending_id = id.with("scroll-to-caret");
                let rows_id = id.with("rows");
                let pending = ui.data(|d| d.get_temp::<bool>(pending_id)).unwrap_or(false);
                let last_rows = ui.data(|d| d.get_temp::<usize>(rows_id));
                if pending
                    && ui.memory(|m| m.has_focus(id))
                    && let Some(range) = output.cursor_range
                {
                    let caret = output
                        .galley
                        .pos_from_cursor(range.primary)
                        .translate(output.galley_pos.to_vec2());
                    ui.scroll_to_rect(caret.expand2(Vec2::new(0.0, 1.0)), None);
                }
                let again = response.changed() || last_rows.is_some_and(|rows| rows != layout.rows);
                ui.data_mut(|d| {
                    d.insert_temp(pending_id, again);
                    d.insert_temp(rows_id, layout.rows);
                });
                if again {
                    ui.ctx().request_repaint();
                }
                output
            });
        let output = scrolled.inner;
        let caret = output.cursor_range.map(|range| {
            output
                .galley
                .pos_from_cursor(range.primary)
                .translate(output.galley_pos.to_vec2())
        });
        *report = ComposerReport {
            layout: Some(*layout),
            galley_rows: output.galley.rows.len(),
            scroll_offset: scrolled.state.clamped_offset().y,
            viewport_h: scrolled.inner_rect.height(),
            content_h: scrolled.content_size.y,
            caret,
            viewport: scrolled.inner_rect,
            caret_in_view: caret.is_none_or(|caret| {
                caret.top() >= scrolled.inner_rect.top() - 1.0
                    && caret.bottom() <= scrolled.inner_rect.bottom() + 1.0
            }),
            focused,
        };
        // A fade shows that there is more text above.
        if scrolled.state.clamped_offset().y > 0.5 {
            fade_top(ui, scrolled.inner_rect, c.well);
        }
    }
    BoxEvents {
        enter,
        toggle_selection,
        focused,
    }
}

/// Paints a short fade from `fill` to nothing at the top of `rect`.
fn fade_top(ui: &Ui, rect: Rect, fill: Color32) {
    let height = 14.0_f32.min(rect.height() / 2.0);
    let mut mesh = egui::Mesh::default();
    let clear = Color32::TRANSPARENT;
    let top = Rect::from_min_size(rect.min, Vec2::new(rect.width(), height));
    mesh.colored_vertex(top.left_top(), fill);
    mesh.colored_vertex(top.right_top(), fill);
    mesh.colored_vertex(top.right_bottom(), clear);
    mesh.colored_vertex(top.left_bottom(), clear);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    ui.painter().add(egui::Shape::mesh(mesh));
}

/// Removes an Enter press that sends from this frame's input and says
/// whether there was one, and whether an input method is composing text
/// at the end of the frame (`composing` says whether it was at the start).
///
/// Enter alone sends, and so does Enter with ⌘ or Ctrl. Enter with Shift
/// (or Alt) is left for the text, which starts a new line. While an input
/// method is composing, its Enter belongs to it: nothing is sent and no
/// line is started.
pub fn take_enter(input: &mut InputState, mut composing: bool) -> (bool, bool) {
    let mut found = false;
    input.events.retain(|event| {
        match event {
            Event::Ime(ImeEvent::Preedit { text, .. }) => composing = !text.is_empty(),
            Event::Ime(ImeEvent::Commit(_)) => composing = false,
            Event::Key {
                key: Key::Enter,
                pressed: true,
                modifiers,
                ..
            } if !modifiers.shift && !modifiers.alt => {
                found |= !composing;
                return false;
            }
            _ => {}
        }
        true
    });
    (found, composing)
}

/// How many thumbnails fit side by side in a strip `width` wide: at least
/// one.
pub fn strip_columns(width: f32) -> usize {
    (((width + TILE_GAP) / (TILE + TILE_GAP)).floor() as usize).max(1)
}

/// How tall the strip of `count` attached pictures is when it is `width`
/// wide: as many rows as they need, so every one is in sight.
pub fn strip_height(count: usize, width: f32) -> f32 {
    let rows = count.div_ceil(strip_columns(width));
    rows as f32 * (TILE + TILE_GAP) - if rows > 0 { TILE_GAP } else { 0.0 }
}

/// The height of the row with the selection chip.
pub const CHIP_ROW_H: f32 = 30.0;

/// How tall the part above the text is for `pictures` attached pictures in
/// a box `box_w` wide, with the selection chip above them when there is
/// one.
pub fn context_height(box_w: f32, pictures: usize, chip: bool) -> f32 {
    let chip_h = if chip { CHIP_ROW_H } else { 0.0 };
    if pictures == 0 {
        return chip_h;
    }
    let width = box_w - BORDER * 2.0 - PAD_LEFT * 2.0;
    // Under the chip the pictures start right away; alone they sit a little
    // below the edge.
    let gap = if chip { 0.0 } else { 4.0 };
    chip_h + gap + strip_height(pictures, width)
}

/// The selection the AI will look at, as the chip shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SelectionView {
    /// "Card" or "3 layers".
    pub label: String,
    /// The person left it out of the next message.
    pub off: bool,
}

/// The selection chip in `rect`'s row: pressing it leaves the selection
/// out of the next message, or puts it back. True when it was pressed.
fn selection_chip(ui: &mut Ui, origin: Pos2, selection: &SelectionView) -> bool {
    let theme = Theme::of(ui);
    let c = &theme.color;
    let tone = c.tone(Tone::Neutral);
    let (text, ink) = if selection.off {
        ("Selection off", c.text_secondary)
    } else {
        (selection.label.as_str(), tone.text)
    };
    let galley = paint::line(ui, text, theme.small_medium(), ink);
    let width =
        6.0 + 12.0 + 4.0 + galley.size().x + if selection.off { 6.0 } else { 4.0 + 9.0 + 6.0 };
    let rect = Rect::from_min_size(origin, Vec2::new(width, 22.0));
    let name = if selection.off {
        "Selection off. Include it in the next message".to_owned()
    } else {
        format!(
            "Selection: {}. Leave it out of the next message",
            selection.label
        )
    };
    let response = ui.interact(
        rect,
        ui.make_persistent_id("chat-selection-chip"),
        Sense::click(),
    );
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name.as_str()));
    let (fill, outline) = if selection.off {
        (Color32::TRANSPARENT, c.border_strong)
    } else if response.hovered() {
        (tone.soft.gamma_multiply(1.2), tone.outline)
    } else {
        (tone.soft, tone.outline)
    };
    paint::panel(
        ui.painter(),
        rect,
        theme.radius.full,
        fill,
        Stroke::new(1.0, outline),
    );
    if response.has_focus() {
        paint::focus_ring(ui.painter(), rect, 11.0, c.focus_ring);
    }
    icons::paint(
        ui.painter(),
        pos2(rect.left() + 12.0, rect.center().y),
        icons::STACK,
        12.0,
        ink,
    );
    let text_pos = pos2(rect.left() + 22.0, rect.center().y - galley.size().y / 2.0);
    let size = galley.size();
    ui.painter().galley(paint::snap(text_pos), galley, ink);
    if selection.off {
        // A line through the words: it is not being sent.
        ui.painter().hline(
            text_pos.x..=text_pos.x + size.x,
            rect.center().y,
            Stroke::new(1.0, ink),
        );
    } else {
        icons::paint(
            ui.painter(),
            pos2(rect.right() - 11.0, rect.center().y),
            icons::X,
            9.0,
            ink,
        );
    }
    let tip = if selection.off {
        "Send the selection with the next message"
    } else {
        "Do not send the selection with the next message"
    };
    tooltip(response.clone(), tip, None);
    response.clicked()
}

/// The height of the banner that says an AI cannot edit yet, for `text` in
/// a box `box_w` wide.
pub fn banner_height(ui: &Ui, box_w: f32, text: &str) -> f32 {
    let theme = Theme::of(ui);
    let galley = banner_galley(ui, box_w, text, Color32::PLACEHOLDER);
    10.0 + galley.size().y + theme.space.sm + 24.0 + 10.0
}

fn banner_galley(ui: &Ui, box_w: f32, text: &str, ink: Color32) -> Arc<Galley> {
    let theme = Theme::of(ui);
    let mut job = LayoutJob::simple(
        text.to_owned(),
        theme.body(),
        ink,
        (box_w - 20.0 - 24.0).max(40.0),
    );
    for section in &mut job.sections {
        section.format.line_height = Some(17.0);
    }
    ui.fonts_mut(|fonts| fonts.layout_job(job))
}

/// The banner above the box that says an AI can talk but cannot edit the
/// file until agents can connect, with a button that leads to the window
/// that turns that on. True when the button was pressed.
pub fn banner(ui: &mut Ui, rect: Rect, text: &str) -> bool {
    let theme = Theme::of(ui);
    let c = &theme.color;
    let tone = c.tone(Tone::Amber);
    paint::panel(
        ui.painter(),
        rect,
        theme.radius.md,
        tone.soft,
        Stroke::new(1.0, tone.outline),
    );
    icons::paint(
        ui.painter(),
        pos2(rect.left() + 18.0, rect.top() + 18.0),
        icons::WARNING,
        14.0,
        tone.text,
    );
    let galley = banner_galley(ui, rect.width(), text, c.text);
    let text_pos = pos2(rect.left() + 32.0, rect.top() + 10.0);
    let height = galley.size().y;
    let response = ui.interact(rect, ui.make_persistent_id("chat-banner"), Sense::hover());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, text));
    ui.painter().galley(text_pos, galley, c.text);
    let button = Rect::from_min_size(
        pos2(rect.left() + 32.0, text_pos.y + height + theme.space.sm),
        Vec2::new(90.0, 24.0),
    );
    ui.put(
        button,
        TextButton::new("Turn on…").kind(ButtonKind::Secondary),
    )
    .clicked()
}

/// The pictures waiting to be sent, each with a remove button, in rows
/// that fill `rect`.
fn attachment_strip(
    ui: &mut Ui,
    rect: Rect,
    attachments: &[ImageData],
    images: &mut ImageCache,
    actions: &mut Vec<PanelAction>,
) {
    let theme = Theme::of(ui);
    let c = &theme.color;
    let columns = strip_columns(rect.width());
    for (index, picture) in attachments.iter().enumerate() {
        let (row, column) = (index / columns, index % columns);
        let cell = Rect::from_min_size(
            rect.min + Vec2::new(column as f32, row as f32) * (TILE + TILE_GAP),
            Vec2::splat(TILE),
        );
        ui.painter().rect_filled(cell, theme.radius.sm, c.surface);
        match images.texture(ui.ctx(), picture) {
            Some(texture) => {
                let size = texture.size_vec2();
                let scale = (TILE / size.x).max(TILE / size.y);
                let uv = Rect::from_center_size(
                    pos2(0.5, 0.5),
                    Vec2::new(TILE / (size.x * scale), TILE / (size.y * scale)),
                );
                ui.painter().add(
                    egui::epaint::RectShape::filled(
                        cell,
                        crate::theme::corner(theme.radius.sm),
                        Color32::WHITE,
                    )
                    .with_texture(texture.id(), uv),
                );
            }
            None => icons::paint(
                ui.painter(),
                cell.center(),
                icons::IMAGE,
                18.0,
                c.text_secondary,
            ),
        }
        // A 24 point target over the corner, a small circle inside it.
        let target =
            Rect::from_center_size(cell.right_top() + Vec2::new(-10.0, 10.0), Vec2::splat(24.0));
        let response = ui.interact(
            target,
            ui.make_persistent_id(("chat-remove", index)),
            Sense::click(),
        );
        response
            .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Remove picture"));
        let dot = Rect::from_center_size(target.center(), Vec2::splat(14.0));
        ui.painter().circle_filled(dot.center(), 7.0, c.raised);
        ui.painter()
            .circle_stroke(dot.center(), 7.0, Stroke::new(1.0, c.border_strong));
        icons::paint(ui.painter(), dot.center(), icons::X, 9.0, c.text);
        if response.has_focus() {
            paint::focus_ring(ui.painter(), dot, 7.0, c.focus_ring);
        }
        if response.clicked() {
            actions.push(PanelAction::RemoveAttachment(index));
        }
    }
}

/// The paperclip, `BUTTON` wide, in `rect`. True when it was pressed.
pub fn attach_button(ui: &mut Ui, rect: Rect, enabled: bool, tip: &str) -> bool {
    let button = IconButton::new(icons::PAPERCLIP)
        .size(BUTTON)
        .dimmed(true)
        .tooltip(tip);
    ui.add_enabled_ui(enabled, |ui| ui.put(rect, button))
        .inner
        .clicked()
}

/// The send button: solid accent when there is something to send.
pub fn send_button(ui: &mut Ui, rect: Rect, ready: bool) -> bool {
    let theme = Theme::of(ui);
    let c = &theme.color;
    // A button with nothing to send is inert: the keyboard passes it by.
    let sense = if ready {
        Sense::click()
    } else {
        Sense::hover()
    };
    let response = ui.interact(rect, ui.make_persistent_id("chat-send"), sense);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ready, "Send"));
    let (fill, ink) = if !ready {
        (c.well_hover, c.text_secondary)
    } else if response.is_pointer_button_down_on() {
        (c.accent_pressed, c.text_on_accent)
    } else if response.hovered() {
        (c.accent_hover, c.text_on_accent)
    } else {
        (c.accent, c.text_on_accent)
    };
    ui.painter().rect_filled(rect, theme.radius.sm, fill);
    if response.has_focus() {
        paint::focus_ring(ui.painter(), rect, theme.radius.sm, c.focus_ring);
    }
    icons::paint(ui.painter(), rect.center(), icons::ARROW_UP, 14.0, ink);
    let clicked = ready && response.clicked();
    tooltip(response, "Send", Some("↵"));
    clicked
}

/// The stop button shown while an answer arrives.
pub fn stop_button(ui: &mut Ui, rect: Rect, stopping: bool) -> bool {
    let theme = Theme::of(ui);
    let c = &theme.color;
    let response = ui.interact(rect, ui.make_persistent_id("chat-stop"), Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, !stopping, "Stop"));
    let fill = if stopping {
        c.well_hover
    } else if response.is_pointer_button_down_on() {
        c.text.gamma_multiply(0.75)
    } else if response.hovered() {
        c.text.gamma_multiply(0.9)
    } else {
        c.text
    };
    ui.painter().rect_filled(rect, theme.radius.sm, fill);
    if response.has_focus() {
        paint::focus_ring(ui.painter(), rect, theme.radius.sm, c.focus_ring);
    }
    if stopping {
        let spinner = Rect::from_center_size(rect.center(), Vec2::splat(12.0));
        ui.place(
            spinner,
            egui::Spinner::new().size(12.0).color(c.text_secondary),
        );
    } else {
        ui.painter().rect_filled(
            Rect::from_center_size(rect.center(), Vec2::splat(9.0)),
            2.0,
            c.surface,
        );
    }
    let clicked = !stopping && response.clicked();
    tooltip(
        response,
        if stopping { "Stopping…" } else { "Stop" },
        Some("Esc"),
    );
    clicked
}

/// The height of the card that shows a message waiting for its turn.
pub const QUEUE_CARD_H: f32 = 32.0;
/// The height of the line under the box while an answer arrives.
pub const STATUS_H: f32 = 24.0;
/// The height of the line of keys under the box in an empty chat.
pub const HINT_H: f32 = 14.0;

/// What the person chose on the card of the waiting message.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QueueChoice {
    /// Put the message back in the box.
    Edit,
    /// Forget the message.
    Remove,
    /// Send the message now.
    Send,
}

/// The card above the box with the one message waiting for its turn.
/// `idle` is true when no answer is arriving, which is when a message that
/// did not go by itself (after Stop or an error) can be sent by hand.
pub fn queue_card(ui: &mut Ui, rect: Rect, queued: &Queued, idle: bool) -> Option<QueueChoice> {
    let theme = Theme::of(ui);
    let c = &theme.color;
    dashed_outline(ui, rect, theme.radius.md, Stroke::new(1.0, c.border_strong));
    let mut choice = None;
    let mut buttons = ui.new_child(
        UiBuilder::new()
            .max_rect(rect.shrink2(Vec2::new(4.0, 0.0)))
            .layout(Layout::right_to_left(Align::Center)),
    );
    buttons.spacing_mut().item_spacing.x = 2.0;
    if buttons
        .add(
            IconButton::new(icons::X)
                .dimmed(true)
                .tooltip("Remove queued message"),
        )
        .clicked()
    {
        choice = Some(QueueChoice::Remove);
    }
    if buttons
        .add(
            IconButton::new(icons::PENCIL_SIMPLE)
                .dimmed(true)
                .tooltip("Edit queued message"),
        )
        .clicked()
    {
        choice = Some(QueueChoice::Edit);
    }
    if idle
        && buttons
            .add(TextButton::new("Send").kind(ButtonKind::Secondary))
            .clicked()
    {
        choice = Some(QueueChoice::Send);
    }
    let label = paint::line(ui, "Next", theme.small_medium(), c.text_secondary);
    let text_left = rect.left() + 10.0 + label.size().x + theme.space.md;
    let label_rect = Rect::from_min_max(
        pos2(rect.left() + 10.0, rect.top()),
        pos2(text_left, rect.bottom()),
    );
    paint::galley_in(ui.painter(), label_rect, Align2::LEFT_CENTER, label);
    let first_line = queued
        .text
        .lines()
        .find(|line| !line.trim().is_empty())
        .unwrap_or_default();
    let shown = if first_line.is_empty() {
        "Pictures"
    } else {
        first_line
    };
    let text_rect = Rect::from_min_max(
        pos2(text_left, rect.top()),
        pos2(buttons.min_rect().left() - theme.space.sm, rect.bottom()),
    );
    let response = ui.interact(
        text_rect,
        ui.make_persistent_id("chat-queued-text"),
        Sense::hover(),
    );
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::Role::Label, true, format!("Next message: {shown}"))
    });
    paint::text_in(
        ui,
        text_rect,
        Align2::LEFT_CENTER,
        shown,
        theme.small(),
        c.text,
    );
    choice
}

/// A dashed line around a rounded rectangle.
fn dashed_outline(ui: &Ui, rect: Rect, radius: f32, stroke: Stroke) {
    let r = radius.min(rect.width() / 2.0).min(rect.height() / 2.0);
    let mut path: Vec<Pos2> = Vec::new();
    let corners = [
        (pos2(rect.right() - r, rect.top() + r), -90.0_f32),
        (pos2(rect.right() - r, rect.bottom() - r), 0.0),
        (pos2(rect.left() + r, rect.bottom() - r), 90.0),
        (pos2(rect.left() + r, rect.top() + r), 180.0),
    ];
    for (center, start) in corners {
        for step in 0..=6 {
            let angle = (start + 15.0 * step as f32).to_radians();
            path.push(center + Vec2::angled(angle) * r);
        }
    }
    path.push(path[0]);
    ui.painter()
        .extend(Shape::dashed_line(&path, stroke, 4.0, 3.0));
}

/// The line under the box while an answer arrives: what the AI is working
/// on, and how to stop it. `artboard` is named only once the AI has begun to
/// change the file; before that the line says it is working.
pub fn status_line(ui: &mut Ui, rect: Rect, editing: Option<&str>) {
    let theme = Theme::of(ui);
    let c = &theme.color;
    let spinner =
        Rect::from_center_size(pos2(rect.left() + 6.0, rect.center().y), Vec2::splat(12.0));
    ui.place(
        spinner,
        egui::Spinner::new().size(12.0).color(c.text_secondary),
    );
    let text = match editing {
        Some(name) => format!("Editing “{name}”"),
        None => "Working…".to_owned(),
    };
    let keys = keycap_width(ui, "Esc");
    let stop_label = paint::line(ui, "to stop", theme.small(), c.text_secondary);
    let right = rect.right() - theme.space.xs;
    let stop_left = right - stop_label.size().x;
    let key_left = stop_left - theme.space.sm - keys;
    let text_rect = Rect::from_min_max(
        pos2(spinner.right() + theme.space.sm, rect.top()),
        pos2(key_left - theme.space.md, rect.bottom()),
    );
    let response = ui.interact(
        text_rect,
        ui.make_persistent_id("chat-status"),
        Sense::hover(),
    );
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, &text));
    paint::text_in(
        ui,
        text_rect,
        Align2::LEFT_CENTER,
        &text,
        theme.small(),
        c.text_secondary,
    );
    paint::galley_in(
        ui.painter(),
        Rect::from_min_max(pos2(stop_left, rect.top()), pos2(right, rect.bottom())),
        Align2::LEFT_CENTER,
        stop_label,
    );
    keycap(
        ui,
        Rect::from_min_max(
            pos2(key_left, rect.top()),
            pos2(key_left + keys, rect.bottom()),
        ),
        "Esc",
    );
}

/// The keys under the box in an empty chat, as a screen reader says them.
const HINT: &str = "Enter to send · Shift+Enter for a new line · Esc stops the AI";

/// The hint cut down, in order, for a narrow box. The key that stops the AI
/// is in all of them: it is the one a person most needs to find.
const SHORTER_HINTS: [&str; 2] = ["Enter to send · Esc stops the AI", "Esc stops the AI"];

/// The longest of the hint's wordings that `fits` the room, and the shortest
/// when none does.
fn hint_text(fits: impl Fn(&str) -> bool) -> &'static str {
    [HINT, SHORTER_HINTS[0], SHORTER_HINTS[1]]
        .into_iter()
        .find(|text| fits(text))
        .unwrap_or(SHORTER_HINTS[1])
}

/// The line of keys under the box in an empty chat. In a narrow box it says
/// less, never a sentence cut off in the middle.
pub fn hint_line(ui: &mut Ui, rect: Rect) {
    let theme = Theme::of(ui);
    let room = rect.width() - theme.space.xs * 2.0;
    let text = hint_text(|text| {
        paint::line(ui, text, theme.caption(), Color32::PLACEHOLDER)
            .size()
            .x
            <= room
    });
    let response = ui.interact(rect, ui.make_persistent_id("chat-hint"), Sense::hover());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, HINT));
    paint::text_in(
        ui,
        rect.shrink2(Vec2::new(theme.space.xs, 0.0)),
        Align2::LEFT_CENTER,
        text,
        theme.caption(),
        theme.color.text_secondary,
    );
}

/// How wide a key's cap is when it says `label`.
fn keycap_width(ui: &Ui, label: &str) -> f32 {
    let theme = Theme::of(ui);
    paint::line(ui, label, theme.caption(), Color32::PLACEHOLDER)
        .size()
        .x
        + 8.0
}

/// A small rounded cap with a key's name.
fn keycap(ui: &Ui, rect: Rect, label: &str) {
    let theme = Theme::of(ui);
    let c = &theme.color;
    let cap = Rect::from_center_size(rect.center(), Vec2::new(rect.width(), 16.0));
    paint::panel(
        ui.painter(),
        cap,
        theme.radius.xs,
        c.well,
        Stroke::new(1.0, c.border_strong),
    );
    paint::text_in(
        ui,
        cap,
        Align2::CENTER_CENTER,
        label,
        theme.caption(),
        c.text_secondary,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The text the hint line paints in a box `box_w` wide.
    fn painted_hint(box_w: f32) -> String {
        fn texts(shape: &Shape, found: &mut Vec<String>) {
            match shape {
                Shape::Text(text) => found.push(text.galley.job.text.clone()),
                Shape::Vec(shapes) => shapes.iter().for_each(|shape| texts(shape, found)),
                _ => {}
            }
        }
        let ctx = egui::Context::default();
        crate::theme::install(&ctx);
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            let rect = Rect::from_min_size(pos2(0.0, 0.0), Vec2::new(box_w, 12.0));
            hint_line(ui, rect);
        });
        let shapes = std::mem::take(&mut output.shapes);
        output.drop_without_applying_deltas();
        let mut found = Vec::new();
        for clipped in &shapes {
            texts(&clipped.shape, &mut found);
        }
        found
            .into_iter()
            .find(|text| text.contains("Esc"))
            .unwrap_or_default()
    }

    #[test]
    fn the_hint_says_less_in_a_narrow_box_and_never_loses_the_key_that_stops_the_ai() {
        // As wide as the box leaves it at 480, 320, 280 and 200 points.
        for (box_w, whole) in [(456.0, true), (296.0, true), (256.0, false), (176.0, false)] {
            let text = painted_hint(box_w);
            assert!(text.contains("Esc"), "no stop key at {box_w}: {text:?}");
            assert!(!text.contains('…'), "cut off at {box_w}: {text:?}");
            assert_eq!(text == HINT, whole, "{box_w}: {text:?}");
        }
        assert_eq!(painted_hint(256.0), "Enter to send · Esc stops the AI");
        assert_eq!(painted_hint(176.0), "Enter to send · Esc stops the AI");
        // Narrower than any panel: the stop key alone.
        assert_eq!(painted_hint(120.0), "Esc stops the AI");
        // The choice itself: the longest wording that fits.
        assert_eq!(hint_text(|_| true), HINT);
        assert_eq!(hint_text(|text| text.len() < 40), SHORTER_HINTS[0]);
        assert_eq!(hint_text(|_| false), SHORTER_HINTS[1]);
    }

    #[test]
    fn a_layout_can_be_made_shorter_but_never_under_two_lines() {
        let layout = ComposerLayout::from_wrapped(296.0, 700.0, 400.0, 30.0);
        assert_eq!(layout.rows, 8);
        let shorter = layout.with_at_most(3);
        assert_eq!(
            (shorter.rows, shorter.max_rows, shorter.text_h),
            (3, 3, 60.0)
        );
        assert_eq!(shorter.total_h, 30.0 + TEXT_GAP + 60.0 + TOOLBAR_H);
        let least = layout.with_at_most(0);
        assert_eq!((least.rows, least.max_rows), (2, 2));
        // It never makes a box taller than it was.
        assert_eq!(layout.with_at_most(20), layout);
    }

    #[test]
    fn the_text_is_as_wide_as_the_box_leaves_it() {
        // 296 wide at the panel's usual width: 270 for the text.
        assert_eq!(ComposerLayout::text_width(296.0), 270.0);
        assert_eq!(ComposerLayout::text_width(256.0), 230.0);
        assert_eq!(ComposerLayout::text_width(456.0), 430.0);
    }

    #[test]
    fn the_box_grows_with_the_wrapped_text_between_two_rows_and_its_cap() {
        let layout = |wrapped_h: f32, panel_h: f32| {
            ComposerLayout::from_wrapped(296.0, panel_h, wrapped_h, 0.0)
        };
        // Nothing, or one line, still shows two.
        assert_eq!(layout(0.0, 700.0).rows, 2);
        assert_eq!(layout(20.0, 700.0).rows, 2);
        assert_eq!(layout(40.0, 700.0).rows, 2);
        assert_eq!(layout(41.0, 700.0).rows, 3);
        assert_eq!(layout(100.0, 700.0).rows, 5);
        // Past eight lines it stops growing: 160 points.
        let tall = layout(2000.0, 700.0);
        assert_eq!((tall.rows, tall.text_h), (8, 160.0));
        assert_eq!(tall.total_h, 8.0 + 160.0 + 40.0);
    }

    #[test]
    fn a_short_panel_keeps_the_conversation_in_sight() {
        // 380 tall with a chip above the text: three lines at most.
        let short = ComposerLayout::from_wrapped(256.0, 380.0, 2000.0, 30.0);
        assert_eq!(short.max_rows, 3);
        assert_eq!(short.rows, 3);
        // The same panel without anything above the text has room for more.
        assert_eq!(ComposerLayout::max_rows_for(380.0, 0.0, ROW_H), 5);
        assert_eq!(ComposerLayout::max_rows_for(380.0, 30.0, ROW_H), 3);
        assert_eq!(ComposerLayout::max_rows_for(500.0, 0.0, ROW_H), 7);
        assert_eq!(ComposerLayout::max_rows_for(700.0, 0.0, ROW_H), 8);
        // Never fewer than three, however short the panel.
        assert_eq!(ComposerLayout::max_rows_for(200.0, 30.0, ROW_H), 3);
    }

    #[test]
    fn attached_pictures_wrap_onto_as_many_rows_as_they_need() {
        // 40 point pictures with 6 point gaps: six fit in 270 points.
        assert_eq!(strip_columns(270.0), 6);
        assert_eq!(strip_height(0, 270.0), 0.0);
        assert_eq!(strip_height(6, 270.0), 40.0);
        assert_eq!(strip_height(7, 270.0), 86.0);
        assert_eq!(strip_height(12, 270.0), 86.0);
        // Too narrow for even one still shows them, one per row.
        assert_eq!(strip_columns(20.0), 1);
        assert_eq!(strip_height(2, 20.0), 86.0);
        assert_eq!(context_height(296.0, 0, false), 0.0);
        assert_eq!(context_height(296.0, 3, false), 44.0);
        // The chip takes a row of its own, with the pictures under it.
        assert_eq!(context_height(296.0, 0, true), CHIP_ROW_H);
        assert_eq!(context_height(296.0, 3, true), CHIP_ROW_H + 40.0);
    }
}
