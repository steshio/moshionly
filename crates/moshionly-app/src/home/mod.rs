//! The home screen: the person's projects, as a grid of cards.
//!
//! Home lists every project in the Projects folder (`Moshionly` in the
//! Documents folder) and the projects opened lately from anywhere else,
//! newest first. This module holds what Home knows and does to files, as
//! plain functions tested without a window: listing projects, saying how
//! long ago one was edited, and making, renaming and copying project files.
//! [`view`] draws the page, [`thumbnails`] makes the pictures on the cards,
//! and [`desktop`] is what Home asks of the computer.
//!
//! A project's pictures, videos and sound live in the `assets` folder next
//! to it, which every project in that folder shares, and are named relative
//! to that folder. Renaming and duplicating keep a project in its folder,
//! so they move none of those files; moving a project to the Trash leaves
//! them, since other projects there may use them.

mod desktop;
mod thumbnails;
mod view;

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use moshionly_core::{Document, io};

pub use desktop::{
    Desktop, NO_RECYCLE_BIN, NativeDesktop, NoDesktop, PROJECTS_FOLDER, reveal_label, trash_name,
};
pub use thumbnails::{Thumb, Thumbnails};
pub use view::{HomeAction, HomeView, card_menu_id, home_page};

use crate::dialogs::{PROJECT_EXTENSION, is_project};
use crate::editor::assets::same_file;

/// One project on Home.
#[derive(Clone, Debug, PartialEq)]
pub struct Project {
    /// The project file.
    pub path: PathBuf,
    /// Its name: the file's, without `.moshi`.
    pub name: String,
    /// When the file was last changed.
    pub modified: SystemTime,
    /// The name of the folder it is in, for a project outside the Projects
    /// folder.
    pub folder: Option<String>,
}

impl Project {
    /// Whether the project is outside the Projects folder: listed because
    /// it was opened lately.
    pub fn is_elsewhere(&self) -> bool {
        self.folder.is_some()
    }
}

/// A project file's name without its extension.
pub fn name_of(path: &Path) -> String {
    path.file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// The name of the project in the file at `path` whose own name is
/// `document_name`, as the editor shows it: the project's own name when it
/// has one, and its file's otherwise.
pub fn display_name(document_name: &str, path: &Path) -> String {
    let own = document_name.trim();
    if own.is_empty() {
        name_of(path)
    } else {
        own.to_owned()
    }
}

/// What tells one project file from another, taken from what is already
/// known about it: on Unix its device and its number there, so that a file
/// reached by two paths (a link, another spelling) is one.
#[cfg(unix)]
type FileId = (u64, u64);

/// What tells one project file from another: its folder and its name in
/// lower case, as the file systems of other systems write them.
#[cfg(not(unix))]
type FileId = (PathBuf, String);

/// The identity of the file at `path`, whose details are `meta` and whose
/// folder, as the file system spells it, is `parent`.
#[cfg(unix)]
fn file_id(meta: &std::fs::Metadata, _parent: Option<&Path>, _path: &Path) -> Option<FileId> {
    use std::os::unix::fs::MetadataExt as _;
    Some((meta.dev(), meta.ino()))
}

#[cfg(not(unix))]
fn file_id(_meta: &std::fs::Metadata, parent: Option<&Path>, path: &Path) -> Option<FileId> {
    let name = path.file_name()?.to_string_lossy().to_lowercase();
    Some((parent?.to_owned(), name))
}

/// The projects Home lists: every project file in `projects` (the
/// Projects folder, if there is one) and those of `recent` that are still
/// there, each once, the most recently changed first. Each file's details
/// are read once and remembered, so the work grows with the number of files
/// and not with their square.
pub fn list_projects(projects: Option<&Path>, recent: &[PathBuf]) -> Vec<Project> {
    let details = |path: &Path| {
        std::fs::metadata(path)
            .ok()
            .filter(std::fs::Metadata::is_file)
    };
    let modified = |meta: &std::fs::Metadata| meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);
    let projects_canonical = projects.and_then(|folder| folder.canonicalize().ok());
    let mut listed: Vec<Project> = Vec::new();
    let mut known: HashSet<FileId> = HashSet::new();
    if let Some(folder) = projects
        && let Ok(entries) = std::fs::read_dir(folder)
    {
        for entry in entries.flatten() {
            let path = entry.path();
            if !is_project(&path) {
                continue;
            }
            let Some(meta) = details(&path) else {
                continue;
            };
            known.extend(file_id(&meta, projects_canonical.as_deref(), &path));
            listed.push(Project {
                name: name_of(&path),
                modified: modified(&meta),
                path,
                folder: None,
            });
        }
    }
    for path in recent {
        let Some(meta) = details(path) else {
            continue;
        };
        let parent = path.parent().unwrap_or(Path::new(""));
        let parent_canonical = parent.canonicalize().ok();
        // Listed already: the Projects folder's own, or an earlier one.
        if let Some(id) = file_id(&meta, parent_canonical.as_deref(), path)
            && !known.insert(id)
        {
            continue;
        }
        let inside = projects_canonical.is_some() && parent_canonical == projects_canonical;
        listed.push(Project {
            name: name_of(path),
            path: path.clone(),
            modified: modified(&meta),
            folder: (!inside).then(|| {
                parent.file_name().map_or_else(
                    || parent.display().to_string(),
                    |n| n.to_string_lossy().into_owned(),
                )
            }),
        });
    }
    listed.sort_by(|a, b| {
        b.modified
            .cmp(&a.modified)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    listed
}

/// The projects whose name contains every word of `query`, in any case.
/// A project is found by its file's name and by the name it has in its file
/// (`title`, when that is known), as its card shows it.
pub fn matching<'a>(
    projects: &'a [Project],
    query: &str,
    title: impl Fn(&Path) -> Option<String>,
) -> Vec<&'a Project> {
    let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
    if words.is_empty() {
        return projects.iter().collect();
    }
    projects
        .iter()
        .filter(|project| {
            let mut names = project.name.to_lowercase();
            if let Some(title) = title(&project.path) {
                names.push(' ');
                names.push_str(&title.to_lowercase());
            }
            words.iter().all(|word| names.contains(word.as_str()))
        })
        .collect()
}

/// "Edited 3 hours ago": how long before `now` a file changed at `then`
/// was edited, in plain words.
pub fn edited_ago(then: SystemTime, now: SystemTime) -> String {
    const MINUTE: u64 = 60;
    const HOUR: u64 = 60 * MINUTE;
    const DAY: u64 = 24 * HOUR;
    let seconds = now.duration_since(then).unwrap_or(Duration::ZERO).as_secs();
    let ago = |count: u64, unit: &str| {
        if count == 1 {
            format!("Edited 1 {unit} ago")
        } else {
            format!("Edited {count} {unit}s ago")
        }
    };
    match seconds {
        s if s < MINUTE => "Edited just now".to_owned(),
        s if s < HOUR => ago(s / MINUTE, "minute"),
        s if s < DAY => ago(s / HOUR, "hour"),
        s if s < 2 * DAY => "Edited yesterday".to_owned(),
        s if s < 30 * DAY => ago(s / DAY, "day"),
        s if s < 365 * DAY => ago(s / (30 * DAY), "month"),
        s => ago(s / (365 * DAY), "year"),
    }
}

/// Characters no project name may hold, because some system's files
/// cannot.
const FORBIDDEN: &[char] = &['/', '\\', ':', '*', '?', '"', '<', '>', '|'];

/// The longest name, in bytes, that leaves room for `.moshi` on every
/// system.
const LONGEST_NAME: usize = 200;

/// `name` made ready for a project file, or why it cannot be one, as one
/// plain sentence.
pub fn check_name(name: &str) -> Result<&str, String> {
    let name = name.trim();
    if name.is_empty() {
        return Err("Type a name for the project.".to_owned());
    }
    if name.contains(FORBIDDEN) || name.chars().any(char::is_control) {
        return Err("A name can’t have / \\ : * ? \" < > or | in it.".to_owned());
    }
    if name.starts_with('.') {
        return Err("A name can’t start with a dot.".to_owned());
    }
    if name.len() > LONGEST_NAME {
        return Err("That name is too long.".to_owned());
    }
    Ok(name)
}

/// The project file named `name` in the folder of `beside`.
fn sibling(beside: &Path, name: &str) -> PathBuf {
    beside.with_file_name(format!("{name}.{PROJECT_EXTENSION}"))
}

/// The first project file in `folder` that is not there yet, named after
/// `stem`: `stem`, then `stem 2`, `stem 3` and so on, as copies of
/// pictures are named. A number already at the end of `stem` counts on
/// from there. `first` is the first number tried; 1 tries `stem` alone.
pub fn free_project_file(folder: &Path, stem: &str, first: u32) -> PathBuf {
    let (base, numbered) = match stem.rsplit_once(' ') {
        Some((base, number)) if !base.is_empty() => match number.parse::<u32>() {
            Ok(number) => (base, number.max(first)),
            Err(_) => (stem, first),
        },
        _ => (stem, first),
    };
    (numbered..)
        .map(|n| {
            let name = if n <= 1 {
                base.to_owned()
            } else {
                format!("{base} {n}")
            };
            folder.join(format!("{name}.{PROJECT_EXTENSION}"))
        })
        .find(|path| !path.exists())
        .expect("the numbers never run out")
}

/// A file error as a part of a sentence, in plain words.
pub fn reason(error: &std::io::Error) -> String {
    match error.kind() {
        std::io::ErrorKind::NotFound => "the file or its folder is not there".to_owned(),
        std::io::ErrorKind::PermissionDenied | std::io::ErrorKind::ReadOnlyFilesystem => {
            "Moshionly may not write there".to_owned()
        }
        std::io::ErrorKind::StorageFull => "the disk is full".to_owned(),
        _ => error.to_string(),
    }
}

/// What a file held when it was written: its length, when it was last
/// changed and a hash of its bytes. New writes a project file and keeps this,
/// so that later it can tell whether the file is still exactly what New
/// wrote before taking it away again. Anything else, a file another program
/// or another window saved to, is never New's to remove.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Written {
    /// The file.
    pub path: PathBuf,
    len: u64,
    modified: SystemTime,
    hash: u64,
}

impl Written {
    /// What the file at `path` holds now.
    pub fn of(path: &Path) -> std::io::Result<Self> {
        let (len, modified, hash) = fingerprint(path)?;
        Ok(Self {
            path: path.to_owned(),
            len,
            modified,
            hash,
        })
    }

    /// Whether the file is still as it was: the same length, last changed
    /// at the same time and with the same bytes. A file that is gone, or that
    /// cannot be read, is not.
    pub fn still_holds(&self) -> bool {
        fingerprint(&self.path).is_ok_and(|now| now == (self.len, self.modified, self.hash))
    }
}

/// A file's length, last change and a hash of its bytes, read from one open
/// file so that they belong together.
fn fingerprint(path: &Path) -> std::io::Result<(u64, SystemTime, u64)> {
    use std::hash::Hasher as _;
    use std::io::Read as _;
    let mut file = std::fs::File::open(path)?;
    let meta = file.metadata()?;
    if !meta.is_file() {
        return Err(std::io::Error::other("not a file"));
    }
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes)?;
    let mut hasher = std::hash::DefaultHasher::new();
    hasher.write(&bytes);
    Ok((meta.len(), meta.modified()?, hasher.finish()))
}

/// Makes a new project file in `folder` (made first if need be), named
/// "Untitled", "Untitled 2" and so on, holding `document` under that name.
/// Returns the file and the document as saved.
pub fn create_project(
    folder: &Path,
    mut document: Document,
) -> Result<(PathBuf, Document), String> {
    std::fs::create_dir_all(folder).map_err(|error| reason(&error))?;
    let path = free_project_file(folder, "Untitled", 1);
    document.name = name_of(&path);
    io::save(&document, &path).map_err(|error| reason(&error.source))?;
    Ok((path, document))
}

/// Gives the project file `from` the name `name`, in the same folder:
/// the file is renamed and the name inside it changed to match, and
/// nothing else in it. Refuses, in one plain sentence, a name that is not
/// fit for a file or that another project in the folder has. Returns the
/// new file.
pub fn rename_project_file(from: &Path, name: &str) -> Result<PathBuf, String> {
    let name = check_name(name)?;
    let to = sibling(from, name);
    if to.exists() && !same_file(from, &to) {
        return Err(format!(
            "Another project in this folder is already called “{name}”."
        ));
    }
    let mut document = io::load(from).map_err(|error| {
        format!(
            "The project’s file can’t be read: {}.",
            error.to_string().trim_end_matches('.')
        )
    })?;
    document.name = name.to_owned();
    // A rename first, so that a change of case alone works on disks that
    // ignore case; then the name inside.
    std::fs::rename(from, &to)
        .map_err(|error| format!("The file can’t be renamed: {}.", reason(&error)))?;
    if let Err(error) = io::save(&document, &to) {
        let _ = std::fs::rename(&to, from);
        return Err(format!(
            "The file can’t be renamed: {}.",
            reason(&error.source)
        ));
    }
    Ok(to)
}

/// Copies the project file `from` next to it, under the next free name
/// ("Teaser 2"). A project named after its file is named after its copy's.
/// Returns the copy.
pub fn duplicate_project_file(from: &Path) -> Result<PathBuf, String> {
    let document = io::load(from).map_err(|error| {
        format!(
            "The project can’t be read: {}.",
            error.to_string().trim_end_matches('.')
        )
    })?;
    duplicate_document(document, from)
}

/// Writes `document`, a copy of the project whose file is `from`, next to
/// that file under the next free name, as
/// [`duplicate_project_file`] does. `from` is not touched. Returns the copy.
pub fn duplicate_document(mut document: Document, from: &Path) -> Result<PathBuf, String> {
    let folder = from.parent().unwrap_or(Path::new("."));
    let to = free_project_file(folder, &name_of(from), 2);
    if document.name.trim() == name_of(from) || document.name.trim().is_empty() {
        document.name = name_of(&to);
    }
    io::save(&document, &to)
        .map_err(|error| format!("The copy can’t be made: {}.", reason(&error.source)))?;
    Ok(to)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A folder of its own for one test, emptied first.
    pub(super) fn scratch(name: &str) -> PathBuf {
        let folder =
            std::env::temp_dir().join(format!("moshionly-app-home-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        folder
    }

    /// A project file named `name` inside, changed `age` seconds before
    /// `now`.
    fn project(path: &Path, name: &str, now: SystemTime, age: u64) {
        let mut document = crate::shell::new_document();
        document.name = name.to_owned();
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        io::save(&document, path).unwrap();
        let file = std::fs::File::options().write(true).open(path).unwrap();
        file.set_modified(now - Duration::from_secs(age)).unwrap();
    }

    #[test]
    fn home_lists_the_projects_folder_and_recent_files_newest_first() {
        let root = scratch("list");
        let now = SystemTime::now();
        let projects = root.join("Moshionly");
        project(&projects.join("Old.moshi"), "Old", now, 9000);
        project(&projects.join("New.moshi"), "New", now, 10);
        std::fs::write(projects.join("notes.txt"), "not a project").unwrap();
        std::fs::create_dir_all(projects.join("assets.moshi")).unwrap();
        let desk = root.join("Desktop/Teaser.moshi");
        project(&desk, "Teaser", now, 600);
        let gone = root.join("Desktop/Gone.moshi");
        // Opened lately from inside the folder too: listed once.
        let recent = vec![desk.clone(), gone, projects.join("New.moshi")];
        let listed = list_projects(Some(&projects), &recent);
        let names: Vec<&str> = listed.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names, ["New", "Teaser", "Old"]);
        assert_eq!(listed[1].folder.as_deref(), Some("Desktop"));
        assert!(listed[1].is_elsewhere());
        assert!(!listed[0].is_elsewhere());
        // No Projects folder, or one not made yet: only the recent files.
        assert_eq!(list_projects(None, &recent).len(), 2);
        assert_eq!(list_projects(Some(&root.join("none")), &[]).len(), 0);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_project_is_listed_once_however_it_was_reached() {
        let root = scratch("once");
        let now = SystemTime::now();
        let projects = root.join("Moshionly");
        let teaser = projects.join("Teaser.moshi");
        project(&teaser, "Teaser", now, 10);
        project(&projects.join("Logo.moshi"), "Logo", now, 20);
        let mut recent = vec![
            // Another spelling of the same path, twice, and the same again.
            projects.join("../Moshionly/./Teaser.moshi"),
            teaser.clone(),
            teaser.clone(),
        ];
        #[cfg(unix)]
        {
            // Reached through a link, from a folder of its own.
            let links = root.join("Links");
            std::fs::create_dir_all(&links).unwrap();
            std::os::unix::fs::symlink(&teaser, links.join("Linked.moshi")).unwrap();
            recent.push(links.join("Linked.moshi"));
        }
        let elsewhere = root.join("Desktop/Other.moshi");
        project(&elsewhere, "Other", now, 30);
        recent.push(elsewhere.clone());
        recent.push(elsewhere);
        let listed = list_projects(Some(&projects), &recent);
        let names: Vec<&str> = listed.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names, ["Teaser", "Logo", "Other"]);
        assert!(!listed[0].is_elsewhere(), "the folder's own listing wins");
        assert_eq!(listed[2].folder.as_deref(), Some("Desktop"));
        // Only project files in the folder, whatever is next to them.
        std::fs::write(projects.join("Teaser.moshi.bak"), "x").unwrap();
        assert_eq!(list_projects(Some(&projects), &[]).len(), 2);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn search_finds_every_word_in_any_case() {
        let at = SystemTime::UNIX_EPOCH;
        let named = |name: &str| Project {
            path: PathBuf::from(format!("/p/{name}.moshi")),
            name: name.to_owned(),
            modified: at,
            folder: None,
        };
        let all = [
            named("Launch teaser"),
            named("Logo sting"),
            named("Teaser v2"),
        ];
        let found = |query: &str| -> Vec<String> {
            matching(&all, query, |_| None)
                .iter()
                .map(|p| p.name.clone())
                .collect()
        };
        assert_eq!(found("TEASER"), ["Launch teaser", "Teaser v2"]);
        assert_eq!(found("tea v2"), ["Teaser v2"]);
        assert_eq!(found("  "), ["Launch teaser", "Logo sting", "Teaser v2"]);
        assert!(found("nothing like it").is_empty());
        // A project is found by the name it has in its file too.
        let title = |path: &Path| {
            (path == Path::new("/p/Logo sting.moshi")).then(|| "Brand motion".to_owned())
        };
        let by_title = |query: &str| -> Vec<String> {
            matching(&all, query, title)
                .iter()
                .map(|p| p.name.clone())
                .collect()
        };
        assert_eq!(by_title("BRAND"), ["Logo sting"]);
        assert_eq!(by_title("logo motion"), ["Logo sting"]);
        assert_eq!(by_title("teaser"), ["Launch teaser", "Teaser v2"]);
        assert!(by_title("brand teaser").is_empty());
    }

    #[test]
    fn a_project_is_named_as_the_editor_names_it() {
        let file = Path::new("/p/Untitled.moshi");
        assert_eq!(display_name("Brand motion", file), "Brand motion");
        assert_eq!(display_name("  Brand motion ", file), "Brand motion");
        assert_eq!(display_name("", file), "Untitled");
        assert_eq!(display_name("   ", file), "Untitled");
    }

    #[test]
    fn edits_are_dated_in_plain_words() {
        let now = SystemTime::UNIX_EPOCH + Duration::from_secs(400 * 86_400);
        let ago = |seconds: u64| edited_ago(now - Duration::from_secs(seconds), now);
        assert_eq!(ago(5), "Edited just now");
        assert_eq!(ago(60), "Edited 1 minute ago");
        assert_eq!(ago(59 * 60), "Edited 59 minutes ago");
        assert_eq!(ago(3 * 3600 + 100), "Edited 3 hours ago");
        assert_eq!(ago(30 * 3600), "Edited yesterday");
        assert_eq!(ago(3 * 86_400), "Edited 3 days ago");
        assert_eq!(ago(65 * 86_400), "Edited 2 months ago");
        assert_eq!(ago(370 * 86_400), "Edited 1 year ago");
        // A clock that is behind the file's time.
        assert_eq!(
            edited_ago(now + Duration::from_secs(90), now),
            "Edited just now"
        );
    }

    #[test]
    fn names_are_checked_for_files() {
        assert_eq!(check_name("  Teaser v2 "), Ok("Teaser v2"));
        assert!(check_name("   ").is_err());
        assert!(check_name("a/b").is_err());
        assert!(check_name("what?").is_err());
        assert!(check_name(".hidden").is_err());
        assert!(check_name(&"x".repeat(201)).is_err());
    }

    #[test]
    fn new_names_count_on_from_the_last_number() {
        let root = scratch("free");
        assert_eq!(
            free_project_file(&root, "Untitled", 1),
            root.join("Untitled.moshi")
        );
        std::fs::write(root.join("Untitled.moshi"), "x").unwrap();
        assert_eq!(
            free_project_file(&root, "Untitled", 1),
            root.join("Untitled 2.moshi")
        );
        std::fs::write(root.join("Untitled 2.moshi"), "x").unwrap();
        assert_eq!(
            free_project_file(&root, "Untitled 2", 2),
            root.join("Untitled 3.moshi")
        );
        assert_eq!(
            free_project_file(&root, "Teaser", 2),
            root.join("Teaser 2.moshi")
        );
        assert_eq!(
            free_project_file(&root, "v 1.2", 2),
            root.join("v 1.2 2.moshi")
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn new_projects_are_untitled_then_numbered() {
        let root = scratch("create");
        let folder = root.join("Moshionly");
        let (first, document) = create_project(&folder, crate::shell::new_document()).unwrap();
        assert_eq!(first, folder.join("Untitled.moshi"));
        assert_eq!(document.name, "Untitled");
        let (second, document) = create_project(&folder, crate::shell::new_document()).unwrap();
        assert_eq!(second, folder.join("Untitled 2.moshi"));
        assert_eq!(io::load(&second).unwrap().name, "Untitled 2");
        assert_eq!(document.name, "Untitled 2");
        // Where a file stands in the folder's place, nothing can be made.
        std::fs::write(root.join("blocked"), "x").unwrap();
        assert!(create_project(&root.join("blocked"), crate::shell::new_document()).is_err());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_written_file_is_taken_for_its_own_only_while_nothing_about_it_changed() {
        let root = scratch("written");
        let file = root.join("Untitled.moshi");
        std::fs::write(&file, "abcd").unwrap();
        let written = Written::of(&file).unwrap();
        assert!(written.still_holds());
        let time = std::fs::metadata(&file).unwrap().modified().unwrap();
        let set_time = |time: SystemTime| {
            let file = std::fs::File::options().write(true).open(&file).unwrap();
            file.set_modified(time).unwrap();
        };

        // Longer, at the same time.
        std::fs::write(&file, "abcde").unwrap();
        set_time(time);
        assert!(!written.still_holds(), "the length");
        // Other bytes of the same length, at the same time.
        std::fs::write(&file, "abce").unwrap();
        set_time(time);
        assert!(!written.still_holds(), "the bytes");
        // The same bytes, written again later.
        std::fs::write(&file, "abcd").unwrap();
        set_time(time + Duration::from_secs(5));
        assert!(!written.still_holds(), "the time");
        // As it was.
        set_time(time);
        assert!(written.still_holds());
        // Gone, or a folder in its place.
        std::fs::remove_file(&file).unwrap();
        assert!(!written.still_holds());
        std::fs::create_dir(&file).unwrap();
        assert!(!written.still_holds());
        assert!(Written::of(&file).is_err());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn renaming_changes_the_file_and_the_name_inside_it() {
        let root = scratch("rename");
        let now = SystemTime::now();
        let file = root.join("Teaser.moshi");
        project(&file, "Teaser", now, 0);
        project(&root.join("Logo.moshi"), "Logo", now, 0);
        let renamed = rename_project_file(&file, " Launch ").unwrap();
        assert_eq!(renamed, root.join("Launch.moshi"));
        assert!(!file.exists());
        assert_eq!(io::load(&renamed).unwrap().name, "Launch");
        // A change of case alone.
        let cased = rename_project_file(&renamed, "launch").unwrap();
        assert_eq!(io::load(&cased).unwrap().name, "launch");
        // The three refusals leave the file alone.
        for refused in ["", "a:b", "Logo"] {
            assert!(rename_project_file(&cased, refused).is_err(), "{refused:?}");
        }
        assert_eq!(
            rename_project_file(&cased, "Logo").unwrap_err(),
            "Another project in this folder is already called “Logo”."
        );
        assert!(cased.exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_copy_goes_next_to_the_project_under_the_next_name() {
        let root = scratch("duplicate");
        let now = SystemTime::now();
        let file = root.join("Teaser.moshi");
        project(&file, "Teaser", now, 0);
        let copy = duplicate_project_file(&file).unwrap();
        assert_eq!(copy, root.join("Teaser 2.moshi"));
        assert_eq!(io::load(&copy).unwrap().name, "Teaser 2");
        let again = duplicate_project_file(&copy).unwrap();
        assert_eq!(again, root.join("Teaser 3.moshi"));
        // A name of its own stays the copy's.
        let own = root.join("draft.moshi");
        project(&own, "Launch teaser", now, 0);
        let copy = duplicate_project_file(&own).unwrap();
        assert_eq!(io::load(&copy).unwrap().name, "Launch teaser");
        assert!(duplicate_project_file(&root.join("gone.moshi")).is_err());
        // A document that is not what the file holds: the copy holds the
        // document, and the file stays as it is.
        let mut changed = io::load(&file).unwrap();
        changed.name = "Teaser changed".to_owned();
        let copy = duplicate_document(changed, &file).unwrap();
        assert_eq!(io::load(&copy).unwrap().name, "Teaser changed");
        assert_eq!(io::load(&file).unwrap().name, "Teaser");
        let _ = std::fs::remove_dir_all(&root);
    }
}
