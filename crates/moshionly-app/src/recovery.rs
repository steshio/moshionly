//! Recovery copies: the files autosave keeps so that work survives a crash.
//!
//! Autosave never writes the person's own project file; only Save does. It
//! keeps a copy of the open project in the app's own recovery folder. Each
//! run of the app claims three files there, named alike:
//!
//! - `<run>.lock`: held locked by the operating system for as long as the
//!   app runs. The system lets go of it when the app ends, however it ends,
//!   and the file stays: a lock file nobody holds is what a crash leaves
//!   behind.
//! - `<run>.moshi`: the copy, an ordinary project file.
//! - `<run>.json`: which project the copy is of, and when it was written.
//!
//! A normal close removes all three, unless it left unsaved work that was
//! never asked about. The next launch looks for lock files nobody holds
//! ([`Recovery::start`]) and offers what they guard ([`Leftover`]); copies
//! and notes with no lock file at all (a write that outlasted its run's
//! close) are removed.

use std::collections::HashSet;
use std::fs::{File, TryLockError};
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use moshionly_core::{Document, io};
use serde::{Deserialize, Serialize};

/// The extension of a lock file.
const LOCK: &str = "lock";

/// What is kept about a copy, beside it.
#[derive(Serialize, Deserialize)]
struct Note {
    /// The project file the copy is of; `None` for a project never saved.
    project: Option<PathBuf>,
    /// The project's own name, which may be empty.
    name: String,
    /// When the copy was written, in seconds since 1970.
    saved: u64,
}

/// The files of one run's copy. Cheap to clone, so a thread can write it.
#[derive(Clone, Debug)]
pub struct Slot {
    document: PathBuf,
    note: PathBuf,
}

impl Slot {
    fn named(folder: &Path, run: &str) -> Self {
        Self {
            document: folder.join(format!("{run}.{}", io::EXTENSION)),
            note: folder.join(format!("{run}.json")),
        }
    }

    /// Writes the copy of `document`, the content of `project`'s file (if it
    /// has one) as the window holds it. Each file is written whole to a
    /// temporary one, flushed to the disk and moved into place, so a crash
    /// or a power cut leaves the last whole copy, never half of a new one.
    /// Slow for a large project: call it from a thread of its own.
    pub fn write(
        &self,
        document: &Document,
        project: Option<&Path>,
        now: SystemTime,
    ) -> std::io::Result<()> {
        write_whole(&self.document, io::to_string(document).as_bytes())?;
        let note = Note {
            project: project.map(Path::to_owned),
            name: document.name.clone(),
            saved: now.duration_since(UNIX_EPOCH).unwrap_or_default().as_secs(),
        };
        let text = serde_json::to_string(&note).map_err(std::io::Error::other)?;
        write_whole(&self.note, text.as_bytes())
    }

    /// Removes the copy, if there is one.
    pub fn clear(&self) {
        for path in [&self.document, &self.note] {
            let _ = std::fs::remove_file(path);
            let _ = std::fs::remove_file(temporary(path));
        }
    }

    fn read_note(&self) -> Option<Note> {
        let text = std::fs::read_to_string(&self.note).ok()?;
        serde_json::from_str(&text).ok()
    }
}

/// The temporary file `path` is written through.
fn temporary(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(".tmp");
    PathBuf::from(name)
}

/// Writes `bytes` to `path` through a temporary file next to it.
fn write_whole(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let temporary = temporary(path);
    let written = (|| {
        let mut file = File::create(&temporary)?;
        file.write_all(bytes)?;
        file.sync_all()
    })()
    .and_then(|()| std::fs::rename(&temporary, path));
    if written.is_err() {
        let _ = std::fs::remove_file(&temporary);
    }
    written
}

/// This run's claim on the recovery folder.
///
/// Dropping it without [`finish`](Self::finish) leaves the files as a crash
/// would: the lock is let go and the files stay.
#[derive(Debug)]
pub struct Recovery {
    slot: Slot,
    lock_path: PathBuf,
    lock: File,
}

impl Recovery {
    /// Claims a place in `folder` (made if it is not there) and finds what
    /// earlier runs left behind that is worth offering, newest first. Of
    /// one project's copies the older ones are marked
    /// ([`Leftover::earlier`]), not dropped. A copy whose project file was
    /// changed since is no longer newer than it, and is cleared away with
    /// the rest that cannot be used. Says in plain words why the folder
    /// cannot be used.
    pub fn start(folder: &Path) -> Result<(Self, Vec<Leftover>), String> {
        let fail =
            |what: &str, error: std::io::Error| format!("{what}: {}", crate::home::reason(&error));
        std::fs::create_dir_all(folder).map_err(|error| fail("no folder for it", error))?;
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let run = format!("{}-{nanos}", std::process::id());
        let lock_path = folder.join(format!("{run}.{LOCK}"));
        let lock = File::create(&lock_path).map_err(|error| fail("no lock file", error))?;
        lock.try_lock()
            .map_err(|error| fail("no lock", std::io::Error::other(error.to_string())))?;
        let recovery = Self {
            slot: Slot::named(folder, &run),
            lock_path,
            lock,
        };
        remove_orphans(folder);
        let found = leftovers(folder, &run);
        Ok((recovery, found))
    }

    /// The files of this run's copy.
    pub fn slot(&self) -> &Slot {
        &self.slot
    }

    /// The run ends normally. With `keep` the copy stays, to be offered at
    /// the next launch (unsaved work that nobody was asked about); without
    /// it everything this run made is removed.
    pub fn finish(self, keep: bool) {
        if keep {
            return;
        }
        let Self {
            slot,
            lock_path,
            lock,
        } = self;
        slot.clear();
        drop(lock);
        let _ = std::fs::remove_file(lock_path);
    }
}

/// What a run that did not end normally left: unsaved work, to recover or
/// to discard. Holds the dead run's lock until it is answered, so that
/// another window starting now does not offer it too.
#[derive(Debug)]
pub struct Leftover {
    slot: Slot,
    lock_path: PathBuf,
    lock: File,
    /// The project file the work is on; `None` when it was never saved.
    pub project: Option<PathBuf>,
    /// A newer copy of the same project is offered too, so this one is the
    /// work as it was earlier, and different work, not a part of it.
    pub earlier: bool,
    /// The project's own name, which may be empty.
    pub name: String,
    /// When the copy was last written.
    pub saved: SystemTime,
}

impl Leftover {
    /// Reads the copy.
    pub fn load(&self) -> Result<Document, io::LoadError> {
        io::load(&self.slot.document)
    }

    /// Removes the copy: it was recovered or thrown away.
    pub fn discard(self) {
        let Self {
            slot,
            lock_path,
            lock,
            ..
        } = self;
        drop(lock);
        slot.clear();
        let _ = std::fs::remove_file(lock_path);
    }
}

/// The copies in `folder` that no running app holds, other than `own`'s,
/// worth offering: newest first. Copies that cannot be used are removed.
fn leftovers(folder: &Path, own: &str) -> Vec<Leftover> {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return Vec::new();
    };
    let mut found: Vec<Leftover> = Vec::new();
    for entry in entries.flatten() {
        let lock_path = entry.path();
        if lock_path.extension().is_none_or(|e| e != LOCK) {
            continue;
        }
        let Some(run) = lock_path.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        if run == own {
            continue;
        }
        let Ok(lock) = File::open(&lock_path) else {
            continue;
        };
        // Held: that run is alive (another window of the app).
        if is_held(&lock) {
            continue;
        }
        let slot = Slot::named(folder, run);
        match slot.read_note().filter(|note| is_newer(&slot, note)) {
            Some(note) => found.push(Leftover {
                slot,
                lock_path,
                lock,
                project: note.project,
                earlier: false,
                name: note.name,
                saved: UNIX_EPOCH + Duration::from_secs(note.saved),
            }),
            None => {
                drop(lock);
                slot.clear();
                let _ = std::fs::remove_file(lock_path);
            }
        }
    }
    found.sort_by_key(|leftover| std::cmp::Reverse(leftover.saved));
    // Two copies of one project are two crashes with different work: both
    // are asked about, the older one marked, and none is dropped unasked.
    let mut projects = HashSet::new();
    for leftover in &mut found {
        leftover.earlier = leftover
            .project
            .as_ref()
            .is_some_and(|project| !projects.insert(project.clone()));
    }
    found
}

/// Removes copies and notes that have no lock file beside them. A run makes
/// its lock file first and removes it last, so these are only what a write
/// that was still going when its run finished (it waited as long as it
/// would) left behind. Files that are not named like a run's are not
/// touched.
fn remove_orphans(folder: &Path) {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
            continue;
        };
        let Some((run, rest)) = name.split_once('.') else {
            continue;
        };
        let ours = matches!(rest, "moshi" | "json" | "moshi.tmp" | "json.tmp");
        if ours && is_run_name(run) && !folder.join(format!("{run}.{LOCK}")).exists() {
            let _ = std::fs::remove_file(path);
        }
    }
}

/// Whether `name` is what [`Recovery::start`] names a run: the process's
/// number, a dash and a time.
fn is_run_name(name: &str) -> bool {
    name.split_once('-').is_some_and(|(process, time)| {
        [process, time]
            .iter()
            .all(|part| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit()))
    })
}

/// Takes `lock` for good if no other process holds it, and says whether one
/// does. A process that has only just ended (the crash that is being
/// recovered from, and the app started again at once) can still hold it for
/// a moment while the system clears up after it, so a few more tries are made
/// before saying it is alive.
fn is_held(lock: &File) -> bool {
    const TRIES: u32 = 5;
    for attempt in 1..=TRIES {
        match lock.try_lock() {
            Ok(()) => return false,
            Err(TryLockError::WouldBlock) if attempt < TRIES => {
                std::thread::sleep(Duration::from_millis(50));
            }
            Err(_) => return true,
        }
    }
    true
}

/// Whether the copy is of work newer than its project's file: written after
/// the file was last changed (or the file is gone, or never was).
fn is_newer(slot: &Slot, note: &Note) -> bool {
    let modified = |path: &Path| std::fs::metadata(path).and_then(|m| m.modified()).ok();
    let Some(copy) = modified(&slot.document) else {
        return false;
    };
    match note.project.as_deref().and_then(modified) {
        Some(project) => copy > project,
        None => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A folder of the test's own, removed afterwards.
    struct Scratch(PathBuf);

    impl Scratch {
        fn new(name: &str) -> Self {
            let folder = std::env::temp_dir().join(format!(
                "moshionly-recovery-test-{name}-{}",
                std::process::id()
            ));
            let _ = std::fs::remove_dir_all(&folder);
            std::fs::create_dir_all(&folder).unwrap();
            Self(folder)
        }

        fn recovery(&self) -> PathBuf {
            self.0.join("recovery")
        }

        /// How many files are in the recovery folder.
        fn files(&self) -> usize {
            std::fs::read_dir(self.recovery()).map_or(0, Iterator::count)
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn document(name: &str) -> Document {
        Document::new(name)
    }

    /// Makes `path` look last changed at `time`.
    fn touch(path: &Path, time: SystemTime) {
        File::options()
            .write(true)
            .open(path)
            .unwrap()
            .set_modified(time)
            .unwrap();
    }

    #[test]
    fn a_run_that_ends_normally_leaves_nothing_behind() {
        let scratch = Scratch::new("normal");
        let (recovery, found) = Recovery::start(&scratch.recovery()).unwrap();
        assert!(found.is_empty());
        recovery
            .slot()
            .write(&document("A"), None, SystemTime::now())
            .unwrap();
        assert_eq!(scratch.files(), 3, "lock, copy and note");
        recovery.finish(false);
        assert_eq!(scratch.files(), 0);
    }

    #[test]
    fn a_run_that_crashes_leaves_its_work_to_offer() {
        let scratch = Scratch::new("crash");
        let project = scratch.0.join("Teaser.moshi");
        let (recovery, _) = Recovery::start(&scratch.recovery()).unwrap();
        let at = UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        recovery
            .slot()
            .write(&document("Launch day"), Some(&project), at)
            .unwrap();
        // The app ends without finishing: the lock is let go, files stay.
        drop(recovery);

        let (_next, found) = Recovery::start(&scratch.recovery()).unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].project.as_deref(), Some(project.as_path()));
        assert_eq!(found[0].name, "Launch day");
        assert_eq!(found[0].saved, at);
        assert_eq!(found[0].load().unwrap().name, "Launch day");
    }

    #[test]
    fn work_of_a_window_still_running_is_not_offered() {
        let scratch = Scratch::new("alive");
        let (first, _) = Recovery::start(&scratch.recovery()).unwrap();
        first
            .slot()
            .write(&document("A"), None, SystemTime::now())
            .unwrap();
        let (_second, found) = Recovery::start(&scratch.recovery()).unwrap();
        assert!(found.is_empty());
        assert_eq!(
            scratch.files(),
            3 + 1,
            "and nothing of the first was touched"
        );
    }

    #[test]
    fn work_waits_for_an_answer_and_is_gone_after_it() {
        let scratch = Scratch::new("answer");
        let (crashed, _) = Recovery::start(&scratch.recovery()).unwrap();
        crashed
            .slot()
            .write(&document("A"), None, SystemTime::now())
            .unwrap();
        drop(crashed);

        // Asked, not answered, and the app ends again: asked again.
        let (second, found) = Recovery::start(&scratch.recovery()).unwrap();
        assert_eq!(found.len(), 1);
        // While it waits, another window does not offer it too.
        let (_third, also) = Recovery::start(&scratch.recovery()).unwrap();
        assert!(also.is_empty());
        drop(found);
        drop(second);
        let (fourth, found) = Recovery::start(&scratch.recovery()).unwrap();
        assert_eq!(found.len(), 1);

        for offer in found {
            offer.discard();
        }
        fourth.finish(false);
        let (_fifth, found) = Recovery::start(&scratch.recovery()).unwrap();
        assert!(found.is_empty());
    }

    #[test]
    fn a_copy_that_is_not_newer_than_its_project_is_cleared_away() {
        let scratch = Scratch::new("stale");
        let project = scratch.0.join("Teaser.moshi");
        io::save(&document("Teaser"), &project).unwrap();
        let (crashed, _) = Recovery::start(&scratch.recovery()).unwrap();
        crashed
            .slot()
            .write(&document("Teaser"), Some(&project), SystemTime::now())
            .unwrap();
        drop(crashed);
        // The file was saved, by another program or window, after the copy.
        touch(&project, SystemTime::now() + Duration::from_secs(60));

        let (own, found) = Recovery::start(&scratch.recovery()).unwrap();
        assert!(found.is_empty());
        own.finish(false);
        assert_eq!(scratch.files(), 0, "the unusable copy is removed too");
    }

    #[test]
    fn a_copy_of_a_project_whose_file_is_gone_is_still_offered() {
        let scratch = Scratch::new("gone");
        let project = scratch.0.join("Gone.moshi");
        let (crashed, _) = Recovery::start(&scratch.recovery()).unwrap();
        crashed
            .slot()
            .write(&document("Gone"), Some(&project), SystemTime::now())
            .unwrap();
        drop(crashed);
        let (_own, found) = Recovery::start(&scratch.recovery()).unwrap();
        assert_eq!(found.len(), 1);
    }

    #[test]
    fn an_older_copy_of_a_project_is_offered_after_the_newest_not_dropped() {
        let scratch = Scratch::new("newest");
        let project = scratch.0.join("Teaser.moshi");
        let base = UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        for (name, age) in [("Older", 0), ("Newest", 600)] {
            let (crashed, _) = Recovery::start(&scratch.recovery()).unwrap();
            crashed
                .slot()
                .write(
                    &document(name),
                    Some(&project),
                    base + Duration::from_secs(age),
                )
                .unwrap();
            drop(crashed);
        }
        let (_own, found) = Recovery::start(&scratch.recovery()).unwrap();
        assert_eq!(found.len(), 2, "different work, each one asked about");
        assert_eq!(found[0].name, "Newest");
        assert!(!found[0].earlier);
        assert_eq!(found[1].name, "Older");
        assert!(found[1].earlier, "and the older one says so");
        assert_eq!(scratch.files(), 3 * 2 + 1, "nothing was removed");
    }

    #[test]
    fn copies_of_different_projects_are_not_earlier_than_each_other() {
        let scratch = Scratch::new("different");
        for (name, project) in [("A", Some("A.moshi")), ("B", Some("B.moshi")), ("C", None)] {
            let (crashed, _) = Recovery::start(&scratch.recovery()).unwrap();
            let project = project.map(|file| scratch.0.join(file));
            crashed
                .slot()
                .write(&document(name), project.as_deref(), SystemTime::now())
                .unwrap();
            drop(crashed);
        }
        let (_own, found) = Recovery::start(&scratch.recovery()).unwrap();
        assert_eq!(found.len(), 3);
        assert!(found.iter().all(|offer| !offer.earlier));
    }

    #[test]
    fn work_of_an_unsaved_project_is_offered_without_a_file() {
        let scratch = Scratch::new("untitled");
        let (crashed, _) = Recovery::start(&scratch.recovery()).unwrap();
        crashed
            .slot()
            .write(&document("Sketch"), None, SystemTime::now())
            .unwrap();
        drop(crashed);
        let (_own, found) = Recovery::start(&scratch.recovery()).unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].project, None);
    }

    #[test]
    fn a_write_that_outlasts_its_runs_close_leaves_nothing_behind_for_good() {
        let scratch = Scratch::new("orphans");
        let (recovery, _) = Recovery::start(&scratch.recovery()).unwrap();
        let slot = recovery.slot().clone();
        recovery.finish(false);
        assert_eq!(scratch.files(), 0);
        // The writing thread was slow, and finishes after the close.
        slot.write(&document("Late"), None, SystemTime::now())
            .unwrap();
        let late = slot.document.with_extension("moshi.tmp");
        std::fs::write(&late, "half").unwrap();
        // Not ours: nothing names a run like this.
        let other = scratch.recovery().join("notes.json");
        std::fs::write(&other, "{}").unwrap();
        assert_eq!(scratch.files(), 4);

        let (_next, found) = Recovery::start(&scratch.recovery()).unwrap();
        assert!(found.is_empty());
        assert_eq!(scratch.files(), 1 + 1, "this run's lock and the stranger");
        assert!(other.exists());
    }

    #[test]
    fn files_of_a_running_window_are_not_orphans() {
        let scratch = Scratch::new("not-orphans");
        let (first, _) = Recovery::start(&scratch.recovery()).unwrap();
        first
            .slot()
            .write(&document("A"), None, SystemTime::now())
            .unwrap();
        assert_eq!(scratch.files(), 3);
        // Another window starts and looks around.
        let (_second, found) = Recovery::start(&scratch.recovery()).unwrap();
        assert!(found.is_empty());
        assert_eq!(scratch.files(), 3 + 1, "the first window's three are kept");
    }

    #[test]
    fn a_run_is_named_by_its_process_and_time() {
        assert!(is_run_name("123-456789"));
        assert!(!is_run_name("notes"));
        assert!(!is_run_name("123-"));
        assert!(!is_run_name("-456"));
        assert!(!is_run_name("12a-34"));
    }

    #[test]
    fn a_failing_folder_says_why() {
        let scratch = Scratch::new("blocked");
        // A file where the folder should be.
        let blocker = scratch.0.join("file");
        std::fs::write(&blocker, "x").unwrap();
        let why = Recovery::start(&blocker.join("recovery")).unwrap_err();
        assert!(why.starts_with("no folder for it"), "{why}");
    }
}
