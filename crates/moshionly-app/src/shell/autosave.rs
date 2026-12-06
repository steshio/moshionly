//! Autosave, and getting work back after a crash.
//!
//! A moment after the last change (and at least every half minute while
//! work goes on) the open project is written to a recovery copy in the
//! app's own folder (see [`recovery`](crate::recovery)). The person's own
//! project file is only ever written by Save, which also removes the copy.
//! The copy is written on a thread of its own from a snapshot of the
//! document, so the window never waits for it, and never while a drag or
//! another gesture is still open. Changes by agents and Figma imports go
//! through the same session, so they are copied too, also while the window
//! is minimized ([`Shell::keep_autosaving`]).
//!
//! If the app ends without closing normally, the next launch offers each
//! copy that is newer than its project: Recover or Discard. Closing the
//! question puts it off and loses nothing; File, Recover unsaved changes…
//! asks again.

use std::collections::VecDeque;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use egui::{Context, RichText};

use super::Shell;
use crate::{
    home,
    recovery::{Leftover, Recovery},
    theme::Theme,
    widgets::{ButtonKind, ModalFrame, TextButton, Toast, modal_footer},
};

/// How long after the last change the copy is written.
pub const QUIET: Duration = Duration::from_secs(2);

/// The longest a change waits to be copied while work goes on.
pub const LONGEST: Duration = Duration::from_secs(30);

/// How long to wait before trying again after a copy could not be written.
const RETRY: Duration = Duration::from_secs(10);

/// How often to look again while a gesture keeps a due copy waiting.
const GESTURE_POLL: Duration = Duration::from_millis(250);

/// When the copy of a changing document is due. Time is a number the
/// caller reads from its clock, so a test can set it.
#[derive(Clone, Debug, Default)]
pub struct Timer {
    /// The revision last looked at.
    seen: Option<u64>,
    /// When the latest change was noticed.
    last: Duration,
    /// When the oldest change that is not copied yet was noticed.
    since: Option<Duration>,
    /// Not before this: set after a copy failed.
    not_before: Duration,
}

impl Timer {
    /// Notes the document being at `revision` at time `now`, with changes
    /// not copied yet. A revision other than the last one is a change.
    pub fn observe(&mut self, now: Duration, revision: u64) {
        if self.seen != Some(revision) {
            self.seen = Some(revision);
            self.last = now;
            self.since.get_or_insert(now);
        }
    }

    /// There is nothing to copy now: the document is saved, or the copy is
    /// off. Whatever is unsaved the next time it is looked at counts as a
    /// change, so work done while the copy was off is copied once it is on.
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    /// How long until the copy is due, or `None` when nothing is waiting.
    /// Zero means now. It is due [`QUIET`] after the last change, or
    /// [`LONGEST`] after the oldest one, whichever comes first.
    pub fn wait(&self, now: Duration) -> Option<Duration> {
        let since = self.since?;
        let due = (self.last + QUIET)
            .min(since + LONGEST)
            .max(self.not_before);
        Some(due.saturating_sub(now))
    }

    /// The copy of `revision`, started at `started`, was written. Changes
    /// made since stay waiting.
    pub fn wrote(&mut self, started: Duration, revision: u64) {
        self.not_before = Duration::ZERO;
        self.since = (self.seen != Some(revision)).then_some(started);
    }

    /// The copy could not be written at `now`: try again later.
    pub fn failed(&mut self, now: Duration) {
        self.not_before = now + RETRY;
    }

    /// Makes the copy due at once, and keeps it due however little changes
    /// first: for work just recovered, which is only in the window.
    pub fn rush(&mut self) {
        self.since = Some(Duration::ZERO);
    }
}

/// What a thread that wrote a copy says when it is done.
struct Done {
    /// The revision it wrote.
    revision: u64,
    /// When it was started.
    started: Duration,
    /// The reason, if it could not.
    result: Result<(), String>,
}

/// What the shell keeps for autosave.
pub(super) struct Autosave {
    /// This run's claim on the recovery folder; `None` without a folder.
    recovery: Option<Recovery>,
    timer: Timer,
    /// A copy is being written now. Only one at a time.
    in_flight: bool,
    /// The way back from the thread that writes.
    done: (Sender<Done>, Receiver<Done>),
    /// There may be a copy of this run on disk.
    on_disk: bool,
    /// The copy being written is not wanted any more (the work was saved):
    /// remove it when the thread is done.
    stale: bool,
    /// The last write failed and the person was told. Until the copy is
    /// written, or there is nothing to copy any more (saved, or off): one
    /// message for one run of failures.
    failing: bool,
    /// Work from runs that did not end normally, the next one to be asked
    /// about first.
    offers: VecDeque<Leftover>,
    /// The question was closed without an answer. The work stays in
    /// `offers`, untouched, until File, Recover unsaved changes… asks
    /// again, or the project it is of is saved (which would make the copy
    /// no use at the next launch).
    later: bool,
    /// The window held unsaved changes the last time it was looked at.
    was_unsaved: bool,
    /// Work just recovered, whose old copy is kept until this run's copy
    /// of it is on disk, or the work is saved: a crash right after
    /// recovering loses nothing, with autosave on or off.
    recovered: Option<Leftover>,
}

impl Autosave {
    pub(super) fn new() -> Self {
        Self {
            recovery: None,
            timer: Timer::default(),
            in_flight: false,
            done: channel(),
            on_disk: false,
            stale: false,
            failing: false,
            offers: VecDeque::new(),
            later: false,
            was_unsaved: false,
            recovered: None,
        }
    }
}

/// `time` as a time since 1970.
fn since_epoch(time: SystemTime) -> Duration {
    time.duration_since(UNIX_EPOCH).unwrap_or_default()
}

impl Shell {
    /// Says where recovery copies are kept, as [`set_desktop`](Self::set_desktop)
    /// does with the desktop's folder, and finds the work an earlier run
    /// left behind. Without a folder nothing is copied.
    pub(super) fn set_recovery_folder(&mut self, folder: Option<std::path::PathBuf>) {
        let state = &mut self.autosave;
        state.recovery = None;
        let Some(folder) = folder else {
            return;
        };
        match Recovery::start(&folder) {
            Ok((recovery, found)) => {
                state.recovery = Some(recovery);
                state.offers = found.into();
                state.later = false;
            }
            Err(why) => self.toasts.push(Toast::warning(format!(
                "Autosave can’t start, so changes won’t be kept if Moshionly closes \
                 unexpectedly ({why})."
            ))),
        }
    }

    /// Whether autosave is on. On unless the person turned it off.
    pub fn autosave_on(&self) -> bool {
        self.settings.autosave
    }

    /// Turns autosave on or off, and remembers it. Off, the recovery copy
    /// of the open project is removed, and nothing more is copied.
    pub fn set_autosave(&mut self, on: bool) {
        if self.settings.autosave != on {
            self.settings.autosave = on;
            self.settings_changed = true;
        }
    }

    /// Whether this run's copy is on disk right now (one that has been
    /// written, not one being written).
    pub fn has_recovery_copy(&self) -> bool {
        self.autosave.on_disk && !self.autosave.stale
    }

    /// Whether a copy is being written right now.
    pub fn is_autosaving(&self) -> bool {
        self.autosave.in_flight
    }

    /// The work from earlier runs that waits for an answer.
    pub fn recovery_offers(&self) -> usize {
        self.autosave.offers.len()
    }

    /// What the prompt asks about: the name of the project and when its
    /// work was copied, when it is showing.
    pub fn recovery_question(&self) -> Option<(String, SystemTime)> {
        let offer = self.autosave.offers.front()?;
        Some((offer_name(offer), offer.saved))
    }

    /// Waits until the copy being written is done, or `limit` has passed,
    /// and says whether it is. For tests; the window never waits.
    pub fn wait_for_autosave(&mut self, limit: Duration) -> bool {
        let state = &self.autosave;
        if !state.in_flight {
            return true;
        }
        match state.done.1.recv_timeout(limit) {
            Ok(done) => {
                self.copied(done);
                true
            }
            Err(_) => false,
        }
    }

    /// Looks after the copy without the window being drawn. The app calls
    /// this from its `logic`, which runs also while the window is minimized
    /// or hidden, when [`show`](Self::show) does not: changes agents make
    /// then are still copied, and the timer, the thread's report and the
    /// retry go on. The wake-ups it asks for (and the writing thread's)
    /// reach `logic` too.
    pub fn keep_autosaving(&mut self, ctx: &Context) {
        self.autosave_tick(ctx);
    }

    /// Looks after the copy, once per frame: takes what the writing thread
    /// reported, removes the copy when the work is saved, and writes it
    /// when it is due (and no gesture is open).
    pub(super) fn autosave_tick(&mut self, ctx: &Context) {
        let done: Vec<Done> = self.autosave.done.1.try_iter().collect();
        for done in done {
            self.copied(done);
        }
        if self.autosave.recovery.is_none() {
            return;
        }
        let (revision, unsaved, gesture) = self
            .editor
            .session()
            .read(|s| (s.revision(), s.has_unsaved_changes(), s.in_gesture()));
        self.ask_again_if_saved(unsaved);
        // The copy keeps unsaved work safe: with nothing unsaved, or the
        // person having switched it off, there is nothing to keep.
        if !(unsaved && self.settings.autosave) {
            self.autosave.timer.reset();
            // A copy that fails after this is a new trouble to tell about.
            self.autosave.failing = false;
            self.drop_copy();
            // Work that was recovered keeps its old copy until it is saved
            // (or let go): with autosave off that copy is the only one, so
            // only saving makes it no use.
            if !unsaved && let Some(old) = self.autosave.recovered.take() {
                old.discard();
            }
            return;
        }
        let now = since_epoch(self.home.desktop.now());
        let state = &mut self.autosave;
        state.timer.observe(now, revision);
        let Some(wait) = state.timer.wait(now) else {
            return;
        };
        if !wait.is_zero() {
            ctx.request_repaint_after(wait);
        } else if state.in_flight {
            // Its report wakes the window.
        } else if gesture || self.drag.is_some() || self.timeline_edit || self.canvas_gesture() {
            ctx.request_repaint_after(GESTURE_POLL);
        } else {
            self.start_copy(ctx, now);
        }
    }

    /// Work was just saved while a closed question waits about the very
    /// project that was saved: the copy is about to be of no use (it is
    /// older than the file), so the question comes back now.
    fn ask_again_if_saved(&mut self, unsaved: bool) {
        let state = &mut self.autosave;
        let saved_now = std::mem::replace(&mut state.was_unsaved, unsaved) && !unsaved;
        if !(saved_now && state.later) {
            return;
        }
        let path = self
            .editor
            .session()
            .read(|s| s.path().map(ToOwned::to_owned));
        if path.is_some()
            && state
                .offers
                .iter()
                .any(|offer| offer.project.as_deref() == path.as_deref())
        {
            state.later = false;
        }
    }

    /// Starts writing the copy of the document as it is now, on a thread
    /// of its own.
    fn start_copy(&mut self, ctx: &Context, now: Duration) {
        let Some(slot) = self.autosave.recovery.as_ref().map(|r| r.slot().clone()) else {
            return;
        };
        let (revision, document, project) = self
            .editor
            .session()
            .read(|s| (s.revision(), s.snapshot(), s.path().map(ToOwned::to_owned)));
        let wall = self.home.desktop.now();
        let sender = self.autosave.done.0.clone();
        let ctx = ctx.clone();
        let spawned = std::thread::Builder::new()
            .name("autosave".to_owned())
            .spawn(move || {
                let result = slot
                    .write(&document, project.as_deref(), wall)
                    .map_err(|error| home::reason(&error));
                let _ = sender.send(Done {
                    revision,
                    started: now,
                    result,
                });
                ctx.request_repaint();
            });
        match spawned {
            Ok(_) => self.autosave.in_flight = true,
            Err(error) => self.copy_failed(now, &error.to_string()),
        }
    }

    /// The writing thread is done.
    fn copied(&mut self, done: Done) {
        let state = &mut self.autosave;
        state.in_flight = false;
        if state.stale {
            // The work was saved while it wrote: the copy is not wanted.
            state.stale = false;
            if let Some(recovery) = &state.recovery {
                recovery.slot().clear();
            }
            state.on_disk = false;
            return;
        }
        match done.result {
            Ok(()) => {
                state.on_disk = true;
                state.failing = false;
                state.timer.wrote(done.started, done.revision);
                if let Some(old) = state.recovered.take() {
                    old.discard();
                }
            }
            Err(why) => {
                let now = done.started;
                self.copy_failed(now, &why);
            }
        }
    }

    /// A copy could not be written: retry later, and say so once.
    fn copy_failed(&mut self, now: Duration, why: &str) {
        let state = &mut self.autosave;
        state.timer.failed(now);
        if !std::mem::replace(&mut state.failing, true) {
            self.toasts.push(Toast::warning(format!(
                "Autosave couldn’t keep a copy of your changes ({}). It will try again.",
                why.trim_end_matches('.')
            )));
        }
    }

    /// There is no copy to keep: removes this run's, or has the thread
    /// that is writing it do so.
    fn drop_copy(&mut self) {
        let state = &mut self.autosave;
        if state.in_flight {
            state.stale = true;
        } else if state.on_disk {
            if let Some(recovery) = &state.recovery {
                recovery.slot().clear();
            }
            state.on_disk = false;
        }
    }

    /// The app is closing: finishes the copy being written and ends this
    /// run's claim. Unsaved work that nobody was asked about (the window is
    /// closing without the question, for example from the system's own Quit
    /// menu) is copied one last time and kept, to be offered at the next
    /// launch; everything else this run made is removed.
    pub(super) fn finish_autosave(&mut self, patience: Duration) {
        if self.autosave.in_flight
            && let Ok(done) = self.autosave.done.1.recv_timeout(patience)
        {
            self.copied(done);
        }
        let unsaved = self.editor.session().read(|s| s.has_unsaved_changes());
        let unasked = unsaved && !self.closing;
        let keep = unasked && self.settings.autosave;
        if keep {
            self.write_copy_now();
        }
        let state = &mut self.autosave;
        // The old copy of recovered work goes once the work is safe
        // elsewhere: this run's copy is there, or the work was saved or
        // given up. Unasked work with autosave off has no other copy, so
        // its old one stays for the next launch (dropping it leaves it).
        if let Some(old) = state.recovered.take()
            && ((keep && state.on_disk) || !unasked)
        {
            old.discard();
        }
        if let Some(recovery) = state.recovery.take() {
            recovery.finish(keep && state.on_disk);
        }
    }

    /// Writes the copy now, on this thread.
    fn write_copy_now(&mut self) {
        let Some(slot) = self.autosave.recovery.as_ref().map(|r| r.slot().clone()) else {
            return;
        };
        let (document, project) = self
            .editor
            .session()
            .read(|s| (s.snapshot(), s.path().map(ToOwned::to_owned)));
        let now = self.home.desktop.now();
        if slot.write(&document, project.as_deref(), now).is_ok() {
            self.autosave.on_disk = true;
        }
    }

    /// Whether the question about work from an earlier run is showing: it
    /// waits while the window holds unsaved changes, such as work just
    /// recovered, so that answering it can never replace them.
    pub(super) fn is_recovery_asking(&self) -> bool {
        !self.autosave.offers.is_empty()
            && !self.autosave.later
            && !self.editor.has_unsaved_changes()
    }

    /// Closes the question without an answer: nothing is thrown away, and
    /// the person is told how to be asked again (Home has no Actions panel).
    fn recover_later(&mut self) {
        self.autosave.later = true;
        let way = if self.home.showing {
            "open a project, then choose File, Recover unsaved changes…"
        } else {
            "choose File, Recover unsaved changes…"
        };
        self.toasts.push(Toast::info(format!(
            "The unsaved changes are kept. To be asked again, {way}"
        )));
    }

    /// File, Recover unsaved changes…: asks again about work kept from an
    /// earlier run, after the question was closed. While the window holds
    /// unsaved changes the question waits for them, as it always does.
    pub fn ask_recovery_again(&mut self) {
        if self.autosave.offers.is_empty() {
            return;
        }
        self.autosave.later = false;
        if self.editor.has_unsaved_changes() {
            self.toasts.push(Toast::info(
                "Save the changes in this window first. Then Moshionly asks about the work it \
                 kept.",
            ));
        }
    }

    /// Answers the question with Recover: the work takes the place of the
    /// project in the window, unsaved. Its project's file is not touched
    /// until the person saves.
    pub fn recover(&mut self) {
        let Some(offer) = self.autosave.offers.pop_front() else {
            return;
        };
        let name = offer_name(&offer);
        let document = match offer.load() {
            Ok(document) => document,
            Err(error) => {
                self.toasts.push(Toast::error(format!(
                    "Couldn’t recover the unsaved changes to “{name}”: {}.",
                    home::reason(&std::io::Error::other(error.to_string())).trim_end_matches('.')
                )));
                offer.discard();
                return;
            }
        };
        // Back in the project's file when it is still there; otherwise the
        // work is an unsaved project, and Save asks where.
        let project = offer.project.clone().filter(|path| path.is_file());
        self.leave_project(project.as_deref());
        let own_file = project.clone();
        self.editor.session().write(|session| {
            session.replace(document, None);
            if own_file.is_some() {
                session.set_path(own_file);
            }
        });
        if let Some(path) = &project {
            self.settings.remember(path);
        }
        self.after_replace();
        self.home.showing = false;
        let lost = offer.project.is_some() && project.is_none();
        // The old copy stays until this run's has been written.
        self.autosave.timer.rush();
        if let Some(old) = self.autosave.recovered.replace(offer) {
            old.discard();
        }
        self.toasts.push(Toast::info(if lost {
            format!(
                "Recovered the unsaved changes to “{name}”. Its file is gone, so Save will ask \
                 where to keep them."
            )
        } else {
            format!("Recovered the unsaved changes to “{name}”. Save to keep them.")
        }));
    }

    /// Answers the question with Discard: the work is thrown away.
    pub fn discard_recovery(&mut self) {
        if let Some(offer) = self.autosave.offers.pop_front() {
            offer.discard();
        }
    }

    /// The question about work from an earlier run, while it is open.
    pub(super) fn recovery_prompt(&mut self, ctx: &Context) {
        if !self.is_recovery_asking() {
            return;
        }
        let Some((name, saved)) = self.recovery_question() else {
            return;
        };
        let theme = Theme::of_ctx(ctx);
        let ago = home::edited_ago(saved, self.home.desktop.now());
        let ago = ago.trim_start_matches("Edited ");
        let waiting = self.autosave.offers.len() - 1;
        let earlier = self
            .autosave
            .offers
            .front()
            .is_some_and(|offer| offer.earlier);
        let mut answer = None;
        // A click beside it is not an answer: only the close button and
        // Escape put it off.
        let shown = ModalFrame::new("Recover unsaved changes")
            .width(420.0)
            .backdrop_closes(false)
            .show(ctx, |ui| {
                ui.label(
                    RichText::new(format!(
                        "Moshionly closed unexpectedly. Recover the unsaved changes to “{name}”?"
                    ))
                    .font(theme.body())
                    .color(theme.color.text),
                );
                let which = if earlier {
                    " This is an earlier copy of the same project."
                } else {
                    ""
                };
                let more = format!(
                    "The changes were kept safe {ago}.{which}{}",
                    waiting_note(waiting)
                );
                ui.label(
                    RichText::new(more)
                        .font(theme.body())
                        .color(theme.color.text_secondary),
                );
                modal_footer(ui, |ui| {
                    if ui.add(TextButton::primary("Recover")).clicked() {
                        answer = Some(true);
                    }
                    if ui
                        .add(TextButton::new("Discard").kind(ButtonKind::Quiet))
                        .clicked()
                    {
                        answer = Some(false);
                    }
                });
            });
        match answer {
            Some(true) => self.recover(),
            Some(false) => self.discard_recovery(),
            // Closed without an answer (Escape, the close button): nothing
            // is thrown away. The work stays where it is, to be asked about
            // from File in the Actions panel, and at the next launch.
            None if shown.close_requested => self.recover_later(),
            None => {}
        }
    }
}

/// What the question says about the projects that wait behind it: nothing
/// for none, and the count in plain words for more.
fn waiting_note(waiting: usize) -> String {
    match waiting {
        0 => String::new(),
        1 => " 1 more project to ask about after this.".to_owned(),
        more => format!(" {more} more projects to ask about after this."),
    }
}

/// The name of the project a leftover is of, as the editor shows it.
fn offer_name(offer: &Leftover) -> String {
    match &offer.project {
        Some(path) => home::display_name(&offer.name, path),
        None if offer.name.trim().is_empty() => "Untitled".to_owned(),
        None => offer.name.trim().to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn secs(n: u64) -> Duration {
        Duration::from_secs(n)
    }

    #[test]
    fn a_copy_that_finishes_after_the_work_was_saved_is_removed_not_kept() {
        use moshionly_render::{AssetLoader, FontLibrary, Renderer};

        let folder =
            std::env::temp_dir().join(format!("moshionly-stale-copy-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        let renderer = Renderer::new(FontLibrary::bundled(), AssetLoader::default());
        let mut shell = Shell::headless(
            crate::settings::Settings::default(),
            super::super::untitled_session(),
            renderer,
        );
        shell.set_recovery_folder(Some(folder.clone()));
        let copies = || {
            std::fs::read_dir(&folder)
                .unwrap()
                .flatten()
                .filter(|entry| entry.path().extension().is_some_and(|e| e == "moshi"))
                .count()
        };

        // The writing thread has made the copy and has not reported yet.
        let slot = shell.autosave.recovery.as_ref().unwrap().slot().clone();
        slot.write(shell.editor().document(), None, SystemTime::now())
            .unwrap();
        shell.autosave.in_flight = true;
        assert_eq!(copies(), 1);
        // The work is saved meanwhile: the copy is not wanted.
        shell.drop_copy();
        assert_eq!(copies(), 1, "it cannot be removed under the thread");
        // The thread reports: now it goes.
        shell.copied(Done {
            revision: 1,
            started: Duration::ZERO,
            result: Ok(()),
        });
        assert_eq!(copies(), 0);
        assert!(!shell.is_autosaving() && !shell.has_recovery_copy());
        shell.prepare_to_quit();
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn the_question_counts_the_projects_waiting_in_plain_words() {
        assert_eq!(waiting_note(0), "");
        assert_eq!(waiting_note(1), " 1 more project to ask about after this.");
        assert_eq!(waiting_note(2), " 2 more projects to ask about after this.");
        assert_eq!(
            waiting_note(11),
            " 11 more projects to ask about after this."
        );
    }

    /// A shell with unsaved work and a recovery folder of its own.
    fn shell_with_unsaved_work(name: &str) -> (Shell, std::path::PathBuf) {
        use moshionly_core::Edit;
        use moshionly_render::{AssetLoader, FontLibrary, Renderer};

        let folder = std::env::temp_dir().join(format!("moshionly-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        let renderer = Renderer::new(FontLibrary::bundled(), AssetLoader::default());
        let mut shell = Shell::headless(
            crate::settings::Settings::default(),
            super::super::untitled_session(),
            renderer,
        );
        shell.set_recovery_folder(Some(folder.clone()));
        let scene = shell.editor().document().artboards()[0].clone();
        shell
            .editor_mut()
            .apply("Recolour", &[Edit::set(scene, "fill", "#336699")])
            .unwrap();
        (shell, folder)
    }

    fn files_in(folder: &std::path::Path, extension: &str) -> usize {
        std::fs::read_dir(folder)
            .unwrap()
            .flatten()
            .filter(|entry| entry.path().extension().is_some_and(|e| e == extension))
            .count()
    }

    #[test]
    fn closing_does_not_wait_for_a_write_that_does_not_end_and_leaves_no_strays() {
        let (mut shell, folder) = shell_with_unsaved_work("slow-close");
        let slot = shell.autosave.recovery.as_ref().unwrap().slot().clone();
        // A writer that is slow, and never reports in this test; the person
        // said not to save.
        shell.autosave.in_flight = true;
        shell.closing = true;
        let began = std::time::Instant::now();
        shell.finish_autosave(Duration::from_millis(50));
        assert!(
            began.elapsed() < Duration::from_secs(2),
            "it gave up waiting"
        );
        assert!(shell.autosave.recovery.is_none());
        assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 0);

        // The slow write lands after the close.
        slot.write(shell.editor().document(), None, SystemTime::now())
            .unwrap();
        assert_eq!(files_in(&folder, "moshi"), 1);
        // The next launch clears it away, and offers nothing.
        let (next, found) = Recovery::start(&folder).unwrap();
        assert!(found.is_empty());
        assert_eq!(files_in(&folder, "moshi") + files_in(&folder, "json"), 0);
        next.finish(false);
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn quitting_keeps_the_work_even_when_the_writer_is_too_slow_to_wait_for() {
        let (mut shell, folder) = shell_with_unsaved_work("slow-quit");
        shell.autosave.in_flight = true;
        // Nobody was asked (the system's own Quit): the copy is written
        // here, on the way out, and kept.
        let began = std::time::Instant::now();
        shell.finish_autosave(Duration::from_millis(50));
        assert!(
            began.elapsed() < Duration::from_secs(2),
            "it gave up waiting"
        );
        assert_eq!(files_in(&folder, "moshi"), 1, "written on the way out");

        let (_next, found) = Recovery::start(&folder).unwrap();
        assert_eq!(found.len(), 1, "offered at the next launch");
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn nothing_is_due_until_something_changes_or_after_a_copy_was_made() {
        let mut timer = Timer::default();
        assert_eq!(timer.wait(secs(10)), None);
        timer.observe(secs(10), 1);
        assert!(timer.wait(secs(10)).is_some());
        timer.wrote(secs(12), 1);
        assert_eq!(timer.wait(secs(13)), None);
        // Looking again at what is already copied is not a change.
        timer.observe(secs(20), 1);
        assert_eq!(timer.wait(secs(40)), None);
    }

    #[test]
    fn work_done_while_the_copy_was_off_counts_as_a_change_once_it_is_on() {
        let mut timer = Timer::default();
        timer.observe(secs(10), 7);
        timer.wrote(secs(12), 7);
        // Off: nothing is copied, and the timer is let go each frame.
        timer.reset();
        assert_eq!(timer.wait(secs(100)), None);
        // On again, with the same unsaved work as when it went off.
        timer.observe(secs(100), 7);
        assert_eq!(timer.wait(secs(100)), Some(QUIET));
    }

    #[test]
    fn a_change_is_copied_after_a_quiet_moment() {
        let mut timer = Timer::default();
        timer.reset();
        timer.observe(secs(100), 1);
        assert_eq!(timer.wait(secs(100)), Some(QUIET));
        assert_eq!(timer.wait(secs(101)), Some(secs(1)));
        assert_eq!(timer.wait(secs(102)), Some(Duration::ZERO));
        assert_eq!(timer.wait(secs(150)), Some(Duration::ZERO));
    }

    #[test]
    fn each_change_waits_for_a_new_quiet_moment() {
        let mut timer = Timer::default();
        timer.reset();
        timer.observe(secs(100), 1);
        timer.observe(secs(101), 2);
        timer.observe(secs(101), 2);
        // Two seconds after the last change, not the first.
        assert_eq!(timer.wait(secs(102)), Some(secs(1)));
        assert_eq!(timer.wait(secs(103)), Some(Duration::ZERO));
    }

    #[test]
    fn continuous_work_is_copied_at_least_every_half_minute() {
        let mut timer = Timer::default();
        timer.reset();
        // A change every second, never quiet for two.
        for second in 0..=40 {
            timer.observe(secs(100 + second), second + 1);
            let due = timer.wait(secs(100 + second)).unwrap().is_zero();
            assert_eq!(due, second >= 30, "at {second} seconds");
        }
    }

    #[test]
    fn changes_made_while_writing_stay_waiting() {
        let mut timer = Timer::default();
        timer.reset();
        timer.observe(secs(100), 1);
        // The copy of revision 1 started at 102; revision 2 came meanwhile.
        timer.observe(secs(103), 2);
        timer.wrote(secs(102), 1);
        assert!(timer.wait(secs(105)).is_some());
        // The copy of the newest revision leaves nothing waiting.
        timer.wrote(secs(105), 2);
        assert_eq!(timer.wait(secs(106)), None);
    }

    #[test]
    fn a_failed_copy_is_tried_again_later_not_at_once() {
        let mut timer = Timer::default();
        timer.reset();
        timer.observe(secs(100), 1);
        timer.failed(secs(102));
        assert_eq!(timer.wait(secs(103)), Some(RETRY - secs(1)));
        assert_eq!(timer.wait(secs(102) + RETRY), Some(Duration::ZERO));
    }

    #[test]
    fn rushed_work_is_due_at_once_whatever_changes() {
        let mut timer = Timer::default();
        timer.reset();
        timer.rush();
        assert_eq!(timer.wait(secs(100)), Some(Duration::ZERO));
        timer.observe(secs(100), 6);
        assert_eq!(timer.wait(secs(100)), Some(Duration::ZERO));
    }
}
