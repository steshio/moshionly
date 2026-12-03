//! The AI chat: a panel where the person asks an AI to change the design,
//! and the settings where they choose which AI that is.
//!
//! The chat talks to the AI through `moshionly-ai` and lets it work in the
//! document through the tools of `moshionly-agent`. It is self-contained:
//! the shell owns one [`Chat`], hands it plain [`ChatInputs`] every frame
//! and reads back a [`ChatOutput`]. It knows nothing else about the editor.
//!
//! # How the shell uses it
//!
//! ```no_run
//! use moshionly_agent::{Host, SessionHandle, Tools};
//! use moshionly_app::chat::{Chat, ChatInputs, Focus};
//! use moshionly_app::dialogs::NativeDialogs;
//! use moshionly_core::{Document, NodeId};
//!
//! // Once, when the window opens: the chat loads the AI settings and keeps
//! // API keys in the system's keychain.
//! let mut chat = Chat::new();
//! let tools = Tools::new(SessionHandle::from_document(Document::new("Demo")), Host::new());
//!
//! // Every frame, inside the chat panel's rectangle:
//! # fn frame(ui: &mut egui::Ui, chat: &mut Chat, tools: &Tools, artboard: &NodeId, selection: &[NodeId]) {
//! let output = chat.show(
//!     ui,
//!     ChatInputs {
//!         tools,
//!         // The app's MCP server, while it runs, for agents such as Claude Code.
//!         mcp_url: Some("http://127.0.0.1:47821/mcp"),
//!         // What the person is looking at, for the AI's instructions.
//!         focus: Focus { artboard: Some(artboard), selection, time_ms: Some(500.0) },
//!         dialogs: Some(&NativeDialogs),
//!         // Whether agents can connect, for the light and the offer to
//!         // connect one. `None` leaves both out.
//!         agents: None,
//!         // Whether the palette, a menu or a dialog of the window is open
//!         // and has the keyboard.
//!         keyboard_elsewhere: false,
//!     },
//! );
//! if output.connect_agent {
//!     // the person asked to connect an agent: open that window
//! }
//! if output.document_changed {
//!     // the AI edited the document; the session has already told the editor
//! }
//! # }
//! ```
//!
//! While the panel is hidden, call [`Chat::poll_hidden`] once a frame
//! instead, with the same inputs, so a turn that is still running keeps
//! reporting and a message held back for its end still goes. When another
//! document is
//! opened, [`Chat::new_conversation`] starts the chat over, so the AI does
//! not carry on about a file that is gone.
//!
//! The colours and sizes come from [`crate::theme`] through the `ui`, like
//! every other widget of the app.
//!
//! # The parts
//!
//! - [`conversation`]: the messages, built up from a provider's events.
//! - [`tool_summary`]: a few readable words for each tool call.
//! - [`executor`]: the agent tools as API providers call them.
//! - [`source`]: where providers come from: the registry, or in tests
//!   [`testing`]'s scripted stand-ins.
//! - [`controller`]: runs turns and provider checks in the background.
//! - [`format`]: the bit of formatting answers may use.
//! - [`help`]: the way forward after each kind of failure.
//! - The panel itself: `panel` (its frame and keys), `header` (title, the
//!   agents light, new chat and a menu), `messages` (the conversation),
//!   `composer` (the message box), `picker` and `catalog` (the model button
//!   and its sheet, and the rows it lists), and `empty` (the welcome, the
//!   screen for connecting an AI, the wait).
//! - The AI settings dialog (`settings_view`) and the picture cache
//!   (`images`).

mod catalog;
mod composer;
pub mod controller;
pub mod conversation;
mod empty;
pub mod executor;
pub mod format;
mod header;
pub mod help;
mod images;
mod messages;
mod panel;
mod picker;
mod settings_view;
pub mod source;
pub mod testing;
pub mod tool_summary;

use std::path::PathBuf;
use std::sync::Arc;

use moshionly_agent::{ToolBridge, Tools};
use moshionly_ai::{AiSettings, ImageData, ProviderRegistry, StopReason};

pub use crate::shell::AgentLight;
pub use composer::{ComposerLayout, ComposerReport};
pub use controller::{Controller, KeyNote, MCP_SERVER_NAME, ModelList, Polled, SendError};
pub use conversation::{
    AnswerState, Author, ChatError, Conversation, Message, Part, ProviderSession, ToolCall,
    ToolState, Usage,
};
pub use executor::AgentTools;
pub use images::{AttachError, MAX_ATTACHMENT_BYTES, MAX_ATTACHMENTS};
pub use moshionly_agent::guide::Focus;
pub use source::{ProviderSource, RegistrySource};

use crate::dialogs::{DialogAnswer, Dialogs};
use composer::SelectionView;
use panel::{PanelAction, PanelState, PanelView};
use settings_view::SettingsView;

/// What the chat needs from the editor, every frame.
pub struct ChatInputs<'a> {
    /// The tools of the open document. Their session is the document the
    /// AI edits; the host behind them renders its screenshots.
    pub tools: &'a Tools,
    /// The address of the app's MCP server while it runs, such as
    /// `http://127.0.0.1:47821/mcp`. Agent CLIs reach the tools only
    /// through it; without it they can talk but not edit.
    pub mcp_url: Option<&'a str>,
    /// What the person is looking at: the artboard, the selection and the
    /// playhead. The AI is told about it with each message.
    pub focus: Focus<'a>,
    /// Asks which pictures to attach. Without it the attach button is
    /// hidden.
    pub dialogs: Option<&'a dyn Dialogs>,
    /// Whether agents can connect to the app. The chat shows the light in
    /// its header, offers to connect an agent, and warns when the AI in use
    /// needs the connection. `None` leaves all of that out.
    pub agents: Option<AgentStatus<'a>>,
    /// Whether something else over the window has the keyboard: the command
    /// palette, a menu, a dialog or a path being drawn. The chat leaves its
    /// keys alone, Escape included, while it is.
    pub keyboard_elsewhere: bool,
}

/// Whether agents can connect to the app, and what to say about it.
#[derive(Debug, Clone, Copy)]
pub struct AgentStatus<'a> {
    /// The light: off, on, or unable to start.
    pub light: AgentLight,
    /// A few words about it, such as "Agents can connect".
    pub headline: &'a str,
}

/// What happened in the chat this frame.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ChatOutput {
    /// The panel asks to be closed. It has no close button of its own now,
    /// the tab strip shows and hides it, so this stays false.
    pub close: bool,
    /// The person asked to connect an agent, from the header, its menu or
    /// the banner. True for the frame of the press; the editor opens its
    /// "Connect an agent" window.
    pub connect_agent: bool,
    /// The AI changed the document since the last frame. The session has
    /// already notified its subscribers; this is for anything else the
    /// shell wants to do, such as a note to the person.
    pub document_changed: bool,
    /// An answer is arriving or being stopped.
    pub busy: bool,
    /// The person asked to attach pictures but no file chooser could
    /// open: the editor should ask for the file's path instead and hand
    /// it to [`Chat::attach_files`].
    pub attach_by_path: bool,
}

/// A message held back while an answer arrives, to be sent when it ends.
#[derive(Debug, Clone, PartialEq)]
pub struct Queued {
    /// What the person wrote.
    pub text: String,
    /// The pictures that go with it.
    pub images: Vec<ImageData>,
}

/// How long a note above the box stays, in seconds, when it is only news.
const NOTICE_SECONDS: f64 = 6.0;

/// The chat panel and everything behind it. The shell owns one.
pub struct Chat {
    controller: Controller,
    draft: String,
    attachments: Vec<ImageData>,
    notice: Option<String>,
    /// When the note goes away by itself, in the window's time.
    notice_until: Option<f64>,
    /// The window's time at the start of the last frame, in seconds.
    now: f64,
    /// The one message waiting for the answer that is arriving.
    queued: Option<Queued>,
    /// An answer was arriving at the last look and is not now.
    was_busy: bool,
    /// An answer ended since the last frame was drawn.
    turn_ended: bool,
    images: images::ImageCache,
    settings: SettingsView,
    settings_open: bool,
    /// The settings were opened by themselves once, because no AI was
    /// ready. They are not opened by themselves again.
    offered_settings: bool,
    /// What the panel keeps between frames.
    panel: PanelState,
    /// The selection is left out of the next message.
    selection_off: bool,
    /// What a screen reader says about how the last answer ended.
    announcement: Option<String>,
}

impl Default for Chat {
    fn default() -> Self {
        Self::new()
    }
}

impl Chat {
    /// The chat as the app uses it: the person's AI settings from their
    /// usual file, keys in the system's keychain, and the real providers.
    ///
    /// Nothing is checked or started until the panel is first shown.
    pub fn new() -> Self {
        let (settings, file, problem) = match AiSettings::load() {
            Ok(settings) => (settings, AiSettings::default_path(), None),
            Err(error) => (
                AiSettings::default(),
                None,
                Some(format!(
                    "{} Changes made here are not saved until it is repaired or removed.",
                    controller::sentence(&error.to_string())
                )),
            ),
        };
        let registry = ProviderRegistry::with_keychain(settings);
        let mut chat = Self::with_source(registry, Arc::new(RegistrySource), file);
        chat.controller.set_settings_problem(problem);
        chat
    }

    /// A chat over `registry` (settings and key store) that checks and
    /// builds providers with `source`, saving settings changes to
    /// `settings_file` when given. Tests pass a
    /// [`ScriptedSource`](testing::ScriptedSource) and an in-memory key
    /// store.
    pub fn with_source(
        registry: ProviderRegistry,
        source: Arc<dyn ProviderSource>,
        settings_file: Option<PathBuf>,
    ) -> Self {
        Self {
            controller: Controller::new(registry, source, settings_file),
            draft: String::new(),
            attachments: Vec::new(),
            notice: None,
            notice_until: None,
            now: 0.0,
            queued: None,
            was_busy: false,
            turn_ended: false,
            images: images::ImageCache::default(),
            settings: SettingsView::default(),
            settings_open: false,
            offered_settings: false,
            panel: PanelState::default(),
            selection_off: false,
            announcement: None,
        }
    }

    /// The engine behind the panel: the conversation, the providers and
    /// the running turn.
    pub fn controller(&self) -> &Controller {
        &self.controller
    }

    /// The engine behind the panel, for changing it.
    pub fn controller_mut(&mut self) -> &mut Controller {
        &mut self.controller
    }

    /// The text in the composer.
    pub fn draft_mut(&mut self) -> &mut String {
        &mut self.draft
    }

    /// Holds `text` back as the message that goes when the answer arriving
    /// ends, as pressing Enter in the box does while the AI works. For
    /// pictures of the chat and for tests.
    pub fn hold_message(&mut self, text: impl Into<String>) {
        self.queued = Some(Queued {
            text: text.into(),
            images: Vec::new(),
        });
    }

    /// Opens the model picker, as pressing the model button does.
    pub fn open_model_picker(&mut self) {
        self.panel.picker.open(picker::Origin::Nowhere);
    }

    /// Whether the model picker is open.
    pub fn is_model_picker_open(&self) -> bool {
        self.panel.picker.open
    }

    /// The message waiting for the answer that is arriving to end, if any.
    pub fn queued(&self) -> Option<&Queued> {
        self.queued.as_ref()
    }

    /// What the message box did in the last frame drawn: how many lines it
    /// showed, how far its text was scrolled and whether the caret was in
    /// view. For tests and for finding out why the box looks as it does.
    pub fn composer_report(&self) -> ComposerReport {
        self.panel.composer
    }

    /// How tall the conversation area was in the last frame drawn, between
    /// the header and what stands above the box. For tests.
    pub fn conversation_height(&self) -> f32 {
        self.panel.conversation_h
    }

    /// Starts over with an empty conversation, stopping an answer that is
    /// still arriving.
    pub fn new_conversation(&mut self) {
        self.controller.new_conversation();
        self.images.clear();
        self.attachments.clear();
        self.queued = None;
        self.turn_ended = false;
        self.notice = None;
    }

    /// Attaches a picture to the next message. A message already holding
    /// [`MAX_ATTACHMENTS`] pictures takes no more; a note above the
    /// composer says so.
    pub fn attach(&mut self, image: ImageData) {
        if self.attachments.len() >= MAX_ATTACHMENTS {
            self.problem(too_many_pictures());
            return;
        }
        self.attachments.push(image);
    }

    /// Opens the AI settings dialog.
    pub fn open_settings(&mut self) {
        self.settings_open = true;
    }

    /// Closes the AI settings dialog.
    pub fn close_settings(&mut self) {
        self.settings_open = false;
        self.settings.reset();
    }

    /// Whether the AI settings dialog is open.
    pub fn is_settings_open(&self) -> bool {
        self.settings_open
    }

    /// Opens one provider's details in the AI settings, or closes them all.
    pub fn expand_in_settings(&mut self, provider: Option<&str>) {
        self.settings.expand(provider);
    }

    /// Takes in what the background produced, without drawing. Call it
    /// every frame while the panel is hidden; [`show`](Self::show) does it
    /// otherwise.
    pub fn poll(&mut self, ctx: &egui::Context) -> ChatOutput {
        self.controller.attach(ctx);
        let polled = self.controller.poll();
        let busy = self.controller.is_busy();
        self.turn_ended |= self.was_busy && !busy;
        self.was_busy = busy;
        ChatOutput {
            close: false,
            document_changed: polled.document_changed,
            busy: self.controller.is_busy(),
            attach_by_path: false,
            connect_agent: false,
        }
    }

    /// What to call every frame the panel is not drawn: [`poll`](Self::poll),
    /// and, when the answer that was arriving ends well, the sending of the
    /// message held back for it, as [`show`](Self::show) does. The message
    /// goes with what `inputs` say the person is looking at now.
    pub fn poll_hidden(&mut self, ctx: &egui::Context, inputs: &ChatInputs<'_>) -> ChatOutput {
        let mut output = self.poll(ctx);
        self.finish_the_turn(inputs);
        output.busy = self.controller.is_busy();
        output
    }

    /// Notes that an answer ended, and sends the message that waited for it
    /// when it ended well.
    fn finish_the_turn(&mut self, inputs: &ChatInputs<'_>) {
        if std::mem::take(&mut self.turn_ended) {
            self.announce_the_end();
            self.send_what_waited(inputs);
        }
    }

    /// Draws the panel into `ui`'s available rectangle, and the AI settings
    /// over the window when they are open.
    pub fn show(&mut self, ui: &mut egui::Ui, inputs: ChatInputs<'_>) -> ChatOutput {
        let mut output = self.poll(ui.ctx());
        self.controller.ensure_checked();
        if !self.offered_settings && self.controller.statuses().is_some() {
            self.offered_settings = true;
            if self.controller.selected().is_none() && self.controller.runtime_problem().is_none() {
                self.settings_open = true;
            }
        }

        self.expire_notice(ui.ctx());
        self.finish_the_turn(&inputs);
        let artboard = inputs.focus.artboard.and_then(|id| {
            let document = inputs.tools.session().document();
            let name = document.get(id)?.name().to_owned();
            Some(name).filter(|name| !name.is_empty())
        });
        let selection = selection_view(&inputs, self.selection_off);
        let agents = inputs.agents;
        let view = PanelView {
            state: &mut self.panel,
            draft: &mut self.draft,
            attachments: &self.attachments,
            can_attach: inputs.dialogs.is_some(),
            agents: agents.as_ref(),
            selection: selection.as_ref(),
            now: self.now,
            has_selection: !inputs.focus.selection.is_empty(),
            notice: self.notice.as_deref(),
            queued: self.queued.as_ref(),
            artboard: artboard.as_deref(),
            dialog_open: self.settings_open,
            keyboard_elsewhere: inputs.keyboard_elsewhere,
            notice_is_news: self.notice_until.is_some(),
            announcement: self.announcement.as_deref(),
        };
        let actions = panel::panel(ui, &self.controller, view, &mut self.images);
        for action in actions {
            self.perform(action, &inputs, &mut output, ui.ctx());
        }

        if self.settings_open && self.settings.show(ui.ctx(), &mut self.controller) {
            self.settings_open = false;
        }
        output.busy = self.controller.is_busy();
        output
    }

    /// Sends a message as if it was typed, with the pictures attached so
    /// far. When it cannot be sent, the reason is shown above the composer
    /// and the text stays there.
    pub fn send(&mut self, text: &str, inputs: &ChatInputs<'_>) -> Result<(), SendError> {
        let images = self.attachments.clone();
        let result = self.controller.send(
            text,
            images,
            system_prompt(inputs, self.selection_off),
            inputs.tools,
            inputs.mcp_url,
        );
        match &result {
            Ok(()) => {
                self.attachments.clear();
                self.notice = None;
                // Leaving the selection out lasts for one message.
                self.selection_off = false;
                // A message sent is always followed to its answer.
                self.panel.scroll_to_bottom = true;
                self.announcement = None;
                // An answer that is over before the next look still ended.
                self.was_busy = true;
            }
            Err(error) => {
                if self.draft.trim().is_empty() {
                    text.clone_into(&mut self.draft);
                }
                self.problem(controller::sentence(&error.to_string()));
            }
        }
        result
    }

    fn perform(
        &mut self,
        action: PanelAction,
        inputs: &ChatInputs<'_>,
        output: &mut ChatOutput,
        ctx: &egui::Context,
    ) {
        match action {
            PanelAction::ConnectAgent => output.connect_agent = true,
            PanelAction::OpenPicker => self.panel.picker.open(picker::Origin::Nowhere),
            PanelAction::RecheckAis => self.controller.refresh_statuses(),
            PanelAction::CopyChat => ctx.copy_text(copy_text(self.controller.conversation())),
            PanelAction::ToggleSelection => self.selection_off = !self.selection_off,
            PanelAction::NewChat => self.new_conversation(),
            PanelAction::OpenSettings(provider) => {
                self.panel.picker.close();
                self.open_settings();
                if let Some(provider) = provider {
                    self.expand_in_settings(Some(&provider));
                }
            }
            PanelAction::Send(text) => {
                // A refusal is shown as the notice; the text goes back in the box.
                let _ = self.send(&text, inputs);
            }
            PanelAction::Stop => self.controller.stop(),
            PanelAction::TryAgain => {
                let result = self.controller.retry(
                    system_prompt(inputs, self.selection_off),
                    inputs.tools,
                    inputs.mcp_url,
                );
                if result.is_ok() {
                    self.was_busy = true;
                    self.announcement = None;
                    self.panel.scroll_to_bottom = true;
                }
                match result.err() {
                    Some(error) => self.problem(controller::sentence(&error.to_string())),
                    None => self.notice = None,
                }
            }
            PanelAction::Fill(text) => {
                // A starter fills an empty box. Over words already there it
                // goes on a new line below them: what was typed is kept.
                if self.draft.trim().is_empty() {
                    self.draft = text;
                } else {
                    self.draft = format!("{}\n{text}", self.draft.trim_end());
                }
                self.panel.focus_box = true;
                self.panel.caret_to_end = true;
            }
            PanelAction::Queue(text) => {
                let images = std::mem::take(&mut self.attachments);
                self.queued = Some(Queued { text, images });
                self.notice = None;
            }
            PanelAction::EditQueued => {
                if let Some(queued) = self.queued.take() {
                    self.take_back(queued);
                }
            }
            PanelAction::RemoveQueued => self.queued = None,
            PanelAction::SendQueued => self.send_queued(inputs),
            PanelAction::Note(text) => self.say(text),
            PanelAction::Pick { provider, model } => {
                let before = self
                    .controller
                    .selected()
                    .map(|status| status.info.id.clone());
                self.controller.select(&provider, model);
                self.panel.picker.close();
                self.panel.focus_box = true;
                let after = self
                    .controller
                    .selected()
                    .map(|status| status.info.name.clone());
                if before.as_deref() != Some(provider.as_str())
                    && !self.controller.conversation().is_empty()
                    && let Some(name) = after
                {
                    self.say(format!(
                        "Switched to {name}. It reads this chat as plain text."
                    ));
                }
            }
            PanelAction::ToggleFavorite {
                provider,
                model,
                name,
            } => {
                self.controller
                    .toggle_favorite(&provider, model.as_deref(), &name);
            }
            PanelAction::SetEffort(effort) => {
                if let Some(id) = self
                    .controller
                    .selected()
                    .map(|status| status.info.id.clone())
                {
                    self.controller.set_effort(&id, effort);
                }
            }
            PanelAction::LoadModels(id) => self.controller.ensure_models(&id),
            PanelAction::RetryModels(id) => self.controller.retry_models(&id),
            PanelAction::Attach => self.pick_attachments(inputs, output),
            PanelAction::RemoveAttachment(index) => {
                if index < self.attachments.len() {
                    self.attachments.remove(index);
                }
            }
        }
    }

    /// Puts a message that was waiting back in the box, before whatever is
    /// there now, and gives the box the keyboard.
    fn take_back(&mut self, queued: Queued) {
        let rest = std::mem::take(&mut self.draft);
        self.draft = if rest.trim().is_empty() {
            queued.text
        } else {
            format!("{}\n\n{rest}", queued.text)
        };
        let mut pictures = queued.images;
        pictures.append(&mut self.attachments);
        pictures.truncate(MAX_ATTACHMENTS);
        self.attachments = pictures;
        self.panel.focus_box = true;
    }

    /// Sends the message that waited, now. When it cannot be sent it keeps
    /// waiting and the reason is shown above the box.
    fn send_queued(&mut self, inputs: &ChatInputs<'_>) {
        let Some(queued) = self.queued.take() else {
            return;
        };
        let result = self.controller.send(
            &queued.text,
            queued.images.clone(),
            system_prompt(inputs, self.selection_off),
            inputs.tools,
            inputs.mcp_url,
        );
        match result {
            Ok(()) => {
                self.notice = None;
                self.selection_off = false;
                self.announcement = None;
                self.was_busy = true;
            }
            Err(error) => {
                self.queued = Some(queued);
                self.problem(controller::sentence(&error.to_string()));
            }
        }
    }

    /// Sends the waiting message when the answer that just ended ended
    /// normally. After Stop or a failure it keeps waiting, for the person
    /// to send, change or remove it.
    fn send_what_waited(&mut self, inputs: &ChatInputs<'_>) {
        let ended_well = self
            .controller
            .conversation()
            .messages()
            .last()
            .is_some_and(|answer| answer.state == AnswerState::Finished(StopReason::EndTurn));
        if ended_well {
            self.send_queued(inputs);
        }
    }

    /// Notes how the answer that just ended ended, for screen readers.
    fn announce_the_end(&mut self) {
        let Some(answer) = self.controller.conversation().messages().last() else {
            return;
        };
        self.announcement = Some(match answer.state {
            AnswerState::Finished(StopReason::EndTurn) => "Answer finished".to_owned(),
            AnswerState::Finished(StopReason::Cancelled) => {
                "Stopped. Partial answer kept.".to_owned()
            }
            AnswerState::Finished(StopReason::Error) => answer.errors().next().map_or_else(
                || "The answer failed".to_owned(),
                |error| {
                    let name = answer.provider.as_deref().unwrap_or("The AI");
                    let id = answer.provider_id.as_deref().unwrap_or_default();
                    help::help(error.kind, id, name).title
                },
            ),
            AnswerState::Finished(_) | AnswerState::Running => "Answer ended".to_owned(),
        });
    }

    /// Says something in the line above the box. It goes away by itself.
    fn say(&mut self, text: String) {
        self.notice = Some(text);
        self.notice_until = Some(self.now + NOTICE_SECONDS);
    }

    /// Says what went wrong in the line above the box. It stays until
    /// something else is said or the next message is sent.
    fn problem(&mut self, text: String) {
        self.notice = Some(text);
        self.notice_until = None;
    }

    /// Takes down the note above the box once its time is up.
    fn expire_notice(&mut self, ctx: &egui::Context) {
        self.now = ctx.input(|input| input.time);
        match self.notice_until {
            Some(until) if self.now >= until => {
                self.notice = None;
                self.notice_until = None;
            }
            Some(until) => {
                ctx.request_repaint_after(std::time::Duration::from_secs_f64(until - self.now))
            }
            None => {}
        }
        if self.notice.is_none() {
            self.notice_until = None;
        }
    }

    /// Asks which pictures to attach, the way the editor asks for images.
    /// When no file chooser can open, `output` says so, and the editor asks
    /// for a path instead.
    fn pick_attachments(&mut self, inputs: &ChatInputs<'_>, output: &mut ChatOutput) {
        let Some(dialogs) = inputs.dialogs else {
            return;
        };
        match dialogs.import_images_answer() {
            DialogAnswer::Chosen(paths) => self.attach_files(&paths),
            DialogAnswer::Cancelled => {}
            DialogAnswer::Unavailable => output.attach_by_path = true,
        }
    }

    /// Attaches the pictures in `paths` to the next message. A note above
    /// the composer says which could not be read, or that there are too
    /// many.
    pub fn attach_files(&mut self, paths: &[PathBuf]) {
        self.notice = None;
        for path in paths {
            if self.attachments.len() >= MAX_ATTACHMENTS {
                self.problem(too_many_pictures());
                break;
            }
            match images::read_attachment(path) {
                Ok(image) => self.attachments.push(image),
                Err(error) => self.problem(controller::sentence(&error.to_string())),
            }
        }
    }
}

/// The note shown when a message cannot take more pictures.
fn too_many_pictures() -> String {
    format!("A message can carry up to {MAX_ATTACHMENTS} pictures.")
}

/// The instructions for the AI: the agent guide and what the person is
/// looking at, without the selection when the person left it out.
fn system_prompt(inputs: &ChatInputs<'_>, selection_off: bool) -> String {
    let focus = if selection_off {
        Focus {
            selection: &[],
            ..inputs.focus
        }
    } else {
        inputs.focus
    };
    ToolBridge::new(inputs.tools.clone()).system_prompt(Some(&focus))
}

/// How the selection chip reads: the layer's name, or how many layers.
/// `None` when nothing is selected.
fn selection_view(inputs: &ChatInputs<'_>, off: bool) -> Option<SelectionView> {
    let selection = inputs.focus.selection;
    let label = match selection {
        [] => return None,
        [only] => {
            let document = inputs.tools.session().document();
            document
                .get(only)
                .map(|node| node.name().to_owned())
                .filter(|name| !name.is_empty())
                .unwrap_or_else(|| "1 layer".to_owned())
        }
        many => format!("{} layers", many.len()),
    };
    Some(SelectionView { label, off })
}

/// The whole chat as text: what the person said and what each AI answered.
pub fn copy_text(conversation: &Conversation) -> String {
    conversation
        .messages()
        .iter()
        .filter_map(|message| {
            let text = message.text();
            let text = text.trim();
            if text.is_empty() {
                return None;
            }
            let who = match message.author {
                Author::Person => "You",
                Author::Assistant => message.provider.as_deref().unwrap_or("The AI"),
            };
            Some(format!("{who}: {text}"))
        })
        .collect::<Vec<_>>()
        .join("\n\n")
}
