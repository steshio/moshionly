//! The panel's frame: the header with the AI picker, the conversation or
//! an empty state, and the composer.
//!
//! Drawing never changes the chat. Everything the person does comes back
//! as [`PanelAction`]s, which [`Chat`](super::Chat) carries out after the
//! frame is drawn.

use egui::{
    Align, Align2, Color32, Key, Layout, Modifiers, Popup, PopupCloseBehavior, Rect, ScrollArea,
    Sense, Stroke, Ui, UiBuilder, Vec2, pos2,
};
use moshionly_ai::{Effort, ImageData, ProviderStatus, ToolTransport};

use super::Queued;
use super::composer::{self, ComposerLayout, ComposerReport};
use super::controller::{Controller, ModelList};
use super::images::ImageCache;
use super::messages::{self, ListAction};
use super::picker::{self, Origin, PickerState, SheetView};
use crate::theme::{Theme, icons};
use crate::widgets::{
    IconButton, MenuItem, divider, empty_state, menu_heading, menu_separator, paint, popup_frame,
    tooltip,
};

/// Something the person did in the panel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PanelAction {
    /// Close the panel.
    Close,
    /// Start a new conversation.
    NewChat,
    /// Open the AI settings, at one AI's details when it is named.
    OpenSettings(Option<String>),
    /// Send this text with the attached pictures.
    Send(String),
    /// Stop the answer that is arriving.
    Stop,
    /// Send the last message again.
    TryAgain,
    /// Answer with this provider from now on.
    SelectProvider(String),
    /// Use this model of the selected provider (`None` for its default).
    SelectModel(Option<String>),
    /// Use this model of this AI (`None` for the AI's default) from the next
    /// message on, and close the sheet.
    Pick {
        /// The AI.
        provider: String,
        /// Its model.
        model: Option<String>,
    },
    /// Star the model, or take its star away.
    ToggleFavorite {
        /// The AI.
        provider: String,
        /// Its model.
        model: Option<String>,
        /// The name to show it under.
        name: String,
    },
    /// Think as much as this for the selected AI (`None` for its own
    /// default).
    SetEffort(Option<Effort>),
    /// Ask this AI for its models, unless that was done.
    LoadModels(String),
    /// Ask this AI for its models again after they could not be listed.
    RetryModels(String),
    /// Hold this message, with the pictures attached, until the answer that
    /// is arriving ends.
    Queue(String),
    /// Put the waiting message back in the box.
    EditQueued,
    /// Forget the waiting message.
    RemoveQueued,
    /// Send the waiting message now.
    SendQueued,
    /// Say something in the line above the box.
    Note(String),
    /// Pick pictures to attach.
    Attach,
    /// Remove the attached picture at this position.
    RemoveAttachment(usize),
}

/// What the panel remembers from frame to frame, apart from the text and
/// the conversation.
#[derive(Debug, Default)]
pub struct PanelState {
    /// What the message box did last frame.
    pub composer: ComposerReport,
    /// The box is to be given the keyboard in the next frame.
    pub focus_box: bool,
    /// The model chip is to be given the keyboard in the next frame.
    pub focus_chip: bool,
    /// The model picker.
    pub picker: PickerState,
}

/// The least height the conversation keeps, in points: the line under the
/// box is left out before the conversation gets smaller than this.
const MIN_CONVERSATION: f32 = 96.0;

/// What the panel needs to know beyond the controller.
pub struct PanelView<'a> {
    /// What the panel remembers between frames.
    pub state: &'a mut PanelState,
    /// The text being written.
    pub draft: &'a mut String,
    /// Pictures attached to the next message.
    pub attachments: &'a [ImageData],
    /// Whether pictures can be attached at all (a file dialog is there).
    pub can_attach: bool,
    /// Whether the app's MCP server is running, for agent CLIs.
    pub mcp_running: bool,
    /// Whether layers are selected, which changes the suggestions.
    pub has_selection: bool,
    /// A short note to show above the composer, such as a picture that
    /// could not be attached.
    pub notice: Option<&'a str>,
    /// The message waiting for the answer that is arriving to end.
    pub queued: Option<&'a Queued>,
    /// The name of the artboard the AI is working on, when it has one.
    pub artboard: Option<&'a str>,
    /// Whether a dialog, such as the AI settings, is open over the window.
    pub dialog_open: bool,
}

/// Draws the whole panel into `ui`'s available rectangle.
pub fn panel(
    ui: &mut Ui,
    controller: &Controller,
    view: PanelView<'_>,
    images: &mut ImageCache,
) -> Vec<PanelAction> {
    let mut actions = Vec::new();
    let panel_height = ui.available_height();
    keys(ui, view.state, view.dialog_open);
    header(ui, controller, &mut actions);
    divider(ui);

    let rest = ui.available_rect_before_wrap();
    let box_w = (rest.width() - composer::MARGIN * 2.0).max(40.0);
    let context = composer::context_height(box_w, view.attachments.len());
    let layout = ComposerLayout::compute(ui, box_w, panel_height, view.draft, context);
    let stack = Stack::new(ui, controller, &view, &layout, rest.height(), panel_height);
    let composer_top = (rest.bottom() - stack.height()).max(rest.top());
    let body = Rect::from_min_max(rest.min, pos2(rest.right(), composer_top));
    let composer = Rect::from_min_max(pos2(rest.left(), composer_top), rest.max);

    ui.scope_builder(UiBuilder::new().max_rect(body).id_salt("chat-body"), |ui| {
        ui.set_clip_rect(body.intersect(ui.clip_rect()));
        body_contents(ui, controller, &view, images, &mut actions);
    });
    ui.scope_builder(
        UiBuilder::new()
            .max_rect(composer)
            .id_salt("chat-composer-area"),
        |ui| {
            composer_area(
                ui,
                composer,
                &layout,
                &stack,
                controller,
                view,
                images,
                &mut actions,
            );
        },
    );
    ui.allocate_rect(rest, Sense::hover());
    actions
}

/// The header: the AI picker on the left, new chat, settings and close on
/// the right.
fn header(ui: &mut Ui, controller: &Controller, actions: &mut Vec<PanelAction>) {
    let theme = Theme::of(ui);
    let pad = theme.space.lg;
    let (rect, _) = ui.allocate_exact_size(
        Vec2::new(ui.available_width(), theme.size.section_header),
        Sense::hover(),
    );
    let buttons_rect = Rect::from_min_max(
        pos2(rect.left() + pad, rect.top()),
        pos2(rect.right() - pad + theme.space.xs, rect.bottom()),
    );
    let mut buttons = ui.new_child(
        UiBuilder::new()
            .max_rect(buttons_rect)
            .layout(Layout::right_to_left(Align::Center)),
    );
    buttons.spacing_mut().item_spacing.x = theme.space.xxs;
    if buttons
        .add(IconButton::new(icons::X).dimmed(true).tooltip("Close chat"))
        .clicked()
    {
        actions.push(PanelAction::Close);
    }
    if buttons
        .add(
            IconButton::new(icons::GEAR_SIX)
                .dimmed(true)
                .tooltip("AI settings"),
        )
        .clicked()
    {
        actions.push(PanelAction::OpenSettings(None));
    }
    let can_start_over = !controller.conversation().is_empty();
    let new_chat = buttons.add_enabled(
        can_start_over,
        IconButton::new(icons::PLUS)
            .dimmed(true)
            .tooltip("New chat"),
    );
    if new_chat.clicked() {
        actions.push(PanelAction::NewChat);
    }
    let picker_right = buttons.min_rect().left() - theme.space.sm;
    let picker_rect = Rect::from_min_max(
        pos2(
            rect.left() + pad - theme.space.sm,
            rect.center().y - theme.size.control / 2.0,
        ),
        pos2(picker_right, rect.center().y + theme.size.control / 2.0),
    );
    picker(ui, picker_rect, controller, actions);
}

/// The AI picker: the provider and model in use, opening a menu of the
/// providers that are ready, the provider's models and the settings.
fn picker(ui: &mut Ui, rect: Rect, controller: &Controller, actions: &mut Vec<PanelAction>) {
    let theme = Theme::of(ui);
    let c = &theme.color;
    let selected = controller.selected();
    let label = match selected {
        Some(status) => match model_label(controller, status) {
            Some(model) => format!("{} · {model}", status.info.name),
            None => status.info.name.clone(),
        },
        None if controller.statuses().is_none() => "Looking for your AI…".to_owned(),
        None => "Choose an AI".to_owned(),
    };
    let id = ui.make_persistent_id("chat-ai-picker");
    let response = ui.interact(rect, id, Sense::click());
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::Role::ComboBox, true, format!("AI: {label}"))
    });
    let open = Popup::is_id_open(ui.ctx(), Popup::default_response_id(&response));
    let fill = if open || response.is_pointer_button_down_on() {
        c.well_pressed
    } else if response.hovered() {
        c.well_hover
    } else {
        Color32::TRANSPARENT
    };
    ui.painter().rect_filled(rect, theme.radius.sm, fill);
    let caret_x = rect.left() + theme.space.sm;
    let text = paint::elided(
        ui,
        &label,
        theme.body_strong(),
        c.text,
        (rect.width() - theme.space.sm * 2.0 - 16.0).max(10.0),
    );
    let text_width = text.size().x;
    ui.painter().galley(
        paint::snap(pos2(caret_x, rect.center().y - text.size().y / 2.0)),
        text,
        c.text,
    );
    icons::paint(
        ui.painter(),
        pos2(caret_x + text_width + 10.0, rect.center().y),
        icons::CARET_DOWN,
        10.0,
        c.text_secondary,
    );

    Popup::menu(&response)
        .frame(popup_frame(ui))
        .gap(theme.space.xs)
        .width(theme.size.menu_width)
        .close_behavior(PopupCloseBehavior::CloseOnClick)
        .show(|ui| {
            ui.spacing_mut().item_spacing = Vec2::new(0.0, 1.0);
            ui.set_min_width(theme.size.menu_width - theme.space.xs * 2.0);
            picker_menu(ui, controller, actions);
        });
}

fn picker_menu(ui: &mut Ui, controller: &Controller, actions: &mut Vec<PanelAction>) {
    let selected_id = controller.selected().map(|status| status.info.id.clone());
    menu_heading(ui, "AI");
    let usable: Vec<&ProviderStatus> = controller
        .statuses()
        .unwrap_or_default()
        .iter()
        .filter(|status| status.is_usable())
        .collect();
    if usable.is_empty() {
        let note = if controller.statuses().is_none() {
            "Checking…"
        } else {
            "No AI is ready yet"
        };
        ui.add_enabled(false, MenuItem::new(note));
    }
    for status in usable {
        let checked = selected_id.as_deref() == Some(status.info.id.as_str());
        if ui
            .add(MenuItem::new(&status.info.name).checked(checked))
            .clicked()
            && !checked
        {
            actions.push(PanelAction::SelectProvider(status.info.id.clone()));
        }
    }

    if let Some(id) = &selected_id {
        menu_separator(ui);
        menu_heading(ui, "Model");
        let chosen = controller
            .settings()
            .provider(id)
            .model()
            .map(str::to_owned);
        if ui
            .add(MenuItem::new("Default").checked(chosen.is_none()))
            .clicked()
            && chosen.is_some()
        {
            actions.push(PanelAction::SelectModel(None));
        }
        match controller.models(id) {
            Some(ModelList::Loaded(models)) => {
                for model in models {
                    let checked = chosen.as_deref() == Some(model.id.as_str());
                    if ui
                        .add(MenuItem::new(&model.name).checked(checked))
                        .clicked()
                        && !checked
                    {
                        actions.push(PanelAction::SelectModel(Some(model.id.clone())));
                    }
                }
            }
            Some(ModelList::Failed(_)) => {
                ui.add_enabled(false, MenuItem::new("Models could not be listed"));
            }
            Some(ModelList::Loading) | None => {
                ui.add_enabled(false, MenuItem::new("Loading models…"));
            }
        }
    }

    menu_separator(ui);
    if ui
        .add(MenuItem::new("AI settings…").icon(icons::GEAR_SIX))
        .clicked()
    {
        actions.push(PanelAction::OpenSettings(None));
    }
}

/// The name of the model the selected provider will use, when one is
/// known: the one chosen in the settings, else the provider's first.
fn model_label(controller: &Controller, status: &ProviderStatus) -> Option<String> {
    let chosen = controller.settings().provider(&status.info.id).model();
    let models = match controller.models(&status.info.id) {
        Some(ModelList::Loaded(models)) => models.as_slice(),
        _ => &[],
    };
    match chosen {
        Some(chosen) => Some(
            models
                .iter()
                .find(|model| model.id == chosen)
                .map_or_else(|| chosen.to_owned(), |model| model.name.clone()),
        ),
        None => models.first().map(|model| model.name.clone()),
    }
}

/// The conversation, or what to show before there is one.
fn body_contents(
    ui: &mut Ui,
    controller: &Controller,
    view: &PanelView<'_>,
    images: &mut ImageCache,
    actions: &mut Vec<PanelAction>,
) {
    let theme = Theme::of(ui);
    let conversation = controller.conversation();
    if conversation.is_empty() {
        ui.add_space(theme.space.xl);
        empty_body(ui, controller, view, actions);
        return;
    }
    ScrollArea::vertical()
        .id_salt("chat-messages")
        .auto_shrink([false, false])
        .stick_to_bottom(true)
        .show(ui, |ui| {
            let pad = theme.space.lg;
            ui.add_space(theme.space.lg);
            let width = ui.available_width() - pad * 2.0;
            let (top, _) =
                ui.allocate_exact_size(Vec2::new(ui.available_width(), 0.0), Sense::hover());
            let mut inner = ui.new_child(
                UiBuilder::new()
                    .max_rect(Rect::from_min_size(
                        top.min + Vec2::new(pad, 0.0),
                        Vec2::new(width, f32::INFINITY),
                    ))
                    .layout(Layout::top_down(Align::Min)),
            );
            inner.spacing_mut().item_spacing.y = 0.0;
            let action = messages::message_list(&mut inner, conversation.messages(), images);
            let used = inner.min_rect();
            ui.allocate_rect(
                Rect::from_min_max(top.min, pos2(top.right(), used.bottom() + theme.space.lg)),
                Sense::hover(),
            );
            match action {
                Some(ListAction::OpenSettings) => actions.push(PanelAction::OpenSettings(None)),
                Some(ListAction::TryAgain) => actions.push(PanelAction::TryAgain),
                None => {}
            }
        });
}

/// Before the first message: a welcome with suggestions, a note that the
/// providers are being checked, or a way to set one up.
fn empty_body(
    ui: &mut Ui,
    controller: &Controller,
    view: &PanelView<'_>,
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
    let Some(status) = controller.selected() else {
        if controller.statuses().is_none() {
            empty_state(
                ui,
                icons::SPARKLE,
                "Looking for your AI",
                "Checking which assistants are installed on this computer and which keys are set.",
                None,
            );
        } else {
            let set_up = empty_state(
                ui,
                icons::ROBOT,
                "Choose your AI",
                "Moshionly works with an AI you already use: an assistant installed on this \
                 computer, such as Claude Code, or an API key.",
                Some("Set up AI"),
            );
            if set_up.is_some_and(|response| response.clicked()) {
                actions.push(PanelAction::OpenSettings(None));
            }
        }
        return;
    };

    empty_state(
        ui,
        icons::SPARKLE,
        "Design with AI",
        &format!(
            "Describe a change and {} makes it in this file. You can undo anything it does.",
            status.info.name
        ),
        None,
    );
    ui.add_space(theme.space.md);
    let pad = theme.space.xl;
    let area = ui.available_rect_before_wrap();
    let mut list = ui.new_child(
        UiBuilder::new()
            .max_rect(Rect::from_min_max(
                pos2(area.left() + pad, area.top()),
                pos2(area.right() - pad, area.bottom()),
            ))
            .layout(Layout::top_down(Align::Min)),
    );
    list.spacing_mut().item_spacing.y = theme.space.sm;
    for prompt in suggestions(view.has_selection) {
        if messages::suggestion(&mut list, prompt).clicked() {
            actions.push(PanelAction::Send(prompt.to_owned()));
        }
    }
}

/// Prompts that show what the chat can do.
pub fn suggestions(has_selection: bool) -> [&'static str; 3] {
    if has_selection {
        [
            "Make the selected layers fade and slide in, one after another",
            "Give the selection a gentle bounce when it appears",
            "Describe the selected layers and their animations",
        ]
    } else {
        [
            "Describe what is on this artboard",
            "Make every layer fade in, one after another",
            "Suggest a smoother way to animate this scene",
        ]
    }
}

/// The heights of what is stacked under the conversation, from the top: a
/// note, the card of the waiting message, the box and the line under it.
struct Stack {
    notice: f32,
    queue: f32,
    below: f32,
    box_h: f32,
    /// The sheet is open and the box is as tall as it.
    open: bool,
    /// The height of the whole tab.
    tab_h: f32,
}

impl Stack {
    fn new(
        ui: &Ui,
        controller: &Controller,
        view: &PanelView<'_>,
        layout: &ComposerLayout,
        room: f32,
        tab: f32,
    ) -> Self {
        let theme = Theme::of(ui);
        if view.state.picker.open {
            // The box grows upward into the sheet and takes all the room it
            // may, the conversation is covered.
            let box_h = (room - composer::MARGIN * 2.0)
                .clamp(composer::TOOLBAR_H + 80.0, picker::BOX_MAX_H);
            return Self {
                notice: 0.0,
                queue: 0.0,
                below: 0.0,
                box_h,
                open: true,
                tab_h: tab,
            };
        }
        let busy = controller.is_busy();
        let notice = if view.notice.is_some() {
            theme.size.control
        } else {
            0.0
        };
        let queue = if view.queued.is_some() {
            composer::QUEUE_CARD_H + theme.space.md
        } else {
            0.0
        };
        let wanted = if busy {
            composer::STATUS_H
        } else if controller.conversation().is_empty() && controller.selected().is_some() {
            composer::HINT_H
        } else {
            0.0
        };
        let stack = Self {
            notice,
            queue,
            below: 0.0,
            box_h: layout.total_h,
            open: false,
            tab_h: tab,
        };
        // The line under the box goes first when the conversation would
        // be squeezed under 96 points.
        let below = if room - stack.height() - wanted >= MIN_CONVERSATION {
            wanted
        } else {
            0.0
        };
        Self { below, ..stack }
    }

    fn height(&self) -> f32 {
        composer::MARGIN * 2.0 + self.notice + self.queue + self.box_h + self.below
    }
}

/// The keys that belong to the whole panel, and Escape for the sheet.
/// They are taken before anything is drawn, so that a key is spent once.
fn keys(ui: &mut Ui, state: &mut PanelState, dialog_open: bool) {
    let box_id = composer::text_id(ui);
    let search_id = picker::search_id(ui);
    let chip_id = picker::chip_id(ui);
    // Escape closes the sheet, or clears its search. It is spent there.
    if state.picker.open && picker::escape(ui, &mut state.picker) {
        let origin = state.picker.close();
        give_back(state, origin);
    }
    if dialog_open {
        return;
    }
    // The other keys wait while another field is being typed into.
    let ctx = ui.ctx().clone();
    let focused = ctx.memory(|m| m.focused());
    let elsewhere =
        ctx.text_edit_focused() && focused != Some(box_id) && focused != Some(search_id);
    if elsewhere {
        return;
    }
    if ui.input_mut(|i| i.consume_key(Modifiers::COMMAND | Modifiers::SHIFT, Key::M)) {
        if state.picker.open {
            let origin = state.picker.close();
            give_back(state, origin);
        } else {
            let origin = if focused == Some(box_id) {
                Origin::Box
            } else if focused == Some(chip_id) {
                Origin::Chip
            } else {
                Origin::Nowhere
            };
            state.picker.open(origin);
        }
    }
    if ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::L)) {
        if state.picker.open {
            state.picker.close();
        }
        state.focus_box = true;
    }
}

/// Gives the keyboard back to where it was when the sheet opened.
fn give_back(state: &mut PanelState, origin: Origin) {
    match origin {
        Origin::Box => state.focus_box = true,
        Origin::Chip => state.focus_chip = true,
        Origin::Nowhere => {}
    }
}

/// The part of the panel under the conversation: the box and what hangs
/// on it, or the open sheet and the box's row of buttons.
#[allow(clippy::too_many_arguments)]
fn composer_area(
    ui: &mut Ui,
    area: Rect,
    layout: &ComposerLayout,
    stack: &Stack,
    controller: &Controller,
    view: PanelView<'_>,
    images: &mut ImageCache,
    actions: &mut Vec<PanelAction>,
) {
    let theme = Theme::of(ui);
    let c = &theme.color;
    let busy = controller.is_busy();
    let selected = controller.selected();
    let open = stack.open;
    let mut top = area.top() + composer::MARGIN;
    let left = area.left() + composer::MARGIN;
    let box_w = area.width() - composer::MARGIN * 2.0;

    // An agent CLI reaches the tools only through the app's MCP server.
    let mcp_note = selected.and_then(|status| {
        (status.capabilities.tools == ToolTransport::Mcp && !view.mcp_running).then(|| {
            format!(
                "{} can talk but cannot edit this file until Moshionly's agent server is running.",
                status.info.name
            )
        })
    });
    // A note above the box, such as a picture that could not be attached.
    if let Some(note) = view.notice.filter(|_| !open) {
        let line = Rect::from_min_size(pos2(left, top), Vec2::new(box_w, theme.size.control));
        notice(ui, line, note);
        top += stack.notice;
    }
    // The message waiting for its turn.
    if let Some(queued) = view.queued.filter(|_| !open) {
        let card = Rect::from_min_size(pos2(left, top), Vec2::new(box_w, composer::QUEUE_CARD_H));
        match composer::queue_card(ui, card, queued, !busy) {
            Some(composer::QueueChoice::Edit) => actions.push(PanelAction::EditQueued),
            Some(composer::QueueChoice::Remove) => actions.push(PanelAction::RemoveQueued),
            Some(composer::QueueChoice::Send) => actions.push(PanelAction::SendQueued),
            None => {}
        }
        top += stack.queue;
    }

    let height = if open { stack.box_h } else { layout.total_h };
    let rect = Rect::from_min_size(pos2(left, top), Vec2::new(box_w, height));
    let toolbar = Rect::from_min_max(
        pos2(rect.left(), rect.bottom() - composer::TOOLBAR_H),
        rect.max,
    );
    let mut events = composer::BoxEvents::default();
    if open {
        // The sheet is the box grown upward.
        paint::shadows(ui.painter(), rect, theme.radius.md, &[theme.shadow.popup]);
        paint::panel(
            ui.painter(),
            rect,
            theme.radius.md,
            c.raised,
            Stroke::new(1.0, c.border_strong),
        );
        let sheet = Rect::from_min_max(rect.min, pos2(rect.right(), toolbar.top()));
        let sheet_view = SheetView {
            tab_h: stack.tab_h,
            busy,
        };
        picker::sheet(
            ui,
            sheet,
            &mut view.state.picker,
            controller,
            &sheet_view,
            actions,
        );
        ui.painter()
            .hline(rect.x_range().shrink(1.0), toolbar.top(), theme.hairline());
    } else {
        let hint = match (selected, busy) {
            (_, true) => "Type your next message. It sends when this answer ends.".to_owned(),
            (Some(_), false) => "Describe a change, e.g. make the title fade in".to_owned(),
            (None, false) => "Type your idea. It waits here.".to_owned(),
        };
        events = composer::draw_box(
            ui,
            rect,
            layout,
            composer::BoxInputs {
                draft: view.draft,
                hint: &hint,
                attachments: view.attachments,
                busy,
                focus: std::mem::take(&mut view.state.focus_box),
            },
            images,
            actions,
            &mut view.state.composer,
        );
    }

    // The row of buttons under the text: the paperclip, the model, and send.
    let button_rect = |x: f32| {
        Rect::from_min_size(
            pos2(x, toolbar.center().y - composer::BUTTON / 2.0),
            Vec2::splat(composer::BUTTON),
        )
    };
    let mut chip_left = rect.left() + 8.0;
    if view.can_attach {
        let images_ok = selected.is_none_or(|status| status.capabilities.images);
        let tip = match selected {
            Some(status) if !images_ok => {
                format!("{} cannot be sent pictures", status.info.name)
            }
            _ => "Attach a picture".to_owned(),
        };
        if composer::attach_button(ui, button_rect(rect.left() + 4.0), images_ok && !open, &tip) {
            actions.push(PanelAction::Attach);
        }
        chip_left = rect.left() + 4.0 + composer::BUTTON + 4.0;
    }
    let send_rect = button_rect(rect.right() - 6.0 - composer::BUTTON);
    let mut right_edge = send_rect.left() - 4.0;
    if let Some(note) = &mcp_note {
        let warning = Rect::from_center_size(
            pos2(right_edge - theme.size.control / 2.0, toolbar.center().y),
            Vec2::splat(theme.size.control),
        );
        right_edge = warning.left() - 2.0;
        let response = ui.interact(
            warning,
            ui.make_persistent_id("chat-mcp-note"),
            Sense::hover(),
        );
        icons::paint(
            ui.painter(),
            warning.center(),
            icons::WARNING,
            14.0,
            c.warning,
        );
        tooltip(response, note, None);
    }
    let label = picker::chip_label(controller);
    let chip_id = picker::chip_id(ui);
    if std::mem::take(&mut view.state.focus_chip) {
        ui.memory_mut(|m| m.request_focus(chip_id));
    }
    let chip = picker::chip(ui, toolbar, chip_left, right_edge - chip_left, &label, open);
    if chip.clicked() {
        if open {
            let origin = view.state.picker.close();
            give_back(view.state, origin);
        } else {
            view.state.picker.open(Origin::Chip);
        }
    }

    let has_content = !view.draft.trim().is_empty() || !view.attachments.is_empty();
    let mut send_clicked = false;
    if busy {
        if composer::stop_button(ui, send_rect, controller.is_stopping()) {
            actions.push(PanelAction::Stop);
        }
    } else {
        let ready = selected.is_some() && has_content && !open;
        send_clicked = composer::send_button(ui, send_rect, ready);
    }

    // A press anywhere outside the box closes the sheet, and goes on to
    // whatever it pressed.
    if open
        && let Some(position) = ui.input(|i| {
            i.pointer
                .any_pressed()
                .then(|| i.pointer.interact_pos())
                .flatten()
        })
        && !rect.contains(position)
    {
        view.state.picker.close();
    }

    // The line under the box.
    if stack.below > 0.0 {
        let line = Rect::from_min_size(
            pos2(left, rect.bottom() + 2.0),
            Vec2::new(box_w, stack.below - 2.0),
        );
        if busy {
            composer::status_line(ui, line, view.artboard);
        } else {
            composer::hint_line(ui, line);
        }
    }

    // What the keys and buttons did. Escape stops the answer; Enter sends,
    // or while an answer arrives, holds one message back for its end.
    if events.stop && busy {
        actions.push(PanelAction::Stop);
    }
    if events.enter && has_content {
        if busy {
            if view.queued.is_some() {
                actions.push(PanelAction::Note(
                    "One message is already waiting.".to_owned(),
                ));
            } else {
                actions.push(PanelAction::Queue(
                    std::mem::take(view.draft).trim().to_owned(),
                ));
            }
        } else if selected.is_some() {
            actions.push(PanelAction::Send(
                std::mem::take(view.draft).trim().to_owned(),
            ));
        }
    } else if send_clicked && has_content && !busy {
        view.state.focus_box = true;
        actions.push(PanelAction::Send(
            std::mem::take(view.draft).trim().to_owned(),
        ));
    }
}

/// A quiet line with a warning icon.
fn notice(ui: &mut Ui, rect: Rect, text: &str) {
    let theme = Theme::of(ui);
    let c = &theme.color;
    icons::paint(
        ui.painter(),
        pos2(rect.left() + 7.0, rect.center().y),
        icons::WARNING,
        14.0,
        c.warning,
    );
    let text_rect = Rect::from_min_max(pos2(rect.left() + 20.0, rect.top()), rect.max);
    let galley = paint::elided(ui, text, theme.small(), c.text_secondary, text_rect.width());
    let response = ui.interact(rect, ui.make_persistent_id("chat-notice"), Sense::hover());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, text));
    paint::galley_in(ui.painter(), text_rect, Align2::LEFT_CENTER, galley);
    tooltip(response, text, None);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn suggestions_follow_the_selection() {
        assert!(suggestions(true)[0].contains("selected"));
        assert!(!suggestions(false)[0].contains("selected"));
    }
}
