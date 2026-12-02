//! What the panel shows before the first message: a welcome with ideas to
//! start from, a way to connect an AI when none is ready, or a note while
//! the AIs are being looked for.

use egui::{
    Align, Align2, Color32, Layout, Rect, ScrollArea, Sense, Stroke, Ui, UiBuilder, Vec2, pos2,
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
    let row_h = 36.0;
    let (card, _) = ui.allocate_exact_size(
        Vec2::new(ui.available_width(), rows.len() as f32 * row_h),
        Sense::hover(),
    );
    if !rows.is_empty() {
        paint::panel(
            ui.painter(),
            card,
            theme.radius.md,
            c.well,
            Stroke::new(1.0, c.border),
        );
    }
    for (index, row) in rows.iter().enumerate() {
        let rect = Rect::from_min_size(
            pos2(card.left(), card.top() + index as f32 * row_h),
            Vec2::new(card.width(), row_h),
        );
        if index > 0 {
            ui.painter()
                .hline(rect.x_range().shrink(10.0), rect.top(), theme.hairline());
        }
        let name = format!("{}, {}", row.name, row.reason);
        let response = ui.interact(
            rect,
            ui.make_persistent_id(("chat-ai-row", &row.provider)),
            Sense::hover(),
        );
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, name.as_str()));
        tile(
            ui,
            pos2(rect.left() + 18.0, rect.center().y),
            16.0,
            &row.provider,
            &row.name,
        );
        let signs_in = row.reason.starts_with("Installed");
        let right = rect.right() - 10.0;
        let button_w = if signs_in { 64.0 } else { 0.0 };
        let reason = paint::elided(
            ui,
            row.reason,
            theme.small(),
            c.text_secondary,
            (rect.width() * 0.5).max(60.0),
        );
        let reason_w = reason.size().x;
        let reason_right = right - button_w - if signs_in { 8.0 } else { 0.0 };
        paint::galley_in(
            ui.painter(),
            Rect::from_min_max(
                pos2(reason_right - reason_w, rect.top()),
                pos2(reason_right, rect.bottom()),
            ),
            Align2::LEFT_CENTER,
            reason,
        );
        paint::text_in(
            ui,
            Rect::from_min_max(
                pos2(rect.left() + 34.0, rect.top()),
                pos2(reason_right - reason_w - 8.0, rect.bottom()),
            ),
            Align2::LEFT_CENTER,
            &row.name,
            theme.body_medium(),
            c.text,
        );
        if signs_in {
            let button = Rect::from_min_size(
                pos2(right - button_w, rect.center().y - 11.0),
                Vec2::new(button_w, 22.0),
            );
            if ui
                .put(
                    button,
                    TextButton::new("Sign in").kind(ButtonKind::Secondary),
                )
                .clicked()
            {
                actions.push(PanelAction::OpenSettings(Some(row.provider.clone())));
            }
        }
    }
    ui.add_space(theme.space.md);
    if ui
        .put(
            Rect::from_min_size(ui.cursor().min, Vec2::new(ui.available_width(), 32.0)),
            TextButton::primary("Set up AI").fill_width(true),
        )
        .clicked()
    {
        actions.push(PanelAction::OpenSettings(None));
    }
    ui.allocate_space(Vec2::new(ui.available_width(), 32.0));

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
