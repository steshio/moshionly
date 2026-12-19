//! Projects on disk: new, open, save, save as, and the question asked
//! before unsaved changes would be lost.
//!
//! Anything that would replace the document or close the window first
//! checks for unsaved changes. If there are some, a prompt asks whether to
//! save them, throw them away or stay; the action carries on only after
//! the answer, and only if saving (when chosen) worked.

use std::path::{Path, PathBuf};

use egui::{Context, RichText};
use moshionly_core::NodeId;
use moshionly_core::io;

use super::{InspectorTab, Shell};
use crate::{
    dialogs::{DialogAnswer, file_name},
    editor::assets,
    theme::Theme,
    widgets::{ButtonKind, ModalFrame, TextButton, TextField, Toast, modal_footer},
};

/// A file the person has to name because the system dialog could not open.
#[derive(Clone, Debug)]
pub(super) struct PathPrompt {
    /// What the path is for.
    pub job: PathJob,
    /// What has been typed.
    pub text: String,
    /// Why the last try did not go ahead, shown under the field.
    pub note: Option<String>,
    /// A file that is there already, which the next Save of the same path
    /// replaces: the person has been told.
    pub replace: Option<PathBuf>,
}

/// Which dialog failed, so the typed path can finish that job.
#[derive(Clone, Debug)]
pub(super) enum PathJob {
    /// Open a project.
    OpenProject,
    /// Save the project to a new file.
    SaveProject,
    /// Import images.
    ImportImages,
    /// Import video or sound.
    ImportMedia,
    /// Replace the selected images.
    ReplaceImage,
    /// Replace the selected video or sound.
    ReplaceMedia(Vec<NodeId>),
    /// Write the export that is already set up.
    Export,
    /// Attach pictures to the next chat message.
    AttachToChat,
}

/// Something that replaces the document or ends the session.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FileAction {
    /// Start a new, untitled document.
    New,
    /// Open a project: this one, or one chosen in a dialog.
    Open(Option<PathBuf>),
    /// Close the window.
    Close,
}

/// An answer to "save the changes first?".
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    /// Save, then carry on.
    Save,
    /// Throw the changes away and carry on.
    DontSave,
    /// Stay with the document as it is.
    Cancel,
}

/// Whether an action may go ahead after `answer`. `save` saves the
/// document and says whether that worked; it is only called for
/// [`Answer::Save`].
pub fn carry_on(answer: Answer, save: impl FnOnce() -> bool) -> bool {
    match answer {
        Answer::Save => save(),
        Answer::DontSave => true,
        Answer::Cancel => false,
    }
}

/// What the prompt says the action is, for its question.
fn doing(action: &FileAction) -> &'static str {
    match action {
        FileAction::New => "starting a new project",
        FileAction::Open(_) => "opening another project",
        FileAction::Close => "closing",
    }
}

impl Shell {
    /// Carries out `action`, asking about unsaved changes first when there
    /// are some.
    pub fn request(&mut self, action: FileAction) {
        self.finish_work_in_progress();
        if self.editor.has_unsaved_changes() {
            self.pending = Some(action);
        } else {
            self.perform(action);
        }
    }

    /// Whether the window may close right now. When it may not, the shell
    /// asks about the unsaved changes and closes it later itself (see
    /// [`ShellOutput::close_window`](super::ShellOutput::close_window)).
    ///
    /// Closing comes before anything else waiting for that answer: when
    /// the question was asked for a new or another project, it is now
    /// about closing, so that "Don't save" closes the window rather than
    /// opening a project in it.
    pub fn may_close(&mut self) -> bool {
        if self.closing {
            return true;
        }
        // Words being typed and a path being drawn are not in the document
        // yet: put them there first, so they count as changes to save.
        self.finish_work_in_progress();
        if !self.editor.has_unsaved_changes() {
            return true;
        }
        if self.pending != Some(FileAction::Close) {
            self.request(FileAction::Close);
        }
        false
    }

    /// Whether the person agreed to close the window: it closes on the
    /// next frame.
    pub fn is_closing(&self) -> bool {
        self.closing
    }

    /// Puts what is being made on the canvas into the document: a drag in
    /// progress, the words being typed, the path being drawn with the pen.
    pub(super) fn finish_work_in_progress(&mut self) {
        self.end_canvas_drag();
        self.finish_text_edit();
        if self.pen.is_some() {
            self.finish_pen(false);
        }
    }

    /// Answers the open question about unsaved changes, as the prompt's
    /// buttons do.
    pub fn answer(&mut self, answer: Answer) {
        let Some(action) = self.pending.take() else {
            return;
        };
        if carry_on(answer, || self.save()) {
            self.perform(action);
        }
    }

    /// Whether the question about unsaved changes is showing.
    pub fn is_asking(&self) -> bool {
        self.pending.is_some()
    }

    fn perform(&mut self, action: FileAction) {
        match action {
            FileAction::New => self.new_project(),
            FileAction::Open(path) => {
                let path = match path {
                    Some(path) => Some(path),
                    None => match self.dialogs.open_project_answer() {
                        DialogAnswer::Chosen(path) => Some(path),
                        DialogAnswer::Cancelled => None,
                        DialogAnswer::Unavailable => {
                            self.ask_for_path(PathJob::OpenProject, String::new());
                            None
                        }
                    },
                };
                if let Some(path) = path {
                    self.open_path(&path);
                }
            }
            FileAction::Close => self.closing = true,
        }
    }

    /// Opens the project at `path` in place of the current one, or says in
    /// plain words why it cannot. Does not ask about unsaved changes; use
    /// [`request`](Self::request) for that.
    pub fn open_path(&mut self, path: &Path) {
        match io::load(path) {
            Ok(document) => {
                let path = std::path::absolute(path).unwrap_or_else(|_| path.to_owned());
                self.leave_project(Some(&path));
                self.editor
                    .session()
                    .write(|session| session.replace(document, Some(path.clone())));
                self.settings.remember(&path);
                self.after_replace();
                self.home.showing = false;
            }
            Err(error) => {
                self.settings.forget(path);
                self.toasts.push(Toast::error(format!(
                    "Could not open {}: {}",
                    display_name(path),
                    plain(&error.to_string())
                )));
            }
        }
    }

    /// Saves the project to its file, asking where first when it has none.
    /// Returns whether it was saved.
    pub fn save(&mut self) -> bool {
        self.finish_text_edit();
        if self.editor.session().path().is_none() {
            return self.save_as();
        }
        match self.editor.session().write(|session| session.save()) {
            Ok(path) => {
                self.settings.remember(&path);
                true
            }
            Err(error) => {
                self.toasts.push(Toast::error(sentence(&error.to_string())));
                false
            }
        }
    }

    /// Asks where to save the project and saves it there. Returns whether
    /// it was saved.
    pub fn save_as(&mut self) -> bool {
        self.finish_text_edit();
        let suggested = file_name(&self.project_name(), io::EXTENSION);
        match self.dialogs.save_project_answer(&suggested) {
            DialogAnswer::Chosen(path) => self.save_to(path),
            DialogAnswer::Cancelled => false,
            DialogAnswer::Unavailable => {
                let typed = self.typed_suggestion(&suggested);
                self.ask_for_path(PathJob::SaveProject, typed);
                false
            }
        }
    }

    /// Saves the project at `path`, the way Save As does after a dialog.
    fn save_to(&mut self, path: PathBuf) -> bool {
        let path = std::path::absolute(&path).unwrap_or(path);
        let gathered = self.gather_files(&path);
        // A project without a name of its own takes the new file's.
        let stem = path
            .file_stem()
            .map(|stem| stem.to_string_lossy().into_owned())
            .unwrap_or_default();
        let old_file = self.editor.session().path();
        let rename = takes_file_name(&self.editor.document().name, old_file.as_deref());
        let name = (rename && !stem.is_empty()).then_some(stem);
        // The file New made for this project, if this is it: once the
        // project lives in another file, it is cleared away (below).
        let made_by_new = self
            .home
            .fresh
            .take_if(|(written, _)| old_file.as_deref() == Some(written.path.as_path()));
        let result = self
            .editor
            .session()
            .write(|session| session.save_as_named(&path, name));
        match result {
            Ok(()) => {
                // Pointing the images at their copies was part of saving
                // here, not an edit of the person's: undo must not reach
                // it, or it would point them back at names that mean
                // nothing, or another picture, next to the new file.
                if gathered && self.editor.undo_label() == Some(format!("Undo {GATHERED}")) {
                    self.editor
                        .session()
                        .write(|session| session.forget_last_step());
                }
                if let Some(path) = self.editor.session().path() {
                    self.settings.remember(&path);
                    if let Some((written, revision)) = made_by_new {
                        if assets::same_file(&path, &written.path) {
                            // Saved over its own file: still tracked, and no
                            // longer the file New wrote.
                            self.home.fresh = Some((written, revision));
                        } else {
                            // What the person made lives in the new file
                            // now. The empty one New made goes, unless
                            // something wrote to it since.
                            self.remove_written(&written);
                        }
                    }
                }
                true
            }
            Err(error) => {
                self.home.fresh = made_by_new;
                // The images were pointed at copies next to a file that
                // was not written: point them back.
                if gathered && self.editor.undo_label() == Some(format!("Undo {GATHERED}")) {
                    let _ = self.editor.undo();
                }
                self.toasts.push(Toast::error(sentence(&error.to_string())));
                false
            }
        }
    }

    /// Before the project is saved as `path`, a file other than its own
    /// (or the project was never saved): copies the images, videos and
    /// sound it uses that are not in that file's folder yet into the
    /// `assets` folder there, and points the nodes at the copies, as one
    /// undo step, so that the saved project is complete on its own. Says
    /// which files could not be copied. Returns whether the step was made.
    fn gather_files(&mut self, path: &Path) -> bool {
        let from = self.editor.session().path();
        if from
            .as_deref()
            .is_some_and(|from| assets::same_file(from, path))
        {
            return false;
        }
        let gathered = assets::gather_files(self.editor.document(), from.as_deref(), path);
        for problem in gathered.problems {
            self.toasts.push(Toast::warning(problem));
        }
        self.apply_or_toast(GATHERED, &gathered.edits)
    }

    /// Starts afresh after another document took the place of the old one:
    /// nothing selected, everything in view, the playhead at the start.
    pub(super) fn after_replace(&mut self) {
        // A field for a name belongs to the project or scene it was opened
        // on, which are gone.
        self.close_name_fields();
        // The fonts to replace were the old document's.
        self.replace_fonts = None;
        self.fonts_notice_hidden.clear();
        self.editor.sync();
        self.editor.selection.clear();
        self.editor.hover = None;
        self.editor
            .set_artboard(self.editor.document().artboards().first().cloned());
        self.editor.set_playhead(0.0);
        self.pictures.clear();
        self.tree = Default::default();
        self.collapsed_groups.clear();
        self.editor.set_actions([]);
        self.inspector.tab = InspectorTab::Design;
        self.fitted = false;
        self.pause();
        // The Export dialog was set up for the old document. Closing it
        // cancels an export still running and waits for it to clean up.
        if let Some(dialog) = self.export.take()
            && dialog.is_running()
        {
            self.toasts.push(Toast::info(
                "Export cancelled: another project took its place",
            ));
        }
        // The AI should not carry on about a file that is gone.
        if let Some(chat) = self.chat.as_deref_mut() {
            chat.new_conversation();
        }
    }

    /// The question about unsaved changes, while it is open.
    pub(super) fn unsaved_prompt(&mut self, ctx: &Context) {
        let Some(action) = &self.pending else {
            return;
        };
        let question = format!(
            "Save the changes to “{}” before {}?",
            self.project_name(),
            doing(action)
        );
        let theme = Theme::of_ctx(ctx);
        let mut answer = None;
        let shown = ModalFrame::new("Unsaved changes")
            .width(400.0)
            .show(ctx, |ui| {
                ui.label(
                    RichText::new(question)
                        .font(theme.body())
                        .color(theme.color.text),
                );
                ui.label(
                    RichText::new("If you don't save, your changes since the last save are lost.")
                        .font(theme.body())
                        .color(theme.color.text_secondary),
                );
                modal_footer(ui, |ui| {
                    if ui.add(TextButton::primary("Save")).clicked() {
                        answer = Some(Answer::Save);
                    }
                    if ui.add(TextButton::new("Cancel")).clicked() {
                        answer = Some(Answer::Cancel);
                    }
                    if ui
                        .add(TextButton::new("Don't save").kind(ButtonKind::Quiet))
                        .clicked()
                    {
                        answer = Some(Answer::DontSave);
                    }
                });
            });
        if shown.close_requested && answer.is_none() {
            answer = Some(Answer::Cancel);
        }
        if let Some(answer) = answer {
            self.answer(answer);
        }
    }

    /// Remembers that a file dialog could not open, and asks for a path.
    pub(super) fn ask_for_path(&mut self, job: PathJob, text: String) {
        self.path_prompt = Some(PathPrompt {
            job,
            text,
            note: None,
            replace: None,
        });
    }

    /// The folder a typed path starts in: the project's, or for a project
    /// that was never saved the Projects folder, or else the home folder.
    fn typed_base(&self) -> Option<PathBuf> {
        self.editor
            .project_file()
            .and_then(Path::parent)
            .map(Path::to_owned)
            .or_else(|| self.home.desktop.projects_folder())
            .or_else(std::env::home_dir)
    }

    /// The whole path offered in the path field for a file named
    /// `file_name`: in the folder a typed path starts in.
    pub(super) fn typed_suggestion(&self, file_name: &str) -> String {
        match self.typed_base() {
            Some(base) => base.join(file_name).display().to_string(),
            None => file_name.to_owned(),
        }
    }

    /// Where the path typed for `job` points, as a whole path: see
    /// [`typed_path`]. A file to save gets its extension when it has
    /// another one or none.
    /// A folder where a file to save was wanted is refused with a note.
    fn resolve_typed(&self, job: &PathJob, text: &str) -> Result<PathBuf, &'static str> {
        let path = typed_path(
            text,
            self.typed_base().as_deref(),
            std::env::home_dir().as_deref(),
        );
        let extension = match job {
            PathJob::SaveProject => Some(io::EXTENSION),
            PathJob::Export => self
                .export_setup()
                .and_then(|setup| setup.choices.format().extension()),
            _ => None,
        };
        match extension {
            Some(_) if names_a_folder(text, &path) => Err(FOLDER_TYPED),
            Some(extension) => Ok(with_extension(path, extension)),
            None => Ok(path),
        }
    }

    /// The path field shown when the system file dialog cannot open.
    pub(super) fn path_prompt(&mut self, ctx: &Context) {
        let Some(prompt) = self.path_prompt.clone() else {
            return;
        };
        let theme = Theme::of_ctx(ctx);
        let mut text = prompt.text.clone();
        let mut submit = false;
        let mut cancel = false;
        let title = match prompt.job {
            PathJob::SaveProject | PathJob::Export => "Save to a path",
            _ => "Open a path",
        };
        let verb = if matches!(prompt.job, PathJob::SaveProject | PathJob::Export) {
            "Save"
        } else {
            "Open"
        };
        let shown = ModalFrame::new(title).width(440.0).show(ctx, |ui| {
            ui.label(
                RichText::new(
                    "Couldn't open the file picker. This desktop has no file chooser \
                     (xdg-desktop-portal). Install one, or type the file's path.",
                )
                .font(theme.body())
                .color(theme.color.text),
            );
            ui.add_space(theme.space.md);
            TextField::new(&mut text)
                .hint("Path")
                .id(egui::Id::unique("moshionly-path-fallback"))
                .show(ui);
            if let Some(note) = &prompt.note {
                ui.add_space(theme.space.sm);
                ui.label(
                    RichText::new(note.as_str())
                        .font(theme.body())
                        .color(theme.color.warning),
                );
            }
            modal_footer(ui, |ui| {
                let ready = !text.trim().is_empty();
                if ui.add_enabled(ready, TextButton::primary(verb)).clicked() {
                    submit = true;
                }
                if ui.add(TextButton::new("Cancel")).clicked() {
                    cancel = true;
                }
            });
        });
        if let Some(current) = self.path_prompt.as_mut()
            && current.text != text
        {
            // A new path: whatever was said about the old one is over.
            current.text = text.clone();
            current.note = None;
            current.replace = None;
        }
        if shown.close_requested {
            cancel = true;
        }
        if cancel && !submit {
            self.path_prompt = None;
            return;
        }
        if submit {
            let path = match self.resolve_typed(&prompt.job, &text) {
                Ok(path) => path,
                Err(note) => {
                    if let Some(current) = self.path_prompt.as_mut() {
                        current.note = Some(note.to_owned());
                    }
                    return;
                }
            };
            // A file dialog asks before it replaces a file; so does this.
            let saves = matches!(prompt.job, PathJob::SaveProject | PathJob::Export);
            if saves && path.exists() && prompt.replace.as_ref() != Some(&path) {
                if let Some(current) = self.path_prompt.as_mut() {
                    current.note = Some(format!(
                        "“{}” is there already. Press {verb} again to replace it.",
                        display_name(&path)
                    ));
                    current.replace = Some(path);
                }
                return;
            }
            self.path_prompt = None;
            self.finish_path(ctx, prompt.job, path);
        }
    }

    /// Carries out `job` with the path the person typed, made whole by
    /// [`resolve_typed`](Self::resolve_typed).
    fn finish_path(&mut self, ctx: &Context, job: PathJob, path: PathBuf) {
        match job {
            PathJob::OpenProject => self.open_path(&path),
            PathJob::SaveProject => {
                self.save_to(path);
            }
            PathJob::ImportImages => self.import_images_or_svgs(ctx, &[path.as_path()]),
            PathJob::ImportMedia => self.import_media(&[path.as_path()], None),
            PathJob::ReplaceImage => {
                let images = self.selected_image_ids();
                if let Err(problem) = self.editor.replace_image(&images, &path) {
                    self.toasts.push(Toast::error(problem));
                }
            }
            PathJob::ReplaceMedia(ids) => {
                let Some(tools) = self.media.clone() else {
                    self.toasts.push(Toast::info(crate::media::FFMPEG_NEEDED));
                    return;
                };
                let probe = std::sync::Arc::new(crate::media::FfmpegProbe::with_tools(tools));
                if let Err(problem) = self.editor.replace_media(&ids, &path, probe) {
                    self.toasts.push(Toast::error(problem));
                }
            }
            PathJob::Export => self.start_export(path, Some(ctx)),
            PathJob::AttachToChat => {
                if let Some(chat) = self.chat.as_deref_mut() {
                    chat.attach_files(&[path]);
                }
            }
        }
    }

    /// The selected image layers, for replacing them from a typed path.
    fn selected_image_ids(&self) -> Vec<NodeId> {
        let document = self.editor.document();
        self.editor
            .selection
            .ids()
            .iter()
            .filter(|id| {
                document
                    .get(id)
                    .is_some_and(|node| node.node_type() == moshionly_core::NodeType::Image)
            })
            .cloned()
            .collect()
    }
}

/// Said when a folder is typed where a file to save was wanted.
const FOLDER_TYPED: &str = "That is a folder. Add a file name at the end.";

/// Whether `text`, typed for a file to save, names a folder: it ends with a
/// separator, is the home folder alone, or `path` is a folder that exists.
fn names_a_folder(text: &str, path: &Path) -> bool {
    let text = text.trim();
    text.ends_with('/') || text.ends_with(std::path::MAIN_SEPARATOR) || text == "~" || path.is_dir()
}

/// The undo step that points image and video layers and sound at their
/// copies next to a newly saved project file.
const GATHERED: &str = "Copy files into the project";

/// Whether a project named `name`, saved as `old_file` until now (or never
/// saved), takes the name of the file it is saved as next: when it is
/// still untitled, or its name is its old file's. A name the person gave
/// it, other than the file's, stays.
fn takes_file_name(name: &str, old_file: Option<&Path>) -> bool {
    let name = name.trim();
    if matches!(name, "" | "Untitled") {
        return true;
    }
    old_file
        .and_then(Path::file_stem)
        .is_some_and(|stem| stem.to_string_lossy().trim() == name)
}

/// A message as a sentence: a capital at the start.
pub(super) fn sentence(message: &str) -> String {
    let mut chars = message.trim().chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

/// Where a path typed in place of a file dialog points. A `~` at the start
/// is `home`. A relative path starts in `base`: the project's folder, or the
/// home folder for a project never saved. A file chooser would never give
/// a relative path, and the folder the app was started from means nothing
/// to the person.
pub(super) fn typed_path(text: &str, base: Option<&Path>, home: Option<&Path>) -> PathBuf {
    let text = text.trim();
    let from_home = text
        .strip_prefix('~')
        .filter(|rest| rest.is_empty() || rest.starts_with(std::path::is_separator));
    let path = match (from_home, home) {
        (Some(rest), Some(home)) => home.join(rest.trim_start_matches(std::path::is_separator)),
        _ => PathBuf::from(text),
    };
    match base {
        Some(base) if path.is_relative() => base.join(path),
        _ => path,
    }
}

/// `path` ending in `.extension`: added unless the path already ends in
/// it, in any case, as a file chooser does. A path with no file name is
/// left as it is.
pub(super) fn with_extension(path: PathBuf, extension: &str) -> PathBuf {
    let has_it = path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case(extension));
    match path.file_name() {
        Some(name) if !has_it => {
            let mut name = name.to_owned();
            name.push(".");
            name.push(extension);
            path.with_file_name(name)
        }
        _ => path,
    }
}

/// A file's name for messages.
fn display_name(path: &Path) -> String {
    path.file_name().map_or_else(
        || path.display().to_string(),
        |name| name.to_string_lossy().into_owned(),
    )
}

/// An error message as a sentence part: without a capital at the start or
/// a full stop at the end, so it reads after "Could not open x:".
fn plain(message: &str) -> String {
    let message = message.trim().trim_end_matches('.');
    let mut chars = message.chars();
    match chars.next() {
        Some(first) => first.to_lowercase().chain(chars).collect(),
        None => "an unknown error".to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_answer_decides_whether_to_carry_on() {
        assert!(carry_on(Answer::DontSave, || panic!("no save")));
        assert!(!carry_on(Answer::Cancel, || panic!("no save")));
        assert!(carry_on(Answer::Save, || true));
        // A save that fails or is cancelled stops the action.
        assert!(!carry_on(Answer::Save, || false));
    }

    #[test]
    fn only_a_project_without_a_name_of_its_own_takes_the_file_name() {
        let old = Some(Path::new("/work/q04b_a.moshi"));
        assert!(takes_file_name("Untitled", None));
        assert!(takes_file_name("  ", old));
        assert!(takes_file_name("Untitled", old));
        // Named after its old file: it follows the file.
        assert!(takes_file_name("q04b_a", old));
        // A name of its own stays.
        assert!(!takes_file_name("Launch teaser", old));
        assert!(!takes_file_name("Launch teaser", None));
    }

    #[test]
    fn errors_read_as_part_of_a_sentence() {
        assert_eq!(plain("The file is not JSON."), "the file is not JSON");
        assert_eq!(plain("  "), "an unknown error");
        assert_eq!(sentence("could not save \"x\""), "Could not save \"x\"");
        assert_eq!(display_name(Path::new("/a/b/teaser.moshi")), "teaser.moshi");
        assert_eq!(doing(&FileAction::Close), "closing");
    }

    #[test]
    fn typed_paths_start_in_the_projects_folder() {
        let project = Path::new("/work/teaser");
        let home = Path::new("/home/sam");
        let typed = |text: &str| typed_path(text, Some(project), Some(home));
        assert_eq!(typed("clip"), project.join("clip"));
        assert_eq!(typed(" out/clip.mp4 "), project.join("out/clip.mp4"));
        assert_eq!(typed("/tmp/clip.mp4"), PathBuf::from("/tmp/clip.mp4"));
        assert_eq!(typed("~"), PathBuf::from("/home/sam"));
        assert_eq!(
            typed("~/Movies/clip"),
            PathBuf::from("/home/sam/Movies/clip")
        );
        // Only a whole `~` is the home folder.
        assert_eq!(typed("~clip"), project.join("~clip"));
        // Without a folder to start in, the path is kept as typed.
        assert_eq!(typed_path("clip", None, None), PathBuf::from("clip"));
        assert_eq!(typed_path("~/clip", None, None), PathBuf::from("~/clip"));
    }

    #[test]
    fn a_folder_typed_for_a_file_to_save_is_noticed() {
        let folder = std::env::temp_dir();
        assert!(names_a_folder("~", Path::new("/home/sam")));
        assert!(names_a_folder("~/Movies/", Path::new("/home/sam/Movies")));
        assert!(names_a_folder("exports/", Path::new("/x/exports")));
        assert!(names_a_folder("anything", &folder));
        assert!(!names_a_folder("teaser", Path::new("/nowhere/teaser")));
        assert!(!names_a_folder(
            "~/teaser.moshi",
            Path::new("/nowhere/teaser.moshi")
        ));
    }

    #[test]
    fn typed_files_to_save_get_their_extension() {
        let ext = |path: &str, extension: &str| with_extension(PathBuf::from(path), extension);
        assert_eq!(ext("/w/clip", "mp4"), PathBuf::from("/w/clip.mp4"));
        assert_eq!(ext("/w/clip.mp4", "mp4"), PathBuf::from("/w/clip.mp4"));
        assert_eq!(ext("/w/clip.MP4", "mp4"), PathBuf::from("/w/clip.MP4"));
        // Another extension is part of the name, as a file chooser treats it.
        assert_eq!(ext("/w/v1.2", "gif"), PathBuf::from("/w/v1.2.gif"));
        assert_eq!(
            ext("/w/clip.webm", "mp4"),
            PathBuf::from("/w/clip.webm.mp4")
        );
        assert_eq!(ext("/w/teaser", "moshi"), PathBuf::from("/w/teaser.moshi"));
        assert_eq!(ext("/", "moshi"), PathBuf::from("/"));
    }
}
