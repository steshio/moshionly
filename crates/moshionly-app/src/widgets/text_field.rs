//! Text field and search field.

use egui::{Color32, Frame, Rect, Response, Sense, Stroke, TextEdit, Ui, Vec2};

use super::paint;
use crate::theme::{Theme, icons};

/// A single-line text field on a grey well, with an optional leading icon and
/// placeholder text. It takes the available width unless [`width`](Self::width)
/// is set.
#[must_use = "call show()"]
pub struct TextField<'a> {
    text: &'a mut String,
    hint: &'a str,
    name: Option<&'a str>,
    icon: Option<&'a str>,
    width: Option<f32>,
    clearable: bool,
    id: Option<egui::Id>,
}

/// What a [`TextField`] reports back.
pub struct TextFieldResponse {
    /// The response of the text input itself. `changed()` is true when the
    /// text was edited, `lost_focus()` when editing ended.
    pub response: Response,
    /// True on the frame the user pressed Enter in the field.
    pub submitted: bool,
}

impl<'a> TextField<'a> {
    /// A field editing `text`.
    pub fn new(text: &'a mut String) -> Self {
        Self {
            text,
            hint: "",
            name: None,
            icon: None,
            width: None,
            clearable: false,
            id: None,
        }
    }

    /// Placeholder shown while the field is empty.
    pub fn hint(mut self, hint: &'a str) -> Self {
        self.hint = hint;
        self
    }

    /// The name screen readers announce. Defaults to the placeholder.
    pub fn name(mut self, name: &'a str) -> Self {
        self.name = Some(name);
        self
    }

    /// A leading icon.
    pub fn icon(mut self, icon: &'a str) -> Self {
        self.icon = Some(icon);
        self
    }

    /// A fixed width instead of the available width.
    pub fn width(mut self, width: f32) -> Self {
        self.width = Some(width);
        self
    }

    /// Shows a small clear button while the field has text.
    pub fn clearable(mut self, clearable: bool) -> Self {
        self.clearable = clearable;
        self
    }

    /// A stable id, needed to move keyboard focus to the field from outside.
    pub fn id(mut self, id: egui::Id) -> Self {
        self.id = Some(id);
        self
    }

    /// Draws the field.
    pub fn show(self, ui: &mut Ui) -> TextFieldResponse {
        let theme = Theme::of(ui);
        let c = &theme.color;
        let width = self.width.unwrap_or_else(|| ui.available_width());
        let (rect, _) =
            ui.allocate_exact_size(Vec2::new(width, theme.size.control), Sense::hover());

        let id = self.id.unwrap_or_else(|| ui.next_auto_id());
        let focused = ui.memory(|m| m.has_focus(id));
        let hovered = ui.rect_contains_pointer(rect);
        let fill = if hovered && !focused {
            c.well_hover
        } else {
            c.well
        };
        let outline = if focused {
            Stroke::new(1.0, c.border_strong)
        } else {
            Stroke::NONE
        };
        paint::panel(ui.painter(), rect, theme.radius.sm, fill, outline);
        if focused {
            paint::focus_ring(ui.painter(), rect, theme.radius.sm, c.focus_ring);
        }

        let mut left = rect.left() + theme.space.md;
        if let Some(icon) = self.icon {
            icons::paint(
                ui.painter(),
                egui::pos2(left + theme.size.icon / 2.0 - 1.0, rect.center().y),
                icon,
                theme.size.icon - 2.0,
                c.text_secondary,
            );
            left += theme.size.icon + theme.space.xs;
        }
        let show_clear = self.clearable && !self.text.is_empty();
        let right = if show_clear {
            rect.right() - theme.size.control
        } else {
            rect.right() - theme.space.md
        };

        let text_height = ui.text_style_height(&egui::TextStyle::Body);
        let edit_rect = Rect::from_min_max(
            egui::pos2(left, rect.center().y - text_height / 2.0),
            egui::pos2(right, rect.center().y + text_height / 2.0),
        );
        let response = ui.put(
            edit_rect,
            TextEdit::singleline(self.text)
                .id(id)
                .hint_text(egui::RichText::new(self.hint).color(c.text_tertiary))
                .frame(Frame::NONE)
                .margin(egui::Margin::ZERO)
                .font(theme.body())
                .text_color(c.text)
                .background_color(Color32::TRANSPARENT)
                .desired_width(edit_rect.width()),
        );
        let submitted = response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));

        let name = self.name.unwrap_or(if self.hint.is_empty() {
            "Text"
        } else {
            self.hint
        });
        let mut response = response.accessible_name(name);
        if show_clear {
            let clear_rect = Rect::from_min_max(
                egui::pos2(rect.right() - theme.size.control, rect.top()),
                rect.max,
            );
            let clear = ui.interact(clear_rect, id.with("clear"), Sense::click());
            let ink = if clear.hovered() {
                c.text
            } else {
                c.text_secondary
            };
            icons::paint(ui.painter(), clear_rect.center(), icons::X, 12.0, ink);
            if clear.clicked() {
                self.text.clear();
                response.mark_changed();
            }
        }

        TextFieldResponse {
            response,
            submitted,
        }
    }
}

/// A search field: a text field with a magnifying glass, a "Search"
/// placeholder and a clear button.
pub fn search_field(ui: &mut Ui, query: &mut String) -> TextFieldResponse {
    TextField::new(query)
        .hint("Search")
        .icon(icons::MAGNIFYING_GLASS)
        .clearable(true)
        .show(ui)
}

/// A name being changed in place: what is typed so far, and why the last
/// try was refused, if it was.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct NameEdit {
    /// The name as typed.
    pub text: String,
    /// Said under the field when the name could not be used.
    pub note: Option<String>,
    /// The widest the field for this name has been: see
    /// [`steady_width`](Self::steady_width).
    reach: f32,
}

impl NameEdit {
    /// Starts changing the name `text`.
    pub fn new(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            note: None,
            reach: 0.0,
        }
    }

    /// How wide the field for this name is, while the name is typed, so
    /// that what sits beside it does not move with every key. `needed` is
    /// what the text as typed needs now. The first time, the field is as
    /// wide as the name needs plus `room`; after that it only grows, when
    /// the text no longer fits, and then by `room` more, so a long name
    /// moves its neighbours a few times and not with each letter. Never
    /// narrower than `least` nor wider than `most`.
    pub fn steady_width(&mut self, needed: f32, room: f32, least: f32, most: f32) -> f32 {
        if self.reach == 0.0 || needed > self.reach {
            self.reach = needed + room;
        }
        self.reach = self.reach.clamp(least, most);
        self.reach
    }
}

/// A field in `rect` for changing a name in place, in `font`. It takes the
/// keyboard with the whole name selected. Returns `Some(true)` when the
/// name is to be used (Enter, or a click elsewhere), `Some(false)` when
/// Escape cancelled it, and `None` while typing goes on. A note set on
/// `edit` shows under the field until the name changes.
pub fn name_field(
    ui: &mut Ui,
    rect: Rect,
    edit: &mut NameEdit,
    id: egui::Id,
    name: &str,
    font: egui::FontId,
) -> Option<bool> {
    let theme = Theme::of(ui);
    let c = &theme.color;
    paint::panel(
        ui.painter(),
        rect,
        theme.radius.sm,
        c.raised,
        Stroke::new(1.0, c.border_strong),
    );
    paint::focus_ring(ui.painter(), rect, theme.radius.sm, c.focus_ring);
    let height = ui.fonts_mut(|fonts| fonts.row_height(&font));
    let inner = Rect::from_min_max(
        egui::pos2(rect.left() + theme.space.sm, rect.center().y - height / 2.0),
        egui::pos2(
            rect.right() - theme.space.sm,
            rect.center().y + height / 2.0,
        ),
    );
    let before = edit.text.clone();
    let response = ui
        .put(
            inner,
            TextEdit::singleline(&mut edit.text)
                .id(id)
                .frame(Frame::NONE)
                .margin(egui::Margin::ZERO)
                .font(font)
                .text_color(c.text)
                .background_color(Color32::TRANSPARENT)
                .desired_width(inner.width()),
        )
        .accessible_name(name);
    if edit.text != before {
        edit.note = None;
    }
    // The field's first frame (it was not drawn the frame before) takes the
    // keyboard and selects the whole name, so typing replaces it. After a
    // refused name it takes the keyboard back with the text as typed.
    let pass = ui.ctx().cumulative_pass_nr();
    let drawn = id.with("drawn");
    let first = ui
        .data(|d| d.get_temp::<u64>(drawn))
        .is_none_or(|last| last + 1 < pass);
    ui.data_mut(|d| d.insert_temp(drawn, pass));
    if first {
        response.request_focus();
        let mut state = egui::text_edit::TextEditState::load(ui.ctx(), id).unwrap_or_default();
        state
            .cursor
            .set_char_range(Some(egui::text::CCursorRange::select_all_str(&edit.text)));
        state.store(ui.ctx(), id);
    } else if !response.has_focus() && !response.lost_focus() {
        response.request_focus();
    }
    if let Some(note) = &edit.note {
        field_note(ui, rect, note, id);
    }
    if response.lost_focus() {
        return Some(!ui.input(|i| i.key_pressed(egui::Key::Escape)));
    }
    None
}

/// The narrowest a note under a name field is: a field narrower than this
/// still gets a box that can be read.
const NOTE_LEAST_WIDTH: f32 = 160.0;

/// The most lines a note takes before it ends in an ellipsis.
const NOTE_MOST_LINES: usize = 5;

/// A short message in a box under `field`, over whatever is there. It is as
/// wide as the field, wraps its words inside that, and is kept inside the
/// part of the window the field is in (the card, the canvas) so that none
/// of it is cut off. Screen readers are told it too, politely: it speaks
/// when its words appear.
fn field_note(ui: &Ui, field: Rect, note: &str, id: egui::Id) {
    let theme = Theme::of(ui);
    let c = &theme.color;
    // Inside the window and inside the part of it the field is drawn in.
    let bounds = ui.clip_rect().intersect(ui.ctx().content_rect());
    let width = field.width().max(NOTE_LEAST_WIDTH).min(bounds.width());
    let galley = paint::wrapped(
        ui,
        note,
        theme.body(),
        c.danger,
        width - theme.space.md * 2.0,
        NOTE_MOST_LINES,
    );
    let size = Vec2::new(width, galley.size().y + theme.space.md * 2.0);
    let mut rect = Rect::from_min_size(field.left_bottom() + Vec2::new(0.0, theme.space.xs), size);
    // Moved left when it would reach past the right edge.
    let over = rect.right() - bounds.right();
    if over > 0.0 {
        rect = rect.translate(Vec2::new(
            -over.min(rect.left() - bounds.left()).max(0.0),
            0.0,
        ));
    }
    let painter = ui.ctx().layer_painter(egui::LayerId::new(
        egui::Order::Tooltip,
        egui::Id::unique("moshionly-field-note"),
    ));
    painter.add(theme.shadow.popup.as_shape(rect, theme.radius.sm));
    painter.rect(
        rect,
        theme.radius.sm,
        c.raised,
        Stroke::new(1.0, c.border),
        egui::StrokeKind::Inside,
    );
    painter.galley(
        paint::snap(rect.min + Vec2::splat(theme.space.md)),
        galley,
        c.danger,
    );
    // Painted text is invisible to screen readers: say it to them too.
    let note_id = id.with("note");
    let response = ui.interact(rect, note_id, Sense::hover());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, note));
    ui.ctx().accesskit_node_builder(note_id, |node| {
        node.set_live(egui::accesskit::Live::Polite);
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui_kittest::{Harness, kittest::Queryable as _};

    /// A name field of `field_width` at `left`, in a window `window` wide,
    /// with `note` under it.
    fn note_rect(window: f32, left: f32, field_width: f32, note: &str) -> Rect {
        let mut edit = NameEdit::new("Teaser");
        edit.note = Some(note.to_owned());
        let mut harness = Harness::builder()
            .with_size(Vec2::new(window, 240.0))
            .with_context_setup(crate::theme::install)
            .build_ui(move |ui| {
                let field =
                    Rect::from_min_size(egui::pos2(left, 20.0), Vec2::new(field_width, 28.0));
                let font = Theme::of(ui).body();
                name_field(
                    ui,
                    field,
                    &mut edit,
                    egui::Id::unique("field"),
                    "Name",
                    font,
                );
            });
        harness.run();
        harness.get_by_label(note).rect()
    }

    #[test]
    fn a_note_is_as_wide_as_its_field_and_stays_inside_the_window() {
        let note = "Another project in this folder is already called “Summer sale story”.";
        // As wide as the field, and wrapped inside that.
        let wide = note_rect(600.0, 40.0, 240.0, note);
        assert_eq!(wide.width(), 240.0);
        assert!(wide.height() > 45.0, "{wide:?}");
        // A field too narrow to read a note in: a readable one anyway.
        let narrow = note_rect(600.0, 40.0, 100.0, note);
        assert_eq!(narrow.width(), NOTE_LEAST_WIDTH);
        // At the window's right edge: moved left, not cut off.
        let edge = note_rect(300.0, 200.0, 100.0, note);
        assert_eq!(edge.width(), NOTE_LEAST_WIDTH);
        assert_eq!(edge.right(), 300.0, "{edge:?}");
        assert!(edge.left() >= 0.0);
        // Even in a window narrower than the note's least width.
        let tiny = note_rect(120.0, 20.0, 100.0, note);
        assert!(tiny.left() >= 0.0 && tiny.right() <= 120.0, "{tiny:?}");
    }

    #[test]
    fn a_field_widens_in_steps_and_never_narrows() {
        let mut edit = NameEdit::new("Teaser");
        let (room, least, most) = (64.0, 160.0, 280.0);
        // Opened on a short name: the least.
        assert_eq!(edit.steady_width(80.0, room, least, most), 160.0);
        // Typing that fits changes nothing; neither does deleting.
        assert_eq!(edit.steady_width(150.0, room, least, most), 160.0);
        assert_eq!(edit.steady_width(40.0, room, least, most), 160.0);
        // Text that no longer fits: a step wider, not just enough.
        assert_eq!(edit.steady_width(170.0, room, least, most), 234.0);
        assert_eq!(edit.steady_width(200.0, room, least, most), 234.0);
        assert_eq!(edit.steady_width(100.0, room, least, most), 234.0);
        // Never more than the most.
        assert_eq!(edit.steady_width(400.0, room, least, most), 280.0);
        assert_eq!(edit.steady_width(500.0, room, least, most), 280.0);
        // A long name to start with begins wide.
        let mut long = NameEdit::new("A long name indeed");
        assert_eq!(long.steady_width(200.0, room, least, most), 264.0);
    }
}
