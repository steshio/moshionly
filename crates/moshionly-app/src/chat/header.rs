//! The line at the top of the chat: its title, the light that says whether
//! agents can connect, a new chat, and a menu with the rest.

use egui::{
    Align, Align2, Color32, Layout, Popup, PopupCloseBehavior, Rect, RectAlign, Sense, Stroke, Ui,
    UiBuilder, Vec2, pos2,
};

use super::AgentStatus;
use super::controller::Controller;
use super::panel::PanelAction;
use crate::shell::AgentLight;
use crate::theme::{Theme, Tone, icons};
use crate::widgets::{IconButton, MenuItem, menu_separator, paint, popup_frame, tooltip};

/// The height of the header.
pub const HEADER_H: f32 = 40.0;
/// The longest a title is, in characters, before it is cut short.
pub const TITLE_CHARS: usize = 40;
/// From this width the Agents button shows its word.
const WORD_FROM: f32 = 300.0;
/// Under this width the title goes before any button does.
const TITLE_FROM: f32 = 240.0;
/// How long "Copied" is shown in the menu, in seconds.
const COPIED_SECONDS: f64 = 1.5;
/// The width of the menu.
const MENU_W: f32 = 252.0;

/// What the header remembers between frames.
#[derive(Debug, Default)]
pub struct HeaderState {
    /// The chat was copied: "Copied" is shown until this time.
    pub copied_until: Option<f64>,
    /// The menu was open in the last frame.
    pub menu_was_open: bool,
}

/// The title of a chat: its first message, cut short, or "New chat".
pub fn title(controller: &Controller) -> Option<String> {
    let first = controller
        .conversation()
        .messages()
        .iter()
        .find(|message| message.author == super::Author::Person)?;
    let text = first.text();
    let line = text.lines().find(|line| !line.trim().is_empty())?.trim();
    Some(cut(line, TITLE_CHARS))
}

/// `text` cut to `limit` characters with an ellipsis.
fn cut(text: &str, limit: usize) -> String {
    if text.chars().count() <= limit {
        return text.to_owned();
    }
    let kept: String = text.chars().take(limit).collect();
    format!("{}…", kept.trim_end())
}

/// The colour for the Agents button's warning, which reads on both themes.
pub(super) fn warning_ink(ui: &Ui) -> Color32 {
    let theme = Theme::of(ui);
    if theme.dark {
        theme.color.warning
    } else {
        theme.color.tone(Tone::Amber).text
    }
}

/// Paints the light for `light` centred on `center`: a filled dot with a
/// halo when agents can connect, a hollow ring when it is off, a warning
/// triangle when it cannot start. The shape differs, so colour is never the
/// only thing that says it.
pub fn paint_light(ui: &Ui, center: egui::Pos2, light: AgentLight) {
    let theme = Theme::of(ui);
    let c = &theme.color;
    match light {
        AgentLight::Running => {
            ui.painter()
                .circle_filled(center, 6.0, c.success.gamma_multiply(0.25));
            ui.painter().circle_filled(center, 4.0, c.success);
        }
        AgentLight::Off => {
            ui.painter()
                .circle_stroke(center, 3.75, Stroke::new(1.5, c.text_secondary));
        }
        AgentLight::Unavailable => {
            icons::paint(ui.painter(), center, icons::WARNING, 12.0, warning_ink(ui));
        }
    }
}

/// Draws the header in the top of `ui`'s space and says what was pressed.
pub fn header(
    ui: &mut Ui,
    controller: &Controller,
    agents: Option<&AgentStatus<'_>>,
    state: &mut HeaderState,
    now: f64,
    actions: &mut Vec<PanelAction>,
) {
    let theme = Theme::of(ui);
    let c = &theme.color;
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, HEADER_H), Sense::hover());
    let has_messages = !controller.conversation().is_empty();

    // The buttons, from the right.
    let mut buttons = ui.new_child(
        UiBuilder::new()
            .max_rect(Rect::from_min_max(
                pos2(rect.left(), rect.top()),
                pos2(rect.right() - theme.space.md, rect.bottom()),
            ))
            .layout(Layout::right_to_left(Align::Center)),
    );
    buttons.spacing_mut().item_spacing.x = theme.space.xxs;
    let more = buttons.add(
        IconButton::new(icons::DOTS_THREE)
            .size(28.0)
            .dimmed(true)
            .tooltip("More"),
    );
    if buttons
        .add_enabled(
            has_messages,
            IconButton::new(icons::PLUS)
                .size(28.0)
                .dimmed(true)
                .tooltip("New chat"),
        )
        .clicked()
    {
        actions.push(PanelAction::NewChat);
    }
    buttons.spacing_mut().item_spacing.x = theme.space.sm;
    if let Some(agents) = agents {
        buttons.add_space(theme.space.xs);
        if agents_button(&mut buttons, agents, width >= WORD_FROM).clicked() {
            actions.push(PanelAction::ConnectAgent);
        }
    }
    let used_left = buttons.min_rect().left();

    // The title, in what is left.
    if width >= TITLE_FROM {
        let text_rect = Rect::from_min_max(
            pos2(rect.left() + theme.space.xl, rect.top()),
            pos2(
                (used_left - theme.space.md).max(rect.left() + theme.space.xl),
                rect.bottom(),
            ),
        );
        let (text, ink, font) = match title(controller) {
            Some(text) => (text, c.text, theme.title()),
            None => ("New chat".to_owned(), c.text_secondary, theme.body_medium()),
        };
        let response = ui.interact(
            text_rect,
            ui.make_persistent_id("chat-title"),
            Sense::hover(),
        );
        response
            .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Heading, true, text.as_str()));
        paint::text_in(ui, text_rect, Align2::LEFT_CENTER, &text, font, ink);
    }

    menu(ui, &more, controller, agents, state, now, actions);
}

/// The Agents button: the light, and from 300 points wide its word.
fn agents_button(ui: &mut Ui, agents: &AgentStatus<'_>, word: bool) -> egui::Response {
    let theme = Theme::of(ui);
    let c = &theme.color;
    let label_width = paint::line(ui, "Agents", theme.small_medium(), Color32::PLACEHOLDER)
        .size()
        .x;
    let width = if word {
        8.0 + 10.0 + 6.0 + label_width + 10.0
    } else {
        36.0
    };
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 24.0), Sense::click());
    let name = format!("Connect an agent. {}", agents.headline);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name.as_str()));
    let unavailable = agents.light == AgentLight::Unavailable;
    let outline = if unavailable {
        c.tone(Tone::Amber).outline
    } else {
        c.border
    };
    let fill = if response.is_pointer_button_down_on() {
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
        Stroke::new(1.0, outline),
    );
    if response.has_focus() {
        paint::focus_ring(ui.painter(), rect, 12.0, c.focus_ring);
    }
    let y = rect.center().y;
    if word {
        paint_light(ui, pos2(rect.left() + 13.0, y), agents.light);
        let ink = if unavailable {
            warning_ink(ui)
        } else {
            c.text_secondary
        };
        paint::text_in(
            ui,
            Rect::from_min_max(pos2(rect.left() + 24.0, rect.top()), rect.max),
            Align2::LEFT_CENTER,
            "Agents",
            theme.small_medium(),
            ink,
        );
    } else {
        icons::paint(
            ui.painter(),
            pos2(rect.left() + 11.0, y),
            icons::ROBOT,
            14.0,
            c.text_secondary,
        );
        paint_light(ui, pos2(rect.right() - 11.0, y), agents.light);
    }
    tooltip(response, agents.headline, None)
}

/// The menu under the More button.
fn menu(
    ui: &mut Ui,
    more: &egui::Response,
    controller: &Controller,
    agents: Option<&AgentStatus<'_>>,
    state: &mut HeaderState,
    now: f64,
    actions: &mut Vec<PanelAction>,
) {
    let theme = Theme::of(ui);
    let popup_id = Popup::default_response_id(more);
    let open = Popup::is_id_open(ui.ctx(), popup_id);
    // The keyboard goes back to the button when the menu closes, unless the
    // person pressed into a field to close it: that field keeps it.
    if state.menu_was_open && !open && !ui.ctx().text_edit_focused() {
        ui.memory_mut(|m| m.request_focus(more.id));
    }
    state.menu_was_open = open;
    if let Some(until) = state.copied_until {
        if now >= until || !open {
            state.copied_until = None;
            if open {
                Popup::close_id(ui.ctx(), popup_id);
            }
        } else {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_secs_f64(until - now));
        }
    }
    let copied = state.copied_until.is_some();
    let has_messages = !controller.conversation().is_empty();
    let mut copy = false;
    Popup::menu(more)
        .frame(popup_frame(ui))
        .align(RectAlign::BOTTOM_END)
        .gap(theme.space.xs)
        .width(MENU_W)
        .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| {
            ui.spacing_mut().item_spacing = Vec2::new(0.0, 1.0);
            ui.set_min_width(MENU_W - theme.space.xs * 2.0);
            if let Some(agents) = agents
                && agent_row(ui, agents)
            {
                actions.push(PanelAction::ConnectAgent);
                ui.close();
            }
            if ui
                .add(MenuItem::new("AI settings…").icon(icons::SLIDERS_HORIZONTAL))
                .clicked()
            {
                actions.push(PanelAction::OpenSettings(None));
                ui.close();
            }
            if has_messages {
                menu_separator(ui);
                let label = if copied { "Copied" } else { "Copy chat" };
                let icon = if copied { icons::CHECK } else { icons::COPY };
                if ui.add(MenuItem::new(label).icon(icon)).clicked() {
                    copy = true;
                }
            }
        });
    if copy {
        actions.push(PanelAction::CopyChat);
        state.copied_until = Some(now + COPIED_SECONDS);
        ui.ctx().request_repaint();
    }
}

/// The first row of the menu: "Connect an agent…", with the light and what
/// it says under it. True when it was pressed.
fn agent_row(ui: &mut Ui, agents: &AgentStatus<'_>) -> bool {
    let theme = Theme::of(ui);
    let c = &theme.color;
    let (rect, response) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), 36.0), Sense::click());
    response
        .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Connect an agent…"));
    if response.hovered() || response.has_focus() {
        ui.painter()
            .rect_filled(rect, theme.radius.sm, c.well_hover);
    }
    icons::paint(
        ui.painter(),
        pos2(rect.left() + theme.space.sm + 8.0, rect.top() + 18.0),
        icons::ROBOT,
        theme.size.icon,
        c.text_secondary,
    );
    let left = rect.left() + theme.space.sm + theme.size.icon + theme.space.md;
    paint::text_in(
        ui,
        Rect::from_min_max(
            pos2(left, rect.top() + 3.0),
            pos2(rect.right() - 6.0, rect.top() + 20.0),
        ),
        Align2::LEFT_CENTER,
        "Connect an agent…",
        theme.body(),
        c.text,
    );
    paint_light(ui, pos2(left + 5.0, rect.top() + 27.0), agents.light);
    paint::text_in(
        ui,
        Rect::from_min_max(
            pos2(left + 14.0, rect.top() + 19.0),
            pos2(rect.right() - 6.0, rect.bottom() - 2.0),
        ),
        Align2::LEFT_CENTER,
        agents.headline,
        theme.small(),
        c.text_secondary,
    );
    response.clicked()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_title_is_the_first_line_cut_at_forty_characters() {
        assert_eq!(cut("Fade the title in", 40), "Fade the title in");
        let long = "Design a focus timer app and animate it as a launch video";
        let cut = cut(long, 40);
        assert!(cut.chars().count() <= 41);
        assert!(cut.ends_with('…'));
        assert!(long.starts_with(cut.trim_end_matches('…')));
        assert!(cut.chars().count() >= 39, "{cut}");
        // Exactly the limit is not cut.
        let exact = "x".repeat(40);
        assert_eq!(super::cut(&exact, 40), exact);
    }
}
