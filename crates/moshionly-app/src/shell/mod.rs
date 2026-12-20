//! The shell: the window's layout and everything in it.
//!
//! [`Shell`] owns the editor window: the [`Editor`] with the open document,
//! the pictures of its artboards, the panel sizes, the theme choice, which
//! tab the right panel shows (Design, Animate or Vibe, the chat), toasts.
//! [`Shell::show`] draws the whole window once per frame and returns the
//! commands it could not carry out itself.

mod actions_panel;
mod arrange_commands;
mod autosave;
mod canvas_menu;
mod canvas_panel;
mod chat_panel;
mod component_commands;
mod connect;
mod edit_commands;
mod export_dialog;
mod files;
mod inspector;
mod layers_panel;
pub mod layout;
mod missing_fonts;
mod opacity_commands;
mod parts;
mod projects;
mod shortcuts_panel;
mod svg_import;
mod tool_bar;
mod top_bar;

use std::collections::{HashSet, VecDeque};
use std::time::{Duration, Instant};

use egui::{Context, CursorIcon, Pos2, Rect, Ui, ViewportCommand, pos2};
use moshionly_agent::{Session, SessionHandle, Tools};
use moshionly_core::{Document, NodeId, build};
use moshionly_export::media::{MediaTools, SoundDecoder};
use moshionly_render::{FontLibrary, Renderer};

use self::files::PathPrompt;
pub use self::{
    actions_panel::ActionsPanel,
    connect::{AgentLight, IMPORT_WINDOW, MAX_IMPORT_BYTES_PER_WINDOW, MAX_IMPORTS_PER_WINDOW},
    files::{Answer, FileAction, carry_on},
    inspector::{InspectorState, InspectorTab},
    layers_panel::LayersTab,
    layout::{
        CANVAS_MIN, LayoutStyle, PANEL_GAP, PanelLimits, PanelSizes, SIDE_PANEL_MIN_HEIGHT,
        ShellLayout,
    },
    shortcuts_panel::{ShortcutsPanel, shortcut_entries},
    tool_bar::{Tool, ToolGroup},
};
use self::{
    actions_panel::{ActionsView, Chosen},
    canvas_menu::CanvasMenu,
    canvas_panel::CanvasDrag,
    inspector::PanelTab,
    parts::{Edge, edge_line},
    top_bar::TopBar,
};
use crate::host::HostWork;
use crate::{
    audio::{AudioOut, Soundtrack},
    canvas::{CanvasRenderer, Quality},
    commands::{CommandId, CommandRegistry, Keyboard},
    connect::AgentServer,
    dialogs::{Dialogs, NoDialogs, is_image, is_media, is_project, is_svg},
    editor::{
        Editor,
        actions::{ActionError, targets_of, with_emptied_folders},
        clips::{ClipDrag, clip_key, clip_of},
        guides::GuideRef,
        pen::Pen,
        playback::{Playback, step_frames},
        text::TextEditing,
        timeline::{SOUND_GROUP, is_folder, timeline_groups},
        tree::TreeState,
    },
    key::Key,
    settings::Settings,
    theme::{self, Theme, ThemeMode},
    timeline::{BarCommand, Timeline, TimelineEvent, TimelineLayout, TimelineState},
    viewport::{Camera, Measurement},
    widgets::{Grow, Toast, Toasts, splitter},
};

/// The command a context menu entry of the timeline's bars is, for those
/// that are commands of the app (copying and pasting); the others work on
/// the selected actions only.
fn bar_command_id(command: BarCommand) -> Option<CommandId> {
    match command {
        BarCommand::CopyActions => Some(CommandId::CopyActions),
        BarCommand::PasteActions => Some(CommandId::PasteActions),
        BarCommand::CopyEasing => Some(CommandId::CopyEasing),
        BarCommand::PasteEasing => Some(CommandId::PasteEasing),
        BarCommand::Duplicate
        | BarCommand::Delete
        | BarCommand::Group
        | BarCommand::Ungroup
        | BarCommand::Stagger => None,
    }
}

/// The editor window.
pub struct Shell {
    settings: Settings,
    commands: CommandRegistry,
    inspector: InspectorState,
    toasts: Toasts,
    /// The Actions panel, which opens above the tool bar.
    actions: ActionsPanel,
    /// The list of keyboard shortcuts (Help), which opens over the window.
    shortcuts: ShortcutsPanel,
    /// The playhead tied to the clock while playing.
    playback: Playback,
    /// The scene's sound, played in step with the playhead.
    soundtrack: Soundtrack,
    /// Where playback put the playhead in the last frame, to notice it
    /// being moved by something else while playing.
    shown_playhead: f64,
    /// The installed `ffmpeg` video and sound are read with; `None`
    /// without it, and then media cannot be imported.
    media: Option<MediaTools>,
    /// The window's clock, in seconds, as of this frame.
    now: f64,
    /// How sharp the canvas is drawn while playing.
    quality: Quality,
    looping: bool,
    snapping: bool,
    timeline: TimelineState,
    camera: Camera,
    /// The canvas rectangle of the last frame; `None` before the first one.
    canvas: Option<Rect>,
    /// The part of the canvas not covered by panels, for zoom to fit.
    clear: Option<Rect>,
    /// Panel sizes or the layout changed and should be written out. A
    /// resize sets it once, when it ends.
    settings_changed: bool,
    /// A path to type because the file dialog could not open.
    path_prompt: Option<PathPrompt>,
    /// The camera has been fitted to the document since it was opened.
    fitted: bool,
    /// Set when the top bar also works as the window's title bar: the
    /// room to leave at its left edge for the window's buttons (none when
    /// the system's title bar holds them).
    title_inset: Option<f32>,
    /// A field or the Actions panel had the keyboard at the end of the last
    /// frame. egui drops a field's focus as soon as Escape arrives, so on
    /// that frame this is what says the Escape cancelled typing.
    typed_last_frame: bool,
    /// Whether a menu, the Actions panel, a dialog or a drag was open as this
    /// frame began. Escape closes such a thing in the frame it is pressed,
    /// so by the time the chat is drawn it may already be gone: the chat
    /// asks this as well, so the same Escape does not also stop the AI.
    overlay_at_frame_start: bool,
    /// The open document and the editor's state around it.
    editor: Editor,
    /// The primitive shape last chosen, shown on the shape button while
    /// some other tool is active. Rectangle until one is chosen.
    shape: Tool,
    /// The scene tool or the frame tool, whichever was chosen last, shown on
    /// the scene button while some other tool is active. The scene until
    /// the frame is chosen.
    scene_tool: Tool,
    /// The pictures of the artboards.
    pictures: CanvasRenderer,
    /// Which rows of the layer list are open.
    tree: TreeState,
    /// What is typed into the layer search.
    layer_query: String,
    /// The selection as of the last frame, to notice changes.
    shown_selection: Vec<NodeId>,
    /// The selected actions as of the last frame, to notice changes.
    shown_actions: Vec<NodeId>,
    /// Whether the actions were touched after the layers (a bar or a
    /// folder clicked, an action chosen or pasted) and not the other way
    /// round: Copy and Cut take what was touched last.
    actions_touched_last: bool,
    /// A click on the timeline chose actions since the last frame, so the
    /// layers it selected with them are not a touch of the layers.
    timeline_picked: bool,
    /// The actions and the videos last picked together on the timeline:
    /// while those actions stay selected, those videos' clips show as
    /// selected with them.
    picked_clips: (Vec<NodeId>, Vec<NodeId>),
    /// Scroll the layer list to this row on the next frame.
    reveal_row: Option<NodeId>,
    /// The layer row being renamed, with the name typed so far.
    renaming: Option<(NodeId, String)>,
    /// The layers whose rows are being dragged in the list.
    list_drag: Option<Vec<NodeId>>,
    /// What the layers panel lists.
    layers_tab: LayersTab,
    /// The main component whose row is being dragged to the canvas.
    component_drag: Option<NodeId>,
    /// The timeline groups whose rows are folded away.
    collapsed_groups: HashSet<NodeId>,
    /// A drag on the timeline holds an undo step open.
    timeline_edit: bool,
    /// Where the parts of the timeline were drawn in the last frame.
    timeline_layout: Option<TimelineLayout>,
    /// The drag in progress on the canvas.
    drag: Option<CanvasDrag>,
    /// Snapping guides to draw while dragging.
    guides: Vec<[Pos2; 2]>,
    /// Whether the guide lines are drawn, and snapped to. Not remembered:
    /// guides that were hidden last time would look lost.
    show_guides: bool,
    /// Guides cannot be moved, removed or added while this is on.
    lock_guides: bool,
    /// The guide that was clicked, which Delete removes.
    selected_guide: Option<GuideRef>,
    /// The guides the canvas was given in the last frame, in the order its
    /// events number them.
    guide_refs: Vec<GuideRef>,
    /// The distances shown while a guide is dragged.
    guide_measurements: Vec<Measurement>,
    /// The world position under the pointer, while it is over the canvas.
    pointer: Option<Pos2>,
    /// A path being drawn with the pen.
    pen: Option<Pen>,
    /// Text being edited on the canvas.
    text_edit: Option<TextEditing>,
    /// How files are chosen.
    dialogs: Box<dyn Dialogs>,
    /// The last layers, actions or easing copied in this window, for a
    /// paste chosen from a menu (a paste by keyboard brings the system
    /// clipboard's text).
    clipboard: Option<String>,
    /// What `clipboard` holds.
    clipboard_kind: Option<crate::editor::clipboard::Kind>,
    /// An action waiting for an answer about unsaved changes.
    pending: Option<FileAction>,
    /// The window may close: the person said so.
    closing: bool,
    /// The AI chat shown under the Vibe tab, once the app set one.
    chat: Option<Box<crate::chat::Chat>>,
    /// The agent tools over the open document, for the chat. The MCP
    /// server has tools of its own, whose work stops with the server.
    tools: Tools,
    /// The exports and screenshots `tools` do, stopped when the app quits.
    own_work: HostWork,
    /// The MCP server agents connect to.
    server: AgentServer,
    /// The port to serve agents on, once the app asked for a server.
    agent_port: Option<u16>,
    /// The "Connect an agent" dialog is open.
    connect_open: bool,
    /// When the designs sent from Figma in the last minute were added, and
    /// how many bytes each was.
    recent_imports: VecDeque<(Instant, usize)>,
    /// SVG files and pasted code being read on other threads.
    svg_jobs: Vec<svg_import::SvgJob>,
    /// The Export dialog, while it is open.
    export: Option<export_dialog::ExportDialog>,
    /// The Replace fonts dialog, while it is open.
    replace_fonts: Option<missing_fonts::ReplaceFonts>,
    /// The missing fonts the notice over the canvas was hidden for: it
    /// shows again when the fonts that are missing are others.
    fonts_notice_hidden: Vec<String>,
    /// Home, the page with the person's projects.
    home: projects::HomeState,
    /// Autosave's recovery copy, and work offered back after a crash.
    autosave: autosave::Autosave,
    /// The project's name being changed in the top bar.
    project_rename: Option<crate::widgets::NameEdit>,
    /// The scene whose name is being changed on the canvas.
    scene_rename: Option<(NodeId, crate::widgets::NameEdit)>,
    /// The right-click menu of the canvas, while it is open.
    canvas_menu: Option<CanvasMenu>,
    /// A press closed the canvas menu: the canvas ignores that press until
    /// the button is let go.
    menu_swallow: bool,
    /// Where "Paste here" chosen from the canvas menu pastes: a point on
    /// the canvas.
    paste_at: Option<Pos2>,
    /// The commands turned off because a copy of a component is gone into
    /// (see [`component_commands::disable_inside_a_copy`]), which are turned
    /// on again before the next frame works out which can run.
    held_off_in_a_copy: Vec<CommandId>,
    /// The number key that set an opacity last, and when: a second one
    /// right after it is the second digit of the same percentage.
    opacity_key: Option<(u8, f64)>,
    /// The panels, the timeline and the tool bar are hidden, so that the
    /// canvas has the window (⌘\). Not remembered: a window that opens with
    /// no panels would look broken.
    interface_hidden: bool,
}

/// What [`Shell::show`] hands back to the app.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ShellOutput {
    /// Commands the user asked for that the shell does not carry out itself:
    /// exporting and the like.
    pub commands: Vec<CommandId>,
    /// The person agreed to close the window: close it.
    pub close_window: bool,
}

/// What the right panel did in a frame.
#[derive(Debug, Default)]
struct RightPanel {
    /// What the inspector did, when it was drawn.
    inspected: inspector::InspectorOutput,
    /// What the chat did, when it was drawn instead.
    chat: Option<chat_panel::ChatFrame>,
}

/// How long quitting waits for work in the background to clean up after
/// it was cancelled.
const QUIT_PATIENCE: Duration = Duration::from_secs(2);

/// A new document: one empty 1080 by 1080 artboard named "Scene 1".
pub fn new_document() -> Document {
    let mut document = Document::new("Untitled");
    if let Ok((_, edits)) = build::add_artboard(&document, "Scene 1", 1080.0, 1080.0) {
        // A fresh document always takes a first artboard.
        let _ = document.apply(&edits);
    }
    document
}

/// A session on a new document with nothing in it worth saving yet: it
/// counts as unsaved only once something changes.
pub fn untitled_session() -> SessionHandle {
    let mut session = Session::new(new_document());
    session.mark_clean();
    SessionHandle::new(session)
}

impl Shell {
    /// A shell on `session`, drawing with the bundled and installed fonts
    /// on worker threads.
    ///
    /// Video and sound are read with the installed `ffmpeg`, when there is
    /// one; sound plays through [`set_audio`](Self::set_audio)'s output.
    pub fn new(settings: Settings, session: SessionHandle) -> Self {
        let media = MediaTools::locate();
        let renderer = Renderer::new(
            FontLibrary::with_system_fonts(),
            crate::media::asset_loader(None, media.as_ref()),
        );
        let pictures = CanvasRenderer::new(renderer.clone());
        let mut shell = Self::build(settings, session, renderer, pictures);
        shell.set_media(media);
        shell
    }

    /// A shell on `session` that draws with `renderer` and renders the
    /// canvas on the calling thread, so that every frame shows finished
    /// pictures. For tests and screenshots: the bundled fonts look the same
    /// on every machine. It reads no video or sound files until
    /// [`set_media`](Self::set_media) says how, and plays no sound.
    pub fn headless(settings: Settings, session: SessionHandle, renderer: Renderer) -> Self {
        let pictures = CanvasRenderer::inline(renderer.clone());
        Self::build(settings, session, renderer, pictures)
    }

    /// A shell on a new, untitled document.
    pub fn untitled(settings: Settings) -> Self {
        Self::new(settings, untitled_session())
    }

    fn build(
        settings: Settings,
        session: SessionHandle,
        renderer: Renderer,
        pictures: CanvasRenderer,
    ) -> Self {
        let own_work = HostWork::new();
        let tools = Tools::new(
            session.clone(),
            crate::host::stoppable_app_host(&renderer, &own_work),
        );
        let mut commands = CommandRegistry::new();
        // Shown while media cannot be imported.
        commands.set_disabled_reason(
            CommandId::ImportMedia,
            Some(crate::media::FFMPEG_NEEDED.to_owned()),
        );
        edit_commands::explain_edit_commands(&mut commands);
        component_commands::explain_component_commands(&mut commands);
        arrange_commands::explain_arrange_commands(&mut commands);
        opacity_commands::explain_opacity_commands(&mut commands);
        commands.set_disabled_reason(
            CommandId::ReplaceFonts,
            Some("No fonts are missing from this project.".to_owned()),
        );
        // Shown while no work from an earlier run waits for an answer.
        commands.set_disabled_reason(
            CommandId::RecoverUnsaved,
            Some("No unsaved changes are waiting from an earlier run.".to_owned()),
        );
        let home = projects::HomeState::new(renderer.fonts().clone());
        let mut inspector = InspectorState::default();
        inspector.set_recent_fonts(settings.recent_fonts.clone());
        Self {
            settings,
            commands,
            inspector,
            toasts: Toasts::default(),
            actions: ActionsPanel::default(),
            shortcuts: ShortcutsPanel::default(),
            playback: Playback::new(),
            soundtrack: Soundtrack::default(),
            shown_playhead: 0.0,
            media: None,
            now: 0.0,
            quality: Quality::new(),
            looping: true,
            snapping: true,
            timeline: TimelineState::default(),
            camera: Camera::default(),
            canvas: None,
            clear: None,
            settings_changed: false,
            path_prompt: None,
            fitted: false,
            title_inset: None,
            typed_last_frame: false,
            overlay_at_frame_start: false,
            editor: Editor::new(session, renderer),
            shape: Tool::Rectangle,
            scene_tool: Tool::Artboard,
            pictures,
            tree: TreeState::default(),
            layer_query: String::new(),
            shown_selection: Vec::new(),
            shown_actions: Vec::new(),
            actions_touched_last: false,
            timeline_picked: false,
            picked_clips: (Vec::new(), Vec::new()),
            reveal_row: None,
            renaming: None,
            list_drag: None,
            layers_tab: LayersTab::default(),
            component_drag: None,
            collapsed_groups: HashSet::new(),
            timeline_edit: false,
            timeline_layout: None,
            drag: None,
            guides: Vec::new(),
            show_guides: true,
            lock_guides: false,
            selected_guide: None,
            guide_refs: Vec::new(),
            guide_measurements: Vec::new(),
            pointer: None,
            pen: None,
            text_edit: None,
            dialogs: Box::new(NoDialogs),
            clipboard: None,
            clipboard_kind: None,
            pending: None,
            closing: false,
            chat: None,
            tools,
            own_work,
            server: AgentServer::off(),
            agent_port: None,
            connect_open: false,
            recent_imports: VecDeque::new(),
            svg_jobs: Vec::new(),
            export: None,
            replace_fonts: None,
            fonts_notice_hidden: Vec::new(),
            home,
            autosave: autosave::Autosave::new(),
            project_rename: None,
            scene_rename: None,
            canvas_menu: None,
            menu_swallow: false,
            paste_at: None,
            held_off_in_a_copy: Vec::new(),
            opacity_key: None,
            interface_hidden: false,
        }
    }

    /// Stops what runs in the background before the app quits: a running
    /// export, and the work agents asked for, are cancelled and get a
    /// moment to clean up, so no half-written file is left behind. The app
    /// calls this as it exits.
    pub fn prepare_to_quit(&mut self) {
        self.pause();
        // The chat's exports stop while the rest shuts down.
        self.own_work.cancel();
        // Closing the dialog cancels its export and waits for it to stop.
        self.export = None;
        self.shut_down_agent_server();
        self.own_work.wait(QUIT_PATIENCE);
        self.finish_autosave(QUIT_PATIENCE);
        self.leave_project(None);
    }

    /// Tells the shell that its top bar works as the window's title bar:
    /// dragging its empty space moves the window and a double-click there
    /// maximises or restores it. The bar leaves `inset` points free at its
    /// left edge for the window's own buttons, as on macOS with a
    /// full-size content view; elsewhere the inset is 0.
    pub fn use_top_bar_as_title_bar(&mut self, inset: f32) {
        self.title_inset = Some(inset);
    }

    /// Says how files are chosen: the app gives the operating system's
    /// dialogs; until then every dialog is cancelled.
    pub fn set_dialogs(&mut self, dialogs: Box<dyn Dialogs>) {
        self.dialogs = dialogs;
    }

    /// Reads video and sound with `tools` from now on, or with nothing:
    /// without them media cannot be imported and the scene plays without
    /// sound. [`new`](Self::new) finds the installed `ffmpeg` itself;
    /// [`headless`](Self::headless) starts without. Video frames come from
    /// the renderer's own provider, which this does not change.
    pub fn set_media(&mut self, tools: Option<MediaTools>) {
        let decoder = tools
            .as_ref()
            .map(|tools| std::sync::Arc::new(SoundDecoder::new(tools.clone())));
        self.soundtrack.set_decoder(decoder);
        // A clip's end stops where its file does, once its length is read.
        let probe = tools.as_ref().map(|tools| {
            std::sync::Arc::new(crate::media::FfmpegProbe::with_tools(tools.clone()))
                as std::sync::Arc<dyn moshionly_agent::MediaProbe>
        });
        self.editor.set_media_probe(probe);
        self.media = tools;
    }

    /// The installed `ffmpeg` video and sound are read with, if any.
    pub fn media_tools(&self) -> Option<&MediaTools> {
        self.media.as_ref()
    }

    /// Says where sound goes: the app gives the computer's speakers;
    /// until then nothing is heard.
    pub fn set_audio(&mut self, out: Box<dyn AudioOut>) {
        let playhead = self.editor.playhead();
        self.soundtrack.set_output(out, playhead);
    }

    /// Whether text is being edited on the canvas.
    pub fn is_editing_text(&self) -> bool {
        self.text_edit.is_some()
    }

    /// The name of the open project: the document's name, or its file's.
    pub fn project_name(&self) -> String {
        let name = self.editor.document().name.trim();
        if !name.is_empty() {
            return name.to_owned();
        }
        self.editor
            .session()
            .path()
            .and_then(|path| path.file_stem().map(|s| s.to_string_lossy().into_owned()))
            .unwrap_or_else(|| "Untitled".to_owned())
    }

    /// The editor: the open document and the state around it.
    pub fn editor(&self) -> &Editor {
        &self.editor
    }

    /// The editor, to change the selection or the document.
    pub fn editor_mut(&mut self) -> &mut Editor {
        &mut self.editor
    }

    /// The pictures of the artboards.
    pub fn pictures(&self) -> &CanvasRenderer {
        &self.pictures
    }

    /// The active tool.
    pub fn tool(&self) -> Tool {
        self.editor.tool
    }

    /// What the tool bar's shapes tile shows: the active tool when it is
    /// one of the shapes, otherwise the shape chosen last.
    pub fn shape_tool(&self) -> Tool {
        ToolGroup::SHAPES.shown(self.editor.tool, self.shape)
    }

    /// What the tool bar's scene tile shows: the active tool when it is the
    /// scene or the frame tool, otherwise the one chosen last.
    pub fn scene_tile_tool(&self) -> Tool {
        ToolGroup::SCENES.shown(self.editor.tool, self.scene_tool)
    }

    /// The canvas camera.
    pub fn camera_mut(&mut self) -> &mut Camera {
        &mut self.camera
    }

    /// The canvas camera.
    pub fn camera(&self) -> &Camera {
        &self.camera
    }

    /// The canvas rectangle of the last frame.
    pub fn canvas_rect(&self) -> Option<Rect> {
        self.canvas
    }

    /// Where the parts of the timeline were drawn in the last frame.
    pub fn timeline_layout(&self) -> Option<TimelineLayout> {
        self.timeline_layout
    }

    /// Whether the animation is playing.
    pub fn is_playing(&self) -> bool {
        self.playback.is_playing()
    }

    /// The settings as they are now, for saving.
    pub fn settings(&self) -> &Settings {
        &self.settings
    }

    /// The sizes of the panels. Changing them moves the panels.
    pub fn panels_mut(&mut self) -> &mut PanelSizes {
        &mut self.settings.panels
    }

    /// Whether playback starts over at the end.
    pub fn is_looping(&self) -> bool {
        self.looping
    }

    /// The tab the inspector shows.
    pub fn inspector_tab(&self) -> InspectorTab {
        self.inspector.tab
    }

    /// The inspector's state, for choosing the tab.
    pub fn inspector_mut(&mut self) -> &mut InspectorState {
        &mut self.inspector
    }

    /// Which commands are enabled.
    pub fn commands_mut(&mut self) -> &mut CommandRegistry {
        &mut self.commands
    }

    /// Whether the guide lines are showing.
    pub fn guides_shown(&self) -> bool {
        self.show_guides
    }

    /// Whether the guides are locked.
    pub fn guides_locked(&self) -> bool {
        self.lock_guides
    }

    /// The guide that was clicked, if one is selected.
    pub fn selected_guide(&self) -> Option<&GuideRef> {
        self.selected_guide.as_ref()
    }

    /// The Actions panel, for opening it from outside.
    pub fn actions_mut(&mut self) -> &mut ActionsPanel {
        &mut self.actions
    }

    /// The Keyboard shortcuts panel, for opening it from outside.
    pub fn shortcuts_mut(&mut self) -> &mut ShortcutsPanel {
        &mut self.shortcuts
    }

    /// What the layers panel lists.
    pub fn layers_tab(&self) -> LayersTab {
        self.layers_tab
    }

    /// Makes the layers panel list the layers or the components.
    pub fn set_layers_tab(&mut self, tab: LayersTab) {
        self.layers_tab = tab;
    }

    /// Shows a short message over the canvas.
    pub fn toast(&mut self, toast: Toast) {
        self.toasts.push(toast);
    }

    /// Draws the whole window. Call once per frame with the window's root
    /// `Ui`; the shell fills the window regardless of that `Ui`'s cursor.
    pub fn show(&mut self, ui: &mut Ui) -> ShellOutput {
        // A project moved to the Trash since the last frame.
        self.finish_trashing();
        self.autosave_tick(ui.ctx());
        if self.home.showing {
            return self.show_home(ui);
        }
        let ctx = ui.ctx().clone();
        let theme = Theme::of(ui);
        let c = &theme.color;
        let window = ctx.content_rect();
        // With the interface hidden only the top bar and the canvas are left.
        let hidden = self.interface_hidden;
        let layout = if hidden {
            ShellLayout::bare(window, &theme.size)
        } else {
            ShellLayout::arrange(
                window,
                &self.settings.panels,
                &theme.size,
                self.settings.layout,
            )
        };
        let floating = self.settings.layout == LayoutStyle::Floating;
        if floating {
            ui.painter().rect_filled(window, 0.0, c.canvas);
        }
        let mut requested: Vec<CommandId> = Vec::new();
        // The name field of a scene that is gone (deleted, or undone away)
        // has nothing to name, and would keep Escape from reaching anyone.
        if self
            .scene_rename
            .as_ref()
            .is_some_and(|(id, _)| !self.editor.document().contains(id))
        {
            self.scene_rename = None;
        }
        // A font the font picker is only showing is put back before anything
        // else this frame can begin an undo step of its own.
        inspector::watch_font_preview(&mut self.inspector, &mut self.editor, &ctx);
        // Escape closes an open menu or the Actions panel, and ends a path or text
        // being edited, before it means anything else.
        let overlay_open = self.overlay_open(&ctx);
        self.overlay_at_frame_start = overlay_open;
        // A press outside the canvas menu closes it, before the canvas
        // sees that press.
        self.close_canvas_menu_on_press(&ctx);

        self.now = ctx.input(|i| i.time);
        self.editor.attach(&ctx);
        self.server.attach(&ctx);
        self.receive_imports(Some(&ctx));
        if self.editor.sync() {
            self.after_document_change();
        }
        if self.editor.take_project_change() {
            // Relative image paths now lead somewhere else.
            self.pictures.clear();
        }
        self.pictures.poll(&ctx);
        if self.playback.is_playing() {
            let times = self.pictures.times();
            self.quality.observe_renders(times.finished(), times.last());
        }
        let animate = self.inspector.tab == InspectorTab::Animate;
        if self.editor.is_animating() && !animate {
            // The Design tab works on layers and does not show actions:
            // leaving the Animate tab lets go of the selected ones.
            self.editor.set_actions([]);
        }
        self.editor.set_animating(animate);
        self.follow_selection();
        self.editor.check_point_edit();
        self.dropped_files(&ctx);
        self.receive_svgs(&ctx);
        self.pen_keys(&ctx);
        self.point_keys(&ctx);

        // The canvas first, so the panels' edges are drawn over it.
        requested.extend(self.canvas_panel(ui, layout.canvas, layout.clear));

        // In full screen the window's buttons are hidden, so the inset goes.
        let fullscreen = ctx.input(|i| i.viewport().fullscreen == Some(true));
        let project_name = self.project_name();
        let recent = self.settings.recent.clone();
        let bar = TopBar {
            project_name: &project_name,
            unsaved: self.editor.has_unsaved_changes(),
            autosaved: self.has_recovery_copy(),
            zoom: self.camera.zoom,
            playing: self.playback.is_playing(),
            commands: &self.commands,
            leading_inset: self.title_inset.filter(|_| !fullscreen).unwrap_or(0.0),
            drags_window: self.title_inset.is_some(),
        };
        let renaming = &mut self.project_rename;
        let top = parts::panel(ui, "top-bar", layout.top_bar, c.surface, |ui| {
            top_bar::top_bar(ui, layout.top_bar, &bar, renaming)
        });
        match top.rename {
            Some(true) => self.apply_project_rename(),
            Some(false) => self.project_rename = None,
            None if top.start_rename => self.start_project_rename(),
            None => {}
        }
        edge_line(ui, layout.top_bar, Edge::Bottom);
        requested.extend(top.commands);
        if top.drag_window {
            ctx.send_viewport_cmd(ViewportCommand::StartDrag);
        }
        if top.toggle_maximized {
            let maximized = ctx.input(|i| i.viewport().maximized == Some(true));
            ctx.send_viewport_cmd(ViewportCommand::Maximized(!maximized));
        }

        if !hidden {
            let reveal = self.reveal_row.take();
            let layers = paint_side(ui, floating, "layers", layout.left, |ui| {
                layers_panel::layers_panel(
                    ui,
                    &mut layers_panel::LayersPanel {
                        editor: &mut self.editor,
                        tree: &mut self.tree,
                        query: &mut self.layer_query,
                        registry: &self.commands,
                        reveal: reveal.as_ref(),
                        renaming: &mut self.renaming,
                        dragging: &mut self.list_drag,
                        tab: &mut self.layers_tab,
                        component_drag: &mut self.component_drag,
                    },
                )
            });
            if !floating {
                edge_line(ui, layout.left, Edge::Right);
            }
            requested.extend(layers.commands);
            if let Some(message) = layers.error {
                self.toasts.push(Toast::error(message));
            }
            if let Some((main, at)) = layers.place {
                self.end_canvas_drag();
                self.end_timeline_drag();
                match at {
                    None => self.place_instance(&main, None),
                    // Let go over the canvas: placed there. Anywhere else, the
                    // drag was taken back.
                    Some(screen) => {
                        if let Some(canvas) = self.canvas.filter(|canvas| canvas.contains(screen)) {
                            let world = self.camera.screen_to_world(canvas, screen);
                            self.place_instance(&main, Some(world));
                        }
                    }
                }
            }
            if let Some(main) = layers.show {
                self.show_main(main);
            }
        }

        // The right panel is not drawn while the interface is hidden: an
        // answer the chat is working on goes on.
        if hidden {
            self.poll_hidden_chat(&ctx);
        } else {
            let canvas_gesture = self.canvas_gesture();
            let right = paint_side(ui, floating, "inspector", layout.right, |ui| {
                self.right_panel(ui, canvas_gesture)
            });
            if !floating {
                edge_line(ui, layout.right, Edge::Left);
            }
            let inspected = right.inspected;
            if let Some(message) = inspected.error {
                self.toasts.push(Toast::error(message));
            }
            if let Some(message) = inspected.info {
                self.toasts.push(Toast::info(message));
            }
            if let Some(family) = &inspected.chose_font
                && self.settings.remember_font(family)
            {
                self.inspector
                    .set_recent_fonts(self.settings.recent_fonts.clone());
                self.settings_changed = true;
            }
            if inspected.replace_image {
                self.replace_image_dialog();
            }
            if let Some(ids) = inspected.replace_media {
                self.replace_media_dialog(&ids);
            }
            requested.extend(inspected.commands);
            match right.chat {
                // The chat was drawn. Its close button goes back to the last
                // Design or Animate tab.
                Some(chat) => {
                    if chat.close {
                        self.show_inspector();
                    }
                    // No file chooser could open: the picture's path is typed
                    // instead, as for the editor's own images.
                    if chat.attach_by_path {
                        self.ask_for_path(files::PathJob::AttachToChat, String::new());
                    }
                }
                // Not showing: an answer in progress goes on.
                None => self.poll_hidden_chat(&ctx),
            }
        }

        self.advance_playback(&ctx);
        if hidden {
            self.timeline_layout = None;
        } else {
            requested.extend(self.timeline_panel(ui, &layout));
            self.splitters(ui, window, &layout);
        }

        // Toasts stack upwards from just above the tool bar, or above the
        // missing fonts notice when that sits there. Messages from the
        // engine name layers by id, for agents; people read names.
        let notice = self.fonts_notice(&ctx, layout.clear);
        let bar = tool_bar::tool_bar_rect(layout.clear, theme);
        let toast_anchor = egui::pos2(
            bar.center().x,
            notice.map_or(bar.top(), |notice| notice.top()) - theme.space.lg,
        );
        let document = self.editor.document();
        self.toasts
            .reword_new(|text| crate::editor::describe::readable(document, text));
        self.toasts.show(&ctx, toast_anchor);

        // Over the canvas and the panels, but not over the top bar.
        let room = Rect::from_min_max(pos2(window.left(), layout.top_bar.bottom()), window.max);
        let chosen = self.actions.show(
            &ctx,
            bar,
            room,
            &ActionsView {
                commands: &self.commands,
                recent: &recent,
                theme_mode: self.settings.theme,
                system_theme_hint: (!theme::system_theme_known(&ctx))
                    .then_some(theme::SYSTEM_THEME_UNKNOWN),
                layout: self.settings.layout,
                rulers: self.settings.view.rulers,
                guides_shown: self.show_guides,
                guides_locked: self.lock_guides,
                looping: self.looping,
            },
        );
        match chosen {
            Some(Chosen::Command(id)) => requested.push(id),
            Some(Chosen::Recent(path)) => self.request(FileAction::Open(Some(path))),
            None => {}
        }
        if self.shortcuts.is_open() {
            self.shortcuts.show(&ctx, &shortcut_entries());
        }
        self.connect_dialog(&ctx);
        self.export_dialog(&ctx);
        self.replace_fonts_dialog(&ctx);
        self.unsaved_prompt(&ctx);
        self.recovery_prompt(&ctx);
        self.path_prompt(&ctx);
        self.nudge(&ctx);
        requested.extend(self.show_canvas_menu(ui));
        let keyboard = self.keyboard(&ctx);
        // An Escape that ended typing in a field is spent on the field.
        let escape_spent = overlay_open || self.typed_last_frame;
        let pressed: Vec<CommandId> = self
            .commands
            .triggered(&ctx, keyboard)
            .into_iter()
            .filter(|id| {
                !(escape_spent && matches!(id, CommandId::Deselect | CommandId::EditPoints))
            })
            .collect();
        // A shortcut works on what the menu works on, which it then no
        // longer needs to offer.
        if !pressed.is_empty() {
            self.canvas_menu = None;
        }
        requested.extend(pressed);
        self.typed_last_frame = !self.keyboard(&ctx).is_editor();
        let mut output = ShellOutput::default();
        for id in requested {
            if !self.run(&ctx, id) {
                output.commands.push(id);
            }
        }
        self.paste_at = None;
        if self.menu_swallow && !ctx.input(|i| i.pointer.any_down()) {
            self.menu_swallow = false;
        }
        self.update_commands();
        // Messages added after the toasts were drawn show on the next frame.
        if self.toasts.has_new() {
            ctx.request_repaint();
        }
        output.close_window = self.closing;
        output
    }

    /// Whether a menu, the Actions panel, a dialog or an edit in progress is open
    /// over the window: Escape belongs to it before it means anything else.
    fn overlay_open(&self, ctx: &Context) -> bool {
        egui::Popup::is_any_open(ctx)
            || self.actions.is_open()
            || self.shortcuts.is_open()
            || self.pending.is_some()
            || self.is_recovery_asking()
            || self.text_edit.is_some()
            || self.pen.is_some()
            || self.renaming.is_some()
            || self.list_drag.is_some()
            || self.component_drag.is_some()
            || self.connect_open
            || self.export.is_some()
            || self.replace_fonts.is_some()
            || self.path_prompt.is_some()
            || self.project_rename.is_some()
            || self.scene_rename.is_some()
            || self.canvas_menu.is_some()
    }

    /// Who has the keyboard right now: the editor, or a field, the Actions
    /// panel or the list of shortcuts being typed into. Everything that
    /// reacts to keys asks this first.
    fn keyboard(&self, ctx: &Context) -> Keyboard {
        Keyboard::of(ctx, self.actions.is_open() || self.shortcuts.is_open())
    }

    /// Whether the canvas holds an undo step open: a drag of the selection,
    /// of a gradient's handle, a layer being drawn, or text being added.
    fn canvas_gesture(&self) -> bool {
        matches!(
            self.drag,
            Some(
                CanvasDrag::Selection(_)
                    | CanvasDrag::Gradient(_)
                    | CanvasDrag::Create(_)
                    | CanvasDrag::Animate(_)
                    | CanvasDrag::Guide(_)
            )
        ) || matches!(&self.drag, Some(CanvasDrag::Points(drag)) if drag.holds_a_step())
            || self
                .text_edit
                .as_ref()
                .is_some_and(|editing| editing.created)
    }

    /// Images, SVG files, videos and sound dropped on the window are placed where
    /// they were dropped, when that is known (see
    /// [`drop_point`](Self::drop_point)), and in the middle of the scene
    /// otherwise.
    fn dropped_files(&mut self, ctx: &Context) {
        let dropped: Vec<std::path::PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .map(|file| file.path().to_owned())
                .collect()
        });
        let images: Vec<&std::path::Path> = dropped
            .iter()
            .map(std::path::PathBuf::as_path)
            .filter(|path| is_image(path))
            .collect();
        let svgs: Vec<&std::path::Path> = dropped
            .iter()
            .map(std::path::PathBuf::as_path)
            .filter(|path| is_svg(path))
            .collect();
        let at = self.drop_point(ctx);
        if !images.is_empty() {
            self.import_images(&images, at);
        }
        if !svgs.is_empty() {
            self.import_svgs(ctx, &svgs, at, images.len());
        }
        let media: Vec<&std::path::Path> = dropped
            .iter()
            .map(std::path::PathBuf::as_path)
            .filter(|path| is_media(path))
            .collect();
        if !media.is_empty() {
            self.import_media(&media, at);
        }
        // A project dropped on the window is opened.
        if let Some(project) = dropped.iter().find(|path| is_project(path)) {
            self.request(FileAction::Open(Some(project.clone())));
        }
    }

    /// Where files dropped this frame land on the canvas: under the
    /// pointer, when the window knows where it is and that is on the open
    /// canvas (not on a panel). `None` otherwise, and they go in the middle
    /// of the scene.
    ///
    /// Systems tell the window little during a drag from the file manager:
    /// the drop event carries no position on any of them, and the pointer
    /// is often not followed while the drag lasts. So the position is the
    /// pointer's as the window last saw it, this frame included, which may
    /// be none at all.
    fn drop_point(&self, ctx: &Context) -> Option<Pos2> {
        let canvas = self.canvas?;
        let open = self.clear.unwrap_or(canvas);
        ctx.input(|i| i.pointer.hover_pos())
            .filter(|at| open.contains(*at))
            .map(|at| self.camera.screen_to_world(canvas, at))
    }

    /// Asks for images and SVG files and places them on the current
    /// artboard.
    fn import_image_dialog(&mut self, ctx: &Context) {
        self.editor.tool = Tool::Select;
        match self.dialogs.import_images_or_svg_answer() {
            crate::dialogs::DialogAnswer::Chosen(paths) => {
                let paths: Vec<&std::path::Path> =
                    paths.iter().map(std::path::PathBuf::as_path).collect();
                self.import_images_or_svgs(ctx, &paths);
            }
            crate::dialogs::DialogAnswer::Cancelled => {}
            crate::dialogs::DialogAnswer::Unavailable => {
                self.ask_for_path(files::PathJob::ImportImages, String::new());
            }
        }
    }

    /// Asks for video and sound files and adds them to the current
    /// artboard. Without `ffmpeg`, says how to get it.
    fn import_media_dialog(&mut self) {
        self.editor.tool = Tool::Select;
        if self.media.is_none() {
            self.toasts.push(Toast::info(crate::media::FFMPEG_NEEDED));
            return;
        }
        match self.dialogs.import_media_answer() {
            crate::dialogs::DialogAnswer::Chosen(paths) => {
                let paths: Vec<&std::path::Path> =
                    paths.iter().map(std::path::PathBuf::as_path).collect();
                self.import_media(&paths, None);
            }
            crate::dialogs::DialogAnswer::Cancelled => {}
            crate::dialogs::DialogAnswer::Unavailable => {
                self.ask_for_path(files::PathJob::ImportMedia, String::new());
            }
        }
    }

    /// Adds video and sound files, as video layers centred on `at` (or on
    /// the current artboard) and audio items on its timeline, and says
    /// what could not be used and when the scene grew to fit them. Sound
    /// alone shows the Animate tab, where its settings are.
    fn import_media(&mut self, paths: &[&std::path::Path], at: Option<Pos2>) {
        let Some(tools) = self.media.clone() else {
            self.toasts.push(Toast::info(crate::media::FFMPEG_NEEDED));
            return;
        };
        let probe = std::sync::Arc::new(crate::media::FfmpegProbe::with_tools(tools));
        let made = self.editor.import_media(paths, at, probe);
        for problem in &made.problems {
            self.toasts.push(Toast::error(problem.clone()));
        }
        if let Some(length) = made.scene_length {
            self.toasts.push(Toast::info(format!(
                "The scene now lasts {} s, to fit what was added.",
                crate::widgets::numeric::format_value(length / 1000.0, 2)
            )));
        }
        if let Some(name) = made.unknown_length.first() {
            self.toasts.push(Toast::info(format!(
                "{name} does not say how long it is, so it plays for {} s. Drag its end on the \
                 timeline to change that.",
                crate::widgets::numeric::format_value(
                    crate::editor::media::UNKNOWN_LENGTH / 1000.0,
                    2
                )
            )));
        }
        if made.videos.is_empty() && !made.sounds.is_empty() {
            self.show_actions();
        }
    }

    /// Asks for a file for the video layers or sounds `ids` to play
    /// instead.
    fn replace_media_dialog(&mut self, ids: &[NodeId]) {
        let Some(tools) = self.media.clone() else {
            self.toasts.push(Toast::info(crate::media::FFMPEG_NEEDED));
            return;
        };
        let path = match self.dialogs.import_media_answer() {
            crate::dialogs::DialogAnswer::Chosen(paths) => paths.into_iter().next(),
            crate::dialogs::DialogAnswer::Cancelled => None,
            crate::dialogs::DialogAnswer::Unavailable => {
                self.ask_for_path(files::PathJob::ReplaceMedia(ids.to_vec()), String::new());
                None
            }
        };
        let Some(path) = path else {
            return;
        };
        let probe = std::sync::Arc::new(crate::media::FfmpegProbe::with_tools(tools));
        if let Err(problem) = self.editor.replace_media(ids, &path, probe) {
            self.toasts.push(Toast::error(problem));
        }
    }

    /// Asks for an image to show in the selected image layers instead.
    fn replace_image_dialog(&mut self) {
        let document = std::sync::Arc::clone(self.editor.document());
        let images: Vec<NodeId> = self
            .editor
            .selection
            .ids()
            .iter()
            .filter(|id| {
                document
                    .get(id)
                    .is_some_and(|node| node.node_type() == moshionly_core::NodeType::Image)
            })
            .cloned()
            .collect();
        let path = match self.dialogs.import_images_answer() {
            crate::dialogs::DialogAnswer::Chosen(paths) => paths.into_iter().next(),
            crate::dialogs::DialogAnswer::Cancelled => None,
            crate::dialogs::DialogAnswer::Unavailable => {
                self.ask_for_path(files::PathJob::ReplaceImage, String::new());
                None
            }
        };
        let Some(path) = path else {
            return;
        };
        if let Err(problem) = self.editor.replace_image(&images, &path) {
            self.toasts.push(Toast::error(problem));
        }
    }

    /// Places what was chosen to import: SVG files are drawn as layers, the
    /// rest is placed as images.
    fn import_images_or_svgs(&mut self, ctx: &Context, paths: &[&std::path::Path]) {
        let (svgs, images): (Vec<&std::path::Path>, Vec<&std::path::Path>) =
            paths.iter().partition(|path| is_svg(path));
        if !images.is_empty() {
            self.import_images(&images, None);
        }
        if !svgs.is_empty() {
            self.import_svgs(ctx, &svgs, None, images.len());
        }
    }

    /// Places image files as image layers, and says which could not be used.
    fn import_images(&mut self, paths: &[&std::path::Path], at: Option<Pos2>) {
        let (_, problems) = self.editor.import_images(paths, at);
        for problem in problems {
            self.toasts.push(Toast::error(problem));
        }
    }

    /// Enter and Escape finish a path drawn with the pen.
    fn pen_keys(&mut self, ctx: &Context) {
        if self.pen.is_none() || !self.keyboard(ctx).is_editor() {
            return;
        }
        let finish = ctx.input_mut(|i| {
            i.consume_key(egui::Modifiers::NONE, egui::Key::Enter)
                || i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)
        });
        if finish {
            self.finish_pen(false);
        }
    }

    /// Enter and Escape leave the editing of a path's points, unless a menu
    /// or a dialog is open: they are its keys first.
    fn point_keys(&mut self, ctx: &Context) {
        if self.editor.point_edit().is_none()
            || self.overlay_at_frame_start
            || !self.keyboard(ctx).is_editor()
            || self.canvas_menu.is_some()
            || egui::Popup::is_any_open(ctx)
        {
            return;
        }
        let leave = ctx.input_mut(|i| {
            i.consume_key(egui::Modifiers::NONE, egui::Key::Enter)
                || i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)
        });
        if leave {
            self.end_canvas_drag();
            self.editor.end_point_edit();
        }
    }

    /// The arrow keys move the selection by a pixel, or ten with Shift,
    /// unless a field, the Actions panel or an open menu has the keyboard: a menu
    /// uses them to move between its lines. While a path's points are
    /// edited they move the selected points instead.
    fn nudge(&mut self, ctx: &Context) {
        if !self.keyboard(ctx).is_editor()
            || self.editor.selection.is_empty()
            || self.drag.is_some()
            || self.canvas_menu.is_some()
            || egui::Popup::is_any_open(ctx)
        {
            return;
        }
        let mut delta = egui::Vec2::ZERO;
        ctx.input_mut(|input| {
            for (key, direction) in [
                (egui::Key::ArrowLeft, egui::vec2(-1.0, 0.0)),
                (egui::Key::ArrowRight, egui::vec2(1.0, 0.0)),
                (egui::Key::ArrowUp, egui::vec2(0.0, -1.0)),
                (egui::Key::ArrowDown, egui::vec2(0.0, 1.0)),
            ] {
                // Shift first: a plain pattern would take shifted presses too.
                let shifted = input.count_and_consume_key(egui::Modifiers::SHIFT, key);
                let plain = input.count_and_consume_key(egui::Modifiers::NONE, key);
                delta += direction * (plain as f32 + 10.0 * shifted as f32);
            }
        });
        if delta == egui::Vec2::ZERO {
            return;
        }
        let result = if self.editor.point_edit().is_some() {
            self.editor.nudge_points(delta)
        } else {
            self.editor.nudge(delta)
        };
        if let Err(error) = result {
            self.toasts.push(Toast::error(error.problem.message));
        }
    }

    /// Forgets view state about nodes that are gone.
    fn after_document_change(&mut self) {
        let document = std::sync::Arc::clone(self.editor.document());
        self.pictures.retain(&document);
        self.tree.retain(&document);
        self.collapsed_groups
            .retain(|id| document.contains(id) || id.as_str() == SOUND_GROUP);
    }

    /// When the selection changes, its rows come into view in the layer
    /// list and its actions in the timeline, and its artboard becomes the
    /// current one.
    fn follow_selection(&mut self) {
        let mut touched_actions = std::mem::take(&mut self.timeline_picked);
        // Newly selected actions come into view on the timeline.
        if self.editor.actions() != self.shown_actions.as_slice() {
            touched_actions = true;
            self.shown_actions = self.editor.actions().to_vec();
            if let Some(first) = self.shown_actions.first() {
                self.timeline.reveal(Key::new(first.as_str()));
            }
        }
        let selection = self.editor.selection.ids().to_vec();
        if touched_actions {
            self.actions_touched_last = true;
        }
        if selection == self.shown_selection {
            return;
        }
        // Select all, a Shift-click or a marquee changes the layers alone.
        if !touched_actions {
            self.actions_touched_last = false;
        }
        let document = std::sync::Arc::clone(self.editor.document());
        for id in &selection {
            self.tree.reveal(&document, id);
        }
        // Actions stay selected only while the layers they animate are; a
        // folder while a layer its actions animate is. Sound, which
        // animates no layer, while no layer is selected.
        let kept: Vec<NodeId> = self
            .editor
            .actions()
            .iter()
            .filter(|action| {
                let targets = targets_of(&document, std::slice::from_ref(action));
                if targets.is_empty() {
                    selection.is_empty()
                } else {
                    targets.iter().any(|target| selection.contains(target))
                }
            })
            .cloned()
            .collect();
        if kept.len() != self.editor.actions().len() {
            self.editor.set_actions(kept);
            // Letting go of actions that lost their layers is not a touch.
            self.shown_actions = self.editor.actions().to_vec();
        }
        self.reveal_row = selection.first().cloned();
        if let Some(first) = selection.first() {
            self.timeline.reveal(Key::new(first.as_str()));
        }
        self.editor.follow_selection();
        self.shown_selection = selection;
    }

    /// The timeline at the bottom: the current artboard's actions. Returns
    /// the commands its context menu asked for that the shell carries out
    /// like any other command.
    fn timeline_panel(&mut self, ui: &mut Ui, layout: &ShellLayout) -> Vec<CommandId> {
        let document = std::sync::Arc::clone(self.editor.document());
        let artboard = self.editor.artboard().cloned();
        let groups = artboard
            .as_ref()
            .map(|id| timeline_groups(&document, id, &self.collapsed_groups))
            .unwrap_or_default();
        let duration = artboard
            .as_ref()
            .and_then(|id| moshionly_core::eval::duration_of(&document, id))
            .unwrap_or(0.0);
        // A selected folder's row is tinted, or the sound's when only sound
        // is selected, or else the selected layer's.
        let only_sound = !self.editor.actions().is_empty()
            && self.editor.actions().iter().all(|id| {
                document.get(id).is_some_and(|node| {
                    node.node_type() == moshionly_core::NodeType::Audio
                        && node.parent.as_ref() == artboard.as_ref()
                })
            });
        let selected_folder = self
            .editor
            .actions()
            .first()
            .map(|id| Key::new(id.as_str()))
            .filter(|key| is_folder(&document, key))
            .or_else(|| only_sound.then(|| Key::new(SOUND_GROUP)));
        let selected_layer = selected_folder.or_else(|| {
            self.editor
                .selection
                .single()
                .map(|id| Key::new(id.as_str()))
        });
        // A selected video's clip shows as selected, and is dragged with
        // the selection, while no action is selected, or when it was picked
        // on the timeline with the actions selected now: dragging an action
        // of a video leaves the video's clip where it is.
        if self.picked_clips.0 != self.editor.actions() {
            self.picked_clips = (Vec::new(), Vec::new());
        }
        let selected_bars: Vec<Key> = self
            .editor
            .actions()
            .iter()
            .map(|id| Key::new(id.as_str()))
            .chain(self.editor.selection.ids().iter().filter_map(|id| {
                let node = document.get(id)?;
                let picked = self.editor.actions().is_empty() || self.picked_clips.1.contains(id);
                (node.node_type() == moshionly_core::NodeType::Video && picked)
                    .then(|| clip_key(id, node.node_type()))
            }))
            .collect();
        let floating = self.settings.layout == LayoutStyle::Floating;
        let disabled: Vec<(BarCommand, String)> = BarCommand::ALL
            .into_iter()
            .filter_map(|command| {
                let id = bar_command_id(command).filter(|id| !self.commands.is_enabled(*id))?;
                let reason = self.commands.disabled_reason(id).unwrap_or_default();
                Some((command, reason.to_owned()))
            })
            .collect();
        let loop_shortcut = CommandId::ToggleLoop.shortcut_label();
        let timeline = paint_side(ui, floating, "timeline", layout.timeline, |ui| {
            Timeline::new(&mut self.timeline, &groups)
                .disabled_commands(&disabled)
                .selection(&selected_bars)
                .selected_group(selected_layer.as_ref())
                .playhead(self.editor.playhead())
                .duration(duration)
                .playing(self.playback.is_playing())
                .follow_playhead(self.playback.is_playing())
                .looping(self.looping)
                .loop_shortcut(loop_shortcut.as_deref())
                .snapping(self.snapping)
                .show(ui, layout.timeline)
        });
        if self.settings.layout != LayoutStyle::Floating {
            edge_line(ui, layout.timeline, Edge::Top);
        }
        self.timeline_layout = Some(timeline.layout);
        let mut requested = Vec::new();
        for event in timeline.events {
            match event {
                TimelineEvent::Command { command } if bar_command_id(command).is_some() => {
                    requested.extend(bar_command_id(command));
                }
                event => self.timeline_event(event),
            }
        }
        requested
    }

    /// Applies what the user did on the timeline.
    fn timeline_event(&mut self, event: TimelineEvent) {
        let node = |key: &Key| NodeId::from(key.as_str());
        match event {
            TimelineEvent::PlayheadMoved { time } => {
                // The timeline is about time: show that moment.
                self.editor.set_playhead(time);
                self.inspector.tab = InspectorTab::Animate;
            }
            TimelineEvent::PlayToggled { playing } => self.set_playing(playing),
            TimelineEvent::LoopToggled { looping } => self.looping = looping,
            TimelineEvent::SnappingToggled { snapping } => self.snapping = snapping,
            TimelineEvent::BarActivated { .. } => self.show_actions(),
            TimelineEvent::SelectionChanged { bars } => self.select_bars(&bars),
            TimelineEvent::GroupClicked { key } => {
                let document = std::sync::Arc::clone(self.editor.document());
                if key.as_str() == SOUND_GROUP {
                    // All the scene's sound, which belongs to no layer.
                    let sound: Vec<NodeId> = self
                        .editor
                        .artboard()
                        .map(|artboard| {
                            document
                                .children(artboard, moshionly_core::Family::Animation)
                                .iter()
                                .filter(|id| {
                                    document.get(id).is_some_and(|node| {
                                        node.node_type() == moshionly_core::NodeType::Audio
                                    })
                                })
                                .cloned()
                                .collect()
                        })
                        .unwrap_or_default();
                    self.editor.selection.clear();
                    self.editor.set_actions(sound);
                    self.picked_on_timeline();
                    self.show_actions();
                } else if is_folder(&document, &key) {
                    // The folder itself, so that Delete, Duplicate and
                    // Ungroup work on it whole, with the actions in it.
                    self.editor.select_folder(&node(&key));
                    self.editor.select_targets();
                    self.picked_on_timeline();
                    self.show_actions();
                } else {
                    self.editor.selection.select(node(&key));
                }
            }
            TimelineEvent::GroupCollapsed { key, collapsed } => {
                if collapsed {
                    self.collapsed_groups.insert(node(&key));
                } else {
                    self.collapsed_groups.remove(&node(&key));
                }
            }
            TimelineEvent::GroupHidden { key, hidden } => {
                let summary = if hidden { "Hide layer" } else { "Show layer" };
                self.apply_or_toast(
                    summary,
                    &[moshionly_core::Edit::set(node(&key), "hidden", hidden)],
                );
            }
            TimelineEvent::GroupLocked { key, locked } => {
                let summary = if locked { "Lock layer" } else { "Unlock layer" };
                self.apply_or_toast(
                    summary,
                    &[moshionly_core::Edit::set(node(&key), "locked", locked)],
                );
            }
            TimelineEvent::BarMoved { key, start, end } => {
                match clip_of(self.editor.document(), &key) {
                    Some(clip) => self.timeline_drag("Move clip", |editor| {
                        Ok(editor.drag_clip("Move clip", &clip, ClipDrag::Move, start, end)?)
                    }),
                    None => self.timeline_drag("Move action", |editor| {
                        editor.retime_actions("Move action", &[(node(&key), start, end)])
                    }),
                }
            }
            TimelineEvent::BarResized {
                key,
                edge,
                start,
                end,
            } => match clip_of(self.editor.document(), &key) {
                Some(clip) => self.timeline_drag("Trim clip", |editor| {
                    Ok(editor.drag_clip("Trim clip", &clip, ClipDrag::Trim(edge), start, end)?)
                }),
                None => self.timeline_drag("Change action length", |editor| {
                    editor.retime_actions("Change action length", &[(node(&key), start, end)])
                }),
            },
            TimelineEvent::DurationChanged { duration } => {
                let Some(artboard) = self.editor.artboard().cloned() else {
                    return;
                };
                self.timeline_drag("Change scene length", |editor| {
                    Ok(editor.set_scene_length(&artboard, duration)?)
                });
            }
            TimelineEvent::EditFinished => self.end_timeline_drag(),
            TimelineEvent::Command { command } => self.action_command(command),
        }
    }

    /// Selects what the bars `bars` stand for: actions and sound, and the
    /// layers they animate; a video's clip selects the video. Sound alone
    /// selects no layer. Bars show their settings in the Animate tab.
    fn select_bars(&mut self, bars: &[Key]) {
        self.picked_on_timeline();
        let document = std::sync::Arc::clone(self.editor.document());
        let mut videos = Vec::new();
        let mut actions = Vec::new();
        for key in bars {
            match clip_of(&document, key) {
                Some(id) if id.as_str() != key.as_str() => videos.push(id),
                _ => actions.push(NodeId::from(key.as_str())),
            }
        }
        self.editor.set_actions(actions);
        self.picked_clips = (self.editor.actions().to_vec(), videos.clone());
        let mut layers = targets_of(&document, self.editor.actions());
        for video in videos {
            if !layers.contains(&video) {
                layers.push(video);
            }
        }
        if !layers.is_empty() {
            self.editor.selection.set(layers);
        } else if !self.editor.actions().is_empty() {
            self.editor.selection.clear();
        }
        if !bars.is_empty() {
            self.show_actions();
        }
    }

    /// One step of a drag on the timeline. The first step opens an undo
    /// step that the end of the drag closes.
    fn timeline_drag(
        &mut self,
        summary: &str,
        step: impl FnOnce(&mut Editor) -> Result<bool, ActionError>,
    ) {
        if !self.timeline_edit || !self.editor.in_gesture() {
            self.end_canvas_drag();
            self.editor.begin_gesture(summary);
            self.timeline_edit = true;
        }
        if let Err(error) = step(&mut self.editor) {
            self.toasts.push(Toast::error(error.to_string()));
        }
    }

    /// Closes the undo step of a drag on the timeline, before something
    /// else changes the document.
    fn end_timeline_drag(&mut self) {
        if std::mem::take(&mut self.timeline_edit) && self.editor.in_gesture() {
            self.editor.commit_gesture();
        }
    }

    /// Carries out a command on the selected actions. A video's clip is
    /// not an action: with only clips selected, Delete removes their
    /// videos.
    fn action_command(&mut self, command: BarCommand) {
        if command == BarCommand::Delete && self.editor.actions().is_empty() {
            let document = std::sync::Arc::clone(self.editor.document());
            let videos = self.editor.selection.ids().iter().all(|id| {
                document
                    .get(id)
                    .is_some_and(|node| node.node_type() == moshionly_core::NodeType::Video)
            });
            if videos {
                self.delete_selection();
            }
            return;
        }
        let result = match command {
            // Copying and pasting are commands of the app, which the
            // timeline hands over as such (see `bar_command_id`).
            BarCommand::CopyActions
            | BarCommand::PasteActions
            | BarCommand::CopyEasing
            | BarCommand::PasteEasing => return,
            BarCommand::Duplicate => self.editor.duplicate_actions().map(drop),
            BarCommand::Delete => self.editor.delete_actions().map(drop),
            BarCommand::Group => self.editor.group_actions().map(drop),
            BarCommand::Ungroup => self.editor.ungroup_actions().map(drop),
            BarCommand::Stagger => {
                let delay = self.inspector.stagger();
                self.editor.stagger_actions(delay).map(drop)
            }
        };
        if let Err(error) = result {
            self.toasts.push(Toast::error(error.to_string()));
        }
    }

    /// Moves the playhead to the end of the current scene.
    fn jump_to_end(&mut self) {
        let end = self
            .editor
            .artboard()
            .and_then(|id| moshionly_core::eval::duration_of(self.editor.document(), id))
            .unwrap_or(0.0);
        self.pause();
        self.editor.set_playhead(end);
    }

    /// Applies edits as one undo step, or says in a toast why not.
    pub(super) fn apply_or_toast(&mut self, summary: &str, edits: &[moshionly_core::Edit]) -> bool {
        match self.editor.apply(summary, edits) {
            Ok(changed) => changed,
            Err(error) => {
                self.toasts.push(Toast::error(error.problem.to_string()));
                false
            }
        }
    }

    /// Enables the commands that make sense now, and names undo and redo
    /// after their steps.
    fn update_commands(&mut self) {
        // What a copy gone into held off is the work of the frame it was
        // in: those that are worked out below are worked out again, and the
        // rest were on before.
        for id in self.held_off_in_a_copy.drain(..) {
            self.commands.set_enabled(id, true);
        }
        let undo = self.editor.undo_label();
        let redo = self.editor.redo_label();
        self.commands.set_label(
            CommandId::ToggleAutosave,
            Some(
                if self.settings.autosave {
                    "Turn autosave off"
                } else {
                    "Turn autosave on"
                }
                .to_owned(),
            ),
        );
        self.commands.set_label(
            CommandId::ToggleInterface,
            Some(
                if self.interface_hidden {
                    "Show interface"
                } else {
                    "Hide interface"
                }
                .to_owned(),
            ),
        );
        self.commands
            .set_enabled(CommandId::RecoverUnsaved, self.recovery_offers() > 0);
        self.commands.set_enabled(CommandId::Undo, undo.is_some());
        self.commands.set_enabled(CommandId::Redo, redo.is_some());
        self.commands.set_label(CommandId::Undo, undo);
        self.commands.set_label(CommandId::Redo, redo);
        let selected = !self.editor.selection.is_empty() || self.selected_guide.is_some();
        for id in [CommandId::Delete, CommandId::Deselect] {
            self.commands.set_enabled(id, selected);
        }
        // Guides are cleared from the scene being worked on, unless locked.
        let has_guides = self.editor.current_scene_has_guides();
        self.commands
            .set_enabled(CommandId::ClearGuides, has_guides && !self.lock_guides);
        self.commands.set_disabled_reason(
            CommandId::ClearGuides,
            self.lock_guides
                .then(|| "The guides are locked. Unlock them to clear them.".to_owned()),
        );
        edit_commands::enable_edit_commands(&mut self.commands, &self.editor);
        edit_commands::enable_action_commands(
            &mut self.commands,
            &self.editor,
            self.clipboard_kind,
        );
        opacity_commands::enable_opacity_commands(
            &mut self.commands,
            &self.editor,
            self.inspector.tab == InspectorTab::Animate,
        );
        component_commands::enable_component_commands(&mut self.commands, &self.editor);
        arrange_commands::enable_arrange_commands(
            &mut self.commands,
            &self.editor,
            self.inspector.tab == InspectorTab::Animate,
        );
        self.held_off_in_a_copy =
            component_commands::disable_inside_a_copy(&mut self.commands, &self.editor);
        // Selected actions can be deleted, copied and grouped on their own.
        // Not while the canvas menu is open: its lines are about the layers,
        // and choosing one lets go of the actions first.
        if self.on_actions() && self.canvas_menu.is_none() {
            for id in [
                CommandId::Delete,
                CommandId::Copy,
                CommandId::Cut,
                CommandId::Duplicate,
                CommandId::Group,
                CommandId::Ungroup,
            ] {
                self.commands.set_enabled(id, true);
            }
        }
        if !self.editor.actions().is_empty() {
            self.commands.set_enabled(CommandId::Deselect, true);
        }
        // Media is read with ffmpeg; without it the command says so.
        self.commands
            .set_enabled(CommandId::ImportMedia, self.media.is_some());
        let fonts_missing = self.missing_font_count() > 0;
        self.commands
            .set_enabled(CommandId::ReplaceFonts, fonts_missing);
        let has_artboards = !self.editor.document().artboards().is_empty();
        self.commands
            .set_enabled(CommandId::SelectAll, has_artboards);
        self.commands
            .set_enabled(CommandId::ZoomToFit, has_artboards);
    }

    /// The draggable edges between the panels.
    fn splitters(&mut self, ui: &mut Ui, window: Rect, layout: &ShellLayout) {
        let size = &Theme::of(ui).size;
        let limits =
            ShellLayout::limits_for(window, &self.settings.panels, size, self.settings.layout);
        let defaults = PanelSizes::default();
        let panels = &mut self.settings.panels;
        let mut finished = false;

        // Each splitter works on the size the panel has on screen, which can
        // be smaller than the remembered one in a small window. The
        // remembered size only changes when the user drags. It is written
        // to disk once, when the drag ends or a double click resets it, not
        // on every frame of the drag.
        let mut drag = |ui: &mut Ui,
                        salt: &str,
                        edge: Rect,
                        grow: Grow,
                        shown: f32,
                        stored: &mut f32,
                        range: std::ops::RangeInclusive<f32>,
                        default: f32| {
            let mut value = shown;
            let response = splitter(ui, salt, edge, grow, &mut value, range, default);
            if response.changed() {
                *stored = value;
            }
            if response.drag_stopped() || response.double_clicked() {
                finished = true;
            }
        };

        let left = layout.left;
        drag(
            ui,
            "split-left",
            Rect::from_min_max(left.right_top(), left.right_bottom()),
            Grow::Right,
            left.width(),
            &mut panels.left,
            limits.left,
            defaults.left,
        );
        // The right panel has one width for all its tabs, so this splitter
        // is the same whichever tab shows.
        let right = layout.right;
        drag(
            ui,
            "split-right",
            Rect::from_min_max(right.left_top(), right.left_bottom()),
            Grow::Left,
            right.width(),
            &mut panels.right,
            limits.right,
            defaults.right,
        );
        let timeline = layout.timeline;
        drag(
            ui,
            "split-timeline",
            Rect::from_min_max(timeline.left_top(), timeline.right_top()),
            Grow::Up,
            timeline.height(),
            &mut panels.timeline,
            limits.timeline,
            defaults.timeline,
        );
        if finished {
            self.settings_changed = true;
        }
    }

    /// Whether the panels, the timeline and the tool bar are hidden (see
    /// [`CommandId::ToggleInterface`]).
    pub fn is_interface_hidden(&self) -> bool {
        self.interface_hidden
    }

    /// Hides the panels, the timeline and the tool bar, or brings them
    /// back. What a panel was in the middle of ends with it: a rename in
    /// the layers list, a drag of a row, and a value being typed in the
    /// Design tab, which closes as one undo step.
    fn toggle_interface(&mut self) {
        self.interface_hidden = !self.interface_hidden;
        if self.interface_hidden {
            self.renaming = None;
            self.list_drag = None;
            self.component_drag = None;
            inspector::finish_edit(&mut self.inspector, &mut self.editor);
        }
    }

    /// Whether the right panel shows Vibe, the chat, instead of the
    /// inspector. The canvas and the timeline go on behaving as in the
    /// last Design or Animate tab meanwhile.
    pub fn is_vibe_showing(&self) -> bool {
        self.settings.panels.chat_open
    }

    /// Shows Vibe in the right panel. The tab the editing mode is in stays
    /// as it is, to come back to.
    fn show_vibe(&mut self) {
        if self.settings.panels.chat_open {
            return;
        }
        // The inspector is going away: whatever was being typed into it
        // ends as one undo step now, not whenever it comes back.
        inspector::finish_edit(&mut self.inspector, &mut self.editor);
        self.settings.panels.chat_open = true;
        self.settings_changed = true;
    }

    /// Shows the inspector in the right panel, in the last Design or
    /// Animate tab, when it showed Vibe.
    fn show_inspector(&mut self) {
        if self.settings.panels.chat_open {
            self.settings.panels.chat_open = false;
            self.settings_changed = true;
        }
    }

    /// Brings the Animate tab's settings forward, because the person asked
    /// to see an action or a sound: the editing mode is Animate and the
    /// right panel shows the inspector, leaving Vibe.
    ///
    /// Playing and moving the playhead only make Animate the editing mode:
    /// someone watching what the chat made keeps the chat.
    fn show_actions(&mut self) {
        // Actions are now what is selected, and Delete must reach them, not
        // a guide that was selected before. (Layers selected with them clear
        // the guide when the canvas is drawn, but sound has no layer.)
        self.selected_guide = None;
        self.inspector.tab = InspectorTab::Animate;
        self.show_inspector();
    }

    /// The right panel: its tab strip, and under it the inspector for
    /// Design and Animate or the chat for Vibe.
    fn right_panel(&mut self, ui: &mut Ui, canvas_gesture: bool) -> RightPanel {
        let shown = PanelTab::of(self.inspector.tab, self.settings.panels.chat_open);
        if let Some(chosen) = inspector::tab_strip(ui, shown) {
            match chosen {
                PanelTab::Design | PanelTab::Animate => {
                    // What the tab being left was doing ends with it: a font
                    // its picker was showing is put back, a field's edit
                    // is one undo step.
                    inspector::finish_edit(&mut self.inspector, &mut self.editor);
                    if let Some(tab) = chosen.editing() {
                        self.inspector.tab = tab;
                    }
                    self.show_inspector();
                }
                PanelTab::Vibe => self.show_vibe(),
            }
        }
        // The tab as chosen just now, so a click shows it at once.
        if self.settings.panels.chat_open {
            RightPanel {
                chat: Some(self.chat_body(ui)),
                ..RightPanel::default()
            }
        } else {
            self.inspector.set_easing_copied(
                self.clipboard_kind == Some(crate::editor::clipboard::Kind::Easing),
            );
            RightPanel {
                inspected: inspector::inspector(
                    ui,
                    &mut self.inspector,
                    &mut self.editor,
                    &self.commands,
                    canvas_gesture,
                ),
                chat: None,
            }
        }
    }

    /// Notes that a click on the timeline chose actions, and so also the
    /// layers they animate (see [`follow_selection`](Self::follow_selection)).
    fn picked_on_timeline(&mut self) {
        self.timeline_picked = true;
        self.actions_touched_last = true;
    }

    /// Whether Delete, Duplicate, Group and Ungroup work on the selected
    /// actions rather than the selected layers: when actions are selected
    /// and the Animate tab, which shows them, is showing (not with the
    /// interface hidden: the timeline is not there to show them).
    fn on_actions(&self) -> bool {
        self.inspector.tab == InspectorTab::Animate
            && !self.interface_hidden
            && !self.editor.actions().is_empty()
    }

    /// Whether Copy and Cut take the selected actions rather than the
    /// selected layers: [`on_actions`](Self::on_actions), and the actions
    /// were touched after the layers, as select all, a Shift-click or a
    /// marquee touch the layers.
    pub(super) fn copies_actions(&self) -> bool {
        self.on_actions() && self.actions_touched_last
    }

    /// Carries out a command if it is one the shell owns. Returns false for
    /// the others.
    fn run(&mut self, ctx: &Context, id: CommandId) -> bool {
        // A drag on the canvas is one undo step only while nothing else
        // touches the document: a command that does ends the drag first.
        if ends_a_canvas_drag(id) {
            self.end_canvas_drag();
            self.end_timeline_drag();
        }
        match id {
            CommandId::ToggleInterface => self.toggle_interface(),
            CommandId::ToggleChat => {
                if self.settings.panels.chat_open {
                    self.show_inspector();
                } else {
                    self.show_vibe();
                }
            }
            CommandId::ThemeSystem => self.set_theme(ctx, ThemeMode::System),
            CommandId::ThemeLight => self.set_theme(ctx, ThemeMode::Light),
            CommandId::ThemeDark => self.set_theme(ctx, ThemeMode::Dark),
            CommandId::LayoutFloating => self.set_layout(LayoutStyle::Floating),
            CommandId::LayoutDocked => self.set_layout(LayoutStyle::Docked),
            CommandId::ShowRulers => self.set_rulers(!self.settings.view.rulers),
            CommandId::ShowGuides => {
                self.show_guides = !self.show_guides;
                self.selected_guide = None;
            }
            CommandId::LockGuides => {
                self.lock_guides = !self.lock_guides;
                self.selected_guide = None;
            }
            CommandId::ClearGuides => self.clear_guides(),
            CommandId::Delete if self.selected_guide.is_some() => self.delete_selected_guide(),
            CommandId::Delete if self.editor.point_edit().is_some() => {
                let cut = ctx.input(|i| i.modifiers.shift);
                self.delete_points(cut);
            }
            CommandId::SelectAll if self.editor.point_edit().is_some() => {
                self.editor.select_all_points();
            }
            CommandId::Actions => self.actions.toggle(),
            CommandId::ShowShortcuts => self.shortcuts.open(),
            CommandId::Undo => self.undo_or_redo(true),
            CommandId::Redo => self.undo_or_redo(false),
            CommandId::Delete if self.on_actions() => {
                self.action_command(BarCommand::Delete);
            }
            CommandId::Duplicate if self.on_actions() => {
                self.action_command(BarCommand::Duplicate);
            }
            CommandId::Group if self.on_actions() => {
                self.action_command(BarCommand::Group);
            }
            CommandId::Ungroup if self.on_actions() => {
                self.action_command(BarCommand::Ungroup);
            }
            CommandId::Delete => self.delete_selection(),
            CommandId::SelectAll => {
                let document = std::sync::Arc::clone(self.editor.document());
                let all = crate::editor::selection::select_all(
                    &document,
                    self.editor.selection.ids(),
                    self.editor.artboard(),
                );
                self.editor.selection.set(all);
            }
            // Escape leaves a copy that is gone into, and then deselects.
            CommandId::Deselect if self.editor.selection.inside().is_some() => self.leave_copy(),
            CommandId::Deselect => {
                self.editor.selection.clear();
                self.editor.set_actions([]);
                self.selected_guide = None;
            }
            CommandId::PlayPause => self.set_playing(!self.playback.is_playing()),
            CommandId::JumpToStart => self.editor.set_playhead(0.0),
            CommandId::JumpToEnd => self.jump_to_end(),
            CommandId::PreviousFrame => self.step(-1),
            CommandId::NextFrame => self.step(1),
            CommandId::BackTenFrames => self.step(-10),
            CommandId::AheadTenFrames => self.step(10),
            CommandId::SwitchMode => {
                self.inspector.tab = match self.inspector.tab {
                    InspectorTab::Design => InspectorTab::Animate,
                    InspectorTab::Animate => InspectorTab::Design,
                };
                self.show_inspector();
            }
            CommandId::ToggleLoop => self.looping = !self.looping,
            CommandId::ZoomIn => self.camera.zoom_in(),
            CommandId::ZoomOut => self.camera.zoom_out(),
            CommandId::ZoomTo100 => self.camera.set_zoom(1.0),
            CommandId::ZoomToFit => {
                if let (Some(canvas), Some(bounds)) = (self.canvas, self.editor.content_bounds()) {
                    self.fit(canvas, bounds);
                }
            }
            CommandId::AskAi => self.show_vibe(),
            CommandId::ConnectAgent => self.connect_open = true,
            CommandId::ToggleAutosave => self.set_autosave(!self.settings.autosave),
            CommandId::RecoverUnsaved => self.ask_recovery_again(),
            CommandId::ReplaceFonts => self.open_replace_fonts(),
            CommandId::Export => self.open_export_dialog(),
            CommandId::ImportImage => self.import_image_dialog(ctx),
            CommandId::ImportMedia => self.import_media_dialog(),
            other if self.component_command(other) => {}
            other if self.opacity_command(other) => {}
            other if self.edit_command(ctx, other) => {}
            other if self.arrange_command(other) => {}
            CommandId::NewProject => self.request(FileAction::New),
            CommandId::GoHome => self.go_home(),
            CommandId::RenameProject => self.start_project_rename(),
            CommandId::OpenProject => self.request(FileAction::Open(None)),
            CommandId::Save => {
                self.save();
            }
            CommandId::SaveAs => {
                self.save_as();
            }
            other => match Tool::from_command(other) {
                Some(tool) => self.choose_tool(ctx, tool),
                None => return false,
            },
        }
        true
    }

    /// Switches to `tool`, finishing a path or text in progress first. The
    /// image tool asks for an image straight away.
    fn choose_tool(&mut self, ctx: &Context, tool: Tool) {
        if tool != Tool::Select {
            self.editor.end_point_edit();
        }
        if self.pen.is_some() && tool != Tool::Pen {
            self.finish_pen(false);
        }
        if self.text_edit.is_some() {
            self.finish_text_edit();
        }
        if tool.is_shape() {
            self.shape = tool;
        }
        if tool.is_scene_or_frame() {
            self.scene_tool = tool;
        }
        if tool == Tool::Image {
            self.import_image_dialog(ctx);
        } else {
            self.editor.tool = tool;
        }
    }

    /// Undoes or redoes one step, and says what when it was not obvious.
    fn undo_or_redo(&mut self, undo: bool) {
        let result = if undo {
            self.editor.undo()
        } else {
            self.editor.redo()
        };
        // A step may add or take away guides, which moves the others to
        // other places in the list.
        self.selected_guide = None;
        if let Err(error) = result {
            self.toasts.push(Toast::error(format!(
                "That step could not be {}: {}",
                if undo { "undone" } else { "redone" },
                error.problem
            )));
        }
    }

    /// Removes the selected layers, with their actions and the timeline
    /// folders that leaves empty. Instances of a main component that goes
    /// are detached into groups or frames, and a toast says so.
    pub(super) fn delete_selection(&mut self) {
        let ids = self.editor.selection.ids().to_vec();
        if ids.is_empty() {
            return;
        }
        let document = std::sync::Arc::clone(self.editor.document());
        let detached = crate::editor::components::detach_message(&document, &ids);
        let unchanged = crate::editor::components::overrides_message(&document, &ids);
        let edits = match with_emptied_folders(&document, build::remove(&document, &ids)) {
            Ok(edits) => edits,
            Err(error) => {
                self.toasts.push(Toast::error(error.problem.to_string()));
                return;
            }
        };
        let summary = if ids.len() == 1 {
            "Delete layer"
        } else {
            "Delete layers"
        };
        if self.apply_or_toast(summary, &edits) {
            self.editor.selection.clear();
            for message in [detached, unchanged].into_iter().flatten() {
                self.toasts.push(Toast::info(message));
            }
        }
    }

    /// Starts or stops playback. Playing shows the animation, so the
    /// Animate tab comes forward. Play at the end of the scene starts over.
    fn set_playing(&mut self, playing: bool) {
        if playing {
            let from = self
                .playback
                .play(self.now, self.editor.playhead(), self.scene_length());
            self.editor.set_playhead(from);
            self.shown_playhead = self.editor.playhead();
            self.inspector.tab = InspectorTab::Animate;
            self.soundtrack.play(from);
        } else {
            self.pause();
        }
    }

    /// Stops playback, and its sound, where it is.
    pub(super) fn pause(&mut self) {
        self.playback.pause();
        self.soundtrack.stop();
    }

    /// The length of the current scene, in milliseconds.
    fn scene_length(&self) -> f64 {
        self.editor
            .artboard()
            .and_then(|id| moshionly_core::eval::duration_of(self.editor.document(), id))
            .unwrap_or(0.0)
    }

    /// Pauses and moves the playhead `frames` frames on, or back for a
    /// negative count.
    fn step(&mut self, frames: i32) {
        self.pause();
        let time = step_frames(self.editor.playhead(), frames, self.scene_length());
        self.editor.set_playhead(time);
        self.inspector.tab = InspectorTab::Animate;
    }

    /// Moves the playhead on with the clock while playing. At the end of
    /// the scene it starts over when looping and stops otherwise.
    ///
    /// While sound is heard, the playhead follows the sound rather than
    /// the window's clock, so the two stay in step; the sound jumps with
    /// the playhead when something else moves it (a click on the ruler).
    /// While looping, the sound starts over by itself at the end of the
    /// scene, so the loop has no gap; it jumps with the playhead when the
    /// window's clock starts the loop over (nothing is heard yet).
    ///
    /// Only the Animate tab shows the animation on the canvas; the Design
    /// tab shows the design at rest. Leaving the Animate tab (with M or the
    /// tab itself) therefore pauses playback where it is, rather than run
    /// the clock over a canvas that does not move.
    fn advance_playback(&mut self, ctx: &Context) {
        self.follow_sound();
        if !self.playback.is_playing() {
            return;
        }
        if self.inspector.tab != InspectorTab::Animate {
            self.pause();
            return;
        }
        let playhead = self.editor.playhead();
        let moved = playhead != self.shown_playhead;
        if moved {
            self.soundtrack.seek(playhead);
        }
        let length = self.scene_length();
        self.soundtrack.set_loop(self.looping.then_some(length));
        // What is heard is where the scene is, unless the playhead was just
        // moved and the sound has yet to follow.
        let from = match self.soundtrack.position() {
            Some(heard) if !moved => heard,
            _ => playhead,
        };
        let tick = self.playback.tick(self.now, from, length, self.looping);
        if !tick.playing {
            self.soundtrack.stop();
        } else if tick.time < from {
            // Started over.
            self.soundtrack.seek(tick.time);
        }
        self.editor.set_playhead(tick.time);
        self.shown_playhead = self.editor.playhead();
        if tick.playing {
            ctx.request_repaint();
        }
    }

    /// Keeps the sound of the current scene mixed while the Animate tab
    /// shows it, so that play starts with sound, and says which sound
    /// files could not be read.
    fn follow_sound(&mut self) {
        let animate = self.inspector.tab == InspectorTab::Animate;
        if (animate || self.playback.is_playing())
            && let Some(artboard) = self.editor.artboard().cloned()
        {
            let document = std::sync::Arc::clone(self.editor.document());
            let project = self.editor.project_file().map(ToOwned::to_owned);
            self.soundtrack
                .follow(&document, &artboard, project.as_deref());
        }
        for warning in self.soundtrack.poll(self.editor.playhead()) {
            self.toasts
                .push(Toast::warning(format!("{}.", files::sentence(&warning))));
        }
    }

    /// Zooms and pans so `world` fills the part of `canvas` that is free of
    /// the tool bar, with room for the artboard names above.
    fn fit(&mut self, canvas: Rect, world: Rect) {
        let theme = Theme::light();
        let clear = self
            .clear
            .filter(|rect| rect.width() > 8.0 && rect.height() > 8.0)
            .unwrap_or(canvas);
        let margin = theme.space.lg;
        // The rulers cover the edges of the canvas.
        let ruler = if self.settings.view.rulers {
            theme.size.canvas_ruler
        } else {
            0.0
        };
        // The scene's name is drawn in the 20 points above it.
        let top = theme.space.xxxl + ruler;
        let bottom = theme.size.tool_bar + theme.size.tool_bar_inset + theme.space.md;
        let area = Rect::from_min_max(
            pos2(clear.left() + margin + ruler, clear.top() + top),
            pos2(
                clear.right() - margin,
                (clear.bottom() - bottom).max(clear.top() + margin),
            ),
        );
        let area = if area.width() > 8.0 && area.height() > 8.0 {
            area
        } else {
            clear
        };
        self.camera.fit(canvas, area, world);
    }

    /// True once, after panel sizes or the layout changed, so they can be saved.
    pub fn take_settings_changed(&mut self) -> bool {
        std::mem::take(&mut self.settings_changed)
    }

    /// Shows or hides the rulers, and remembers it.
    fn set_rulers(&mut self, shown: bool) {
        if self.settings.view.rulers != shown {
            self.settings.view.rulers = shown;
            self.settings_changed = true;
        }
    }

    fn set_layout(&mut self, style: LayoutStyle) {
        if self.settings.layout != style {
            self.settings.layout = style;
            self.fitted = false;
            self.settings_changed = true;
        }
    }

    /// Shows `mode` from now on and remembers it. Following a system that
    /// does not say whether it is light or dark shows dark, and says so.
    fn set_theme(&mut self, ctx: &Context, mode: ThemeMode) {
        self.settings.theme = mode;
        self.settings_changed = true;
        theme::set_mode(ctx, mode);
        if mode == ThemeMode::System && !theme::system_theme_known(ctx) {
            self.toasts.push(Toast::info(theme::SYSTEM_THEME_UNKNOWN));
        }
    }
}

/// A side panel, docked flush or floating over the canvas.
fn paint_side<R>(
    ui: &mut Ui,
    floating: bool,
    id: &str,
    rect: Rect,
    add: impl FnOnce(&mut Ui) -> R,
) -> R {
    if floating {
        parts::floating_panel(ui, id, rect, add)
    } else {
        parts::panel(ui, id, rect, Theme::of(ui).color.surface, add)
    }
}

/// Whether a command, run while a drag on the canvas is going on, ends
/// that drag first: the commands that change the document, switch the
/// tool, or open a dialog (during which the button may be let go unseen).
fn ends_a_canvas_drag(id: CommandId) -> bool {
    matches!(
        id,
        CommandId::Undo
            | CommandId::Redo
            | CommandId::Cut
            | CommandId::Paste
            | CommandId::PasteActions
            | CommandId::PasteEasing
            | CommandId::PasteHere
            | CommandId::ToggleHidden
            | CommandId::ToggleLocked
            | CommandId::Duplicate
            | CommandId::Delete
            | CommandId::ClearGuides
            | CommandId::Group
            | CommandId::Ungroup
            | CommandId::FrameSelection
            | CommandId::FrameToGroup
            | CommandId::UseAsMask
            | CommandId::RemoveMask
            | CommandId::BringToFront
            | CommandId::BringForward
            | CommandId::SendBackward
            | CommandId::SendToBack
            | CommandId::CreateComponent
            | CommandId::InsertInstance
            | CommandId::GoToMainComponent
            | CommandId::DetachInstance
            | CommandId::ResetChanges
            | CommandId::AlignLeft
            | CommandId::AlignHorizontalCenter
            | CommandId::AlignRight
            | CommandId::AlignTop
            | CommandId::AlignVerticalCenter
            | CommandId::AlignBottom
            | CommandId::DistributeHorizontal
            | CommandId::DistributeVertical
            | CommandId::TidyUp
            | CommandId::EditPoints
            | CommandId::ConvertToPath
            | CommandId::ClosePath
            | CommandId::OpenPath
            | CommandId::NewProject
            | CommandId::OpenProject
            | CommandId::Save
            | CommandId::SaveAs
            | CommandId::ImportImage
            | CommandId::ImportMedia
            | CommandId::Export
            | CommandId::ReplaceFonts
    ) || id.opacity_digit().is_some()
        || Tool::from_command(id).is_some()
}

/// The pointer shape a tool shows over the canvas.
fn tool_cursor(tool: Tool) -> CursorIcon {
    match tool {
        Tool::Select => CursorIcon::Default,
        Tool::Text => CursorIcon::Text,
        Tool::Artboard
        | Tool::Frame
        | Tool::Rectangle
        | Tool::Ellipse
        | Tool::Line
        | Tool::Arrow
        | Tool::Star
        | Tool::Pen
        | Tool::Image => CursorIcon::Crosshair,
    }
}

#[cfg(test)]
mod tests {
    use egui::vec2;
    use moshionly_render::AssetLoader;

    use super::*;

    fn demo_shell() -> Shell {
        let demo = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../moshionly-core/examples/demo.moshi"
        );
        let session = SessionHandle::open(demo).expect("the demo opens");
        let renderer = Renderer::new(FontLibrary::bundled(), AssetLoader::default());
        Shell::headless(Settings::default(), session, renderer)
    }

    #[test]
    fn the_arrange_commands_end_a_drag_in_progress() {
        let arrange: Vec<CommandId> = CommandId::ALL
            .iter()
            .copied()
            .filter(|id| id.category() == crate::commands::Category::Arrange)
            .collect();
        assert_eq!(arrange.len(), 9);
        for id in arrange {
            assert!(ends_a_canvas_drag(id), "{id:?} changes the document");
        }
    }

    #[test]
    fn use_as_mask_and_remove_mask_end_a_drag_in_progress() {
        for id in [CommandId::UseAsMask, CommandId::RemoveMask] {
            assert!(ends_a_canvas_drag(id), "{id:?} changes the document");
        }
    }

    #[test]
    fn a_rename_started_from_a_menu_shows_its_row() {
        let layer_rows_of = |shell: &Shell| {
            crate::editor::tree::layer_rows(
                shell.editor().document(),
                &shell.tree,
                &shell.layer_query,
            )
        };
        let title = NodeId::from("title");
        let mut shell = demo_shell();
        shell.editor_mut().selection.select(title.clone());
        shell.follow_selection();
        // The layers search hides every row, and the group around the title
        // is folded again after it was shown.
        shell.layer_query = "zzz".to_owned();
        let document = std::sync::Arc::clone(shell.editor().document());
        shell
            .tree
            .set_expanded(&document, &NodeId::from("card"), false);
        assert!(layer_rows_of(&shell).is_empty());

        shell.edit_command(&egui::Context::default(), CommandId::RenameLayer);
        assert_eq!(shell.renaming.as_ref().map(|(id, _)| id), Some(&title));
        assert!(
            layer_rows_of(&shell).iter().any(|row| row.id == title),
            "the field would be drawn in a row, and there is none"
        );
        assert!(shell.layer_query.is_empty());
    }

    fn span(shell: &Shell, id: &str) -> (f64, f64) {
        let document = shell.editor().document();
        document
            .get(&NodeId::from(id))
            .unwrap()
            .data
            .span()
            .unwrap()
    }

    #[test]
    fn zoom_to_fit_with_rulers_on_keeps_the_content_clear_of_the_strips() {
        let canvas = Rect::from_min_size(pos2(0.0, 0.0), vec2(1400.0, 900.0));
        let ruler = Theme::light().size.canvas_ruler;
        // A wide scene fills the room from side to side and a tall one from
        // top to bottom, so each shows where its edge may start.
        let wide = Rect::from_min_size(pos2(0.0, 0.0), vec2(4000.0, 100.0));
        let tall = Rect::from_min_size(pos2(0.0, 0.0), vec2(100.0, 4000.0));
        let corner = |rulers: bool, world: Rect| {
            let mut shell = demo_shell();
            shell.settings.view.rulers = rulers;
            shell.fit(canvas, world);
            shell.camera.world_to_screen(canvas, world.min)
        };
        let (on, off) = (corner(true, wide), corner(false, wide));
        assert!(
            on.x >= canvas.left() + ruler,
            "{on:?} is under the left ruler"
        );
        assert!(
            (on.x - off.x - ruler).abs() < 0.01,
            "{on:?} against {off:?}"
        );
        let (on, off) = (corner(true, tall), corner(false, tall));
        assert!(
            on.y >= canvas.top() + ruler,
            "{on:?} is under the top ruler"
        );
        assert!(
            (on.y - off.y - ruler).abs() < 0.01,
            "{on:?} against {off:?}"
        );
    }

    #[test]
    fn a_drag_of_several_bars_is_one_undo_step() {
        let mut shell = demo_shell();
        // A drag reports every moved bar each frame, then its end.
        for delta in [100.0, 250.0, 300.0] {
            for (key, start, end) in [("cardfade", 0.0, 500.0), ("cardslide", 0.0, 700.0)] {
                shell.timeline_event(TimelineEvent::BarMoved {
                    key: Key::new(key),
                    start: start + delta,
                    end: end + delta,
                });
            }
        }
        shell.timeline_event(TimelineEvent::EditFinished);
        assert_eq!(span(&shell, "cardfade"), (300.0, 800.0));
        assert_eq!(span(&shell, "cardslide"), (300.0, 1000.0));
        assert!(!shell.editor().in_gesture());
        assert_eq!(
            shell.editor().undo_label().as_deref(),
            Some("Undo Move action")
        );
        shell.editor_mut().undo().unwrap();
        assert_eq!(span(&shell, "cardfade"), (0.0, 500.0));
        assert_eq!(span(&shell, "cardslide"), (0.0, 700.0));
        assert_eq!(shell.editor().undo_label(), None);
    }

    #[test]
    fn resizing_a_bar_and_the_scene_are_steps_of_their_own() {
        let mut shell = demo_shell();
        for end in [600.0, 900.0] {
            shell.timeline_event(TimelineEvent::BarResized {
                key: Key::new("cardfade"),
                edge: crate::timeline::Edge::End,
                start: 0.0,
                end,
            });
        }
        shell.timeline_event(TimelineEvent::EditFinished);
        for duration in [5000.0, 6500.0] {
            shell.timeline_event(TimelineEvent::DurationChanged { duration });
        }
        shell.timeline_event(TimelineEvent::EditFinished);
        let artboard = NodeId::from("scene");
        assert_eq!(
            moshionly_core::eval::duration_of(shell.editor().document(), &artboard),
            Some(6500.0)
        );
        assert_eq!(span(&shell, "cardfade"), (0.0, 900.0));
        shell.editor_mut().undo().unwrap();
        assert_eq!(
            moshionly_core::eval::duration_of(shell.editor().document(), &artboard),
            Some(4000.0)
        );
        assert_eq!(span(&shell, "cardfade"), (0.0, 900.0), "a step of its own");
        shell.editor_mut().undo().unwrap();
        assert_eq!(span(&shell, "cardfade"), (0.0, 500.0));
    }

    #[test]
    fn selecting_bars_selects_their_layers_and_shows_the_animate_tab() {
        let mut shell = demo_shell();
        shell.timeline_event(TimelineEvent::SelectionChanged {
            bars: vec![Key::new("dotin"), Key::new("count")],
        });
        assert_eq!(
            shell.editor().selection.ids(),
            [NodeId::from("dot"), NodeId::from("raised")]
        );
        assert_eq!(shell.inspector_tab(), InspectorTab::Animate);
        // A layer chosen elsewhere lets go of actions that are not its own.
        shell.editor_mut().selection.select(NodeId::from("dot"));
        shell.follow_selection();
        assert_eq!(shell.editor().actions(), [NodeId::from("dotin")]);
        // Delete then removes the action, not the layer.
        shell.action_command(BarCommand::Delete);
        assert!(!shell.editor().document().contains(&NodeId::from("dotin")));
        assert!(shell.editor().document().contains(&NodeId::from("dot")));
    }

    #[test]
    fn what_shows_an_action_leaves_vibe_and_what_only_plays_does_not() {
        // Each of these shows an action's settings in the Animate tab.
        type Act = fn(&mut Shell);
        let shows: [(&str, Act); 4] = [
            ("a bar activated", |shell| {
                shell.timeline_event(TimelineEvent::BarActivated {
                    key: Key::new("dotin"),
                });
            }),
            ("bars selected", |shell| {
                shell.timeline_event(TimelineEvent::SelectionChanged {
                    bars: vec![Key::new("dotin")],
                });
            }),
            ("the sound's row clicked", |shell| {
                shell.timeline_event(TimelineEvent::GroupClicked {
                    key: Key::new(SOUND_GROUP),
                });
            }),
            ("a folder clicked", |shell| {
                let folder = card_folder(shell);
                shell.timeline_event(TimelineEvent::GroupClicked {
                    key: Key::new(folder.as_str()),
                });
            }),
        ];
        for (what, act) in shows {
            let mut shell = demo_shell();
            shell.show_vibe();
            assert!(shell.is_vibe_showing());
            act(&mut shell);
            assert!(!shell.is_vibe_showing(), "{what}");
            assert_eq!(shell.inspector_tab(), InspectorTab::Animate, "{what}");
        }

        // A layer's row on the timeline is only a change of selection.
        let mut shell = demo_shell();
        shell.show_vibe();
        shell.timeline_event(TimelineEvent::GroupClicked {
            key: Key::new("dot"),
        });
        assert!(shell.is_vibe_showing());
        assert_eq!(shell.editor().selection.ids(), [NodeId::from("dot")]);

        // Playing and moving the playhead make Animate the editing mode, and
        // leave the chat where it is.
        let mut shell = demo_shell();
        shell.show_vibe();
        shell.timeline_event(TimelineEvent::PlayheadMoved { time: 500.0 });
        assert_eq!(shell.inspector_tab(), InspectorTab::Animate);
        assert!(shell.is_vibe_showing());
        shell.inspector.tab = InspectorTab::Design;
        shell.set_playing(true);
        assert_eq!(shell.inspector_tab(), InspectorTab::Animate);
        assert!(shell.is_vibe_showing());
    }

    #[test]
    fn showing_and_leaving_vibe_keeps_the_editing_mode() {
        let mut shell = demo_shell();
        shell.inspector.tab = InspectorTab::Animate;
        let _ = shell.take_settings_changed();
        shell.show_vibe();
        assert!(shell.settings().panels.chat_open);
        assert!(shell.take_settings_changed(), "saved");
        // Already showing: nothing more to save.
        shell.show_vibe();
        assert!(!shell.take_settings_changed());
        assert_eq!(shell.inspector_tab(), InspectorTab::Animate);
        shell.show_inspector();
        assert!(!shell.is_vibe_showing());
        assert!(shell.take_settings_changed(), "saved");
        shell.show_inspector();
        assert!(!shell.take_settings_changed());
        assert_eq!(shell.inspector_tab(), InspectorTab::Animate);
    }

    /// The demo with the card's fade and slide in a folder. Returns the
    /// folder.
    fn card_folder(shell: &mut Shell) -> NodeId {
        let editor = shell.editor_mut();
        editor.set_actions([NodeId::from("cardfade"), NodeId::from("cardslide")]);
        let folder = editor.group_actions().unwrap();
        editor.set_actions([]);
        folder
    }

    #[test]
    fn a_folder_clicked_on_the_timeline_is_deleted_whole() {
        let mut shell = demo_shell();
        let folder = card_folder(&mut shell);
        shell.timeline_event(TimelineEvent::GroupClicked {
            key: Key::new(folder.as_str()),
        });
        assert_eq!(shell.inspector_tab(), InspectorTab::Animate);
        assert_eq!(shell.editor().selection.ids(), [NodeId::from("card")]);
        // The folder stays selected with its layer.
        shell.follow_selection();
        assert_eq!(shell.editor().actions().len(), 3);
        assert_eq!(shell.editor().actions()[0], folder);
        assert!(shell.run(&Context::default(), CommandId::Delete));
        let document = shell.editor().document();
        for gone in [folder.as_str(), "cardfade", "cardslide"] {
            assert!(!document.contains(&NodeId::from(gone)), "{gone}");
        }
        assert!(document.contains(&NodeId::from("card")), "not the layer");
        assert_eq!(
            shell.editor().undo_label().as_deref(),
            Some("Undo Delete folder")
        );
    }

    #[test]
    fn deleting_a_layer_takes_the_folders_it_empties() {
        let mut shell = demo_shell();
        let folder = card_folder(&mut shell);
        shell.editor_mut().selection.select(NodeId::from("card"));
        shell.delete_selection();
        let document = shell.editor().document();
        assert!(!document.contains(&NodeId::from("card")));
        assert!(!document.contains(&folder));
        shell.editor_mut().undo().unwrap();
        assert!(shell.editor().document().contains(&folder));
    }

    #[test]
    fn the_sound_plays_jumps_and_stops_with_playback() {
        use crate::audio::{AudioCall, SilentAudio};
        let mut shell = demo_shell();
        let out = SilentAudio::recording();
        shell.set_audio(Box::new(out.clone()));
        let ctx = Context::default();
        shell.now = 10.0;
        shell.set_playing(true);
        shell.now = 10.1;
        shell.advance_playback(&ctx);
        assert!((shell.editor().playhead() - 100.0).abs() < 1e-6);
        // A click on the ruler while playing: the sound jumps there.
        shell.timeline_event(TimelineEvent::PlayheadMoved { time: 2000.0 });
        shell.now = 10.2;
        shell.advance_playback(&ctx);
        // Past the end of the 4 second scene, the loop starts over.
        shell.now = 12.5;
        shell.advance_playback(&ctx);
        assert!((shell.editor().playhead() - 300.0).abs() < 1e-6);
        shell.set_playing(false);
        // Paused, the playhead moves without sound.
        shell.timeline_event(TimelineEvent::PlayheadMoved { time: 1000.0 });
        shell.advance_playback(&ctx);
        // Leaving the Animate tab stops playback and its sound.
        shell.set_playing(true);
        shell.inspector.tab = InspectorTab::Design;
        shell.advance_playback(&ctx);
        assert!(!shell.is_playing());
        shell.prepare_to_quit();
        let calls = out.calls();
        assert_eq!(calls.len(), 8, "{calls:?}");
        assert_eq!(
            calls[..4],
            [
                AudioCall::Play(0.0),
                // The demo has no sound: its track is silence.
                AudioCall::Track(None),
                // It loops, and the sound starts over with it.
                AudioCall::Loop(Some(4000.0)),
                AudioCall::Seek(2000.0),
            ]
        );
        // Silent output cannot say what is heard, so the window's clock
        // starts the loop over, and the sound jumps with it.
        assert!(
            matches!(calls[4], AudioCall::Seek(at) if (at - 300.0).abs() < 1e-6),
            "{calls:?}"
        );
        assert_eq!(
            calls[5..],
            [AudioCall::Stop, AudioCall::Play(1000.0), AudioCall::Stop]
        );
    }

    /// A shell on a scene with a video and a song.
    fn media_shell() -> Shell {
        let document = moshionly_core::io::parse(
            r##"{"format":"moshionly","version":3,"name":"Media","nodes":[
            {"id":"ab","parent":null,"index":"a0","type":"artboard","duration":5000},
            {"id":"film","parent":"ab","index":"a0","type":"video","source":"/no/film.mp4",
             "start":1000,"end":3000,"trim_start":500},
            {"id":"song","parent":"ab","index":"a0","type":"audio","source":"/no/song.mp3",
             "start":0,"end":2000}
            ]}"##,
        )
        .unwrap();
        let renderer = Renderer::new(FontLibrary::bundled(), AssetLoader::default());
        Shell::headless(
            Settings::default(),
            SessionHandle::from_document(document),
            renderer,
        )
    }

    fn clip(shell: &Shell, id: &str) -> moshionly_core::model::ClipTiming {
        *shell
            .editor()
            .document()
            .get(&NodeId::from(id))
            .unwrap()
            .data
            .clip()
            .unwrap()
    }

    #[test]
    fn dragging_a_clip_moves_or_trims_it_in_one_step() {
        use crate::timeline::Edge;
        let mut shell = media_shell();
        for start in [1100.0, 1200.0] {
            shell.timeline_event(TimelineEvent::BarMoved {
                key: Key::new("film/clip"),
                start,
                end: start + 2000.0,
            });
        }
        shell.timeline_event(TimelineEvent::EditFinished);
        let film = clip(&shell, "film");
        assert_eq!(
            (film.start, film.end, film.trim_start),
            (1200.0, 3200.0, 500.0)
        );
        assert_eq!(
            shell.editor().undo_label().as_deref(),
            Some("Undo Move clip")
        );
        // The left edge trims: the file's moments stay where they were.
        shell.timeline_event(TimelineEvent::BarResized {
            key: Key::new("film/clip"),
            edge: Edge::Start,
            start: 1500.0,
            end: 3200.0,
        });
        shell.timeline_event(TimelineEvent::EditFinished);
        let film = clip(&shell, "film");
        assert_eq!(
            (film.start, film.end, film.trim_start),
            (1500.0, 3200.0, 800.0)
        );
        // A sound's right edge changes its end.
        shell.timeline_event(TimelineEvent::BarResized {
            key: Key::new("song"),
            edge: Edge::End,
            start: 0.0,
            end: 2600.0,
        });
        shell.timeline_event(TimelineEvent::EditFinished);
        assert_eq!(clip(&shell, "song").end, 2600.0);
        assert_eq!(
            shell.editor().undo_label().as_deref(),
            Some("Undo Trim clip")
        );
        for _ in 0..3 {
            shell.editor_mut().undo().unwrap();
        }
        let film = clip(&shell, "film");
        assert_eq!(
            (film.start, film.end, film.trim_start),
            (1000.0, 3000.0, 500.0)
        );
        assert_eq!(clip(&shell, "song").end, 2000.0);
    }

    #[test]
    fn sound_is_selected_on_its_own_and_a_clip_selects_its_video() {
        let mut shell = media_shell();
        shell.editor_mut().selection.select(NodeId::from("film"));
        shell.follow_selection();
        shell.timeline_event(TimelineEvent::SelectionChanged {
            bars: vec![Key::new("song")],
        });
        assert!(shell.editor().selection.is_empty());
        assert_eq!(shell.editor().actions(), [NodeId::from("song")]);
        assert_eq!(shell.inspector_tab(), InspectorTab::Animate);
        // Sound stays selected while no layer is.
        shell.follow_selection();
        assert_eq!(shell.editor().actions(), [NodeId::from("song")]);
        // A video's clip selects the video.
        shell.timeline_event(TimelineEvent::SelectionChanged {
            bars: vec![Key::new("film/clip")],
        });
        assert_eq!(shell.editor().selection.ids(), [NodeId::from("film")]);
        assert!(shell.editor().actions().is_empty());
        // The Sound row selects all the sound.
        shell.timeline_event(TimelineEvent::GroupClicked {
            key: Key::new(SOUND_GROUP),
        });
        assert_eq!(shell.editor().actions(), [NodeId::from("song")]);
        assert!(shell.editor().selection.is_empty());
        // Delete then takes the sound away.
        assert!(shell.run(&Context::default(), CommandId::Delete));
        assert!(!shell.editor().document().contains(&NodeId::from("song")));
    }

    #[test]
    fn delete_removes_the_sound_chosen_after_a_guide_not_the_guide() {
        let document = moshionly_core::io::parse(
            r##"{"format":"moshionly","version":5,"name":"Media","nodes":[
            {"id":"ab","parent":null,"index":"a0","type":"artboard","duration":5000,
             "guides":[{"axis":"vertical","position":96}]},
            {"id":"song","parent":"ab","index":"a0","type":"audio","source":"/no/song.mp3",
             "start":0,"end":2000}
            ]}"##,
        )
        .unwrap();
        type Choose = fn(&mut Shell);
        let chosen: [(&str, Choose); 2] = [
            ("the Sound row", |shell| {
                shell.timeline_event(TimelineEvent::GroupClicked {
                    key: Key::new(SOUND_GROUP),
                });
            }),
            ("the sound's bar", |shell| {
                shell.timeline_event(TimelineEvent::SelectionChanged {
                    bars: vec![Key::new("song")],
                });
            }),
        ];
        for (what, choose) in chosen {
            let renderer = Renderer::new(FontLibrary::bundled(), AssetLoader::default());
            let mut shell = Shell::headless(
                Settings::default(),
                SessionHandle::from_document(document.clone()),
                renderer,
            );
            let scene = NodeId::from("ab");
            shell.selected_guide = Some(GuideRef {
                scene: scene.clone(),
                index: 0,
            });
            choose(&mut shell);
            assert!(shell.selected_guide().is_none(), "{what}");
            assert!(shell.run(&Context::default(), CommandId::Delete));
            assert!(
                !shell.editor().document().contains(&NodeId::from("song")),
                "{what}: the sound goes"
            );
            assert_eq!(shell.editor().guides_of(&scene).len(), 1, "{what}");
        }
    }

    #[test]
    fn deleting_a_clip_from_the_timeline_deletes_its_video() {
        let mut shell = media_shell();
        shell.timeline_event(TimelineEvent::SelectionChanged {
            bars: vec![Key::new("film/clip")],
        });
        shell.timeline_event(TimelineEvent::Command {
            command: BarCommand::Delete,
        });
        assert!(!shell.editor().document().contains(&NodeId::from("film")));
        // With nothing selected, nothing goes.
        shell.timeline_event(TimelineEvent::Command {
            command: BarCommand::Delete,
        });
        assert!(shell.editor().document().contains(&NodeId::from("song")));
    }

    /// The actions on `layer`: type and span, by start time.
    fn actions_on(shell: &Shell, layer: &str) -> Vec<(moshionly_core::NodeType, (f64, f64))> {
        shell
            .editor()
            .document()
            .animations_targeting(&NodeId::from(layer))
            .iter()
            .map(|node| (node.node_type(), node.data.span().unwrap()))
            .collect()
    }

    fn toast_texts(shell: &Shell) -> Vec<String> {
        shell
            .toasts
            .iter()
            .map(|toast| toast.text.clone())
            .collect()
    }

    /// Selects the bars of `actions` on the timeline, as clicking them does.
    fn click_bars(shell: &mut Shell, actions: &[&str]) {
        shell.timeline_event(TimelineEvent::SelectionChanged {
            bars: actions.iter().copied().map(Key::new).collect(),
        });
    }

    #[test]
    fn actions_copied_on_the_timeline_are_pasted_onto_another_layer() {
        use moshionly_core::NodeType;
        let mut shell = demo_shell();
        let ctx = Context::default();
        click_bars(&mut shell, &["cardfade", "cardslide"]);
        shell.update_commands();
        // The card is selected too, but the bars were clicked last: Copy
        // takes the actions, not the card.
        assert!(shell.run(&ctx, CommandId::Copy));
        assert_eq!(
            shell.clipboard_kind,
            Some(crate::editor::clipboard::Kind::Actions)
        );
        // Another layer: the actions are let go, and Paste puts copies
        // onto it, the earliest at the playhead.
        shell.editor_mut().selection.select(NodeId::from("accent"));
        shell.follow_selection();
        assert!(shell.editor().actions().is_empty());
        shell.editor_mut().set_playhead(1000.0);
        assert!(shell.run(&ctx, CommandId::Paste));
        assert_eq!(
            actions_on(&shell, "accent"),
            [
                (NodeType::FadeIn, (1000.0, 1500.0)),
                (NodeType::SlideIn, (1000.0, 1700.0))
            ]
        );
        assert_eq!(shell.editor().actions().len(), 2, "the copies are selected");
        assert_eq!(shell.inspector_tab(), InspectorTab::Animate);
        assert!(toast_texts(&shell).is_empty());
        // One undo takes both away.
        shell.editor_mut().undo().unwrap();
        assert!(actions_on(&shell, "accent").is_empty());
        // The card kept its own.
        assert_eq!(actions_on(&shell, "card").len(), 2);
    }

    #[test]
    fn pasting_with_an_action_selected_goes_onto_its_layer() {
        let mut shell = demo_shell();
        let ctx = Context::default();
        click_bars(&mut shell, &["dotin"]);
        assert!(shell.run(&ctx, CommandId::Copy));
        shell.editor_mut().set_playhead(300.0);
        assert!(shell.run(&ctx, CommandId::Paste));
        let on_dot = actions_on(&shell, "dot");
        assert_eq!(on_dot.len(), 2);
        assert_eq!(
            on_dot[0].1,
            (300.0, 900.0),
            "at the playhead, as long as it was"
        );
        // With nothing selected there is nowhere to paste.
        shell.editor_mut().selection.clear();
        shell.editor_mut().set_actions([]);
        assert!(shell.run(&ctx, CommandId::Paste), "with nothing selected");
        assert!(
            toast_texts(&shell)
                .last()
                .unwrap()
                .starts_with("Select a layer")
        );
    }

    #[test]
    fn cut_takes_the_actions_away_and_paste_brings_them_back_elsewhere() {
        use moshionly_core::NodeType;
        let mut shell = demo_shell();
        let ctx = Context::default();
        click_bars(&mut shell, &["cardslide"]);
        assert!(shell.run(&ctx, CommandId::Cut));
        assert!(
            !shell
                .editor()
                .document()
                .contains(&NodeId::from("cardslide"))
        );
        assert!(shell.editor().document().contains(&NodeId::from("card")));
        shell.editor_mut().selection.select(NodeId::from("dot"));
        shell.follow_selection();
        shell.editor_mut().set_playhead(100.0);
        assert!(shell.run(&ctx, CommandId::Paste));
        assert!(
            actions_on(&shell, "dot").contains(&(NodeType::SlideIn, (100.0, 800.0))),
            "{:?}",
            actions_on(&shell, "dot")
        );
    }

    /// Adds a song to the demo's scene, which no layer owns.
    fn add_song(shell: &mut Shell) {
        let song = moshionly_core::Node::from_value(serde_json::json!({
            "id": "song", "parent": "scene", "index": "a9", "type": "audio",
            "source": "/no/song.mp3", "start": 0, "end": 3000
        }))
        .unwrap();
        shell
            .editor_mut()
            .apply("Add sound", &[moshionly_core::Edit::add(song)])
            .unwrap();
    }

    #[test]
    fn cut_takes_away_only_the_actions_it_copied_and_not_the_sound() {
        let mut shell = demo_shell();
        let ctx = Context::default();
        add_song(&mut shell);
        let has = |shell: &Shell, id: &str| shell.editor().document().contains(&NodeId::from(id));
        // A fade and the sound are selected: the fade is cut, the sound,
        // which cannot be copied, stays.
        click_bars(&mut shell, &["cardfade", "song"]);
        assert!(shell.run(&ctx, CommandId::Cut));
        assert!(!has(&shell, "cardfade"));
        assert!(has(&shell, "song"), "sound is not on the clipboard");
        assert!(has(&shell, "cardslide"));
        let text = shell.clipboard.clone().unwrap();
        let Ok(crate::editor::clipboard::Pasted::Actions(copied)) =
            crate::editor::clipboard::read_any(&text)
        else {
            panic!("not actions");
        };
        assert_eq!(copied.len(), 1);
        // One undo brings back the fade alone.
        shell.editor_mut().undo().unwrap();
        assert!(has(&shell, "cardfade") && has(&shell, "song"));
        // With only the sound selected there is nothing to cut.
        click_bars(&mut shell, &["song"]);
        assert!(shell.run(&ctx, CommandId::Cut));
        assert!(has(&shell, "song"));
        assert!(
            toast_texts(&shell)
                .last()
                .unwrap()
                .starts_with("There is no action")
        );
    }

    #[test]
    fn copy_follows_what_was_touched_last_on_the_timeline_or_among_the_layers() {
        use crate::editor::clipboard::Kind;
        let mut shell = demo_shell();
        let ctx = Context::default();
        // Each step is a frame: the shell notices the selection in it.
        let frame = |shell: &mut Shell| shell.follow_selection();
        click_bars(&mut shell, &["titlein"]);
        frame(&mut shell);
        assert!(shell.run(&ctx, CommandId::Copy));
        assert_eq!(shell.clipboard_kind, Some(Kind::Actions));
        // Select all, then Shift-click and a marquee, are about the
        // layers, though the action's layer is among them.
        assert!(shell.run(&ctx, CommandId::SelectAll));
        frame(&mut shell);
        assert_eq!(shell.editor().actions(), [NodeId::from("titlein")]);
        assert!(shell.run(&ctx, CommandId::Copy));
        assert_eq!(shell.clipboard_kind, Some(Kind::Layers));
        for how in 0..2 {
            click_bars(&mut shell, &["titlein"]);
            frame(&mut shell);
            assert!(shell.run(&ctx, CommandId::Copy));
            assert_eq!(shell.clipboard_kind, Some(Kind::Actions), "bar {how}");
            if how == 0 {
                shell.editor_mut().selection.toggle(NodeId::from("accent"));
            } else {
                let both = [NodeId::from("title"), NodeId::from("dot")];
                shell.editor_mut().selection.set(both);
            }
            frame(&mut shell);
            assert!(shell.run(&ctx, CommandId::Copy));
            assert_eq!(shell.clipboard_kind, Some(Kind::Layers), "layers {how}");
        }
        // An action chosen in the Animate tab is the last touch too.
        shell.editor_mut().set_actions([NodeId::from("cardfade")]);
        frame(&mut shell);
        assert!(shell.run(&ctx, CommandId::Copy));
        assert_eq!(shell.clipboard_kind, Some(Kind::Actions));
    }

    #[test]
    fn pasting_actions_or_easing_ends_a_drag_on_the_timeline() {
        let ctx = Context::default();
        for (copy, paste) in [
            (CommandId::CopyActions, CommandId::PasteActions),
            (CommandId::CopyEasing, CommandId::PasteEasing),
        ] {
            let mut shell = demo_shell();
            click_bars(&mut shell, &["dotin"]);
            assert!(shell.run(&ctx, copy));
            click_bars(&mut shell, &["cardfade"]);
            shell.timeline_event(TimelineEvent::BarMoved {
                key: Key::new("cardfade"),
                start: 100.0,
                end: 600.0,
            });
            assert!(shell.editor().in_gesture());
            assert!(shell.run(&ctx, paste));
            assert!(!shell.editor().in_gesture(), "{paste:?}");
            shell.timeline_event(TimelineEvent::EditFinished);
            // The paste is a step of its own: one undo leaves the move.
            let label = shell.editor().undo_label();
            assert!(label.as_deref().unwrap().starts_with("Undo Paste"));
            shell.editor_mut().undo().unwrap();
            assert_eq!(span(&shell, "cardfade"), (100.0, 600.0), "{paste:?}");
            assert_eq!(
                shell.editor().undo_label().as_deref(),
                Some("Undo Move action")
            );
        }
    }

    #[test]
    fn what_does_not_fit_the_layer_is_left_out_and_said() {
        use moshionly_core::NodeType;
        let mut shell = demo_shell();
        let ctx = Context::default();
        // A text animation does not work on a rectangle.
        click_bars(&mut shell, &["titlein"]);
        assert!(shell.run(&ctx, CommandId::Copy));
        shell.editor_mut().selection.select(NodeId::from("accent"));
        shell.follow_selection();
        let label = shell.editor().undo_label();
        assert!(shell.run(&ctx, CommandId::Paste));
        assert!(actions_on(&shell, "accent").is_empty());
        assert_eq!(shell.editor().undo_label(), label, "nothing was done");
        assert_eq!(
            toast_texts(&shell),
            ["That action doesn't work on that layer."]
        );
        // Some fit and some do not: the fit are pasted, and the count said.
        click_bars(&mut shell, &["titlein", "cardfade"]);
        assert!(shell.run(&ctx, CommandId::Copy));
        shell.editor_mut().selection.select(NodeId::from("accent"));
        shell.follow_selection();
        assert!(shell.run(&ctx, CommandId::Paste));
        assert_eq!(actions_on(&shell, "accent").len(), 1);
        assert_eq!(actions_on(&shell, "accent")[0].0, NodeType::FadeIn);
        assert_eq!(
            toast_texts(&shell).last().unwrap(),
            "1 action was left out: it doesn't work on that layer."
        );
    }

    #[test]
    fn copy_actions_on_a_layer_takes_all_of_its_actions() {
        let mut shell = demo_shell();
        let ctx = Context::default();
        shell.editor_mut().selection.select(NodeId::from("card"));
        shell.update_commands();
        assert!(shell.commands.is_enabled(CommandId::CopyActions));
        assert!(shell.run(&ctx, CommandId::CopyActions));
        let text = shell.clipboard.clone().unwrap();
        let Ok(crate::editor::clipboard::Pasted::Actions(copied)) =
            crate::editor::clipboard::read_any(&text)
        else {
            panic!("not actions");
        };
        assert_eq!(copied.len(), 2, "the fade and the slide");
        // Layers copied are not actions: Paste actions says so.
        assert!(shell.run(&ctx, CommandId::Copy));
        assert_eq!(
            shell.clipboard_kind,
            Some(crate::editor::clipboard::Kind::Layers)
        );
        shell.editor_mut().selection.select(NodeId::from("accent"));
        assert!(shell.run(&ctx, CommandId::PasteActions));
        assert_eq!(
            toast_texts(&shell).last().unwrap(),
            "What you copied is layers. Copy some actions first."
        );
        assert!(actions_on(&shell, "accent").is_empty());
        // A layer with no actions has none to copy.
        shell.editor_mut().selection.select(NodeId::from("accent"));
        shell.update_commands();
        assert!(!shell.commands.is_enabled(CommandId::CopyActions));
        assert!(shell.run(&ctx, CommandId::CopyActions));
        assert_eq!(
            shell.clipboard_kind,
            Some(crate::editor::clipboard::Kind::Layers)
        );
        assert!(
            toast_texts(&shell)
                .last()
                .unwrap()
                .starts_with("There is no action")
        );
    }

    #[test]
    fn easing_is_copied_from_one_action_and_pasted_onto_others() {
        use moshionly_core::{Easing, Edit};
        let mut shell = demo_shell();
        let ctx = Context::default();
        let bounce = Easing::Bounce { intensity: 80.0 };
        shell
            .editor_mut()
            .apply(
                "Set",
                &[Edit::set(
                    "dotin",
                    "easing",
                    serde_json::to_value(bounce).unwrap(),
                )],
            )
            .unwrap();
        let easing = |shell: &Shell, id: &str| {
            shell
                .editor()
                .document()
                .get(&NodeId::from(id))
                .unwrap()
                .data
                .easing()
                .copied()
        };
        // Nothing to paste yet, and nothing selected to copy from.
        click_bars(&mut shell, &["cardfade", "cardslide"]);
        shell.update_commands();
        assert!(shell.commands.is_enabled(CommandId::CopyEasing));
        assert!(!shell.commands.is_enabled(CommandId::PasteEasing));
        assert_eq!(
            shell.commands.disabled_reason(CommandId::PasteEasing),
            Some("Copy an easing first.")
        );
        click_bars(&mut shell, &["dotin"]);
        assert!(shell.run(&ctx, CommandId::CopyEasing));
        assert_eq!(
            shell.clipboard_kind,
            Some(crate::editor::clipboard::Kind::Easing)
        );
        click_bars(&mut shell, &["cardfade", "cardslide"]);
        shell.update_commands();
        assert!(shell.commands.is_enabled(CommandId::PasteEasing));
        assert!(shell.run(&ctx, CommandId::PasteEasing));
        assert_eq!(easing(&shell, "cardfade"), Some(bounce));
        assert_eq!(easing(&shell, "cardslide"), Some(bounce));
        assert_eq!(
            shell.editor().undo_label().as_deref(),
            Some("Undo Paste easing")
        );
        // One step for both.
        shell.editor_mut().undo().unwrap();
        assert_ne!(easing(&shell, "cardfade"), Some(bounce));
        assert_ne!(easing(&shell, "cardslide"), Some(bounce));
        // Paste does the same with an easing on the clipboard.
        assert!(shell.run(&ctx, CommandId::Paste));
        assert_eq!(easing(&shell, "cardfade"), Some(bounce));
        // With no action selected it asks for one.
        shell.editor_mut().selection.clear();
        shell.editor_mut().set_actions([]);
        assert!(shell.run(&ctx, CommandId::PasteEasing));
        assert_eq!(
            toast_texts(&shell).last().unwrap(),
            "Select the actions to give that easing to."
        );
        // Copying an easing from a layer's actions takes none of them.
        shell.editor_mut().selection.select(NodeId::from("card"));
        shell.update_commands();
        assert!(!shell.commands.is_enabled(CommandId::CopyEasing));
    }

    #[test]
    fn a_new_document_has_nothing_to_save() {
        let session = untitled_session();
        assert!(!session.read(|s| s.has_unsaved_changes()));
        assert_eq!(session.path(), None);
    }

    #[test]
    fn a_new_document_has_one_square_artboard() {
        let document = new_document();
        assert_eq!(document.name, "Untitled");
        let artboards = document.artboards();
        assert_eq!(artboards.len(), 1);
        let artboard = document.get(&artboards[0]).unwrap();
        let layer = artboard.layer().unwrap();
        assert_eq!((layer.width, layer.height), (1080.0, 1080.0));
        assert_eq!(artboard.name(), "Scene 1");
    }
}
