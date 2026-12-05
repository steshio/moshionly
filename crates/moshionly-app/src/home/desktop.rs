//! What the home screen asks of the computer: where projects and the app's
//! cache live, the file manager, the Trash, and the clock.
//!
//! The shell asks through the [`Desktop`] trait, as it asks for files
//! through `Dialogs`: [`NativeDesktop`] is the computer's own, and tests
//! give folders of their own, a Trash that keeps nothing of the person's
//! and a clock that stands still.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::time::SystemTime;

/// The Projects folder's name, inside the person's Documents folder.
pub const PROJECTS_FOLDER: &str = "Moshionly";

/// Said, as a whole sentence, when a drive has no Recycle Bin to move a
/// project to. Nothing is deleted then.
pub const NO_RECYCLE_BIN: &str = "This drive has no Recycle Bin, so the project was not deleted.";

/// The places and services of the computer the home screen uses. The Trash
/// is used from a thread of its own, so a desktop can be shared with it.
pub trait Desktop: Send + Sync {
    /// The Projects folder, where new projects are made. It need not exist
    /// yet; it is made with the first project. `None` keeps a new project
    /// unsaved until the person saves it somewhere.
    fn projects_folder(&self) -> Option<PathBuf>;

    /// The folder the app keeps its cache in (thumbnails), or `None` to
    /// keep nothing.
    fn cache_folder(&self) -> Option<PathBuf>;

    /// The folder autosave keeps recovery copies in, or `None` to keep
    /// none. Not the Projects folder: a copy is never next to the
    /// person's own file.
    fn recovery_folder(&self) -> Option<PathBuf> {
        None
    }

    /// Shows `path` in the file manager, or says in plain words why not.
    /// Starts the file manager without waiting for it.
    fn reveal(&self, path: &Path) -> Result<(), String>;

    /// Moves `path` to the system's Trash, where it can be put back. When
    /// that cannot be done, nothing is deleted and the answer says why, as
    /// a part of a sentence (or, for [`NO_RECYCLE_BIN`], a whole one). It
    /// may take a moment: it is called from a thread of its own.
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
        projects_folder_in(dirs::document_dir(), std::env::home_dir())
    }

    fn cache_folder(&self) -> Option<PathBuf> {
        let name = if cfg!(target_os = "macos") {
            crate::app::APP_ID
        } else {
            "moshionly"
        };
        dirs::cache_dir().map(|cache| cache.join(name))
    }

    fn recovery_folder(&self) -> Option<PathBuf> {
        let name = if cfg!(target_os = "macos") {
            crate::app::APP_ID
        } else {
            "moshionly"
        };
        dirs::data_local_dir().map(|data| data.join(name).join("recovery"))
    }

    fn reveal(&self, path: &Path) -> Result<(), String> {
        reveal(path)
    }

    fn trash(&self, path: &Path) -> Result<(), String> {
        trash(path)
    }
}

/// The Projects folder: `Moshionly` in the Documents folder, or in the home
/// folder where there is no Documents folder.
fn projects_folder_in(documents: Option<PathBuf>, home: Option<PathBuf>) -> Option<PathBuf> {
    documents
        .or(home)
        .map(|folder| folder.join(PROJECTS_FOLDER))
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

/// Starts `command` without waiting for it: what it says goes nowhere, and
/// a thread of its own collects it when it ends. Says why not, in plain
/// words, when it cannot be started.
fn start(command: &mut Command) -> Result<(), String> {
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|error| error.to_string())?;
    let _ = std::thread::Builder::new()
        .name("file-manager".to_owned())
        .spawn(move || {
            let _ = child.wait();
        });
    Ok(())
}

/// The first line of what a program said on its error output, trimmed.
#[cfg_attr(target_os = "macos", allow(dead_code))]
fn first_line(said: &[u8]) -> String {
    String::from_utf8_lossy(said)
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or("the system did not do it")
        .to_owned()
}

/// The exit code with which the Windows script says the drive has no
/// Recycle Bin.
#[cfg_attr(target_os = "macos", allow(dead_code))]
const NO_BIN_EXIT: i32 = 3;

/// How a program that was run to move a file to the Trash ended: well, or
/// with the first line of what it said. A program that could not be
/// started says why.
#[cfg_attr(target_os = "macos", allow(dead_code))]
fn finish(output: std::io::Result<Output>) -> Result<(), String> {
    match output {
        Ok(output) if output.status.success() => Ok(()),
        Ok(output) if output.status.code() == Some(NO_BIN_EXIT) => Err(NO_RECYCLE_BIN.to_owned()),
        Ok(output) => Err(first_line(&output.stderr)),
        Err(error) => Err(error.to_string()),
    }
}

#[cfg(target_os = "macos")]
fn reveal(path: &Path) -> Result<(), String> {
    start(Command::new("open").arg("-R").arg(path))
}

#[cfg(windows)]
fn reveal(path: &Path) -> Result<(), String> {
    use std::os::windows::process::CommandExt as _;
    // Explorer's exit code says nothing about whether it worked, and it
    // reads its own switch from the raw command line.
    start(Command::new("explorer").raw_arg(select_argument(path)))
}

/// What Explorer is given to open a folder with `path` chosen: `/select,`
/// and the path in quotes, as one raw argument. Handed over as an ordinary
/// argument, the quotes would go around the switch too and Explorer would
/// not know it.
#[cfg_attr(not(windows), allow(dead_code))]
fn select_argument(path: &Path) -> OsString {
    let mut argument = OsString::from("/select,\"");
    argument.push(path);
    argument.push("\"");
    argument
}

#[cfg(not(any(target_os = "macos", windows)))]
fn reveal(path: &Path) -> Result<(), String> {
    reveal_with("dbus-send", "xdg-open", path)
}

/// Shows `path` in the file manager. The file managers that can point at
/// a file answer `dbus_send` on the session bus; when none does, the
/// folder is opened with `opener`. Neither is waited for: whether the bus
/// answered is found out on a thread of its own.
#[cfg_attr(any(target_os = "macos", windows), allow(dead_code))]
fn reveal_with(dbus_send: &str, opener: &str, path: &Path) -> Result<(), String> {
    let folder = path.parent().unwrap_or(path).to_owned();
    let uri = format!("array:string:{}", file_uri(path));
    let spawned = Command::new(dbus_send)
        .args([
            "--session",
            "--print-reply",
            "--dest=org.freedesktop.FileManager1",
            "--type=method_call",
            "/org/freedesktop/FileManager1",
            "org.freedesktop.FileManager1.ShowItems",
            &uri,
            "string:",
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
    match spawned {
        Ok(mut child) => {
            let opener = opener.to_owned();
            let _ = std::thread::Builder::new()
                .name("file-manager".to_owned())
                .spawn(move || {
                    if !child.wait().is_ok_and(|status| status.success()) {
                        let _ = start(Command::new(opener).arg(folder));
                    }
                });
            Ok(())
        }
        Err(_) => start(Command::new(opener).arg(folder)),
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
    let path = std::path::absolute(path).map_err(|error| error.to_string())?;
    // Only a drive with a letter can be a local one with a Recycle Bin: not
    // a network share. The script checks the rest.
    if !on_a_lettered_drive(&path.to_string_lossy()) {
        return Err(NO_RECYCLE_BIN.to_owned());
    }
    finish(trash_command(&path).output())
}

/// The name of the environment variable that tells the Windows script
/// which file to move to the Recycle Bin.
#[cfg_attr(not(windows), allow(dead_code))]
const TRASH_PATH_VARIABLE: &str = "MOSHIONLY_TRASH_PATH";

/// What PowerShell runs to move a file to the Recycle Bin. The file is not
/// in it: the script reads its path from the environment, so no file name
/// can change what it does. It leaves the file alone, ending with
/// [`NO_BIN_EXIT`], unless it is on a fixed local drive. The shell is not
/// told to answer for the person: where it would have to destroy the file
/// for good (a bin that is off, a file too big for it), it asks, and
/// cancelling ends with an error instead.
#[cfg_attr(not(windows), allow(dead_code))]
const TRASH_SCRIPT: &str = "\
$ErrorActionPreference = 'Stop'; \
$path = $env:MOSHIONLY_TRASH_PATH; \
try { $fixed = (New-Object System.IO.DriveInfo -ArgumentList ([System.IO.Path]::GetPathRoot($path))).DriveType -eq 'Fixed' } catch { $fixed = $false }; \
if (-not $fixed) { exit 3 }; \
Add-Type -AssemblyName Microsoft.VisualBasic; \
[Microsoft.VisualBasic.FileIO.FileSystem]::DeleteFile($path, 'AllDialogs', 'SendToRecycleBin')";

/// The command that moves `path` to the Recycle Bin: PowerShell, running
/// [`TRASH_SCRIPT`], with the path in the environment.
#[cfg_attr(not(windows), allow(dead_code))]
fn trash_command(path: &Path) -> Command {
    let mut command = Command::new("powershell");
    command
        .args(["-NoProfile", "-NonInteractive", "-Command", TRASH_SCRIPT])
        .env(TRASH_PATH_VARIABLE, path);
    command
}

/// Whether `path`, as Windows writes it, is on a drive with a letter
/// (`C:\…`, or `\\?\C:\…`) and not on a network share.
#[cfg_attr(not(windows), allow(dead_code))]
fn on_a_lettered_drive(path: &str) -> bool {
    let path = path.strip_prefix(r"\\?\").unwrap_or(path);
    let mut characters = path.chars();
    matches!(
        (characters.next(), characters.next()),
        (Some(letter), Some(':')) if letter.is_ascii_alphabetic()
    )
}

#[cfg(not(any(target_os = "macos", windows)))]
fn trash(path: &Path) -> Result<(), String> {
    trash_with_gio("gio", path)
}

/// Moves `path` to the Trash with the program `gio`. A program that is not
/// there says it is needed; one that fails says what it said.
#[cfg_attr(any(target_os = "macos", windows), allow(dead_code))]
fn trash_with_gio(gio: &str, path: &Path) -> Result<(), String> {
    match Command::new(gio).arg("trash").arg(path).output() {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Err(
            "this computer has no Trash Moshionly can use (it needs the gio program)".to_owned(),
        ),
        output => finish(output),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    #[test]
    fn without_a_desktop_nothing_is_made_or_deleted() {
        let file = Path::new("/nowhere/teaser.moshi");
        assert_eq!(NoDesktop.projects_folder(), None);
        assert_eq!(NoDesktop.cache_folder(), None);
        assert!(NoDesktop.reveal(file).is_err());
        assert!(NoDesktop.trash(file).is_err());
    }

    #[test]
    fn the_projects_folder_is_moshionly_in_documents_or_else_in_the_home_folder() {
        let documents = PathBuf::from("/people/sam/Documents");
        let home = PathBuf::from("/people/sam");
        assert_eq!(
            projects_folder_in(Some(documents.clone()), Some(home.clone())),
            Some(documents.join("Moshionly"))
        );
        assert_eq!(
            projects_folder_in(None, Some(home.clone())),
            Some(home.join("Moshionly"))
        );
        assert_eq!(projects_folder_in(None, None), None);
        // The computer's own: wherever its Documents folder is, and in no
        // other place.
        let expected = dirs::document_dir()
            .or_else(std::env::home_dir)
            .expect("this computer has a Documents or a home folder")
            .join("Moshionly");
        assert_eq!(NativeDesktop.projects_folder(), Some(expected));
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

    #[test]
    fn the_windows_script_never_holds_the_file_name() {
        let folder = PathBuf::from(r"C:\Users\sam\Documents\Moshionly");
        let plain = trash_command(&folder.join("Teaser.moshi"));
        for name in [
            "Teaser.moshi",
            "Jane’s teaser.moshi",
            "it's.moshi",
            "x’); Start-Process calc; (’.moshi",
            "a $(whoami) `b`.moshi",
            "50% off “sale”.moshi",
        ] {
            let path = folder.join(name);
            let command = trash_command(&path);
            assert_eq!(command.get_program(), "powershell");
            // Whatever the name, the same script, and the path as data.
            assert!(command.get_args().eq(plain.get_args()), "{name}");
            for argument in command.get_args() {
                assert!(!argument.to_string_lossy().contains(name), "{name}");
            }
            let envs: Vec<_> = command.get_envs().collect();
            assert_eq!(
                envs,
                [(
                    std::ffi::OsStr::new(TRASH_PATH_VARIABLE),
                    Some(path.as_os_str())
                )]
            );
        }
        // The script reads that variable, and no more.
        assert!(TRASH_SCRIPT.contains(&format!("$env:{TRASH_PATH_VARIABLE}")));
    }

    #[test]
    fn the_windows_script_leaves_the_file_alone_unless_the_bin_can_take_it() {
        // Only a fixed drive goes on, ending with the code that says so.
        assert!(TRASH_SCRIPT.contains("'Fixed'"));
        assert!(TRASH_SCRIPT.contains(&format!("exit {NO_BIN_EXIT}")));
        // To the Recycle Bin, and never with the shell answering "yes, delete
        // it for good" on the person's behalf.
        assert!(TRASH_SCRIPT.contains("'SendToRecycleBin'"));
        assert!(!TRASH_SCRIPT.contains("OnlyErrorDialogs"));
        assert!(TRASH_SCRIPT.contains("'AllDialogs'"));
        // A network share is refused before any program runs.
        assert!(on_a_lettered_drive(r"C:\Users\sam\x.moshi"));
        assert!(on_a_lettered_drive("d:/work/x.moshi"));
        assert!(on_a_lettered_drive(r"\\?\C:\Users\sam\x.moshi"));
        assert!(!on_a_lettered_drive(r"\\server\share\x.moshi"));
        assert!(!on_a_lettered_drive(r"\\?\UNC\server\share\x.moshi"));
        assert!(!on_a_lettered_drive("/home/sam/x.moshi"));
        assert!(!on_a_lettered_drive("C"));
        assert!(!on_a_lettered_drive(""));
    }

    #[test]
    fn explorer_is_given_the_switch_and_the_quoted_path_as_one_raw_argument() {
        assert_eq!(
            select_argument(Path::new(r"C:\My work\Untitled 2.moshi")),
            OsString::from(r#"/select,"C:\My work\Untitled 2.moshi""#)
        );
    }

    #[test]
    fn a_program_that_fails_says_its_first_line() {
        assert_eq!(first_line(b""), "the system did not do it");
        assert_eq!(first_line(b" \n"), "the system did not do it");
        assert_eq!(
            first_line(b"\n  Error trashing file: no trash here \nmore words\n"),
            "Error trashing file: no trash here"
        );
    }

    #[cfg(unix)]
    #[test]
    fn the_windows_exit_code_for_no_bin_is_said_in_words() {
        use std::os::unix::process::ExitStatusExt as _;
        let ended = |code: i32, said: &str| {
            finish(Ok(Output {
                status: std::process::ExitStatus::from_raw(code << 8),
                stdout: Vec::new(),
                stderr: said.as_bytes().to_vec(),
            }))
        };
        assert_eq!(ended(0, ""), Ok(()));
        assert_eq!(ended(NO_BIN_EXIT, ""), Err(NO_RECYCLE_BIN.to_owned()));
        assert_eq!(ended(1, "It broke\nbadly"), Err("It broke".to_owned()));
    }

    #[cfg(unix)]
    #[test]
    fn trashing_with_gio_tells_a_missing_program_from_one_that_fails() {
        let file = Path::new("/nowhere/teaser.moshi");
        let missing = trash_with_gio("moshionly-no-such-program", file).unwrap_err();
        assert!(missing.contains("needs the gio program"), "{missing}");
        // A program that is there and fails: what it said, its first line.
        // (`ls` fails on names it does not find, and says which.)
        let failed = trash_with_gio("ls", Path::new("/nowhere/teaser.moshi")).unwrap_err();
        assert!(
            failed.contains("nowhere") || failed.contains("trash"),
            "{failed}"
        );
        assert!(!failed.contains("gio program"), "{failed}");
        assert!(!failed.contains('\n'), "{failed}");
        // One that fails without a word, and one that works.
        assert_eq!(
            trash_with_gio("false", file),
            Err("the system did not do it".to_owned())
        );
        assert_eq!(trash_with_gio("true", file), Ok(()));
    }

    /// A folder of its own for a test, emptied first, whose last change was
    /// long ago.
    #[cfg(unix)]
    fn long_untouched_folder(name: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!(
            "moshionly-app-desktop-{name}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        set_changed(&folder, SystemTime::UNIX_EPOCH + Duration::from_secs(1000));
        folder
    }

    #[cfg(unix)]
    fn set_changed(folder: &Path, time: SystemTime) {
        std::fs::File::open(folder)
            .unwrap()
            .set_modified(time)
            .unwrap();
    }

    #[cfg(unix)]
    fn was_changed(folder: &Path) -> bool {
        std::fs::metadata(folder).unwrap().modified().unwrap()
            > SystemTime::UNIX_EPOCH + Duration::from_secs(2000)
    }

    #[cfg(unix)]
    #[test]
    fn the_file_manager_is_started_and_never_waited_for() {
        // Started, not waited for: a program that runs for seconds answers
        // at once.
        let before = Instant::now();
        assert_eq!(start(Command::new("sleep").arg("3")), Ok(()));
        assert!(before.elapsed() < Duration::from_secs(1));
        assert!(start(&mut Command::new("moshionly-no-such-program")).is_err());

        // On the session bus first; the folder is opened (here, touched)
        // only when that did not work, and without waiting for either.
        let folder = long_untouched_folder("reveal");
        let file = folder.join("Teaser.moshi");
        let before = Instant::now();
        assert_eq!(
            reveal_with("moshionly-no-dbus-send", "touch", &file),
            Ok(()),
            "no bus tool"
        );
        assert!(before.elapsed() < Duration::from_secs(1));
        wait_until(|| was_changed(&folder));
        set_changed(&folder, SystemTime::UNIX_EPOCH + Duration::from_secs(1000));
        assert_eq!(
            reveal_with("false", "touch", &file),
            Ok(()),
            "the bus said no"
        );
        wait_until(|| was_changed(&folder));
        set_changed(&folder, SystemTime::UNIX_EPOCH + Duration::from_secs(1000));
        assert_eq!(
            reveal_with("true", "touch", &file),
            Ok(()),
            "the bus said yes"
        );
        std::thread::sleep(Duration::from_millis(300));
        assert!(!was_changed(&folder), "the folder was opened as well");
        // Nothing to show it with at all.
        assert!(reveal_with("moshionly-no-dbus-send", "moshionly-no-such-program", &file).is_err());
        let _ = std::fs::remove_dir_all(&folder);
    }

    /// Waits, up to ten seconds, until `done`.
    #[cfg(unix)]
    fn wait_until(done: impl Fn() -> bool) {
        let until = Instant::now() + Duration::from_secs(10);
        while !done() {
            assert!(Instant::now() < until, "it never happened");
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}
