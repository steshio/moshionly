//! The chat's engine room: runs turns and checks providers in the
//! background, and hands the results to the panel between frames.
//!
//! [`Controller`] owns a small Tokio runtime. Everything slow happens
//! there: checking which providers are ready, listing models, saving keys
//! and, above all, a turn, which builds the provider, sends the request and
//! forwards each [`ChatEvent`] as it arrives. Results come back through a
//! channel that [`Controller::poll`] drains on the UI thread, and every
//! result wakes the window so it is drawn at once.
//!
//! One turn runs at a time. [`Controller::stop`] ends the answer in the
//! panel straight away and cancels the provider, which stops its CLI and
//! everything that CLI started; the next message can be sent once that
//! clean-up is over, which takes at most a moment.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use moshionly_agent::{Origin, Subscription, ToolBridge, Tools};
use moshionly_ai::{
    AiSettings, ApiKey, CancellationToken, ChatEvent, ChatRequest, Effort, ErrorKind, ImageData,
    McpEndpoint, ModelInfo, ProviderRegistry, ProviderStatus, RegistryError, StopReason,
    choose_provider, event_channel, redact::scrub,
};
use serde_json::Value;
use tokio::runtime::Runtime;

use super::conversation::Conversation;
use super::executor::AgentTools;
use super::source::ProviderSource;

/// The name the Moshionly MCP server is given in an agent CLI. Tool names
/// the agent sees are derived from it.
pub const MCP_SERVER_NAME: &str = "moshionly";

/// How long closing the chat waits for a running turn to clean up.
const SHUTDOWN_GRACE: Duration = Duration::from_secs(3);

/// Wakes the window from a background thread.
#[derive(Clone, Default)]
pub(crate) struct Waker(Arc<Mutex<Option<egui::Context>>>);

impl Waker {
    /// Remembers the window to wake.
    pub fn attach(&self, ctx: &egui::Context) {
        let mut slot = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if slot.is_none() {
            *slot = Some(ctx.clone());
        }
    }

    /// Asks the window to draw a new frame.
    pub fn wake(&self) {
        let slot = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(ctx) = slot.as_ref() {
            ctx.request_repaint();
        }
    }
}

/// The models of one provider, as far as they are known.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ModelList {
    /// The provider is being asked.
    Loading,
    /// The models it offers. The first is its default, unless a model was
    /// chosen when they were asked for: that one leads then.
    Loaded(Vec<ModelInfo>),
    /// It could not say, for this reason.
    Failed(String),
}

/// One provider's models, and the listing they came from or wait for.
#[derive(Debug)]
struct Models {
    /// The number of the listing.
    listing: u64,
    list: ModelList,
    /// The model that was chosen when the list was asked for. A provider
    /// leads its list with the chosen model, so the list says which model
    /// is the default only when none was chosen then.
    led_by: Option<String>,
}

/// The outcome of the latest key change for a provider, for the settings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeyNote {
    /// The keychain is being asked.
    Working,
    /// The key was stored.
    Saved,
    /// The key was removed.
    Removed,
    /// The keychain refused, for this reason.
    Failed(String),
}

/// Why a message could not be sent.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SendError {
    /// An answer is still arriving.
    #[error("wait for the answer to finish, or stop it")]
    Busy,
    /// No provider is chosen, usually because none is ready.
    #[error("no AI is set up yet")]
    NoProvider,
    /// The message is empty.
    #[error("the message is empty")]
    Empty,
    /// The chat's background threads could not be started.
    #[error("the chat could not start its background work: {0}")]
    NoRuntime(String),
}

/// What the controller noticed while catching up.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Polled {
    /// The assistant changed the document since the last poll.
    pub document_changed: bool,
    /// Something new arrived, so the panel should be drawn again.
    pub updated: bool,
}

/// A result from the background, for the UI thread.
enum Update {
    /// Every provider's status, from check number `check`.
    Statuses {
        check: u64,
        statuses: Vec<ProviderStatus>,
    },
    /// One provider's status, from check number `check`.
    Status {
        check: u64,
        status: ProviderStatus,
    },
    /// A provider's models, from listing number `listing`.
    Models {
        provider: String,
        listing: u64,
        result: Result<Vec<ModelInfo>, String>,
    },
    Event {
        turn: u64,
        event: ChatEvent,
    },
    ToolImages {
        turn: u64,
        name: String,
        input: Value,
        images: Vec<ImageData>,
    },
    TurnEnded {
        turn: u64,
    },
    Key {
        provider: String,
        note: KeyNote,
    },
}

/// The turn that is running.
struct Turn {
    id: u64,
    /// The document's tools, for naming the nodes a tool call mentions.
    tools: Tools,
    cancel: CancellationToken,
    /// Stop was pressed; the provider is cleaning up.
    stopping: bool,
    /// Notes changes the assistant makes to the document.
    _watch: Subscription,
}

/// Sends `TurnEnded` when a turn's task ends, however it ends, so that the
/// panel never waits for a turn that is gone.
struct EndGuard {
    turn: u64,
    updates: mpsc::Sender<Update>,
    waker: Waker,
}

impl Drop for EndGuard {
    fn drop(&mut self) {
        let _ = self.updates.send(Update::TurnEnded { turn: self.turn });
        self.waker.wake();
    }
}

/// Runs turns and provider checks in the background; see the module
/// documentation.
pub struct Controller {
    runtime: Result<Runtime, String>,
    registry: ProviderRegistry,
    source: Arc<dyn ProviderSource>,
    /// Where settings are saved; `None` leaves the file alone.
    settings_file: Option<PathBuf>,
    /// A problem with the settings file, for the settings screen.
    settings_problem: Option<String>,
    sender: mpsc::Sender<Update>,
    receiver: mpsc::Receiver<Update>,
    waker: Waker,
    statuses: Option<Vec<ProviderStatus>>,
    checking: bool,
    /// Numbers every check, of all providers or of one, in the order they
    /// start.
    checks: u64,
    /// The number of the latest check of all providers.
    full_check: u64,
    /// For each provider, the number of the check its status came from. A
    /// check that started earlier cannot replace it.
    checked: HashMap<String, u64>,
    /// Each provider's models. An entry is dropped when how the provider
    /// is reached changes, and a listing then only counts if it is the one
    /// its provider's entry waits for.
    models: HashMap<String, Models>,
    /// Numbers every model listing, in the order they start.
    listings: u64,
    keys: HashMap<String, KeyNote>,
    selected: Option<String>,
    /// How many times the settings were written to their file.
    saves: u32,
    conversation: Conversation,
    turn: Option<Turn>,
    next_turn: u64,
    agent_changed: Arc<AtomicBool>,
}

impl Controller {
    /// A controller over `registry`, checking and building providers with
    /// `source`. Settings changes are saved to `settings_file` when given.
    pub fn new(
        registry: ProviderRegistry,
        source: Arc<dyn ProviderSource>,
        settings_file: Option<PathBuf>,
    ) -> Self {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .thread_name("moshionly-chat")
            .enable_all()
            .build()
            .map_err(|error| error.to_string());
        let (sender, receiver) = mpsc::channel();
        Self {
            runtime,
            registry,
            source,
            settings_file,
            settings_problem: None,
            sender,
            receiver,
            waker: Waker::default(),
            statuses: None,
            checking: false,
            checks: 0,
            full_check: 0,
            checked: HashMap::new(),
            models: HashMap::new(),
            listings: 0,
            keys: HashMap::new(),
            selected: None,
            saves: 0,
            conversation: Conversation::new(),
            turn: None,
            next_turn: 0,
            agent_changed: Arc::default(),
        }
    }

    /// Records a problem with the settings file, shown in the settings.
    pub fn set_settings_problem(&mut self, problem: Option<String>) {
        self.settings_problem = problem;
    }

    /// Wakes `ctx` whenever something arrives from the background, so the
    /// window draws it at once.
    pub fn attach(&self, ctx: &egui::Context) {
        self.waker.attach(ctx);
    }

    /// The conversation.
    pub fn conversation(&self) -> &Conversation {
        &self.conversation
    }

    /// The settings as they are now.
    pub fn settings(&self) -> &AiSettings {
        self.registry.settings()
    }

    /// A problem with the settings file, when there is one.
    pub fn settings_problem(&self) -> Option<&str> {
        self.settings_problem.as_deref()
    }

    /// Every provider's status, once the first check is done.
    pub fn statuses(&self) -> Option<&[ProviderStatus]> {
        self.statuses.as_deref()
    }

    /// The status of one provider, when known.
    pub fn status(&self, id: &str) -> Option<&ProviderStatus> {
        self.statuses
            .as_deref()?
            .iter()
            .find(|status| status.info.id == id)
    }

    /// True while providers are being checked.
    pub fn is_checking(&self) -> bool {
        self.checking
    }

    /// The provider the next message goes to.
    pub fn selected(&self) -> Option<&ProviderStatus> {
        self.status(self.selected.as_deref()?)
    }

    /// The models of a provider, when they were asked for.
    pub fn models(&self, id: &str) -> Option<&ModelList> {
        self.models.get(id).map(|models| &models.list)
    }

    /// The model a provider uses when none is chosen, as its list names it.
    /// Known only when the list was asked for with no model chosen: a list
    /// asked for with one leads with it and does not say which is the
    /// default.
    pub fn default_model(&self, id: &str) -> Option<&ModelInfo> {
        let models = self
            .models
            .get(id)
            .filter(|models| models.led_by.is_none())?;
        match &models.list {
            ModelList::Loaded(list) => list.first(),
            _ => None,
        }
    }

    /// The outcome of the latest key change for a provider.
    pub fn key_note(&self, id: &str) -> Option<&KeyNote> {
        self.keys.get(id)
    }

    /// True while a turn runs or cleans up.
    pub fn is_busy(&self) -> bool {
        self.turn.is_some()
    }

    /// True after Stop, while the provider cleans up.
    pub fn is_stopping(&self) -> bool {
        self.turn.as_ref().is_some_and(|turn| turn.stopping)
    }

    /// Why background work cannot run, when it cannot.
    pub fn runtime_problem(&self) -> Option<&str> {
        self.runtime.as_ref().err().map(String::as_str)
    }

    /// Checks every provider, unless that was done or is under way.
    pub fn ensure_checked(&mut self) {
        if self.statuses.is_none() && !self.checking {
            self.refresh_statuses();
        }
    }

    /// Checks every provider again.
    pub fn refresh_statuses(&mut self) {
        self.checks += 1;
        self.full_check = self.checks;
        self.checking = true;
        let (check, registry, source) =
            (self.checks, self.registry.clone(), Arc::clone(&self.source));
        self.spawn(async move {
            let statuses = source.statuses(&registry).await;
            Some(Update::Statuses { check, statuses })
        });
    }

    /// Checks one provider again.
    pub fn refresh_status(&mut self, id: &str) {
        self.checks += 1;
        let (check, registry, source, id) = (
            self.checks,
            self.registry.clone(),
            Arc::clone(&self.source),
            id.to_owned(),
        );
        self.spawn(async move {
            let status = source.status(&registry, &id).await?;
            Some(Update::Status { check, status })
        });
    }

    /// Asks a provider for its models, unless that was done.
    pub fn ensure_models(&mut self, id: &str) {
        if self.models.contains_key(id) {
            return;
        }
        self.listings += 1;
        let listing = self.listings;
        let led_by = self
            .registry
            .settings()
            .provider(id)
            .model()
            .filter(|model| *model != "default")
            .map(str::to_owned);
        self.models.insert(
            id.to_owned(),
            Models {
                listing,
                list: ModelList::Loading,
                led_by,
            },
        );
        let (registry, source, id) = (
            self.registry.clone(),
            Arc::clone(&self.source),
            id.to_owned(),
        );
        self.spawn(async move {
            let result = match source.provider(&registry, &id).await {
                Ok(provider) => provider
                    .list_models()
                    .await
                    .map_err(|error| error.to_string()),
                Err(error) => Err(scrub(&error.to_string())),
            };
            Some(Update::Models {
                provider: id,
                listing,
                result,
            })
        });
    }

    /// Chooses the provider for the next message, and makes it the default
    /// in the settings.
    pub fn select_provider(&mut self, id: &str) {
        self.selected = Some(id.to_owned());
        self.change_settings(|settings| settings.default_provider = Some(id.to_owned()));
        self.ensure_models(id);
    }

    /// Chooses a provider and its model (`None` for the provider's default)
    /// in one step, and keeps both in the settings with one write. The
    /// provider's models are asked for when they are not known yet.
    pub fn select(&mut self, provider: &str, model: Option<String>) {
        self.selected = Some(provider.to_owned());
        self.change_settings(|settings| {
            settings.default_provider = Some(provider.to_owned());
            settings.provider_mut(provider).model = model;
        });
        self.ensure_models(provider);
    }

    /// Stars `model` of `provider` (`None` for its default) under `name`,
    /// or takes the star away, and keeps that in the settings. Returns
    /// whether it is starred now.
    pub fn toggle_favorite(&mut self, provider: &str, model: Option<&str>, name: &str) -> bool {
        let mut starred = false;
        self.change_settings(|settings| starred = settings.toggle_favorite(provider, model, name));
        starred
    }

    /// Sets the thinking level of `provider` (`None` for the AI's own
    /// default) and keeps it in the settings. The provider's models are
    /// not asked for again.
    pub fn set_effort(&mut self, provider: &str, effort: Option<Effort>) {
        self.change_settings(|settings| settings.provider_mut(provider).effort = effort);
    }

    /// Asks for the models of a provider again after they could not be
    /// listed. Models that are known or being asked for are left alone.
    pub fn retry_models(&mut self, id: &str) {
        if matches!(
            self.models.get(id).map(|models| &models.list),
            Some(ModelList::Failed(_))
        ) {
            self.models.remove(id);
        }
        self.ensure_models(id);
    }

    /// How many times the settings were written to their file since the
    /// chat started.
    pub fn settings_saves(&self) -> u32 {
        self.saves
    }

    /// Chooses the model of the selected provider (`None` for its default),
    /// and keeps the choice in the settings.
    pub fn select_model(&mut self, model: Option<String>) {
        let Some(id) = self.selected.clone() else {
            return;
        };
        self.change_settings(|settings| settings.provider_mut(&id).model = model);
    }

    /// Changes the settings and saves them. A change that would put a
    /// secret in the settings file is refused and reported.
    pub fn change_settings(&mut self, change: impl FnOnce(&mut AiSettings)) -> bool {
        let mut settings = self.registry.settings().clone();
        change(&mut settings);
        if let Err(error) = settings.validate() {
            self.settings_problem = Some(sentence(&error.to_string()));
            return false;
        }
        if settings == *self.registry.settings() {
            return true;
        }
        // The models a provider offers depend on how it is reached, not on
        // which model is chosen, how much it thinks or whether it is
        // offered: ask again only when something else changed.
        let reach = |settings: &AiSettings, id: &str| {
            let mut provider = settings.provider(id).clone();
            provider.model = None;
            provider.effort = None;
            provider.enabled = true;
            provider
        };
        let before = self.registry.settings().clone();
        self.models
            .retain(|id, _| reach(&before, id) == reach(&settings, id));
        *self.registry.settings_mut() = settings;
        self.follow_settings();
        if let Some(path) = &self.settings_file {
            match self.registry.settings().save_to(path) {
                Ok(()) => {
                    self.settings_problem = None;
                    self.saves += 1;
                }
                Err(error) => self.settings_problem = Some(sentence(&error.to_string())),
            }
        }
        self.reselect();
        true
    }

    /// Stores an API key in the key store, then checks the provider again.
    /// The key is not kept anywhere else.
    pub fn save_key(&mut self, id: &str, key: ApiKey) {
        self.key_task(id, KeyNote::Saved, move |registry, id| async move {
            registry.set_key(&id, key).await
        });
    }

    /// Removes the stored API key of a provider.
    pub fn forget_key(&mut self, id: &str) {
        self.key_task(id, KeyNote::Removed, |registry, id| async move {
            registry.delete_key(&id).await
        });
    }

    fn key_task<F, Fut>(&mut self, id: &str, done: KeyNote, work: F)
    where
        F: FnOnce(ProviderRegistry, String) -> Fut + Send + 'static,
        Fut: Future<Output = Result<(), RegistryError>> + Send,
    {
        self.keys.insert(id.to_owned(), KeyNote::Working);
        self.models.remove(id);
        let (registry, provider) = (self.registry.clone(), id.to_owned());
        self.spawn(async move {
            let note = match work(registry, provider.clone()).await {
                Ok(()) => done,
                Err(error) => KeyNote::Failed(sentence(&error.to_string())),
            };
            Some(Update::Key { provider, note })
        });
    }

    /// Starts over with an empty conversation. A running turn is stopped.
    pub fn new_conversation(&mut self) {
        self.stop();
        self.conversation.clear();
    }

    /// Sends a message to the selected provider and starts streaming the
    /// answer into the conversation.
    ///
    /// `system_prompt` is the guide with what the person is looking at,
    /// `tools` the document's tools for API providers, and `mcp_url` the
    /// app's MCP server for agent CLIs, when it is running.
    pub fn send(
        &mut self,
        text: &str,
        images: Vec<ImageData>,
        system_prompt: String,
        tools: &Tools,
        mcp_url: Option<&str>,
    ) -> Result<(), SendError> {
        if self.turn.is_some() {
            return Err(SendError::Busy);
        }
        let text = text.trim();
        if text.is_empty() && images.is_empty() {
            return Err(SendError::Empty);
        }
        let Some(status) = self.selected().cloned() else {
            return Err(SendError::NoProvider);
        };
        let runtime = match &self.runtime {
            Ok(runtime) => runtime,
            Err(problem) => return Err(SendError::NoRuntime(problem.clone())),
        };

        let provider_id = status.info.id.clone();
        let session_id = self
            .conversation
            .session_for(&provider_id)
            .map(str::to_owned);
        self.conversation
            .begin_turn(text, images, &provider_id, &status.info.name);

        let turn = self.next_turn;
        self.next_turn += 1;
        let (sender, waker) = (self.sender.clone(), self.waker.clone());
        let sink_sender = sender.clone();
        let sink_waker = waker.clone();
        let executor = AgentTools::new(ToolBridge::new(tools.clone())).with_image_sink(Arc::new(
            move |name: &str, input: &Value, images: Vec<ImageData>| {
                let _ = sink_sender.send(Update::ToolImages {
                    turn,
                    name: name.to_owned(),
                    input: input.clone(),
                    images,
                });
                sink_waker.wake();
            },
        ));
        let request = ChatRequest {
            messages: self.conversation.history(),
            system_prompt: Some(system_prompt),
            model: None,
            session_id,
            mcp: mcp_url.map(|url| McpEndpoint::new(MCP_SERVER_NAME, url)),
            tools: Some(Arc::new(executor)),
            working_dir: None,
        };

        let changed = Arc::clone(&self.agent_changed);
        let watch = tools.session().subscribe(move |change| {
            if change.origin == Origin::Agent {
                changed.store(true, Ordering::Release);
            }
        });
        let cancel = CancellationToken::new();
        let (registry, source, task_cancel) = (
            self.registry.clone(),
            Arc::clone(&self.source),
            cancel.clone(),
        );
        runtime.spawn(async move {
            let _guard = EndGuard {
                turn,
                updates: sender.clone(),
                waker: waker.clone(),
            };
            let forward = |event: ChatEvent| {
                let _ = sender.send(Update::Event { turn, event });
                waker.wake();
            };
            let provider = match source.provider(&registry, &provider_id).await {
                Ok(provider) => provider,
                Err(error) => {
                    forward(ChatEvent::Error {
                        message: sentence(&scrub(&error.to_string())),
                        kind: registry_error_kind(&error),
                    });
                    forward(ChatEvent::Finished {
                        stop_reason: StopReason::Error,
                    });
                    return;
                }
            };
            let (events, mut receiver) = event_channel();
            let relay = async {
                while let Some(event) = receiver.recv().await {
                    forward(event);
                }
            };
            tokio::join!(provider.send(request, events, task_cancel), relay);
        });
        self.turn = Some(Turn {
            id: turn,
            tools: tools.clone(),
            cancel,
            stopping: false,
            _watch: watch,
        });
        Ok(())
    }

    /// Stops the running turn: the answer ends now, and the provider is
    /// told to stop its work.
    pub fn stop(&mut self) {
        if let Some(turn) = &mut self.turn {
            turn.cancel.cancel();
            turn.stopping = true;
            if self.conversation.is_running() {
                self.conversation.finish(StopReason::Cancelled);
            }
        }
    }

    /// Takes back the last message and sends it again.
    pub fn retry(
        &mut self,
        system_prompt: String,
        tools: &Tools,
        mcp_url: Option<&str>,
    ) -> Result<(), SendError> {
        if self.turn.is_some() {
            return Err(SendError::Busy);
        }
        if self.selected.is_none() {
            return Err(SendError::NoProvider);
        }
        let Some((text, images)) = self.conversation.take_last_request() else {
            return Err(SendError::Empty);
        };
        self.send(&text, images, system_prompt, tools, mcp_url)
    }

    /// Takes in everything the background produced since the last call.
    pub fn poll(&mut self) -> Polled {
        let mut polled = Polled::default();
        while let Ok(update) = self.receiver.try_recv() {
            polled.updated = true;
            self.take(update);
        }
        polled.document_changed = self.agent_changed.swap(false, Ordering::AcqRel);
        polled.updated |= polled.document_changed;
        polled
    }

    /// Waits until no turn runs and nothing is being checked or loaded, or
    /// until `timeout`. For tests and scripts; the window never waits.
    /// Returns true when everything settled.
    pub fn settle(&mut self, timeout: Duration) -> bool {
        let deadline = std::time::Instant::now() + timeout;
        loop {
            self.poll();
            let loading = self
                .models
                .values()
                .any(|models| models.list == ModelList::Loading)
                || self.keys.values().any(|note| *note == KeyNote::Working);
            if !self.is_busy() && !self.checking && !loading {
                return true;
            }
            if std::time::Instant::now() >= deadline {
                return false;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    fn take(&mut self, update: Update) {
        match update {
            Update::Statuses { check, statuses } => {
                if check == self.full_check {
                    let rows = statuses
                        .into_iter()
                        .map(|status| self.newest(check, status))
                        .collect();
                    self.statuses = Some(rows);
                    self.follow_settings();
                    self.checking = false;
                    self.reselect();
                }
            }
            Update::Status { check, status } => {
                let status = self.newest(check, status);
                if let Some(statuses) = &mut self.statuses
                    && let Some(slot) = statuses
                        .iter_mut()
                        .find(|slot| slot.info.id == status.info.id)
                {
                    *slot = status;
                }
                self.follow_settings();
                self.reselect();
            }
            Update::Models {
                provider,
                listing,
                result,
            } => {
                // A listing for an address or key that has changed since
                // is dropped: it would show another server's models.
                if let Some(models) = self.models.get_mut(&provider)
                    && models.listing == listing
                {
                    models.list = match result {
                        Ok(found) => ModelList::Loaded(found),
                        Err(problem) => ModelList::Failed(problem),
                    };
                }
            }
            Update::Event { turn, event } => {
                let Some(running) = self.turn.as_ref().filter(|running| running.id == turn) else {
                    return;
                };
                if matches!(event, ChatEvent::ToolCallStarted { .. }) {
                    let document = running.tools.session().document();
                    let name_of = |id: &str| {
                        let node = document.get(&id.into())?;
                        Some(node.name().to_owned()).filter(|name| !name.is_empty())
                    };
                    self.conversation.apply_named(&event, &name_of);
                } else {
                    self.conversation.apply(&event);
                }
            }
            Update::ToolImages {
                turn,
                name,
                input,
                images,
            } => {
                if self.is_current(turn) {
                    self.conversation.attach_tool_images(&name, &input, images);
                }
            }
            Update::TurnEnded { turn } => {
                if self.is_current(turn) {
                    if self.conversation.is_running() {
                        self.conversation.fail(
                            ErrorKind::Other,
                            "The AI stopped without finishing its answer.",
                        );
                    }
                    self.turn = None;
                }
            }
            Update::Key { provider, note } => {
                self.refresh_status(&provider);
                self.keys.insert(provider, note);
            }
        }
    }

    /// The status to keep for a provider when check number `check` reports
    /// `status`: that one, unless the status there came from a check that
    /// started later, such as one after a key was saved while all
    /// providers were being checked.
    fn newest(&mut self, check: u64, status: ProviderStatus) -> ProviderStatus {
        let id = &status.info.id;
        if self.checked.get(id).is_some_and(|&seen| seen > check)
            && let Some(kept) = self.status(id)
        {
            return kept.clone();
        }
        self.checked.insert(id.clone(), check);
        status
    }

    /// Says for every provider whether it is offered as the settings say
    /// now. A check reports the settings of when it started, which a switch
    /// turned meanwhile has changed.
    fn follow_settings(&mut self) {
        let settings = self.registry.settings();
        for status in self.statuses.iter_mut().flatten() {
            status.enabled = settings.is_enabled(&status.info.id);
        }
    }

    fn is_current(&self, turn: u64) -> bool {
        self.turn.as_ref().is_some_and(|running| running.id == turn)
    }

    /// Keeps the selected provider if it can still be used, otherwise picks
    /// the default or the first that is ready.
    fn reselect(&mut self) {
        let Some(statuses) = &self.statuses else {
            return;
        };
        let keep = self.selected.as_deref().is_some_and(|id| {
            statuses
                .iter()
                .any(|status| status.info.id == id && status.is_usable())
        });
        if !keep {
            self.selected = choose_provider(self.registry.settings(), statuses)
                .map(|status| status.info.id.clone());
        }
        if let Some(id) = self.selected.clone() {
            self.ensure_models(&id);
        }
    }

    fn spawn(&self, work: impl Future<Output = Option<Update>> + Send + 'static) {
        let Ok(runtime) = &self.runtime else {
            return;
        };
        let (sender, waker) = (self.sender.clone(), self.waker.clone());
        runtime.spawn(async move {
            if let Some(update) = work.await {
                let _ = sender.send(update);
                waker.wake();
            }
        });
    }
}

impl Drop for Controller {
    fn drop(&mut self) {
        if let Some(turn) = &self.turn {
            // Let a cancelled agent CLI stop politely, with everything it
            // started, before the runtime goes. Should it take too long,
            // dropping the turn's work kills the CLI's process group.
            turn.cancel.cancel();
            let (current, deadline) = (turn.id, std::time::Instant::now() + SHUTDOWN_GRACE);
            while let Some(left) = deadline.checked_duration_since(std::time::Instant::now()) {
                match self.receiver.recv_timeout(left) {
                    Ok(Update::TurnEnded { turn }) if turn == current => break,
                    Ok(_) => {}
                    Err(_) => break,
                }
            }
        }
        let runtime = std::mem::replace(&mut self.runtime, Err(String::new()));
        if let Ok(runtime) = runtime {
            runtime.shutdown_timeout(Duration::from_millis(100));
        }
    }
}

/// The kind of failure a registry error is, for the way forward offered.
fn registry_error_kind(error: &RegistryError) -> ErrorKind {
    match error {
        RegistryError::Settings(_) => ErrorKind::InvalidRequest,
        RegistryError::UnknownProvider(_)
        | RegistryError::NotAnApiProvider(_)
        | RegistryError::KeyStore(_) => ErrorKind::Other,
    }
}

/// `text` as a sentence: a capital first letter and a full stop.
pub(crate) fn sentence(text: &str) -> String {
    let mut characters = text.trim().chars();
    let mut sentence: String = match characters.next() {
        Some(first) => first.to_uppercase().chain(characters).collect(),
        None => return String::new(),
    };
    if !sentence.ends_with(['.', '!', '?']) {
        sentence.push('.');
    }
    sentence
}

#[cfg(test)]
mod tests {
    use moshionly_agent::{Host, SessionHandle};
    use moshionly_ai::{MemoryKeyStore, ReadyState, Role};
    use moshionly_core::{Document, NodeType, build};
    use serde_json::json;

    use super::*;
    use crate::chat::conversation::{AnswerState, Part, ToolState};
    use crate::chat::testing::{ScriptedProvider, ScriptedSource, Step, status, statuses};

    const WAIT: Duration = Duration::from_secs(10);

    fn controller(source: ScriptedSource) -> Controller {
        let registry =
            ProviderRegistry::new(AiSettings::default(), Arc::new(MemoryKeyStore::new()));
        let mut controller = Controller::new(registry, Arc::new(source), None);
        controller.ensure_checked();
        assert!(controller.settle(WAIT));
        controller
    }

    fn session() -> (SessionHandle, String) {
        let mut document = Document::new("Test");
        let (artboard, edits) = build::add_artboard(&document, "Launch", 800.0, 600.0).unwrap();
        document.apply(&edits).unwrap();
        let rect = build::default_layer(NodeType::Rect).unwrap();
        let (layer, edits) = build::add_layer(&document, &artboard, rect).unwrap();
        document.apply(&edits).unwrap();
        (SessionHandle::from_document(document), layer.to_string())
    }

    fn tools(session: &SessionHandle) -> Tools {
        Tools::new(session.clone(), Host::new())
    }

    fn send(controller: &mut Controller, session: &SessionHandle, text: &str) {
        controller
            .send(
                text,
                Vec::new(),
                "guide".into(),
                &tools(session),
                Some("http://127.0.0.1:1/mcp"),
            )
            .unwrap();
    }

    /// Polls until `done` holds.
    fn wait_until(controller: &mut Controller, done: impl Fn(&Controller) -> bool) {
        let deadline = std::time::Instant::now() + WAIT;
        while !done(controller) {
            controller.poll();
            assert!(std::time::Instant::now() < deadline, "timed out");
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    /// A controller whose settings are saved to a file of its own, and
    /// the file.
    fn controller_with_file(source: ScriptedSource) -> (Controller, std::path::PathBuf) {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("moshionly-controller-{nonce}"));
        let path = dir.join("ai-settings.json");
        let registry =
            ProviderRegistry::new(AiSettings::default(), Arc::new(MemoryKeyStore::new()));
        let mut controller = Controller::new(registry, Arc::new(source), Some(path.clone()));
        controller.ensure_checked();
        assert!(controller.settle(WAIT));
        (controller, path)
    }

    fn two_ais() -> (ScriptedSource, ScriptedProvider, ScriptedProvider) {
        let claude = ScriptedProvider::new("claude-code", vec![Step::text("Hi.")]);
        let api = ScriptedProvider::new("anthropic", vec![Step::text("Hello.")]).with_models(vec![
            ModelInfo::new("claude-opus-5-5", "Opus 5.5"),
            ModelInfo::new("claude-sonnet-5-5", "Sonnet 5.5"),
        ]);
        let source = ScriptedSource::new(statuses(&["claude-code", "anthropic"]))
            .with_provider(claude.clone())
            .with_provider(api.clone());
        (source, claude, api)
    }

    #[test]
    fn choosing_an_ai_and_its_model_is_one_change_and_one_write() {
        let (source, _, _) = two_ais();
        let (mut controller, path) = controller_with_file(source);
        assert_eq!(controller.selected().unwrap().info.id, "claude-code");
        let before = controller.settings_saves();

        controller.select("anthropic", Some("claude-sonnet-5-5".into()));
        assert_eq!(controller.settings_saves(), before + 1, "one write");
        assert_eq!(controller.selected().unwrap().info.id, "anthropic");
        let settings = controller.settings();
        assert_eq!(settings.default_provider(), Some("anthropic"));
        assert_eq!(
            settings.provider("anthropic").model(),
            Some("claude-sonnet-5-5")
        );
        // What was written says the same.
        let saved = AiSettings::load_from(&path).unwrap();
        assert_eq!(&saved, controller.settings());
        // The models of the AI chosen are asked for.
        assert!(controller.settle(WAIT));
        assert!(matches!(
            controller.models("anthropic"),
            Some(ModelList::Loaded(_))
        ));

        // Back to a provider's own default.
        controller.select("anthropic", None);
        assert_eq!(controller.settings().provider("anthropic").model(), None);
        std::fs::remove_dir_all(path.parent().unwrap()).ok();
    }

    #[test]
    fn the_model_chosen_reaches_the_next_turn() {
        let (source, _, api) = two_ais();
        let mut controller = controller(source);
        controller.select("anthropic", Some("claude-opus-5-5".into()));
        assert!(controller.settle(WAIT));
        let (session, _) = session();
        send(&mut controller, &session, "Fade it");
        assert!(controller.settle(WAIT));
        assert_eq!(
            api.requests()[0].model.as_deref(),
            Some("claude-opus-5-5"),
            "the first turn already uses it"
        );
        controller.select("anthropic", Some("claude-sonnet-5-5".into()));
        send(&mut controller, &session, "Again");
        assert!(controller.settle(WAIT));
        assert_eq!(
            api.requests()[1].model.as_deref(),
            Some("claude-sonnet-5-5"),
            "the next turn uses the new one"
        );
    }

    #[test]
    fn a_thinking_level_is_saved_and_does_not_make_the_models_load_again() {
        let (source, _, api) = two_ais();
        let (mut controller, path) = controller_with_file(source);
        controller.select("anthropic", None);
        assert!(controller.settle(WAIT));
        assert_eq!(api.model_listings(), 1);

        controller.set_effort("anthropic", Some(Effort::High));
        assert_eq!(
            controller.settings().provider("anthropic").effort,
            Some(Effort::High)
        );
        assert_eq!(
            AiSettings::load_from(&path)
                .unwrap()
                .provider("anthropic")
                .effort,
            Some(Effort::High)
        );
        assert!(controller.settle(WAIT));
        assert_eq!(api.model_listings(), 1, "the list was kept");
        assert!(matches!(
            controller.models("anthropic"),
            Some(ModelList::Loaded(_))
        ));

        // Back to the AI's own default.
        controller.set_effort("anthropic", None);
        assert_eq!(controller.settings().provider("anthropic").effort, None);
        assert_eq!(api.model_listings(), 1);
        std::fs::remove_dir_all(path.parent().unwrap()).ok();
    }

    #[test]
    fn a_change_to_how_an_ai_is_reached_still_loads_its_models_again() {
        let (source, _, api) = two_ais();
        let mut controller = controller(source);
        controller.select("anthropic", None);
        assert!(controller.settle(WAIT));
        controller.change_settings(|settings| {
            settings.provider_mut("anthropic").base_url = Some("http://localhost:9/".into());
        });
        controller.ensure_models("anthropic");
        assert!(controller.settle(WAIT));
        assert_eq!(api.model_listings(), 2);
    }

    #[test]
    fn stars_are_saved_in_order_and_come_back_from_the_file() {
        let (source, _, _) = two_ais();
        let (mut controller, path) = controller_with_file(source);
        assert!(controller.toggle_favorite("anthropic", Some("claude-opus-5-5"), "Opus 5.5"));
        assert!(controller.toggle_favorite("claude-code", None, "Default"));
        let saved = AiSettings::load_from(&path).unwrap();
        assert_eq!(saved.favorite_models.len(), 2);
        assert_eq!(saved.favorite_models[0].name, "Opus 5.5");
        assert!(saved.is_favorite("claude-code", None));
        assert!(!controller.toggle_favorite("claude-code", None, "Default"));
        assert!(
            !AiSettings::load_from(&path)
                .unwrap()
                .is_favorite("claude-code", None)
        );
        std::fs::remove_dir_all(path.parent().unwrap()).ok();
    }

    #[test]
    fn models_that_could_not_be_listed_are_asked_again_only_when_told_to() {
        let (source, _, api) = two_ais();
        api.fail_models("could not reach it");
        let mut controller = controller(source);
        controller.select("anthropic", None);
        assert!(controller.settle(WAIT));
        assert!(matches!(
            controller.models("anthropic"),
            Some(ModelList::Failed(message)) if message.contains("could not reach")
        ));
        // Asking in the usual way leaves a failure alone.
        controller.ensure_models("anthropic");
        assert_eq!(api.model_listings(), 1);

        api.heal_models();
        controller.retry_models("anthropic");
        assert!(controller.settle(WAIT));
        assert_eq!(api.model_listings(), 2);
        assert!(matches!(
            controller.models("anthropic"),
            Some(ModelList::Loaded(_))
        ));
        // A list that is known is not asked for again.
        controller.retry_models("anthropic");
        assert_eq!(api.model_listings(), 2);
    }

    #[test]
    fn picks_the_first_ready_provider_and_lists_its_models() {
        let source = ScriptedSource::new(statuses(&["anthropic"]))
            .with_provider(ScriptedProvider::new("anthropic", Vec::new()));
        let controller = controller(source);
        assert_eq!(controller.selected().unwrap().info.id, "anthropic");
        assert_eq!(
            controller.models("anthropic"),
            Some(&ModelList::Loaded(vec![ModelInfo::new(
                "scripted",
                "Scripted model"
            )]))
        );
    }

    #[test]
    fn nothing_is_selected_when_nothing_is_ready() {
        let controller = controller(ScriptedSource::new(statuses(&[])));
        assert!(controller.statuses().is_some());
        assert!(controller.selected().is_none());
        let mut controller = controller;
        let (session, _) = session();
        assert_eq!(
            controller.send("hi", Vec::new(), String::new(), &tools(&session), None),
            Err(SendError::NoProvider)
        );
    }

    #[test]
    fn a_turn_streams_into_the_conversation_and_builds_the_request() {
        let provider = ScriptedProvider::new(
            "claude-code",
            vec![
                Step::Event(ChatEvent::SessionStarted {
                    session_id: "s-1".into(),
                }),
                Step::thinking("Looking."),
                Step::text("Hello"),
                Step::text(" there."),
                Step::Event(ChatEvent::Usage {
                    input_tokens: 5,
                    output_tokens: 2,
                    cost_usd: Some(0.01),
                }),
            ],
        );
        let source =
            ScriptedSource::new(statuses(&["claude-code"])).with_provider(provider.clone());
        let mut controller = controller(source);
        let (session, _) = session();
        send(&mut controller, &session, "  Say hello  ");
        assert!(controller.is_busy());
        assert!(controller.settle(WAIT));

        let answer = controller.conversation().messages().last().unwrap();
        assert_eq!(answer.state, AnswerState::Finished(StopReason::EndTurn));
        assert_eq!(answer.text(), "Hello there.");
        assert_eq!(answer.parts[0], Part::Thinking("Looking.".into()));
        assert_eq!(answer.usage.unwrap().cost_usd, Some(0.01));
        assert_eq!(
            controller.conversation().session_for("claude-code"),
            Some("s-1")
        );

        let request = &provider.requests()[0];
        assert_eq!(request.messages.len(), 1);
        assert_eq!(request.messages[0].text, "Say hello");
        assert_eq!(request.system_prompt.as_deref(), Some("guide"));
        assert_eq!(request.session_id, None);
        assert_eq!(request.model, None);
        assert_eq!(
            request.mcp,
            Some(McpEndpoint::new(MCP_SERVER_NAME, "http://127.0.0.1:1/mcp"))
        );
        assert!(request.tools.is_some());

        // The next turn continues the session and carries the history.
        send(&mut controller, &session, "Again");
        assert!(controller.settle(WAIT));
        let request = &provider.requests()[1];
        assert_eq!(request.session_id.as_deref(), Some("s-1"));
        let roles: Vec<Role> = request.messages.iter().map(|m| m.role).collect();
        assert_eq!(roles, vec![Role::User, Role::Assistant, Role::User]);
    }

    #[test]
    fn one_turn_at_a_time() {
        let provider = ScriptedProvider::new("anthropic", vec![Step::WaitForStop]);
        let source = ScriptedSource::new(statuses(&["anthropic"])).with_provider(provider);
        let mut controller = controller(source);
        let (session, _) = session();
        send(&mut controller, &session, "first");
        assert_eq!(
            controller.send("second", Vec::new(), String::new(), &tools(&session), None),
            Err(SendError::Busy)
        );
        controller.stop();
        assert!(controller.settle(WAIT));
    }

    #[test]
    fn stop_ends_the_answer_at_once_and_cancels_the_provider() {
        let provider = ScriptedProvider::new(
            "anthropic",
            vec![
                Step::text("Working"),
                Step::Event(ChatEvent::ToolCallStarted {
                    id: "t".into(),
                    name: "screenshot".into(),
                    input: json!({}),
                }),
                Step::WaitForStop,
            ],
        );
        let source = ScriptedSource::new(statuses(&["anthropic"])).with_provider(provider.clone());
        let mut controller = controller(source);
        let (session, _) = session();
        send(&mut controller, &session, "go");
        wait_until(&mut controller, |c| {
            c.conversation()
                .messages()
                .last()
                .unwrap()
                .tool_calls()
                .count()
                == 1
        });

        controller.stop();
        let answer = controller.conversation().messages().last().unwrap();
        assert_eq!(answer.state, AnswerState::Finished(StopReason::Cancelled));
        assert_eq!(
            answer.tool_calls().next().unwrap().state,
            ToolState::Interrupted
        );
        assert!(controller.is_stopping());
        assert!(controller.settle(WAIT));
        assert!(provider.was_stopped());
        assert!(!controller.is_busy());
        // The late Finished event did not reopen or change the answer.
        let answer = controller.conversation().messages().last().unwrap();
        assert_eq!(answer.text(), "Working");
    }

    #[test]
    fn dropping_the_controller_cancels_the_turn() {
        let provider = ScriptedProvider::new("anthropic", vec![Step::WaitForStop]);
        let source = ScriptedSource::new(statuses(&["anthropic"])).with_provider(provider.clone());
        let mut controller = controller(source);
        let (session, _) = session();
        send(&mut controller, &session, "go");
        wait_until(&mut controller, |_| !provider.requests().is_empty());
        drop(controller);
        assert!(provider.was_stopped());
    }

    #[test]
    fn an_api_tool_call_changes_the_document_and_is_reported() {
        let (session, layer) = session();
        let provider = ScriptedProvider::new(
            "anthropic",
            vec![
                Step::call(
                    "c1",
                    "apply_edits",
                    json!({ "operations": [{ "op": "update", "id": layer, "set": { "x": 77 } }] }),
                ),
                Step::text("Moved it."),
            ],
        );
        let source = ScriptedSource::new(statuses(&["anthropic"])).with_provider(provider);
        let mut controller = controller(source);
        let revision = session.revision();
        send(&mut controller, &session, "move it");
        let mut changed = false;
        let deadline = std::time::Instant::now() + WAIT;
        while controller.is_busy() || !changed {
            changed |= controller.poll().document_changed;
            assert!(std::time::Instant::now() < deadline, "timed out");
            std::thread::sleep(Duration::from_millis(2));
        }
        assert!(session.revision() > revision);
        let answer = controller.conversation().messages().last().unwrap();
        let call = answer.tool_calls().next().unwrap();
        assert_eq!(call.state, ToolState::Succeeded);
        assert_eq!(answer.text(), "Moved it.");
        // Nothing more changed since.
        assert!(!controller.poll().document_changed);
    }

    #[test]
    fn errors_from_the_provider_and_the_registry_reach_the_conversation() {
        let provider = ScriptedProvider::new(
            "claude-code",
            vec![Step::Event(ChatEvent::Error {
                message: "not signed in: run claude".into(),
                kind: ErrorKind::NotSignedIn,
            })],
        );
        let source =
            ScriptedSource::new(statuses(&["claude-code", "anthropic"])).with_provider(provider);
        let mut controller = controller(source);
        let (session, _) = session();
        send(&mut controller, &session, "hi");
        assert!(controller.settle(WAIT));
        let answer = controller.conversation().messages().last().unwrap();
        assert_eq!(answer.errors().next().unwrap().kind, ErrorKind::NotSignedIn);
        assert_eq!(answer.state, AnswerState::Finished(StopReason::Error));

        // Anthropic is ready but has no provider to build: the registry's error shows.
        controller.select_provider("anthropic");
        send(&mut controller, &session, "hi");
        assert!(controller.settle(WAIT));
        let answer = controller.conversation().messages().last().unwrap();
        let error = answer.errors().next().unwrap();
        assert_eq!(error.kind, ErrorKind::Other);
        assert!(error.message.contains("anthropic"), "{}", error.message);
    }

    #[test]
    fn retry_sends_the_last_message_again() {
        let provider = ScriptedProvider::new("anthropic", vec![Step::text("ok")]);
        let source = ScriptedSource::new(statuses(&["anthropic"])).with_provider(provider.clone());
        let mut controller = controller(source);
        let (session, _) = session();
        send(&mut controller, &session, "once");
        assert!(controller.settle(WAIT));
        controller
            .retry(String::new(), &tools(&session), None)
            .unwrap();
        assert!(controller.settle(WAIT));
        assert_eq!(controller.conversation().messages().len(), 2);
        assert_eq!(provider.requests().len(), 2);
        assert_eq!(provider.requests()[1].messages.len(), 1);
    }

    #[test]
    fn new_conversation_forgets_everything() {
        let provider = ScriptedProvider::new("anthropic", vec![Step::text("ok")]);
        let source = ScriptedSource::new(statuses(&["anthropic"])).with_provider(provider);
        let mut controller = controller(source);
        let (session, _) = session();
        send(&mut controller, &session, "once");
        assert!(controller.settle(WAIT));
        controller.new_conversation();
        assert!(controller.conversation().is_empty());
    }

    #[test]
    fn choosing_a_provider_and_model_updates_and_saves_the_settings() {
        let dir = std::env::temp_dir().join(format!("moshionly-chat-{}", std::process::id()));
        let file = dir.join("ai-settings.json");
        let source = ScriptedSource::new(statuses(&["claude-code", "anthropic"]))
            .with_provider(ScriptedProvider::new("claude-code", Vec::new()))
            .with_provider(ScriptedProvider::new("anthropic", Vec::new()));
        let registry =
            ProviderRegistry::new(AiSettings::default(), Arc::new(MemoryKeyStore::new()));
        let mut controller = Controller::new(registry, Arc::new(source), Some(file.clone()));
        controller.ensure_checked();
        assert!(controller.settle(WAIT));
        assert_eq!(controller.selected().unwrap().info.id, "claude-code");

        controller.select_provider("anthropic");
        controller.select_model(Some("claude-sonnet-5-5".into()));
        assert_eq!(controller.selected().unwrap().info.id, "anthropic");
        let saved = AiSettings::load_from(&file).unwrap();
        assert_eq!(saved.default_provider(), Some("anthropic"));
        assert_eq!(
            saved.provider("anthropic").model(),
            Some("claude-sonnet-5-5")
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_secret_in_an_address_is_refused() {
        let mut controller = controller(ScriptedSource::new(statuses(&[])));
        let accepted = controller.change_settings(|settings| {
            settings.provider_mut("custom").base_url =
                Some("https://user:hunter2@example.com/v1".into());
        });
        assert!(!accepted);
        assert_eq!(controller.settings().provider("custom").base_url, None);
        assert!(controller.settings_problem().unwrap().contains("password"));
    }

    #[test]
    fn keys_are_stored_and_removed_without_coming_back() {
        let keys = Arc::new(MemoryKeyStore::new());
        let registry = ProviderRegistry::new(AiSettings::default(), keys.clone());
        let source = ScriptedSource::new(vec![
            status("anthropic", ReadyState::MissingKey, "Add a key.").unwrap(),
        ]);
        let mut controller = Controller::new(registry, Arc::new(source), None);
        controller.ensure_checked();
        assert!(controller.settle(WAIT));
        assert!(!controller.status("anthropic").unwrap().key_stored);

        controller.save_key("anthropic", ApiKey::new("sk-ant-test-0123456789abcdef"));
        assert!(controller.settle(WAIT));
        assert_eq!(controller.key_note("anthropic"), Some(&KeyNote::Saved));
        use moshionly_ai::KeyStore as _;
        assert_eq!(
            keys.get("anthropic").unwrap().unwrap().expose(),
            "sk-ant-test-0123456789abcdef"
        );
        wait_until(&mut controller, |c| {
            c.status("anthropic").unwrap().key_stored
        });

        controller.forget_key("anthropic");
        assert!(controller.settle(WAIT));
        assert_eq!(controller.key_note("anthropic"), Some(&KeyNote::Removed));
        assert!(keys.get("anthropic").unwrap().is_none());

        controller.save_key("claude-code", ApiKey::new("sk-nope-0123456789abcdef"));
        assert!(controller.settle(WAIT));
        assert!(matches!(
            controller.key_note("claude-code"),
            Some(KeyNote::Failed(_))
        ));
    }

    #[test]
    fn a_provider_turned_off_during_a_check_stays_off() {
        let source = ScriptedSource::new(statuses(&["claude-code", "codex"]))
            .with_provider(ScriptedProvider::new("claude-code", Vec::new()))
            .with_provider(ScriptedProvider::new("codex", Vec::new()));
        let mut controller = controller(source.clone());
        assert_eq!(controller.selected().unwrap().info.id, "claude-code");

        // Every provider is being checked when the person turns one off.
        source.hold_checks();
        controller.refresh_statuses();
        controller.change_settings(|settings| {
            settings.provider_mut("claude-code").enabled = false;
        });
        controller.refresh_status("claude-code");
        wait_until(&mut controller, |c| {
            c.selected().is_some_and(|s| s.info.id == "codex")
        });

        // The check that started before the switch was turned lands last.
        source.release_checks();
        assert!(controller.settle(WAIT));
        let status = controller.status("claude-code").unwrap();
        assert!(!status.enabled, "shown as off");
        assert!(!status.is_usable(), "not offered in the picker");
        assert_eq!(controller.selected().unwrap().info.id, "codex");
    }

    #[test]
    fn a_check_that_started_before_a_key_was_saved_does_not_hide_it() {
        let registry =
            ProviderRegistry::new(AiSettings::default(), Arc::new(MemoryKeyStore::new()));
        let source = ScriptedSource::new(vec![
            status("anthropic", ReadyState::MissingKey, "Add a key.").unwrap(),
        ]);
        let mut controller = Controller::new(registry, Arc::new(source.clone()), None);
        controller.ensure_checked();
        assert!(controller.settle(WAIT));

        source.hold_checks();
        controller.refresh_statuses();
        controller.save_key("anthropic", ApiKey::new("sk-ant-test-0123456789abcdef"));
        wait_until(&mut controller, |c| {
            c.status("anthropic").unwrap().key_stored
        });
        source.release_checks();
        assert!(controller.settle(WAIT));
        assert!(controller.status("anthropic").unwrap().key_stored);
    }

    #[test]
    fn models_listed_for_an_old_address_do_not_replace_the_new_ones() {
        let old_server = ScriptedProvider::new("ollama", Vec::new())
            .with_models(vec![ModelInfo::new("old", "Old server's model")]);
        old_server.hold_models();
        let source = ScriptedSource::new(statuses(&["ollama"])).with_provider(old_server.clone());
        let registry =
            ProviderRegistry::new(AiSettings::default(), Arc::new(MemoryKeyStore::new()));
        let mut controller = Controller::new(registry, Arc::new(source.clone()), None);
        controller.ensure_checked();
        wait_until(&mut controller, |_| old_server.model_listings() == 1);

        // The address is corrected while the old one is still being asked.
        let new_models = vec![ModelInfo::new("new", "New server's model")];
        source.set_provider(
            ScriptedProvider::new("ollama", Vec::new()).with_models(new_models.clone()),
        );
        assert!(controller.change_settings(|settings| {
            settings.provider_mut("ollama").base_url = Some("http://10.0.0.2:11434/v1".into());
        }));
        wait_until(&mut controller, |c| {
            c.models("ollama") == Some(&ModelList::Loaded(new_models.clone()))
        });

        // The old server answers last.
        old_server.release_models();
        let deadline = std::time::Instant::now() + WAIT;
        while !controller.poll().updated {
            assert!(std::time::Instant::now() < deadline, "timed out");
            std::thread::sleep(Duration::from_millis(2));
        }
        assert_eq!(
            controller.models("ollama"),
            Some(&ModelList::Loaded(new_models))
        );
    }

    #[test]
    fn sentences_start_with_a_capital_and_end_with_a_stop() {
        assert_eq!(sentence(" no key is set "), "No key is set.");
        assert_eq!(sentence("Done!"), "Done!");
        assert_eq!(sentence(""), "");
    }
}
