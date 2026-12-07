//! Home and the projects on it: going there and back, new projects that
//! get their file in the Projects folder at once, and renaming, copying,
//! showing and trashing project files, the open one included.
//!
//! Home is a page of its own, drawn instead of the editor. The project
//! stays open behind it: nothing is closed by going Home, and the editor's
//! shortcuts do nothing while it shows (only New, Open and Escape, which
//! goes back, are Home's).

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

use egui::{Context, Key, Modifiers, RichText, Ui, ViewportCommand};
use moshionly_render::FontLibrary;

use super::{FileAction, Shell, ShellOutput, new_document};
use crate::{
    commands::CommandId,
    dialogs::is_project,
    editor::assets::same_file,
    home::{
        self, Desktop, HomeAction, HomeView, NoDesktop, Project, Thumbnails, Written, name_of,
        trash_name,
    },
    theme::Theme,
    widgets::{ButtonKind, ModalFrame, NameEdit, TextButton, Toast, modal_footer},
};

/// What the thread that moves a project to the Trash tells back.
struct Trashed {
    path: PathBuf,
    /// The name the person knew the project by.
    name: String,
    result: Result<(), String>,
}

/// What the shell keeps for Home.
pub(super) struct HomeState {
    /// Home shows instead of the editor.
    pub showing: bool,
    /// There is a project open behind Home to go back to.
    pub back: bool,
    /// What is typed into Home's search field.
    pub query: String,
    /// The projects listed, newest first, as of the last look.
    pub projects: Vec<Project>,
    /// The card whose name is being changed.
    pub renaming: Option<(PathBuf, NameEdit)>,
    /// The project waiting for "Move to Trash?" to be answered.
    pub trashing: Option<PathBuf>,
    /// The cards' pictures.
    pub thumbnails: Thumbnails,
    /// Where projects and the cache live, the file manager, the Trash.
    pub desktop: Arc<dyn Desktop>,
    /// The way back from the threads that move projects to the Trash.
    trashed: (Sender<Trashed>, Receiver<Trashed>),
    /// The projects being moved to the Trash right now.
    moving: Vec<PathBuf>,
    /// The window, to wake it when a project was moved.
    ctx: Option<Context>,
    /// A project New made, with what its file held then and the document's
    /// revision: while the window's project is still at that revision and
    /// the file still holds exactly that, nothing was ever done to it, and
    /// leaving it removes its file again.
    pub fresh: Option<(Written, u64)>,
}

impl HomeState {
    /// Home, not showing, drawing thumbnails with `fonts`.
    pub fn new(fonts: FontLibrary) -> Self {
        Self {
            showing: false,
            back: false,
            query: String::new(),
            projects: Vec::new(),
            renaming: None,
            trashing: None,
            thumbnails: Thumbnails::new(fonts),
            desktop: Arc::new(NoDesktop),
            trashed: channel(),
            moving: Vec::new(),
            ctx: None,
            fresh: None,
        }
    }
}

impl Shell {
    /// Says where projects and the app's cache live and how to reach the
    /// file manager and the Trash: the app gives the computer's own; until
    /// then new projects stay unsaved and nothing is cached or deleted.
    pub fn set_desktop(&mut self, desktop: Box<dyn Desktop>) {
        self.home.thumbnails.set_cache(desktop.cache_folder());
        self.set_recovery_folder(desktop.recovery_folder());
        self.home.desktop = Arc::from(desktop);
    }

    /// How the window starts: on `project` when one is given and it opens,
    /// and on Home otherwise.
    pub fn start(&mut self, project: Option<&Path>) {
        if let Some(project) = project {
            self.open_path(project);
        }
        if self.editor.session().path().is_none() {
            self.go_home();
            // The blank project made at start is nothing to go back to.
            self.home.back = false;
        }
    }

    /// Whether Home shows instead of the editor.
    pub fn is_home_showing(&self) -> bool {
        self.home.showing
    }

    /// The window's title: the app's name on Home, and otherwise the
    /// project's name, marked when it has unsaved changes.
    pub fn window_title(&self) -> String {
        if self.home.showing {
            crate::APP_NAME.to_owned()
        } else {
            crate::app::window_title(&self.project_name(), self.editor.has_unsaved_changes())
        }
    }

    /// Shows Home. The open project stays open behind it, to go back to.
    pub fn go_home(&mut self) {
        self.finish_work_in_progress();
        self.pause();
        self.actions.close();
        self.close_name_fields();
        self.home.back = true;
        self.home.showing = true;
        self.refresh_home();
    }

    /// Goes back from Home to the project open behind it, when there is
    /// one.
    pub fn leave_home(&mut self) {
        if self.home.back {
            self.home.showing = false;
            self.close_name_fields();
            self.home.trashing = None;
        }
    }

    /// Closes every field for changing a name: the project's in the top
    /// bar, a scene's on the canvas and a card's on Home. A field names one
    /// project or scene, so none may outlive the document it was opened
    /// on: this runs whenever the document is replaced, when Home is left
    /// or shown, and when Home's list is rebuilt.
    pub(super) fn close_name_fields(&mut self) {
        self.project_rename = None;
        self.scene_rename = None;
        self.home.renaming = None;
    }

    /// The projects Home lists, newest first.
    pub fn home_projects(&self) -> &[Project] {
        &self.home.projects
    }

    /// What is typed into Home's search field.
    pub fn home_query_mut(&mut self) -> &mut String {
        &mut self.home.query
    }

    /// Waits until the thumbnails Home asked for have arrived, or `limit`
    /// has passed, and says whether they all did. For tests and
    /// screenshots; the window never waits.
    pub fn wait_for_home_pictures(&mut self, ctx: &Context, limit: Duration) -> bool {
        self.home.thumbnails.wait(ctx, limit)
    }

    /// Looks at the Projects folder and the recent files again. A recent
    /// file that is gone is dropped quietly.
    fn refresh_home(&mut self) {
        // The cards are made again: a card's name field would be on a
        // card that may be gone or changed.
        self.home.renaming = None;
        let before = self.settings.recent.len();
        self.settings.recent.retain(|path| path.is_file());
        if self.settings.recent.len() != before {
            self.settings_changed = true;
        }
        let folder = self.home.desktop.projects_folder();
        self.home.projects = home::list_projects(folder.as_deref(), &self.settings.recent);
        let keep: Vec<_> = self
            .home
            .projects
            .iter()
            .map(|project| (project.path.clone(), project.modified))
            .collect();
        self.home.thumbnails.retain(&keep);
    }

    /// Draws Home over the whole window and carries out what was asked
    /// there.
    pub(super) fn show_home(&mut self, ui: &mut Ui) -> ShellOutput {
        let ctx = ui.ctx().clone();
        self.home.ctx = Some(ctx.clone());
        // Escape belongs to a menu, a field or a dialog before it means
        // "back".
        let overlay = egui::Popup::is_any_open(&ctx)
            || self.pending.is_some()
            || self.is_recovery_asking()
            || self.path_prompt.is_some()
            || self.home.trashing.is_some()
            || self.home.renaming.is_some();
        self.home.thumbnails.poll(&ctx);
        self.dropped_projects(&ctx);

        let fullscreen = ctx.input(|i| i.viewport().fullscreen == Some(true));
        let back_to = self.home.back.then(|| self.project_name());
        let now = self.home.desktop.now();
        let actions = {
            let state = &mut self.home;
            home::home_page(
                ui,
                ctx.content_rect(),
                HomeView {
                    projects: &state.projects,
                    query: &mut state.query,
                    renaming: &mut state.renaming,
                    back_to: back_to.as_deref(),
                    now,
                    thumbnails: &mut state.thumbnails,
                    leading_inset: self.title_inset.filter(|_| !fullscreen).unwrap_or(0.0),
                    drags_window: self.title_inset.is_some(),
                },
            )
        };
        for action in actions {
            match action {
                HomeAction::DragWindow => ctx.send_viewport_cmd(ViewportCommand::StartDrag),
                HomeAction::ToggleMaximized => {
                    let maximized = ctx.input(|i| i.viewport().maximized == Some(true));
                    ctx.send_viewport_cmd(ViewportCommand::Maximized(!maximized));
                }
                action => self.home_action(action),
            }
        }

        self.trash_prompt(&ctx);
        let theme = Theme::of_ctx(&ctx);
        let anchor = ctx.content_rect().center_bottom() - egui::vec2(0.0, theme.space.xxl);
        self.toasts.show(&ctx, anchor);
        self.unsaved_prompt(&ctx);
        self.recovery_prompt(&ctx);
        self.path_prompt(&ctx);
        // An answer the AI is writing goes on behind Home.
        self.poll_hidden_chat(&ctx);
        self.home_keys(&ctx, overlay);
        self.typed_last_frame = !self.keyboard(&ctx).is_editor();
        if self.toasts.has_new() {
            ctx.request_repaint();
        }
        ShellOutput {
            commands: Vec::new(),
            close_window: self.closing,
        }
    }

    /// Home's keys: New and Open (as everywhere, also while the search
    /// field has the keyboard), and Escape, which goes back to the open
    /// project. Nothing else: the editor's shortcuts must not reach the
    /// project behind Home.
    fn home_keys(&mut self, ctx: &Context, overlay: bool) {
        let asking = self.pending.is_some()
            || self.is_recovery_asking()
            || self.path_prompt.is_some()
            || self.home.trashing.is_some();
        let pressed = |id: CommandId| {
            id.shortcut()
                .is_some_and(|shortcut| ctx.input_mut(|i| i.consume_shortcut(&shortcut)))
        };
        if !asking && pressed(CommandId::NewProject) {
            self.request(FileAction::New);
        } else if !asking && pressed(CommandId::OpenProject) {
            self.request(FileAction::Open(None));
        }
        let free = !overlay && !self.typed_last_frame && self.keyboard(ctx).is_editor();
        if free && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
            self.leave_home();
        }
    }

    /// A project dropped on Home is opened.
    fn dropped_projects(&mut self, ctx: &Context) {
        let dropped = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .map(|file| file.path().to_owned())
                .find(|path| is_project(path))
        });
        if let Some(path) = dropped {
            self.home_action(HomeAction::Open(Some(path)));
        }
    }

    /// Carries out what was asked for on Home. The window's own requests
    /// (dragging it, maximising it) are the page's to handle.
    pub fn home_action(&mut self, action: HomeAction) {
        match action {
            HomeAction::New => self.request(FileAction::New),
            // The project already open: back to it as it is, unsaved
            // changes and all.
            HomeAction::Open(Some(path)) if self.is_open(&path) => {
                self.home.back = true;
                self.leave_home();
            }
            HomeAction::Open(path) => self.request(FileAction::Open(path)),
            HomeAction::Back => self.leave_home(),
            HomeAction::Rename(path, name) => {
                let unchanged = name.trim() == self.card_name(&path);
                match if unchanged {
                    Ok(())
                } else {
                    self.rename_project(&path, &name)
                } {
                    Ok(()) => self.home.renaming = None,
                    Err(note) => {
                        if let Some((_, edit)) = self.home.renaming.as_mut() {
                            edit.note = Some(note);
                        }
                    }
                }
            }
            HomeAction::Duplicate(path) => self.duplicate_project(&path),
            HomeAction::Reveal(path) => {
                if let Err(why) = self.home.desktop.reveal(&path) {
                    self.toasts.push(Toast::error(format!(
                        "Couldn’t show “{}”: {}.",
                        self.card_name(&path),
                        why.trim_end_matches('.')
                    )));
                }
            }
            HomeAction::Forget(path) => {
                self.settings.forget(&path);
                self.settings_changed = true;
                self.refresh_home();
            }
            HomeAction::Trash(path) => self.home.trashing = Some(path),
            HomeAction::DragWindow | HomeAction::ToggleMaximized => {}
        }
    }

    /// The name a project's card shows: the one the editor shows, as read
    /// from its file, and the file's name until it has been.
    fn card_name(&self, path: &Path) -> String {
        self.home
            .thumbnails
            .title(path)
            .map_or_else(|| name_of(path), str::to_owned)
    }

    /// Whether `path` is the project open now.
    fn is_open(&self, path: &Path) -> bool {
        self.editor
            .session()
            .path()
            .is_some_and(|open| same_file(&open, path))
    }

    /// Gives the project at `path` the name `name`: its file is renamed in
    /// its folder, the name inside it follows, and so do the recent list
    /// and, for the open project, the top bar and the window's title.
    /// Refuses, in one plain sentence, an empty name, one a file cannot
    /// have and one another project in the folder has.
    pub fn rename_project(&mut self, path: &Path, name: &str) -> Result<(), String> {
        if self.is_open(path) {
            return self.rename_open_project(name);
        }
        let renamed = home::rename_project_file(path, name)?;
        self.follow_rename(path, &renamed);
        Ok(())
    }

    /// Gives the open project the name `name`. With a file, the file is
    /// renamed as [`rename_project`](Self::rename_project) says; changes
    /// not saved yet stay unsaved, and stay in the window. Without one, the
    /// name is kept and offered when the project is first saved.
    pub fn rename_open_project(&mut self, name: &str) -> Result<(), String> {
        let name = home::check_name(name)?.to_owned();
        let session = self.editor.session().clone();
        match session.path() {
            None => session.write(|s| s.rename(name)),
            Some(from) => {
                let to = home::rename_project_file(&from, &name)?;
                session.write(|s| {
                    let saved = !s.has_unsaved_changes();
                    s.rename(name);
                    s.set_path(Some(to.clone()));
                    // The file holds what it held, under the new name: as
                    // saved as before, no more.
                    if saved {
                        s.mark_clean();
                    }
                });
                self.follow_rename(&from, &to);
            }
        }
        self.editor.sync();
        Ok(())
    }

    /// The recent list and Home follow a project file renamed from `from`
    /// to `to`.
    fn follow_rename(&mut self, from: &Path, to: &Path) {
        // The file's name is the project's now, until the thumbnail thread
        // reads it again.
        self.home.thumbnails.forget_title(from);
        self.home.thumbnails.forget_title(to);
        // Named by the person: no longer an empty project New made.
        if self
            .home
            .fresh
            .as_ref()
            .is_some_and(|(written, _)| written.path == from)
        {
            self.home.fresh = None;
        }
        for known in &mut self.settings.recent {
            if known.as_path() == from {
                *known = to.to_owned();
            }
        }
        self.settings_changed = true;
        self.refresh_home();
    }

    /// Copies the project at `path` next to it under the next free name.
    /// For the open project the copy holds what is in the window, unsaved
    /// changes included; its file stays as it is.
    pub fn duplicate_project(&mut self, path: &Path) {
        let copied = if self.is_open(path) {
            self.finish_work_in_progress();
            home::duplicate_document(self.editor.document().as_ref().clone(), path)
        } else {
            home::duplicate_project_file(path)
        };
        match copied {
            Ok(copy) => {
                // A copy outside the Projects folder is listed as the
                // original is: as a recent file.
                let elsewhere = self
                    .home
                    .projects
                    .iter()
                    .any(|project| project.path == path && project.is_elsewhere());
                if elsewhere {
                    self.settings.remember(&copy);
                    self.settings_changed = true;
                }
                self.refresh_home();
            }
            Err(why) => self.toasts.push(Toast::error(why)),
        }
    }

    /// "Move to Trash?", while it is asked.
    fn trash_prompt(&mut self, ctx: &Context) {
        let Some(path) = self.home.trashing.clone() else {
            return;
        };
        let theme = Theme::of_ctx(ctx);
        let trash = trash_name();
        let title = format!("Move to {trash}");
        let losing = self.is_open(&path) && self.editor.has_unsaved_changes();
        let mut answer = None;
        let shown = ModalFrame::new(&title).width(400.0).show(ctx, |ui| {
            ui.label(
                RichText::new(format!("Move “{}” to the {trash}?", self.card_name(&path)))
                    .font(theme.body())
                    .color(theme.color.text),
            );
            let more = if losing {
                format!(
                    "You can put it back from the {trash}. It is open, and its unsaved \
                     changes will be lost."
                )
            } else {
                format!("You can put it back from the {trash}.")
            };
            ui.label(
                RichText::new(more)
                    .font(theme.body())
                    .color(theme.color.text_secondary),
            );
            modal_footer(ui, |ui| {
                if ui
                    .add(TextButton::new(&title).kind(ButtonKind::Danger))
                    .clicked()
                {
                    answer = Some(true);
                }
                if ui.add(TextButton::new("Cancel")).clicked() {
                    answer = Some(false);
                }
            });
        });
        if shown.close_requested && answer.is_none() {
            answer = Some(false);
        }
        if let Some(agreed) = answer {
            self.home.trashing = None;
            if agreed {
                self.trash_project(&path);
            }
        }
    }

    /// Moves the project at `path` to the Trash, where it can be put back.
    /// The Trash is asked on a thread of its own and its answer comes back
    /// later, as a message (see [`finish_trashing`](Self::finish_trashing)):
    /// the window is never held up, and nothing shows different meanwhile.
    /// When it is done, the project leaves the list, and is closed when it
    /// is the open project. When the Trash cannot take it, nothing is
    /// deleted and a message says why. The `assets` folder beside it stays:
    /// other projects in the folder may use it.
    pub fn trash_project(&mut self, path: &Path) {
        if self.home.moving.iter().any(|moving| moving == path) {
            return;
        }
        self.home.moving.push(path.to_owned());
        let desktop = Arc::clone(&self.home.desktop);
        let sender = self.home.trashed.0.clone();
        let ctx = self.home.ctx.clone();
        let (path, name) = (path.to_owned(), self.card_name(path));
        let _ = std::thread::Builder::new()
            .name("trash".to_owned())
            .spawn(move || {
                let result = desktop.trash(&path);
                let _ = sender.send(Trashed { path, name, result });
                if let Some(ctx) = ctx {
                    ctx.request_repaint();
                }
            });
    }

    /// Takes what the threads moving projects to the Trash finished with
    /// since the last frame.
    pub(super) fn finish_trashing(&mut self) {
        let done: Vec<Trashed> = self.home.trashed.1.try_iter().collect();
        for trashed in done {
            self.trashed(trashed);
        }
    }

    /// Waits until every project being moved to the Trash is done, or
    /// `limit` has passed, and says whether all were. For tests; the window
    /// never waits.
    pub fn wait_for_trash(&mut self, limit: Duration) -> bool {
        let until = Instant::now() + limit;
        while !self.home.moving.is_empty() {
            let left = until.saturating_duration_since(Instant::now());
            match self.home.trashed.1.recv_timeout(left) {
                Ok(trashed) => self.trashed(trashed),
                Err(_) => return false,
            }
        }
        true
    }

    /// One project's move to the Trash is done, or was refused.
    fn trashed(&mut self, trashed: Trashed) {
        let Trashed { path, name, result } = trashed;
        self.home.moving.retain(|moving| *moving != path);
        let trash = trash_name();
        match result {
            Ok(()) => {
                let open = self.is_open(&path);
                self.settings.forget(&path);
                self.settings_changed = true;
                if open {
                    self.home.fresh = None;
                    self.editor.session().write(|s| {
                        s.replace(new_document(), None);
                        s.mark_clean();
                    });
                    self.after_replace();
                    self.home.back = false;
                }
                self.refresh_home();
                self.toasts
                    .push(Toast::info(format!("Moved “{name}” to the {trash}.")));
            }
            Err(why) if why == home::NO_RECYCLE_BIN => self.toasts.push(Toast::error(format!(
                "Couldn’t move “{name}” to the {trash}. {why}"
            ))),
            Err(why) => self.toasts.push(Toast::error(format!(
                "Couldn’t move “{name}” to the {trash}: {}. Nothing was deleted.",
                why.trim_end_matches('.')
            ))),
        }
    }

    /// Starts a new project. With a Projects folder, its file is made
    /// there at once ("Untitled", "Untitled 2"...), so it is on Home and
    /// Save needs no question. When the file cannot be made, the project
    /// is new and unsaved, as without a Projects folder, and a message
    /// says why.
    pub(super) fn new_project(&mut self) {
        self.leave_project(None);
        let folder = self.home.desktop.projects_folder();
        let made = folder
            .as_deref()
            .map(|folder| home::create_project(folder, new_document()));
        let session = self.editor.session().clone();
        match made {
            Some(Ok((path, document))) => {
                session.write(|s| s.replace(document, Some(path.clone())));
                // A file that cannot be read back is not tracked: it is
                // then never removed.
                self.home.fresh = Written::of(&path)
                    .ok()
                    .map(|written| (written, session.read(|s| s.revision())));
                self.settings.remember(&path);
                self.settings_changed = true;
            }
            failed => {
                session.write(|s| {
                    s.replace(new_document(), None);
                    // Nothing in a blank document is worth asking about.
                    s.mark_clean();
                });
                if let (Some(Err(why)), Some(folder)) = (failed, folder) {
                    self.toasts.push(Toast::warning(format!(
                        "The new project isn’t saved yet, because Moshionly couldn’t make its \
                         file in {}: {why}.",
                        folder.display()
                    )));
                }
            }
        }
        self.after_replace();
        self.home.showing = false;
    }

    /// The open project is being left for `next` (another project, a new
    /// one, or the app closing): a project New made that was never changed
    /// is removed again, so Home does not fill up with empty ones. It goes
    /// only if the window's project has no changes since and the file is
    /// still exactly what New wrote: a file anything else wrote to stays.
    pub(super) fn leave_project(&mut self, next: Option<&Path>) {
        let Some((written, revision)) = self.home.fresh.take() else {
            return;
        };
        let untouched = self
            .editor
            .session()
            .read(|s| s.path() == Some(written.path.as_path()) && s.revision() == revision);
        let reopened = next.is_some_and(|next| same_file(next, &written.path));
        if untouched && !reopened {
            self.remove_written(&written);
        }
    }

    /// Removes the file New wrote, and forgets it in the recent list, when
    /// it is still exactly what New wrote. Any other file stays.
    pub(super) fn remove_written(&mut self, written: &Written) {
        if written.still_holds() && std::fs::remove_file(&written.path).is_ok() {
            self.settings.forget(&written.path);
            self.settings_changed = true;
        }
    }

    /// Starts changing the open project's name in the top bar.
    pub fn start_project_rename(&mut self) {
        self.project_rename = Some(NameEdit::new(self.project_name()));
    }

    /// Whether the project's name is being changed in the top bar.
    pub fn is_renaming_project(&self) -> bool {
        self.project_rename.is_some()
    }

    /// Whether a scene's name is being changed on the canvas.
    pub fn is_renaming_scene(&self) -> bool {
        self.scene_rename.is_some()
    }

    /// Whether a card's name is being changed on Home.
    pub fn is_renaming_card(&self) -> bool {
        self.home.renaming.is_some()
    }

    /// Uses the name typed in the top bar, or keeps the field open with a
    /// note saying why it cannot be used.
    pub(super) fn apply_project_rename(&mut self) {
        let Some(text) = self.project_rename.as_ref().map(|edit| edit.text.clone()) else {
            return;
        };
        if text.trim() == self.project_name() {
            self.project_rename = None;
            return;
        }
        match self.rename_open_project(&text) {
            Ok(()) => self.project_rename = None,
            Err(note) => {
                if let Some(edit) = self.project_rename.as_mut() {
                    edit.note = Some(note);
                }
            }
        }
    }
}
