//! The chat in the window: what the right panel shows under its Vibe tab.
//!
//! The chat itself is the self-contained [`Chat`] module. The shell hands
//! it the agent tools over the open document, the MCP server's address
//! while it runs, and what the person is looking at (the artboard, the
//! selection and the playhead). The AI's edits go through the shared
//! session, which tells the editor to repaint.
//!
//! The right panel's frame and tab strip belong to the shell; this draws
//! what goes under the strip, or just keeps the chat's answer moving while
//! another tab shows.

use egui::{Align, Context, Layout, Ui, UiBuilder};

use super::Shell;
use crate::{
    chat::{AgentStatus, Chat, ChatInputs, Focus},
    theme::{Theme, icons},
    widgets::{IconButton, divider, empty_state, section_header},
};

/// What the chat did in a frame.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct ChatFrame {
    /// The person closed the chat with its own close button.
    pub close: bool,
    /// No file chooser could open: the picture's path is to be typed.
    pub attach_by_path: bool,
}

impl Shell {
    /// Puts `chat` in the Vibe tab. The app passes the real one, with the
    /// person's AI settings; tests pass one with scripted providers.
    /// Without one the tab says the chat is not set up.
    pub fn set_chat(&mut self, chat: Chat) {
        self.chat = Some(Box::new(chat));
    }

    /// The chat in the Vibe tab, if one was set.
    pub fn chat(&self) -> Option<&Chat> {
        self.chat.as_deref()
    }

    /// The chat in the Vibe tab, to change it.
    pub fn chat_mut(&mut self) -> Option<&mut Chat> {
        self.chat.as_deref_mut()
    }

    /// Keeps a chat that is not showing moving: an answer in progress goes
    /// on, a message held back for its end goes when it ends, and what the
    /// AI changed in the document is drawn. The window calls this every
    /// frame the Vibe tab is not drawn.
    pub(super) fn poll_hidden_chat(&mut self, ctx: &Context) {
        // The chat is taken out for a moment so the inputs can borrow the
        // rest of the window.
        let Some(mut chat) = self.chat.take() else {
            return;
        };
        let (light, headline) = self.agent_status();
        let selection = self.editor.selection.ids();
        let output = chat.poll_hidden(
            ctx,
            &ChatInputs {
                tools: &self.tools,
                mcp_url: self.server.url(),
                focus: Focus {
                    artboard: self.editor.artboard(),
                    selection,
                    time_ms: self.editor.view_time(),
                },
                dialogs: Some(self.dialogs.as_ref()),
                agents: Some(AgentStatus {
                    light,
                    headline: &headline,
                }),
                keyboard_elsewhere: self.overlay_at_frame_start || self.overlay_open(ctx),
            },
        );
        self.chat = Some(chat);
        if output.document_changed {
            ctx.request_repaint();
        }
    }

    /// Draws the chat in what is left of the right panel under its tab
    /// strip.
    pub(super) fn chat_body(&mut self, ui: &mut Ui) -> ChatFrame {
        let ctx = ui.ctx().clone();
        let focus = Focus {
            artboard: self.editor.artboard(),
            selection: self.editor.selection.ids(),
            time_ms: self.editor.view_time(),
        };
        let mcp_url = self.server.url();
        let dialogs = Some(self.dialogs.as_ref());
        let (light, headline) = self.agent_status();
        // Escape may have closed a menu or ended a drag earlier in this
        // frame; it was meant for that, not for stopping the AI.
        let keyboard_elsewhere = self.overlay_at_frame_start || self.overlay_open(&ctx);
        let tools = &self.tools;
        let chat = self.chat.as_deref_mut();
        let rect = ui.available_rect_before_wrap();
        let mut column = ui.new_child(
            UiBuilder::new()
                .id_salt("vibe")
                .max_rect(rect)
                .layout(Layout::top_down(Align::Min)),
        );
        column.spacing_mut().item_spacing.y = 0.0;
        match chat {
            Some(chat) => {
                let output = chat.show(
                    &mut column,
                    ChatInputs {
                        tools,
                        mcp_url,
                        focus,
                        dialogs,
                        agents: Some(AgentStatus {
                            light,
                            headline: &headline,
                        }),
                        keyboard_elsewhere,
                    },
                );
                if output.document_changed {
                    repaint(&ctx);
                }
                if output.connect_agent {
                    self.open_connect_dialog();
                }
                ChatFrame {
                    close: output.close,
                    attach_by_path: output.attach_by_path,
                }
            }
            None => ChatFrame {
                close: not_set_up(&mut column),
                attach_by_path: false,
            },
        }
    }
}

fn repaint(ctx: &Context) {
    ctx.request_repaint();
}

/// The panel when no chat was set: a header with a close button and a
/// short note.
fn not_set_up(ui: &mut Ui) -> bool {
    let theme = Theme::of(ui);
    let mut close = false;
    section_header(ui, "Vibe", None, |ui| {
        close = ui
            .add(IconButton::new(icons::X).dimmed(true).tooltip("Close Vibe"))
            .clicked();
    });
    divider(ui);
    ui.add_space(theme.space.xxl);
    empty_state(
        ui,
        icons::SPARKLE,
        "The chat is not set up",
        "This window was opened without the AI chat.",
        None,
    );
    close
}
