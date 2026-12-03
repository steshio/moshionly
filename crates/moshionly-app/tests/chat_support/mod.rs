//! What the chat tests share: the chat in a window of its own over
//! scripted providers, and ways to wait for it.
//!
//! Providers are scripted stand-ins and keys live in memory, so nothing
//! reaches a real AI and the system's keychain is never touched.

#![allow(dead_code)]

use std::sync::Arc;
use std::time::{Duration, Instant};

use egui::{Key, Modifiers, vec2};
use egui_kittest::{Harness, kittest::Queryable as _};
use moshionly_agent::{Host, Origin, SessionHandle, Tools};
use moshionly_ai::{AiSettings, MemoryKeyStore, ProviderRegistry};
use moshionly_app::chat::testing::{ScriptedSource, statuses};
use moshionly_app::chat::{AgentLight, AgentStatus, Chat, ChatInputs, Focus};
use moshionly_app::theme;
use moshionly_core::{Document, NodeId, NodeType, build};

pub const WAIT: Duration = Duration::from_secs(10);
/// Frames for a dialog to appear and settle into its size and place.
pub const DIALOG_FRAMES: usize = 6;

/// What the test harness keeps between frames.
pub struct State {
    pub chat: Chat,
    pub tools: Tools,
    pub artboard: NodeId,
    pub closed: bool,
    pub changed: bool,
    /// The layers the person has selected, as the editor would say.
    pub selection: Vec<NodeId>,
    /// Whether agents can connect, and the words about it. `None` leaves
    /// the chat without anything about agents.
    pub agents: Option<(AgentLight, String)>,
    /// How many frames the chat asked to connect an agent.
    pub connect_requests: u32,
    /// Whether something else over the window has the keyboard: the
    /// command palette, a menu or a dialog.
    pub keyboard_elsewhere: bool,
    /// The panel is not drawn: the window only polls the chat, as it does
    /// while another tab shows.
    pub hidden: bool,
}

/// The chat over `source`, with keys in `keys`, filling a window wide
/// enough for the settings dialog.
pub fn harness(source: ScriptedSource, keys: Arc<MemoryKeyStore>) -> Harness<'static, State> {
    harness_sized(source, keys, vec2(900.0, 800.0))
}

/// The chat over `source`, with keys in `keys`, filling a window of `size`.
pub fn harness_sized(
    source: ScriptedSource,
    keys: Arc<MemoryKeyStore>,
    size: egui::Vec2,
) -> Harness<'static, State> {
    let registry = ProviderRegistry::new(AiSettings::default(), keys);
    let chat = Chat::with_source(registry, Arc::new(source), None);
    harness_with(chat, size)
}

/// `chat` in a window of `size`, once its AIs were looked for.
pub fn harness_with(chat: Chat, size: egui::Vec2) -> Harness<'static, State> {
    let mut harness = harness_raw(chat, size, None);
    settle(&mut harness, |state| {
        state.chat.controller().statuses().is_some()
    });
    harness
}

/// `chat` in a window of `size` without waiting for anything, with frames
/// `step_dt` seconds apart when given.
pub fn harness_raw(chat: Chat, size: egui::Vec2, step_dt: Option<f32>) -> Harness<'static, State> {
    let mut document = Document::new("Test");
    let (artboard, edits) = build::add_artboard(&document, "Launch", 800.0, 500.0).unwrap();
    document.apply(&edits).unwrap();
    let tools = Tools::new(SessionHandle::from_document(document), Host::new());
    let state = State {
        chat,
        tools,
        artboard,
        closed: false,
        changed: false,
        selection: Vec::new(),
        agents: None,
        connect_requests: 0,
        keyboard_elsewhere: false,
        hidden: false,
    };
    let mut builder = Harness::builder().with_size(size);
    if let Some(dt) = step_dt {
        builder = builder.with_step_dt(dt);
    }
    builder.with_context_setup(theme::install).build_ui_state(
        |ui, state: &mut State| {
            let inputs = ChatInputs {
                tools: &state.tools,
                mcp_url: Some("http://127.0.0.1:47821/mcp"),
                focus: Focus {
                    artboard: Some(&state.artboard),
                    selection: &state.selection,
                    time_ms: None,
                },
                dialogs: None,
                agents: state.agents.as_ref().map(|(light, headline)| AgentStatus {
                    light: *light,
                    headline,
                }),
                keyboard_elsewhere: state.keyboard_elsewhere,
            };
            let output = if state.hidden {
                state.chat.poll_hidden(ui.ctx(), &inputs)
            } else {
                state.chat.show(ui, inputs)
            };
            state.connect_requests += u32::from(output.connect_agent);
            state.closed |= output.close;
            state.changed |= output.document_changed;
        },
        state,
    )
}

/// Runs frames until `done` holds. Spinners keep asking for frames, so the
/// harness's own `run` would never settle while an answer arrives.
pub fn settle(harness: &mut Harness<'static, State>, done: impl Fn(&State) -> bool) {
    let deadline = Instant::now() + WAIT;
    loop {
        harness.run_steps(1);
        if done(harness.state()) {
            harness.run_steps(2);
            return;
        }
        assert!(Instant::now() < deadline, "timed out");
        std::thread::sleep(Duration::from_millis(2));
    }
}

pub fn idle(state: &State) -> bool {
    !state.chat.controller().is_busy()
}

pub fn ready(ids: &[&str]) -> ScriptedSource {
    ScriptedSource::new(statuses(ids))
}

/// Types `text` into the composer.
pub fn type_message(harness: &mut Harness<'static, State>, text: &str) {
    harness.get_by_label("Message").click();
    harness.run_steps(1);
    harness.get_by_label("Message").type_text(text);
    harness.run_steps(1);
}

/// Sends what is in the box with Enter and waits for the answer.
pub fn send_with_enter(harness: &mut Harness<'static, State>) {
    harness.key_press(Key::Enter);
    settle(harness, |state| {
        idle(state) && !state.chat.controller().conversation().is_empty()
    });
}

/// A key pressed with ⌘ (Ctrl elsewhere).
pub fn press_command(harness: &mut Harness<'static, State>, key: Key) {
    harness.key_press_modifiers(Modifiers::COMMAND, key);
    harness.run_steps(1);
}

/// Adds `count` rectangles to the artboard and returns their ids; the first
/// is called "Card".
pub fn add_layers(harness: &mut Harness<'static, State>, count: usize) -> Vec<NodeId> {
    let state = harness.state_mut();
    let mut ids = Vec::new();
    for index in 0..count {
        let session = state.tools.session().clone();
        let document = session.document();
        let mut node = build::default_layer(NodeType::Rect).unwrap();
        if index == 0
            && let Some(layer) = node.layer_mut()
        {
            layer.name = "Card".to_owned();
        }
        let (id, edits) = build::add_layer(&document, &state.artboard, node).unwrap();
        session.apply(Origin::User, "Add a layer", &edits).unwrap();
        ids.push(id);
    }
    ids
}
