//! What the home screen asks of the computer: where projects and the app's
//! cache live, the file manager, the Trash, and the clock.
//!
//! The shell asks through the [`Desktop`] trait, as it asks for files
//! through `Dialogs`: [`NativeDesktop`] is the computer's own, and tests
//! give folders of their own, a Trash that keeps nothing of the person's
//! and a clock that stands still.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::SystemTime;

/// The Projects folder's name, inside the person's Documents folder.
pub const PROJECTS_FOLDER: &str = "Moshionly";

/// The places and services of the computer the home screen uses.
pub trait Desktop {
    /// The Projects folder, where new projects are made. It need not exist
    /// yet; it is made with the first project. `None` keeps a new project
    /// unsaved until the person saves it somewhere.
    fn projects_folder(&self) -> Option<PathBuf>;

    /// The folder the app keeps its cache in (thumbnails), or `None` to
    /// keep nothing.
    fn cache_folder(&self) -> Option<PathBuf>;

    /// Shows `path` in the file manager, or says in plain words why not.
    fn reveal(&self, path: &Path) -> Result<(), String>;

    /// Moves `path` to the system's Trash, where it can be put back. When
    /// that cannot be done, nothing is deleted and the answer says why, as
    /// a part of a sentence.
    fn trash(&self, path: &Path) -> Result<(), String>;

    /// The time now, for "Edited 3 hours ago".
    fn now(&self) -> SystemTime {
        SystemTime::now()
    }
}

/// No places and no services: new projects stay unsaved, nothing is
/// cached, shown or put in the Trash. What a shell has until the app gives
/// it [`NativeDesktop`].
#[derive(Clone, Copy, Debug, Default)]
pub struct NoDesktop;

impl Desktop for NoDesktop {
    fn projects_folder(&self) -> Option<PathBuf> {
        None
    }

    fn cache_folder(&self) -> Option<PathBuf> {
        None
    }

    fn reveal(&self, _path: &Path) -> Result<(), String> {
        Err("there is no file manager here".to_owned())
    }

    fn trash(&self, _path: &Path) -> Result<(), String> {
        Err("there is no Trash here".to_owned())
    }
}

/// The computer's own places, file manager and Trash.
#[derive(Clone, Copy, Debug, Default)]
pub struct NativeDesktop;

impl Desktop for NativeDesktop {
    fn projects_folder(&self) -> Option<PathBuf> {
        dirs::document_dir()
            .or_else(std::env::home_dir)
            .map(|documents| documents.join(PROJECTS_FOLDER))
    }

    fn cache_folder(&self) -> Option<PathBuf> {
        let name = if cfg!(target_os = "macos") {
            crate::app::APP_ID
        } else {
            "moshionly"
        };
        dirs::cache_dir().map(|cache| cache.join(name))
    }

    fn reveal(&self, path: &Path) -> Result<(), String> {
        reveal(path)
    }

    fn trash(&self, path: &Path) -> Result<(), String> {
        trash(path)
    }
}

/// What the file manager is called, for "Show in …".
pub fn reveal_label() -> &'static str {
    if cfg!(target_os = "macos") {
        "Show in Finder"
    } else if cfg!(windows) {
        "Show in File Explorer"
    } else {
        "Show in file manager"
    }
}

/// What the Trash is called on this system.
pub fn trash_name() -> &'static str {
    if cfg!(windows) {
        "Recycle Bin"
    } else {
        "Trash"
    }
}

/// Runs `command` and says whether it ended well.
fn run(command: &mut Command) -> Result<(), String> {
    match command.output() {
        Ok(output) if output.status.success() => Ok(()),
        Ok(output) => {
            let said = String::from_utf8_lossy(&output.stderr).trim().to_owned();
            Err(if said.is_empty() {
                "the system did not do it".to_owned()
            } else {
                said
            })
        }
        Err(error) => Err(error.to_string()),
    }
}

#[cfg(target_os = "macos")]
fn reveal(path: &Path) -> Result<(), String> {
    run(Command::new("open").arg("-R").arg(path))
}

#[cfg(windows)]
fn reveal(path: &Path) -> Result<(), String> {
    // Explorer's exit code says nothing about whether it worked.
    let mut select = std::ffi::OsString::from("/select,");
    select.push(path);
    Command::new("explorer")
        .arg(select)
        .spawn()
        .map(drop)
        .map_err(|error| error.to_string())
}

#[cfg(not(any(target_os = "macos", windows)))]
fn reveal(path: &Path) -> Result<(), String> {
    // The file managers that can point at a file answer on the session
    // bus; the others are opened on the folder.
    let uri = format!("array:string:{}", file_uri(path));
    let shown = run(Command::new("dbus-send").args([
        "--session",
        "--print-reply",
        "--dest=org.freedesktop.FileManager1",
        "--type=method_call",
        "/org/freedesktop/FileManager1",
        "org.freedesktop.FileManager1.ShowItems",
        &uri,
        "string:",
    ]));
    match shown {
        Ok(()) => Ok(()),
        Err(_) => run(Command::new("xdg-open").arg(path.parent().unwrap_or(path))),
    }
}

/// `path` as a `file://` address, with everything but plain characters
/// written as `%XX`.
#[cfg_attr(any(target_os = "macos", windows), allow(dead_code))]
fn file_uri(path: &Path) -> String {
    let mut uri = String::from("file://");
    for byte in path.to_string_lossy().bytes() {
        if byte.is_ascii_alphanumeric() || b"/-_.~".contains(&byte) {
            uri.push(byte as char);
        } else {
            uri.push_str(&format!("%{byte:02X}"));
        }
    }
    uri
}

#[cfg(target_os = "macos")]
fn trash(path: &Path) -> Result<(), String> {
    use objc2_foundation::{NSFileManager, NSString, NSURL};
    let url = NSURL::fileURLWithPath(&NSString::from_str(&path.to_string_lossy()));
    NSFileManager::defaultManager()
        .trashItemAtURL_resultingItemURL_error(&url, None)
        .map_err(|error| error.localizedDescription().to_string())
}

#[cfg(windows)]
fn trash(path: &Path) -> Result<(), String> {
    // The Recycle Bin is reached through the shell, which PowerShell
    // offers without a library of our own.
    let quoted = path.to_string_lossy().replace('\'', "''");
    run(Command::new("powershell").args([
        "-NoProfile",
        "-NonInteractive",
        "-Command",
        &format!(
            "Add-Type -AssemblyName Microsoft.VisualBasic; \
             [Microsoft.VisualBasic.FileIO.FileSystem]::DeleteFile('{quoted}', \
             'OnlyErrorDialogs', 'SendToRecycleBin')"
        ),
    ]))
}

#[cfg(not(any(target_os = "macos", windows)))]
fn trash(path: &Path) -> Result<(), String> {
    run(Command::new("gio").arg("trash").arg(path)).map_err(|_| {
        "this computer has no Trash Moshionly can use (it needs the gio program)".to_owned()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn without_a_desktop_nothing_is_made_or_deleted() {
        let file = Path::new("/nowhere/teaser.moshi");
        assert_eq!(NoDesktop.projects_folder(), None);
        assert_eq!(NoDesktop.cache_folder(), None);
        assert!(NoDesktop.reveal(file).is_err());
        assert!(NoDesktop.trash(file).is_err());
    }

    #[test]
    fn the_projects_folder_is_in_documents() {
        if let Some(folder) = NativeDesktop.projects_folder() {
            assert_eq!(folder.file_name().unwrap(), PROJECTS_FOLDER);
        }
        assert!(!reveal_label().is_empty());
        assert!(!trash_name().is_empty());
    }

    #[test]
    fn file_addresses_escape_what_is_not_plain() {
        assert_eq!(
            file_uri(Path::new("/home/sam/My work/a#1.moshi")),
            "file:///home/sam/My%20work/a%231.moshi"
        );
    }
}
