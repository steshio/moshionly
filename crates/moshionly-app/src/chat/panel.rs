//! The panel's frame: the header with the AI picker, the conversation or
//! an empty state, and the composer.
//!
//! Drawing never changes the chat. Everything the person does comes back
//! as [`PanelAction`]s, which [`Chat`](super::Chat) carries out after the
//! frame is drawn.

use egui::{
    Align, Align2, Key, Layout, Modifiers, Rect, ScrollArea, Sense, Stroke, Ui, UiBuilder, Vec2,
    pos2,
};
use moshionly_ai::{Effort, ImageData, ToolTransport};

use super::composer::{self, ComposerLayout, ComposerReport, SelectionView};
use super::controller::Controller;
use super::empty::{self, EmptyView};
use super::header::{self, HeaderState};
use super::images::ImageCache;
use super::messages::{self, ListAction, ListView};
use super::picker::{self, Origin, PickerState, SheetView};
use super::{AgentStatus, Queued};
use crate::commands::pressed_with_shift_or_alt;
use crate::shell::AgentLight;
use crate::theme::{Theme, icons};
use crate::widgets::{ButtonKind, TextButton, divider, paint, tooltip};

/// Something the person did in the panel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PanelAction {
    /// Start a new conversation.
    NewChat,
    /// Open the "Connect an agent" window.
    ConnectAgent,
    /// Open the model picker.
    OpenPicker,
    /// Look for the AIs again.
    RecheckAis,
    /// Copy the whole chat as text.
    CopyChat,
    /// Leave the selection out of the next message, or put it back.
    ToggleSelection,
    /// Open the AI settings, at one AI's details when it is named.
    OpenSettings(Option<String>),
    /// Send this text with the attached pictures.
    Send(String),
    /// Stop the answer that is arriving.
    Stop,
    /// Send the last message again.
    TryAgain,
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
    /// Put this text in the box and give it the keyboard, without sending.
    Fill(String),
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
    /// The caret is to be put after the last word in the next frame.
    pub caret_to_end: bool,
    /// The model chip is to be given the keyboard in the next frame.
    pub focus_chip: bool,
    /// The model picker.
    pub picker: PickerState,
    /// The sheet may take its own keys this frame: the search field, or
    /// nothing, has the keyboard, and no window or Actions panel does.
    pub sheet_keys: bool,
    /// Another field had the keyboard at the end of the last frame, so an
    /// Escape now ended its typing and is not the chat's.
    pub field_elsewhere_last_frame: bool,
    /// The sheet was closed by a press outside it: the keyboard goes back to
    /// where it was once the press is over, unless that press put it
    /// somewhere else.
    pub give_back_next: Option<Origin>,
    /// The header and its menu.
    pub header: HeaderState,
    /// The conversation is scrolled up from its newest text.
    pub scrolled_up: bool,
    /// New text arrived while it was scrolled up.
    pub new_text: bool,
    /// The conversation's height at the last look.
    pub content_height: f32,
    /// The height the conversation area had in the last frame, between the
    /// header and what stands above the box.
    pub conversation_h: f32,
    /// The conversation is to be taken to its newest text.
    pub scroll_to_bottom: bool,
    /// When the look for AIs began, while it goes on.
    pub checking_since: Option<f64>,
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
    /// Whether agents can connect, and what to say about it. Without it
    /// the chat shows nothing about agents.
    pub agents: Option<&'a AgentStatus<'a>>,
    /// The selected layers, when there are some, as the chip shows them.
    pub selection: Option<&'a SelectionView>,
    /// The window's time in seconds, for things that last a moment.
    pub now: f64,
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
    /// Whether something else over the window has the keyboard: the Actions
    /// panel, a menu, a dialog or a path being drawn.
    pub keyboard_elsewhere: bool,
    /// The note above the box is only news, such as "One message is already
    /// waiting.", and goes away by itself; otherwise it says what went wrong.
    pub notice_is_news: bool,
    /// What screen readers say, politely, when an answer ends or fails.
    pub announcement: Option<&'a str>,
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
    // Escape is the chat's while any answer is arriving, also one that is
    // being stopped: a second press is spent here and asks for nothing more,
    // rather than falling through to the editor and clearing the selection.
    if keys(
        ui,
        view.state,
        view.dialog_open || view.keyboard_elsewhere,
        controller.is_busy(),
    ) && !controller.is_stopping()
    {
        actions.push(PanelAction::Stop);
    }
    header::header(
        ui,
        controller,
        view.agents,
        &mut view.state.header,
        view.now,
        &mut actions,
    );
    divider(ui);
    if let Some(text) = view.announcement {
        live_region(ui, text);
    }

    let rest = ui.available_rect_before_wrap();
    let box_w = (rest.width() - composer::MARGIN * 2.0).max(40.0);
    let context = composer::context_height(box_w, view.attachments.len(), view.selection.is_some());
    let layout = ComposerLayout::compute(ui, box_w, panel_height, view.draft, context);
    let (stack, layout) = Stack::new(
        ui,
        controller,
        &view,
        &layout,
        box_w,
        rest.height(),
        panel_height,
    );
    // The stack stands on the bottom edge: when it is too tall for the
    // panel it is the top of it that is cut off, never the row of buttons.
    let composer_top = rest.bottom() - stack.height();
    let body = Rect::from_min_max(rest.min, pos2(rest.right(), composer_top.max(rest.top())));
    view.state.conversation_h = body.height();
    let composer = Rect::from_min_max(pos2(rest.left(), composer_top), rest.max);

    ui.scope_builder(UiBuilder::new().max_rect(body).id_salt("chat-body"), |ui| {
        ui.set_clip_rect(body.intersect(ui.clip_rect()));
        body_contents(
            ui,
            controller,
            BodyView {
                has_selection: view.has_selection,
                needs_connection: banner_text(controller, &view).is_some(),
                agents: view.agents,
                now: view.now,
            },
            &mut *view.state,
            images,
            &mut actions,
        );
    });
    if view.state.scrolled_up && !view.state.picker.open && jump_pill(ui, body, view.state) {
        view.state.scroll_to_bottom = true;
        view.state.scrolled_up = false;
        view.state.new_text = false;
    }
    ui.scope_builder(
        UiBuilder::new()
            .max_rect(composer)
            .id_salt("chat-composer-area"),
        |ui| {
            ui.set_clip_rect(rest.intersect(ui.clip_rect()));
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

/// How near the bottom the conversation has to be to follow new text, in
/// points.
const FOLLOW_WITHIN: f32 = 60.0;

/// What the body needs besides the controller and the panel's state.
struct BodyView<'a> {
    has_selection: bool,
    needs_connection: bool,
    agents: Option<&'a AgentStatus<'a>>,
    now: f64,
}

/// The conversation, or what to show before there is one.
fn body_contents(
    ui: &mut Ui,
    controller: &Controller,
    view: BodyView<'_>,
    state: &mut PanelState,
    images: &mut ImageCache,
    actions: &mut Vec<PanelAction>,
) {
    let theme = Theme::of(ui);
    let conversation = controller.conversation();
    if conversation.is_empty() {
        state.scrolled_up = false;
        state.new_text = false;
        empty::body(
            ui,
            controller,
            EmptyView {
                has_selection: view.has_selection,
                agents: view.agents,
                now: view.now,
                checking_since: &mut state.checking_since,
            },
            actions,
        );
        return;
    }
    let needs_connection = view.needs_connection;
    let to_bottom = std::mem::take(&mut state.scroll_to_bottom);
    let list_view = ListView {
        idle: !controller.is_busy(),
        needs_connection,
    };
    // The list follows its newest text unless the person is scrolling or
    // has scrolled up from it.
    let scrolling = ui.input(|input| input.smooth_scroll_delta != Vec2::ZERO);
    let follow = (!state.scrolled_up && !scrolling) || to_bottom;
    let output = ScrollArea::vertical()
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
            let action =
                messages::message_list(&mut inner, conversation.messages(), images, list_view);
            let used = inner.min_rect();
            ui.allocate_rect(
                Rect::from_min_max(top.min, pos2(top.right(), used.bottom() + theme.space.lg)),
                Sense::hover(),
            );
            if follow {
                ui.scroll_to_cursor(Some(Align::BOTTOM));
            }
            match action {
                Some(ListAction::OpenSettings) => actions.push(PanelAction::OpenSettings(None)),
                Some(ListAction::Reconnect(provider)) => {
                    actions.push(PanelAction::OpenSettings(Some(provider)));
                }
                Some(ListAction::ChooseModel) => actions.push(PanelAction::OpenPicker),
                Some(ListAction::ConnectAgent) => actions.push(PanelAction::ConnectAgent),
                Some(ListAction::TryAgain) => actions.push(PanelAction::TryAgain),
                None => {}
            }
        });
    // The list follows new text only while it is near the bottom. Scrolled
    // up, it stays where it is and the pill offers the way back.
    let below =
        output.content_size.y - output.state.clamped_offset().y - output.inner_rect.height();
    let up = below > FOLLOW_WITHIN && !to_bottom;
    if up && state.scrolled_up && output.content_size.y > state.content_height + 0.5 {
        state.new_text = true;
    }
    if !up {
        state.new_text = false;
    }
    state.scrolled_up = up;
    state.content_height = output.content_size.y;
}

/// The pill that takes the conversation to its newest text, centred above
/// the box. True when it was pressed.
fn jump_pill(ui: &mut Ui, body: Rect, state: &PanelState) -> bool {
    let theme = Theme::of(ui);
    let c = &theme.color;
    let pill = Rect::from_center_size(
        pos2(body.center().x, body.bottom() - theme.space.md - 14.0),
        Vec2::new(132.0, 28.0),
    );
    let id = ui.make_persistent_id("chat-jump");
    let response = ui.interact(pill, id, Sense::click());
    let name = if state.new_text {
        "Jump to latest. New text arrived"
    } else {
        "Jump to latest"
    };
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
    paint::shadows(ui.painter(), pill, theme.radius.full, &[theme.shadow.popup]);
    let fill = if response.hovered() {
        c.well_hover
    } else {
        c.raised
    };
    paint::panel(
        ui.painter(),
        pill,
        theme.radius.full,
        fill,
        Stroke::new(1.0, c.border_strong),
    );
    if response.has_focus() {
        paint::focus_ring(ui.painter(), pill, 14.0, c.focus_ring);
    }
    icons::paint(
        ui.painter(),
        pos2(pill.left() + 16.0, pill.center().y),
        icons::ARROW_DOWN,
        14.0,
        c.text,
    );
    paint::text_in(
        ui,
        Rect::from_min_max(pos2(pill.left() + 28.0, pill.top()), pill.max),
        Align2::LEFT_CENTER,
        "Jump to latest",
        theme.small_medium(),
        c.text,
    );
    if state.new_text {
        ui.painter()
            .circle_filled(pos2(pill.right() - 10.0, pill.top() + 6.0), 3.0, c.text);
    }
    // End takes the pill's place while the keyboard is on it.
    let end = response.has_focus() && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::End));
    response.clicked() || end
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
            "Describe what is on this scene",
            "Make every layer fade in, one after another",
            "Suggest a smoother way to animate this scene",
        ]
    }
}

/// The heights of what is stacked under the conversation, from the top: a
/// note, the card of the waiting message, the box and the line under it.
struct Stack {
    notice: f32,
    banner: f32,
    queue: f32,
    below: f32,
    box_h: f32,
    /// The sheet is open and the box is as tall as it.
    open: bool,
    /// The height of the whole tab.
    tab_h: f32,
}

impl Stack {
    /// What stands under the conversation in a panel with `room` under its
    /// header, and the box's layout to go with it. The conversation keeps
    /// [`MIN_CONVERSATION`] points where that is possible: what hangs on the
    /// box gives way first, the least needed first: the line under the box,
    /// the banner, the note, then lines of the box's text (it scrolls
    /// instead), and last the waiting message's card.
    fn new(
        ui: &Ui,
        controller: &Controller,
        view: &PanelView<'_>,
        layout: &ComposerLayout,
        box_w: f32,
        room: f32,
        tab: f32,
    ) -> (Self, ComposerLayout) {
        let theme = Theme::of(ui);
        if view.state.picker.open {
            // The box grows upward into the sheet and takes all the room it
            // may, the conversation is covered.
            let box_h = (room - composer::MARGIN * 2.0)
                .clamp(composer::TOOLBAR_H + 80.0, picker::BOX_MAX_H);
            let stack = Self {
                notice: 0.0,
                banner: 0.0,
                queue: 0.0,
                below: 0.0,
                box_h,
                open: true,
                tab_h: tab,
            };
            return (stack, *layout);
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
        let banner = banner_text(controller, view).map_or(0.0, |text| {
            composer::banner_height(ui, box_w, &text) + theme.space.md
        });
        let mut layout = *layout;
        let mut stack = Self {
            notice,
            banner,
            queue,
            below: wanted,
            box_h: layout.total_h,
            open: false,
            tab_h: tab,
        };
        let squeezed = |stack: &Self| room - stack.height() < MIN_CONVERSATION;
        if squeezed(&stack) {
            stack.below = 0.0;
        }
        if squeezed(&stack) {
            stack.banner = 0.0;
        }
        if squeezed(&stack) {
            stack.notice = 0.0;
        }
        while squeezed(&stack) && layout.rows > composer::MIN_ROWS {
            layout = layout.with_at_most(layout.rows - 1);
            stack.box_h = layout.total_h;
        }
        if squeezed(&stack) {
            stack.queue = 0.0;
        }
        (stack, layout)
    }

    fn height(&self) -> f32 {
        composer::MARGIN * 2.0 + self.notice + self.banner + self.queue + self.box_h + self.below
    }
}

/// A line only a screen reader reads, politely: it speaks when its words
/// change, without taking the keyboard.
fn live_region(ui: &mut Ui, text: &str) {
    let rect = Rect::from_min_size(ui.cursor().min, Vec2::splat(1.0));
    let id = ui.make_persistent_id("chat-live-region");
    let response = ui.interact(rect, id, Sense::hover());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, text));
    ui.ctx().accesskit_node_builder(id, |node| {
        node.set_live(egui::accesskit::Live::Polite);
    });
}

/// What the banner above the box says, when it is needed: the AI in use
/// reaches the tools only through the agent connection, and that is off or
/// cannot start.
fn banner_text(controller: &Controller, view: &PanelView<'_>) -> Option<String> {
    let agents = view.agents?;
    if agents.light == AgentLight::Running {
        return None;
    }
    let status = controller.selected()?;
    (status.capabilities.tools == ToolTransport::Mcp).then(|| {
        format!(
            "{} can chat, but it cannot edit this file until the agent connection is on.",
            status.info.name
        )
    })
}

/// The keys that belong to the whole panel, Escape for the sheet, and
/// Escape for the answer that is arriving. They are taken before anything is
/// drawn, so that a key is spent once. True when Escape stops the answer.
///
/// `window_open` is true while a dialog, a menu or the Actions panel is
/// open over the window: they have the keyboard, and none of these keys is
/// the chat's. `answering` is true while an answer arrives, also one that
/// is being stopped already.
fn keys(ui: &mut Ui, state: &mut PanelState, window_open: bool, answering: bool) -> bool {
    let box_id = composer::text_id(ui);
    let search_id = picker::search_id(ui);
    let chip_id = picker::chip_id(ui);
    let ctx = ui.ctx().clone();
    let focused = ctx.memory(|m| m.focused());
    // The sheet was closed by a press outside it. Where the keyboard was
    // comes back once the press is over (a click elsewhere takes the keyboard
    // away from a field), unless that press put it in some other field.
    if let Some(origin) = state.give_back_next
        && !ui.input(|i| i.pointer.any_down() || i.pointer.any_released())
    {
        state.give_back_next = None;
        if focused.is_none_or(|id| id == search_id) {
            give_back(state, origin);
        }
    }
    // The keys wait while another field, a dialog or the Actions panel is being
    // typed into.
    let in_other_field =
        ctx.text_edit_focused() && focused != Some(box_id) && focused != Some(search_id);
    // An Escape that ended typing in another field is spent on the field:
    // it has already lost the keyboard when this frame begins.
    let escape_spent = std::mem::replace(&mut state.field_elsewhere_last_frame, in_other_field);
    let elsewhere = window_open || in_other_field;
    // The sheet's own keys (the arrows, Enter, the numbers) are for the
    // search field, or for nothing in particular. A button in the sheet that
    // has the keyboard takes Enter itself.
    state.sheet_keys = !elsewhere && focused.is_none_or(|id| id == search_id);
    if elsewhere {
        return false;
    }
    // Escape closes the sheet, or clears its search. It is spent there.
    if state.picker.open && picker::escape(ui, &mut state.picker) {
        let origin = state.picker.close();
        give_back(state, origin);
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
    // Only a bare ⌘L: ⇧⌘L is Lock layer, which is the editor's.
    if ui.input_mut(|i| {
        !pressed_with_shift_or_alt(i, Key::L) && i.consume_key(Modifiers::COMMAND, Key::L)
    }) {
        if state.picker.open {
            state.picker.close();
        }
        state.focus_box = true;
    }
    // While an answer arrives, Escape stops it whenever no other field,
    // menu or dialog has the keyboard, and the sheet did not take it. It is
    // spent here: the editor's own Escape (clearing the selection) waits.
    answering && !escape_spent && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape))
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
    // The status line says "Editing" only once the AI began to change the
    // file; before that it is only working.
    let editing = controller
        .conversation()
        .messages()
        .last()
        .is_some_and(messages::started_editing);
    let selected = controller.selected();
    let open = stack.open;
    let mut top = area.top() + composer::MARGIN;
    let left = area.left() + composer::MARGIN;
    let box_w = area.width() - composer::MARGIN * 2.0;

    // A note above the box, such as a picture that could not be attached.
    if let Some(note) = view.notice.filter(|_| !open && stack.notice > 0.0) {
        let line = Rect::from_min_size(pos2(left, top), Vec2::new(box_w, theme.size.control));
        notice(ui, line, note, view.notice_is_news);
        top += stack.notice;
    }
    // An AI that cannot edit the file yet says so, with a way to fix it.
    if !open
        && stack.banner > 0.0
        && let Some(text) = banner_text(controller, &view)
    {
        let banner_h = stack.banner - theme.space.md;
        let rect = Rect::from_min_size(pos2(left, top), Vec2::new(box_w, banner_h));
        if composer::banner(ui, rect, &text) {
            actions.push(PanelAction::ConnectAgent);
        }
        top += stack.banner;
    }
    // The message waiting for its turn.
    if let Some(queued) = view.queued.filter(|_| !open && stack.queue > 0.0) {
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
            keys: view.state.sheet_keys,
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
                caret_to_end: std::mem::take(&mut view.state.caret_to_end),
                selection: view.selection,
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
    // With no AI ready the box still takes text and keeps it: the picture
    // button waits, and Send is the way to set one up.
    let no_ai = selected.is_none() && controller.statuses().is_some();
    let mut chip_left = rect.left() + 8.0;
    if view.can_attach {
        let images_ok = selected.map_or(!no_ai, |status| status.capabilities.images);
        let tip = match selected {
            Some(status) if !images_ok => {
                format!("{} cannot be sent pictures", status.info.name)
            }
            None if no_ai => "Set up an AI first".to_owned(),
            _ => "Attach a picture".to_owned(),
        };
        if composer::attach_button(ui, button_rect(rect.left() + 4.0), images_ok && !open, &tip) {
            actions.push(PanelAction::Attach);
        }
        chip_left = rect.left() + 4.0 + composer::BUTTON + 4.0;
    }
    let send_rect = button_rect(rect.right() - 6.0 - composer::BUTTON);
    let set_up_w = 78.0;
    let right_edge = if no_ai && !busy {
        rect.right() - 6.0 - set_up_w - 4.0
    } else {
        send_rect.left() - 4.0
    };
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
    } else if no_ai {
        let button = Rect::from_min_size(
            pos2(rect.right() - 6.0 - set_up_w, toolbar.center().y - 12.0),
            Vec2::new(set_up_w, 24.0),
        );
        let set_up = ui.add_enabled_ui(!open, |ui| {
            ui.put(
                button,
                TextButton::new("Set up AI").kind(ButtonKind::Primary),
            )
        });
        if set_up.inner.clicked() {
            actions.push(PanelAction::OpenSettings(None));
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
        // The keyboard goes back to where it was once the press is over,
        // unless the press put it in another field.
        view.state.give_back_next = Some(view.state.picker.close());
    }

    // The line under the box.
    if stack.below > 0.0 {
        let line = Rect::from_min_size(
            pos2(left, rect.bottom() + 2.0),
            Vec2::new(box_w, stack.below - 2.0),
        );
        if busy {
            composer::status_line(ui, line, view.artboard.filter(|_| editing));
        } else {
            composer::hint_line(ui, line);
        }
    }

    if events.toggle_selection {
        actions.push(PanelAction::ToggleSelection);
    }

    // What the keys and buttons did. Enter sends, or while an answer
    // arrives, holds one message back for its end.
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

/// A quiet line with an icon: a warning where something went wrong, a plain
/// "i" where it is only news.
fn notice(ui: &mut Ui, rect: Rect, text: &str, news: bool) {
    let theme = Theme::of(ui);
    let c = &theme.color;
    let (icon, ink) = if news {
        (icons::INFO, c.text_secondary)
    } else {
        (icons::WARNING, header::warning_ink(ui))
    };
    icons::paint(
        ui.painter(),
        pos2(rect.left() + 7.0, rect.center().y),
        icon,
        14.0,
        ink,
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
    use egui::{Color32, Shape};

    use super::*;
    use crate::theme::Tone;

    /// The glyph and colour of the icon the note is drawn with.
    fn notice_icon(news: bool, dark: bool) -> (String, Color32) {
        fn texts(shape: &Shape, found: &mut Vec<(String, Color32)>) {
            match shape {
                Shape::Text(text) => {
                    let color = text
                        .galley
                        .job
                        .sections
                        .first()
                        .map_or(text.fallback_color, |section| section.format.color);
                    found.push((text.galley.job.text.clone(), color));
                }
                Shape::Vec(shapes) => shapes.iter().for_each(|shape| texts(shape, found)),
                _ => {}
            }
        }
        let ctx = egui::Context::default();
        crate::theme::install(&ctx);
        ctx.set_theme(if dark {
            egui::Theme::Dark
        } else {
            egui::Theme::Light
        });
        let mut shapes = Vec::new();
        // The second frame is the one with the theme in effect.
        for _ in 0..2 {
            let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
                let rect = Rect::from_min_size(pos2(0.0, 0.0), Vec2::new(300.0, 28.0));
                notice(ui, rect, "Something to say", news);
            });
            shapes = std::mem::take(&mut output.shapes);
            output.drop_without_applying_deltas();
        }
        let mut found = Vec::new();
        for clipped in &shapes {
            texts(&clipped.shape, &mut found);
        }
        found
            .into_iter()
            .find(|(text, _)| text == icons::INFO || text == icons::WARNING)
            .expect("the note has an icon")
    }

    #[test]
    fn news_has_a_plain_icon_and_a_problem_a_warning_that_reads_on_both_themes() {
        for dark in [true, false] {
            let theme = Theme::for_dark_mode(dark);
            let (glyph, color) = notice_icon(true, dark);
            assert_eq!(glyph, icons::INFO, "news is not a warning");
            assert_eq!(color, theme.color.text_secondary);

            let (glyph, color) = notice_icon(false, dark);
            assert_eq!(glyph, icons::WARNING);
            if dark {
                assert_eq!(color, theme.color.warning);
            } else {
                // The warning colour is 2.5 to 1 on white: the amber text
                // colour is the one for icons on the light theme.
                assert_eq!(color, theme.color.tone(Tone::Amber).text);
                assert_ne!(color, theme.color.warning);
            }
        }
    }

    #[test]
    fn suggestions_follow_the_selection() {
        assert!(suggestions(true)[0].contains("selected"));
        assert!(!suggestions(false)[0].contains("selected"));
    }
}
