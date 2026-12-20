//! What the panel shows before the first message: a welcome with ideas to
//! start from, a way to connect an AI when none is ready, or a note while
//! the AIs are being looked for.

use std::sync::Arc;

use egui::{
    Align, Align2, Color32, Direction, Galley, Layout, Rect, Response, ScrollArea, Sense, Stroke,
    Ui, UiBuilder, Vec2, Widget, pos2,
};

use super::AgentStatus;
use super::catalog::{self, Catalog, Row};
use super::controller::Controller;
use super::header::paint_light;
use super::messages;
use super::panel::{PanelAction, suggestions};
use super::picker::tile;
use crate::shell::AgentLight;
use crate::theme::{Theme, icons};
use crate::widgets::{ButtonKind, TextButton, divider, empty_state, paint};

/// How long the look for AIs may take before the person is told, in seconds.
const SLOW_AFTER: f64 = 10.0;

/// What the empty panel needs besides the controller.
pub struct EmptyView<'a, 'b> {
    /// Whether layers are selected, which changes the ideas.
    pub has_selection: bool,
    /// Whether agents can connect.
    pub agents: Option<&'a AgentStatus<'a>>,
    /// The window's time in seconds.
    pub now: f64,
    /// When the look for AIs began, while it goes on.
    pub checking_since: &'b mut Option<f64>,
}

/// A centred tile, a headline and a few words under it. Returns where the
/// next thing goes.
fn hero(ui: &mut Ui, icon: &str, title: &str, body: &str) {
    let theme = Theme::of(ui);
    let c = &theme.color;
    let width = ui.available_width();
    let text_width = (width - theme.space.xl * 2.0).clamp(80.0, 270.0);
    let mut job =
        egui::text::LayoutJob::simple(body.to_owned(), theme.body(), c.text_secondary, text_width);
    job.halign = Align::Center;
    let body_galley = ui.painter().layout_job(job);
    let title_h = theme.type_scale.heading * 1.4;
    let height = 48.0 + theme.space.lg + title_h + theme.space.xs + body_galley.size().y;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
    let tile = Rect::from_center_size(pos2(rect.center().x, rect.top() + 24.0), Vec2::splat(48.0));
    ui.painter().rect_filled(tile, theme.radius.lg, c.ai_soft);
    icons::paint(ui.painter(), tile.center(), icon, 22.0, c.ai_text);
    let mut y = tile.bottom() + theme.space.lg;
    let title_rect = Rect::from_min_size(pos2(rect.left(), y), Vec2::new(width, title_h));
    let response = ui.interact(
        title_rect,
        ui.make_persistent_id("chat-empty-title"),
        Sense::hover(),
    );
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Heading, true, title));
    paint::text_in(
        ui,
        title_rect,
        Align2::CENTER_CENTER,
        title,
        theme.heading(),
        c.text,
    );
    y += title_h + theme.space.xs;
    let response = ui.interact(
        Rect::from_min_size(
            pos2(rect.center().x - text_width / 2.0, y),
            body_galley.size(),
        ),
        ui.make_persistent_id("chat-empty-body"),
        Sense::hover(),
    );
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, body));
    // The text is centred on the position it is painted at.
    ui.painter().galley(
        paint::snap(pos2(rect.center().x, y)),
        body_galley,
        c.text_secondary,
    );
}

/// Puts `widget` in `rect`, which the caller reserved, and leaves where the
/// next thing goes where it was. `Ui::put` moves that to just below the
/// widget, which for a button inside a list sent the next thing back up
/// over the list.
fn place(ui: &mut Ui, rect: Rect, widget: impl Widget) -> Response {
    let mut child = ui.new_child(
        UiBuilder::new()
            .max_rect(rect)
            .layout(Layout::centered_and_justified(Direction::TopDown)),
    );
    child.add(widget)
}

/// The empty panel.
pub fn body(
    ui: &mut Ui,
    controller: &Controller,
    view: EmptyView<'_, '_>,
    actions: &mut Vec<PanelAction>,
) {
    let theme = Theme::of(ui);
    if let Some(problem) = controller.runtime_problem() {
        empty_state(
            ui,
            icons::WARNING,
            "The chat could not start",
            &format!("Moshionly could not start the chat's background work: {problem}"),
            None,
        );
        return;
    }
    ScrollArea::vertical()
        .id_salt("chat-empty")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.add_space(theme.space.xl);
            let pad = theme.space.xl;
            let area = ui.available_rect_before_wrap();
            let mut inner = ui.new_child(
                UiBuilder::new()
                    .max_rect(Rect::from_min_max(
                        pos2(area.left() + pad, area.top()),
                        pos2(area.right() - pad, area.bottom()),
                    ))
                    .layout(Layout::top_down(Align::Min)),
            );
            inner.spacing_mut().item_spacing.y = theme.space.sm;
            if controller.selected().is_some() {
                *view.checking_since = None;
                welcome(&mut inner, view.has_selection, actions);
            } else if controller.statuses().is_none() {
                looking(&mut inner, controller, view, actions);
            } else {
                *view.checking_since = None;
                no_ai(&mut inner, controller, view.agents, actions);
            }
            let used = inner.min_rect();
            ui.allocate_rect(
                Rect::from_min_max(area.min, pos2(area.right(), used.bottom() + theme.space.xl)),
                Sense::hover(),
            );
        });
}

/// An AI is ready: what the chat is for, and three ideas to start from.
fn welcome(ui: &mut Ui, has_selection: bool, actions: &mut Vec<PanelAction>) {
    let theme = Theme::of(ui);
    hero(
        ui,
        icons::SPARKLE,
        "Design with AI",
        "Describe a change and the AI makes it in this file. You can undo anything it does.",
    );
    ui.add_space(theme.space.md);
    for prompt in suggestions(has_selection) {
        if messages::suggestion(ui, prompt).clicked() {
            actions.push(PanelAction::Fill(prompt.to_owned()));
        }
    }
}

/// The AIs are being looked for: grey bars, and after a while a note.
fn looking(
    ui: &mut Ui,
    controller: &Controller,
    view: EmptyView<'_, '_>,
    actions: &mut Vec<PanelAction>,
) {
    let theme = Theme::of(ui);
    let c = &theme.color;
    let since = *view.checking_since.get_or_insert(view.now);
    hero(
        ui,
        icons::PLUG,
        "Looking for your AI…",
        "Checking which assistants are on this computer and which keys are set.",
    );
    ui.add_space(theme.space.lg);
    let (rect, _) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), 3.0 * 14.0), Sense::hover());
    for (index, width) in [0.9_f32, 0.7, 0.5].into_iter().enumerate() {
        let bar = Rect::from_min_size(
            pos2(rect.left(), rect.top() + index as f32 * 14.0 + 4.0),
            Vec2::new(rect.width() * width, 6.0),
        );
        ui.painter().rect_filled(bar, 3.0, c.well_hover);
    }
    if view.now - since >= SLOW_AFTER {
        ui.add_space(theme.space.md);
        let label = "This is taking a while.";
        let (row, response) = ui.allocate_exact_size(
            Vec2::new(ui.available_width(), theme.size.control),
            Sense::hover(),
        );
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, label));
        paint::text_in(
            ui,
            row,
            Align2::LEFT_CENTER,
            label,
            theme.body(),
            c.text_secondary,
        );
        if ui
            .add(TextButton::new("Try again").kind(ButtonKind::Secondary))
            .clicked()
        {
            *view.checking_since = Some(view.now);
            actions.push(PanelAction::RecheckAis);
        }
    } else {
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_secs_f64(
                SLOW_AFTER - (view.now - since),
            ));
    }
    let _ = controller;
}

/// How a row of the list uses the room it has.
enum Shape {
    /// The name, the reason and the button on one line.
    Line,
    /// The name with the reason under it (wrapped to the room beside the
    /// button), and the button at the right.
    Stack(Arc<Galley>),
    /// The name with the reason under it, and the button on a line of its
    /// own below, for a list too narrow to hold the button at the right.
    Tall(Arc<Galley>),
}

/// Where the words of a row begin, after the AI's tile.
const TEXT_LEFT: f32 = 34.0;
/// The space at the right of a row, and between its parts.
const ROW_PAD: f32 = 10.0;
const ROW_GAP: f32 = 8.0;
/// The Sign in button of a row.
fn sign_in_button() -> TextButton<'static> {
    TextButton::new("Sign in").kind(ButtonKind::Secondary)
}

/// The size the Sign in button is drawn at. The room reserved for it is
/// exactly this, so the button lines up with the words it sits beside or
/// under, and with the right end of the row's hairlines.
fn sign_in_size(ui: &Ui) -> Vec2 {
    sign_in_button().natural_size(ui)
}
/// A row with everything on one line.
const LINE_H: f32 = 36.0;
/// Space above and below the words of a stacked row.
const STACK_PAD: f32 = 8.0;

/// The height of the line an AI's name is on.
fn name_height(theme: &Theme) -> f32 {
    theme.type_scale.body * 1.4
}

/// A row of the list, measured for the list's width.
struct Laid<'a> {
    row: &'a catalog::NotReady,
    shape: Shape,
    height: f32,
}

impl Laid<'_> {
    fn signs_in(&self) -> bool {
        signs_in(self.row)
    }
}

/// Whether a row has the Sign in button.
fn signs_in(row: &catalog::NotReady) -> bool {
    row.button == Some("Sign in")
}

/// What the button takes of a row's width beside the words.
fn button_room(row: &catalog::NotReady, sign_in: Vec2) -> f32 {
    if signs_in(row) {
        ROW_GAP + sign_in.x
    } else {
        0.0
    }
}

/// Measures every row for a list `width` wide. All rows are one line when
/// each of them fits on one; otherwise they all stack, so the list keeps
/// one look, and a row whose button has no room beside its words puts the
/// button below them.
fn lay_out<'a>(ui: &Ui, rows: &'a [catalog::NotReady], width: f32) -> Vec<Laid<'a>> {
    let theme = Theme::of(ui);
    let c = &theme.color;
    let sign_in = sign_in_size(ui);
    let widths: Vec<(f32, f32)> = rows
        .iter()
        .map(|row| {
            let name = paint::line(ui, &row.name, theme.body_medium(), c.text);
            let reason = paint::line(ui, row.reason, theme.small(), c.text_secondary);
            (name.size().x, reason.size().x)
        })
        .collect();
    let on_a_line = rows.iter().zip(&widths).all(|(row, (name, reason))| {
        TEXT_LEFT + name + ROW_GAP + reason + button_room(row, sign_in) + ROW_PAD <= width
    });
    rows.iter()
        .zip(widths)
        .map(|(row, (name, _))| {
            if on_a_line {
                return Laid {
                    row,
                    shape: Shape::Line,
                    height: LINE_H,
                };
            }
            let beside = TEXT_LEFT + name + button_room(row, sign_in) + ROW_PAD <= width;
            let below = signs_in(row) && !beside;
            let room = width
                - TEXT_LEFT
                - ROW_PAD
                - if below {
                    0.0
                } else {
                    button_room(row, sign_in)
                };
            let reason = paint::wrapped(ui, row.reason, theme.small(), c.text_secondary, room, 2);
            let words = STACK_PAD + name_height(theme) + reason.size().y;
            if below {
                Laid {
                    row,
                    shape: Shape::Tall(reason),
                    height: words + ROW_GAP + sign_in.y + STACK_PAD,
                }
            } else {
                Laid {
                    row,
                    shape: Shape::Stack(reason),
                    height: words + STACK_PAD,
                }
            }
        })
        .collect()
}

/// Paints a row's tile and words. Returns where its Sign in button goes,
/// when it has one.
fn paint_row(ui: &Ui, rect: Rect, row: &Laid<'_>) -> Option<Rect> {
    let theme = Theme::of(ui);
    let c = &theme.color;
    let right = rect.right() - ROW_PAD;
    let left = rect.left() + TEXT_LEFT;
    let sign_in = sign_in_size(ui);
    // The button's right edge is the right end of the row's hairlines.
    let at_right = |top: f32| Rect::from_min_size(pos2(right - sign_in.x, top), sign_in);
    let tile_at = |y: f32| {
        let (provider, name) = (&row.row.provider, &row.row.name);
        tile(ui, pos2(rect.left() + 18.0, y), 16.0, provider, name);
    };
    match &row.shape {
        Shape::Line => {
            tile_at(rect.center().y);
            let reason_right = right - button_room(row.row, sign_in);
            let reason = paint::line(ui, row.row.reason, theme.small(), c.text_secondary);
            let reason_left = reason_right - reason.size().x;
            let line = |from: f32, to: f32| {
                Rect::from_min_max(pos2(from, rect.top()), pos2(to, rect.bottom()))
            };
            paint::galley_in(
                ui.painter(),
                line(reason_left, reason_right),
                Align2::LEFT_CENTER,
                reason,
            );
            paint::text_in(
                ui,
                line(left, reason_left - ROW_GAP),
                Align2::LEFT_CENTER,
                &row.row.name,
                theme.body_medium(),
                c.text,
            );
            row.signs_in()
                .then(|| at_right(rect.center().y - sign_in.y / 2.0))
        }
        Shape::Stack(reason) | Shape::Tall(reason) => {
            let name_h = name_height(theme);
            let below = matches!(row.shape, Shape::Tall(_));
            let room = right
                - left
                - if below {
                    0.0
                } else {
                    button_room(row.row, sign_in)
                };
            let name_top = rect.top() + STACK_PAD;
            tile_at(name_top + name_h / 2.0);
            paint::text_in(
                ui,
                Rect::from_min_size(pos2(left, name_top), Vec2::new(room, name_h)),
                Align2::LEFT_CENTER,
                &row.row.name,
                theme.body_medium(),
                c.text,
            );
            let words_top = name_top + name_h;
            let words_bottom = words_top + reason.size().y;
            paint::galley_in(
                ui.painter(),
                Rect::from_min_max(pos2(left, words_top), pos2(left + room, words_bottom)),
                Align2::LEFT_TOP,
                reason.clone(),
            );
            row.signs_in().then(|| {
                if below {
                    // Under the words, from their left edge.
                    Rect::from_min_size(pos2(left, words_bottom + ROW_GAP), sign_in)
                } else {
                    at_right(rect.center().y - sign_in.y / 2.0)
                }
            })
        }
    }
}

/// The AIs that cannot be used yet, one row each in a card, with a Sign in
/// button on those that only need it. The card is as tall as its rows, and
/// what comes after it goes below it.
fn not_ready_list(ui: &mut Ui, rows: &[catalog::NotReady], actions: &mut Vec<PanelAction>) {
    let theme = Theme::of(ui);
    let c = &theme.color;
    let width = ui.available_width();
    let laid = lay_out(ui, rows, width);
    let height: f32 = laid.iter().map(|row| row.height).sum();
    let (card, _) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
    if rows.is_empty() {
        return;
    }
    paint::panel(
        ui.painter(),
        card,
        theme.radius.md,
        c.well,
        Stroke::new(1.0, c.border),
    );
    let mut top = card.top();
    for (index, row) in laid.iter().enumerate() {
        let rect = Rect::from_min_size(pos2(card.left(), top), Vec2::new(width, row.height));
        top += row.height;
        if index > 0 {
            ui.painter()
                .hline(rect.x_range().shrink(ROW_PAD), rect.top(), theme.hairline());
        }
        let label = format!("{}, {}", row.row.name, row.row.reason);
        let response = ui.interact(
            rect,
            ui.make_persistent_id(("chat-ai-row", &row.row.provider)),
            Sense::hover(),
        );
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, label.as_str()));
        if let Some(button) = paint_row(ui, rect, row)
            && place(ui, button, sign_in_button()).clicked()
        {
            actions.push(PanelAction::OpenSettings(Some(row.row.provider.clone())));
        }
    }
}

/// No AI is ready: what each one needs, one button to set up, and the way
/// to work from another app.
fn no_ai(
    ui: &mut Ui,
    controller: &Controller,
    agents: Option<&AgentStatus<'_>>,
    actions: &mut Vec<PanelAction>,
) {
    let theme = Theme::of(ui);
    let c = &theme.color;
    hero(
        ui,
        icons::PLUG,
        "Connect an AI to start",
        "Use an assistant already on this computer, or an API key from an AI company.",
    );
    ui.add_space(theme.space.md);

    // One row for each AI that was checked.
    let lookup = |id: &str| controller.models(id);
    let catalog = Catalog {
        statuses: controller.statuses(),
        selected: None,
        settings: controller.settings(),
        models: &lookup,
    };
    let rows: Vec<catalog::NotReady> = catalog::not_ready_rows(&catalog)
        .into_iter()
        .filter_map(|row| match row {
            Row::NotReady(row) => Some(row),
            _ => None,
        })
        .collect();
    not_ready_list(ui, &rows, actions);
    // The button has a place of its own below the list.
    ui.add_space(theme.space.md);
    let (set_up, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 32.0), Sense::hover());
    if place(
        ui,
        set_up,
        TextButton::primary("Set up AI").fill_width(true),
    )
    .clicked()
    {
        actions.push(PanelAction::OpenSettings(None));
    }

    // For work from a terminal.
    if let Some(agents) = agents {
        ui.add_space(theme.space.lg);
        divider(ui);
        ui.add_space(theme.space.lg);
        let heading = "Work from another app";
        let (row, response) = ui.allocate_exact_size(
            Vec2::new(ui.available_width(), theme.size.control),
            Sense::hover(),
        );
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Heading, true, heading));
        paint::text_in(
            ui,
            row,
            Align2::LEFT_CENTER,
            heading,
            theme.body_strong(),
            c.text,
        );
        let words = "Let an agent in a terminal edit this file.";
        let galley = paint::wrapped(
            ui,
            words,
            theme.body(),
            c.text_secondary,
            ui.available_width(),
            3,
        );
        let (text, response) = ui.allocate_exact_size(galley.size(), Sense::hover());
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, words));
        ui.painter().galley(text.min, galley, c.text_secondary);
        ui.add_space(theme.space.sm);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = theme.space.md;
            if ui
                .add(TextButton::new("Connect an agent…").kind(ButtonKind::Secondary))
                .clicked()
            {
                actions.push(PanelAction::ConnectAgent);
            }
            let word = match agents.light {
                AgentLight::Running => "On",
                AgentLight::Off => "Off",
                AgentLight::Unavailable => "Not available",
            };
            let width = 16.0
                + paint::line(ui, word, theme.small_medium(), Color32::PLACEHOLDER)
                    .size()
                    .x;
            let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 24.0), Sense::hover());
            response.widget_info(|| {
                egui::WidgetInfo::labeled(egui::Role::Label, true, format!("Agents: {word}"))
            });
            paint_light(ui, pos2(rect.left() + 6.0, rect.center().y), agents.light);
            paint::text_in(
                ui,
                Rect::from_min_max(pos2(rect.left() + 16.0, rect.top()), rect.max),
                Align2::LEFT_CENTER,
                word,
                theme.small_medium(),
                c.text_secondary,
            );
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(
        provider: &str,
        name: &str,
        reason: &'static str,
        button: &'static str,
    ) -> catalog::NotReady {
        catalog::NotReady {
            provider: provider.to_owned(),
            name: name.to_owned(),
            reason,
            button: Some(button),
        }
    }

    /// The list a computer with two AIs installed but not signed in gets.
    fn rows() -> Vec<catalog::NotReady> {
        let sign_in = "Installed. Sign-in needed";
        vec![
            row("claude-code", "Claude Code", sign_in, "Sign in"),
            row("cursor-agent", "Cursor Agent", sign_in, "Sign in"),
            row("codex", "Codex", "Not installed", "How to install"),
            row(
                "gemini-cli",
                "Gemini CLI",
                "Not installed",
                "How to install",
            ),
            row(
                "grok-build",
                "Grok Build",
                "Not installed",
                "How to install",
            ),
            row("anthropic", "Anthropic", "No key yet", "Add a key"),
        ]
    }

    /// How each row is laid out in a list `width` wide: `line`, `stack` or
    /// `tall`, and its height.
    fn laid_out(width: f32) -> Vec<(&'static str, f32)> {
        let rows = rows();
        let ctx = egui::Context::default();
        crate::theme::install(&ctx);
        let mut shapes = Vec::new();
        let output = ctx.run_ui(egui::RawInput::default(), |ui| {
            shapes = lay_out(ui, &rows, width)
                .iter()
                .map(|row| {
                    let shape = match row.shape {
                        Shape::Line => "line",
                        Shape::Stack(_) => "stack",
                        Shape::Tall(_) => "tall",
                    };
                    (shape, row.height)
                })
                .collect();
        });
        output.drop_without_applying_deltas();
        shapes
    }

    /// The size of the Sign in button.
    fn sign_in_size_for_test() -> Vec2 {
        let ctx = egui::Context::default();
        crate::theme::install(&ctx);
        let mut size = Vec2::ZERO;
        let output = ctx.run_ui(egui::RawInput::default(), |ui| size = sign_in_size(ui));
        output.drop_without_applying_deltas();
        size
    }

    /// A row of the list as it is drawn: how it is laid out, the boxes of its
    /// text, the room `paint_row` reserves for its Sign in button and the
    /// button's box as the real widget draws it there.
    struct Drawn {
        shape: &'static str,
        height: f32,
        text: Vec<Rect>,
        cut_short: Vec<Rect>,
        reserved: Option<Rect>,
        button: Option<Rect>,
    }

    /// The boxes of all text in `shape`, and whether each was cut short with
    /// an ellipsis.
    fn text_boxes(shape: &egui::Shape, boxes: &mut Vec<(Rect, bool)>) {
        match shape {
            egui::Shape::Text(text) => {
                boxes.push((text.visual_bounding_rect(), text.galley.elided));
            }
            egui::Shape::Vec(shapes) => shapes.iter().for_each(|shape| text_boxes(shape, boxes)),
            _ => {}
        }
    }

    /// Draws each row of the list in a list `width` wide, at the top left.
    fn drawn(width: f32) -> Vec<Drawn> {
        let rows = rows();
        let ctx = egui::Context::default();
        crate::theme::install(&ctx);
        (0..rows.len())
            .map(|index| {
                let mut reserved = None;
                let mut shape = "";
                let mut height = 0.0;
                // The row's text and the button are drawn in separate frames,
                // so the button's label is not counted among the words.
                let output = ctx.run_ui(egui::RawInput::default(), |ui| {
                    let laid = lay_out(ui, &rows, width);
                    let row = &laid[index];
                    shape = match row.shape {
                        Shape::Line => "line",
                        Shape::Stack(_) => "stack",
                        Shape::Tall(_) => "tall",
                    };
                    let rect = Rect::from_min_size(pos2(0.0, 0.0), Vec2::new(width, row.height));
                    height = row.height;
                    reserved = paint_row(ui, rect, row);
                });
                let mut boxes = Vec::new();
                for clipped in &output.shapes {
                    text_boxes(&clipped.shape, &mut boxes);
                }
                let text = boxes.iter().map(|(rect, _)| *rect).collect();
                let cut_short = boxes
                    .iter()
                    .filter(|(_, elided)| *elided)
                    .map(|(rect, _)| *rect)
                    .collect();
                output.drop_without_applying_deltas();
                // Where the button's box is drawn, which is not always the
                // whole room it was given.
                let mut button = None;
                if let Some(reserved) = reserved {
                    let output = ctx.run_ui(egui::RawInput::default(), |ui| {
                        place(
                            ui,
                            reserved,
                            TextButton::new("Sign in").kind(ButtonKind::Secondary),
                        );
                    });
                    button = output
                        .shapes
                        .iter()
                        .find_map(|clipped| match &clipped.shape {
                            egui::Shape::Rect(rect) => Some(rect.rect),
                            _ => None,
                        });
                    output.drop_without_applying_deltas();
                }
                Drawn {
                    shape,
                    height,
                    text,
                    cut_short,
                    reserved,
                    button,
                }
            })
            .collect()
    }

    /// The widths of the list inside the panel at its narrowest, its default
    /// and a wide one: 200, 320 and 480 points less a gutter of 16 each side.
    const PANEL_LISTS: [f32; 3] = [168.0, 288.0, 448.0];

    /// The same in the headless test window, which keeps 8 points more at
    /// each side.
    const WINDOW_LISTS: [f32; 3] = [152.0, 272.0, 432.0];

    /// Every width above, in order from the narrowest.
    fn all_lists() -> Vec<f32> {
        let mut widths: Vec<f32> = PANEL_LISTS.into_iter().chain(WINDOW_LISTS).collect();
        widths.sort_by(f32::total_cmp);
        widths
    }

    #[test]
    fn the_sign_in_button_lines_up_with_the_words_and_the_hairlines_it_sits_by() {
        let mut checked = 0;
        for width in all_lists() {
            for row in drawn(width) {
                let Some(button) = row.button else { continue };
                checked += 1;
                let reserved = row.reserved.unwrap();
                // The button fills the room kept for it, so it is not a few
                // points inside it.
                assert!(
                    (button.width() - reserved.width()).abs() < 0.01,
                    "{width}: the button {button:?} is narrower than its room {reserved:?}"
                );
                if row.shape == "tall" {
                    // Under the words, from the left edge of the name.
                    let words_left = row
                        .text
                        .iter()
                        .map(|text| text.left())
                        .filter(|left| *left > TEXT_LEFT - 4.0)
                        .fold(f32::INFINITY, f32::min);
                    assert!(
                        (button.left() - words_left).abs() < 0.5,
                        "{width}: the button starts at {} and the words at {words_left}",
                        button.left()
                    );
                } else {
                    // At the right, where the row's hairlines end.
                    assert!(
                        (button.right() - (width - ROW_PAD)).abs() < 0.01,
                        "{width}: the button ends at {} and the hairlines at {}",
                        button.right(),
                        width - ROW_PAD
                    );
                }
            }
        }
        assert!(checked >= 12, "{checked} buttons checked");
    }

    #[test]
    fn the_words_of_a_row_stay_in_the_row_and_clear_of_its_button_at_every_width() {
        // From the narrowest list the panel gives to a wide one.
        let mut widths = all_lists();
        let mut sweep = 152.0;
        while sweep <= 500.0 {
            widths.push(sweep);
            sweep += 8.0;
        }
        for width in widths {
            for (index, row) in drawn(width).into_iter().enumerate() {
                let room = Rect::from_min_size(pos2(0.0, 0.0), Vec2::new(width, row.height));
                assert!(
                    row.cut_short.is_empty(),
                    "{width}, row {index} ({}): words are cut short: {:?}",
                    row.shape,
                    row.cut_short
                );
                for text in &row.text {
                    assert!(
                        room.expand(1.0).contains_rect(*text),
                        "{width}, row {index} ({}): the text {text:?} is not inside the row {room:?}",
                        row.shape
                    );
                    if let Some(button) = row.button {
                        assert!(
                            !text.intersects(button),
                            "{width}, row {index} ({}): the text {text:?} is under the button {button:?}",
                            row.shape
                        );
                    }
                }
                if let Some(button) = row.button {
                    assert!(
                        room.contains_rect(button),
                        "{width}, row {index} ({}): the button {button:?} is not inside the row {room:?}",
                        row.shape
                    );
                }
            }
        }
    }

    #[test]
    fn a_list_wide_enough_keeps_each_row_on_one_line() {
        // The list inside a panel 480 points wide.
        for width in [PANEL_LISTS[2], WINDOW_LISTS[2]] {
            let rows = laid_out(width);
            assert!(
                rows.iter().all(|row| *row == ("line", LINE_H)),
                "{width}: {rows:?}"
            );
        }
    }

    #[test]
    fn a_narrower_list_stacks_the_words_and_keeps_the_button_beside_them() {
        // The list inside the panel at its default width, 320 points.
        for width in [PANEL_LISTS[1], WINDOW_LISTS[1]] {
            let rows = laid_out(width);
            assert!(
                rows.iter().all(|(shape, _)| *shape == "stack"),
                "{width}: {rows:?}"
            );
            assert!(
                rows.iter().all(|(_, height)| *height > LINE_H),
                "{width}: {rows:?}"
            );
        }
    }

    #[test]
    fn at_the_narrowest_the_sign_in_button_goes_below_its_words() {
        // The list inside the panel at its narrowest, 200 points.
        for width in [PANEL_LISTS[0], WINDOW_LISTS[0]] {
            let rows = laid_out(width);
            let shapes: Vec<_> = rows.iter().map(|(shape, _)| *shape).collect();
            assert_eq!(
                shapes,
                ["tall", "tall", "stack", "stack", "stack", "stack"],
                "{width}"
            );
            // A row with the button below is taller by the button and its gap.
            assert!(
                rows[0].1 >= rows[2].1 + sign_in_size_for_test().y,
                "{width}: {rows:?}"
            );
        }
    }

    #[test]
    fn a_wider_list_never_needs_more_height() {
        let mut before = f32::INFINITY;
        let mut width = 120.0;
        while width <= 500.0 {
            let rows = laid_out(width);
            assert!(rows.iter().all(|(_, height)| *height >= LINE_H), "{width}");
            let total: f32 = rows.iter().map(|(_, height)| height).sum();
            assert!(total <= before + 0.01, "{width}: {total} after {before}");
            before = total;
            width += 4.0;
        }
    }
}
